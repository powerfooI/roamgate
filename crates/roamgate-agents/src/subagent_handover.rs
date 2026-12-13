//! An agent's subagents as a switch to another agent hands them over: each
//! one read the way the subagent view reads it (its task, from the
//! parent's session, [`crate::handlers::AgentSessionHandlers::read_subagents`],
//! and its own transcript's ATIF trajectory), then written whole as a
//! readable file the incoming agent can open, with an index.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::js::{self, Obj, sv};
use crate::session_convert::{ImageMap, Transcript, Turn};

/// One subagent of the outgoing agent's, as the switch found it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SubagentSnapshot {
    /// The task's id (the call that started it, where there is one).
    pub id: String,
    /// The subagent's own id (its transcript's).
    pub agent_id: String,
    /// `agent` or `teammate`.
    pub kind: String,
    pub title: String,
    /// What the task view says besides its title (its type, model,
    /// reasoning effort).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The task's status as read (`running`, `completed`, `failed`...).
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// The task's own summary of its end (a report's head, an error).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Its transcript on the pane's host, as the agent wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// Its transcript's ATIF trajectory, whole (`steps`).
    #[serde(default)]
    pub trajectory: Value,
}

/// Where a subagent stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentState {
    Running,
    Finished,
    Failed,
}

impl SubagentState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Finished => "finished",
            Self::Failed => "failed",
        }
    }
}

/// The state a task's status says.
pub fn state_of(status: &str) -> SubagentState {
    match status {
        "running" => SubagentState::Running,
        // `lost`: no end notice a day on, it ended with its session.
        "failed" | "killed" | "error" | "cancelled" | "canceled" | "stopped" | "interrupted"
        | "lost" => SubagentState::Failed,
        _ => SubagentState::Finished,
    }
}

/// The argument keys that name a file a tool call read or wrote.
const PATH_KEYS: [&str; 5] = [
    "file_path",
    "path",
    "filePath",
    "notebook_path",
    "target_file",
];
/// The tools whose path argument is a file they changed.
fn writes(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "edit", "write", "patch", "replace", "create", "insert", "notebook",
    ]
    .iter()
    .any(|word| name.contains(word))
}

impl SubagentSnapshot {
    /// From a task of the subagent view (`agent_tasks.get`'s) and its
    /// transcript's trajectory, None when it is not a subagent.
    pub fn from_task(task: &Obj, source_path: Option<String>, trajectory: Value) -> Option<Self> {
        let kind = sv(task.get("kind"));
        if kind != "agent" && kind != "teammate" {
            return None;
        }
        let text = |key: &str| js::truthy(sv(task.get(key))).map(str::to_owned);
        Some(Self {
            id: sv(task.get("id")).to_owned(),
            agent_id: sv(task.get("agentId")).to_owned(),
            kind: kind.to_owned(),
            title: text("title").unwrap_or_else(|| "Subagent".into()),
            detail: text("detail"),
            status: text("status").unwrap_or_else(|| "running".into()),
            started_at: text("startedAt"),
            ended_at: text("endedAt"),
            summary: text("summary"),
            source_path,
            trajectory,
        })
    }

    pub fn state(&self) -> SubagentState {
        state_of(&self.status)
    }

    /// Its conversation, as a converted session reads it.
    pub fn transcript(&self) -> Transcript {
        Transcript::from_trajectory(&self.trajectory, &ImageMap::new())
    }

    /// What it was asked: its transcript's first user turn, whole.
    pub fn prompt(&self) -> Option<String> {
        self.transcript()
            .turns
            .into_iter()
            .find_map(|turn| match turn {
                Turn::User { text, .. } if !text.trim().is_empty() => Some(text),
                _ => None,
            })
    }

    /// The model it ran on: its transcript's, else none.
    pub fn model(&self) -> Option<String> {
        self.transcript()
            .turns
            .into_iter()
            .find_map(|turn| match turn {
                Turn::Assistant { model, .. } => model.filter(|m| !m.is_empty()),
                _ => None,
            })
    }

    /// What it said last: its report, once it finished.
    pub fn last_message(&self) -> Option<String> {
        self.transcript()
            .turns
            .into_iter()
            .rev()
            .find_map(|turn| match turn {
                Turn::Assistant { text, .. } if !text.trim().is_empty() => Some(text),
                _ => None,
            })
    }

