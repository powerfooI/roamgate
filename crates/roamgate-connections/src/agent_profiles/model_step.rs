//! The model steps of the account chain (`model:astra` in
//! `profiles.chain.accounts`): a Claude conversation whose endpoint serves
//! other models besides Claude's (`ANTHROPIC_BASE_URL`, a proxy routing
//! `gpt-*` to Codex) goes on with the newest model of the step's family
//! that endpoint lists, by a live model switch of its running process: no
//! restart, same account, same session. Its usage is the user's own Codex
//! sign-in's (what such a proxy answers with). A session leaving the step
//! gets the model it ran before back.
//!
//! What the chain put a session on is kept in
//! `accounts/model-steps.json` (session id: the step, the model it set,
//! the model choice to give back); the session is on the step while its
//! model choice is still the one the step set (a model the user chose
//! since takes it off the step).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use roamgate_base::settings::sections::{CHAIN_MODEL_STEP_PREFIX, chain_model_step};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whether a chain step is a model step (`model:astra`).
pub fn is_model_step(name: &str) -> bool {
    model_family(name).is_some()
}

/// The model family of a model step (`astra` of `model:astra`).
pub fn model_family(name: &str) -> Option<&str> {
    chain_model_step(&Value::String(name.to_owned()))?;
    name.get(CHAIN_MODEL_STEP_PREFIX.len()..)
}

/// The version of a model of the family (`[6, 3]` of `gpt-6.3-astra`):
/// `gpt-<version>-<family>` exactly, the version dotted numbers. A model
/// with more after its family (`gpt-6.3-astra-fast`) is another.
fn family_version(model: &str, family: &str) -> Option<Vec<u64>> {
    let rest = model.strip_prefix("gpt-")?;
    let version = rest.strip_suffix(family)?.strip_suffix('-')?;
    version
        .split('.')
        .map(|part| {
            (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse::<u64>().ok())
                .flatten()
        })
        .collect()
}

/// The newest model of `family` among `models` (an endpoint's list): the
/// highest version, the first listed of equals.
pub fn latest_model(models: &[String], family: &str) -> Option<String> {
    let mut best: Option<(Vec<u64>, &String)> = None;
    for model in models {
        let Some(version) = family_version(model, family) else {
            continue;
        };
        if best.as_ref().is_none_or(|(seen, _)| version > *seen) {
            best = Some((version, model));
        }
    }
    best.map(|(_, model)| model.clone())
}

/// The endpoint a session's profile sends its requests to
/// (`ANTHROPIC_BASE_URL` of its environment), when it has one.
pub fn endpoint_of(profile: &Value) -> Option<&str> {
    profile
        .get("env")
        .and_then(Value::as_object)
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|base| !base.is_empty())
}

/// The model steps a session can take: each step whose family has a
/// model among its endpoint's `models`, with that newest model.
pub fn reachable_steps(steps: &[String], models: &[String]) -> Vec<(String, String)> {
    steps
        .iter()
        .filter_map(|step| {
            let model = latest_model(models, model_family(step)?)?;
            Some((step.clone(), model))
        })
        .collect()
}

/// What the chain put a session on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepState {
    /// The step (`model:astra`).
    pub step: String,
    /// The model it set (`gpt-6.3-astra`).
    pub model: String,
    /// The session's model choice before (None: it had none, its
    /// profile's default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<String>,
    /// When (epoch ms).
    pub at: i64,
}

impl StepState {
    /// The model to give back when the session leaves the step: its
    /// choice before, else Claude Code's default.
    pub fn restore_model(&self) -> &str {
        self.restore.as_deref().unwrap_or("default")
    }
}

/// `accounts/model-steps.json`: the sessions on a model step, by id.
pub struct StepStore {
    file: PathBuf,
    lock: Mutex<()>,
}

impl StepStore {
    pub fn new(data_root: &Path) -> Self {
        Self {
            file: roamgate_accounts::accounts_root(data_root).join("model-steps.json"),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> BTreeMap<String, StepState> {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, states: &BTreeMap<String, StepState>) -> Result<(), String> {
        let text = serde_json::to_string_pretty(states).map_err(|error| error.to_string())?;
        let write = || -> std::io::Result<()> {
            if let Some(parent) = self.file.parent() {
                roamgate_base::private::create_private_dir(parent)?;
            }
            let mut name = self.file.file_name().unwrap_or_default().to_os_string();
            name.push(".roamgate-tmp");
            let temporary = self.file.with_file_name(name);
            std::fs::write(&temporary, format!("{text}\n"))?;
            roamgate_base::private::set_mode(&temporary, 0o600)?;
            std::fs::rename(&temporary, &self.file).inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })
        };
        write().map_err(|error| error.to_string())
    }

