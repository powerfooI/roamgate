//! Conversation mode with two agents behind the service: AGY over ACP
//! (handshake, streaming, tool calls, permission prompts), and a
//! conversation moved between Claude and AGY (`agent_chat.switch_agent`):
//! each agent gets exactly the events it missed, a restart mid-switch
//! leaves one writer, and `AGY -> Claude -> AGY -> Claude` keeps one work
//! session.

use std::sync::{Arc, Mutex};

use roamgate_agents::obj;
use roamgate_agents::subagent_handover::SubagentSnapshot;
use roamgate_agy::agy_driver;
use roamgate_base::paths::DataContext;
use roamgate_claude::conversation::claude_driver;
use roamgate_conversation::continuity::{
    CanonicalEventKind, QueuedHandoffMessage, default_continuity_dir,
};
use roamgate_conversation::driver::{BoxFuture, Drivers, HeadlessProcess};
use roamgate_conversation::headless::{HeadlessSpawnOptions, SpawnHeadless};
use roamgate_conversation::images::ConversationImage;
use roamgate_conversation::lease::{LeaseOptions, LeaseStore, flush_lease_files};
use roamgate_conversation::rpc::handle_agent_chat_rpc;
use roamgate_conversation::service::{ConversationService, HolderSideInput, ServiceOptions};
use roamgate_conversation::shared::Obj;
use roamgate_conversation::testing::{FakeClaude, FakeHerdr, FakeHerdrOptions, Respond, settle};
use roamgate_conversation::time::VirtualClock;
use roamgate_maki::maki_driver;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

type ResponderFn = Arc<dyn Fn(usize, &str, &FakeClaude) + Send + Sync>;

/// A fake headless process supporting both Claude stream-json and AGY ACP JSON-RPC.
struct MultiBackendSpawner {
    spawned: Mutex<Vec<(String, String, Arc<FakeClaude>)>>,
    claude_responder: ResponderFn,
    agy_responder: ResponderFn,
}

impl MultiBackendSpawner {
    fn new(
        claude_responder: impl Fn(usize, &str, &FakeClaude) + Send + Sync + 'static,
        agy_responder: impl Fn(usize, &str, &FakeClaude) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            spawned: Mutex::new(Vec::new()),
            claude_responder: Arc::new(claude_responder),
            agy_responder: Arc::new(agy_responder),
        })
    }

    fn count(&self) -> usize {
        self.spawned.lock().unwrap().len()
    }

    fn written_of(&self, index: usize) -> Vec<String> {
        self.spawned.lock().unwrap()[index]
            .2
            .written()
            .into_iter()
            .map(|m| Value::Object(m).to_string())
            .collect()
    }
}

impl SpawnHeadless for MultiBackendSpawner {
    fn spawn(
        &self,
        options: HeadlessSpawnOptions,
    ) -> BoxFuture<'_, Result<Option<Arc<dyn HeadlessProcess>>, String>> {
        Box::pin(async move {
            if options.attach_only {
                return Ok(None);
            }
            let idx = self.spawned.lock().unwrap().len();
            let claude_fn = self.claude_responder.clone();
            let agy_fn = self.agy_responder.clone();
            let responder: Respond = Box::new(move |msg: &Obj, fake: &FakeClaude| {
                let line = Value::Object(msg.clone()).to_string();
                if msg.contains_key("jsonrpc") {
                    agy_fn(idx, &line, fake);
                } else {
                    claude_fn(idx, &line, fake);
                }
            });
            let fake = FakeClaude::new(None, true, Some(responder));
            self.spawned
                .lock()
                .unwrap()
                .push((options.pane_id, options.session_id, fake.clone()));
            Ok(Some(fake as Arc<dyn HeadlessProcess>))
        })
    }
}

fn default_claude_responder(_idx: usize, line: &str, fake: &FakeClaude) {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return;
    };
    if val["type"] == "user" {
        let content = &val["message"]["content"];
        let text = match content {
            Value::String(s) => s.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        // As --replay-user-messages does.
        fake.push(json!({
            "type": "user",
            "isReplay": true,
            "uuid": val["uuid"],
            "message": val["message"],
        }));
        let reply = format!("Claude ack: {}", text.lines().next().unwrap_or("ok"));
        fake.push(json!({
            "type": "assistant",
            "message": {
                "id": "c-msg-1",
                "model": "claude-opus",
                "content": [{"type": "text", "text": reply}],
            }
        }));
        fake.push(json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "result": reply,
        }));
    } else if val["type"] == "control_request" {
        let req_id = val["request_id"].as_str().unwrap_or("");
        fake.push(json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": req_id, "response": {}},
        }));
    }
}

