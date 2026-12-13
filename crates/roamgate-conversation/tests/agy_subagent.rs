//! RPC and ConversationService integration tests for direct AGY subagent
//! messaging (`agent_chat.task.send`, `agent_chat.task.state`, and
//! `agent_chat.task.stop`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roamgate_agy::agy_driver;
use roamgate_base::clock::TokioClock;
use roamgate_claude::conversation::claude_driver;
use roamgate_conversation::agy_subagent::{AgySubagentLaunch, SubagentIo, SubagentSpawner};
use roamgate_conversation::driver::{BoxFuture, Drivers};
use roamgate_conversation::images::ConversationImage;
use roamgate_conversation::lease::{LeaseOptions, LeaseStore};
use roamgate_conversation::rpc::{handle_agent_chat_rpc, is_agent_chat_method};
use roamgate_conversation::service::{ConversationService, ServiceOptions};
use roamgate_conversation::shared::{AgentCommand, Lease, Obj};
use roamgate_conversation::testing::{FakeHerdr, FakeHerdrOptions, FakeSpawner, settle};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, oneshot};

const PANE: &str = "w1:p1";

fn obj(value: Value) -> Obj {
    value.as_object().cloned().unwrap_or_default()
}

fn memory_store() -> LeaseStore {
    LeaseStore::new(LeaseOptions {
        connection_id: "c1".into(),
        file: None,
        clock: Arc::new(TokioClock::starting_at(1_767_225_600_000)),
        data: None,
    })
}

fn agy_lease(pane: &str, session: &str, cwd: &str) -> Lease {
    obj(json!({
        "pane_id": pane,
        "session_id": session,
        "cwd": cwd,
        "phase": "conversation",
        "owner": "conversation",
        "agent": "agy",
    }))
}

fn claude_lease(pane: &str, session: &str, cwd: &str) -> Lease {
    obj(json!({
        "pane_id": pane,
        "session_id": session,
        "cwd": cwd,
        "phase": "conversation",
        "owner": "conversation",
    }))
}

#[derive(Clone, Default)]
struct MockAcpState {
    launches: Arc<Mutex<Vec<AgySubagentLaunch>>>,
    received: Arc<Mutex<Vec<Value>>>,
    hold_prompts: Arc<AtomicBool>,
    prompt_release: Arc<Notify>,
    resume_error: Arc<Mutex<Option<String>>>,
    killed: Arc<AtomicUsize>,
}

struct MockAcpSpawner {
    state: MockAcpState,
}

