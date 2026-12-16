//! `agent-sessions.ts`: the session handlers each connection has (history,
//! older pages, entries, images, commands, artifacts, tasks, summary and
//! downloads), and the task watcher.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, LazyLock, Mutex};

use regex::Regex;
use serde_json::Value;

use crate::activity::{ACTIVITY_TIMEOUT, RemoteActivity, enrich_agent_activity};
use crate::compaction::{COMPACTION_TAIL_BYTES, compacted_since};
use crate::files::SessionFiles;
use crate::history::{
    HISTORY_WINDOW_LIMIT, history_epoch, history_text_hash, redact_history_entry,
    redact_history_update,
};
use crate::holders::held_open_files;
use crate::images::session_image;
use crate::index_store::SessionIndexStore;
use crate::js::{self, Obj, sv};
use crate::projection::{ProjectionCache, Resolved, reads_by_tail};
use crate::resolver::{
    HerdrCall, ResolverContext, claude_successor_id, resolve_agent_session,
    resolve_agent_session_info,
};
use crate::session::SessionFile;
use crate::subagent_handover::SubagentSnapshot;
use crate::tail::find_line_from_end;
use crate::tasks::{
    NESTED_DEPTH, agent_ids, command_outputs_to_watch, parse_agy_session_tasks,
    parse_session_tasks, subagents_to_watch, with_command_activity, with_nested_tasks,
    with_subagent_activity,
};

const MAX_MESSAGES_PER_AGENT: usize = 200;
const TASK_OUTPUT_BYTES: u64 = 32 * 1024;
/// The entries shown (tool calls aside) a subagent's conversation opens
/// with; scrolling up reads those before, a page at a time.
const TASK_ENTRIES: f64 = 60.0;
const SUBAGENT_STAT_MS: f64 = 5000.0;
/// A growing subagent transcript is read again at most this often for the
/// tasks it started (a remote one less often).
const NESTED_READ_MS: f64 = 5000.0;
const NESTED_READ_REMOTE_MS: f64 = 15_000.0;
/// A subagent transcript nobody asked about for this long is forgotten.
const NESTED_KEPT_MS: f64 = 10.0 * 60.0 * 1000.0;
const TASK_ENTRY_CHARS: usize = 4000;
const FOREGROUND_RUNNING_MS: f64 = 2.0 * 60.0 * 60.0 * 1000.0;

/// An agent's session file as a switch back to it reads it
/// ([`AgentSessionHandlers::read_native_session`]).
#[derive(Clone, Debug)]
pub struct NativeSessionFile {
    pub path: String,
    pub bytes: Vec<u8>,
    pub transcript: crate::session_convert::Transcript,
}

/// An error with the code the browser gets (`image_gone`).
#[derive(Debug, Clone)]
pub struct HandlerError {
    pub message: String,
    pub code: Option<String>,
}

impl HandlerError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
        }
    }
    fn gone(message: &str) -> Self {
        Self {
            message: message.into(),
            code: Some(crate::images::SESSION_IMAGE_GONE.into()),
        }
    }
}

impl From<io::Error> for HandlerError {
    fn from(error: io::Error) -> Self {
        Self::new(error.to_string())
    }
}

type Result<T> = std::result::Result<T, HandlerError>;

/// When the held output files were listed, them, and the processes seen.
type Held = (f64, Vec<String>, Option<std::collections::HashSet<String>>);

/// A subagent transcript's own tasks, as last read.
struct NestedRead {
    size: f64,
    read_at: f64,
    used_at: f64,
    tasks: Vec<Value>,
}

/// What a subagent's file and a command's output say of their tasks.
pub struct TaskWatcher {
    files: Arc<dyn SessionFiles>,
    seen: Mutex<HashMap<String, (f64, Option<f64>)>>,
    nested: Mutex<HashMap<String, NestedRead>>,
    metas: Mutex<HashMap<String, Obj>>,
    held: Mutex<Option<Held>>,
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
}

