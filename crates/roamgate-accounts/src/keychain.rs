//! Claude Code's macOS Keychain items, through Apple's `security` tool.
//!
//! Claude Code on macOS keeps its sign-in in the login Keychain, not in
//! `.credentials.json`: a generic password whose account is the login name
//! and whose service is `Claude Code-credentials` for a plain `claude`, or
//! `Claude Code-credentials-<sha256(config dir)[0:8]>` for one started with
//! `CLAUDE_CONFIG_DIR` (a session on an account). The item holds one JSON
//! object, Claude Code's `.credentials.json`: the sign-in
//! (`claudeAiOauth`) beside the MCP servers' logins (`mcpOAuth`) and keys
//! of Claude Code's own.
//!
//! Adapted from clauth (https://github.com/uwuclxdy/clauth, MIT licence,
//! Copyright (c) 2026 cloudy), src/keychain.rs, keeping its lessons:
//!
//! - Every write is a read-modify-write: only the sign-in is replaced, the
//!   MCP logins and the other keys of the item stay (`add-generic-password
//!   -U` replaces the whole object).
//! - `/usr/bin/security`, by its absolute path, rather than a library: the
//!   Keychain binds an "Always Allow" to the calling binary, and Apple's
//!   signed tool keeps it across Roamgate's updates. Claude Code shells out
//!   to the same tool.
//! - The secret goes through `security -i`'s standard input (a command line
//!   of at most 4096 bytes), off the process list; a longer item goes as an
//!   argument rather than be cut by `-i`'s line buffer.
//! - Each call has a deadline: a locked Keychain or an unanswered dialog
//!   must not hold Roamgate.
//! - A write is believed once read back byte for byte. Different bytes, or
//!   an item gone, are an error, the bytes read back kept first.
//! - Bytes that are not the JSON object Claude Code writes (an item cut
//!   short) are never overwritten unseen: they are kept in a 0600 file
//!   first.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::files::write_private_bytes;

/// The service a plain `claude` reads.
pub const SERVICE: &str = "Claude Code-credentials";

/// Apple's Keychain tool.
pub const SECURITY: &str = "/usr/bin/security";

/// The tool's file name, which [`run`]'s deadline message explains.
const SECURITY_NAME: &str = "security";

/// What names another `security` (a test's fake): the Keychain is then
/// used on any system.
pub const PROGRAM_ENV: &str = "ROAMGATE_SECURITY_PROGRAM";

/// File-backed account scenarios also run on macOS. Keep the simulated
/// home separate from the login Keychain of the user running the suite.
/// Like the fake OAuth endpoints, this is unavailable in release builds.
pub(crate) fn native_keychain() -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let file_fixture = roamgate_base::clock::TEST_CLOCK_HONOURED
        && std::env::var("ROAMGATE_TEST_CLAUDE_STORE").as_deref() == Ok("files");
    !file_fixture
}

/// The deadline of one `security` call.
pub const DEADLINE: Duration = Duration::from_secs(10);

/// The longest `security -i` command line, its newline included (clauth
/// measured the tool's 4096-byte buffer: a longer line is cut, and its
/// head still runs).
const STDIN_LINE_MAX: usize = 4096;

/// `errSecItemNotFound`'s exit code.
const NOT_FOUND: i32 = 44;

/// The service Claude Code reads for a `CLAUDE_CONFIG_DIR`: the bare one,
/// `-`, the first 8 hex digits of the SHA-256 of the directory's path.
pub fn namespaced_service(config_dir: &Path) -> String {
    let hash = Sha256::digest(config_dir.to_string_lossy().as_bytes());
    format!(
        "{SERVICE}-{:02x}{:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2], hash[3]
    )
}

/// The Keychain as `security` gives it.
#[derive(Clone, Debug)]
pub struct Keychain {
    program: PathBuf,
    /// The item's account: the login name, as Claude Code uses.
    account: String,
    deadline: Duration,
}

/// An item as read.
#[derive(Clone, PartialEq, Eq)]
pub enum Item {
    Absent,
    Object(Map<String, Value>),
    /// Bytes that are not a JSON object; never shown.
    Garbled(String),
}

impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Item::Absent => f.write_str("Absent"),
            Item::Object(_) => f.write_str("Object(..)"),
            Item::Garbled(raw) => write!(f, "Garbled({} bytes)", raw.len()),
        }
    }
}

