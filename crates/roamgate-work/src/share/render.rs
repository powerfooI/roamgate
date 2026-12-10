//! A project's board as static pages (docs/ARCHITECTURE.md, "Sharing a
//! board"): `index.html` (the items by state, by tag, and the RFCs), one
//! `items/<id>.html` per item (its description, its threads, its links),
//! and `assets/` (the style and the script that draws the Markdown, the
//! web app's own renderer: contract/assets/js/share-board.js). Read-only:
//! no form, no comment box. Every text goes through [`Cleaner`].
//!
//! An item's threads are nested as `work_list` answers them
//! ([`thread_lines`]): a thread on a part of the description is under the
//! description's comment. An RFC (tagged `rfc`) reads as a document: its
//! description, then its decisions (the threads on its parts), each with
//! its answers.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::model::{ReviewThread, WorkItem, WorkLink, WorkProject};
use crate::share::clean::{Cleaner, author};
use crate::shared::is_work_workspace_tag;
use crate::shared::{describe_work_link, work_description_thread};
use crate::tools::thread_lines;

/// An item and its review's threads.
#[derive(Debug, Clone)]
pub struct ShareItem {
    pub item: WorkItem,
    pub threads: Vec<ReviewThread>,
}

/// What a board's pages are rendered from.
#[derive(Debug, Clone)]
pub struct ShareBoard {
    /// The project shared (its subprojects' items are on its board).
    pub project: WorkProject,
    pub items: Vec<ShareItem>,
    /// When (ISO 8601).
    pub generated_at: String,
}

/// The states in the board's order, and how a reader is told each.
pub const SHARE_STATES: [(&str, &str); 5] = [
    ("you", "Waiting on the owner"),
    ("doing", "In progress"),
    ("verify", "To verify"),
    ("open", "Open"),
    ("done", "Done"),
];

fn state_label(state: &str) -> &str {
    SHARE_STATES
        .iter()
        .find(|(each, _)| *each == state)
        .map_or(state, |(_, label)| label)
}

/// `text` escaped for HTML text and attribute values.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// The day and time of an ISO date, as a page shows it.
fn when(iso: &str) -> String {
    let day = iso.get(..10).unwrap_or(iso);
    match iso.get(11..16) {
        Some(time) => format!("{day} {time} UTC"),
        None => day.to_owned(),
    }
}

/// The tags a reader sees: a workspace's tag says where an item was added.
fn shown_tags(item: &WorkItem) -> Vec<&str> {
    item.tags
        .iter()
        .map(String::as_str)
        .filter(|tag| !is_work_workspace_tag(tag))
        .collect()
}

/// An item's page, relative to the site's root.
pub fn item_page(id: &str) -> String {
    format!("items/{id}.html")
}

