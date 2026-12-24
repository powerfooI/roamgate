use crate::{
    anthropic::{MAX_ANTHROPIC_REQUEST_BYTES, json_error},
    backend::{self, Backend, BackendSelector, BackendSettings, ClaudeUpstream},
    logging::{Logger, REDACT_KEYS, create_logger},
    monitor::{EndpointKind, MonitorHandle},
    openai_compat::{
        MAX_OPENAI_REQUEST_BYTES, OpenAiError, OpenAiSurface,
        request::{extract_model, parse_request},
        stream::openai_response as render_openai_response,
    },
    project,
    provider::RequestContext,
    providers::codex::{
        chat_completions::{ChatCompletionsBackend, request::translate_request},
        images::{
            CodexImagesBackend, ImageOperation, ImageRequestError, MAX_EDIT_REQUEST_BYTES,
            MAX_GENERATION_REQUEST_BYTES, MultipartEditInput, UploadedImage, image_error_response,
            prepare_json_request, prepare_multipart_edit,
        },
        native::{
            CodexNativeBackend, NativeResponseOutcome, openai_error, validate_native_request_model,
        },
        transcription::{
            CodexTranscriptionBackend, MAX_TRANSCRIPTION_REQUEST_BYTES, TranscriptionRequestError,
            prepare_transcription, transcription_error_response,
        },
    },
    registry::{Registry, normalize_incoming_model},
    request_identity::{CLAUDE_AGENT_HEADER, CLAUDE_PARENT_AGENT_HEADER, ConversationIdentity},
    served_by,
    session::{self, SessionState},
    traffic::{TrafficCaptureOptions, create_traffic_capture},
    upstream::{UpstreamRoute, Upstreams},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, FromRequest, Multipart, Query, State},
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http_body_util::{BodyExt, StreamBody};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::fs::{self, File};
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::net::TcpListener;
use uuid::Uuid;

mod pool_dispatch;

const CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX: &str =
    "You are a security monitor for autonomous AI coding agents.";
const CODEX_AUTO_REVIEW_MODEL: &str = "gpt-6-luna";

#[derive(Debug, Clone, PartialEq, Eq)]
struct AutoReviewRoute {
    requested_model: String,
    override_model: String,
}

fn is_claude_auto_review_request(body: &crate::anthropic::schema::MessagesRequest) -> bool {
    if body.stream {
        return false;
    }

    let has_tools = body
        .extra
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| !tools.is_empty());
    if has_tools {
        return false;
    }

    body.extra
        .get("system")
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks.iter().any(|block| {
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.starts_with(CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX))
            })
        })
}

fn apply_auto_review_model(
    body: &mut crate::anthropic::schema::MessagesRequest,
    count_tokens: bool,
    configured_model: Option<&str>,
    original_provider: &str,
) -> Option<AutoReviewRoute> {
    if count_tokens || !is_claude_auto_review_request(body) {
        return None;
    }

    let override_model = configured_model
        .filter(|model| !model.is_empty())
        .or((original_provider == "codex").then_some(CODEX_AUTO_REVIEW_MODEL))?;
    if original_provider == "antigravity" && !override_model.starts_with("antigravity/") {
        return None;
    }
    let route = AutoReviewRoute {
        requested_model: body.model.clone()?,
        override_model: override_model.to_string(),
    };
    body.model = Some(route.override_model.clone());
    Some(route)
}

fn apply_auto_review_effort(
    body: &mut crate::anthropic::schema::MessagesRequest,
    count_tokens: bool,
    configured_effort: impl FnOnce() -> Option<String>,
) {
    if count_tokens || !is_claude_auto_review_request(body) {
        return;
    }
    let Some(effort) = configured_effort() else {
        return;
    };
    let output_config = body.extra.entry("output_config").or_insert(Value::Null);
    if output_config.is_null() {
        *output_config = Value::Object(Map::new());
    }
    if let Some(output_config) = output_config.as_object_mut() {
        output_config.insert("effort".to_string(), Value::String(effort));
        body.bypass_provider_effort_override = true;
    }
}

pub struct ServerConfig {
    pub bind_address: String,
    pub port: u16,
    pub monitor: Option<MonitorHandle>,
}

pub async fn serve(config: ServerConfig) -> anyhow::Result<()> {
    serve_inner(config, std::future::pending::<()>()).await
}

pub async fn serve_with_shutdown(
    config: ServerConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    serve_inner(config, shutdown).await
}

async fn serve_inner(
    config: ServerConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let listener = bind_proxy_listener(&config.bind_address, config.port).await?;
    serve_listener(listener, config.monitor, shutdown).await
}

pub async fn bind_proxy_listener(bind_address: &str, port: u16) -> anyhow::Result<TcpListener> {
    let ip = bind_address
        .parse::<std::net::IpAddr>()
        .map_err(|err| anyhow::anyhow!("invalid proxy bind address {bind_address:?}: {err}"))?;
    let addr = std::net::SocketAddr::new(ip, port);
    crate::handover::bind(addr)
        .map_err(|err| anyhow::anyhow!("failed to bind proxy listener on {addr}: {err}"))
}

pub async fn serve_listener(
    listener: TcpListener,
    monitor: Option<MonitorHandle>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    // Reject a bad CCP_BACKENDS or CCP_CLAUDE_BASE_URL before serving anything.
    backend::load_settings().map_err(anyhow::Error::msg)?;
    let local_addr = listener.local_addr()?;
    let port = local_addr.port();
    create_logger("server").info(
        "server listening",
        Some(serde_json::Map::from_iter([
            ("port".to_string(), json!(port)),
            (
                "bindAddress".to_string(),
                json!(local_addr.ip().to_string()),
            ),
            (
                "logDir".to_string(),
                json!(
                    crate::paths::log_file()
                        .parent()
                        .map(|path| path.display().to_string())
                ),
            ),
        ])),
    );
    let registry = Arc::new(Registry::with_default_alias());
    // Lists new Codex models as soon as the backend ships them.
    let model_refresh = crate::providers::codex::model_refresh::spawn();
    let app = app_with_monitor(registry.clone(), monitor);
    let served = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {
            () = shutdown => {}
            () = crate::handover::drain().notified() => {
                create_logger("server").info("draining: a new proxy takes over", None);
            }
        }
    })
    .await;
    if let Some(task) = model_refresh {
        task.abort();
    }
    // Request futures/body-owned inference are already quiescent. Only bounded
    // credential maintenance may remain, and validated writes must be joined.
    let maintained = registry.finish_maintenance().await;
    served?;
    maintained
}

pub fn app(registry: Arc<Registry>) -> Router {
    app_with_features(
        registry,
        None,
        AppFeatures {
            responses_api: crate::config::codex_responses_api(),
            images_api: crate::config::codex_images_api(),
            transcriptions_api: crate::config::codex_transcriptions_api(),
        },
    )
}

pub fn app_with_monitor(registry: Arc<Registry>, monitor: Option<MonitorHandle>) -> Router {
    app_with_features(
        registry,
        monitor,
        AppFeatures {
            responses_api: crate::config::codex_responses_api(),
            images_api: crate::config::codex_images_api(),
            transcriptions_api: crate::config::codex_transcriptions_api(),
        },
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AppFeatures {
    pub responses_api: bool,
    pub images_api: bool,
    pub transcriptions_api: bool,
}

pub fn app_with_options(
    registry: Arc<Registry>,
    monitor: Option<MonitorHandle>,
    responses_api: bool,
) -> Router {
    app_with_features(
        registry,
        monitor,
        AppFeatures {
            responses_api,
            images_api: false,
            transcriptions_api: false,
        },
    )
}

pub fn app_with_features(
    registry: Arc<Registry>,
    monitor: Option<MonitorHandle>,
    features: AppFeatures,
) -> Router {
    let settings = backend::load_settings().unwrap_or_else(|error| {
        create_logger("server").warn(
            "backend settings rejected; using codex only",
            Some(Map::from_iter([("error".to_string(), json!(error))])),
        );
        BackendSettings::defaults()
    });
    app_with_backend_settings(registry, monitor, features, settings)
}

pub fn app_with_backend_settings(
    registry: Arc<Registry>,
    monitor: Option<MonitorHandle>,
    features: AppFeatures,
    settings: BackendSettings,
) -> Router {
    app_with_pool(
        registry,
        monitor,
        features,
        settings,
        crate::pool::from_env(),
    )
}

/// The app, with Claude models served by `pool` when there is one.
pub fn app_with_pool(
    registry: Arc<Registry>,
    monitor: Option<MonitorHandle>,
    features: AppFeatures,
    settings: BackendSettings,
    pool: Option<Arc<crate::pool::Pool>>,
) -> Router {
    let native_responses = features
        .responses_api
        .then(|| Arc::new(CodexNativeBackend::new()));
    let chat_completions = features
        .responses_api
        .then(|| Arc::new(ChatCompletionsBackend::new()));
    let images = if features.images_api {
        match CodexImagesBackend::new() {
            Ok(backend) => Some(Arc::new(backend)),
            Err(error) => {
                create_logger("server").warn(
                    "codex images backend disabled by invalid configuration",
                    Some(Map::from_iter([("error".to_string(), json!(error))])),
                );
                None
            }
        }
    } else {
        None
    };
    let transcriptions = features
        .transcriptions_api
        .then(|| Arc::new(CodexTranscriptionBackend::new()));
    let backends = Arc::new(BackendSelector::with_upstreams(
        settings.order,
        settings.failover,
        settings.upstreams.names(),
    ));
    settings.upstreams.spawn_discovery();
    let state = Arc::new(AppState {
        registry,
        monitor,
        native_responses,
        chat_completions,
        images,
        transcriptions,
        backends: backends.clone(),
        claude: Arc::new(settings.upstream),
        upstreams: settings.upstreams,
        pool,
    });
    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/control/drain", post(handler_drain))
        .route("/monitor", get(handler_monitor))
        .route("/v1/messages", post(handler_messages))
        .route("/v1/messages/count_tokens", post(handler_count_tokens))
        .route("/v1/models", get(handler_models));
    let router = if features.responses_api {
        router
            .route("/v1/responses", post(handler_responses))
            .route("/v1/chat/completions", post(handler_chat_completions))
    } else {
        router
    };
    let router = if features.images_api {
        router
            .route("/v1/images/generations", post(handler_image_generation))
            .route(
                "/v1/images/edits",
                post(handler_image_edit).layer(DefaultBodyLimit::max(MAX_EDIT_REQUEST_BYTES)),
            )
    } else {
        router
    };
    let router = if features.transcriptions_api {
        router.route(
            "/v1/audio/transcriptions",
            post(handler_transcription)
                .layer(DefaultBodyLimit::max(MAX_TRANSCRIPTION_REQUEST_BYTES)),
        )
    } else {
        router
    };
    let serves_pool = state.pool.is_some();
    let router = router
        .fallback(fallback_handler)
        .with_state(state)
        .merge(backend::control_router(backends))
        .layer(middleware::from_fn(request_guard));
    if serves_pool {
        router.layer(middleware::from_fn(pool_peer_guard))
    } else {
        router
    }
}

/// Roamgate's pool serves the user's own Claude accounts, with no key of
/// the client's: only this machine may use it, whatever address the proxy
/// was told to bind. A request from another host is refused before any
/// route sees it.
async fn pool_peer_guard(request: Request<Body>, next: Next) -> Response {
    let remote = request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .is_some_and(|axum::extract::ConnectInfo(peer)| !peer.ip().to_canonical().is_loopback());
    if remote {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Roamgate's account pool serves local connections only",
        );
    }
    next.run(request).await
}

/// Hosts a local client may address the proxy by. Any other Host header means
/// the request was addressed to a name that a DNS rebinding page controls.
const ALLOWED_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// Multipart routes accept `multipart/form-data` on top of JSON.
const MULTIPART_ROUTES: [&str; 2] = ["/v1/audio/transcriptions", "/v1/images/edits"];

/// Browser-abuse guard for `/v1/*`, `/control/*` and `/monitor`. A web page can
/// make the browser reach loopback, so requests must name a local host. The
/// API and control routes also reject any `Origin` header and expect a body
/// type they understand. `/monitor` only gets the Host check.
async fn request_guard(request: Request<Body>, next: Next) -> Response {
    let path = request.uri().path();
    let is_v1 = path.starts_with("/v1/");
    let is_control = path.starts_with("/control/");
    let is_monitor = path == "/monitor";
    if !is_v1 && !is_control && !is_monitor {
        return next.run(request).await;
    }
    let headers = request.headers();
    if !headers.get_all(http::header::HOST).iter().all(host_allowed) {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Host not allowed",
        );
    }
    if is_monitor {
        return next.run(request).await;
    }
    if headers.contains_key(http::header::ORIGIN) {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Origin not allowed",
        );
    }
    if is_v1 && request.method() == http::Method::POST {
        let mut accepted = vec!["application/json"];
        if MULTIPART_ROUTES.contains(&path) {
            accepted.push("multipart/form-data");
        }
        let media_type = headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|raw| raw.split(';').next())
            .map(|media_type| media_type.trim().to_ascii_lowercase());
        if !media_type.is_some_and(|media_type| accepted.contains(&media_type.as_str())) {
            return json_error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "invalid_request_error",
                "Content-Type must be application/json",
            );
        }
    }
    next.run(request).await
}

