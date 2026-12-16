//! Moving from clauth: what `~/.clauth` holds (its profiles, their chain
//! and settings, whether each is signed in) and its import as account
//! profiles. Nothing under `~/.clauth` is ever written or removed.
//!
//! The layout is clauth's (https://github.com/uwuclxdy/clauth, MIT
//! licence, Copyright (c) 2026 cloudy): `profiles.toml` (`active_profile`,
//! `profiles`, `fallback_chain`, `walk_order`), `codex-profiles.toml`
//! (`profiles`, `fallback_chain`), and per profile `profiles/<name>/`
//! with `config.toml` (`fallback_threshold`, `weekly_threshold`,
//! `preferred`, `preferred_days`, `last_resort`, `base_url`, `harness`)
//! and its sign-in: `credentials.json` (Claude Code's format) or, for a
//! Codex profile, `auth.json`. Its daemon's pid is in `clauthd.pid`.
//!
//! While clauth runs, two managers must never refresh one OAuth chain (D9):
//! an imported account's sign-in is a link to clauth's own file, which
//! Roamgate only reads (never refreshes, signs out or rewrites) until the
//! user takes it over.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::files::{read_object, state_dir, state_file, write_private, write_private_bytes};
use crate::{AccountAgent, account_dir};

/// One clauth profile, as an import offers it (no secret).
#[derive(Clone, Debug, PartialEq)]
pub struct ClauthAccount {
    pub name: String,
    /// `claude` or `codex`.
    pub agent: AccountAgent,
    /// Signed in in clauth (a sign-in file with a refresh token).
    pub signed_in: bool,
    /// An API-key endpoint profile: not an account, not imported.
    pub api_key: bool,
    pub fallback_threshold: Option<f64>,
    pub weekly_threshold: Option<f64>,
    pub preferred: bool,
    /// 0 (Sunday) to 6.
    pub preferred_days: Vec<u8>,
    pub last_resort: bool,
    /// clauth's own file holding its sign-in.
    pub credentials: PathBuf,
}

/// What `~/.clauth` holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClauthScan {
    pub dir: PathBuf,
    /// Claude profiles first, then Codex ones.
    pub accounts: Vec<ClauthAccount>,
    /// clauth's chain: Claude's `fallback_chain`, then Codex's.
    pub chain: Vec<String>,
    /// `active_profile`.
    pub active: Option<String>,
    /// `walk_order`, as Roamgate names it.
    pub walk: Option<&'static str>,
    pub daemon_running: bool,
}

fn read_toml(path: &Path) -> Option<toml::Table> {
    std::fs::read_to_string(path)
        .ok()?
        .parse::<toml::Table>()
        .ok()
}

fn strings(table: &toml::Table, key: &str) -> Vec<String> {
    table
        .get(key)
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn number(table: &toml::Table, key: &str) -> Option<f64> {
    let value = table.get(key)?;
    value
        .as_float()
        .or_else(|| value.as_integer().map(|n| n as f64))
}

/// A day as chrono reads it (full or three-letter name, any case).
fn weekday(name: &str) -> Option<u8> {
    let name = name.trim().to_lowercase();
    ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]
        .iter()
        .position(|day| name == *day || (name.len() > 3 && name.starts_with(day)))
        .map(|day| day as u8)
}

/// Whether the daemon named in `clauthd.pid` runs (Linux: its /proc entry;
/// elsewhere the file being there counts).
pub(crate) fn daemon_running(dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("clauthd.pid")) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return false;
    };
    if cfg!(target_os = "linux") {
        Path::new("/proc").join(pid.to_string()).exists()
    } else {
        true
    }
}

/// Whether a sign-in file holds a refresh token (never read further).
fn holds_sign_in(path: &Path, agent: AccountAgent) -> bool {
    let Some(file) = read_object(path) else {
        return false;
    };
    let token = match agent {
        AccountAgent::Codex => file.get("tokens").and_then(|t| t.get("refresh_token")),
        _ => file
            .get("claudeAiOauth")
            .and_then(|oauth| oauth.get("refreshToken")),
    };
    token
        .and_then(Value::as_str)
        .is_some_and(|token| !token.is_empty())
}

fn account(dir: &Path, name: &str, agent: AccountAgent) -> ClauthAccount {
    let profile = dir.join("profiles").join(name);
    let config = read_toml(&profile.join("config.toml")).unwrap_or_default();
    let agent = match config.get("harness").and_then(toml::Value::as_str) {
        Some("codex") => AccountAgent::Codex,
        _ => agent,
    };
    let credentials = profile.join(match agent {
        AccountAgent::Codex => "auth.json",
        _ => "credentials.json",
    });
    let flag = |key: &str| {
        config
            .get(key)
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    };
    let mut days = Vec::new();
    for day in strings(&config, "preferred_days")
        .iter()
        .filter_map(|day| weekday(day))
    {
        if !days.contains(&day) {
            days.push(day);
        }
    }
    ClauthAccount {
        name: name.to_owned(),
        agent,
        signed_in: holds_sign_in(&credentials, agent),
        api_key: config.get("base_url").is_some() || config.get("api_key").is_some(),
        fallback_threshold: number(&config, "fallback_threshold"),
        weekly_threshold: number(&config, "weekly_threshold"),
        preferred: flag("preferred"),
        preferred_days: days,
        last_resort: flag("last_resort"),
        credentials,
    }
}

