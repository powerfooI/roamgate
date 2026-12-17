//! A pass on this machine: the user's stores, every account's, and the
//! starting profile's.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::list::TrustList;
use crate::plan::{self, Layout, Start, Texts, Write};
use crate::stores::Repo;
use crate::{AGY_SETTINGS, Agent, Report, StartRequest, profile_stores};

/// Where this machine's stores are.
#[derive(Debug, Clone)]
pub struct LocalPlaces {
    pub home: PathBuf,
    /// Roamgate's data root (`<data>/accounts/<agent>/<id>/`).
    pub data_root: PathBuf,
    /// `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR` of the
    /// user's own environment.
    pub env: Vec<(String, String)>,
}

impl LocalPlaces {
    /// This process's.
    pub fn from_process(home: PathBuf, data_root: PathBuf) -> Self {
        let env = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "PI_CODING_AGENT_DIR"]
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), std::env::var(name).ok()?)))
            .collect();
        Self {
            home,
            data_root,
            env,
        }
    }

    /// A home and a data root, with no variables set.
    pub fn from_parts(home: PathBuf, data_root: PathBuf) -> Self {
        Self {
            home,
            data_root,
            env: Vec::new(),
        }
    }

    fn var(&self, name: &str) -> Option<PathBuf> {
        self.env
            .iter()
            .find(|(key, value)| key == name && !value.is_empty())
            .map(|(_, value)| PathBuf::from(value))
    }

    fn account_dirs(&self, agent: &str) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.data_root.join("accounts").join(agent)) else {
            return Vec::new();
        };
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        dirs
    }

    /// Every store: the user's, then each account's, then the starting
    /// profile's; one entry per file (a link to another counts once).
    pub fn layout(&self, start: Option<&StartRequest>) -> Layout {
        let mut stores: Vec<(Agent, PathBuf)> = Vec::new();
        let mut own: Vec<usize> = Vec::new();
        own.push(stores.len());
        stores.push((
            Agent::Claude,
            self.var("CLAUDE_CONFIG_DIR")
                .map(|dir| dir.join(".claude.json"))
                .unwrap_or_else(|| self.home.join(".claude.json")),
        ));
        for dir in self.account_dirs("claude") {
            stores.push((Agent::Claude, dir.join(".claude.json")));
        }
        own.push(stores.len());
        stores.push((
            Agent::Codex,
            self.var("CODEX_HOME")
                .unwrap_or_else(|| self.home.join(".codex"))
                .join("config.toml"),
        ));
        for dir in self.account_dirs("codex") {
            stores.push((Agent::Codex, dir.join("config.toml")));
        }
        own.push(stores.len());
        stores.push((Agent::Agy, self.home.join(AGY_SETTINGS)));
        for dir in self.account_dirs("agy") {
            stores.push((Agent::Agy, dir.join("home").join(AGY_SETTINGS)));
        }
        own.push(stores.len());
        stores.push((
            Agent::Pi,
            self.var("PI_CODING_AGENT_DIR")
                .unwrap_or_else(|| self.home.join(".pi").join("agent"))
                .join("trust.json"),
        ));
        if let Some(start) = start {
            for path in profile_stores(start.agent, &start.env) {
                // An AGY account's home has no settings of the user's
                // linked in: its store is made there. Claude's and
                // Codex's come from the account's preparation.
                if matches!(start.agent, Agent::Agy | Agent::Pi) {
                    own.push(stores.len());
                }
                stores.push((start.agent, PathBuf::from(path)));
            }
        }
        let mut layout = Layout::default();
        let mut seen: Vec<PathBuf> = Vec::new();
        for (index, (agent, path)) in stores.into_iter().enumerate() {
            let own = own.contains(&index);
            // An account's store that is not there yet is its agent's (or
            // the account's preparation's) to make: only the user's own
            // are ever created.
            if !own && std::fs::symlink_metadata(&path).is_err() {
                continue;
            }
            let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.contains(&real) {
                continue;
            }
            seen.push(real);
            layout
                .stores
                .push((agent, path.to_string_lossy().into_owned()));
        }
        layout
    }
}

/// The stores' texts (None: missing or unreadable).
pub fn read(layout: &Layout) -> Texts {
    layout
        .files()
        .map(|path| (path.to_owned(), std::fs::read_to_string(path).ok()))
        .collect()
}

/// The directory holding the folder's `.git`, and a worktree's main
/// repository.
pub fn repo_of(folder: &Path) -> Repo {
    let mut dir = Some(folder);
    while let Some(each) = dir {
        let git = each.join(".git");
        if let Ok(meta) = std::fs::metadata(&git) {
            let root = each.to_string_lossy().into_owned();
            let main = if meta.is_file() {
                std::fs::read_to_string(&git)
                    .ok()
                    .and_then(|text| crate::remote::main_repository(&root, &text))
            } else {
                None
            };
            return Repo {
                root: Some(root),
                main,
            };
        }
        dir = each.parent();
    }
    Repo::default()
}

