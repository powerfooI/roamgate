//! What the GitHub mirror posts (docs/ARCHITECTURE.md, "Mirroring a board
//! to GitHub issues"): an item as an issue (its title, a body that says it
//! is mirrored, its ask, its description and links, labels for its state
//! and tags), a question thread on a part of its description as one issue
//! comment (the part quoted, the question and its options, and once
//! resolved, the answer), and each later answer in a thread as a comment
//! of its own. Every text goes through the share renderer's [`Cleaner`];
//! an agent's words start with "(agent)".

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::model::{REVIEW_USER, ReviewComment, ReviewThread, WorkItem, WorkLink};
use crate::share::clean::Cleaner;
use crate::shared::{describe_work_link, is_work_workspace_tag};

/// The body's first line.
pub const MIRROR_HEADER: &str = "*Mirrored from Roamgate: comment below, edits here are replaced.*";
/// How an agent's words start.
pub const AGENT_PREFIX: &str = "(agent)";
/// GitHub's longest issue body or comment, with room to spare.
const BODY_MAX: usize = 60_000;
/// GitHub's longest label name.
const LABEL_MAX: usize = 50;

/// Each live state's label and its colour; a done item's issue is closed.
pub const STATE_LABELS: [(&str, &str, &str); 4] = [
    ("you", "for-you", "d93f0b"),
    ("doing", "doing", "1d76db"),
    ("verify", "verify", "5319e7"),
    ("open", "open", "c2e0c6"),
];
/// A tag's label colour.
pub const TAG_COLOR: &str = "ededed";

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bthread-([0-9a-f]{8})\b").unwrap());

/// What an item's issue reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueDraft {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub closed: bool,
}

impl IssueDraft {
    /// What changes when the issue must be written again.
    pub fn hash(&self) -> String {
        hash(&[
            &self.title,
            &self.body,
            &self.labels.join("\n"),
            if self.closed { "closed" } else { "open" },
        ])
    }

    /// The `PATCH` (or `POST`, without its state) body.
    pub fn json(&self, with_state: bool) -> Value {
        let mut out = serde_json::json!({
            "title": self.title,
            "body": self.body,
            "labels": self.labels,
        });
        if with_state {
            out["state"] = Value::from(if self.closed { "closed" } else { "open" });
        }
        out
    }
}

/// A short digest of texts.
pub fn hash(parts: &[&str]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part.as_bytes());
        digest.update([0]);
    }
    digest
        .finalize()
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A text cut to what GitHub takes.
fn fit(mut text: String) -> String {
    if text.len() > BODY_MAX {
        let mut end = BODY_MAX;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n\n*(cut here: the rest is on the board)*");
    }
    text
}

/// A state's label (None for done).
pub fn state_label(state: &str) -> Option<&'static str> {
    STATE_LABELS
        .iter()
        .find(|(each, _, _)| *each == state)
        .map(|(_, label, _)| *label)
}

/// A tag as a label: workspace tags stay out, long ones are cut.
pub fn tag_label(tag: &str) -> Option<String> {
    if is_work_workspace_tag(tag) || tag.trim().is_empty() {
        return None;
    }
    Some(crate::text::slice_utf16(tag.trim(), LABEL_MAX).to_owned())
}

/// An item's labels: its state's (live items), then its tags.
pub fn labels_of(item: &WorkItem) -> Vec<String> {
    let mut labels: Vec<String> = state_label(&item.state)
        .map(str::to_owned)
        .into_iter()
        .collect();
    for tag in &item.tags {
        if let Some(label) = tag_label(tag)
            && !labels.contains(&label)
        {
            labels.push(label);
        }
    }
    labels
}

/// A label's colour.
pub fn label_color(label: &str) -> &'static str {
    STATE_LABELS
        .iter()
        .find(|(_, each, _)| *each == label)
        .map_or(TAG_COLOR, |(_, _, color)| *color)
}

/// An author's words as posted: an agent's start with "(agent)".
pub fn signed(author: &str, text: &str) -> String {
    if author == REVIEW_USER {
        text.to_owned()
    } else {
        format!("{AGENT_PREFIX} {text}")
    }
}

/// A thread's tag in its comments: `thread-` and its id's first 8.
pub fn thread_tag(thread_id: &str) -> String {
    format!("thread-{}", crate::text::slice_utf16(thread_id, 8))
}

/// The thread tags a GitHub comment names (or quotes), in order.
pub fn tags_in(body: &str) -> Vec<String> {
    TAG.captures_iter(body)
        .map(|found| format!("thread-{}", &found[1]))
        .collect()
}

