//! The task inbox lives at the front so jump targets can be checked against
//! the currently ready connection before returning them to the browser.
use std::collections::HashMap;

use roamgate_base::sqlite::SqliteError;
use roamgate_connections::profiles::connection_recovery_fingerprint;
use roamgate_notify::inbox::SharedInbox;
use serde_json::{Value, json};

use super::{
    BodyReceiver, HostHandle, HttpRequest, HttpResponse, header, json_response, query_param,
};

fn error(status: u16, message: &str) -> HttpResponse {
    json_response(status, &json!({"error":message}), Vec::new())
}

async fn read_id(body: Option<BodyReceiver>) -> Option<i64> {
    let mut body = body?;
    let mut bytes = Vec::new();
    while let Some(chunk) = body.chunk().await {
        if bytes.len() + chunk.len() > 128 {
            return None;
        }
        bytes.extend(chunk);
    }
    serde_json::from_slice::<Value>(&bytes).ok()?["id"]
        .as_i64()
        .filter(|id| (1..=9_007_199_254_740_991).contains(id))
}

pub(super) async fn serve(
    host: &HostHandle,
    now: i64,
    request: HttpRequest,
    body: Option<BodyReceiver>,
) -> HttpResponse {
    let mut response = handle(host, now, request, body).await;
    response
        .headers
        .push(("cache-control".into(), "no-store".into()));
    response
}

async fn handle(
    host: &HostHandle,
    now: i64,
    request: HttpRequest,
    body: Option<BodyReceiver>,
) -> HttpResponse {
    let id = match request.method.as_str() {
        "GET" => None,
        "POST" => {
            let headers = &request.headers;
            let json_body = header(headers, "content-type")
                .and_then(|s| s.split(';').next())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"));
            if header(headers, "x-roamgate-inbox") != Some("1")
                || header(headers, "sec-fetch-site") == Some("cross-site")
                || !json_body
            {
                return error(403, "Forbidden");
            }
            let Some(id) = read_id(body).await else {
                return error(400, "Invalid task event ID");
            };
            Some(id)
        }
        _ => {
            let mut response = HttpResponse::status(405);
            response.headers.push(("allow".into(), "GET, POST".into()));
            return response;
        }
    };
    let summary = query_param(&request.url, "summary").as_deref() == Some("1");
    let host = host.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<_, SqliteError> {
        let inbox = SharedInbox::server();
        if let Some(id) = id {
            inbox.mark_read(id, now)?;
            return Ok(None);
        }
        let mut profiles = HashMap::new();
        let current = |id: &str| {
            let lease = host.manager_now()?.ready_runtime_lease(id).ok()??;
            let profile = host.profile(id)?;
            lease
                .is_current()
                .then(|| (connection_recovery_fingerprint(&profile), lease.generation))
        };
        inbox
            .snapshot(now, summary, |id, fingerprint| {
                let (saved, generation) = profiles
                    .entry(id.to_owned())
                    .or_insert_with(|| current(id))
                    .as_ref()?;
                (saved == fingerprint).then_some(*generation)
            })
            .map(Some)
    })
    .await;
    match result {
        Ok(Ok(Some(snapshot))) => json_response(200, &snapshot, Vec::new()),
        Ok(Ok(None)) => HttpResponse::status(204),
        _ => error(503, "Task inbox unavailable"),
    }
}
