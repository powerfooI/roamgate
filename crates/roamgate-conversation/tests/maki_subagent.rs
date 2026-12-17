//! Direct messages to a maki subagent (`agent_chat.task.send`,
//! `agent_chat.task.state`, `agent_chat.task.stop`): routed to the pane's
//! running `maki acp` as its `_maki/task/*` extension requests when its
//! `initialize` offers `agentCapabilities._meta.maki.taskControl`, refused
//! with an update hint when it does not, and AGY's subagents untouched.
//! And a maki turn its provider failed (`session/prompt`'s error with
//! `data.maki`) or that ended without a word: said in the chat, a usage
//! limit kept on the lease for the usage limit resumer.

use std::sync::{Arc, Mutex};

use roamgate_agy::agy_driver;
use roamgate_base::clock::TokioClock;
use roamgate_claude::conversation::claude_driver;
use roamgate_conversation::driver::{BoxFuture, Drivers};
use roamgate_conversation::images::ConversationImage;
use roamgate_conversation::lease::{LeaseOptions, LeaseStore};
use roamgate_conversation::rpc::handle_agent_chat_rpc;
use roamgate_conversation::service::{ConversationService, HolderSideInput, ServiceOptions};
use roamgate_conversation::shared::{Lease, Obj};
use roamgate_conversation::testing::{
    FakeClaude, FakeHerdr, FakeHerdrOptions, FakeSpawner, settle,
};
use roamgate_maki::maki_driver;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const PANE: &str = "w1:p1";
const SESSION: &str = "maki-parent-1";

fn obj(value: Value) -> Obj {
    value.as_object().cloned().unwrap_or_default()
}

fn maki_lease() -> Lease {
    obj(json!({
        "pane_id": PANE,
        "session_id": SESSION,
        "cwd": "/work/repo",
        "phase": "conversation",
        "owner": "conversation",
        "agent": "maki",
    }))
}

/// What the fake `maki acp` was asked of its subagents, and whether it
/// offers task control.
#[derive(Default)]
struct Peer {
    task_control: bool,
    requests: Mutex<Vec<Value>>,
    /// What the next prompts are answered: an error, or a reply first.
    prompt_error: Mutex<Option<Value>>,
    prompt_reply: Mutex<Option<String>>,
    /// Task requests maki refuses first with -32002, as it does before
    /// it heard from a subagent that just started.
    not_yet: Mutex<usize>,
}

