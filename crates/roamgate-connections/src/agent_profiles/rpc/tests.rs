//! server/src/profiles/rpc.test.ts.

use std::sync::Mutex;

use super::*;
use crate::agent_profiles::shared::normalize_profiles_settings;
use crate::agent_profiles::store::SessionProfilesOptions;
use roamgate_base::log::parse_iso_millis;
use roamgate_base::paths::DataContext;

fn settings(return_after_reset: bool) -> Value {
    json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [{
                "name": "Team GLM",
                "agent": "claude",
                "env": {"ANTHROPIC_BASE_URL": "https://gw.example", "ANTHROPIC_MODEL": "glm-5p3"},
            }],
            "default": "Claude",
            "return_after_reset": return_after_reset,
        }))),
    })
}

fn limit_tail() -> String {
    json!({
        "type": "assistant",
        "isApiErrorMessage": true,
        "error": "rate_limit",
        "message": {"content": [{"type": "text", "text": "You've hit your 5-hour limit \u{b7} resets 5:20pm (America/Sao_Paulo)"}]},
    })
    .to_string()
}

fn answer(model: &str) -> String {
    json!({"type": "assistant", "message": {"model": model, "content": [{"type": "text", "text": "ok"}]}})
        .to_string()
}

fn system_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn store_with(now: Option<NowMs>) -> Arc<SessionProfiles> {
    Arc::new(SessionProfiles::new(SessionProfilesOptions {
        file: None,
        data: DataContext::from_env(&roamgate_base::env::ProcessEnv),
        now,
        observer: None,
        can_write: None,
    }))
}

struct Host {
    agent: Mutex<Option<Value>>,
    owned: Mutex<Option<String>>,
    live: Mutex<Option<String>>,
    usage: Mutex<Option<Value>>,
    tail: Mutex<Option<String>>,
    terminal: Mutex<Restart>,
    /// What conversation mode's restart answers.
    process: Mutex<Restart>,
    calls: Mutex<Vec<String>>,
    launches: Mutex<Vec<(String, LaunchSpec)>>,
    settings: Mutex<Value>,
    /// Another machine's node: its reply to the account work.
    node: Mutex<Option<Value>>,
    synced: Mutex<Vec<Value>>,
}

impl Host {
    fn new() -> Self {
        Self {
            agent: Mutex::new(Some(json!({
                "agent": "claude",
                "agent_status": "idle",
                "agent_session": {"kind": "id", "value": "s-1"},
            }))),
            owned: Mutex::new(None),
            live: Mutex::new(None),
            usage: Mutex::new(None),
            tail: Mutex::new(Some(limit_tail())),
            terminal: Mutex::new(Restart::ok()),
            process: Mutex::new(Restart::ok()),
            calls: Mutex::default(),
            launches: Mutex::default(),
            settings: Mutex::new(settings(true)),
            node: Mutex::new(None),
            synced: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl ProfileRpcHost for Host {
    fn remote(&self) -> HostFuture<'_, bool> {
        Box::pin(async { self.node.lock().unwrap().is_some() })
    }
    fn connection(&self) -> Option<String> {
        self.node.lock().unwrap().is_some().then(|| "c1".to_owned())
    }
    /// The node takes every account given (its directory there) and
    /// answers the swaps asked with `node`'s.
    fn sync_accounts(&self, request: Value) -> HostFuture<'_, Result<Value, String>> {
        Box::pin(async move {
            self.synced.lock().unwrap().push(request.clone());
            let node = self.node.lock().unwrap().clone().ok_or("no node")?;
            let accounts: Vec<Value> = request["accounts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|account| {
                    json!({
                        "agent": account["agent"], "id": account["id"],
                        "dir": format!("/remote/{}", account["id"].as_str().unwrap_or("")),
                        "state": "written", "fingerprint": account["fingerprint"],
                    })
                })
                .collect();
            let swaps = if request.get("swaps").is_some() {
                node["swaps"].clone()
            } else {
                json!([])
            };
            Ok(
                json!({"platform": "macos", "keychain": true, "accounts": accounts,
                "own": [], "said": [], "swaps": if swaps.is_null() { json!([]) } else { swaps }}),
            )
        })
    }
    fn read_settings(&self) -> HostFuture<'_, Result<Value, String>> {
        Box::pin(async { Ok(self.settings.lock().unwrap().clone()) })
    }
    fn agent_get<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<Value>> {
        Box::pin(async { self.agent.lock().unwrap().clone() })
    }
    fn conversation_session<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async { self.owned.lock().unwrap().clone() })
    }
    fn conversation_model<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async { self.live.lock().unwrap().clone() })
    }
    fn restart_process<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            let result = self.process.lock().unwrap().clone();
            if result.ok {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("process {pane_id}"));
            }
            result
        })
    }
    fn restart_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        session_id: Option<&'a str>,
    ) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            let result = self.terminal.lock().unwrap().clone();
            if result.ok {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("terminal {pane_id} {}", session_id.unwrap_or("")));
            }
            result
        })
    }
    fn transcript_tail<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async { self.tail.lock().unwrap().clone() })
    }
    fn typed_launch<'a>(
        &'a self,
        pane_id: &'a str,
        spec: LaunchSpec,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            self.launches.lock().unwrap().push((pane_id.into(), spec));
            Ok(" launch TOKEN\r".into())
        })
    }
    fn send_conversation<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push(format!("send {pane_id} {text}"));
            Ok(())
        })
    }
    fn prompt_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push(format!("prompt {pane_id} {text}"));
            Ok(())
        })
    }
    fn mod_usage<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<Value>> {
        Box::pin(async { self.usage.lock().unwrap().clone() })
    }
}