/// The RFC number of an item tagged `rfc-NNNN`.
fn rfc_number(item: &WorkItem) -> Option<&str> {
    item.tags.iter().find_map(|tag| {
        tag.strip_prefix("rfc-")
            .filter(|number| number.len() == 4 && number.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn is_rfc(item: &WorkItem) -> bool {
    item.tags.iter().any(|tag| tag == "rfc")
}

/// Markdown left for the page's script to draw; shown as written without
/// JavaScript.
fn markdown(text: &str, inline: bool) -> String {
    format!(
        "<pre class=\"md-src\"{}>{}</pre>",
        if inline {
            " data-inline=\"1\" data-breaks=\"1\""
        } else {
            ""
        },
        escape(text)
    )
}

const STYLE: &str = r#":root{color-scheme:light dark;--fg:#1d1f23;--muted:#5f6670;--line:#d9dde3;--bg:#fff;--soft:#f4f6f8;--accent:#2f6fde}
@media (prefers-color-scheme:dark){:root{--fg:#e6e8eb;--muted:#9aa3ad;--line:#343a42;--bg:#16181b;--soft:#1f2227;--accent:#7aa7ff}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.55 system-ui,-apple-system,"Segoe UI",sans-serif}
main,header,footer{max-width:58rem;margin:0 auto;padding:0 1.2rem}header{padding-top:1.5rem}footer{color:var(--muted);font-size:.85rem;padding-bottom:2rem}
a{color:var(--accent)}h1{font-size:1.7rem;line-height:1.25;margin:.4rem 0}h2{margin-top:2rem;border-bottom:1px solid var(--line);padding-bottom:.2rem}
.meta{color:var(--muted);font-size:.9rem}.meta span+span:before{content:" · "}
.tag{display:inline-block;font-size:.78rem;padding:0 .45rem;margin:0 .2rem .2rem 0;border:1px solid var(--line);border-radius:1rem;color:var(--muted);text-decoration:none}
.state{display:inline-block;font-size:.78rem;padding:0 .5rem;border-radius:1rem;background:var(--soft)}
ul.items{list-style:none;padding:0}ul.items li{padding:.35rem 0;border-bottom:1px solid var(--line)}ul.items .meta{display:block}
table{border-collapse:collapse;width:100%}th,td{border:1px solid var(--line);padding:.3rem .5rem;text-align:left;vertical-align:top}
.ask{background:var(--soft);border-left:3px solid var(--accent);padding:.5rem .8rem}
.thread{border:1px solid var(--line);border-radius:.5rem;margin:.8rem 0;padding:.2rem .9rem}.thread.resolved{opacity:.8}
.thread .on{font-weight:600}.comment{border-top:1px solid var(--line);padding:.4rem 0}.comment:first-of-type{border-top:0}
.comment .who{color:var(--muted);font-size:.85rem}.nested{margin-left:1rem}
pre{overflow:auto;background:var(--soft);padding:.6rem;border-radius:.3rem}pre.md-src{white-space:pre-wrap}
.md img{max-width:100%}.md table{margin:.6rem 0}.md blockquote{margin:0;padding-left:.8rem;border-left:3px solid var(--line);color:var(--muted)}
code{background:var(--soft);padding:0 .2rem;border-radius:.2rem}pre code{padding:0}
"#;

fn page(title: &str, root: &str, body: &str, rfc_pages: Option<&str>) -> String {
    let map = rfc_pages
        .map(|map| {
            format!(
                "<script type=\"application/json\" id=\"rfc-pages\">{}</script>\n",
                map.replace("</", "<\\/")
            )
        })
        .unwrap_or_default();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"robots\" content=\"noindex, nofollow\">\n<title>{}</title>\n<link rel=\"stylesheet\" href=\"{root}assets/board.css\">\n</head>\n<body>\n{body}\n{map}<script src=\"{root}assets/share-board.js\"></script>\n</body>\n</html>\n",
        escape(title)
    )
}

/// The pages of a board: each file's path under the folder and its text.
pub fn render_board(board: &ShareBoard, cleaner: &Cleaner) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut items: Vec<&ShareItem> = board.items.iter().collect();
    items.sort_by(|a, b| b.item.updated_at.cmp(&a.item.updated_at));
    let shared: std::collections::HashMap<&str, &WorkItem> = items
        .iter()
        .map(|each| (each.item.id.as_str(), &each.item))
        .collect();
    // RFC number -> its page, from an item's page: a closed RFC's (an
    // amendment, a withdrawn one) only when the number has no other.
    let mut rfc_pages: BTreeMap<&str, String> = BTreeMap::new();
    for closed in [true, false] {
        for each in items.iter().filter(|each| is_rfc(&each.item)) {
            if each.item.tags.iter().any(|tag| tag == "closed") != closed {
                continue;
            }
            if let Some(number) = rfc_number(&each.item) {
                rfc_pages.insert(number, format!("{}.html", each.item.id));
            }
        }
    }
    let rfc_map = serde_json::to_string(&rfc_pages).expect("JSON");

    files.insert("index.html".into(), index_page(board, &items, cleaner));
    for each in &items {
        files.insert(
            item_page(&each.item.id),
            item_page_html(board, each, &shared, cleaner, &rfc_map),
        );
    }
    files.insert("assets/board.css".into(), STYLE.to_owned());
    files.insert(
        "assets/share-board.js".into(),
        roamgate_base::assets::SHARE_BOARD_JS.to_owned(),
    );
    files
}

fn item_row(item: &WorkItem, cleaner: &Cleaner, with_state: bool) -> String {
    let tags: String = shown_tags(item)
        .iter()
        .map(|tag| format!("<a class=\"tag\" href=\"#tag-{0}\">{0}</a>", escape(tag)))
        .collect();
    let state = if with_state {
        format!("<span>{}</span>", escape(state_label(&item.state)))
    } else {
        String::new()
    };
    format!(
        "<li><a href=\"{}\">{}</a><span class=\"meta\">{state}<span>updated {}</span></span>{tags}</li>",
        item_page(&item.id),
        escape(&cleaner.text(&item.title)),
        escape(&when(&item.updated_at)),
    )
}

/// The open decisions of an item: the threads on its description's parts
/// not resolved.
fn decision_threads<'a>(item: &WorkItem, threads: &'a [ReviewThread]) -> Vec<&'a ReviewThread> {
    let Some(description) = work_description_thread(threads, &item.created_at) else {
        return Vec::new();
    };
    let Some(comment) = description.comments.first() else {
        return Vec::new();
    };
    threads
        .iter()
        .filter(|thread| thread.message("comment").and_then(Value::as_str) == Some(&comment.id))
        .collect()
}

fn index_page(board: &ShareBoard, items: &[&ShareItem], cleaner: &Cleaner) -> String {
    let name = cleaner.text(&board.project.name);
    let mut body = String::new();
    body.push_str(&format!(
        "<header>\n<h1>{}</h1>\n<p class=\"meta\"><span>The work board, read-only</span><span>{} items</span><span>as of {}</span></p>\n<p class=\"meta\"><a href=\"#states\">By state</a> · <a href=\"#tags\">By tag</a>{}</p>\n</header>\n<main>\n",
        escape(&name),
        items.len(),
        escape(&when(&board.generated_at)),
        if items.iter().any(|each| is_rfc(&each.item)) {
            " · <a href=\"#rfcs\">RFCs</a>"
        } else {
            ""
        }
    ));
    // The RFCs, by number.
    let mut rfcs: Vec<&&ShareItem> = items.iter().filter(|each| is_rfc(&each.item)).collect();
    if !rfcs.is_empty() {
        rfcs.sort_by(|a, b| {
            rfc_number(&a.item)
                .cmp(&rfc_number(&b.item))
                .then_with(|| a.item.title.cmp(&b.item.title))
        });
        body.push_str("<section id=\"rfcs\">\n<h2>RFCs</h2>\n<table>\n<thead><tr><th>RFC</th><th>State</th><th>Open decisions</th></tr></thead>\n<tbody>\n");
        for each in rfcs {
            let open = decision_threads(&each.item, &each.threads)
                .iter()
                .filter(|thread| !thread.resolved)
                .count();
            body.push_str(&format!(
                "<tr><td><a href=\"{}\">{}</a></td><td>{}</td><td>{}</td></tr>\n",
                item_page(&each.item.id),
                escape(&cleaner.text(&each.item.title)),
                escape(state_label(&each.item.state)),
                if open > 0 {
                    open.to_string()
                } else {
                    String::new()
                }
            ));
        }
        body.push_str("</tbody>\n</table>\n</section>\n");
    }
    body.push_str("<section id=\"states\">\n<h2>By state</h2>\n");
    for (state, label) in SHARE_STATES {
        let rows: Vec<&&ShareItem> = items
            .iter()
            .filter(|each| each.item.state == state)
            .collect();
        if rows.is_empty() {
            continue;
        }
        body.push_str(&format!(
            "<h3 id=\"state-{state}\">{} ({})</h3>\n<ul class=\"items\">\n",
            escape(label),
            rows.len()
        ));
        for each in rows {
            body.push_str(&item_row(&each.item, cleaner, false));
            body.push('\n');
        }
        body.push_str("</ul>\n");
    }
    body.push_str("</section>\n<section id=\"tags\">\n<h2>By tag</h2>\n");
    let mut by_tag: BTreeMap<&str, Vec<&WorkItem>> = BTreeMap::new();
    for each in items {
        for tag in shown_tags(&each.item) {
            by_tag.entry(tag).or_default().push(&each.item);
        }
    }
    for (tag, tagged) in by_tag {
        body.push_str(&format!(
            "<h3 id=\"tag-{0}\">{0} ({1})</h3>\n<ul class=\"items\">\n",
            escape(tag),
            tagged.len()
        ));
        for item in tagged {
            body.push_str(&item_row(item, cleaner, true));
            body.push('\n');
        }
        body.push_str("</ul>\n");
    }
    body.push_str("</section>\n</main>\n<footer><p>Written by Roamgate from the board; changes are made there.</p></footer>");
    page(&format!("{name}: the board"), "", &body, None)
}

fn link_html(
    link: &WorkLink,
    shared: &std::collections::HashMap<&str, &WorkItem>,
    cleaner: &Cleaner,
) -> String {
    match link {
        WorkLink::Pr { url } if url.starts_with("https://") => {
            format!("<a href=\"{0}\">{0}</a>", escape(url))
        }
        WorkLink::Item { id } | WorkLink::Part { id } => {
            let words = if matches!(link, WorkLink::Part { .. }) {
                "Part of"
            } else {
                "Needs"
            };
            match shared.get(id.as_str()) {
                Some(item) => format!(
                    "{words} <a href=\"{}.html\">{}</a>",
                    escape(id),
                    escape(&cleaner.text(&item.title))
                ),
                None => format!("{words} an item not on this board"),
            }
        }
        other => escape(&describe_work_link(other)),
    }
}

/// A thread line of [`thread_lines`] as HTML.
fn thread_html(line: &Value, cleaner: &Cleaner, depth: usize) -> String {
    let resolved = line["resolved"].as_bool().unwrap_or(false);
    let mut out = format!(
        "<div class=\"thread{}{}\">\n",
        if resolved { " resolved" } else { "" },
        if depth > 0 { " nested" } else { "" }
    );
    if let Some(quote) = line["on"]["quote"].as_str() {
        out.push_str(&format!(
            "<p class=\"on\">On “{}”{}</p>\n",
            escape(&cleaner.text(quote)),
            if resolved { " (resolved)" } else { " (open)" }
        ));
    } else if resolved {
        out.push_str("<p class=\"meta\">Resolved</p>\n");
    }
    for comment in line["comments"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "<div class=\"comment\"><p class=\"who\">{}, {}</p>\n{}\n",
            author(comment["author"].as_str().unwrap_or("")),
            escape(&when(comment["at"].as_str().unwrap_or(""))),
            markdown(&cleaner.text(comment["text"].as_str().unwrap_or("")), true)
        ));
        for nested in comment["threads"].as_array().into_iter().flatten() {
            out.push_str(&thread_html(nested, cleaner, depth + 1));
        }
        out.push_str("</div>\n");
    }
    out.push_str("</div>\n");
    out
}

