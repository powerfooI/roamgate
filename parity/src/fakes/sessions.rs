//! The native sessions the agent fakes read and keep, as the real agents
//! do, for the scenarios of a switch that converts a conversation: what a
//! fake resumed (`{{session_history}}`: each message of its session file,
//! in order, `role: text`, joined by ` | `) and, with the script's
//! `persist: true`, each turn appended to it (the prompt and the answer).
//!
//! - Claude: `${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/<cwd's
//!   name>/<id>.jsonl`, records linked by `parentUuid`;
//! - maki: `${XDG_STATE_HOME:-$HOME/.local/state}/maki/sessions/<id>.jsonl`,
//!   `msg` lines;
//! - AGY: `$HOME/.gemini/antigravity-cli/conversations/<id>.db`, the
//!   `steps` table's protobuf payloads (user 14, assistant 15, tool 132);
//! - Codex: `${CODEX_HOME:-$HOME/.codex}/sessions/**/rollout-*-<id>.jsonl`,
//!   its `response_item` lines.
//!
//! Read independently of the server's writers and readers: a scenario's
//! check that the conversation survived does not trust their code.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn var_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn project_name(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The session file of `agent`'s session `id`, run in `cwd`.
pub fn path(agent: &str, id: &str, cwd: &Path) -> Option<PathBuf> {
    match agent {
        "claude" => {
            // The directory's own, else the session's wherever it is (a
            // scenario's transcript written under a fixed name).
            let projects = var_dir("CLAUDE_CONFIG_DIR")
                .unwrap_or_else(|| home().join(".claude"))
                .join("projects");
            let own = projects.join(project_name(cwd)).join(format!("{id}.jsonl"));
            if own.exists() {
                return Some(own);
            }
            let found = std::fs::read_dir(&projects).ok().and_then(|dirs| {
                dirs.filter_map(Result::ok)
                    .map(|dir| dir.path().join(format!("{id}.jsonl")))
                    .find(|path| path.exists())
            });
            Some(found.unwrap_or(own))
        }
        "maki" => Some(
            var_dir("XDG_STATE_HOME")
                .unwrap_or_else(|| home().join(".local/state"))
                .join("maki/sessions")
                .join(format!("{id}.jsonl")),
        ),
        "agy" => Some(
            home()
                .join(".gemini/antigravity-cli/conversations")
                .join(format!("{id}.db")),
        ),
        "codex" => {
            let root = var_dir("CODEX_HOME")
                .unwrap_or_else(|| home().join(".codex"))
                .join("sessions");
            let suffix = format!("-{id}.jsonl");
            walkdir::WalkDir::new(&root)
                .into_iter()
                .filter_map(Result::ok)
                .map(|entry| entry.into_path())
                .find(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(&suffix))
                })
        }
        _ => None,
    }
}

