//! The history repo's file formats (history/format.ts; docs/ARCHITECTURE.md,
//! "History"):
//!
//! - structured data: JSON with every object's keys sorted, two-space
//!   indent, one trailing newline, no export timestamps ([`stable_json`],
//!   the Reviews export's own code);
//! - prose (Work item descriptions, review threads): Markdown after a YAML
//!   front matter holding what is not text, a thread's comments listed in
//!   it and their texts after `<!-- comment <id> -->` lines
//!   ([`render_doc`], [`parse_doc`]; FORMAT 1's one-line JSON headers are
//!   read by [`legacy`] to migrate them);
//! - logs: JSONL, one value per line ([`jsonl`]).

use std::sync::LazyLock;

use regex::Regex;
use roamgate_agents::js;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub use roamgate_mr_reviews::history::{sorted_keys, stable_json};

/// Values as JSONL: one compact JSON value per line, a trailing newline.
pub fn jsonl(values: &[Value]) -> String {
    if values.is_empty() {
        return String::new();
    }
    let mut out = values
        .iter()
        .map(js::stringify)
        .collect::<Vec<_>>()
        .join("\n");
    out.push('\n');
    out
}

/// JSONL read back: lines that do not parse are skipped.
pub fn parse_jsonl(text: &str) -> Vec<Value> {
    text.split('\n')
        .filter(|line| !js::trim(line).is_empty())
        // A torn last line, or a line written by hand.
        .filter_map(js::parse)
        .collect()
}

/// One part of a prose file: what is not the text, and the text.
#[derive(Debug, Clone, PartialEq)]
pub struct DocBlock {
    pub meta: Map<String, Value>,
    pub body: String,
}

impl DocBlock {
    pub fn new(meta: Map<String, Value>, body: impl Into<String>) -> Self {
        Self {
            meta,
            body: body.into(),
        }
    }
}

/// The keys a reader looks for first, in this order, at any depth; the
/// others follow sorted, then [`TAIL_KEYS`].
const HEAD_KEYS: &[&str] = &[
    "id",
    "kind",
    "project",
    "title",
    "state",
    "resolved",
    "author",
    "tags",
    "owner",
    "ask",
    "answers",
    "questions",
    "links",
    "review",
    "source",
    "sessionId",
    "anchor",
];
/// Who and when, then the escaped text and the parts, last.
const TAIL_KEYS: &[&str] = &["by", "createdAt", "updatedAt", "doneAt", "handedAt", "body"];

fn key_rank(key: &str, parts_key: Option<&str>) -> (usize, usize) {
    if let Some(at) = HEAD_KEYS.iter().position(|head| *head == key) {
        return (0, at);
    }
    if let Some(at) = TAIL_KEYS.iter().position(|tail| *tail == key) {
        return (2, at);
    }
    if Some(key) == parts_key {
        return (3, 0);
    }
    (1, 0)
}

/// A value with its objects' keys in the reading order: [`HEAD_KEYS`],
/// the others sorted, [`TAIL_KEYS`], then `parts_key` (top level only).
fn ordered(value: &Value, parts_key: Option<&str>) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| {
                key_rank(a, parts_key)
                    .cmp(&key_rank(b, parts_key))
                    .then_with(|| a.cmp(b))
            });
            Value::Object(
                keys.into_iter()
                    .map(|key| (key.clone(), ordered(&map[key], None)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(|item| ordered(item, None)).collect()),
        other => other.clone(),
    }
}

static PART_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[a-z][a-z0-9-]*$").unwrap());

/// `<!-- <tag> <id> -->`, the line that starts a part (the id when the
/// part has a plain one).
fn separator(tag: &str) -> Regex {
    Regex::new(&format!(
        "^<!-- {}(?: ([A-Za-z0-9._:-]+))? -->$",
        regex::escape(tag)
    ))
    .unwrap()
}

fn separator_line(tag: &str, meta: &Map<String, Value>) -> String {
    match meta.get("id").and_then(Value::as_str) {
        Some(id)
            if !id.is_empty()
                && !id.contains("--")
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-')) =>
        {
            format!("<!-- {tag} {id} -->")
        }
        _ => format!("<!-- {tag} -->"),
    }
}

