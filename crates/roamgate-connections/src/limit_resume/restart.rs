//! Continuing the sessions a Herdr restart or a reboot cut mid-turn.
//!
//! Neither gives any warning, so the resumer notes each Claude pane as it
//! sees it, working or not ([`RestartStore`], `<data>/restart-resume.json`),
//! and when a pane noted working comes back stopped after its Herdr or the
//! host went away, the end of its transcript ([`turn_end`]) says whether
//! its last turn was really cut: only then is it sent the resume message.

use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use roamgate_base::log::iso_millis;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::store::StoreFile;
use crate::usage_limit::{PaneOwner, is_conversation_turn, usage_limit_stop_of};

/// How a session's transcript ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnEnd {
    /// The last turn was under way: a prompt or a tool's result not
    /// answered yet, or a tool call not run yet.
    InFlight,
    /// The last turn ended (or stopped on an error).
    Finished,
    /// The user interrupted it.
    Interrupted,
    /// It stopped on a usage limit: the limit resume has it.
    UsageLimit,
    /// No turn in what was read.
    Unknown,
}

/// What the user typed or sent: a string, or its text parts.
fn user_texts(message: Option<&Value>) -> Vec<&str> {
    match message.and_then(|message| message.get("content")) {
        Some(Value::String(text)) => vec![text.as_str()],
        Some(Value::Array(parts)) => parts
            .iter()
            .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect(),
        _ => Vec::new(),
    }
}

fn has_part(message: Option<&Value>, kind: &str) -> bool {
    message
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts
                .iter()
                .any(|part| part.get("type").and_then(Value::as_str) == Some(kind))
        })
}

fn record_end(record: &Value, object: &Map<String, Value>) -> TurnEnd {
    if usage_limit_stop_of(record).is_some() {
        return TurnEnd::UsageLimit;
    }
    let message = object.get("message");
    if object.get("type").and_then(Value::as_str) == Some("user") {
        let interrupted = user_texts(message).iter().any(|text| {
            text.trim_start()
                .starts_with("[Request interrupted by user")
        });
        return if interrupted {
            TurnEnd::Interrupted
        } else {
            TurnEnd::InFlight
        };
    }
    if object.get("isApiErrorMessage") == Some(&Value::Bool(true)) {
        return TurnEnd::Finished;
    }
    let stop_reason = message
        .and_then(|message| message.get("stop_reason"))
        .and_then(Value::as_str);
    if stop_reason == Some("tool_use") || has_part(message, "tool_use") {
        TurnEnd::InFlight
    } else {
        TurnEnd::Finished
    }
}

/// How the transcript's end (Claude Code's JSONL) leaves its last turn:
/// its last record that is a turn of the conversation decides, Claude
/// Code's bookkeeping, local commands and subagents' records skipped.
pub fn turn_end(transcript_tail: &str) -> TurnEnd {
    for line in transcript_tail.split('\n').rev() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(object) = record.as_object() else {
            continue;
        };
        if !is_conversation_turn(object) {
            continue;
        }
        return record_end(&record, object);
    }
    TurnEnd::Unknown
}

/// What is kept of a Claude pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneRecord {
    pub session_id: String,
    pub owner: PaneOwner,
    /// Its turn was under way (working, or blocked on a question).
    pub working: bool,
    /// The resumer's run it was last seen in (each core start is another).
    pub run: String,
    /// Its connection's generation then (another after Herdr came back).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    /// When it last changed.
    #[serde(default)]
    pub at: String,
}

impl PaneRecord {
    /// The same but for when it changed.
    fn same(&self, other: &Self) -> bool {
        self.session_id == other.session_id
            && self.owner == other.owner
            && self.working == other.working
            && self.run == other.run
            && self.generation == other.generation
    }
}

type Panes = IndexMap<String, PaneRecord>;
type Connections = IndexMap<String, Panes>;

/// `<data>/restart-resume.json`: `{"version": 1, "connections":
/// {<connection id>: {<pane id>: record}}}`, written whole when a record
/// changes. Clones share it.
#[derive(Clone)]
pub struct RestartStore {
    file: StoreFile,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
    all: Arc<Mutex<Option<Connections>>>,
}

impl RestartStore {
    pub fn new(file: StoreFile, now: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self {
            file,
            now,
            all: Arc::default(),
        }
    }

