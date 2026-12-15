//! Passes over a machine's stores: planned, on this machine, and over a
//! fake remote shell.

use std::collections::BTreeMap;
use std::path::Path;
#[cfg(unix)]
use std::sync::{Arc, Mutex};

use super::*;
use crate::local::LocalPlaces;
use crate::plan::plan;
use crate::stores::Repo;

fn layout() -> Layout {
    Layout {
        stores: vec![
            (Agent::Claude, "/h/.claude.json".into()),
            (Agent::Codex, "/h/.codex/config.toml".into()),
            (Agent::Agy, format!("/h/{AGY_SETTINGS}")),
            (Agent::Pi, "/h/.pi/agent/trust.json".into()),
        ],
    }
}

fn texts(claude: &str, codex: &str, agy: Option<&str>) -> Texts {
    let mut texts = BTreeMap::new();
    texts.insert("/h/.claude.json".to_owned(), Some(claude.to_owned()));
    texts.insert("/h/.codex/config.toml".to_owned(), Some(codex.to_owned()));
    texts.insert(format!("/h/{AGY_SETTINGS}"), agy.map(str::to_owned));
    texts.insert("/h/.pi/agent/trust.json".to_owned(), None);
    texts
}

fn start(agent: Agent, cwd: &str) -> Start {
    Start {
        agent,
        cwd: cwd.into(),
        real: None,
        repo: Repo::default(),
    }
}

#[test]
fn a_folder_trusted_in_claude_is_given_to_agy() {
    let claude = r#"{"projects":{"/w/app":{"hasTrustDialogAccepted":true}}}"#;
    let planned = plan(
        &layout(),
        &texts(claude, "", None),
        &[],
        &[],
        Some(&start(Agent::Agy, "/w/app/src")),
    );
    assert_eq!(planned.harvested, vec![("/w/app".into(), "claude".into())]);
    assert!(planned.covered);
    assert_eq!(planned.writes.len(), 1);
    assert_eq!(planned.writes[0].path, format!("/h/{AGY_SETTINGS}"));
    assert_eq!(planned.writes[0].old, None);
    assert!(planned.writes[0].new.contains("\"/w/app/src\""));
}

#[test]
fn nothing_is_written_for_a_folder_nobody_trusted() {
    let planned = plan(
        &layout(),
        &texts("{}", "", None),
        &["/other".into()],
        &[],
        Some(&start(Agent::Codex, "/w/app")),
    );
    assert!(!planned.covered);
    assert!(planned.writes.is_empty());
}

#[test]
fn an_agent_that_trusts_it_already_is_left_alone() {
    let claude = r#"{"projects":{"/w":{"hasTrustDialogAccepted":true}}}"#;
    let planned = plan(
        &layout(),
        &texts(claude, "", None),
        &[],
        &[],
        Some(&start(Agent::Claude, "/w/app")),
    );
    assert!(planned.covered);
    assert!(planned.writes.is_empty());
}

#[test]
fn a_worktree_is_covered_by_its_main_repository() {
    let mut start = start(Agent::Pi, "/t/feature");
    start.repo = Repo {
        root: Some("/t/feature".into()),
        main: Some("/w/app".into()),
    };
    let planned = plan(
        &layout(),
        &texts("{}", "", None),
        &["/w/app".into()],
        &[],
        Some(&start),
    );
    assert!(planned.covered);
    assert_eq!(
        planned.writes[0].new,
        "{\n  \"/t/feature\": true\n}\n".to_owned()
    );
}

#[test]
fn the_real_path_is_what_is_written() {
    let mut start = start(Agent::Agy, "/home/me/app");
    start.real = Some("/var/home/me/app".into());
    let planned = plan(
        &layout(),
        &texts("{}", "", None),
        &["/var/home/me".into()],
        &[],
        Some(&start),
    );
    assert!(planned.writes[0].new.contains("\"/var/home/me/app\""));
    assert!(!planned.writes[0].new.contains("\"/home/me/app\""));
}

