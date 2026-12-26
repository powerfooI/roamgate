//! Conversation mode on one connection (`service.ts` and its
//! `service-*.ts` parts): the sessions it owns (each with its headless
//! agent), the handovers to and from the panes' terminals, the panes'
//! holders, and the browsers watching each pane. The parts live in the
//! submodules; this wires them and answers the RPCs ([`crate::rpc`]).
//!
//! Leases, suspended jobs and the holders' saved state are written as
//! Bun writes them (the same JSON text); events reach the browsers as
//! `AgentChatEventEnvelope` values in Bun's order.

mod agents;
mod auxiliary;
mod continuity;
mod holders;
mod recover;
pub use recover::NEVER_STARTED_KEEP_MS;
mod resume;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use indexmap::IndexSet;
use roamgate_agents::js;
use roamgate_base::paths::{DataContext, random_uuid};
use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

use crate::agy_subagent::{
    AgySubagentLaunch, AgySubagentManager, AgySubagentOptions, SubagentCommandBuilder,
    SubagentSpawner,
};
use crate::auto_start::{AutoStartDeps, AutoStarter};
use crate::driver::{
    BoxFuture, ConversationDriver, Drivers, StartOptions, StartProfile, Transcript,
};
use crate::handover::{
    ExitSwallowed, Handover, HandoverDeps, HandoverTimes, LaunchCommand, ResumeCommand,
    SuspendedSpec, TerminalTasks, ToTerminal,
};
use crate::headless::SpawnHeadless;
use crate::herdr::{AgentReport, ConversationHerdr};
use crate::holder::{HolderRegistry, hold_reply};
use crate::idle_stop::{IdleStopFacts, idle_stop_refusal};
use crate::lease::LeaseStore;
use crate::session::{
    AskFn, ConversationPrompt, ConversationSession, ReadImageFn, SessionOptions, is_spoken_stop,
};
use crate::shared::{AgentCommand, Lease, LogFn, Obj, PaneFn, PaneQuery, lease_str, refuse};
use crate::shell::ShellRunner;
use crate::suspended::{SuspendedStore, foreground_command, shell_name};
use crate::time::{SharedClock, sleep_ms};

pub use holders::{HolderSideInput, parse_holder_shell_value, parse_holder_status_value};

/// A browser socket, as the transport names it.
pub type SocketId = u64;
/// Sends one envelope (`{event, data}`) to one subscribed browser.
pub type SendFn = Arc<dyn Fn(SocketId, Obj) + Send + Sync>;
/// The browser's prompt card for a pane: the answer, None when denied.
pub type PaneAsk = Arc<
    dyn Fn(String, ConversationPrompt) -> BoxFuture<'static, Result<Option<Value>, String>>
        + Send
        + Sync,
>;
/// The transcript of a pane's session (None: unknown).
pub type PaneTranscript =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<Option<Transcript>, String>> + Send + Sync>;
/// The readable messages (`{role, text, sent_at}`, oldest first) of the
/// transcript of a pane's session as its lease names it; None: none found.
pub type PaneMessages =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<Option<Vec<Value>>, String>> + Send + Sync>;
/// The conversation of a pane's session as its whole transcript tells it
/// (the lease's agent and session): its agent and turns; None: no
/// transcript.
pub type PaneConversation = Arc<
    dyn Fn(
            String,
        ) -> BoxFuture<
            'static,
            Result<Option<(String, roamgate_agents::session_convert::Transcript)>, String>,
        > + Send
        + Sync,
>;
/// The subagents the pane's agent has in its session as its lease names
/// it, each with its whole transcript
/// ([`roamgate_agents::handlers::AgentSessionHandlers::read_subagents`]).
pub type PaneSubagents = Arc<
    dyn Fn(
            String,
        ) -> BoxFuture<
            'static,
            Result<Vec<roamgate_agents::subagent_handover::SubagentSnapshot>, String>,
        > + Send
        + Sync,
>;
/// Writes a converted session on the pane's host, new (an agent's
/// session Roamgate made, [`roamgate_agents::session_convert`]): the
/// agent, the environment its start sets (a profile's), the file under
/// the agent's sessions root and its bytes; the path written.
pub type WriteSession = Arc<
    dyn Fn(
            String,
            Vec<(String, String)>,
            String,
            Vec<u8>,
        ) -> BoxFuture<'static, Result<String, String>>
        + Send
        + Sync,
>;
/// An earlier session of an agent's own on the pane's host (agent,
/// session id, working directory), for a switch back to it: its file;
/// None: no transcript.
pub type ReadNativeSession = Arc<
    dyn Fn(
            String,
            String,
            String,
        ) -> BoxFuture<
            'static,
            Result<Option<roamgate_agents::handlers::NativeSessionFile>, String>,
        > + Send
        + Sync,
>;
/// Replaces an agent's session file on the pane's host (the path
/// [`ReadNativeSession`] gave) with its bytes, whole and at once; the
/// path written.
pub type ReplaceSession =
    Arc<dyn Fn(String, Vec<u8>) -> BoxFuture<'static, Result<String, String>> + Send + Sync>;
/// The sessions an agent kept for a working directory on the connection's
/// host (agent, cwd), newest first: `{agent, session_id, title, prompt,
/// updated_at, size}` each (/resume).
pub type ListSessions =
    Arc<dyn Fn(String, String) -> BoxFuture<'static, Result<Vec<Value>, String>> + Send + Sync>;
/// When a pane session's transcript last changed (epoch ms); None: unknown.
pub type TranscriptStat = Arc<dyn Fn(String) -> BoxFuture<'static, Option<f64>> + Send + Sync>;
/// Whether any of the sessions (`agent`, its folder, their ids) has a
/// transcript on the pane's host; None: the host could not say.
pub type TranscriptFound =
    Arc<dyn Fn(String, String, Vec<String>) -> BoxFuture<'static, Option<bool>> + Send + Sync>;
/// The command a session's agent starts with; Err: the profile cannot be
/// used (a secret file gone).
pub type CommandFor = Arc<dyn Fn(&str) -> Result<AgentCommand, String> + Send + Sync>;

/// A session's command for a given agent (its session id, the agent): an
/// account chain's account of that agent when the session's own profile
/// is another agent's.
pub type CommandForAgent = Arc<dyn Fn(&str, &str) -> Result<AgentCommand, String> + Send + Sync>;

/// /model's list and memory (`options.models`).
#[allow(clippy::type_complexity)]
#[derive(Clone)]
pub struct ModelsDeps {
    /// What the session's profile offers: (models, error).
    pub offered:
        Arc<dyn Fn(String) -> BoxFuture<'static, (Vec<String>, Option<String>)> + Send + Sync>,
    /// The model the pane's transcript last answered with.
    pub last_answered:
        Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,
    /// The choice the session's next starts use.
    pub chosen: Arc<dyn Fn(&str) -> Option<String> + Send + Sync>,
    /// (session, model, resolved).
    pub choose: Arc<dyn Fn(&str, &str, Option<&str>) + Send + Sync>,
}

/// What a service is given (`ConversationServiceOptions`).
#[allow(clippy::type_complexity)]
#[derive(Clone)]
pub struct ServiceOptions {
    pub connection_id: String,
    pub herdr: Arc<dyn ConversationHerdr>,
    pub leases: LeaseStore,
    pub drivers: Drivers,
    pub clock: SharedClock,
    /// Starts (or reads) the headless agent; by default the pane's holder.
    pub spawn: Option<Arc<dyn SpawnHeadless>>,
    pub ask: PaneAsk,
    pub read_image: ReadImageFn,
    /// Runs a chat's `!` lines on the pane's host; none: refused.
    pub run_shell: Option<Arc<dyn ShellRunner>>,
    /// The connection's name for the user ("Mac"), in what is said of
    /// its host; None: "this host".
    pub host_label: Option<String>,
    pub read_transcript: Option<PaneTranscript>,
    /// Reads what a conversation said before its work session began, at
    /// its first switch to another agent.
    pub read_messages: Option<PaneMessages>,
    /// Reads a conversation whole at a switch, to be written as the
    /// incoming agent's own session; None: the switch tells it the
    /// history in a message instead.
    pub read_conversation: Option<PaneConversation>,
    /// Writes that session on the pane's host.
    pub write_session: Option<WriteSession>,
    /// Reads the outgoing agent's subagents at a switch, to hand them over
    /// (their transcripts written with `write_session`, next to the
    /// converted session); None: a switch hands none over.
    pub read_subagents: Option<PaneSubagents>,
    /// Reads an agent's earlier session at a switch back to it, to be
    /// resumed with what was said since appended; None: the switch
    /// converts the conversation instead.
    pub read_native_session: Option<ReadNativeSession>,
    /// Writes that session back.
    pub replace_session: Option<ReplaceSession>,
    /// Lists the sessions a chat's /resume picks from; None: no list.
    pub list_sessions: Option<ListSessions>,
    pub send: SendFn,
    pub holder_command: Arc<dyn Fn(&str) -> String + Send + Sync>,
    pub resume_command: Option<ResumeCommand>,
    pub command_for: Option<CommandFor>,
    /// When set, a start's profile for its agent (see [`CommandForAgent`]).
    pub command_for_agent: Option<CommandForAgent>,
    pub launch_command: Option<LaunchCommand>,
    pub models: Option<ModelsDeps>,
    pub log: Option<LogFn>,
    /// Changes each session's options (tests: timings).
    pub session_tweak: Option<Arc<dyn Fn(&mut SessionOptions) + Send + Sync>>,
    pub handover_times: Option<HandoverTimes>,
    pub terminal_tasks: Option<TerminalTasks>,
    pub terminal_agents: Option<TerminalTasks>,
    pub exact_status: Option<PaneQuery<String>>,
    pub exit_swallowed: Option<ExitSwallowed>,
    pub hold_poll_ms: u64,
    pub holder_watch_ms: u64,
    pub carried_queue_delay_ms: u64,
    pub reattach_limit: usize,
    pub holder_save_ms: u64,
    pub on_lease_changed: Option<PaneFn>,
    /// A report to Herdr of an owned agent went out (`withStatusReports`).
    pub on_owned_status: Option<PaneFn>,
    pub suspended_file: Option<PathBuf>,
    /// Directory for durable cross-agent work session files; None keeps them in memory.
    pub continuity_dir: Option<PathBuf>,
    /// Directory of the user's reactions to messages, per session
    /// (`reactions.rs`); None keeps them in memory.
    pub reactions_dir: Option<PathBuf>,
    pub data: Option<DataContext>,
    pub suspended_watch_ms: u64,
    pub recover_wait_ms: u64,
    pub recover_retry_ms: u64,
    pub recover_attempts: usize,
    pub stuck_after_ms: i64,
    pub stuck_tool_after_ms: i64,
    pub stuck_check_ms: u64,
    pub stop_answer_ms: i64,
    pub transcript_stat: Option<TranscriptStat>,
    /// Lets a conversation that never started be given up (see
    /// [`NEVER_STARTED_KEEP_MS`]); None: never.
    pub transcript_found: Option<TranscriptFound>,
    pub idle_stop_minutes: Option<Arc<dyn Fn() -> BoxFuture<'static, f64> + Send + Sync>>,
    /// How long a permission request waits for an answer before it is
    /// denied, in seconds (0: never), read as each one comes; None: the
    /// session's own `permission_timeout_ms`.
    pub permission_timeout_seconds: Option<Arc<dyn Fn() -> BoxFuture<'static, u64> + Send + Sync>>,
    pub idle_check_ms: u64,
    pub peer_quiet_ms: Option<i64>,
    /// Whether a pane's process runs a Claude mod older than the one
    /// Roamgate wrote: stopped after [`STALE_MOD_IDLE_MS`] idle instead,
    /// so its next message starts it on the new mod.
    pub stale_mod: Option<Arc<dyn Fn(&str) -> bool + Send + Sync>>,
    /// Why a pane's process must stay up now (a voice call); None: none.
    pub keep_awake: Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,
    /// Reads a file under the home of the pane's host ([`ReadHomeFile`]);
    /// None: the agents' own settings are not read.
    pub read_home_file: Option<ReadHomeFile>,
    /// Atomically writes a file under the home of the pane's host
    /// ([`WriteHomeFile`]); None: the agents' own settings are not updated.
    pub write_home_file: Option<WriteHomeFile>,
    /// The permission reviewer of a session in a reviewed mode; None:
    /// every permission goes to the user.
    pub review_permission: Option<crate::reviewer::ReviewPermission>,
    /// Before a new agent process starts in a folder: the folder's trust
    /// shared with that agent ([`EnsureTrust`]); None: nothing is done.
    pub ensure_trust: Option<EnsureTrust>,
    /// The MCP servers a new agent process is given ([`McpServersFor`]);
    /// None: none.
    pub mcp_servers: Option<McpServersFor>,
    /// Optional command transform for AGY subagent ACP child processes (e.g.
    /// SSH wrapping on remote connections or custom test command).
    pub agy_subagent_command: Option<SubagentCommandBuilder>,
    /// Optional custom spawner for AGY subagent ACP runners (tests).
    pub agy_subagent_spawner: Option<Arc<dyn SubagentSpawner>>,
    /// Idle timeout before closing an idle AGY subagent runner (defaults to 5m).
    pub agy_subagent_idle_timeout: Option<Duration>,
}

/// The MCP servers (ACP `mcpServers` entries) an agent's new process is
/// given: its agent id, pane, session and the environment its profile
/// sets. Empty: none.
pub type McpServersFor = Arc<
    dyn Fn(String, String, String, Vec<(String, String)>) -> BoxFuture<'static, Vec<Value>>
        + Send
        + Sync,
>;

/// Shares a folder's trust with an agent about to start there: its id,
/// the folder, and the environment its profile sets. Never fails the
/// start: it only logs.
pub type EnsureTrust =
    Arc<dyn Fn(String, String, Vec<(String, String)>) -> BoxFuture<'static, ()> + Send + Sync>;

