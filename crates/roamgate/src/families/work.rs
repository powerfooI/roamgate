//! The work family in the core: roamgate-work's board, its effects mapped
//! onto the channel (contract/wire/core-channel.md, Reverse targets).
//!
//! - Browser calls: `bridge.work.*` (machine-wide; the error is the
//!   message alone, as Bun's `work-error` reply).
//! - The front's own calls: `internal.work.tool {tool, params, caller,
//!   address?}` (the agent socket's `work` command and the mod's tools),
//!   `internal.work.user_tool {tool, params}` (the voice companion's),
//!   `internal.work.questions_seen {item, threads}` (an item's review
//!   changed), `internal.work.owner_pane {item, connection_id}` and
//!   `internal.work.owner_route {item}` (where an item's comments go).
//! - Browser calls on an item's review: `bridge.work.review {method,
//!   params}`, served by the review family on the home whatever the state
//!   of the review's connection.
//! - Reverse calls: `work.review {op, ...}` (the review service),
//!   `work.notify`, `work.git`, `work.read_file`, `work.checkout`,
//!   `work.panes`, `work.workspaces`, `agents.addresses`,
//!   `connections.list`, `history.changed`, `history.work_changed`.
//! - Pushes: `{work: push}` to every page.
//! - `bridge.work.mirror.*`: the board mirrored to GitHub issues
//!   (roamgate_work::mirror), only where the board runs; each change of an
//!   item mirrors its project again a minute later, and the mirrored
//!   projects' new GitHub comments are read every few minutes.
//!
//! The board runs (its checks, its writes of `<data>/work`) only while the
//! core owns the family; a shadow read while it does not is answered from
//! the file, in memory, writing nothing.

use std::sync::{Arc, Mutex, OnceLock};

use roamgate_base::env::{ProcessEnv, roamgate_env};
use roamgate_base::log::{LogFields, LogLevel, Logger, LoggerOptions, parse_log_level};
use roamgate_base::paths::DataContext;
use roamgate_channel::family::{CoreFamily, FamilyContext, Reply};
use roamgate_channel::peer::{BoxFuture as PeerFuture, IncomingCall};
use roamgate_channel::protocol::{Push, RpcError};
use roamgate_work::mirror::gh::ProcessGh;
use roamgate_work::mirror::{GitHubMirror, MIRROR_POLL};
use roamgate_work::service::{
    BoxFuture, GitRead, OwnerRoute, Pane, WorkDeps, WorkReviews, WorkService, Workspace,
};
use roamgate_work::store::{
    HistorySink, Params, StoreWrites, WorkActor, WorkError, WorkResult, WorkStore, work_directory,
};
use roamgate_work::{By, ReviewSession, ReviewSnapshot, ReviewThread, WorkItem, WorkPush};
use serde_json::{Map, Value, json};

pub const FAMILY: &str = "work";

/// The family, once this build implements it.
pub fn family() -> Option<Arc<dyn CoreFamily>> {
    Some(Arc::new(WorkFamily::default()))
}

#[derive(Default)]
struct WorkFamily {
    /// The board while the core owns the family.
    running: Mutex<Option<Board>>,
    /// Why the board is not served while the core owns the family (its
    /// store could not be opened or moved in): every call says so.
    failed: Mutex<Option<String>>,
}

#[derive(Clone)]
struct Board {
    service: WorkService,
    deps: Arc<ReverseDeps>,
    /// Its mirror to GitHub issues (roamgate_work::mirror).
    mirror: GitHubMirror,
}

fn logger(cx: &FamilyContext) -> Logger {
    let level = roamgate_env(&ProcessEnv, "LOG_LEVEL")
        .and_then(|value| parse_log_level(&value).ok())
        .unwrap_or(LogLevel::Info);
    let clock = cx.clock.clone();
    Logger::with(LoggerOptions {
        level: Some(level),
        scope: Some("bridge".into()),
        now: Some(Arc::new(move || clock.now())),
        ..LoggerOptions::default()
    })
}