/// Checks one Host header value. The port is dropped first, and IPv6 literals
/// are compared without their brackets.
fn host_allowed(value: &http::HeaderValue) -> bool {
    let Ok(raw) = value.to_str() else {
        return false;
    };
    let host = if let Some(bracketed) = raw.strip_prefix('[') {
        bracketed.split_once(']').map_or("", |(host, _)| host)
    } else if raw.matches(':').count() == 1 {
        raw.split_once(':').map_or(raw, |(host, _)| host)
    } else {
        raw
    };
    ALLOWED_HOSTS
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
}

#[derive(Clone)]
struct AppState {
    registry: Arc<Registry>,
    monitor: Option<MonitorHandle>,
    native_responses: Option<Arc<CodexNativeBackend>>,
    chat_completions: Option<Arc<ChatCompletionsBackend>>,
    images: Option<Arc<CodexImagesBackend>>,
    transcriptions: Option<Arc<CodexTranscriptionBackend>>,
    backends: Arc<BackendSelector>,
    claude: Arc<ClaudeUpstream>,
    upstreams: Upstreams,
    /// Roamgate's account pool, when the proxy serves it: Claude models go
    /// to its members instead of the one Claude passthrough.
    pool: Option<Arc<crate::pool::Pool>>,
}

async fn handler_monitor(
    State(state): State<Arc<AppState>>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
) -> Response {
    let Some(axum::Extension(axum::extract::ConnectInfo(peer))) = peer else {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Monitor access requires a local connection",
        );
    };
    if !peer.ip().to_canonical().is_loopback() {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Monitor access requires a local connection",
        );
    }
    match &state.monitor {
        Some(monitor) => (
            [(http::header::CACHE_CONTROL, "no-store")],
            Json(crate::monitor::snapshot::MonitorResponse::from(
                monitor.snapshot(),
            )),
        )
            .into_response(),
        None => json_error(
            StatusCode::NOT_FOUND,
            "not_found_error",
            "Monitor collection is disabled",
        ),
    }
}

/// The proxy is up; which build it runs, its process and whether it serves
/// Roamgate's pool, for Roamgate's supervisor.
async fn healthz(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "build": crate::handover::build(),
        "pid": std::process::id(),
        "pool": state.pool.as_ref().map(|pool| pool.names()),
    }))
}

/// `POST /control/drain` (loopback only): stop accepting, finish the
/// requests in flight, exit. Roamgate's supervisor asks it of the proxy a
/// new binary's replaces where the port cannot be shared.
async fn handler_drain(
    peer: Option<axum::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
) -> Response {
    let local = peer.is_some_and(|axum::Extension(axum::extract::ConnectInfo(peer))| {
        peer.ip().to_canonical().is_loopback()
    });
    if !local {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Drain requires a local connection",
        );
    }
    crate::handover::drain().notify_one();
    Json(json!({ "draining": true })).into_response()
}

#[derive(serde::Deserialize)]
struct ModelsQuery {
    limit: Option<usize>,
    #[serde(default)]
    include_capabilities: bool,
}

/// Claude's input window when the proxy passes Claude ids through to
/// Anthropic: 1M natively for every current model, Claude Code included,
/// except Haiku 4.5, which has 200k. Bare `haiku` gets the smaller one: a
/// client that compacts early only loses a little, one that overflows fails.
fn anthropic_context_window(model: &str) -> u32 {
    let model = crate::registry::normalize_incoming_model(model).to_ascii_lowercase();
    if model == "haiku" || model.starts_with("claude-haiku-4") {
        200_000
    } else {
        1_000_000
    }
}

/// The input window to advertise for a listed model, so a client that
/// compacts from discovery (maki) compacts the way the model's own harness
/// does. A Claude id gets Claude's own window while the proxy sends Claude ids
/// to Anthropic, and otherwise the window of the Codex model it stands for.
/// Codex models get the window Codex itself works with (its catalog window
/// times its effective percent), not the far larger API maximum public
/// catalogs list. Unknown: left out.
fn advertised_context_window(model: &str, provider: &str, claude_backend: bool) -> Option<u32> {
    let claude_id = crate::backend::is_claude_model(model);
    if claude_id && claude_backend {
        return Some(anthropic_context_window(model));
    }
    if provider != "codex" {
        return None;
    }
    let resolved;
    let base = if claude_id {
        resolved =
            crate::providers::codex::translate::model_allowlist::resolve_model_request(model).model;
        resolved.as_str()
    } else {
        model
    };
    let base = base
        .strip_suffix("-ultrafast")
        .or_else(|| base.strip_suffix("-fast"))
        .unwrap_or(base);
    crate::providers::codex::translate::model_catalog::catalog_model(base)?
        .effective_context_window()
}

/// Anthropic-shaped model listing so Claude Code's gateway model discovery
/// (`CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`) finds the proxy's models.
/// Claude Code only adds entries whose id starts with `claude` or `anthropic`,
/// so the Anthropic-style aliases are what surface in its `/model` picker;
/// raw provider ids are still listed for other Anthropic-compatible clients.
/// Named upstreams follow: `<upstream>/<model>` for every model they serve, and
/// the bare name when it routes to that upstream. Discovered lists are
/// refreshed here, lazily, at most once per discovery interval.
async fn handler_models(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ModelsQuery>,
) -> Json<serde_json::Value> {
    let claude_backend = state.backends.snapshot().current == Backend::Claude;
    let mut data: Vec<Value> = state
        .registry
        .all_supported_models()
        .into_iter()
        .map(|(model, provider)| {
            let mut entry = json!({
                "type": "model",
                "object": "model",
                "id": model,
                "display_name": format!("{model} ({provider})"),
            });
            if let Some(window) = advertised_context_window(&model, &provider, claude_backend) {
                entry["max_input_tokens"] = json!(window);
            }
            entry
        })
        .collect();
    if !state.upstreams.is_empty() {
        state.upstreams.refresh_stale().await;
        data.extend(
            state
                .upstreams
                .model_entries(|model| claimed_by_provider(&state.registry, model))
                .into_iter()
                .map(|(model, upstream)| {
                    json!({
                        "type": "model",
                        "object": "model",
                        "id": model,
                        "display_name": format!("{model} ({upstream})"),
                    })
                }),
        );
    }
    let has_more = query.limit.is_some_and(|limit| data.len() > limit);
    if let Some(limit) = query.limit {
        data.truncate(limit);
    }
    let mut response = json!({
        "object": "list",
        "data": data,
        "has_more": has_more,
        "first_id": data.first().and_then(|entry| entry.get("id")).cloned(),
        "last_id": data.last().and_then(|entry| entry.get("id")).cloned(),
    });
    if query.include_capabilities {
        let serving_provider = state.registry.provider("antigravity");
        let mut capability = serving_provider
            .as_ref()
            .and_then(|provider| provider.local_capability())
            .unwrap_or_else(crate::providers::antigravity::capability);
        capability["enabled"] = json!(serving_provider.is_some());
        response["capabilities"] =
            json!({"schema_version":1,"providers":{"antigravity":capability}});
    }
    Json(response)
}

async fn handler_messages(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    dispatch_request(state, req, false, false).await
}

async fn handler_count_tokens(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    dispatch_request(state, req, true, false).await
}

