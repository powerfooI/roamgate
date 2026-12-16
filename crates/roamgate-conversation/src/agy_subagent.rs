//! Direct messaging to Antigravity CLI (`agy`) subagent sessions over Agent
//! Client Protocol (`agy acp --stdio`).
//!
//! Each targeted subagent (`agent_id`, its AGY `conversationId`) gets a
//! lightweight per-id ACP child process managed by [`AgySubagentManager`]:
//!
//! - On first message, spawns `agy acp --stdio` (or a configured command /
//!   test double), performs `initialize` -> `session/resume` (failing cleanly
//!   on resume error without falling back to `session/new`), optionally
//!   applies `session/set_mode`, and sends `session/prompt`.
//! - While a `session/prompt` is in flight, subsequent messages queue in a
//!   FIFO `VecDeque<String>` and drain automatically as each turn finishes.
//! - Incoming `session/request_permission` requests are answered immediately
//!   so the child never blocks on stdin: auto-allowed when running in `auto`
//!   or `dangerously_skip_permissions`, otherwise cleanly rejected with
//!   `reject_once` and recorded in `last_error`.
//! - `stop` sends `session/cancel` and clears the pending queue.
//! - After remaining idle with an empty queue for `idle_timeout` (default 5
//!   minutes), sends `session/close` and terminates the child cleanly. All
//!   child runners are also shut down on [`AgySubagentManager::shutdown`] and
//!   on drop.

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::driver::BoxFuture;
use crate::shared::{LogFn, Obj};
use crate::time::{SharedClock, sleep_ms};

/// Default idle timeout before closing an idle subagent ACP runner (5 minutes).
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Default timeout for the ACP handshake (`initialize` + `session/resume`).
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// Grace period after sending `session/close` and closing stdin before force-killing.
const CLOSE_GRACE_PERIOD: Duration = Duration::from_secs(2);

/// Maximum stderr bytes captured per child process for error diagnostics.
const STDERR_CAP: usize = 4096;

const INIT_REQUEST_ID: &str = "roamgate-subagent-init";
const RESUME_REQUEST_ID: &str = "roamgate-subagent-resume";
const MODE_REQUEST_ID: &str = "roamgate-subagent-mode";
const CLOSE_REQUEST_ID: &str = "roamgate-subagent-close";

/// Resolved AGY launch configuration for a subagent runner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgySubagentLaunch {
    /// Executable program (defaults to `"agy"` when empty).
    pub program: String,
    /// Arguments (defaults to `["acp", "--stdio"]` when empty).
    pub args: Vec<String>,
    /// Working directory passed to ACP `session/resume` and local spawn.
    pub cwd: String,
    /// Environment variables to set on the child process.
    pub env: Vec<(String, String)>,
    /// Environment variable names to unset on the child process.
    pub unset: Vec<String>,
    /// Desired ACP mode to apply via `session/set_mode` after `session/resume`.
    pub mode: Option<String>,
}

/// Concrete OS command specification ready for `tokio::process::Command`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnCommand {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub unset: Vec<String>,
}

/// Maps a resolved [`AgySubagentLaunch`] to the OS [`SpawnCommand`] to run
/// (e.g. wrapping over SSH or substituting a mock ACP script in tests).
pub type SubagentCommandBuilder = Arc<dyn Fn(&AgySubagentLaunch) -> SpawnCommand + Send + Sync>;

/// Stdio streams and lifecycle handles for one spawned ACP subagent child.
pub struct SubagentIo {
    pub stdin: Box<dyn AsyncWrite + Unpin + Send>,
    pub stdout: Box<dyn AsyncRead + Unpin + Send>,
    /// Synchronously triggers termination of the underlying process/double.
    pub kill: Box<dyn FnOnce() + Send>,
    /// Resolves once the underlying child has exited (optional).
    pub wait_exit: Option<BoxFuture<'static, Option<i32>>>,
    /// Optional captured stderr buffer for diagnostics if handshake fails.
    pub stderr: Option<Arc<Mutex<String>>>,
}

/// Spawns an ACP subagent process or test double.
pub trait SubagentSpawner: Send + Sync {
    fn spawn(&self, launch: &AgySubagentLaunch) -> Result<SubagentIo, String>;
}

/// Builds the default local OS command (`agy acp --stdio`) from a launch spec.
pub fn default_spawn_command(launch: &AgySubagentLaunch) -> SpawnCommand {
    let program = if launch.program.is_empty() {
        "agy".to_owned()
    } else {
        launch.program.clone()
    };
    let args = if launch.args.is_empty() {
        vec!["acp".to_owned(), "--stdio".to_owned()]
    } else {
        launch.args.clone()
    };
    let cwd = (!launch.cwd.is_empty() && std::path::Path::new(&launch.cwd).is_dir())
        .then(|| launch.cwd.clone());
    SpawnCommand {
        program,
        args,
        cwd,
        env: launch.env.clone(),
        unset: launch.unset.clone(),
    }
}

/// Spawns real OS child processes using `tokio::process::Command`.
pub struct ProcessSubagentSpawner {
    builder: Option<SubagentCommandBuilder>,
}

impl ProcessSubagentSpawner {
    pub fn new(builder: Option<SubagentCommandBuilder>) -> Self {
        Self { builder }
    }
}

