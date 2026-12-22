//! The agent_profiles family in the core: roamgate-connections'
//! `agent_profiles` (contract/wire/core-channel.md, The agent_profiles
//! family).
//!
//! - Browser calls: `agent_profile.get`, `.switch`, `.launch`, `.retry`.
//! - The front's own calls: `internal.agent_profiles.store {op, ...}` (a
//!   change Bun's store made: `set`, `choose_model`, `settle_model`).
//! - Reverse calls: `profiles.host {op, connection_id?, ...}` (what the
//!   RPCs need of a connection, by Bun's code: its settings, Herdr's
//!   agent, conversation mode, the transcript tail, a typed launch, the
//!   Claude mod, its log), `profiles.sessions_changed {sessions}` (every
//!   choice after each write, in write order, before the write's answer),
//!   `connections.list`.
//!
//! While owned the core is session-profiles.json's one writer and runs the
//! return to the default profile after a limit's reset (every minute, as
//! Bun did).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roamgate_base::env::ProcessEnv;
use roamgate_base::log::{LogFields, Logger};
use roamgate_base::paths::DataContext;
use roamgate_channel::family::{CoreFamily, FamilyContext};
use roamgate_channel::peer::{BoxFuture as PeerFuture, IncomingCall};
use roamgate_channel::protocol::{Push, RpcError};
use roamgate_connections::agent_profiles::rpc::{
    HostFuture, ProfileRpcContext, ProfileRpcHost, ResetConnection, Restart, handle_profile_rpc,
    return_after_reset,
};
use roamgate_connections::agent_profiles::store::{LaunchSpec, SessionProfiles};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, watch};

use super::limit_resume::scoped_logger;

mod model_step;
pub mod proxy;

pub const FAMILY: &str = "agent_profiles";

/// How often sessions due back on their default profile are looked at.
const RETURN_CHECK: Duration = Duration::from_secs(60);
/// How often a queued switch checks whether its session's background
/// tasks have ended.
const QUEUED_CHECK: Duration = Duration::from_secs(10);
/// A queued switch older than this is dropped (its session told).
const QUEUED_FOR_AT_MOST_MS: i64 = 24 * 60 * 60 * 1000;

pub fn family() -> Option<Arc<dyn CoreFamily>> {
    Some(Arc::new(AgentProfilesFamily::default()))
}

#[derive(Default)]
struct AgentProfilesFamily {
    running: Mutex<Option<Running>>,
}

/// Tells the front every choice after each write, one at a time in write
/// order; `flushed` is the last write it heard.
#[derive(Clone)]
struct Notifier {
    written: Arc<AtomicU64>,
    flushed: watch::Receiver<u64>,
}

impl Notifier {
    /// Waits until the front heard every write made so far.
    async fn flush(&self) {
        let upto = self.written.load(Ordering::SeqCst);
        let mut flushed = self.flushed.clone();
        let _ = flushed.wait_for(|done| *done >= upto).await;
    }
}

#[derive(Clone)]
struct Running {
    store: Arc<SessionProfiles>,
    notifier: Notifier,
    tasks: Arc<Vec<tokio::task::JoinHandle<()>>>,
    logger: Logger,
}

fn running_store(cx: &FamilyContext) -> Running {
    let (sender, mut receiver) = mpsc::unbounded_channel::<(u64, Map<String, Value>)>();
    let (flushed_tx, flushed) = watch::channel(0u64);
    let written = Arc::new(AtomicU64::new(0));
    let observer = {
        let written = written.clone();
        Arc::new(move |sessions: &Map<String, Value>| {
            let seq = written.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = sender.send((seq, sessions.clone()));
        })
    };
    let store = Arc::new(SessionProfiles::at_data_root(
        DataContext::from_env(&ProcessEnv),
        Some(observer),
        None,
    ));
    let teller = {
        let cx = cx.clone();
        tokio::spawn(async move {
            while let Some((seq, sessions)) = receiver.recv().await {
                let _ = cx
                    .reverse(
                        "profiles.sessions_changed",
                        json!({ "sessions": Value::Object(sessions) }),
                    )
                    .await;
                let _ = flushed_tx.send(seq);
            }
        })
    };
    let notifier = Notifier { written, flushed };
    let logger = scoped_logger(cx, "bridge.profiles");
    let returns = {
        let cx = cx.clone();
        let store = store.clone();
        let notifier = notifier.clone();
        let logger = logger.clone();
        tokio::spawn(async move {
            // The sign-ins clauth manages are linked to its files again
            // from the start, before the first upkeep.
            relink_accounts(&cx, &logger).await;
            let mut ticks = cx.clock.interval(RETURN_CHECK);
            loop {
                ticks.tick().await;
                return_due(&cx, &store, &logger).await;
                account_upkeep(&cx, &logger).await;
                chain_tick(&cx, &store, &logger).await;
                machines_tick_once(&cx, &logger).await;
                notifier.flush().await;
            }
        })
    };
    let usage = {
        let cx = cx.clone();
        let store = store.clone();
        tokio::spawn(async move {
            let mut ticks = cx.clock.interval(USAGE_CHECK);
            loop {
                ticks.tick().await;
                usage_due(&cx).await;
                session_accounts_due(&cx, &store).await;
            }
        })
    };
    // One live copy of each MCP login on this machine
    // (roamgate_accounts::mcp_share): every few seconds, well within the
    // minute a rotating refresh token stays good after its use.
    let mcp_share = {
        let cx = cx.clone();
        let logger = logger.clone();
        tokio::spawn(async move {
            let mut ticks = cx.clock.interval(roamgate_accounts::mcp_share::SHARE_EVERY);
            loop {
                ticks.tick().await;
                share_mcp_logins(&cx, &logger).await;
            }
        })
    };
    // A switch the user asked for that waits for the session's background
    // tasks: tried again every few seconds, applied once they end.
    let queued = {
        let cx = cx.clone();
        let store = store.clone();
        let notifier = notifier.clone();
        let logger = logger.clone();
        tokio::spawn(async move {
            let mut ticks = cx.clock.interval(QUEUED_CHECK);
            loop {
                ticks.tick().await;
                if apply_queued(&cx, &store, &logger).await {
                    notifier.flush().await;
                }
            }
        })
    };
    // Roamgate's Claude proxy, while the launch profile goes through it.
    let proxy = proxy::spawn(cx.clone(), scoped_logger(cx, "proxy"));
    Running {
        store,
        notifier,
        tasks: Arc::new(vec![teller, returns, usage, mcp_share, queued, proxy]),
        logger,
    }
}

/// Applies the switches queued behind background tasks whose tasks have
/// ended. True when the store changed.
async fn apply_queued(cx: &FamilyContext, store: &Arc<SessionProfiles>, logger: &Logger) -> bool {
    let queued = store.all_queued();
    if queued.is_empty() {
        return false;
    }
    let now = cx.clock.now();
    let mut changed = false;
    for (session_id, entry) in queued {
        let pane_id = entry
            .get("pane_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let connection_id = entry
            .get("connection_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let target = entry
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("another account")
            .to_owned();
        let at = entry.get("at").and_then(Value::as_i64).unwrap_or(now);
        let mut fields = LogFields::new();
        fields.insert("pane".into(), json!(pane_id));
        fields.insert("session".into(), json!(session_id));
        fields.insert("profile".into(), json!(target));
        let tell = |text: String| {
            super::standalone::tell(
                cx,
                "internal.conversation.notice",
                json!({
                    "connection_id": connection_id,
                    "pane_id": pane_id,
                    "kind": "account",
                    "text": text,
                }),
            );
        };
        if pane_id.is_empty() || now - at > QUEUED_FOR_AT_MOST_MS {
            store.set_queued(&session_id, None);
            changed = true;
            logger.info("accounts: queued switch dropped after a day", Some(&fields));
            if !pane_id.is_empty() {
                tell(format!(
                    "The switch to {target} was dropped: its background tasks ran for a day"
                ));
            }
            continue;
        }
        let mut params = entry
            .get("params")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        params.insert("pane_id".into(), json!(pane_id));
        params.insert("session_id".into(), json!(session_id));
        params.insert("queue".into(), json!(false));
        let host = ReverseHost::new(cx, connection_id.clone(), logger.clone());
        let mut context = rpc_context(cx, store.clone());
        context.connection_id = connection_id.clone();
        let result = handle_profile_rpc("agent_profile.switch", &params, &host, &context).await;
        match result {
            Ok(answer) if answer.get("ok") == Some(&Value::Bool(true)) => {
                // The switch rebuilt the session's choice: nothing is queued.
                store.set_queued(&session_id, None);
                changed = true;
                logger.info(
                    "accounts: queued switch applied after the background tasks ended",
                    Some(&fields),
                );
                tell(format!(
                    "Switched to {target}: the background tasks it waited for have ended"
                ));
            }
            Ok(answer) if answer.get("waits").and_then(Value::as_str) == Some("background") => {
                // Still waiting: the refused switch put the old choice back.
                store.set_queued(&session_id, Some(entry));
            }
            Ok(answer) => {
                // Something else in the way now (a turn runs, a question
                // waits): tried again at the next check.
                let reason = answer
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("refused")
                    .to_owned();
                store.set_queued(&session_id, Some(entry));
                fields.insert("why".into(), json!(reason));
                logger.debug("accounts: queued switch not applied yet", Some(&fields));
            }
            Err(error) => {
                // The pane runs another session, or none: nothing to switch.
                store.set_queued(&session_id, None);
                changed = true;
                fields.insert("error".into(), json!(error.0));
                logger.info("accounts: queued switch dropped", Some(&fields));
            }
        }
    }
    changed
}

/// The return after a reset, over every connection the front runs.
async fn return_due(cx: &FamilyContext, store: &Arc<SessionProfiles>, logger: &Logger) {
    let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await else {
        return;
    };
    let connections: Vec<Arc<dyn ResetConnection>> = cx
        .reverse("connections.list", json!({}))
        .await
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|status| status.get("id")?.as_str().map(str::to_owned))
        .map(|id| {
            Arc::new(ConnectionReset {
                host: ReverseHost::new(cx, Some(id), logger.clone()),
                store: store.clone(),
            }) as Arc<dyn ResetConnection>
        })
        .collect();
    let log = |message: &str, fields: Value| {
        let fields: LogFields = fields.as_object().cloned().unwrap_or_default();
        logger.info(message, Some(&fields));
    };
    return_after_reset(&settings, store, &connections, &log).await;
}

/// Every connection the front runs.
async fn connection_ids(cx: &FamilyContext) -> Vec<String> {
    cx.reverse("connections.list", json!({}))
        .await
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|status| status.get("id")?.as_str().map(str::to_owned))
        .collect()
}