async fn handler_transcription(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let started_at = Instant::now();
    let log = create_logger("server");
    let req_id = Uuid::new_v4().to_string();
    let headers = req.headers().clone();
    log.info(
        "request",
        Some(Map::from_iter([
            ("reqId".to_string(), json!(&req_id)),
            ("method".to_string(), json!("POST")),
            ("path".to_string(), json!("/v1/audio/transcriptions")),
            ("query".to_string(), json!({})),
        ])),
    );
    let session_id = native_session_id(&headers);
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.request_started(
            &req_id,
            session_id.clone(),
            None,
            EndpointKind::Transcriptions,
        );
        monitor.provider_selected(&req_id, "codex", "codex-transcribe", None);
    }
    let request_guard = RequestMonitorGuard::new(state.monitor.clone(), req_id.clone());
    if req.uri().query().is_some() {
        let response = transcription_error_response(TranscriptionRequestError::invalid(
            "Transcription endpoint does not accept query parameters",
            None,
        ));
        log_native_request_completed(
            &log,
            &req_id,
            "transcriptions",
            Some("codex-transcribe"),
            response.status(),
            started_at,
        );
        return monitor_response_body(response, request_guard);
    }
    let content_type = headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !content_type.starts_with("multipart/form-data") {
        let response = transcription_error_response(TranscriptionRequestError {
            status: StatusCode::UNSUPPORTED_MEDIA_TYPE,
            message: "Transcription request must use multipart/form-data".to_string(),
            param: None,
            code: "unsupported_media_type",
        });
        log_native_request_completed(
            &log,
            &req_id,
            "transcriptions",
            Some("codex-transcribe"),
            response.status(),
            started_at,
        );
        return monitor_response_body(response, request_guard);
    }
    let mut multipart = match Multipart::from_request(req, &()).await {
        Ok(multipart) => multipart,
        Err(error) => {
            let status = axum::response::IntoResponse::into_response(error).status();
            let response = transcription_error_response(TranscriptionRequestError {
                status: if status == StatusCode::PAYLOAD_TOO_LARGE {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                },
                message: if status == StatusCode::PAYLOAD_TOO_LARGE {
                    "Transcription request exceeded the size limit".to_string()
                } else {
                    "Invalid multipart transcription request".to_string()
                },
                param: None,
                code: if status == StatusCode::PAYLOAD_TOO_LARGE {
                    "request_too_large"
                } else {
                    "invalid_multipart"
                },
            });
            log_native_request_completed(
                &log,
                &req_id,
                "transcriptions",
                Some("codex-transcribe"),
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let mut audio = None;
    let mut filename = None;
    let mut audio_content_type = None;
    let mut language = None;
    while let Some(field) = match multipart.next_field().await {
        Ok(field) => field,
        Err(_) => {
            let response = transcription_error_response(TranscriptionRequestError::invalid(
                "Invalid multipart transcription request",
                None,
            ));
            return monitor_response_body(response, request_guard);
        }
    } {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                if audio.is_some() {
                    let response =
                        transcription_error_response(TranscriptionRequestError::invalid(
                            "Transcription request must contain one 'file' field",
                            Some("file"),
                        ));
                    return monitor_response_body(response, request_guard);
                }
                filename = field.file_name().map(str::to_string);
                audio_content_type = field.content_type().map(str::to_string);
                audio = match field.bytes().await {
                    Ok(bytes) => Some(bytes),
                    Err(_) => {
                        let response =
                            transcription_error_response(TranscriptionRequestError::invalid(
                                "Failed to read uploaded audio",
                                Some("file"),
                            ));
                        return monitor_response_body(response, request_guard);
                    }
                };
            }
            "language" => {
                language = match multipart_text(field, "language").await {
                    Ok(value) => Some(value),
                    Err(error) => {
                        return monitor_response_body(
                            transcription_error_response(TranscriptionRequestError {
                                status: error.status,
                                message: error.message,
                                param: error.param,
                                code: error.code.unwrap_or("invalid_multipart"),
                            }),
                            request_guard,
                        );
                    }
                };
            }
            "model" => {
                if multipart_text(field, "model").await.is_err() {
                    let response =
                        transcription_error_response(TranscriptionRequestError::invalid(
                            "Invalid multipart 'model' field",
                            Some("model"),
                        ));
                    return monitor_response_body(response, request_guard);
                }
            }
            _ => {
                let response = transcription_error_response(TranscriptionRequestError::invalid(
                    format!("Unsupported multipart field '{name}'"),
                    None,
                ));
                return monitor_response_body(response, request_guard);
            }
        }
    }
    let prepared = match prepare_transcription(audio, filename, audio_content_type, language) {
        Ok(prepared) => prepared,
        Err(error) => {
            let response = transcription_error_response(error);
            log_native_request_completed(
                &log,
                &req_id,
                "transcriptions",
                Some("codex-transcribe"),
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let context = RequestContext {
        req_id: req_id.clone(),
        session_id,
        session_seq: None,
        provider: "codex".to_string(),
        traffic: None,
        monitor: state.monitor.clone(),
    };
    let response = match state.transcriptions.as_ref() {
        Some(backend) => served_by::stamp(backend.handle(prepared, context).await, "codex"),
        None => transcription_error_response(TranscriptionRequestError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "Codex transcription API is unavailable".to_string(),
            param: None,
            code: "transcriptions_api_unavailable",
        }),
    };
    log_native_request_completed(
        &log,
        &req_id,
        "transcriptions",
        Some("codex-transcribe"),
        response.status(),
        started_at,
    );
    monitor_response_body(response, request_guard)
}

async fn handler_image_generation(
    State(state): State<Arc<AppState>>,
    req: Request<Body>,
) -> Response {
    dispatch_image_request(state, req, ImageOperation::Generation).await
}

async fn handler_image_edit(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    dispatch_image_request(state, req, ImageOperation::Edit).await
}

async fn dispatch_image_request(
    state: Arc<AppState>,
    req: Request<Body>,
    operation: ImageOperation,
) -> Response {
    let started_at = Instant::now();
    let log = create_logger("server");
    let req_id = Uuid::new_v4().to_string();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let path = uri.path().to_string();
    log.info(
        "request",
        Some(Map::from_iter([
            ("reqId".to_string(), json!(&req_id)),
            ("method".to_string(), json!("POST")),
            ("path".to_string(), json!(&path)),
            ("query".to_string(), json!(redacted_query(&uri))),
        ])),
    );
    let session_id = native_session_id(&headers);
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.request_started(&req_id, session_id.clone(), None, EndpointKind::Images);
    }
    let request_guard = RequestMonitorGuard::new(state.monitor.clone(), req_id.clone());

    if uri.query().is_some() {
        let response = image_error_response(ImageRequestError {
            status: StatusCode::BAD_REQUEST,
            message: "Image endpoints do not accept query parameters".to_string(),
            param: None,
            code: Some("invalid_request"),
        });
        log_native_request_completed(
            &log,
            &req_id,
            operation.label(),
            None,
            response.status(),
            started_at,
        );
        return monitor_response_body(response, request_guard);
    }
    let content_type = headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let prepared = if content_type.starts_with("application/json") {
        let limit = match operation {
            ImageOperation::Generation => MAX_GENERATION_REQUEST_BYTES,
            ImageOperation::Edit => MAX_EDIT_REQUEST_BYTES,
        };
        let body = match axum::body::to_bytes(req.into_body(), limit).await {
            Ok(body) => body,
            Err(_) => {
                let response = image_error_response(ImageRequestError {
                    status: StatusCode::PAYLOAD_TOO_LARGE,
                    message: "Image request exceeded the size limit".to_string(),
                    param: None,
                    code: Some("request_too_large"),
                });
                log_native_request_completed(
                    &log,
                    &req_id,
                    operation.label(),
                    None,
                    response.status(),
                    started_at,
                );
                return monitor_response_body(response, request_guard);
            }
        };
        prepare_json_request(operation, &body)
    } else if operation == ImageOperation::Edit && content_type.starts_with("multipart/form-data") {
        let multipart = match Multipart::from_request(req, &()).await {
            Ok(multipart) => multipart,
            Err(_) => {
                let response = image_error_response(ImageRequestError {
                    status: StatusCode::BAD_REQUEST,
                    message: "Invalid multipart image edit request".to_string(),
                    param: None,
                    code: Some("invalid_multipart"),
                });
                log_native_request_completed(
                    &log,
                    &req_id,
                    operation.label(),
                    None,
                    response.status(),
                    started_at,
                );
                return monitor_response_body(response, request_guard);
            }
        };
        parse_multipart_image_edit(multipart).await
    } else {
        let response = image_error_response(ImageRequestError {
            status: StatusCode::UNSUPPORTED_MEDIA_TYPE,
            message: if operation == ImageOperation::Edit {
                "Image edit request must use application/json or multipart/form-data".to_string()
            } else {
                "Image generation request must use application/json".to_string()
            },
            param: None,
            code: Some("unsupported_media_type"),
        });
        log_native_request_completed(
            &log,
            &req_id,
            operation.label(),
            None,
            response.status(),
            started_at,
        );
        return monitor_response_body(response, request_guard);
    };
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            let response = image_error_response(error);
            log_native_request_completed(
                &log,
                &req_id,
                operation.label(),
                None,
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let model = prepared.model.clone();
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.provider_selected(&req_id, "codex", &model, None);
    }
    let context = RequestContext {
        req_id: req_id.clone(),
        session_id,
        session_seq: None,
        provider: "codex".to_string(),
        traffic: None,
        monitor: state.monitor.clone(),
    };
    let response = match state.images.as_ref() {
        Some(backend) => {
            served_by::stamp(backend.handle(operation, prepared, context).await, "codex")
        }
        None => image_error_response(ImageRequestError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "Codex Images API is unavailable".to_string(),
            param: None,
            code: Some("images_api_unavailable"),
        }),
    };
    log_native_request_completed(
        &log,
        &req_id,
        operation.label(),
        Some(&model),
        response.status(),
        started_at,
    );
    monitor_response_body(response, request_guard)
}

async fn parse_multipart_image_edit(
    mut multipart: Multipart,
) -> Result<crate::providers::codex::images::PreparedImageRequest, ImageRequestError> {
    let mut input = MultipartEditInput::default();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ImageRequestError {
            status: StatusCode::BAD_REQUEST,
            message: "Invalid multipart image edit request".to_string(),
            param: None,
            code: Some("invalid_multipart"),
        })?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "image" | "image[]" => {
                let bytes = field.bytes().await.map_err(|_| ImageRequestError {
                    status: StatusCode::BAD_REQUEST,
                    message: "Failed to read uploaded image".to_string(),
                    param: Some("image"),
                    code: Some("invalid_image"),
                })?;
                input.images.push(UploadedImage {
                    bytes, // EFFICIENCY: field.bytes() already returns owned Bytes, avoid to_vec() copy
                });
            }
            "prompt" => {
                input.prompt = Some(multipart_text(field, "prompt").await?);
            }
            "model" => {
                input.model = Some(multipart_text(field, "model").await?);
            }
            "background" => {
                input.background = Some(multipart_text(field, "background").await?);
            }
            "quality" => {
                input.quality = Some(multipart_text(field, "quality").await?);
            }
            "size" => {
                input.size = Some(multipart_text(field, "size").await?);
            }
            "n" => {
                let raw = multipart_text(field, "n").await?;
                input.n = Some(raw.parse::<u8>().map_err(|_| ImageRequestError {
                    status: StatusCode::BAD_REQUEST,
                    message: "'n' must be an integer between 1 and 10".to_string(),
                    param: Some("n"),
                    code: Some("invalid_request"),
                })?);
            }
            "mask" => {
                return Err(ImageRequestError {
                    status: StatusCode::BAD_REQUEST,
                    message: "Image masks are not supported by the Codex image backend".to_string(),
                    param: Some("mask"),
                    code: Some("unsupported_parameter"),
                });
            }
            _ => {
                return Err(ImageRequestError {
                    status: StatusCode::BAD_REQUEST,
                    message: format!("Unsupported multipart field '{name}'"),
                    param: None,
                    code: Some("unsupported_parameter"),
                });
            }
        }
    }
    prepare_multipart_edit(input)
}

async fn multipart_text(
    field: axum::extract::multipart::Field<'_>,
    param: &'static str,
) -> Result<String, ImageRequestError> {
    field.text().await.map_err(|_| ImageRequestError {
        status: StatusCode::BAD_REQUEST,
        message: format!("Invalid multipart '{param}' field"),
        param: Some(param),
        code: Some("invalid_multipart"),
    })
}