    fn read(&self) -> Connections {
        let mut all = Connections::new();
        let Some(text) = self
            .file
            .path()
            .and_then(|path| std::fs::read_to_string(path).ok())
        else {
            return all;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
            return all;
        };
        let Some(Value::Object(connections)) = parsed.get("connections") else {
            return all;
        };
        for (id, panes) in connections {
            let Some(panes) = panes.as_object() else {
                continue;
            };
            let kept: Panes = panes
                .iter()
                .filter_map(|(pane, record)| {
                    Some((pane.clone(), serde_json::from_value(record.clone()).ok()?))
                })
                .collect();
            all.insert(id.clone(), kept);
        }
        all
    }

    fn with<T>(&self, run: impl FnOnce(&mut Connections) -> T) -> T {
        let mut all = self.all.lock().unwrap();
        run(all.get_or_insert_with(|| self.read()))
    }

    fn save(&self, all: &Connections) -> Result<(), String> {
        let connections: Map<String, Value> = all
            .iter()
            .filter(|(_, panes)| !panes.is_empty())
            .map(|(id, panes)| (id.clone(), json!(panes)))
            .collect();
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&json!({"version": 1, "connections": connections}))
                .unwrap()
        );
        self.file.write(&text)
    }

    /// The connection's panes as last noted.
    pub fn panes(&self, connection_id: &str) -> Panes {
        self.with(|all| all.get(connection_id).cloned().unwrap_or_default())
    }

    /// The pane's record, if any.
    pub fn get(&self, connection_id: &str, pane_id: &str) -> Option<PaneRecord> {
        self.with(|all| all.get(connection_id)?.get(pane_id).cloned())
    }

    /// Notes a pane; written only when something else than its time
    /// changed.
    pub fn note(
        &self,
        connection_id: &str,
        pane_id: &str,
        mut record: PaneRecord,
    ) -> Result<(), String> {
        self.with(|all| {
            let panes = all.entry(connection_id.to_owned()).or_default();
            if panes
                .get(pane_id)
                .is_some_and(|before| before.same(&record))
            {
                return Ok(());
            }
            record.at = iso_millis((self.now)());
            panes.insert(pane_id.to_owned(), record);
            self.save(all)
        })
    }

    /// Forgets a pane (closed, or no Claude in it any more).
    pub fn forget(&self, connection_id: &str, pane_id: &str) -> Result<(), String> {
        self.with(|all| {
            let Some(panes) = all.get_mut(connection_id) else {
                return Ok(());
            };
            if panes.shift_remove(pane_id).is_none() {
                return Ok(());
            }
            self.save(all)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_protocol::vectors;

    fn run(call: &vectors::Call) -> Value {
        match call.target().as_str() {
            "restartResume.turnEnd" => {
                let text = vectors::text(&call.args[0]).expect("a transcript");
                serde_json::to_value(turn_end(&text)).unwrap()
            }
            other => panic!("unknown function {other}"),
        }
    }

    /// Every case of contract/vectors/restart-resume.json.
    #[test]
    fn restart_resume_vectors() {
        let file = vectors::load("restart-resume");
        assert!(!file.cases.is_empty());
        for case in &file.cases {
            for call in &case.calls {
                let expected = call.result.clone().unwrap_or(Value::Null);
                assert_eq!(run(call), expected, "{}", case.title());
            }
        }
    }

    fn record(working: bool) -> PaneRecord {
        PaneRecord {
            session_id: "s1".into(),
            owner: PaneOwner::Terminal,
            working,
            run: "r1".into(),
            generation: Some(2),
            at: String::new(),
        }
    }

    #[test]
    fn the_store_writes_a_change_only_and_reads_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("restart-resume.json");
        let file = StoreFile::File {
            context: roamgate_base::paths::DataContext::new(
                dir.path(),
                roamgate_base::paths::Platform::current(),
                None,
            ),
            path: path.clone(),
            can_write: Arc::new(|| Ok(())),
        };
        let clock = Arc::new(Mutex::new(1_000_i64));
        let reading = clock.clone();
        let store = RestartStore::new(file.clone(), Arc::new(move || *reading.lock().unwrap()));
        store.note("desktop", "w1:p1", record(true)).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        *clock.lock().unwrap() = 2_000;
        // The same again: not written (its time kept).
        store.note("desktop", "w1:p1", record(true)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
        let again = RestartStore::new(file.clone(), Arc::new(|| 0));
        assert_eq!(
            again.get("desktop", "w1:p1").unwrap(),
            PaneRecord {
                at: iso_millis(1_000),
                ..record(true)
            }
        );
        store.note("desktop", "w1:p1", record(false)).unwrap();
        store.forget("desktop", "w1:p1").unwrap();
        let parsed: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(parsed, json!({"version": 1, "connections": {}}));
    }
}