fn failed(error: RpcError) -> WorkError {
    WorkError {
        message: error.message,
        code: None,
    }
}

/// What the board asks of Bun, by reverse calls.
struct ReverseDeps {
    cx: FamilyContext,
    /// Writes and tells (a shadow read's deps do neither).
    owned: bool,
    /// This Roamgate's own checkout, asked once.
    checkout: OnceLock<Option<String>>,
    logger: Logger,
    /// The board's GitHub mirror, told each change of an item.
    mirror: OnceLock<GitHubMirror>,
}

impl ReverseDeps {
    async fn call(&self, target: &str, args: Value) -> WorkResult<Value> {
        self.cx.reverse(target, args).await.map_err(failed)
    }

    /// Fire and forget (a notification, the history).
    fn tell(&self, target: &'static str, args: Value) {
        if !self.owned {
            return;
        }
        let cx = self.cx.clone();
        tokio::spawn(async move {
            let _ = cx.reverse(target, args).await;
        });
    }

    async fn ensure_checkout(&self) {
        if self.checkout.get().is_some() {
            return;
        }
        let checkout = self
            .call("work.checkout", json!({}))
            .await
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned));
        let _ = self.checkout.set(checkout);
    }

    async fn connections(&self) -> Vec<Value> {
        self.call("connections.list", json!({}))
            .await
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
    }

    async fn review(&self, op: &str, mut args: Value) -> WorkResult<Value> {
        args["op"] = json!(op);
        self.call("work.review", args).await
    }
}

fn snapshot_of(value: Value) -> WorkResult<Option<ReviewSnapshot>> {
    if value.is_null() {
        return Ok(None);
    }
    ReviewSnapshot::from_value(value)
        .map(Some)
        .ok_or_else(|| WorkError::other("work.review: not a review"))
}

fn thread_of(value: Value) -> WorkResult<ReviewThread> {
    ReviewThread::from_value(value).ok_or_else(|| WorkError::other("work.review: not a thread"))
}

impl WorkReviews for ReverseDeps {
    fn find(&self, item: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSnapshot>>> {
        let args = json!({"item": item});
        Box::pin(async move { snapshot_of(self.review("find", args).await?) })
    }

    fn open(
        &self,
        item: &str,
        connection_id: &str,
        root: &str,
        title: &str,
    ) -> BoxFuture<'_, WorkResult<ReviewSnapshot>> {
        let args =
            json!({"item": item, "connection_id": connection_id, "root": root, "title": title});
        Box::pin(async move {
            snapshot_of(self.review("open", args).await?)?
                .ok_or_else(|| WorkError::other("work.review: the review was not opened"))
        })
    }

    fn get(&self, review: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSnapshot>>> {
        let args = json!({"review": review});
        Box::pin(async move { snapshot_of(self.review("get", args).await?) })
    }

    fn session_of_comment(&self, id: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSession>>> {
        let args = json!({"id": id});
        Box::pin(async move {
            let value = self.review("session_of_comment", args).await?;
            Ok((!value.is_null())
                .then(|| ReviewSession::from_value(value))
                .flatten())
        })
    }

    fn add_thread(
        &self,
        session_id: &str,
        author: &str,
        text: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args =
            json!({"session_id": session_id, "author": author, "text": text, "anchor": anchor});
        Box::pin(async move { thread_of(self.review("add_thread", args).await?) })
    }

    fn move_thread(
        &self,
        session_id: &str,
        thread_id: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args = json!({"session_id": session_id, "thread_id": thread_id, "anchor": anchor});
        Box::pin(async move { thread_of(self.review("move_thread", args).await?) })
    }

    fn set_anchor(
        &self,
        session_id: &str,
        thread_id: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args = json!({"session_id": session_id, "thread_id": thread_id, "anchor": anchor});
        Box::pin(async move { thread_of(self.review("set_anchor", args).await?) })
    }

    fn add_image(
        &self,
        session_id: &str,
        kind: &str,
        data: Vec<u8>,
    ) -> BoxFuture<'_, WorkResult<String>> {
        use base64::Engine as _;
        let args = json!({
            "session_id": session_id,
            "type": kind,
            "data": base64::engine::general_purpose::STANDARD.encode(data),
        });
        Box::pin(async move {
            self.review("add_image", args)
                .await?
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| WorkError::other("work.review: no image path"))
        })
    }

