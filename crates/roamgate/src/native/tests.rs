use super::*;
use roamgate_base::paths::Platform;
use roamgate_conversation::driver::{DriverMessage, StartOptions};

fn data(dir: &tempfile::TempDir) -> DataContext {
    DataContext::new(dir.path(), Platform::Unix, None)
}

#[test]
fn pi_uses_a_private_session_and_waits_for_settlement() {
    let dir = tempfile::tempdir().unwrap();
    let registry = drivers(&data(&dir));
    let pi = &registry["pi"];
    let command = pi.start_command(&StartOptions {
        session_id: "specified".into(),
        ..Default::default()
    });
    assert_eq!(
        command["argv"],
        json!([
            "pi",
            "--mode",
            "rpc",
            "--no-extensions",
            "--no-mcp",
            "--no-approve",
            "--tools",
            "read,grep,find,ls",
            "--session-id",
            "specified"
        ])
    );
    let mut codec = pi.create_codec();
    let msg = DriverMessage {
        text: "look".into(),
        uuid: "first".into(),
        ..Default::default()
    };
    let lines = codec.message(&msg);
    assert_eq!(pi.parse_written_message(&lines[0]).unwrap().text, "look");
    assert_eq!(pi.input_kind(&lines[0]).kind, "prompt");
    assert!(codec.line("not json").is_empty());
    codec.line(r#"{"type":"message_start","message":{"role":"assistant"}}"#);
    let update=codec.line(r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"hel"}}"#);
    assert_eq!(update[0]["text"], "hel");
    let done=codec.line(r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"hello"}]}}"#);
    assert_eq!(done[0]["message_id"], update[0]["message_id"]);
    assert_eq!(done[0]["text"], "hello");
    assert!(codec.line(r#"{"type":"agent_end"}"#).is_empty());
    let settled = codec.line(r#"{"type":"agent_settled","aborted":false}"#);
    assert_eq!(settled[0]["kind"], "result");
    assert_eq!(settled[0]["is_error"], false);
    let err =
        codec.line(r#"{"type":"response","command":"prompt","success":false,"error":"no auth"}"#);
    assert_eq!(err[0]["text"], "no auth");
    assert_eq!(err[0]["is_error"], true);
    let ask = codec.line(
        r#"{"type":"extension_ui_request","method":"confirm","id":"choice","title":"Proceed?"}"#,
    );
    let denied: Value = serde_json::from_str(&codec.answer(&ask[0], None)[0]).unwrap();
    assert_eq!(denied["confirmed"], false);
    assert_eq!(
        codec.line(r#"{"type":"agent_settled","aborted":true}"#)[0]["interrupted"],
        true
    );
}

#[test]
fn acp_adapters_are_host_configured_and_never_shadow_builtins() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(&dir);
    let config = data.data_root().join("local-acp.json");
    data.replace_data_file(
        &config,
        serde_json::to_string(&json!({
            "codex":{"program":dir.path().join("example"),"args":["acp"]},
            "unsafe":{"program":"./from-project"}
        }))
        .unwrap()
        .as_bytes(),
        0o600,
    )
    .unwrap();
    let drivers = drivers(&data);
    assert_eq!(drivers["codex"].agent(), "codex");
    assert_eq!(drivers.keys().filter(|k| k.starts_with("acp-")).count(), 1);
    for (name, driver) in &drivers {
        if !name.starts_with("acp-") && !matches!(name.as_str(), "gemini" | "kimi" | "opencode") {
            continue;
        }
        let mut codec = driver.create_codec();
        let init: Value =
            serde_json::from_str(&codec.on_start(&driver.new_session_id(), "/project")[0]).unwrap();
        assert_eq!(init["method"], "initialize");
        codec.line(&json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1,"agentCapabilities":{}}}).to_string());
        let new: Value = serde_json::from_str(&codec.pending_writes()[0]).unwrap();
        assert_eq!(new["method"], "session/new");
        assert_eq!(new["params"]["cwd"], "/project");
    }
}

#[tokio::test]
async fn local_chat_replays_the_final_block_only_and_rejects_stale_answers() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(roamgate_base::clock::SystemClock);
    let chats = Chats::new(data(&dir), clock.clone());
    let reply = chats
        .call(json!({"op":"create","cwd":dir.path(),"agent":"codex"}))
        .await
        .unwrap();
    let id = &reply["id"];
    let chat = chats.directory.get().unwrap().lock().await[id.as_str().unwrap()].clone();
    let view = chat.view.clone();
    for (kind, text) in [
        ("delta", "hi"),
        ("delta", " there"),
        ("block_stop", "hello"),
    ] {
        view.event(json!({"type":kind,"message_id":"one","index":1,"text":text}));
    }
    let state = chat.state(&json!({"revision":reply["revision"]}));
    assert_eq!(state["messages"].as_array().unwrap().len(), 1);
    assert_eq!(state["messages"][0]["text"], "hello");
    let token = tokio_util::sync::CancellationToken::new();
    let ask = tokio::spawn(view.clone().ask(ConversationPrompt {
        tool: "write".into(),
        input: Value::Null,
        can_always: false,
        always_label: None,
        questions: None,
        timeout_ms: 0,
        signal: token.clone(),
    }));
    tokio::task::yield_now().await;
    let req = chat.state(&Value::Null)["prompts"][0]["id"].clone();
    assert!(req.is_string());
    token.cancel();
    assert!(ask.await.unwrap().is_none());
    assert!(
        view.answer(&json!({"prompt_id":req,"answer":"allow"}))
            .is_err()
    );
    chats.shutdown().await;
    let restored = Chats::new(data(&dir), clock);
    let state = restored.call(json!({"op":"state","id":id})).await.unwrap();
    assert_eq!(state["messages"][0]["text"], "hello");
    assert_eq!(state["prompts"], json!([]));
}
