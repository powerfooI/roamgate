//! Sharing a project's board read-only on the user's `share` site
//! (docs/ARCHITECTURE.md, "Sharing a board"): per-project settings in
//! `<work>/share.json`, the board rendered to static pages in
//! `<work>/share/<project>/` ([`render`], every text through
//! [`clean`]), published with `share publish <folder> --name <page>
//! --no-comments ...` (`ROAMGATE_SHARE_COMMAND` names another program),
//! and published again, debounced, after a change of one of the project's
//! items once it was published by hand. Everything reads the board through
//! the [`WorkService`].

pub mod clean;
pub mod render;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use roamgate_base::json_store::{AtomicJsonStore, JsonFormat, Versioned};
use roamgate_base::paths::DataContext;

use crate::model::WorkProject;
use crate::service::WorkService;
use crate::shared::work_project_family;
use crate::store::{Params, WorkError, WorkResult};

use self::clean::Cleaner;
use self::render::{ShareBoard, ShareItem, render_board};

/// How long after an item's change its board is published again.
pub const SHARE_REPUBLISH_DELAY: Duration = Duration::from_secs(60);
/// How long `share` may take.
const SHARE_TIMEOUT: Duration = Duration::from_secs(180);

static PAGE_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9](?:[a-z0-9-]{0,38}[a-z0-9])?$").unwrap());
static PASSWORD_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$").unwrap());
static EXPIRES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:never|[1-9][0-9]{0,3}d|[0-9]{4}-[0-9]{2}-[0-9]{2})$").unwrap()
});
static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());
static PASSPHRASE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*passphrase \(([^)]*)\): (.+?)\s*$").unwrap());

/// How readers get in: the page's own passphrase, or a named password
/// several pages share (`share password new NAME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShareAccess {
    #[default]
    Passphrase,
    Password,
}

/// What `share` was last told of a page's access and expiry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShareApplied {
    pub access: ShareAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub expires: String,
}

/// A project's share: its settings, then what the last publish did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectShare {
    pub enabled: bool,
    /// The page's name on the share site (its link once published).
    pub name: String,
    pub access: ShareAccess,
    /// The named password, for `password` access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// `30d`, `2027-03-01` or `never`.
    pub expires: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<ShareApplied>,
}

impl ProjectShare {
    fn new(project: &str) -> Self {
        Self {
            enabled: false,
            name: page_name_of(project),
            access: ShareAccess::Passphrase,
            password: None,
            expires: "90d".into(),
            url: None,
            published_at: None,
            error: None,
            applied: None,
        }
    }
}

/// A page name from a project's id: lowercase letters, digits and `-`.
pub fn page_name_of(project: &str) -> String {
    let mut name = String::new();
    for character in project.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            name.push(character);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
    }
    let name: String = name.trim_matches('-').chars().take(30).collect();
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "board".into()
    } else {
        format!("{name}-board")
    }
}

/// `<work>/share.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareFile {
    pub version: u64,
    #[serde(default)]
    pub projects: BTreeMap<String, ProjectShare>,
}

impl Versioned for ShareFile {
    const VERSION: u64 = 1;
}

/// The arguments of `share publish` for a share: the page's access and
/// expiry the first time, then only what changed since `share` was last
/// told (a new `--password-new` would make a new passphrase).
pub fn publish_args(folder: &Path, share: &ProjectShare) -> Vec<String> {
    let mut args = vec![
        "publish".to_owned(),
        folder.to_string_lossy().into_owned(),
        "--name".to_owned(),
        share.name.clone(),
        "--no-comments".to_owned(),
    ];
    let applied = share.applied.as_ref();
    let access_changed = applied
        .is_none_or(|applied| applied.access != share.access || applied.password != share.password);
    if access_changed {
        match share.access {
            ShareAccess::Passphrase => {
                if applied.is_none_or(|applied| applied.access != ShareAccess::Passphrase) {
                    args.push("--password-new".into());
                }
            }
            ShareAccess::Password => {
                args.push("--password".into());
                args.push(share.password.clone().unwrap_or_default());
            }
        }
    }
    if applied.is_none_or(|applied| applied.expires != share.expires) {
        args.push("--expires".into());
        args.push(share.expires.clone());
    }
    args
}

