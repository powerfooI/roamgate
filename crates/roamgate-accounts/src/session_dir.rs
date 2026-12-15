//! A Claude session's own configuration directory, so its account can be
//! switched while it runs: `<data>/accounts/claude-sessions/<session>`.
//!
//! Adapted from clauth (https://github.com/uwuclxdy/clauth, MIT licence,
//! Copyright (c) 2026 cloudy), src/runtime.rs: a session runs against a
//! directory of its own that links every entry of its account's directory,
//! `.credentials.json` included, and keeps a `.claude.json` of its own. A
//! switch ([`swap`]) repoints the links at another account, stamps the new
//! sign-in's modification time (Claude Code reads its credentials file
//! again whenever that time moves) and drops the identity block of the
//! session's `.claude.json` (`oauthAccount`), so Claude Code derives it
//! again from the new token: the session's next request runs on the other
//! account, with no restart. clauth's watchdog comes with it
//! ([`reconcile`]): a sign-in Claude Code refreshed by saving its own file
//! over the link goes back into the account's store (the account's refresh
//! token was spent by that refresh), and the link is made again.
//!
//! On macOS Claude Code keeps the sign-in in the Keychain item named after
//! the configuration directory (`Claude Code-credentials-<hash>`,
//! [`crate::keychain`]), not in the file: there, as clauth does with its
//! per-session item, the session directory has an item of its own holding
//! its account's sign-in, and a switch carries a sign-in Claude Code
//! refreshed in it back to the account it leaves, then writes the new
//! account's there (the MCP logins of the item kept). Claude Code reads the
//! item again after its cache (about 30 s), with no restart. The watchdog
//! keeps the session's item and its account's in step both ways: the newer
//! sign-in (by `expiresAt`) wins.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use roamgate_base::private::create_private_dir;
use serde_json::Value;

use crate::files::{read_object, write_private};
use crate::keychain::{Item, Keychain, namespaced_service};

/// The directory of the session directories, beside the agents' account
/// directories: `<data>/accounts/claude-sessions`.
pub const SESSIONS: &str = "claude-sessions";

const CREDENTIALS: &str = ".credentials.json";
const CLAUDE_JSON: &str = ".claude.json";
/// The account a session directory is on, as a path: what tells it when its
/// credentials link was replaced by a file.
const ACCOUNT_MARK: &str = ".roamgate-account";
/// The identity Claude Code derives again from a new token.
const IDENTITY_KEYS: [&str; 1] = ["oauthAccount"];
/// The process id of the pane holder that started a session on the
/// directory: what tells it is in use where processes' environments
/// cannot be read (macOS).
const HOLDER_MARK: &str = ".roamgate-holder";

/// Whether a session can run on a directory of its own here: on Linux
/// (its sign-in a link), and where the Keychain holds Claude Code's
/// sign-ins (its own item).
pub fn supported(keychain: Option<&Keychain>) -> bool {
    keychain.is_some() || cfg!(target_os = "linux")
}

/// Notes the pane holder (its process id) running a session on the
/// directory.
pub fn mark_holder(session_dir: &Path, pid: u32) -> io::Result<()> {
    std::fs::write(session_dir.join(HOLDER_MARK), pid.to_string())
}

/// Whether the pane holder that last started a session on the directory
/// still runs; None when none was noted.
pub fn holder_alive(session_dir: &Path) -> Option<bool> {
    let pid = std::fs::read_to_string(session_dir.join(HOLDER_MARK))
        .ok()?
        .trim()
        .parse::<i32>()
        .ok()?;
    Some(roamgate_base::process::pid_alive(pid))
}

