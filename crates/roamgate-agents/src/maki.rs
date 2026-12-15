//! maki's sessions: one append-only JSONL file each,
//! `<state>/maki/sessions/<id>.jsonl`, where `<state>` is
//! `$XDG_STATE_HOME` or `~/.local/state` (`~/.maki` on Windows). Its
//! records are `{"t": ...}`: a `header` first (`id`, `model`, `cwd`,
//! `created_at` in seconds), `msg` (one message in Anthropic's shape, no
//! id, no time), `out` (a tool call's display output), `sub_msg` (a
//! subagent's message) and `meta`, written again after every append (the
//! last one is the session's title, token usage and mode).
//! `sessions/cwd_latest.json` maps each directory to its latest session.
//!
//! Herdr reports a maki pane's agent and state from its screen, with no
//! session id, so a pane's session is its directory's newest one.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::files::AgentEnv;
use crate::js::{self, Obj, sv};
use crate::session::SessionFile;

/// maki's state directory: `$XDG_STATE_HOME/maki`, else
/// `~/.local/state/maki` (`~/.maki` on Windows, which has no state
/// directory).
pub fn maki_state_dir(env: &AgentEnv) -> PathBuf {
    let configured = env
        .var("XDG_STATE_HOME")
        .map(js::trim)
        .filter(|dir| Path::new(dir).is_absolute());
    match configured {
        Some(dir) => PathBuf::from(dir).join("maki"),
        None if cfg!(windows) => env.home.join(".maki"),
        None => env.home.join(".local").join("state").join("maki"),
    }
}

pub fn maki_sessions_root(env: &AgentEnv) -> PathBuf {
    maki_state_dir(env).join("sessions")
}

/// A maki session: its header's facts and its file.
#[derive(Debug, Clone)]
pub struct MakiSession {
    pub session_id: String,
    pub cwd: String,
    pub file: SessionFile,
}

/// A session's header (its first line), if it is one.
fn read_header(path: &Path) -> Option<Obj> {
    let file = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    let value = js::parse(line.trim_end())?;
    let header = value.as_object()?;
    (sv(header.get("t")) == "header").then(|| header.clone())
}

fn seconds_ms(value: Option<&Value>) -> Option<f64> {
    let seconds = value.and_then(Value::as_f64)?;
    (seconds.is_finite() && seconds > 0.0).then_some(seconds * 1000.0)
}

/// A session file, described from its header.
pub fn describe_maki_session_path(path: &Path) -> Option<MakiSession> {
    if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
        return None;
    }
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let header = read_header(path)?;
    let session_id = js::truthy(sv(header.get("id")))
        .map(str::to_owned)
        .or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })?;
    Some(MakiSession {
        session_id: session_id.clone(),
        cwd: sv(header.get("cwd")).to_owned(),
        file: SessionFile {
            path: path.to_string_lossy().into_owned(),
            mtime_ms: crate::paths::mtime_ms(&meta),
            size: Some(meta.len() as f64),
            session_id: Some(session_id),
            created_at_ms: seconds_ms(header.get("created_at")),
            model_name: js::truthy(sv(header.get("model"))).map(str::to_owned),
            ..Default::default()
        },
    })
}

fn safe_session_id(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['\\', '/', '\0'])
}

/// A session by its id.
pub fn find_maki_session_by_id(id: &str, root: &Path) -> Option<MakiSession> {
    if !safe_session_id(id) {
        return None;
    }
    describe_maki_session_path(&root.join(format!("{id}.jsonl")))
}

fn same_dir(a: &str, b: &str) -> bool {
    !a.is_empty() && crate::paths::resolve(a) == crate::paths::resolve(b)
}

/// Every session of a directory, newest first.
pub fn maki_sessions_for_cwd(cwd: &str, root: &Path) -> Vec<MakiSession> {
    if cwd.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<MakiSession> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| describe_maki_session_path(&entry.path()))
        .filter(|session| same_dir(&session.cwd, cwd))
        .collect();
    found.sort_by(|a, b| b.file.mtime_ms.total_cmp(&a.file.mtime_ms));
    found
}