impl SubagentSpawner for ProcessSubagentSpawner {
    fn spawn(&self, launch: &AgySubagentLaunch) -> Result<SubagentIo, String> {
        let spec = match &self.builder {
            Some(builder) => builder(launch),
            None => default_spawn_command(launch),
        };
        if spec.program.is_empty() {
            return Err("AGY subagent command is empty".into());
        }
        let mut command = tokio::process::Command::new(&spec.program);
        command
            .args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        for key in &spec.unset {
            if !key.is_empty() {
                command.env_remove(key);
            }
        }
        for (key, value) in &spec.env {
            if !key.is_empty() {
                command.env(key, value);
            }
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("Failed to spawn {}: {error}", spec.program))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to capture AGY subagent stdin".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture AGY subagent stdout".to_owned())?;
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        if let Some(mut stderr) = child.stderr.take() {
            let buf = stderr_buf.clone();
            tokio::spawn(async move {
                let mut chunk = [0u8; 1024];
                loop {
                    match stderr.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                            let remaining = STDERR_CAP.saturating_sub(guard.len());
                            if remaining > 0 {
                                let text = String::from_utf8_lossy(&chunk[..read]);
                                let mut take = remaining.min(text.len());
                                while take > 0 && !text.is_char_boundary(take) {
                                    take -= 1;
                                }
                                guard.push_str(&text[..take]);
                            }
                        }
                    }
                }
            });
        }
        let (kill_tx, kill_rx) = oneshot::channel::<()>();
        let (exit_tx, exit_rx) = oneshot::channel::<Option<i32>>();
        let pid = child.id();
        tokio::spawn(async move {
            let code = tokio::select! {
                status = child.wait() => status.ok().and_then(|status| status.code()),
                _ = kill_rx => {
                    let _ = child.kill().await;
                    None
                }
            };
            let _ = exit_tx.send(code);
        });
        let kill = Box::new(move || {
            if kill_tx.send(()).is_err()
                && let Some(pid) = pid
            {
                force_kill_pid(pid);
            }
        });
        let wait_exit: BoxFuture<'static, Option<i32>> =
            Box::pin(async move { exit_rx.await.ok().flatten() });
        Ok(SubagentIo {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            kill,
            wait_exit: Some(wait_exit),
            stderr: Some(stderr_buf),
        })
    }
}

fn force_kill_pid(pid: u32) {
    #[cfg(unix)]
    if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output();
}

/// Result of dispatching a prompt to an AGY subagent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentSendResult {
    pub queued: bool,
    pub running: bool,
    pub queued_count: usize,
}

/// Observable state of an AGY subagent runner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubagentState {
    pub active: bool,
    pub running: bool,
    pub queued: usize,
    pub error: Option<String>,
}

/// Configuration for [`AgySubagentManager`].
pub struct AgySubagentOptions {
    pub clock: SharedClock,
    pub spawner: Arc<dyn SubagentSpawner>,
    pub idle_timeout: Duration,
    pub handshake_timeout: Duration,
    pub log: Option<LogFn>,
}

impl AgySubagentOptions {
    pub fn new(clock: SharedClock) -> Self {
        Self {
            clock,
            spawner: Arc::new(ProcessSubagentSpawner::new(None)),
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            log: None,
        }
    }

    pub fn with_command_builder(mut self, builder: Option<SubagentCommandBuilder>) -> Self {
        self.spawner = Arc::new(ProcessSubagentSpawner::new(builder));
        self
    }

    pub fn with_spawner(mut self, spawner: Arc<dyn SubagentSpawner>) -> Self {
        self.spawner = spawner;
        self
    }
}

struct RunnerState {
    session_id: String,
    next_prompt_seq: u64,
    active_prompt_id: Option<String>,
    queue: VecDeque<String>,
    last_error: Option<String>,
    effective_mode: Option<String>,
    started_mode: Option<String>,
    dangerously_skip_permissions: bool,
    stdin_tx: Option<mpsc::UnboundedSender<String>>,
    kill: Option<Box<dyn FnOnce() + Send>>,
    wait_exit: Option<BoxFuture<'static, Option<i32>>>,
    idle_generation: u64,
    idle_timer: Option<JoinHandle<()>>,
    reader_task: Option<JoinHandle<()>>,
    closing: bool,
}

impl RunnerState {
    fn auto_allow_permissions(&self) -> bool {
        self.dangerously_skip_permissions
            || matches!(
                self.effective_mode.as_deref(),
                Some("auto" | "dangerously_skip_permissions" | "dangerously-skip-permissions")
            )
    }

    fn next_prompt_line(&mut self, text: &str) -> (String, String) {
        self.next_prompt_seq += 1;
        let req_id = format!("roamgate-subagent-prompt-{}", self.next_prompt_seq);
        let line = encode_line(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "session/prompt",
            "params": {
                "sessionId": self.session_id,
                "prompt": [
                    {"type": "text", "text": text},
                ],
            },
        }));
        (req_id, line)
    }

    fn cancel_idle_timer(&mut self) {
        self.idle_generation = self.idle_generation.wrapping_add(1);
        if let Some(handle) = self.idle_timer.take() {
            handle.abort();
        }
    }

    fn terminate_now(&mut self) {
        self.closing = true;
        self.cancel_idle_timer();
        if let Some(tx) = self.stdin_tx.take() {
            let _ = tx.send(close_line(&self.session_id));
            drop(tx);
        }
        if let Some(reader) = self.reader_task.take() {
            reader.abort();
        }
        if let Some(kill) = self.kill.take() {
            kill();
        }
        self.wait_exit = None;
    }
}

struct Runner {
    state: Mutex<RunnerState>,
}

impl Runner {
    fn terminate_now(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .terminate_now();
    }
}

