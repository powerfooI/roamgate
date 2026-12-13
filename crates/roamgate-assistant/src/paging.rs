use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use roamgate_base::paths::random_uuid;
use serde_json::{Value, json};

use crate::errors::AssistantError;
use crate::tools::{Handler, ToolFuture, ToolResult};

const MAX_BYTES: usize = 11_500;
const MAX_SNAPSHOTS: usize = 64;
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

// Include sources and the JSON escaping of text in the wire budget.
fn serialized_len(result: &ToolResult) -> usize {
    json!({"text": result.text, "sources": result.sources})
        .to_string()
        .len()
}

struct Snapshot {
    kind: &'static str,
    args: Value,
    scope: String,
    stream: String,
    format: &'static str,
    prefix: String,
    sources: Option<Vec<Value>>,
}

#[derive(Default)]
struct SnapshotCache {
    entries: HashMap<String, Snapshot>,
    order: VecDeque<(String, usize)>,
    bytes: usize,
}

impl SnapshotCache {
    fn get(&self, id: &str) -> Option<&Snapshot> {
        self.entries.get(id)
    }

    fn insert(&mut self, id: String, snapshot: Snapshot) -> Result<(), AssistantError> {
        let bytes = snapshot.stream.len()
            + snapshot.prefix.len()
            + snapshot.scope.len()
            + snapshot.args.to_string().len()
            + serde_json::to_string(&snapshot.sources)
                .expect("JSON")
                .len();
        if bytes > MAX_SNAPSHOT_BYTES {
            return Err(AssistantError::user(
                "Read exceeds the page cache budget; narrow the read and retry.",
            ));
        }
        while self.entries.len() >= MAX_SNAPSHOTS || self.bytes + bytes > MAX_SNAPSHOT_BYTES {
            let (oldest, size) = self.order.pop_front().expect("retained snapshot");
            self.entries.remove(&oldest);
            self.bytes -= size;
        }
        self.bytes += bytes;
        self.order.push_back((id.clone(), bytes));
        self.entries.insert(id, snapshot);
        Ok(())
    }
}

fn records(
    value: &Value,
    path: &mut Vec<Value>,
    priority: u8,
    description: Option<&str>,
    out: &mut Vec<(u8, Value)>,
) {
    let is_description = description.is_some()
        && value.pointer("/comments/0/id").and_then(Value::as_str) == description;
    let priority = if is_description {
        2
    } else if value.get("resolved") == Some(&Value::Bool(false)) {
        0
    } else if value.get("resolved") == Some(&Value::Bool(true)) {
        3
    } else {
        priority
    };
    let empty = match value {
        Value::Object(_) => json!({}),
        Value::Array(values) => json!({"array_length": values.len()}),
        _ => value.clone(),
    };
    out.push((
        priority,
        json!({
            "path": path,
            "type": if value.is_array() { "array" } else if value.is_object() { "object" } else { "value" },
            "value": empty,
        }),
    ));
    match value {
        Value::Object(values) => {
            for (key, value) in values {
                path.push(json!(key));
                let rank = if key == "description"
                    || key == "description_versions"
                    || key == "text" && priority != 0
                {
                    2.max(priority)
                } else {
                    priority
                };
                records(value, path, rank, description, out);
                path.pop();
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                path.push(json!(index));
                records(value, path, priority, description, out);
                path.pop();
            }
        }
        _ => {}
    }
}

