//! The codec against lines `codex app-server` 0.174 wrote.

use roamgate_conversation::driver::{CodecHints, DriverImage, StartProfile};

use super::*;

fn rpc(id: &str, result: &str) -> String {
    format!(r#"{{"id":"{id}","result":{result}}}"#)
}

fn note(method: &str, params: &str) -> String {
    format!(r#"{{"method":"{method}","params":{params}}}"#)
}

fn sent(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const THREAD: &str = r#"{"thread":{"id":"t-1","sessionId":"t-1","status":{"type":"idle"},"path":"/h/.codex/sessions/2026/12/12/rollout-x-t-1.jsonl","cwd":"/w"},"model":"gpt-6.2-sol","modelProvider":"openai","cwd":"/w","approvalPolicy":"on-request","sandbox":{"type":"workspaceWrite"},"reasoningEffort":"low"}"#;

const MODELS: &str = r#"{"data":[{"id":"gpt-6.2-sol","model":"gpt-6.2-sol","displayName":"GPT-6.2-Sol","description":"Fast, go-to model.","hidden":false,"supportedReasoningEfforts":[{"reasoningEffort":"low","description":"Fast"},{"reasoningEffort":"high","description":"Deep"}],"defaultReasoningEffort":"low","isDefault":true},{"id":"gpt-6.2-pro","model":"gpt-6.2-pro","displayName":"GPT-6.2-Pro","description":"","hidden":false,"supportedReasoningEfforts":[{"reasoningEffort":"medium","description":""}],"isDefault":false},{"id":"secret","model":"secret","displayName":"Secret","hidden":true,"supportedReasoningEfforts":[]}],"nextCursor":null}"#;

/// A new thread, ready, a prompt sent.
fn running() -> CodexCodec {
    let mut codec = CodexCodec::default();
    codec.hint(&CodecHints {
        mode: Some("auto".into()),
        ..Default::default()
    });
    let init = sent(&codec.on_start(UNNAMED_SESSION_ID, "/w"));
    assert_eq!(init[0]["method"], "initialize");
    assert_eq!(init[0]["params"]["capabilities"]["experimentalApi"], true);
    assert!(codec.line(&rpc(INIT_ID, r#"{"userAgent":"x","codexHome":"/h/.codex","platformFamily":"unix","platformOs":"linux"}"#)).is_empty());
    let writes = sent(&codec.pending_writes());
    assert_eq!(writes[0]["method"], "initialized");
    assert_eq!(writes[1]["method"], "thread/start");
    assert_eq!(
        writes[1]["params"],
        json!({"cwd": "/w", "approvalPolicy": "on-request", "approvalsReviewer": "user", "sandbox": "workspace-write"})
    );
    let ready = codec.line(&rpc(START_ID, THREAD));
    assert_eq!(ready[0]["kind"], "init");
    assert_eq!(ready[0]["session_id"], "t-1");
    assert_eq!(ready[0]["model"], "gpt-6.2-sol");
    let turn = sent(&codec.message(&DriverMessage {
        text: "touch hello.txt".into(),
        uuid: "u-1".into(),
        ..Default::default()
    }));
    assert_eq!(turn[0]["method"], "turn/start");
    assert_eq!(
        turn[0]["params"],
        json!({"threadId": "t-1", "input": [{"type": "text", "text": "touch hello.txt", "text_elements": []}], "clientUserMessageId": "u-1"})
    );
    let started = codec.line(&rpc(
        turn[0]["id"].as_str().unwrap(),
        r#"{"turn":{"id":"turn-1","items":[],"status":"inProgress","error":null}}"#,
    ));
    assert_eq!(started[0]["kind"], "user_replay");
    assert_eq!(started[0]["uuid"], "u-1");
    codec
}

#[test]
fn a_turn_streams_its_messages_runs_a_command_after_its_approval_and_ends() {
    let mut codec = running();
    let mut events = Vec::new();
    for text in [
        note(
            "item/started",
            r#"{"item":{"type":"userMessage","id":"um","content":[]},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
        note(
            "item/started",
            r#"{"item":{"type":"agentMessage","id":"m1","text":"","phase":"commentary"},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
        note(
            "item/agentMessage/delta",
            r#"{"threadId":"t-1","turnId":"turn-1","itemId":"m1","delta":"I'll run "}"#,
        ),
        note(
            "item/agentMessage/delta",
            r#"{"threadId":"t-1","turnId":"turn-1","itemId":"m1","delta":"it."}"#,
        ),
        note(
            "item/completed",
            r#"{"item":{"type":"agentMessage","id":"m1","text":"I'll run it.","phase":"commentary"},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
        note(
            "item/started",
            r#"{"item":{"type":"commandExecution","id":"exec-1","command":"/bin/bash -lc 'touch hello.txt'","cwd":"/w","status":"inProgress","commandActions":[{"type":"unknown","command":"touch hello.txt"}],"aggregatedOutput":null,"exitCode":null},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
    ] {
        events.extend(codec.line(&text));
    }
    let kinds: Vec<&str> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "block_start",
            "delta",
            "delta",
            "block_stop",
            "block_start",
            "tool_use"
        ]
    );
    assert_eq!(events[0]["message_id"], "codex-msg-1");
    assert_eq!(events[5]["name"], "Bash");
    assert_eq!(events[5]["input"], json!({"command": "touch hello.txt"}));
    assert_eq!(events[5]["tool_use_id"], "exec-1");
    assert_eq!(events[5]["index"], 1.0);

    let asked = codec.line(r#"{"method":"item/commandExecution/requestApproval","id":0,"params":{"kind":"command","threadId":"t-1","turnId":"turn-1","itemId":"exec-1","startedAtMs":1,"environmentId":"local","reason":"May I create hello.txt?","command":"/bin/bash -lc 'touch hello.txt'","cwd":"/w","commandActions":[{"type":"unknown","command":"touch hello.txt"}],"proposedExecpolicyAmendment":["touch","hello.txt"],"availableDecisions":["accept",{"acceptWithExecpolicyAmendment":{"execpolicy_amendment":["touch","hello.txt"]}},"cancel"]}}"#);
    assert_eq!(asked[0]["kind"], "permission_request");
    assert_eq!(asked[0]["request_id"], "0");
    assert_eq!(asked[0]["tool_name"], "Bash");
    assert_eq!(
        asked[0]["input"],
        json!({"command": "touch hello.txt", "description": "May I create hello.txt?"})
    );
    let prompt = CodexProtocolDriver.prompt_of(&asked[0]);
    assert_eq!(prompt.tool, "Bash");
    assert!(prompt.can_always);
    assert_eq!(
        CodexProtocolDriver.review_class(&asked[0]),
        ReviewClass::Other
    );
    let always = sent(&codec.answer(&asked[0], Some(&json!("always"))));
    assert_eq!(
        always[0],
        json!({"jsonrpc": "2.0", "id": 0, "result": {"decision": {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["touch", "hello.txt"]}}}})
    );
    assert_eq!(
        CodexProtocolDriver
            .input_kind(&codec.answer(&asked[0], None)[0])
            .kind,
        ANSWER_KIND
    );
    let deny = sent(&codec.answer(&asked[0], Some(&json!("deny"))));
    assert_eq!(deny[0]["result"], json!({"decision": "decline"}));

    let resolved = codec.line(&note(
        "serverRequest/resolved",
        r#"{"threadId":"t-1","requestId":0}"#,
    ));
    assert_eq!(resolved[0]["kind"], "permission_cancel");
    assert_eq!(resolved[0]["request_id"], "0");

    let done = codec.line(&note(
        "item/completed",
        r#"{"item":{"type":"commandExecution","id":"exec-1","command":"/bin/bash -lc 'touch hello.txt'","status":"completed","commandActions":[],"aggregatedOutput":null,"exitCode":0},"threadId":"t-1","turnId":"turn-1"}"#,
    ));
    assert_eq!(done.len(), 1);
    assert_eq!(done[0]["kind"], "tool_result");
    assert_eq!(done[0]["text"], "Exit code: 0");
    assert_eq!(done[0]["is_error"], false);

    let usage = codec.line(&note(
        "thread/tokenUsage/updated",
        r#"{"threadId":"t-1","turnId":"turn-1","tokenUsage":{"total":{"totalTokens":17585},"last":{"totalTokens":17585},"modelContextWindow":475000}}"#,
    ));
    assert_eq!(usage[0]["kind"], "context_usage");
    assert_eq!(usage[0]["used"], 17585.0);
    assert_eq!(usage[0]["size"], 475000.0);

    let mut end = Vec::new();
    for text in [
        note(
            "item/started",
            r#"{"item":{"type":"agentMessage","id":"m2","text":"","phase":"final_answer"},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
        note(
            "item/completed",
            r#"{"item":{"type":"agentMessage","id":"m2","text":"done","phase":"final_answer"},"threadId":"t-1","turnId":"turn-1"}"#,
        ),
        note(
            "turn/completed",
            r#"{"threadId":"t-1","turn":{"id":"turn-1","items":[],"status":"completed","error":null}}"#,
        ),
    ] {
        end.extend(codec.line(&text));
    }
    let kinds: Vec<&str> = end.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["block_start", "delta", "block_stop", "result"]);
    assert_eq!(end[1]["text"], "done");
    assert_eq!(end[3]["subtype"], "success");
    assert_eq!(end[3]["text"], "done");
    assert_eq!(end[3]["session_id"], "t-1");
}

#[test]
fn a_stop_interrupts_the_running_turn_and_is_answered_when_it_ends() {
    let mut codec = running();
    let stop = sent(&codec.interrupt("r-stop"));
    assert_eq!(
        stop[0],
        json!({"jsonrpc": "2.0", "id": "r-stop", "method": "turn/interrupt", "params": {"threadId": "t-1", "turnId": "turn-1"}})
    );
    assert!(codec.line(&rpc("r-stop", "{}")).is_empty());
    let end = codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-1","items":[],"status":"interrupted","error":null}}"#,
    ));
    assert_eq!(end[0]["kind"], "control_response");
    assert_eq!(end[0]["request_id"], "r-stop");
    assert_eq!(end[1]["subtype"], "interrupted");
    assert_eq!(end[1]["interrupted"], true);
}

#[test]
fn a_stop_before_codex_names_the_turn_waits_for_it() {
    let mut codec = CodexCodec::default();
    codec.on_start(UNNAMED_SESSION_ID, "/w");
    codec.line(&rpc(INIT_ID, "{}"));
    codec.pending_writes();
    codec.line(&rpc(START_ID, THREAD));
    let turn = sent(&codec.message(&DriverMessage {
        text: "go".into(),
        uuid: "u-1".into(),
        ..Default::default()
    }));
    assert!(codec.interrupt("r-stop").is_empty());
    codec.line(&rpc(
        turn[0]["id"].as_str().unwrap(),
        r#"{"turn":{"id":"turn-9","status":"inProgress"}}"#,
    ));
    let later = sent(&codec.pending_writes());
    assert_eq!(later[0]["method"], "turn/interrupt");
    assert_eq!(later[0]["params"]["turnId"], "turn-9");
    // No turn at all: Codex's refusal answers the Stop.
    let mut idle = CodexCodec::default();
    idle.on_start(UNNAMED_SESSION_ID, "/w");
    idle.line(&rpc(INIT_ID, "{}"));
    idle.line(&rpc(START_ID, THREAD));
    assert_eq!(idle.interrupt("r-2").len(), 1);
    let answered = idle.line(r#"{"id":"r-2","error":{"code":-32600,"message":"no active turn"}}"#);
    assert_eq!(answered[0]["kind"], "control_response");
}

#[test]
fn a_message_during_a_turn_waits_unless_it_steers() {
    let mut codec = running();
    assert!(
        codec
            .message(&DriverMessage {
                text: "next".into(),
                uuid: "u-2".into(),
                ..Default::default()
            })
            .is_empty()
    );
    let steer = sent(&codec.message(&DriverMessage {
        text: "faster".into(),
        uuid: "u-3".into(),
        steer: true,
        ..Default::default()
    }));
    assert_eq!(steer[0]["method"], "turn/steer");
    assert_eq!(steer[0]["params"]["expectedTurnId"], "turn-1");
    let steered = codec.line(&rpc(
        steer[0]["id"].as_str().unwrap(),
        r#"{"turnId":"turn-1"}"#,
    ));
    assert_eq!(steered[0]["kind"], "user_replay");
    assert_eq!(steered[0]["uuid"], "u-3");
    codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-1","status":"completed"}}"#,
    ));
    let next = sent(&codec.pending_writes());
    assert_eq!(next[0]["method"], "turn/start");
    assert_eq!(next[0]["params"]["clientUserMessageId"], "u-2");
    assert_eq!(
        parse_written_message(&js::stringify(&next[0])),
        Some(WrittenMessage {
            uuid: Some("u-2".into()),
            text: "next".into()
        })
    );
}

#[test]
fn models_efforts_and_modes_are_the_next_turn_s_after_model_list_answers() {
    let mut codec = running();
    codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-1","status":"completed"}}"#,
    ));
    let list = sent(&codec.request("list_models", &Object::new(), "r-1").unwrap());
    assert_eq!(list[0]["method"], "model/list");
    let listed = codec.line(&rpc("r-1", MODELS));
    assert_eq!(
        listed[0]["response"]["models"],
        json!([
            {"value": "gpt-6.2-sol", "label": "GPT-6.2-Sol", "description": "Fast, go-to model."},
            {"value": "gpt-6.2-pro", "label": "GPT-6.2-Pro"},
        ])
    );
    let mut params = Object::new();
    params.insert("model".into(), json!("nope"));
    codec.request("set_model", &params, "r-2").unwrap();
    let refused = codec.line(&rpc("r-2", MODELS));
    assert_eq!(refused[0]["error"], "Codex has no model nope");
    params.insert("model".into(), json!("gpt-6.2-pro"));
    codec.request("set_model", &params, "r-3").unwrap();
    let set = codec.line(&rpc("r-3", MODELS));
    assert!(set[0].get("error").is_none());
    assert_eq!(codec.current_model(), Some("gpt-6.2-pro"));
    let mut effort = Object::new();
    effort.insert("effort".into(), json!("high"));
    codec.request("set_effort", &effort, "r-4").unwrap();
    let refused = codec.line(&rpc("r-4", MODELS));
    assert!(refused[0]["error"].as_str().unwrap().contains("medium"));
    effort.insert("effort".into(), json!("medium"));
    codec.request("set_effort", &effort, "r-5").unwrap();
    codec.line(&rpc("r-5", MODELS));
    let mut mode = Object::new();
    mode.insert("mode".into(), json!("full-access"));
    codec.request("set_mode", &mode, "r-6").unwrap();
    assert_eq!(codec.reviewed_mode(), None);
    codec.line(&rpc("r-6", MODELS));
    let turn = sent(&codec.message(&DriverMessage {
        text: "again".into(),
        uuid: "u-4".into(),
        ..Default::default()
    }));
    let params = &turn[0]["params"];
    assert_eq!(params["model"], "gpt-6.2-pro");
    assert_eq!(params["effort"], "medium");
    assert_eq!(params["approvalPolicy"], "never");
    assert_eq!(params["approvalsReviewer"], "user");
    assert_eq!(params["sandboxPolicy"], json!({"type": "dangerFullAccess"}));
    // Said once: the turn after keeps them without saying them again.
    codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-2","status":"completed"}}"#,
    ));
    let after = sent(&codec.message(&DriverMessage {
        text: "more".into(),
        uuid: "u-5".into(),
        ..Default::default()
    }));
    assert!(after[0]["params"].get("model").is_none());
}

#[test]
fn auto_is_reviewed_and_survives_a_reader_after_this_one() {
    let codec = running();
    assert_eq!(codec.reviewed_mode().as_deref(), Some("auto"));
    let mut after = CodexCodec::default();
    after.restore(&codec.save());
    assert_eq!(after.reviewed_mode().as_deref(), Some("auto"));
    assert_eq!(after.current_model(), Some("gpt-6.2-sol"));
}

#[test]
fn an_existing_thread_is_resumed_else_a_new_one_starts() {
    let mut codec = CodexCodec::default();
    codec.hint(&CodecHints {
        mcp_servers: vec![json!({
            "name": "roamgate",
            "command": "/h/.local/bin/roamgate-review",
            "args": ["mcp", "--agent", "codex"],
            "env": [{"name": "HERDR_PANE_ID", "value": "w1:p1"}],
        })],
        ..Default::default()
    });
    codec.on_start("t-old", "/w");
    codec.line(&rpc(INIT_ID, "{}"));
    let resume = sent(&codec.pending_writes());
    assert_eq!(resume[1]["method"], "thread/resume");
    assert_eq!(
        resume[1]["params"],
        json!({
            "cwd": "/w",
            "config": {"mcp_servers.roamgate": {
                "command": "/h/.local/bin/roamgate-review",
                "args": ["mcp", "--agent", "codex"],
                "env": {"HERDR_PANE_ID": "w1:p1"},
            }},
            "threadId": "t-old",
            "excludeTurns": true,
        })
    );
    assert!(
        codec
            .line(r#"{"id":"roamgate-codex-resume","error":{"code":-32600,"message":"no rollout found for thread id t-old"}}"#)
            .is_empty()
    );
    let start = sent(&codec.pending_writes());
    assert_eq!(start[0]["method"], "thread/start");
    let ready = codec.line(&rpc(START_ID, THREAD));
    assert_eq!(ready[0]["session_id"], "t-1");
}

#[test]
fn file_changes_questions_and_unknown_requests() {
    let mut codec = running();
    let started = codec.line(&note(
        "item/started",
        r#"{"item":{"type":"fileChange","id":"fc-1","changes":[{"path":"/w/a.rs","kind":{"type":"update","move_path":null},"diff":"@@ -1 +1 @@\n-a\n+b\n"}],"status":"inProgress"},"threadId":"t-1","turnId":"turn-1"}"#,
    ));
    assert_eq!(started[1]["name"], "apply_patch");
    assert_eq!(
        started[1]["input"]["input"],
        "*** Begin Patch\n*** Update File: /w/a.rs\n@@ -1 +1 @@\n-a\n+b\n*** End Patch"
    );
    let asked = codec.line(r#"{"method":"item/fileChange/requestApproval","id":4,"params":{"threadId":"t-1","turnId":"turn-1","itemId":"fc-1","startedAtMs":1}}"#);
    assert_eq!(asked[0]["tool_name"], "apply_patch");
    assert_eq!(
        CodexProtocolDriver.review_class(&asked[0]),
        ReviewClass::Edit(vec!["/w/a.rs".into()])
    );
    let allow = sent(&codec.answer(&asked[0], Some(&json!("allow"))));
    assert_eq!(allow[0]["result"], json!({"decision": "accept"}));

    let question = codec.line(r#"{"method":"item/tool/requestUserInput","id":5,"params":{"threadId":"t-1","turnId":"turn-1","itemId":"q-1","isBlocking":true,"autoResolutionMs":null,"questions":[{"id":"q_color","header":"Color","question":"Which color?","isOther":false,"isSecret":false,"options":[{"label":"Red","description":"warm"},{"label":"Blue","description":""}]}]}}"#);
    let prompt = CodexProtocolDriver.prompt_of(&question[0]);
    let questions = prompt.questions.unwrap();
    assert_eq!(
        questions[0],
        json!({"question": "Which color?", "header": "Color", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue"}], "multiSelect": false})
    );
    assert!(!prompt.can_always);
    let answered = sent(&codec.answer(
        &question[0],
        Some(&json!({"answers": {"Which color?": "Blue"}})),
    ));
    assert_eq!(
        answered[0]["result"],
        json!({"answers": {"q_color": {"answers": ["Blue"]}}})
    );

    assert!(
        codec
            .line(r#"{"method":"item/tool/call","id":6,"params":{"tool":"x"}}"#)
            .is_empty()
    );
    let refused = sent(&codec.pending_writes());
    assert_eq!(refused[0]["id"], 6);
    assert_eq!(refused[0]["error"]["code"], -32601);
}

#[test]
fn images_go_inline_as_data_urls_and_failures_end_the_turn_with_codex_s_words() {
    let mut codec = running();
    codec.line(&note(
        "error",
        r#"{"error":{"message":"You've hit your usage limit.","codexErrorInfo":"usageLimitExceeded","additionalDetails":null},"willRetry":false,"threadId":"t-1","turnId":"turn-1"}"#,
    ));
    let end = codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-1","status":"failed","error":null}}"#,
    ));
    assert_eq!(end[0]["subtype"], "error");
    assert_eq!(end[0]["text"], "You've hit your usage limit.");
    let turn = sent(&codec.message(&DriverMessage {
        text: "look".into(),
        uuid: "u-2".into(),
        images: vec![
            DriverImage {
                path: "/up/a.png".into(),
                media_type: Some("image/png".into()),
                data: Some("QUJD".into()),
            },
            DriverImage {
                path: "/up/b.png".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }));
    assert_eq!(
        turn[0]["params"]["input"],
        json!([
            {"type": "text", "text": "look", "text_elements": []},
            {"type": "image", "url": "data:image/png;base64,QUJD"},
            {"type": "localImage", "path": "/up/b.png"},
        ])
    );
}

#[test]
fn the_shell_wrapper_is_left_out_of_commands() {
    assert_eq!(unwrap_shell("/bin/bash -lc 'ls -la'"), "ls -la");
    assert_eq!(unwrap_shell("bash -lc 'echo '\\''hi'\\'''"), "echo 'hi'");
    assert_eq!(
        unwrap_shell("/bin/zsh -lc \"echo \\\"x\\\"\""),
        "echo \"x\""
    );
    assert_eq!(unwrap_shell("cargo test"), "cargo test");
}

#[test]
fn the_holder_runs_codex_app_server_with_the_tui_s_flags_and_the_session_for_the_tools() {
    let command = holder_start_command(&StartOptions {
        session_id: "t-9".into(),
        pane_id: Some("p1".into()),
        cwd: "/w".into(),
        flags: Some(["-m", "gpt-6", "--no-daemon"].map(str::to_owned).to_vec()),
        profile: Some(StartProfile {
            program: "/opt/codex".into(),
            env: vec![("CODEX_HOME".into(), "/acct/codex".into())],
            unset: vec![],
        }),
        ..Default::default()
    });
    assert_eq!(
        Value::Object(command),
        json!({
            "argv": ["/opt/codex", "app-server", "-c", "model=\"gpt-6\""],
            "cwd": "/w",
            "set": {"HERDR_PANE_ID": "p1", roamgate_agent_client::mcp::SESSION_ENV: "t-9", "CODEX_HOME": "/acct/codex"},
        })
    );
}

#[test]
fn a_subagent_s_thread_stays_out_of_the_chat_its_spawn_is_a_row_with_its_end() {
    let mut codec = running();
    let started = codec.line(&note(
        "item/started",
        r#"{"item":{"type":"subAgentActivity","model":"gpt-6.2-sol","reasoningEffort":"low","id":"call_6af9","kind":"started","agentThreadId":"t-child","agentPath":"/root/read_readme"},"threadId":"t-1","turnId":"turn-1"}"#,
    ));
    assert_eq!(started[1]["kind"], "tool_use");
    assert_eq!(started[1]["name"], "spawn_agent");
    assert_eq!(started[1]["input"]["message"], "read_readme");
    assert!(
        codec
            .line(&note(
                "item/completed",
                r#"{"item":{"type":"subAgentActivity","model":"gpt-6.2-sol","reasoningEffort":"low","id":"call_6af9","kind":"started","agentThreadId":"t-child","agentPath":"/root/read_readme"},"threadId":"t-1","turnId":"turn-1"}"#,
            ))
            .is_empty()
    );
    // The child's own turn streams on the same connection.
    for text in [
        note(
            "turn/started",
            r#"{"threadId":"t-child","turn":{"id":"turn-c","status":"inProgress"}}"#,
        ),
        note(
            "item/completed",
            r#"{"item":{"type":"agentMessage","id":"mc","text":"The first line is # probe."},"threadId":"t-child","turnId":"turn-c"}"#,
        ),
        note(
            "turn/completed",
            r#"{"threadId":"t-child","turn":{"id":"turn-c","status":"completed"}}"#,
        ),
    ] {
        assert!(codec.line(&text).is_empty(), "{text}");
    }
    let ended = codec.line(&note(
        "item/completed",
        r#"{"item":{"type":"subAgentActivity","id":"subagent-completed-turn-c","kind":"completed","agentThreadId":"t-child","agentPath":"/root/read_readme"},"threadId":"t-1","turnId":"turn-1"}"#,
    ));
    assert_eq!(ended[0]["kind"], "tool_result");
    assert_eq!(ended[0]["tool_use_id"], "call_6af9");
    assert_eq!(ended[0]["text"], "completed");
    // The parent's turn still runs until its own end.
    let end = codec.line(&note(
        "turn/completed",
        r#"{"threadId":"t-1","turn":{"id":"turn-1","status":"completed"}}"#,
    ));
    assert_eq!(end.last().unwrap()["kind"], "result");
}
