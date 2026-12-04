//! Which sessions spent an account: each session's runs on an account
//! (roamgate_accounts::sessions) and the tokens its transcript records
//! during them (roamgate_agents::token_usage).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use roamgate_accounts::sessions::{RunPane, SessionRuns};
use roamgate_accounts::{AccountAgent, session_roots};
use roamgate_agents::files::{AgentEnv, LocalSessionFiles, SessionFiles};
use roamgate_agents::token_usage::{
    TokenUsage, TokenUsageReader, TokenUsageSummary, may_count_tokens,
};
use roamgate_base::log::parse_iso_millis;
use serde_json::{Map, Value, json};

use super::shared::{profile_account_id, profile_agent, profile_name};
use super::store::data_root_for;

/// Notes the account (if any) a session runs on with `profile` now.
pub fn record_session(home: &Path, session_id: &str, profile: &Value, now_ms: i64) {
    let runs = SessionRuns::new(&data_root_for(home));
    let on =
        profile_account_id(profile).map(|id| (profile_agent(profile), id, profile_name(profile)));
    let _ = runs.record(session_id, on, now_ms);
}

/// [`record_session`], with the pane it runs in (connection, pane).
pub fn record_session_in(
    home: &Path,
    session_id: &str,
    profile: &Value,
    pane: Option<(&str, &str)>,
    now_ms: i64,
) {
    let runs = SessionRuns::new(&data_root_for(home));
    let on =
        profile_account_id(profile).map(|id| (profile_agent(profile), id, profile_name(profile)));
    let pane = pane.map(|(connection_id, pane_id)| RunPane {
        connection_id: connection_id.to_owned(),
        pane_id: pane_id.to_owned(),
    });
    let _ = runs.record_in(session_id, on, pane, now_ms);
}

/// What a transcript says of its session, read a record at a time: its
/// working directory (the first record naming one), the first thing the
/// user asked and Claude's last summary.
#[derive(Clone, Debug, Default)]
struct Facts {
    summary: Option<String>,
    first_ask: Option<String>,
    cwd: Option<String>,
}

impl Facts {
    /// Whether a raw line can change what is known (a cheap test before it
    /// is parsed): until the directory and the first ask are known, any;
    /// after, only a summary.
    fn wants(&self, line: &str) -> bool {
        self.cwd.is_none() || self.first_ask.is_none() || line.contains("\"summary\"")
    }

