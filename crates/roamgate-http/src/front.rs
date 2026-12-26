//! The front (contract/wire/core-channel.md, The front): it holds the
//! port, the auth gate and its logins, the web app's files and the
//! browser sockets' framing; every other route, and what every browser
//! socket says, is the core's (`roamgate core`), reached over the core
//! channel. The core runs its own routing on what it gets.
//!
//! The listener is axum over hyper; [`Front::handle`] is the whole router,
//! so the tests drive it without a socket.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use bytes::Bytes;
use futures_util::StreamExt;
use http::request::Parts;
use roamgate_base::record::ContractRecorder;
use roamgate_channel::peer::{Handler, HttpReply, HttpRequest, Peer, WsOpen};
use roamgate_channel::protocol::{Ctx, Message};
use roamgate_ws::socket::{Config as SocketConfig, Event, SocketHandle};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use crate::auth::{Auth, unauthenticated_login_redirect};
use crate::node_origins::{self, NodeOrigins, NodeOriginsSource};
use crate::node_redirect;
use crate::response::{self, header};
use crate::static_files::{StaticFiles, StaticRequest};

mod core_process;
mod record;

pub use core_process::{CoreConfig, CoreSetup, run_core};
pub use record::{RECORD_BODY_LIMIT, RecordedSocket};

/// The prefix of a rendered page's frame (shared/renderedPage.ts).
const RENDERED_PREFIX: &str = "/rendered/";

/// Where the core is: the peer while one is connected.
pub type CoreLink = watch::Receiver<CoreState>;

/// The core as its supervisor (`run_core`) last saw it.
#[derive(Clone, Default)]
pub enum CoreState {
    /// Starting, or restarting after it ended: requests wait for it.
    #[default]
    Starting,
    /// Connected over its channel.
    Up(Peer),
    /// Its last start failed (the front could not listen on its channel,
    /// spawn it or hear its hello): requests fail at once until a later
    /// start succeeds.
    Down,
}

impl CoreState {
    /// The peer while the core is connected.
    pub fn peer(&self) -> Option<&Peer> {
        match self {
            Self::Up(peer) => Some(peer),
            Self::Starting | Self::Down => None,
        }
    }
}

/// A browser socket the core serves, by the front's number.
enum Socket {
    /// Accepted by the core, the handshake not done: what it sent so far.
    Pending(Vec<Message>),
    Open(SocketHandle),
}

struct SocketEntry {
    socket: Socket,
    /// The login's cookie, for a logout to close its sockets.
    session: Option<String>,
    /// `ws`: through the flow; `raw`: as it is.
    flow: bool,
    /// Its lines in record mode.
    recorded: Option<RecordedSocket>,
    // Dropping the sender cancels the subscription on close or replacement.
    chat: Option<(String, tokio::sync::oneshot::Sender<()>)>,
}

/// The browser sockets, shared with the core's handler, and the recorder
/// of record mode (`ROAMGATE_CONTRACT_RECORD`) when it is on.
#[derive(Default, Clone)]
pub struct Sockets(
    Arc<Mutex<HashMap<u64, SocketEntry>>>,
    Option<Arc<ContractRecorder>>,
);

impl Sockets {
    /// The sockets of a front in record mode: their traffic and every
    /// request go to `recorder`.
    pub fn recorded(recorder: Arc<ContractRecorder>) -> Self {
        Self(Arc::default(), Some(recorder))
    }

    fn apply(
        handle: &SocketHandle,
        flow: bool,
        recorded: Option<&RecordedSocket>,
        message: &Message,
    ) {
        match message {
            Message::WsSend {
                data,
                context,
                key,
                binary,
                ..
            } => {
                if *binary {
                    use base64::Engine;
                    match base64::engine::general_purpose::STANDARD.decode(data) {
                        Ok(bytes) => {
                            if let Some(recorded) = recorded {
                                recorded.binary_out(bytes.len());
                            }
                            handle.send_binary(bytes)
                        }
                        Err(_) => tracing::warn!(
                            target: "bridge.front",
                            "a binary message of the core that is not base64, dropped"
                        ),
                    }
                    return;
                }
                if let Some(recorded) = recorded {
                    recorded.text_out(data);
                }
                if flow {
                    handle.send(
                        data.clone(),
                        context.as_deref().unwrap_or("message"),
                        key.as_deref(),
                    );
                } else {
                    handle.send(data.clone(), "message", None);
                }
            }
            Message::WsDrop { key, .. } => handle.drop_coalesced(key),
            Message::WsEnd { code, reason, .. } => {
                handle.close(code.map(|code| (code, reason.as_deref().unwrap_or(""))))
            }
            _ => {}
        }
    }