/// Where a subagent's own transcript lives for `agent`.
fn subagent_path(agent: &str, session_path: &str, agent_id: &str) -> String {
    if agent == "maki" {
        return crate::maki::subagent_path(session_path, agent_id);
    }
    if agent == "agy" {
        let dir = std::path::Path::new(session_path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if dir.is_empty() {
            format!("{agent_id}.db")
        } else {
            format!("{dir}/{agent_id}.db")
        }
    } else {
        format!(
            "{}/subagents/agent-{agent_id}.jsonl",
            session_path.strip_suffix(".jsonl").unwrap_or(session_path)
        )
    }
}

impl TaskWatcher {
    pub fn new(files: Arc<dyn SessionFiles>, now: Arc<dyn Fn() -> f64 + Send + Sync>) -> Self {
        Self {
            files,
            seen: Mutex::new(HashMap::new()),
            nested: Mutex::new(HashMap::new()),
            metas: Mutex::new(HashMap::new()),
            held: Mutex::new(None),
            now,
        }
    }

    async fn stat(&self, path: &str, now: f64) -> Option<f64> {
        if let Some((_, file)) = self.seen.lock().unwrap().get(path) {
            return *file;
        }
        let file = self
            .files
            .stat_file(path)
            .await
            .ok()
            .flatten()
            .map(|f| f.mtime_ms);
        self.seen
            .lock()
            .unwrap()
            .insert(path.to_owned(), (now, file));
        file
    }

    fn holds(&self, paths: &[String], now: f64) -> Option<std::collections::HashSet<String>> {
        if self.files.remote() {
            return None;
        }
        let mut held = self.held.lock().unwrap();
        let fresh = held.as_ref().is_some_and(|(at, checked, _)| {
            now - at < SUBAGENT_STAT_MS && paths.iter().all(|p| checked.contains(p))
        });
        if !fresh {
            *held = Some((now, paths.to_vec(), held_open_files(paths)));
        }
        held.as_ref().unwrap().2.clone()
    }

    /// The tasks a subagent's own transcript lists, read again only once
    /// it grew and not more often than every few seconds.
    async fn subagent_tasks(&self, agent: &str, path: &str, now: f64) -> Vec<Value> {
        let every = if self.files.remote() {
            NESTED_READ_REMOTE_MS
        } else {
            NESTED_READ_MS
        };
        {
            let mut nested = self.nested.lock().unwrap();
            nested.retain(|_, read| now - read.used_at < NESTED_KEPT_MS);
            if let Some(read) = nested.get_mut(path)
                && now - read.read_at < every
            {
                read.used_at = now;
                return read.tasks.clone();
            }
        }
        let Some(size) = self
            .files
            .stat_file(path)
            .await
            .ok()
            .flatten()
            .map(|f| f.size.unwrap_or(f.mtime_ms))
        else {
            return Vec::new();
        };
        if let Some(read) = self.nested.lock().unwrap().get_mut(path)
            && read.size == size
        {
            read.read_at = now;
            read.used_at = now;
            return read.tasks.clone();
        }
        let tasks: Vec<Value> = if agent == "maki" {
            Vec::new()
        } else if agent == "agy" {
            if self.files.remote() {
                return Vec::new();
            }
            let owned = path.to_owned();
            let Ok(records) = tokio::task::spawn_blocking(move || {
                crate::antigravity::read_antigravity_session_records(&owned)
            })
            .await
            else {
                return Vec::new();
            };
            parse_agy_session_tasks(&records)
        } else {
            let Ok(text) = self.files.read_text(path).await else {
                return Vec::new();
            };
            parse_session_tasks(&crate::utils::parse_jsonl(&text), None)
                .into_iter()
                .filter(|task| !js::is_true(task.get("foreground")))
                .collect()
        };
        self.nested.lock().unwrap().insert(
            path.to_owned(),
            NestedRead {
                size,
                read_at: now,
                used_at: now,
                tasks: tasks.clone(),
            },
        );
        tasks
    }

    /// A subagent's meta file (what started it, its name and parent).
    async fn subagent_meta(&self, path: &str) -> Option<Obj> {
        if let Some(meta) = self.metas.lock().unwrap().get(path) {
            return Some(meta.clone());
        }
        let text = self.files.read_text(path).await.ok()?;
        let Some(Value::Object(meta)) = js::parse(&text) else {
            return None;
        };
        let mut metas = self.metas.lock().unwrap();
        if metas.len() > 4096 {
            metas.clear();
        }
        metas.insert(path.to_owned(), meta.clone());
        Some(meta)
    }

    /// The tasks with those the subagents started themselves, down to
    /// their own subagents', each under the agent that started it.
    pub async fn with_nested(
        &self,
        agent: &str,
        session_path: &str,
        tasks: Vec<Value>,
    ) -> Vec<Value> {
        if agent == "maki" || agent == "codex" {
            // maki's subagent streams are in the same session; Codex's
            // subagents are threads found by id, theirs in their own.
            return tasks;
        }
        let now = (self.now)();
        let claude = agent == "claude";
        let dir = format!(
            "{}/subagents",
            session_path.strip_suffix(".jsonl").unwrap_or(session_path)
        );
        let mut children: HashMap<String, Vec<Value>> = HashMap::new();
        let mut metas: HashMap<String, Obj> = HashMap::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut level = agent_ids(&tasks);
        for _ in 0..NESTED_DEPTH {
            level.retain(|id| seen.insert(id.clone()));
            if level.is_empty() {
                break;
            }
            let read = futures_util::future::join_all(level.iter().map(|id| {
                let dir = &dir;
                let path = subagent_path(agent, session_path, id);
                async move {
                    let meta_fut = async {
                        if claude {
                            self.subagent_meta(&format!("{dir}/agent-{id}.meta.json"))
                                .await
                        } else {
                            None
                        }
                    };
                    let (list, meta) = futures_util::future::join(
                        self.subagent_tasks(agent, &path, now),
                        meta_fut,
                    )
                    .await;
                    (id.clone(), list, meta)
                }
            }))
            .await;
            level = Vec::new();
            for (id, mut list, meta) in read {
                // The call that started it is its parent's task, not its own.
                if let Some(own) = meta
                    .as_ref()
                    .and_then(|m| js::truthy(sv(m.get("toolUseId"))))
                {
                    list.retain(|task| sv(task.get("id")) != own);
                }
                level.extend(agent_ids(&list));
                if !list.is_empty() {
                    children.insert(id.clone(), list);
                }
                if let Some(meta) = meta {
                    metas.insert(id, meta);
                }
            }
        }
        if claude {
            // The parents named by meta files only: their names, for the rows.
            let parents: Vec<String> = metas
                .values()
                .filter_map(|meta| js::truthy(sv(meta.get("parentAgentId"))).map(str::to_owned))
                .filter(|id| !metas.contains_key(id))
                .collect::<std::collections::HashSet<_>>()
                .into_iter()
                .collect();
            for id in parents {
                if let Some(meta) = self
                    .subagent_meta(&format!("{dir}/agent-{id}.meta.json"))
                    .await
                {
                    metas.insert(id, meta);
                }
            }
        }
        with_nested_tasks(&tasks, &children, &metas)
    }

    /// The tasks with what their files say.
    pub async fn watch(&self, agent: &str, session_path: &str, tasks: Vec<Value>) -> Vec<Value> {
        let now = (self.now)();
        // For AGY, subagent resumes are recorded explicitly via `send_message`,
        // while SQLite checkpoints can touch a finished subagent's `.db` later.
        // Only watch running/lost AGY subagents so checkpoints never revive done ones.
        let mut ids = if agent == "maki" || agent == "codex" {
            // maki's subagent messages live inside the parent's log; a Codex
            // subagent's end is written to its parent's.
            Vec::new()
        } else {
            subagents_to_watch(&tasks, now, 16)
        };
        if agent == "agy" {
            ids.retain(|id| {
                tasks.iter().filter_map(Value::as_object).any(|t| {
                    sv(t.get("agentId")) == id && matches!(sv(t.get("status")), "running" | "lost")
                })
            });
        }
        let outputs = command_outputs_to_watch(&tasks, now);
        if ids.is_empty() && outputs.is_empty() {
            return tasks;
        }
        self.seen
            .lock()
            .unwrap()
            .retain(|_, (at, _)| now - *at < SUBAGENT_STAT_MS);
        // Together, as Promise.all: a remote host's stats go as one command.
        let stats = futures_util::future::join_all(ids.iter().map(|id| {
            let path = subagent_path(agent, session_path, id);
            async move { (id.clone(), self.stat(&path, now).await) }
        }))
        .await;
        let activity: HashMap<String, Option<f64>> = stats.into_iter().collect();
        let mut next = with_subagent_activity(&tasks, &activity, now);
        if !outputs.is_empty() {
            let stats = futures_util::future::join_all(
                outputs
                    .iter()
                    .map(|path| async move { (path.clone(), self.stat(path, now).await) }),
            )
            .await;
            let output_activity: HashMap<String, Option<f64>> = stats.into_iter().collect();
            let open = self.holds(&outputs, now);
            next = with_command_activity(&next, &output_activity, now, &|path| {
                open.as_ref().map(|o| o.contains(path))
            });
        }
        next
    }
}

fn agent_session_value(agent: Option<&Value>) -> Option<String> {
    let value = agent?.get("agent_session")?.get("value")?.as_str()?;
    (!value.is_empty()).then(|| value.to_owned())
}

/// The handlers of one connection.
pub struct AgentSessionHandlers {
    pub herdr: Arc<dyn HerdrCall>,
    pub files: Arc<dyn SessionFiles>,
    pub resolver: Arc<ResolverContext>,
    pub cache: Arc<ProjectionCache>,
    pub tasks: TaskWatcher,
    pub settled: SettledTimes,
    pub now: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// The activity times a remote connection reuses (agent-activity.ts).
    pub remote_activity: RemoteActivity,
}

fn with(mut base: Obj, extra: Obj) -> Value {
    for (key, value) in extra {
        base.insert(key, value);
    }
    Value::Object(base)
}

fn is_not_found(error: &str) -> bool {
    static NOT_FOUND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)not[_ ]found").unwrap());
    NOT_FOUND.is_match(error)
}

