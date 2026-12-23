//! A branch's review that follows its stack (a work item's branch link):
//! one review per branch, moved to the branch it sits on as its stack
//! moves, its comments with it.

use serde_json::json;

use super::*;
use crate::model::{ReviewStack, ReviewTarget};

fn range(base: &str, head: &str) -> ReviewTarget {
    ReviewTarget::Range {
        base: base.into(),
        head: head.into(),
        compare: false,
    }
}

fn open_stacked(service: &ReviewService, base: &str, asked: Option<&str>) -> ReviewSession {
    let mut stack = json!({});
    if let Some(asked) = asked {
        stack["asked"] = json!(asked);
    }
    service
        .open(&json!({
            "connectionId": "local", "root": "/repo", "workspaceId": "w1",
            "target": {"kind": "range", "base": base, "head": "task/pad-lists"},
            "stack": stack,
        }))
        .unwrap()
        .session
}

#[tokio::test]
async fn a_branch_s_review_is_one_review_moved_to_the_base_it_is_opened_with() {
    let kit = plain();
    let first = open_stacked(&kit.service, "task/props-macro", None);
    assert_eq!(first.target, range("task/props-macro", "task/pad-lists"));
    assert_eq!(first.stack, Some(ReviewStack::default()));
    let thread = kit
        .service
        .add_thread(&json!({
            "sessionId": first.id, "text": "Why here?",
            "anchor": {"path": "a.c", "line": 2, "side": "new"},
        }))
        .await
        .unwrap();
    // The branch below landed: opened again on main, the same review.
    let again = open_stacked(&kit.service, "main", Some("main"));
    assert_eq!(again.id, first.id);
    assert_eq!(again.target, range("main", "task/pad-lists"));
    assert_eq!(again.title, "main..task/pad-lists");
    assert_eq!(
        again.stack,
        Some(ReviewStack {
            asked: Some("main".into())
        })
    );
    let snapshot = kit.service.get(&json!({"sessionId": first.id})).unwrap();
    assert!(snapshot.threads.iter().any(|each| each.id == thread.id));
    // A review of that range opened by hand is not one that follows.
    let by_hand = kit
        .service
        .open(&json!({
            "connectionId": "local", "root": "/repo",
            "target": {"kind": "range", "base": "one", "head": "task/pad-lists"},
        }))
        .unwrap()
        .session;
    assert_ne!(by_hand.id, first.id);
    assert_eq!(by_hand.stack, None);
}

#[tokio::test]
async fn a_review_that_follows_its_stack_moves_when_its_branch_sits_on_another_base() {
    let host = Host {
        state: Some("a b".into()),
        ..Host::default()
    };
    *host.stack_base.lock().unwrap() = Some(Some("task/props-macro".into()));
    let kit = kit(host, Options::default());
    let session = open_stacked(&kit.service, "task/props-macro", None);
    let asked = json!({"sessionId": session.id});
    let read = || kit.service.state(&asked);
    read().await.unwrap();
    assert_eq!(kit.host.stack_reads.load(Ordering::SeqCst), 1);
    // Read again only every few seconds.
    read().await.unwrap();
    assert_eq!(kit.host.stack_reads.load(Ordering::SeqCst), 1);
    // The branch below landed and went: on main now.
    *kit.host.stack_base.lock().unwrap() = Some(Some("main".into()));
    kit.clock.advance(5_000);
    kit.pushes.lock().unwrap().clear();
    read().await.unwrap();
    let moved = kit.service.get(&json!({"sessionId": session.id})).unwrap();
    assert_eq!(moved.session.target, range("main", "task/pad-lists"));
    assert!(
        kit.pushes
            .lock()
            .unwrap()
            .iter()
            .any(|push| push["type"] == "session")
    );
    // The branch gone: the review stays as it was.
    *kit.host.stack_base.lock().unwrap() = Some(None);
    kit.clock.advance(5_000);
    kit.service
        .diff(&json!({"sessionId": session.id}))
        .await
        .unwrap();
    let kept = kit.service.get(&json!({"sessionId": session.id})).unwrap();
    assert_eq!(kept.session.target, range("main", "task/pad-lists"));
    // A review that does not follow a stack is never read for one.
    let reads = kit.host.stack_reads.load(Ordering::SeqCst);
    let plain = open_range(&kit.service);
    kit.clock.advance(5_000);
    kit.service
        .state(&json!({"sessionId": plain.id}))
        .await
        .unwrap();
    assert_eq!(kit.host.stack_reads.load(Ordering::SeqCst), reads);
}
