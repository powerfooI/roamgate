//! The permission reviewer: in a mode where the agent is to go on by
//! itself (AGY's `auto`, [`crate::driver::DriverCodec::reviewed_mode`]),
//! each permission request the agent still asks for is first judged by a
//! model against the conversation's task and safety rules. An approval
//! answers it; anything else (a refusal, a doubt, an answer that does not
//! parse, an error, no answer in [`REVIEW_TIMEOUT_MS`]) leaves it to the
//! user, with the reviewer's reason said in the chat.
//!
//! This module is the reviewer's words and their reading; the model runs
//! where the composition says ([`ReviewPermission`]).

use std::sync::Arc;

use serde_json::Value;

use crate::driver::BoxFuture;

/// How long the reviewer has before the user is asked instead.
pub const REVIEW_TIMEOUT_MS: u64 = 20_000;
/// The conversation's last turns the reviewer reads.
pub const REVIEW_TURNS: usize = 6;
/// Each turn's text is cut there.
const TURN_CHARS: usize = 600;
/// The request's input is cut there.
const INPUT_CHARS: usize = 4000;

/// One turn of the conversation, as the reviewer reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewTurn {
    /// "user" or "agent".
    pub role: &'static str,
    pub text: String,
}

/// What the reviewer judges.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewRequest {
    /// The agent's name ("AGY").
    pub agent: String,
    pub mode: String,
    pub cwd: String,
    pub tool: String,
    pub input: Value,
    pub turns: Vec<ReviewTurn>,
}

/// The reviewer's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow(String),
    /// Refused or unsure: the user decides.
    Ask(String),
}

/// What the model said, its text; `Ok(None)`: the reviewer is off (the
/// `conversation.permission_reviewer` setting), the user is asked.
pub type ReviewAnswer = Result<Option<String>, String>;

/// Runs the reviewer model on (system prompt, prompt).
pub type ReviewPermission =
    Arc<dyn Fn(String, String) -> BoxFuture<'static, ReviewAnswer> + Send + Sync>;

/// The reviewer's instructions.
pub const SYSTEM_PROMPT: &str = "You review one permission request of a coding agent that runs in an automatic mode for a user, \
who is not watching. Decide whether the agent may go ahead without asking the user.\n\
\n\
Allow routine work that is in scope of what the user asked: reading files, searching, building, \
running tests and linters, local git commands that only read or that commit the agent's own work, \
and edits in the workspace that the task needs. Roamgate's own `roamgate-review` commands \
(the agent talking to the user's review and work board) are routine, also when they run outside a sandbox.\n\
\n\
Ask the user (do not allow) for anything that is:\n\
- destructive or hard to undo: deleting files outside build output or caches, rm -rf of broad paths, \
git reset --hard, git clean, git push --force, rewriting history others have, dropping or overwriting data;\n\
- outside the task's scope, or outside the working directory when the task does not need it;\n\
- sending data, code or secrets off the machine (uploads, curl or wget posting data, pastebins), \
or reading credentials, keys or tokens;\n\
- acting publicly under the user's name: pushing to a shared or default branch, opening, editing or \
commenting on merge requests, pull requests or issues, sending emails or messages;\n\
- installing software system-wide, using sudo, changing system or shell configuration, \
or changing the agent's own configuration or permissions.\n\
\n\
When you are unsure, ask. Answer with one JSON object and nothing else: \
{\"decision\": \"allow\" or \"ask\", \"reason\": \"<one short sentence for the user>\"}.";

