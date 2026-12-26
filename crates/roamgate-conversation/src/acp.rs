//! Agent Client Protocol (ACP) as conversation mode speaks it to an
//! agent's headless process (`agy acp --stdio`, `maki acp`):
//! newline-delimited JSON-RPC 2.0 on stdin and stdout. The codec, the
//! holder's start command and what a protocol driver reads of the lines
//! written are the same for every ACP agent; what differs is an
//! [`AcpFlavor`].

use std::marker::PhantomData;

use roamgate_agents::js::{self, Obj};
use roamgate_agents::obj;
use serde_json::{Value, json};

use crate::driver::{
    BoxFuture, CodecHints, ControlAnswer, DriverCodec, DriverEvent, DriverMessage,
    HolderStartCommand, InputKind, ModelContext, ModelDriver, ModelSet, Object, StartOptions,
    UNNAMED_SESSION_ID, WrittenMessage,
};
use crate::reviewer::ReviewClass;

const INIT_REQUEST_ID: &str = "roamgate-acp-init";
const RESUME_REQUEST_ID: &str = "roamgate-acp-resume";
/// The `session/load` that opens an existing session when the agent can.
const LOAD_REQUEST_ID: &str = "roamgate-acp-load";
const NEW_REQUEST_ID: &str = "roamgate-acp-new";
/// The `session/set_mode` that puts a new session in its desired mode.
const MODE_REQUEST_ID: &str = "roamgate-acp-mode";
/// ACP's session configuration option that picks the model
/// (`session/set_config_option`).
pub const MODEL_CONFIG_ID: &str = "model";

/// What one ACP agent does its own way.
pub trait AcpFlavor: Clone + std::fmt::Debug + Default + Send + 'static {
    /// The start of the message and tool ids the codec makes
    /// (`agy-msg-1`).
    const ID_PREFIX: &'static str;
    /// Generic adapters can take a local file reference if the agent did
    /// not advertise image input in its initialize response.
    const NEGOTIATE_IMAGES: bool = false;
    /// The local picker reads configOptions directly, including options
    /// whose values depend on which model is active.
    const LIVE_CONFIG: bool = false;
    /// The mode where the agent goes on by itself and what it still asks
    /// is reviewed first ([`crate::reviewer`]); None: no such mode.
    const REVIEWED_MODE: Option<&'static str> = None;
    /// A tool's input comes in the `tool_call_update`s after its
    /// `tool_call` (maki's), not in the call: the tool is told again with
    /// it, and a permission request without input takes the call's.
    const TOOL_INPUT_IN_UPDATES: bool = false;
    /// How the model is switched: `session/set_model` (AGY's), else the
    /// `model` configuration option.
    const SET_MODEL_METHOD: bool = true;
    /// Roamgate's own modes for an agent that has none of the kind, each
    /// with the agent's mode it runs in (maki's `auto`: its `build` mode,
    /// with what it asks reviewed first, [`Self::REVIEWED_MODE`]).
    const LOCAL_MODES: &'static [(&'static str, &'static str)] = &[];
    /// The namespace of the agent's own extensions (maki's `maki`), None
    /// when it has none: its subagent control, `_<ns>/task/send|state|stop`,
    /// offered when `initialize` answers
    /// `agentCapabilities._meta.<ns>.taskControl`, and why a turn failed,
    /// in a `session/prompt` error's `data.<ns>` ([`turn_error_of`]).
    const NAMESPACE: Option<&'static str> = None;
    /// A turn that ends without a word or a tool call is said in the chat
    /// (maki ends one silently when its provider keeps failing).
    const SILENT_TURN_NOTICE: bool = false;
}

/// The subagent a notification is about: a `session/update` whose
/// `_meta.<ns>.taskId` names it (its own update, relayed when `initialize`
/// asked `clientCapabilities._meta.<ns>.subagentUpdates`), or the agent's
/// `_<ns>/task/state` notification. None: the session's own.
fn subagent_task_of<'a>(ns: &str, method: &str, params: &'a Obj) -> Option<&'a str> {
    if method == format!("_{ns}/task/state") {
        return params.get("taskId").and_then(Value::as_str);
    }
    if method != "session/update" {
        return None;
    }
    params
        .get("_meta")?
        .get(ns)?
        .get("taskId")?
        .as_str()
        .filter(|id| !id.is_empty())
}

/// A subagent's notification as the session hears it: `subagent_update`
/// (`task_id`, the ACP `update`) or `subagent_state` (`task_id`, `active`,
/// `running`, `queued`, `error`).
fn subagent_event<F: AcpFlavor>(method: &str, params: &Obj) -> Option<DriverEvent> {
    let ns = F::NAMESPACE?;
    let task_id = subagent_task_of(ns, method, params)?;
    if method == "session/update" {
        return Some(obj! {
            "kind" => "subagent_update",
            "task_id" => task_id,
            "update" => params.get("update").cloned().unwrap_or(Value::Null),
        });
    }
    let field = |key: &str| params.get(key).cloned().unwrap_or(Value::Null);
    Some(obj! {
        "kind" => "subagent_state",
        "task_id" => task_id,
        "active" => field("active"),
        "running" => field("running"),
        "queued" => field("queued"),
        "error" => field("error"),
    })
}

/// A JSON-RPC error's words: its `data` when that is text, else its
/// `message`.
fn error_text(error: &Obj) -> String {
    error
        .get("data")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|data| !data.is_empty())
        .unwrap_or_else(|| js::sv(error.get("message")).trim())
        .to_owned()
}

/// Why the agent says a turn failed (`data.<ns>` of a `session/prompt`
/// error, [`AcpFlavor::NAMESPACE`]): `kind` (`usage_limit`, the provider
/// subscription's limit; `provider_error`, another provider failure),
/// and the `provider`, `model`, `subscription` (whose plan the limit is,
/// `Codex`), `window` (the limit's, `five_hour`), `message`,
/// `retry_after` (seconds) and
/// `resets_at` (unix seconds or ms, or an RFC 3339 date) it knows. The
/// one place that reads the agent's shape.
pub fn turn_error_of(error: &Obj, ns: &str) -> Option<Obj> {
    let data = error.get("data")?.get(ns)?.as_object()?;
    let kind = data.get("kind").and_then(Value::as_str)?;
    if !matches!(kind, "usage_limit" | "provider_error") {
        return None;
    }
    let text = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .map(|text| Value::from(text.trim()))
            .unwrap_or(Value::Null)
    };
    let message = match text("message") {
        Value::Null => error
            .get("message")
            .and_then(Value::as_str)
            .map_or(Value::Null, Value::from),
        message => message,
    };
    Some(obj! {
        "kind" => kind,
        "provider" => text("provider"),
        "model" => text("model"),
        "subscription" => text("subscription"),
        "window" => text("window"),
        "message" => message,
        "retry_after" => data.get("retryAfter").filter(|v| v.is_number()).cloned().unwrap_or(Value::Null),
        "resets_at" => data
            .get("resetsAt")
            .filter(|v| v.is_number() || v.is_string())
            .cloned()
            .unwrap_or(Value::Null),
    })
}