#[test]
fn a_removed_folder_is_forgotten_everywhere_and_never_harvested() {
    let claude = r#"{"projects":{"/w/app":{"hasTrustDialogAccepted":true}}}"#;
    let codex = "[projects.\"/w/app\"]\ntrust_level = \"trusted\"\n";
    let planned = plan(
        &layout(),
        &texts(claude, codex, None),
        &[],
        &["/w/app".into()],
        Some(&start(Agent::Codex, "/w/app")),
    );
    assert!(planned.harvested.is_empty());
    assert!(!planned.covered);
    assert_eq!(planned.forgotten, vec!["/w/app"]);
    let written: Vec<&str> = planned.writes.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(written, ["/h/.claude.json", "/h/.codex/config.toml"]);
    assert!(
        planned.writes[0]
            .new
            .contains("\"hasTrustDialogAccepted\": false")
    );
    assert_eq!(planned.writes[1].new, "[projects.\"/w/app\"]\n");
}

#[test]
fn an_unreadable_store_is_neither_read_nor_written() {
    let planned = plan(
        &layout(),
        &texts("{\"projects\":", "", Some("not json")),
        &["/w".into()],
        &[],
        Some(&start(Agent::Agy, "/w/app")),
    );
    assert_eq!(
        planned.unreadable,
        vec!["/h/.claude.json".to_owned(), format!("/h/{AGY_SETTINGS}")]
    );
    assert!(planned.writes.is_empty());
}