/// Reads `path` (relative to the home) on the pane's host, under `home`
/// when given (an account's own), else the user's: its text, or None
/// (missing, unreadable, too slow).
pub type ReadHomeFile =
    Arc<dyn Fn(String, Option<String>) -> BoxFuture<'static, Option<String>> + Send + Sync>;

/// Atomically writes `text` to `path` (relative to the home) on the pane's
/// host, under `home` when given, else the user's.
pub type WriteHomeFile = Arc<
    dyn Fn(String, Option<String>, String) -> BoxFuture<'static, Result<(), String>> + Send + Sync,
>;

impl ServiceOptions {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        connection_id: &str,
        herdr: Arc<dyn ConversationHerdr>,
        leases: LeaseStore,
        drivers: Drivers,
        clock: SharedClock,
        ask: PaneAsk,
        read_image: ReadImageFn,
        send: SendFn,
        holder_command: Arc<dyn Fn(&str) -> String + Send + Sync>,
    ) -> Self {
        Self {
            connection_id: connection_id.into(),
            herdr,
            leases,
            drivers,
            clock,
            spawn: None,
            ask,
            read_image,
            run_shell: None,
            host_label: None,
            read_transcript: None,
            read_messages: None,
            read_conversation: None,
            write_session: None,
            read_subagents: None,
            read_native_session: None,
            replace_session: None,
            list_sessions: None,
            send,
            holder_command,
            resume_command: None,
            command_for: None,
            command_for_agent: None,
            launch_command: None,
            models: None,
            log: None,
            session_tweak: None,
            handover_times: None,
            terminal_tasks: None,
            terminal_agents: None,
            exact_status: None,
            exit_swallowed: None,
            hold_poll_ms: 25_000,
            holder_watch_ms: 30_000,
            carried_queue_delay_ms: 3000,
            reattach_limit: 8,
            holder_save_ms: 1000,
            on_lease_changed: None,
            on_owned_status: None,
            suspended_file: None,
            continuity_dir: None,
            reactions_dir: None,
            data: None,
            suspended_watch_ms: 30_000,
            recover_wait_ms: 15_000,
            recover_retry_ms: 5000,
            recover_attempts: 12,
            stuck_after_ms: 10 * 60_000,
            stuck_tool_after_ms: 45 * 60_000,
            stuck_check_ms: 60_000,
            stop_answer_ms: 10_000,
            transcript_stat: None,
            transcript_found: None,
            idle_stop_minutes: None,
            permission_timeout_seconds: None,
            idle_check_ms: 60_000,
            peer_quiet_ms: None,
            stale_mod: None,
            keep_awake: None,
            read_home_file: None,
            write_home_file: None,
            review_permission: None,
            ensure_trust: None,
            mcp_servers: None,
            agy_subagent_command: None,
            agy_subagent_spawner: None,
            agy_subagent_idle_timeout: None,
        }
    }
}

/// A lease this runtime dropped, lately: its holder may have missed it.
#[derive(Clone, Debug)]
pub(crate) struct Released {
    session_id: String,
    cwd: String,
    at: i64,
}

pub(crate) struct Inner {
    pub(crate) options: ServiceOptions,
    me: Weak<Inner>,
    disposed: AtomicBool,
    pub(crate) holders: HolderRegistry,
    pub(crate) handover: Handover,
    auto_starter: AutoStarter,
    pub(crate) sessions: Mutex<HashMap<String, ConversationSession>>,
    subscribers: Mutex<HashMap<String, IndexSet<SocketId>>>,
    model_notices: Mutex<HashMap<String, Obj>>,
    pub(crate) suspended: SuspendedStore,
    pub(crate) released: Mutex<HashMap<String, Released>>,
    /// Held around each read-modify-write of a lease: tasks run in
    /// parallel here, where Bun's event loop ran one change at a time.
    pub(crate) lease_lock: Arc<Mutex<()>>,
    /// Each pane's lease as last told to the browsers (to note releases
    /// the handover made).
    known: Mutex<HashMap<String, (String, String)>>,
    pub(crate) aux: auxiliary::AuxState,
    pub(crate) continuity: crate::continuity::WorkSessionStore,
    pub(crate) reactions: crate::reactions::ReactionStore,
    pub(crate) continuity_rt: continuity::ContinuityRuntime,
    pub(crate) holder_side: holders::HolderSideState,
    pub(crate) recovery: recover::RecoveryState,
    pub(crate) agent_probes: agents::AgentProbes,
    pub(crate) agy_subagents: AgySubagentManager,
    timers: Mutex<Vec<JoinHandle<()>>>,
}

/// Conversation mode on one connection (`createConversationService`).
/// Cheap to clone.
#[derive(Clone)]
pub struct ConversationService {
    pub(crate) inner: Arc<Inner>,
}

const HANDED_BACK_MS: i64 = 60_000;

/// How long a process running an older Claude mod than Roamgate's stays
/// up idle (when idle stop is on): its next message starts the new mod.
pub const STALE_MOD_IDLE_MS: i64 = 2 * 60_000;

pub(crate) fn sv(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or("")
}

fn herdr_state(status: &str) -> Option<&'static str> {
    match status {
        "stopped" | "idle" => Some("idle"),
        "working" => Some("working"),
        "blocked" => Some("blocked"),
        _ => None,
    }
}

/// The refusal while background tasks run, the one a switch can wait out.
pub const BACKGROUND_WORK: &str = "background work runs";

/// Why a profile switch cannot restart the conversation now, for the user.
pub fn restart_refusal(refusal: &str) -> String {
    match refusal {
        "it works" => "The agent is working; switch once its turn ends, or stop it first".into(),
        "it asks the user something" => {
            "The agent is waiting for your answer; answer it, then switch".into()
        }
        "the API key question waits" => {
            "The agent waits for the API key question; answer it, then switch".into()
        }
        "messages wait in its queue" => {
            "Messages wait in the agent's queue; switch once they are sent, or take them back"
                .into()
        }
        BACKGROUND_WORK => "The agent runs background tasks that a restart would stop; switch once they end, or stop them".into(),
        "a shell line runs" => "A shell line still runs; switch once it ends".into(),
        other => format!("The agent cannot switch now: {other}"),
    }
}

fn not_owned_reason(lease: &Option<Lease>) -> String {
    if lease.is_some() {
        "This session is being handed over; try again shortly".into()
    } else {
        "The terminal owns this session".into()
    }
}

fn fail(reason: impl Into<String>) -> Value {
    json!({"ok": false, "reason": reason.into()})
}

