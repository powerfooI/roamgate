//! `<work>/work.sqlite`: the board's projects and items, one row each with
//! the record as JSON (as the store serialises it), written per change.
//!
//! Opened through [`SqliteDb::open`], the server's one open path of its
//! databases (0700 directory, 0600 files never followed through a link,
//! WAL, `synchronous = FULL`), schema version 1 (any other refused). `seq`
//! keeps the board's order: an item or project keeps its place when it
//! changes, a new one goes last. An item's `rank` is its place in the
//! user's order, outside its record, so a move writes it alone. It came
//! after version 1 and is added in place (`ALTER TABLE`), keeping the
//! version: an older Roamgate, which refuses any other, still opens the
//! board after a rollback, names the columns it writes and leaves the
//! ranks as they are. `meta` says where the rows came from:
//! `migrated` is the date `work.json` was moved in, `migrated_sha256` the
//! digest of that file, so a start that finds it again knows whether it
//! is the same file (a migration cut short before its rename) or a newer
//! one (refused, never dropped).
//!
//! The readers that do not own the board (a shadow read, the voice
//! companion's state line, the local history) open it read-only.

use std::path::Path;

use roamgate_base::paths::DataContext;
use roamgate_base::sqlite::{SqliteDb, SqliteSpec, Synchronous, VersionRule};
use rusqlite::{OpenFlags, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use crate::store::WorkError;

pub const WORK_DB: &str = "work.sqlite";
pub const SCHEMA_VERSION: i64 = 1;

/// The schema (contract/storage/sqlite/work.sql).
pub const SCHEMA: &str = "
  CREATE TABLE projects (
    id TEXT PRIMARY KEY, seq INTEGER NOT NULL, data TEXT NOT NULL
  ) STRICT;
  CREATE TABLE items (
    id TEXT PRIMARY KEY, seq INTEGER NOT NULL, project TEXT NOT NULL,
    data TEXT NOT NULL, rank TEXT
  ) STRICT;
  CREATE INDEX items_seq ON items(seq);
  CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
";

fn spec() -> SqliteSpec<'static> {
    SqliteSpec {
        name: "work",
        busy_timeout_ms: 5_000,
        foreign_keys: false,
        synchronous: Synchronous::Full,
        incremental_vacuum: false,
        schema: SCHEMA,
        user_version: SCHEMA_VERSION,
        versions: VersionRule::Exact,
    }
}

fn failed(error: impl std::fmt::Display) -> WorkError {
    WorkError::other(format!("the Work store: {error}"))
}

/// The rows as read: projects and items, in their order.
pub type BoardRows = (Vec<Value>, Vec<Value>);

/// The open database of the board's owner.
pub struct WorkDb {
    db: SqliteDb,
}

impl WorkDb {
    /// Opens (or creates) `directory/work.sqlite`.
    pub fn open(context: &DataContext, directory: &Path) -> Result<Self, WorkError> {
        let db = SqliteDb::open(context, &directory.join(WORK_DB), spec()).map_err(failed)?;
        additions(&db.conn).map_err(failed)?;
        Ok(Self { db })
    }

    pub fn path(&self) -> &Path {
        self.db.path()
    }

    /// Every row, in the board's order, each item with its rank.
    pub fn load(&self) -> Result<BoardRows, WorkError> {
        load(&self.db.conn, true).map_err(failed)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>, WorkError> {
        self.db
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)
    }

    /// Writes a project's row (its place kept, a new one last).
    pub fn put_project(&self, id: &str, project: &impl Serialize) -> Result<(), WorkError> {
        put(&self.db.conn, "projects", id, None, project).map_err(failed)
    }

    /// Writes an item's row (its place kept, a new one last).
    pub fn put_item(
        &self,
        id: &str,
        project: &str,
        item: &impl Serialize,
    ) -> Result<(), WorkError> {
        put(&self.db.conn, "items", id, Some(project), item).map_err(failed)
    }

    /// Sets items' ranks, in one transaction, their records untouched.
    pub fn set_ranks(&self, ranks: &[(String, String)]) -> Result<(), WorkError> {
        let transaction = self.db.conn.unchecked_transaction().map_err(failed)?;
        for (id, rank) in ranks {
            transaction
                .prepare_cached("UPDATE items SET rank = ? WHERE id = ?")
                .and_then(|mut statement| statement.execute(params![rank, id]))
                .map_err(failed)?;
        }
        transaction.commit().map_err(failed)
    }

    pub fn delete_project(&self, id: &str) -> Result<(), WorkError> {
        self.db
            .conn
            .prepare_cached("DELETE FROM projects WHERE id = ?")
            .and_then(|mut statement| statement.execute(params![id]))
            .map(drop)
            .map_err(failed)
    }

