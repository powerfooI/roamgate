//! Where Codex keeps its transcripts, and how a pane's session is found
//! again when Herdr was never told it.
//!
//! Codex writes a session to
//! `<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-<local time>-<id>.jsonl` (the
//! day of its start, in the host's time zone) and moves an archived one to
//! `archived_sessions/`, flat. A lookup reads the day folders a session can
//! be in (its id's time for a UUIDv7 id, a send's time), never the whole
//! tree: a busy host keeps thousands of them.

use crate::js::{self, Obj, sv};
use crate::tail::parse_whole_lines;

/// The `YYYY/MM/DD` folder of a time, in UTC.
fn utc_day(ms: f64) -> Option<String> {
    let iso = js::try_iso(ms)?;
    let date = iso.get(..10)?;
    Some(date.replace('-', "/"))
}

/// The day folders a session started at `ms` can be in, whatever the
/// host's time zone (UTC-12 to UTC+14): the day before, the day and the day
/// after, in UTC.
pub fn days_around(ms: f64) -> Vec<String> {
    let mut days = Vec::new();
    for offset in [0.0, -1.0, 1.0] {
        if let Some(day) = utc_day(ms + offset * 86_400_000.0)
            && !days.contains(&day)
        {
            days.push(day);
        }
    }
    days
}

/// The time a UUIDv7 id was made at (its first 48 bits), as Codex's ids
/// since 2025 are; None for another version.
pub fn uuid_v7_ms(id: &str) -> Option<f64> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || hex.as_bytes()[12] != b'7' {
        return None;
    }
    let ms = u64::from_str_radix(&hex[..12], 16).ok()?;
    Some(ms as f64)
}

/// The session id a rollout's file name ends with.
pub fn rollout_id(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    crate::files::validate_codex_session_id(id).ok()?;
    Some(id.to_ascii_lowercase())
}

/// Whether a file name is a rollout of `id`.
pub fn is_rollout_of(name: &str, id: &str) -> bool {
    name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
}

/// A text as the chat and Codex both have it: its words, one space apart.
pub fn normalized(text: &str) -> String {
    js::trim(&js::collapse_space(text, " ")).to_owned()
}

/// What the user said in a rollout's record, with the record's time.
fn user_text(record: &Obj) -> Option<(f64, String)> {
    let payload = js::rec(record.get("payload"))?;
    let text = match (sv(record.get("type")), sv(payload.get("type"))) {
        ("response_item", "message") if sv(payload.get("role")) == "user" => payload
            .get("content")?
            .as_array()?
            .iter()
            .filter_map(|part| {
                let part = part.as_object()?;
                matches!(sv(part.get("type")), "input_text" | "text")
                    .then(|| sv(part.get("text")).to_owned())
            })
            .collect::<Vec<_>>()
            .join("\n"),
        ("event_msg", "user_message") => sv(payload.get("message")).to_owned(),
        _ => return None,
    };
    let at = js::date_parse(sv(record.get("timestamp")));
    Some((at, normalized(&text)))
}

/// When a rollout's records (a tail of it: a first cut line is skipped)
/// last show the user saying one of `texts` at `since_ms` or later, the
/// newest such time.
pub fn newest_said(bytes: &[u8], texts: &[String], since_ms: f64) -> Option<f64> {
    let (records, _) = parse_whole_lines(bytes);
    records
        .iter()
        .filter_map(user_text)
        .filter(|(at, text)| {
            // A record without a time is taken: the file changed since.
            (at.is_nan() || *at >= since_ms) && texts.iter().any(|said| said == text)
        })
        .map(|(at, _)| if at.is_nan() { since_ms } else { at })
        .reduce(f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_cover_every_time_zone() {
        // 2026-12-03T17:42:07Z
        let ms = 1_796_319_727_000.0;
        assert_eq!(
            days_around(ms),
            vec!["2026/12/03", "2026/12/02", "2026/12/04"]
        );
        // Across a year.
        assert_eq!(
            days_around(js::date_parse("2026-01-01T00:30:00.000Z")),
            vec!["2026/01/01", "2025/12/31", "2026/01/02"]
        );
    }

    #[test]
    fn uuid_v7_gives_its_time() {
        let ms = uuid_v7_ms("01a23cff-d163-7603-bc3f-75cfa4512992").unwrap();
        assert_eq!(js::iso(ms).get(..10), Some("2026-12-03"));
        assert_eq!(uuid_v7_ms("00000000-0000-4000-8000-000000000001"), None);
        assert_eq!(uuid_v7_ms("nope"), None);
    }

    #[test]
    fn rollout_names() {
        let path = "/h/.codex/sessions/2026/12/03/rollout-2026-12-03T14-42-07-01a23cff-d163-7603-bc3f-75cfa4512992.jsonl";
        assert_eq!(
            rollout_id(path).as_deref(),
            Some("01a23cff-d163-7603-bc3f-75cfa4512992")
        );
        assert_eq!(rollout_id("/h/notes.jsonl"), None);
        assert_eq!(rollout_id("/h/rollout-short.jsonl"), None);
        assert!(is_rollout_of(
            "rollout-2026-12-03T14-42-07-01a23cff-d163-7603-bc3f-75cfa4512992.jsonl",
            "01a23cff-d163-7603-bc3f-75cfa4512992"
        ));
        assert!(!is_rollout_of(
            "x-01a23cff-d163-7603-bc3f-75cfa4512992.jsonl",
            "01a23cff-d163-7603-bc3f-75cfa4512992"
        ));
    }

    #[test]
    fn finds_what_the_user_said_since() {
        let lines = [
            r#"{"timestamp":"2026-12-03T17:42:10.346Z","type":"session_meta","payload":{"id":"x"}}"#,
            r#"{"timestamp":"2026-12-03T17:42:10.673Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>\n</environment_context>"}]}}"#,
            r#"{"timestamp":"2026-12-03T17:42:10.692Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Hello"}]}}"#,
            r#"{"timestamp":"2026-12-03T17:42:12.817Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Hello"}]}}"#,
            r#"{"timestamp":"2026-12-03T17:42:32.074Z","type":"event_msg","payload":{"type":"user_message","message":"What is   going on?"}}"#,
        ];
        let bytes = format!("{}\n", lines.join("\n"));
        let since = js::date_parse("2026-12-03T17:42:00.000Z");
        let hello = vec!["Hello".to_owned()];
        assert_eq!(
            newest_said(bytes.as_bytes(), &hello, since),
            Some(js::date_parse("2026-12-03T17:42:10.692Z"))
        );
        let going = vec![normalized("What is going on?")];
        assert_eq!(
            newest_said(bytes.as_bytes(), &going, since),
            Some(js::date_parse("2026-12-03T17:42:32.074Z"))
        );
        // Said before the send: not this send's.
        let later = js::date_parse("2026-12-03T17:43:00.000Z");
        assert_eq!(newest_said(bytes.as_bytes(), &hello, later), None);
        // The assistant's words are not the user's.
        let reply = vec!["Hello! What can I help you with?".to_owned()];
        assert_eq!(newest_said(bytes.as_bytes(), &reply, since), None);
    }
}