impl AgentSessionHandlers {
    pub fn new(
        herdr: Arc<dyn HerdrCall>,
        files: Arc<dyn SessionFiles>,
        resolver: Arc<ResolverContext>,
        store: Option<Arc<SessionIndexStore>>,
        now: Arc<dyn Fn() -> f64 + Send + Sync>,
    ) -> Self {
        Self {
            cache: ProjectionCache::new(files.clone(), store),
            tasks: TaskWatcher::new(files.clone(), now.clone()),
            settled: SettledTimes::default(),
            remote_activity: RemoteActivity::default(),
            herdr,
            files,
            resolver,
            now,
        }
    }

    async fn resolve(&self, params: &Value) -> Result<Resolved> {
        Ok(resolve_agent_session(
            params,
            self.herdr.as_ref(),
            self.files.as_ref(),
            &self.resolver,
        )
        .await?)
    }

    /// Herdr's `agent.list` with each agent's last activity time
    /// (`listWithActivity`).
    pub async fn list_with_activity(&self, params: Value) -> Result<Value> {
        let listed = self
            .herdr
            .call("agent.list", params, None)
            .await
            .map_err(HandlerError::new)?;
        let now = self.now.clone();
        Ok(enrich_agent_activity(
            listed,
            self.files.as_ref(),
            &self.resolver,
            &self.remote_activity,
            ACTIVITY_TIMEOUT,
            &move || now(),
        )
        .await)
    }

    /// Whether session `id` of `agent`, run in `cwd`, has a transcript
    /// here.
    pub async fn session_has_transcript(&self, agent: &str, id: &str, cwd: &str) -> Result<bool> {
        let info = serde_json::json!({
            "agent": agent,
            "cwd": cwd,
            "agent_session": {"agent": agent, "kind": "id", "value": id},
        });
        let resolved = resolve_agent_session_info(
            &serde_json::json!({"pane_id": "-"}),
            info.as_object(),
            self.files.as_ref(),
            &self.resolver,
        )
        .await?;
        Ok(resolved.file.is_some())
    }

    /// The pane's session file now, for the history watcher.
    pub async fn resolve_path(&self, params: &Value) -> Result<Option<String>> {
        Ok(self.resolve(params).await?.file.map(|f| f.path))
    }

    /// Whether the pane's session was compacted since `since`.
    pub async fn compacted_since(&self, pane: &str, since: &str) -> Result<bool> {
        let resolved = self
            .resolve(&serde_json::json!({ "pane_id": pane }))
            .await?;
        let Some(file) = resolved.file else {
            return Ok(false);
        };
        if let Some(stat) = self.files.stat_file(&file.path).await?
            && stat.mtime_ms <= js::date_parse(since)
        {
            return Ok(false);
        }
        let tail = self
            .files
            .read_tail(&file.path, COMPACTION_TAIL_BYTES)
            .await?;
        Ok(compacted_since(&String::from_utf8_lossy(&tail), since))
    }

    /// The session a pane's agent runs now.
    pub async fn pane_session(&self, pane: &str) -> Result<Option<String>> {
        match self
            .herdr
            .call(
                "agent.get",
                serde_json::json!({ "target": pane }),
                Some(5000),
            )
            .await
        {
            Ok(result) => Ok(agent_session_value(result.get("agent"))),
            Err(error) if is_not_found(&error) => Ok(None),
            Err(error) => Err(HandlerError::new(error)),
        }
    }

    /// The pane whose agent runs a session now.
    pub async fn session_pane(&self, session: &str) -> Result<Option<String>> {
        let listed = self
            .herdr
            .call("agent.list", serde_json::json!({}), Some(10_000))
            .await
            .map_err(HandlerError::new)?;
        let agents = listed
            .get("agents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let pane_of = |id: &str| {
            agents.iter().find_map(|agent| {
                let pane = agent.get("pane_id")?.as_str()?;
                (agent_session_value(Some(agent)).as_deref() == Some(id)).then(|| pane.to_owned())
            })
        };
        if let Some(pane) = pane_of(session) {
            return Ok(Some(pane));
        }
        let next = claude_successor_id(session, self.files.as_ref(), &self.resolver)
            .await
            .ok()
            .flatten();
        Ok(next.and_then(|n| pane_of(&n)))
    }

