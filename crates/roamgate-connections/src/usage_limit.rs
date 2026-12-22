//! The usage-limit module (shared/limitResume.ts): the `limit_resume`
//! settings, how a stop is read from Claude Code's records, and what the
//! browsers are told of each paused session. Held to
//! contract/vectors/limit-resume.json, as the TS side is.

use roamgate_base::log::{parse_iso_millis, slice_utf16};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The `limit_resume` settings (settings.json), defaults included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitResumeSettings {
    /// Sessions a usage limit stopped are sent `message` once it resets.
    pub enabled: bool,
    /// What a resumed session is sent, as if the user typed it.
    pub message: String,
    /// Seconds after the reset before it is sent.
    pub margin_seconds: i64,
    /// Sessions a Herdr restart or a reboot cut mid-turn are sent
    /// `message` once Roamgate sees them again.
    #[serde(default = "on")]
    pub after_restart: bool,
    /// What a session a restart cut mid-turn is sent.
    #[serde(default = "restart_message")]
    pub restart_message: String,
}

fn restart_message() -> String {
    DEFAULT_RESTART_RESUME_MESSAGE.into()
}

fn on() -> bool {
    true
}

pub use roamgate_base::settings::sections::{
    DEFAULT_LIMIT_RESUME_MARGIN_SECONDS, DEFAULT_LIMIT_RESUME_MESSAGE,
    DEFAULT_RESTART_RESUME_MESSAGE, MAX_LIMIT_RESUME_MARGIN_SECONDS,
    MAX_LIMIT_RESUME_MESSAGE_LENGTH, limit_kind_label, limit_resume_settings_error,
    normalize_limit_resume_settings,
};

impl Default for LimitResumeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            message: DEFAULT_LIMIT_RESUME_MESSAGE.into(),
            margin_seconds: DEFAULT_LIMIT_RESUME_MARGIN_SECONDS,
            after_restart: true,
            restart_message: DEFAULT_RESTART_RESUME_MESSAGE.into(),
        }
    }
}

/// The settings in effect: the stored ones over the defaults.
pub fn limit_resume_settings_of(stored: Option<&Map<String, Value>>) -> LimitResumeSettings {
    let mut settings = LimitResumeSettings::default();
    let Some(stored) = stored else {
        return settings;
    };
    if let Some(enabled) = stored.get("enabled").and_then(Value::as_bool) {
        settings.enabled = enabled;
    }
    if let Some(message) = stored.get("message").and_then(Value::as_str) {
        settings.message = message.into();
    }
    if let Some(margin) = stored.get("margin_seconds").and_then(Value::as_f64) {
        settings.margin_seconds = margin as i64;
    }
    if let Some(after_restart) = stored.get("after_restart").and_then(Value::as_bool) {
        settings.after_restart = after_restart;
    }
    if let Some(message) = stored.get("restart_message").and_then(Value::as_str) {
        settings.restart_message = message.into();
    }
    settings
}

/// A usage limit a session stopped on, from Claude Code's own fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLimitStop {
    /// When the limit resets (epoch ms).
    pub resets_at: i64,
    /// Claude Code's rateLimitType ("five_hour", "seven_day", ...).
    pub kind: String,
    /// When the session stopped (the record's time, epoch ms), if said.
    pub stopped_at: Option<i64>,
    /// The stop record's uuid, if it has one.
    pub uuid: Option<String>,
    /// What Claude Code showed.
    pub message: String,
}

/// Epoch ms from Claude Code's resetsAt (unix seconds).
fn reset_ms(value: Option<&Value>) -> Option<i64> {
    let value = value?.as_f64()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    Some(if value < 1e12 {
        (value * 1000.0) as i64
    } else {
        value as i64
    })
}

fn message_text(message: Option<&Value>) -> String {
    let content = message
        .and_then(Value::as_object)
        .and_then(|m| m.get("content"));
    match content {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| {
                part.as_object()
                    .and_then(|part| part.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
            })
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned(),
        _ => String::new(),
    }
}