    /// A `ws_send`, `ws_drop` or `ws_end` of the core.
    pub fn from_core(&self, message: Message) {
        let socket_id = match &message {
            Message::WsSend { socket_id, .. }
            | Message::WsDrop { socket_id, .. }
            | Message::WsEnd { socket_id, .. } => *socket_id,
            _ => return,
        };
        let mut sockets = self.0.lock().unwrap();
        let Some(entry) = sockets.get_mut(&socket_id) else {
            return;
        };
        match &mut entry.socket {
            Socket::Pending(held) => held.push(message),
            Socket::Open(handle) => {
                Self::apply(handle, entry.flow, entry.recorded.as_ref(), &message)
            }
        }
    }

    /// One visible Native Chat per authenticated browser socket.
    pub fn watch_chat(
        &self,
        socket_id: u64,
        token: String,
    ) -> Option<tokio::sync::oneshot::Receiver<()>> {
        let mut sockets = self.0.lock().unwrap();
        let entry = sockets.get_mut(&socket_id).filter(|s| s.flow)?;
        let (stop, closed) = tokio::sync::oneshot::channel();
        entry.chat = Some((token, stop));
        Some(closed)
    }

    pub fn unwatch_chat(&self, socket_id: u64, token: &str) {
        if let Some(entry) = self.0.lock().unwrap().get_mut(&socket_id)
            && entry
                .chat
                .as_ref()
                .is_some_and(|(current, _)| current == token)
        {
            entry.chat = None;
        }
    }

    fn open(&self, socket_id: u64, handle: SocketHandle) {
        let mut sockets = self.0.lock().unwrap();
        if let Some(entry) = sockets.get_mut(&socket_id) {
            if let Socket::Pending(held) = &entry.socket {
                for message in held {
                    Self::apply(&handle, entry.flow, entry.recorded.as_ref(), message);
                }
            }
            entry.socket = Socket::Open(handle);
        }
    }

    /// Closes the sockets of a login that logged out.
    fn close_session(&self, token: &str) {
        for entry in self.0.lock().unwrap().values() {
            if entry.session.as_deref() == Some(token)
                && let Socket::Open(handle) = &entry.socket
            {
                handle.close(Some((4001, "Logged out")));
            }
        }
    }
}

/// What the front does when its core asks it to exit.
pub type ScheduleExit = Arc<dyn Fn() + Send + Sync>;

/// A new login's cookie (`Auth::new_session_cookie`), for the core's
/// `voice.session_cookie`.
pub type SessionCookie = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// Local chats belong to the long-lived front, across core replacements.
pub type LocalChats = Arc<
    dyn Fn(
            Value,
            Option<u64>,
        )
            -> roamgate_channel::peer::BoxFuture<Result<Value, roamgate_channel::protocol::RpcError>>
        + Send
        + Sync,
>;

/// The front's handler of the core's messages.
pub struct FrontHandler {
    pub sockets: Sockets,
    /// `server.scheduleExit` (after an install the supervisor starts the
    /// new one) is the front's to do.
    pub schedule_exit: ScheduleExit,
    /// A call handed to another device gets a login of the front's auth
    /// (`voice.session_cookie`).
    pub session_cookie: SessionCookie,
    pub local_chats: LocalChats,
}

impl Handler for FrontHandler {
    fn socket(&self, _peer: &Peer, message: Message) {
        self.sockets.from_core(message);
    }

