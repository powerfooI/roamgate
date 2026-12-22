//! server/src/profiles/rpc.ts: `agent_profile.get` (the pane session's
//! profile, the others, the usage limit it stopped on and the model it
//! runs), `agent_profile.switch` (runs the session with another profile
//! now: same session, resumed), `agent_profile.launch` (what to type to
//! start a new session with a profile), `agent_profile.retry` (goes on
//! after a usage limit), and the return to the default profile once a
//! limit reset.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};

use fancy_regex::Regex;
use serde_json::{Map, Value, json};

use super::shared::{
    ModelChoice, all_profiles, chosen_model_answered, is_plain_profile, latest_session_answer,
    latest_session_model, latest_transcript_model, latest_usage_limit, profile_agent,
    profile_model_label, profile_name, profile_named, switch_model,
};
use super::shared::{is_launch_profile, launch_profile_named, profile_account_id};
use super::store::{
    LaunchSpec, NowMs, SessionProfiles, account_dir_of, default_launch_profile, launch_of,
    profile_command, profile_for_session, profiles_list, profiles_of, session_choices, with_launch,
};
use roamgate_base::log::iso_millis;

/// A future borrowing its host.
pub type HostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A restart's outcome: Ok, or why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    pub ok: bool,
    pub reason: Option<String>,
    /// Refused only while the session's background tasks run
    /// (`"background"`): a user's switch then waits for them (queued).
    pub waits: Option<String>,
}

impl Restart {
    pub fn ok() -> Self {
        Self {
            ok: true,
            reason: None,
            waits: None,
        }
    }

    pub fn refused(reason: impl Into<String>) -> Self {
        Self {
            ok: false,
            reason: Some(reason.into()),
            waits: None,
        }
    }

    /// From Bun's `{ok, reason?}`.
    pub fn from_value(value: &Value) -> Self {
        Self {
            ok: value.get("ok").and_then(Value::as_bool).unwrap_or(false),
            reason: value
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_owned),
            waits: value
                .get("waits")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
}

/// What the session RPCs need of a connection (`ProfileRpcDeps`).
pub trait ProfileRpcHost: Send + Sync {
    /// settings.json as the server holds it (`GuiSettings`).
    fn read_settings(&self) -> HostFuture<'_, Result<Value, String>>;
    /// Herdr's agent in the pane (agent.get, the Claude mod's word laid
    /// over it), or None.
    fn agent_get<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<Value>>;
    /// The session conversation mode owns in the pane, if it does.
    fn conversation_session<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>>;
    /// The model conversation mode's running agent last named, if any.
    fn conversation_model<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>>;
    fn restart_process<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Restart>;
    fn restart_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        session_id: Option<&'a str>,
    ) -> HostFuture<'a, Restart>;
    /// The end of the pane session's transcript, or None.
    fn transcript_tail<'a>(&'a self, pane_id: &'a str) -> HostFuture<'a, Option<String>>;
    /// What to type into the pane to start `spec` (a one-use token).
    fn typed_launch<'a>(
        &'a self,
        pane_id: &'a str,
        spec: LaunchSpec,
    ) -> HostFuture<'a, Result<String, String>>;
    /// Sends a message to the session: conversation mode's queue.
    fn send_conversation<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>>;
    /// A prompt for the terminal's Claude (its Claude mod, else typed once
    /// idle).
    fn prompt_terminal<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> HostFuture<'a, Result<(), String>>;
    /// What the pane's live Claude mod last said of usage, if it runs one.
    fn mod_usage<'a>(&'a self, _pane_id: &'a str) -> HostFuture<'a, Option<Value>> {
        Box::pin(async { None })
    }
    fn log(&self, _message: &str, _fields: Value) {}
    /// Whether the connection is another machine (SSH): an account starts
    /// a session there in the directory the home gives it there
    /// ([`super::machines`]).
    fn remote(&self) -> HostFuture<'_, bool> {
        Box::pin(async { false })
    }
    /// The connection's id, when known.
    fn connection(&self) -> Option<String> {
        None
    }
    /// The home's account work on the connection's machine
    /// (roamgate_accounts::machine's request): its reply.
    fn sync_accounts(&self, _request: Value) -> HostFuture<'_, Result<Value, String>> {
        Box::pin(async { Err("this connection's machine cannot take accounts".to_owned()) })
    }
}

/// What the RPCs keep: the session choices, the clock, the home secret
/// files are read from.
#[derive(Clone)]
pub struct ProfileRpcContext {
    pub store: Arc<SessionProfiles>,
    pub now: NowMs,
    pub home: PathBuf,
    /// The account sign-ins in progress.
    pub logins: Arc<roamgate_accounts::Logins>,
    /// The accounts' usage readings.
    pub usage: Option<Arc<roamgate_accounts::UsagePoller>>,
    /// The connection the call came on, when known.
    pub connection_id: Option<String>,
}

