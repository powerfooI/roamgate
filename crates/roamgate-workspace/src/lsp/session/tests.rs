use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::BufReader;

use super::*;

/// A fake server on the other end of a duplex pipe: it answers what
/// `answer` says, and its first message after `initialized` is a
/// `workspace/configuration` request whose answer it records.
pub(crate) fn fake_transport(
    answer: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
) -> (Transport, tokio::sync::mpsc::UnboundedReceiver<Value>) {
    let (client, server) = tokio::io::duplex(1 << 20);
    let (client_read, client_write) = tokio::io::split(client);
    let (server_read, mut server_write) = tokio::io::split(server);
    let (seen, received) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut reader = BufReader::new(server_read);
        while let Ok(Some(message)) = read_message(&mut reader).await {
            let _ = seen.send(message.clone());
            let method = message.get("method").and_then(Value::as_str).unwrap_or("");
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let Some(id) = message.get("id").cloned() else {
                if method == "initialized" {
                    for out in [
                        json!({ "jsonrpc": "2.0", "id": "c1", "method": "workspace/configuration",
                                "params": { "items": [{}, {}] } }),
                        json!({ "jsonrpc": "2.0", "method": "$/progress",
                                "params": { "token": "idx", "value": { "kind": "begin", "title": "Indexing", "percentage": 0 } } }),
                        json!({ "jsonrpc": "2.0", "method": "$/progress",
                                "params": { "token": "idx", "value": { "kind": "report", "message": "3/10", "percentage": 30 } } }),
                    ] {
                        write(&mut server_write, &out).await;
                    }
                }
                if method == "exit" {
                    return;
                }
                continue;
            };
            if method.is_empty() {
                continue;
            }
            let reply = match answer(method, &params) {
                Some(Value::Object(map)) if map.contains_key("error") => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": map["error"] })
                }
                Some(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                None if method == "initialize" => {
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "capabilities": { "hoverProvider": true } } })
                }
                None => json!({ "jsonrpc": "2.0", "id": id, "result": null }),
            };
            write(&mut server_write, &reply).await;
            if method == "textDocument/hover" {
                // Indexing ends after the first hover.
                write(
                    &mut server_write,
                    &json!({ "jsonrpc": "2.0", "method": "$/progress",
                             "params": { "token": "idx", "value": { "kind": "end" } } }),
                )
                .await;
            }
        }
    });
    (
        Transport {
            reader: Box::new(client_read),
            writer: Box::new(client_write),
            stderr: None,
            kill: None,
        },
        received,
    )
}

async fn write<W: tokio::io::AsyncWrite + Unpin>(writer: &mut W, message: &Value) {
    let body = serde_json::to_vec(message).unwrap();
    let _ = writer
        .write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes())
        .await;
    let _ = writer.write_all(&body).await;
    let _ = writer.flush().await;
}

async fn next_with(
    received: &mut tokio::sync::mpsc::UnboundedReceiver<Value>,
    test: impl Fn(&Value) -> bool,
) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let message = received.recv().await.expect("the fake ended");
            if test(&message) {
                return message;
            }
        }
    })
    .await
    .expect("the message came")
}

#[tokio::test]
async fn it_initializes_then_answers_requests_and_the_server_s_own() {
    let (transport, mut received) = fake_transport(|method, params| match method {
        "textDocument/hover" => Some(
            json!({ "contents": { "kind": "markdown", "value": format!("at {}", params["position"]["line"]) } }),
        ),
        _ => None,
    });
    let session = Session::start(transport, "/r", "rust-analyzer");
    let initialize = next_with(&mut received, |m| m["method"] == "initialize").await;
    assert_eq!(initialize["params"]["rootUri"], "file:///r");
    assert_eq!(
        initialize["params"]["capabilities"]["window"]["workDoneProgress"],
        true
    );
    session.ready(Duration::from_secs(5)).await.unwrap();
    assert_eq!(session.capabilities()["hoverProvider"], true);
    // The configuration request is answered with one null per item.
    let configuration = next_with(&mut received, |m| m["id"] == "c1").await;
    assert_eq!(configuration["result"], json!([null, null]));
    let answer = session
        .request(
            "textDocument/hover",
            json!({ "position": { "line": 4, "character": 0 } }),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(answer["contents"]["value"], "at 4");
}

#[tokio::test]
async fn progress_is_the_indexing_state_until_it_ends() {
    let (transport, _received) = fake_transport(|_, _| None);
    let session = Session::start(transport, "/r", "rust-analyzer");
    session.ready(Duration::from_secs(5)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while session.progress().first().and_then(|p| p.percentage) != Some(30) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        session.progress(),
        [Progress {
            title: "Indexing".into(),
            message: Some("3/10".into()),
            percentage: Some(30),
        }]
    );
    session
        .request("textDocument/hover", json!({}), Duration::from_secs(5))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !session.progress().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_document_is_opened_once_and_changed_when_its_text_does() {
    let (transport, mut received) = fake_transport(|_, _| None);
    let session = Session::start(transport, "/r", "clangd");
    session.ready(Duration::from_secs(5)).await.unwrap();
    session.sync("/r/a.c", "c", "int x;").await.unwrap();
    session.sync("/r/a.c", "c", "int x;").await.unwrap();
    session.sync("/r/a.c", "c", "int y;").await.unwrap();
    let open = next_with(&mut received, |m| m["method"] == "textDocument/didOpen").await;
    assert_eq!(open["params"]["textDocument"]["languageId"], "c");
    assert_eq!(open["params"]["textDocument"]["uri"], "file:///r/a.c");
    let change = next_with(&mut received, |m| {
        m["method"]
            .as_str()
            .is_some_and(|m| m.starts_with("textDocument/did"))
    })
    .await;
    assert_eq!(change["method"], "textDocument/didChange");
    assert_eq!(change["params"]["textDocument"]["version"], 2);
    assert_eq!(change["params"]["contentChanges"][0]["text"], "int y;");
}

#[tokio::test]
async fn a_server_error_and_its_exit_reach_the_callers() {
    let (transport, _received) = fake_transport(|method, _| {
        (method == "workspace/symbol")
            .then(|| json!({ "error": { "code": -32801, "message": "content modified" } }))
    });
    let session = Session::start(transport, "/r", "rust-analyzer");
    let error = session
        .request(
            "workspace/symbol",
            json!({ "query": "x" }),
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert!(error.is_busy());
    session.shutdown().await;
    assert!(matches!(session.phase(), Phase::Failed(_)));
    let error = session
        .request("workspace/symbol", json!({}), Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(!error.is_busy());
}

#[tokio::test]
async fn a_server_that_exits_fails_its_session_with_its_last_words() {
    let (client, server) = tokio::io::duplex(1024);
    let (read, write) = tokio::io::split(client);
    let (stderr_read, mut stderr_write) = tokio::io::duplex(1024);
    stderr_write
        .write_all(b"error: no Cargo.toml\n")
        .await
        .unwrap();
    drop(stderr_write);
    drop(server);
    let session = Session::start(
        Transport {
            reader: Box::new(read),
            writer: Box::new(write),
            stderr: Some(Box::new(stderr_read)),
            kill: None,
        },
        "/r",
        "rust-analyzer",
    );
    let error = session.ready(Duration::from_secs(5)).await.unwrap_err();
    assert!(
        error.message.contains("exited") || error.message.contains("initialize"),
        "{}",
        error.message
    );
}