/// Switches the running session `session` from the account directory
/// `from` to `to`, in place: refused (the caller restarts it) unless it
/// runs on its own directory, on `from`.
pub fn switch(
    session: &str,
    from: &Path,
    to: &Path,
    keychain: Option<&Keychain>,
) -> Result<(), String> {
    if !supported(keychain) {
        return Err("a session cannot run on a directory of its own here".into());
    }
    let dir = session_dir_of(to, session).ok_or("not an account's session")?;
    if account_of(&dir).as_deref() != Some(from) {
        return Err("the session does not run on its own directory on that account".into());
    }
    if !crate::live::session_in_use(&dir) {
        return Err("no process runs on the session's directory".into());
    }
    swap(&dir, to, keychain).map_err(|error| error.to_string())
}

/// The session directory of `session` beside the account directory
/// `account_dir` (`<data>/accounts/claude/<id>`); None for an id that is not
/// a plain session id.
pub fn session_dir_of(account_dir: &Path, session: &str) -> Option<PathBuf> {
    if !session_id_valid(session) {
        return None;
    }
    // Only an account's directory (`<data>/accounts/claude/<id>`), never a
    // profile's own CLAUDE_CONFIG_DIR elsewhere.
    let agent = account_dir.parent()?;
    let accounts = agent.parent()?;
    (agent.file_name()? == "claude" && accounts.file_name()? == "accounts")
        .then(|| accounts.join(SESSIONS).join(session))
}

fn session_id_valid(session: &str) -> bool {
    (1..=80).contains(&session.len())
        && session
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Whether `dir` is a session directory: `<data>/accounts/claude-sessions/
/// <session>`.
pub fn is_session_dir(dir: &Path) -> bool {
    let parent = dir.parent();
    parent
        .and_then(Path::file_name)
        .is_some_and(|name| name == SESSIONS)
        && parent
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|name| name == "accounts")
        && dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(session_id_valid)
}

/// The account a session directory is on now.
pub fn account_of(session_dir: &Path) -> Option<PathBuf> {
    if let Ok(target) = std::fs::read_link(session_dir.join(CREDENTIALS)) {
        return target.parent().map(Path::to_path_buf);
    }
    std::fs::read_to_string(session_dir.join(ACCOUNT_MARK))
        .ok()
        .map(|text| PathBuf::from(text.trim()))
        .filter(|path| !path.as_os_str().is_empty())
}

/// Every session directory there is.
pub fn session_dirs(accounts_root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(accounts_root.join(SESSIONS)) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_session_dir(path))
        .collect();
    dirs.sort();
    dirs
}

/// The session directories on the account `account_dir` now.
pub fn sessions_on(account_dir: &Path) -> Vec<PathBuf> {
    let Some(accounts) = account_dir.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    session_dirs(accounts)
        .into_iter()
        .filter(|dir| account_of(dir).is_some_and(|account| account == account_dir))
        .collect()
}

/// Makes `session_dir` run on `account_dir`: created, every entry of the
/// account linked (its sign-in included), its own `.claude.json` (a copy of
/// the account's the first time). An account other than the one it was on
/// is a switch: the identity block of its `.claude.json` is dropped and the
/// new sign-in's time stamped, as [`swap`] does.
pub fn prepare(
    session_dir: &Path,
    account_dir: &Path,
    keychain: Option<&Keychain>,
) -> io::Result<()> {
    let login = match keychain {
        Some(keychain) => item_login(keychain, account_dir)?,
        None => account_dir
            .join(CREDENTIALS)
            .exists()
            .then(serde_json::Map::new),
    };
    let Some(login) = login else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} has no sign-in", account_dir.display()),
        ));
    };
    let before = account_of(session_dir);
    create_private_dir(session_dir)?;
    // A sign-in Claude Code saved here goes back to the account it was on
    // before the links move.
    reconcile(session_dir, keychain)?;
    let switched = before
        .as_deref()
        .is_some_and(|before| before != account_dir);
    link_entries(session_dir, account_dir)?;
    let own = session_dir.join(CLAUDE_JSON);
    if std::fs::symlink_metadata(&own).is_err() {
        if let Some(account) = read_object(&account_dir.join(CLAUDE_JSON)) {
            write_private(&own, &account)?;
        }
    } else if switched {
        drop_identity(&own)?;
    }
    if let Some(keychain) = keychain {
        // The account's sign-in in the session's own item, its MCP logins
        // kept: before the mark names the account, so that a failure
        // leaves the session on the account it was on.
        keychain
            .put(
                &namespaced_service(session_dir),
                &login,
                &kept_dir(session_dir),
                now_ms(),
            )
            .map_err(io::Error::other)?;
    }
    std::fs::write(
        session_dir.join(ACCOUNT_MARK),
        account_dir.to_string_lossy().as_bytes(),
    )?;
    if switched && keychain.is_none() {
        stamp(&account_dir.join(CREDENTIALS))?;
    }
    Ok(())
}