    pub fn delete_item(&self, id: &str) -> Result<(), WorkError> {
        self.db
            .conn
            .prepare_cached("DELETE FROM items WHERE id = ?")
            .and_then(|mut statement| statement.execute(params![id]))
            .map(drop)
            .map_err(failed)
    }

    /// Moves a board in, in one transaction: its projects and items in
    /// their order (a later row of the same id replaces an earlier one,
    /// keeping its place), and the `meta` rows given.
    pub fn import(
        &mut self,
        projects: &[(String, Value)],
        items: &[(String, String, Value)],
        meta: &[(&str, &str)],
    ) -> Result<(), WorkError> {
        let transaction = self.db.conn.transaction().map_err(failed)?;
        for (id, project) in projects {
            put(&transaction, "projects", id, None, project).map_err(failed)?;
        }
        for (id, project, item) in items {
            put(&transaction, "items", id, Some(project), item).map_err(failed)?;
        }
        for (key, value) in meta {
            transaction
                .execute(
                    "INSERT INTO meta (key, value) VALUES (?, ?)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )
                .map_err(failed)?;
        }
        transaction.commit().map_err(failed)?;
        self.db.protect().map_err(failed)
    }
}

/// Adds what came after version 1, in place.
fn additions(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let has_rank: bool = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'rank'",
        [],
        |row| row.get::<_, i64>(0).map(|count| count > 0),
    )?;
    if !has_rank {
        conn.execute_batch("ALTER TABLE items ADD COLUMN rank TEXT")?;
    }
    Ok(())
}

fn put(
    conn: &rusqlite::Connection,
    table: &str,
    id: &str,
    project: Option<&str>,
    record: &impl Serialize,
) -> rusqlite::Result<()> {
    let to_sql =
        |error: serde_json::Error| rusqlite::Error::ToSqlConversionFailure(Box::new(error));
    match project {
        Some(project) => {
            // The rank has its own column: the record is written without it.
            let mut value = serde_json::to_value(record).map_err(to_sql)?;
            let rank = value
                .as_object_mut()
                .and_then(|object| object.remove("rank"))
                .and_then(|rank| rank.as_str().map(str::to_owned));
            let data = serde_json::to_string(&value).map_err(to_sql)?;
            conn.prepare_cached(
                "INSERT INTO items (id, seq, project, data, rank)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM items), ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET project = excluded.project, data = excluded.data, rank = excluded.rank",
            )?
            .execute(params![id, project, data, rank])
        }
        None => {
            let data = serde_json::to_string(record).map_err(to_sql)?;
            conn.prepare_cached(&format!(
                "INSERT INTO {table} (id, seq, data)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM {table}), ?2)
                 ON CONFLICT(id) DO UPDATE SET data = excluded.data"
            ))?
            .execute(params![id, data])
        }
    }
    .map(drop)
}

/// The rows; `ranks`: each item's rank put in its record (the owner's
/// read; the other readers, the local history among them, leave it out).
fn load(conn: &rusqlite::Connection, ranks: bool) -> rusqlite::Result<BoardRows> {
    let rows = |sql: &str| -> rusqlite::Result<Vec<Value>> {
        let mut statement = conn.prepare(sql)?;
        let texts = statement
            .query_map([], |row| {
                let rank = if row.as_ref().column_count() > 1 {
                    row.get::<_, Option<String>>(1)?
                } else {
                    None
                };
                Ok((row.get::<_, String>(0)?, rank))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        // A row this build cannot read is skipped, as a bad entry of
        // work.json was.
        Ok(texts
            .iter()
            .filter_map(|(text, rank)| {
                let mut value: Value = serde_json::from_str(text).ok()?;
                if let (Some(rank), Value::Object(object)) = (rank, &mut value) {
                    object.insert("rank".into(), Value::String(rank.clone()));
                }
                Some(value)
            })
            .collect())
    };
    Ok((
        rows("SELECT data FROM projects ORDER BY seq")?,
        rows(if ranks {
            "SELECT data, rank FROM items ORDER BY seq"
        } else {
            "SELECT data FROM items ORDER BY seq"
        })?,
    ))
}

/// The board's rows read without writing, by a reader that does not own
/// it: None when there is no database (or not one made yet).
pub fn read_rows(directory: &Path) -> Result<Option<BoardRows>, String> {
    let path = directory.join(WORK_DB);
    if !path.exists() {
        return Ok(None);
    }
    let conn = rusqlite::Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| error.to_string())?;
    conn.busy_timeout(std::time::Duration::from_millis(5_000))
        .map_err(|error| error.to_string())?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if version == 0 {
        return Ok(None);
    }
    if version != SCHEMA_VERSION {
        return Err("Unsupported work database".into());
    }
    load(&conn, false)
        .map(Some)
        .map_err(|error| error.to_string())
}
