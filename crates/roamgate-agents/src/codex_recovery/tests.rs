//! A Codex pane's session found from what its chat sent, in a Codex home
//! of temporary folders.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::files::{AgentEnv, BoxFut, LocalSessionFiles};
use crate::resolver::resolve_agent_session;

/// A Herdr whose pane `p1` runs Codex (with `session`, if any) beside
/// `others`, keeping the calls it gets.
struct Herdr {
    session: Option<String>,
    others: Vec<Value>,
    calls: Mutex<Vec<(String, Value)>>,
}

impl Herdr {
    fn new(session: Option<&str>) -> Self {
        Self {
            session: session.map(str::to_owned),
            others: Vec::new(),
            calls: Mutex::new(Vec::new()),
        }
    }
    fn reports(&self) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, _)| method == "pane.report_agent_session")
            .map(|(_, params)| params.clone())
            .collect()
    }
}

impl HerdrCall for Herdr {
    fn call(
        &self,
        method: &str,
        params: Value,
        _timeout: Option<u64>,
    ) -> BoxFut<'_, Result<Value, String>> {
        self.calls
            .lock()
            .unwrap()
            .push((method.to_owned(), params.clone()));
        let mut agent = json!({"pane_id": "p1", "agent": "codex", "cwd": "/Users/me"});
        if let Some(session) = &self.session {
            agent["agent_session"] =
                json!({"source": "herdr:codex", "agent": "codex", "kind": "id", "value": session});
        }
        let answer = match method {
            "agent.get" => json!({ "agent": agent }),
            "agent.list" => {
                let mut agents = vec![agent];
                agents.extend(self.others.clone());
                json!({ "agents": agents })
            }
            _ => json!({}),
        };
        Box::pin(async move { Ok(answer) })
    }
}

const NEW: &str = "01a23cff-d163-7603-bc3f-75cfa4512992";
const OLD: &str = "01a1b1da-6fe8-7851-bd44-ee3267514b6b";

fn day(ms: f64) -> PathBuf {
    js::iso(ms)[..10].split('-').collect()
}