/// The session `cwd_latest.json` names for a directory.
fn latest_for_cwd(cwd: &str, root: &Path) -> Option<MakiSession> {
    let text = std::fs::read_to_string(root.join("cwd_latest.json")).ok()?;
    let index = js::parse(&text)?;
    let index = index.as_object()?;
    let id = index.get(cwd).and_then(Value::as_str).or_else(|| {
        index
            .iter()
            .find(|(dir, _)| same_dir(dir, cwd))
            .and_then(|(_, id)| id.as_str())
    })?;
    find_maki_session_by_id(id, root).filter(|session| same_dir(&session.cwd, cwd))
}

/// A directory's session: the newest of the one `cwd_latest.json` names
/// and those whose header names the directory (a session not yet in the
/// index, or one resumed since).
pub fn find_maki_session_for_cwd(cwd: &str, root: &Path) -> Option<MakiSession> {
    if cwd.is_empty() {
        return None;
    }
    let latest = latest_for_cwd(cwd, root);
    let newest = maki_sessions_for_cwd(cwd, root).into_iter().next();
    match (latest, newest) {
        (Some(latest), Some(newest)) if newest.file.mtime_ms > latest.file.mtime_ms => Some(newest),
        (Some(latest), _) => Some(latest),
        (None, newest) => newest,
    }
}

/// A live session's lock (`maki acp`, maki 0.7) or log (the TUI, which
/// keeps it open to append), as `readlink` or `lsof -Fn` names it.
static SESSION_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[/\\]maki[/\\]sessions[/\\](?:locks[/\\]([A-Za-z0-9_-]+)|([A-Za-z0-9_-]+)\.jsonl)\s*$",
    )
    .unwrap()
});

/// The live session among a process's open files (the last one named:
/// its newest).
pub fn session_in_open_files(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .filter_map(|line| SESSION_FILE.captures(line))
        .find_map(|found| found.get(1).or_else(|| found.get(2)))
        .map(|found| found.as_str().to_owned())
}