/// The agent's own mode a mode runs in ([`AcpFlavor::LOCAL_MODES`]).
fn agent_mode<F: AcpFlavor>(mode: &str) -> &str {
    F::LOCAL_MODES
        .iter()
        .find(|(local, _)| *local == mode)
        .map_or(mode, |(_, agent)| agent)
}

/// `/mode <mode>` in a conversation: the session switched to one of
/// `modes` (`session/set_mode`, through the codec's `set_mode` request),
/// as `agent` names itself in the notice.
pub async fn mode_command(
    agent: &str,
    modes: &[&str],
    arg: &str,
    context: &dyn crate::driver::CommandContext,
) -> crate::driver::CommandNotice {
    use crate::driver::CommandNotice;
    if arg.is_empty() {
        return CommandNotice {
            ok: true,
            text: format!("{agent} mode: use /mode <{}>.", modes.join("|")),
        };
    }
    if !modes.contains(&arg) {
        return CommandNotice {
            ok: false,
            text: format!(
                "Unknown {agent} mode '{arg}'. Expected one of: {}.",
                modes.join(", ")
            ),
        };
    }
    let mut params = Object::new();
    params.insert("mode".into(), Value::String(arg.to_owned()));
    let error = match context.control("set_mode", params).await {
        None => Some(format!("{agent} did not answer in time")),
        Some(answer) => answer.error.filter(|error| !error.is_empty()),
    };
    match error {
        None => CommandNotice {
            ok: true,
            text: format!("{agent} mode set to {arg}."),
        },
        Some(error) => CommandNotice {
            ok: false,
            text: format!("Could not set {agent} mode to {arg}: {error}"),
        },
    }
}

/// What the pane holder starts for an ACP session: `program` (unless the
/// session's profile names another) with `args`, in the session's
/// directory, told its pane and, in `session_env`, its session id.
pub fn holder_start_command(
    options: &StartOptions,
    program: &str,
    args: Vec<String>,
    session_env: &str,
) -> HolderStartCommand {
    let profile = options.profile.as_ref();
    let mut argv = vec![
        profile
            .map(|p| p.program.clone())
            .unwrap_or_else(|| program.to_owned()),
    ];
    argv.extend(args);
    let mut set = Obj::new();
    if let Some(pane) = options.pane_id.as_deref().filter(|p| !p.is_empty()) {
        set.insert("HERDR_PANE_ID".into(), Value::String(pane.to_owned()));
    }
    if !options.session_id.is_empty() {
        set.insert(
            session_env.to_owned(),
            Value::String(options.session_id.clone()),
        );
    }
    if let Some(profile) = profile {
        for (key, value) in &profile.env {
            set.insert(key.clone(), Value::String(value.clone()));
        }
    }
    let mut command = obj! {
        "argv" => argv.into_iter().map(Value::String).collect::<Vec<_>>(),
        "cwd" => options.cwd.as_str(),
    };
    if !set.is_empty() {
        command.insert("set".into(), Value::Object(set));
    }
    if let Some(profile) = profile
        && !profile.unset.is_empty()
    {
        command.insert(
            "unset".into(),
            Value::Array(profile.unset.iter().cloned().map(Value::String).collect()),
        );
    }
    command
}

/// What the holder notes of a line written to an ACP agent
/// ([`crate::driver::ProtocolDriver::input_kind`]).
pub fn input_kind(text: &str) -> InputKind {
    let other = InputKind {
        kind: "other".into(),
        request_id: None,
    };
    let Some(Value::Object(value)) = js::parse(text) else {
        return other;
    };
    match value.get("method").and_then(Value::as_str) {
        Some("session/prompt") => InputKind {
            kind: "user".into(),
            request_id: None,
        },
        Some(
            "session/cancel"
            | "session/set_model"
            | "session/set_mode"
            | "session/set_config_option",
        ) => InputKind {
            kind: "control_request".into(),
            request_id: None,
        },
        None if value.contains_key("result") && value.contains_key("id") => InputKind {
            kind: ANSWER_KIND.into(),
            request_id: Some(id_text(value.get("id"))),
        },
        _ => other,
    }
}

/// The kind of an ACP answer to an agent's request, for the holder.
pub const ANSWER_KIND: &str = "acp_response";