fn default_agy_responder(_idx: usize, line: &str, fake: &FakeClaude) {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let method = val["method"].as_str().unwrap_or("");
    let id = val.get("id").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => {
            fake.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}
            }));
        }
        // agy 1.5 can load, and Roamgate loads: both open the session.
        "session/resume" | "session/load" => {
            let sid = val["params"]["sessionId"].as_str().unwrap_or("agy-resumed");
            fake.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "sessionId": sid,
                    "models": {"currentModelId": "gemini-3-pro"}
                }
            }));
        }
        "session/new" => {
            fake.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "sessionId": "agy-fresh-1",
                    "models": {"currentModelId": "gemini-3-pro"}
                }
            }));
        }
        "session/prompt" => {
            let sid = val["params"]["sessionId"].as_str().unwrap_or("agy-1");
            let text = val["params"]["prompt"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|b| b.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let reply = format!("AGY ack: {}", text.lines().next().unwrap_or("ok"));
            fake.push(json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": sid,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": reply}
                    }
                }
            }));
            fake.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"stopReason": "end_turn"}
            }));
        }
        _ => {}
    }
}

/// The service, keeping its leases and work sessions under `root` (else
/// in memory).
fn make_service(
    clock: &VirtualClock,
    spawner: Arc<dyn SpawnHeadless>,
    root: Option<&std::path::Path>,
    events: Arc<Mutex<Vec<Obj>>>,
    permission_answer: Option<Value>,
    initial_session_id: &str,
) -> (ConversationService, LeaseStore, CancellationToken) {
    make_service_with(
        clock,
        spawner,
        root,
        events,
        permission_answer,
        initial_session_id,
        |_| {},
    )
}

/// [`make_service`], its options changed by `tweak` first.
fn make_service_with(
    clock: &VirtualClock,
    spawner: Arc<dyn SpawnHeadless>,
    root: Option<&std::path::Path>,
    events: Arc<Mutex<Vec<Obj>>>,
    permission_answer: Option<Value>,
    initial_session_id: &str,
    tweak: impl FnOnce(&mut ServiceOptions),
) -> (ConversationService, LeaseStore, CancellationToken) {
    let data =
        root.map(|root| DataContext::new(root, roamgate_base::paths::Platform::current(), None));
    let continuity_dir = data.as_ref().map(default_continuity_dir);
    let lease_file = root.map(|root| root.join("leases.json"));
    let drivers = Drivers::new(vec![claude_driver(), agy_driver(), maki_driver()]);
    let herdr = FakeHerdr::new(FakeHerdrOptions::default());
    herdr
        .state
        .lock()
        .unwrap()
        .pane
        .process
        .foreground_processes
        .clear();
    let leases = LeaseStore::new(LeaseOptions {
        connection_id: "local".into(),
        file: lease_file,
        clock: clock.shared(),
        data: data.clone(),
    });
    let ask_answer = permission_answer;
    let mut opts = ServiceOptions::new(
        "local",
        herdr,
        leases.clone(),
        drivers,
        clock.shared(),
        Arc::new(move |_pane, _prompt| {
            let answer = ask_answer.clone();
            Box::pin(async move { Ok(answer) })
        }),
        Arc::new(|path| {
            Box::pin(async move {
                Ok(ConversationImage {
                    media_type: "image/png".into(),
                    data: format!("base64-for-{path}"),
                })
            })
        }),
        Arc::new(move |_socket, envelope| {
            events.lock().unwrap().push(envelope);
        }),
        Arc::new(|sid| format!("roamgate-hold {sid}\r")),
    );
    opts.spawn = Some(spawner);
    opts.continuity_dir = continuity_dir;
    opts.data = data;
    opts.stuck_check_ms = 0;
    opts.holder_watch_ms = 0;
    opts.suspended_watch_ms = 0;
    tweak(&mut opts);
    let service = ConversationService::new(opts);
    let stop_holder = CancellationToken::new();
    let hold_service = service.clone();
    let hold_stop = stop_holder.clone();
    let mut held_sid = initial_session_id.to_owned();
    tokio::spawn(async move {
        while !hold_stop.is_cancelled() {
            let reply = hold_service
                .holder_hold(HolderSideInput {
                    pane_id: "w1:p1".into(),
                    session_id: held_sid.clone(),
                    status: None,
                    shell: None,
                    signal: Some(hold_stop.clone()),
                })
                .await;
            if let Some(next) = reply.get("session_id").and_then(Value::as_str)
                && !next.is_empty()
            {
                held_sid = next.to_owned();
            }
            tokio::task::yield_now().await;
        }
    });
    (service, leases, stop_holder)
}

