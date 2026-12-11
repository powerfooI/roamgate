//! maki's sessions: one append-only JSONL file each,
//! `<state>/maki/sessions/<id>.jsonl`, where `<state>` is
//! `$XDG_STATE_HOME` or `~/.local/state` (`~/.maki` on Windows). Its
//! records are `{"t": ...}`: a `header` first (`id`, `model`, `cwd`,
//! `created_at` in seconds), `msg` (one message in Anthropic's shape, no
//! id, no time), `out` (a tool call's display output), `sub_msg` (a
//! subagent's message) and `meta`, written again after every append (the
//! last one is the session's title, token usage and mode).
//! `sessions/cwd_latest.json` maps each directory to its latest session.
//!
//! Herdr reports a maki pane's agent and state from its screen, with no
//! session id, so a pane's session is its directory's newest one.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::files::AgentEnv;
use crate::js::{self, Obj, sv};
use crate::session::SessionFile;

/// maki's state directory: `$XDG_STATE_HOME/maki`, else
/// `~/.local/state/maki` (`~/.maki` on Windows, which has no state
/// directory).
pub fn maki_state_dir(env: &AgentEnv) -> PathBuf {
    let configured = env
        .var("XDG_STATE_HOME")
        .map(js::trim)
        .filter(|dir| Path::new(dir).is_absolute());
    match configured {
        Some(dir) => PathBuf::from(dir).join("maki"),
        None if cfg!(windows) => env.home.join(".maki"),
        None => env.home.join(".local").join("state").join("maki"),
    }
}

pub fn maki_sessions_root(env: &AgentEnv) -> PathBuf {
    maki_state_dir(env).join("sessions")
}

/// A maki session: its header's facts and its file.
#[derive(Debug, Clone)]
pub struct MakiSession {
    pub session_id: String,
    pub cwd: String,
    pub file: SessionFile,
}

/// A session's header (its first line), if it is one.
fn read_header(path: &Path) -> Option<Obj> {
    let file = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    let value = js::parse(line.trim_end())?;
    let header = value.as_object()?;
    (sv(header.get("t")) == "header").then(|| header.clone())
}

fn seconds_ms(value: Option<&Value>) -> Option<f64> {
    let seconds = value.and_then(Value::as_f64)?;
    (seconds.is_finite() && seconds > 0.0).then_some(seconds * 1000.0)
}

/// A session file, described from its header.
pub fn describe_maki_session_path(path: &Path) -> Option<MakiSession> {
    if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
        return None;
    }
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let header = read_header(path)?;
    let session_id = js::truthy(sv(header.get("id")))
        .map(str::to_owned)
        .or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })?;
    Some(MakiSession {
        session_id: session_id.clone(),
        cwd: sv(header.get("cwd")).to_owned(),
        file: SessionFile {
            path: path.to_string_lossy().into_owned(),
            mtime_ms: crate::paths::mtime_ms(&meta),
            size: Some(meta.len() as f64),
            session_id: Some(session_id),
            created_at_ms: seconds_ms(header.get("created_at")),
            model_name: js::truthy(sv(header.get("model"))).map(str::to_owned),
            ..Default::default()
        },
    })
}

fn safe_session_id(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['\\', '/', '\0'])
}

/// A session by its id.
pub fn find_maki_session_by_id(id: &str, root: &Path) -> Option<MakiSession> {
    if !safe_session_id(id) {
        return None;
    }
    describe_maki_session_path(&root.join(format!("{id}.jsonl")))
}

fn same_dir(a: &str, b: &str) -> bool {
    !a.is_empty() && crate::paths::resolve(a) == crate::paths::resolve(b)
}

/// Every session of a directory, newest first.
pub fn maki_sessions_for_cwd(cwd: &str, root: &Path) -> Vec<MakiSession> {
    if cwd.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<MakiSession> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| describe_maki_session_path(&entry.path()))
        .filter(|session| same_dir(&session.cwd, cwd))
        .collect();
    found.sort_by(|a, b| b.file.mtime_ms.total_cmp(&a.file.mtime_ms));
    found
}

