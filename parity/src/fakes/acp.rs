//! The ACP agent the AGY and maki fakes serve (`agy acp`, `maki acp`):
//! JSON-RPC on stdio. `initialize` answers, a `session/new` gets the
//! script's `session_id` (else the flavor's), a `session/resume` (where
//! the flavor has it) or `session/load` the id it asked for, and each
//! `session/prompt` the script's next turn of `turns` (then
//! `default_turn`, else a bare end of turn). A turn's entries are lines
//! written as they are, after `{{session_id}}`, `{{prompt_id}}` (the
//! prompt's request id), `{{user_text}}`, `{{mode}}` and `{{model}}` are
//! filled in; except `{"$await_response": true}` (waits for the answer to
//! a request the turn made, a permission's: the entries after it may name
//! `{{response_outcome}}`, the option it selected or `cancelled`),
//! `{"$await_cancel": true}` (waits for `session/cancel`) and
//! `{"$delay_ms": n}`. A turn that does not answer its prompt itself ends
//! with `{"stopReason": "end_turn"}` (or `"cancelled"` after a cancel).
//! `session/set_model` and `session/set_mode` answer `{}`;
//! `session/set_config_option` sets the model and answers the `model`
//! option; as maki's, it answers -32002 (`Resource not found`) for a
//! session it has not opened (one asked before `session/new` or
//! `session/load` is answered) and -32602 (`Invalid params`, the reason in
//! `data`) for a model that is not `provider/model`. With `modes` (a list of mode ids), a session starts in the
//! first, `session/new` and `session/resume` say so (`modes:
//! {currentModeId, availableModes}`), and a `session/set_mode` to one of
//! them changes it. The model is the script's `model` (else the
//! flavor's); a flavor with `config_options` says it as ACP's `model`
//! configuration option, offering it and the script's `models`, else as
//! `models: {currentModelId}`; `config_options: true` in the script makes
//! an AGY fake offer the option too, as AGY 1.x does. Only maki refuses a
//! model that is not `provider/model`. `{"$mcp_call": {"tool": name, "arguments":
//! {...}}}` starts the first of the `mcpServers` the session was given
//! (its command, args and env), calls the tool over MCP and lets the
//! entries after it name `{{mcp_result}}` (the result's text, or `error:
//! ...`); `{{mcp_servers}}` is the list it was given, as JSON. `replay`
//! (lines, after `{{session_id}}` is filled in): the conversation the
//! agent writes back when it opens an existing one: after its answer to
//! `session/resume`, before its answer to `session/load`.
//! `load_ms: n`: `session/load` takes n ms, as maki's of a long session
//! does; what comes meanwhile waits for it, but a
//! `session/set_config_option`, which maki answers while it loads, is
//! refused as not found.
//! `refuse_load: true`: `session/load` and `session/resume` answer that
//! the session is not found (an agent that cannot read a session).
//! `{{session_history}}`: the messages of the session it opened, read
//! from its file ([`super::sessions`]); with `persist: true`, each turn
//! (the prompt's text, the agent's message chunks) is appended to it.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};

use super::script::Script;

