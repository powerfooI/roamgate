//! A node's copy of its home and its outbox (Mac node phase 4): the
//! `node_offline` family, `bridge.node.*`.
//!
//! The node's page talks to the home on its own socket, so the node never
//! sees the home's answers: the page hands it the reads it shows
//! (`copy.put`) and asks them back while the home is unreachable
//! (`copy.get`), and queues there the writes made meanwhile
//! (`outbox.add`), which a page sends to the home once it is back
//! (`outbox.claim`, then `outbox.settle` for each). Both live in the node's
//! data root, on its disk: `home-copy/` (one file per read) and
//! `outbox.json`, written before the page is told a write is queued. The
//! home answers every method `not_a_node`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_channel::family::{CoreFamily, FamilyContext};
use roamgate_channel::peer::{BoxFuture, IncomingCall};
use roamgate_channel::protocol::{Push, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const FAMILY: &str = "node_offline";

/// The copies' directory and the outbox, in the node's data root.
pub const COPY_DIR: &str = "home-copy";
pub const OUTBOX_FILE: &str = "outbox.json";

/// The largest read kept, serialized.
pub const COPY_MAX_BYTES: usize = 4 * 1024 * 1024;
/// All the copies together: past it, the least recently written go.
pub const COPIES_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// A key's longest form (a method, a connection and its parameters).
const KEY_MAX_CHARS: usize = 4096;
/// The longest a queued write's parameters may be, serialized.
const ENTRY_MAX_BYTES: usize = 1024 * 1024;
/// At most this many writes wait.
const OUTBOX_MAX_ENTRIES: usize = 1000;
/// The longest a lease may be asked for.
const LEASE_MAX_MS: i64 = 120_000;

/// The writes a node queues for its home: comments and replies, a
/// thread resolved, a Work item's fields, done and reopen, a chat
/// message. Everything else a page cannot reach the home for is refused.
pub const QUEUED_METHODS: &[&str] = &[
    "review.thread.add",
    "review.reply",
    "review.resolve",
    "bridge.work.update",
    "bridge.work.done",
    "bridge.work.reopen",
    "agent_chat.send",
];

/// The error code every method answers outside a node.
pub const NOT_A_NODE: &str = "not_a_node";

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::with_code(message, "invalid")
}

/// A queued write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The write's id, sent as its idempotency key.
    pub id: String,
    /// Its place in the queue.
    pub seq: u64,
    pub method: String,
    /// The connection a connection-scoped write goes to; none for a
    /// bridge-global one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub params: Value,
    /// What the page showed of the target when the write was made.
    #[serde(default)]
    pub base: Value,
    /// What the write is on (an item, a thread, a chat): a target's writes
    /// wait behind its conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The Work item whose review the write needs opened first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_item: Option<String>,
    /// What the user is told it is.
    #[serde(default)]
    pub label: String,
    /// `queued`, `conflict` or `failed`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Sent without its check (the user's Send anyway).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    #[serde(default)]
    pub attempts: u32,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct OutboxFile {
    version: u64,
    #[serde(default)]
    seq: u64,
    #[serde(default)]
    entries: Vec<Entry>,
}

/// Who sends the queue now, until when.
#[derive(Debug, Clone)]
struct Lease {
    owner: String,
    until: i64,
}

/// The node's copy of its home and its outbox, under `root`.
pub struct Offline {
    root: PathBuf,
    context: Option<DataContext>,
    state: Mutex<State>,
}

struct State {
    outbox: Option<OutboxFile>,
    lease: Option<Lease>,
}

fn copy_name(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    let mut name = String::with_capacity(68);
    for byte in &digest[..20] {
        name.push_str(&format!("{byte:02x}"));
    }
    name.push_str(".json");
    name
}

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

