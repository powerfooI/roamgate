//! The GitHub mirror against a fake `gh`: the allowlist, the private
//! check stopping it, the issues an item's changes make, what is left out
//! of what is posted, and the debounce. Threads and comments both ways are
//! the parity suite's (work/github-mirror.yaml), against the real review
//! service.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::gh::{Gh, GhError, GhOutput, GhRunner, Repo};
use super::render::{
    MIRROR_HEADER, issue_of, labels_of, opener_body, reply_body, signed, tags_in, thread_tag,
};
use super::*;
use crate::model::{ReviewComment, ReviewThread, WorkItem, WorkLink};
use crate::redact::{Cleaner, SCREENSHOT_PLACEHOLDER, SESSION_PLACEHOLDER};
use crate::service::{BoxFuture, WorkDeps, WorkMeta, WorkService};
use crate::store::{NoHistory, StoreWrites, WorkStore};
use roamgate_base::clock::TokioClock;
use roamgate_base::paths::{DataContext, Platform};

const REPO: &str = "owner/project";

type Answer = dyn Fn(&[String], Option<&Value>) -> GhOutput + Send + Sync;

/// A `gh` that answers from a closure and keeps every call.
struct FakeGh {
    answer: Box<Answer>,
    calls: Mutex<Vec<(Vec<String>, Option<Value>)>>,
}

impl FakeGh {
    fn new(
        answer: impl Fn(&[String], Option<&Value>) -> GhOutput + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            calls: Mutex::default(),
        })
    }

    fn calls(&self) -> Vec<(Vec<String>, Option<Value>)> {
        self.calls.lock().unwrap().clone()
    }

    /// The calls as `METHOD path`.
    fn lines(&self) -> Vec<String> {
        self.calls()
            .iter()
            .map(|(args, _)| format!("{} {}", args[4], args[5]))
            .collect()
    }

    fn writes(&self) -> Vec<String> {
        self.lines()
            .into_iter()
            .filter(|line| !line.starts_with("GET "))
            .collect()
    }
}

impl GhRunner for FakeGh {
    fn run(&self, args: Vec<String>, stdin: Option<Vec<u8>>) -> BoxFuture<'_, GhOutput> {
        let body = stdin.map(|bytes| serde_json::from_slice(&bytes).unwrap());
        let out = (self.answer)(&args, body.as_ref());
        self.calls.lock().unwrap().push((args, body));
        Box::pin(async move { out })
    }
}

fn ok(value: Value) -> GhOutput {
    GhOutput {
        code: Some(0),
        stdout: value.to_string(),
        stderr: String::new(),
    }
}

fn failed(stderr: &str) -> GhOutput {
    GhOutput {
        code: Some(1),
        stdout: String::new(),
        stderr: stderr.into(),
    }
}

/// The repository as GitHub answers it.
fn repo_answer(private: bool) -> GhOutput {
    ok(json!({"full_name": REPO, "private": private}))
}

/// A GitHub that keeps issues: numbers from 1, comments from 100.
fn github(private: bool) -> Arc<FakeGh> {
    let next = Mutex::new((0u64, 100u64));
    FakeGh::new(move |args, body| {
        let (method, path) = (args[4].as_str(), args[5].as_str());
        let mut next = next.lock().unwrap();
        match (method, path) {
            ("GET", "repos/owner/project") => repo_answer(private),
            ("GET", p) if p.contains("/labels?") => ok(json!([{"name": "doing"}])),
            ("GET", p) if p.contains("/issues/comments?") => ok(json!([])),
            ("POST", "repos/owner/project/labels") => ok(json!(body)),
            ("POST", "repos/owner/project/issues") => {
                next.0 += 1;
                ok(
                    json!({"number": next.0, "html_url": format!("https://github.com/{REPO}/issues/{}", next.0)}),
                )
            }
            ("POST", p) if p.ends_with("/comments") => {
                next.1 += 1;
                ok(json!({"id": next.1}))
            }
            ("PATCH", _) => ok(json!({})),
            _ => failed("gh: Not Found (HTTP 404)"),
        }
    })
}

struct NoDeps;
impl WorkDeps for NoDeps {}

