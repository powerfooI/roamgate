//! The accounts the user's own sign-ins follow (roamgate_accounts::own),
//! over the profiles settings: their directories, what the browser is
//! told, and where the account chain moves them.

use std::path::Path;

use roamgate_accounts::AccountAgent;
use roamgate_accounts::chain::{Move, Return, default_move, limit_move, return_move};
use roamgate_accounts::own::own_account;
use serde_json::{Value, json};

use super::chain::ChainSettings;
use super::shared::{profile_agent, profile_name, profile_named};
use super::store::{account_dir_of, data_root_for, profiles_list, profiles_of};

/// The agents whose own sign-in can follow an account.
pub const OWN_AGENTS: [AccountAgent; 2] = [AccountAgent::Claude, AccountAgent::Codex];

/// The account profile an agent's own sign-in follows, as the settings
/// name it (None when unset, or no longer an account profile of that
/// agent).
pub fn own_profile(settings: Option<&Value>, home: &Path, agent: AccountAgent) -> Option<Value> {
    let own = own_account(&data_root_for(home), agent)?;
    let list = profiles_list(&profiles_of(settings));
    profile_named(&list, Some(&own.profile))
        .filter(|profile| profile_agent(profile) == agent.id())
        .filter(|profile| account_dir_of(profile, home).is_some())
}

/// Each agent's own account: its directory and since when, for
/// roamgate_accounts::own::keep_all_linked.
pub fn own_dirs(
    settings: Option<&Value>,
    home: &Path,
) -> Vec<(AccountAgent, std::path::PathBuf, i64)> {
    let data_root = data_root_for(home);
    OWN_AGENTS
        .into_iter()
        .filter_map(|agent| {
            let profile = own_profile(settings, home, agent)?;
            let (_, dir) = account_dir_of(&profile, home)?;
            let since = own_account(&data_root, agent).map_or(0, |own| own.since);
            Some((agent, dir, since))
        })
        .collect()
}

/// `{claude, codex}`: the profile each agent's own sign-in follows, or
/// null.
pub fn own_reply(settings: Option<&Value>, home: &Path) -> Value {
    let name = |agent| {
        own_profile(settings, home, agent)
            .map(|profile| json!(profile_name(&profile)))
            .unwrap_or(Value::Null)
    };
    json!({
        "claude": name(AccountAgent::Claude),
        "codex": name(AccountAgent::Codex),
    })
}

/// Where the chain moves an agent's own account: away from one past its
/// lines (or signed out) to the first of that agent's walk, or back to the
/// preferred account on its days (as the global default moves). None: it
/// stays.
pub fn own_move(
    settings: &ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    agent: AccountAgent,
    current: &str,
    now_ms: i64,
    today: u8,
) -> Option<Move> {
    let mine: Vec<_> = members
        .iter()
        .filter(|member| member.agent == agent.id())
        .cloned()
        .collect();
    let member = mine.iter().find(|member| member.name == current)?;
    // A sign-in that needs signing in again serves nothing: the first of
    // the walk takes over.
    if !member.signed_in {
        let next = roamgate_accounts::chain::walk(
            &settings.chain,
            &mine,
            Some(current),
            None,
            now_ms,
            today,
        )
        .into_iter()
        .next()?;
        return Some(Move {
            from: current.to_owned(),
            to: next.name.clone(),
            crossing: None,
        });
    }
    default_move(&settings.chain, &mine, current, now_ms, today)
}

/// Where an agent's own account returns after a reset (the
/// `return_after_reset` setting), when the chain moved it onto `current`
/// at `since`: the earliest of that agent's accounts before it that is
/// ready again (roamgate_accounts::chain::return_move).
pub fn own_return(
    settings: &ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    agent: AccountAgent,
    current: &str,
    since: i64,
    now_ms: i64,
    today: u8,
) -> Option<Return> {
    let mine: Vec<_> = members
        .iter()
        .filter(|member| member.agent == agent.id())
        .cloned()
        .collect();
    return_move(&settings.chain, &mine, current, Some(since), now_ms, today)
}

