use super::*;
use crate::keychain::tests::fake_security;
use crate::machines::{Account, apply, request};

/// A home and another machine, each with its own HOME.
struct World {
    temp: tempfile::TempDir,
    home_data: PathBuf,
    host_home: PathBuf,
    keychain: Option<Keychain>,
}

fn world(keychain: bool) -> World {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let host_home = temp.path().join("host");
    for dir in [&home, &host_home] {
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/settings.json"), "{}").unwrap();
        std::fs::write(dir.join(".claude.json"), r#"{"numStartups": 1}"#).unwrap();
    }
    let keychain = keychain.then(|| Keychain::new(fake_security(temp.path()), "me"));
    World {
        home_data: home.join(".config/roamgate"),
        host_home,
        keychain,
        temp,
    }
}

impl World {
    fn machine(&self, now_ms: i64) -> Machine {
        Machine {
            user: UserDirs::of(&self.host_home, &|_| None),
            data_root: self.host_home.join(".config/roamgate"),
            keychain: self.keychain.clone(),
            clauth_dir: self.host_home.join(".clauth"),
            now_ms,
        }
    }

    /// The home's account `id`, signed in with `refresh`.
    fn account(&self, id: &str, refresh: &str, expires: i64) -> Account {
        let dir = crate::account_dir(&self.home_data, AccountAgent::Claude, id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(".credentials.json"),
            json!({"claudeAiOauth": {"accessToken": format!("a-{refresh}"), "refreshToken": refresh, "expiresAt": expires}, "mcpOAuth": {"home": {}}}).to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join(".claude.json"),
            json!({"oauthAccount": {"accountUuid": format!("u-{id}")}}).to_string(),
        )
        .unwrap();
        Account {
            agent: AccountAgent::Claude,
            id: id.into(),
            dir,
        }
    }

    fn host_dir(&self, id: &str) -> PathBuf {
        std::fs::canonicalize(account_dir(
            &self.host_home.join(".config/roamgate"),
            AccountAgent::Claude,
            id,
        ))
        .unwrap()
    }

    /// One round: the home asks, the machine does, the home applies.
    fn sync(
        &self,
        accounts: &[Account],
        own: &[(AccountAgent, Option<String>)],
        force: bool,
        now_ms: i64,
    ) -> (Reply, crate::machines::Applied) {
        let asked = request(&self.home_data, "mac", accounts, own, force);
        // What travels is JSON.
        let asked: Request = serde_json::from_str(&serde_json::to_string(&asked).unwrap()).unwrap();
        let reply = self.machine(now_ms).handle(&asked);
        let reply: Reply = serde_json::from_str(&serde_json::to_string(&reply).unwrap()).unwrap();
        let applied = apply(&self.home_data, "mac", accounts, &reply, now_ms);
        (reply, applied)
    }
}

fn refresh_of(object: &Map<String, Value>) -> Option<String> {
    refresh_token(AccountAgent::Claude, object)
}

#[test]
fn a_linux_host_gets_the_login_and_sends_a_newer_one_back() {
    let world = world(false);
    let work = world.account("work", "r1", 5_000_000);
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &[], false, 1_000);
    assert_eq!(reply.accounts[0].state, "written", "{reply:?}");
    let dir = world.host_dir("work");
    assert_eq!(applied.dirs["claude/work"], dir.to_string_lossy());
    let file = dir.join(".credentials.json");
    let held = read_object(&file).unwrap();
    assert_eq!(refresh_of(&held).as_deref(), Some("r1"));
    // The sign-in only: the home's MCP logins stay the home's.
    assert!(held.get("mcpOAuth").is_none());
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // Prepared as the home's: the user's settings there linked, the
    // identity given.
    assert!(
        std::fs::symlink_metadata(dir.join("settings.json"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let config = read_object(&dir.join(".claude.json")).unwrap();
    assert_eq!(config["oauthAccount"]["accountUuid"], "u-work");

    // Nothing to send again.
    let asked = request(
        &world.home_data,
        "mac",
        std::slice::from_ref(&work),
        &[],
        false,
    );
    assert!(asked.accounts[0].login.is_none());
    let (reply, _) = world.sync(std::slice::from_ref(&work), &[], false, 2_000);
    assert_eq!(reply.accounts[0].state, "same");

    // The home refreshed: the new one goes there.
    world.account("work", "r2", 6_000_000);
    let (reply, _) = world.sync(std::slice::from_ref(&work), &[], false, 3_000);
    assert_eq!(reply.accounts[0].state, "written");
    assert_eq!(
        refresh_of(&read_object(&file).unwrap()).as_deref(),
        Some("r2")
    );

    // Claude Code refreshed it there by itself: the home takes it.
    std::fs::write(
        &file,
        json!({"claudeAiOauth": {"accessToken": "a3", "refreshToken": "r3", "expiresAt": 7_000_000}})
            .to_string(),
    )
    .unwrap();
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &[], false, 4_000);
    assert_eq!(reply.accounts[0].state, "newer");
    assert_eq!(applied.adopted, vec!["claude/work".to_owned()]);
    let home_file = read_object(&work.dir.join(".credentials.json")).unwrap();
    assert_eq!(refresh_of(&home_file).as_deref(), Some("r3"));
    assert!(home_file.get("mcpOAuth").is_some());
    let (reply, _) = world.sync(std::slice::from_ref(&work), &[], false, 5_000);
    assert_eq!(reply.accounts[0].state, "same");
}

#[test]
fn a_copy_roamgate_never_wrote_is_kept_and_replaced() {
    let world = world(false);
    let dir = account_dir(
        &world.host_home.join(".config/roamgate"),
        AccountAgent::Claude,
        "work",
    );
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(".credentials.json"),
        json!({"claudeAiOauth": {"refreshToken": "theirs", "expiresAt": 9_000_000}}).to_string(),
    )
    .unwrap();
    let work = world.account("work", "r1", 5_000_000);
    // Never written by Roamgate: not taken as newer, but kept.
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &[], false, 1_000);
    assert_eq!(reply.accounts[0].state, "written");
    assert!(!applied.stale);
    let kept = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".credentials.json.before-roamgate-")
        })
        .count();
    assert_eq!(kept, 1);
    let file = read_object(&dir.join(".credentials.json")).unwrap();
    assert_eq!(refresh_of(&file).as_deref(), Some("r1"));
}

