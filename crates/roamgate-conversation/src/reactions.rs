//! The user's reactions to a conversation's messages (an emoji on a
//! message, theirs or the agent's), kept per agent session in
//! `<data>/conversation-reactions/<session>.json` so every browser shows
//! them after a reload. A reaction not yet told to the agent is told with
//! the user's next message, as a `<roamgate-reactions>` block before it
//! (the session's reactions prelude): it never starts a turn of its own,
//! and one taken back before then is never told.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use regex::Regex;
use roamgate_agents::js;
use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use serde_json::{Value, json};

pub const REACTIONS_DIR_NAME: &str = "conversation-reactions";
/// The block a reaction is told to the agent in (the chat shows it as a
/// notice: roamgate-agents' injected, `shared/injectedMessage.ts`).
pub use roamgate_agents::shared::injected::REACTIONS_TAG;
const FORMAT: u64 = 1;
/// Emojis on one message, at most.
pub const MAX_PER_MESSAGE: usize = 8;
/// What of the message the agent is reminded of, in characters.
const PREVIEW_CHARS: usize = 80;

pub fn default_reactions_dir(data: &DataContext) -> PathBuf {
    data.data_root().join(REACTIONS_DIR_NAME)
}

/// One emoji on one message.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub entry_id: String,
    pub emoji: String,
    /// Whose message: "user" or "assistant".
    pub role: String,
    /// Its first words, for the agent.
    pub preview: String,
    pub at: String,
    /// Told to the agent already.
    pub delivered: bool,
}

impl Reaction {
    fn to_value(&self) -> Value {
        json!({
            "entry_id": self.entry_id,
            "emoji": self.emoji,
            "role": self.role,
            "preview": self.preview,
            "at": self.at,
            "delivered": self.delivered,
        })
    }

    fn from_value(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            entry_id: text("entry_id")?,
            emoji: text("emoji")?,
            role: text("role").unwrap_or_else(|| "assistant".into()),
            preview: text("preview").unwrap_or_default(),
            at: text("at").unwrap_or_default(),
            delivered: map.get("delivered") == Some(&Value::Bool(true)),
        })
    }

    /// What the browsers are shown of it.
    pub fn shown(&self) -> Value {
        json!({"entry_id": self.entry_id, "emoji": self.emoji})
    }
}

static SESSION: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Za-z0-9_-]{1,100}$").unwrap());
static CONTROL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[\u{0000}-\u{001f}\u{007f}-\u{009f}]+").unwrap());

/// An emoji as a reaction takes it: short, no spaces or control characters,
/// no letters or digits of a word.
pub fn valid_emoji(emoji: &str) -> bool {
    !emoji.is_empty()
        && js::len16(emoji) <= 16
        && !emoji.chars().any(|c| {
            c.is_whitespace() || c.is_control() || c.is_ascii_alphanumeric() || c == '<' || c == '>'
        })
}

