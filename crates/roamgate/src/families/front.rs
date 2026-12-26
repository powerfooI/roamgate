//! The core's `front` family (contract/wire/core-channel.md, The front
//! family): what no other family declares.
//!
//! - `/ws`: each socket's browser (hello, the forwards registry), its RPCs
//!   checked and routed to their connection (roamgate-connections routing,
//!   roamgate-http browser_rpc), then to the family that declares the
//!   method; `bridge.ping`, `bridge.status` and `bridge.pause_others`; the
//!   browser RPCs of no family ([`super::standalone::browser`]: the other
//!   methods of a connection pass through to its Herdr with the server's
//!   overlays, topology lists as deltas, roamgate-http list_delta); the
//!   terminal RPCs are the generation's terminal bridge's.
//! - `/api/notifications/ws`: the notification feed's sockets
//!   ([`super::standalone::feed`]).
//! - HTTP: `/api/health`, and the connection-scoped routes
//!   (`/api/connections/<id>/...` and their legacy paths): `herdr-info`
//!   from the connection's Herdr, the file and agent-session routes from
//!   their families at their legacy paths, the uploads
//!   ([`super::standalone::uploads`]).
//! - The core's pushes, delivered to the `/ws` sockets.
//! - Reverse targets in the process: what the families ask of the server
//!   ([`super::standalone`]), among them what the host family asks for
//!   each generation, its composition root included (terminal bridge,
//!   task events, tab renamer, forwards, uploads, an SSH host's review
//!   agent).
//! - The front's calls: `internal.front.start` (the server's configuration;
//!   the connections start) and `internal.front.stop` (they stop, at the
//!   front's shutdown).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use roamgate_base::clock::SharedClock;
use roamgate_base::env::{ProcessEnv, roamgate_env};
use roamgate_base::log::{LogFields, LogLevel, Logger, LoggerOptions, parse_log_level};
use roamgate_channel::core::FRONT_FAMILY;
use roamgate_channel::declared::families as declared_families;
use roamgate_channel::family::{CoreFamily, FamilyContext, Reply};
use roamgate_channel::peer::{
    BodyReceiver, BoxFuture, HttpRequest, HttpResponse, IncomingCall, Peer, WsOpen,
};
use roamgate_channel::protocol::{Ctx, Message, RpcError, family_of};
use roamgate_channel::standalone::Standalone;
use roamgate_connections::host_runtime::HostRuntime;
use roamgate_connections::manager::{ConnectionManager, LEGACY_DEFAULT_CONNECTION_ID};
use roamgate_connections::routing::{
    HttpEndpoint, LegacyRoutingLogger, Resolved, RoutingError, RpcRoute,
    parse_connection_http_route, raw_request_pathname, requested_http_generation,
    resolve_connection_http_route,
};
use roamgate_http::browser_rpc::{
    BrowserClients, ClientSink, Hello, Outgoing, ReplyPublisher, RpcMeta, RpcOutcome, log_rpc,
    parse_request, route_request,
};
use roamgate_http::list_delta::{ListDeltas, shape_of};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use super::host::HostHandle;
use super::standalone::{FrontConfig, Layer, browser};

mod inbox;

/// How long a request waits for the connections to start (hostSettling).
const SETTLE_WAIT: Duration = Duration::from_secs(10);

/// The methods the Bun server answered with its own code that no family
/// declares and the standalone core does not serve yet (S25 step 1,
/// item 2): exact names, or prefixes ending in a dot.
const UNPORTED: &[&str] = &[];

fn unported(method: &str) -> bool {
    UNPORTED.iter().any(|entry| {
        if entry.ends_with('.') {
            method.starts_with(entry)
        } else {
            method == *entry
        }
    })
}

pub fn family(host: HostHandle) -> Arc<dyn CoreFamily> {
    Arc::new(FrontFamily(Arc::new(Inner {
        host,
        started: watch::channel(false).0,
        clients: OnceLock::new(),
        layer: OnceLock::new(),
        deltas: Mutex::default(),
        input_lanes: Mutex::default(),
        legacy: LegacyRoutingLogger::new(|line| {
            let mut fields = LogFields::new();
            fields.insert("detail".into(), line.into());
            bridge_logger().warn("deprecated request routing", Some(&fields));
        }),
    })))
}

struct Inner {
    host: HostHandle,
    /// The connections' start finished (or failed): requests wait for it.
    started: watch::Sender<bool>,
    clients: OnceLock<Arc<BrowserClients>>,
    /// What Bun kept for the families' reverse targets.
    layer: OnceLock<Arc<Layer>>,
    /// The topology lists each socket was given.
    deltas: Mutex<HashMap<u64, ListDeltas>>,
    /// Each socket's keystrokes, answered one after the other in the order
    /// they came (every other request runs as it comes).
    input_lanes: Mutex<HashMap<u64, mpsc::UnboundedSender<(FamilyContext, String)>>>,
    legacy: LegacyRoutingLogger,
}

/// A terminal's input, which must reach it in the order it was typed.
fn is_terminal_input(raw: &str) -> bool {
    raw.contains("\"terminal.input\"")
        && RpcMeta::parse(raw).method.as_deref() == Some("terminal.input")
}

struct FrontFamily(Arc<Inner>);

