use roamgate_base::paths::Platform;

use super::*;

const HOUR: i64 = 60 * 60 * 1_000;

fn shared(dir: &Path, path: PathBuf) -> SharedInbox {
    SharedInbox::new(
        DataContext::new(dir, Platform::Unix, None),
        Arc::new(move || Ok(path.clone())),
    )
}

fn entries(inbox: &SharedInbox, now: i64, generation: Option<u64>) -> Vec<Value> {
    let snapshot = inbox.snapshot(now, false, |_, _| generation).unwrap();
    snapshot["entries"].as_array().unwrap().clone()
}

fn unread(inbox: &SharedInbox, now: i64) -> Value {
    inbox.snapshot(now, true, |_, _| None).unwrap()["unreadCount"].clone()
}

#[test]
fn migrates_bun_and_preserves_read_state_and_target_identity() -> Result<(), SqliteError> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("settings.json.task-inbox.sqlite");
    let context = DataContext::from_env(&ProcessEnv);
    let legacy = rusqlite::Connection::open(&path)?;
    legacy.execute_batch(&SCHEMA.replace(",\n  isRead INTEGER NOT NULL DEFAULT 0", ""))?;
    legacy.execute_batch(
        "INSERT INTO events (receivedAt, kind, agent, connectionId,
        fingerprint, connectionLabel) VALUES (1, 'blocked', 'Agent', 'a', 'old', 'Home')",
    )?;
    drop(legacy);
    let mut db = Inbox::at(&context, &path)?;
    db.mark_read(1, 2)?;
    let event = json!({"kind":"completed","workspaceId":"w","paneId":"p","body":"private"});
    let id = db.add(&event, "a", "new", "Home", 2)?;
    db.enrich(id, Some("t"), Some(" Work "))?;
    drop(db);
    let db = Inbox::at(&context, &path)?;
    let list = db.snapshot(3, false, |c, f| (c == "a" && f == "new").then_some(7))?;
    assert_eq!(list["unreadCount"], 1);
    assert_eq!(list["entries"][1]["read"], true);
    let entry = &list["entries"][0];
    assert_eq!(entry["target"]["runtimeGeneration"], 7);
    assert_eq!(entry["workspaceLabel"], "Work");
    assert!(entry.get("body").is_none());
    assert!(db.snapshot(3, false, |_, _| None)?["entries"][0]["target"].is_null());
    assert_eq!(
        db.snapshot(DAY + 2, true, |_, _| None)?,
        json!({"unreadCount":0})
    );
    assert_eq!(
        db.snapshot(DAY + 2, false, |_, _| None)?["entries"],
        json!([])
    );
    Ok(())
}

/// task-inbox.test.ts: "task history survives reopening, expires, and
/// routes against the current connection".
#[test]
fn task_history_survives_reopening_expires_and_routes_against_the_current_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inbox.sqlite");
    let first = shared(dir.path(), path.clone());
    let second = shared(dir.path(), path.clone());
    let at = 30 * HOUR;
    let event = |terminal: &str, kind: &str| json!({"agent": "Codex", "workspaceId": "w1", "paneId": "w1:p1", "terminalId": terminal, "kind": kind});
    first
        .add(
            &event("term-a", "completed"),
            "alpha",
            "host-a",
            "Alpha",
            at,
        )
        .unwrap();
    second
        .add(
            &event("term-b", "blocked"),
            "beta",
            "host-b",
            "Beta",
            at + 1,
        )
        .unwrap();
    second
        .add(
            &json!({"agent": "Agent", "kind": "completed", "title": "Custom notification"}),
            "alpha",
            "host-a",
            "Alpha",
            at + 2,
        )
        .unwrap();
    first.close();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let snapshot = first
        .snapshot(at + 2, false, |_, fingerprint| {
            (fingerprint == "host-a").then_some(7)
        })
        .unwrap();
    let listed = snapshot["entries"].as_array().unwrap();
    let pairs: Vec<(&str, &str)> = listed
        .iter()
        .map(|entry| {
            (
                entry["connectionLabel"].as_str().unwrap(),
                entry["kind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        [
            ("Alpha", "completed"),
            ("Beta", "blocked"),
            ("Alpha", "completed")
        ]
    );
    let targets: Vec<&Value> = listed.iter().map(|entry| &entry["target"]).collect();
    assert_eq!(
        targets,
        [
            &Value::Null,
            &Value::Null,
            &json!({
                "connectionId": "alpha",
                "runtimeGeneration": 7,
                "workspaceId": "w1",
                "paneId": "w1:p1",
                "terminalId": "term-a",
            }),
        ]
    );
    assert!(listed[2].get("fingerprint").is_none());
    let titles: Vec<Value> = entries(&second, at + 24 * HOUR + 1, Some(10))
        .iter()
        .map(|entry| entry["title"].clone())
        .collect();
    assert_eq!(titles, [json!("Custom notification")]);
}

/// task-inbox.test.ts: "task receipts persist while optional metadata
/// reads are pending".
#[test]
fn task_receipts_persist_while_optional_metadata_reads_are_pending() {
    let dir = tempfile::tempdir().unwrap();
    let at = 30 * HOUR;
    let inbox = shared(dir.path(), dir.path().join("inbox.sqlite"));
    let event =
        json!({"kind": "blocked", "agent": "Codex", "workspaceId": "w1", "paneId": "w1:p1"});

    // The receipt is kept before the metadata comes.
    let receipt = inbox.add(&event, "alpha", "host-a", "Alpha", at).unwrap();
    let before = entries(&inbox, at, Some(1)).remove(0);
    assert_eq!(before["receivedAt"], at);
    assert_eq!(before["workspaceLabel"], Value::Null);
    assert_eq!(before["target"], Value::Null);
    inbox
        .enrich(receipt, Some("term-a"), Some("Alpha workspace"))
        .unwrap();
    let listed = entries(&inbox, at, Some(1));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], before["id"]);
    assert_eq!(listed[0]["receivedAt"], at);
    assert_eq!(listed[0]["workspaceLabel"], "Alpha workspace");
    assert_eq!(listed[0]["target"]["terminalId"], "term-a");

    // A restart while the metadata is read: the receipt stays as it was.
    let pending = inbox
        .add(&event, "alpha", "host-a", "Alpha", at + 1)
        .unwrap();
    inbox.close();
    let after_restart = entries(&inbox, at + 1, Some(1));
    let kept: Vec<(Value, Value)> = after_restart
        .iter()
        .map(|entry| (entry["receivedAt"].clone(), entry["workspaceLabel"].clone()))
        .collect();
    assert_eq!(
        kept,
        [
            (json!(at + 1), Value::Null),
            (json!(at), json!("Alpha workspace")),
        ]
    );
    inbox
        .enrich(pending, Some("term-a"), Some("Alpha workspace"))
        .unwrap();
    assert_eq!(entries(&inbox, at + 1, Some(1)), after_restart);
}

