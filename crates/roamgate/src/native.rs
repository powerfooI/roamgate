//! Browser-independent local conversations. Only the home front owns these
//! children. A chat id can never address a Herdr pane or a remote connection.
mod attachments;
mod direct;
mod process;
mod project;
mod settings;
mod stream;
mod tools;
mod workspaces;

use workspaces::Checkout;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use roamgate_base::clock::SharedClock;
use roamgate_base::paths::{DataContext, random_uuid};
use roamgate_base::private::read_private_file;
use roamgate_channel::protocol::RpcError;
use roamgate_conversation::behind::BehindWriter;
use roamgate_conversation::driver::ProtocolDriver;
use roamgate_conversation::session::{ConversationPrompt, ConversationSession, SessionOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, OnceCell, oneshot};

type Result<T> = std::result::Result<T, RpcError>;
#[derive(Default)]
struct Directory {
    chats: BTreeMap<String, Arc<Chat>>,
    worktrees: Vec<Checkout>,
}

type Driver = Arc<dyn ProtocolDriver>;
type Registry = indexmap::IndexMap<String, Driver>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Adapter {
    program: String,
    #[serde(default)]
    args: Vec<String>,
}

// Only the host can register an adapter. A browser sends its opaque key,
// never the program, arguments, environment or installation instructions.
fn drivers(data: &DataContext) -> Registry {
    let mut drivers = Registry::new();
    drivers.insert("codex".into(), roamgate_codex::codex_driver().protocol);
    drivers.insert(
        "claude".into(),
        roamgate_claude::conversation::claude_driver().protocol,
    );
    for (program, name, args) in [
        ("pi", "Pi", vec![]),
        ("opencode", "OpenCode", vec!["acp"]),
        ("kimi", "Kimi Code", vec!["acp"]),
        ("dsh", "DeepSeek Harness (dsh)", vec!["acp"]),
        ("gemini", "Gemini CLI", vec!["--acp"]),
    ] {
        drivers.insert(
            program.into(),
            Arc::new(direct::Direct {
                program: program.into(),
                name: name.into(),
                args: args.into_iter().map(String::from).collect(),
            }),
        );
    }
    drivers.insert("agy".into(), roamgate_agy::agy_driver().protocol);
    drivers.insert("maki".into(), roamgate_maki::maki_driver().protocol);
    let path = data.data_root().join("local-acp.json");
    if data.assert_safe_data_path(&path).is_ok()
        && let Ok(Some(bytes)) = read_private_file(&path, 64 * 1024, "Local ACP configuration")
        && let Ok(entries) = serde_json::from_slice::<BTreeMap<String, Adapter>>(&bytes)
    {
        for (name, adapter) in entries {
            if !Path::new(&adapter.program).is_absolute() || name.trim().is_empty() {
                continue;
            }
            use sha2::{Digest, Sha256};
            let key = json!([name, adapter.program, adapter.args]).to_string();
            let id = format!("acp-{:x}", Sha256::digest(key));
            drivers.insert(
                id,
                Arc::new(direct::Direct {
                    name: format!("{name} (custom ACP)"),
                    program: adapter.program,
                    args: adapter.args,
                }),
            );
        }
    }
    drivers
}

fn field<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| RpcError::new(format!("Missing {key}")))
}

async fn project(cwd: &str) -> Result<String> {
    if Path::new(cwd).is_absolute()
        && let Ok(path) = tokio::fs::canonicalize(cwd).await
        && tokio::fs::metadata(&path).await.is_ok_and(|s| s.is_dir())
        && let Some(path) = path.to_str()
    {
        return Ok(path.to_owned());
    }
    Err(RpcError::new(
        "Choose an existing absolute project directory on this server",
    ))
}

#[derive(Serialize, Deserialize)]
struct Record {
    id: String,
    agent: String,
    cwd: String,
    session_id: String,
    #[serde(default)]
    created: i64,
    updated: i64,
    messages: Vec<Value>,
    #[serde(default)]
    settings: settings::Settings,
    #[serde(skip)]
    detail_bytes: usize,
    archived: bool,
    running: bool,
    // Keep already accepted history readable even with very verbose agents.
    #[serde(skip)]
    output_bytes: usize,
    #[serde(skip)]
    truncated: bool,
}

