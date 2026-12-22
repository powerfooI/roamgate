//! The account pool: which of Roamgate's Claude accounts (or model steps)
//! serves each `/v1/messages` request.
//!
//! The pool is the chain of Roamgate's `profiles` settings, its Claude
//! accounts and model steps (`model:astra`) in the chain's order. A member
//! is judged as the chain judges it (`roamgate_accounts::chain`): open while
//! no live window is past its line (or projected to cross it), its room the
//! least distance under its lines.
//!
//! - A conversation stays on the member that served it while that member is
//!   open: its prompt cache stays warm.
//! - A new conversation takes the first member with `TARGET_MARGIN` of room,
//!   once the conversations sent there since the last reading took
//!   `SESSION_SHARE` each; when none has that room, the first open one.
//! - A member that refuses (a usage limit, before any byte is streamed) is
//!   cooled down until its reset and the request goes to the next one.
//! - A conversation goes back to an earlier member once the chain would
//!   return to it (`ready_to_return`: a window reset, a dwell): model steps
//!   and the last accounts are left as soon as the first ones have room.
//! - When every member is full, the request is held until one frees or the
//!   hold ends (`profiles.proxy.hold_when_full_minutes`).
//! - A session pinned to a member (the account menu's pin, Roamgate's
//!   `session-profiles.json`) is served by that member, past its lines,
//!   until the hard cap (the chain's rule for pinned sessions). A member
//!   that refuses it (a usage limit is the hard cap) or one past the hard
//!   cap sends it on to the others, as the chain moves a limited pinned
//!   session; the dispatch logs each such request.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use roamgate_accounts::chain::{
    Chain, Member, SESSION_SHARE, TARGET_MARGIN, crossing, ready_to_return, room,
};

/// How long a new conversation sent to a member counts against its room:
/// until the next readings have it (Roamgate reads usage every minute or so).
pub const SHARE_MS: i64 = 3 * 60_000;
/// How long a member that refused without saying until when stays out (ms).
pub const DEFAULT_COOLDOWN_MS: i64 = 60_000;
/// How long a member whose credentials failed stays out (ms).
pub const AUTH_COOLDOWN_MS: i64 = 5 * 60_000;
/// The hold's default (minutes), when the settings say none.
pub const DEFAULT_HOLD_MINUTES: u64 = 15;
/// The conversations the pool remembers.
const MAX_STICKY: usize = 20_000;

/// What a member sends a request to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A Roamgate Claude account: its directory (`accounts/claude/<id>`).
    Account(PathBuf),
    /// A model step: the family whose latest model serves it (`astra`).
    Model(String),
}

/// One member as the pool sees it: the chain's member and its target.
#[derive(Clone, Debug)]
pub struct PoolMember {
    pub member: Member,
    pub target: Target,
}

impl PoolMember {
    pub fn name(&self) -> &str {
        &self.member.name
    }
}

/// The pool at one time: its members in the chain's order, the chain they
/// are judged by, and how long a request waits when every one is full.
#[derive(Clone, Debug, Default)]
pub struct PoolView {
    pub chain: Chain,
    pub members: Vec<PoolMember>,
    pub hold_ms: i64,
}

/// Where the pool's members and readings come from: Roamgate's settings and
/// usage readings, or a test's.
pub trait PoolSource: Send + Sync {
    fn view(&self, now_ms: i64) -> PoolView;

    /// The member `session` is pinned to, if any (a name of the chain's).
    fn pin(&self, session: &str) -> Option<String> {
        let _ = session;
        None
    }
}

/// The members to try for a request, best first; or, every one full, when
/// the first frees (epoch ms, and its name) when known.
#[derive(Clone, Debug)]
pub enum Pick {
    Members(Vec<PoolMember>),
    Full { frees: Option<(i64, String)> },
}

#[derive(Clone, Debug)]
struct Sticky {
    member: String,
    since: i64,
    seen: i64,
}

#[derive(Default)]
struct State {
    sticky: HashMap<String, Sticky>,
    /// Members out until (epoch ms), after a refusal.
    cooldown: HashMap<String, i64>,
    /// New conversations sent to a member, (when, member).
    recent: VecDeque<(i64, String)>,
}

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Pool {
    source: Arc<dyn PoolSource>,
    state: Mutex<State>,
    clock: Clock,
}

