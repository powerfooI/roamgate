//! What stays out of a shared board (docs/ARCHITECTURE.md, "Sharing a
//! board"): secrets, agent session addresses, agent and task ids, local
//! paths (a path under one of the project's roots becomes relative to it,
//! any other its file name), and pasted screenshots (a placeholder says
//! one was there). Applied to every text a page shows.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use roamgate_base::secrets::redact_secrets;

use crate::model::WorkLink;

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

// A session address (CONNECTION/PANE) or a bare pane id (w32:p1).
re!(
    ADDRESS,
    r"\b(?:[A-Za-z0-9][A-Za-z0-9._-]*/)?w[0-9A-Za-z]{1,8}:p[0-9A-Za-z]{1,8}\b"
);
// Agent, task and session ids: Claude's tool-use and session ids, UUIDs,
// a subagent's `agent-…` id.
re!(
    AGENT_ID,
    r"(?i)\b(?:toolu_[A-Za-z0-9]{8,}|session_[A-Za-z0-9]{8,}|agent[-_][0-9a-f]{6,}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\b"
);
// A Markdown image, its alt and its source.
re!(IMAGE, r"!\[([^\]\n]*)\]\(\s*<?([^)>\s]*)>?[^)\n]*\)");
re!(HTML_IMAGE, r"(?i)<img\b[^>]*>");
// A local absolute path, a home's (Linux, macOS) or `~/`.
re!(
    LOCAL_PATH,
    r#"(?:(?:/var/home|/home|/Users|/private/tmp|/tmp)/|~/)[^\s)\]>"'`,;|]*"#
);

/// What reads where a screenshot was.
pub const SCREENSHOT_PLACEHOLDER: &str = "*(a screenshot, not shared)*";
/// What reads where an agent session's address was.
pub const SESSION_PLACEHOLDER: &str = "an agent session";
/// What reads where an agent or task id was.
pub const ID_PLACEHOLDER: &str = "(id)";

/// The project's roots, longest first: a path under one becomes relative.
#[derive(Debug, Clone, Default)]
pub struct Cleaner {
    roots: Vec<String>,
}

impl Cleaner {
    pub fn new<S: AsRef<str>>(roots: &[S]) -> Self {
        let mut roots: Vec<String> = roots
            .iter()
            .map(|root| root.as_ref().trim_end_matches('/').to_owned())
            .filter(|root| !root.is_empty())
            .collect();
        roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
        roots.dedup();
        Self { roots }
    }

    /// A local path as it is shared: relative to its root, else its name.
    pub fn path(&self, path: &str) -> String {
        let trimmed = path.trim_end_matches('/');
        for root in &self.roots {
            if trimmed == root {
                return ".".into();
            }
            if let Some(rest) = trimmed.strip_prefix(root.as_str())
                && let Some(rest) = rest.strip_prefix('/')
            {
                return rest.to_owned();
            }
        }
        if !(trimmed.starts_with('/') || trimmed.starts_with("~/")) {
            return trimmed.to_owned();
        }
        trimmed.rsplit('/').next().unwrap_or("").to_owned()
    }