/// The `claudeAiOauth` of the Keychain item of a configuration directory
/// (alone, as a sign-in to put), None when it holds none.
fn item_login(
    keychain: &Keychain,
    dir: &Path,
) -> io::Result<Option<serde_json::Map<String, Value>>> {
    Ok(
        match keychain
            .read(&namespaced_service(dir))
            .map_err(io::Error::other)?
        {
            Item::Object(object) => object.get("claudeAiOauth").cloned().map(|oauth| {
                let mut login = serde_json::Map::new();
                login.insert("claudeAiOauth".into(), oauth);
                login
            }),
            _ => None,
        },
    )
}

/// Where garbled Keychain bytes found at a session's item are kept:
/// `<accounts>/keychain-kept`, as the machine's own.
fn kept_dir(session_dir: &Path) -> PathBuf {
    session_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(session_dir)
        .join("keychain-kept")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn expires(login: &serde_json::Map<String, Value>) -> i64 {
    login
        .get("claudeAiOauth")
        .and_then(|oauth| oauth.get("expiresAt"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

fn refresh_of(login: &serde_json::Map<String, Value>) -> Option<&str> {
    login
        .get("claudeAiOauth")
        .and_then(|oauth| oauth.get("refreshToken"))
        .and_then(Value::as_str)
}

/// Switches the session directory's account while its Claude Code runs:
/// its next request runs on `account_dir`.
pub fn swap(session_dir: &Path, account_dir: &Path, keychain: Option<&Keychain>) -> io::Result<()> {
    if account_of(session_dir).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not a session directory", session_dir.display()),
        ));
    }
    prepare(session_dir, account_dir, keychain)?;
    if keychain.is_some() {
        return Ok(());
    }
    // A swap back onto the same account still stamps it.
    stamp(&account_dir.join(CREDENTIALS))
}

/// The links of every entry of `account_dir` (its sign-in included), made
/// or repointed in `session_dir`; the links to entries the account no
/// longer has removed. What Claude Code wrote of its own in the session
/// directory stays.
fn link_entries(session_dir: &Path, account_dir: &Path) -> io::Result<()> {
    let mut wanted = Vec::new();
    for entry in std::fs::read_dir(account_dir)? {
        let name = entry?.file_name();
        let text = name.to_string_lossy();
        if text == CLAUDE_JSON
            || text == ".roamgate"
            || text.starts_with(".credentials.json.")
            || text.ends_with(".roamgate-tmp")
        {
            continue;
        }
        wanted.push(name);
    }
    for name in &wanted {
        relink(&account_dir.join(name), &session_dir.join(name))?;
    }
    for entry in std::fs::read_dir(session_dir)? {
        let entry = entry?;
        let path = entry.path();
        let Ok(target) = std::fs::read_link(&path) else {
            continue;
        };
        let into_an_account = target
            .parent()
            .and_then(Path::parent)
            .is_some_and(|agent| agent == account_dir.parent().unwrap_or(account_dir));
        if into_an_account && !wanted.contains(&entry.file_name()) {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// Makes `link` point at `target`, atomically: a new link renamed over the
/// old one, so Claude Code never finds none. A file there (not a link) is
/// left alone unless it is the sign-in, which [`reconcile`] handled.
fn relink(target: &Path, link: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(link) {
        Ok(meta) if meta.file_type().is_symlink() => {
            if std::fs::read_link(link)? == target {
                return Ok(());
            }
        }
        Ok(_) if link.file_name().is_some_and(|name| name != CREDENTIALS) => return Ok(()),
        _ => {}
    }
    let mut name = link.file_name().unwrap_or_default().to_os_string();
    name.push(".roamgate-link");
    let temporary = link.with_file_name(name);
    let _ = std::fs::remove_file(&temporary);
    make_link(target, &temporary)?;
    std::fs::rename(&temporary, link).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

#[cfg(unix)]
fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn make_link(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "session directories need links",
    ))
}

/// Moves the file's modification time to now: Claude Code reads its
/// credentials file again when that time moves.
fn stamp(path: &Path) -> io::Result<()> {
    std::fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(SystemTime::now())
}

fn drop_identity(claude_json: &Path) -> io::Result<()> {
    let Some(mut object) = read_object(claude_json) else {
        return Ok(());
    };
    let mut changed = false;
    for key in IDENTITY_KEYS {
        changed |= object.shift_remove(key).is_some();
    }
    if changed {
        write_private(claude_json, &object)?;
    }
    Ok(())
}

/// What [`reconcile`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reconciled {
    /// The sign-in is the account's link: nothing to do.
    Linked,
    /// Claude Code had saved a sign-in of its own over the link: the newer
    /// one went to the account (`kept` true) or the account's stayed, and
    /// the link was made again.
    Relinked { kept: bool },
}

/// clauth's watchdog: a sign-in Claude Code saved over the session's link
/// (a refresh) goes back into its account's store when it is newer than
/// the store's (by `claudeAiOauth.expiresAt`), and the link is made again.
/// With the Keychain, the session's item and its account's: the newer
/// sign-in goes to the other (`kept`: the session's went to the account).
pub fn reconcile(session_dir: &Path, keychain: Option<&Keychain>) -> io::Result<Reconciled> {
    if let Some(keychain) = keychain {
        return reconcile_items(session_dir, keychain);
    }
    let link = session_dir.join(CREDENTIALS);
    let Ok(meta) = std::fs::symlink_metadata(&link) else {
        return Ok(Reconciled::Linked);
    };
    if meta.file_type().is_symlink() {
        return Ok(Reconciled::Linked);
    }
    let Some(account) = std::fs::read_to_string(session_dir.join(ACCOUNT_MARK))
        .ok()
        .map(|text| PathBuf::from(text.trim()))
        .filter(|path| !path.as_os_str().is_empty())
    else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} does not say its account", session_dir.display()),
        ));
    };
    let Some(saved) = read_object(&link) else {
        // Being written: the next pass.
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "the session's sign-in is being written",
        ));
    };
    let store = account.join(CREDENTIALS);
    let kept = read_object(&store).is_none_or(|stored| expires(&saved) > expires(&stored));
    if kept {
        write_private(&store, &saved)?;
    }
    relink(&store, &link)?;
    Ok(Reconciled::Relinked { kept })
}

