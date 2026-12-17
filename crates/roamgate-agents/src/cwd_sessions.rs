//! The sessions an agent kept for a working directory, newest first, each
//! with what it is about: what a chat's /resume picks from. Read with the
//! readers the history uses (the transcript's records, its trajectory and
//! messages, Claude's title), only a transcript's start and end.

use std::collections::HashSet;
use std::io;

use serde_json::Value;

use crate::antigravity::{
    antigravity_conversation_roots, antigravity_sessions_for_cwd_in,
    read_antigravity_session_records,
};
use crate::files::{AgentEnv, SessionFiles, session_name};
use crate::js::{self, Obj, sv};
use crate::maki::{maki_session_title, maki_sessions_for_cwd, maki_sessions_root};
use crate::messages::conversation_messages_from_trajectory;
use crate::session::SessionFile;
use crate::tail::parse_whole_lines;
use crate::title::parse_session_title;
use crate::trajectory::project_agent_trajectory;

/// How many sessions are listed at most.
pub const CWD_SESSIONS_LIMIT: usize = 60;
/// How much of a transcript's start is read for its first prompt.
const HEAD_BYTES: u64 = 256 * 1024;
/// How much of its end is read for the title Claude Code gave it last.
const TAIL_BYTES: u64 = 64 * 1024;
/// How long a first prompt is kept.
const PROMPT_CHARS: usize = 240;

/// One session of the list (`AgentChatSession`).
fn row(
    agent: &str,
    session_id: &str,
    file: &SessionFile,
    title: Option<String>,
    prompt: Option<String>,
) -> Value {
    Value::Object(obj! {
        "agent" => agent,
        "session_id" => session_id,
        "title" => title.map_or(Value::Null, Value::String),
        "prompt" => prompt.map_or(Value::Null, Value::String),
        "updated_at" => js::iso(file.mtime_ms),
        "size" => file.size.map_or(Value::Null, |size| Value::from(size.max(0.0) as u64)),
    })
}

/// The first thing the user asked, on one line.
fn first_prompt(agent: &str, file: &SessionFile, records: &[Obj]) -> Option<String> {
    let trajectory = project_agent_trajectory(agent, file, records);
    conversation_messages_from_trajectory(file, &trajectory)
        .iter()
        .filter(|message| sv(message.get("role")) == "user")
        .map(|message| js::collapse_space(sv(message.get("text")), " "))
        .map(|text| js::trim(&text).to_owned())
        .find(|text| !text.is_empty())
        .map(|text| js::head16(&text, PROMPT_CHARS))
}

async fn claude_row(files: &dyn SessionFiles, file: SessionFile) -> Option<Value> {
    let head = files.read_prefix(&file.path, HEAD_BYTES).await.ok()?;
    let (mut records, _) = parse_whole_lines(&head);
    let prompt = first_prompt("claude", &file, &records);
    if file.size.unwrap_or(0.0) > HEAD_BYTES as f64
        && let Ok(tail) = files.read_tail(&file.path, TAIL_BYTES).await
    {
        // The first line read is cut: it does not parse, and is left out.
        records.extend(parse_whole_lines(&tail).0);
    }
    let title = parse_session_title(&records);
    // A transcript nobody spoke in (a start that ended at once).
    if prompt.is_none() && title.is_none() {
        return None;
    }
    Some(row(
        "claude",
        &session_name(&file.path),
        &file,
        title,
        prompt,
    ))
}

async fn claude_sessions(
    files: &dyn SessionFiles,
    cwd: &str,
    limit: usize,
) -> io::Result<Vec<Value>> {
    let mut found = files.list_claude_sessions_for_cwd(cwd).await?;
    found.sort_by(|a, b| b.mtime_ms.total_cmp(&a.mtime_ms));
    // The same session in two folders (an account's and the user's): the
    // newest copy.
    let mut seen = HashSet::new();
    found.retain(|file| seen.insert(session_name(&file.path)));
    found.truncate(limit);
    let rows =
        futures_util::future::join_all(found.into_iter().map(|file| claude_row(files, file))).await;
    Ok(rows.into_iter().flatten().collect())
}

