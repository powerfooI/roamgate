//! `roamgate setup node <profile or host>`: installs, starts and checks a
//! Roamgate node page on an SSH host, from the home (docs/DEPLOYMENT.md,
//! Node pages). The one recipe the CLI, the connection form
//! (`POST /api/node-setup`) and `roamgate update` run:
//!
//! 1. `profile`: the SSH profile (by id, else by destination; a new one
//!    for a host without one). Windows hosts are refused.
//! 2. `detect`: the host's system, architecture and what it has of a node.
//! 3. `binary`: the node binary as `versions/<name>` (the home's own
//!    executable for a host of the same platform, else the release of the
//!    home's version for the host's platform, or `--binary`), unless that
//!    version is installed already.
//! 4. `config`: the home's auth token and session secret, copied once.
//! 5. `address`: the node page's HTTPS origin (`--public-origin`,
//!    `tailscale serve`, or what is set up already).
//! 6. `service`: the launchd agent or systemd user unit, written, then
//!    loaded, reloaded (its text changed) or restarted (a new binary).
//! 7. `home`: `node: true` on the profile and the origin in the home's
//!    settings (`node_pages`).
//! 8. `check`: the page's `/healthz` on the host and at its origin, the
//!    node link and its page, the Claude sign-in; a failed check after a
//!    switch goes back to the previous version.
//!
//! Every step compares before it writes: a second run changes nothing.

pub mod cli;
pub mod host;
pub mod units;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use roamgate_base::node_pages::{DEFAULT_PORT, NodePage, normalize_origin};
use roamgate_connections::profiles::{ConnectionProfile, SshConnectionProfile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use self::host::{Detected, Host};
use self::units::{HostOs, InstalledUnit, UnitSpec};
use crate::BoxFuture;
use crate::update::{Ran, RunProcess};

/// What a run is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetupOptions {
    /// The connection profile's id, or an SSH destination.
    pub target: String,
    /// The node page's origin (`--public-origin`).
    pub public_origin: Option<String>,
    /// Set up `tailscale serve` on the host for the page (`--tailscale`).
    pub tailscale: bool,
    /// The home's origin the node is given (`--home-origin`).
    pub home_origin: Option<String>,
    /// A number, or its digits.
    #[serde(deserialize_with = "port_number")]
    pub port: Option<u16>,
    /// A node binary built for the host (`--binary`), and its web app
    /// (`--web`).
    pub binary: Option<PathBuf>,
    pub web: Option<PathBuf>,
    /// Keep the binary the host has (`--keep-binary`).
    pub keep_binary: bool,
    /// Change nothing: say what a run would do (`--check`).
    pub check: bool,
    /// Undo the setup (`--remove`).
    pub remove: bool,
    /// Skip the Claude sign-in probe (`--no-probe`).
    pub no_probe: bool,
}

fn port_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u16>, D::Error> {
    use serde::de::Error;
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => number
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0)
            .map(Some)
            .ok_or_else(|| D::Error::custom("port must be 1-65535")),
        Some(serde_json::Value::String(text)) => text
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .map(Some)
            .ok_or_else(|| D::Error::custom("port must be 1-65535")),
        Some(_) => Err(D::Error::custom("port must be a number")),
    }
}

/// A step's outcome, as each progress line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    /// Working on it.
    Run,
    /// Already as wanted.
    Ok,
    /// Changed (or, with `--check`, would change).
    Changed,
    /// Not needed or not possible here, said why.
    Skip,
    /// A warning: it goes on.
    Warn,
    /// Failed: the run stops.
    Fail,
}

/// A progress line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub step: String,
    pub state: StepState,
    pub detail: String,
}

/// Where the progress lines go.
pub type Progress = Arc<dyn Fn(&Step) + Send + Sync>;

/// The home's state a run reads and changes: its connection profiles and
/// its settings' node pages (the files, or the running server's).
pub trait HomeState: Send + Sync {
    fn profiles(&self) -> BoxFuture<Result<Vec<ConnectionProfile>, String>>;
    /// Saves a profile: a new one, or a change of the one with its id.
    fn put_profile(
        &self,
        profile: ConnectionProfile,
        existing: bool,
    ) -> BoxFuture<Result<(), String>>;
    fn node_pages(&self) -> BoxFuture<Result<BTreeMap<String, NodePage>, String>>;
    fn set_node_page(&self, id: String, page: Option<NodePage>) -> BoxFuture<Result<(), String>>;
    /// The node link's state of a running connection (a server's), as
    /// `connections.node_status` gives it.
    fn link_status(&self, _id: &str) -> Option<serde_json::Value> {
        None
    }
}

/// The checks that reach out from the home.
pub trait Checks: Send + Sync {
    /// The page's `/healthz` at its origin, from the home.
    fn origin_healthz(&self, origin: String) -> BoxFuture<Result<(), String>>;
    /// A node link to `destination`'s node: its version, and the page it
    /// reports (`node.page`: its origin when up).
    fn link(&self, destination: String) -> BoxFuture<Result<LinkCheck, String>>;
}

/// What a link check saw.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkCheck {
    pub version: String,
    pub addresses: Vec<String>,
    pub page_origin: Option<String>,
}

/// The SSH host of a destination.
pub type HostOf = Arc<dyn Fn(&str) -> Arc<dyn Host> + Send + Sync>;

