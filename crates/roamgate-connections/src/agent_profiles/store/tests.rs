//! server/src/profiles/profiles.test.ts: resolving a profile, the session
//! choices and the launches typed into panes.

use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use super::*;
use crate::agent_profiles::shared::normalize_profiles_settings;
use roamgate_base::log::parse_iso_millis;

fn secret(dir: &Path, value: &str, mode: u32) -> PathBuf {
    let path = dir.join("token");
    std::fs::write(&path, value).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    path
}

pub(crate) fn settings_with(dir: &Path, default: &str) -> Value {
    let token = secret(dir, "s3cret\n", 0o600);
    json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [{
                "name": "GLM",
                "agent": "claude",
                "env": {
                    "ANTHROPIC_BASE_URL": "https://gw.example",
                    "ANTHROPIC_AUTH_TOKEN": {"file": token.to_str().unwrap()},
                    "ANTHROPIC_MODEL": "glm-5p3",
                },
            }],
            "default": default,
        }))),
    })
}

fn clock(start: i64) -> (Arc<AtomicI64>, NowMs) {
    let now = Arc::new(AtomicI64::new(start));
    let read = now.clone();
    (now, Arc::new(move || read.load(Ordering::SeqCst)))
}

fn store_at(file: Option<PathBuf>, now: Option<NowMs>) -> SessionProfiles {
    SessionProfiles::new(SessionProfilesOptions {
        file,
        data: DataContext::from_env(&roamgate_base::env::ProcessEnv),
        now,
        observer: None,
        can_write: None,
    })
}

fn home() -> PathBuf {
    PathBuf::from("/nonexistent-home")
}

#[test]
fn no_profiles_plain_claude_exactly_as_before() {
    assert_eq!(
        command_for_session(Some("s-1"), None, None, &home()).unwrap(),
        AgentCommand::plain_claude()
    );
    let warned = AtomicBool::new(false);
    assert_eq!(
        helper_command(None, None, &home(), &warned, |_| {}),
        CommandOrProgram::Program("claude".into())
    );
    assert!(as_command(Some(&CommandOrProgram::Program("claude".into()))).plain);
}

#[test]
fn a_secret_file_is_read_at_start_its_newline_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings_with(dir.path(), "GLM");
    let command = command_for_session(None, Some(&settings), None, &home()).unwrap();
    assert_eq!(command.profile, "GLM");
    assert_eq!(command.program, "claude");
    assert!(!command.plain);
    assert_eq!(
        command.env.iter().collect::<Vec<_>>(),
        vec![
            (
                &"ANTHROPIC_BASE_URL".to_owned(),
                &"https://gw.example".to_owned()
            ),
            (&"ANTHROPIC_AUTH_TOKEN".to_owned(), &"s3cret".to_owned()),
            (&"ANTHROPIC_MODEL".to_owned(), &"glm-5p3".to_owned()),
        ]
    );
    assert!(command.unset.contains(&"ANTHROPIC_API_KEY".to_owned()));
    let base: IndexMap<String, String> = [("ANTHROPIC_API_KEY", "pane"), ("PATH", "/bin")]
        .into_iter()
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect();
    let mut expected = IndexMap::new();
    expected.insert("PATH".to_owned(), "/bin".to_owned());
    expected.extend(command.env.clone());
    let env = command_env(&command, &base);
    let mut got: Vec<_> = env.into_iter().collect();
    let mut want: Vec<_> = expected.into_iter().collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

#[test]
fn a_secret_others_can_read_is_refused_naming_the_file_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = secret(dir.path(), "s3cret", 0o644);
    let error = read_secret_file(path.to_str().unwrap(), &home()).unwrap_err();
    assert!(error.contains("chmod 600"), "{error}");
    assert!(!error.contains("s3cret"));
    let missing = dir.path().join("missing");
    assert!(
        read_secret_file(missing.to_str().unwrap(), &home())
            .unwrap_err()
            .contains("cannot be read")
    );
    assert!(
        read_secret_file("relative/path", &home())
            .unwrap_err()
            .contains("absolute")
    );
}