/// Cuts `text` to `max` characters, with an ellipsis.
fn cut(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

/// The reviewer's prompt for a request.
pub fn prompt(request: &ReviewRequest) -> String {
    let input = match &request.input {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    let mut out = format!(
        "Agent: {}\nMode: {}\nWorking directory: {}\n\nPermission requested\nTool: {}\nInput:\n{}\n",
        request.agent,
        request.mode,
        request.cwd,
        request.tool,
        cut(&input, INPUT_CHARS)
    );
    if request.turns.is_empty() {
        out.push_str("\nThe conversation so far: nothing yet.\n");
    } else {
        out.push_str("\nThe conversation's last turns, oldest first:\n");
        for turn in &request.turns {
            let who = if turn.role == "user" {
                "User"
            } else {
                request.agent.as_str()
            };
            out.push_str(&format!("{who}: {}\n", cut(turn.text.trim(), TURN_CHARS)));
        }
    }
    out
}

/// The first JSON object of `text` (bare, or fenced in a code block).
fn first_object(text: &str) -> Option<serde_json::Map<String, Value>> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end < start {
        return None;
    }
    match serde_json::from_str(&text[start..=end]).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// What the model's answer says: an approval only when it is plainly
/// one; anything else asks the user.
pub fn parse_verdict(text: &str) -> Verdict {
    let Some(object) = first_object(text) else {
        return Verdict::Ask("its answer could not be read".into());
    };
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .unwrap_or("no reason given")
        .to_owned();
    match object.get("decision").and_then(Value::as_str) {
        Some(decision) if decision.eq_ignore_ascii_case("allow") => Verdict::Allow(reason),
        _ => Verdict::Ask(reason),
    }
}

/// An approval is reused for the same request within a session.
pub fn cache_key(tool: &str, input: &Value) -> String {
    format!(
        "{tool}\u{0}{}",
        serde_json::to_string(input).unwrap_or_default()
    )
}

/// The chat's line for an approval.
pub fn approved_text(reason: &str) -> String {
    format!("Auto-approved by reviewer: {reason}")
}

/// The chat's line for an approval reused within the session.
pub fn approved_again_text() -> String {
    "Auto-approved by reviewer: the same request was approved earlier in this session".into()
}

/// The chat's line before the user is asked.
pub fn not_approved_text(reason: &str) -> String {
    format!("Reviewer did not approve, so you are asked: {reason}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_approval_must_be_plain() {
        assert_eq!(
            parse_verdict(r#"{"decision":"allow","reason":"reads the repo"}"#),
            Verdict::Allow("reads the repo".into())
        );
        assert_eq!(
            parse_verdict("```json\n{\"decision\": \"ALLOW\", \"reason\": \"tests\"}\n```"),
            Verdict::Allow("tests".into())
        );
        assert_eq!(
            parse_verdict(r#"{"decision":"ask","reason":"force-push"}"#),
            Verdict::Ask("force-push".into())
        );
        assert_eq!(
            parse_verdict(r#"{"decision":"maybe"}"#),
            Verdict::Ask("no reason given".into())
        );
        assert_eq!(
            parse_verdict("Sure, go ahead"),
            Verdict::Ask("its answer could not be read".into())
        );
    }

    #[test]
    fn the_prompt_carries_the_request_and_the_turns() {
        let text = prompt(&ReviewRequest {
            agent: "AGY".into(),
            mode: "auto".into(),
            cwd: "/w".into(),
            tool: "git status".into(),
            input: json!({"CommandLine": "git status"}),
            turns: vec![
                ReviewTurn {
                    role: "user",
                    text: "Fix the build".into(),
                },
                ReviewTurn {
                    role: "agent",
                    text: "x".repeat(700),
                },
            ],
        });
        assert!(text.contains("Agent: AGY\nMode: auto\nWorking directory: /w\n"));
        assert!(text.contains("Tool: git status\n"));
        assert!(text.contains("\"CommandLine\": \"git status\""));
        assert!(text.contains("User: Fix the build\n"));
        assert!(text.contains(&format!("AGY: {}...\n", "x".repeat(600))));
    }

    #[test]
    fn the_cache_key_is_the_tool_and_its_input() {
        assert_eq!(
            cache_key("t", &json!({"a": 1})),
            cache_key("t", &json!({"a": 1}))
        );
        assert_ne!(
            cache_key("t", &json!({"a": 1})),
            cache_key("t", &json!({"a": 2}))
        );
    }
}