const MAX_HISTORY: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 1024 * 1024;

struct Pending {
    card: Value,
    answer: oneshot::Sender<Value>,
}

struct View {
    epoch: String,
    revision: tokio::sync::watch::Sender<u64>,
    record: Mutex<Record>,
    prompts: Mutex<BTreeMap<String, Pending>>,
    writer: Arc<BehindWriter>,
    clock: SharedClock,
}

impl View {
    fn changed(&self) {
        self.revision.send_modify(|version| *version += 1);
    }

    fn save(self: &Arc<Self>) {
        let view = self.clone();
        self.writer.write(Box::new(move || {
            serde_json::to_string(&*view.record.lock().unwrap()).unwrap()
        }));
    }

    fn event(self: &Arc<Self>, event: Value) {
        let mut record = self.record.lock().unwrap();
        let kind = event["type"].as_str().unwrap_or_default();
        let text = event["text"].as_str().unwrap_or_default();
        // JSON-escaped text plus block keys still fits the private file limit.
        // A result or exit must always release the turn, even at the limit.
        if matches!(
            kind,
            "delta" | "block_stop" | "tool_use" | "notice" | "result"
        ) {
            let bytes = text.len()
                + ["name", "message_id", "tool_use_id"]
                    .iter()
                    .filter_map(|key| event[*key].as_str())
                    .map(str::len)
                    .sum::<usize>()
                + 128;
            record.output_bytes = record.output_bytes.saturating_add(bytes);
            if record.output_bytes > MAX_OUTPUT {
                if !record.truncated {
                    record.truncated = true;
                    record.messages.push(json!({"role":"notice","text":"Output limit reached. Further output for this turn is hidden."}));
                    self.changed();
                }
                if kind != "result" {
                    return;
                }
            }
        }
        let running = record.running;
        let truncated = record.truncated;
        let Record {
            messages,
            detail_bytes,
            ..
        } = &mut *record;
        let mut save = true;
        match kind {
            "delta" | "block_stop" if !text.is_empty() => {
                let key = json!([event["message_id"], event["index"]]);
                let previous = messages
                    .iter_mut()
                    .rev()
                    .take_while(|m| m["role"] != "user")
                    .find(|m| m["key"] == key);
                save = event["type"] == "block_stop";
                if let Some(message) = previous {
                    if save {
                        message["text"] = json!(text);
                    } else if let Value::String(value) = &mut message["text"] {
                        value.push_str(text);
                    }
                } else {
                    messages.push(json!({"role":"assistant","key":key,"text":text}));
                }
            }
            "tool_use" | "tool_result" => {
                tools::update(messages, detail_bytes, &event, self.clock.now())
            }
            "notice" => messages.push(json!({"role":"notice","text":text})),
            "result" => {
                tools::close(messages, event["interrupted"] == true, self.clock.now());
                if event["interrupted"] == true {
                    messages.push(json!({"role":"notice","text":"Interrupted"}));
                } else if !truncated
                    && (event["is_error"] == true
                        || (!text.is_empty()
                            && !messages
                                .iter()
                                .rev()
                                .take_while(|m| m["role"] != "user")
                                .any(|m| m["role"] == "assistant")))
                {
                    let role = if event["is_error"] == true {
                        "notice"
                    } else {
                        "assistant"
                    };
                    messages.push(json!({"role":role,"text":text}));
                }
                record.running = false;
            }
            "status" if event["status"] == "stopped" && running => {
                tools::close(messages, true, self.clock.now());
                messages.push(
                    json!({"role":"notice","text":"Agent stopped before completing the turn."}),
                );
                record.running = false;
            }
            "status" => {
                self.changed();
                return;
            }
            _ => return,
        }
        record.updated = self.clock.now();
        self.changed();
        drop(record);
        if save {
            self.save();
        }
    }