/// The home's side of a run.
pub struct Home {
    /// The home's version: the node gets the same one.
    pub version: String,
    /// The home's executable, uploaded to a host of the same platform.
    pub executable: PathBuf,
    /// The update package platform of the home (`linux-x64`).
    pub platform: Option<String>,
    /// The web app beside the home's executable (a dev build's), uploaded
    /// with it.
    pub public_dir: Option<PathBuf>,
    /// The home's config directory: its auth-token and session-secret.json.
    pub config_dir: PathBuf,
    /// The update mirror (`ROAMGATE_UPDATE_BASE_URL`), normalised.
    pub update_base: String,
    /// curl and tar here.
    pub run_process: RunProcess,
    /// The tars of what is uploaded (their bytes).
    pub runner: roamgate_exec::process::ProcessRunner,
    pub state: Arc<dyn HomeState>,
    pub checks: Arc<dyn Checks>,
    /// The SSH host of a destination.
    pub host: HostOf,
    /// The home's origin when nothing else names one (a browser's request).
    pub request_origin: Option<String>,
}

/// What a run ends with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub ok: bool,
    pub connection_id: String,
    pub origin: Option<String>,
    pub version: Option<String>,
    /// What it changed (or would, with `--check`).
    pub changed: Vec<String>,
    pub message: String,
}

/// How many versions the host keeps besides the current and previous ones.
const KEEP_VERSIONS: usize = 3;
const QUICK: Duration = Duration::from_secs(30);
const UPLOAD: Duration = Duration::from_secs(600);
const CHECK: Duration = Duration::from_secs(90);

struct Run<'a> {
    home: &'a Home,
    options: &'a SetupOptions,
    progress: Progress,
    changed: Vec<String>,
}

/// A failure, already reported as its step's `fail` line.
struct Failed(String);

type Flow<T> = Result<T, Failed>;

impl Run<'_> {
    fn say(&self, step: &str, state: StepState, detail: impl Into<String>) {
        (self.progress)(&Step {
            step: step.to_owned(),
            state,
            detail: detail.into(),
        });
    }

    fn fail<T>(&self, step: &str, detail: impl Into<String>) -> Flow<T> {
        let detail = detail.into();
        self.say(step, StepState::Fail, detail.clone());
        Err(Failed(detail))
    }

    /// A change: said, and done unless `--check`.
    fn change(&mut self, step: &str, detail: impl Into<String>) -> bool {
        let detail = detail.into();
        let shown = if self.options.check {
            format!("would change: {detail}")
        } else {
            detail.clone()
        };
        self.say(step, StepState::Changed, shown);
        self.changed.push(format!("{step}: {detail}"));
        !self.options.check
    }

    async fn sh(
        &self,
        host: &dyn Host,
        step: &str,
        script: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Flow<Ran> {
        match host.run(script, stdin, timeout).await {
            Ok(ran) => Ok(ran),
            Err(error) => self.fail(step, format!("ssh {}: {error}", host.destination())),
        }
    }

    async fn sh_ok(
        &self,
        host: &dyn Host,
        step: &str,
        what: &str,
        script: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Flow<Ran> {
        let ran = self.sh(host, step, script, stdin, timeout).await?;
        if ran.code != 0 {
            return self.fail(
                step,
                format!(
                    "{what} failed on {}: {}",
                    host.destination(),
                    crate::update::run_failure(&ran, what, 800)
                ),
            );
        }
        Ok(ran)
    }
}

/// A connection id made of a destination (`user@mac.lan` gives
/// `mac.lan`).
pub fn id_for_destination(destination: &str) -> String {
    let host = destination
        .rsplit_once('@')
        .map_or(destination, |(_, host)| host);
    let mut id: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    id = id
        .trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_owned();
    id.truncate(64);
    if id.is_empty() { "node".into() } else { id }
}

/// The profile a target names: by id, else by SSH destination; a new SSH
/// profile for a destination none has. The bool says it exists.
pub fn resolve_profile(
    profiles: &[ConnectionProfile],
    target: &str,
) -> Result<(SshConnectionProfile, bool), String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("which connection profile or SSH host to set up".into());
    }
    let found = profiles
        .iter()
        .find(|profile| profile.id() == target)
        .or_else(|| {
            profiles.iter().find(|profile| {
                matches!(profile, ConnectionProfile::Ssh(ssh) if ssh.ssh_destination == target)
            })
        });
    match found {
        Some(ConnectionProfile::Local(local)) => Err(format!(
            "{} is a local connection: a node page runs on an SSH profile's host",
            local.id
        )),
        Some(ConnectionProfile::Ssh(ssh)) if ssh.remote_platform_windows => Err(format!(
            "{} is a Windows host: the node runs on macOS and Linux only",
            ssh.id
        )),
        Some(ConnectionProfile::Ssh(ssh)) => Ok((ssh.clone(), true)),
        None => {
            roamgate_exec::ssh::command::validate_ssh_destination(target)
                .map_err(|error| format!("{target}: no such profile, and {error}"))?;
            let mut id = id_for_destination(target);
            let base = id.clone();
            let mut n = 2;
            while profiles.iter().any(|profile| profile.id() == id) {
                id = format!("{base}-{n}");
                n += 1;
            }
            Ok((
                SshConnectionProfile {
                    id,
                    label: target.to_owned(),
                    ssh_destination: target.to_owned(),
                    remote_control_socket_path: String::new(),
                    remote_client_socket_path: String::new(),
                    auto_connect: true,
                    remote_platform_windows: false,
                    remote_herdr_path: None,
                    remote_session: None,
                    node: false,
                },
                false,
            ))
        }
    }
}

/// The version directory name of a non-release binary: its commit's
/// first 10 characters when a `.built-from` names it, else the version and
/// the start of the binary's digest.
pub fn dev_version_name(version: &str, built_from: Option<&str>, digest: &str) -> String {
    match built_from
        .map(str::trim)
        .filter(|sha| sha.len() >= 10 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        Some(sha) => sha[..10].to_ascii_lowercase(),
        None => format!("{version}-{}", &digest[..digest.len().min(10)]),
    }
}