    fn edit_comment(
        &self,
        session_id: &str,
        comment_id: &str,
        author: &str,
        text: &str,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args = json!({"session_id": session_id, "comment_id": comment_id, "author": author, "text": text});
        Box::pin(async move { thread_of(self.review("edit_comment", args).await?) })
    }

    fn reply(
        &self,
        session_id: &str,
        comment_id: &str,
        author: &str,
        text: &str,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args = json!({"session_id": session_id, "comment_id": comment_id, "author": author, "text": text});
        Box::pin(async move { thread_of(self.review("reply", args).await?) })
    }

    fn resolve(
        &self,
        session_id: &str,
        comment_id: &str,
        resolved: bool,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let args =
            json!({"session_id": session_id, "comment_id": comment_id, "resolved": resolved});
        Box::pin(async move { thread_of(self.review("resolve", args).await?) })
    }

    fn delete_comment(
        &self,
        session_id: &str,
        comment_id: &str,
        author: &str,
    ) -> BoxFuture<'_, WorkResult<(String, Option<ReviewThread>)>> {
        let args = json!({"session_id": session_id, "comment_id": comment_id, "author": author});
        Box::pin(async move {
            let value = self.review("delete_comment", args).await?;
            let deleted = value["deleted"].as_str().unwrap_or_default().to_owned();
            let thread = match value.get("thread") {
                None | Some(Value::Null) => None,
                Some(thread) => Some(thread_of(thread.clone())?),
            };
            Ok((deleted, thread))
        })
    }
}

impl WorkDeps for ReverseDeps {
    fn publish(&self, push: WorkPush) {
        if !self.owned {
            return;
        }
        if let Some(mirror) = self.mirror.get() {
            mirror.changed(push.item.as_deref());
        }
        self.cx.push(Push {
            message: json!({ "work": push }),
            ..Push::default()
        });
    }

    fn reviews(&self) -> Option<&dyn WorkReviews> {
        Some(self)
    }

    fn notify(&self, item: &WorkItem, publish: bool) {
        self.tell(
            "work.notify",
            json!({"op": if publish { "publish" } else { "clear" }, "item": item}),
        );
    }

    fn has_git(&self) -> bool {
        true
    }

    fn git<'a>(
        &'a self,
        root: &'a str,
        args: Vec<String>,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, GitRead> {
        Box::pin(async move {
            let read = self
                .call(
                    "work.git",
                    json!({"root": root, "args": args, "connection_id": connection_id}),
                )
                .await
                .unwrap_or(Value::Null);
            GitRead {
                code: read["code"].as_i64().map(|code| code as i32),
                stdout: read["stdout"].as_str().unwrap_or_default().to_owned(),
            }
        })
    }