/// What `<home>/.clauth` holds; None when there is no clauth.
pub fn scan(home: &Path) -> Option<ClauthScan> {
    let dir = home.join(".clauth");
    let state = read_toml(&dir.join("profiles.toml"));
    let codex = read_toml(&dir.join("codex-profiles.toml"));
    if state.is_none() && codex.is_none() {
        return None;
    }
    let state = state.unwrap_or_default();
    let codex = codex.unwrap_or_default();
    let mut accounts = Vec::new();
    for name in strings(&state, "profiles") {
        accounts.push(account(&dir, &name, AccountAgent::Claude));
    }
    for name in strings(&codex, "profiles") {
        if !accounts.iter().any(|each| each.name == name) {
            accounts.push(account(&dir, &name, AccountAgent::Codex));
        }
    }
    let mut chain = strings(&state, "fallback_chain");
    chain.extend(strings(&codex, "fallback_chain"));
    chain.retain(|name| {
        accounts
            .iter()
            .any(|each| &each.name == name && !each.api_key)
    });
    let walk = match state.get("walk_order").and_then(toml::Value::as_str) {
        Some("soonest-weekly-reset") => Some("soonest_reset"),
        Some("most-weekly-headroom") => Some("most_headroom"),
        Some("chain") => Some("chain"),
        _ => None,
    };
    Some(ClauthScan {
        daemon_running: daemon_running(&dir),
        active: state
            .get("active_profile")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        dir,
        accounts,
        chain,
        walk,
    })
}

/// Whether `<home>/.gemini` holds the user's own agy (its sign-in is never
/// read).
pub fn default_agy(home: &Path) -> bool {
    home.join(".gemini").join("antigravity-cli").is_dir()
}

/// An account id for a clauth profile's name, unique among `taken`.
pub fn account_id_for(name: &str, taken: &[String]) -> String {
    let mut id: String = name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    id = id.trim_matches('-').to_owned();
    if id.is_empty() || !id.as_bytes()[0].is_ascii_alphanumeric() {
        id.insert_str(0, "clauth-");
    }
    id.truncate(36);
    let mut unique = id.clone();
    let mut n = 2;
    while taken.contains(&unique) {
        unique = format!("{id}-{n}");
        n += 1;
    }
    unique
}

/// The sign-in file of an account's agent.
fn sign_in_name(agent: AccountAgent) -> &'static str {
    match agent {
        AccountAgent::Codex => "auth.json",
        _ => ".credentials.json",
    }
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(any(unix, windows)))]
fn link(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "no links here"))
}

/// Makes an imported account's sign-in clauth's own: a link to its file,
/// and the record that clauth manages it. Fails where no link can be
/// made: a copy would be a second manager of the chain.
pub fn link_sign_in(data_root: &Path, account: &ClauthAccount, id: &str) -> io::Result<PathBuf> {
    let dir = account_dir(data_root, account.agent, id);
    roamgate_base::private::create_private_dir(&dir)?;
    let target = dir.join(sign_in_name(account.agent));
    if std::fs::symlink_metadata(&target).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the account already has a sign-in of its own",
        ));
    }
    link(&account.credentials, &target)?;
    let mut record = Map::new();
    record.insert("profile".into(), json!(account.name));
    record.insert("file".into(), json!(account.credentials.to_string_lossy()));
    write_private(&state_file(&dir, "clauth.json")?, &record)?;
    Ok(dir)
}

/// The clauth profile whose sign-in an account reads, when clauth manages
/// it.
pub fn managed_by_clauth(dir: &Path) -> Option<String> {
    read_object(&state_dir(dir).join("clauth.json"))?
        .get("profile")?
        .as_str()
        .map(str::to_owned)
}

/// The clauth profile an account's sign-in is, and clauth's file holding
/// it, when clauth manages it.
fn clauth_record(dir: &Path) -> Option<(String, PathBuf)> {
    let record = read_object(&state_dir(dir).join("clauth.json"))?;
    let profile = record.get("profile")?.as_str()?.to_owned();
    let file = PathBuf::from(record.get("file")?.as_str()?);
    Some((profile, file))
}

/// What [`keep_linked`] found and did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relink {
    /// Not an account clauth manages, or clauth's file is not there: left
    /// as it is.
    Untouched,
    /// Already the link to clauth's file.
    Linked,
    /// The link was made again; what stood there instead (a copy Claude
    /// Code wrote in its place, which goes stale at clauth's next refresh)
    /// was kept under this name, when there was one.
    Relinked(Option<PathBuf>),
}

/// `20260101-000000` for an instant (UTC), for a backup's name.
fn stamp(now_ms: i64) -> String {
    let iso = roamgate_base::log::iso_millis(now_ms);
    let digits: String = iso.chars().take(19).filter(char::is_ascii_digit).collect();
    if digits.len() == 14 {
        format!("{}-{}", &digits[..8], &digits[8..])
    } else {
        now_ms.to_string()
    }
}

/// Keeps the sign-in of an account clauth manages the link to clauth's
/// own file: one file, so a refresh (which rotates the refresh token) is
/// seen by both and no stale copy is left to refresh with a spent token.
///
/// Claude Code saves its credentials by removing the file and writing a
/// new one, which turns the link into a copy of its own; at clauth's next
/// refresh that copy holds a refresh token already spent, and the
/// session fails to authenticate. So whatever stands there instead of the
/// link is moved aside as `<name>.replaced-<date>` (never deleted, never
/// written into clauth's file) and the link is made again, in one rename.
/// Accounts clauth does not manage are left as they are.
pub fn keep_linked(dir: &Path, agent: AccountAgent, now_ms: i64) -> io::Result<Relink> {
    let Some((_, file)) = clauth_record(dir) else {
        return Ok(Relink::Untouched);
    };
    if std::fs::metadata(&file).is_err() {
        return Ok(Relink::Untouched);
    }
    let name = sign_in_name(agent);
    let path = dir.join(name);
    let found = std::fs::symlink_metadata(&path).ok();
    if found
        .as_ref()
        .is_some_and(|meta| meta.file_type().is_symlink())
        && std::fs::read_link(&path).is_ok_and(|target| target == file)
    {
        return Ok(Relink::Linked);
    }
    let kept = match &found {
        None => None,
        Some(_) => {
            let base = format!("{name}.replaced-{}", stamp(now_ms));
            let mut backup = dir.join(&base);
            let mut n = 2;
            while std::fs::symlink_metadata(&backup).is_ok() {
                backup = dir.join(format!("{base}-{n}"));
                n += 1;
            }
            // A hard link keeps the copy under its new name while the
            // sign-in path never goes missing; a copy where none can be made.
            if std::fs::hard_link(&path, &backup).is_err() {
                let bytes = std::fs::read(&path)?;
                write_private_bytes(&backup, &bytes)?;
            }
            Some(backup)
        }
    };
    let staged = dir.join(format!("{name}.link-{}", std::process::id()));
    let _ = std::fs::remove_file(&staged);
    link(&file, &staged)?;
    if let Err(error) = std::fs::rename(&staged, &path) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(Relink::Relinked(kept))
}

