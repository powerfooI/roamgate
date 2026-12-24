//! A Claude request served by Roamgate's pool (`crate::pool`): the member
//! the pool picks, the next one on a refusal before any byte is streamed,
//! and a hold while every member is full.

use std::time::Duration;

use axum::body::Bytes;
use http::HeaderMap;

use super::{
    AppState, RequestMonitorGuard, finish_claude_response, monitor_failed, with_request_id,
};
use crate::anthropic::json_error;
use crate::backend::{self, ForwardRequest};
use crate::logging::create_logger;
use crate::pool::{AUTH_COOLDOWN_MS, Pick, Pool, PoolMember, Target, refusal_until};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// The header naming the pool member that served a response.
pub const ACCOUNT_HEADER: &str = "x-claude-code-proxy-account";

/// The longest single wait of a hold (ms): the readings may free a member
/// before its reset.
const HOLD_STEP_MS: i64 = 30_000;

pub(super) struct PoolRequest<'a> {
    pub req_id: &'a str,
    /// The conversation: Claude Code's session id, or one derived from the
    /// request when it sends none.
    pub session: Option<&'a str>,
    pub model: Option<&'a str>,
    pub headers: &'a HeaderMap,
    pub query: Option<&'a str>,
    pub body: Bytes,
    pub count_tokens: bool,
}

pub(super) async fn dispatch(
    state: &Arc<AppState>,
    pool: &Arc<Pool>,
    request: PoolRequest<'_>,
    guard: RequestMonitorGuard,
) -> Response {
    let log = create_logger("pool");
    let deadline = pool.now() + pool.hold_ms();
    let mut held_since = None;
    loop {
        let members = match pool.pick(request.session) {
            Pick::Members(members) => members,
            Pick::Full { frees } => {
                let now = pool.now();
                if now >= deadline {
                    log.warn(
                        "pool full; request refused",
                        Some(fields(
                            &request,
                            None,
                            [("frees", json!(frees_text(&frees)))],
                        )),
                    );
                    let response = full_response(&pool.names(), &frees, now);
                    monitor_failed(
                        state.monitor.as_ref(),
                        request.req_id,
                        Some(response.status()),
                        "every account of the pool is full",
                    );
                    return with_request_id(response, request.req_id);
                }
                if held_since.is_none() {
                    held_since = Some(now);
                    log.warn(
                        "pool full; holding the request",
                        Some(fields(
                            &request,
                            None,
                            [("frees", json!(frees_text(&frees)))],
                        )),
                    );
                }
                let until_free = frees.as_ref().map_or(HOLD_STEP_MS, |(at, _)| at - now);
                let wait = until_free.min(HOLD_STEP_MS).min(deadline - now).max(250);
                tokio::time::sleep(Duration::from_millis(wait as u64)).await;
                continue;
            }
        };
        for member in members {
            let now = pool.now();
            let response = match &member.target {
                Target::Account(dir) => {
                    backend::forward_as_account(
                        &state.claude,
                        dir,
                        request.count_tokens,
                        ForwardRequest {
                            req_id: request.req_id,
                            model: request.model,
                            headers: request.headers,
                            query: request.query,
                            body: request.body.clone(),
                            restore_model: None,
                        },
                    )
                    .await
                }
                Target::Model(family) => {
                    let models = state.registry.supported_models_for("codex");
                    let Some(model) =
                        roamgate_connections::agent_profiles::model_step::latest_model(
                            &models, family,
                        )
                    else {
                        log.warn(
                            "pool step has no model",
                            Some(fields(&request, Some(&member), [("family", json!(family))])),
                        );
                        pool.refused(member.name(), now + AUTH_COOLDOWN_MS);
                        continue;
                    };
                    step_request(state, &request, &model).await
                }
            };
            let status = response.status();
            if let Some(until) = refused_until(status, response.headers(), now) {
                pool.refused(member.name(), until);
                log.warn(
                    "pool member refused; trying the next",
                    Some(fields(
                        &request,
                        Some(&member),
                        [
                            ("status", json!(status.as_u16())),
                            ("until", json!(iso(until))),
                        ],
                    )),
                );
                continue;
            }
            pool.served(request.session, member.name());
            let held_ms = held_since.map(|since| pool.now() - since);
            let pinned = pool.pinned_to(request.session);
            let mut chosen = fields(
                &request,
                Some(&member),
                [
                    ("status", json!(status.as_u16())),
                    ("heldMs", json!(held_ms)),
                ],
            );
            if let Some(pinned) = &pinned {
                chosen.insert("pinnedTo".into(), json!(pinned));
            }
            log.info("pool account chosen", Some(chosen));
            if let Some(pinned) = pinned.filter(|pinned| pinned != member.name()) {
                // The chain's rule for a pinned session: past the hard cap
                // or refused (a limit), it moves on; never without a trace.
                log.warn(
                    "pinned session served off its account",
                    Some(fields(
                        &request,
                        Some(&member),
                        [
                            ("pinnedTo", json!(pinned)),
                            (
                                "why",
                                json!(
                                    "its account refused, is cooling down after a refusal, \
                                     or is past the hard cap"
                                ),
                            ),
                        ],
                    )),
                );
            }
            let mut response = response;
            if let Ok(value) = http::HeaderValue::from_str(member.name()) {
                response.headers_mut().insert(ACCOUNT_HEADER, value);
            }
            return match member.target {
                Target::Account(_) => {
                    finish_claude_response(state, request.req_id, guard, "claude", response)
                }
                // The step's own dispatch monitored it.
                Target::Model(_) => {
                    drop(guard);
                    response
                }
            };
        }
    }
}

