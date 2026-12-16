//! The user's own sign-ins (`~/.claude/.credentials.json`,
//! `~/.codex/auth.json`) follow an account: each is a link to the sign-in
//! of the account Roamgate runs the user's own agent on, so a plain
//! `claude` (or `codex`) in a terminal and a session that runs on no
//! account use it, and move with it when the account chain moves.
//!
//! Which account each agent's own sign-in follows is Roamgate's own
//! record, `<data>/accounts/own.json` (`{claude: {profile, since},
//! codex: {...}, linked: {claude, codex}}`, `linked` once Roamgate made
//! that sign-in a link): set by the user, by a take-over from clauth
//! (clauth's active account) and by the account chain.
//!
//! Claude Code saves its credentials by removing the file and writing a
//! new one, which turns the link into a file of its own. That file is
//! kept beside it (`.credentials.json.replaced-<date>`; the first file
//! Roamgate ever replaces, the user's sign-in before Roamgate, as
//! `.credentials.json.before-roamgate-<date>`), what it holds that the
//! account lacks is taken into the account (MCP logins; a sign-in Claude
//! Code refreshed itself, once the link has pointed at that account for
//! [`ADOPT_AFTER_MS`]), and the link is made again.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::clauth::{freshness, refresh_token};
use crate::files::{DirLock, clear_quarantine, read_object, write_private, write_private_bytes};
use crate::{AccountAgent, UserDirs, accounts_root};

/// A sign-in found in place of the link is taken as the linked account's
/// own only when the link has pointed at that account at least this long
/// before it was written: an agent that read another account's sign-in
/// just before the link moved could write that one.
pub const ADOPT_AFTER_MS: i64 = 2 * 60 * 1000;

/// Which account an agent's own sign-in follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnAccount {
    pub profile: String,
    /// Since when (ms).
    pub since: i64,
}

/// `<data>/accounts/own.json`.
pub fn own_path(data_root: &Path) -> PathBuf {
    accounts_root(data_root).join("own.json")
}

fn key(agent: AccountAgent) -> Option<&'static str> {
    match agent {
        AccountAgent::Claude => Some("claude"),
        AccountAgent::Codex => Some("codex"),
        AccountAgent::Agy => None,
    }
}