/// The front matter's text: YAML, keys in the reading order, multi-line
/// texts as block scalars.
fn front_matter(meta: &Map<String, Value>, parts_key: Option<&str>) -> Result<String, String> {
    if meta.is_empty() {
        return Ok("{}\n".into());
    }
    serde_yaml::to_string(&ordered(&Value::Object(meta.clone()), parts_key))
        .map_err(|error| error.to_string())
}

/// A prose file: YAML front matter (`---` lines) holding what is not text,
/// then the text. A thread's comments (`parts`, with their tag) go in the
/// front matter as a list under `<tag>s`, their texts after the head's,
/// each after a `<!-- <tag> <id> -->` line, blank-line separated. A text
/// holding a line that reads as such a line goes in its own `body` key
/// instead, so every file parses back to the same blocks ([`parse_doc`]).
pub fn render_doc(head: &DocBlock, parts: Option<(&str, &[DocBlock])>) -> Result<String, String> {
    let mut header = head.meta.clone();
    let mut texts: Vec<(String, &str)> = Vec::new();
    let mut parts_key = None;
    let escape = |block: &DocBlock, meta: &mut Map<String, Value>, line: &Option<Regex>| {
        let in_header = line
            .as_ref()
            .is_some_and(|line| block.body.split('\n').any(|text| line.is_match(text)));
        if in_header {
            meta.insert("body".into(), Value::String(block.body.clone()));
        }
        in_header
    };
    let line = match parts {
        Some((tag, _)) => {
            if !PART_TAG.is_match(tag) {
                return Err(format!("bad tag {tag}"));
            }
            Some(separator(tag))
        }
        None => None,
    };
    let head_in_header = escape(head, &mut header, &line);
    if let Some((tag, blocks)) = parts {
        let key = format!("{tag}s");
        if header.contains_key(&key) {
            return Err(format!("the head already has {key}"));
        }
        let mut list = Vec::with_capacity(blocks.len());
        for block in blocks {
            let mut meta = block.meta.clone();
            let in_header = escape(block, &mut meta, &line);
            texts.push((
                separator_line(tag, &block.meta),
                if in_header { "" } else { &block.body },
            ));
            list.push(Value::Object(meta));
        }
        header.insert(key.clone(), Value::Array(list));
        parts_key = Some(key);
    }
    let mut out = format!(
        "---\n{}---\n{}\n",
        front_matter(&header, parts_key.as_deref())?,
        if head_in_header { "" } else { &head.body }
    );
    for (line, body) in texts {
        out.push_str(&format!("\n{line}\n{body}\n"));
    }
    Ok(out)
}

/// The front matter and the text after it; an error on a file without one.
fn split_front_matter(text: &str) -> Result<(&str, &str), String> {
    let rest = text
        .strip_prefix("---\n")
        .ok_or("a history file starts with its front matter")?;
    let mut at = 0;
    loop {
        if rest[at..].starts_with("---\n") {
            return Ok((&rest[..at], &rest[at + 4..]));
        }
        match rest[at..].find('\n') {
            Some(end) => at += end + 1,
            None => return Err("the front matter is not closed".into()),
        }
    }
}