fn context(store: Arc<SessionProfiles>) -> ProfileRpcContext {
    ProfileRpcContext {
        store,
        now: Arc::new(system_ms),
        home: PathBuf::from("/nonexistent-home"),
        logins: Arc::default(),
        usage: None,
        connection_id: None,
    }
}

async fn call(
    method: &str,
    params: Value,
    host: &Host,
    store: &Arc<SessionProfiles>,
) -> Result<Value, ProfileRpcError> {
    handle_profile_rpc(
        method,
        params.as_object().unwrap(),
        host,
        &context(store.clone()),
    )
    .await
}

#[tokio::test]
async fn get_the_sessions_profile_the_others_and_its_usage_limit() {
    let host = Host::new();
    let store = store_with(None);
    let result = call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(result["session_id"], json!("s-1"));
    assert_eq!(result["owner"], json!("terminal"));
    assert_eq!(result["profile"], json!("Claude"));
    assert_eq!(result["default"], json!("Claude"));
    assert_eq!(result["limit"]["kind"], json!("5-hour"));
    assert_eq!(
        result["profiles"],
        json!([
            {"name": "Claude", "agent": "claude", "label": "Claude", "default": true, "kind": "launch", "default_launch": true},
            {"name": "Team GLM", "agent": "claude", "label": "GLM 5p3", "default": false, "kind": "launch"},
        ])
    );
    // Its two choices: no account of its own, launched as installed.
    assert_eq!(result["account"], Value::Null);
    assert_eq!(result["launch"], json!("Claude"));
    assert_eq!(result["default_launch"], json!("Claude"));
}

#[tokio::test]
async fn switch_in_the_terminal_remembered_then_the_tui_restarts() {
    let host = Host::new();
    let store = store_with(None);
    let result = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM", "resets_at": system_ms() + 60_000}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(true));
    assert_eq!(result["label"], json!("GLM 5p3"));
    assert_eq!(host.calls(), vec!["terminal p s-1"]);
    // A launch profile: the session's launch choice, on no account.
    let choice = store.get(Some("s-1")).unwrap();
    assert_eq!(choice["profile"], Value::Null);
    assert_eq!(choice["launch"], json!("Team GLM"));
    assert_eq!(choice["return_to"], json!("Claude"));
    // Back to the default: the choice goes.
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Claude"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(store.get(Some("s-1")), None);
}

#[tokio::test]
async fn switch_in_conversation_mode_restarts_its_process() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    let store = store_with(None);
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(host.calls(), vec!["process p"]);
}

#[tokio::test]
async fn a_refused_switch_leaves_the_session_as_it_was() {
    let host = Host::new();
    *host.terminal.lock().unwrap() = Restart::refused("Claude is working");
    let store = store_with(None);
    store.set("s-1", Some("Claude-old"), None, None);
    let result = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    // Said of the agent: the session may run another profile's model.
    assert_eq!(
        result,
        json!({"ok": false, "reason": "The agent is working"})
    );
    assert_eq!(
        store.get(Some("s-1")).unwrap()["profile"],
        json!("Claude-old")
    );
}

