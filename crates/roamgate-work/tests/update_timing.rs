//! The time of an item update on a board of 5000 items (run by hand:
//! `cargo test --release -p roamgate-work --test update_timing --
//! --ignored --nocapture`; the board in the system's temporary
//! directory, or in `WORK_TIMING_DIR`: a disk's, for its fsync).

use std::sync::Arc;
use std::time::Instant;

use roamgate_base::paths::{DataContext, Platform};
use roamgate_work::store::{NoHistory, StoreWrites, WorkStore};
use serde_json::{Map, Value, json};

#[test]
#[ignore = "a measurement, run by hand"]
fn an_update_on_a_board_of_5000_items() {
    let dir = match std::env::var_os("WORK_TIMING_DIR") {
        Some(parent) => tempfile::tempdir_in(parent).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    let items: Vec<Value> = (0..5000)
        .map(|n| {
            json!({
                "id": format!("{n:016x}"),
                "project": "roamgate",
                "title": format!("An item of the board, number {n}, with a title of some length"),
                "state": "open",
                "tags": ["rust", "work-board"],
                "links": [{"kind": "commit", "sha": "0123456789abcdef0123456789abcdef01234567"}],
                "createdAt": "2026-11-20T10:00:00.000Z",
                "updatedAt": "2026-11-20T10:00:00.000Z",
                "by": "agent",
                "review": format!("work:{n:016x}"),
            })
        })
        .collect();
    std::fs::write(
        dir.path().join("work.json"),
        json!({"version": 1, "projects": [{"id": "roamgate", "name": "roamgate", "roots": [], "done": {"kind": "deployed"}}], "items": items}).to_string(),
    )
    .unwrap();
    let opened = Instant::now();
    let mut store = WorkStore::open(
        dir.path(),
        StoreWrites::Disk {
            context: DataContext::new(dir.path(), Platform::current(), None),
            can_write: None,
        },
        Arc::new(NoHistory),
        Arc::new(|| "2026-11-20T10:00:00.000Z".into()),
    )
    .unwrap();
    let opened = opened.elapsed();
    assert_eq!(store.items().len(), 5000);
    let rounds = 200;
    let started = Instant::now();
    for round in 0..rounds {
        let mut item = store.items()[round * 25].clone();
        item.state = "doing".into();
        item.updated_at = format!("2026-11-21T10:00:{:02}.000Z", round % 60);
        let mut change = Map::new();
        change.insert("state".into(), json!("doing"));
        store.save_item(item, Some(&change), None).unwrap();
    }
    let each = started.elapsed() / rounds as u32;
    println!("open (with any migration): {opened:?}; an item update: {each:?} (mean of {rounds})");
}
