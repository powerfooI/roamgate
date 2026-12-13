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
    /// How much of a conversation goes in, in characters (what weighs
    /// more leaves out its oldest turns): well within the smallest
    /// context window the agent's models have.
    fn budget_chars(&self) -> usize;
    fn preserve_content(&self) -> bool {
        false
    }
    /// The session's file, relative to the agent's sessions root
    /// ([`local_root`], [`shell_root`]).
    fn relative_path(&self, ctx: &WriteContext) -> String;
    /// The session's file, holding `transcript` (normalized).
    fn encode(&self, transcript: &Transcript, ctx: &WriteContext) -> Result<Vec<u8>, String>;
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
    /// The oldest turns left out for the budget.
    pub left_out: Vec<Turn>,
}

/// `transcript` as a new session of `agent`'s, within its budget; None
/// when Roamgate has no writer for it.
pub fn convert(
    agent: &str,
    transcript: Transcript,
    ctx: &WriteContext,
) -> Option<Result<NativeSession, String>> {
    let writer = writer(agent)?;
    let transcript = if writer.preserve_content() {
        transcript.normalized_with_content_limits(false)
    } else {
        transcript.normalized()
    };
    let (kept, left_out) = transcript.fit(writer.budget_chars());
    Some(writer.encode(&kept, ctx).map(|bytes| NativeSession {
        agent: agent.to_owned(),
        session_id: ctx.session_id.clone(),
        relative_path: writer.relative_path(ctx),
        bytes,
        turns: kept.turns.len(),
        left_out,
    }))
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