    /// `agent_history.get`: the messages (v1) or the entries' update (v2).
    pub async fn read_history(&self, params: &Value) -> Result<Value> {
        if params.get("history_version").and_then(Value::as_f64) != Some(2.0) {
            return self.read_message_history(params).await;
        }
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            self.cache.invalidate(&resolved).await;
            return Ok(with(
                resolved.value,
                obj! {
                    "history_version" => 2i64,
                    "mode" => "snapshot",
                    "cursor" => obj! {
                        "epoch" => history_epoch(&resolved.agent, "", None, None),
                        "revision" => 1i64,
                    },
                    "window_limit" => HISTORY_WINDOW_LIMIT,
                    "entries" => Vec::<Value>::new(),
                },
            ));
        }
        let (projection, update) = self.cache.history(&resolved, params.get("cursor")).await?;
        let mut out = resolved.value;
        out.insert("file".into(), projection.file.to_value());
        out.insert(
            "updated_at".into(),
            Value::String(js::iso(projection.file.mtime_ms)),
        );
        let Value::Object(update) = redact_history_update(&update) else {
            unreachable!()
        };
        Ok(with(out, update))
    }

    async fn read_message_history(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            self.cache.invalidate(&resolved).await;
            return Ok(with(
                resolved.value,
                obj! { "messages" => Vec::<Value>::new() },
            ));
        }
        let (file, messages) = self
            .cache
            .recent_messages(&resolved, MAX_MESSAGES_PER_AGENT)
            .await?;
        let mut out = resolved.value;
        out.insert("file".into(), file.to_value());
        out.insert("updated_at".into(), Value::String(js::iso(file.mtime_ms)));
        out.insert("messages".into(), Value::Array(messages));
        Ok(Value::Object(out))
    }

    /// The pane's transcript records for a rewind's scan.
    pub async fn read_records(&self, params: &Value) -> Result<Option<Vec<Obj>>> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            return Ok(None);
        }
        Ok(Some(self.cache.records(&resolved).await?))
    }

    /// The pane's transcript records for a reading of its history, within
    /// its last `max_bytes` ([`ProjectionCache::history_records`]), and
    /// whether earlier ones were left out.
    pub async fn read_history_records(
        &self,
        params: &Value,
        max_bytes: u64,
    ) -> Result<Option<(Vec<Obj>, bool)>> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            return Ok(None);
        }
        Ok(Some(
            self.cache.history_records(&resolved, max_bytes).await?,
        ))
    }

    /// The pane's conversation as its whole transcript tells it, for its
    /// move to another agent's session ([`crate::session_convert`]): its
    /// agent and turns; None without a transcript. A Claude user
    /// message's images come along; other agents' are left out (said in
    /// the turn).
    pub async fn read_conversation(
        &self,
        params: &Value,
    ) -> Result<Option<(String, crate::session_convert::Transcript)>> {
        let resolved = self.resolve(params).await?;
        let Some(file) = resolved.file.clone() else {
            return Ok(None);
        };
        let transcript = self.conversation_of(&resolved, &file).await?;
        Ok(Some((resolved.agent.clone(), transcript)))
    }

    async fn conversation_of(
        &self,
        resolved: &Resolved,
        file: &SessionFile,
    ) -> Result<crate::session_convert::Transcript> {
        let trajectory = self.cache.trajectory(resolved, true).await?;
        let has_images = trajectory
            .get("steps")
            .and_then(Value::as_array)
            .is_some_and(|steps| {
                steps.iter().any(|step| {
                    step.pointer("/extra/images")
                        .and_then(Value::as_f64)
                        .is_some_and(|n| n > 0.0)
                })
            });
        let images = if has_images && resolved.agent == "claude" {
            let records = crate::projection::read_jsonl_records(file, self.files.as_ref()).await?;
            crate::session_convert::record_images(&records)
        } else {
            crate::session_convert::ImageMap::new()
        };
        Ok(crate::session_convert::Transcript::from_trajectory(
            &trajectory,
            &images,
        ))
    }

    /// Session `id` of `agent`, run in `cwd`, as its file on the
    /// connection's host holds it, for a switch back to it: its path, its
    /// bytes and the conversation it tells; None without a transcript. An
    /// SQLite session with writes not yet in its file (a write-ahead log
    /// that is not empty: its agent still runs) is refused.
    pub async fn read_native_session(
        &self,
        agent: &str,
        id: &str,
        cwd: &str,
    ) -> Result<Option<NativeSessionFile>> {
        let info = serde_json::json!({
            "agent": agent,
            "cwd": cwd,
            "agent_session": {"agent": agent, "kind": "id", "value": id},
        });
        let resolved = resolve_agent_session_info(
            &serde_json::json!({"pane_id": "-"}),
            info.as_object(),
            self.files.as_ref(),
            &self.resolver,
        )
        .await?;
        let Some(file) = resolved.file.clone() else {
            return Ok(None);
        };
        if file.path.ends_with(".db")
            && let Some(wal) = self.files.stat_file(&format!("{}-wal", file.path)).await?
            && wal.size.unwrap_or(0.0) > 0.0
        {
            return Err(HandlerError::new(
                "the session has writes not yet in its file",
            ));
        }
        let bytes = self.files.read_download(&file.path).await?;
        let transcript = self.conversation_of(&resolved, &file).await?;
        Ok(Some(NativeSessionFile {
            path: file.path,
            bytes,
            transcript,
        }))
    }

    /// `agent_history.older`.
    pub async fn read_older(&self, params: &Value) -> Result<Value> {
        let before = sv(params.get("before_id"));
        if before.is_empty() {
            return Err(HandlerError::new("before_id is required"));
        }
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            self.cache.invalidate(&resolved).await;
            let detail = sv(resolved.value.get("detail"));
            return Err(HandlerError::new(if detail.is_empty() {
                "Agent session is unavailable"
            } else {
                detail
            }));
        }
        let limit = js::to_number(params.get("limit"));
        let page = self
            .cache
            .older(
                &resolved,
                Some(before),
                if limit.is_nan() { 0.0 } else { limit },
            )
            .await?;
        Ok(with(
            resolved.value,
            obj! {
                "entries" => page.entries.iter().map(redact_history_entry).collect::<Vec<_>>(),
                "has_more" => page.has_more,
            },
        ))
    }

    /// `agent_history.entry`.
    pub async fn read_entry(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            self.cache.invalidate(&resolved).await;
            let detail = sv(resolved.value.get("detail"));
            return Err(HandlerError::new(if detail.is_empty() {
                "Agent session is unavailable"
            } else {
                detail
            }));
        }
        let entries = self.cache.entries(&resolved).await?;
        let wanted = sv(params.get("entry_id"));
        let Some(entry) = entries.iter().find(|e| sv(e.get("id")) == wanted) else {
            return Err(HandlerError::new(
                "That history entry is no longer available; refresh the history and try again",
            ));
        };
        let text = sv(entry.get("text"));
        Ok(Value::Object(obj! {
            "entry_id" => sv(entry.get("id")),
            "text" => text,
            "text_hash" => history_text_hash(text),
        }))
    }

    /// `agent_history.image`.
    pub async fn read_image(&self, params: &Value) -> Result<Value> {
        static UUID: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,64}$").unwrap());
        let uuid = sv(params.get("uuid")).to_owned();
        let index = params.get("index").and_then(Value::as_f64).unwrap_or(0.0);
        if !UUID.is_match(&uuid) {
            return Err(HandlerError::gone("invalid uuid"));
        }
        let resolved = self.resolve(params).await?;
        let Some(file) = &resolved.file else {
            let detail = sv(resolved.value.get("detail"));
            return Err(HandlerError::new(if detail.is_empty() {
                "Agent session is unavailable"
            } else {
                detail
            }));
        };
        let image = if reads_by_tail(&resolved.agent, file, self.files.as_ref()) {
            let size = file.size.unwrap_or(0.0) as u64;
            let mut found = |line: &str| session_image(line, &uuid, index);
            find_line_from_end(
                self.files.as_ref(),
                &file.path,
                size,
                &js::quote(&uuid),
                &mut found,
            )
            .await?
        } else {
            session_image(&self.files.read_text(&file.path).await?, &uuid, index)
        };
        image.ok_or_else(|| HandlerError::gone("That image is not in the session"))
    }

    /// `agent_commands.get`.
    pub async fn read_commands(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            return Ok(serde_json::json!({ "commands": [] }));
        }
        let (_, aggregates, partial) = self.cache.aggregates(&resolved).await?;
        Ok(Value::Object(
            obj! { "commands" => aggregates.commands, "partial" => partial.then_some(true) },
        ))
    }

    /// `agent_artifacts.get`.
    pub async fn read_artifacts(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        if resolved.file.is_none() {
            return Ok(serde_json::json!({ "artifacts": [] }));
        }
        let (_, aggregates, partial) = self.cache.aggregates(&resolved).await?;
        Ok(Value::Object(
            obj! { "artifacts" => aggregates.artifacts, "partial" => partial.then_some(true) },
        ))
    }

    /// `agent_tasks.get`.
    pub async fn read_tasks(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        let Some(file) = &resolved.file else {
            return Ok(serde_json::json!({ "tasks": [] }));
        };
        let (_, aggregates, partial) = self.cache.aggregates(&resolved).await?;
        let now = (self.now)();
        let foreground = |task: &Value| js::is_true(task.get("foreground"));
        let running_now: Vec<Value> = aggregates
            .tasks
            .iter()
            .filter(|task| {
                foreground(task)
                    && now - js::date_parse(sv(task.get("startedAt"))) < FOREGROUND_RUNNING_MS
            })
            .cloned()
            .collect();
        let background: Vec<Value> = aggregates
            .tasks
            .iter()
            .filter(|t| !foreground(t))
            .cloned()
            .collect();
        let background = self
            .tasks
            .with_nested(&resolved.agent, &file.path, background)
            .await;
        let tasks = self
            .tasks
            .watch(&resolved.agent, &file.path, background)
            .await;
        Ok(Value::Object(obj! {
            "tasks" => tasks,
            "running_now" => running_now,
            "session" => crate::files::session_name(&file.path),
            "partial" => partial.then_some(true),
        }))
    }

    /// A subagent's conversation, a page at a time: its last entries, or
    /// those before `before_id` (scrolling up), as the pane's own chat
    /// reads them (`agent_history.older`), from the same cache.
    async fn conversation(&self, resolved: &Resolved, path: &str, params: &Value) -> Result<Obj> {
        let Some(file) = self.files.stat_file(path).await? else {
            return Ok(obj! { "entries" => Vec::<Value>::new(), "has_more" => false });
        };
        let transcript = Resolved {
            value: Obj::new(),
            agent: resolved.agent.clone(),
            session_kind: Some("subagent".into()),
            session_value: Some(path.to_owned()),
            file: Some(file),
        };
        let before = sv(params.get("before_id"));
        let limit = js::to_number(params.get("limit"));
        let page = self
            .cache
            .older(
                &transcript,
                (!before.is_empty()).then_some(before),
                match (limit.is_nan(), before.is_empty()) {
                    (false, _) => limit,
                    // `agent_history.older`'s page.
                    (true, false) => 0.0,
                    (true, true) => TASK_ENTRIES,
                },
            )
            .await?;
        let entries: Vec<Value> = page
            .entries
            .iter()
            .map(|entry| {
                let mut entry = entry.as_object().cloned().unwrap_or_default();
                let text = js::head16(sv(entry.get("text")), TASK_ENTRY_CHARS);
                entry.insert("text".into(), Value::String(text));
                Value::Object(entry)
            })
            .collect();
        Ok(obj! { "entries" => entries, "has_more" => page.has_more })
    }

    /// Where a subagent's own transcript is: a Codex subagent is a thread
    /// of its own (None: not found), the others' are by their parent's
    /// session.
    async fn subagent_transcript(
        &self,
        agent: &str,
        session_path: &str,
        agent_id: &str,
    ) -> Result<Option<String>> {
        if agent == "codex" {
            return Ok(self
                .files
                .find_codex_session_by_id(agent_id)
                .await?
                .map(|child| child.path));
        }
        Ok(Some(subagent_path(agent, session_path, agent_id)))
    }

    /// The pane's agent's subagents in its session, each with its whole
    /// transcript, for a switch to another agent to hand them over
    /// ([`crate::subagent_handover`]): the tasks the subagent view lists
    /// (`agent_tasks.get`'s, the foreground ones too), read as
    /// `agent_task.get` reads them.
    pub async fn read_subagents(&self, params: &Value) -> Result<Vec<SubagentSnapshot>> {
        static AGENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
        let resolved = self.resolve(params).await?;
        let Some(file) = resolved.file.clone() else {
            return Ok(Vec::new());
        };
        let projection = self.cache.get(&resolved, true).await?;
        let tasks = self
            .tasks
            .with_nested(&resolved.agent, &file.path, projection.aggregates.tasks)
            .await;
        let tasks = self.tasks.watch(&resolved.agent, &file.path, tasks).await;
        let mut out = Vec::new();
        for task in tasks.iter().filter_map(Value::as_object) {
            if !matches!(sv(task.get("kind")), "agent" | "teammate") {
                continue;
            }
            let agent_id = sv(task.get("agentId"));
            let path = if AGENT.is_match(agent_id) {
                self.subagent_transcript(&resolved.agent, &file.path, agent_id)
                    .await?
            } else {
                None
            };
            let trajectory = match &path {
                Some(path) => {
                    let stat = if resolved.agent == "maki" {
                        // Its transcript is in its parent's file.
                        Some(SessionFile {
                            path: path.clone(),
                            ..file.clone()
                        })
                    } else {
                        self.files.stat_file(path).await.ok().flatten()
                    };
                    match stat {
                        Some(stat) => crate::projection::read_session_projection(
                            &resolved.agent,
                            &stat,
                            self.files.as_ref(),
                            None,
                        )
                        .await
                        .map(|(_, trajectory)| trajectory)
                        .unwrap_or(Value::Null),
                        None => Value::Null,
                    }
                }
                None => Value::Null,
            };
            if let Some(snapshot) = SubagentSnapshot::from_task(task, path, trajectory) {
                out.push(snapshot);
            }
        }
        // In the order they started (the view lists the latest first).
        out.sort_by(|a, b| {
            let at = |s: &SubagentSnapshot| {
                s.started_at
                    .as_deref()
                    .map_or(f64::INFINITY, js::date_parse)
            };
            at(a)
                .partial_cmp(&at(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(out)
    }

    /// `agent_task.get`.
    pub async fn read_task(&self, params: &Value) -> Result<Value> {
        static WORKFLOW: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^wf_[A-Za-z0-9_-]+$").unwrap());
        static AGENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
        let resolved = self.resolve(params).await?;
        let Some(file) = resolved.file.clone() else {
            return Err(HandlerError::new("Agent session is unavailable"));
        };
        let wanted = params.get("task_id");
        let find = |tasks: &[Value]| tasks.iter().find(|t| t.get("id") == wanted).cloned();
        let mut projection = self.cache.get(&resolved, false).await?;
        let mut task = find(&projection.aggregates.tasks);
        if task.is_none() && projection.partial {
            projection = self.cache.get(&resolved, true).await?;
            task = find(&projection.aggregates.tasks);
        }
        // One a subagent started: listed from its transcript.
        if task.is_none() {
            task = find(
                &self
                    .tasks
                    .with_nested(
                        &resolved.agent,
                        &file.path,
                        projection.aggregates.tasks.clone(),
                    )
                    .await,
            );
        }
        let Some(task) = task else {
            return Err(HandlerError::new("That task is no longer in the session"));
        };
        let Some(task) = self
            .tasks
            .watch(&resolved.agent, &file.path, vec![task])
            .await
            .into_iter()
            .next()
        else {
            return Err(HandlerError::new("That task is no longer in the session"));
        };
        let session_dir = file
            .path
            .strip_suffix(".jsonl")
            .unwrap_or(&file.path)
            .to_owned();
        let kind = sv(task.get("kind"));
        let run_id = sv(task.get("runId"));
        if kind == "workflow" && !run_id.is_empty() {
            if !WORKFLOW.is_match(run_id) {
                return Err(HandlerError::new("Unknown workflow"));
            }
            let run_dir = format!("{session_dir}/subagents/workflows/{run_id}");
            let workflow = read_workflow_run(
                self.files.as_ref(),
                &self.settled,
                &run_dir,
                &format!("{session_dir}/workflows/{run_id}.json"),
            )
            .await;
            let agent_id = sv(params.get("agent_id"));
            if !agent_id.is_empty() {
                let known = workflow
                    .get("phases")
                    .and_then(Value::as_array)
                    .is_some_and(|phases| {
                        phases.iter().any(|p| {
                            p.get("agents")
                                .and_then(Value::as_array)
                                .is_some_and(|a| a.iter().any(|a| sv(a.get("agentId")) == agent_id))
                        })
                    });
                if !known {
                    return Err(HandlerError::new("Unknown workflow agent"));
                }
                let page = self
                    .conversation(
                        &resolved,
                        &format!("{run_dir}/agent-{agent_id}.jsonl"),
                        params,
                    )
                    .await?;
                return Ok(with(obj! { "task" => task, "workflow" => workflow }, page));
            }
            return Ok(Value::Object(
                obj! { "task" => task, "workflow" => workflow },
            ));
        }
        let agent_id = sv(task.get("agentId")).to_owned();
        if (kind == "agent" || kind == "teammate") && !agent_id.is_empty() {
            if !AGENT.is_match(&agent_id) {
                return Err(HandlerError::new("Unknown subagent"));
            }
            let Some(path) = self
                .subagent_transcript(&resolved.agent, &file.path, &agent_id)
                .await?
            else {
                return Ok(with(
                    obj! { "task" => task },
                    obj! { "entries" => Vec::<Value>::new(), "has_more" => false },
                ));
            };
            let page = if resolved.agent == "maki" {
                let (projection, _) = crate::projection::read_session_projection(
                    "maki",
                    &SessionFile {
                        path,
                        ..file.clone()
                    },
                    self.files.as_ref(),
                    None,
                )
                .await?;
                let limit = js::to_number(params.get("limit"));
                let limit = if limit.is_finite() && limit > 0.0 {
                    limit as usize
                } else {
                    TASK_ENTRIES as usize
                };
                let before = sv(params.get("before_id"));
                let all = &projection.entries;
                let end = if before.is_empty() {
                    all.len()
                } else {
                    all.iter()
                        .position(|entry| sv(entry.get("id")) == before)
                        .unwrap_or(all.len())
                };
                let start = end.saturating_sub(limit);
                obj! { "entries" => all[start..end].to_vec(), "has_more" => start > 0 }
            } else {
                self.conversation(&resolved, &path, params).await?
            };
            return Ok(with(obj! { "task" => task }, page));
        }
        let output_file = sv(task.get("outputFile")).to_owned();
        let allowed_output = output_file.ends_with(".output")
            || (resolved.agent == "agy"
                && output_file.ends_with(".log")
                && output_file.contains("/.system_generated/tasks/"));
        if !allowed_output {
            return Ok(Value::Object(obj! { "task" => task, "output" => "" }));
        }
        let bytes = self
            .files
            .read_tail(&output_file, TASK_OUTPUT_BYTES)
            .await
            .unwrap_or_default();
        Ok(Value::Object(
            obj! { "task" => task, "output" => String::from_utf8_lossy(&bytes).into_owned() },
        ))
    }

    /// `agent_session.get`.
    pub async fn read_summary(&self, params: &Value) -> Result<Value> {
        let resolved = self.resolve(params).await?;
        let Some(file) = resolved.file.clone() else {
            self.cache.invalidate(&resolved).await;
            return Ok(with(
                resolved.value,
                obj! {
                    "stats" => serde_json::json!({ "turns": 0, "records": 0, "token_usage": null }),
                    "title" => Value::Null,
                    "text" => Value::Null,
                    "truncated" => false,
                    "trajectory" => Value::Null,
                },
            ));
        };
        let (read_file, aggregates, partial) = self.cache.aggregates(&resolved).await?;
        let include_text = js::is_true(params.get("include_text"));
        let include_trajectory = js::is_true(params.get("include_trajectory"));
        let asked = js::to_number(params.get("preview_limit"));
        let preview = if asked.is_nan() || asked == 0.0 {
            512.0 * 1024.0
        } else {
            asked
        };
        let preview = preview.clamp(1.0, 2.0 * 1024.0 * 1024.0).floor() as usize;
        let mut text = Value::Null;
        let mut truncated = false;
        if include_text && sv(resolved.value.get("agent")) == "agy" {
            let records = crate::antigravity::read_antigravity_session_records(&file.path);
            let ndjson = records
                .into_iter()
                .map(|r| js::stringify(&Value::Object(r)))
                .collect::<Vec<_>>()
                .join("\n");
            truncated = js::len16(&ndjson) > preview;
            text = Value::String(if truncated {
                js::head16(&ndjson, preview)
            } else {
                ndjson
            });
        } else if include_text {
            let bytes = self
                .files
                .read_prefix(&file.path, preview as u64 + 1)
                .await?;
            truncated = bytes.len() > preview || read_file.size.unwrap_or(0.0) > preview as f64;
            let shown = if truncated {
                &bytes[..bytes.len().min(preview)]
            } else {
                &bytes[..]
            };
            text = Value::String(String::from_utf8_lossy(shown).into_owned());
        }
        let trajectory = if include_trajectory {
            self.cache.trajectory(&resolved, false).await?
        } else {
            Value::Null
        };
        let mut out = resolved.value;
        out.insert("file".into(), read_file.to_value());
        out.insert(
            "updated_at".into(),
            Value::String(js::iso(read_file.mtime_ms)),
        );
        Ok(with(
            out,
            obj! {
                "stats" => aggregates.stats,
                "title" => aggregates.title.map_or(Value::Null, Value::String),
                "text" => text,
                "truncated" => truncated,
                "trajectory" => trajectory,
                "partial" => partial.then_some(true),
            },
        ))
    }

    /// `/api/agent-session/download`: status, headers, body.
    pub async fn download_file(
        &self,
        params: &Value,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>)> {
        let resolved = self.resolve(params).await?;
        let Some(file) = &resolved.file else {
            return Ok(missing(&resolved));
        };
        let body = self.files.read_download(&file.path).await?;
        let is_db = file.path.ends_with(".db");
        Ok((
            200,
            vec![
                (
                    "content-type".into(),
                    if is_db {
                        "application/vnd.sqlite3"
                    } else {
                        "application/x-ndjson; charset=utf-8"
                    }
                    .into(),
                ),
                (
                    "content-length".into(),
                    js::number_text(file.size.unwrap_or(0.0)),
                ),
                (
                    "content-disposition".into(),
                    content_disposition_filename(&file.path),
                ),
                (
                    "x-agent-session-path".into(),
                    crate::paths::encode_uri_component(&file.path),
                ),
            ],
            body,
        ))
    }

    /// `/api/agent-session/atif`.
    pub async fn download_atif(
        &self,
        params: &Value,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>)> {
        let resolved = self.resolve(params).await?;
        let Some(file) = &resolved.file else {
            return Ok(missing(&resolved));
        };
        let trajectory = self.cache.trajectory(&resolved, true).await?;
        Ok((
            200,
            vec![
                (
                    "content-type".into(),
                    "application/json; charset=utf-8".into(),
                ),
                ("content-disposition".into(), content_disposition_atif(file)),
                (
                    "x-agent-session-path".into(),
                    crate::paths::encode_uri_component(&file.path),
                ),
            ],
            format!("{}\n", js::stringify_pretty(&trajectory)).into_bytes(),
        ))
    }
}

fn missing(resolved: &Resolved) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let detail = sv(resolved.value.get("detail"));
    let body = if detail.is_empty() {
        "session file unavailable"
    } else {
        detail
    };
    (
        404,
        vec![("content-type".into(), "text/plain; charset=utf-8".into())],
        body.as_bytes().to_vec(),
    )
}

/// `replace(/[^\x20-\x7e]|["\r\n]/g, "_")`, one `_` per UTF-16 unit.
fn header_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if (' '..='~').contains(&c) && c != '"' {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

fn content_disposition_filename(path: &str) -> String {
    let fallback_default = if path.ends_with(".db") {
        "session.db"
    } else {
        "session.jsonl"
    };
    let name = header_safe(crate::utils::basename(path));
    format!(
        "attachment; filename=\"{}\"",
        if name.is_empty() {
            fallback_default.to_owned()
        } else {
            name
        }
    )
}

fn content_disposition_atif(file: &SessionFile) -> String {
    let base = file
        .session_id()
        .map(str::to_owned)
        .unwrap_or_else(|| crate::utils::basename(&file.path).to_owned());
    let name = header_safe(crate::utils::without_extension(&base));
    let filename = format!(
        "{}.atif.json",
        if name.is_empty() { "session" } else { &name }
    );
    format!(
        "attachment; filename=\"{filename}\"; filename*=UTF-8''{}",
        crate::paths::encode_uri_component(&filename)
    )
}

fn event_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.clone()),
        other => Some(js::stringify_pretty(other)),
    }
}