/// The usage limit an assistant record stopped on, or None: read from the
/// structured fields Claude Code writes, in its transcript (camelCase) or
/// in stream-json (snake_case), never from the message's words.
pub fn usage_limit_stop_of(record: &Value) -> Option<UsageLimitStop> {
    let record = record.as_object()?;
    if record.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    if record.get("isApiErrorMessage") != Some(&Value::Bool(true))
        && record.get("is_api_error_message") != Some(&Value::Bool(true))
    {
        return None;
    }
    let api_error = record
        .get("apiError")
        .filter(|value| !value.is_null())
        .or_else(|| record.get("api_error"));
    if api_error.and_then(Value::as_str) != Some("usage_limit_reached")
        && record.get("error").and_then(Value::as_str) != Some("rate_limit")
    {
        return None;
    }
    // `??`: a present null falls through to the other spelling too.
    let params = record
        .get("apiErrorParams")
        .filter(|value| !value.is_null())
        .or_else(|| record.get("api_error_params"));
    let candidates = [
        params
            .and_then(Value::as_object)
            .and_then(|p| p.get("rate_limit_info")),
        record.get("quotaLimits"),
    ];
    for info in candidates.into_iter().flatten() {
        let Some(info) = info.as_object() else {
            continue;
        };
        if info.get("status").and_then(Value::as_str) != Some("rejected") {
            continue;
        }
        let Some(resets_at) = reset_ms(info.get("resetsAt")) else {
            continue;
        };
        let stopped_at = record
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_millis);
        let kind = info
            .get("rateLimitType")
            .and_then(Value::as_str)
            .filter(|kind| !kind.is_empty())
            .unwrap_or("usage")
            .to_owned();
        let message = message_text(record.get("message"));
        return Some(UsageLimitStop {
            resets_at,
            kind,
            stopped_at,
            uuid: record
                .get("uuid")
                .and_then(Value::as_str)
                .map(str::to_owned),
            message: slice_utf16(&message, 400).to_owned(),
        });
    }
    None
}

/// Whether a transcript record is a turn of the conversation rather than
/// Claude Code's bookkeeping, a subagent's record, a local command, or a
/// background task's notification (a task the same limit stopped reports
/// it after the stop without a turn going through; one that goes through
/// is answered by a turn).
pub(crate) fn is_conversation_turn(record: &Map<String, Value>) -> bool {
    let kind = record.get("type").and_then(Value::as_str);
    if kind != Some("user") && kind != Some("assistant") {
        return false;
    }
    if record.get("isMeta") == Some(&Value::Bool(true))
        || record.get("isSidechain") == Some(&Value::Bool(true))
    {
        return false;
    }
    if kind == Some("user") {
        let content = record
            .get("message")
            .and_then(Value::as_object)
            .and_then(|message| message.get("content"));
        let text = match content {
            Some(Value::String(text)) => text.as_str(),
            Some(Value::Array(parts)) if parts.len() == 1 => parts[0]
                .as_object()
                .and_then(|part| part.get("text"))
                .and_then(Value::as_str)
                .unwrap_or(""),
            _ => "",
        };
        let text = text.trim_start();
        if text.starts_with("<local-command-")
            || text.starts_with("<command-name>")
            || text.starts_with("<task-notification>")
        {
            return false;
        }
        if record
            .get("origin")
            .and_then(Value::as_object)
            .and_then(|origin| origin.get("kind"))
            .and_then(Value::as_str)
            == Some("task-notification")
        {
            return false;
        }
    }
    true
}

/// The usage limit a session is paused by, from the end of its transcript
/// (Claude Code's JSONL, or Codex's rollout): its last turn is a
/// usage-limit stop.
pub fn usage_limit_stop(transcript_tail: &str) -> Option<UsageLimitStop> {
    let records: Vec<Map<String, Value>> = transcript_tail
        .split('\n')
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with('{') {
                return None;
            }
            match serde_json::from_str::<Value>(line) {
                Ok(Value::Object(record)) => Some(record),
                _ => None,
            }
        })
        .collect();
    for (at, record) in records.iter().enumerate().rev() {
        if is_codex_turn(record) {
            return codex_limit_stop(&records[..at], record);
        }
        if !is_conversation_turn(record) {
            continue;
        }
        return usage_limit_stop_of(&Value::Object(record.clone()));
    }
    None
}

