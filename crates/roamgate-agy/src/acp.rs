//! Antigravity CLI headless protocol driver over Agent Client Protocol
//! (`agy acp --stdio`): conversation mode's shared ACP codec
//! ([`roamgate_conversation::acp`]) with AGY's flavor, flags, modes and
//! permission rules.

use roamgate_agents::js;
use roamgate_conversation::acp::{self, AcpCodec, AcpFlavor, AcpModels};
use roamgate_conversation::reviewer::ReviewClass;
use serde_json::{Value, json};

use roamgate_conversation::driver::{
    BoxFuture, CommandContext, CommandNotice, DriverCodec, DriverEvent, DriverPrompt,
    HolderStartCommand, InputKind, ModelDriver, ProtocolDriver, StartOptions, UNNAMED_SESSION_ID,
    WrittenMessage,
};
/// AGY's `settings.json`, relative to its home.
pub const SETTINGS_FILE: &str = ".gemini/antigravity-cli/settings.json";
/// The mode where AGY goes on by itself: what it still asks is reviewed
/// first ([`roamgate_conversation::reviewer`]).
pub const REVIEWED_MODE: &str = "auto";

/// Flags from an interactive `agy` TUI that `agy acp` also accepts.
const ACP_KEPT_FLAGS: [&str; 4] = [
    "--add-dir",
    "--agent",
    "--dangerously-skip-permissions",
    "--sandbox",
];

/// AGY's conversation capabilities (`AgentChatCapabilities`).
pub fn agy_capabilities() -> Value {
    json!({
        "steer": false,
        "questions": false,
        "alwaysAllow": true,
        "rewind": null,
        "promptSuggestions": false,
        "shellLines": "prelude",
        "backgroundTasks": false,
        "images": "base64",
        "slashCommands": "agy",
        "models": true,
        "mcp": false,
        "backgroundTools": false,
    })
}

/// Filters interactive `agy` flags down to those `agy acp` accepts.
pub fn acp_flags(flags: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut index = 0;
    while index < flags.len() {
        let arg = &flags[index];
        let name = arg.split('=').next().unwrap_or("");
        if !ACP_KEPT_FLAGS.contains(&name) {
            // Skip value of single-arg non-ACP flags like --model foo.
            if matches!(
                name,
                "--model" | "--mode" | "--effort" | "--settings" | "--project"
            ) && !arg.contains('=')
            {
                index += 2;
                continue;
            }
            index += 1;
            continue;
        }
        kept.push(arg.clone());
        if matches!(name, "--add-dir" | "--agent")
            && !arg.contains('=')
            && let Some(value) = flags.get(index + 1)
        {
            kept.push(value.clone());
            index += 2;
            continue;
        }
        index += 1;
    }
    kept
}

/// The TUI's `--mode X` (or `--mode=X`), the last one given.
pub fn flag_mode(flags: &[String]) -> Option<String> {
    let mut mode = None;
    let mut words = flags.iter();
    while let Some(word) = words.next() {
        if word == "--mode" {
            mode = words.next().cloned();
        } else if let Some(value) = word.strip_prefix("--mode=") {
            mode = Some(value.to_owned());
        }
    }
    mode.filter(|mode| !mode.is_empty())
}