/// Each other machine's connection kept in step with the home's accounts
/// (roamgate_connections::agent_profiles::machines::keep_machine): the
/// accounts given there and those the user's own sign-ins follow get the
/// home's sign-ins (after each refresh here), a newer one an agent made
/// there comes back here, and the user's own sign-ins there follow the
/// same accounts as here. Each minute, after the upkeep and the chain;
/// at once when the user's own account changes.
async fn machines_tick(cx: &FamilyContext, logger: &Logger) {
    use roamgate_connections::agent_profiles::machines::keep_machine;
    let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await else {
        return;
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    for id in connection_ids(cx).await {
        let host = ReverseHost::new(cx, Some(id.clone()), logger.clone());
        if !host.remote().await {
            continue;
        }
        match keep_machine(&host, &settings, &home, cx.clock.now()).await {
            Ok(applied) => {
                for line in &applied.said {
                    logger.info(&format!("accounts: {line}"), None);
                }
                MACHINE_FAILURES.lock().unwrap().remove(&id);
            }
            Err(error) => {
                // Said once per connection until it works again.
                if MACHINE_FAILURES
                    .lock()
                    .unwrap()
                    .insert(id.clone(), error.clone())
                    .as_ref()
                    != Some(&error)
                {
                    logger.warn(
                        &format!("accounts: {id}: its machine's accounts not kept: {error}"),
                        None,
                    );
                }
            }
        }
    }
}

/// The last failure of each connection's [`machines_tick`].
static MACHINE_FAILURES: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> =
    std::sync::LazyLock::new(Mutex::default);

/// One [`machines_tick`] at a time.
static MACHINES_RUNNING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn machines_tick_once(cx: &FamilyContext, logger: &Logger) {
    let _running = MACHINES_RUNNING.lock().await;
    machines_tick(cx, logger).await;
}

/// The sessions running now on every connection, with their profile and
/// whether they are pinned.
async fn live_sessions(
    cx: &FamilyContext,
    settings: &Value,
    store: &Arc<SessionProfiles>,
    logger: &Logger,
) -> Vec<roamgate_connections::agent_profiles::chain::LiveSession> {
    use roamgate_connections::agent_profiles::chain::chain_settings;
    use roamgate_connections::agent_profiles::rpc::pane_session_of;
    use roamgate_connections::agent_profiles::store::profile_for_session;
    let chain = chain_settings(Some(settings));
    let ids = connection_ids(cx).await;
    let mut sessions = Vec::new();
    for id in ids {
        let host = ReverseHost::new(cx, Some(id.clone()), logger.clone());
        let panes = host
            .op("panes", json!({}))
            .await
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        for pane in panes {
            let Some(pane_id) = pane.get("paneId").and_then(Value::as_str) else {
                continue;
            };
            let Some((session_id, conversation)) = pane_session_of(&host, pane_id).await else {
                continue;
            };
            let profile = profile_for_session(Some(settings), Some(&session_id), Some(store));
            sessions.push(
                live_session(
                    cx,
                    chain.as_ref(),
                    settings,
                    store,
                    (&id, pane_id, &session_id),
                    conversation,
                    &profile,
                )
                .await,
            );
        }
    }
    sessions
}

/// A session running now as the chain sees it: its profile (on the user's
/// own sign-in, the account that sign-in follows), and its model steps.
async fn live_session(
    cx: &FamilyContext,
    chain: Option<&roamgate_connections::agent_profiles::chain::ChainSettings>,
    settings: &Value,
    store: &Arc<SessionProfiles>,
    (connection_id, pane_id, session_id): (&str, &str, &str),
    conversation: bool,
    profile: &Value,
) -> roamgate_connections::agent_profiles::chain::LiveSession {
    use roamgate_connections::agent_profiles::shared::{profile_agent, profile_name};
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let own = (profile.get("account").is_none() && profile_agent(profile) == "claude")
        .then(|| {
            roamgate_connections::agent_profiles::own_account::own_profile(
                Some(settings),
                &home,
                roamgate_accounts::AccountAgent::Claude,
            )
        })
        .flatten();
    let (step, steps) = match chain {
        Some(chain) => {
            model_step::session_steps(cx, chain, store, session_id, conversation, profile).await
        }
        None => (None, Vec::new()),
    };
    roamgate_connections::agent_profiles::chain::LiveSession {
        connection_id: connection_id.to_owned(),
        pane_id: pane_id.to_owned(),
        session_id: session_id.to_owned(),
        conversation,
        profile: profile_name(own.as_ref().unwrap_or(profile)).to_owned(),
        pinned: store.pinned(session_id),
        step,
        steps,
        own: own.is_some(),
    }
}

/// Moves a live session to another account: the same agent's by the
/// profile switch (a conversation's process restarts once idle, a
/// terminal's Claude exits and resumes when idle, same session); another
/// agent's by conversation mode's continuity handoff (its single-writer
/// switch). A terminal session cannot change agent: refused, logged.
async fn move_session(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    logger: &Logger,
    movement: &roamgate_connections::agent_profiles::chain::SessionMove,
    why: &str,
) -> Result<(), String> {
    let session = &movement.session;
    // Onto or off a model step: a live model switch, before any account
    // or agent move.
    let stepped = model_step::step_move(cx, store, movement).await;
    let done = if let Some(done) = stepped {
        done
    } else if !movement.cross_agent {
        let host = ReverseHost::new(cx, Some(session.connection_id.clone()), logger.clone());
        let params = json!({"pane_id": session.pane_id, "profile": movement.to, "session_id": session.session_id, "queue": false});
        let context = rpc_context(cx, store.clone());
        match handle_profile_rpc(
            "agent_profile.switch",
            params.as_object().unwrap(),
            &host,
            &context,
        )
        .await
        {
            Ok(result) if result.get("ok") == Some(&Value::Bool(true)) => Ok(()),
            Ok(result) => Err(result
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("the switch was refused")
                .to_owned()),
            Err(error) => Err(error.0),
        }
    } else if session.conversation {
        match super::standalone::call(
            cx,
            "internal.conversation.switch_agent",
            json!({
                "connection_id": session.connection_id,
                "pane_id": session.pane_id,
                "agent": movement.to_agent,
                "reason": why,
            }),
        )
        .await
        {
            Ok(result) if result.get("ok") == Some(&Value::Bool(true)) => Ok(()),
            Ok(result) => Err(result
                .get("error")
                .or_else(|| result.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("the handoff was refused")
                .to_owned()),
            Err(error) => Err(error.message),
        }
    } else {
        Err("a terminal session cannot change agent; move it by hand".into())
    };
    let crossing = movement
        .returning
        .clone()
        .or_else(|| movement.crossing.as_ref().map(reading_of));
    let mut fields = LogFields::new();
    fields.insert("pane".into(), json!(session.pane_id));
    fields.insert("session".into(), json!(session.session_id));
    // Where it was in the chain: its model step when on one (a move off
    // `model:astra` onto its account read "perso -> perso").
    fields.insert("from".into(), json!(session.at()));
    fields.insert("to".into(), json!(movement.to));
    fields.insert("why".into(), json!(why));
    fields.insert("reading".into(), json!(crossing));
    // A return the session refuses (it works now) is tried again at each
    // tick: only the one that happens is the log's.
    let logged = done.is_ok() || movement.returning.is_none();
    let _ = logged.then(|| {
        switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
            at: cx.clock.now(),
            kind: "session".into(),
            from: session.profile.clone(),
            to: movement.to.clone(),
            why: why.into(),
            reading: crossing.clone(),
            session_id: Some(session.session_id.clone()),
            ok: done.is_ok(),
            error: done.as_ref().err().cloned(),
        })
    });
    match &done {
        Ok(()) => {
            logger.info(
                if movement.returning.is_some() {
                    "accounts: session back on an earlier account after its reset"
                } else {
                    "accounts: session moved to another account"
                },
                Some(&fields),
            );
            if session.conversation {
                super::standalone::tell(
                    cx,
                    "internal.conversation.notice",
                    json!({
                        "connection_id": session.connection_id,
                        "pane_id": session.pane_id,
                        "kind": "account",
                        "text": format!(
                            "Continued on {}",
                            model_step::step_model(movement).unwrap_or(&movement.to)
                        ),
                    }),
                );
            }
        }
        Err(error) if movement.returning.is_some() => {
            fields.insert("error".into(), json!(error));
            logger.debug(
                "accounts: session not back yet (tried again next tick)",
                Some(&fields),
            );
        }
        Err(error) => {
            fields.insert("error".into(), json!(error));
            logger.warn("accounts: session not moved", Some(&fields));
        }
    }
    done
}