/// An RPC refused with a message (`ProfileRpcError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRpcError(pub String);

impl std::fmt::Display for ProfileRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProfileRpcError {}

/// What a retry sends: Claude Code's own word for going on.
pub const RETRY_TEXT: &str = "continue";

/// The methods of the family.
pub const PROFILE_RPC_METHODS: &[&str] = &[
    "agent_profile.get",
    "agent_profile.switch",
    "agent_profile.launch",
    "agent_profile.retry",
    "agent_profile.pin",
    "agent_profile.model_step",
    "agent_profile.account.login.start",
    "agent_profile.account.login.complete",
    "agent_profile.account.logout",
    "agent_profile.account.usage",
    "agent_profile.account.sessions",
    "agent_profile.account.switches",
    "agent_profile.account.current",
    "agent_profile.account.own",
    "agent_profile.import.scan",
    "agent_profile.import.apply",
    "agent_profile.import.take_over",
    "agent_profile.import.take_over_all",
];

/// A refusal said of the agent, not of its program; commands stay.
pub fn agent_neutral(reason: &str) -> String {
    static POSSESSIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bClaude's\b").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bClaude\b(?! Code)").unwrap());
    let text = POSSESSIVE.replace_all(reason, "the agent's");
    let text = NAME.replace_all(&text, "the agent").into_owned();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn session_of(agent: &Value) -> Option<String> {
    let session = agent.get("agent_session")?.as_object()?;
    (session.get("kind").and_then(Value::as_str) == Some("id"))
        .then(|| {
            session
                .get("value")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .flatten()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Conversation,
    Terminal,
}

impl Owner {
    fn as_str(self) -> &'static str {
        match self {
            Owner::Conversation => "conversation",
            Owner::Terminal => "terminal",
        }
    }
}

struct PaneSession {
    session_id: String,
    owner: Owner,
    status: String,
}

/// The pane's Claude session and who runs it; None when none.
async fn pane_session(host: &dyn ProfileRpcHost, pane_id: &str) -> Option<PaneSession> {
    if let Some(owned) = host.conversation_session(pane_id).await {
        return Some(PaneSession {
            session_id: owned,
            owner: Owner::Conversation,
            status: String::new(),
        });
    }
    let agent = host.agent_get(pane_id).await?;
    if agent.get("agent").and_then(Value::as_str) != Some("claude") {
        return None;
    }
    Some(PaneSession {
        session_id: session_of(&agent)?,
        owner: Owner::Terminal,
        status: agent
            .get("agent_status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

/// The session in a pane and whether conversation mode runs it: None when
/// none runs (a terminal's agent other than Claude included).
pub async fn pane_session_of(host: &dyn ProfileRpcHost, pane_id: &str) -> Option<(String, bool)> {
    pane_session(host, pane_id)
        .await
        .map(|pane| (pane.session_id, pane.owner == Owner::Conversation))
}

/// The model a Claude session runs now, the surest first.
pub fn running_model(
    live: Option<&str>,
    chosen: Option<&str>,
    transcript_tail: Option<&str>,
    profile_model: Option<&Value>,
) -> Option<String> {
    let some = |text: Option<&str>| text.filter(|text| !text.is_empty()).map(str::to_owned);
    some(live)
        .or_else(|| some(chosen))
        .or_else(|| {
            transcript_tail
                .filter(|tail| !tail.is_empty())
                .and_then(|tail| latest_session_model(tail, |_| true))
        })
        .or_else(|| {
            profile_model
                .and_then(Value::as_str)
                .map(roamgate_base::settings::js_trim)
                .filter(|model| !model.is_empty())
                .map(str::to_owned)
        })
}

fn text_of<'a>(choice: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    choice.get(key).and_then(Value::as_str)
}

fn err(message: impl Into<String>) -> ProfileRpcError {
    ProfileRpcError(message.into())
}

/// One `agent_profile.*` call.
pub async fn handle_profile_rpc(
    method: &str,
    params: &Map<String, Value>,
    host: &dyn ProfileRpcHost,
    context: &ProfileRpcContext,
) -> Result<Value, ProfileRpcError> {
    // Fast read-only account queries: neither depends on settings.json, so
    // answer without a reverse settings read.
    if method == "agent_profile.account.switches" {
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .min(200) as usize;
        let data_root = super::store::data_root_for(&context.home);
        let entries = tokio::task::spawn_blocking(move || {
            roamgate_accounts::sessions::SwitchLog::new(&data_root).recent(limit)
        })
        .await
        .unwrap_or_default();
        return Ok(json!({ "switches": entries }));
    }
    if method == "agent_profile.account.usage" {
        let accounts = context
            .usage
            .as_ref()
            .map(|usage| usage.snapshot())
            .unwrap_or_default();
        return Ok(json!({ "accounts": accounts }));
    }
    let now = || (context.now)();
    let store = &context.store;
    let settings = host.read_settings().await.map_err(err)?;
    let profiles = profiles_of(Some(&settings));
    let list = profiles_list(&profiles);
    let offered = all_profiles(&list);
    let default_name = profile_named(&list, profiles.get("default").and_then(Value::as_str))
        .map(|profile| profile_name(&profile).to_owned())
        .unwrap_or_else(|| profile_name(&offered[0]).to_owned());
    // What a session without a choice runs with: never an account, the
    // default launch profile.
    let session_default =
        profile_name(&profile_for_session(Some(&settings), None, None)).to_owned();
    let default_launch = default_launch_profile(Some(&settings));
    let default_launch_name = profile_name(&default_launch).to_owned();
    if let Some(action) = method.strip_prefix("agent_profile.account.") {
        return account_rpc(action, params, &list, context).await;
    }
    let listed: Vec<Value> = offered
        .iter()
        .map(|profile| {
            let mut entry = json!({
                "name": profile_name(profile),
                "agent": profile_agent(profile),
                "label": profile_model_label(profile),
                "default": profile_name(profile) == default_name,
                // How it starts (a launch profile), or whose sign-in it
                // runs on (an account).
                "kind": if is_launch_profile(profile) { "launch" } else { "account" },
            });
            if is_launch_profile(profile) && profile_name(profile) == default_launch_name {
                entry["default_launch"] = json!(true);
            }
            if let Some((agent, dir)) = account_dir_of(profile, &context.home) {
                entry["account"] = json!({
                    "id": profile_account_id(profile),
                    "auth": roamgate_accounts::auth_state(agent, &dir).as_str(),
                });
            }
            entry
        })
        .collect();
    let pane_id = match params.get("pane_id") {
        Some(Value::String(pane_id)) if !pane_id.is_empty() => pane_id.clone(),
        _ => return Err(err("pane_id is required")),
    };

    if method == "agent_profile.launch" {
        let asked = match params.get("profile") {
            Some(Value::String(profile)) => Some(profile.clone()),
            _ => None,
        };
        let launch = match params.get("launch") {
            Some(Value::String(launch)) => Some(
                launch_profile_named(&list, launch)
                    .and_then(|name| profile_named(&list, Some(&name)))
                    .ok_or_else(|| err(format!("No launch profile is named {launch}")))?,
            ),
            _ => None,
        };
        let wanted = asked.clone().unwrap_or_else(|| default_name.clone());
        let named = profile_named(&list, Some(&wanted))
            .ok_or_else(|| err(format!("No profile is named {wanted}")))?;
        // An account runs through the launch profile asked for, else the
        // default one; a launch profile asked for alone runs on the user's
        // own sign-in.
        let mut profile = if is_launch_profile(&named) {
            match (&asked, launch) {
                (None, Some(launch)) => launch,
                (None, None) => default_launch.clone(),
                (Some(_), _) => named,
            }
        } else {
            with_launch(&named, &launch.unwrap_or_else(|| default_launch.clone()))
        };
        // On another machine, the account is given there first.
        let mut on_host = None;
        if profile_account_id(&profile).is_some() && host.remote().await {
            match super::machines::command_on_host(host, &profile, &context.home, now()).await {
                Ok(command) => on_host = Some(command),
                Err(error) if asked.is_none() => {
                    host.log(
                        "the default account is not given to this connection's machine: own configuration",
                        json!({"profile": wanted, "error": error}),
                    );
                    profile = profile_for_session(Some(&settings), None, None);
                }
                Err(error) => {
                    return Err(err(format!(
                        "{wanted} cannot start a session there: {error}"
                    )));
                }
            }
        }
        if is_plain_profile(&profile) {
            return Ok(json!({"text": null, "profile": profile_name(&profile)}));
        }
        let command = match on_host {
            Some(command) => command,
            None => profile_command(&profile, &context.home).map_err(err)?,
        };
        let typed = host
            .typed_launch(
                &pane_id,
                LaunchSpec {
                    // maki's model is a flag of its command line.
                    argv: std::iter::once(command.program.clone())
                        .chain(
                            command
                                .model
                                .iter()
                                .flat_map(|model| ["--model".to_owned(), model.clone()]),
                        )
                        .collect(),
                    env: command.env.clone(),
                    unset: command.unset.clone(),
                    agent: command.agent.clone(),
                    terminal: false,
                },
            )
            .await
            .map_err(err)?;
        return Ok(json!({
            "text": roamgate_base::settings::js_trim(&typed),
            "profile": profile_name(&profile),
        }));
    }

    let pane = pane_session(host, &pane_id).await;
    if method == "agent_profile.get" {
        let tail = host.transcript_tail(&pane_id).await;
        let Some(pane) = pane else {
            // Another agent (Pi, Codex): the model its transcript names.
            let model = tail.as_deref().and_then(latest_transcript_model);
            let mut result = Map::new();
            result.insert("session_id".into(), Value::Null);
            result.insert("profiles".into(), Value::Array(listed));
            result.insert("default".into(), json!(default_name));
            result.insert("default_launch".into(), json!(default_launch_name));
            if let Some(model) = model {
                result.insert("model".into(), json!(model));
            }
            return Ok(Value::Object(result));
        };
        let profile = profile_for_session(Some(&settings), Some(&pane.session_id), Some(store));
        super::account_usage::record_session_in(
            &context.home,
            &pane.session_id,
            &profile,
            context
                .connection_id
                .as_deref()
                .map(|connection| (connection, pane_id.as_str())),
            now(),
        );
        let mut limit = Value::Null;
        if params.get("limit") != Some(&Value::Bool(false)) {
            limit = tail
                .as_deref()
                .filter(|tail| !tail.is_empty())
                .and_then(|tail| latest_usage_limit(tail, now()))
                .unwrap_or(Value::Null);
            // Started with a model of its own: once it answered with it,
            // Claude Code resumes on that by itself.
            if let Some(chosen) = store.get(Some(&pane.session_id))
                && let Some(model) = text_of(&chosen, "model").filter(|model| !model.is_empty())
                && let Some(answer) = tail
                    .as_deref()
                    .filter(|tail| !tail.is_empty())
                    .and_then(|tail| latest_session_answer(tail, |_| true))
            {
                let choice = ModelChoice {
                    model: model.to_owned(),
                    resolved: text_of(&chosen, "model_resolved")
                        .filter(|resolved| !resolved.is_empty())
                        .map(str::to_owned),
                    at: text_of(&chosen, "model_at")
                        .or_else(|| text_of(&chosen, "at"))
                        .unwrap_or("")
                        .to_owned(),
                };
                if chosen_model_answered(&answer, &choice, &profile) {
                    store.settle_model(&pane.session_id);
                }
            }
        }
        let choice = store.get(Some(&pane.session_id));
        let usage = host.mod_usage(&pane_id).await;
        let live = match pane.owner {
            Owner::Conversation => host.conversation_model(&pane_id).await,
            // A terminal's Claude mod: the model its status line shows.
            Owner::Terminal => usage
                .as_ref()
                .and_then(|usage| usage.get("model"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        };
        let chosen = choice.as_ref().and_then(|choice| {
            text_of(choice, "model")
                .filter(|model| !model.is_empty())
                .map(|model| {
                    text_of(choice, "model_resolved")
                        .filter(|resolved| !resolved.is_empty())
                        .unwrap_or(model)
                        .to_owned()
                })
        });
        let model = running_model(
            live.as_deref(),
            chosen.as_deref(),
            tail.as_deref(),
            profile
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_MODEL")),
        );
        let mut result = Map::new();
        result.insert("session_id".into(), json!(pane.session_id));
        result.insert("owner".into(), json!(pane.owner.as_str()));
        result.insert("profile".into(), json!(profile_name(&profile)));
        // Its two choices: the account (null: the user's own sign-in,
        // which the chain moves) and the launch profile.
        result.insert(
            "account".into(),
            if is_launch_profile(&profile) {
                Value::Null
            } else {
                json!(profile_name(&profile))
            },
        );
        result.insert(
            "launch".into(),
            json!(if is_launch_profile(&profile) {
                profile_name(&profile)
            } else {
                launch_of(&profile).unwrap_or(super::shared::BUILTIN_PROFILE_NAME)
            }),
        );
        result.insert("pinned".into(), json!(store.pinned(&pane.session_id)));
        // A switch waiting for the session's background tasks to end.
        if let Some(queued) = store.queued(&pane.session_id) {
            result.insert(
                "queued".into(),
                json!({
                    "profile": queued.get("profile").cloned().unwrap_or(Value::Null),
                    "account": queued.get("account").cloned().unwrap_or(Value::Null),
                    "at": queued.get("at").cloned().unwrap_or(Value::Null),
                    "waits": "background",
                }),
            );
        }
        result.insert("label".into(), json!(profile_model_label(&profile)));
        if let Some(model) = model {
            result.insert("model".into(), json!(model));
        }
        result.insert("default".into(), json!(default_name));
        result.insert("default_launch".into(), json!(default_launch_name));
        result.insert("profiles".into(), Value::Array(listed));
        result.insert("limit".into(), limit);
        // Exact context and plan usage, from the session's Claude mod.
        if let Some(usage) = usage.filter(|usage| !usage.is_null()) {
            result.insert("usage".into(), usage);
        }
        if let Some(choice) = &choice
            && choice
                .get("return_at")
                .is_some_and(|at| at.as_f64().is_some_and(|at| at != 0.0))
            && profiles.get("return_after_reset") == Some(&Value::Bool(true))
        {
            result.insert("returns_at".into(), choice["return_at"].clone());
            result.insert(
                "returns_to".into(),
                choice.get("return_to").cloned().unwrap_or(Value::Null),
            );
        }
        // A conversation that moved to another agent (AGY, maki, Codex)
        // keeps the pane and its Claude session id, but the Claude choice
        // the store keeps for that id is not what runs: say the agent that
        // does, never a Claude launch profile or its account.
        if pane.owner == Owner::Conversation
            && let Some(running) = host
                .agent_get(&pane_id)
                .await
                .as_ref()
                .and_then(|agent| agent.get("agent"))
                .and_then(Value::as_str)
                .filter(|agent| !agent.is_empty() && *agent != "claude")
                .map(str::to_owned)
        {
            // Its profile: the agent's own (no account of its own), else
            // the first of that agent.
            let of_agent = |each: &&Value| profile_agent(each) == running;
            let own = list
                .iter()
                .filter(of_agent)
                .find(|each| each.get("account").is_none())
                .or_else(|| list.iter().find(of_agent))
                .map(|each| profile_name(each).to_owned());
            result.insert("agent".into(), json!(running));
            result.insert("profile".into(), json!(own.unwrap_or(running)));
            result.insert("account".into(), Value::Null);
            for key in ["launch", "label", "usage", "returns_at", "returns_to"] {
                result.remove(key);
            }
            match host.conversation_model(&pane_id).await {
                Some(model) => result.insert("model".into(), json!(model)),
                None => result.remove("model"),
            };
        }
        return Ok(Value::Object(result));
    }

    if method == "agent_profile.pin" {
        // Pinned: the account chain leaves the session on its profile.
        let pane = pane.ok_or_else(|| err("No agent session runs in this pane"))?;
        let pinned = params.get("pinned") != Some(&Value::Bool(false));
        let profile = profile_for_session(Some(&settings), Some(&pane.session_id), Some(store));
        store.set_pinned(&pane.session_id, profile_name(&profile), pinned);
        host.log(
            if pinned {
                "session pinned"
            } else {
                "session unpinned"
            },
            json!({"pane": pane_id, "session": pane.session_id, "profile": profile_name(&profile)}),
        );
        return Ok(json!({
            "ok": true,
            "session_id": pane.session_id,
            "profile": profile_name(&profile),
            "pinned": pinned,
        }));
    }

    if method == "agent_profile.retry" {
        // After a usage limit (or a change of account): the same profile
        // tries again, as typing "continue" would.
        let pane = pane.ok_or_else(|| err("No agent session runs in this pane"))?;
        if pane.owner == Owner::Conversation {
            host.send_conversation(&pane_id, RETRY_TEXT)
                .await
                .map_err(err)?;
        } else {
            if !pane.status.is_empty() && pane.status != "idle" && pane.status != "done" {
                return Ok(json!({"ok": false, "reason": "The agent is not idle in the terminal"}));
            }
            host.prompt_terminal(&pane_id, RETRY_TEXT)
                .await
                .map_err(err)?;
        }
        host.log(
            "session retried after a usage limit",
            json!({"pane": pane_id, "session": pane.session_id, "owner": pane.owner.as_str()}),
        );
        return Ok(json!({"ok": true, "at": now()}));
    }

    if method == "agent_profile.switch" {
        let pane = pane.ok_or_else(|| err("No agent session runs in this pane"))?;
        if let Some(Value::String(asked)) = params.get("session_id")
            && *asked != pane.session_id
        {
            return Err(err("The pane now runs another session"));
        }
        // Cancel drops the switch queued for this session, nothing else.
        if params.get("cancel") == Some(&Value::Bool(true)) {
            let had = store.queued(&pane.session_id).is_some();
            store.set_queued(&pane.session_id, None);
            if had {
                host.log(
                    "queued account switch cancelled",
                    json!({"pane": pane_id, "session": pane.session_id}),
                );
            }
            return Ok(json!({"ok": true, "cancelled": had}));
        }
        // What the session runs on next: `profile` (an account keeps the
        // session's launch profile; a launch profile alone runs on the
        // user's own sign-in), `account` (null: the user's own sign-in)
        // and `launch` change one choice each.
        let (mut account, mut launch) =
            session_choices(Some(&settings), Some(&pane.session_id), Some(store));
        let (was_account, was_launch) = (account.clone(), launch.clone());
        let mut asked_any = false;
        if let Some(Value::String(wanted)) = params.get("profile") {
            asked_any = true;
            let named = profile_named(&list, Some(wanted))
                .ok_or_else(|| err(format!("No profile is named {wanted}")))?;
            if is_launch_profile(&named) {
                account = None;
                launch = Some(named);
            } else {
                account = Some(named);
            }
        }
        match params.get("account") {
            Some(Value::Null) => {
                asked_any = true;
                account = None;
            }
            Some(Value::String(wanted)) => {
                asked_any = true;
                account = Some(
                    profile_named(&list, Some(wanted))
                        .filter(|named| !is_launch_profile(named))
                        .ok_or_else(|| err(format!("No account is named {wanted}")))?,
                );
            }
            _ => {}
        }
        if let Some(Value::String(wanted)) = params.get("launch") {
            asked_any = true;
            launch = Some(
                launch_profile_named(&list, wanted)
                    .and_then(|name| profile_named(&list, Some(&name)))
                    .ok_or_else(|| err(format!("No launch profile is named {wanted}")))?,
            );
        }
        if !asked_any {
            return Err(err("No profile is named "));
        }
        let launch_name = launch
            .as_ref()
            .map(|launch| profile_name(launch).to_owned())
            .filter(|name| *name != default_launch_name);
        let through = launch.unwrap_or_else(|| default_launch.clone());
        let profile = match &account {
            Some(account) => with_launch(account, &through),
            None => through,
        };
        let name = profile_name(&profile).to_owned();
        let account_name = account
            .as_ref()
            .map(|account| profile_name(account).to_owned());
        // A secret that cannot be read, or an account not ready to start
        // (or that another machine cannot take), refuses here, before
        // Claude exits. On another machine, the account is given there.
        if profile_account_id(&profile).is_some() && host.remote().await {
            super::machines::command_on_host(host, &profile, &context.home, now())
                .await
                .map_err(|error| err(format!("{name} cannot run a session there: {error}")))?;
        } else {
            profile_command(&profile, &context.home).map_err(err)?;
        }
        let previous = store.get(Some(&pane.session_id));
        let resets_at = params
            .get("resets_at")
            .and_then(Value::as_f64)
            .filter(|at| *at > now() as f64)
            .map(|at| at as i64);
        let back = resets_at
            .filter(|_| name != session_default)
            .map(|at| (at, session_default.clone()));
        // Claude Code resumes a session on the model it last answered
        // with: one this profile's endpoint lacks is replaced.
        let tail = host.transcript_tail(&pane_id).await;
        let model = switch_model(tail.as_deref(), &profile);
        store.set(
            &pane.session_id,
            account_name.as_deref(),
            back.as_ref().map(|(at, to)| (*at, to.as_str())),
            model.as_deref(),
        );
        store.set_launch(&pane.session_id, launch_name.as_deref());
        // Another account through the same launch profile: the running
        // Claude is moved onto it in place (roamgate_accounts::session_dir),
        // no restart; anything else restarts it.
        let was = was_account
            .as_ref()
            .map(|was| with_launch(was, was_launch.as_ref().unwrap_or(&default_launch)));
        let swapped = match (&pane.owner, &was) {
            (Owner::Conversation, Some(was)) => {
                let swap = live_swap(host, was, &profile, &pane.session_id, context).await;
                if let Err(why) = &swap {
                    host.log(
                        "account switch restarts the session",
                        json!({"pane": pane_id, "session": pane.session_id, "why": why}),
                    );
                }
                swap.is_ok()
            }
            _ => false,
        };
        let result = match pane.owner {
            _ if swapped => Restart::ok(),
            Owner::Conversation => host.restart_process(&pane_id).await,
            Owner::Terminal => {
                host.restart_terminal(&pane_id, Some(&pane.session_id))
                    .await
            }
        };
        if !result.ok {
            // Nothing changed: the session keeps what it ran with.
            let previous_profile = previous
                .as_ref()
                .and_then(|choice| text_of(choice, "profile"));
            let previous_back = previous.as_ref().and_then(|choice| {
                let at = choice.get("return_at")?.as_f64()? as i64;
                let to = text_of(choice, "return_to").filter(|to| !to.is_empty())?;
                Some((at, to))
            });
            store.set(
                &pane.session_id,
                previous_profile,
                previous_back,
                previous
                    .as_ref()
                    .and_then(|choice| text_of(choice, "model")),
            );
            store.set_launch(
                &pane.session_id,
                previous
                    .as_ref()
                    .and_then(|choice| text_of(choice, "launch")),
            );
            let reason =
                agent_neutral(result.reason.as_deref().unwrap_or("The switch was refused"));
            // Only the session's background tasks stand in the way of the
            // restart: the user's switch waits for them (applied by
            // `apply_queued` once they end); the chain's own moves
            // (`queue: false`) keep retrying on their own.
            let waits_background = result.waits.as_deref() == Some("background");
            if waits_background
                && params.get("queue") != Some(&Value::Bool(false))
                && matches!(pane.owner, Owner::Conversation)
            {
                let mut asked = Map::new();
                for key in ["profile", "account", "launch", "pin", "resets_at"] {
                    if let Some(value) = params.get(key) {
                        asked.insert(key.into(), value.clone());
                    }
                }
                let mut queued = Map::new();
                queued.insert("pane_id".into(), json!(pane_id));
                if let Some(connection) = &context.connection_id {
                    queued.insert("connection_id".into(), json!(connection));
                }
                queued.insert("params".into(), Value::Object(asked));
                queued.insert("profile".into(), json!(name));
                queued.insert("account".into(), json!(account_name));
                queued.insert("at".into(), json!(now()));
                store.set_queued(&pane.session_id, Some(queued));
                host.log(
                    "account switch queued until background tasks end",
                    json!({"pane": pane_id, "session": pane.session_id, "profile": name}),
                );
                return Ok(json!({
                    "ok": true,
                    "queued": true,
                    "waits": "background",
                    "session_id": pane.session_id,
                    "profile": name,
                    "account": account_name,
                    "reason": format!("Switch to {name} waits for background tasks"),
                }));
            }
            let mut refused = json!({"ok": false, "reason": reason});
            if waits_background {
                refused["waits"] = json!("background");
            }
            return Ok(refused);
        }
        let mut fields = json!({
            "pane": pane_id,
            "session": pane.session_id,
            "profile": name,
            "owner": pane.owner.as_str(),
        });
        if let Some((at, _)) = &back {
            fields["returns_at"] = json!(iso_millis(*at));
        }
        host.log("session switched profile", fields);
        // "Move to": the user's move pins it there.
        if params.get("pin") == Some(&Value::Bool(true)) {
            store.set_pinned(&pane.session_id, &name, true);
        }
        return Ok(json!({
            "ok": true,
            "session_id": pane.session_id,
            "profile": name,
            "account": account_name,
            "launch": launch_of(&profile).unwrap_or(if account_name.is_some() {
                super::shared::BUILTIN_PROFILE_NAME
            } else {
                name.as_str()
            }),
            "label": profile_model_label(&profile),
        }));
    }
    Err(err(format!("unknown method {method}")))
}

/// Moves a running Claude session from the account profile `was` onto
/// `next` in place, as clauth's session swap does: only between two Claude
/// accounts started the same way (the same program and environment but for
/// the account's directory), and only for a session that runs on its own
/// session directory on its machine: here, or another machine's node
/// (roamgate_accounts::machine's `swaps`). Err says why it restarts
/// instead.
async fn live_swap(
    host: &dyn ProfileRpcHost,
    was: &Value,
    next: &Value,
    session_id: &str,
    context: &ProfileRpcContext,
) -> Result<(), String> {
    use roamgate_accounts::{AccountAgent, keychain::Keychain, session_dir};
    let home = context.home.as_path();
    let (Some((AccountAgent::Claude, was_dir)), Some((AccountAgent::Claude, next_dir))) =
        (account_dir_of(was, home), account_dir_of(next, home))
    else {
        return Err("not between two Claude accounts".into());
    };
    if was_dir == next_dir {
        return Err("the same account".into());
    }
    let start_of = |profile: &Value| {
        profile_command(profile, home).map(|mut command| {
            command.env.shift_remove("CLAUDE_CONFIG_DIR");
            (command.program, command.env, command.unset, command.model)
        })
    };
    if start_of(was)? != start_of(next)? {
        return Err("the accounts start differently".into());
    }
    if !host.remote().await {
        // It may wait for Claude Code's refresh in progress: off the
        // runtime's workers.
        let keychain = Keychain::of_env(&|name| std::env::var(name).ok());
        let session_id = session_id.to_owned();
        return tokio::task::spawn_blocking(move || {
            session_dir::switch(&session_id, &was_dir, &next_dir, keychain.as_ref())
        })
        .await
        .unwrap_or_else(|error| Err(error.to_string()));
    }
    let id = |dir: &std::path::Path| {
        dir.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let reply = host
        .sync_accounts(json!({
            "now_ms": (context.now)(),
            "swaps": [{"session": session_id, "from": id(&was_dir), "to": id(&next_dir)}],
        }))
        .await?;
    let swap = reply
        .get("swaps")
        .and_then(Value::as_array)
        .and_then(|swaps| swaps.first())
        .ok_or("the machine's node does not swap accounts in place (an older node)")?;
    match swap.get("state").and_then(Value::as_str) {
        Some("swapped") => Ok(()),
        _ => Err(swap
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("refused")
            .to_owned()),
    }
}

/// `agent_profile.account.*`: an account profile's sign-in. `login.start`
/// gives the link to open (`kind: "link"`, with the `login` to complete),
/// or, for `agy`, says to sign in inside it (`kind: "terminal"`);
/// `login.complete` takes what the user pasted (`code`), or for `agy`
/// checks the sign-in; `logout` signs the account out. Each answers the
/// account's `auth` state.
async fn account_rpc(
    action: &str,
    params: &Map<String, Value>,
    list: &[Value],
    context: &ProfileRpcContext,
) -> Result<Value, ProfileRpcError> {
    let wanted = params
        .get("profile")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let profile = profile_named(list, Some(wanted))
        .ok_or_else(|| err(format!("No profile is named {wanted}")))?;
    let name = profile_name(&profile).to_owned();
    let (agent, dir) = account_dir_of(&profile, &context.home)
        .ok_or_else(|| err(format!("{name} is not an account profile")))?;
    let answer =
        |auth: roamgate_accounts::AuthState| json!({"profile": name, "auth": auth.as_str()});
    match action {
        "login.start" => {
            // The account's directory exists and is complete before it
            // signs in.
            super::store::prepare_account_dir(&profile, &context.home).map_err(err)?;
            Ok(match context.logins.start(agent, &dir) {
                roamgate_accounts::Started::Link { login, url, paste } => json!({
                    "profile": name, "kind": "link", "login": login, "url": url, "paste": paste,
                }),
                roamgate_accounts::Started::Terminal => json!({
                    "profile": name,
                    "kind": "terminal",
                    "message": format!(
                        "Start a session on {name} and sign in there, then check the sign-in."
                    ),
                }),
            })
        }
        "login.complete" => {
            let code = params.get("code").and_then(Value::as_str).unwrap_or("");
            let login = params.get("login").and_then(Value::as_str);
            context
                .logins
                .complete(agent, &dir, login, code, (context.now)())
                .await
                .map(answer)
                .map_err(err)
        }
        "logout" => context.logins.logout(agent, &dir).map(answer).map_err(err),
        "sessions" => {
            let now = (context.now)();
            let at = |key: &str, default: i64| {
                params.get(key).and_then(Value::as_i64).unwrap_or(default)
            };
            let until = at("until", now);
            let since = at("since", until - 7 * 24 * 60 * 60 * 1000);
            let mut report =
                super::account_usage::sessions_report(&context.home, &profile, since, until).await;
            if let Some(sessions) = report.get_mut("sessions").and_then(Value::as_array_mut) {
                for session in sessions {
                    let id = session["session_id"].as_str().unwrap_or("").to_owned();
                    session["pinned"] = json!(context.store.pinned(&id));
                }
            }
            report["profile"] = json!(name);
            report["since"] = json!(since);
            report["until"] = json!(until);
            Ok(report)
        }
        _ => Err(err(format!(
            "unknown method agent_profile.account.{action}"
        ))),
    }
}

/// A connection as the return after a reset sees it: the panes and
/// sessions Herdr knows there, and a switch.
pub trait ResetConnection: Send + Sync {
    /// `(pane_id, session_id)` pairs; an error counts as none.
    fn panes(&self) -> HostFuture<'_, Vec<(String, String)>>;
    fn switch_pane<'a>(&'a self, pane_id: &'a str, profile: &'a str) -> HostFuture<'a, Restart>;
}

/// Sessions sent to another profile by a usage limit go back to their
/// default once it resets (when the setting says so): each pane running
/// one is switched, if idle; otherwise its next start uses the default.
pub async fn return_after_reset(
    settings: &Value,
    store: &SessionProfiles,
    connections: &[Arc<dyn ResetConnection>],
    log: &(dyn Fn(&str, Value) + Send + Sync),
) {
    if profiles_of(Some(settings)).get("return_after_reset") != Some(&Value::Bool(true)) {
        return;
    }
    let due = store.due();
    for each in due {
        let mut found = false;
        for connection in connections {
            let panes = connection.panes().await;
            let Some((pane_id, _)) = panes
                .iter()
                .find(|(_, session_id)| *session_id == each.session_id)
            else {
                continue;
            };
            found = true;
            let result = connection.switch_pane(pane_id, &each.to).await;
            // Refused (it works now): tried again at the next check.
            let mut fields = json!({"pane": pane_id, "session": each.session_id, "ok": result.ok});
            if !result.ok {
                fields["reason"] = json!(result.reason);
            }
            log("usage limit reset: back to the default profile", fields);
            break;
        }
        // Running nowhere: its next start is on the default.
        if !found {
            store.set(&each.session_id, None, None, None);
        }
    }
}

#[cfg(test)]
mod tests;
