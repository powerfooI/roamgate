//! Continuing the sessions a restart cut mid-turn, on the test clock.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::limit_resume::restart::{PaneRecord, RestartStore};

fn tool_call() -> Value {
    json!({"type": "assistant", "isSidechain": false, "message": {"role": "assistant", "stop_reason": "tool_use", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {}}]}})
}

fn interrupted() -> Value {
    user_record("[Request interrupted by user]")
}

/// A pane whose transcript ends as `records` say.
fn pane(pane_id: &str, owner: PaneOwner, status: &str, records: &[Value]) -> FakePane {
    FakePane {
        pane: LimitPane {
            pane_id: pane_id.into(),
            session_id: format!("session-{pane_id}"),
            owner,
            status: status.into(),
            holder_gone: false,
            stop: None,
        },
        tail: jsonl(records),
    }
}

fn working(pane_id: &str) -> FakePane {
    pane(
        pane_id,
        PaneOwner::Terminal,
        "working",
        &[user_record("Fix the tests"), tool_call()],
    )
}

struct Restart {
    run: Setup,
    store: RestartStore,
    held: Arc<AtomicBool>,
}

fn restart_store(file: &std::path::Path, clock: &TestClock) -> RestartStore {
    let reading = clock.clone();
    RestartStore::new(
        StoreFile::File {
            context: roamgate_base::paths::DataContext::new(
                file.parent().unwrap(),
                roamgate_base::paths::Platform::current(),
                None,
            ),
            path: file.to_owned(),
            can_write: Arc::new(|| Ok(())),
        },
        Arc::new(move || reading.now()),
    )
}

/// A resumer of run `run` whose restart notes are in `file`.
fn setup_restart(
    connections: Vec<Arc<dyn LimitConnection>>,
    settings: LimitResumeSettings,
    file: &std::path::Path,
    run_id: &str,
    now: i64,
) -> Restart {
    let clock = TestClock::new(now);
    let store = restart_store(file, &clock);
    let held = Arc::new(AtomicBool::new(false));
    let holding = held.clone();
    let settings = Arc::new(Mutex::new(settings));
    let current = settings.clone();
    let connections = Arc::new(Mutex::new(connections));
    let listed = connections.clone();
    let reading = clock.clone();
    let resumer = LimitResumer::new(ResumerOptions {
        connections: Arc::new(move || {
            let list = listed.lock().unwrap().clone();
            Box::pin(async move { Ok(list) })
        }),
        settings: Arc::new(move || {
            let settings = current.lock().unwrap().clone();
            Box::pin(async move { Ok(settings) })
        }),
        store: LimitResumeStore::new(StoreFile::ReadOnly(None), Arc::new(move || reading.now())),
        on_change: None,
        on_task_stop: None,
        log: None,
        clock: Arc::new(clock.clone()),
        timings: Timings::default(),
        observer: false,
        restart: Some(RestartOptions {
            store: store.clone(),
            run: run_id.into(),
            hold: Some(Arc::new(move || {
                let held = holding.load(Ordering::SeqCst);
                Box::pin(async move { held })
            })),
        }),
    });
    Restart {
        run: Setup {
            resumer,
            clock,
            settings,
            changes: Arc::default(),
            notices: Arc::default(),
            store: LimitResumeStore::new(StoreFile::ReadOnly(None), Arc::new(|| 0)),
            connections,
        },
        store,
        held,
    }
}

fn set_pane(state: &Arc<Mutex<FakeState>>, index: usize, status: &str, holder_gone: bool) {
    let mut state = state.lock().unwrap();
    state.panes[index].pane.status = status.into();
    state.panes[index].pane.holder_gone = holder_gone;
}

fn noted(store: &RestartStore, pane_id: &str) -> Option<bool> {
    store.get("local", pane_id).map(|record| record.working)
}