/// A prose file read back: its head and, with their tag, its parts; an
/// error on a file it did not write.
pub fn parse_doc(text: &str, part: Option<&str>) -> Result<(DocBlock, Vec<DocBlock>), String> {
    if !text.ends_with('\n') {
        return Err("a history file ends with a newline".into());
    }
    let (yaml, after) = split_front_matter(text)?;
    let mut header = match serde_yaml::from_str::<Value>(yaml) {
        Ok(Value::Object(header)) => header,
        Ok(_) => return Err("the front matter is not a map".into()),
        Err(error) => return Err(format!("bad front matter: {error}")),
    };
    let after = after
        .strip_suffix('\n')
        .ok_or("a history file has a line after its front matter")?;
    let line = part.map(separator);
    let mut texts: Vec<(Option<String>, Vec<&str>)> = vec![(None, Vec::new())];
    for text in after.split('\n') {
        if let Some(found) = line.as_ref().and_then(|line| line.captures(text)) {
            texts.push((
                Some(found.get(1).map_or("", |id| id.as_str()).to_owned()),
                Vec::new(),
            ));
            continue;
        }
        texts.last_mut().expect("one text at least").1.push(text);
    }
    let count = texts.len();
    let mut bodies = Vec::with_capacity(count);
    for (index, (id, mut lines)) in texts.into_iter().enumerate() {
        // Every text but the last is followed by the blank separator line.
        if index + 1 < count {
            if lines.last() != Some(&"") {
                return Err("parts are separated by a blank line".into());
            }
            lines.pop();
        }
        bodies.push((id, lines.join("\n")));
    }
    let mut bodies = bodies.into_iter();
    let (_, head_body) = bodies.next().expect("one text at least");
    let mut parts = Vec::new();
    if let Some(tag) = part {
        let list = match header.shift_remove(&format!("{tag}s")) {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            Some(_) => return Err(format!("{tag}s is not a list")),
        };
        if list.len() != bodies.len() {
            return Err(format!(
                "{} {tag}s in the front matter, {} in the text",
                list.len(),
                bodies.len()
            ));
        }
        for (meta, (id, body)) in list.into_iter().zip(bodies) {
            let Value::Object(mut meta) = meta else {
                return Err(format!("a {tag} is not a map"));
            };
            if let Some(id) = id.filter(|id| !id.is_empty())
                && meta.get("id").and_then(Value::as_str) != Some(id.as_str())
            {
                return Err(format!("the {tag} {id} is not the front matter's"));
            }
            let body = match meta.shift_remove("body") {
                Some(Value::String(body)) => body,
                _ => body,
            };
            parts.push(DocBlock { meta, body });
        }
    }
    let body = match header.shift_remove("body") {
        Some(Value::String(body)) => body,
        _ => head_body,
    };
    Ok((DocBlock { meta: header, body }, parts))
}

/// The first layout's prose files (FORMAT 1), read only to migrate them.
pub mod legacy {
    use super::*;

    /// One part of a FORMAT 1 prose file: its tag, its header, its text.
    #[derive(Debug, Clone, PartialEq)]
    pub struct LegacyBlock {
        pub tag: String,
        pub meta: Map<String, Value>,
        pub body: String,
    }

    /// `^<!-- roamgate:([a-z][a-z0-9-]*) (\{.*\}) -->$`, `.` as
    /// JavaScript's (no line terminator).
    static MARKER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("^<!-- roamgate:([a-z][a-z0-9-]*) (\\{[^\n\r\u{2028}\u{2029}]*\\}) -->$")
            .unwrap()
    });

    /// A FORMAT 1 prose file (each part a `<!-- roamgate:<tag> {json} -->`
    /// line, then its text) read back into its parts; an error on a file
    /// it did not write.
    pub fn parse_doc_v1(text: &str) -> Result<Vec<LegacyBlock>, String> {
        let Some(text) = text.strip_suffix('\n') else {
            return Err("a history file ends with a newline".into());
        };
        let mut blocks: Vec<(String, Map<String, Value>, Vec<&str>)> = Vec::new();
        for line in text.split('\n') {
            if let Some(marker) = MARKER.captures(line) {
                let bad = || format!("bad header: {}", js::head16(line, 80));
                let meta = match js::parse(&marker[2]) {
                    Some(Value::Object(meta)) => meta,
                    _ => return Err(bad()),
                };
                blocks.push((marker[1].to_owned(), meta, Vec::new()));
                continue;
            }
            let Some(current) = blocks.last_mut() else {
                return Err("text before the first header".into());
            };
            current.2.push(line);
        }
        let count = blocks.len();
        let mut out = Vec::with_capacity(count);
        for (index, (tag, mut meta, mut lines)) in blocks.into_iter().enumerate() {
            if index + 1 < count {
                if lines.last() != Some(&"") {
                    return Err("blocks are separated by a blank line".into());
                }
                lines.pop();
            }
            let body = match meta.shift_remove("body") {
                Some(Value::String(body)) => body,
                _ => lines.join("\n"),
            };
            out.push(LegacyBlock { tag, meta, body });
        }
        Ok(out)
    }

    /// A FORMAT 1 Work item or thread file in the current layout, checked
    /// to read back to the same fields and texts; None for a file that is
    /// neither.
    pub fn migrate_doc(text: &str) -> Option<Result<String, String>> {
        let blocks = parse_doc_v1(text).ok()?;
        let mut blocks = blocks.into_iter();
        let head = blocks.next()?;
        let rest: Vec<LegacyBlock> = blocks.collect();
        let part = match head.tag.as_str() {
            "item" if rest.is_empty() => None,
            "thread" if rest.iter().all(|block| block.tag == "comment") => Some("comment"),
            _ => return None,
        };
        let head = DocBlock::new(head.meta, head.body);
        let parts: Vec<DocBlock> = rest
            .into_iter()
            .map(|block| DocBlock::new(block.meta, block.body))
            .collect();
        Some((|| {
            let text = render_doc(&head, part.map(|tag| (tag, parts.as_slice())))?;
            let (back, back_parts) = parse_doc(&text, part)?;
            if back != head || back_parts != parts {
                return Err("the migrated file does not read back the same".into());
            }
            Ok(text)
        })())
    }
}