fn blocks(content: Option<&Value>) -> Vec<String> {
    match content {
        Some(Value::String(text)) => vec![text.clone()],
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| match part.get("type").and_then(Value::as_str) {
                Some("text") => part.get("text").and_then(Value::as_str).map(str::to_owned),
                Some("tool_use") => Some(format!(
                    "call {}",
                    part.get("name").and_then(Value::as_str).unwrap_or("")
                )),
                Some("tool_result") => Some(format!(
                    "result {}",
                    match part.get("content") {
                        Some(Value::String(text)) => text.clone(),
                        Some(other) => other.to_string(),
                        None => String::new(),
                    }
                )),
                Some("image") => Some("image".to_owned()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A protobuf message's fields: (number, varint or bytes).
fn fields(mut buf: &[u8]) -> Vec<(u64, Result<u64, Vec<u8>>)> {
    fn varint(buf: &mut &[u8]) -> Option<u64> {
        let mut out = 0u64;
        let mut shift = 0;
        loop {
            let (&byte, rest) = buf.split_first()?;
            *buf = rest;
            out |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(out);
            }
            shift += 7;
        }
    }
    let mut out = Vec::new();
    while !buf.is_empty() {
        let Some(key) = varint(&mut buf) else { break };
        match key & 7 {
            0 => match varint(&mut buf) {
                Some(value) => out.push((key >> 3, Ok(value))),
                None => break,
            },
            2 => {
                let Some(len) = varint(&mut buf) else { break };
                let len = len as usize;
                if len > buf.len() {
                    break;
                }
                out.push((key >> 3, Err(buf[..len].to_vec())));
                buf = &buf[len..];
            }
            1 => buf = buf.get(8..).unwrap_or_default(),
            5 => buf = buf.get(4..).unwrap_or_default(),
            _ => break,
        }
    }
    out
}

fn field(buf: &[u8], number: u64) -> Option<Vec<u8>> {
    fields(buf).into_iter().find_map(|(n, value)| match value {
        Err(bytes) if n == number => Some(bytes),
        _ => None,
    })
}

fn text(bytes: Option<Vec<u8>>) -> String {
    bytes
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// Each message of the session, in order: `role: text`.
pub fn messages(agent: &str, id: &str, cwd: &Path) -> Vec<String> {
    let Some(path) = path(agent, id, cwd) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match agent {
        "claude" | "maki" => {
            let Ok(text) = std::fs::read_to_string(&path) else {
                return out;
            };
            for line in text.lines() {
                let Ok(record) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let message = if agent == "maki" {
                    if record.get("t").and_then(Value::as_str) != Some("msg") {
                        continue;
                    }
                    record.get("d").cloned().unwrap_or(Value::Null)
                } else {
                    match record.get("type").and_then(Value::as_str) {
                        Some("user" | "assistant") => {
                            record.get("message").cloned().unwrap_or(Value::Null)
                        }
                        _ => continue,
                    }
                };
                let role = message.get("role").and_then(Value::as_str).unwrap_or("");
                for block in blocks(message.get("content")) {
                    out.push(format!("{role}: {block}"));
                }
            }
        }
        "codex" => {
            let Ok(text) = std::fs::read_to_string(&path) else {
                return out;
            };
            for line in text.lines() {
                let Ok(record) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                if record.get("type").and_then(Value::as_str) != Some("response_item") {
                    continue;
                }
                let item = &record["payload"];
                match item.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        let role = item.get("role").and_then(Value::as_str).unwrap_or("");
                        for part in item
                            .get("content")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            match part.get("type").and_then(Value::as_str) {
                                Some("input_text" | "output_text") => out.push(format!(
                                    "{role}: {}",
                                    part.get("text").and_then(Value::as_str).unwrap_or("")
                                )),
                                Some("input_image") => out.push(format!("{role}: image")),
                                _ => {}
                            }
                        }
                    }
                    Some("function_call") => out.push(format!(
                        "assistant: call {}",
                        item.get("name").and_then(Value::as_str).unwrap_or("")
                    )),
                    Some("function_call_output") => out.push(format!(
                        "user: result {}",
                        item.get("output").and_then(Value::as_str).unwrap_or("")
                    )),
                    _ => {}
                }
            }
        }
        "agy" => {
            let Ok(db) = rusqlite::Connection::open_with_flags(
                &path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            ) else {
                return out;
            };
            let Ok(mut statement) = db.prepare("SELECT step_payload FROM steps ORDER BY idx")
            else {
                return out;
            };
            let payloads: Vec<Vec<u8>> = statement
                .query_map([], |row| row.get::<_, Vec<u8>>(0))
                .map(|rows| rows.filter_map(Result::ok).collect())
                .unwrap_or_default();
            for payload in payloads {
                let kind = fields(&payload)
                    .into_iter()
                    .find_map(|(n, v)| (n == 1).then_some(v.ok()).flatten());
                match kind {
                    Some(14) => {
                        let body = field(&payload, 19).unwrap_or_default();
                        out.push(format!("user: {}", text(field(&body, 2))));
                        if fields(&body).iter().any(|(n, _)| *n == 9) {
                            out.push("user: image".into());
                        }
                    }
                    Some(15) => {
                        let body = field(&payload, 20).unwrap_or_default();
                        let said = text(field(&body, 1));
                        if !said.is_empty() {
                            out.push(format!("assistant: {said}"));
                        }
                        for (n, call) in fields(&body) {
                            if let (7, Err(call)) = (n, call) {
                                out.push(format!("assistant: call {}", text(field(&call, 2))));
                            }
                        }
                    }
                    Some(132) => {
                        let body = field(&payload, 140).unwrap_or_default();
                        let result = field(&body, 2).unwrap_or_default();
                        out.push(format!("user: result {}", text(field(&result, 1))));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

/// [`messages`] as one line, for `{{session_history}}`.
pub fn history(agent: &str, id: &str, cwd: &Path) -> String {
    messages(agent, id, cwd).join(" | ")
}

fn varint(mut n: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn fb(number: u64, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    varint((number << 3) | 2, &mut out);
    varint(data.len() as u64, &mut out);
    out.extend_from_slice(data);
    out
}

fn fv(number: u64, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    varint(number << 3, &mut out);
    varint(value, &mut out);
    out
}

/// Appends a turn (the prompt, the answer) to the session, where it is
/// there to append to.
pub fn append(agent: &str, id: &str, cwd: &Path, prompt: &str, answer: &str) {
    let Some(path) = path(agent, id, cwd) else {
        return;
    };
    if !path.exists() {
        return;
    }
    match agent {
        "claude" => {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mut parent = text
                .lines()
                .rev()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find_map(|record| {
                    record
                        .get("uuid")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            let count = text.lines().count();
            let mut lines = String::new();
            for (n, (role, said)) in [("user", prompt), ("assistant", answer)]
                .into_iter()
                .enumerate()
            {
                let uuid = format!("fake-{}-{}", count, n);
                let message = if role == "user" {
                    json!({"role": "user", "content": said})
                } else {
                    json!({"role": "assistant", "id": format!("msg_fake_{count}"), "model": "fake", "content": [{"type": "text", "text": said}]})
                };
                lines.push_str(
                    &json!({"type": role, "uuid": uuid, "parentUuid": parent, "sessionId": id, "cwd": cwd, "timestamp": "2026-01-01T00:00:00.000Z", "message": message})
                        .to_string(),
                );
                lines.push('\n');
                parent = Some(uuid);
            }
            append_text(&path, &lines);
        }
        "codex" => {
            let item = |role: &str, kind: &str, text: &str| json!({"timestamp": "2026-01-01T00:00:00.000Z", "type": "response_item", "payload": {"type": "message", "role": role, "content": [{"type": kind, "text": text}]}});
            let lines = format!(
                "{}\n{}\n",
                item("user", "input_text", prompt),
                item("assistant", "output_text", answer)
            );
            append_text(&path, &lines);
        }
        "maki" => {
            let lines = format!(
                "{}\n{}\n",
                json!({"t": "msg", "d": {"role": "user", "content": [{"type": "text", "text": prompt}]}}),
                json!({"t": "msg", "d": {"role": "assistant", "content": [{"type": "text", "text": answer}]}}),
            );
            append_text(&path, &lines);
        }
        "agy" => {
            let Ok(db) = rusqlite::Connection::open(&path) else {
                return;
            };
            let next: i64 = db
                .query_row("SELECT COALESCE(MAX(idx) + 1, 0) FROM steps", [], |row| {
                    row.get(0)
                })
                .unwrap_or(0);
            for (n, (kind, body)) in [
                (
                    14u64,
                    fb(
                        19,
                        &[fb(2, prompt.as_bytes()), fb(3, &fb(1, prompt.as_bytes()))].concat(),
                    ),
                ),
                (
                    15u64,
                    fb(
                        20,
                        &[fb(1, answer.as_bytes()), fb(8, answer.as_bytes())].concat(),
                    ),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let metadata = [
                    fb(1, &fv(1, 1_767_225_600)),
                    fv(3, if kind == 14 { 4 } else { 2 }),
                ]
                .concat();
                let payload = [fv(1, kind), fv(4, 3), fb(5, &metadata), body].concat();
                let _ = db.execute(
                    "INSERT INTO steps (idx, step_type, status, metadata, step_payload) VALUES (?1, ?2, 3, ?3, ?4)",
                    rusqlite::params![next + n as i64, kind as i64, metadata, payload],
                );
            }
        }
        _ => {}
    }
}

fn append_text(path: &Path, text: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(path) {
        let _ = file.write_all(text.as_bytes());
    }
}
