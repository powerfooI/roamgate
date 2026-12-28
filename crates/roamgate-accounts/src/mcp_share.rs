//! The quick pass that keeps one live copy of each MCP login on this
//! machine ([`crate::mcp_sync`]): every [`SHARE_EVERY`], the sessions'
//! own directories whose credentials Claude Code saved over their link go
//! back to their accounts, their MCP logins merged server by server
//! ([`crate::session_dir::reconcile`]), then each server's freshest login
//! reaches every account's store. Keychain sessions participate in the
//! same sign-out-aware pass rather than being merged pairwise. A login one directory's Claude Code
//! refreshed is so in every other one well within the minute its server
//! still takes the refresh token spent.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::keychain::Keychain;
use crate::{UserDirs, accounts_root};

/// How often the pass runs: a few seconds, against the minute a rotating
/// refresh token stays good after its use.
pub const SHARE_EVERY: Duration = Duration::from_secs(5);

/// The Claude accounts' directories under `accounts_root` that Roamgate
/// keeps (clauth's own imports left to it).
fn claude_accounts(accounts_root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(accounts_root.join("claude")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| !name.starts_with('.'))
                && crate::clauth::managed_by_clauth(path).is_none()
        })
        .collect();
    dirs.sort();
    dirs
}

/// One pass for this machine: `user` its own configuration, `data_root`
/// Roamgate's data, `keychain` the macOS Keychain when sign-ins live
/// there. What it did or failed at, a line each (nothing when all was in
/// step).
pub fn share_mcp_logins(
    user: &UserDirs,
    data_root: &Path,
    keychain: Option<&Keychain>,
    now_ms: i64,
) -> Vec<String> {
    let mut said = Vec::new();
    let mut root = accounts_root(data_root);
    if keychain.is_some() {
        // Claude Code names an item after the real path it is given.
        root = std::fs::canonicalize(&root).unwrap_or(root);
    }
    for session in crate::session_dir::session_dirs(&root) {
        // In files, only a session whose link was replaced has anything
        // to give back; the minute's upkeep does the rest.
        if keychain.is_none()
            && std::fs::symlink_metadata(session.join(".credentials.json"))
                .map_or(true, |meta| meta.file_type().is_symlink())
        {
            continue;
        }
        match crate::session_dir::reconcile(&session, keychain) {
            Ok(_) => {}
            // Claude Code refreshing or writing there: the next pass.
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => said.push(format!("{}: {error}", session.display())),
        }
    }
    let accounts = claude_accounts(&root);
    if accounts.is_empty() {
        return said;
    }
    let shared = match keychain {
        Some(keychain) => share_keychain_logins(&root, keychain, now_ms),
        None => {
            let stores: Vec<PathBuf> = accounts
                .iter()
                .map(|dir| dir.join(".credentials.json"))
                .collect();
            crate::mcp_sync::sync_mcp_logins(
                &user.claude_dir.join(".credentials.json"),
                &stores,
                &root.join("claude").join(".mcp-sync.json"),
            )
        }
    };
    if let Err(error) = shared {
        said.push(format!("MCP logins could not be shared: {error}"));
    }
    said
}