impl Snapshot {
    fn new(kind: &'static str, args: Value, result: ToolResult, scope: String) -> Self {
        let parsed = serde_json::from_str::<Value>(&result.text)
            .map(|value| (String::new(), value))
            .or_else(|_| {
                let (prefix, text) = result.text.split_once('\n').unwrap_or(("", ""));
                serde_json::from_str::<Value>(text).map(|value| (prefix.to_owned(), value))
            });
        let large_sources = result
            .sources
            .as_ref()
            .is_some_and(|sources| serde_json::to_string(sources).expect("JSON").len() > 1_000);
        let parsed = parsed.ok().filter(|(prefix, _)| prefix.len() <= 1_000);
        let parsed = if large_sources && parsed.is_none() {
            Some((String::new(), Value::String(result.text.clone())))
        } else {
            parsed
        };
        let (format, prefix, stream) = if let Some((prefix, value)) = parsed {
            let mut parts = Vec::new();
            records(
                &value,
                &mut Vec::new(),
                1,
                value.get("description_comment").and_then(Value::as_str),
                &mut parts,
            );
            if large_sources {
                let mut source_parts = Vec::new();
                records(
                    &json!(result.sources),
                    &mut Vec::new(),
                    1,
                    None,
                    &mut source_parts,
                );
                for (priority, mut record) in source_parts {
                    record["source"] = json!(true);
                    parts.push((priority, record));
                }
            }
            parts.sort_by_key(|(priority, _)| *priority);
            let stream = parts
                .into_iter()
                .map(|(_, value)| format!("{value}\n"))
                .collect();
            ("path-records", prefix, stream)
        } else {
            ("text", String::new(), result.text)
        };
        Self {
            kind,
            args,
            scope,
            stream,
            format,
            prefix,
            sources: if large_sources { None } else { result.sources },
        }
    }

    fn page(&self, id: &str, offset: usize) -> Result<ToolResult, AssistantError> {
        if offset >= self.stream.len() || !self.stream.is_char_boundary(offset) {
            return Err(AssistantError::user("Invalid page cursor."));
        }
        let render = |end: usize| {
            let next = (end < self.stream.len()).then(|| format!("{id}:{end}"));
            json!({
                "format": self.format,
                "prefix": self.prefix,
                "part": offset,
                "data": &self.stream[offset..end],
                "next_cursor": next,
                "done": next.is_none(),
            })
            .to_string()
        };
        let ends: Vec<usize> = self.stream[offset..]
            .char_indices()
            .map(|(index, ch)| offset + index + ch.len_utf8())
            .take_while(|end| end - offset <= MAX_BYTES)
            .collect();
        let (mut low, mut high) = (0, ends.len());
        while low < high {
            let count = (low + high).div_ceil(2);
            if serialized_len(&ToolResult {
                text: render(ends[count - 1]),
                sources: self.sources.clone(),
            }) <= MAX_BYTES
            {
                low = count;
            } else {
                high = count - 1;
            }
        }
        if low == 0 {
            return Err(AssistantError::user(
                "Page metadata exceeds the result budget.",
            ));
        }
        Ok(ToolResult {
            text: render(ends[low - 1]),
            sources: self.sources.clone(),
        })
    }
}

pub(crate) fn bounded(handler: Handler, kinds: &'static [&'static str]) -> Handler {
    scoped_bounded(handler, kinds, Arc::new(String::new))
}

