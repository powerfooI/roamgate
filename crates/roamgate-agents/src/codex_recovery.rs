//! A Codex pane's session found again from what its chat sent.
//!
//! Herdr learns a Codex pane's session from Codex's SessionStart hook. When
//! it never ran for the pane (Codex's shared app-server, a hook it no
//! longer trusts), or ran before Codex started another thread (a resume
//! that opens a new one at the first message), the chat watches no
//! transcript, or the old one, and what it sent shows on its way forever.
//!
//! A chat waiting for its messages names them in its reads (`awaiting`:
//! each text and when it was sent). When the pane's transcript is unknown,
//! or has not changed since the oldest of them was sent, the transcripts of
//! Codex's day folders around the send that changed since are read (their
//! end only), and the one whose user last said one of those texts after
//! the send is the pane's: Herdr is told (`pane.report_agent_session`), so
//! every reader agrees, and the pane resolves to it.
//!
//! Bounded as the transcript searches are: three day folders listed, never
//! the tree; one search at a time for a pane's texts, its callers sharing
//! its answer; one that found nothing is not run again for
//! [`RECOVERY_MISS_MS`]; a remote listing runs in its own process group,
//! killed at its deadline.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::codex_layout::{days_around, newest_said, normalized, rollout_id};
use crate::files::SessionFiles;
use crate::js::{self, sv};
use crate::projection::Resolved;
use crate::resolver::{HerdrCall, ResolverContext};
use crate::session::SessionFile;

/// How many sent messages a read names at most.
const AWAITED_LIMIT: usize = 8;
/// How long a sent text may be to be looked for.
const AWAITED_CHARS: usize = 20_000;
/// How long a known transcript may stay unchanged after a send before
/// another is looked for.
pub const STALE_AFTER_MS: f64 = 4000.0;
/// How long a search that found nothing is not run again.
pub const RECOVERY_MISS_MS: f64 = 5000.0;
/// How far a transcript's clock may be from the sending browser's.
const CLOCK_SLACK_MS: f64 = 10_000.0;
/// How much of a transcript's end is read for what the user said.
const TAIL_BYTES: u64 = 256 * 1024;
/// Herdr's source for the sessions Roamgate reports.
pub const REPORT_SOURCE: &str = "roamgate:codex";

type Found = Option<(String, SessionFile)>;

/// The searches in flight and those that found nothing lately.
#[derive(Default)]
pub struct Recoveries {
    in_flight: Mutex<HashMap<String, Arc<tokio::sync::OnceCell<Found>>>>,
    misses: Mutex<HashMap<String, f64>>,
}

/// A message the chat sent and waits to see.
#[derive(Debug, Clone, PartialEq)]
pub struct Awaited {
    pub text: String,
    pub sent_at_ms: f64,
}

/// The messages a read names (`awaiting`), their texts as Codex keeps them.
pub fn awaited(params: &Value) -> Vec<Awaited> {
    let Some(list) = params.get("awaiting").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|each| {
            let text = normalized(each.get("text")?.as_str()?);
            let sent_at_ms = each.get("sent_at_ms")?.as_f64()?;
            (!text.is_empty() && js::len16(&text) <= AWAITED_CHARS && sent_at_ms.is_finite())
                .then_some(Awaited { text, sent_at_ms })
        })
        .take(AWAITED_LIMIT)
        .collect()
}

/// Whether the pane's transcript is to be looked for again: none is known,
/// or the one known has not changed since a send it should show.
pub fn needs_recovery(resolved: &Resolved, awaited: &[Awaited], now_ms: f64) -> bool {
    let Some(sent) = awaited.iter().map(|each| each.sent_at_ms).reduce(f64::min) else {
        return false;
    };
    match &resolved.file {
        None => true,
        Some(file) => now_ms - sent >= STALE_AFTER_MS && file.mtime_ms < sent,
    }
}