fn read_built_from(dir: Option<&Path>) -> Option<String> {
    let text = std::fs::read_to_string(dir?.join(".built-from")).ok()?;
    let line = text.lines().next()?.trim().to_owned();
    (!line.is_empty()).then_some(line)
}

fn file_digest(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// The files a version is made of, staged as links in a directory a tar
/// reads (`-h`: the files themselves).
struct Staged {
    name: String,
    dir: tempfile::TempDir,
    /// Where it came from, for the progress line.
    from: String,
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    if target.is_dir() {
        Err(std::io::Error::other(
            "a node is installed from a POSIX home",
        ))
    } else {
        std::fs::copy(target, link).map(|_| ())
    }
}

fn stage(
    name: String,
    binary: &Path,
    web: Option<&Path>,
    built_from: Option<&str>,
    from: String,
) -> Result<Staged, String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let text = |error: std::io::Error| error.to_string();
    let binary =
        std::fs::canonicalize(binary).map_err(|error| format!("{}: {error}", binary.display()))?;
    link(&binary, &dir.path().join("roamgate")).map_err(text)?;
    let pi = binary.with_file_name("roamgate-pi");
    if pi.is_file() {
        link(&pi, &dir.path().join("roamgate-pi")).map_err(text)?;
    }
    if let Some(web) = web {
        let web =
            std::fs::canonicalize(web).map_err(|error| format!("{}: {error}", web.display()))?;
        link(&web, &dir.path().join("public")).map_err(text)?;
    }
    if let Some(sha) = built_from {
        std::fs::write(dir.path().join(".built-from"), format!("{sha}\n")).map_err(text)?;
    }
    Ok(Staged { name, dir, from })
}

impl Run<'_> {
    /// The tar of a staged version (through the home's tar, following the
    /// staging links).
    async fn tar_of(&self, dir: &Path, entries: &[&str]) -> Flow<Vec<u8>> {
        let mut argv = vec![
            "tar".to_owned(),
            "-h".into(),
            "-C".into(),
            dir.display().to_string(),
            "-cf".into(),
            "-".into(),
        ];
        argv.extend(entries.iter().map(|entry| (*entry).to_owned()));
        let command = roamgate_exec::process::Command::new(argv).timeout(UPLOAD);
        match self.home.runner.run(&command).await {
            Ok(output) if output.code == 0 => Ok(output.stdout),
            Ok(output) => self.fail(
                "binary",
                format!(
                    "tar exited {}: {}",
                    output.code,
                    output.stderr_text().trim()
                ),
            ),
            Err(error) => self.fail("binary", format!("tar: {error}")),
        }
    }

    /// The release of the home's version for `platform`, downloaded,
    /// checked against its manifest's sha256 and unpacked.
    async fn release(&self, platform: &str) -> Flow<Staged> {
        let version = &self.home.version;
        let Some(target) = crate::update::resolve_update_target_for(
            platform
                .trim_end_matches("-musl")
                .split('-')
                .next()
                .unwrap_or(""),
            platform.split('-').nth(1).unwrap_or(""),
            platform.ends_with("-musl"),
        ) else {
            return self.fail("binary", format!("no release package for {platform}"));
        };
        // The mirror's latest when it is this version, else the version's
        // own release (on the default mirror).
        let mut bases = vec![self.home.update_base.clone()];
        if self.home.update_base == crate::update::DEFAULT_UPDATE_BASE_URL {
            bases.insert(
                0,
                format!("{}/download/v{version}", crate::update::RELEASES_URL),
            );
        }
        let mut last = String::new();
        let mut chosen = None;
        for base in &bases {
            match crate::update::fetch_latest_update_manifest(base, &target, &self.home.run_process)
                .await
            {
                Ok(manifest) if &manifest.version == version => {
                    chosen = Some((base.clone(), manifest));
                    break;
                }
                Ok(manifest) => {
                    last = format!("{base} has roamgate {}, not {version}", manifest.version);
                }
                Err(error) => last = format!("{base}: {error}"),
            }
        }
        let Some((base, manifest)) = chosen else {
            return self.fail(
                "binary",
                format!(
                    "no release of roamgate {version} for {platform} ({last}): build one for it (`cargo xtask build {platform}`) and pass --binary, or keep the host's with --keep-binary"
                ),
            );
        };
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(error) => return self.fail("binary", error.to_string()),
        };
        let archive = dir.path().join(&target.archive_name);
        let mut argv = vec!["curl".to_owned()];
        argv.extend(roamgate_exec::install::curl_transport_args(&base));
        argv.extend([
            "-fsSL".into(),
            "-o".into(),
            archive.display().to_string(),
            format!("{base}/{}", target.archive_name),
        ]);
        self.say(
            "binary",
            StepState::Run,
            format!("downloading {}", target.archive_name),
        );
        match (self.home.run_process)(argv, UPLOAD).await {
            Ok(ran) if ran.code == 0 => {}
            Ok(ran) => {
                return self.fail(
                    "binary",
                    format!(
                        "download: {}",
                        crate::update::run_failure(&ran, "curl", 500)
                    ),
                );
            }
            Err(error) => return self.fail("binary", format!("download: {error}")),
        }
        match file_digest(&archive) {
            Ok(digest) if digest == manifest.sha256 => {}
            Ok(digest) => {
                return self.fail(
                    "binary",
                    format!(
                        "{} has sha256 {digest}, its manifest says {}",
                        target.archive_name, manifest.sha256
                    ),
                );
            }
            Err(error) => return self.fail("binary", error),
        }
        let argv = vec![
            "tar".to_owned(),
            "-xJf".into(),
            archive.display().to_string(),
            "-C".into(),
            dir.path().display().to_string(),
        ];
        match (self.home.run_process)(argv, UPLOAD).await {
            Ok(ran) if ran.code == 0 => {}
            Ok(ran) => {
                return self.fail(
                    "binary",
                    format!("unpack: {}", crate::update::run_failure(&ran, "tar", 500)),
                );
            }
            Err(error) => return self.fail("binary", format!("unpack: {error}")),
        }
        let package = dir.path().join(&target.package_dir);
        let staged = stage(
            version.clone(),
            &package.join(&target.binary),
            None,
            None,
            format!("the release {version} for {platform}"),
        );
        // The unpacked package lives as long as the staging.
        match staged {
            Ok(staged) => {
                let kept = staged.dir.path().join(".package");
                let _ = std::fs::rename(dir.keep(), &kept);
                Ok(staged)
            }
            Err(error) => self.fail("binary", error),
        }
    }

    /// The binary this run installs, staged; None to keep the host's.
    async fn wanted_binary(&self, detected: &Detected, platform: &str) -> Flow<Option<Staged>> {
        let options = self.options;
        if options.keep_binary {
            if detected.installed_version.is_none() {
                return self.fail(
                    "binary",
                    format!(
                        "--keep-binary, but {} has no node binary that runs",
                        self.home_host_name()
                    ),
                );
            }
            return Ok(None);
        }
        if let Some(binary) = &options.binary {
            let built_from = read_built_from(options.web.as_deref())
                .or_else(|| read_built_from(binary.parent()));
            let digest = match file_digest(binary) {
                Ok(digest) => digest,
                Err(error) => return self.fail("binary", error),
            };
            let name = dev_version_name(&self.home.version, built_from.as_deref(), &digest);
            return match stage(
                name,
                binary,
                options.web.as_deref(),
                built_from.as_deref(),
                format!("{}", binary.display()),
            ) {
                Ok(staged) => Ok(Some(staged)),
                Err(error) => self.fail("binary", error),
            };
        }
        if self.home.platform.as_deref() == Some(platform) {
            let executable = &self.home.executable;
            let public = self.home.public_dir.as_deref().filter(|dir| dir.is_dir());
            let built_from =
                read_built_from(public).or_else(|| read_built_from(executable.parent()));
            let digest = match file_digest(executable) {
                Ok(digest) => digest,
                Err(error) => return self.fail("binary", error),
            };
            let name = dev_version_name(&self.home.version, built_from.as_deref(), &digest);
            return match stage(
                name,
                executable,
                public,
                built_from.as_deref(),
                format!("this home's executable ({platform})"),
            ) {
                Ok(staged) => Ok(Some(staged)),
                Err(error) => self.fail("binary", error),
            };
        }
        // Another platform: the release's (downloaded only when it is not
        // in place already).
        if detected.current.as_deref() == Some(self.home.version.as_str()) {
            return Ok(Some(Staged {
                name: self.home.version.clone(),
                dir: tempfile::tempdir().map_err(|error| Failed(error.to_string()))?,
                from: "in place".into(),
            }));
        }
        if self.options.check {
            return Ok(Some(Staged {
                name: self.home.version.clone(),
                dir: tempfile::tempdir().map_err(|error| Failed(error.to_string()))?,
                from: format!("the release {} for {platform}", self.home.version),
            }));
        }
        self.release(platform).await.map(Some)
    }

    fn home_host_name(&self) -> &str {
        &self.options.target
    }
}

