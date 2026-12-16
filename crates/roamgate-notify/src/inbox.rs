//! The task inbox is shared with pre-Rust installations. Keep the original
//! SQLite column names and never persist the notification body or a lease.
use std::path::Path;

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_base::settings::settings_path;
use roamgate_base::sqlite::{SqliteDb, SqliteError, SqliteSpec, Synchronous, VersionRule};
use rusqlite::{TransactionBehavior, params};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;
const SCHEMA: &str = include_str!("../../../contract/storage/sqlite/task-inbox.sql");

pub struct Inbox(SqliteDb);

fn label(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect())
}

impl Inbox {
    pub fn open() -> Result<Self, SqliteError> {
        let context = DataContext::from_env(&ProcessEnv);
        let mut path = settings_path(&ProcessEnv, &context)?.into_os_string();
        path.push(".task-inbox.sqlite");
        Self::at(&context, Path::new(&path))
    }

    fn at(context: &DataContext, path: &Path) -> Result<Self, SqliteError> {
        let mut db = SqliteDb::open(
            context,
            path,
            SqliteSpec {
                name: "task inbox",
                busy_timeout_ms: 1000,
                foreign_keys: false,
                synchronous: Synchronous::Normal,
                incremental_vacuum: false,
                schema: SCHEMA,
                user_version: 1,
                versions: VersionRule::Exact,
            },
        )?;
        db.conn.execute_batch("PRAGMA secure_delete = ON")?;
        // The earliest Bun databases have no read flag. Recheck within a
        // write transaction so simultaneous opens cannot add it twice.
        if !has_read_flag(&db.conn)? {
            let tx = db
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !has_read_flag(&tx)? {
                tx.execute_batch(
                    "ALTER TABLE events ADD COLUMN isRead INTEGER NOT NULL DEFAULT 0",
                )?;
            }
            tx.commit()?;
        }
        Ok(Self(db))
    }

    pub fn add(
        &mut self,
        event: &Value,
        connection: &str,
        fingerprint: &str,
        name: &str,
        now: i64,
    ) -> Result<i64, SqliteError> {
        let text = |key: &str| event.get(key).and_then(Value::as_str);
        let tx = self.0.conn.transaction()?;
        tx.execute(
            "INSERT INTO events (receivedAt, kind, agent, title, connectionId, fingerprint,
             connectionLabel, workspaceLabel, tabLabel, workspaceId, paneId, terminalId)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                now,
                text("kind").unwrap_or("completed"),
                label(text("agent")).as_deref().unwrap_or("Agent"),
                label(text("title")),
                connection,
                fingerprint,
                label(Some(name)).as_deref().unwrap_or("Herdr"),
                label(text("workspaceLabel")),
                label(text("tabLabel")),
                text("workspaceId"),
                text("paneId"),
                text("terminalId")
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("DELETE FROM events WHERE receivedAt <= ?", [now - DAY])?;
        tx.execute(
            "DELETE FROM events WHERE id IN
             (SELECT id FROM events ORDER BY receivedAt DESC, id DESC LIMIT -1 OFFSET 500)",
            [],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn enrich(
        &self,
        id: i64,
        terminal: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<(), SqliteError> {
        self.0.conn.execute(
            "UPDATE events SET terminalId = COALESCE(?, terminalId),
             workspaceLabel = COALESCE(?, workspaceLabel) WHERE id = ?",
            params![terminal, label(workspace), id],
        )?;
        Ok(())
    }

    pub fn mark_read(&self, id: i64, now: i64) -> Result<(), SqliteError> {
        self.0.conn.execute(
            "UPDATE events SET isRead = 1 WHERE id = ? AND isRead = 0 AND receivedAt > ?",
            [id, now - DAY],
        )?;
        Ok(())
    }

    pub fn snapshot(
        &self,
        now: i64,
        summary: bool,
        mut generation: impl FnMut(&str, &str) -> Option<u64>,
    ) -> Result<Value, SqliteError> {
        let conn = &self.0.conn;
        if summary {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM events WHERE isRead = 0 AND receivedAt > ?",
                [now - DAY],
                |r| r.get(0),
            )?;
            return Ok(json!({"unreadCount": count}));
        }
        conn.execute("DELETE FROM events WHERE receivedAt <= ?", [now - DAY])?;
        let mut stmt = conn.prepare(
            "SELECT * FROM events WHERE receivedAt > ? ORDER BY receivedAt DESC, id DESC",
        )?;
        let mut rows = stmt.query([now - DAY])?;
        let mut entries = Vec::new();
        let mut unread = 0;
        while let Some(row) = rows.next()? {
            let text = |key: &str| row.get::<_, Option<String>>(key);
            let read: bool = row.get("isRead")?;
            if !read {
                unread += 1;
            }
            let connection: String = row.get("connectionId")?;
            let fingerprint: String = row.get("fingerprint")?;
            let target = match (text("workspaceId")?, text("paneId")?, text("terminalId")?) {
                (Some(w), Some(p), Some(t)) if !w.is_empty() && !p.is_empty() && !t.is_empty() => {
                    generation(&connection, &fingerprint).map(|g| {
                        json!({
                            "connectionId": connection, "runtimeGeneration": g, "workspaceId": w,
                            "paneId": p, "terminalId": t
                        })
                    })
                }
                _ => None,
            };
            entries.push(json!({
                "id": row.get::<_,i64>("id")?, "receivedAt": row.get::<_,i64>("receivedAt")?,
                "read": read, "kind": text("kind")?, "agent": text("agent")?, "title": text("title")?,
                "connectionLabel": text("connectionLabel")?, "workspaceLabel": text("workspaceLabel")?,
                "tabLabel": text("tabLabel")?, "target": target
            }));
        }
        Ok(json!({"entries": entries, "unreadCount": unread}))
    }
}

fn has_read_flag(conn: &rusqlite::Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('events') WHERE name = 'isRead')",
        [],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
