use super::*;
use roamgate_base::paths::Platform;
use roamgate_conversation::driver::{DriverMessage, StartOptions};

fn data(dir: &tempfile::TempDir) -> DataContext {
    DataContext::new(dir.path(), Platform::Unix, None)
}

#[tokio::test]
async fn flat_chats_share_one_main_checkout_that_survives_archiving() {
    let dir = tempfile::tempdir().unwrap();
    let data = data(&dir);
    let cwd = dir.path().canonicalize().unwrap();
    let clock = Arc::new(roamgate_base::clock::SystemClock);
    for id in ["a", "b"] {
        let old = json!({
            "id":id, "agent":"codex", "cwd":cwd, "session_id":id, "updated":1,
            "messages":[{"role":"user","text":id}], "running":false,"archived":false
        });
        data.replace_data_file(
            &data
                .data_root()
                .join("local-chats")
                .join(format!("{id}.json")),
            &serde_json::to_vec(&old).unwrap(),
            0o600,
        )
        .unwrap();
    }
    let chats = Chats::new(data.clone(), clock.clone());
    let list = chats.call(json!({"op":"list"})).await.unwrap();
    assert_eq!(
        list["worktrees"],
        json!([{"workspace":cwd,"cwd":cwd,"agent":"codex","branch":null}])
    );
    assert_eq!(list["chats"].as_array().unwrap().len(), 2);
    for id in ["a", "b"] {
        let state = chats.call(json!({"op":"state","id":id})).await.unwrap();
        assert_eq!(state["messages"][0]["text"], id);
        chats.call(json!({"op":"archive","id":id})).await.unwrap();
    }
    chats.shutdown().await;
    let restarted = Chats::new(data, clock);
    let next = restarted.call(json!({"op":"list"})).await.unwrap();
    assert_eq!(next["worktrees"], list["worktrees"]);
    assert_eq!(next["chats"], json!([]));
}