/// The clauth profile of an account clauth manages whose sign-in clauth
/// itself says is dead (`auth_status: "broken"` in its status.json: its
/// refresh was refused, a new `clauth login` is needed). Only while
/// clauth's daemon runs (it writes that file), and only when the file was
/// written after clauth's sign-in file: a login since then counts until
/// clauth says otherwise.
pub fn broken_profile(dir: &Path) -> Option<String> {
    let (profile, file) = clauth_record(dir)?;
    let clauth = file.parent()?.parent()?.parent()?;
    if !daemon_running(clauth) {
        return None;
    }
    let status_path = clauth.join("status.json");
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    };
    if let (Some(status_at), Some(file_at)) = (modified(&status_path), modified(&file))
        && file_at > status_at
    {
        return None;
    }
    let status = read_object(&status_path)?;
    if status.get("schema").and_then(Value::as_i64) != Some(2) {
        return None;
    }
    let broken = status
        .get("profiles")?
        .as_array()?
        .iter()
        .find(|each| each.get("name").and_then(Value::as_str) == Some(profile.as_str()))?
        .get("auth_status")
        .and_then(Value::as_str)
        == Some("broken");
    broken.then_some(profile)
}

/// What the user is told when an account's agent could not authenticate:
/// which account, and the command that signs it in again.
pub fn sign_in_hint(dir: &Path, account: &str) -> String {
    match managed_by_clauth(dir) {
        Some(profile) => format!(
            "The sign-in of the account {account} has expired (clauth's profile {profile}). \
             Run `clauth login {profile}` on this machine, then send your message again."
        ),
        None => format!(
            "The sign-in of the account {account} has expired. Sign it in again in Roamgate's \
             settings (Agent profiles, {account}), then send your message again."
        ),
    }
}

/// Gives a Claude account clauth manages the identity Claude Code starts
/// with (`oauthAccount` in its `.claude.json`), when it has none: the
/// user's own `.claude.json` names it while that account is clauth's
/// active one (its `accountUuid` is the profile's `account_id.json`).
/// Nothing is written otherwise. True when the account has one now.
pub fn seed_identity(dir: &Path, user_claude_json: &Path) -> bool {
    let own_path = dir.join(".claude.json");
    let Some(mut own) = read_object(&own_path) else {
        return false;
    };
    if own.get("oauthAccount").is_some_and(Value::is_object) {
        return true;
    }
    let Some(file) = read_object(&state_dir(dir).join("clauth.json"))
        .and_then(|record| record.get("file")?.as_str().map(PathBuf::from))
    else {
        return false;
    };
    let Some(uuid) = file
        .parent()
        .and_then(|profile| std::fs::read_to_string(profile.join("account_id.json")).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_str().map(str::to_owned))
    else {
        return false;
    };
    let Some(identity) = read_object(user_claude_json)
        .and_then(|user| user.get("oauthAccount").cloned())
        .filter(|identity| identity.get("accountUuid").and_then(Value::as_str) == Some(&uuid))
    else {
        return false;
    };
    own.insert("oauthAccount".into(), identity);
    write_private(&own_path, &own).is_ok()
}

/// The profiles clauth runs the user's own Claude and Codex on now
/// (`active_profile`, `active_codex_profile` of its `status.json`): what a
/// session with no account of its own runs on. None for each when clauth
/// is not there or says none. Only read.
pub fn active_profiles(dir: &Path) -> (Option<String>, Option<String>) {
    let Some(status) = read_object(&dir.join("status.json")) else {
        return (None, None);
    };
    let text = |key: &str| {
        status
            .get(key)
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    };
    (text("active_profile"), text("active_codex_profile"))
}

/// How a take-over reaches clauth and the user's own sign-ins.
#[derive(Clone, Debug)]
pub struct TakeOverOptions {
    /// clauth's program (`clauth`, or what `ROAMGATE_CLAUTH` names).
    pub program: String,
    /// The user's own directories: the sign-in clauth keeps in step with
    /// its active account is one of the copies looked at.
    pub user: crate::UserDirs,
    /// How long clauth's running daemon is given to read a disable
    /// (it looks at its configuration each second).
    pub settle: std::time::Duration,
    /// How long a refresh clauth is making of the profile is waited out.
    pub lock_wait: std::time::Duration,
}

impl TakeOverOptions {
    pub fn new(program: &str, user: crate::UserDirs) -> Self {
        Self {
            program: program.to_owned(),
            user,
            settle: std::time::Duration::from_secs(3),
            lock_wait: std::time::Duration::from_secs(30),
        }
    }
}

/// What a take-over did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenOver {
    /// The clauth profile it was.
    pub profile: String,
    /// clauth disabled the profile (`clauth disable`): it neither refreshes
    /// nor switches to it any more.
    pub disabled: bool,
    /// Where the newest copy of the sign-in was: `clauth` (its own file),
    /// `account` (Claude Code's own save in the account's directory) or
    /// `user` (the user's own sign-in, clauth's active account).
    pub from: &'static str,
    /// The sign-in is dead (clauth said so, or there is none): the account
    /// needs a new sign-in from Roamgate's settings.
    pub needs_sign_in: bool,
    /// What it replaced, kept beside the sign-in.
    pub backup: PathBuf,
}

/// The clauth profile marked dead in clauth's `status.json` (its last
/// word, whether its daemon runs or not).
fn said_broken(clauth: &Path, profile: &str) -> bool {
    read_object(&clauth.join("status.json"))
        .and_then(|status| {
            Some(
                status
                    .get("profiles")?
                    .as_array()?
                    .iter()
                    .find(|each| each.get("name").and_then(Value::as_str) == Some(profile))?
                    .get("auth_status")
                    .and_then(Value::as_str)
                    == Some("broken"),
            )
        })
        .unwrap_or(false)
}