pub fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

impl Pool {
    pub fn new(source: Arc<dyn PoolSource>) -> Self {
        Self::with_clock(source, Arc::new(now_ms))
    }

    pub fn with_clock(source: Arc<dyn PoolSource>, clock: Clock) -> Self {
        Self {
            source,
            state: Mutex::new(State::default()),
            clock,
        }
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// How long a request waits when every member is full (ms).
    pub fn hold_ms(&self) -> i64 {
        self.source.view(self.now()).hold_ms
    }

    /// The members' names, in order.
    pub fn names(&self) -> Vec<String> {
        self.source
            .view(self.now())
            .members
            .iter()
            .map(|member| member.name().to_owned())
            .collect()
    }

    /// The member a conversation is on, if any.
    pub fn sticky(&self, session: &str) -> Option<String> {
        lock(&self.state)
            .sticky
            .get(session)
            .map(|sticky| sticky.member.clone())
    }

    /// The member `session` is pinned to, when it is one of the pool's.
    pub fn pinned_to(&self, session: Option<&str>) -> Option<String> {
        let pin = self.source.pin(session?)?;
        self.source
            .view(self.now())
            .members
            .iter()
            .any(|member| member.name() == pin)
            .then_some(pin)
    }

    /// The members to try for a request of `session`, best first.
    pub fn pick(&self, session: Option<&str>) -> Pick {
        let now = self.now();
        let view = self.source.view(now);
        let pin = session.and_then(|session| self.source.pin(session));
        let mut state = lock(&self.state);
        state.cooldown.retain(|_, until| *until > now);
        while state
            .recent
            .front()
            .is_some_and(|(at, _)| now - *at > SHARE_MS)
        {
            state.recent.pop_front();
        }
        let open: Vec<&PoolMember> = view
            .members
            .iter()
            .filter(|member| {
                member.member.signed_in
                    && !state.cooldown.contains_key(member.name())
                    && crossing(&member.member, &view.chain, now, false).is_none()
            })
            .collect();
        // A pinned session stays on its member, past its lines, until the
        // hard cap; the open members follow it for a refusal.
        if let Some(pinned) = pin
            .as_deref()
            .and_then(|pin| view.members.iter().find(|member| member.name() == pin))
            .filter(|member| {
                member.member.signed_in
                    && !state.cooldown.contains_key(member.name())
                    && crossing(&member.member, &view.chain, now, true).is_none()
            })
        {
            let mut members = vec![pinned.clone()];
            members.extend(
                open.iter()
                    .filter(|member| member.name() != pinned.name())
                    .map(|member| (*member).clone()),
            );
            return Pick::Members(members);
        }
        if open.is_empty() {
            return Pick::Full {
                frees: frees(&view, &state.cooldown, now),
            };
        }
        let shares = |name: &str| {
            state
                .recent
                .iter()
                .filter(|(_, member)| member == name)
                .count() as f64
        };
        let room_left = |member: &PoolMember| {
            room(&member.member, &view.chain, now) - SESSION_SHARE * shares(member.name())
        };
        let sticky = session.and_then(|session| state.sticky.get(session));
        let at = |name: &str| open.iter().position(|member| member.name() == name);
        let first = match sticky.and_then(|sticky| at(&sticky.member).map(|at| (sticky, at))) {
            Some((sticky, at)) => open[..at]
                .iter()
                .position(|earlier| {
                    ready_to_return(&earlier.member, &view.chain, now, Some(sticky.since)).is_some()
                })
                .unwrap_or(at),
            None => open
                .iter()
                .position(|member| room_left(member) >= TARGET_MARGIN)
                .unwrap_or(0),
        };
        let mut members = vec![open[first].clone()];
        members.extend(
            open.iter()
                .enumerate()
                .filter(|(index, _)| *index != first)
                .map(|(_, member)| (*member).clone()),
        );
        Pick::Members(members)
    }

    /// A member served a request of `session`: the conversation stays there.
    pub fn served(&self, session: Option<&str>, member: &str) {
        let now = self.now();
        let mut state = lock(&self.state);
        let Some(session) = session else {
            state.recent.push_back((now, member.to_owned()));
            return;
        };
        match state.sticky.get_mut(session) {
            Some(sticky) if sticky.member == member => sticky.seen = now,
            _ => {
                state.sticky.insert(
                    session.to_owned(),
                    Sticky {
                        member: member.to_owned(),
                        since: now,
                        seen: now,
                    },
                );
                state.recent.push_back((now, member.to_owned()));
                if state.sticky.len() > MAX_STICKY
                    && let Some(oldest) = state
                        .sticky
                        .iter()
                        .min_by_key(|(_, sticky)| sticky.seen)
                        .map(|(session, _)| session.clone())
                {
                    state.sticky.remove(&oldest);
                }
            }
        }
    }

    /// A member refused a request: out until `until` (epoch ms).
    pub fn refused(&self, member: &str, until: i64) {
        let mut state = lock(&self.state);
        let entry = state.cooldown.entry(member.to_owned()).or_insert(until);
        *entry = (*entry).max(until);
    }
}

/// When the first full member frees: a cooled member at its cooldown's end,
/// one past its lines once every window past them reset.
fn frees(view: &PoolView, cooldown: &HashMap<String, i64>, now: i64) -> Option<(i64, String)> {
    view.members
        .iter()
        .filter(|member| member.member.signed_in)
        .filter_map(|member| {
            let lines = member.member.lines.unwrap_or(view.chain.lines);
            let mut at = cooldown.get(member.name()).copied().unwrap_or(now);
            for window in &member.member.windows {
                if !roamgate_accounts::chain::window_live(window, now) {
                    continue;
                }
                let alone = Member {
                    windows: vec![window.clone()],
                    lines: Some(lines),
                    ..member.member.clone()
                };
                if crossing(&alone, &view.chain, now, false).is_some() {
                    let reset = window
                        .resets_at
                        .as_deref()
                        .and_then(roamgate_base::log::parse_iso_millis)?;
                    at = at.max(reset);
                }
            }
            (at > now).then(|| (at, member.name().to_owned()))
        })
        .min_by_key(|(at, _)| *at)
}

/// When a refusal says the member frees (epoch ms): Anthropic's
/// `anthropic-ratelimit-unified-reset` (epoch seconds), else `retry-after`
/// (seconds), else a minute.
pub fn refusal_until(headers: &http::HeaderMap, now: i64) -> i64 {
    let number = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<i64>().ok())
    };
    if let Some(reset) = number("anthropic-ratelimit-unified-reset")
        && reset * 1000 > now
    {
        return reset * 1000;
    }
    if let Some(after) = number("retry-after")
        && after > 0
    {
        return now + after * 1000;
    }
    now + DEFAULT_COOLDOWN_MS
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Roamgate's pool: its chain and readings, read again every few seconds
/// from its data directory (`settings.json`, `accounts/usage.json`, the
/// accounts' sign-in state).
pub struct RoamgateSource {
    home: PathBuf,
    cache: Mutex<Option<(i64, PoolView)>>,
    /// The sessions' choices (`session-profiles.json`), read again as soon
    /// as the file changes: a pin holds from the request after the switch.
    pins: Pins,
}