    fn branch_stack<'a>(
        &'a self,
        root: &'a str,
        branch: &'a str,
        base: Option<&'a str>,
        list: bool,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.call(
                "work.branch_stack",
                json!({"root": root, "branch": branch, "base": base, "commits": list, "connection_id": connection_id}),
            )
            .await
            .ok()
            .filter(|value| value.is_object())
        })
    }

    fn has_read_file(&self) -> bool {
        true
    }

    fn read_file<'a>(
        &'a self,
        root: &'a str,
        path: &'a str,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            self.call(
                "work.read_file",
                json!({"root": root, "path": path, "connection_id": connection_id}),
            )
            .await
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
        })
    }

    fn sessions(&self) -> Option<BoxFuture<'_, WorkResult<Vec<String>>>> {
        Some(Box::pin(async move {
            let listed = self.call("agents.addresses", json!({})).await?;
            Ok(listed
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|each| each.as_str().map(str::to_owned))
                .collect())
        }))
    }

    fn deployed(&self) -> Option<String> {
        let checkout = self.checkout.get()?.as_ref()?;
        roamgate_work::deployed::deployed_of(std::path::Path::new(checkout))
    }

    fn own_root(&self) -> Option<String> {
        self.checkout.get().cloned().flatten()
    }

    fn default_connection(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let listed = self.connections().await;
            listed
                .iter()
                .find(|each| each["is_default"] == true)
                .or(listed.first())
                .and_then(|each| each["id"].as_str().map(str::to_owned))
        })
    }

    fn has_places(&self) -> bool {
        true
    }

    fn panes<'a>(&'a self, connection_id: &'a str) -> BoxFuture<'a, Result<Vec<Pane>, String>> {
        Box::pin(async move {
            let listed = self
                .call("work.panes", json!({"connection_id": connection_id}))
                .await
                .map_err(|error| error.message)?;
            serde_json::from_value(listed).map_err(|error| error.to_string())
        })
    }

    fn ready_panes<'a>(
        &'a self,
        connection_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<Vec<Pane>>, String>> {
        Box::pin(async move {
            let listed = self
                .call(
                    "work.panes",
                    json!({"connection_id": connection_id, "ready": true}),
                )
                .await
                .map_err(|error| error.message)?;
            if listed.is_null() {
                return Ok(None);
            }
            serde_json::from_value(listed)
                .map(Some)
                .map_err(|error| error.to_string())
        })
    }

    fn connection_ids(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            self.connections()
                .await
                .iter()
                .filter_map(|each| each["id"].as_str().map(str::to_owned))
                .collect()
        })
    }

    fn workspaces<'a>(
        &'a self,
        connection_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Workspace>, String>> {
        Box::pin(async move {
            let listed = self
                .call("work.workspaces", json!({"connection_id": connection_id}))
                .await
                .map_err(|error| error.message)?;
            serde_json::from_value(listed).map_err(|error| error.to_string())
        })
    }

    fn generation<'a>(&'a self, connection_id: &'a str) -> BoxFuture<'a, Option<u64>> {
        Box::pin(async move {
            self.connections()
                .await
                .iter()
                .find(|each| each["id"] == connection_id)
                .and_then(|each| each["generation"].as_u64())
        })
    }

    fn log(&self, message: &str, fields: Value) {
        let fields: LogFields = fields.as_object().cloned().unwrap_or_default();
        self.logger.warn(message, Some(&fields));
    }
}

/// The store's writes told to Bun's local history.
struct ReverseHistory(Arc<ReverseDeps>);

impl HistorySink for ReverseHistory {
    fn changed(&self, area: &str, id: Option<&str>) {
        // The core's own history while it owns it, else Bun's.
        if self.0.owned && super::history::tell_area(&self.0.cx, area, id) {
            return;
        }
        self.0
            .tell("history.changed", json!({"area": area, "id": id}));
    }

    fn work_changed(
        &self,
        item: Option<&WorkItem>,
        id: &str,
        change: &Map<String, Value>,
        actor: &WorkActor,
        at: &str,
    ) {
        let args = json!({"item": item, "id": id, "change": change, "actor": actor, "at": at});
        if self.0.owned
            && let Ok(change) = serde_json::from_value(args.clone())
            && super::history::tell_work(&self.0.cx, change)
        {
            return;
        }
        self.0.tell("history.work_changed", args);
    }
}