async fn handler_responses(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let started_at = Instant::now();
    let log = create_logger("server");
    let req_id = Uuid::new_v4().to_string();
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let path = uri.path().to_string();
    let query = redacted_query(&uri);
    log.info(
        "request",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(&req_id)),
            ("method".to_string(), json!(method.as_str())),
            ("path".to_string(), json!(&path)),
            ("query".to_string(), json!(&query)),
        ])),
    );

    let session_id = native_session_id(&headers);
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.request_started(&req_id, session_id.clone(), None, EndpointKind::Responses);
    }
    let request_guard = RequestMonitorGuard::new(state.monitor.clone(), req_id.clone());
    let body_bytes = match axum::body::to_bytes(req.into_body(), MAX_OPENAI_REQUEST_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            let response = openai_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "invalid_request_error",
                "Request body exceeded the size limit".to_string(),
                None,
                Some("request_too_large"),
            );
            log_native_request_completed(
                &log,
                &req_id,
                "responses",
                None,
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let body: Value = match parse_native_json_body(&body_bytes) {
        Ok(body) => body,
        Err(response) => {
            log_native_request_completed(
                &log,
                &req_id,
                "responses",
                None,
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let (requested_model, normalized_model) = match extract_model(&body) {
        Ok(model) => model,
        Err(error) => return monitor_response_body(error.response(), request_guard),
    };
    let now = current_millis();
    let session_state = session::existing_session(session_id.as_deref(), now);
    let affinity = session_state
        .as_ref()
        .and_then(|session| session.affinity_provider.as_ref());
    let Some(provider) = state
        .registry
        .provider_for_model(&normalized_model, affinity)
    else {
        let response = OpenAiError::invalid(
            format!(
                "Unknown model \"{normalized_model}\". {}",
                state.registry.unknown_model_message()
            ),
            Some("model"),
        )
        .response();
        return monitor_response_body(response, request_guard);
    };
    let parsed = if provider.name() == "codex" {
        if let Err(response) = validate_native_request_model(&body) {
            return monitor_response_body(response, request_guard);
        }
        None
    } else {
        match parse_request(
            OpenAiSurface::Responses,
            body.clone(),
            provider.name(),
            session_id.as_deref(),
        ) {
            Ok(parsed) => Some(parsed),
            Err(error) => return monitor_response_body(error.response(), request_guard),
        }
    };
    if provider.name() != "codex"
        && let Some(session_id) = session_id.as_deref()
    {
        crate::providers::codex::clear_session_compaction(session_id);
    }
    let current = session::record_session_request(
        session_id.as_deref(),
        session_state.as_ref(),
        provider.name(),
        &normalized_model,
        now,
    );
    let effort = parsed
        .as_ref()
        .and_then(|parsed| {
            parsed
                .messages
                .extra
                .get("output_config")
                .and_then(|value| value.get("effort"))
                .and_then(Value::as_str)
        })
        .or_else(|| body.pointer("/reasoning/effort").and_then(Value::as_str))
        .map(str::to_string);
    if let Some(monitor) = state.monitor.as_ref() {
        if let Some(current) = current.as_ref() {
            monitor.session_sequence_resolved(&req_id, current.seq);
        }
        monitor.provider_selected(&req_id, provider.name(), &normalized_model, effort);
    }
    let traffic = create_traffic_capture(TrafficCaptureOptions {
        req_id: req_id.clone(),
        session_id: session_id.clone(),
        session_seq: current.as_ref().map(|session| session.seq),
        provider: Some(provider.name().to_string()),
        state_dir_override: None,
    })
    .map(Arc::new);
    if let Some(capture) = traffic.as_ref() {
        if let Some(monitor) = state.monitor.as_ref() {
            monitor.traffic_capture_path(&req_id, capture.root().to_path_buf());
        }
        capture.write_json(
            "000-metadata",
            &json!({
                "reqId": &req_id,
                "sessionId": &session_id,
                "sessionSeq": current.as_ref().map(|session| session.seq),
                "kind": "responses",
                "provider": provider.name(),
                "model": &normalized_model,
                "requestedModel": &requested_model,
                "method": method.as_str(),
                "path": &path,
                "query": &query,
                "headers": headers_to_record(&headers),
            }),
        );
        capture.write_json("010-openai-responses-request", &body);
        if let Some(parsed) = parsed.as_ref() {
            capture.write_json(
                "015-anthropic-request",
                &serde_json::to_value(&parsed.messages).unwrap_or_else(|_| json!({})),
            );
        }
    }
    let context = RequestContext {
        req_id: req_id.clone(),
        session_id,
        session_seq: current.map(|session| session.seq),
        provider: provider.name().to_string(),
        traffic: traffic.clone(),
        monitor: state.monitor.clone(),
    };
    let response = if let Some(parsed) = parsed {
        match provider
            .generate_anthropic_stream(parsed.messages, context)
            .await
        {
            Ok(generation) => {
                if let Some(capture) = traffic.as_ref() {
                    capture.write_json(
                        "016-model-resolution",
                        &json!({"requestedModel":requested_model,"resolvedModel":generation.resolved_model}),
                    );
                }
                match render_openai_response(
                    OpenAiSurface::Responses,
                    generation,
                    parsed.stream,
                    parsed.include_usage,
                    parsed.response_metadata,
                    traffic.clone(),
                )
                .await
                {
                    Ok(response) => response,
                    Err(error) => error.response(),
                }
            }
            Err(error) => OpenAiError::from(error).response(),
        }
    } else {
        match state.native_responses.as_ref() {
            Some(backend) => backend.handle(body, context).await,
            None => openai_error(
                StatusCode::NOT_FOUND,
                "not_found_error",
                "Native Responses API is disabled",
                None,
                None,
            ),
        }
    };
    log_routed_openai_request_completed(
        &log,
        &req_id,
        "responses",
        provider.name(),
        Some(&normalized_model),
        response.status(),
        started_at,
    );
    monitor_response_body(served_by::stamp(response, provider.name()), request_guard)
}

async fn handler_chat_completions(
    State(state): State<Arc<AppState>>,
    req: Request<Body>,
) -> Response {
    let started_at = Instant::now();
    let log = create_logger("server");
    let req_id = Uuid::new_v4().to_string();
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let path = uri.path().to_string();
    let query = redacted_query(&uri);
    log.info(
        "request",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(&req_id)),
            ("method".to_string(), json!(method.as_str())),
            ("path".to_string(), json!(&path)),
            ("query".to_string(), json!(&query)),
        ])),
    );

    let session_id = native_session_id(&headers);
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.request_started(
            &req_id,
            session_id.clone(),
            None,
            EndpointKind::ChatCompletions,
        );
    }
    let request_guard = RequestMonitorGuard::new(state.monitor.clone(), req_id.clone());
    let body_bytes = match axum::body::to_bytes(req.into_body(), MAX_OPENAI_REQUEST_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            let response = openai_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "invalid_request_error",
                "Request body exceeded the size limit".to_string(),
                None,
                Some("request_too_large"),
            );
            log_native_request_completed(
                &log,
                &req_id,
                "chat_completions",
                None,
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let body = match parse_native_json_body(&body_bytes) {
        Ok(body) => body,
        Err(response) => {
            log_native_request_completed(
                &log,
                &req_id,
                "chat_completions",
                None,
                response.status(),
                started_at,
            );
            return monitor_response_body(response, request_guard);
        }
    };
    let (requested_model, normalized_model) = match extract_model(&body) {
        Ok(model) => model,
        Err(error) => return monitor_response_body(error.response(), request_guard),
    };
    let now = current_millis();
    let session_state = session::existing_session(session_id.as_deref(), now);
    let affinity = session_state
        .as_ref()
        .and_then(|session| session.affinity_provider.as_ref());
    let Some(provider) = state
        .registry
        .provider_for_model(&normalized_model, affinity)
    else {
        let response = OpenAiError::invalid(
            format!(
                "Unknown model \"{normalized_model}\". {}",
                state.registry.unknown_model_message()
            ),
            Some("model"),
        )
        .response();
        return monitor_response_body(response, request_guard);
    };
    let (translated, parsed) = if provider.name() == "codex" {
        let translated = match translate_request(body.clone()) {
            Ok(translated) => translated,
            Err(error) => return monitor_response_body(error.response(), request_guard),
        };
        (Some(translated), None)
    } else {
        let parsed = match parse_request(
            OpenAiSurface::ChatCompletions,
            body.clone(),
            provider.name(),
            session_id.as_deref(),
        ) {
            Ok(parsed) => parsed,
            Err(error) => return monitor_response_body(error.response(), request_guard),
        };
        (None, Some(parsed))
    };
    if provider.name() != "codex"
        && let Some(session_id) = session_id.as_deref()
    {
        crate::providers::codex::clear_session_compaction(session_id);
    }
    let current = session::record_session_request(
        session_id.as_deref(),
        session_state.as_ref(),
        provider.name(),
        &normalized_model,
        now,
    );
    let effort = translated
        .as_ref()
        .and_then(|translated| translated.effort.clone())
        .or_else(|| {
            parsed.as_ref().and_then(|parsed| {
                parsed
                    .messages
                    .extra
                    .get("output_config")
                    .and_then(|value| value.get("effort"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        });
    if let Some(monitor) = state.monitor.as_ref() {
        if let Some(current) = current.as_ref() {
            monitor.session_sequence_resolved(&req_id, current.seq);
        }
        monitor.provider_selected(&req_id, provider.name(), &normalized_model, effort.clone());
    }
    let traffic = create_traffic_capture(TrafficCaptureOptions {
        req_id: req_id.clone(),
        session_id: session_id.clone(),
        session_seq: current.as_ref().map(|session| session.seq),
        provider: Some(provider.name().to_string()),
        state_dir_override: None,
    })
    .map(Arc::new);
    if let Some(capture) = traffic.as_ref() {
        if let Some(monitor) = state.monitor.as_ref() {
            monitor.traffic_capture_path(&req_id, capture.root().to_path_buf());
        }
        capture.write_json(
            "000-metadata",
            &json!({
                "reqId": &req_id,
                "sessionId": &session_id,
                "sessionSeq": current.as_ref().map(|session| session.seq),
                "kind": "chat_completions",
                "provider": provider.name(),
                "model": &normalized_model,
                "requestedModel": &requested_model,
                "effort": &effort,
                "method": method.as_str(),
                "path": &path,
                "query": &query,
                "headers": headers_to_record(&headers),
            }),
        );
        capture.write_json("010-openai-chat-completions-request", &body);
        if let Some(translated) = translated.as_ref() {
            capture.write_json("020-upstream-request", &translated.upstream);
        }
        if let Some(parsed) = parsed.as_ref() {
            capture.write_json(
                "015-anthropic-request",
                &serde_json::to_value(&parsed.messages).unwrap_or_else(|_| json!({})),
            );
        }
    }
    let context = RequestContext {
        req_id: req_id.clone(),
        session_id,
        session_seq: current.map(|session| session.seq),
        provider: provider.name().to_string(),
        traffic: traffic.clone(),
        monitor: state.monitor.clone(),
    };
    let response = if let Some(translated) = translated {
        match state.chat_completions.as_ref() {
            Some(backend) => backend.handle(translated, context).await,
            None => openai_error(
                StatusCode::NOT_FOUND,
                "not_found_error",
                "Chat Completions API is disabled",
                None,
                None,
            ),
        }
    } else {
        let parsed = parsed.expect("non-Codex request was parsed");
        match provider
            .generate_anthropic_stream(parsed.messages, context)
            .await
        {
            Ok(generation) => {
                if let Some(capture) = traffic.as_ref() {
                    capture.write_json(
                        "016-model-resolution",
                        &json!({"requestedModel":requested_model,"resolvedModel":generation.resolved_model}),
                    );
                }
                match render_openai_response(
                    OpenAiSurface::ChatCompletions,
                    generation,
                    parsed.stream,
                    parsed.include_usage,
                    parsed.response_metadata,
                    traffic.clone(),
                )
                .await
                {
                    Ok(response) => response,
                    Err(error) => error.response(),
                }
            }
            Err(error) => OpenAiError::from(error).response(),
        }
    };
    log_routed_openai_request_completed(
        &log,
        &req_id,
        "chat_completions",
        provider.name(),
        Some(&normalized_model),
        response.status(),
        started_at,
    );
    monitor_response_body(served_by::stamp(response, provider.name()), request_guard)
}

fn native_session_id(headers: &http::HeaderMap) -> Option<String> {
    [
        "x-claude-code-session-id",
        "session_id",
        "x-client-request-id",
    ]
    .into_iter()
    .find_map(|name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

#[allow(clippy::result_large_err)]
fn parse_native_json_body(body: &[u8]) -> Result<Value, Response> {
    if body.is_empty() {
        return Err(openai_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "Invalid JSON: empty body",
            None,
            Some("invalid_json"),
        ));
    }
    serde_json::from_slice(body).map_err(|error| {
        openai_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            format!("Invalid JSON: {error}"),
            None,
            Some("invalid_json"),
        )
    })
}

fn log_routed_openai_request_completed(
    log: &Logger,
    req_id: &str,
    endpoint: &str,
    provider: &str,
    model: Option<&str>,
    status: StatusCode,
    started_at: Instant,
) {
    log.info(
        "request_completed",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(req_id)),
            ("endpoint".to_string(), json!(endpoint)),
            ("provider".to_string(), json!(provider)),
            ("model".to_string(), json!(model)),
            ("countTokens".to_string(), json!(false)),
            ("status".to_string(), json!(status.as_u16())),
            ("ms".to_string(), json!(started_at.elapsed().as_millis())),
        ])),
    );
}

fn log_native_request_completed(
    log: &Logger,
    req_id: &str,
    endpoint: &str,
    model: Option<&str>,
    status: StatusCode,
    started_at: Instant,
) {
    log.info(
        "request_completed",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(req_id)),
            ("endpoint".to_string(), json!(endpoint)),
            ("provider".to_string(), json!("codex")),
            ("model".to_string(), json!(model)),
            ("countTokens".to_string(), json!(false)),
            ("status".to_string(), json!(status.as_u16())),
            ("ms".to_string(), json!(started_at.elapsed().as_millis())),
        ])),
    );
}

fn antigravity_context_error(
    _model: &str,
    _original_model: &str,
    _headers: &http::HeaderMap,
) -> Option<&'static str> {
    None
}

fn has_identity_header(headers: &http::HeaderMap) -> bool {
    use crate::request_identity::{
        CLAUDE_AGENT_HEADER, CLAUDE_PARENT_AGENT_HEADER, CLAUDE_SESSION_HEADER,
    };
    [
        CLAUDE_SESSION_HEADER,
        CLAUDE_AGENT_HEADER,
        CLAUDE_PARENT_AGENT_HEADER,
    ]
    .into_iter()
    .any(|name| headers.contains_key(name))
}

/// A conversation key for a client that sends no session header: a digest of
/// the system prompt and the first user message, the two parts that stay the
/// same for every turn of one conversation. Only their text counts, so cache
/// markers a client moves from turn to turn do not change the key. None when
/// there is no first user message to anchor it.
fn derived_session_id(body: &crate::anthropic::schema::MessagesRequest) -> Option<String> {
    use sha2::{Digest, Sha256};

    fn texts(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(text) => out.push(text.clone()),
            Value::Array(items) => items.iter().for_each(|item| texts(item, out)),
            Value::Object(block) => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    out.push(text.to_string());
                } else if let Some(content) = block.get("content") {
                    texts(content, out);
                }
            }
            _ => {}
        }
    }

    let first_user = body
        .messages
        .iter()
        .find(|message| message.role == "user")?;
    let mut parts = Vec::new();
    if let Some(system) = body.extra.get("system") {
        texts(system, &mut parts);
    }
    parts.push(String::from("\u{0}user\u{0}"));
    texts(&first_user.content, &mut parts);
    let mut hasher = Sha256::new();
    for part in &parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    let digest = hasher.finalize();
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(format!("derived-{hex}"))
}