/// Conversation mode refusing its restart only for background tasks.
fn waits_for_background() -> Restart {
    Restart {
        ok: false,
        reason: Some("The agent runs background tasks that a restart would stop; switch once they end, or stop them".into()),
        waits: Some("background".into()),
    }
}

#[tokio::test]
async fn a_switch_blocked_by_background_tasks_is_queued_then_cancelled() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    *host.process.lock().unwrap() = waits_for_background();
    let store = store_with(None);
    let result = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM", "pin": true}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(true));
    assert_eq!(result["queued"], json!(true));
    assert_eq!(result["waits"], json!("background"));
    assert!(host.calls().is_empty());
    // Kept with the switch's own parameters, the session unchanged.
    let queued = store.queued("s-9").unwrap();
    assert_eq!(queued["pane_id"], json!("p"));
    assert_eq!(queued["profile"], json!("Team GLM"));
    assert_eq!(
        queued["params"],
        json!({"profile": "Team GLM", "pin": true})
    );
    assert_eq!(store.get(Some("s-9")).unwrap()["profile"], Value::Null);
    // The pane says so.
    let got = call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(got["queued"]["profile"], json!("Team GLM"));
    assert_eq!(got["queued"]["waits"], json!("background"));
    // Cancel drops it.
    let cancelled = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "cancel": true}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(cancelled, json!({"ok": true, "cancelled": true}));
    assert_eq!(store.queued("s-9"), None);
    assert_eq!(store.get(Some("s-9")), None);
}

#[tokio::test]
async fn a_later_switch_replaces_the_queued_one_and_the_chain_never_queues() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    *host.process.lock().unwrap() = waits_for_background();
    let store = store_with(None);
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Claude"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(store.queued("s-9").unwrap()["profile"], json!("Claude"));
    // The chain's own move (queue: false) is refused as before, saying why.
    store.set_queued("s-9", None);
    let result = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM", "queue": false}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(false));
    assert_eq!(result["waits"], json!("background"));
    assert_eq!(store.queued("s-9"), None);
    // Once the tasks end, the same switch goes through and clears it.
    *host.process.lock().unwrap() = Restart::ok();
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM", "queue": false}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(host.calls(), vec!["process p"]);
    assert_eq!(store.queued("s-9"), None);
}

#[tokio::test]
async fn waiting_and_cancelling_keep_the_original_pin_and_model() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    *host.process.lock().unwrap() = waits_for_background();
    let store = store_with(None);
    store.set_pinned("s-9", "Claude", true);
    store.choose_model("s-9", Some("opus"), Some("claude-opus"));
    let before = store.get(Some("s-9"));
    let request = json!({"pane_id": "p", "profile": "Team GLM"});
    call("agent_profile.switch", request.clone(), &host, &store)
        .await
        .unwrap();
    assert!(store.pinned("s-9"));
    let pending = store.queued("s-9").unwrap();
    let mut retry = request;
    retry["queue"] = json!(false);
    call("agent_profile.switch", retry, &host, &store)
        .await
        .unwrap();
    assert_eq!(store.queued("s-9"), Some(pending));
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "cancel": true}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(store.get(Some("s-9")), before);
}

#[tokio::test]
async fn other_refusals_are_never_queued() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    *host.process.lock().unwrap() =
        Restart::refused("The agent is working; switch once its turn ends, or stop it first");
    let store = store_with(None);
    let result = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(false));
    assert_eq!(result.get("queued"), None);
    assert_eq!(store.queued("s-9"), None);
}

#[test]
fn refusals_name_the_agent_not_its_program_commands_stay() {
    assert_eq!(
        agent_neutral(
            "Claude is working (a turn or a background task); it can switch once it is idle"
        ),
        "The agent is working (a turn or a background task); it can switch once it is idle"
    );
    assert_eq!(
        agent_neutral("Something is typed in Claude's prompt box; send or clear it first"),
        "Something is typed in the agent's prompt box; send or clear it first"
    );
    assert_eq!(
        agent_neutral("Claude exited but did not start again: gone; run claude --resume s-1 there"),
        "The agent exited but did not start again: gone; run claude --resume s-1 there"
    );
    assert_eq!(
        agent_neutral("Claude Code did not answer"),
        "Claude Code did not answer"
    );
}

#[tokio::test]
async fn switch_checks_the_pane_still_runs_the_session_it_was_asked_for() {
    let host = Host::new();
    let store = store_with(None);
    let error = call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM", "session_id": "other"}),
        &host,
        &store,
    )
    .await
    .unwrap_err();
    assert!(error.0.contains("another session"));
}

