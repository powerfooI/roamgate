//! `session-file-access.ts`: how transcripts are read, on this machine or
//! over a connection's SSH (through a runner the caller gives: in the core,
//! the front's `host.run`).

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::LazyLock;
use std::sync::{Arc, Mutex};

use regex::Regex;
use roamgate_base::assets::{self, TemplateValue};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use crate::js;
use crate::session::SessionFile;
use crate::utils::basename;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const SESSION_FILE_TIMEOUT_MS: u64 = 15_000;
const SESSION_READ_TIMEOUT_MS: u64 = 60_000;
const KEPT_TEXT_BYTES: usize = 64 * 1024 * 1024;
const KEPT_TEXT_OVERLAP: usize = 4096;
/// How long stats wait for others to share one SSH command with.
pub const STAT_BATCH_WINDOW_MS: u64 = 25;
const STAT_BATCH_PATHS: usize = 64;
/// How many recent Codex transcripts a lookup lists at most.
pub const CODEX_RECENT_LIMIT: usize = 32;
/// The slack a recent listing allows a remote host's whole-second times.
const REMOTE_MTIME_SLACK_MS: f64 = 1000.0;
/// How long a remote transcript search that found nothing (or failed: a
/// loaded host timing it out) is not run again: an id with no transcript
/// on the host (another host's, one gone, one not written yet) was
/// searched for on every read of its pane, a burst of them at once.
pub const REMOTE_FIND_MISS: std::time::Duration = std::time::Duration::from_secs(15);

type FindAnswer = Result<Option<SessionFile>, String>;

/// The remote transcript searches in flight (one per search, its callers
/// sharing its answer) and those that found nothing lately.
#[derive(Default)]
struct Finds {
    in_flight: HashMap<String, Arc<tokio::sync::OnceCell<FindAnswer>>>,
    misses: HashMap<String, tokio::time::Instant>,
}

/// How a transcript is read (`AgentSessionFileAccess`).
pub trait SessionFiles: Send + Sync {
    fn remote(&self) -> bool;
    /// What reads the same files as this does, for caches to share what
    /// they derive from them (a large session's index); None: shared with
    /// no other.
    fn share_scope(&self) -> Option<&'static str> {
        None
    }
    fn stat_file<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Option<SessionFile>>>;
    fn read_text<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<String>>;
    fn read_prefix<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>>;
    fn read_tail<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>>;
    /// Whether large transcripts are read in ranges (`readRange`).
    fn has_range(&self) -> bool {
        true
    }
    fn read_range<'a>(
        &'a self,
        path: &'a str,
        start: u64,
        end: u64,
    ) -> BoxFut<'a, io::Result<Vec<u8>>>;
    fn read_download<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Vec<u8>>>;
    fn find_pi_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>>;
    fn find_pi_session_for_cwd<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>>;
    fn find_claude_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>>;
    fn find_claude_successor<'a>(
        &'a self,
        path: &'a str,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<String>>>;
    fn find_codex_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>>;
    /// Codex's transcripts in these day folders (`YYYY/MM/DD` under its
    /// sessions) changed at `since_ms` or later, newest first, at most
    /// [`CODEX_RECENT_LIMIT`]: where a session started or resumed lately
    /// writes, read without walking the tree.
    fn list_recent_codex_sessions<'a>(
        &'a self,
        _days: &'a [String],
        _since_ms: f64,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Every Claude transcript of a working directory's project folder
    /// (the user's own and the account profiles' on this machine), in no
    /// order: what Claude Code's /resume picks from.
    fn list_claude_sessions_for_cwd<'a>(
        &'a self,
        _cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Whether a transcript's file name is a Claude session's (`<uuid>.jsonl`),
/// not a side file of its project folder.
fn is_claude_session_name(name: &str) -> bool {
    name.strip_suffix(".jsonl")
        .is_some_and(valid_claude_session_id)
}

pub fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// A Codex session id, whole.
pub fn validate_codex_session_id(id: &str) -> io::Result<()> {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$").unwrap());
    if ID.is_match(id) {
        Ok(())
    } else {
        Err(other("Enter a complete Codex session ID."))
    }
}

fn valid_claude_session_id(id: &str) -> bool {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[0-9a-f-]{36}$").unwrap());
    ID.is_match(id)
}

/// The directory Pi keeps a working directory's sessions in.
pub fn pi_session_directory_name(cwd: &str) -> Option<String> {
    if !cwd.starts_with('/') || cwd.contains(['"', '$', '`', '\\', '\n']) {
        return None;
    }
    Some(format!("--{}--", cwd[1..].replace('/', "-")))
}