#[tokio::test]
async fn agy_conversation_mode_handles_streaming_tools_and_permissions() {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, |_idx, line, fake| {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let method = val["method"].as_str().unwrap_or("");
        let id = val.get("id").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => {
                fake.push(json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": 1}}))
            }
            "session/resume" => fake.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"sessionId": "agy-s1", "models": {"currentModelId": "gemini-3-pro"}}
            })),
            "session/prompt" => {
                fake.push(json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "agy-s1",
                        "update": {"sessionUpdate": "tool_call", "toolCallId": "tc-1", "title": "run_command", "rawInput": {"cmd": "cargo check"}}
                    }
                }));
                fake.push(json!({
                    "jsonrpc": "2.0",
                    "id": 99,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": "agy-s1",
                        "toolCall": {"toolCallId": "tc-1", "title": "run_command", "rawInput": {"cmd": "cargo check"}},
                        "options": [
                            {"optionId": "allow-1", "name": "Allow", "kind": "allow_once"},
                            {"optionId": "deny-1", "name": "Deny", "kind": "reject_once"}
                        ]
                    }
                }));
            }
            "" if val.get("id") == Some(&json!(99)) => {
                fake.push(json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "agy-s1",
                        "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc-1", "status": "completed", "rawOutput": "clean"}
                    }
                }));
                fake.push(json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "agy-s1",
                        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Build green."}}
                    }
                }));
                fake.push(json!({
                    "jsonrpc": "2.0",
                    "id": "roamgate-acp-prompt-1",
                    "result": {"stopReason": "end_turn"}
                }));
            }
            _ => {}
        }
    });

    let (service, leases, _holder) = make_service(
        &clock,
        spawner.clone(),
        None,
        events.clone(),
        Some(json!("allow")),
        "agy-s1",
    );
    leases.set(obj! {
        "pane_id" => "w1:p1",
        "session_id" => "agy-s1",
        "cwd" => "/repo",
        "phase" => "conversation",
        "agent" => "agy"
    });
    settle().await;
    service.subscribe(1, "w1:p1");

    let state = service.state("w1:p1");
    assert_eq!(state["agent"], "agy");
    assert_eq!(state["capabilities"]["rewind"], Value::Null);
    assert_eq!(state["capabilities"]["models"], true);

    service
        .send("w1:p1", "Run cargo check", vec![], Some("u1".into()))
        .await
        .unwrap();
    settle().await;

    let written = spawner.written_of(0);
    assert!(
        written
            .iter()
            .any(|l| l.contains("\"method\":\"initialize\""))
    );
    assert!(
        written
            .iter()
            .any(|l| l.contains("\"method\":\"session/resume\""))
    );
    assert!(
        written
            .iter()
            .any(|l| l.contains("\"method\":\"session/prompt\""))
    );
    assert!(
        written
            .iter()
            .any(|l| l.contains("\"optionId\":\"allow-1\""))
    );

    let evs = events.lock().unwrap();
    assert!(evs.iter().any(|e| e["event"] == "agent_chat.tool_use"));
    assert!(evs.iter().any(|e| e["event"] == "agent_chat.tool_result"));
    assert!(
        evs.iter()
            .any(|e| e["event"] == "agent_chat.result" && e["data"]["text"] == "Build green.")
    );
}

