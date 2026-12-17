//! What a page is sent of Ranger's state (`bridge.assistant.*`'s answers
//! and the `{assistant}` push): the snapshot with its last
//! [`VIEW_MESSAGES`] messages, and each finished tool call's arguments and
//! output left out when they are long (`details: true` in their place).
//!
//! The state itself keeps everything (the model's context, `state.json`):
//! a page reads the earlier messages a page at a time
//! (`bridge.assistant.messages`) and a call's details when it opens them
//! (`bridge.assistant.tool`). Before, every read and every push carried the
//! whole chat, tool results included: a megabyte, nine tenths of it tool
//! output nobody had opened.

use serde_json::{Map, Value};

/// The messages a snapshot carries: the chat's last ones.
pub const VIEW_MESSAGES: usize = 20;

/// A page of earlier messages, at most.
pub const MAX_PAGE: usize = 50;

/// A finished call's arguments and output stay inline up to this many
/// bytes together: short ones cost less than the read that would fetch
/// them.
pub const INLINE_TOOL_BYTES: usize = 256;

/// The snapshot as a page gets it.
pub fn browser_view(snapshot: &Value) -> Value {
    let Some(map) = snapshot.as_object() else {
        return snapshot.clone();
    };
    let mut view = Map::with_capacity(map.len() + 1);
    for (key, value) in map {
        if key != "messages" {
            view.insert(key.clone(), value.clone());
        }
    }
    if let Some(messages) = map.get("messages").and_then(Value::as_array) {
        let start = messages.len().saturating_sub(VIEW_MESSAGES);
        view.insert(
            "messages".into(),
            Value::Array(messages[start..].iter().map(message_view).collect()),
        );
        if start > 0 {
            view.insert("earlier_messages".into(), Value::from(start));
        }
    }
    Value::Object(view)
}

/// A message as a page gets it: its long finished tool calls without
/// their arguments and output.
pub fn message_view(message: &Value) -> Value {
    let mut message = message.clone();
    if let Some(tools) = message.get_mut("tools").and_then(Value::as_array_mut) {
        for tool in tools {
            fold_tool(tool);
        }
    }
    message
}

fn fold_tool(tool: &mut Value) {
    let Some(map) = tool.as_object_mut() else {
        return;
    };
    if map.get("status").and_then(Value::as_str) == Some("running") {
        return;
    }
    let size: usize = ["arguments", "output"]
        .iter()
        .filter_map(|key| map.get(*key).and_then(Value::as_str))
        .map(str::len)
        .sum();
    if size <= INLINE_TOOL_BYTES {
        return;
    }
    map.remove("arguments");
    map.remove("output");
    map.insert("details".into(), Value::Bool(true));
}

/// `bridge.assistant.messages`: the page of up to `limit` messages before
/// `before` (a message id) in `snapshot`'s chat, oldest first, and how many
/// come before them. `None` when `before` is not in the chat.
pub fn messages_before(snapshot: &Value, before: &str, limit: usize) -> Option<Value> {
    let messages = snapshot.get("messages").and_then(Value::as_array)?;
    let end = messages
        .iter()
        .position(|m| m.get("id").and_then(Value::as_str) == Some(before))?;
    let start = end.saturating_sub(limit.clamp(1, MAX_PAGE));
    let mut page = serde_json::json!({
        "session_id": snapshot.get("session_id").cloned().unwrap_or(Value::Null),
        "messages": messages[start..end].iter().map(message_view).collect::<Vec<_>>(),
    });
    if start > 0 {
        page["earlier_messages"] = Value::from(start);
    }
    Some(page)
}

/// `bridge.assistant.tool`: tool call `tool_id` of message `message_id`,
/// whole, from `snapshot`.
pub fn tool_of(snapshot: &Value, message_id: &str, tool_id: &str) -> Option<Value> {
    snapshot
        .get("messages")?
        .as_array()?
        .iter()
        .find(|m| m.get("id").and_then(Value::as_str) == Some(message_id))?
        .get("tools")?
        .as_array()?
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(tool_id))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(id: usize, output: &str) -> Value {
        json!({
            "id": format!("m{id}"),
            "role": "assistant",
            "text": "t",
            "sent_at": "2026-12-14T00:00:00Z",
            "tools": [
                {"id": "big", "name": "read", "status": "completed",
                 "arguments": "{}", "output": output},
                {"id": "small", "name": "read", "status": "completed",
                 "arguments": "{}", "output": "short"},
                {"id": "live", "name": "read", "status": "running",
                 "arguments": "{}", "output": "x".repeat(5000)},
            ],
            "sources": [],
        })
    }

    fn snapshot(count: usize) -> Value {
        let messages: Vec<Value> = (0..count).map(|i| message(i, &"o".repeat(4000))).collect();
        json!({"session_id": "s", "revision": 1, "messages": messages, "running": false})
    }

    #[test]
    fn a_view_carries_the_last_messages_and_counts_the_earlier_ones() {
        let view = browser_view(&snapshot(45));
        let messages = view["messages"].as_array().unwrap();
        assert_eq!(messages.len(), VIEW_MESSAGES);
        assert_eq!(messages[0]["id"], "m25");
        assert_eq!(view["earlier_messages"], 25);
        assert_eq!(view["revision"], 1);
    }

    #[test]
    fn a_short_chat_has_no_earlier_messages() {
        let view = browser_view(&snapshot(3));
        assert_eq!(view["messages"].as_array().unwrap().len(), 3);
        assert!(view.get("earlier_messages").is_none());
    }

    #[test]
    fn long_finished_calls_leave_their_details_for_a_read() {
        let view = browser_view(&snapshot(1));
        let tools = view["messages"][0]["tools"].as_array().unwrap();
        assert!(tools[0].get("output").is_none() && tools[0].get("arguments").is_none());
        assert_eq!(tools[0]["details"], true);
        assert_eq!(tools[1]["output"], "short");
        assert!(tools[1].get("details").is_none());
        // A running call is shown as it goes.
        assert_eq!(tools[2]["output"].as_str().unwrap().len(), 5000);
    }

    #[test]
    fn the_state_keeps_what_the_view_leaves_out() {
        let state = snapshot(1);
        let _ = browser_view(&state);
        assert_eq!(
            state["messages"][0]["tools"][0]["output"]
                .as_str()
                .unwrap()
                .len(),
            4000
        );
        let tool = tool_of(&state, "m0", "big").unwrap();
        assert_eq!(tool["output"].as_str().unwrap().len(), 4000);
        assert!(tool_of(&state, "m0", "nope").is_none());
        assert!(tool_of(&state, "nope", "big").is_none());
    }

    #[test]
    fn earlier_messages_come_a_page_at_a_time() {
        let state = snapshot(45);
        let page = messages_before(&state, "m15", 10).unwrap();
        let messages = page["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 10);
        assert_eq!(messages[0]["id"], "m5");
        assert_eq!(messages[9]["id"], "m14");
        assert_eq!(page["earlier_messages"], 5);
        assert_eq!(messages[0]["tools"][0]["details"], true);
        let first = messages_before(&state, "m5", 50).unwrap();
        assert_eq!(first["messages"].as_array().unwrap().len(), 5);
        assert!(first.get("earlier_messages").is_none());
        assert!(messages_before(&state, "gone", 10).is_none());
    }
}
