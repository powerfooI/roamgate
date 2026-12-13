//! A real `maki acp` behind the conversation service, its provider a fake
//! Anthropic endpoint this test serves: a subagent the turn starts is
//! followed in its own view, takes a message, reads its state and stops;
//! a provider's usage-limit refusal is said in the chat and kept for the
//! usage limit resumer; and a switch to Claude with that subagent running
//! hands its transcript over and asks Claude to relaunch it.
//!
//! Skipped unless `ROAMGATE_MAKI_BIN` names a maki binary with task
//! control (maki 0.7.4 or later). Each test gives maki a home of its own
//! (HOME and the XDG directories), so it never reads the user's maki
//! configuration, sessions or keys.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roamgate_agents::files::{AgentEnv, LocalSessionFiles};
use roamgate_agents::handlers::AgentSessionHandlers;
use roamgate_agents::resolver::{HerdrCall, ResolverContext};
use roamgate_agy::agy_driver;
use roamgate_base::clock::SystemClock;
use roamgate_base::paths::DataContext;
use roamgate_claude::conversation::claude_driver;
use roamgate_conversation::continuity::default_continuity_dir;
use roamgate_conversation::driver::{BoxFuture, Drivers, HeadlessProcess};
use roamgate_conversation::headless::{HeadlessSpawnOptions, SpawnHeadless};
use roamgate_conversation::images::ConversationImage;
use roamgate_conversation::lease::{LeaseOptions, LeaseStore};
use roamgate_conversation::rpc::handle_agent_chat_rpc;
use roamgate_conversation::service::{ConversationService, HolderSideInput, ServiceOptions};
use roamgate_conversation::shared::Obj;
use roamgate_conversation::testing::{FakeClaude, FakeHerdr, FakeHerdrOptions};
use roamgate_maki::maki_driver;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;

const PANE: &str = "w1:p1";
/// The id the test's provider gives the `task` call, which names the
/// subagent.
const TASK_ID: &str = "toolu_task_1";
const SUB_MARK: &str = "SUBAGENT-WORK";
const WAIT: Duration = Duration::from_secs(60);

fn maki_bin() -> Option<PathBuf> {
    let bin = std::env::var_os("ROAMGATE_MAKI_BIN")?;
    let bin = PathBuf::from(bin);
    if bin.is_file() {
        Some(bin)
    } else {
        eprintln!("ROAMGATE_MAKI_BIN={} is not a file", bin.display());
        None
    }
}

// ------------------------------------------------------- the provider

/// What the fake Anthropic endpoint answers and what it was asked.
#[derive(Default)]
struct Provider {
    /// The usage-limit refusal, with its reset (unix seconds), instead of
    /// any answer.
    limited: Mutex<Option<i64>>,
    /// Lets the held subagent request finish.
    release: Notify,
    released: Mutex<bool>,
    /// Each request: (subagent's, first user text, last user text).
    requests: Mutex<Vec<(bool, String, String)>>,
}

impl Provider {
    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.release.notify_waiters();
    }

    fn subagent_requests(&self) -> usize {
        self.requests.lock().unwrap().iter().filter(|r| r.0).count()
    }
}

