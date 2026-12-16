//! A design repository's documents moved onto the board, once
//! (`bridge.work.import_docs`; docs/ARCHITECTURE.md, "Importing a design
//! repository"):
//!
//! - each RFC, `rfcs/NNNN-*.md` (not `0000-template.md`) and
//!   `rfcs/closed/NNNN-*.md` (done, tagged `closed`), becomes an item
//!   titled `RFC-NNNN: <title>`, tagged `rfc`, `rfc-NNNN` and the
//!   project's tags its title names, its description the RFC's text. Its
//!   state comes from its `Status:` line (accepted, implemented, superseded:
//!   done; else open, or For you when decisions wait). Each open decision
//!   (`- [ ] **Dn. ...**`, or a `### Dn. ...` section with no `Answered`
//!   line) becomes a thread on its part; an answered one stays in the text
//!   as it reads, and a thread on its part comes in resolved. The RFC's item
//!   gets an item link to each item that points to its file (a decision or
//!   a file link): the work it waits for. An item named in `wait_on_rfc`
//!   (`{rfc path: [item, ...]}`) asks the RFC's questions itself: it waits
//!   for the RFC's item instead, its ask dropped. An item named in
//!   `rfc_items` (`{rfc path: item}`) already is the RFC: it becomes its
//!   item (its title, tags, source and description the RFC's).
//! - each tracking file, `gst2-*.md` at the top (`<prefix>*.md` for
//!   another prefix), moves into its feature's item: the item linking the
//!   file, else the only item of its worktree (a branch or file link in
//!   `<dir>/<stem>`, its workspace's tag, or the file as its source); with
//!   none or several, a new item is the feature, and the others are its
//!   steps: each gets a `part` link to the feature. An item's description before the move stays after the
//!   file's text.
//! - `features` (`{file: item}`) names a tracking file's feature item where
//!   the board's links do not.
//! - `states` (`{file: open | done}`) sets the state of the items the import
//!   makes (an RFC's, a new feature's), on a rerun too.
//!
//! Idempotent: an RFC's item is found again by its source
//! (`rfcs/NNNN-....md`), a new feature's by its file's name, a thread by the
//! words it is on. `dry_run` answers the plan and writes nothing. Every
//! write goes through the [`WorkService`], as the project's coordinator
//! when it has one (so the items are its, and nothing is told to it).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::model::{WorkItem, WorkLink, WorkProject, limits};
use crate::service::{WorkMeta, WorkService};
use crate::shared::work_project_family;
use crate::store::{Params, WorkError, WorkResult};
use crate::text::{read_words, slice_utf16};

mod steps;
pub use steps::StepText;

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

re!(RFC_FILE, r"^(\d{4})-[A-Za-z0-9._-]+\.md$");
re!(H1, r"(?m)^#\s+(.+?)\s*$");
re!(
    RFC_PREFIX,
    r"^RFC[- ]?(\d{4})\s*(?:[:\-\u{2013}\u{2014}.]\s*)?"
);
re!(STATUS, r"(?m)^\s*(?:-\s*)?\*\*Status:?\*\*:?\s*(.*)$");
re!(
    CHECKED,
    r"^(\s*)[-*+]\s+\[([ xX])\]\s+\*\*(D\d+)\b([^*]*)\*\*(.*)$"
);
re!(HEADING, r"^(#{2,6})\s+(D\d+)\b[.:)]?\s*(.*?)\s*$");
re!(ANY_HEADING, r"^(#{1,6})\s");
re!(ANSWERED, r"(?i)^\s*>\s*\*\*\s*(?:answered|decided)");
// A decision stated as taken: `**D1. ...**` opening a paragraph, or
// `- **D1:** ...` in a list (no box to tick).
re!(STATED, r"^(\s*)([-*+]\s+)?\*\*(D\d+)[.:]");
re!(WS, r"\s+");
// The limit on an agent's new items: "add the next one in 12 s".
re!(WAIT_SECONDS, r"too many new items.* in (\d+) s\b");

/// A decision of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    /// `D3`.
    pub id: String,
    /// The words of its part (its line or heading, as they read).
    pub quote: String,
    /// What its thread asks.
    pub question: String,
    pub decided: bool,
}

/// An RFC, read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RfcDoc {
    pub number: String,
    /// Its path under the repository (`rfcs/0054-....md`).
    pub path: String,
    pub title: String,
    /// Its `Status:` line, as written.
    pub status: Option<String>,
    pub text: String,
    pub decisions: Vec<Decision>,
    /// In `rfcs/closed/`: withdrawn, superseded or rejected.
    pub closed: bool,
}

/// The decision a line starts (a box, a section, a stated one), if any.
fn decision_start(line: &str) -> Option<String> {
    if let Some(found) = CHECKED.captures(line) {
        return Some(found[3].to_owned());
    }
    if let Some(found) = HEADING.captures(line) {
        return Some(found[2].to_owned());
    }
    STATED.captures(line).map(|found| found[3].to_owned())
}

fn clean_line(text: &str) -> String {
    WS.replace_all(text.trim(), " ").into_owned()
}

/// The first heading's words.
fn heading_of(text: &str) -> Option<String> {
    H1.captures(text).map(|found| clean_line(&found[1]))
}

/// A decision's part, as a thread on it quotes it.
fn quote_of(line: &str) -> String {
    clean_line(&read_words(line))
}

/// The longest question a decision's thread asks.
const QUESTION_CHARS: usize = 4000;

/// A question as a thread asks it: the decision's own text, its options
/// with it, cut only when very long.
fn question_of(lines: &[String]) -> String {
    let out = lines.join("\n").trim().to_owned();
    if out.chars().count() > QUESTION_CHARS {
        format!(
            "{}...",
            out.chars().take(QUESTION_CHARS).collect::<String>()
        )
    } else {
        out
    }
}

re!(ITEM_MARK, r"^\s*[-*+]\s+\[[ xX]\]\s+");
re!(ITEM_BULLET, r"^\s*[-*+]\s+");

/// A checklist item's lines as a text of its own: its mark gone, its
/// continuation lines brought back to the margin.
fn item_lines(lines: &[&str], indent: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if index == 0 {
            out.push(ITEM_MARK.replace(line, "").into_owned());
            continue;
        }
        let spaces = line.len() - line.trim_start_matches(' ').len();
        out.push(line[spaces.min(indent + 2)..].to_owned());
    }
    out
}