#[test]
fn a_machine_asks_again_for_a_login_it_lost() {
    let world = world(false);
    let work = world.account("work", "r1", 5_000_000);
    world.sync(std::slice::from_ref(&work), &[], false, 1_000);
    std::fs::remove_file(world.host_dir("work").join(".credentials.json")).unwrap();
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &[], false, 2_000);
    assert_eq!(reply.accounts[0].state, "stale");
    assert!(applied.stale);
    let (reply, _) = world.sync(std::slice::from_ref(&work), &[], false, 3_000);
    assert_eq!(reply.accounts[0].state, "written");
}

#[cfg(target_os = "linux")]
#[test]
fn the_user_s_own_sign_in_follows_the_account_on_a_linux_host() {
    let world = world(false);
    let work = world.account("work", "r1", 5_000_000);
    std::fs::write(
        world.host_home.join(".claude/.credentials.json"),
        json!({"claudeAiOauth": {"refreshToken": "before"}}).to_string(),
    )
    .unwrap();
    let own = [(AccountAgent::Claude, Some("work".to_owned()))];
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &own, false, 1_000);
    assert_eq!(reply.own[0].state, "linked", "{reply:?}");
    let link = world.host_home.join(".claude/.credentials.json");
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        world.host_dir("work").join(".credentials.json")
    );
    assert!(
        applied
            .said
            .iter()
            .any(|line| line.contains("now follows work"))
    );
    // Said once.
    let (_, applied) = world.sync(std::slice::from_ref(&work), &own, false, 2_000);
    assert!(
        !applied.said.iter().any(|line| line.contains("own")),
        "{applied:?}"
    );
}

#[test]
fn clauth_running_keeps_the_own_sign_in_its_own() {
    let world = world(false);
    let work = world.account("work", "r1", 5_000_000);
    std::fs::create_dir_all(world.host_home.join(".clauth")).unwrap();
    std::fs::write(
        world.host_home.join(".clauth/clauthd.pid"),
        std::process::id().to_string(),
    )
    .unwrap();
    let own = [(AccountAgent::Claude, Some("work".to_owned()))];
    let (reply, _) = world.sync(std::slice::from_ref(&work), &own, false, 1_000);
    assert_eq!(reply.own[0].state, "skipped");
    assert!(std::fs::symlink_metadata(world.host_home.join(".claude/.credentials.json")).is_err());
    // The account itself is still given.
    assert_eq!(reply.accounts[0].state, "written");
}