/// `ms` as this machine's local time of day ("00:40"), for a notice.
pub fn local_clock(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|at| {
            at.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// The notice of a session a usage limit stopped that no account of the
/// chain can take: it waits for the limit's reset, said once.
pub fn chain_full_notice(resets_at: i64) -> String {
    format!(
        "Every account of the chain is full: not moved. It resumes at {} (the limit's reset).",
        local_clock(resets_at)
    )
}

/// A background agent (Claude Code's subagent or background task) that
/// ended on a usage limit, from its task notification in the parent's
/// transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitStoppedTask {
    /// The task's id (`a…`, what SendMessage takes).
    pub task_id: String,
    /// What it was doing, as its notification names it.
    pub description: String,
    /// The model the limited request was sent to, when said.
    pub model: Option<String>,
    /// The limit as Claude Code said it ("You've hit your 5-hour limit ·
    /// resets 12:40am (America/Santiago)").
    pub message: String,
    /// When the notification came (epoch ms), if said.
    pub at: Option<i64>,
}

impl LimitStoppedTask {
    /// What a note about it is kept as: once per task and per limit.
    pub fn key(&self) -> String {
        format!("{}|{}", self.task_id, self.message)
    }
}

/// The text between `open` and `close` in `text`.
fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(&text[start..end])
}

