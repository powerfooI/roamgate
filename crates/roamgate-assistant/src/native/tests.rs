use roamgate_base::paths::{Platform, random_uuid};
use roamgate_base::private::create_private_dir;
use tempfile::TempDir;

use super::*;
use crate::tools::{RangerHandlers, ToolResult};

fn driver(root: &TempDir) -> Native {
    let data = DataContext::new(root.path(), Platform::current(), None);
    let dir = root.path().join("ranger");
    Native::new(&dir, &dir, data)
}

fn input(entries: Vec<Value>) -> RunInput {
    RunInput {
        config: json!({"provider":"remote","model":"agent","credential_source":"assistant"}),
        entries,
        text: "Private workspace context".into(),
        user_text: Some("Hello".into()),
        request_id: Some("one".into()),
        recover: false,
        steers: None,
        callbacks: Vec::new(),
        checkpoint: None,
        events: Arc::new(|_: RunEvent| {}),
        handlers: RangerHandlers::reading(Arc::new(|_, _, _| {
            Box::pin(async { Ok(ToolResult::text("")) })
        })),
    }
}

#[test]
fn agent_catalog_does_not_expose_credentials_or_use_shell_commands() {
    let root = tempfile::tempdir().unwrap();
    let n = driver(&root);
    let path = n.directory.join("models.json");
    let models = json!({"providers":{"remote":{"api":"a2a-jsonrpc","baseUrl":"https://example.com/agent","models":[{"id":"agent"}]}}});
    n.data
        .replace_data_file(&path, models.to_string().as_bytes(), 0o600)
        .unwrap();
    let settings = || n.settings("assistant").unwrap();
    let config = input(vec![]).config;
    settings()
        .store("remote", json!({"type":"api_key","key":"!command"}))
        .unwrap();
    assert!(settings().resolve(&config).is_err());
    settings()
        .store("remote", json!({"type":"api_key","key":"test-secret"}))
        .unwrap();
    let model = settings().resolve(&config).unwrap();
    assert_eq!(model.api, "a2a-jsonrpc");
    assert_eq!(model.key, "test-secret");
    let catalog = settings().catalog();
    assert!(!catalog.to_string().contains("test-secret"));
    let found = catalog["models"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["provider"] == "remote" && v["id"] == "agent");
    assert!(found);
    let edit = json!({"provider":"remote","model":"agent","base_url":"https://other.example.com","api":"openai-completions"});
    let saved = settings().configure(
        &edit,
        Arc::new(|_, _| panic!("must not redirect credentials")),
    );
    assert!(saved.is_err());
}

#[test]
fn checkpoint_is_exclusive_and_recovers_only_the_original_request() {
    let root = tempfile::tempdir().unwrap();
    let n = driver(&root);
    let open = |i: &RunInput| History::open(&n.data, &n.directory, i, None);
    let mut history = open(&input(vec![])).unwrap();
    history.state.answer = Some("Done".into());
    history.save().unwrap();
    let mut resume = input(history.pointer.clone());
    resume.recover = true;
    assert!(open(&resume).is_err());
    drop(history);
    let resumed = open(&resume).unwrap();
    assert_eq!(resumed.state.answer.as_deref(), Some("Done"));
    assert_eq!(resumed.state.messages.len(), 1);
    drop(resumed);
    resume.request_id = Some("two".into());
    assert!(open(&resume).is_err());
    resume.recover = false;
    let next = open(&resume).unwrap();
    assert!(next.state.answer.is_none());
    assert_eq!(next.state.messages.len(), 2);
}

#[test]
fn legacy_turns_are_imported_without_modifying_the_original_database() {
    let root = tempfile::tempdir().unwrap();
    let n = driver(&root);
    let id = random_uuid();
    let dir = n.directory.join("durable").join(&id);
    create_private_dir(&dir).unwrap();
    let path = dir.join("execution.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE entries(id INTEGER PRIMARY KEY, conversation_id INTEGER, record TEXT)",
    )
    .unwrap();
    let record = json!({"model":[{"role":"user","content":"Before"},{"role":"assistant","content":[{"type":"text","text":"After"}]}]});
    db.execute("INSERT INTO entries VALUES(1,1,?1)", [record.to_string()])
        .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let mut i = input(vec![json!({"type":"ranger-durable","id":id})]);
    i.recover = true;
    assert!(History::open(&n.data, &n.directory, &i, None).is_err());
    i.recover = false;
    let h = History::open(&n.data, &n.directory, &i, None).unwrap();
    assert_eq!(h.state.messages[1]["content"], "After");
    h.save().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn switching_agents_isolates_remote_context_and_local_history() {
    let root = tempfile::tempdir().unwrap();
    let n = driver(&root);
    let agent = |name: &str| Some([name.to_owned(), "https://example.org".into(), "m".into()]);
    let open = |i: &RunInput, key| History::open(&n.data, &n.directory, i, key).unwrap();
    let local = open(&input(vec![]), None);
    local.save().unwrap();
    let i = input(local.pointer.clone());
    drop(local);
    let mut remote = open(&i, agent("one"));
    assert_ne!(remote.pointer, i.entries);
    assert!(remote.state.messages.is_empty());
    remote.state.context = Some("remote-context".into());
    remote.save().unwrap();
    let mut followup = input(remote.pointer.clone());
    followup.request_id = Some("second".into());
    drop(remote);
    let same = open(&followup, agent("one"));
    assert_eq!(same.state.context.as_deref(), Some("remote-context"));
    drop(same);
    let other = open(&followup, agent("two"));
    assert!(other.state.context.is_none());
    assert!(other.state.messages.is_empty());
}

#[tokio::test]
async fn completed_tool_sources_survive_restart_in_both_model_and_ui() {
    let root = tempfile::tempdir().unwrap();
    let n = driver(&root);
    let mut i = input(vec![]);
    i.handlers = RangerHandlers::reading(Arc::new(|_, _, _| {
        Box::pin(async {
            Ok(ToolResult {
                text: "Ready".into(),
                sources: Some(vec![json!({"id":"source-1"})]),
            })
        })
    }));
    let mut history = History::open(&n.data, &n.directory, &i, None).unwrap();
    let call = json!({"id":"tool-1","name":"workspace_status","args":{}});
    history.state.pending.push(call.clone());
    let tools = ranger_tools(&i.handlers, false);
    execute_tool(&mut history, &i, &tools, &call, &CancellationToken::new())
        .await
        .unwrap();
    i.entries = history.pointer.clone();
    i.recover = true;
    drop(history);

    let recovered = History::open(&n.data, &n.directory, &i, None).unwrap();
    assert!(recovered.state.pending.is_empty());
    let result = recovered.state.messages.last().unwrap();
    assert!(text(result, "content").contains("source-1"));
    let events = Arc::new(Mutex::new(Vec::new()));
    let record = events.clone();
    i.events = Arc::new(move |event| record.lock().unwrap().push(event));
    report_tool(&i, result);
    let events = events.lock().unwrap();
    assert_eq!(events[0], RunEvent::Sources(json!([{"id":"source-1"}])));
    let RunEvent::Tool {
        status,
        details: Some(details),
        ..
    } = &events[1]
    else {
        panic!("expected a completed tool");
    };
    assert_eq!(status, "completed");
    assert_eq!(details["arguments"], "{}");
    assert!(text(details, "output").contains("Ready"));
}