/// A decision section's lines as a text: its heading in bold, its body.
fn section_lines(heading: &str, body: &[&str]) -> Vec<String> {
    let mut out = vec![
        format!("**{}**", heading.trim_start_matches('#').trim()),
        String::new(),
    ];
    out.extend(
        body.iter()
            .skip_while(|line| line.trim().is_empty())
            .map(|line| (*line).to_owned()),
    );
    out
}

/// A stated decision's lines: a list item's (deeper lines after it), or
/// its paragraph (up to a blank line); where they end.
fn stated_end(lines: &[&str], index: usize, indent: usize, listed: bool) -> usize {
    let mut end = index + 1;
    while end < lines.len() {
        let next = lines[end];
        if next.trim().is_empty() {
            break;
        }
        if listed && next.len() - next.trim_start().len() <= indent {
            break;
        }
        if !listed && (ANY_HEADING.is_match(next) || STATED.is_match(next)) {
            break;
        }
        end += 1;
    }
    end
}

/// The decisions of a document: its checklist (`- [ ] **Dn. ...**`), its
/// decision sections (`### Dn. ...`, answered when a quote says so), and
/// the decisions it states as taken (`**Dn. ...**` opening a paragraph,
/// `- **Dn:** ...`; those only for an id the others do not have): the
/// first of each id, in the text's order.
pub fn parse_decisions(text: &str) -> Vec<Decision> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<(usize, Decision)> = Vec::new();
    let mut stated: Vec<(usize, Decision)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut fence = false;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if line.trim_start().starts_with("```") {
            fence = !fence;
            index += 1;
            continue;
        }
        if fence {
            index += 1;
            continue;
        }
        if let Some(found) = CHECKED.captures(line) {
            let indent = found[1].len();
            let id = found[3].to_owned();
            let mut end = index + 1;
            while end < lines.len() {
                let next = lines[end];
                let deeper = next.len() - next.trim_start().len() > indent;
                if next.trim().is_empty() {
                    // A blank line inside the item when it goes on deeper.
                    if lines
                        .get(end + 1)
                        .is_some_and(|after| after.len() - after.trim_start().len() > indent)
                    {
                        end += 1;
                        continue;
                    }
                    break;
                }
                if !deeper {
                    break;
                }
                end += 1;
            }
            if seen.insert(id.clone()) {
                // The bold words, or the whole line when they are only
                // the id: a quote has to be found once in the text.
                let bold = if found[4]
                    .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
                    .is_empty()
                {
                    format!("{}{}{}", &found[3], &found[4], &found[5])
                } else {
                    format!("{}{}", &found[3], &found[4])
                };
                out.push((
                    index,
                    Decision {
                        id,
                        quote: quote_of(&bold),
                        question: question_of(&item_lines(&lines[index..end], indent)),
                        decided: &found[2] != " ",
                    },
                ));
            }
            index = end;
            continue;
        }
        if let Some(found) = HEADING.captures(line) {
            let level = found[1].len();
            let id = found[2].to_owned();
            let mut end = index + 1;
            let mut inner_fence = false;
            while end < lines.len() {
                let next = lines[end];
                if next.trim_start().starts_with("```") {
                    inner_fence = !inner_fence;
                }
                if !inner_fence
                    && let Some(heading) = ANY_HEADING.captures(next)
                    && heading[1].len() <= level
                {
                    break;
                }
                end += 1;
            }
            let body = &lines[index + 1..end];
            if seen.insert(id.clone()) {
                out.push((
                    index,
                    Decision {
                        id,
                        quote: quote_of(line),
                        question: question_of(&section_lines(line, body)),
                        decided: body.iter().any(|line| ANSWERED.is_match(line)),
                    },
                ));
            }
            index = end;
            continue;
        }
        if let Some(found) = STATED.captures(line) {
            let indent = found[1].len();
            let listed = found.get(2).is_some();
            let end = stated_end(&lines, index, indent, listed);
            let first = line.trim_start();
            let first = if listed {
                ITEM_BULLET.replace(first, "").into_owned()
            } else {
                first.to_owned()
            };
            let question = if listed {
                let mut question = item_lines(&lines[index..end], indent);
                question[0] = ITEM_BULLET.replace(&question[0], "").into_owned();
                question
            } else {
                lines[index..end]
                    .iter()
                    .map(|line| (*line).to_owned())
                    .collect()
            };
            stated.push((
                index,
                Decision {
                    id: found[3].to_owned(),
                    quote: quote_of(&first),
                    question: question_of(&question),
                    decided: true,
                },
            ));
            index = end;
            continue;
        }
        index += 1;
    }
    for (index, decision) in stated {
        if seen.insert(decision.id.clone()) {
            out.push((index, decision));
        }
    }
    out.sort_by_key(|(index, _)| *index);
    out.into_iter().map(|(_, decision)| decision).collect()
}

/// An RFC's file read: None for a file that is not one.
pub fn parse_rfc(path: &str, text: &str) -> Option<RfcDoc> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let number = RFC_FILE.captures(name)?[1].to_owned();
    if number == "0000" {
        return None;
    }
    let heading = heading_of(text).unwrap_or_else(|| name.trim_end_matches(".md").to_owned());
    let bare = RFC_PREFIX.replace(&heading, "").trim().to_owned();
    let bare = if bare.is_empty() { heading } else { bare };
    let title = slice_utf16(&format!("RFC-{number}: {bare}"), limits::TITLE_CHARS).to_owned();
    let status = STATUS
        .captures(text)
        .map(|found| clean_line(&found[1]))
        .filter(|status| !status.is_empty());
    Some(RfcDoc {
        number,
        path: path.to_owned(),
        title,
        status,
        text: text.trim().to_owned(),
        decisions: parse_decisions(text),
        closed: path.contains("/closed/"),
    })
}

/// Whether a status line says the RFC is settled (accepted, implemented,
/// superseded, rejected, withdrawn): its first word.
pub fn status_settled(status: &str) -> bool {
    let first = status
        .trim_start_matches(['(', '*', ' '])
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or("")
        .to_lowercase();
    matches!(
        first.as_str(),
        "accepted" | "implemented" | "superseded" | "rejected" | "withdrawn" | "done"
    )
}