#[tokio::test]
async fn launch_plain_claude_types_as_before_a_profile_a_token() {
    let host = Host::new();
    let store = store_with(None);
    assert_eq!(
        call(
            "agent_profile.launch",
            json!({"pane_id": "p"}),
            &host,
            &store
        )
        .await
        .unwrap(),
        json!({"text": null, "profile": "Claude"})
    );
    assert_eq!(
        call(
            "agent_profile.launch",
            json!({"pane_id": "p", "profile": "Team GLM"}),
            &host,
            &store
        )
        .await
        .unwrap(),
        json!({"text": "launch TOKEN", "profile": "Team GLM"})
    );
    let launches = host.launches.lock().unwrap();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].0, "p");
    assert_eq!(launches[0].1.argv, vec!["claude"]);
    assert!(!launches[0].1.terminal);
    assert_eq!(launches[0].1.env["ANTHROPIC_MODEL"], "glm-5p3");
}

#[tokio::test]
async fn the_terminals_idle_claude_is_told_to_continue() {
    let host = Host::new();
    let store = store_with(None);
    let result = call(
        "agent_profile.retry",
        json!({"pane_id": "p"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(true));
    assert_eq!(host.calls(), vec!["prompt p continue"]);
}

#[tokio::test]
async fn conversation_mode_gets_it_as_a_message() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-9".into());
    let store = store_with(None);
    call(
        "agent_profile.retry",
        json!({"pane_id": "p"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(host.calls(), vec!["send p continue"]);
}

#[tokio::test]
async fn a_busy_terminal_is_left_alone() {
    let host = Host::new();
    *host.agent.lock().unwrap() = Some(json!({
        "agent": "claude",
        "agent_status": "working",
        "agent_session": {"kind": "id", "value": "s-1"},
    }));
    let store = store_with(None);
    let result = call(
        "agent_profile.retry",
        json!({"pane_id": "p"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], json!(false));
    assert!(host.calls().is_empty());
}

struct Connection {
    panes: Vec<(String, String)>,
    switched: Mutex<Vec<String>>,
}

impl ResetConnection for Connection {
    fn panes(&self) -> HostFuture<'_, Vec<(String, String)>> {
        Box::pin(async { self.panes.clone() })
    }
    fn switch_pane<'a>(&'a self, pane_id: &'a str, profile: &'a str) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            self.switched
                .lock()
                .unwrap()
                .push(format!("{pane_id} {profile}"));
            Restart::ok()
        })
    }
}

#[tokio::test]
async fn a_running_session_is_switched_one_gone_just_forgets() {
    let now = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let read = now.clone();
    let store = store_with(Some(Arc::new(move || {
        read.load(std::sync::atomic::Ordering::SeqCst)
    })));
    store.set("s-1", Some("Team GLM"), Some((10, "Claude")), None);
    store.set("s-2", Some("Team GLM"), Some((10, "Claude")), None);
    now.store(20, std::sync::atomic::Ordering::SeqCst);
    let connection = Arc::new(Connection {
        panes: vec![("p1".into(), "s-1".into())],
        switched: Mutex::default(),
    });
    let connections: Vec<Arc<dyn ResetConnection>> = vec![connection.clone()];
    return_after_reset(&settings(true), &store, &connections, &|_, _| {}).await;
    assert_eq!(*connection.switched.lock().unwrap(), vec!["p1 Claude"]);
    assert_eq!(store.get(Some("s-2")), None);
}

#[tokio::test]
async fn nothing_happens_with_the_setting_off() {
    let store = store_with(Some(Arc::new(|| 20)));
    store.set("s-1", Some("Team GLM"), Some((10, "Claude")), None);
    return_after_reset(&settings(false), &store, &[], &|_, _| {}).await;
    assert_eq!(
        store.get(Some("s-1")).unwrap()["profile"],
        json!("Team GLM")
    );
}

#[tokio::test]
async fn back_on_claude_after_kimi_started_on_its_claude_model_until_it_answered() {
    let host = Host::new();
    *host.tail.lock().unwrap() =
        Some([answer("claude-opus-5-5"), answer("kimi-k3p1-pro")].join("\n"));
    let store = store_with(None);
    store.set("s-1", Some("Team GLM"), None, None);
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Claude"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(host.calls(), vec!["terminal p s-1"]);
    let choice = store.get(Some("s-1")).unwrap();
    assert_eq!(choice["profile"], Value::Null);
    assert_eq!(choice["model"], json!("claude-opus-5-5"));
    // Not answered yet: kept.
    call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(
        store.get(Some("s-1")).unwrap()["model"],
        json!("claude-opus-5-5")
    );
    // Answered on Claude: its own model choice holds from now on.
    let tail = host.tail.lock().unwrap().clone().unwrap();
    *host.tail.lock().unwrap() = Some(format!("{tail}\n{}", answer("claude-opus-5-5")));
    call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(store.get(Some("s-1")), None);
}

