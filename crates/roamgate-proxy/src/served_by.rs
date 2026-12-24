//! Names the backend that served a response.
//!
//! Every answer a backend produced, success or error, carries two headers: the
//! backend's id (`codex`, `antigravity`, `claude`, a named upstream, ...) and a
//! label a person reads ("Codex", "Antigravity", "Claude", ...). A client that
//! talks to the proxy as one Anthropic endpoint learns from them which
//! subscription answered, or refused, this request: the one proxy serves
//! several, so no fixed client setting can say it.

use axum::http::{HeaderMap, HeaderValue};
use axum::response::Response;

/// The backend id: a provider name, `claude` for the Claude passthrough, or a
/// named upstream's name.
pub const BACKEND_HEADER: &str = "x-claude-code-proxy-backend";

/// The backend's human label, e.g. `Codex`.
pub const BACKEND_LABEL_HEADER: &str = "x-claude-code-proxy-backend-label";

/// The label of a backend id. A named upstream's name is its own label.
pub fn backend_label(backend: &str) -> &str {
    match backend {
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "claude" => "Claude",
        "grok" => "Grok",
        "kimi" => "Kimi",
        "cursor" => "Cursor",
        "opencode" => "OpenCode",
        other => other,
    }
}

/// Stamps both headers. A response that already names its backend keeps it:
/// a named upstream that is itself a proxy knows the backend better.
pub fn stamp_headers(headers: &mut HeaderMap, backend: &str) {
    if headers.contains_key(BACKEND_HEADER) {
        return;
    }
    let (Ok(id), Ok(label)) = (
        HeaderValue::from_str(backend),
        HeaderValue::from_str(backend_label(backend)),
    ) else {
        return;
    };
    headers.insert(BACKEND_HEADER, id);
    headers.insert(BACKEND_LABEL_HEADER, label);
}

pub fn stamp(mut response: Response, backend: &str) -> Response {
    stamp_headers(response.headers_mut(), backend);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn stamps_id_and_label() {
        let response = stamp("ok".into_response(), "codex");
        assert_eq!(response.headers()[BACKEND_HEADER], "codex");
        assert_eq!(response.headers()[BACKEND_LABEL_HEADER], "Codex");
    }

    #[test]
    fn a_named_upstream_is_its_own_label() {
        let response = stamp("ok".into_response(), "team");
        assert_eq!(response.headers()[BACKEND_HEADER], "team");
        assert_eq!(response.headers()[BACKEND_LABEL_HEADER], "team");
    }

    #[test]
    fn keeps_a_backend_already_named() {
        let mut response = "ok".into_response();
        response
            .headers_mut()
            .insert(BACKEND_HEADER, HeaderValue::from_static("antigravity"));
        response.headers_mut().insert(
            BACKEND_LABEL_HEADER,
            HeaderValue::from_static("Antigravity"),
        );
        let response = stamp(response, "inner");
        assert_eq!(response.headers()[BACKEND_HEADER], "antigravity");
        assert_eq!(response.headers()[BACKEND_LABEL_HEADER], "Antigravity");
    }
}
