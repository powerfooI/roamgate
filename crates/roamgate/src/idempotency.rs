//! A browser call sent with an `idempotency_key` in its envelope runs once
//! (Mac node phase 4): the home records the result of a keyed call before
//! answering it, and answers the same key again with that result without
//! running the call. A node page's outbox sends each queued write with its
//! id as the key, so a replay after a lost answer, from a second tab or
//! after the page crashed never writes twice.
//!
//! The record is `idempotency.json` in the data root: each key's method,
//! when it ran and its result (a result over [`RESULT_MAX_BYTES`] is kept
//! as `{"idempotent": true}`), for 30 days and at most
//! [`MAX_ENTRIES`] keys. A call that fails is not recorded: it wrote
//! nothing, and is run again when sent again.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_channel::family::Reply;
use roamgate_channel::protocol::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const FILE: &str = "idempotency.json";
/// How long a key is remembered.
pub const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// At most this many keys; the oldest go first.
pub const MAX_ENTRIES: usize = 2000;
/// The largest result kept as it was.
pub const RESULT_MAX_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Recorded {
    method: String,
    at: i64,
    result: Value,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct RecordFile {
    version: u64,
    #[serde(default)]
    keys: BTreeMap<String, Recorded>,
}

/// The key of a call's envelope, when it has a valid one; an error when
/// it has one that is not.
pub fn key_of(envelope: &serde_json::Map<String, Value>) -> Result<Option<String>, RpcError> {
    match envelope.get("idempotency_key") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(key))
            if (8..=64).contains(&key.len())
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') =>
        {
            Ok(Some(key.clone()))
        }
        Some(_) => Err(RpcError::with_code(
            "idempotency_key: 8 to 64 letters, digits, - or _",
            "invalid",
        )),
    }
}

pub struct Idempotency {
    path: PathBuf,
    context: Option<DataContext>,
    record: Mutex<Option<RecordFile>>,
    running: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// The server's record, made at its first keyed call.
pub fn server() -> &'static Idempotency {
    static SERVER: std::sync::OnceLock<Idempotency> = std::sync::OnceLock::new();
    SERVER.get_or_init(Idempotency::of_server)
}

impl Idempotency {
    /// The record of the server's data root.
    pub fn of_server() -> Self {
        let context = DataContext::from_env(&ProcessEnv);
        Self {
            path: context.data_root().join(FILE),
            context: Some(context),
            record: Mutex::new(None),
            running: Mutex::new(HashMap::new()),
        }
    }