/// What a document's item will be, or is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Planned {
    /// The file, under the repository.
    pub file: String,
    pub title: String,
    /// add, update, or unchanged (a dry run's guess is add or update).
    pub action: String,
    /// The item, when it exists (after a run: always).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    pub state: String,
    pub tags: Vec<String>,
    /// The open decisions, threads on their parts.
    pub open: Vec<String>,
    /// The decisions answered in the text.
    pub decided: Vec<String>,
    /// An RFC's: the items that point to its file, which it got an item
    /// link to (it needs them). A feature's: its steps, each given a
    /// `part` link to it.
    pub linked: Vec<String>,
    /// Threads made on its parts (after a run): open ones, for its open
    /// decisions.
    pub threads: usize,
    /// Resolved threads made on its answered decisions' parts (after a run).
    pub resolved: usize,
    /// The items that wait for it now, their asks dropped (`wait_on_rfc`).
    pub waits: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What an import did, or would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Imported {
    pub dry_run: bool,
    pub rfcs: Vec<Planned>,
    pub tracking: Vec<Planned>,
    /// The steps' descriptions, the design files' parts about each added.
    pub steps: Vec<StepText>,
    pub problems: Vec<String>,
}

fn normal(path: &str) -> String {
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    format!("/{}", out.join("/"))
}

/// A link's path made absolute: relative to its root, else the repository.
fn link_path(path: &str, root: Option<&str>, dir: &str) -> String {
    if path.starts_with('/') || Path::new(path).is_absolute() {
        return normal(path);
    }
    normal(&format!("{}/{path}", root.unwrap_or(dir)))
}

/// Whether an item points to `file` (absolute) through a decision or file
/// link.
fn points_to(item: &WorkItem, file: &str, dir: &str) -> bool {
    item.links.iter().any(|link| match link {
        WorkLink::Decision { path, .. } => link_path(path, None, dir) == file,
        WorkLink::File { path, root, .. } => link_path(path, root.as_deref(), dir) == file,
        _ => false,
    })
}

/// Whether an item belongs to a worktree folder (absolute).
fn of_worktree(item: &WorkItem, worktree: &str, stem: &str, dir: &str) -> bool {
    let under = |path: &str| path == worktree || path.starts_with(&format!("{worktree}/"));
    item.tags.iter().any(|tag| *tag == format!("ws:{stem}"))
        || item.source.as_deref().is_some_and(|source| {
            source == format!("{stem}.md") || source == format!("done/{stem}.md")
        })
        || item.links.iter().any(|link| match link {
            WorkLink::Branch {
                root: Some(root), ..
            } => under(&normal(root)),
            WorkLink::Commit {
                root: Some(root), ..
            } => under(&normal(root)),
            WorkLink::File { path, root, .. } => {
                root.as_deref().is_some_and(|root| under(&normal(root)))
                    || under(&link_path(path, root.as_deref(), dir))
            }
            _ => false,
        })
}

fn has_part_link(item: &WorkItem, id: &str) -> bool {
    item.links
        .iter()
        .any(|link| matches!(link, WorkLink::Part { id: each } if each == id))
}

fn has_item_link(item: &WorkItem, id: &str) -> bool {
    item.links
        .iter()
        .any(|link| matches!(link, WorkLink::Item { id: each } if each == id))
}

/// A thread's text for an open decision.
fn decision_question(decision: &Decision) -> String {
    if decision.decided {
        return format!(
            "{}\n\n(Imported with the document: decided, as the text says.)",
            decision.question
        );
    }
    format!(
        "{}\n\n(Imported with the document: answer here, and the text is revised to say what was decided.)",
        decision.question
    )
}

/// The states `states` may set.
const SETTABLE_STATES: [&str; 2] = ["open", "done"];

fn ask_of(open: &[String]) -> String {
    let list = open.join(", ");
    slice_utf16(
        &format!(
            "Answer the open decision{} {list}: each is a thread on its part of the text.",
            if open.len() == 1 { "" } else { "s" }
        ),
        limits::ASK_CHARS,
    )
    .to_owned()
}

/// The import: `dir` the repository, `project` the board's project.
pub struct DocImport<'a> {
    pub service: &'a WorkService,
    pub project: WorkProject,
    pub dir: PathBuf,
    /// The tracking files' prefix (`gst2-`).
    pub prefix: String,
    pub rfcs: bool,
    pub tracking: bool,
    pub dry_run: bool,
    /// The state of an item the import makes, by its file.
    pub states: HashMap<String, String>,
    /// Items that wait for an RFC's item, their asks dropped: (item id,
    /// the RFC's path).
    pub wait_on_rfc: Vec<(String, String)>,
    /// Items that already are an RFC, by its path: they become its item.
    pub rfc_items: HashMap<String, String>,
    /// A tracking file's feature item, by the file's name, where the
    /// board's links do not say it.
    pub features: HashMap<String, String>,
    /// Whether the steps get the design files' parts about them.
    pub step_texts: bool,
}

