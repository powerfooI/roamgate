//! A turn is admitted after its prompt and request ID are on disk. Persist each
//! completed tool result before requesting another model response. A crash
//! during a side effect must never cause a second execution.
use std::fs::File;
use std::path::{Path, PathBuf};

use roamgate_base::paths::{DataContext, random_uuid};
use roamgate_base::private::{
    OpenMode, create_private_dir, link_count, open_nofollow, read_private_file,
};
use roamgate_base::sqlite::SqliteDb;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Result, error, text};
use crate::driver::RunInput;
use crate::wire::{
    ASSISTANT_MAX_TOOL_ARGUMENTS, ASSISTANT_MAX_TOOL_DETAILS, ASSISTANT_MAX_TOOL_OUTPUT, is_uuid,
};

const LIMIT: usize = 16_000_000;

#[derive(Serialize, Deserialize, Default)]
pub(super) struct State {
    pub messages: Vec<Value>,
    pub agent: Option<[String; 3]>,
    pub context: Option<String>,
    pub request: String,
    pub pending: Vec<Value>,
    pub steers: Vec<String>,
    pub running: Option<String>,
    pub answer: Option<String>,
}

pub(super) struct History {
    pub state: State,
    pub pointer: Vec<Value>,
    data: DataContext,
    path: PathBuf,
    _lock: File,
}

fn invalid<T>(_: T) -> crate::errors::AssistantError {
    error("Cannot open the saved Ranger conversation")
}

fn directory(root: &Path, entries: &[Value]) -> Result<PathBuf> {
    let [entry] = entries else {
        return Err(invalid(()));
    };
    let id = text(entry, "id");
    if entry["type"] != "ranger-durable"
        || !is_uuid(id)
        || entry.as_object().is_none_or(|o| o.len() != 2)
    {
        return Err(invalid(()));
    }
    Ok(root.join("durable").join(id))
}

fn legacy(data: &DataContext, dir: &Path) -> Result<State> {
    let path = dir.join("execution.sqlite");
    let meta = std::fs::symlink_metadata(&path).map_err(invalid)?;
    if !meta.is_file() || link_count(&meta) != 1 || dir.with_extension("lock").exists() {
        return Err(invalid(()));
    }
    let db = SqliteDb::open_readonly(data, &path, 500).map_err(invalid)?;
    let mut stmt=db.conn.prepare("SELECT substr(record,1,1000001) FROM entries WHERE conversation_id=1 ORDER BY id LIMIT 4001").map_err(invalid)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(invalid)?;
    let mut state = State::default();
    let mut bytes = 0;
    for (index, row) in rows.enumerate() {
        let row = row.map_err(invalid)?;
        bytes += row.len();
        if bytes > LIMIT || row.len() > 1_000_000 || index == 4000 {
            return Err(invalid(()));
        }
        let record: Value = serde_json::from_str(&row).map_err(invalid)?;
        for m in record["model"].as_array().into_iter().flatten() {
            let parts = m["content"].as_array().into_iter().flatten();
            let content = m["content"].as_str().map(str::to_owned).unwrap_or_else(|| {
                parts
                    .clone()
                    .filter(|p| p["type"] == "text")
                    .map(|p| text(p, "text"))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            match text(m,"role"){
                "user"=>state.messages.push(json!({"role":"user","content":content})),
                "assistant"=>{
                    let calls:Vec<_>=parts.filter(|p|p["type"]=="toolCall").map(|p|json!({"id":p["id"],"name":p["name"],"args":p["arguments"]})).collect();
                    state.messages.push(json!({"role":"assistant","content":content,"calls":calls}));
                }
                "toolResult"=>state.messages.push(json!({"role":"tool","id":m["toolCallId"],"name":m["toolName"],"content":content})),
                _=>{}
            }
        }
    }
    if state.messages.is_empty() {
        return Err(invalid(()));
    }
    Ok(state)
}

fn load(data: &DataContext, dir: &Path) -> Result<State> {
    let path = dir.join("native.json");
    data.assert_safe_data_path(&path).map_err(invalid)?;
    match read_private_file(&path, LIMIT as u64, "Invalid conversation").map_err(invalid)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(invalid),
        None => legacy(data, dir),
    }
}

impl History {
    pub fn open(
        data: &DataContext,
        root: &Path,
        input: &RunInput,
        agent: Option<[String; 3]>,
    ) -> Result<Self> {
        let new = input.entries.is_empty();
        let pointer = if new {
            vec![json!({"type":"ranger-durable","id":random_uuid()})]
        } else {
            input.entries.clone()
        };
        let dir = directory(root, &pointer)?;
        let lock = dir.join("native.lock");
        data.assert_safe_data_path(&root.join("durable/native.lock"))
            .map_err(invalid)?;
        data.assert_safe_data_path(&lock).map_err(invalid)?;
        if new {
            create_private_dir(&dir).map_err(invalid)?
        }
        let file = open_nofollow(&lock, OpenMode::CreateNew)
            .or_else(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    open_nofollow(&lock, OpenMode::ReadWrite)
                } else {
                    Err(e)
                }
            })
            .map_err(invalid)?;
        let metadata = file.metadata().map_err(invalid)?;
        if !metadata.is_file() || link_count(&metadata) != 1 {
            return Err(invalid(()));
        }
        file.try_lock()
            .map_err(|_| error("This conversation is already in use"))?;
        let mut state = if new {
            State::default()
        } else {
            load(data, &dir)?
        };
        if !new && state.agent != agent {
            if input.recover {
                return Err(error(
                    "The agent changed during this turn. Send a new message.",
                ));
            }
            // Switch to a new pointer. Never copy workspace history to a
            // remote agent or feed an agent response into a local tool loop.
            let mut fresh = input.clone();
            fresh.entries.clear();
            return Self::open(data, root, &fresh, agent);
        }
        state.agent = agent;
        let request = input.request_id.clone().unwrap_or_else(random_uuid);
        if input.recover && (new || state.request != request) {
            return Err(error(
                "Cannot safely resume a turn from a different runtime. Send a new message.",
            ));
        }
        if request != state.request {
            // Cancelled tool rounds must be closed before a new user message.
            for call in state.pending.drain(..) {
                state.messages.push(json!({"role":"tool","id":call["id"],"name":call["name"],"content":"Interrupted. Check the result before retrying.","failed":true}));
            }
            state.answer = None;
            state.running = None;
            state.request = request;
            state.steers.clear();
            if state.agent.is_none() {
                state
                    .messages
                    .push(json!({"role":"user","content":input.text}));
            }
        }
        Ok(Self {
            state,
            pointer,
            path: dir.join("native.json"),
            data: data.clone(),
            _lock: file,
        })
    }

    pub fn save(&self) -> Result<()> {
        let bytes = serde_json::to_vec(&self.state).map_err(invalid)?;
        if bytes.len() > LIMIT {
            return Err(error("Ranger conversation is too large. Start a new chat."));
        }
        self.data
            .replace_data_file(&self.path, &bytes, 0o600)
            .map_err(|_| error("Cannot save the Ranger conversation"))
    }
}