/// AGY keeps its sessions on this machine only.
async fn agy_sessions(env: &AgentEnv, cwd: &str, limit: usize) -> io::Result<Vec<Value>> {
    let (env, cwd) = (env.clone(), cwd.to_owned());
    tokio::task::spawn_blocking(move || {
        let mut found =
            antigravity_sessions_for_cwd_in(&cwd, &antigravity_conversation_roots(&env));
        found.sort_by(|a, b| b.file.mtime_ms.total_cmp(&a.file.mtime_ms));
        found.truncate(limit);
        found
            .into_iter()
            .filter_map(|each| {
                let records = read_antigravity_session_records(&each.file.path);
                let prompt = first_prompt("agy", &each.file, &records)?;
                Some(row(
                    "agy",
                    &each.session.session_id,
                    &each.file,
                    None,
                    Some(prompt),
                ))
            })
            .collect()
    })
    .await
    .map_err(io::Error::other)
}

/// maki keeps its sessions on this machine only.
async fn maki_sessions(env: &AgentEnv, cwd: &str, limit: usize) -> io::Result<Vec<Value>> {
    let (env, cwd) = (env.clone(), cwd.to_owned());
    tokio::task::spawn_blocking(move || {
        let mut found = maki_sessions_for_cwd(&cwd, &maki_sessions_root(&env));
        found.truncate(limit);
        found
            .into_iter()
            .filter_map(|each| {
                let text = std::fs::read_to_string(&each.file.path).ok()?;
                let records = crate::utils::parse_jsonl(&text);
                let prompt = first_prompt("maki", &each.file, &records)?;
                Some(row(
                    "maki",
                    &each.session_id,
                    &each.file,
                    maki_session_title(&records),
                    Some(prompt),
                ))
            })
            .collect()
    })
    .await
    .map_err(io::Error::other)
}

/// The sessions `agent` kept for `cwd` on the host `files` reads, newest
/// first: `{agent, session_id, title, prompt, updated_at, size}` each.
/// An agent with no such list gives none.
pub async fn list_cwd_sessions(
    agent: &str,
    cwd: &str,
    files: &dyn SessionFiles,
    env: &AgentEnv,
    limit: usize,
) -> io::Result<Vec<Value>> {
    if cwd.is_empty() {
        return Ok(Vec::new());
    }
    match agent {
        "claude" => claude_sessions(files, cwd, limit).await,
        "agy" if !files.remote() => agy_sessions(env, cwd, limit).await,
        "maki" if !files.remote() => maki_sessions(env, cwd, limit).await,
        _ => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::LocalSessionFiles;
    use crate::registry::claude_project_dir_name;

    fn line(value: Value) -> String {
        format!("{}\n", js::stringify(&value))
    }

    #[tokio::test]
    async fn claude_sessions_of_a_folder_are_listed_newest_first_with_their_title_and_prompt() {
        let home = tempfile::tempdir().unwrap();
        let cwd = "/work/app";
        let dir = home
            .path()
            .join(".claude/projects")
            .join(claude_project_dir_name(cwd));
        std::fs::create_dir_all(&dir).unwrap();
        let first = "11111111-2222-4333-8444-555555555555";
        let second = "22222222-2222-4333-8444-555555555555";
        let empty = "33333333-2222-4333-8444-555555555555";
        let user = |id: &str, text: &str| {
            line(serde_json::json!({
                "type": "user", "uuid": "u1", "sessionId": id, "cwd": cwd,
                "timestamp": "2026-01-01T00:00:00.000Z",
                "message": {"role": "user", "content": text},
            }))
        };
        std::fs::write(
            dir.join(format!("{first}.jsonl")),
            user(first, "Plan  the\nfeature"),
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("{second}.jsonl")),
            user(second, "Fix the bug")
                + &line(serde_json::json!({"type": "ai-title", "aiTitle": "Bug fix"})),
        )
        .unwrap();
        std::fs::write(dir.join(format!("{empty}.jsonl")), "").unwrap();
        std::fs::write(dir.join("notes.jsonl"), user(first, "not a session")).unwrap();
        let older = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(dir.join(format!("{first}.jsonl")))
            .unwrap()
            .set_modified(older)
            .unwrap();
        let env = AgentEnv {
            home: home.path().to_path_buf(),
            vars: Default::default(),
        };
        let files = LocalSessionFiles { env: env.clone() };
        let rows = list_cwd_sessions("claude", cwd, &files, &env, 10)
            .await
            .unwrap();
        let got: Vec<(&str, Option<&str>, Option<&str>)> = rows
            .iter()
            .map(|row| {
                (
                    sv(row.get("session_id")),
                    row.get("title").and_then(Value::as_str),
                    row.get("prompt").and_then(Value::as_str),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (second, Some("Bug fix"), Some("Fix the bug")),
                (first, None, Some("Plan the feature")),
            ]
        );
        assert!(
            list_cwd_sessions("claude", "/elsewhere", &files, &env, 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            list_cwd_sessions("codex", cwd, &files, &env, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }
}
