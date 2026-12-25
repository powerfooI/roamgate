//! `script_notify`: a notification a script on the machine sends the user
//! (`roamgate notify`), for information only: no session, no pane, no Work
//! item. Its own cap of [`SCRIPT_NOTIFY_CAP`] an hour, apart from the
//! agents' and the Companion's.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::form::Form;
use crate::error::{ReviewError, ReviewResult};
use crate::js::len16;

/// How many script notifications an hour go through; the others are
/// dropped with a warning in the log.
pub const SCRIPT_NOTIFY_CAP: usize = 20;
const WINDOW: Duration = Duration::from_secs(60 * 60);

pub const TITLE_CHARS: usize = 200;
pub const BODY_CHARS: usize = 2000;
pub const URL_CHARS: usize = 2048;
pub const TAG_CHARS: usize = 64;

/// The last hour's sends, for the cap.
#[derive(Default)]
pub struct ScriptNotes(VecDeque<Instant>);

impl ScriptNotes {
    /// Whether one more may go now; counts it when it may.
    pub fn allow(&mut self, now: Instant) -> bool {
        while self
            .0
            .front()
            .is_some_and(|sent| now.saturating_duration_since(*sent) >= WINDOW)
        {
            self.0.pop_front();
        }
        if self.0.len() >= SCRIPT_NOTIFY_CAP {
            return false;
        }
        self.0.push_back(now);
        true
    }
}

/// A link a tap opens: an https URL, or a page of the app (`/#...`).
fn link_ok(url: &str) -> bool {
    let page = url.starts_with('/') && !url.starts_with("//") && !url.starts_with("/\\");
    let https = url.strip_prefix("https://").is_some_and(|rest| {
        rest.split(['/', '?', '#'])
            .next()
            .is_some_and(|host| !host.is_empty())
    });
    (page || https) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn tag_ok(tag: &str) -> bool {
    tag.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// The host's input for a valid request: `{title, body?, url?, tag?}`.
pub fn script_note(form: &Form) -> ReviewResult<Value> {
    let trim = roamgate_agents::js::trim;
    let title = trim(form.get("title").unwrap_or(""));
    let body = trim(form.get("body").unwrap_or(""));
    let url = trim(form.get("url").unwrap_or(""));
    let tag = trim(form.get("tag").unwrap_or(""));
    if title.is_empty() {
        return Err(ReviewError::new("a notification needs a title"));
    }
    if len16(title) > TITLE_CHARS || len16(body) > BODY_CHARS {
        return Err(ReviewError::new(format!(
            "keep it short: title {TITLE_CHARS} characters, body {BODY_CHARS}"
        )));
    }
    if !url.is_empty() && (url.len() > URL_CHARS || !link_ok(url)) {
        return Err(ReviewError::new(
            "url is an https:// link or a page of Roamgate (/#...)",
        ));
    }
    if !tag.is_empty() && (tag.len() > TAG_CHARS || !tag_ok(tag)) {
        return Err(ReviewError::new(format!(
            "tag is up to {TAG_CHARS} letters, digits, - _ . or :"
        )));
    }
    let mut input = json!({"title": title});
    for (name, value) in [("body", body), ("url", url), ("tag", tag)] {
        if !value.is_empty() {
            input[name] = json!(value);
        }
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(value: Value) -> Form {
        super::super::form::form_of(&value.to_string()).unwrap()
    }

    #[test]
    fn the_cap_is_twenty_an_hour() {
        let mut notes = ScriptNotes::default();
        let start = Instant::now();
        for _ in 0..SCRIPT_NOTIFY_CAP {
            assert!(notes.allow(start));
        }
        assert!(!notes.allow(start + Duration::from_secs(60)));
        assert!(notes.allow(start + WINDOW));
    }

    #[test]
    fn a_note_needs_a_title_and_a_safe_link() {
        let ok = script_note(&form(json!({
            "title": " Shared ", "body": "2 new comments",
            "url": "https://share.example/r/1#c2", "tag": "share-comments",
        })))
        .unwrap();
        assert_eq!(
            ok,
            json!({"title": "Shared", "body": "2 new comments",
                   "url": "https://share.example/r/1#c2", "tag": "share-comments"})
        );
        assert_eq!(
            script_note(&form(json!({"title": "t", "url": "/#roamgate-work=1"}))).unwrap(),
            json!({"title": "t", "url": "/#roamgate-work=1"})
        );
        for bad in [
            json!({"title": "  "}),
            json!({"title": "t", "url": "http://plain.example/"}),
            json!({"title": "t", "url": "javascript:alert(1)"}),
            json!({"title": "t", "url": "//evil.example/"}),
            json!({"title": "t", "url": "https:///x"}),
            json!({"title": "t", "url": "https://a.example/ b"}),
            json!({"title": "t", "tag": "a b"}),
            json!({"title": "x".repeat(201)}),
        ] {
            assert!(script_note(&form(bad.clone())).is_err(), "{bad}");
        }
    }
}