fn origin_option(value: Option<&str>, what: &str) -> Result<Option<String>, String> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(raw) => normalize_origin(raw).map(Some).ok_or_else(|| {
            format!("{what} {raw}: an http(s) origin is needed (scheme and host, no path)")
        }),
    }
}

/// Runs the setup (or `--remove`, or `--check`).
pub async fn setup(home: &Home, options: &SetupOptions, progress: Progress) -> Summary {
    let mut run = Run {
        home,
        options,
        progress,
        changed: Vec::new(),
    };
    let mut summary = Summary::default();
    let result = if options.remove {
        remove(&mut run, &mut summary).await
    } else {
        install(&mut run, &mut summary).await
    };
    summary.changed = std::mem::take(&mut run.changed);
    match result {
        Ok(message) => {
            summary.ok = true;
            summary.message = message;
        }
        Err(Failed(message)) => {
            summary.ok = false;
            summary.message = message;
        }
    }
    summary
}

async fn profile_step(run: &Run<'_>) -> Flow<(SshConnectionProfile, bool)> {
    run.say(
        "profile",
        StepState::Run,
        format!("looking up {}", run.options.target),
    );
    let profiles = match run.home.state.profiles().await {
        Ok(profiles) => profiles,
        Err(error) => return run.fail("profile", format!("the connection profiles: {error}")),
    };
    match resolve_profile(&profiles, &run.options.target) {
        Ok(found) => Ok(found),
        Err(error) => run.fail("profile", error),
    }
}

