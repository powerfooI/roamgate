//! Mirroring a project's board to GitHub issues in a private repository
//! (docs/ARCHITECTURE.md, "Mirroring a board to GitHub issues"). The board
//! stays the source: each item is an issue ([`render`]), its question
//! threads issue comments, and collaborators' comments on GitHub come back
//! as threads on the item, signed `github:<login>`, which reach its owner
//! as the user's do; the owner's answers go back as comments.
//!
//! Safety, before anything else:
//! - the repository is the one the user set in the project's settings
//!   (`<work>/mirror.json`, written only by `bridge.work.mirror.set` from
//!   the user's page, never by an agent's tool); every `gh api` path is
//!   checked against it before `gh` runs ([`gh::Gh::guard`]);
//! - before every run and before every write, `gh api repos/<repo>` must
//!   say it exists and is private; otherwise the mirror stops (turned off,
//!   nothing written) and a For you item asks the user;
//! - what is posted goes through the board's redaction (crate::redact): no session
//!   addresses, agent or task ids, local paths, screenshots or secrets.
//!
//! Runs: by hand (`bridge.work.mirror.sync`), a minute after one of the
//! project's items or threads changes, and every few minutes for new
//! comments, while the mirror is on.

pub mod gh;
pub mod render;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use roamgate_base::json_store::{AtomicJsonStore, JsonFormat, Versioned};
use roamgate_base::paths::DataContext;

use crate::model::{ReviewThread, WorkItem, WorkProject, is_mirrored_person};
use crate::redact::Cleaner;
use crate::service::{WorkMeta, WorkService};
use crate::shared::{work_description_thread, work_project_family};
use crate::store::{Params, WorkError, WorkResult};

use self::gh::{Gh, GhError, GhRunner, Repo};
use self::render::{
    hash, incoming_text, issue_of, label_color, opener_body, reply_body, tags_in, thread_tag,
};

/// How long after a change of an item its project is mirrored again.
pub const MIRROR_SYNC_DELAY: Duration = Duration::from_secs(60);
/// How often a mirrored project's new GitHub comments are read.
pub const MIRROR_POLL: Duration = Duration::from_secs(180);
/// How long a run waits after GitHub's rate limit.
const RATE_LIMIT_WAIT: Duration = Duration::from_secs(10 * 60);
/// A done item kept for reference (tagged `reference`, as the RFCs a
/// project keeps): mirrored as a closed issue even when it was done before
/// the mirror started.
fn is_reference(item: &WorkItem) -> bool {
    item.tags.iter().any(|tag| tag == "reference")
}

/// The source of the For you item a stopped mirror raises.
pub const MIRROR_SOURCE: &str = "github-mirror";
/// The pages of new comments one run reads at most.
const COMMENT_PAGES: usize = 10;

/// An item's issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MirroredIssue {
    pub number: u64,
    pub url: String,
    /// What it was last written with ([`render::IssueDraft::hash`]).
    pub hash: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// A thread on GitHub: its question's comment (one the mirror posted) and
/// the comments of it already there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MirroredThread {
    pub item: String,
    /// The GitHub comment that holds the question, the mirror's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// The thread began with this collaborator's GitHub comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Its Roamgate comments already on GitHub (posted, or come from it).
    #[serde(default)]
    pub synced: BTreeSet<String>,
}

/// A collaborator's GitHub comment, brought in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IncomingComment {
    pub item: String,
    pub thread: String,
    pub comment: String,
    pub author: String,
    pub hash: String,
}

/// A project's mirror: the user's settings, then what the runs did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMirror {
    pub enabled: bool,
    /// `owner/name`: the only repository this project's mirror writes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// When the safety check stopped it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<String>,
    /// No run before then (GitHub's rate limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<String>,
    /// The newest GitHub comment read (its `updated_at`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default)]
    pub issues: BTreeMap<String, MirroredIssue>,
    #[serde(default)]
    pub threads: BTreeMap<String, MirroredThread>,
    /// The GitHub comments the mirror wrote: never brought back.
    #[serde(default)]
    pub posted: BTreeSet<u64>,
    /// The collaborators' comments brought in, by GitHub id.
    #[serde(default)]
    pub incoming: BTreeMap<String, IncomingComment>,
    /// The repository's labels known to be there.
    #[serde(default)]
    pub labels: BTreeSet<String>,
}

impl ProjectMirror {
    /// What a run's state of another repository was: dropped with it.
    fn forget_runs(&mut self) {
        let keep = ProjectMirror {
            enabled: self.enabled,
            repo: self.repo.clone(),
            ..ProjectMirror::default()
        };
        *self = keep;
    }
}

