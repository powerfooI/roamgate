//! A step's description from the design files (`bridge.work.import_docs`,
//! `step_texts`): each existing item that is a step of an imported
//! feature or RFC gets the parts of those files that are about it, after
//! its own text, under a marker that a rerun replaces.
//!
//! The parts are found by the step's decision links (the decision's
//! block), its review threads on a design file (the decision or section
//! the thread is on), its file links' labels (a heading reading so), and
//! the code words of its title (`h264parse`): a heading naming one, a
//! decision mentioning it, a table row mentioning it.

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use super::{DocImport, normal, parse_decisions};
use crate::model::{WORK_DESCRIPTION_CHARS, WorkItem, WorkLink};
use crate::store::{Params, WorkResult};

/// Where the parts brought from the design files start; a rerun replaces
/// everything from it on.
pub const MARK: &str = "<!-- roamgate-import: from the design files, replaced by each import -->";

/// The longest part brought in.
const PART_CHARS: usize = 8000;

static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*$").unwrap());
static DECISION_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*(D\d+)\b").unwrap());
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9_]*[A-Za-z0-9]").unwrap());
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9a-f]{8}\b").unwrap());
static NOT_NOW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bnot now\b|\bsuperseded\b").unwrap());

/// A step's description, as the import leaves it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepText {
    pub item: String,
    pub title: String,
    /// append, replace, unchanged, or none (nothing found).
    pub action: String,
    /// The parts brought in: `<file> § <heading>`.
    pub sources: Vec<String>,
    /// Lines of those parts that say it is not now or superseded.
    pub flags: Vec<String>,
}

struct Section {
    level: usize,
    heading: String,
    start: usize,
    end: usize,
}

/// A design file, read.
struct Doc {
    path: String,
    lines: Vec<String>,
    sections: Vec<Section>,
    text: String,
}

impl Doc {
    fn read(dir: &Path, path: &str) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join(path)).ok()?;
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let mut heads: Vec<(usize, usize, String)> = Vec::new();
        let mut fence = false;
        for (at, line) in lines.iter().enumerate() {
            if line.trim_start().starts_with("```") {
                fence = !fence;
                continue;
            }
            if !fence && let Some(found) = HEADING.captures(line) {
                heads.push((at, found[1].len(), clean(&found[2])));
            }
        }
        let sections = heads
            .iter()
            .enumerate()
            .map(|(index, (start, level, heading))| {
                let end = heads[index + 1..]
                    .iter()
                    .find(|(_, other, _)| other <= level)
                    .map_or(lines.len(), |(at, _, _)| *at);
                Section {
                    level: *level,
                    heading: heading.clone(),
                    start: *start,
                    end,
                }
            })
            .collect();
        Some(Self {
            path: path.to_owned(),
            lines,
            sections,
            text,
        })
    }

    /// The innermost section holding a line.
    fn section_at(&self, line: usize) -> Option<&Section> {
        self.sections
            .iter()
            .filter(|section| section.level > 1 && section.start <= line && line < section.end)
            .max_by_key(|section| section.level)
    }

    fn body(&self, section: &Section) -> String {
        self.lines[section.start + 1..section.end].join("\n")
    }

    fn enclosing(&self, line: usize) -> String {
        self.section_at(line)
            .map_or_else(|| self.path.clone(), |section| section.heading.clone())
    }

    /// A table row's lines: the table's head, its rule, the row.
    fn table_row(&self, at: usize) -> String {
        let mut head = at;
        while head > 0 && self.lines[head - 1].trim_start().starts_with('|') {
            head -= 1;
        }
        let mut out = Vec::new();
        if head < at {
            out.push(self.lines[head].clone());
        }
        if head + 1 < at {
            out.push(self.lines[head + 1].clone());
        }
        out.push(self.lines[at].clone());
        out.join("\n")
    }
}