async fn detect_step(run: &Run<'_>, host: &dyn Host) -> Flow<Detected> {
    run.say(
        "detect",
        StepState::Run,
        format!("asking {} what it runs", host.destination()),
    );
    let ran = run
        .sh(host, "detect", host::detect_script(), None, QUICK)
        .await?;
    if ran.code != 0 {
        if host::looks_like_windows(&ran) {
            return run.fail(
                "detect",
                format!(
                    "{} is a Windows host: the node runs on macOS and Linux only",
                    host.destination()
                ),
            );
        }
        return run.fail(
            "detect",
            format!(
                "{} did not answer: {}",
                host.destination(),
                crate::update::run_failure(&ran, "ssh", 500)
            ),
        );
    }
    let detected = host::parse_detected(&ran.stdout);
    let lower = detected.os_name.to_ascii_lowercase();
    if lower.contains("mingw")
        || lower.contains("msys")
        || lower.contains("cygwin")
        || lower.contains("windows")
    {
        return run.fail(
            "detect",
            format!(
                "{} is a Windows host: the node runs on macOS and Linux only",
                host.destination()
            ),
        );
    }
    if detected.os.is_none() {
        return run.fail(
            "detect",
            format!(
                "{} runs {}: the node runs on macOS and Linux only",
                host.destination(),
                detected.os_name
            ),
        );
    }
    if detected.arch.is_none() {
        return run.fail(
            "detect",
            format!(
                "{} is {}: the node is built for arm64 and x86_64",
                host.destination(),
                detected.arch_name
            ),
        );
    }
    if !detected.curl {
        return run.fail(
            "detect",
            format!("{} has no curl, which the checks need", host.destination()),
        );
    }
    let platform = detected.platform().unwrap_or_default();
    let installed = match (&detected.current, &detected.installed_version) {
        (Some(current), Some(version)) => format!("{version} ({current})"),
        (Some(current), None) => format!("{current}, which does not run"),
        _ => "no node".into(),
    };
    run.say(
        "detect",
        StepState::Ok,
        format!(
            "{platform}, HOME {}, {installed}{}",
            detected.home,
            if detected.loaded { ", running" } else { "" }
        ),
    );
    Ok(detected)
}