fn write_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_local_pass_shares_trust_and_keeps_links_and_modes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let data = dir.path().join("data");
    let work = dir.path().join("work").join("app");
    std::fs::create_dir_all(&work).unwrap();
    let work_real = roamgate_base::paths::realpath(&work).unwrap();
    let work_text = work_real.to_string_lossy().into_owned();
    // Trusted in Codex, through an account's link to the user's config.
    let codex = format!(
        "# mine\n[projects.{}]\ntrust_level = \"trusted\"\n",
        serde_json::json!(work_text)
    );
    write_file(&home.join(".codex/config.toml"), &codex);
    let claude = r#"{"hasCompletedOnboarding":true,"projects":{}}"#;
    write_file(&home.join(".claude.json"), claude);
    write_file(&data.join("accounts/claude/work/.claude.json"), claude);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            home.join(".claude.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        std::fs::create_dir_all(data.join("accounts/codex/c1")).unwrap();
        std::os::unix::fs::symlink(
            home.join(".codex/config.toml"),
            data.join("accounts/codex/c1/config.toml"),
        )
        .unwrap();
    }
    let places = LocalPlaces::from_parts(home.clone(), data.clone());
    let list = TrustList::in_data_root(&data);
    let request = StartRequest {
        agent: Agent::Claude,
        cwd: work_text.clone(),
        env: Vec::new(),
    };
    let report = local::sync(&list, "desktop", &places, Some(&request), 7);
    assert!(report.covered);
    assert_eq!(report.added, 1);
    assert_eq!(report.written.len(), 2, "{report:?}");
    for path in [
        home.join(".claude.json"),
        data.join("accounts/claude/work/.claude.json"),
    ] {
        let text = std::fs::read_to_string(&path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            parsed["projects"][&work_text]["hasTrustDialogAccepted"],
            true
        );
        assert_eq!(parsed["hasCompletedOnboarding"], true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(home.join(".claude.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
        // The account's link is still a link; the user's file unchanged.
        assert!(
            std::fs::symlink_metadata(data.join("accounts/codex/c1/config.toml"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
    assert_eq!(
        std::fs::read_to_string(home.join(".codex/config.toml")).unwrap(),
        codex
    );
    // Neither AGY's nor Pi's store is made for a Claude start.
    assert!(!home.join(AGY_SETTINGS).exists());
    assert!(!home.join(".pi/agent/trust.json").exists());
    // A second pass has nothing to do.
    let again = local::sync(&list, "desktop", &places, Some(&request), 8);
    assert!(again.written.is_empty() && again.added == 0);
    // Removed in Settings: forgotten by every store, off the list.
    list.remove("desktop", &work_text).unwrap();
    let forgot = local::sync(&list, "desktop", &places, None, 9);
    assert_eq!(forgot.written.len(), 3, "{forgot:?}");
    assert!(list.host("desktop").folders.is_empty());
    assert!(list.host("desktop").removed.is_empty());
    assert_eq!(
        std::fs::read_to_string(home.join(".codex/config.toml")).unwrap(),
        format!("# mine\n[projects.{}]\n", serde_json::json!(work_text))
    );
}

#[test]
fn a_store_changed_meanwhile_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trust.json");
    std::fs::write(&path, "{}\n").unwrap();
    let change = Write {
        path: path.to_string_lossy().into_owned(),
        old: Some("{\"/x\": false}\n".into()),
        new: "{\"/x\": true}\n".into(),
    };
    assert!(!local::write(Agent::Pi, &change).unwrap());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
}

#[test]
fn the_probe_output_is_read_back() {
    let mut out = Vec::new();
    let mut record = |header: String, body: &str| {
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(body.as_bytes());
    };
    record("H 7\n".into(), "/home/u");
    record("C 13\n".into(), "/var/home/u/x");
    record("G 13\n".into(), "/var/home/u/x");
    record("W 33\n".into(), "/var/home/u/main/.git/worktrees/x");
    let claude = "{\"projects\":{}}\n";
    record(
        format!("F claude 20 {}\n", claude.len()),
        &format!("/home/u/.claude.json{claude}"),
    );
    record("F agy 4 -1\n".into(), "/a/b");
    let probed = remote::parse_probe(&out).unwrap();
    assert_eq!(probed.home, "/home/u");
    assert_eq!(probed.real, "/var/home/u/x");
    assert_eq!(probed.repo.main.as_deref(), Some("/var/home/u/main"));
    assert_eq!(
        probed.layout.stores,
        vec![
            (Agent::Claude, "/home/u/.claude.json".to_owned()),
            (Agent::Agy, "/a/b".to_owned())
        ]
    );
    assert_eq!(
        probed.texts["/home/u/.claude.json"].as_deref(),
        Some(claude)
    );
    assert_eq!(probed.texts["/a/b"], None);
    assert!(remote::parse_probe(b"F claude 99 5\n/x").is_none());
}

/// Runs the remote pass's commands in a local `/bin/sh`, as SSH would
/// on the machine: the probe and the guarded writes, for real.
#[cfg(unix)]
#[tokio::test]
async fn a_remote_pass_runs_its_shell_commands() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let real = std::fs::canonicalize(&work).unwrap();
    let real_text = real.to_string_lossy().into_owned();
    write_file(
        &home.join(".pi/agent/trust.json"),
        &format!("{{\n  \"{real_text}\": true\n}}\n"),
    );
    write_file(&home.join(AGY_SETTINGS), "{\n  \"mode\": \"auto\"\n}\n");
    let commands: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = commands.clone();
    let home_env = home.to_string_lossy().into_owned();
    let shell_home = home_env.clone();
    let run = move |command: String, stdin: Vec<u8>| -> remote::RunFuture {
        seen.lock().unwrap().push(command.clone());
        let home_env = shell_home.clone();
        Box::pin(async move {
            use tokio::io::AsyncWriteExt;
            let mut child = tokio::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&command)
                .env_clear()
                .env("HOME", &home_env)
                .env("PATH", "/usr/bin:/bin")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .map_err(|error| error.to_string())?;
            let mut input = child.stdin.take().unwrap();
            input.write_all(&stdin).await.map_err(|e| e.to_string())?;
            drop(input);
            let output = child.wait_with_output().await.map_err(|e| e.to_string())?;
            Ok((output.status.code().unwrap_or(-1), output.stdout))
        })
    };
    let list = TrustList::in_data_root(&dir.path().join("data"));
    let request = StartRequest {
        agent: Agent::Agy,
        cwd: work.to_string_lossy().into_owned(),
        env: Vec::new(),
    };
    let report = remote::sync(&run, &list, "mac", Some(&request), 1)
        .await
        .unwrap();
    assert!(report.covered, "{report:?}");
    assert_eq!(report.added, 1);
    assert_eq!(report.written, vec![format!("{home_env}/{AGY_SETTINGS}")]);
    assert_eq!(
        std::fs::read_to_string(home.join(AGY_SETTINGS)).unwrap(),
        format!(
            "{{\n  \"mode\": \"auto\",\n  \"trustedWorkspaces\": [\n    \"{real_text}\"\n  ]\n}}\n"
        )
    );
    assert_eq!(list.host("mac").paths(), vec![real_text.clone()]);
    // Changed between the probe and the write: left alone.
    let change = Write {
        path: format!("{home_env}/{AGY_SETTINGS}"),
        old: Some("{}".into()),
        new: "{\"x\":1}".into(),
    };
    let (code, _) = run(
        remote::write_command(Agent::Agy, &change),
        b"{\"x\":1}".to_vec(),
    )
    .await
    .unwrap();
    assert_eq!(code, remote::CHANGED);
    assert!(
        std::fs::read_to_string(home.join(AGY_SETTINGS))
            .unwrap()
            .contains("trustedWorkspaces")
    );
}
