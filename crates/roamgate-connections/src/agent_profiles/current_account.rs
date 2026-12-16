//! The account each live session runs on, as the agent list and the
//! session's chip say it: its own account profile (or the user's own agy,
//! which the chain may hold), else, for a session on the user's normal
//! configuration, the account the user's own sign-in follows
//! (roamgate_accounts::own), else the one clauth runs it on now.

use std::path::Path;

use serde_json::{Value, json};

use super::shared::{is_own_agy, profile_agent, profile_name, profile_named, usage_key};
use super::store::{
    SessionProfiles, account_dir_of, profile_for_session, profiles_list, profiles_of,
};

/// What the user's normal configuration runs on: the account profiles the
/// user's own sign-ins follow (`own_*`), and clauth's active profiles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClauthActive {
    pub claude: Option<String>,
    pub codex: Option<String>,
    pub own_claude: Option<String>,
    pub own_codex: Option<String>,
}

/// The account a session of `agent` runs on, and how it is known: None
/// (its own choice), `own` (the user's normal configuration, whose
/// sign-in follows that account) or `clauth` (the user's normal
/// configuration, on clauth's active account). None when nothing is
/// known.
pub fn session_account(
    settings: Option<&Value>,
    store: Option<&SessionProfiles>,
    session_id: &str,
    agent: &str,
    home: &Path,
    clauth: &ClauthActive,
) -> Option<(String, Option<&'static str>)> {
    let list = profiles_list(&profiles_of(settings));
    let profile = profile_for_session(settings, Some(session_id), store);
    if profile_agent(&profile) == agent && usage_key(&profile).is_some() {
        return Some((profile_name(&profile).to_owned(), None));
    }
    match agent {
        // agy has no global account: the user's own agy, named as its
        // profile.
        "agy" => list
            .iter()
            .find(|each| is_own_agy(each))
            .map(|own| (profile_name(own).to_owned(), None)),
        "claude" | "codex" => {
            let own = if agent == "claude" {
                clauth.own_claude.as_deref()
            } else {
                clauth.own_codex.as_deref()
            };
            if let Some(own) = own {
                return Some((own.to_owned(), Some("own")));
            }
            let active = if agent == "claude" {
                clauth.claude.as_deref()
            } else {
                clauth.codex.as_deref()
            }?;
            // The imported account profile that reads that clauth profile,
            // else one so named, else clauth's own name.
            let imported = list.iter().find(|each| {
                profile_agent(each) == agent
                    && account_dir_of(each, home).is_some_and(|(_, dir)| {
                        roamgate_accounts::clauth::managed_by_clauth(&dir).as_deref()
                            == Some(active)
                    })
            });
            let name = imported
                .map(|each| profile_name(each).to_owned())
                .or_else(|| {
                    profile_named(&list, Some(active))
                        .filter(|each| profile_agent(each) == agent)
                        .map(|each| profile_name(&each).to_owned())
                })
                .unwrap_or_else(|| active.to_owned());
            Some((name, Some("clauth")))
        }
        _ => None,
    }
}

/// One live pane's entry of the `session_accounts` push.
pub fn pane_entry(
    connection_id: &str,
    pane_id: &str,
    session_id: &str,
    agent: &str,
    account: Option<(String, Option<&'static str>)>,
) -> Value {
    let mut entry = json!({
        "connection_id": connection_id,
        "pane_id": pane_id,
        "session_id": session_id,
        "agent": agent,
        "account": Value::Null,
    });
    if let Some((name, via)) = account {
        entry["account"] = json!(name);
        if let Some(via) = via {
            entry["via"] = json!(via);
        }
    }
    entry
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::agent_profiles::shared::normalize_profiles_settings;

    fn settings() -> Value {
        json!({"profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
                {"name": "Agy", "agent": "agy"},
            ],
            "default": "Claude",
        })))})
    }

    #[test]
    fn a_session_says_its_own_account_else_clauth_s_active_one() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let settings = settings();
        let store = crate::agent_profiles::store::SessionProfiles::new(
            crate::agent_profiles::store::SessionProfilesOptions {
                file: Some(home.join("s.json")),
                data: roamgate_base::paths::DataContext::from_env(&roamgate_base::env::ProcessEnv),
                now: None,
                observer: None,
                can_write: None,
            },
        );
        store.set("s-work", Some("work"), None, None);
        let clauth = ClauthActive {
            claude: Some("perso".into()),
            ..ClauthActive::default()
        };
        let at = |session: &str, agent: &str, clauth: &ClauthActive| {
            session_account(Some(&settings), Some(&store), session, agent, home, clauth)
        };
        // Its own choice.
        assert_eq!(at("s-work", "claude", &clauth), Some(("work".into(), None)));
        // No choice: the normal configuration, clauth's active account,
        // named as the profile of that name.
        assert_eq!(
            at("s-other", "claude", &clauth),
            Some(("Perso".into(), Some("clauth")))
        );
        // No clauth: nothing to say.
        assert_eq!(at("s-other", "claude", &ClauthActive::default()), None);
        // Codex without a clauth profile, agy as the user's own.
        assert_eq!(at("s-other", "codex", &clauth), None);
        assert_eq!(at("s-other", "agy", &clauth), Some(("Agy".into(), None)));
        // An imported account that reads clauth's profile is named by it.
        let data = crate::agent_profiles::store::data_root_for(home);
        let dir =
            roamgate_accounts::account_dir(&data, roamgate_accounts::AccountAgent::Claude, "work");
        std::fs::create_dir_all(dir.join(".roamgate")).unwrap();
        std::fs::write(dir.join(".roamgate/clauth.json"), r#"{"profile":"main"}"#).unwrap();
        let main = ClauthActive {
            claude: Some("main".into()),
            ..ClauthActive::default()
        };
        assert_eq!(
            at("s-other", "claude", &main),
            Some(("work".into(), Some("clauth")))
        );
        // The user's own sign-in follows an account: that one.
        let own = ClauthActive {
            own_claude: Some("Perso".into()),
            ..main
        };
        assert_eq!(
            at("s-other", "claude", &own),
            Some(("Perso".into(), Some("own")))
        );
        assert_eq!(at("s-work", "claude", &own), Some(("work".into(), None)));
    }
}