    fn push(&mut self, record: &Map<String, Value>) {
        if self.cwd.is_none() {
            self.cwd = record
                .get("cwd")
                .or_else(|| record.get("payload").and_then(|payload| payload.get("cwd")))
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        match record.get("type").and_then(Value::as_str) {
            Some("summary") => {
                self.summary = record
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            Some("user") if self.first_ask.is_none() => {
                let content = record
                    .get("message")
                    .and_then(|message| message.get("content"));
                self.first_ask = match content {
                    Some(Value::String(text)) => Some(text.clone()),
                    Some(Value::Array(parts)) => parts
                        .iter()
                        .find_map(|part| part.get("text").and_then(Value::as_str))
                        .map(str::to_owned),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    /// The title (the summary, else the first ask, its first line, cut at
    /// 80 characters) and the working directory.
    fn finish(self) -> (Option<String>, Option<String>) {
        let title = self.summary.or(self.first_ask).map(|title| {
            let line = title.lines().next().unwrap_or("").trim().to_owned();
            if line.chars().count() > 80 {
                format!("{}...", line.chars().take(77).collect::<String>())
            } else {
                line
            }
        });
        (title.filter(|title| !title.is_empty()), self.cwd)
    }
}

/// What a transcript says of its session: a title (Claude's summary, else
/// the first thing the user asked) and its working directory.
pub fn transcript_facts(text: &str) -> (Option<String>, Option<String>) {
    Digest::of(text).facts
}

/// A transcript read once: its facts and the usage each record gives (with
/// its time, and whether it is a running total), so that any window's
/// tokens are counted without reading it again. One reader reads them in
/// order: a Muse run's provider is configured before its usage, so a
/// window sees it as a reader of that window alone would.
#[derive(Clone, Debug, Default)]
struct Digest {
    facts: (Option<String>, Option<String>),
    counted: Vec<(Option<i64>, TokenUsage, bool)>,
}

impl Digest {
    fn of(text: &str) -> Self {
        let mut facts = Facts::default();
        let mut reader = TokenUsageReader::default();
        let mut counted = Vec::new();
        for line in text.lines() {
            let counts = may_count_tokens(line);
            if !counts && !facts.wants(line) {
                continue;
            }
            let Ok(Value::Object(record)) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            facts.push(&record);
            if counts && let (Some(usage), running) = reader.read(&record) {
                counted.push((timestamp(&record), usage, running));
            }
        }
        Self {
            facts: facts.finish(),
            counted,
        }
    }

    /// The tokens recorded within `[from, to]`: the total up to `to` less
    /// the total before `from` (a per-message sum, or a running total,
    /// both read the same way). A record without a time counts as up to
    /// `to` and not before `from`.
    fn tokens_between(&self, from: i64, to: i64) -> Option<Value> {
        let mut upto = TokenUsageSummary::default();
        let mut before = TokenUsageSummary::default();
        for (at, usage, running) in &self.counted {
            if at.is_some_and(|at| at > to) {
                continue;
            }
            if at.is_some_and(|at| at < from) {
                before.push_usage(usage.clone(), *running);
            }
            upto.push_usage(usage.clone(), *running);
        }
        let total = upto.finish()?;
        let earlier = before.finish().unwrap_or_default();
        let spent = TokenUsage {
            input_tokens: minus(total.input_tokens, earlier.input_tokens),
            cached_input_tokens: minus(total.cached_input_tokens, earlier.cached_input_tokens),
            output_tokens: minus(total.output_tokens, earlier.output_tokens),
            reasoning_output_tokens: minus(
                total.reasoning_output_tokens,
                earlier.reasoning_output_tokens,
            ),
            prompt_tokens: None,
            total_tokens: None,
        };
        Some(spent.to_value())
    }
}

/// Transcripts already read, by path, while their size and modification
/// time stay the same: reopening the Usage view reads nothing again.
/// A digest with the size and modification time of the file it was read from.
type Known = (u64, SystemTime, Arc<Digest>);

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, Known>>> = LazyLock::new(Default::default);

/// The digest of the transcript at `path`, read only when it changed
/// (blocking: run it off the async workers).
fn digest_of(path: &Path) -> Option<Arc<Digest>> {
    let meta = std::fs::metadata(path).ok()?;
    let (size, modified) = (meta.len(), meta.modified().ok()?);
    if let Some((known_size, known_modified, digest)) =
        DIGESTS.lock().unwrap_or_else(|e| e.into_inner()).get(path)
        && (*known_size, *known_modified) == (size, modified)
    {
        return Some(digest.clone());
    }
    let text = std::fs::read_to_string(path).ok()?;
    let digest = Arc::new(Digest::of(&text));
    let mut digests = DIGESTS.lock().unwrap_or_else(|e| e.into_inner());
    // A handful of sessions at a time: a bound keeps the memory small.
    if digests.len() >= 256 {
        digests.clear();
    }
    digests.insert(path.to_path_buf(), (size, modified, digest.clone()));
    Some(digest)
}

/// Resolved transcript paths, verified to still exist on each hit so moved
/// or removed files fall back to discovery.
type TranscriptKey = (PathBuf, PathBuf, Option<PathBuf>, String, String);

static TRANSCRIPT_PATHS: LazyLock<Mutex<HashMap<TranscriptKey, PathBuf>>> =
    LazyLock::new(Default::default);

fn cached_transcript(key: &TranscriptKey) -> Option<PathBuf> {
    let path = TRANSCRIPT_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .cloned()?;
    if path.is_file() {
        return Some(path);
    }
    TRANSCRIPT_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(key);
    None
}

fn remember_transcript(key: TranscriptKey, path: PathBuf) {
    let mut cache = TRANSCRIPT_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 1024 {
        cache.clear();
    }
    cache.insert(key, path);
}

/// Every Claude project directory under the user's config and the accounts'
/// own session roots, listed once per report rather than once per session.
fn claude_project_dirs(
    home: &Path,
    data_root: &Path,
    claude_config_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let config = claude_config_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.join(".claude"));
    std::iter::once(config.join("projects"))
        .chain(session_roots(data_root, AccountAgent::Claude))
        .filter_map(|root| std::fs::read_dir(root).ok())
        .flat_map(|entries| entries.filter_map(Result::ok))
        .map(|entry| entry.path())
        .collect()
}

fn claude_transcript_in(project_dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    let name = format!("{id}.jsonl");
    project_dirs
        .iter()
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

async fn codex_transcript(home: &Path, session_id: &str) -> Option<PathBuf> {
    let files = LocalSessionFiles {
        env: AgentEnv {
            home: home.to_path_buf(),
            vars: std::env::vars().collect(),
        },
    };
    files
        .find_codex_session_by_id(session_id)
        .await
        .ok()
        .flatten()
        .map(|file| PathBuf::from(file.path))
}

fn timestamp(record: &Map<String, Value>) -> Option<i64> {
    record
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(parse_iso_millis)
}

fn minus(after: Option<f64>, before: Option<f64>) -> Option<f64> {
    after.map(|after| (after - before.unwrap_or(0.0)).max(0.0))
}

/// The tokens a transcript records within `[from, to]`: its total up to
/// `to` less its total before `from` (a per-message sum, or a running
/// total, both read the same way).
pub fn tokens_between(text: &str, from: i64, to: i64) -> Option<Value> {
    Digest::of(text).tokens_between(from, to)
}

/// The sessions that ran on an account within `[from, to]`, each with the
/// tokens its transcript records during its runs there. Each transcript is
/// located once and read once (and again only once it changed), off the
/// async workers.
pub async fn sessions_report(home: &Path, profile: &Value, from: i64, to: i64) -> Value {
    let data_root = data_root_for(home);
    let (Some(id), agent) = (profile_account_id(profile), profile_agent(profile)) else {
        return json!({"sessions": []});
    };
    let (agent_owned, id_owned, runs_root) = (agent.to_owned(), id.to_owned(), data_root.clone());
    let runs = tokio::task::spawn_blocking(move || {
        SessionRuns::new(&runs_root).on_account(&agent_owned, &id_owned, from, to)
    })
    .await
    .unwrap_or_default();
    if runs.is_empty() {
        return json!({"sessions": []});
    }
    let home_buf = home.to_path_buf();
    let claude_config = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
    // Deduplicate `(agent, session_id)` pairs once across all runs.
    let mut paths: HashMap<(String, String), Option<PathBuf>> = HashMap::new();
    let mut codex_ids: Vec<String> = Vec::new();
    let mut claude_ids: Vec<String> = Vec::new();
    for run in &runs {
        let pair = (run.agent.clone(), run.session_id.clone());
        if paths.contains_key(&pair) {
            continue;
        }
        paths.insert(pair, None);
        match run.agent.as_str() {
            "claude" => claude_ids.push(run.session_id.clone()),
            "codex" => codex_ids.push(run.session_id.clone()),
            _ => {}
        }
    }
    // Check cached Codex paths off the async worker before falling back to
    // directory search for cache misses.
    if !codex_ids.is_empty() {
        let (home_for_codex, root_for_codex, cfg_for_codex) =
            (home_buf.clone(), data_root.clone(), claude_config.clone());
        let (hits, misses) = tokio::task::spawn_blocking(move || {
            let mut hits = Vec::new();
            let mut misses = Vec::new();
            for session_id in codex_ids {
                let cache_key = (
                    home_for_codex.clone(),
                    root_for_codex.clone(),
                    cfg_for_codex.clone(),
                    "codex".to_owned(),
                    session_id.clone(),
                );
                if let Some(hit) = cached_transcript(&cache_key) {
                    hits.push((session_id, hit));
                } else {
                    misses.push(session_id);
                }
            }
            (hits, misses)
        })
        .await
        .unwrap_or_default();
        for (session_id, hit) in hits {
            paths.insert(("codex".to_owned(), session_id), Some(hit));
        }
        for session_id in misses {
            let found = codex_transcript(home, &session_id).await;
            if let Some(ref path) = found {
                let cache_key = (
                    home_buf.clone(),
                    data_root.clone(),
                    claude_config.clone(),
                    "codex".to_owned(),
                    session_id.clone(),
                );
                remember_transcript(cache_key, path.clone());
            }
            paths.insert(("codex".to_owned(), session_id), found);
        }
    }
    let windows: Vec<(String, String, i64, i64)> = runs
        .iter()
        .map(|run| {
            let start = run.started_at.max(from);
            let end = run.ended_at.unwrap_or(to).min(to);
            (run.agent.clone(), run.session_id.clone(), start, end)
        })
        .collect();
    let counted = tokio::task::spawn_blocking(move || {
        if !claude_ids.is_empty() {
            let mut uncached_claude = Vec::new();
            for session_id in claude_ids {
                let cache_key = (
                    home_buf.clone(),
                    data_root.clone(),
                    claude_config.clone(),
                    "claude".to_owned(),
                    session_id.clone(),
                );
                if let Some(hit) = cached_transcript(&cache_key) {
                    paths.insert(("claude".to_owned(), session_id), Some(hit));
                } else {
                    uncached_claude.push(session_id);
                }
            }
            if !uncached_claude.is_empty() {
                let project_dirs =
                    claude_project_dirs(&home_buf, &data_root, claude_config.as_deref());
                for session_id in uncached_claude {
                    if let Some(found) = claude_transcript_in(&project_dirs, &session_id) {
                        let cache_key = (
                            home_buf.clone(),
                            data_root.clone(),
                            claude_config.clone(),
                            "claude".to_owned(),
                            session_id.clone(),
                        );
                        remember_transcript(cache_key, found.clone());
                        paths.insert(("claude".to_owned(), session_id), Some(found));
                    }
                }
            }
        }
        windows
            .into_iter()
            .map(|(agent, session_id, start, end)| {
                let path = paths.get(&(agent, session_id)).and_then(Option::as_deref);
                let digest = path.and_then(digest_of);
                let tokens = digest
                    .as_deref()
                    .and_then(|digest| digest.tokens_between(start, end));
                let facts = digest
                    .map(|digest| digest.facts.clone())
                    .unwrap_or_default();
                (tokens, facts)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let mut sessions = Vec::new();
    for (index, run) in runs.into_iter().enumerate() {
        let (tokens, (title, cwd)) = counted.get(index).cloned().unwrap_or_default();
        sessions.push(json!({
            "session_id": run.session_id,
            "profile": run.profile,
            "started_at": run.started_at,
            "ended_at": run.ended_at,
            "tokens": tokens,
            "title": title,
            "cwd": cwd,
            "pane": run.pane,
        }));
    }
    json!({"sessions": sessions})
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_agents::token_usage::summarize_token_usage;
    use roamgate_base::log::iso_millis;

    fn line(at: &str, input: u64, output: u64) -> String {
        json!({
            "type": "assistant",
            "timestamp": at,
            "message": {"model": "claude-x", "usage": {"input_tokens": input, "output_tokens": output}},
        })
        .to_string()
    }

    #[test]
    fn tokens_are_counted_within_the_window() {
        let text = [
            line("2026-11-26T10:00:00.000Z", 100, 10),
            line("2026-11-26T11:00:00.000Z", 200, 20),
            line("2026-11-26T12:00:00.000Z", 400, 40),
        ]
        .join("\n");
        let at = |text: &str| parse_iso_millis(text).unwrap();
        let tokens = tokens_between(
            &text,
            at("2026-11-26T10:30:00.000Z"),
            at("2026-11-26T11:30:00.000Z"),
        )
        .unwrap();
        assert_eq!(tokens["input_tokens"], 200);
        assert_eq!(tokens["output_tokens"], 20);
        assert_eq!(tokens_between("", 0, 1), None);
    }

    #[tokio::test]
    async fn an_account_s_sessions_are_listed_with_their_tokens() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some()
            || std::env::var_os("CLAUDE_CONFIG_DIR").is_some()
        {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let id = "11111111-1111-4111-8111-111111111111";
        let project = home.join(".claude/projects/-repo");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join(format!("{id}.jsonl")),
            line("2026-11-26T10:00:00.000Z", 7, 3),
        )
        .unwrap();
        let profile = json!({"name": "Work", "agent": "claude", "account": {"id": "work"}});
        let at = |text: &str| parse_iso_millis(text).unwrap();
        record_session(home, id, &profile, at("2026-11-26T09:00:00.000Z"));
        let report = sessions_report(
            home,
            &profile,
            at("2026-11-26T00:00:00.000Z"),
            at("2026-11-27T00:00:00.000Z"),
        )
        .await;
        let session = &report["sessions"][0];
        assert_eq!(session["session_id"], id);
        assert_eq!(session["profile"], "Work");
        assert_eq!(session["tokens"]["input_tokens"], 7);
        assert_eq!(session["ended_at"], Value::Null);
        assert_eq!(session["pane"], Value::Null);
    }

    #[tokio::test]
    async fn cached_transcript_path_rediscovers_a_moved_file() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some()
            || std::env::var_os("CLAUDE_CONFIG_DIR").is_some()
        {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let id = "33333333-3333-4333-8333-333333333333";
        let first_dir = home.join(".claude/projects/-first");
        let second_dir = home.join(".claude/projects/-second");
        std::fs::create_dir_all(&first_dir).unwrap();
        std::fs::create_dir_all(&second_dir).unwrap();
        let first_path = first_dir.join(format!("{id}.jsonl"));
        let second_path = second_dir.join(format!("{id}.jsonl"));
        std::fs::write(&first_path, line("2026-11-26T10:00:00.000Z", 10, 4)).unwrap();
        let profile = json!({"name": "Work", "agent": "claude", "account": {"id": "work"}});
        let at = |text: &str| parse_iso_millis(text).unwrap();
        record_session(home, id, &profile, at("2026-11-26T09:00:00.000Z"));
        let from = at("2026-11-26T00:00:00.000Z");
        let to = at("2026-11-27T00:00:00.000Z");
        let first = sessions_report(home, &profile, from, to).await;
        assert_eq!(first["sessions"][0]["tokens"]["input_tokens"], 10);
        // Move the transcript to another project directory and update its tokens.
        std::fs::remove_file(&first_path).unwrap();
        std::fs::write(&second_path, line("2026-11-26T10:00:00.000Z", 25, 9)).unwrap();
        let moved = sessions_report(home, &profile, from, to).await;
        assert_eq!(moved["sessions"][0]["tokens"]["input_tokens"], 25);
        assert_eq!(moved["sessions"][0]["tokens"]["output_tokens"], 9);
    }

    #[test]
    fn a_transcript_names_its_session() {
        let text = [
            json!({"type": "user", "cwd": "/repo", "message": {"content": "fix the build\nplease"}}).to_string(),
            line("2026-11-26T10:00:00.000Z", 1, 1),
        ]
        .join("\n");
        assert_eq!(
            transcript_facts(&text),
            (Some("fix the build".into()), Some("/repo".into()))
        );
        let summarized = format!(
            "{text}\n{}",
            json!({"type": "summary", "summary": "Build fixed"})
        );
        assert_eq!(
            transcript_facts(&summarized).0.as_deref(),
            Some("Build fixed")
        );
    }

    /// A long Claude transcript (about 12 MB, a day of messages a few seconds
    /// apart, each with a big tool result) and runs on three accounts over it.
    fn big_transcript(home: &Path, id: &str) -> (i64, i64) {
        let project = home.join(".claude/projects/-big");
        std::fs::create_dir_all(&project).unwrap();
        let start = parse_iso_millis("2026-11-26T00:00:00.000Z").unwrap();
        let filler = "x".repeat(1200);
        let mut text = String::new();
        text.push_str(
            &json!({"type": "user", "cwd": "/big", "timestamp": iso_millis(start), "message": {"content": "start the big job"}})
                .to_string(),
        );
        text.push('\n');
        let count = 8_000;
        for n in 0..count {
            let at = start + n * 10_000;
            text.push_str(
                &json!({
                    "type": "user",
                    "timestamp": iso_millis(at),
                    "message": {"content": [{"type": "tool_result", "content": filler}]},
                    "toolUseResult": {"timestamp": iso_millis(at + 999_999_999)},
                })
                .to_string(),
            );
            text.push('\n');
            text.push_str(&json!({
                "type": "assistant",
                "timestamp": iso_millis(at + 5_000),
                "message": {"model": "claude-x", "usage": {"input_tokens": 3, "output_tokens": 2}, "content": [{"type": "text", "text": filler}]},
            }).to_string());
            text.push('\n');
        }
        text.push_str(&json!({"type": "summary", "summary": "The big job"}).to_string());
        text.push('\n');
        std::fs::write(project.join(format!("{id}.jsonl")), text).unwrap();
        (start, start + count * 10_000)
    }

    #[tokio::test]
    async fn a_big_transcript_with_several_runs_is_read_once_and_fast() {
        if std::env::var_os("ROAMGATE_DATA_ROOT").is_some()
            || std::env::var_os("CLAUDE_CONFIG_DIR").is_some()
        {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let id = "22222222-2222-4222-8222-222222222222";
        let (start, end) = big_transcript(home, id);
        let work = json!({"name": "Work", "agent": "claude", "account": {"id": "work"}});
        let perso = json!({"name": "Perso", "agent": "claude", "account": {"id": "perso"}});
        // Six runs moving between the two accounts.
        let step = (end - start) / 6;
        for n in 0..6 {
            let profile = if n % 2 == 0 { &work } else { &perso };
            record_session(home, id, profile, start + n * step);
        }
        let (from, to) = (start - 1, end + 60_000);
        let text = std::fs::read_to_string(home.join(format!(".claude/projects/-big/{id}.jsonl")))
            .unwrap();
        let clock = std::time::Instant::now();
        let first = sessions_report(home, &work, from, to).await;
        let cold = clock.elapsed();
        let clock = std::time::Instant::now();
        let again = sessions_report(home, &work, from, to).await;
        let warm = clock.elapsed();
        eprintln!(
            "account sessions over a {} MB transcript, 3 runs: first {cold:?}, again {warm:?}",
            text.len() / 1_000_000
        );
        assert_eq!(first, again);
        let sessions = first["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 3);
        for session in sessions {
            assert_eq!(session["title"], "The big job");
            assert_eq!(session["cwd"], "/big");
            let started = session["started_at"].as_i64().unwrap();
            let ended = session["ended_at"].as_i64().unwrap_or(to).min(to);
            assert_eq!(
                session["tokens"],
                reference_tokens(&text, started.max(from), ended).unwrap()
            );
        }
    }

    /// The tokens within a window as the first version read them: every
    /// line of the whole text parsed.
    fn reference_tokens(text: &str, from: i64, to: i64) -> Option<Value> {
        let mut before = Vec::new();
        let mut upto = Vec::new();
        for line in text.lines() {
            let Ok(Value::Object(record)) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let at = timestamp(&record);
            if at.is_some_and(|at| at > to) {
                continue;
            }
            if at.is_some_and(|at| at < from) {
                before.push(record.clone());
            }
            upto.push(record);
        }
        let total = summarize_token_usage(&upto)?;
        let earlier = summarize_token_usage(&before).unwrap_or_default();
        Some(
            TokenUsage {
                input_tokens: minus(total.input_tokens, earlier.input_tokens),
                cached_input_tokens: minus(total.cached_input_tokens, earlier.cached_input_tokens),
                output_tokens: minus(total.output_tokens, earlier.output_tokens),
                reasoning_output_tokens: minus(
                    total.reasoning_output_tokens,
                    earlier.reasoning_output_tokens,
                ),
                prompt_tokens: None,
                total_tokens: None,
            }
            .to_value(),
        )
    }
}