/// The session one of these processes (a pane's foreground ones) holds
/// open on this machine: what tells two maki panes of one directory
/// apart, and a resumed session from the directory's newest.
pub fn live_maki_session(pids: &[u32]) -> Option<String> {
    pids.iter().find_map(|pid| {
        let listed = match std::fs::read_dir(format!("/proc/{pid}/fd")) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter_map(|entry| std::fs::read_link(entry.path()).ok())
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n"),
            Err(_) => std::process::Command::new("lsof")
                .args(["-p", &pid.to_string(), "-Fn"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                .unwrap_or_default(),
        };
        session_in_open_files(&listed)
    })
}

/// The transcript path of a maki subagent: its session's file with the
/// subagent's id after `#` (maki keeps a subagent's messages in its
/// parent's file, as `sub_msg` records).
pub fn subagent_path(session_path: &str, sub: &str) -> String {
    format!("{session_path}#{sub}")
}

/// A maki subagent's transcript path as its session's file and the
/// subagent's id; a plain path has none.
pub fn split_subagent_path(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('#') {
        Some((base, sub)) if base.ends_with(".jsonl") && !sub.is_empty() => (base, Some(sub)),
        _ => (path, None),
    }
}

/// When a record was written, in milliseconds: maki 0.7's messages say
/// (`d.created_at`), maki 0.4's do not.
pub fn record_created_ms(record: &Obj) -> Option<f64> {
    js::rec(record.get("d"))
        .and_then(|message| message.get("created_at"))
        .and_then(Value::as_f64)
        .filter(|at| at.is_finite() && *at > 0.0)
}

/// The text blocks of a message, joined.
fn message_text(message: &Obj) -> String {
    match message.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_object)
            .filter(|block| sv(block.get("type")) == "text")
            .map(|block| sv(block.get("text")))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What a background subagent's end says: its result, after the line
/// naming it ("Background task <id> (<title>) finished:").
pub fn observation_result(text: &str) -> String {
    match text.split_once("\n\n") {
        Some((head, rest)) if head.starts_with("Background task") => js::trim(rest).to_owned(),
        _ => js::trim(text).to_owned(),
    }
}

/// One `task` call of a session.
struct TaskCall {
    id: String,
    title: String,
    detail: Option<String>,
    background: bool,
    started_ms: f64,
}

fn iso_ms(ms: f64) -> Option<String> {
    (ms.is_finite() && ms > 0.0).then(|| js::iso(ms))
}

/// The subagents a maki session started (its `task` calls, alone or in a
/// `batch`), as Roamgate's agent tasks (`AgentTask`), newest first: each
/// with its transcript's id (`agentId`: the `sub_msg` stream maki records
/// for it, named in the meta's `subagents`, else the call's id), running
/// until its result (a foreground call's, or the observation maki writes
/// when a background one ends, `settles: {task, end}`).
pub fn parse_maki_session_tasks(records: &[Obj]) -> Vec<Value> {
    let times = record_times(records);
    let mut tasks: Vec<Obj> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut tasks_background: HashSet<usize> = HashSet::new();
    let subagents: Vec<(String, String)> = maki_last_meta_with(records, "subagents")
        .and_then(|meta| meta.get("subagents"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_object)
                .map(|sub| {
                    (
                        sv(sub.get("tool_use_id")).to_owned(),
                        sv(sub.get("name")).to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let streams: HashSet<&str> = records
        .iter()
        .filter(|record| sv(record.get("t")) == "sub_msg")
        .map(|record| sv(record.get("sub")))
        .collect();
    let mut used: HashSet<String> = HashSet::new();
    for (index, record) in records.iter().enumerate() {
        if sv(record.get("t")) != "msg" {
            continue;
        }
        let Some(message) = js::rec(record.get("d")) else {
            continue;
        };
        let at = times[index];
        let blocks: Vec<&Obj> = match message.get("content") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_object).collect(),
            _ => Vec::new(),
        };
        if sv(message.get("role")) == "assistant" {
            for block in blocks.iter().filter(|b| sv(b.get("type")) == "tool_use") {
                let id = sv(block.get("id"));
                let empty = Obj::new();
                let input = js::rec(block.get("input")).unwrap_or(&empty);
                let mut add = |id: String, input: &Obj| {
                    let title = js::truthy(js::trim(sv(input.get("description"))))
                        .unwrap_or("Subagent")
                        .to_owned();
                    let detail = [sv(input.get("subagent_type")), sv(input.get("model_tier"))]
                        .into_iter()
                        .filter(|word| !js::trim(word).is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let call = TaskCall {
                        id,
                        title,
                        detail: js::truthy(&detail).map(str::to_owned),
                        background: js::is_true(input.get("background")),
                        started_ms: at,
                    };
                    // Its transcript: named in the meta by the call's id,
                    // else (maki 0.4) by its title.
                    let agent_id = subagents
                        .iter()
                        .find(|(sub, _)| *sub == call.id)
                        .or_else(|| {
                            subagents
                                .iter()
                                .find(|(sub, name)| *name == call.title && !used.contains(sub))
                        })
                        .map(|(sub, _)| sub.clone())
                        .or_else(|| streams.contains(call.id.as_str()).then(|| call.id.clone()))
                        .unwrap_or_else(|| call.id.clone());
                    used.insert(agent_id.clone());
                    let task = obj! {
                        "id" => call.id.as_str(),
                        "kind" => "agent",
                        "title" => call.title.as_str(),
                        "detail" => call.detail.clone(),
                        "agentId" => agent_id,
                        "status" => "running",
                        "startedAt" => iso_ms(call.started_ms),
                    };
                    by_id.insert(call.id.clone(), tasks.len());
                    if call.background {
                        tasks_background.insert(tasks.len());
                    }
                    tasks.push(task);
                };
                match sv(block.get("name")) {
                    "task" if !id.is_empty() => add(id.to_owned(), input),
                    "batch" if !id.is_empty() => {
                        let inner = input.get("tool_calls").and_then(Value::as_array);
                        for (n, call) in inner.into_iter().flatten().enumerate() {
                            if let Some(call) = call.as_object()
                                && sv(call.get("tool")) == "task"
                            {
                                let args = js::rec(call.get("args")).unwrap_or(call);
                                add(format!("{id}-{n}"), args);
                            }
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        // A foreground call's result is the subagent's; a background one
        // says it started, its end comes as an observation.
        for result in blocks.iter().filter(|b| sv(b.get("type")) == "tool_result") {
            let call = sv(result.get("tool_use_id"));
            let matching: Vec<usize> = by_id
                .iter()
                .filter(|(id, _)| *id == call || id.starts_with(&format!("{call}-")))
                .map(|(_, index)| *index)
                .collect();
            let content = match result.get("content") {
                Some(Value::String(text)) => text.clone(),
                other => crate::utils::text_from_content(other),
            };
            for index in matching {
                let task = &mut tasks[index];
                if tasks_background.contains(&index)
                    || content.contains("Started in the background")
                {
                    continue;
                }
                let failed = js::is_true(result.get("is_error"));
                task.insert(
                    "status".into(),
                    (if failed { "failed" } else { "completed" }).into(),
                );
                if let Some(at) = iso_ms(at) {
                    task.insert("endedAt".into(), at.into());
                }
                if let Some(summary) = js::truthy(js::trim(&content)) {
                    task.insert("summary".into(), js::head16(summary, 2000).into());
                }
            }
        }
        if let Some(settles) = js::rec(message.get("settles")) {
            let call = sv(settles.get("task"));
            if let Some(&index) = by_id.get(call) {
                let task = &mut tasks[index];
                let status = match sv(settles.get("end")) {
                    "failed" | "error" => "failed",
                    "stopped" | "cancelled" | "canceled" | "killed" | "timeout" => "stopped",
                    _ => "completed",
                };
                task.insert("status".into(), status.into());
                if let Some(at) = iso_ms(at) {
                    task.insert("endedAt".into(), at.into());
                }
                let result = observation_result(&message_text(message));
                if let Some(summary) = js::truthy(&result) {
                    task.insert("summary".into(), js::head16(summary, 2000).into());
                }
            }
        }
    }
    tasks.reverse();
    tasks.into_iter().map(Value::Object).collect()
}

/// The records of a subagent's transcript in its session's: its
/// `sub_msg` stream as messages; maki not having recorded one (a
/// subagent `maki acp` ran), the task's prompt and result.
pub fn subagent_records(records: &[Obj], sub: &str) -> Vec<Obj> {
    let mut out: Vec<Obj> = records
        .iter()
        .filter(|record| sv(record.get("t")) == "header")
        .take(1)
        .cloned()
        .collect();
    let stream: Vec<Obj> = records
        .iter()
        .filter(|record| sv(record.get("t")) == "sub_msg" && sv(record.get("sub")) == sub)
        .map(|record| {
            let mut message = record.clone();
            message.insert("t".into(), "msg".into());
            message.shift_remove("sub");
            message
        })
        .collect();
    if !stream.is_empty() {
        out.extend(stream);
        return out;
    }
    let tasks = parse_maki_session_tasks(records);
    let Some(task) = tasks
        .iter()
        .filter_map(Value::as_object)
        .find(|task| sv(task.get("agentId")) == sub)
    else {
        return out;
    };
    let ms = |key: &str| {
        let at = js::date_parse(sv(task.get(key)));
        at.is_finite().then(|| Value::from(at))
    };
    let message = |role: &str, text: &str, at: Option<Value>| {
        let mut d = obj! {
            "role" => role,
            "content" => vec![Value::Object(obj! { "type" => "text", "text" => text })],
        };
        if let Some(at) = at {
            d.insert("created_at".into(), at);
        }
        obj! { "t" => "msg", "d" => d }
    };
    let call_id = sv(task.get("id"));
    let prompt = records
        .iter()
        .filter(|record| sv(record.get("t")) == "msg")
        .filter_map(|record| js::rec(record.get("d")))
        .filter(|d| sv(d.get("role")) == "assistant")
        .filter_map(|d| d.get("content").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_object)
        .find(|block| sv(block.get("type")) == "tool_use" && sv(block.get("id")) == call_id)
        .and_then(|call| js::rec(call.get("input")))
        .map(|input| sv(input.get("prompt")))
        .unwrap_or("");
    if !prompt.is_empty() {
        out.push(message("user", prompt, ms("startedAt")));
    }
    let summary = sv(task.get("summary"));
    if !summary.is_empty() {
        out.push(message("assistant", summary, ms("endedAt")));
    }
    out
}

/// The last meta naming `key` (maki writes some keys only when they are
/// not empty).
fn maki_last_meta_with<'a>(records: &'a [Obj], key: &str) -> Option<&'a Obj> {
    records
        .iter()
        .rev()
        .find(|record| sv(record.get("t")) == "meta" && record.get(key).is_some())
}

/// When each record was written, in milliseconds: its own time (maki 0.7),
/// else the next meta's `updated_at` (written after every append), else
/// the session's start; a millisecond apart, never going back.
pub fn record_times(records: &[Obj]) -> Vec<f64> {
    let created = records
        .iter()
        .find(|record| sv(record.get("t")) == "header")
        .and_then(|header| header.get("created_at"))
        .and_then(Value::as_f64)
        .map_or(f64::NAN, |seconds| seconds * 1000.0);
    record_times_from(records, created)
}

/// [`record_times`], from a start of the caller's.
pub fn record_times_from(records: &[Obj], created: f64) -> Vec<f64> {
    let mut next_meta: Option<f64> = None;
    let mut written: Vec<Option<f64>> = vec![None; records.len()];
    for (index, record) in records.iter().enumerate().rev() {
        if sv(record.get("t")) == "meta"
            && let Some(at) = record.get("updated_at").and_then(Value::as_f64)
            && at.is_finite()
            && at > 0.0
        {
            next_meta = Some(at * 1000.0);
        }
        written[index] = record_created_ms(record).or(next_meta);
    }
    // A record with its own time keeps it; one without takes the next
    // meta's, never before the record ahead of it (a millisecond on).
    let mut last = f64::NEG_INFINITY;
    records
        .iter()
        .zip(written)
        .map(|(record, at)| {
            if let Some(own) = record_created_ms(record) {
                last = own;
                return own;
            }
            let at = at.unwrap_or(created);
            let at = if at.is_finite() {
                at.max(last + 1.0)
            } else {
                at
            };
            if at.is_finite() && sv(record.get("t")) != "meta" {
                last = at;
            }
            at
        })
        .collect()
}

/// The last `meta` record of a session's records: its title, usage and
/// mode.
pub fn maki_last_meta(records: &[Obj]) -> Option<&Obj> {
    records
        .iter()
        .rev()
        .find(|record| sv(record.get("t")) == "meta")
}

/// The title maki gave a session (its last meta's).
pub fn maki_session_title(records: &[Obj]) -> Option<String> {
    let title =
        maki_last_meta(records).and_then(|meta| js::truthy(js::trim(sv(meta.get("title")))))?;
    let prefix = title.trim_end_matches('\u{2026}').trim_end_matches("...");
    let prompt = records
        .iter()
        .filter(|record| sv(record.get("t")) == "msg")
        .filter_map(|record| record.get("d").and_then(Value::as_object))
        .filter(|message| sv(message.get("role")) == "user")
        .map(|message| crate::utils::text_from_content(message.get("content")))
        .find(|text| !js::trim(text).is_empty());
    prompt
        .filter(|text| js::collapse_space(js::trim(text), " ").starts_with(prefix))
        .and_then(|text| maki_injected_title(&text))
        .or_else(|| maki_injected_title(title))
        .or_else(|| Some(title.to_owned()))
}

fn maki_injected_title(text: &str) -> Option<String> {
    static PASTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*<pasted_content[^>]*>\s*").unwrap());
    static WORK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"^\[Roamgate work item [0-9a-f]{8} "([^\n]+)" \([^\n]*\)\]"#).unwrap()
    });
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^  (\S[^\n]*)").unwrap());
    let text = PASTED.replace(js::trim(text), "");
    if let Some(item) = WORK.captures(&text) {
        return js::truthy(js::trim(&item[1])).map(str::to_owned);
    }
    if text.starts_with("[Roamgate chat comment]") {
        return Some(
            COMMENT
                .captures(&text)
                .map(|comment| js::head16(js::trim(&comment[1]), 80))
                .unwrap_or_else(|| "Chat comment".into()),
        );
    }
    let parsed = crate::shared::injected::parse_injected_message(&text)?;
    let notice = parsed.notices.first()?;
    let body = js::collapse_space(js::trim(&notice.body), " ");
    Some(if body.is_empty() {
        notice.label.clone()
    } else {
        js::head16(&body, 80)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn a_process_s_live_session_is_the_last_lock_or_log_it_holds() {
        let linux = "/dev/null\n/home/u/.local/state/maki/sessions/ChvOld.jsonl\n/home/u/.local/state/maki/sessions/locks/ChvNew\n";
        assert_eq!(session_in_open_files(linux).as_deref(), Some("ChvNew"));
        let mac = "p42\nn/Users/u/.local/state/maki/sessions/ChvMac.jsonl\n";
        assert_eq!(session_in_open_files(mac).as_deref(), Some("ChvMac"));
        assert_eq!(session_in_open_files("/tmp/x\n"), None);
        assert!(crate::utils::open_files_script(42).contains("/proc/42/fd"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_process_s_open_session_log_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = dir.path().join("maki").join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let _held = std::fs::File::create(sessions.join("ChvHeld.jsonl")).unwrap();
        assert_eq!(
            live_maki_session(&[std::process::id()]).as_deref(),
            Some("ChvHeld")
        );
    }

    fn env(home: &Path, state: Option<&Path>) -> AgentEnv {
        let mut vars = HashMap::new();
        if let Some(state) = state {
            vars.insert(
                "XDG_STATE_HOME".to_owned(),
                state.to_string_lossy().into_owned(),
            );
        }
        AgentEnv {
            home: home.to_path_buf(),
            vars,
        }
    }

    fn session(root: &Path, id: &str, cwd: &str, age_secs: u64) {
        std::fs::create_dir_all(root).unwrap();
        let path = root.join(format!("{id}.jsonl"));
        std::fs::write(
            &path,
            format!(
                "{{\"t\":\"header\",\"v\":2,\"id\":\"{id}\",\"model\":\"igalia/kimi-k3\",\"cwd\":\"{cwd}\",\"created_at\":1797009301}}\n"
            ),
        )
        .unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    #[test]
    fn the_state_directory_follows_xdg_state_home() {
        let home = Path::new("/home/u");
        if !cfg!(windows) {
            assert_eq!(
                maki_sessions_root(&env(home, None)),
                PathBuf::from("/home/u/.local/state/maki/sessions")
            );
        }
        // An absolute directory of this platform's.
        let state = Path::new(if cfg!(windows) { "C:\\state" } else { "/state" });
        assert_eq!(
            maki_sessions_root(&env(home, Some(state))),
            state.join("maki").join("sessions")
        );
        // A relative XDG directory is ignored, as XDG says.
        let relative = env(home, Some(Path::new("state")));
        assert_ne!(
            maki_sessions_root(&relative),
            PathBuf::from("state/maki/sessions")
        );
    }

    #[test]
    fn a_session_is_described_from_its_header() {
        let dir = tempfile::tempdir().unwrap();
        session(dir.path(), "ChvKEvuSHHGgTLWM5Ku7w", "/work", 0);
        let found = find_maki_session_by_id("ChvKEvuSHHGgTLWM5Ku7w", dir.path()).unwrap();
        assert_eq!(found.cwd, "/work");
        assert_eq!(found.file.created_at_ms, Some(1_797_009_301_000.0));
        assert_eq!(found.file.model_name.as_deref(), Some("igalia/kimi-k3"));
        assert!(find_maki_session_by_id("../x", dir.path()).is_none());
        assert!(find_maki_session_by_id("missing", dir.path()).is_none());
    }

    #[test]
    fn a_directory_s_session_is_the_newest_of_the_index_s_and_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        session(root, "old", "/work", 120);
        session(root, "indexed", "/work", 60);
        session(root, "elsewhere", "/other", 0);
        std::fs::write(
            root.join("cwd_latest.json"),
            r#"{"/work":"indexed","/other":"elsewhere"}"#,
        )
        .unwrap();
        assert_eq!(
            find_maki_session_for_cwd("/work", root).unwrap().session_id,
            "indexed"
        );
        // A session started since, not yet in the index.
        session(root, "fresh", "/work", 0);
        assert_eq!(
            find_maki_session_for_cwd("/work", root).unwrap().session_id,
            "fresh"
        );
        assert_eq!(
            maki_sessions_for_cwd("/work", root)
                .iter()
                .map(|s| s.session_id.as_str())
                .collect::<Vec<_>>(),
            ["fresh", "indexed", "old"]
        );
        assert!(find_maki_session_for_cwd("/none", root).is_none());
        assert!(find_maki_session_for_cwd("", root).is_none());
    }

    #[test]
    fn the_title_is_the_last_meta_s() {
        let records: Vec<Obj> = [
            r#"{"t":"meta","title":"First"}"#,
            r#"{"t":"msg","d":{"role":"user","content":[]}}"#,
            r#"{"t":"meta","title":"Second"}"#,
        ]
        .iter()
        .map(|line| js::parse(line).unwrap().as_object().unwrap().clone())
        .collect();
        assert_eq!(maki_session_title(&records).as_deref(), Some("Second"));
        assert_eq!(maki_session_title(&[]), None);
    }
}

#[cfg(test)]
mod subagent_tests {
    use super::*;
    use crate::session::SessionFile;
    use crate::trajectory::project_agent_trajectory;

    fn records(lines: &[Value]) -> Vec<Obj> {
        lines
            .iter()
            .filter_map(|line| line.as_object().cloned())
            .collect()
    }

    fn fixture() -> Vec<Obj> {
        records(&[
            serde_json::json!({"t":"header","v":3,"id":"s","model":"p/m","cwd":"/work","created_at":1797023500}),
            serde_json::json!({"t":"msg","d":{"role":"user","content":[{"type":"text","text":"Run a subagent"}],"created_at":1797023501823u64}}),
            serde_json::json!({"t":"msg","d":{"role":"assistant","content":[{"type":"tool_use","id":"call_1","name":"task","input":{"description":"List files","subagent_type":"research","prompt":"List /work","background":true}}],"created_at":1797023502000u64}}),
            serde_json::json!({"t":"msg","d":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call_1","content":"Started in the background"}],"receipts":["call_1"],"created_at":1797023502200u64}}),
            serde_json::json!({"t":"meta","title":"Run a subagent","token_usage":{"input_tokens":10,"output_tokens":1},"updated_at":1797023502,"subagents":[{"tool_use_id":"call_1","name":"List files","model":"p/m"}]}),
            serde_json::json!({"t":"sub_msg","sub":"call_1","d":{"role":"user","content":[{"type":"text","text":"List /work"}],"created_at":1797023502100u64}}),
            serde_json::json!({"t":"sub_msg","sub":"call_1","d":{"role":"assistant","content":[{"type":"text","text":"found README"}],"created_at":1797023503500u64}}),
            serde_json::json!({"t":"msg","d":{"role":"user","content":[{"type":"text","text":"Background task call_1 (List files) finished:\n\nfound README"}],"kind":"observation","settles":{"task":"call_1","end":"finished"},"display_text":"Background task finished: List files","created_at":1797023504000u64}}),
            serde_json::json!({"t":"msg","d":{"role":"user","content":[{"type":"text","text":"<context-update>\nYou are now running as p/next.\n</context-update>"}],"kind":"context_update","facts":{"model":"p/next"},"created_at":1797023505000u64}}),
            serde_json::json!({"t":"msg","d":{"role":"user","content":[{"type":"text","text":"Now what?"}],"created_at":1797023506000u64}}),
        ])
    }

    #[test]
    fn a_maki_subagent_s_result_and_context_update_are_not_the_user_s_words() {
        let records = fixture();
        let file = SessionFile {
            path: "/state/maki/sessions/s.jsonl".into(),
            mtime_ms: 1_797_023_506_000.0,
            ..Default::default()
        };
        let trajectory = project_agent_trajectory("maki", &file, &records);
        let entries = crate::history::history_entries_from_trajectory(&file, &trajectory);
        let user: Vec<&Value> = entries
            .iter()
            .filter(|entry| entry["role"] == "user" && entry.get("injected").is_none())
            .collect();
        assert_eq!(user.len(), 2);
        assert_eq!(user[0]["text"], "Run a subagent");
        assert_eq!(user[1]["text"], "Now what?");
        let notices: Vec<&Value> = entries
            .iter()
            .filter(|entry| entry.get("injected").is_some())
            .collect();
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0]["injected"]["kind"], "task");
        assert_eq!(notices[1]["injected"]["kind"], "context");
        assert_eq!(notices[1]["injected"]["label"], "Model: p/next");
    }

    #[test]
    fn a_maki_subagent_is_a_task_with_its_own_transcript_and_result() {
        let records = fixture();
        let tasks = parse_maki_session_tasks(&records);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0]["id"], "call_1");
        assert_eq!(tasks[0]["agentId"], "call_1");
        assert_eq!(tasks[0]["title"], "List files");
        assert_eq!(tasks[0]["status"], "completed");
        assert_eq!(tasks[0]["summary"], "found README");
        let sub = subagent_records(&records, "call_1");
        assert_eq!(sub.len(), 3);
        assert_eq!(sub[1]["d"]["content"][0]["text"], "List /work");
        assert_eq!(sub[2]["d"]["content"][0]["text"], "found README");
        assert_eq!(
            split_subagent_path(&subagent_path("/state/maki/sessions/s.jsonl", "call_1")),
            ("/state/maki/sessions/s.jsonl", Some("call_1"))
        );
        let running = &records[..7];
        assert_eq!(parse_maki_session_tasks(running)[0]["status"], "running");
    }

    #[test]
    fn maki_04_subagents_in_batch_are_found_from_the_meta_s_name() {
        let records = records(&[
            serde_json::json!({"t":"header","v":2,"id":"s","model":"p/m","cwd":"/work","created_at":1797023500}),
            serde_json::json!({"t":"msg","d":{"role":"assistant","content":[{"type":"tool_use","id":"batch_1","name":"batch","input":{"tool_calls":[{"tool":"task","description":"List files","prompt":"List /work","args":{"description":"List files","prompt":"List /work"}}]}}]}}),
            serde_json::json!({"t":"meta","title":"t","updated_at":1797023502,"subagents":[{"tool_use_id":"session-CdgPLv14uysDfRPU8KyGc","name":"List files","model":"p/m"}]}),
            serde_json::json!({"t":"sub_msg","sub":"session-CdgPLv14uysDfRPU8KyGc","d":{"role":"assistant","content":[{"type":"text","text":"Done"}]}}),
        ]);
        let tasks = parse_maki_session_tasks(&records);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0]["agentId"], "session-CdgPLv14uysDfRPU8KyGc");
        assert_eq!(tasks[0]["title"], "List files");
    }
}