#[tokio::test]
async fn claude_to_agy_gives_the_history_once_and_a_restart_mid_switch_leaves_one_writer() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);

    let (service, leases, holder) = make_service(
        &clock,
        spawner.clone(),
        Some(tmp.path()),
        events.clone(),
        Some(json!("allow")),
        "claude-1",
    );
    leases.set(obj! {
        "pane_id" => "w1:p1",
        "session_id" => "claude-1",
        "cwd" => "/repo",
        "phase" => "conversation",
        "agent" => "claude",
        "terminal_args" => vec![Value::from("--permission-mode"), Value::from("plan")],
    });
    settle().await;
    service.subscribe(1, "w1:p1");
    service
        .send("w1:p1", "Fix the Windows test", vec![], Some("u1".into()))
        .await
        .unwrap();
    settle().await;

    let switched = handle_agent_chat_rpc(
        &service,
        1,
        "agent_chat.switch_agent",
        &json!({"pane_id": "w1:p1", "agent": "agy", "reason": "usage_limit"}),
    )
    .await
    .unwrap();
    settle().await;
    assert_eq!(switched["ok"], true);
    assert_eq!(switched["agent"], "agy");
    assert_eq!(switched["reused_session"], false);
    // The reply and `backend_switched` name the session the lease named
    // when the switch began: none, AGY names its own (the state says it
    // once it has).
    assert_eq!(switched["session_id"], Value::Null);
    let switched_event = events
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.get("data").and_then(|d| d.get("type")) == Some(&json!("backend_switched")))
        .cloned()
        .expect("backend_switched");
    assert_eq!(switched_event["data"]["session_id"], Value::Null);
    let work_session = switched["work_session_id"].as_str().unwrap().to_owned();
    assert_eq!(spawner.count(), 2);

    // AGY got the conversation in one continuation block, then nothing twice.
    let agy_written = spawner.written_of(1).join("\n");
    assert!(agy_written.contains("<roamgate-continuation from=\\\"claude\\\""));
    assert!(agy_written.contains("Fix the Windows test"));
    assert!(agy_written.contains("Claude ack: Fix the Windows test"));
    assert_eq!(
        agy_written
            .matches("[#1] User: Fix the Windows test")
            .count(),
        1
    );
    // The lease is AGY's, without Claude's terminal flags.
    let lease = leases.get("w1:p1").unwrap();
    assert_eq!(lease["agent"], "agy");
    assert_eq!(lease["session_id"], "agy-fresh-1");
    assert!(!lease.contains_key("terminal_args"));
    assert_eq!(
        lease["agent_terminal_args"],
        json!({"claude": ["--permission-mode", "plan"]})
    );
    assert!(!lease.contains_key("handoff_phase"));
    {
        let evs = events.lock().unwrap();
        assert!(evs.iter().any(|e| {
            e["event"] == "agent_chat.backend_switched"
                && e["data"]["from_agent"] == "claude"
                && e["data"]["to_agent"] == "agy"
                && e["data"]["reason"] == "usage_limit"
        }));
        // The continuation is not the user's message: the work session
        // has the user's one message, Claude's answer, the switch, AGY's.
    }
    let recorded = service.continuity().get(&work_session).unwrap();
    let users = recorded.events.iter().filter(|e| e.actor == "user").count();
    assert_eq!(users, 1);

    // A restart once the lease names Claude again, mid-switch: the switch
    // ends on Claude, which gets the history again, then the message sent
    // meanwhile.
    let store = service.continuity().clone();
    let generation = store
        .begin_quiescing(&work_session, "claude", "manual")
        .unwrap();
    store.queue_during_handoff(
        &work_session,
        QueuedHandoffMessage {
            id: "q-mid".into(),
            text: "Do not lose this message".into(),
            images: vec![],
            queued_at: "2026-11-26T12:00:00.000Z".into(),
        },
    );
    store
        .mark_checkpointed(&work_session, generation, true, vec![])
        .unwrap();
    store
        .begin_starting_replacement(&work_session, generation, "claude-2", None)
        .unwrap();
    let mut moved = leases.get("w1:p1").unwrap();
    moved.insert("agent".into(), json!("claude"));
    moved.insert("session_id".into(), json!("claude-2"));
    moved.insert("handoff_phase".into(), json!("starting_replacement"));
    leases.set(moved);
    holder.cancel();
    service.dispose();

    let (restarted, leases, _holder) = make_service(
        &clock,
        spawner.clone(),
        Some(tmp.path()),
        events.clone(),
        None,
        "claude-2",
    );
    settle().await;
    // The restart resumed Claude with the history, then the message.
    let lease = leases.get("w1:p1").unwrap();
    assert!(!lease.contains_key("handoff_phase"));
    assert_eq!(spawner.count(), 3);
    let claude_written = spawner.written_of(2).join("\n");
    let history = claude_written
        .find("<roamgate-continuation from=\\\"agy\\\"")
        .expect("the history");
    let message = claude_written
        .find("Do not lose this message")
        .expect("the message");
    assert!(history < message);
    let recovered = restarted.continuity().get(&work_session).unwrap();
    assert_eq!(recovered.active_agent, "claude");
    assert!(!recovered.handoff.phase.is_switching());
    // The leases written behind land before `tmp` goes: a write still
    // under way would make it again.
    flush_lease_files().await;
}

#[tokio::test]
async fn agy_claude_agy_claude_gives_each_agent_exactly_what_it_missed() {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let (service, leases, _holder) =
        make_service(&clock, spawner.clone(), None, events, None, "agy-orig");
    leases.set(obj! {
        "pane_id" => "w1:p1",
        "session_id" => "agy-orig",
        "cwd" => "/repo",
        "phase" => "conversation",
        "agent" => "agy"
    });
    settle().await;
    service.subscribe(1, "w1:p1");

    service
        .send(
            "w1:p1",
            "Keep one history across agents",
            vec!["/tmp/arch.png".into()],
            Some("u-agy-1".into()),
        )
        .await
        .unwrap();
    settle().await;

    // AGY -> Claude: a new Claude session gets everything, the image inline.
    let hop1 = service
        .switch_agent("w1:p1", "claude", "manual", false)
        .await;
    settle().await;
    assert_eq!(hop1["ok"], true);
    assert_eq!(hop1["reused_session"], false);
    let claude_1 = spawner.written_of(1).join("\n");
    assert!(claude_1.contains("Keep one history across agents"));
    assert!(claude_1.contains("AGY ack: Keep one history across agents"));
    assert!(claude_1.contains("base64-for-/tmp/arch.png"));

    service
        .send(
            "w1:p1",
            "Correction: one writer during a switch",
            vec![],
            Some("u-claude-2".into()),
        )
        .await
        .unwrap();
    settle().await;

    // Claude -> AGY: AGY's own session resumes, given only what it missed.
    let hop2 = service
        .switch_agent("w1:p1", "agy", "usage_limit", false)
        .await;
    settle().await;
    assert_eq!(hop2["ok"], true);
    assert_eq!(hop2["reused_session"], true);
    let agy_2 = spawner.written_of(2).join("\n");
    assert!(agy_2.contains("\"method\":\"session/load\""));
    assert!(agy_2.contains("\"sessionId\":\"agy-orig\""));
    assert!(agy_2.contains("Correction: one writer during a switch"));
    assert!(!agy_2.contains("[#1] User: Keep one history across agents"));

    service
        .send(
            "w1:p1",
            "Add the recovery test",
            vec![],
            Some("u-agy-3".into()),
        )
        .await
        .unwrap();
    settle().await;

    // AGY -> Claude: Claude's session resumes with AGY's turn, not again
    // the correction it had.
    let hop3 = service
        .switch_agent("w1:p1", "claude", "manual", false)
        .await;
    settle().await;
    assert_eq!(hop3["ok"], true);
    assert_eq!(hop3["reused_session"], true);
    let claude_2 = spawner.written_of(3).join("\n");
    assert!(claude_2.contains("Add the recovery test"));
    assert!(claude_2.contains("AGY ack: Add the recovery test"));
    assert!(!claude_2.contains("Correction: one writer during a switch"));

    let state = service.state("w1:p1");
    assert_eq!(state["work_session_id"], hop1["work_session_id"]);
    assert_eq!(state["work_session_id"], hop3["work_session_id"]);
    assert_eq!(state["agent"], "claude");
}

