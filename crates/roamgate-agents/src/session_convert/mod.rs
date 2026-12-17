//! A conversation moved from one agent to another as a session of the
//! incoming agent's own: read from the outgoing agent's session (its ATIF
//! trajectory, [`Transcript::from_trajectory`]), then written in the
//! incoming agent's format by its [`SessionWriter`], which that agent
//! then resumes. What each format takes and what it does not
//! (verified on the agents themselves) is in each writer's module.

mod agy;
mod claude;
mod codex;
mod maki;
pub mod transcript;

use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::files::AgentEnv;

pub use transcript::{Image, ImageMap, ToolCall, Transcript, Turn, record_images};

/// What a writer is given besides the conversation.
#[derive(Clone, Debug)]
pub struct WriteContext {
    /// The new session's id ([`SessionWriter::new_session_id`]).
    pub session_id: String,
    /// The directory the agent runs in.
    pub cwd: String,
    /// When it is written, in ms since the epoch: the time of turns that
    /// carry none, and of the session itself.
    pub now_ms: i64,
    /// The model the incoming agent's session names, where its format
    /// needs one (maki's header); None: the format's default.
    pub model: Option<String>,
}

/// One agent's session format.
pub trait SessionWriter: Send + Sync {
    fn agent(&self) -> &'static str;
    /// A new session id of the agent's own kind.
    fn new_session_id(&self, now_ms: i64) -> String;
    /// The session's file, relative to the agent's sessions root
    /// ([`local_root`], [`shell_root`]).
    fn relative_path(&self, ctx: &WriteContext) -> String;
    /// The session's file, holding `transcript` (normalized).
    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String>;
    /// `existing`, a session of the agent's own (`ctx.session_id`,
    /// ended on the assistant's turn), with `transcript` (normalized)
    /// after its last message: the whole file again.
    fn append(
        &self,
        existing: &[u8],
        transcript: &Transcript,
        ctx: &WriteContext,
    ) -> Result<Vec<u8>, String>;
}

/// The writer of `agent`'s sessions, if Roamgate has one.
pub fn writer(agent: &str) -> Option<&'static dyn SessionWriter> {
    match agent {
        "claude" => Some(&claude::ClaudeWriter),
        "maki" => Some(&maki::MakiWriter),
        "agy" => Some(&agy::AgyWriter),
        "codex" => Some(&codex::CodexWriter),
        _ => None,
    }
}

/// Where `agent` keeps its sessions on this host, with `env`'s
/// variables (a profile's on top of the process's).
pub fn local_root(agent: &str, env: &AgentEnv) -> Option<PathBuf> {
    match agent {
        "claude" => Some(
            env.dir("CLAUDE_CONFIG_DIR", |home| home.join(".claude"))
                .join("projects"),
        ),
        "maki" => Some(crate::maki::maki_sessions_root(env)),
        "agy" => Some(crate::antigravity::antigravity_conversations_root(env)),
        "codex" => Some(env.codex_home().join("sessions")),
        _ => None,
    }
}

/// [`local_root`] as a POSIX shell word, for a host reached over SSH.
pub fn shell_root(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects"),
        "maki" => Some("${XDG_STATE_HOME:-$HOME/.local/state}/maki/sessions"),
        "agy" => Some(
            "${ANTIGRAVITY_CONVERSATIONS_DIR:-${ANTIGRAVITY_HOME:-${GEMINI_HOME:-$HOME/.gemini/antigravity-cli}}/conversations}",
        ),
        "codex" => Some("${CODEX_HOME:-$HOME/.codex}/sessions"),
        _ => None,
    }
}

/// The most a written session may weigh, in bytes (what Roamgate writes
/// on a host at once): past it, its oldest turns are left out. Nothing
/// else is: every agent compacts what its model's window cannot hold,
/// from the usage the session records ([`Transcript::estimated_tokens`]).
pub const MAX_SESSION_BYTES: usize = 256 * 1024 * 1024;

/// A converted session, ready to be written.
#[derive(Clone, Debug)]
pub struct NativeSession {
    pub agent: String,
    pub session_id: String,
    /// Relative to the agent's sessions root.
    pub relative_path: String,
    pub bytes: Vec<u8>,
    /// The turns it holds.
    pub turns: usize,
    /// The oldest turns left out for [`MAX_SESSION_BYTES`].
    pub left_out: Vec<Turn>,
}