struct ManagerInner {
    options: AgySubagentOptions,
    runners: Mutex<HashMap<String, Arc<Runner>>>,
    last_errors: Mutex<HashMap<String, String>>,
    init_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl ManagerInner {
    fn log(&self, message: &str, fields: Value) {
        if let Some(log) = &self.options.log {
            let map = match fields {
                Value::Object(map) => map,
                _ => Obj::new(),
            };
            log(message, map);
        }
    }

    fn init_lock(&self, agent_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.init_locks.lock().unwrap_or_else(|e| e.into_inner());
        locks
            .entry(agent_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    fn shutdown_all(&self) {
        let runners: Vec<Arc<Runner>> = {
            let mut guard = self.runners.lock().unwrap_or_else(|e| e.into_inner());
            guard.drain().map(|(_, runner)| runner).collect()
        };
        for runner in runners {
            runner.terminate_now();
        }
    }

    fn schedule_idle_cleanup(
        self: &Arc<Self>,
        agent_id: &str,
        runner: &Arc<Runner>,
        generation: u64,
    ) {
        let idle_ms = self.options.idle_timeout.as_millis() as u64;
        if idle_ms == 0 {
            return;
        }
        let manager = Arc::downgrade(self);
        let runner_weak = Arc::downgrade(runner);
        let agent = agent_id.to_owned();
        let clock = self.options.clock.clone();
        let handle = tokio::spawn(async move {
            sleep_ms(&*clock, idle_ms).await;
            let (Some(manager), Some(runner)) = (manager.upgrade(), runner_weak.upgrade()) else {
                return;
            };
            let (wait_exit, kill) = {
                let mut runners = manager.runners.lock().unwrap_or_else(|e| e.into_inner());
                let is_current = runners
                    .get(&agent)
                    .is_some_and(|existing| Arc::ptr_eq(existing, &runner));
                if !is_current {
                    return;
                }
                let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.closing
                    || st.idle_generation != generation
                    || st.active_prompt_id.is_some()
                    || !st.queue.is_empty()
                {
                    return;
                }
                st.closing = true;
                st.idle_timer = None;
                if let Some(tx) = st.stdin_tx.take() {
                    let _ = tx.send(close_line(&st.session_id));
                    drop(tx);
                }
                let wait_exit = st.wait_exit.take();
                let kill = st.kill.take();
                runners.remove(&agent);
                (wait_exit, kill)
            };
            manager.log(
                "closing idle AGY subagent ACP runner",
                json!({"agent_id": agent}),
            );
            if let Some(wait_exit) = wait_exit {
                let exited = tokio::select! {
                    _ = wait_exit => true,
                    () = sleep_ms(&*clock, CLOSE_GRACE_PERIOD.as_millis() as u64) => false,
                };
                if !exited && let Some(kill) = kill {
                    kill();
                }
            } else if let Some(kill) = kill {
                // Give a brief chance for session/close to flush on stdin before killing.
                tokio::task::yield_now().await;
                kill();
            }
            let reader = runner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reader_task
                .take();
            if let Some(reader) = reader {
                reader.abort();
            }
        });
        let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.idle_generation == generation && !st.closing {
            if let Some(old) = st.idle_timer.replace(handle) {
                old.abort();
            }
        } else {
            handle.abort();
        }
    }
}

impl Drop for ManagerInner {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

/// Manages per-`agent_id` `agy acp --stdio` child runners for direct subagent
/// messaging. Cheap to clone.
#[derive(Clone)]
pub struct AgySubagentManager {
    inner: Arc<ManagerInner>,
}

impl AgySubagentManager {
    pub fn new(options: AgySubagentOptions) -> Self {
        Self {
            inner: Arc::new(ManagerInner {
                options,
                runners: Mutex::new(HashMap::new()),
                last_errors: Mutex::new(HashMap::new()),
                init_locks: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Sends `text` to the AGY subagent identified by `agent_id`.
    ///
    /// Reuses a live child runner if one exists (queueing if a prompt is
    /// currently in flight), otherwise spawns a new runner and completes the
    /// ACP handshake (`initialize` -> `session/resume`, never falling back to
    /// `session/new`).
    pub async fn send(
        &self,
        agent_id: &str,
        text: &str,
        launch: AgySubagentLaunch,
    ) -> Result<SubagentSendResult, String> {
        let init_lock = self.inner.init_lock(agent_id);
        let _guard = init_lock.lock().await;

        // Clear any stale error from a previously exited runner.
        self.inner
            .last_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent_id);

        // 1. Try reusing an existing live runner.
        if let Some(result) = self.try_send_existing(agent_id, text) {
            return Ok(result);
        }

        // 2. Spawn a new child runner and perform ACP handshake.
        match self.spawn_and_send(agent_id, text, launch).await {
            Ok(result) => Ok(result),
            Err(error) => {
                self.inner
                    .last_errors
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(agent_id.to_owned(), error.clone());
                Err(error)
            }
        }
    }

    fn try_send_existing(&self, agent_id: &str, text: &str) -> Option<SubagentSendResult> {
        let existing = {
            self.inner
                .runners
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(agent_id)
                .cloned()
        }?;
        let outcome = {
            let mut st = existing.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closing {
                return None;
            }
            if st.active_prompt_id.is_some() {
                st.stdin_tx.as_ref()?;
                st.queue.push_back(text.to_owned());
                let queued_count = st.queue.len();
                return Some(SubagentSendResult {
                    queued: true,
                    running: true,
                    queued_count,
                });
            }
            st.cancel_idle_timer();
            st.last_error = None;
            let (req_id, line) = st.next_prompt_line(text);
            match st.stdin_tx.as_ref() {
                Some(tx) if tx.send(line).is_ok() => {
                    st.active_prompt_id = Some(req_id);
                    Ok(())
                }
                _ => Err(()),
            }
        };
        match outcome {
            Ok(()) => Some(SubagentSendResult {
                queued: false,
                running: true,
                queued_count: 0,
            }),
            Err(()) => {
                // Pipe died right before reuse: remove and let caller respawn.
                let mut runners = self.inner.runners.lock().unwrap_or_else(|e| e.into_inner());
                if runners
                    .get(agent_id)
                    .is_some_and(|runner| Arc::ptr_eq(runner, &existing))
                {
                    runners.remove(agent_id);
                }
                drop(runners);
                existing.terminate_now();
                None
            }
        }
    }

    async fn spawn_and_send(
        &self,
        agent_id: &str,
        text: &str,
        launch: AgySubagentLaunch,
    ) -> Result<SubagentSendResult, String> {
        let io = self.inner.options.spawner.spawn(&launch)?;
        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<String>();
        let mut stdin = io.stdin;
        tokio::spawn(async move {
            while let Some(line) = stdin_rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                if !line.ends_with('\n') && stdin.write_all(b"\n").await.is_err() {
                    break;
                }
                if stdin.flush().await.is_err() {
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });

        let mut lines = BufReader::new(io.stdout).lines();
        let mut kill = Some(io.kill);
        let stderr_buf = io.stderr;
        let wait_exit = io.wait_exit;

        let cleanup_on_err = |kill: &mut Option<Box<dyn FnOnce() + Send>>,
                              stdin_tx: &mpsc::UnboundedSender<String>,
                              err: String|
         -> String {
            let _ = stdin_tx.send(close_line(agent_id));
            if let Some(kill) = kill.take() {
                kill();
            }
            if let Some(buf) = &stderr_buf {
                let extra = buf
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .trim()
                    .to_owned();
                if !extra.is_empty() && !err.contains(&extra) {
                    return format!("{err} ({extra})");
                }
            }
            err
        };

        let handshake_ms = self.inner.options.handshake_timeout.as_millis() as u64;
        let handshake = async {
            // 1. initialize
            let init_line = encode_line(json!({
                "jsonrpc": "2.0",
                "id": INIT_REQUEST_ID,
                "method": "initialize",
                "params": {
                    "protocolVersion": 1,
                    "clientCapabilities": {},
                },
            }));
            stdin_tx
                .send(init_line)
                .map_err(|_| "AGY subagent stdin closed during initialize".to_owned())?;
            let init_resp = read_response(&mut lines, INIT_REQUEST_ID)
                .await
                .map_err(|e| format!("ACP initialize failed: {e}"))?;
            if let Some(err) = init_resp.get("error").and_then(Value::as_object) {
                return Err(format!("ACP initialize failed: {}", error_text(err)));
            }

            // 2. session/resume (never fall back to session/new!)
            let resume_line = encode_line(json!({
                "jsonrpc": "2.0",
                "id": RESUME_REQUEST_ID,
                "method": "session/resume",
                "params": {
                    "sessionId": agent_id,
                    "cwd": launch.cwd,
                    "mcpServers": [],
                },
            }));
            stdin_tx
                .send(resume_line)
                .map_err(|_| "AGY subagent stdin closed during session/resume".to_owned())?;
            let resume_resp = read_response(&mut lines, RESUME_REQUEST_ID)
                .await
                .map_err(|e| format!("Failed to resume AGY subagent session {agent_id}: {e}"))?;
            if let Some(err) = resume_resp.get("error").and_then(Value::as_object) {
                return Err(format!(
                    "Failed to resume AGY subagent session {agent_id}: {}",
                    error_text(err)
                ));
            }
            let result = resume_resp
                .get("result")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            Ok::<serde_json::Map<String, Value>, String>(result)
        };

        let resume_result = tokio::select! {
            res = handshake => res,
            () = sleep_ms(&*self.inner.options.clock, handshake_ms) => {
                Err(format!("AGY subagent handshake timed out for {agent_id}"))
            }
        };

        let resume_result = match resume_result {
            Ok(result) => result,
            Err(error) => return Err(cleanup_on_err(&mut kill, &stdin_tx, error)),
        };

        let session_id = resume_result
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(agent_id)
            .to_owned();

        let modes = resume_result.get("modes");
        let mut effective_mode = modes
            .and_then(|m| m.get("currentModeId"))
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
            .map(str::to_owned);
        let offered: Vec<&str> = modes
            .and_then(|m| m.get("availableModes"))
            .and_then(Value::as_array)
            .map(|modes| {
                modes
                    .iter()
                    .filter_map(|mode| mode.get("id").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let mut started_mode = None;
        if let Some(desired) = launch.mode.as_deref().filter(|m| !m.is_empty())
            && effective_mode.as_deref() != Some(desired)
            && (offered.is_empty() || offered.contains(&desired))
        {
            started_mode = effective_mode.replace(desired.to_owned());
            let mode_line = encode_line(json!({
                "jsonrpc": "2.0",
                "id": MODE_REQUEST_ID,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": desired,
                },
            }));
            if stdin_tx.send(mode_line).is_err() {
                return Err(cleanup_on_err(
                    &mut kill,
                    &stdin_tx,
                    "AGY subagent stdin closed before session/set_mode".into(),
                ));
            }
        }

        let dangerously_skip_permissions = launch
            .args
            .iter()
            .any(|arg| arg == "--dangerously-skip-permissions");

        let mut runner_state = RunnerState {
            session_id,
            next_prompt_seq: 0,
            active_prompt_id: None,
            queue: VecDeque::new(),
            last_error: None,
            effective_mode,
            started_mode,
            dangerously_skip_permissions,
            stdin_tx: Some(stdin_tx),
            kill,
            wait_exit,
            idle_generation: 0,
            idle_timer: None,
            reader_task: None,
            closing: false,
        };

        let (prompt_id, prompt_line) = runner_state.next_prompt_line(text);
        if runner_state
            .stdin_tx
            .as_ref()
            .is_none_or(|tx| tx.send(prompt_line).is_err())
        {
            runner_state.terminate_now();
            return Err("AGY subagent stdin closed before session/prompt".into());
        }
        runner_state.active_prompt_id = Some(prompt_id);

        let runner = Arc::new(Runner {
            state: Mutex::new(runner_state),
        });

        // Spawn background stdout reader before inserting so updates & prompt
        // completion are handled immediately.
        let manager = self.inner.clone();
        let reader_runner = runner.clone();
        let agent_key = agent_id.to_owned();
        let reader_handle = tokio::spawn(async move {
            run_reader_loop(manager, agent_key, reader_runner, lines).await;
        });
        runner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reader_task = Some(reader_handle);

        let replaced = self
            .inner
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent_id.to_owned(), runner);
        if let Some(old) = replaced {
            old.terminate_now();
        }

        Ok(SubagentSendResult {
            queued: false,
            running: true,
            queued_count: 0,
        })
    }

    /// Returns the current observable state for `agent_id`.
    pub fn state(&self, agent_id: &str) -> SubagentState {
        let runner = self
            .inner
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent_id)
            .cloned();
        if let Some(runner) = runner {
            let st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.closing {
                return SubagentState {
                    active: true,
                    running: st.active_prompt_id.is_some(),
                    queued: st.queue.len(),
                    error: st.last_error.clone(),
                };
            }
        }
        let error = self
            .inner
            .last_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent_id)
            .cloned();
        SubagentState {
            active: false,
            running: false,
            queued: 0,
            error,
        }
    }

    /// Cancels an active subagent runner's current turn (`session/cancel`) and
    /// clears its pending queue. Returns `true` if an active runner existed for
    /// `agent_id`.
    pub fn stop(&self, agent_id: &str) -> bool {
        let runner = self
            .inner
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent_id)
            .cloned();
        let Some(runner) = runner else {
            return false;
        };
        let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.closing {
            return false;
        }
        st.queue.clear();
        let cancel = encode_line(json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": {
                "sessionId": st.session_id,
            },
        }));
        st.stdin_tx
            .as_ref()
            .is_some_and(|tx| tx.send(cancel).is_ok())
    }

    /// Shuts down and terminates all active subagent child runners.
    pub fn shutdown(&self) {
        self.inner.shutdown_all();
    }
}

async fn read_response<R: AsyncRead + Unpin>(
    lines: &mut tokio::io::Lines<BufReader<R>>,
    expected_id: &str,
) -> Result<serde_json::Map<String, Value>, String> {
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return Err("process exited before responding".into()),
            Err(error) => return Err(format!("read error: {error}")),
        };
        let Ok(Value::Object(msg)) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if msg.contains_key("method") {
            continue;
        }
        if id_text(msg.get("id")) == expected_id {
            return Ok(msg);
        }
    }
}

async fn run_reader_loop<R: AsyncRead + Unpin>(
    manager: Arc<ManagerInner>,
    agent_id: String,
    runner: Arc<Runner>,
    mut lines: tokio::io::Lines<BufReader<R>>,
) {
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(Value::Object(msg)) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = msg.get("method").and_then(Value::as_str);
        let raw_id = msg.get("id");

        // 1. Notification (method, no id): ignore session/update etc.
        if method.is_some() && raw_id.is_none() {
            continue;
        }

        // 2. Server -> client request (method + id)
        if let (Some(method), Some(raw_id)) = (method, raw_id) {
            let reply = {
                let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.closing {
                    break;
                }
                if method == "session/request_permission" {
                    let params = msg
                        .get("params")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    let (response, err) =
                        build_permission_reply(raw_id, &params, st.auto_allow_permissions());
                    if let Some(err) = err {
                        st.last_error = Some(err);
                    }
                    response
                } else {
                    encode_line(json!({
                        "jsonrpc": "2.0",
                        "id": raw_id,
                        "error": {
                            "code": -32601,
                            "message": format!("Method not supported by subagent runner: {method}"),
                        },
                    }))
                }
            };
            let tx = runner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .stdin_tx
                .clone();
            if let Some(tx) = tx {
                let _ = tx.send(reply);
            }
            continue;
        }

        // 3. Response (id, result/error)
        let req_id = id_text(raw_id);
        if req_id.is_empty() {
            continue;
        }
        let error = msg.get("error").and_then(Value::as_object);

        let schedule_idle = {
            let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closing {
                break;
            }
            if req_id == MODE_REQUEST_ID {
                let started = st.started_mode.take();
                if error.is_some() {
                    st.effective_mode = started;
                }
                None
            } else if st.active_prompt_id.as_deref() == Some(req_id.as_str()) {
                st.active_prompt_id = None;
                if let Some(err) = error {
                    st.last_error = Some(error_text(err));
                }
                if let Some(next_text) = st.queue.pop_front() {
                    st.last_error = None;
                    let (next_id, next_line) = st.next_prompt_line(&next_text);
                    if st
                        .stdin_tx
                        .as_ref()
                        .is_some_and(|tx| tx.send(next_line).is_ok())
                    {
                        st.active_prompt_id = Some(next_id);
                        None
                    } else {
                        st.last_error =
                            Some("AGY subagent stdin closed while draining queue".into());
                        break;
                    }
                } else {
                    st.idle_generation = st.idle_generation.wrapping_add(1);
                    Some(st.idle_generation)
                }
            } else {
                None
            }
        };

        if let Some(generation) = schedule_idle {
            manager.schedule_idle_cleanup(&agent_id, &runner, generation);
        }
    }