impl SubagentSpawner for MockAcpSpawner {
    fn spawn(&self, launch: &AgySubagentLaunch) -> Result<SubagentIo, String> {
        self.state.launches.lock().unwrap().push(launch.clone());
        let (client_in, server_in) = tokio::io::duplex(64 * 1024);
        let (server_out, client_out) = tokio::io::duplex(64 * 1024);
        let state = self.state.clone();
        let (kill_tx, mut kill_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let mut reader = BufReader::new(server_in).lines();
            let mut writer = server_out;
            let mut in_flight: Option<Value> = None;
            loop {
                tokio::select! {
                    _ = &mut kill_rx => {
                        state.killed.fetch_add(1, Ordering::SeqCst);
                        break;
                    }
                    () = state.prompt_release.notified(), if in_flight.is_some() => {
                        let id = in_flight.take().unwrap();
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {"stopReason": "end_turn"},
                        });
                        if writer.write_all(format!("{resp}\n").as_bytes()).await.is_err() {
                            break;
                        }
                        let _ = writer.flush().await;
                    }
                    line = reader.next_line() => {
                        let Ok(Some(line)) = line else {
                            break;
                        };
                        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                            continue;
                        };
                        state.received.lock().unwrap().push(msg.clone());
                        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                        let id = msg.get("id").cloned();
                        match method {
                            "initialize" => {
                                let resp = json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {"protocolVersion": 1},
                                });
                                let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                let _ = writer.flush().await;
                            }
                            "session/resume" => {
                                let err = state.resume_error.lock().unwrap().clone();
                                let resp = if let Some(err) = err {
                                    json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "error": {"code": -32000, "message": err},
                                    })
                                } else {
                                    json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {
                                            "sessionId": msg["params"]["sessionId"],
                                            "modes": {
                                                "currentModeId": "default",
                                                "availableModes": [
                                                    {"id": "default"},
                                                    {"id": "auto"},
                                                ],
                                            },
                                        },
                                    })
                                };
                                let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                let _ = writer.flush().await;
                            }
                            "session/set_mode" => {
                                let resp = json!({"jsonrpc": "2.0", "id": id, "result": {}});
                                let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                let _ = writer.flush().await;
                            }
                            "session/prompt" => {
                                if state.hold_prompts.load(Ordering::SeqCst) {
                                    in_flight = id;
                                } else {
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {"stopReason": "end_turn"},
                                    });
                                    let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                    let _ = writer.flush().await;
                                }
                            }
                            "session/cancel" => {
                                if let Some(prompt_id) = in_flight.take() {
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": prompt_id,
                                        "result": {"stopReason": "cancelled"},
                                    });
                                    let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                    let _ = writer.flush().await;
                                }
                            }
                            "session/close" => {
                                let resp = json!({"jsonrpc": "2.0", "id": id, "result": {}});
                                let _ = writer.write_all(format!("{resp}\n").as_bytes()).await;
                                let _ = writer.flush().await;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
        });
        let killed = self.state.killed.clone();
        Ok(SubagentIo {
            stdin: Box::new(client_in),
            stdout: Box::new(client_out),
            kill: Box::new(move || {
                killed.fetch_add(1, Ordering::SeqCst);
                let _ = kill_tx.send(());
            }),
            wait_exit: None,
            stderr: None,
        })
    }
}

struct TestEnv {
    service: ConversationService,
    fake: Arc<FakeHerdr>,
    store: LeaseStore,
    acp: MockAcpState,
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        self.service.dispose();
    }
}

fn setup(tweak: impl FnOnce(&mut ServiceOptions)) -> TestEnv {
    let fake = FakeHerdr::new(FakeHerdrOptions::default());
    let store = memory_store();
    let acp = MockAcpState::default();
    let spawner = FakeSpawner::new(None);
    let mut options = ServiceOptions::new(
        "c1",
        fake.clone(),
        store.clone(),
        Drivers::new(vec![claude_driver(), agy_driver()]),
        Arc::new(TokioClock::starting_at(1_767_225_600_000)),
        Arc::new(|_, _| Box::pin(async { Ok(Some(json!("allow"))) })),
        Arc::new(
            |_| -> BoxFuture<'static, Result<ConversationImage, String>> {
                Box::pin(async {
                    Ok(ConversationImage {
                        media_type: "image/png".into(),
                        data: String::new(),
                    })
                })
            },
        ),
        Arc::new(|_, _| {}),
        Arc::new(|id: &str| format!("hold {id}\r")),
    );
    options.spawn = Some(spawner);
    options.agy_subagent_spawner = Some(Arc::new(MockAcpSpawner { state: acp.clone() }));
    tweak(&mut options);
    let service = ConversationService::new(options);
    TestEnv {
        service,
        fake,
        store,
        acp,
    }
}

#[test]
fn new_task_methods_are_registered_in_agent_chat_methods() {
    assert!(is_agent_chat_method("agent_chat.task.send"));
    assert!(is_agent_chat_method("agent_chat.task.state"));
    assert!(is_agent_chat_method("agent_chat.task.stop"));
}

