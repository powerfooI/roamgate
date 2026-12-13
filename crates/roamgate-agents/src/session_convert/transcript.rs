//! A conversation as every agent's session can hold it: user and
//! assistant turns, the assistant's tool calls with their results, the
//! user's images. Read from any agent's session through its ATIF
//! trajectory ([`crate::trajectory`]), then made fit to be written
//! ([`Transcript::normalized`], [`Transcript::fit`]).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::js::{self, Obj, sv};
use crate::shared::injected::CONTINUATION_TAG;

/// An image of a user message, as Anthropic's base64 source has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub media_type: String,
    /// Base64.
    pub data: String,
}

/// A tool call that ran, and what it gave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Its input, an object.
    pub arguments: Value,
    pub output: String,
    #[serde(default)]
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Turn {
    User {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Image>,
        /// Images the source had that could not be carried.
        #[serde(default, skip_serializing_if = "is_zero")]
        images_left_out: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
    /// What the assistant said, then the tools it called (their results
    /// come back before its next turn).
    Assistant {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        calls: Vec<ToolCall>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Turn {
    pub fn is_user(&self) -> bool {
        matches!(self, Turn::User { .. })
    }

    pub fn at(&self) -> Option<&str> {
        match self {
            Turn::User { at, .. } | Turn::Assistant { at, .. } => at.as_deref(),
        }
    }

    /// What it weighs in characters, against a budget: an image counts as
    /// [`IMAGE_WEIGHT`].
    pub fn weight(&self) -> usize {
        match self {
            Turn::User { text, images, .. } => text.len() + images.len() * IMAGE_WEIGHT,
            Turn::Assistant { text, calls, .. } => {
                text.len()
                    + calls
                        .iter()
                        .map(|call| {
                            call.name.len()
                                + call.arguments.to_string().len()
                                + call.output.len()
                                + 40
                        })
                        .sum::<usize>()
            }
        }
    }
}

/// What one image weighs against a budget, in characters (about the
/// tokens a model gives a screenshot, times four).
pub const IMAGE_WEIGHT: usize = 6000;

/// What an answer no turn gave says (a session ends with an assistant
/// turn).
pub const UNANSWERED: &str =
    "(No answer: the conversation moved to another agent before this message was answered.)";
/// What a tool call without a recorded result says.
pub const NO_RESULT: &str = "(No result was recorded: the call was cut off.)";
/// The first turn of a history that starts with the assistant's.
pub const EARLIER_LEFT_OUT: &str = "(The start of this conversation is not available here.)";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub turns: Vec<Turn>,
}

/// Images read from the source's records, by the record a trajectory
/// step names (`extra.uuid`).
pub type ImageMap = HashMap<String, Vec<Image>>;

const MEDIA_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The images of a Claude or maki-shaped transcript's user records, by
/// their `uuid`.
pub fn record_images(records: &[Obj]) -> ImageMap {
    let mut out = ImageMap::new();
    for record in records {
        let uuid = sv(record.get("uuid"));
        if uuid.is_empty() || sv(record.get("type")) != "user" {
            continue;
        }
        let message = js::rec(record.get("message")).unwrap_or(record);
        let Some(Value::Array(content)) = message.get("content") else {
            continue;
        };
        let images: Vec<Image> = content
            .iter()
            .filter_map(Value::as_object)
            .filter(|part| sv(part.get("type")) == "image")
            .filter_map(|part| {
                let source = js::rec(part.get("source"))?;
                let media = sv(source.get("media_type"));
                let data = sv(source.get("data"));
                (sv(source.get("type")) == "base64"
                    && MEDIA_TYPES.contains(&media)
                    && !data.is_empty())
                .then(|| Image {
                    media_type: media.to_owned(),
                    data: data.to_owned(),
                })
            })
            .collect();
        if !images.is_empty() {
            out.insert(uuid.to_owned(), images);
        }
    }
    out
}

/// What a reader says for a step of several tool calls and no text
/// (`Tool calls: a, b`).
fn calls_filler(calls: &[&Obj]) -> String {
    format!(
        "Tool call{}: {}",
        if calls.len() == 1 { "" } else { "s" },
        calls
            .iter()
            .map(|c| sv(c.get("function_name")))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn text_of(step: &Obj) -> String {
    sv(step.get("message")).to_owned()
}

impl Transcript {
    /// The conversation an ATIF trajectory tells (`steps`), with the
    /// images `images` has for its user steps. Reasoning is left out: it
    /// is signed for the model that wrote it, and was never said.
    pub fn from_trajectory(trajectory: &Value, images: &ImageMap) -> Self {
        let mut out = Transcript::default();
        let steps = trajectory
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for step in steps.iter().filter_map(Value::as_object) {
            let at = js::truthy(sv(step.get("timestamp"))).map(str::to_owned);
            let extra = js::rec(step.get("extra"));
            match sv(step.get("source")) {
                "user" => {
                    let mut text = text_of(step);
                    // A switch's note stays one, for the chat and for the
                    // switch back that looks for it ([`Transcript::left_at`]).
                    if let Some(injected) = extra.and_then(|e| js::rec(e.get("injected")))
                        && sv(injected.get("kind")) == "continuation"
                    {
                        let from = sv(injected.get("label"))
                            .strip_prefix(CONTINUED_FROM)
                            .unwrap_or("another agent");
                        text = format!(
                            "<{CONTINUATION_TAG} from-name=\"{from}\">\n{text}\n</{CONTINUATION_TAG}>"
                        );
                    }
                    let count = extra
                        .and_then(|e| e.get("images"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0) as usize;
                    let found = extra
                        .map(|e| sv(e.get("uuid")))
                        .and_then(|uuid| images.get(uuid))
                        .cloned()
                        .unwrap_or_default();
                    let left_out = count.saturating_sub(found.len());
                    out.push_user(text, found, left_out, at);
                }
                "agent" => {
                    let model = extra
                        .and_then(|e| js::truthy(sv(e.get("model"))))
                        .map(str::to_owned);
                    let calls: Vec<&Obj> = step
                        .get("tool_calls")
                        .and_then(Value::as_array)
                        .map(|calls| calls.iter().filter_map(Value::as_object).collect())
                        .unwrap_or_default();
                    // What it said, unless the reader's stand-in for a
                    // step that only calls tools or only reasons.
                    let text = text_of(step);
                    let filler = (!calls.is_empty() && text == calls_filler(&calls))
                        || (calls.len() == 1
                            && text == format!("Tool call: {}", sv(calls[0].get("function_name"))))
                        || (text == "Reasoning"
                            && step
                                .get("reasoning_content")
                                .and_then(Value::as_str)
                                .is_some_and(|r| !r.trim().is_empty()));
                    if !filler {
                        out.push_assistant_text(text, model.clone(), at.clone());
                    }
                    for call in calls {
                        let arguments = match call.get("arguments") {
                            Some(Value::Object(map)) => Value::Object(map.clone()),
                            Some(Value::String(text)) => match js::parse(text) {
                                Some(Value::Object(map)) => Value::Object(map),
                                _ => serde_json::json!({"value": text}),
                            },
                            _ => Value::Object(Obj::new()),
                        };
                        out.push_call(
                            ToolCall {
                                id: sv(call.get("tool_call_id")).to_owned(),
                                name: sv(call.get("function_name")).to_owned(),
                                arguments,
                                output: String::new(),
                                is_error: false,
                            },
                            model.clone(),
                            at.clone(),
                        );
                    }
                }
                "system" => {
                    let results = step
                        .get("observation")
                        .and_then(|o| o.get("results"))
                        .and_then(Value::as_array);
                    for result in results.into_iter().flatten().filter_map(Value::as_object) {
                        let is_error = js::rec(result.get("extra"))
                            .is_some_and(|e| e.get("is_error") == Some(&Value::Bool(true)));
                        out.set_result(
                            sv(result.get("source_call_id")),
                            sv(result.get("content")),
                            is_error,
                        );
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn push_user(&mut self, text: String, images: Vec<Image>, left_out: usize, at: Option<String>) {
        if text.trim().is_empty() && images.is_empty() && left_out == 0 {
            return;
        }
        if let Some(Turn::User {
            text: last,
            images: last_images,
            images_left_out,
            ..
        }) = self.turns.last_mut()
        {
            if !text.trim().is_empty() {
                if !last.is_empty() {
                    last.push_str("\n\n");
                }
                last.push_str(&text);
            }
            last_images.extend(images);
            *images_left_out += left_out;
            return;
        }
        self.turns.push(Turn::User {
            text,
            images,
            images_left_out: left_out,
            at,
        });
    }

    fn push_assistant_text(&mut self, text: String, model: Option<String>, at: Option<String>) {
        if text.trim().is_empty() {
            return;
        }
        if let Some(Turn::Assistant {
            text: last,
            calls,
            model: last_model,
            ..
        }) = self.turns.last_mut()
            && calls.is_empty()
        {
            if !last.is_empty() {
                last.push_str("\n\n");
            }
            last.push_str(&text);
            if last_model.is_none() {
                *last_model = model;
            }
            return;
        }
        self.turns.push(Turn::Assistant {
            text,
            calls: Vec::new(),
            model,
            at,
        });
    }

    fn push_call(&mut self, call: ToolCall, model: Option<String>, at: Option<String>) {
        // A call after the results of the last turn's is a turn of its own,
        // as its model made it after reading them.
        if let Some(Turn::Assistant {
            calls,
            model: last_model,
            ..
        }) = self.turns.last_mut()
            && calls.iter().all(|c| c.output.is_empty())
        {
            calls.push(call);
            if last_model.is_none() {
                *last_model = model;
            }
            return;
        }
        self.turns.push(Turn::Assistant {
            text: String::new(),
            calls: vec![call],
            model,
            at,
        });
    }

    fn set_result(&mut self, id: &str, content: &str, is_error: bool) {
        for turn in self.turns.iter_mut().rev() {
            if let Turn::Assistant { calls, .. } = turn
                && let Some(call) = calls.iter_mut().find(|c| c.id == id && c.output.is_empty())
            {
                call.output = if content.is_empty() {
                    "(empty)".to_owned()
                } else {
                    content.to_owned()
                };
                call.is_error = is_error;
                return;
            }
        }
    }

    /// The conversation as every agent's session takes it: it starts with
    /// the user and ends with the assistant, the roles alternate, every
    /// call has a result, call ids and tool names are what every API
    /// accepts (and ids unique). Its content stays whole, however long:
    /// each agent compacts what its model's window cannot hold.
    pub fn normalized(mut self) -> Self {
        // Empty assistant turns go; then the same roles in a row merge.
        let mut turns: Vec<Turn> = Vec::new();
        for turn in self.turns.drain(..) {
            match (turns.last_mut(), turn) {
                (_, Turn::Assistant { text, calls, .. })
                    if text.trim().is_empty() && calls.is_empty() => {}
                (
                    Some(Turn::User {
                        text: last,
                        images: last_images,
                        images_left_out: last_left,
                        ..
                    }),
                    Turn::User {
                        text,
                        images,
                        images_left_out,
                        ..
                    },
                ) => {
                    if !text.is_empty() {
                        if !last.is_empty() {
                            last.push_str("\n\n");
                        }
                        last.push_str(&text);
                    }
                    last_images.extend(images);
                    *last_left += images_left_out;
                }
                (
                    Some(Turn::Assistant {
                        text: last,
                        calls: last_calls,
                        ..
                    }),
                    Turn::Assistant {
                        text,
                        calls,
                        model,
                        at,
                    },
                ) => {
                    if last_calls.is_empty() && !text.is_empty() {
                        if !last.is_empty() {
                            last.push_str("\n\n");
                        }
                        last.push_str(&text);
                        last_calls.extend(calls);
                    } else if last_calls.is_empty() {
                        last_calls.extend(calls);
                    } else {
                        turns.push(Turn::Assistant {
                            text,
                            calls,
                            model,
                            at,
                        });
                    }
                }
                (_, turn) => turns.push(turn),
            }
        }
        if turns.first().is_some_and(|t| !t.is_user()) {
            turns.insert(
                0,
                Turn::User {
                    text: EARLIER_LEFT_OUT.to_owned(),
                    images: Vec::new(),
                    images_left_out: 0,
                    at: turns.first().and_then(|t| t.at().map(str::to_owned)),
                },
            );
        }
        if turns.last().is_some_and(Turn::is_user) {
            let at = turns.last().and_then(|t| t.at().map(str::to_owned));
            turns.push(Turn::Assistant {
                text: UNANSWERED.to_owned(),
                calls: Vec::new(),
                model: None,
                at,
            });
        }
        let mut ids: HashSet<String> = HashSet::new();
        for (n, turn) in turns.iter_mut().enumerate() {
            match turn {
                Turn::User {
                    text,
                    images_left_out,
                    ..
                } => {
                    if *images_left_out > 0 {
                        let note = format!(
                            "[{} image{} attached here could not be carried over.]",
                            images_left_out,
                            if *images_left_out == 1 {
                                " was"
                            } else {
                                "s were"
                            }
                        );
                        if text.is_empty() {
                            *text = note;
                        } else {
                            text.push_str("\n\n");
                            text.push_str(&note);
                        }
                        *images_left_out = 0;
                    }
                    if text.is_empty() {
                        "(image)".clone_into(text);
                    }
                }
                Turn::Assistant { calls, .. } => {
                    for (k, call) in calls.iter_mut().enumerate() {
                        call.id = unique_id(&call.id, n, k, &mut ids);
                        call.name = clean_name(&call.name);
                        if !call.arguments.is_object() {
                            call.arguments = serde_json::json!({"value": call.arguments});
                        }
                        if call.output.is_empty() {
                            NO_RESULT.clone_into(&mut call.output);
                            call.is_error = true;
                        }
                    }
                }
            }
        }
        Transcript { turns }
    }

    /// The latest turns within `budget` characters, from a user turn on;
    /// and the turns left out before them.
    pub fn fit(self, budget: usize) -> (Transcript, Vec<Turn>) {
        let total: usize = self.turns.iter().map(Turn::weight).sum();
        if total <= budget {
            return (self, Vec::new());
        }
        let mut used = 0;
        let mut start = self.turns.len();
        for (index, turn) in self.turns.iter().enumerate().rev() {
            if used + turn.weight() > budget && start < self.turns.len() {
                break;
            }
            used += turn.weight();
            start = index;
        }
        // From a user turn: the first one at or after `start`, else the
        // last user turn (one exchange, whatever it weighs).
        let from = (start..self.turns.len())
            .find(|&i| self.turns[i].is_user())
            .or_else(|| self.turns.iter().rposition(Turn::is_user))
            .unwrap_or(0);
        let mut turns = self.turns;
        let kept = turns.split_off(from);
        (Transcript { turns: kept }, turns)
    }

    /// About how many tokens it takes in a model's window (a character
    /// of [`Turn::weight`] is a quarter of one): the usage a written
    /// session records, from which its agent knows to compact it.
    pub fn estimated_tokens(&self) -> usize {
        self.turns.iter().map(Turn::weight).sum::<usize>() / 4
    }

    /// The user's and the assistant's messages, for what a check compares.
    pub fn messages(&self) -> usize {
        self.turns.len()
    }

    /// Where the conversation left `agent` for another agent, `switches`
    /// switches ago (the switches since, as the work session counts
    /// them): the index of the user turn that opened the next agent's
    /// session, the continuation note from `agent` every switch sends
    /// first. Each switch's note is carried into every later session, so
    /// it is the `switches`-th note from the end, or an earlier one from
    /// `agent` where a switch sent more than one. None: the transcript
    /// does not reach back that far.
    pub fn left_at(&self, agent: &[&str], switches: usize) -> Option<usize> {
        if switches == 0 {
            return None;
        }
        let notes: Vec<(usize, &str)> = self
            .turns
            .iter()
            .enumerate()
            .filter_map(|(index, turn)| match turn {
                Turn::User { text, .. } => continuation_from(text).map(|from| (index, from)),
                Turn::Assistant { .. } => None,
            })
            .collect();
        let last = notes.len().checked_sub(switches)?;
        notes[..=last]
            .iter()
            .rev()
            .find(|(_, from)| agent.contains(from))
            .map(|(index, _)| *index)
    }
}

/// What the chat's notice of a switch's note says before the agent's
/// name (`shared/injectedMessage.ts`).
const CONTINUED_FROM: &str = "Continued from ";

/// What a switch's note said first, before Roamgate kept it a note in
/// the sessions it wrote: a session converted then holds it as the
/// user's plain text (`This conversation continues here from AGY.`).
const LEGACY_NOTE: &str = "This conversation continues here from ";

/// The agent a switch's note (`<roamgate-continuation from="claude"
/// from-name="Claude">`, as sent, or with its name only, as a transcript
/// read back carries it, or the plain text an older conversion left)
/// says the conversation came from, by its id or its name, when a user
/// turn starts with one (or has one after a message merged before it).
pub fn continuation_from(text: &str) -> Option<&str> {
    let open = format!("<{CONTINUATION_TAG} ");
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix(LEGACY_NOTE) {
        let end = rest.find(['.', ';', ','])?;
        return Some(&rest[..end]);
    }
    let at = if trimmed.starts_with(&open) {
        text.len() - trimmed.len()
    } else {
        text.find(&format!("\n\n{open}"))? + 2
    };
    let tag = &text[at + open.len()..];
    let tag = &tag[..tag.find('>')?];
    ["from=\"", "from-name=\""].iter().find_map(|attr| {
        let start = tag.find(attr)? + attr.len();
        tag[start..].split_once('"').map(|(value, _)| value)
    })
}

/// A tool name every API takes: `[A-Za-z0-9_-]`, 1 to 64 characters.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "tool".to_owned()
    } else {
        cleaned
    }
}

fn unique_id(id: &str, turn: usize, call: usize, seen: &mut HashSet<String>) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let mut out = if cleaned.is_empty() {
        format!("call_{turn}_{call}")
    } else {
        cleaned
    };
    if seen.contains(&out) {
        let mut n = 2;
        while seen.contains(&format!("{out}_{n}")) {
            n += 1;
        }
        out = format!("{out}_{n}");
    }
    seen.insert(out.clone());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(text: &str) -> Turn {
        Turn::User {
            text: text.into(),
            images: vec![],
            images_left_out: 0,
            at: None,
        }
    }

    fn said(text: &str) -> Turn {
        Turn::Assistant {
            text: text.into(),
            calls: vec![],
            model: None,
            at: None,
        }
    }

    #[test]
    fn a_trajectory_reads_as_turns_with_each_call_and_its_result() {
        let trajectory = json!({"steps": [
            {"source": "user", "message": "Fix it", "extra": {"uuid": "u1", "images": 2}},
            {"source": "agent", "message": "Reasoning", "reasoning_content": "secret plan"},
            {"source": "agent", "message": "Looking"},
            {"source": "agent", "message": "Tool call: Bash", "tool_calls": [{"tool_call_id": "t1", "function_name": "Bash", "arguments": {"command": "ls"}}]},
            {"source": "agent", "message": "Tool call: Read", "tool_calls": [{"tool_call_id": "t2", "function_name": "Read", "arguments": {"path": "a"}}]},
            {"source": "system", "observation": {"results": [{"source_call_id": "t1", "content": "a b"}]}},
            {"source": "system", "observation": {"results": [{"source_call_id": "t2", "content": "nope", "extra": {"is_error": true}}]}},
            {"source": "agent", "message": "Tool call: mcp:odd name", "tool_calls": [{"tool_call_id": "t1", "function_name": "mcp:odd name", "arguments": "{\"x\":1}"}]},
            {"source": "agent", "message": "Done"},
            {"source": "user", "message": "Thanks"},
        ]});
        let mut images = ImageMap::new();
        images.insert(
            "u1".into(),
            vec![Image {
                media_type: "image/png".into(),
                data: "AAAA".into(),
            }],
        );
        let t = Transcript::from_trajectory(&trajectory, &images).normalized();
        assert_eq!(t.turns.len(), 6);
        let Turn::User { text, images, .. } = &t.turns[0] else {
            panic!()
        };
        assert_eq!(images.len(), 1);
        assert!(text.contains("1 image was attached here could not be carried over"));
        let Turn::Assistant { text, calls, .. } = &t.turns[1] else {
            panic!()
        };
        assert_eq!(text, "Looking");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].output, "a b");
        assert!(calls[1].is_error);
        let Turn::Assistant { text, calls, .. } = &t.turns[2] else {
            panic!()
        };
        assert!(text.is_empty());
        // The same id again is made unique; the name is cleaned; the call
        // without a result says so.
        assert_eq!(calls[0].id, "t1_2");
        assert_eq!(calls[0].name, "mcp_odd_name");
        assert_eq!(calls[0].arguments, json!({"x": 1}));
        assert_eq!(calls[0].output, NO_RESULT);
        assert_eq!(t.turns[3], said("Done"));
        assert_eq!(t.turns[4], user("Thanks"));
        assert_eq!(t.turns[5], said(UNANSWERED));
        // Nothing of the reasoning.
        assert!(!serde_json::to_string(&t).unwrap().contains("secret plan"));
    }

    #[test]
    fn it_starts_with_the_user_and_merges_the_same_role_in_a_row() {
        let t = Transcript {
            turns: vec![said("a"), said("b"), user("c"), user("d"), said("e")],
        }
        .normalized();
        assert_eq!(
            t.turns,
            vec![
                user(EARLIER_LEFT_OUT),
                said("a\n\nb"),
                user("c\n\nd"),
                said("e")
            ]
        );
    }

    #[test]
    fn over_budget_it_keeps_the_latest_exchanges_from_a_user_turn() {
        let t = Transcript {
            turns: vec![
                user(&"a".repeat(100)),
                said(&"b".repeat(100)),
                user(&"c".repeat(100)),
                said(&"d".repeat(100)),
            ],
        };
        let (kept, dropped) = t.clone().fit(1000);
        assert_eq!(kept.turns.len(), 4);
        assert!(dropped.is_empty());
        let (kept, dropped) = t.clone().fit(250);
        assert_eq!(kept.turns.len(), 2);
        assert_eq!(dropped.len(), 2);
        assert!(kept.turns[0].is_user());
        // Even one exchange past the budget is kept whole.
        let (kept, _) = t.fit(10);
        assert_eq!(kept.turns.len(), 2);
    }

    #[test]
    fn long_messages_and_outputs_stay_whole() {
        let long = "x".repeat(500_000);
        let t = Transcript {
            turns: vec![
                user(&long),
                Turn::Assistant {
                    text: long.clone(),
                    calls: vec![ToolCall {
                        id: "t1".into(),
                        name: "Bash".into(),
                        arguments: json!({"command": "cat big"}),
                        output: long.clone(),
                        is_error: false,
                    }],
                    model: None,
                    at: None,
                },
            ],
        }
        .normalized();
        let Turn::User { text, .. } = &t.turns[0] else {
            panic!()
        };
        assert_eq!(text.len(), long.len());
        let Turn::Assistant { text, calls, .. } = &t.turns[1] else {
            panic!()
        };
        assert_eq!(text.len(), long.len());
        assert_eq!(calls[0].output.len(), long.len());
    }
}