struct Pins {
    store: roamgate_connections::agent_profiles::store::SessionProfiles,
    /// The file's modification time and length when the store read it.
    stamp: Mutex<Option<(Option<std::time::SystemTime>, u64)>>,
}

impl Pins {
    fn new(home: &std::path::Path) -> Self {
        use roamgate_connections::agent_profiles::store::{
            SessionProfiles, SessionProfilesOptions, data_root_for,
        };
        Self {
            store: SessionProfiles::new(SessionProfilesOptions {
                file: Some(data_root_for(home).join("session-profiles.json")),
                data: roamgate_base::paths::DataContext::from_env(&roamgate_base::env::ProcessEnv),
                now: None,
                observer: None,
                // Roamgate owns the file: the proxy only reads it.
                can_write: Some(Arc::new(|| Err("the proxy reads the pins only".into()))),
            }),
            stamp: Mutex::new(None),
        }
    }

    fn pin(&self, session: &str) -> Option<String> {
        let stamp = self.store.file().map(|file| {
            std::fs::metadata(file)
                .map(|meta| (meta.modified().ok(), meta.len()))
                .unwrap_or((None, 0))
        });
        {
            let mut seen = lock(&self.stamp);
            if *seen != stamp {
                self.store.reload();
                *seen = stamp;
            }
        }
        let choice = self.store.get(Some(session))?;
        if choice.get("pinned") != Some(&serde_json::Value::Bool(true)) {
            return None;
        }
        choice
            .get("profile")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    }
}

