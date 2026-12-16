//! Each agent's own trust store, read and changed in place: only the one
//! entry concerned changes, every other key, comment and the file's layout
//! stay as they were.
//!
//! | Agent | File | Trusted |
//! |---|---|---|
//! | Claude Code | `.claude.json` | `projects["<path>"].hasTrustDialogAccepted: true` |
//! | Codex | `config.toml` | `[projects."<path>"]` `trust_level = "trusted"` |
//! | AGY | `.gemini/antigravity-cli/settings.json` | `"<path>"` in `trustedWorkspaces` |
//! | Pi | `trust.json` | `"<path>": true` |
//!
//! A text that does not parse (or is not what the agent writes) is an
//! error: it is never written, nor read for its folders.

use serde_json::{Map, Value};

use crate::Agent;
use crate::paths::{ancestors, normalize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where the cwd's repository is, for Codex (it trusts a repository's
/// root, and a worktree by its main repository).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repo {
    /// The directory holding the cwd's `.git` (file or directory).
    pub root: Option<String>,
    /// A worktree's main repository (its `.git` file's `gitdir:`).
    pub main: Option<String>,
}

/// The folders a store trusts.
pub fn trusted(agent: Agent, text: &str) -> Result<Vec<String>, StoreError> {
    let mut found = match agent {
        Agent::Claude => {
            let object = json_object(text)?;
            object
                .get("projects")
                .and_then(Value::as_object)
                .map(|projects| {
                    projects
                        .iter()
                        .filter(|(_, entry)| {
                            entry.get("hasTrustDialogAccepted") == Some(&Value::Bool(true))
                        })
                        .map(|(path, _)| path.clone())
                        .collect()
                })
                .unwrap_or_default()
        }
        Agent::Codex => {
            let doc = toml_doc(text)?;
            let mut found = Vec::new();
            if let Some(projects) = doc.get("projects").and_then(|item| item.as_table_like()) {
                for (path, entry) in projects.iter() {
                    let level = entry
                        .as_table_like()
                        .and_then(|table| table.get("trust_level"))
                        .and_then(|level| level.as_str());
                    if level == Some("trusted") {
                        found.push(path.to_owned());
                    }
                }
            }
            found
        }
        Agent::Agy => {
            let object = json_object(text)?;
            object
                .get("trustedWorkspaces")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        }
        Agent::Pi => {
            let object = pi_object(text)?;
            object
                .iter()
                .filter(|(_, value)| **value == Value::Bool(true))
                .map(|(path, _)| path.clone())
                .collect()
        }
    };
    found.retain(|path| path.starts_with('/') || is_windows_absolute(path));
    for path in &mut found {
        *path = normalize(path);
    }
    found.dedup();
    Ok(found)
}

/// Whether the agent, reading this store, trusts `path` already: Claude
/// and Pi look up the tree (Pi's nearest entry decides), Codex trusts the
/// folder itself or its repository's root, AGY the folder itself.
pub fn trusts(
    agent: Agent,
    text: Option<&str>,
    path: &str,
    repo: &Repo,
) -> Result<bool, StoreError> {
    let Some(text) = text else {
        return Ok(false);
    };
    let path = normalize(path);
    match agent {
        Agent::Claude => {
            let list = trusted(agent, text)?;
            Ok(ancestors(&path).any(|each| list.contains(&each)))
        }
        Agent::Codex => {
            let list = trusted(agent, text)?;
            let mut wanted = vec![path.clone()];
            wanted.extend(repo.root.iter().map(|root| normalize(root)));
            wanted.extend(repo.main.iter().map(|main| normalize(main)));
            Ok(wanted.iter().any(|want| list.contains(want)))
        }
        Agent::Agy => Ok(trusted(agent, text)?.contains(&path)),
        Agent::Pi => {
            let object = pi_object(text)?;
            for each in ancestors(&path) {
                match object.get(&each) {
                    Some(Value::Bool(decision)) => return Ok(*decision),
                    _ => continue,
                }
            }
            Ok(false)
        }
    }
}