#[tokio::test(start_paused = true)]
async fn rpc_validates_pane_id_agent_id_and_text() {
    let env = setup(|_| {});

    // Missing / invalid agent_id
    let err = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "text": "hi"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "agent_id is required");

    for bad_id in ["", "../escape", "bad id", "a/b", &"x".repeat(101)] {
        let err = handle_agent_chat_rpc(
            &env.service,
            1,
            "agent_chat.task.send",
            &json!({"pane_id": PANE, "agent_id": bad_id, "text": "hi"}),
        )
        .await
        .unwrap_err();
        assert_eq!(err, "invalid agent_id", "bad_id={bad_id}");

        let err = handle_agent_chat_rpc(
            &env.service,
            1,
            "agent_chat.task.state",
            &json!({"pane_id": PANE, "agent_id": bad_id}),
        )
        .await
        .unwrap_err();
        assert_eq!(err, "invalid agent_id", "bad_id={bad_id}");
    }

    // Missing / blank / oversized text
    let err = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-1"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "text is required");

    let err = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-1", "text": "   \n\t "}),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "text is required");

    let err = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-1", "text": "a".repeat(200_001)}),
    )
    .await
    .unwrap_err();
    assert_eq!(err, "invalid text");
}

#[tokio::test(start_paused = true)]
async fn rejects_non_agy_panes_for_both_lease_and_herdr_fallback() {
    let env = setup(|_| {});

    // 1. Default FakeHerdr has a Claude terminal agent (no lease).
    let res = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-1", "text": "hello"}),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        json!({
            "ok": false,
            "error": "Direct subagent messaging is only supported for AGY sessions and Maki conversations",
        })
    );

    // 2. Active Claude conversation lease.
    env.store.set(claude_lease(PANE, "s-claude", "/work/repo"));
    let res = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-1", "text": "hello"}),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        json!({
            "ok": false,
            "error": "Direct subagent messaging is only supported for AGY sessions and Maki conversations",
        })
    );

    // 3. Codex / Pi in Herdr (no lease).
    env.store.delete(PANE);
    for other in ["codex", "pi"] {
        env.fake.with(|st| {
            st.pane.agent = Some(obj(json!({
                "agent": other,
                "agent_status": "idle",
                "foreground_cwd": "/work/repo",
            })));
        });
        let res = handle_agent_chat_rpc(
            &env.service,
            1,
            "agent_chat.task.send",
            &json!({"pane_id": PANE, "agent_id": "sub-1", "text": "hello"}),
        )
        .await
        .unwrap();
        assert_eq!(
            res,
            json!({
                "ok": false,
                "error": "Direct subagent messaging is only supported for AGY sessions and Maki conversations",
            }),
            "agent={other}"
        );
    }
    assert!(env.acp.launches.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn agy_pane_send_queue_state_and_stop_via_rpc() {
    let env = setup(|opts| {
        opts.read_home_file = Some(Arc::new(|path, _home| {
            Box::pin(async move {
                (path == ".gemini/antigravity-cli/settings.json")
                    .then(|| r#"{"mode":"auto"}"#.to_owned())
            })
        }));
        opts.command_for_agent = Some(Arc::new(|_session, agent| {
            assert_eq!(agent, "agy");
            Ok(AgentCommand {
                profile: "work-agy".into(),
                agent: "agy".into(),
                program: "/opt/bin/agy".into(),
                env: vec![("AGY_PROFILE".into(), "work".into())],
                unset: vec!["OLD_VAR".into()],
                plain: false,
                model: None,
                warning: None,
            })
        }));
    });
    env.store.set(agy_lease(PANE, "parent-conv", "/work/repo"));
    env.acp.hold_prompts.store(true, Ordering::SeqCst);

    // Initially inactive.
    let initial = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.state",
        &json!({"pane_id": PANE, "agent_id": "sub_conv-1"}),
    )
    .await
    .unwrap();
    assert_eq!(
        initial,
        json!({"ok": true, "active": false, "running": false, "queued": 0, "error": null})
    );

    // First send starts runner with resolved profile, cwd, and mode.
    let first = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub_conv-1", "text": "  Check status  "}),
    )
    .await
    .unwrap();
    assert_eq!(
        first,
        json!({"ok": true, "queued": false, "running": true, "queued_count": 0})
    );

    // Verify resolved AGY binary, env, unset, cwd, and settings mode.
    {
        let launches = env.acp.launches.lock().unwrap();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "/opt/bin/agy");
        assert_eq!(launches[0].cwd, "/work/repo");
        assert_eq!(launches[0].mode.as_deref(), Some("auto"));
        assert!(
            launches[0]
                .env
                .iter()
                .any(|(k, v)| k == "AGY_PROFILE" && v == "work")
        );
        assert_eq!(launches[0].unset, vec!["OLD_VAR"]);
    }

    // Second send queues while first is running.
    let second = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub_conv-1", "text": "Follow up"}),
    )
    .await
    .unwrap();
    assert_eq!(
        second,
        json!({"ok": true, "queued": true, "running": true, "queued_count": 1})
    );

    let mid = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.state",
        &json!({"pane_id": PANE, "agent_id": "sub_conv-1"}),
    )
    .await
    .unwrap();
    assert_eq!(
        mid,
        json!({"ok": true, "active": true, "running": true, "queued": 1, "error": null})
    );

    // agent_chat.task.stop routes to AGY subagent runner: cancels & clears queue.
    let stopped = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.stop",
        &json!({"pane_id": PANE, "task_id": "sub_conv-1"}),
    )
    .await
    .unwrap();
    assert_eq!(stopped, json!({"ok": true}));
    settle().await;

    let after = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.state",
        &json!({"pane_id": PANE, "agent_id": "sub_conv-1"}),
    )
    .await
    .unwrap();
    assert_eq!(
        after,
        json!({"ok": true, "active": true, "running": false, "queued": 0, "error": null})
    );
    assert!(env.acp.received.lock().unwrap().iter().any(|m| {
        m.get("method").and_then(Value::as_str) == Some("session/cancel")
            && m["params"]["sessionId"] == "sub_conv-1"
    }));
}