/// The `mode` of AGY's `settings.json` text.
pub fn settings_mode(text: &str) -> Option<String> {
    match serde_json::from_str::<Value>(text).ok()? {
        Value::Object(settings) => settings
            .get("mode")
            .and_then(Value::as_str)
            .filter(|mode| !mode.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

/// Arguments for `agy acp --stdio`.
pub fn headless_agy_args(flags: &[String]) -> Vec<String> {
    let mut args = vec!["acp".to_owned(), "--stdio".to_owned()];
    args.extend(acp_flags(flags));
    args
}

/// AGY's ACP: its ids (`agy-msg-1`), its `auto` mode reviewed, and
/// `session/set_model`.
#[derive(Clone, Debug, Default)]
pub struct AgyFlavor;

impl AcpFlavor for AgyFlavor {
    const ID_PREFIX: &'static str = "agy";
    const REVIEWED_MODE: Option<&'static str> = Some(REVIEWED_MODE);
}

/// Stateful ACP JSON-RPC 2.0 codec for `agy acp --stdio`.
pub type AgyAcpCodec = AcpCodec<AgyFlavor>;

/// AGY model switching via ACP `session/set_model`.
pub const AGY_MODELS: AcpModels = AcpModels {
    display_name: "AGY",
    // AGY offers its models as the `model` configuration option of
    // `session/new`: /model lists those, never the profile's Claude ones.
    lists: true,
};

/// What the pane holder starts for an AGY conversation session.
pub fn holder_start_command(options: &StartOptions) -> HolderStartCommand {
    acp::holder_start_command(
        options,
        "agy",
        headless_agy_args(options.flags.as_deref().unwrap_or(&[])),
        "ROAMGATE_AGY_SESSION",
    )
}

/// Antigravity CLI headless protocol driver (`agy acp --stdio`).
pub struct AgyProtocolDriver;

impl ProtocolDriver for AgyProtocolDriver {
    fn agent(&self) -> &str {
        "agy"
    }

    fn display_name(&self) -> &str {
        "AGY"
    }

    fn capabilities(&self) -> Value {
        agy_capabilities()
    }

    fn start_command(&self, options: &StartOptions) -> HolderStartCommand {
        holder_start_command(options)
    }

    fn mode_settings_file(&self) -> Option<&str> {
        Some(SETTINGS_FILE)
    }

    fn start_mode(&self, flags: &[String], settings: Option<&str>) -> Option<String> {
        flag_mode(flags).or_else(|| settings_mode(settings?))
    }

    fn create_codec(&self) -> Box<dyn DriverCodec> {
        Box::new(AgyAcpCodec::default())
    }

    fn prompt_of(&self, request: &DriverEvent) -> DriverPrompt {
        let suggestions = request
            .get("suggestions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        let always_label = if suggestions == 0 {
            crate::permissions::suggest_allow_rule(&input)
        } else {
            None
        };
        DriverPrompt {
            tool: js::sv(request.get("tool_name")).to_owned(),
            input,
            can_always: suggestions > 0 || always_label.is_some(),
            always_label,
            questions: None,
        }
    }

    fn add_permission_allow(
        &self,
        existing: Option<&str>,
        rule: &str,
    ) -> Result<Option<String>, String> {
        crate::permissions::add_permission_allow(existing, rule)
    }

    fn matches_permission_rule(&self, rule: &str, input: &Value) -> bool {
        crate::permissions::matches_command_rule(rule, input)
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
        Some(&AGY_MODELS)
    }

    /// ACP's `session/new` names the session.
    fn new_session_id(&self) -> String {
        UNNAMED_SESSION_ID.to_owned()
    }

    fn command<'a>(
        &'a self,
        text: &'a str,
        context: &'a dyn CommandContext,
    ) -> Option<BoxFuture<'a, CommandNotice>> {
        crate::commands::command(text, context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_conversation::driver::{CodecHints, DriverMessage};

    /// AGY (1.x) answers `session/load` with both `models` (each model at
    /// each effort) and the `model` configuration option; /model lists the
    /// option's models, AGY's own, never the profile's Claude ones.
    #[test]
    fn models_are_listed_from_agy_s_model_option() {
        assert!(AGY_MODELS.lists_own());
        let mut codec = AgyAcpCodec::default();
        codec.on_start("conv-123", "/work/repo");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}"#);
        codec.pending_writes();
        let options = r#"[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"},{"value":"gemini-4-carbon","name":"Gemini Carbon"},{"value":"claude-opus-5-5","name":"Claude Opus 5.5"}]}]"#;
        codec.line(&format!(
            r#"{{"jsonrpc":"2.0","id":"roamgate-acp-load","result":{{"sessionId":"conv-123","models":{{"currentModelId":"gemini-4-neon-high","availableModels":[{{"modelId":"gemini-4-neon-high","name":"Gemini Neon (High)"}}]}},"configOptions":{options}}}}}"#
        ));
        assert_eq!(codec.current_model(), Some("gemini-4-neon"));
        // Listing sets the option to the value it has: AGY answers with
        // every option, the models among them.
        let list = codec
            .request("list_models", &Default::default(), "r-1")
            .unwrap();
        let sent: Value = serde_json::from_str(&list[0]).unwrap();
        assert_eq!(sent["method"], "session/set_config_option");
        assert_eq!(sent["params"]["configId"], "model");
        assert_eq!(sent["params"]["value"], "gemini-4-neon");
        let answer = codec.line(&format!(
            r#"{{"jsonrpc":"2.0","id":"r-1","result":{{"configOptions":{options}}}}}"#
        ));
        assert_eq!(answer[0]["kind"], "control_response");
        let models = answer[0]["response"]["models"].as_array().unwrap();
        let values: Vec<&str> = models.iter().filter_map(|m| m["value"].as_str()).collect();
        assert_eq!(
            values,
            ["gemini-4-neon", "gemini-4-carbon", "claude-opus-5-5"]
        );
        // Switching still goes through AGY's session/set_model.
        let mut params = roamgate_conversation::driver::Object::new();
        params.insert("model".into(), json!("gemini-4-carbon"));
        let set = codec.request("set_model", &params, "r-2").unwrap();
        assert!(set[0].contains(r#""method":"session/set_model""#));
        // A reader restored from the saved state still lists them.
        let mut after = AgyAcpCodec::default();
        after.restore(&codec.save());
        let again = after
            .request("list_models", &Default::default(), "r-3")
            .unwrap();
        assert!(again[0].contains("session/set_config_option"));
    }

    #[test]
    fn handshake_resumes_and_flushes_buffered_prompt() {
        let mut codec = AgyAcpCodec::default();
        let start = codec.on_start("conv-123", "/work/repo");
        assert_eq!(start.len(), 1);
        assert!(start[0].contains("\"method\":\"initialize\""));

        // Prompt written before session/resume completes is buffered.
        let early = codec.message(&DriverMessage {
            text: "Continue task".into(),
            uuid: "u-1".into(),
            ..Default::default()
        });
        assert!(early.is_empty());

        // Initialize response queues session/resume.
        let events = codec
            .line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        assert!(events.is_empty());
        let pending = codec.pending_writes();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].contains("\"method\":\"session/resume\""));
        assert!(pending[0].contains("\"sessionId\":\"conv-123\""));

        // Resume response emits init and flushes the buffered prompt.
        let events = codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-resume","result":{"sessionId":"conv-123","models":{"currentModelId":"gemini-3-pro","availableModels":[{"modelId":"gemini-3-pro","name":"Gemini 3 Pro"}]}}}"#);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "init");
        assert_eq!(events[0]["session_id"], "conv-123");
        assert_eq!(events[0]["model"], "gemini-3-pro");

        let flushed = codec.pending_writes();
        assert_eq!(flushed.len(), 1);
        assert!(flushed[0].contains("\"method\":\"session/prompt\""));
        assert!(flushed[0].contains("Continue task"));
    }

    #[test]
    fn loads_an_existing_session_without_streaming_what_agy_writes_back() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("conv-123", "/work/repo");
        // The user's message arrives while agy starts.
        assert!(
            codec
                .message(&DriverMessage {
                    text: "and now?".into(),
                    uuid: "u-2".into(),
                    ..Default::default()
                })
                .is_empty()
        );
        // agy 1.5 says it can load: session/load, not session/resume.
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}"#);
        let pending = codec.pending_writes();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].contains("\"method\":\"session/load\""));
        assert!(pending[0].contains("\"sessionId\":\"conv-123\""));

        // The conversation agy writes back before its answer: no turn, no
        // user replay settling the message, but its context still counts.
        for update in [
            r#"{"sessionUpdate":"tool_call","toolCallId":"call_old","name":"read_file","args":{"Path":"a.gd"},"status":"completed"}"#,
            r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Thinking back"}}"#,
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Earlier answer."}}"#,
        ] {
            let events = codec.line(&format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"conv-123","update":{update}}}}}"#
            ));
            assert!(events.is_empty(), "{update}: {events:?}");
        }
        let usage = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"conv-123","update":{"sessionUpdate":"usage_update","used":900,"size":100000}}}"#);
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0]["kind"], "context_usage");

        // The answer: ready, and the buffered prompt goes.
        let events = codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-load","result":{"models":{"currentModelId":"gemini-3-pro"}}}"#);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "init");
        assert_eq!(events[0]["session_id"], "conv-123");
        let flushed = codec.pending_writes();
        assert_eq!(flushed.len(), 1);
        assert!(flushed[0].contains("and now?"));

        // The turn streams its own text only, and its result says so.
        let events = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"conv-123","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Fresh answer."}}}}"#);
        let kinds: Vec<&str> = events.iter().map(|e| js::sv(e.get("kind"))).collect();
        assert_eq!(kinds, ["user_replay", "block_start", "delta"]);
        assert_eq!(events[2]["text"], "Fresh answer.");
        let prompt: Value = serde_json::from_str(&flushed[0]).unwrap();
        let events = codec.line(
            &json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}})
                .to_string(),
        );
        let result = events.iter().find(|e| e["kind"] == "result").unwrap();
        assert_eq!(result["text"], "Fresh answer.");
    }

    #[test]
    fn a_failed_load_starts_a_new_session() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("conv-gone", "/work/repo");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"load":{}}}}}"#);
        assert!(codec.pending_writes()[0].contains("\"method\":\"session/load\""));
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-load","error":{"code":-32000,"message":"not found"}}"#);
        assert!(codec.pending_writes()[0].contains("\"method\":\"session/new\""));
        // No longer loading: a new session's updates are its turn's.
        let events = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hi"}}}}"#);
        assert!(!events.is_empty());
    }

    /// A session new'd with these modes, the desired one hinted, and a
    /// prompt buffered: what it writes once ready.
    fn ready_with(desired: Option<&str>, modes: &str) -> (AgyAcpCodec, Vec<String>) {
        let mut codec = AgyAcpCodec::default();
        codec.hint(&CodecHints {
            mode: desired.map(str::to_owned),
            ..CodecHints::default()
        });
        codec.on_start(UNNAMED_SESSION_ID, "/work/repo");
        codec.message(&DriverMessage {
            text: "Run the tests".into(),
            uuid: "u-1".into(),
            ..Default::default()
        });
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let _ = codec.pending_writes();
        codec.line(&format!(
            r#"{{"jsonrpc":"2.0","id":"roamgate-acp-new","result":{{"sessionId":"s-1"{modes}}}}}"#
        ));
        let written = codec.pending_writes();
        (codec, written)
    }

    const MODES: &str = r#","modes":{"currentModeId":"default","availableModes":[{"id":"default"},{"id":"accept-edits"},{"id":"auto"},{"id":"plan"}]}"#;

    #[test]
    fn a_new_session_is_put_in_its_desired_mode_before_the_first_prompt() {
        let (mut codec, written) = ready_with(Some("auto"), MODES);
        assert_eq!(written.len(), 2);
        assert_eq!(
            js::parse(&written[0]).unwrap(),
            json!({"jsonrpc": "2.0", "id": "roamgate-acp-mode", "method": "session/set_mode", "params": {"sessionId": "s-1", "modeId": "auto"}})
        );
        assert!(written[1].contains("\"method\":\"session/prompt\""));
        assert_eq!(codec.reviewed_mode().as_deref(), Some("auto"));
        // Its answer is the codec's own: no event.
        assert!(
            codec
                .line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-mode","result":{}}"#)
                .is_empty()
        );
        assert_eq!(codec.reviewed_mode().as_deref(), Some("auto"));
    }

    #[test]
    fn a_refused_mode_leaves_the_session_in_the_one_it_started_in() {
        let (mut codec, _) = ready_with(Some("auto"), MODES);
        codec.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-mode","error":{"code":-32602,"message":"no"}}"#,
        );
        assert_eq!(codec.reviewed_mode(), None);
        assert_eq!(codec.save()["current_mode"], "default");
    }

    #[test]
    fn no_mode_is_set_when_none_is_desired_offered_or_needed() {
        for (desired, modes) in [
            (None, MODES),
            (Some("yolo"), MODES),
            (Some("default"), MODES),
        ] {
            let (codec, written) = ready_with(desired, modes);
            assert_eq!(written.len(), 1, "{desired:?}");
            assert!(written[0].contains("session/prompt"));
            assert_eq!(codec.reviewed_mode(), None);
        }
        // An agent that lists no modes is asked all the same.
        let (_, written) = ready_with(Some("auto"), "");
        assert!(written[0].contains("session/set_mode"));
    }

    #[test]
    fn reads_and_edits_are_told_from_the_rest_for_the_reviewer() {
        let mut codec = AgyAcpCodec::default();
        let mut request = |kind: &str, locations: &str| {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":9,"method":"session/request_permission","params":{{"toolCall":{{"toolCallId":"t","title":"x","kind":"{kind}","locations":{locations}}},"options":[]}}}}"#
            );
            codec.line(&line).remove(0)
        };
        let driver = AgyProtocolDriver;
        assert_eq!(
            driver.review_class(&request("read", "[]")),
            ReviewClass::ReadOnly
        );
        assert_eq!(
            driver.review_class(&request("search", "[]")),
            ReviewClass::ReadOnly
        );
        assert_eq!(
            driver.review_class(&request("edit", r#"[{"path":"/w/a.rs"},{"path":"b.rs"}]"#)),
            ReviewClass::Edit(vec!["/w/a.rs".into(), "b.rs".into()])
        );
        assert_eq!(
            driver.review_class(&request("execute", "[]")),
            ReviewClass::Other
        );
        assert_eq!(
            driver.review_class(&request("delete", "[]")),
            ReviewClass::Other
        );
    }

    #[test]
    fn the_start_mode_is_the_tui_flag_else_the_setting() {
        let driver = AgyProtocolDriver;
        let flags = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            driver.start_mode(
                &flags(&["--model", "x", "--mode", "plan"]),
                Some(r#"{"mode":"auto"}"#)
            ),
            Some("plan".into())
        );
        assert_eq!(
            driver.start_mode(&flags(&["--mode=accept-edits"]), None),
            Some("accept-edits".into())
        );
        assert_eq!(
            driver.start_mode(&[], Some(r#"{"colorScheme":"dark","mode":"auto"}"#)),
            Some("auto".into())
        );
        assert_eq!(driver.start_mode(&[], Some("not json")), None);
        assert_eq!(driver.start_mode(&[], None), None);
        assert_eq!(driver.mode_settings_file(), Some(SETTINGS_FILE));
    }

    #[test]
    fn the_hinted_mcp_servers_go_in_session_new_and_resume() {
        let server = json!({
            "name": "roamgate",
            "command": "/home/me/.cache/roamgate/bin/roamgate-review",
            "args": ["mcp"],
            "env": [{"name": "HERDR_PANE_ID", "value": "p1"}],
        });
        let params = |line: &str| -> Value {
            serde_json::from_str::<Value>(line).unwrap()["params"]["mcpServers"].clone()
        };
        let mut codec = AgyAcpCodec::default();
        codec.hint(&CodecHints {
            mcp_servers: vec![server.clone()],
            ..CodecHints::default()
        });
        codec.on_start("old-session", "/work/repo");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let resume = codec.pending_writes();
        assert!(resume[0].contains("\"method\":\"session/resume\""));
        assert_eq!(params(&resume[0]), json!([server.clone()]));
        // Kept across a runtime restart: a failed resume still gives them.
        let mut restored = AgyAcpCodec::default();
        restored.restore(&codec.save());
        restored.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-resume","error":{"code":-32000,"message":"gone"}}"#);
        let fresh = restored.pending_writes();
        assert!(fresh[0].contains("\"method\":\"session/new\""));
        assert_eq!(params(&fresh[0]), json!([server]));
        // None hinted: an empty list, as before.
        let mut plain = AgyAcpCodec::default();
        plain.on_start(UNNAMED_SESSION_ID, "/w");
        plain.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        assert_eq!(params(&plain.pending_writes()[0]), json!([]));
    }

    #[test]
    fn resume_error_falls_back_to_session_new() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("missing-session", "/work/repo");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let _ = codec.pending_writes();

        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-resume","error":{"code":-32000,"message":"not found"}}"#);
        let pending = codec.pending_writes();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].contains("\"method\":\"session/new\""));

        let events = codec.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-new","result":{"sessionId":"fresh-456"}}"#,
        );
        assert_eq!(events[0]["kind"], "init");
        assert_eq!(events[0]["session_id"], "fresh-456");
    }

    #[test]
    fn streams_chunks_tools_permissions_and_result() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("", "/work");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let _ = codec.pending_writes();
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-new","result":{"sessionId":"s-1"}}"#);
        let _ = codec.pending_writes();

        let sent = codec.message(&DriverMessage {
            text: "Fix bug".into(),
            uuid: "u-2".into(),
            ..Default::default()
        });
        assert_eq!(sent.len(), 1);
        let parsed_back = AgyProtocolDriver.parse_written_message(&sent[0]).unwrap();
        assert_eq!(parsed_back.text, "Fix bug");
        assert_eq!(parsed_back.uuid.as_deref(), Some("u-2"));

        // Text streaming (first update settles the outbox via user_replay)
        let ev1 = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Working "}}}}"#);
        assert_eq!(ev1.len(), 3);
        assert_eq!(ev1[0]["kind"], "user_replay");
        assert_eq!(ev1[0]["uuid"], "u-2");
        assert_eq!(ev1[0]["text"], "Fix bug");
        assert_eq!(ev1[1]["kind"], "block_start");
        assert_eq!(ev1[2]["kind"], "delta");
        assert_eq!(ev1[2]["text"], "Working ");

        // Tool call closes text block and starts tool
        let ev2 = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"tool_call","toolCallId":"tc-1","title":"run_command","rawInput":{"cmd":"cargo test"}}}}"#);
        assert_eq!(ev2[0]["kind"], "block_stop");
        assert_eq!(ev2[1]["kind"], "block_start");
        assert_eq!(ev2[2]["kind"], "tool_use");
        assert_eq!(ev2[2]["tool_use_id"], "tc-1");

        // Permission request with native allow_always
        let perm = codec.line(r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"tc-1","title":"run_command","rawInput":{"cmd":"cargo test"}},"options":[{"optionId":"opt-once","name":"Allow once","kind":"allow_once"},{"optionId":"opt-always","name":"Always allow","kind":"allow_always"},{"optionId":"opt-deny","name":"Deny","kind":"reject_once"}]}}"#);
        assert_eq!(perm.len(), 1);
        assert_eq!(perm[0]["kind"], "permission_request");
        let prompt = AgyProtocolDriver.prompt_of(&perm[0]);
        assert_eq!(prompt.tool, "run_command");
        assert!(prompt.can_always);
        assert_eq!(prompt.always_label, None);

        // Permission request without allow_always (as real `agy acp` sends):
        // Roamgate synthesizes an AGY-native `command(...)` rule.
        let perm_once_only = codec.line(r#"{"jsonrpc":"2.0","id":8,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"tc-2","title":"/opt/deploy.sh","rawInput":{"CommandLine":"/opt/deploy.sh"}},"options":[{"optionId":"opt-once","name":"Allow once","kind":"allow_once"},{"optionId":"opt-deny","name":"Deny","kind":"reject_once"}]}}"#);
        let prompt_synth = AgyProtocolDriver.prompt_of(&perm_once_only[0]);
        assert!(prompt_synth.can_always);
        assert_eq!(
            prompt_synth.always_label.as_deref(),
            Some("command(/opt/deploy.sh)")
        );

        // Non-command permission without allow_always stays can_always = false.
        let perm_edit = codec.line(r#"{"jsonrpc":"2.0","id":9,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"toolCallId":"tc-3","title":"write_file","rawInput":{"path":"/tmp/x"}},"options":[{"optionId":"opt-once","name":"Allow once","kind":"allow_once"}]}}"#);
        let prompt_edit = AgyProtocolDriver.prompt_of(&perm_edit[0]);
        assert!(!prompt_edit.can_always);
        assert_eq!(prompt_edit.always_label, None);

        let reply = codec.answer(&perm[0], Some(&json!("allow")));
        assert_eq!(reply.len(), 1);
        let reply_json: Value = serde_json::from_str(&reply[0]).unwrap();
        assert_eq!(reply_json["id"], 7);
        assert_eq!(reply_json["result"]["outcome"]["optionId"], "opt-once");
        assert_eq!(AgyProtocolDriver.input_kind(&reply[0]).kind, "acp_response");

        // Tool completion
        let ev3 = codec.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"tool_call_update","toolCallId":"tc-1","status":"completed","rawOutput":"ok"}}}"#);
        assert_eq!(ev3.len(), 1);
        assert_eq!(ev3[0]["kind"], "tool_result");
        assert_eq!(ev3[0]["text"], "ok");

        // Final prompt result
        let res = codec.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-prompt-1","result":{"stopReason":"end_turn"}}"#,
        );
        assert_eq!(res.len(), 1);
        assert_eq!(res[0]["kind"], "result");
        assert_eq!(res[0]["subtype"], "success");
        assert_eq!(res[0]["text"], "Working ");
    }

    #[test]
    fn save_and_restore_preserves_acp_state() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("s-restore", "/tmp");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let _ = codec.pending_writes();
        codec.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-resume","result":{"sessionId":"s-restore"}}"#,
        );
        let saved = codec.save();

        let mut restored = AgyAcpCodec::default();
        restored.restore(&saved);
        let sent = restored.message(&DriverMessage {
            text: "After restart".into(),
            uuid: "u-3".into(),
            ..Default::default()
        });
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("\"sessionId\":\"s-restore\""));
    }

    #[test]
    fn save_and_restore_preserves_pending_prompts() {
        let mut codec = AgyAcpCodec::default();
        codec.on_start("s-pending", "/tmp");
        codec.line(r#"{"jsonrpc":"2.0","id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
        let _ = codec.pending_writes();
        codec.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-resume","result":{"sessionId":"s-pending"}}"#,
        );
        // First prompt starts a turn; second prompt buffers in pending_prompts.
        let first = codec.message(&DriverMessage {
            text: "First".into(),
            uuid: "u-1".into(),
            ..Default::default()
        });
        assert_eq!(first.len(), 1);
        let buffered = codec.message(&DriverMessage {
            text: "Queued question".into(),
            uuid: "u-2".into(),
            ..Default::default()
        });
        assert!(buffered.is_empty());

        let saved = codec.save();
        let mut restored = AgyAcpCodec::default();
        restored.restore(&saved);

        // When the first prompt completes, the buffered prompt flushes.
        let events = restored.line(
            r#"{"jsonrpc":"2.0","id":"roamgate-acp-prompt-1","result":{"stopReason":"end_turn"}}"#,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["kind"], "result");
        let flushed = restored.pending_writes();
        assert_eq!(flushed.len(), 1);
        assert!(flushed[0].contains("\"Queued question\""));
        assert!(flushed[0].contains("\"roamgate_uuid\":\"u-2\""));
    }
}