    /// A text as it is shared.
    pub fn text(&self, text: &str) -> String {
        let text = redact_secrets(text).text;
        let text = IMAGE.replace_all(&text, |found: &Captures<'_>| {
            let source = &found[2];
            if source.starts_with("https://") {
                found[0].to_owned()
            } else {
                SCREENSHOT_PLACEHOLDER.to_owned()
            }
        });
        let text = HTML_IMAGE.replace_all(&text, SCREENSHOT_PLACEHOLDER);
        let text = LOCAL_PATH.replace_all(&text, |found: &Captures<'_>| {
            let path = self.path(&found[0]);
            if path.is_empty() {
                "a local folder".to_owned()
            } else {
                path
            }
        });
        let text = ADDRESS.replace_all(&text, SESSION_PLACEHOLDER);
        AGENT_ID.replace_all(&text, ID_PLACEHOLDER).into_owned()
    }

    /// A link as it is shared, or None for one that only means something
    /// in Roamgate (a review, an effort, a chat, a deploy).
    pub fn link(&self, link: &WorkLink) -> Option<WorkLink> {
        Some(match link {
            WorkLink::Pr { url } => WorkLink::Pr {
                url: self.text(url),
            },
            WorkLink::Commit { sha, subject, .. } => WorkLink::Commit {
                sha: sha.clone(),
                subject: subject.as_deref().map(|subject| self.text(subject)),
                root: None,
            },
            WorkLink::Branch { name, .. } => WorkLink::Branch {
                name: name.clone(),
                root: None,
            },
            WorkLink::Decision { path, id } => WorkLink::Decision {
                path: self.path(path),
                id: id.clone(),
            },
            WorkLink::File {
                path, line, label, ..
            } => WorkLink::File {
                path: self.path(path),
                root: None,
                line: *line,
                label: label.as_deref().map(|label| self.text(label)),
            },
            WorkLink::Item { id } => WorkLink::Item { id: id.clone() },
            WorkLink::Part { id } => WorkLink::Part { id: id.clone() },
            WorkLink::Review { .. }
            | WorkLink::Effort { .. }
            | WorkLink::Chat { .. }
            | WorkLink::Deploy { .. } => return None,
        })
    }
}

/// A comment's author as shared: the user is the board's owner, every
/// agent is "agent".
pub fn author(name: &str) -> &'static str {
    if name == crate::model::REVIEW_USER {
        "owner"
    } else {
        "agent"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaner() -> Cleaner {
        Cleaner::new(&[
            "/var/home/me/devel/gstreamer/2.0",
            "/var/home/me/devel/gstreamer/2.0/gstreamer",
        ])
    }

    #[test]
    fn paths_under_a_root_are_relative_others_their_name() {
        let clean = cleaner();
        assert_eq!(
            clean.path("/var/home/me/devel/gstreamer/2.0/rfcs/0054-x.md"),
            "rfcs/0054-x.md"
        );
        assert_eq!(
            clean.path("/var/home/me/devel/gstreamer/2.0/gstreamer/core/src/lib.rs"),
            "core/src/lib.rs"
        );
        assert_eq!(
            clean.path("/var/home/me/notes/secret-plan.md"),
            "secret-plan.md"
        );
        assert_eq!(clean.path("rfcs/0054-x.md"), "rfcs/0054-x.md");
        assert_eq!(
            clean.text("see /var/home/me/devel/gstreamer/2.0/gst2-video.md, and ~/tmp/x.log"),
            "see gst2-video.md, and x.log"
        );
    }

    #[test]
    fn sessions_ids_screenshots_and_secrets_stay_out() {
        let clean = cleaner();
        assert_eq!(
            clean.text("asked desktop/w32:p1 and w4H:p1"),
            "asked an agent session and an agent session"
        );
        assert_eq!(
            clean.text("task toolu_01ABCdefGHIjkl and 123e4567-e89b-12d3-a456-426614174000"),
            "task (id) and (id)"
        );
        assert_eq!(
            clean.text("look ![screenshot](</var/home/me/.config/roamgate/reviews/a.png>) here"),
            format!("look {SCREENSHOT_PLACEHOLDER} here")
        );
        assert_eq!(
            clean.text("![chart](https://example.org/c.png)"),
            "![chart](https://example.org/c.png)"
        );
        assert!(
            !clean
                .text("token: ghp_abcdefghijklmnopqrstuvwxyz0123456789")
                .contains("ghp_")
        );
    }

    #[test]
    fn links_that_only_mean_something_in_roamgate_are_dropped() {
        let clean = cleaner();
        assert_eq!(
            clean.link(&WorkLink::Review {
                id: "abc".into(),
                thread: None
            }),
            None
        );
        assert_eq!(
            clean.link(&WorkLink::File {
                path: "/var/home/me/devel/gstreamer/2.0/gst2-video.md".into(),
                root: Some("/var/home/me/devel/gstreamer/2.0".into()),
                line: Some(3),
                label: None,
            }),
            Some(WorkLink::File {
                path: "gst2-video.md".into(),
                root: None,
                line: Some(3),
                label: None,
            })
        );
        assert_eq!(author("you"), "owner");
        assert_eq!(author("Claude"), "agent");
    }
}
