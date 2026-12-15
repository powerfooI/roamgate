//! One language server's JSON-RPC session over its stdio: framing,
//! requests and their answers, the server's own requests (configuration,
//! progress tokens) answered, `$/progress` kept as the indexing state,
//! and the documents opened in it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _,
};
use tokio::sync::{oneshot, watch};

/// The largest message read from a server.
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
/// How long `initialize` may take (rust-analyzer answers at once, and
/// indexes after).
pub const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(60);
/// How much of the server's stderr is kept for its failure.
const STDERR_TAIL: usize = 2048;

/// A request's failure: the server's error or the session's.
#[derive(Debug, Clone, PartialEq)]
pub struct LspError {
    pub code: i64,
    pub message: String,
}

impl LspError {
    fn session(message: impl Into<String>) -> Self {
        Self {
            code: -32099,
            message: message.into(),
        }
    }

    /// The server's "content modified" or "server cancelled", which
    /// rust-analyzer answers while it indexes.
    pub fn is_busy(&self) -> bool {
        self.code == -32801 || self.code == -32802
    }
}

/// A work-done progress the server reports.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Progress {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percentage: Option<u64>,
}

/// Where the session is.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Starting,
    Ready,
    Failed(String),
}

type Pending = HashMap<i64, oneshot::Sender<Result<Value, LspError>>>;
type Writer = Box<dyn AsyncWrite + Send + Unpin>;

/// A document opened in the server: its version and text.
struct Opened {
    version: i64,
    text: String,
}

/// A running language server.
pub struct Session {
    writer: tokio::sync::Mutex<Writer>,
    pending: Mutex<Pending>,
    next_id: AtomicI64,
    phase: watch::Sender<Phase>,
    progress: Mutex<Vec<(String, Progress)>>,
    opened: tokio::sync::Mutex<HashMap<String, Opened>>,
    last_used: Mutex<Instant>,
    stderr: Arc<Mutex<String>>,
    closed: AtomicBool,
    /// It answered `initialize` once.
    was_ready: AtomicBool,
    kill: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    capabilities: Mutex<Value>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("phase", &*self.phase.borrow())
            .finish_non_exhaustive()
    }
}

/// What starts a session: the server's stdio, and how to end its process.
pub struct Transport {
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Writer,
    pub stderr: Option<Box<dyn AsyncRead + Send + Unpin>>,
    pub kill: Option<Box<dyn FnOnce() + Send>>,
}

fn path_uri(path: &str) -> String {
    super::uri::path_to_uri(path)
}