fn text_of(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|part| match part["type"].as_str() {
                Some("text") => part["text"].as_str().unwrap_or("").to_owned(),
                Some("tool_result") => "TOOL_RESULT".to_owned(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

/// A streamed assistant message: its events, the blocks' text or tool
/// calls.
fn message(blocks: &[Value], stop: &str) -> Vec<Value> {
    let mut events = vec![json!({"type": "message_start", "message": {
        "id": "msg_fake", "type": "message", "role": "assistant", "model": "claude-fake",
        "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 5, "output_tokens": 1}}})];
    for (index, block) in blocks.iter().enumerate() {
        if block["type"] == "text" {
            events.push(json!({"type": "content_block_start", "index": index,
                "content_block": {"type": "text", "text": ""}}));
            events.push(json!({"type": "content_block_delta", "index": index,
                "delta": {"type": "text_delta", "text": block["text"]}}));
        } else {
            events.push(json!({"type": "content_block_start", "index": index,
                "content_block": {"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}}}));
            events.push(json!({"type": "content_block_delta", "index": index,
                "delta": {"type": "input_json_delta", "partial_json": block["input"].to_string()}}));
        }
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.push(json!({"type": "message_delta",
        "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": {"output_tokens": 3}}));
    events.push(json!({"type": "message_stop"}));
    events
}

async fn read_request(stream: &mut TcpStream) -> Option<Value> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    serde_json::from_slice(&buf[head_end..head_end + length]).ok()
}

async fn answer(provider: Arc<Provider>, mut stream: TcpStream) {
    let Some(body) = read_request(&mut stream).await else {
        return;
    };
    let messages = body["messages"].as_array().cloned().unwrap_or_default();
    let first = messages.first().map(text_of).unwrap_or_default();
    let last = messages.last().map(text_of).unwrap_or_default();
    let subagent = first.contains(SUB_MARK);
    provider
        .requests
        .lock()
        .unwrap()
        .push((subagent, first.clone(), last.clone()));

    let limited = *provider.limited.lock().unwrap();
    if let Some(reset) = limited {
        // The proxy's refusal at a subscription's usage limit.
        let body = json!({"type": "error", "error": {"type": "rate_limit_error",
            "message": "The usage limit has been reached"}})
        .to_string();
        let head = format!(
            "HTTP/1.1 429 Too Many Requests\r\ncontent-type: application/json\r\n\
             x-should-retry: false\r\nanthropic-ratelimit-unified-status: rejected\r\n\
             anthropic-ratelimit-unified-reset: {reset}\r\n\
             anthropic-ratelimit-unified-representative-claim: five_hour\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body.as_bytes()).await;
        return;
    }

    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
    let _ = stream.write_all(head.as_bytes()).await;
    // Asked in the prompt: a `task` in the background, and a parent that
    // keeps working after starting it.
    let asked = messages
        .iter()
        .filter(|message| message["role"] == "user")
        .map(text_of)
        .collect::<Vec<_>>()
        .join("\n");
    if subagent {
        // The subagent starts answering, then runs until released.
        let events = message(
            &[json!({"type": "text", "text": format!("Subagent working on: {last}. ")})],
            "end_turn",
        );
        held(&provider, &mut stream, &events).await;
        return;
    }
    let events = if last.contains("TOOL_RESULT") {
        let events = message(
            &[json!({"type": "text", "text": "Started the subagent."})],
            "end_turn",
        );
        if asked.contains("keep working") {
            held(&provider, &mut stream, &events).await;
            return;
        }
        events
    } else if last.contains("spawn") {
        message(
            &[
                json!({"type": "tool_use", "id": TASK_ID, "name": "task", "input": {
                    "description": "Long job",
                    "prompt": format!("{SUB_MARK}: take your time"),
                    "background": last.contains("in the background"),
                }}),
            ],
            "tool_use",
        )
    } else {
        message(
            &[json!({"type": "text", "text": format!("ok: {last}")})],
            "end_turn",
        )
    };
    let _ = stream.write_all(sse(&events).as_bytes()).await;
}

/// Streams the start of a message, and the rest once released.
async fn held(provider: &Provider, stream: &mut TcpStream, events: &[Value]) {
    let _ = stream.write_all(sse(&events[..3]).as_bytes()).await;
    let _ = stream.flush().await;
    loop {
        let woken = provider.release.notified();
        if *provider.released.lock().unwrap() {
            break;
        }
        if tokio::time::timeout(Duration::from_secs(120), woken)
            .await
            .is_err()
        {
            break;
        }
    }
    let _ = stream.write_all(sse(&events[3..]).as_bytes()).await;
}

async fn serve(provider: Arc<Provider>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer(provider.clone(), stream));
        }
    });
    base
}

// ------------------------------------------------------ maki, for real

/// A `maki acp` child: its stdout lines, its stdin, its exit.
struct MakiProcess {
    lines: tokio::sync::Mutex<mpsc::UnboundedReceiver<String>>,
    stdin: Mutex<Option<ChildStdin>>,
    child: Arc<Mutex<Child>>,
    exit: watch::Receiver<Option<i32>>,
    /// What Roamgate wrote it and what it said, for a failing test.
    log: Arc<Mutex<Vec<String>>>,
}

impl MakiProcess {
    fn start(bin: &Path, home: &Path, cwd: &Path, base_url: &str) -> Arc<Self> {
        let mut child = Command::new(bin)
            .arg("acp")
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("ANTHROPIC_API_KEY", "sk-test-dummy")
            .env("ANTHROPIC_BASE_URL", base_url)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("maki starts");
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take();
        let log = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let log = log.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    log.lock().unwrap().push(format!("<< {line}"));
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        let child = Arc::new(Mutex::new(child));
        let (exit_tx, exit) = watch::channel(None);
        {
            let child = child.clone();
            std::thread::spawn(move || {
                loop {
                    if let Ok(Some(status)) = child.lock().unwrap().try_wait() {
                        exit_tx.send_replace(Some(status.code().unwrap_or(-1)));
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        }
        Arc::new(Self {
            lines: tokio::sync::Mutex::new(rx),
            stdin: Mutex::new(stdin),
            child,
            exit,
            log,
        })
    }
}

impl HeadlessProcess for MakiProcess {
    fn next_line(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move { self.lines.lock().await.recv().await })
    }

    fn write(&self, line: &str) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!(">> {}", line.trim_end()));
        let mut stdin = self.stdin.lock().unwrap();
        let Some(stdin) = stdin.as_mut() else {
            return Err("maki's stdin is closed".into());
        };
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| {
                if line.ends_with('\n') {
                    Ok(())
                } else {
                    stdin.write_all(b"\n")
                }
            })
            .and_then(|()| stdin.flush())
            .map_err(|error| error.to_string())
    }

    fn end(&self) {
        self.stdin.lock().unwrap().take();
    }

    fn kill(&self) {
        let _ = self.child.lock().unwrap().kill();
    }

    fn exited(&self) -> BoxFuture<'_, i32> {
        let mut exit = self.exit.clone();
        Box::pin(async move {
            loop {
                if let Some(code) = *exit.borrow_and_update() {
                    return code;
                }
                if exit.changed().await.is_err() {
                    return -1;
                }
            }
        })
    }

    fn pid(&self) -> Option<u32> {
        Some(self.child.lock().unwrap().id())
    }
}

impl Drop for MakiProcess {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

/// Claude, faked: it answers each prompt with "Claude ack: <first line>".
fn claude_answers(message: &Obj, fake: &FakeClaude) {
    match message.get("type").and_then(Value::as_str) {
        Some("user") => {
            let text = text_of(&message["message"]);
            fake.push(json!({"type": "user", "isReplay": true,
                "uuid": message.get("uuid"), "message": message["message"]}));
            let reply = format!("Claude ack: {}", text.lines().next().unwrap_or("ok"));
            fake.push(json!({"type": "assistant", "message": {"id": "c-msg-1",
                "model": "claude-opus", "content": [{"type": "text", "text": reply}]}}));
            fake.push(json!({"type": "result", "subtype": "success", "is_error": false,
                "result": reply}));
        }
        Some("control_request") => fake.push(json!({"type": "control_response",
            "response": {"subtype": "success", "request_id": message.get("request_id"), "response": {}}})),
        _ => {}
    }
}

/// Starts the agent the pane's lease names: maki for real, Claude faked.
struct Spawner {
    bin: PathBuf,
    home: PathBuf,
    cwd: PathBuf,
    base_url: String,
    leases: Mutex<Option<LeaseStore>>,
    makis: Mutex<Vec<Arc<MakiProcess>>>,
    claudes: Mutex<Vec<Arc<FakeClaude>>>,
}

impl SpawnHeadless for Spawner {
    fn spawn(
        &self,
        options: HeadlessSpawnOptions,
    ) -> BoxFuture<'_, Result<Option<Arc<dyn HeadlessProcess>>, String>> {
        Box::pin(async move {
            if options.attach_only {
                return Ok(None);
            }
            let agent = self
                .leases
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|leases| leases.get(&options.pane_id))
                .and_then(|lease| {
                    lease
                        .get("agent")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            if agent == "claude" {
                let fake = FakeClaude::new(None, true, Some(Box::new(claude_answers)));
                self.claudes.lock().unwrap().push(fake.clone());
                return Ok(Some(fake as Arc<dyn HeadlessProcess>));
            }
            let maki = MakiProcess::start(&self.bin, &self.home, &self.cwd, &self.base_url);
            self.makis.lock().unwrap().push(maki.clone());
            Ok(Some(maki as Arc<dyn HeadlessProcess>))
        })
    }
}

/// Herdr's `agent.get` for the pane: maki, its session the lease's, in
/// the test's maki home.
struct MakiAgent {
    leases: LeaseStore,
    home: PathBuf,
    cwd: PathBuf,
}

impl HerdrCall for MakiAgent {
    fn call(
        &self,
        method: &str,
        _params: Value,
        _timeout_ms: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + '_>>
    {
        let session = self
            .leases
            .get(PANE)
            .and_then(|lease| {
                lease
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let path = self
            .home
            .join(".local/state/maki/sessions")
            .join(format!("{session}.jsonl"));
        let answer = if method == "agent.get" {
            Ok(
                json!({"agent": {"agent": "maki", "workspace_id": "w1", "tab_id": "t1",
                "cwd": self.cwd, "agent_session": {"source": "herdr:maki", "agent": "maki",
                    "kind": "path", "value": path}}}),
            )
        } else {
            Err(format!("{method} is not faked"))
        };
        Box::pin(async move { answer })
    }
}

// ----------------------------------------------------------- the setup

/// Handover files the switch wrote: (agent, path, text).
type Written = Arc<Mutex<Vec<(String, String, String)>>>;

struct Env {
    _root: tempfile::TempDir,
    service: ConversationService,
    leases: LeaseStore,
    spawner: Arc<Spawner>,
    provider: Arc<Provider>,
    sent: Arc<Mutex<Vec<Obj>>>,
    written: Written,
    holder: CancellationToken,
}

impl Drop for Env {
    fn drop(&mut self) {
        self.provider.release();
        self.holder.cancel();
        self.service.dispose();
        for maki in self.spawner.makis.lock().unwrap().iter() {
            maki.kill();
        }
    }
}

async fn setup(bin: PathBuf) -> Env {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let cwd = root.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&cwd).unwrap();
    let provider = Arc::new(Provider::default());
    let base_url = serve(provider.clone()).await;
    let spawner = Arc::new(Spawner {
        bin,
        home: home.clone(),
        cwd: cwd.clone(),
        base_url,
        leases: Mutex::new(None),
        makis: Mutex::default(),
        claudes: Mutex::default(),
    });
    let data = DataContext::new(
        root.path().join("data"),
        roamgate_base::paths::Platform::current(),
        None,
    );
    let leases = LeaseStore::new(LeaseOptions {
        connection_id: "local".into(),
        file: None,
        clock: Arc::new(SystemClock),
        data: Some(data.clone()),
    });
    *spawner.leases.lock().unwrap() = Some(leases.clone());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let herdr = FakeHerdr::new(FakeHerdrOptions::default());
    herdr
        .state
        .lock()
        .unwrap()
        .pane
        .process
        .foreground_processes
        .clear();
    let mut options = ServiceOptions::new(
        "local",
        herdr,
        leases.clone(),
        Drivers::new(vec![claude_driver(), agy_driver(), maki_driver()]),
        Arc::new(SystemClock),
        Arc::new(|_, _| Box::pin(async { Ok(Some(json!("allow"))) })),
        Arc::new(
            |_| -> BoxFuture<'static, Result<ConversationImage, String>> {
                Box::pin(async {
                    Ok(ConversationImage {
                        media_type: "image/png".into(),
                        data: String::new(),
                    })
                })
            },
        ),
        {
            let sent = sent.clone();
            Arc::new(move |_, envelope: Obj| sent.lock().unwrap().push(envelope))
        },
        Arc::new(|id: &str| format!("hold {id}\r")),
    );
    options.spawn = Some(spawner.clone());
    options.continuity_dir = Some(default_continuity_dir(&data));
    options.data = Some(data);
    options.stuck_check_ms = 0;
    options.holder_watch_ms = 0;
    options.suspended_watch_ms = 0;
    // The subagents as Roamgate reads them from maki's session file.
    let handlers = Arc::new(AgentSessionHandlers::new(
        Arc::new(MakiAgent {
            leases: leases.clone(),
            home: home.clone(),
            cwd: cwd.clone(),
        }),
        Arc::new(LocalSessionFiles {
            env: AgentEnv {
                home: home.clone(),
                vars: Default::default(),
            },
        }),
        Arc::new(ResolverContext::default()),
        None,
        Arc::new(roamgate_agents::js::now_ms),
    ));
    options.read_subagents = Some(Arc::new(move |pane: String| {
        let handlers = handlers.clone();
        Box::pin(async move {
            handlers
                .read_subagents(&json!({"pane_id": pane}))
                .await
                .map_err(|error| error.message)
        })
    }));
    let written: Written = Arc::default();
    {
        let (written, home) = (written.clone(), home.clone());
        options.write_session = Some(Arc::new(
            move |agent: String, _env: Vec<(String, String)>, path: String, bytes: Vec<u8>| {
                let (written, home) = (written.clone(), home.clone());
                Box::pin(async move {
                    let text = String::from_utf8(bytes).unwrap();
                    let full = home.join(format!(".{agent}")).join(&path);
                    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
                    std::fs::write(&full, &text).unwrap();
                    written.lock().unwrap().push((agent, path, text));
                    Ok(full.to_string_lossy().into_owned())
                })
            },
        ));
    }
    let service = ConversationService::new(options);
    leases.set(
        json!({
            "pane_id": PANE,
            // maki knows no such session: Roamgate opens a new one.
            "session_id": "maki-unknown",
            "cwd": cwd,
            "phase": "conversation",
            "owner": "conversation",
            "agent": "maki",
        })
        .as_object()
        .cloned()
        .unwrap(),
    );
    // The pane's holder, polling as it does: the session it is told to
    // hold next, else the lease's (maki named the session itself, the
    // lease's being one it does not know).
    let holder = CancellationToken::new();
    {
        let (service, stop, leases) = (service.clone(), holder.clone(), leases.clone());
        tokio::spawn(async move {
            let mut told: Option<String> = None;
            while !stop.is_cancelled() {
                let held = told.take().unwrap_or_else(|| {
                    leases
                        .get(PANE)
                        .and_then(|lease| {
                            lease
                                .get("session_id")
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                        })
                        .unwrap_or_default()
                });
                let reply = service
                    .holder_hold(HolderSideInput {
                        pane_id: PANE.into(),
                        session_id: held,
                        status: None,
                        shell: None,
                        signal: Some(stop.clone()),
                    })
                    .await;
                told = reply
                    .get("session_id")
                    .and_then(Value::as_str)
                    .filter(|next| !next.is_empty())
                    .map(str::to_owned);
                tokio::task::yield_now().await;
            }
        });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    service.subscribe(1, PANE);
    Env {
        _root: root,
        service,
        leases,
        spawner,
        provider,
        sent,
        written,
        holder,
    }
}

impl Env {
    async fn call(&self, method: &str, params: Value) -> Value {
        handle_agent_chat_rpc(&self.service, 1, method, &params)
            .await
            .unwrap()
    }

    async fn send(&self, text: &str) {
        let sent = self
            .call("agent_chat.send", json!({"pane_id": PANE, "text": text}))
            .await;
        assert_ne!(sent["ok"], false, "{sent}");
    }

    async fn state(&self) -> Value {
        self.call(
            "agent_chat.task.state",
            json!({"pane_id": PANE, "agent_id": TASK_ID}),
        )
        .await
    }

    /// Every event the subscribed browser was sent, as one text.
    fn events(&self) -> String {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .map(|envelope| Value::Object(envelope.clone()).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn notices(&self) -> Vec<(String, String)> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter_map(|envelope| {
                let data = envelope.get("data")?;
                (data["type"] == "notice").then(|| {
                    (
                        data["kind"].as_str().unwrap_or("").to_owned(),
                        data["text"].as_str().unwrap_or("").to_owned(),
                    )
                })
            })
            .collect()
    }

    fn maki_log(&self) -> String {
        self.spawner
            .makis
            .lock()
            .unwrap()
            .iter()
            .flat_map(|maki| maki.log.lock().unwrap().clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Waits for `holds` (real time: a real maki runs), else fails with
    /// what maki and the browser were told.
    async fn until<F, Fut>(&self, what: &str, mut holds: F)
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        let deadline = tokio::time::Instant::now() + WAIT;
        while tokio::time::Instant::now() < deadline {
            if holds().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!(
            "timed out waiting for {what}\n--- maki ---\n{}\n--- browser ---\n{}",
            self.maki_log(),
            self.events()
        );
    }

    /// A first turn, which maki writes to its session file.
    async fn first_turn(&self) {
        self.send("hello").await;
        self.until("a first answer", || async {
            self.events().contains("ok: hello")
        })
        .await;
    }

    /// Whether the parent's turn that started the subagent ended.
    fn turn_ended(&self) -> bool {
        self.sent.lock().unwrap().iter().any(|envelope| {
            envelope.get("event").and_then(Value::as_str) == Some("agent_chat.result")
                && Value::Object(envelope.clone())
                    .to_string()
                    .contains("Started the subagent.")
        })
    }

    /// maki's session file, as it stands.
    fn session_file(&self) -> String {
        let session = self.leases.get(PANE).unwrap()["session_id"]
            .as_str()
            .unwrap()
            .to_owned();
        std::fs::read_to_string(
            self.spawner
                .home
                .join(".local/state/maki/sessions")
                .join(format!("{session}.jsonl")),
        )
        .unwrap_or_default()
    }

    /// A turn that starts the subagent (`prompt` says how), which then
    /// runs until released.
    async fn running_subagent(&self, prompt: &str) {
        self.send(prompt).await;
        self.until("the subagent to run", || async {
            self.state().await["running"] == true
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_real_maki_subagent_is_followed_takes_a_message_and_stops() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    env.running_subagent("please spawn the job").await;

    // Its own view: its prompt and what it said so far, from maki's relay.
    let state = env.state().await;
    assert_eq!(state["ok"], true, "{state}");
    assert_eq!(state["active"], true, "{state}");
    let entries = state["entries"].to_string();
    assert!(entries.contains("SUBAGENT-WORK: take your time"), "{state}");
    env.until("the subagent's first words", || async {
        env.state().await["entries"]
            .to_string()
            .contains("Subagent working on")
    })
    .await;
    // None of it is the parent turn's.
    assert!(
        !env.events().contains("Subagent working on"),
        "{}",
        env.events()
    );
    // The parent saw its `task` call only, never the subagent's prompt as
    // a message of its own.
    let parent_saw = env.events();
    assert_eq!(parent_saw.matches(SUB_MARK).count(), 1, "{parent_saw}");
    assert!(parent_saw.contains(r#""name":"task""#), "{parent_saw}");

    let sent = env
        .call(
            "agent_chat.task.send",
            json!({"pane_id": PANE, "agent_id": TASK_ID, "text": "hello from roamgate"}),
        )
        .await;
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(sent["queued"], true, "{sent}");
    assert_eq!(sent["running"], true, "{sent}");
    let queued = env.state().await;
    assert_eq!(queued["queued"], 1, "{queued}");

    let stopped = env
        .call(
            "agent_chat.task.stop",
            json!({"pane_id": PANE, "task_id": TASK_ID}),
        )
        .await;
    assert_eq!(stopped, json!({"ok": true}));
    env.until("the subagent to end", || async {
        env.state().await["active"] == false
    })
    .await;
    let ended = env.state().await;
    assert!(
        ended["error"]
            .as_str()
            .is_some_and(|error| error.contains("stopped by user")),
        "{ended}"
    );
    // The parent turn goes on, and ends with its own answer.
    env.until("the parent's answer", || async {
        env.events().contains("Started the subagent.")
    })
    .await;
    // What the subagent said reached the parent once: as the stopped
    // `task` call's result, which is the parent's own.
    let carried: Vec<Value> = env
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|envelope| Value::Object(envelope.clone()))
        .filter(|event| event.to_string().contains("Subagent working on"))
        .collect();
    assert!(
        carried
            .iter()
            .all(|event| event["event"] == "agent_chat.tool_result"
                && event["data"]["tool_use_id"] == TASK_ID),
        "{carried:#?}"
    );
    // The message waited in its inbox: the stop came first, so the
    // provider never saw it.
    assert_eq!(env.provider.subagent_requests(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_real_maki_turn_at_the_usage_limit_is_said_and_kept_for_the_resumer() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    env.send("hello").await;
    env.until("a first answer", || async {
        env.events().contains("ok: hello")
    })
    .await;

    let reset = SystemClock::now_secs() + 3 * 3600;
    *env.provider.limited.lock().unwrap() = Some(reset);
    env.send("one more").await;
    env.until("the usage limit notice", || async {
        env.notices().iter().any(|(kind, _)| kind == "usage_limit")
    })
    .await;
    let (_, text) = env
        .notices()
        .into_iter()
        .find(|(kind, _)| kind == "usage_limit")
        .unwrap();
    assert!(text.contains("5-hour"), "{text}");
    assert!(text.contains("resets in"), "{text}");
    assert!(text.contains("The usage limit has been reached"), "{text}");

    let stop = env
        .service
        .owned_panes()
        .into_iter()
        .find(|pane| pane["pane_id"] == PANE)
        .map_or(Value::Null, |pane| pane["limit_stop"].clone());
    assert_eq!(stop["kind"], "five_hour", "{stop}");
    let resets_at = stop["resets_at"].as_i64().unwrap_or_default();
    assert!(
        (resets_at - reset * 1000).abs() < 2000,
        "{stop} vs reset {reset}"
    );
    eprintln!("usage limit notice: {text}\nlimit stop: {stop}");
}

/// Switches the pane to Claude with the subagent running: its transcript
/// is handed over, and Claude is told of it, then asked to relaunch it.
async fn switch_hands_the_subagent_over(env: &Env) {
    let maki_session = env.leases.get(PANE).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let switched = env
        .service
        .switch_agent(PANE, "claude", "manual", false)
        .await;
    assert_eq!(switched["ok"], true, "{switched}\n{}", env.maki_log());
    env.until("Claude's answer", || async {
        env.events().contains("Claude ack:")
    })
    .await;

    let files = env.written.lock().unwrap().clone();
    let names: Vec<&str> = files.iter().map(|(_, path, _)| path.as_str()).collect();
    eprintln!("maki session {maki_session}; handover files: {names:?}");
    let index = files
        .iter()
        .find(|(_, path, _)| path.ends_with("/index.md"))
        .unwrap_or_else(|| panic!("no index in {names:?}\n{}", env.maki_log()));
    assert!(
        index
            .2
            .contains("# Subagents handed over from Maki to Claude"),
        "{}",
        index.2
    );
    let transcript = files
        .iter()
        .find(|(_, path, _)| path.contains(TASK_ID))
        .unwrap_or_else(|| panic!("no transcript of {TASK_ID} in {names:?}"));
    assert!(transcript.2.contains(SUB_MARK), "{}", transcript.2);

    let claude = env.spawner.claudes.lock().unwrap()[0].clone();
    let prompts = || -> Vec<String> {
        claude
            .written()
            .iter()
            .filter(|message| message.get("type").and_then(Value::as_str) == Some("user"))
            .map(|message| text_of(&message["message"]))
            .collect()
    };
    // Claude is told of it first, then asked to relaunch it.
    env.until("the relaunch turn", || async { prompts().len() >= 2 })
        .await;
    let prompts = prompts();
    eprintln!("claude prompts: {prompts:#?}");
    assert!(
        prompts[0].contains(&format!("id {TASK_ID}: was still running"))
            && prompts[0].contains("\"Long job\""),
        "{prompts:#?}"
    );
    assert!(
        prompts[1].contains(TASK_ID) && prompts[1].contains("SUBAGENT-WORK: take your time"),
        "{prompts:#?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_switch_from_real_maki_to_claude_hands_its_running_subagent_over() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    // A conversation maki has written once, then a turn that starts the
    // subagent.
    env.first_turn().await;
    env.running_subagent("please spawn the job").await;
    switch_hands_the_subagent_over(&env).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_real_maki_background_subagent_outlives_its_turn_takes_a_message_and_stops() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    env.running_subagent("please spawn the job in the background")
        .await;
    env.until("the parent turn's end", || async { env.turn_ended() })
        .await;

    // Still at work once its parent's turn ended, followed in its own
    // view only.
    let state = env.state().await;
    assert_eq!(
        (&state["active"], &state["running"]),
        (&json!(true), &json!(true)),
        "{state}"
    );
    env.until("the subagent's first words", || async {
        env.state().await["entries"]
            .to_string()
            .contains("Subagent working on")
    })
    .await;
    assert!(
        env.state().await["entries"]
            .to_string()
            .contains("SUBAGENT-WORK: take your time")
    );
    let parent_saw = env.events();
    assert!(!parent_saw.contains("Subagent working on"), "{parent_saw}");
    assert_eq!(parent_saw.matches(SUB_MARK).count(), 1, "{parent_saw}");

    let sent = env
        .call(
            "agent_chat.task.send",
            json!({"pane_id": PANE, "agent_id": TASK_ID, "text": "hello from roamgate"}),
        )
        .await;
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(env.state().await["queued"], 1);
    let stopped = env
        .call(
            "agent_chat.task.stop",
            json!({"pane_id": PANE, "task_id": TASK_ID}),
        )
        .await;
    assert_eq!(stopped, json!({"ok": true}));
    env.until("the subagent to end", || async {
        env.state().await["active"] == false
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_switch_hands_over_a_background_subagent_running_after_its_turn() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    env.first_turn().await;
    env.running_subagent("please spawn the job in the background")
        .await;
    env.until("the parent turn's end", || async { env.turn_ended() })
        .await;
    switch_hands_the_subagent_over(&env).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_switch_hands_over_a_background_subagent_maki_has_not_stored() {
    let Some(bin) = maki_bin() else { return };
    let env = setup(bin).await;
    env.first_turn().await;
    // The parent keeps working: maki writes the subagent at the turn's
    // end, which has not come.
    env.running_subagent("please spawn the job in the background and keep working")
        .await;
    assert!(!env.turn_ended());
    let stored = env.session_file();
    assert!(stored.contains("ok: hello"), "{stored}");
    assert!(!stored.contains(TASK_ID), "{stored}");
    switch_hands_the_subagent_over(&env).await;
}

trait NowSecs {
    fn now_secs() -> i64;
}

impl NowSecs for SystemClock {
    fn now_secs() -> i64 {
        use roamgate_base::clock::Clock;
        SystemClock.now() / 1000
    }
}