async fn install(run: &mut Run<'_>, summary: &mut Summary) -> Flow<String> {
    let (mut profile, exists) = profile_step(run).await?;
    summary.connection_id = profile.id.clone();
    run.say(
        "profile",
        StepState::Ok,
        if exists {
            format!("{} ({})", profile.id, profile.ssh_destination)
        } else {
            format!(
                "a new SSH profile {} for {}",
                profile.id, profile.ssh_destination
            )
        },
    );
    let host = (run.home.host)(&profile.ssh_destination);
    let detected = detect_step(run, host.as_ref()).await?;
    let os = detected.os.expect("detected");
    let platform = detected.platform().expect("detected");
    let pages = match run.home.state.node_pages().await {
        Ok(pages) => pages,
        Err(error) => return run.fail("home", format!("the settings: {error}")),
    };
    let entry = pages.get(&profile.id).cloned();
    let installed_unit: InstalledUnit = detected
        .unit
        .as_deref()
        .map(units::read_unit)
        .unwrap_or_default();

    // The page's port and the two origins.
    let port = run
        .options
        .port
        .or(entry.as_ref().and_then(|entry| entry.port))
        .or(installed_unit.port)
        .unwrap_or(DEFAULT_PORT);
    let home_origin = match origin_option(run.options.home_origin.as_deref(), "--home-origin") {
        Ok(value) => value,
        Err(error) => return run.fail("address", error),
    }
    .or_else(|| entry.as_ref().and_then(|entry| entry.home.clone()))
    .or_else(|| installed_unit.home.as_deref().and_then(normalize_origin))
    .or_else(|| {
        run.home
            .request_origin
            .as_deref()
            .and_then(normalize_origin)
    });
    let Some(home_origin) = home_origin else {
        return run.fail(
            "address",
            "pass --home-origin with the address browsers open this home at (https://...)",
        );
    };
    let given = match origin_option(run.options.public_origin.as_deref(), "--public-origin") {
        Ok(value) => value,
        Err(error) => return run.fail("address", error),
    };
    let serving = detected.tailscale_origin_for(port);
    let mut tailscale_set_up = entry.as_ref().is_some_and(|entry| entry.tailscale);
    let public_origin = if let Some(origin) = given {
        origin
    } else if run.options.tailscale {
        let (Some(tailscale), Some(dns)) = (&detected.tailscale, &detected.tailscale_dns) else {
            return run.fail(
                "address",
                format!(
                    "--tailscale, but {} has no Tailscale signed in",
                    host.destination()
                ),
            );
        };
        let origin = format!("https://{dns}");
        if serving.as_deref() == Some(origin.as_str()) {
            run.say(
                "address",
                StepState::Ok,
                format!("tailscale serve gives {origin} to port {port}"),
            );
        } else if run.change(
            "address",
            format!("tailscale serve {origin} -> 127.0.0.1:{port}"),
        ) {
            run.sh_ok(
                host.as_ref(),
                "address",
                "tailscale serve",
                host::tailscale_serve_script(tailscale, port),
                None,
                QUICK,
            )
            .await?;
        }
        tailscale_set_up = true;
        origin
    } else if let Some(origin) = entry
        .as_ref()
        .map(|entry| entry.origin.clone())
        .or_else(|| {
            installed_unit
                .public_origin
                .as_deref()
                .and_then(normalize_origin)
        })
        .or(serving.clone())
    {
        origin
    } else if detected.tailscale_dns.is_some() {
        return run.fail(
            "address",
            format!(
                "the node page needs an HTTPS address: pass --tailscale to serve it as https://{} with tailscale serve, or --public-origin <url> for one you set up",
                detected.tailscale_dns.clone().unwrap_or_default()
            ),
        );
    } else {
        return run.fail(
            "address",
            "the node page needs an HTTPS address: pass --public-origin <url> (a reverse proxy to the host's 127.0.0.1 port)",
        );
    };
    if public_origin == home_origin {
        return run.fail("address", "the node page's address must not be the home's");
    }
    run.say(
        "address",
        StepState::Ok,
        format!("{public_origin} (home {home_origin}, port {port})"),
    );
    summary.origin = Some(public_origin.clone());

    // The binary.
    let staged = run.wanted_binary(&detected, &platform).await?;
    let mut switch_to: Option<String> = None;
    match &staged {
        None => {
            run.say(
                "binary",
                StepState::Ok,
                format!(
                    "keeping {} ({})",
                    detected.current.clone().unwrap_or_default(),
                    detected.installed_version.clone().unwrap_or_default()
                ),
            );
            summary.version = detected.installed_version.clone();
        }
        Some(staged)
            if detected.current.as_deref() == Some(staged.name.as_str())
                && detected.installed_version.is_some() =>
        {
            run.say(
                "binary",
                StepState::Ok,
                format!("{} is in place", staged.name),
            );
            summary.version = detected.installed_version.clone();
        }
        Some(staged) => {
            if !host::valid_version_name(&staged.name) {
                return run.fail("binary", format!("bad version name {}", staged.name));
            }
            if run.change(
                "binary",
                format!("install {} from {}", staged.name, staged.from),
            ) {
                let mut entries = vec!["roamgate"];
                for optional in ["roamgate-pi", "public", ".built-from"] {
                    if staged.dir.path().join(optional).exists() {
                        entries.push(optional);
                    }
                }
                let tar = run.tar_of(staged.dir.path(), &entries).await?;
                run.say(
                    "binary",
                    StepState::Run,
                    format!("uploading {} ({} MB)", staged.name, tar.len() / 1_000_000),
                );
                run.sh_ok(
                    host.as_ref(),
                    "binary",
                    "the install",
                    host::install_script(&staged.name),
                    Some(tar),
                    UPLOAD,
                )
                .await?;
            }
            switch_to = Some(staged.name.clone());
            summary.version = Some(staged.name.clone());
        }
    }

    // The node's config: the home's secrets, once.
    if detected.config_seeded {
        run.say(
            "config",
            StepState::Ok,
            "the node has its auth token and session secret",
        );
    } else {
        let names: Vec<&str> = ["auth-token", "session-secret.json"]
            .into_iter()
            .filter(|name| run.home.config_dir.join(name).is_file())
            .collect();
        if names.is_empty() {
            run.say(
                "config",
                StepState::Warn,
                format!("no auth-token or session-secret.json in {}: the node page asks its own sign-in", run.home.config_dir.display()),
            );
        } else if run.change(
            "config",
            format!("copy {} from the home", names.join(" and ")),
        ) {
            let tar = run.tar_of(&run.home.config_dir, &names).await?;
            run.sh_ok(
                host.as_ref(),
                "config",
                "the config copy",
                host::seed_config_script(),
                Some(tar),
                QUICK,
            )
            .await?;
        }
    }

    // The helper.
    if !run.options.check {
        let ran = run
            .sh_ok(
                host.as_ref(),
                "service",
                "the helper",
                host::helper_script(),
                Some(units::HELPER.as_bytes().to_vec()),
                QUICK,
            )
            .await?;
        if ran.stdout.trim() == "changed" {
            run.changed.push("service: the roamgate-node helper".into());
        }
    }

    // The unit.
    let spec = UnitSpec {
        home_dir: detected.home.clone(),
        port,
        home: home_origin.clone(),
        public_origin: public_origin.clone(),
    };
    let text = os.unit(&spec);
    let unit_path = os.unit_path();
    let mut reload = false;
    match &detected.unit {
        Some(current) if *current == text => {
            run.say(
                "service",
                StepState::Ok,
                format!("~/{unit_path} is as wanted"),
            );
        }
        Some(current) if units::loaded_part(os, current) == units::loaded_part(os, &text) => {
            // Its comments only: rewritten, no reload.
            if run.change(
                "service",
                format!("~/{unit_path}: its comments (no reload)"),
            ) {
                run.sh_ok(
                    host.as_ref(),
                    "service",
                    "the unit",
                    host::write_unit_script(os),
                    Some(text.into_bytes()),
                    QUICK,
                )
                .await?;
            }
        }
        current => {
            reload = true;
            let what = if current.is_some() {
                "rewrite"
            } else {
                "write"
            };
            if run.change("service", format!("{what} ~/{unit_path}")) {
                run.sh_ok(
                    host.as_ref(),
                    "service",
                    "the unit",
                    host::write_unit_script(os),
                    Some(text.into_bytes()),
                    QUICK,
                )
                .await?;
            }
        }
    }
    if os == HostOs::Linux {
        if !detected.systemd {
            return run.fail("service", format!("{} has no systemctl: start `~/.local/share/roamgate-node/bin/roamgate node --listen 127.0.0.1:{port} ...` another way", host.destination()));
        }
        if detected.linger == Some(false) {
            run.say(
                "service",
                StepState::Warn,
                "lingering is off: the node stops when its user logs out (`loginctl enable-linger` keeps it)",
            );
        }
    }

    // The switch, then the service.
    let mut before: Option<String> = None;
    if let Some(name) = &switch_to
        && !run.options.check
    {
        let ran = run
            .sh_ok(
                host.as_ref(),
                "binary",
                "the switch",
                host::switch_script(name),
                None,
                QUICK,
            )
            .await?;
        before = Some(ran.stdout.trim().to_owned()).filter(|before| !before.is_empty());
        run.say(
            "binary",
            StepState::Changed,
            format!(
                "bin -> versions/{name} (was {})",
                before.clone().unwrap_or_else(|| "none".into())
            ),
        );
        if let Ok(ran) = host
            .run(host::prune_script(KEEP_VERSIONS), None, QUICK)
            .await
        {
            let pruned: Vec<&str> = ran.stdout.lines().filter(|line| !line.is_empty()).collect();
            if !pruned.is_empty() {
                run.say(
                    "binary",
                    StepState::Ok,
                    format!("pruned {}", pruned.join(", ")),
                );
            }
        }
    }
    let restart = switch_to.is_some();
    if !detected.loaded || reload || restart {
        let action = if !detected.loaded {
            "start the service"
        } else if reload {
            "reload the service (its unit changed)"
        } else {
            "restart the service (a new binary)"
        };
        if run.change("service", action) {
            run.sh_ok(
                host.as_ref(),
                "service",
                "the service",
                host::load_script(os, reload, restart),
                None,
                QUICK,
            )
            .await?;
        }
    } else {
        run.say("service", StepState::Ok, "running");
    }

    // The home: the profile's node link and the page in the settings.
    if !profile.node || !exists {
        let what = if exists {
            format!("turn the node link on for {}", profile.id)
        } else {
            format!("add the SSH profile {} with its node link on", profile.id)
        };
        if run.change("home", what) {
            profile.node = true;
            if let Err(error) = run
                .home
                .state
                .put_profile(ConnectionProfile::Ssh(profile.clone()), exists)
                .await
            {
                return run.fail("home", format!("the profile: {error}"));
            }
        }
    } else {
        run.say(
            "home",
            StepState::Ok,
            format!("{} has its node link on", profile.id),
        );
    }
    let page = NodePage {
        origin: public_origin.clone(),
        managed: !run.options.keep_binary || entry.as_ref().is_some_and(|entry| entry.managed),
        platform: Some(platform.clone()),
        port: Some(port),
        tailscale: tailscale_set_up,
        home: Some(home_origin.clone()),
    };
    if entry.as_ref() == Some(&page) {
        run.say(
            "home",
            StepState::Ok,
            format!("the settings name {public_origin}"),
        );
    } else if run.change(
        "home",
        format!("the settings' node page of {}: {public_origin}", profile.id),
    ) && let Err(error) = run
        .home
        .state
        .set_node_page(profile.id.clone(), Some(page))
        .await
    {
        return run.fail("home", format!("the settings: {error}"));
    }

    if run.options.check && !detected.loaded {
        run.say(
            "check",
            StepState::Skip,
            "the service does not run yet: nothing to check",
        );
        return Ok(format!(
            "{} would change {} thing(s)",
            profile.id,
            run.changed.len()
        ));
    }
    if run.options.check {
        let checked = checks(run, host.as_ref(), &detected, port, &public_origin, None).await;
        return match checked {
            Ok(()) if run.changed.is_empty() => {
                Ok(format!("{} is set up: nothing to change", profile.id))
            }
            Ok(()) => Ok(format!(
                "{} would change {} thing(s)",
                profile.id,
                run.changed.len()
            )),
            Err(Failed(message)) if run.changed.is_empty() => Err(Failed(message)),
            Err(Failed(_)) => Ok(format!(
                "{} would change {} thing(s); checks fail until it does",
                profile.id,
                run.changed.len()
            )),
        };
    }
    match checks(
        run,
        host.as_ref(),
        &detected,
        port,
        &public_origin,
        Some(os),
    )
    .await
    {
        Ok(()) => Ok(format!(
            "{}'s node page is up at {public_origin}",
            profile.id
        )),
        Err(Failed(message)) => {
            if let (Some(name), Some(previous)) = (&switch_to, &before)
                && previous != name
            {
                rollback(run, host.as_ref(), os, previous, name, port).await;
            }
            Err(Failed(message))
        }
    }
}