/// The profile clauth runs the user's own agent on: Claude's
/// `active_profile` of `profiles.toml`, Codex's of `status.json` (or of
/// `codex-profiles.toml`).
fn clauth_active(clauth: &Path, agent: AccountAgent) -> Option<String> {
    let (status_key, file) = match agent {
        AccountAgent::Codex => ("active_codex_profile", "codex-profiles.toml"),
        _ => ("active_profile", "profiles.toml"),
    };
    read_toml(&clauth.join(file))
        .and_then(|table| table.get("active_profile")?.as_str().map(str::to_owned))
        .or_else(|| {
            read_object(&clauth.join("status.json"))?
                .get(status_key)?
                .as_str()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
}

/// How fresh a sign-in is: Claude's `expiresAt`, Codex's `last_refresh`
/// (ms). None: no sign-in in it.
pub(crate) fn freshness(agent: AccountAgent, file: &Map<String, Value>) -> Option<i64> {
    match agent {
        AccountAgent::Codex => {
            file.get("tokens")?.get("refresh_token")?.as_str()?;
            Some(
                file.get("last_refresh")
                    .and_then(Value::as_str)
                    .and_then(roamgate_base::log::parse_iso_millis)
                    .unwrap_or(0),
            )
        }
        _ => {
            let oauth = file.get("claudeAiOauth")?;
            oauth.get("refreshToken")?.as_str()?;
            Some(oauth.get("expiresAt").and_then(Value::as_i64).unwrap_or(0))
        }
    }
}

/// The refresh token of a sign-in file.
pub(crate) fn refresh_token(agent: AccountAgent, file: &Map<String, Value>) -> Option<String> {
    match agent {
        AccountAgent::Codex => file.get("tokens")?.get("refresh_token"),
        _ => file.get("claudeAiOauth")?.get("refreshToken"),
    }?
    .as_str()
    .filter(|token| !token.is_empty())
    .map(str::to_owned)
}

/// Runs `clauth disable --yes <profile>`; Err says why clauth refused (or
/// could not be run).
fn clauth_disable(program: &str, home: &Path, profile: &str) -> Result<(), String> {
    let output = std::process::Command::new(program)
        .args(["disable", "--yes", profile])
        .env("HOME", home)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("clauth could not be run ({error})"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let line = said
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("it refused")
        .trim_start_matches("Error:")
        .trim()
        .to_owned();
    Err(line)
}

/// clauth's own lock of a profile's refresh (`rotation-locks/<name>.lock`,
/// held by every clauth process while it refreshes the profile), taken so
/// that a refresh clauth started is over before the sign-in is copied.
/// None when clauth has no such file (it is never made here).
fn clauth_refresh_lock(
    clauth: &Path,
    profile: &str,
    wait: std::time::Duration,
) -> Result<Option<std::fs::File>, String> {
    let path = clauth
        .join("rotation-locks")
        .join(format!("{profile}.lock"));
    let Ok(file) = std::fs::File::open(&path) else {
        return Ok(None);
    };
    let until = std::time::Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(format!(
                    "clauth is still refreshing {profile} (its lock held for {}s); try again",
                    wait.as_secs()
                ));
            }
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(format!(
                    "clauth's lock of {profile} could not be taken: {error}"
                ));
            }
        }
    }
}