fn quoted(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// An item as its issue reads: `numbers` are the issues of the items
/// already mirrored (an `item` link names its issue).
pub fn issue_of(
    item: &WorkItem,
    description: Option<&str>,
    numbers: &HashMap<String, u64>,
    cleaner: &Cleaner,
) -> IssueDraft {
    let mut body = format!("{MIRROR_HEADER}\n\n");
    if let Some(ask) = item
        .ask
        .as_deref()
        .filter(|_| matches!(item.state.as_str(), "you" | "verify"))
    {
        body.push_str(&format!(
            "**Waiting on the owner:** {}\n",
            cleaner.text(ask)
        ));
        if let Some(answers) = item.answers.as_ref().filter(|answers| !answers.is_empty()) {
            let answers: Vec<String> = answers.iter().map(|each| cleaner.text(each)).collect();
            body.push_str(&format!("**Answers:** {}\n", answers.join(" · ")));
        }
        body.push('\n');
    }
    if let Some(description) = description.filter(|text| !text.trim().is_empty()) {
        body.push_str("---\n\n");
        body.push_str(cleaner.text(description).trim_end());
        body.push_str("\n\n");
    }
    let links: Vec<String> = item
        .links
        .iter()
        .filter_map(|link| cleaner.link(link))
        .map(|link| match &link {
            WorkLink::Item { id } => match numbers.get(id) {
                Some(number) => format!("- Needs #{number}"),
                None => "- Needs an item not mirrored".to_owned(),
            },
            WorkLink::Part { id } => match numbers.get(id) {
                Some(number) => format!("- Part of #{number}"),
                None => "- Part of an item not mirrored".to_owned(),
            },
            WorkLink::Pr { url } if url.starts_with("https://") => format!("- {url}"),
            other => format!("- {}", describe_work_link(other)),
        })
        .collect();
    if !links.is_empty() {
        body.push_str("### Links\n\n");
        body.push_str(&links.join("\n"));
        body.push('\n');
    }
    IssueDraft {
        title: crate::text::slice_utf16(cleaner.text(&item.title).trim(), 250).to_owned(),
        body: fit(body.trim_end().to_owned() + "\n"),
        labels: labels_of(item),
        closed: item.state == "done",
    }
}

/// The answer a resolved thread is marked with: the user's last word, else
/// its last comment.
fn answer_of(thread: &ReviewThread) -> Option<&ReviewComment> {
    thread
        .comments
        .iter()
        .skip(1)
        .rev()
        .find(|comment| comment.author == REVIEW_USER)
        .or_else(|| thread.comments.iter().skip(1).last())
}

/// A question thread on a part of the description, as its issue comment.
pub fn opener_body(thread: &ReviewThread, cleaner: &Cleaner) -> String {
    let tag = thread_tag(&thread.id);
    let mut body = format!("**Question** `{tag}`");
    if thread.resolved {
        body.push_str(" (resolved)");
    }
    body.push_str("\n\n");
    if let Some(quote) = thread.message("quote").and_then(Value::as_str) {
        body.push_str(&quoted(&cleaner.text(quote)));
        body.push_str("\n\n");
    }
    if let Some(first) = thread.comments.first() {
        body.push_str(&signed(&first.author, cleaner.text(&first.body).trim()));
        body.push_str("\n\n");
        if let Some(ask) = first.ask.as_deref().filter(|ask| !ask.trim().is_empty()) {
            body.push_str(&format!("**Asked:** {}\n", cleaner.text(ask)));
        }
        if let Some(answers) = first.answers.as_ref().filter(|answers| !answers.is_empty()) {
            let answers: Vec<String> = answers.iter().map(|each| cleaner.text(each)).collect();
            body.push_str(&format!("**Options:** {}\n", answers.join(" · ")));
        }
    }
    let mut body = body.trim_end().to_owned();
    body.push('\n');
    if thread.resolved {
        match answer_of(thread) {
            Some(answer) => body.push_str(&format!(
                "\n**Resolved.** The answer:\n\n{}\n",
                quoted(&signed(&answer.author, cleaner.text(&answer.body).trim()))
            )),
            None => body.push_str("\n**Resolved.**\n"),
        }
    } else {
        body.push_str(&format!(
            "\n*To answer on GitHub: quote this comment, or write `{tag}` in yours.*\n"
        ));
    }
    fit(body.trim_end().to_owned() + "\n")
}

/// A later answer in a thread, as a comment of its own: `to`, the
/// collaborator the thread started with.
pub fn reply_body(
    thread_id: &str,
    comment: &ReviewComment,
    to: Option<&str>,
    cleaner: &Cleaner,
) -> String {
    let tag = thread_tag(thread_id);
    let head = match to {
        Some(login) => format!("*Re `{tag}`, to {login}:*"),
        None => format!("*Re `{tag}`:*"),
    };
    fit(format!(
        "{head}\n\n{}\n",
        signed(&comment.author, cleaner.text(&comment.body).trim())
    ))
}

/// A collaborator's GitHub comment as its Roamgate comment reads.
pub fn incoming_text(body: &str, url: Option<&str>) -> String {
    let body = body.trim();
    match url.filter(|url| url.starts_with("https://")) {
        Some(url) => format!("{body}\n\n[On GitHub]({url})"),
        None => body.to_owned(),
    }
}
