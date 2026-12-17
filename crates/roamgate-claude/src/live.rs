//! An agent's Claude Code session kept open, reachable from the Claude app
//! (Remote Control): one `claude -p` with stream-json in and out whose
//! input stays open, so a message typed in claude.ai/code or the Claude
//! app reaches it between Roamgate's own turns. Remote Control is turned
//! on through the control protocol (`remote_control`, named, kept on
//! claude.ai when the process exits and reattached by the next one), so a
//! restart keeps one session in the app.
//!
//! The agent's turns are written into it; its tools are served for the
//! process's lifetime and bound to the turn that runs (a call made before
//! a turn took it waits). Every turn's output starts at its own message
//! replayed (`--replay-user-messages`): a replayed message the agent did
//! not write is the user's from the app, which joins the running turn or,
//! between turns, starts one the agent is told about ([`LiveHooks`]) and
//! takes over ([`crate::ClaudeTurn::adopt`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use roamgate_agents::js;
use roamgate_base::paths::{DataContext, random_uuid};
use roamgate_base::private::{OpenMode, create_dir_all_mode, open_nofollow};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use crate::driver::{
    CLAUDE_CODE_EFFORTS, CLAUDE_CODE_MODELS, CLAUDE_CODE_PROVIDER, ClaudeTurn, CommandSource,
    LimitNotice, NOT_RETRIED, SessionArgs, SpawnOptions, StreamReader, SystemPrompt, TurnEvent,
    claude_code_pointer, command_env, is_claude_code_pointer, session_args, spawn_claude_process,
};
use crate::mcp::{ClaudeError, ClaudeMcp, McpLease, McpTool, McpTurn, SourcesSink};

/// The name the session has in the Claude app by default.
pub const LIVE_NAME: &str = "Ranger";
/// Where the Remote Control session to reattach is kept, in the agent's
/// private `claude` folder.
const REMOTE_FILE: &str = "remote-control.json";
/// How long a tool call made before any turn took it waits.
const UNBOUND_WAIT: Duration = Duration::from_secs(300);
/// How long a stopped turn may take to end before its process is killed.
const INTERRUPT_WAIT: Duration = Duration::from_secs(10);
/// How often the wanted state is checked again (the setting may change).
const RECONCILE_EVERY: Duration = Duration::from_secs(3);
/// After a session that failed to start or ended by itself.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Lines kept of a turn from the app nobody took yet.
const MAX_PENDING_LINES: usize = 20_000;
/// How long a turn from the app nobody took yet keeps the process from a
/// restart between turns: the agent takes it within moments, else it never
/// will (its send failed).
const PENDING_HOLD: Duration = Duration::from_secs(120);

// ------------------------------------------------------------ the process

/// A live `claude` process as channels: lines to its input, lines of its
/// output (closed once it exited), and its kill.
pub struct LiveProcess {
    pub input: mpsc::UnboundedSender<String>,
    pub output: mpsc::UnboundedReceiver<String>,
    pub kill: CancellationToken,
}

/// Starts a live process with these arguments in this folder.
pub type LiveSpawn =
    Arc<dyn Fn(Vec<String>, PathBuf) -> Result<LiveProcess, ClaudeError> + Send + Sync>;