/// Where a usage limit on an agent's own account moves it: the first of
/// that agent's walk, the limited account left out.
pub fn own_limit_move(
    settings: &ChainSettings,
    members: &[roamgate_accounts::chain::Member],
    agent: AccountAgent,
    current: &str,
    now_ms: i64,
    today: u8,
) -> Option<String> {
    let mine: Vec<_> = members
        .iter()
        .filter(|member| member.agent == agent.id())
        .cloned()
        .collect();
    if !mine.iter().any(|member| member.name == current) {
        return None;
    }
    limit_move(&settings.chain, &mine, current, now_ms, today).map(|member| member.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_accounts::UsageWindow;
    use roamgate_accounts::chain::Member;

    fn member(name: &str, agent: &str, used: f64) -> Member {
        Member {
            name: name.into(),
            agent: agent.into(),
            signed_in: true,
            windows: vec![UsageWindow {
                label: "5h".into(),
                utilization: used,
                resets_at: Some("2099-01-01T00:00:00Z".into()),
            }],
            ..Member::default()
        }
    }

    #[test]
    fn the_own_account_moves_within_its_agent() {
        let settings = super::super::chain::chain_settings(Some(&json!({
            "profiles": {
                "list": [
                    {"name": "work", "agent": "claude", "account": {"id": "work"}},
                    {"name": "codex", "agent": "codex", "account": {"id": "codex"}},
                    {"name": "spa", "agent": "claude", "account": {"id": "spa"}},
                ],
                "chain": {"accounts": ["work", "codex", "spa"], "auto_switch": true},
            }
        })))
        .unwrap();
        let members = [
            member("work", "claude", 99.0),
            member("codex", "codex", 0.0),
            member("spa", "claude", 10.0),
        ];
        let moved = own_move(&settings, &members, AccountAgent::Claude, "work", 0, 1).unwrap();
        assert_eq!((moved.from.as_str(), moved.to.as_str()), ("work", "spa"));
        assert!(own_move(&settings, &members, AccountAgent::Claude, "spa", 0, 1).is_none());
        // Not a member of that agent: left alone.
        assert!(own_move(&settings, &members, AccountAgent::Codex, "work", 0, 1).is_none());
        assert_eq!(
            own_limit_move(&settings, &members, AccountAgent::Claude, "spa", 0, 1).as_deref(),
            None
        );
        let fresh = [
            member("work", "claude", 10.0),
            member("codex", "codex", 0.0),
            member("spa", "claude", 10.0),
        ];
        assert_eq!(
            own_limit_move(&settings, &fresh, AccountAgent::Claude, "spa", 0, 1).as_deref(),
            Some("work")
        );
        // Signed out: the next with headroom.
        let mut out = fresh.clone();
        out[2].signed_in = false;
        let moved = own_move(&settings, &out, AccountAgent::Claude, "spa", 0, 1).unwrap();
        assert_eq!(moved.to, "work");
        // Back on work once its reading says it is ready again; never on
        // another agent's account.
        // (Once the move is past the chain's dwell.)
        let later = roamgate_accounts::chain::RETURN_DWELL_MS;
        let mut read = fresh.clone();
        for member in &mut read {
            member.read_at = Some(later);
        }
        let back = own_return(&settings, &read, AccountAgent::Claude, "spa", 0, later, 1).unwrap();
        assert_eq!((back.from.as_str(), back.to.as_str()), ("spa", "work"));
        assert!(own_return(&settings, &read, AccountAgent::Claude, "work", 0, later, 1).is_none());
        assert!(own_return(&settings, &fresh, AccountAgent::Claude, "spa", 0, later, 1).is_none());
        // Not before the dwell: a return never follows a move within minutes.
        assert!(
            own_return(
                &settings,
                &read,
                AccountAgent::Claude,
                "spa",
                0,
                later - 1,
                1
            )
            .is_none()
        );
    }
}
