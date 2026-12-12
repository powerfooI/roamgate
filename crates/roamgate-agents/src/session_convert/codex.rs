//! Codex's sessions: rollout files,
//! `<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl`, a
//! `session_meta` line first, then the conversation as Responses API
//! items (`response_item`) and the events its UI reads (`event_msg`);
//! `codex resume <id>` and the app-server's `thread/resume` find it by
//! its name, with no database to fill (Codex adds its own row on resume).
//!
//! Verified with codex-cli 0.174.0 (2026-12-12): a rollout written from
//! scratch resumes, and the model answers from user text, an image (a
//! data URL), and `function_call`s under names Codex does not declare
//! (`Bash`, Claude-style ids) with their outputs. Reasoning is never
//! written: another model's `encrypted_content` makes every turn fail.
//! The `event_msg` lines make the thread listed and readable in Codex's
//! own UI.

use serde_json::{Value, json};

use super::{SessionWriter, Transcript, Turn, WriteContext, derived_uuid, iso, turn_ms};

pub struct CodexWriter;

const CLI_VERSION: &str = "0.174.0";

/// A UUIDv7 as Codex names its threads.
fn uuid_v7_text(now_ms: i64) -> String {
    let bytes = super::maki::uuid_v7(now_ms, rand::random());
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

impl SessionWriter for CodexWriter {
    fn agent(&self) -> &'static str {
        "codex"
    }

    fn new_session_id(&self, now_ms: i64) -> String {
        uuid_v7_text(now_ms)
    }

    /// About 150k tokens: well within GPT's windows.
    fn budget_chars(&self) -> usize {
        600_000
    }

    fn relative_path(&self, ctx: &WriteContext) -> String {
        let at = iso(ctx.now_ms);
        // 2026-12-12T10:00:00.000Z
        let (date, time) = at.split_once('T').unwrap_or((&at, "00:00:00"));
        let dir = date.replace('-', "/");
        let clock: String = time.chars().take(8).collect::<String>().replace(':', "-");
        format!("{dir}/rollout-{date}T{clock}-{}.jsonl", ctx.session_id)
    }

    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String> {
        let mut lines: Vec<Value> = Vec::new();
        let line = |at: i64, kind: &str, payload: Value| json!({"timestamp": iso(at), "type": kind, "payload": payload});
        lines.push(line(
            ctx.now_ms,
            "session_meta",
            json!({
                "id": ctx.session_id,
                "timestamp": iso(ctx.now_ms),
                "cwd": ctx.cwd,
                "originator": "roamgate",
                "cli_version": CLI_VERSION,
                "source": "cli",
                "model_provider": "openai",
            }),
        ));
        let mut turn_id: Option<String> = None;
        let mut last_answer: Option<String> = None;
        for (index, turn) in transcript.turns.iter().enumerate() {
            let at = turn_ms(turn, ctx.now_ms);
            match turn {
                Turn::User { text, images, .. } => {
                    if let Some(id) = turn_id.take() {
                        lines.push(line(
                            at,
                            "event_msg",
                            json!({"type": "task_complete", "turn_id": id, "last_agent_message": last_answer.take()}),
                        ));
                    }
                    let id = derived_uuid(&ctx.session_id, index);
                    lines.push(line(
                        at,
                        "event_msg",
                        json!({"type": "task_started", "turn_id": id}),
                    ));
                    turn_id = Some(id);
                    lines.push(line(
                        at,
                        "event_msg",
                        json!({"type": "user_message", "message": text, "local_images": [], "text_elements": []}),
                    ));
                    let mut content = vec![json!({"type": "input_text", "text": text})];
                    content.extend(images.iter().map(|image| {
                        json!({"type": "input_image", "image_url": format!("data:{};base64,{}", image.media_type, image.data)})
                    }));
                    lines.push(line(
                        at,
                        "response_item",
                        json!({"type": "message", "role": "user", "content": content}),
                    ));
                }
                Turn::Assistant { text, calls, .. } => {
                    if !text.is_empty() {
                        lines.push(line(
                            at,
                            "event_msg",
                            json!({"type": "agent_message", "message": text}),
                        ));
                        lines.push(line(
                            at,
                            "response_item",
                            json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}),
                        ));
                        last_answer = Some(text.clone());
                    }
                    for call in calls {
                        lines.push(line(
                            at,
                            "response_item",
                            json!({"type": "function_call", "name": call.name, "arguments": call.arguments.to_string(), "call_id": call.id}),
                        ));
                        lines.push(line(
                            at,
                            "response_item",
                            json!({"type": "function_call_output", "call_id": call.id, "output": call.output}),
                        ));
                    }
                }
            }
        }
        if let Some(id) = turn_id {
            lines.push(line(
                ctx.now_ms,
                "event_msg",
                json!({"type": "task_complete", "turn_id": id, "last_agent_message": last_answer}),
            ));
        }
        let mut out = String::new();
        for line in lines {
            out.push_str(&line.to_string());
            out.push('\n');
        }
        Ok(out.into_bytes())
    }
}
