//! maki's headless protocol driver: `maki acp`, conversation mode's
//! shared ACP codec ([`roamgate_conversation::acp`]) with maki's flavor.
//!
//! maki 0.4.5 serves one session per process: `session/new`, or
//! `session/load` of a stored one (it writes the conversation back before
//! its answer), `session/prompt`, `session/cancel`, `session/set_mode`
//! (`build`, `plan`) and the `model` configuration option
//! (`session/set_config_option`, every configured `provider/model`). A
//! tool call says its input in the `tool_call_update` after it, and a
//! permission request names the call by id.
//!
//! maki has no automatic mode of its own (its YOLO, `--yolo`, allows
//! everything unasked): conversation mode adds Roamgate's `auto`, maki's
//! `build` mode with each permission it still asks judged by the
//! permission reviewer first, as AGY's `auto` is. A session starts in it
//! unless its TUI ran with `--yolo`; `/mode build|auto|plan` switches.

use roamgate_agents::js;
use roamgate_conversation::acp::{self, AcpCodec, AcpFlavor, AcpModels};
use roamgate_conversation::driver::{
    BoxFuture, CommandContext, CommandNotice, DriverCodec, DriverEvent, DriverPrompt,
    HolderStartCommand, InputKind, ModelDriver, ProtocolDriver, StartOptions, UNNAMED_SESSION_ID,
    WrittenMessage,
};
use roamgate_conversation::reviewer::ReviewClass;
use serde_json::{Value, json};

use crate::flags::headless_args;

/// maki's ACP: its ids (`maki-msg-1`), tool input in updates, models by
/// configuration option.
#[derive(Clone, Debug, Default)]
pub struct MakiFlavor;

impl AcpFlavor for MakiFlavor {
    const ID_PREFIX: &'static str = "maki";
    const TOOL_INPUT_IN_UPDATES: bool = true;
    const SET_MODEL_METHOD: bool = false;
    const REVIEWED_MODE: Option<&'static str> = Some(AUTO_MODE);
    const LOCAL_MODES: &'static [(&'static str, &'static str)] = &[(AUTO_MODE, "build")];
    /// `_maki/task/send|state|stop`, when `initialize` offers
    /// `agentCapabilities._meta.maki.taskControl`, and a failed turn's
    /// `data.maki` (its provider's usage limit or failure).
    const NAMESPACE: Option<&'static str> = Some("maki");
    /// maki ends a turn its provider kept failing without a word.
    const SILENT_TURN_NOTICE: bool = true;
}

/// Roamgate's automatic mode for maki ([`MakiFlavor::LOCAL_MODES`]).
pub const AUTO_MODE: &str = "auto";

/// The modes `/mode` switches between: maki's two and Roamgate's `auto`.
pub const MODES: [&str; 3] = ["build", AUTO_MODE, "plan"];

/// The mode a maki session starts in: `auto`, unless its TUI ran with
/// `--yolo` (maki then asks nothing itself).
pub fn start_mode(flags: &[String]) -> Option<String> {
    let yolo = flags
        .iter()
        .any(|flag| flag == "--yolo" || flag == "--dangerously-skip-permissions");
    (!yolo).then(|| AUTO_MODE.to_owned())
}

/// Stateful ACP JSON-RPC 2.0 codec for `maki acp`.
pub type MakiAcpCodec = AcpCodec<MakiFlavor>;

/// maki's models: its `model` configuration option.
pub const MAKI_MODELS: AcpModels = AcpModels {
    display_name: "Maki",
    lists: true,
};

/// maki's conversation capabilities (`AgentChatCapabilities`).
pub fn maki_capabilities() -> Value {
    json!({
        "steer": false,
        "questions": false,
        "alwaysAllow": true,
        "rewind": null,
        "promptSuggestions": false,
        "shellLines": "prelude",
        "backgroundTasks": false,
        "images": "base64",
        "slashCommands": "maki",
        "models": true,
        "mcp": false,
        "backgroundTools": false,
    })
}