    // Stdout closed: clean up runner if it is still registered.
    let final_error = {
        let mut runners = manager.runners.lock().unwrap_or_else(|e| e.into_inner());
        let is_current = runners
            .get(&agent_id)
            .is_some_and(|existing| Arc::ptr_eq(existing, &runner));
        let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
        let was_closing = st.closing;
        st.closing = true;
        st.cancel_idle_timer();
        st.stdin_tx = None;
        if let Some(kill) = st.kill.take() {
            kill();
        }
        st.wait_exit = None;
        let err = if !was_closing {
            if st.active_prompt_id.is_some() || !st.queue.is_empty() {
                st.last_error
                    .clone()
                    .or_else(|| Some("AGY subagent process exited unexpectedly".into()))
            } else {
                st.last_error.clone()
            }
        } else {
            None
        };
        st.active_prompt_id = None;
        st.queue.clear();
        if is_current {
            runners.remove(&agent_id);
        }
        err
    };

    if let Some(err) = final_error {
        manager
            .last_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent_id, err);
    }
}

fn build_permission_reply(
    raw_id: &Value,
    params: &serde_json::Map<String, Value>,
    auto_allow: bool,
) -> (String, Option<String>) {
    let tool_name = params
        .get("toolCall")
        .and_then(Value::as_object)
        .and_then(|tc| tc.get("title").or_else(|| tc.get("kind")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("tool");
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let find_option = |kinds: &[&str]| -> Option<String> {
        for kind in kinds {
            if let Some(id) = options.iter().find_map(|opt| {
                let opt = opt.as_object()?;
                (opt.get("kind").and_then(Value::as_str) == Some(*kind))
                    .then(|| opt.get("optionId").and_then(Value::as_str))
                    .flatten()
                    .map(str::to_owned)
            }) {
                return Some(id);
            }
        }
        None
    };

    let (outcome, err) = if auto_allow {
        match find_option(&["allow_once", "allow_always"]) {
            Some(option_id) => (json!({"outcome": "selected", "optionId": option_id}), None),
            None => (
                json!({"outcome": "cancelled"}),
                Some(format!(
                    "Permission cancelled for {tool_name}: no allow option offered"
                )),
            ),
        }
    } else {
        let outcome = match find_option(&["reject_once", "reject_always"]) {
            Some(option_id) => json!({"outcome": "selected", "optionId": option_id}),
            None => json!({"outcome": "cancelled"}),
        };
        (
            outcome,
            Some(format!(
                "Permission rejected for {tool_name} (subagent runs non-interactively)"
            )),
        )
    };

    let reply = encode_line(json!({
        "jsonrpc": "2.0",
        "id": raw_id,
        "result": {
            "outcome": outcome,
        },
    }));
    (reply, err)
}

fn close_line(session_id: &str) -> String {
    encode_line(json!({
        "jsonrpc": "2.0",
        "id": CLOSE_REQUEST_ID,
        "method": "session/close",
        "params": {
            "sessionId": session_id,
        },
    }))
}

fn encode_line(value: Value) -> String {
    serde_json::to_string(&value).unwrap_or_default()
}

fn id_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn error_text(err: &serde_json::Map<String, Value>) -> String {
    err.get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .unwrap_or("ACP error")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use roamgate_base::clock::TokioClock;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::sync::Notify;

    use super::*;

    /// Recorded RPC message received by the fake ACP server.
    #[derive(Clone, Debug)]
    struct FakeAcpState {
        received: Arc<Mutex<Vec<Value>>>,
        spawns: Arc<AtomicUsize>,
        killed: Arc<AtomicBool>,
        prompt_release: Arc<Notify>,
        hold_prompts: Arc<AtomicBool>,
        resume_error: Arc<Mutex<Option<String>>>,
        ask_permission: Arc<AtomicBool>,
        permission_replies: Arc<Mutex<Vec<Value>>>,
        modes: Arc<Mutex<Option<Value>>>,
    }

    impl Default for FakeAcpState {
        fn default() -> Self {
            Self {
                received: Arc::new(Mutex::new(Vec::new())),
                spawns: Arc::new(AtomicUsize::new(0)),
                killed: Arc::new(AtomicBool::new(false)),
                prompt_release: Arc::new(Notify::new()),
                hold_prompts: Arc::new(AtomicBool::new(false)),
                resume_error: Arc::new(Mutex::new(None)),
                ask_permission: Arc::new(AtomicBool::new(false)),
                permission_replies: Arc::new(Mutex::new(Vec::new())),
                modes: Arc::new(Mutex::new(None)),
            }
        }
    }

    struct FakeAcpSpawner {
        state: FakeAcpState,
    }

    impl SubagentSpawner for FakeAcpSpawner {
        fn spawn(&self, _launch: &AgySubagentLaunch) -> Result<SubagentIo, String> {
            self.state.spawns.fetch_add(1, Ordering::SeqCst);
            let (client_in, server_in) = tokio::io::duplex(64 * 1024);
            let (server_out, client_out) = tokio::io::duplex(64 * 1024);
            let state = self.state.clone();
            let (kill_tx, mut kill_rx) = oneshot::channel::<()>();
            let (exit_tx, exit_rx) = oneshot::channel::<Option<i32>>();
            tokio::spawn(async move {
                let mut reader = BufReader::new(server_in).lines();
                let mut writer = server_out;
                let mut in_flight_prompt: Option<Value> = None;
                let mut next_perm_id: u64 = 100;

                loop {
                    tokio::select! {
                        _ = &mut kill_rx => {
                            state.killed.store(true, Ordering::SeqCst);
                            break;
                        }
                        () = state.prompt_release.notified(), if in_flight_prompt.is_some() => {
                            let id = in_flight_prompt.take().unwrap();
                            let resp = json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {"stopReason": "end_turn"},
                            });
                            let line = format!("{}\n", serde_json::to_string(&resp).unwrap());
                            if writer.write_all(line.as_bytes()).await.is_err() {
                                break;
                            }
                            let _ = writer.flush().await;
                        }
                        line = reader.next_line() => {
                            let Ok(Some(line)) = line else {
                                break;
                            };
                            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                                continue;
                            };
                            state.received.lock().unwrap().push(msg.clone());

                            // Response to server->client request (permission)
                            if msg.get("method").is_none() && msg.get("id").is_some() {
                                state.permission_replies.lock().unwrap().push(msg);
                                continue;
                            }

                            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                            let id = msg.get("id").cloned();
                            match method {
                                "initialize" => {
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {"protocolVersion": 1},
                                    });
                                    let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                    let _ = writer.flush().await;
                                }
                                "session/resume" => {
                                    let err = state.resume_error.lock().unwrap().clone();
                                    let resp = if let Some(err) = err {
                                        json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "error": {"code": -32000, "message": err},
                                        })
                                    } else {
                                        let session_id = msg["params"]["sessionId"].as_str().unwrap_or("");
                                        let mut res = json!({"sessionId": session_id});
                                        if let Some(modes) = state.modes.lock().unwrap().clone() {
                                            res["modes"] = modes;
                                        }
                                        json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "result": res,
                                        })
                                    };
                                    let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                    let _ = writer.flush().await;
                                }
                                "session/set_mode" => {
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {},
                                    });
                                    let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                    let _ = writer.flush().await;
                                }
                                "session/prompt" => {
                                    if state.ask_permission.load(Ordering::SeqCst) {
                                        next_perm_id += 1;
                                        let perm = json!({
                                            "jsonrpc": "2.0",
                                            "id": next_perm_id,
                                            "method": "session/request_permission",
                                            "params": {
                                                "sessionId": msg["params"]["sessionId"],
                                                "toolCall": {
                                                    "toolCallId": "tc-1",
                                                    "title": "run_command",
                                                    "kind": "execute",
                                                },
                                                "options": [
                                                    {"optionId": "allow-1", "kind": "allow_once"},
                                                    {"optionId": "reject-1", "kind": "reject_once"},
                                                ],
                                            },
                                        });
                                        let _ = writer.write_all(format!("{}\n", perm).as_bytes()).await;
                                        let _ = writer.flush().await;
                                    }
                                    if state.hold_prompts.load(Ordering::SeqCst) {
                                        in_flight_prompt = id;
                                    } else {
                                        let resp = json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "result": {"stopReason": "end_turn"},
                                        });
                                        let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                        let _ = writer.flush().await;
                                    }
                                }
                                "session/cancel" => {
                                    if let Some(prompt_id) = in_flight_prompt.take() {
                                        let resp = json!({
                                            "jsonrpc": "2.0",
                                            "id": prompt_id,
                                            "result": {"stopReason": "cancelled"},
                                        });
                                        let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                        let _ = writer.flush().await;
                                    }
                                }
                                "session/close" => {
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {},
                                    });
                                    let _ = writer.write_all(format!("{}\n", resp).as_bytes()).await;
                                    let _ = writer.flush().await;
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let _ = exit_tx.send(Some(0));
            });

            let killed = self.state.killed.clone();
            Ok(SubagentIo {
                stdin: Box::new(client_in),
                stdout: Box::new(client_out),
                kill: Box::new(move || {
                    killed.store(true, Ordering::SeqCst);
                    let _ = kill_tx.send(());
                }),
                wait_exit: Some(Box::pin(async move { exit_rx.await.ok().flatten() })),
                stderr: None,
            })
        }
    }

    async fn settle() {
        for _ in 0..40 {
            tokio::task::yield_now().await;
        }
    }

    fn make_manager(state: FakeAcpState, idle_timeout: Duration) -> AgySubagentManager {
        let clock = Arc::new(TokioClock::starting_at(1_767_225_600_000));
        let mut opts =
            AgySubagentOptions::new(clock).with_spawner(Arc::new(FakeAcpSpawner { state }));
        opts.idle_timeout = idle_timeout;
        AgySubagentManager::new(opts)
    }

    fn sample_launch(mode: Option<&str>) -> AgySubagentLaunch {
        AgySubagentLaunch {
            program: "agy".into(),
            args: vec!["acp".into(), "--stdio".into()],
            cwd: "/work/repo".into(),
            env: Vec::new(),
            unset: Vec::new(),
            mode: mode.map(str::to_owned),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn handshake_resumes_sets_mode_and_delivers_prompt() {
        let state = FakeAcpState::default();
        *state.modes.lock().unwrap() = Some(json!({
            "currentModeId": "default",
            "availableModes": [{"id": "default"}, {"id": "auto"}],
        }));
        state.hold_prompts.store(true, Ordering::SeqCst);
        let mgr = make_manager(state.clone(), DEFAULT_IDLE_TIMEOUT);

        let res = mgr
            .send("sub-123", "Check the logs", sample_launch(Some("auto")))
            .await
            .unwrap();
        assert_eq!(
            res,
            SubagentSendResult {
                queued: false,
                running: true,
                queued_count: 0,
            }
        );
        settle().await;

        let methods: Vec<String> = state
            .received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|m| m.get("method").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(
            methods,
            vec![
                "initialize",
                "session/resume",
                "session/set_mode",
                "session/prompt",
            ]
        );
        {
            let received = state.received.lock().unwrap();
            assert_eq!(received[1]["params"]["sessionId"], "sub-123");
            assert_eq!(received[1]["params"]["cwd"], "/work/repo");
            assert_eq!(received[2]["params"]["modeId"], "auto");
            assert_eq!(received[3]["params"]["prompt"][0]["text"], "Check the logs");
        }

        assert_eq!(
            mgr.state("sub-123"),
            SubagentState {
                active: true,
                running: true,
                queued: 0,
                error: None,
            }
        );

        state.prompt_release.notify_one();
        settle().await;
        assert_eq!(
            mgr.state("sub-123"),
            SubagentState {
                active: true,
                running: false,
                queued: 0,
                error: None,
            }
        );
        mgr.shutdown();
    }

    #[tokio::test(start_paused = true)]
    async fn queues_second_prompt_mid_turn_and_drains_sequentially() {
        let state = FakeAcpState::default();
        state.hold_prompts.store(true, Ordering::SeqCst);
        let mgr = make_manager(state.clone(), DEFAULT_IDLE_TIMEOUT);

        let first = mgr
            .send("sub-q", "First prompt", sample_launch(None))
            .await
            .unwrap();
        assert_eq!(
            first,
            SubagentSendResult {
                queued: false,
                running: true,
                queued_count: 0,
            }
        );
        settle().await;

        // Second and third prompts while first is in flight.
        let second = mgr
            .send("sub-q", "Second prompt", sample_launch(None))
            .await
            .unwrap();
        assert_eq!(
            second,
            SubagentSendResult {
                queued: true,
                running: true,
                queued_count: 1,
            }
        );
        let third = mgr
            .send("sub-q", "Third prompt", sample_launch(None))
            .await
            .unwrap();
        assert_eq!(
            third,
            SubagentSendResult {
                queued: true,
                running: true,
                queued_count: 2,
            }
        );
        // Reused the existing runner (only 1 spawn).
        assert_eq!(state.spawns.load(Ordering::SeqCst), 1);
        assert_eq!(
            mgr.state("sub-q"),
            SubagentState {
                active: true,
                running: true,
                queued: 2,
                error: None,
            }
        );

        // Only First prompt should have been dispatched so far.
        let prompts = || -> Vec<String> {
            state
                .received
                .lock()
                .unwrap()
                .iter()
                .filter(|m| m.get("method").and_then(Value::as_str) == Some("session/prompt"))
                .map(|m| {
                    m["params"]["prompt"][0]["text"]
                        .as_str()
                        .unwrap()
                        .to_owned()
                })
                .collect()
        };
        assert_eq!(prompts(), vec!["First prompt"]);

        // Complete prompt 1 -> prompt 2 dispatches automatically.
        state.prompt_release.notify_one();
        settle().await;
        assert_eq!(prompts(), vec!["First prompt", "Second prompt"]);
        assert_eq!(mgr.state("sub-q").queued, 1);
        assert!(mgr.state("sub-q").running);

        // Complete prompt 2 -> prompt 3 dispatches automatically.
        state.prompt_release.notify_one();
        settle().await;
        assert_eq!(
            prompts(),
            vec!["First prompt", "Second prompt", "Third prompt"]
        );
        assert_eq!(mgr.state("sub-q").queued, 0);
        assert!(mgr.state("sub-q").running);

        // Complete prompt 3 -> idle.
        state.prompt_release.notify_one();
        settle().await;
        assert_eq!(
            mgr.state("sub-q"),
            SubagentState {
                active: true,
                running: false,
                queued: 0,
                error: None,
            }
        );
        mgr.shutdown();
    }

    #[tokio::test(start_paused = true)]
    async fn stop_sends_session_cancel_and_clears_queue() {
        let state = FakeAcpState::default();
        state.hold_prompts.store(true, Ordering::SeqCst);
        let mgr = make_manager(state.clone(), DEFAULT_IDLE_TIMEOUT);

        mgr.send("sub-stop", "Prompt 1", sample_launch(None))
            .await
            .unwrap();
        mgr.send("sub-stop", "Queued 2", sample_launch(None))
            .await
            .unwrap();
        settle().await;
        assert_eq!(mgr.state("sub-stop").queued, 1);

        assert!(mgr.stop("sub-stop"));
        assert!(!mgr.stop("nonexistent"));
        settle().await;

        let received = state.received.lock().unwrap();
        assert!(received.iter().any(|m| {
            m.get("method").and_then(Value::as_str) == Some("session/cancel")
                && m["params"]["sessionId"] == "sub-stop"
        }));
        let prompt_count = received
            .iter()
            .filter(|m| m.get("method").and_then(Value::as_str) == Some("session/prompt"))
            .count();
        assert_eq!(
            prompt_count, 1,
            "queued prompt must not be dispatched after stop"
        );
        drop(received);

        assert_eq!(
            mgr.state("sub-stop"),
            SubagentState {
                active: true,
                running: false,
                queued: 0,
                error: None,
            }
        );
        mgr.shutdown();
    }

    #[tokio::test(start_paused = true)]
    async fn resume_error_fails_cleanly_without_creating_new_session() {
        let state = FakeAcpState::default();
        *state.resume_error.lock().unwrap() = Some("session not found".into());
        let mgr = make_manager(state.clone(), DEFAULT_IDLE_TIMEOUT);

        let err = mgr
            .send("missing-sub", "Hello", sample_launch(None))
            .await
            .unwrap_err();
        assert!(err.contains("session not found"), "got: {err}");

        let methods: Vec<String> = state
            .received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|m| m.get("method").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert!(methods.contains(&"initialize".to_owned()));
        assert!(methods.contains(&"session/resume".to_owned()));
        assert!(
            !methods.contains(&"session/new".to_owned()),
            "must never fall back to session/new"
        );
        assert!(state.killed.load(Ordering::SeqCst));

        let st = mgr.state("missing-sub");
        assert!(!st.active);
        assert!(!st.running);
        assert_eq!(st.queued, 0);
        assert!(
            st.error
                .as_deref()
                .is_some_and(|e| e.contains("session not found"))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn permission_requests_auto_allow_in_auto_mode_and_reject_in_default_mode() {
        // 1. auto mode -> allow_once, no error
        let state_auto = FakeAcpState::default();
        state_auto.ask_permission.store(true, Ordering::SeqCst);
        let mgr_auto = make_manager(state_auto.clone(), DEFAULT_IDLE_TIMEOUT);
        mgr_auto
            .send("sub-auto", "Run tests", sample_launch(Some("auto")))
            .await
            .unwrap();
        settle().await;
        {
            let replies = state_auto.permission_replies.lock().unwrap();
            assert_eq!(replies.len(), 1);
            assert_eq!(replies[0]["result"]["outcome"]["optionId"], "allow-1");
            assert_eq!(mgr_auto.state("sub-auto").error, None);
        }
        mgr_auto.shutdown();

        // 2. default mode -> reject_once, records last_error
        let state_def = FakeAcpState::default();
        state_def.ask_permission.store(true, Ordering::SeqCst);
        let mgr_def = make_manager(state_def.clone(), DEFAULT_IDLE_TIMEOUT);
        mgr_def
            .send("sub-def", "Run tests", sample_launch(None))
            .await
            .unwrap();
        settle().await;
        let replies = state_def.permission_replies.lock().unwrap();
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0]["result"]["outcome"]["optionId"], "reject-1");
        let err = mgr_def.state("sub-def").error;
        assert!(
            err.as_deref()
                .is_some_and(|e| e.contains("Permission rejected")),
            "expected permission rejection error, got {err:?}"
        );
        drop(replies);
        mgr_def.shutdown();
    }

    #[tokio::test(start_paused = true)]
    async fn idle_cleanup_sends_session_close_and_removes_runner() {
        let state = FakeAcpState::default();
        let mgr = make_manager(state.clone(), Duration::from_secs(300));

        mgr.send("sub-idle", "Quick question", sample_launch(None))
            .await
            .unwrap();
        settle().await;
        assert_eq!(
            mgr.state("sub-idle"),
            SubagentState {
                active: true,
                running: false,
                queued: 0,
                error: None,
            }
        );

        // Before 5 minutes, still active.
        tokio::time::advance(Duration::from_secs(299)).await;
        settle().await;
        assert!(mgr.state("sub-idle").active);

        // Past 5 minutes, session/close is sent and runner is removed.
        tokio::time::advance(Duration::from_secs(2)).await;
        settle().await;
        assert_eq!(
            mgr.state("sub-idle"),
            SubagentState {
                active: false,
                running: false,
                queued: 0,
                error: None,
            }
        );
        assert!(state.received.lock().unwrap().iter().any(|m| {
            m.get("method").and_then(Value::as_str) == Some("session/close")
                && m["params"]["sessionId"] == "sub-idle"
        }));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn process_spawner_runs_configurable_mock_acp_script_and_cleans_up() {
        let script = r#"
import json, sys
for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    rid = msg.get("id")
    if method == "initialize":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1}}), flush=True)
    elif method == "session/resume":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": msg["params"]["sessionId"]}}), flush=True)
    elif method == "session/prompt":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}}), flush=True)
    elif method == "session/close":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {}}), flush=True)
        break
"#;
        let clock = Arc::new(TokioClock::starting_at(1_767_225_600_000));
        let builder: SubagentCommandBuilder = Arc::new(move |_launch| SpawnCommand {
            program: "python3".into(),
            args: vec!["-u".into(), "-c".into(), script.into()],
            cwd: None,
            env: Vec::new(),
            unset: Vec::new(),
        });
        let mut opts = AgySubagentOptions::new(clock).with_command_builder(Some(builder));
        opts.idle_timeout = Duration::from_millis(80);
        let mgr = AgySubagentManager::new(opts);

        let sent = mgr
            .send("real-proc-1", "Hello real process", sample_launch(None))
            .await
            .unwrap();
        assert!(!sent.queued);
        assert!(sent.running);

        // Wait for prompt completion and idle cleanup.
        tokio::time::sleep(Duration::from_millis(250)).await;
        let st = mgr.state("real-proc-1");
        assert!(!st.active, "expected idle cleanup to close child: {st:?}");
        assert_eq!(st.error, None);
    }
}