/// The session the pane's sends went to, reported to Herdr, as an
/// `agent_session`; None when there is nothing to recover or it is not
/// found.
pub async fn recover(
    params: &Value,
    resolved: &Resolved,
    herdr: &dyn HerdrCall,
    files: &dyn SessionFiles,
    context: &ResolverContext,
) -> Option<Value> {
    if resolved.agent != "codex" {
        return None;
    }
    let awaited = awaited(params);
    let now = js::now_ms();
    if !needs_recovery(resolved, &awaited, now) {
        return None;
    }
    let pane = sv(params.get("pane_id")).to_owned();
    let current = resolved.file.as_ref().map(|file| file.path.clone());
    let (id, file) = search_once(
        &pane,
        &awaited,
        current.as_deref(),
        now,
        herdr,
        files,
        context,
    )
    .await?;
    if resolved.session_value.as_deref() == Some(id.as_str()) {
        return None;
    }
    context.remember_codex_path(files, &id, &file.path);
    let seq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    // Herdr keeps it for every reader; the pane resolves to it now either way.
    let _ = herdr
        .call(
            "pane.report_agent_session",
            json!({
                "pane_id": pane,
                "source": REPORT_SOURCE,
                "agent": "codex",
                "seq": seq,
                "agent_session_id": id,
            }),
            Some(5000),
        )
        .await;
    Some(json!({
        "source": REPORT_SOURCE,
        "agent": "codex",
        "kind": "id",
        "value": id,
    }))
}

/// One search for a pane's texts at a time, its callers sharing its
/// answer; none again for a while once it found nothing.
async fn search_once(
    pane: &str,
    awaited: &[Awaited],
    current: Option<&str>,
    now: f64,
    herdr: &dyn HerdrCall,
    files: &dyn SessionFiles,
    context: &ResolverContext,
) -> Found {
    let recoveries = &context.codex_recoveries;
    let texts: Vec<&str> = awaited.iter().map(|each| each.text.as_str()).collect();
    let key = js::stringify(&json!([pane, current, texts]));
    let cell = {
        let mut misses = recoveries.misses.lock().unwrap();
        misses.retain(|_, at| now - *at < RECOVERY_MISS_MS);
        if misses.contains_key(&key) {
            return None;
        }
        drop(misses);
        recoveries
            .in_flight
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .clone()
    };
    let found = cell
        .get_or_init(|| async {
            let found = search(pane, awaited, current, now, herdr, files).await;
            if found.is_none() {
                recoveries.misses.lock().unwrap().insert(key.clone(), now);
            }
            found
        })
        .await
        .clone();
    let mut in_flight = recoveries.in_flight.lock().unwrap();
    if in_flight
        .get(&key)
        .is_some_and(|each| Arc::ptr_eq(each, &cell))
    {
        in_flight.remove(&key);
    }
    found
}

/// The transcript of the day folders around the sends whose user said one
/// of their texts last, after the oldest send, and that no other pane has.
pub async fn search(
    pane: &str,
    awaited: &[Awaited],
    current: Option<&str>,
    now: f64,
    herdr: &dyn HerdrCall,
    files: &dyn SessionFiles,
) -> Found {
    let sent = awaited
        .iter()
        .map(|each| each.sent_at_ms)
        .reduce(f64::min)?;
    let since = sent - CLOCK_SLACK_MS;
    let mut days = days_around(sent);
    for day in days_around(now) {
        if !days.contains(&day) {
            days.push(day);
        }
    }
    let texts: Vec<String> = awaited.iter().map(|each| each.text.clone()).collect();
    let listed = files.list_recent_codex_sessions(&days, since).await.ok()?;
    let mut best: Option<(f64, String, SessionFile)> = None;
    for file in listed {
        if current == Some(file.path.as_str()) {
            continue;
        }
        let Some(id) = rollout_id(&file.path) else {
            continue;
        };
        let Ok(tail) = files.read_tail(&file.path, TAIL_BYTES).await else {
            continue;
        };
        if let Some(at) = newest_said(&tail, &texts, since)
            && best.as_ref().is_none_or(|(best_at, ..)| at > *best_at)
        {
            best = Some((at, id, file));
        }
    }
    let (_, id, file) = best?;
    // A session another pane already has is that pane's, whatever was said.
    let listed = herdr.call("agent.list", json!({}), Some(5000)).await.ok();
    let taken = listed
        .as_ref()
        .and_then(|listed| listed.get("agents"))
        .and_then(Value::as_array)
        .is_some_and(|agents| {
            agents.iter().any(|agent| {
                sv(agent.get("pane_id")) != pane
                    && agent
                        .get("agent_session")
                        .and_then(|session| session.get("value"))
                        .and_then(Value::as_str)
                        .is_some_and(|value| value.eq_ignore_ascii_case(&id))
            })
        });
    (!taken).then_some((id, file))
}

#[cfg(test)]
#[path = "codex_recovery/tests.rs"]
mod tests;
