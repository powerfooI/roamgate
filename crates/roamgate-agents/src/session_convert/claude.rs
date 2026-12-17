//! Claude Code's sessions: `<projects>/<cwd's name>/<id>.jsonl`, one
//! record per line, each message linked to the one before it
//! (`parentUuid`); `claude --resume <id>` (Roamgate's headless start)
//! loads it in that directory.
//!
//! Verified with Claude Code 2.1.346 (2026-12-12): a session written
//! from scratch resumes, and the model answers from its user text, its
//! images (base64), and tool calls under names Claude Code does not have
//! (`run_command`, `Bash` with an OpenAI-style id), with their results.
//! Thinking is never written: its blocks are signed for the model that
//! wrote them, and the API refuses another's.

use serde_json::{Value, json};

use super::{SessionWriter, Transcript, Turn, WriteContext, derived_uuid, iso, turn_ms};

pub struct ClaudeWriter;

/// The version the written records name.
const VERSION: &str = "2.1.346";

impl SessionWriter for ClaudeWriter {
    fn agent(&self) -> &'static str {
        "claude"
    }

    fn new_session_id(&self, _now_ms: i64) -> String {
        roamgate_base::paths::random_uuid()
    }

    fn relative_path(&self, ctx: &WriteContext) -> String {
        format!(
            "{}/{}.jsonl",
            crate::registry::claude_project_dir_name(&ctx.cwd),
            ctx.session_id
        )
    }

    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String> {
        Ok(records(transcript, ctx, None, &ctx.session_id, "msg_roamgate", 0).into_bytes())
    }

    /// Its records after the last message of the chain (`parentUuid`),
    /// their ids of their own.
    fn append(
        &self,
        existing: &[u8],
        transcript: &Transcript,
        ctx: &WriteContext,
    ) -> Result<Vec<u8>, String> {
        let text = std::str::from_utf8(existing).map_err(|e| e.to_string())?;
        let chain: Vec<Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| {
                matches!(
                    record["type"].as_str(),
                    Some("user" | "assistant" | "system" | "attachment")
                ) && record["isSidechain"] != Value::Bool(true)
            })
            .collect();
        let parent = chain
            .iter()
            .rev()
            .find_map(|record| record["uuid"].as_str().map(str::to_owned));
        // What its window held at its last answer, as its usage says.
        let held = chain
            .iter()
            .rev()
            .map(|record| &record["message"]["usage"])
            .map(|usage| {
                [
                    "input_tokens",
                    "cache_creation_input_tokens",
                    "cache_read_input_tokens",
                    "output_tokens",
                ]
                .iter()
                .filter_map(|key| usage[*key].as_u64())
                .sum::<u64>() as usize
            })
            .find(|tokens| *tokens > 0)
            .unwrap_or(existing.len() / 4);
        let seed = format!("{}:{}", ctx.session_id, ctx.now_ms);
        let mut out = existing.to_vec();
        if !out.is_empty() && !out.ends_with(b"\n") {
            out.push(b'\n');
        }
        let prefix = format!("msg_roamgate_{}", ctx.now_ms);
        out.extend(records(transcript, ctx, parent, &seed, &prefix, held).into_bytes());
        Ok(out)
    }
}

/// `transcript`'s records, chained from `parent`, their ids made from
/// `seed` and their messages' from `message_prefix`. Each answer's usage
/// is about what the window holds by then (`held` tokens before the
/// first), as Claude Code's own records say: it compacts a session
/// that would not fit before its next request, from that.
fn records(
    transcript: &Transcript,
    ctx: &WriteContext,
    parent: Option<String>,
    seed: &str,
    message_prefix: &str,
    held: usize,
) -> String {
    let mut held = held * 4;
    let mut out = String::new();
    let mut parent = parent;
    let mut n = 0usize;
    let mut push = |kind: &str, message: Value, at: i64, out: &mut String| {
        let uuid = derived_uuid(seed, n);
        n += 1;
        let record = json!({
            "parentUuid": parent,
            "isSidechain": false,
            "userType": "external",
            "cwd": ctx.cwd,
            "sessionId": ctx.session_id,
            "version": VERSION,
            "type": kind,
            "uuid": uuid,
            "timestamp": iso(at),
            "message": message,
        });
        out.push_str(&record.to_string());
        out.push('\n');
        parent = Some(uuid);
    };
    for (index, turn) in transcript.turns.iter().enumerate() {
        let at = turn_ms(turn, ctx.now_ms);
        held += turn.weight();
        match turn {
            Turn::User { text, images, .. } => {
                let mut content = vec![json!({"type": "text", "text": text})];
                content.extend(images.iter().map(|image| {
                    json!({"type": "image", "source": {
                        "type": "base64",
                        "media_type": image.media_type,
                        "data": image.data,
                    }})
                }));
                push(
                    "user",
                    json!({"role": "user", "content": content}),
                    at,
                    &mut out,
                );
            }
            Turn::Assistant {
                text, calls, model, ..
            } => {
                let mut content = Vec::new();
                if !text.is_empty() {
                    content.push(json!({"type": "text", "text": text}));
                }
                content.extend(calls.iter().map(|call| {
                    json!({"type": "tool_use", "id": call.id, "name": call.name, "input": call.arguments})
                }));
                push(
                    "assistant",
                    json!({
                        "id": format!("{message_prefix}_{index}"),
                        "type": "message",
                        "role": "assistant",
                        "model": model.as_deref().unwrap_or("unknown"),
                        "content": content,
                        "stop_reason": if calls.is_empty() { "end_turn" } else { "tool_use" },
                        "stop_sequence": null,
                        "usage": {"input_tokens": held / 4, "output_tokens": 0},
                    }),
                    at,
                    &mut out,
                );
                if !calls.is_empty() {
                    let results: Vec<Value> = calls
                        .iter()
                        .map(|call| {
                            json!({
                                "type": "tool_result",
                                "tool_use_id": call.id,
                                "content": call.output,
                                "is_error": call.is_error,
                            })
                        })
                        .collect();
                    push(
                        "user",
                        json!({"role": "user", "content": results}),
                        at,
                        &mut out,
                    );
                }
            }
        }
    }
    out
}