/// What a write did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Put {
    /// The item already held it.
    Same,
    /// Written and read back the same.
    Written,
    /// Written, but it could not be read back (the tool's word only).
    Unverified(String),
}

impl Keychain {
    /// The Keychain of this machine's user: [`PROGRAM_ENV`]'s program, else
    /// [`SECURITY`]; None where there is no Keychain to use (not macOS, and
    /// no program named).
    pub fn of_env(var: &dyn Fn(&str) -> Option<String>) -> Option<Self> {
        let program = var(PROGRAM_ENV).filter(|program| !program.is_empty());
        if program.is_none() && !native_keychain() {
            return None;
        }
        // Claude Code's own fallback when there is no login name.
        let account = var("USER")
            .or_else(|| var("LOGNAME"))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "claude-code-user".to_owned());
        Some(Self {
            program: program.map_or_else(|| PathBuf::from(SECURITY), PathBuf::from),
            account,
            deadline: DEADLINE,
        })
    }

    pub fn new(program: impl Into<PathBuf>, account: &str) -> Self {
        Self {
            program: program.into(),
            account: account.to_owned(),
            deadline: DEADLINE,
        }
    }

    /// The item's bytes as `security -w` prints them; None when absent.
    pub fn read_raw(&self, service: &str) -> Result<Option<String>, String> {
        let output = run(
            Command::new(&self.program).args([
                "find-generic-password",
                "-s",
                service,
                "-a",
                &self.account,
                "-w",
            ]),
            None,
            self.deadline,
        )?;
        match output.code {
            Some(0) => String::from_utf8(output.stdout)
                .map(Some)
                .map_err(|_| "the Keychain item is not UTF-8".to_owned()),
            Some(NOT_FOUND) => Ok(None),
            _ => Err(refusal("read", &output)),
        }
    }

    /// The item, parsed.
    pub fn read(&self, service: &str) -> Result<Item, String> {
        Ok(match self.read_raw(service)? {
            None => Item::Absent,
            Some(raw) => match serde_json::from_str::<Value>(raw.trim_end()) {
                Ok(Value::Object(object)) => Item::Object(object),
                _ => Item::Garbled(raw),
            },
        })
    }

    fn write_raw(&self, service: &str, json: &str) -> Result<(), String> {
        if json.contains(['\n', '\r']) {
            return Err("a Keychain value is one line".into());
        }
        let line = format!(
            "add-generic-password -U -s {} -a {} -w {}\n",
            quote(service),
            quote(&self.account),
            quote(json)
        );
        let output = if line.len() <= STDIN_LINE_MAX {
            run(
                Command::new(&self.program).arg("-i"),
                Some(line.as_bytes()),
                self.deadline,
            )?
        } else {
            run(
                Command::new(&self.program).args([
                    "add-generic-password",
                    "-U",
                    "-s",
                    service,
                    "-a",
                    &self.account,
                    "-w",
                    json,
                ]),
                None,
                self.deadline,
            )?
        };
        if output.code == Some(0) {
            Ok(())
        } else {
            Err(refusal("write", &output))
        }
    }

    /// Removes the item at `service`; Ok when it was not there.
    pub fn delete(&self, service: &str) -> Result<(), String> {
        let output = run(
            Command::new(&self.program).args([
                "delete-generic-password",
                "-s",
                service,
                "-a",
                &self.account,
            ]),
            None,
            self.deadline,
        )?;
        match output.code {
            Some(0 | NOT_FOUND) => Ok(()),
            _ => Err(refusal("delete", &output)),
        }
    }

    /// Puts `keys` (the sign-in) in the item at `service`, keeping
    /// whatever else it holds; garbled bytes found there are kept in
    /// `quarantine` first. The write is read back.
    pub fn put(
        &self,
        service: &str,
        keys: &Map<String, Value>,
        quarantine: &Path,
        now_ms: i64,
    ) -> Result<Put, String> {
        let mut object = match self.read(service) {
            Ok(Item::Object(object)) => object,
            Ok(Item::Absent) => Map::new(),
            Ok(Item::Garbled(raw)) => {
                keep_garbled(quarantine, service, &raw, now_ms)?;
                Map::new()
            }
            // A Keychain that cannot be read is not written blind: the item
            // may hold MCP logins.
            Err(error) => return Err(error),
        };
        let before = object.clone();
        for (key, value) in keys {
            object.insert(key.clone(), value.clone());
        }
        if object == before && !before.is_empty() {
            return Ok(Put::Same);
        }
        let json = serde_json::to_string(&object).map_err(|error| error.to_string())?;
        self.write_raw(service, &json)?;
        match self.read_raw(service) {
            Ok(Some(back)) if back.trim_end() == json => Ok(Put::Written),
            Ok(Some(back)) => {
                let kept = keep_garbled(quarantine, service, &back, now_ms);
                Err(format!(
                    "the Keychain item {service} reads back other bytes than written{}",
                    kept.map(|path| format!(" (kept as {})", path.display()))
                        .unwrap_or_default()
                ))
            }
            Ok(None) => Err(format!(
                "the Keychain item {service} is not there after its write"
            )),
            Err(error) => Ok(Put::Unverified(error)),
        }
    }
}