    async fn ask(self: Arc<Self>, prompt: ConversationPrompt) -> Option<Value> {
        let id = random_uuid();
        let (answer, rx) = oneshot::channel();
        let now = self.clock.now();
        let card = json!({"id":id,"tool":prompt.tool,"input":prompt.input,"questions":prompt.questions,
            "createdAt":roamgate_base::log::iso_millis(now),
            "expiresAt":(prompt.timeout_ms>0).then(||roamgate_base::log::iso_millis(now + prompt.timeout_ms as i64))});
        self.prompts
            .lock()
            .unwrap()
            .insert(id.clone(), Pending { card, answer });
        self.changed();
        let result = tokio::select! {
            biased;
            _ = prompt.signal.cancelled() => None,
            _ = roamgate_conversation::time::sleep_ms(&*self.clock, prompt.timeout_ms), if prompt.timeout_ms > 0 => None,
            value = rx => value.ok(),
        };
        self.prompts.lock().unwrap().remove(&id);
        self.changed();
        result
    }

    fn answer(&self, args: &Value) -> Result<()> {
        let id = field(args, "prompt_id")?;
        let mut prompts = self.prompts.lock().unwrap();
        let stale = || RpcError::new("This request has ended");
        let question = prompts.get(id).ok_or_else(stale)?.card["questions"].is_array();
        let answer = &args["answer"];
        if !(answer == "deny"
            || answer == "dismiss"
            || (!question && answer == "allow")
            || (question
                && answer["answers"]
                    .as_object()
                    .is_some_and(|a| !a.is_empty() && a.values().all(Value::is_string))))
        {
            return Err(RpcError::new("Invalid answer"));
        }
        prompts
            .remove(id)
            .unwrap()
            .answer
            .send(answer.clone())
            .map_err(|_| stale())
    }
}

struct Chat {
    label: String,
    inline_images: bool,
    view: Arc<View>,
    session: ConversationSession,
    action: AsyncMutex<()>,
}

impl Chat {
    fn new(mut record: Record, data: &DataContext, clock: SharedClock, driver: Driver) -> Self {
        let label = driver.display_name().to_owned();
        if record.running {
            tools::close(&mut record.messages, true, record.updated);
            record.messages.push(json!({"role":"notice","text":"Server restarted. Check the project before continuing."}));
            record.running = false;
        }
        let path = data
            .data_root()
            .join("local-chats")
            .join(format!("{}.json", record.id));
        let view = Arc::new(View {
            epoch: random_uuid(),
            revision: tokio::sync::watch::Sender::new(1),
            record: Mutex::new(record),
            prompts: Mutex::default(),
            clock: clock.clone(),
            writer: BehindWriter::new(path, data.clone()),
        });
        let inline_images = driver.capabilities()["images"] == "base64";
        let images = view.clone();
        let files = data.clone();
        let events = view.clone();
        let asks = view.clone();
        let r = view.record.lock().unwrap();
        let mut options = SessionOptions::new(
            "",
            &r.session_id,
            &r.cwd,
            Arc::new(process::Local(driver.clone())),
            Arc::new(move |event| events.event(Value::Object(event))),
            Arc::new(move |prompt| {
                let view = asks.clone();
                Box::pin(async move { Ok(view.ask(prompt).await) })
            }),
            Arc::new(move |path| {
                Box::pin(attachments::driver_image(
                    images.clone(),
                    files.clone(),
                    path,
                ))
            }),
            clock,
            driver,
        );
        drop(r);
        let ids = view.clone();
        options.on_session_id = Some(Arc::new(move |id, _| {
            ids.record.lock().unwrap().session_id = id.to_owned();
            ids.save();
        }));
        Self {
            label,
            inline_images,
            view,
            session: ConversationSession::new(options),
            action: AsyncMutex::new(()),
        }
    }

    fn summary(&self) -> Value {
        let status = self.session.state();
        let r = self.view.record.lock().unwrap();
        json!({"id":r.id, "agent":r.agent, "label":self.label, "cwd":r.cwd, "updated":r.updated, "created":r.created, "status":status["status"],
            "title":r.messages.first().and_then(|m| m["text"].as_str().filter(|s| !s.is_empty())
                .or_else(|| m["attachments"][0]["name"].as_str())).map(|v| v.chars().take(60).collect::<String>())})
    }