#[tokio::test]
async fn model_is_kept_until_the_session_answered_with_it_not_settled_by_an_older_answer() {
    let stamped = |model: &str, timestamp: &str| {
        json!({"type": "assistant", "timestamp": timestamp, "message": {"model": model, "content": [{"type": "text", "text": "ok"}]}})
            .to_string()
    };
    let host = Host::new();
    *host.tail.lock().unwrap() = Some(stamped("claude-opus-5-5", "2026-11-06T09:00:00.000Z"));
    let at = parse_iso_millis("2026-11-06T10:00:00.000Z").unwrap();
    let store = store_with(Some(Arc::new(move || at)));
    store.choose_model("s-1", Some("haiku"), Some("claude-haiku-5-5"));
    // The chip asks every minute: an answer from before is not the choice.
    call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(store.get(Some("s-1")).unwrap()["model"], json!("haiku"));
    let tail = host.tail.lock().unwrap().clone().unwrap();
    *host.tail.lock().unwrap() = Some(format!(
        "{tail}\n{}",
        stamped("claude-haiku-5-5", "2026-11-06T10:05:00.000Z")
    ));
    call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(store.get(Some("s-1")), None);
}

#[tokio::test]
async fn get_says_the_model_the_session_runs_the_surest_first() {
    let host = Host::new();
    *host.tail.lock().unwrap() = Some(answer("claude-opus-5-5"));
    let at = parse_iso_millis("2026-11-06T10:00:00.000Z").unwrap();
    let store = store_with(Some(Arc::new(move || at)));
    async fn model(host: &Host, store: &Arc<SessionProfiles>) -> Value {
        call("agent_profile.get", json!({"pane_id": "p"}), host, store)
            .await
            .unwrap()
            .get("model")
            .cloned()
            .unwrap_or(Value::Null)
    }
    // What it last answered with.
    assert_eq!(model(&host, &store).await, json!("claude-opus-5-5"));
    // A /model not answered yet: the model it runs from its next turn.
    store.choose_model("s-1", Some("haiku"), Some("claude-haiku-5-5"));
    assert_eq!(model(&host, &store).await, json!("claude-haiku-5-5"));
    // Conversation mode's running agent says best (a fallback too).
    *host.owned.lock().unwrap() = Some("s-1".into());
    *host.live.lock().unwrap() = Some("claude-sonnet-5-5".into());
    assert_eq!(model(&host, &store).await, json!("claude-sonnet-5-5"));
    // A terminal's Claude mod says what its status line shows.
    *host.owned.lock().unwrap() = None;
    *host.live.lock().unwrap() = None;
    *host.usage.lock().unwrap() =
        Some(json!({"at": "2026-11-06T10:00:00.000Z", "model": "claude-opus-5-5[1m]"}));
    assert_eq!(model(&host, &store).await, json!("claude-opus-5-5[1m]"));
    *host.usage.lock().unwrap() = None;
    // Nothing answered yet: the profile's own model.
    *host.tail.lock().unwrap() = Some(String::new());
    store.set("s-1", Some("Team GLM"), None, None);
    assert_eq!(model(&host, &store).await, json!("glm-5p3"));
}

#[tokio::test]
async fn get_says_another_agents_model_from_its_transcript() {
    let host = Host::new();
    *host.agent.lock().unwrap() = Some(json!({"agent": "pi", "agent_status": "idle"}));
    *host.tail.lock().unwrap() = Some(
        [
            json!({"type": "model_change", "modelId": "glm-5p3"}).to_string(),
            json!({"type": "message", "message": {"role": "assistant", "model": "deepseek-v4-flash"}})
                .to_string(),
        ]
        .join("\n"),
    );
    let store = store_with(None);
    let result = call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(result["session_id"], Value::Null);
    assert_eq!(result["model"], json!("deepseek-v4-flash"));
}