/// The store with `path` trusted, or None when nothing is to change (it
/// is already, or the agent's store is not there to change: Claude
/// Code's is never created, it holds the user's onboarding).
pub fn trust(agent: Agent, text: Option<&str>, path: &str) -> Result<Option<String>, StoreError> {
    let path = normalize(path);
    match agent {
        Agent::Claude => {
            let Some(text) = text else {
                return Ok(None);
            };
            let mut object = json_object(text)?;
            let projects = object
                .entry("projects")
                .or_insert_with(|| Value::Object(Map::new()));
            let Some(projects) = projects.as_object_mut() else {
                return Err(StoreError("projects is not an object".into()));
            };
            let entry = projects
                .entry(path)
                .or_insert_with(|| Value::Object(Map::new()));
            let Some(entry) = entry.as_object_mut() else {
                return Err(StoreError("the project's entry is not an object".into()));
            };
            if entry.get("hasTrustDialogAccepted") == Some(&Value::Bool(true)) {
                return Ok(None);
            }
            entry.insert("hasTrustDialogAccepted".into(), Value::Bool(true));
            Ok(Some(json_text(&object, text)))
        }
        Agent::Codex => {
            let mut doc = toml_doc(text.unwrap_or(""))?;
            if !doc.contains_key("projects") {
                // `[projects."<path>"]` headers alone, as Codex writes them.
                let mut table = toml_edit::Table::new();
                table.set_implicit(true);
                doc.insert("projects", toml_edit::Item::Table(table));
            }
            let projects = doc
                .get_mut("projects")
                .and_then(|item| item.as_table_like_mut())
                .ok_or_else(|| StoreError("projects is not a table".into()))?;
            match projects.get_mut(&path) {
                Some(entry) => {
                    let table = entry
                        .as_table_like_mut()
                        .ok_or_else(|| StoreError("the project's entry is not a table".into()))?;
                    if table.get("trust_level").and_then(|level| level.as_str()) == Some("trusted")
                    {
                        return Ok(None);
                    }
                    table.insert("trust_level", toml_edit::value("trusted"));
                }
                None => {
                    let mut table = toml_edit::Table::new();
                    table.insert("trust_level", toml_edit::value("trusted"));
                    projects.insert(&path, toml_edit::Item::Table(table));
                }
            }
            Ok(Some(doc.to_string()))
        }
        Agent::Agy => {
            let mut object = match text {
                Some(text) => json_object(text)?,
                None => Map::new(),
            };
            let list = object
                .entry("trustedWorkspaces")
                .or_insert_with(|| Value::Array(Vec::new()));
            let Some(list) = list.as_array_mut() else {
                return Err(StoreError("trustedWorkspaces is not a list".into()));
            };
            if list.iter().any(|each| each.as_str() == Some(path.as_str())) {
                return Ok(None);
            }
            list.push(Value::String(path));
            Ok(Some(json_text(&object, text.unwrap_or("\n"))))
        }
        Agent::Pi => {
            let mut object = match text {
                Some(text) => pi_object(text)?,
                None => Map::new(),
            };
            if object.get(&path) == Some(&Value::Bool(true)) {
                return Ok(None);
            }
            object.insert(path, Value::Bool(true));
            Ok(Some(pi_text(object)))
        }
    }
}

/// The store with `path` no longer trusted by its own entry (an entry of
/// a parent stays: that is another folder of the list), or None when
/// nothing is to change.
pub fn untrust(agent: Agent, text: Option<&str>, path: &str) -> Result<Option<String>, StoreError> {
    let Some(text) = text else {
        return Ok(None);
    };
    let path = normalize(path);
    match agent {
        Agent::Claude => {
            let mut object = json_object(text)?;
            let Some(entry) = object
                .get_mut("projects")
                .and_then(Value::as_object_mut)
                .and_then(|projects| projects.get_mut(&path))
                .and_then(Value::as_object_mut)
            else {
                return Ok(None);
            };
            if entry.get("hasTrustDialogAccepted") != Some(&Value::Bool(true)) {
                return Ok(None);
            }
            entry.insert("hasTrustDialogAccepted".into(), Value::Bool(false));
            Ok(Some(json_text(&object, text)))
        }
        Agent::Codex => {
            let mut doc = toml_doc(text)?;
            let Some(projects) = doc
                .get_mut("projects")
                .and_then(|item| item.as_table_like_mut())
            else {
                return Ok(None);
            };
            let Some(table) = projects
                .get_mut(&path)
                .and_then(|entry| entry.as_table_like_mut())
            else {
                return Ok(None);
            };
            if table.remove("trust_level").is_none() {
                return Ok(None);
            }
            // The emptied table stays, with the comments around it.
            Ok(Some(doc.to_string()))
        }
        Agent::Agy => {
            let mut object = json_object(text)?;
            let Some(list) = object
                .get_mut("trustedWorkspaces")
                .and_then(Value::as_array_mut)
            else {
                return Ok(None);
            };
            let before = list.len();
            list.retain(|each| each.as_str().map(normalize).as_deref() != Some(path.as_str()));
            if list.len() == before {
                return Ok(None);
            }
            Ok(Some(json_text(&object, text)))
        }
        Agent::Pi => {
            let mut object = pi_object(text)?;
            if object.get(&path) != Some(&Value::Bool(true)) {
                return Ok(None);
            }
            object.remove(&path);
            Ok(Some(pi_text(object)))
        }
    }
}

fn is_windows_absolute(path: &str) -> bool {
    // Windows canonicalize returns a verbatim drive path. Preserve the
    // original spelling in the trust store and reject drive-relative paths.
    let drive = path.strip_prefix(r"\\?\").unwrap_or(path);
    matches!(drive.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

fn json_object(text: &str) -> Result<Map<String, Value>, StoreError> {
    match serde_json::from_str(text) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(StoreError("not a JSON object".into())),
        Err(error) => Err(StoreError(format!("not JSON: {error}"))),
    }
}

/// Two-space JSON, as Claude Code and AGY write theirs, ending with a
/// newline when the text it replaces did.
fn json_text(object: &Map<String, Value>, was: &str) -> String {
    let mut text = serde_json::to_string_pretty(object).unwrap_or_default();
    if was.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn toml_doc(text: &str) -> Result<toml_edit::DocumentMut, StoreError> {
    text.parse::<toml_edit::DocumentMut>()
        .map_err(|error| StoreError(format!("not TOML: {error}")))
}

/// Pi's trust.json: an object of `true`, `false` or `null`.
fn pi_object(text: &str) -> Result<Map<String, Value>, StoreError> {
    let object = json_object(text)?;
    if object
        .values()
        .any(|value| !matches!(value, Value::Bool(_) | Value::Null))
    {
        return Err(StoreError("a value is not true, false or null".into()));
    }
    Ok(object)
}

/// As Pi writes it: keys sorted, two spaces, a newline at the end.
fn pi_text(object: Map<String, Value>) -> String {
    let mut sorted: Vec<(String, Value)> = object.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let object: Map<String, Value> = sorted.into_iter().collect();
    let mut text = serde_json::to_string_pretty(&object).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests;