struct Kit {
    service: WorkService,
    mirror: GitHubMirror,
    gh: Arc<FakeGh>,
    _dir: tempfile::TempDir,
}

/// 2026-11-20T10:00:00Z.
const EPOCH: i64 = 1_763_632_800_000;

fn kit(gh: Arc<FakeGh>, delay: Duration) -> Kit {
    let dir = roamgate_base::stale_temp::tempdir_until_thread_exit();
    let context = DataContext::new(dir.path(), Platform::current(), None);
    let store = WorkStore::open(
        dir.path(),
        StoreWrites::Disk {
            context: context.clone(),
            can_write: None,
        },
        Arc::new(NoHistory),
        Arc::new(|| "2026-11-20T10:00:00.000Z".into()),
    )
    .unwrap();
    let service = WorkService::new(
        store,
        Arc::new(NoDeps),
        Arc::new(TokioClock::starting_at(EPOCH)),
    );
    let mirror = GitHubMirror::with_timing(
        service.clone(),
        dir.path().to_path_buf(),
        context,
        gh.clone(),
        delay,
        Duration::ZERO,
    );
    Kit {
        service,
        mirror,
        gh,
        _dir: dir,
    }
}

fn p(value: Value) -> Params {
    value.as_object().cloned().unwrap()
}

async fn project(kit: &Kit, name: &str) -> WorkProject {
    kit.service
        .project_set(
            &p(json!({"name": name, "roots": ["/var/home/me/devel/gstreamer/2.0"]})),
            &WorkMeta::user(),
        )
        .await
        .unwrap()
}

async fn add(kit: &Kit, project: &str, title: &str, extra: Value) -> WorkItem {
    let mut params = p(json!({"project": project, "title": title}));
    params.extend(extra.as_object().cloned().unwrap_or_default());
    kit.service.add(&params, &WorkMeta::user()).await.unwrap()
}

fn turn_on(kit: &Kit, project: &str) {
    kit.mirror
        .set(&p(
            json!({"project": project, "repo": REPO, "enabled": true}),
        ))
        .unwrap();
}