    fn state(&self, args: &Value) -> Value {
        let rev = *self.view.revision.borrow();
        let mut value = self.summary();
        let stamp = format!(
            "{}-{rev}-{}",
            self.view.epoch,
            value["status"].as_str().unwrap_or_default()
        );
        if args["revision"] == stamp {
            return json!({"unchanged":true});
        }
        value["revision"] = json!(stamp);
        let since = args["revision"]
            .as_str()
            .filter(|id| id.starts_with(&self.view.epoch))
            .and_then(|_| args["since"].as_u64());
        let prompts = self.view.prompts.lock().unwrap();
        value["prompts"] = Value::Array(prompts.values().map(|p| p.card.clone()).collect());
        drop(prompts);
        let r = self.view.record.lock().unwrap();
        if settings::supported(&r.agent) {
            value["settings"] = json!(r.settings);
        }
        // Re-send the current turn (earlier blocks can still be corrected).
        let start = r
            .messages
            .iter()
            .rposition(|m| m["role"] == "user")
            .unwrap_or(0);
        let from = since.unwrap_or_default().min(start as u64) as usize;
        value["from"] = json!(from);
        value["messages"] = json!(&r.messages[from..]);
        value
    }

    async fn send(
        &self,
        mut args: Value,
        data: &DataContext,
        pending: &Arc<attachments::Pending>,
    ) -> Result<()> {
        let files = if args.get("attachments").is_some() {
            let body = pending.receive(&args, true)?;
            let input = args["attachments"].take();
            tokio::task::spawn_blocking(move || attachments::decode(input, body))
                .await
                .map_err(|e| RpcError::new(e.to_string()))??
        } else {
            vec![]
        };
        let id = field(&args, "message_id")?;
        let text = if files.is_empty() {
            field(&args, "text")?.trim()
        } else {
            args["text"]
                .as_str()
                .ok_or_else(|| RpcError::new("Missing text"))?
                .trim()
        };
        if id.len() > 128 || text.len() > 128 * 1024 {
            return Err(RpcError::new("Message too long"));
        }
        let cwd = {
            let r = self.view.record.lock().unwrap();
            if let Some(m) = r
                .messages
                .iter()
                .find(|m| m["role"] == "user" && m["id"] == id)
            {
                return if m["text"] == text && attachments::same(m, &files) {
                    Ok(())
                } else {
                    Err(RpcError::new("Message id already used"))
                };
            }
            if serde_json::to_vec(&r.messages).unwrap().len() > MAX_HISTORY {
                return Err(RpcError::new(
                    "Chat history is full. Start another local chat to continue.",
                ));
            }
            r.cwd.clone()
        };
        if self.session.busy() {
            return Err(RpcError::new(
                "Wait for the current turn or interrupt it first",
            ));
        }
        if project(&cwd).await? != cwd {
            return Err(RpcError::new("Project directory changed"));
        }
        let child = self.start_agent().await?;
        self.apply_settings(&child).await?;
        let mut message = json!({"role":"user","text":text,"id":id});
        let (prompt, images) = if files.is_empty() {
            (text.to_owned(), vec![])
        } else {
            let data = data.clone();
            let inline = self.inline_images;
            let prompt = text.to_owned();
            let delivery = tokio::task::spawn_blocking(move || {
                attachments::store(&data, prompt, files, inline)
            })
            .await
            .map_err(|e| RpcError::new(e.to_string()))??;
            message["attachments"] = json!(delivery.metadata);
            (delivery.text, delivery.images)
        };
        {
            let mut r = self.view.record.lock().unwrap();
            r.messages.push(message);
            r.updated = self.view.clock.now();
            r.running = true;
            r.output_bytes = 0;
            r.detail_bytes = 0;
            r.truncated = false;
            self.view.changed();
        }
        self.view.save();
        if let Err(error) = self
            .session
            .send_on(&child, &prompt, images, id.into())
            .await
        {
            self.view
                .event(json!({"type":"result","text":error,"is_error":true}));
            return Err(RpcError::new(error));
        }
        Ok(())
    }
}