    fn reverse_call(
        &self,
        _peer: &Peer,
        target: String,
        _args: Value,
        _ctx: Ctx,
    ) -> roamgate_channel::peer::BoxFuture<Result<Value, roamgate_channel::protocol::RpcError>>
    {
        if target == "bridge.native" {
            return (self.local_chats)(_args, _ctx.socket_id);
        }
        let exit = (target == "server.scheduleExit").then(|| self.schedule_exit.clone());
        let cookie = (target == "voice.session_cookie").then(|| self.session_cookie.clone());
        Box::pin(async move {
            if let Some(exit) = exit {
                exit();
                return Ok(serde_json::json!({"scheduled": true}));
            }
            if let Some(cookie) = cookie {
                return Ok(serde_json::json!({"cookie": cookie()}));
            }
            Err(roamgate_channel::protocol::RpcError::with_code(
                format!("unknown target {target}"),
                "unknown_target",
            ))
        })
    }
}

/// How long a page navigation waits for the core to say where it goes
/// before the home's page is served.
const NODE_REDIRECT_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// What the router needs.
pub struct Front {
    pub auth: Auth,
    pub static_files: StaticFiles,
    /// The instance's title suffix, read on each request.
    pub title_suffix: Box<dyn Fn() -> String + Send + Sync>,
    pub core: CoreLink,
    pub sockets: Sockets,
    /// How long a request waits for the core to connect (its start, a
    /// restart) before a 503.
    pub core_wait: std::time::Duration,
    /// The node pages that may fetch `/api/` routes (settings.json's
    /// `node_pages` and `ROAMGATE_NODE_ORIGINS`).
    pub node_origins: NodeOriginsSource,
    next_socket: AtomicU64,
}

fn into_axum(response: response::Response) -> http::Response<Body> {
    response.map(Body::from)
}

fn plain(status: u16, text: &'static str) -> http::Response<Body> {
    into_axum(response::text(status, &[], text))
}

fn is_upgrade(parts: &Parts) -> bool {
    header(&parts.headers, "upgrade").is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

fn path_and_query(parts: &Parts) -> String {
    parts.uri.path_and_query().map_or_else(
        || parts.uri.path().to_owned(),
        |value| value.as_str().to_owned(),
    )
}

fn channel_headers(parts: &Parts) -> Vec<(String, String)> {
    parts
        .headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_owned(), value.to_owned()))
        })
        .collect()
}

fn session_id_of(token: Option<&str>) -> Option<String> {
    use sha2::{Digest, Sha256};
    token.map(|token| hex::encode(&Sha256::digest(token.as_bytes())[..8]))
}

fn reply_into_axum(reply: HttpReply) -> http::Response<Body> {
    let mut builder = http::Response::builder().status(reply.status);
    for (name, value) in &reply.headers {
        builder = builder.header(name, value);
    }
    let body = match reply.body {
        Some(receiver) => Body::from_stream(futures_util::stream::unfold(
            receiver,
            |mut receiver| async move {
                let chunk = receiver.chunk().await?;
                Some((Ok::<_, std::io::Error>(Bytes::from(chunk)), receiver))
            },
        )),
        None => Body::empty(),
    };
    builder
        .body(body)
        .unwrap_or_else(|_| plain(502, "bad response from the core"))
}

impl Front {
    pub fn new(
        auth: Auth,
        static_files: StaticFiles,
        title_suffix: Box<dyn Fn() -> String + Send + Sync>,
        core: CoreLink,
        sockets: Sockets,
    ) -> Self {
        Self {
            auth,
            static_files,
            title_suffix,
            core,
            sockets,
            core_wait: std::time::Duration::from_secs(30),
            node_origins: NodeOriginsSource::default(),
            next_socket: AtomicU64::new(1),
        }
    }