#[tokio::test]
async fn a_terminal_cut_mid_turn_by_a_herdr_restart_is_continued_once() {
    let dir = tempfile::tempdir().unwrap();
    let (local, state) = fake("local", vec![working("w1:p1")]);
    state.lock().unwrap().generation = Some(1);
    let setup = setup_restart(
        vec![local],
        defaults(),
        &dir.path().join("r.json"),
        "run1",
        T0,
    );
    setup.run.resumer.scan_all().await;
    assert_eq!(noted(&setup.store, "w1:p1"), Some(true));
    // Herdr restarted: the connection is another generation, and Herdr
    // resumed Claude, idle at its prompt.
    state.lock().unwrap().generation = Some(2);
    // Claude still starting: its status is not known yet.
    set_pane(&state, 0, "unknown", false);
    setup.run.resumer.scan_all().await;
    setup.run.advance(1000).await;
    assert!(sent(&state).is_empty());
    assert_eq!(noted(&setup.store, "w1:p1"), Some(true));
    set_pane(&state, 0, "idle", false);
    setup.run.resumer.scan_all().await;
    setup.run.advance(1000).await;
    assert_eq!(
        sent(&state),
        vec![(
            "w1:p1".into(),
            PaneOwner::Terminal,
            defaults().restart_message
        )]
    );
    assert_eq!(noted(&setup.store, "w1:p1"), Some(false));
    setup.run.resumer.scan_all().await;
    setup.run.advance(60_000).await;
    assert_eq!(sent(&state).len(), 1);
    setup.run.resumer.stop();
}

#[tokio::test]
async fn a_turn_that_ended_while_watched_is_not_continued() {
    let dir = tempfile::tempdir().unwrap();
    let (local, state) = fake("local", vec![working("w1:p1")]);
    let setup = setup_restart(
        vec![local],
        defaults(),
        &dir.path().join("r.json"),
        "run1",
        T0,
    );
    setup.run.resumer.scan_all().await;
    set_pane(&state, 0, "idle", false);
    setup.run.resumer.scan_all().await;
    setup.run.advance(30_000).await;
    assert!(sent(&state).is_empty());
    assert_eq!(noted(&setup.store, "w1:p1"), Some(false));
    setup.run.resumer.stop();
}

#[tokio::test]
async fn after_a_restart_only_a_turn_cut_mid_flight_is_continued() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let ended = pane(
        "w1:p2",
        PaneOwner::Terminal,
        "working",
        &[user_record("Fix it"), answer_record()],
    );
    let stopped = pane(
        "w1:p3",
        PaneOwner::Terminal,
        "working",
        &[user_record("Fix it"), tool_call(), interrupted()],
    );
    let limited = paused(
        "w1:p4",
        Opts {
            status: "working",
            ..Opts::default()
        },
    );
    let (local, state) = fake("local", vec![working("w1:p1"), ended, stopped, limited]);
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    assert_eq!(noted(&before.store, "w1:p4"), Some(true));
    // The core restarts with the host: another run, every pane idle.
    for index in 0..4 {
        set_pane(&state, index, "idle", false);
    }
    let after = setup_restart(vec![local], defaults(), &file, "run2", T0 + 60_000);
    after.run.resumer.scan_all().await;
    after.run.advance(60_000).await;
    assert_eq!(sent_panes(&state), vec!["w1:p1".to_owned()]);
    // The limit resume has the one a usage limit stopped.
    assert_eq!(after.run.resumer.list("local").len(), 1);
    assert_eq!(noted(&after.store, "w1:p2"), Some(false));
    assert_eq!(noted(&after.store, "w1:p3"), Some(false));
    after.run.resumer.stop();
}

#[tokio::test]
async fn a_conversation_is_continued_once_its_holder_is_known_gone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let mut conversation = working("w2:p1");
    conversation.pane.owner = PaneOwner::Conversation;
    let (local, state) = fake("local", vec![conversation]);
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    // A new core: the holder is not read again yet, the session shows idle.
    set_pane(&state, 0, "idle", false);
    let after = setup_restart(vec![local], defaults(), &file, "run2", T0 + 10_000);
    after.run.resumer.scan_all().await;
    after.run.advance(30_000).await;
    assert!(sent(&state).is_empty());
    assert_eq!(noted(&after.store, "w2:p1"), Some(true));
    // The holder watch finds it gone and keeps the conversation stopped.
    set_pane(&state, 0, "idle", true);
    after.run.resumer.scan_all().await;
    after.run.advance(1000).await;
    assert_eq!(
        sent(&state),
        vec![(
            "w2:p1".into(),
            PaneOwner::Conversation,
            defaults().restart_message
        )]
    );
    after.run.resumer.stop();
}

