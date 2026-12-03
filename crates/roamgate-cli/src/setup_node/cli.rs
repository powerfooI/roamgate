//! `roamgate setup node ...`: the flags, the home's files as the flow's
//! state when no server runs, the server's `POST /api/node-setup` when one
//! does (it holds settings.json and connections.json), and the real checks.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use roamgate_base::env::{Env, roamgate_env};
use roamgate_base::node_pages::{self, NodePage};
use roamgate_connections::profiles::{
    CONNECTION_PROFILE_FILE_VERSION, ConnectionProfile, PersistedConnectionRegistry,
};

use super::host::SshHost;
use super::{Checks, Home, HomeState, LinkCheck, Progress, SetupOptions, Step, Summary};
use crate::BoxFuture;
use crate::archive::Output;
use crate::args::{Failure, Opt, parse_command_args};
use crate::commands::CliRuntime;
use crate::service_context::{
    connection_profile_store, generated_token_path, probe_listener, probe_url, read_service_access,
    read_service_setup,
};

/// The flags.
pub const OPTIONS: &[Opt] = &[
    Opt::string("public-origin"),
    Opt::flag("tailscale"),
    Opt::string("home-origin"),
    Opt::string("port"),
    Opt::string("binary"),
    Opt::string("web"),
    Opt::flag("keep-binary"),
    Opt::flag("check"),
    Opt::flag("remove"),
    Opt::flag("no-probe"),
    Opt::flag("json"),
];

/// The options of `roamgate setup node <args>` (after `node`).
pub fn parse_options(args: &[String]) -> Result<(SetupOptions, bool), Failure> {
    let parsed = parse_command_args(args, OPTIONS, 1)?;
    let Some(target) = parsed.positionals.first().cloned() else {
        return Err(Failure::Usage(
            "which SSH connection profile or host to set up: roamgate setup node <profile or host>"
                .into(),
        ));
    };
    let port = match parsed.string("port") {
        None => None,
        Some(text) => Some(
            text.parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or_else(|| Failure::Usage(format!("--port {text}: a port is needed")))?,
        ),
    };
    let options = SetupOptions {
        target,
        public_origin: parsed.text("public-origin"),
        tailscale: parsed.flag("tailscale"),
        home_origin: parsed.text("home-origin"),
        port,
        binary: parsed.text("binary").map(PathBuf::from),
        web: parsed.text("web").map(PathBuf::from),
        keep_binary: parsed.flag("keep-binary"),
        check: parsed.flag("check"),
        remove: parsed.flag("remove"),
        no_probe: parsed.flag("no-probe"),
    };
    if options.keep_binary && options.binary.is_some() {
        return Err(Failure::Usage(
            "--keep-binary and --binary exclude each other".into(),
        ));
    }
    if options.tailscale && options.public_origin.is_some() {
        return Err(Failure::Usage(
            "--tailscale and --public-origin exclude each other".into(),
        ));
    }
    if options.web.is_some() && options.binary.is_none() {
        return Err(Failure::Usage("--web goes with --binary".into()));
    }
    Ok((options, parsed.flag("json")))
}

/// The home's files: connections.json and settings.json, written here when
/// no server holds them.
pub struct FileState {
    pub connections: roamgate_connections::profiles::ConnectionProfileStore,
    pub settings: Arc<roamgate_base::settings::SettingsStore>,
}

impl HomeState for FileState {
    fn profiles(&self) -> BoxFuture<Result<Vec<ConnectionProfile>, String>> {
        let loaded = self.connections.load();
        Box::pin(async move {
            Ok(loaded?
                .map(|registry| registry.profiles)
                .unwrap_or_default())
        })
    }

    fn put_profile(
        &self,
        profile: ConnectionProfile,
        existing: bool,
    ) -> BoxFuture<Result<(), String>> {
        let result = (|| {
            let mut registry = self
                .connections
                .load()?
                .unwrap_or(PersistedConnectionRegistry {
                    version: CONNECTION_PROFILE_FILE_VERSION,
                    default_connection_id: profile.id().to_owned(),
                    profiles: Vec::new(),
                });
            if existing {
                let slot = registry
                    .profiles
                    .iter_mut()
                    .find(|slot| slot.id() == profile.id())
                    .ok_or_else(|| format!("no profile {}", profile.id()))?;
                *slot = profile;
            } else {
                registry.profiles.push(profile);
            }
            registry.version = CONNECTION_PROFILE_FILE_VERSION;
            self.connections.save(&registry)
        })();
        Box::pin(async move { result })
    }

    fn node_pages(&self) -> BoxFuture<Result<BTreeMap<String, NodePage>, String>> {
        let settings = self.settings.clone();
        Box::pin(async move {
            let read = settings.read().await;
            Ok(node_pages::parse(read.get(node_pages::SECTION)))
        })
    }