pub(super) fn detail(value: &str, max: usize) -> String {
    roamgate_agents::js::head16(value, max)
}

pub(super) fn details(data: &DataContext, root: &Path, entries: &[Value], messages: &mut Value) {
    let Some(messages) = messages.as_array_mut() else {
        return;
    };
    if !messages
        .iter()
        .any(|m| m["tools"].as_array().is_some_and(|ts| !ts.is_empty()))
    {
        return;
    }
    let Ok(state) = directory(root, entries).and_then(|dir| load(data, &dir)) else {
        return;
    };
    let mut calls = std::collections::HashMap::new();
    let mut outputs = std::collections::HashMap::new();
    let mut budget = ASSISTANT_MAX_TOOL_DETAILS;
    for m in &state.messages {
        for call in m["calls"].as_array().into_iter().flatten() {
            calls
                .entry(text(call, "id"))
                .and_modify(|c| *c = None)
                .or_insert(Some(call));
        }
        if m["role"] == "tool" {
            outputs.insert(text(m, "id"), m);
        }
    }
    for m in messages {
        for tool in m
            .get_mut("tools")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let id = text(tool, "id").to_owned();
            let Some(Some(call)) = calls.get(id.as_str()) else {
                continue;
            };
            if call["name"] != tool["name"] {
                continue;
            }
            let args = serde_json::to_string_pretty(&call["args"]).unwrap_or_default();
            let output = outputs
                .get(id.as_str())
                .filter(|m| m["name"] == tool["name"])
                .map(|m| text(m, "content"));
            for (key, value, limit) in [
                (
                    "arguments",
                    Some(args.as_str()),
                    ASSISTANT_MAX_TOOL_ARGUMENTS,
                ),
                ("output", output, ASSISTANT_MAX_TOOL_OUTPUT),
            ] {
                if let Some(s) = value.filter(|_| tool[key].is_null() && budget > 0) {
                    tool[key] = json!(detail(s, limit.min(budget)));
                }
                budget = budget.saturating_sub(text(tool, key).encode_utf16().count());
            }
        }
    }
}