#[test]
fn a_sessions_choice_wins_over_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("s.json");
    let store = store_at(Some(file.clone()), None);
    let settings = settings_with(dir.path(), "Claude");
    let name = |store: &SessionProfiles, id: &str| {
        profile_name(&profile_for_session(Some(&settings), Some(id), Some(store))).to_owned()
    };
    assert_eq!(name(&store, "s-1"), "Claude");
    store.set("s-1", Some("GLM"), None, None);
    assert_eq!(name(&store, "s-1"), "GLM");
    // Kept on disk.
    let again = store_at(Some(file), None);
    assert_eq!(again.get(Some("s-1")).unwrap()["profile"], json!("GLM"));
    // A profile since removed: the default.
    store.set("s-2", Some("Removed"), None, None);
    assert_eq!(name(&store, "s-2"), "Claude");
}

#[test]
fn sessions_sent_away_by_a_limit_are_due_back_after_its_reset() {
    let (now, read) = clock(1000);
    let store = store_at(None, Some(read));
    store.set("s-1", Some("GLM"), Some((5000, "Claude")), None);
    store.set("s-2", Some("GLM"), None, None);
    assert_eq!(store.due(), vec![]);
    now.store(5000, Ordering::SeqCst);
    assert_eq!(
        store.due(),
        vec![DueReturn {
            session_id: "s-1".into(),
            to: "Claude".into()
        }]
    );
}

#[test]
fn a_token_is_good_once_for_its_pane_for_a_while() {
    let (now, read) = clock(0);
    let launches = LaunchRegistry::new(Some(read), Some(1000));
    let spec = LaunchSpec {
        argv: vec!["claude".into()],
        env: [("A".to_owned(), "1".to_owned())].into_iter().collect(),
        unset: vec![],
        agent: "claude".into(),
        terminal: false,
    };
    let token = launches.register("c1", "p1", spec.clone());
    assert_eq!(token.len(), 32);
    assert!(
        token
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    );
    assert_eq!(launches.take("c1", "p2", &token), None);
    assert_eq!(launches.take("c2", "p1", &token), None);
    assert_eq!(launches.take("c1", "p1", &token), Some(spec.clone()));
    assert_eq!(launches.take("c1", "p1", &token), None);
    let late = launches.register("c1", "p1", spec);
    now.store(1000, Ordering::SeqCst);
    assert_eq!(launches.take("c1", "p1", &late), None);
}

#[test]
fn a_profile_command_resolves_once_its_secret_reads() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings_with(dir.path(), "Claude");
    let profile = &settings["profiles"]["list"][0];
    assert_eq!(
        profile_command(profile, &home()).unwrap().env["ANTHROPIC_AUTH_TOKEN"],
        "s3cret"
    );
}

#[test]
fn every_start_has_it_until_the_session_answered_on_its_profile() {
    let store = store_at(None, None);
    store.set("s-1", None, None, Some("claude-opus-5-5"));
    assert_eq!(
        profile_name(&profile_for_session(None, Some("s-1"), Some(&store))),
        "Claude"
    );
    let command = command_for_session(Some("s-1"), None, Some(&store), &home()).unwrap();
    assert!(command.plain);
    assert_eq!(command.model.as_deref(), Some("claude-opus-5-5"));
    store.settle_model("s-1");
    assert_eq!(store.get(Some("s-1")), None);
    assert_eq!(
        command_for_session(Some("s-1"), None, Some(&store), &home())
            .unwrap()
            .model,
        None
    );
    // A chosen profile stays once its model settled.
    store.set("s-2", Some("GLM"), None, Some("glm-5p3"));
    store.settle_model("s-2");
    let choice = store.get(Some("s-2")).unwrap();
    assert_eq!(choice["profile"], json!("GLM"));
    assert!(choice.get("model").is_none());
}

