//! The supervisor of Roamgate's Claude proxy (`roamgate proxy serve`): a
//! process of its own, started detached so it outlives Roamgate's restarts
//! and deploys, checked every few seconds, started again when it stops
//! answering, and replaced without dropping a request when Roamgate runs a
//! new binary (the new one binds the shared port, then the old one drains).
//!
//! It acts while a launch profile goes through the proxy (its
//! `ANTHROPIC_BASE_URL` is `http://127.0.0.1:18765`) and
//! `profiles.proxy.enabled` is on: the default launch profile, or another
//! one (a model profile, Claude itself starting as installed). The account
//! pool is on only while the default launch profile goes through it: with
//! no Claude pane sent there, Claude requests pass through on the caller's
//! own credentials, as the external proxy did. While the proxy is off or
//! down, new Claude panes of the default launch profile start on the
//! direct path (roamgate_connections::agent_profiles::proxy::set_direct).

use std::path::{Path, PathBuf};
use std::time::Duration;

use roamgate_base::log::Logger;
use roamgate_channel::family::FamilyContext;
use roamgate_connections::agent_profiles::proxy::{enabled, launch_port, served_port, set_direct};
use serde_json::{Value, json};

/// How often the proxy is checked.
pub const CHECK_EVERY: Duration = Duration::from_secs(10);
/// How long a health check waits.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);
/// Failed checks in a row before the proxy is started again.
const DOWN_AFTER: u32 = 2;
/// How long a new proxy has to answer.
const START_WAIT: Duration = Duration::from_secs(15);
/// The longest wait between failed starts.
const BACKOFF_MAX: Duration = Duration::from_secs(600);

/// When the next start may be tried: after a failed one, CHECK_EVERY times
/// 2, 4, 8... (at most BACKOFF_MAX), so a proxy that cannot start (no
/// threads left, a broken binary) is not started again every check.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Backoff {
    failed: u32,
    /// Checks still to skip before the next start.
    skip: u64,
}

impl Backoff {
    /// Whether a start may run on this check (counts the check down).
    pub fn may_start(&mut self) -> bool {
        if self.skip == 0 {
            return true;
        }
        self.skip -= 1;
        false
    }

    pub fn failed(&mut self) {
        self.failed = self.failed.saturating_add(1);
        let wait = CHECK_EVERY
            .saturating_mul(1 << self.failed.min(16))
            .min(BACKOFF_MAX);
        self.skip = wait.as_secs() / CHECK_EVERY.as_secs();
    }

    pub fn succeeded(&mut self) {
        *self = Self::default();
    }
}

/// What a proxy's `/healthz` says.
#[derive(Clone, Debug, PartialEq)]
pub struct Health {
    pub build: Option<String>,
    pub pid: Option<u32>,
    pub pool: bool,
}

/// What the supervisor does on a check.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing to do: the proxy is ours, this build, with the pool wanted.
    Keep,
    /// A proxy that is not Roamgate's holds the port (the old external
    /// one): left alone, used as it is.
    Foreign,
    /// Ours, another build or the pool not as wanted: replaced.
    Handover { old_pid: u32 },
    /// Not answering, `failures` checks in a row.
    Down { failures: u32 },
}

/// The step for a check's answer: `pool`, whether the account pool is
/// wanted (the default launch profile goes through the proxy).
pub fn step(health: Option<&Health>, ours: &str, pool: bool, failures: u32) -> Step {
    match health {
        None => Step::Down {
            failures: failures + 1,
        },
        Some(Health {
            build: Some(build),
            pid: Some(pid),
            pool: serving,
        }) => {
            if build == ours && *serving == pool {
                Step::Keep
            } else {
                Step::Handover { old_pid: *pid }
            }
        }
        Some(_) => Step::Foreign,
    }
}

/// Reads a `/healthz` answer.
pub fn parse_health(body: &str) -> Option<Health> {
    let value: Value = serde_json::from_str(body).ok()?;
    if value.get("ok") != Some(&Value::Bool(true)) {
        return None;
    }
    Some(Health {
        build: value
            .get("build")
            .and_then(Value::as_str)
            .map(str::to_owned),
        pid: value
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok()),
        pool: value.get("pool").is_some_and(Value::is_array),
    })
}

/// The client of the checks: a new connection each time. During a handover
/// two proxies share the port and the kernel picks one per connection; a
/// kept-alive connection would only ever reach the old one, and the new
/// one would never be seen answering.
pub fn health_client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(HEALTH_TIMEOUT)
        .pool_max_idle_per_host(0)
        .build()
        .ok()
}

async fn health(client: &reqwest::Client, port: u16) -> Option<Health> {
    let answer = client
        .get(format!("http://127.0.0.1:{port}/healthz"))
        .send()
        .await
        .ok()?;
    if !answer.status().is_success() {
        return None;
    }
    parse_health(&answer.text().await.ok()?)
}