/// The environment the readers look agents' homes up in.
#[derive(Debug, Clone, Default)]
pub struct AgentEnv {
    pub home: PathBuf,
    pub vars: HashMap<String, String>,
}

impl AgentEnv {
    pub fn from_process() -> Self {
        Self {
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
            vars: std::env::vars().collect(),
        }
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }

    /// A configured directory (`~` and `~/` taken from home), or `default`.
    pub fn dir(&self, name: &str, default: impl FnOnce(&Path) -> PathBuf) -> PathBuf {
        let configured = self.var(name).map(js::trim).unwrap_or("");
        if configured.is_empty() {
            return default(&self.home);
        }
        if configured == "~" {
            return self.home.clone();
        }
        if let Some(rest) = configured.strip_prefix("~/") {
            return self.home.join(rest);
        }
        crate::paths::resolve(configured)
    }

    pub fn codex_home(&self) -> PathBuf {
        self.dir("CODEX_HOME", |home| home.join(".codex"))
    }

    /// Roamgate's data root for this environment, where account profiles
    /// keep their directories.
    pub fn data_root(&self) -> PathBuf {
        roamgate_accounts::data_root_of(&self.home, &|name| self.var(name).map(str::to_owned))
    }

    /// The session roots the account profiles of `agent` keep apart from
    /// the user's own (see [`roamgate_accounts::session_roots`]).
    pub fn account_session_roots(&self, agent: roamgate_accounts::AccountAgent) -> Vec<PathBuf> {
        roamgate_accounts::session_roots(&self.data_root(), agent)
    }

    pub fn pi_agent_dir(&self) -> PathBuf {
        self.dir("PI_CODING_AGENT_DIR", |home| home.join(".pi").join("agent"))
    }
}

/// A file's facts as Node's stat gives them.
pub fn session_file_of(path: &str, meta: &std::fs::Metadata) -> SessionFile {
    #[cfg(unix)]
    let (identity, change) = {
        use std::os::unix::fs::MetadataExt;
        let ctime = meta.ctime() as f64 * 1000.0 + meta.ctime_nsec() as f64 / 1e6;
        (
            format!("{}:{}", meta.dev(), meta.ino()),
            js::number_text(ctime),
        )
    };
    // The change time, as Node's ctimeMs; the modification time where it
    // cannot be read.
    #[cfg(not(unix))]
    let (identity, change) = (
        String::from("0:0"),
        js::number_text(
            roamgate_base::paths::change_time_ms(Path::new(path))
                .unwrap_or_else(|| crate::paths::mtime_ms(meta)),
        ),
    );
    SessionFile {
        path: path.to_owned(),
        mtime_ms: crate::paths::mtime_ms(meta),
        size: Some(meta.len() as f64),
        identity: Some(identity),
        change_token: Some(change),
        ..Default::default()
    }
}

/// A local file's facts, or None when it is not a file.
pub fn local_stat(path: &str) -> Option<SessionFile> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut file = session_file_of(path, &meta);
    // Antigravity writes live turns into a SQLite WAL before checkpointing the
    // main .db file; ignore empty 0-byte WAL files created on open/checkpoint.
    if path.ends_with(".db")
        && let Ok(wal) = std::fs::metadata(format!("{path}-wal"))
        && wal.is_file()
        && wal.len() > 0
    {
        file.mtime_ms = file.mtime_ms.max(crate::paths::mtime_ms(&wal));
        file.size = Some(meta.len() as f64 + wal.len() as f64);
    }
    Some(file)
}

/// Where this machine's Codex keeps sessions: the user's own (`sessions`,
/// `archived_sessions`), then the account profiles' that keep theirs.
fn local_codex_roots(env: &AgentEnv) -> Vec<PathBuf> {
    let home = env.codex_home();
    ["sessions", "archived_sessions"]
        .into_iter()
        .map(|directory| home.join(directory))
        .chain(roamgate_accounts::codex_session_dirs(&env.data_root()))
        .collect()
}