impl Offline {
    /// The store of the node's data root.
    pub fn of_node() -> Self {
        let context = DataContext::from_env(&ProcessEnv);
        Self {
            root: context.data_root(),
            context: Some(context),
            state: Mutex::new(State {
                outbox: None,
                lease: None,
            }),
        }
    }

    /// A store under `root` (tests).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            context: None,
            state: Mutex::new(State {
                outbox: None,
                lease: None,
            }),
        }
    }

    fn write(&self, path: &Path, contents: &[u8]) -> std::io::Result<()> {
        match &self.context {
            Some(context) => context.replace_data_file(path, contents, 0o600),
            None => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let temporary = path.with_extension("tmp");
                std::fs::write(&temporary, contents)?;
                std::fs::rename(&temporary, path)
            }
        }
    }

    fn copy_dir(&self) -> PathBuf {
        self.root.join(COPY_DIR)
    }

    /// Keeps the home's answer to `key`, read at `at`.
    pub fn copy_put(&self, key: &str, value: &Value, at: i64) -> Result<Value, RpcError> {
        if key.is_empty() || key.chars().count() > KEY_MAX_CHARS {
            return Err(invalid("key is required, at most 4096 characters"));
        }
        let text = serde_json::to_vec(&json!({"key": key, "at": at, "value": value}))
            .map_err(|error| RpcError::new(error.to_string()))?;
        if text.len() > COPY_MAX_BYTES {
            return Ok(json!({"kept": false, "reason": "too large"}));
        }
        let path = self.copy_dir().join(copy_name(key));
        self.write(&path, &text)
            .map_err(|error| RpcError::new(format!("the copy could not be written: {error}")))?;
        self.evict(&path, COPIES_MAX_BYTES);
        Ok(json!({"kept": true, "at": at}))
    }

    /// The copy of `key`: its value and when it was read; None without one.
    pub fn copy_get(&self, key: &str) -> Option<(Value, i64)> {
        let path = self.copy_dir().join(copy_name(key));
        let text = std::fs::read(&path).ok()?;
        let mut stored: Value = serde_json::from_slice(&text).ok()?;
        // Two keys with one digest: not this one's.
        if stored["key"].as_str() != Some(key) {
            return None;
        }
        let at = stored["at"].as_i64()?;
        Some((stored["value"].take(), at))
    }

    /// Drops the least recently written copies past `cap` bytes, never
    /// `kept`.
    fn evict(&self, kept: &Path, cap: u64) {
        let Ok(entries) = std::fs::read_dir(self.copy_dir()) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                metadata.is_file().then(|| {
                    (
                        metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
                        metadata.len(),
                        entry.path(),
                    )
                })
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        if total <= cap {
            return;
        }
        files.sort_by_key(|(modified, _, _)| *modified);
        for (_, size, path) in files {
            if total <= cap {
                break;
            }
            if path == kept {
                continue;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }

    fn outbox<'a>(&self, state: &'a mut State) -> &'a mut OutboxFile {
        state.outbox.get_or_insert_with(|| {
            std::fs::read(self.root.join(OUTBOX_FILE))
                .ok()
                .and_then(|text| serde_json::from_slice::<OutboxFile>(&text).ok())
                .unwrap_or(OutboxFile {
                    version: 1,
                    ..OutboxFile::default()
                })
        })
    }

    fn save(&self, outbox: &OutboxFile) -> Result<(), RpcError> {
        let text = serde_json::to_vec(outbox).map_err(|error| RpcError::new(error.to_string()))?;
        self.write(&self.root.join(OUTBOX_FILE), &text)
            .map_err(|error| RpcError::new(format!("the outbox could not be written: {error}")))
    }

    /// Queues a write; the same id again is the entry already queued.
    pub fn add(&self, params: &Value, now: i64) -> Result<Entry, RpcError> {
        let id = params["id"].as_str().unwrap_or_default();
        if !valid_id(id) {
            return Err(invalid("id: 8 to 64 letters, digits, - or _"));
        }
        let method = params["method"].as_str().unwrap_or_default();
        if !QUEUED_METHODS.contains(&method) {
            return Err(invalid(format!(
                "{method} is not queued while the home is away"
            )));
        }
        let call_params = params.get("params").cloned().unwrap_or_else(|| json!({}));
        if !call_params.is_object() {
            return Err(invalid("params must be an object"));
        }
        let text = |name: &str| params[name].as_str().map(str::to_owned);
        let entry_size = serde_json::to_vec(params)
            .map(|text| text.len())
            .unwrap_or(0);
        if entry_size > ENTRY_MAX_BYTES {
            return Err(invalid("the write is too large to queue"));
        }
        let mut state = self.state.lock().unwrap();
        let outbox = self.outbox(&mut state);
        if let Some(entry) = outbox.entries.iter().find(|entry| entry.id == id) {
            return Ok(entry.clone());
        }
        if outbox.entries.len() >= OUTBOX_MAX_ENTRIES {
            return Err(invalid("too many writes are waiting for the home"));
        }
        let mut next = outbox.clone();
        next.seq += 1;
        let entry = Entry {
            id: id.to_owned(),
            seq: next.seq,
            method: method.to_owned(),
            connection_id: text("connection_id"),
            params: call_params,
            base: params.get("base").cloned().unwrap_or(Value::Null),
            target: text("target"),
            work_item: text("work_item"),
            label: text("label").unwrap_or_default(),
            state: "queued".into(),
            error: None,
            force: false,
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        next.entries.push(entry.clone());
        self.save(&next)?;
        *outbox = next;
        Ok(entry)
    }

    /// Every entry, in order, and who sends them now.
    pub fn list(&self, now: i64) -> Value {
        let mut state = self.state.lock().unwrap();
        let lease = state
            .lease
            .clone()
            .filter(|lease| lease.until > now)
            .map(|lease| json!({"owner": lease.owner, "until": lease.until}));
        let entries = self.outbox(&mut state).entries.clone();
        json!({"entries": entries, "lease": lease})
    }

    /// The queued entries, in order, for the one page that sends them
    /// until the lease ends; none while another page holds it.
    pub fn claim(&self, owner: &str, lease_ms: i64, now: i64) -> Result<Value, RpcError> {
        if owner.is_empty() || owner.len() > 128 {
            return Err(invalid("owner is required"));
        }
        let lease_ms = lease_ms.clamp(1000, LEASE_MAX_MS);
        let mut state = self.state.lock().unwrap();
        if let Some(lease) = &state.lease
            && lease.until > now
            && lease.owner != owner
        {
            return Ok(json!({"held": true, "entries": []}));
        }
        let until = now + lease_ms;
        state.lease = Some(Lease {
            owner: owner.to_owned(),
            until,
        });
        let entries: Vec<Entry> = self
            .outbox(&mut state)
            .entries
            .iter()
            .filter(|entry| entry.state == "queued")
            .cloned()
            .collect();
        Ok(json!({"held": false, "until": until, "entries": entries}))
    }

    /// Ends `owner`'s lease.
    pub fn release(&self, owner: &str) {
        let mut state = self.state.lock().unwrap();
        if state
            .lease
            .as_ref()
            .is_some_and(|lease| lease.owner == owner)
        {
            state.lease = None;
        }
    }

    fn change(
        &self,
        id: &str,
        now: i64,
        change: impl FnOnce(&mut Vec<Entry>, usize, i64),
    ) -> Result<Option<Entry>, RpcError> {
        let mut state = self.state.lock().unwrap();
        let outbox = self.outbox(&mut state);
        let Some(index) = outbox.entries.iter().position(|entry| entry.id == id) else {
            return Err(RpcError::with_code("no such queued write", "not_found"));
        };
        let mut next = outbox.clone();
        change(&mut next.entries, index, now);
        let changed = next.entries.iter().find(|entry| entry.id == id).cloned();
        self.save(&next)?;
        *outbox = next;
        Ok(changed)
    }

    /// What became of a write: `sent` (gone from the queue), `conflict` or
    /// `failed` (kept, with why), `queued` (tried, still waiting).
    pub fn settle(&self, params: &Value, now: i64) -> Result<Option<Entry>, RpcError> {
        let id = params["id"].as_str().unwrap_or_default();
        let outcome = params["state"].as_str().unwrap_or_default();
        let error = params["error"].as_str().map(str::to_owned);
        if !matches!(outcome, "sent" | "conflict" | "failed" | "queued") {
            return Err(invalid("state is sent, conflict, failed or queued"));
        }
        if outcome != "sent" && outcome != "queued" && error.is_none() {
            return Err(invalid("error says why"));
        }
        self.change(id, now, |entries, index, now| {
            if outcome == "sent" {
                entries.remove(index);
                return;
            }
            let entry = &mut entries[index];
            entry.state = outcome.to_owned();
            entry.error = error;
            entry.attempts += 1;
            entry.force = false;
            entry.updated_at = now;
        })
    }

    /// A conflict or a failure queued again; `force` skips its check.
    pub fn retry(&self, id: &str, force: bool, now: i64) -> Result<Option<Entry>, RpcError> {
        self.change(id, now, |entries, index, now| {
            let entry = &mut entries[index];
            entry.state = "queued".into();
            entry.error = None;
            entry.force = force;
            entry.updated_at = now;
        })
    }

    /// A write the user gives up.
    pub fn discard(&self, id: &str, now: i64) -> Result<(), RpcError> {
        self.change(id, now, |entries, index, _| {
            entries.remove(index);
        })
        .map(|_| ())
    }
}

