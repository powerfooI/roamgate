//! maki's sessions: `<state>/maki/sessions/<id>.jsonl`, a `header` line
//! (format 3), a `msg` line per message (Anthropic's shape), and a
//! `meta` line; `session/load` over ACP opens it by id (no index to
//! update). Its ids are a UUIDv7's bytes in base58 (Bitcoin's alphabet),
//! which maki checks.
//!
//! Verified with maki 0.7.4 (2026-12-12): a session written from scratch
//! loads, and the model answers from its user text, a base64 image, and
//! tool calls under names maki does not have. maki repairs nothing on
//! load: every `tool_use` needs its `tool_result` (a string) in the next
//! message, roles alternate, and the history ends with the assistant
//! ([`Transcript::normalized`] makes it so). Thinking is never written
//! (maki's own importer drops it too).

use serde_json::{Value, json};

use super::{SessionWriter, Transcript, Turn, WriteContext, turn_ms};

pub struct MakiWriter;

const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// 16 bytes in base58, as maki writes its ids.
pub(crate) fn base58(bytes: [u8; 16]) -> String {
    let mut n = u128::from_be_bytes(bytes);
    let mut out = Vec::new();
    while n > 0 {
        out.push(BASE58[(n % 58) as usize]);
        n /= 58;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A UUIDv7 of `now_ms` and `random`.
pub(crate) fn uuid_v7(now_ms: i64, random: [u8; 10]) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[..6].copy_from_slice(&(now_ms as u64).to_be_bytes()[2..]);
    bytes[6..].copy_from_slice(&random);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes
}

impl SessionWriter for MakiWriter {
    fn agent(&self) -> &'static str {
        "maki"
    }

    fn new_session_id(&self, now_ms: i64) -> String {
        base58(uuid_v7(now_ms, rand::random()))
    }

    fn relative_path(&self, ctx: &WriteContext) -> String {
        format!("{}.jsonl", ctx.session_id)
    }

    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String> {
        let mut lines: Vec<Value> = vec![json!({
            "t": "header",
            "v": 3,
            "id": ctx.session_id,
            "model": ctx.model.as_deref().unwrap_or(""),
            "cwd": ctx.cwd,
            "created_at": ctx.now_ms / 1000,
        })];
        let (messages, title) = messages(transcript, ctx);
        lines.extend(messages);
        lines.push(json!({
            "t": "meta",
            "title": title,
            "token_usage": {
                "input_tokens": 0,
                "output_tokens": 0,
                "cache_creation_input_tokens": 0,
                "cache_read_input_tokens": 0,
            },
            "updated_at": ctx.now_ms / 1000,
            "mode": "build",
            "plan_path": null,
            "plan_written": false,
            "session_rules": [],
            "context_size": 0,
        }));
        let mut out = String::new();
        for line in lines {
            out.push_str(&line.to_string());
            out.push('\n');
        }
        Ok(out.into_bytes())
    }

    /// Its messages after the session's last one (before the lines
    /// that close it, its frame and meta).
    fn append(
        &self,
        existing: &[u8],
        transcript: &Transcript,
        ctx: &WriteContext,
    ) -> Result<Vec<u8>, String> {
        let text = std::str::from_utf8(existing).map_err(|e| e.to_string())?;
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let kind = |line: &str| {
            serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|value| value["t"].as_str().map(str::to_owned))
        };
        let at = match lines
            .iter()
            .rposition(|line| kind(line).as_deref() == Some("msg"))
        {
            Some(last) => last + 1,
            None => lines
                .iter()
                .position(|line| kind(line).as_deref() != Some("header"))
                .unwrap_or(lines.len()),
        };
        let (messages, _) = messages(transcript, ctx);
        let mut out = String::new();
        for line in &lines[..at] {
            out.push_str(line);
            out.push('\n');
        }
        for message in messages {
            out.push_str(&message.to_string());
            out.push('\n');
        }
        // maki sizes the window from its meta's measure when it has one:
        // without it, from the whole history, the messages added among it.
        for line in &lines[at..] {
            match serde_json::from_str::<Value>(line) {
                Ok(mut meta) if meta["t"] == "meta" && meta.get("context_size").is_some() => {
                    meta["context_size"] = json!(0);
                    out.push_str(&meta.to_string());
                }
                _ => out.push_str(line),
            }
            out.push('\n');
        }
        Ok(out.into_bytes())
    }
}

/// The conversation as maki's `msg` lines, and the title its first user
/// message gives.
fn messages(transcript: &Transcript, ctx: &WriteContext) -> (Vec<Value>, String) {
    let mut out: Vec<Value> = Vec::new();
    let mut title = String::new();
    for turn in &transcript.turns {
        let at = turn_ms(turn, ctx.now_ms);
        match turn {
            Turn::User { text, images, .. } => {
                if title.is_empty() {
                    title = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    title = crate::js::head16(&title, 80);
                }
                let mut content = vec![json!({"type": "text", "text": text})];
                content.extend(images.iter().map(|image| {
                    json!({"type": "image", "source": {
                        "type": "base64",
                        "media_type": image.media_type,
                        "data": image.data,
                    }})
                }));
                out.push(json!({"t": "msg", "d": {"role": "user", "content": content, "created_at": at}}));
            }
            Turn::Assistant { text, calls, .. } => {
                let mut content = Vec::new();
                if !text.is_empty() {
                    content.push(json!({"type": "text", "text": text}));
                }
                content.extend(calls.iter().map(|call| {
                    json!({"type": "tool_use", "id": call.id, "name": call.name, "input": call.arguments})
                }));
                out.push(json!({"t": "msg", "d": {"role": "assistant", "content": content, "created_at": at}}));
                if !calls.is_empty() {
                    let results: Vec<Value> = calls
                        .iter()
                        .map(|call| {
                            let mut result = json!({
                                "type": "tool_result",
                                "tool_use_id": call.id,
                                "content": call.output,
                            });
                            if call.is_error {
                                result["is_error"] = json!(true);
                            }
                            result
                        })
                        .collect();
                    out.push(json!({"t": "msg", "d": {"role": "user", "content": results, "created_at": at}}));
                }
            }
        }
    }
    (out, title)
}