    /// A record at `path` (tests).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            context: None,
            record: Mutex::new(None),
            running: Mutex::new(HashMap::new()),
        }
    }

    fn with_record<T>(&self, read: impl FnOnce(&mut RecordFile) -> T) -> T {
        let mut record = self.record.lock().unwrap();
        let record = record.get_or_insert_with(|| {
            std::fs::read(&self.path)
                .ok()
                .and_then(|text| serde_json::from_slice::<RecordFile>(&text).ok())
                .unwrap_or(RecordFile {
                    version: 1,
                    ..RecordFile::default()
                })
        });
        read(record)
    }

    fn lookup(&self, key: &str, method: &str) -> Result<Option<Value>, RpcError> {
        self.with_record(|record| match record.keys.get(key) {
            Some(recorded) if recorded.method == method => Ok(Some(recorded.result.clone())),
            Some(recorded) => Err(RpcError::with_code(
                format!(
                    "idempotency_key {key} was used for {}, not {method}",
                    recorded.method
                ),
                "invalid",
            )),
            None => Ok(None),
        })
    }

    fn remember(&self, key: &str, method: &str, result: &Value, now: i64) {
        let kept = match serde_json::to_vec(result) {
            Ok(text) if text.len() <= RESULT_MAX_BYTES => result.clone(),
            _ => json!({"idempotent": true}),
        };
        let text = self.with_record(|record| {
            record
                .keys
                .retain(|_, recorded| now - recorded.at < KEEP_MS);
            record.keys.insert(
                key.to_owned(),
                Recorded {
                    method: method.to_owned(),
                    at: now,
                    result: kept,
                },
            );
            if record.keys.len() > MAX_ENTRIES {
                let mut by_age: Vec<(i64, String)> = record
                    .keys
                    .iter()
                    .map(|(key, recorded)| (recorded.at, key.clone()))
                    .collect();
                by_age.sort();
                let extra = record.keys.len() - MAX_ENTRIES;
                for (_, key) in by_age.into_iter().take(extra) {
                    record.keys.remove(&key);
                }
            }
            serde_json::to_vec(record).unwrap_or_default()
        });
        let written = match &self.context {
            Some(context) => context.replace_data_file(&self.path, &text, 0o600),
            None => std::fs::write(&self.path, &text),
        };
        if let Err(error) = written {
            tracing::warn!("{}: {error}", self.path.display());
        }
    }

    /// Runs `call` once for `key`: the recorded result when the key ran
    /// before, else the call's, recorded when it succeeds.
    pub async fn run<F>(
        &self,
        key: &str,
        method: &str,
        now: impl Fn() -> i64,
        call: F,
    ) -> Result<Reply, RpcError>
    where
        F: Future<Output = Result<Reply, RpcError>>,
    {
        let gate = self
            .running
            .lock()
            .unwrap()
            .entry(key.to_owned())
            .or_default()
            .clone();
        let held = gate.lock().await;
        let answer = async {
            if let Some(result) = self.lookup(key, method)? {
                return Ok(Reply::Value(result));
            }
            let reply = call.await?;
            let value = match &reply {
                Reply::Value(value) => value.clone(),
                Reply::Text(text) => serde_json::from_str(text.get()).unwrap_or(Value::Null),
            };
            self.remember(key, method, &value, now());
            Ok(reply)
        }
        .await;
        drop(held);
        let mut running = self.running.lock().unwrap();
        if running
            .get(key)
            .is_some_and(|gate| Arc::strong_count(gate) == 1)
        {
            running.remove(key);
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn value(reply: Reply) -> Value {
        match reply {
            Reply::Value(value) => value,
            Reply::Text(text) => serde_json::from_str(text.get()).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_keyed_call_runs_once_even_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let runs = AtomicUsize::new(0);
        let call = || async {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(Reply::Value(json!({"thread": "t1"})))
        };
        let record = Idempotency::at(&path);
        let first = record.run("key-00001", "review.reply", || 1, call()).await;
        let again = record.run("key-00001", "review.reply", || 2, call()).await;
        let restarted = Idempotency::at(&path)
            .run("key-00001", "review.reply", || 3, call())
            .await;
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        for reply in [first, again, restarted] {
            assert_eq!(value(reply.unwrap()), json!({"thread": "t1"}));
        }
        // Another key runs.
        record
            .run("key-00002", "review.reply", || 4, call())
            .await
            .unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_call_runs_again_and_a_key_keeps_its_method() {
        let dir = tempfile::tempdir().unwrap();
        let record = Idempotency::at(dir.path().join(FILE));
        let failed = record
            .run("key-00001", "bridge.work.update", || 1, async {
                Err(RpcError::new("busy"))
            })
            .await;
        assert!(failed.is_err());
        let ran = record
            .run("key-00001", "bridge.work.update", || 2, async {
                Ok(Reply::Value(json!({"item": {"id": "i"}})))
            })
            .await
            .unwrap();
        assert_eq!(value(ran), json!({"item": {"id": "i"}}));
        let other = record
            .run("key-00001", "review.reply", || 3, async {
                Ok(Reply::Value(json!({})))
            })
            .await;
        assert!(other.is_err());
    }

    #[tokio::test]
    async fn the_record_keeps_small_results_and_forgets_old_keys() {
        let dir = tempfile::tempdir().unwrap();
        let record = Idempotency::at(dir.path().join(FILE));
        let large = json!({"text": "x".repeat(RESULT_MAX_BYTES)});
        record
            .run("key-large", "review.get", || 1, async move {
                Ok(Reply::Value(large))
            })
            .await
            .unwrap();
        let again = record
            .run("key-large", "review.get", || 2, async {
                Ok(Reply::Value(json!("ran")))
            })
            .await
            .unwrap();
        assert_eq!(value(again), json!({"idempotent": true}));
        // A key older than the keeping time is forgotten at the next write.
        record
            .run("key-later", "review.get", || KEEP_MS + 5, async {
                Ok(Reply::Value(json!(1)))
            })
            .await
            .unwrap();
        let after = record
            .run("key-large", "review.get", || KEEP_MS + 6, async {
                Ok(Reply::Value(json!("ran")))
            })
            .await
            .unwrap();
        assert_eq!(value(after), json!("ran"));
    }

    #[test]
    fn a_key_is_checked() {
        let envelope = |value: Value| {
            serde_json::from_value::<serde_json::Map<String, Value>>(
                json!({"idempotency_key": value}),
            )
            .unwrap()
        };
        assert_eq!(key_of(&serde_json::Map::new()).unwrap(), None);
        assert_eq!(
            key_of(&envelope(json!("abcdef0123"))).unwrap(),
            Some("abcdef0123".into())
        );
        assert!(key_of(&envelope(json!("short"))).is_err());
        assert!(key_of(&envelope(json!(12345678))).is_err());
        assert!(key_of(&envelope(json!("bad key!!"))).is_err());
    }
}