fn bridge_logger() -> Logger {
    logger_on(None)
}

/// The `bridge` logger, on the families' clock when given.
fn logger_on(clock: Option<SharedClock>) -> Logger {
    let level = roamgate_env(&ProcessEnv, "LOG_LEVEL")
        .and_then(|value| parse_log_level(&value).ok())
        .unwrap_or(LogLevel::Info);
    Logger::with(LoggerOptions {
        level: Some(level),
        scope: Some("bridge".into()),
        now: clock.map(|clock| Arc::new(move || clock.now()) as roamgate_base::log::NowFn),
        ..LoggerOptions::default()
    })
}

/// The front's sockets, over the channel.
struct PeerSink(Peer);

impl ClientSink for PeerSink {
    fn send(&self, socket_id: u64, payload: String, context: &str, key: Option<&str>) {
        self.0.send(&Message::WsSend {
            socket_id,
            data: payload,
            binary: false,
            context: Some(context.to_owned()),
            key: key.map(str::to_owned),
        });
    }

    fn drop_coalesced(&self, socket_id: u64, key: &str) {
        self.0.send(&Message::WsDrop {
            socket_id,
            key: key.to_owned(),
        });
    }

    fn end(&self, socket_id: u64, code: u16, reason: &str) {
        self.0.send(&Message::WsEnd {
            socket_id,
            code: Some(code),
            reason: Some(reason.to_owned()),
        });
    }
}

fn standalone(cx: &FamilyContext) -> &Arc<Standalone> {
    &cx.standalone
}

fn json_response(status: u16, body: &Value, headers: Vec<(String, String)>) -> HttpResponse {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let _ = tx.try_send(serde_json::to_vec(body).unwrap_or_default());
    let mut all = vec![(
        "content-type".to_owned(),
        "application/json;charset=utf-8".to_owned(),
    )];
    all.extend(headers);
    HttpResponse {
        status,
        headers: all,
        body: Some(rx),
    }
}

