//! Whether an agent runs on an account now: Roamgate must not rotate a
//! Codex chain under a running Codex (a refresh token is single use, so
//! that Codex's own later refresh would be refused as reused and its
//! session signed out).
//!
//! On Linux every process of the user is looked at: one whose environment
//! names the account's directory (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`, or an
//! agy account's `HOME`) runs on it, the agent or a tool it started. Where
//! another process's environment cannot be read (macOS, Windows), an
//! account Roamgate started an agent on within [`RECENT_LAUNCH_MS`] counts
//! as in use.

use std::path::Path;

use serde_json::{Map, json};

use crate::files::{read_object, state_dir, state_file, write_private};
use crate::{AccountAgent, agy_home};

/// How long after Roamgate started an agent on an account it counts as in
/// use where processes cannot be looked at.
pub const RECENT_LAUNCH_MS: i64 = 12 * 60 * 60 * 1000;

/// The variable and value that put a process on the account.
fn marker(agent: AccountAgent, dir: &Path) -> (&'static str, String) {
    match agent {
        AccountAgent::Claude => ("CLAUDE_CONFIG_DIR", dir.to_string_lossy().into_owned()),
        AccountAgent::Codex => ("CODEX_HOME", dir.to_string_lossy().into_owned()),
        AccountAgent::Agy => ("HOME", agy_home(dir).to_string_lossy().into_owned()),
    }
}

/// Notes that Roamgate starts an agent on the account now.
pub fn mark_launched(dir: &Path, now_ms: i64) {
    if let Ok(path) = state_file(dir, "launched.json") {
        let mut record = Map::new();
        record.insert("at".into(), json!(now_ms));
        let _ = write_private(&path, &record);
    }
}

fn launched_recently(dir: &Path, now_ms: i64) -> bool {
    read_object(&state_dir(dir).join("launched.json"))
        .and_then(|record| record.get("at")?.as_i64())
        .is_some_and(|at| now_ms - at < RECENT_LAUNCH_MS)
}

/// Whether a process environment (`NAME=value` entries, NUL separated)
/// puts the process on the account.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn environ_names(environ: &[u8], name: &str, values: &[String]) -> bool {
    environ.split(|byte| *byte == 0).any(|entry| {
        let Some(rest) = entry.strip_prefix(name.as_bytes()) else {
            return false;
        };
        let Some(value) = rest.strip_prefix(b"=") else {
            return false;
        };
        let value = String::from_utf8_lossy(value);
        let value = value.trim_end_matches('/');
        values
            .iter()
            .any(|wanted| wanted.trim_end_matches('/') == value)
    })
}

#[cfg(target_os = "linux")]
fn process_on(name: &str, values: &[String]) -> Option<bool> {
    let entries = std::fs::read_dir("/proc").ok()?;
    let own = std::process::id().to_string();
    Some(entries.filter_map(Result::ok).any(|entry| {
        let pid = entry.file_name();
        let pid = pid.to_string_lossy();
        if !pid.bytes().all(|byte| byte.is_ascii_digit()) || pid == own {
            return false;
        }
        std::fs::read(entry.path().join("environ"))
            .is_ok_and(|environ| environ_names(&environ, name, values))
    }))
}

#[cfg(not(target_os = "linux"))]
fn process_on(_name: &str, _values: &[String]) -> Option<bool> {
    None
}

/// Whether an agent runs on the account now (see the module).
pub fn in_use(agent: AccountAgent, dir: &Path, now_ms: i64) -> bool {
    let (name, value) = marker(agent, dir);
    let mut values = vec![value.clone()];
    if let Ok(real) = std::fs::canonicalize(&value) {
        values.push(real.to_string_lossy().into_owned());
    }
    // A Claude session runs on its own directory, linked to the account
    // (crate::session_dir).
    if agent == AccountAgent::Claude {
        values.extend(
            crate::session_dir::sessions_on(dir)
                .iter()
                .map(|session| session.to_string_lossy().into_owned()),
        );
    }
    match process_on(name, &values) {
        Some(found) => found,
        None => launched_recently(dir, now_ms),
    }
}

/// Whether a process runs on the session directory `dir`
/// (crate::session_dir); where that cannot be told, it counts as in use.
/// Elsewhere than Linux, the pane holder that started it still runs.
pub fn session_in_use(dir: &Path) -> bool {
    process_on("CLAUDE_CONFIG_DIR", &[dir.to_string_lossy().into_owned()])
        .or_else(|| crate::session_dir::holder_alive(dir))
        .unwrap_or(true)
}

/// Whether a process's command line runs `program` (its first or second
/// word, by its file name: a script's interpreter comes first).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn runs_program(cmdline: &[u8], program: &str) -> bool {
    cmdline.split(|byte| *byte == 0).take(2).any(|word| {
        let word = String::from_utf8_lossy(word);
        Path::new(word.as_ref())
            .file_name()
            .is_some_and(|name| name == program)
    })
}

/// Whether a Codex runs on the user's own configuration (`codex_home`):
/// a `codex` process with no `CODEX_HOME`, or that one. Only Linux can
/// tell; elsewhere none is seen.
pub fn own_codex_running(codex_home: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return false;
        };
        let own = std::process::id().to_string();
        let values = vec![codex_home.to_string_lossy().into_owned()];
        entries.filter_map(Result::ok).any(|entry| {
            let pid = entry.file_name();
            let pid = pid.to_string_lossy();
            if !pid.bytes().all(|byte| byte.is_ascii_digit()) || pid == own {
                return false;
            }
            let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
                return false;
            };
            if !runs_program(&cmdline, "codex") {
                return false;
            }
            let Ok(environ) = std::fs::read(entry.path().join("environ")) else {
                return false;
            };
            let has_home = environ
                .split(|byte| *byte == 0)
                .any(|entry| entry.starts_with(b"CODEX_HOME="));
            !has_home || environ_names(&environ, "CODEX_HOME", &values)
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = codex_home;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_environment_names_the_account_exactly() {
        let values = vec!["/d/acct".to_owned()];
        assert!(environ_names(
            b"A=1\0CODEX_HOME=/d/acct/\0",
            "CODEX_HOME",
            &values
        ));
        assert!(!environ_names(
            b"CODEX_HOME=/d/acct2\0",
            "CODEX_HOME",
            &values
        ));
        assert!(!environ_names(
            b"XCODEX_HOME=/d/acct\0",
            "CODEX_HOME",
            &values
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_running_process_on_the_account_is_seen() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("acct");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!in_use(AccountAgent::Codex, &dir, 0));
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .env("CODEX_HOME", &dir)
            .spawn()
            .unwrap();
        assert!(in_use(AccountAgent::Codex, &dir, 0));
        assert!(!in_use(AccountAgent::Claude, &dir, 0));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!in_use(AccountAgent::Codex, &dir, 0));
    }

    #[test]
    fn a_command_line_runs_codex_by_its_file_name() {
        assert!(runs_program(b"/usr/bin/codex\0exec\0", "codex"));
        assert!(runs_program(b"node\0/opt/bin/codex\0resume\0", "codex"));
        assert!(!runs_program(b"node\0/opt/x.js\0codex\0", "codex"));
        assert!(!runs_program(b"/usr/bin/codexer\0", "codex"));
    }

    #[test]
    fn a_recent_launch_counts_where_processes_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!launched_recently(temp.path(), 0));
        mark_launched(temp.path(), 1_000);
        assert!(launched_recently(temp.path(), 2_000));
        assert!(!launched_recently(temp.path(), 1_000 + RECENT_LAUNCH_MS));
    }
}