/// A refusal the next member may not get (a usage limit, a member's own
/// credentials): until when the member is out. None: the answer stands.
fn refused_until(status: StatusCode, headers: &HeaderMap, now: i64) -> Option<i64> {
    match status {
        StatusCode::TOO_MANY_REQUESTS => Some(refusal_until(headers, now)),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Some(now + AUTH_COOLDOWN_MS),
        _ => None,
    }
}

/// The request sent to a model step: the same request with the step's
/// model, through the provider that serves it (the Codex backend for
/// `astra`), which translates it.
async fn step_request(state: &Arc<AppState>, request: &PoolRequest<'_>, model: &str) -> Response {
    let mut body: Value = match serde_json::from_slice(&request.body) {
        Ok(body) => body,
        Err(_) => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                "Invalid JSON",
            );
        }
    };
    body["model"] = json!(model);
    let path = if request.count_tokens {
        "/v1/messages/count_tokens"
    } else {
        "/v1/messages"
    };
    let uri = match request.query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    let mut builder = Request::builder().method(http::Method::POST).uri(uri);
    if let Some(headers) = builder.headers_mut() {
        headers.extend(request.headers.clone());
        headers.remove(http::header::CONTENT_LENGTH);
    }
    let Ok(inner) = builder.body(Body::from(serde_json::to_vec(&body).unwrap_or_default())) else {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            "Cannot build the model step's request",
        );
    };
    super::dispatch_request(state.clone(), inner, request.count_tokens, true).await
}

/// Every member full past the hold: a usage limit's answer saying when the
/// first one frees.
fn full_response(names: &[String], frees: &Option<(i64, String)>, now: i64) -> Response {
    let mut message = format!(
        "Every account of the proxy's pool is full ({}).",
        names.join(", ")
    );
    if let Some((at, name)) = frees {
        message.push_str(&format!(" The first to free is {name}, at {}.", iso(*at)));
    }
    let mut response = json_error(StatusCode::TOO_MANY_REQUESTS, "rate_limit_error", message);
    if let Some((at, _)) = frees
        && let Ok(value) = http::HeaderValue::from_str(&((at - now).max(1000) / 1000).to_string())
    {
        response
            .headers_mut()
            .insert(http::header::RETRY_AFTER, value);
    }
    response
}

fn frees_text(frees: &Option<(i64, String)>) -> Option<String> {
    frees
        .as_ref()
        .map(|(at, name)| format!("{name} at {}", iso(*at)))
}

fn iso(ms: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .ok()
        .and_then(|at| {
            at.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default()
}

fn fields<const N: usize>(
    request: &PoolRequest<'_>,
    member: Option<&PoolMember>,
    extra: [(&str, Value); N],
) -> Map<String, Value> {
    let mut fields = Map::from_iter([
        ("reqId".to_string(), json!(request.req_id)),
        ("session".to_string(), json!(request.session)),
        ("model".to_string(), json!(request.model)),
        ("countTokens".to_string(), json!(request.count_tokens)),
    ]);
    if let Some(member) = member {
        fields.insert("account".into(), json!(member.name()));
    }
    for (key, value) in extra {
        fields.insert(key.into(), value);
    }
    fields
}