/// The session `cwd_latest.json` names for a directory.
fn latest_for_cwd(cwd: &str, root: &Path) -> Option<MakiSession> {
    let text = std::fs::read_to_string(root.join("cwd_latest.json")).ok()?;
    let index = js::parse(&text)?;
    let index = index.as_object()?;
    let id = index.get(cwd).and_then(Value::as_str).or_else(|| {
        index
            .iter()
            .find(|(dir, _)| same_dir(dir, cwd))
            .and_then(|(_, id)| id.as_str())
    })?;
    find_maki_session_by_id(id, root).filter(|session| same_dir(&session.cwd, cwd))
}

/// A directory's session: the newest of the one `cwd_latest.json` names
/// and those whose header names the directory (a session not yet in the
/// index, or one resumed since).
pub fn find_maki_session_for_cwd(cwd: &str, root: &Path) -> Option<MakiSession> {
    if cwd.is_empty() {
        return None;
    }
    let latest = latest_for_cwd(cwd, root);
    let newest = maki_sessions_for_cwd(cwd, root).into_iter().next();
    match (latest, newest) {
        (Some(latest), Some(newest)) if newest.file.mtime_ms > latest.file.mtime_ms => Some(newest),
        (Some(latest), _) => Some(latest),
        (None, newest) => newest,
    }
}

/// A live session's lock (`maki acp`, maki 0.7) or log (the TUI, which
/// keeps it open to append), as `readlink` or `lsof -Fn` names it.
static SESSION_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[/\\]maki[/\\]sessions[/\\](?:locks[/\\]([A-Za-z0-9_-]+)|([A-Za-z0-9_-]+)\.jsonl)\s*$",
    )
    .unwrap()
});

/// The shell script that lists the files a process holds open, on Linux
/// (`/proc`) or macOS (`lsof`), one path a line.
pub fn open_files_script(pid: u32) -> String {
    format!(
        "for f in /proc/{pid}/fd/*; do readlink \"$f\"; done 2>/dev/null; \
         if command -v lsof >/dev/null 2>&1; then lsof -p {pid} -Fn 2>/dev/null; fi; true"
    )
}

/// The live session among a process's open files (the last one named:
/// its newest).
pub fn session_in_open_files(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .filter_map(|line| SESSION_FILE.captures(line))
        .find_map(|found| found.get(1).or_else(|| found.get(2)))
        .map(|found| found.as_str().to_owned())
}