/// `pool_step`: a request the pool sends to one of its model steps, already
/// judged by the pool: none of the session's backend rules or failovers.
fn dispatch_request(
    state: Arc<AppState>,
    req: Request<Body>,
    count_tokens: bool,
    pool_step: bool,
) -> std::pin::Pin<Box<dyn Future<Output = Response> + Send>> {
    Box::pin(dispatch_request_inner(state, req, count_tokens, pool_step))
}

async fn dispatch_request_inner(
    state: Arc<AppState>,
    req: Request<Body>,
    count_tokens: bool,
    pool_step: bool,
) -> Response {
    let started_at = Instant::now();
    let log = create_logger("server");
    let req_id = Uuid::new_v4().to_string();
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let mut conversation_identity = (!count_tokens)
        .then(|| ConversationIdentity::from_headers(&headers))
        .flatten();
    let path = uri.path().to_string();
    let query = redacted_query(&uri);
    let endpoint = if count_tokens {
        EndpointKind::CountTokens
    } else {
        EndpointKind::Messages
    };
    log.info(
        "request",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(&req_id)),
            ("method".to_string(), json!(method.as_str())),
            ("path".to_string(), json!(&path)),
            ("query".to_string(), json!(&query)),
        ])),
    );
    let mut session_id = req
        .headers()
        .get("x-claude-code-session-id")
        .and_then(|value| value.to_str().ok())
        .map(std::string::ToString::to_string);
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.request_started(&req_id, session_id.clone(), None, endpoint);
    }
    let request_guard = RequestMonitorGuard::new(state.monitor.clone(), req_id.clone());
    let now = current_millis();
    let body_bytes = match axum::body::to_bytes(req.into_body(), MAX_ANTHROPIC_REQUEST_BYTES).await
    {
        Ok(bytes) => bytes,
        Err(_) => {
            let response = json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request_too_large",
                "Request body exceeded the size limit",
            );
            log_request_completed(
                &log,
                RequestLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    status: response.status(),
                    started_at,
                },
            );
            let (response, details) = record_failed_response(
                &log,
                FailedResponseLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    started_at,
                },
                response,
            )
            .await;
            monitor_failed(
                state.monitor.as_ref(),
                &req_id,
                Some(response.status()),
                details
                    .as_ref()
                    .map(|details| details.message.as_str())
                    .unwrap_or("Invalid JSON"),
            );
            return with_request_id(response, &req_id);
        }
    };

    let mut body: crate::anthropic::schema::MessagesRequest = match parse_json_body(&body_bytes) {
        Ok(body) => body,
        Err(response) => {
            let status = response.status();
            log_request_completed(
                &log,
                RequestLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    status: response.status(),
                    started_at,
                },
            );
            let (response, details) = record_failed_response(
                &log,
                FailedResponseLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    started_at,
                },
                *response,
            )
            .await;
            monitor_failed(
                state.monitor.as_ref(),
                &req_id,
                Some(status),
                details
                    .as_ref()
                    .map(|details| details.message.as_str())
                    .unwrap_or("Invalid JSON"),
            );
            return with_request_id(response, &req_id);
        }
    };

    if let Some(switch) = state.backends.retry_codex_if_due() {
        create_logger("backend").info(
            "backend switched",
            Some(Map::from_iter([
                ("backend".to_string(), json!(switch.current.as_str())),
                ("reason".to_string(), json!("retry_codex")),
            ])),
        );
    }
    let session_allowed = state.backends.allowed_for(session_id.as_deref());
    // Named upstreams come first: their models never reach the selector or
    // the registry.
    if let Some(route) = body.model.as_deref().and_then(|model| {
        state
            .upstreams
            .route(model, |model| claimed_by_provider(&state.registry, model))
    }) {
        return dispatch_upstream(
            &state,
            UpstreamDispatch {
                route,
                req_id: &req_id,
                session_id: session_id.as_deref(),
                session_allowed: &session_allowed,
                requested_model: body.model.as_deref().unwrap_or_default(),
                headers: &headers,
                query: uri.query(),
                body: body_bytes,
                count_tokens,
            },
            request_guard,
        )
        .await;
    }
    let current_backend = state.backends.snapshot().current;
    // Only Claude models follow the global backend; any other model (gpt-*,
    // kimi, grok, ...) stays on the provider that serves it. A count_tokens
    // request for a Claude model also goes to Claude when the session may use
    // only Claude, since counting never reaches a generation backend.
    let claude_model = body.model.as_deref().is_some_and(backend::is_claude_model);
    let claude_route = claude_model
        && if count_tokens {
            current_backend == Backend::Claude || !session_allowed.contains(&Backend::Codex)
        } else {
            current_backend == Backend::Claude
        };
    if claude_model
        && !pool_step
        && let Some(pool) = state.pool.clone()
    {
        let session = session_id.clone().or_else(|| {
            (!has_identity_header(&headers))
                .then(|| derived_session_id(&body))
                .flatten()
        });
        return pool_dispatch::dispatch(
            &state,
            &pool,
            pool_dispatch::PoolRequest {
                req_id: &req_id,
                session: session.as_deref(),
                model: body.model.as_deref(),
                headers: &headers,
                query: uri.query(),
                body: body_bytes,
                count_tokens,
            },
            request_guard,
        )
        .await;
    }
    if claude_route {
        if !session_allowed.contains(&Backend::Claude) {
            let model = body.model.as_deref().unwrap_or("(none)");
            log.warn(
                "backend not allowed for session",
                Some(Map::from_iter([
                    ("reqId".to_string(), json!(&req_id)),
                    ("backend".to_string(), json!("claude")),
                ])),
            );
            monitor_failed(
                state.monitor.as_ref(),
                &req_id,
                Some(StatusCode::CONFLICT),
                backend_not_allowed_message(model, Backend::Claude),
            );
            return with_request_id(
                backend_not_allowed_response(model, Backend::Claude),
                &req_id,
            );
        }
        // The Claude path forwards the body bytes and the `model` field as the
        // client sent them. The skipped steps are listed on `forward_messages`.
        let response = if count_tokens {
            backend::forward_count_tokens(
                &state.claude,
                &req_id,
                body.model.as_deref(),
                &headers,
                uri.query(),
                body_bytes,
            )
            .await
        } else {
            backend::forward_messages(
                &state.claude,
                &req_id,
                body.model.as_deref(),
                &headers,
                uri.query(),
                body_bytes,
            )
            .await
        };
        if !count_tokens && let Some(session_id) = session_id.as_deref() {
            state
                .backends
                .record_session(session_id, Backend::Claude, body.model.as_deref());
        }
        return finish_claude_response(
            &state,
            &req_id,
            request_guard,
            state.claude.label(),
            response,
        );
    }
    // Clients other than Claude Code (maki, ...) send no session header, so
    // their requests got no prompt cache key and no continuation owner: each
    // turn could land on a cold cache and was resent whole. Give them a stable
    // key derived from what does not change within a conversation.
    // Opt-in (`codex.deriveSessionId`), and only for a request with no
    // identity header at all: a malformed one stays stateless.
    if !count_tokens
        && session_id.is_none()
        && conversation_identity.is_none()
        && !has_identity_header(&headers)
        && crate::config::derive_session_id()
        && let Some(derived) = derived_session_id(&body)
    {
        conversation_identity = Some(ConversationIdentity::Main(derived.clone()));
        session_id = Some(derived);
    }
    let raw_model = body.model.clone();

    if let Some(thread) = body.extra.remove("thread")
        && thread.get("type").and_then(Value::as_str) != Some("create")
    {
        let message = "capability_rejected: beta_header:message-threads-2026-08-12";
        let response = json_error(StatusCode::BAD_REQUEST, "invalid_request_error", message);
        log_request_completed(
            &log,
            RequestLogContext {
                req_id: &req_id,
                provider: None,
                model: None,
                count_tokens,
                status: response.status(),
                started_at,
            },
        );
        let (response, details) = record_failed_response(
            &log,
            FailedResponseLogContext {
                req_id: &req_id,
                provider: None,
                model: None,
                count_tokens,
                started_at,
            },
            response,
        )
        .await;
        monitor_failed(
            state.monitor.as_ref(),
            &req_id,
            Some(response.status()),
            details
                .as_ref()
                .map(|details| details.message.as_str())
                .unwrap_or(message),
        );
        return with_request_id(response, &req_id);
    }

    if let Some(project) = project::name_from_request(
        body.extra.get("system"),
        body.messages.iter().rev().map(|message| &message.content),
    ) && let Some(monitor) = state.monitor.as_ref()
    {
        monitor.project_resolved(&req_id, project);
    }

    let model = match body.model.as_deref() {
        Some(model) => model,
        None => {
            let response = json_error(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                format!(
                    "Missing \"model\" in request body. {}",
                    state.registry.unknown_model_message()
                ),
            );
            log_request_completed(
                &log,
                RequestLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    status: response.status(),
                    started_at,
                },
            );
            let (response, details) = record_failed_response(
                &log,
                FailedResponseLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: None,
                    count_tokens,
                    started_at,
                },
                response,
            )
            .await;
            monitor_failed(
                state.monitor.as_ref(),
                &req_id,
                Some(response.status()),
                details
                    .as_ref()
                    .map(|details| details.message.as_str())
                    .unwrap_or("Missing model"),
            );
            return with_request_id(response, &req_id);
        }
    };

    if let Some(message) = antigravity_context_error(model, model, &headers) {
        return monitor_response_body(
            json_error(StatusCode::BAD_REQUEST, "invalid_request_error", message),
            request_guard,
        );
    }
    // Retain the original selector and the one original byte buffer until the
    // effective provider (including auto-review routing) has been selected.
    let original_model = model.to_string();
    let mut normalized_model = normalize_incoming_model(model);
    body.model = Some(normalized_model.clone());
    let session_state = if let Some(session_id) = session_id.as_deref() {
        session::existing_session(Some(session_id), now)
    } else {
        None
    };
    let session_affinity = session_state
        .as_ref()
        .and_then(|state| state.affinity_provider.as_ref());
    let original_provider = state
        .registry
        .provider_for_model(&normalized_model, session_affinity);
    let configured_auto_review_model = crate::config::auto_review_model();
    let auto_review_route = original_provider.as_ref().and_then(|provider| {
        apply_auto_review_model(
            &mut body,
            count_tokens,
            configured_auto_review_model.as_deref(),
            provider.name(),
        )
    });
    if auto_review_route.is_some() {
        if let Some(message) = antigravity_context_error(
            body.model.as_deref().expect("override model"),
            &original_model,
            &headers,
        ) {
            return monitor_response_body(
                json_error(StatusCode::BAD_REQUEST, "invalid_request_error", message),
                request_guard,
            );
        }
        normalized_model = normalize_incoming_model(body.model.as_deref().expect("override model"));
        body.model = Some(normalized_model.clone());
    }

    let provider = if auto_review_route.is_some() {
        state.registry.provider_for_model(&normalized_model, None)
    } else {
        original_provider
    };

    let provider = match provider {
        Some(provider) => provider,
        None => {
            log.warn(
                "unknown model",
                Some(serde_json::Map::from_iter([
                    ("reqId".to_string(), json!(&req_id)),
                    ("model".to_string(), json!(&normalized_model)),
                ])),
            );
            let response = json_error(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                if crate::providers::antigravity::known_model(&normalized_model) {
                    "Antigravity is experimental and disabled; explicitly set CCP_ANTIGRAVITY_ENABLED=1 after configuring its own auth, then start a fresh fixed-model session".to_string()
                } else {
                    format!(
                        "Unknown model \"{normalized_model}\". {}",
                        state.registry.unknown_model_message()
                    )
                },
            );
            log_request_completed(
                &log,
                RequestLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: Some(&normalized_model),
                    count_tokens,
                    status: response.status(),
                    started_at,
                },
            );
            let (response, details) = record_failed_response(
                &log,
                FailedResponseLogContext {
                    req_id: &req_id,
                    provider: None,
                    model: Some(&normalized_model),
                    count_tokens,
                    started_at,
                },
                response,
            )
            .await;
            monitor_failed(
                state.monitor.as_ref(),
                &req_id,
                Some(response.status()),
                details
                    .as_ref()
                    .map(|details| details.message.as_str())
                    .unwrap_or("Unknown model"),
            );
            return with_request_id(response, &req_id);
        }
    };

    // Codex-path guard: a session that may not use Codex is refused rather than
    // served by Codex, whatever the model (a Claude model is the case that
    // matters: it must not be downgraded to Codex).
    if !pool_step && !session_allowed.contains(&Backend::Codex) {
        log.warn(
            "backend not allowed for session",
            Some(Map::from_iter([
                ("reqId".to_string(), json!(&req_id)),
                ("backend".to_string(), json!("codex")),
                ("model".to_string(), json!(&normalized_model)),
            ])),
        );
        let response = backend_not_allowed_response(&normalized_model, Backend::Codex);
        log_request_completed(
            &log,
            RequestLogContext {
                req_id: &req_id,
                provider: Some(provider.name()),
                model: Some(&normalized_model),
                count_tokens,
                status: response.status(),
                started_at,
            },
        );
        monitor_failed(
            state.monitor.as_ref(),
            &req_id,
            Some(response.status()),
            backend_not_allowed_message(&normalized_model, Backend::Codex),
        );
        return with_request_id(response, &req_id);
    }

    if provider.name() == "antigravity"
        && let Err(message) = crate::providers::antigravity::request::validate_raw(&body_bytes)
    {
        return monitor_response_body(
            json_error(StatusCode::BAD_REQUEST, "invalid_request_error", message),
            request_guard,
        );
    }
    body.bypass_provider_model_override = auto_review_route.is_some() && provider.name() == "codex";
    apply_auto_review_effort(&mut body, count_tokens, crate::config::auto_review_effort);

    if let Some(route) = auto_review_route.as_ref() {
        log.info(
            "auto-review route selected",
            Some(Map::from_iter([
                ("reqId".to_string(), json!(&req_id)),
                ("requestedModel".to_string(), json!(&route.requested_model)),
                ("overrideModel".to_string(), json!(&route.override_model)),
                ("provider".to_string(), json!(provider.name())),
            ])),
        );
    }

    if !count_tokens
        && auto_review_route.is_none()
        && provider.name() != "codex"
        && let Some(session_id) = session_id.as_deref()
    {
        crate::providers::codex::clear_session_compaction(session_id);
    }

    let effort = if provider.name() == "antigravity" {
        crate::providers::antigravity::request::effective_tier(&normalized_model)
            .map(str::to_string)
    } else {
        crate::providers::translate_shared::read_effort(&body)
            .ok()
            .flatten()
            .map(str::to_string)
    };
    let current = session::record_session_request_with_affinity_update(
        session_id.as_deref(),
        session_state.as_ref(),
        provider.name(),
        &normalized_model,
        auto_review_route.is_none(),
        now,
    );
    if let Some(monitor) = state.monitor.as_ref() {
        if let Some(current) = current.as_ref() {
            monitor.session_sequence_resolved(&req_id, current.seq);
        }
        monitor.provider_selected(&req_id, provider.name(), &normalized_model, effort);
    }

    let traffic = create_traffic_capture(TrafficCaptureOptions {
        req_id: req_id.clone(),
        session_id: session_id.clone(),
        session_seq: current.as_ref().map(|s| s.seq),
        provider: Some(provider.name().to_string()),
        state_dir_override: None,
    })
    .map(Arc::new);

    if let Some(capture) = traffic.as_ref() {
        if let Some(monitor) = state.monitor.as_ref() {
            monitor.traffic_capture_path(&req_id, capture.root().to_path_buf());
        }
        capture.write_json(
            "000-metadata",
            &json!({
                "reqId": &req_id,
                "sessionId": &session_id,
                "sessionSeq": current.as_ref().map(|s| s.seq),
                "kind": if count_tokens { "count_tokens" } else { "messages" },
                "provider": provider.name(),
                "model": &normalized_model,
                "method": method.as_str(),
                "path": &path,
                "query": &query,
                "headers": headers_to_record(&headers),
            }),
        );
        capture.write_json(
            "010-anthropic-request",
            &serde_json::to_value(&body).unwrap_or_else(|_| json!({})),
        );
    }

    if let Some(session_id) = session_id.as_deref()
        && !count_tokens
    {
        state
            .backends
            .record_session(session_id, Backend::Codex, raw_model.as_deref());
    }

    let context = RequestContext {
        req_id: req_id.clone(),
        session_id: session_id.clone(),
        session_seq: current.map(|s| s.seq),
        provider: provider.name().to_string(),
        traffic,
        monitor: state.monitor.clone(),
    };

    let response = if count_tokens {
        provider.handle_count_tokens(body, context).await
    } else {
        provider
            .handle_messages_with_conversation_identity(
                body,
                context,
                if auto_review_route.is_some() {
                    None
                } else {
                    conversation_identity
                },
            )
            .await
    };
    let response = served_by::stamp(response, provider.name());
    log_request_completed(
        &log,
        RequestLogContext {
            req_id: &req_id,
            provider: Some(provider.name()),
            model: Some(&normalized_model),
            count_tokens,
            status: response.status(),
            started_at,
        },
    );
    // Only a Claude model can fail over to Claude: Anthropic does not serve
    // gpt-* or any other provider's model.
    if !count_tokens
        && !pool_step
        && claude_model
        && response.status() == StatusCode::TOO_MANY_REQUESTS
        && state.claude.has_credentials(&headers)
    {
        let retry_after = response
            .headers()
            .get(http::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        // With failover off, or a session that may not use Claude, the 429 is
        // returned to the client unchanged below.
        if state
            .backends
            .fail_over_on_429(retry_after.clone(), &session_allowed)
            .is_some()
        {
            log.warn(
                "codex rate limited; failing over to claude",
                Some(Map::from_iter([
                    ("reqId".to_string(), json!(&req_id)),
                    ("retryAfter".to_string(), json!(&retry_after)),
                ])),
            );
            drop(response);
            let response = backend::forward_messages(
                &state.claude,
                &req_id,
                raw_model.as_deref(),
                &headers,
                uri.query(),
                body_bytes,
            )
            .await;
            if let Some(session_id) = session_id.as_deref() {
                state
                    .backends
                    .record_session(session_id, Backend::Claude, raw_model.as_deref());
            }
            return finish_claude_response(
                &state,
                &req_id,
                request_guard,
                state.claude.label(),
                response,
            );
        }
    }

    let status = response.status();
    if status.is_success() {
        return monitor_response_body(response, request_guard);
    }

    let (response, details) = record_failed_response(
        &log,
        FailedResponseLogContext {
            req_id: &req_id,
            provider: Some(provider.name()),
            model: Some(&normalized_model),
            count_tokens,
            started_at,
        },
        response,
    )
    .await;
    if let Some(details) = details.as_ref() {
        monitor_failed(
            state.monitor.as_ref(),
            &req_id,
            Some(status),
            details.message.as_str(),
        );
    } else {
        monitor_failed(
            state.monitor.as_ref(),
            &req_id,
            Some(status),
            format!("HTTP {}", status.as_u16()),
        );
    }
    with_request_id(response, &req_id)
}