/// The background agents whose latest notification in `transcript_tail`
/// says they ended on a usage limit: Claude Code's structured
/// `origin.failure` of a session task (its details say `rate_limit`), not
/// the summary's words. A later notification of the same task without a
/// failure (it went on) takes it off.
pub fn limit_stopped_tasks(transcript_tail: &str) -> Vec<LimitStoppedTask> {
    let mut latest: Vec<(String, Option<LimitStoppedTask>)> = Vec::new();
    for line in transcript_tail.split('\n') {
        let line = line.trim();
        if !line.starts_with('{') || !line.contains("task-notification") {
            continue;
        }
        let Ok(Value::Object(record)) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let attachment = record.get("attachment").and_then(Value::as_object);
        let origin = record
            .get("origin")
            .or_else(|| attachment.and_then(|a| a.get("origin")))
            .and_then(Value::as_object);
        if origin.and_then(|o| o.get("kind")).and_then(Value::as_str) != Some("task-notification") {
            continue;
        }
        let text = attachment
            .and_then(|a| a.get("prompt"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| message_text(record.get("message")));
        let Some(task_id) = between(&text, "<task-id>", "</task-id>").map(str::trim) else {
            continue;
        };
        let failure = origin
            .and_then(|o| o.get("failure"))
            .and_then(Value::as_object);
        let details = failure
            .and_then(|f| f.get("details"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let stopped = failure.is_some() && details.contains("rate_limit");
        let task = stopped.then(|| {
            let summary = between(&text, "<summary>", "</summary>").unwrap_or("");
            LimitStoppedTask {
                task_id: task_id.to_owned(),
                description: between(summary, "Agent \"", "\"")
                    .unwrap_or(task_id)
                    .to_owned(),
                model: details
                    .split("model sent to the API: ")
                    .nth(1)
                    .map(|model| model.trim().trim_end_matches(')').to_owned())
                    .filter(|model| !model.is_empty()),
                message: failure
                    .and_then(|f| f.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                at: record
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_iso_millis),
            }
        });
        latest.retain(|(id, _)| id != task_id);
        latest.push((task_id.to_owned(), task));
    }
    latest.into_iter().filter_map(|(_, task)| task).collect()
}

/// The note that asks a session to resume its background agents a usage
/// limit stopped, now that the session itself goes on.
pub fn stopped_tasks_note(tasks: &[LimitStoppedTask]) -> String {
    let list = tasks
        .iter()
        .map(|task| match &task.model {
            Some(model) => format!(
                "- {} ({}, on {model}): {}",
                task.description, task.task_id, task.message
            ),
            None => format!(
                "- {} ({}): {}",
                task.description, task.task_id, task.message
            ),
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Roamgate: these background agents stopped on a usage limit, while this session can go on now:\n{list}\nResume each where it stopped (SendMessage to its id). One still on the model whose limit it hit fails again until that limit resets: start it again on this session's own model instead."
    )
}

/// A record of Codex's rollout that is a turn of the conversation: a turn
/// started or ended, or a message of the user or of the agent.
fn is_codex_turn(record: &Map<String, Value>) -> bool {
    let payload = record.get("payload").and_then(Value::as_object);
    let kind = payload
        .and_then(|payload| payload.get("type"))
        .and_then(Value::as_str);
    match record.get("type").and_then(Value::as_str) {
        Some("event_msg") => matches!(
            kind,
            Some(
                "task_started"
                    | "task_complete"
                    | "turn_aborted"
                    | "user_message"
                    | "agent_message"
            )
        ),
        Some("response_item") => {
            kind == Some("message")
                && matches!(
                    payload
                        .and_then(|payload| payload.get("role"))
                        .and_then(Value::as_str),
                    Some("user" | "assistant")
                )
        }
        _ => false,
    }
}

/// The usage limit a Codex turn ended on (`task_complete` with the error
/// `usage_limit_exceeded`), its reset from the rate limits Codex recorded
/// last before it: the window used the most.
fn codex_limit_stop(
    before: &[Map<String, Value>],
    record: &Map<String, Value>,
) -> Option<UsageLimitStop> {
    let payload = record.get("payload")?.as_object()?;
    if payload.get("type").and_then(Value::as_str) != Some("task_complete") {
        return None;
    }
    let error = payload.get("error")?.as_object()?;
    let info = match error.get("codex_error_info") {
        Some(Value::String(kind)) => kind.as_str(),
        Some(Value::Object(kind)) => kind.keys().next().map_or("", String::as_str),
        _ => "",
    };
    if info != "usage_limit_exceeded" {
        return None;
    }
    let limits = before.iter().rev().find_map(|earlier| {
        let payload = earlier.get("payload")?.as_object()?;
        (payload.get("type").and_then(Value::as_str) == Some("token_count"))
            .then(|| payload.get("rate_limits")?.as_object())
            .flatten()
            .filter(|limits| {
                ["primary", "secondary"]
                    .iter()
                    .any(|window| limits.get(*window).is_some_and(Value::is_object))
            })
    })?;
    let (window, _) = ["primary", "secondary"]
        .iter()
        .filter_map(|name| {
            let window = limits.get(*name)?.as_object()?;
            let used = window.get("used_percent")?.as_f64()?;
            Some((window, used))
        })
        .fold(
            None,
            |best: Option<(&Map<String, Value>, f64)>, (window, used)| match best {
                Some((_, most)) if most >= used => best,
                _ => Some((window, used)),
            },
        )?;
    let resets_at = reset_ms(window.get("resets_at"))?;
    let kind = match window.get("window_minutes").and_then(Value::as_f64) {
        Some(300.0) => "five_hour",
        Some(10080.0) => "seven_day",
        _ => "usage",
    };
    let message = error.get("message").and_then(Value::as_str).unwrap_or("");
    Some(UsageLimitStop {
        resets_at,
        kind: kind.to_owned(),
        stopped_at: record
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_millis),
        uuid: payload
            .get("turn_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        message: slice_utf16(message.trim(), 400).to_owned(),
    })
}

/// What becomes of a paused session (see shared/limitResume.ts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitPauseState {
    Scheduled,
    Off,
    Skipped,
    Missed,
    Resuming,
    Resumed,
    Failed,
}

/// A pane's owner: a terminal Claude, or conversation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneOwner {
    Terminal,
    Conversation,
}

impl PaneOwner {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Conversation => "conversation",
        }
    }
}