fn marked_account(session_dir: &Path) -> Option<PathBuf> {
    std::fs::read_to_string(session_dir.join(ACCOUNT_MARK))
        .ok()
        .map(|text| PathBuf::from(text.trim()))
        .filter(|path| !path.as_os_str().is_empty())
}

fn reconcile_items(session_dir: &Path, keychain: &Keychain) -> io::Result<Reconciled> {
    // Not on an account yet: nothing of its own to give back.
    let Some(account) = marked_account(session_dir) else {
        return Ok(Reconciled::Linked);
    };
    let Some(session) = item_login(keychain, session_dir)? else {
        return Ok(Reconciled::Linked);
    };
    let stored = item_login(keychain, &account)?;
    if let Some(stored) = &stored
        && refresh_of(stored) == refresh_of(&session)
        && expires(stored) == expires(&session)
    {
        return Ok(Reconciled::Linked);
    }
    let kept = stored
        .as_ref()
        .is_none_or(|stored| expires(&session) > expires(stored));
    let (service, login) = if kept {
        (namespaced_service(&account), &session)
    } else {
        (
            namespaced_service(session_dir),
            stored.as_ref().unwrap_or(&session),
        )
    };
    keychain
        .put(&service, login, &kept_dir(session_dir), now_ms())
        .map_err(io::Error::other)?;
    Ok(Reconciled::Relinked { kept })
}