/// Pi's own lock beside its trust.json (proper-lockfile's directory):
/// taken for the write, or None when Pi holds it.
struct PiLock(PathBuf);

const PI_LOCK_STALE: Duration = Duration::from_secs(10);

impl PiLock {
    fn take(store: &Path) -> Option<Self> {
        let mut name = store.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        let lock = store.with_file_name(name);
        for _ in 0..10 {
            match std::fs::create_dir(&lock) {
                Ok(()) => return Some(Self(lock)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&lock)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|at| SystemTime::now().duration_since(at).ok())
                        .is_some_and(|age| age > PI_LOCK_STALE);
                    if stale {
                        let _ = std::fs::remove_dir(&lock);
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for PiLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// Writes one store if it still holds what was read: a temporary file
/// beside it (a link's target), with its mode, renamed over it. Ok(false)
/// when it changed meanwhile.
pub fn write(agent: Agent, change: &Write) -> std::io::Result<bool> {
    let given = PathBuf::from(&change.path);
    let _lock = if agent == Agent::Pi {
        match PiLock::take(&given) {
            Some(lock) => Some(lock),
            None => return Ok(false),
        }
    } else {
        None
    };
    write_unchanged(change)
}

/// [`write`] without an agent's lock: any file Roamgate edits in place
/// beside what its owner keeps there (the maki integration's).
pub fn write_unchanged(change: &Write) -> std::io::Result<bool> {
    let given = PathBuf::from(&change.path);
    let target = std::fs::canonicalize(&given).unwrap_or_else(|_| given.clone());
    let now = std::fs::read_to_string(&target).ok();
    if now != change.old {
        return Ok(false);
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(".roamgate-tmp");
    let temporary = target.with_file_name(name);
    std::fs::write(&temporary, change.new.as_bytes())?;
    match std::fs::metadata(&target) {
        Ok(meta) => std::fs::set_permissions(&temporary, meta.permissions())?,
        Err(_) => roamgate_base::private::set_mode(&temporary, 0o600)?,
    }
    std::fs::rename(&temporary, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(true)
}

/// One pass on this machine for `connection_id`'s list.
pub fn sync(
    list: &TrustList,
    connection_id: &str,
    places: &LocalPlaces,
    start: Option<&StartRequest>,
    now_ms: i64,
) -> Report {
    let layout = places.layout(start);
    let texts = read(&layout);
    let host = list.host(connection_id);
    let start = start.map(|request| {
        // Without Windows' `\\?\` in front: the agents' stores name a
        // folder as `C:\...`.
        let real = roamgate_base::paths::realpath(Path::new(&request.cwd))
            .ok()
            .map(|path| path.to_string_lossy().into_owned());
        let repo = repo_of(Path::new(real.as_deref().unwrap_or(&request.cwd)));
        Start {
            agent: request.agent,
            cwd: request.cwd.clone(),
            real,
            repo,
        }
    });
    let planned = plan::plan(
        &layout,
        &texts,
        &host.paths(),
        &host.removed,
        start.as_ref(),
    );
    finish(
        list,
        connection_id,
        &layout,
        planned,
        now_ms,
        |agent, change| write(agent, change).map_err(|error| error.to_string()),
    )
}

/// Applies a plan's writes and records what it found and forgot.
pub(crate) fn finish(
    list: &TrustList,
    connection_id: &str,
    layout: &Layout,
    planned: plan::Plan,
    now_ms: i64,
    mut apply: impl FnMut(Agent, &Write) -> Result<bool, String>,
) -> Report {
    let mut report = Report {
        covered: planned.covered,
        unreadable: planned.unreadable.clone(),
        ..Report::default()
    };
    for change in &planned.writes {
        let agent = layout
            .stores
            .iter()
            .find(|(_, path)| *path == change.path)
            .map(|(agent, _)| *agent)
            .unwrap_or(Agent::Claude);
        match apply(agent, change) {
            Ok(true) => report.written.push(change.path.clone()),
            Ok(false) => report
                .skipped
                .push((change.path.clone(), "changed meanwhile".into())),
            Err(error) => report.skipped.push((change.path.clone(), error)),
        }
    }
    if let Ok(added) = list.merge(connection_id, &planned.harvested, now_ms) {
        report.added = added;
    }
    if report.skipped.is_empty() && !planned.forgotten.is_empty() {
        let _ = list.forgotten(connection_id, &planned.forgotten);
    }
    report
}