/// File times that do not change (a meta file's, an ended agent's
/// transcript), by path: one per file access, as Bun's WeakMap keeps them.
#[derive(Default)]
pub struct SettledTimes(Mutex<HashMap<String, f64>>);

const SETTLED_TIMES_LIMIT: usize = 2000;

/// A workflow run's phases and agents.
pub async fn read_workflow_run(
    files: &dyn SessionFiles,
    settled: &SettledTimes,
    run_dir: &str,
    record_path: &str,
) -> Value {
    let mut phases: Vec<(String, Vec<String>)> = Vec::new();
    let mut agents: Vec<(String, Obj)> = Vec::new();
    fn phase_of<'a>(
        phases: &'a mut Vec<(String, Vec<String>)>,
        title: &str,
    ) -> &'a mut Vec<String> {
        if let Some(at) = phases.iter().position(|(t, _)| t == title) {
            return &mut phases[at].1;
        }
        phases.push((title.to_owned(), Vec::new()));
        &mut phases.last_mut().unwrap().1
    }
    if let Ok(Some(journal)) = files.stat_file(&format!("{run_dir}/journal.jsonl")).await
        && let Ok(text) = files.read_text(&journal.path).await
    {
        for line in text.split('\n') {
            let Some(Value::Object(event)) = js::parse(line) else {
                continue;
            };
            let agent_id = sv(event.get("agentId")).to_owned();
            if agent_id.is_empty() {
                continue;
            }
            let known = agents.iter().position(|(id, _)| *id == agent_id);
            match (sv(event.get("type")), known) {
                ("started", None) => {
                    let label = js::str_of(event.get("label"))
                        .unwrap_or(&agent_id)
                        .to_owned();
                    agents.push((agent_id.clone(), obj! { "agentId" => agent_id.clone(), "label" => label, "state" => "running" }));
                    phase_of(&mut phases, sv(event.get("phase"))).push(agent_id);
                }
                ("result", Some(at)) => {
                    let agent = &mut agents[at].1;
                    agent.insert("state".into(), Value::String("done".into()));
                    js::put(
                        agent,
                        "resultPreview",
                        event_text(event.get("result")).map(|t| js::head16(&t, 300)),
                    );
                }
                ("error" | "failed", Some(at)) => {
                    agents[at]
                        .1
                        .insert("state".into(), Value::String("failed".into()));
                }
                _ => {}
            }
        }
    }
    let record = match files.stat_file(record_path).await {
        Ok(Some(file)) => files
            .read_text(&file.path)
            .await
            .ok()
            .and_then(|t| js::parse(&t)),
        _ => None,
    };
    let build = |phases: &[(String, Vec<String>)], agents: &[(String, Obj)]| -> Vec<Value> {
        phases
            .iter()
            .map(|(title, ids)| {
                Value::Object(obj! {
                    "title" => title.clone(),
                    "agents" => ids.iter().filter_map(|id| agents.iter().find(|(a, _)| a == id).map(|(_, o)| Value::Object(o.clone()))).collect::<Vec<_>>(),
                })
            })
            .collect()
    };
    let Some(Value::Object(record)) = record else {
        add_live_agent_times(files, settled, run_dir, &phases, &mut agents).await;
        return Value::Object(obj! { "phases" => build(&phases, &agents) });
    };
    let mut ordered: Vec<String> = Vec::new();
    for phase in record
        .get("phases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let title = sv(phase.get("title"));
        if !title.is_empty() {
            phase_of(&mut phases, title);
            ordered.push(title.to_owned());
        }
    }
    for item in record
        .get("workflowProgress")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(item) = item.as_object() else {
            continue;
        };
        if sv(item.get("type")) != "workflow_agent" {
            continue;
        }
        let Some(Value::String(agent_id)) = item.get("agentId") else {
            continue;
        };
        let at = match agents.iter().position(|(id, _)| id == agent_id) {
            Some(at) => at,
            None => {
                let label = js::str_of(item.get("label")).unwrap_or(agent_id).to_owned();
                agents.push((
                    agent_id.clone(),
                    obj! { "agentId" => agent_id.clone(), "label" => label, "state" => "done" },
                ));
                phase_of(&mut phases, sv(item.get("phaseTitle"))).push(agent_id.clone());
                agents.len() - 1
            }
        };
        let agent = &mut agents[at].1;
        match sv(item.get("state")) {
            "done" => {
                agent.insert("state".into(), Value::String("done".into()));
            }
            "error" | "failed" => {
                agent.insert("state".into(), Value::String("failed".into()));
            }
            _ => {}
        }
        for key in ["durationMs", "startedAt"] {
            if let Some(n @ Value::Number(_)) = item.get(key) {
                agent.insert(key.into(), n.clone());
            }
        }
        if let Some(Value::String(preview)) = item.get("resultPreview") {
            agent.insert(
                "resultPreview".into(),
                Value::String(js::head16(preview, 300)),
            );
        }
    }
    let mut all: Vec<(String, Vec<String>)> = ordered
        .iter()
        .filter_map(|t| phases.iter().find(|(p, _)| p == t).cloned())
        .collect();
    all.extend(phases.iter().filter(|(t, _)| !ordered.contains(t)).cloned());
    let result = event_text(record.get("result"))
        .map(|t| js::head16(&t, 4000))
        .filter(|t| !t.is_empty());
    Value::Object(obj! { "phases" => build(&all, &agents), "result" => result })
}

