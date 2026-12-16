//! Roamgate's list of trusted folders (`<data>/trusted-folders.json`),
//! per machine (connection id): the folders the user trusted in any
//! agent, and those the user removed that a machine's stores still have
//! to forget.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::paths::normalize;

/// The file's name under the data root.
pub const FILE_NAME: &str = "trusted-folders.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFile {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub hosts: BTreeMap<String, HostList>,
}

fn version() -> u32 {
    1
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostList {
    #[serde(default)]
    pub folders: Vec<Folder>,
    /// Removed in Settings, still to be untrusted in the machine's
    /// stores (at its next agent start, or now for this machine).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub path: String,
    /// The agent it was first seen trusted in, or `roamgate`.
    pub from: String,
    /// Epoch milliseconds.
    pub added_at: i64,
}

impl HostList {
    pub fn paths(&self) -> Vec<String> {
        self.folders
            .iter()
            .map(|folder| folder.path.clone())
            .collect()
    }
}

/// One writer per process: every change reads, changes and renames the
/// file under this lock.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
pub struct TrustList {
    path: PathBuf,
}

impl TrustList {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `<data root>/trusted-folders.json`.
    pub fn in_data_root(root: &Path) -> Self {
        Self::new(root.join(FILE_NAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The list; empty when missing or unreadable.
    pub fn load(&self) -> ListFile {
        let _guard = LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
        self.read()
    }

    pub fn host(&self, connection_id: &str) -> HostList {
        self.load()
            .hosts
            .get(connection_id)
            .cloned()
            .unwrap_or_default()
    }

    fn read(&self) -> ListFile {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| ListFile {
                version: 1,
                hosts: BTreeMap::new(),
            })
    }

    fn change<T>(&self, change: impl FnOnce(&mut ListFile) -> (bool, T)) -> io::Result<T> {
        let _guard = LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
        let mut file = self.read();
        let (changed, out) = change(&mut file);
        if changed {
            let text = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
            if let Some(dir) = self.path.parent() {
                roamgate_base::private::create_private_dir(dir)?;
            }
            let mut name = self.path.file_name().unwrap_or_default().to_os_string();
            name.push(".roamgate-tmp");
            let temporary = self.path.with_file_name(name);
            std::fs::write(&temporary, format!("{text}\n"))?;
            roamgate_base::private::set_mode(&temporary, 0o600)?;
            std::fs::rename(&temporary, &self.path).inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })?;
        }
        Ok(out)
    }

    /// Adds the folders a machine's stores trust that the list lacks
    /// (none that waits to be forgotten there); returns how many.
    pub fn merge(
        &self,
        connection_id: &str,
        found: &[(String, String)],
        now_ms: i64,
    ) -> io::Result<usize> {
        self.change(|file| {
            let host = file.hosts.entry(connection_id.to_owned()).or_default();
            let mut added = 0;
            for (path, from) in found {
                let path = normalize(path);
                if host.removed.contains(&path)
                    || host.folders.iter().any(|folder| folder.path == path)
                {
                    continue;
                }
                host.folders.push(Folder {
                    path,
                    from: from.clone(),
                    added_at: now_ms,
                });
                added += 1;
            }
            (added > 0, added)
        })
    }

    /// The user removed a folder: off the list, and to be forgotten by
    /// the machine's stores. Returns whether it was there.
    pub fn remove(&self, connection_id: &str, path: &str) -> io::Result<bool> {
        let path = normalize(path);
        self.change(|file| {
            let host = file.hosts.entry(connection_id.to_owned()).or_default();
            let before = host.folders.len();
            host.folders.retain(|folder| folder.path != path);
            let was = host.folders.len() != before;
            if !host.removed.contains(&path) {
                host.removed.push(path.clone());
            }
            (true, was)
        })
    }

    /// The machine's stores forgot these: nothing waits for them.
    pub fn forgotten(&self, connection_id: &str, paths: &[String]) -> io::Result<()> {
        self.change(|file| {
            let Some(host) = file.hosts.get_mut(connection_id) else {
                return (false, ());
            };
            let before = host.removed.len();
            host.removed.retain(|path| !paths.contains(path));
            (host.removed.len() != before, ())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_removes_and_forgets() {
        let dir = tempfile::tempdir().unwrap();
        let list = TrustList::in_data_root(dir.path());
        assert_eq!(list.host("desktop"), HostList::default());
        let found = vec![
            ("/a/".to_owned(), "codex".to_owned()),
            ("/b".to_owned(), "claude".to_owned()),
        ];
        assert_eq!(list.merge("desktop", &found, 5).unwrap(), 2);
        assert_eq!(list.merge("desktop", &found, 6).unwrap(), 0);
        assert_eq!(list.host("desktop").paths(), vec!["/a", "/b"]);
        assert_eq!(list.host("desktop").folders[0].from, "codex");
        assert!(list.remove("desktop", "/a").unwrap());
        // Still in a store until that machine forgets it: never merged back.
        assert_eq!(list.merge("desktop", &found, 7).unwrap(), 0);
        assert_eq!(list.host("desktop").removed, vec!["/a"]);
        list.forgotten("desktop", &["/a".to_owned()]).unwrap();
        assert!(list.host("desktop").removed.is_empty());
        assert_eq!(list.host("mac"), HostList::default());
    }
}