/// What the pane holder starts for a maki conversation session.
pub fn holder_start_command(options: &StartOptions) -> HolderStartCommand {
    acp::holder_start_command(
        options,
        "maki",
        headless_args(options.flags.as_deref().unwrap_or(&[])),
        roamgate_agent_client::mcp::SESSION_ENV,
    )
}

/// maki's headless protocol driver (`maki acp`).
pub struct MakiProtocolDriver;

impl ProtocolDriver for MakiProtocolDriver {
    fn agent(&self) -> &str {
        "maki"
    }

    fn display_name(&self) -> &str {
        "Maki"
    }

    fn capabilities(&self) -> Value {
        maki_capabilities()
    }

    fn start_command(&self, options: &StartOptions) -> HolderStartCommand {
        holder_start_command(options)
    }

    fn start_mode(&self, flags: &[String], _settings: Option<&str>) -> Option<String> {
        start_mode(flags)
    }

    fn create_codec(&self) -> Box<dyn DriverCodec> {
        Box::new(MakiAcpCodec::default())
    }

    /// maki offers "always" itself (`allow_always`, saved to its
    /// `permissions.toml`).
    fn prompt_of(&self, request: &DriverEvent) -> DriverPrompt {
        let suggestions = request
            .get("suggestions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        DriverPrompt {
            tool: js::sv(request.get("tool_name")).to_owned(),
            input: request.get("input").cloned().unwrap_or(Value::Null),
            can_always: suggestions > 0,
            always_label: None,
            questions: None,
        }
    }

    fn review_class(&self, request: &DriverEvent) -> ReviewClass {
        acp::review_class(request)
    }

    fn input_kind(&self, text: &str) -> InputKind {
        acp::input_kind(text)
    }

    fn answer_kind(&self) -> &str {
        acp::ANSWER_KIND
    }

    fn parse_written_message(&self, text: &str) -> Option<WrittenMessage> {
        acp::parse_written_message(text)
    }

    fn models(&self) -> Option<&dyn ModelDriver> {
        Some(&MAKI_MODELS)
    }

    /// ACP's `session/new` names the session.
    fn new_session_id(&self) -> String {
        UNNAMED_SESSION_ID.to_owned()
    }

    /// `/mode`: maki's modes and Roamgate's `auto`.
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
        (name.eq_ignore_ascii_case("/mode")).then(|| -> BoxFuture<'a, CommandNotice> {
            Box::pin(acp::mode_command("Maki", &MODES, arg, context))
        })
    }
}

#[cfg(test)]
mod tests {
    use roamgate_conversation::driver::{CodecHints, DriverMessage, StartProfile};

    use super::*;