/// True when a built-in provider serves the bare `model`; such a name never
/// routes to a named upstream without its `<upstream>/` prefix.
fn claimed_by_provider(registry: &Registry, model: &str) -> bool {
    registry
        .provider_for_model(&normalize_incoming_model(model), None)
        .is_some()
}

struct UpstreamDispatch<'a> {
    route: UpstreamRoute,
    req_id: &'a str,
    session_id: Option<&'a str>,
    session_allowed: &'a [Backend],
    requested_model: &'a str,
    headers: &'a http::HeaderMap,
    query: Option<&'a str>,
    body: axum::body::Bytes,
    count_tokens: bool,
}

/// Forwards a request routed to a named upstream. Like the Claude passthrough
/// the body goes out as sent, except that a `<upstream>/` prefix is removed
/// from `model` (the JSON is re-serialized for that, see
/// `upstream::rewrite_model_field`) and put back in the response. No Codex
/// failover and no Claude-model downgrade guard apply here.
async fn dispatch_upstream(
    state: &AppState,
    request: UpstreamDispatch<'_>,
    guard: RequestMonitorGuard,
) -> Response {
    let upstream = request.route.upstream;
    let backend = upstream.backend();
    let requested_model = request.requested_model;
    if !request.session_allowed.contains(&backend) {
        create_logger("server").warn(
            "backend not allowed for session",
            Some(Map::from_iter([
                ("reqId".to_string(), json!(request.req_id)),
                ("backend".to_string(), json!(backend.as_str())),
            ])),
        );
        monitor_failed(
            state.monitor.as_ref(),
            request.req_id,
            Some(StatusCode::CONFLICT),
            backend_not_allowed_message(requested_model, backend.clone()),
        );
        return with_request_id(
            backend_not_allowed_response(requested_model, backend),
            request.req_id,
        );
    }
    let (body, sent_model, restore_model) = match request.route.forwarded_model {
        Some(model) => match crate::upstream::rewrite_model_field(&request.body, &model) {
            Some(body) => (body, model, Some(requested_model.to_string())),
            None => {
                let response = json_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request_error",
                    "Request body must be a JSON object",
                );
                monitor_failed(
                    state.monitor.as_ref(),
                    request.req_id,
                    Some(response.status()),
                    "Request body must be a JSON object",
                );
                return with_request_id(response, request.req_id);
            }
        },
        None => (request.body, requested_model.to_string(), None),
    };
    if let Some(monitor) = state.monitor.as_ref() {
        monitor.provider_selected(
            request.req_id,
            upstream.name().to_string(),
            &sent_model,
            None,
        );
    }
    let response = backend::forward(
        upstream.http(),
        request.count_tokens,
        backend::ForwardRequest {
            req_id: request.req_id,
            model: Some(&sent_model),
            headers: request.headers,
            query: request.query,
            body,
            restore_model,
        },
    )
    .await;
    if !request.count_tokens
        && let Some(session_id) = request.session_id
    {
        state
            .backends
            .record_session(session_id, backend, Some(requested_model));
    }
    finish_claude_response(state, request.req_id, guard, upstream.name(), response)
}

fn backend_not_allowed_message(model: &str, backend: Backend) -> String {
    format!(
        "Model \"{model}\" cannot be served by {}: backend not allowed for this session",
        backend.as_str()
    )
}

fn backend_not_allowed_response(model: &str, backend: Backend) -> Response {
    json_error(
        StatusCode::CONFLICT,
        "permission_error",
        backend_not_allowed_message(model, backend),
    )
}

/// Streamed Claude responses skip the error capture that Codex failures get,
/// because their bodies are passed through as they arrive.
fn finish_claude_response(
    state: &AppState,
    req_id: &str,
    guard: RequestMonitorGuard,
    backend: &str,
    response: Response,
) -> Response {
    let response = served_by::stamp(response, backend);
    let status = response.status();
    if status.is_success() {
        return monitor_response_body(response, guard);
    }
    monitor_failed(
        state.monitor.as_ref(),
        req_id,
        Some(status),
        format!("HTTP {}", status.as_u16()),
    );
    with_request_id(response, req_id)
}

/// Header Claude Code reads to populate the `requestId` field it writes into
/// every transcript record.
const REQUEST_ID_HEADER: &str = "request-id";

/// Publish the per-request id this proxy mints. Anthropic returns `request-id`,
/// and Claude Code records it as `requestId`; without it every downstream
/// consumer that de-duplicates transcript records by request id (its own
/// parser, usage dashboards) counts each request twice, because a transcript
/// legitimately repeats a record and the id is what resolves it.
///
/// An upstream-supplied id is preserved: relabelling a real provider id with a
/// local uuid would lose the more useful value.
fn stamp_request_id(headers: &mut http::HeaderMap, req_id: &str) {
    if !headers.contains_key(REQUEST_ID_HEADER)
        && let Ok(value) = http::HeaderValue::from_str(req_id)
    {
        headers.insert(REQUEST_ID_HEADER, value);
    }
}

fn with_request_id(mut response: Response, req_id: &str) -> Response {
    stamp_request_id(response.headers_mut(), req_id);
    response
}