    /// Its final report: its last message, else the task's summary.
    pub fn report(&self) -> Option<String> {
        self.last_message().or_else(|| self.summary.clone())
    }

    /// The files its tool calls changed (first those), then read, in the
    /// order it first named them.
    pub fn files_touched(&self) -> Vec<String> {
        let mut written: Vec<String> = Vec::new();
        let mut read: Vec<String> = Vec::new();
        for turn in self.transcript().turns {
            let Turn::Assistant { calls, .. } = turn else {
                continue;
            };
            for call in calls {
                let mut paths: Vec<String> = PATH_KEYS
                    .iter()
                    .filter_map(|key| call.arguments.get(*key).and_then(Value::as_str))
                    .filter(|path| !path.is_empty())
                    .map(str::to_owned)
                    .collect();
                // A patch names its files in its text.
                for value in call
                    .arguments
                    .as_object()
                    .into_iter()
                    .flat_map(|o| o.values())
                {
                    let Some(text) = value.as_str() else { continue };
                    for line in text.lines() {
                        for marker in ["*** Update File: ", "*** Add File: ", "*** Delete File: "] {
                            if let Some(path) = line.strip_prefix(marker) {
                                paths.push(path.trim().to_owned());
                            }
                        }
                    }
                }
                let list = if writes(&call.name) {
                    &mut written
                } else {
                    &mut read
                };
                for path in paths {
                    if !list.contains(&path) {
                        list.push(path);
                    }
                }
            }
        }
        read.retain(|path| !written.contains(path));
        written.extend(read);
        written
    }

    /// Its last `n` steps, one line each (what it said, the tools it
    /// called and how they ended), oldest first.
    pub fn last_steps(&self, n: usize) -> Vec<String> {
        let mut steps: Vec<String> = Vec::new();
        let mut prompt_seen = false;
        for turn in self.transcript().turns {
            match turn {
                Turn::User { text, .. } => {
                    if !prompt_seen {
                        // Its prompt is said apart.
                        prompt_seen = true;
                        continue;
                    }
                    steps.push(format!("Told: {}", one_line(&text, STEP_CHARS)));
                }
                Turn::Assistant { text, calls, .. } => {
                    if !text.trim().is_empty() {
                        steps.push(format!("Said: {}", one_line(&text, STEP_CHARS)));
                    }
                    for call in calls {
                        let outcome = if call.output.is_empty() {
                            "no result yet (cut off)".to_owned()
                        } else if call.is_error {
                            format!("failed: {}", one_line(&call.output, 120))
                        } else {
                            format!("gave: {}", one_line(&call.output, 120))
                        };
                        steps.push(format!(
                            "Ran {} {}; {outcome}",
                            call.name,
                            one_line(&call.arguments.to_string(), 160)
                        ));
                    }
                }
            }
        }
        let start = steps.len().saturating_sub(n);
        steps.split_off(start)
    }

