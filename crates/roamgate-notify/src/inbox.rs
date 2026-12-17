//! The task inbox is shared with pre-Rust installations. Keep the original
//! SQLite column names and never persist the notification body or a lease.
//!
//! The server holds one connection to it ([`SharedInbox::server`]), opened
//! on first use, again after a failed open or a close, and closed when the
//! server stops. An event's terminal and workspace label, read from Herdr
//! after its receipt is committed, are added to its row only while the
//! connection that kept it is still open.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_base::settings::{js_trim, settings_path};
use roamgate_base::sqlite::{SqliteDb, SqliteError, SqliteSpec, Synchronous, VersionRule};
use rusqlite::{TransactionBehavior, params};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;
const SCHEMA: &str = include_str!("../../../contract/storage/sqlite/task-inbox.sql");

pub struct Inbox(SqliteDb);

/// A label as kept: trimmed as JavaScript trims, at most 200 UTF-16 units
/// (the Bun server's `slice(0, 200)`), None when empty.
fn label(text: Option<&str>) -> Option<String> {
    let mut units = 0;
    let kept: String = js_trim(text?)
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 200
        })
        .collect();
    (!kept.is_empty()).then_some(kept)
}

/// `<settings.json>.task-inbox.sqlite`.
pub fn inbox_path(context: &DataContext) -> Result<PathBuf, SqliteError> {
    let mut path = settings_path(&ProcessEnv, context)?.into_os_string();
    path.push(".task-inbox.sqlite");
    Ok(PathBuf::from(path))
}

/// Where a shared inbox's file is, asked at each opening.
pub type PathFn = Arc<dyn Fn() -> Result<PathBuf, SqliteError> + Send + Sync>;

/// An event kept by a [`SharedInbox`]: its row, and which opening kept it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub id: i64,
    opening: u64,
}

/// One connection to the inbox for the server's life.
pub struct SharedInbox {
    context: DataContext,
    path: PathFn,
    open: Mutex<Option<(Inbox, u64)>>,
    openings: AtomicU64,
}

impl SharedInbox {
    pub fn new(context: DataContext, path: PathFn) -> Self {
        Self {
            context,
            path,
            open: Mutex::new(None),
            openings: AtomicU64::new(0),
        }
    }

    /// The server's inbox, next to its settings file.
    pub fn server() -> &'static SharedInbox {
        static SERVER: OnceLock<SharedInbox> = OnceLock::new();
        SERVER.get_or_init(|| {
            let context = DataContext::from_env(&ProcessEnv);
            let paths = context.clone();
            Self::new(context, Arc::new(move || inbox_path(&paths)))
        })
    }

    fn lock(&self) -> MutexGuard<'_, Option<(Inbox, u64)>> {
        self.open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn with<T>(
        &self,
        run: impl FnOnce(&mut Inbox, u64) -> Result<T, SqliteError>,
    ) -> Result<T, SqliteError> {
        let mut open = self.lock();
        if open.is_none() {
            let inbox = Inbox::at(&self.context, &(self.path)()?)?;
            *open = Some((inbox, self.openings.fetch_add(1, Ordering::SeqCst) + 1));
        }
        let (inbox, opening) = open.as_mut().expect("opened");
        run(inbox, *opening)
    }

    /// Keeps a task event at once; see [`Inbox::add`].
    pub fn add(
        &self,
        event: &Value,
        connection: &str,
        fingerprint: &str,
        name: &str,
        now: i64,
    ) -> Result<Receipt, SqliteError> {
        self.with(|inbox, opening| {
            let id = inbox.add(event, connection, fingerprint, name, now)?;
            Ok(Receipt { id, opening })
        })
    }

    /// Adds what Herdr said of a kept event's pane and workspace, unless the
    /// connection that kept it was closed since.
    pub fn enrich(
        &self,
        receipt: Receipt,
        terminal: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<(), SqliteError> {
        match self.lock().as_ref() {
            Some((inbox, opening)) if *opening == receipt.opening => {
                inbox.enrich(receipt.id, terminal, workspace)
            }
            _ => Ok(()),
        }
    }

    pub fn mark_read(&self, id: i64, now: i64) -> Result<(), SqliteError> {
        self.with(|inbox, _| inbox.mark_read(id, now))
    }

    pub fn snapshot(
        &self,
        now: i64,
        summary: bool,
        generation: impl FnMut(&str, &str) -> Option<u64>,
    ) -> Result<Value, SqliteError> {
        self.with(|inbox, _| inbox.snapshot(now, summary, generation))
    }

    /// Closes the connection; the next use opens it again.
    pub fn close(&self) {
        self.lock().take();
    }
}

impl Inbox {
    fn at(context: &DataContext, path: &Path) -> Result<Self, SqliteError> {
        let mut db = SqliteDb::open(
            context,
            path,
            SqliteSpec {
                name: "task inbox",
                busy_timeout_ms: 1000,
                foreign_keys: false,
                synchronous: Synchronous::Full,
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
mod tests;