// ---- A switch hands the outgoing agent's subagents over ----

/// A subagent of the subagent view (`agent_tasks.get`'s task) with its
/// transcript: its prompt, then `steps` more of its work.
fn subagent(
    id: &str,
    title: &str,
    status: &str,
    steps: usize,
    report: Option<&str>,
) -> SubagentSnapshot {
    let mut trajectory =
        vec![json!({"source": "user", "message": format!("Prompt of {title}: port {id}")})];
    for n in 0..steps {
        trajectory.push(json!({
            "source": "agent",
            "message": format!("{title} step {n}"),
            "extra": {"model": "sub-model"},
            "tool_calls": [{"tool_call_id": format!("{id}-c{n}"), "function_name": "Edit",
                "arguments": {"file_path": format!("/repo/{id}.rs"), "old_string": "a", "new_string": "b"}}],
        }));
        trajectory.push(json!({"source": "system", "observation": {"results": [
            {"source_call_id": format!("{id}-c{n}"), "content": format!("edited {id} {n}")}
        ]}}));
    }
    if let Some(report) = report {
        trajectory.push(json!({"source": "agent", "message": report}));
    }
    let task = json!({"id": id, "kind": "agent", "title": title, "detail": "general-purpose",
        "agentId": format!("agent-{id}"), "status": status});
    SubagentSnapshot::from_task(
        task.as_object().unwrap(),
        Some(format!("/src/{id}.jsonl")),
        json!({"steps": trajectory}),
    )
    .unwrap()
}

/// What the switch wrote on the pane's host: (agent, path, text).
type Written = Arc<Mutex<Vec<(String, String, String)>>>;

/// Options that read `reads` (one list a read, the last again after) as
/// the agent's subagents, and keep what is written.
fn with_subagents(
    reads: Vec<Vec<SubagentSnapshot>>,
    written: Written,
) -> impl FnOnce(&mut ServiceOptions) {
    move |opts| {
        let reads = Arc::new(Mutex::new(reads));
        opts.read_subagents = Some(Arc::new(move |_pane: String| {
            let reads = reads.clone();
            Box::pin(async move {
                let mut reads = reads.lock().unwrap();
                Ok(if reads.len() > 1 {
                    reads.remove(0)
                } else {
                    reads.first().cloned().unwrap_or_default()
                })
            })
        }));
        opts.write_session = Some(Arc::new(
            move |agent: String, _env: Vec<(String, String)>, path: String, bytes: Vec<u8>| {
                let written = written.clone();
                Box::pin(async move {
                    let text = String::from_utf8(bytes).unwrap();
                    written
                        .lock()
                        .unwrap()
                        .push((agent.clone(), path.clone(), text));
                    Ok(format!("/home/u/.{agent}/{path}"))
                })
            },
        ));
    }
}

/// The texts a fake process was sent as prompts (Claude's user messages,
/// ACP's `session/prompt`), in order.
fn prompts_of(spawner: &MultiBackendSpawner, index: usize) -> Vec<String> {
    spawner
        .written_of(index)
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|msg| {
            if msg["method"] == "session/prompt" {
                return msg["params"]["prompt"][0]["text"]
                    .as_str()
                    .map(str::to_owned);
            }
            if msg["type"] == "user" {
                return match &msg["message"]["content"] {
                    Value::String(text) => Some(text.clone()),
                    Value::Array(parts) => Some(
                        parts
                            .iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    _ => None,
                };
            }
            None
        })
        .collect()
}

async fn start_on(leases: &LeaseStore, service: &ConversationService, agent: &str, session: &str) {
    leases.set(obj! {
        "pane_id" => "w1:p1",
        "session_id" => session,
        "cwd" => "/repo",
        "phase" => "conversation",
        "agent" => agent,
    });
    settle().await;
    service.subscribe(1, "w1:p1");
    service
        .send(
            "w1:p1",
            "Port the parser, split in two",
            vec![],
            Some("u1".into()),
        )
        .await
        .unwrap();
    settle().await;
}