/// The family: a node's store, the home's refusal.
struct NodeOffline {
    store: Mutex<Option<Arc<Offline>>>,
}

impl NodeOffline {
    fn store(&self) -> Arc<Offline> {
        self.store
            .lock()
            .unwrap()
            .get_or_insert_with(|| Arc::new(Offline::of_node()))
            .clone()
    }
}

pub fn family() -> Option<Arc<dyn CoreFamily>> {
    Some(Arc::new(NodeOffline {
        store: Mutex::new(None),
    }))
}

/// The queue as every page of the node is told it changed.
fn push_outbox(cx: &FamilyContext, store: &Offline) {
    let list = store.list(cx.clock.now());
    cx.push(Push {
        message: json!({"node_outbox": list}),
        key: Some("node_outbox".into()),
        ..Push::default()
    });
}

impl CoreFamily for NodeOffline {
    fn name(&self) -> &'static str {
        FAMILY
    }

    fn call(&self, cx: &FamilyContext, call: IncomingCall) -> BoxFuture<Result<Value, RpcError>> {
        if !roamgate_base::node::active() {
            let error = RpcError::with_code(
                format!("{} is a node's: this server is a home", call.method),
                NOT_A_NODE,
            );
            return Box::pin(async move { Err(error) });
        }
        let store = self.store();
        let cx = cx.clone();
        Box::pin(async move {
            let params = &call.params;
            let now = cx.clock.now();
            let blocking = {
                let store = store.clone();
                let method = call.method.clone();
                let params = params.clone();
                move || answer(&store, &method, &params, now)
            };
            let (result, changed) = tokio::task::spawn_blocking(blocking)
                .await
                .map_err(|error| RpcError::new(error.to_string()))??;
            if changed {
                push_outbox(&cx, &store);
            }
            Ok(result)
        })
    }
}