async fn rollback(
    run: &Run<'_>,
    host: &dyn Host,
    os: HostOs,
    previous: &str,
    failed: &str,
    port: u16,
) {
    run.say(
        "rollback",
        StepState::Run,
        format!("back to {previous} ({failed} failed its checks)"),
    );
    let script = format!(
        "{}\necho {} > \"$HOME/{}/failed\"\n{}",
        host::switch_script(previous),
        roamgate_exec::quote::shell_quote(failed),
        units::ROOT,
        host::restart_script(os)
    );
    match host.run(script, None, QUICK).await {
        Ok(ran) if ran.code == 0 => {}
        Ok(ran) => {
            run.say(
                "rollback",
                StepState::Fail,
                crate::update::run_failure(&ran, "the rollback", 500),
            );
            return;
        }
        Err(error) => {
            run.say("rollback", StepState::Fail, error);
            return;
        }
    }
    match host.run(host::healthz_script(port), None, CHECK).await {
        Ok(ran) if ran.code == 0 => {
            run.say("rollback", StepState::Changed, format!("rolled back to {previous}: its /healthz answers"));
        }
        _ => run.say(
            "rollback",
            StepState::Fail,
            format!("rolled back to {previous}, and it does not answer either: the setup is not what broke it"),
        ),
    }
}

