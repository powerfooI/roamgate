//! Antigravity CLI's sessions: one SQLite database per conversation,
//! `<conversations>/<id>.db`, whose `steps` rows hold protobuf messages
//! (the fields [`crate::antigravity`] reads); `session/load` over ACP
//! opens it by id.
//!
//! Verified with agy 1.5.30 (2026-12-12), from scratch: a database with
//! `trajectory_meta` (its `cascade_id` the file's id) and these steps
//! loads, and the model (Gemini and Claude) answers from user text,
//! inline image bytes, and tool calls under names agy does not have
//! (`Bash`, MCP names, Claude-style ids), with no thought signature.
//! - user message: type 14, `19 = {2: text, 3: {1: text}, 9: images}`;
//! - the assistant: type 15, `20 = {1: text, 8: text, 7: calls}`, a call
//!   `{1: id, 2: name, 3: arguments as JSON}`;
//! - a tool's result: type 132, `140 = {1: [{1: argument, 2: value}],
//!   2: {1: output}}`, its call again in its metadata's field 4.
//!
//! Each step's payload must say it is done (field 4 = 3), or the model
//! never sees it. Thinking (20.3) is never written: agy does not send it
//! to the model anyway.

use serde_json::Value;

use super::{SessionWriter, Transcript, Turn, WriteContext, derived_uuid, turn_ms};

pub struct AgyWriter;

const STEP_USER: u64 = 14;
const STEP_PLANNER: u64 = 15;
const STEP_TOOL: u64 = 132;
const DONE: u64 = 3;
const SOURCE_USER: u64 = 4;
const SOURCE_MODEL: u64 = 2;