#[tokio::test]
async fn maki_to_claude_hands_over_a_finished_and_a_running_subagent_and_relaunches_the_running_one()
 {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let written: Written = Arc::default();
    // Before the stop: one finished, one running; after it, the running
    // one went one step further and the stop killed it.
    let before = vec![
        subagent(
            "call_1",
            "Lexer",
            "completed",
            1,
            Some("Lexer ported; tests pass."),
        ),
        subagent("call_2", "Parser", "running", 1, None),
    ];
    let after = vec![
        before[0].clone(),
        subagent("call_2", "Parser", "killed", 2, None),
    ];
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        events.clone(),
        Some(json!("allow")),
        "maki-1",
        with_subagents(vec![before, after], written.clone()),
    );
    start_on(&leases, &service, "maki", "maki-1").await;

    let switched = service
        .switch_agent("w1:p1", "claude", "manual", false)
        .await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    let ws = switched["work_session_id"].as_str().unwrap().to_owned();

    // Each transcript whole, and the index, next to Claude's sessions.
    let files = written.lock().unwrap().clone();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(files.iter().all(|(agent, path, _)| agent == "claude"
        && path.starts_with(&format!("roamgate-handover/{ws}/"))));
    let parser = files
        .iter()
        .find(|(_, path, _)| path.ends_with("02-parser-agent-call_2.md"))
        .expect("the running subagent's transcript");
    assert!(parser.2.contains("Prompt of Parser: port call_2"));
    // The steps it took while the switch stopped it are in.
    assert!(parser.2.contains("Parser step 1"));
    assert!(parser.2.contains("edited call_2 1"));
    let index = files
        .iter()
        .find(|(_, path, _)| path.ends_with("/index.md"))
        .expect("the index");
    assert!(
        index
            .2
            .contains("# Subagents handed over from Maki to Claude")
    );
    assert!(index.2.contains(&format!("/home/u/.claude/{}", parser.1)));

    // Claude is told both, then asked to relaunch the running one.
    let prompts = prompts_of(&spawner, 1);
    assert!(prompts.len() >= 2, "{prompts:?}");
    let first = &prompts[0];
    assert!(first.contains("Subagents Maki had in this conversation (2)"));
    assert!(
        first.contains(
            "1. \"Lexer\" (agent, general-purpose, model sub-model), id call_1: finished"
        )
    );
    assert!(first.contains("   Final report: Lexer ported; tests pass.\n"));
    assert!(first.contains("2. \"Parser\" (agent, general-purpose, model sub-model), id call_2: was still running when the switch stopped it"));
    assert!(first.contains(&format!("   Transcript: /home/u/.claude/{}\n", parser.1)));
    let relaunch = &prompts[1];
    assert!(relaunch.contains("The switch from Maki stopped 1 subagent that was still running. Relaunch it now, before anything else, with your Agent tool"));
    assert!(relaunch.contains("Prompt of Parser: port call_2\n\nContinue from where you stopped"));
    assert!(relaunch.contains(&format!(
        "Your whole earlier transcript is at /home/u/.claude/{}",
        parser.1
    )));
    assert!(relaunch.contains(
        "Files you had touched (check their current state before editing): /repo/call_2.rs"
    ));
    assert!(!relaunch.contains("Prompt of Lexer"));

    // The record says it was relaunched, and nothing of it is uncertain.
    let recorded = service.continuity().get(&ws).unwrap();
    let relaunched: Vec<&str> = recorded
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            CanonicalEventKind::SubagentRelaunched {
                task_id, to_agent, ..
            } => {
                assert_eq!(to_agent, "claude");
                Some(task_id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(relaunched, vec!["call_2"]);
    assert_eq!(recorded.uncertain_actions().count(), 0);
    // The relaunch is not the user's message.
    assert_eq!(
        recorded.events.iter().filter(|e| e.actor == "user").count(),
        1
    );
}

#[tokio::test]
async fn claude_to_agy_relaunches_with_agy_s_own_subagents() {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let written: Written = Arc::default();
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        events.clone(),
        Some(json!("allow")),
        "claude-1",
        with_subagents(
            vec![vec![subagent("toolu_9", "Docs", "running", 3, None)]],
            written.clone(),
        ),
    );
    start_on(&leases, &service, "claude", "claude-1").await;
    let switched = service
        .switch_agent("w1:p1", "agy", "usage_limit", false)
        .await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    assert!(
        written
            .lock()
            .unwrap()
            .iter()
            .all(|(agent, _, _)| agent == "agy")
    );
    let prompts = prompts_of(&spawner, 1);
    assert!(prompts[0].contains("Subagents Claude had in this conversation (1)"));
    let relaunch = prompts
        .iter()
        .find(|p| p.contains("Relaunch it now"))
        .expect("the relaunch turn");
    assert!(relaunch.contains("with invoke_subagent"));
    assert!(relaunch.contains("Prompt of Docs: port toolu_9"));
    assert!(relaunch.contains("- Said: Docs step 2\n"));
}