async fn add_live_agent_times(
    files: &dyn SessionFiles,
    settled: &SettledTimes,
    run_dir: &str,
    phases: &[(String, Vec<String>)],
    agents: &mut [(String, Obj)],
) {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
    {
        let mut known = settled.0.lock().unwrap();
        if known.len() > SETTLED_TIMES_LIMIT {
            known.clear();
        }
    }
    let mtime = |path: String| async move {
        files
            .stat_file(&path)
            .await
            .ok()
            .flatten()
            .map(|f| f.mtime_ms)
    };
    let settled_mtime = |path: String| async move {
        if let Some(time) = settled.0.lock().unwrap().get(&path).copied() {
            return Some(time);
        }
        let time = mtime(path.clone()).await;
        if let Some(time) = time {
            settled.0.lock().unwrap().insert(path, time);
        }
        time
    };
    let ids: Vec<String> = phases.iter().flat_map(|(_, ids)| ids.clone()).collect();
    let watched: Vec<(usize, String, bool)> = ids
        .into_iter()
        .filter_map(|id| {
            let at = agents.iter().position(|(a, _)| *a == id)?;
            let running = sv(agents[at].1.get("state")) == "running";
            (ID.is_match(&id) && (!files.remote() || running)).then_some((at, id, running))
        })
        .collect();
    // Together, as Promise.all: a remote host's stats go as one command.
    let times = futures_util::future::join_all(watched.iter().map(|(_, id, running)| async move {
        let started = settled_mtime(format!("{run_dir}/agent-{id}.meta.json")).await;
        let transcript = format!("{run_dir}/agent-{id}.jsonl");
        let later = if *running {
            mtime(transcript).await
        } else {
            settled_mtime(transcript).await
        };
        (started, later)
    }))
    .await;
    for ((at, _, running), (started, later)) in watched.iter().zip(times) {
        let agent = &mut agents[*at].1;
        if let Some(started) = started {
            agent.insert("startedAt".into(), js::number(js_round(started)));
        }
        if *running {
            if let Some(active) = later {
                agent.insert("lastActiveAt".into(), js::number(js_round(active)));
            }
        } else if let (Some(started), Some(ended)) = (started, later) {
            agent.insert(
                "durationMs".into(),
                js::number(js_round(ended - started).max(0.0)),
            );
        }
    }
}

/// `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

#[cfg(test)]
mod tests;