#[test]
fn model_is_replaced_never_doubled() {
    let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        with_model(
            &args(&["--model", "opus", "--verbose"]),
            Some("claude-opus-5-5")
        ),
        args(&["--verbose", "--model", "claude-opus-5-5"])
    );
    assert_eq!(
        with_model(&args(&["--model=opus"]), Some("x")),
        args(&["--model", "x"])
    );
    assert_eq!(
        with_model(&args(&["--verbose"]), None),
        args(&["--verbose"])
    );
    assert_eq!(
        without_model(&args(&["--model", "opus", "--model=x", "--verbose"])),
        args(&["--verbose"])
    );
}

#[test]
fn model_kept_with_the_sessions_profile_until_it_answered_with_it() {
    let (now, read) = clock(parse_iso_millis("2026-11-06T10:00:00.000Z").unwrap());
    let store = store_at(None, Some(read));
    store.set("s-1", Some("GLM"), Some((9, "Claude")), Some("glm-5p3"));
    now.fetch_add(1000, Ordering::SeqCst);
    store.choose_model("s-1", Some("glm-5p3-flash"), Some("glm-5p3-flash"));
    assert_eq!(
        Value::Object(store.get(Some("s-1")).unwrap()).to_string(),
        json!({
            "profile": "GLM",
            "at": "2026-11-06T10:00:00.000Z",
            "return_at": 9,
            "return_to": "Claude",
            "model": "glm-5p3-flash",
            "model_at": "2026-11-06T10:00:01.000Z",
            "model_resolved": "glm-5p3-flash",
        })
        .to_string()
    );
    assert_eq!(
        command_for_session(Some("s-1"), None, Some(&store), &home())
            .unwrap()
            .model
            .as_deref(),
        Some("glm-5p3-flash")
    );
    store.settle_model("s-1");
    assert_eq!(
        Value::Object(store.get(Some("s-1")).unwrap()).to_string(),
        json!({
            "profile": "GLM",
            "at": "2026-11-06T10:00:00.000Z",
            "return_at": 9,
            "return_to": "Claude",
        })
        .to_string()
    );
    // On the default profile, the choice alone is kept, and dropped whole.
    store.choose_model("s-2", Some("sonnet"), None);
    let choice = store.get(Some("s-2")).unwrap();
    assert_eq!(choice["profile"], Value::Null);
    assert_eq!(choice["model"], json!("sonnet"));
    store.choose_model("s-2", None, None);
    assert_eq!(store.get(Some("s-2")), None);
}

#[test]
fn the_file_is_bun_s_text_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session-profiles.json");
    let (_, read) = clock(parse_iso_millis("2026-11-06T10:00:00.000Z").unwrap());
    let store = store_at(Some(file.clone()), Some(read));
    store.set("s-1", Some("GLM"), Some((5, "Claude")), None);
    store.set("s-2", None, None, Some("opus"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        text,
        "{\n  \"version\": 1,\n  \"sessions\": {\n    \"s-1\": {\n      \"profile\": \"GLM\",\n      \"at\": \"2026-11-06T10:00:00.000Z\",\n      \"return_at\": 5,\n      \"return_to\": \"Claude\"\n    },\n    \"s-2\": {\n      \"profile\": null,\n      \"at\": \"2026-11-06T10:00:00.000Z\",\n      \"model\": \"opus\"\n    }\n  }\n}\n"
    );
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // Entries Bun drops on reading are dropped here too.
    std::fs::write(
        &file,
        r#"{"version":1,"sessions":{"a":{"profile":"X","at":"t"},"b":{"profile":null,"at":"t"},"c":{"at":"t"},"d":{"profile":null,"model":"m","at":"t"}}}"#,
    )
    .unwrap();
    let again = store_at(Some(file), None);
    assert_eq!(
        again.snapshot().keys().cloned().collect::<Vec<_>>(),
        vec!["a", "d"]
    );
}