/// Each minute, with auto-switch on: the global default leaves an account
/// past its lines (or goes back to the preferred account on its day),
/// and the live sessions on that account go with it.
async fn chain_tick(cx: &FamilyContext, store: &Arc<SessionProfiles>, logger: &Logger) {
    use roamgate_connections::agent_profiles::chain::{
        chain_settings, members, proactive, step_members, today,
    };
    let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await else {
        return;
    };
    let Some(chain) = chain_settings(Some(&settings)).filter(|chain| chain.auto_switch) else {
        return;
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let now = cx.clock.now();
    let members = members(&chain, &home, &USAGE);
    let profiles = roamgate_connections::agent_profiles::store::profiles_of(Some(&settings));
    let default = profiles
        .get("default")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut sessions = live_sessions(cx, &settings, store, logger).await;
    pooled_out(&settings, &mut sessions);
    let steps = step_members(&chain, Some(&settings), &home, &USAGE);
    let (moved, mut moves) = proactive(
        &chain,
        &members,
        &steps,
        &default,
        &sessions,
        now,
        today(now),
    );
    moves.retain(model_step::session_moves);
    if let Some(moved) = &moved {
        let to = moved.to.clone();
        let written =
            super::settings::update_shared(cx, json!({"method": "accounts.chain"}), |current| {
                let mut profiles = current
                    .as_map()
                    .get("profiles")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                profiles["default"] = json!(to);
                Some(current.with("profiles", Some(profiles)))
            })
            .await;
        let line = roamgate_accounts::chain::move_log(moved, "accounts: default account moved");
        let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
            at: now,
            kind: "default".into(),
            from: moved.from.clone(),
            to: moved.to.clone(),
            why: if moved.crossing.is_some() {
                "account_line".into()
            } else {
                "preferred_day".into()
            },
            reading: moved.crossing.as_ref().map(|crossing| {
                format!(
                    "{} at {:.1}% (line {:.0}%{})",
                    crossing.label,
                    crossing.utilization,
                    crossing.line,
                    if crossing.projected {
                        ", projected"
                    } else {
                        ""
                    }
                )
            }),
            session_id: None,
            ok: written.is_ok(),
            error: written.as_ref().err().map(|error| error.message.clone()),
        });
        match written {
            Ok(_) => logger.info(&line, None),
            Err(error) => logger.warn(&format!("{line}: not written: {}", error.message), None),
        }
    }
    for movement in &moves {
        let _ = move_session(cx, store, logger, movement, "account_line").await;
    }
    let returning = profiles.get("return_after_reset") == Some(&Value::Bool(true));
    if returning && moved.is_none() {
        return_tick(
            cx, store, logger, &chain, &members, &steps, &default, &sessions, &moves,
        )
        .await;
    }
    own_tick(cx, &chain, &members, &settings, &home, returning, logger).await;
}

/// Claude sessions the proxy's pool serves are not the chain's to move:
/// the pool picks their account per request.
fn pooled_out(
    settings: &Value,
    sessions: &mut Vec<roamgate_connections::agent_profiles::chain::LiveSession>,
) {
    if !roamgate_connections::agent_profiles::proxy::serves_claude(Some(settings)) {
        return;
    }
    sessions.retain(|session| !pooled(settings, &session.profile));
}

/// Whether a session on `profile` is a Claude one the pool serves.
fn pooled(settings: &Value, profile: &str) -> bool {
    use roamgate_connections::agent_profiles::shared::{profile_agent, profile_named};
    use roamgate_connections::agent_profiles::store::{profiles_list, profiles_of};
    roamgate_connections::agent_profiles::proxy::serves_claude(Some(settings))
        && profile_named(&profiles_list(&profiles_of(Some(settings))), Some(profile))
            .is_none_or(|profile| profile_agent(&profile) == "claude")
}

/// With `return_after_reset` on: what the chain moved off an account (the
/// global default, unpinned sessions) goes back to the earliest account of
/// the chain before its own once that one is ready again (its window
/// reset): a session when idle, as any move.
#[allow(clippy::too_many_arguments)]
async fn return_tick(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    logger: &Logger,
    chain: &roamgate_connections::agent_profiles::chain::ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    steps: &[roamgate_accounts::chain::Member],
    default: &str,
    sessions: &[roamgate_connections::agent_profiles::chain::LiveSession],
    moving: &[roamgate_connections::agent_profiles::chain::SessionMove],
) {
    use roamgate_accounts::sessions::moved_by_chain;
    use roamgate_connections::agent_profiles::chain::{returns, today};
    let now = cx.clock.now();
    let log = switch_log().recent(usize::MAX);
    let default_since = moved_by_chain(&log, |entry| entry.kind == "default", default);
    let moved: Vec<_> = sessions
        .iter()
        .filter(|session| {
            !moving
                .iter()
                .any(|each| each.session.session_id == session.session_id)
        })
        .map(|session| {
            let since = moved_by_chain(
                &log,
                |entry| {
                    entry.kind == "session"
                        && entry.session_id.as_deref() == Some(session.session_id.as_str())
                },
                session.at(),
            );
            (session.clone(), since)
        })
        .collect();
    let (default_back, mut moves) = returns(
        chain,
        members,
        steps,
        default,
        default_since,
        &moved,
        now,
        today(now),
    );
    moves.retain(model_step::session_moves);
    if let Some(back) = &default_back {
        let to = back.to.clone();
        let written =
            super::settings::update_shared(cx, json!({"method": "accounts.chain"}), |current| {
                let mut profiles = current
                    .as_map()
                    .get("profiles")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                profiles["default"] = json!(to);
                Some(current.with("profiles", Some(profiles)))
            })
            .await;
        let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
            at: now,
            kind: "default".into(),
            from: back.from.clone(),
            to: back.to.clone(),
            why: "reset".into(),
            reading: Some(back.reading.clone()),
            session_id: None,
            ok: written.is_ok(),
            error: written.as_ref().err().map(|error| error.message.clone()),
        });
        let line = roamgate_accounts::chain::return_log(back, "accounts: default account back");
        match written {
            Ok(_) => logger.info(&line, None),
            Err(error) => logger.warn(&format!("{line}: not written: {}", error.message), None),
        }
    }
    for movement in &moves {
        let _ = move_session(cx, store, logger, movement, "reset").await;
    }
}

/// The reading of a crossing, as the switch log says it.
fn reading_of(crossing: &roamgate_accounts::chain::Crossing) -> String {
    format!(
        "{} at {:.1}% (line {:.0}%{})",
        crossing.label,
        crossing.utilization,
        crossing.line,
        if crossing.projected {
            ", projected"
        } else {
            ""
        }
    )
}

/// Each minute, with auto-switch on: the account each agent's own
/// sign-in follows leaves an account past its lines for that agent's next
/// (or goes back to the preferred one on its day), as the default does.
async fn own_tick(
    cx: &FamilyContext,
    chain: &roamgate_connections::agent_profiles::chain::ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    settings: &Value,
    home: &std::path::Path,
    returning: bool,
    logger: &Logger,
) {
    use roamgate_connections::agent_profiles::chain::today;
    use roamgate_connections::agent_profiles::own_account::{
        OWN_AGENTS, own_move, own_profile, own_return,
    };
    use roamgate_connections::agent_profiles::shared::profile_name;
    let now = cx.clock.now();
    let data_root = roamgate_connections::agent_profiles::store::data_root_for(home);
    let mut moved_any = false;
    for agent in OWN_AGENTS {
        let Some(current) = own_profile(Some(settings), home, agent) else {
            continue;
        };
        let current = profile_name(&current).to_owned();
        let Some(moved) = own_move(chain, members, agent, &current, now, today(now)) else {
            // Moved here by the chain: back on an earlier account once it
            // reset.
            if returning
                && let Some(since) = own_moved_at(members, agent, &current)
                && let Some(back) =
                    own_return(chain, members, agent, &current, since, now, today(now))
            {
                let written =
                    roamgate_accounts::own::set_own_account(&data_root, agent, Some(&back.to), now);
                let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
                    at: now,
                    kind: "own".into(),
                    from: back.from.clone(),
                    to: back.to.clone(),
                    why: "reset".into(),
                    reading: Some(back.reading.clone()),
                    session_id: None,
                    ok: written.is_ok(),
                    error: written.as_ref().err().map(ToString::to_string),
                });
                let line = roamgate_accounts::chain::return_log(
                    &back,
                    &format!("accounts: your own {} account back", agent.id()),
                );
                match written {
                    Ok(()) => {
                        logger.info(&line, None);
                        moved_any = true;
                    }
                    Err(error) => logger.warn(&format!("{line}: not written: {error}"), None),
                }
            }
            continue;
        };
        let signed_out = members
            .iter()
            .any(|member| member.name == current && !member.signed_in);
        let written =
            roamgate_accounts::own::set_own_account(&data_root, agent, Some(&moved.to), now);
        let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
            at: now,
            kind: "own".into(),
            from: moved.from.clone(),
            to: moved.to.clone(),
            why: if signed_out {
                "signed_out".into()
            } else if moved.crossing.is_some() {
                "account_line".into()
            } else {
                "preferred_day".into()
            },
            reading: moved.crossing.as_ref().map(reading_of),
            session_id: None,
            ok: written.is_ok(),
            error: written.as_ref().err().map(ToString::to_string),
        });
        let line = if signed_out {
            format!(
                "accounts: your own {} account moved: {} -> {} (it needs a new sign-in)",
                agent.id(),
                moved.from,
                moved.to
            )
        } else {
            roamgate_accounts::chain::move_log(
                &moved,
                &format!("accounts: your own {} account moved", agent.id()),
            )
        };
        match written {
            Ok(()) => {
                logger.info(&line, None);
                moved_any = true;
            }
            Err(error) => logger.warn(&format!("{line}: not written: {error}"), None),
        }
    }
    if moved_any {
        keep_own_linked(cx, settings, home).await;
    }
}