/// The files of a folder (not below it) whose name `keep` takes.
fn files_in(dir: &Path, keep: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| keep(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect()
}

/// The folders exactly three levels below a root (Codex's `YYYY/MM/DD`).
fn day_dirs(root: &Path) -> Vec<PathBuf> {
    let mut level = vec![root.to_path_buf()];
    for _ in 0..3 {
        level = level
            .iter()
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flat_map(|entries| entries.filter_map(Result::ok))
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
    }
    level
}

fn newest_path(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths.into_iter().max_by(|a, b| {
        let at = |path: &PathBuf| {
            std::fs::metadata(path)
                .map(|meta| crate::paths::mtime_ms(&meta))
                .unwrap_or(0.0)
        };
        at(a).total_cmp(&at(b))
    })
}

// Codex uses YYYY/MM/DD on the wire. Local paths also appear in session
// identities, so construct them with the same separators as read_dir.
fn local_day(root: &Path, day: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(day.split('/'));
    path
}

/// A Codex session's transcript under these roots: first in the day
/// folders its id's time names (a UUIDv7 id), then flat (archived), then in
/// every day folder, three levels down and never deeper.
pub fn find_local_codex_session(roots: &[PathBuf], id: &str) -> Option<PathBuf> {
    let named = |name: &str| crate::codex_layout::is_rollout_of(name, id);
    if let Some(ms) = crate::codex_layout::uuid_v7_ms(id) {
        let days = crate::codex_layout::days_around(ms);
        let found: Vec<PathBuf> = roots
            .iter()
            .flat_map(|root| {
                days.iter()
                    .flat_map(move |day| files_in(&local_day(root, day), &named))
            })
            .collect();
        if let Some(found) = newest_path(found) {
            return Some(found);
        }
    }
    let flat: Vec<PathBuf> = roots
        .iter()
        .flat_map(|root| files_in(root, &named))
        .collect();
    if let Some(found) = newest_path(flat) {
        return Some(found);
    }
    newest_path(
        roots
            .iter()
            .flat_map(|root| day_dirs(root))
            .flat_map(|dir| files_in(&dir, &named))
            .collect(),
    )
}

/// The rollouts of these day folders under the session roots changed at
/// `since_ms` or later, newest first.
pub fn list_local_recent_codex(
    roots: &[PathBuf],
    days: &[String],
    since_ms: f64,
) -> Vec<SessionFile> {
    let rollout = |name: &str| name.starts_with("rollout-") && name.ends_with(".jsonl");
    let mut found: Vec<SessionFile> = roots
        .iter()
        .flat_map(|root| {
            days.iter()
                .flat_map(move |day| files_in(&local_day(root, day), &rollout))
        })
        .filter_map(|path| local_stat(&path.to_string_lossy()))
        .filter(|file| file.mtime_ms >= since_ms)
        .collect();
    found.sort_by(|a, b| b.mtime_ms.total_cmp(&a.mtime_ms));
    found.truncate(CODEX_RECENT_LIMIT);
    found
}

/// This machine's transcripts.
#[derive(Debug, Clone, Default)]
pub struct LocalSessionFiles {
    pub env: AgentEnv,
}

fn read_range_sync(path: &str, start: u64, end: u64) -> io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    if end <= start {
        return Ok(Vec::new());
    }
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut out = Vec::new();
    file.take(end - start).read_to_end(&mut out)?;
    Ok(out)
}

fn blocking<'a, T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> BoxFut<'a, io::Result<T>> {
    Box::pin(async move {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(io::Error::other)?
    })
}

impl SessionFiles for LocalSessionFiles {
    fn remote(&self) -> bool {
        false
    }

