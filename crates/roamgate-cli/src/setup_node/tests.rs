use std::sync::Mutex;

use roamgate_connections::profiles::LocalConnectionProfile;

use super::*;

/// A host that is this machine: scripts run with `sh` in a HOME of their
/// own, a `systemctl`, `loginctl` and `curl` of the test first on PATH.
struct LocalHost {
    home: PathBuf,
    bin: PathBuf,
    /// Answers every script like this instead (a Windows host).
    canned: Option<Ran>,
}

const FAKE_SYSTEMCTL: &str = r#"#!/bin/sh
echo "$*" >> "$HOME/.systemctl.log"
state="$HOME/.systemd-active"
case "$*" in
*is-active*) [ -f "$state" ] ;;
*is-enabled*) [ -f "$HOME/.systemd-enabled" ] ;;
*daemon-reload*) true ;;
*disable*) rm -f "$state" "$HOME/.systemd-enabled" ;;
*enable*) touch "$HOME/.systemd-enabled" ;;
*start*|*restart*) touch "$state" ;;
*) true ;;
esac
"#;

const FAKE_CURL: &str = r#"#!/bin/sh
echo "$*" >> "$HOME/.curl.log"
[ -f "$HOME/.systemd-active" ] && printf Ok
"#;

impl LocalHost {
    fn new(dir: &Path) -> Self {
        let home = dir.join("remote-home");
        let bin = dir.join("remote-bin");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        for (name, text) in [
            ("systemctl", FAKE_SYSTEMCTL),
            ("curl", FAKE_CURL),
            ("loginctl", "#!/bin/sh\necho yes\n"),
            // Not signed in (the machine's own would answer).
            ("tailscale", "#!/bin/sh\nexit 1\n"),
        ] {
            write_executable(&bin.join(name), text);
        }
        Self {
            home,
            bin,
            canned: None,
        }
    }
}

