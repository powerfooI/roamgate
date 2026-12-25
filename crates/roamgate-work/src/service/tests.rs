//! server/src/work/service.test.ts, ported. The review service is a fake
//! with what the board asks of it (the TS file's fakeReviews); the tests
//! that drive the real review service in TS check here what the board
//! hands it (threads, authors, anchors) and where its comments go
//! (`owner_pane`): delivery and its prompts are the review service's,
//! ported with it (S19).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::model::By;
use crate::rpc::{handle_work_rpc, is_work_method};
use crate::store::{NoHistory, StoreWrites, WorkStore};
use crate::tools::{WORK_USER_TOOLS, work_tool, work_user_tool};
use roamgate_base::clock::TokioClock;
use roamgate_base::paths::{DataContext, Platform};

type GitFn = dyn Fn(&str, &[String], Option<&str>) -> GitRead + Send + Sync;
type ReadFn = dyn Fn(&str, &str, Option<&str>) -> Option<String> + Send + Sync;
type BranchFn = dyn Fn(&str, &str, Option<&str>, bool, Option<&str>) -> Option<Value> + Send + Sync;

/// An in-memory review store with what the board asks of it.
#[derive(Default)]
struct FakeReviews {
    /// Sessions in order: (session, threads).
    sessions: Mutex<Vec<(Value, Vec<Value>)>>,
    added: Mutex<Vec<(String, String, String)>>,
    images: Mutex<Vec<(String, String, usize)>>,
    next: Mutex<u64>,
}

impl FakeReviews {
    fn id(&self) -> String {
        let mut next = self.next.lock().unwrap();
        *next += 1;
        format!("{:016x}", *next)
    }

    fn snapshot(session: &Value, threads: &[Value]) -> ReviewSnapshot {
        ReviewSnapshot::from_value(json!({"session": session, "threads": threads})).unwrap()
    }

    fn find_now(&self, item: &str) -> Option<ReviewSnapshot> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .find(|(session, _)| session["target"] == json!({"kind": "work", "item": item}))
            .map(|(session, threads)| Self::snapshot(session, threads))
    }

    fn set(&self, snapshot: Value) {
        let mut sessions = self.sessions.lock().unwrap();
        let id = snapshot["session"]["id"].clone();
        sessions.retain(|(session, _)| session["id"] != id);
        sessions.push((
            snapshot["session"].clone(),
            snapshot["threads"].as_array().cloned().unwrap_or_default(),
        ));
    }

    fn threads_of(&self, session_id: &str) -> Vec<Value> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .find(|(session, _)| session["id"] == session_id)
            .map(|(_, threads)| threads.clone())
            .unwrap_or_default()
    }

    fn add(&self, session_id: &str, author: &str, text: &str, anchor: Value) -> ReviewThread {
        self.added
            .lock()
            .unwrap()
            .push((session_id.into(), author.into(), text.into()));
        let thread = json!({
            "id": self.id(),
            "sessionId": session_id,
            "kind": "discussion",
            "anchor": anchor,
            "comments": [{
                "id": self.id(),
                "author": author,
                "body": text,
                "createdAt": "2026-11-20T10:01:00.000Z",
                "updatedAt": "2026-11-20T10:01:00.000Z",
            }],
            "resolved": false,
            "createdAt": "2026-11-20T10:01:00.000Z",
            "updatedAt": "2026-11-20T10:01:00.000Z",
        });
        let mut sessions = self.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        threads.push(thread.clone());
        ReviewThread::from_value(thread).unwrap()
    }

    fn last_added(&self) -> (String, String, String) {
        self.added.lock().unwrap().last().cloned().unwrap()
    }
}

fn ready<T: Send + 'static>(value: T) -> BoxFuture<'static, T> {
    Box::pin(async move { value })
}

impl WorkReviews for FakeReviews {
    fn find(&self, item: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSnapshot>>> {
        ready(Ok(self.find_now(item)))
    }

    fn open(
        &self,
        item: &str,
        connection_id: &str,
        root: &str,
        title: &str,
    ) -> BoxFuture<'_, WorkResult<ReviewSnapshot>> {
        if let Some(found) = self.find_now(item) {
            return ready(Ok(found));
        }
        let session = json!({
            "id": self.id(),
            "connectionId": connection_id,
            "root": root,
            "title": title,
            "target": {"kind": "work", "item": item},
        });
        self.sessions
            .lock()
            .unwrap()
            .push((session.clone(), Vec::new()));
        ready(Ok(Self::snapshot(&session, &[])))
    }

    fn get(&self, review: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSnapshot>>> {
        let found = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .find(|(session, _)| session["id"].as_str().unwrap_or("").starts_with(review))
            .map(|(session, threads)| Self::snapshot(session, threads));
        ready(Ok(found))
    }

    fn session_of_comment(&self, id: &str) -> BoxFuture<'_, WorkResult<Option<ReviewSession>>> {
        let found =
            self.sessions
                .lock()
                .unwrap()
                .iter()
                .find_map(|(session, threads)| {
                    threads
                        .iter()
                        .any(|thread| {
                            thread["id"].as_str().unwrap_or("").starts_with(id)
                                || thread["comments"].as_array().into_iter().flatten().any(
                                    |comment| comment["id"].as_str().unwrap_or("").starts_with(id),
                                )
                        })
                        .then(|| ReviewSession::from_value(session.clone()).unwrap())
                });
        ready(Ok(found))
    }

    fn add_thread(
        &self,
        session_id: &str,
        author: &str,
        text: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        ready(Ok(self.add(session_id, author, text, anchor)))
    }

    fn move_thread(
        &self,
        session_id: &str,
        thread_id: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let mut sessions = self.sessions.lock().unwrap();
        let mut moved = None;
        for (_, threads) in sessions.iter_mut() {
            if let Some(at) = threads
                .iter()
                .position(|thread| thread["id"].as_str().unwrap_or("").starts_with(thread_id))
            {
                let mut thread = threads.remove(at);
                thread["sessionId"] = json!(session_id);
                thread["anchor"] = anchor.clone();
                moved = Some(thread);
                break;
            }
        }
        let Some(thread) = moved else {
            return ready(Err(WorkError::other("no such thread")));
        };
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        threads.push(thread.clone());
        ready(Ok(ReviewThread::from_value(thread).unwrap()))
    }

    fn set_anchor(
        &self,
        session_id: &str,
        thread_id: &str,
        anchor: Value,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let mut sessions = self.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        let thread = threads
            .iter_mut()
            .find(|thread| thread["id"] == thread_id)
            .expect("the thread");
        thread["anchor"] = anchor;
        ready(Ok(ReviewThread::from_value(thread.clone()).unwrap()))
    }

    fn add_image(
        &self,
        session_id: &str,
        kind: &str,
        data: Vec<u8>,
    ) -> BoxFuture<'_, WorkResult<String>> {
        let mut images = self.images.lock().unwrap();
        images.push((session_id.into(), kind.into(), data.len()));
        ready(Ok(format!("/images/{session_id}/{}.png", images.len())))
    }

    // As the review service: only the comment's author rewrites or deletes.
    fn edit_comment(
        &self,
        session_id: &str,
        comment_id: &str,
        author: &str,
        text: &str,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let mut sessions = self.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        for thread in threads.iter_mut() {
            let Some(comment) = thread["comments"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|comment| comment["id"] == comment_id)
            else {
                continue;
            };
            if comment["author"] != author {
                return ready(Err(WorkError::other(
                    "an agent can only edit its own comments",
                )));
            }
            comment["body"] = json!(text);
            return ready(Ok(ReviewThread::from_value(thread.clone()).unwrap()));
        }
        ready(Err(WorkError::other("no such comment")))
    }

    fn resolve(
        &self,
        session_id: &str,
        comment_id: &str,
        resolved: bool,
    ) -> BoxFuture<'_, WorkResult<ReviewThread>> {
        let mut sessions = self.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        let Some(thread) = threads.iter_mut().find(|thread| thread["id"] == comment_id) else {
            return ready(Err(WorkError::other("no such thread")));
        };
        thread["resolved"] = json!(resolved);
        ready(Ok(ReviewThread::from_value(thread.clone()).unwrap()))
    }

    fn delete_comment(
        &self,
        session_id: &str,
        comment_id: &str,
        author: &str,
    ) -> BoxFuture<'_, WorkResult<(String, Option<ReviewThread>)>> {
        let mut sessions = self.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(session, _)| session["id"] == session_id)
            .expect("the session");
        for at in 0..threads.len() {
            let comments = threads[at]["comments"].as_array().unwrap().clone();
            let Some(index) = comments
                .iter()
                .position(|comment| comment["id"] == comment_id)
            else {
                continue;
            };
            if comments[index]["author"] != author {
                return ready(Err(WorkError::other(
                    "an agent can only delete its own comments",
                )));
            }
            if index == 0 {
                let thread = threads.remove(at);
                return ready(Ok((thread["id"].as_str().unwrap().into(), None)));
            }
            threads[at]["comments"]
                .as_array_mut()
                .unwrap()
                .remove(index);
            return ready(Ok((
                comment_id.into(),
                Some(ReviewThread::from_value(threads[at].clone()).unwrap()),
            )));
        }
        ready(Err(WorkError::other("no such comment")))
    }
}

/// What the board asks of the server, faked; what it told, kept.
#[derive(Default)]
struct Fake {
    reviews: Option<Arc<FakeReviews>>,
    pushes: Mutex<Vec<WorkPush>>,
    notified: Mutex<Vec<String>>,
    cleared: Mutex<Vec<String>>,
    git: Option<Box<GitFn>>,
    branch_stack: Option<Box<BranchFn>>,
    read_file: Option<Box<ReadFn>>,
    sessions: Option<Vec<String>>,
    deployed: Mutex<Option<String>>,
    panes: Option<Mutex<Vec<Pane>>>,
    /// The panes are asked and never answer.
    panes_hang: bool,
    workspaces: Option<Vec<Workspace>>,
    generation: Option<u64>,
    /// The connections whose machines are offline.
    offline: Mutex<Vec<String>>,
    /// What the board logged.
    logs: Mutex<Vec<(String, Value)>>,
}

impl WorkDeps for Fake {
    fn publish(&self, push: WorkPush) {
        self.pushes.lock().unwrap().push(push);
    }
    fn reviews(&self) -> Option<&dyn WorkReviews> {
        self.reviews
            .as_deref()
            .map(|reviews| reviews as &dyn WorkReviews)
    }
    fn notify(&self, item: &WorkItem, publish: bool) {
        if publish {
            self.notified.lock().unwrap().push(item.id.clone());
        } else {
            self.cleared.lock().unwrap().push(item.id.clone());
        }
    }
    fn has_git(&self) -> bool {
        self.git.is_some()
    }
    fn git<'a>(
        &'a self,
        root: &'a str,
        args: Vec<String>,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, GitRead> {
        let read = self
            .git
            .as_ref()
            .map(|git| git(root, &args, connection_id))
            .unwrap_or_default();
        ready(read)
    }
    fn branch_stack<'a>(
        &'a self,
        root: &'a str,
        branch: &'a str,
        base: Option<&'a str>,
        list: bool,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<Value>> {
        let read = self
            .branch_stack
            .as_ref()
            .and_then(|read| read(root, branch, base, list, connection_id));
        ready(read)
    }
    fn has_read_file(&self) -> bool {
        self.read_file.is_some()
    }
    fn read_file<'a>(
        &'a self,
        root: &'a str,
        path: &'a str,
        connection_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<String>> {
        let read = self
            .read_file
            .as_ref()
            .and_then(|read| read(root, path, connection_id));
        ready(read)
    }
    fn sessions(&self) -> Option<BoxFuture<'_, WorkResult<Vec<String>>>> {
        self.sessions.clone().map(|sessions| ready(Ok(sessions)))
    }
    fn deployed(&self) -> Option<String> {
        self.deployed.lock().unwrap().clone()
    }
    fn own_root(&self) -> Option<String> {
        Some("/home/me/roamgate".into())
    }
    fn default_connection(&self) -> BoxFuture<'_, Option<String>> {
        ready(Some("desktop".into()))
    }
    fn has_places(&self) -> bool {
        self.panes.is_some() || self.panes_hang
    }
    fn connection_ids(&self) -> BoxFuture<'_, Vec<String>> {
        ready(vec!["desktop".into()])
    }
    fn panes<'a>(&'a self, _connection_id: &'a str) -> BoxFuture<'a, Result<Vec<Pane>, String>> {
        if self.panes_hang {
            return Box::pin(std::future::pending());
        }
        ready(Ok(self
            .panes
            .as_ref()
            .map(|panes| panes.lock().unwrap().clone())
            .unwrap_or_default()))
    }
    fn ready_panes<'a>(
        &'a self,
        connection_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<Vec<Pane>>, String>> {
        if self
            .offline
            .lock()
            .unwrap()
            .iter()
            .any(|id| id == connection_id)
        {
            return ready(Ok(None));
        }
        Box::pin(async move { self.panes(connection_id).await.map(Some) })
    }
    fn workspaces<'a>(
        &'a self,
        _connection_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Workspace>, String>> {
        ready(Ok(self.workspaces.clone().unwrap_or_default()))
    }
    fn generation<'a>(&'a self, _connection_id: &'a str) -> BoxFuture<'a, Option<u64>> {
        ready(self.generation)
    }
    fn log(&self, message: &str, fields: Value) {
        self.logs.lock().unwrap().push((message.to_owned(), fields));
    }
}

fn pane(id: &str, workspace: Option<&str>, cwd: Option<&str>) -> Pane {
    Pane {
        pane_id: id.into(),
        workspace_id: workspace.map(str::to_owned),
        cwd: cwd.map(str::to_owned),
        foreground_cwd: None,
    }
}

struct Kit {
    service: WorkService,
    fake: Arc<Fake>,
    reviews: Arc<FakeReviews>,
    dir: tempfile::TempDir,
}

impl Kit {
    fn pushes(&self) -> Vec<WorkPush> {
        self.fake.pushes.lock().unwrap().clone()
    }
    fn item(&self, id: &str) -> WorkItem {
        self.service.read(|store| store.item(id).cloned()).unwrap()
    }
}

fn store_at(dir: &std::path::Path) -> WorkStore {
    WorkStore::open(
        dir,
        StoreWrites::Disk {
            context: DataContext::new(dir, Platform::current(), None),
            can_write: None,
        },
        Arc::new(NoHistory),
        Arc::new(|| "2026-11-20T10:00:00.000Z".into()),
    )
    .unwrap()
}

/// 2026-11-20T10:00:00Z.
const EPOCH: i64 = 1_763_632_800_000;

fn setup_with(build: impl FnOnce(&mut Fake)) -> Kit {
    let reviews = Arc::new(FakeReviews::default());
    let mut fake = Fake {
        reviews: Some(reviews.clone()),
        ..Fake::default()
    };
    build(&mut fake);
    let fake = Arc::new(fake);
    let dir = roamgate_base::stale_temp::tempdir_until_thread_exit();
    let service = WorkService::new(
        store_at(dir.path()),
        fake.clone(),
        Arc::new(TokioClock::starting_at(EPOCH)),
    );
    Kit {
        service,
        fake,
        reviews,
        dir,
    }
}

fn setup() -> Kit {
    setup_with(|_| {})
}

fn p(value: Value) -> Params {
    value.as_object().cloned().unwrap()
}

fn user() -> WorkMeta {
    WorkMeta::user()
}

fn agent(caller: Option<&str>, address: Option<&str>) -> WorkMeta {
    WorkMeta {
        by: By::Agent,
        caller: caller.map(str::to_owned),
        address: address.map(str::to_owned),
        summary: None,
        subagent: None,
    }
}

fn links(item: &WorkItem) -> Value {
    json!(item.links)
}

fn answer_json(answer: &str) -> Value {
    serde_json::from_str(answer.split_once('\n').unwrap().1).unwrap()
}

async fn tool(
    kit: &Kit,
    name: &str,
    params: Value,
    caller: &str,
    address: Option<&str>,
) -> WorkResult<Value> {
    work_tool(
        &kit.service,
        name,
        &params,
        caller,
        address,
        By::Agent,
        None,
    )
    .await
    .map(|answer| answer_json(&answer))
}

fn has_ws_tag(item: &WorkItem) -> bool {
    item.tags.iter().any(|tag| tag.starts_with("ws:"))
}

/// A TODO file's review with one thread, as the coordinator kept them.
fn todo_review(resolved: bool) -> Value {
    json!({
        "session": {
            "id": "d22a2f86bc540f34",
            "connectionId": "desktop",
            "root": "/home/me/roamgate.worktrees",
            "title": "Roamgate TODO",
            "target": {"kind": "rendered", "path": "plans/todo.md"},
        },
        "threads": [{
            "id": "b057f8a2129c74bc",
            "sessionId": "d22a2f86bc540f34",
            "kind": "discussion",
            "anchor": {
                "path": "plans/todo.md",
                "line": 14,
                "text": "## Reviews and Files",
                "render": {"quote": "Reviews and Files"},
            },
            "comments": [
                {"id": "c1c1c1c1c1c1c1c1", "author": "you", "body": "**doing** Fold a reviewed chunk again\n\nDetails here.", "createdAt": "2026-11-20T09:01:00.000Z"},
                {"id": "c2c2c2c2c2c2c2c2", "author": "Claude", "body": "Taken.", "createdAt": "2026-11-20T09:02:00.000Z"},
            ],
            "resolved": resolved,
            "createdAt": "2026-11-20T09:01:00.000Z",
            "updatedAt": "2026-11-20T09:02:00.000Z",
        }],
    })
}

#[tokio::test(start_paused = true)]
async fn ranger_lists_beyond_200_items_without_changing_agent_work_list_limits() {
    let kit = setup();
    for index in 0..205 {
        kit.service
            .add(
                &p(json!({"project": "roamgate", "title": format!("Ranger pagination item {index}")})),
                &user(),
            )
            .await
            .unwrap();
    }
    let params = json!({"project": "roamgate"});
    let full = crate::tools::ranger_list(&kit.service, &params)
        .await
        .unwrap();
    let full = answer_json(&full);
    assert_eq!(full["count"], 205);
    assert_eq!(full["items"].as_array().unwrap().len(), 205);
    assert!(full.get("note").is_none());
    let agent = tool(&kit, "work_list", params, "Claude", None)
        .await
        .unwrap();
    assert_eq!(agent["count"], 205);
    assert_eq!(agent["items"].as_array().unwrap().len(), 200);
    assert!(agent["note"].as_str().unwrap().contains("first 200"));
}