#[test]
fn an_account_profile_starts_on_its_own_directory() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude").join("settings.json"), "{}").unwrap();
    let profile = json!({
        "name": "Work",
        "agent": "claude",
        "env": {"CLAUDE_CONFIG_DIR": "/elsewhere", "ANTHROPIC_API_KEY": "k", "FOO": "1"},
        "account": {"id": "work"},
    });
    let dir = data_root_for(home).join("accounts/claude/work");
    // An absent credentials file prevents launch on hosts that use it.
    if !cfg!(target_os = "macos") {
        let refused = profile_command(&profile, home).unwrap_err();
        assert!(
            refused.starts_with("account work is not ready: "),
            "{refused}"
        );
    }
    ready_claude(&dir);
    let command = profile_command(&profile, home).unwrap();
    assert!(!command.plain);
    assert_eq!(command.program, "claude");
    assert_eq!(command.env["CLAUDE_CONFIG_DIR"], dir.to_str().unwrap());
    assert_eq!(command.env["FOO"], "1");
    // The profile's own key stays; the other sign-ins are removed.
    assert_eq!(command.env["ANTHROPIC_API_KEY"], "k");
    assert_eq!(
        command.unset,
        [
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
        ]
    );
    // Its directory is ready, the user's settings linked in.
    assert_eq!(
        std::fs::read_link(dir.join("settings.json")).unwrap(),
        home.join(".claude").join("settings.json")
    );
    assert_eq!(
        account_dir_of(&profile, home),
        Some((AccountAgent::Claude, dir))
    );

    let codex = json!({"name": "Codex", "agent": "codex", "account": {"id": "perso"}});
    std::fs::create_dir_all(data_root_for(home).join("accounts/codex/perso")).unwrap();
    std::fs::write(
        data_root_for(home).join("accounts/codex/perso/auth.json"),
        "{}",
    )
    .unwrap();
    let command = profile_command(&codex, home).unwrap();
    assert_eq!(command.program, "codex");
    assert_eq!(command.agent, "codex");
    assert!(command.env["CODEX_HOME"].ends_with("accounts/codex/perso"));

    // Another agent's profile without an account is started as it says.
    let agy = json!({"name": "Agy", "agent": "agy"});
    let command = profile_command(&agy, home).unwrap();
    assert!(!command.plain);
    assert_eq!(command.program, "agy");
    assert!(command.env.is_empty());
}

/// An account directory a Claude account can start in: signed in, and its
/// `.claude.json` naming the account.
pub(crate) fn ready_claude(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join(".credentials.json"),
        r#"{"claudeAiOauth":{"accessToken":"a","refreshToken":"r","expiresAt":4102444800000}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join(".claude.json"),
        r#"{"oauthAccount":{"accountUuid":"u-work","emailAddress":"work@example.com"}}"#,
    )
    .unwrap();
}

fn account_settings(default: &str) -> Value {
    json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Work", "agent": "claude", "account": {"id": "work"}},
                {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
            ],
            "default": default,
        }))),
    })
}

#[test]
fn a_session_without_a_choice_keeps_the_normal_config_when_the_default_is_an_account() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let data = data_root_for(home);
    ready_claude(&data.join("accounts/claude/work"));
    let settings = account_settings("Work");
    let store = store_at(Some(temp.path().join("s.json")), None);
    // The deploy that ran it on Work left its run on record: a restart
    // does not follow it.
    let runs = roamgate_accounts::sessions::SessionRuns::new(&data);
    runs.record("s-1", Some(("claude", "work", "Work")), 1_000)
        .unwrap();
    let (command, warning) =
        command_for_session_on(Some("s-1"), Some(&settings), Some(&store), home, None).unwrap();
    assert!(command.plain, "{command:?}");
    assert!(!command.env.contains_key("CLAUDE_CONFIG_DIR"));
    assert_eq!(warning, None);
    assert_eq!(
        profile_name(&profile_for_session(
            Some(&settings),
            Some("s-1"),
            Some(&store)
        )),
        "Claude"
    );
    // Roamgate's helpers too.
    assert!(default_command(Some(&settings), home).unwrap().plain);
    // Chosen for the session, the account is used.
    store.set("s-1", Some("Work"), None, None);
    let (command, warning) =
        command_for_session_on(Some("s-1"), Some(&settings), Some(&store), home, None).unwrap();
    assert_eq!(
        command.env["CLAUDE_CONFIG_DIR"],
        data.join("accounts/claude/work").to_str().unwrap()
    );
    assert_eq!(warning, None);
}

