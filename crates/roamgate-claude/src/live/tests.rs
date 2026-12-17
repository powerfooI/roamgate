use std::sync::atomic::AtomicUsize;

use roamgate_base::paths::Platform;

use super::*;
use crate::mcp::{McpListener, McpToolResult};

fn line(value: Value) -> String {
    js::stringify(&value)
}

fn replay(uuid: &str, text: &str) -> String {
    line(json!({
        "type": "user", "isReplay": true, "parent_tool_use_id": null, "uuid": uuid,
        "message": { "role": "user", "content": text },
    }))
}

fn assistant(text: &str) -> String {
    line(json!({
        "type": "assistant",
        "message": { "content": [{ "type": "text", "text": text }] },
    }))
}

fn result() -> String {
    line(json!({ "type": "result", "subtype": "success", "is_error": false }))
}

fn drain(rx: &mut mpsc::UnboundedReceiver<RunLine>) -> Vec<RunLine> {
    let mut lines = Vec::new();
    while let Ok(line) = rx.try_recv() {
        lines.push(line);
    }
    lines
}

#[test]
fn a_runs_output_starts_at_its_own_message_and_ends_at_its_result() {
    let mut router = Router::new();
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert!(router.attach("mine", tx, false));
    // What comes before its message is another turn's, or the start's.
    assert_eq!(
        router.line(line(json!({"type": "system", "subtype": "init"}))),
        None
    );
    assert_eq!(router.line(replay("mine", "Hello")), None);
    assert_eq!(router.line(assistant("Hi")), None);
    // A message from the app joins the running turn.
    assert_eq!(router.line(replay("app-1", "And this")), None);
    assert_eq!(router.line(result()), None);
    assert_eq!(
        drain(&mut rx),
        [
            RunLine::Line(assistant("Hi")),
            RunLine::Joined("And this".into()),
            RunLine::Line(result()),
        ]
    );
    router.detach();
    // Nobody's: dropped.
    assert_eq!(router.line(assistant("stray")), None);
    // The process ends: a run reading it is told.
    let (tx, mut rx) = mpsc::unbounded_channel();
    router.attach("next", tx, false);
    router.closed();
    assert_eq!(drain(&mut rx), [RunLine::End]);
}