fn write_executable(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Host for LocalHost {
    fn destination(&self) -> &str {
        "box.example.test"
    }

    fn run(
        &self,
        script: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> BoxFuture<Result<Ran, String>> {
        if let Some(canned) = &self.canned {
            let canned = canned.clone();
            return Box::pin(async move { Ok(canned) });
        }
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = roamgate_exec::process::Command::new(["sh", "-c", script.as_str()])
            .env("HOME", self.home.display().to_string())
            .env("PATH", path)
            .timeout(timeout);
        if let Some(stdin) = stdin {
            command = command.stdin(stdin);
        }
        Box::pin(async move {
            let output = roamgate_exec::process::ProcessRunner::system()
                .run(&command)
                .await
                .map_err(|error| error.to_string())?;
            Ok(Ran {
                code: output.code,
                stdout: output.stdout_text(),
                stderr: output.stderr_text(),
            })
        })
    }
}

#[derive(Default)]
struct FakeState {
    profiles: Mutex<Vec<ConnectionProfile>>,
    pages: Mutex<BTreeMap<String, NodePage>>,
}

impl HomeState for FakeState {
    fn profiles(&self) -> BoxFuture<Result<Vec<ConnectionProfile>, String>> {
        let profiles = self.profiles.lock().unwrap().clone();
        Box::pin(async move { Ok(profiles) })
    }

    fn put_profile(
        &self,
        profile: ConnectionProfile,
        existing: bool,
    ) -> BoxFuture<Result<(), String>> {
        let mut profiles = self.profiles.lock().unwrap();
        if existing {
            for slot in profiles.iter_mut() {
                if slot.id() == profile.id() {
                    *slot = profile.clone();
                }
            }
        } else {
            profiles.push(profile);
        }
        Box::pin(async { Ok(()) })
    }

    fn node_pages(&self) -> BoxFuture<Result<BTreeMap<String, NodePage>, String>> {
        let pages = self.pages.lock().unwrap().clone();
        Box::pin(async move { Ok(pages) })
    }

    fn set_node_page(&self, id: String, page: Option<NodePage>) -> BoxFuture<Result<(), String>> {
        let mut pages = self.pages.lock().unwrap();
        match page {
            Some(page) => {
                pages.insert(id, page);
            }
            None => {
                pages.remove(&id);
            }
        }
        Box::pin(async { Ok(()) })
    }
}

struct FakeChecks {
    page: Mutex<Option<String>>,
}

impl Checks for FakeChecks {
    fn origin_healthz(&self, _origin: String) -> BoxFuture<Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn link(&self, _destination: String) -> BoxFuture<Result<LinkCheck, String>> {
        let page = self.page.lock().unwrap().clone();
        Box::pin(async move {
            Ok(LinkCheck {
                version: "0.9.0".into(),
                addresses: vec!["100.64.0.9".into()],
                page_origin: page,
            })
        })
    }
}

struct World {
    _dir: tempfile::TempDir,
    #[cfg(target_os = "linux")]
    host: Arc<LocalHost>,
    state: Arc<FakeState>,
    #[cfg(target_os = "linux")]
    checks: Arc<FakeChecks>,
    home: Home,
    steps: Arc<Mutex<Vec<Step>>>,
}

fn ssh_profile(id: &str, node: bool) -> SshConnectionProfile {
    SshConnectionProfile {
        id: id.into(),
        label: id.into(),
        ssh_destination: "box.example.test".into(),
        remote_control_socket_path: String::new(),
        remote_client_socket_path: String::new(),
        auto_connect: true,
        remote_platform_windows: false,
        remote_herdr_path: None,
        remote_session: None,
        node,
    }
}

fn platform_here() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        _ => "x64",
    };
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    format!("{os}-{arch}")
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(LocalHost::new(dir.path()));
    // The home's executable: answers --version.
    let exe_dir = dir.path().join("home-bin");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let executable = exe_dir.join("roamgate");
    write_executable(&executable, "#!/bin/sh\necho roamgate 0.9.0\n");
    let config_dir = dir.path().join("home-config");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(config_dir.join("auth-token"), "secret\n").unwrap();
    std::fs::write(config_dir.join("session-secret.json"), "{}\n").unwrap();
    let state = Arc::new(FakeState::default());
    state
        .profiles
        .lock()
        .unwrap()
        .push(ConnectionProfile::Ssh(ssh_profile("box", false)));
    let checks = Arc::new(FakeChecks {
        page: Mutex::new(Some("https://box.example.ts.net".into())),
    });
    let shared_host = host.clone();
    let home = Home {
        version: "0.9.0".into(),
        executable,
        platform: Some(platform_here()),
        public_dir: None,
        config_dir,
        update_base: crate::update::DEFAULT_UPDATE_BASE_URL.into(),
        run_process: crate::update::system_run_process(
            roamgate_exec::process::ProcessRunner::system(),
        ),
        runner: roamgate_exec::process::ProcessRunner::system(),
        state: state.clone(),
        checks: checks.clone(),
        host: Arc::new(move |_| shared_host.clone() as Arc<dyn Host>),
        request_origin: None,
    };
    World {
        _dir: dir,
        #[cfg(target_os = "linux")]
        host,
        state,
        #[cfg(target_os = "linux")]
        checks,
        home,
        steps: Arc::new(Mutex::new(Vec::new())),
    }
}

impl World {
    async fn run(&self, options: SetupOptions) -> Summary {
        let steps = self.steps.clone();
        steps.lock().unwrap().clear();
        let progress: Progress =
            Arc::new(move |step: &Step| steps.lock().unwrap().push(step.clone()));
        setup(&self.home, &options, progress).await
    }