impl Session {
    /// Starts the session and its `initialize` in the background; requests
    /// wait for it.
    pub fn start(transport: Transport, root: &str, server: &str) -> Arc<Self> {
        let (phase, _) = watch::channel(Phase::Starting);
        let session = Arc::new(Self {
            writer: tokio::sync::Mutex::new(transport.writer),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicI64::new(1),
            phase,
            progress: Mutex::new(Vec::new()),
            opened: tokio::sync::Mutex::new(HashMap::new()),
            last_used: Mutex::new(Instant::now()),
            stderr: Arc::new(Mutex::new(String::new())),
            closed: AtomicBool::new(false),
            was_ready: AtomicBool::new(false),
            kill: Mutex::new(transport.kill),
            capabilities: Mutex::new(Value::Null),
        });
        if let Some(mut stderr) = transport.stderr {
            let tail = session.stderr.clone();
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buffer).await {
                    if n == 0 {
                        break;
                    }
                    let mut tail = tail.lock().unwrap();
                    tail.push_str(&String::from_utf8_lossy(&buffer[..n]));
                    if tail.len() > STDERR_TAIL {
                        let mut cut = tail.len() - STDERR_TAIL;
                        while !tail.is_char_boundary(cut) {
                            cut += 1;
                        }
                        tail.drain(..cut);
                    }
                }
            });
        }
        let weak = Arc::downgrade(&session);
        let reader = transport.reader;
        tokio::spawn(async move {
            let mut reader = tokio::io::BufReader::new(reader);
            let end = loop {
                match read_message(&mut reader).await {
                    Ok(Some(message)) => {
                        let Some(session) = weak.upgrade() else {
                            return;
                        };
                        session.dispatch(message).await;
                    }
                    Ok(None) => break "the language server exited".to_owned(),
                    Err(error) => break error,
                }
            };
            if let Some(session) = weak.upgrade() {
                session.fail(end);
            }
        });
        let init = session.clone();
        let root = root.to_owned();
        let server = server.to_owned();
        tokio::spawn(async move {
            let params = initialize_params(&root, &server);
            match init
                .request_now("initialize", params, INITIALIZE_TIMEOUT)
                .await
            {
                Ok(result) => {
                    *init.capabilities.lock().unwrap() =
                        result.get("capabilities").cloned().unwrap_or(Value::Null);
                    if init.notify("initialized", json!({})).await.is_ok() {
                        init.was_ready.store(true, Ordering::SeqCst);
                        init.phase.send_replace(Phase::Ready);
                    }
                }
                Err(error) => init.fail(format!("initialize failed: {}", error.message)),
            }
        });
        session
    }

    fn fail(&self, reason: String) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let tail = self.stderr.lock().unwrap().trim().to_owned();
        let reason = if tail.is_empty() {
            reason
        } else {
            let last = tail.lines().last().unwrap_or("").trim();
            format!("{reason}: {last}")
        };
        self.phase.send_replace(Phase::Failed(reason.clone()));
        for (_, sender) in self.pending.lock().unwrap().drain() {
            let _ = sender.send(Err(LspError::session(reason.clone())));
        }
        if let Some(kill) = self.kill.lock().unwrap().take() {
            kill();
        }
    }

    /// Whether it ever got past `initialize` (a server that crashed later
    /// started fine).
    pub fn was_ready(&self) -> bool {
        self.was_ready.load(Ordering::SeqCst)
    }

    pub fn phase(&self) -> Phase {
        self.phase.borrow().clone()
    }

    /// The progress the server reports, oldest first.
    pub fn progress(&self) -> Vec<Progress> {
        self.progress
            .lock()
            .unwrap()
            .iter()
            .map(|(_, progress)| progress.clone())
            .collect()
    }

    pub fn capabilities(&self) -> Value {
        self.capabilities.lock().unwrap().clone()
    }

    pub fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        self.last_used.lock().unwrap().elapsed()
    }

    pub fn busy(&self) -> bool {
        !self.pending.lock().unwrap().is_empty()
    }

    async fn dispatch(&self, message: Value) {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        match (id, method) {
            (Some(id), Some(method)) => {
                let result = self.server_request(method, message.get("params"));
                let answer = match result {
                    Some(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    None => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32601, "message": format!("{method} is not supported") },
                    }),
                };
                let _ = self.write(&answer).await;
            }
            (Some(id), None) => {
                let Some(id) = id.as_i64() else { return };
                let Some(sender) = self.pending.lock().unwrap().remove(&id) else {
                    return;
                };
                let answer = match message.get("error") {
                    Some(error) if !error.is_null() => Err(LspError {
                        code: error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                        message: error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("the language server failed")
                            .to_owned(),
                    }),
                    _ => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = sender.send(answer);
            }
            (None, Some("$/progress")) => {
                if let Some(params) = message.get("params") {
                    self.on_progress(params);
                }
            }
            _ => {}
        }
    }

    /// The answer to a request of the server's; None: not supported.
    fn server_request(&self, method: &str, params: Option<&Value>) -> Option<Value> {
        match method {
            "workspace/configuration" => {
                let items = params
                    .and_then(|p| p.get("items"))
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                Some(Value::Array(vec![Value::Null; items]))
            }
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability"
            | "window/showMessageRequest"
            | "workspace/semanticTokens/refresh"
            | "workspace/inlayHint/refresh"
            | "workspace/codeLens/refresh"
            | "workspace/diagnostic/refresh" => Some(Value::Null),
            "workspace/workspaceFolders" => Some(Value::Null),
            _ => None,
        }
    }

    fn on_progress(&self, params: &Value) {
        let token = match params.get("token") {
            Some(Value::String(token)) => token.clone(),
            Some(other) => other.to_string(),
            None => return,
        };
        let Some(value) = params.get("value") else {
            return;
        };
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let mut progress = self.progress.lock().unwrap();
        match value.get("kind").and_then(Value::as_str) {
            Some("begin") => {
                progress.retain(|(t, _)| *t != token);
                progress.push((
                    token,
                    Progress {
                        title: text("title").unwrap_or_default(),
                        message: text("message"),
                        percentage: value.get("percentage").and_then(Value::as_u64),
                    },
                ));
            }
            Some("report") => {
                if let Some((_, entry)) = progress.iter_mut().find(|(t, _)| *t == token) {
                    if let Some(message) = text("message") {
                        entry.message = Some(message);
                    }
                    if let Some(percentage) = value.get("percentage").and_then(Value::as_u64) {
                        entry.percentage = Some(percentage);
                    }
                }
            }
            Some("end") => progress.retain(|(t, _)| *t != token),
            _ => {}
        }
    }

    async fn write(&self, message: &Value) -> Result<(), LspError> {
        let body = serde_json::to_vec(message).expect("a message serialises");
        let mut writer = self.writer.lock().await;
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        let written = async {
            writer.write_all(header.as_bytes()).await?;
            writer.write_all(&body).await?;
            writer.flush().await
        }
        .await;
        written.map_err(|error| LspError::session(format!("writing to the server: {error}")))
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<(), LspError> {
        self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
            .await
    }

    async fn request_now(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, LspError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(LspError::session("the language server stopped"));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, sender);
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(error) = self.write(&message).await {
            self.pending.lock().unwrap().remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(LspError::session("the language server stopped")),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                let _ = self.notify("$/cancelRequest", json!({ "id": id })).await;
                Err(LspError::session(format!("{method} timed out")))
            }
        }
    }

    /// Waits for `initialize` (Err: the session failed or it timed out).
    pub async fn ready(&self, timeout: Duration) -> Result<(), LspError> {
        let mut phase = self.phase.subscribe();
        let waited = tokio::time::timeout(timeout, async {
            loop {
                match &*phase.borrow_and_update() {
                    Phase::Ready => return Ok(()),
                    Phase::Failed(reason) => return Err(LspError::session(reason.clone())),
                    Phase::Starting => {}
                }
                if phase.changed().await.is_err() {
                    return Err(LspError::session("the language server stopped"));
                }
            }
        })
        .await;
        waited.unwrap_or_else(|_| Err(LspError::session("the language server is still starting")))
    }

    /// A request once the server is initialized.
    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, LspError> {
        self.touch();
        self.ready(timeout).await?;
        let answer = self.request_now(method, params, timeout).await;
        self.touch();
        answer
    }

    /// Opens the document in the server, or sends its new text when it
    /// changed since.
    pub async fn sync(&self, path: &str, language: &str, text: &str) -> Result<(), LspError> {
        let uri = path_uri(path);
        let mut opened = self.opened.lock().await;
        match opened.get_mut(&uri) {
            Some(doc) if doc.text == text => Ok(()),
            Some(doc) => {
                doc.version += 1;
                doc.text = text.to_owned();
                let version = doc.version;
                self.notify(
                    "textDocument/didChange",
                    json!({
                        "textDocument": { "uri": uri, "version": version },
                        "contentChanges": [{ "text": text }],
                    }),
                )
                .await
            }
            None => {
                opened.insert(
                    uri.clone(),
                    Opened {
                        version: 1,
                        text: text.to_owned(),
                    },
                );
                self.notify(
                    "textDocument/didOpen",
                    json!({
                        "textDocument": {
                            "uri": uri,
                            "languageId": language,
                            "version": 1,
                            "text": text,
                        },
                    }),
                )
                .await
            }
        }
    }

    /// Ends the session: `shutdown` and `exit` when the server still runs,
    /// then its process.
    pub async fn shutdown(&self) {
        if !self.closed.load(Ordering::SeqCst) && self.phase() == Phase::Ready {
            let _ = self
                .request_now("shutdown", Value::Null, Duration::from_secs(2))
                .await;
            let _ = self.notify("exit", Value::Null).await;
        }
        self.fail("the language server was stopped".into());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(kill) = self.kill.lock().unwrap().take() {
            kill();
        }
    }
}