/// How long a view of Roamgate's files is kept (ms).
const VIEW_MS: i64 = 10_000;

impl RoamgateSource {
    /// The pool of the Roamgate whose data directory is `home`'s.
    pub fn new(home: PathBuf) -> Self {
        Self {
            pins: Pins::new(&home),
            home,
            cache: Mutex::new(None),
        }
    }

    fn read(&self) -> PoolView {
        use roamgate_connections::agent_profiles::chain::{chain_settings, members, step_members};
        use roamgate_connections::agent_profiles::model_step::model_family;
        use roamgate_connections::agent_profiles::store::{account_dir_of, data_root_for};
        let root = data_root_for(&self.home);
        let settings = std::fs::read(root.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let hold_ms = hold_minutes(settings.as_ref()) as i64 * 60_000;
        let Some(chain) = chain_settings(settings.as_ref()) else {
            return PoolView {
                hold_ms,
                ..PoolView::default()
            };
        };
        let usage = roamgate_accounts::UsagePoller::new(
            &root,
            roamgate_accounts::Endpoints::default(),
            "agy",
        );
        let accounts = members(&chain, &self.home, &usage);
        let steps = step_members(&chain, settings.as_ref(), &self.home, &usage);
        let members = chain
            .order
            .iter()
            .filter_map(|name| {
                if let Some(step) = steps.iter().find(|step| step.name == *name) {
                    let family = model_family(name)?;
                    return Some(PoolMember {
                        member: step.clone(),
                        target: Target::Model(family.to_owned()),
                    });
                }
                let member = accounts
                    .iter()
                    .find(|member| member.name == *name && member.agent == "claude")?;
                let profile = chain.account(name)?;
                let (_, dir) = account_dir_of(profile, &self.home)?;
                Some(PoolMember {
                    member: member.clone(),
                    target: Target::Account(dir),
                })
            })
            .collect();
        PoolView {
            chain: chain.chain,
            members,
            hold_ms,
        }
    }
}

impl PoolSource for RoamgateSource {
    fn view(&self, now_ms: i64) -> PoolView {
        let mut cache = lock(&self.cache);
        if let Some((at, view)) = cache.as_ref()
            && now_ms - at < VIEW_MS
            && now_ms >= *at
        {
            return view.clone();
        }
        let view = self.read();
        *cache = Some((now_ms, view.clone()));
        view
    }

    fn pin(&self, session: &str) -> Option<String> {
        self.pins.pin(session)
    }
}

/// The variable that makes the proxy serve Roamgate's pool (`1`): Roamgate
/// sets it on the proxy it starts.
pub const POOL_ENV: &str = "CCP_ROAMGATE_POOL";

/// Roamgate's pool, when `CCP_ROAMGATE_POOL=1`: the accounts of the user's
/// home's Roamgate.
pub fn from_env() -> Option<Arc<Pool>> {
    if std::env::var(POOL_ENV).ok().as_deref() != Some("1") {
        return None;
    }
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)?;
    Some(Arc::new(Pool::new(Arc::new(RoamgateSource::new(home)))))
}

/// `profiles.proxy.hold_when_full_minutes` of Roamgate's settings.
pub fn hold_minutes(settings: Option<&serde_json::Value>) -> u64 {
    settings
        .and_then(|settings| settings.pointer("/profiles/proxy/hold_when_full_minutes"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(DEFAULT_HOLD_MINUTES)
}

#[cfg(test)]
mod tests;
