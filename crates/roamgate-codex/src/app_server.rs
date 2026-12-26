//! Codex's headless protocol: `codex app-server`, newline-delimited
//! JSON-RPC 2.0 on stdio (its v2 API, `codex app-server
//! generate-json-schema`).
//!
//! Why the app server and not `codex exec --json`: exec runs one prompt
//! and exits, with no approvals (it cannot ask), no steering and no
//! interrupt but a signal. The app server is what Codex's own IDE
//! extension and its TUI's daemon speak: one long-lived process holding a
//! thread (Codex's session, its rollout under `$CODEX_HOME/sessions`),
//! turns started, steered (`turn/steer`) and interrupted (`turn/interrupt`)
//! by request, every item streamed (`item/started`, deltas,
//! `item/completed`), approvals as requests to the client
//! (`item/commandExecution/requestApproval`,
//! `item/fileChange/requestApproval`, `item/permissions/requestApproval`),
//! questions (`item/tool/requestUserInput`), models listed (`model/list`)
//! and switched per turn, with the reasoning effort.
//!
//! A conversation opens its thread with `thread/resume` (else
//! `thread/start`, which names a new one): Codex writes the same rollout
//! its TUI does, so the pane hands over to `codex resume <id>` and back.
//! Roamgate's modes ([`MODES`]) are Codex's approval policy and sandbox:
//! `read-only`, `default` (the workspace sandbox, every escalation asked),
//! `auto` (the same, what Codex still asks judged by Roamgate's permission
//! reviewer first, as AGY's and maki's `auto` are) and `full-access`
//! (no sandbox, nothing asked).
//!
//! Codex's app server sets a turn's model, effort and policies with the
//! `turn/start` that runs it, so `/model`, `/effort` and `/mode` keep
//! their change for the next turn; `model/list` answers them, telling the
//! models Codex offers (and so whether the one asked for exists).

use std::sync::LazyLock;

use regex::Regex;
use roamgate_agents::js::{self, Obj};
use roamgate_agents::obj;
use roamgate_conversation::driver::{
    BoxFuture, CodecHints, CommandContext, CommandNotice, DriverCodec, DriverEvent, DriverMessage,
    DriverPrompt, HolderStartCommand, InputKind, ModelContext, ModelDriver, ModelSet, Object,
    ProtocolDriver, StartOptions, UNNAMED_SESSION_ID, WrittenMessage,
};
use roamgate_conversation::reviewer::ReviewClass;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::flags;

const INIT_ID: &str = "roamgate-codex-init";
const START_ID: &str = "roamgate-codex-start";
const RESUME_ID: &str = "roamgate-codex-resume";
const TURN_PREFIX: &str = "roamgate-codex-turn-";
const STEER_PREFIX: &str = "roamgate-codex-steer-";

/// Roamgate's `auto`: the workspace sandbox, what Codex still asks judged
/// by the permission reviewer first.
pub const AUTO_MODE: &str = "auto";
/// The workspace sandbox, every escalation asked.
pub const DEFAULT_MODE: &str = "default";
/// A read-only sandbox, every write asked.
pub const READ_ONLY_MODE: &str = "read-only";
/// No sandbox, nothing asked.
pub const FULL_ACCESS_MODE: &str = "full-access";
/// Where Codex sends its approval requests in Roamgate's modes: to the
/// client, never to Codex's own reviewer (`auto_review`, which a user's
/// config.toml may set): Roamgate's permission reviewer judges them in
/// `auto`, the user in the others.
const APPROVALS_REVIEWER: &str = "user";
/// The modes `/mode` switches between.
pub const MODES: [&str; 4] = [READ_ONLY_MODE, DEFAULT_MODE, AUTO_MODE, FULL_ACCESS_MODE];

/// The kind of an answer to one of Codex's requests, for the holder.
pub const ANSWER_KIND: &str = "codex_response";

/// Notifications Roamgate never reads: Codex is told not to send them.
const OPT_OUT: &[&str] = &[
    "turn/moderationMetadata",
    "thread/readState/changed",
    "remoteControl/status/changed",
    "item/commandExecution/outputDelta",
    "item/commandExecution/terminalInteraction",
    "item/fileChange/outputDelta",
    "command/exec/outputDelta",
    "process/outputDelta",
    "hook/started",
    "hook/completed",
    "fs/changed",
    "skills/changed",
    "app/list/updated",
];

/// A mode's approval policy and sandbox (`thread/start`'s `sandbox`).
fn policy_of(mode: &str) -> Option<(&'static str, &'static str)> {
    Some(match mode {
        READ_ONLY_MODE => ("on-request", "read-only"),
        DEFAULT_MODE | AUTO_MODE => ("on-request", "workspace-write"),
        FULL_ACCESS_MODE => ("never", "danger-full-access"),
        _ => return None,
    })
}

/// A mode's sandbox as `turn/start`'s `sandboxPolicy`.
fn sandbox_policy(sandbox: &str) -> Value {
    match sandbox {
        "read-only" => json!({"type": "readOnly", "networkAccess": false}),
        "danger-full-access" => json!({"type": "dangerFullAccess"}),
        _ => json!({
            "type": "workspaceWrite",
            "writableRoots": [],
            "networkAccess": false,
            "excludeTmpdirEnvVar": false,
            "excludeSlashTmp": false,
        }),
    }
}

fn line(value: Value) -> String {
    js::stringify(&value)
}

fn id_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn request(id: &str, method: &str, params: Value) -> String {
    line(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
}

/// A user message waiting to be written: its uuid, text, image count and
/// `turn/start` input.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Prompt {
    uuid: String,
    text: String,
    images: usize,
    input: Vec<Value>,
}

fn input_of(message: &DriverMessage) -> Vec<Value> {
    let mut input = Vec::new();
    let text = |text: &str| json!({"type": "text", "text": text, "text_elements": []});
    for prelude in message.prelude.iter().filter(|p| !p.is_empty()) {
        input.push(text(prelude));
    }
    if !message.text.is_empty() {
        input.push(text(&message.text));
    }
    for image in &message.images {
        match (&image.media_type, &image.data) {
            (Some(media_type), Some(data)) => input.push(json!({
                "type": "image",
                "url": format!("data:{media_type};base64,{data}"),
            })),
            _ if !image.path.is_empty() => {
                input.push(json!({"type": "localImage", "path": image.path}));
            }
            _ => {}
        }
    }
    if input.is_empty() {
        input.push(text(""));
    }
    input
}

/// A control request waiting for its answer (`model/list`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Control {
    kind: String,
    value: String,
}

/// What the codec knows, saved for the reader after this one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct State {
    initialized: bool,
    ready: bool,
    thread_id: String,
    cwd: String,
    seq: u64,
    /// The `turn/start` waiting for its answer.
    turn_request: Option<String>,
    /// The running turn, once Codex named it.
    turn_id: Option<String>,
    /// A turn was asked for and has not completed.
    turn_open: bool,
    /// The user message the chat is told of once Codex took it.
    replay: Option<Prompt>,
    prompts: Vec<Prompt>,
    /// Steered messages, by their request's id.
    steers: Obj,
    /// The control request a Stop waits on.
    interrupt: Option<String>,
    interrupt_sent: bool,
    message_id: String,
    block_index: u64,
    /// The turn's text items (agent messages, plans), by item id: their
    /// block and whether a delta told their text.
    texts: Obj,
    /// The turn's tool items, by item id: their block, name, input, kind
    /// and the paths an edit touches.
    tools: Obj,
    /// The turn's last message: its result.
    last_text: String,
    /// What the turn failed with, from an `error` notification.
    last_error: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    /// The models Codex offers, as `model/list` answers them.
    models: Vec<Value>,
    mode: Option<String>,
    desired_mode: Option<String>,
    /// What the next `turn/start` changes: model, effort, policies.
    overrides: Obj,
    controls: Obj,
    /// `thread/start`'s and `thread/resume`'s `config` (Roamgate's MCP
    /// server).
    config: Obj,
    context_used: Option<u64>,
    context_size: Option<u64>,
}