    fn share_scope(&self) -> Option<&'static str> {
        Some("local")
    }

    fn stat_file<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        let path = path.to_owned();
        blocking(move || Ok(local_stat(&path)))
    }

    fn read_text<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<String>> {
        let path = path.to_owned();
        blocking(move || Ok(String::from_utf8_lossy(&std::fs::read(&path)?).into_owned()))
    }

    fn read_prefix<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let path = path.to_owned();
        blocking(move || read_range_sync(&path, 0, limit))
    }

    fn read_tail<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let path = path.to_owned();
        blocking(move || {
            let size = match std::fs::metadata(&path) {
                Ok(meta) => meta.len(),
                // A missing file reads as empty, as Bun's does.
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(error) => return Err(error),
            };
            read_range_sync(&path, size.saturating_sub(limit), size)
        })
    }

    fn read_range<'a>(
        &'a self,
        path: &'a str,
        start: u64,
        end: u64,
    ) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let path = path.to_owned();
        blocking(move || read_range_sync(&path, start, end))
    }

    fn read_download<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let path = path.to_owned();
        blocking(move || std::fs::read(&path))
    }

    fn find_pi_session_by_id<'a>(
        &'a self,
        _id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(async { Ok(None) })
    }

    fn find_pi_session_for_cwd<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        let dir = pi_session_directory_name(cwd)
            .map(|name| self.env.pi_agent_dir().join("sessions").join(name));
        blocking(move || {
            let Some(dir) = dir else { return Ok(None) };
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return Ok(None);
            };
            let mut newest: Option<SessionFile> = None;
            for entry in entries.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".jsonl") {
                    continue;
                }
                let path = dir.join(&name).to_string_lossy().into_owned();
                if let Some(file) = local_stat(&path)
                    && newest.as_ref().is_none_or(|n| file.mtime_ms > n.mtime_ms)
                {
                    newest = Some(file);
                }
            }
            Ok(newest)
        })
    }

    fn find_claude_session_by_id<'a>(
        &'a self,
        _id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(async { Ok(None) })
    }

    fn find_claude_successor<'a>(
        &'a self,
        path: &'a str,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<String>>> {
        let (path, id) = (path.to_owned(), id.to_owned());
        Box::pin(async move {
            if cfg!(windows) || !valid_claude_session_id(&id) {
                return Ok(None);
            }
            // Through the runner: at its deadline the shell's pipeline
            // (its find and greps) goes with it.
            let output = roamgate_exec::process::ProcessRunner::system()
                .run(
                    &roamgate_exec::process::Command::new([
                        "sh",
                        "-c",
                        assets::CLAUDE_SUCCESSOR_SH,
                    ])
                    .env("f", path.as_str())
                    .env("id", id.as_str())
                    .timeout(std::time::Duration::from_millis(SESSION_FILE_TIMEOUT_MS)),
                )
                .await
                .map_err(|error| match error {
                    roamgate_exec::process::ExecError::TimedOut { .. } => {
                        other("claude successor search timed out")
                    }
                    error => other(error.to_string()),
                })?;
            let found = js::trim(&String::from_utf8_lossy(&output.stdout)).to_owned();
            Ok((!found.is_empty()).then_some(found))
        })
    }

    fn find_codex_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        let id = id.to_owned();
        let roots = local_codex_roots(&self.env);
        blocking(move || {
            validate_codex_session_id(&id)?;
            Ok(find_local_codex_session(&roots, &id.to_ascii_lowercase())
                .and_then(|p| local_stat(&p.to_string_lossy())))
        })
    }

    fn list_recent_codex_sessions<'a>(
        &'a self,
        days: &'a [String],
        since_ms: f64,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        let roots: Vec<PathBuf> = local_codex_roots(&self.env)
            .into_iter()
            .filter(|root| root.file_name().is_some_and(|name| name == "sessions"))
            .collect();
        let days = days.to_vec();
        blocking(move || Ok(list_local_recent_codex(&roots, &days, since_ms)))
    }
    fn list_claude_sessions_for_cwd<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        let name = crate::registry::claude_project_dir_name(cwd);
        let mut roots = vec![self.env.home.join(".claude").join("projects")];
        roots.extend(
            self.env
                .account_session_roots(roamgate_accounts::AccountAgent::Claude),
        );
        blocking(move || {
            let mut found = Vec::new();
            for dir in roots.iter().map(|root| root.join(&name)) {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.filter_map(Result::ok) {
                    let file_name = entry.file_name().to_string_lossy().into_owned();
                    if !is_claude_session_name(&file_name) {
                        continue;
                    }
                    let path = dir.join(&file_name).to_string_lossy().into_owned();
                    if let Some(file) = local_stat(&path) {
                        found.push(file);
                    }
                }
            }
            Ok(found)
        })
    }
}

// ---------------------------------------------------------------- remote

/// What a command run on the host gave.
#[derive(Debug, Clone, Default)]
pub struct RunOutput {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Runs a command on the connection's host (its SSH): in the core, the
/// front's `host.run`.
pub trait HostRunner: Send + Sync {
    fn run(&self, argv: Vec<String>, timeout_ms: u64) -> BoxFut<'_, Result<RunOutput, String>>;
}

fn failure(output: &RunOutput, what: &str) -> io::Error {
    let text = if !output.stderr.is_empty() {
        output.stderr.clone()
    } else if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        format!("{what} exited {}", output.code)
    };
    other(js::head16(js::trim(&text), 1000))
}