/// A method's answer, and whether the queue changed.
fn answer(
    store: &Offline,
    method: &str,
    params: &Value,
    now: i64,
) -> Result<(Value, bool), RpcError> {
    let text = |name: &str| params[name].as_str().unwrap_or_default();
    Ok(match method {
        "bridge.node.copy.put" => (
            store.copy_put(
                text("key"),
                params.get("value").unwrap_or(&Value::Null),
                params["at"].as_i64().unwrap_or(now),
            )?,
            false,
        ),
        "bridge.node.copy.get" => (
            match store.copy_get(text("key")) {
                Some((value, at)) => json!({"found": true, "value": value, "at": at}),
                None => json!({"found": false}),
            },
            false,
        ),
        "bridge.node.outbox.add" => (json!({"entry": store.add(params, now)?}), true),
        "bridge.node.outbox.list" => (store.list(now), false),
        "bridge.node.outbox.claim" => (
            store.claim(
                text("owner"),
                params["lease_ms"].as_i64().unwrap_or(30_000),
                now,
            )?,
            false,
        ),
        "bridge.node.outbox.release" => {
            store.release(text("owner"));
            (json!({"ok": true}), false)
        }
        "bridge.node.outbox.settle" => (json!({"entry": store.settle(params, now)?}), true),
        "bridge.node.outbox.retry" => (
            json!({"entry": store.retry(text("id"), params["force"] == Value::Bool(true), now)?}),
            true,
        ),
        "bridge.node.outbox.discard" => {
            store.discard(text("id"), now)?;
            (json!({"ok": true}), true)
        }
        other => {
            return Err(RpcError::with_code(
                format!("unknown method {other}"),
                "unknown_method",
            ));
        }
    })
}