/// A fake `maki acp`: it opens the session, answers prompts at once, and
/// takes its subagent `call_1`'s messages (one runs, the next queue).
fn respond(peer: Arc<Peer>) -> impl Fn(&Obj, &FakeClaude) + Send + Sync {
    move |msg: &Obj, fake: &FakeClaude| {
        if !msg.contains_key("jsonrpc") {
            // Claude, after a switch.
            return claude_answers(msg, fake);
        }
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let Some(id) = msg.get("id").cloned() else {
            return;
        };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply =
            |result: Value| fake.push(json!({"jsonrpc": "2.0", "id": id, "result": result}));
        match method {
            "initialize" => {
                let mut caps = json!({"loadSession": true});
                if peer.task_control {
                    caps["_meta"] = json!({"maki": {"taskControl": true}});
                }
                reply(json!({"protocolVersion": 1, "agentCapabilities": caps}));
            }
            "session/load" | "session/resume" | "session/new" => {
                reply(json!({"sessionId": SESSION}));
            }
            "session/prompt" => {
                if let Some(error) = peer.prompt_error.lock().unwrap().clone() {
                    fake.push(json!({"jsonrpc": "2.0", "id": id, "error": error}));
                    return;
                }
                if let Some(text) = peer.prompt_reply.lock().unwrap().clone() {
                    fake.push(json!({
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {"sessionId": SESSION, "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": text},
                        }},
                    }));
                }
                reply(json!({"stopReason": "end_turn"}));
            }
            "session/set_mode" => reply(json!({})),
            _ if method.starts_with("_maki/task/") => {
                let mut requests = peer.requests.lock().unwrap();
                requests.push(json!({"method": method, "params": params}));
                let mut not_yet = peer.not_yet.lock().unwrap();
                if *not_yet > 0 && method != "_maki/task/state" {
                    *not_yet -= 1;
                    fake.push(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32002, "message": "no subagent with task id call_1"},
                    }));
                    return;
                }
                drop(not_yet);
                if params["taskId"] != "call_1" || params["sessionId"] != SESSION {
                    fake.push(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32602, "message": "Unknown subagent"},
                    }));
                    return;
                }
                let sent = requests
                    .iter()
                    .filter(|r| r["method"] == "_maki/task/send")
                    .count();
                let stopped = requests.iter().any(|r| r["method"] == "_maki/task/stop");
                match method {
                    "_maki/task/send" => reply(json!({
                        "queued": sent > 1,
                        "running": true,
                        "queuedCount": sent - 1,
                    })),
                    "_maki/task/state" => reply(json!({
                        "active": true,
                        "running": !stopped,
                        "queued": if stopped { 0 } else { sent.saturating_sub(1) },
                        "error": null,
                    })),
                    "_maki/task/stop" => reply(json!({})),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Claude, faked: each prompt answered "Claude ack: <first line>".
fn claude_answers(msg: &Obj, fake: &FakeClaude) {
    match msg.get("type").and_then(Value::as_str) {
        Some("user") => {
            let text = match &msg["message"]["content"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            fake.push(json!({"type": "user", "isReplay": true, "uuid": msg.get("uuid"),
                "message": msg["message"]}));
            let reply = format!("Claude ack: {}", text.lines().next().unwrap_or("ok"));
            fake.push(json!({"type": "assistant", "message": {"id": "c-msg-1",
                "model": "claude-opus", "content": [{"type": "text", "text": reply}]}}));
            fake.push(json!({"type": "result", "subtype": "success", "is_error": false,
                "result": reply}));
        }
        Some("control_request") => fake.push(json!({"type": "control_response",
            "response": {"subtype": "success", "request_id": msg.get("request_id"), "response": {}}})),
        _ => {}
    }
}

struct Env {
    service: ConversationService,
    /// What the subscribed browser (socket 1) was sent.
    sent: Arc<Mutex<Vec<Obj>>>,
    store: LeaseStore,
    spawner: Arc<FakeSpawner>,
    holder: CancellationToken,
}

impl Drop for Env {
    fn drop(&mut self) {
        self.holder.cancel();
        self.service.dispose();
    }
}

fn setup(peer: Arc<Peer>) -> Env {
    setup_with(peer, |_| {})
}

fn setup_with(peer: Arc<Peer>, tweak: impl FnOnce(&mut ServiceOptions)) -> Env {
    let fake = FakeHerdr::new(FakeHerdrOptions::default());
    // No agent runs in the pane's terminal (Claude may start after a
    // switch).
    fake.state
        .lock()
        .unwrap()
        .pane
        .process
        .foreground_processes
        .clear();
    let store = LeaseStore::new(LeaseOptions {
        connection_id: "c1".into(),
        file: None,
        clock: Arc::new(TokioClock::starting_at(1_767_225_600_000)),
        data: None,
    });
    let sent = Arc::new(Mutex::new(Vec::new()));
    let spawner = FakeSpawner::new(Some(Box::new(move || {
        FakeClaude::new(None, true, Some(Box::new(respond(peer.clone()))))
    })));
    let mut options = ServiceOptions::new(
        "c1",
        fake,
        store.clone(),
        Drivers::new(vec![claude_driver(), agy_driver(), maki_driver()]),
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
        {
            let sent = sent.clone();
            Arc::new(move |_, envelope: Obj| sent.lock().unwrap().push(envelope))
        },
        Arc::new(|id: &str| format!("hold {id}\r")),
    );
    options.spawn = Some(spawner.clone());
    tweak(&mut options);
    let service = ConversationService::new(options);
    // The pane's holder, polling as it does, under the session it was
    // last told to hold.
    let holder = CancellationToken::new();
    let (hold_service, hold_stop) = (service.clone(), holder.clone());
    tokio::spawn(async move {
        let mut held = SESSION.to_owned();
        while !hold_stop.is_cancelled() {
            let reply = hold_service
                .holder_hold(HolderSideInput {
                    pane_id: PANE.into(),
                    session_id: held.clone(),
                    status: None,
                    shell: None,
                    signal: Some(hold_stop.clone()),
                })
                .await;
            if let Some(next) = reply.get("session_id").and_then(Value::as_str)
                && !next.is_empty()
            {
                held = next.to_owned();
            }
            tokio::task::yield_now().await;
        }
    });
    Env {
        service,
        sent,
        store,
        spawner,
        holder,
    }
}

async fn call(env: &Env, method: &str, params: Value) -> Value {
    handle_agent_chat_rpc(&env.service, 1, method, &params)
        .await
        .unwrap()
}

/// A Maki conversation on the pane, its process started by a first turn.
async fn running_maki(env: &Env) {
    env.store.set(maki_lease());
    call(
        env,
        "agent_chat.send",
        json!({"pane_id": PANE, "text": "Start a subagent"}),
    )
    .await;
    settle().await;
    assert_eq!(env.spawner.alive().len(), 1, "maki acp runs");
}

#[tokio::test(start_paused = true)]
async fn a_maki_subagent_takes_messages_its_state_and_a_stop_through_maki_acp() {
    let peer = Arc::new(Peer {
        task_control: true,
        ..Peer::default()
    });
    let env = setup(peer.clone());
    running_maki(&env).await;

    let first = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "  Check status  "}),
    )
    .await;
    assert_eq!(
        first,
        json!({"ok": true, "queued": false, "running": true, "queued_count": 0})
    );
    let second = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "Follow up"}),
    )
    .await;
    assert_eq!(
        second,
        json!({"ok": true, "queued": true, "running": true, "queued_count": 1})
    );
    let state = call(
        &env,
        "agent_chat.task.state",
        json!({"pane_id": PANE, "agent_id": "call_1"}),
    )
    .await;
    assert_eq!(
        state,
        json!({"ok": true, "active": true, "running": true, "queued": 1, "error": null})
    );
    let stopped = call(
        &env,
        "agent_chat.task.stop",
        json!({"pane_id": PANE, "task_id": "call_1"}),
    )
    .await;
    assert_eq!(stopped, json!({"ok": true}));
    let after = call(
        &env,
        "agent_chat.task.state",
        json!({"pane_id": PANE, "agent_id": "call_1"}),
    )
    .await;
    assert_eq!(
        after,
        json!({"ok": true, "active": true, "running": false, "queued": 0, "error": null})
    );

    // Maki's own refusal comes back as the reply's error.
    let unknown = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_9", "text": "Hello"}),
    )
    .await;
    assert_eq!(unknown, json!({"ok": false, "error": "Unknown subagent"}));
    let unknown_stop = call(
        &env,
        "agent_chat.task.stop",
        json!({"pane_id": PANE, "task_id": "call_9"}),
    )
    .await;
    assert_eq!(
        unknown_stop,
        json!({"ok": false, "reason": "Unknown subagent"})
    );

    let requests = peer.requests.lock().unwrap().clone();
    assert_eq!(
        requests[..5],
        [
            json!({"method": "_maki/task/send", "params": {"sessionId": SESSION, "taskId": "call_1", "text": "Check status"}}),
            json!({"method": "_maki/task/send", "params": {"sessionId": SESSION, "taskId": "call_1", "text": "Follow up"}}),
            json!({"method": "_maki/task/state", "params": {"sessionId": SESSION, "taskId": "call_1"}}),
            json!({"method": "_maki/task/stop", "params": {"sessionId": SESSION, "taskId": "call_1"}}),
            json!({"method": "_maki/task/state", "params": {"sessionId": SESSION, "taskId": "call_1"}}),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_maki_without_task_control_is_asked_to_update() {
    let peer = Arc::new(Peer::default());
    let env = setup(peer.clone());
    running_maki(&env).await;

    let refused = "This Maki version cannot take messages for its subagents; update Maki";
    let sent = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "Hello"}),
    )
    .await;
    assert_eq!(sent, json!({"ok": false, "error": refused}));
    let state = call(
        &env,
        "agent_chat.task.state",
        json!({"pane_id": PANE, "agent_id": "call_1"}),
    )
    .await;
    assert_eq!(state, json!({"ok": false, "error": refused}));
    let stopped = call(
        &env,
        "agent_chat.task.stop",
        json!({"pane_id": PANE, "task_id": "call_1"}),
    )
    .await;
    assert_eq!(stopped, json!({"ok": false, "reason": refused}));
    assert!(peer.requests.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_maki_conversation_that_does_not_run_says_so() {
    let peer = Arc::new(Peer {
        task_control: true,
        ..Peer::default()
    });
    let env = setup(peer.clone());
    env.store.set(maki_lease());
    // No session yet: nothing on the pane takes subagent messages.
    let sent = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "Hello"}),
    )
    .await;
    assert_eq!(
        sent,
        json!({
            "ok": false,
            "error": "Direct subagent messaging is only supported for AGY sessions and Maki conversations",
        })
    );
    assert!(peer.requests.lock().unwrap().is_empty());
}