/// When the chain moved an agent's own sign-in onto `current` (its own
/// move in the switch log, `kind: own` between that agent's accounts);
/// None: the user chose it.
fn own_moved_at(
    members: &[roamgate_accounts::chain::Member],
    agent: roamgate_accounts::AccountAgent,
    current: &str,
) -> Option<i64> {
    let mine = |name: &str| {
        members
            .iter()
            .any(|member| member.name == name && member.agent == agent.id())
    };
    roamgate_accounts::sessions::moved_by_chain(
        &switch_log().recent(usize::MAX),
        |entry| entry.kind == "own" && mine(&entry.to),
        current,
    )
}

/// A usage limit stopped a session on the user's own configuration: the
/// account its sign-in follows is limited, so it moves to that agent's
/// next account of the chain (the session itself is left to
/// limit_resume). Whether it moved.
async fn own_limited(
    cx: &FamilyContext,
    chain: &roamgate_connections::agent_profiles::chain::ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    settings: &Value,
    home: &std::path::Path,
    logger: &Logger,
) -> bool {
    use roamgate_connections::agent_profiles::chain::today;
    use roamgate_connections::agent_profiles::own_account::{own_limit_move, own_profile};
    use roamgate_connections::agent_profiles::shared::profile_name;
    let agent = roamgate_accounts::AccountAgent::Claude;
    let Some(current) = own_profile(Some(settings), home, agent) else {
        return false;
    };
    let current = profile_name(&current).to_owned();
    let now = cx.clock.now();
    let Some(to) = own_limit_move(chain, members, agent, &current, now, today(now)) else {
        logger.warn(
            "accounts: your own claude account hit a usage limit, and no other has headroom",
            None,
        );
        return false;
    };
    let data_root = roamgate_connections::agent_profiles::store::data_root_for(home);
    let written = roamgate_accounts::own::set_own_account(&data_root, agent, Some(&to), now);
    let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
        at: now,
        kind: "own".into(),
        from: current.clone(),
        to: to.clone(),
        why: "usage_limit".into(),
        reading: None,
        session_id: None,
        ok: written.is_ok(),
        error: written.as_ref().err().map(ToString::to_string),
    });
    match written {
        Ok(()) => {
            logger.info(
                &format!(
                    "accounts: your own claude account moved: {current} -> {to} (usage limit)"
                ),
                None,
            );
            keep_own_linked(cx, settings, home).await;
            true
        }
        Err(error) => {
            logger.warn(
                &format!("accounts: your own claude account could not move to {to}: {error}"),
                None,
            );
            false
        }
    }
}

/// How long after a move a usage limit is still the account it left
/// (Claude Code's Keychain cache on macOS, a turn under way).
const KEYCHAIN_CACHE_GRACE_MS: i64 = 45_000;

/// `internal.agent_profiles.chain_switch {connection_id, pane_id,
/// stopped_at, resets_at}`, from limit_resume's `fall_back`: a session
/// stopped by a usage limit. With an account chain switching on its own
/// that has the session, it goes on with the chain's next account
/// (`applies`, then `ok`, `unchanged` when no account has headroom, or
/// `reason`); otherwise `applies: false` and limit_resume keeps the
/// conversation's fallback agent.
async fn chain_switch(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    logger: &Logger,
    params: &Value,
) -> Value {
    use roamgate_connections::agent_profiles::chain::{
        chain_settings, members, reactive, step_members, today,
    };
    use roamgate_connections::agent_profiles::model_step::is_model_step;
    use roamgate_connections::agent_profiles::rpc::pane_session_of;
    use roamgate_connections::agent_profiles::store::profile_for_session;
    let text = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let (connection_id, pane_id) = (text("connection_id"), text("pane_id"));
    let host = ReverseHost::new(cx, Some(connection_id.clone()), logger.clone());
    let Some((session_id, conversation)) = pane_session_of(&host, &pane_id).await else {
        return json!({"applies": false});
    };
    if let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await
        && let Some(chain) = chain_settings(Some(&settings)).filter(|chain| chain.auto_switch)
    {
        let profile = profile_for_session(Some(&settings), Some(&session_id), Some(store));
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let now = cx.clock.now();
        // A limit said before the session moved onto the account it runs
        // on now was another account's: the move already answered it.
        // (Limit_resume's once-per-limit memory does not outlive a
        // restart, which saw it again.) So is one said just after a move
        // in place on macOS: Claude Code keeps the Keychain's sign-in it
        // read for about 30 s (roamgate_accounts::session_dir).
        let data_root = roamgate_connections::agent_profiles::store::data_root_for(&home);
        if let Some(stopped_at) = params.get("stopped_at").and_then(Value::as_i64)
            && let Some(run) = roamgate_accounts::sessions::SessionRuns::new(&data_root)
                .moved_since(&session_id, stopped_at - KEYCHAIN_CACHE_GRACE_MS)
        {
            logger.info(
                "accounts: a usage limit from before the session's last move left alone",
                json!({"pane": pane_id, "session": session_id, "account": run.account}).as_object(),
            );
            return json!({"applies": true, "ok": true});
        }
        if pooled(
            &settings,
            roamgate_connections::agent_profiles::shared::profile_name(&profile),
        ) {
            logger.info(
                "accounts: a usage limit of a session the proxy's pool serves left to the pool",
                json!({"pane": pane_id, "session": session_id}).as_object(),
            );
            return json!({"applies": false});
        }
        let members = members(&chain, &home, &USAGE);
        let steps = step_members(&chain, Some(&settings), &home, &USAGE);
        let session = live_session(
            cx,
            Some(&chain),
            &settings,
            store,
            (&connection_id, &pane_id, &session_id),
            conversation,
            &profile,
        )
        .await;
        // The same for a limit said before the session moved onto its
        // model step: that move answered it.
        if session.step.is_some()
            && let Some(stopped_at) = params.get("stopped_at").and_then(Value::as_i64)
            && model_step::stepped_at(&session_id).is_some_and(|at| at > stopped_at)
        {
            logger.info(
                "accounts: a usage limit from before the session's model step left alone",
                json!({"pane": pane_id, "session": session_id, "step": session.step}).as_object(),
            );
            return json!({"applies": true, "ok": true});
        }
        // On a model step, or on an account of its own: the chain's next.
        if session.step.is_some() || (!session.own && chain.account(&session.profile).is_some()) {
            let Some(movement) = reactive(&chain, &members, &steps, &session, now, today(now))
            else {
                logger.warn(
                    "accounts: a usage limit, and no account of the chain has headroom",
                    None,
                );
                // Nowhere to go: the pause waits for the reset.
                return json!({"applies": true, "ok": true, "unchanged": true});
            };
            return limited_move(cx, store, logger, &movement).await;
        }
        // A session on no account runs on the user's own sign-in, which
        // follows `session.profile`. Whose the limit is, the readings say
        // (the account whose full window resets then).
        let limited = params
            .get("resets_at")
            .and_then(Value::as_i64)
            .and_then(|resets_at| {
                roamgate_accounts::chain::limited_by(&members, "claude", resets_at)
            })
            .map(|member| member.name.clone());
        let elsewhere =
            !roamgate_accounts::machines::kept_on(&data_root, &connection_id).is_empty();
        if session.own && session.step.is_none() {
            let stale = limited
                .as_ref()
                .is_some_and(|account| *account != session.profile);
            // Another account's limit: the session runs on a sign-in it
            // read before its own moved on (Claude Code on macOS keeps the
            // token it read until it expires). Its own account is not
            // limited: the session itself goes on, on an account of the
            // chain past the limited one. So does a session on another
            // machine whose own account is limited: its claude would not
            // take the own sign-in's move either.
            if stale || (elsewhere && limited.is_some()) {
                let account = limited.clone().unwrap_or_default();
                if !stale {
                    own_limited(cx, &chain, &members, &settings, &home, logger).await;
                }
                let mut kept = session.clone();
                kept.profile = account.clone();
                kept.own = false;
                logger.info(
                    "accounts: a usage limit on the sign-in a session kept: the session itself moves on",
                    json!({"pane": pane_id, "session": session_id, "limited": account, "own": session.profile}).as_object(),
                );
                let Some(movement) = reactive(&chain, &members, &steps, &kept, now, today(now))
                else {
                    logger.warn(
                        "accounts: a usage limit, and no account of the chain has headroom",
                        None,
                    );
                    return json!({"applies": true, "ok": true, "unchanged": true});
                };
                return limited_move(cx, store, logger, &movement).await;
            }
            // The own account moved on since the limit was said (a server
            // restart saw it again): that move answered it.
            if let Some(stopped_at) = params.get("stopped_at").and_then(Value::as_i64)
                && roamgate_accounts::own::own_account(
                    &data_root,
                    roamgate_accounts::AccountAgent::Claude,
                )
                .is_some_and(|own| own.since > stopped_at - KEYCHAIN_CACHE_GRACE_MS)
            {
                logger.info(
                    "accounts: a usage limit from before the own account's last move left alone",
                    json!({"pane": pane_id, "session": session_id, "own": session.profile})
                        .as_object(),
                );
                return json!({"applies": true, "ok": true});
            }
        }
        // The own account's limit (or no reading says): the account the own
        // sign-in follows moves on; with no other account left, its model
        // step.
        if session.own
            && !own_limited(cx, &chain, &members, &settings, &home, logger).await
            && let Some(movement) = reactive(&chain, &members, &steps, &session, now, today(now))
                .filter(|movement| is_model_step(&movement.to))
        {
            return limited_move(cx, store, logger, &movement).await;
        }
    }
    // No chain for this session: limit_resume's fallback agent applies.
    json!({"applies": false})
}

