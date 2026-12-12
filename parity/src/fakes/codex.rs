//! fake-codex: Codex.
//!
//! - `codex [flags] app-server` speaks Codex's app server protocol
//!   (JSON-RPC on stdio, its v2 API) as Codex 0.174 does: `initialize`,
//!   `thread/start` (a new thread: the script's `thread_id`, else
//!   [`THREAD`]), `thread/resume` (the thread asked for, unless it is the
//!   script's `missing_thread`: an error), `model/list` (the script's
//!   `models`, each `{id, efforts}` or an id), `turn/steer`,
//!   `turn/interrupt`, and `turn/start`, answered with the turn's id
//!   (`turn-N`), `turn/started`, then the script's next turn of `turns`
//!   (else `default_turn`, else nothing) and `turn/completed`
//!   (`interrupted` after an interrupt). A turn's entries are lines
//!   written as they are, after `{{thread_id}}`, `{{turn_id}}`,
//!   `{{user_text}}`, `{{model}}`, `{{effort}}`, `{{approval}}` (the
//!   turn's or the thread's approval policy), `{{decision}}` (the last
//!   answer's `decision`, as JSON text when not a string) and
//!   `{{mcp_servers}}` (the thread's `config`, as JSON) and
//!   `{{session_history}}` (the messages of the thread's rollout,
//!   [`super::sessions`]) are filled in; with `persist: true` each turn
//!   (its text, its agent messages) is appended to that rollout;
//!   except `{"$await_response": true}` (waits for the answer to a
//!   request the turn made), `{"$await_interrupt": true}` (waits for
//!   `turn/interrupt`) and `{"$delay_ms": n}`.
//! - Run by a fake Herdr terminal pane (`PARITY_CLAUDE_TUI`), the TUI: it
//!   stays until killed or its stdin closes.
//! - Otherwise a rule's answer, as every fake.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};

use super::respond;
use super::script::{Answer, Script};

/// A new thread's id without the script's `thread_id`.
pub const THREAD: &str = "019c0000-0000-7000-8000-00000000c0de";
const MODEL: &str = "gpt-fake-codex";

pub fn run(args: &[String], script: &Script, picked: Option<Answer>) -> i32 {
    if std::env::var_os("PARITY_CLAUDE_TUI").is_some() {
        let mut sink = String::new();
        while std::io::stdin()
            .read_line(&mut sink)
            .map(|n| n > 0)
            .unwrap_or(false)
        {
            sink.clear();
        }
        return 0;
    }
    if let Some(answer) = &picked {
        return respond(answer, &std::env::current_dir().unwrap_or_default());
    }
    if !args.iter().any(|arg| arg == "app-server") {
        return match &script.default {
            Some(default) => respond(default, &std::env::current_dir().unwrap_or_default()),
            None => 0,
        };
    }
    serve(script, args)
}