#[test]
fn a_session_on_another_connection_runs_where_the_home_gave_the_account() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let settings = account_settings("Claude");
    let store = store_at(Some(temp.path().join("s.json")), None);
    store.set("s-1", Some("Work"), None, None);
    // Not given to that machine yet: its own configuration, said.
    let (command, warning) = command_for_session_on(
        Some("s-1"),
        Some(&settings),
        Some(&store),
        home,
        Some("mac"),
    )
    .unwrap();
    assert!(command.plain);
    assert!(!command.env.contains_key("CLAUDE_CONFIG_DIR"));
    assert!(warning.unwrap().contains("not been given"));
    // Nothing is made for it here.
    assert!(!data_root_for(home).join("accounts").exists());
    // Given there: its directory there.
    let data = data_root_for(home);
    std::fs::create_dir_all(data.join("accounts")).unwrap();
    std::fs::write(
        roamgate_accounts::machines::record_path(&data),
        json!({"mac": {"accounts": {"claude/work": {"dir": "/Users/me/.config/roamgate/accounts/claude/work"}}}}).to_string(),
    )
    .unwrap();
    let (command, warning) = command_for_session_on(
        Some("s-1"),
        Some(&settings),
        Some(&store),
        home,
        Some("mac"),
    )
    .unwrap();
    assert_eq!(warning, None);
    assert_eq!(
        command.env["CLAUDE_CONFIG_DIR"],
        "/Users/me/.config/roamgate/accounts/claude/work"
    );
    // Not on another connection.
    let (command, _) = command_for_session_on(
        Some("s-1"),
        Some(&settings),
        Some(&store),
        home,
        Some("box"),
    )
    .unwrap();
    assert!(command.plain);
}

#[test]
fn an_account_not_ready_starts_its_session_on_the_normal_config_with_a_warning() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let settings = account_settings("Claude");
    let store = store_at(Some(temp.path().join("s.json")), None);
    store.set("s-1", Some("Perso"), None, None);
    // The account cannot be prepared if its directory is blocked by a file.
    let perso = data_root_for(home).join("accounts/claude/perso");
    std::fs::create_dir_all(perso.parent().unwrap()).unwrap();
    std::fs::write(&perso, "").unwrap();
    let (command, warning) =
        command_for_session_on(Some("s-1"), Some(&settings), Some(&store), home, None).unwrap();
    assert!(command.plain);
    assert!(!command.env.contains_key("CLAUDE_CONFIG_DIR"));
    let warning = warning.unwrap();
    assert!(
        warning.starts_with("account perso is not ready: "),
        "{warning}"
    );
    assert!(warning.ends_with("the session starts with the normal configuration"));
}

#[test]
fn an_account_with_only_its_sign_in_is_ready_once_its_claude_json_is_seeded() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let perso = data_root_for(home).join("accounts/claude/perso");
    std::fs::create_dir_all(&perso).unwrap();
    // An import's: clauth's sign-in, no .claude.json, none of the user's.
    std::fs::write(
        perso.join(".credentials.json"),
        r#"{"claudeAiOauth":{"accessToken":"a","refreshToken":"r"},"mcpOAuth":{}}"#,
    )
    .unwrap();
    let profile = json!({"name": "Perso", "agent": "claude", "account": {"id": "perso"}});
    prepare_account(&profile, home).unwrap();
    assert_eq!(
        std::fs::read_to_string(perso.join(".claude.json")).unwrap(),
        "{}"
    );
}