    /// The core's peer, waiting while it starts; else the 503's text.
    async fn peer(&self) -> Result<Peer, &'static str> {
        const STARTING: &str = "the server is starting";
        let mut core = self.core.clone();
        let settled = core.wait_for(|state| match state {
            CoreState::Up(peer) => !peer.is_closed(),
            CoreState::Down => true,
            CoreState::Starting => false,
        });
        match tokio::time::timeout(self.core_wait, settled).await {
            Ok(Ok(state)) => match &*state {
                CoreState::Up(peer) => Ok(peer.clone()),
                CoreState::Down => Err("the server's core is not running"),
                CoreState::Starting => Err(STARTING),
            },
            _ => Err(STARTING),
        }
    }

    /// The node pages that may fetch the home's `/api/` routes.
    pub fn with_node_origins(mut self, origins: NodeOrigins) -> Self {
        self.node_origins = NodeOriginsSource::fixed(origins);
        self
    }

    /// The node pages, read from where they come from.
    pub fn with_node_origins_source(mut self, source: NodeOriginsSource) -> Self {
        self.node_origins = source;
        self
    }

    /// The whole router, with the CORS answers of the node pages.
    pub async fn handle(
        self: &Arc<Self>,
        request: http::Request<Body>,
        client_ip: String,
    ) -> http::Response<Body> {
        let node = self.node_origins.current().matching(
            header(request.headers(), "origin").as_deref(),
            request.uri().path(),
        );
        let Some(origin) = node else {
            return self.route(request, client_ip).await;
        };
        if request.method() == http::Method::OPTIONS
            && request
                .headers()
                .contains_key("access-control-request-method")
        {
            let requested = header(request.headers(), "access-control-request-headers");
            let mut builder = http::Response::builder().status(204);
            for (name, value) in NodeOrigins::preflight_headers(&origin, requested.as_deref()) {
                builder = builder.header(name, value);
            }
            return builder
                .body(Body::empty())
                .unwrap_or_else(|_| plain(500, "bad preflight"));
        }
        let mut response = self.route(request, client_ip).await;
        let headers = response.headers_mut();
        for (name, value) in NodeOrigins::headers(&origin) {
            if let Ok(value) = http::HeaderValue::from_str(&value) {
                if name == "vary" {
                    headers.append(name, value);
                } else {
                    headers.insert(name, value);
                }
            }
        }
        response
    }

    async fn route(
        self: &Arc<Self>,
        request: http::Request<Body>,
        client_ip: String,
    ) -> http::Response<Body> {
        let (parts, body) = request.into_parts();
        let path = parts.uri.path().to_owned();
        let method = parts.method.as_str().to_owned();
        // A rendered page's frame, and what its sandboxed frames ask for
        // off its token (a frame's navigation, a fetch from its opaque
        // origin): the core's, before any login. The core answers those
        // with its "not part of this site" page or a 404, never a route.
        // Any other cross-site request meets the gate: Sec-Fetch-Site is
        // only a header, and anyone can send it.
        let target = parts
            .uri
            .path_and_query()
            .map_or(path.as_str(), |target| target.as_str())
            .to_owned();
        let stray_frame = !is_upgrade(&parts)
            && crate::rendered_pages::rendered_stray(&target, &parts.headers).is_some();
        if path.starts_with(RENDERED_PREFIX) || stray_frame {
            let mut response = self.forward(parts, body, client_ip).await;
            // A node's page frames the home's rendered pages too.
            let origins = self.node_origins.current();
            let headers = response.headers_mut();
            if let Some(csp) = headers
                .get("content-security-policy")
                .and_then(|value| value.to_str().ok())
                .and_then(|csp| origins.framing_rendered(csp))
                .and_then(|csp| http::HeaderValue::from_str(&csp).ok())
            {
                headers.insert("content-security-policy", csp);
            }
            return response;
        }
        if let Some(response) = self.auth.handle_token_login(&parts, &client_ip) {
            return into_axum(response);
        }
        if path == "/health" || path == "/healthz" {
            return into_axum(response::text(
                200,
                &[("content-type", "text/plain; charset=utf-8")],
                "Ok",
            ));
        }
        if path == "/api/voice/call/handoff" {
            return self.forward(parts, body, client_ip).await;
        }
        if path == "/api/login/pin" && method == "POST" {
            return into_axum(
                self.auth
                    .handle_pin_login(&parts, Some(body.into_data_stream()), &client_ip)
                    .await,
            );
        }
        if path == "/api/login" && method == "POST" {
            return into_axum(
                self.auth
                    .handle_login(&parts, Some(body.into_data_stream()), &client_ip)
                    .await,
            );
        }
        if path == "/login" {
            return into_axum(self.auth.login_page(Some(&parts.headers)));
        }
        if path == "/roamgate-icon-192.png" {
            return self.serve_static(&parts).await;
        }
        if path == "/api/logout" {
            let response = self.auth.handle_logout(&parts);
            let token = self.auth.session_token(&parts.headers);
            if response.status().is_success()
                && self.auth.config().auth_required
                && let Some(token) = token
            {
                self.sockets.close_session(&token);
            }
            return into_axum(response);
        }
        if !self.auth.is_authed(&parts.headers) {
            let accept = header(&parts.headers, "accept").unwrap_or_default();
            if method == "GET" && accept.contains("text/html") {
                return into_axum(unauthenticated_login_redirect());
            }
            drain_refused_body(body).await;
            return plain(401, "unauthorized");
        }
        let origins = self.node_origins.current();
        if path == node_origins::PREFERENCES_PATH && method == "GET" && !origins.is_empty() {
            let (headers, page) = origins.preferences_page();
            let mut builder = http::Response::builder().status(200);
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            return builder
                .body(Body::from(page))
                .unwrap_or_else(|_| plain(500, "bad preferences page"));
        }
        if is_upgrade(&parts) {
            return self.upgrade(parts, body, client_ip).await;
        }
        if path.starts_with("/api/") || path == "/api" || path == "/ws" {
            return self.forward(parts, body, client_ip).await;
        }
        if let Some(redirect) = self.node_redirect(&parts, &client_ip).await {
            return redirect;
        }
        self.serve_static(&parts).await
    }

    /// A page navigation from a node's machine goes to that node's page
    /// ([`node_redirect`]), its path and query kept; `?stay=home` keeps
    /// the browser here for its session. Only on a home with node origins,
    /// only to one of them, and only when the core says the browser's
    /// machine runs that node and its page is up now.
    async fn node_redirect(&self, parts: &Parts, client_ip: &str) -> Option<http::Response<Body>> {
        let origins = self.node_origins.current();
        if origins.is_empty()
            || !node_redirect::is_page_navigation(
                parts.method.as_str(),
                parts.uri.path(),
                &parts.headers,
            )
        {
            return None;
        }
        let path_and_query = path_and_query(parts);
        if let Some(kept) = node_redirect::without_stay(&path_and_query) {
            return http::Response::builder()
                .status(302)
                .header("location", kept)
                .header("set-cookie", node_redirect::stay_cookie())
                .header("cache-control", "no-store")
                .body(Body::empty())
                .ok();
        }
        if node_redirect::stays_home(&parts.headers) {
            return None;
        }
        let peer = match &*self.core.borrow() {
            CoreState::Up(peer) if !peer.is_closed() => peer.clone(),
            _ => return None,
        };
        let request = HttpRequest {
            method: "GET".into(),
            url: node_redirect::REDIRECT_PATH.into(),
            headers: channel_headers(parts),
            ctx: self.ctx(parts, client_ip.to_owned(), None),
        };
        let answer = async {
            let reply = peer.http(request, None).await.ok()?;
            if reply.status != 200 {
                return None;
            }
            let mut body = reply.body?;
            let mut bytes = Vec::new();
            while let Some(chunk) = body.chunk().await {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > 64 * 1024 {
                    return None;
                }
            }
            serde_json::from_slice::<serde_json::Value>(&bytes).ok()
        };
        let answer = tokio::time::timeout(NODE_REDIRECT_WAIT, answer)
            .await
            .ok()
            .flatten()?;
        let origin = answer.get("origin")?.as_str()?;
        if !origins.contains(origin) {
            return None;
        }
        http::Response::builder()
            .status(302)
            .header("location", node_redirect::location(origin, &path_and_query))
            .header("cache-control", "no-store")
            .body(Body::empty())
            .ok()
    }

    async fn serve_static(&self, parts: &Parts) -> http::Response<Body> {
        let accept = header(&parts.headers, "accept");
        let request = StaticRequest {
            method: parts.method.as_str(),
            raw_path: parts.uri.path(),
            accept: accept.as_deref(),
        };
        into_axum(
            self.static_files
                .serve(request, &(self.title_suffix)())
                .await,
        )
    }

    fn ctx(&self, parts: &Parts, client_ip: String, socket_id: Option<u64>) -> Ctx {
        Ctx {
            session_id: session_id_of(self.auth.session_token(&parts.headers).as_deref()),
            client_ip: Some(client_ip),
            socket_id,
            ..Ctx::default()
        }
    }

    /// An `http` to the core, the request as the browser sent it.
    async fn forward(&self, parts: Parts, body: Body, client_ip: String) -> http::Response<Body> {
        let peer = match self.peer().await {
            Ok(peer) => peer,
            Err(text) => return plain(503, text),
        };
        let has_body = !matches!(parts.method, http::Method::GET | http::Method::HEAD);
        let receiver = has_body.then(|| {
            let (tx, rx) = mpsc::channel::<Vec<u8>>(8);
            let mut stream = body.into_data_stream();
            tokio::spawn(async move {
                while let Some(Ok(chunk)) = stream.next().await {
                    if tx.send(chunk.to_vec()).await.is_err() {
                        break;
                    }
                }
            });
            rx
        });
        let request = HttpRequest {
            method: parts.method.as_str().to_owned(),
            url: path_and_query(&parts),
            headers: channel_headers(&parts),
            ctx: self.ctx(&parts, client_ip, None),
        };
        match peer.http(request, receiver).await {
            Ok(reply) => reply_into_axum(reply),
            Err(error) => {
                tracing::warn!(target: "bridge.front", "core request failed: {}", error.message);
                plain(502, "the server's core did not answer")
            }
        }
    }

    /// A browser socket: the core decides, the front terminates it.
    async fn upgrade(
        self: &Arc<Self>,
        parts: Parts,
        body: Body,
        client_ip: String,
    ) -> http::Response<Body> {
        let peer = match self.peer().await {
            Ok(peer) => peer,
            Err(text) => return plain(503, text),
        };
        let mut request = http::Request::from_parts(parts, body);
        let accepted = match roamgate_ws::upgrade::accept(&mut request, true) {
            Ok(accepted) => accepted,
            Err(refusal) => return *refusal,
        };
        let (parts, _) = request.into_parts();
        let socket_id = self.next_socket.fetch_add(1, Ordering::Relaxed);
        let session = self.auth.session_token(&parts.headers);
        let recorded = self
            .sockets
            .1
            .clone()
            .map(|recorder| RecordedSocket::new(recorder, parts.uri.path()));
        self.sockets.0.lock().unwrap().insert(
            socket_id,
            SocketEntry {
                socket: Socket::Pending(Vec::new()),
                session,
                flow: parts.uri.path() == "/ws",
                recorded: recorded.clone(),
                chat: None,
            },
        );
        let open = WsOpen {
            socket_id,
            method: parts.method.as_str().to_owned(),
            url: path_and_query(&parts),
            headers: channel_headers(&parts),
            ctx: self.ctx(&parts, client_ip, Some(socket_id)),
        };
        let answer = peer.ws_open(open).await;
        let accepted_by_core = match &answer {
            Ok(result) => result["accepted"] == Value::Bool(true),
            Err(_) => false,
        };
        if !accepted_by_core {
            self.sockets.0.lock().unwrap().remove(&socket_id);
            return match answer {
                Ok(result) => refused_response(&result),
                Err(error) => {
                    tracing::warn!(target: "bridge.front", "core socket refused: {}", error.message);
                    plain(502, "the server's core did not answer")
                }
            };
        }
        let flow = answer
            .as_ref()
            .ok()
            .and_then(|result| result["transport"].as_str())
            .map_or(parts.uri.path() == "/ws", |transport| transport == "ws");
        if let Some(entry) = self.sockets.0.lock().unwrap().get_mut(&socket_id) {
            entry.flow = flow;
        }
        let front = self.clone();
        let on_upgrade = accepted.on_upgrade;
        let deflate = accepted.deflate;
        tokio::spawn(async move {
            let io = match roamgate_ws::upgrade::upgraded(on_upgrade).await {
                Ok(io) => io,
                Err(_) => {
                    front.socket_closed(&peer, socket_id, Some(1006), String::new());
                    return;
                }
            };
            let (handle, mut events) =
                roamgate_ws::socket::spawn(io, deflate, SocketConfig::default());
            if let Some(recorded) = &recorded {
                recorded.open();
            }
            front.sockets.open(socket_id, handle);
            while let Some(event) = events.recv().await {
                match event {
                    Event::Text { text, .. } => {
                        if let Some(recorded) = &recorded {
                            recorded.text_in(&text);
                        }
                        peer.send(&Message::WsMessage {
                            socket_id,
                            data: text,
                            binary: false,
                        })
                    }
                    Event::Binary { data } => {
                        use base64::Engine;
                        if let Some(recorded) = &recorded {
                            recorded.binary_in(data.len());
                        }
                        peer.send(&Message::WsMessage {
                            socket_id,
                            data: base64::engine::general_purpose::STANDARD.encode(data),
                            binary: true,
                        })
                    }
                    Event::Closed { code, reason } => {
                        if let Some(recorded) = &recorded {
                            recorded.close(code, &reason);
                        }
                        front.socket_closed(&peer, socket_id, code, reason);
                        return;
                    }
                }
            }
            if let Some(recorded) = &recorded {
                recorded.close(Some(1006), "");
            }
            front.socket_closed(&peer, socket_id, Some(1006), String::new());
        });
        accepted.response
    }

    fn socket_closed(&self, peer: &Peer, socket_id: u64, code: Option<u16>, reason: String) {
        if self.sockets.0.lock().unwrap().remove(&socket_id).is_some() {
            peer.send(&Message::WsClose {
                socket_id,
                code,
                reason,
            });
        }
    }
}