#[test]
fn a_repository_is_owner_and_name() {
    assert_eq!(Repo::parse(" owner/project ").unwrap().as_str(), REPO);
    for bad in [
        "gstreamer2",
        "owner/",
        "/gstreamer2",
        "owner/project/issues",
        "owner/..",
        "-x/y",
        "a b/c",
        "https://github.com/owner/project",
    ] {
        assert!(Repo::parse(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_path_off_the_repository_set_is_refused_before_gh_runs() {
    let gh = github(true);
    let repo = Repo::parse(REPO).unwrap();
    let client = Gh::new(gh.as_ref(), &repo, Duration::ZERO);
    for path in [
        "repos/owner/other/issues",
        "repos/owner/project-public/issues",
        "repos/owner/project/../other/issues",
        "repos/owner/project//issues",
        "repos/owner/project/issues?x=/repos/other",
        "user/repos",
        "graphql",
        "repos/owner/project/issues --hostname evil",
    ] {
        assert!(
            matches!(client.guard(path), Err(GhError::Refused(_))),
            "{path}"
        );
        let refused = client.write("POST", path, &json!({"body": "x"})).await;
        assert!(matches!(refused, Err(GhError::Refused(_))), "{path}");
        assert!(matches!(client.read(path).await, Err(GhError::Refused(_))));
    }
    assert!(gh.calls().is_empty(), "gh never ran: {:?}", gh.lines());
    assert!(client.guard("repos/owner/project").is_ok());
    assert!(
        client
            .guard("repos/owner/project/issues/3/comments")
            .is_ok()
    );
    assert!(
        client
            .guard("repos/owner/project/issues/comments?since=2026-12-10T10:00:00Z&page=2")
            .is_ok()
    );
    // github.com named, the body on stdin.
    assert_eq!(
        client.args("POST", "repos/owner/project/issues", true),
        [
            "api",
            "--hostname",
            "github.com",
            "--method",
            "POST",
            "repos/owner/project/issues",
            "--input",
            "-"
        ]
    );
}

#[tokio::test]
async fn every_write_is_preceded_by_the_private_check() {
    let gh = github(true);
    let repo = Repo::parse(REPO).unwrap();
    let client = Gh::new(gh.as_ref(), &repo, Duration::ZERO);
    client
        .write("POST", "repos/owner/project/issues", &json!({"title": "x"}))
        .await
        .unwrap();
    assert_eq!(
        gh.lines(),
        ["GET repos/owner/project", "POST repos/owner/project/issues"]
    );
    // Another repository's name in GitHub's answer is not this one.
    let other = FakeGh::new(|_, _| ok(json!({"full_name": "someone/else", "private": true})));
    let client = Gh::new(other.as_ref(), &repo, Duration::ZERO);
    assert!(matches!(
        client
            .write("POST", "repos/owner/project/issues", &json!({}))
            .await,
        Err(GhError::NotPrivate(_))
    ));
    assert_eq!(other.writes(), Vec::<String>::new());
}

#[tokio::test]
async fn the_settings_are_off_by_default_and_the_user_s_alone() {
    let kit = kit(github(true), Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    assert_eq!(kit.mirror.get(&gst2.id).unwrap(), ProjectMirror::default());
    // An agent's call is refused, whatever it asks.
    let refused = kit
        .mirror
        .set(&p(
            json!({"project": "gst2", "repo": "someone/public", "by": "agent"}),
        ))
        .unwrap_err();
    assert!(refused.message.contains("the user's"));
    assert!(kit.mirror.get("gst2").unwrap().repo.is_none());
    let refused = kit
        .mirror
        .set(&p(json!({"project": "gst2", "enabled": true})))
        .unwrap_err();
    assert!(refused.message.contains("repository"));
    assert!(
        kit.mirror
            .set(&p(json!({"project": "gst2", "repo": "not a repo"})))
            .is_err()
    );
    let refused = kit.mirror.sync(&gst2).await.unwrap_err();
    assert!(refused.message.contains("off for gst2"));
    assert!(kit.gh.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn done_items_kept_for_reference_become_closed_issues() {
    let kit = kit(github(true), Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    let rfc = add(
        &kit,
        "gst2",
        "RFC-0012: the executor",
        json!({"tags": ["rfc", "reference"], "state": "done"}),
    )
    .await;
    add(&kit, "gst2", "Old work", json!({"state": "done"})).await;
    turn_on(&kit, "gst2");
    let report = kit.mirror.sync(&gst2).await.unwrap();
    assert_eq!(report.created, 1);
    let mirror = kit.mirror.get("gst2").unwrap();
    assert_eq!(mirror.issues.len(), 1);
    assert!(mirror.issues[&rfc.id].closed);
    let calls = kit.gh.calls();
    // Its labels made, the issue posted, then closed as completed.
    let labels: Vec<Value> = calls
        .iter()
        .filter(|(args, _)| args[4] == "POST" && args[5].ends_with("/labels"))
        .map(|(_, body)| body.as_ref().unwrap()["name"].clone())
        .collect();
    assert_eq!(labels, [json!("reference"), json!("rfc")]);
    let close = calls
        .iter()
        .find(|(args, _)| args[4] == "PATCH")
        .cloned()
        .unwrap();
    assert_eq!(close.0[5], "repos/owner/project/issues/1");
    assert_eq!(close.1.as_ref().unwrap()["state"], "closed");
    assert_eq!(close.1.as_ref().unwrap()["state_reason"], "completed");
    // Synced again: nothing more written.
    let before = kit.gh.calls().len();
    assert_eq!(
        kit.mirror.sync(&gst2).await.unwrap(),
        MirrorReport::default()
    );
    assert!(
        kit.gh.calls()[before..]
            .iter()
            .all(|(args, _)| args[4] == "GET")
    );
}

#[tokio::test(start_paused = true)]
async fn retries_a_reference_close_without_creating_a_second_issue() {
    let close_attempts = Mutex::new(0);
    let gh = FakeGh::new(move |args, _| match (args[4].as_str(), args[5].as_str()) {
        ("GET", "repos/owner/project") => repo_answer(true),
        ("GET", _) => ok(json!([])),
        ("POST", "repos/owner/project/labels") => ok(json!({})),
        ("POST", "repos/owner/project/issues") => ok(json!({"number": 12})),
        ("PATCH", "repos/owner/project/issues/12") => {
            let mut attempts = close_attempts.lock().unwrap();
            *attempts += 1;
            if *attempts == 1 {
                failed("gh: Bad Gateway (HTTP 502)")
            } else {
                ok(json!({}))
            }
        }
        _ => failed("gh: unexpected request"),
    });
    let kit = kit(gh, Duration::from_secs(60));
    let project = project(&kit, "gst2").await;
    let item = add(
        &kit,
        "gst2",
        "RFC",
        json!({"tags": ["reference"], "state": "done"}),
    )
    .await;
    turn_on(&kit, "gst2");
    assert!(kit.mirror.sync(&project).await.is_err());
    let open = kit.mirror.get("gst2").unwrap();
    assert_eq!(open.issues[&item.id].number, 12);
    assert!(!open.issues[&item.id].closed);

    let report = kit.mirror.sync(&project).await.unwrap();
    assert_eq!(report.created, 0);
    assert_eq!(report.updated, 1);
    assert!(kit.mirror.get("gst2").unwrap().issues[&item.id].closed);
    assert_eq!(
        kit.gh
            .writes()
            .iter()
            .filter(|call| *call == "POST repos/owner/project/issues")
            .count(),
        1,
    );
}

#[tokio::test(start_paused = true)]
async fn items_become_issues_labelled_closed_when_done_and_written_again_when_changed() {
    let kit = kit(github(true), Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    let video = add(
        &kit,
        "gst2",
        "Video elements, asked by desktop/w32:p1",
        json!({"tags": ["video"], "state": "doing"}),
    )
    .await;
    let rfc = add(
        &kit,
        "gst2",
        "RFC-0054: a demuxer",
        json!({"tags": ["rfc", "rfc-0054"], "state": "you", "ask": "Which codec first?", "answers": ["H.264", "AV1"],
               "links": [{"kind": "item", "id": video.id}, {"kind": "file", "path": "/var/home/me/devel/gstreamer/2.0/rfcs/0054.md"}]}),
    )
    .await;
    // Done before the mirror started: never posted.
    add(&kit, "gst2", "Old work", json!({"state": "done"})).await;
    turn_on(&kit, "gst2");
    let report = kit.mirror.sync(&gst2).await.unwrap();
    assert_eq!(report.created, 2);
    let mirror = kit.mirror.get("gst2").unwrap();
    assert_eq!(mirror.issues[&video.id].number, 1);
    assert_eq!(mirror.issues[&rfc.id].number, 2);
    assert_eq!(
        mirror.issues[&rfc.id].url,
        "https://github.com/owner/project/issues/2"
    );
    assert!(mirror.last_sync_at.is_some());
    // The missing labels made, the one there not.
    let made: Vec<Value> = kit
        .gh
        .calls()
        .into_iter()
        .filter(|(args, _)| args[4] == "POST" && args[5].ends_with("/labels"))
        .map(|(_, body)| body.unwrap()["name"].clone())
        .collect();
    assert_eq!(
        made,
        [
            json!("for-you"),
            json!("rfc"),
            json!("rfc-0054"),
            json!("video")
        ]
    );
    let issues: Vec<Value> = kit
        .gh
        .calls()
        .into_iter()
        .filter(|(args, _)| args[5].ends_with("/issues"))
        .map(|(_, body)| body.unwrap())
        .collect();
    assert_eq!(
        issues[0]["title"],
        "Video elements, asked by an agent session"
    );
    assert_eq!(issues[0]["labels"], json!(["doing", "video"]));
    let body = issues[1]["body"].as_str().unwrap();
    assert!(body.starts_with(MIRROR_HEADER), "{body}");
    assert!(body.contains("**Waiting on the owner:** Which codec first?"));
    assert!(body.contains("**Answers:** H.264 · AV1"));
    // The first item's issue was made before: it is named.
    assert!(body.contains("- Needs #1"), "{body}");
    assert!(body.contains("rfcs/0054.md"), "{body}");
    assert!(!body.contains("/var/home"), "{body}");

    // Nothing changed: nothing written (the check only)... but the second
    // issue's link to the first is there now: written once more.
    kit.mirror.sync(&gst2).await.unwrap();
    let before = kit.gh.calls().len();
    let report = kit.mirror.sync(&gst2).await.unwrap();
    assert_eq!(report, MirrorReport::default());
    assert_eq!(
        kit.gh.lines()[before..],
        [
            "GET repos/owner/project",
            "GET repos/owner/project/issues/comments?sort=updated&direction=asc&per_page=100&page=1"
        ]
    );

    // Done: closed, its state label gone; reopened: open again.
    kit.service
        .done(&p(json!({"item": video.id})), &WorkMeta::user())
        .unwrap();
    let before = kit.gh.calls().len();
    assert_eq!(kit.mirror.sync(&gst2).await.unwrap().updated, 1);
    let patch = kit.gh.calls()[before..]
        .iter()
        .find(|(args, _)| args[4] == "PATCH")
        .cloned()
        .unwrap();
    assert_eq!(patch.0[5], "repos/owner/project/issues/1");
    assert_eq!(patch.1.as_ref().unwrap()["state"], "closed");
    assert_eq!(patch.1.as_ref().unwrap()["labels"], json!(["video"]));
    kit.service
        .reopen(&p(json!({"item": video.id})), &WorkMeta::user())
        .await
        .unwrap();
    let before = kit.gh.calls().len();
    kit.mirror.sync(&gst2).await.unwrap();
    let patch = kit.gh.calls()[before..]
        .iter()
        .find(|(args, _)| args[4] == "PATCH")
        .cloned()
        .unwrap();
    assert_eq!(patch.1.as_ref().unwrap()["state"], "open");
}

#[tokio::test(start_paused = true)]
async fn a_public_repository_stops_the_mirror_writes_nothing_and_asks_the_user() {
    let kit = kit(github(false), Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    add(&kit, "gst2", "Video elements", json!({})).await;
    turn_on(&kit, "gst2");
    let error = kit.mirror.sync(&gst2).await.unwrap_err();
    assert!(error.message.contains("not private"), "{}", error.message);
    assert_eq!(kit.gh.lines(), ["GET repos/owner/project"]);
    let mirror = kit.mirror.get("gst2").unwrap();
    assert!(!mirror.enabled);
    assert!(mirror.stopped_at.is_some());
    assert!(mirror.error.unwrap().contains("wrote nothing"));
    // A For you item asks the user, on the Roamgate project's board.
    let asked: Vec<WorkItem> = kit.service.read(|store| {
        store
            .items()
            .iter()
            .filter(|item| item.source.as_deref() == Some("github-mirror:gst2"))
            .cloned()
            .collect()
    });
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].state, "you");
    assert_eq!(asked[0].project, "roamgate");
    assert!(asked[0].ask.as_deref().unwrap().contains("not private"));
    // Off now: the next run refuses before gh.
    assert!(kit.mirror.sync(&gst2).await.is_err());
    assert_eq!(kit.gh.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_check_that_fails_stops_it_too_and_a_repository_going_public_mid_run_stops_the_writes() {
    let down = FakeGh::new(|_, _| failed("error connecting to api.github.com"));
    let kit = kit(down, Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    add(&kit, "gst2", "Video elements", json!({})).await;
    turn_on(&kit, "gst2");
    let error = kit.mirror.sync(&gst2).await.unwrap_err();
    assert!(
        error.message.contains("could not check"),
        "{}",
        error.message
    );
    assert!(!kit.mirror.get("gst2").unwrap().enabled);
    assert!(kit.gh.writes().is_empty());

    // Private for the run's first check, public at the write's.
    let checks = Mutex::new(0);
    let flips = FakeGh::new(move |args, _| match (args[4].as_str(), args[5].as_str()) {
        ("GET", "repos/owner/project") => {
            let mut checks = checks.lock().unwrap();
            *checks += 1;
            repo_answer(*checks == 1)
        }
        ("GET", _) => ok(json!([])),
        _ => ok(json!({"number": 1, "id": 1})),
    });
    let kit = self::kit(flips, Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    add(&kit, "gst2", "Video elements", json!({})).await;
    turn_on(&kit, "gst2");
    assert!(kit.mirror.sync(&gst2).await.is_err());
    assert!(kit.gh.writes().is_empty(), "{:?}", kit.gh.lines());
    assert!(!kit.mirror.get("gst2").unwrap().enabled);
}

#[tokio::test(start_paused = true)]
async fn the_rate_limit_pauses_the_runs_without_stopping_the_mirror() {
    let limited = FakeGh::new(|args, _| match args[4].as_str() {
        "GET" => repo_answer(true),
        _ => failed("gh: You have exceeded a secondary rate limit (HTTP 403)"),
    });
    let kit = kit(limited, Duration::from_secs(60));
    let gst2 = project(&kit, "gst2").await;
    add(&kit, "gst2", "Video elements", json!({})).await;
    turn_on(&kit, "gst2");
    let error = kit.mirror.sync(&gst2).await.unwrap_err();
    assert!(error.message.contains("rate limit"));
    let mirror = kit.mirror.get("gst2").unwrap();
    assert!(mirror.enabled);
    assert!(mirror.retry_after.is_some());
    let calls = kit.gh.calls().len();
    let error = kit.mirror.sync(&gst2).await.unwrap_err();
    assert!(
        error.message.contains("next run is after"),
        "{}",
        error.message
    );
    assert_eq!(kit.gh.calls().len(), calls);
}

#[tokio::test(start_paused = true)]
async fn changes_close_together_make_one_run_a_minute_after_the_first() {
    let kit = kit(github(true), Duration::from_secs(60));
    project(&kit, "gst2").await;
    let other = project(&kit, "other").await;
    let item = add(&kit, "gst2", "Video elements", json!({})).await;
    let elsewhere = add(&kit, "other", "Not mirrored", json!({})).await;
    // Turning it on schedules a run; the changes after join it.
    turn_on(&kit, "gst2");
    kit.mirror.changed(Some(&item.id));
    tokio::time::sleep(Duration::from_secs(30)).await;
    kit.mirror.changed(Some(&item.id));
    kit.mirror.changed(None);
    // Another project's item: not mirrored, no run.
    kit.mirror.changed(Some(&elsewhere.id));
    assert!(kit.gh.calls().is_empty());
    tokio::time::sleep(Duration::from_secs(31)).await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    // One run: one read of the new comments, its last step; one issue.
    let lines = kit.gh.lines();
    let count = |prefix: &str| lines.iter().filter(|line| line.starts_with(prefix)).count();
    assert_eq!(
        count("GET repos/owner/project/issues/comments?"),
        1,
        "{lines:?}"
    );
    assert_eq!(count("POST repos/owner/project/issues"), 1);
    assert_eq!(kit.mirror.get("gst2").unwrap().issues.len(), 1);
    assert!(kit.mirror.get(&other.id).unwrap().issues.is_empty());
}

fn comment(id: &str, author: &str, body: &str) -> ReviewComment {
    ReviewComment {
        id: id.into(),
        author: author.into(),
        body: body.into(),
        created_at: "2026-12-10T10:00:00.000Z".into(),
        updated_at: "2026-12-10T10:00:00.000Z".into(),
        ask: None,
        answers: None,
    }
}

fn cleaner() -> Cleaner {
    Cleaner::new(&["/var/home/me/devel/gstreamer/2.0"])
}

#[test]
fn a_question_thread_quotes_its_part_signs_the_agent_and_once_resolved_gives_the_answer() {
    let mut first = comment(
        "c1",
        "Claude",
        "Which codec first? See /var/home/me/devel/gstreamer/2.0/rfcs/0054.md, asked by desktop/w32:p1 ![shot](</var/home/me/.config/roamgate/a.png>)",
    );
    first.ask = Some("Which codec first?".into());
    first.answers = Some(vec!["H.264".into(), "AV1".into()]);
    let mut thread = ReviewThread {
        id: "1a2b3c4d5e6f7a8b".into(),
        anchor: json!({"work": {"item": "i1"}, "message": {"thread": "d", "comment": "c0", "quote": "D1. First codec."}}),
        comments: vec![first],
        ..ReviewThread::default()
    };
    let body = opener_body(&thread, &cleaner());
    assert!(body.starts_with("**Question** `thread-1a2b3c4d`"), "{body}");
    assert!(body.contains("> D1. First codec."));
    assert!(
        body.contains("(agent) Which codec first? See rfcs/0054.md"),
        "{body}"
    );
    assert!(body.contains(SESSION_PLACEHOLDER));
    assert!(body.contains(SCREENSHOT_PLACEHOLDER));
    assert!(!body.contains("/var/home") && !body.contains("w32:p1"));
    assert!(body.contains("**Options:** H.264 · AV1"));
    assert!(body.contains("write `thread-1a2b3c4d`"));
    thread.comments.push(comment("c2", "you", "H.264"));
    thread.comments.push(comment("c3", "Claude", "Recorded."));
    thread.resolved = true;
    let body = opener_body(&thread, &cleaner());
    assert!(body.contains("(resolved)"));
    assert!(
        body.contains("**Resolved.** The answer:\n\n> H.264"),
        "{body}"
    );
    assert!(!body.contains("To answer on GitHub"));
    // A later answer, its own comment: the user's plain, an agent's marked.
    assert_eq!(
        reply_body(&thread.id, &thread.comments[2], Some("octo"), &cleaner()),
        "*Re `thread-1a2b3c4d`, to octo:*\n\n(agent) Recorded.\n"
    );
    assert_eq!(signed("you", "Yes"), "Yes");
    assert_eq!(signed("Codex", "Yes"), "(agent) Yes");
    // A comment names or quotes its thread.
    assert_eq!(
        tags_in("> **Question** `thread-1a2b3c4d`\n> ...\n\nAV1 please, see thread-00ff00ff"),
        ["thread-1a2b3c4d", "thread-00ff00ff"]
    );
    assert_eq!(thread_tag("1a2b3c4d5e6f7a8b"), "thread-1a2b3c4d");
}

#[test]
fn an_issue_leaves_out_what_only_means_something_in_roamgate() {
    let item = WorkItem {
        id: "i1".into(),
        project: "gst2".into(),
        title: "Fix ~/notes/x.md, task toolu_01ABCdefGHIjkl".into(),
        state: "verify".into(),
        tags: vec!["video".into(), "ws:gst2-video".into()],
        owner: Some(crate::model::WorkOwner {
            session: "desktop/w32:p1".into(),
            task: None,
        }),
        source: None,
        links: vec![
            WorkLink::Review {
                id: "805f8cf104281a74".into(),
                thread: None,
            },
            WorkLink::Chat {
                session: "desktop/w32:p1".into(),
                chat: None,
                entry: None,
            },
            WorkLink::Pr {
                url: "https://gitlab.freedesktop.org/x/y/-/merge_requests/3".into(),
            },
            WorkLink::Item { id: "i9".into() },
            WorkLink::Part { id: "i8".into() },
        ],
        created_at: "2026-12-10T10:00:00.000Z".into(),
        updated_at: "2026-12-10T10:00:00.000Z".into(),
        done_at: None,
        by: crate::model::By::Agent,
        review: None,
        needs_triage: false,
        ask: Some("Try it with token ghp_abcdefghijklmnopqrstuvwxyz0123456789".into()),
        answers: None,
        questions: None,
        rank: None,
    };
    let draft = issue_of(
        &item,
        Some("The plan, in /var/home/me/devel/gstreamer/2.0/gst2-video.md"),
        &HashMap::new(),
        &cleaner(),
    );
    assert_eq!(draft.title, "Fix x.md, task (id)");
    assert_eq!(labels_of(&item), ["verify", "video"]);
    assert!(!draft.closed);
    let body = &draft.body;
    assert!(body.contains("The plan, in gst2-video.md"), "{body}");
    assert!(!body.contains("ghp_"), "{body}");
    assert!(
        !body.contains("805f8cf1") && !body.contains("w32:p1"),
        "{body}"
    );
    assert!(body.contains("- https://gitlab.freedesktop.org/x/y/-/merge_requests/3"));
    assert!(body.contains("- Needs an item not mirrored"));
    assert!(body.contains("- Part of an item not mirrored"));
    let numbered = issue_of(
        &item,
        None,
        &HashMap::from([("i9".to_owned(), 4), ("i8".to_owned(), 2)]),
        &cleaner(),
    );
    assert!(numbered.body.contains("- Needs #4"), "{}", numbered.body);
    assert!(numbered.body.contains("- Part of #2"), "{}", numbered.body);
}