/// Stateful JSON-RPC codec of `codex app-server`.
#[derive(Clone, Debug, Default)]
pub struct CodexCodec {
    st: State,
    out: Vec<String>,
}

static SHELL_WRAP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:/usr)?(?:/bin/)?(?:ba|z)?sh -l?c (?s)(.+)$").expect("shell wrapper")
});

/// A command as the model wrote it: Codex runs it through `bash -lc
/// '...'`, which is left out.
pub fn unwrap_shell(command: &str) -> String {
    let Some(found) = SHELL_WRAP.captures(command) else {
        return command.to_owned();
    };
    let quoted = found[1].trim();
    if let Some(inner) = quoted
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return inner.replace("'\\''", "'");
    }
    if let Some(inner) = quoted
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    quoted.to_owned()
}

/// A file change as Codex's own `apply_patch` reads it.
fn patch_of(changes: &[Value]) -> String {
    let mut patch = String::from("*** Begin Patch\n");
    for change in changes {
        let path = js::sv(change.get("path"));
        let kind = change
            .get("kind")
            .and_then(|kind| kind.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("update");
        let verb = match kind {
            "add" => "Add",
            "delete" => "Delete",
            _ => "Update",
        };
        patch.push_str(&format!("*** {verb} File: {path}\n"));
        if let Some(to) = change
            .get("kind")
            .and_then(|kind| kind.get("move_path"))
            .and_then(Value::as_str)
        {
            patch.push_str(&format!("*** Move to: {to}\n"));
        }
        let diff = js::sv(change.get("diff"));
        if !diff.is_empty() {
            patch.push_str(diff);
            if !diff.ends_with('\n') {
                patch.push('\n');
            }
        }
    }
    patch.push_str("*** End Patch");
    patch
}

fn snake(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A tool item's name, input, kind ("execute", "read", "search", "edit",
/// "mcp", "agent", "other") and the paths an edit touches; None: not a
/// tool.
fn tool_of(item: &Obj) -> Option<(String, Value, &'static str, Vec<String>)> {
    let kind = js::sv(item.get("type"));
    Some(match kind {
        "commandExecution" => {
            let command = unwrap_shell(js::sv(item.get("command")));
            let actions = item
                .get("commandActions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let reads = !actions.is_empty()
                && actions.iter().all(|action| {
                    matches!(js::sv(action.get("type")), "read" | "listFiles" | "search")
                });
            (
                "Bash".into(),
                json!({"command": command}),
                if reads { "read" } else { "execute" },
                Vec::new(),
            )
        }
        "fileChange" => {
            let changes = item
                .get("changes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let paths = changes
                .iter()
                .map(|change| js::sv(change.get("path")).to_owned())
                .filter(|path| !path.is_empty())
                .collect();
            (
                "apply_patch".into(),
                json!({"input": patch_of(&changes)}),
                "edit",
                paths,
            )
        }
        "mcpToolCall" => (
            format!(
                "mcp__{}__{}",
                js::sv(item.get("server")),
                js::sv(item.get("tool"))
            ),
            item.get("arguments").cloned().unwrap_or_else(|| json!({})),
            "mcp",
            Vec::new(),
        ),
        "dynamicToolCall" => (
            js::sv(item.get("tool")).to_owned(),
            item.get("arguments").cloned().unwrap_or_else(|| json!({})),
            "other",
            Vec::new(),
        ),
        "webSearch" => (
            "WebSearch".into(),
            json!({"query": js::sv(item.get("query"))}),
            "search",
            Vec::new(),
        ),
        "imageView" => (
            "view_image".into(),
            json!({"path": js::sv(item.get("path"))}),
            "read",
            Vec::new(),
        ),
        "collabAgentToolCall" => {
            let mut input = obj! {
                "message" => item.get("prompt").and_then(Value::as_str),
                "model" => item.get("model").and_then(Value::as_str),
            };
            if let Some(receivers) = item.get("receiverThreadIds").filter(|v| v.is_array()) {
                input.insert("agents".into(), receivers.clone());
            }
            (
                snake(js::sv(item.get("tool"))),
                Value::Object(input),
                "agent",
                Vec::new(),
            )
        }
        "subAgentActivity" => {
            let path = js::sv(item.get("agentPath"));
            let name = path.rsplit('/').next().unwrap_or(path);
            (
                "spawn_agent".into(),
                Value::Object(obj! {
                    "message" => name,
                    "agent" => (!path.is_empty()).then_some(path),
                    "agent_thread" => js::sv(item.get("agentThreadId")),
                    "model" => item.get("model").and_then(Value::as_str),
                }),
                "agent",
                Vec::new(),
            )
        }
        "imageGeneration" => ("image_generation".into(), json!({}), "other", Vec::new()),
        _ => return None,
    })
}

fn text_of_content(items: &[Value]) -> String {
    items
        .iter()
        .filter_map(|item| {
            item.get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| item.as_str().map(str::to_owned))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A completed tool item's result text and whether it failed.
fn tool_result(item: &Obj) -> (String, bool) {
    let status = js::sv(item.get("status"));
    let failed = matches!(status, "failed" | "declined");
    match js::sv(item.get("type")) {
        "commandExecution" => {
            let output = js::trim(js::sv(item.get("aggregatedOutput"))).to_owned();
            let code = item.get("exitCode").and_then(Value::as_i64);
            let text = if !output.is_empty() {
                output
            } else if status == "declined" {
                "Declined".into()
            } else if let Some(code) = code {
                format!("Exit code: {code}")
            } else {
                String::new()
            };
            (text, failed || code.is_some_and(|code| code != 0))
        }
        "fileChange" => {
            let text = match status {
                "declined" => "Declined".to_owned(),
                "failed" => "The patch did not apply".to_owned(),
                _ => "Applied".to_owned(),
            };
            (text, failed)
        }
        "mcpToolCall" => {
            if let Some(error) = item.get("error").filter(|e| !e.is_null()) {
                return (js::sv(error.get("message")).to_owned(), true);
            }
            let content = item
                .get("result")
                .and_then(|result| result.get("content"))
                .and_then(Value::as_array)
                .map(|items| text_of_content(items))
                .unwrap_or_default();
            (content, failed)
        }
        "dynamicToolCall" => {
            let content = item
                .get("contentItems")
                .and_then(Value::as_array)
                .map(|items| text_of_content(items))
                .unwrap_or_default();
            (
                content,
                failed || item.get("success") == Some(&Value::Bool(false)),
            )
        }
        "collabAgentToolCall" => {
            let states = item
                .get("agentsStates")
                .and_then(Value::as_object)
                .map(|states| {
                    states
                        .iter()
                        .map(|(id, state)| {
                            let status = state
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("unknown");
                            match state.get("message").and_then(Value::as_str) {
                                Some(message) if !message.is_empty() => {
                                    format!("{id}: {status}: {message}")
                                }
                                _ => format!("{id}: {status}"),
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            (states, failed)
        }
        _ => (String::new(), failed),
    }
}

/// The text of a Codex error (`TurnError`) and its kind
/// (`codexErrorInfo`'s name).
fn error_text(error: Option<&Value>) -> (String, String) {
    let Some(error) = error.filter(|e| !e.is_null()) else {
        return (String::new(), String::new());
    };
    let message = js::sv(error.get("message")).to_owned();
    let info = match error.get("codexErrorInfo") {
        Some(Value::String(kind)) => kind.clone(),
        Some(Value::Object(kind)) => kind.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    };
    (message, info)
}

/// The questions of `item/tool/requestUserInput`, as the chat asks them
/// (`AgentQuestion`s).
fn questions_of(params: &Obj) -> Vec<Value> {
    params
        .get("questions")
        .and_then(Value::as_array)
        .map(|questions| {
            questions
                .iter()
                .filter_map(|question| {
                    let text = js::sv(question.get("question"));
                    if text.is_empty() {
                        return None;
                    }
                    let options: Vec<Value> = question
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|options| {
                            options
                                .iter()
                                .map(|option| {
                                    Value::Object(obj! {
                                        "label" => js::sv(option.get("label")),
                                        "description" => option.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(Value::Object(obj! {
                        "question" => text,
                        "header" => question.get("header").and_then(Value::as_str).filter(|h| !h.is_empty()),
                        "options" => options,
                        "multiSelect" => false,
                    }))
                })
                .collect()
        })
        .unwrap_or_default()
}

impl CodexCodec {
    fn next_id(&mut self, prefix: &str) -> String {
        self.st.seq += 1;
        format!("{prefix}{}", self.st.seq)
    }

    /// `thread/start`'s and `thread/resume`'s settings: the directory,
    /// the mode's policies, Roamgate's MCP server.
    fn thread_params(&self) -> Obj {
        let mut params = obj! {"cwd" => self.st.cwd.as_str()};
        if let Some((approval, sandbox)) = self.st.mode.as_deref().and_then(policy_of) {
            params.insert("approvalPolicy".into(), json!(approval));
            params.insert("approvalsReviewer".into(), json!(APPROVALS_REVIEWER));
            params.insert("sandbox".into(), json!(sandbox));
        }
        if !self.st.config.is_empty() {
            params.insert("config".into(), Value::Object(self.st.config.clone()));
        }
        params
    }

    fn start_thread(&mut self) {
        let params = self.thread_params();
        self.out
            .push(request(START_ID, "thread/start", Value::Object(params)));
    }

    fn encode_turn(&mut self, prompt: Prompt) -> String {
        let id = self.next_id(TURN_PREFIX);
        self.st.turn_request = Some(id.clone());
        self.st.turn_open = true;
        self.st.turn_id = None;
        self.st.message_id = format!("codex-msg-{}", self.st.seq);
        self.st.block_index = 0;
        self.st.texts.clear();
        self.st.tools.clear();
        self.st.last_text.clear();
        self.st.last_error = None;
        let mut params = obj! {
            "threadId" => self.st.thread_id.as_str(),
            "input" => prompt.input.clone(),
            "clientUserMessageId" => prompt.uuid.as_str(),
        };
        for (key, value) in std::mem::take(&mut self.st.overrides) {
            params.insert(key, value);
        }
        self.st.replay = Some(prompt);
        request(&id, "turn/start", Value::Object(params))
    }

    fn flush_prompts(&mut self) {
        if !self.st.ready || self.st.turn_open || self.st.prompts.is_empty() {
            return;
        }
        let next = self.st.prompts.remove(0);
        let encoded = self.encode_turn(next);
        self.out.push(encoded);
    }

    fn take_replay(&mut self, events: &mut Vec<DriverEvent>) {
        if let Some(prompt) = self.st.replay.take() {
            events.push(replay_event(&prompt));
        }
    }

    fn ready(&mut self, result: &Obj) -> Vec<DriverEvent> {
        let thread = result.get("thread").and_then(Value::as_object);
        if let Some(id) = thread
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            self.st.thread_id = id.to_owned();
        }
        if let Some(model) = result
            .get("model")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        {
            self.st.model = Some(model.to_owned());
        }
        if let Some(effort) = result
            .get("reasoningEffort")
            .and_then(Value::as_str)
            .filter(|e| !e.is_empty())
        {
            self.st.effort = Some(effort.to_owned());
        }
        self.st.ready = true;
        // A local tab can open its picker or restore its settings as
        // soon as the process starts, before the thread is initialized.
        for (id, control) in &self.st.controls {
            if control["kind"] != "compact" {
                self.out.push(request(id, "model/list", json!({})));
            }
        }
        self.flush_prompts();
        vec![obj! {
            "kind" => "init",
            "session_id" => self.st.thread_id.as_str(),
            "cwd" => self.st.cwd.as_str(),
            "model" => self.st.model.clone(),
        }]
    }

    fn open_block(&mut self) -> f64 {
        let index = self.st.block_index as f64;
        self.st.block_index += 1;
        index
    }

    fn ensure_message_id(&mut self) {
        if self.st.message_id.is_empty() {
            self.st.seq += 1;
            self.st.message_id = format!("codex-msg-{}", self.st.seq);
        }
    }

    fn text_started(&mut self, id: &str, events: &mut Vec<DriverEvent>) -> f64 {
        if let Some(index) = self
            .st
            .texts
            .get(id)
            .and_then(|text| text.get("index"))
            .and_then(Value::as_f64)
        {
            return index;
        }
        self.ensure_message_id();
        let index = self.open_block();
        self.st
            .texts
            .insert(id.to_owned(), json!({"index": index, "told": false}));
        events.push(obj! {
            "kind" => "block_start",
            "message_id" => self.st.message_id.as_str(),
            "index" => index,
            "block" => "text",
        });
        index
    }

    fn text_delta(&mut self, id: &str, delta: &str, events: &mut Vec<DriverEvent>) {
        if delta.is_empty() {
            return;
        }
        let index = self.text_started(id, events);
        if let Some(Value::Object(text)) = self.st.texts.get_mut(id) {
            text.insert("told".into(), Value::Bool(true));
        }
        events.push(obj! {
            "kind" => "delta",
            "message_id" => self.st.message_id.as_str(),
            "index" => index,
            "text" => delta,
        });
    }

    fn text_completed(&mut self, id: &str, text: &str, events: &mut Vec<DriverEvent>) {
        let index = self.text_started(id, events);
        let told = self
            .st
            .texts
            .get(id)
            .and_then(|t| t.get("told"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !told && !text.is_empty() {
            events.push(obj! {
                "kind" => "delta",
                "message_id" => self.st.message_id.as_str(),
                "index" => index,
                "text" => text,
            });
        }
        if let Some(Value::Object(open)) = self.st.texts.get_mut(id) {
            if open.get("closed") == Some(&Value::Bool(true)) {
                return;
            }
            open.insert("closed".into(), Value::Bool(true));
        }
        events.push(obj! {
            "kind" => "block_stop",
            "message_id" => self.st.message_id.as_str(),
            "index" => index,
        });
        if !text.is_empty() {
            self.st.last_text = text.to_owned();
        }
    }

    fn tool_started(&mut self, item: &Obj, events: &mut Vec<DriverEvent>) {
        let id = js::sv(item.get("id")).to_owned();
        let Some((name, input, kind, paths)) = tool_of(item) else {
            return;
        };
        if let Some(Value::Object(known)) = self.st.tools.get_mut(&id) {
            // Told again with what it has now (a file change's patch).
            if known.get("input") == Some(&input) {
                return;
            }
            known.insert("input".into(), input.clone());
            events.push(obj! {
                "kind" => "tool_use",
                "message_id" => known.get("message_id").cloned(),
                "index" => known.get("index").cloned(),
                "tool_use_id" => id.as_str(),
                "name" => name.as_str(),
                "input" => input,
            });
            return;
        }
        self.ensure_message_id();
        let index = self.open_block();
        self.st.tools.insert(
            id.clone(),
            json!({
                "index": index,
                "name": name,
                "input": input,
                "kind": kind,
                "paths": paths,
                "message_id": self.st.message_id,
            }),
        );
        events.push(obj! {
            "kind" => "block_start",
            "message_id" => self.st.message_id.as_str(),
            "index" => index,
            "block" => "tool_use",
            "tool_use_id" => id.as_str(),
            "name" => name.as_str(),
        });
        events.push(obj! {
            "kind" => "tool_use",
            "message_id" => self.st.message_id.as_str(),
            "index" => index,
            "tool_use_id" => id.as_str(),
            "name" => name.as_str(),
            "input" => input,
        });
    }

    fn item_started(&mut self, item: &Obj, events: &mut Vec<DriverEvent>) {
        let id = js::sv(item.get("id")).to_owned();
        match js::sv(item.get("type")) {
            "agentMessage" | "plan" => {
                self.text_started(&id, events);
            }
            "subAgentActivity" if js::sv(item.get("kind")) == "started" => {
                self.tool_started(item, events);
            }
            "userMessage" | "hookPrompt" | "reasoning" | "enteredReviewMode"
            | "exitedReviewMode" | "contextCompaction" | "sleep" | "subAgentActivity" => {}
            _ => self.tool_started(item, events),
        }
    }

    /// A subagent's end (`subAgentActivity` other than `started`): the
    /// result of the spawn that started it.
    fn subagent_ended(&mut self, item: &Obj, events: &mut Vec<DriverEvent>) {
        let thread = js::sv(item.get("agentThreadId"));
        let Some(id) = self
            .st
            .tools
            .iter()
            .find(|(_, tool)| {
                !thread.is_empty()
                    && js::sv(
                        tool.get("input")
                            .and_then(|input| input.get("agent_thread")),
                    ) == thread
                    && tool.get("ended") != Some(&Value::Bool(true))
            })
            .map(|(id, _)| id.clone())
        else {
            return;
        };
        if let Some(Value::Object(tool)) = self.st.tools.get_mut(&id) {
            tool.insert("ended".into(), Value::Bool(true));
        }
        let kind = js::sv(item.get("kind"));
        events.push(obj! {
            "kind" => "tool_result",
            "tool_use_id" => id.as_str(),
            "is_error" => matches!(kind, "failed" | "errored" | "error"),
            "text" => kind,
        });
    }

    fn item_completed(&mut self, item: &Obj, events: &mut Vec<DriverEvent>) {
        let id = js::sv(item.get("id")).to_owned();
        match js::sv(item.get("type")) {
            "agentMessage" | "plan" => {
                let text = js::sv(item.get("text")).to_owned();
                self.text_completed(&id, &text, events);
            }
            "contextCompaction" => events.push(obj! {"kind" => "compact_boundary"}),
            "subAgentActivity" => {
                if js::sv(item.get("kind")) == "started" {
                    self.tool_started(item, events);
                } else {
                    self.subagent_ended(item, events);
                }
            }
            "userMessage" | "hookPrompt" | "reasoning" | "enteredReviewMode"
            | "exitedReviewMode" | "sleep" => {}
            _ => {
                if tool_of(item).is_none() {
                    return;
                }
                self.tool_started(item, events);
                let (text, is_error) = tool_result(item);
                events.push(obj! {
                    "kind" => "tool_result",
                    "tool_use_id" => id.as_str(),
                    "is_error" => is_error,
                    "text" => text,
                });
            }
        }
    }

    fn close_texts(&mut self, events: &mut Vec<DriverEvent>) {
        let open: Vec<(String, f64)> = self
            .st
            .texts
            .iter()
            .filter(|(_, text)| text.get("closed") != Some(&Value::Bool(true)))
            .filter_map(|(id, text)| Some((id.clone(), text.get("index")?.as_f64()?)))
            .collect();
        for (id, index) in open {
            if let Some(Value::Object(text)) = self.st.texts.get_mut(&id) {
                text.insert("closed".into(), Value::Bool(true));
            }
            events.push(obj! {
                "kind" => "block_stop",
                "message_id" => self.st.message_id.as_str(),
                "index" => index,
            });
        }
    }

    fn turn_completed(&mut self, turn: Option<&Obj>) -> Vec<DriverEvent> {
        let mut events = Vec::new();
        self.take_replay(&mut events);
        self.close_texts(&mut events);
        let status = turn.map_or("completed", |turn| js::sv(turn.get("status")));
        let (error, _) = error_text(turn.and_then(|turn| turn.get("error")));
        let error = if error.is_empty() {
            self.st.last_error.take().unwrap_or_default()
        } else {
            error
        };
        if let Some(interrupt) = self.st.interrupt.take() {
            self.st.interrupt_sent = false;
            events.push(obj! {
                "kind" => "control_response",
                "request_id" => interrupt,
                "error" => Value::Null,
                "response" => obj! {},
            });
        }
        let interrupted = status == "interrupted";
        let failed = status == "failed";
        let text = if failed && !error.is_empty() {
            error
        } else {
            std::mem::take(&mut self.st.last_text)
        };
        events.push(obj! {
            "kind" => "result",
            "subtype" => if interrupted { "interrupted" } else if failed { "error" } else { "success" },
            "is_error" => failed,
            "text" => text,
            "interrupted" => interrupted,
            "session_id" => self.st.thread_id.as_str(),
        });
        self.st.turn_open = false;
        self.st.turn_id = None;
        self.st.turn_request = None;
        self.st.texts.clear();
        self.st.tools.clear();
        self.flush_prompts();
        events
    }

    fn notification(&mut self, method: &str, params: &Obj) -> Vec<DriverEvent> {
        let mut events = Vec::new();
        // A subagent's thread streams on the same connection: its turns
        // and items are its own chat's (a task's), never this one's.
        let thread = js::sv(params.get("threadId"));
        if !thread.is_empty()
            && !self.st.thread_id.is_empty()
            && self.st.thread_id != UNNAMED_SESSION_ID
            && thread != self.st.thread_id
        {
            return events;
        }
        let item = params.get("item").and_then(Value::as_object);
        match method {
            "turn/started" => {
                let id = params
                    .get("turn")
                    .and_then(|turn| turn.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if !self.st.turn_open {
                    // A turn Roamgate did not start (another client of
                    // the thread): the chat follows it.
                    self.st.turn_open = true;
                    self.st.seq += 1;
                    self.st.message_id = format!("codex-msg-{}", self.st.seq);
                    self.st.block_index = 0;
                    events.push(obj! {"kind" => "status", "status" => "requesting"});
                }
                if id.is_some() {
                    self.st.turn_id = id;
                }
                self.send_deferred_interrupt();
            }
            "item/started" => {
                self.take_replay(&mut events);
                if let Some(item) = item {
                    self.item_started(item, &mut events);
                }
            }
            "item/completed" => {
                self.take_replay(&mut events);
                if let Some(item) = item {
                    self.item_completed(item, &mut events);
                }
            }
            "item/agentMessage/delta" | "item/plan/delta" => {
                self.take_replay(&mut events);
                let id = js::sv(params.get("itemId")).to_owned();
                self.text_delta(&id, js::sv(params.get("delta")), &mut events);
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let delta = js::sv(params.get("delta"));
                if !delta.is_empty() {
                    events.push(obj! {
                        "kind" => "thinking",
                        "tokens" => (delta.len() / 4).max(1) as f64,
                    });
                }
            }
            "turn/plan/updated" => {
                let plan = params
                    .get("plan")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let turn = js::sv(params.get("turnId"));
                let item = obj! {
                    "type" => "plan_update",
                    "id" => format!("plan-{turn}"),
                };
                let id = js::sv(item.get("id")).to_owned();
                let input = json!({"plan": plan, "explanation": params.get("explanation")});
                if !self.st.tools.contains_key(&id) {
                    self.ensure_message_id();
                    let index = self.open_block();
                    self.st.tools.insert(
                        id.clone(),
                        json!({"index": index, "name": "update_plan", "input": input, "kind": "other", "paths": [], "message_id": self.st.message_id}),
                    );
                    events.push(obj! {
                        "kind" => "block_start",
                        "message_id" => self.st.message_id.as_str(),
                        "index" => index,
                        "block" => "tool_use",
                        "tool_use_id" => id.as_str(),
                        "name" => "update_plan",
                    });
                }
                let index = self
                    .st
                    .tools
                    .get(&id)
                    .and_then(|tool| tool.get("index"))
                    .cloned();
                events.push(obj! {
                    "kind" => "tool_use",
                    "message_id" => self.st.message_id.as_str(),
                    "index" => index,
                    "tool_use_id" => id.as_str(),
                    "name" => "update_plan",
                    "input" => input,
                });
            }
            "turn/completed" => {
                let turn = params.get("turn").and_then(Value::as_object);
                return self.turn_completed(turn);
            }
            "thread/tokenUsage/updated" => {
                let usage = params.get("tokenUsage");
                let used = usage
                    .and_then(|u| u.get("last"))
                    .and_then(|last| last.get("totalTokens"))
                    .and_then(Value::as_u64);
                let size = usage
                    .and_then(|u| u.get("modelContextWindow"))
                    .and_then(Value::as_u64);
                if let (Some(used), Some(size)) = (used, size)
                    && size > 0
                {
                    self.st.context_used = Some(used);
                    self.st.context_size = Some(size);
                    events.push(obj! {
                        "kind" => "context_usage",
                        "used" => used as f64,
                        "size" => size as f64,
                    });
                }
            }
            "error" => {
                let (message, kind) = error_text(params.get("error"));
                if params.get("willRetry") == Some(&Value::Bool(true)) {
                    events.push(obj! {
                        "kind" => "api_retry",
                        "error" => message,
                    });
                } else {
                    if kind == "unauthorized" {
                        events
                            .push(obj! {"kind" => "api_error", "error" => "authentication_failed"});
                    }
                    self.st.last_error = Some(message);
                }
            }
            "serverRequest/resolved" => {
                events.push(obj! {
                    "kind" => "permission_cancel",
                    "request_id" => id_text(params.get("requestId")),
                });
            }
            "model/rerouted" => {
                if let Some(model) = params
                    .get("toModel")
                    .or_else(|| params.get("model"))
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
                {
                    self.st.model = Some(model.to_owned());
                    events.push(obj! {"kind" => "model", "model" => model});
                }
            }
            "thread/compacted" => events.push(obj! {"kind" => "compact_boundary"}),
            _ => {}
        }
        events
    }

    fn send_deferred_interrupt(&mut self) {
        if let (Some(interrupt), Some(turn), false) = (
            self.st.interrupt.clone(),
            self.st.turn_id.clone(),
            self.st.interrupt_sent,
        ) {
            self.st.interrupt_sent = true;
            self.out.push(request(
                &interrupt,
                "turn/interrupt",
                json!({"threadId": self.st.thread_id, "turnId": turn}),
            ));
        }
    }

    /// A request of Codex to the client: an approval, a question.
    fn server_request(&mut self, method: &str, raw_id: &Value, params: &Obj) -> Vec<DriverEvent> {
        let request_id = id_text(Some(raw_id));
        let item_id = js::sv(params.get("itemId")).to_owned();
        let tracked = self.st.tools.get(&item_id).and_then(Value::as_object);
        let base = |tool: &str, input: Value, kind: &str, can_always: bool| -> Obj {
            obj! {
                "kind" => "permission_request",
                "request_id" => request_id.as_str(),
                "codex_id" => raw_id.clone(),
                "method" => method,
                "tool_name" => tool,
                "input" => input,
                "tool_use_id" => (!item_id.is_empty()).then_some(item_id.as_str()),
                "can_always" => can_always,
                "requires_user_interaction" => false,
                "tool_kind" => kind,
            }
        };
        let mut event = match method {
            "item/commandExecution/requestApproval" | "execCommandApproval" => {
                let command = params
                    .get("command")
                    .map(|command| match command {
                        Value::Array(words) => words
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" "),
                        other => js::sv(Some(other)).to_owned(),
                    })
                    .map(|command| unwrap_shell(&command))
                    .or_else(|| {
                        tracked
                            .and_then(|tool| tool.get("input"))
                            .and_then(|input| input.get("command"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let mut input = obj! {"command" => command};
                if let Some(reason) = params
                    .get("reason")
                    .and_then(Value::as_str)
                    .filter(|r| !r.is_empty())
                {
                    input.insert("description".into(), json!(reason));
                }
                if let Some(host) = params
                    .get("networkApprovalContext")
                    .and_then(|context| context.get("host"))
                    .and_then(Value::as_str)
                {
                    input.insert("network_host".into(), json!(host));
                }
                let decisions = params
                    .get("availableDecisions")
                    .and_then(Value::as_array)
                    .cloned();
                let can_always = decisions.as_ref().is_none_or(|decisions| {
                    decisions.iter().any(|decision| {
                        decision.as_str() == Some("acceptForSession")
                            || decision
                                .as_object()
                                .is_some_and(|d| d.contains_key("acceptWithExecpolicyAmendment"))
                    })
                });
                let kind = tracked
                    .and_then(|tool| tool.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("execute")
                    .to_owned();
                let mut event = base("Bash", Value::Object(input), &kind, can_always);
                if let Some(decisions) = decisions {
                    event.insert("decisions".into(), Value::Array(decisions));
                }
                event
            }
            "item/fileChange/requestApproval" | "applyPatchApproval" => {
                let input = tracked
                    .and_then(|tool| tool.get("input"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let mut event = base("apply_patch", input, "edit", true);
                let mut paths: Vec<Value> = tracked
                    .and_then(|tool| tool.get("paths"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(root) = params.get("grantRoot").and_then(Value::as_str) {
                    // Writes anywhere under a root: never inside alone.
                    paths.push(json!(root));
                    paths.push(json!("/"));
                }
                event.insert("locations".into(), Value::Array(paths));
                event
            }
            "item/permissions/requestApproval" => base(
                "Permissions",
                json!({
                    "reason": params.get("reason"),
                    "permissions": params.get("permissions"),
                }),
                "other",
                true,
            ),
            "item/tool/requestUserInput" => {
                let questions = questions_of(params);
                let mut event = base(
                    "AskUserQuestion",
                    json!({"questions": questions}),
                    "question",
                    false,
                );
                event.insert("questions".into(), Value::Array(questions));
                event.insert(
                    "question_ids".into(),
                    Value::Array(
                        params
                            .get("questions")
                            .and_then(Value::as_array)
                            .map(|qs| {
                                qs.iter()
                                    .map(|q| {
                                        json!({"id": q.get("id"), "question": q.get("question")})
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    ),
                );
                event
            }
            "mcpServer/elicitation/request" => {
                let server = js::sv(params.get("serverName"));
                base(
                    &format!("mcp__{server}"),
                    json!({
                        "message": params.get("message"),
                        "url": params.get("url"),
                    }),
                    "mcp",
                    false,
                )
            }
            _ => {
                // Nothing Roamgate answers (dynamic tools, token
                // refreshes): Codex is told so rather than left waiting.
                self.out.push(line(json!({
                    "jsonrpc": "2.0",
                    "id": raw_id,
                    "error": {"code": -32601, "message": format!("Roamgate does not handle {method}")},
                })));
                return Vec::new();
            }
        };
        if method == "item/commandExecution/requestApproval" || method == "execCommandApproval" {
            event.insert("locations".into(), json!([]));
        }
        vec![event]
    }

    fn control_answer(&mut self, id: &str, result: Option<&Obj>, error: Option<String>) -> Obj {
        let control = self
            .st
            .controls
            .shift_remove(id)
            .and_then(|control| serde_json::from_value::<Control>(control).ok())
            .unwrap_or_default();
        if let Some(models) = result
            .and_then(|result| result.get("data"))
            .and_then(Value::as_array)
        {
            self.st.models = models.clone();
        }
        let listed = |models: &[Value], value: &str| {
            models.is_empty()
                || models.iter().any(|model| {
                    js::sv(model.get("id")) == value || js::sv(model.get("model")) == value
                })
        };
        let answer = |error: Option<String>, response: Option<Obj>| {
            obj! {
                "kind" => "control_response",
                "request_id" => id,
                "error" => error,
                "response" => response,
            }
        };
        if let Some(error) = error {
            return answer(Some(error), None);
        }
        match control.kind.as_str() {
            "list_models" => answer(None, Some(obj! {"models" => self.chat_models()})),
            "model_options" => answer(
                None,
                Some(obj! {
                    "models" => self.st.models.clone(),
                    "model" => self.st.model.clone(),
                    "effort" => self.st.effort.clone(),
                }),
            ),
            "set_model" => {
                if !listed(&self.st.models, &control.value) {
                    return answer(Some(format!("Codex has no model {}", control.value)), None);
                }
                self.st.model = Some(control.value.clone());
                self.st
                    .overrides
                    .insert("model".into(), json!(control.value));
                answer(None, Some(obj! {"model" => control.value.as_str()}))
            }
            "set_effort" => {
                let supported = self.efforts();
                if !supported.is_empty() && !supported.contains(&control.value) {
                    return answer(
                        Some(format!(
                            "{} does not take the effort {}: {}",
                            self.st.model.as_deref().unwrap_or("This model"),
                            control.value,
                            supported.join(", ")
                        )),
                        None,
                    );
                }
                self.st.effort = Some(control.value.clone());
                self.st
                    .overrides
                    .insert("effort".into(), json!(control.value));
                answer(None, Some(obj! {"effort" => control.value.as_str()}))
            }
            "set_mode" => answer(None, Some(obj! {"mode" => control.value.as_str()})),
            _ => answer(None, result.cloned()),
        }
    }

    /// The models Codex offers, as `/model` lists them (`AgentChatModel`).
    fn chat_models(&self) -> Vec<Value> {
        self.st
            .models
            .iter()
            .filter(|model| model.get("hidden") != Some(&Value::Bool(true)))
            .filter_map(|model| {
                let id = model
                    .get("id")
                    .or_else(|| model.get("model"))
                    .and_then(Value::as_str)?;
                let label = model
                    .get("displayName")
                    .and_then(Value::as_str)
                    .filter(|l| !l.is_empty())
                    .unwrap_or(id);
                Some(Value::Object(obj! {
                    "value" => id,
                    "label" => label,
                    "description" => model.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()),
                }))
            })
            .collect()
    }

    /// The reasoning efforts the session's model takes.
    pub fn efforts(&self) -> Vec<String> {
        let current = self.st.model.as_deref().unwrap_or("");
        self.st
            .models
            .iter()
            .find(|model| {
                js::sv(model.get("id")) == current || js::sv(model.get("model")) == current
            })
            .or_else(|| {
                self.st
                    .models
                    .iter()
                    .find(|model| model.get("isDefault") == Some(&Value::Bool(true)))
            })
            .and_then(|model| model.get("supportedReasoningEfforts"))
            .and_then(Value::as_array)
            .map(|efforts| {
                efforts
                    .iter()
                    .filter_map(|effort| {
                        effort
                            .get("reasoningEffort")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The model the session runs, as it last said.
    pub fn current_model(&self) -> Option<&str> {
        self.st.model.as_deref()
    }

    /// The reasoning effort of its turns.
    pub fn current_effort(&self) -> Option<&str> {
        self.st.effort.as_deref()
    }

    fn response(&mut self, req_id: &str, msg: &Obj) -> Vec<DriverEvent> {
        let error = msg.get("error").and_then(Value::as_object).map(|error| {
            let message = js::sv(error.get("message"));
            if message.is_empty() {
                "Codex error".to_owned()
            } else {
                message.to_owned()
            }
        });
        let result = msg.get("result").and_then(Value::as_object);
        if req_id == INIT_ID {
            self.st.initialized = true;
            self.out
                .push(line(json!({"jsonrpc": "2.0", "method": "initialized"})));
            if !self.st.thread_id.is_empty() && self.st.thread_id != UNNAMED_SESSION_ID {
                let mut params = self.thread_params();
                params.insert("threadId".into(), json!(self.st.thread_id));
                params.insert("excludeTurns".into(), json!(true));
                self.out
                    .push(request(RESUME_ID, "thread/resume", Value::Object(params)));
            } else {
                self.start_thread();
            }
            return Vec::new();
        }
        if req_id == RESUME_ID {
            if error.is_some() {
                // Unknown or unreadable thread: a new one.
                self.start_thread();
                return Vec::new();
            }
            return result.map(|r| self.ready(r)).unwrap_or_default();
        }
        if req_id == START_ID {
            return match (result, error) {
                (Some(result), _) => self.ready(result),
                (None, error) => {
                    // No thread: what waits is told why.
                    let mut events = Vec::new();
                    let text = error.unwrap_or_else(|| "Codex did not start a thread".into());
                    for prompt in std::mem::take(&mut self.st.prompts) {
                        events.push(replay_event(&prompt));
                    }
                    events.push(obj! {
                        "kind" => "result",
                        "subtype" => "error",
                        "is_error" => true,
                        "text" => text,
                        "interrupted" => false,
                        "session_id" => self.st.thread_id.as_str(),
                    });
                    events
                }
            };
        }
        if self.st.turn_request.as_deref() == Some(req_id) {
            self.st.turn_request = None;
            let mut events = Vec::new();
            match error {
                None => {
                    if let Some(turn) = result
                        .and_then(|r| r.get("turn"))
                        .and_then(|turn| turn.get("id"))
                        .and_then(Value::as_str)
                    {
                        self.st.turn_id = Some(turn.to_owned());
                    }
                    self.take_replay(&mut events);
                    self.send_deferred_interrupt();
                }
                Some(error) => {
                    self.take_replay(&mut events);
                    if let Some(interrupt) = self.st.interrupt.take() {
                        events.push(obj! {
                            "kind" => "control_response",
                            "request_id" => interrupt,
                            "error" => Value::Null,
                            "response" => obj! {},
                        });
                    }
                    events.push(obj! {
                        "kind" => "result",
                        "subtype" => "error",
                        "is_error" => true,
                        "text" => error,
                        "interrupted" => false,
                        "session_id" => self.st.thread_id.as_str(),
                    });
                    self.st.turn_open = false;
                    self.flush_prompts();
                }
            }
            return events;
        }
        if req_id.starts_with(STEER_PREFIX) {
            let Some(prompt) = self
                .st
                .steers
                .shift_remove(req_id)
                .and_then(|prompt| serde_json::from_value::<Prompt>(prompt).ok())
            else {
                return Vec::new();
            };
            if error.is_some() {
                // The turn ended meanwhile: a turn of its own.
                self.st.prompts.insert(0, prompt);
                self.flush_prompts();
                return Vec::new();
            }
            return vec![replay_event(&prompt)];
        }
        if self.st.interrupt.as_deref() == Some(req_id) {
            if error.is_some() || !self.st.turn_open {
                self.st.interrupt = None;
                self.st.interrupt_sent = false;
                return vec![obj! {
                    "kind" => "control_response",
                    "request_id" => req_id,
                    "error" => Value::Null,
                    "response" => obj! {},
                }];
            }
            // Confirmed once the turn completes.
            return Vec::new();
        }
        if self.st.controls.contains_key(req_id) {
            return vec![self.control_answer(req_id, result, error)];
        }
        Vec::new()
    }
}

fn replay_event(prompt: &Prompt) -> DriverEvent {
    obj! {
        "kind" => "user_replay",
        "uuid" => prompt.uuid.as_str(),
        "text" => prompt.text.as_str(),
        "images" => prompt.images as f64,
    }
}

impl DriverCodec for CodexCodec {
    fn on_start(&mut self, session_id: &str, cwd: &str) -> Vec<String> {
        self.st.thread_id = session_id.to_owned();
        self.st.cwd = cwd.to_owned();
        self.st.initialized = false;
        self.st.ready = false;
        if let Some(mode) = self.st.desired_mode.clone() {
            self.st.mode = Some(mode);
        }
        vec![request(
            INIT_ID,
            "initialize",
            json!({
                "clientInfo": {"name": "roamgate", "title": "Roamgate", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {
                    "experimentalApi": true,
                    "requestAttestation": false,
                    "optOutNotificationMethods": OPT_OUT,
                },
            }),
        )]
    }

    fn pending_writes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }

    fn line(&mut self, text: &str) -> Vec<DriverEvent> {
        let Some(Value::Object(msg)) = js::parse(text) else {
            return Vec::new();
        };
        let method = msg.get("method").and_then(Value::as_str);
        let raw_id = msg.get("id");
        let empty = Obj::new();
        let params = msg
            .get("params")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        match (method, raw_id) {
            (Some(method), None) => self.notification(method, params),
            (Some(method), Some(raw_id)) => self.server_request(method, raw_id, params),
            (None, Some(raw_id)) => {
                let id = id_text(Some(raw_id));
                if id.is_empty() {
                    return Vec::new();
                }
                self.response(&id, &msg)
            }
            (None, None) => Vec::new(),
        }
    }

    fn save(&self) -> Value {
        serde_json::to_value(&self.st).unwrap_or(Value::Null)
    }

    fn restore(&mut self, state: &Value) {
        if let Ok(st) = serde_json::from_value::<State>(state.clone()) {
            self.st = st;
        }
    }

    fn message(&mut self, message: &DriverMessage) -> Vec<String> {
        let prompt = Prompt {
            uuid: message.uuid.clone(),
            text: message.text.clone(),
            images: message.images.len(),
            input: input_of(message),
        };
        if message.steer
            && self.st.ready
            && let Some(turn) = self.st.turn_id.clone()
        {
            let id = self.next_id(STEER_PREFIX);
            self.st.steers.insert(
                id.clone(),
                serde_json::to_value(&prompt).unwrap_or(Value::Null),
            );
            return vec![request(
                &id,
                "turn/steer",
                json!({
                    "threadId": self.st.thread_id,
                    "input": prompt.input,
                    "clientUserMessageId": prompt.uuid,
                    "expectedTurnId": turn,
                }),
            )];
        }
        if !self.st.ready || self.st.turn_open {
            self.st.prompts.push(prompt);
            return Vec::new();
        }
        vec![self.encode_turn(prompt)]
    }

    fn interrupt(&mut self, request_id: &str) -> Vec<String> {
        self.st.interrupt = Some(request_id.to_owned());
        self.st.interrupt_sent = false;
        match self.st.turn_id.clone() {
            Some(turn) => {
                self.st.interrupt_sent = true;
                vec![request(
                    request_id,
                    "turn/interrupt",
                    json!({"threadId": self.st.thread_id, "turnId": turn}),
                )]
            }
            // Sent once Codex names the turn; with none asked for, Codex
            // refuses it and that answers the Stop.
            None if self.st.turn_open => Vec::new(),
            None => vec![request(
                request_id,
                "turn/interrupt",
                json!({"threadId": self.st.thread_id, "turnId": ""}),
            )],
        }
    }

    fn answer(&mut self, request: &DriverEvent, answer: Option<&Value>) -> Vec<String> {
        let id = request
            .get("codex_id")
            .cloned()
            .unwrap_or_else(|| request.get("request_id").cloned().unwrap_or(Value::Null));
        let method = js::sv(request.get("method"));
        let word = answer.and_then(Value::as_str);
        let result = match method {
            "item/commandExecution/requestApproval" => {
                let decisions = request
                    .get("decisions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let offered = |name: &str| {
                    decisions.is_empty() || decisions.iter().any(|d| d.as_str() == Some(name))
                };
                let decision = match word {
                    Some("allow") => json!("accept"),
                    Some("always") => decisions
                        .iter()
                        .find(|d| {
                            d.as_object()
                                .is_some_and(|d| d.contains_key("acceptWithExecpolicyAmendment"))
                        })
                        .cloned()
                        .unwrap_or_else(|| {
                            json!(if offered("acceptForSession") {
                                "acceptForSession"
                            } else {
                                "accept"
                            })
                        }),
                    _ => json!("decline"),
                };
                json!({"decision": decision})
            }
            "item/fileChange/requestApproval" => json!({"decision": match word {
                Some("allow") => "accept",
                Some("always") => "acceptForSession",
                _ => "decline",
            }}),
            "execCommandApproval" | "applyPatchApproval" => json!({"decision": match word {
                Some("allow") => "approved",
                Some("always") => "approved_for_session",
                _ => "denied",
            }}),
            "item/permissions/requestApproval" => match word {
                Some("allow" | "always") => {
                    let requested = request
                        .get("input")
                        .and_then(|input| input.get("permissions"))
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    let granted: Obj = requested
                        .into_iter()
                        .filter(|(_, value)| !value.is_null())
                        .collect();
                    json!({
                        "permissions": granted,
                        "scope": if word == Some("always") { "session" } else { "turn" },
                    })
                }
                _ => json!({"permissions": {}, "scope": "turn"}),
            },
            "item/tool/requestUserInput" => {
                let chosen = answer
                    .and_then(|answer| answer.get("answers"))
                    .and_then(Value::as_object);
                let mut answers = Obj::new();
                for question in request
                    .get("question_ids")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                {
                    let id = js::sv(question.get("id"));
                    let text = js::sv(question.get("question"));
                    let picked = chosen
                        .and_then(|chosen| chosen.get(text).or_else(|| chosen.get(id)))
                        .and_then(Value::as_str);
                    if let Some(picked) = picked {
                        answers.insert(id.to_owned(), json!({"answers": [picked]}));
                    }
                }
                json!({"answers": answers})
            }
            "mcpServer/elicitation/request" => match word {
                Some("allow" | "always") => {
                    json!({"action": "accept", "content": {}, "_meta": null})
                }
                _ => json!({"action": "decline", "content": null, "_meta": null}),
            },
            _ => json!({}),
        };
        vec![line(json!({"jsonrpc": "2.0", "id": id, "result": result}))]
    }

    fn request(&mut self, kind: &str, params: &Object, request_id: &str) -> Option<Vec<String>> {
        if kind == "compact" {
            self.st.controls.insert(
                request_id.to_owned(),
                serde_json::to_value(Control {
                    kind: kind.to_owned(),
                    value: String::new(),
                })
                .unwrap_or(Value::Null),
            );
            return Some(vec![request(
                request_id,
                "thread/compact/start",
                json!({"threadId": self.st.thread_id}),
            )]);
        }
        let value = match kind {
            "list_models" | "model_options" => String::new(),
            "set_model" => params.get("model").and_then(Value::as_str)?.to_owned(),
            "set_effort" => params.get("effort").and_then(Value::as_str)?.to_owned(),
            "set_mode" => {
                let mode = params.get("mode").and_then(Value::as_str)?;
                let (approval, sandbox) = policy_of(mode)?;
                self.st.mode = Some(mode.to_owned());
                self.st.desired_mode = Some(mode.to_owned());
                self.st
                    .overrides
                    .insert("approvalPolicy".into(), json!(approval));
                self.st
                    .overrides
                    .insert("approvalsReviewer".into(), json!(APPROVALS_REVIEWER));
                self.st
                    .overrides
                    .insert("sandboxPolicy".into(), sandbox_policy(sandbox));
                mode.to_owned()
            }
            _ => return None,
        };
        self.st.controls.insert(
            request_id.to_owned(),
            serde_json::to_value(Control {
                kind: kind.to_owned(),
                value,
            })
            .unwrap_or(Value::Null),
        );
        Some(if self.st.ready {
            vec![request(request_id, "model/list", json!({}))]
        } else {
            vec![]
        })
    }

    fn hint(&mut self, hints: &CodecHints) {
        self.st.desired_mode = hints.mode.clone().filter(|mode| policy_of(mode).is_some());
        self.st.mode = self.st.desired_mode.clone();
        self.st.config = mcp_config(&hints.mcp_servers);
    }

    fn reviewed_mode(&self) -> Option<String> {
        (self.st.mode.as_deref() == Some(AUTO_MODE)).then(|| AUTO_MODE.to_owned())
    }
}

/// ACP's `mcpServers` (Roamgate's tools) as Codex's configuration
/// overrides: `mcp_servers.<name>` with its command, arguments and
/// environment, beside the servers of the user's own configuration.
pub fn mcp_config(servers: &[Value]) -> Obj {
    let mut config = Obj::new();
    for server in servers {
        let name = js::sv(server.get("name"));
        let command = js::sv(server.get("command"));
        if name.is_empty() || command.is_empty() {
            continue;
        }
        let env: Obj = server
            .get("env")
            .and_then(Value::as_array)
            .map(|vars| {
                vars.iter()
                    .filter_map(|var| {
                        Some((
                            var.get("name")?.as_str()?.to_owned(),
                            var.get("value").cloned().unwrap_or(Value::Null),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut entry = obj! {
            "command" => command,
            "args" => server.get("args").cloned().unwrap_or_else(|| json!([])),
        };
        if !env.is_empty() {
            entry.insert("env".into(), Value::Object(env));
        }
        config.insert(format!("mcp_servers.{name}"), Value::Object(entry));
    }
    config
}

/// What the holder notes of a line written to `codex app-server`.
pub fn input_kind(text: &str) -> InputKind {
    let other = InputKind {
        kind: "other".into(),
        request_id: None,
    };
    let Some(Value::Object(value)) = js::parse(text) else {
        return other;
    };
    match value.get("method").and_then(Value::as_str) {
        Some("turn/start" | "turn/steer") => InputKind {
            kind: "user".into(),
            request_id: None,
        },
        Some("turn/interrupt" | "model/list" | "thread/compact/start") => InputKind {
            kind: "control_request".into(),
            request_id: None,
        },
        None if value.contains_key("id")
            && (value.contains_key("result") || value.contains_key("error")) =>
        {
            InputKind {
                kind: ANSWER_KIND.into(),
                request_id: Some(id_text(value.get("id"))),
            }
        }
        _ => other,
    }
}

/// A written `turn/start` or `turn/steer` back to its text and uuid.
pub fn parse_written_message(text: &str) -> Option<WrittenMessage> {
    let value = js::parse(text)?;
    if !matches!(
        value.get("method").and_then(Value::as_str),
        Some("turn/start" | "turn/steer")
    ) {
        return None;
    }
    let params = value.get("params")?.as_object()?;
    let text = params
        .get("input")?
        .as_array()?
        .iter()
        .filter(|item| js::sv(item.get("type")) == "text")
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    Some(WrittenMessage {
        uuid: params
            .get("clientUserMessageId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text,
    })
}

/// Codex's conversation capabilities (`AgentChatCapabilities`).
pub fn codex_capabilities() -> Value {
    json!({
        "steer": true,
        "questions": true,
        "alwaysAllow": true,
        "rewind": null,
        "promptSuggestions": false,
        "shellLines": "prelude",
        "backgroundTasks": false,
        "images": "base64",
        "slashCommands": "codex",
        "models": true,
        "mcp": false,
        "backgroundTools": false,
    })
}

/// What the pane holder starts for a Codex conversation session: `codex
/// app-server` with the TUI's kept flags as overrides, told its pane and
/// session (Roamgate's tools read them).
pub fn holder_start_command(options: &StartOptions) -> HolderStartCommand {
    roamgate_conversation::acp::holder_start_command(
        options,
        "codex",
        flags::headless_args(options.flags.as_deref().unwrap_or(&[])),
        roamgate_agent_client::mcp::SESSION_ENV,
    )
}

/// Codex's models: `model/list`, switched for the next turn.
pub struct CodexModels;

impl ModelDriver for CodexModels {
    fn list<'a>(&'a self, context: &'a dyn ModelContext) -> BoxFuture<'a, Option<Vec<Value>>> {
        Box::pin(async move {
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
            params.insert("model".into(), json!(model));
            let Some(answer) = context.control("set_model", params).await else {
                return Err("Codex did not answer in time".into());
            };
            if let Some(error) = answer.error.filter(|e| !e.is_empty()) {
                return Err(error);
            }
            Ok(Some(model.to_owned()))
        })
    }
}

static CODEX_MODELS: CodexModels = CodexModels;

/// The efforts `/effort` names, Codex's own words.
pub const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// `/effort <level>`: the reasoning effort of the next turns.
async fn effort_command(arg: &str, context: &dyn CommandContext) -> CommandNotice {
    if arg.is_empty() {
        return CommandNotice {
            ok: true,
            text: "Codex effort: use /effort <low|medium|high|xhigh|max>.".into(),
        };
    }
    let mut params = Object::new();
    params.insert("effort".into(), json!(arg));
    let error = match context.control("set_effort", params).await {
        None => Some("Codex did not answer in time".to_owned()),
        Some(answer) => answer.error.filter(|error| !error.is_empty()),
    };
    match error {
        None => CommandNotice {
            ok: true,
            text: format!("Codex effort set to {arg} from the next turn."),
        },
        Some(error) => CommandNotice {
            ok: false,
            text: format!("Could not set the Codex effort to {arg}: {error}"),
        },
    }
}

/// `/compact`: Codex summarizes the thread to free its context.
async fn compact_command(context: &dyn CommandContext) -> CommandNotice {
    let error = match context.control("compact", Object::new()).await {
        None => Some("Codex did not answer in time".to_owned()),
        Some(answer) => answer.error.filter(|error| !error.is_empty()),
    };
    match error {
        None => CommandNotice {
            ok: true,
            text: "Codex is compacting the conversation.".into(),
        },
        Some(error) => CommandNotice {
            ok: false,
            text: format!("Codex could not compact the conversation: {error}"),
        },
    }
}

/// Codex's headless protocol driver (`codex app-server`).
pub struct CodexProtocolDriver;

impl ProtocolDriver for CodexProtocolDriver {
    fn agent(&self) -> &str {
        "codex"
    }

    fn display_name(&self) -> &str {
        "Codex"
    }

    fn capabilities(&self) -> Value {
        codex_capabilities()
    }

    fn start_command(&self, options: &StartOptions) -> HolderStartCommand {
        holder_start_command(options)
    }

    fn start_mode(&self, flags: &[String], _settings: Option<&str>) -> Option<String> {
        flags::start_mode(flags)
    }

    fn create_codec(&self) -> Box<dyn DriverCodec> {
        Box::new(CodexCodec::default())
    }

    fn prompt_of(&self, request: &DriverEvent) -> DriverPrompt {
        let questions = request
            .get("questions")
            .and_then(Value::as_array)
            .filter(|questions| !questions.is_empty())
            .cloned();
        DriverPrompt {
            tool: js::sv(request.get("tool_name")).to_owned(),
            input: match questions.as_ref().and_then(|q| q.first()) {
                Some(first) => first.clone(),
                None => request.get("input").cloned().unwrap_or(Value::Null),
            },
            can_always: questions.is_none()
                && request.get("can_always") == Some(&Value::Bool(true)),
            always_label: None,
            questions,
        }
    }

    fn review_class(&self, request: &DriverEvent) -> ReviewClass {
        match request.get("tool_kind").and_then(Value::as_str) {
            Some("read" | "search") => ReviewClass::ReadOnly,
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

    fn input_kind(&self, text: &str) -> InputKind {
        input_kind(text)
    }

    fn answer_kind(&self) -> &str {
        ANSWER_KIND
    }

    fn parse_written_message(&self, text: &str) -> Option<WrittenMessage> {
        parse_written_message(text)
    }

    fn models(&self) -> Option<&dyn ModelDriver> {
        Some(&CODEX_MODELS)
    }

    /// `thread/start` names the thread.
    fn new_session_id(&self) -> String {
        UNNAMED_SESSION_ID.to_owned()
    }

    /// `/mode` and `/effort`, which Codex's app server takes as the next
    /// turn's settings, and `/compact` (`thread/compact/start`).
    fn command<'a>(
        &'a self,
        text: &'a str,
        context: &'a dyn CommandContext,
    ) -> Option<BoxFuture<'a, CommandNotice>> {
        let trimmed = js::trim(text);
        let (name, arg) = match trimmed.split_once(char::is_whitespace) {
            Some((name, arg)) => (name, arg.trim()),
            None => (trimmed, ""),
        };
        if name.eq_ignore_ascii_case("/mode") {
            return Some(Box::pin(roamgate_conversation::acp::mode_command(
                "Codex", &MODES, arg, context,
            )));
        }
        if name.eq_ignore_ascii_case("/effort") {
            return Some(Box::pin(effort_command(arg, context)));
        }
        if name.eq_ignore_ascii_case("/compact") {
            return Some(Box::pin(compact_command(context)));
        }
        None
    }
}

#[cfg(test)]
mod tests;