/// `new Response(text, {status})`.
fn text_response(status: u16, text: &str) -> HttpResponse {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let _ = tx.try_send(text.as_bytes().to_vec());
    HttpResponse {
        status,
        headers: vec![(
            "content-type".to_owned(),
            "text/plain;charset=utf-8".to_owned(),
        )],
        body: Some(rx),
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn query_param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next()?;
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// `ws_open`'s refusal: the response the browser gets.
fn refused(status: u16, body: &str) -> Value {
    json!({
        "accepted": false,
        "status": status,
        "headers": [["content-type", "text/plain;charset=utf-8"]],
        "body": body,
    })
}

/// The connection's identity headers (withConnectionResponseHeader).
fn identity_headers(resolved: &Resolved) -> Vec<(String, String)> {
    vec![
        (
            "x-herdr-connection-id".into(),
            resolved.lease.connection_id.clone(),
        ),
        (
            "x-herdr-connection-generation".into(),
            resolved.lease.generation.to_string(),
        ),
    ]
}

/// connectionRoutingErrorResponse.
fn routing_error_response(error: &RoutingError) -> HttpResponse {
    let mut headers = Vec::new();
    if let Some(connection_id) = &error.connection_id {
        headers.push(("x-herdr-connection-id".into(), connection_id.clone()));
        if let Some(generation) = error.connection_generation {
            headers.push((
                "x-herdr-connection-generation".into(),
                generation.to_string(),
            ));
        }
    }
    json_response(error.status, &json!({ "error": error.message }), headers)
}

impl Inner {
    fn clients(&self) -> Option<&Arc<BrowserClients>> {
        self.clients.get()
    }

    /// The server's configuration as `internal.front.start` gave it.
    fn config(&self) -> FrontConfig {
        self.layer
            .get()
            .map(|layer| layer.config.lock().unwrap().clone())
            .unwrap_or_default()
    }

    /// The connections once their start settled (at most 10 s).
    async fn manager(&self) -> Option<ConnectionManager<HostRuntime>> {
        let mut started = self.started.subscribe();
        let deadline = Instant::now() + SETTLE_WAIT;
        let _ = tokio::time::timeout(SETTLE_WAIT, started.wait_for(|done| *done)).await;
        self.host
            .manager(deadline.saturating_duration_since(Instant::now()))
            .await
    }

    /// `internal.front.start`: the server's configuration, then the
    /// connections, started in the background.
    fn start(self: &Arc<Self>, cx: &FamilyContext, params: &Value) -> Result<Value, RpcError> {
        let text = |key: &str| params.get(key).and_then(Value::as_str).map(str::to_owned);
        let flag = |key: &str| params.get(key).and_then(Value::as_bool).unwrap_or(false);
        let socket_path =
            text("socket_path").ok_or_else(|| RpcError::new("front.start needs a socket_path"))?;
        let ssh_host = text("ssh_host");
        let session = text("session");
        let layer = self
            .layer
            .get()
            .cloned()
            .ok_or_else(|| RpcError::new("the front family is not registered"))?;
        *layer.config.lock().unwrap() = FrontConfig {
            socket_path: socket_path.clone(),
            client_socket_path: text("client_socket_path").unwrap_or_default(),
            ssh_host: ssh_host.clone(),
            session: session.clone(),
            has_explicit_socket_path: flag("has_explicit_socket_path"),
            has_explicit_client_socket_path: flag("has_explicit_client_socket_path"),
            task_notification_source: text("task_notification_source").unwrap_or_default(),
            auth_required: flag("auth_required"),
            tls: flag("tls"),
            port: params
                .get("port")
                .and_then(Value::as_u64)
                .and_then(|port| u16::try_from(port).ok())
                .unwrap_or(0),
        };
        let explicit_legacy_override = flag("has_explicit_socket_path")
            || flag("has_explicit_client_socket_path")
            || ssh_host.is_some()
            || session.is_some();
        let host_start = json!({
            "generations": params.get("generations").cloned().unwrap_or(json!({})),
            "legacy": {
                "socket_path": socket_path,
                "client_socket_path": text("client_socket_path").unwrap_or_default(),
                "ssh_host": ssh_host,
                "session": session,
                "has_explicit_socket_path": flag("has_explicit_socket_path"),
                "has_explicit_client_socket_path": flag("has_explicit_client_socket_path"),
            },
            "explicit_legacy_override": explicit_legacy_override,
        });
        let standalone = standalone(cx).clone();
        // A node records no activity, has no settings of its own and no
        // review agents: the home's.
        let node = roamgate_base::node::active();
        // No Bun recorder to stop first: the core's records now.
        let activity =
            (!node).then(|| standalone.call("internal.activity.start", json!({}), Ctx::default()));
        let inner = self.clone();
        let settings_cx = cx.clone();
        tokio::spawn(async move {
            if !node {
                // What a settings change is compared against.
                super::standalone::prime_settings(&layer, &settings_cx).await;
                super::standalone::runtime::start_review_agents(&layer, &settings_cx);
            }
            if let Err(error) = standalone
                .call("internal.host.start", host_start, Ctx::default())
                .await
            {
                tracing::warn!(
                    scope = "connections",
                    "the connections did not start: {}",
                    error.message
                );
            }
            inner.started.send_replace(true);
        });
        tokio::spawn(async move {
            let Some(activity) = activity else {
                return;
            };
            if let Err(error) = activity.await {
                tracing::warn!(
                    scope = "activity",
                    "the recorder did not start: {}",
                    error.message
                );
            }
        });
        Ok(json!({"ok": true}))
    }

    fn register(self: &Arc<Self>, cx: &FamilyContext) {
        let standalone = &cx.standalone;
        let clients = self
            .clients
            .get_or_init(|| Arc::new(BrowserClients::new(Arc::new(PeerSink(cx.peer.clone())))))
            .clone();
        let into = clients.clone();
        standalone.set_push_sink(Arc::new(move |push| into.deliver(&push)));
        let node = roamgate_base::node::active();
        // A node's notifications are the home's feed.
        if !node {
            super::standalone::feed::register(cx);
            super::standalone::phone::register(cx);
        }
        let layer = self
            .layer
            .get_or_init(|| Arc::new(Layer::new(self.host.clone(), clients, cx.clock.clone())));
        super::standalone::register(standalone, layer);
        // A node runs no Claude mod hub: the home's review family has it.
        if node {
            return;
        }
        // The Claude mod hub runs here: the core owns review and
        // conversation (index.ts `switchModHub`, its families heard of a
        // moment after this one).
        let take = standalone.clone();
        tokio::spawn(async move {
            for attempt in 0..20 {
                match take
                    .call("internal.review.mod_take", json!({}), Ctx::default())
                    .await
                {
                    Ok(_) => {
                        tracing::info!(
                            scope = "claude-mod",
                            "the Claude mod hub runs in the Rust core"
                        );
                        return;
                    }
                    Err(error) if attempt == 19 => tracing::warn!(
                        scope = "claude-mod",
                        "the core did not take the Claude mod hub: {}",
                        error.message
                    ),
                    Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
                }
            }
        });
    }

    /// A `/ws` socket opened (the `open` handler).
    async fn open_ws(&self, open: &WsOpen) -> Value {
        if header(&open.headers, "sec-fetch-site") == Some("cross-site")
            || header(&open.headers, "origin") == Some("null")
        {
            return refused(403, "forbidden");
        }
        let Some(clients) = self.clients() else {
            return refused(503, "the server is starting");
        };
        let client_ip = open.ctx.client_ip.clone();
        let info = clients.add(
            open.socket_id,
            open.ctx.session_id.clone(),
            client_ip.clone(),
        );
        let mut fields = LogFields::new();
        fields.insert("client".into(), info.label.clone().into());
        fields.insert("clients".into(), clients.len().into());
        bridge_logger().debug("client connected", Some(&fields));
        self.client_count_changed(clients.len());
        let default_id = match self.manager().await {
            Some(manager) => manager.default_id(),
            None => LEGACY_DEFAULT_CONNECTION_ID.to_owned(),
        };
        let config = self.config();
        let hello = Hello {
            socket: &config.socket_path,
            default_connection_id: &default_id,
            file_reveal: roamgate_workspace::file_manager::can_reveal_files(
                client_ip.as_deref().unwrap_or(""),
                &ProcessEnv,
            ),
            herdr_task_notifications: config.task_notification_source == "herdr",
            node: crate::node::advertisement(),
        };
        clients.send(open.socket_id, hello.line(), "hello", None);
        // A node's page has the home's forwards, on the home's socket.
        if roamgate_base::node::active() {
            return json!({"accepted": true, "transport": "ws"});
        }
        let forwards = match self.layer.get() {
            Some(layer) => super::standalone::forwards::hello(layer),
            None => json!({"forwards": []}),
        };
        clients.send(open.socket_id, forwards.to_string(), "forwards", None);
        json!({"accepted": true, "transport": "ws"})
    }

    /// The number of browsers changed: with none, the terminal bridges'
    /// clipboard relays have no consumer left.
    fn client_count_changed(&self, count: usize) {
        if let Some(layer) = self.layer.get() {
            for composition in layer.runtimes.compositions() {
                composition.bridge.browser_client_count_changed(count);
            }
        }
    }

    /// `bridge.status`'s terminals: the default connection's.
    fn status_terminals(&self) -> Vec<Value> {
        let (Some(layer), Some(manager)) = (self.layer.get(), self.host.manager_now()) else {
            return Vec::new();
        };
        let id = manager.default_id();
        manager
            .ready_runtime(&id)
            .and_then(|runtime| layer.runtimes.composition(&id, runtime.generation()))
            .map(|composition| composition.bridge.status_terminals())
            .unwrap_or_default()
    }

    /// A notification feed socket opened: never from another site nor a
    /// sandboxed page; its links on the origin the client reached.
    fn open_feed(&self, open: &WsOpen) -> Value {
        if header(&open.headers, "sec-fetch-site") == Some("cross-site")
            || header(&open.headers, "origin") == Some("null")
        {
            return refused(403, "forbidden");
        }
        let Some(feed) = super::standalone::feed::current() else {
            return refused(503, "the server is starting");
        };
        let scheme = if self.config().tls { "https" } else { "http" };
        let host = header(&open.headers, "host").unwrap_or("localhost");
        let path = if open.url.starts_with('/') {
            open.url.clone()
        } else {
            format!("/{}", open.url)
        };
        let origin = match url::Url::parse(&format!("{scheme}://{host}{path}")) {
            Ok(url) => {
                let mut headers = http::HeaderMap::new();
                for (name, value) in &open.headers {
                    if let (Ok(name), Ok(value)) = (
                        http::header::HeaderName::from_bytes(name.as_bytes()),
                        http::HeaderValue::from_str(value),
                    ) {
                        headers.append(name, value);
                    }
                }
                roamgate_http::public_origin::public_origin(
                    &url,
                    &headers,
                    open.ctx.client_ip.as_deref(),
                )
            }
            Err(_) => format!("{scheme}://{host}"),
        };
        feed.open(open.socket_id, origin, open.ctx.client_ip.clone());
        json!({"accepted": true, "transport": "raw"})
    }

    fn closed_ws(&self, cx: &FamilyContext, socket_id: u64, code: Option<u16>, reason: &str) {
        self.deltas.lock().unwrap().remove(&socket_id);
        let mut viewed = Vec::new();
        if let Some(layer) = self.layer.get() {
            layer.session_versions.socket_closed(socket_id);
            // The socket's terminals go with it.
            for composition in layer.runtimes.compositions() {
                viewed.extend(composition.bridge.viewed_terminals(socket_id));
                composition.bridge.cleanup_socket(socket_id);
            }
        }
        let Some(clients) = self.clients() else {
            return;
        };
        let Some(info) = clients.remove(socket_id) else {
            return;
        };
        let mut fields = LogFields::new();
        fields.insert("client".into(), info.label.into());
        fields.insert("clients".into(), clients.len().into());
        if let Some(code) = code {
            fields.insert("code".into(), code.into());
        }
        if !reason.is_empty() {
            fields.insert("reason".into(), reason.into());
        }
        let terminals = if viewed.is_empty() {
            "none".to_owned()
        } else {
            viewed.join(",")
        };
        fields.insert("terminals".into(), terminals.into());
        bridge_logger().debug("client disconnected", Some(&fields));
        self.client_count_changed(clients.len());
        // The families' state of the socket goes with it.
        {
            let standalone = &cx.standalone;
            let closed = standalone.call(
                "internal.activity.signals",
                json!({"signals": [{"op": "socket_closed", "ts": cx.clock.now(), "socket_id": socket_id}]}),
                Ctx::default(),
            );
            tokio::spawn(async move {
                let _ = closed.await;
            });
            for family in ["agent_sessions", "conversation"] {
                let call = standalone.call(
                    &format!("internal.{family}.socket_closed"),
                    json!({"socket_id": socket_id}),
                    Ctx::default(),
                );
                tokio::spawn(async move {
                    let _ = call.await;
                });
            }
        }
    }

    /// One frame of a `/ws` socket: its RPC answered, then logged.
    /// A keystroke, after the socket's earlier ones: requests run at once
    /// each in its own task, which would let a fast typist's keys overtake
    /// each other.
    fn input(self: Arc<Self>, cx: FamilyContext, socket_id: u64, raw: String) {
        let mut lanes = self.input_lanes.lock().unwrap();
        let lane = lanes.entry(socket_id).or_insert_with(|| {
            let (sender, mut receiver) = mpsc::unbounded_channel::<(FamilyContext, String)>();
            let inner = self.clone();
            tokio::spawn(async move {
                while let Some((cx, raw)) = receiver.recv().await {
                    inner.clone().rpc(cx, socket_id, raw).await;
                }
            });
            sender
        });
        let _ = lane.send((cx, raw));
    }

    async fn rpc(self: Arc<Self>, cx: FamilyContext, socket_id: u64, raw: String) {
        let Some(clients) = self.clients().cloned() else {
            return;
        };
        let started = Instant::now();
        let meta = RpcMeta::parse(&raw);
        let _flight = crate::watchdog::in_flight(meta.method.as_deref().unwrap_or("unknown"));
        let label = clients
            .get(socket_id)
            .map(|info| info.label)
            .unwrap_or_else(|| "unknown".into());
        let (chars, error) = self.answer(&cx, &clients, socket_id, &raw, &meta).await;
        let default_id = self
            .host
            .list()
            .and_then(|list| list["default_connection_id"].as_str().map(str::to_owned))
            .unwrap_or_else(|| LEGACY_DEFAULT_CONNECTION_ID.to_owned());
        let (_, log_connection) = meta.connections(&default_id);
        log_rpc(
            &bridge_logger(),
            &RpcOutcome {
                client: &label,
                method: meta.method.as_deref(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                error: error.as_deref(),
                connection: log_connection.as_deref(),
                reply_chars: chars,
            },
        );
    }

    /// handleRpc: the reply's size and the error the request failed with.
    async fn answer(
        &self,
        cx: &FamilyContext,
        clients: &BrowserClients,
        socket_id: u64,
        raw: &str,
        meta: &RpcMeta,
    ) -> (Option<usize>, Option<String>) {
        let request = match parse_request(raw) {
            Ok(request) => request,
            Err(refusal) => {
                clients.send(socket_id, refusal.payload, refusal.context, None);
                return (None, refusal.marked.map(|(_, message)| message));
            }
        };
        let Some(manager) = self.manager().await else {
            let message = "the connections are not started".to_owned();
            let payload = json!({"id": request.id, "error": {"message": message}}).to_string();
            clients.send(socket_id, payload, "connection-routing-error", None);
            return (None, Some(message));
        };
        let route = match route_request(&request, &manager, socket_id, Some(&self.legacy)) {
            Ok(route) => route,
            Err(refusal) => {
                clients.send(socket_id, refusal.payload, refusal.context, None);
                return (None, refusal.marked.map(|(_, message)| message));
            }
        };
        let info = clients.get(socket_id);
        let mut ctx = Ctx {
            socket_id: Some(socket_id),
            lane: Some(
                if meta.background {
                    "background"
                } else {
                    "interactive"
                }
                .into(),
            ),
            client_ip: info.as_ref().and_then(|info| info.client_ip.clone()),
            session_id: info.as_ref().and_then(|info| info.session_id.clone()),
            ..Ctx::default()
        };
        if let RpcRoute::Connection(resolved) = &route {
            ctx.connection_id = Some(resolved.lease.connection_id.clone());
            ctx.connection_generation = Some(resolved.lease.generation);
        }
        let publisher = ReplyPublisher::new(route, &request.id);
        let send = |outgoing: Option<Outgoing>| -> (Option<usize>, Option<String>) {
            match outgoing {
                Some(outgoing) => {
                    let chars = outgoing.payload.len();
                    clients.send(socket_id, outgoing.payload, &outgoing.context, None);
                    (Some(chars), outgoing.error)
                }
                None => (None, None),
            }
        };
        let method = request.method.as_str();
        // A node leaves the shared families to its home.
        if roamgate_base::node::active() && crate::node::home_method(method) {
            let error = crate::node::served_by_home(method);
            return send(publisher.error(&error.message, error.code.as_deref(), "node-refused"));
        }
        if method == "connections.list" {
            self.host.request_terminals();
        }
        let standalone = standalone(cx);
        // A family's method: it answers.
        if family_of(method, declared_families()).is_some_and(|family| family != FRONT_FAMILY) {
            // The user's own turn, as Bun's chat handler noted it.
            if (method == "agent_chat.send" || method == "agent_chat.voice")
                && request.params["stop"] != Value::Bool(true)
                && let Some(pane) = request.params["pane_id"].as_str()
            {
                let connection = ctx
                    .connection_id
                    .clone()
                    .or_else(|| self.host.manager_now().map(|manager| manager.default_id()))
                    .unwrap_or_else(|| LEGACY_DEFAULT_CONNECTION_ID.to_owned());
                super::voice::note_turn_cause(
                    &connection,
                    pane,
                    &json!({"by": "user", "via": "chat"}),
                );
            }
            // A keyed call (a node's queued write) runs once.
            let key = match crate::idempotency::key_of(&request.envelope) {
                Ok(key) => key,
                Err(error) => {
                    return send(publisher.error(
                        &error.message,
                        error.code.as_deref(),
                        "core-error",
                    ));
                }
            };
            let reply = match key {
                Some(key) => {
                    let clock = cx.clock.clone();
                    crate::idempotency::server()
                        .run(
                            &key,
                            method,
                            move || clock.now(),
                            standalone.call_reply(method, request.params, ctx),
                        )
                        .await
                }
                None => standalone.call_reply(method, request.params, ctx).await,
            };
            return match reply {
                // A large read written once by its family.
                Ok(Reply::Text(text)) => send(publisher.result_text(&text, "core")),
                Ok(Reply::Value(result)) => {
                    if method == "bridge.ui_settings.update" {
                        let line = json!({"ui_settings": result}).to_string();
                        clients.broadcast(&line, "ui-settings", Some(socket_id));
                    }
                    send(publisher.result(result, "core"))
                }
                Err(error) => {
                    send(publisher.error(&error.message, error.code.as_deref(), "core-error"))
                }
            };
        }
        match method {
            "bridge.ping" => return send(publisher.result(json!({"ok": true}), "bridge-ping")),
            "bridge.status" => {
                let list = self.host.list().unwrap_or(Value::Null);
                return send(publisher.result(
                    json!({
                        "clients": clients.len(),
                        "terminals": self.status_terminals(),
                        "default_connection_id": list["default_connection_id"],
                        "connections": list["connections"],
                    }),
                    "bridge-status",
                ));
            }
            "bridge.pause_others" => {
                let paused = clients.pause_others(socket_id);
                return send(publisher.result(
                    json!({"ok": true, "paused_clients": paused, "clients": clients.len()}),
                    "bridge-pause-others",
                ));
            }
            _ => {}
        }
        let Some(layer) = self.layer.get().cloned() else {
            return send(publisher.error("no standalone core", None, "core-error"));
        };
        if let Some(reply) = browser::bridge(&layer, cx, socket_id, method, &request.params).await {
            return send(reply_of(&publisher, reply));
        }
        if unported(method) {
            return send(reply_of(&publisher, browser::unported(method, method)));
        }
        let RpcRoute::Connection(resolved) = publisher.route().clone() else {
            return send(publisher.error(
                &format!("unknown bridge-global method: {method}"),
                None,
                "unknown-bridge-method",
            ));
        };
        // A page holding a topology list sends its stamp, which Herdr
        // never sees.
        let mut params = request.params;
        let since = match (&mut params, shape_of(method)) {
            (Value::Object(object), Some(_)) => object.remove("since"),
            _ => None,
        };
        let lease = resolved.lease.clone();
        let mut reply = browser::connection(
            &layer,
            cx,
            browser::Request {
                method: method.to_owned(),
                params,
                connection_id: resolved.lease.connection_id.clone(),
                generation: resolved.lease.generation,
                is_current: Arc::new(move || lease.is_current()),
                socket_id,
            },
        )
        .await;
        if let (Some(since), Ok(result)) = (since, &mut reply.result) {
            *result = self
                .deltas
                .lock()
                .unwrap()
                .entry(socket_id)
                .or_default()
                .reply(
                    &resolved.lease.connection_id,
                    method,
                    std::mem::take(result),
                    &since,
                );
        }
        send(reply_of(&publisher, reply))
    }

    /// `/api/health`, and the connection-scoped routes.
    async fn http(
        &self,
        cx: &FamilyContext,
        request: HttpRequest,
        body: Option<BodyReceiver>,
    ) -> Result<HttpResponse, RpcError> {
        let path = raw_request_pathname(&request.url).to_owned();
        // A socket's path asked without an upgrade: never from another
        // site nor a sandboxed page, else the upgrade failed.
        if path == "/ws" || path == "/api/notifications/ws" {
            let (status, text) = if header(&request.headers, "sec-fetch-site") == Some("cross-site")
                || header(&request.headers, "origin") == Some("null")
            {
                (403, "forbidden")
            } else {
                (400, "websocket upgrade failed")
            };
            return Ok(text_response(status, text));
        }
        // A rendered page's frame off its token: never the login page,
        // nor anything behind the gate.
        if let Some(stray) = super::standalone::rendered_stray(&request) {
            return Ok(stray);
        }
        // A rendered review's page, before the gate (its token is its
        // credential).
        if path == "/api/node" {
            return Ok(match crate::node::advertisement() {
                Some(node) => json_response(200, &json!({ "node": node }), Vec::new()),
                None => HttpResponse::status(404),
            });
        }
        // Where a page navigation from this client goes: a node machine's
        // browser to its node's page (the front asks, before serving the
        // page).
        if path == roamgate_http::node_redirect::REDIRECT_PATH {
            if roamgate_base::node::active() {
                return Ok(HttpResponse::status(404));
            }
            let settings = super::settings::read_shared(cx).await;
            let decision = if crate::node::redirect::enabled(settings.get("ui")) {
                let client = roamgate_http::node_redirect::client_address(
                    request.ctx.client_ip.as_deref(),
                    header(&request.headers, "x-forwarded-for"),
                );
                crate::node::redirect::target(self.host.ops().nodes.links(), client, cx.clock.now())
                    .await
            } else {
                crate::node::redirect::Decision::Stay("off")
            };
            return Ok(json_response(
                200,
                &decision.to_json(),
                vec![("cache-control".into(), "no-store".into())],
            ));
        }
        // The rendered reviews are the home's.
        if path.starts_with("/rendered/")
            && !roamgate_base::node::active()
            && let Some(layer) = self.layer.get()
        {
            return Ok(super::standalone::rendered_http(layer, &request, body)
                .await
                .unwrap_or_else(|| HttpResponse::status(404)));
        }
        // The phone jobs' APKs and results: the home's.
        if path.starts_with("/api/phone/")
            && !roamgate_base::node::active()
            && let Some(phone) = super::standalone::phone::current()
        {
            return Ok(phone.http(&request, body).await);
        }
        if path == "/api/notifications/inbox" {
            return Ok(inbox::serve(&self.host, cx.clock.now(), request, body).await);
        }
        if path == "/api/health" {
            let config = self.config();
            return Ok(json_response(
                200,
                &json!({
                    "ok": true,
                    "version": crate::VERSION,
                    "socket": config.socket_path,
                    "auth_required": config.auth_required,
                }),
                Vec::new(),
            ));
        }
        let Some(route) = parse_connection_http_route(&path, &request.method) else {
            return Ok(HttpResponse::status(404));
        };
        let route = match route {
            Ok(route) => route,
            Err(error) => return Ok(routing_error_response(&error)),
        };
        let Some(manager) = self.manager().await else {
            return Ok(json_response(
                503,
                &json!({"error": "the connections are not started"}),
                Vec::new(),
            ));
        };
        let generation = requested_http_generation(
            query_param(&request.url, "connection_generation").as_deref(),
        );
        let resolved = match resolve_connection_http_route(
            &route,
            generation.as_ref(),
            &manager,
            Some(&self.legacy),
        ) {
            Ok(resolved) => resolved,
            Err(error) => return Ok(routing_error_response(&error)),
        };
        // A Windows host has no file transfers nor agent history.
        if route.endpoint != HttpEndpoint::HerdrInfo
            && self
                .layer
                .get()
                .and_then(|layer| layer.ready(&resolved.lease.connection_id).ok().flatten())
                .is_some_and(|lease| lease.runtime.remote_platform().is_some())
        {
            return Ok(publish(
                &resolved,
                json_response(
                    501,
                    &json!({"error": "Remote file transfers and agent history require a Unix SSH host."}),
                    Vec::new(),
                ),
            ));
        }
        let response = match route.endpoint {
            HttpEndpoint::HerdrInfo => self.herdr_info(cx, &resolved).await?,
            HttpEndpoint::FileDownload
            | HttpEndpoint::FileUpload
            | HttpEndpoint::FileDelete
            | HttpEndpoint::AgentSessionDownload
            | HttpEndpoint::AgentSessionAtif => {
                // Under its legacy path, the connection in ctx: the
                // family's own route.
                let query = request
                    .url
                    .split_once('?')
                    .map(|(_, query)| format!("?{query}"))
                    .unwrap_or_default();
                let mut forwarded = request.clone();
                forwarded.url = format!("{}{query}", route.endpoint.legacy_path());
                forwarded.ctx.connection_id = Some(resolved.lease.connection_id.clone());
                forwarded.ctx.connection_generation = Some(resolved.lease.generation);
                match standalone(cx).http(forwarded, body).await {
                    Ok(response) => response,
                    Err(error) => json_response(500, &json!({"error": error.message}), Vec::new()),
                }
            }
            HttpEndpoint::UploadImage | HttpEndpoint::TerminalUpload => {
                let uploads = self.layer.get().and_then(|layer| {
                    layer
                        .runtimes
                        .uploads(&resolved.lease.connection_id, resolved.lease.generation)
                });
                match uploads {
                    Some(uploads) => {
                        super::standalone::uploads::handle(
                            &uploads,
                            route.endpoint == HttpEndpoint::UploadImage,
                            body,
                            query_param(&request.url, "filename").as_deref(),
                            header(&request.headers, "x-image-ext"),
                        )
                        .await
                    }
                    None => json_response(
                        500,
                        &json!({"error": "connection runtime is disposed"}),
                        Vec::new(),
                    ),
                }
            }
        };
        Ok(publish(&resolved, response))
    }

    /// `herdr-info`: the connection's Herdr identity.
    async fn herdr_info(
        &self,
        cx: &FamilyContext,
        resolved: &Resolved,
    ) -> Result<HttpResponse, RpcError> {
        let answer = standalone(cx)
            .call(
                "internal.host.herdr_call",
                json!({
                    "connection_id": resolved.lease.connection_id,
                    "generation": resolved.lease.generation,
                    "method": "ping",
                    "params": {},
                }),
                Ctx::default(),
            )
            .await;
        Ok(
            match herdr_identity(answer.map_err(|error| error.message)) {
                Ok(identity) => json_response(200, &identity, Vec::new()),
                Err(message) => json_response(503, &json!({"error": message}), Vec::new()),
            },
        )
    }
}

/// A browser call's answer, published in its connection's envelope.
fn reply_of(publisher: &ReplyPublisher, reply: browser::Reply) -> Option<Outgoing> {
    match reply.result {
        Ok(result) => publisher.result(result, &reply.context),
        Err(error) => publisher.error(&error.message, error.code.as_deref(), &reply.context),
    }
}

/// createHerdrInfoHandler: `{version, protocol}` of a valid identity.
fn herdr_identity(answer: Result<Value, String>) -> Result<Value, String> {
    let info = answer?;
    let version = info["version"]
        .as_str()
        .filter(|version| !version.trim().is_empty());
    let protocol = info["protocol"].as_u64().filter(|protocol| *protocol >= 1);
    match (version, protocol) {
        (Some(version), Some(protocol)) => Ok(json!({"version": version, "protocol": protocol})),
        _ => Err("Herdr returned invalid server information".into()),
    }
}

/// publishConnectionHttpResponse: the connection's identity added, or 409
/// when the connection changed meanwhile.
fn publish(resolved: &Resolved, mut response: HttpResponse) -> HttpResponse {
    if !resolved.lease.is_current() {
        return json_response(
            409,
            &json!({"error": roamgate_connections::routing::CONNECTION_CHANGED_DURING_REQUEST}),
            identity_headers(resolved),
        );
    }
    response.headers.retain(|(name, _)| {
        !name.eq_ignore_ascii_case("x-herdr-connection-id")
            && !name.eq_ignore_ascii_case("x-herdr-connection-generation")
    });
    response.headers.extend(identity_headers(resolved));
    response
}

impl CoreFamily for FrontFamily {
    fn name(&self) -> &'static str {
        FRONT_FAMILY
    }

    fn call(&self, cx: &FamilyContext, call: IncomingCall) -> BoxFuture<Result<Value, RpcError>> {
        let inner = self.0.clone();
        let cx = cx.clone();
        Box::pin(async move {
            match call.method.as_str() {
                "internal.front.start" => inner.start(&cx, &call.params),
                "internal.front.stop" => {
                    standalone(&cx)
                        .call("internal.host.stop", json!({}), Ctx::default())
                        .await
                }
                method => Err(RpcError::with_code(
                    format!("unknown method {method}"),
                    "unknown_method",
                )),
            }
        })
    }

    fn http(
        &self,
        cx: &FamilyContext,
        request: HttpRequest,
        body: Option<BodyReceiver>,
    ) -> BoxFuture<Result<HttpResponse, RpcError>> {
        let inner = self.0.clone();
        let cx = cx.clone();
        Box::pin(async move { inner.http(&cx, request, body).await })
    }

    fn ws_open(
        &self,
        _cx: &FamilyContext,
        _link: &Peer,
        open: WsOpen,
    ) -> BoxFuture<Result<Value, RpcError>> {
        let inner = self.0.clone();
        Box::pin(async move {
            let path = raw_request_pathname(&open.url).to_owned();
            Ok(match path.as_str() {
                "/ws" => inner.open_ws(&open).await,
                "/api/notifications/ws" => inner.open_feed(&open),
                _ => refused(404, "Not Found"),
            })
        })
    }

    fn ws_socket(&self, cx: &FamilyContext, _link: &Peer, message: Message) {
        // The notification feed's sockets.
        if let Some(feed) = super::standalone::feed::current() {
            match &message {
                Message::WsMessage {
                    socket_id, data, ..
                } if feed.owns(*socket_id) => {
                    let (socket_id, data) = (*socket_id, data.clone());
                    tokio::spawn(async move { feed.message(socket_id, &data).await });
                    return;
                }
                Message::WsClose {
                    socket_id,
                    code,
                    reason,
                } if feed.owns(*socket_id) => {
                    feed.closed(*socket_id, *code, reason);
                    return;
                }
                _ => {}
            }
        }
        match message {
            Message::WsMessage {
                socket_id,
                data,
                binary: false,
            } => {
                if is_terminal_input(&data) {
                    self.0.clone().input(cx.clone(), socket_id, data);
                } else {
                    tokio::spawn(self.0.clone().rpc(cx.clone(), socket_id, data));
                }
            }
            Message::WsClose {
                socket_id,
                code,
                reason,
            } => {
                self.0.input_lanes.lock().unwrap().remove(&socket_id);
                self.0.closed_ws(cx, socket_id, code, &reason)
            }
            _ => {}
        }
    }

    fn owned(&self, cx: &FamilyContext, owned: bool) {
        if owned {
            self.0.register(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keystrokes_are_told_from_other_requests() {
        assert!(is_terminal_input(
            r#"{"id":"c1","method":"terminal.input","params":{"data":"YQ=="},"connection_id":"local"}"#
        ));
        assert!(!is_terminal_input(
            r#"{"id":"c2","method":"pane.list","params":{"note":"terminal.input"}}"#
        ));
        assert!(!is_terminal_input(
            r#"{"id":"c3","method":"terminal.resize"}"#
        ));
    }

    #[test]
    fn the_methods_bun_answered_itself_are_named() {
        assert!(!unported("terminal.attach"));
        for method in [
            "agent.list",
            "forward.open",
            "settings.profiles.get",
            "pane.list",
            "tab.list",
            "workspace.list",
            "workspace.focus",
            "terminal",
        ] {
            assert!(!unported(method), "{method}");
        }
    }

    #[test]
    fn herdr_info_answers_a_valid_identity_only() {
        assert_eq!(
            herdr_identity(Ok(json!({"version": "0.9.0", "protocol": 3, "x": 1}))),
            Ok(json!({"version": "0.9.0", "protocol": 3}))
        );
        assert_eq!(
            herdr_identity(Ok(json!({"version": " ", "protocol": 3}))),
            Err("Herdr returned invalid server information".into())
        );
        assert_eq!(
            herdr_identity(Err("connect failed".into())),
            Err("connect failed".into())
        );
    }
}