fn parse_remote_metadata(text: &str) -> Option<SessionFile> {
    let line = js::trim(text);
    let mut parts = line.split('\t');
    let (size, mtime, raw_path) = (parts.next()?, parts.next()?, parts.next()?);
    let identity = parts.next().map(str::to_owned);
    let change = parts.next().map(str::to_owned);
    if raw_path.is_empty() {
        return None;
    }
    let decoded = base64_decode(raw_path)?;
    let path = String::from_utf8_lossy(&decoded).into_owned();
    if path.is_empty() {
        return None;
    }
    let size = js::number_from_text(size);
    let mtime = js::number_from_text(mtime);
    if !size.is_finite() || !mtime.is_finite() {
        return None;
    }
    Some(SessionFile {
        path,
        size: Some(size),
        mtime_ms: mtime * 1000.0,
        identity,
        change_token: change,
        ..Default::default()
    })
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

type StatWaiter = oneshot::Sender<io::Result<Option<SessionFile>>>;

struct StatBatch {
    /// Which batch this is: a timer sends only its own.
    id: u64,
    paths: Vec<(String, Vec<StatWaiter>)>,
}

struct Kept {
    identity: String,
    bytes: Vec<u8>,
}

/// A connection's transcripts over its SSH.
pub struct RemoteSessionFiles {
    runner: Arc<dyn HostRunner>,
    kept_budget: usize,
    batch: Arc<Mutex<Option<StatBatch>>>,
    batches: std::sync::atomic::AtomicU64,
    kept: Mutex<(Vec<(String, Kept)>, usize)>,
    finds: Mutex<Finds>,
}

impl RemoteSessionFiles {
    pub fn new(runner: Arc<dyn HostRunner>) -> Arc<Self> {
        Self::with_budget(runner, KEPT_TEXT_BYTES)
    }

    /// With `kept_budget` bytes of transcripts kept in all.
    pub fn with_budget(runner: Arc<dyn HostRunner>, kept_budget: usize) -> Arc<Self> {
        Arc::new(Self {
            runner,
            kept_budget,
            batch: Arc::new(Mutex::new(None)),
            batches: std::sync::atomic::AtomicU64::new(0),
            kept: Mutex::new((Vec::new(), 0)),
            finds: Mutex::default(),
        })
    }

    async fn run_remote(&self, command: String, timeout_ms: u64) -> io::Result<Vec<u8>> {
        let output = self
            .runner
            .run(vec!["bash".into(), "-lc".into(), command], timeout_ms)
            .await
            .map_err(other)?;
        if output.code != 0 {
            return Err(failure(&output, "remote session command"));
        }
        Ok(output.stdout)
    }

    async fn flush_stats(runner: Arc<dyn HostRunner>, batch: StatBatch) {
        let mut argv = vec![
            "bash".into(),
            "-c".into(),
            assets::STAT_BATCH_SH.into(),
            "stat".into(),
        ];
        argv.extend(batch.paths.iter().map(|(path, _)| path.clone()));
        let result = runner.run(argv, SESSION_FILE_TIMEOUT_MS).await;
        match result {
            Ok(output) if output.code == 0 => {
                let text = String::from_utf8_lossy(&output.stdout).into_owned();
                let lines: Vec<&str> = text.split('\n').collect();
                for (index, (path, waiters)) in batch.paths.into_iter().enumerate() {
                    let line = lines.get(index).copied().unwrap_or("");
                    let answer = || -> io::Result<Option<SessionFile>> {
                        if line == "-" {
                            return Ok(None);
                        }
                        if let Some(rest) = line.strip_prefix('+') {
                            return match parse_remote_metadata(rest) {
                                Some(file) if file.path == path => Ok(Some(file)),
                                _ => Err(other("remote session stat answered badly")),
                            };
                        }
                        Err(other(format!("remote session stat failed: {path}")))
                    };
                    for waiter in waiters {
                        let _ = waiter.send(answer());
                    }
                }
            }
            Ok(output) => {
                let message = failure(&output, "remote session stat").to_string();
                for (_, waiters) in batch.paths {
                    for waiter in waiters {
                        let _ = waiter.send(Err(other(message.clone())));
                    }
                }
            }
            Err(error) => {
                for (_, waiters) in batch.paths {
                    for waiter in waiters {
                        let _ = waiter.send(Err(other(error.clone())));
                    }
                }
            }
        }
    }

    /// The newest transcript of `globs` under `root` (a search the host
    /// runs once for all its callers at a time, not again for
    /// [`REMOTE_FIND_MISS`] when it found nothing).
    async fn find_remote(
        &self,
        id: &str,
        root: &str,
        globs: &str,
        label: &str,
    ) -> io::Result<Option<SessionFile>> {
        let key = format!("{root}\0{globs}\0{id}");
        let cell = {
            let mut finds = self.finds.lock().unwrap();
            let now = tokio::time::Instant::now();
            finds
                .misses
                .retain(|_, at| now.duration_since(*at) < REMOTE_FIND_MISS);
            if finds.misses.contains_key(&key) {
                return Ok(None);
            }
            finds.in_flight.entry(key.clone()).or_default().clone()
        };
        let answer = cell
            .get_or_init(|| async {
                let answer = self
                    .search_remote(id, root, globs, label)
                    .await
                    .map_err(|error| error.to_string());
                if !matches!(answer, Ok(Some(_))) {
                    self.finds
                        .lock()
                        .unwrap()
                        .misses
                        .insert(key.clone(), tokio::time::Instant::now());
                }
                answer
            })
            .await
            .clone();
        {
            let mut finds = self.finds.lock().unwrap();
            if finds
                .in_flight
                .get(&key)
                .is_some_and(|current| Arc::ptr_eq(current, &cell))
            {
                finds.in_flight.remove(&key);
            }
        }
        answer.map_err(other)
    }

    async fn search_remote(
        &self,
        id: &str,
        root: &str,
        globs: &str,
        label: &str,
    ) -> io::Result<Option<SessionFile>> {
        let quote = roamgate_exec::quote::shell_quote;
        let command = assets::fill_template(
            assets::FIND_SESSION_SH,
            &[
                ("id", TemplateValue::from(quote(id))),
                ("root", TemplateValue::from(root.to_owned())),
                ("globs", TemplateValue::from(globs.to_owned())),
            ],
        )
        .map_err(|e| other(e.to_string()))?;
        let output = self
            .runner
            .run(
                vec!["bash".into(), "-lc".into(), command],
                SESSION_FILE_TIMEOUT_MS,
            )
            .await
            .map_err(other)?;
        if output.code == 44 {
            return Ok(None);
        }
        if output.code != 0 {
            return Err(failure(&output, &format!("remote {label} session search")));
        }
        Ok(parse_remote_metadata(&String::from_utf8_lossy(
            &output.stdout,
        )))
    }

    fn forget(kept: &mut (Vec<(String, Kept)>, usize), path: &str) {
        if let Some(at) = kept.0.iter().position(|(p, _)| p == path) {
            let (_, old) = kept.0.remove(at);
            kept.1 -= old.bytes.len();
        }
    }

    async fn read_remote_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        for _ in 0..2 {
            let old = {
                let kept = self.kept.lock().unwrap();
                kept.0
                    .iter()
                    .find(|(p, _)| p == path)
                    .map(|(_, k)| (k.identity.clone(), k.bytes.clone()))
            };
            let overlap = old
                .as_ref()
                .map_or(0, |(_, b)| KEPT_TEXT_OVERLAP.min(b.len()));
            let quote = roamgate_exec::quote::shell_quote;
            let known_bytes = old.as_ref().map_or(0, |(_, b)| b.len());
            let command = assets::fill_template(
                assets::READ_SESSION_TAIL_SH,
                &[
                    ("path", TemplateValue::from(quote(path))),
                    (
                        "known",
                        TemplateValue::from(quote(match &old {
                            Some((identity, _)) if overlap > 0 => identity,
                            _ => "",
                        })),
                    ),
                    ("known_bytes", TemplateValue::from(known_bytes.to_string())),
                    (
                        "known_sha256",
                        TemplateValue::from(quote(
                            &old.as_ref()
                                .map_or(String::new(), |(_, b)| hex::encode(Sha256::digest(b))),
                        )),
                    ),
                    (
                        "tail_from",
                        TemplateValue::from((known_bytes as i64 - overlap as i64 + 1).to_string()),
                    ),
                ],
            )
            .map_err(|e| other(e.to_string()))?;
            let output = self.run_remote(command, SESSION_READ_TIMEOUT_MS).await?;
            let newline = output.iter().position(|&b| b == b'\n');
            let head = String::from_utf8_lossy(&output[..newline.unwrap_or(0)]).into_owned();
            let mut fields = head.split('\t');
            let identity = fields.next().unwrap_or("").to_owned();
            let mode = fields.next().unwrap_or("");
            let body = &output[newline.map_or(0, |n| n + 1)..];
            let bytes = if mode == "tail" {
                let Some((_, old_bytes)) = &old else {
                    Self::forget(&mut self.kept.lock().unwrap(), path);
                    continue;
                };
                let seen = &old_bytes[old_bytes.len() - overlap..];
                if body.len() < overlap || &body[..overlap] != seen {
                    Self::forget(&mut self.kept.lock().unwrap(), path);
                    continue;
                }
                let mut all = old_bytes.clone();
                all.extend_from_slice(&body[overlap..]);
                all
            } else {
                body.to_vec()
            };
            let mut kept = self.kept.lock().unwrap();
            Self::forget(&mut kept, path);
            if !identity.is_empty() && bytes.len() <= self.kept_budget {
                kept.1 += bytes.len();
                kept.0.push((
                    path.to_owned(),
                    Kept {
                        identity,
                        bytes: bytes.clone(),
                    },
                ));
                while kept.1 > self.kept_budget && !kept.0.is_empty() {
                    let (_, gone) = kept.0.remove(0);
                    kept.1 -= gone.bytes.len();
                }
            }
            return Ok(bytes);
        }
        Err(other("remote transcript changed while reading"))
    }
}