/// A move after a usage limit ([`chain_switch`]'s answer). A session that
/// went on with a model step is the same process, idle after its failed
/// turn: it is told to go on at once.
async fn limited_move(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    logger: &Logger,
    movement: &roamgate_connections::agent_profiles::chain::SessionMove,
) -> Value {
    use roamgate_connections::agent_profiles::model_step::is_model_step;
    match move_session(cx, store, logger, movement, "usage_limit").await {
        Ok(()) => {
            if is_model_step(&movement.to) {
                super::standalone::tell(
                    cx,
                    "internal.conversation.send",
                    json!({
                        "connection_id": movement.session.connection_id,
                        "pane_id": movement.session.pane_id,
                        "text": roamgate_connections::agent_profiles::rpc::RETRY_TEXT,
                    }),
                );
            }
            json!({"applies": true, "ok": true, "to": movement.to})
        }
        Err(reason) => json!({"applies": true, "ok": false, "reason": reason}),
    }
}

/// `agent_profile.import.*`: moving from clauth. `scan` says what
/// `~/.clauth` (and the user's own agy) holds, no secret; `apply
/// {accounts, agy_default}` imports the chosen profiles as account
/// profiles whose sign-ins stay clauth's; `take_over {profile}` makes an
/// imported account's sign-in Roamgate's own (clauth lets it go first,
/// roamgate_accounts::clauth::take_over), `take_over_all` each of them.
async fn import_rpc(cx: &FamilyContext, action: &str, params: &Value) -> Result<Value, RpcError> {
    use roamgate_connections::agent_profiles::clauth_import;
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let scan = roamgate_accounts::clauth::scan(&home);
    let settings = Value::Object(super::settings::read_shared(cx).await.as_map().clone());
    match action {
        "scan" => Ok(clauth_import::scan_reply(scan.as_ref(), &home, &settings)),
        "apply" => {
            let names: Vec<String> = params
                .get("accounts")
                .and_then(Value::as_array)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let agy = params.get("agy_default") == Some(&Value::Bool(true));
            let data_root = roamgate_connections::agent_profiles::store::data_root_for(&home);
            let done = clauth_import::apply(scan.as_ref(), &names, agy, &settings, &data_root);
            let profiles = done.profiles.clone();
            super::settings::update_shared(
                cx,
                json!({"method": "agent_profile.import.apply"}),
                |current| Some(current.with("profiles", Some(profiles))),
            )
            .await?;
            let skipped: Vec<Value> = done
                .skipped
                .iter()
                .map(|(name, why)| json!({"name": name, "reason": why}))
                .collect();
            // Each imported account is made complete now, not at its first
            // start; one that cannot start yet is said.
            let list = roamgate_connections::agent_profiles::store::profiles_list(&done.profiles);
            let not_ready: Vec<Value> = done
                .imported
                .iter()
                .filter_map(|name| {
                    let profile = roamgate_connections::agent_profiles::shared::profile_named(
                        &list,
                        Some(name),
                    )?;
                    roamgate_connections::agent_profiles::store::prepare_account(&profile, &home)
                        .err()
                        .map(|reason| json!({"name": name, "reason": reason}))
                })
                .collect();
            Ok(json!({"imported": done.imported, "skipped": skipped, "not_ready": not_ready}))
        }
        "take_over" => {
            use roamgate_connections::agent_profiles::shared::profile_named;
            use roamgate_connections::agent_profiles::store::{profiles_list, profiles_of};
            let wanted = params.get("profile").and_then(Value::as_str).unwrap_or("");
            let list = profiles_list(&profiles_of(Some(&settings)));
            let profile = profile_named(&list, Some(wanted))
                .ok_or_else(|| RpcError::new(format!("{wanted} is not an account profile")))?;
            let reply = take_over_one(cx, &profile, &home).await.map_err(|reason| {
                RpcError::new(format!("The sign-in could not be taken over: {reason}"))
            })?;
            keep_own_linked(cx, &settings, &home).await;
            Ok(reply)
        }
        "take_over_all" => {
            use roamgate_connections::agent_profiles::shared::profile_name;
            use roamgate_connections::agent_profiles::store::{
                account_dir_of, profiles_list, profiles_of,
            };
            let list = profiles_list(&profiles_of(Some(&settings)));
            let mut taken = Vec::new();
            let mut refused = Vec::new();
            for profile in &list {
                let Some((_, dir)) = account_dir_of(profile, &home) else {
                    continue;
                };
                if roamgate_accounts::clauth::managed_by_clauth(&dir).is_none() {
                    continue;
                }
                match take_over_one(cx, profile, &home).await {
                    Ok(reply) => taken.push(reply),
                    Err(reason) => {
                        refused.push(json!({"profile": profile_name(profile), "reason": reason}))
                    }
                }
            }
            keep_own_linked(cx, &settings, &home).await;
            Ok(json!({"taken": taken, "refused": refused}))
        }
        _ => Err(RpcError::new(format!(
            "unknown method agent_profile.import.{action}"
        ))),
    }
}

/// clauth's program: `ROAMGATE_CLAUTH`, else `clauth` on the PATH.
fn clauth_program() -> String {
    std::env::var("ROAMGATE_CLAUTH")
        .ok()
        .filter(|program| !program.trim().is_empty())
        .unwrap_or_else(|| "clauth".into())
}

/// Takes one account profile's sign-in over from clauth; the user's own
/// sign-in then follows it when it was clauth's account for them (and no
/// account is followed yet). The reply of `agent_profile.import.take_over`.
async fn take_over_one(
    cx: &FamilyContext,
    profile: &Value,
    home: &std::path::Path,
) -> Result<Value, String> {
    use roamgate_connections::agent_profiles::shared::profile_name;
    use roamgate_connections::agent_profiles::store::{account_dir_of, data_root_for};
    let name = profile_name(profile).to_owned();
    let (agent, dir) =
        account_dir_of(profile, home).ok_or_else(|| format!("{name} is not an account profile"))?;
    let user = roamgate_accounts::UserDirs::of(home, &|name| std::env::var(name).ok());
    let followed = roamgate_accounts::clauth::followed_by_user(&dir, agent, &user);
    let options = roamgate_accounts::clauth::TakeOverOptions::new(&clauth_program(), user);
    let now = cx.clock.now();
    let taken = {
        let dir = dir.clone();
        tokio::task::spawn_blocking(move || {
            roamgate_accounts::clauth::take_over(&dir, agent, &options, now)
        })
        .await
        .map_err(|error| error.to_string())??
    };
    let data_root = data_root_for(home);
    let mut reply = json!({
        "profile": name,
        "auth": roamgate_accounts::auth_state(agent, &dir).as_str(),
        "clauth_profile": taken.profile,
        "disabled": taken.disabled,
        "from": taken.from,
        "needs_sign_in": taken.needs_sign_in,
        "backup": taken.backup.to_string_lossy(),
    });
    if followed && roamgate_accounts::own::own_account(&data_root, agent).is_none() {
        match roamgate_accounts::own::set_own_account(&data_root, agent, Some(&name), now) {
            Ok(()) => reply["own"] = json!(true),
            Err(error) => {
                reply["warning"] = json!(format!(
                    "Your own sign-in could not be set to follow it: {error}"
                ))
            }
        }
    }
    if let Err(reason) = roamgate_connections::agent_profiles::store::prepare_account(profile, home)
    {
        reply["warning"] = json!(reason);
    }
    let mut fields = LogFields::new();
    fields.insert("profile".into(), json!(name));
    fields.insert("clauth_profile".into(), json!(taken.profile));
    fields.insert("disabled".into(), json!(taken.disabled));
    fields.insert("from".into(), json!(taken.from));
    fields.insert("needs_sign_in".into(), json!(taken.needs_sign_in));
    fields.insert("backup".into(), json!(taken.backup.to_string_lossy()));
    scoped_logger(cx, "bridge.profiles")
        .info("accounts: sign-in taken over from clauth", Some(&fields));
    Ok(reply)
}