/// Keeps an item's garbled bytes in a 0600 file under `dir`.
fn keep_garbled(dir: &Path, service: &str, raw: &str, now_ms: i64) -> Result<PathBuf, String> {
    roamgate_base::private::create_private_dir(dir).map_err(|error| error.to_string())?;
    let name = format!(
        "{}-{}.json",
        service.replace(['/', '\0', ' '], "_"),
        crate::own::stamp(now_ms)
    );
    let path = dir.join(name);
    write_private_bytes(&path, raw.as_bytes())
        .map_err(|error| format!("the garbled Keychain item could not be kept: {error}"))?;
    Ok(path)
}

/// `"..."` for `security -i`'s line reader.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) struct Ran {
    pub(crate) code: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn refusal(what: &str, output: &Ran) -> String {
    let said = String::from_utf8_lossy(&output.stderr);
    let line = said.lines().map(str::trim).find(|line| !line.is_empty());
    format!(
        "security could not {what} the Keychain item (exit {}{})",
        output
            .code
            .map_or_else(|| "by a signal".to_owned(), |code| code.to_string()),
        line.map(|line| format!(": {line}")).unwrap_or_default()
    )
}

/// Runs the tool with a deadline; both pipes drained while it runs.
pub(crate) fn run(
    command: &mut Command,
    stdin: Option<&[u8]>,
    deadline: Duration,
) -> Result<Ran, String> {
    let name = Path::new(command.get_program())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut child = command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{name} could not be run: {error}"))?;
    if let Some(bytes) = stdin {
        let written = child
            .stdin
            .take()
            .map(|mut pipe| pipe.write_all(bytes))
            .unwrap_or(Ok(()));
        if let Err(error) = written {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name}'s input could not be written: {error}"));
        }
    }
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let until = Instant::now() + deadline;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Ran {
                    code: status.code(),
                    stdout: stdout.join().unwrap_or_default(),
                    stderr: stderr.join().unwrap_or_default(),
                });
            }
            Ok(None) if Instant::now() >= until => {
                let _ = child.kill();
                let _ = child.wait();
                let why = if name == SECURITY_NAME {
                    " (a locked Keychain, or a dialog nobody answered)"
                } else {
                    ""
                };
                return Err(format!(
                    "{name} did not answer within {} s{why}",
                    deadline.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("{name} could not be waited for: {error}")),
        }
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A `security` keeping each item in a file of `store`, as the real
    /// one answers: `find-generic-password -w` (44 when absent),
    /// `add-generic-password -U`, and `-i` reading those lines. `GARBLE`
    /// in the store cuts the next write short.
    pub(crate) fn fake_security(dir: &Path) -> PathBuf {
        let store = dir.join("keychain");
        std::fs::create_dir_all(&store).unwrap();
        let program = dir.join("security");
        let script = format!(
            r#"#!/usr/bin/env python3
import os, sys, shlex
store = {store:?}
def path(service, account):
    return os.path.join(store, (service + "@" + account).replace("/", "_"))
def run(args, via="argv"):
    if args and args[0] == "-i":
        for line in sys.stdin:
            code = run(shlex.split(line), "stdin")
            if code:
                return code
        return 0
    cmd, rest = args[0], args[1:]
    opts = {{}}
    i = 0
    while i < len(rest):
        if rest[i] in ("-s", "-a") or (rest[i] == "-w" and cmd == "add-generic-password"):
            opts[rest[i]] = rest[i + 1]
            i += 2
        else:
            i += 1
    p = path(opts["-s"], opts["-a"])
    if cmd == "find-generic-password":
        if not os.path.exists(p):
            sys.stderr.write("security: SecKeychainSearchCopyNext: The specified item could not be found in the keychain.\n")
            return 44
        sys.stdout.write(open(p).read() + "\n")
        return 0
    if cmd == "delete-generic-password":
        if not os.path.exists(p):
            return 44
        os.remove(p)
        return 0
    if cmd == "add-generic-password":
        value = opts["-w"]
        if os.path.exists(os.path.join(store, "GARBLE")):
            os.remove(os.path.join(store, "GARBLE"))
            value = value[: len(value) // 2]
        with open(p, "w") as f:
            f.write(value)
        with open(os.path.join(store, "log"), "a") as f:
            f.write(cmd + " " + opts["-s"] + " " + via + "\n")
        return 0
    return 2
sys.exit(run(sys.argv[1:]))
"#
        );
        std::fs::write(&program, script).unwrap();
        roamgate_base::private::set_mode(&program, 0o755).unwrap();
        program
    }

    #[test]
    fn the_namespaced_service_is_claude_code_s() {
        // sha256("/Users/me/.claude-work") starts 5c3e...: what Claude Code
        // derives (clauth's pinned rule).
        let service = namespaced_service(Path::new("/tmp/x"));
        assert!(service.starts_with("Claude Code-credentials-"));
        assert_eq!(service.len(), SERVICE.len() + 9);
        let hash = Sha256::digest(b"/tmp/x");
        assert_eq!(
            service,
            format!(
                "{SERVICE}-{:02x}{:02x}{:02x}{:02x}",
                hash[0], hash[1], hash[2], hash[3]
            )
        );
    }

    #[test]
    fn a_put_keeps_the_mcp_logins_and_is_read_back() {
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(fake_security(temp.path()), "me");
        let quarantine = temp.path().join("q");
        assert_eq!(keychain.read(SERVICE).unwrap(), Item::Absent);
        keychain
            .write_raw(
                SERVICE,
                &json!({"mcpOAuth": {"gh": {"accessToken": "m"}}, "claudeAiOauth": {"refreshToken": "old"}}).to_string(),
            )
            .unwrap();
        let mut login = Map::new();
        login.insert("claudeAiOauth".into(), json!({"refreshToken": "new"}));
        assert_eq!(
            keychain.put(SERVICE, &login, &quarantine, 0).unwrap(),
            Put::Written
        );
        let Item::Object(item) = keychain.read(SERVICE).unwrap() else {
            panic!("an object");
        };
        assert_eq!(item["claudeAiOauth"]["refreshToken"], "new");
        assert_eq!(item["mcpOAuth"]["gh"]["accessToken"], "m");
        assert_eq!(
            keychain.put(SERVICE, &login, &quarantine, 0).unwrap(),
            Put::Same
        );
        // Through stdin, not the process list.
        let log = std::fs::read_to_string(temp.path().join("keychain/log")).unwrap();
        assert!(log.lines().all(|line| line.ends_with("stdin")), "{log}");
    }

    #[test]
    fn a_long_item_goes_as_an_argument_and_garbled_bytes_are_kept() {
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(fake_security(temp.path()), "me");
        let quarantine = temp.path().join("q");
        keychain
            .write_raw(SERVICE, "{\"claudeAiOauth\": {\"ref")
            .unwrap();
        let mut login = Map::new();
        login.insert(
            "claudeAiOauth".into(),
            json!({"refreshToken": "r", "pad": "x".repeat(5000)}),
        );
        assert_eq!(
            keychain.put(SERVICE, &login, &quarantine, 0).unwrap(),
            Put::Written
        );
        let kept: Vec<_> = std::fs::read_dir(&quarantine).unwrap().collect();
        assert_eq!(kept.len(), 1);
        let log = std::fs::read_to_string(temp.path().join("keychain/log")).unwrap();
        assert!(log.lines().last().unwrap().ends_with("argv"), "{log}");
        // A write cut short is an error, its bytes kept.
        std::fs::write(temp.path().join("keychain/GARBLE"), "").unwrap();
        login.insert("claudeAiOauth".into(), json!({"refreshToken": "r2"}));
        assert!(keychain.put(SERVICE, &login, &quarantine, 1000).is_err());
        assert_eq!(std::fs::read_dir(&quarantine).unwrap().count(), 2);
    }
}