/// The queued writes by target, for tests and the parity checks.
#[cfg(test)]
fn targets(entries: &[Entry]) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut out: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for entry in entries {
        out.entry(entry.target.clone().unwrap_or_default())
            .or_default()
            .push(entry.id.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn write(id: &str, method: &str, target: &str) -> Value {
        json!({
            "id": id,
            "method": method,
            "connection_id": "desktop",
            "params": {"comment_id": "t1", "text": "hello"},
            "target": target,
            "label": "Reply",
        })
    }

    #[test]
    fn a_copy_keeps_its_value_and_time_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        assert!(store.copy_get("bridge.work.board").is_none());
        let kept = store
            .copy_put("bridge.work.board", &json!({"items": [1]}), 1000)
            .unwrap();
        assert_eq!(kept, json!({"kept": true, "at": 1000}));
        let again = Offline::at(dir.path());
        assert_eq!(
            again.copy_get("bridge.work.board"),
            Some((json!({"items": [1]}), 1000))
        );
        store
            .copy_put("bridge.work.board", &json!({}), 2000)
            .unwrap();
        assert_eq!(again.copy_get("bridge.work.board"), Some((json!({}), 2000)));
    }

    #[test]
    fn a_copy_too_large_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        let large = Value::String("x".repeat(COPY_MAX_BYTES));
        let kept = store.copy_put("k", &large, 1).unwrap();
        assert_eq!(kept["kept"], false);
        assert!(store.copy_get("k").is_none());
        assert!(store.copy_put("", &json!(1), 1).is_err());
    }

    #[test]
    fn writes_wait_in_order_on_disk_and_once_each() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        store
            .add(&write("aaaaaaaa1", "review.reply", "t1"), 10)
            .unwrap();
        store
            .add(&write("aaaaaaaa2", "bridge.work.update", "i1"), 11)
            .unwrap();
        // The same id again is the same write.
        let again = store
            .add(&write("aaaaaaaa1", "review.reply", "t1"), 12)
            .unwrap();
        assert_eq!(again.seq, 1);
        let reopened = Offline::at(dir.path());
        let list = reopened.list(20);
        let entries: Vec<Entry> = serde_json::from_value(list["entries"].clone()).unwrap();
        assert_eq!(
            entries.iter().map(|entry| entry.seq).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(entries[0].connection_id.as_deref(), Some("desktop"));
        assert_eq!(
            targets(&entries),
            BTreeMap::from([
                ("i1".to_owned(), vec!["aaaaaaaa2".to_owned()]),
                ("t1".to_owned(), vec!["aaaaaaaa1".to_owned()]),
            ])
        );
    }

    #[test]
    fn only_the_queued_methods_wait() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        assert!(
            store
                .add(&write("aaaaaaaa1", "pane.close", "p"), 1)
                .is_err()
        );
        assert!(store.add(&write("short", "review.reply", "t"), 1).is_err());
    }

    #[test]
    fn one_page_sends_the_queue_until_its_lease_ends() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        store
            .add(&write("aaaaaaaa1", "review.reply", "t1"), 1)
            .unwrap();
        let first = store.claim("tab-a", 30_000, 100).unwrap();
        assert_eq!(first["held"], false);
        assert_eq!(first["entries"].as_array().unwrap().len(), 1);
        let second = store.claim("tab-b", 30_000, 200).unwrap();
        assert_eq!(second["held"], true);
        assert!(second["entries"].as_array().unwrap().is_empty());
        // Its own lease renews; once over, another page takes it.
        assert_eq!(store.claim("tab-a", 30_000, 300).unwrap()["held"], false);
        assert_eq!(store.claim("tab-b", 30_000, 40_000).unwrap()["held"], false);
        store.release("tab-b");
        assert_eq!(store.claim("tab-a", 30_000, 40_001).unwrap()["held"], false);
    }

    #[test]
    fn a_conflict_stays_listed_until_sent_anyway_or_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        store
            .add(&write("aaaaaaaa1", "review.reply", "t1"), 1)
            .unwrap();
        store
            .add(&write("aaaaaaaa2", "review.reply", "t2"), 2)
            .unwrap();
        let conflict = store
            .settle(
                &json!({"id": "aaaaaaaa1", "state": "conflict", "error": "resolved"}),
                5,
            )
            .unwrap()
            .unwrap();
        assert_eq!(conflict.state, "conflict");
        assert_eq!(conflict.error.as_deref(), Some("resolved"));
        store
            .settle(&json!({"id": "aaaaaaaa2", "state": "sent"}), 6)
            .unwrap();
        let claimed = store.claim("tab", 30_000, 7).unwrap();
        assert!(claimed["entries"].as_array().unwrap().is_empty());
        let reopened = Offline::at(dir.path());
        let entries: Vec<Entry> =
            serde_json::from_value(reopened.list(8)["entries"].clone()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].state, "conflict");
        let retried = reopened.retry("aaaaaaaa1", true, 9).unwrap().unwrap();
        assert!(retried.force);
        assert_eq!(retried.state, "queued");
        reopened.discard("aaaaaaaa1", 10).unwrap();
        assert!(reopened.list(11)["entries"].as_array().unwrap().is_empty());
        assert!(reopened.discard("aaaaaaaa1", 12).is_err());
        assert!(
            reopened
                .settle(&json!({"id": "x", "state": "failed"}), 1)
                .is_err()
        );
    }

    #[test]
    fn copies_past_the_cap_go_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Offline::at(dir.path());
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        for key in ["a", "b"] {
            store.copy_put(key, &json!("x".repeat(100)), 1).unwrap();
            let file = std::fs::File::options()
                .write(true)
                .open(dir.path().join(COPY_DIR).join(copy_name(key)))
                .unwrap();
            file.set_modified(old).unwrap();
        }
        store.copy_put("c", &json!("x".repeat(100)), 2).unwrap();
        let kept = dir.path().join(COPY_DIR).join(copy_name("c"));
        store.evict(&kept, 300);
        let left = ["a", "b", "c"].map(|key| store.copy_get(key).is_some());
        assert_eq!(left.iter().filter(|kept| **kept).count(), 2);
        assert!(left[2]);
        store.evict(&kept, 1);
        assert_eq!(
            ["a", "b", "c"].map(|key| store.copy_get(key).is_some()),
            [false, false, true]
        );
    }
}