/// A board on the channel: `owned`, it writes the store, pushes and tells;
/// otherwise it reads the store into memory and writes nothing. Owned, an
/// Err says why the store cannot be served (nothing was changed).
fn board(cx: &FamilyContext, owned: bool) -> Result<Board, WorkError> {
    let deps = Arc::new(ReverseDeps {
        cx: cx.clone(),
        owned,
        checkout: OnceLock::new(),
        logger: logger(cx),
        mirror: OnceLock::new(),
    });
    let context = DataContext::from_env(&ProcessEnv);
    let directory = work_directory(&ProcessEnv, &context.data_root());
    let writes = if owned {
        StoreWrites::Disk {
            context,
            can_write: None,
        }
    } else {
        StoreWrites::Memory
    };
    let clock = cx.clock.clone();
    let store = WorkStore::open(
        &directory,
        writes,
        Arc::new(ReverseHistory(deps.clone())),
        Arc::new(move || roamgate_work::text::iso(clock.now())),
    )?;
    if let Some(migrated) = &store.migrated {
        let mut fields = LogFields::new();
        fields.insert("projects".into(), json!(migrated.projects));
        fields.insert("items".into(), json!(migrated.items));
        fields.insert("skipped".into(), json!(migrated.skipped));
        fields.insert("database".into(), json!(store.path.display().to_string()));
        match &migrated.backup {
            Some(backup) => {
                fields.insert("backup".into(), json!(backup.display().to_string()));
                deps.logger
                    .info("Work board: work.json moved into work.sqlite", Some(&fields));
            }
            None => deps.logger.warn(
                "Work board: work.json moved into work.sqlite but not renamed; the next start renames it",
                Some(&fields),
            ),
        }
    }
    let service = WorkService::new(store, deps.clone(), cx.clock.clone());
    let mirror = GitHubMirror::new(
        service.clone(),
        directory,
        DataContext::from_env(&ProcessEnv),
        Arc::new(ProcessGh::default()),
    );
    if owned {
        let _ = deps.mirror.set(mirror.clone());
    }
    Ok(Board {
        service,
        deps,
        mirror,
    })
}

/// How long a coordinator's brief waits for its agent to run.
const BRIEF_WAIT: std::time::Duration = std::time::Duration::from_secs(180);
/// How often it tries meanwhile.
const BRIEF_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// `bridge.work.coordinator.brief {connection_id, pane_id, text}`: the
/// first message of a folder's coordinator, as an agent message reaches a
/// session (its conversation's queue, its Claude mod, or typed once its
/// terminal is idle). Answered at once; tried until its agent runs.
fn coordinator_brief(cx: &FamilyContext, params: &Value) -> Result<Value, RpcError> {
    let field = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let (Some(connection_id), Some(pane_id), Some(text)) =
        (field("connection_id"), field("pane_id"), field("text"))
    else {
        return Err(RpcError::new(
            "a coordinator's brief needs a connection_id, a pane_id and a text",
        ));
    };
    if text.chars().count() > 20_000 {
        return Err(RpcError::new(
            "a coordinator's brief is at most 20000 characters",
        ));
    }
    let cx = cx.clone();
    tokio::spawn(async move {
        let args = json!({"connection_id": connection_id, "pane_id": pane_id, "text": text});
        let started = tokio::time::Instant::now();
        loop {
            match cx.reverse("voice.errand_prompt", args.clone()).await {
                Ok(_) => {
                    tracing::info!(pane = %pane_id, "folder coordinator briefed");
                    return;
                }
                Err(error) if started.elapsed() >= BRIEF_WAIT => {
                    tracing::warn!(pane = %pane_id, error = %error.message, "folder coordinator never got its brief");
                    return;
                }
                Err(_) => tokio::time::sleep(BRIEF_EVERY).await,
            }
        }
    });
    Ok(json!({"ok": true}))
}

fn params_of(value: &Value) -> Params {
    value.as_object().cloned().unwrap_or_default()
}

/// A board's error as the front answers it: the board's code, if any.
fn tool_error(error: WorkError) -> RpcError {
    match error.code {
        Some(code) => RpcError::with_code(error.message, code),
        None => RpcError::new(error.message),
    }
}

impl WorkFamily {
    fn running(&self) -> Option<Board> {
        self.running.lock().unwrap().clone()
    }

    /// The refusal of every call while the board's store cannot be served.
    fn refused(&self) -> Option<RpcError> {
        self.failed.lock().unwrap().as_ref().map(|reason| {
            RpcError::with_code(
                format!("the Work board is not served: {reason}"),
                "unavailable",
            )
        })
    }
}