/// The account an agent's own sign-in follows, when one is set.
pub fn own_account(data_root: &Path, agent: AccountAgent) -> Option<OwnAccount> {
    let record = read_object(&own_path(data_root))?;
    let entry = record.get(key(agent)?)?;
    Some(OwnAccount {
        profile: entry.get("profile")?.as_str()?.to_owned(),
        since: entry.get("since").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// Sets (or, with None, stops) the account an agent's own sign-in
/// follows. Setting the one it follows already changes nothing.
pub fn set_own_account(
    data_root: &Path,
    agent: AccountAgent,
    profile: Option<&str>,
    now_ms: i64,
) -> io::Result<()> {
    let Some(key) = key(agent) else {
        return Err(io::Error::other("agy has no sign-in of its own to follow"));
    };
    let path = own_path(data_root);
    let mut record = read_object(&path).unwrap_or_default();
    match profile {
        Some(profile)
            if record
                .get(key)
                .and_then(|entry| entry.get("profile"))
                .and_then(Value::as_str)
                == Some(profile) =>
        {
            return Ok(());
        }
        Some(profile) => {
            record.insert(key.into(), json!({"profile": profile, "since": now_ms}));
        }
        None => {
            if record.shift_remove(key).is_none() {
                return Ok(());
            }
        }
    }
    roamgate_base::private::create_private_dir(&accounts_root(data_root))?;
    write_private(&path, &record)
}

/// The user's own sign-in file of an agent.
pub fn user_sign_in(user: &UserDirs, agent: AccountAgent) -> PathBuf {
    match agent {
        AccountAgent::Codex => user.codex_home.join("auth.json"),
        _ => user.claude_dir.join(".credentials.json"),
    }
}

fn account_sign_in(dir: &Path, agent: AccountAgent) -> PathBuf {
    dir.join(match agent {
        AccountAgent::Codex => "auth.json",
        _ => ".credentials.json",
    })
}

/// What [`keep_own_linked`] found and did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnLink {
    /// Already the link to the account's sign-in.
    Linked,
    /// The link was made (again). `kept`: the file found in its place,
    /// kept under this name; `adopted`: the sign-in it held was fresher
    /// and became the account's; `was`: where a link found there pointed.
    Made {
        kept: Option<PathBuf>,
        adopted: bool,
        was: Option<PathBuf>,
    },
    /// Left as it is, and why.
    Skipped(String),
}

/// `20260101-000000` for an instant (UTC).
pub(crate) fn stamp(now_ms: i64) -> String {
    let iso = roamgate_base::log::iso_millis(now_ms);
    let digits: String = iso.chars().take(19).filter(char::is_ascii_digit).collect();
    if digits.len() == 14 {
        format!("{}-{}", &digits[..8], &digits[8..])
    } else {
        now_ms.to_string()
    }
}

pub(crate) fn free_name(path: &Path, what: &str, now_ms: i64) -> PathBuf {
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

/// Whether Roamgate ever made an agent's own sign-in a link (`linked` of
/// its `own.json`): until then a file found there is the user's sign-in
/// before Roamgate.
pub fn ever_linked(data_root: &Path, agent: AccountAgent) -> bool {
    key(agent).is_some_and(|key| {
        read_object(&own_path(data_root))
            .and_then(|record| record.get("linked")?.get(key)?.as_bool())
            .unwrap_or(false)
    })
}

fn mark_linked(data_root: &Path, agent: AccountAgent) -> io::Result<()> {
    let Some(key) = key(agent) else {
        return Ok(());
    };
    let path = own_path(data_root);
    let mut record = read_object(&path).unwrap_or_default();
    let linked = record.entry("linked").or_insert_with(|| json!({}));
    if !linked.is_object() {
        *linked = json!({});
    }
    linked[key] = json!(true);
    roamgate_base::private::create_private_dir(&accounts_root(data_root))?;
    write_private(&path, &record)
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(any(unix, windows)))]
fn symlink(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "no links here"))
}

/// Makes `link` a link to `target`, in one rename.
fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    let staged = link.with_file_name(format!(
        "{}.link-{}",
        link.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&staged);
    symlink(target, &staged)?;
    std::fs::rename(&staged, link).inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })
}

fn modified_ms(path: &Path) -> Option<i64> {
    let at = std::fs::symlink_metadata(path).ok()?.modified().ok()?;
    at.duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis()
        .try_into()
        .ok()
}

/// Takes into the account what the file found in place of the link holds
/// that the account lacks: MCP logins (Claude), and its sign-in when it is
/// another (refreshed) and fresher one, written once the link had pointed
/// at the account for [`ADOPT_AFTER_MS`]. True when the sign-in was taken.
fn adopt(
    agent: AccountAgent,
    found: &Map<String, Value>,
    found_at: Option<i64>,
    account_dir: &Path,
    since_ms: i64,
) -> io::Result<bool> {
    let path = account_sign_in(account_dir, agent);
    let mut account = read_object(&path).unwrap_or_default();
    let mut changed = false;
    if agent == AccountAgent::Claude
        && let Some(logins) = found.get("mcpOAuth").and_then(Value::as_object)
    {
        let expires = |login: &Value| login.get("expiresAt").and_then(Value::as_i64).unwrap_or(0);
        let mut own = account
            .get("mcpOAuth")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (server, login) in logins {
            if own
                .get(server)
                .is_none_or(|kept| expires(kept) < expires(login))
            {
                own.insert(server.clone(), login.clone());
                changed = true;
            }
        }
        if changed {
            account.insert("mcpOAuth".into(), Value::Object(own));
        }
    }
    let another = refresh_token(agent, found).is_some()
        && refresh_token(agent, found) != refresh_token(agent, &account);
    let fresher = freshness(agent, found) > freshness(agent, &account);
    let settled = found_at.is_some_and(|at| at >= since_ms + ADOPT_AFTER_MS);
    let adopted = another && fresher && settled;
    if adopted {
        match agent {
            AccountAgent::Codex => {
                for (key, value) in found {
                    account.insert(key.clone(), value.clone());
                }
            }
            _ => {
                if let Some(oauth) = found.get("claudeAiOauth") {
                    account.insert("claudeAiOauth".into(), oauth.clone());
                }
            }
        }
        changed = true;
    }
    if changed {
        write_private(&path, &account)?;
    }
    if adopted {
        clear_quarantine(account_dir);
    }
    Ok(adopted)
}

