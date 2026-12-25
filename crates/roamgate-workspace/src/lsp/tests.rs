#![cfg(unix)]

use std::fs;
use std::sync::Mutex;

use serde_json::{Value, json};

use super::session::tests::fake_transport;
use super::*;
use crate::files::{Files, rpc};
use crate::test_support::{Loopback, connection};

/// Spawns the in-process fake, recording each choice it was asked for and
/// the host it was for.
#[derive(Default)]
struct FakeSpawner {
    spawned: Mutex<Vec<Choice>>,
    hosts: Mutex<Vec<Option<String>>>,
}

impl Spawner for FakeSpawner {
    fn spawn(&self, host: Option<&str>, choice: &Choice) -> Result<Transport, String> {
        self.hosts.lock().unwrap().push(host.map(str::to_owned));
        self.spawned.lock().unwrap().push(choice.clone());
        let root = choice.root.clone();
        let (transport, _) = fake_transport(move |method, params| {
            let uri = |rel: &str| uri::path_to_uri(&format!("{root}/{rel}"));
            match method {
                "textDocument/definition" => Some(json!([{
                    "targetUri": uri("src/lib.rs"),
                    "targetRange": { "start": { "line": 0, "character": 0 }, "end": { "line": 2, "character": 1 } },
                    "targetSelectionRange": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 12 } },
                }])),
                "textDocument/references" => Some(json!([
                    { "uri": uri("src/lib.rs"), "range": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 12 } } },
                    { "uri": uri("src/main.rs"), "range": { "start": { "line": 1, "character": 4 }, "end": { "line": 1, "character": 9 } } },
                    { "uri": "file:///usr/lib/rustlib/core.rs", "range": { "start": { "line": 9, "character": 0 }, "end": { "line": 9, "character": 1 } } },
                ])),
                "textDocument/hover" => Some(json!({
                    "contents": [{ "language": "rust", "value": format!("fn hello() /* {} */", params["position"]["line"]) }, "Says hello."],
                })),
                "workspace/symbol" => Some(json!([{
                    "name": format!("hello{}", params["query"].as_str().unwrap_or("")),
                    "kind": 12,
                    "containerName": "demo",
                    "location": { "uri": uri("src/lib.rs"), "range": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 12 } } },
                }])),
                _ => None,
            }
        });
        Ok(transport)
    }
}

fn checkout() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("lsp-relay")
        .tempdir_in(roamgate_base::paths::realpath(&std::env::temp_dir()).unwrap())
        .unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "pub fn hello() {\n    println!(\"hi\");\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    demo::hello();\n}\n",
    )
    .unwrap();
    // A fake rust-analyzer on the probe's path.
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join("rust-analyzer");
    fs::write(&program, "#!/bin/sh\n").unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn setup(dir: &tempfile::TempDir) -> (Files, WorkspaceConnection, Arc<FakeSpawner>) {
    let root = dir.path().to_str().unwrap().to_owned();
    let bin = format!("{root}/bin");
    let spawner = Arc::new(FakeSpawner::default());
    let env: std::collections::HashMap<String, String> = [
        (LSP_PATH_ENV.to_owned(), bin),
        (LSP_TRUSTED_CHECKOUTS_ENV.to_owned(), root.clone()),
        ("PATH".to_owned(), String::new()),
    ]
    .into();
    let home = format!("{root}/home");
    let files = Files::new()
        .with_lsp(Relay::new(spawner.clone(), IDLE_TIMEOUT))
        .with_env(Arc::new(env))
        .with_local_home(move || home.clone());
    let (conn, _) = connection(None, Loopback::new(), move |method, _| match method {
        "workspace.get" => Ok(json!({ "workspace": { "cwd": root } })),
        other => Err(format!("unexpected {other}")),
    });
    (files, conn, spawner)
}

async fn call(files: &Files, conn: &WorkspaceConnection, method: &str, params: Value) -> RpcResult {
    rpc(files, conn, method, &params, None).await.unwrap()
}