fn item_page_html(
    board: &ShareBoard,
    each: &ShareItem,
    shared: &std::collections::HashMap<&str, &WorkItem>,
    cleaner: &Cleaner,
    rfc_map: &str,
) -> String {
    let item = &each.item;
    let title = cleaner.text(&item.title);
    let mut body = format!(
        "<header>\n<p class=\"meta\"><a href=\"../index.html\">{}</a></p>\n<h1>{}</h1>\n<p class=\"meta\"><span class=\"state\">{}</span><span>added {}</span><span>updated {}</span>{}</p>\n<p>{}</p>\n</header>\n<main>\n",
        escape(&cleaner.text(&board.project.name)),
        escape(&title),
        escape(state_label(&item.state)),
        escape(&when(&item.created_at)),
        escape(&when(&item.updated_at)),
        item.done_at
            .as_deref()
            .map(|done| format!("<span>done {}</span>", escape(&when(done))))
            .unwrap_or_default(),
        shown_tags(item)
            .iter()
            .map(|tag| format!(
                "<a class=\"tag\" href=\"../index.html#tag-{0}\">{0}</a>",
                escape(tag)
            ))
            .collect::<String>(),
    );
    if let Some(ask) = item
        .ask
        .as_deref()
        .filter(|_| matches!(item.state.as_str(), "you" | "verify"))
    {
        body.push_str(&format!(
            "<p class=\"ask\"><strong>Waiting on the owner:</strong> {}</p>\n",
            escape(&cleaner.text(ask))
        ));
    }
    let links: Vec<String> = item
        .links
        .iter()
        .filter_map(|link| cleaner.link(link))
        .map(|link| format!("<li>{}</li>", link_html(&link, shared, cleaner)))
        .collect();
    if !links.is_empty() {
        body.push_str(&format!(
            "<section id=\"links\">\n<h2>Links</h2>\n<ul>{}</ul>\n</section>\n",
            links.join("")
        ));
    }
    let lines = thread_lines(&each.threads);
    let description = work_description_thread(&each.threads, &item.created_at);
    let description_line = description.and_then(|description| {
        lines
            .iter()
            .find(|line| line["thread"].as_str() == Some(description.id.as_str()))
    });
    let mut decisions: Vec<&Value> = Vec::new();
    let mut discussion: Vec<String> = Vec::new();
    if let Some(line) = description_line {
        let comments = line["comments"].as_array().cloned().unwrap_or_default();
        if let Some(first) = comments.first() {
            body.push_str(&format!(
                "<section id=\"description\">\n{}\n</section>\n",
                markdown(&cleaner.text(first["text"].as_str().unwrap_or("")), false)
            ));
        }
        decisions.extend(
            line["comments"][0]["threads"]
                .as_array()
                .into_iter()
                .flatten(),
        );
        // Replies to the description, if any, read as a thread.
        if comments.len() > 1 {
            let mut rest = line.clone();
            rest["comments"] = Value::Array(comments[1..].to_vec());
            rest["on"] = Value::Null;
            discussion.push(thread_html(&rest, cleaner, 0));
        }
    }
    let rfc = is_rfc(item);
    if !decisions.is_empty() {
        let open = decisions
            .iter()
            .filter(|line| !line["resolved"].as_bool().unwrap_or(false))
            .count();
        body.push_str(&format!(
            "<section id=\"decisions\">\n<h2>{} ({} open)</h2>\n",
            if rfc { "Decisions" } else { "On its parts" },
            open
        ));
        for line in &decisions {
            body.push_str(&thread_html(line, cleaner, 0));
        }
        body.push_str("</section>\n");
    }
    for line in &lines {
        if description.is_some_and(|description| line["thread"].as_str() == Some(&description.id)) {
            continue;
        }
        discussion.push(thread_html(line, cleaner, 0));
    }
    if !discussion.is_empty() {
        body.push_str(&format!(
            "<section id=\"threads\">\n<h2>Threads</h2>\n{}</section>\n",
            discussion.join("")
        ));
    }
    body.push_str("</main>\n<footer><p>Written by Roamgate from the board; changes are made there.</p></footer>");
    page(&title, "../", &body, Some(rfc_map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{By, WorkDoneRule};
    use serde_json::json;

    fn item(id: &str, title: &str, state: &str, tags: &[&str]) -> WorkItem {
        WorkItem {
            id: id.into(),
            project: "gst2".into(),
            title: title.into(),
            state: state.into(),
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            owner: None,
            source: None,
            links: vec![],
            created_at: "2026-12-01T10:00:00.000Z".into(),
            updated_at: "2026-12-02T10:00:00.000Z".into(),
            done_at: None,
            by: By::User,
            review: Some("r1".into()),
            needs_triage: false,
            ask: None,
            answers: None,
            questions: None,
        }
    }

    fn thread(value: Value) -> ReviewThread {
        ReviewThread::from_value(value).unwrap()
    }

    fn board() -> ShareBoard {
        let mut rfc = item(
            "aaaa000000000001",
            "RFC-0054: A demuxer",
            "you",
            &["rfc", "rfc-0054", "video", "ws:gst2-x"],
        );
        rfc.ask = Some("Answer D1 on desktop/w4H:p1's question".into());
        rfc.links = vec![
            WorkLink::Review {
                id: "r9".into(),
                thread: None,
            },
            WorkLink::Item {
                id: "aaaa000000000002".into(),
            },
            WorkLink::File {
                path: "/var/home/me/2.0/gst2-video.md".into(),
                root: None,
                line: None,
                label: Some("Tracking file".into()),
            },
        ];
        let threads = vec![
            thread(json!({
                "id": "t1", "sessionId": "r1", "anchor": {"work": {"item": rfc.id, "description": true}},
                "comments": [{"id": "c1", "author": "Claude", "body": "# RFC\n\n- [ ] **D1. The codec.** See [RFC-0053](0053-video.md) and /var/home/me/2.0/rfcs/x.md\n\n![screenshot](</var/home/me/a.png>)", "createdAt": "2026-12-01T10:00:00.000Z"}],
                "resolved": false, "createdAt": "2026-12-01T10:00:00.000Z", "updatedAt": "2026-12-01T10:00:00.000Z"
            })),
            thread(json!({
                "id": "t2", "sessionId": "r1",
                "anchor": {"work": {"item": rfc.id}, "message": {"thread": "t1", "comment": "c1", "quote": "D1. The codec."}},
                "comments": [
                    {"id": "c2", "author": "Claude", "body": "Which codec? Asked by w4H:p1", "createdAt": "2026-12-01T10:01:00.000Z"},
                    {"id": "c3", "author": "you", "body": "AV1", "createdAt": "2026-12-01T11:00:00.000Z"}
                ],
                "resolved": true, "createdAt": "2026-12-01T10:01:00.000Z", "updatedAt": "2026-12-01T11:00:00.000Z"
            })),
            thread(json!({
                "id": "t3", "sessionId": "r1", "anchor": {"work": {"item": rfc.id}},
                "comments": [{"id": "c4", "author": "Claude", "body": "Started on it", "createdAt": "2026-12-03T10:01:00.000Z"}],
                "resolved": false, "createdAt": "2026-12-03T10:01:00.000Z", "updatedAt": "2026-12-03T10:01:00.000Z"
            })),
        ];
        ShareBoard {
            project: WorkProject {
                id: "gst2".into(),
                name: "gst2".into(),
                roots: vec![],
                done: WorkDoneRule::Deployed,
                tags: None,
                coordinator: None,
                parent: None,
            },
            items: vec![
                ShareItem { item: rfc, threads },
                ShareItem {
                    item: item("aaaa000000000002", "Core <caps> event", "open", &["caps"]),
                    threads: vec![],
                },
            ],
            generated_at: "2026-12-08T15:00:00.000Z".into(),
        }
    }

    #[test]
    fn an_index_by_state_and_tag_and_a_page_per_item() {
        let files = render_board(&board(), &Cleaner::new(&["/var/home/me/2.0"]));
        let keys: Vec<&str> = files.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "assets/board.css",
                "assets/share-board.js",
                "index.html",
                "items/aaaa000000000001.html",
                "items/aaaa000000000002.html"
            ]
        );
        let index = &files["index.html"];
        assert!(index.contains("<h3 id=\"state-you\">Waiting on the owner (1)</h3>"));
        assert!(index.contains("<h3 id=\"tag-caps\">caps (1)</h3>"));
        assert!(index.contains("Core &lt;caps&gt; event"));
        assert!(index.contains("<section id=\"rfcs\">"));
        // A workspace's tag is Roamgate's, not the reader's.
        assert!(!index.contains("ws:gst2-x"));
    }

    #[test]
    fn an_rfc_reads_as_a_document_with_its_decisions_and_nothing_private() {
        let files = render_board(&board(), &Cleaner::new(&["/var/home/me/2.0"]));
        let page = &files["items/aaaa000000000001.html"];
        assert!(page.contains("<h2>Decisions (0 open)</h2>"));
        assert!(page.contains("On “D1. The codec.” (resolved)"));
        assert!(page.contains("<p class=\"who\">owner, 2026-12-01 11:00 UTC</p>"));
        assert!(page.contains("<p class=\"who\">agent, 2026-12-01 10:01 UTC</p>"));
        assert!(page.contains("Started on it"));
        assert!(page.contains("rfcs/x.md"));
        assert!(page.contains("{&quot;") || page.contains("{\"0054\":\"aaaa000000000001.html\"}"));
        assert!(
            page.contains("Needs <a href=\"aaaa000000000002.html\">Core &lt;caps&gt; event</a>")
        );
        assert!(page.contains("file gst2-video.md"));
        assert!(page.contains("Waiting on the owner:</strong> Answer D1 on an agent session"));
        for private in ["/var/home", "w4H:p1", "review r9", "a.png", "Claude,"] {
            assert!(!page.contains(private), "{private} is shared");
        }
        // No form, nothing to post.
        assert!(!page.contains("<form") && !page.contains("<textarea"));
    }
}