/// Keeps the user's own sign-in of `agent` the link to the sign-in of the
/// account in `account_dir` (see the module), followed since `since_ms`.
/// Claude Code keeps a macOS sign-in in the Keychain: Claude's is left
/// there as it is. An account clauth still manages, or with no sign-in
/// yet, is not linked to.
pub fn keep_own_linked(
    user: &UserDirs,
    data_root: &Path,
    agent: AccountAgent,
    account_dir: &Path,
    since_ms: i64,
    now_ms: i64,
) -> io::Result<OwnLink> {
    if agent == AccountAgent::Agy {
        return Ok(OwnLink::Skipped("agy has no sign-in of its own".into()));
    }
    if agent == AccountAgent::Claude && crate::keychain::native_keychain() {
        return Ok(OwnLink::Skipped(
            "Claude Code keeps its sign-in in the Keychain here".into(),
        ));
    }
    if let Some(profile) = crate::clauth::managed_by_clauth(account_dir) {
        return Ok(OwnLink::Skipped(format!(
            "clauth still manages its sign-in (its profile {profile}): take it over first"
        )));
    }
    let target = account_sign_in(account_dir, agent);
    if !std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_file()) {
        return Ok(OwnLink::Skipped("the account is not signed in".into()));
    }
    let user_file = user_sign_in(user, agent);
    if let Some(parent) = user_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let found = std::fs::symlink_metadata(&user_file).ok();
    let mut kept = None;
    let mut adopted = false;
    let mut was = None;
    match &found {
        Some(meta) if meta.file_type().is_symlink() => {
            let pointed = std::fs::read_link(&user_file)?;
            if pointed == target {
                sync_identity(user, agent, account_dir)?;
                return Ok(OwnLink::Linked);
            }
            was = Some(pointed);
        }
        Some(_) => {
            let lock_name = match agent {
                AccountAgent::Codex => "codex-refresh.lock",
                _ => "claude-refresh.lock",
            };
            // The account's own refresh is not raced: a pass that cannot
            // take its lock tries again at the next.
            let Ok(Some(_lock)) = DirLock::try_take(account_dir, lock_name) else {
                return Ok(OwnLink::Skipped("the account is being refreshed".into()));
            };
            let what = if ever_linked(data_root, agent) {
                "replaced"
            } else {
                "before-roamgate"
            };
            let backup = free_name(&user_file, what, now_ms);
            // A hard link keeps the file under its new name while the
            // sign-in path never goes missing; a copy where none can be made.
            if std::fs::hard_link(&user_file, &backup).is_err() {
                write_private_bytes(&backup, &std::fs::read(&user_file)?)?;
            }
            kept = Some(backup);
            if let Some(object) = read_object(&user_file) {
                adopted = adopt(
                    agent,
                    &object,
                    modified_ms(&user_file),
                    account_dir,
                    since_ms,
                )?;
            }
            make_link(&target, &user_file)?;
            mark_linked(data_root, agent)?;
            sync_identity(user, agent, account_dir)?;
            return Ok(OwnLink::Made { kept, adopted, was });
        }
        None => {}
    }
    make_link(&target, &user_file)?;
    mark_linked(data_root, agent)?;
    sync_identity(user, agent, account_dir)?;
    Ok(OwnLink::Made { kept, adopted, was })
}