/// The session directories' `.claude.json`, for
/// [`crate::json_sync::sync_claude_json`]: each keeps its account's own
/// keys and takes the shared ones.
pub fn claude_jsons(accounts_root: &Path) -> Vec<PathBuf> {
    session_dirs(accounts_root)
        .into_iter()
        .map(|dir| dir.join(CLAUDE_JSON))
        .collect()
}

/// How long a session directory no process uses stays.
pub const KEEP_MS: i64 = 24 * 60 * 60 * 1000;

/// Removes the session directories no process runs on (`in_use`) and
/// nothing touched for [`KEEP_MS`], after giving back a sign-in Claude Code
/// saved there. Returns the directories removed.
pub fn collect(
    accounts_root: &Path,
    in_use: &dyn Fn(&Path) -> bool,
    now: SystemTime,
    keychain: Option<&Keychain>,
) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for dir in session_dirs(accounts_root) {
        let touched = std::fs::symlink_metadata(dir.join(ACCOUNT_MARK))
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let idle = now
            .duration_since(touched)
            .is_ok_and(|idle| idle.as_millis() as i64 >= KEEP_MS);
        if !idle || in_use(&dir) {
            continue;
        }
        if reconcile(&dir, keychain).is_err() {
            continue;
        }
        if let Some(keychain) = keychain
            && keychain.delete(&namespaced_service(&dir)).is_err()
        {
            continue;
        }
        if std::fs::remove_dir_all(&dir).is_ok() {
            removed.push(dir);
        }
    }
    removed
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;

    fn account(root: &Path, id: &str, expires: i64) -> PathBuf {
        let dir = root.join("accounts/claude").join(id);
        std::fs::create_dir_all(dir.join("todos")).unwrap();
        std::fs::write(
            dir.join(CREDENTIALS),
            json!({"claudeAiOauth": {"accessToken": id, "expiresAt": expires}}).to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join(CLAUDE_JSON),
            json!({"oauthAccount": {"emailAddress": id}, "theme": "dark"}).to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join(".roamgate")).unwrap();
        dir
    }

    fn credentials_of(session: &Path) -> String {
        let text = std::fs::read_to_string(session.join(CREDENTIALS)).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        value["claudeAiOauth"]["accessToken"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn only_an_account_s_directory_has_session_directories() {
        let data = Path::new("/d");
        assert_eq!(
            session_dir_of(&data.join("accounts/claude/work"), "s-1"),
            Some(data.join("accounts/claude-sessions/s-1"))
        );
        assert_eq!(
            session_dir_of(Path::new("/home/u/.claude-alt"), "s-1"),
            None
        );
        assert_eq!(session_dir_of(&data.join("accounts/codex/c"), "s-1"), None);
        assert_eq!(
            session_dir_of(&data.join("accounts/claude/work"), "../x"),
            None
        );
    }

    #[test]
    fn a_session_runs_on_links_to_its_account_and_a_copy_of_its_claude_json() {
        let temp = tempfile::tempdir().unwrap();
        let perso = account(temp.path(), "perso", 1);
        let session = session_dir_of(&perso, "2558f101-dbd3").unwrap();
        assert_eq!(
            session,
            temp.path().join("accounts/claude-sessions/2558f101-dbd3")
        );
        assert!(is_session_dir(&session));
        assert!(session_dir_of(&perso, "../x").is_none());
        prepare(&session, &perso, None).unwrap();
        assert_eq!(
            std::fs::read_link(session.join(CREDENTIALS)).unwrap(),
            perso.join(CREDENTIALS)
        );
        assert_eq!(
            std::fs::read_link(session.join("todos")).unwrap(),
            perso.join("todos")
        );
        assert!(std::fs::symlink_metadata(session.join(".roamgate")).is_err());
        let own = std::fs::symlink_metadata(session.join(CLAUDE_JSON)).unwrap();
        assert!(own.file_type().is_file(), "its own .claude.json");
        assert_eq!(account_of(&session).as_deref(), Some(perso.as_path()));
        assert_eq!(sessions_on(&perso), vec![session.clone()]);
        assert_eq!(credentials_of(&session), "perso");
    }

    #[test]
    fn a_swap_repoints_the_sign_in_drops_the_identity_and_stamps_the_new_one() {
        let temp = tempfile::tempdir().unwrap();
        let (perso, work) = (
            account(temp.path(), "perso", 1),
            account(temp.path(), "work", 1),
        );
        let session = session_dir_of(&perso, "s1").unwrap();
        prepare(&session, &perso, None).unwrap();
        // Claude Code wrote things of its own meanwhile.
        std::fs::write(session.join("own-file"), "kept").unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        std::fs::File::options()
            .write(true)
            .open(work.join(CREDENTIALS))
            .unwrap()
            .set_modified(old)
            .unwrap();
        swap(&session, &work, None).unwrap();
        assert_eq!(credentials_of(&session), "work");
        assert_eq!(
            std::fs::read_link(session.join("todos")).unwrap(),
            work.join("todos")
        );
        let claude_json = read_object(&session.join(CLAUDE_JSON)).unwrap();
        assert!(!claude_json.contains_key("oauthAccount"));
        assert_eq!(claude_json["theme"], "dark");
        let stamped = std::fs::metadata(work.join(CREDENTIALS))
            .unwrap()
            .modified()
            .unwrap();
        assert!(stamped > old, "Claude Code sees the sign-in move");
        assert_eq!(
            std::fs::read_to_string(session.join("own-file")).unwrap(),
            "kept"
        );
        assert_eq!(sessions_on(&perso), Vec::<PathBuf>::new());
        assert_eq!(sessions_on(&work), vec![session]);
        assert!(swap(&temp.path().join("nothing"), &work, None).is_err());
    }

    #[test]
    fn a_sign_in_claude_code_saved_over_the_link_goes_back_to_its_account() {
        let temp = tempfile::tempdir().unwrap();
        let (perso, work) = (
            account(temp.path(), "perso", 100),
            account(temp.path(), "work", 1),
        );
        let session = session_dir_of(&perso, "s1").unwrap();
        prepare(&session, &perso, None).unwrap();
        assert_eq!(reconcile(&session, None).unwrap(), Reconciled::Linked);
        // A refresh saved as a file of its own: newer than the store's.
        std::fs::remove_file(session.join(CREDENTIALS)).unwrap();
        std::fs::write(
            session.join(CREDENTIALS),
            json!({"claudeAiOauth": {"accessToken": "refreshed", "expiresAt": 200}}).to_string(),
        )
        .unwrap();
        assert_eq!(account_of(&session).as_deref(), Some(perso.as_path()));
        // A switch now first gives it back to perso.
        swap(&session, &work, None).unwrap();
        let stored: Value =
            serde_json::from_str(&std::fs::read_to_string(perso.join(CREDENTIALS)).unwrap())
                .unwrap();
        assert_eq!(stored["claudeAiOauth"]["accessToken"], "refreshed");
        assert_eq!(credentials_of(&session), "work");
        // An older one never replaces the store's.
        std::fs::remove_file(session.join(CREDENTIALS)).unwrap();
        std::fs::write(
            session.join(CREDENTIALS),
            json!({"claudeAiOauth": {"accessToken": "stale", "expiresAt": 0}}).to_string(),
        )
        .unwrap();
        assert_eq!(
            reconcile(&session, None).unwrap(),
            Reconciled::Relinked { kept: false }
        );
        assert_eq!(credentials_of(&session), "work");
    }

    #[test]
    fn only_idle_session_directories_nothing_runs_on_are_collected() {
        let temp = tempfile::tempdir().unwrap();
        let perso = account(temp.path(), "perso", 1);
        let (busy, idle) = (
            session_dir_of(&perso, "busy").unwrap(),
            session_dir_of(&perso, "idle").unwrap(),
        );
        prepare(&busy, &perso, None).unwrap();
        prepare(&idle, &perso, None).unwrap();
        let accounts = temp.path().join("accounts");
        let later = SystemTime::now() + std::time::Duration::from_millis(KEEP_MS as u64 + 1);
        assert!(collect(&accounts, &|_| false, SystemTime::now(), None).is_empty());
        let removed = collect(&accounts, &|dir| dir == busy.as_path(), later, None);
        assert_eq!(removed, vec![idle.clone()]);
        assert!(busy.exists() && !idle.exists());
        assert!(perso.join(CREDENTIALS).exists(), "the account stays whole");
    }

    /// An account whose sign-in is its Keychain item (macOS), as the
    /// machine's pass leaves it.
    fn item_account(root: &Path, keychain: &Keychain, id: &str, expires: i64) -> PathBuf {
        let dir = root.join("accounts/claude").join(id);
        std::fs::create_dir_all(dir.join("todos")).unwrap();
        std::fs::write(
            dir.join(CLAUDE_JSON),
            json!({"oauthAccount": {"emailAddress": id}}).to_string(),
        )
        .unwrap();
        put_login(keychain, &dir, id, expires);
        dir
    }

    fn put_login(keychain: &Keychain, dir: &Path, token: &str, expires: i64) {
        let login = json!({"claudeAiOauth": {
            "accessToken": token, "refreshToken": format!("{token}-r"), "expiresAt": expires,
        }});
        keychain
            .put(
                &namespaced_service(dir),
                login.as_object().unwrap(),
                &dir.join("kept"),
                0,
            )
            .unwrap();
    }

    fn item_of(keychain: &Keychain, dir: &Path) -> serde_json::Map<String, Value> {
        match keychain.read(&namespaced_service(dir)).unwrap() {
            Item::Object(object) => object,
            other => panic!("{other:?}"),
        }
    }

    fn token_of(keychain: &Keychain, dir: &Path) -> String {
        item_of(keychain, dir)["claudeAiOauth"]["accessToken"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn on_the_keychain_a_session_s_own_item_takes_the_account_s_sign_in_and_a_swap_carries_a_refresh_back()
     {
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(
            crate::keychain::tests::fake_security(&temp.path().join("fake")),
            "me",
        );
        let perso = item_account(temp.path(), &keychain, "perso", 1_000);
        let work = item_account(temp.path(), &keychain, "work", 2_000);
        let session = session_dir_of(&perso, "s1").unwrap();
        prepare(&session, &perso, Some(&keychain)).unwrap();
        assert_eq!(token_of(&keychain, &session), "perso");
        assert_eq!(account_of(&session).unwrap(), perso);
        // Claude Code refreshed the session's sign-in, and keeps an MCP
        // login beside it.
        let mut item = item_of(&keychain, &session);
        item["claudeAiOauth"] =
            json!({"accessToken": "perso2", "refreshToken": "perso2-r", "expiresAt": 5_000});
        item.insert("mcpOAuth".into(), json!({"server": {"accessToken": "m"}}));
        keychain
            .put(
                &namespaced_service(&session),
                &item,
                &temp.path().join("kept"),
                0,
            )
            .unwrap();
        swap(&session, &work, Some(&keychain)).unwrap();
        // The refresh went back to perso; the session runs on work, its MCP
        // login kept, its identity to derive again.
        assert_eq!(token_of(&keychain, &perso), "perso2");
        assert_eq!(token_of(&keychain, &session), "work");
        assert!(item_of(&keychain, &session).contains_key("mcpOAuth"));
        assert_eq!(account_of(&session).unwrap(), work);
        let own = read_object(&session.join(CLAUDE_JSON)).unwrap();
        assert!(!own.contains_key("oauthAccount"));
        // An account with no sign-in in its item is refused, the session
        // left where it was.
        let empty = temp.path().join("accounts/claude/empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(swap(&session, &empty, Some(&keychain)).is_err());
        assert_eq!(account_of(&session).unwrap(), work);
        assert_eq!(token_of(&keychain, &session), "work");
    }

    #[test]
    fn on_the_keychain_the_newer_sign_in_wins_both_ways_and_a_collected_session_leaves_no_item() {
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(
            crate::keychain::tests::fake_security(&temp.path().join("fake")),
            "me",
        );
        let work = item_account(temp.path(), &keychain, "work", 2_000);
        let session = session_dir_of(&work, "s1").unwrap();
        prepare(&session, &work, Some(&keychain)).unwrap();
        assert_eq!(
            reconcile(&session, Some(&keychain)).unwrap(),
            Reconciled::Linked
        );
        // The home refreshed the account: the session takes it.
        put_login(&keychain, &work, "home", 3_000);
        assert_eq!(
            reconcile(&session, Some(&keychain)).unwrap(),
            Reconciled::Relinked { kept: false }
        );
        assert_eq!(token_of(&keychain, &session), "home");
        // Claude Code refreshed in the session: the account takes it.
        put_login(&keychain, &session, "cc", 4_000);
        assert_eq!(
            reconcile(&session, Some(&keychain)).unwrap(),
            Reconciled::Relinked { kept: true }
        );
        assert_eq!(token_of(&keychain, &work), "cc");
        let later = SystemTime::now() + std::time::Duration::from_millis(KEEP_MS as u64 + 1000);
        let accounts = temp.path().join("accounts");
        assert_eq!(
            collect(&accounts, &|_| false, later, Some(&keychain)),
            vec![session.clone()]
        );
        assert_eq!(
            keychain.read(&namespaced_service(&session)).unwrap(),
            Item::Absent
        );
    }

    #[test]
    fn a_switch_needs_the_session_on_its_own_directory_on_the_account_it_leaves() {
        let temp = tempfile::tempdir().unwrap();
        // Where sign-ins are files (Linux) a session's are links; elsewhere
        // (macOS) they are Keychain items.
        let keychain = (!supported(None)).then(|| {
            Keychain::new(
                crate::keychain::tests::fake_security(&temp.path().join("fake")),
                "me",
            )
        });
        let keychain = keychain.as_ref();
        let new_account = |id: &str, expires: i64| match keychain {
            Some(keychain) => item_account(temp.path(), keychain, id, expires),
            None => account(temp.path(), id, expires),
        };
        let perso = new_account("perso", 1_000);
        let work = new_account("work", 2_000);
        assert!(switch("s1", &perso, &work, keychain).is_err());
        let session = session_dir_of(&perso, "s1").unwrap();
        prepare(&session, &perso, keychain).unwrap();
        // Its holder runs (this process): in use where environments cannot
        // be read.
        mark_holder(&session, std::process::id()).unwrap();
        assert_eq!(holder_alive(&session), Some(true));
        assert!(switch("s1", &work, &perso, keychain).is_err());
        if cfg!(not(target_os = "linux")) {
            switch("s1", &perso, &work, keychain).unwrap();
            assert_eq!(account_of(&session).unwrap(), work);
        }
    }
}