/// The default live spawn: the command resolved at each start, with this
/// process's environment less the `HERDR_*` variables, then the
/// command's.
pub fn spawn_live(command: CommandSource) -> LiveSpawn {
    Arc::new(move |args, cwd| {
        let resolved = command.resolve()?;
        let base = std::env::vars()
            .filter(|(name, _)| !name.starts_with("HERDR_"))
            .collect();
        let mut argv = vec![resolved.program.clone()];
        argv.extend(args);
        let mut process = spawn_claude_process(SpawnOptions {
            argv,
            cwd: Some(cwd),
            env: Some(command_env(&resolved, base)),
            on_exit: None,
        })?;
        let (Some(mut stdin), Some(mut stdout)) = (process.take_stdin(), process.take_stdout())
        else {
            return Err(ClaudeError::internal("Claude Code has no pipes"));
        };
        let (input, mut lines_in) = mpsc::unbounded_channel::<String>();
        let (lines_out, output) = mpsc::unbounded_channel();
        let kill = CancellationToken::new();
        tokio::spawn(async move {
            while let Some(line) = lines_in.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            // The input closed: the process ends once it has answered.
        });
        tokio::spawn(async move {
            let mut line = Vec::new();
            loop {
                line.clear();
                match stdout.read_until(b'\n', &mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line.last() == Some(&b'\n') {
                            line.pop();
                        }
                        if lines_out
                            .send(String::from_utf8_lossy(&line).into_owned())
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        let killed = kill.clone();
        tokio::spawn(async move {
            use crate::driver::ClaudeProcess;
            let kill_now = tokio::select! {
                _ = killed.cancelled() => true,
                _ = process.wait() => false,
            };
            if kill_now {
                process.kill();
                let _ = process.wait().await;
            }
        });
        Ok(LiveProcess {
            input,
            output,
            kill,
        })
    })
}

// ------------------------------------------------------------ the router

/// What a turn reading the session gets.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RunLine {
    Line(String),
    /// A message from the app joined it.
    Joined(String),
    /// The process ended.
    End,
}

/// A user message the session replayed: its id and text.
fn replayed(event: &Value) -> Option<(String, String)> {
    if event.get("type").and_then(Value::as_str) != Some("user")
        || event.get("isReplay") != Some(&Value::Bool(true))
        || event.get("isSynthetic") == Some(&Value::Bool(true))
        || event
            .get("parent_tool_use_id")
            .is_some_and(|id| !id.is_null())
    {
        return None;
    }
    let uuid = event.get("uuid").and_then(Value::as_str)?.to_owned();
    let text = match event
        .get("message")
        .and_then(|message| message.get("content"))
    {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => {
            if parts.iter().any(|part| part["type"] == "tool_result") {
                return None;
            }
            parts
                .iter()
                .filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return None,
    };
    Some((uuid, text))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Nobody,
    Run,
    Pending,
}

struct RunSlot {
    uuid: String,
    tx: mpsc::UnboundedSender<RunLine>,
}

struct Pending {
    uuid: String,
    lines: Vec<RunLine>,
    done: bool,
    since: std::time::Instant,
}

/// Who each line of the session's output is for.
pub(crate) struct Router {
    run: Option<RunSlot>,
    pending: Option<Pending>,
    owner: Owner,
}

impl Router {
    pub(crate) fn new() -> Self {
        Self {
            run: None,
            pending: None,
            owner: Owner::Nobody,
        }
    }

    /// A line of output; a message from the app that starts a turn of its
    /// own comes back `(uuid, text)`.
    pub(crate) fn line(&mut self, line: String) -> Option<(String, String)> {
        let event = js::parse(&line).unwrap_or(Value::Null);
        if let Some((uuid, text)) = replayed(&event) {
            if self.run.as_ref().is_some_and(|run| run.uuid == uuid) {
                // The run's own message: its output starts here.
                self.owner = Owner::Run;
                return None;
            }
            match self.owner {
                Owner::Run => {
                    if let Some(run) = &self.run {
                        let _ = run.tx.send(RunLine::Joined(text));
                    }
                    return None;
                }
                Owner::Pending => {
                    if let Some(pending) = self.pending.as_mut() {
                        pending.lines.push(RunLine::Joined(text));
                    }
                    return None;
                }
                Owner::Nobody => {
                    if let Some(dropped) = self.pending.take() {
                        tracing::warn!(
                            uuid = dropped.uuid,
                            "a turn from the Claude app was never taken"
                        );
                    }
                    self.pending = Some(Pending {
                        uuid: uuid.clone(),
                        lines: Vec::new(),
                        done: false,
                        since: std::time::Instant::now(),
                    });
                    self.owner = Owner::Pending;
                    return Some((uuid, text));
                }
            }
        }
        let result = event.get("type").and_then(Value::as_str) == Some("result");
        match self.owner {
            Owner::Run => {
                if let Some(run) = &self.run {
                    let _ = run.tx.send(RunLine::Line(line));
                }
            }
            Owner::Pending => {
                if let Some(pending) = self.pending.as_mut() {
                    if pending.lines.len() < MAX_PENDING_LINES || result {
                        pending.lines.push(RunLine::Line(line));
                    }
                    if result {
                        pending.done = true;
                    }
                }
            }
            Owner::Nobody => {}
        }
        if result {
            self.owner = Owner::Nobody;
        }
        None
    }

    /// A run reads the session from now on: its own message `uuid`
    /// (written next), or the app's it takes over (`adopt`), whose output
    /// so far it gets at once. False when there is no such message.
    pub(crate) fn attach(
        &mut self,
        uuid: &str,
        tx: mpsc::UnboundedSender<RunLine>,
        adopt: bool,
    ) -> bool {
        if adopt {
            let Some(pending) = self.pending.take_if(|pending| pending.uuid == uuid) else {
                return false;
            };
            for line in pending.lines {
                let _ = tx.send(line);
            }
            if !pending.done && self.owner == Owner::Pending {
                self.owner = Owner::Run;
            }
        }
        self.run = Some(RunSlot {
            uuid: uuid.to_owned(),
            tx,
        });
        true
    }

    /// A message from the app waits for the agent to take it over: the
    /// process holding it must not be restarted under it (its turn would be
    /// lost), until [`PENDING_HOLD`] passed.
    pub(crate) fn holds_pending(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.since.elapsed() < PENDING_HOLD)
    }

    pub(crate) fn detach(&mut self) {
        self.run = None;
        if self.owner == Owner::Run {
            self.owner = Owner::Nobody;
        }
    }

    /// The process ended: a run reading it is told.
    pub(crate) fn closed(&mut self) {
        if let Some(run) = &self.run {
            let _ = run.tx.send(RunLine::End);
        }
        self.pending = None;
        self.owner = Owner::Nobody;
    }
}

// ------------------------------------------------------------ the tools

struct Bound {
    tools: Vec<McpTool>,
    cancel: CancellationToken,
    sources: SourcesSink,
}

/// The tools of the turn that runs, for the session's lifetime lease.
#[derive(Default)]
struct Binding {
    bound: Mutex<Option<Arc<Bound>>>,
    changed: Notify,
}

impl Binding {
    /// Sources a tool cited, to the bound turn.
    fn sources(self: &Arc<Self>) -> SourcesSink {
        let binding = Arc::downgrade(self);
        Arc::new(move |sources| {
            let bound = binding
                .upgrade()
                .and_then(|binding| binding.bound.lock().unwrap().clone());
            if let Some(bound) = bound {
                (bound.sources)(sources);
            }
        })
    }

    fn bind(&self, bound: Option<Bound>) {
        *self.bound.lock().unwrap() = bound.map(Arc::new);
        self.changed.notify_waiters();
    }

    async fn current(&self) -> Option<Arc<Bound>> {
        let deadline = tokio::time::Instant::now() + UNBOUND_WAIT;
        loop {
            let changed = self.changed.notified();
            if let Some(bound) = self.bound.lock().unwrap().clone() {
                return Some(bound);
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return None;
            }
        }
    }
}

/// The listed tools, each calling the bound turn's tool of its name.
fn bound_tools(listing: Vec<McpTool>, binding: &Arc<Binding>) -> Vec<McpTool> {
    listing
        .into_iter()
        .map(|tool| {
            let binding = binding.clone();
            let name = tool.name.clone();
            McpTool {
                call: Arc::new(move |arguments, _cancel| {
                    let binding = binding.clone();
                    let name = name.clone();
                    Box::pin(async move {
                        let Some(bound) = binding.current().await else {
                            return Err(ClaudeError::user(
                                "Ranger has not taken this message yet. Try again.",
                            ));
                        };
                        let Some(tool) = bound.tools.iter().find(|tool| tool.name == name) else {
                            return Err(ClaudeError::user(format!(
                                "{name} is not available in this turn"
                            )));
                        };
                        (tool.call)(arguments, bound.cancel.clone()).await
                    }) as BoxFuture<'static, _>
                }),
                ..tool
            }
        })
        .collect()
}

// ------------------------------------------------------------ the session

/// Where the session stands, as the agent shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveStatus {
    /// `off`, `starting`, `connecting`, `connected` or `failed`.
    pub state: &'static str,
    pub name: String,
    /// The account it runs on (none: your own sign-in).
    pub account: Option<String>,
    pub session_url: Option<String>,
    pub detail: Option<String>,
}

impl LiveStatus {
    fn off() -> Self {
        Self {
            state: "off",
            name: LIVE_NAME.to_owned(),
            account: None,
            session_url: None,
            detail: None,
        }
    }

    pub fn to_value(&self) -> Value {
        let mut value = json!({ "state": self.state, "name": self.name });
        if let Some(account) = &self.account {
            value["account"] = json!(account);
        }
        if let Some(url) = &self.session_url {
            value["session_url"] = json!(url);
        }
        if let Some(detail) = &self.detail {
            value["detail"] = json!(detail);
        }
        value
    }
}

/// What the agent is told: a message from the app started a turn (its
/// request id, [`inbound_request_id`], and text), and the status changed.
#[derive(Clone)]
pub struct LiveHooks {
    pub inbound: Arc<dyn Fn(String, String) + Send + Sync>,
    pub changed: Arc<dyn Fn() + Send + Sync>,
}

/// The prefix of a request id that takes over a turn from the app.
pub const INBOUND_PREFIX: &str = "claude-app:";

pub fn inbound_request_id(uuid: &str) -> String {
    format!("{INBOUND_PREFIX}{uuid}")
}

/// The app's message a request takes over, if it is one.
pub fn adopted(request_id: Option<&str>) -> Option<String> {
    request_id
        .and_then(|id| id.strip_prefix(INBOUND_PREFIX))
        .filter(|uuid| !uuid.is_empty())
        .map(str::to_owned)
}

/// [`LiveSession::new`]'s options.
pub struct LiveOptions {
    /// The agent's directory: the session runs in its private `claude`
    /// folder, as its turns do.
    pub directory: PathBuf,
    pub data: DataContext,
    pub mcp: ClaudeMcp,
    pub spawn: LiveSpawn,
    pub system_prompt: SystemPrompt,
    pub limit_notice: LimitNotice,
    /// The tools to list before a turn gave its own, given whether the
    /// session is automatic.
    pub listing: Arc<dyn Fn(bool) -> Vec<McpTool> + Send + Sync>,
    /// Whether the session is wanted now (the setting).
    pub wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// What else restarts the session when it changes (its account).
    pub identity: Arc<dyn Fn() -> String + Send + Sync>,
    /// Its name in the Claude app.
    pub name: String,
}

struct Proc {
    key: String,
    session: String,
    /// Started with `--session-id`: no turn saved its transcript yet.
    fresh: bool,
    input: mpsc::UnboundedSender<String>,
    kill: CancellationToken,
    ended: CancellationToken,
    _lease: McpLease,
    config_path: PathBuf,
}

impl Drop for Proc {
    fn drop(&mut self) {
        // Remote Control keeps the session on claude.ai for the next one.
        self.kill.cancel();
        let _ = std::fs::remove_file(&self.config_path);
    }
}

/// What the session is started with.
struct Wish {
    model: String,
    effort: Option<String>,
    automatic: bool,
    /// The saved session to resume, else a new one.
    session: Option<String>,
    listing: Vec<McpTool>,
}

impl Wish {
    fn key(&self, identity: &str, session: &str) -> String {
        let names: Vec<&str> = self.listing.iter().map(|tool| tool.name.as_str()).collect();
        js::stringify(&json!([
            identity,
            self.model,
            self.effort,
            self.automatic,
            names,
            session
        ]))
    }
}

struct Inner {
    options: LiveOptions,
    process: tokio::sync::Mutex<Option<Proc>>,
    router: Mutex<Router>,
    binding: Arc<Binding>,
    status: Mutex<LiveStatus>,
    hooks: Mutex<Option<LiveHooks>>,
    /// The agent's chat as it was last synced: its config and context.
    synced: Mutex<Option<(Value, Vec<Value>)>>,
    nudge: Arc<Notify>,
    running: AtomicBool,
    reconciling: AtomicBool,
    retry_at: Mutex<Option<tokio::time::Instant>>,
    /// The process whose output counts: an older one's is ignored.
    generation: AtomicU64,
    /// The last turn's approval and tools: what the session lists between
    /// turns, so it does not restart for each.
    last_turn: Mutex<Option<(bool, Vec<McpTool>)>>,
}

/// The kept-open session; cheap to clone.
#[derive(Clone)]
pub struct LiveSession(Arc<Inner>);

fn valid_model(config: &Value) -> Option<String> {
    config
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| CLAUDE_CODE_MODELS.iter().any(|(id, _)| id == model))
        .map(str::to_owned)
}

fn effort_of(config: &Value) -> Option<String> {
    config
        .get("thinking_level")
        .and_then(Value::as_str)
        .filter(|level| CLAUDE_CODE_EFFORTS.contains(level))
        .map(str::to_owned)
}

fn pointer_session(entries: &[Value]) -> Option<String> {
    is_claude_code_pointer(entries).then(|| entries[0]["session"].as_str().unwrap().to_owned())
}

impl LiveSession {
    pub fn new(options: LiveOptions) -> Self {
        let name = options.name.clone();
        Self(Arc::new(Inner {
            options,
            process: tokio::sync::Mutex::new(None),
            router: Mutex::new(Router::new()),
            binding: Arc::default(),
            status: Mutex::new(LiveStatus {
                name,
                ..LiveStatus::off()
            }),
            hooks: Mutex::new(None),
            synced: Mutex::new(None),
            nudge: Arc::new(Notify::new()),
            running: AtomicBool::new(false),
            reconciling: AtomicBool::new(false),
            retry_at: Mutex::new(None),
            generation: AtomicU64::new(0),
            last_turn: Mutex::new(None),
        }))
    }

    /// Whether the session is wanted now: the agent's turns run in it.
    pub fn wanted(&self) -> bool {
        (self.0.options.wanted)()
    }

    pub fn status(&self) -> LiveStatus {
        // Asked from the agent's runtime: the setting is followed from then.
        self.start_reconciling();
        self.0.status.lock().unwrap().clone()
    }

    pub fn set_hooks(&self, hooks: LiveHooks) {
        *self.0.hooks.lock().unwrap() = Some(hooks);
    }

    /// The agent's chat as it is now (its config and saved context): the
    /// session follows it between turns, started, restarted or stopped.
    pub fn sync(&self, config: Value, entries: Vec<Value>) {
        *self.0.synced.lock().unwrap() = Some((config, entries));
        self.0.nudge.notify_one();
        self.start_reconciling();
    }

    fn start_reconciling(&self) {
        if self.0.reconciling.swap(true, Ordering::SeqCst)
            || tokio::runtime::Handle::try_current().is_err()
        {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        let nudge = self.0.nudge.clone();
        tokio::spawn(async move {
            loop {
                let Some(inner) = weak.upgrade() else { return };
                LiveSession(inner).reconcile().await;
                let _ = tokio::time::timeout(RECONCILE_EVERY, nudge.notified()).await;
            }
        });
    }

    fn set_status(&self, change: impl FnOnce(&mut LiveStatus)) {
        let changed = {
            let mut status = self.0.status.lock().unwrap();
            let before = status.clone();
            change(&mut status);
            *status != before
        };
        if changed && let Some(hooks) = self.0.hooks.lock().unwrap().clone() {
            (hooks.changed)();
        }
    }

    /// Between turns: the session as the synced chat and the setting want
    /// it.
    async fn reconcile(&self) {
        if self.0.running.load(Ordering::SeqCst) {
            return;
        }
        let wish = if self.wanted() {
            let Some(synced) = self.0.synced.lock().unwrap().clone() else {
                // The chat was never told: left as its turns made it.
                return;
            };
            let last = self.0.last_turn.lock().unwrap().clone();
            Some(synced).and_then(|(config, entries)| {
                if config.get("provider").and_then(Value::as_str) != Some(CLAUDE_CODE_PROVIDER) {
                    return None;
                }
                let (automatic, listing) = last.unwrap_or_else(|| {
                    let automatic =
                        config.get("approval_mode").and_then(Value::as_str) == Some("auto");
                    (automatic, (self.0.options.listing)(automatic))
                });
                Some(Wish {
                    model: valid_model(&config)?,
                    effort: effort_of(&config),
                    automatic,
                    session: pointer_session(&entries),
                    listing,
                })
            })
        } else {
            None
        };
        let mut process = self.0.process.lock().await;
        if self.0.running.load(Ordering::SeqCst) {
            return;
        }
        // A message from the app the agent is about to take over: a restart
        // now would drop it. The next pass, once its turn ran, catches up.
        if self.0.router.lock().unwrap().holds_pending() {
            return;
        }
        let Some(wish) = wish else {
            if process.take().is_some() {
                tracing::info!("Ranger's Remote Control session stopped");
            }
            self.set_status(|status| {
                *status = LiveStatus {
                    name: status.name.clone(),
                    ..LiveStatus::off()
                }
            });
            return;
        };
        if let Some(retry) = *self.0.retry_at.lock().unwrap()
            && tokio::time::Instant::now() < retry
        {
            return;
        }
        if let Err(error) = self.ensure(&mut process, wish).await {
            tracing::warn!(error = %error, "Ranger's Remote Control session did not start");
        }
    }

    /// The process the wish wants, started or restarted when it differs.
    async fn ensure(&self, process: &mut Option<Proc>, wish: Wish) -> Result<(), ClaudeError> {
        let identity = (self.0.options.identity)();
        if let Some(current) = process
            .as_ref()
            .filter(|current| !current.ended.is_cancelled())
        {
            // A new chat keeps the session started fresh for it.
            let session = wish
                .session
                .clone()
                .unwrap_or_else(|| current.session.clone());
            let same_session = wish.session.is_some() || current.fresh;
            if same_session && current.key == wish.key(&identity, &session) {
                return Ok(());
            }
        }
        if process.take().is_some() {
            tracing::info!("Ranger's Remote Control session restarts");
        }
        self.set_status(|status| {
            status.state = "starting";
            status.detail = None;
            status.account = Some(identity.clone()).filter(|account| !account.is_empty());
        });
        match self.start(&wish, &identity) {
            Ok(started) => {
                *self.0.retry_at.lock().unwrap() = None;
                *process = Some(started);
                Ok(())
            }
            Err(error) => {
                *self.0.retry_at.lock().unwrap() = Some(tokio::time::Instant::now() + RETRY_AFTER);
                self.set_status(|status| {
                    status.state = "failed";
                    status.detail = Some(error.message().to_owned());
                });
                Err(error)
            }
        }
    }

    fn start(&self, wish: &Wish, identity: &str) -> Result<Proc, ClaudeError> {
        let options = &self.0.options;
        let cwd = options.directory.join("claude");
        options.data.assert_safe_data_path(&cwd.join("session"))?;
        create_dir_all_mode(&cwd)?;
        let (session, resumed) = match &wish.session {
            Some(session) => (session.clone(), true),
            None => (random_uuid(), false),
        };
        let lease = options.mcp.open(McpTurn {
            tools: bound_tools(wish.listing.clone(), &self.0.binding),
            cancel: CancellationToken::new(),
            sources: Some(self.0.binding.sources()),
        })?;
        let config_path = cwd.join(format!("mcp-live-{}.json", random_uuid()));
        {
            let mut file = open_nofollow(&config_path, OpenMode::CreateNew)?;
            std::io::Write::write_all(&mut file, lease.config.as_bytes())?;
        }
        let mut args = session_args(&SessionArgs {
            model: &wish.model,
            effort: wish.effort.as_deref(),
            session: &session,
            resumed,
            mcp_config: &config_path,
            server: options.mcp.name(),
            system_prompt: &(options.system_prompt)(wish.automatic),
        });
        args.push("--replay-user-messages".to_owned());
        let started = (options.spawn)(args, cwd.clone());
        let LiveProcess {
            input,
            output,
            kill,
        } = match started {
            Ok(started) => started,
            Err(error) => {
                let _ = std::fs::remove_file(&config_path);
                return Err(error);
            }
        };
        let ended = CancellationToken::new();
        let generation = self.0.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *self.0.router.lock().unwrap() = Router::new();
        self.read(output, input.clone(), ended.clone(), cwd, generation);
        let _ = input.send(remote_request(
            "rc-1",
            &options.name,
            saved_remote(&options.directory),
        ));
        Ok(Proc {
            key: wish.key(identity, &session),
            session,
            fresh: !resumed,
            input,
            kill,
            ended,
            _lease: lease,
            config_path,
        })
    }

    /// Reads the process's output until it ends.
    fn read(
        &self,
        mut output: mpsc::UnboundedReceiver<String>,
        input: mpsc::UnboundedSender<String>,
        ended: CancellationToken,
        cwd: PathBuf,
        generation: u64,
    ) {
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        let current =
            move |session: &LiveSession| session.0.generation.load(Ordering::SeqCst) == generation;
        tokio::spawn(async move {
            while let Some(line) = output.recv().await {
                let Some(inner) = weak.upgrade() else { return };
                let session = LiveSession(inner);
                if !current(&session) {
                    continue;
                }
                let event = js::parse(&line).unwrap_or(Value::Null);
                if session.control(&event, &input, &cwd) {
                    continue;
                }
                let inbound = session.0.router.lock().unwrap().line(line);
                if let Some((uuid, text)) = inbound {
                    let hooks = session.0.hooks.lock().unwrap().clone();
                    match hooks {
                        Some(hooks) => (hooks.inbound)(inbound_request_id(&uuid), text),
                        None => tracing::warn!("a message from the Claude app has no taker"),
                    }
                }
            }
            ended.cancel();
            let Some(inner) = weak.upgrade() else { return };
            let session = LiveSession(inner);
            if !current(&session) {
                return;
            }
            session.0.router.lock().unwrap().closed();
            *session.0.retry_at.lock().unwrap() = Some(tokio::time::Instant::now() + RETRY_AFTER);
            session.set_status(|status| {
                if status.state != "off" {
                    status.state = "failed";
                    status
                        .detail
                        .get_or_insert_with(|| "Ranger's Claude Code session ended".to_owned());
                }
            });
            session.0.nudge.notify_one();
        });
    }

    /// The control answers and Remote Control states the session itself
    /// handles: true when the line was one.
    fn control(&self, event: &Value, input: &mpsc::UnboundedSender<String>, cwd: &Path) -> bool {
        match event.get("type").and_then(Value::as_str) {
            Some("control_response") => {
                let response = &event["response"];
                let id = response["request_id"].as_str().unwrap_or("");
                if !id.starts_with("rc-") {
                    return true;
                }
                if response["subtype"] == "success" {
                    let answer = &response["response"];
                    let url = answer["session_url"].as_str().map(str::to_owned);
                    if let Some(bridge) = answer["bridge_session_id"].as_str() {
                        save_remote(cwd, bridge, url.as_deref());
                    }
                    self.set_status(|status| {
                        if status.state != "connected" {
                            status.state = "connected";
                        }
                        status.session_url = url;
                        status.detail = None;
                    });
                } else if id == "rc-1" {
                    // The kept session is gone: a new one.
                    let _ = input.send(remote_request("rc-2", &self.0.options.name, None));
                } else {
                    let detail = response["error"]
                        .as_str()
                        .unwrap_or("Remote Control failed");
                    self.set_status(|status| {
                        status.state = "failed";
                        status.detail = Some(detail.to_owned());
                    });
                }
                true
            }
            Some("system") if event["subtype"] == "bridge_state" => {
                let state = event["state"].as_str().unwrap_or("");
                let detail = event["detail"].as_str().map(str::to_owned);
                self.set_status(|status| match state {
                    "connected" => {
                        status.state = "connected";
                        status.detail = None;
                    }
                    "failed" => {
                        status.state = "failed";
                        status.detail = detail;
                    }
                    _ => {
                        if status.state != "failed" {
                            status.state = "connecting";
                        }
                    }
                });
                true
            }
            _ => false,
        }
    }

    /// Stops the session (the agent is disposed); the Claude app keeps it.
    pub async fn stop(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        self.0.process.lock().await.take();
        self.set_status(|status| {
            *status = LiveStatus {
                name: status.name.clone(),
                ..LiveStatus::off()
            }
        });
    }

    /// A turn in the session. `kill` stops it (an interrupt, then the
    /// process if it does not end); a turn from the app is taken over
    /// ([`ClaudeTurn::adopt`]).
    pub(crate) async fn run(
        &self,
        turn: ClaudeTurn,
        kill: &CancellationToken,
        retained: &mut Vec<Value>,
    ) -> Result<(), ClaudeError> {
        self.0.running.store(true, Ordering::SeqCst);
        let result = self.run_turn(turn, kill, retained).await;
        self.0.binding.bind(None);
        self.0.router.lock().unwrap().detach();
        self.0.running.store(false, Ordering::SeqCst);
        self.0.nudge.notify_one();
        result
    }

    async fn run_turn(
        &self,
        turn: ClaudeTurn,
        kill: &CancellationToken,
        retained: &mut Vec<Value>,
    ) -> Result<(), ClaudeError> {
        let options = &self.0.options;
        let events = turn.events.clone();
        if turn.recover {
            *retained = Vec::new();
            if let Some(checkpoint) = &turn.checkpoint {
                checkpoint(Vec::new()).await?;
            }
            return Err(ClaudeError::user(NOT_RETRIED));
        }
        let Some(model) = valid_model(&turn.config) else {
            return Err(ClaudeError::internal("Model unavailable"));
        };
        let resumed = pointer_session(&turn.entries);
        if !turn.entries.is_empty() && resumed.is_none() {
            return Err(ClaudeError::internal("Invalid Claude Code context"));
        }
        let automatic = turn.config.get("approval_mode").and_then(Value::as_str) == Some("auto");
        let tools = (turn.tools)(automatic);
        *self.0.last_turn.lock().unwrap() = Some((automatic, tools.clone()));
        let wish = Wish {
            model,
            effort: effort_of(&turn.config),
            automatic,
            session: resumed,
            listing: tools.clone(),
        };
        let (input, session) = {
            let mut process = self.0.process.lock().await;
            *self.0.retry_at.lock().unwrap() = None;
            let adopted_live = turn.adopt.is_some()
                && process
                    .as_ref()
                    .is_some_and(|current| !current.ended.is_cancelled());
            if !adopted_live {
                self.ensure(&mut process, wish).await?;
            }
            let current = process
                .as_mut()
                .ok_or_else(|| ClaudeError::internal("Ranger's session is not running"))?;
            (current.input.clone(), current.session.clone())
        };
        *retained = vec![claude_code_pointer(&session)];
        let (tx, mut rx) = mpsc::unbounded_channel();
        let uuid = turn.adopt.clone().unwrap_or_else(random_uuid);
        if !self
            .0
            .router
            .lock()
            .unwrap()
            .attach(&uuid, tx, turn.adopt.is_some())
        {
            return Err(ClaudeError::user(
                "This message from the Claude app is no longer there to answer.",
            ));
        }
        let sources: SourcesSink = {
            let events = events.clone();
            Arc::new(move |sources| events(TurnEvent::Sources(sources)))
        };
        let turn_cancel = kill.child_token();
        self.0.binding.bind(Some(Bound {
            tools,
            cancel: turn_cancel.clone(),
            sources,
        }));
        // Save the session before it can run a tool.
        if let Some(checkpoint) = &turn.checkpoint {
            checkpoint(retained.clone()).await?;
        }
        {
            let mut process = self.0.process.lock().await;
            if let Some(current) = process.as_mut() {
                current.fresh = false;
            }
        }
        if turn.adopt.is_none() {
            let line = format!(
                "{}\n",
                js::stringify(&json!({
                    "type": "user",
                    "uuid": uuid,
                    "message": { "role": "user", "content": turn.text },
                }))
            );
            input
                .send(line)
                .map_err(|_| ClaudeError::internal("Ranger's session ended"))?;
        }
        let mut reader =
            StreamReader::new(format!("mcp__{}__", options.mcp.name()), events.clone());
        let mut interrupted: Option<tokio::time::Instant> = None;
        let mut ended = false;
        loop {
            let line = match interrupted {
                None => tokio::select! {
                    line = rx.recv() => line,
                    _ = kill.cancelled() => {
                        turn_cancel.cancel();
                        let _ = input.send(interrupt_request());
                        interrupted = Some(tokio::time::Instant::now() + INTERRUPT_WAIT);
                        continue;
                    }
                },
                Some(deadline) => match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(line) => line,
                    Err(_) => {
                        // It did not end: the process goes, the next turn
                        // starts another.
                        if let Some(current) = self.0.process.lock().await.take() {
                            current.kill.cancel();
                        }
                        return Ok(());
                    }
                },
            };
            match line {
                Some(RunLine::Line(line)) => {
                    let result = js::parse(&line).is_some_and(|event| {
                        event.get("type").and_then(Value::as_str) == Some("result")
                    });
                    reader.line(&line);
                    if result {
                        break;
                    }
                }
                Some(RunLine::Joined(text)) => events(TurnEvent::Joined(text)),
                Some(RunLine::End) | None => {
                    ended = true;
                    break;
                }
            }
        }
        if interrupted.is_some() || kill.is_cancelled() {
            return Ok(());
        }
        reader.finish(&options.limit_notice, ended)
    }
}

fn remote_request(id: &str, name: &str, reattach: Option<String>) -> String {
    let mut request = json!({
        "subtype": "remote_control",
        "enabled": true,
        "name": name,
        "keep_session_on_exit": true,
    });
    if let Some(reattach) = reattach {
        request["reattach_session_id"] = json!(reattach);
    }
    format!(
        "{}\n",
        js::stringify(&json!({ "type": "control_request", "request_id": id, "request": request }))
    )
}

fn interrupt_request() -> String {
    format!(
        "{}\n",
        js::stringify(&json!({
            "type": "control_request",
            "request_id": format!("interrupt-{}", random_uuid()),
            "request": { "subtype": "interrupt" },
        }))
    )
}

/// The Remote Control session the last process kept, to reattach.
fn saved_remote(directory: &Path) -> Option<String> {
    let text = std::fs::read_to_string(directory.join("claude").join(REMOTE_FILE)).ok()?;
    let saved = js::parse(&text)?;
    saved["bridge_session_id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() < 200)
        .map(str::to_owned)
}

fn save_remote(cwd: &Path, bridge: &str, url: Option<&str>) {
    let path = cwd.join(REMOTE_FILE);
    let temporary = cwd.join(format!(".{REMOTE_FILE}.{}.tmp", random_uuid()));
    let text = js::stringify(&json!({ "bridge_session_id": bridge, "session_url": url }));
    let written = open_nofollow(&temporary, OpenMode::CreateNew)
        .and_then(|mut file| std::io::Write::write_all(&mut file, text.as_bytes()))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        tracing::warn!(%error, "the Remote Control session could not be kept");
    }
}

#[cfg(test)]
mod tests;