/// The proxy's state as Roamgate last saw it, for the user and for
/// `roamgate doctor`: `<data>/proxy/state.json`.
fn state_file(data_root: &Path) -> PathBuf {
    data_root.join("proxy").join("state.json")
}

fn log_file(data_root: &Path) -> PathBuf {
    data_root.join("proxy").join("proxy.log")
}

fn write_state(data_root: &Path, state: &Value) {
    let path = state_file(data_root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, format!("{state:#}\n")).is_ok() {
        let _ = std::fs::rename(&temporary, &path);
    }
}

/// `roamgate proxy serve` on `port`, with the pool when `pool`, its data
/// root `data_root` (its pool's settings and accounts: the supervisor's,
/// not a node's own).
fn serve_command(
    exe: &Path,
    port: u16,
    data_root: &Path,
    pool: bool,
    handover: bool,
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(exe);
    command
        .args([
            "proxy",
            "serve",
            "--no-monitor",
            "--port",
            &port.to_string(),
        ])
        .env_remove(claude_code_proxy::pool::POOL_ENV)
        .env_remove(claude_code_proxy::handover::HANDOVER_ENV)
        .env(roamgate_base::node::DATA_ROOT_ENV, data_root);
    if pool {
        command.env(claude_code_proxy::pool::POOL_ENV, "1");
    }
    if handover {
        command.env(claude_code_proxy::handover::HANDOVER_ENV, "1");
    }
    command
}

/// Starts `roamgate proxy serve` detached: its own process group (session
/// leader on unix, a new group out of Roamgate's job on Windows), its
/// output in `<data>/proxy/proxy.log`.
fn start(
    exe: &Path,
    port: u16,
    data_root: &Path,
    pool: bool,
    handover: bool,
) -> std::io::Result<u32> {
    let log = log_file(data_root);
    if let Some(parent) = log.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)?;
    let err = out.try_clone()?;
    let mut command = serve_command(exe, port, data_root, pool, handover);
    command
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err)
        .kill_on_drop(false);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        command.creation_flags(
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB,
        );
    }
    let mut child = command.spawn()?;
    let pid = child.id().unwrap_or_default();
    // Reaped when it exits, while this Roamgate runs.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(pid)
}