static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*|__|[*`]").unwrap());

/// A heading's words: its marks gone, its number kept.
fn clean(text: &str) -> String {
    MARKS
        .replace_all(text, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn cut(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= PART_CHARS {
        return text.to_owned();
    }
    format!(
        "{}\n\n(cut here: the rest is in the file)",
        text.chars().take(PART_CHARS).collect::<String>()
    )
}

/// The parts found for a step, in order, each once.
#[derive(Default)]
struct Parts {
    seen: HashSet<(String, String)>,
    out: Vec<(String, String, String)>,
}

impl Parts {
    fn add(&mut self, file: &str, heading: &str, body: String) {
        if body.trim().is_empty() || !self.seen.insert((file.to_owned(), heading.to_owned())) {
            return;
        }
        self.out
            .push((file.to_owned(), heading.to_owned(), cut(&body)));
    }
}

/// The code words of a title that a file writes as code (`` `h264parse` ``).
fn tokens(title: &str, docs: &[&Doc]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in WORD.find_iter(title) {
        let word = found.as_str();
        if word.len() < 3 || out.iter().any(|each| each == word) {
            continue;
        }
        let coded = format!("`{word}`");
        if docs.iter().any(|doc| doc.text.contains(&coded)) {
            out.push(word.to_owned());
        }
    }
    out
}

fn heading_names(heading: &str, word: &str) -> bool {
    heading
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|each| each == word)
}

impl DocImport<'_> {
    /// The design file a link's path names, relative to the repository,
    /// when it is one of its Markdown files.
    pub(super) fn design_path(&self, path: &str, root: Option<&str>) -> Option<String> {
        let dir = normal(&self.dir.to_string_lossy());
        let full = super::link_path(path, root, &dir);
        let relative = full.strip_prefix(&format!("{dir}/"))?.to_owned();
        (relative.ends_with(".md") && self.dir.join(&relative).is_file()).then_some(relative)
    }

    /// Brings the design files' parts into each step's description.
    pub(super) async fn step_texts(
        &self,
        steps: &[(String, Vec<String>)],
    ) -> WorkResult<Vec<StepText>> {
        let dir = normal(&self.dir.to_string_lossy());
        let mut out = Vec::new();
        for (id, files) in steps {
            let Some(step) = self.service.read(|store| store.item(id).cloned()) else {
                continue;
            };
            out.push(self.step_text(&dir, &step, files).await?);
        }
        Ok(out)
    }

    async fn step_text(
        &self,
        dir: &str,
        step: &WorkItem,
        files: &[String],
    ) -> WorkResult<StepText> {
        let mut paths: Vec<String> = files.to_vec();
        let mut decisions: Vec<(String, String)> = Vec::new();
        let mut labels: Vec<(String, String)> = Vec::new();
        let mut threads: Vec<(String, String)> = Vec::new();
        for link in &step.links {
            match link {
                WorkLink::Decision { path, id } => {
                    if let Some(path) = self.design_path(path, None) {
                        decisions.push((path.clone(), id.clone()));
                        paths.push(path);
                    }
                }
                WorkLink::File {
                    path, root, label, ..
                } => {
                    if let Some(path) = self.design_path(path, root.as_deref()) {
                        if let Some(label) = label {
                            labels.push((path.clone(), label.clone()));
                        }
                        paths.push(path);
                    }
                }
                WorkLink::Review {
                    id,
                    thread: Some(thread),
                } => threads.push((id.clone(), thread.clone())),
                _ => {}
            }
        }
        // Its threads on a design file's review: the part each is on.
        let mut anchors: Vec<(String, Value)> = Vec::new();
        if let Ok(reviews) = self.service.reviews() {
            for (review, thread) in &threads {
                let Ok(Some(snapshot)) = reviews.get(review).await else {
                    continue;
                };
                if normal(&snapshot.session.root) != dir {
                    continue;
                }
                let Some(found) = snapshot.threads.iter().find(|each| each.id == *thread) else {
                    continue;
                };
                let Some(path) = found.anchor.get("path").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(path) = self.design_path(path, Some(dir)) {
                    paths.push(path.clone());
                    anchors.push((path, found.anchor.clone()));
                }
            }
        }
        let mut seen = HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        let docs: Vec<Doc> = paths
            .iter()
            .filter_map(|path| Doc::read(&self.dir, path))
            .collect();
        let doc = |path: &str| docs.iter().find(|doc| doc.path == path);
        let mut parts = Parts::default();
        let decision_part = |parts: &mut Parts, doc: &Doc, id: &str| {
            if let Some(decision) = parse_decisions(&doc.text)
                .into_iter()
                .find(|decision| decision.id == id)
            {
                parts.add(&doc.path, &decision.quote, decision.question);
            }
        };
        for (path, id) in &decisions {
            if let Some(doc) = doc(path) {
                decision_part(&mut parts, doc, id);
            }
        }
        for (path, anchor) in &anchors {
            let Some(doc) = doc(path) else { continue };
            let text = anchor.get("text").and_then(Value::as_str).unwrap_or("");
            if let Some(found) = DECISION_ID.captures(text) {
                decision_part(&mut parts, doc, &found[1]);
                continue;
            }
            let first = text.lines().next().unwrap_or("").trim();
            let line = anchor
                .get("line")
                .and_then(Value::as_u64)
                .map(|line| line.saturating_sub(1) as usize)
                .or_else(|| {
                    (!first.is_empty())
                        .then(|| doc.lines.iter().position(|line| line.contains(first)))
                        .flatten()
                });
            if let Some(line) = line {
                // The decision the line is in, else its section.
                let line = line.min(doc.lines.len().saturating_sub(1));
                let section = doc.section_at(line);
                let start = section.map_or(0, |section| section.start);
                let id = doc.lines[start..=line]
                    .iter()
                    .rev()
                    .find_map(|each| super::decision_start(each));
                match (id, section) {
                    (Some(id), _) => decision_part(&mut parts, doc, &id),
                    (None, Some(section)) => {
                        parts.add(&doc.path, &section.heading, doc.body(section));
                    }
                    _ => {}
                }
            }
        }
        for (path, label) in &labels {
            let Some(doc) = doc(path) else { continue };
            let label = clean(label.trim_start_matches("Plan:").trim()).to_lowercase();
            if label.is_empty() || label == "tracking file" {
                continue;
            }
            for section in doc.sections.iter().filter(|section| section.level > 1) {
                if section.heading.to_lowercase().contains(&label) {
                    parts.add(&doc.path, &section.heading, doc.body(section));
                }
            }
        }
        let read: Vec<&Doc> = docs.iter().collect();
        let words = tokens(&step.title, &read);
        for doc in &docs {
            for word in &words {
                let coded = format!("`{word}`");
                for section in doc.sections.iter().filter(|section| section.level > 1) {
                    if heading_names(&section.heading, word) {
                        parts.add(&doc.path, &section.heading, doc.body(section));
                    }
                }
                for decision in parse_decisions(&doc.text) {
                    if decision.question.contains(&coded) {
                        parts.add(&doc.path, &decision.quote, decision.question);
                    }
                }
                for (at, line) in doc.lines.iter().enumerate() {
                    if line.trim_start().starts_with('|') && line.contains(&coded) {
                        let heading = format!("{} (table: {word})", doc.enclosing(at));
                        parts.add(&doc.path, &heading, doc.table_row(at));
                    }
                }
            }
        }
        let flags: Vec<String> = parts
            .out
            .iter()
            .flat_map(|(file, heading, body)| {
                body.lines()
                    .filter(|line| NOT_NOW.is_match(line))
                    .filter(|line| {
                        words.is_empty() || words.iter().any(|word| line.contains(word.as_str()))
                    })
                    .map(move |line| {
                        format!(
                            "{file} § {heading}: {}",
                            crate::text::one_line(line.trim(), 200)
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let sources: Vec<String> = parts
            .out
            .iter()
            .map(|(file, heading, _)| format!("{file} § {heading}"))
            .collect();
        let current = self.current_text(step).await?;
        let own = current
            .split(MARK)
            .next()
            .unwrap_or("")
            .trim_end()
            .to_owned();
        let mut action = if parts.out.is_empty() {
            "none"
        } else if current.contains(MARK) {
            "replace"
        } else {
            "append"
        };
        let next = if parts.out.is_empty() {
            own.clone()
        } else {
            let block: Vec<String> = parts
                .out
                .iter()
                .map(|(file, heading, body)| format!("## From {file} § {heading}\n\n{body}"))
                .collect();
            let joined = format!("{own}\n\n{MARK}\n\n{}", block.join("\n\n"));
            joined.chars().take(WORK_DESCRIPTION_CHARS).collect()
        };
        if parts.out.is_empty() && !current.contains(MARK) {
            action = "none";
        } else if next.trim() == current.trim() {
            action = "unchanged";
        } else if !self.dry_run && !next.trim().is_empty() {
            let mut params = Params::new();
            params.insert("item".into(), json!(step.id));
            params.insert("text".into(), json!(next));
            self.service.update(&params, &self.meta()).await?;
        }
        Ok(StepText {
            item: step.id.clone(),
            title: step.title.clone(),
            action: action.into(),
            sources,
            flags,
        })
    }

    /// An item's description as it reads now.
    async fn current_text(&self, item: &WorkItem) -> WorkResult<String> {
        Ok(self
            .service
            .threads(&item.id, false)
            .await?
            .and_then(|snapshot| {
                crate::shared::work_description_thread(&snapshot.threads, &item.created_at)
                    .and_then(|thread| thread.comments.first())
                    .map(|comment| comment.body.clone())
            })
            .unwrap_or_default())
    }
}

/// The items a tracking file names by id (`45153edb`).
pub fn ids_named(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in ID.find_iter(text) {
        let id = found.as_str().to_owned();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}