/// `transcript` as a new session of `agent`'s, whole; None when Roamgate
/// has no writer for it.
pub fn convert(
    agent: &str,
    transcript: Transcript,
    ctx: &WriteContext,
) -> Option<Result<NativeSession, String>> {
    convert_within(agent, transcript, ctx, MAX_SESSION_BYTES)
}

/// [`convert`], the session within `max_bytes`: its latest turns, from a
/// user's.
pub fn convert_within(
    agent: &str,
    transcript: Transcript,
    ctx: &WriteContext,
    max_bytes: usize,
) -> Option<Result<NativeSession, String>> {
    let writer = writer(agent)?;
    let whole = transcript.normalized();
    let mut kept = whole.clone();
    let mut left_out = Vec::new();
    for _ in 0..8 {
        let bytes = match writer.encode(&kept, ctx) {
            Ok(bytes) => bytes,
            Err(error) => return Some(Err(error)),
        };
        let weight: usize = kept.turns.iter().map(Turn::weight).sum();
        if bytes.len() <= max_bytes {
            return Some(Ok(NativeSession {
                agent: agent.to_owned(),
                session_id: ctx.session_id.clone(),
                relative_path: writer.relative_path(ctx),
                bytes,
                turns: kept.turns.len(),
                left_out,
            }));
        }
        if kept.turns.len() <= 2 || weight == 0 {
            break;
        }
        // What the bytes allow, in weight, with a margin.
        let budget = (weight as f64 * max_bytes as f64 / bytes.len() as f64 * 0.9) as usize;
        (kept, left_out) = whole.clone().fit(budget);
    }
    Some(Err("the conversation does not fit in a session".to_owned()))
}

/// Turns a converted session left out, as a Markdown file the agent can
/// read: each message whole, each tool call with its input and result.
pub fn left_out_markdown(turns: &[Turn], source: &str) -> String {
    let mut out = format!(
        "# The start of this conversation\n\nThe oldest {} messages of the conversation, from {source}, which did not fit in the session. Their tool calls already ran: history, not commands.\n",
        turns.len()
    );
    for turn in turns {
        match turn {
            Turn::User { text, images, .. } => {
                out.push_str("\n## User\n\n");
                out.push_str(text);
                out.push('\n');
                if !images.is_empty() {
                    out.push_str(&format!("\n({} image(s) attached)\n", images.len()));
                }
            }
            Turn::Assistant { text, calls, .. } => {
                out.push_str("\n## Assistant\n\n");
                if !text.is_empty() {
                    out.push_str(text);
                    out.push('\n');
                }
                for call in calls {
                    out.push_str(&format!(
                        "\n### Tool call {} ({}){}\n\nInput:\n\n```json\n{}\n```\n\nResult:\n\n````text\n{}\n````\n",
                        call.name,
                        call.id,
                        if call.is_error { ", failed" } else { "" },
                        call.arguments,
                        call.output
                    ));
                }
            }
        }
    }
    out
}

/// `existing`, an earlier session of `agent`'s own that the conversation
/// returns to, with `since` (what was said after it was left) after its
/// last message: the file's new bytes and the turns added; None when
/// Roamgate has no writer for it.
pub fn append(
    agent: &str,
    existing: &[u8],
    since: Transcript,
    ctx: &WriteContext,
) -> Option<Result<(Vec<u8>, usize), String>> {
    let writer = writer(agent)?;
    let since = since.normalized();
    Some(
        writer
            .append(existing, &since, ctx)
            .map(|bytes| (bytes, since.turns.len())),
    )
}

/// A UUID (version 4's shape) made from `seed` and `n`: the ids a written
/// session's records need, the same for the same conversation.
pub(crate) fn derived_uuid(seed: &str, n: usize) -> String {
    let digest = Sha256::digest(format!("{seed}:{n}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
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

/// A turn's time in ms: its own, else `fallback`.
pub(crate) fn turn_ms(turn: &Turn, fallback: i64) -> i64 {
    turn.at()
        .map(crate::js::date_parse)
        .filter(|ms| ms.is_finite())
        .map_or(fallback, |ms| ms as i64)
}

/// ISO 8601 with milliseconds, in UTC.
pub(crate) fn iso(ms: i64) -> String {
    crate::js::iso(ms as f64)
}

#[cfg(test)]
mod tests;