/// Each agent's own sign-in made the link to the account it follows
/// (roamgate_accounts::own), now; what it did is logged.
async fn keep_own_linked(cx: &FamilyContext, settings: &Value, home: &std::path::Path) {
    let own = roamgate_connections::agent_profiles::own_account::own_dirs(Some(settings), home);
    if own.is_empty() {
        return;
    }
    let user = roamgate_accounts::UserDirs::of(home, &|name| std::env::var(name).ok());
    let data_root = roamgate_connections::agent_profiles::store::data_root_for(home);
    let logger = scoped_logger(cx, "bridge.profiles");
    for line in roamgate_accounts::own::keep_all_linked(&user, &data_root, &own, cx.clock.now()) {
        logger.info(&format!("accounts: {line}"), None);
    }
}

/// `agent_profile.account.own {agent, profile}`: the account profile the
/// user's own sign-in of `agent` (`claude`, `codex`) follows from now on
/// (null: none; the sign-in then stays as it is). Its reply: `own`, each
/// agent's.
async fn own_rpc(cx: &FamilyContext, params: &Value) -> Result<Value, RpcError> {
    use roamgate_connections::agent_profiles::shared::{
        profile_agent, profile_name, profile_named,
    };
    use roamgate_connections::agent_profiles::store::{
        account_dir_of, data_root_for, profiles_list, profiles_of,
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let settings = Value::Object(super::settings::read_shared(cx).await.as_map().clone());
    let agent = params
        .get("agent")
        .and_then(Value::as_str)
        .and_then(roamgate_accounts::AccountAgent::from_id)
        .filter(|agent| *agent != roamgate_accounts::AccountAgent::Agy)
        .ok_or_else(|| RpcError::new("agent must be claude or codex"))?;
    let wanted = match params.get("profile") {
        Some(Value::String(name)) => {
            let list = profiles_list(&profiles_of(Some(&settings)));
            let profile = profile_named(&list, Some(name))
                .filter(|profile| profile_agent(profile) == agent.id())
                .filter(|profile| account_dir_of(profile, &home).is_some())
                .ok_or_else(|| {
                    RpcError::new(format!("{name} is not a {} account profile", agent.id()))
                })?;
            let dir = account_dir_of(&profile, &home)
                .map(|(_, dir)| dir)
                .unwrap_or_default();
            if let Some(clauth) = roamgate_accounts::clauth::managed_by_clauth(&dir) {
                return Err(RpcError::new(format!(
                    "clauth manages {name}'s sign-in (its profile {clauth}): take it over first"
                )));
            }
            Some(profile_name(&profile).to_owned())
        }
        _ => None,
    };
    let now = cx.clock.now();
    let data_root = data_root_for(&home);
    let before = roamgate_accounts::own::own_account(&data_root, agent);
    roamgate_accounts::own::set_own_account(&data_root, agent, wanted.as_deref(), now)
        .map_err(|error| RpcError::new(format!("It could not be saved: {error}")))?;
    if let Some(to) = &wanted
        && before.as_ref().map(|own| own.profile.as_str()) != Some(to.as_str())
    {
        let _ = switch_log().append(&roamgate_accounts::sessions::SwitchEntry {
            at: now,
            kind: "own".into(),
            from: before.map(|own| own.profile).unwrap_or_default(),
            to: to.clone(),
            why: "user".into(),
            reading: None,
            session_id: None,
            ok: true,
            error: None,
        });
    }
    keep_own_linked(cx, &settings, &home).await;
    // Every other machine's own sign-in follows too, now.
    {
        let cx = cx.clone();
        tokio::spawn(async move {
            let logger = scoped_logger(&cx, "bridge.profiles");
            machines_tick_once(&cx, &logger).await;
        });
    }
    Ok(json!({
        "own": roamgate_connections::agent_profiles::own_account::own_reply(Some(&settings), &home)
    }))
}

/// The account each live session of this machine runs on (its own, or
/// clauth's active one for a session on the user's normal configuration):
/// `{panes: [{connection_id, pane_id, session_id, agent, account, via?}]}`.
/// An SSH connection's sessions run on that host's own configuration:
/// nothing is said of them.
async fn session_accounts(cx: &FamilyContext, store: &Arc<SessionProfiles>) -> Value {
    use roamgate_connections::agent_profiles::current_account::{
        ClauthActive, pane_entry, session_account,
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let settings = cx
        .reverse("profiles.host", json!({"op": "settings"}))
        .await
        .ok();
    let (claude, codex) = roamgate_accounts::clauth::active_profiles(&home.join(".clauth"));
    let own = |agent| {
        roamgate_connections::agent_profiles::own_account::own_profile(
            settings.as_ref(),
            &home,
            agent,
        )
        .map(|profile| {
            roamgate_connections::agent_profiles::shared::profile_name(&profile).to_owned()
        })
    };
    let clauth = ClauthActive {
        claude,
        codex,
        own_claude: own(roamgate_accounts::AccountAgent::Claude),
        own_codex: own(roamgate_accounts::AccountAgent::Codex),
    };
    let ids = connection_ids(cx).await;
    let mut panes = Vec::new();
    for id in ids {
        let listed = cx
            .reverse("profiles.host", json!({"op": "panes", "connection_id": id}))
            .await
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        for pane in listed {
            let text = |key: &str| pane.get(key).and_then(Value::as_str).unwrap_or("");
            let (pane_id, session_id) = (text("paneId"), text("sessionId"));
            if pane_id.is_empty() || session_id.is_empty() {
                continue;
            }
            let agent = match text("agent") {
                "" => "claude",
                agent => agent,
            };
            let account = session_account(
                settings.as_ref(),
                Some(store),
                session_id,
                agent,
                &home,
                &clauth,
            );
            panes.push(pane_entry(&id, pane_id, session_id, agent, account));
        }
    }
    json!({ "panes": panes })
}

/// The last `session_accounts` told to the browsers.
static SESSION_ACCOUNTS: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// Tells every browser, once, when the accounts the live sessions run on
/// changed (`session_accounts`, a keyed push): a session chose another, or
/// clauth moved the user's normal configuration to another account.
async fn session_accounts_due(cx: &FamilyContext, store: &Arc<SessionProfiles>) {
    let now = session_accounts(cx, store).await;
    {
        let mut last = SESSION_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&now) {
            return;
        }
        *last = Some(now.clone());
    }
    cx.push(Push {
        message: json!({ "session_accounts": now }),
        key: Some("session_accounts".into()),
        ..Push::default()
    });
}

/// The account chain's switch log, in the data root.
fn switch_log() -> roamgate_accounts::sessions::SwitchLog {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    roamgate_accounts::sessions::SwitchLog::new(
        &roamgate_connections::agent_profiles::store::data_root_for(&home),
    )
}

/// How often the usage scheduler looks for accounts due a reading (each
/// account is read about every 90 s, see roamgate_accounts::usage).
const USAGE_CHECK: Duration = Duration::from_secs(15);

/// Reads the accounts due a reading, and tells every browser what changed
/// once (`account_usage`, a keyed push): never computed per client.
async fn usage_due(cx: &FamilyContext) {
    use roamgate_connections::agent_profiles::shared::profile_account_id;
    use roamgate_connections::agent_profiles::store::{account_dir_of, profiles_list, profiles_of};
    let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await else {
        return;
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let list = profiles_list(&profiles_of(Some(&settings)));
    let mut accounts: Vec<roamgate_accounts::PolledAccount> = list
        .iter()
        .filter_map(|profile| {
            let (agent, dir) = account_dir_of(profile, &home)?;
            Some(roamgate_accounts::PolledAccount {
                agent,
                id: profile_account_id(profile)?.to_owned(),
                dir,
            })
        })
        .collect();
    // The user's own agy (a plain agy profile) is read too, as `agy/own`.
    if list.iter().any(is_own_agy) {
        accounts.push(roamgate_accounts::PolledAccount {
            agent: roamgate_accounts::AccountAgent::Agy,
            id: roamgate_accounts::OWN_AGY_ID.to_owned(),
            dir: std::path::PathBuf::new(),
        });
    }
    let delta = USAGE.poll(&accounts, cx.clock.now()).await;
    if delta.is_empty() {
        return;
    }
    cx.push(Push {
        message: json!({"account_usage": {
            "accounts": delta.accounts,
            "removed": delta.removed,
        }}),
        key: Some("account_usage".into()),
        ..Push::default()
    });
}

/// A plain agy profile: the user's own agy, no account, no command or
/// environment of its own.
fn is_own_agy(profile: &Value) -> bool {
    roamgate_connections::agent_profiles::shared::is_own_agy(profile)
}

/// The account profiles' directories, by agent, on this machine.
async fn account_dirs(
    cx: &FamilyContext,
) -> Vec<(roamgate_accounts::AccountAgent, std::path::PathBuf)> {
    use roamgate_connections::agent_profiles::store::{account_dir_of, profiles_list, profiles_of};
    let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await else {
        return Vec::new();
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    profiles_list(&profiles_of(Some(&settings)))
        .iter()
        .filter_map(|profile| account_dir_of(profile, &home))
        .collect()
}

/// Links each Claude sign-in clauth manages to clauth's file again
/// (roamgate_accounts::clauth::keep_linked), once at the start.
async fn relink_accounts(cx: &FamilyContext, logger: &Logger) {
    for line in roamgate_accounts::relink_all(&account_dirs(cx).await, cx.clock.now()) {
        logger.info(&format!("accounts: {line}"), None);
    }
}

/// The account profiles' upkeep (roamgate_accounts::maintain): tokens
/// refreshed before they expire, MCP logins shared, `.claude.json` kept
/// in step. Each minute, with the return after a reset.
async fn account_upkeep(cx: &FamilyContext, logger: &Logger) {
    let accounts = account_dirs(cx).await;
    if accounts.is_empty() {
        return;
    }
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let user = roamgate_accounts::UserDirs::of(&home, &|name| std::env::var(name).ok());
    let data_root = roamgate_connections::agent_profiles::store::data_root_for(&home);
    for line in
        roamgate_accounts::maintain(&LOGINS, &accounts, &user, &data_root, cx.clock.now()).await
    {
        logger.info(&format!("accounts: {line}"), None);
    }
    // The user's own sign-ins stay the links to the accounts they follow
    // (Claude Code's own save replaces a link with a file).
    if let Ok(settings) = cx.reverse("profiles.host", json!({"op": "settings"})).await {
        keep_own_linked(cx, &settings, &home).await;
    }
}

/// One quick pass of the MCP logins' sharing, off the runtime's workers
/// (it waits for Claude Code's locks).
async fn share_mcp_logins(cx: &FamilyContext, logger: &Logger) {
    let now = cx.clock.now();
    let said = tokio::task::spawn_blocking(move || {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let var = |name: &str| std::env::var(name).ok();
        let user = roamgate_accounts::UserDirs::of(&home, &var);
        let data_root = roamgate_accounts::data_root_of(&home, &var);
        let keychain = roamgate_accounts::keychain::Keychain::of_env(&var);
        roamgate_accounts::mcp_share::share_mcp_logins(&user, &data_root, keychain.as_ref(), now)
    })
    .await
    .unwrap_or_default();
    for line in said {
        logger.info(&format!("accounts: {line}"), None);
    }
}

/// A connection as the return after a reset sees it: Bun's panes, and the
/// core's own `agent_profile.switch`.
struct ConnectionReset {
    host: ReverseHost,
    store: Arc<SessionProfiles>,
}

impl ResetConnection for ConnectionReset {
    fn panes(&self) -> HostFuture<'_, Vec<(String, String)>> {
        Box::pin(async move {
            self.host
                .op("panes", json!({}))
                .await
                .ok()
                .and_then(|value| value.as_array().cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|pane| {
                    Some((
                        pane.get("paneId")?.as_str()?.to_owned(),
                        pane.get("sessionId")?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
    }

    fn switch_pane<'a>(&'a self, pane_id: &'a str, profile: &'a str) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            let params = json!({"pane_id": pane_id, "profile": profile, "queue": false});
            let context = rpc_context(&self.host.cx, self.store.clone());
            match handle_profile_rpc(
                "agent_profile.switch",
                params.as_object().unwrap(),
                &self.host,
                &context,
            )
            .await
            {
                Ok(result) => Restart::from_value(&result),
                Err(error) => Restart::refused(error.0),
            }
        })
    }
}

fn rpc_context(cx: &FamilyContext, store: Arc<SessionProfiles>) -> ProfileRpcContext {
    let clock = cx.clock.clone();
    ProfileRpcContext {
        store,
        now: Arc::new(move || clock.now()),
        home: std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default(),
        logins: LOGINS.clone(),
        usage: Some(USAGE.clone()),
        connection_id: None,
    }
}

/// The accounts' usage readings, one scheduler for the process.
pub(crate) static USAGE: std::sync::LazyLock<Arc<roamgate_accounts::UsagePoller>> =
    std::sync::LazyLock::new(|| {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        Arc::new(
            roamgate_accounts::UsagePoller::new(
                &roamgate_connections::agent_profiles::store::data_root_for(&home),
                roamgate_accounts::Endpoints::from_env(&|name| std::env::var(name).ok()),
                "agy",
            )
            .with_clauth(home.join(".clauth")),
        )
    });

/// The account sign-ins in progress, one set for the process.
static LOGINS: std::sync::LazyLock<Arc<roamgate_accounts::Logins>> =
    std::sync::LazyLock::new(|| {
        Arc::new(roamgate_accounts::Logins::new(
            roamgate_accounts::Endpoints::from_env(&|name| std::env::var(name).ok()),
            "agy",
        ))
    });

/// What the RPCs ask of Bun, by `profiles.host` reverse calls.
struct ReverseHost {
    cx: FamilyContext,
    connection_id: Option<String>,
    logger: Logger,
}

impl ReverseHost {
    fn new(cx: &FamilyContext, connection_id: Option<String>, logger: Logger) -> Self {
        Self {
            cx: cx.clone(),
            connection_id,
            logger,
        }
    }

    fn args(&self, op: &str, mut args: Value) -> Value {
        args["op"] = json!(op);
        if let Some(connection_id) = &self.connection_id {
            args["connection_id"] = json!(connection_id);
        }
        args
    }

    async fn op(&self, op: &str, args: Value) -> Result<Value, String> {
        self.cx
            .reverse("profiles.host", self.args(op, args))
            .await
            .map_err(|error| error.message)
    }

    async fn pane_op(&self, op: &str, pane_id: &str) -> Value {
        self.op(op, json!({ "pane_id": pane_id }))
            .await
            .unwrap_or(Value::Null)
    }
}

fn text_of(value: Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

impl ProfileRpcHost for ReverseHost {
    fn read_settings(&self) -> HostFuture<'_, Result<Value, String>> {
        Box::pin(self.op("settings", json!({})))
    }

    fn agent_get<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<Value>> {
        Box::pin(
            async move { Some(self.pane_op("agent_get", pane_id).await).filter(|v| !v.is_null()) },
        )
    }

    fn conversation_session<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async move { text_of(self.pane_op("conversation_session", pane_id).await) })
    }

    fn conversation_model<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async move { text_of(self.pane_op("conversation_model", pane_id).await) })
    }

    fn restart_process<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            match self
                .op("restart_process", json!({ "pane_id": pane_id }))
                .await
            {
                Ok(value) => Restart::from_value(&value),
                Err(error) => Restart::refused(error),
            }
        })
    }

    fn restart_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        session_id: Option<&'a str>,
    ) -> HostFuture<'a, Restart> {
        Box::pin(async move {
            let mut args = json!({ "pane_id": pane_id });
            if let Some(session_id) = session_id {
                args["session_id"] = json!(session_id);
            }
            match self.op("restart_terminal", args).await {
                Ok(value) => Restart::from_value(&value),
                Err(error) => Restart::refused(error),
            }
        })
    }

    fn transcript_tail<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>> {
        Box::pin(async move { text_of(self.pane_op("transcript_tail", pane_id).await) })
    }

    fn remote(&self) -> HostFuture<'_, bool> {
        // Unknown (an older host, no connection): taken as remote, so that
        // an account never runs where it may not be.
        Box::pin(async move {
            self.op("remote", json!({}))
                .await
                .map_or(true, |remote| remote != Value::Bool(false))
        })
    }

    fn typed_launch<'a>(
        &'a self,
        pane_id: &'a str,
        spec: LaunchSpec,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let value = self
                .op("typed_launch", json!({ "pane_id": pane_id, "spec": spec }))
                .await?;
            text_of(value).ok_or_else(|| "profiles.host: no launch text".to_owned())
        })
    }

    fn send_conversation<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.op(
                "send_conversation",
                json!({ "pane_id": pane_id, "text": text }),
            )
            .await
            .map(|_| ())
        })
    }

    fn prompt_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.op(
                "prompt_terminal",
                json!({ "pane_id": pane_id, "text": text }),
            )
            .await
            .map(|_| ())
        })
    }

    fn mod_usage<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<Value>> {
        Box::pin(
            async move { Some(self.pane_op("mod_usage", pane_id).await).filter(|v| !v.is_null()) },
        )
    }

    fn connection(&self) -> Option<String> {
        self.connection_id.clone()
    }

    fn sync_accounts(&self, request: Value) -> HostFuture<'_, Result<Value, String>> {
        Box::pin(async move {
            self.op("accounts_sync", json!({ "request": request }))
                .await
        })
    }

    /// The connection's own log line, as Bun's runtime writes it.
    fn log(&self, message: &str, fields: Value) {
        let args = self.args("log", json!({ "message": message, "fields": fields }));
        let cx = self.cx.clone();
        let logger = self.logger.clone();
        let message = message.to_owned();
        tokio::spawn(async move {
            if cx.reverse("profiles.host", args).await.is_err() {
                logger.info(&message, None);
            }
        });
    }
}