/// What `share publish` printed: the page's link, and a passphrase made
/// now (shown once, never kept).
pub fn parse_publish_output(output: &str) -> (Option<String>, Option<String>) {
    let url = URL
        .find(output)
        .map(|found| found.as_str().trim_end_matches(['.', ',', ')']).to_owned());
    let passphrase = PASSPHRASE.captures(output).map(|found| found[2].to_owned());
    (url, passphrase)
}

/// `output` without the passphrase line, as it is answered and logged.
fn without_passphrase(output: &str) -> String {
    PASSPHRASE
        .replace_all(output, "  passphrase ($1): (shown once, answered apart)")
        .into_owned()
}

/// Runs the `share` command.
pub trait ShareRunner: Send + Sync {
    /// Its exit code (None when it could not run) and its output.
    fn run(&self, args: Vec<String>) -> crate::service::BoxFuture<'_, (Option<i32>, String)>;
    /// Whether the command is there.
    fn available(&self) -> bool;
}

/// `share` (or `ROAMGATE_SHARE_COMMAND`) as a process.
pub struct ProcessShare {
    pub program: String,
}

impl ProcessShare {
    pub fn from_env(env: &dyn roamgate_base::env::Env) -> Self {
        Self {
            program: roamgate_base::env::roamgate_env(env, "SHARE_COMMAND")
                .filter(|program| !program.is_empty())
                .unwrap_or_else(|| "share".into()),
        }
    }

    fn resolved(&self) -> Option<PathBuf> {
        let program = Path::new(&self.program);
        if program.components().count() > 1 {
            return program.is_file().then(|| program.to_path_buf());
        }
        let path = std::env::var_os("PATH")?;
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        // A service's PATH may lack the user's own bin folder.
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(&home).join(".local/bin"));
            dirs.push(PathBuf::from(home).join(".cargo/bin"));
        }
        dirs.into_iter()
            .map(|dir| dir.join(&self.program))
            .find(|candidate| candidate.is_file())
    }
}

impl ShareRunner for ProcessShare {
    fn run(&self, args: Vec<String>) -> crate::service::BoxFuture<'_, (Option<i32>, String)> {
        Box::pin(async move {
            let Some(program) = self.resolved() else {
                return (None, format!("{} is not installed here", self.program));
            };
            let mut command = tokio::process::Command::new(program);
            command
                .args(&args)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            match tokio::time::timeout(SHARE_TIMEOUT, command.output()).await {
                Err(_) => (None, "share took too long".into()),
                Ok(Err(error)) => (None, error.to_string()),
                Ok(Ok(output)) => {
                    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
                    let error = String::from_utf8_lossy(&output.stderr);
                    if !error.trim().is_empty() {
                        if !text.is_empty() && !text.ends_with('\n') {
                            text.push('\n');
                        }
                        text.push_str(&error);
                    }
                    (output.status.code(), text)
                }
            }
        })
    }

    fn available(&self) -> bool {
        self.resolved().is_some()
    }
}

/// What a publish answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub share: ProjectShare,
    pub output: String,
    pub passphrase: Option<String>,
}

struct ShareInner {
    service: WorkService,
    /// `<work>`: share.json and share/ are in it.
    dir: PathBuf,
    context: DataContext,
    runner: Arc<dyn ShareRunner>,
    delay: Duration,
    /// One publish at a time.
    publishing: tokio::sync::Mutex<()>,
    file: Mutex<()>,
    /// Projects waiting for their republish.
    pending: Mutex<HashSet<String>>,
}

/// The board's sharing.
#[derive(Clone)]
pub struct WorkShare {
    inner: Arc<ShareInner>,
}