/// `<work>/mirror.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorFile {
    pub version: u64,
    #[serde(default)]
    pub projects: BTreeMap<String, ProjectMirror>,
}

impl Versioned for MirrorFile {
    const VERSION: u64 = 1;
}

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorReport {
    pub created: usize,
    pub updated: usize,
    pub comments: usize,
    pub incoming: usize,
    pub labels: usize,
}

struct MirrorInner {
    service: WorkService,
    dir: PathBuf,
    context: DataContext,
    runner: Arc<dyn GhRunner>,
    delay: Duration,
    pace: Duration,
    /// One run at a time.
    syncing: tokio::sync::Mutex<()>,
    file: Mutex<()>,
    /// Projects waiting for their run.
    pending: Mutex<HashSet<String>>,
    polling: AtomicBool,
    /// Its board is no longer served here: no more runs.
    stopped: AtomicBool,
}

/// The board's GitHub mirror.
#[derive(Clone)]
pub struct GitHubMirror {
    inner: Arc<MirrorInner>,
}

fn str_param<'a>(params: &'a Params, key: &str) -> Option<&'a str> {
    params.get(key).and_then(Value::as_str)
}

/// Why a run stopped short.
enum RunError {
    /// The mirror stopped: turned off, nothing more written, the user asked.
    Stopped(String),
    RateLimited(String),
    Work(WorkError),
    Failed(String),
}

impl From<GhError> for RunError {
    fn from(error: GhError) -> Self {
        match error {
            GhError::RateLimited(message) => Self::RateLimited(message),
            GhError::Failed(message) => Self::Failed(message),
            stop => Self::Stopped(stop.message().to_owned()),
        }
    }
}

impl From<WorkError> for RunError {
    fn from(error: WorkError) -> Self {
        Self::Work(error)
    }
}

/// An item and its threads, as a run reads them.
struct Mirrored {
    item: WorkItem,
    threads: Vec<ReviewThread>,
    session: Option<String>,
}

/// `now` (ISO 8601) and `wait` later, as the board writes its times.
fn later(now: &str, wait: Duration) -> String {
    now.parse::<jiff::Timestamp>()
        .ok()
        .and_then(|at| {
            at.checked_add(jiff::SignedDuration::try_from(wait).ok()?)
                .ok()
        })
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_else(|| now.to_owned())
}

/// The `number` of an issue's API URL (`.../issues/12`).
fn issue_number(url: &str) -> Option<u64> {
    url.rsplit('/').next()?.parse().ok()
}

impl GitHubMirror {
    pub fn new(
        service: WorkService,
        dir: PathBuf,
        context: DataContext,
        runner: Arc<dyn GhRunner>,
    ) -> Self {
        Self::with_timing(
            service,
            dir,
            context,
            runner,
            MIRROR_SYNC_DELAY,
            gh::WRITE_PACE,
        )
    }