    /// Its whole transcript as a readable Markdown file: every step of its
    /// trajectory, the messages, reasoning, tool calls' arguments and
    /// results in full.
    pub fn transcript_markdown(&self, parent_agent: &str) -> String {
        let mut out = format!("# Subagent: {}\n\n", self.title);
        let mut meta = vec![
            format!("- Task id: `{}`", self.id),
            format!("- Subagent id: `{}`", self.agent_id),
            format!("- Kind: {}", self.kind),
            format!(
                "- Status when the switch read it: {} ({})",
                self.state().as_str(),
                self.status
            ),
            format!("- Parent agent: {parent_agent}"),
        ];
        if let Some(detail) = &self.detail {
            meta.push(format!("- Detail: {detail}"));
        }
        if let Some(model) = self.model() {
            meta.push(format!("- Model: {model}"));
        }
        if let Some(at) = &self.started_at {
            meta.push(format!("- Started: {at}"));
        }
        if let Some(at) = &self.ended_at {
            meta.push(format!("- Ended: {at}"));
        }
        if let Some(path) = &self.source_path {
            meta.push(format!("- Original transcript: `{path}`"));
        }
        out.push_str(&meta.join("\n"));
        out.push_str("\n\n");
        if let Some(summary) = &self.summary {
            out.push_str("## Task summary\n\n");
            out.push_str(&fenced(summary, ""));
            out.push('\n');
        }
        out.push_str("## Transcript\n\n");
        let steps = self
            .trajectory
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if steps.is_empty() {
            out.push_str("(Its transcript could not be read; it has no steps.)\n");
        }
        for (index, step) in steps.iter().filter_map(Value::as_object).enumerate() {
            let source = sv(step.get("source"));
            let who = match source {
                "user" => "User (its prompt and what it was told)",
                "agent" => "Subagent",
                "system" => "Tool results",
                other => other,
            };
            let mut heading = format!("### {} {who}", index + 1);
            if let Some(at) = js::truthy(sv(step.get("timestamp"))) {
                heading.push_str(&format!(" ({at})"));
            }
            out.push_str(&heading);
            out.push_str("\n\n");
            let message = sv(step.get("message"));
            if !message.trim().is_empty() {
                out.push_str(&fenced(message, ""));
                out.push('\n');
            }
            if let Some(reasoning) = step
                .get("reasoning_content")
                .and_then(Value::as_str)
                .filter(|r| !r.trim().is_empty())
            {
                out.push_str("Reasoning:\n\n");
                out.push_str(&fenced(reasoning, ""));
                out.push('\n');
            }
            for call in step
                .get("tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
            {
                out.push_str(&format!(
                    "Tool call `{}` (id `{}`), arguments:\n\n",
                    sv(call.get("function_name")),
                    sv(call.get("tool_call_id"))
                ));
                let arguments = match call.get("arguments") {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => {
                        serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string())
                    }
                    None => "{}".into(),
                };
                out.push_str(&fenced(&arguments, "json"));
                out.push('\n');
            }
            for result in step
                .get("observation")
                .and_then(|o| o.get("results"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
            {
                let is_error = js::rec(result.get("extra"))
                    .is_some_and(|e| e.get("is_error") == Some(&Value::Bool(true)));
                out.push_str(&format!(
                    "Result of `{}`{}:\n\n",
                    sv(result.get("source_call_id")),
                    if is_error { " (error)" } else { "" }
                ));
                let content = match result.get("content") {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                out.push_str(&fenced(&content, ""));
                out.push('\n');
            }
        }
        out
    }
}

/// How much of one step its progress line keeps, in characters.
const STEP_CHARS: usize = 200;

/// `text` on one line, within `max` characters.
pub fn one_line(text: &str, max: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&single, max)
}

/// `text` within `max` characters, said when cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push_str("...");
    out
}

/// `text` in a code fence no line of it closes.
fn fenced(text: &str, lang: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((longest + 1).max(3));
    let body = text.strip_suffix('\n').unwrap_or(text);
    format!("{fence}{lang}\n{body}\n{fence}\n")
}

/// A file name part made of `[A-Za-z0-9_-]`, within `max` characters.
pub fn file_part(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.len() >= max {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "subagent".into()
    } else {
        out
    }
}

/// Where a switch's handover files go, relative to the incoming agent's
/// sessions root (next to the session the switch converts):
/// `roamgate-handover/<work session>/<handover>/`.
pub fn handover_dir(work_session_id: &str, handover: &str) -> String {
    format!(
        "roamgate-handover/{}/{}",
        file_part(work_session_id, 80),
        file_part(handover, 40)
    )
}

/// The `n`th subagent's transcript file in `dir`.
pub fn transcript_file(dir: &str, n: usize, subagent: &SubagentSnapshot) -> String {
    format!(
        "{dir}/{:02}-{}-{}.md",
        n + 1,
        file_part(&subagent.title, 40),
        file_part(&subagent.agent_id, 40)
    )
}

/// One subagent's line of the index.
pub struct IndexEntry<'a> {
    pub subagent: &'a SubagentSnapshot,
    /// Its transcript file as written, if it was.
    pub transcript: Option<&'a str>,
}

