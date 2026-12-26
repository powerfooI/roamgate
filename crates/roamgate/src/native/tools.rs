//! Compact tool details kept in the same private transcript as the chat.
//! A verbose command must not crowd out the assistant's answer.
use roamgate_base::secrets::{SECRET_KEY, redact_secrets};
use serde_json::{Value, json};

const MAX_DETAILS: usize = 128 * 1024;
const MAX_INPUT: usize = 16 * 1024;
const MAX_OUTPUT: usize = 8 * 1024;

fn clean(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, field) in fields {
                if SECRET_KEY.is_match(key) || key.eq_ignore_ascii_case("env") {
                    *field = json!("[secret]");
                } else {
                    clean(field);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(clean),
        Value::String(text) => *text = redact_secrets(text).text,
        _ => {}
    }
}

fn finish(tool: &mut Value, status: &str, now: i64) {
    tool["status"] = json!(status);
    if let Some(start) = tool["started_at"].as_i64() {
        tool["duration_ms"] = json!(now.saturating_sub(start).max(0));
    }
}

pub(super) fn close(messages: &mut [Value], interrupted: bool, now: i64) {
    for m in messages
        .iter_mut()
        .rev()
        .take_while(|m| m["role"] != "user")
    {
        if m["role"] == "tool" && m["status"] == "running" {
            finish(
                m,
                if interrupted {
                    "interrupted"
                } else {
                    "incomplete"
                },
                now,
            );
        }
    }
}

pub(super) fn update(messages: &mut Vec<Value>, used: &mut usize, event: &Value, now: i64) {
    let id = &event["tool_use_id"];
    let existing = messages
        .iter_mut()
        .rev()
        .take_while(|m| m["role"] != "user")
        .find(|m| m["role"] == "tool" && m["id"] == *id);
    let remaining = MAX_DETAILS.saturating_sub(*used);
    if event["type"] == "tool_use" {
        // Some drivers first announce the call and then repeat it with
        // complete arguments. Preserve its original position and start.
        let tool = if let Some(tool) = existing {
            tool
        } else {
            messages.push(json!({"role":"tool","text":event["name"],"id":id,"status":"running","started_at":now}));
            messages.last_mut().unwrap()
        };
        let input = &event["input"];
        if input.is_null() || input.as_object().is_some_and(|obj| obj.is_empty()) {
            return;
        }
        let limit = remaining.min(MAX_INPUT);
        if serde_json::to_vec(input).unwrap().len() <= limit {
            let mut value = input.clone();
            clean(&mut value);
            let bytes = serde_json::to_vec(&value).unwrap().len();
            if bytes <= limit {
                *used += bytes;
                tool["input"] = value;
                tool.as_object_mut().unwrap().remove("input_truncated");
                return;
            }
        }
        tool.as_object_mut().unwrap().remove("input");
        tool["input_truncated"] = json!(true);
    } else if let Some(tool) = existing {
        let failed = event["is_error"] == true;
        tool["error"] = json!(failed);
        finish(tool, if failed { "failed" } else { "done" }, now);
        let text = event["text"].as_str().unwrap_or_default();
        let end = text.floor_char_boundary(remaining.min(MAX_OUTPUT));
        if end < text.len() {
            tool["output_truncated"] = json!(true);
        }
        if end > 0 {
            let output = redact_secrets(&text[..end]).text;
            *used += output.len();
            tool["output"] = json!(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_id_merges_within_one_turn_only_and_never_leaves_stale_spinners() {
        let mut messages = vec![json!({"role":"tool","id":"a"}), json!({"role":"user"})];
        let mut used = 0;
        let mut event = json!({"type":"tool_use","name":"Bash","tool_use_id":"a"});
        update(&mut messages, &mut used, &event, 5);
        event["input"] = json!({"command":"echo hello","env":{"TOKEN":"sensitive"}});
        update(&mut messages, &mut used, &event, 10);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2]["input"]["env"], "[secret]");
        let result = json!({"type":"tool_result","tool_use_id":"a","is_error":true,"text":"password=123456789"});
        update(&mut messages, &mut used, &result, 25);
        assert_eq!(messages[2]["duration_ms"], 20);
        assert_eq!(messages[2]["output"], "password=[secret]");
        messages.push(json!({"role":"user"}));
        update(&mut messages, &mut used, &result, 40);
        update(&mut messages, &mut used, &event, 45);
        close(&mut messages, true, 50);
        assert_eq!(messages[2]["status"], "failed");
        assert_eq!(messages[2]["duration_ms"], 20);
        assert_eq!(messages[4]["status"], "interrupted");
    }

    #[test]
    fn large_details_are_bounded_without_cutting_utf8_or_dropping_status() {
        let mut messages = vec![];
        let mut used = MAX_DETAILS - 4;
        update(
            &mut messages,
            &mut used,
            &json!({"type":"tool_use","tool_use_id":1,"input":{"command":"ls"}}),
            0,
        );
        update(
            &mut messages,
            &mut used,
            &json!({"type":"tool_result","tool_use_id":1,"text":"\u{2605}\u{2605}"}),
            10,
        );
        assert_eq!(messages[0]["input_truncated"], true);
        assert_eq!(messages[0]["output"], "\u{2605}");
        assert_eq!(messages[0]["output_truncated"], true);
        assert_eq!(messages[0]["status"], "done");
        assert!(used <= MAX_DETAILS);
    }
}