#[tokio::test]
async fn with_the_setting_off_nothing_is_continued() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let (local, state) = fake("local", vec![working("w1:p1")]);
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    set_pane(&state, 0, "idle", false);
    let off = LimitResumeSettings {
        after_restart: false,
        ..defaults()
    };
    let after = setup_restart(vec![local], off, &file, "run2", T0);
    after.run.resumer.scan_all().await;
    after.run.advance(60_000).await;
    assert!(sent(&state).is_empty());
    after.run.resumer.stop();
}

#[tokio::test]
async fn many_sessions_go_ten_seconds_apart_and_none_while_a_game_runs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let (local, state) = fake(
        "local",
        vec![working("w1:p1"), working("w1:p2"), working("w1:p3")],
    );
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    for index in 0..3 {
        set_pane(&state, index, "idle", false);
    }
    let after = setup_restart(vec![local], defaults(), &file, "run2", T0);
    after.held.store(true, Ordering::SeqCst);
    after.run.resumer.scan_all().await;
    after.run.advance(120_000).await;
    assert!(sent(&state).is_empty());
    after.held.store(false, Ordering::SeqCst);
    // Looked at again a minute after it was held.
    after.run.advance(60_000).await;
    assert_eq!(sent(&state).len(), 1);
    after.run.advance(9_000).await;
    assert_eq!(sent(&state).len(), 1);
    after.run.advance(1_000).await;
    assert_eq!(sent(&state).len(), 2);
    after.run.advance(10_000).await;
    assert_eq!(sent_panes(&state), vec!["w1:p1", "w1:p2", "w1:p3"]);
    after.run.resumer.stop();
}

#[tokio::test]
async fn a_terminal_herdr_did_not_resume_gets_claude_resume_typed_then_is_continued() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let (local, state) = fake("local", vec![working("w1:p1")]);
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    // After the reboot the pane is a bare shell: Herdr lists no Claude.
    let gone = state.lock().unwrap().panes.remove(0);
    let after = setup_restart(vec![local], defaults(), &file, "run2", T0);
    after.run.resumer.scan_all().await;
    after.run.advance(29_000).await;
    after.run.resumer.scan_all().await;
    after.run.advance(1_000).await;
    assert!(state.lock().unwrap().shell.is_empty());
    after.run.advance(1_000).await;
    after.run.resumer.scan_all().await;
    after.run.advance(1_000).await;
    assert_eq!(
        state.lock().unwrap().shell,
        vec![("w1:p1".to_owned(), "session-w1:p1".to_owned())]
    );
    assert!(sent(&state).is_empty());
    // Claude runs there again, idle: it is continued.
    let mut back = gone;
    back.pane.status = "idle".into();
    state.lock().unwrap().panes.push(back);
    after.run.resumer.scan_all().await;
    after.run.advance(10_000).await;
    assert_eq!(sent_panes(&state), vec!["w1:p1"]);
    after.run.resumer.stop();
}

#[tokio::test]
async fn a_closed_pane_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let mut conversation = working("w2:p1");
    conversation.pane.owner = PaneOwner::Conversation;
    let (local, state) = fake("local", vec![conversation]);
    let setup = setup_restart(vec![local], defaults(), &file, "run1", T0);
    setup.run.resumer.scan_all().await;
    assert!(setup.store.get("local", "w2:p1").is_some());
    state.lock().unwrap().panes.clear();
    setup.run.resumer.scan_all().await;
    assert_eq!(setup.store.get("local", "w2:p1"), None::<PaneRecord>);
    setup.run.resumer.stop();
}

#[tokio::test]
async fn a_restart_sends_its_own_message_not_the_usage_limit_s() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.json");
    let (local, state) = fake("local", vec![working("w1:p1")]);
    let before = setup_restart(vec![local.clone()], defaults(), &file, "run1", T0);
    before.run.resumer.scan_all().await;
    before.run.resumer.stop();
    set_pane(&state, 0, "idle", false);
    let settings = LimitResumeSettings {
        message: "The limit reset.".into(),
        restart_message: "Back after the reboot: go on.".into(),
        ..defaults()
    };
    let after = setup_restart(vec![local], settings, &file, "run2", T0);
    after.run.resumer.scan_all().await;
    after.run.advance(1000).await;
    assert_eq!(
        sent(&state),
        vec![(
            "w1:p1".into(),
            PaneOwner::Terminal,
            "Back after the reboot: go on.".into()
        )]
    );
    assert!(defaults().restart_message.starts_with("Roamgate restarted"));
    after.run.resumer.stop();
}