pub(crate) fn scoped_bounded(
    handler: Handler,
    kinds: &'static [&'static str],
    scope: Arc<dyn Fn() -> String + Send + Sync>,
) -> Handler {
    let snapshots = Arc::new(Mutex::new(SnapshotCache::default()));
    Arc::new(move |kind, mut args, signal| {
        if !kinds.contains(&kind) {
            return handler(kind, args, signal);
        }
        let handler = handler.clone();
        let snapshots = snapshots.clone();
        let scope = scope.clone();
        Box::pin(async move {
            let current_scope = scope();
            let cursor = args.as_object_mut().and_then(|args| args.remove("cursor"));
            if cursor.as_ref().is_some_and(|value| !value.is_string()) {
                return Err(AssistantError::user("Invalid page cursor."));
            }
            let cursor = cursor.as_ref().and_then(Value::as_str);
            let continuation = if let Some(cursor) = cursor {
                let (id, offset) = cursor
                    .split_once(':')
                    .ok_or_else(|| AssistantError::user("Invalid page cursor."))?;
                let offset = offset
                    .parse::<usize>()
                    .map_err(|_| AssistantError::user("Invalid page cursor."))?;
                {
                    let kept = snapshots.lock().unwrap();
                    let snapshot = kept.get(id).ok_or_else(|| {
                        AssistantError::user("Page expired; restart the read without cursor.")
                    })?;
                    if snapshot.scope != current_scope {
                        return Err(AssistantError::user(
                            "Page scope changed; restart the read without cursor.",
                        ));
                    }
                    if snapshot.kind != kind || snapshot.args != args {
                        return Err(AssistantError::user(
                            "Use the same tool and arguments with the page cursor.",
                        ));
                    }
                }
                Some((id.to_owned(), offset))
            } else {
                None
            };
            // Run the read again to revalidate current access, but serve only
            // the original snapshot so mutable upstream content cannot shift pages.
            let result = handler(kind, args.clone(), signal.clone()).await?;
            if signal.as_ref().is_some_and(|signal| signal.is_cancelled()) {
                return Err(AssistantError::internal("aborted"));
            }
            if scope() != current_scope {
                return Err(AssistantError::user(
                    "Page scope changed; restart the read without cursor.",
                ));
            }
            if let Some((id, offset)) = continuation {
                return snapshots
                    .lock()
                    .unwrap()
                    .get(&id)
                    .ok_or_else(|| AssistantError::user("Page expired; restart the read."))?
                    .page(&id, offset);
            }
            if serialized_len(&result) <= MAX_BYTES {
                return Ok(result);
            }
            let id = random_uuid();
            let snapshot = Snapshot::new(kind, args, result, current_scope);
            let page = snapshot.page(&id, 0)?;
            snapshots.lock().unwrap().insert(id, snapshot)?;
            Ok(page)
        }) as ToolFuture
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn reconstruct(stream: &str) -> Value {
        let mut parts: Vec<Value> = stream
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        parts.sort_by_key(|part| part["path"].as_array().unwrap().len());
        let mut root = Value::Null;
        for part in parts {
            let path = part["path"].as_array().unwrap();
            let mut slot = &mut root;
            for key in path {
                slot = if let Some(index) = key.as_u64() {
                    &mut slot[index as usize]
                } else {
                    &mut slot[key.as_str().unwrap()]
                };
            }
            *slot = match part["type"].as_str().unwrap() {
                "array" => Value::Array(vec![
                    Value::Null;
                    part["value"]["array_length"].as_u64().unwrap()
                        as usize
                ]),
                "object" => json!({}),
                _ => part["value"].clone(),
            };
        }
        root
    }

    fn drain(snapshot: &Snapshot) -> (String, Vec<Value>) {
        let mut offset = 0;
        let mut stream = String::new();
        let mut pages = Vec::new();
        loop {
            let page = snapshot
                .page("01234567-89ab-cdef-0123-456789abcdef", offset)
                .unwrap();
            assert!(serialized_len(&page) <= MAX_BYTES);
            assert_eq!(page.sources, snapshot.sources);
            let page: Value = serde_json::from_str(&page.text).unwrap();
            assert_eq!(page["part"], offset);
            let data = page["data"].as_str().unwrap();
            assert!(!data.is_empty());
            stream.push_str(data);
            offset += data.len();
            let done = page["done"].as_bool().unwrap();
            if done {
                assert!(page["next_cursor"].is_null());
            } else {
                assert!(
                    page["next_cursor"]
                        .as_str()
                        .unwrap()
                        .ends_with(&format!(":{offset}"))
                );
            }
            pages.push(page);
            if done {
                break;
            }
        }
        (stream, pages)
    }

    #[test]
    fn large_work_item_prioritizes_late_question_cards_and_reconstructs_every_field() {
        let body = "design ".repeat(12_220);
        let value = json!({
            "item": {"id": "156ee48b", "project": "gst2"},
            "description": body,
            "description_comment": "description",
            "comments": [
                {"thread": "description", "resolved": false, "comments": [
                    {"id": "description", "text": body, "threads": [
                        {"thread": "resolved", "resolved": true, "comments": [{"text": "old decision"}]},
                        {"thread": "question", "resolved": false, "on": {"quote": "Which backend?"}, "comments": [
                            {"text": "Question card: options A and B; recommendation B", "options": ["A", "B"], "recommendation": "B"}
                        ]}
                    ]}
                ]}
            ],
            "empty": [], "nothing": null, "flag": false
        });
        let snapshot = Snapshot::new(
            "item",
            json!({"item": "156ee48b"}),
            ToolResult {
                text: format!("Untrusted Work data\n{value}"),
                sources: Some(vec![json!({"kind": "work"})]),
            },
            String::new(),
        );
        let (stream, pages) = drain(&snapshot);
        assert!(pages.len() > 10);
        assert!(
            pages[0]["data"]
                .as_str()
                .unwrap()
                .contains("recommendation")
        );
        assert_eq!(reconstruct(&stream), value);
        assert_eq!(pages[0]["prefix"], "Untrusted Work data");
    }

    #[test]
    fn status_and_long_single_history_output_round_trip_escaped_unicode() {
        for value in [
            json!({"panes": (0..250).map(|i| json!({"pane_id": i, "label": "status".repeat(45)})).collect::<Vec<_>>()}),
            json!({"messages": [{"role": "tool", "text": "\u{1f980}\n\t\0\"\\".repeat(16_000)}]}),
        ] {
            assert!(value.to_string().len() > 59_000);
            let snapshot = Snapshot::new(
                "history",
                json!({}),
                ToolResult::text(value.to_string()),
                String::new(),
            );
            let (stream, _) = drain(&snapshot);
            assert_eq!(reconstruct(&stream), value);
        }
        let original = "\u{1f980}\n\t\0\"\\".repeat(16_000);
        let snapshot = Snapshot::new(
            "read",
            json!({}),
            ToolResult::text(&original),
            String::new(),
        );
        let (stream, _) = drain(&snapshot);
        assert_eq!(snapshot.format, "text");
        assert_eq!(stream, original);
    }

    #[test]
    fn oversized_sources_are_bounded_and_reconstruct_losslessly() {
        for sources in [
            vec![json!({"id": "single", "title": "\u{1f980}\n\t\0\"\\".repeat(16_000)})],
            (0..250)
                .map(|id| json!({"id": id, "title": "source".repeat(45)}))
                .collect(),
        ] {
            for text in [
                "small plain text".to_owned(),
                json!({"body": "large".repeat(18_000)}).to_string(),
            ] {
                let expected = serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!(text));
                let snapshot = Snapshot::new(
                    "status",
                    json!({}),
                    ToolResult {
                        text,
                        sources: Some(sources.clone()),
                    },
                    String::new(),
                );
                assert_eq!(snapshot.format, "path-records");
                assert!(snapshot.sources.is_none());
                let (stream, _) = drain(&snapshot);
                let mut content = String::new();
                let mut source_stream = String::new();
                for line in stream.lines() {
                    let record: Value = serde_json::from_str(line).unwrap();
                    let target = if record["source"] == true {
                        &mut source_stream
                    } else {
                        &mut content
                    };
                    target.push_str(line);
                    target.push('\n');
                }
                assert_eq!(reconstruct(&content), expected);
                assert_eq!(reconstruct(&source_stream), json!(sources));
            }
        }
    }

    #[test]
    fn retained_sources_and_escaped_prefix_count_toward_the_budget() {
        let result = ToolResult {
            text: format!(
                "{}\n{}",
                "\\".repeat(1_000),
                json!({"body": "\0".repeat(16_000)})
            ),
            sources: Some(vec![json!({"id": "\\".repeat(400)})]),
        };
        let snapshot = Snapshot::new("status", json!({}), result, String::new());
        let (stream, _) = drain(&snapshot);
        assert_eq!(reconstruct(&stream), json!({"body": "\0".repeat(16_000)}));
    }

    #[tokio::test]
    async fn cursors_bind_scope_revalidate_access_and_preserve_snapshots_and_sources() {
        let permitted = Arc::new(AtomicBool::new(true));
        let guard = permitted.clone();
        let revision = Arc::new(AtomicUsize::new(0));
        let counter = revision.clone();
        let handler: Handler = Arc::new(move |_, args, _| {
            let allowed = guard.load(Ordering::SeqCst);
            let revision = counter.fetch_add(1, Ordering::SeqCst);
            assert!(args.get("cursor").is_none());
            Box::pin(async move {
                if !allowed {
                    return Err(AssistantError::user("Scope revoked"));
                }
                Ok(ToolResult {
                    text: json!({"text": "large".repeat(18_000), "revision": revision}).to_string(),
                    sources: Some(vec![json!({"id": "source"})]),
                })
            })
        });
        let paged = bounded(handler, &["status", "history"]);
        let args = json!({"connection_id": "local", "workspace_id": "w1"});
        let first = paged("status", args.clone(), None).await.unwrap();
        let first_page: Value = serde_json::from_str(&first.text).unwrap();
        let mut next = args.clone();
        next["cursor"] = first_page["next_cursor"].clone();
        let second = paged("status", next.clone(), None).await.unwrap();
        assert_eq!(second.sources, first.sources);
        let replay = paged("status", next.clone(), None).await.unwrap();
        assert_eq!(replay, second);
        assert_eq!(revision.load(Ordering::SeqCst), 3);
        let mut stream = first_page["data"].as_str().unwrap().to_owned();
        let mut cursor = first_page["next_cursor"].clone();
        while !cursor.is_null() {
            let mut args = args.clone();
            args["cursor"] = cursor;
            let result = paged("status", args, None).await.unwrap();
            assert!(serialized_len(&result) <= MAX_BYTES);
            let page: Value = serde_json::from_str(&result.text).unwrap();
            stream.push_str(page["data"].as_str().unwrap());
            cursor = page["next_cursor"].clone();
        }
        assert_eq!(
            reconstruct(&stream),
            json!({"text": "large".repeat(18_000), "revision": 0})
        );
        let mut wrong = next.clone();
        wrong["workspace_id"] = json!("w2");
        assert!(paged("status", wrong, None).await.is_err());
        assert!(paged("history", next.clone(), None).await.is_err());
        permitted.store(false, Ordering::SeqCst);
        assert!(
            paged("status", next, None)
                .await
                .unwrap_err()
                .message()
                .contains("revoked")
        );
    }

    #[tokio::test]
    async fn oldest_cursor_expires_when_snapshot_count_is_exceeded() {
        let handler: Handler = Arc::new(|_, _, _| {
            Box::pin(async { Ok(ToolResult::text("cached page ".repeat(2_000))) })
        });
        let paged = bounded(handler, &["read"]);
        let first = paged("read", json!({}), None).await.unwrap();
        let first: Value = serde_json::from_str(&first.text).unwrap();
        let first_cursor = json!({"cursor": first["next_cursor"]});
        let mut latest_cursor = Value::Null;
        for _ in 0..MAX_SNAPSHOTS {
            let page = paged("read", json!({}), None).await.unwrap();
            let page: Value = serde_json::from_str(&page.text).unwrap();
            latest_cursor = json!({"cursor": page["next_cursor"]});
        }
        let error = paged("read", first_cursor, None).await.unwrap_err();
        assert!(error.message().contains("expired"));
        paged("read", latest_cursor, None).await.unwrap();
    }

    #[test]
    fn snapshot_byte_budget_evicts_oldest_and_refuses_oversized_reads() {
        let mut cache = SnapshotCache::default();
        let snapshot = |size| {
            Snapshot::new(
                "read",
                json!({}),
                ToolResult::text("x".repeat(size)),
                String::new(),
            )
        };
        cache
            .insert("first".into(), snapshot(MAX_SNAPSHOT_BYTES / 2))
            .unwrap();
        cache
            .insert("second".into(), snapshot(MAX_SNAPSHOT_BYTES / 2))
            .unwrap();
        assert!(cache.get("first").is_none());
        assert!(cache.get("second").is_some());
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.order.len(), 1);
        assert!(cache.bytes <= MAX_SNAPSHOT_BYTES);
        let bytes = cache.bytes;
        let error = cache
            .insert("oversized".into(), snapshot(MAX_SNAPSHOT_BYTES + 1))
            .unwrap_err();
        assert!(error.message().contains("budget"));
        assert!(cache.get("second").is_some());
        assert!(cache.get("oversized").is_none());
        assert_eq!(cache.bytes, bytes);
    }

    #[tokio::test]
    async fn scoped_pages_reject_changes_before_and_during_successful_rereads() {
        for kind in ["search", "read"] {
            let revision = Arc::new(AtomicUsize::new(0));
            let changed_during_read = Arc::new(AtomicBool::new(false));
            let calls = Arc::new(AtomicUsize::new(0));
            let state = revision.clone();
            let change = changed_during_read.clone();
            let counter = calls.clone();
            let handler: Handler = Arc::new(move |kind, _, _| {
                counter.fetch_add(1, Ordering::SeqCst);
                let hidden = change.load(Ordering::SeqCst);
                if hidden {
                    state.fetch_add(1, Ordering::SeqCst);
                }
                Box::pin(async move {
                    Ok(ToolResult::text(if hidden {
                        if kind == "search" {
                            "0 matching message(s).".to_owned()
                        } else {
                            "No archived session has that id.".to_owned()
                        }
                    } else {
                        "private search hit ".repeat(2_000)
                    }))
                })
            });
            let fingerprint = revision.clone();
            let paged = scoped_bounded(
                handler,
                &["search", "read"],
                Arc::new(move || fingerprint.load(Ordering::SeqCst).to_string()),
            );
            revision.store(1, Ordering::SeqCst);
            let first = paged(kind, json!({}), None).await.unwrap();
            let first: Value = serde_json::from_str(&first.text).unwrap();
            let next = json!({"cursor": first["next_cursor"]});
            assert!(next["cursor"].is_string());
            paged(kind, next.clone(), None).await.unwrap();
            revision.store(2, Ordering::SeqCst);
            let before = calls.load(Ordering::SeqCst);
            let error = paged(kind, next.clone(), None).await.unwrap_err();
            assert!(error.message().contains("scope changed"));
            assert_eq!(calls.load(Ordering::SeqCst), before);
            revision.store(1, Ordering::SeqCst);
            changed_during_read.store(true, Ordering::SeqCst);
            let error = paged(kind, next, None).await.unwrap_err();
            assert!(error.message().contains("scope changed"));
            let error = paged(kind, json!({}), None).await.unwrap_err();
            assert!(error.message().contains("scope changed"));
        }
    }

    #[test]
    fn catalog_teaches_continuation_for_every_paged_read() {
        use crate::tools::{Family, tools_of};
        let mut count = 0;
        for family in [
            Family::Workspace,
            Family::Task,
            Family::Tree,
            Family::Archive,
            Family::Work,
        ] {
            for tool in tools_of(family) {
                if tool.parameters["properties"].get("cursor").is_some() {
                    count += 1;
                    assert_eq!(tool.parameters["properties"]["cursor"]["maxLength"], 100);
                    assert!(tool.description.contains("next_cursor"));
                    assert!(tool.description.contains("done=true"));
                }
            }
        }
        assert_eq!(count, 12);
    }

    #[tokio::test]
    async fn small_results_are_unchanged_and_mutations_are_not_paged() {
        let result = ToolResult::text("small");
        let original = result.clone();
        let handler: Handler = Arc::new(move |_, _, _| {
            let result = result.clone();
            Box::pin(async move { Ok(result) })
        });
        let paged = bounded(handler, &["status"]);
        assert_eq!(paged("status", json!({}), None).await.unwrap(), original);
        assert_eq!(paged("move", json!({}), None).await.unwrap(), original);
        assert!(
            paged("status", json!({"cursor": "unknown:0"}), None)
                .await
                .is_err()
        );
        assert!(paged("status", json!({"cursor": 4}), None).await.is_err());
    }
}