/// agy 1.5.30's tables, as it creates them.
const SCHEMA: &str = "
CREATE TABLE `trajectory_meta` (`trajectory_id` text,`cascade_id` text,`trajectory_type` integer,`source` integer,PRIMARY KEY (`trajectory_id`));
CREATE TABLE `steps` (`idx` integer,`step_type` integer NOT NULL DEFAULT 0,`status` integer NOT NULL DEFAULT 0,`has_subtrajectory` numeric NOT NULL DEFAULT false,`metadata` blob,`error_details` blob,`permissions` blob,`task_details` blob,`render_info` blob,`step_payload` blob,`step_format` integer NOT NULL DEFAULT 0,PRIMARY KEY (`idx`));
CREATE INDEX `idx_steps_status` ON `steps`(`status`);
CREATE INDEX `idx_steps_step_type` ON `steps`(`step_type`);
CREATE TABLE `gen_metadata` (`idx` integer,`data` blob,`size` integer NOT NULL DEFAULT 0,PRIMARY KEY (`idx`));
CREATE TABLE `executor_metadata` (`idx` integer,`data` blob,PRIMARY KEY (`idx`));
CREATE TABLE `parent_references` (`idx` integer,`data` blob,PRIMARY KEY (`idx`));
CREATE TABLE `trajectory_metadata_blob` (`id` text DEFAULT \"main\",`data` blob,PRIMARY KEY (`id`));
CREATE TABLE `battle_mode_infos` (`idx` integer,`data` blob,PRIMARY KEY (`idx`));
";

fn varint(mut n: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// A varint field.
fn fv(field: u64, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    varint(field << 3, &mut out);
    varint(value, &mut out);
    out
}

/// A length-delimited field.
fn fb(field: u64, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    varint((field << 3) | 2, &mut out);
    varint(data.len() as u64, &mut out);
    out.extend_from_slice(data);
    out
}

fn timestamp(ms: i64) -> Vec<u8> {
    let secs = ms.div_euclid(1000) as u64;
    let nanos = (ms.rem_euclid(1000) * 1_000_000) as u64;
    let mut out = fv(1, secs);
    if nanos > 0 {
        out.extend(fv(2, nanos));
    }
    out
}

fn arguments_json(arguments: &Value) -> String {
    arguments.to_string()
}

/// A `ToolCall`: id, name, arguments.
fn tool_call(id: &str, name: &str, arguments: &Value) -> Vec<u8> {
    [
        fb(1, id.as_bytes()),
        fb(2, name.as_bytes()),
        fb(3, arguments_json(arguments).as_bytes()),
    ]
    .concat()
}

/// One step: its type, its payload (with its metadata), its metadata.
struct Step {
    kind: u64,
    metadata: Vec<u8>,
    payload: Vec<u8>,
}

/// The conversation's steps, in order.
fn steps(
    transcript: &Transcript,
    ctx: &WriteContext,
    trajectory_id: &str,
    first: u64,
) -> Vec<Step> {
    let mut out = Vec::new();
    let mut idx = first;
    let meta = |at: i64, source: u64, call: Option<&[u8]>, idx: u64| {
        let mut m = fb(1, &timestamp(at));
        m.extend(fv(3, source));
        if let Some(call) = call {
            m.extend(fb(4, call));
        }
        let mut ids = fb(1, trajectory_id.as_bytes());
        if idx > 0 {
            ids.extend(fv(2, idx));
        }
        ids.extend(fb(4, ctx.session_id.as_bytes()));
        m.extend(fb(20, &ids));
        m
    };
    let push = |kind: u64, metadata: Vec<u8>, body: Vec<u8>, out: &mut Vec<Step>| {
        let mut payload = fv(1, kind);
        payload.extend(fv(4, DONE));
        payload.extend(fb(5, &metadata));
        payload.extend(body);
        out.push(Step {
            kind,
            metadata,
            payload,
        });
    };
    for turn in &transcript.turns {
        let at = turn_ms(turn, ctx.now_ms);
        match turn {
            Turn::User { text, images, .. } => {
                let mut user = fb(2, text.as_bytes());
                user.extend(fb(3, &fb(1, text.as_bytes())));
                for image in images {
                    use base64::Engine;
                    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&image.data)
                    else {
                        continue;
                    };
                    let mut item = fb(1, image.media_type.as_bytes());
                    item.extend(fb(2, &bytes));
                    user.extend(fb(9, &item));
                }
                push(
                    STEP_USER,
                    meta(at, SOURCE_USER, None, idx),
                    fb(19, &user),
                    &mut out,
                );
                idx += 1;
            }
            Turn::Assistant { text, calls, .. } => {
                let mut planner = Vec::new();
                if !text.is_empty() {
                    planner.extend(fb(1, text.as_bytes()));
                    planner.extend(fb(8, text.as_bytes()));
                }
                for call in calls {
                    planner.extend(fb(7, &tool_call(&call.id, &call.name, &call.arguments)));
                }
                push(
                    STEP_PLANNER,
                    meta(at, SOURCE_MODEL, None, idx),
                    fb(20, &planner),
                    &mut out,
                );
                idx += 1;
                for call in calls {
                    let encoded = tool_call(&call.id, &call.name, &call.arguments);
                    let mut result = Vec::new();
                    if let Value::Object(arguments) = &call.arguments {
                        for (key, value) in arguments {
                            let value = match value {
                                Value::String(text) => text.clone(),
                                other => other.to_string(),
                            };
                            result.extend(fb(
                                1,
                                &[fb(1, key.as_bytes()), fb(2, value.as_bytes())].concat(),
                            ));
                        }
                    }
                    result.extend(fb(2, &fb(1, call.output.as_bytes())));
                    push(
                        STEP_TOOL,
                        meta(at, SOURCE_MODEL, Some(&encoded), idx),
                        fb(140, &result),
                        &mut out,
                    );
                    idx += 1;
                }
            }
        }
    }
    out
}

impl SessionWriter for AgyWriter {
    fn agent(&self) -> &'static str {
        "agy"
    }

    fn new_session_id(&self, _now_ms: i64) -> String {
        roamgate_base::paths::random_uuid()
    }

    fn relative_path(&self, ctx: &WriteContext) -> String {
        format!("{}.db", ctx.session_id)
    }

    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let path = dir.path().join("conversation.db");
        let trajectory_id = derived_uuid(&ctx.session_id, 0);
        {
            let db = rusqlite::Connection::open(&path).map_err(|e| e.to_string())?;
            db.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
            db.pragma_update(None, "user_version", 1)
                .map_err(|e| e.to_string())?;
            db.execute(
                "INSERT INTO trajectory_meta VALUES (?1, ?2, 4, 17)",
                rusqlite::params![trajectory_id, ctx.session_id],
            )
            .map_err(|e| e.to_string())?;
            let uri = format!("file://{}", ctx.cwd);
            let blob = [
                fb(1, &[fb(1, uri.as_bytes()), fb(2, uri.as_bytes())].concat()),
                fb(2, &timestamp(ctx.now_ms)),
                fb(6, ctx.session_id.as_bytes()),
                fb(7, uri.as_bytes()),
            ]
            .concat();
            db.execute(
                "INSERT INTO trajectory_metadata_blob VALUES ('main', ?1)",
                rusqlite::params![blob],
            )
            .map_err(|e| e.to_string())?;
            insert_steps(&db, steps(transcript, ctx, &trajectory_id, 0), 0)?;
            // agy runs its databases in WAL mode; written back whole.
            let _: String = db
                .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
                .map_err(|e| e.to_string())?;
            db.close().map_err(|(_, e)| e.to_string())?;
        }
        std::fs::read(&path).map_err(|e| e.to_string())
    }

    /// Its steps after the database's last, in its trajectory.
    fn append(
        &self,
        existing: &[u8],
        transcript: &Transcript,
        ctx: &WriteContext,
    ) -> Result<Vec<u8>, String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let path = dir.path().join("conversation.db");
        std::fs::write(&path, existing).map_err(|e| e.to_string())?;
        {
            let db = rusqlite::Connection::open(&path).map_err(|e| e.to_string())?;
            let trajectory_id: String = db
                .query_row(
                    "SELECT trajectory_id FROM trajectory_meta ORDER BY cascade_id = ?1 DESC LIMIT 1",
                    rusqlite::params![ctx.session_id],
                    |row| row.get(0),
                )
                .map_err(|e| format!("no trajectory in the session: {e}"))?;
            let next: i64 = db
                .query_row("SELECT COALESCE(MAX(idx) + 1, 0) FROM steps", [], |row| {
                    row.get(0)
                })
                .map_err(|e| e.to_string())?;
            insert_steps(
                &db,
                steps(transcript, ctx, &trajectory_id, next as u64),
                next,
            )?;
            db.close().map_err(|(_, e)| e.to_string())?;
        }
        std::fs::read(&path).map_err(|e| e.to_string())
    }
}