/// A session paused by a usage limit, as the browsers are told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitPause {
    pub connection_id: String,
    pub pane_id: String,
    pub session_id: String,
    pub owner: PaneOwner,
    pub kind: String,
    pub resets_at: i64,
    pub resume_at: Option<i64>,
    pub stopped_at: Option<i64>,
    pub state: LimitPauseState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub message: String,
}

/// The server's push of a connection's paused sessions.
pub const LIMIT_PAUSES_EVENT: &str = "roamgate.limit_pauses";

/// The well-formed pauses of `{pauses}` or a list.
pub fn parse_limit_pauses(value: &Value) -> Vec<Value> {
    let list = match value {
        Value::Object(object) => object.get("pauses"),
        other => Some(other),
    };
    let Some(Value::Array(list)) = list else {
        return Vec::new();
    };
    list.iter()
        .filter(|pause| {
            pause.as_object().is_some_and(|pause| {
                ["connection_id", "pane_id", "session_id", "state"]
                    .iter()
                    .all(|key| pause.get(*key).is_some_and(Value::is_string))
                    && pause.get("resets_at").is_some_and(Value::is_number)
            })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_protocol::vectors;

    fn arg(call: &vectors::Call, index: usize) -> Value {
        call.args.get(index).cloned().unwrap_or(Value::Null)
    }

    fn run(call: &vectors::Call) -> Value {
        match call.target().as_str() {
            "limitResume.usageLimitStop" => {
                let text = vectors::text(&arg(call, 0)).expect("a transcript");
                serde_json::to_value(usage_limit_stop(&text)).unwrap()
            }
            "limitResume.usageLimitStopOf" => {
                serde_json::to_value(usage_limit_stop_of(&arg(call, 0))).unwrap()
            }
            "limitResume.DEFAULT_LIMIT_RESUME" => {
                serde_json::to_value(LimitResumeSettings::default()).unwrap()
            }
            "limitResume.limitResumeSettingsOf" => {
                let stored = arg(call, 0);
                serde_json::to_value(limit_resume_settings_of(stored.as_object())).unwrap()
            }
            "limitResume.limitResumeSettingsError" => serde_json::to_value(
                limit_resume_settings_error(arg(call, 0).as_object().unwrap()),
            )
            .unwrap(),
            "limitResume.normalizeLimitResumeSettings" => {
                match normalize_limit_resume_settings(&arg(call, 0)) {
                    Some(kept) => Value::Object(kept),
                    None => serde_json::json!({"$undefined": true}),
                }
            }
            "limitResume.limitKindLabel" => {
                Value::String(limit_kind_label(arg(call, 0).as_str().unwrap()))
            }
            "limitResume.parseLimitPauses" => Value::Array(parse_limit_pauses(&arg(call, 0))),
            other => panic!("unknown function {other}"),
        }
    }

    /// Every case of contract/vectors/limit-resume.json.
    #[test]
    fn limit_resume_vectors() {
        let file = vectors::load("limit-resume");
        assert!(!file.cases.is_empty());
        for case in &file.cases {
            for call in &case.calls {
                let expected = call.result.clone().unwrap_or(Value::Null);
                assert_eq!(run(call), expected, "{}", case.title());
            }
        }
    }

    #[test]
    fn a_pause_says_its_fields_in_the_browsers_order() {
        let pause = LimitPause {
            connection_id: "local".into(),
            pane_id: "w1:p1".into(),
            session_id: "s".into(),
            owner: PaneOwner::Terminal,
            kind: "five_hour".into(),
            resets_at: 1,
            resume_at: None,
            stopped_at: Some(2),
            state: LimitPauseState::Resumed,
            resumed_at: Some(3),
            reason: None,
            message: "m".into(),
        };
        assert_eq!(
            serde_json::to_string(&pause).unwrap(),
            r#"{"connection_id":"local","pane_id":"w1:p1","session_id":"s","owner":"terminal","kind":"five_hour","resets_at":1,"resume_at":null,"stopped_at":2,"state":"resumed","resumed_at":3,"message":"m"}"#
        );
    }
}