#[test]
fn pi_preserves_default_tools_and_waits_for_session_settlement() {
    let dir = tempfile::tempdir().unwrap();
    let registry = drivers(&data(&dir));
    let pi = &registry["pi"];
    let command = pi.start_command(&StartOptions {
        session_id: "specified".into(),
        ..Default::default()
    });
    assert_eq!(
        command["argv"],
        json!(["pi", "--mode", "rpc", "--session-id", "specified"])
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
    let picture = DriverMessage {
        images: vec![roamgate_conversation::driver::DriverImage {
            data: Some("YWJj".into()),
            media_type: Some("image/png".into()),
            ..Default::default()
        }],
        ..msg
    };
    let prompt: Value = serde_json::from_str(&codec.message(&picture)[0]).unwrap();
    assert_eq!(
        prompt["images"],
        json!([{"type":"image","mimeType":"image/png","data":"YWJj"}])
    );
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

#[test]
fn standard_acp_negotiates_image_support_before_writing_the_first_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let registry = drivers(&data(&dir));
    let driver = &registry["opencode"];
    for supported in [false, true] {
        let mut codec = driver.create_codec();
        let init: Value =
            serde_json::from_str(&codec.on_start(&driver.new_session_id(), "/project")[0]).unwrap();
        let input = DriverMessage {
            images: vec![roamgate_conversation::driver::DriverImage {
                path: "/local/test.png".into(),
                media_type: Some("image/png".into()),
                data: Some("YWJj".into()),
            }],
            ..Default::default()
        };
        assert!(codec.message(&input).is_empty());
        codec.line(&json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":supported}}}}).to_string());
        let new: Value = serde_json::from_str(&codec.pending_writes()[0]).unwrap();
        codec.line(
            &json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"one"}}).to_string(),
        );
        let prompt: Value = serde_json::from_str(&codec.pending_writes()[0]).unwrap();
        let block = &prompt["params"]["prompt"][0];
        if supported {
            assert_eq!(
                block,
                &json!({"type":"image","data":"YWJj","mimeType":"image/png"})
            );
        } else {
            assert_eq!(block["type"], "text");
            assert!(block["text"].as_str().unwrap().contains("/local/test.png"));
        }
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
    let chat = chats.directory.get().unwrap().lock().await.chats[id.as_str().unwrap()].clone();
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

#[test]
fn pi_controls_preserve_nested_model_ids_and_omit_absent_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut codec = drivers(&data(&dir))["pi"].create_codec();
    let params = json!({"model":"router/team/model"});
    let line = codec
        .request("set_model", params.as_object().unwrap(), "switch")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line[0]).unwrap(),
        json!({
            "type":"set_model","provider":"router","modelId":"team/model","id":"switch"
        })
    );
    let answer = codec.line(r#"{"type":"response","id":"switch","command":"set_model","success":true,"data":{"provider":"router","id":"team/model"}}"#);
    assert!(!answer[0].contains_key("error"));
    assert_eq!(answer[0]["response"]["id"], "team/model");
    let failure = codec.line(r#"{"type":"response","id":"level","command":"set_thinking_level","success":false,"error":"invalid level"}"#);
    assert_eq!(failure[0]["error"], "invalid level");
    assert!(
        codec
            .request("set_mode", &Default::default(), "bad")
            .is_none()
    );
}

#[test]
fn direct_acp_options_wait_for_handshake_and_refresh_without_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let registry = drivers(&data(&dir));
    let agent = &registry["dsh"];
    assert_eq!(
        agent.start_command(&StartOptions::default())["argv"],
        json!(["dsh", "acp"])
    );
    let mut codec = agent.create_codec();
    codec.on_start("", "/demo");
    let options = "get_config_options";
    assert!(
        codec
            .request(options, &Default::default(), "list")
            .unwrap()
            .is_empty()
    );
    codec.line(r#"{"id":"roamgate-acp-init","result":{"protocolVersion":1}}"#);
    codec.pending_writes();
    let response = codec.line(r#"{"id":"roamgate-acp-new","result":{"sessionId":"s","configOptions":[{"id":"model","currentValue":"one"}]}}"#);
    assert_eq!(response[1]["request_id"], "list");
    assert_eq!(
        response[1]["response"]["configOptions"][0]["currentValue"],
        "one"
    );
    assert!(codec.pending_writes().is_empty());
    let params = json!({"configId":"model","value":"two"});
    let switch = codec
        .request("set_config_option", params.as_object().unwrap(), "pick")
        .unwrap();
    let request: Value = serde_json::from_str(&switch[0]).unwrap();
    assert_eq!(request["method"], "session/set_config_option");
    assert_eq!(
        request["params"],
        json!({"sessionId":"s","configId":"model","value":"two"})
    );
    codec.line(r#"{"id":"pick","result":{"configOptions":[{"id":"model","currentValue":"two"}]}}"#);
    assert_eq!(
        codec.cached_control(options).unwrap().response.unwrap()["configOptions"][0]["currentValue"],
        "two"
    );
    codec.on_start("", "/demo");
    assert!(codec.cached_control(options).is_none());
    codec.line(
        r#"{"id":"roamgate-acp-new","error":{"code":-32000,"message":"Authentication required"}}"#,
    );
    assert_eq!(
        codec.cached_control(options).unwrap().error.as_deref(),
        Some("Authentication required")
    );
}

#[test]
fn kimi_only_treats_the_specific_confirmation_of_a_plan_request_as_success() {
    let dir = tempfile::tempdir().unwrap();
    let mut codec = drivers(&data(&dir))["kimi"].create_codec();
    codec.on_start("s", "/demo");
    codec.line(r#"{"id":"roamgate-acp-load","result":{"configOptions":[{"id":"mode","type":"select","currentValue":"default"}]}}"#);
    let failure = |id: &str, details: &str| {
        json!({"id":id,"error":{"code":-32603,"message":"Internal error","data":{"details":details}}}).to_string()
    };
    let plan = json!({"configId":"mode","value":"plan"});
    let params = plan.as_object().unwrap();
    codec.request("set_config_option", params, "first").unwrap();
    let failed = codec.line(&failure("first", "Other error"));
    assert_eq!(failed[0]["error"], "Internal error");
    codec
        .request("set_config_option", params, "second")
        .unwrap();
    let unmatched = codec.line(&failure("other", "Already in plan mode"));
    assert_eq!(unmatched[0]["error"], "Internal error");
    let confirmed = codec.line(&failure("second", "Already in plan mode"));
    assert!(!confirmed[0].contains_key("error"));
    let current = codec
        .cached_control("get_config_options")
        .unwrap()
        .response
        .unwrap();
    assert_eq!(current["configOptions"][0]["currentValue"], "plan");
}