/// Writes `steps`, numbered on from `first`.
fn insert_steps(db: &rusqlite::Connection, steps: Vec<Step>, first: i64) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    for (step, idx) in steps.into_iter().zip(first..) {
        tx.execute(
            "INSERT INTO steps (idx, step_type, status, metadata, step_payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![idx, step.kind as i64, DONE as i64, step.metadata, step.payload],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// The rows of a written database, for the golden files: each table's
/// rows, blobs in hex.
#[cfg(test)]
pub(super) fn dump(bytes: &[u8]) -> Value {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.db");
    std::fs::write(&path, bytes).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let mut out = serde_json::Map::new();
    for table in ["trajectory_meta", "trajectory_metadata_blob", "steps"] {
        let mut statement = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let rows: Vec<Value> = statement
            .query_map([], |row| {
                let mut map = serde_json::Map::new();
                for (i, name) in names.iter().enumerate() {
                    let value = match row.get_ref(i)? {
                        rusqlite::types::ValueRef::Null => Value::Null,
                        rusqlite::types::ValueRef::Integer(n) => json!(n),
                        rusqlite::types::ValueRef::Real(f) => json!(f),
                        rusqlite::types::ValueRef::Text(t) => {
                            json!(String::from_utf8_lossy(t))
                        }
                        rusqlite::types::ValueRef::Blob(b) => json!(hex::encode(b)),
                    };
                    map.insert(name.clone(), value);
                }
                Ok(Value::Object(map))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        out.insert(table.to_owned(), Value::Array(rows));
    }
    Value::Object(out)
}
