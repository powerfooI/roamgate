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

    /// About 100k tokens: half of the 200k window of Claude's models.
    fn budget_chars(&self) -> usize {
        400_000
    }

    fn relative_path(&self, ctx: &WriteContext) -> String {
        format!(
            "{}/{}.jsonl",
            crate::registry::claude_project_dir_name(&ctx.cwd),
            ctx.session_id
        )
    }

    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String> {
        let mut out = String::new();
        let mut parent: Option<String> = None;
        let mut n = 0usize;
        let mut push = |kind: &str, message: Value, at: i64, out: &mut String| {
            let uuid = derived_uuid(&ctx.session_id, n);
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
                            "id": format!("msg_roamgate_{index}"),
                            "type": "message",
                            "role": "assistant",
                            "model": model.as_deref().unwrap_or("unknown"),
                            "content": content,
                            "stop_reason": if calls.is_empty() { "end_turn" } else { "tool_use" },
                            "stop_sequence": null,
                            "usage": {"input_tokens": 0, "output_tokens": 0},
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
        Ok(out.into_bytes())
    }
}