fn monitor_response_body(response: Response, guard: RequestMonitorGuard) -> Response {
    let status = response.status();
    let outcome = response
        .extensions()
        .get::<NativeResponseOutcome>()
        .cloned();
    let (mut parts, body) = response.into_parts();
    // Stamped on the parts before the body is streamed, so a streaming SSE
    // response carries the header too.
    stamp_request_id(&mut parts.headers, &guard.req_id);
    let stream = futures_util::stream::unfold(
        (body, guard, outcome),
        move |(mut body, mut guard, outcome)| async move {
            match body.frame().await {
                Some(Ok(frame)) => Some((Ok(frame), (body, guard, outcome))),
                Some(Err(err)) => {
                    guard.failed(status, err.to_string());
                    Some((Err(err), (body, guard, outcome)))
                }
                None => {
                    if let Some(message) = outcome.as_ref().and_then(NativeResponseOutcome::failure)
                    {
                        guard.failed(status, message);
                    } else if status.is_success() {
                        guard.completed(status);
                    } else {
                        guard.failed(status, format!("HTTP {}", status.as_u16()));
                    }
                    None
                }
            }
        },
    );
    Response::from_parts(parts, Body::new(StreamBody::new(stream)))
}

struct RequestLogContext<'a> {
    req_id: &'a str,
    provider: Option<&'a str>,
    model: Option<&'a str>,
    count_tokens: bool,
    status: StatusCode,
    started_at: Instant,
}

fn log_request_completed(log: &Logger, ctx: RequestLogContext<'_>) {
    log.info(
        "request_completed",
        Some(serde_json::Map::from_iter([
            ("reqId".to_string(), json!(ctx.req_id)),
            ("provider".to_string(), json!(ctx.provider)),
            ("model".to_string(), json!(ctx.model)),
            ("countTokens".to_string(), json!(ctx.count_tokens)),
            ("status".to_string(), json!(ctx.status.as_u16())),
            (
                "ms".to_string(),
                json!(ctx.started_at.elapsed().as_millis()),
            ),
        ])),
    );
}

struct FailedResponseLogContext<'a> {
    req_id: &'a str,
    provider: Option<&'a str>,
    model: Option<&'a str>,
    count_tokens: bool,
    started_at: Instant,
}

struct FailedResponseDetails {
    message: String,
}

async fn record_failed_response(
    log: &Logger,
    ctx: FailedResponseLogContext<'_>,
    response: Response,
) -> (Response, Option<FailedResponseDetails>) {
    if response.status().is_success() {
        return (response, None);
    }

    let status = response.status();
    let (parts, body) = response.into_parts();
    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(err) => {
            log.info(
                "request_failed",
                Some(serde_json::Map::from_iter([
                    ("reqId".to_string(), json!(ctx.req_id)),
                    ("provider".to_string(), json!(ctx.provider)),
                    ("model".to_string(), json!(ctx.model)),
                    ("countTokens".to_string(), json!(ctx.count_tokens)),
                    ("status".to_string(), json!(status.as_u16())),
                    (
                        "ms".to_string(),
                        json!(ctx.started_at.elapsed().as_millis()),
                    ),
                    ("bodyReadError".to_string(), json!(err.to_string())),
                ])),
            );
            return (Response::from_parts(parts, Body::empty()), None);
        }
    };

    let response_body = redact_error_value(response_body_value(&bytes));
    let message = error_message_from_response(&response_body)
        .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
    let document = json!({
        "reqId": ctx.req_id,
        "provider": ctx.provider,
        "model": ctx.model,
        "countTokens": ctx.count_tokens,
        "status": status.as_u16(),
        "elapsedMs": ctx.started_at.elapsed().as_millis(),
        "message": message,
        "response": response_body,
    });
    let error_file = write_error_capture(ctx.req_id, &redact_error_value(document));

    let mut fields = serde_json::Map::from_iter([
        ("reqId".to_string(), json!(ctx.req_id)),
        ("provider".to_string(), json!(ctx.provider)),
        ("model".to_string(), json!(ctx.model)),
        ("countTokens".to_string(), json!(ctx.count_tokens)),
        ("status".to_string(), json!(status.as_u16())),
        (
            "ms".to_string(),
            json!(ctx.started_at.elapsed().as_millis()),
        ),
        ("message".to_string(), json!(message)),
    ]);
    if let Some(path) = error_file.as_ref() {
        fields.insert("errorFile".to_string(), json!(path.display().to_string()));
    }
    log.info("request_failed", Some(fields));

    (
        Response::from_parts(parts, Body::from(bytes)),
        Some(FailedResponseDetails { message }),
    )
}

fn response_body_value(bytes: &[u8]) -> Value {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => json!({ "json": value }),
        Err(_) => json!({ "text": String::from_utf8_lossy(bytes) }),
    }
}

fn error_message_from_response(response_body: &Value) -> Option<String> {
    response_body
        .get("json")
        .and_then(|body| body.get("error"))
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .or_else(|| {
            response_body
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        })
        .map(std::string::ToString::to_string)
}

fn write_error_capture(req_id: &str, document: &Value) -> Option<PathBuf> {
    let dir = crate::paths::state_dir().join("errors");
    fs::create_dir_all(&dir).ok()?;
    set_mode(&dir, 0o700);
    let path = dir.join(format!(
        "{}-{}.json",
        current_millis(),
        sanitize_path_part(req_id)
    ));
    let mut file = File::create(&path).ok()?;
    set_mode(&path, 0o600);
    let payload = serde_json::to_vec_pretty(document).ok()?;
    file.write_all(&payload).ok()?;
    file.write_all(b"\n").ok()?;
    Some(path)
}

fn sanitize_path_part(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "unknown".to_string()
    } else {
        sanitized
    }
}

fn redact_error_value(value: Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.into_iter().map(redact_error_value).collect()),
        Value::Object(fields) => {
            let mut out = Map::new();
            for (key, value) in fields {
                if REDACT_KEYS.contains(&key.to_lowercase().as_str())
                    || matches!(
                        key.to_lowercase().as_str(),
                        "thoughtsignature" | "thought_signature" | "client_secret"
                    )
                {
                    out.insert(key, redact_error_key(value));
                } else {
                    out.insert(key, redact_error_value(value));
                }
            }
            Value::Object(out)
        }
        Value::String(text) if text.contains("ccp:antigravity:") => {
            Value::String(format!("[redacted len={}]", text.len()))
        }
        value => value,
    }
}

fn redact_error_key(value: Value) -> Value {
    match value {
        Value::String(value) => Value::String(format!("[redacted len={}]", value.len())),
        _ => Value::String("[redacted]".to_string()),
    }
}

struct RequestMonitorGuard {
    monitor: Option<MonitorHandle>,
    req_id: String,
}

impl RequestMonitorGuard {
    fn new(monitor: Option<MonitorHandle>, req_id: String) -> Self {
        Self { monitor, req_id }
    }

    fn completed(&mut self, status: StatusCode) {
        if let Some(monitor) = self.monitor.take() {
            monitor.request_completed(&self.req_id, status.as_u16(), None, None);
        }
    }

    fn failed(&mut self, status: StatusCode, error: String) {
        if let Some(monitor) = self.monitor.take() {
            monitor.request_failed(&self.req_id, Some(status.as_u16()), error);
        }
    }
}

impl Drop for RequestMonitorGuard {
    fn drop(&mut self) {
        if let Some(monitor) = self.monitor.as_ref() {
            monitor.request_abandoned(&self.req_id, "Request future ended before completion");
        }
    }
}

fn monitor_failed(
    monitor: Option<&MonitorHandle>,
    req_id: &str,
    status: Option<StatusCode>,
    error: impl Into<String>,
) {
    if let Some(monitor) = monitor {
        monitor.request_failed(req_id, status.map(|status| status.as_u16()), error);
    }
}

fn headers_to_record(headers: &http::HeaderMap) -> Value {
    let mut out = Map::new();
    for (key, value) in headers {
        if let Ok(raw) = value.to_str() {
            let value = if matches!(
                key.as_str(),
                CLAUDE_AGENT_HEADER | CLAUDE_PARENT_AGENT_HEADER
            ) {
                format!("[redacted len={}]", raw.len())
            } else {
                raw.to_string()
            };
            out.insert(key.as_str().to_string(), Value::String(value));
        }
    }
    Value::Object(out)
}

fn redacted_query(uri: &http::Uri) -> Value {
    let mut out = Map::new();
    let Some(query) = uri.query() else {
        return Value::Object(out);
    };
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let key = key.into_owned();
        let lower = key.to_lowercase();
        let value = if REDACT_KEYS.contains(&lower.as_str()) {
            Value::String(format!("[redacted len={}]", value.len()))
        } else {
            Value::String(value.into_owned())
        };
        out.insert(key, value);
    }
    Value::Object(out)
}

fn parse_json_body<T>(body: &[u8]) -> Result<T, Box<Response>>
where
    T: DeserializeOwned,
{
    if body.is_empty() {
        return Err(Box::new(json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "Invalid JSON: empty body",
        )));
    }

    serde_json::from_slice::<T>(body).map_err(|err| {
        Box::new(json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            format!("Invalid JSON: {err}"),
        ))
    })
}

async fn fallback_handler(method: axum::http::Method, uri: axum::http::Uri) -> Response {
    json_error(
        StatusCode::NOT_FOUND,
        "not_found",
        format!("No route for {method} {}", uri.path()),
    )
}

fn current_millis() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perm = meta.permissions();
            perm.set_mode(mode);
            let _ = fs::set_permissions(path, perm);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

#[allow(dead_code)]
fn _unused(session_state: Option<&SessionState>) {
    let _ = session_state;
}

#[cfg(test)]
mod request_id_header_tests {
    use super::{REQUEST_ID_HEADER, RequestMonitorGuard, monitor_response_body};
    use axum::body::Body;
    use axum::response::Response;
    use http::{HeaderValue, StatusCode};

    fn guard(req_id: &str) -> RequestMonitorGuard {
        RequestMonitorGuard::new(None, req_id.to_string())
    }

    // Claude Code populates its transcript `requestId` from this header.
    // Without it, consumers that de-duplicate transcript records by request id
    // count every request twice, because a transcript legitimately repeats a
    // record and the id is what resolves the repeat.
    #[test]
    fn stamps_the_request_id_on_a_response() {
        let response = Response::builder()
            .status(StatusCode::OK)
            .body(Body::from("{}"))
            .unwrap();
        let stamped = monitor_response_body(response, guard("req-abc-123"));
        assert_eq!(
            stamped.headers().get(REQUEST_ID_HEADER).unwrap(),
            "req-abc-123"
        );
    }

    // Streaming responses carry it too: the header is applied to the parts
    // before the body is streamed, which is why the body-level message id is
    // not a substitute for SSE.
    #[test]
    fn stamps_a_streaming_response_before_the_body() {
        let response = Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream")
            .body(Body::from("event: message_start\n"))
            .unwrap();
        let stamped = monitor_response_body(response, guard("req-stream-1"));
        assert_eq!(
            stamped.headers().get(REQUEST_ID_HEADER).unwrap(),
            "req-stream-1"
        );
    }

    // An upstream that already supplied one owns it; overwriting would relabel
    // a real provider id with a local uuid.
    #[test]
    fn does_not_clobber_an_upstream_supplied_id() {
        let response = Response::builder()
            .status(StatusCode::OK)
            .header(
                REQUEST_ID_HEADER,
                HeaderValue::from_static("upstream-owned"),
            )
            .body(Body::from("{}"))
            .unwrap();
        let stamped = monitor_response_body(response, guard("local-uuid"));
        assert_eq!(
            stamped.headers().get(REQUEST_ID_HEADER).unwrap(),
            "upstream-owned"
        );
    }
}

#[cfg(test)]
mod auto_review_tests {
    use super::{
        CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX, apply_auto_review_effort, apply_auto_review_model,
        headers_to_record, is_claude_auto_review_request,
    };
    use crate::anthropic::schema::MessagesRequest;
    use crate::request_identity::{CLAUDE_AGENT_HEADER, CLAUDE_PARENT_AGENT_HEADER};
    use http::{HeaderMap, HeaderValue};
    use serde_json::json;

    fn request(system: &str, stream: bool, tools: serde_json::Value) -> MessagesRequest {
        serde_json::from_value(json!({
            "model": "gpt-5.6-sol",
            "max_tokens": 2112,
            "stream": stream,
            "system": [{"type": "text", "text": system}],
            "messages": [{"role": "user", "content": "review this Bash command"}],
            "tools": tools
        }))
        .unwrap()
    }