#[tokio::test(start_paused = true)]
async fn falls_back_to_herdr_agent_get_when_parent_conversation_is_stopped() {
    let env = setup(|_| {});
    // No conversation lease in store; Herdr reports an AGY agent in the pane.
    env.fake.with(|st| {
        st.pane.agent = Some(obj(json!({
            "agent": "agy",
            "agent_status": "idle",
            "agent_session": {"kind": "id", "value": "parent-agy-9", "source": "herdr:agy"},
            "foreground_cwd": "/work/agy-project",
        })));
    });

    let res = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-fallback", "text": "Ping"}),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        json!({"ok": true, "queued": false, "running": true, "queued_count": 0})
    );
    let launches = env.acp.launches.lock().unwrap();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].cwd, "/work/agy-project");
}

#[tokio::test(start_paused = true)]
async fn task_stop_preserves_existing_claude_behavior_when_no_agy_runner() {
    let env = setup(|_| {});
    // No active AGY runner and no running conversation session -> existing error.
    let res = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.stop",
        &json!({"pane_id": PANE, "task_id": "claude-task-1"}),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        json!({
            "ok": false,
            "reason": "Only a running conversation can stop its tasks",
        })
    );
}

#[tokio::test(start_paused = true)]
async fn service_dispose_shuts_down_active_subagent_runners() {
    let env = setup(|opts| {
        opts.agy_subagent_idle_timeout = Some(Duration::from_secs(300));
    });
    env.store.set(agy_lease(PANE, "parent-conv", "/work/repo"));
    env.acp.hold_prompts.store(true, Ordering::SeqCst);

    let res = handle_agent_chat_rpc(
        &env.service,
        1,
        "agent_chat.task.send",
        &json!({"pane_id": PANE, "agent_id": "sub-dispose", "text": "Work"}),
    )
    .await
    .unwrap();
    assert_eq!(res["ok"], json!(true));
    assert!(env.service.task_state(PANE, "sub-dispose").await["active"] == json!(true));

    env.service.dispose();
    settle().await;
    assert_eq!(
        env.service.task_state(PANE, "sub-dispose").await,
        json!({"ok": true, "active": false, "running": false, "queued": 0, "error": null})
    );
    assert!(env.acp.killed.load(Ordering::SeqCst) >= 1);
}
