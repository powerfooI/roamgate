//! A Codex session's subagents, as Roamgate's agent tasks (`AgentTask`).
//!
//! Codex records a subagent twice over, depending on its multi-agent
//! version:
//!
//! - Its collaboration tools (0.17x): an `item_completed` event of type
//!   `SubAgentActivity` when it starts (its call's id, its own thread's id
//!   and its path, `/root/<task name>`) and when it ends (`completed`...),
//!   and its final answer as an `agent_message` whose author is its path
//!   (`Message Type: FINAL_ANSWER ... Payload:\n<text>`).
//! - Its first multi-agent tools: a `spawn_agent` function call (its
//!   `message` and `agent_type`) whose output names the thread
//!   (`{"agent_id", "nickname"}`), and `wait_agent` / `close_agent`
//!   outputs with each agent's status (`{"completed": text}`,
//!   `{"errored": text}`).
//!
//! Each subagent is a thread of its own, its rollout under the same
//! sessions: the task's `agentId` is that thread's id, which
//! `agent_task.get` finds by id.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::js::{self, Obj, sv};

/// Codex's subagents in a session's records, newest first.
pub fn parse_codex_session_tasks(records: &[Obj]) -> Vec<Value> {
    let mut tasks: Vec<Obj> = Vec::new();
    // By the subagent's thread id, and by its path.
    let mut by_thread: HashMap<String, usize> = HashMap::new();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    // spawn_agent calls waiting for their output: their arguments.
    let mut spawns: HashMap<String, (Obj, String)> = HashMap::new();
    let mut waits: HashSet<String> = HashSet::new();
    for record in records {
        let at = sv(record.get("timestamp")).to_owned();
        let Some(payload) = js::rec(record.get("payload")) else {
            continue;
        };
        match (sv(record.get("type")), sv(payload.get("type"))) {
            ("event_msg", "item_completed") => {
                let Some(item) = js::rec(payload.get("item")) else {
                    continue;
                };
                if sv(item.get("type")) != "SubAgentActivity" {
                    continue;
                }
                let thread = sv(item.get("agent_thread_id")).to_owned();
                if thread.is_empty() {
                    continue;
                }
                let kind = sv(item.get("kind"));
                if kind == "started" {
                    if by_thread.contains_key(&thread) {
                        continue;
                    }
                    let path = sv(item.get("agent_path")).to_owned();
                    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                    let detail = [sv(item.get("model")), sv(item.get("reasoning_effort"))]
                        .into_iter()
                        .filter(|word| !word.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let id = js::truthy(sv(item.get("id"))).unwrap_or(&thread).to_owned();
                    by_thread.insert(thread.clone(), tasks.len());
                    if !path.is_empty() {
                        by_path.insert(path, tasks.len());
                    }
                    tasks.push(obj! {
                        "id" => id,
                        "kind" => "agent",
                        "title" => js::truthy(&name).unwrap_or("Subagent"),
                        "detail" => js::truthy(&detail).map(str::to_owned),
                        "agentId" => thread,
                        "status" => "running",
                        "startedAt" => js::truthy(&at).map(str::to_owned),
                    });
                } else if let Some(&index) = by_thread.get(&thread) {
                    settle(&mut tasks[index], ended_status(kind), &at, None);
                }
            }
            ("response_item", "agent_message") => {
                let author = sv(payload.get("author"));
                let Some(&index) = by_path.get(author) else {
                    continue;
                };
                let text = crate::utils::text_from_content(payload.get("content"));
                if !text.contains("FINAL_ANSWER") {
                    continue;
                }
                let answer = text
                    .split_once("Payload:\n")
                    .map_or(text.as_str(), |(_, answer)| answer);
                if let Some(answer) = js::truthy(js::trim(answer)) {
                    tasks[index].insert("summary".into(), js::head16(answer, 2000).into());
                }
            }
            ("response_item", "function_call") => {
                let call = sv(payload.get("call_id")).to_owned();
                match sv(payload.get("name")) {
                    "spawn_agent" if !call.is_empty() => {
                        let args = js::parse(sv(payload.get("arguments")))
                            .and_then(|args| args.as_object().cloned())
                            .unwrap_or_default();
                        spawns.insert(call, (args, at));
                    }
                    "wait_agent" | "wait" | "close_agent" if !call.is_empty() => {
                        waits.insert(call);
                    }
                    _ => {}
                }
            }
            ("response_item", "function_call_output") => {
                let call = sv(payload.get("call_id"));
                let output = match payload.get("output") {
                    Some(Value::String(text)) => js::parse(text),
                    Some(other) => Some(other.clone()),
                    None => None,
                };
                if let Some((args, started)) = spawns.remove(call) {
                    let Some(thread) = output
                        .as_ref()
                        .and_then(|output| output.get("agent_id"))
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                    else {
                        // The collaboration tools say the thread in the
                        // SubAgentActivity event instead.
                        continue;
                    };
                    if by_thread.contains_key(&thread) {
                        continue;
                    }
                    let nickname = output
                        .as_ref()
                        .and_then(|output| output.get("nickname"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let message = js::trim(sv(args.get("message")));
                    let first = message.lines().next().unwrap_or("");
                    let title = js::truthy(first)
                        .map(|line| js::head16(line, 120))
                        .or_else(|| js::truthy(nickname).map(str::to_owned))
                        .unwrap_or_else(|| "Subagent".into());
                    let detail = [sv(args.get("agent_type")), nickname]
                        .into_iter()
                        .filter(|word| !word.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    by_thread.insert(thread.clone(), tasks.len());
                    tasks.push(obj! {
                        "id" => call,
                        "kind" => "agent",
                        "title" => title,
                        "detail" => js::truthy(&detail).map(str::to_owned),
                        "agentId" => thread,
                        "status" => "running",
                        "startedAt" => js::truthy(&started).map(str::to_owned),
                    });
                    continue;
                }
                if !waits.remove(call) {
                    continue;
                }
                let Some(states) = output.as_ref().and_then(|output| {
                    output
                        .get("status")
                        .or_else(|| output.get("previous_status"))
                        .cloned()
                }) else {
                    continue;
                };
                // close_agent says one agent's status, wait_agent each one's.
                let pairs: Vec<(String, Value)> = match &states {
                    Value::Object(map)
                        if map.keys().all(|key| by_thread.contains_key(key.as_str())) =>
                    {
                        map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
                    }
                    _ => Vec::new(),
                };
                for (thread, state) in pairs {
                    let Some(&index) = by_thread.get(&thread) else {
                        continue;
                    };
                    let (status, text) = match &state {
                        Value::Object(state) => match state.iter().next() {
                            Some((kind, text)) => (ended_status(kind), text.as_str()),
                            None => continue,
                        },
                        Value::String(kind) => (ended_status(kind), None),
                        _ => continue,
                    };
                    if status == "running" {
                        continue;
                    }
                    settle(&mut tasks[index], status, &at, text);
                }
            }
            _ => {}
        }
    }
    tasks.reverse();
    tasks.into_iter().map(Value::Object).collect()
}

/// A subagent's own rollout as its chat reads it. Codex forks the
/// parent's history into it (the parent's `session_meta` and records up
/// to the `spawn_agent` call): that is left out, the subagent's task (an
/// `agent_message` from its parent, `NEW_TASK`, its prompt encrypted)
/// reading as the user's message. Any other rollout is as it is.
pub fn subagent_records(mut records: Vec<Obj>) -> Vec<Obj> {
    let meta = |record: &Obj| sv(record.get("type")) == "session_meta";
    let Some(first) = records.iter().position(meta) else {
        return records;
    };
    let own = js::rec(records[first].get("payload"));
    if own.is_none_or(|payload| sv(payload.get("parent_thread_id")).is_empty()) {
        return records;
    }
    let path = own
        .map(|payload| sv(payload.get("agent_path")).to_owned())
        .unwrap_or_default();
    if let Some(forked) = records.iter().skip(first + 1).position(meta) {
        let forked = first + 1 + forked;
        let spawn = records[forked..].iter().position(|record| {
            js::rec(record.get("payload")).is_some_and(|payload| {
                sv(payload.get("type")) == "function_call"
                    && sv(payload.get("name")) == "spawn_agent"
            })
        });
        if let Some(spawn) = spawn {
            let end = forked + spawn + 1;
            let end = records[end..]
                .iter()
                .position(|record| {
                    js::rec(record.get("payload"))
                        .is_some_and(|payload| sv(payload.get("type")) == "task_started")
                })
                .map_or(end, |at| end + at);
            records.drain(forked..end);
        }
    }
    for record in &mut records {
        let Some(payload) = js::rec(record.get("payload")) else {
            continue;
        };
        if sv(record.get("type")) != "response_item"
            || sv(payload.get("type")) != "agent_message"
            || (!path.is_empty() && sv(payload.get("recipient")) != path)
        {
            continue;
        }
        let text = crate::utils::text_from_content(payload.get("content"));
        if !text.contains("NEW_TASK") {
            continue;
        }
        let task = text
            .split_once("Payload:\n")
            .map(|(_, task)| js::trim(task).to_owned())
            .filter(|task| !task.is_empty())
            .unwrap_or_else(|| {
                let name = path.rsplit('/').next().unwrap_or(&path);
                format!("Task: {name}")
            });
        record.insert(
            "payload".into(),
            serde_json::json!({
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": task}],
            }),
        );
    }
    records
}

/// A subagent's status from Codex's word for how it ended.
fn ended_status(kind: &str) -> &'static str {
    match kind {
        "completed" | "complete" | "done" => "completed",
        "errored" | "error" | "failed" => "failed",
        "interrupted" | "closed" | "shutdown" | "cancelled" | "canceled" | "killed" => "stopped",
        _ => "running",
    }
}

fn settle(task: &mut Obj, status: &str, at: &str, summary: Option<&str>) {
    if sv(task.get("status")) != "running" || status == "running" {
        return;
    }
    task.insert("status".into(), status.into());
    if !at.is_empty() {
        task.insert("endedAt".into(), at.into());
    }
    if let Some(summary) = summary.and_then(|text| js::truthy(js::trim(text)))
        && !task.contains_key("summary")
    {
        task.insert("summary".into(), js::head16(summary, 2000).into());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn records(lines: &[Value]) -> Vec<Obj> {
        lines
            .iter()
            .map(|line| line.as_object().unwrap().clone())
            .collect()
    }

    #[test]
    fn the_collaboration_tools_name_the_thread_in_their_activity_events() {
        let tasks = parse_codex_session_tasks(&records(&[
            json!({"timestamp": "2026-12-12T17:54:43.614Z", "type": "response_item", "payload": {"type": "function_call", "name": "spawn_agent", "namespace": "collaboration", "arguments": "{\"task_name\":\"read_readme\",\"message\":\"gAAAA\"}", "call_id": "call_6af9"}}),
            json!({"timestamp": "2026-12-12T17:54:43.781Z", "type": "event_msg", "payload": {"type": "item_completed", "item": {"type": "SubAgentActivity", "model": "gpt-6.2-sol", "reasoning_effort": "low", "id": "call_6af9", "kind": "started", "agent_thread_id": "01a26b64-9535-7521-b7d4-7b4eb017b37b", "agent_path": "/root/read_readme"}}}),
            json!({"timestamp": "2026-12-12T17:54:43.790Z", "type": "response_item", "payload": {"type": "function_call_output", "call_id": "call_6af9", "output": "{\"task_name\":\"/root/read_readme\"}"}}),
        ]));
        assert_eq!(
            tasks,
            vec![json!({
                "id": "call_6af9", "kind": "agent", "title": "read_readme",
                "detail": "gpt-6.2-sol · low",
                "agentId": "01a26b64-9535-7521-b7d4-7b4eb017b37b",
                "status": "running", "startedAt": "2026-12-12T17:54:43.781Z",
            })]
        );
        let tasks = parse_codex_session_tasks(&records(&[
            json!({"timestamp": "2026-12-12T17:54:43.781Z", "type": "event_msg", "payload": {"type": "item_completed", "item": {"type": "SubAgentActivity", "id": "call_6af9", "kind": "started", "agent_thread_id": "t-c", "agent_path": "/root/read_readme"}}}),
            json!({"timestamp": "2026-12-12T17:54:52.214Z", "type": "event_msg", "payload": {"type": "item_completed", "item": {"type": "SubAgentActivity", "id": "subagent-completed-x", "kind": "completed", "agent_thread_id": "t-c", "agent_path": "/root/read_readme"}}}),
            json!({"timestamp": "2026-12-12T17:54:52.226Z", "type": "response_item", "payload": {"type": "agent_message", "author": "/root/read_readme", "recipient": "/root", "content": [{"type": "input_text", "text": "Message Type: FINAL_ANSWER\nTask name: /root\nSender: /root/read_readme\nPayload:\nThe first line of `README.md` is `# probe`."}]}}),
        ]));
        assert_eq!(tasks[0]["status"], "completed");
        assert_eq!(tasks[0]["endedAt"], "2026-12-12T17:54:52.214Z");
        assert_eq!(
            tasks[0]["summary"],
            "The first line of `README.md` is `# probe`."
        );
    }

    #[test]
    fn the_first_multi_agent_tools_name_it_in_the_spawn_s_output() {
        let tasks = parse_codex_session_tasks(&records(&[
            json!({"timestamp": "2026-06-23T15:04:00.000Z", "type": "response_item", "payload": {"type": "function_call", "name": "spawn_agent", "namespace": "multi_agent_v1", "arguments": "{\"agent_type\":\"explorer\",\"fork_context\":true,\"message\":\"Review this comment\\nTask: inspect\"}", "call_id": "c1"}}),
            json!({"timestamp": "2026-06-23T15:04:01.000Z", "type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1", "output": "Full-history forked agents inherit the parent agent type"}}),
            json!({"timestamp": "2026-06-23T15:04:10.000Z", "type": "response_item", "payload": {"type": "function_call", "name": "spawn_agent", "arguments": "{\"agent_type\":\"explorer\",\"message\":\"Review this comment\\nTask: inspect\"}", "call_id": "c2"}}),
            json!({"timestamp": "2026-06-23T15:04:11.000Z", "type": "response_item", "payload": {"type": "function_call_output", "call_id": "c2", "output": "{\"agent_id\":\"019ef505-2ddb-71a1-b89c-970ed1ffe722\",\"nickname\":\"Descartes\"}"}}),
            json!({"timestamp": "2026-06-23T15:05:00.000Z", "type": "response_item", "payload": {"type": "function_call", "name": "wait_agent", "arguments": "{\"targets\":[\"019ef505-2ddb-71a1-b89c-970ed1ffe722\"]}", "call_id": "w1"}}),
            json!({"timestamp": "2026-06-23T15:06:00.000Z", "type": "response_item", "payload": {"type": "function_call_output", "call_id": "w1", "output": "{\"status\":{\"019ef505-2ddb-71a1-b89c-970ed1ffe722\":{\"completed\":\"The comment refers to handle_bus_message\"}}}"}}),
        ]));
        assert_eq!(
            tasks,
            vec![json!({
                "id": "c2", "kind": "agent", "title": "Review this comment",
                "detail": "explorer · Descartes",
                "agentId": "019ef505-2ddb-71a1-b89c-970ed1ffe722",
                "status": "completed", "startedAt": "2026-06-23T15:04:10.000Z",
                "endedAt": "2026-06-23T15:06:00.000Z",
                "summary": "The comment refers to handle_bus_message",
            })]
        );
    }
}