/// Gives the user's `.claude.json` the identity (`oauthAccount`) of the
/// account its sign-in follows, when that account has one and it differs:
/// what Claude Code shows and starts with.
pub(crate) fn sync_identity(
    user: &UserDirs,
    agent: AccountAgent,
    account_dir: &Path,
) -> io::Result<()> {
    if agent != AccountAgent::Claude {
        return Ok(());
    }
    let Some(identity) = read_object(&account_dir.join(".claude.json"))
        .and_then(|own| own.get("oauthAccount").cloned())
        .filter(Value::is_object)
    else {
        return Ok(());
    };
    let Some(mut config) = read_object(&user.claude_json) else {
        return Ok(());
    };
    if config.get("oauthAccount") == Some(&identity) {
        return Ok(());
    }
    config.insert("oauthAccount".into(), identity);
    write_private(&user.claude_json, &config)
}

/// Each agent's own sign-in kept the link to the account it follows:
/// `own` gives, per agent, that account's directory and since when. What
/// it did, for the log.
pub fn keep_all_linked(
    user: &UserDirs,
    data_root: &Path,
    own: &[(AccountAgent, PathBuf, i64)],
    now_ms: i64,
) -> Vec<String> {
    let mut said = Vec::new();
    for (agent, dir, since) in own {
        let file = user_sign_in(user, *agent);
        match keep_own_linked(user, data_root, *agent, dir, *since, now_ms) {
            Ok(OwnLink::Made { kept, adopted, was }) => said.push(format!(
                "{}: now the link to {}{}{}{}",
                file.display(),
                account_sign_in(dir, *agent).display(),
                was.map(|was| format!(", in place of the link to {}", was.display()))
                    .unwrap_or_default(),
                kept.map(|kept| format!(", the file found kept as {}", kept.display()))
                    .unwrap_or_default(),
                if adopted {
                    ", its fresher sign-in taken into the account"
                } else {
                    ""
                }
            )),
            Ok(OwnLink::Linked) => {}
            Ok(OwnLink::Skipped(why)) => {
                said.push(format!("{}: not linked: {why}", file.display()));
            }
            Err(error) => said.push(format!(
                "{}: could not be linked to the account: {error}",
                file.display()
            )),
        }
    }
    said
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct World {
        _temp: tempfile::TempDir,
        user: UserDirs,
        data: PathBuf,
        work: PathBuf,
        perso: PathBuf,
    }

    fn world() -> World {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let data = temp.path().join("data");
        let account = |id: &str, refresh: &str, uuid: &str| {
            let dir = crate::account_dir(&data, AccountAgent::Claude, id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join(".credentials.json"),
                json!({"claudeAiOauth": {"accessToken": "a", "refreshToken": refresh, "expiresAt": 100}})
                    .to_string(),
            )
            .unwrap();
            std::fs::write(
                dir.join(".claude.json"),
                json!({"oauthAccount": {"accountUuid": uuid}}).to_string(),
            )
            .unwrap();
            dir
        };
        let work = account("work", "rw", "u-work");
        let perso = account("perso", "rp", "u-perso");
        World {
            user: UserDirs::of(&home, &|_| None),
            _temp: temp,
            data,
            work,
            perso,
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn at(iso: &str) -> i64 {
        roamgate_base::log::parse_iso_millis(iso).unwrap()
    }

    #[test]
    fn the_own_account_is_recorded_per_agent() {
        let world = world();
        assert!(own_account(&world.data, AccountAgent::Claude).is_none());
        set_own_account(&world.data, AccountAgent::Claude, Some("work"), 5).unwrap();
        set_own_account(&world.data, AccountAgent::Claude, Some("work"), 9).unwrap();
        assert_eq!(
            own_account(&world.data, AccountAgent::Claude),
            Some(OwnAccount {
                profile: "work".into(),
                since: 5
            })
        );
        assert!(own_account(&world.data, AccountAgent::Codex).is_none());
        assert!(set_own_account(&world.data, AccountAgent::Agy, Some("x"), 0).is_err());
        set_own_account(&world.data, AccountAgent::Claude, None, 0).unwrap();
        assert!(own_account(&world.data, AccountAgent::Claude).is_none());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_user_s_sign_in_becomes_the_link_its_first_file_kept_and_follows_the_account() {
        let world = world();
        let own = user_sign_in(&world.user, AccountAgent::Claude);
        let before = json!({
            "claudeAiOauth": {"accessToken": "x", "refreshToken": "rx", "expiresAt": 1},
            "mcpOAuth": {"gh": {"refreshToken": "g", "expiresAt": 7}},
        });
        std::fs::write(&own, before.to_string()).unwrap();
        std::fs::write(
            &world.user.claude_json,
            json!({"numStartups": 3, "oauthAccount": {"accountUuid": "u-x"}}).to_string(),
        )
        .unwrap();
        let now = at("2026-12-09T10:00:00Z");
        let made = keep_own_linked(
            &world.user,
            &world.data,
            AccountAgent::Claude,
            &world.work,
            now,
            now,
        )
        .unwrap();
        let backup = own.with_file_name(".credentials.json.before-roamgate-20261209-100000");
        assert_eq!(
            made,
            OwnLink::Made {
                kept: Some(backup.clone()),
                adopted: false,
                was: None
            }
        );
        assert_eq!(
            std::fs::read_link(&own).unwrap(),
            world.work.join(".credentials.json")
        );
        assert_eq!(
            serde_json::from_str::<Value>(&std::fs::read_to_string(&backup).unwrap()).unwrap(),
            before
        );
        // The account keeps its sign-in, gains the user's MCP logins.
        let work = read_object(&world.work.join(".credentials.json")).unwrap();
        assert_eq!(work["claudeAiOauth"]["refreshToken"], "rw");
        assert_eq!(work["mcpOAuth"]["gh"]["refreshToken"], "g");
        // The user's config names the account Claude Code runs on.
        let config = read_object(&world.user.claude_json).unwrap();
        assert_eq!(config["oauthAccount"]["accountUuid"], "u-work");
        assert_eq!(config["numStartups"], 3);
        assert_eq!(
            keep_own_linked(
                &world.user,
                &world.data,
                AccountAgent::Claude,
                &world.work,
                now,
                now
            )
            .unwrap(),
            OwnLink::Linked
        );
        // The chain moves it: the link follows, nothing to keep.
        let later = now + 60_000;
        assert_eq!(
            keep_own_linked(
                &world.user,
                &world.data,
                AccountAgent::Claude,
                &world.perso,
                later,
                later
            )
            .unwrap(),
            OwnLink::Made {
                kept: None,
                adopted: false,
                was: Some(world.work.join(".credentials.json"))
            }
        );
        assert_eq!(
            read_object(&world.user.claude_json).unwrap()["oauthAccount"]["accountUuid"],
            "u-perso"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn claude_code_s_own_save_is_kept_and_a_refresh_it_made_reaches_the_account() {
        let world = world();
        let own = user_sign_in(&world.user, AccountAgent::Claude);
        let since = at("2026-12-09T10:00:00Z");
        keep_own_linked(
            &world.user,
            &world.data,
            AccountAgent::Claude,
            &world.work,
            since,
            since,
        )
        .unwrap();
        // Claude Code refreshed the sign-in itself and saved it as a file of
        // its own, well after the link was made.
        std::fs::remove_file(&own).unwrap();
        let refreshed = json!({"claudeAiOauth": {"accessToken": "a2", "refreshToken": "rw2", "expiresAt": 500}});
        std::fs::write(&own, refreshed.to_string()).unwrap();
        let now = since + ADOPT_AFTER_MS + 60_000;
        std::fs::File::options()
            .write(true)
            .open(&own)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(now as u64))
            .unwrap();
        let backup = own.with_file_name(".credentials.json.replaced-20261209-100300");
        assert_eq!(
            keep_own_linked(
                &world.user,
                &world.data,
                AccountAgent::Claude,
                &world.work,
                since,
                now
            )
            .unwrap(),
            OwnLink::Made {
                kept: Some(backup.clone()),
                adopted: true,
                was: None
            }
        );
        let work = read_object(&world.work.join(".credentials.json")).unwrap();
        assert_eq!(work["claudeAiOauth"]["refreshToken"], "rw2");
        assert!(
            std::fs::symlink_metadata(&own)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        // Written right after the link moved: another account's, maybe;
        // only kept.
        let moved = now + 1_000;
        keep_own_linked(
            &world.user,
            &world.data,
            AccountAgent::Claude,
            &world.perso,
            moved,
            moved,
        )
        .unwrap();
        std::fs::remove_file(&own).unwrap();
        std::fs::write(
            &own,
            json!({"claudeAiOauth": {"accessToken": "a3", "refreshToken": "rw3", "expiresAt": 900}})
                .to_string(),
        )
        .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&own)
            .unwrap()
            .set_modified(
                std::time::UNIX_EPOCH + std::time::Duration::from_millis(moved as u64 + 5_000),
            )
            .unwrap();
        let Ok(OwnLink::Made {
            kept: Some(_),
            adopted: false,
            ..
        }) = keep_own_linked(
            &world.user,
            &world.data,
            AccountAgent::Claude,
            &world.perso,
            moved,
            moved + 9_000,
        )
        else {
            panic!("kept, not adopted");
        };
        let perso = read_object(&world.perso.join(".credentials.json")).unwrap();
        assert_eq!(perso["claudeAiOauth"]["refreshToken"], "rp");
    }

    #[test]
    fn codex_s_own_sign_in_follows_its_account_and_a_clauth_link_is_replaced() {
        let world = world();
        let codex = crate::account_dir(&world.data, AccountAgent::Codex, "codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(
            codex.join("auth.json"),
            json!({"tokens": {"refresh_token": "rc"}, "last_refresh": "2026-12-01T00:00:00Z"})
                .to_string(),
        )
        .unwrap();
        let clauth_file = world.user.home.join("clauth-codex-auth.json");
        std::fs::write(&clauth_file, "{}").unwrap();
        std::fs::create_dir_all(&world.user.codex_home).unwrap();
        let own = user_sign_in(&world.user, AccountAgent::Codex);
        std::os::unix::fs::symlink(&clauth_file, &own).unwrap();
        let said = keep_all_linked(
            &world.user,
            &world.data,
            &[(AccountAgent::Codex, codex.clone(), 0)],
            0,
        );
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("in place of the link to"), "{said:?}");
        assert_eq!(std::fs::read_link(&own).unwrap(), codex.join("auth.json"));
        assert_eq!(std::fs::read_to_string(&clauth_file).unwrap(), "{}");
    }

    #[test]
    fn an_account_clauth_manages_or_not_signed_in_is_not_linked_to() {
        let world = world();
        std::fs::remove_file(world.perso.join(".credentials.json")).unwrap();
        assert!(matches!(
            keep_own_linked(
                &world.user,
                &world.data,
                AccountAgent::Codex,
                &world.perso,
                0,
                0
            )
            .unwrap(),
            OwnLink::Skipped(_)
        ));
        let record = crate::files::state_file(&world.work, "clauth.json").unwrap();
        std::fs::write(&record, r#"{"profile":"work","file":"/x"}"#).unwrap();
        assert!(matches!(
            keep_own_linked(
                &world.user,
                &world.data,
                AccountAgent::Claude,
                &world.work,
                0,
                0
            )
            .unwrap(),
            OwnLink::Skipped(_)
        ));
        assert!(!user_sign_in(&world.user, AccountAgent::Claude).exists());
    }
}