/// The checks: on the host, at the origin, over the link, and Claude's
/// sign-in.
async fn checks(
    run: &Run<'_>,
    host: &dyn Host,
    detected: &Detected,
    port: u16,
    origin: &str,
    os: Option<HostOs>,
) -> Flow<()> {
    let _ = os;
    run.say(
        "check",
        StepState::Run,
        format!("http://127.0.0.1:{port}/healthz on {}", host.destination()),
    );
    let ran = run
        .sh(host, "check", host::healthz_script(port), None, CHECK)
        .await?;
    if ran.code != 0 || ran.stdout.trim() != "Ok" {
        return run.fail("check", crate::update::run_failure(&ran, "healthz", 1500));
    }
    run.say(
        "check",
        StepState::Ok,
        format!(
            "the node page answers on {}'s port {port}",
            host.destination()
        ),
    );
    match run.home.checks.origin_healthz(origin.to_owned()).await {
        Ok(()) => run.say(
            "check",
            StepState::Ok,
            format!("{origin}/healthz answers from the home"),
        ),
        Err(error) => {
            // A home on another network path (its own tailnet node, say)
            // may not reach the page: the browsers that use it are on the
            // host, which must.
            let script = format!(
                "curl -s -m 5 {}",
                roamgate_exec::quote::shell_quote(&format!("{origin}/healthz"))
            );
            match host.run(script, None, QUICK).await {
                Ok(ran) if ran.code == 0 && ran.stdout.trim() == "Ok" => run.say(
                    "check",
                    StepState::Warn,
                    format!(
                        "{origin}/healthz answers from {}, not from the home ({error})",
                        host.destination()
                    ),
                ),
                _ => {
                    return run.fail(
                        "check",
                        format!(
                            "{origin}/healthz answers neither from the home ({error}) nor from {}",
                            host.destination()
                        ),
                    );
                }
            }
        }
    }
    match run.home.checks.link(host.destination().to_owned()).await {
        Ok(link) => {
            run.say(
                "check",
                StepState::Ok,
                format!("the node link is up (node {})", link.version),
            );
            match link.page_origin {
                Some(page) if page == origin => run.say(
                    "check",
                    StepState::Ok,
                    format!(
                        "a browser on {} ({}) is sent to {origin}",
                        host.destination(),
                        if link.addresses.is_empty() {
                            "no address".to_owned()
                        } else {
                            link.addresses.join(", ")
                        }
                    ),
                ),
                Some(other) => {
                    return run.fail(
                        "check",
                        format!("the node says its page is {other}, not {origin}"),
                    );
                }
                None => {
                    return run.fail(
                        "check",
                        format!("the node does not report its page (its page.json, or {origin}/healthz from the host)"),
                    );
                }
            }
        }
        Err(error) => return run.fail("check", format!("the node link: {error}")),
    }
    if let Some(status) = run.home.state.link_status(&run.options.target) {
        let state = status
            .get("state")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        run.say(
            "check",
            StepState::Ok,
            format!("the running connection's node link: {state}"),
        );
    }
    if run.options.no_probe || run.options.check && detected.current.is_none() {
        run.say("check", StepState::Skip, "the Claude sign-in probe");
        return Ok(());
    }
    let ran = run
        .sh(host, "check", host::claude_probe_script(20), None, CHECK)
        .await?;
    let out = ran.stdout.trim();
    if out == "no-claude" {
        run.say(
            "check",
            StepState::Skip,
            format!("no claude on {}'s login PATH", host.destination()),
        );
    } else if ran.code == 0 && out.contains("\"loggedIn\": true")
        || out.contains("\"loggedIn\":true")
    {
        run.say(
            "check",
            StepState::Ok,
            "Claude starts signed in on the host",
        );
    } else {
        return run.fail(
            "check",
            format!(
                "claude auth status on {} (exit {}): {}",
                host.destination(),
                ran.code,
                out.chars().take(600).collect::<String>()
            ),
        );
    }
    Ok(())
}

async fn remove(run: &mut Run<'_>, summary: &mut Summary) -> Flow<String> {
    let (mut profile, exists) = profile_step(run).await?;
    if !exists {
        return run.fail(
            "profile",
            format!("no connection profile for {}", run.options.target),
        );
    }
    summary.connection_id = profile.id.clone();
    run.say(
        "profile",
        StepState::Ok,
        format!("{} ({})", profile.id, profile.ssh_destination),
    );
    let host = (run.home.host)(&profile.ssh_destination);
    let detected = detect_step(run, host.as_ref()).await?;
    let os = detected.os.expect("detected");
    let pages = match run.home.state.node_pages().await {
        Ok(pages) => pages,
        Err(error) => return run.fail("home", format!("the settings: {error}")),
    };
    let entry = pages.get(&profile.id).cloned();
    if detected.unit.is_some() || detected.loaded {
        if run.change("service", format!("stop and delete ~/{}", os.unit_path())) {
            run.sh_ok(
                host.as_ref(),
                "service",
                "the removal",
                host::unload_script(os),
                None,
                QUICK,
            )
            .await?;
        }
    } else {
        run.say("service", StepState::Ok, "no service");
    }
    if let (Some(entry), Some(tailscale)) = (&entry, &detected.tailscale)
        && entry.tailscale
        && run.change("address", "turn tailscale serve off")
        && let Ok(ran) = host
            .run(host::tailscale_off_script(tailscale), None, QUICK)
            .await
        && ran.code != 0
    {
        run.say(
            "address",
            StepState::Warn,
            crate::update::run_failure(&ran, "tailscale serve off", 300),
        );
    }
    if detected.current.is_some() || detected.config_seeded {
        if run.change(
            "binary",
            "delete the versions, bin and the secrets copied from the home (the node's data stays)",
        ) {
            run.sh_ok(
                host.as_ref(),
                "binary",
                "the uninstall",
                host::uninstall_script(),
                None,
                QUICK,
            )
            .await?;
        }
    } else {
        run.say("binary", StepState::Ok, "nothing installed");
    }
    if profile.node && run.change("home", format!("turn the node link off for {}", profile.id)) {
        profile.node = false;
        if let Err(error) = run
            .home
            .state
            .put_profile(ConnectionProfile::Ssh(profile.clone()), true)
            .await
        {
            return run.fail("home", format!("the profile: {error}"));
        }
    }
    if entry.is_some()
        && run.change(
            "home",
            format!("drop {}'s node page from the settings", profile.id),
        )
        && let Err(error) = run.home.state.set_node_page(profile.id.clone(), None).await
    {
        return run.fail("home", format!("the settings: {error}"));
    }
    Ok(if run.changed.is_empty() {
        format!("{} has no node page", profile.id)
    } else if run.options.check {
        format!("{} would change {} thing(s)", profile.id, run.changed.len())
    } else {
        format!("{}'s node page is removed", profile.id)
    })
}

/// A progress line for a terminal.
pub fn step_line(step: &Step) -> String {
    let mark = match step.state {
        StepState::Run => "..",
        StepState::Ok => "ok",
        StepState::Changed => "->",
        StepState::Skip => "--",
        StepState::Warn => "!!",
        StepState::Fail => "XX",
    };
    format!("{mark} {:<8} {}", step.step, step.detail)
}

#[cfg(test)]
mod tests;