fn split_settings(raw_default: &str, launch: Option<&str>) -> Value {
    let mut profiles = json!({
        "list": [
            {"name": "Proxy", "agent": "claude", "command": "claude",
             "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:18765"}},
            {"name": "work", "agent": "claude", "account": {"id": "work"}},
            {"name": "codex", "agent": "codex", "account": {"id": "codex"}},
        ],
        "default": raw_default,
    });
    if let Some(launch) = launch {
        profiles["launch"] = json!(launch);
    }
    json!({"version": 1, "profiles": profiles})
}

#[test]
fn a_session_runs_its_account_through_its_launch_profile() {
    // Older settings, as written before launch profiles: "Proxy" the
    // default. Read as they are, or normalised: the same.
    for settings in [
        split_settings("Proxy", None),
        json!({"profiles": normalize_profiles_settings(split_settings("Proxy", None).get("profiles"))}),
    ] {
        let store = store_at(None, None);
        // No choice: the default launch profile, on the user's own sign-in.
        let none = profile_for_session(Some(&settings), Some("s-1"), Some(&store));
        assert_eq!(profile_name(&none), "Proxy");
        assert!(none.get("account").is_none());
        // An account: its sign-in, through the default launch profile.
        store.set("s-1", Some("work"), None, None);
        let work = profile_for_session(Some(&settings), Some("s-1"), Some(&store));
        assert_eq!(
            work,
            json!({"name": "work", "agent": "claude", "account": {"id": "work"},
                   "command": "claude",
                   "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:18765"},
                   "launch": "Proxy"})
        );
        // Its own launch profile: as installed, the account alone.
        store.set_launch("s-1", Some("Claude"));
        let plain = profile_for_session(Some(&settings), Some("s-1"), Some(&store));
        assert_eq!(
            plain,
            json!({"name": "work", "agent": "claude", "account": {"id": "work"}})
        );
        // A move to another account keeps the session's launch profile.
        store.set("s-1", Some("work"), Some((5, "Proxy")), None);
        assert_eq!(store.get(Some("s-1")).unwrap()["launch"], json!("Claude"));
        // Another agent's account: no Claude launch profile applies.
        store.set("s-2", Some("codex"), None, None);
        let codex = profile_for_session(Some(&settings), Some("s-2"), Some(&store));
        assert_eq!(profile_name(&codex), "codex");
        assert!(codex.get("env").is_none());
        // An older choice of a launch profile alone: that launch profile,
        // on no account.
        store.set("s-3", Some("Proxy"), None, None);
        assert_eq!(
            session_choices(Some(&settings), Some("s-3"), Some(&store))
                .1
                .map(|launch| profile_name(&launch).to_owned()),
            Some("Proxy".into())
        );
        // Back to the default launch profile and no account: no choice.
        store.set("s-1", None, None, None);
        store.set_launch("s-1", None);
        assert_eq!(store.get(Some("s-1")), None);
    }
}

#[test]
fn the_default_launch_profile_is_the_settings_launch_else_an_older_default() {
    let name = |settings: &Value| profile_name(&default_launch_profile(Some(settings))).to_owned();
    assert_eq!(name(&split_settings("Proxy", None)), "Proxy");
    assert_eq!(name(&split_settings("work", Some("Proxy"))), "Proxy");
    assert_eq!(name(&split_settings("Proxy", Some("Claude"))), "Claude");
    assert_eq!(name(&split_settings("work", None)), "Claude");
}