#[tokio::test(start_paused = true)]
async fn seeds_the_roamgate_project_and_adds_moves_finishes_and_reopens_items() {
    let kit = setup();
    let service = &kit.service;
    let board = service.board().await.unwrap();
    assert_eq!(board["projects"][0]["id"], "roamgate");
    assert_eq!(board["projects"][0]["done"], json!({"kind": "deployed"}));
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "  Fix the keys  ", "tags": ["Reviews"], "owner": "desktop/w35:p1"})),
            &agent(Some("Claude in roamgate"), None),
        )
        .await
        .unwrap();
    assert_eq!(item.state, "open");
    assert_eq!(item.tags, ["reviews"]);
    assert_eq!(item.owner.as_ref().unwrap().session, "desktop/w35:p1");
    let summary = kit
        .pushes()
        .into_iter()
        .find(|push| push.summary.is_some())
        .unwrap();
    assert_eq!(summary.changed, ["items"]);
    assert_eq!(
        summary.summary.as_deref(),
        Some("Claude in roamgate added \"Fix the keys\"")
    );
    assert!(kit.fake.notified.lock().unwrap().is_empty());
    let for_you = service
        .update(
            &p(json!({"item": item.id, "state": "you", "ask": "Try the keys on the phone."})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(for_you.state, "you");
    assert_eq!(
        *kit.fake.notified.lock().unwrap(),
        std::slice::from_ref(&item.id)
    );
    let doing = service
        .update(
            &p(json!({"item": &item.id[..8], "state": "doing", "add_tags": ["phone"]})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(doing.tags, ["reviews", "phone"]);
    assert_eq!(
        *kit.fake.cleared.lock().unwrap(),
        std::slice::from_ref(&item.id)
    );
    service
        .update(&p(json!({"item": item.id, "state": "you"})), &user())
        .await
        .unwrap();
    assert_eq!(kit.fake.notified.lock().unwrap().len(), 2);
    let done = service
        .done(
            &p(json!({"item": item.id, "landed": {"commit": "abcdef1234", "subject": "Fix the keys"}})),
            &agent(None, None),
        )
        .unwrap();
    assert_eq!(done.state, "done");
    assert!(done.done_at.is_some());
    assert_eq!(
        links(&done),
        json!([{"kind": "commit", "sha": "abcdef1234", "subject": "Fix the keys"}])
    );
    let back = service
        .reopen(&p(json!({"item": item.id, "state": "verify"})), &user())
        .await
        .unwrap();
    assert_eq!(back.state, "verify");
    assert_eq!(back.done_at, None);
    assert!(
        service
            .reopen(&p(json!({"item": item.id, "state": "done"})), &user())
            .await
            .is_err()
    );
    assert!(
        service
            .update(&p(json!({"item": "ffffffff", "state": "open"})), &user())
            .await
            .unwrap_err()
            .message
            .contains("no work item")
    );
    let ids = |items: Vec<WorkItem>| items.into_iter().map(|item| item.id).collect::<Vec<_>>();
    assert_eq!(
        ids(service.list(&p(json!({"open": true})), None).await.unwrap()),
        std::slice::from_ref(&item.id)
    );
    assert_eq!(
        ids(service
            .list(&p(json!({"tags": ["phone"]})), None)
            .await
            .unwrap()),
        std::slice::from_ref(&item.id)
    );
    assert!(
        service
            .list(&p(json!({"tags": ["voice"]})), None)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn an_import_keeps_its_dates_and_its_source_and_the_same_source_changes_the_item() {
    let kit = setup();
    let service = &kit.service;
    let source = "imported from plans/todo.md line 107";
    let first = service
        .add(
            &p(json!({
                "project": "roamgate",
                "title": "Headset muting after each turn", "state": "done", "tags": ["voice"],
                "source": source, "created_at": "2026-11-19T08:00:00Z", "done_at": "2026-11-19T18:30:00.000Z",
            })),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(first.created_at, "2026-11-19T08:00:00.000Z");
    assert_eq!(first.done_at.as_deref(), Some("2026-11-19T18:30:00.000Z"));
    assert_eq!(first.source.as_deref(), Some(source));
    let again = service
        .add_or_update(
            &p(json!({
                "project": "roamgate",
                "title": "Headset muting after each turn", "state": "done", "tags": ["voice", "calls"],
                "text": "A description the item already has", "source": source, "created_at": "2026-11-19T08:00:00Z",
            })),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(again.item.id, first.id);
    assert!(again.updated);
    assert_eq!(json!(again.changed), json!({"tags": ["voice", "calls"]}));
    assert_eq!(again.ignored, Some(vec!["text".to_owned()]));
    assert_eq!(
        again.item.done_at.as_deref(),
        Some("2026-11-19T18:30:00.000Z")
    );
    let refused = service
        .add(
            &p(json!({"project": "roamgate", "title": "Headset (boom mic) muting after each turn", "source": source})),
            &agent(None, None),
        )
        .await
        .unwrap_err();
    assert!(
        refused.message.contains("exists in roamgate: ")
            && refused.message.contains("replace: true")
    );
    assert_eq!(kit.item(&first.id).title, "Headset muting after each turn");
    let retitled = service
        .add_or_update(
            &p(json!({"project": "roamgate", "title": "Headset (boom mic) muting after each turn", "source": source, "replace": true})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(
        json!(retitled.changed),
        json!({"title": "Headset (boom mic) muting after each turn"})
    );
    assert_eq!(retitled.item.tags, ["voice", "calls"]);
    let same = service
        .add_or_update(
            &p(json!({"project": "roamgate", "title": "Headset (boom mic) muting after each turn", "source": source})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert!(same.updated);
    assert_eq!(json!(same.changed), json!({}));
    service
        .project_set(&p(json!({"name": "gst2", "roots": ["/g"]})), &user())
        .await
        .unwrap();
    let other = service
        .add(
            &p(json!({"project": "gst2", "title": "Other", "source": source})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_ne!(other.id, first.id);
    assert!(
        service
            .add(
                &p(json!({"project": "roamgate", "title": "x", "created_at": "yesterday"})),
                &user()
            )
            .await
            .unwrap_err()
            .message
            .contains("created_at")
    );
}

#[tokio::test(start_paused = true)]
async fn declares_a_project_with_a_branch_rule_and_scopes_items_to_it() {
    let kit = setup();
    let service = &kit.service;
    let project = service
        .project_set(
            &p(json!({
                "name": "gst2",
                "roots": ["/home/me/gstreamer/2.0", {"connectionId": "desktop", "path": "/home/me/gstreamer/2.0/gstreamer"}],
                "done": {"kind": "branch", "root": "/home/me/gstreamer/2.0/gstreamer", "branch": "main"},
                "tags": ["rfc-0052"],
            })),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(project.id, "gst2");
    assert_eq!(
        json!(project.done),
        json!({"kind": "branch", "root": "/home/me/gstreamer/2.0/gstreamer", "branch": "main", "connectionId": "desktop"})
    );
    let item = service
        .add(
            &p(json!({"project": "gst2", "title": "Phase 6", "links": [{"kind": "branch", "name": "task/p6"}]})),
            &user(),
        )
        .await
        .unwrap();
    assert!(
        service
            .list(&p(json!({"project": "roamgate"})), None)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        service
            .list(&p(json!({"project": "gst2"})), None)
            .await
            .unwrap()[0]
            .id,
        item.id
    );
    assert!(
        service
            .add(&p(json!({"project": "nope", "title": "x"})), &user())
            .await
            .unwrap_err()
            .message
            .contains("no project nope")
    );
}

#[tokio::test(start_paused = true)]
async fn the_done_rule_a_commit_on_the_deployed_build_finishes_the_item_a_rebased_one_by_its_subject()
 {
    let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let seen = calls.clone();
    let kit = setup_with(move |fake| {
        fake.git = Some(Box::new(move |root, args, _| {
            let mut call = vec![root.to_owned()];
            call.extend(args.iter().cloned());
            seen.lock().unwrap().push(call);
            if args[0] == "merge-base" {
                return GitRead {
                    code: Some(if args[2].starts_with("aaaa") { 0 } else { 128 }),
                    stdout: String::new(),
                };
            }
            if args[0] == "log" && args.iter().any(|a| a == "--grep=Rebased fix") {
                return GitRead {
                    code: Some(0),
                    stdout: format!("{}\n", "c".repeat(40)),
                };
            }
            GitRead {
                code: Some(0),
                stdout: String::new(),
            }
        }));
    });
    let service = &kit.service;
    let landed = service
        .add(
            &p(json!({"project": "roamgate", "title": "Landed", "state": "verify", "links": [{"kind": "commit", "sha": "aaaa1111"}]})),
            &user(),
        )
        .await
        .unwrap();
    let rebased = service
        .add(
            &p(json!({"project": "roamgate", "title": "Rebased", "state": "doing", "links": [{"kind": "commit", "sha": "bbbb2222", "subject": "Rebased fix"}]})),
            &user(),
        )
        .await
        .unwrap();
    let unrelated = service
        .add(
            &p(json!({"project": "roamgate", "title": "No commit", "links": [{"kind": "pr", "url": "https://x/1"}]})),
            &user(),
        )
        .await
        .unwrap();
    let lost = service
        .add(
            &p(json!({"project": "roamgate", "title": "Lost", "links": [{"kind": "commit", "sha": "dddd3333"}]})),
            &user(),
        )
        .await
        .unwrap();
    service.link_roots_filled().await;
    assert_eq!(
        service.check().await.unwrap(),
        WorkChecked {
            landed: vec![],
            recorded: vec![],
            checked: 3
        }
    );
    let deployed = "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111";
    *kit.fake.deployed.lock().unwrap() = Some(deployed.into());
    let result = service.check().await.unwrap();
    assert_eq!(result.landed, std::slice::from_ref(&rebased.id));
    assert_eq!(result.recorded, std::slice::from_ref(&landed.id));
    let now = kit.item(&landed.id);
    assert_eq!(now.state, "verify");
    assert_eq!(now.done_at, None);
    assert_eq!(
        links(&now),
        json!([{"kind": "commit", "sha": "aaaa1111", "root": "/home/me/roamgate"}, {"kind": "deploy", "sha": deployed}])
    );
    assert_eq!(kit.item(&rebased.id).state, "done");
    assert_eq!(kit.item(&unrelated.id).state, "open");
    assert_eq!(kit.item(&lost.id).state, "open");
    let summaries: Vec<String> = kit
        .pushes()
        .into_iter()
        .filter_map(|push| push.summary)
        .filter(|summary| summary.contains("landed"))
        .collect();
    assert_eq!(
        summaries,
        [
            "Landed landed (landed aaaa1111aa), still to verify",
            "Rebased landed (landed aaaa1111aa)"
        ]
    );
    *kit.fake.deployed.lock().unwrap() = Some("eeee1111eeee1111eeee1111eeee1111eeee1111".into());
    assert!(service.check().await.unwrap().recorded.is_empty());
    assert_eq!(kit.item(&landed.id).links.len(), 2);
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|call| call[0] == "/home/me/roamgate" && call[1] == "merge-base")
    );
}

#[tokio::test(start_paused = true)]
async fn a_commit_or_branch_link_opens_in_the_checkout_that_holds_it_its_root_else_the_project_s_roots_else_a_plain_error()
 {
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = calls.clone();
    let kit = setup_with(move |fake| {
        fake.branch_stack = Some(Box::new(|root, branch, base, list, connection| {
            let commits = [
                json!({"sha": "f".repeat(40), "subject": format!("{root} on {}", connection.unwrap_or("-"))}),
            ];
            let mut stack = json!({
                "branch": branch, "headSha": "f".repeat(40),
                "base": base.unwrap_or("task/below"),
                "baseFrom": if base.is_some() { "link" } else { "stack" },
                "count": 1,
            });
            if list {
                stack["commits"] = json!(commits);
            }
            Some(stack)
        }));
        fake.git = Some(Box::new(move |root, args, _| {
            seen.lock().unwrap().push(args.join(" "));
            let held: &[&str] = match root {
                "/g/2.0/gstreamer" => &["refs:feature"],
                "/g/gstreamer2.worktrees/caps" => &["abcd1234"],
                _ => &[],
            };
            let code = if args[0] == "cat-file" {
                if held
                    .iter()
                    .any(|sha| args[2] == format!("{sha}^{{commit}}"))
                {
                    0
                } else {
                    128
                }
            } else if args[0] == "rev-parse" && args[1] == "--verify" {
                let name = args[3].replace("^{commit}", "");
                if held.contains(&format!("refs:{name}").as_str()) {
                    0
                } else {
                    1
                }
            } else {
                1
            };
            GitRead {
                code: Some(code),
                stdout: String::new(),
            }
        }));
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({
                "name": "gst2",
                "roots": [
                    {"connectionId": "desktop", "path": "/g/2.0/gstreamer"},
                    {"connectionId": "desktop", "path": "/g/gstreamer2.worktrees/caps"},
                    {"connectionId": "desktop", "path": "/g/not-a-repo"},
                ],
                "done": {"kind": "branch", "root": "/g/2.0/gstreamer", "branch": "main"},
            })),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(
                json!({"project": "gst2", "title": "Caps", "state": "doing", "links": [
                    {"kind": "commit", "sha": "abcd1234", "subject": "caps: fix"},
                    {"kind": "branch", "name": "feature"},
                    {"kind": "commit", "sha": "eeee9999"},
                ]}),
            ),
            &agent(None, None),
        )
        .await
        .unwrap();
    service.link_roots_filled().await;
    assert_eq!(
        links(&kit.item(&item.id)),
        json!([
            {"kind": "commit", "sha": "abcd1234", "subject": "caps: fix", "root": "/g/gstreamer2.worktrees/caps"},
            {"kind": "branch", "name": "feature", "root": "/g/2.0/gstreamer"},
            {"kind": "commit", "sha": "eeee9999"},
        ])
    );
    let lookups = |calls: &Arc<Mutex<Vec<String>>>| {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| *call == "cat-file -e eeee9999^{commit}")
            .count()
    };
    assert_eq!(lookups(&calls), 3);
    service
        .update(
            &p(json!({"item": item.id, "add_tags": ["x"]})),
            &agent(None, None),
        )
        .await
        .unwrap();
    service.link_roots_filled().await;
    assert_eq!(lookups(&calls), 3);
    let target = |link: Value| {
        let params = p(json!({"item": item.id, "link": link}));
        async move {
            service
                .link_target(&params)
                .await
                .map(|target| target.to_json())
        }
    };
    let caps = json!({"connectionId": "desktop", "root": "/g/gstreamer2.worktrees/caps"});
    assert_eq!(
        target(json!(kit.item(&item.id).links[0])).await.unwrap(),
        caps
    );
    assert_eq!(
        target(json!({"kind": "commit", "sha": "abcd1234"}))
            .await
            .unwrap(),
        caps
    );
    assert_eq!(
        target(json!({"kind": "deploy", "sha": "abcd1234", "branch": "main"}))
            .await
            .unwrap(),
        caps
    );
    assert_eq!(
        target(json!({"kind": "branch", "name": "feature"}))
            .await
            .unwrap(),
        json!({"connectionId": "desktop", "root": "/g/2.0/gstreamer"})
    );
    assert_eq!(
        target(json!({"kind": "commit", "sha": "eeee9999"}))
            .await
            .unwrap_err()
            .message,
        "This commit is not in any of the project's repositories"
    );
    assert_eq!(
        target(json!({"kind": "branch", "name": "gone"}))
            .await
            .unwrap_err()
            .message,
        "The branch gone is not in any of the project's repositories"
    );
    assert!(
        target(json!({"kind": "pr", "url": "https://x/1"}))
            .await
            .unwrap_err()
            .message
            .contains("only commit, branch and landing links")
    );
    assert_eq!(
        handle_work_rpc(
            service,
            "bridge.work.link_target",
            &p(json!({"item": item.id, "link": {"kind": "branch", "name": "feature"}}))
        )
        .await
        .unwrap(),
        json!({"target": {"connectionId": "desktop", "root": "/g/2.0/gstreamer"}})
    );
    // A branch link's commits as they are now: read in the checkout that
    // holds it, against its own base when it names one.
    let branch = |link: Value| {
        let params = p(json!({"item": item.id, "link": link}));
        async move { handle_work_rpc(service, "bridge.work.branch", &params).await }
    };
    let read = branch(json!({"kind": "branch", "name": "feature"}))
        .await
        .unwrap();
    assert_eq!(
        read["target"],
        json!({"connectionId": "desktop", "root": "/g/2.0/gstreamer"})
    );
    assert_eq!(read["stack"]["base"], "task/below");
    assert_eq!(read["stack"]["baseFrom"], "stack");
    assert_eq!(
        read["stack"]["commits"][0]["subject"],
        "/g/2.0/gstreamer on desktop"
    );
    // Counted only, its commits not read until they are shown.
    let params = p(json!({"item": item.id, "commits": false,
        "link": {"kind": "branch", "name": "feature"}}));
    let read = handle_work_rpc(service, "bridge.work.branch", &params)
        .await
        .unwrap();
    assert_eq!(read["stack"]["count"], 1);
    assert_eq!(read["stack"].get("commits"), None);
    let read = branch(json!({"kind": "branch", "name": "feature", "base": "main"}))
        .await
        .unwrap();
    assert_eq!(read["stack"]["base"], "main");
    assert_eq!(read["stack"]["baseFrom"], "link");
    assert_eq!(
        branch(json!({"kind": "commit", "sha": "abcd1234"}))
            .await
            .unwrap_err()
            .message,
        "only a branch link has commits"
    );
    assert_eq!(
        branch(json!({"kind": "branch", "name": "feature", "base": "-x"}))
            .await
            .unwrap_err()
            .message,
        "link.base must be a branch name"
    );
    // A branch link's base given again replaces the link's.
    service
        .update(
            &p(json!({"item": item.id, "add_links": [
                {"kind": "branch", "name": "feature", "root": "/g/2.0/gstreamer", "base": "task/props"},
            ]})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(
        links(&kit.item(&item.id))[1],
        json!({"kind": "branch", "name": "feature", "root": "/g/2.0/gstreamer", "base": "task/props"})
    );
}

#[tokio::test(start_paused = true)]
async fn a_file_link_gets_the_project_s_checkout_that_has_it_and_opens_there_on_its_connection() {
    let reads: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = reads.clone();
    let kit = setup_with(move |fake| {
        fake.read_file = Some(Box::new(move |root, path, connection| {
            seen.lock()
                .unwrap()
                .push(format!("{}:{root}/{path}", connection.unwrap_or("")));
            (root == "/g/meta" && path == "plans/agent-prompts.md").then(|| "# Plan".to_owned())
        }));
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "gst2", "roots": [
                {"connectionId": "desktop", "path": "/g/2.0/gstreamer"},
                {"connectionId": "mac", "path": "/g/meta"},
            ], "done": {"kind": "deployed"}})),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({"project": "gst2", "title": "Prompts", "links": [
                {"kind": "file", "path": "plans/agent-prompts.md", "line": 4},
                {"kind": "file", "path": "plans/gone.md"},
                {"kind": "file", "path": "/g/2.0/gstreamer/README.md"},
            ]})),
            &agent(None, None),
        )
        .await
        .unwrap();
    service.link_roots_filled().await;
    let now = kit.item(&item.id);
    assert_eq!(
        links(&now),
        json!([
            {"kind": "file", "path": "plans/agent-prompts.md", "root": "/g/meta", "line": 4},
            {"kind": "file", "path": "plans/gone.md"},
            {"kind": "file", "path": "/g/2.0/gstreamer/README.md"},
        ])
    );
    assert!(
        reads
            .lock()
            .unwrap()
            .contains(&"mac:/g/meta/plans/agent-prompts.md".to_owned())
    );
    let target = |index: usize| {
        let params = p(json!({"item": item.id, "link": now.links[index]}));
        async move { service.link_target(&params).await.unwrap().to_json() }
    };
    assert_eq!(
        target(0).await,
        json!({"connectionId": "mac", "root": "/g/meta", "path": "plans/agent-prompts.md"})
    );
    assert_eq!(
        target(1).await,
        json!({"connectionId": "desktop", "root": "/g/2.0/gstreamer", "path": "plans/gone.md"})
    );
    assert_eq!(
        target(2).await,
        json!({"connectionId": "desktop", "root": "/g/2.0/gstreamer", "path": "/g/2.0/gstreamer/README.md"})
    );
}

#[tokio::test(start_paused = true)]
async fn existing_items_commit_links_without_a_root_get_one_when_the_service_starts_the_deployed_rule_this_roamgate_s_checkout()
 {
    let dir = roamgate_base::stale_temp::tempdir_until_thread_exit();
    let clock: SharedClock = Arc::new(TokioClock::starting_at(EPOCH));
    let before = WorkService::new(
        store_at(dir.path()),
        Arc::new(Fake::default()),
        clock.clone(),
    );
    let old = before
        .add(
            &p(
                json!({"project": "roamgate", "title": "Gaming", "state": "done", "links": [
                    {"kind": "commit", "sha": "85bbb76eafbcb5973af4f8070bbebb500dcdded5"},
                    {"kind": "branch", "name": "up/voice-setup"},
                ]}),
            ),
            &agent(None, None),
        )
        .await
        .unwrap();
    let fake = Fake {
        git: Some(Box::new(|root, args, _| GitRead {
            code: Some(if root == "/home/me/roamgate" && args[0] != "merge-base" {
                0
            } else {
                1
            }),
            stdout: String::new(),
        })),
        ..Fake::default()
    };
    let after = WorkService::new(store_at(dir.path()), Arc::new(fake), clock);
    after.backfill_link_roots().await;
    let item = after.read(|store| store.item(&old.id).cloned()).unwrap();
    assert_eq!(
        links(&item),
        json!([
            {"kind": "commit", "sha": "85bbb76eafbcb5973af4f8070bbebb500dcdded5", "root": "/home/me/roamgate"},
            {"kind": "branch", "name": "up/voice-setup", "root": "/home/me/roamgate"},
        ])
    );
    assert_eq!(item.updated_at, old.updated_at);
}

#[test]
fn a_decision_is_decided_by_its_ticked_box_or_by_its_heading_s_answered_line_rfc_0053() {
    let rfc = [
        "## Decisions",
        "",
        "### D1. Crates and the sink's name",
        "",
        "> **Answered 2026-11-11:** \"Follow gst-plugins-rs\".",
        "",
        "### D2. Formats",
        "",
        "Open: packed RGB only?",
        "",
        "### D3: Timestamps",
        "",
        "> **Decided:** none.",
        "",
        "## Later",
        "",
        "- [ ] **D13** The staged add.",
        "- [x] **D14** Plain first.",
    ]
    .join("\n");
    assert!(decision_decided(&rfc, "D1"));
    assert!(!decision_decided(&rfc, "D2"));
    assert!(decision_decided(&rfc, "D3"));
    assert!(!decision_decided(&rfc, "D13"));
    assert!(decision_decided(&rfc, "D14"));
    assert!(!decision_decided(
        "### D13. Staged\n\n> **Answered:** yes",
        "D1"
    ));
    assert!(!decision_decided("- [x] **D14** done", "D1"));
}

#[tokio::test(start_paused = true)]
async fn an_owner_s_session_must_be_one_roamgate_manages_its_task_is_taken_as_given() {
    let kit = setup_with(|fake| {
        fake.sessions = Some(vec!["desktop/w35:p1".into(), "mac/w2:p4".into()]);
    });
    let service = &kit.service;
    let refused = service
        .add(
            &p(json!({"project": "roamgate", "title": "Nobody's", "owner": {"session": "desktop/w99:p9"}})),
            &agent(None, None),
        )
        .await
        .unwrap_err();
    assert!(
        refused
            .message
            .starts_with("no agent session Roamgate manages is at desktop/w99:p9; agent_sessions")
    );
    assert!(refused.message.contains("such as desktop/w35:p1"));
    assert_eq!(refused.code, Some("not_found"));
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "A subagent's", "owner": {"session": "mac/w2:p4", "task": "a0a5b2a0a1e034112"}})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(
        item.owner.as_ref().unwrap().task.as_deref(),
        Some("a0a5b2a0a1e034112")
    );
    assert!(
        service
            .update(
                &p(json!({"item": item.id, "owner": {"session": "gone/w1:p1"}})),
                &agent(None, None)
            )
            .await
            .unwrap_err()
            .message
            .contains("no agent session Roamgate manages is at gone/w1:p1")
    );
    let moved = service
        .update(
            &p(json!({"item": item.id, "owner": {"session": "mac/w2:p4", "task": "ffff"}})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(moved.owner.unwrap().task.as_deref(), Some("ffff"));
    let loose = setup();
    let any = loose
        .service
        .add(
            &p(json!({"project": "roamgate", "title": "Any", "owner": {"session": "x/y:z"}})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(any.owner.unwrap().session, "x/y:z");
}

#[tokio::test(start_paused = true)]
async fn a_subagent_s_call_makes_the_item_its_own_and_its_spawner_s_names_the_one_spawned() {
    let kit = setup();
    let service = &kit.service;
    let me = "desktop/w4E:p1";
    let sub = |id: &str, spawned: bool| {
        agent(Some("Claude"), Some(me)).with_subagent(Some(CallSubagent {
            id: id.into(),
            spawned,
        }))
    };
    let task = |item: &WorkItem| item.owner.as_ref().and_then(|owner| owner.task.clone());
    // Added doing by a subagent: its session's, the subagent its task.
    let added = service
        .add(
            &p(json!({"project": "roamgate", "title": "Gienger", "state": "doing"})),
            &sub("a1", false),
        )
        .await
        .unwrap();
    assert_eq!(added.owner.as_ref().unwrap().session, me);
    assert_eq!(task(&added).as_deref(), Some("a1"));
    // Taken (doing) by another subagent of the session: now its.
    let open = service
        .add(
            &p(json!({"project": "roamgate", "title": "Strengths"})),
            &agent(Some("Claude"), Some(me)),
        )
        .await
        .unwrap();
    let taken = service
        .update(
            &p(json!({"item": open.id, "state": "doing"})),
            &sub("b2", false),
        )
        .await
        .unwrap();
    assert_eq!(task(&taken).as_deref(), Some("b2"));
    // An owner given as the session's own, with no task: the subagent's.
    let given = service
        .update(&p(json!({"item": open.id, "owner": me})), &sub("c3", false))
        .await
        .unwrap();
    assert_eq!(task(&given).as_deref(), Some("c3"));
    // A task given stands; another session's owner is left alone.
    let other = service
        .update(
            &p(json!({"item": open.id, "owner": {"session": "mac/w1:p1"}})),
            &sub("d4", false),
        )
        .await
        .unwrap();
    assert_eq!(task(&other), None);
    let theirs = service
        .update(
            &p(json!({"item": open.id, "state": "doing"})),
            &sub("e5", false),
        )
        .await
        .unwrap();
    assert_eq!(theirs.owner.as_ref().unwrap().session, "mac/w1:p1");
    assert_eq!(task(&theirs), None);
    // A subagent's other changes (a title) take nothing.
    let titled = service
        .update(
            &p(json!({"item": added.id, "title": "Gienger, half twist"})),
            &sub("f6", false),
        )
        .await
        .unwrap();
    assert_eq!(task(&titled).as_deref(), Some("a1"));
    // The main loop, its mod having seen a subagent spawned for an item it
    // owns: that subagent's, with no other change; not another's item.
    let mine = service
        .add(
            &p(json!({"project": "roamgate", "title": "Mine", "state": "doing"})),
            &agent(Some("Claude"), Some(me)),
        )
        .await
        .unwrap();
    assert_eq!(task(&mine), None);
    let spawned = service
        .update(&p(json!({"item": mine.id})), &sub("g7", true))
        .await
        .unwrap();
    assert_eq!(task(&spawned).as_deref(), Some("g7"));
    let not_mine = service
        .update(&p(json!({"item": open.id})), &sub("h8", true))
        .await
        .unwrap();
    assert_eq!(task(&not_mine), None);
    // Through the tool, as the socket gives it.
    let answer = work_tool(
        service,
        "work_update",
        &json!({"item": mine.id, "state": "doing"}),
        "Claude",
        Some(me),
        By::Agent,
        Some(CallSubagent {
            id: "i9".into(),
            spawned: false,
        }),
    )
    .await
    .unwrap();
    assert_eq!(answer_json(&answer)["item"]["owner_task"], "i9");
}

#[tokio::test(start_paused = true)]
async fn an_agent_rewrites_or_deletes_its_own_comments_on_an_item_not_the_user_s_nor_another_agent_s()
 {
    let kit = setup();
    let service = &kit.service;
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "Comments", "owner": {"session": "desktop/w35:p1"}, "text": "First words"})),
            &agent(Some("Claude in roamgate"), Some("desktop/w35:p1")),
        )
        .await
        .unwrap();
    let session = service
        .threads(&item.id, false)
        .await
        .unwrap()
        .unwrap()
        .session
        .id;
    let mine = kit.reviews.threads_of(&session)[0]["comments"][0].clone();
    assert_eq!(mine["author"], "Claude");
    let mine = mine["id"].as_str().unwrap().to_owned();
    let users = kit.reviews.add(
        &session,
        "you",
        "Please look",
        json!({"work": {"item": item.id}}),
    );
    let told = kit.reviews.add(
        &session,
        "Codex in gst2",
        "Taken.",
        json!({"work": {"item": item.id}}),
    );
    let meta = agent(Some("Claude in roamgate"), None);
    let edited = service
        .comment_edit(
            &p(json!({"comment": mine, "text": "Better words"})),
            &meta,
            true,
        )
        .await
        .unwrap();
    assert_eq!(edited.item.id, item.id);
    assert_eq!(
        edited.thread.as_ref().unwrap().comments[0].body,
        "Better words"
    );
    let refused = service
        .comment_edit(
            &p(json!({"comment": users.comments[0].id, "text": "Mine now"})),
            &meta,
            true,
        )
        .await
        .unwrap_err();
    assert!(
        refused
            .message
            .contains("only edit its own comments (this one is by you)")
    );
    assert_eq!(refused.code, Some("forbidden"));
    assert!(
        service
            .comment_edit(&p(json!({"comment": told.comments[0].id})), &meta, false)
            .await
            .unwrap_err()
            .message
            .contains("only delete its own comments")
    );
    let theirs = service
        .comment_edit(
            &p(json!({"comment": told.comments[0].id, "text": "Done."})),
            &agent(Some("Codex in gst2"), None),
            true,
        )
        .await
        .unwrap();
    assert_eq!(theirs.thread.unwrap().comments[0].body, "Done.");
    assert!(
        service
            .comment_edit(&p(json!({"comment": told.id, "text": "x"})), &meta, true)
            .await
            .unwrap_err()
            .message
            .contains("give the comment's own id")
    );
    let gone = service
        .comment_edit(&p(json!({"comment": mine})), &meta, false)
        .await
        .unwrap();
    assert_eq!(
        gone.deleted.as_deref(),
        Some(edited.thread.unwrap().id.as_str())
    );
    assert!(gone.thread.is_none());
    assert_eq!(kit.reviews.threads_of(&session).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_design_doc_is_the_item_s_description_set_whole_revised_in_place_its_questions_asked_on_its_parts_its_versions_kept()
 {
    let kit = setup();
    let service = &kit.service;
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "Data history", "text": "Keep everything in git"})),
            &user(),
        )
        .await
        .unwrap();
    let session = service
        .threads(&item.id, false)
        .await
        .unwrap()
        .unwrap()
        .session
        .id;
    let users = kit.reviews.threads_of(&session)[0].clone();
    let users_comment = users["comments"][0]["id"].as_str().unwrap().to_owned();
    kit.reviews.add(
        &session,
        "you",
        "Not too often",
        json!({"work": {"item": item.id}, "message": {"thread": users["id"], "comment": users_comment, "quote": "Keep everything"}}),
    );
    let doc = format!(
        "# Data history\n\n{}\n\n## Approach\n\nA copy in **git** of every store.\n\n## Scope\n\nEvery area.\n",
        "Some long words of the design. ".repeat(1000)
    );
    let meta = agent(Some("Claude in roamgate"), Some("desktop/w35:p1"));
    let set = service
        .update(&p(json!({"item": item.id, "text": doc})), &meta)
        .await
        .unwrap();
    assert_eq!(set.questions, None);
    let threads = service
        .threads(&item.id, false)
        .await
        .unwrap()
        .unwrap()
        .threads;
    let description = crate::shared::work_description_thread(&threads, &set.created_at)
        .unwrap()
        .clone();
    assert_ne!(json!(description.id), users["id"]);
    assert_eq!(description.comments[0].author, "Claude");
    assert_eq!(description.comments[0].body, doc.trim());
    let former = threads
        .iter()
        .find(|thread| json!(thread.id) == users["id"])
        .unwrap();
    assert_eq!(former.anchor["work"], json!({"item": item.id}));
    // The agent's questions on parts of the description.
    let comment = description.comments[0].id.clone();
    for (text, quote) in [
        ("Every store?", "A copy in git of every store."),
        ("Every area?", "Every area."),
    ] {
        kit.reviews.add(
            &session,
            "Claude",
            text,
            json!({"work": {"item": item.id}, "message": {"thread": description.id, "comment": comment, "quote": quote}}),
        );
    }
    let threads = service
        .threads(&item.id, false)
        .await
        .unwrap()
        .unwrap()
        .threads;
    service.questions_seen(&item.id, &threads).unwrap();
    assert_eq!(kit.item(&item.id).questions, Some(2));
    // The first answered: the decision written into the text, the thread
    // resolved.
    let decided = doc.replace(
        "A copy in **git** of every store.",
        "A copy in **git** of every store (decided 2026-11-22: \"every store\").",
    );
    service
        .update(&p(json!({"item": item.id, "text": decided})), &meta)
        .await
        .unwrap();
    {
        let mut sessions = kit.reviews.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(each, _)| each["id"] == session)
            .unwrap();
        let asked = threads
            .iter_mut()
            .find(|thread| thread["comments"][0]["body"] == "Every store?")
            .unwrap();
        asked["resolved"] = json!(true);
    }
    let threads = service
        .threads(&item.id, false)
        .await
        .unwrap()
        .unwrap()
        .threads;
    service.questions_seen(&item.id, &threads).unwrap();
    assert_eq!(kit.item(&item.id).questions, Some(1));
    let same = crate::shared::work_description_thread(&threads, &item.created_at)
        .unwrap()
        .clone();
    assert_eq!(same.id, description.id);
    assert!(
        same.comments[0]
            .body
            .contains("(decided 2026-11-22: \"every store\")")
    );
    let versions: Vec<Value> = service
        .description_versions(&kit.item(&item.id))
        .into_iter()
        .map(|each| each["text"].clone())
        .collect();
    assert_eq!(
        versions,
        [json!(doc.trim()), json!("Keep everything in git")]
    );
    let listed = tool(
        &kit,
        "work_list",
        json!({"item": item.id, "versions": true}),
        "Claude in roamgate",
        None,
    )
    .await
    .unwrap();
    assert_eq!(listed["item"]["open_questions"], 1);
    assert!(
        listed["description"]
            .as_str()
            .unwrap()
            .contains("Every area.")
    );
    assert_eq!(listed["description_versions"].as_array().unwrap().len(), 2);
    let again = service
        .change(
            &p(json!({"item": item.id, "text": same.comments[0].body})),
            &meta,
        )
        .await
        .unwrap();
    assert!(again.changed.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_item_s_threads_are_a_review_of_the_item_its_comments_going_to_the_owner_s_pane() {
    let kit = setup();
    let service = &kit.service;
    let own = service
        .add(
            &p(json!({"project": "roamgate", "title": "Mine", "owner": "desktop/w35:p1"})),
            &agent(Some("Claude in roamgate"), Some("desktop/w35:p1")),
        )
        .await
        .unwrap();
    assert!(service.threads(&own.id, false).await.unwrap().is_none());
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "Talk", "owner": {"session": "desktop/w35:p1", "task": "a1b2c3"}})),
            &user(),
        )
        .await
        .unwrap();
    let snapshot = service.threads(&item.id, false).await.unwrap().unwrap();
    assert_eq!(
        snapshot.session.target,
        json!({"kind": "work", "item": item.id})
    );
    assert_eq!(snapshot.session.connection_id, "desktop");
    assert_eq!(
        kit.item(&item.id).review.as_deref(),
        Some(snapshot.session.id.as_str())
    );
    assert_eq!(
        *kit.reviews.added.lock().unwrap(),
        [(snapshot.session.id.clone(), "you".into(), "Talk".into())]
    );
    assert_eq!(snapshot.threads[0].anchor["work"], json!({"item": item.id}));
    assert_eq!(
        service
            .threads(&item.id, true)
            .await
            .unwrap()
            .unwrap()
            .session
            .id,
        snapshot.session.id
    );
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    assert_eq!(service.owner_pane(&item.id, "mac").await, None);
    let thread = service
        .comment(&p(json!({"item": item.id, "text": "Take it"})), "Claude")
        .await
        .unwrap();
    assert_eq!(
        kit.reviews.last_added(),
        (
            snapshot.session.id.clone(),
            "Claude".into(),
            "Take it".into()
        )
    );
    assert_eq!(thread.anchor["work"], json!({"item": item.id}));
    assert_eq!(
        service
            .owner_target(&p(json!({"item": item.id})))
            .await
            .unwrap(),
        None
    );
    let with_panes = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w35:p1", Some("w35"), None)]));
        fake.generation = Some(3);
    });
    let owned = with_panes
        .service
        .add(
            &p(json!({"project": "roamgate", "title": "Owned", "owner": {"session": "desktop/w35:p1", "task": "a1b2c3"}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(
        with_panes
            .service
            .owner_target(&p(json!({"item": owned.id})))
            .await
            .unwrap()
            .unwrap()
            .to_json(),
        json!({"connectionId": "desktop", "runtimeGeneration": 3, "workspaceId": "w35", "paneId": "w35:p1", "task": "a1b2c3"})
    );
}

#[tokio::test(start_paused = true)]
async fn a_thread_on_an_item_s_comment_is_kept_under_it_listed_with_its_parent_and_delivered_with_its_quote()
 {
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w35:p1", Some("w35"), None)]));
    });
    let service = &kit.service;
    let item = service
        .add(&p(json!({"title": "Nest me"})), &user())
        .await
        .unwrap();
    service
        .update(
            &p(json!({"item": item.id, "owner": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let session = service
        .threads(&item.id, true)
        .await
        .unwrap()
        .unwrap()
        .session
        .id;
    // Its comments go to the owner's pane, where the review service
    // delivers them with their quote.
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    let parent = kit.reviews.add(
        &session,
        "you",
        "Please look",
        json!({"work": {"item": item.id}}),
    );
    {
        let mut sessions = kit.reviews.sessions.lock().unwrap();
        let (_, threads) = sessions
            .iter_mut()
            .find(|(each, _)| each["id"] == session)
            .unwrap();
        let thread = threads
            .iter_mut()
            .find(|thread| thread["id"] == parent.id)
            .unwrap();
        thread["comments"].as_array_mut().unwrap().push(json!({
            "id": "5a1d5a1d5a1d5a1d", "author": "Claude", "body": "Done: the box opens.", "createdAt": "2026-11-20T10:02:00.000Z",
        }));
    }
    let quoted = kit.reviews.add(
        &session,
        "you",
        "Which box?",
        json!({"work": {"item": item.id}, "message": {"thread": parent.id, "comment": "5a1d5a1d5a1d5a1d", "quote": "the box opens"}}),
    );
    let whole = kit.reviews.add(
        &session,
        "you",
        "Thanks",
        json!({"work": {"item": item.id}, "message": {"thread": parent.id, "comment": "5a1d5a1d5a1d5a1d"}}),
    );
    let listed = tool(&kit, "work_list", json!({"item": item.id}), "Claude", None)
        .await
        .unwrap();
    let roots: Vec<&Value> = listed["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| &each["thread"])
        .collect();
    assert_eq!(roots, [&json!(parent.id)]);
    assert!(
        listed["comments"][0]["comments"][0]
            .get("threads")
            .is_none()
    );
    let under = &listed["comments"][0]["comments"][1];
    assert_eq!(under["id"], "5a1d5a1d5a1d5a1d");
    let nested: Vec<&Value> = under["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| &each["thread"])
        .collect();
    assert_eq!(nested, [&json!(quoted.id), &json!(whole.id)]);
    assert_eq!(
        under["threads"][0]["on"],
        json!({"comment": "5a1d5a1d5a1d5a1d", "quote": "the box opens"})
    );
    assert_eq!(under["threads"][0]["comments"][0]["text"], "Which box?");
    assert_eq!(
        under["threads"][1]["on"],
        json!({"comment": "5a1d5a1d5a1d5a1d"})
    );
}

#[tokio::test(start_paused = true)]
async fn promotes_a_review_thread_into_an_item_that_adopts_it_title_and_state_from_the_first_line_ids_kept()
 {
    let kit = setup();
    let service = &kit.service;
    kit.reviews.set(todo_review(false));
    let item = service
        .promote(&p(json!({"thread": "b057f8a2"})), &user())
        .await
        .unwrap();
    assert_eq!(item.title, "Fold a reviewed chunk again");
    assert_eq!(item.state, "doing");
    assert_eq!(item.source.as_deref(), Some("thread b057f8a2129c74bc"));
    assert_eq!(item.created_at, "2026-11-20T09:01:00.000Z");
    assert_eq!(
        links(&item),
        json!([{"kind": "review", "id": "d22a2f86bc540f34", "thread": "b057f8a2129c74bc"}])
    );
    let own = kit.reviews.find_now(&item.id).unwrap();
    assert_eq!(
        own.threads
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["b057f8a2129c74bc"]
    );
    assert_eq!(
        own.threads[0]
            .comments
            .iter()
            .map(|c| (c.id.as_str(), c.author.as_str()))
            .collect::<Vec<_>>(),
        [("c1c1c1c1c1c1c1c1", "you"), ("c2c2c2c2c2c2c2c2", "Claude")]
    );
    assert_eq!(
        own.threads[0].anchor["work"],
        json!({"item": item.id, "from": {"review": "d22a2f86bc540f34", "thread": "b057f8a2129c74bc"}, "quote": "Reviews and Files"})
    );
    assert!(kit.reviews.threads_of("d22a2f86bc540f34").is_empty());
    assert_eq!(
        service
            .promote(&p(json!({"thread": "b057f8a2129c74bc"})), &user())
            .await
            .unwrap()
            .id,
        item.id
    );
    assert!(
        service
            .promote(&p(json!({"thread": "nope0000"})), &user())
            .await
            .unwrap_err()
            .message
            .contains("no such thread")
    );
}

#[tokio::test(start_paused = true)]
async fn an_item_nobody_owns_is_the_project_s_coordinator_s_told_of_it_as_a_review_comment() {
    use base64::Engine as _;
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w35:p1", Some("w35"), None)]));
    });
    let service = &kit.service;
    let project = service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(project.coordinator.unwrap().session, "desktop/w35:p1");
    assert!(
        service
            .project_set(&p(json!({"name": "roamgate", "tags": ["voice"]})), &user())
            .await
            .unwrap()
            .coordinator
            .is_some()
    );
    assert!(
        service
            .project_set(
                &p(json!({"name": "roamgate", "coordinator": "w35"})),
                &user()
            )
            .await
            .unwrap_err()
            .message
            .contains("address")
    );
    let png = b"fakepng";
    let item = service
        .add(
            &p(json!({
                "title": "Copy a picture",
                "text": "Like this one: ![shot](<work-image:1>)",
                "images": [{"token": "<work-image:1>", "type": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png)}],
            })),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(item.owner.as_ref().unwrap().session, "desktop/w35:p1");
    let review = item.review.clone().unwrap();
    assert_eq!(
        *kit.reviews.images.lock().unwrap(),
        [(review.clone(), "image/png".into(), png.len())]
    );
    assert_eq!(
        *kit.reviews.added.lock().unwrap(),
        [(
            review.clone(),
            "you".into(),
            format!("Like this one: ![shot](/images/{review}/1.png)")
        )]
    );
    assert_eq!(
        kit.reviews.threads_of(&review)[0]["anchor"]["work"],
        json!({"item": item.id, "description": true})
    );
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    let bare = service
        .add(&p(json!({"title": "Just a title"})), &user())
        .await
        .unwrap();
    assert_eq!(
        kit.reviews.last_added(),
        (
            bare.review.clone().unwrap(),
            "you".into(),
            "Just a title".into()
        )
    );
    assert_eq!(
        kit.reviews.threads_of(bare.review.as_ref().unwrap())[0]["anchor"]["work"],
        json!({"item": bare.id})
    );
    let mine = service
        .add(
            &p(json!({"project": "roamgate", "title": "Remember the milk", "state": "you"})),
            &user(),
        )
        .await
        .unwrap();
    assert!(mine.owner.is_none() && mine.review.is_none());
    assert_eq!(kit.reviews.added.lock().unwrap().len(), 2);
    // Nobody's, For you: its comments still go to the coordinator, which
    // takes the item with them.
    assert_eq!(
        service.owner_pane(&mine.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    let taken = service.read(|store| store.item(&mine.id).cloned()).unwrap();
    assert_eq!(taken.owner.unwrap().session, "desktop/w35:p1");
    assert_eq!(taken.state, "you");
    let given = service
        .add(
            &p(json!({"project": "roamgate", "title": "For the coordinator", "text": "Please do this."})),
            &agent(Some("Claude in gst2"), Some("desktop/w32:p1")),
        )
        .await
        .unwrap();
    assert_eq!(
        kit.reviews.last_added(),
        (
            given.review.clone().unwrap(),
            "Claude in gst2".into(),
            "Please do this.".into()
        )
    );
    let own = service
        .add(
            &p(json!({"project": "roamgate", "title": "My own", "text": "Notes.", "owner": "desktop/w32:p1"})),
            &agent(Some("Claude in gst2"), Some("desktop/w32:p1")),
        )
        .await
        .unwrap();
    assert_eq!(
        kit.reviews.last_added(),
        (
            own.review.clone().unwrap(),
            "Claude".into(),
            "Notes.".into()
        )
    );
    let orphan = service
        .add(
            &p(json!({"project": "roamgate", "title": "Orphan", "owner": "desktop/w9:p1"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(
        service.owner_pane(&orphan.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    // An owner whose pane is gone can never run again: the coordinator its
    // comments go to takes the item.
    assert_eq!(
        service
            .read(|store| store.item(&orphan.id).cloned())
            .unwrap()
            .owner
            .unwrap()
            .session,
        "desktop/w35:p1"
    );
    kit.fake.panes.as_ref().unwrap().lock().unwrap().clear();
    assert_eq!(service.owner_pane(&orphan.id, "desktop").await, None);
    kit.fake
        .panes
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .push(pane("w35:p1", Some("w35"), None));
    let old = service
        .add(
            &p(json!({"project": "roamgate", "title": "Old one", "state": "done", "done_at": "2026-11-01T10:00:00Z"})),
            &agent(Some("Claude in roamgate"), None),
        )
        .await
        .unwrap();
    assert!(old.owner.is_none());
    assert_eq!(kit.reviews.added.lock().unwrap().len(), 5);
    let back = service
        .reopen(&p(json!({"item": old.id})), &user())
        .await
        .unwrap();
    assert_eq!(back.owner.unwrap().session, "desktop/w35:p1");
    assert_eq!(
        kit.reviews.last_added(),
        (back.review.unwrap(), "you".into(), "Reopened.".into())
    );
    assert!(
        service
            .add(
                &p(json!({"project": "roamgate", "title": "x", "text": "y", "images": [{"token": "t", "type": "image/png"}]})),
                &user()
            )
            .await
            .unwrap_err()
            .message
            .contains("an image is")
    );
    // An agent's For you item, or one it works on, given no owner, is its
    // own: the comments go to the agent that asked, not the coordinator.
    kit.fake
        .panes
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .push(pane("w4E:p1", Some("w4E"), None));
    for state in ["you", "verify", "doing"] {
        let asked = service
            .add(
                &p(json!({"project": "roamgate", "title": format!("Decide {state}"), "state": state, "ask": "Choose."})),
                &agent(Some("Claude in gym"), Some("desktop/w4E:p1")),
            )
            .await
            .unwrap();
        assert_eq!(asked.owner.unwrap().session, "desktop/w4E:p1", "{state}");
        assert_eq!(
            service.owner_pane(&asked.id, "desktop").await.as_deref(),
            Some("w4E:p1")
        );
    }
    let filed = service
        .add(
            &p(json!({"project": "roamgate", "title": "For someone"})),
            &agent(Some("Claude in gym"), Some("desktop/w4E:p1")),
        )
        .await
        .unwrap();
    assert_eq!(filed.owner.unwrap().session, "desktop/w35:p1");
}

#[tokio::test(start_paused = true)]
async fn the_real_review_service_tells_the_coordinator_of_the_user_s_new_item_and_sends_it_the_comments_of_an_item_whose_owner_is_gone()
 {
    // The board's part: the new item is the coordinator's and its text a
    // thread by the user; an orphan's comments, and those of a For you item
    // nobody owns, go to the coordinator; with no coordinator in a pane
    // they go nowhere (the review service then says WORK_NO_OWNER).
    let kit = setup_with(|fake| fake.panes = Some(Mutex::new(vec![pane("w35:p1", None, None)])));
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({"project": "roamgate", "title": "Copy a picture", "text": "When adding a task, paste one."})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(item.owner.unwrap().session, "desktop/w35:p1");
    assert_eq!(kit.reviews.last_added().2, "When adding a task, paste one.");
    let orphan = service
        .add(
            &p(json!({"project": "roamgate", "title": "Orphan", "owner": "desktop/w9:p1"})),
            &agent(Some("Claude in roamgate"), Some("desktop/w9:p1")),
        )
        .await
        .unwrap();
    assert_eq!(
        service.owner_pane(&orphan.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
    kit.fake.panes.as_ref().unwrap().lock().unwrap().clear();
    let mine = service
        .add(&p(json!({"title": "Remember", "state": "you"})), &user())
        .await
        .unwrap();
    assert_eq!(service.owner_pane(&mine.id, "desktop").await, None);
    // No coordinator in a pane: still nobody's.
    assert!(
        service
            .read(|store| store.item(&mine.id).cloned())
            .unwrap()
            .owner
            .is_none()
    );
    kit.fake
        .panes
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .push(pane("w35:p1", None, None));
    assert_eq!(
        service.owner_pane(&mine.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
}

#[tokio::test(start_paused = true)]
async fn free_text_from_the_board_a_provisional_title_from_its_first_line_the_coordinator_s_to_sort_needs_triage_until_it_clears_it()
 {
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w35:p1", Some("w35"), None)]));
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let long = format!("{} end", "word ".repeat(30).trim());
    let text = format!("## {long}\nand the details\n- a second task");
    let item = service
        .add(&p(json!({"text": text})), &user())
        .await
        .unwrap();
    assert_eq!(utf16_len(&item.title), 80);
    assert!(item.title.ends_with('\u{2026}'));
    assert!(item.title.starts_with("word word"));
    assert_eq!(item.state, "open");
    assert!(item.tags.is_empty());
    assert_eq!(item.owner.as_ref().unwrap().session, "desktop/w35:p1");
    assert!(item.needs_triage);
    assert_eq!(kit.reviews.last_added().2, text);
    assert_eq!(
        kit.reviews.threads_of(item.review.as_ref().unwrap())[0]["anchor"]["work"],
        json!({"item": item.id, "description": true, "triage": true})
    );
    let short = service
        .add(
            &p(json!({"text": "![shot](<work-image:1>)\nFix the header\nmore"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(short.title, "Fix the header");
    assert!(
        store_at(kit.dir.path())
            .item(&item.id)
            .unwrap()
            .needs_triage
    );
    let listed = tool(
        &kit,
        "work_list",
        json!({"item": item.id}),
        "Claude in roamgate",
        None,
    )
    .await
    .unwrap();
    assert_eq!(listed["item"]["needs_triage"], true);
    let sorted = service
        .update(
            &p(json!({"item": item.id, "title": "Words, sorted", "add_tags": ["board"], "state": "doing", "needs_triage": false})),
            &agent(Some("Claude in roamgate"), None),
        )
        .await
        .unwrap();
    assert!(!sorted.needs_triage);
    assert_eq!(sorted.title, "Words, sorted");
    assert_eq!(sorted.tags, ["board"]);
    assert!(
        service
            .update(
                &p(json!({"item": item.id, "needs_triage": "no"})),
                &agent(Some("Claude"), None)
            )
            .await
            .unwrap_err()
            .message
            .contains("needs_triage")
    );
    let titled = service
        .add(
            &p(json!({"project": "roamgate", "title": "Has a title", "text": "Body."})),
            &user(),
        )
        .await
        .unwrap();
    assert!(!titled.needs_triage);
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": null})),
            &user(),
        )
        .await
        .unwrap();
    let alone = service
        .add(&p(json!({"text": "Nobody here"})), &user())
        .await
        .unwrap();
    assert_eq!(alone.title, "Nobody here");
    assert!(!alone.needs_triage);
    assert!(
        service
            .add(&p(json!({})), &user())
            .await
            .unwrap_err()
            .message
            .contains("title")
    );
}

#[tokio::test(start_paused = true)]
async fn an_item_given_no_tags_gets_them_from_its_words_the_project_s_own_and_the_app_s_areas_given_ones_stand()
 {
    let kit = setup();
    let service = &kit.service;
    let claude = agent(Some("Claude"), None);
    service
        .project_set(&p(json!({"name": "roamgate", "tags": ["mobile"]})), &user())
        .await
        .unwrap();
    service
        .add(
            &p(json!({"project": "roamgate", "title": "Earlier", "tags": ["rfc-0052"]})),
            &claude,
        )
        .await
        .unwrap();
    let free = service
        .add(
            &p(json!({"text": "On my phone the MR header scrolls away\nsee RFC-0052"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(free.tags, ["mobile", "reviews", "rfc-0052"]);
    let words = service
        .add(
            &p(json!({"project": "roamgate", "title": "Voice starts late", "text": "In a call, TTS lags."})),
            &claude,
        )
        .await
        .unwrap();
    assert_eq!(words.tags, ["voice"]);
    let given = service
        .add(
            &p(json!({"project": "roamgate", "title": "Voice again", "tags": ["x"]})),
            &claude,
        )
        .await
        .unwrap();
    assert_eq!(given.tags, ["x"]);
    let none = service
        .add(
            &p(json!({"project": "roamgate", "title": "Voice once more", "tags": []})),
            &claude,
        )
        .await
        .unwrap();
    assert!(none.tags.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_real_review_service_asks_the_coordinator_to_triage_the_user_s_free_text_item() {
    // The board's part: the item is marked for triage, its thread too, and
    // its comments go to the coordinator's pane.
    let kit = setup_with(|fake| fake.panes = Some(Mutex::new(vec![pane("w35:p1", None, None)])));
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({"text": "the phone header scrolls away\nand also the files pane"})),
            &user(),
        )
        .await
        .unwrap();
    assert!(item.needs_triage);
    assert_eq!(
        kit.reviews.threads_of(item.review.as_ref().unwrap())[0]["anchor"]["work"],
        json!({"item": item.id, "description": true, "triage": true})
    );
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w35:p1")
    );
}

#[tokio::test(start_paused = true)]
async fn free_text_the_user_adds_from_a_session_s_chat_is_that_session_s_to_sort_not_the_coordinator_s()
 {
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![
            pane("w35:p1", Some("w35"), None),
            pane("w36:p2", Some("w36"), None),
        ]));
        fake.generation = Some(4);
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({
                "text": "> the header scrolls away\n\nkeep it put",
                "owner": {"session": "desktop/w36:p2"},
                "links": [{"kind": "chat", "session": "desktop/w36:p2", "chat": "c0ffee", "entry": "msg-7"}],
            })),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(item.owner.as_ref().unwrap().session, "desktop/w36:p2");
    assert!(item.needs_triage);
    assert_eq!(
        links(&item),
        json!([{"kind": "chat", "session": "desktop/w36:p2", "chat": "c0ffee", "entry": "msg-7"}])
    );
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w36:p2")
    );
    assert_eq!(
        service
            .session_target(&p(json!({"session": "desktop/w36:p2"})))
            .await
            .unwrap()
            .unwrap()
            .to_json(),
        json!({"connectionId": "desktop", "runtimeGeneration": 4, "workspaceId": "w36", "paneId": "w36:p2"})
    );
    assert_eq!(
        service
            .session_target(&p(json!({"session": "desktop/w99:p9"})))
            .await
            .unwrap(),
        Err(TargetMiss::Gone)
    );
    assert!(
        service
            .add(
                &p(json!({"text": "x", "links": [{"kind": "chat", "session": "not an address"}]})),
                &user()
            )
            .await
            .unwrap_err()
            .message
            .contains("session's address")
    );
}

#[tokio::test(start_paused = true)]
async fn a_call_s_description_is_for_the_user_s_chat_taken_never_kept() {
    let kit = setup();
    let added = tool(
        &kit,
        "work_add",
        json!({"project": "roamgate", "title": "Fix the bar", "description": "Add the bar fix"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    let id = added["item"]["id"].as_str().unwrap().to_owned();
    let moved = tool(
        &kit,
        "work_update",
        json!({"item": id, "state": "doing", "description": "Take the bar fix"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    assert_eq!(moved["item"]["title"], "Fix the bar");
    assert_eq!(moved["item"]["state"], "doing");
    tool(
        &kit,
        "work_done",
        json!({"item": id, "description": "Mark it done"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    tool(
        &kit,
        "work_reopen",
        json!({"item": id, "description": "Take it back"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    let stored = serde_json::to_string(&kit.item(&id)).unwrap();
    assert!(!stored.contains("Take it back") && !stored.contains("Add the bar fix"));
    assert!(
        tool(
            &kit,
            "work_update",
            json!({"item": id, "description": "x".repeat(201)}),
            "Claude",
            None
        )
        .await
        .unwrap_err()
        .message
        .contains("invalid work_update")
    );
}

#[tokio::test(start_paused = true)]
async fn the_user_s_tools_write_in_their_name_words_for_its_owner_to_sort_comments_and_answers_that_reach_it()
 {
    let kit = setup();
    kit.service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let service = &kit.service;
    let run = |name: &'static str, params: Value| async move {
        work_user_tool(service, name, &params, "voice 2026-11-21 10:00:00")
            .await
            .map(|answer| answer_json(&answer))
    };
    let added = run(
        "work_add",
        json!({"text": "Call drops when the car starts"}),
    )
    .await
    .unwrap();
    assert_eq!(added["item"]["owner_session"], "desktop/w35:p1");
    assert_eq!(added["item"]["needs_triage"], true);
    assert_eq!(added["item"]["source"], "voice 2026-11-21 10:00:00");
    let id = added["item"]["id"].as_str().unwrap().to_owned();
    assert_eq!(kit.item(&id).by, By::User);
    assert_eq!(kit.reviews.last_added().1, "you");
    assert_eq!(kit.reviews.last_added().2, "Call drops when the car starts");
    assert!(
        run(
            "work_add",
            json!({"project": "roamgate", "title": "x", "text": "y"})
        )
        .await
        .unwrap_err()
        .message
        .contains("invalid work_add")
    );
    let moved = run(
        "work_update",
        json!({"item": id, "state": "you", "ask": "Choose: drop the car link or keep it", "answers": ["Drop it", "Keep it"]}),
    )
    .await
    .unwrap();
    assert_eq!(moved["item"]["state"], "you");
    assert!(
        run("work_answer", json!({"item": id, "answer": "Maybe"}))
            .await
            .unwrap_err()
            .message
            .contains("\"Drop it\", \"Keep it\"")
    );
    let answered = run("work_answer", json!({"item": id, "answer": "keep it"}))
        .await
        .unwrap();
    assert!(answered["told"].is_string());
    assert_eq!(kit.reviews.last_added().2, "Keep it");
    run(
        "work_comment",
        json!({"item": id, "text": "Et vérifie avec le téléphone"}),
    )
    .await
    .unwrap();
    assert_eq!(kit.reviews.last_added().2, "Et vérifie avec le téléphone");
    assert_eq!(
        run("work_done", json!({"item": id})).await.unwrap()["item"]["state"],
        "done"
    );
    let listed = run("work_list", json!({"state": "done"})).await.unwrap();
    assert_eq!(listed["items"][0]["id"], json!(id));
    assert!(
        run("work_project", json!({"name": "x"}))
            .await
            .unwrap_err()
            .message
            .contains("unknown tool")
    );
    assert!(WORK_USER_TOOLS.contains(&"work_list"));
}

#[tokio::test(start_paused = true)]
async fn the_tools_take_an_ask_and_answers_list_them_and_say_how_to_give_one() {
    let kit = setup();
    let made = tool(
        &kit,
        "work_add",
        json!({"project": "roamgate", "title": "Car audio"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    let id = made["item"]["id"].as_str().unwrap().to_owned();
    assert!(
        tool(
            &kit,
            "work_update",
            json!({"item": id, "state": "you"}),
            "Claude",
            None
        )
        .await
        .unwrap_err()
        .message
        .contains("give ask")
    );
    let moved = tool(
        &kit,
        "work_update",
        json!({"item": id, "state": "you", "ask": "Choose: media or no music", "answers": ["Media", "No music"]}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    assert_eq!(moved["item"]["ask"], "Choose: media or no music");
    assert_eq!(moved["item"]["answers"], json!(["Media", "No music"]));
    assert!(
        tool(
            &kit,
            "work_update",
            json!({"item": id, "answers": ["x".repeat(81)]}),
            "Claude",
            None
        )
        .await
        .unwrap_err()
        .message
        .contains("invalid work_update")
    );
    let help: Value = serde_json::from_str(
        &work_tool(
            &kit.service,
            "help",
            &json!({}),
            "Claude",
            None,
            By::Agent,
            None,
        )
        .await
        .unwrap(),
    )
    .unwrap();
    let update = help["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "work_update")
        .unwrap();
    assert!(update["description"].as_str().unwrap().contains("ask"));
    assert!(update["params"]["properties"]["ask"].is_object());
    assert!(update["params"]["properties"]["answers"].is_object());
}

/// A desktop with the GStreamer workspaces: a coordinator, a worktree.
async fn gstreamer(over: impl FnOnce(&mut Fake)) -> Kit {
    let kit = setup_with(|fake| {
        fake.sessions = Some(vec!["desktop/w32:p1".into(), "desktop/w36:p1".into()]);
        fake.panes = Some(Mutex::new(vec![
            pane("w32:p1", Some("w32"), Some("/g/2.0")),
            pane("w36:p1", Some("w36"), Some("/g/2.0/gst2-video")),
            pane("w3E:p1", Some("w3E"), Some("/g/upstreaming")),
            pane("w35:p1", Some("w35"), Some("/home/me/roamgate")),
        ]));
        let workspace = |id: &str, label: &str, checkout: Option<&str>| Workspace {
            workspace_id: id.into(),
            label: Some(label.into()),
            cwd: None,
            worktree: checkout.map(|path| WorkspaceTree {
                checkout_path: Some(path.into()),
                repo_root: None,
            }),
        };
        fake.workspaces = Some(vec![
            workspace("w32", "gst2", None),
            workspace("w36", "gst2-video", None),
            workspace("w3E", "gst-upstreaming", Some("/g/upstreaming/ocio")),
            workspace("w35", "roamgate", None),
        ]);
        over(fake);
    });
    kit.service
        .project_set(
            &p(json!({"name": "gstreamer", "roots": ["/g/gstreamer", "/g"]})),
            &user(),
        )
        .await
        .unwrap();
    kit.service
        .project_set(
            &p(json!({"name": "gst2", "roots": ["/g/2.0"], "coordinator": "desktop/w32:p1", "parent": "gstreamer"})),
            &user(),
        )
        .await
        .unwrap();
    kit
}

#[tokio::test(start_paused = true)]
async fn a_parent_s_list_holds_its_subprojects_items_cycles_are_refused() {
    let kit = gstreamer(|_| {}).await;
    let service = &kit.service;
    let own = service
        .add(
            &p(json!({"project": "gstreamer", "title": "Upstream OCIO"})),
            &user(),
        )
        .await
        .unwrap();
    let sub = service
        .add(&p(json!({"project": "gst2", "title": "Caps"})), &user())
        .await
        .unwrap();
    let mut ids: Vec<String> = service
        .list(&p(json!({"project": "gstreamer"})), None)
        .await
        .unwrap()
        .into_iter()
        .map(|item| item.id)
        .collect();
    ids.sort();
    let mut want = vec![own.id.clone(), sub.id.clone()];
    want.sort();
    assert_eq!(ids, want);
    assert!(
        service
            .project_set(&p(json!({"name": "gstreamer", "parent": "gst2"})), &user())
            .await
            .unwrap_err()
            .message
            .contains("cannot be part of it")
    );
    assert!(
        service
            .project_set(&p(json!({"name": "gst2", "parent": "nope"})), &user())
            .await
            .unwrap_err()
            .message
            .contains("no project nope")
    );
    assert_eq!(
        service
            .project_set(&p(json!({"name": "gst2", "tags": ["caps"]})), &user())
            .await
            .unwrap()
            .parent
            .as_deref(),
        Some("gstreamer")
    );
    assert_eq!(
        service
            .project_set(&p(json!({"name": "gst2", "parent": null})), &user())
            .await
            .unwrap()
            .parent,
        None
    );
}

#[tokio::test(start_paused = true)]
async fn an_item_added_from_a_workspace_gets_its_tag_besides_the_auto_tags() {
    let kit = gstreamer(|_| {}).await;
    let service = &kit.service;
    let from_form = service
        .add(
            &p(json!({"project": "gst2", "title": "Fix the caps negotiation on the phone", "workspace": {"connectionId": "desktop", "workspaceId": "w36"}})),
            &user(),
        )
        .await
        .unwrap();
    assert!(from_form.tags.contains(&"ws:gst2-video".to_owned()));
    assert!(from_form.tags.contains(&"phone".to_owned()));
    let from_chat = service
        .add(
            &p(json!({"project": "gst2", "title": "From a chat", "tags": ["caps"], "workspace": {"connectionId": "desktop", "paneId": "w36:p1"}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(from_chat.tags, ["caps", "ws:gst2-video"]);
    let from_agent = tool(
        &kit,
        "work_add",
        json!({"project": "gst2", "title": "Agent item", "owner": {"session": "desktop/w36:p1"}}),
        "Claude in gst2-video",
        Some("desktop/w36:p1"),
    )
    .await
    .unwrap();
    assert!(
        from_agent["item"]["tags"]
            .as_array()
            .unwrap()
            .contains(&json!("ws:gst2-video"))
    );
    let opted = service
        .add(
            &p(json!({"project": "gst2", "title": "Not about here", "workspace": false})),
            &agent(None, Some("desktop/w36:p1")),
        )
        .await
        .unwrap();
    assert!(!opted.tags.contains(&"ws:gst2-video".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn no_tag_from_the_coordinator_s_workspace_nor_for_another_tree() {
    let kit = gstreamer(|_| {}).await;
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "roots": ["/home/me/roamgate"]})),
            &user(),
        )
        .await
        .unwrap();
    let coordinator = service
        .add(
            &p(json!({"project": "gst2", "title": "Plan the next phase"})),
            &agent(None, Some("desktop/w32:p1")),
        )
        .await
        .unwrap();
    assert!(!has_ws_tag(&coordinator));
    let elsewhere = service
        .add(
            &p(json!({"project": "roamgate", "title": "Unrelated", "workspace": {"connectionId": "desktop", "workspaceId": "w36"}})),
            &user(),
        )
        .await
        .unwrap();
    assert!(!has_ws_tag(&elsewhere));
    let parent = service
        .add(
            &p(json!({"project": "gstreamer", "title": "Shared", "workspace": {"connectionId": "desktop", "workspaceId": "w36"}})),
            &user(),
        )
        .await
        .unwrap();
    assert!(parent.tags.contains(&"ws:gst2-video".to_owned()));
    let upstreaming = service
        .add(
            &p(json!({"project": "gstreamer", "title": "OCIO", "workspace": {"connectionId": "desktop", "workspaceId": "w3E"}})),
            &user(),
        )
        .await
        .unwrap();
    assert!(upstreaming.tags.contains(&"ws:gst-upstreaming".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_does_not_answer_adds_the_item_untagged() {
    let kit = gstreamer(|fake| fake.panes_hang = true).await;
    let started = tokio::time::Instant::now();
    let item = kit
        .service
        .add(
            &p(json!({"project": "gst2", "title": "Slow", "workspace": {"connectionId": "desktop", "workspaceId": "w36"}})),
            &user(),
        )
        .await
        .unwrap();
    assert!(!has_ws_tag(&item));
    // It waited WORK_PLACE_MS on the clock, then gave up on the tag.
    assert!(started.elapsed() >= Duration::from_millis(WORK_PLACE_MS));
}

#[tokio::test(start_paused = true)]
async fn work_list_keeps_a_workspace_s_items_its_name_its_tag_or_self() {
    let kit = gstreamer(|_| {}).await;
    let service = &kit.service;
    let here = service
        .add(
            &p(json!({"project": "gst2", "title": "Here", "workspace": {"connectionId": "desktop", "workspaceId": "w36"}})),
            &user(),
        )
        .await
        .unwrap();
    service
        .add(&p(json!({"project": "gst2", "title": "Not here"})), &user())
        .await
        .unwrap();
    let ids = |params: Value, address: Option<&'static str>| {
        let params = p(params);
        async move {
            service
                .list(&params, address)
                .await
                .map(|items| items.into_iter().map(|item| item.id).collect::<Vec<_>>())
        }
    };
    assert_eq!(
        ids(json!({"workspace": "gst2-video"}), None).await.unwrap(),
        std::slice::from_ref(&here.id)
    );
    assert_eq!(
        ids(json!({"workspace": "ws:gst2-video"}), None)
            .await
            .unwrap(),
        std::slice::from_ref(&here.id)
    );
    assert_eq!(
        ids(json!({"workspace": "self"}), Some("desktop/w36:p1"))
            .await
            .unwrap(),
        std::slice::from_ref(&here.id)
    );
    assert!(
        ids(json!({"workspace": "self"}), None)
            .await
            .unwrap_err()
            .message
            .contains("not known")
    );
}

#[tokio::test(start_paused = true)]
async fn with_the_rules_and_the_work_tools_a_triage_a_task_and_a_comment_each_end_with_one_line_naming_the_tool_and_ids()
 {
    // The board's part of those prompts (written by the review service):
    // the triage mark on the item and its thread, the coordinator owning
    // both items, and their comments' pane.
    let kit = setup_with(|fake| fake.panes = Some(Mutex::new(vec![pane("w35:p1", None, None)])));
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let free = service
        .add(
            &p(json!({"text": "the phone header scrolls away"})),
            &user(),
        )
        .await
        .unwrap();
    assert!(free.needs_triage);
    assert_eq!(
        kit.reviews.threads_of(free.review.as_ref().unwrap())[0]["anchor"]["work"],
        json!({"item": free.id, "description": true, "triage": true})
    );
    let task = service
        .add(
            &p(json!({"project": "roamgate", "title": "Fold the header", "text": "Fold it on scroll."})),
            &user(),
        )
        .await
        .unwrap();
    assert!(!task.needs_triage);
    assert_eq!(
        kit.reviews.threads_of(task.review.as_ref().unwrap())[0]["anchor"]["work"],
        json!({"item": task.id, "description": true})
    );
    for item in [&free.id, &task.id] {
        assert_eq!(
            service.owner_pane(item, "desktop").await.as_deref(),
            Some("w35:p1")
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_owner_s_first_new_title_clears_needs_triage_another_s_the_user_s_or_the_same_title_do_not()
 {
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w35:p1", Some("w35"), None)]));
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "roamgate", "coordinator": "desktop/w35:p1"})),
            &user(),
        )
        .await
        .unwrap();
    let owner = agent(Some("Claude in roamgate"), Some("desktop/w35:p1"));
    let item = service
        .add(&p(json!({"text": "words to sort"})), &user())
        .await
        .unwrap();
    assert!(item.needs_triage);
    assert!(
        service
            .update(&p(json!({"item": item.id, "add_tags": ["board"]})), &owner)
            .await
            .unwrap()
            .needs_triage
    );
    assert!(
        service
            .update(
                &p(json!({"item": item.id, "title": "Someone else's"})),
                &agent(Some("Codex"), Some("desktop/w9:p1"))
            )
            .await
            .unwrap()
            .needs_triage
    );
    assert!(
        service
            .update(&p(json!({"item": item.id, "title": "The user's"})), &user())
            .await
            .unwrap()
            .needs_triage
    );
    let sorted = service
        .change(
            &p(json!({"item": item.id, "title": "Words, sorted"})),
            &owner,
        )
        .await
        .unwrap();
    assert!(!sorted.item.needs_triage);
    assert_eq!(sorted.changed.get("needs_triage"), Some(&json!(false)));
    let again = service
        .add(&p(json!({"text": "more words to sort"})), &user())
        .await
        .unwrap();
    let kept = service
        .update(
            &p(json!({"item": again.id, "title": "Sorted, still marked", "needs_triage": true})),
            &owner,
        )
        .await
        .unwrap();
    assert!(kept.needs_triage);
}

#[tokio::test(start_paused = true)]
async fn adopts_a_thread_into_an_existing_item_once_and_the_rpcs_route_to_the_service() {
    let kit = setup();
    let service = &kit.service;
    kit.reviews.set(todo_review(false));
    let item = service
        .add(&p(json!({"title": "Already here"})), &user())
        .await
        .unwrap();
    let adopted = service
        .adopt(
            &p(json!({"item": item.id, "thread": "c2c2c2c2"})),
            &agent(Some("Claude"), None),
        )
        .await
        .unwrap();
    assert_eq!(
        links(&adopted),
        json!([{"kind": "review", "id": "d22a2f86bc540f34", "thread": "b057f8a2129c74bc"}])
    );
    assert!(
        kit.pushes()
            .last()
            .unwrap()
            .summary
            .as_deref()
            .unwrap()
            .contains("took thread b057f8a2")
    );
    let before = kit.pushes().len();
    service
        .adopt(
            &p(json!({"item": item.id, "thread": "b057f8a2129c74bc"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(kit.pushes().len(), before);
    assert!(is_work_method("bridge.work.list") && !is_work_method("bridge.mr_reviews.list"));
    let added = handle_work_rpc(service, "bridge.work.add", &p(json!({"title": "RPC"})))
        .await
        .unwrap();
    assert_eq!(added["item"]["by"], "user");
    let id = added["item"]["id"].clone();
    let moved = handle_work_rpc(
        service,
        "bridge.work.update",
        &p(json!({"item": id, "state": "you", "ask": "Say which.", "by": "agent", "summary": "moved it"})),
    )
    .await
    .unwrap();
    assert_eq!(moved["item"]["state"], "you");
    let last = kit.pushes().last().cloned().unwrap();
    assert_eq!(
        (last.by, last.summary.as_deref()),
        (By::Agent, Some("moved it"))
    );
    assert!(
        handle_work_rpc(service, "bridge.work.nope", &p(json!({})))
            .await
            .unwrap_err()
            .message
            .contains("unknown method")
    );
    handle_work_rpc(service, "bridge.work.remove", &p(json!({"item": id})))
        .await
        .unwrap();
    assert_eq!(
        handle_work_rpc(service, "bridge.work.board", &p(json!({})))
            .await
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let threads = handle_work_rpc(service, "bridge.work.threads", &p(json!({"item": item.id})))
        .await
        .unwrap();
    assert_eq!(
        threads["snapshot"]["session"]["target"],
        json!({"kind": "work", "item": item.id})
    );
}

#[tokio::test(start_paused = true)]
async fn the_board_written_as_text_is_the_board_serialised() {
    let kit = setup();
    let service = &kit.service;
    for title in ["Fix the keys", "Quote \"this\" \u{2028} 1.5e3"] {
        service
            .add(
                &p(json!({"project": "roamgate", "title": title, "tags": ["Reviews"], "owner": "desktop/w35:p1"})),
                &agent(Some("Claude in roamgate"), None),
            )
            .await
            .unwrap();
    }
    let by_value = service.board().await.unwrap().to_string();
    assert_eq!(service.board_text().await.unwrap().get(), by_value);
}

/// A machine whose workspaces no project holds: `tasks`, `Gim` inside
/// its folder (an agent runs there), and `misc`, whose main pane is in a
/// folder of its own and another pane in GStreamer's checkout.
async fn tasks() -> Kit {
    let kit = setup_with(|fake| {
        fake.sessions = Some(vec!["desktop/w2:p1".into()]);
        fake.panes = Some(Mutex::new(vec![
            pane("w1:p1", Some("w1"), Some("/u/tasks")),
            pane("w2:p1", Some("w2"), Some("/u/tasks/subtasks/gim")),
            pane("w3:p1", Some("w3"), Some("/u/devel")),
            pane("w3:p2", Some("w3"), Some("/g/gstreamer")),
        ]));
        let workspace = |id: &str, label: &str| Workspace {
            workspace_id: id.into(),
            label: Some(label.into()),
            cwd: None,
            worktree: None,
        };
        fake.workspaces = Some(vec![
            workspace("w1", "tasks"),
            workspace("w2", "Gim"),
            workspace("w3", "misc"),
        ]);
    });
    kit.service
        .project_set(
            &p(json!({"name": "gstreamer", "roots": ["/g/gstreamer"]})),
            &user(),
        )
        .await
        .unwrap();
    kit
}

async fn board_of(kit: &Kit, workspace: &str) -> Option<PlaceBoard> {
    kit.service
        .place(&p(
            json!({"connectionId": "desktop", "workspaceId": workspace}),
        ))
        .await
        .unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_workspace_no_project_holds_makes_its_own_with_its_first_item() {
    let kit = tasks().await;
    let service = &kit.service;
    let gim = board_of(&kit, "w2").await.unwrap();
    assert!(gim.new);
    assert_eq!(gim.project.id, "gim");
    assert_eq!(gim.project.parent.as_deref(), Some("tasks"));
    assert_eq!(
        gim.project.roots,
        [WorkRoot {
            connection_id: "desktop".into(),
            path: "/u/tasks/subtasks/gim".into(),
            auto: true,
        }]
    );
    assert_eq!(
        gim.project.coordinator.as_ref().map(|c| c.session.as_str()),
        Some("desktop/w2:p1")
    );
    // Nothing is made until the first item.
    assert!(service.read(|store| store.project("gim").is_none()));
    let item = service
        .add(
            &p(json!({"project": "gim", "title": "Ship it", "workspace": {"connectionId": "desktop", "workspaceId": "w2"}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(item.project, "gim");
    assert_eq!(
        item.owner.as_ref().map(|o| o.session.as_str()),
        Some("desktop/w2:p1")
    );
    let tasks = service
        .read(|store| store.project("tasks").cloned())
        .unwrap();
    assert_eq!(tasks.coordinator, None);
    assert_eq!(tasks.roots[0].path, "/u/tasks");
    // The outer workspace's board holds it, and is made.
    let outer = board_of(&kit, "w1").await.unwrap();
    assert!(!outer.new);
    assert_eq!(outer.project.id, "tasks");
    let listed = service
        .list(&p(json!({"project": "tasks"})), None)
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    // Another name from that workspace is refused as before.
    assert!(
        service
            .add(
                &p(json!({"project": "nope", "title": "x", "workspace": {"connectionId": "desktop", "workspaceId": "w2"}})),
                &user(),
            )
            .await
            .is_err()
    );
}

#[tokio::test(start_paused = true)]
async fn a_workspace_s_board_is_its_folder_s_whichever_pane_is_focused() {
    let kit = tasks().await;
    let misc = board_of(&kit, "w3").await.unwrap();
    assert!(misc.new);
    assert_eq!(misc.project.id, "misc");
    assert_eq!(misc.project.roots[0].path, "/u/devel");
    let item = tool(
        &kit,
        "work_add",
        json!({"project": "misc", "title": "Tidy up"}),
        "Claude in misc",
        Some("desktop/w3:p2"),
    )
    .await
    .unwrap();
    assert_eq!(item["item"]["project"], "misc");
    // An agent of misc adding to roamgate leaves misc's board unmade.
    let kit = tasks().await;
    tool(
        &kit,
        "work_add",
        json!({"project": "roamgate", "title": "For roamgate"}),
        "Claude in misc",
        Some("desktop/w3:p2"),
    )
    .await
    .unwrap();
    assert!(kit.service.read(|store| store.project("misc").is_none()));
    // Naming none, its item makes misc's board, not roamgate's.
    let added = tool(
        &kit,
        "work_add",
        json!({"title": "Tidy up"}),
        "Claude in misc",
        Some("desktop/w3:p2"),
    )
    .await
    .unwrap();
    assert_eq!(added["item"]["project"], "misc");
    assert_eq!(
        kit.service
            .read(|store| store.project("misc").cloned())
            .unwrap()
            .roots[0]
            .path,
        "/u/devel"
    );
}

#[tokio::test(start_paused = true)]
async fn a_workspace_joins_the_project_its_name_belongs_to() {
    let kit = tasks().await;
    kit.service
        .project_set(
            &p(json!({"name": "misc", "roots": [{"connectionId": "mac", "path": "/Users/me/misc"}]})),
            &user(),
        )
        .await
        .unwrap();
    let misc = board_of(&kit, "w3").await.unwrap();
    assert!(!misc.new);
    assert_eq!(misc.project.roots.len(), 2);
    kit.service
        .add(
            &p(json!({"project": "misc", "title": "Here too", "workspace": {"connectionId": "desktop", "workspaceId": "w3"}})),
            &user(),
        )
        .await
        .unwrap();
    let roots = kit
        .service
        .read(|store| store.project("misc").cloned())
        .unwrap()
        .roots;
    assert_eq!(roots[1].path, "/u/devel");
    assert!(roots[1].auto);
}

#[tokio::test(start_paused = true)]
async fn a_workspace_pinned_to_a_project_gets_its_board_whatever_its_folder() {
    let kit = tasks().await;
    let service = &kit.service;
    // misc's folder is /u/devel: no project holds it, its board is new.
    assert!(board_of(&kit, "w3").await.unwrap().new);
    service
        .project_set(
            &p(json!({"name": "gstreamer", "pin_workspace": "desktop/w3"})),
            &user(),
        )
        .await
        .unwrap();
    let board = board_of(&kit, "w3").await.unwrap();
    assert_eq!((board.project.id.as_str(), board.new), ("gstreamer", false));
    // The pin wins over a folder a project holds, and keeps its label.
    let pinned = service
        .project_set(
            &p(json!({"name": "gstreamer", "pin_workspace": "w1"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(pinned.workspaces[1].label, "tasks");
    assert_eq!(board_of(&kit, "w1").await.unwrap().project.id, "gstreamer");
    // Pinned elsewhere, it leaves its first project.
    service
        .project_set(
            &p(json!({"name": "tasks", "pin_workspace": "desktop/w3"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(board_of(&kit, "w3").await.unwrap().project.id, "tasks");
    let gstreamer = service.read(|store| store.project("gstreamer").cloned().unwrap());
    assert_eq!(gstreamer.workspaces.len(), 1);
    let text = tool(&kit, "work_list", json!({"boards": true}), "Claude", None)
        .await
        .unwrap();
    let misc = text["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|each| each["workspace_id"] == "w3")
        .unwrap()
        .clone();
    assert_eq!(
        (misc["project"].clone(), misc["pinned"].clone()),
        (json!("tasks"), json!(true))
    );
    // Unpinned, its folder decides again.
    service
        .project_set(
            &p(json!({"name": "tasks", "unpin_workspace": "desktop/w3"})),
            &user(),
        )
        .await
        .unwrap();
    assert!(board_of(&kit, "w3").await.unwrap().new);
    let unknown = service
        .project_set(
            &p(json!({"name": "tasks", "pin_workspace": "desktop/w9"})),
            &user(),
        )
        .await
        .unwrap_err();
    assert!(unknown.to_string().contains("no workspace w9"), "{unknown}");
}

#[tokio::test(start_paused = true)]
async fn only_an_empty_project_with_no_subprojects_is_deleted() {
    let kit = tasks().await;
    let service = &kit.service;
    service
        .project_set(&p(json!({"name": "empty"})), &user())
        .await
        .unwrap();
    service
        .project_set(&p(json!({"name": "part", "parent": "empty"})), &user())
        .await
        .unwrap();
    let refused = service
        .project_set(&p(json!({"name": "empty", "delete": true})), &user())
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("subprojects (part)"),
        "{refused}"
    );
    service
        .add(&p(json!({"project": "part", "title": "Keep me"})), &user())
        .await
        .unwrap();
    let refused = service
        .project_set(&p(json!({"name": "part", "delete": true})), &user())
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("has 1 item"), "{refused}");
    service
        .project_set(&p(json!({"name": "part", "parent": null})), &user())
        .await
        .unwrap();
    assert!(
        service
            .project_set(
                &p(json!({"id": "stale", "name": "empty", "delete": true})),
                &user()
            )
            .await
            .is_err()
    );
    assert!(service.read(|store| store.project("empty").is_some()));
    let deleted = service
        .project_set(&p(json!({"name": "empty", "delete": true})), &user())
        .await
        .unwrap();
    assert_eq!(deleted.id, "empty");
    assert!(service.read(|store| store.project("empty").is_none()));
}

#[tokio::test(start_paused = true)]
async fn the_boards_list_every_workspace_with_its_board_and_counts() {
    let kit = tasks().await;
    let service = &kit.service;
    service
        .add(
            &p(json!({"project": "gim", "title": "Ship it", "workspace": {"connectionId": "desktop", "workspaceId": "w2"}})),
            &user(),
        )
        .await
        .unwrap();
    let asked = service
        .add(&p(json!({"project": "gim", "title": "Pick one"})), &user())
        .await
        .unwrap();
    service
        .update(
            &p(json!({"item": asked.id, "state": "you", "ask": "Choose"})),
            &user(),
        )
        .await
        .unwrap();
    let boards = service.boards().await.unwrap();
    assert!(boards.away.is_empty());
    let line = |id: &str| {
        boards
            .boards
            .iter()
            .find(|each| each.workspace_id == id)
            .unwrap()
            .clone()
    };
    // tasks' board holds gim's items: a subproject's count toward it.
    let tasks = line("w1");
    let board = tasks.board.as_ref().unwrap();
    assert_eq!((board.project.id.as_str(), board.new), ("tasks", false));
    assert_eq!(
        tasks.counts,
        BoardCounts {
            open: 2,
            for_you: 1
        }
    );
    let gim = line("w2");
    assert_eq!(gim.board.as_ref().unwrap().project.id, "gim");
    assert_eq!(gim.counts.open, 2);
    // misc has no item yet: its board is to be made, nothing written.
    let misc = line("w3");
    let board = misc.board.as_ref().unwrap();
    assert_eq!((board.project.id.as_str(), board.new), ("misc", true));
    assert_eq!(misc.counts, BoardCounts::default());
    assert!(service.read(|store| store.project("misc").is_none()));
    let text = tool(&kit, "work_list", json!({"boards": true}), "Claude", None)
        .await
        .unwrap();
    assert_eq!(text["count"], 3);
    assert_eq!(text["boards"][2]["workspace"], "misc");
    assert_eq!(text["boards"][2]["new"], true);
    assert_eq!(text["boards"][0]["for_you"], 1);
}

#[test]
fn a_board_counts_its_subprojects_live_items() {
    let project = |id: &str, parent: Option<&str>| WorkProject {
        id: id.into(),
        name: id.into(),
        roots: Vec::new(),
        done: WorkDoneRule::Deployed,
        tags: None,
        coordinator: None,
        parent: parent.map(str::to_owned),
        workspaces: Vec::new(),
    };
    let projects = [
        project("a", None),
        project("b", Some("a")),
        project("c", None),
    ];
    let item = |project: &str, state: &str| WorkItem {
        id: format!("{project}{state}"),
        project: project.into(),
        title: "t".into(),
        state: state.into(),
        tags: Vec::new(),
        owner: None,
        source: None,
        links: Vec::new(),
        created_at: String::new(),
        updated_at: String::new(),
        done_at: None,
        by: By::User,
        review: None,
        needs_triage: false,
        ask: None,
        answers: None,
        questions: None,
        rank: None,
    };
    let items = [
        item("a", "doing"),
        item("b", "you"),
        item("b", "done"),
        item("c", "open"),
    ];
    assert_eq!(
        board_counts(&projects, &items, "a"),
        BoardCounts {
            open: 2,
            for_you: 1
        }
    );
    assert_eq!(
        board_counts(&projects, &items, "c"),
        BoardCounts {
            open: 1,
            for_you: 0
        }
    );
    assert_eq!(
        board_counts(&projects, &items, "new"),
        BoardCounts::default()
    );
}

#[tokio::test(start_paused = true)]
async fn an_item_id_written_in_a_text_is_located_by_its_whole_id_or_a_prefix_naming_one_item() {
    let kit = setup();
    let service = &kit.service;
    let item = service
        .add(&p(json!({"title": "Link item ids"})), &user())
        .await
        .unwrap();
    // Two items sharing a prefix: that prefix names neither.
    for id in ["abcdef0011111111", "abcdef0022222222"] {
        let mut twin = item.clone();
        twin.id = id.to_owned();
        service
            .write(|store| store.save_item(twin, None, None))
            .unwrap();
    }
    let short = item.id[..8].to_owned();
    let upper = item.id[..10].to_ascii_uppercase();
    let asked = json!({"ids": [
        short, upper, item.id, "abcdef00", "abcdef0022222222",
        "00000000", "abc", "zzzzzzzz", 7,
    ]});
    let found = handle_work_rpc(service, "bridge.work.locate", &p(asked))
        .await
        .unwrap();
    let place = json!({"item": item.id, "title": "Link item ids"});
    assert_eq!(
        found,
        json!({"found": {
            short: place,
            upper: place,
            item.id.clone(): place,
            "abcdef0022222222": {"item": "abcdef0022222222", "title": "Link item ids"},
        }})
    );
    assert!(is_work_method("bridge.work.locate"));
}

#[tokio::test(start_paused = true)]
async fn an_item_s_comments_go_to_its_owner_or_coordinator_on_any_connection_and_say_why_they_wait()
{
    // The Mac's `tasks` project: its coordinator on the Mac, the item's
    // owner a desktop session.
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![
            pane("wF:p5", None, None),
            pane("w4G:p1", None, None),
        ]))
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "tasks", "coordinator": "local/wF:p5"})),
            &user(),
        )
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({"project": "tasks", "title": "Sailing class", "state": "you", "ask": "Send it?", "owner": "desktop/w4G:p1"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(item.owner.as_ref().unwrap().session, "desktop/w4G:p1");
    // Both machines offline: they wait, saying why and until when.
    kit.fake.offline.lock().unwrap().push("local".into());
    kit.fake.offline.lock().unwrap().push("desktop".into());
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Waiting(Some(
            "the owner's machine (desktop) is offline and the coordinator's machine (local) is offline; they go when one is back, or give the item an owner that runs".into()
        )))
    );
    // The owner's machine away: the coordinator takes its comments
    // meanwhile, told whose item it is; the owner keeps it.
    kit.fake.offline.lock().unwrap().retain(|id| id != "local");
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "local".into(),
            pane_id: "wF:p5".into(),
            note: Some("This item is desktop/w4G:p1's, whose machine is offline: its comments come to you, the project's coordinator, meanwhile.".into()),
        })
    );
    assert_eq!(
        service.owner_pane(&item.id, "local").await.as_deref(),
        Some("wF:p5")
    );
    let kept = service.read(|store| store.item(&item.id).cloned()).unwrap();
    assert_eq!(kept.owner.unwrap().session, "desktop/w4G:p1");
    kit.fake.offline.lock().unwrap().clear();
    // An owner on the desktop that runs takes them there.
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "desktop".into(),
            pane_id: "w4G:p1".into(),
            note: None,
        })
    );
    assert_eq!(
        service.owner_pane(&item.id, "desktop").await.as_deref(),
        Some("w4G:p1")
    );
    // The coordinator's machine away and the owner's pane gone: they
    // wait, saying why.
    kit.fake
        .panes
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .retain(|pane| pane.pane_id != "w4G:p1");
    kit.fake.offline.lock().unwrap().push("local".into());
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Waiting(Some(
            "the owner's session (desktop/w4G:p1) is gone and the coordinator's machine (local) is offline; they go when it is back, or give the item an owner that runs".into()
        )))
    );
    // The Mac back: the coordinator takes the item of the gone owner, and
    // is told so with its comments.
    kit.fake.offline.lock().unwrap().clear();
    let note = "This item was desktop/w4G:p1's, whose session is gone: as the project's coordinator, it came to you with its comments and is yours now (keep it, or give it to a session that runs).";
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "local".into(),
            pane_id: "wF:p5".into(),
            note: Some(note.into()),
        })
    );
    let taken = service.read(|store| store.item(&item.id).cloned()).unwrap();
    assert_eq!(taken.owner.unwrap().session, "local/wF:p5");
    // Its own now: still told for a while, whichever call asks first.
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "local".into(),
            pane_id: "wF:p5".into(),
            note: Some(note.into()),
        })
    );
    tokio::time::advance(Duration::from_millis(61 * 60_000)).await;
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "local".into(),
            pane_id: "wF:p5".into(),
            note: None,
        })
    );
    // Nobody's item in a project without a coordinator: None, as before.
    service
        .project_set(&p(json!({"name": "solo"})), &user())
        .await
        .unwrap();
    let lone = service
        .add(
            &p(json!({"project": "solo", "title": "Lone", "state": "you", "ask": "Ok?"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(
        service.owner_route(&lone.id).await,
        Some(OwnerRoute::Waiting(None))
    );
    assert_eq!(service.owner_route("zzzzzzzz").await, None);
}

fn removed(id: &str, cwd: &str) -> Pane {
    pane(id, None, Some(&format!("{cwd} (deleted)")))
}

#[tokio::test(start_paused = true)]
async fn an_owner_whose_folder_was_removed_hands_its_item_to_the_coordinator_with_its_comments() {
    // gst2-control-task's worktree was removed; its pane stays in Herdr.
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![
            removed("w17:pJ", "/gst/2.0/gst2-control-task"),
            pane("w32:p1", None, Some("/gst/2.0")),
        ]))
    });
    let service = &kit.service;
    service
        .project_set(&p(json!({"name": "gst2"})), &user())
        .await
        .unwrap();
    let item = service
        .add(
            &p(json!({"project": "gst2", "title": "Control task", "state": "doing", "owner": "desktop/w17:pJ"})),
            &user(),
        )
        .await
        .unwrap();
    // No coordinator: the comments wait, saying why, and the owner stays.
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Waiting(Some(
            "the owner's session (desktop/w17:pJ) cannot start: its session's folder was removed (/gst/2.0/gst2-control-task) and the project has no coordinator; give the item an owner that runs (or the project a coordinator)".into()
        )))
    );
    // With a coordinator that runs: it takes the comments and the item.
    service
        .project_set(
            &p(json!({"name": "gst2", "coordinator": "desktop/w32:p1"})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(
        service.owner_route(&item.id).await,
        Some(OwnerRoute::Pane {
            connection_id: "desktop".into(),
            pane_id: "w32:p1".into(),
            note: Some("This item was desktop/w17:pJ's, whose folder was removed (/gst/2.0/gst2-control-task): as the project's coordinator, it came to you with its comments and is yours now (keep it, or give it to a session that runs).".into()),
        })
    );
    let taken = service.read(|store| store.item(&item.id).cloned()).unwrap();
    assert_eq!(taken.owner.unwrap().session, "desktop/w32:p1");
    assert_eq!(taken.state, "doing");
    let logs = kit.fake.logs.lock().unwrap().clone();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].1["from"], json!("desktop/w17:pJ"));
    assert_eq!(logs[0].1["to"], json!("desktop/w32:p1"));
}

#[tokio::test(start_paused = true)]
async fn an_agent_adds_at_most_60_items_a_minute_the_user_and_updates_never_limited() {
    let kit = setup();
    let service = &kit.service;
    let busy = agent(Some("Claude"), Some("desktop/w1:p1"));
    let mut first = None;
    for n in 0..60 {
        let item = service
            .add(
                &p(json!({"project": "roamgate", "title": format!("Task {n}")})),
                &busy,
            )
            .await
            .unwrap();
        first.get_or_insert(item.id);
        tokio::time::advance(Duration::from_millis(500)).await;
    }
    let refused = service
        .add(
            &p(json!({"project": "roamgate", "title": "One more"})),
            &busy,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, Some("invalid"));
    assert!(
        refused.message.contains("at most 60 items a minute")
            && refused.message.contains("desktop/w1:p1")
            && refused.message.contains("in 30 s"),
        "{}",
        refused.message
    );
    // Another agent, the user, and changes are not held back.
    service
        .add(
            &p(json!({"project": "roamgate", "title": "Elsewhere"})),
            &agent(Some("Claude"), Some("desktop/w2:p1")),
        )
        .await
        .unwrap();
    service
        .add(&p(json!({"title": "Mine"})), &user())
        .await
        .unwrap();
    service
        .update(&p(json!({"item": first.unwrap(), "state": "doing"})), &busy)
        .await
        .unwrap();
    // A minute after its first add, the oldest has left the window.
    tokio::time::advance(Duration::from_millis(30_000)).await;
    service
        .add(
            &p(json!({"project": "roamgate", "title": "One more"})),
            &busy,
        )
        .await
        .unwrap();
    assert_eq!(service.read(|store| store.items().len()), 63);
}

async fn gst2_project(service: &WorkService, root: &std::path::Path) {
    service
        .project_set(
            &p(json!({
                "name": "gst2",
                "roots": [root.to_string_lossy()],
                "coordinator": {"session": "desktop/w32:p1"},
                "tags": ["video", "caps"],
            })),
            &user(),
        )
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_design_repository_s_rfcs_and_tracking_files_become_items_once() {
    let kit = setup();
    let service = &kit.service;
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    std::fs::create_dir_all(root.join("rfcs")).unwrap();
    std::fs::write(root.join("rfcs/0000-template.md"), "# RFC-0000: Template\n").unwrap();
    std::fs::write(
        root.join("rfcs/0053-video.md"),
        "# RFC-0053: Video elements\n\n- **Status:** accepted 2026-11-11\n\n### D1. Crates\n\n> **Answered 2026-11-11:** \"as gst-plugins-rs\".\n",
    )
    .unwrap();
    std::fs::write(
        root.join("rfcs/0054-demux.md"),
        "# RFC-0054: A real demuxer\n\n- **Status:** draft; not built.\n\n- [ ] **D1. First codec.** Which one?\n  - a) H.264\n  - b) AV1\n- [x] **D3. Which decoder.** Pure Rust.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("gst2-video.md"),
        "# gst2-video: the first video elements\n\nWhere it stands.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("gst2-control.md"),
        "# gst2-control: the control task\n\nPhases.\n",
    )
    .unwrap();
    gst2_project(service, root).await;
    let dir = root.to_string_lossy().into_owned();
    // An item pointing to RFC-0054, the video worktree's only item, and
    // two steps of the control task's worktree.
    let pointing = service
        .add(
            &p(json!({"project": "gst2", "title": "Demux: answer the plan", "state": "done", "links": [{"kind": "decision", "path": "rfcs/0054-demux.md", "id": "D1"}]})),
            &user(),
        )
        .await
        .unwrap();
    let video = service
        .add(
            &p(json!({"project": "gst2", "title": "Video elements", "state": "done", "links": [{"kind": "branch", "name": "task/video", "root": format!("{dir}/gst2-video")}]})),
            &user(),
        )
        .await
        .unwrap();
    let mut steps: Vec<String> = Vec::new();
    for phase in 1..=2 {
        let step = service
            .add(
                &p(json!({"project": "gst2", "title": format!("Control phase {phase}"), "state": "done", "links": [{"kind": "branch", "name": format!("task/p{phase}"), "root": format!("{dir}/gst2-control")}]})),
                &user(),
            )
            .await
            .unwrap();
        steps.push(step.id);
    }

    let dry = crate::import::import_docs(
        service,
        &p(json!({"dir": dir, "project": "gst2", "dry_run": true})),
    )
    .await
    .unwrap();
    assert!(
        dry.rfcs
            .iter()
            .all(|rfc| rfc.item.is_none() && rfc.action == "add")
    );
    assert_eq!(
        service
            .list(&p(json!({"project": "gst2"})), None)
            .await
            .unwrap()
            .len(),
        4
    );

    let done = crate::import::import_docs(service, &p(json!({"dir": dir, "project": "gst2"})))
        .await
        .unwrap();
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    let [video_rfc, demux] = &done.rfcs[..] else {
        panic!("{:?}", done.rfcs)
    };
    assert_eq!(video_rfc.title, "RFC-0053: Video elements");
    assert_eq!(
        (
            video_rfc.state.as_str(),
            video_rfc.threads,
            video_rfc.resolved
        ),
        ("done", 0, 1)
    );
    assert_eq!(demux.state, "you");
    assert_eq!(
        (demux.open.clone(), demux.decided.clone()),
        (vec!["D1".to_owned()], vec!["D3".to_owned()])
    );
    assert_eq!((demux.threads, demux.resolved), (1, 1));
    assert_eq!(demux.linked, std::slice::from_ref(&pointing.id));
    let demux_item = kit.item(demux.item.as_ref().unwrap());
    assert_eq!(demux_item.tags[..2], ["rfc", "rfc-0054"]);
    assert_eq!(demux_item.source.as_deref(), Some("rfcs/0054-demux.md"));
    // The coordinator's: For you, asked, and nothing to tell it.
    assert_eq!(demux_item.owner.as_ref().unwrap().session, "desktop/w32:p1");
    assert!(demux_item.ask.as_deref().unwrap().contains("D1"));
    let threads = service
        .threads(&demux_item.id, false)
        .await
        .unwrap()
        .unwrap()
        .threads;
    let part = threads
        .iter()
        .find(|thread| thread.message("quote").is_some())
        .unwrap();
    assert_eq!(part.message("quote"), Some(&json!("D1. First codec.")));
    assert!(part.comments[0].body.contains("b) AV1"));
    assert!(!part.resolved);
    // An answered decision: a resolved thread on its part, its answer in
    // the text.
    let answered = threads
        .iter()
        .find(|thread| thread.message("quote") == Some(&json!("D3. Which decoder.")))
        .unwrap();
    assert!(answered.resolved);
    assert!(answered.comments[0].body.contains("Pure Rust."));
    assert!(has_item_link(&kit.item(&demux_item.id), &pointing.id));

    // Tracking files: the video worktree's item takes its file; the
    // control task gets a feature item, its phases linked to it.
    let [control, video_file] = &done.tracking[..] else {
        panic!("{:?}", done.tracking)
    };
    assert_eq!(video_file.item.as_deref(), Some(video.id.as_str()));
    assert_eq!(video_file.action, "update");
    assert_eq!(control.action, "add");
    let mut linked = control.linked.clone();
    linked.sort();
    let mut expected = steps.clone();
    expected.sort();
    assert_eq!(linked, expected);
    let feature = kit.item(control.item.as_ref().unwrap());
    assert_eq!(feature.title, "gst2-control: the control task");
    assert_eq!(feature.state, "done");
    // Each step is part of the feature; the feature needs none of them.
    for step in &steps {
        assert!(has_part_link(&kit.item(step), &feature.id));
        assert!(!has_item_link(&feature, step));
    }

    // Again: nothing new.
    let count = service
        .list(&p(json!({"project": "gst2"})), None)
        .await
        .unwrap()
        .len();
    let again = crate::import::import_docs(service, &p(json!({"dir": dir, "project": "gst2"})))
        .await
        .unwrap();
    assert!(again.rfcs.iter().all(|rfc| rfc.action == "update"
        && rfc.threads == 0
        && rfc.resolved == 0
        && rfc.linked.is_empty()));
    assert!(
        again
            .tracking
            .iter()
            .all(|file| file.action == "update" && file.linked.is_empty())
    );
    assert_eq!(
        service
            .list(&p(json!({"project": "gst2"})), None)
            .await
            .unwrap()
            .len(),
        count
    );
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

#[tokio::test]
async fn an_import_sets_the_states_asked_and_hands_an_item_s_ask_to_its_rfc() {
    let kit = setup();
    let service = &kit.service;
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    std::fs::create_dir_all(root.join("rfcs")).unwrap();
    std::fs::write(
        root.join("rfcs/0054-demux.md"),
        "# RFC-0054: A real demuxer\n\n- **Status:** draft\n\n- [ ] **D1. First codec.** Which one?\n",
    )
    .unwrap();
    std::fs::write(
        root.join("gst2-buffer.md"),
        "# gst2-buffer: buffers\n\nINTEGRATED.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("gst2-pad-contract.md"),
        "# gst2-pad-contract\n\nThe split pad.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("rfcs/0055-in-flight.md"),
        "# RFC-0055: Data in flight\n\n- **Status:** draft\n\n- [ ] **D1. Quiet or drained.** Which?\n",
    )
    .unwrap();
    gst2_project(service, root).await;
    let dir = root.to_string_lossy().into_owned();
    // The landed work a tracking file describes, unlinked to it.
    let landed = service
        .add(
            &p(json!({"project": "gst2", "title": "Pushers, events and pulling", "state": "done", "text": "Landed."})),
            &user(),
        )
        .await
        .unwrap();
    // A step of the pad contract's worktree, waiting for it already.
    let waiting_step = service
        .add(
            &p(json!({"project": "gst2", "title": "Pad contract: a fix", "links": [{"kind": "item", "id": landed.id}, {"kind": "branch", "name": "task/pads", "root": format!("{dir}/gst2-pad-contract")}]})),
            &user(),
        )
        .await
        .unwrap();
    // An item that already is RFC-0055, by another name.
    let drafted = service
        .add(
            &p(json!({"project": "gst2", "title": "RFC: buffers in flight", "tags": ["scheduling"], "state": "you", "ask": "Read the summary", "answers": ["Open a review", "Later"], "text": "A summary."})),
            &user(),
        )
        .await
        .unwrap();
    // An item asking RFC-0054's D1 itself.
    let asking = service
        .add(
            &p(json!({"project": "gst2", "title": "Demux: answer D1", "state": "you", "ask": "Answer D1", "links": [{"kind": "decision", "path": "rfcs/0054-demux.md", "id": "D1"}]})),
            &user(),
        )
        .await
        .unwrap();
    // A step pointing to the RFC that needs the asking item: the RFC
    // needing it would loop once the asking item needs the RFC.
    let after = service
        .add(
            &p(json!({"project": "gst2", "title": "Demux: a step", "links": [{"kind": "item", "id": asking.id}, {"kind": "decision", "path": "rfcs/0054-demux.md", "id": "D1"}]})),
            &user(),
        )
        .await
        .unwrap();
    assert!(
        crate::import::import_docs(
            service,
            &p(json!({"dir": dir, "project": "gst2", "states": {"gst2-buffer.md": "you"}})),
        )
        .await
        .unwrap_err()
        .message
        .contains("open or done")
    );
    let wait = json!({"rfcs/0054-demux.md": [&asking.id[..8]]});
    let dry = crate::import::import_docs(
        service,
        &p(json!({"dir": dir, "project": "gst2", "dry_run": true, "wait_on_rfc": wait, "states": {"gst2-buffer.md": "done"}})),
    )
    .await
    .unwrap();
    assert_eq!(dry.rfcs[0].waits, std::slice::from_ref(&asking.id));
    assert!(dry.rfcs[0].linked.is_empty());
    assert_eq!(dry.tracking[0].state, "done");

    let done = crate::import::import_docs(
        service,
        &p(json!({"dir": dir, "project": "gst2", "wait_on_rfc": wait, "rfc_items": {"rfcs/0055-in-flight.md": &drafted.id[..8]}, "features": {"gst2-pad-contract.md": &landed.id[..8]}})),
    )
    .await
    .unwrap();
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    // The item that was RFC-0055 is its item now.
    let in_flight = &done.rfcs[1];
    assert_eq!(
        (in_flight.action.as_str(), in_flight.item.as_deref()),
        ("adopt", Some(drafted.id.as_str()))
    );
    let adopted = kit.item(&drafted.id);
    assert_eq!(adopted.title, "RFC-0055: Data in flight");
    assert_eq!(adopted.source.as_deref(), Some("rfcs/0055-in-flight.md"));
    assert_eq!(adopted.tags, ["rfc", "rfc-0055", "scheduling"]);
    assert!(adopted.ask.as_deref().unwrap().contains("D1"));
    assert_eq!(adopted.answers, None);
    assert_eq!(in_flight.threads, 1);
    let rfc = done.rfcs[0].item.clone().unwrap();
    // The old item waits for the RFC, its ask gone; the RFC asks.
    let old = kit.item(&asking.id);
    assert_eq!((old.state.as_str(), old.ask.as_deref()), ("open", None));
    assert!(has_item_link(&old, &rfc));
    let rfc_item = kit.item(&rfc);
    assert!(!has_item_link(&rfc_item, &asking.id));
    assert!(!has_item_link(&rfc_item, &after.id));
    assert!(done.rfcs[0].linked.is_empty());

    assert_eq!(rfc_item.state, "you");
    // The named feature took its file, and stays done.
    let pads = &done.tracking[1];
    assert_eq!(
        (pads.action.as_str(), pads.item.as_deref()),
        ("update", Some(landed.id.as_str()))
    );
    assert_eq!(kit.item(&landed.id).state, "done");
    // A step that needs it already is made part of it too, once.
    assert_eq!(pads.linked, std::slice::from_ref(&waiting_step.id));
    assert!(has_part_link(&kit.item(&waiting_step.id), &landed.id));
    assert!(!has_item_link(&kit.item(&landed.id), &waiting_step.id));
    assert!(
        kit.item(&landed.id).links.iter().any(
            |link| matches!(link, WorkLink::File { path, .. } if path == "gst2-pad-contract.md")
        )
    );
    // The new feature came in open; a rerun with its state sets it done.
    let feature = done.tracking[0].item.clone().unwrap();
    assert_eq!(kit.item(&feature).state, "open");
    let again = crate::import::import_docs(
        service,
        &p(json!({"dir": dir, "project": "gst2", "wait_on_rfc": wait, "states": {"gst2-buffer.md": "done"}})),
    )
    .await
    .unwrap();
    assert_eq!(again.tracking[0].item.as_deref(), Some(feature.as_str()));
    // Found again by its file link, without `features`.
    assert_eq!(again.tracking[1].item.as_deref(), Some(landed.id.as_str()));
    assert_eq!(
        (again.rfcs[1].action.as_str(), again.rfcs[1].threads),
        ("update", 0)
    );
    assert_eq!(kit.item(&feature).state, "done");
    assert!(again.rfcs[0].waits == [asking.id.clone()]);
    assert_eq!(
        kit.item(&asking.id)
            .links
            .iter()
            .filter(|link| matches!(link, WorkLink::Item { .. }))
            .count(),
        1
    );
    let unknown = crate::import::import_docs(
        service,
        &p(json!({"dir": dir, "project": "gst2", "dry_run": true, "wait_on_rfc": {"rfcs/0099-x.md": &asking.id[..8]}})),
    )
    .await
    .unwrap();
    assert!(unknown.problems[0].contains("not an RFC here"));
}

#[tokio::test]
async fn an_import_brings_the_design_files_parts_into_each_step_once() {
    let kit = setup();
    let service = &kit.service;
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    std::fs::create_dir_all(root.join("rfcs")).unwrap();
    std::fs::write(
        root.join("rfcs/0054-demux.md"),
        "# RFC-0054: Demux\n\n- **Status:** draft\n\n## 3. The pieces\n\n### `filesrc`\n\nServes pulls from a file.\n\n## 4. Decisions\n\n- [ ] **D1. Codec.** H.264 behind an `h264parse`.\n- [x] **D9. Parser first.** `h264parse` is built first.\n\n## 7. Prior art\n\n| What | Call |\n|---|---|\n| `filesrc` | adopt |\n| `h264parse` | **not now** (D9) |\n",
    )
    .unwrap();
    gst2_project(service, root).await;
    let dir = root.to_string_lossy().into_owned();
    let feature = service
        .add(
            &p(json!({"project": "gst2", "title": "Demux and decode", "text": "The feature.", "links": [{"kind": "file", "path": "rfcs/0054-demux.md", "root": dir}]})),
            &user(),
        )
        .await
        .unwrap();
    let step = |title: &str, links: Value| {
        let params =
            p(json!({"project": "gst2", "title": title, "text": "Two lines.", "links": links}));
        async move { service.add(&params, &user()).await.unwrap() }
    };
    let parse = step(
        "h264parse: the parser before the decoder",
        json!([{"kind": "item", "id": feature.id}]),
    )
    .await;
    let filesrc = step(
        "filesrc: serve pulls",
        json!([{"kind": "item", "id": feature.id}]),
    )
    .await;
    let lonely = step(
        "Something else entirely",
        json!([{"kind": "item", "id": feature.id}]),
    )
    .await;
    std::fs::write(
        root.join("gst2-demux.md"),
        format!(
            "# gst2-demux\n\nSteps: `{}` parser, `{}` filesrc, `{}` other.\n",
            &parse.id[..8],
            &filesrc.id[..8],
            &lonely.id[..8]
        ),
    )
    .unwrap();
    let params =
        p(json!({"dir": dir, "project": "gst2", "features": {"gst2-demux.md": feature.id}}));
    let done = crate::import::import_docs(service, &params).await.unwrap();
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    let of = |id: &str| {
        done.steps
            .iter()
            .find(|step| step.item == id)
            .unwrap()
            .clone()
    };
    let parsed = of(&parse.id);
    assert_eq!(parsed.action, "append");
    assert_eq!(
        parsed.sources,
        [
            "rfcs/0054-demux.md § D1. Codec.",
            "rfcs/0054-demux.md § D9. Parser first.",
            "rfcs/0054-demux.md § 7. Prior art (table: h264parse)",
        ]
    );
    assert!(parsed.flags[0].contains("not now"), "{:?}", parsed.flags);
    assert_eq!(of(&filesrc.id).sources[0], "rfcs/0054-demux.md § filesrc");
    assert_eq!(of(&lonely.id).action, "none");
    let kit = &kit;
    let text = |id: &str| {
        let id = id.to_owned();
        async move {
            let snapshot = kit.service.threads(&id, false).await.unwrap().unwrap();
            let item = kit.item(&id);
            crate::shared::work_description_thread(&snapshot.threads, &item.created_at)
                .unwrap()
                .comments[0]
                .body
                .clone()
        }
    };
    let first = text(&parse.id).await;
    assert!(
        first.starts_with("Two lines.\n\n<!-- roamgate-import"),
        "{first}"
    );
    assert!(
        first.contains("## From rfcs/0054-demux.md § D9. Parser first.\n\n**D9. Parser first.**")
    );
    // Again: the same text, not stacked.
    let again = crate::import::import_docs(service, &params).await.unwrap();
    assert!(
        again
            .steps
            .iter()
            .all(|step| step.action == "unchanged" || step.action == "none")
    );
    assert_eq!(text(&parse.id).await, first);
}

#[tokio::test(start_paused = true)]
async fn an_import_waits_out_the_limit_on_an_agent_s_new_items() {
    let kit = setup();
    let service = &kit.service;
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    std::fs::create_dir_all(root.join("rfcs")).unwrap();
    for number in 1..=65 {
        std::fs::write(
            root.join(format!("rfcs/{number:04}-r.md")),
            format!("# RFC-{number:04}: Number {number}\n\n- **Status:** draft\n"),
        )
        .unwrap();
    }
    gst2_project(service, root).await;
    let done = crate::import::import_docs(
        service,
        &p(json!({"dir": root.to_string_lossy(), "project": "gst2", "tracking": false})),
    )
    .await
    .unwrap();
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    assert_eq!(done.rfcs.len(), 65);
    assert!(done.rfcs.iter().all(|rfc| rfc.item.is_some()));
}

/// Workspaces on the Mac: the bank's letters folder, under no project,
/// and the calendar checkout, under two nested roots.
async fn mac() -> Kit {
    let kit = setup_with(|fake| {
        fake.sessions = Some(vec!["mac/w1A:p1".into(), "mac/w14:p1".into()]);
        fake.panes = Some(Mutex::new(vec![
            pane(
                "w1A:p1",
                Some("w1A"),
                Some("/Users/me/Admin/archive/letters"),
            ),
            pane(
                "w14:p1",
                Some("w14"),
                Some("/Users/me/devel/calendar-mcp/src"),
            ),
        ]));
        let workspace = |id: &str, label: &str| Workspace {
            workspace_id: id.into(),
            label: Some(label.into()),
            cwd: None,
            worktree: None,
        };
        fake.workspaces = Some(vec![
            workspace("w1A", "banque"),
            workspace("w14", "calendar-mcp"),
        ]);
    });
    for (name, root) in [
        ("devel", "/Users/me/devel"),
        ("calendar", "/Users/me/devel/calendar-mcp"),
    ] {
        kit.service
            .project_set(
                &p(json!({"name": name, "roots": [{"connectionId": "mac", "path": root}]})),
                &user(),
            )
            .await
            .unwrap();
    }
    kit
}

#[tokio::test(start_paused = true)]
async fn an_agent_naming_no_project_adds_to_its_workspace_s_board_on_any_connection() {
    // Under a project's root: the closest root's project.
    let kit = mac().await;
    let held = tool(
        &kit,
        "work_add",
        json!({"title": "Answer the sync question"}),
        "Claude in calendar-mcp",
        Some("mac/w14:p1"),
    )
    .await
    .unwrap();
    assert_eq!(held["item"]["project"], "calendar");
    // Under none: a project named after its workspace, made with it.
    let made = tool(
        &kit,
        "work_add",
        json!({"title": "Follow up on the bank's reply", "state": "you", "ask": "Read the reply."}),
        "Claude in banque",
        Some("mac/w1A:p1"),
    )
    .await
    .unwrap();
    assert_eq!(made["item"]["project"], "banque");
    let banque = kit
        .service
        .read(|store| store.project("banque").cloned())
        .unwrap();
    assert_eq!(banque.roots[0].connection_id, "mac");
    assert_eq!(banque.roots[0].path, "/Users/me/Admin/archive/letters");
    assert_eq!(
        banque.coordinator.map(|coordinator| coordinator.session),
        Some("mac/w1A:p1".to_owned())
    );
    // workspace: false leaves the tag out, not the board.
    let untagged = kit
        .service
        .add(
            &p(json!({"title": "Not about here", "workspace": false})),
            &agent(None, Some("mac/w14:p1")),
        )
        .await
        .unwrap();
    assert_eq!(untagged.project, "calendar");
    assert!(!has_ws_tag(&untagged));
    assert!(
        kit.service
            .read(|store| store.items().iter().all(|item| item.project != "roamgate"))
    );
}

#[tokio::test(start_paused = true)]
async fn an_agent_whose_workspace_cannot_be_told_names_the_project_or_is_refused() {
    let kit = mac().await;
    let unknown = kit
        .service
        .add(
            &p(json!({"title": "Lost"})),
            &agent(None, Some("mac/w99:p9")),
        )
        .await
        .unwrap_err();
    assert_eq!(unknown.code, Some("invalid"));
    assert!(
        unknown
            .message
            .starts_with("project is required: the workspace of mac/w99:p9")
    );
    let nameless = kit
        .service
        .add(&p(json!({"title": "Lost"})), &agent(None, None))
        .await
        .unwrap_err();
    assert!(nameless.message.contains("names no agent session"));
    let away = gstreamer(|fake| fake.panes_hang = true).await;
    assert!(
        away.service
            .add(
                &p(json!({"title": "Slow"})),
                &agent(None, Some("desktop/w36:p1"))
            )
            .await
            .unwrap_err()
            .message
            .starts_with("project is required")
    );
    // Nothing landed on roamgate; naming it still works, and the user's
    // own add with none still goes there.
    assert!(kit.service.read(|store| store.items().is_empty()));
    let named = kit
        .service
        .add(
            &p(json!({"project": "roamgate", "title": "Named"})),
            &agent(None, None),
        )
        .await
        .unwrap();
    assert_eq!(named.project, "roamgate");
    let users = kit
        .service
        .add(&p(json!({"title": "Mine"})), &user())
        .await
        .unwrap();
    assert_eq!(users.project, "roamgate");
}

#[tokio::test]
async fn steps_are_part_of_their_feature_needs_are_shown_and_a_loop_through_either_is_refused() {
    let kit = setup();
    let service = &kit.service;
    let add = |title: &str, extra: Value| {
        let mut params = json!({"project": "roamgate", "title": title});
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        let params = p(params);
        async move { service.add(&params, &user()).await }
    };
    let feature = add("Demux and decode", json!({})).await.unwrap();
    // A prefix names the feature; the link keeps its whole id.
    let step = add(
        "Port the parser",
        json!({"state": "done", "links": [{"kind": "part", "id": &feature.id[..8]}]}),
    )
    .await
    .unwrap();
    assert_eq!(
        links(&step),
        json!([{"kind": "part", "id": feature.id.clone()}])
    );
    let asked = add(
        "Pick the codec",
        json!({"state": "you", "ask": "Pick one", "links": [{"kind": "part", "id": feature.id}]}),
    )
    .await
    .unwrap();
    let other = add(
        "Audio decoder port",
        json!({"links": [{"kind": "item", "id": feature.id}]}),
    )
    .await
    .unwrap();
    let error = add(
        "Nowhere",
        json!({"links": [{"kind": "part", "id": "0123456789abcdef"}]}),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("no work item"), "{error}");

    let board = service.board().await.unwrap();
    assert_eq!(
        board["relations"][&feature.id],
        json!({"steps": [step.id, asked.id], "stepsDone": 1, "stepsForYou": 1, "neededBy": [other.id]})
    );
    assert_eq!(
        board["relations"][&other.id],
        json!({"needs": [feature.id], "needsOpen": 1})
    );
    let text: Value = serde_json::from_str(service.board_text().await.unwrap().get()).unwrap();
    assert_eq!(text, board);

    // Itself, or itself through others: refused, for either relation.
    let update = |item: &str, links: Value| {
        let params = p(json!({"item": item, "add_links": links}));
        async move { service.update(&params, &user()).await }
    };
    let error = update(&feature.id, json!([{"kind": "part", "id": feature.id}]))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("part of itself"), "{error}");
    let error = update(&feature.id, json!([{"kind": "part", "id": step.id}]))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("part of itself"), "{error}");
    let error = update(&feature.id, json!([{"kind": "item", "id": other.id}]))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("need itself"), "{error}");
    // Across the relations is no loop: the feature may need its own step.
    let needs_step = update(&feature.id, json!([{"kind": "item", "id": step.id}]))
        .await
        .unwrap();
    assert!(has_item_link(&needs_step, &step.id));

    // The tools list them.
    let listed = tool(
        &kit,
        "work_list",
        json!({"item": feature.id}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    let line = &listed["item"];
    assert_eq!(line["steps"]["done"], 1);
    assert_eq!(line["steps"]["total"], 2);
    assert_eq!(line["steps"]["for_you"], 1);
    assert_eq!(line["steps"]["items"][1]["title"], "Pick the codec");
    assert_eq!(line["needed_by"][0]["id"], json!(other.id));
    assert_eq!(line["needs"][0]["state"], "done");
    assert!(line.get("blocked").is_none());
    let listed = tool(&kit, "work_list", json!({"item": other.id}), "Claude", None)
        .await
        .unwrap();
    assert_eq!(listed["item"]["blocked"], true);
    assert_eq!(
        listed["item"]["links"][0]["text"],
        format!("needs {}", &feature.id[..8])
    );
}

#[tokio::test(start_paused = true)]
async fn the_sweep_gives_live_items_of_removed_folders_to_their_coordinator_and_logs_each() {
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![
            removed("w17:pJ", "/gst/2.0/gst2-control-task"),
            removed("w1F:p2", "/clients/task-183"),
            pane("w32:p1", None, Some("/gst/2.0")),
            pane("w36:p1", None, Some("/gst/2.0/gst2-video")),
        ]))
    });
    let service = &kit.service;
    service
        .project_set(
            &p(json!({"name": "gst2", "coordinator": "desktop/w32:p1"})),
            &user(),
        )
        .await
        .unwrap();
    service
        .project_set(&p(json!({"name": "acme"})), &user())
        .await
        .unwrap();
    let add = |title: &str, project: &str, owner: &str| {
        p(json!({"project": project, "title": title, "state": "open", "owner": owner}))
    };
    let live = service
        .add(&add("Control task", "gst2", "desktop/w17:pJ"), &user())
        .await
        .unwrap();
    let done = service
        .add(&add("Old step", "gst2", "desktop/w17:pJ"), &user())
        .await
        .unwrap();
    service
        .update(&p(json!({"item": done.id, "state": "done"})), &user())
        .await
        .unwrap();
    let running = service
        .add(&add("Video", "gst2", "desktop/w36:p1"), &user())
        .await
        .unwrap();
    // No coordinator to give it to: it stays.
    let orphan = service
        .add(&add("TASK-183", "acme", "desktop/w1F:p2"), &user())
        .await
        .unwrap();
    let moved = service.sweep_removed_owners().await;
    assert_eq!(
        moved,
        vec![(
            live.id.clone(),
            "desktop/w17:pJ".to_owned(),
            "desktop/w32:p1".to_owned()
        )]
    );
    let owner = |id: &str| {
        service
            .read(|store| store.item(id).cloned())
            .unwrap()
            .owner
            .unwrap()
            .session
    };
    assert_eq!(owner(&live.id), "desktop/w32:p1");
    assert_eq!(owner(&done.id), "desktop/w17:pJ");
    assert_eq!(owner(&running.id), "desktop/w36:p1");
    assert_eq!(owner(&orphan.id), "desktop/w1F:p2");
    let logs = kit.fake.logs.lock().unwrap().clone();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].1["item"], json!(live.id));
    assert_eq!(
        logs[0].1["why"],
        json!("folder was removed (/gst/2.0/gst2-control-task)")
    );
    // The item's history says who took it and why.
    assert_eq!(
        kit.pushes().last().unwrap().summary.as_deref(),
        Some(
            "The coordinator took \"Control task\" from desktop/w17:pJ, whose folder was removed (/gst/2.0/gst2-control-task)"
        )
    );
    // A second sweep moves nothing.
    assert!(service.sweep_removed_owners().await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_user_s_order_a_move_writes_one_rank_never_moved_items_follow_steps_have_their_own() {
    let kit = setup();
    let service = &kit.service;
    let mut ids = Vec::new();
    for title in ["First", "Second", "Third", "Fourth"] {
        tokio::time::advance(Duration::from_secs(60)).await;
        let item = service
            .add(&p(json!({"project": "roamgate", "title": title})), &user())
            .await
            .unwrap();
        ids.push(item.id);
    }
    let column = |kit: &Kit| -> Vec<String> {
        kit.service.read(|store| {
            let mut items: Vec<WorkItem> = store
                .items()
                .iter()
                .filter(|item| item.state == "open")
                .cloned()
                .collect();
            items.sort_by(crate::shared::compare_work_order);
            items.into_iter().map(|item| item.title).collect()
        })
    };
    // Never moved: the last changed first, as before.
    assert_eq!(column(&kit), ["Fourth", "Third", "Second", "First"]);
    let pushed = kit.pushes().len();
    let first = kit.item(&ids[0]);
    let moved = service
        .update(&p(json!({"item": &ids[0], "position": "top"})), &user())
        .await
        .unwrap();
    assert_eq!(moved.rank.as_deref(), Some("V"));
    // A move is no change of the item: its time and author stay.
    assert_eq!(moved.updated_at, first.updated_at);
    assert_eq!(column(&kit), ["First", "Fourth", "Third", "Second"]);
    assert_eq!(kit.pushes()[pushed].changed, ["items"]);
    // Below a never-moved one: those above its place are ranked on the way.
    service
        .update(
            &p(json!({"item": &ids[1], "position": {"after": &ids[2]}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(column(&kit), ["First", "Fourth", "Third", "Second"]);
    assert!(kit.item(&ids[3]).rank.is_some());
    assert!(kit.item(&ids[2]).rank.is_some());
    service
        .update(
            &p(json!({"item": &ids[1], "position": {"before": &ids[3][..8]}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(column(&kit), ["First", "Second", "Fourth", "Third"]);
    service
        .update(&p(json!({"item": &ids[0], "position": "bottom"})), &user())
        .await
        .unwrap();
    assert_eq!(column(&kit), ["Second", "Fourth", "Third", "First"]);
    // The order survives a restart; the record holds no rank.
    let reopened = store_at(kit.dir.path());
    let ranks: Vec<Option<String>> = ids
        .iter()
        .map(|id| reopened.item(id).unwrap().rank.clone())
        .collect();
    assert!(ranks.iter().all(Option::is_some), "{ranks:?}");
    let conn = rusqlite::Connection::open(kit.dir.path().join("work.sqlite")).unwrap();
    let data: String = conn
        .query_row("SELECT data FROM items WHERE id = ?", [&ids[0]], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(!data.contains("rank"), "{data}");
    // Done keeps its order; another column's item needs the state too.
    service
        .update(&p(json!({"item": &ids[2], "state": "doing"})), &user())
        .await
        .unwrap();
    let error = service
        .update(
            &p(json!({"item": &ids[0], "position": {"before": &ids[2]}})),
            &user(),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("give the state too"), "{error}");
    let moved = service
        .update(
            &p(json!({"item": &ids[0], "state": "doing", "position": {"before": &ids[2]}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(moved.state, "doing");
    let doing = service.read(|store| {
        let mut items: Vec<WorkItem> = store
            .items()
            .iter()
            .filter(|item| item.state == "doing")
            .cloned()
            .collect();
        items.sort_by(crate::shared::compare_work_order);
        items.into_iter().map(|item| item.id).collect::<Vec<_>>()
    });
    assert_eq!(doing, [ids[0].clone(), ids[2].clone()]);
    service.done(&p(json!({"item": &ids[3]})), &user()).unwrap();
    for (item, position) in [
        (&ids[3], json!("top")),
        (&ids[1], json!({"after": &ids[3]})),
    ] {
        let error = service
            .update(&p(json!({"item": item, "position": position})), &user())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("Done keeps"), "{error}");
    }
    for bad in [json!("middle"), json!({"before": "0123456789abcdef"})] {
        assert!(
            service
                .update(&p(json!({"item": &ids[1], "position": bad})), &user())
                .await
                .is_err()
        );
    }

    // A feature's steps, in their own order.
    let feature = service
        .add(
            &p(json!({"project": "roamgate", "title": "Feature"})),
            &user(),
        )
        .await
        .unwrap();
    let mut steps = Vec::new();
    for title in ["Step A", "Step B", "Step C"] {
        let step = service
            .add(
                &p(json!({"project": "roamgate", "title": title, "links": [{"kind": "part", "id": &feature.id}]})),
                &user(),
            )
            .await
            .unwrap();
        steps.push(step.id);
    }
    let steps_of = |board: Value| board["relations"][&feature.id]["steps"].clone();
    assert_eq!(steps_of(service.board().await.unwrap()), json!(steps));
    service
        .update(
            &p(json!({"item": &steps[2], "position": {"before": &steps[0], "feature": &feature.id}})),
            &user(),
        )
        .await
        .unwrap();
    assert_eq!(
        steps_of(service.board().await.unwrap()),
        json!([&steps[2], &steps[0], &steps[1]])
    );
    let error = service
        .update(
            &p(json!({"item": &ids[1], "position": {"before": &steps[0], "feature": &feature.id}})),
            &user(),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("steps of"), "{error}");
    // The tools list the items in the user's order.
    let listed = tool(&kit, "work_list", json!({"state": "open"}), "Claude", None)
        .await
        .unwrap();
    assert_eq!(listed["items"][0]["id"], json!(steps[2]));
    // An agent moves an item through the tool.
    let moved = tool(
        &kit,
        "work_update",
        json!({"item": &steps[1], "position": "top"}),
        "Claude",
        None,
    )
    .await
    .unwrap();
    assert_eq!(moved["item"]["id"], json!(steps[1]));
}

#[test]
fn an_older_board_gets_its_rank_column_in_place_and_an_older_write_keeps_the_ranks() {
    let dir = tempfile::tempdir().unwrap();
    // A version 1 board as an older Roamgate made it: no rank column.
    {
        let conn = rusqlite::Connection::open(dir.path().join("work.sqlite")).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE projects (id TEXT PRIMARY KEY, seq INTEGER NOT NULL, data TEXT NOT NULL) STRICT;
             CREATE TABLE items (id TEXT PRIMARY KEY, seq INTEGER NOT NULL, project TEXT NOT NULL, data TEXT NOT NULL) STRICT;
             CREATE INDEX items_seq ON items(seq);
             CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
             PRAGMA user_version = 1;",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO items (id, seq, project, data) VALUES ('0123456789abcdef', 1, 'roamgate', ?)",
            [json!({"id": "0123456789abcdef", "project": "roamgate", "title": "Old", "state": "open", "tags": [], "links": [], "createdAt": "2026-11-20T10:00:00.000Z", "updatedAt": "2026-11-20T10:00:00.000Z", "by": "user"}).to_string()],
        )
        .unwrap();
    }
    let mut store = store_at(dir.path());
    assert_eq!(store.item("0123456789abcdef").unwrap().rank, None);
    store
        .set_ranks(&[("0123456789abcdef".into(), "V".into())])
        .unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(dir.path().join("work.sqlite")).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
    // An older Roamgate rewrites the item, naming its own columns.
    conn.execute(
        "INSERT INTO items (id, seq, project, data) VALUES ('0123456789abcdef', 1, 'roamgate', ?)
         ON CONFLICT(id) DO UPDATE SET project = excluded.project, data = excluded.data",
        [json!({"id": "0123456789abcdef", "project": "roamgate", "title": "Renamed", "state": "open", "tags": [], "links": [], "createdAt": "2026-11-20T10:00:00.000Z", "updatedAt": "2026-11-20T11:00:00.000Z", "by": "user"}).to_string()],
    )
    .unwrap();
    drop(conn);
    let store = store_at(dir.path());
    let item = store.item("0123456789abcdef").unwrap();
    assert_eq!(item.title, "Renamed");
    assert_eq!(item.rank.as_deref(), Some("V"));
    // The readers that do not own the board read no rank.
    let (_, items) = crate::db::read_rows(dir.path()).unwrap().unwrap();
    assert!(items[0].get("rank").is_none());
}

#[tokio::test(start_paused = true)]
async fn a_session_s_target_is_its_pane_while_listed_its_agent_stopped_or_not_and_says_why_otherwise()
 {
    // A stopped conversation's pane (on a machine over SSH): Herdr still
    // lists the pane, a shell in it; it is the session's place.
    let kit = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![Pane {
            pane_id: "w1Y:p1".into(),
            workspace_id: Some("w1Y".into()),
            cwd: Some("/Users/me/devel/misc/mcps".into()),
            foreground_cwd: Some("/Users/me/devel/misc/mcps".into()),
        }]));
        fake.generation = Some(1);
    });
    let service = &kit.service;
    let target = |session: &str| {
        let session = session.to_owned();
        async move {
            service
                .session_target(&p(json!({"session": session})))
                .await
                .unwrap()
        }
    };
    assert_eq!(
        target("local/w1Y:p1").await.unwrap().to_json(),
        json!({"connectionId": "local", "runtimeGeneration": 1, "workspaceId": "w1Y", "paneId": "w1Y:p1"})
    );
    assert_eq!(target("local/w1Y:p2").await, Err(TargetMiss::Gone));
    assert_eq!(target("not an address").await, Err(TargetMiss::Address));
    // Its machine offline: not gone.
    kit.fake.offline.lock().unwrap().push("local".into());
    assert_eq!(target("local/w1Y:p1").await, Err(TargetMiss::Offline));
    // No runtime for the connection at all: offline too.
    let unknown = setup_with(|fake| {
        fake.panes = Some(Mutex::new(vec![pane("w1Y:p1", Some("w1Y"), None)]));
        fake.generation = None;
    });
    assert_eq!(
        unknown
            .service
            .session_target(&p(json!({"session": "local/w1Y:p1"})))
            .await
            .unwrap(),
        Err(TargetMiss::Offline)
    );
}