    pub fn with_timing(
        service: WorkService,
        dir: PathBuf,
        context: DataContext,
        runner: Arc<dyn GhRunner>,
        delay: Duration,
        pace: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(MirrorInner {
                service,
                dir,
                context,
                runner,
                delay,
                pace,
                syncing: tokio::sync::Mutex::new(()),
                file: Mutex::new(()),
                pending: Mutex::default(),
                polling: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
            }),
        }
    }

    fn store(&self) -> AtomicJsonStore<MirrorFile> {
        AtomicJsonStore::new(
            self.inner.context.clone(),
            self.inner.dir.join("mirror.json"),
            JsonFormat::Pretty,
        )
    }

    fn load(&self) -> WorkResult<MirrorFile> {
        Ok(self
            .store()
            .load()
            .map_err(|error| WorkError::other(error.to_string()))?
            .unwrap_or(MirrorFile {
                version: MirrorFile::VERSION,
                projects: BTreeMap::new(),
            }))
    }

    /// Changes a project's mirror under the file's lock.
    fn edit<T>(
        &self,
        project: &str,
        change: impl FnOnce(&mut ProjectMirror) -> WorkResult<T>,
    ) -> WorkResult<(ProjectMirror, T)> {
        let _lock = self.inner.file.lock().expect("mirror.json");
        let mut file = self.load()?;
        file.version = MirrorFile::VERSION;
        let mirror = file.projects.entry(project.to_owned()).or_default();
        let out = change(mirror)?;
        let mirror = mirror.clone();
        self.store()
            .save(&file)
            .map_err(|error| WorkError::other(error.to_string()))?;
        Ok((mirror, out))
    }

    /// A project's mirror, or its defaults (off).
    pub fn get(&self, project: &str) -> WorkResult<ProjectMirror> {
        Ok(self
            .load()?
            .projects
            .get(project)
            .cloned()
            .unwrap_or_default())
    }

    fn project(&self, reference: Option<&str>) -> WorkResult<WorkProject> {
        let id = reference
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| WorkError::invalid("project is required"))?;
        self.inner
            .service
            .read(|store| store.project(id).cloned())
            .ok_or_else(|| WorkError::not_found(format!("no project {id}")))
    }

    /// Changes a project's settings: only from the user's page.
    pub fn set(&self, params: &Params) -> WorkResult<ProjectMirror> {
        if params.get("by").and_then(Value::as_str) == Some("agent") {
            return Err(WorkError::invalid(
                "the GitHub mirror's settings are the user's: they change them in the project's settings",
            ));
        }
        let project = self.project(str_param(params, "project"))?;
        let (mirror, enabled) = self.edit(&project.id, |mirror| {
            if params.contains_key("repo") {
                let repo = match params.get("repo") {
                    Some(Value::String(name)) if !name.trim().is_empty() => Some(
                        Repo::parse(name)
                            .map_err(WorkError::invalid)?
                            .as_str()
                            .to_owned(),
                    ),
                    Some(Value::String(_)) | Some(Value::Null) => None,
                    _ => return Err(WorkError::invalid("repo is owner/name")),
                };
                if repo != mirror.repo {
                    // Another repository: what was mirrored is the old one's.
                    mirror.repo = repo;
                    mirror.forget_runs();
                }
            }
            if let Some(enabled) = params.get("enabled") {
                let enabled = enabled
                    .as_bool()
                    .ok_or_else(|| WorkError::invalid("enabled is true or false"))?;
                if enabled && mirror.repo.is_none() {
                    return Err(WorkError::invalid(
                        "set the private repository (owner/name) first",
                    ));
                }
                if enabled && !mirror.enabled {
                    mirror.error = None;
                    mirror.stopped_at = None;
                    mirror.retry_after = None;
                }
                mirror.enabled = enabled;
            }
            Ok(mirror.enabled)
        })?;
        if enabled {
            self.schedule(project.id.clone());
        }
        Ok(mirror)
    }

    /// The items of the project (and its subprojects), with their threads.
    async fn board(&self, project: &WorkProject) -> WorkResult<Vec<Mirrored>> {
        let service = &self.inner.service;
        let mut params = Params::new();
        params.insert("project".into(), json!(project.id));
        let items = service.list(&params, None).await?;
        futures_util::stream::iter(items)
            .filter(|item| {
                let ours = item
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with(MIRROR_SOURCE));
                std::future::ready(!ours)
            })
            .map(|item| async move {
                let snapshot = match item.review.as_deref() {
                    Some(_) => service.threads(&item.id, false).await?,
                    None => None,
                };
                let (threads, session) = match snapshot {
                    Some(snapshot) => (snapshot.threads, Some(snapshot.session.id)),
                    None => (Vec::new(), None),
                };
                Ok::<_, WorkError>(Mirrored {
                    item,
                    threads,
                    session,
                })
            })
            .buffered(8)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect()
    }

    /// The roots a posted text's paths are made relative to.
    fn cleaner(&self, project: &WorkProject) -> Cleaner {
        let roots: Vec<String> = self.inner.service.read(|store| {
            let family = work_project_family(store.projects(), &project.id);
            store
                .projects()
                .iter()
                .filter(|each| family.contains(&each.id))
                .flat_map(|each| each.roots.iter().map(|root| root.path.clone()))
                .collect()
        });
        Cleaner::new(&roots)
    }

    /// Whether the mirror is still on, for the same repository: checked
    /// before each write (the user may turn it off during a run).
    fn still_on(&self, project: &str, repo: &Repo) -> Result<(), RunError> {
        let mirror = self.get(project)?;
        if mirror.enabled && mirror.repo.as_deref() == Some(repo.as_str()) {
            Ok(())
        } else {
            Err(RunError::Failed("the mirror was turned off".into()))
        }
    }

    /// Mirrors a project now; what the run did.
    pub async fn sync(&self, project: &WorkProject) -> WorkResult<MirrorReport> {
        let _one = self.inner.syncing.lock().await;
        let mirror = self.get(&project.id)?;
        if !mirror.enabled {
            return Err(WorkError::invalid(format!(
                "the GitHub mirror is off for {}: turn it on in its settings first",
                project.name
            )));
        }
        let now = self.inner.service.now_iso();
        if let Some(until) = mirror.retry_after.as_deref()
            && until > now.as_str()
        {
            return Err(WorkError::other(format!(
                "GitHub's rate limit: the next run is after {until}"
            )));
        }
        // The repository is the settings', checked: nothing else is named.
        let repo = match mirror.repo.as_deref().map(Repo::parse) {
            Some(Ok(repo)) => repo,
            Some(Err(error)) => {
                return Err(self.halt(project, "the repository set", &error).await);
            }
            None => {
                return Err(WorkError::invalid(
                    "no repository is set for the GitHub mirror",
                ));
            }
        };
        let gh = Gh::new(self.inner.runner.as_ref(), &repo, self.inner.pace);
        let mut report = MirrorReport::default();
        let outcome = self.run(project, &repo, &gh, &mut report).await;
        let now = self.inner.service.now_iso();
        match outcome {
            Ok(()) => {
                self.edit(&project.id, |mirror| {
                    mirror.last_sync_at = Some(now.clone());
                    mirror.error = None;
                    mirror.retry_after = None;
                    Ok(())
                })?;
                Ok(report)
            }
            Err(RunError::Stopped(reason)) => Err(self.halt(project, repo.as_str(), &reason).await),
            Err(RunError::RateLimited(message)) => {
                let until = later(&now, RATE_LIMIT_WAIT);
                self.edit(&project.id, |mirror| {
                    mirror.error = Some(message.clone());
                    mirror.retry_after = Some(until);
                    Ok(())
                })?;
                Err(WorkError::other(message))
            }
            Err(RunError::Failed(message)) => {
                let message = crate::text::slice_utf16(&message, 300).to_owned();
                self.edit(&project.id, |mirror| {
                    mirror.error = Some(message.clone());
                    Ok(())
                })?;
                Err(WorkError::other(message))
            }
            Err(RunError::Work(error)) => {
                self.edit(&project.id, |mirror| {
                    mirror.error = Some(error.message.clone());
                    Ok(())
                })?;
                Err(error)
            }
        }
    }

    /// The mirror stops: turned off with why, and a For you item asks the
    /// user. The error the run answers.
    async fn halt(&self, project: &WorkProject, repo: &str, reason: &str) -> WorkError {
        let now = self.inner.service.now_iso();
        let message = format!("the GitHub mirror stopped and wrote nothing: {reason}");
        let _ = self.edit(&project.id, |mirror| {
            mirror.enabled = false;
            mirror.error = Some(message.clone());
            mirror.stopped_at = Some(now.clone());
            Ok(())
        });
        tracing::warn!(
            project = project.id,
            repo,
            reason,
            "the GitHub mirror stopped"
        );
        // The item goes on the Roamgate project's board when there is one:
        // never on the board being mirrored.
        let home = self
            .inner
            .service
            .read(|store| store.project("roamgate").map(|found| found.id.clone()))
            .unwrap_or_else(|| project.id.clone());
        let mut params = Params::new();
        params.insert("project".into(), json!(home));
        params.insert(
            "title".into(),
            json!(format!("GitHub mirror of {} stopped", project.name)),
        );
        params.insert("state".into(), json!("you"));
        params.insert(
            "ask".into(),
            json!(crate::text::slice_utf16(
                &format!(
                    "The mirror to {repo} stopped and wrote nothing: {reason}. Check the repository, then turn the mirror back on in {}'s settings (Mirror to GitHub issues).",
                    project.name
                ),
                500
            )),
        );
        params.insert("tags".into(), json!(["github-mirror"]));
        params.insert(
            "source".into(),
            json!(format!("{MIRROR_SOURCE}:{}", project.id)),
        );
        if let Err(error) = self
            .inner
            .service
            .add_or_update(&params, &WorkMeta::agent("Roamgate", None))
            .await
        {
            tracing::warn!(error = %error.message, "the stopped mirror's item was not added");
        }
        WorkError::other(message)
    }

    /// Records the comments the mirror wrote (never brought back).
    fn posted(&self, project: &str, id: u64) -> WorkResult<()> {
        self.edit(project, |mirror| {
            mirror.posted.insert(id);
            Ok(())
        })
        .map(drop)
    }

    async fn run(
        &self,
        project: &WorkProject,
        repo: &Repo,
        gh: &Gh<'_>,
        report: &mut MirrorReport,
    ) -> Result<(), RunError> {
        // Before anything: the repository exists and is private.
        gh.check_private().await?;
        let board = self.board(project).await?;
        let cleaner = self.cleaner(project);
        let base = repo.api_path();

        // The labels every issue needs, made when missing.
        let mirror = self.get(&project.id)?;
        // Live items, done ones already mirrored, and done ones kept for
        // reference (tagged `reference`): those are made as closed issues.
        let live: Vec<&Mirrored> = board
            .iter()
            .filter(|each| {
                each.item.state != "done"
                    || mirror.issues.contains_key(&each.item.id)
                    || is_reference(&each.item)
            })
            .collect();
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        for each in &live {
            wanted.extend(render::labels_of(&each.item));
        }
        let mut missing: Vec<String> = wanted.difference(&mirror.labels).cloned().collect();
        if !missing.is_empty() {
            let mut there = BTreeSet::new();
            for page in 1..=10 {
                let found = gh
                    .read(&format!("{base}/labels?per_page=100&page={page}"))
                    .await?;
                let names: Vec<String> = found
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|label| label.get("name").and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect();
                let full = names.len() == 100;
                there.extend(names);
                if !full {
                    break;
                }
            }
            missing.retain(|label| !there.iter().any(|each| each.eq_ignore_ascii_case(label)));
            for label in &missing {
                self.still_on(&project.id, repo)?;
                match gh
                    .write(
                        "POST",
                        &format!("{base}/labels"),
                        &json!({"name": label, "color": label_color(label)}),
                    )
                    .await
                {
                    Ok(_) => report.labels += 1,
                    // Made meanwhile: it is there.
                    Err(GhError::Failed(message))
                        if message.contains("already_exists") || message.contains("HTTP 422") => {}
                    Err(error) => return Err(error.into()),
                }
                there.insert(label.clone());
            }
            self.edit(&project.id, |mirror| {
                mirror.labels.extend(there);
                Ok(())
            })?;
        }

        // The issues: made for live items, written again when changed.
        for each in &live {
            let item = &each.item;
            let mirror = self.get(&project.id)?;
            let numbers: HashMap<String, u64> = mirror
                .issues
                .iter()
                .map(|(id, issue)| (id.clone(), issue.number))
                .collect();
            let description = work_description_thread(&each.threads, &item.created_at)
                .and_then(|thread| thread.comments.first())
                .map(|comment| comment.body.as_str());
            let draft = issue_of(item, description, &numbers, &cleaner);
            let digest = draft.hash();
            match mirror.issues.get(&item.id) {
                None => {
                    self.still_on(&project.id, repo)?;
                    let made = gh
                        .write("POST", &format!("{base}/issues"), &draft.json(false))
                        .await?;
                    let number = made.get("number").and_then(Value::as_u64).ok_or_else(|| {
                        RunError::Failed("GitHub answered an issue without its number".into())
                    })?;
                    let url = made
                        .get("html_url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    // Save the remote identity before the second network request.
                    // A failed close can then retry against this issue, not create another.
                    self.edit(&project.id, |mirror| {
                        mirror.issues.insert(
                            item.id.clone(),
                            MirroredIssue {
                                number,
                                url,
                                hash: digest.clone(),
                                closed: false,
                            },
                        );
                        Ok(())
                    })?;
                    report.created += 1;
                    if draft.closed {
                        self.still_on(&project.id, repo)?;
                        gh.write(
                            "PATCH",
                            &format!("{base}/issues/{number}"),
                            &json!({"state": "closed", "state_reason": "completed"}),
                        )
                        .await?;
                        self.edit(&project.id, |mirror| {
                            if let Some(issue) = mirror.issues.get_mut(&item.id) {
                                issue.closed = true;
                            }
                            Ok(())
                        })?;
                    }
                }
                Some(issue) if issue.hash != digest || issue.closed != draft.closed => {
                    self.still_on(&project.id, repo)?;
                    let number = issue.number;
                    let mut patch = draft.json(true);
                    if draft.closed && !issue.closed {
                        patch["state_reason"] = json!("completed");
                    }
                    gh.write("PATCH", &format!("{base}/issues/{number}"), &patch)
                        .await?;
                    self.edit(&project.id, |mirror| {
                        if let Some(issue) = mirror.issues.get_mut(&item.id) {
                            issue.hash = digest.clone();
                            issue.closed = draft.closed;
                        }
                        Ok(())
                    })?;
                    report.updated += 1;
                }
                Some(_) => {}
            }
        }
        // An item removed from the board: its issue is closed, once.
        let present: HashSet<&str> = board.iter().map(|each| each.item.id.as_str()).collect();
        let gone: Vec<(String, u64)> = self
            .get(&project.id)?
            .issues
            .iter()
            .filter(|(id, issue)| !present.contains(id.as_str()) && issue.hash != "removed")
            .map(|(id, issue)| (id.clone(), issue.number))
            .collect();
        for (id, number) in gone {
            self.still_on(&project.id, repo)?;
            gh.write(
                "PATCH",
                &format!("{base}/issues/{number}"),
                &json!({"state": "closed", "state_reason": "not_planned"}),
            )
            .await?;
            self.edit(&project.id, |mirror| {
                if let Some(issue) = mirror.issues.get_mut(&id) {
                    issue.hash = "removed".into();
                    issue.closed = true;
                }
                Ok(())
            })?;
            report.updated += 1;
        }

        // The threads: questions on the description's parts, and the
        // answers in threads that are on GitHub.
        for each in &live {
            self.push_threads(project, repo, gh, &cleaner, each, report)
                .await?;
        }

        // The collaborators' new comments.
        self.pull_comments(project, gh, &board, report).await?;
        Ok(())
    }

    async fn push_threads(
        &self,
        project: &WorkProject,
        repo: &Repo,
        gh: &Gh<'_>,
        cleaner: &Cleaner,
        each: &Mirrored,
        report: &mut MirrorReport,
    ) -> Result<(), RunError> {
        let base = repo.api_path();
        let item = &each.item;
        let Some(number) = self
            .get(&project.id)?
            .issues
            .get(&item.id)
            .map(|issue| issue.number)
        else {
            return Ok(());
        };
        let description = work_description_thread(&each.threads, &item.created_at)
            .and_then(|thread| thread.comments.first().map(|comment| comment.id.clone()));
        for thread in &each.threads {
            let on_part = description.as_deref().is_some_and(|comment| {
                thread.message("comment").and_then(Value::as_str) == Some(comment)
                    && thread.message("quote").and_then(Value::as_str).is_some()
            });
            let known = self.get(&project.id)?.threads.get(&thread.id).cloned();
            let mut known = match (known, on_part) {
                (Some(known), _) => known,
                (None, true) => {
                    // A question: its comment, with every answer already
                    // given in it when it is resolved.
                    self.still_on(&project.id, repo)?;
                    let body = opener_body(thread, cleaner);
                    let made = gh
                        .write(
                            "POST",
                            &format!("{base}/issues/{number}/comments"),
                            &json!({"body": body}),
                        )
                        .await?;
                    let id = made.get("id").and_then(Value::as_u64).ok_or_else(|| {
                        RunError::Failed("GitHub answered a comment without its id".into())
                    })?;
                    self.posted(&project.id, id)?;
                    let synced: BTreeSet<String> = if thread.resolved {
                        thread.comments.iter().map(|c| c.id.clone()).collect()
                    } else {
                        thread
                            .comments
                            .first()
                            .map(|c| c.id.clone())
                            .into_iter()
                            .collect()
                    };
                    let known = MirroredThread {
                        item: item.id.clone(),
                        comment: Some(id),
                        hash: Some(hash(&[&body])),
                        from: None,
                        synced,
                    };
                    self.edit(&project.id, |mirror| {
                        mirror.threads.insert(thread.id.clone(), known.clone());
                        Ok(())
                    })?;
                    report.comments += 1;
                    known
                }
                // Neither a question nor begun on GitHub: not mirrored.
                (None, false) => continue,
            };
            // The question's comment, rewritten when it changed (resolved).
            if on_part && let Some(id) = known.comment {
                let body = opener_body(thread, cleaner);
                let digest = hash(&[&body]);
                if known.hash.as_deref() != Some(digest.as_str()) {
                    self.still_on(&project.id, repo)?;
                    gh.write(
                        "PATCH",
                        &format!("{base}/issues/comments/{id}"),
                        &json!({"body": body}),
                    )
                    .await?;
                    known.hash = Some(digest);
                    self.edit(&project.id, |mirror| {
                        mirror.threads.insert(thread.id.clone(), known.clone());
                        Ok(())
                    })?;
                }
            }
            // Each answer not on GitHub yet, as a comment of its own.
            for comment in &thread.comments {
                if known.synced.contains(&comment.id) || is_mirrored_person(&comment.author) {
                    continue;
                }
                self.still_on(&project.id, repo)?;
                let body = reply_body(&thread.id, comment, known.from.as_deref(), cleaner);
                let made = gh
                    .write(
                        "POST",
                        &format!("{base}/issues/{number}/comments"),
                        &json!({"body": body}),
                    )
                    .await?;
                if let Some(id) = made.get("id").and_then(Value::as_u64) {
                    self.posted(&project.id, id)?;
                }
                known.synced.insert(comment.id.clone());
                self.edit(&project.id, |mirror| {
                    mirror.threads.insert(thread.id.clone(), known.clone());
                    Ok(())
                })?;
                report.comments += 1;
            }
        }
        Ok(())
    }

    /// The repository's comments since the last run: a collaborator's
    /// becomes a thread on its issue's item, or an answer in the thread it
    /// names or quotes.
    async fn pull_comments(
        &self,
        project: &WorkProject,
        gh: &Gh<'_>,
        board: &[Mirrored],
        report: &mut MirrorReport,
    ) -> Result<(), RunError> {
        let base = gh.repo.api_path();
        let mirror = self.get(&project.id)?;
        if mirror.issues.is_empty() {
            return Ok(());
        }
        let by_number: HashMap<u64, String> = mirror
            .issues
            .iter()
            .map(|(id, issue)| (issue.number, id.clone()))
            .collect();
        let since = mirror
            .since
            .as_deref()
            .map(|since| format!("&since={since}"))
            .unwrap_or_default();
        let mut comments: Vec<Value> = Vec::new();
        for page in 1..=COMMENT_PAGES {
            let found = gh
                .read(&format!(
                    "{base}/issues/comments?sort=updated&direction=asc&per_page=100&page={page}{since}"
                ))
                .await?;
            let list = found.as_array().cloned().unwrap_or_default();
            let full = list.len() == 100;
            comments.extend(list);
            if !full {
                break;
            }
        }
        let service = &self.inner.service;
        for found in comments {
            let Some(id) = found.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let updated = found
                .get("updated_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let mirror = self.get(&project.id)?;
            let note_since = |mirror: &mut ProjectMirror| {
                if !updated.is_empty() && mirror.since.as_deref() < Some(updated.as_str()) {
                    mirror.since = Some(updated.clone());
                }
            };
            let item = found
                .get("issue_url")
                .and_then(Value::as_str)
                .and_then(issue_number)
                .and_then(|number| by_number.get(&number))
                .cloned();
            let login = found
                .pointer("/user/login")
                .and_then(Value::as_str)
                .unwrap_or("");
            let author = format!("github:{login}");
            let item = item.filter(|item| board.iter().any(|each| &each.item.id == item));
            let (Some(item), false, true) = (
                item,
                mirror.posted.contains(&id),
                is_mirrored_person(&author),
            ) else {
                self.edit(&project.id, |mirror| {
                    note_since(mirror);
                    Ok(())
                })?;
                continue;
            };
            let text = incoming_text(
                found.get("body").and_then(Value::as_str).unwrap_or(""),
                found.get("html_url").and_then(Value::as_str),
            );
            if text.trim().is_empty() {
                continue;
            }
            let digest = hash(&[&text]);
            let session = board
                .iter()
                .find(|each| each.item.id == item)
                .and_then(|each| each.session.clone());
            match mirror.incoming.get(&id.to_string()) {
                // Edited on GitHub: the comment follows.
                Some(known) if known.hash != digest => {
                    if let Some(session) = session.as_deref() {
                        service
                            .reviews()?
                            .edit_comment(session, &known.comment, &known.author, &text)
                            .await?;
                    }
                    self.edit(&project.id, |mirror| {
                        if let Some(known) = mirror.incoming.get_mut(&id.to_string()) {
                            known.hash = digest.clone();
                        }
                        note_since(mirror);
                        Ok(())
                    })?;
                }
                Some(_) => {
                    self.edit(&project.id, |mirror| {
                        note_since(mirror);
                        Ok(())
                    })?;
                }
                None => {
                    // An answer in the thread it names or quotes, else a
                    // thread of its own.
                    let named = tags_in(&text);
                    let answered = named.iter().rev().find_map(|tag| {
                        mirror
                            .threads
                            .iter()
                            .find(|(thread, known)| {
                                known.item == item && &thread_tag(thread) == tag
                            })
                            .map(|(thread, _)| thread.clone())
                    });
                    let (thread, comment) = match (answered, session.as_deref()) {
                        (Some(thread), Some(session)) => {
                            let after = service
                                .reviews()?
                                .reply(session, &thread, &author, &text)
                                .await?;
                            let comment = after
                                .comments
                                .iter()
                                .rev()
                                .find(|comment| comment.author == author)
                                .map(|comment| comment.id.clone())
                                .unwrap_or_default();
                            (thread, comment)
                        }
                        _ => {
                            let mut params = Params::new();
                            params.insert("item".into(), json!(item));
                            params.insert("text".into(), json!(text));
                            let made = service.comment(&params, &author).await?;
                            let comment = made
                                .comments
                                .first()
                                .map(|comment| comment.id.clone())
                                .unwrap_or_default();
                            (made.id, comment)
                        }
                    };
                    self.edit(&project.id, |mirror| {
                        let known = mirror.threads.entry(thread.clone()).or_insert_with(|| {
                            MirroredThread {
                                item: item.clone(),
                                from: Some(login.to_owned()),
                                ..MirroredThread::default()
                            }
                        });
                        known.synced.insert(comment.clone());
                        mirror.incoming.insert(
                            id.to_string(),
                            IncomingComment {
                                item: item.clone(),
                                thread: thread.clone(),
                                comment: comment.clone(),
                                author: author.clone(),
                                hash: digest.clone(),
                            },
                        );
                        note_since(mirror);
                        Ok(())
                    })?;
                    report.incoming += 1;
                }
            }
        }
        Ok(())
    }

    /// A run a while later (debounced), for a project whose mirror is on.
    fn schedule(&self, project: String) {
        if !self.inner.pending.lock().unwrap().insert(project.clone()) {
            return;
        }
        let mirror = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(mirror.inner.delay).await;
            mirror.inner.pending.lock().unwrap().remove(&project);
            mirror.sync_quietly(&project).await;
        });
    }

    async fn sync_quietly(&self, project: &str) {
        if self.inner.stopped.load(Ordering::SeqCst) {
            return;
        }
        let Some(found) = self
            .inner
            .service
            .read(|store| store.project(project).cloned())
        else {
            return;
        };
        if !self.get(project).is_ok_and(|mirror| mirror.enabled) {
            return;
        }
        if let Err(error) = self.sync(&found).await {
            tracing::warn!(project, error = %error.message, "the GitHub mirror's run failed");
        }
    }

    /// The projects whose mirror is on.
    fn live(&self) -> Vec<String> {
        self.load()
            .map(|file| {
                file.projects
                    .into_iter()
                    .filter(|(_, mirror)| mirror.enabled)
                    .map(|(id, _)| id)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// An item changed (or its threads): its project is mirrored again a
    /// while later, when its mirror is on.
    pub fn changed(&self, item: Option<&str>) {
        let live = self.live();
        if live.is_empty() {
            return;
        }
        let item_project = item.and_then(|id| {
            self.inner
                .service
                .read(|store| store.item(id).map(|item| item.project.clone()))
        });
        let projects: Vec<String> = self.inner.service.read(|store| {
            live.into_iter()
                .filter(|mirrored| match &item_project {
                    Some(project) => {
                        work_project_family(store.projects(), mirrored).contains(project)
                    }
                    None => true,
                })
                .collect()
        });
        for project in projects {
            self.schedule(project);
        }
    }

    /// Reads the mirrored projects' new comments every `every`, once
    /// started.
    pub fn start_polling(&self, every: Duration) {
        if self.inner.stopped.load(Ordering::SeqCst)
            || self.inner.polling.swap(true, Ordering::SeqCst)
        {
            return;
        }
        let mirror = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if mirror.inner.stopped.load(Ordering::SeqCst) {
                    return;
                }
                for project in mirror.live() {
                    mirror.sync_quietly(&project).await;
                }
            }
        });
    }

    /// Its board is no longer served here: the poll ends, and no run
    /// waiting starts.
    pub fn stop(&self) {
        self.inner.stopped.store(true, Ordering::SeqCst);
    }

    fn answer(&self, project: &str, mirror: &ProjectMirror) -> Value {
        json!({"mirror": {
            "project": project,
            "enabled": mirror.enabled,
            "repo": mirror.repo,
            "lastSyncAt": mirror.last_sync_at,
            "error": mirror.error,
            "stoppedAt": mirror.stopped_at,
            "retryAfter": mirror.retry_after,
            "issues": mirror.issues.iter().map(|(id, issue)| {
                (id.clone(), json!({"number": issue.number, "url": issue.url}))
            }).collect::<serde_json::Map<String, Value>>(),
        }})
    }

    /// `bridge.work.mirror.*`.
    pub async fn rpc(&self, method: &str, params: &Params) -> WorkResult<Value> {
        match method {
            "bridge.work.mirror.get" => {
                let project = self.project(str_param(params, "project"))?;
                Ok(self.answer(&project.id, &self.get(&project.id)?))
            }
            "bridge.work.mirror.set" => {
                let mirror = self.set(params)?;
                let project = self.project(str_param(params, "project"))?;
                Ok(self.answer(&project.id, &mirror))
            }
            "bridge.work.mirror.sync" => {
                let project = self.project(str_param(params, "project"))?;
                let report = self.sync(&project).await?;
                let mut out = self.answer(&project.id, &self.get(&project.id)?);
                out["report"] = serde_json::to_value(report).expect("JSON");
                Ok(out)
            }
            other => Err(WorkError::not_found(format!(
                "unknown method {}",
                crate::text::slice_utf16(other, 60)
            ))),
        }
    }
}

#[cfg(test)]
mod tests;
