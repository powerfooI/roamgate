//! The account chain over the profiles settings: its members as the walk
//! sees them (roamgate_accounts::chain), and the profile a session of
//! another agent starts with.

use std::collections::HashMap;
use std::path::Path;

use roamgate_accounts::chain::{
    Chain, Crossing, Lines, Member, Move, Return, WalkOrder, crossing, default_move, limit_move,
    return_move, spread_move, walk, weekday,
};
use roamgate_accounts::{AuthState, UsagePoller};
use serde_json::Value;

use super::shared::{profile_agent, profile_name, profile_named, usage_key};
use super::store::{
    AgentCommand, SessionProfiles, account_dir_of, command_for_session_on, default_launch_profile,
    profile_command, profile_for_session, profiles_list, profiles_of, with_launch,
};
use roamgate_base::settings::sections::chain_model_step;

/// The chain of a `profiles` section: its account profiles in order, their
/// own lines, and whether it switches on its own.
pub struct ChainSettings {
    pub chain: Chain,
    pub accounts: Vec<Value>,
    /// Its model steps (`model:astra`, super::model_step), by name.
    pub steps: Vec<String>,
    /// Every step's name in the chain's order: accounts and model steps.
    pub order: Vec<String>,
    pub lines: HashMap<String, Lines>,
    pub auto_switch: bool,
}

impl ChainSettings {
    /// The chain's account profile so named.
    pub fn account(&self, name: &str) -> Option<&Value> {
        self.accounts
            .iter()
            .find(|profile| profile_name(profile).eq_ignore_ascii_case(name))
    }
}