/// A rollout of `id` in its day folder of `at`, where the user said
/// `said` at `at`.
fn rollout(home: &Path, id: &str, at: f64, said: &str) -> PathBuf {
    let path = home
        .join("sessions")
        .join(day(at))
        .join(format!("rollout-2026-12-03T14-42-07-{id}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let lines = [
        json!({"timestamp": js::iso(at), "type": "session_meta", "payload": {"id": id}}),
        json!({"timestamp": js::iso(at), "type": "response_item", "payload": {
            "type": "message", "role": "user",
            "content": [{"type": "input_text", "text": said}]}}),
    ];
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(&path, text).unwrap();
    path
}

fn context(home: &Path) -> (LocalSessionFiles, ResolverContext) {
    let env = AgentEnv {
        home: home.to_path_buf(),
        vars: [("CODEX_HOME".to_owned(), home.to_string_lossy().into_owned())].into(),
    };
    (
        LocalSessionFiles { env: env.clone() },
        ResolverContext::new(env),
    )
}

fn params(text: &str, sent_at_ms: f64) -> Value {
    json!({"pane_id": "p1", "awaiting": [{"text": text, "sent_at_ms": sent_at_ms}]})
}

#[test]
fn reads_the_awaited_messages_of_a_read() {
    let read = json!({"awaiting": [
        {"text": "  Hello\n there ", "sent_at_ms": 5.0},
        {"text": "", "sent_at_ms": 6.0},
        {"text": "no time"},
        "nonsense",
    ]});
    assert_eq!(
        awaited(&read),
        vec![Awaited {
            text: "Hello there".into(),
            sent_at_ms: 5.0
        }]
    );
    assert!(awaited(&json!({})).is_empty());
}

#[test]
fn a_known_transcript_is_looked_past_only_once_it_stays_unchanged_after_a_send() {
    let sent = vec![Awaited {
        text: "Hello".into(),
        sent_at_ms: 10_000.0,
    }];
    let mut resolved = Resolved::from_value(Default::default());
    resolved.agent = "codex".into();
    // None known: at once.
    assert!(needs_recovery(&resolved, &sent, 10_100.0));
    // Nothing sent: never.
    assert!(!needs_recovery(&resolved, &[], 10_100.0));
    resolved.file = Some(SessionFile {
        path: "/old".into(),
        mtime_ms: 9_000.0,
        ..Default::default()
    });
    // Unchanged, but only just sent.
    assert!(!needs_recovery(&resolved, &sent, 11_000.0));
    assert!(needs_recovery(&resolved, &sent, 10_000.0 + STALE_AFTER_MS));
    // Changed since: it has it.
    resolved.file.as_mut().unwrap().mtime_ms = 10_500.0;
    assert!(!needs_recovery(&resolved, &sent, 20_000.0));
}

#[tokio::test]
async fn finds_the_session_a_chat_sent_to_when_herdr_has_none_and_tells_herdr() {
    let home = tempfile::tempdir().unwrap();
    let now = js::now_ms();
    let path = rollout(home.path(), NEW, now, "Hello");
    // Another session that changed since, where the user said something else.
    rollout(home.path(), OLD, now, "Something else");
    let (files, context) = context(home.path());
    let herdr = Herdr::new(None);
    let resolved = resolve_agent_session(&params("Hello", now - 1000.0), &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["status"], json!("ok"));
    assert_eq!(resolved.value["path"], json!(path.to_string_lossy()));
    assert_eq!(resolved.session_value.as_deref(), Some(NEW));
    assert_eq!(
        herdr.reports(),
        vec![json!({
            "pane_id": "p1", "source": REPORT_SOURCE, "agent": "codex",
            "seq": herdr.reports()[0]["seq"], "agent_session_id": NEW,
        })]
    );
}

#[tokio::test]
async fn a_read_without_a_send_waiting_leaves_the_session_missing() {
    let home = tempfile::tempdir().unwrap();
    rollout(home.path(), NEW, js::now_ms(), "Hello");
    let (files, context) = context(home.path());
    let herdr = Herdr::new(None);
    let resolved = resolve_agent_session(&json!({"pane_id": "p1"}), &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["status"], json!("missing_session"));
    assert!(herdr.reports().is_empty());
}

#[tokio::test]
async fn follows_a_resumed_pane_to_the_new_thread_its_send_started() {
    let home = tempfile::tempdir().unwrap();
    let now = js::now_ms();
    let old = rollout(home.path(), OLD, now - 600_000.0, "Earlier");
    let file = std::fs::File::options().write(true).open(&old).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(600))
        .unwrap();
    // Windows publishes the final write time on closing the handle.
    drop(file);
    let path = rollout(home.path(), NEW, now, "Hello");
    let (files, context) = context(home.path());
    // Herdr still names the session the pane resumed.
    let herdr = Herdr::new(Some(OLD));
    // Only just sent: the known transcript may still show it.
    let resolved = resolve_agent_session(&params("Hello", now - 1000.0), &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["path"], json!(old.to_string_lossy()));
    let resolved = resolve_agent_session(
        &params("Hello", now - STALE_AFTER_MS - 1000.0),
        &herdr,
        &files,
        &context,
    )
    .await
    .unwrap();
    assert_eq!(resolved.value["path"], json!(path.to_string_lossy()));
    assert_eq!(herdr.reports()[0]["agent_session_id"], json!(NEW));
}

#[tokio::test]
async fn a_session_another_pane_has_is_not_taken() {
    let home = tempfile::tempdir().unwrap();
    let now = js::now_ms();
    rollout(home.path(), NEW, now, "Hello");
    let (files, context) = context(home.path());
    let mut herdr = Herdr::new(None);
    herdr.others.push(json!({
        "pane_id": "p2", "agent": "codex",
        "agent_session": {"kind": "id", "value": NEW},
    }));
    let resolved = resolve_agent_session(&params("Hello", now - 1000.0), &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["status"], json!("missing_session"));
    assert!(herdr.reports().is_empty());
}

#[tokio::test]
async fn a_search_that_found_nothing_is_not_run_again_for_a_while() {
    let home = tempfile::tempdir().unwrap();
    let now = js::now_ms();
    let (files, context) = context(home.path());
    let herdr = Herdr::new(None);
    let read = params("Hello", now - 1000.0);
    let resolved = resolve_agent_session(&read, &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["status"], json!("missing_session"));
    // Written now: the miss is kept, nothing is listed again yet.
    rollout(home.path(), NEW, now, "Hello");
    let resolved = resolve_agent_session(&read, &herdr, &files, &context)
        .await
        .unwrap();
    assert_eq!(resolved.value["status"], json!("missing_session"));
    // Another text is another search.
    let resolved = resolve_agent_session(
        &json!({"pane_id": "p1", "awaiting": [
            {"text": "Hello", "sent_at_ms": now - 1000.0},
            {"text": "Again", "sent_at_ms": now - 500.0},
        ]}),
        &herdr,
        &files,
        &context,
    )
    .await
    .unwrap();
    assert_eq!(resolved.value["status"], json!("ok"));
}