fn fill(value: &Value, vars: &[(&str, &str)]) -> Value {
    match value {
        Value::String(text) => {
            // A whole-string `{{prompt_id}}` keeps the id's JSON type.
            for (name, with) in vars {
                if text == &format!("{{{{{name}}}}}") {
                    return Value::String((*with).to_owned());
                }
            }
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
    write(out, &json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn prompt_text(message: &Value) -> String {
    message
        .pointer("/params/prompt")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// What one ACP agent does its own way.
pub struct Flavor {
    /// The agent whose session files it reads and keeps.
    pub agent: &'static str,
    /// The id a `session/new` gets without the script's `session_id`.
    pub session: &'static str,
    /// The model without the script's `model`.
    pub model: &'static str,
    /// The model is ACP's `model` configuration option (maki's).
    pub config_options: bool,
    /// It has `session/resume` (AGY's); else that is method not found.
    pub resume: bool,
}

/// Serves ACP on stdio as `flavor`'s agent does, the script's turns.
pub fn serve(script: &Script, flavor: &Flavor) -> i32 {
    let turns: Vec<Value> = script
        .extra
        .get("turns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let default_turn = script.extra.get("default_turn").cloned();
    let fresh = script
        .extra
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or(flavor.session)
        .to_owned();
    let model = script
        .extra
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or(flavor.model)
        .to_owned();
    let modes: Vec<String> = script
        .extra
        .get("modes")
        .and_then(Value::as_array)
        .map(|modes| {
            modes
                .iter()
                .filter_map(|mode| mode.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let replay: Vec<Value> = script
        .extra
        .get("replay")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut mode = modes.first().cloned().unwrap_or_default();
    let models: Vec<String> = script
        .extra
        .get("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|model| model.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mut model = model;
    let model_option = |current: &str, active: &str| {
        let mut offered = models.clone();
        if !offered.iter().any(|each| each == current) {
            offered.insert(0, current.to_owned());
        }
        let mut rows = json!([{
            "id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": current,
            "options": offered.iter().map(|id| json!({"value": id, "name": id})).collect::<Vec<_>>(),
        }]);
        if !modes.is_empty() && flavor.agent == "kimi" {
            rows.as_array_mut().unwrap().push(json!({
                "id":"mode","type":"select","currentValue":active,
                "options":modes.iter().map(|id| json!({"value":id})).collect::<Vec<_>>(),
            }));
        }
        rows
    };
    // `config_options: true` in the script: an agent of a flavor without
    // them that offers its models as the option too (AGY 1.x does both).
    let config_options = script
        .extra
        .get("config_options")
        .and_then(Value::as_bool)
        .unwrap_or(flavor.config_options);
    let ready = |session: &str, mode: &str, model: &str| {
        let mut result = if config_options {
            json!({"sessionId": session, "configOptions": model_option(model,mode)})
        } else {
            json!({"sessionId": session, "models": {"currentModelId": model}})
        };
        if !modes.is_empty() {
            result["modes"] = json!({
                "currentModeId": mode,
                "availableModes": modes.iter().map(|id| json!({"id": id, "name": id})).collect::<Vec<_>>(),
            });
        }
        result
    };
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
    let mut session = fresh.clone();
    let mut opened = false;
    let mut waiting: VecDeque<Value> = VecDeque::new();
    let mut next = 0;
    let mut servers = Value::Array(Vec::new());
    let mut mcp_result = String::new();
    loop {
        let message = match waiting.pop_front() {
            Some(message) => message,
            None => match lines.recv() {
                Ok(message) => message,
                Err(_) => return 0,
            },
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match message.get("method").and_then(Value::as_str) {
            Some("initialize") => answer(
                &mut out,
                &id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => {
                servers = message
                    .pointer("/params/mcpServers")
                    .cloned()
                    .unwrap_or(Value::Null);
                session = fresh.clone();
                opened = true;
                mode = modes.first().cloned().unwrap_or_default();
                answer(&mut out, &id, ready(&session, &mode, &model));
            }
            Some("session/resume") if !flavor.resume => {
                write(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}),
                );
            }
            Some("session/resume" | "session/load")
                if script.extra.get("refuse_load") == Some(&Value::Bool(true)) =>
            {
                write(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002, "message": "Resource not found"}}),
                );
            }
            Some(method @ ("session/resume" | "session/load")) => {
                servers = message
                    .pointer("/params/mcpServers")
                    .cloned()
                    .unwrap_or(Value::Null);
                session = message
                    .pointer("/params/sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or(&fresh)
                    .to_owned();
                opened = true;
                mode = modes.first().cloned().unwrap_or_default();
                let load = method == "session/load";
                let load_ms = script.extra.get("load_ms").and_then(Value::as_u64);
                if let Some(load_ms) = load_ms.filter(|_| load) {
                    let deadline = std::time::Instant::now() + Duration::from_millis(load_ms);
                    while let Some(left) =
                        deadline.checked_duration_since(std::time::Instant::now())
                    {
                        let early = match lines.recv_timeout(left) {
                            Ok(early) => early,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        };
                        if early.get("method").and_then(Value::as_str)
                            == Some("session/set_config_option")
                        {
                            let early_id = early.get("id").cloned().unwrap_or(Value::Null);
                            write(
                                &mut out,
                                &json!({"jsonrpc": "2.0", "id": early_id, "error": {"code": -32002, "message": "Resource not found"}}),
                            );
                        } else {
                            waiting.push_back(early);
                        }
                    }
                }
                if !load {
                    answer(&mut out, &id, ready(&session, &mode, &model));
                }
                for entry in &replay {
                    write(&mut out, &fill(entry, &[("session_id", session.as_str())]));
                }
                if load {
                    answer(&mut out, &id, ready(&session, &mode, &model));
                }
            }
            Some("session/set_mode") => {
                let asked = message
                    .pointer("/params/modeId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if modes.iter().any(|each| each == asked) {
                    mode = asked.to_owned();
                }
                answer(&mut out, &id, json!({}));
            }
            Some("session/set_model") => answer(&mut out, &id, json!({})),
            Some("session/set_config_option")
                if !opened
                    || message.pointer("/params/sessionId").and_then(Value::as_str)
                        != Some(session.as_str()) =>
            {
                write(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002, "message": "Resource not found"}}),
                );
            }
            Some("session/set_config_option")
                if flavor.agent == "maki"
                    && message
                        .pointer("/params/value")
                        .and_then(Value::as_str)
                        .is_some_and(|asked| !asked.contains('/')) =>
            {
                write(
                    &mut out,
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "Invalid params", "data": "model must be in 'provider/model' format"}}),
                );
            }
            Some("session/set_config_option") => {
                if let Some(asked) = message.pointer("/params/value").and_then(Value::as_str) {
                    if flavor.agent == "kimi"
                        && message.pointer("/params/configId").and_then(Value::as_str)
                            == Some("mode")
                    {
                        mode = asked.to_owned();
                    } else {
                        model = asked.to_owned();
                    }
                }
                answer(
                    &mut out,
                    &id,
                    json!({"configOptions": model_option(&model,&mode)}),
                );
            }
            Some("session/prompt") => {
                let turn = match turns.get(next) {
                    Some(Value::Array(turn)) => turn.clone(),
                    _ => match &default_turn {
                        Some(Value::Array(turn)) => turn.clone(),
                        _ => Vec::new(),
                    },
                };
                next += 1;
                let prompt_id = match &id {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                let text = prompt_text(&message);
                let cwd = std::env::current_dir().unwrap_or_default();
                let history = super::sessions::history(flavor.agent, &session, &cwd);
                let mut said = String::new();
                let mut outcome = String::new();
                let mut cancelled = false;
                let mut answered = false;
                for entry in &turn {
                    if let Some(delay) = entry.get("$delay_ms").and_then(Value::as_u64) {
                        std::thread::sleep(Duration::from_millis(delay));
                        continue;
                    }
                    if let Some(call) = entry.get("$mcp_call") {
                        mcp_result = mcp_call(&servers, call);
                        continue;
                    }
                    let awaits_response = entry.get("$await_response").is_some();
                    if awaits_response || entry.get("$await_cancel").is_some() {
                        loop {
                            let Ok(incoming) = lines.recv() else { return 0 };
                            let method = incoming.get("method").and_then(Value::as_str);
                            let found = if awaits_response {
                                method.is_none() && incoming.get("id").is_some()
                            } else {
                                method == Some("session/cancel")
                            };
                            if found {
                                cancelled |= !awaits_response;
                                if awaits_response {
                                    let picked = incoming.pointer("/result/outcome");
                                    outcome = picked
                                        .and_then(|o| o.get("optionId"))
                                        .or_else(|| picked.and_then(|o| o.get("outcome")))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned();
                                }
                                break;
                            }
                            waiting.push_back(incoming);
                        }
                        continue;
                    }
                    let servers_text = servers.to_string();
                    let vars = [
                        ("session_id", session.as_str()),
                        ("prompt_id", prompt_id.as_str()),
                        ("user_text", text.as_str()),
                        ("response_outcome", outcome.as_str()),
                        ("mode", mode.as_str()),
                        ("model", model.as_str()),
                        ("mcp_result", mcp_result.as_str()),
                        ("mcp_servers", servers_text.as_str()),
                        ("session_history", history.as_str()),
                    ];
                    let line = fill(entry, &vars);
                    if line
                        .pointer("/params/update/sessionUpdate")
                        .and_then(Value::as_str)
                        == Some("agent_message_chunk")
                        && let Some(chunk) = line
                            .pointer("/params/update/content/text")
                            .and_then(Value::as_str)
                    {
                        said.push_str(chunk);
                    }
                    answered |= line.get("id").is_some_and(|line_id| *line_id == id)
                        && line.get("method").is_none();
                    write(&mut out, &line);
                }
                if script.extra.get("persist") == Some(&Value::Bool(true)) {
                    super::sessions::append(flavor.agent, &session, &cwd, &text, &said);
                }
                if !answered {
                    let reason = if cancelled { "cancelled" } else { "end_turn" };
                    answer(&mut out, &id, json!({"stopReason": reason}));
                }
            }
            _ => {}
        }
    }
}

/// Starts the first MCP server of `servers` and calls a tool on it: the
/// result's text, or `error: ...`.
fn mcp_call(servers: &Value, call: &Value) -> String {
    let Some(server) = servers.as_array().and_then(|servers| servers.first()) else {
        return "error: no MCP server".into();
    };
    let command = server.get("command").and_then(Value::as_str).unwrap_or("");
    let args: Vec<String> = server
        .get("args")
        .and_then(Value::as_array)
        .map(|args| {
            args.iter()
                .filter_map(|arg| arg.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mut child = std::process::Command::new(command);
    child.args(&args);
    for var in server
        .get("env")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let (Some(name), Some(value)) = (
            var.get("name").and_then(Value::as_str),
            var.get("value").and_then(Value::as_str),
        ) {
            child.env(name, value);
        }
    }
    let mut child = match child
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => return format!("error: {error}"),
    };
    let mut input = child.stdin.take().expect("piped");
    let mut output = std::io::BufReader::new(child.stdout.take().expect("piped"));
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                          "clientInfo": {"name": "fake-acp", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
               "params": {"name": call.get("tool").cloned().unwrap_or(Value::Null),
                          "arguments": call.get("arguments").cloned().unwrap_or(json!({}))}}),
    ];
    for request in &requests {
        let _ = writeln!(input, "{request}");
    }
    let _ = input.flush();
    let mut text = "error: no answer".to_owned();
    let mut line = String::new();
    while output.read_line(&mut line).map(|n| n > 0).unwrap_or(false) {
        if let Ok(answer) = serde_json::from_str::<Value>(&line)
            && answer.get("id") == Some(&json!(2))
        {
            let result = &answer["result"];
            let said = result["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            text = if result["isError"] == json!(true) {
                format!("error: {said}")
            } else {
                said
            };
            break;
        }
        line.clear();
    }
    drop(input);
    let _ = child.wait();
    text
}