/// The chain of the settings, when it names accounts.
pub fn chain_settings(settings: Option<&Value>) -> Option<ChainSettings> {
    let profiles = profiles_of(settings);
    let raw = profiles.get("chain")?;
    let list = profiles_list(&profiles);
    let mut accounts: Vec<Value> = Vec::new();
    let mut steps: Vec<String> = Vec::new();
    let mut order: Vec<String> = Vec::new();
    for name in raw.get("accounts")?.as_array()? {
        if let Some(step) = chain_model_step(name) {
            if !steps.contains(&step) {
                order.push(step.clone());
                steps.push(step);
            }
        } else if let Some(profile) =
            profile_named(&list, name.as_str()).filter(|profile| usage_key(profile).is_some())
        {
            order.push(profile_name(&profile).to_owned());
            accounts.push(profile);
        }
    }
    if accounts.is_empty() {
        return None;
    }
    let number = |key: &str, default: f64| raw.get(key).and_then(Value::as_f64).unwrap_or(default);
    let text = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_owned);
    let defaults = Lines {
        five_hour: number("five_hour_line", 95.0),
        weekly: number("weekly_line", 98.0),
    };
    let lines = raw
        .get("lines")
        .and_then(Value::as_object)
        .map(|lines| {
            lines
                .iter()
                .map(|(name, own)| {
                    let line = |key: &str, default: f64| {
                        own.get(key).and_then(Value::as_f64).unwrap_or(default)
                    };
                    (
                        name.clone(),
                        Lines {
                            five_hour: line("five_hour", defaults.five_hour),
                            weekly: line("weekly", defaults.weekly),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let chain = Chain {
        lines: defaults,
        walk: text("walk")
            .as_deref()
            .and_then(WalkOrder::from_id)
            .unwrap_or_default(),
        preferred: text("preferred"),
        preferred_days: raw
            .get("preferred_days")
            .and_then(Value::as_array)
            .map(|days| {
                days.iter()
                    .filter_map(Value::as_u64)
                    .map(|day| day as u8)
                    .collect()
            })
            .unwrap_or_default(),
        last_resort: text("last_resort"),
    };
    Some(ChainSettings {
        chain,
        accounts,
        steps,
        order,
        lines,
        auto_switch: raw.get("auto_switch") == Some(&Value::Bool(true)),
    })
}

/// The chain's members, with their sign-in, last reading and history.
pub fn members(settings: &ChainSettings, home: &Path, usage: &UsagePoller) -> Vec<Member> {
    let board = usage.snapshot();
    settings
        .accounts
        .iter()
        .filter_map(|profile| {
            let key = usage_key(profile)?;
            let reading = board.iter().find(|reading| reading.key() == key);
            let windows = reading
                .and_then(|reading| reading.usage.as_ref())
                .map(|usage| usage.windows.clone())
                .unwrap_or_default();
            let read_at = reading.and_then(|reading| reading.read_at);
            // A profile without an account (the user's own agy) runs on
            // the user's own sign-in: taken as signed in.
            let signed_in = match account_dir_of(profile, home) {
                Some((agent, dir)) => !matches!(
                    roamgate_accounts::auth_state(agent, &dir),
                    AuthState::SignedOut | AuthState::NeedsRelogin
                ),
                None => true,
            };
            let name = profile_name(profile).to_owned();
            Some(Member {
                lines: settings.lines.get(&name).copied(),
                name,
                agent: profile_agent(profile).to_owned(),
                signed_in,
                windows,
                history: usage.history(&key),
                read_at,
            })
        })
        .collect()
}

/// The chain's model steps as the walk sees them, each a Claude member
/// whose usage is the user's own Codex sign-in's (what an endpoint
/// serving Codex's models answers with): no reading, headroom.
pub fn step_members(
    settings: &ChainSettings,
    profiles: Option<&Value>,
    home: &Path,
    usage: &UsagePoller,
) -> Vec<Member> {
    if settings.steps.is_empty() {
        return Vec::new();
    }
    let key =
        super::own_account::own_profile(profiles, home, roamgate_accounts::AccountAgent::Codex)
            .and_then(|profile| usage_key(&profile));
    let board = usage.snapshot();
    let reading = key
        .as_ref()
        .and_then(|key| board.iter().find(|reading| reading.key() == *key));
    settings
        .steps
        .iter()
        .map(|step| Member {
            name: step.clone(),
            agent: "claude".into(),
            signed_in: true,
            windows: reading
                .and_then(|reading| reading.usage.as_ref())
                .map(|usage| usage.windows.clone())
                .unwrap_or_default(),
            history: key
                .as_ref()
                .map(|key| usage.history(key))
                .unwrap_or_default(),
            lines: settings.lines.get(step).copied(),
            read_at: reading.and_then(|reading| reading.read_at),
        })
        .collect()
}

/// The members a session walks: the accounts, and the model steps it can
/// take (its endpoint lists their model, [`LiveSession::steps`]) or is on,
/// in the chain's order.
pub fn session_members(
    settings: &ChainSettings,
    members: &[Member],
    steps: &[Member],
    session: &LiveSession,
) -> Vec<Member> {
    settings
        .order
        .iter()
        .filter_map(|name| {
            if let Some(step) = steps.iter().find(|step| step.name == *name) {
                let reachable = session.step.as_deref() == Some(name.as_str())
                    || session.steps.iter().any(|(each, _)| each == name);
                return reachable.then(|| step.clone());
            }
            members.iter().find(|member| member.name == *name).cloned()
        })
        .collect()
}

/// Today's weekday (0 Sunday) in this machine's time zone.
pub fn today(now_ms: i64) -> u8 {
    let offset = jiff::tz::TimeZone::system()
        .to_offset(jiff::Timestamp::from_millisecond(now_ms).unwrap_or_default())
        .seconds() as i64
        * 1000;
    weekday(now_ms, offset)
}

/// The command a session starts with for `agent`: its own profile when it
/// is that agent's, else the chain's first account of that agent with
/// headroom (ready to start, on this machine's connections only), else its
/// own (which the caller then leaves aside); with the warning the user is
/// told when its account cannot be used.
#[allow(clippy::too_many_arguments)]
pub fn command_for_agent(
    session_id: &str,
    agent: &str,
    settings: Option<&Value>,
    store: Option<&SessionProfiles>,
    home: &Path,
    usage: Option<&UsagePoller>,
    now_ms: i64,
    remote: Option<&str>,
) -> Result<(AgentCommand, Option<String>), String> {
    let profile = profile_for_session(settings, Some(session_id), store);
    if remote.is_none()
        && profile_agent(&profile) != agent
        && let Some(usage) = usage
        && let Some(chain) = chain_settings(settings)
    {
        let members = members(&chain, home, usage);
        let first = walk(
            &chain.chain,
            &members,
            None,
            Some(agent),
            now_ms,
            today(now_ms),
        )
        .first()
        .map(|member| member.name.clone());
        if let Some(account) = first.as_deref().and_then(|name| chain.account(name))
            && let Ok(command) = profile_command(
                &with_launch(account, &default_launch_profile(settings)),
                home,
            )
        {
            return Ok((command, None));
        }
    }
    command_for_session_on(Some(session_id), settings, store, home, remote)
}

/// A session running now, as the chain sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSession {
    pub connection_id: String,
    pub pane_id: String,
    pub session_id: String,
    /// Conversation mode runs it (else a terminal).
    pub conversation: bool,
    /// Its profile now.
    pub profile: String,
    pub pinned: bool,
    /// The model step the chain put it on (`model:astra`): it runs that
    /// step's model on `profile`'s account.
    pub step: Option<String>,
    /// The model steps it can take, each with the model it would run: a
    /// conversation whose endpoint lists that step's family.
    pub steps: Vec<(String, String)>,
    /// It runs on the user's own sign-in (no account of its own), whose
    /// account `profile` names: the chain moves that account for all such
    /// sessions at once (own_account), only a model step is its own.
    pub own: bool,
}

impl LiveSession {
    /// Where it is in the chain: its model step, else its profile.
    pub fn at(&self) -> &str {
        self.step.as_deref().unwrap_or(&self.profile)
    }
}

/// A session the chain moves, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionMove {
    pub session: LiveSession,
    pub to: String,
    pub to_agent: String,
    /// The account it leaves is another agent's.
    pub cross_agent: bool,
    pub crossing: Option<Crossing>,
    /// A return after a reset: the reading of the account it goes back to.
    pub returning: Option<String>,
}

fn agent_of<'m>(members: &'m [Member], name: &str) -> Option<&'m str> {
    members
        .iter()
        .find(|member| member.name == name)
        .map(|member| member.agent.as_str())
}

/// What the chain does now: where the global default goes, and which live
/// sessions move. An unpinned session leaves an account past its lines
/// (with the default when it moves); a pinned one only past the hard cap.
#[allow(clippy::too_many_arguments)]
pub fn proactive(
    settings: &ChainSettings,
    members: &[Member],
    steps: &[Member],
    default: &str,
    sessions: &[LiveSession],
    now_ms: i64,
    today: u8,
) -> (Option<Move>, Vec<SessionMove>) {
    let chain = &settings.chain;
    let default_moved = members
        .iter()
        .any(|member| member.name == default)
        .then(|| default_move(chain, members, default, now_ms, today))
        .flatten();
    let mut moves = Vec::new();
    // The sessions this walk sends to each account: they spread over the
    // accounts with room (spread_move) instead of all going to the first.
    let mut sent: HashMap<String, usize> = HashMap::new();
    for session in sessions {
        let members = &session_members(settings, members, steps, session);
        let Some(member) = members.iter().find(|member| member.name == session.at()) else {
            continue;
        };
        let crossed = crossing(member, chain, now_ms, session.pinned);
        let follows = default_moved
            .as_ref()
            .is_some_and(|moved| !session.pinned && moved.from == session.at());
        let to = match (&default_moved, &crossed) {
            // The default leaves for its preferred account on its day:
            // unpinned sessions on it follow.
            (Some(moved), None) if follows => Some(moved.to.clone()),
            // Past a line: the first account with room for it.
            (_, Some(_)) => spread_move(chain, members, Some(&member.name), &sent, now_ms, today)
                .map(|next| next.name.clone()),
            (Some(_), None) | (None, None) => None,
        };
        let Some(to) = to.filter(|to| to != session.at()) else {
            continue;
        };
        *sent.entry(to.clone()).or_default() += 1;
        let to_agent = agent_of(members, &to).unwrap_or("claude").to_owned();
        moves.push(SessionMove {
            cross_agent: to_agent != member.agent,
            to_agent,
            to,
            crossing: crossed.or_else(|| {
                default_moved
                    .as_ref()
                    .and_then(|moved| moved.crossing.clone())
            }),
            returning: None,
            session: session.clone(),
        });
    }
    (default_moved, moves)
}

/// Where a session stopped by a usage limit goes: the chain's next account
/// (the limited one left out, pinned or not: a limit is the hard cap).
pub fn reactive(
    settings: &ChainSettings,
    members: &[Member],
    steps: &[Member],
    session: &LiveSession,
    now_ms: i64,
    today: u8,
) -> Option<SessionMove> {
    let members = &session_members(settings, members, steps, session);
    let member = members.iter().find(|member| member.name == session.at())?;
    let next = limit_move(&settings.chain, members, session.at(), now_ms, today)?;
    Some(SessionMove {
        session: session.clone(),
        to: next.name.clone(),
        to_agent: next.agent.clone(),
        cross_agent: next.agent != member.agent,
        crossing: None,
        returning: None,
    })
}

/// A live session, and when the chain moved it onto its account (None:
/// the user put it there, or nothing says: never taken back).
pub type MovedSession = (LiveSession, Option<i64>);

/// What the chain takes back now that earlier accounts reset (the
/// `return_after_reset` setting): the global default, when the chain moved
/// it (`default_since`), and the unpinned sessions it moved, each back to
/// the earliest account of the chain before its own that is ready again
/// (roamgate_accounts::chain::return_move). A session stays with its agent
/// unless conversation mode runs it (a terminal cannot change agent).
#[allow(clippy::too_many_arguments)]
pub fn returns(
    settings: &ChainSettings,
    members: &[Member],
    steps: &[Member],
    default: &str,
    default_since: Option<i64>,
    sessions: &[MovedSession],
    now_ms: i64,
    today: u8,
) -> (Option<Return>, Vec<SessionMove>) {
    let chain = &settings.chain;
    let default_back = default_since
        .and_then(|since| return_move(chain, members, default, Some(since), now_ms, today));
    let mut moves = Vec::new();
    for (session, since) in sessions {
        let Some(since) = since else { continue };
        if session.pinned {
            continue;
        }
        let members = &session_members(settings, members, steps, session);
        let Some(member) = members.iter().find(|member| member.name == session.at()) else {
            continue;
        };
        let reachable: Vec<Member> = members
            .iter()
            .filter(|each| session.conversation || each.agent == member.agent)
            .cloned()
            .collect();
        let Some(back) = return_move(chain, &reachable, session.at(), Some(*since), now_ms, today)
        else {
            continue;
        };
        let to_agent = agent_of(members, &back.to).unwrap_or("claude").to_owned();
        moves.push(SessionMove {
            cross_agent: to_agent != member.agent,
            to_agent,
            to: back.to,
            crossing: None,
            returning: Some(back.reading),
            session: session.clone(),
        });
    }
    (default_back, moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_accounts::{Endpoints, UsagePoller};
    use serde_json::json;

    use crate::agent_profiles::shared::normalize_profiles_settings;

    fn settings() -> Value {
        json!({"profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Agy", "agent": "agy", "account": {"id": "a"}},
                {"name": "Agy 2", "agent": "agy", "account": {"id": "b"}},
            ],
            "default": "Work",
            "chain": {"accounts": ["Work", "Agy 2", "Agy"], "auto_switch": true,
                      "lines": {"Work": {"five_hour": 80}}},
        })))})
    }

    #[test]
    fn the_chain_reads_its_accounts_and_lines() {
        let chain = chain_settings(Some(&settings())).unwrap();
        assert!(chain.auto_switch);
        let names: Vec<_> = chain.accounts.iter().map(profile_name).collect();
        assert_eq!(names, ["Work", "Agy 2", "Agy"]);
        assert_eq!(chain.lines["Work"].five_hour, 80.0);
        assert_eq!(chain.lines["Work"].weekly, 98.0);
        assert!(chain_settings(Some(&json!({"profiles": {"list": []}}))).is_none());
    }

    #[test]
    fn a_session_of_another_agent_starts_on_the_chain_s_account_of_that_agent() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let usage = UsagePoller::new(home, Endpoints::default(), "agy");
        let settings = settings();
        let command = command_for_agent(
            "s",
            "agy",
            Some(&settings),
            None,
            home,
            Some(&usage),
            0,
            None,
        )
        .unwrap()
        .0;
        assert_eq!(command.profile, "Agy 2");
        assert_eq!(command.agent, "agy");
        let command = command_for_agent(
            "s",
            "claude",
            Some(&settings),
            None,
            home,
            Some(&usage),
            0,
            None,
        )
        .unwrap()
        .0;
        // Its own agent's: its own profile, the normal configuration
        // (a default account is never taken without its choice).
        assert_eq!(command.profile, "Claude");
        assert!(command.plain);
    }

    fn window(label: &str, utilization: f64) -> roamgate_accounts::UsageWindow {
        roamgate_accounts::UsageWindow {
            label: label.into(),
            utilization,
            resets_at: Some(roamgate_base::log::iso_millis(3_600_000)),
        }
    }

    fn member(name: &str, agent: &str, five: f64) -> Member {
        Member {
            name: name.into(),
            agent: agent.into(),
            signed_in: true,
            windows: vec![window("5h", five)],
            ..Member::default()
        }
    }

    fn session(pane: &str, profile: &str, pinned: bool) -> LiveSession {
        LiveSession {
            connection_id: "c".into(),
            pane_id: pane.into(),
            session_id: format!("s-{pane}"),
            conversation: true,
            profile: profile.into(),
            pinned,
            step: None,
            steps: Vec::new(),
            own: false,
        }
    }

    fn claude_chain() -> ChainSettings {
        chain_settings(Some(
            &json!({"profiles": normalize_profiles_settings(Some(&json!({
                "list": [
                    {"name": "A", "agent": "claude", "account": {"id": "a"}},
                    {"name": "B", "agent": "claude", "account": {"id": "b"}},
                    {"name": "C", "agent": "claude", "account": {"id": "c"}},
                ],
                "default": "A",
                "chain": {"accounts": ["A", "B", "C"], "auto_switch": true,
                          "lines": {"B": {"five_hour": 99}}},
            })))}),
        ))
        .unwrap()
    }

    /// A member with the chain's own lines for it, as members() reads them.
    fn lined(chain: &ChainSettings, name: &str, five: f64) -> Member {
        Member {
            lines: chain.lines.get(name).copied(),
            ..member(name, "claude", five)
        }
    }

    #[test]
    fn the_sessions_one_walk_moves_spread_over_the_accounts_with_room() {
        // ~20 sessions once left work for the same account at once and
        // burned its 5-hour window within a minute.
        let chain = claude_chain();
        let members = vec![
            member("A", "claude", 96.0),
            // 8 points under its line of 99: room for two sessions.
            lined(&chain, "B", 91.0),
            member("C", "claude", 10.0),
        ];
        let sessions: Vec<_> = (1..=5)
            .map(|n| session(&format!("p{n}"), "A", false))
            .collect();
        let (_, moves) = proactive(&chain, &members, &[], "A", &sessions, 0, 0);
        let to: Vec<_> = moves.iter().map(|m| m.to.as_str()).collect();
        assert_eq!(to, ["B", "B", "C", "C", "C"]);
    }

    #[test]
    fn an_account_just_under_its_line_takes_no_moved_session() {
        // An account at 96% with a line of 99 looked open, and was crossed
        // again by the first sessions it took.
        let chain = claude_chain();
        let members = vec![
            member("A", "claude", 96.0),
            lined(&chain, "B", 96.0),
            member("C", "claude", 10.0),
        ];
        let (_, moves) = proactive(
            &chain,
            &members,
            &[],
            "A",
            &[session("p1", "A", false)],
            0,
            0,
        );
        assert_eq!(moves[0].to, "C");
        // At the limit too.
        let moved = reactive(&chain, &members, &[], &session("p", "A", true), 0, 0).unwrap();
        assert_eq!(moved.to, "C");
        // With no account that has room, the first of the walk still takes it.
        let full = vec![
            member("A", "claude", 100.0),
            lined(&chain, "B", 96.0),
            member("C", "claude", 97.0),
        ];
        let moved = reactive(&chain, &full, &[], &session("p", "A", true), 0, 0).unwrap();
        assert_eq!(moved.to, "B");
    }

    #[test]
    fn an_account_without_a_5_hour_reading_is_not_taken_as_full() {
        // perso reads only its weekly windows.
        let chain = claude_chain();
        let weekly_only = Member {
            windows: vec![window("7d", 2.0), window("7d fable", 0.0)],
            ..member("B", "claude", 0.0)
        };
        let members = vec![
            member("A", "claude", 100.0),
            weekly_only,
            member("C", "claude", 10.0),
        ];
        let moved = reactive(&chain, &members, &[], &session("p", "A", false), 0, 0).unwrap();
        assert_eq!(moved.to, "B");
    }

    #[test]
    fn crossing_a_line_moves_the_default_and_unpinned_sessions_only() {
        let chain = chain_settings(Some(&settings())).unwrap();
        let mut members = vec![
            member("Work", "claude", 85.0),
            member("Agy 2", "agy", 10.0),
            member("Agy", "agy", 10.0),
        ];
        members[0].lines = chain.lines.get("Work").copied();
        let sessions = vec![
            session("p1", "Work", false),
            session("p2", "Work", true),
            session("p3", "Agy", false),
        ];
        // Work's own line is 80.
        let (moved, moves) = proactive(&chain, &members, &[], "Work", &sessions, 0, 0);
        let moved = moved.unwrap();
        assert_eq!((moved.from.as_str(), moved.to.as_str()), ("Work", "Agy 2"));
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].session.pane_id, "p1");
        assert_eq!(moves[0].to, "Agy 2");
        assert!(moves[0].cross_agent);
        assert_eq!(moves[0].crossing.as_ref().unwrap().label, "5h");
        // Past the hard cap the pinned session moves too.
        let capped = vec![
            member("Work", "claude", 100.0),
            member("Agy 2", "agy", 10.0),
            member("Agy", "agy", 10.0),
        ];
        let (_, moves) = proactive(&chain, &capped, &[], "Work", &sessions, 0, 0);
        let panes: Vec<_> = moves.iter().map(|m| m.session.pane_id.as_str()).collect();
        assert_eq!(panes, ["p1", "p2"]);
        // Nothing crossed: nothing moves.
        let calm = vec![member("Work", "claude", 10.0), member("Agy 2", "agy", 10.0)];
        let (moved, moves) = proactive(&chain, &calm, &[], "Work", &sessions, 0, 0);
        assert!(moved.is_none() && moves.is_empty());
    }

    #[test]
    fn what_the_chain_moved_goes_back_once_an_earlier_account_reset() {
        let chain = chain_settings(Some(&settings())).unwrap();
        // Past the dwell, each window reset since the moves (at 0).
        let now = roamgate_accounts::chain::RETURN_DWELL_MS;
        let ready = |name: &str, agent: &str| Member {
            read_at: Some(now),
            windows: vec![reset_window("5h", 10.0, now)],
            ..member(name, agent, 10.0)
        };
        let members = vec![
            ready("Work", "claude"),
            ready("Agy 2", "agy"),
            ready("Agy", "agy"),
        ];
        let sessions = vec![
            // The chain moved them (at 0, before Work's window began).
            (session("p1", "Agy", false), Some(0)),
            (session("p2", "Agy", true), Some(0)),
            // The user chose it: stays.
            (session("p3", "Agy", false), None),
            (
                LiveSession {
                    conversation: false,
                    ..session("p4", "Agy", false)
                },
                Some(0),
            ),
        ];
        let (default, moves) = returns(&chain, &members, &[], "Agy", Some(0), &sessions, now, 0);
        assert_eq!(default.unwrap().to, "Work");
        let panes: Vec<_> = moves.iter().map(|m| m.session.pane_id.as_str()).collect();
        // Pinned stays; a terminal goes back within its agent only.
        assert_eq!(panes, ["p1", "p4"]);
        assert_eq!(moves[0].to, "Work");
        assert!(moves[0].cross_agent);
        assert_eq!(moves[0].returning.as_deref(), Some("5h reset, at 10.0%"));
        assert_eq!(moves[1].to, "Agy 2");
        assert!(!moves[1].cross_agent);
        // The default the user chose stays.
        let (default, _) = returns(&chain, &members, &[], "Agy", None, &[], now, 0);
        assert!(default.is_none());
        // Within the dwell after the move: nothing goes back yet.
        let (default, moves) =
            returns(&chain, &members, &[], "Agy", Some(0), &sessions, now - 1, 0);
        assert!(default.is_none() && moves.is_empty());
    }

    /// 2026-12-21 20:13: gym left work for perso on a usage limit, and
    /// 8 s later went "back" to model:astra, which read 82% under its 94%
    /// line but had not reset. Under the line is not a reset: it stays.
    #[test]
    fn an_account_under_its_line_but_not_reset_is_not_gone_back_to() {
        let chain = with_astra();
        let now = roamgate_accounts::chain::RETURN_DWELL_MS * 3;
        let read = |name: &str, five: f64| Member {
            read_at: Some(now),
            ..member(name, "claude", five)
        };
        // The windows reset at 3_600_000, long before the move: not since.
        let members = vec![read("Work", 99.0), read("Perso", 10.0), read("Agy", 10.0)];
        let steps = vec![read("model:astra", 82.0)];
        let moved_at = now - 8_000;
        let (_, moves) = returns(
            &chain,
            &members,
            &steps,
            "Work",
            None,
            &[(on_proxy("p", "Perso"), Some(moved_at))],
            now,
            0,
        );
        assert!(moves.is_empty(), "{moves:?}");
        // Even past the dwell, with no reset since the move: still stays.
        let (_, moves) = returns(
            &chain,
            &members,
            &steps,
            "Work",
            None,
            &[(on_proxy("p", "Perso"), Some(0))],
            now,
            0,
        );
        assert!(moves.is_empty(), "{moves:?}");
    }

    /// A window that started again after `since` (it reset since then).
    fn reset_window(label: &str, utilization: f64, now: i64) -> roamgate_accounts::UsageWindow {
        roamgate_accounts::UsageWindow {
            label: label.into(),
            utilization,
            resets_at: Some(roamgate_base::log::iso_millis(now + 5 * 3_600_000 - 1_000)),
        }
    }

    #[test]
    fn a_limited_session_goes_to_the_next_account_even_pinned() {
        let chain = chain_settings(Some(&settings())).unwrap();
        let members = vec![
            member("Work", "claude", 10.0),
            member("Agy 2", "agy", 99.0),
            member("Agy", "agy", 10.0),
        ];
        let moved = reactive(&chain, &members, &[], &session("p", "Work", true), 0, 0).unwrap();
        assert_eq!(moved.to, "Agy");
        assert!(moved.cross_agent);
        assert!(reactive(&chain, &members, &[], &session("p", "Other", false), 0, 0).is_none());
    }

    /// A chain of an account and the user's own agy (a plain agy profile,
    /// no account): its group windows count against its lines.
    fn with_own_agy() -> Value {
        json!({"profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Agy", "agent": "agy"},
                {"name": "GLM", "agent": "claude", "env": {"ANTHROPIC_BASE_URL": "https://gw"}},
            ],
            "default": "Claude",
            "chain": {"accounts": ["Work", "Agy", "GLM"], "auto_switch": true,
                      "lines": {"Agy": {"five_hour": 70}}},
        })))})
    }

    #[test]
    fn the_user_s_own_agy_is_a_step_of_the_chain_and_its_groups_count() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
            return;
        }
        let chain = chain_settings(Some(&with_own_agy())).unwrap();
        // An endpoint profile has no usage to read: not a step.
        let names: Vec<_> = chain.accounts.iter().map(profile_name).collect();
        assert_eq!(names, ["Work", "Agy"]);
        // A member without an account runs on the user's own sign-in.
        let temp = tempfile::tempdir().unwrap();
        let usage = UsagePoller::new(temp.path(), Endpoints::default(), "agy");
        let members = members(&chain, temp.path(), &usage);
        let agy = members.iter().find(|m| m.name == "Agy").unwrap();
        assert!(agy.signed_in);
        assert_eq!(agy.agent, "agy");
        // A Claude session stopped by a limit goes on with agy, across
        // agents; agy's own line (70) applies to its group windows.
        let mut members = vec![
            member("Work", "claude", 10.0),
            Member {
                windows: vec![window("5h Gemini", 20.0), window("7d Claude and GPT", 30.0)],
                ..member("Agy", "agy", 0.0)
            },
        ];
        members[1].lines = chain.lines.get("Agy").copied();
        let moved = reactive(&chain, &members, &[], &session("p", "Work", false), 0, 0).unwrap();
        assert_eq!(moved.to, "Agy");
        assert_eq!(moved.to_agent, "agy");
        assert!(moved.cross_agent);
        // Past its own line in a group window, agy has no headroom.
        members[1].windows = vec![window("5h Gemini", 75.0)];
        assert!(reactive(&chain, &members, &[], &session("p", "Work", false), 0, 0).is_none());
        // Moving to it starts plain agy: nothing to prepare.
        let command = profile_command(chain.account("Agy").unwrap(), temp.path()).unwrap();
        assert_eq!(command.program, "agy");
        assert!(command.env.is_empty());
    }

    /// A chain [Work, Perso, model:astra, Agy]: Claude accounts, the astra
    /// model step, the user's own agy.
    fn with_astra() -> ChainSettings {
        chain_settings(Some(
            &json!({"profiles": normalize_profiles_settings(Some(&json!({
                "list": [
                    {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                    {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
                    {"name": "Agy", "agent": "agy"},
                ],
                "chain": {"accounts": ["Work", "Perso", "model:astra", "Agy"], "auto_switch": true},
            })))}),
        ))
        .unwrap()
    }

    fn on_proxy(pane: &str, profile: &str) -> LiveSession {
        LiveSession {
            steps: vec![("model:astra".into(), "gpt-6.3-astra".into())],
            ..session(pane, profile, false)
        }
    }

    #[test]
    fn a_limited_session_on_a_proxy_goes_on_with_the_model_step_before_another_agent() {
        let chain = with_astra();
        assert_eq!(chain.steps, ["model:astra"]);
        assert_eq!(chain.order, ["Work", "Perso", "model:astra", "Agy"]);
        let members = vec![
            member("Work", "claude", 99.0),
            member("Perso", "claude", 100.0),
            member("Agy", "agy", 10.0),
        ];
        let steps = vec![member("model:astra", "claude", 10.0)];
        // On the proxy: the step, the same agent (no handoff).
        let moved = reactive(&chain, &members, &steps, &on_proxy("p", "Perso"), 0, 0).unwrap();
        assert_eq!(moved.to, "model:astra");
        assert!(!moved.cross_agent);
        // Not on the proxy (its endpoint lists no astra): skipped.
        let moved = reactive(
            &chain,
            &members,
            &steps,
            &session("p", "Perso", false),
            0,
            0,
        )
        .unwrap();
        assert_eq!(moved.to, "Agy");
        // Codex's own limit spent: skipped too.
        let spent = vec![member("model:astra", "claude", 100.0)];
        let moved = reactive(&chain, &members, &spent, &on_proxy("p", "Perso"), 0, 0).unwrap();
        assert_eq!(moved.to, "Agy");
        // An account with headroom comes first, in the chain's order.
        let fresh = vec![
            member("Work", "claude", 10.0),
            member("Perso", "claude", 100.0),
        ];
        let moved = reactive(&chain, &fresh, &steps, &on_proxy("p", "Perso"), 0, 0).unwrap();
        assert_eq!(moved.to, "Work");
    }

    #[test]
    fn a_session_on_the_model_step_leaves_it_as_from_an_account() {
        let chain = with_astra();
        let members = vec![
            member("Work", "claude", 99.0),
            member("Perso", "claude", 100.0),
            member("Agy", "agy", 10.0),
        ];
        let on_step = LiveSession {
            step: Some("model:astra".into()),
            ..on_proxy("p", "Perso")
        };
        assert_eq!(on_step.at(), "model:astra");
        // Codex's limit hit on the step: the next, across agents.
        let steps = vec![member("model:astra", "claude", 10.0)];
        let moved = reactive(&chain, &members, &steps, &on_step, 0, 0).unwrap();
        assert_eq!(moved.to, "Agy");
        assert!(moved.cross_agent);
        // Past its line on the step: the same, before any limit.
        let crossed = vec![member("model:astra", "claude", 96.0)];
        let (_, moves) = proactive(
            &chain,
            &members,
            &crossed,
            "Work",
            std::slice::from_ref(&on_step),
            0,
            0,
        );
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].to, "Agy");
        // Headroom on the step: it stays.
        let (_, moves) = proactive(
            &chain,
            &members,
            &steps,
            "Work",
            std::slice::from_ref(&on_step),
            0,
            0,
        );
        assert!(moves.is_empty());
        // Perso reset since the chain put it on the step: back on Perso.
        let now = roamgate_accounts::chain::RETURN_DWELL_MS;
        let ready = |name: &str| Member {
            read_at: Some(now),
            windows: vec![reset_window("5h", 10.0, now)],
            ..member(name, "claude", 10.0)
        };
        let members = vec![member("Work", "claude", 99.0), ready("Perso"), ready("Agy")];
        let (_, moves) = returns(
            &chain,
            &members,
            &steps,
            "Work",
            None,
            &[(on_step, Some(0))],
            now,
            0,
        );
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].to, "Perso");
        assert!(!moves[0].cross_agent);
    }
}
