//! What a running agent relays of its subagents while they run (maki's
//! `session/update`s carrying `_meta.maki.taskId`, and its
//! `_maki/task/state` notifications, [`crate::acp`]): kept apart from the
//! session's own turn, per subagent, for its view (`agent_chat.task.state`
//! answers from it). The transcript has them once the agent stores them.

use indexmap::IndexMap;
use roamgate_agents::js::{self, Obj};
use serde_json::{Value, json};

use crate::agy_subagent::SubagentState;

/// The entries kept per subagent, the latest.
const KEPT: usize = 200;

#[derive(Default)]
struct LiveTask {
    state: Option<SubagentState>,
    /// Its relayed updates as the chat's entries (`HistoryEntry`).
    entries: Vec<Value>,
    /// The assistant message being written (its entry's index).
    writing: Option<usize>,
    seq: u64,
}

/// The subagents a session's agent relays, by task id.
#[derive(Default)]
pub struct LiveSubagents {
    tasks: IndexMap<String, LiveTask>,
}

/// An ACP content's words: a text block, or a tool call's `content` list.
fn content_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::Object(block)) => match block.get("content") {
            Some(inner) => content_text(Some(inner)),
            None => js::sv(block.get("text")).to_owned(),
        },
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| content_text(Some(item)))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

impl LiveSubagents {
    fn task(&mut self, task_id: &str) -> &mut LiveTask {
        self.tasks.entry(task_id.to_owned()).or_default()
    }

    /// One relayed `session/update` of the subagent, at `sent_at` (ISO).
    pub fn update(&mut self, task_id: &str, update: &Obj, sent_at: &str) {
        let task = self.task(task_id);
        let kind = js::sv(update.get("sessionUpdate"));
        let push = |task: &mut LiveTask, entry: Value| {
            task.seq += 1;
            let mut entry = entry;
            entry["id"] = json!(format!("live-sub:{task_id}:{}", task.seq));
            entry["sent_at"] = json!(sent_at);
            task.entries.push(entry);
            if task.entries.len() > KEPT {
                task.entries.remove(0);
                task.writing = task.writing.and_then(|at| at.checked_sub(1));
            }
        };
        match kind {
            "agent_message_chunk" | "user_message_chunk" => {
                let text = content_text(update.get("content"));
                if text.is_empty() {
                    return;
                }
                let role = if kind == "user_message_chunk" {
                    "user"
                } else {
                    "assistant"
                };
                if let Some(at) = task.writing
                    && task.entries.get(at).is_some_and(|e| e["role"] == role)
                {
                    let entry = &mut task.entries[at];
                    entry["text"] = json!(format!("{}{text}", js::sv(entry.get("text"))));
                    return;
                }
                push(task, json!({"role": role, "kind": "message", "text": text}));
                task.writing = Some(task.entries.len() - 1);
            }
            "tool_call" => {
                task.writing = None;
                let input = update.get("rawInput").filter(|input| !input.is_null());
                push(
                    task,
                    json!({
                        "role": "assistant",
                        "kind": "tool_call",
                        "tool_name": js::truthy(js::sv(update.get("title")))
                            .unwrap_or(js::sv(update.get("kind"))),
                        "text": input.map_or(String::new(), Value::to_string),
                        "source_call_id": update.get("toolCallId"),
                    }),
                );
            }
            "tool_call_update" => {
                let status = js::sv(update.get("status"));
                if status != "completed" && status != "failed" {
                    return;
                }
                task.writing = None;
                push(
                    task,
                    json!({
                        "role": "tool",
                        "kind": "tool_result",
                        "text": content_text(update.get("content")),
                        "source_call_id": update.get("toolCallId"),
                        "is_error": status == "failed",
                    }),
                );
            }
            _ => {}
        }
    }

    /// The agent's `_<ns>/task/state` notification of the subagent.
    pub fn set_state(&mut self, task_id: &str, item: &Obj) {
        let flag = |key: &str| item.get(key).and_then(Value::as_bool) == Some(true);
        let state = SubagentState {
            active: flag("active"),
            running: flag("running"),
            queued: item.get("queued").and_then(Value::as_u64).unwrap_or(0) as usize,
            error: item.get("error").and_then(Value::as_str).map(str::to_owned),
        };
        let task = self.task(task_id);
        if !state.running {
            task.writing = None;
        }
        task.state = Some(state);
    }