/// One framed message; None at the end of the stream.
async fn read_message<R: AsyncRead + Unpin>(
    reader: &mut tokio::io::BufReader<R>,
) -> Result<Option<Value>, String> {
    let mut length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|error| format!("reading the server: {error}"))?;
        if n == 0 {
            return Ok(None);
        }
        let header = line.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let length = length.unwrap_or(0);
    if length > MAX_MESSAGE {
        return Err(format!("a message of {length} bytes from the server"));
    }
    let mut body = vec![0u8; length];
    reader
        .read_exact(&mut body)
        .await
        .map_err(|error| format!("reading the server: {error}"))?;
    serde_json::from_slice(&body).map_err(|error| format!("a message that is not JSON: {error}"))
}

fn initialize_params(root: &str, server: &str) -> Value {
    let uri = path_uri(root);
    let name = root
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(root);
    let mut options = json!({});
    if server == "clangd" {
        options = json!({ "clangdFileStatus": false });
    }
    json!({
        "processId": std::process::id(),
        "clientInfo": { "name": "roamgate" },
        "rootUri": uri,
        "rootPath": root,
        "workspaceFolders": [{ "uri": uri, "name": name }],
        "initializationOptions": options,
        "capabilities": {
            "general": { "positionEncodings": ["utf-16"] },
            "window": { "workDoneProgress": true },
            "workspace": {
                "configuration": true,
                "workspaceFolders": true,
                "symbol": {
                    "symbolKind": { "valueSet": (1..=26).collect::<Vec<u32>>() },
                },
            },
            "textDocument": {
                "synchronization": { "didSave": false, "dynamicRegistration": false },
                "hover": { "contentFormat": ["markdown", "plaintext"] },
                "definition": { "linkSupport": true },
                "declaration": { "linkSupport": true },
                "typeDefinition": { "linkSupport": true },
                "implementation": { "linkSupport": true },
                "references": {},
            },
        },
    })
}

#[cfg(test)]
pub(crate) mod tests;