/// task-inbox.test.ts: "read state migrates existing receipts and is
/// shared across inbox clients".
#[test]
fn read_state_migrates_existing_receipts_and_is_shared_across_inbox_clients() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inbox.sqlite");
    let first = shared(dir.path(), path.clone());
    let second = shared(dir.path(), path.clone());
    let at = 30 * HOUR;
    first
        .add(
            &json!({"agent": "Codex", "kind": "completed"}),
            "alpha",
            "host-a",
            "Alpha",
            at,
        )
        .unwrap();
    first.close();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("ALTER TABLE events DROP COLUMN isRead")
        .unwrap();

    assert_eq!(unread(&second, at), 1);
    let entry = entries(&first, at, None).remove(0);
    assert_eq!(entry["read"], false);
    assert_eq!(entry["target"], Value::Null);
    let id = entry["id"].as_i64().unwrap();
    first.mark_read(id, at).unwrap();
    second.mark_read(id, at).unwrap();
    assert_eq!(unread(&second, at), 0);
    let mut read = entry.clone();
    read["read"] = json!(true);
    assert_eq!(entries(&second, at, None), [read]);

    second
        .add(
            &json!({"agent": "Codex", "kind": "blocked"}),
            "alpha",
            "host-a",
            "Alpha",
            at,
        )
        .unwrap();
    first.close();
    assert_eq!(unread(&first, at), 1);
    let states: Vec<Value> = entries(&first, at, None)
        .iter()
        .map(|entry| entry["read"].clone())
        .collect();
    assert_eq!(states, [json!(false), json!(true)]);
    assert_eq!(unread(&second, at + 24 * HOUR), 0);
    assert!(entries(&second, at + 24 * HOUR, None).is_empty());
}

/// A file the Bun server made (no user_version, the same table) opens.
#[test]
fn a_bun_inbox_file_opens_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inbox.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO events (receivedAt, kind, agent, connectionId, fingerprint, connectionLabel) VALUES (?, 'completed', 'Codex', 'alpha', 'host-a', 'Alpha')",
            params![30 * HOUR],
        )
        .unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let inbox = shared(dir.path(), path);
    assert_eq!(unread(&inbox, 30 * HOUR + 1), 1);
}

/// The connection is opened again after a failed open.
#[test]
fn a_failed_open_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("later").join("inbox.sqlite");
    let blocker = dir.path().join("later");
    std::fs::write(&blocker, "not a directory").unwrap();
    let inbox = shared(dir.path(), path);
    assert!(inbox.snapshot(30 * HOUR, true, |_, _| None).is_err());
    std::fs::remove_file(&blocker).unwrap();
    assert_eq!(unread(&inbox, 30 * HOUR), 0);
}

#[test]
fn labels_are_trimmed_and_cut_at_200_utf16_units() {
    assert_eq!(label(Some("  x  ")).as_deref(), Some("x"));
    assert_eq!(label(Some("\u{feff} x \u{feff}")).as_deref(), Some("x"));
    assert_eq!(label(Some("   ")), None);
    assert_eq!(label(None), None);
    assert_eq!(label(Some(&"a".repeat(300))).unwrap().len(), 200);
    assert_eq!(
        label(Some(&"\u{1F600}".repeat(150)))
            .unwrap()
            .chars()
            .count(),
        100
    );
}