/// Its first words on one line, at most [`PREVIEW_CHARS`].
pub fn preview_of(text: &str) -> String {
    let line = CONTROL.replace_all(text, " ");
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= PREVIEW_CHARS {
        return words;
    }
    let cut: String = words.chars().take(PREVIEW_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// The block that tells the agent the reactions it was not told yet, None
/// when there are none.
pub fn note(pending: &[Reaction]) -> Option<String> {
    if pending.is_empty() {
        return None;
    }
    let lines = pending
        .iter()
        .map(|reaction| {
            let whose = if reaction.role == "user" {
                "their own message"
            } else {
                "your message"
            };
            if reaction.preview.is_empty() {
                format!("- {} on {whose}", reaction.emoji)
            } else {
                format!(
                    "- {} on {whose}: \"{}\"",
                    reaction.emoji,
                    reaction.preview.replace('"', "'")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let count = pending.len();
    Some(format!(
        "<{REACTIONS_TAG} count=\"{count}\">\nThe user reacted in Roamgate to messages of this conversation:\n{lines}\n</{REACTIONS_TAG}>"
    ))
}

struct StoreInner {
    dir: Option<PathBuf>,
    data: DataContext,
    sessions: Mutex<HashMap<String, Vec<Reaction>>>,
}

/// The reactions of every session, read when first asked. Cheap to clone.
#[derive(Clone)]
pub struct ReactionStore {
    inner: Arc<StoreInner>,
}

impl ReactionStore {
    /// `dir` None keeps them in memory.
    pub fn new(dir: Option<PathBuf>, data: Option<DataContext>) -> Self {
        Self {
            inner: Arc::new(StoreInner {
                dir,
                data: data.unwrap_or_else(|| DataContext::from_env(&ProcessEnv)),
                sessions: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn file(&self, session: &str) -> Option<PathBuf> {
        if !SESSION.is_match(session) {
            return None;
        }
        Some(self.inner.dir.as_ref()?.join(format!("{session}.json")))
    }

    fn read(&self, session: &str) -> Vec<Reaction> {
        let Some(file) = self.file(session) else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(file) else {
            return Vec::new();
        };
        js::parse(&text)
            .and_then(|parsed| parsed.get("reactions").cloned())
            .and_then(|list| list.as_array().cloned())
            .map(|list| list.iter().filter_map(Reaction::from_value).collect())
            .unwrap_or_default()
    }

    fn save(&self, session: &str, list: &[Reaction]) {
        let Some(file) = self.file(session) else {
            return;
        };
        if list.is_empty() {
            let _ = std::fs::remove_file(&file);
            return;
        }
        let contents = json!({
            "version": FORMAT,
            "session_id": session,
            "reactions": list.iter().map(Reaction::to_value).collect::<Vec<_>>(),
        });
        // Kept in memory if it fails; the next change writes it again.
        let _ = self.inner.data.replace_data_file(
            &file,
            format!("{}\n", js::stringify(&contents)).as_bytes(),
            0o600,
        );
    }

    fn with<T>(&self, session: &str, f: impl FnOnce(&mut Vec<Reaction>) -> (T, bool)) -> T {
        let mut sessions = self.inner.sessions.lock().unwrap();
        if !sessions.contains_key(session) {
            let read = self.read(session);
            sessions.insert(session.to_owned(), read);
        }
        let list = sessions.get_mut(session).expect("just read");
        let (result, changed) = f(list);
        if changed {
            let snapshot = list.clone();
            drop(sessions);
            self.save(session, &snapshot);
        }
        result
    }

    /// The session's reactions, oldest first.
    pub fn list(&self, session: &str) -> Vec<Reaction> {
        if session.is_empty() {
            return Vec::new();
        }
        self.with(session, |list| (list.clone(), false))
    }

    /// Puts an emoji on a message (`on`) or takes it off. Err when the
    /// message has as many as it takes. Ok(true) when it changed.
    pub fn set(&self, session: &str, reaction: Reaction, on: bool) -> Result<bool, String> {
        if session.is_empty() {
            return Err("no session to react in".into());
        }
        self.with(session, |list| {
            let at = list.iter().position(|each| {
                each.entry_id == reaction.entry_id && each.emoji == reaction.emoji
            });
            match (at, on) {
                (Some(_), true) | (None, false) => (Ok(false), false),
                (Some(at), false) => {
                    list.remove(at);
                    (Ok(true), true)
                }
                (None, true) => {
                    let on_it = list
                        .iter()
                        .filter(|each| each.entry_id == reaction.entry_id)
                        .count();
                    if on_it >= MAX_PER_MESSAGE {
                        return (
                            Err(format!(
                                "a message takes {MAX_PER_MESSAGE} reactions at most"
                            )),
                            false,
                        );
                    }
                    list.push(reaction);
                    (Ok(true), true)
                }
            }
        })
    }

    /// The reactions the agent was not told yet, oldest first.
    pub fn pending(&self, session: &str) -> Vec<Reaction> {
        self.list(session)
            .into_iter()
            .filter(|reaction| !reaction.delivered)
            .collect()
    }

    /// Marks these told to the agent (the ones still there).
    pub fn delivered(&self, session: &str, told: &[Reaction]) {
        if told.is_empty() || session.is_empty() {
            return;
        }
        self.with(session, |list| {
            let mut changed = false;
            for each in list.iter_mut() {
                if !each.delivered
                    && told
                        .iter()
                        .any(|t| t.entry_id == each.entry_id && t.emoji == each.emoji)
                {
                    each.delivered = true;
                    changed = true;
                }
            }
            ((), changed)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reaction(entry: &str, emoji: &str, role: &str) -> Reaction {
        Reaction {
            entry_id: entry.into(),
            emoji: emoji.into(),
            role: role.into(),
            preview: preview_of("Fixed the   flaky\ntest in the parser"),
            at: "2026-12-14T00:00:00.000Z".into(),
            delivered: false,
        }
    }

    fn open(dir: &std::path::Path) -> ReactionStore {
        let data = DataContext::new(dir, roamgate_base::paths::Platform::current(), None);
        ReactionStore::new(Some(default_reactions_dir(&data)), Some(data))
    }

    fn store() -> (tempfile::TempDir, ReactionStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        (dir, store)
    }

    #[test]
    fn a_reaction_is_kept_across_a_restart_and_told_once() {
        let (dir, store) = store();
        assert_eq!(
            store.set("s1", reaction("a1", "👍", "assistant"), true),
            Ok(true)
        );
        assert_eq!(
            store.set("s1", reaction("a1", "👍", "assistant"), true),
            Ok(false)
        );
        let again = open(dir.path());
        let pending = again.pending("s1");
        assert_eq!(pending.len(), 1);
        assert_eq!(
            note(&pending).unwrap(),
            "<roamgate-reactions count=\"1\">\nThe user reacted in Roamgate to messages of this conversation:\n- 👍 on your message: \"Fixed the flaky test in the parser\"\n</roamgate-reactions>"
        );
        again.delivered("s1", &pending);
        assert!(again.pending("s1").is_empty());
        assert_eq!(again.list("s1").len(), 1);
    }

    #[test]
    fn a_reaction_taken_back_before_the_next_message_is_never_told() {
        let (_dir, store) = store();
        store.set("s1", reaction("u1", "❤️", "user"), true).unwrap();
        store
            .set("s1", reaction("u1", "❤️", "user"), false)
            .unwrap();
        assert!(store.pending("s1").is_empty());
        assert!(note(&store.pending("s1")).is_none());
    }

    #[test]
    fn a_message_takes_a_bounded_number_of_reactions() {
        let (_dir, store) = store();
        for emoji in ["😀", "😁", "😂", "🤣", "😃", "😄", "😅", "😆"] {
            store
                .set("s1", reaction("a1", emoji, "assistant"), true)
                .unwrap();
        }
        assert!(
            store
                .set("s1", reaction("a1", "🎉", "assistant"), true)
                .is_err()
        );
        assert_eq!(
            store.set("s1", reaction("a2", "🎉", "assistant"), true),
            Ok(true)
        );
    }

    #[test]
    fn emojis_are_checked() {
        assert!(valid_emoji("👍"));
        assert!(valid_emoji("❤️"));
        assert!(valid_emoji("👍🏽"));
        assert!(!valid_emoji(""));
        assert!(!valid_emoji("ok"));
        assert!(!valid_emoji("👍 👍"));
        assert!(!valid_emoji("<x>"));
    }

    #[test]
    fn a_long_message_is_recalled_by_its_first_words() {
        let long = "word ".repeat(40);
        let preview = preview_of(&long);
        assert!(preview.ends_with('…'));
        assert!(preview.chars().count() <= PREVIEW_CHARS + 1);
    }
}