#[test]
fn a_message_from_the_app_between_turns_waits_for_its_taker() {
    let mut router = Router::new();
    assert_eq!(
        router.line(replay("app-1", "What runs?")),
        Some(("app-1".into(), "What runs?".into()))
    );
    router.line(assistant("Two agents."));
    // A message merged into it is kept as joined.
    router.line(replay("app-2", "Which?"));
    router.line(result());
    // Something else to take is not there.
    let (tx, _rx) = mpsc::unbounded_channel();
    assert!(!router.attach("app-9", tx, true));
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert!(router.attach("app-1", tx, true));
    assert_eq!(
        drain(&mut rx),
        [
            RunLine::Line(assistant("Two agents.")),
            RunLine::Joined("Which?".into()),
            RunLine::Line(result()),
        ]
    );
    router.detach();
    // Taken while it still runs: the rest reaches the taker.
    router.line(replay("app-3", "Again"));
    router.line(assistant("Part"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert!(router.attach("app-3", tx, true));
    router.line(assistant("Rest"));
    router.line(result());
    assert_eq!(
        drain(&mut rx),
        [
            RunLine::Line(assistant("Part")),
            RunLine::Line(assistant("Rest")),
            RunLine::Line(result()),
        ]
    );
}

#[test]
fn a_message_from_the_app_that_runs_before_ours_is_its_own_turn() {
    let mut router = Router::new();
    let (tx, mut rx) = mpsc::unbounded_channel();
    router.attach("mine", tx, false);
    assert_eq!(
        router.line(replay("app-1", "First")),
        Some(("app-1".into(), "First".into()))
    );
    router.line(assistant("For the app"));
    router.line(result());
    router.line(replay("mine", "Mine"));
    router.line(assistant("For me"));
    router.line(result());
    assert_eq!(
        drain(&mut rx),
        [RunLine::Line(assistant("For me")), RunLine::Line(result()),]
    );
    // Our own interrupt and tool results are not messages from the app.
    let mut router = Router::new();
    let synthetic = line(json!({
        "type": "user", "isReplay": true, "isSynthetic": true, "uuid": "s",
        "message": { "content": "meta" },
    }));
    let interrupted = line(json!({
        "type": "user", "uuid": "i",
        "message": { "content": [{ "type": "text", "text": "[Request interrupted by user]" }] },
    }));
    assert_eq!(router.line(synthetic), None);
    assert_eq!(router.line(interrupted), None);
}

// ------------------------------------------------------------ the session

/// A started fake process: what it was given and its output to write.
struct Started {
    args: Vec<String>,
    input: mpsc::UnboundedReceiver<String>,
    output: mpsc::UnboundedSender<String>,
    kill: CancellationToken,
}

type Starts = Arc<Mutex<Vec<Started>>>;

fn fake_spawn() -> (LiveSpawn, Starts) {
    let starts: Starts = Arc::default();
    let recorded = starts.clone();
    let spawn: LiveSpawn = Arc::new(move |args, _cwd| {
        let (input, input_rx) = mpsc::unbounded_channel();
        let (output_tx, output) = mpsc::unbounded_channel();
        let kill = CancellationToken::new();
        recorded.lock().unwrap().push(Started {
            args,
            input: input_rx,
            output: output_tx,
            kill: kill.clone(),
        });
        Ok(LiveProcess {
            input,
            output,
            kill,
        })
    });
    (spawn, starts)
}

fn session(directory: &Path, spawn: LiveSpawn) -> LiveSession {
    LiveSession::new(LiveOptions {
        directory: directory.to_owned(),
        data: DataContext::new(directory, Platform::current(), None),
        mcp: ClaudeMcp::with_listen(
            "ranger",
            Box::new(|_| {
                Ok(McpListener {
                    url: "http://127.0.0.1:1/mcp".to_owned(),
                    stop: Box::new(|| {}),
                })
            }),
        ),
        spawn,
        system_prompt: Arc::new(|_| "You are Ranger.".to_owned()),
        limit_notice: Arc::new(|_| "limit".to_owned()),
        listing: Arc::new(|_| Vec::new()),
        wanted: Arc::new(|| true),
        identity: Arc::new(|| "perso".to_owned()),
        name: "Ranger".to_owned(),
    })
}

type Events = Arc<Mutex<Vec<TurnEvent>>>;

fn turn(text: &str, entries: Vec<Value>, adopt: Option<&str>, events: &Events) -> ClaudeTurn {
    let events = events.clone();
    ClaudeTurn {
        config: json!({ "provider": "claude-code", "model": "haiku" }),
        entries,
        text: text.to_owned(),
        recover: false,
        tools: Box::new(|_| {
            vec![McpTool {
                name: "workspace_list".into(),
                description: "List".into(),
                parameters: json!({"type": "object"}),
                call: Arc::new(|_, _| Box::pin(async { Ok(McpToolResult::text("w1")) })),
            }]
        }),
        checkpoint: None,
        events: Arc::new(move |event| events.lock().unwrap().push(event)),
        adopt: adopt.map(str::to_owned),
    }
}

/// The next line the process was given, parsed.
async fn next_input(starts: &Starts, at: usize) -> Value {
    loop {
        let line = starts.lock().unwrap()[at].input.try_recv();
        if let Ok(line) = line {
            return js::parse(&line).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn started(starts: &Starts, count: usize) {
    while starts.lock().unwrap().len() < count {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn say(starts: &Starts, at: usize, lines: &[String]) {
    let starts = starts.lock().unwrap();
    for line in lines {
        starts[at].output.send(line.clone()).unwrap();
    }
}

#[tokio::test]
async fn turns_run_in_one_session_kept_open_with_remote_control_on() {
    let directory = tempfile::tempdir().unwrap();
    let (spawn, starts) = fake_spawn();
    let live = session(directory.path(), spawn);
    let inbound: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let changes = Arc::new(AtomicUsize::new(0));
    {
        let (inbound, changes) = (inbound.clone(), changes.clone());
        live.set_hooks(LiveHooks {
            inbound: Arc::new(move |id, text| inbound.lock().unwrap().push((id, text))),
            changed: Arc::new(move || {
                changes.fetch_add(1, Ordering::SeqCst);
            }),
        });
    }
    let events: Events = Arc::default();
    let running = {
        let live = live.clone();
        let events = events.clone();
        tokio::spawn(async move {
            let mut retained = Vec::new();
            let result = live
                .run(
                    turn("Hello", Vec::new(), None, &events),
                    &CancellationToken::new(),
                    &mut retained,
                )
                .await;
            (result, retained)
        })
    };
    started(&starts, 1).await;
    let args = starts.lock().unwrap()[0].args.clone();
    assert!(args.contains(&"--replay-user-messages".to_owned()));
    assert!(args.contains(&"--session-id".to_owned()));
    // Remote Control first, named, kept on claude.ai when it exits.
    let remote = next_input(&starts, 0).await;
    assert_eq!(remote["request"]["subtype"], "remote_control");
    assert_eq!(remote["request"]["name"], "Ranger");
    assert_eq!(remote["request"]["keep_session_on_exit"], true);
    assert!(remote["request"].get("reattach_session_id").is_none());
    let asked = next_input(&starts, 0).await;
    assert_eq!(asked["message"]["content"], "Hello");
    let uuid = asked["uuid"].as_str().unwrap().to_owned();
    say(
        &starts,
        0,
        &[
            line(json!({"type": "control_response", "response": {
                "subtype": "success", "request_id": "rc-1",
                "response": {"session_url": "https://claude.ai/code/session_1", "bridge_session_id": "cse_1"},
            }})),
            line(json!({"type": "system", "subtype": "bridge_state", "state": "connected"})),
            replay(&uuid, "Hello"),
            assistant("Hi from Ranger"),
            result(),
        ],
    );
    let (ran, retained) = running.await.unwrap();
    ran.unwrap();
    let session_id = args[args.iter().position(|arg| arg == "--session-id").unwrap() + 1].clone();
    assert_eq!(retained, [claude_code_pointer(&session_id)]);
    assert!(
        events
            .lock()
            .unwrap()
            .contains(&TurnEvent::Message("Hi from Ranger".into()))
    );
    let status = live.status();
    assert_eq!(status.state, "connected");
    assert_eq!(status.account.as_deref(), Some("perso"));
    assert_eq!(
        status.session_url.as_deref(),
        Some("https://claude.ai/code/session_1")
    );
    assert!(changes.load(Ordering::SeqCst) > 0);
    assert_eq!(saved_remote(directory.path()).as_deref(), Some("cse_1"));

    // A message from the app between turns: Ranger is told, then takes it.
    say(
        &starts,
        0,
        &[
            replay("app-1", "From my phone"),
            assistant("Answered"),
            result(),
        ],
    );
    while inbound.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        *inbound.lock().unwrap(),
        [("claude-app:app-1".to_owned(), "From my phone".to_owned())]
    );
    let events: Events = Arc::default();
    let mut retained = Vec::new();
    live.run(
        turn(
            "From my phone",
            vec![claude_code_pointer(&session_id)],
            Some("app-1"),
            &events,
        ),
        &CancellationToken::new(),
        &mut retained,
    )
    .await
    .unwrap();
    assert!(
        events
            .lock()
            .unwrap()
            .contains(&TurnEvent::Message("Answered".into()))
    );
    // Nothing more was written: the app's message was the turn.
    assert!(starts.lock().unwrap()[0].input.try_recv().is_err());
    // Gone: refused, never asked again.
    let error = live
        .run(
            turn(
                "x",
                vec![claude_code_pointer(&session_id)],
                Some("app-1"),
                &Events::default(),
            ),
            &CancellationToken::new(),
            &mut Vec::new(),
        )
        .await
        .unwrap_err();
    assert!(error.message().contains("no longer there"), "{error}");

    // Another model restarts it on the same session, reattached.
    let running = {
        let live = live.clone();
        let session_id = session_id.clone();
        tokio::spawn(async move {
            let mut next = turn(
                "On Opus?",
                vec![claude_code_pointer(&session_id)],
                None,
                &Events::default(),
            );
            next.config["model"] = json!("opus");
            live.run(next, &CancellationToken::new(), &mut Vec::new())
                .await
        })
    };
    started(&starts, 2).await;
    assert!(starts.lock().unwrap()[0].kill.is_cancelled());
    let args = starts.lock().unwrap()[1].args.clone();
    assert_eq!(
        args[args.iter().position(|arg| arg == "--resume").unwrap() + 1],
        session_id
    );
    let remote = next_input(&starts, 1).await;
    assert_eq!(remote["request"]["reattach_session_id"], "cse_1");
    let asked = next_input(&starts, 1).await;
    let uuid = asked["uuid"].as_str().unwrap().to_owned();
    say(
        &starts,
        1,
        &[replay(&uuid, "On Opus?"), assistant("Yes"), result()],
    );
    running.await.unwrap().unwrap();
    live.stop().await;
    assert!(starts.lock().unwrap()[1].kill.is_cancelled());
    assert_eq!(live.status().state, "off");
}

#[tokio::test]
async fn a_stopped_turn_is_interrupted_and_a_lost_reattach_starts_anew() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("claude")).unwrap();
    std::fs::write(
        directory.path().join("claude").join(REMOTE_FILE),
        r#"{"bridge_session_id":"cse_gone"}"#,
    )
    .unwrap();
    let (spawn, starts) = fake_spawn();
    let live = session(directory.path(), spawn);
    let kill = CancellationToken::new();
    let running = {
        let (live, kill) = (live.clone(), kill.clone());
        tokio::spawn(async move {
            live.run(
                turn("Long", Vec::new(), None, &Events::default()),
                &kill,
                &mut Vec::new(),
            )
            .await
        })
    };
    started(&starts, 1).await;
    let remote = next_input(&starts, 0).await;
    assert_eq!(remote["request"]["reattach_session_id"], "cse_gone");
    let asked = next_input(&starts, 0).await;
    let uuid = asked["uuid"].as_str().unwrap().to_owned();
    say(
        &starts,
        0,
        &[
            line(json!({"type": "control_response", "response": {
                "subtype": "error", "request_id": "rc-1", "error": "session not found",
            }})),
            replay(&uuid, "Long"),
            assistant("Working"),
        ],
    );
    // The kept session is gone: a new one, without reattaching.
    let again = next_input(&starts, 0).await;
    assert_eq!(again["request_id"], "rc-2");
    assert!(again["request"].get("reattach_session_id").is_none());
    kill.cancel();
    let interrupt = next_input(&starts, 0).await;
    assert_eq!(interrupt["request"]["subtype"], "interrupt");
    say(&starts, 0, &[result()]);
    running.await.unwrap().unwrap();
    // The process stays for the next turn.
    assert!(!starts.lock().unwrap()[0].kill.is_cancelled());
}

#[tokio::test]
async fn a_message_from_the_app_is_not_dropped_by_a_restart_between_turns() {
    let directory = tempfile::tempdir().unwrap();
    let (spawn, starts) = fake_spawn();
    let live = session(directory.path(), spawn);
    let inbound: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    {
        let inbound = inbound.clone();
        live.set_hooks(LiveHooks {
            inbound: Arc::new(move |id, text| inbound.lock().unwrap().push((id, text))),
            changed: Arc::new(|| {}),
        });
    }
    // A first turn: the process runs a saved session.
    let running = {
        let live = live.clone();
        tokio::spawn(async move {
            live.run(
                turn("Hello", Vec::new(), None, &Events::default()),
                &CancellationToken::new(),
                &mut Vec::new(),
            )
            .await
        })
    };
    started(&starts, 1).await;
    let _remote = next_input(&starts, 0).await;
    let asked = next_input(&starts, 0).await;
    let uuid = asked["uuid"].as_str().unwrap().to_owned();
    say(
        &starts,
        0,
        &[replay(&uuid, "Hello"), assistant("Hi"), result()],
    );
    running.await.unwrap().unwrap();

    // A message from the app, not yet taken, while the chat's context is
    // cleared (a new chat wants a new session: a restart between turns).
    say(&starts, 0, &[replay("app-2", "From the app")]);
    while inbound.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    live.sync(
        json!({ "provider": "claude-code", "model": "haiku" }),
        Vec::new(),
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        starts.lock().unwrap().len(),
        1,
        "restarted under the app's message"
    );
    assert!(!starts.lock().unwrap()[0].kill.is_cancelled());

    // The agent takes it over on the process that holds it.
    let events: Events = Arc::default();
    let taking = {
        let (live, events) = (live.clone(), events.clone());
        tokio::spawn(async move {
            live.run(
                turn("From the app", Vec::new(), Some("app-2"), &events),
                &CancellationToken::new(),
                &mut Vec::new(),
            )
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    say(&starts, 0, &[assistant("Answered"), result()]);
    taking.await.unwrap().unwrap();
    assert!(
        events
            .lock()
            .unwrap()
            .contains(&TurnEvent::Message("Answered".into()))
    );
    // Once taken, the session catches up with the chat: a new one.
    live.sync(
        json!({ "provider": "claude-code", "model": "haiku" }),
        Vec::new(),
    );
    started(&starts, 2).await;
    assert!(starts.lock().unwrap()[0].kill.is_cancelled());
}