impl DocImport<'_> {
    fn meta(&self) -> WorkMeta {
        let mut meta = WorkMeta::agent(
            "Claude",
            self.project
                .coordinator
                .as_ref()
                .map(|coordinator| coordinator.session.clone()),
        );
        meta.summary = Some("imported from the design repository".into());
        meta
    }

    fn items(&self) -> Vec<WorkItem> {
        self.service.read(|store| {
            let family = work_project_family(store.projects(), &self.project.id);
            store
                .items()
                .iter()
                .filter(|item| family.contains(&item.project))
                .cloned()
                .collect()
        })
    }

    fn tags_for(&self, fixed: &[String], title: &str) -> Vec<String> {
        let mut tags: Vec<String> = fixed.to_vec();
        for tag in self.service.auto_tags(&self.project, title) {
            if tags.len() >= limits::TAGS_PER_ITEM {
                break;
            }
            if !tags.contains(&tag) && !tag.starts_with("rfc-") && tag != "rfcs" {
                tags.push(tag);
            }
        }
        tags
    }

    fn files(&self, problems: &mut Vec<String>) -> (Vec<RfcDoc>, Vec<(String, String)>) {
        let mut rfcs = Vec::new();
        if self.rfcs {
            for folder in ["rfcs", "rfcs/closed"] {
                let entries = match std::fs::read_dir(self.dir.join(folder)) {
                    Ok(entries) => entries,
                    Err(error)
                        if folder == "rfcs/closed"
                            && error.kind() == std::io::ErrorKind::NotFound =>
                    {
                        continue;
                    }
                    Err(error) => {
                        problems.push(format!("{folder}/: {error}"));
                        continue;
                    }
                };
                let mut names: Vec<String> = entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().is_file())
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                for name in names {
                    if !RFC_FILE.is_match(&name) || name.starts_with("0000-") {
                        continue;
                    }
                    let path = format!("{folder}/{name}");
                    match std::fs::read_to_string(self.dir.join(&path)) {
                        Ok(text) => match parse_rfc(&path, &text) {
                            Some(rfc) => rfcs.push(rfc),
                            None => problems.push(format!("{path}: not an RFC")),
                        },
                        Err(error) => problems.push(format!("{path}: {error}")),
                    }
                }
            }
        }
        let mut tracking = Vec::new();
        if self.tracking {
            match std::fs::read_dir(&self.dir) {
                Ok(entries) => {
                    let mut names: Vec<String> = entries
                        .filter_map(Result::ok)
                        .filter(|entry| entry.path().is_file())
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .filter(|name| name.starts_with(&self.prefix) && name.ends_with(".md"))
                        .collect();
                    names.sort();
                    for name in names {
                        match std::fs::read_to_string(self.dir.join(&name)) {
                            Ok(text) => tracking.push((name, text)),
                            Err(error) => problems.push(format!("{name}: {error}")),
                        }
                    }
                }
                Err(error) => problems.push(format!("{}: {error}", self.dir.display())),
            }
        }
        (rfcs, tracking)
    }

    fn set_param(params: &mut Params, key: &str, value: Value) {
        params.insert(key.into(), value);
    }

    /// Adds an item, waiting out the board's limit on an agent's new items
    /// (so many a minute) when it says to.
    async fn add(&self, params: &Params) -> WorkResult<WorkItem> {
        let mut tries = 0;
        loop {
            match self.service.add(params, &self.meta()).await {
                Err(error) if tries < 5 => match WAIT_SECONDS.captures(&error.message) {
                    Some(found) => {
                        tries += 1;
                        let seconds: u64 = found[1].parse().unwrap_or(60);
                        tokio::time::sleep(std::time::Duration::from_secs(seconds.min(120) + 1))
                            .await;
                    }
                    None => return Err(error),
                },
                other => return other,
            }
        }
    }

    /// Adds an item with its description: an item added done keeps none,
    /// so a done one's is written after.
    async fn add_described(&self, params: &Params) -> WorkResult<String> {
        let id = self.add(params).await?.id;
        if params.get("state") == Some(&json!("done"))
            && let Some(text) = params.get("text")
        {
            let mut write = Params::new();
            Self::set_param(&mut write, "item", json!(id));
            Self::set_param(&mut write, "text", text.clone());
            self.service.update(&write, &self.meta()).await?;
        }
        Ok(id)
    }

    /// Adds the decisions' threads, an answered one's resolved; how many
    /// were made, open and resolved.
    async fn threads(&self, item: &str, decisions: &[Decision]) -> WorkResult<(usize, usize)> {
        let meta = self.meta();
        let (mut open, mut resolved) = (0, 0);
        for decision in decisions {
            let Some(thread) = self
                .service
                .comment_on_part(item, &decision.quote, &decision_question(decision), &meta)
                .await?
            else {
                continue;
            };
            if decision.decided {
                self.service.resolve_thread(&thread.id).await?;
                resolved += 1;
            } else {
                open += 1;
            }
        }
        Ok((open, resolved))
    }

    /// `item` waits for the RFC's item `rfc`, its ask dropped: out of For
    /// you and Verify, into open.
    async fn wait_on(&self, item: &str, rfc: &str) -> WorkResult<()> {
        let Some(waiting) = self.service.read(|store| store.item(item).cloned()) else {
            return Err(WorkError::not_found(format!("no work item {item}")));
        };
        let mut params = Params::new();
        Self::set_param(&mut params, "item", json!(waiting.id));
        if !has_item_link(&waiting, rfc) {
            Self::set_param(
                &mut params,
                "add_links",
                json!([{"kind": "item", "id": rfc}]),
            );
        }
        if matches!(waiting.state.as_str(), "you" | "verify") {
            Self::set_param(&mut params, "state", json!("open"));
        }
        if params.len() > 1 {
            self.service.update(&params, &self.meta()).await?;
        }
        Ok(())
    }

    /// The state `states` sets for a file, when it does.
    fn state_of(&self, file: &str) -> Option<&str> {
        self.states.get(file).map(String::as_str)
    }

    /// Gives `item` an item link to each of `to` (what it waits for: its
    /// steps, the items that point to it), within the links an item holds.
    async fn link_from(&self, item: &str, to: &[String]) -> (Vec<String>, Option<String>) {
        let mut added = Vec::new();
        let mut left = Vec::new();
        for id in to {
            let held = self
                .service
                .read(|store| store.item(item).map(|item| item.links.len()))
                .unwrap_or(0);
            if held >= limits::LINKS_PER_ITEM {
                left.push(format!(
                    "{id}: an item holds {} links",
                    limits::LINKS_PER_ITEM
                ));
                continue;
            }
            let mut params = Params::new();
            Self::set_param(&mut params, "item", json!(item));
            Self::set_param(
                &mut params,
                "add_links",
                json!([{"kind": "item", "id": id}]),
            );
            match self.service.update(&params, &self.meta()).await {
                Ok(_) => added.push(id.clone()),
                Err(error) => left.push(format!("{id}: {}", error.message)),
            }
        }
        let note = (!left.is_empty()).then(|| format!("not linked: {}", left.join("; ")));
        (added, note)
    }

    /// Makes each of `steps` part of the feature `feature` (a `part` link
    /// on the step); what could not be, said.
    async fn part_of(&self, steps: &[String], feature: &str) -> Option<String> {
        let mut refused = Vec::new();
        for step in steps {
            let mut params = Params::new();
            Self::set_param(&mut params, "item", json!(step));
            Self::set_param(
                &mut params,
                "add_links",
                json!([{"kind": "part", "id": feature}]),
            );
            let full = self
                .service
                .read(|store| store.item(step).map(|item| item.links.len()))
                .unwrap_or(0)
                >= limits::LINKS_PER_ITEM;
            if full {
                refused.push(format!("{step}: its links are full"));
            } else if let Err(error) = self.service.update(&params, &self.meta()).await {
                refused.push(format!("{step}: {}", error.message));
            }
        }
        (!refused.is_empty()).then(|| format!("not made steps: {}", refused.join("; ")))
    }

    async fn rfc(&self, rfc: &RfcDoc, items: &[WorkItem]) -> WorkResult<Planned> {
        let file = normal(&self.dir.join(&rfc.path).to_string_lossy());
        let found = items
            .iter()
            .find(|item| item.source.as_deref() == Some(rfc.path.as_str()))
            .cloned();
        // An item that already is the RFC (`rfc_items`): it becomes its item.
        let adopted = found
            .is_none()
            .then(|| {
                self.rfc_items
                    .get(&rfc.path)
                    .and_then(|id| items.iter().find(|item| item.id == *id).cloned())
            })
            .flatten();
        let existing = found.or_else(|| adopted.clone());
        let open: Vec<String> = rfc
            .decisions
            .iter()
            .filter(|decision| !decision.decided)
            .map(|decision| decision.id.clone())
            .collect();
        let decided: Vec<String> = rfc
            .decisions
            .iter()
            .filter(|decision| decision.decided)
            .map(|decision| decision.id.clone())
            .collect();
        let state = if let Some(state) = self.state_of(&rfc.path) {
            state
        } else if rfc.closed || rfc.status.as_deref().is_some_and(status_settled) {
            "done"
        } else if !open.is_empty() {
            "you"
        } else {
            "open"
        };
        let handed: HashSet<&str> = self
            .wait_on_rfc
            .iter()
            .map(|(item, _)| item.as_str())
            .collect();
        let waits: Vec<String> = self
            .wait_on_rfc
            .iter()
            .filter(|(_, path)| *path == rfc.path)
            .map(|(item, _)| item.clone())
            .collect();
        let mut fixed = vec!["rfc".to_owned(), format!("rfc-{}", rfc.number)];
        if rfc.closed {
            fixed.push("closed".into());
        }
        let tags = self.tags_for(&fixed, &rfc.title);
        let mut planned = Planned {
            file: rfc.path.clone(),
            title: rfc.title.clone(),
            action: match (&adopted, &existing) {
                (Some(_), _) => "adopt",
                (None, Some(_)) => "update",
                (None, None) => "add",
            }
            .into(),
            item: existing.as_ref().map(|item| item.id.clone()),
            state: match (&existing, self.state_of(&rfc.path)) {
                (None, _) => state.to_owned(),
                (Some(_), Some(state)) => state.to_owned(),
                (Some(item), None) => item.state.clone(),
            },
            tags: existing
                .as_ref()
                .map_or(tags.clone(), |item| item.tags.clone()),
            open: open.clone(),
            decided,
            linked: items
                .iter()
                .filter(|item| Some(&item.id) != existing.as_ref().map(|each| &each.id))
                .filter(|item| points_to(item, &file, &self.dir.to_string_lossy()))
                .filter(|item| !handed.contains(item.id.as_str()))
                // One needing an item that will need the RFC: a loop.
                .filter(|item| !waits.iter().any(|waiting| has_item_link(item, waiting)))
                // One waiting for the RFC already: never both ways.
                .filter(|item| {
                    existing
                        .as_ref()
                        .is_none_or(|existing| !has_item_link(item, &existing.id))
                })
                .filter(|item| {
                    existing
                        .as_ref()
                        .is_none_or(|existing| !has_item_link(existing, &item.id))
                })
                .map(|item| item.id.clone())
                .collect(),
            threads: 0,
            resolved: 0,
            waits,
            note: None,
        };
        if let Some(adopted) = &adopted {
            let mut tags = fixed.clone();
            for tag in &adopted.tags {
                if tags.len() < limits::TAGS_PER_ITEM && !tags.contains(tag) {
                    tags.push(tag.clone());
                }
            }
            planned.title = rfc.title.clone();
            planned.state = state.to_owned();
            planned.tags = tags;
        }
        if self.dry_run {
            return Ok(planned);
        }
        let mut params = Params::new();
        let id = match &existing {
            Some(existing) => {
                Self::set_param(&mut params, "item", json!(existing.id));
                Self::set_param(&mut params, "text", json!(rfc.text));
                if adopted.is_some() {
                    // Named, tagged and found again as the RFC; its ask
                    // the RFC's open decisions.
                    Self::set_param(&mut params, "title", json!(rfc.title));
                    Self::set_param(&mut params, "source", json!(rfc.path));
                    Self::set_param(&mut params, "tags", json!(planned.tags));
                    Self::set_param(&mut params, "state", json!(state));
                    if state == "you" {
                        Self::set_param(&mut params, "ask", json!(ask_of(&open)));
                        Self::set_param(&mut params, "answers", json!([]));
                    }
                } else if let Some(state) = self.state_of(&rfc.path)
                    && state != existing.state
                {
                    Self::set_param(&mut params, "state", json!(state));
                }
                self.service.update(&params, &self.meta()).await?;
                existing.id.clone()
            }
            None => {
                Self::set_param(&mut params, "project", json!(self.project.id));
                Self::set_param(&mut params, "title", json!(rfc.title));
                Self::set_param(&mut params, "source", json!(rfc.path));
                Self::set_param(&mut params, "tags", json!(tags));
                Self::set_param(&mut params, "state", json!(state));
                Self::set_param(&mut params, "text", json!(rfc.text));
                if state == "you" {
                    Self::set_param(&mut params, "ask", json!(ask_of(&open)));
                }
                self.add_described(&params).await?
            }
        };
        planned.item = Some(id.clone());
        (planned.threads, planned.resolved) = self.threads(&id, &rfc.decisions).await?;
        // The items handed over first: a link that would loop with them
        // is left out, and said.
        for waiting in &planned.waits {
            self.wait_on(waiting, &id).await?;
        }
        let wanted = std::mem::take(&mut planned.linked);
        (planned.linked, planned.note) = self.link_from(&id, &wanted).await;
        Ok(planned)
    }

    async fn tracking_file(
        &self,
        name: &str,
        text: &str,
        items: &[WorkItem],
        claimed: &mut HashSet<String>,
    ) -> WorkResult<Planned> {
        let dir = self.dir.to_string_lossy().into_owned();
        let file = normal(&format!("{dir}/{name}"));
        let stem = name.trim_end_matches(".md");
        let worktree = normal(&format!("{dir}/{stem}"));
        let rfc_items: HashSet<&str> = items
            .iter()
            .filter(|item| item.tags.iter().any(|tag| tag == "rfc"))
            .map(|item| item.id.as_str())
            .collect();
        let candidates: Vec<&WorkItem> = items
            .iter()
            .filter(|item| !rfc_items.contains(item.id.as_str()))
            .filter(|item| {
                points_to(item, &file, &dir)
                    || of_worktree(item, &worktree, stem, &dir)
                    || item.source.as_deref() == Some(name)
            })
            .collect();
        // The feature: the item linking the file (an open one first), the
        // one made by an earlier run, else the worktree's only item.
        let mut linking: Vec<&&WorkItem> = candidates
            .iter()
            .filter(|item| points_to(item, &file, &dir) || item.source.as_deref() == Some(name))
            .collect();
        linking.sort_by_key(|item| item.state == "done");
        // The item `features` names for the file wins.
        let named = self
            .features
            .get(name)
            .and_then(|id| items.iter().find(|item| item.id == *id).cloned());
        let feature: Option<WorkItem> = named.or_else(|| {
            linking
                .first()
                .map(|item| (**item).clone())
                .or_else(|| (candidates.len() == 1).then(|| candidates[0].clone()))
        });
        let steps: Vec<String> = candidates
            .iter()
            .filter(|item| Some(&item.id) != feature.as_ref().map(|feature| &feature.id))
            // A step already, or one the feature needs: never a loop.
            .filter(|item| {
                feature.as_ref().is_none_or(|feature| {
                    !has_part_link(item, &feature.id) && !has_item_link(feature, &item.id)
                })
            })
            .map(|item| item.id.clone())
            .collect();
        let decisions = parse_decisions(text);
        let heading = heading_of(text).unwrap_or_else(|| stem.to_owned());
        let title = slice_utf16(&heading, limits::TITLE_CHARS).to_owned();
        let all_done = !candidates.is_empty() && candidates.iter().all(|item| item.state == "done");
        let state = match self.state_of(name) {
            Some(state) => state,
            None if all_done => "done",
            None => "open",
        };
        // A feature the import made: `states` sets its state again.
        let restate = feature
            .as_ref()
            .filter(|feature| feature.source.as_deref() == Some(name))
            .and_then(|feature| self.state_of(name).filter(|state| *state != feature.state));
        let tags = self.tags_for(&["feature".into()], &title);
        let mut planned = Planned {
            file: name.to_owned(),
            title: feature
                .as_ref()
                .map_or(title.clone(), |feature| feature.title.clone()),
            action: if feature.is_some() { "update" } else { "add" }.into(),
            item: feature.as_ref().map(|feature| feature.id.clone()),
            state: restate.map(str::to_owned).unwrap_or_else(|| {
                feature
                    .as_ref()
                    .map_or(state.to_owned(), |feature| feature.state.clone())
            }),
            tags: feature
                .as_ref()
                .map_or(tags.clone(), |feature| feature.tags.clone()),
            open: decisions
                .iter()
                .filter(|decision| !decision.decided)
                .map(|decision| decision.id.clone())
                .collect(),
            decided: decisions
                .iter()
                .filter(|decision| decision.decided)
                .map(|decision| decision.id.clone())
                .collect(),
            linked: steps,
            threads: 0,
            resolved: 0,
            waits: Vec::new(),
            note: None,
        };
        if self.dry_run {
            return Ok(planned);
        }
        let body = text.trim();
        let id = match &feature {
            Some(feature) => {
                let before = self
                    .service
                    .threads(&feature.id, false)
                    .await?
                    .and_then(|snapshot| {
                        crate::shared::work_description_thread(
                            &snapshot.threads,
                            &feature.created_at,
                        )
                        .and_then(|thread| thread.comments.first())
                        .map(|comment| comment.body.clone())
                    })
                    .unwrap_or_default();
                let before = before.trim();
                let description = if before.contains(body) {
                    before.to_owned()
                } else if before.is_empty() {
                    body.to_owned()
                } else if claimed.contains(&feature.id) {
                    // Two files of one feature (its worktrees'): one after the other.
                    planned.note = Some("another tracking file's feature: its text follows".into());
                    format!("{before}\n\n---\n\n{body}")
                } else {
                    planned.note =
                        Some("its description before the import follows the file's text".into());
                    format!(
                        "{body}\n\n---\n\n## The item's description before {name} moved in\n\n{before}"
                    )
                };
                let mut params = Params::new();
                Self::set_param(&mut params, "item", json!(feature.id));
                Self::set_param(&mut params, "text", json!(description));
                if let Some(state) = restate {
                    Self::set_param(&mut params, "state", json!(state));
                }
                // Linked to its file, so a rerun finds it without `features`.
                if !points_to(feature, &file, &dir) && feature.links.len() < limits::LINKS_PER_ITEM
                {
                    Self::set_param(
                        &mut params,
                        "add_links",
                        json!([{"kind": "file", "path": name, "root": dir, "label": "Tracking file"}]),
                    );
                }
                self.service.update(&params, &self.meta()).await?;
                feature.id.clone()
            }
            None => {
                let mut params = Params::new();
                Self::set_param(&mut params, "project", json!(self.project.id));
                Self::set_param(&mut params, "title", json!(title));
                Self::set_param(&mut params, "source", json!(name));
                Self::set_param(
                    &mut params,
                    "links",
                    json!([{"kind": "file", "path": name, "root": dir, "label": "Tracking file"}]),
                );
                Self::set_param(&mut params, "tags", json!(tags));
                Self::set_param(&mut params, "state", json!(state));
                Self::set_param(&mut params, "text", json!(body));
                self.add_described(&params).await?
            }
        };
        planned.item = Some(id.clone());
        claimed.insert(id.clone());
        (planned.threads, planned.resolved) = self.threads(&id, &decisions).await?;
        if let Some(note) = self.part_of(&planned.linked, &id).await {
            planned.note = Some(match planned.note.take() {
                Some(before) => format!("{before}; {note}"),
                None => note,
            });
        }
        Ok(planned)
    }

    /// Runs the import (or plans it, dry).
    pub async fn run(&self) -> WorkResult<Imported> {
        let mut out = Imported {
            dry_run: self.dry_run,
            ..Imported::default()
        };
        let (rfcs, tracking) = self.files(&mut out.problems);
        for (item, path) in &self.wait_on_rfc {
            if !rfcs.iter().any(|rfc| rfc.path == *path) {
                out.problems
                    .push(format!("wait_on_rfc: {item} names {path}, not an RFC here"));
            }
        }
        for (name, item) in &self.features {
            if !tracking.iter().any(|(file, _)| file == name) {
                out.problems.push(format!(
                    "features: {item} names {name}, not a tracking file here"
                ));
            }
        }
        for (path, item) in &self.rfc_items {
            if !rfcs.iter().any(|rfc| rfc.path == *path) {
                out.problems
                    .push(format!("rfc_items: {item} names {path}, not an RFC here"));
            }
        }
        for rfc in &rfcs {
            if rfc.text.chars().count() > crate::model::WORK_DESCRIPTION_CHARS {
                out.problems
                    .push(format!("{}: too long for a description", rfc.path));
                continue;
            }
            if rfc.status.is_none() {
                out.problems.push(format!(
                    "{}: no Status line; its state is from its decisions",
                    rfc.path
                ));
            }
            let items = self.items();
            match self.rfc(rfc, &items).await {
                Ok(planned) => out.rfcs.push(planned),
                Err(error) => out
                    .problems
                    .push(format!("{}: {}", rfc.path, error.message)),
            }
        }
        let mut claimed = HashSet::new();
        for (name, text) in &tracking {
            let items = self.items();
            match self.tracking_file(name, text, &items, &mut claimed).await {
                Ok(planned) => out.tracking.push(planned),
                Err(error) => out.problems.push(format!("{name}: {}", error.message)),
            }
        }
        if self.step_texts {
            let steps = self.steps_of(&out, &tracking);
            match self.step_texts(&steps).await {
                Ok(steps) => out.steps = steps,
                Err(error) => out.problems.push(format!("step texts: {}", error.message)),
            }
        }
        Ok(out)
    }

    /// The existing items that are steps of what was imported, each with
    /// the design files to look in: a feature's steps (its `part` links,
    /// the ids its tracking file names) in the file and the files the
    /// feature links; the items an RFC's item needs, in the RFC.
    fn steps_of(
        &self,
        out: &Imported,
        tracking: &[(String, String)],
    ) -> Vec<(String, Vec<String>)> {
        let items = self.items();
        let imported: HashSet<&str> = out
            .rfcs
            .iter()
            .chain(&out.tracking)
            .filter_map(|planned| planned.item.as_deref())
            .collect();
        let made = |item: &WorkItem| {
            item.source.as_deref().is_some_and(|source| {
                out.rfcs
                    .iter()
                    .chain(&out.tracking)
                    .any(|planned| planned.file == source)
            })
        };
        let mut steps: Vec<(String, Vec<String>)> = Vec::new();
        let mut add = |id: &str, files: &[String]| {
            if imported.contains(id) {
                return;
            }
            match steps.iter_mut().find(|(each, _)| each == id) {
                Some((_, known)) => {
                    for file in files {
                        if !known.contains(file) {
                            known.push(file.clone());
                        }
                    }
                }
                None => steps.push((id.to_owned(), files.to_vec())),
            }
        };
        for planned in &out.tracking {
            let mut files = vec![planned.file.clone()];
            let feature = planned
                .item
                .as_deref()
                .and_then(|id| items.iter().find(|item| item.id == id));
            if let Some(feature) = feature {
                for link in &feature.links {
                    let path = match link {
                        WorkLink::Decision { path, .. } => self.design_path(path, None),
                        WorkLink::File { path, root, .. } => {
                            self.design_path(path, root.as_deref())
                        }
                        _ => None,
                    };
                    if let Some(path) = path.filter(|path| !files.contains(path)) {
                        files.push(path);
                    }
                }
            }
            let mut ids: Vec<String> = planned.linked.clone();
            if let Some(feature) = feature {
                ids.extend(
                    items
                        .iter()
                        .filter(|item| has_part_link(item, &feature.id))
                        .map(|item| item.id.clone()),
                );
            }
            if let Some((_, text)) = tracking.iter().find(|(name, _)| *name == planned.file) {
                for named in steps::ids_named(text) {
                    if let Some(item) = items.iter().find(|item| item.id.starts_with(&named)) {
                        ids.push(item.id.clone());
                    }
                }
            }
            for id in ids {
                if items.iter().any(|item| item.id == id && !made(item)) {
                    add(&id, &files);
                }
            }
        }
        for planned in &out.rfcs {
            let rfc = planned
                .item
                .as_deref()
                .and_then(|id| items.iter().find(|item| item.id == id));
            let mut ids: Vec<String> = planned.linked.clone();
            if let Some(rfc) = rfc {
                ids.extend(rfc.links.iter().filter_map(|link| match link {
                    WorkLink::Item { id } => Some(id.clone()),
                    _ => None,
                }));
            }
            for id in ids {
                if items.iter().any(|item| item.id == id && !made(item)) {
                    add(&id, std::slice::from_ref(&planned.file));
                }
            }
        }
        steps
    }
}