    fn rpc(id: &str, result: &str) -> String {
        format!(r#"{{"jsonrpc":"2.0","id":"{id}","result":{result}}}"#)
    }

    fn update(update: &str) -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-1","update":{update}}}}}"#
        )
    }

    const INIT: &str = r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"audio":false,"embeddedContext":true},"mcpCapabilities":{"http":false,"sse":false},"sessionCapabilities":{},"auth":{}},"authMethods":[],"agentInfo":{"name":"maki","version":"0.4.5"}}"#;
    const READY: &str = r#"{"sessionId":"s-1","modes":{"currentModeId":"build","availableModes":[{"id":"build","name":"Build"},{"id":"plan","name":"Plan"}]},"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"igalia/kimi-k3","options":[{"value":"igalia/kimi-k3","name":"igalia/kimi-k3"},{"value":"igalia/glm-5p2","name":"igalia/glm-5p2"}]}]}"#;

    /// A new session, ready, a prompt sent.
    fn running() -> MakiAcpCodec {
        let mut codec = MakiAcpCodec::default();
        codec.on_start(UNNAMED_SESSION_ID, "/w");
        codec.line(&rpc("roamgate-acp-init", INIT));
        assert!(codec.pending_writes()[0].contains("session/new"));
        let events = codec.line(&rpc("roamgate-acp-new", READY));
        assert_eq!(events[0]["kind"], "init");
        assert_eq!(events[0]["session_id"], "s-1");
        assert_eq!(events[0]["model"], "igalia/kimi-k3");
        let sent = codec.message(&DriverMessage {
            text: "make a todo".into(),
            uuid: "u-1".into(),
            ..Default::default()
        });
        assert_eq!(sent.len(), 1);
        codec
    }

    #[test]
    fn a_tool_s_input_said_in_its_update_tells_the_tool_again_and_names_its_permission() {
        let mut codec = running();
        let events = codec.line(&update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"c1","title":"bash","kind":"execute"}"#,
        ));
        let tool = events.iter().find(|e| e["kind"] == "tool_use").unwrap();
        assert_eq!(tool["name"], "bash");
        assert_eq!(tool["input"], json!({}));
        let events = codec.line(&update(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress","title":"Write hi","rawInput":{"command":"echo hi > out.txt","description":"Write hi"}}"#,
        ));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "tool_use");
        assert_eq!(events[0]["tool_use_id"], "c1");
        assert_eq!(events[0]["name"], "bash");
        assert_eq!(events[0]["index"], tool["index"]);
        assert_eq!(events[0]["input"]["command"], "echo hi > out.txt");
        // The same input again tells nothing.
        assert!(
            codec
                .line(&update(
                    r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress","rawInput":{"command":"echo hi > out.txt","description":"Write hi"}}"#,
                ))
                .is_empty()
        );
        let permission = codec.line(r#"{"jsonrpc":"2.0","id":1001,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"c1","title":"bash: echo hi > out.txt"},"options":[{"optionId":"allow_once","name":"Allow once","kind":"allow_once"},{"optionId":"allow_always","name":"Allow always","kind":"allow_always"},{"optionId":"reject_once","name":"Reject once","kind":"reject_once"},{"optionId":"reject_always","name":"Reject always","kind":"reject_always"}]}}"#);
        assert_eq!(permission[0]["tool_name"], "bash");
        assert_eq!(permission[0]["input"]["command"], "echo hi > out.txt");
        assert_eq!(permission[0]["tool_kind"], "execute");
        let prompt = MakiProtocolDriver.prompt_of(&permission[0]);
        assert_eq!(prompt.tool, "bash");
        assert!(prompt.can_always);
        let always = codec.answer(&permission[0], Some(&json!("always")));
        let always: Value = serde_json::from_str(&always[0]).unwrap();
        assert_eq!(always["id"], 1001);
        assert_eq!(always["result"]["outcome"]["optionId"], "allow_always");
        let done = codec.line(&update(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"```\nExit code: 0\n```"}}],"rawOutput":"Exit code: 0"}"#,
        ));
        assert_eq!(done[0]["kind"], "tool_result");
        assert_eq!(done[0]["text"], "```\nExit code: 0\n```");
        let end = codec.line(&rpc(
            "roamgate-acp-prompt-1",
            r#"{"stopReason":"end_turn"}"#,
        ));
        assert!(end.iter().any(|e| e["kind"] == "result"));
        assert_eq!(codec.save()["tools"], json!({}));
    }

    #[test]
    fn a_session_starts_in_roamgate_s_auto_on_maki_s_build_mode_unless_its_tui_ran_yolo() {
        let flags =
            |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_owned).collect() };
        let driver = MakiProtocolDriver;
        assert_eq!(driver.start_mode(&[], None).as_deref(), Some("auto"));
        assert_eq!(
            driver.start_mode(&flags("-m a/b"), None).as_deref(),
            Some("auto")
        );
        assert_eq!(driver.start_mode(&flags("--yolo"), None), None);
        assert_eq!(
            driver.start_mode(&flags("--dangerously-skip-permissions"), None),
            None
        );
        let mut codec = MakiAcpCodec::default();
        codec.hint(&CodecHints {
            mode: Some("auto".into()),
            ..Default::default()
        });
        codec.on_start(UNNAMED_SESSION_ID, "/w");
        codec.line(&rpc("roamgate-acp-init", INIT));
        codec.pending_writes();
        codec.line(&rpc("roamgate-acp-new", READY));
        // maki is in build already: nothing to set, the reviewer judges.
        assert!(
            codec
                .pending_writes()
                .iter()
                .all(|line| !line.contains("session/set_mode"))
        );
        assert_eq!(codec.reviewed_mode().as_deref(), Some("auto"));
    }

    #[test]
    fn mode_switches_maki_s_mode_auto_being_build_reviewed() {
        let mut codec = running();
        assert_eq!(codec.reviewed_mode(), None);
        let mut params = roamgate_conversation::driver::Object::new();
        params.insert("mode".into(), json!("auto"));
        let line = codec.request("set_mode", &params, "r-1").unwrap();
        let sent: Value = serde_json::from_str(&line[0]).unwrap();
        assert_eq!(sent["method"], "session/set_mode");
        assert_eq!(sent["params"]["modeId"], "build");
        assert_eq!(codec.reviewed_mode().as_deref(), Some("auto"));
        params.insert("mode".into(), json!("plan"));
        let line = codec.request("set_mode", &params, "r-2").unwrap();
        let sent: Value = serde_json::from_str(&line[0]).unwrap();
        assert_eq!(sent["params"]["modeId"], "plan");
        assert_eq!(codec.reviewed_mode(), None);
        // The mode survives a reader after this one.
        params.insert("mode".into(), json!("auto"));
        codec.request("set_mode", &params, "r-3").unwrap();
        let mut after = MakiAcpCodec::default();
        after.restore(&codec.save());
        assert_eq!(after.reviewed_mode().as_deref(), Some("auto"));
    }

    #[test]
    fn models_are_listed_and_switched_through_the_model_option() {
        let mut codec = running();
        let list = codec
            .request("list_models", &Default::default(), "r-1")
            .unwrap();
        let list: Value = serde_json::from_str(&list[0]).unwrap();
        assert_eq!(
            list,
            json!({"jsonrpc": "2.0", "id": "r-1", "method": "session/set_config_option",
                   "params": {"sessionId": "s-1", "configId": "model", "value": "igalia/kimi-k3"}})
        );
        let options: &str = r#"{"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"igalia/kimi-k3","options":[{"value":"igalia/kimi-k3","name":"igalia/kimi-k3"},{"value":"igalia/glm-5p2","name":"igalia/glm-5p2"},{"value":"igalia/new","name":"igalia/new"}]}]}"#;
        let answer = codec.line(&rpc("r-1", options));
        assert_eq!(answer[0]["kind"], "control_response");
        let models = answer[0]["response"]["models"].as_array().unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(
            models[2],
            json!({"value": "igalia/new", "label": "igalia/new"})
        );
        let mut params = roamgate_conversation::driver::Object::new();
        params.insert("model".into(), json!("igalia/glm-5p2"));
        let set = codec.request("set_model", &params, "r-2").unwrap();
        assert!(set[0].contains(r#""value":"igalia/glm-5p2""#));
        codec.line(&rpc(
            "r-2",
            &options.replace(
                r#""currentValue":"igalia/kimi-k3""#,
                r#""currentValue":"igalia/glm-5p2""#,
            ),
        ));
        assert_eq!(codec.current_model(), Some("igalia/glm-5p2"));
        assert_eq!(
            MakiProtocolDriver.input_kind(&set[0]).kind,
            "control_request"
        );
    }

    #[test]
    fn a_model_switch_asked_while_the_session_loads_goes_once_it_is_open() {
        let mut codec = MakiAcpCodec::default();
        codec.on_start("ChvKEvuSHHGgTLWM5Ku7w", "/w");
        codec.line(&rpc("roamgate-acp-init", INIT));
        assert!(codec.pending_writes()[0].contains(r#""method":"session/load""#));
        // Maki knows no session yet: nothing is written now.
        let mut params = roamgate_conversation::driver::Object::new();
        params.insert("model".into(), json!("proxy/gpt-6.3-astra"));
        assert_eq!(codec.request("set_model", &params, "r-1"), Some(Vec::new()));
        assert_eq!(
            codec.request("list_models", &Default::default(), "r-2"),
            Some(Vec::new())
        );
        assert!(codec.pending_writes().is_empty());
        codec.line(&rpc(
            "roamgate-acp-load",
            &READY.replace(r#""sessionId":"s-1","#, ""),
        ));
        let sent: Vec<Value> = codec
            .pending_writes()
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|line: &Value| line["method"] == "session/set_config_option")
            .collect();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["id"], "r-1");
        assert_eq!(sent[0]["params"]["sessionId"], "ChvKEvuSHHGgTLWM5Ku7w");
        assert_eq!(sent[0]["params"]["value"], "proxy/gpt-6.3-astra");
        assert_eq!(sent[1]["id"], "r-2");
    }

    #[test]
    fn a_refused_switch_says_why_maki_refused_it() {
        let mut codec = running();
        let mut params = roamgate_conversation::driver::Object::new();
        params.insert("model".into(), json!("gpt-6.3-astra"));
        codec.request("set_model", &params, "r-1").unwrap();
        let answer = codec.line(
            r#"{"jsonrpc":"2.0","id":"r-1","error":{"code":-32602,"message":"Invalid params","data":"model must be in 'provider/model' format"}}"#,
        );
        assert_eq!(answer[0]["kind"], "control_response");
        assert_eq!(
            answer[0]["error"],
            "Invalid params: model must be in 'provider/model' format"
        );
    }

    #[test]
    fn a_stored_session_is_loaded_and_what_maki_writes_back_is_not_a_turn() {
        let mut codec = MakiAcpCodec::default();
        codec.on_start("ChvKEvuSHHGgTLWM5Ku7w", "/w");
        codec.line(&rpc("roamgate-acp-init", INIT));
        let load = codec.pending_writes();
        assert!(load[0].contains(r#""method":"session/load""#));
        assert!(load[0].contains("ChvKEvuSHHGgTLWM5Ku7w"));
        assert!(
            codec
                .line(&update(
                    r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}"#
                ))
                .is_empty()
        );
        let ready = codec.line(&rpc(
            "roamgate-acp-load",
            &READY.replace(r#""sessionId":"s-1","#, ""),
        ));
        assert_eq!(ready[0]["session_id"], "ChvKEvuSHHGgTLWM5Ku7w");
    }

    #[test]
    fn the_holder_runs_maki_acp_with_the_tui_s_flags_and_the_session_for_the_tools() {
        let command = holder_start_command(&StartOptions {
            session_id: "s-9".into(),
            pane_id: Some("p1".into()),
            cwd: "/w".into(),
            flags: Some(
                ["-m", "igalia/glm-5p2", "--no-jit"]
                    .map(str::to_owned)
                    .to_vec(),
            ),
            profile: Some(StartProfile {
                program: "/opt/maki".into(),
                env: vec![("A".into(), "1".into())],
                unset: vec!["B".into()],
            }),
            ..Default::default()
        });
        assert_eq!(
            Value::Object(command),
            json!({
                "argv": ["/opt/maki", "--no-jit", "acp", "-m", "igalia/glm-5p2"],
                "cwd": "/w",
                "set": {"HERDR_PANE_ID": "p1", roamgate_agent_client::mcp::SESSION_ENV: "s-9", "A": "1"},
                "unset": ["B"],
            })
        );
    }

    #[test]
    fn the_hinted_mcp_servers_go_in_session_new() {
        let mut codec = MakiAcpCodec::default();
        codec.hint(&CodecHints {
            mcp_servers: vec![json!({"name": "roamgate"})],
            ..CodecHints::default()
        });
        codec.on_start(UNNAMED_SESSION_ID, "/w");
        codec.line(&rpc("roamgate-acp-init", INIT));
        assert!(codec.pending_writes()[0].contains(r#""mcpServers":[{"name":"roamgate"}]"#));
    }

    #[test]
    fn subagent_requests_go_to_maki_s_task_control_when_initialize_offers_it() {
        let offered = INIT.replace(
            r#""auth":{}"#,
            r#""auth":{},"_meta":{"maki":{"taskControl":true}}"#,
        );
        let mut codec = MakiAcpCodec::default();
        codec.on_start(UNNAMED_SESSION_ID, "/w");
        codec.line(&rpc("roamgate-acp-init", &offered));
        codec.line(&rpc("roamgate-acp-new", READY));
        assert_eq!(codec.task_control(), Some(true));
        let params = |value: Value| value.as_object().cloned().unwrap();
        let sent = codec
            .request(
                "task_send",
                &params(json!({"task_id": "call_1", "text": "hi", "interrupt": true})),
                "r-1",
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&sent[0]).unwrap(),
            json!({"jsonrpc": "2.0", "id": "r-1", "method": "_maki/task/send",
                "params": {"sessionId": "s-1", "taskId": "call_1", "text": "hi", "interrupt": true}})
        );
        for (kind, method) in [
            ("task_state", "_maki/task/state"),
            ("task_stop", "_maki/task/stop"),
        ] {
            let lines = codec
                .request(kind, &params(json!({"task_id": "call_1"})), "r-2")
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&lines[0]).unwrap(),
                json!({"jsonrpc": "2.0", "id": "r-2", "method": method,
                    "params": {"sessionId": "s-1", "taskId": "call_1"}})
            );
        }
        // The next runtime's codec knows it too.
        let mut next = MakiAcpCodec::default();
        next.restore(&codec.save());
        assert_eq!(next.task_control(), Some(true));
        // The answer is the control request's.
        let answer = codec.line(&rpc(
            "r-2",
            r#"{"queued":false,"running":true,"queuedCount":0}"#,
        ));
        assert_eq!(answer[0]["kind"], "control_response");
        assert_eq!(answer[0]["response"]["running"], true);
    }

    #[test]
    fn a_maki_that_does_not_offer_task_control_takes_no_subagent_requests() {
        let codec = running();
        assert_eq!(codec.task_control(), Some(false));
        let mut codec = codec;
        let params = json!({"task_id": "call_1", "text": "hi"})
            .as_object()
            .cloned()
            .unwrap();
        assert!(codec.request("task_send", &params, "r-1").is_none());
    }

    #[test]
    fn a_failed_turn_says_why_as_maki_answers_it() {
        // `maki acp`'s answers, from live runs: a usage limit, and an
        // error it does not explain.
        let limited = r#"{"jsonrpc":"2.0","id":"roamgate-acp-prompt-1","error":{"code":-32603,"message":"usage limit reached (proxy/gpt-6.1-sol): The usage limit has been reached","data":{"maki":{"kind":"usage_limit","provider":"proxy","model":"gpt-6.1-sol","subscription":null,"message":"The usage limit has been reached","retryAfter":null,"resetsAt":null}}}}"#;
        let mut codec = running();
        let ended = codec.line(limited);
        let result = ended.iter().find(|e| e["kind"] == "result").unwrap();
        assert_eq!(result["subtype"], "error");
        assert_eq!(
            Value::Object(result["turn_error"].as_object().unwrap().clone()),
            json!({"kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
                "subscription": null, "window": null,
                "message": "The usage limit has been reached",
                "retry_after": null, "resets_at": null})
        );
        let plain = r#"{"jsonrpc":"2.0","id":"roamgate-acp-prompt-1","error":{"code":-32603,"message":"rate limited, try again in a moment","data":"rate limited, try again in a moment"}}"#;
        let mut codec = running();
        let ended = codec.line(plain);
        let result = ended.iter().find(|e| e["kind"] == "result").unwrap();
        assert_eq!(
            result["turn_error"],
            json!({"kind": "error", "message": "rate limited, try again in a moment"})
        );
        assert_eq!(result["text"], "rate limited, try again in a moment");
    }
}