impl AgentProfilesFamily {
    fn running(&self) -> Option<Running> {
        self.running.lock().unwrap().clone()
    }
}

/// What the pane's account menu offers beyond accounts
/// (`agent_profile.get`'s `model_steps`): the chain's model steps the
/// session can take, Claude Code staying, each answered by another
/// provider's model through the proxy. `proxy`: the proxy serves Claude
/// (the steps need it); `conversation`: the session is a chat (a live
/// model switch); `on`: the step it is on.
async fn model_steps_view(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    host: &ReverseHost,
    pane_id: &str,
) -> Option<Value> {
    use roamgate_connections::agent_profiles::chain::chain_settings;
    use roamgate_connections::agent_profiles::rpc::pane_session_of;
    use roamgate_connections::agent_profiles::store::profile_for_session;
    let settings = cx
        .reverse("profiles.host", json!({"op": "settings"}))
        .await
        .ok()?;
    let chain = chain_settings(Some(&settings))?;
    let (session_id, conversation) = pane_session_of(host, pane_id).await?;
    let profile = profile_for_session(Some(&settings), Some(&session_id), Some(store));
    let proxy =
        roamgate_connections::agent_profiles::proxy::through_proxy(Some(&settings), &profile);
    let (on, steps) =
        model_step::session_steps(cx, &chain, store, &session_id, conversation, &profile).await;
    // The sign-in Codex's answers bill: the user's own Codex account.
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let bills = roamgate_connections::agent_profiles::own_account::own_profile(
        Some(&settings),
        &home,
        roamgate_accounts::AccountAgent::Codex,
    )
    .map(|own| {
        json!({
            "profile": roamgate_connections::agent_profiles::shared::profile_name(&own),
            "usage_key": roamgate_connections::agent_profiles::shared::usage_key(&own),
        })
    });
    Some(json!({
        "bills": bills,
        "proxy": proxy,
        "conversation": conversation,
        "chained": chain.steps,
        "on": on,
        "steps": steps
            .iter()
            .map(|(step, model)| model_step::step_view(step, model))
            .collect::<Vec<_>>(),
    }))
}