#[tokio::test]
async fn a_refused_switch_keeps_the_one_time_model_it_had() {
    let host = Host::new();
    *host.tail.lock().unwrap() = Some(answer("kimi-k3p1-pro"));
    *host.terminal.lock().unwrap() = Restart::refused("busy");
    let store = store_with(None);
    store.set("s-1", None, None, Some("claude-opus-5-5"));
    call(
        "agent_profile.switch",
        json!({"pane_id": "p", "profile": "Team GLM"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    let choice = store.get(Some("s-1")).unwrap();
    assert_eq!(choice["profile"], Value::Null);
    assert_eq!(choice["model"], json!("claude-opus-5-5"));
}

#[tokio::test]
async fn an_account_profile_signs_in_and_out() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let host = Host::new();
    *host.settings.lock().unwrap() = json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Agy", "agent": "agy", "account": {"id": "a"}},
                {"name": "Plain", "agent": "codex"},
            ],
        }))),
    });
    let temp = tempfile::tempdir().unwrap();
    let context = ProfileRpcContext {
        home: temp.path().to_path_buf(),
        ..context(store_with(None))
    };
    let call = |method: &'static str, params: Value| {
        let context = context.clone();
        let host = &host;
        async move { handle_profile_rpc(method, params.as_object().unwrap(), host, &context).await }
    };
    // Claude Code keeps a macOS sign-in in the Keychain: unknown there.
    let signed_out = if cfg!(target_os = "macos") {
        "unknown"
    } else {
        "signed_out"
    };
    let started = call(
        "agent_profile.account.login.start",
        json!({"profile": "work"}),
    )
    .await
    .unwrap();
    assert_eq!(started["kind"], "link");
    assert_eq!(started["paste"], "code");
    assert!(
        started["url"]
            .as_str()
            .unwrap()
            .contains("client_id=9d1c250a")
    );
    let dir = crate::agent_profiles::store::data_root_for(temp.path()).join("accounts/claude/work");
    assert!(dir.is_dir(), "prepared before it signs in");
    // A code of another sign-in is refused before anything is sent.
    let refused = call(
        "agent_profile.account.login.complete",
        json!({"profile": "Work", "login": started["login"], "code": "c#not-its-state"}),
    )
    .await
    .unwrap_err();
    assert!(refused.0.contains("another sign-in"), "{}", refused.0);
    assert_eq!(
        call("agent_profile.account.logout", json!({"profile": "Work"}))
            .await
            .unwrap(),
        json!({"profile": "Work", "auth": signed_out})
    );
    let agy = call(
        "agent_profile.account.login.start",
        json!({"profile": "Agy"}),
    )
    .await
    .unwrap();
    assert_eq!(agy["kind"], "terminal");
    assert!(
        call("agent_profile.account.logout", json!({"profile": "Agy"}))
            .await
            .is_err()
    );
    assert!(
        call(
            "agent_profile.account.login.start",
            json!({"profile": "Plain"})
        )
        .await
        .unwrap_err()
        .0
        .contains("not an account profile")
    );
    // The listing says each account's sign-in.
    let listed = call("agent_profile.get", json!({"pane_id": "p"}))
        .await
        .unwrap();
    assert_eq!(
        listed["profiles"][1]["account"],
        json!({"id": "work", "auth": signed_out})
    );
    assert_eq!(
        listed["profiles"][2]["account"],
        json!({"id": "a", "auth": "unknown"})
    );
    assert!(listed["profiles"][3].get("account").is_none());
    assert_eq!(
        call("agent_profile.account.usage", json!({}))
            .await
            .unwrap(),
        json!({"accounts": []})
    );
    // A session that runs on the account is listed as one that spent it.
    context.store.set("s-1", Some("Work"), None, None);
    call("agent_profile.get", json!({"pane_id": "p"}))
        .await
        .unwrap();
    let report = call("agent_profile.account.sessions", json!({"profile": "Work"}))
        .await
        .unwrap();
    assert_eq!(report["profile"], "Work");
    assert_eq!(report["sessions"][0]["session_id"], "s-1");
    assert_eq!(report["sessions"][0]["tokens"], Value::Null);
}