fn refused_response(result: &Value) -> http::Response<Body> {
    let status = result["status"].as_u64().unwrap_or(400) as u16;
    let mut builder = http::Response::builder().status(status);
    for pair in result["headers"].as_array().into_iter().flatten() {
        if let (Some(name), Some(value)) = (pair[0].as_str(), pair[1].as_str()) {
            builder = builder.header(name, value);
        }
    }
    let body = result["body"].as_str().unwrap_or("").to_owned();
    builder
        .body(Body::from(body))
        .unwrap_or_else(|_| plain(400, "websocket upgrade failed"))
}

/// axum's handler: every request goes to [`Front::handle`].
pub async fn route(
    State(front): State<Arc<Front>>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    request: http::Request<Body>,
) -> http::Response<Body> {
    let client_ip = address.ip().to_string();
    match front.sockets.1.clone() {
        Some(recorder) => {
            record::exchange(&recorder, request, |request| {
                front.handle(request, client_ip)
            })
            .await
        }
        None => front.handle(request, client_ip).await,
    }
}

/// The router over [`Front`].
pub fn app(front: Arc<Front>) -> axum::Router {
    axum::Router::new().fallback(route).with_state(front)
}

/// The web app's directories: the configured one, then the build's.
pub fn static_dirs(public_dir: PathBuf, built: Option<PathBuf>) -> StaticFiles {
    StaticFiles {
        public_dir,
        built_public_dir: built,
        embedded: None,
    }
}

/// Reads a refused request's body (at most 64 KiB, for at most a second)
/// before the refusal is sent: a connection closed with a body still
/// coming is reset, and on Windows a reset drops the answer the client
/// has not read yet, so the client would see its connection aborted
/// instead of the 401.
async fn drain_refused_body(body: Body) {
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        axum::body::to_bytes(body, 64 * 1024),
    )
    .await;
}

#[cfg(test)]
mod tests;