/// The index of a switch's handover: each subagent, its state and file.
pub fn index_markdown(from_agent: &str, to_agent: &str, entries: &[IndexEntry<'_>]) -> String {
    let mut out = format!(
        "# Subagents handed over from {from_agent} to {to_agent}\n\nEach subagent {from_agent} had in this conversation when the switch stopped it, with its full transcript.\n\n"
    );
    for (n, entry) in entries.iter().enumerate() {
        let subagent = entry.subagent;
        out.push_str(&format!(
            "## {}. {} ({})\n\n- Task id: `{}`\n- Subagent id: `{}`\n- Status: {} ({})\n",
            n + 1,
            subagent.title,
            subagent.kind,
            subagent.id,
            subagent.agent_id,
            subagent.state().as_str(),
            subagent.status,
        ));
        if let Some(detail) = &subagent.detail {
            out.push_str(&format!("- Detail: {detail}\n"));
        }
        match entry.transcript {
            Some(path) => out.push_str(&format!("- Transcript: `{path}`\n")),
            None => out.push_str("- Transcript: not written\n"),
        }
        if let Some(path) = &subagent.source_path {
            out.push_str(&format!("- Original transcript: `{path}`\n"));
        }
        if let Some(prompt) = subagent.prompt() {
            out.push_str(&format!("- Prompt: {}\n", one_line(&prompt, 300)));
        }
        out.push('\n');
    }
    out
}

/// How an agent starts subagents of its own, as it is told to use it;
/// None: it has no such mechanism.
pub fn subagent_mechanism(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("your Agent tool (one call per subagent, run_in_background: true)"),
        "codex" => Some("spawn_agent (one call per subagent)"),
        "maki" => Some("your task tool (one call per subagent, background: true)"),
        "agy" => Some("invoke_subagent (one call per subagent)"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(status: &str) -> SubagentSnapshot {
        let task = json!({
            "id": "toolu_1",
            "kind": "agent",
            "title": "Port the parser",
            "detail": "general-purpose",
            "agentId": "a1b2c3",
            "status": status,
        });
        let trajectory = json!({"steps": [
            {"source": "user", "message": "Port the parser to Rust", "timestamp": "2026-12-12T10:00:00.000Z"},
            {"source": "agent", "message": "Reading it first.", "reasoning_content": "Plan: read, then write.",
             "extra": {"model": "claude-opus"},
             "tool_calls": [{"tool_call_id": "c1", "function_name": "Read", "arguments": {"file_path": "/repo/parser.ts"}}]},
            {"source": "system", "observation": {"results": [{"source_call_id": "c1", "content": "export function parse() {```}"}]}},
            {"source": "agent", "message": "Writing it.",
             "tool_calls": [{"tool_call_id": "c2", "function_name": "Write", "arguments": {"file_path": "/repo/parser.rs", "content": "fn parse() {}"}}]},
        ]});
        SubagentSnapshot::from_task(
            task.as_object().unwrap(),
            Some("/s/agent-a1b2c3.jsonl".into()),
            trajectory,
        )
        .unwrap()
    }

    #[test]
    fn reads_prompt_model_files_and_steps() {
        let sub = snapshot("running");
        assert_eq!(sub.state(), SubagentState::Running);
        assert_eq!(sub.prompt().as_deref(), Some("Port the parser to Rust"));
        assert_eq!(sub.model().as_deref(), Some("claude-opus"));
        assert_eq!(
            sub.files_touched(),
            vec!["/repo/parser.rs", "/repo/parser.ts"]
        );
        let steps = sub.last_steps(10);
        assert!(steps[0].starts_with("Said: Reading it first."));
        assert!(steps.last().unwrap().contains("no result yet (cut off)"));
        assert_eq!(snapshot("completed").state(), SubagentState::Finished);
        assert_eq!(snapshot("killed").state(), SubagentState::Failed);
    }

    #[test]
    fn its_markdown_holds_every_step_whole() {
        let md = snapshot("running").transcript_markdown("Claude");
        assert!(md.starts_with("# Subagent: Port the parser\n"));
        assert!(md.contains("Port the parser to Rust"));
        assert!(md.contains("Plan: read, then write."));
        assert!(md.contains("\"file_path\": \"/repo/parser.rs\""));
        // A fence the content's own backticks do not close.
        assert!(md.contains("````\nexport function parse() {```}\n````"));
        assert!(md.contains("Original transcript: `/s/agent-a1b2c3.jsonl`"));
    }

    #[test]
    fn names_files_safely() {
        let sub = snapshot("running");
        assert_eq!(
            transcript_file("roamgate-handover/ws/h1", 0, &sub),
            "roamgate-handover/ws/h1/01-port-the-parser-a1b2c3.md"
        );
        assert_eq!(file_part("../../etc", 40), "etc");
        assert!(
            SubagentSnapshot::from_task(
                json!({"kind": "command"}).as_object().unwrap(),
                None,
                Value::Null
            )
            .is_none()
        );
    }
}