    fn set_node_page(&self, id: String, page: Option<NodePage>) -> BoxFuture<Result<(), String>> {
        let settings = self.settings.clone();
        Box::pin(async move {
            settings
                .update(|current| node_pages::with_page(current.as_map(), &id, page.as_ref()))
                .await
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    }
}

/// The checks from this machine: HTTPS to the origin, a node link over
/// SSH.
pub struct RealChecks {
    pub version: String,
}

/// `GET <origin>/healthz` answered `Ok`, within 20 s.
pub async fn origin_healthz(origin: &str, wait: Duration) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|error| error.to_string())?;
    let url = format!("{origin}/healthz");
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let error = match client.get(&url).send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                match response.text().await {
                    Ok(body) if status == 200 && body == "Ok" => return Ok(()),
                    Ok(body) => format!(
                        "HTTP {status}: {}",
                        body.chars().take(80).collect::<String>()
                    ),
                    Err(error) => error.to_string(),
                }
            }
            Err(error) => error.to_string(),
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(error);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// A node link to `destination`'s node, its page asked for (a while: the
/// page writes its page.json as it starts), then closed.
pub async fn link_check(destination: &str, version: &str) -> Result<LinkCheck, String> {
    use roamgate_connections::node_host::{DEFAULT_NODE_PATH, NodeLink, NodeStart};
    let clock: roamgate_base::clock::SharedClock = Arc::new(roamgate_base::clock::SystemClock);
    let link = NodeLink::start(NodeStart {
        destination: destination.to_owned(),
        path: DEFAULT_NODE_PATH.to_owned(),
        sessions: roamgate_exec::ssh::sessions::SshSessions::new(clock.clone()),
        runner: roamgate_exec::process::ProcessRunner::system(),
        program: None,
        clock,
        version: version.to_owned(),
    })
    .await?;
    let mut check = LinkCheck {
        version: link.identity().version.clone(),
        ..LinkCheck::default()
    };
    for attempt in 0..10 {
        match link.page(Duration::from_secs(3)).await {
            Ok(reply) => {
                check.addresses = reply.addresses;
                check.page_origin = reply.page.map(|page| page.public_origin);
                if check.page_origin.is_some() {
                    break;
                }
            }
            Err(error) if attempt == 9 => {
                link.stop().await;
                return Err(error);
            }
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    link.stop().await;
    Ok(check)
}

impl Checks for RealChecks {
    fn origin_healthz(&self, origin: String) -> BoxFuture<Result<(), String>> {
        Box::pin(async move { origin_healthz(&origin, Duration::from_secs(20)).await })
    }

    fn link(&self, destination: String) -> BoxFuture<Result<LinkCheck, String>> {
        let version = self.version.clone();
        Box::pin(async move { link_check(&destination, &version).await })
    }
}

/// The SSH hosts of a real run.
pub fn ssh_hosts() -> super::HostOf {
    Arc::new(|destination: &str| {
        Arc::new(SshHost {
            destination: destination.to_owned(),
            runner: roamgate_exec::process::ProcessRunner::system(),
        }) as Arc<dyn super::host::Host>
    })
}

/// The web app beside an executable (`PUBLIC_DIR`, else `public/` next to
/// it): a dev build's, uploaded with it.
pub fn public_dir_of(env: &dyn Env, executable: &std::path::Path) -> Option<PathBuf> {
    env.var("PUBLIC_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| executable.parent().map(|dir| dir.join("public")))
        .filter(|dir| dir.join("index.html").is_file())
}

/// The update package platform of a runtime.
pub fn home_platform(platform: &str, arch: &str) -> Option<String> {
    crate::update::resolve_update_target(platform, arch).map(|target| target.platform)
}

/// The update mirror of the CLI's environment and the service's.
pub fn update_base(runtime: &CliRuntime, service_env: &BTreeMap<String, String>) -> String {
    let base = roamgate_env(runtime.env.as_ref(), "UPDATE_BASE_URL")
        .or_else(|| service_env.get("ROAMGATE_UPDATE_BASE_URL").cloned());
    crate::update::normalize_update_base_url(base.as_deref())
        .unwrap_or_else(|_| crate::update::DEFAULT_UPDATE_BASE_URL.to_owned())
}

/// The home as the CLI sees it, its files the state.
pub fn file_home(runtime: &CliRuntime) -> Result<Home, String> {
    let setup = read_service_setup(runtime)?;
    let data = runtime.service().data();
    // The service's files, unless this shell names others.
    let mut env = setup.env.clone();
    for name in ["ROAMGATE_CONNECTIONS_PATH", "ROAMGATE_SETTINGS_PATH"] {
        if let Some(value) = runtime.env.var(name).filter(|value| !value.is_empty()) {
            env.insert(name.to_owned(), value);
        }
    }
    let connections = connection_profile_store(runtime, &env)?;
    let settings_path =
        roamgate_base::settings::settings_path(&env, &data).map_err(|error| error.to_string())?;
    let token = generated_token_path(&setup);
    let config_dir = token
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| data.data_root());
    Ok(Home {
        version: runtime.version.clone(),
        executable: runtime.exec_path.clone(),
        platform: home_platform(&runtime.platform, &runtime.arch),
        public_dir: public_dir_of(runtime.env.as_ref(), &runtime.exec_path),
        config_dir,
        update_base: update_base(runtime, &setup.env),
        run_process: crate::update::system_run_process(
            roamgate_exec::process::ProcessRunner::system(),
        ),
        runner: roamgate_exec::process::ProcessRunner::system(),
        state: Arc::new(FileState {
            connections,
            settings: Arc::new(roamgate_base::settings::SettingsStore::new(settings_path)),
        }),
        checks: Arc::new(RealChecks {
            version: runtime.version.clone(),
        }),
        host: ssh_hosts(),
        request_origin: None,
    })
}

/// One line of `POST /api/node-setup`'s answer.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Line {
    Step(Step),
    Done { summary: Summary },
}

fn print_step(out: &mut dyn Output, json: bool, step: &Step) {
    if json {
        out.log(&serde_json::to_string(step).unwrap_or_default());
    } else {
        out.log(&super::step_line(step));
    }
}

fn print_summary(out: &mut dyn Output, json: bool, summary: &Summary) -> i32 {
    if json {
        out.log(
            &serde_json::to_string(&serde_json::json!({ "summary": summary })).unwrap_or_default(),
        );
    } else if summary.ok {
        out.log(&summary.message);
    } else {
        out.error(&format!("roamgate setup node: {}", summary.message));
    }
    if summary.ok { 0 } else { 1 }
}

/// Whether a server's core runs with this runtime directory: one of its
/// `core-<pid>.sock` accepts a connection.
#[cfg(unix)]
pub fn core_runs(runtime_dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(runtime_dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with("core-")
            && name.ends_with(".sock")
            && std::os::unix::net::UnixStream::connect(entry.path()).is_ok()
    })
}

