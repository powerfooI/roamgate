//! One pass over a machine's stores, decided from what was read: the
//! folders removed in Settings forgotten, the folders the stores trust
//! harvested into the list, and the starting agent's stores given its
//! folder when the list covers it.

use std::collections::BTreeMap;

use crate::Agent;
use crate::paths::{covers, normalize};
use crate::stores::{self, Repo};

/// The stores of one machine: each file and the agent it belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub stores: Vec<(Agent, String)>,
}

impl Layout {
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.stores.iter().map(|(_, path)| path.as_str())
    }
}

/// An agent about to start, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub agent: Agent,
    /// The cwd as given.
    pub cwd: String,
    /// The cwd with its links resolved (what the agent sees), when known.
    pub real: Option<String>,
    pub repo: Repo,
}

/// What was read on the machine: each store's text (None: missing).
pub type Texts = BTreeMap<String, Option<String>>;

/// A file to write: its text when read, and its new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub path: String,
    pub old: Option<String>,
    pub new: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Folders a store trusts, with the agent's id: (path, agent).
    pub harvested: Vec<(String, String)>,
    pub writes: Vec<Write>,
    /// Whether the list covers the start's folder.
    pub covered: bool,
    /// The removed folders this pass forgets (once its writes are done).
    pub forgotten: Vec<String>,
    /// Stores that could not be read as their agent writes them.
    pub unreadable: Vec<String>,
}

/// Decides one pass. `folders` is the machine's list, `removed` what
/// waits to be forgotten there.
pub fn plan(
    layout: &Layout,
    texts: &Texts,
    folders: &[String],
    removed: &[String],
    start: Option<&Start>,
) -> Plan {
    let mut out = Plan::default();
    let mut working: BTreeMap<&str, Option<String>> = BTreeMap::new();
    for (agent, path) in &layout.stores {
        let text = texts.get(path).cloned().flatten();
        // A store its agent would not read is left alone entirely.
        if let Some(text) = &text
            && stores::trusted(*agent, text).is_err()
        {
            out.unreadable.push(path.clone());
            continue;
        }
        working.insert(path.as_str(), text);
    }
    for path in removed {
        for (agent, file) in &layout.stores {
            let Some(text) = working.get_mut(file.as_str()) else {
                continue;
            };
            if let Ok(Some(next)) = stores::untrust(*agent, text.as_deref(), path) {
                *text = Some(next);
            }
        }
    }
    out.forgotten = removed.to_vec();
    for (agent, file) in &layout.stores {
        let Some(Some(text)) = working.get(file.as_str()) else {
            continue;
        };
        for path in stores::trusted(*agent, text).unwrap_or_default() {
            if removed.contains(&path) || out.harvested.iter().any(|(each, _)| *each == path) {
                continue;
            }
            out.harvested.push((path, agent.id().to_owned()));
        }
    }
    if let Some(start) = start {
        let mut list: Vec<String> = folders.iter().map(|path| normalize(path)).collect();
        list.retain(|path| !removed.contains(path));
        list.extend(out.harvested.iter().map(|(path, _)| path.clone()));
        let real = start.real.clone().unwrap_or_else(|| start.cwd.clone());
        let mut wanted = vec![real.clone(), start.cwd.clone()];
        wanted.extend(start.repo.main.iter().cloned());
        out.covered = list
            .iter()
            .any(|folder| wanted.iter().any(|path| covers(folder, path)));
        if out.covered {
            for (agent, file) in &layout.stores {
                if *agent != start.agent {
                    continue;
                }
                let Some(text) = working.get_mut(file.as_str()) else {
                    continue;
                };
                if stores::trusts(*agent, text.as_deref(), &real, &start.repo).unwrap_or(true) {
                    continue;
                }
                if let Ok(Some(next)) = stores::trust(*agent, text.as_deref(), &real) {
                    *text = Some(next);
                }
            }
        }
    }
    for (_, file) in &layout.stores {
        let Some(new) = working.get(file.as_str()) else {
            continue;
        };
        let old = texts.get(file).cloned().flatten();
        if let Some(new) = new
            && Some(new) != old.as_ref()
            && !out.writes.iter().any(|each| each.path == *file)
        {
            out.writes.push(Write {
                path: file.clone(),
                old,
                new: new.clone(),
            });
        }
    }
    out
}