    #[cfg(target_os = "linux")]
    fn lines(&self) -> String {
        self.steps
            .lock()
            .unwrap()
            .iter()
            .map(step_line)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[cfg(target_os = "linux")]
    fn remote(&self, path: &str) -> PathBuf {
        self.host.home.join(path)
    }
}

fn options() -> SetupOptions {
    SetupOptions {
        target: "box".into(),
        public_origin: Some("https://box.example.ts.net".into()),
        home_origin: Some("https://home.example.ts.net".into()),
        no_probe: true,
        ..SetupOptions::default()
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_host_is_set_up_then_left_as_it_is() {
    let world = world();
    let summary = world.run(options()).await;
    assert!(summary.ok, "{}\n{}", summary.message, world.lines());
    assert_eq!(
        summary.origin.as_deref(),
        Some("https://box.example.ts.net")
    );
    // The binary, its symlink, the config, the unit.
    let current = std::fs::read_link(world.remote(".local/share/roamgate-node/bin")).unwrap();
    assert!(
        current.to_string_lossy().starts_with("versions/0.9.0-"),
        "{}",
        current.display()
    );
    assert_eq!(
        std::fs::read_to_string(world.remote(".config/roamgate-node/auth-token")).unwrap(),
        "secret\n"
    );
    let unit = std::fs::read_to_string(world.remote(".config/systemd/user/roamgate-node.service"))
        .unwrap();
    assert!(unit.contains(
        "--listen 127.0.0.1:8787 --home https://home.example.ts.net --public-origin https://box.example.ts.net"
    ));
    assert!(
        world
            .remote(".local/share/roamgate-node/roamgate-node")
            .is_file()
    );
    let log = std::fs::read_to_string(world.remote(".systemctl.log")).unwrap();
    assert!(log.contains("--user start roamgate-node.service"), "{log}");
    // The home: the profile's link, the settings' page.
    let profiles = world.state.profiles.lock().unwrap().clone();
    assert!(matches!(&profiles[0], ConnectionProfile::Ssh(ssh) if ssh.node));
    let page = world
        .state
        .pages
        .lock()
        .unwrap()
        .get("box")
        .cloned()
        .unwrap();
    assert_eq!(page.origin, "https://box.example.ts.net");
    assert!(page.managed);
    assert_eq!(page.port, Some(8787));

    // Again: nothing to change, nothing restarted.
    std::fs::remove_file(world.remote(".systemctl.log")).unwrap();
    let again = world.run(options()).await;
    assert!(again.ok, "{}\n{}", again.message, world.lines());
    assert!(
        again.changed.is_empty(),
        "{:?}\n{}",
        again.changed,
        world.lines()
    );
    let log = std::fs::read_to_string(world.remote(".systemctl.log")).unwrap_or_default();
    assert!(!log.contains("start"), "{log}");

    // A check run with another address: says what would change, changes
    // nothing.
    let check = world
        .run(SetupOptions {
            public_origin: Some("https://other.example.ts.net".into()),
            check: true,
            ..options()
        })
        .await;
    assert!(
        check
            .changed
            .iter()
            .any(|change| change.contains("rewrite")),
        "{:?}",
        check.changed
    );
    let unit_after =
        std::fs::read_to_string(world.remote(".config/systemd/user/roamgate-node.service"))
            .unwrap();
    assert_eq!(unit, unit_after);
    assert_eq!(
        world.state.pages.lock().unwrap().get("box").unwrap().origin,
        "https://box.example.ts.net"
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_setup_made_by_hand_is_recognised_and_its_address_moves_to_the_settings() {
    let world = world();
    // A node installed by hand: its binary, a unit with other comments.
    let first = world.run(options()).await;
    assert!(first.ok, "{}", world.lines());
    world.state.pages.lock().unwrap().clear();
    let unit_path = world.remote(".config/systemd/user/roamgate-node.service");
    let unit = std::fs::read_to_string(&unit_path).unwrap();
    std::fs::write(
        &unit_path,
        unit.replace("# Written by", "# Hand-made, then written by"),
    )
    .unwrap();
    std::fs::remove_file(world.remote(".systemctl.log")).unwrap();
    // Neither address given: the unit's are taken.
    let summary = world
        .run(SetupOptions {
            target: "box".into(),
            keep_binary: true,
            no_probe: true,
            ..SetupOptions::default()
        })
        .await;
    assert!(summary.ok, "{}\n{}", summary.message, world.lines());
    assert_eq!(
        summary.origin.as_deref(),
        Some("https://box.example.ts.net")
    );
    let lines = world.lines();
    assert!(lines.contains("its comments (no reload)"), "{lines}");
    let log = std::fs::read_to_string(world.remote(".systemctl.log")).unwrap_or_default();
    assert!(!log.contains("restart") && !log.contains(" start"), "{log}");
    let page = world
        .state
        .pages
        .lock()
        .unwrap()
        .get("box")
        .cloned()
        .unwrap();
    assert_eq!(page.home.as_deref(), Some("https://home.example.ts.net"));
    assert!(!page.managed, "a kept binary is not the updater's");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_failed_check_goes_back_to_the_previous_version() {
    let world = world();
    assert!(world.run(options()).await.ok, "{}", world.lines());
    let before = std::fs::read_link(world.remote(".local/share/roamgate-node/bin")).unwrap();
    // A new home build whose node does not report its page.
    write_executable(
        &world.home.executable,
        "#!/bin/sh\necho roamgate 0.9.0 # new\n",
    );
    *world.checks.page.lock().unwrap() = None;
    let summary = world.run(options()).await;
    assert!(!summary.ok);
    let lines = world.lines();
    assert!(lines.contains("rolled back to"), "{lines}");
    assert_eq!(
        std::fs::read_link(world.remote(".local/share/roamgate-node/bin")).unwrap(),
        before
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn removal_undoes_the_setup() {
    let world = world();
    assert!(world.run(options()).await.ok, "{}", world.lines());
    let remove = || SetupOptions {
        target: "box".into(),
        remove: true,
        ..SetupOptions::default()
    };
    let summary = world.run(remove()).await;
    assert!(summary.ok, "{}\n{}", summary.message, world.lines());
    assert!(
        !world
            .remote(".config/systemd/user/roamgate-node.service")
            .exists()
    );
    assert!(!world.remote(".local/share/roamgate-node/bin").exists());
    assert!(!world.remote(".config/roamgate-node/auth-token").exists());
    let profiles = world.state.profiles.lock().unwrap().clone();
    assert!(matches!(&profiles[0], ConnectionProfile::Ssh(ssh) if !ssh.node));
    assert!(world.state.pages.lock().unwrap().is_empty());
    // Again: nothing left to do.
    let again = world.run(remove()).await;
    assert!(again.ok && again.changed.is_empty(), "{:?}", again.changed);
}

#[tokio::test]
async fn windows_is_refused() {
    let world = world();
    world
        .state
        .profiles
        .lock()
        .unwrap()
        .push(ConnectionProfile::Ssh(SshConnectionProfile {
            remote_platform_windows: true,
            ..ssh_profile("win", false)
        }));
    let summary = world
        .run(SetupOptions {
            target: "win".into(),
            ..options()
        })
        .await;
    assert!(!summary.ok);
    assert!(summary.message.contains("Windows"), "{}", summary.message);

    // A host that turns out to be Windows.
    let dir = tempfile::tempdir().unwrap();
    let mut windows = LocalHost::new(dir.path());
    windows.canned = Some(Ran {
        code: 1,
        stdout: String::new(),
        stderr: "'sh' is not recognized as an internal or external command,\n".into(),
    });
    let windows: Arc<dyn Host> = Arc::new(windows);
    let home = Home {
        host: Arc::new(move |_| windows.clone()),
        ..world.home
    };
    let progress: Progress = Arc::new(|_: &Step| {});
    let summary = setup(&home, &options(), progress).await;
    assert!(!summary.ok);
    assert!(
        summary.message.contains("Windows host"),
        "{}",
        summary.message
    );
}

#[test]
fn a_target_names_a_profile_or_a_host() {
    let profiles = vec![
        ConnectionProfile::Ssh(ssh_profile("box", false)),
        ConnectionProfile::Local(LocalConnectionProfile {
            id: "desktop".into(),
            label: "desktop".into(),
            control_socket_path: "/run/h.sock".into(),
            client_socket_path: "/run/c.sock".into(),
            auto_connect: true,
        }),
    ];
    assert_eq!(resolve_profile(&profiles, "box").unwrap().0.id, "box");
    assert_eq!(
        resolve_profile(&profiles, "box.example.test").unwrap().0.id,
        "box"
    );
    assert!(
        resolve_profile(&profiles, "desktop")
            .unwrap_err()
            .contains("local")
    );
    let (new, exists) = resolve_profile(&profiles, "ada@Mac.lan").unwrap();
    assert!(!exists);
    assert_eq!(new.id, "mac.lan");
    assert_eq!(new.ssh_destination, "ada@Mac.lan");
    assert!(resolve_profile(&profiles, "-oProxyCommand=x").is_err());
}

#[test]
fn a_dev_build_is_named_by_its_commit() {
    assert_eq!(
        dev_version_name("0.8.15", Some("a8bcde55dc0123456789"), "ffff"),
        "a8bcde55dc"
    );
    assert_eq!(
        dev_version_name("0.8.15", None, "0123456789abcdef"),
        "0.8.15-0123456789"
    );
    assert_eq!(
        dev_version_name("0.8.15", Some("not a sha"), "0123456789abcdef"),
        "0.8.15-0123456789"
    );
}