/// `agent_profile.model_step {pane_id, step}`: the menu's pick of a model
/// step for a chat (Claude Code stays, its model switched live, the
/// session pinned there), or, with `step` null, back to its account's
/// Claude model.
async fn model_step_rpc(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    host: &ReverseHost,
    logger: &Logger,
    connection_id: &str,
    params: &Value,
) -> Result<Value, RpcError> {
    use roamgate_connections::agent_profiles::chain::{SessionMove, chain_settings};
    use roamgate_connections::agent_profiles::model_step::is_model_step;
    use roamgate_connections::agent_profiles::rpc::pane_session_of;
    use roamgate_connections::agent_profiles::store::profile_for_session;
    let pane_id = params
        .get("pane_id")
        .and_then(Value::as_str)
        .filter(|pane| !pane.is_empty())
        .ok_or_else(|| RpcError::new("agent_profile.model_step needs a pane_id"))?;
    let step = params.get("step").and_then(Value::as_str);
    if step.is_some_and(|step| !is_model_step(step)) {
        return Err(RpcError::new("step is not a model step (model:<family>)"));
    }
    let refused = |reason: &str| Ok(json!({"ok": false, "reason": reason}));
    let settings = cx
        .reverse("profiles.host", json!({"op": "settings"}))
        .await
        .map_err(|error| RpcError::new(error.message))?;
    let Some(chain) = chain_settings(Some(&settings)) else {
        return refused("The account chain has no model steps");
    };
    let Some((session_id, conversation)) = pane_session_of(host, pane_id).await else {
        return refused("No session runs in this pane");
    };
    if !conversation {
        return refused("Only a chat can run another model");
    }
    let profile = profile_for_session(Some(&settings), Some(&session_id), Some(store));
    if step.is_some()
        && !roamgate_connections::agent_profiles::proxy::through_proxy(Some(&settings), &profile)
    {
        return refused("Other models need the proxy");
    }
    let session = live_session(
        cx,
        Some(&chain),
        &settings,
        store,
        (connection_id, pane_id, &session_id),
        conversation,
        &profile,
    )
    .await;
    if step.is_none() && session.step.is_none() {
        return Ok(json!({"ok": true, "session_id": session_id, "step": null}));
    }
    let account = session.profile.clone();
    let movement = SessionMove {
        to: step.map_or_else(|| account.clone(), str::to_owned),
        to_agent: "claude".into(),
        cross_agent: false,
        crossing: None,
        returning: None,
        session,
    };
    let why = if step.is_some() {
        "picked in the account menu"
    } else {
        "back to Claude from the account menu"
    };
    match move_session(cx, store, logger, &movement, why).await {
        Ok(()) => {
            if step.is_some() {
                store.set_pinned(&session_id, &account, true);
            }
            Ok(json!({"ok": true, "session_id": session_id, "step": step}))
        }
        Err(reason) => refused(&reason),
    }
}

/// Off its model step first when the user picks an account for a session
/// on one: its Claude model given back, then the account switch.
async fn leave_step_for_switch(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    host: &ReverseHost,
    logger: &Logger,
    connection_id: &str,
    params: &Map<String, Value>,
) {
    let Some(pane_id) = params.get("pane_id").and_then(Value::as_str) else {
        return;
    };
    if params.get("cancel") == Some(&Value::Bool(true)) {
        return;
    }
    let Some((session_id, true)) =
        roamgate_connections::agent_profiles::rpc::pane_session_of(host, pane_id).await
    else {
        return;
    };
    if model_step::stepped_at(&session_id).is_none() {
        return;
    }
    let _ = model_step_rpc(
        cx,
        store,
        host,
        logger,
        connection_id,
        &json!({"pane_id": pane_id, "step": null}),
    )
    .await;
}

fn not_owner() -> RpcError {
    RpcError::with_code("the agent_profiles family is not served here", "not_owner")
}

/// Applies a change Bun's store made (`internal.agent_profiles.store`).
fn apply(store: &SessionProfiles, params: &Value) -> Result<(), RpcError> {
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    let session_id = text("session_id")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| RpcError::new("agent_profiles.store needs a session_id"))?;
    match text("op") {
        Some("set") => {
            let back = params.get("back").and_then(|back| {
                Some((back.get("at")?.as_f64()? as i64, back.get("to")?.as_str()?))
            });
            store.set(session_id, text("profile"), back, text("model"));
        }
        Some("choose_model") => store.choose_model(session_id, text("model"), text("resolved")),
        Some("settle_model") => store.settle_model(session_id),
        other => {
            return Err(RpcError::new(format!(
                "agent_profiles.store: unknown op {}",
                other.unwrap_or("")
            )));
        }
    }
    Ok(())
}

impl CoreFamily for AgentProfilesFamily {
    fn name(&self) -> &'static str {
        FAMILY
    }

    fn call(&self, cx: &FamilyContext, call: IncomingCall) -> PeerFuture<Result<Value, RpcError>> {
        let running = self.running();
        let cx = cx.clone();
        Box::pin(async move {
            let running = running.ok_or_else(not_owner)?;
            if let Some(action) = call.method.strip_prefix("agent_profile.import.") {
                return import_rpc(&cx, action, &call.params).await;
            }
            if call.method == "agent_profile.account.own" {
                let reply = own_rpc(&cx, &call.params).await;
                if reply.is_ok() {
                    session_accounts_due(&cx, &running.store).await;
                }
                return reply;
            }
            if call.method == "agent_profile.account.current" {
                return Ok(session_accounts(&cx, &running.store).await);
            }
            if call.method == "internal.agent_profiles.chain_switch" {
                let result = chain_switch(&cx, &running.store, &running.logger, &call.params).await;
                running.notifier.flush().await;
                return Ok(result);
            }
            if call.method == "internal.agent_profiles.store" {
                apply(&running.store, &call.params)?;
                running.notifier.flush().await;
                return Ok(json!({ "ok": true }));
            }
            let empty = Map::new();
            let params = call.params.as_object().unwrap_or(&empty);
            let host =
                ReverseHost::new(&cx, call.ctx.connection_id.clone(), running.logger.clone());
            let connection_id = call.ctx.connection_id.clone().unwrap_or_default();
            if call.method == "agent_profile.model_step" {
                let reply = model_step_rpc(
                    &cx,
                    &running.store,
                    &host,
                    &running.logger,
                    &connection_id,
                    &call.params,
                )
                .await;
                running.notifier.flush().await;
                return reply;
            }
            if call.method == "agent_profile.switch" {
                leave_step_for_switch(
                    &cx,
                    &running.store,
                    &host,
                    &running.logger,
                    &connection_id,
                    params,
                )
                .await;
            }
            let mut context = rpc_context(&cx, running.store.clone());
            context.connection_id = call.ctx.connection_id.clone();
            let mut result = handle_profile_rpc(&call.method, params, &host, &context).await;
            if call.method == "agent_profile.get"
                && let Ok(Value::Object(reply)) = &mut result
                && let Some(pane_id) = params.get("pane_id").and_then(Value::as_str)
                && let Some(view) = model_steps_view(&cx, &running.store, &host, pane_id).await
            {
                reply.insert("model_steps".into(), view);
            }
            // The front's store hears each write before the answer goes out.
            running.notifier.flush().await;
            // As Bun's `<method>-error` reply: the message alone.
            result.map_err(|error| RpcError::new(error.0))
        })
    }

    fn owned(&self, cx: &FamilyContext, owned: bool) {
        let mut running = self.running.lock().unwrap();
        if let Some(previous) = running.take() {
            for task in previous.tasks.iter() {
                task.abort();
            }
        }
        if owned {
            // The file as Bun left it, read with the first call.
            *running = Some(running_store(cx));
        }
    }
}