#[test]
fn on_macos_the_login_goes_to_the_keychain_items() {
    let world = world(true);
    let keychain = world.keychain.clone().unwrap();
    let quarantine = world.temp.path().join("q");
    // The user's own item, with an MCP login, before Roamgate.
    let mut first = Map::new();
    first.insert(
        "claudeAiOauth".into(),
        json!({"refreshToken": "mine", "expiresAt": 1}),
    );
    first.insert("mcpOAuth".into(), json!({"gh": {"accessToken": "m"}}));
    keychain.put(SERVICE, &first, &quarantine, 0).unwrap();
    let work = world.account("work", "r1", 5_000_000);
    let own = [(AccountAgent::Claude, Some("work".to_owned()))];
    let (reply, _) = world.sync(std::slice::from_ref(&work), &own, false, 1_000);
    assert_eq!(reply.accounts[0].state, "written", "{reply:?}");
    assert!(reply.keychain);
    let dir = world.host_dir("work");
    // The item Claude Code reads for the account's directory.
    let Item::Object(item) = keychain.read(&namespaced_service(&dir)).unwrap() else {
        panic!("the account's item");
    };
    assert_eq!(refresh_of(&item).as_deref(), Some("r1"));
    assert!(!dir.join(".credentials.json").exists());
    // The user's own: the account's sign-in, its MCP logins kept, what it
    // held before kept in a file.
    assert_eq!(reply.own[0].state, "linked");
    let Item::Object(bare) = keychain.read(SERVICE).unwrap() else {
        panic!("the own item");
    };
    assert_eq!(refresh_of(&bare).as_deref(), Some("r1"));
    assert_eq!(bare["mcpOAuth"]["gh"]["accessToken"], "m");
    let kept = world
        .host_home
        .join(".config/roamgate/accounts/keychain-kept");
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 1);

    // Claude Code refreshed the user's own item by itself: once settled,
    // it is the account's, and the home takes it.
    let mut refreshed = Map::new();
    refreshed.insert(
        "claudeAiOauth".into(),
        json!({"refreshToken": "r9", "expiresAt": 9_000_000}),
    );
    keychain.put(SERVICE, &refreshed, &quarantine, 0).unwrap();
    let (reply, _) = world.sync(std::slice::from_ref(&work), &own, false, 1_000 + 30_000);
    assert_eq!(reply.accounts[0].state, "same", "not settled yet");
    let later = 1_000 + crate::own::ADOPT_AFTER_MS;
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &own, false, later);
    assert_eq!(reply.accounts[0].state, "newer", "{reply:?}");
    assert_eq!(applied.adopted, vec!["claude/work".to_owned()]);
    let home = read_object(&work.dir.join(".credentials.json")).unwrap();
    assert_eq!(refresh_of(&home).as_deref(), Some("r9"));
    let (reply, _) = world.sync(std::slice::from_ref(&work), &own, false, later + 1);
    assert_eq!(reply.accounts[0].state, "same");
    assert_eq!(reply.own[0].state, "linked");
}

#[test]
fn a_garbled_item_is_kept_before_it_is_replaced() {
    let world = world(true);
    let keychain = world.keychain.clone().unwrap();
    let work = world.account("work", "r1", 5_000_000);
    world.sync(std::slice::from_ref(&work), &[], false, 1_000);
    let service = namespaced_service(&world.host_dir("work"));
    // Cut short, as clauth saw items cut by `security -i`.
    std::fs::write(
        world
            .temp
            .path()
            .join("keychain")
            .join(format!("{service}@me")),
        "{\"claudeAiOauth\": {\"refr",
    )
    .unwrap();
    let (reply, applied) = world.sync(std::slice::from_ref(&work), &[], false, 2_000);
    assert_eq!(reply.accounts[0].state, "stale");
    assert!(applied.stale);
    let (reply, _) = world.sync(std::slice::from_ref(&work), &[], true, 3_000);
    assert_eq!(reply.accounts[0].state, "written");
    let Item::Object(item) = keychain.read(&service).unwrap() else {
        panic!("written again");
    };
    assert_eq!(refresh_of(&item).as_deref(), Some("r1"));
    let kept = world
        .host_home
        .join(".config/roamgate/accounts/keychain-kept");
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 1);
}