#[tokio::test]
async fn switches_and_usage_do_not_read_settings() {
    struct FailSettingsHost;
    impl ProfileRpcHost for FailSettingsHost {
        fn read_settings(&self) -> HostFuture<'_, Result<Value, String>> {
            Box::pin(async { Err("settings should not be read".into()) })
        }
        fn agent_get<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<Value>> {
            Box::pin(async { None })
        }
        fn conversation_session<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
            Box::pin(async { None })
        }
        fn conversation_model<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
            Box::pin(async { None })
        }
        fn restart_process<'a>(&'a self, _: &'a str) -> HostFuture<'a, Restart> {
            Box::pin(async { Restart::ok() })
        }
        fn restart_terminal<'a>(
            &'a self,
            _: &'a str,
            _: Option<&'a str>,
        ) -> HostFuture<'a, Restart> {
            Box::pin(async { Restart::ok() })
        }
        fn transcript_tail<'a>(&'a self, _: &'a str) -> HostFuture<'a, Option<String>> {
            Box::pin(async { None })
        }
        fn typed_launch<'a>(
            &'a self,
            _: &'a str,
            _: LaunchSpec,
        ) -> HostFuture<'a, Result<String, String>> {
            Box::pin(async { Ok(String::new()) })
        }
        fn send_conversation<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> HostFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn prompt_terminal<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> HostFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let context = ProfileRpcContext {
        store: store_with(None),
        now: Arc::new(system_ms),
        home: temp.path().to_path_buf(),
        logins: Arc::new(roamgate_accounts::Logins::new(
            roamgate_accounts::Endpoints::default(),
            "agy",
        )),
        usage: None,
        connection_id: None,
    };
    let host = FailSettingsHost;
    let empty = Map::new();
    let usage = handle_profile_rpc("agent_profile.account.usage", &empty, &host, &context)
        .await
        .unwrap();
    assert_eq!(usage, json!({"accounts": []}));
    let switches = handle_profile_rpc("agent_profile.account.switches", &empty, &host, &context)
        .await
        .unwrap();
    assert_eq!(switches, json!({"switches": []}));
}

#[tokio::test]
async fn a_maki_launch_profile_types_maki_on_its_model() {
    let host = Host::new();
    {
        let mut settings = host.settings.lock().unwrap();
        let list = settings["profiles"]["list"].as_array_mut().unwrap();
        list.push(json!({"name": "Kimi", "agent": "maki", "model": "team/kimi-k3"}));
    }
    let store = store_with(None);
    let reply = call(
        "agent_profile.launch",
        json!({"pane_id": "p", "profile": "Kimi"}),
        &host,
        &store,
    )
    .await
    .unwrap();
    assert_eq!(reply["profile"], "Kimi");
    let launches = host.launches.lock().unwrap();
    assert_eq!(launches[0].1.argv, vec!["maki", "--model", "team/kimi-k3"]);
    assert_eq!(launches[0].1.agent, "maki");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_running_claude_moves_to_another_account_in_place() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    use roamgate_accounts::session_dir;
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-1".into());
    *host.settings.lock().unwrap() = json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Glm", "agent": "claude", "env": {"ANTHROPIC_BASE_URL": "https://gw.example"}},
            ],
        }))),
    });
    let temp = tempfile::tempdir().unwrap();
    let accounts = crate::agent_profiles::store::data_root_for(temp.path()).join("accounts/claude");
    let far = system_ms() + 3_600_000;
    for id in ["perso", "work"] {
        let dir = accounts.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(".credentials.json"),
            json!({"claudeAiOauth": {
                "accessToken": id, "refreshToken": "r", "expiresAt": far,
                "scopes": ["user:inference"], "subscriptionType": "max",
            }})
            .to_string(),
        )
        .unwrap();
    }
    let context = ProfileRpcContext {
        home: temp.path().to_path_buf(),
        ..context(store_with(None))
    };
    let switch = |profile: &'static str| {
        let context = context.clone();
        let host = &host;
        async move {
            handle_profile_rpc(
                "agent_profile.switch",
                json!({"pane_id": "p", "profile": profile})
                    .as_object()
                    .unwrap(),
                host,
                &context,
            )
            .await
            .unwrap()
        }
    };
    // Not yet on a session directory: a restart.
    assert_eq!(switch("Perso").await["ok"], true);
    assert_eq!(host.calls(), vec!["process p"]);
    // The holder started it on its own directory; a process runs there.
    let perso = accounts.join("perso");
    let session = session_dir::session_dir_of(&perso, "s-1").unwrap();
    session_dir::prepare(&session, &perso, None).unwrap();
    session_dir::mark_claude_code(&session, session_dir::MIN_CLAUDE_CODE).unwrap();
    let mut running = std::process::Command::new("sleep")
        .arg("30")
        .env("CLAUDE_CONFIG_DIR", &session)
        .spawn()
        .unwrap();
    let moved = switch("Work").await;
    let glm = switch("Glm").await;
    running.kill().unwrap();
    running.wait().unwrap();
    assert_eq!(moved["ok"], true);
    assert_eq!(moved["profile"], "Work");
    assert_eq!(
        std::fs::read_link(session.join(".credentials.json")).unwrap(),
        accounts.join("work/.credentials.json"),
        "moved in place"
    );
    // Off the accounts (another endpoint): restarted.
    assert_eq!(glm["ok"], true);
    assert_eq!(host.calls(), vec!["process p", "process p"]);
}