#[tokio::test]
async fn a_switch_without_subagents_sends_no_extra_turn() {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let written: Written = Arc::default();
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        events.clone(),
        Some(json!("allow")),
        "claude-1",
        with_subagents(vec![Vec::new()], written.clone()),
    );
    start_on(&leases, &service, "claude", "claude-1").await;
    let switched = service.switch_agent("w1:p1", "agy", "manual", false).await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    assert!(written.lock().unwrap().is_empty());
    let prompts = prompts_of(&spawner, 1);
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(!prompts[0].contains("Subagents"));
    let recorded = service
        .continuity()
        .get(switched["work_session_id"].as_str().unwrap())
        .unwrap();
    assert!(
        !recorded
            .events
            .iter()
            .any(|e| matches!(e.kind, CanonicalEventKind::SubagentRelaunched { .. }))
    );
}

/// A Claude whose turn starts a foreground subagent (`toolu_9`) and a
/// Bash call, and ends only when interrupted.
fn claude_with_a_running_subagent(_idx: usize, line: &str, fake: &FakeClaude) {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return;
    };
    if val["type"] == "user" {
        fake.push(json!({"type": "user", "isReplay": true, "uuid": val["uuid"], "message": val["message"]}));
        fake.push(json!({
            "type": "assistant",
            "message": {"id": "c-msg-1", "model": "claude-opus", "content": [
                {"type": "tool_use", "id": "toolu_9", "name": "Agent", "input": {"description": "Docs", "prompt": "Prompt of Docs"}},
                {"type": "tool_use", "id": "toolu_bash", "name": "Bash", "input": {"command": "make"}},
            ]}
        }));
    } else if val["type"] == "control_request" {
        let req_id = val["request_id"].as_str().unwrap_or("");
        fake.push(json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": req_id, "response": {}},
        }));
        fake.push(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": ""}));
    }
}

#[tokio::test]
async fn a_running_subagent_s_call_is_relaunched_not_uncertain() {
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let events = Arc::new(Mutex::new(Vec::new()));
    let spawner = MultiBackendSpawner::new(claude_with_a_running_subagent, default_agy_responder);
    let written: Written = Arc::default();
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        events.clone(),
        Some(json!("allow")),
        "claude-1",
        with_subagents(
            vec![vec![subagent("toolu_9", "Docs", "running", 1, None)]],
            written.clone(),
        ),
    );
    start_on(&leases, &service, "claude", "claude-1").await;
    let switched = service.switch_agent("w1:p1", "agy", "manual", false).await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    let recorded = service
        .continuity()
        .get(switched["work_session_id"].as_str().unwrap())
        .unwrap();
    // The Bash call is uncertain; the subagent's call is relaunched.
    let uncertain: Vec<&str> = recorded.uncertain_actions().collect();
    assert_eq!(uncertain.len(), 1, "{uncertain:?}");
    assert!(uncertain[0].starts_with("Bash"));
    assert!(recorded.events.iter().any(|e| matches!(
        &e.kind,
        CanonicalEventKind::SubagentRelaunched { task_id, .. } if task_id == "toolu_9"
    )));
    let prompts = prompts_of(&spawner, 1);
    assert!(prompts[0].contains("Bash (")); // told as uncertain
    assert!(!prompts[0].contains("Agent ("));
    assert!(prompts.iter().any(|p| p.contains("Relaunch it now")));
}

#[cfg(unix)]
/// Starts the spawner's processes, but the `fail`-th start (0-based) fails
/// as the holder says a program it cannot find.
struct FailingStart {
    inner: Arc<MultiBackendSpawner>,
    starts: Mutex<usize>,
    fail: usize,
    error: String,
}

#[cfg(unix)]
impl SpawnHeadless for FailingStart {
    fn spawn(
        &self,
        options: HeadlessSpawnOptions,
    ) -> BoxFuture<'_, Result<Option<Arc<dyn HeadlessProcess>>, String>> {
        let failing = !options.attach_only && {
            let mut starts = self.starts.lock().unwrap();
            *starts += 1;
            *starts - 1 == self.fail
        };
        if failing {
            let error = self.error.clone();
            return Box::pin(async move { Err(error) });
        }
        self.inner.spawn(options)
    }
}