impl SessionFiles for RemoteSessionFiles {
    fn remote(&self) -> bool {
        true
    }

    fn stat_file<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        let (send, receive) = oneshot::channel();
        {
            let mut slot = self.batch.lock().unwrap();
            if slot.is_none() {
                let id = self
                    .batches
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                *slot = Some(StatBatch {
                    id,
                    paths: Vec::new(),
                });
                let batch = self.batch.clone();
                let runner = self.runner.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(STAT_BATCH_WINDOW_MS))
                        .await;
                    let taken = {
                        let mut slot = batch.lock().unwrap();
                        if slot.as_ref().is_some_and(|b| b.id == id) {
                            slot.take()
                        } else {
                            None
                        }
                    };
                    if let Some(taken) = taken {
                        Self::flush_stats(runner, taken).await;
                    }
                });
            }
            let batch = slot.as_mut().unwrap();
            match batch.paths.iter_mut().find(|(p, _)| p == path) {
                Some((_, waiters)) => waiters.push(send),
                None => batch.paths.push((path.to_owned(), vec![send])),
            }
            if batch.paths.len() >= STAT_BATCH_PATHS {
                let full = slot.take().unwrap();
                let runner = self.runner.clone();
                tokio::spawn(Self::flush_stats(runner, full));
            }
        }
        Box::pin(async move {
            receive
                .await
                .map_err(|_| other("remote session stat dropped"))?
        })
    }

    fn read_text<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<String>> {
        Box::pin(async move {
            Ok(String::from_utf8_lossy(&self.read_remote_bytes(path).await?).into_owned())
        })
    }

    fn read_prefix<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let quote = roamgate_exec::quote::shell_quote;
        let command = format!("set -eu\nhead -c {} {}", limit.max(1), quote(path));
        Box::pin(self.run_remote(command, SESSION_FILE_TIMEOUT_MS))
    }

    fn read_tail<'a>(&'a self, path: &'a str, limit: u64) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let quote = roamgate_exec::quote::shell_quote;
        let command = format!("set -eu\ntail -c {} {}", limit.max(1), quote(path));
        Box::pin(self.run_remote(command, SESSION_FILE_TIMEOUT_MS))
    }

    fn read_range<'a>(
        &'a self,
        path: &'a str,
        start: u64,
        end: u64,
    ) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let quote = roamgate_exec::quote::shell_quote;
        let length = end as i64 - start as i64;
        let command = format!(
            "set -eu\ntail -c +{} {} | head -c {length}",
            start + 1,
            quote(path)
        );
        Box::pin(async move {
            if length <= 0 {
                return Ok(Vec::new());
            }
            self.run_remote(command, SESSION_READ_TIMEOUT_MS).await
        })
    }

    fn read_download<'a>(&'a self, path: &'a str) -> BoxFut<'a, io::Result<Vec<u8>>> {
        let quote = roamgate_exec::quote::shell_quote;
        Box::pin(self.run_remote(
            format!("set -eu\ncat {}", quote(path)),
            SESSION_FILE_TIMEOUT_MS,
        ))
    }

    fn find_pi_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(self.find_remote(
            id,
            "${PI_CODING_AGENT_DIR:-$HOME/.pi/agent}/sessions",
            "\"$root\"/*/\"$id.jsonl\" \"$root\"/*/*_\"$id.jsonl\"",
            "Pi",
        ))
    }

    fn find_pi_session_for_cwd<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(async move {
            let Some(name) = pi_session_directory_name(cwd) else {
                return Ok(None);
            };
            self.find_remote(
                "",
                &format!("${{PI_CODING_AGENT_DIR:-$HOME/.pi/agent}}/sessions/{name}"),
                "\"$root\"/*.jsonl",
                "Pi",
            )
            .await
        })
    }

    fn find_claude_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(async move {
            if !valid_claude_session_id(id) {
                return Ok(None);
            }
            self.find_remote(
                id,
                "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects",
                "\"$root\"/*/\"$id.jsonl\"",
                "Claude",
            )
            .await
        })
    }

    fn find_claude_successor<'a>(
        &'a self,
        path: &'a str,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<String>>> {
        Box::pin(async move {
            if !valid_claude_session_id(id) {
                return Ok(None);
            }
            let quote = roamgate_exec::quote::shell_quote;
            let command = format!(
                "f={}\nid={}\n{}",
                quote(path),
                quote(id),
                assets::CLAUDE_SUCCESSOR_SH
            );
            let found = self.run_remote(command, SESSION_FILE_TIMEOUT_MS).await?;
            let found = js::trim(&String::from_utf8_lossy(&found)).to_owned();
            Ok((!found.is_empty()).then_some(found))
        })
    }

    fn find_codex_session_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFut<'a, io::Result<Option<SessionFile>>> {
        Box::pin(async move {
            validate_codex_session_id(id)?;
            let id = id.to_ascii_lowercase();
            let root = "${CODEX_HOME:-$HOME/.codex}";
            // The day folders its id's time names first (a UUIDv7 id): a
            // glob of three folders.
            if let Some(ms) = crate::codex_layout::uuid_v7_ms(&id) {
                let globs = crate::codex_layout::days_around(ms)
                    .iter()
                    .map(|day| format!("\"$root\"/sessions/{day}/rollout-*-\"$id\".jsonl"))
                    .collect::<Vec<_>>()
                    .join(" ");
                if let Some(found) = self.find_remote(&id, root, &globs, "Codex").await? {
                    return Ok(Some(found));
                }
            }
            // Then archived (flat) and every day folder, three levels down:
            // globs, never a walk of the tree.
            self.find_remote(
                &id,
                root,
                "\"$root\"/archived_sessions/rollout-*-\"$id\".jsonl \
                 \"$root\"/sessions/*/*/*/rollout-*-\"$id\".jsonl",
                "Codex",
            )
            .await
        })
    }

    fn list_recent_codex_sessions<'a>(
        &'a self,
        days: &'a [String],
        since_ms: f64,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        Box::pin(async move {
            // One listing of each day folder, in a subshell of its own (a
            // missing folder ends only its own).
            let mut parts = Vec::new();
            for day in days {
                if !day.bytes().all(|b| b.is_ascii_digit() || b == b'/') {
                    continue;
                }
                let listing = assets::fill_template(
                    assets::LIST_SESSIONS_SH,
                    &[
                        (
                            "dir",
                            TemplateValue::from(format!(
                                "${{CODEX_HOME:-$HOME/.codex}}/sessions/{day}"
                            )),
                        ),
                        ("suffix", TemplateValue::from(".jsonl".to_owned())),
                    ],
                )
                .map_err(|e| other(e.to_string()))?;
                parts.push(format!("(\n{listing}\n)"));
            }
            if parts.is_empty() {
                return Ok(Vec::new());
            }
            let listed = self
                .run_remote(parts.join("\n"), SESSION_FILE_TIMEOUT_MS)
                .await?;
            let mut found: Vec<SessionFile> = String::from_utf8_lossy(&listed)
                .lines()
                .filter_map(parse_remote_metadata)
                .filter(|file| basename(&file.path).starts_with("rollout-"))
                // Whole seconds there.
                .filter(|file| file.mtime_ms + REMOTE_MTIME_SLACK_MS >= since_ms)
                .collect();
            found.sort_by(|a, b| b.mtime_ms.total_cmp(&a.mtime_ms));
            found.truncate(CODEX_RECENT_LIMIT);
            Ok(found)
        })
    }

    fn list_claude_sessions_for_cwd<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFut<'a, io::Result<Vec<SessionFile>>> {
        Box::pin(async move {
            let name = crate::registry::claude_project_dir_name(cwd);
            let command = assets::fill_template(
                assets::LIST_SESSIONS_SH,
                &[
                    (
                        "dir",
                        TemplateValue::from(format!(
                            "${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}/projects/{name}"
                        )),
                    ),
                    ("suffix", TemplateValue::from(".jsonl".to_owned())),
                ],
            )
            .map_err(|e| other(e.to_string()))?;
            let listed = self.run_remote(command, SESSION_FILE_TIMEOUT_MS).await?;
            Ok(String::from_utf8_lossy(&listed)
                .lines()
                .filter_map(parse_remote_metadata)
                .filter(|file| is_claude_session_name(basename(&file.path)))
                .collect())
        })
    }
}

/// The base name of a transcript without `.jsonl`.
pub fn session_name(path: &str) -> String {
    basename(path)
        .strip_suffix(".jsonl")
        .unwrap_or(basename(path))
        .to_owned()
}

#[cfg(test)]
mod tests;
