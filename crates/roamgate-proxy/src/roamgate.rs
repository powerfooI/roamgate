//! Roamgate's accounts: the account chosen for the user's own sign-in, per
//! agent, in Roamgate's data directory (`accounts/own.json`), which
//! Roamgate's account chain moves when an account is spent. Read on each
//! request, so a switch is followed with no restart. Roamgate refreshes the
//! tokens; the proxy never does.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// An agent whose accounts Roamgate keeps: its key in `own.json`, its
/// directory under `accounts/`, and its name in what the user reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
}

pub async fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| "Cannot read Roamgate account state".to_string())?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid Roamgate account state".to_string())
}

/// The directory of the account Roamgate chose for the user's own sign-in
/// with `agent`: `accounts/<agent>/<id>`.
pub async fn own_account_dir(root: &Path, agent: Agent) -> Result<PathBuf, String> {
    let own = read_json(&root.join("accounts/own.json")).await?;
    let selected = own[agent.key()]["profile"].as_str().ok_or_else(|| {
        format!(
            "Select a {} account for your own sign-in in Roamgate first",
            agent.label()
        )
    })?;
    let settings = read_json(&root.join("settings.json")).await?;
    let profile = settings["profiles"]["list"]
        .as_array()
        .and_then(|profiles| {
            profiles.iter().find(|profile| {
                profile["agent"] == agent.key()
                    && profile["name"]
                        .as_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case(selected))
            })
        });
    let id = match profile {
        Some(profile) => profile["account"]["id"]
            .as_str()
            .ok_or("Selected Roamgate profile is not an account")?,
        None => selected,
    };
    if !account_id_valid(id) {
        return Err("Invalid Roamgate account id".into());
    }
    Ok(root.join("accounts").join(agent.key()).join(id))
}

fn account_id_valid(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=40).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_ids_are_checked() {
        assert!(account_id_valid("work"));
        assert!(account_id_valid("codex-2"));
        assert!(!account_id_valid(""));
        assert!(!account_id_valid("../x"));
        assert!(!account_id_valid("Work"));
        assert!(!account_id_valid(&"a".repeat(41)));
    }

    #[tokio::test]
    async fn the_own_account_of_each_agent_is_found_by_its_profile() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("accounts")).unwrap();
        std::fs::write(
            root.join("accounts/own.json"),
            r#"{"claude":{"profile":"Work"},"codex":{"profile":"plus"}}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("settings.json"),
            r#"{"profiles":{"list":[
                {"agent":"claude","name":"work","account":{"id":"work"}},
                {"agent":"codex","name":"Plus","account":{"id":"codex-plus"}}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(
            own_account_dir(root, Agent::Claude).await.unwrap(),
            root.join("accounts/claude/work")
        );
        assert_eq!(
            own_account_dir(root, Agent::Codex).await.unwrap(),
            root.join("accounts/codex/codex-plus")
        );
        std::fs::write(
            root.join("accounts/own.json"),
            r#"{"claude":{"profile":"work"}}"#,
        )
        .unwrap();
        assert_eq!(
            own_account_dir(root, Agent::Codex).await.unwrap_err(),
            "Select a Codex account for your own sign-in in Roamgate first"
        );
    }
}