#[tokio::test]
async fn definition_references_hover_and_symbols_go_through_one_server() {
    let dir = checkout();
    let (files, conn, spawner) = setup(&dir);
    let at = json!({ "workspace_id": "w1", "path": "src/main.rs", "line": 1, "character": 10 });

    let definition = call(&files, &conn, "lsp.definition", at.clone())
        .await
        .unwrap();
    assert_eq!(
        definition,
        json!({ "locations": [{
            "line": 0, "character": 7, "end_line": 0, "end_character": 12,
            "inside": true, "path": "src/lib.rs", "text": "pub fn hello() {",
        }] })
    );

    let references = call(&files, &conn, "lsp.references", at.clone())
        .await
        .unwrap();
    let locations = references["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 3);
    assert_eq!(locations[1]["path"], "src/main.rs");
    assert_eq!(locations[1]["text"], "demo::hello();");
    // Outside the checkout: absolute, and said so.
    assert_eq!(locations[2]["path"], "/usr/lib/rustlib/core.rs");
    assert_eq!(locations[2]["inside"], false);

    let hover = call(&files, &conn, "lsp.hover", at.clone()).await.unwrap();
    assert_eq!(hover["hover"]["kind"], "markdown");
    assert_eq!(
        hover["hover"]["value"],
        "```rust\nfn hello() /* 1 */\n```\n\n---\n\nSays hello."
    );

    let symbols = call(
        &files,
        &conn,
        "lsp.symbols",
        json!({ "workspace_id": "w1", "path": "src/main.rs", "query": "X" }),
    )
    .await
    .unwrap();
    assert_eq!(
        symbols["symbols"],
        json!([{
            "name": "helloX", "kind": "function", "path": "src/lib.rs", "inside": true,
            "container": "demo", "line": 0, "character": 7, "end_line": 0, "end_character": 12,
        }])
    );

    let spawned = spawner.spawned.lock().unwrap().clone();
    assert_eq!(spawned.len(), 1, "one server for every request");
    assert_eq!(spawned[0].server, "rust-analyzer");
    assert_eq!(spawned[0].root, dir.path().to_str().unwrap());
    assert_eq!(spawned[0].lspmux, None);
}

#[tokio::test]
async fn status_starts_the_server_only_when_asked_and_reports_indexing() {
    let dir = checkout();
    let (files, conn, spawner) = setup(&dir);
    let file = json!({ "workspace_id": "w1", "path": "src/lib.rs" });
    let stopped = call(&files, &conn, "lsp.status", file.clone())
        .await
        .unwrap();
    assert_eq!(stopped["state"], "stopped");
    assert_eq!(stopped["server"], "rust-analyzer");
    assert_eq!(stopped["root"], "");
    assert!(spawner.spawned.lock().unwrap().is_empty());

    let mut started = json!({});
    for _ in 0..200 {
        started = call(
            &files,
            &conn,
            "lsp.status",
            json!({ "workspace_id": "w1", "path": "src/lib.rs", "start": true }),
        )
        .await
        .unwrap();
        if started["state"] == "indexing" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(started["state"], "indexing", "{started}");
    assert_eq!(started["via"], "direct");
    assert_eq!(started["progress"][0]["title"], "Indexing");
    assert_eq!(spawner.spawned.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn files_outside_the_checkout_or_without_a_server_are_refused() {
    let dir = checkout();
    let (files, conn, spawner) = setup(&dir);
    // A file that is there, out of the checkout (/etc/hostname is not on
    // every system).
    let elsewhere = tempfile::NamedTempFile::new().unwrap();
    let outside = call(
        &files,
        &conn,
        "lsp.definition",
        json!({ "workspace_id": "w1", "path": elsewhere.path(), "line": 0, "character": 0 }),
    )
    .await
    .unwrap_err();
    assert!(outside.message.contains("outside"), "{}", outside.message);
    let escape = call(
        &files,
        &conn,
        "lsp.hover",
        json!({ "workspace_id": "w1", "path": "../x.rs", "line": 0, "character": 0 }),
    )
    .await;
    assert!(escape.is_err());
    fs::write(dir.path().join("notes.txt"), "x").unwrap();
    let status = call(
        &files,
        &conn,
        "lsp.status",
        json!({ "workspace_id": "w1", "path": "notes.txt", "start": true }),
    )
    .await
    .unwrap();
    assert_eq!(status["state"], "unavailable");
    let missing = call(
        &files,
        &conn,
        "lsp.hover",
        json!({ "workspace_id": "w1", "path": "src/lib.rs" }),
    )
    .await
    .unwrap_err();
    assert!(missing.message.contains("line"), "{}", missing.message);
    assert!(spawner.spawned.lock().unwrap().is_empty());
}

/// A Git repository with the checkout's Rust files, committed.
fn repository(parent: &Path, name: &str) -> String {
    let root = parent.join(name);
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"other\"\n").unwrap();
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    other::hi();\n}\n",
    )
    .unwrap();
    let git = |args: &[&str]| {
        let ran = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
        String::from_utf8(ran.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "init"]);
    git(&["rev-parse", "HEAD"])
}

#[tokio::test]
async fn a_review_asks_in_its_repository_and_only_where_its_line_is_the_files() {
    let dir = checkout();
    let root = dir.path().to_str().unwrap().to_owned();
    // Apart from the checkout: only the pane's directory relates it.
    let apart = tempfile::Builder::new()
        .prefix("lsp-review")
        .tempdir_in(roamgate_base::paths::realpath(&std::env::temp_dir()).unwrap())
        .unwrap();
    let other = apart.path().join("other").to_str().unwrap().to_owned();
    let head = repository(apart.path(), "other");
    let stranger = apart.path().join("stranger").to_str().unwrap().to_owned();
    repository(apart.path(), "stranger");
    let spawner = Arc::new(FakeSpawner::default());
    // The review's repository is trusted on its own, as the checkout is.
    let env: std::collections::HashMap<String, String> = [
        (LSP_PATH_ENV.to_owned(), format!("{root}/bin")),
        ("PATH".to_owned(), String::new()),
        (
            LSP_TRUSTED_CHECKOUTS_ENV.to_owned(),
            format!("{root}:{other}:{stranger}"),
        ),
    ]
    .into();
    let home = format!("{root}/home");
    let files = Files::new()
        .with_lsp(Relay::new(spawner.clone(), IDLE_TIMEOUT))
        .with_env(Arc::new(env))
        .with_local_home(move || home.clone());
    let (cwd, pane) = (root.clone(), other.clone());
    let (conn, _) = connection(None, Loopback::new(), move |method, _| match method {
        "workspace.get" => Ok(json!({ "workspace": { "cwd": cwd } })),
        "pane.list" => {
            Ok(json!({ "panes": [{ "pane_id": "p1", "workspace_id": "w1", "cwd": pane }] }))
        }
        other => Err(format!("unexpected {other}")),
    });

    // The repository a pane of the workspace is in: its own server, the
    // line shown checked against its file.
    let at = |text: &str| {
        json!({
            "workspace_id": "w1", "root": other, "path": "src/main.rs",
            "line": 1, "character": 6, "text": text,
        })
    };
    let found = call(&files, &conn, "lsp.definition", at("    other::hi();"))
        .await
        .unwrap();
    assert_eq!(found["locations"][0]["path"], "src/lib.rs");
    assert_eq!(spawner.spawned.lock().unwrap()[0].root, other);
    let hover = call(&files, &conn, "lsp.hover", at("    other::hi();"))
        .await
        .unwrap();
    assert_eq!(hover["hover"]["kind"], "markdown");
    // Another text at that line: not asked.
    for method in ["lsp.definition", "lsp.references", "lsp.hover"] {
        let differs = call(&files, &conn, method, at("    other::bye();"))
            .await
            .unwrap_err();
        assert_eq!(differs.message, NOT_KNOWN, "{method}");
    }
    // Past the file's end: not known either.
    let mut past = at("x");
    past["line"] = json!(40);
    assert_eq!(
        call(&files, &conn, "lsp.hover", past)
            .await
            .unwrap_err()
            .message,
        NOT_KNOWN
    );

    // The checkout's HEAD, when asked.
    let status = call(
        &files,
        &conn,
        "lsp.status",
        json!({ "workspace_id": "w1", "root": other, "path": "src/main.rs", "head": true }),
    )
    .await
    .unwrap();
    assert_eq!(status["head"], head);
    assert_eq!(status["root"], "");

    // A repository of no pane of the workspace is refused.
    let refused = call(
        &files,
        &conn,
        "lsp.status",
        json!({ "workspace_id": "w1", "root": stranger, "path": "src/main.rs" }),
    )
    .await
    .unwrap_err();
    assert!(
        refused
            .message
            .contains("not a repository of this workspace"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn an_idle_server_is_stopped() {
    let dir = checkout();
    let spawner = Arc::new(FakeSpawner::default());
    let relay = Relay::new(spawner.clone(), Duration::from_millis(50));
    let (files, conn, _) = setup(&dir);
    let files = files.with_lsp(relay.clone());
    call(
        &files,
        &conn,
        "lsp.hover",
        json!({ "workspace_id": "w1", "path": "src/lib.rs", "line": 0, "character": 8 }),
    )
    .await
    .unwrap();
    assert_eq!(relay.running(), 1);
    tokio::time::timeout(Duration::from_secs(5), async {
        while relay.running() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the idle server was stopped");
}

#[test]
fn the_ssh_probe_lists_markers_and_programs_and_parses_back() {
    let target = remote_target("/srv/g", "sub/x.c").unwrap();
    let script = probe_script(&target);
    assert!(script.contains("'/srv/g/sub/meson.build'"), "{script}");
    assert!(
        script.contains("'/srv/g/builddir/compile_commands.json'"),
        "{script}"
    );
    assert!(
        script.contains("'clangd'") && script.contains("'lspmux'"),
        "{script}"
    );
    let facts = parse_probe(
        "E /srv/g/meson.build\nE /srv/g/builddir/compile_commands.json\nB clangd /usr/bin/clangd\nB lspmux /h/.cargo/bin/lspmux\nM\n",
    );
    let choice = pick::choose(&target.checkout, &target.file, &facts).unwrap();
    assert_eq!(
        choice.argv(),
        [
            "/h/.cargo/bin/lspmux",
            "client",
            "--server-path",
            "/usr/bin/clangd",
            "--",
            "--compile-commands-dir=/srv/g/builddir"
        ]
    );
    assert!(remote_target("/srv/g", "/srv/gx/a.c").is_err());
    // lspmux without its configuration is not used.
    let unconfigured = parse_probe("B lspmux /x/lspmux\n");
    assert_eq!(unconfigured.lspmux, None);
    assert_eq!(unconfigured.lspmux_problem, None);
}

#[test]
fn a_configured_lspmux_that_is_missing_or_stopped_is_the_failure_never_bypassed() {
    let target = remote_target("/srv/g", "/srv/g/a.c").unwrap();
    let base = "E /srv/g/meson.build\nB clangd /usr/bin/clangd\n";
    // Configured, installed, its socket missing: not running.
    let stopped = parse_probe(&format!(
        "{base}B lspmux /x/lspmux\nM\nS /run/lspmux.sock\n"
    ));
    assert_eq!(stopped.lspmux, None);
    let choice = pick::choose(&target.checkout, &target.file, &stopped).unwrap();
    assert_eq!(choice.lspmux, None);
    assert_eq!(
        choice.lspmux_problem.as_deref(),
        Some("lspmux is not running (no socket at /run/lspmux.sock)")
    );
    // Configured but not installed.
    let missing = parse_probe(&format!("{base}M\n"));
    assert_eq!(
        pick::choose(&target.checkout, &target.file, &missing)
            .unwrap()
            .lspmux_problem
            .as_deref(),
        Some("lspmux is configured but not installed")
    );
    // A file no server reads still says so first.
    assert_eq!(
        pick::choose("/srv/g", "/srv/g/notes.unknownext", &missing).unwrap_err(),
        "no language server for this file type"
    );
    // No lspmux configuration: the server is started directly.
    let direct = pick::choose(&target.checkout, &target.file, &parse_probe(base)).unwrap();
    assert_eq!(direct.lspmux, None);
    assert_eq!(direct.lspmux_problem, None);
    assert_eq!(direct.argv()[0], "/usr/bin/clangd");
}

#[tokio::test]
async fn a_stopped_lspmux_fails_the_server_and_starts_nothing_without_it() {
    let dir = checkout();
    let (files, conn, spawner) = setup(&dir);
    let home = dir.path().join("home");
    fs::create_dir_all(home.join(".config/lspmux")).unwrap();
    let socket = home.join("lspmux.sock");
    fs::write(
        home.join(".config/lspmux/config.toml"),
        format!("connect = \"{}\"\n", socket.display()),
    )
    .unwrap();
    let lspmux = dir.path().join("bin/lspmux");
    fs::write(&lspmux, "#!/bin/sh\n").unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&lspmux, fs::Permissions::from_mode(0o755)).unwrap();
    let file = json!({ "workspace_id": "w1", "path": "src/lib.rs", "start": true });
    let status = call(&files, &conn, "lsp.status", file.clone())
        .await
        .unwrap();
    assert_eq!(status["state"], "failed");
    assert_eq!(status["server"], "rust-analyzer");
    assert_eq!(status["via"], "lspmux");
    let reason = status["reason"].as_str().unwrap();
    assert!(reason.starts_with("lspmux is not running"), "{reason}");
    let at = json!({ "workspace_id": "w1", "path": "src/main.rs", "line": 1, "character": 12 });
    let refused = call(&files, &conn, "lsp.definition", at).await.unwrap_err();
    assert!(
        refused.to_string().contains("lspmux is not running"),
        "{refused:?}"
    );
    assert!(
        spawner.spawned.lock().unwrap().is_empty(),
        "never started directly"
    );
    // lspmux started: used at once, not after the probe's two minutes.
    fs::write(&socket, "").unwrap();
    let status = call(&files, &conn, "lsp.status", file).await.unwrap();
    assert_eq!(status["via"], "lspmux");
    assert_ne!(status["state"], "failed");
    let spawned = spawner.spawned.lock().unwrap().clone();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].lspmux.as_deref(), lspmux.to_str());
}

#[test]
fn the_ssh_probe_reports_a_missing_lspmux_socket() {
    let script = probe_script(&remote_target("/srv/g", "/srv/g/a.c").unwrap());
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config/lspmux");
    fs::create_dir_all(&config).unwrap();
    let socket = home.path().join("lspmux.sock");
    fs::write(
        config.join("config.toml"),
        format!("listen = \"{0}\"\nconnect = \"{0}\"\n", socket.display()),
    )
    .unwrap();
    let run = || {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .env("HOME", home.path())
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let output = run();
    assert!(output.contains("M\n"), "{output}");
    assert!(
        output.contains(&format!("S {}\n", socket.display())),
        "{output}"
    );
    fs::write(&socket, "").unwrap();
    assert!(!run().contains("S "));
}

#[test]
fn a_local_lspmux_is_used_only_while_its_socket_is_there() {
    let dir = checkout();
    let root = dir.path().to_str().unwrap().to_owned();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join(".config/lspmux")).unwrap();
    let socket = home.join("lspmux.sock");
    fs::write(
        home.join(".config/lspmux/config.toml"),
        format!("connect = \"{}\"\n", socket.display()),
    )
    .unwrap();
    let env = ProbeEnv {
        extra_path: Some(format!("{root}/bin")),
        path: Some(String::new()),
        home: home.to_str().unwrap().to_owned(),
    };
    let target = Target {
        checkout: root.clone(),
        file: format!("{root}/src/lib.rs"),
    };
    // Not installed.
    let facts = probe_local(&target, &env);
    assert_eq!(
        facts.lspmux_problem.as_deref(),
        Some("lspmux is configured but not installed")
    );
    let lspmux = dir.path().join("bin/lspmux");
    fs::write(&lspmux, "#!/bin/sh\n").unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&lspmux, fs::Permissions::from_mode(0o755)).unwrap();
    // Installed, not running.
    let facts = probe_local(&target, &env);
    assert_eq!(facts.lspmux, None);
    assert!(
        facts
            .lspmux_problem
            .as_deref()
            .is_some_and(|p| p.starts_with("lspmux is not running")),
        "{facts:?}"
    );
    // Running.
    fs::write(&socket, "").unwrap();
    let facts = probe_local(&target, &env);
    assert_eq!(facts.lspmux.as_deref(), lspmux.to_str());
    assert_eq!(facts.lspmux_problem, None);
}

#[test]
fn hover_contents_of_every_shape_read_as_text() {
    assert_eq!(
        hover_text(&json!({ "contents": { "kind": "plaintext", "value": "int x" } })),
        Some(("int x".into(), "plaintext"))
    );
    assert_eq!(
        hover_text(&json!({ "contents": "plain *md*" })),
        Some(("plain *md*".into(), "markdown"))
    );
    assert_eq!(hover_text(&json!({ "contents": [] })), None);
    assert_eq!(hover_text(&Value::Null), None);
}

#[tokio::test]
async fn lsp_rpc_requires_trust_before_starting_a_server() {
    let dir = checkout();
    let (files, conn, spawner) = setup(&dir);
    let env = std::collections::HashMap::from([(
        LSP_PATH_ENV.to_owned(),
        dir.path().join("bin").to_string_lossy().into_owned(),
    )]);
    let files = files.with_env(Arc::new(env));
    let params = json!({
        "workspace_id": "w1", "path": "src/lib.rs",
        "start": true, "line": 0, "character": 8,
    });
    for &method in RPC_METHODS {
        let result = call(&files, &conn, method, params.clone()).await;
        if method == "lsp.status" {
            assert_eq!(result.unwrap()["state"], "unavailable");
        } else {
            assert!(result.unwrap_err().message.contains("not enabled"));
        }
    }
    assert!(spawner.spawned.lock().unwrap().is_empty());
}

#[test]
fn language_server_trust_is_absolute_and_exact() {
    let root = tempfile::tempdir().unwrap();
    let child = root.path().join("another-checkout");
    std::fs::create_dir(&child).unwrap();
    let canonical = |path: &std::path::Path| {
        path.canonicalize()
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    assert!(trusted_local_checkout(
        &root.path().to_string_lossy(),
        &canonical(root.path())
    ));
    assert!(!trusted_local_checkout(
        &root.path().to_string_lossy(),
        &canonical(&child)
    ));
    assert!(!trusted_local_checkout("", &canonical(root.path())));
    assert!(!trusted_local_checkout(".", &canonical(root.path())));
}

#[test]
fn ssh_allowlist_entries_name_their_host_and_an_absolute_path() {
    let allowlist = " box:/srv/a ; me@box:/srv/b;box:relative;other:/srv/c;box:/srv/d:e;:/x;box";
    assert_eq!(
        trusted_ssh_entries(allowlist, "box"),
        ["/srv/a", "/srv/d:e"]
    );
    assert_eq!(trusted_ssh_entries(allowlist, "me@box"), ["/srv/b"]);
    assert_eq!(trusted_ssh_entries(allowlist, "other"), ["/srv/c"]);
    assert!(trusted_ssh_entries(allowlist, "elsewhere").is_empty());
    assert!(trusted_ssh_entries("", "box").is_empty());
    // A local entry names no host: never an SSH host's.
    assert!(trusted_ssh_entries("/srv/a", "box").is_empty());
    // Not a destination Roamgate would connect to.
    assert!(trusted_ssh_entries("-oProxyCommand=x:/srv/a", "-oProxyCommand=x").is_empty());
}

#[test]
fn ssh_trust_is_the_resolved_checkout_exactly() {
    let answers = |items: &[&str]| {
        items
            .iter()
            .map(|item| format!("{item}\0"))
            .collect::<String>()
    };
    let target = |output: &str| trusted_from_resolution(output, "src/lib.rs");
    // Listed exactly, as resolved on the host.
    let trusted = target(&answers(&[
        "C/srv/repo",
        "F/srv/repo/src/lib.rs",
        "T/srv/repo",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(trusted.checkout, "/srv/repo");
    assert_eq!(trusted.file, "/srv/repo/src/lib.rs");
    // A parent or a child of the checkout is not the checkout.
    for listed in ["T/srv", "T/srv/repo/src", "T/srv/repo2"] {
        let answer = target(&answers(&["C/srv/repo", "F/srv/repo/src/lib.rs", listed]));
        assert!(answer.unwrap().is_none(), "{listed}");
    }
    // A listed path that did not resolve is not answered: nothing trusted.
    assert!(
        target(&answers(&["C/srv/repo", "F/srv/repo/src/lib.rs"]))
            .unwrap()
            .is_none()
    );
    // A checkout or file that did not resolve, or a file out of it.
    assert!(target(&answers(&["F/srv/repo/src/lib.rs", "T/srv/repo"])).is_err());
    assert!(target(&answers(&["C/srv/repo", "T/srv/repo"])).is_err());
    let outside = target(&answers(&[
        "C/srv/repo",
        "F/srv/other/lib.rs",
        "T/srv/repo",
    ]));
    assert!(outside.unwrap_err().message.contains("outside"));
    // A name holding a line break or a tag cannot pass for an answer.
    let forged = "C/srv/repo\0F/srv/repo/a\nT/srv/repo\0";
    assert!(target(forged).is_err());
}

#[test]
fn the_ssh_trust_script_quotes_every_path() {
    let target = remote_target("/srv/it's", "a $(touch x).rs").unwrap();
    let script = trust_script(&target, &["/srv/it's".to_owned(), "/srv/`x`".to_owned()]);
    assert!(script.contains(&shell_quote("/srv/it's")), "{script}");
    assert!(
        script.contains(&shell_quote("/srv/it's/a $(touch x).rs")),
        "{script}"
    );
    assert!(script.contains(&shell_quote("/srv/`x`")), "{script}");
}

/// A checkout on the SSH host `lsp-host`, played by this machine: its
/// commands run by bash here with the fake rust-analyzer on the host's
/// PATH and a HOME of the test's own (no lspmux configuration).
fn setup_ssh(
    dir: &tempfile::TempDir,
    cwd: &str,
    allowlist: Option<String>,
) -> (
    Files,
    WorkspaceConnection,
    Arc<FakeSpawner>,
    Arc<crate::test_support::Loopback>,
) {
    let root = dir.path().to_str().unwrap().to_owned();
    let home = format!("{root}/home");
    fs::create_dir_all(&home).unwrap();
    let path = format!("{root}/bin:{}", std::env::var("PATH").unwrap_or_default());
    let runner = crate::test_support::Loopback::with_env(
        |command| command.to_owned(),
        vec![("PATH".to_owned(), path), ("HOME".to_owned(), home)],
    );
    let spawner = Arc::new(FakeSpawner::default());
    let env: std::collections::HashMap<String, String> = allowlist
        .map(|list| (LSP_TRUSTED_SSH_CHECKOUTS_ENV.to_owned(), list))
        .into_iter()
        .collect();
    let files = Files::new()
        .with_lsp(Relay::new(spawner.clone(), IDLE_TIMEOUT))
        .with_env(Arc::new(env));
    let cwd = cwd.to_owned();
    let (conn, _) = connection(
        Some("lsp-host"),
        runner.clone(),
        move |method, _| match method {
            "workspace.get" => Ok(json!({ "workspace": { "cwd": cwd } })),
            other => Err(format!("unexpected {other}")),
        },
    );
    (files, conn, spawner, runner)
}

/// What `lsp.status` with `start` answers, and the hosts servers were
/// started for.
async fn start_over_ssh(
    dir: &tempfile::TempDir,
    cwd: &str,
    allowlist: Option<String>,
) -> (
    Value,
    Vec<Option<String>>,
    Arc<crate::test_support::Loopback>,
) {
    let (files, conn, spawner, runner) = setup_ssh(dir, cwd, allowlist);
    let status = call(
        &files,
        &conn,
        "lsp.status",
        json!({ "workspace_id": "w1", "path": "src/lib.rs", "start": true }),
    )
    .await
    .unwrap();
    let hosts = spawner.hosts.lock().unwrap().clone();
    (status, hosts, runner)
}

#[tokio::test]
async fn a_listed_ssh_checkout_runs_its_server_on_the_host() {
    let dir = checkout();
    let root = dir.path().to_str().unwrap().to_owned();
    let (files, conn, spawner, runner) =
        setup_ssh(&dir, &root, Some(format!("other:{root};lsp-host:{root}")));
    let at = json!({ "workspace_id": "w1", "path": "src/main.rs", "line": 1, "character": 10 });
    let definition = call(&files, &conn, "lsp.definition", at).await.unwrap();
    assert_eq!(definition["locations"][0]["path"], "src/lib.rs");
    assert_eq!(definition["locations"][0]["inside"], true);
    assert_eq!(
        *spawner.hosts.lock().unwrap(),
        [Some("lsp-host".to_owned())]
    );
    assert_eq!(spawner.spawned.lock().unwrap()[0].root, root);
    // The trust check, the probe and the file's text, all on the host.
    let calls = runner.calls();
    assert!(calls.len() >= 3, "{calls:?}");
    for request in &calls {
        let Invocation::Ssh { destination, .. } = &request.invocation else {
            panic!("ran here: {request:?}");
        };
        assert_eq!(destination, "lsp-host");
    }
}

#[tokio::test]
async fn an_ssh_checkout_reached_through_a_link_is_trusted_as_resolved_on_the_host() {
    let dir = checkout();
    let root = dir.path().to_str().unwrap().to_owned();
    // The link lives in a directory of its own, removed even on failure.
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("link").to_str().unwrap().to_owned();
    std::os::unix::fs::symlink(&root, &link).unwrap();
    // The workspace's directory is the link, the listed path the checkout.
    let (status, hosts, _) = start_over_ssh(&dir, &link, Some(format!("lsp-host:{root}"))).await;
    assert_eq!(status["server"], "rust-analyzer", "{status}");
    assert_eq!(hosts, [Some("lsp-host".to_owned())]);
    // The listed path is the link, the workspace's directory the checkout.
    let (status, hosts, _) = start_over_ssh(&dir, &root, Some(format!("lsp-host:{link}"))).await;
    assert_eq!(status["server"], "rust-analyzer", "{status}");
    assert_eq!(hosts, [Some("lsp-host".to_owned())]);
}

#[tokio::test]
async fn an_ssh_checkout_not_listed_exactly_for_its_host_starts_nothing() {
    let dir = checkout();
    let root = dir.path().to_str().unwrap().to_owned();
    let parent = dir.path().parent().unwrap().to_str().unwrap().to_owned();
    let refused = [
        // Nothing listed.
        None,
        // Its parent.
        Some(format!("lsp-host:{parent}")),
        // A directory inside it.
        Some(format!("lsp-host:{root}/src")),
        // The right path for another host.
        Some(format!("other-host:{root}")),
        // As a local checkout.
        Some(root.clone()),
        // A path the host cannot resolve.
        Some(format!("lsp-host:{root}/missing")),
    ];
    for allowlist in refused {
        let (status, hosts, _) = start_over_ssh(&dir, &root, allowlist.clone()).await;
        assert_eq!(status["state"], "unavailable", "{allowlist:?}: {status}");
        assert!(
            status["reason"].as_str().unwrap().contains("not enabled"),
            "{status}"
        );
        assert!(hosts.is_empty(), "{allowlist:?}");
    }
    // Without an entry for the host, nothing runs there at all.
    let (_, _, runner) = start_over_ssh(&dir, &root, Some(format!("other-host:{root}"))).await;
    assert!(runner.calls().is_empty());
}