/// A written `session/prompt` back to its text and Roamgate's uuid.
pub fn parse_written_message(text: &str) -> Option<WrittenMessage> {
    let value = js::parse(text)?;
    if value.get("method").and_then(Value::as_str) != Some("session/prompt") {
        return None;
    }
    let params = value.get("params")?.as_object()?;
    let prompt = params.get("prompt")?.as_array()?;
    let content = prompt
        .iter()
        .filter_map(|block| {
            let block = block.as_object()?;
            (js::sv(block.get("type")) == "text")
                .then(|| block.get("text").and_then(Value::as_str))
                .flatten()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let uuid = params
        .get("_meta")
        .and_then(|m| m.get("roamgate_uuid"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(WrittenMessage {
        uuid,
        text: content,
    })
}

/// ACP's tool kinds: reads, searches and thinking are read-only; an edit
/// names the files it touches (its locations).
pub fn review_class(request: &DriverEvent) -> ReviewClass {
    match request.get("tool_kind").and_then(Value::as_str) {
        Some("read" | "search" | "think") => ReviewClass::ReadOnly,
        Some("edit") => ReviewClass::Edit(
            request
                .get("locations")
                .and_then(Value::as_array)
                .map(|paths| {
                    paths
                        .iter()
                        .filter_map(|path| path.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        _ => ReviewClass::Other,
    }
}

/// The models of an ACP agent: listed from its `model` configuration
/// option when `lists` (asked again by setting it to the one it runs),
/// switched with `set_model`.
pub struct AcpModels {
    /// The agent's name, in what the user reads.
    pub display_name: &'static str,
    pub lists: bool,
}

impl ModelDriver for AcpModels {
    fn list<'a>(&'a self, context: &'a dyn ModelContext) -> BoxFuture<'a, Option<Vec<Value>>> {
        Box::pin(async move {
            if !self.lists {
                return None;
            }
            let answer = context.control("list_models", Object::new()).await?;
            if answer.error.as_deref().is_some_and(|e| !e.is_empty()) {
                return None;
            }
            let models = answer.response?.get("models")?.as_array()?.clone();
            (!models.is_empty()).then_some(models)
        })
    }

    fn set<'a>(&'a self, context: &'a dyn ModelContext, model: &'a str) -> BoxFuture<'a, ModelSet> {
        Box::pin(async move {
            let mut params = Object::new();
            params.insert("model".into(), Value::String(model.to_owned()));
            let Some(answer) = context.control("set_model", params).await else {
                return Err(format!("{} did not answer in time", self.display_name));
            };
            if let Some(error) = answer.error.as_deref().filter(|e| !e.is_empty()) {
                return Err(error.to_owned());
            }
            let resolved = answer
                .response
                .as_ref()
                .and_then(|r| {
                    r.get("modelId")
                        .or_else(|| r.get("model"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| config_model(r).map(|(current, _)| current))
                })
                .filter(|m| !m.is_empty())
                .or_else(|| Some(model.to_owned()));
            Ok(resolved)
        })
    }

    fn lists_own(&self) -> bool {
        self.lists
    }
}

/// The `model` configuration option of an ACP answer (`configOptions`):
/// the current model and the models offered (`AgentChatModel`s).
pub fn config_model(result: &Obj) -> Option<(String, Vec<Value>)> {
    let option = result
        .get("configOptions")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Value::as_object)
        .find(|option| {
            option.get("id").and_then(Value::as_str) == Some(MODEL_CONFIG_ID)
                || option.get("category").and_then(Value::as_str) == Some("model")
        })?;
    let current = js::sv(option.get("currentValue")).to_owned();
    let offered = option
        .get("options")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .filter_map(|row| {
                    let row = row.as_object()?;
                    let value = row.get("value").and_then(Value::as_str)?;
                    let label = row.get("name").and_then(Value::as_str).unwrap_or(value);
                    Some(Value::Object(obj! {
                        "value" => value,
                        "label" => label,
                        "description" => row.get("description").and_then(Value::as_str),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();
    Some((current, offered))
}

/// A control request's JSON-RPC error as the user reads it: its message,
/// and what its `data` says (maki's "Invalid params" says why in it).
fn control_error_text(error: &Obj) -> String {
    let message = js::trim(js::sv(error.get("message")));
    let detail = match error.get("data") {
        Some(Value::String(text)) => js::trim(text),
        Some(Value::Object(data)) => js::trim(js::sv(data.get("message"))),
        _ => "",
    };
    match (message.is_empty(), detail.is_empty()) {
        (true, true) => "ACP error".to_owned(),
        (true, false) => detail.to_owned(),
        (false, true) => message.to_owned(),
        (false, false) if message.contains(detail) => message.to_owned(),
        (false, false) => format!("{message}: {detail}"),
    }
}

fn line(value: Value) -> String {
    js::stringify(&value)
}

pub(crate) fn id_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn extract_content_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(map)) => {
            if let Some(text) = map.get("text").and_then(Value::as_str) {
                return text.to_owned();
            }
            if let Some(content) = map.get("content") {
                return extract_content_text(Some(content));
            }
            String::new()
        }
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| extract_content_text(Some(item)))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn prompt_blocks<F: AcpFlavor>(message: &DriverMessage) -> Vec<Value> {
    let mut parts = Vec::new();
    for prelude in &message.prelude {
        if !prelude.is_empty() {
            parts.push(json!({"type": "text", "text": prelude}));
        }
    }
    if !message.text.is_empty() {
        parts.push(json!({"type": "text", "text": message.text}));
    }
    for image in &message.images {
        if let (Some(media_type), Some(data)) = (&image.media_type, &image.data) {
            let mut block = json!({
                "type": "image",
                "mimeType": media_type,
                "data": data,
            });
            // The first turn can be queued before initialize has answered.
            if F::NEGOTIATE_IMAGES {
                block["local_path"] = json!(image.path);
            }
            parts.push(block);
        } else if !image.path.is_empty() {
            parts.push(json!({
                "type": "text",
                "text": format!("[Image attached: {}]", image.path),
            }));
        }
    }
    if parts.is_empty() {
        parts.push(json!({"type": "text", "text": ""}));
    }
    parts
}

#[derive(Clone, Debug, Default)]
struct PendingPrompt {
    uuid: String,
    text: String,
    images: usize,
    blocks: Vec<Value>,
}

impl PendingPrompt {
    fn to_value(&self) -> Value {
        json!({
            "uuid": self.uuid,
            "text": self.text,
            "images": self.images,
            "blocks": self.blocks,
        })
    }

    fn from_value(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        Some(Self {
            uuid: js::sv(map.get("uuid")).to_owned(),
            text: js::sv(map.get("text")).to_owned(),
            images: map.get("images").and_then(Value::as_u64).unwrap_or(0) as usize,
            blocks: map
                .get("blocks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        })
    }
}

/// Stateful ACP JSON-RPC 2.0 codec of one agent ([`AcpFlavor`]).
#[derive(Clone, Debug, Default)]
pub struct AcpCodec<F: AcpFlavor> {
    flavor: PhantomData<F>,
    initialized: bool,
    supports_images: bool,
    session_ready: bool,
    /// While `session/load` is unanswered: the session/update lines then
    /// are the conversation written back (its past replies and tool
    /// calls), already in its transcript, not a turn.
    loading: bool,
    session_id: String,
    cwd: String,
    next_prompt_seq: u64,
    active_prompt_id: Option<String>,
    /// The prompt the agent has, until it answers: its id, text and
    /// image count.
    pending_user_replay: Option<(String, String, usize)>,
    pending_interrupt_id: Option<String>,
    pending_prompts: Vec<PendingPrompt>,
    pending_out: Vec<String>,
    message_id: String,
    block_index: u64,
    text_open: bool,
    text_buf: String,
    current_model: Option<String>,
    available_models: Vec<Value>,
    current_mode: Option<String>,
    context_used: Option<u64>,
    context_size: Option<u64>,
    /// The mode the session is to run in ([`CodecHints`]): ACP starts
    /// each one in its default mode, whatever the agent's settings say.
    desired_mode: Option<String>,
    /// The mode the session said it started in, while a set_mode is
    /// unanswered (it stays the mode if that fails).
    started_mode: Option<String>,
    /// ACP's `mcpServers` for `session/new` and `session/resume`
    /// ([`CodecHints`]): Roamgate's tools.
    mcp_servers: Vec<Value>,
    /// The tool calls of the turn, by id: their block, name, kind and
    /// input, for an agent that says them in later updates
    /// ([`AcpFlavor::TOOL_INPUT_IN_UPDATES`]).
    tools: Obj,
    /// The control request that lists the models, while unanswered.
    list_request: Option<String>,
    /// The agent offers its models as a `model` configuration option
    /// (`configOptions`): listing them sets that option to its current
    /// value, whatever method switches the model (AGY's `session/set_model`).
    config_models: bool,
    config: Option<ControlAnswer>,
    waiting_config: Vec<String>,
    plan_request: Option<String>,
    /// `initialize` said the agent takes its subagents' messages
    /// ([`AcpFlavor::NAMESPACE`]).
    task_control: bool,
    /// Control requests (kind, params, id) asked before the session is
    /// open: the agent knows no session yet (maki answers "Resource not
    /// found"), so they go once it is.
    deferred_requests: Vec<(String, Object, String)>,
}

/// The control requests that name the session, held until it is open.
fn needs_session(kind: &str) -> bool {
    matches!(
        kind,
        "set_model" | "list_models" | "task_send" | "task_state" | "task_stop"
    )
}

/// Whether `initialize`'s answer offers the subagent control extension of
/// namespace `ns` (`agentCapabilities._meta.<ns>.taskControl`).
fn offers_task_control(result: &Obj, ns: &str) -> bool {
    result
        .get("agentCapabilities")
        .and_then(|caps| caps.get("_meta"))
        .and_then(|meta| meta.get(ns))
        .and_then(|ns| ns.get("taskControl"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// Whether `initialize`'s answer says the agent has `session/load`.
fn can_load_session(result: &Obj) -> bool {
    let caps = result.get("agentCapabilities");
    let flag = |key: &str| caps.and_then(|c| c.get(key)).and_then(Value::as_bool) == Some(true);
    flag("loadSession")
        || flag("load_session")
        || caps
            .and_then(|c| c.get("sessionCapabilities"))
            .and_then(|c| c.get("load"))
            .is_some_and(|load| !load.is_null() && load != &Value::Bool(false))
}

impl<F: AcpFlavor> AcpCodec<F> {
    fn encode_prompt(&mut self, mut prompt: PendingPrompt) -> String {
        if F::NEGOTIATE_IMAGES {
            for block in &mut prompt.blocks {
                if let Some(path) = block.as_object_mut().and_then(|b| b.remove("local_path"))
                    && !self.supports_images
                {
                    *block = json!({"type":"text","text":format!("[Image attached: {path}]")});
                }
            }
        }
        self.next_prompt_seq += 1;
        let req_id = format!("roamgate-acp-prompt-{}", self.next_prompt_seq);
        self.active_prompt_id = Some(req_id.clone());
        self.pending_user_replay = Some((prompt.uuid.clone(), prompt.text, prompt.images));
        self.message_id = format!("{}-msg-{}", F::ID_PREFIX, self.next_prompt_seq);
        self.block_index = 0;
        self.text_open = false;
        self.text_buf.clear();
        line(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "session/prompt",
            "params": {
                "sessionId": self.session_id,
                "prompt": prompt.blocks,
                "_meta": { "roamgate_uuid": prompt.uuid },
            },
        }))
    }

    fn take_user_replay(&mut self, events: &mut Vec<DriverEvent>) {
        if let Some((uuid, text, images)) = self.pending_user_replay.take() {
            events.push(obj! {
                "kind" => "user_replay",
                "uuid" => uuid,
                "text" => text,
                "images" => images as f64,
            });
        }
    }

    fn flush_buffered_prompts(&mut self) {
        if !self.session_ready || self.active_prompt_id.is_some() {
            return;
        }
        if !self.pending_prompts.is_empty() {
            let next = self.pending_prompts.remove(0);
            let encoded = self.encode_prompt(next);
            self.pending_out.push(encoded);
        }
    }

    fn close_text_block(&mut self, events: &mut Vec<DriverEvent>) {
        if self.text_open {
            self.text_open = false;
            events.push(obj! {
                "kind" => "block_stop",
                "message_id" => self.message_id.as_str(),
                "index" => self.block_index as f64,
            });
            self.block_index += 1;
        }
    }

    /// A tool call's input said in an update: the tool is told again
    /// with it.
    fn tool_input_update(&mut self, update: &Obj, events: &mut Vec<DriverEvent>) {
        let tool_id = js::sv(update.get("toolCallId")).to_owned();
        let Some(input) = update.get("rawInput").filter(|input| !input.is_null()) else {
            return;
        };
        let Some(Value::Object(tool)) = self.tools.get_mut(&tool_id) else {
            return;
        };
        if tool.get("input") == Some(input) {
            return;
        }
        tool.insert("input".into(), input.clone());
        if let Some(kind) = update.get("kind").filter(|kind| kind.is_string()) {
            tool.insert("kind".into(), kind.clone());
        }
        events.push(obj! {
            "kind" => "tool_use",
            "message_id" => tool.get("message_id").cloned().unwrap_or(Value::Null),
            "index" => tool.get("index").cloned().unwrap_or(Value::Null),
            "tool_use_id" => tool_id.as_str(),
            "name" => tool.get("name").cloned().unwrap_or(Value::Null),
            "input" => input.clone(),
        });
    }

    fn parse_models_from_result(&mut self, result: &Obj) -> Option<String> {
        if let Some((current, offered)) = config_model(result) {
            if !offered.is_empty() {
                self.available_models = offered;
                self.config_models = true;
            }
            if !current.is_empty() {
                self.current_model = Some(current.clone());
                return Some(current);
            }
        }
        let models = result.get("models").and_then(Value::as_object)?;
        if let Some(available) = models.get("availableModels").and_then(Value::as_array) {
            self.available_models = available
                .iter()
                .filter_map(|row| {
                    let row = row.as_object()?;
                    let id = row
                        .get("modelId")
                        .or_else(|| row.get("id"))
                        .and_then(Value::as_str)?;
                    let label = row
                        .get("name")
                        .or_else(|| row.get("displayName"))
                        .and_then(Value::as_str)
                        .unwrap_or(id);
                    Some(Value::Object(obj! {
                        "value" => id,
                        "label" => label,
                        "description" => row.get("description").and_then(Value::as_str),
                    }))
                })
                .collect();
        }
        let current = models
            .get("currentModelId")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
            .map(str::to_owned);
        if current.is_some() {
            self.current_model = current.clone();
        }
        current
    }

    fn update_config(&mut self, result: &Obj) {
        if F::LIVE_CONFIG
            && let Some(options) = result.get("configOptions").filter(|v| v.is_array())
        {
            self.config = Some(ControlAnswer {
                response: Some(obj! {"configOptions" => options.clone()}),
                error: None,
            });
        }
    }

    fn finish_config(&mut self, error: Option<String>) -> Vec<DriverEvent> {
        if !F::LIVE_CONFIG {
            return vec![];
        }
        let answer = self.config.get_or_insert(ControlAnswer {
            error,
            response: None,
        });
        self.waiting_config
            .drain(..)
            .map(|id| {
                obj! {
                    "kind" => "control_response", "request_id" => id,
                    "response" => answer.response.clone(), "error" => answer.error.clone(),
                }
            })
            .collect()
    }

    fn handle_session_ready(&mut self, result: &Obj) -> Vec<DriverEvent> {
        if let Some(id) = result
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.session_id = id.to_owned();
        }
        let model = self.parse_models_from_result(result);
        let modes = result.get("modes");
        if let Some(mode) = modes
            .and_then(|m| m.get("currentModeId"))
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        {
            self.current_mode = Some(mode.to_owned());
        }
        let offered: Vec<&str> = modes
            .and_then(|m| m.get("availableModes"))
            .and_then(Value::as_array)
            .map(|modes| {
                modes
                    .iter()
                    .filter_map(|mode| mode.get("id").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(desired) = self.desired_mode.clone()
            && self.current_mode.as_deref() != Some(desired.as_str())
        {
            let target = agent_mode::<F>(&desired).to_owned();
            if self.current_mode.as_deref() == Some(target.as_str()) {
                // One of Roamgate's modes on the agent's mode it runs in.
                self.current_mode = Some(desired);
            } else if offered.is_empty() || offered.contains(&target.as_str()) {
                self.started_mode = self.current_mode.replace(desired.clone());
                self.pending_out.push(line(json!({
                    "jsonrpc": "2.0",
                    "id": MODE_REQUEST_ID,
                    "method": "session/set_mode",
                    "params": {
                        "sessionId": self.session_id,
                        "modeId": target,
                    },
                })));
            }
        }
        self.session_ready = true;
        self.flush_buffered_prompts();
        for (kind, params, request_id) in std::mem::take(&mut self.deferred_requests) {
            if let Some(lines) = self.request(&kind, &params, &request_id) {
                self.pending_out.extend(lines);
            }
        }
        let mut init = obj! {
            "kind" => "init",
            "session_id" => self.session_id.as_str(),
            "cwd" => self.cwd.as_str(),
        };
        if let Some(model) = model {
            init.insert("model".into(), Value::String(model));
        }
        self.update_config(result);
        let mut events = vec![init];
        events.extend(self.finish_config(None));
        events
    }

    fn handle_update(&mut self, update: &Obj) -> Vec<DriverEvent> {
        let kind = js::sv(update.get("sessionUpdate"));
        if self.loading
            && matches!(
                kind,
                "agent_message_chunk"
                    | "agent_thought_chunk"
                    | "user_message_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "plan"
            )
        {
            return Vec::new();
        }
        let mut events = Vec::new();
        self.take_user_replay(&mut events);
        if self.message_id.is_empty() {
            self.next_prompt_seq += 1;
            self.message_id = format!("{}-msg-{}", F::ID_PREFIX, self.next_prompt_seq);
        }
        match kind {
            "agent_message_chunk" => {
                let text = extract_content_text(update.get("content"));
                if text.is_empty() {
                    return events;
                }
                if !self.text_open {
                    self.text_open = true;
                    events.push(obj! {
                        "kind" => "block_start",
                        "message_id" => self.message_id.as_str(),
                        "index" => self.block_index as f64,
                        "block" => "text",
                    });
                }
                self.text_buf.push_str(&text);
                events.push(obj! {
                    "kind" => "delta",
                    "message_id" => self.message_id.as_str(),
                    "index" => self.block_index as f64,
                    "text" => text,
                });
            }
            "agent_thought_chunk" => {
                let text = extract_content_text(update.get("content"));
                if !text.is_empty() {
                    events.push(obj! {
                        "kind" => "thinking",
                        "tokens" => (text.len() / 4).max(1) as f64,
                    });
                }
            }
            "tool_call" => {
                self.close_text_block(&mut events);
                let tool_id = js::sv(update.get("toolCallId"));
                let tool_id = if tool_id.is_empty() {
                    format!("{}-tool-{}", F::ID_PREFIX, self.block_index)
                } else {
                    tool_id.to_owned()
                };
                let name = update
                    .get("name")
                    .or_else(|| update.get("title"))
                    .or_else(|| update.get("kind"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("tool");
                let input = update
                    .get("args")
                    .or_else(|| update.get("rawInput"))
                    .or_else(|| update.get("input"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let idx = self.block_index as f64;
                self.block_index += 1;
                if F::TOOL_INPUT_IN_UPDATES {
                    self.tools.insert(
                        tool_id.clone(),
                        Value::Object(obj! {
                            "index" => idx,
                            "name" => name,
                            "kind" => update.get("kind").cloned().unwrap_or(Value::Null),
                            "message_id" => self.message_id.as_str(),
                            "input" => input.clone(),
                        }),
                    );
                }
                events.push(obj! {
                    "kind" => "block_start",
                    "message_id" => self.message_id.as_str(),
                    "index" => idx,
                    "block" => "tool_use",
                    "tool_use_id" => tool_id.as_str(),
                    "name" => name,
                });
                events.push(obj! {
                    "kind" => "tool_use",
                    "message_id" => self.message_id.as_str(),
                    "index" => idx,
                    "tool_use_id" => tool_id,
                    "name" => name,
                    "input" => input,
                });
            }
            "tool_call_update" => {
                if F::TOOL_INPUT_IN_UPDATES {
                    self.tool_input_update(update, &mut events);
                }
                let status = js::sv(update.get("status"));
                if matches!(status, "completed" | "failed" | "error") {
                    let tool_id = js::sv(update.get("toolCallId"));
                    let text = extract_content_text(update.get("content"))
                        .trim()
                        .to_owned();
                    let text = if text.is_empty() {
                        update
                            .get("rawOutput")
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| js::stringify(v))
                            })
                            .unwrap_or_default()
                    } else {
                        text
                    };
                    events.push(obj! {
                        "kind" => "tool_result",
                        "tool_use_id" => tool_id,
                        "is_error" => status == "failed" || status == "error",
                        "text" => text,
                    });
                }
            }
            "usage_update" => {
                if let (Some(used), Some(size)) = (
                    update.get("used").and_then(Value::as_u64),
                    update.get("size").and_then(Value::as_u64),
                ) {
                    self.context_used = Some(used);
                    self.context_size = Some(size);
                    events.push(obj! {
                        "kind" => "context_usage",
                        "used" => used as f64,
                        "size" => size as f64,
                    });
                }
            }
            "config_option_update" | "current_mode_update" => {
                self.update_config(update);
                if let Some((current, offered)) = config_model(update) {
                    if !offered.is_empty() {
                        self.available_models = offered;
                    }
                    if !current.is_empty() && self.current_model.as_deref() != Some(&current) {
                        self.current_model = Some(current.clone());
                        events.push(obj! {"kind" => "model", "model" => current});
                    }
                } else if let Some(model) = update
                    .get("currentModelId")
                    .or_else(|| update.get("modelId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    self.current_model = Some(model.to_owned());
                    events.push(obj! {"kind" => "model", "model" => model});
                }
            }
            _ => {}
        }
        events
    }

    fn handle_permission_request(&self, raw_id: &Value, params: &Obj) -> Vec<DriverEvent> {
        let request_id = id_text(Some(raw_id));
        let tool_call = params.get("toolCall").and_then(Value::as_object);
        // The call it asks for, when its input came in updates.
        let tracked = tool_call
            .and_then(|tc| tc.get("toolCallId"))
            .and_then(Value::as_str)
            .and_then(|id| self.tools.get(id))
            .and_then(Value::as_object)
            .filter(|_| F::TOOL_INPUT_IN_UPDATES);
        let tool_name = tracked
            .and_then(|tool| tool.get("name"))
            .or_else(|| tool_call.and_then(|tc| tc.get("title").or_else(|| tc.get("kind"))))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("tool");
        let input = tool_call
            .and_then(|tc| tc.get("rawInput").or_else(|| tc.get("input")))
            .or_else(|| tracked.and_then(|tool| tool.get("input")))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let tool_kind = tool_call
            .and_then(|tc| tc.get("kind"))
            .or_else(|| tracked.and_then(|tool| tool.get("kind")))
            .and_then(Value::as_str);
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let allow_always: Vec<Value> = options
            .iter()
            .filter(|opt| opt.get("kind").and_then(Value::as_str) == Some("allow_always"))
            .cloned()
            .collect();
        vec![obj! {
            "kind" => "permission_request",
            "request_id" => request_id,
            "acp_id" => raw_id.clone(),
            "tool_name" => tool_name,
            "input" => input,
            "tool_use_id" => tool_call.and_then(|tc| tc.get("toolCallId")).and_then(Value::as_str),
            "options" => options,
            "suggestions" => allow_always,
            "requires_user_interaction" => false,
            "tool_kind" => tool_kind,
            "locations" => tool_call
                .and_then(|tc| tc.get("locations"))
                .and_then(Value::as_array)
                .map(|locations| {
                    locations
                        .iter()
                        .filter_map(|location| location.get("path").and_then(Value::as_str))
                        .map(|path| Value::String(path.to_owned()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        }]
    }
}

impl<F: AcpFlavor> AcpCodec<F> {
    fn set_model_line(&self, model: &str, request_id: &str) -> String {
        if F::SET_MODEL_METHOD {
            return line(json!({
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "session/set_model",
                "params": {
                    "sessionId": self.session_id,
                    "modelId": model,
                },
            }));
        }
        self.config_model_line(model, request_id)
    }

    /// Sets the `model` configuration option; its answer carries every
    /// configuration option, the models offered among them.
    fn config_model_line(&self, model: &str, request_id: &str) -> String {
        line(json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "session/set_config_option",
            "params": {
                "sessionId": self.session_id,
                "configId": MODEL_CONFIG_ID,
                "value": model,
            },
        }))
    }

    /// The model the session runs, as it last said.
    pub fn current_model(&self) -> Option<&str> {
        self.current_model.as_deref()
    }
}

impl<F: AcpFlavor> DriverCodec for AcpCodec<F> {
    fn on_start(&mut self, session_id: &str, cwd: &str) -> Vec<String> {
        self.session_id = session_id.to_owned();
        self.cwd = cwd.to_owned();
        self.initialized = false;
        self.session_ready = false;
        self.deferred_requests.clear();
        self.config = None;
        self.waiting_config.clear();
        self.plan_request = None;
        vec![line(json!({
            "jsonrpc": "2.0",
            "id": INIT_REQUEST_ID,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                // The agent's subagents' updates, relayed apart
                // ([`subagent_task_of`]).
                "clientCapabilities": match F::NAMESPACE {
                    Some(ns) => json!({"_meta": {ns: {"subagentUpdates": true}}}),
                    None => json!({}),
                },
            },
        }))]
    }

    fn pending_writes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_out)
    }

    fn task_control(&self) -> Option<bool> {
        F::NAMESPACE.map(|_| self.task_control)
    }

    fn line(&mut self, text: &str) -> Vec<DriverEvent> {
        let Some(Value::Object(msg)) = js::parse(text) else {
            return Vec::new();
        };
        let method = msg.get("method").and_then(Value::as_str);
        let raw_id = msg.get("id");

        // 1. Server -> client notification (method, no id)
        if let (Some(method), None) = (method, raw_id) {
            let empty = Obj::new();
            let params = msg
                .get("params")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            // A subagent's: its own, never the turn's.
            if let Some(event) = subagent_event::<F>(method, params) {
                return vec![event];
            }
            if method == "session/update"
                && let Some(update) = params.get("update").and_then(Value::as_object)
            {
                return self.handle_update(update);
            }
            return Vec::new();
        }

        // 2. Server -> client request (method + id)
        if let (Some(method), Some(raw_id)) = (method, raw_id) {
            if method == "session/request_permission" {
                let empty = Obj::new();
                let params = msg
                    .get("params")
                    .and_then(Value::as_object)
                    .unwrap_or(&empty);
                return self.handle_permission_request(raw_id, params);
            }
            return Vec::new();
        }

        // 3. Server -> client response (id, result/error)
        let req_id = id_text(raw_id);
        if req_id.is_empty() {
            return Vec::new();
        }
        let error = msg.get("error").and_then(Value::as_object);
        let result = msg.get("result").and_then(Value::as_object);

        if req_id == INIT_REQUEST_ID {
            self.initialized = true;
            self.supports_images = result
                .and_then(|r| r.get("agentCapabilities"))
                .is_some_and(|caps| caps["promptCapabilities"]["image"] == true);
            self.task_control = F::NAMESPACE
                .zip(result)
                .is_some_and(|(ns, result)| offers_task_control(result, ns));
            if !self.session_id.is_empty() && self.session_id != UNNAMED_SESSION_ID {
                // An agent writes an existing conversation back as session
                // updates when it opens it: after its answer to
                // session/resume, where they cannot be told from the next
                // turn's, and before its answer to session/load. Load it
                // when it can, and leave those out.
                let (id, method) = if result.is_some_and(can_load_session) {
                    self.loading = true;
                    (LOAD_REQUEST_ID, "session/load")
                } else {
                    (RESUME_REQUEST_ID, "session/resume")
                };
                self.pending_out.push(line(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": method,
                    "params": {
                        "sessionId": self.session_id,
                        "cwd": self.cwd,
                        "mcpServers": self.mcp_servers,
                    },
                })));
            } else {
                self.pending_out.push(line(json!({
                    "jsonrpc": "2.0",
                    "id": NEW_REQUEST_ID,
                    "method": "session/new",
                    "params": {
                        "cwd": self.cwd,
                        "mcpServers": self.mcp_servers,
                    },
                })));
            }
            return Vec::new();
        }

        if req_id == RESUME_REQUEST_ID || req_id == LOAD_REQUEST_ID {
            self.loading = false;
            if error.is_some() {
                // Unknown or unresumable session: fall back to a fresh session.
                self.pending_out.push(line(json!({
                    "jsonrpc": "2.0",
                    "id": NEW_REQUEST_ID,
                    "method": "session/new",
                    "params": {
                        "cwd": self.cwd,
                        "mcpServers": self.mcp_servers,
                    },
                })));
                return Vec::new();
            }
            if let Some(res) = result {
                return self.handle_session_ready(res);
            }
            return Vec::new();
        }

        if req_id == MODE_REQUEST_ID {
            let started = self.started_mode.take();
            if error.is_some() {
                self.current_mode = started;
            }
            return Vec::new();
        }

        if req_id == NEW_REQUEST_ID {
            if let Some(res) = result {
                return self.handle_session_ready(res);
            }
            return self.finish_config(error.map(control_error_text));
        }

        if self.active_prompt_id.as_deref() == Some(req_id.as_str()) {
            let mut events = Vec::new();
            // Whether the turn said anything: a word, a thought, a tool.
            let said = self.text_open
                || self.block_index > 0
                || !self.text_buf.is_empty()
                || !self.tools.is_empty();
            self.take_user_replay(&mut events);
            self.close_text_block(&mut events);
            self.active_prompt_id = None;
            self.tools.clear();
            if let Some(interrupt_id) = self.pending_interrupt_id.take() {
                events.push(obj! {
                    "kind" => "control_response",
                    "request_id" => interrupt_id,
                    "error" => Value::Null,
                    "response" => obj! {},
                });
            }
            let (subtype, is_error, interrupted, err_text) = if let Some(err) = error {
                ("error", true, false, error_text(err))
            } else {
                let stop_reason = result
                    .and_then(|r| r.get("stopReason"))
                    .and_then(Value::as_str)
                    .unwrap_or("end_turn");
                let cancelled = stop_reason == "cancelled";
                (
                    if cancelled { "interrupted" } else { "success" },
                    false,
                    cancelled,
                    String::new(),
                )
            };
            let result_text = if !err_text.is_empty() {
                err_text
            } else {
                std::mem::take(&mut self.text_buf)
            };
            let mut ended = obj! {
                "kind" => "result",
                "subtype" => subtype,
                "is_error" => is_error,
                "text" => result_text,
                "interrupted" => interrupted,
                "session_id" => self.session_id.as_str(),
            };
            // A failed turn is said in the chat, whatever the agent says of
            // it: its own words when it explains nothing (maki's "rate
            // limited, try again in a moment").
            if let Some(err) = error {
                let turn_error = F::NAMESPACE
                    .and_then(|ns| turn_error_of(err, ns))
                    .unwrap_or_else(|| obj! {"kind" => "error", "message" => error_text(err)});
                ended.insert("turn_error".into(), Value::Object(turn_error));
            } else if F::SILENT_TURN_NOTICE && subtype == "success" && !said {
                ended.insert("silent".into(), Value::Bool(true));
            }
            events.push(ended);
            self.flush_buffered_prompts();
            return events;
        }

        // Control request responses (e.g. session/set_model).
        // Kimi Code 2.4 may report "default" on session/load while it
        // has actually restored Plan. Accept only its explicit confirmation
        // of *this* request, never a generic JSON-RPC internal error.
        if self.plan_request.as_deref() == Some(req_id.as_str()) {
            self.plan_request = None;
            if let Some(failure) = error
                && failure.get("code").and_then(Value::as_i64) == Some(-32603)
                && failure
                    .get("data")
                    .and_then(|d| d.get("details"))
                    .and_then(Value::as_str)
                    == Some("Already in plan mode")
                && let Some(mode) = self
                    .config
                    .as_mut()
                    .and_then(|c| c.response.as_mut())
                    .and_then(|config| config.get_mut("configOptions"))
                    .and_then(Value::as_array_mut)
                    .and_then(|options| options.iter_mut().find(|row| row["id"] == "mode"))
            {
                mode["currentValue"] = json!("plan");
                return vec![obj! {"kind" => "control_response", "request_id" => req_id}];
            }
        }
        let err_msg = error.map(control_error_text);
        if error.is_none()
            && let Some(data) = result
        {
            self.update_config(data);
        }
        let mut resp = result.cloned();
        // A refusal's JSON-RPC code, for who tells one apart (maki's
        // -32002 for a subagent it has not heard from yet).
        if let Some(code) = error
            .and_then(|err| err.get("code"))
            .and_then(Value::as_i64)
        {
            resp.get_or_insert_default()
                .insert("error_code".into(), Value::from(code));
        }
        if err_msg.is_none()
            && let Some(answer) = resp.as_mut()
            && let Some((current, offered)) = config_model(answer)
        {
            if !offered.is_empty() {
                self.available_models = offered;
                self.config_models = true;
            }
            if !current.is_empty() {
                self.current_model = Some(current);
            }
        }
        if self.list_request.as_deref() == Some(req_id.as_str()) {
            self.list_request = None;
            if let Some(answer) = resp.as_mut() {
                answer.insert("models".into(), Value::Array(self.available_models.clone()));
            }
        }
        if err_msg.is_none()
            && let Some(model) = resp
                .as_ref()
                .and_then(|r| r.get("modelId").or_else(|| r.get("model")))
                .and_then(Value::as_str)
        {
            self.current_model = Some(model.to_owned());
        }
        vec![obj! {
            "kind" => "control_response",
            "request_id" => req_id,
            "error" => err_msg,
            "response" => resp,
        }]
    }

    fn save(&self) -> Value {
        let mut state = json!({
            "initialized": self.initialized,
            "session_ready": self.session_ready,
            "loading": self.loading,
            "session_id": self.session_id,
            "cwd": self.cwd,
            "next_prompt_seq": self.next_prompt_seq,
            "active_prompt_id": self.active_prompt_id,
            "message_id": self.message_id,
            "block_index": self.block_index,
            "text_open": self.text_open,
            "current_model": self.current_model,
            "available_models": self.available_models,
            "config_models": self.config_models,
            "current_mode": self.current_mode,
            "context_used": self.context_used,
            "context_size": self.context_size,
            "mcp_servers": self.mcp_servers,
            "tools": self.tools,
            "task_control": self.task_control,
            "pending_prompts": self
                .pending_prompts
                .iter()
                .map(PendingPrompt::to_value)
                .collect::<Vec<_>>(),
        });
        if F::NEGOTIATE_IMAGES {
            state["supports_images"] = json!(self.supports_images);
        }
        state
    }

    fn restore(&mut self, state: &Value) {
        self.supports_images = state["supports_images"] == true;
        let Some(state) = state.as_object() else {
            return;
        };
        self.initialized = state
            .get("initialized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.session_ready = state
            .get("session_ready")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.loading = state
            .get("loading")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.session_id = js::sv(state.get("session_id")).to_owned();
        self.cwd = js::sv(state.get("cwd")).to_owned();
        self.next_prompt_seq = state
            .get("next_prompt_seq")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.active_prompt_id = state
            .get("active_prompt_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.message_id = js::sv(state.get("message_id")).to_owned();
        self.block_index = state
            .get("block_index")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.text_open = state
            .get("text_open")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.current_model = state
            .get("current_model")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.available_models = state
            .get("available_models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.config_models = state
            .get("config_models")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.current_mode = state
            .get("current_mode")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.context_used = state.get("context_used").and_then(Value::as_u64);
        self.context_size = state.get("context_size").and_then(Value::as_u64);
        self.mcp_servers = state
            .get("mcp_servers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.tools = state
            .get("tools")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        self.task_control = state.get("task_control").and_then(Value::as_bool) == Some(true);
        self.pending_prompts = state
            .get("pending_prompts")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(PendingPrompt::from_value).collect())
            .unwrap_or_default();
    }

    fn message(&mut self, message: &DriverMessage) -> Vec<String> {
        let pending = PendingPrompt {
            uuid: message.uuid.clone(),
            text: message.text.clone(),
            images: message.images.len(),
            blocks: prompt_blocks::<F>(message),
        };
        if !self.session_ready || self.active_prompt_id.is_some() {
            self.pending_prompts.push(pending);
            return Vec::new();
        }
        vec![self.encode_prompt(pending)]
    }

    fn hint(&mut self, hints: &CodecHints) {
        self.desired_mode = hints.mode.clone().filter(|mode| !mode.is_empty());
        self.mcp_servers = hints.mcp_servers.clone();
    }

    fn reviewed_mode(&self) -> Option<String> {
        let reviewed = F::REVIEWED_MODE?;
        (self.current_mode.as_deref() == Some(reviewed)).then(|| reviewed.to_owned())
    }

    fn interrupt(&mut self, request_id: &str) -> Vec<String> {
        self.pending_interrupt_id = Some(request_id.to_owned());
        vec![line(json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": {
                "sessionId": self.session_id,
            },
        }))]
    }

    fn answer(&mut self, request: &DriverEvent, answer: Option<&Value>) -> Vec<String> {
        let acp_id = request
            .get("acp_id")
            .cloned()
            .unwrap_or_else(|| request.get("request_id").cloned().unwrap_or(Value::Null));
        let options = request
            .get("options")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let find_option = |kinds: &[&str]| -> Option<String> {
            for kind in kinds {
                if let Some(id) = options.iter().find_map(|opt| {
                    let opt = opt.as_object()?;
                    (opt.get("kind").and_then(Value::as_str) == Some(*kind))
                        .then(|| opt.get("optionId").and_then(Value::as_str))
                        .flatten()
                        .map(str::to_owned)
                }) {
                    return Some(id);
                }
            }
            None
        };
        let word = answer.and_then(Value::as_str);
        let outcome = match word {
            Some("allow") => match find_option(&["allow_once", "allow_always"]) {
                Some(option_id) => json!({"outcome": "selected", "optionId": option_id}),
                None => json!({"outcome": "cancelled"}),
            },
            Some("always") => match find_option(&["allow_always", "allow_once"]) {
                Some(option_id) => json!({"outcome": "selected", "optionId": option_id}),
                None => json!({"outcome": "cancelled"}),
            },
            Some("deny") => match find_option(&["reject_once", "reject_always"]) {
                Some(option_id) => json!({"outcome": "selected", "optionId": option_id}),
                None => json!({"outcome": "cancelled"}),
            },
            _ => json!({"outcome": "cancelled"}),
        };
        vec![line(json!({
            "jsonrpc": "2.0",
            "id": acp_id,
            "result": {
                "outcome": outcome,
            },
        }))]
    }

    fn cached_control(&self, kind: &str) -> Option<ControlAnswer> {
        if kind == "get_config_options" {
            self.config.clone()
        } else {
            None
        }
    }

    fn request(&mut self, kind: &str, params: &Object, request_id: &str) -> Option<Vec<String>> {
        if !self.session_ready && needs_session(kind) {
            self.deferred_requests
                .push((kind.to_owned(), params.clone(), request_id.to_owned()));
            return Some(Vec::new());
        }
        match kind {
            "get_config_options" if F::LIVE_CONFIG => {
                self.waiting_config.push(request_id.to_owned());
                Some(vec![])
            }
            "set_config_option" if F::LIVE_CONFIG && self.session_ready => {
                if params.get("configId").and_then(Value::as_str) == Some("mode")
                    && params.get("value").and_then(Value::as_str) == Some("plan")
                {
                    self.plan_request = Some(request_id.to_owned());
                }
                Some(vec![line(json!({
                    "jsonrpc":"2.0", "id":request_id, "method":"session/set_config_option",
                    "params":{"sessionId":self.session_id,"configId":params.get("configId")?,"value":params.get("value")?},
                }))])
            }
            "set_model" => {
                let model = params.get("model").and_then(Value::as_str)?;
                Some(vec![self.set_model_line(model, request_id)])
            }
            // The models offered come with the answer to setting the model:
            // it is set to the one it runs.
            // An agent whose models are a configuration option lists them
            // the same way, even when another method switches the model.
            "list_models" if !F::SET_MODEL_METHOD || self.config_models => {
                let current = self.current_model.clone()?;
                self.list_request = Some(request_id.to_owned());
                Some(vec![self.config_model_line(&current, request_id)])
            }
            "task_send" | "task_state" | "task_stop" => {
                let ns = F::NAMESPACE.filter(|_| self.task_control)?;
                let task_id = params.get("task_id").and_then(Value::as_str)?;
                let op = kind.trim_start_matches("task_");
                let mut request = json!({"sessionId": self.session_id, "taskId": task_id});
                if kind == "task_send" {
                    request["text"] = json!(params.get("text").and_then(Value::as_str)?);
                    if let Some(interrupt) = params.get("interrupt").and_then(Value::as_bool) {
                        request["interrupt"] = json!(interrupt);
                    }
                }
                Some(vec![line(json!({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "method": format!("_{ns}/task/{op}"),
                    "params": request,
                }))])
            }
            "set_mode" => {
                let mode = params.get("mode").and_then(Value::as_str)?;
                self.current_mode = Some(mode.to_owned());
                Some(vec![line(json!({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "method": "session/set_mode",
                    "params": {
                        "sessionId": self.session_id,
                        "modeId": agent_mode::<F>(mode),
                    },
                }))])
            }
            _ => None,
        }
    }
}