/// Sync all Keychain MCP stores together, including independent session
/// items. Sessions precede accounts to match the reconciliation lock order.
pub(crate) fn share_keychain_logins(
    root: &Path,
    keychain: &Keychain,
    now_ms: i64,
) -> io::Result<usize> {
    let accounts = claude_accounts(root);
    if accounts.is_empty() {
        return Ok(0);
    }
    let mut dirs: Vec<PathBuf> = crate::session_dir::session_dirs(root)
        .into_iter()
        .filter(|dir| {
            crate::session_dir::account_of(dir).is_some_and(|account| accounts.contains(&account))
        })
        .collect();
    dirs.extend(accounts);
    crate::mcp_sync::sync_mcp_items(
        keychain,
        &dirs,
        &root.join("keychain-kept"),
        &root.join("claude").join(".mcp-keychain-sync.json"),
        now_ms,
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn put(path: &Path, value: Value) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, value.to_string()).unwrap();
    }

    fn mcp(path: &Path) -> Value {
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str::<Value>(&text).unwrap()["mcpOAuth"].clone()
    }

    /// A rotating server: perso's Claude Code refreshed the login; work
    /// still holds the spent refresh token. One pass later, work holds the
    /// new one, and each account keeps its own sign-in.
    #[test]
    fn a_refreshed_login_reaches_every_account_in_one_pass() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let root = data.join("accounts");
        let perso = root.join("claude/perso/.credentials.json");
        let work = root.join("claude/work/.credentials.json");
        put(
            &perso,
            json!({"claudeAiOauth": {"refreshToken": "p"},
                   "mcpOAuth": {"matrix|1": {"refreshToken": "new", "expiresAt": 200}}}),
        );
        put(
            &work,
            json!({"claudeAiOauth": {"refreshToken": "w"},
                   "mcpOAuth": {"matrix|1": {"refreshToken": "spent", "expiresAt": 100}}}),
        );
        let home = temp.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let user = UserDirs::of(&home, &|_| None);

        let said = share_mcp_logins(&user, &data, None, 0);

        assert!(said.is_empty(), "{said:?}");
        assert_eq!(mcp(&work)["matrix|1"]["refreshToken"], "new");
        let work_all: Value =
            serde_json::from_str(&std::fs::read_to_string(&work).unwrap()).unwrap();
        assert_eq!(work_all["claudeAiOauth"]["refreshToken"], "w");
        // No lock left behind.
        assert!(!root.join("claude/work/.oauth_refresh.lock").exists());
    }

    /// A session's Claude Code refreshed an MCP login alone (the account's
    /// sign-in unchanged) and saved its file over the link: the pass takes
    /// that login into its account and on to the others, and links the
    /// session again.
    #[test]
    fn a_login_refreshed_in_a_session_is_not_lost() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let root = data.join("accounts");
        let perso_dir = root.join("claude/perso");
        let perso = perso_dir.join(".credentials.json");
        let work = root.join("claude/work/.credentials.json");
        let old = json!({"matrix|1": {"refreshToken": "spent", "expiresAt": 100}});
        put(
            &perso,
            json!({"claudeAiOauth": {"refreshToken": "p", "expiresAt": 50}, "mcpOAuth": old}),
        );
        put(
            &work,
            json!({"claudeAiOauth": {"refreshToken": "w", "expiresAt": 50}, "mcpOAuth": old}),
        );
        let session = root.join("claude-sessions/s1");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(
            session.join(".roamgate-account"),
            perso_dir.to_str().unwrap(),
        )
        .unwrap();
        put(
            &session.join(".credentials.json"),
            json!({"claudeAiOauth": {"refreshToken": "p", "expiresAt": 50},
                   "mcpOAuth": {"matrix|1": {"refreshToken": "new", "expiresAt": 200}}}),
        );
        let home = temp.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let user = UserDirs::of(&home, &|_| None);

        let said = share_mcp_logins(&user, &data, None, 0);

        assert!(said.is_empty(), "{said:?}");
        assert_eq!(mcp(&perso)["matrix|1"]["refreshToken"], "new");
        assert_eq!(mcp(&work)["matrix|1"]["refreshToken"], "new");
        assert!(
            std::fs::symlink_metadata(session.join(".credentials.json"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    /// An older login never goes over a newer one, whichever directory
    /// holds it.
    #[test]
    fn a_stale_login_is_never_written_over_a_newer_one() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let root = data.join("accounts");
        let perso = root.join("claude/perso/.credentials.json");
        let work = root.join("claude/work/.credentials.json");
        put(
            &perso,
            json!({"mcpOAuth": {"matrix|1": {"refreshToken": "newest", "expiresAt": 300}}}),
        );
        put(
            &work,
            json!({"mcpOAuth": {"matrix|1": {"refreshToken": "old", "expiresAt": 100}}}),
        );
        let home = temp.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        put(
            &home.join(".claude/.credentials.json"),
            json!({"mcpOAuth": {"matrix|1": {"refreshToken": "older", "expiresAt": 200}}}),
        );
        let user = UserDirs::of(&home, &|_| None);

        share_mcp_logins(&user, &data, None, 0);
        share_mcp_logins(&user, &data, None, 0);

        assert_eq!(mcp(&perso)["matrix|1"]["refreshToken"], "newest");
        assert_eq!(mcp(&work)["matrix|1"]["refreshToken"], "newest");
    }

    /// While Claude Code holds its locks on a directory (refreshing), the
    /// pass leaves that store alone; the next pass writes it.
    #[test]
    fn a_store_claude_code_is_refreshing_waits_for_the_next_pass() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let root = data.join("accounts");
        let perso = root.join("claude/perso/.credentials.json");
        let work_dir = root.join("claude/work");
        let work = work_dir.join(".credentials.json");
        put(
            &perso,
            json!({"mcpOAuth": {"matrix|1": {"refreshToken": "new", "expiresAt": 200}}}),
        );
        put(
            &work,
            json!({"mcpOAuth": {"matrix|1": {"refreshToken": "spent", "expiresAt": 100}}}),
        );
        let home = temp.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let user = UserDirs::of(&home, &|_| None);
        let locks = crate::session_dir::StoreLocks::acquire(&work_dir).unwrap();
        let busy = std::thread::spawn({
            let user = UserDirs::of(&home, &|_| None);
            let data = data.clone();
            move || share_mcp_logins(&user, &data, None, 0)
        });
        // The pass waits up to its lock wait; release before that.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(mcp(&work)["matrix|1"]["refreshToken"], "spent");
        drop(locks);
        busy.join().unwrap();
        share_mcp_logins(&user, &data, None, 0);
        assert_eq!(mcp(&work)["matrix|1"]["refreshToken"], "new");
    }

    /// On macOS the logins live in the accounts' Keychain items: a session
    /// item's refreshed login reaches its account's and the other
    /// account's, each keeping its own sign-in.
    #[test]
    fn on_the_keychain_a_session_s_refreshed_login_reaches_every_account() {
        use crate::keychain::{Item, namespaced_service};
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(
            crate::keychain::tests::fake_security(&temp.path().join("fake")),
            "me",
        );
        let data = temp.path().join("data");
        let root = std::fs::canonicalize({
            std::fs::create_dir_all(data.join("accounts")).unwrap();
            data.join("accounts")
        })
        .unwrap();
        let put_item = |dir: &Path, sign_in: &str, mcp: Value| {
            std::fs::create_dir_all(dir).unwrap();
            let item = json!({"claudeAiOauth": {"refreshToken": sign_in, "expiresAt": 50}, "mcpOAuth": mcp});
            keychain
                .put(
                    &namespaced_service(dir),
                    item.as_object().unwrap(),
                    &temp.path().join("kept"),
                    0,
                )
                .unwrap();
        };
        let old = json!({"matrix|1": {"refreshToken": "spent", "expiresAt": 100}});
        let perso = root.join("claude/perso");
        let work = root.join("claude/work");
        put_item(&perso, "p", old.clone());
        put_item(&work, "w", old);
        let session = root.join("claude-sessions/s1");
        put_item(
            &session,
            "p",
            json!({"matrix|1": {"refreshToken": "new", "expiresAt": 200}}),
        );
        std::fs::write(session.join(".roamgate-account"), perso.to_str().unwrap()).unwrap();
        let home = temp.path().join("home");
        let user = UserDirs::of(&home, &|_| None);

        let said = share_mcp_logins(&user, &data, Some(&keychain), 0);

        assert!(said.is_empty(), "{said:?}");
        let item = |dir: &Path| match keychain.read(&namespaced_service(dir)).unwrap() {
            Item::Object(object) => object,
            other => panic!("{other:?}"),
        };
        for dir in [&perso, &work] {
            assert_eq!(item(dir)["mcpOAuth"]["matrix|1"]["refreshToken"], "new");
        }
        assert_eq!(item(&work)["claudeAiOauth"]["refreshToken"], "w");
    }

    #[test]
    fn keychain_sign_out_is_not_restored_by_accounts_or_sessions() {
        use crate::keychain::{Item, namespaced_service};
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(
            crate::keychain::tests::fake_security(&temp.path().join("fake")),
            "me",
        );
        let data = temp.path().join("data");
        let root = data.join("accounts");
        let perso = root.join("claude/perso");
        let work = root.join("claude/work");
        let session = root.join("claude-sessions/s1");
        let put = |dir: &Path, sign_in: &str, logins: Value| {
            std::fs::create_dir_all(dir).unwrap();
            let item = json!({"claudeAiOauth": {"refreshToken": sign_in, "expiresAt": 50}, "mcpOAuth": logins});
            keychain
                .put(
                    &namespaced_service(dir),
                    item.as_object().unwrap(),
                    &temp.path().join("kept"),
                    0,
                )
                .unwrap();
        };
        let read = |dir: &Path| match keychain.read(&namespaced_service(dir)).unwrap() {
            Item::Object(object) => object,
            other => panic!("{other:?}"),
        };
        let both = json!({"matrix|1": {"refreshToken": "m1", "expiresAt": 100}, "other": {"refreshToken": "other", "expiresAt": 100}});
        put(&perso, "p", both.clone());
        put(&work, "w", both.clone());
        put(&session, "p", both.clone());
        std::fs::write(session.join(".roamgate-account"), perso.to_str().unwrap()).unwrap();
        let home = temp.path().join("home");
        let user = UserDirs::of(&home, &|_| None);
        assert!(share_mcp_logins(&user, &data, Some(&keychain), 0).is_empty());

        // Sign out in a session just as another account refreshes the same
        // MCP server. Reconciliation must not restore either stale copy.
        put(&session, "p", json!({"other": both["other"].clone()}));
        put(
            &work,
            "w",
            json!({"matrix|1": {"refreshToken": "m2", "expiresAt": 200}, "other": both["other"].clone()}),
        );
        for _ in 0..2 {
            assert!(share_mcp_logins(&user, &data, Some(&keychain), 0).is_empty());
            for dir in [&perso, &work, &session] {
                assert!(read(dir)["mcpOAuth"].get("matrix|1").is_none());
                assert_eq!(read(dir)["mcpOAuth"]["other"], both["other"]);
            }
        }
        // A genuine new login can propagate, but neither revoked copy can.
        put(
            &work,
            "w",
            json!({"matrix|1": {"refreshToken": "m3", "expiresAt": 300}, "other": both["other"].clone()}),
        );
        assert!(share_mcp_logins(&user, &data, Some(&keychain), 0).is_empty());
        for dir in [&perso, &work, &session] {
            assert_eq!(read(dir)["mcpOAuth"]["matrix|1"]["refreshToken"], "m3");
        }
        assert_eq!(read(&work)["claudeAiOauth"]["refreshToken"], "w");
    }

    #[test]
    fn keychain_pass_does_not_write_while_an_account_is_locked() {
        use crate::keychain::{Item, namespaced_service};
        let temp = tempfile::tempdir().unwrap();
        let keychain = Keychain::new(
            crate::keychain::tests::fake_security(&temp.path().join("fake")),
            "me",
        );
        let root = temp.path().join("accounts");
        let perso = root.join("claude/perso");
        let work = root.join("claude/work");
        let put = |dir: &Path, token: &str, expires: i64| {
            std::fs::create_dir_all(dir).unwrap();
            let item =
                json!({"mcpOAuth": {"matrix|1": {"refreshToken": token, "expiresAt": expires}}});
            keychain
                .put(
                    &namespaced_service(dir),
                    item.as_object().unwrap(),
                    &temp.path().join("kept"),
                    0,
                )
                .unwrap();
        };
        let read = |dir: &Path| match keychain.read(&namespaced_service(dir)).unwrap() {
            Item::Object(object) => object,
            other => panic!("{other:?}"),
        };
        put(&perso, "middle", 200);
        put(&work, "old", 100);
        let locks = crate::session_dir::StoreLocks::acquire(&work).unwrap();
        assert_eq!(share_keychain_logins(&root, &keychain, 0).unwrap(), 0);
        assert_eq!(
            read(&perso)["mcpOAuth"]["matrix|1"]["refreshToken"],
            "middle"
        );
        assert_eq!(read(&work)["mcpOAuth"]["matrix|1"]["refreshToken"], "old");
        // Simulate the concurrent refresh while the caller owns the lock.
        put(&work, "newest", 300);
        drop(locks);
        assert_eq!(share_keychain_logins(&root, &keychain, 0).unwrap(), 1);
        for dir in [&perso, &work] {
            assert_eq!(read(dir)["mcpOAuth"]["matrix|1"]["refreshToken"], "newest");
        }
    }
}