#[test]
fn ranger_runs_on_its_account_through_the_launch_profile_or_direct() {
    if std::env::var_os("ROAMGATE_DATA_ROOT").is_some() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let data = data_root_for(home);
    ready_claude(&data.join("accounts/claude/perso"));
    let mut settings = json!({
        "version": 1,
        "profiles": normalize_profiles_settings(Some(&json!({
            "list": [
                {"name": "Proxy", "agent": "claude", "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:9"}},
                {"name": "Perso", "agent": "claude", "account": {"id": "perso"}},
                {"name": "GLM", "agent": "claude", "env": {"ANTHROPIC_MODEL": "glm"}},
            ],
            "default": "Claude",
            "launch": "Proxy",
        }))),
    });
    // No account named: the default profile's command, as before.
    let command = ranger_command(Some(&settings), home, false).unwrap();
    assert_eq!(command, default_command(Some(&settings), home).unwrap());
    // Its account, through the default launch profile.
    settings["ranger"] = json!({"account": "perso"});
    let command = ranger_command(Some(&settings), home, false).unwrap();
    let dir = data.join("accounts/claude/perso");
    assert_eq!(command.env["CLAUDE_CONFIG_DIR"], dir.to_str().unwrap());
    assert_eq!(command.env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:9");
    // Direct (Remote Control): Claude as installed, no other endpoint.
    let command = ranger_command(Some(&settings), home, true).unwrap();
    assert_eq!(command.env["CLAUDE_CONFIG_DIR"], dir.to_str().unwrap());
    assert!(!command.env.contains_key("ANTHROPIC_BASE_URL"));
    assert!(command.unset.contains(&"ANTHROPIC_BASE_URL".to_owned()));
    // Never your own sign-in in its place: an error.
    settings["ranger"] = json!({"account": "GLM"});
    assert_eq!(
        ranger_command(Some(&settings), home, false).unwrap_err(),
        "Ranger's account GLM is not a Claude account profile"
    );
    settings["ranger"] = json!({"account": "Work"});
    assert!(ranger_command(Some(&settings), home, false).is_err());
    if cfg!(target_os = "macos") {
        // The Keychain holds the sign-in there: an account whose directory
        // cannot be prepared is the one not ready.
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "").unwrap();
    } else {
        std::fs::remove_file(dir.join(".credentials.json")).unwrap();
    }
    settings["ranger"] = json!({"account": "Perso"});
    let refused = ranger_command(Some(&settings), home, false).unwrap_err();
    assert!(
        refused.starts_with("Ranger's account Perso cannot start: account perso is not ready"),
        "{refused}"
    );
}

#[test]
fn a_queued_switch_survives_a_restart_and_goes_with_its_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session-profiles.json");
    let store = store_at(Some(file.clone()), None);
    let mut queued = Map::new();
    queued.insert("pane_id".into(), json!("p"));
    queued.insert("profile".into(), json!("perso"));
    queued.insert("params".into(), json!({"profile": "perso", "pin": true}));
    store.set_queued("s-1", Some(queued.clone()));
    // A session with nothing else chosen keeps its queued switch on reading.
    let again = store_at(Some(file.clone()), None);
    assert_eq!(again.queued("s-1"), Some(queued));
    assert_eq!(again.all_queued().len(), 1);
    // Dropped, the entry it alone held goes too.
    again.set_queued("s-1", None);
    let third = store_at(Some(file), None);
    assert_eq!(third.queued("s-1"), None);
    assert!(third.snapshot().is_empty());
}

#[test]
fn the_machine_data_root_is_the_user_s_not_the_node_s() {
    let home = std::path::Path::new("/home/u");
    let node = |name: &str| {
        (name == roamgate_base::node::DATA_ROOT_ENV)
            .then(|| "/home/u/.config/roamgate-node".to_owned())
    };
    let user = |_: &str| None;
    assert_eq!(
        machine_data_root_with(home, &node),
        machine_data_root_with(home, &user)
    );
    assert_ne!(
        machine_data_root_with(home, &node),
        std::path::PathBuf::from("/home/u/.config/roamgate-node")
    );
}