/// Windows' cores listen on named pipes: a server is looked for at the
/// service's address.
#[cfg(not(unix))]
pub fn core_runs(_runtime_dir: &std::path::Path) -> bool {
    true
}

/// A server that holds the home's files, when one answers here: its base
/// URL and the password to sign in with.
async fn running_server(runtime: &CliRuntime) -> Option<(String, Option<String>)> {
    // Only a server of this home's data: its core listens in the data
    // root's runtime directory (another one on the same port is not ours).
    if !core_runs(&runtime.data_root().join("runtime")) {
        return None;
    }
    let setup = read_service_setup(runtime).ok()?;
    let access = read_service_access(runtime, &setup).ok()?;
    if !probe_listener(&access.host, access.port, access.tls).await {
        return None;
    }
    let base = probe_url(&access.host, access.port, access.tls)
        .trim_end_matches("/healthz")
        .to_owned();
    let password = if access.password {
        roamgate_env(&setup.env, "PASSWORD")
    } else {
        access.token
    };
    Some((base, password))
}

/// Runs the flow on the server at `base` and prints its lines.
async fn through_server(
    base: &str,
    password: Option<&str>,
    options: &SetupOptions,
    json: bool,
    out: &mut dyn Output,
) -> Result<i32, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|error| error.to_string())?;
    let mut cookie = None;
    if let Some(password) = password {
        let response = client
            .post(format!("{base}/api/login"))
            .header("content-type", "application/json")
            .body(serde_json::json!({ "password": password }).to_string())
            .send()
            .await
            .map_err(|error| format!("the server at {base}: {error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "the server at {base} refused this machine's token (HTTP {})",
                response.status().as_u16()
            ));
        }
        cookie = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(|value| value.split(';').next())
            .map(str::to_owned)
            .reduce(|a, b| format!("{a}; {b}"));
    }
    let mut request = client
        .post(format!("{base}/api/node-setup"))
        .header("x-roamgate-node-setup", "1")
        .header("content-type", "application/json")
        .body(serde_json::to_string(options).unwrap_or_default());
    if let Some(cookie) = &cookie {
        request = request.header("cookie", cookie);
    }
    let mut response = request
        .send()
        .await
        .map_err(|error| format!("the server at {base}: {error}"))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        return Err(format!(
            "the server at {base} answered {status}: {}",
            text.trim()
        ));
    }
    let mut pending = String::new();
    let mut code = None;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("the server at {base}: {error}"))?
    {
        pending.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(end) = pending.find('\n') {
            let line: String = pending.drain(..=end).collect();
            match serde_json::from_str::<Line>(line.trim()) {
                Ok(Line::Step(step)) => print_step(out, json, &step),
                Ok(Line::Done { summary }) => code = Some(print_summary(out, json, &summary)),
                Err(_) if line.trim().is_empty() => {}
                Err(_) => out.error(line.trim()),
            }
        }
    }
    code.ok_or_else(|| format!("the server at {base} ended the setup without its summary"))
}