/// `/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,119}$/`.
fn plain_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let ok = |byte: &u8, dot: bool| {
        byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-' || (dot && *byte == b'.')
    };
    !bytes.is_empty()
        && bytes.len() <= 120
        && ok(&bytes[0], false)
        && bytes[1..].iter().all(|byte| ok(byte, true))
}

/// A store's id as a file name: kept when it is plain (letters, digits,
/// dot, dash, underscore, not starting with a dot), else a readable part
/// and a short hash, so two ids never share a name.
pub fn file_name_of(id: &str) -> String {
    if plain_id(id) {
        return id.to_owned();
    }
    // id.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^[.-]+/, "")
    let mut plain = String::new();
    let mut in_run = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            plain.push(c);
            in_run = false;
        } else if !in_run {
            plain.push('-');
            in_run = true;
        }
    }
    let plain = plain.trim_start_matches(['.', '-']);
    let hash = format!("{:x}", Sha256::digest(id.as_bytes()));
    let head: String = plain.chars().take(60).collect();
    format!(
        "{}-{}",
        if head.is_empty() { "id" } else { &head },
        &hash[..12]
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn meta(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn round_trip(head: &DocBlock, parts: &[DocBlock]) -> (DocBlock, Vec<DocBlock>) {
        let text = render_doc(head, Some(("comment", parts))).unwrap();
        parse_doc(&text, Some("comment")).unwrap()
    }

    #[test]
    fn jsonl_writes_one_value_per_line_and_reads_back_skipping_torn_lines() {
        let values = vec![json!({"a": 1}), json!({"b": "x\ny"})];
        assert_eq!(jsonl(&values), "{\"a\":1}\n{\"b\":\"x\\ny\"}\n");
        assert_eq!(parse_jsonl(&format!("{}{{\"torn", jsonl(&values))), values);
        assert_eq!(jsonl(&[]), "");
    }

    #[test]
    fn a_prose_file_reads_back_to_the_same_blocks() {
        let head = DocBlock::new(meta(json!({"id": "t1", "resolved": false})), "# Title");
        let parts = vec![
            DocBlock::new(meta(json!({"id": "c1", "author": "you"})), "Hello\n\nworld"),
            DocBlock::new(meta(json!({"id": "c2"})), ""),
            DocBlock::new(meta(json!({"id": "c3"})), "ends with a newline\n"),
            DocBlock::new(meta(json!({"id": "c4"})), "\n\nleading blank lines"),
            DocBlock::new(
                meta(json!({"author": "no id"})),
                "---\nnot front matter\n---",
            ),
        ];
        assert_eq!(round_trip(&head, &parts), (head.clone(), parts));
        assert_eq!(round_trip(&head, &[]), (head, Vec::new()));
    }

    #[test]
    fn fields_and_texts_of_any_shape_read_back_the_same() {
        let tricky = json!({
            "id": "a96ac00655c1f4a9",
            "title": "Café: \"quotes\", 'single', a --> b, # not a comment, key: value",
            "ask": "Line one\n\n  indented line two\ntrailing spaces   \n",
            "answers": [],
            "tags": [],
            "links": [{"kind": "commit", "sha": "6e9e22fd84", "subject": "Ünïcödé ✓ 日本語 🎉"}],
            "owner": {"session": "desktop/w35:p1"},
            "questions": 2,
            "resolved": true,
            "none": null,
            "float": 1.5,
            "numberish": "0012",
            "boolish": "yes",
            "nullish": "null",
            "dateish": "2026-12-08",
            "empty": "",
            "spaces": "  lead and trail  ",
            "dashes": "---",
            "only newline": "\n",
            "tab": "a\tb",
            "crlf": "a\r\nb",
            "control": "bell \u{7}",
            "createdAt": "2026-12-08T14:53:52.518Z",
        });
        let descriptions = [
            "",
            "One line",
            "# Heading\n\n---\n\nAfter a rule\n---\n",
            "<!-- comment c1 -->\nlooks like a part",
            "ends with blank lines\n\n\n",
            "  indented first line\n- list",
        ];
        for description in descriptions {
            let head = DocBlock::new(meta(tricky.clone()), description);
            let text = render_doc(&head, None).unwrap();
            assert!(text.starts_with("---\nid: a96ac00655c1f4a9\n"), "{text}");
            assert_eq!(parse_doc(&text, None).unwrap(), (head.clone(), Vec::new()));
            let parts = vec![DocBlock::new(meta(tricky.clone()), description)];
            assert_eq!(round_trip(&head, &parts), (head, parts));
        }
    }

    #[test]
    fn the_front_matter_is_yaml_in_reading_order_with_block_texts() {
        let text = render_doc(
            &DocBlock::new(
                meta(json!({
                    "updatedAt": "2026-12-08T16:38:53.945Z",
                    "zeta": 1,
                    "title": "a --> b",
                    "links": [{"subject": "S", "sha": "abc", "kind": "commit"}],
                    "ask": "two\nlines",
                    "id": "x1",
                    "alpha": true,
                })),
                "Body",
            ),
            None,
        )
        .unwrap();
        assert_eq!(
            text,
            "---\nid: x1\ntitle: a --> b\nask: |-\n  two\n  lines\nlinks:\n- kind: commit\n  sha: abc\n  subject: S\nalpha: true\nzeta: 1\nupdatedAt: 2026-12-08T16:38:53.945Z\n---\nBody\n"
        );
    }

    #[test]
    fn a_thread_lists_its_comments_in_the_front_matter_and_their_texts_after_it() {
        let text = render_doc(
            &DocBlock::new(meta(json!({"id": "t1", "kind": "discussion"})), "# Title"),
            Some((
                "comment",
                &[
                    DocBlock::new(meta(json!({"id": "c1", "author": "you"})), "First"),
                    DocBlock::new(meta(json!({"id": "c2", "author": "claude"})), "Second"),
                ],
            )),
        )
        .unwrap();
        assert_eq!(
            text,
            "---\nid: t1\nkind: discussion\ncomments:\n- id: c1\n  author: you\n- id: c2\n  author: claude\n---\n# Title\n\n<!-- comment c1 -->\nFirst\n\n<!-- comment c2 -->\nSecond\n"
        );
    }

    #[test]
    fn a_text_holding_a_part_like_line_is_kept_in_its_front_matter() {
        let body = "before\n<!-- comment c9 -->\nafter";
        let head = DocBlock::new(meta(json!({"id": "t1"})), body);
        let parts = vec![
            DocBlock::new(meta(json!({"id": "c1"})), body),
            DocBlock::new(meta(json!({"id": "c2"})), "next"),
        ];
        let text = render_doc(&head, Some(("comment", &parts))).unwrap();
        assert_eq!(
            text.split('\n')
                .filter(|line| line.starts_with("<!--"))
                .count(),
            2
        );
        assert_eq!(parse_doc(&text, Some("comment")).unwrap(), (head, parts));
        // An item has no parts: its description is never moved.
        let item = DocBlock::new(meta(json!({"id": "i1"})), body);
        let text = render_doc(&item, None).unwrap();
        assert!(text.ends_with(&format!("---\n{body}\n")));
        assert_eq!(parse_doc(&text, None).unwrap().0, item);
    }

    #[test]
    fn a_file_roamgate_did_not_write_is_refused() {
        assert!(parse_doc("no header\n", None).is_err());
        assert!(parse_doc("---\nid: x\n---\nno newline", None).is_err());
        assert!(parse_doc("---\nid: x\nnot closed\n", None).is_err());
        assert!(parse_doc("---\n- 1\n---\n\n", None).is_err());
        assert!(parse_doc("<!-- roamgate:item {} -->\n\n", None).is_err());
        // Two texts for one comment.
        assert!(
            parse_doc(
                "---\ncomments:\n- id: c1\n---\n\n\n<!-- comment c1 -->\na\n\n<!-- comment c2 -->\nb\n",
                Some("comment")
            )
            .is_err()
        );
        // A text under another comment's id.
        assert!(
            parse_doc(
                "---\ncomments:\n- id: c1\n---\n\n\n<!-- comment c2 -->\na\n",
                Some("comment")
            )
            .is_err()
        );
    }

    #[test]
    fn a_format_1_file_migrates_to_front_matter_with_every_field() {
        let item = "<!-- roamgate:item {\"ask\":\"Two\\nlines\",\"id\":\"i1\",\"links\":[{\"kind\":\"commit\",\"sha\":\"abc\"}],\"tags\":[],\"title\":\"a --\\u003e b\"} -->\nThe description\n\nwith a blank line\n";
        let migrated = legacy::migrate_doc(item).unwrap().unwrap();
        assert_eq!(
            migrated,
            "---\nid: i1\ntitle: a --> b\ntags: []\nask: |-\n  Two\n  lines\nlinks:\n- kind: commit\n  sha: abc\n---\nThe description\n\nwith a blank line\n"
        );
        let thread = "<!-- roamgate:thread {\"id\":\"t1\",\"resolved\":true} -->\n# Title\n\n<!-- roamgate:comment {\"author\":\"you\",\"id\":\"c1\"} -->\nHello\n\n<!-- roamgate:comment {\"author\":\"claude\",\"body\":\"x\\n<!-- roamgate:comment {} -->\",\"id\":\"c2\"} -->\n\n";
        let migrated = legacy::migrate_doc(thread).unwrap().unwrap();
        let (head, parts) = parse_doc(&migrated, Some("comment")).unwrap();
        let old = legacy::parse_doc_v1(thread).unwrap();
        assert_eq!(
            (head.meta, head.body),
            (old[0].meta.clone(), old[0].body.clone())
        );
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].body, "x\n<!-- roamgate:comment {} -->");
        assert_eq!(parts[1].meta, old[2].meta);
        // Not a prose file of the history: left alone.
        assert!(legacy::migrate_doc("# plain\n").is_none());
        assert!(legacy::migrate_doc(&migrated).is_none());
    }

    #[test]
    fn ids_become_file_names_that_never_collide() {
        assert_eq!(file_name_of("8a057f17bc9203bc"), "8a057f17bc9203bc");
        assert_eq!(file_name_of("roamgate"), "roamgate");
        let odd = file_name_of("a/b");
        assert!(
            Regex::new("^a-b-[0-9a-f]{12}$").unwrap().is_match(&odd),
            "{odd}"
        );
        assert_ne!(odd, file_name_of("a:b"));
        assert!(
            Regex::new("^id-[0-9a-f]{12}$")
                .unwrap()
                .is_match(&file_name_of(".."))
        );
        assert!(file_name_of(".hidden").starts_with("hidden-"));
    }
}