/// A name beside `path` not taken yet: `<name>.<what>-<date>` (then `-2`...).
fn free_name(path: &Path, what: &str, now_ms: i64) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let base = format!("{name}.{what}-{}", stamp(now_ms));
    let mut candidate = path.with_file_name(&base);
    let mut n = 2;
    while std::fs::symlink_metadata(&candidate).is_ok() {
        candidate = path.with_file_name(format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

/// Puts `bytes` at `path` as a file of its own (0600), in one rename: a
/// link standing there is replaced, never written through.
pub(crate) fn replace_with_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let staged = path.with_file_name(format!(
        "{}.roamgate-new-{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&staged);
    std::fs::write(&staged, bytes)?;
    roamgate_base::private::set_mode(&staged, 0o600)?;
    std::fs::rename(&staged, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })
}

/// Takes an account's sign-in over from clauth, for good: Roamgate alone
/// refreshes it from then on.
///
/// 1. clauth lets the profile go: `clauth disable` (it then neither
///    refreshes it, nor reads its usage, nor switches to it). clauth
///    refuses for its active account, for a profile a session of its own
///    runs on, and for every Codex profile: while its daemon runs the
///    take-over is then refused too (stop clauth first); with no daemon
///    running nothing refreshes it.
/// 2. With its daemon running, it is given [`TakeOverOptions::settle`] to
///    read the change, and a refresh it is making of the profile is waited
///    out under its own lock, held until the copy is made.
/// 3. The newest copy of the sign-in (clauth's file, Claude Code's own
///    save in the account's directory, or the user's own sign-in while it
///    is clauth's active account) becomes the account's own file (0600),
///    in place of the link; what stood there is kept as
///    `<name>.clauth-<date>` (its content), and clauth's record as
///    `.roamgate/clauth.json.taken-over-<date>`.
/// 4. A sign-in clauth says is dead is quarantined: the account needs a
///    new sign-in from Roamgate.
///
/// Nothing under `~/.clauth` is written by Roamgate itself.
pub fn take_over(
    dir: &Path,
    agent: AccountAgent,
    options: &TakeOverOptions,
    now_ms: i64,
) -> Result<TakenOver, String> {
    let Some((profile, file)) = clauth_record(dir) else {
        return Err("clauth does not manage this sign-in".into());
    };
    let clauth = file
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| options.user.home.join(".clauth"));
    let disabled = match agent {
        AccountAgent::Codex => Err("clauth cannot disable a Codex profile".to_owned()),
        _ => clauth_disable(&options.program, &options.user.home, &profile),
    };
    let running = daemon_running(&clauth);
    if running && let Err(why) = &disabled {
        return Err(format!(
            "clauth still manages {profile} and did not let it go ({why}). Stop clauth \
             (systemctl --user stop clauth.service), then take it over."
        ));
    }
    if running {
        std::thread::sleep(options.settle);
    }
    let _lock = clauth_refresh_lock(&clauth, &profile, options.lock_wait)?;

    let name = sign_in_name(agent);
    let path = dir.join(name);
    let found = std::fs::symlink_metadata(&path).ok();
    let own_copy = found
        .as_ref()
        .is_some_and(|meta| !meta.file_type().is_symlink());
    let user_file = match agent {
        AccountAgent::Codex => options.user.codex_home.join("auth.json"),
        _ => options.user.claude_dir.join(".credentials.json"),
    };
    let user_is_file = std::fs::symlink_metadata(&user_file)
        .is_ok_and(|meta| meta.file_type().is_file())
        && clauth_active(&clauth, agent).as_deref() == Some(profile.as_str());
    // The candidates, clauth's own first: a tie keeps it.
    let mut candidates: Vec<(&'static str, PathBuf)> = vec![("clauth", file.clone())];
    if own_copy {
        candidates.push(("account", path.clone()));
    }
    if user_is_file && !crate::keychain::native_keychain() {
        candidates.push(("user", user_file));
    }
    let mut newest: Option<(&'static str, Vec<u8>, i64)> = None;
    for (from, candidate) in candidates {
        let Ok(bytes) = std::fs::read(&candidate) else {
            continue;
        };
        let fresh = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .and_then(|object| freshness(agent, &object))
            .unwrap_or(i64::MIN);
        if newest.as_ref().is_none_or(|(_, _, best)| fresh > *best) {
            newest = Some((from, bytes, fresh));
        }
    }
    let Some((from, bytes, fresh)) = newest else {
        return Err(format!("clauth's file of {profile} could not be read"));
    };

    // What stood at the sign-in's place, kept.
    let backup = free_name(&path, "clauth", now_ms);
    let before = std::fs::read(&path).unwrap_or_default();
    write_private_bytes_new(&backup, &before)
        .map_err(|error| format!("what the sign-in was could not be kept: {error}"))?;
    replace_with_file(&path, &bytes)
        .map_err(|error| format!("the sign-in could not be written: {error}"))?;
    let record = state_dir(dir).join("clauth.json");
    let kept = free_name(&record, "taken-over", now_ms);
    std::fs::rename(&record, &kept)
        .map_err(|error| format!("clauth's record could not be moved aside: {error}"))?;

    let refresh = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .and_then(|object| refresh_token(agent, &object));
    let mut needs_sign_in = refresh.is_none() || fresh == i64::MIN;
    if let Some(refresh) = &refresh
        && said_broken(&clauth, &profile)
    {
        crate::files::quarantine(dir, refresh, "clauth said it is dead", now_ms)
            .map_err(|error| format!("the dead sign-in could not be marked: {error}"))?;
        needs_sign_in = true;
    }
    Ok(TakenOver {
        profile,
        disabled: disabled.is_ok(),
        from,
        needs_sign_in,
        backup,
    })
}

/// Whether the user's own sign-in of `agent` is the account's clauth
/// profile now: clauth's active account (Claude), or a link to its file
/// (clauth's way for Codex). A take-over then makes the user's own sign-in
/// follow the account (crate::own).
pub fn followed_by_user(dir: &Path, agent: AccountAgent, user: &crate::UserDirs) -> bool {
    let Some((profile, file)) = clauth_record(dir) else {
        return false;
    };
    let user_file = match agent {
        AccountAgent::Codex => user.codex_home.join("auth.json"),
        _ => user.claude_dir.join(".credentials.json"),
    };
    if std::fs::read_link(&user_file).is_ok_and(|target| target == file) {
        return true;
    }
    let clauth = file.parent().and_then(Path::parent).and_then(Path::parent);
    clauth
        .and_then(|clauth| clauth_active(clauth, agent))
        .as_deref()
        == Some(profile.as_str())
}

/// Writes a new private file (never through a link).
fn write_private_bytes_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::write(path, bytes)?;
    roamgate_base::private::set_mode(path, 0o600)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `~/.clauth` as clauth leaves it (the shapes of 2026-11-26).
    fn fake_clauth(home: &Path) -> PathBuf {
        let dir = home.join(".clauth");
        let write = |path: &str, text: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "profiles.toml",
            "active_profile = \"work\"\nprofiles = [\n    \"work\",\n    \"perso\",\n    \"glm\",\n]\nfallback_chain = [\n    \"perso\",\n    \"work\",\n]\nwrap_off = false\nwalk_order = \"most-weekly-headroom\"\nrefresh_interval_ms = 90000\n\n[herdr]\npane_tag = true\n",
        );
        write(
            "codex-profiles.toml",
            "profiles = [\"codex\"]\nfallback_chain = []\nwrap_off = false\n\n[ids]\ncodex = \"7db4e3d882da4bc0cfea262d3073922a\"\n",
        );
        write(
            "profiles/work/config.toml",
            "# clauth profile configuration\n# base_url = \"https://api.anthropic.com\"\nfallback_threshold = 90\npreferred = true\npreferred_days = [\"Sun\", \"saturday\", \"xyz\"]\n",
        );
        write(
            "profiles/work/credentials.json",
            r#"{"claudeAiOauth":{"accessToken":"a","refreshToken":"r","expiresAt":1,"scopes":[],"subscriptionType":"max"},"mcpOAuth":{}}"#,
        );
        write(
            "profiles/perso/config.toml",
            "fallback_threshold = 95\nweekly_threshold = 97.5\nlast_resort = true\n",
        );
        write(
            "profiles/glm/config.toml",
            "base_url = \"https://gw.example\"\napi_key = \"k\"\n",
        );
        write("profiles/codex/config.toml", "harness = \"codex\"\n");
        write(
            "profiles/codex/auth.json",
            r#"{"auth_mode":"chatgpt","OPENAI_API_KEY":null,"tokens":{"id_token":"i","access_token":"a","refresh_token":"r","account_id":"x"},"last_refresh":"2026-11-26T00:00:00Z"}"#,
        );
        write("clauthd.pid", &format!("{}\n", std::process::id()));
        dir
    }

    #[test]
    fn clauth_s_profiles_chain_and_settings_are_read() {
        let temp = tempfile::tempdir().unwrap();
        let dir = fake_clauth(temp.path());
        let found = scan(temp.path()).unwrap();
        assert_eq!(found.dir, dir);
        assert_eq!(found.active.as_deref(), Some("work"));
        assert_eq!(found.chain, ["perso", "work"]);
        assert_eq!(found.walk, Some("most_headroom"));
        if cfg!(target_os = "linux") {
            assert!(found.daemon_running);
        }
        let names: Vec<_> = found
            .accounts
            .iter()
            .map(|a| (a.name.as_str(), a.agent, a.signed_in, a.api_key))
            .collect();
        assert_eq!(
            names,
            [
                ("work", AccountAgent::Claude, true, false),
                ("perso", AccountAgent::Claude, false, false),
                ("glm", AccountAgent::Claude, false, true),
                ("codex", AccountAgent::Codex, true, false),
            ]
        );
        let work = &found.accounts[0];
        assert_eq!(work.fallback_threshold, Some(90.0));
        assert!(work.preferred);
        assert_eq!(work.preferred_days, [0, 6]);
        let perso = &found.accounts[1];
        assert_eq!(perso.weekly_threshold, Some(97.5));
        assert!(perso.last_resort);
        assert!(scan(&temp.path().join("nobody")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_claude_code_left_in_place_of_clauth_s_link_is_replaced_by_the_link() {
        let temp = tempfile::tempdir().unwrap();
        fake_clauth(temp.path());
        let found = scan(temp.path()).unwrap();
        let data = temp.path().join("data");
        let work = &found.accounts[0];
        let clauth_before = std::fs::read(&work.credentials).unwrap();
        let dir = link_sign_in(&data, work, "work").unwrap();
        let own = dir.join(".credentials.json");
        let now = roamgate_base::log::parse_iso_millis("2026-12-08T17:08:00Z").unwrap();
        assert_eq!(
            keep_linked(&dir, AccountAgent::Claude, now).unwrap(),
            Relink::Linked
        );
        // Claude Code's save: the link removed, a file of its own written
        // (with a spent refresh token and expiresAt 0).
        std::fs::remove_file(&own).unwrap();
        let stale =
            r#"{"claudeAiOauth":{"accessToken":"old","refreshToken":"spent","expiresAt":0}}"#;
        std::fs::write(&own, stale).unwrap();
        let Relink::Relinked(Some(kept)) = keep_linked(&dir, AccountAgent::Claude, now).unwrap()
        else {
            panic!("relinked, the copy kept");
        };
        assert_eq!(kept, dir.join(".credentials.json.replaced-20261208-170800"));
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), stale);
        assert_eq!(std::fs::read_link(&own).unwrap(), work.credentials);
        assert_eq!(std::fs::read(&work.credentials).unwrap(), clauth_before);
        // Twice in the same second: a second backup, never overwritten.
        std::fs::remove_file(&own).unwrap();
        std::fs::write(&own, "{}").unwrap();
        assert_eq!(
            keep_linked(&dir, AccountAgent::Claude, now).unwrap(),
            Relink::Relinked(Some(
                dir.join(".credentials.json.replaced-20261208-170800-2")
            ))
        );
        // A missing sign-in is linked, with nothing to keep.
        std::fs::remove_file(&own).unwrap();
        assert_eq!(
            keep_linked(&dir, AccountAgent::Claude, now).unwrap(),
            Relink::Relinked(None)
        );
        assert_eq!(std::fs::read_link(&own).unwrap(), work.credentials);
        // Nothing staged is left behind.
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.contains(".link-"))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }

    #[test]
    fn an_account_clauth_does_not_manage_keeps_its_own_sign_in() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("own");
        std::fs::create_dir_all(&dir).unwrap();
        let own = dir.join(".credentials.json");
        std::fs::write(&own, r#"{"claudeAiOauth":{"refreshToken":"r"}}"#).unwrap();
        assert_eq!(
            keep_linked(&dir, AccountAgent::Claude, 0).unwrap(),
            Relink::Untouched
        );
        assert!(!std::fs::symlink_metadata(&own).unwrap().is_symlink());
        assert!(broken_profile(&dir).is_none());
        assert_eq!(
            sign_in_hint(&dir, "own"),
            "The sign-in of the account own has expired. Sign it in again in Roamgate's \
             settings (Agent profiles, own), then send your message again."
        );
        // clauth's file gone (the profile removed there): left as it is.
        crate::files::write_private(
            &state_file(&dir, "clauth.json").unwrap(),
            &serde_json::from_str(r#"{"profile":"gone","file":"/nowhere/credentials.json"}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            keep_linked(&dir, AccountAgent::Claude, 0).unwrap(),
            Relink::Untouched
        );
        assert!(!std::fs::symlink_metadata(&own).unwrap().is_symlink());
    }

    #[test]
    fn an_account_clauth_says_is_broken_needs_a_clauth_login() {
        let temp = tempfile::tempdir().unwrap();
        let clauth = fake_clauth(temp.path());
        let found = scan(temp.path()).unwrap();
        let data = temp.path().join("data");
        let work = link_sign_in(&data, &found.accounts[0], "work").unwrap();
        let status = |work_status: &str| {
            std::fs::write(
                clauth.join("status.json"),
                json!({"schema": 2, "profiles": [
                    {"name": "work", "auth_status": work_status},
                    {"name": "perso", "auth_status": "ok"},
                ]})
                .to_string(),
            )
            .unwrap();
        };
        status("ok");
        assert!(broken_profile(&work).is_none());
        status("expired");
        assert!(broken_profile(&work).is_none());
        status("broken");
        assert_eq!(broken_profile(&work).as_deref(), Some("work"));
        if !cfg!(target_os = "macos") {
            assert_eq!(
                crate::auth_state(AccountAgent::Claude, &work),
                crate::AuthState::NeedsRelogin
            );
        }
        assert_eq!(
            sign_in_hint(&work, "Work"),
            "The sign-in of the account Work has expired (clauth's profile work). \
             Run `clauth login work` on this machine, then send your message again."
        );
        // A login since clauth's last word counts until clauth says again.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(clauth.join("profiles/work/credentials.json"))
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(broken_profile(&work).is_none());
        // Without clauth's daemon its status.json is not taken.
        std::fs::File::options()
            .write(true)
            .open(clauth.join("status.json"))
            .unwrap()
            .set_modified(later + std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(broken_profile(&work).as_deref(), Some("work"));
        std::fs::remove_file(clauth.join("clauthd.pid")).unwrap();
        assert!(broken_profile(&work).is_none());
    }

    /// A clauth that logs each call in `$HOME/clauth-calls.log` and refuses
    /// to disable a profile named in `$HOME/refuse`.
    #[cfg(unix)]
    fn fake_clauth_program(dir: &Path) -> String {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join("clauth");
        std::fs::write(
            &program,
            "#!/bin/sh\necho \"$*\" >> \"$HOME/clauth-calls.log\"\n\
             if [ -f \"$HOME/refuse\" ] && [ \"$(cat \"$HOME/refuse\")\" = \"$3\" ]; then\n\
             echo \"Error: '$3' is the active account, switch away first\" >&2\n\
             echo \"\" >&2\necho \"Stack backtrace:\" >&2\nexit 1\nfi\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    fn options(home: &Path, program: &str) -> TakeOverOptions {
        let mut options = TakeOverOptions::new(program, crate::UserDirs::of(home, &|_| None));
        options.settle = std::time::Duration::ZERO;
        options.lock_wait = std::time::Duration::from_millis(200);
        options
    }

    #[cfg(unix)]
    fn calls(home: &Path) -> String {
        std::fs::read_to_string(home.join("clauth-calls.log")).unwrap_or_default()
    }

    #[cfg(unix)]
    #[test]
    fn a_take_over_disables_the_profile_in_clauth_and_copies_the_newest_sign_in() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let clauth = fake_clauth(home);
        let program = fake_clauth_program(home);
        let found = scan(home).unwrap();
        let data = home.join("data");
        let work = &found.accounts[0];
        let before = std::fs::read(&work.credentials).unwrap();
        let dir = link_sign_in(&data, work, "work").unwrap();
        // Claude Code's own save in the account, fresher than clauth's.
        let own = dir.join(".credentials.json");
        std::fs::remove_file(&own).unwrap();
        let fresher = r#"{"claudeAiOauth":{"accessToken":"a2","refreshToken":"r2","expiresAt":5}}"#;
        std::fs::write(&own, fresher).unwrap();
        let now = roamgate_base::log::parse_iso_millis("2026-12-09T10:00:00Z").unwrap();
        let taken = take_over(&dir, AccountAgent::Claude, &options(home, &program), now).unwrap();
        assert_eq!(calls(home), "disable --yes work\n");
        assert_eq!(
            taken,
            TakenOver {
                profile: "work".into(),
                disabled: true,
                from: "account",
                needs_sign_in: false,
                backup: dir.join(".credentials.json.clauth-20261209-100000"),
            }
        );
        assert!(managed_by_clauth(&dir).is_none());
        let meta = std::fs::symlink_metadata(&own).unwrap();
        assert!(meta.file_type().is_file());
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read_to_string(&own).unwrap(), fresher);
        assert_eq!(std::fs::read_to_string(&taken.backup).unwrap(), fresher);
        assert!(
            state_dir(&dir)
                .join("clauth.json.taken-over-20261209-100000")
                .is_file()
        );
        // clauth's own file is never touched, nor the user's.
        assert_eq!(std::fs::read(&work.credentials).unwrap(), before);
        if !cfg!(target_os = "macos") {
            assert_eq!(
                crate::auth_state(AccountAgent::Claude, &dir),
                crate::AuthState::SignedIn
            );
        }
        // Taken over: nothing more to take.
        assert!(take_over(&dir, AccountAgent::Claude, &options(home, &program), now).is_err());
        assert!(clauth.join("profiles.toml").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_profile_clauth_will_not_let_go_is_not_taken_while_its_daemon_runs() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let clauth = fake_clauth(home);
        let program = fake_clauth_program(home);
        std::fs::write(home.join("refuse"), "work").unwrap();
        let found = scan(home).unwrap();
        let data = home.join("data");
        let dir = link_sign_in(&data, &found.accounts[0], "work").unwrap();
        let error = take_over(&dir, AccountAgent::Claude, &options(home, &program), 0).unwrap_err();
        assert!(
            error.contains("'work' is the active account, switch away first")
                && error.contains("systemctl --user stop clauth.service"),
            "{error}"
        );
        assert_eq!(managed_by_clauth(&dir).as_deref(), Some("work"));
        assert!(
            std::fs::symlink_metadata(dir.join(".credentials.json"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        // A Codex profile cannot be disabled in clauth at all.
        let codex = link_sign_in(&data, &found.accounts[3], "codex").unwrap();
        let error =
            take_over(&codex, AccountAgent::Codex, &options(home, &program), 0).unwrap_err();
        assert!(error.contains("cannot disable a Codex profile"), "{error}");
        // With clauth stopped, both are taken: nothing refreshes them.
        std::fs::remove_file(clauth.join("clauthd.pid")).unwrap();
        let taken = take_over(&dir, AccountAgent::Claude, &options(home, &program), 0).unwrap();
        assert!(!taken.disabled);
        let taken = take_over(&codex, AccountAgent::Codex, &options(home, &program), 0).unwrap();
        assert_eq!((taken.from, taken.disabled), ("clauth", false));
        assert!(
            std::fs::symlink_metadata(codex.join("auth.json"))
                .unwrap()
                .is_file()
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_user_s_own_copy_of_clauth_s_active_account_counts_and_a_dead_one_needs_a_sign_in() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let clauth = fake_clauth(home);
        let program = fake_clauth_program(home);
        std::fs::remove_file(clauth.join("clauthd.pid")).unwrap();
        // clauth keeps the user's own sign-in a copy of its active account
        // (work), which a plain claude refreshed last.
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let users = r#"{"claudeAiOauth":{"accessToken":"u","refreshToken":"ru","expiresAt":9}}"#;
        std::fs::write(home.join(".claude/.credentials.json"), users).unwrap();
        let found = scan(home).unwrap();
        let data = home.join("data");
        let dir = link_sign_in(&data, &found.accounts[0], "work").unwrap();
        let original = std::fs::read_to_string(dir.join(".credentials.json")).unwrap();
        let taken = take_over(&dir, AccountAgent::Claude, &options(home, &program), 0).unwrap();
        // macOS uses the Keychain for the user's sign-in.
        let (source, expected) = if cfg!(target_os = "macos") {
            ("clauth", original.as_str())
        } else {
            ("user", users)
        };
        assert_eq!(taken.from, source);
        assert_eq!(
            std::fs::read_to_string(dir.join(".credentials.json")).unwrap(),
            expected
        );
        // The user's own file stays as it was.
        assert_eq!(
            std::fs::read_to_string(home.join(".claude/.credentials.json")).unwrap(),
            users
        );
        // perso: clauth said its sign-in is dead.
        std::fs::write(
            clauth.join("profiles/perso/credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"p","refreshToken":"rp","expiresAt":1}}"#,
        )
        .unwrap();
        std::fs::write(
            clauth.join("status.json"),
            json!({"schema": 2, "profiles": [{"name": "perso", "auth_status": "broken"}]})
                .to_string(),
        )
        .unwrap();
        let found = scan(home).unwrap();
        let perso = link_sign_in(&data, &found.accounts[1], "perso").unwrap();
        let taken = take_over(&perso, AccountAgent::Claude, &options(home, &program), 0).unwrap();
        assert!(taken.needs_sign_in);
        if !cfg!(target_os = "macos") {
            assert_eq!(
                crate::auth_state(AccountAgent::Claude, &perso),
                crate::AuthState::NeedsRelogin
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_refresh_clauth_is_making_is_waited_out() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let clauth = fake_clauth(home);
        let program = fake_clauth_program(home);
        let locks = clauth.join("rotation-locks");
        std::fs::create_dir_all(&locks).unwrap();
        std::fs::write(locks.join("work.lock"), "").unwrap();
        let found = scan(home).unwrap();
        let dir = link_sign_in(&home.join("data"), &found.accounts[0], "work").unwrap();
        let held = std::fs::File::open(locks.join("work.lock")).unwrap();
        held.lock().unwrap();
        let error = take_over(&dir, AccountAgent::Claude, &options(home, &program), 0).unwrap_err();
        assert!(error.contains("still refreshing work"), "{error}");
        assert_eq!(managed_by_clauth(&dir).as_deref(), Some("work"));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            // clauth's refresh lands, then its lock goes.
            std::fs::write(
                clauth.join("profiles/work/credentials.json"),
                r#"{"claudeAiOauth":{"accessToken":"a3","refreshToken":"r3","expiresAt":7}}"#,
            )
            .unwrap();
            drop(held);
        });
        let mut waiting = options(home, &program);
        waiting.lock_wait = std::time::Duration::from_secs(5);
        take_over(&dir, AccountAgent::Claude, &waiting, 0).unwrap();
        releaser.join().unwrap();
        let own = read_object(&dir.join(".credentials.json")).unwrap();
        assert_eq!(own["claudeAiOauth"]["refreshToken"], "r3");
    }

    #[test]
    fn an_imported_account_takes_the_identity_of_the_user_s_config_only_when_it_is_its_own() {
        let temp = tempfile::tempdir().unwrap();
        let clauth = fake_clauth(temp.path());
        std::fs::write(
            clauth.join("profiles/work/account_id.json"),
            "\"11111111-aaaa\"",
        )
        .unwrap();
        let found = scan(temp.path()).unwrap();
        let data = temp.path().join("data");
        let dir = link_sign_in(&data, &found.accounts[0], "work").unwrap();
        let user = temp.path().join(".claude.json");
        std::fs::write(dir.join(".claude.json"), r#"{"tips":1}"#).unwrap();
        // The user's config names another account: nothing is written.
        std::fs::write(
            &user,
            r#"{"oauthAccount":{"accountUuid":"22222222-bbbb","emailAddress":"other"}}"#,
        )
        .unwrap();
        assert!(!seed_identity(&dir, &user));
        assert_eq!(
            crate::files::read_object(&dir.join(".claude.json")).unwrap(),
            serde_json::from_str::<Map<String, Value>>(r#"{"tips":1}"#).unwrap()
        );
        // While it is clauth's active account, the user's names it.
        std::fs::write(
            &user,
            r#"{"oauthAccount":{"accountUuid":"11111111-aaaa","emailAddress":"work"}}"#,
        )
        .unwrap();
        assert!(seed_identity(&dir, &user));
        let own = crate::files::read_object(&dir.join(".claude.json")).unwrap();
        assert_eq!(own["oauthAccount"]["emailAddress"], "work");
        assert_eq!(own["tips"], 1);
        // clauth's directory is only read.
        assert_eq!(
            std::fs::read_to_string(clauth.join("profiles/work/account_id.json")).unwrap(),
            "\"11111111-aaaa\""
        );
    }

    #[test]
    fn ids_come_from_names() {
        assert_eq!(account_id_for("Work", &[]), "work");
        assert_eq!(account_id_for("My Max!", &[]), "my-max");
        assert_eq!(account_id_for("work", &["work".into()]), "work-2");
        assert_eq!(account_id_for("__", &[]), "clauth-__");
    }

    #[test]
    fn clauth_s_active_profiles_are_read_from_its_status() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(active_profiles(temp.path()), (None, None));
        std::fs::write(
            temp.path().join("status.json"),
            r#"{"schema":2,"active_profile":"perso","active_codex_profile":null,"profiles":[]}"#,
        )
        .unwrap();
        assert_eq!(active_profiles(temp.path()), (Some("perso".into()), None));
    }
}