impl Env {
    /// The chat's notices the browser was sent: (kind, text).
    fn notices(&self) -> Vec<(String, String)> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter_map(|envelope| {
                let data = envelope.get("data")?;
                (data["type"] == "notice").then(|| {
                    (
                        data["kind"].as_str().unwrap_or("").to_owned(),
                        data["text"].as_str().unwrap_or("").to_owned(),
                    )
                })
            })
            .collect()
    }

    fn limit_stop(&self) -> Value {
        self.service
            .owned_panes()
            .into_iter()
            .find(|pane| pane["pane_id"] == PANE)
            .map_or(Value::Null, |pane| pane["limit_stop"].clone())
    }

    async fn turn(&self, text: &str) {
        call(
            self,
            "agent_chat.send",
            json!({"pane_id": PANE, "text": text}),
        )
        .await;
        settle().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_maki_turn_its_provider_stopped_at_the_usage_limit_is_said_and_kept_for_the_resumer() {
    let peer = Arc::new(Peer {
        prompt_reply: Mutex::new(Some("Hello".into())),
        ..Peer::default()
    });
    let env = setup(peer.clone());
    running_maki(&env).await;
    env.service.subscribe(1, PANE);
    assert_eq!(env.limit_stop(), Value::Null);

    *peer.prompt_error.lock().unwrap() = Some(json!({
        "code": -32603,
        "message": "The usage limit has been reached",
        "data": {"maki": {
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": "Codex", "message": "The usage limit has been reached",
            "retryAfter": 2520, "resetsAt": null,
        }},
    }));
    env.turn("Go on").await;
    let text = "Codex usage limit reached (via proxy) with gpt-6.1-sol; it resets in 42 min: The usage limit has been reached";
    assert_eq!(env.notices(), [("usage_limit".to_owned(), text.to_owned())]);
    let stop = env.limit_stop();
    assert_eq!(stop["kind"], "usage");
    assert_eq!(stop["message"], text);
    assert_eq!(
        stop["resets_at"].as_i64().unwrap() - stop["stopped_at"].as_i64().unwrap(),
        2_520_000
    );

    // Another provider failure: said, and no limit.
    *peer.prompt_error.lock().unwrap() = Some(json!({
        "code": -32603,
        "message": "upstream failed",
        "data": {"maki": {"kind": "provider_error", "provider": "proxy", "model": "gpt-6.1-sol", "message": "HTTP 502"}},
    }));
    env.turn("Again").await;
    assert_eq!(
        env.notices()[1],
        (
            "turn_failed".to_owned(),
            "The proxy provider failed with gpt-6.1-sol: HTTP 502".to_owned()
        )
    );
    assert_eq!(env.limit_stop(), Value::Null);

    // A turn that answers: nothing more said.
    *peer.prompt_error.lock().unwrap() = None;
    env.turn("And now?").await;
    assert_eq!(env.notices().len(), 2);
    assert_eq!(env.limit_stop(), Value::Null);
}

#[tokio::test(start_paused = true)]
async fn a_maki_turn_that_ends_without_a_word_is_said() {
    let peer = Arc::new(Peer::default());
    let env = setup(peer.clone());
    running_maki(&env).await;
    env.service.subscribe(1, PANE);
    env.turn("Anything?").await;
    assert_eq!(
        env.notices(),
        [(
            "turn_failed".to_owned(),
            "Maki ended the turn without answering".to_owned()
        )]
    );
    // An error the agent does not explain (today's maki at a 429): said
    // in its words, no limit.
    *peer.prompt_error.lock().unwrap() = Some(json!({
        "code": -32603,
        "message": "rate limited, try again in a moment",
        "data": "rate limited, try again in a moment",
    }));
    env.turn("Again").await;
    assert_eq!(
        env.notices()[1],
        (
            "turn_failed".to_owned(),
            "Maki could not finish the turn: rate limited, try again in a moment".to_owned()
        )
    );
    assert_eq!(env.limit_stop(), Value::Null);
    *peer.prompt_error.lock().unwrap() = Some(json!({"code": -32603, "message": "boom"}));
    env.turn("Once more").await;
    assert_eq!(env.notices()[2].1, "Maki could not finish the turn: boom");
}

#[tokio::test(start_paused = true)]
async fn maki_s_usage_limit_as_it_says_it_with_nothing_known() {
    let peer = Arc::new(Peer::default());
    let env = setup(peer.clone());
    running_maki(&env).await;
    env.service.subscribe(1, PANE);
    // From a live run: every field there, null when unknown.
    *peer.prompt_error.lock().unwrap() = Some(json!({
        "code": -32603,
        "message": "usage limit reached (proxy/gpt-6.1-sol): The usage limit has been reached",
        "data": {"maki": {
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": null, "message": "The usage limit has been reached",
            "retryAfter": null, "resetsAt": null,
        }},
    }));
    env.turn("Go on").await;
    assert_eq!(
        env.notices(),
        [(
            "usage_limit".to_owned(),
            "Usage limit of the proxy provider reached with gpt-6.1-sol: The usage limit has been reached".to_owned()
        )]
    );
    // No reset known: nothing the resumer could schedule.
    assert_eq!(env.limit_stop(), Value::Null);
    // A reset said as a date.
    *peer.prompt_error.lock().unwrap() = Some(json!({
        "code": -32603,
        "message": "usage limit reached",
        "data": {"maki": {
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": "Codex", "message": "The usage limit has been reached",
            "retryAfter": null, "resetsAt": "2027-01-01T00:00:00Z", "window": "five_hour",
        }},
    }));
    env.turn("Again").await;
    assert_eq!(env.limit_stop()["resets_at"], json!(1_798_761_600_000i64));
    assert_eq!(env.limit_stop()["kind"], "five_hour");
    assert!(env.notices()[1].1.starts_with(
        "Codex 5-hour usage limit reached (via proxy) with gpt-6.1-sol; it resets in "
    ));
}

#[tokio::test(start_paused = true)]
async fn a_maki_subagent_s_relayed_updates_are_its_own_never_the_turn_s() {
    let peer = Arc::new(Peer {
        task_control: true,
        ..Peer::default()
    });
    let env = setup(peer.clone());
    running_maki(&env).await;
    env.service.subscribe(1, PANE);
    let maki = env.spawner.alive()[0].clone();
    // Roamgate asked for its subagents' updates.
    let init = maki
        .written()
        .into_iter()
        .find(|line| line.get("method") == Some(&json!("initialize")))
        .unwrap();
    assert_eq!(
        init["params"]["clientCapabilities"],
        json!({"_meta": {"maki": {"subagentUpdates": true}}})
    );
    let sub = |update: Value| {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": SESSION, "update": update,
            "_meta": {"maki": {"taskId": "session-Abc"}},
        }})
    };
    env.sent.lock().unwrap().clear();
    maki.push(sub(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Listing files"}})));
    maki.push(sub(json!({"sessionUpdate": "tool_call", "toolCallId": "s-t1", "title": "bash", "rawInput": {"cmd": "ls"}})));
    maki.push(
        json!({"jsonrpc": "2.0", "method": "_maki/task/state", "params": {
            "sessionId": SESSION, "taskId": "session-Abc",
            "active": true, "running": true, "queued": 2, "error": null,
        }}),
    );
    settle().await;
    // Nothing of it reached the parent's chat.
    let parent: Vec<Value> = env
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter_map(|envelope| envelope.get("data").cloned())
        .filter(|data| data["type"] != "status")
        .collect();
    assert_eq!(parent, Vec::<Value>::new());
    let state = call(
        &env,
        "agent_chat.task.state",
        json!({"pane_id": PANE, "agent_id": "session-Abc"}),
    )
    .await;
    assert_eq!(state["running"], true);
    assert_eq!(state["queued"], 2);
    let entries = state["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["text"], "Listing files");
    assert_eq!(entries[1]["kind"], "tool_call");
    // Maki was asked first; it could not answer (this fake knows only
    // `call_1`), so what it relayed stood in.
    let requests = peer.requests.lock().unwrap().clone();
    assert_eq!(
        requests,
        [
            json!({"method": "_maki/task/state", "params": {"sessionId": SESSION, "taskId": "session-Abc"}})
        ]
    );
}

/// A subagent maki relays as running but has not stored yet (maki writes
/// a subagent with the turn that ran it): a switch hands it over from what
/// maki relayed, and the incoming agent relaunches it.
#[tokio::test(start_paused = true)]
async fn a_switch_hands_over_a_running_subagent_maki_only_relayed() {
    let peer = Arc::new(Peer {
        task_control: true,
        ..Peer::default()
    });
    let written: Arc<Mutex<Vec<(String, String, String)>>> = Arc::default();
    let env = setup_with(peer, {
        let written = written.clone();
        move |options| {
            // Maki's session file has no subagent.
            options.read_subagents = Some(Arc::new(|_| Box::pin(async { Ok(Vec::new()) })));
            options.write_session = Some(Arc::new(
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
    });
    running_maki(&env).await;
    let maki = env.spawner.alive()[0].clone();
    let sub = |update: Value| {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": SESSION, "update": update,
            "_meta": {"maki": {"taskId": "call_7"}},
        }})
    };
    maki.push(sub(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "Port the lexer"}})));
    maki.push(sub(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Reading lexer.rs"}})));
    maki.push(
        json!({"jsonrpc": "2.0", "method": "_maki/task/state", "params": {
            "sessionId": SESSION, "taskId": "call_7",
            "active": true, "running": true, "queued": 0, "error": null,
        }}),
    );
    // One that ended is maki's to store, not handed over from the relay.
    maki.push(json!({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": SESSION,
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done"}},
        "_meta": {"maki": {"taskId": "call_8"}},
    }}));
    maki.push(
        json!({"jsonrpc": "2.0", "method": "_maki/task/state", "params": {
            "sessionId": SESSION, "taskId": "call_8",
            "active": false, "running": false, "queued": 0, "error": null,
        }}),
    );
    settle().await;

    let switched = env
        .service
        .switch_agent(PANE, "claude", "manual", false)
        .await;
    settle().await;
    assert_eq!(switched["ok"], true, "{switched}");
    let files = written.lock().unwrap().clone();
    let names: Vec<&str> = files.iter().map(|(_, path, _)| path.as_str()).collect();
    assert_eq!(files.len(), 2, "{names:?}");
    let transcript = files
        .iter()
        .find(|(_, path, _)| path.ends_with("01-subagent-call_7.md"))
        .unwrap_or_else(|| panic!("{names:?}"));
    assert!(transcript.2.contains("Port the lexer"), "{}", transcript.2);
    assert!(
        transcript.2.contains("Reading lexer.rs"),
        "{}",
        transcript.2
    );

    let claude = env.spawner.alive().pop().unwrap();
    let prompts: Vec<String> = claude
        .written()
        .iter()
        .filter(|msg| msg.get("type").and_then(Value::as_str) == Some("user"))
        .map(|msg| msg["message"]["content"].to_string())
        .collect();
    assert_eq!(prompts.len(), 2, "{prompts:#?}");
    assert!(
        prompts[0].contains("id call_7: was still running"),
        "{}",
        prompts[0]
    );
    assert!(!prompts[0].contains("call_8"), "{}", prompts[0]);
    assert!(prompts[1].contains("Port the lexer"), "{}", prompts[1]);
}