/// `bridge.work.import_docs {dir, project, rfcs?, tracking?, prefix?,
/// dry_run?, states?, wait_on_rfc?, rfc_items?, features?, step_texts?}`.
pub async fn import_docs(service: &WorkService, params: &Params) -> WorkResult<Imported> {
    let dir = params
        .get("dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|dir| Path::new(dir).is_absolute())
        .ok_or_else(|| WorkError::invalid("dir: the repository's absolute path"))?;
    let dir = roamgate_base::paths::resolve(Path::new(dir));
    if !Path::new(&dir).is_dir() {
        return Err(WorkError::not_found(format!("no folder {}", dir.display())));
    }
    let reference = params
        .get("project")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| WorkError::invalid("project is required"))?;
    let project = service
        .read(|store| store.project(reference).cloned())
        .ok_or_else(|| WorkError::not_found(format!("no project {reference}")))?;
    let flag =
        |key: &str, default: bool| params.get(key).and_then(Value::as_bool).unwrap_or(default);
    let prefix = params
        .get("prefix")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}-", project.id));
    if prefix.is_empty() || prefix.contains('/') {
        return Err(WorkError::invalid(
            "prefix: the tracking files' name prefix",
        ));
    }
    let map = |key: &str| -> WorkResult<Vec<(String, Vec<String>)>> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Object(map)) => map
                .iter()
                .map(|(name, value)| {
                    let values = match value {
                        Value::String(one) => Some(vec![one.clone()]),
                        Value::Array(many) => many
                            .iter()
                            .map(|one| one.as_str().map(str::to_owned))
                            .collect(),
                        _ => None,
                    };
                    values
                        .map(|values| (name.clone(), values))
                        .ok_or_else(|| WorkError::invalid(format!("{key}: {name}'s value is text")))
                })
                .collect(),
            Some(_) => Err(WorkError::invalid(format!("{key}: an object"))),
        }
    };
    let mut states: HashMap<String, String> = HashMap::new();
    for (file, values) in map("states")? {
        let [state] = &values[..] else {
            return Err(WorkError::invalid(format!("states: {file}: one state")));
        };
        states.insert(file, state.clone());
    }
    if let Some((file, state)) = states
        .iter()
        .find(|(_, state)| !SETTABLE_STATES.contains(&state.as_str()))
    {
        return Err(WorkError::invalid(format!(
            "states: {file} is {state}; an import sets open or done"
        )));
    }
    let mut wait_on_rfc = Vec::new();
    for (path, items) in map("wait_on_rfc")? {
        for item in items {
            let id = service
                .read(|store| store.find(&item).map(|item| item.id.clone()))
                .ok_or_else(|| WorkError::not_found(format!("wait_on_rfc: no work item {item}")))?;
            wait_on_rfc.push((id, path.clone()));
        }
    }
    let mut rfc_items = HashMap::new();
    for (path, items) in map("rfc_items")? {
        let [item] = &items[..] else {
            return Err(WorkError::invalid(format!("rfc_items: {path}: one item")));
        };
        let id = service
            .read(|store| store.find(item).map(|item| item.id.clone()))
            .ok_or_else(|| WorkError::not_found(format!("rfc_items: no work item {item}")))?;
        rfc_items.insert(path, id);
    }
    let mut features = HashMap::new();
    for (name, items) in map("features")? {
        let [item] = &items[..] else {
            return Err(WorkError::invalid(format!("features: {name}: one item")));
        };
        let id = service
            .read(|store| store.find(item).map(|item| item.id.clone()))
            .ok_or_else(|| WorkError::not_found(format!("features: no work item {item}")))?;
        features.insert(name, id);
    }
    DocImport {
        service,
        project,
        dir,
        prefix,
        features,
        rfcs: flag("rfcs", true),
        tracking: flag("tracking", true),
        dry_run: flag("dry_run", false),
        states,
        wait_on_rfc,
        rfc_items,
        step_texts: flag("step_texts", true),
    }
    .run()
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC: &str = "# RFC-0054: A real demuxer and decoder\n\n- **Status:** draft; not built.\n\n## 4. Decisions\n\n- [ ] **D1. First container and codec.** The codec must be\n  pure Rust.\n  - a) MP4 + H.264. **Recommended.**\n  - b) MP4 + AV1.\n\n- [x] **D3. Which decoder.** A pure-Rust one.\n\n```\n- [ ] **D9. In a fence.**\n```\n\n### D5. How caps reach the decoder\n\nProposed: a sticky event.\n\n- a) The above.\n- b) A field.\n\n### D6. Timestamps\n\n> **Answered 2026-12-08:** \"pts and dts\".\n\nProposed: both.\n\n## 5. Next\n";

    #[test]
    fn an_rfc_reads_as_its_title_status_and_decisions() {
        let rfc = parse_rfc("rfcs/0054-a-real-demuxer.md", RFC).unwrap();
        assert_eq!(rfc.title, "RFC-0054: A real demuxer and decoder");
        assert_eq!(rfc.status.as_deref(), Some("draft; not built."));
        let ids: Vec<(&str, bool)> = rfc
            .decisions
            .iter()
            .map(|decision| (decision.id.as_str(), decision.decided))
            .collect();
        assert_eq!(
            ids,
            [("D1", false), ("D3", true), ("D5", false), ("D6", true)]
        );
        assert_eq!(rfc.decisions[0].quote, "D1. First container and codec.");
        assert_eq!(
            rfc.decisions[0].question,
            "**D1. First container and codec.** The codec must be\npure Rust.\n- a) MP4 + H.264. **Recommended.**\n- b) MP4 + AV1."
        );
        assert_eq!(rfc.decisions[2].quote, "D5. How caps reach the decoder");
        assert!(
            rfc.decisions[2]
                .question
                .starts_with("**D5. How caps reach the decoder**\n\nProposed")
        );
        assert!(rfc.decisions[2].question.contains("- b) A field."));
        assert!(!rfc.decisions[2].question.contains("Next"));
        assert!(parse_rfc("rfcs/0000-template.md", RFC).is_none());
        assert!(parse_rfc("rfcs/README.md", RFC).is_none());
    }

    #[test]
    fn decisions_stated_as_taken_come_in_decided_unless_asked_elsewhere() {
        let text = "## Decisions this RFC takes\n\n**D1. The seam is a small crate; the pool\nis a crate of its own. Settled.**\n\nThree crates.\n\n- **D2:** an executor runs a task\n  whether or not it is awaited.\n- **D2's guard** is not one.\n\n**D6**, **D7** list where it departs.\n\n- [ ] **D7. Asked.** Which?\n";
        let decisions = parse_decisions(text);
        let found: Vec<(&str, bool, &str)> = decisions
            .iter()
            .map(|decision| {
                (
                    decision.id.as_str(),
                    decision.decided,
                    decision.quote.as_str(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("D1", true, "D1. The seam is a small crate; the pool"),
                ("D2", true, "D2: an executor runs a task"),
                ("D7", false, "D7. Asked."),
            ]
        );
        assert_eq!(
            decisions[0].question,
            "**D1. The seam is a small crate; the pool\nis a crate of its own. Settled.**"
        );
        assert_eq!(
            decisions[1].question,
            "**D2:** an executor runs a task\nwhether or not it is awaited."
        );
    }

    #[test]
    fn a_decision_bold_only_in_its_id_is_quoted_by_its_line() {
        let decisions =
            parse_decisions("- [x] **D1** Plain first: stage, commit.\n- [ ] **D10.** Which?\n");
        assert_eq!(decisions[0].quote, "D1 Plain first: stage, commit.");
        assert_eq!(decisions[1].quote, "D10. Which?");
    }

    #[test]
    fn titles_take_the_number_once_whatever_the_dash() {
        let rfc = parse_rfc(
            "rfcs/0040-buffer.md",
            "# RFC-0040 \u{2014} Buffer and chain\n",
        )
        .unwrap();
        assert_eq!(rfc.title, "RFC-0040: Buffer and chain");
        let rfc = parse_rfc("rfcs/0041-x.md", "# Linked axes\n").unwrap();
        assert_eq!(rfc.title, "RFC-0041: Linked axes");
    }

    #[test]
    fn a_status_is_settled_by_its_first_word() {
        assert!(status_settled(
            "accepted 2026-09-28; implemented in 7c2b9f93dd"
        ));
        assert!(status_settled("Implemented in ccb87753a5"));
        assert!(!status_settled(
            "draft; implemented differently in ccb87753a5"
        ));
        assert!(!status_settled("(decision; code) decision is one of draft"));
    }

    #[test]
    fn links_point_to_a_file_absolute_or_relative_to_their_root() {
        let dir = "/repo/2.0";
        assert_eq!(
            link_path("rfcs/0054-x.md", Some("/repo/2.0"), dir),
            "/repo/2.0/rfcs/0054-x.md"
        );
        assert_eq!(
            link_path("rfcs/0054-x.md", None, dir),
            "/repo/2.0/rfcs/0054-x.md"
        );
        assert_eq!(
            link_path("/repo/2.0/./rfcs/../rfcs/0054-x.md", None, dir),
            "/repo/2.0/rfcs/0054-x.md"
        );
    }
}