/// Asks the proxy `pid` to drain: on unix SIGTERM (the new one shares the
/// port already), elsewhere its `/control/drain` (before the new one
/// binds).
async fn drain(client: &reqwest::Client, port: u16, pid: u32) -> bool {
    #[cfg(unix)]
    {
        let _ = client;
        let _ = port;
        tokio::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .await
            .is_ok_and(|status| status.success())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        client
            .post(format!("http://127.0.0.1:{port}/control/drain"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .is_ok_and(|answer| answer.status().is_success())
    }
}

/// Ends a proxy of ours that stopped answering, or a new one that never
/// answered, so no proxy is left running beside the one that serves.
async fn end(pid: u32) {
    #[cfg(unix)]
    let _ = tokio::process::Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status()
        .await;
    #[cfg(windows)]
    let _ = tokio::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .status()
        .await;
}

/// Waits until a proxy of `build` answers on `port`.
async fn answers(client: &reqwest::Client, port: u16, build: &str) -> Option<Health> {
    let deadline = tokio::time::Instant::now() + START_WAIT;
    while tokio::time::Instant::now() < deadline {
        if let Some(health) = health(client, port).await
            && health.build.as_deref() == Some(build)
        {
            return Some(health);
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    None
}

fn own_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// The server's supervisor: its settings are the agent_profiles family's
/// (`profiles.host`), its data root this process's.
pub fn spawn(cx: FamilyContext, logger: Logger) -> tokio::task::JoinHandle<()> {
    let data_root = roamgate_connections::agent_profiles::store::data_root_for(&own_home());
    let reader = cx.clone();
    supervise(cx, logger, data_root, move || {
        let cx = reader.clone();
        async move {
            cx.reverse("profiles.host", json!({"op": "settings"}))
                .await
                .ok()
        }
    })
}

/// A node's supervisor: the node serves no agent_profiles family (it is
/// the home's), but the machine's Claude panes reach the proxy on this
/// machine. Its settings and accounts are the machine's own, in the
/// user's data root (the one `roamgate node accounts` and the pool use),
/// not the node's.
pub fn spawn_for_machine(cx: FamilyContext, logger: Logger) -> tokio::task::JoinHandle<()> {
    let data_root = roamgate_connections::agent_profiles::store::machine_data_root(&own_home());
    let settings = data_root.join("settings.json");
    supervise(cx, logger, data_root, move || {
        let settings = settings.clone();
        async move {
            let bytes = tokio::fs::read(&settings).await.ok()?;
            serde_json::from_slice::<Value>(&bytes).ok()
        }
    })
}

fn supervise<F, R>(
    cx: FamilyContext,
    logger: Logger,
    data_root: PathBuf,
    read_settings: F,
) -> tokio::task::JoinHandle<()>
where
    F: Fn() -> R + Send + 'static,
    R: std::future::Future<Output = Option<Value>> + Send,
{
    tokio::spawn(async move {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let ours = claude_code_proxy::handover::build_of(&exe).unwrap_or_default();
        let Some(client) = health_client() else {
            return;
        };
        let mut failures = 0;
        // The proxy of ours last seen answering.
        let mut known: Option<u32> = None;
        let mut backoff = Backoff::default();
        let mut ticks = cx.clock.interval(CHECK_EVERY);
        loop {
            ticks.tick().await;
            let Some(settings) = read_settings().await else {
                continue;
            };
            let Some(port) = served_port(Some(&settings)) else {
                set_direct(false);
                continue;
            };
            // The pool, and the direct path while it is down, only for the
            // default launch profile's panes.
            let pool = launch_port(Some(&settings)).is_some();
            if !enabled(Some(&settings)) {
                set_direct(pool);
                write_state(&data_root, &json!({"enabled": false, "port": port}));
                continue;
            }
            let seen = health(&client, port).await;
            match step(seen.as_ref(), &ours, pool, failures) {
                Step::Keep => {
                    failures = 0;
                    known = seen.as_ref().and_then(|seen| seen.pid);
                    set_direct(false);
                    write_state(
                        &data_root,
                        &json!({"enabled": true, "healthy": true, "port": port,
                                "pid": seen.as_ref().and_then(|seen| seen.pid), "build": ours,
                                "pool": pool}),
                    );
                }
                Step::Foreign => {
                    failures = 0;
                    set_direct(false);
                    write_state(
                        &data_root,
                        &json!({"enabled": true, "healthy": true, "port": port, "foreign": true}),
                    );
                }
                Step::Handover { old_pid } => {
                    failures = 0;
                    if !backoff.may_start() {
                        continue;
                    }
                    logger.info(
                        "proxy: handing over to this build",
                        json!({"old_pid": old_pid, "port": port}).as_object(),
                    );
                    #[cfg(not(unix))]
                    {
                        drain(&client, port, old_pid).await;
                        // The old one closes its listener first.
                        let deadline = tokio::time::Instant::now() + START_WAIT;
                        while health(&client, port).await.is_some()
                            && tokio::time::Instant::now() < deadline
                        {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                    match start(&exe, port, &data_root, pool, cfg!(unix)) {
                        Ok(pid) => {
                            if answers(&client, port, &ours).await.is_some() {
                                backoff.succeeded();
                                known = Some(pid);
                                #[cfg(unix)]
                                drain(&client, port, old_pid).await;
                                logger.info(
                                    "proxy: new build serving, the old one drains",
                                    json!({"pid": pid, "old_pid": old_pid}).as_object(),
                                );
                            } else {
                                // Never leave it running beside the old one.
                                end(pid).await;
                                backoff.failed();
                                logger.warn(
                                    "proxy: the new build did not answer; stopped it, the old one stays",
                                    json!({"pid": pid, "retry_in_checks": backoff.skip}).as_object(),
                                );
                            }
                        }
                        Err(error) => {
                            backoff.failed();
                            logger.warn(
                                "proxy: not started",
                                json!({"error": error.to_string()}).as_object(),
                            );
                        }
                    }
                }
                Step::Down { failures: now } => {
                    failures = now;
                    if failures < DOWN_AFTER || !backoff.may_start() {
                        continue;
                    }
                    // New panes go direct until it answers again.
                    set_direct(pool);
                    if let Some(pid) = known.take() {
                        end(pid).await;
                    }
                    write_state(
                        &data_root,
                        &json!({"enabled": true, "healthy": false, "port": port}),
                    );
                    match start(&exe, port, &data_root, pool, false) {
                        Ok(pid) => {
                            let up = answers(&client, port, &ours).await.is_some();
                            logger.info(
                                if up {
                                    "proxy: started"
                                } else {
                                    "proxy: started, not answering yet"
                                },
                                json!({"pid": pid, "port": port}).as_object(),
                            );
                            if up {
                                backoff.succeeded();
                                failures = 0;
                                known = Some(pid);
                                set_direct(false);
                            } else {
                                // One proxy at most: a start that never
                                // answers is stopped, then tried later.
                                end(pid).await;
                                backoff.failed();
                            }
                        }
                        Err(error) => {
                            backoff.failed();
                            logger.warn(
                                "proxy: not started",
                                json!({"error": error.to_string()}).as_object(),
                            );
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proxy_runs_on_the_supervisor_s_data_root() {
        let root = Path::new("/home/u/.config/roamgate");
        let command = serve_command(Path::new("/bin/roamgate"), 18765, root, false, false);
        let envs: Vec<_> = command.as_std().get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new(roamgate_base::node::DATA_ROOT_ENV),
            Some(root.as_os_str())
        )));
        assert!(envs.contains(&(
            std::ffi::OsStr::new(claude_code_proxy::pool::POOL_ENV),
            None
        )));
    }

    fn ours(pid: u32) -> Health {
        Health {
            build: Some("b1".into()),
            pid: Some(pid),
            pool: true,
        }
    }

    #[test]
    fn this_build_serving_the_pool_is_kept() {
        assert_eq!(step(Some(&ours(7)), "b1", true, 0), Step::Keep);
    }

    #[test]
    fn another_build_or_no_pool_is_handed_over() {
        assert_eq!(
            step(Some(&ours(7)), "b2", true, 0),
            Step::Handover { old_pid: 7 }
        );
        let no_pool = Health {
            pool: false,
            ..ours(8)
        };
        assert_eq!(
            step(Some(&no_pool), "b1", true, 0),
            Step::Handover { old_pid: 8 }
        );
    }

    #[test]
    fn without_the_launch_profile_a_proxy_without_the_pool_is_kept() {
        // A model profile alone goes through the proxy (the Mac): Claude
        // requests pass through on their own credentials, so no pool.
        let no_pool = Health {
            pool: false,
            ..ours(9)
        };
        assert_eq!(step(Some(&no_pool), "b1", false, 0), Step::Keep);
        assert_eq!(
            step(Some(&ours(9)), "b1", false, 0),
            Step::Handover { old_pid: 9 }
        );
    }

    #[test]
    fn an_external_proxy_is_left_alone() {
        let external = parse_health(r#"{"ok":true}"#).unwrap();
        assert_eq!(step(Some(&external), "b1", true, 0), Step::Foreign);
        assert_eq!(step(Some(&external), "b1", false, 0), Step::Foreign);
    }

    #[test]
    fn no_answer_counts_failures() {
        assert_eq!(step(None, "b1", true, 1), Step::Down { failures: 2 });
        assert_eq!(parse_health("nope"), None);
        assert_eq!(parse_health(r#"{"ok":false}"#), None);
    }

    #[test]
    fn failed_starts_back_off_and_a_success_resets() {
        let mut backoff = Backoff::default();
        assert!(backoff.may_start());
        backoff.failed();
        // 20 s after the first failure: two checks skipped.
        assert!(!backoff.may_start());
        assert!(!backoff.may_start());
        assert!(backoff.may_start());
        for _ in 0..20 {
            backoff.failed();
        }
        let skipped = (0..100).take_while(|_| !backoff.may_start()).count() as u64;
        assert_eq!(skipped, BACKOFF_MAX.as_secs() / CHECK_EVERY.as_secs());
        backoff.failed();
        backoff.succeeded();
        assert!(backoff.may_start());
    }

    /// A proxy that answers every request of a kept-alive connection with
    /// its build.
    #[cfg_attr(windows, allow(dead_code))] // its tests run on unix
    async fn fake_proxy(listener: tokio::net::TcpListener, build: &'static str) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                loop {
                    match socket.read(&mut buffer).await {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                    let body = format!(r#"{{"ok":true,"build":"{build}","pid":1,"pool":[]}}"#);
                    let answer = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    if socket.write_all(answer.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_handover_sees_the_new_proxy_answer() {
        use claude_code_proxy::handover::bind_with;
        let old = bind_with("127.0.0.1:0".parse().unwrap(), false).unwrap();
        let addr = old.local_addr().unwrap();
        tokio::spawn(fake_proxy(old, "old"));
        let client = health_client().unwrap();
        // The supervisor saw the old proxy before the handover.
        assert_eq!(
            health(&client, addr.port()).await.unwrap().build.as_deref(),
            Some("old")
        );
        let new = bind_with(addr, true).unwrap();
        tokio::spawn(fake_proxy(new, "new"));
        let mut seen_new = false;
        for _ in 0..64 {
            if health(&client, addr.port())
                .await
                .and_then(|h| h.build)
                .as_deref()
                == Some("new")
            {
                seen_new = true;
                break;
            }
        }
        assert!(seen_new, "the checks never reached the new proxy");
    }

    #[test]
    fn health_reads_build_pid_and_pool() {
        assert_eq!(
            parse_health(r#"{"ok":true,"build":"b1","pid":7,"pool":["work"]}"#),
            Some(ours(7))
        );
    }
}