/// Right after its `task` call says it started, maki may not have heard
/// from the subagent yet (-32002): a message and a stop are asked again
/// for a moment, and a subagent it never hears of is refused in the end.
#[tokio::test(start_paused = true)]
async fn a_maki_subagent_just_started_is_asked_again_for_a_moment() {
    let peer = Arc::new(Peer {
        task_control: true,
        not_yet: Mutex::new(2),
        ..Peer::default()
    });
    let env = setup(peer.clone());
    running_maki(&env).await;
    let sent = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "Hello"}),
    )
    .await;
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(peer.requests.lock().unwrap().len(), 3);

    *peer.not_yet.lock().unwrap() = 1;
    let stopped = call(
        &env,
        "agent_chat.task.stop",
        json!({"pane_id": PANE, "task_id": "call_1"}),
    )
    .await;
    assert_eq!(stopped, json!({"ok": true}));
    assert_eq!(peer.requests.lock().unwrap().len(), 5);

    // Never heard of: refused after a bounded wait.
    peer.requests.lock().unwrap().clear();
    *peer.not_yet.lock().unwrap() = 100;
    let started = tokio::time::Instant::now();
    let refused = call(
        &env,
        "agent_chat.task.send",
        json!({"pane_id": PANE, "agent_id": "call_1", "text": "Hello"}),
    )
    .await;
    assert_eq!(
        refused,
        json!({"ok": false, "error": "no subagent with task id call_1"})
    );
    assert_eq!(peer.requests.lock().unwrap().len(), 8);
    assert!(started.elapsed() <= std::time::Duration::from_secs(2));
}