/// `roamgate setup node <args>`: the exit code.
pub async fn run(
    runtime: &CliRuntime,
    args: &[String],
    out: &mut dyn Output,
) -> Result<i32, Failure> {
    let (options, json) = parse_options(args)?;
    if let Some(binary) = &options.binary
        && !binary.is_file()
    {
        return Err(Failure::Failed(format!(
            "--binary {}: no such file",
            binary.display()
        )));
    }
    let mut options = options;
    for path in [&mut options.binary, &mut options.web]
        .into_iter()
        .flatten()
    {
        if let Ok(absolute) = std::fs::canonicalize(&*path) {
            *path = absolute;
        }
    }
    if let Some((base, password)) = running_server(runtime).await {
        if !json {
            out.log(&format!(
                "The server at {base} holds this home's settings: it runs the setup."
            ));
        }
        return through_server(&base, password.as_deref(), &options, json, out)
            .await
            .map_err(Failure::Failed);
    }
    let home = file_home(runtime).map_err(Failure::Failed)?;
    // Printed as they come: the CLI's output is this process's.
    let progress: Progress = Arc::new(move |step: &Step| {
        if json {
            println!("{}", serde_json::to_string(step).unwrap_or_default());
        } else {
            println!("{}", super::step_line(step));
        }
    });
    let summary = super::setup(&home, &options, progress).await;
    Ok(print_summary(out, json, &summary))
}

/// After `roamgate update` installed `version`: the same version on each
/// node page it set up (`managed` in the settings), checked and rolled
/// back one by one. A node's failure is said, not the update's.
pub async fn update_nodes(
    runtime: &CliRuntime,
    version: &str,
    printed: &mut crate::output::Printed,
) {
    let Ok(mut home) = file_home(runtime) else {
        return;
    };
    home.version = version.to_owned();
    let Ok(pages) = home.state.node_pages().await else {
        return;
    };
    for (id, page) in pages.into_iter().filter(|(_, page)| page.managed) {
        printed.log(&format!(
            "Updating the node page of {id} ({})...",
            page.origin
        ));
        let lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let kept = lines.clone();
        let progress: Progress = Arc::new(move |step: &Step| {
            kept.lock().unwrap().push(super::step_line(step));
        });
        let options = SetupOptions {
            target: id.clone(),
            ..SetupOptions::default()
        };
        let summary = super::setup(&home, &options, progress).await;
        for line in lines.lock().unwrap().iter() {
            printed.log(&format!("  {line}"));
        }
        if summary.ok {
            printed.log(&format!("Node {id}: {}", summary.message));
        } else {
            printed.error(&format!(
                "roamgate update: the node page of {id}: {}",
                summary.message
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_flags_are_read() {
        let (options, json) = parse_options(&args(&[
            "mac",
            "--public-origin",
            "https://mac.example.ts.net",
            "--port",
            "9000",
            "--json",
        ]))
        .unwrap();
        assert!(json);
        assert_eq!(options.target, "mac");
        assert_eq!(options.port, Some(9000));
        assert_eq!(
            options.public_origin.as_deref(),
            Some("https://mac.example.ts.net")
        );
        assert!(parse_options(&args(&[])).is_err());
        assert!(parse_options(&args(&["mac", "--port", "x"])).is_err());
        assert!(parse_options(&args(&["mac", "--keep-binary", "--binary", "b"])).is_err());
        assert!(
            parse_options(&args(&[
                "mac",
                "--tailscale",
                "--public-origin",
                "https://a"
            ]))
            .is_err()
        );
        assert!(parse_options(&args(&["mac", "--web", "w"])).is_err());
    }

    #[test]
    fn a_summary_line_and_a_step_line_are_told_apart() {
        let step: Line =
            serde_json::from_str(r#"{"step":"detect","state":"ok","detail":"linux-x64"}"#).unwrap();
        assert!(matches!(step, Line::Step(_)));
        let done: Line = serde_json::from_str(
            r#"{"summary":{"ok":true,"connection_id":"mac","origin":null,"version":null,"changed":[],"message":"up"}}"#,
        )
        .unwrap();
        assert!(matches!(done, Line::Done { .. }));
    }
}