fn str_param<'a>(params: &'a Params, key: &str) -> Option<&'a str> {
    params.get(key).and_then(Value::as_str)
}

impl WorkShare {
    pub fn new(
        service: WorkService,
        dir: PathBuf,
        context: DataContext,
        runner: Arc<dyn ShareRunner>,
    ) -> Self {
        Self::with_delay(service, dir, context, runner, SHARE_REPUBLISH_DELAY)
    }

    pub fn with_delay(
        service: WorkService,
        dir: PathBuf,
        context: DataContext,
        runner: Arc<dyn ShareRunner>,
        delay: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(ShareInner {
                service,
                dir,
                context,
                runner,
                delay,
                publishing: tokio::sync::Mutex::new(()),
                file: Mutex::new(()),
                pending: Mutex::default(),
            }),
        }
    }

    fn store(&self) -> AtomicJsonStore<ShareFile> {
        AtomicJsonStore::new(
            self.inner.context.clone(),
            self.inner.dir.join("share.json"),
            JsonFormat::Pretty,
        )
    }

    fn load(&self) -> WorkResult<ShareFile> {
        Ok(self
            .store()
            .load()
            .map_err(|error| WorkError::other(error.to_string()))?
            .unwrap_or(ShareFile {
                version: ShareFile::VERSION,
                projects: BTreeMap::new(),
            }))
    }

    /// Changes a project's share under the file's lock.
    fn edit<T>(
        &self,
        project: &str,
        change: impl FnOnce(&mut ProjectShare) -> WorkResult<T>,
    ) -> WorkResult<(ProjectShare, T)> {
        let _lock = self.inner.file.lock().expect("share.json");
        let mut file = self.load()?;
        file.version = ShareFile::VERSION;
        let share = file
            .projects
            .entry(project.to_owned())
            .or_insert_with(|| ProjectShare::new(project));
        let out = change(share)?;
        let share = share.clone();
        self.store()
            .save(&file)
            .map_err(|error| WorkError::other(error.to_string()))?;
        Ok((share, out))
    }

    /// A project's share as it is set, or its defaults.
    pub fn get(&self, project: &str) -> WorkResult<ProjectShare> {
        Ok(self
            .load()?
            .projects
            .get(project)
            .cloned()
            .unwrap_or_else(|| ProjectShare::new(project)))
    }

    /// The folder a project's pages are written to.
    pub fn folder(&self, project: &str) -> PathBuf {
        self.inner
            .dir
            .join("share")
            .join(project.replace(['/', '\\', '.'], "_"))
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

    /// Changes a project's settings.
    pub fn set(&self, params: &Params) -> WorkResult<ProjectShare> {
        let project = self.project(str_param(params, "project"))?;
        let (share, ()) = self.edit(&project.id, |share| {
            if let Some(enabled) = params.get("enabled") {
                share.enabled = enabled
                    .as_bool()
                    .ok_or_else(|| WorkError::invalid("enabled is true or false"))?;
            }
            if let Some(name) = str_param(params, "name") {
                let name = name.trim().to_lowercase();
                if !PAGE_NAME.is_match(&name) {
                    return Err(WorkError::invalid(
                        "name: 1 to 40 lowercase letters, digits and -",
                    ));
                }
                if share.url.is_some() && name != share.name {
                    // Another name is another page: the old one stays as it is.
                    share.url = None;
                    share.applied = None;
                    share.published_at = None;
                }
                share.name = name;
            }
            if let Some(access) = params.get("access") {
                share.access = serde_json::from_value(access.clone())
                    .map_err(|_| WorkError::invalid("access is passphrase or password"))?;
            }
            if params.contains_key("password") {
                share.password = match params.get("password") {
                    Some(Value::String(name)) if !name.trim().is_empty() => {
                        let name = name.trim();
                        if !PASSWORD_NAME.is_match(name) {
                            return Err(WorkError::invalid(
                                "password: a named password (letters, digits, ., _ and -)",
                            ));
                        }
                        Some(name.to_owned())
                    }
                    Some(Value::String(_)) | Some(Value::Null) => None,
                    _ => return Err(WorkError::invalid("password is a name")),
                };
            }
            if let Some(expires) = str_param(params, "expires") {
                let expires = expires.trim();
                if !EXPIRES.is_match(expires) {
                    return Err(WorkError::invalid(
                        "expires: a number of days (30d), a date (2027-03-01) or never",
                    ));
                }
                share.expires = expires.to_owned();
            }
            if share.access == ShareAccess::Password && share.password.is_none() {
                return Err(WorkError::invalid(
                    "password access needs the password's name (share password new NAME)",
                ));
            }
            Ok(())
        })?;
        Ok(share)
    }

    /// The board's items and their threads, for the pages.
    async fn board(&self, project: &WorkProject) -> WorkResult<ShareBoard> {
        let service = &self.inner.service;
        let mut params = Params::new();
        params.insert("project".into(), json!(project.id));
        let items = service.list(&params, None).await?;
        // Each item's threads are a call to the review service: a few at
        // a time, in the items' order.
        let shared: Vec<ShareItem> = futures_util::stream::iter(items)
            .map(|item| async move {
                let threads = match item.review.as_deref() {
                    Some(_) => service
                        .threads(&item.id, false)
                        .await?
                        .map(|snapshot| snapshot.threads)
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
                Ok::<_, WorkError>(ShareItem { item, threads })
            })
            .buffered(8)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<WorkResult<_>>()?;
        Ok(ShareBoard {
            project: project.clone(),
            items: shared,
            generated_at: service.now_iso(),
        })
    }

    /// The roots a shared text's paths are made relative to: the project's
    /// and its subprojects'.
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

    /// Writes a project's pages to its folder (replacing what was there);
    /// the folder and how many items.
    pub async fn render(&self, project: &WorkProject) -> WorkResult<(PathBuf, usize)> {
        let board = self.board(project).await?;
        let files = render_board(&board, &self.cleaner(project));
        let folder = self.folder(&project.id);
        let count = board.items.len();
        let written = folder.clone();
        tokio::task::spawn_blocking(move || write_folder(&written, &files))
            .await
            .map_err(|error| WorkError::other(error.to_string()))?
            .map_err(|error| WorkError::other(format!("cannot write the pages: {error}")))?;
        Ok((folder, count))
    }

    /// Renders and publishes a project's board now.
    pub async fn publish(&self, project: &WorkProject) -> WorkResult<Published> {
        let _one = self.inner.publishing.lock().await;
        let share = self.get(&project.id)?;
        if !share.enabled {
            return Err(WorkError::invalid(format!(
                "sharing is off for {}: turn it on in its settings first",
                project.name
            )));
        }
        if share.access == ShareAccess::Password && share.password.is_none() {
            return Err(WorkError::invalid(
                "password access needs the password's name",
            ));
        }
        if !self.inner.runner.available() {
            return Err(WorkError::other(
                "the share command is not installed on this machine",
            ));
        }
        let (folder, _) = self.render(project).await?;
        let args = publish_args(&folder, &share);
        let (code, output) = self.inner.runner.run(args).await;
        let (url, passphrase) = parse_publish_output(&output);
        let shown = without_passphrase(&output);
        let now = self.inner.service.now_iso();
        let (share, ()) = self.edit(&project.id, |current| {
            if code == Some(0) {
                current.url = url.clone().or(current.url.take());
                current.published_at = Some(now.clone());
                current.error = None;
                current.applied = Some(ShareApplied {
                    access: share.access,
                    password: share.password.clone(),
                    expires: share.expires.clone(),
                });
            } else {
                let last = shown
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("share failed");
                current.error = Some(crate::text::slice_utf16(last.trim(), 300).to_owned());
            }
            Ok(())
        })?;
        if code != Some(0) {
            return Err(WorkError::other(
                share.error.clone().unwrap_or_else(|| "share failed".into()),
            ));
        }
        Ok(Published {
            share,
            output: shown,
            passphrase,
        })
    }

    /// An item changed (or its review): its project's board is published
    /// again a while later, if it is shared and was published once.
    pub fn changed(&self, item: Option<&str>) {
        let projects: Vec<String> = {
            let Ok(file) = self.load() else { return };
            let live: Vec<&String> = file
                .projects
                .iter()
                .filter(|(_, share)| share.enabled && share.url.is_some())
                .map(|(id, _)| id)
                .collect();
            if live.is_empty() {
                return;
            }
            let item_project = item.and_then(|id| {
                self.inner
                    .service
                    .read(|store| store.item(id).map(|item| item.project.clone()))
            });
            self.inner.service.read(|store| {
                live.into_iter()
                    .filter(|shared| match &item_project {
                        Some(project) => {
                            work_project_family(store.projects(), shared).contains(project)
                        }
                        // A project or an item removed: every shared board.
                        None => true,
                    })
                    .cloned()
                    .collect()
            })
        };
        for project in projects {
            if !self.inner.pending.lock().unwrap().insert(project.clone()) {
                continue;
            }
            let share = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(share.inner.delay).await;
                share.inner.pending.lock().unwrap().remove(&project);
                let Some(found) = share
                    .inner
                    .service
                    .read(|store| store.project(&project).cloned())
                else {
                    return;
                };
                if let Err(error) = share.publish(&found).await {
                    tracing::warn!(project, error = %error.message, "the shared board was not published again");
                }
            });
        }
    }

    /// Whether the share command is installed here.
    pub fn available(&self) -> bool {
        self.inner.runner.available()
    }

    fn answer(&self, project: &str, share: &ProjectShare) -> Value {
        let mut out = serde_json::to_value(share).expect("JSON");
        out["project"] = json!(project);
        out["folder"] = json!(self.folder(project).to_string_lossy());
        json!({"share": out, "available": self.available()})
    }

    /// `bridge.work.share.*`.
    pub async fn rpc(&self, method: &str, params: &Params) -> WorkResult<Value> {
        match method {
            "bridge.work.share.get" => {
                let project = self.project(str_param(params, "project"))?;
                Ok(self.answer(&project.id, &self.get(&project.id)?))
            }
            "bridge.work.share.set" => {
                let share = self.set(params)?;
                let project = self.project(str_param(params, "project"))?;
                Ok(self.answer(&project.id, &share))
            }
            "bridge.work.share.render" => {
                let project = self.project(str_param(params, "project"))?;
                let (folder, items) = self.render(&project).await?;
                Ok(json!({"folder": folder.to_string_lossy(), "items": items}))
            }
            "bridge.work.share.publish" => {
                let project = self.project(str_param(params, "project"))?;
                let published = self.publish(&project).await?;
                let mut out = self.answer(&project.id, &published.share);
                out["output"] = json!(published.output);
                if let Some(passphrase) = published.passphrase {
                    out["passphrase"] = json!(passphrase);
                }
                Ok(out)
            }
            other => Err(WorkError::not_found(format!(
                "unknown method {}",
                crate::text::slice_utf16(other, 60)
            ))),
        }
    }
}

/// Writes `files` into `folder` whole: a new folder beside it, then
/// swapped in, so a publish never reads a half-written board.
fn write_folder(folder: &Path, files: &BTreeMap<String, String>) -> std::io::Result<()> {
    let parent = folder.parent().unwrap_or(folder);
    std::fs::create_dir_all(parent)?;
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "board".into());
    let fresh = parent.join(format!("{name}.new"));
    let old = parent.join(format!("{name}.old"));
    let _ = std::fs::remove_dir_all(&fresh);
    let _ = std::fs::remove_dir_all(&old);
    for (path, text) in files {
        let target = fresh.join(path);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(target, text)?;
    }
    if folder.exists() {
        std::fs::rename(folder, &old)?;
    }
    std::fs::rename(&fresh, folder)?;
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(test)]
mod tests;