pub(crate) struct Chats {
    drivers: Registry,
    data: DataContext,
    clock: SharedClock,
    directory: OnceCell<AsyncMutex<Directory>>,
    creation: AsyncMutex<()>,
    uploads: Arc<attachments::Pending>,
}

impl Chats {
    pub fn new(data: DataContext, clock: SharedClock) -> Self {
        Self {
            drivers: drivers(&data),
            data,
            clock,
            directory: OnceCell::new(),
            creation: AsyncMutex::new(()),
            uploads: Arc::default(),
        }
    }

    async fn load(&self) -> Result<AsyncMutex<Directory>> {
        let mut worktrees = workspaces::load(&self.data).await?;
        let mut chats = BTreeMap::new();
        let path = self.data.data_root().join("local-chats");
        let mut files = match tokio::fs::read_dir(path).await {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(AsyncMutex::new(Directory { chats, worktrees }));
            }
            Err(e) => return Err(RpcError::new(e.to_string())),
        };
        while let Some(entry) = files
            .next_entry()
            .await
            .map_err(|e| RpcError::new(e.to_string()))?
        {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && self.data.assert_safe_data_path(&path).is_ok()
                && let Ok(Ok(Some(bytes))) = tokio::task::spawn_blocking({
                    let path = path.clone();
                    move || read_private_file(&path, 16 * 1024 * 1024, "Local chat")
                })
                .await
                && let Ok(r) = serde_json::from_slice::<Record>(&bytes)
                && !r.archived
                && path.file_stem() == Some(std::ffi::OsStr::new(&r.id))
            {
                let id = r.id.clone();
                if let Some(driver) = self.drivers.get(&r.agent) {
                    let chat = Chat::new(r, &self.data, self.clock.clone(), driver.clone());
                    chats.insert(id, Arc::new(chat));
                }
            }
        }
        // Import folders from the original flat chat list exactly once.
        let previous = worktrees.len();
        for chat in chats.values() {
            let r = chat.view.record.lock().unwrap();
            if !worktrees.iter().any(|c| c.cwd == r.cwd) {
                worktrees.push(Checkout::root(&r.cwd, &r.agent));
            }
        }
        if worktrees.len() != previous {
            workspaces::save(&self.data, &worktrees).await?;
        }
        Ok(AsyncMutex::new(Directory { chats, worktrees }))
    }

    pub async fn call(&self, args: Value) -> Result<Value> {
        let op = field(&args, "op")?;
        if op == "folders" {
            let local = project::local();
            let info = roamgate_workspace::path::inspect_workspace_path(
                args.get("cwd"),
                &local,
                cfg!(windows),
                true,
            )
            .await
            .map_err(|e| RpcError::new(e.message))?;
            let parent = Path::new(&info.path).parent().and_then(Path::to_str);
            return Ok(
                json!({"path":info.path,"error":info.error,"directories":info.directories,"parent":parent}),
            );
        }
        let directory = self.directory.get_or_try_init(|| self.load()).await?;
        if op == "list" {
            let state = directory.lock().await;
            let mut chats: Vec<_> = state.chats.values().map(|c| c.summary()).collect();
            chats.sort_by_key(|c| c["created"].as_i64());
            let agents: Vec<_> = self
                .drivers
                .iter()
                .map(|(id, driver)| json!({"id":id,"label":driver.display_name()}))
                .collect();
            return Ok(json!({"chats":chats,"agents":agents,"worktrees":state.worktrees}));
        }
        if matches!(op, "create" | "create_tab" | "create_worktree") {
            // Serialize registry changes, leaving reads, agent replies and
            // interrupts available while Git populates a checkout.
            let _creation = self.creation.lock().await;
            let agent = field(&args, "agent")?;
            let driver = self
                .drivers
                .get(agent)
                .ok_or_else(|| RpcError::new("Unsupported local agent"))?;
            let session_id = driver.new_session_id();
            let mut trees = directory.lock().await.worktrees.clone();
            let checkout = if op == "create_worktree" {
                workspaces::create(&trees, &args, agent).await?
            } else {
                let cwd = project(field(&args, "cwd")?).await?;
                match trees.iter().find(|t| t.cwd == cwd) {
                    Some(tree) => tree.clone(),
                    None if op == "create_tab" => return Err(RpcError::new("Unknown worktree")),
                    None => Checkout::root(&cwd, agent),
                }
            };
            let cwd = checkout.cwd.clone();
            if op == "create_worktree" || !trees.iter().any(|c| c.cwd == cwd) {
                trees.retain(|t| t.cwd != cwd);
                trees.push(checkout.clone());
                workspaces::save(&self.data, &trees).await?;
                directory.lock().await.worktrees = trees;
            }
            let now = self.clock.now();
            let created = directory
                .lock()
                .await
                .chats
                .values()
                .map(|chat| chat.view.record.lock().unwrap().created.saturating_add(1))
                .max()
                .unwrap_or(now)
                .max(now);
            let id = random_uuid();
            let record = Record {
                id: id.clone(),
                agent: agent.to_owned(),
                cwd,
                session_id,
                created,
                updated: now,
                messages: vec![],
                archived: false,
                running: false,
                output_bytes: 0,
                settings: Default::default(),
                detail_bytes: 0,
                truncated: false,
            };
            let bytes = serde_json::to_vec(&record).unwrap();
            let chat = Arc::new(Chat::new(
                record,
                &self.data,
                self.clock.clone(),
                driver.clone(),
            ));
            self.data
                .replace_data_file_async(chat.view.writer.path(), bytes, 0o600)
                .await
                .map_err(|err| RpcError::new(format!("Unable to create local chat: {err}")))?;
            let mut reply = chat.state(&Value::Null);
            reply["checkout"] = json!(checkout);
            directory.lock().await.chats.insert(id, chat);
            return Ok(reply);
        }
        let id = field(&args, "id")?;
        let chat = directory
            .lock()
            .await
            .chats
            .get(id)
            .cloned()
            .ok_or_else(|| RpcError::new("Unknown local chat"))?;
        if matches!(op, "files" | "preview" | "changes" | "diff") {
            let root = chat.view.record.lock().unwrap().cwd.clone();
            return project::inspect(root, id, op, &args).await;
        }
        if op == "state" {
            return Ok(chat.state(&args));
        }
        if op == "attachment" {
            let image = attachments::image(
                chat.view.clone(),
                self.data.clone(),
                field(&args, "attachment_id")?.to_owned(),
            )
            .await
            .map_err(RpcError::new)?;
            return Ok(json!({"mime":image.media_type,"data":image.data}));
        }
        let _action = chat.action.lock().await;
        if chat.view.record.lock().unwrap().archived {
            return Err(RpcError::new("Chat archived"));
        }
        match op {
            "options" | "configure" => return chat.options(op, &args).await,
            "attachment_chunk" => {
                self.uploads.receive(&args, false)?;
            }
            "send" => chat.send(args, &self.data, &self.uploads).await?,
            "interrupt" => {
                chat.session.interrupt().await.map_err(RpcError::new)?;
            }
            "answer" => chat.view.answer(&args)?,
            "archive" => {
                if chat.session.busy() {
                    return Err(RpcError::new("Interrupt this chat before archiving"));
                }
                chat.session.stop().await;
                chat.session.dispose(false);
                chat.view.record.lock().unwrap().archived = true;
                chat.view.save();
                chat.view.writer.flush().await;
                directory.lock().await.chats.remove(id);
                return Ok(json!({"archived":true}));
            }
            _ => return Err(RpcError::new("Unknown local chat operation")),
        }
        Ok(json!({"ok":true}))
    }

    pub async fn shutdown(&self) {
        let Some(chats) = self.directory.get() else {
            return;
        };
        let chats = std::mem::take(&mut chats.lock().await.chats);
        futures_util::future::join_all(chats.into_values().map(|chat| async move {
            chat.session.dispose(false);
            chat.view.save();
            chat.view.writer.flush().await;
        }))
        .await;
    }
}

#[cfg(test)]
mod tests;