/// The session one of these processes (a pane's foreground ones) holds
/// open on this machine: what tells two maki panes of one directory
/// apart, and a resumed session from the directory's newest.
pub fn live_maki_session(pids: &[u32]) -> Option<String> {
    pids.iter().find_map(|pid| {
        let listed = match std::fs::read_dir(format!("/proc/{pid}/fd")) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter_map(|entry| std::fs::read_link(entry.path()).ok())
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n"),
            Err(_) => std::process::Command::new("lsof")
                .args(["-p", &pid.to_string(), "-Fn"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                .unwrap_or_default(),
        };
        session_in_open_files(&listed)
    })
}

/// The last `meta` record of a session's records: its title, usage and
/// mode.
pub fn maki_last_meta(records: &[Obj]) -> Option<&Obj> {
    records
        .iter()
        .rev()
        .find(|record| sv(record.get("t")) == "meta")
}

/// The title maki gave a session (its last meta's).
pub fn maki_session_title(records: &[Obj]) -> Option<String> {
    maki_last_meta(records)
        .and_then(|meta| js::truthy(js::trim(sv(meta.get("title")))))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn a_process_s_live_session_is_the_last_lock_or_log_it_holds() {
        let linux = "/dev/null\n/home/u/.local/state/maki/sessions/ChvOld.jsonl\n/home/u/.local/state/maki/sessions/locks/ChvNew\n";
        assert_eq!(session_in_open_files(linux).as_deref(), Some("ChvNew"));
        let mac = "p42\nn/Users/u/.local/state/maki/sessions/ChvMac.jsonl\n";
        assert_eq!(session_in_open_files(mac).as_deref(), Some("ChvMac"));
        assert_eq!(session_in_open_files("/tmp/x\n"), None);
        assert!(open_files_script(42).contains("/proc/42/fd"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_process_s_open_session_log_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = dir.path().join("maki").join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let _held = std::fs::File::create(sessions.join("ChvHeld.jsonl")).unwrap();
        assert_eq!(
            live_maki_session(&[std::process::id()]).as_deref(),
            Some("ChvHeld")
        );
    }

    fn env(home: &Path, state: Option<&Path>) -> AgentEnv {
        let mut vars = HashMap::new();
        if let Some(state) = state {
            vars.insert(
                "XDG_STATE_HOME".to_owned(),
                state.to_string_lossy().into_owned(),
            );
        }
        AgentEnv {
            home: home.to_path_buf(),
            vars,
        }
    }

    fn session(root: &Path, id: &str, cwd: &str, age_secs: u64) {
        std::fs::create_dir_all(root).unwrap();
        let path = root.join(format!("{id}.jsonl"));
        std::fs::write(
            &path,
            format!(
                "{{\"t\":\"header\",\"v\":2,\"id\":\"{id}\",\"model\":\"igalia/kimi-k3\",\"cwd\":\"{cwd}\",\"created_at\":1797009301}}\n"
            ),
        )
        .unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    #[test]
    fn the_state_directory_follows_xdg_state_home() {
        let home = Path::new("/home/u");
        if !cfg!(windows) {
            assert_eq!(
                maki_sessions_root(&env(home, None)),
                PathBuf::from("/home/u/.local/state/maki/sessions")
            );
        }
        assert_eq!(
            maki_sessions_root(&env(home, Some(Path::new("/state")))),
            PathBuf::from("/state/maki/sessions")
        );
        // A relative XDG directory is ignored, as XDG says.
        let relative = env(home, Some(Path::new("state")));
        assert_ne!(
            maki_sessions_root(&relative),
            PathBuf::from("state/maki/sessions")
        );
    }

    #[test]
    fn a_session_is_described_from_its_header() {
        let dir = tempfile::tempdir().unwrap();
        session(dir.path(), "ChvKEvuSHHGgTLWM5Ku7w", "/work", 0);
        let found = find_maki_session_by_id("ChvKEvuSHHGgTLWM5Ku7w", dir.path()).unwrap();
        assert_eq!(found.cwd, "/work");
        assert_eq!(found.file.created_at_ms, Some(1_797_009_301_000.0));
        assert_eq!(found.file.model_name.as_deref(), Some("igalia/kimi-k3"));
        assert!(find_maki_session_by_id("../x", dir.path()).is_none());
        assert!(find_maki_session_by_id("missing", dir.path()).is_none());
    }

    #[test]
    fn a_directory_s_session_is_the_newest_of_the_index_s_and_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        session(root, "old", "/work", 120);
        session(root, "indexed", "/work", 60);
        session(root, "elsewhere", "/other", 0);
        std::fs::write(
            root.join("cwd_latest.json"),
            r#"{"/work":"indexed","/other":"elsewhere"}"#,
        )
        .unwrap();
        assert_eq!(
            find_maki_session_for_cwd("/work", root).unwrap().session_id,
            "indexed"
        );
        // A session started since, not yet in the index.
        session(root, "fresh", "/work", 0);
        assert_eq!(
            find_maki_session_for_cwd("/work", root).unwrap().session_id,
            "fresh"
        );
        assert_eq!(
            maki_sessions_for_cwd("/work", root)
                .iter()
                .map(|s| s.session_id.as_str())
                .collect::<Vec<_>>(),
            ["fresh", "indexed", "old"]
        );
        assert!(find_maki_session_for_cwd("/none", root).is_none());
        assert!(find_maki_session_for_cwd("", root).is_none());
    }

    #[test]
    fn the_title_is_the_last_meta_s() {
        let records: Vec<Obj> = [
            r#"{"t":"meta","title":"First"}"#,
            r#"{"t":"msg","d":{"role":"user","content":[]}}"#,
            r#"{"t":"meta","title":"Second"}"#,
        ]
        .iter()
        .map(|line| js::parse(line).unwrap().as_object().unwrap().clone())
        .collect();
        assert_eq!(maki_session_title(&records).as_deref(), Some("Second"));
        assert_eq!(maki_session_title(&[]), None);
    }
}