#[test]
fn a_codex_account_goes_there_too() {
    let world = world(false);
    let dir = account_dir(&world.home_data, AccountAgent::Codex, "codex");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("auth.json"),
        json!({"tokens": {"refresh_token": "c1"}, "last_refresh": "2026-01-01T00:00:00.000Z"})
            .to_string(),
    )
    .unwrap();
    let codex = Account {
        agent: AccountAgent::Codex,
        id: "codex".into(),
        dir,
    };
    let (reply, applied) = world.sync(std::slice::from_ref(&codex), &[], false, 1_000);
    assert_eq!(reply.accounts[0].state, "written");
    let there = PathBuf::from(&applied.dirs["codex/codex"]).join("auth.json");
    assert_eq!(
        read_object(&there).unwrap()["tokens"]["refresh_token"],
        "c1"
    );
    assert!(!crate::machines::in_use_elsewhere(
        &world.home_data,
        AccountAgent::Codex,
        "codex",
        2_000
    ));
}

#[test]
fn a_running_session_moves_to_another_account_in_its_own_item_and_its_refresh_goes_home() {
    let world = world(true);
    let keychain = world.keychain.clone().unwrap();
    let perso = world.account("perso", "p1", 5_000_000);
    let work = world.account("work", "w1", 5_000_000);
    let both = [perso.clone(), work.clone()];
    world.sync(&both, &[], false, 1_000);
    // The holder started the session on perso, on its own directory.
    let (perso_dir, work_dir) = (world.host_dir("perso"), world.host_dir("work"));
    let session = crate::session_dir::session_dir_of(&perso_dir, "s1").unwrap();
    crate::session_dir::prepare(&session, &perso_dir, Some(&keychain)).unwrap();
    crate::session_dir::mark_holder(&session, std::process::id()).unwrap();
    crate::session_dir::mark_claude_code(&session, crate::session_dir::MIN_CLAUDE_CODE).unwrap();
    let mut running = std::process::Command::new("sleep")
        .arg("30")
        .env("CLAUDE_CONFIG_DIR", &session)
        .spawn()
        .unwrap();
    // Claude Code refreshed perso's sign-in in the session's item.
    let service = namespaced_service(&session);
    let Item::Object(mut item) = keychain.read(&service).unwrap() else {
        panic!("no item");
    };
    item["claudeAiOauth"] =
        json!({"accessToken": "a-p2", "refreshToken": "p2", "expiresAt": 9_000_000});
    keychain
        .put(&service, &item, &world.temp.path().join("kept"), 0)
        .unwrap();

    let mut asked = request(&world.home_data, "mac", &both, &[], false);
    asked.swaps.push(SwapPush {
        session: "s1".into(),
        from: "perso".into(),
        to: "work".into(),
    });
    let asked: Request = serde_json::from_str(&serde_json::to_string(&asked).unwrap()).unwrap();
    let reply = world.machine(2_000).handle(&asked);
    running.kill().unwrap();
    running.wait().unwrap();
    assert_eq!(reply.swaps[0].state, "swapped", "{:?}", reply.swaps);
    let held = |dir: &Path| match keychain.read(&namespaced_service(dir)).unwrap() {
        Item::Object(object) => refresh_of(&object),
        _ => None,
    };
    assert_eq!(held(&session).as_deref(), Some("w1"));
    assert_eq!(held(&perso_dir).as_deref(), Some("p2"));
    assert_eq!(crate::session_dir::account_of(&session).unwrap(), work_dir);
    // The refresh is perso's newer sign-in, sent home.
    let perso_reply = reply
        .accounts
        .iter()
        .find(|account| account.id == "perso")
        .unwrap();
    assert_eq!(perso_reply.state, "newer", "{perso_reply:?}");

    // Not on its own directory on the account named: refused.
    let mut asked = request(&world.home_data, "mac", &both, &[], false);
    asked.swaps.push(SwapPush {
        session: "s1".into(),
        from: "perso".into(),
        to: "work".into(),
    });
    let reply = world.machine(3_000).handle(&asked);
    assert_eq!(reply.swaps[0].state, "refused");
    assert!(reply.swaps[0].error.is_some());
}