/// The pane's host as a login shell sees it: `home` its HOME and a PATH
/// without agy; `shell` the login shell's own program (`sh`, or `fish`).
#[cfg(unix)]
fn host_shell(dir: &std::path::Path, home: &std::path::Path, shell: &str) -> ServiceShell {
    use std::os::unix::fs::PermissionsExt;
    let login = dir.join("login");
    std::fs::write(
        &login,
        format!(
            "#!/bin/sh\nexport HOME='{}' PATH=/usr/bin:/bin\nexec {shell} \"$@\"\n",
            home.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&login, std::fs::Permissions::from_mode(0o755)).unwrap();
    let login = login.to_string_lossy().into_owned();
    Arc::new(roamgate_conversation::shell::ProcessShellRunner {
        argv: Arc::new(move |cwd: &str, command: &str| {
            roamgate_conversation::shell::local_shell_argv("/bin/sh", cwd, command, &login)
        }),
        hold: None,
    })
}

#[cfg(unix)]
type ServiceShell = Arc<dyn roamgate_conversation::shell::ShellRunner>;

/// As [`start_on`], the session in `cwd`.
#[cfg(unix)]
async fn start_in(leases: &LeaseStore, service: &ConversationService, cwd: &str) {
    leases.set(obj! {
        "pane_id" => "w1:p1",
        "session_id" => "claude-1",
        "cwd" => cwd,
        "phase" => "conversation",
        "agent" => "claude",
    });
    settle().await;
    service.subscribe(1, "w1:p1");
    service
        .send("w1:p1", "Port the parser", vec![], Some("u1".into()))
        .await
        .unwrap();
    settle().await;
}

/// 2026-12-16: maki was refused on the Mac, the user installed it, and the
/// next switch was refused again from the kept answer for five minutes.
#[cfg(unix)]
#[tokio::test]
async fn a_switch_asks_the_host_again_once_the_agent_is_installed() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let shell = host_shell(tmp.path(), &home, "/bin/sh");
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        Arc::default(),
        Some(json!("allow")),
        "claude-1",
        move |opts| {
            opts.run_shell = Some(shell);
            opts.host_label = Some("mac".into());
        },
    );
    start_in(&leases, &service, &work.to_string_lossy()).await;
    let agents = service.agents("w1:p1").await;
    assert_eq!(agents["agents"][1]["agent"], "agy");
    assert_eq!(agents["agents"][1]["installed"], false, "{agents}");

    let refused = service.switch_agent("w1:p1", "agy", "manual", false).await;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["not_installed"], true);
    assert_eq!(
        refused["reason"],
        format!(
            "AGY wasn't found on mac (looked for agy on PATH and {}/.local/bin/agy); staying on Claude",
            home.display()
        )
    );
    // Refused before Claude was stopped.
    assert_eq!(spawner.count(), 1);

    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("agy"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(bin.join("agy"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let switched = service.switch_agent("w1:p1", "agy", "manual", false).await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    assert_eq!(spawner.count(), 2);
}

/// A login shell that is not POSIX (the Mac's fish) runs the probe as
/// one `sh -c` line: it tells, and a switch to an agent the host does
/// not have is refused before the running one stops.
#[cfg(unix)]
#[tokio::test]
async fn a_fish_login_shell_tells_whether_the_agent_is_there() {
    let Some(fish) = [
        "/usr/bin/fish",
        "/usr/local/bin/fish",
        "/opt/homebrew/bin/fish",
    ]
    .into_iter()
    .find(|path| std::path::Path::new(path).exists()) else {
        eprintln!("no fish here: skipped");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let spawner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let shell = host_shell(tmp.path(), &home, fish);
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner.clone(),
        None,
        Arc::default(),
        Some(json!("allow")),
        "claude-1",
        move |opts| {
            opts.run_shell = Some(shell);
            opts.host_label = Some("mac".into());
        },
    );
    start_in(&leases, &service, &work.to_string_lossy()).await;
    let agents = service.agents("w1:p1").await;
    assert_eq!(agents["agents"][1]["installed"], false, "{agents}");
    let refused = service.switch_agent("w1:p1", "agy", "manual", false).await;
    assert_eq!(refused["not_installed"], true, "{refused}");
    assert_eq!(spawner.count(), 1);
}

/// A probe that cannot run where the session is (its folder gone) cannot
/// tell: the switch goes on. A start that then finds no program refuses
/// it, saying where it looked, and the next switch asks again instead of
/// taking that answer.
#[cfg(unix)]
#[tokio::test]
async fn a_probe_that_cannot_run_tells_nothing_and_a_failed_start_is_not_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let clock = VirtualClock::new();
    clock.set(1_700_000_000_000);
    let inner = MultiBackendSpawner::new(default_claude_responder, default_agy_responder);
    let spawner = Arc::new(FailingStart {
        inner: inner.clone(),
        starts: Mutex::new(0),
        fail: 1,
        error: "agy did not start: [Errno 2] No such file or directory: 'agy'".into(),
    });
    let shell = host_shell(tmp.path(), &home, "/bin/sh");
    let (service, leases, _holder) = make_service_with(
        &clock,
        spawner,
        None,
        Arc::default(),
        Some(json!("allow")),
        "claude-1",
        move |opts| {
            opts.run_shell = Some(shell);
            opts.host_label = Some("mac".into());
        },
    );
    let gone = tmp.path().join("gone");
    start_in(&leases, &service, &gone.to_string_lossy()).await;
    let agents = service.agents("w1:p1").await;
    assert_eq!(agents["agents"][1]["installed"], Value::Null, "{agents}");

    let refused = service.switch_agent("w1:p1", "agy", "manual", false).await;
    settle().await;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["not_installed"], true);
    assert_eq!(
        refused["reason"],
        "AGY wasn't found on mac (looked for agy on the pane's PATH); staying on Claude"
    );

    let switched = service.switch_agent("w1:p1", "agy", "manual", false).await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
}