fn obj_of(value: Value) -> Obj {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl Inner {
    pub(crate) fn me(&self) -> Arc<Inner> {
        self.me.upgrade().expect("the service")
    }

    pub(crate) fn closed(&self) -> bool {
        self.disposed.load(Ordering::SeqCst)
    }

    pub(crate) fn now(&self) -> i64 {
        self.options.clock.now()
    }

    pub(crate) fn iso_now(&self) -> String {
        js::iso(self.now() as f64)
    }

    pub(crate) fn log(&self, message: &str, fields: Value) {
        if let Some(log) = &self.options.log {
            log(message, obj_of(fields));
        }
    }

    pub(crate) fn lease(&self, pane_id: &str) -> Option<Lease> {
        self.options.leases.get(pane_id)
    }

    pub(crate) fn phase(&self, pane_id: &str) -> Option<String> {
        self.lease(pane_id)
            .and_then(|lease| lease_str(&lease, "phase").map(str::to_owned))
    }

    pub(crate) fn owns(&self, pane_id: &str) -> bool {
        self.phase(pane_id).as_deref() == Some("conversation")
    }

    /// Sets a lease, unless the service is closing (`releasingLeases`).
    pub(crate) fn set_lease(&self, lease: Lease) -> bool {
        if self.closed() {
            return false;
        }
        if let Some(pane) = lease_str(&lease, "pane_id") {
            self.released.lock().unwrap().remove(pane);
        }
        self.options.leases.set(lease);
        true
    }

    pub(crate) fn delete_lease(&self, pane_id: &str) -> bool {
        if self.closed() {
            return false;
        }
        if let Some(lease) = self.lease(pane_id) {
            self.released.lock().unwrap().insert(
                pane_id.to_owned(),
                Released {
                    session_id: lease_str(&lease, "session_id").unwrap_or("").into(),
                    cwd: lease_str(&lease, "cwd").unwrap_or("").into(),
                    at: self.now(),
                },
            );
        }
        self.options.leases.delete(pane_id);
        true
    }

    pub(crate) fn driver_of(&self, pane_id: &str) -> ConversationDriver {
        let lease = self.lease(pane_id);
        self.options
            .drivers
            .of(lease.as_ref().and_then(|lease| lease_str(lease, "agent")))
            .clone()
    }

    pub(crate) fn session(&self, pane_id: &str) -> Option<ConversationSession> {
        self.sessions.lock().unwrap().get(pane_id).cloned()
    }

    pub(crate) fn emit(&self, pane_id: &str, event: Obj) {
        let watchers: Vec<SocketId> = match self.subscribers.lock().unwrap().get(pane_id) {
            Some(watchers) if !watchers.is_empty() => watchers.iter().copied().collect(),
            _ => return,
        };
        let kind = sv(event.get("type")).to_owned();
        let mut data = event;
        let has_session = data.contains_key("session_id");
        data.insert("pane_id".into(), Value::String(pane_id.into()));
        if !has_session {
            let session = self
                .lease(pane_id)
                .and_then(|lease| lease_str(&lease, "session_id").map(str::to_owned));
            data.insert(
                "session_id".into(),
                session.map(Value::String).unwrap_or(Value::Null),
            );
        }
        let mut envelope = Map::new();
        envelope.insert("event".into(), Value::String(format!("agent_chat.{kind}")));
        envelope.insert("data".into(), Value::Object(data));
        for socket in watchers {
            (self.options.send)(socket, envelope.clone());
        }
    }

    pub(crate) fn emit_lease(&self, pane_id: &str) {
        if let Some(changed) = &self.options.on_lease_changed {
            changed(pane_id);
        }
        let lease = self.lease(pane_id);
        {
            let mut known = self.known.lock().unwrap();
            match &lease {
                Some(lease) => {
                    known.insert(
                        pane_id.to_owned(),
                        (
                            lease_str(lease, "session_id").unwrap_or("").into(),
                            lease_str(lease, "cwd").unwrap_or("").into(),
                        ),
                    );
                }
                None => {
                    // A lease the handover dropped: its holder may poll late.
                    if let Some((session_id, cwd)) = known.remove(pane_id) {
                        self.released
                            .lock()
                            .unwrap()
                            .entry(pane_id.to_owned())
                            .or_insert(Released {
                                session_id,
                                cwd,
                                at: self.now(),
                            });
                    }
                }
            }
        }
        if lease.is_none() {
            let stale = self.sessions.lock().unwrap().remove(pane_id);
            if let Some(stale) = stale {
                stale.dispose(false);
            }
            self.drop_channel(pane_id);
            self.recovery.lost.lock().unwrap().remove(pane_id);
            self.model_notices.lock().unwrap().remove(pane_id);
        }
        let mut event = Map::new();
        event.insert("type".into(), json!("lease"));
        event.insert(
            "owner".into(),
            json!(
                lease
                    .as_ref()
                    .and_then(|lease| lease_str(lease, "owner"))
                    .unwrap_or("terminal")
            ),
        );
        event.insert(
            "phase".into(),
            json!(
                lease
                    .as_ref()
                    .and_then(|lease| lease_str(lease, "phase"))
                    .unwrap_or("terminal")
            ),
        );
        event.insert(
            "session_id".into(),
            lease
                .as_ref()
                .and_then(|lease| lease_str(lease, "session_id"))
                .map(|id| json!(id))
                .unwrap_or(Value::Null),
        );
        self.emit(pane_id, event);
    }

    /// Records whether a turn runs on the pane's lease, or that one was cut
    /// short (`markTurn`): "running", "ended", or the interruption's reason.
    pub(crate) fn mark_turn(&self, pane_id: &str, mark: &str) {
        if self.closed() {
            return;
        }
        let guard = self.lease_lock.lock().unwrap();
        let Some(current) = self.lease(pane_id) else {
            return;
        };
        if lease_str(&current, "phase") != Some("conversation") {
            return;
        }
        let started = current.contains_key("turn_started_at");
        let interrupted = current.contains_key("interrupted");
        if mark == "ended" && !started {
            return;
        }
        if mark == "running" && started && !interrupted {
            return;
        }
        if mark == "process_exited" && !started {
            return;
        }
        let mut next = current.clone();
        next.shift_remove("turn_started_at");
        next.shift_remove("interrupted");
        if mark == "running" {
            next.insert("turn_started_at".into(), json!(self.iso_now()));
        } else if mark != "ended" {
            next.insert(
                "interrupted".into(),
                json!({"at": self.iso_now(), "reason": mark}),
            );
        }
        let now_interrupted = next.get("interrupted").cloned();
        self.set_lease(next);
        drop(guard);
        if now_interrupted.is_some() || interrupted {
            let mut event = Map::new();
            event.insert("type".into(), json!("interrupted"));
            event.insert("interrupted".into(), now_interrupted.unwrap_or(Value::Null));
            self.emit(pane_id, event);
        }
    }

    /// Keeps on the pane's lease the usage limit its agent's provider
    /// stopped the last turn on (`limit_stop`, which `owned_panes` lists
    /// for the usage limit resumer), or drops it once a turn ends without.
    pub(crate) fn set_limit_stop(&self, pane_id: &str, stop: Option<Obj>) {
        // Nothing kept and nothing to keep (every turn of every agent
        // that ends well): the lease is not touched.
        let kept = |lease: &Lease| lease.contains_key("limit_stop");
        if self.closed() || (stop.is_none() && !self.lease(pane_id).is_some_and(|l| kept(&l))) {
            return;
        }
        let _guard = self.lease_lock.lock().unwrap();
        let Some(current) = self.lease(pane_id) else {
            return;
        };
        if lease_str(&current, "phase") != Some("conversation") {
            return;
        }
        let mut next = current.clone();
        match stop {
            Some(stop) => {
                next.insert("limit_stop".into(), Value::Object(stop));
            }
            None if next.contains_key("limit_stop") => {
                next.shift_remove("limit_stop");
            }
            None => return,
        }
        self.set_lease(next);
    }

    /// Tells the pane's chat (and the log) that the session's account
    /// could not be used and it runs with the normal configuration.
    pub(crate) fn tell_profile_warning(&self, pane_id: &str, command: Option<&AgentCommand>) {
        let Some(warning) = command.and_then(|command| command.warning.as_deref()) else {
            return;
        };
        self.log(
            "the session's account cannot be used; it runs with the normal configuration",
            json!({"pane": pane_id, "warning": warning}),
        );
        let mut event = Obj::new();
        event.insert("type".into(), json!("notice"));
        event.insert("kind".into(), json!("error"));
        event.insert("text".into(), json!(warning));
        self.emit(pane_id, event);
    }

    /// The command a start of `agent` resolves for the session, plain or
    /// not (its warning included), None without profiles.
    fn resolved_command_for(
        &self,
        session_id: &str,
        agent: &str,
    ) -> Result<Option<AgentCommand>, String> {
        Ok(Some(
            match (&self.options.command_for_agent, &self.options.command_for) {
                (Some(command_for_agent), _) => command_for_agent(session_id, agent)?,
                (None, Some(command_for)) => command_for(session_id)?,
                (None, None) => return Ok(None),
            },
        ))
    }

    fn profile_command_of(command: AgentCommand, agent: &str) -> Option<AgentCommand> {
        (!command.plain && (command.agent.is_empty() || command.agent == agent)).then_some(command)
    }

    /// The profile command a start of `agent` would use for the session,
    /// None when it starts plain.
    pub(crate) fn command_of_for(
        &self,
        session_id: &str,
        agent: &str,
    ) -> Result<Option<AgentCommand>, String> {
        Ok(self
            .resolved_command_for(session_id, agent)?
            .and_then(|command| Self::profile_command_of(command, agent)))
    }

    /// The session's profile, for a start (`profileOf`), restricted to
    /// `agent`; the pane's chat is told when its account cannot be used.
    pub(crate) fn profile_of_for(
        &self,
        pane_id: &str,
        session_id: &str,
        agent: &str,
    ) -> Result<Option<StartProfile>, String> {
        let resolved = self.resolved_command_for(session_id, agent)?;
        self.tell_profile_warning(pane_id, resolved.as_ref());
        let Some(command) = resolved.and_then(|command| Self::profile_command_of(command, agent))
        else {
            return Ok(None);
        };
        self.log(
            "the conversation process starts with a profile",
            json!({"session": session_id, "profile": command.profile, "program": command.program}),
        );
        Ok(Some(StartProfile {
            program: command.program.clone(),
            env: command.env.clone(),
            unset: command.unset.clone(),
        }))
    }

    /// The profile a session resumes with in the terminal (`resumeProfile`).
    pub(crate) fn resume_profile(&self, session_id: &str) -> Option<AgentCommand> {
        let command_for = self.options.command_for.as_ref()?;
        match command_for(session_id) {
            Ok(command) => Some(command),
            Err(error) => {
                self.log(
                    "the session's profile cannot be used; claude resumes plain",
                    json!({"session": session_id, "error": error}),
                );
                None
            }
        }
    }

    /// The profile a session resumes with, only when it targets `agent`.
    pub(crate) fn resume_profile_for(&self, session_id: &str, agent: &str) -> Option<AgentCommand> {
        self.resume_profile(session_id)
            .filter(|command| command.agent.is_empty() || command.agent == agent)
    }

    fn restart_refusal_of(&self, pane_id: &str, session: &ConversationSession) -> Option<String> {
        let live = session.state();
        let status = sv(live.get("status"));
        idle_stop_refusal(&IdleStopFacts {
            limit_ms: 1,
            now: i64::MAX,
            idle_since: 0,
            last_peer_at: None,
            peer_quiet_ms: None,
            conversation: true,
            alive: true,
            status: if status == "stopped" {
                "idle".into()
            } else {
                status.into()
            },
            busy: session.busy(),
            queued: live
                .get("queue")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            background_tasks: session.background_tasks(),
            shell_running: self.shells_running(pane_id),
            api_key_question: self.api_key_waits(pane_id),
            kept_awake: None,
        })
    }

    /// What the browsers are shown of a session's reactions.
    fn reactions_shown(&self, session: &str) -> Vec<Value> {
        self.reactions
            .list(session)
            .iter()
            .map(crate::reactions::Reaction::shown)
            .collect()
    }

    /// The reactions the pane's agent was not told yet, as the block before
    /// its next message; told once that message is written.
    fn reactions_prelude(&self, pane_id: &str) -> Option<crate::session::Prelude> {
        let lease = self.lease(pane_id)?;
        let session = lease_str(&lease, "session_id")?.to_owned();
        let pending = self.reactions.pending(&session);
        let note = crate::reactions::note(&pending)?;
        let me = self.me.clone();
        Some(crate::session::Prelude {
            texts: vec![note],
            commit: Box::new(move || {
                if let Some(me) = me.upgrade() {
                    me.reactions.delivered(&session, &pending);
                }
            }),
        })
    }

    fn set_model_notice(&self, pane_id: &str, notice: Option<Obj>) {
        if self.closed() {
            return;
        }
        match &notice {
            None => {
                if self.model_notices.lock().unwrap().remove(pane_id).is_none() {
                    return;
                }
            }
            Some(notice) => {
                self.model_notices
                    .lock()
                    .unwrap()
                    .insert(pane_id.to_owned(), notice.clone());
            }
        }
        let mut event = Map::new();
        event.insert("type".into(), json!("model_notice"));
        event.insert(
            "model_notice".into(),
            notice.map(Value::Object).unwrap_or(Value::Null),
        );
        self.emit(pane_id, event);
    }

    pub(crate) fn clear_interrupted(&self, pane_id: &str) {
        if self.closed() {
            return;
        }
        {
            let _guard = self.lease_lock.lock().unwrap();
            let Some(current) = self.lease(pane_id) else {
                return;
            };
            if !current.contains_key("interrupted") {
                return;
            }
            let mut next = current;
            next.shift_remove("interrupted");
            self.set_lease(next);
        }
        self.emit(
            pane_id,
            obj_of(json!({"type": "interrupted", "interrupted": null})),
        );
    }

    pub(crate) fn report(&self, pane_id: &str, status: &str) {
        let Some(lease) = self.lease(pane_id) else {
            return;
        };
        let Some(state) = herdr_state(status) else {
            return;
        };
        if lease_str(&lease, "phase") != Some("conversation") {
            return;
        }
        let report = AgentReport {
            pane_id: pane_id.into(),
            state: state.into(),
            session_id: lease_str(&lease, "session_id").unwrap_or("").into(),
            message: Some("conversation mode".into()),
            agent: Some(
                self.options
                    .drivers
                    .of(lease_str(&lease, "agent"))
                    .terminal
                    .herdr_agent()
                    .to_owned(),
            ),
        };
        let me = self.me();
        let pane = pane_id.to_owned();
        tokio::spawn(async move {
            match me.options.herdr.report_agent(report).await {
                Ok(()) => {
                    if let Some(owned) = &me.options.on_owned_status {
                        owned(&pane);
                    }
                }
                Err(error) => me.log(
                    "could not report the conversation to Herdr",
                    json!({"pane": pane, "error": error}),
                ),
            }
        });
    }

    /// Keeps the pane's lease queue in sync with the live session so an
    /// unclean restart or crash never drops queued messages.
    pub(crate) fn save_queue(&self, pane_id: &str, queue: Vec<Obj>) {
        if self.closed() {
            return;
        }
        let _guard = self.lease_lock.lock().unwrap();
        let Some(lease) = self.lease(pane_id) else {
            return;
        };
        if lease_str(&lease, "phase") != Some("conversation") {
            return;
        }
        let mut next = lease;
        if queue.is_empty() {
            next.shift_remove("queue");
        } else {
            next.insert(
                "queue".into(),
                Value::Array(queue.into_iter().map(Value::Object).collect()),
            );
        }
        self.set_lease(next);
    }

    /// The pane's session, made when conversation mode owns it
    /// (`sessionFor`).
    pub(crate) fn session_for(&self, pane_id: &str) -> Result<ConversationSession, String> {
        if self.closed() {
            return Err("The connection is closing".into());
        }
        let lease = self.lease(pane_id);
        let Some(lease) = lease.filter(|lease| lease_str(lease, "phase") == Some("conversation"))
        else {
            return Err(if self.lease(pane_id).is_some() {
                "This session is being handed over; try again shortly".into()
            } else {
                "The terminal owns this session; show the chat to take it over".into()
            });
        };
        if let Some(session) = self.session(pane_id) {
            return Ok(session);
        }
        let carried: Vec<Obj> = lease
            .get("queue")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_object().cloned())
                    .collect()
            })
            .unwrap_or_default();
        let me = self.me.clone();
        let pane = pane_id.to_owned();
        let weak = |run: fn(&Arc<Inner>, &str)| {
            let me = me.clone();
            let pane = pane.clone();
            move || {
                if let Some(me) = me.upgrade() {
                    run(&me, &pane);
                }
            }
        };
        let emit_me = me.clone();
        let emit_pane = pane.clone();
        let ask_me = me.clone();
        let ask_pane = pane.clone();
        let ask: AskFn = Arc::new(move |prompt: ConversationPrompt| {
            let ask_me = ask_me.clone();
            let pane = ask_pane.clone();
            Box::pin(async move {
                match ask_me.upgrade() {
                    Some(me) => (me.options.ask)(pane, prompt).await,
                    None => Ok(None),
                }
            })
        });
        let driver = self.driver_of(pane_id).protocol;
        let save_driver = driver.clone();
        let mut options = SessionOptions::new(
            pane_id,
            lease_str(&lease, "session_id").unwrap_or(""),
            lease_str(&lease, "cwd").unwrap_or(""),
            Arc::new(holders::GuardedSpawn {
                service: me.clone(),
                pane_id: pane.clone(),
            }),
            Arc::new(move |event: Obj| {
                if let Some(me) = emit_me.upgrade() {
                    me.observe_session_event(&emit_pane, &event);
                    me.emit(&emit_pane, event);
                }
            }),
            ask,
            self.options.read_image.clone(),
            self.options.clock.clone(),
            driver,
        );
        options.log = self.options.log.clone();
        options.review_permission = self.options.review_permission.clone();
        if let Some(settings_path) = save_driver.mode_settings_file()
            && let (Some(read_home), Some(write_home)) = (
                self.options.read_home_file.clone(),
                self.options.write_home_file.clone(),
            )
        {
            let settings_path = settings_path.to_owned();
            let save_me = me.clone();
            let save_pane = pane.clone();
            options.save_always_allow = Some(Arc::new(move |rule: String| {
                let read_home = read_home.clone();
                let write_home = write_home.clone();
                let save_driver = save_driver.clone();
                let settings_path = settings_path.clone();
                let save_me = save_me.clone();
                let save_pane = save_pane.clone();
                Box::pin(async move {
                    let home = match save_me.upgrade() {
                        Some(me) => {
                            let agent = save_driver.agent().to_owned();
                            let session_id = me
                                .options
                                .leases
                                .get(&save_pane)
                                .and_then(|l| lease_str(&l, "session_id").map(str::to_owned))
                                .unwrap_or_default();
                            me.command_of_for(&session_id, &agent)
                                .ok()
                                .flatten()
                                .and_then(|command| {
                                    command
                                        .env
                                        .into_iter()
                                        .find(|(k, _)| k == "HOME")
                                        .map(|(_, v)| v)
                                })
                        }
                        None => None,
                    };
                    let existing = read_home(settings_path.clone(), home.clone()).await;
                    let Some(updated) =
                        save_driver.add_permission_allow(existing.as_deref(), &rule)?
                    else {
                        return Ok(());
                    };
                    write_home(settings_path, home, updated).await
                })
            }));
        }
        {
            // The session's account, as its next start would take it: which
            // sign-in expired, and how to sign it in again.
            let me = me.clone();
            let pane = pane.clone();
            let agent = self.driver_of(pane_id).protocol.agent().to_owned();
            options.auth_hint = Some(Arc::new(move || {
                let me = me.upgrade()?;
                let session_id = me
                    .options
                    .leases
                    .get(&pane)
                    .and_then(|lease| lease_str(&lease, "session_id").map(str::to_owned))
                    .unwrap_or_default();
                let command = me.command_of_for(&session_id, &agent).ok().flatten()?;
                let (_, dir) = command
                    .env
                    .iter()
                    .find(|(name, _)| name == "CLAUDE_CONFIG_DIR" || name == "CODEX_HOME")?;
                Some(roamgate_accounts::clauth::sign_in_hint(
                    std::path::Path::new(dir),
                    &command.profile,
                ))
            }));
        }
        if let Some(seconds) = self.options.permission_timeout_seconds.clone() {
            options.permission_timeout = Some(Arc::new(move || {
                let seconds = seconds();
                Box::pin(async move { seconds.await.saturating_mul(1000) })
            }));
        }
        options.queue = carried;
        options.asleep = lease.contains_key("asleep_at");
        {
            let me = me.clone();
            let pane = pane.clone();
            options.prelude = Some(Arc::new(move || {
                me.upgrade().and_then(|me| me.take_shells(&pane))
            }));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.reactions = Some(Arc::new(move || {
                me.upgrade().and_then(|me| me.reactions_prelude(&pane))
            }));
        }
        if let Some(read) = &self.options.read_transcript {
            let read = read.clone();
            let pane = pane.clone();
            options.read_transcript = Some(Arc::new(move || read(pane.clone())));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_session_id = Some(Arc::new(move |session_id: &str, _previous: &str| {
                let Some(me) = me.upgrade() else { return };
                if me.closed() {
                    return;
                }
                let work_session = {
                    let _guard = me.lease_lock.lock().unwrap();
                    let Some(mut current) = me.lease(&pane) else {
                        return;
                    };
                    current.insert("session_id".into(), json!(session_id));
                    let work_session = lease_str(&current, "work_session_id").map(str::to_owned);
                    me.set_lease(current);
                    work_session
                };
                if let Some(work_session) = work_session {
                    me.continuity
                        .set_active_native_session(&work_session, session_id);
                }
                me.holders.send(&pane, &hold_reply(session_id));
                me.report(&pane, "idle");
                me.emit_lease(&pane);
            }));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_status = Some(Arc::new(move |status: &str| {
                let Some(me) = me.upgrade() else { return };
                if status != "working" {
                    me.clear_stuck(&pane);
                }
                me.report(&pane, status);
            }));
        }
        options.on_output = Some(Arc::new(weak(|me, pane| me.stuck_output(pane))));
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_asleep = Some(Arc::new(move |asleep: bool| {
                if let Some(me) = me.upgrade() {
                    me.set_asleep(&pane, asleep);
                }
            }));
        }
        options.on_peer = Some(Arc::new(weak(|me, pane| me.note_peer(pane))));
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_queue = Some(Arc::new(move |queue: Vec<Obj>| {
                if let Some(me) = me.upgrade() {
                    me.save_queue(&pane, queue);
                }
            }));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_turn = Some(Arc::new(move |running: bool| {
                if let Some(me) = me.upgrade() {
                    me.mark_turn(&pane, if running { "running" } else { "ended" });
                }
            }));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_limit = Some(Arc::new(move |stop: Option<Obj>| {
                if let Some(me) = me.upgrade() {
                    me.set_limit_stop(&pane, stop);
                }
            }));
        }
        {
            let me = me.clone();
            let pane = pane.clone();
            options.on_process = Some(Arc::new(move |pid: Option<u32>, resumed: Option<&str>| {
                let Some(me) = me.upgrade() else { return };
                if me.closed() {
                    return;
                }
                if pid.is_none() {
                    me.mark_turn(&pane, "process_exited");
                }
                let _guard = me.lease_lock.lock().unwrap();
                let Some(current) = me.lease(&pane) else {
                    return;
                };
                if lease_str(&current, "phase") != Some("conversation") {
                    return;
                }
                let mut next = current.clone();
                match pid {
                    None => {
                        next.shift_remove("headless_pid");
                    }
                    Some(pid) => {
                        next.insert("headless_pid".into(), json!(pid));
                    }
                }
                if let Some(resumed) = resumed {
                    let mut ids: Vec<Value> = current
                        .get("headless_session_ids")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|id| id.as_str() != Some(resumed))
                        .collect();
                    ids.push(json!(resumed));
                    let skip = ids.len().saturating_sub(4);
                    next.insert(
                        "headless_session_ids".into(),
                        Value::Array(ids.into_iter().skip(skip).collect()),
                    );
                }
                me.set_lease(next);
            }));
        }
        if let Some(tweak) = &self.options.session_tweak {
            tweak(&mut options);
        }
        let session = ConversationSession::new(options);
        // Made by two callers at once (a takeover's warm-up, a message on
        // another thread): the first one kept is the pane's only session.
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(made) = sessions.get(pane_id) {
            return Ok(made.clone());
        }
        sessions.insert(pane_id.to_owned(), session.clone());
        Ok(session)
    }

    /// The chat's state of a pane (`state`).
    pub(crate) fn state(&self, pane_id: &str) -> Obj {
        let lease = self.lease(pane_id);
        let session = self.session(pane_id);
        let live = session.as_ref().map(|session| session.state());
        let protocol = lease.as_ref().map(|lease| {
            self.options
                .drivers
                .of(lease_str(lease, "agent"))
                .protocol
                .clone()
        });
        let lost = self.recovery.lost.lock().unwrap().get(pane_id).cloned();
        let stuck = self.stuck_of(pane_id);
        let api_key = self.api_key_question(pane_id);
        let shells = self.shell_list(pane_id);
        let get = |key: &str| lease.as_ref().and_then(|lease| lease.get(key)).cloned();
        let mut state = Map::new();
        state.insert("pane_id".into(), json!(pane_id));
        state.insert("owner".into(), get("owner").unwrap_or(json!("terminal")));
        state.insert("phase".into(), get("phase").unwrap_or(json!("terminal")));
        state.insert(
            "session_id".into(),
            get("session_id").unwrap_or(Value::Null),
        );
        state.insert("cwd".into(), get("cwd").unwrap_or(Value::Null));
        state.insert(
            "status".into(),
            live.as_ref()
                .and_then(|live| live.get("status").cloned())
                .unwrap_or(json!("stopped")),
        );
        if let Some(protocol) = &protocol {
            state.insert("agent".into(), json!(protocol.agent()));
            state.insert("capabilities".into(), protocol.capabilities());
        }
        let live_get = |key: &str| live.as_ref().and_then(|live| live.get(key)).cloned();
        state.insert(
            "tools_running".into(),
            live_get("tools_running").unwrap_or(json!(false)),
        );
        state.insert(
            "running_tools".into(),
            live_get("running_tools").unwrap_or(json!([])),
        );
        state.insert(
            "activity".into(),
            live_get("activity").unwrap_or(Value::Null),
        );
        let queue = live_get("queue")
            .or_else(|| get("queue"))
            .or_else(|| {
                self.recovery
                    .parked
                    .lock()
                    .unwrap()
                    .get(pane_id)
                    .map(|items| Value::Array(items.iter().cloned().map(Value::Object).collect()))
            })
            .unwrap_or(json!([]));
        state.insert("queue".into(), queue);
        state.insert(
            "interrupted".into(),
            get("interrupted").unwrap_or(Value::Null),
        );
        if lease.is_some() {
            if let Some(lost) = lost {
                state.insert("lost".into(), Value::Object(lost));
            }
            if let Some(stuck) = stuck {
                state.insert("stuck".into(), Value::Object(stuck));
            }
        }
        if let Some(since) = get("asleep_at").filter(|value| !value.is_null()) {
            state.insert("asleep".into(), json!({"since": since}));
        }
        if let Some(question) = api_key {
            state.insert("api_key_question".into(), Value::Object(question));
        }
        if let Some(next) = live_get("next_prompt").filter(|value| !value.is_null()) {
            state.insert("next_prompt".into(), next);
        }
        if lease.is_some()
            && let Some(notice) = self.model_notices.lock().unwrap().get(pane_id)
        {
            state.insert("model_notice".into(), Value::Object(notice.clone()));
        }
        if lease
            .as_ref()
            .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
        {
            let session = lease
                .as_ref()
                .and_then(|lease| lease_str(lease, "session_id"))
                .unwrap_or("");
            let shown = self.reactions_shown(session);
            if !shown.is_empty() {
                state.insert("reactions".into(), Value::Array(shown));
            }
        }
        if !shells.is_empty() {
            state.insert(
                "shells".into(),
                Value::Array(shells.into_iter().map(Value::Object).collect()),
            );
        }
        self.populate_continuity_state(pane_id, &mut state);
        state
    }

    /// Warms the process for the next turn; a failure shows on that turn.
    /// The pane's session is made before this returns, so a message sent
    /// right after a takeover reaches the session whose process is
    /// starting, never one of its own that would start a second.
    pub(crate) fn warm(&self, pane_id: &str) {
        if self.closed() {
            return;
        }
        let me = self.me();
        let pane = pane_id.to_owned();
        let session = self.session_for(pane_id);
        tokio::spawn(async move {
            let result = match session {
                Ok(session) => session.warm().await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                me.log(
                    "conversation process did not start",
                    json!({"pane": pane, "error": error}),
                );
            }
        });
    }

    /// The pane is gone: its lease goes, and the headless process with it.
    pub(crate) fn pane_closed(&self, pane_id: &str) {
        if self.closed() {
            return;
        }
        self.auto_starter.cancel(pane_id);
        self.forget_peer(pane_id);
        let session = self.sessions.lock().unwrap().remove(pane_id);
        if let Some(session) = session {
            session.dispose(false);
        }
        self.holders.forget(pane_id);
        self.drop_channel(pane_id);
        self.clear_stuck(pane_id);
        self.drop_suspended(pane_id, "pane closed");
        if self.lease(pane_id).is_none() {
            return;
        }
        self.log(
            "the pane of a conversation closed; its lease goes",
            json!({"pane": pane_id}),
        );
        self.delete_lease(pane_id);
        self.emit_lease(pane_id);
    }

    pub(crate) fn drop_suspended(&self, pane_id: &str, why: &str) {
        if !self.suspended.delete(pane_id) {
            return;
        }
        self.log(
            "stopped conversation gone",
            json!({"pane": pane_id, "why": why}),
        );
        if let Some(changed) = &self.options.on_lease_changed {
            changed(pane_id);
        }
    }

    async fn check_suspended(&self, entry: Obj) {
        if self.closed() {
            return;
        }
        let pane = sv(entry.get("pane_id")).to_owned();
        if self.options.herdr.pane_exists(&pane).await == Ok(false) {
            return self.drop_suspended(&pane, "pane closed");
        }
        if let Some(pid) = entry.get("holder_pid").and_then(Value::as_u64)
            && pid > 0
            && !self.options.herdr.pid_alive(pid as u32).await
            && self.suspended.get(&pane).as_ref() == Some(&entry)
        {
            self.drop_suspended(&pane, "holder gone");
        }
    }

    // The switches (service-handover.ts).

    pub(crate) async fn to_conversation(
        &self,
        pane_id: &str,
        session_id: Option<&str>,
        quit_writer: Option<&str>,
    ) -> Obj {
        if let Some(other) = quit_writer {
            self.log(
                "quitting the other claude on the session first",
                json!({"pane": pane_id, "other": other}),
            );
        }
        let result = self
            .handover
            .to_conversation(pane_id, session_id, quit_writer)
            .await
            .unwrap_or_else(refuse);
        self.emit_lease(pane_id);
        if result.get("ok") != Some(&Value::Bool(true)) {
            self.log(
                "conversation mode refused",
                json!({"pane": pane_id, "reason": result.get("reason")}),
            );
            return result;
        }
        if self.closed() {
            return refuse("The connection is closing");
        }
        self.carry_parked(pane_id);
        self.report(pane_id, "idle");
        self.warm(pane_id);
        result
    }

    /// A conversation kept stopped after its holder went away goes back to
    /// the terminal: the agent is resumed at the pane's shell, and what
    /// was queued waits for conversation mode to take the session again.
    async fn resume_stopped_in_terminal(&self, pane_id: &str, lease: &Lease) -> Obj {
        let session_id = lease_str(lease, "session_id").unwrap_or("").to_owned();
        let queued: Vec<Obj> = lease
            .get("queue")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_object().cloned())
                    .collect()
            })
            .unwrap_or_default();
        self.log(
            "a stopped conversation whose holder is gone goes back to the terminal",
            json!({"pane": pane_id, "queued": queued.len()}),
        );
        self.recovery.unread.lock().unwrap().shift_remove(pane_id);
        self.clear_lost(pane_id);
        self.delete_lease(pane_id);
        if !queued.is_empty() {
            self.recovery
                .parked
                .lock()
                .unwrap()
                .entry(pane_id.to_owned())
                .or_default()
                .extend(queued);
        }
        self.emit_lease(pane_id);
        let terminal = self
            .options
            .drivers
            .of(lease_str(lease, "agent"))
            .terminal
            .clone();
        let args = crate::handover::terminal_args_of(lease);
        if let Err(error) = self
            .handover
            .resume_in_shell(pane_id, &*terminal, &session_id, &args)
            .await
        {
            self.log(
                "the agent was not resumed in the terminal",
                json!({"pane": pane_id, "error": error}),
            );
        }
        obj_of(json!({"ok": true, "owner": "terminal", "session_id": session_id}))
    }

    pub(crate) async fn to_terminal(
        &self,
        pane_id: &str,
        interrupt: bool,
        confirm: Option<bool>,
        suspend: Option<Option<String>>,
    ) -> Obj {
        // One writer at a time: the switch to another agent ends first.
        if self
            .lease(pane_id)
            .is_some_and(|lease| lease.contains_key("handoff_phase"))
        {
            return refuse("The conversation is moving to another agent; try again once it has");
        }
        self.settle_api_key(
            pane_id,
            None,
            Some("The session went back to the terminal".into()),
        );
        let held = self.lease(pane_id);
        if let Some(lease) = held.as_ref().filter(|lease| {
            lease_str(lease, "phase") == Some("conversation")
                && recover::holder_gone_lease(lease)
                && !self.holders.connected(pane_id, None, None)
        }) {
            return self.resume_stopped_in_terminal(pane_id, lease).await;
        }
        if held
            .as_ref()
            .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
            && !self.holders.connected(pane_id, None, None)
            && self.recover_later(pane_id).await
        {
            if let Some(lease) = self.lease(pane_id).filter(recover::holder_gone_lease) {
                return self.resume_stopped_in_terminal(pane_id, &lease).await;
            }
            let held = held.unwrap();
            return obj_of(json!({
                "ok": true,
                "owner": "terminal",
                "session_id": lease_str(&held, "session_id"),
            }));
        }
        let mut session = self.session(pane_id);
        if session.is_none() && self.owns(pane_id) {
            session = self.session_for(pane_id).ok();
        }
        let attached = match &session {
            Some(session) => session.attach().await.is_ok(),
            None => false,
        };
        if !attached
            && self.holders.connected(pane_id, None, None)
            && self
                .channel(pane_id)
                .is_some_and(|channel| channel.child_alive())
        {
            return refuse(
                "Roamgate is still reading the conversation process the pane runs; try again in a moment",
            );
        }
        let (holder_pid, job) = self.holders.shell(pane_id);
        let headless: Option<Arc<dyn crate::handover::HeadlessSide>> =
            session.clone().map(|session| {
                Arc::new(SessionSide(session)) as Arc<dyn crate::handover::HeadlessSide>
            });
        let title = suspend.clone().flatten();
        let result = self
            .handover
            .to_terminal(
                pane_id,
                headless,
                ToTerminal {
                    interrupt,
                    confirm,
                    suspend,
                },
            )
            .await
            .unwrap_or_else(refuse);
        let ok = result.get("ok") == Some(&Value::Bool(true));
        if ok
            && let Some(session) = &session
            && self.lease(pane_id).is_none()
        {
            self.sessions.lock().unwrap().remove(pane_id);
            session.dispose(false);
        }
        if ok
            && result.get("suspended") == Some(&Value::Bool(true))
            && let Some(held) = &held
        {
            let mut entry = Map::new();
            entry.insert("pane_id".into(), json!(pane_id));
            entry.insert("session_id".into(), json!(lease_str(held, "session_id")));
            if let Some(title) = title {
                entry.insert("title".into(), json!(title));
            }
            if let Some(agent) = held.get("agent") {
                entry.insert("agent".into(), agent.clone());
            }
            entry.insert("suspended_at".into(), json!(self.iso_now()));
            if let Some(pid) = holder_pid {
                entry.insert("holder_pid".into(), json!(pid));
            }
            if let Some(job) = job {
                entry.insert("job".into(), json!(job));
            }
            self.suspended.set(entry);
            self.log(
                "conversation stopped as a shell job",
                json!({"pane": pane_id}),
            );
        }
        self.emit_lease(pane_id);
        if !ok {
            self.log(
                "hand back refused",
                json!({"pane": pane_id, "reason": result.get("reason")}),
            );
        }
        result
    }

    #[allow(clippy::wrong_self_convention)]
    pub(crate) async fn from_suspended(
        &self,
        pane_id: &str,
        spec: SuspendedSpec,
        attach: impl FnOnce(),
    ) -> Obj {
        let session_id = spec.session_id.clone();
        let result = self
            .handover
            .from_suspended(pane_id, spec)
            .await
            .unwrap_or_else(refuse);
        self.emit_lease(pane_id);
        if result.get("ok") != Some(&Value::Bool(true)) {
            self.log(
                "fg refused",
                json!({"pane": pane_id, "reason": result.get("reason")}),
            );
            return result;
        }
        if self.closed() {
            return refuse("The connection is closing");
        }
        attach();
        if self
            .suspended
            .get(pane_id)
            .is_some_and(|entry| sv(entry.get("session_id")) == session_id)
        {
            self.suspended.delete(pane_id);
        }
        self.log(
            "conversation back from the shell (fg)",
            json!({"pane": pane_id}),
        );
        self.carry_parked(pane_id);
        self.report(pane_id, "idle");
        self.warm(pane_id);
        self.emit_lease(pane_id);
        result
    }

    /// The pane's running conversation when its agent's protocol can take
    /// its subagents' messages itself (maki's ACP task control), whether
    /// or not this version of the agent offers it.
    pub(crate) fn subagent_session(&self, pane_id: &str) -> Option<ConversationSession> {
        if self.closed() || !self.owns(pane_id) {
            return None;
        }
        self.session(pane_id)
            .filter(|session| session.task_control().is_some())
    }

    /// Resolves whether `pane_id` belongs to an AGY session (active lease,
    /// suspended entry, or Herdr `agent.get` fallback) and builds the AGY ACP
    /// launch configuration for a subagent of that pane.
    ///
    /// Returns `Ok(None)` when the pane is not an AGY pane.
    pub(crate) async fn resolve_agy_subagent_launch(
        &self,
        pane_id: &str,
        agent_id: &str,
    ) -> Result<Option<AgySubagentLaunch>, String> {
        let (session_id, cwd, terminal_args) = if let Some(lease) = self.lease(pane_id) {
            let lease_agent = lease_str(&lease, "agent");
            let driver_agent = self.options.drivers.of(lease_agent).protocol.agent();
            let is_agy =
                lease_agent == Some("agy") || (lease_agent.is_none() && driver_agent == "agy");
            if !is_agy {
                return Ok(None);
            }
            let session_id = lease_str(&lease, "session_id").unwrap_or("").to_owned();
            let mut cwd = lease_str(&lease, "cwd").unwrap_or("").to_owned();
            let terminal_args = crate::shared::lease_terminal_args(&lease);
            if cwd.is_empty()
                && let Ok(Some(agent)) = self.options.herdr.agent_get(pane_id).await
            {
                cwd = agent
                    .get("foreground_cwd")
                    .or_else(|| agent.get("cwd"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
            }
            (session_id, cwd, terminal_args)
        } else {
            let suspended_agy = self
                .suspended
                .get(pane_id)
                .filter(|entry| sv(entry.get("agent")) == "agy");
            let (session_id, mut cwd) = match self.options.herdr.agent_get(pane_id).await {
                Ok(Some(agent)) => {
                    let name = sv(agent.get("agent"));
                    let is_agy = name == "agy"
                        || self
                            .options
                            .drivers
                            .for_herdr_agent(name)
                            .is_some_and(|driver| driver.protocol.agent() == "agy");
                    if !is_agy {
                        return Ok(None);
                    }
                    let session_id = agent
                        .get("agent_session")
                        .and_then(|session| session.get("value"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let cwd = agent
                        .get("foreground_cwd")
                        .or_else(|| agent.get("cwd"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    (session_id, cwd)
                }
                Ok(None) => {
                    let Some(entry) = suspended_agy else {
                        return Ok(None);
                    };
                    (sv(entry.get("session_id")).to_owned(), String::new())
                }
                Err(error) => {
                    if let Some(entry) = suspended_agy {
                        (sv(entry.get("session_id")).to_owned(), String::new())
                    } else {
                        return Err(format!("Could not inspect pane agent: {error}"));
                    }
                }
            };
            if cwd.is_empty()
                && let Ok(info) = self.options.herdr.process_info(pane_id).await
            {
                cwd = info
                    .foreground_processes
                    .iter()
                    .find_map(|proc| proc.cwd.as_deref().filter(|c| !c.is_empty()))
                    .unwrap_or("")
                    .to_owned();
            }
            (session_id, cwd, Vec::new())
        };

        let lookup_session = if session_id.is_empty() {
            agent_id
        } else {
            session_id.as_str()
        };
        let profile = match self.command_of_for(lookup_session, "agy") {
            Ok(Some(command)) => Some(StartProfile {
                program: command.program,
                env: command.env,
                unset: command.unset,
            }),
            Ok(None) => None,
            Err(error) => {
                self.log(
                    "could not resolve AGY profile for subagent; using default",
                    json!({"pane": pane_id, "agent_id": agent_id, "error": error}),
                );
                None
            }
        };

        let agy_protocol = self
            .options
            .drivers
            .all()
            .iter()
            .find(|driver| driver.protocol.agent() == "agy")
            .map(|driver| driver.protocol.clone());

        if let Some(protocol) = agy_protocol {
            let hints = self
                .codec_hints(protocol.as_ref(), &terminal_args, profile.as_ref())
                .await;
            let start = protocol.start_command(&StartOptions {
                session_id: agent_id.to_owned(),
                pane_id: Some(pane_id.to_owned()),
                cwd: cwd.clone(),
                flags: Some(terminal_args),
                api_key_answer: None,
                profile,
            });
            let argv: Vec<String> = start
                .get("argv")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let program = argv
                .first()
                .cloned()
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "agy".to_owned());
            let args = if argv.len() > 1 {
                argv[1..].to_vec()
            } else {
                vec!["acp".to_owned(), "--stdio".to_owned()]
            };
            let env = start
                .get("set")
                .and_then(Value::as_object)
                .map(|set| {
                    set.iter()
                        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            let unset = start
                .get("unset")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Ok(Some(AgySubagentLaunch {
                program,
                args,
                cwd,
                env,
                unset,
                mode: hints.mode,
            }))
        } else {
            let mode = fallback_agy_mode(
                &terminal_args,
                profile.as_ref(),
                self.options.read_home_file.as_ref(),
            )
            .await;
            let (program, env, unset) = match profile {
                Some(profile) => (
                    if profile.program.is_empty() {
                        "agy".to_owned()
                    } else {
                        profile.program
                    },
                    profile.env,
                    profile.unset,
                ),
                None => ("agy".to_owned(), Vec::new(), Vec::new()),
            };
            Ok(Some(AgySubagentLaunch {
                program,
                args: vec!["acp".to_owned(), "--stdio".to_owned()],
                cwd,
                env,
                unset,
                mode,
            }))
        }
    }
}

async fn fallback_agy_mode(
    flags: &[String],
    profile: Option<&StartProfile>,
    read_home_file: Option<&ReadHomeFile>,
) -> Option<String> {
    let mut mode = None;
    let mut words = flags.iter();
    while let Some(word) = words.next() {
        if word == "--mode" {
            mode = words.next().cloned();
        } else if let Some(value) = word.strip_prefix("--mode=") {
            mode = Some(value.to_owned());
        }
    }
    if let Some(mode) = mode.filter(|m| !m.is_empty()) {
        return Some(mode);
    }
    let read = read_home_file?;
    let home = profile.and_then(|profile| {
        profile
            .env
            .iter()
            .find(|(key, _)| key == "HOME")
            .map(|(_, value)| value.clone())
    });
    let text = read(".gemini/antigravity-cli/settings.json".to_owned(), home).await?;
    serde_json::from_str::<Value>(&text)
        .ok()?
        .as_object()?
        .get("mode")
        .and_then(Value::as_str)
        .filter(|mode| !mode.is_empty())
        .map(str::to_owned)
}

/// A session as the handover sees it.
struct SessionSide(ConversationSession);

impl crate::handover::HeadlessSide for SessionSide {
    fn busy(&self) -> bool {
        self.0.busy()
    }
    fn background_tasks(&self) -> usize {
        self.0.background_tasks()
    }
    fn queue_length(&self) -> usize {
        self.0.queue_length()
    }
    fn interrupt(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move { self.0.interrupt().await.unwrap_or(false) })
    }
    fn wait_for_result(&self, timeout_ms: u64) -> BoxFuture<'_, bool> {
        Box::pin(self.0.wait_for_result(timeout_ms))
    }
    fn stop(&self) -> BoxFuture<'_, bool> {
        Box::pin(self.0.stop())
    }
    fn pid(&self) -> Option<u32> {
        self.0.pid()
    }
}

impl ConversationService {
    pub fn new(options: ServiceOptions) -> Self {
        let inner = Arc::new_cyclic(|me: &Weak<Inner>| {
            let closed_me = me.clone();
            let closed: Arc<dyn Fn() -> bool + Send + Sync> =
                Arc::new(move || closed_me.upgrade().is_none_or(|me| me.closed()));
            let holders = HolderRegistry::new(options.clock.clone());
            // The handover's lease writes take it too.
            let lease_lock: Arc<Mutex<()>> = Arc::default();
            let mut deps = HandoverDeps::new(
                options.herdr.clone(),
                options.leases.clone(),
                holders.clone(),
                options.drivers.clone(),
                options.clock.clone(),
                options.holder_command.clone(),
            );
            deps.resume_command = options.resume_command.clone();
            deps.launch_command = options.launch_command.clone();
            deps.closed = Some(closed.clone());
            deps.lease_lock = Some(lease_lock.clone());
            deps.terminal_tasks = options.terminal_tasks.clone();
            deps.terminal_agents = options.terminal_agents.clone();
            deps.exact_status = options.exact_status.clone();
            deps.exit_swallowed = options.exit_swallowed.clone();
            if let Some(times) = &options.handover_times {
                deps.times = times.clone();
            }
            {
                let me = me.clone();
                deps.resume_profile = Some(Arc::new(move |session_id: &str| {
                    me.upgrade().and_then(|me| me.resume_profile(session_id))
                }));
            }
            {
                let me = me.clone();
                deps.on_lease = Some(Arc::new(move |pane: &str| {
                    if let Some(me) = me.upgrade() {
                        me.emit_lease(pane);
                    }
                }));
            }
            {
                let me = me.clone();
                deps.on_pane_gone = Some(Arc::new(move |pane: &str| {
                    if let Some(me) = me.upgrade() {
                        me.pane_closed(pane);
                    }
                }));
            }
            {
                let me = me.clone();
                deps.on_release_background = Some(Arc::new(move |pane, session_id| {
                    let Some(me) = me.upgrade() else { return false };
                    // A terminal probe cannot see a headless turn, queued input,
                    // a pending permission prompt or background subagents.
                    if let Some(session) = me.session(pane)
                        && (session.session_id() != session_id
                            || me.restart_refusal_of(pane, &session).is_some())
                    {
                        return false;
                    }
                    me.log(
                        "a background conversation lets its session go to another pane",
                        json!({"pane": pane}),
                    );
                    me.pane_closed(pane);
                    true
                }));
            }
            {
                let me = me.clone();
                deps.on_exit_dialog = Some(Arc::new(move |pane: &str, work: Option<&str>| {
                    if let Some(me) = me.upgrade() {
                        let mut fields = json!({"pane": pane});
                        if let Some(work) = work {
                            fields["work"] = json!(work);
                        }
                        me.log("claude asked before exiting; answered Stay", fields);
                    }
                }));
            }
            let handover = Handover::new(deps);
            let to_conv_me = me.clone();
            let owned_me = me.clone();
            let mut auto = AutoStartDeps::new(
                Arc::new(move |pane: String, session: String| {
                    let me = to_conv_me.clone();
                    Box::pin(async move {
                        match me.upgrade() {
                            Some(me) => Ok(me.to_conversation(&pane, Some(&session), None).await),
                            None => Err("The connection is closing".into()),
                        }
                    })
                }),
                Arc::new(move |pane: &str| {
                    owned_me
                        .upgrade()
                        .is_some_and(|me| me.lease(pane).is_some())
                }),
                closed,
                options.clock.clone(),
            );
            auto.log = options.log.clone();
            let suspended = SuspendedStore::new(
                &options.connection_id,
                options.suspended_file.clone(),
                options.data.clone(),
            );
            let continuity = crate::continuity::WorkSessionStore::new(
                &options.connection_id,
                options.continuity_dir.clone(),
                options.data.clone(),
                options.clock.clone(),
            );
            let reactions = crate::reactions::ReactionStore::new(
                options.reactions_dir.clone(),
                options.data.clone(),
            );
            let unread: IndexSet<String> = options
                .leases
                .all()
                .iter()
                .filter(|lease| lease_str(lease, "phase") == Some("conversation"))
                .filter_map(|lease| lease_str(lease, "pane_id").map(str::to_owned))
                .collect();
            let mut subagent_opts = AgySubagentOptions::new(options.clock.clone());
            subagent_opts.log = options.log.clone();
            if let Some(idle_timeout) = options.agy_subagent_idle_timeout {
                subagent_opts.idle_timeout = idle_timeout;
            }
            if let Some(spawner) = options.agy_subagent_spawner.clone() {
                subagent_opts = subagent_opts.with_spawner(spawner);
            } else if options.agy_subagent_command.is_some() {
                subagent_opts =
                    subagent_opts.with_command_builder(options.agy_subagent_command.clone());
            }
            let agy_subagents = AgySubagentManager::new(subagent_opts);
            Inner {
                me: me.clone(),
                disposed: AtomicBool::new(false),
                holders,
                handover,
                auto_starter: AutoStarter::new(auto),
                sessions: Mutex::new(HashMap::new()),
                subscribers: Mutex::new(HashMap::new()),
                model_notices: Mutex::new(HashMap::new()),
                suspended,
                released: Mutex::new(HashMap::new()),
                lease_lock,
                known: Mutex::new(HashMap::new()),
                aux: auxiliary::AuxState::default(),
                continuity,
                reactions,
                continuity_rt: continuity::ContinuityRuntime::default(),
                holder_side: holders::HolderSideState::default(),
                recovery: recover::RecoveryState::new(unread, options.reattach_limit),
                agent_probes: agents::AgentProbes::default(),
                agy_subagents,
                timers: Mutex::new(Vec::new()),
                options,
            }
        });
        // A switch to another agent cut short: one agent writes.
        inner.recover_switches();
        // A handover cut short (a restart, or the runtime replaced).
        for lease in inner.options.leases.all() {
            let pane = lease_str(&lease, "pane_id").unwrap_or("").to_owned();
            match lease_str(&lease, "phase") {
                Some("to_terminal") => {
                    let mut next = lease.clone();
                    next.insert("phase".into(), json!("conversation"));
                    inner.set_lease(next);
                }
                Some("to_conversation") => {
                    inner.delete_lease(&pane);
                }
                _ => {}
            }
            if let Some(lease) = inner.lease(&pane) {
                inner.known.lock().unwrap().insert(
                    pane.clone(),
                    (
                        lease_str(&lease, "session_id").unwrap_or("").into(),
                        lease_str(&lease, "cwd").unwrap_or("").into(),
                    ),
                );
            }
        }
        let service = Self { inner };
        service.start_timers();
        service
    }

    fn every(&self, ms: u64, run: fn(Arc<Inner>) -> BoxFuture<'static, ()>) {
        if ms == 0 {
            return;
        }
        let me = Arc::downgrade(&self.inner);
        let clock = self.inner.options.clock.clone();
        let handle = tokio::spawn(async move {
            loop {
                sleep_ms(&*clock, ms).await;
                let Some(inner) = me.upgrade() else { return };
                if inner.closed() {
                    return;
                }
                run(inner).await;
            }
        });
        self.inner.timers.lock().unwrap().push(handle);
    }

    fn start_timers(&self) {
        let options = &self.inner.options;
        self.every(options.suspended_watch_ms, |inner| {
            Box::pin(async move {
                for entry in inner.suspended.all() {
                    inner.check_suspended(entry).await;
                }
            })
        });
        self.every(options.holder_watch_ms, |inner| {
            Box::pin(async move { inner.watch_holders().await })
        });
        self.every(options.stuck_check_ms, |inner| {
            Box::pin(async move { inner.check_stuck().await })
        });
        if options.idle_stop_minutes.is_some() {
            self.every(options.idle_check_ms, |inner| {
                Box::pin(async move { inner.check_idle().await })
            });
        }
        if !self.inner.recovery.unread.lock().unwrap().is_empty() {
            let me = Arc::downgrade(&self.inner);
            let clock = options.clock.clone();
            let delay = options.carried_queue_delay_ms;
            let handle = tokio::spawn(async move {
                sleep_ms(&*clock, delay).await;
                let Some(inner) = me.upgrade() else { return };
                let panes: Vec<String> = inner
                    .recovery
                    .unread
                    .lock()
                    .unwrap()
                    .iter()
                    .cloned()
                    .collect();
                for pane in panes {
                    inner.reattach(&pane);
                }
            });
            self.inner.timers.lock().unwrap().push(handle);
        }
    }

    pub fn connection_id(&self) -> &str {
        &self.inner.options.connection_id
    }

    pub fn state(&self, pane_id: &str) -> Obj {
        self.inner.state(pane_id)
    }

    pub fn lease(&self, pane_id: &str) -> Option<Lease> {
        self.inner.lease(pane_id)
    }

    /// The durable cross-agent work session store for this connection.
    pub fn continuity(&self) -> &crate::continuity::WorkSessionStore {
        &self.inner.continuity
    }

    /// Switches an owned conversation pane to another backend (`claude` <-> `agy`)
    /// using the crash-safe single-writer handoff state machine.
    pub async fn switch_agent(
        &self,
        pane_id: &str,
        target_agent: &str,
        reason: &str,
        fresh_session: bool,
    ) -> Value {
        self.inner
            .switch_agent(pane_id, target_agent, reason, fresh_session)
            .await
    }

    /// Puts another session in a conversation-mode pane (`switchSession`).
    /// Each conversation agent and whether the pane's host has it
    /// (`agent_chat.agents`).
    pub async fn agents(&self, pane_id: &str) -> Value {
        self.inner.agents(pane_id).await
    }

    pub async fn switch_session(&self, pane_id: &str, session_id: &str) -> Value {
        let inner = &self.inner;
        let lease = inner.lease(pane_id);
        if !lease
            .as_ref()
            .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
            || inner.handover.running(pane_id)
        {
            return json!({"ok": false, "busy": false, "reason": "conversation mode does not own this pane"});
        }
        if lease_str(lease.as_ref().unwrap(), "session_id") == Some(session_id) {
            return json!({"ok": true});
        }
        if let Some(session) = inner.session(pane_id) {
            if let Some(refusal) = inner.restart_refusal_of(pane_id, &session) {
                return json!({"ok": false, "busy": true, "reason": refusal});
            }
            if session.alive() && !session.asleep() && !session.sleep_process().await {
                return json!({"ok": false, "busy": true, "reason": "it is not idle"});
            }
            inner.sessions.lock().unwrap().remove(pane_id);
            session.dispose(false);
        }
        inner.drop_channel(pane_id);
        inner.clear_lost(pane_id);
        inner.clear_stuck(pane_id);
        let Some(current) = inner.lease(pane_id) else {
            return json!({"ok": false, "busy": false, "reason": "the lease went"});
        };
        let mut next = current;
        next.insert("session_id".into(), json!(session_id));
        next.shift_remove("asleep_at");
        inner.set_lease(next);
        inner.log("conversation session switched", json!({"pane": pane_id}));
        inner.holders.send(pane_id, &hold_reply(session_id));
        inner.report(pane_id, "idle");
        inner.emit_lease(pane_id);
        match inner.start_again(pane_id).await {
            Ok(()) => json!({"ok": true}),
            Err(reason) => json!({"ok": false, "busy": false, "reason": reason}),
        }
    }

    /// Starts the pane's process again with the session's profile now.
    /// Tells the pane's chat something happened to its session (`agent_chat.
    /// notice`): `kind` names it (`account` for a move to another account).
    pub fn notice(&self, pane_id: &str, kind: &str, text: &str) {
        let mut event = Obj::new();
        event.insert("type".into(), json!("notice"));
        event.insert("kind".into(), json!(kind));
        event.insert("text".into(), json!(text));
        self.inner.emit(pane_id, event);
    }

    pub async fn restart_process(&self, pane_id: &str) -> Value {
        let inner = &self.inner;
        if !inner.owns(pane_id) || inner.handover.running(pane_id) {
            return fail("Conversation mode does not own this session");
        }
        if let Some(session) = inner.session(pane_id) {
            if let Some(refusal) = inner.restart_refusal_of(pane_id, &session) {
                let mut refused = fail(restart_refusal(&refusal));
                // Only background work stands in the way: a switch the
                // user asked for waits for it to end (queued).
                if refusal == BACKGROUND_WORK {
                    refused["waits"] = json!("background");
                }
                return refused;
            }
            if session.alive() && !session.asleep() && !session.sleep_process().await {
                return fail("The agent is not idle; try again in a moment");
            }
            inner.sessions.lock().unwrap().remove(pane_id);
            session.dispose(false);
        }
        inner.clear_lost(pane_id);
        inner.clear_stuck(pane_id);
        if let Some(current) = inner.lease(pane_id)
            && current.contains_key("asleep_at")
        {
            let mut next = current;
            next.shift_remove("asleep_at");
            inner.set_lease(next);
        }
        inner.log(
            "conversation process restarts with the session's profile",
            json!({"pane": pane_id}),
        );
        inner.set_model_notice(pane_id, None);
        inner.emit_lease(pane_id);
        match inner.start_again(pane_id).await {
            Ok(()) => json!({"ok": true}),
            Err(reason) => fail(reason),
        }
    }

    /// Types the agent's resume of `session_id` into a terminal pane left
    /// at its bare shell (a restart Herdr did not resume it after): false
    /// when conversation mode holds the pane, or it is not at its shell.
    pub async fn resume_in_shell(
        &self,
        pane_id: &str,
        session_id: &str,
        agent: Option<&str>,
    ) -> Result<bool, String> {
        let terminal = self.inner.options.drivers.of(agent).terminal.clone();
        self.inner
            .handover
            .resume_in_shell(pane_id, &*terminal, session_id, &[])
            .await
    }

    pub async fn restart_terminal(&self, pane_id: &str, session_id: Option<&str>) -> Value {
        Value::Object(
            self.inner
                .handover
                .restart_terminal(pane_id, session_id)
                .await
                .unwrap_or_else(refuse),
        )
    }

    pub fn input_refusal(&self, pane_id: &str) -> Option<String> {
        let phase = self.inner.phase(pane_id);
        (self.inner.handover.running(pane_id)
            || matches!(phase.as_deref(), Some("to_conversation" | "to_terminal")))
        .then(|| "The session is being handed over; try again in a moment".into())
    }

    pub fn model(&self, pane_id: &str) -> Option<String> {
        self.inner
            .session(pane_id)
            .and_then(|session| session.model())
    }

    /// The session conversation mode owns in a pane: (session, cwd).
    pub fn owned_session(&self, pane_id: &str) -> Option<(String, String)> {
        let lease = self.inner.lease(pane_id)?;
        (lease_str(&lease, "owner") == Some("conversation")).then(|| {
            (
                lease_str(&lease, "session_id").unwrap_or("").into(),
                lease_str(&lease, "cwd").unwrap_or("").into(),
            )
        })
    }

    pub fn subscribe(&self, socket: SocketId, pane_id: &str) -> Obj {
        self.inner
            .subscribers
            .lock()
            .unwrap()
            .entry(pane_id.to_owned())
            .or_default()
            .insert(socket);
        let streamed = self
            .inner
            .session(pane_id)
            .map(|session| session.streamed())
            .unwrap_or_default();
        let mut state = self.inner.state(pane_id);
        if !streamed.is_empty() {
            state.insert(
                "streamed".into(),
                Value::Array(streamed.into_iter().map(Value::Object).collect()),
            );
        }
        state
    }

    pub fn unsubscribe(&self, socket: SocketId, pane_id: &str) {
        let mut subscribers = self.inner.subscribers.lock().unwrap();
        if let Some(watchers) = subscribers.get_mut(pane_id) {
            watchers.shift_remove(&socket);
            if watchers.is_empty() {
                subscribers.remove(pane_id);
            }
        }
    }

    pub fn cleanup_ws(&self, socket: SocketId) {
        let mut subscribers = self.inner.subscribers.lock().unwrap();
        subscribers.retain(|_, watchers| {
            watchers.shift_remove(&socket);
            !watchers.is_empty()
        });
    }

    /// A message typed in the chat: Ok `{status, id}`.
    pub async fn send(
        &self,
        pane_id: &str,
        text: &str,
        images: Vec<String>,
        uuid: Option<String>,
    ) -> Result<Value, String> {
        let inner = &self.inner;
        if let Some(queued) = inner.queue_during_switch(pane_id, text, &images, uuid.clone()) {
            return Ok(queued);
        }
        let session = inner.session_for(pane_id)?;
        let command = if images.is_empty() {
            crate::service::auxiliary::parse_model_command(text)
        } else {
            None
        };
        if let Some(model) = command
            && inner.driver_of(pane_id).protocol.models().is_some()
        {
            self.set_model(pane_id, &model).await;
            return Ok(json!({"status": "sent", "id": uuid.unwrap_or_else(random_uuid)}));
        }
        if images.is_empty()
            && let Some(notice) = session.command(text, inner.command_runner(pane_id)).await
        {
            inner.set_model_notice(
                pane_id,
                Some(obj_of(json!({
                    "at": inner.iso_now(),
                    "ok": notice.ok,
                    "requested": js::trim(text),
                    "model": session.model(),
                    "text": notice.text,
                }))),
            );
            return Ok(json!({"status": "sent", "id": uuid.unwrap_or_else(random_uuid)}));
        }
        inner.clear_interrupted(pane_id);
        inner.set_model_notice(pane_id, None);
        // Its id now: its images are kept for its record under it.
        let id = uuid.unwrap_or_else(random_uuid);
        inner.remember_images(&id, &images);
        match session.send(text, images.clone(), Some(id.clone())).await {
            Ok((status, id)) => Ok(json!({"status": status, "id": id})),
            Err(error) => {
                if error != holders::HOLDER_MISSING || !inner.recover_later(pane_id).await {
                    return Err(error);
                }
                if inner.owns(pane_id) {
                    let session = inner.session_for(pane_id)?;
                    let (status, id) = session.send(text, images, Some(id)).await?;
                    return Ok(json!({"status": status, "id": id}));
                }
                let item = obj_of(json!({
                    "id": id,
                    "text": js::trim(text),
                    "images": images,
                    "queued_at": inner.iso_now(),
                }));
                inner.park(pane_id, item);
                Ok(json!({"status": "queued", "id": id}))
            }
        }
    }

    /// Text for the agent from Roamgate itself (`prompt`): false when the
    /// terminal owns the session.
    pub async fn prompt(&self, pane_id: &str, text: &str, peer: bool) -> Result<bool, String> {
        let inner = &self.inner;
        let Some(lease) = inner.lease(pane_id) else {
            return Ok(false);
        };
        if lease_str(&lease, "phase") == Some("terminal") {
            return Ok(false);
        }
        if peer {
            inner.note_peer(pane_id);
        }
        let session = inner.session_for(pane_id)?;
        inner.clear_interrupted(pane_id);
        inner.set_model_notice(pane_id, None);
        session.send(text, Vec::new(), None).await?;
        Ok(true)
    }

    pub async fn voice(
        &self,
        pane_id: &str,
        text: &str,
        stop: bool,
        uuid: Option<String>,
    ) -> Result<Value, String> {
        let inner = &self.inner;
        let session = inner.session_for(pane_id)?;
        if !stop && !is_spoken_stop(text) {
            inner.clear_interrupted(pane_id);
            inner.set_model_notice(pane_id, None);
        }
        let (action, id) = session.voice(text, stop, uuid).await?;
        let mut result = json!({"action": action});
        if let Some(id) = id {
            result["id"] = json!(id);
        }
        Ok(result)
    }

    pub fn dismiss_interrupted(&self, pane_id: &str) {
        self.inner.clear_interrupted(pane_id);
    }

    /// Puts an emoji on a message of the pane's conversation (`on`), or
    /// takes it off, for every browser; the agent is told with the next
    /// message (`reactions.rs`).
    pub fn react(
        &self,
        pane_id: &str,
        entry_id: &str,
        emoji: &str,
        on: bool,
        role: &str,
        preview: &str,
    ) -> Result<Value, String> {
        let inner = &self.inner;
        let lease = inner.lease(pane_id);
        let session = match &lease {
            Some(lease) if lease_str(lease, "phase") == Some("conversation") && !inner.closed() => {
                lease_str(lease, "session_id").unwrap_or("").to_owned()
            }
            _ => return Err(not_owned_reason(&lease)),
        };
        if session.is_empty() {
            return Err("the conversation has no session yet".into());
        }
        let reaction = crate::reactions::Reaction {
            entry_id: entry_id.to_owned(),
            emoji: emoji.to_owned(),
            role: if role == "user" { "user" } else { "assistant" }.to_owned(),
            preview: crate::reactions::preview_of(preview),
            at: inner.iso_now(),
            delivered: false,
        };
        let changed = inner.reactions.set(&session, reaction, on)?;
        let shown = inner.reactions_shown(&session);
        if changed {
            let mut event = Map::new();
            event.insert("type".into(), json!("reactions"));
            event.insert("session_id".into(), json!(session));
            event.insert("reactions".into(), Value::Array(shown.clone()));
            inner.emit(pane_id, event);
        }
        Ok(json!({"reactions": shown}))
    }

    pub fn dismiss_model_notice(&self, pane_id: &str) {
        self.inner.set_model_notice(pane_id, None);
    }

    /// /model: switches the pane's session to another model.
    pub async fn set_model(&self, pane_id: &str, value: &str) -> Value {
        let inner = &self.inner;
        let requested = js::trim(value).to_owned();
        let lease = inner.lease(pane_id);
        if inner.closed()
            || !lease
                .as_ref()
                .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
        {
            return fail(not_owned_reason(&lease));
        }
        let at = inner.iso_now();
        let refused = |reason: String| {
            inner.set_model_notice(
                pane_id,
                Some(obj_of(json!({
                    "at": at,
                    "ok": false,
                    "requested": requested,
                    "model": null,
                    "text": auxiliary::model_refusal_text(&requested, &reason),
                }))),
            );
            inner.log(
                "conversation model switch refused",
                json!({"pane": pane_id, "reason": reason}),
            );
            fail(reason)
        };
        if !auxiliary::is_model_name(&requested) {
            return refused("that is not a model name".into());
        }
        let session = match inner.session_for(pane_id) {
            Ok(session) => session,
            Err(error) => return refused(error),
        };
        let (model, next_turn) = match session.set_model(&requested).await {
            Ok(result) => result,
            Err(reason) => return refused(reason),
        };
        if let Some(models) = &inner.options.models {
            (models.choose)(&session.session_id(), &requested, model.as_deref());
        }
        if let Some(current) = inner.lease(pane_id) {
            let args = crate::shared::lease_terminal_args(&current);
            if args
                .iter()
                .any(|arg| arg == "--model" || arg.starts_with("--model="))
            {
                let mut next = current;
                next.insert(
                    "terminal_args".into(),
                    json!(crate::shared::without_model(&args)),
                );
                inner.set_lease(next);
            }
        }
        inner.set_model_notice(
            pane_id,
            Some(obj_of(json!({
                "at": at,
                "ok": true,
                "requested": requested,
                "model": model,
                "text": auxiliary::model_switch_text(&requested, model.as_deref(), next_turn),
            }))),
        );
        let mut fields = json!({"pane": pane_id, "model": requested});
        if let Some(model) = &model {
            fields["resolved"] = json!(model);
        }
        inner.log("conversation model switched", fields);
        json!({"ok": true, "model": model})
    }

    /// What /model offers (`listModels`).
    pub async fn models(&self, pane_id: &str) -> Result<Value, String> {
        let inner = &self.inner;
        let lease = inner.lease(pane_id);
        let Some(lease) = lease
            .clone()
            .filter(|lease| lease_str(lease, "phase") == Some("conversation") && !inner.closed())
        else {
            return Err(not_owned_reason(&lease));
        };
        let protocol = inner.driver_of(pane_id).protocol;
        let Some(model_driver) = protocol.models() else {
            return Err(format!("{} cannot switch models", protocol.display_name()));
        };
        // The profile's models are Claude's: an agent that names its own
        // (maki's `provider/model`) is asked, started if need be, and
        // offers only those, as it cannot run the profile's.
        let lists_own = model_driver.lists_own();
        let session = if lists_own {
            inner.session_for(pane_id).ok()
        } else {
            inner.session(pane_id)
        };
        let session_id = lease_str(&lease, "session_id").unwrap_or("").to_owned();
        let agent = match &session {
            Some(session) => session.list_models().await,
            None => None,
        };
        let known = session.as_ref().and_then(|session| session.model());
        let own_list = lists_own
            || (protocol.agent() != "claude" && agent.as_ref().is_some_and(|a| !a.is_empty()));
        if lists_own && agent.as_ref().is_none_or(Vec::is_empty) {
            return Err(format!(
                "{} did not list its models; try again once it has started",
                protocol.display_name()
            ));
        }
        let offered = match &inner.options.models {
            Some(models) if !own_list => Some((models.offered)(session_id.clone()).await),
            _ => None,
        };
        let last = match (
            &known,
            inner
                .options
                .models
                .as_ref()
                .and_then(|m| m.last_answered.clone()),
        ) {
            (None, Some(last)) => last(pane_id.to_owned()).await,
            _ => None,
        };
        let offered_models = offered
            .as_ref()
            .map(|(models, _)| models.clone())
            .unwrap_or_default();
        let models = auxiliary::merge_models(agent.as_deref(), &offered_models);
        let agent_len = agent.as_ref().map_or(0, Vec::len);
        let chosen = session
            .as_ref()
            .and_then(|session| session.chosen_model())
            .or_else(|| {
                inner
                    .options
                    .models
                    .as_ref()
                    .and_then(|models| (models.chosen)(&session_id))
            });
        let mut result = json!({
            "models": models,
            "current": known.or(last),
            "chosen": chosen,
            "source": if agent_len > 0 {
                if models.len() > agent_len { "both" } else { "agent" }
            } else {
                "profile"
            },
        });
        if let Some((_, Some(error))) = offered {
            result["error"] = json!(error);
        }
        Ok(result)
    }

    fn mcp_refusal(&self, pane_id: &str) -> Option<String> {
        let inner = &self.inner;
        let lease = inner.lease(pane_id);
        if inner.closed()
            || !lease
                .as_ref()
                .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
        {
            return Some(not_owned_reason(&lease));
        }
        let protocol = inner.driver_of(pane_id).protocol;
        protocol
            .mcp()
            .is_none()
            .then(|| format!("{} has no MCP servers", protocol.display_name()))
    }

    pub async fn mcp(&self, pane_id: &str) -> Result<Value, String> {
        if let Some(refusal) = self.mcp_refusal(pane_id) {
            return Err(refusal);
        }
        let servers = self.inner.session_for(pane_id)?.mcp_status().await?;
        Ok(json!({"servers": servers}))
    }

    pub async fn mcp_action(&self, pane_id: &str, request: Value) -> Value {
        if let Some(refusal) = self.mcp_refusal(pane_id) {
            return fail(refusal);
        }
        let session = match self.inner.session_for(pane_id) {
            Ok(session) => session,
            Err(error) => return fail(error),
        };
        let result = session.mcp_action(request.clone()).await;
        let mut fields = json!({
            "pane": pane_id,
            "action": request.get("action"),
            "server": request.get("server"),
            "ok": result.get("ok"),
        });
        if result.get("ok") != Some(&Value::Bool(true)) {
            fields["reason"] = result.get("reason").cloned().unwrap_or(Value::Null);
        }
        self.inner.log("conversation mcp action", fields);
        result
    }

    pub async fn background(&self, pane_id: &str, tool_use_id: Option<&str>) -> Value {
        let inner = &self.inner;
        let session = inner.session(pane_id);
        let Some(session) = session.filter(|_| !inner.closed() && inner.owns(pane_id)) else {
            return fail("Nothing runs in the foreground");
        };
        let result = session.background(tool_use_id).await;
        let mut fields = json!({"pane": pane_id});
        if let Some(id) = tool_use_id {
            fields["tool_use"] = json!(id);
        }
        let value = match &result {
            Ok(backgrounded) => {
                fields["ok"] = json!(true);
                fields["backgrounded"] = json!(backgrounded);
                json!({"ok": true, "backgrounded": backgrounded})
            }
            Err(reason) => {
                fields["ok"] = json!(false);
                fields["reason"] = json!(reason);
                fail(reason.clone())
            }
        };
        inner.log("conversation background", fields);
        value
    }

    /// A direct message to a subagent of the pane's agent: to the
    /// subagent of the pane's running conversation when its process takes
    /// them itself (maki's task control), else to the AGY subagent runner
    /// Roamgate starts for it.
    pub async fn send_task(&self, pane_id: &str, agent_id: &str, text: &str) -> Value {
        let inner = &self.inner;
        if inner.closed() {
            return json!({"ok": false, "error": "The connection is closing"});
        }
        let (agent, sent) = if let Some(session) = inner.subagent_session(pane_id) {
            (
                session.agent_name().to_owned(),
                session.send_subagent(agent_id, text).await,
            )
        } else {
            let launch = match inner.resolve_agy_subagent_launch(pane_id, agent_id).await {
                Ok(Some(launch)) => launch,
                Ok(None) => {
                    return json!({
                        "ok": false,
                        "error": "Direct subagent messaging is only supported for AGY sessions and Maki conversations",
                    });
                }
                Err(error) => return json!({"ok": false, "error": error}),
            };
            (
                "AGY".to_owned(),
                inner.agy_subagents.send(agent_id, text, launch).await,
            )
        };
        match sent {
            Ok(sent) => {
                inner.log(
                    "conversation subagent message dispatched",
                    json!({
                        "pane": pane_id,
                        "agent": agent,
                        "agent_id": agent_id,
                        "queued": sent.queued,
                        "queued_count": sent.queued_count,
                    }),
                );
                json!({
                    "ok": true,
                    "queued": sent.queued,
                    "running": sent.running,
                    "queued_count": sent.queued_count,
                })
            }
            Err(error) => {
                inner.log(
                    "conversation subagent message failed",
                    json!({"pane": pane_id, "agent": agent, "agent_id": agent_id, "error": error}),
                );
                json!({"ok": false, "error": error})
            }
        }
    }

    /// A subagent's live state ([`ConversationService::send_task`]'s).
    /// A subagent the agent relays (maki's) also answers with what it
    /// relayed of it, `entries`, its view's live part; its state is the
    /// last the agent said, asked only when it said none.
    pub async fn task_state(&self, pane_id: &str, agent_id: &str) -> Value {
        let (state, entries) = match self.inner.subagent_session(pane_id) {
            Some(session) => {
                // Maki's answer is the state now (a message just sent
                // waits in its inbox, which no notification says); what
                // it relayed stands in when it cannot answer.
                let (said, entries) = session.live_subagent(agent_id);
                let state = match (session.subagent_state(agent_id).await, said) {
                    (Ok(state), _) | (Err(_), Some(state)) => state,
                    (Err(error), None) => return json!({"ok": false, "error": error}),
                };
                (state, entries)
            }
            None => (self.inner.agy_subagents.state(agent_id), Vec::new()),
        };
        let mut reply = json!({
            "ok": true,
            "active": state.active,
            "running": state.running,
            "queued": state.queued,
            "error": state.error,
        });
        if !entries.is_empty() {
            reply["entries"] = Value::Array(entries);
        }
        reply
    }

    pub async fn stop_task(&self, pane_id: &str, task_id: &str) -> Value {
        let inner = &self.inner;
        let stopped = if inner.closed() {
            None
        } else if inner.agy_subagents.stop(task_id) {
            Some(("AGY".to_owned(), Ok(())))
        } else if let Some(session) = inner.subagent_session(pane_id) {
            let agent = session.agent_name().to_owned();
            Some((agent, session.stop_subagent(task_id).await))
        } else {
            None
        };
        if let Some((agent, result)) = stopped {
            let mut fields =
                json!({"pane": pane_id, "agent": agent, "task": task_id, "ok": result.is_ok()});
            if let Err(reason) = &result {
                fields["reason"] = json!(reason);
            }
            inner.log("conversation subagent stopped", fields);
            return match result {
                Ok(()) => json!({"ok": true}),
                Err(reason) => fail(reason),
            };
        }
        let session = inner.session(pane_id);
        let Some(session) = session.filter(|_| !inner.closed() && inner.owns(pane_id)) else {
            return fail("Only a running conversation can stop its tasks");
        };
        let result = session.stop_task(task_id).await;
        let mut fields = json!({"pane": pane_id, "task": task_id, "ok": result.is_ok()});
        if let Err(reason) = &result {
            fields["reason"] = json!(reason);
        }
        inner.log("conversation task stop", fields);
        match result {
            Ok(()) => json!({"ok": true}),
            Err(reason) => fail(reason),
        }
    }

    pub async fn recover(&self, pane_id: &str) -> Value {
        match self.inner.recover(pane_id).await {
            Ok(()) => json!({"ok": true}),
            Err(reason) => fail(reason),
        }
    }

    /// The user's answer to the API key question.
    pub fn answer_api_key(&self, pane_id: &str, use_api_key: bool) -> Value {
        let answer = if use_api_key {
            crate::driver::ApiKeyAnswer::Approve
        } else {
            crate::driver::ApiKeyAnswer::Reject
        };
        if self.inner.settle_api_key(pane_id, Some(answer), None) {
            json!({"ok": true})
        } else {
            fail("No question about the API key waits here")
        }
    }

    pub fn shell(&self, pane_id: &str, command: &str, id: Option<String>) -> Result<Value, String> {
        self.inner.run_shell(pane_id, command, id)
    }

    pub fn stop_shell(&self, pane_id: &str, id: &str) -> bool {
        self.inner.stop_shell(pane_id, id)
    }

    /// Rewinds the session conversation mode owns (`service-rewind.ts`).
    pub async fn rewind(
        &self,
        pane_id: &str,
        uuid: &str,
        last_seen: Option<String>,
        mode: &str,
        interrupt: bool,
    ) -> Result<Value, String> {
        let inner = &self.inner;
        let lease = inner.lease(pane_id);
        if inner.closed()
            || !lease
                .as_ref()
                .is_some_and(|lease| lease_str(lease, "phase") == Some("conversation"))
        {
            return Ok(fail(not_owned_reason(&lease)));
        }
        let result = inner
            .session_for(pane_id)?
            .rewind(uuid, last_seen.as_deref(), mode, interrupt)
            .await?;
        if result.get("ok") == Some(&Value::Bool(true)) && mode != "code" {
            inner.clear_interrupted(pane_id);
        }
        Ok(result)
    }

    pub async fn rewind_check(&self, pane_id: &str, uuid: &str) -> Value {
        let inner = &self.inner;
        if let Some(session) = inner.session(pane_id) {
            return session.rewind_check(uuid).await;
        }
        let unknown = json!({"code": "unknown"});
        let Some(read) = inner
            .options
            .read_transcript
            .clone()
            .filter(|_| !inner.closed())
        else {
            return unknown;
        };
        let driver = inner.driver_of(pane_id).protocol;
        let Some(rewind) = driver.rewind() else {
            return unknown;
        };
        match read(pane_id.to_owned()).await {
            Ok(transcript) => rewind.check_transcript(transcript.as_ref(), uuid),
            Err(_) => unknown,
        }
    }

    pub async fn interrupt(&self, pane_id: &str) -> Result<bool, String> {
        self.inner.interrupt(pane_id).await
    }

    pub fn edit_queued(&self, pane_id: &str, id: &str, text: &str) -> bool {
        match self.inner.session(pane_id) {
            Some(session) => session.edit_queued(id, text),
            None => self.inner.edit_parked(pane_id, id, text),
        }
    }

    pub fn remove_queued(&self, pane_id: &str, id: &str) -> Value {
        match self.inner.session(pane_id) {
            Some(session) => session.remove_queued(id).map(Value::Object),
            None => self.inner.remove_parked(pane_id, id).map(Value::Object),
        }
        .unwrap_or(Value::Null)
    }

    /// The user's own switch, asked by a browser (`handover`).
    #[allow(clippy::too_many_arguments)]
    pub async fn handover(
        &self,
        pane_id: &str,
        to: &str,
        interrupt: bool,
        auto: bool,
        session_id: Option<&str>,
        quit_writer: Option<&str>,
        suspend: Option<Option<String>>,
    ) -> Obj {
        let inner = &self.inner;
        if inner.closed() {
            return refuse("The connection is closing");
        }
        if auto {
            inner.log(
                "automatic handover refused",
                json!({"pane": pane_id, "to": to}),
            );
            return refuse("Only the user's switch changes the mode; reload the page");
        }
        if to == "conversation" {
            inner
                .to_conversation(pane_id, session_id, quit_writer)
                .await
        } else {
            inner.to_terminal(pane_id, interrupt, None, suspend).await
        }
    }

    /// The user's fg from the page (`foreground`).
    pub async fn foreground(&self, pane_id: &str) -> Value {
        let inner = &self.inner;
        let Some(entry) = inner.suspended.get(pane_id) else {
            return fail("No conversation is stopped in this pane");
        };
        let info = match inner.options.herdr.process_info(pane_id).await {
            Ok(info) => info,
            Err(error) => return fail(format!("Herdr did not list the pane's processes: {error}")),
        };
        if info.shell_pid.is_none() || info.foreground_process_group_id != info.shell_pid {
            return fail(
                "Something runs in the pane's terminal; once its shell is back at the prompt, type fg there",
            );
        }
        let shell = info
            .foreground_processes
            .iter()
            .find(|process| Some(process.pid as f64) == info.shell_pid);
        let command = match foreground_command(
            sv(entry.get("session_id")),
            entry
                .get("holder_pid")
                .and_then(Value::as_u64)
                .map(|pid| pid as u32),
            entry.get("job").and_then(Value::as_str),
            &shell_name(shell),
        ) {
            Ok(command) => command,
            Err(error) => return fail(format!("Could not type fg into the pane: {error}")),
        };
        if let Err(error) = inner.options.herdr.send_text(pane_id, &command).await {
            return fail(format!("Could not type fg into the pane: {error}"));
        }
        inner.log(
            "fg typed for a stopped conversation",
            json!({"pane": pane_id}),
        );
        json!({"ok": true})
    }

    pub fn suspended_panes(&self) -> Vec<Obj> {
        self.inner.suspended.all()
    }

    pub fn cancel_handover(&self, pane_id: &str) -> Value {
        let cleared = self.inner.handover.cancel_exit(pane_id);
        if cleared {
            self.inner.log(
                "switch cancelled; exit no longer waited for",
                json!({"pane": pane_id}),
            );
        }
        json!({"ok": true, "cleared": cleared})
    }

    /// A claude the user just started in the pane (`autoStart`).
    pub fn auto_start(&self, pane_id: &str, session_id: &str) -> Value {
        let inner = &self.inner;
        if inner.closed() {
            return fail("The connection is closing");
        }
        if inner.lease(pane_id).is_some() {
            return fail("Conversation mode already has this pane");
        }
        if let Some(was) = inner.released.lock().unwrap().get(pane_id)
            && inner.now() - was.at < HANDED_BACK_MS
        {
            return fail("This pane's session just went back to the terminal");
        }
        inner.log(
            "claude started in the pane; conversation mode will take it",
            json!({"pane": pane_id, "session": session_id}),
        );
        let run = inner.auto_starter.start(pane_id, session_id);
        tokio::spawn(run);
        json!({"ok": true})
    }

    /// roamgate-hold's requests, from the review socket.
    pub async fn holder_hold(&self, input: HolderSideInput) -> Obj {
        self.inner.holder_hold(input).await
    }

    pub fn holder_output(
        &self,
        pane_id: &str,
        holder_id: &str,
        offset: i64,
        end: i64,
        data: &str,
    ) -> Value {
        self.inner
            .holder_output(pane_id, holder_id, offset, end, data)
    }

    pub async fn holder_fg(&self, input: HolderSideInput, spec: SuspendedSpec) -> Obj {
        self.inner.holder_fg(input, spec).await
    }

    pub async fn holder_handback(&self, pane_id: &str) -> Obj {
        self.inner.holder_handback(pane_id).await
    }

    pub fn pane_closed(&self, pane_id: &str) {
        self.inner.pane_closed(pane_id);
    }

    /// Drops the leases whose pane is gone.
    pub async fn sweep(&self) {
        let inner = &self.inner;
        for lease in inner.options.leases.all() {
            let pane = lease_str(&lease, "pane_id").unwrap_or("").to_owned();
            let exists = inner.options.herdr.pane_exists(&pane).await.unwrap_or(true);
            if !exists {
                inner.pane_closed(&pane);
            } else if lease_str(&lease, "phase") == Some("conversation")
                && !inner.holders.connected(&pane, None, None)
            {
                inner.recover_later(&pane).await;
                inner.let_go_never_started(&pane).await;
            }
        }
    }

    pub async fn check_idle(&self) {
        self.inner.check_idle().await;
    }

    pub fn handing_over(&self) -> bool {
        self.inner.options.leases.all().iter().any(|lease| {
            let pane = lease_str(lease, "pane_id").unwrap_or("");
            self.inner.handover.running(pane)
                || matches!(
                    lease_str(lease, "phase"),
                    Some("to_conversation" | "to_terminal")
                )
        })
    }

    /// The panes conversation mode holds (`ownedPanes`).
    pub fn owned_panes(&self) -> Vec<Obj> {
        let inner = &self.inner;
        inner
            .options
            .leases
            .all()
            .iter()
            .map(|lease| {
                let pane = lease_str(lease, "pane_id").unwrap_or("");
                let status = inner
                    .session(pane)
                    .map(|session| sv(session.state().get("status")).to_owned());
                let phase = lease_str(lease, "phase").unwrap_or("");
                let agent_status = if phase != "conversation"
                    || matches!(status.as_deref(), Some("working" | "starting"))
                {
                    "working"
                } else if status.as_deref() == Some("blocked") {
                    "blocked"
                } else {
                    "idle"
                };
                obj_of(json!({
                    "pane_id": pane,
                    "session_id": lease_str(lease, "session_id"),
                    "cwd": lease_str(lease, "cwd"),
                    "phase": phase,
                    "agent": inner.options.drivers.of(lease_str(lease, "agent")).terminal.herdr_agent(),
                    "agent_status": agent_status,
                    "holder_gone": recover::holder_gone_lease(lease),
                    "limit_stop": lease.get("limit_stop").filter(|stop| stop.is_object()),
                }))
            })
            .collect()
    }

    /// Ends this runtime: processes run on in the holders; leases stay,
    /// with what was queued, for the runtime after this one.
    pub fn dispose(&self) {
        let inner = &self.inner;
        for timer in inner.timers.lock().unwrap().drain(..) {
            timer.abort();
        }
        inner.dispose_aux();
        inner.auto_starter.dispose();
        if inner.closed() {
            return;
        }
        let sessions: Vec<(String, ConversationSession)> = inner
            .sessions
            .lock()
            .unwrap()
            .iter()
            .map(|(pane, session)| (pane.clone(), session.clone()))
            .collect();
        for (pane, session) in &sessions {
            let queued = session.take_queue();
            if let Some(lease) = inner.lease(pane) {
                let mut next = lease.clone();
                if queued.is_empty() {
                    next.shift_remove("queue");
                } else {
                    next.insert(
                        "queue".into(),
                        Value::Array(queued.into_iter().map(Value::Object).collect()),
                    );
                }
                inner.set_lease(next);
            }
        }
        inner.save_all_holders();
        inner.disposed.store(true, Ordering::SeqCst);
        inner.agy_subagents.shutdown();
        inner.dispose_shells();
        for (_, session) in sessions {
            session.dispose(true);
        }
        inner.sessions.lock().unwrap().clear();
        inner.drop_all_channels();
        inner.subscribers.lock().unwrap().clear();
        let leases = inner.options.leases.clone();
        inner.holders.release_all(|pane| {
            hold_reply(
                leases
                    .get(pane)
                    .as_ref()
                    .and_then(|lease| lease_str(lease, "session_id"))
                    .unwrap_or(""),
            )
        });
    }
}

/// The panes whose lease names one of these (for tests and the adapter).
pub fn lease_panes(leases: &[Lease]) -> HashSet<String> {
    leases
        .iter()
        .filter_map(|lease| lease_str(lease, "pane_id").map(str::to_owned))
        .collect()
}