impl CoreFamily for WorkFamily {
    fn name(&self) -> &'static str {
        FAMILY
    }

    fn call(&self, cx: &FamilyContext, call: IncomingCall) -> PeerFuture<Result<Value, RpcError>> {
        let running = self.running();
        let refused = self.refused();
        let cx = cx.clone();
        Box::pin(async move {
            if let Some(refused) = refused {
                return Err(refused);
            }
            let method = call.method.as_str();
            let params = &call.params;
            if let Some(op) = method.strip_prefix("internal.work.") {
                let Some(board) = running else {
                    return Err(RpcError::with_code(
                        "the work family is not served here",
                        "not_owner",
                    ));
                };
                board.deps.ensure_checkout().await;
                board.service.start();
                board.mirror.start_polling(MIRROR_POLL);
                return internal(&board, op, params).await;
            }
            // A page's call on an item's review: the review family's, on
            // the home, whatever the state of the review's connection.
            if method == "bridge.work.review" {
                return cx
                    .standalone
                    .call(
                        "internal.review.call",
                        json!({
                            "method": "work.browser",
                            "params": {
                                "method": params.get("method").cloned().unwrap_or(Value::Null),
                                "params": params.get("params").cloned().unwrap_or_else(|| json!({})),
                            },
                        }),
                        Default::default(),
                    )
                    .await;
            }
            // A folder's coordinator, just started: its brief, delivered
            // once its agent runs (it may still be starting).
            if method == "bridge.work.coordinator.brief" {
                return coordinator_brief(&cx, params);
            }
            // The board's GitHub mirror writes its settings and runs `gh`:
            // only where the board runs.
            if method.starts_with("bridge.work.mirror.") {
                let Some(board) = running else {
                    return Err(RpcError::new("the work family is not served here"));
                };
                board.mirror.start_polling(MIRROR_POLL);
                return board
                    .mirror
                    .rpc(method, &params_of(params))
                    .await
                    .map_err(|error| RpcError::new(error.message));
            }
            let board = browser_board(&cx, running).await?;
            roamgate_work::rpc::handle_work_rpc(&board.service, method, &params_of(params))
                .await
                // As Bun's `work-error` reply: the message alone.
                .map_err(|error| RpcError::new(error.message))
        })
    }

    /// `bridge.work.board` written as text from the store; the rest as
    /// [`CoreFamily::call`] answers.
    fn call_reply(
        &self,
        cx: &FamilyContext,
        call: IncomingCall,
    ) -> PeerFuture<Result<Reply, RpcError>> {
        if call.method != "bridge.work.board" {
            let answer = self.call(cx, call);
            return Box::pin(async move { answer.await.map(Reply::Value) });
        }
        let running = self.running();
        let refused = self.refused();
        let cx = cx.clone();
        Box::pin(async move {
            if let Some(refused) = refused {
                return Err(refused);
            }
            let board = browser_board(&cx, running).await?;
            board
                .service
                .board_text()
                .await
                .map(Reply::Text)
                .map_err(|error| RpcError::new(error.message))
        })
    }

    fn owned(&self, cx: &FamilyContext, owned: bool) {
        let mut running = self.running.lock().unwrap();
        if let Some(previous) = running.take() {
            previous.service.stop();
            previous.mirror.stop();
        }
        let mut failed = self.failed.lock().unwrap();
        *failed = None;
        if owned {
            // The store as the last owner left it (work.json moved in
            // first); the checks start with the first call.
            match board(cx, true) {
                Ok(board) => *running = Some(board),
                Err(error) => {
                    let mut fields = LogFields::new();
                    fields.insert(
                        "directory".into(),
                        json!(
                            work_directory(
                                &ProcessEnv,
                                &DataContext::from_env(&ProcessEnv).data_root()
                            )
                            .display()
                            .to_string()
                        ),
                    );
                    logger(cx).error(
                        &format!("Work board not served: {}", error.message),
                        Some(&fields),
                    );
                    *failed = Some(error.message);
                }
            }
        }
    }
}