#[tokio::test]
async fn on_another_machine_its_node_moves_the_running_claude_in_place() {
    let host = Host::new();
    *host.owned.lock().unwrap() = Some("s-1".into());
    *host.settings.lock().unwrap() = json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
            ],
        }))),
    });
    let temp = tempfile::tempdir().unwrap();
    let accounts = crate::agent_profiles::store::data_root_for(temp.path()).join("accounts/claude");
    for id in ["perso", "work"] {
        let dir = accounts.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(".credentials.json"),
            json!({"claudeAiOauth": {
                "accessToken": id, "refreshToken": format!("{id}-r"),
                "expiresAt": system_ms() + 3_600_000,
                "scopes": ["user:inference"], "subscriptionType": "max",
            }})
            .to_string(),
        )
        .unwrap();
    }
    let context = ProfileRpcContext {
        home: temp.path().to_path_buf(),
        ..context(store_with(None))
    };
    let switch = |profile: &'static str| {
        let context = context.clone();
        let host = &host;
        async move {
            handle_profile_rpc(
                "agent_profile.switch",
                json!({"pane_id": "p", "profile": profile})
                    .as_object()
                    .unwrap(),
                host,
                &context,
            )
            .await
            .unwrap()
        }
    };
    *host.node.lock().unwrap() = Some(json!({"swaps": [{"session": "s-1", "state": "swapped"}]}));
    assert_eq!(switch("Perso").await["ok"], true);
    // Nothing to leave yet (the session was on no account): restarted.
    assert_eq!(host.calls(), vec!["process p"]);
    assert_eq!(switch("Work").await["ok"], true);
    assert_eq!(host.calls(), vec!["process p"], "moved in place");
    let asked = host.synced.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        asked["swaps"],
        json!([{"session": "s-1", "from": "perso", "to": "work"}])
    );
    // A node that refuses, or one too old to know swaps: restarted.
    *host.node.lock().unwrap() =
        Some(json!({"swaps": [{"session": "s-1", "state": "refused", "error": "no"}]}));
    assert_eq!(switch("Perso").await["ok"], true);
    *host.node.lock().unwrap() = Some(json!({"accounts": []}));
    assert_eq!(switch("Work").await["ok"], true);
    assert_eq!(host.calls(), vec!["process p", "process p", "process p"]);
}

/// A conversation moved to AGY keeps its old Claude session id. Its
/// profile, usage and model must come from the running agent.
#[tokio::test]
async fn a_conversation_moved_to_agy_says_agy_not_the_claude_launch_profile() {
    let host = Host::new();
    *host.settings.lock().unwrap() = json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Custom", "agent": "claude", "env": {"ANTHROPIC_MODEL": "claude-sonnet"}},
                {"name": "Agy", "agent": "agy"},
            ],
            "default": "Claude",
            "launch": "Custom",
        }))),
    });
    *host.owned.lock().unwrap() = Some("s-1".to_owned());
    *host.live.lock().unwrap() = Some("gemini-4-neon".to_owned());
    *host.agent.lock().unwrap() = Some(json!({
        "agent": "agy",
        "agent_status": "working",
        "agent_session": {"kind": "id", "value": "s-1"},
    }));
    let store = store_with(None);
    store.set_pinned("s-1", "Claude", true);
    let result = call("agent_profile.get", json!({"pane_id": "p"}), &host, &store)
        .await
        .unwrap();
    assert_eq!(result["owner"], json!("conversation"));
    assert_eq!(result["agent"], json!("agy"));
    assert_eq!(result["profile"], json!("Agy"));
    assert_eq!(result["account"], Value::Null);
    assert!(result.get("launch").is_none(), "{result}");
    assert_eq!(result["model"], json!("gemini-4-neon"));
    assert!(result.get("pinned").is_none());
    assert!(store.pinned("s-1"));
}