    /// The subagent's last state said, and its relayed entries.
    pub fn of(&self, task_id: &str) -> (Option<SubagentState>, Vec<Value>) {
        self.tasks.get(task_id).map_or((None, Vec::new()), |task| {
            (task.state.clone(), task.entries.clone())
        })
    }

    /// The subagents still at work (none said it ended), each with what
    /// it relayed as a handover's trajectory (`{"steps": [...]}`,
    /// [`roamgate_agents::subagent_handover`]): what a switch has of a
    /// subagent its agent has not stored yet.
    pub fn active(&self) -> Vec<(String, Value)> {
        self.tasks
            .iter()
            .filter(|(_, task)| task.state.as_ref().is_none_or(|state| state.active))
            .map(|(id, task)| (id.clone(), trajectory(&task.entries)))
            .collect()
    }
}

/// Relayed entries as a trajectory's steps.
fn trajectory(entries: &[Value]) -> Value {
    let steps: Vec<Value> = entries
        .iter()
        .filter_map(|entry| {
            let text = js::sv(entry.get("text"));
            let call = entry.get("source_call_id").cloned().unwrap_or(Value::Null);
            Some(match (js::sv(entry.get("role")), js::sv(entry.get("kind"))) {
                ("user", "message") => json!({"source": "user", "message": text}),
                ("assistant", "message") => json!({"source": "agent", "message": text}),
                (_, "tool_call") => json!({"source": "agent", "message": "", "tool_calls": [{
                    "tool_call_id": call,
                    "function_name": entry.get("tool_name"),
                    "arguments": serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!({})),
                }]}),
                (_, "tool_result") => json!({"source": "system", "observation": {"results": [
                    {"source_call_id": call, "content": text}
                ]}}),
                _ => return None,
            })
        })
        .collect();
    json!({"steps": steps})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(value: Value) -> Obj {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_subagent_s_updates_are_its_entries_and_its_state_its_own() {
        let mut live = LiveSubagents::default();
        let at = "2026-12-12T20:00:00.000Z";
        live.update("call_1", &update(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "Also hidden files"}})), at);
        for part in ["Look", "ing."] {
            live.update("call_1", &update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": part}})), at);
        }
        live.update("call_1", &update(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "bash", "rawInput": {"cmd": "ls -a"}})), at);
        live.update("call_1", &update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "in_progress"})), at);
        live.update("call_1", &update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": ".git"}}]})), at);
        live.update("call_1", &update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done"}})), at);
        live.set_state(
            "call_1",
            &update(json!({"active": true, "running": false, "queued": 0, "error": null})),
        );
        let (state, entries) = live.of("call_1");
        assert_eq!(
            state,
            Some(SubagentState {
                active: true,
                running: false,
                queued: 0,
                error: None
            })
        );
        let shown: Vec<(String, String, String)> = entries
            .iter()
            .map(|e| {
                (
                    js::sv(e.get("role")).into(),
                    js::sv(e.get("kind")).into(),
                    js::sv(e.get("text")).into(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("user".into(), "message".into(), "Also hidden files".into()),
                ("assistant".into(), "message".into(), "Looking.".into()),
                (
                    "assistant".into(),
                    "tool_call".into(),
                    r#"{"cmd":"ls -a"}"#.into()
                ),
                ("tool".into(), "tool_result".into(), ".git".into()),
                ("assistant".into(), "message".into(), "Done".into()),
            ]
        );
        assert_eq!(entries[2]["tool_name"], "bash");
        assert_eq!(entries[0]["id"], "live-sub:call_1:1");
        // Another subagent's are not its.
        assert_eq!(live.of("call_2"), (None, Vec::new()));

        // Still active: a switch has it as a trajectory.
        let active = live.active();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].0, "call_1");
        assert_eq!(
            active[0].1["steps"],
            json!([
                {"source": "user", "message": "Also hidden files"},
                {"source": "agent", "message": "Looking."},
                {"source": "agent", "message": "", "tool_calls": [{"tool_call_id": "t1",
                    "function_name": "bash", "arguments": {"cmd": "ls -a"}}]},
                {"source": "system", "observation": {"results": [
                    {"source_call_id": "t1", "content": ".git"}]}},
                {"source": "agent", "message": "Done"},
            ])
        );
        // Ended, it is the agent's to store.
        live.set_state(
            "call_1",
            &update(json!({"active": false, "running": false, "queued": 0, "error": null})),
        );
        assert!(live.active().is_empty());
    }
}