/// The board a browser's call reads: the running one, or a shadow read's
/// one look.
async fn browser_board(cx: &FamilyContext, running: Option<Board>) -> Result<Board, RpcError> {
    match running {
        Some(board) => {
            board.deps.ensure_checkout().await;
            board.service.start();
            Ok(board)
        }
        None => {
            let once = board(cx, false).map_err(tool_error)?;
            once.deps.ensure_checkout().await;
            Ok(once)
        }
    }
}

/// The front's own calls. The tools are the board's own answers (an
/// agent's or the user's call, through Bun's socket or MCP server): they
/// count as served for the parity suite's proof, the notices do not.
async fn internal(board: &Board, op: &str, params: &Value) -> Result<Value, RpcError> {
    let service = &board.service;
    if op == "tool" || op == "user_tool" {
        roamgate_channel::core::note_served(&ProcessEnv, FAMILY, &format!("internal.work.{op}"));
    }
    match op {
        "ranger_list" => {
            let text = roamgate_work::tools::ranger_list(
                service,
                params.get("params").unwrap_or(&Value::Null),
            )
            .await
            .map_err(tool_error)?;
            Ok(json!({"text": text}))
        }
        "tool" => {
            let tool = params["tool"].as_str().unwrap_or_default();
            let caller = params["caller"].as_str().unwrap_or("Claude");
            let address = params["address"].as_str();
            let by = if params["by"] == "user" {
                By::User
            } else {
                By::Agent
            };
            // The subagent the call comes from, or the one spawned for it.
            let subagent = [("subagent", false), ("spawned", true)]
                .into_iter()
                .find_map(|(key, spawned)| {
                    params[key].as_str().filter(|id| !id.is_empty()).map(|id| {
                        roamgate_work::service::CallSubagent {
                            id: id.to_owned(),
                            spawned,
                        }
                    })
                });
            let text = roamgate_work::tools::work_tool(
                service,
                tool,
                params.get("params").unwrap_or(&Value::Null),
                caller,
                address,
                by,
                subagent,
            )
            .await
            .map_err(tool_error)?;
            Ok(json!({ "text": text }))
        }
        "user_tool" => {
            let tool = params["tool"].as_str().unwrap_or_default();
            let source = match params["source"].as_str() {
                Some(source) => source.to_owned(),
                None => roamgate_work::tools::voice_source(board.deps.cx.clock.now()),
            };
            let text = roamgate_work::tools::work_user_tool(
                service,
                tool,
                params.get("params").unwrap_or(&Value::Null),
                &source,
            )
            .await
            .map_err(tool_error)?;
            Ok(json!({ "text": text }))
        }
        "questions_seen" => {
            let item = params["item"].as_str().unwrap_or_default();
            let threads: Vec<ReviewThread> = params["threads"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|thread| ReviewThread::from_value(thread.clone()))
                .collect();
            service.questions_seen(item, &threads).map_err(tool_error)?;
            // A comment, an answer: the mirror shows the threads.
            board.mirror.changed(Some(item));
            Ok(json!({"ok": true}))
        }
        "owner_route" => {
            let item = params["item"].as_str().unwrap_or_default();
            Ok(match service.owner_route(item).await {
                Some(OwnerRoute::Pane {
                    connection_id,
                    pane_id,
                    note,
                }) => {
                    let mut route = json!({"connection_id": connection_id, "pane_id": pane_id});
                    if let Some(note) = note {
                        route["note"] = json!(note);
                    }
                    route
                }
                Some(OwnerRoute::Waiting(reason)) => json!({"waiting": reason}),
                None => Value::Null,
            })
        }
        "owner_pane" => {
            let item = params["item"].as_str().unwrap_or_default();
            let connection_id = params["connection_id"].as_str().unwrap_or_default();
            Ok(json!({"pane": service.owner_pane(item, connection_id).await}))
        }
        other => Err(RpcError::with_code(
            format!("unknown method internal.work.{other}"),
            "unknown_method",
        )),
    }
}