fn fill(value: &Value, vars: &[(&str, &str)]) -> Value {
    match value {
        Value::String(text) => {
            let mut out = text.clone();
            for (name, with) in vars {
                out = out.replace(&format!("{{{{{name}}}}}"), with);
            }
            Value::String(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|item| fill(item, vars)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), fill(item, vars)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn write(out: &mut impl Write, value: &Value) {
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn answer(out: &mut impl Write, id: &Value, result: Value) {
    write(out, &json!({"id": id, "result": result}));
}

fn text_of(message: &Value) -> String {
    message
        .pointer("/params/input")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// The `-c model="..."` override of the app server's arguments.
fn model_of(args: &[String]) -> Option<String> {
    args.windows(2).find_map(|pair| {
        (pair[0] == "-c")
            .then(|| pair[1].strip_prefix("model="))
            .flatten()
            .map(|value| value.trim_matches('"').to_owned())
    })
}

fn serve(script: &Script, args: &[String]) -> i32 {
    let extra = |key: &str| script.extra.get(key);
    let turns: Vec<Value> = extra("turns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let default_turn = extra("default_turn").cloned();
    let fresh = extra("thread_id")
        .and_then(Value::as_str)
        .unwrap_or(THREAD)
        .to_owned();
    let missing = extra("missing_thread")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mut model = model_of(args)
        .or_else(|| extra("model").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| MODEL.to_owned());
    let mut effort = "medium".to_owned();
    let models: Vec<Value> = extra("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .map(|model| {
                    let id = model
                        .get("id")
                        .and_then(Value::as_str)
                        .or_else(|| model.as_str())
                        .unwrap_or("");
                    let efforts: Vec<Value> = model
                        .get("efforts")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_else(|| vec![json!("low"), json!("medium"), json!("high")])
                        .iter()
                        .map(|effort| json!({"reasoningEffort": effort, "description": ""}))
                        .collect();
                    json!({"id": id, "model": id, "displayName": id, "description": "",
                           "hidden": false, "supportedReasoningEfforts": efforts,
                           "defaultReasoningEffort": "medium", "isDefault": false})
                })
                .collect()
        })
        .unwrap_or_default();
    let (sender, lines) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(message) = serde_json::from_str::<Value>(&line)
                && sender.send(message).is_err()
            {
                break;
            }
        }
    });
    let mut out = std::io::stdout().lock();
    let mut thread = fresh.clone();
    let mut approval = String::new();
    let mut config = Value::Null;
    let mut waiting: VecDeque<Value> = VecDeque::new();
    let mut next = 0;
    let mut decision = String::new();
    let ready = |thread: &str, model: &str, effort: &str, approval: &str| {
        json!({
            "thread": {"id": thread, "sessionId": thread, "status": {"type": "idle"}, "cwd": "."},
            "model": model, "modelProvider": "openai", "cwd": ".",
            "approvalPolicy": approval, "sandbox": {"type": "workspaceWrite"},
            "reasoningEffort": effort,
        })
    };
    loop {
        let message = match waiting.pop_front() {
            Some(message) => message,
            None => match lines.recv() {
                Ok(message) => message,
                Err(_) => return 0,
            },
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let method = message.get("method").and_then(Value::as_str);
        match method {
            Some("initialize") => answer(
                &mut out,
                &id,
                json!({"userAgent": "fake-codex/0.174.0", "codexHome": "/fake/.codex",
                       "platformFamily": "unix", "platformOs": "linux"}),
            ),
            Some("thread/start") => {
                thread = fresh.clone();
                approval = message
                    .pointer("/params/approvalPolicy")
                    .and_then(Value::as_str)
                    .unwrap_or("on-request")
                    .to_owned();
                config = message
                    .pointer("/params/config")
                    .cloned()
                    .unwrap_or(Value::Null);
                answer(&mut out, &id, ready(&thread, &model, &effort, &approval));
                write(
                    &mut out,
                    &json!({"method": "thread/started", "params": {"thread": {"id": thread}}}),
                );
            }
            Some("thread/resume") => {
                let asked = message
                    .pointer("/params/threadId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if !missing.is_empty() && asked == missing {
                    write(
                        &mut out,
                        &json!({"id": id, "error": {"code": -32600, "message": format!("no rollout found for thread id {asked}")}}),
                    );
                    continue;
                }
                thread = asked;
                approval = message
                    .pointer("/params/approvalPolicy")
                    .and_then(Value::as_str)
                    .unwrap_or("on-request")
                    .to_owned();
                config = message
                    .pointer("/params/config")
                    .cloned()
                    .unwrap_or(Value::Null);
                answer(&mut out, &id, ready(&thread, &model, &effort, &approval));
            }
            Some("model/list") => {
                let mut data = models.clone();
                if data.is_empty() {
                    data.push(json!({"id": model, "model": model, "displayName": model,
                                     "hidden": false, "supportedReasoningEfforts": [],
                                     "isDefault": true}));
                }
                answer(&mut out, &id, json!({"data": data, "nextCursor": null}));
            }
            Some("turn/steer") => {
                let turn = message
                    .pointer("/params/expectedTurnId")
                    .cloned()
                    .unwrap_or(Value::Null);
                answer(&mut out, &id, json!({"turnId": turn}));
            }
            Some("turn/interrupt") => {
                write(
                    &mut out,
                    &json!({"id": id, "error": {"code": -32600, "message": "no active turn to interrupt"}}),
                );
            }
            Some("turn/start") => {
                next += 1;
                let turn_id = format!("turn-{next}");
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                if let Some(asked) = params.get("model").and_then(Value::as_str) {
                    model = asked.to_owned();
                }
                if let Some(asked) = params.get("effort").and_then(Value::as_str) {
                    effort = asked.to_owned();
                }
                if let Some(asked) = params.get("approvalPolicy").and_then(Value::as_str) {
                    approval = asked.to_owned();
                }
                let turn = match turns.get(next - 1) {
                    Some(Value::Array(turn)) => turn.clone(),
                    _ => match &default_turn {
                        Some(Value::Array(turn)) => turn.clone(),
                        _ => Vec::new(),
                    },
                };
                answer(
                    &mut out,
                    &id,
                    json!({"turn": {"id": turn_id, "items": [], "status": "inProgress", "error": null}}),
                );
                write(
                    &mut out,
                    &json!({"method": "turn/started", "params": {"threadId": thread, "turn": {"id": turn_id, "status": "inProgress"}}}),
                );
                let text = text_of(&message);
                let cwd = std::env::current_dir().unwrap_or_default();
                let history = super::sessions::history("codex", &thread, &cwd);
                let mut said = String::new();
                let mut interrupted = false;
                for entry in &turn {
                    if let Some(delay) = entry.get("$delay_ms").and_then(Value::as_u64) {
                        std::thread::sleep(Duration::from_millis(delay));
                        continue;
                    }
                    let awaits_response = entry.get("$await_response").is_some();
                    if awaits_response || entry.get("$await_interrupt").is_some() {
                        loop {
                            let Ok(incoming) = lines.recv() else { return 0 };
                            let method = incoming.get("method").and_then(Value::as_str);
                            if awaits_response && method.is_none() && incoming.get("id").is_some() {
                                decision = match incoming.pointer("/result/decision") {
                                    Some(Value::String(word)) => word.clone(),
                                    Some(other) => other.to_string(),
                                    None => incoming
                                        .get("result")
                                        .map(Value::to_string)
                                        .unwrap_or_default(),
                                };
                                break;
                            }
                            if !awaits_response && method == Some("turn/interrupt") {
                                let interrupt = incoming.get("id").cloned().unwrap_or(Value::Null);
                                answer(&mut out, &interrupt, json!({}));
                                interrupted = true;
                                break;
                            }
                            waiting.push_back(incoming);
                        }
                        continue;
                    }
                    let config_text = config.to_string();
                    let vars = [
                        ("thread_id", thread.as_str()),
                        ("turn_id", turn_id.as_str()),
                        ("user_text", text.as_str()),
                        ("model", model.as_str()),
                        ("effort", effort.as_str()),
                        ("approval", approval.as_str()),
                        ("decision", decision.as_str()),
                        ("mcp_servers", config_text.as_str()),
                        ("session_history", history.as_str()),
                    ];
                    let line = fill(entry, &vars);
                    if line.pointer("/params/item/type").and_then(Value::as_str)
                        == Some("agentMessage")
                        && line.get("method").and_then(Value::as_str) == Some("item/completed")
                        && let Some(chunk) =
                            line.pointer("/params/item/text").and_then(Value::as_str)
                    {
                        said.push_str(chunk);
                    }
                    write(&mut out, &line);
                }
                if extra("persist") == Some(&Value::Bool(true)) {
                    super::sessions::append("codex", &thread, &cwd, &text, &said);
                }
                let status = if interrupted {
                    "interrupted"
                } else {
                    "completed"
                };
                write(
                    &mut out,
                    &json!({"method": "turn/completed", "params": {"threadId": thread, "turn": {"id": turn_id, "items": [], "status": status, "error": null}}}),
                );
            }
            _ => {}
        }
    }
}