    /// The step the chain put `session_id` on, while its model choice
    /// (`chosen`) is still the one the step set; a choice the user made
    /// since forgets it.
    pub fn current(&self, session_id: &str, chosen: Option<&str>) -> Option<StepState> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut states = self.read();
        let state = states.get(session_id)?.clone();
        if chosen.is_some_and(|chosen| chosen.eq_ignore_ascii_case(&state.model)) {
            return Some(state);
        }
        states.remove(session_id);
        let _ = self.write(&states);
        None
    }

    /// What the chain put `session_id` on, whatever its model now.
    pub fn get(&self, session_id: &str) -> Option<StepState> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read().remove(session_id)
    }

    pub fn set(&self, session_id: &str, state: StepState) -> Result<(), String> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut states = self.read();
        states.insert(session_id.to_owned(), state);
        self.write(&states)
    }

    pub fn remove(&self, session_id: &str) -> Result<(), String> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut states = self.read();
        if states.remove(session_id).is_none() {
            return Ok(());
        }
        self.write(&states)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn models(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_newest_model_of_a_family_is_its_highest_plain_version() {
        let listed = models(&[
            "claude-opus-5-5",
            "gpt-6-astra",
            "gpt-6-astra-fast",
            "gpt-6.2-astra",
            "gpt-6.3-astra-fast",
            "gpt-6.3-astra",
            "gpt-6.10-sol",
            "gpt-x-astra",
            "gpt--astra",
        ]);
        assert_eq!(
            latest_model(&listed, "astra").as_deref(),
            Some("gpt-6.3-astra")
        );
        assert_eq!(
            latest_model(&listed, "sol").as_deref(),
            Some("gpt-6.10-sol")
        );
        assert_eq!(latest_model(&listed, "terra"), None);
        // 6.10 is after 6.9: versions compare as numbers.
        let listed = models(&["gpt-6.9-astra", "gpt-6.10-astra", "gpt-7-astra-fast"]);
        assert_eq!(
            latest_model(&listed, "astra").as_deref(),
            Some("gpt-6.10-astra")
        );
    }

    #[test]
    fn a_step_is_reachable_only_when_its_family_is_listed() {
        let steps = vec!["model:astra".to_owned(), "model:terra".to_owned()];
        let listed = models(&["gpt-6.3-astra", "claude-haiku-4-5"]);
        assert_eq!(
            reachable_steps(&steps, &listed),
            vec![("model:astra".to_owned(), "gpt-6.3-astra".to_owned())]
        );
        assert!(reachable_steps(&steps, &[]).is_empty());
        assert!(is_model_step("model:astra"));
        assert!(!is_model_step("Work"));
        assert_eq!(model_family("model:astra"), Some("astra"));
    }

    #[test]
    fn the_endpoint_is_the_profiles_base_url() {
        let proxy = json!({"name": "Proxy", "agent": "claude",
            "env": {"ANTHROPIC_BASE_URL": " http://127.0.0.1:18765 "}});
        assert_eq!(endpoint_of(&proxy), Some("http://127.0.0.1:18765"));
        assert_eq!(
            endpoint_of(&json!({"name": "Work", "agent": "claude"})),
            None
        );
        let secret = json!({"env": {"ANTHROPIC_BASE_URL": {"file": "~/url"}}});
        assert_eq!(endpoint_of(&secret), None);
    }

    #[test]
    fn a_session_is_on_its_step_while_its_model_is_the_steps() {
        let dir = tempfile::tempdir().unwrap();
        let store = StepStore::new(dir.path());
        let state = StepState {
            step: "model:astra".into(),
            model: "gpt-6.3-astra".into(),
            restore: None,
            at: 1,
        };
        store.set("s1", state.clone()).unwrap();
        assert_eq!(
            store.current("s1", Some("gpt-6.3-astra")),
            Some(state.clone())
        );
        assert_eq!(state.restore_model(), "default");
        // The user chose another model since: off the step, forgotten.
        assert_eq!(store.current("s1", Some("opus")), None);
        assert_eq!(store.current("s1", Some("gpt-6.3-astra")), None);
        store
            .set(
                "s2",
                StepState {
                    restore: Some("opus".into()),
                    ..state
                },
            )
            .unwrap();
        assert_eq!(
            store
                .current("s2", Some("GPT-6.3-astra"))
                .unwrap()
                .restore_model(),
            "opus"
        );
        store.remove("s2").unwrap();
        assert_eq!(store.current("s2", Some("gpt-6.3-astra")), None);
    }
}