    #[test]
    fn detects_claude_auto_review_classifier() {
        let body = request(
            "You are a security monitor for autonomous AI coding agents.\n\n## Context",
            false,
            json!([]),
        );
        assert!(is_claude_auto_review_request(&body));
    }

    #[test]
    fn ignores_normal_streaming_and_tool_using_requests() {
        assert!(!is_claude_auto_review_request(&request(
            "You are an interactive coding agent.",
            false,
            json!([]),
        )));
        assert!(!is_claude_auto_review_request(&request(
            "You are a security monitor for autonomous AI coding agents.",
            true,
            json!([]),
        )));
        assert!(!is_claude_auto_review_request(&request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([{"name": "Bash"}]),
        )));
    }

    #[test]
    fn classifier_effort_preserves_output_format_without_a_model_override() {
        let mut body = request(CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX, false, json!([]));
        body.model = Some("grok-4.5".to_string());
        assert!(apply_auto_review_model(&mut body, false, None, "grok").is_none());
        let format = json!({"type": "json_schema", "schema": {"type": "object"}});
        body.extra.insert(
            "output_config".to_string(),
            json!({"effort": "low", "format": format}),
        );
        apply_auto_review_effort(&mut body, false, || Some("high".to_string()));
        assert_eq!(body.model.as_deref(), Some("grok-4.5"));
        assert_eq!(
            body.extra["output_config"],
            json!({"effort": "high", "format": format})
        );
        assert!(body.bypass_provider_effort_override);
    }

    #[test]
    fn classifier_effort_does_not_change_other_requests_or_unconfigured_reviews() {
        for (mut body, count_tokens) in [
            (request("An ordinary request", false, json!([])), false),
            (
                request(CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX, true, json!([])),
                false,
            ),
            (
                request(
                    CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX,
                    false,
                    json!([{"name": "Bash"}]),
                ),
                false,
            ),
            (
                request(CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX, false, json!([])),
                true,
            ),
        ] {
            apply_auto_review_effort(&mut body, count_tokens, || panic!("not a review message"));
            assert!(!body.extra.contains_key("output_config"));
            assert!(!body.bypass_provider_effort_override);
        }

        let mut body = request(CLAUDE_AUTO_REVIEW_SYSTEM_PREFIX, false, json!([]));
        apply_auto_review_effort(&mut body, false, || None);
        assert!(!body.extra.contains_key("output_config"));
        assert!(!body.bypass_provider_effort_override);
    }

    #[test]
    fn codex_classifier_defaults_to_luna() {
        let mut classifier = request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([]),
        );
        let route = apply_auto_review_model(&mut classifier, false, None, "codex")
            .expect("classifier should be routed");
        assert_eq!(route.requested_model, "gpt-5.6-sol");
        assert_eq!(route.override_model, "gpt-6-luna");
        assert_eq!(classifier.model.as_deref(), Some("gpt-6-luna"));
    }

    #[test]
    fn non_codex_classifier_keeps_requested_model_without_override() {
        let mut classifier = request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([]),
        );
        classifier.model = Some("kimi-for-coding".to_string());
        assert!(apply_auto_review_model(&mut classifier, false, None, "kimi").is_none());
        assert_eq!(classifier.model.as_deref(), Some("kimi-for-coding"));
    }

    #[test]
    fn configured_model_overrides_provider_default() {
        let mut classifier = request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([]),
        );
        let route = apply_auto_review_model(&mut classifier, false, Some("grok-4.5"), "codex")
            .expect("configured classifier should be routed");
        assert_eq!(route.override_model, "grok-4.5");
        assert_eq!(classifier.model.as_deref(), Some("grok-4.5"));
    }

    #[test]
    fn antigravity_error_capture_redacts_recursive_native_and_carrier_metadata() {
        let value = json!({"error":{"details":[{"thoughtSignature":"native-secret"}],
            "message":"ccp:antigravity:v1:opaque-secret",
            "signature":"ccp:antigravity:v1:carrier-secret",
            "code_verifier":"verifier-secret", "client_secret":"oauth-client-secret"}});
        let redacted = super::redact_error_value(value).to_string();
        for secret in [
            "native-secret",
            "opaque-secret",
            "carrier-secret",
            "verifier-secret",
            "oauth-client-secret",
        ] {
            assert!(!redacted.contains(secret), "leaked {secret}");
        }
    }

    #[test]
    fn antigravity_classifier_ignores_cross_provider_review_overrides() {
        for override_model in [
            "gpt-6-luna",
            "grok-4.7",
            "kimi-k2.6",
            "cursor:gpt-5.5",
            "opencode-go/kimi-k2.6",
            "claude-opus-5",
            "sonnet",
        ] {
            let mut classifier = request(
                "You are a security monitor for autonomous AI coding agents.",
                false,
                json!([]),
            );
            classifier.model = Some("antigravity/gemini-4-argon-low".to_string());
            let before = serde_json::to_value(&classifier).unwrap();
            assert!(
                apply_auto_review_model(
                    &mut classifier,
                    false,
                    Some(override_model),
                    "antigravity",
                )
                .is_none(),
                "an explicit Antigravity request must not become {override_model}"
            );
            assert_eq!(serde_json::to_value(&classifier).unwrap(), before);
        }
    }

    #[test]
    fn antigravity_same_provider_review_override_preserves_history_for_validation() {
        let mut classifier = request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([]),
        );
        classifier.model = Some("antigravity/gemini-4-argon-low".to_string());
        let before = serde_json::to_value(&classifier).unwrap();
        let route = apply_auto_review_model(
            &mut classifier,
            false,
            Some("antigravity/gemini-4-argon-high"),
            "antigravity",
        )
        .expect("same-provider routing still reaches strict provider replay validation");
        assert_eq!(route.requested_model, "antigravity/gemini-4-argon-low");
        assert_eq!(route.override_model, "antigravity/gemini-4-argon-high");
        let mut expected = before;
        expected["model"] = json!("antigravity/gemini-4-argon-high");
        assert_eq!(serde_json::to_value(&classifier).unwrap(), expected);
        // This checks routing only, not permission to replay a signed low-tier
        // turn as high. The native provider must reject that model mismatch.
    }

    #[test]
    fn antigravity_review_defaults_and_count_tokens_keep_the_selected_model() {
        for (count_tokens, override_model) in [
            (false, None),
            (false, Some("")),
            (true, Some("gpt-6-luna")),
            (true, Some("antigravity/gemini-4-argon-high")),
        ] {
            let mut classifier = request(
                "You are a security monitor for autonomous AI coding agents.",
                false,
                json!([]),
            );
            classifier.model = Some("antigravity/gemini-4-argon-low".to_string());
            assert!(
                apply_auto_review_model(
                    &mut classifier,
                    count_tokens,
                    override_model,
                    "antigravity",
                )
                .is_none()
            );
            assert_eq!(
                classifier.model.as_deref(),
                Some("antigravity/gemini-4-argon-low")
            );
        }
    }

    #[test]
    fn antigravity_review_exception_preserves_existing_provider_overrides() {
        for original_provider in ["codex", "kimi", "cursor", "grok", "opencode"] {
            let mut classifier = request(
                "You are a security monitor for autonomous AI coding agents.",
                false,
                json!([]),
            );
            let route = apply_auto_review_model(
                &mut classifier,
                false,
                Some("grok-4.7"),
                original_provider,
            )
            .expect("existing provider override behavior is unchanged");
            assert_eq!(route.override_model, "grok-4.7");
            assert_eq!(classifier.model.as_deref(), Some("grok-4.7"));
        }
    }

    #[test]
    fn grok_session_classifier_routes_by_requested_model_or_explicit_override() {
        use crate::config::AliasProvider;
        use crate::registry::Registry;
        use crate::session::{record_session_request, record_session_request_with_affinity_update};

        let registry = Registry::new(AliasProvider::Codex);
        let session_id = "grok-session-classifier-routing";
        let initial = record_session_request(Some(session_id), None, "grok", "grok-4.6", 1)
            .expect("Grok session");
        assert_eq!(initial.affinity_provider, None);

        for (requested, configured, expected_provider, expected_model) in [
            ("claude-sonnet-4-6", None, "codex", "gpt-6-luna"),
            ("grok-4.6", None, "grok", "grok-4.6"),
            ("claude-sonnet-4-6", Some("grok-4.6"), "grok", "grok-4.6"),
            ("gpt-6-luna", Some("grok-4.6"), "grok", "grok-4.6"),
        ] {
            let mut classifier = request(
                "You are a security monitor for autonomous AI coding agents.",
                false,
                json!([]),
            );
            classifier.model = Some(requested.to_string());
            let original = registry
                .provider_for_model(requested, initial.affinity_provider.as_ref())
                .expect("original provider");
            let route =
                apply_auto_review_model(&mut classifier, false, configured, original.name());
            let model = classifier.model.as_deref().expect("classifier model");
            let provider = if route.is_some() {
                registry.provider_for_model(model, None).expect("override")
            } else {
                original
            };
            assert_eq!(provider.name(), expected_provider);
            assert_eq!(model, expected_model);

            let after_review = record_session_request_with_affinity_update(
                Some(session_id),
                Some(&initial),
                provider.name(),
                model,
                route.is_none(),
                2,
            )
            .expect("session after review");
            assert_eq!(after_review.affinity_provider, None);
        }
    }

    #[test]
    fn traffic_headers_redact_agent_lineage_ids() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-claude-code-session-id",
            HeaderValue::from_static("session-visible"),
        );
        headers.insert(
            CLAUDE_AGENT_HEADER,
            HeaderValue::from_static("agent-secret"),
        );
        headers.insert(
            CLAUDE_PARENT_AGENT_HEADER,
            HeaderValue::from_static("parent-secret"),
        );

        let captured = headers_to_record(&headers);
        assert_eq!(
            captured["x-claude-code-session-id"],
            json!("session-visible")
        );
        assert_eq!(captured[CLAUDE_AGENT_HEADER], json!("[redacted len=12]"));
        assert_eq!(
            captured[CLAUDE_PARENT_AGENT_HEADER],
            json!("[redacted len=13]")
        );
        let serialized = captured.to_string();
        assert!(!serialized.contains("agent-secret"));
        assert!(!serialized.contains("parent-secret"));
    }

    #[test]
    fn count_tokens_keeps_requested_model() {
        let mut classifier = request(
            "You are a security monitor for autonomous AI coding agents.",
            false,
            json!([]),
        );
        assert!(
            apply_auto_review_model(&mut classifier, true, Some("grok-4.5"), "codex").is_none()
        );
        assert_eq!(classifier.model.as_deref(), Some("gpt-5.6-sol"));
    }
}

#[cfg(test)]
mod derived_session_id_tests {
    use super::derived_session_id;
    use crate::anthropic::schema::MessagesRequest;
    use serde_json::json;

    fn request(value: serde_json::Value) -> MessagesRequest {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn stays_the_same_as_the_conversation_grows() {
        let first = request(json!({
            "model": "gpt-6.3-astra",
            "system": [{"type": "text", "text": "You are maki.", "cache_control": {"type": "ephemeral"}}],
            "messages": [{"role": "user", "content": [{"type": "text", "text": "fix the bug", "cache_control": {"type": "ephemeral"}}]}],
        }));
        let later = request(json!({
            "model": "gpt-6.3-astra",
            "system": [{"type": "text", "text": "You are maki."}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "fix the bug"}]},
                {"role": "assistant", "content": "looking"},
                {"role": "user", "content": "go on"},
            ],
        }));
        let key = derived_session_id(&first).unwrap();
        assert!(key.starts_with("derived-"));
        assert_eq!(Some(key), derived_session_id(&later));
    }

    #[test]
    fn differs_between_conversations_and_needs_a_user_message() {
        let a = request(json!({"system": "s", "messages": [{"role": "user", "content": "one"}]}));
        let b = request(json!({"system": "s", "messages": [{"role": "user", "content": "two"}]}));
        assert_ne!(derived_session_id(&a), derived_session_id(&b));
        assert_eq!(derived_session_id(&request(json!({"messages": []}))), None);
    }
}
