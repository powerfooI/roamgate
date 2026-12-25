//! Phone jobs (docs/ARCHITECTURE.md, Phone jobs): agents install, launch,
//! screenshot and read the logs of apps on the user's phone through the
//! Roamgate Android app, wherever the phone is. The app's notification
//! feed socket carries the jobs (its hello names the device and whether it
//! allows jobs; `phone_job` events out, `phone_status` and `phone_result`
//! in); the APK goes down and the screenshot or logs come up over HTTP
//! (`/api/phone/...`, behind the login like every route). Agents ask
//! through the agent socket (`phone_devices`, `phone_run`, `phone_job`):
//! a run waits for the phone's result while the phone is connected.
//!
//! The devices and jobs are `<data>/phone/state.json`, the APKs
//! `phone/apks/<sha256>.apk`, the results' files `phone/files/<job>.<ext>`;
//! a job not finished 30 minutes after it was made times out, and finished
//! jobs, their files and their APKs go after a day.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use roamgate_base::clock::SharedClock;
use roamgate_base::env::ProcessEnv;
use roamgate_base::json_store::{AtomicJsonStore, JsonFormat};
use roamgate_base::log::Logger;
use roamgate_base::paths::DataContext;
use roamgate_channel::family::FamilyContext;
use roamgate_channel::peer::{BodyReceiver, HttpRequest, HttpResponse};
use roamgate_channel::protocol::RpcError;
use roamgate_git::{GitContext, Invocation, shell_quote};
use roamgate_phone::apk::{MAX_APK_BYTES, valid_package};
use roamgate_phone::notes::{FIRST_INSTALL, clean_notes, commit_candidates, derived_notes};
use roamgate_phone::store::{
    Kind, Refusal, Status, parse_device, parse_since, valid_activity, valid_job_id,
};
use roamgate_phone::{Job, JobFile, State, read_apk};
use roamgate_workspace::file_download::FileDownloadOptions;
use roamgate_workspace::file_types::FileBody;
use roamgate_workspace::local_files::DownloadFailure;
use roamgate_workspace::remote_files::download_remote_file;
use serde_json::{Map, Value, json};
use tokio::sync::watch;

use super::feed::Feed;
use super::{fields, logger};

/// How often jobs are timed out and old ones forgotten.
const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// How long a run waits for the phone by default, and at most (under the
/// clients' 120 s).
const WAIT_INSTALL_S: u64 = 90;
const WAIT_OTHER_S: u64 = 45;
const MAX_WAIT_S: u64 = 100;
/// The largest screenshot and logs the phone may upload.
const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_LOG_BYTES: usize = 4 * 1024 * 1024;
/// The logs an agent reads in the answer: their end.
const LOG_TEXT_BYTES: usize = 16 * 1024;
/// An APK read from an SSH host: at most this large.
const MAX_REMOTE_APK_BYTES: u64 = 256 * 1024 * 1024;
const REMOTE_TIMEOUT: Duration = Duration::from_secs(120);
/// An APK no kept job needs is deleted once this old.
const APK_GRACE_MS: i64 = 60 * 60 * 1000;
const APK_CHUNK: usize = 256 * 1024;
/// How long one git command finding an install's commits may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(10);
/// The commits between two installs read at most (the rest counted no
/// further).
const MAX_LOG_COMMITS: usize = 1000;

fn status_error(message: impl Into<String>, status: u16) -> RpcError {
    let mut error = RpcError::new(message);
    error.data = Some(json!({"status": status}));
    error
}

fn bad(message: impl Into<String>) -> RpcError {
    status_error(message, 400)
}

fn text<'a>(form: &'a Value, key: &str) -> Option<&'a str> {
    form.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The phone jobs of this core.
pub(crate) struct Phone {
    clock: SharedClock,
    log: Logger,
    dir: PathBuf,
    context: DataContext,
    store: AtomicJsonStore<State>,
    state: Mutex<State>,
    /// The feed sockets that said hello with a device, and its id.
    sockets: Mutex<HashMap<u64, String>>,
    /// Bumped on every change: what waiting runs watch.
    changed: watch::Sender<u64>,
}

static PHONE: OnceLock<Arc<Phone>> = OnceLock::new();

/// The phone jobs, once the front family registered them.
pub(crate) fn current() -> Option<Arc<Phone>> {
    PHONE.get().cloned()
}

/// Makes the phone jobs (once): their state read, their sweep started.
pub(crate) fn register(cx: &FamilyContext) -> Arc<Phone> {
    PHONE
        .get_or_init(|| {
            let context = DataContext::from_env(&ProcessEnv);
            let dir = context.data_root().join("phone");
            let store =
                AtomicJsonStore::new(context.clone(), dir.join("state.json"), JsonFormat::Pretty);
            let log = logger(&cx.clock, "bridge.phone");
            let state = match store.load() {
                Ok(state) => state.unwrap_or_default(),
                Err(error) => {
                    log.warn(&format!("phone jobs: {error}; starting with none"), None);
                    State::default()
                }
            };
            let phone = Arc::new(Phone {
                clock: cx.clock.clone(),
                log,
                dir,
                context,
                store,
                state: Mutex::new(state),
                sockets: Mutex::default(),
                changed: watch::channel(0).0,
            });
            let sweeper = phone.clone();
            tokio::spawn(async move {
                loop {
                    sweeper.sweep();
                    sweeper.clock.sleep(SWEEP_EVERY).await;
                }
            });
            phone
        })
        .clone()
}

impl Phone {
    fn apk_path(&self, sha256: &str) -> PathBuf {
        self.dir.join("apks").join(format!("{sha256}.apk"))
    }

    fn file_path(&self, name: &str) -> PathBuf {
        self.dir.join("files").join(name)
    }

    fn online(&self, device: &str) -> bool {
        self.sockets.lock().unwrap().values().any(|id| id == device)
    }

    fn device_sockets(&self, device: &str) -> Vec<u64> {
        self.sockets
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, id)| *id == device)
            .map(|(socket, _)| *socket)
            .collect()
    }

    /// Saves the state and wakes the runs waiting.
    fn changed(&self, state: &State) {
        if let Err(error) = self.store.save(state) {
            self.log
                .warn(&format!("phone jobs not saved: {error}"), None);
        }
        self.changed.send_modify(|version| *version += 1);
    }

    /// Times out the jobs past their time (telling a connected phone),
    /// forgets old ones and deletes the files and APKs nothing needs.
    fn sweep(&self) {
        let now = self.clock.now();
        let (expired, files) = {
            let mut state = self.state.lock().unwrap();
            let expired: Vec<(String, String)> = state
                .expire(now)
                .into_iter()
                .filter_map(|id| state.job(&id).map(|job| (id, job.device.clone())))
                .collect();
            let files = state.prune(now);
            if !expired.is_empty() || !files.is_empty() {
                self.changed(&state);
            }
            (expired, files)
        };
        if let Some(feed) = super::feed::current() {
            for (job, device) in &expired {
                for socket in self.device_sockets(device) {
                    feed.send(
                        socket,
                        json!({"event": "phone_job_cancel", "job": job, "reason": "timed_out"})
                            .to_string(),
                    );
                }
            }
        }
        for (job, _) in &expired {
            self.log
                .info("phone job timed out", Some(&fields(json!({"job": job}))));
        }
        for name in files {
            let _ = std::fs::remove_file(self.file_path(&name));
        }
        let Ok(entries) = std::fs::read_dir(self.dir.join("apks")) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(sha) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".apk"))
                .map(str::to_owned)
            else {
                continue;
            };
            let old = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|since| (since.as_millis() as i64) + APK_GRACE_MS <= now);
            if old && !self.state.lock().unwrap().apk_in_use(&sha) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// Sends a job to every socket of its device, marking it sent.
    fn push(&self, feed: &Feed, job: &Job) {
        let sockets = self.device_sockets(&job.device);
        if sockets.is_empty() {
            return;
        }
        let text = job.event().to_string();
        for socket in sockets {
            feed.send(socket, text.clone());
        }
        let mut state = self.state.lock().unwrap();
        state.sent(&job.id, self.clock.now());
        self.changed(&state);
    }

    /// The app's hello named its device: it is remembered as it says, and
    /// sent what waits for it when it allows jobs.
    pub(crate) fn attach(&self, feed: &Feed, socket: u64, device: &Value) {
        let hello = match parse_device(device) {
            Ok(hello) => hello,
            Err(reason) => {
                self.log.info(
                    "phone device refused",
                    Some(&fields(json!({"reason": reason}))),
                );
                return;
            }
        };
        let now = self.clock.now();
        let (pending, refused) = {
            let mut state = self.state.lock().unwrap();
            let refused = state.hello(hello.clone(), now);
            self.changed(&state);
            let pending = if hello.jobs {
                state.pending(&hello.id, now)
            } else {
                Vec::new()
            };
            (pending, refused)
        };
        self.sockets
            .lock()
            .unwrap()
            .insert(socket, hello.id.clone());
        self.log.info(
            "phone device connected",
            Some(&fields(json!({
                "device": hello.id,
                "name": hello.name,
                "jobs": hello.jobs,
                "pending": pending.len(),
                "refused": refused.len(),
            }))),
        );
        for job in pending {
            self.push(feed, &job);
        }
    }

    /// A feed socket closed: its device is away unless another socket
    /// holds it.
    pub(crate) fn detach(&self, socket: u64) {
        if self.sockets.lock().unwrap().remove(&socket).is_some() {
            self.changed.send_modify(|version| *version += 1);
        }
    }

    /// A phone message of a feed socket (after its hello).
    pub(crate) fn message(&self, feed: &Feed, socket: u64, op: &str, message: &Map<String, Value>) {
        if op == "phone_device" {
            if let Some(device) = message.get("device") {
                self.attach(feed, socket, device);
            }
            return;
        }
        let Some(device) = self.sockets.lock().unwrap().get(&socket).cloned() else {
            return;
        };
        let job = message
            .get("job")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        let now = self.clock.now();
        let answered = {
            let mut state = self.state.lock().unwrap();
            let answered = match op {
                "phone_status" => state.stage(&device, &job, text("stage").unwrap_or(""), now),
                "phone_result" => state.result(
                    &device,
                    &job,
                    text("status").unwrap_or(""),
                    text("reason"),
                    now,
                ),
                _ => return,
            };
            if answered.is_ok() {
                self.changed(&state);
            }
            answered
        };
        let reply = |result: Value| {
            let mut out = json!({"event": op, "job": job});
            if let (Some(out), Some(result)) = (out.as_object_mut(), result.as_object()) {
                out.extend(result.clone());
            }
            feed.send(socket, out.to_string());
        };
        match (op, answered) {
            ("phone_result", Ok(())) => {
                reply(json!({"ok": true}));
                self.log.info(
                    "phone job finished",
                    Some(&fields(json!({
                        "job": job,
                        "device": device,
                        "status": text("status"),
                    }))),
                );
            }
            (_, Ok(())) => {}
            (_, Err(refusal)) => reply(json!({"error": refusal.name()})),
        }
    }

    // ---- HTTP ----

    /// `/api/phone/...`: the APK down, the result's file up.
    pub(crate) async fn http(
        &self,
        request: &HttpRequest,
        body: Option<BodyReceiver>,
    ) -> HttpResponse {
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        };
        // Only the app (or a page of this origin) asks: never another site.
        if header("sec-fetch-site") == Some("cross-site") || header("origin") == Some("null") {
            return plain(403, "forbidden");
        }
        let path = request.url.split(['?', '#']).next().unwrap_or("");
        let method = request.method.to_ascii_uppercase();
        if let Some(name) = path.strip_prefix("/api/phone/apk/") {
            // `<sha256>.apk`: the name a download keeps.
            let sha = name.strip_suffix(".apk").unwrap_or("");
            if method != "GET" && method != "HEAD" {
                return plain(405, "method not allowed");
            }
            return self.apk(sha, method == "HEAD").await;
        }
        if let Some(rest) = path.strip_prefix("/api/phone/jobs/")
            && let Some(job) = rest.strip_suffix("/file")
        {
            if method != "PUT" {
                return plain(405, "method not allowed");
            }
            return self
                .upload(
                    job,
                    header("content-type").unwrap_or(""),
                    header("x-roamgate-device").unwrap_or(""),
                    body,
                )
                .await;
        }
        plain(404, "not found")
    }

    async fn apk(&self, sha: &str, head: bool) -> HttpResponse {
        if sha.len() != 64 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return plain(404, "not found");
        }
        let path = self.apk_path(sha);
        let Ok(mut file) = tokio::fs::File::open(&path).await else {
            return plain(404, "not found");
        };
        let size = file.metadata().await.map(|meta| meta.len()).unwrap_or(0);
        let headers = vec![
            (
                "content-type".to_owned(),
                "application/vnd.android.package-archive".to_owned(),
            ),
            ("content-length".to_owned(), size.to_string()),
            ("cache-control".to_owned(), "no-store".to_owned()),
            ("x-content-type-options".to_owned(), "nosniff".to_owned()),
            ("x-roamgate-sha256".to_owned(), sha.to_owned()),
        ];
        if head {
            return HttpResponse {
                status: 200,
                headers,
                body: None,
            };
        }
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut buffer = vec![0u8; APK_CHUNK];
            loop {
                match file.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if tx.send(buffer[..read].to_vec()).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
        HttpResponse {
            status: 200,
            headers,
            body: Some(rx),
        }
    }

    async fn upload(
        &self,
        job: &str,
        content_type: &str,
        device: &str,
        body: Option<BodyReceiver>,
    ) -> HttpResponse {
        if !valid_job_id(job) {
            return plain(404, "no such job");
        }
        let kind = {
            let state = self.state.lock().unwrap();
            match state.job(job) {
                None => return plain(404, "no such job"),
                Some(found) if found.device != device => {
                    return plain(403, "this job is another device's");
                }
                Some(found) if found.status.finished() => {
                    return plain(409, "this job is finished");
                }
                Some(found) => found.kind,
            }
        };
        let content_type = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let (extension, limit) = match (kind, content_type.as_str()) {
            (Kind::Screenshot, "image/png") => ("png", MAX_IMAGE_BYTES),
            (Kind::Screenshot, "image/jpeg") => ("jpg", MAX_IMAGE_BYTES),
            (Kind::Logs, "text/plain") => ("txt", MAX_LOG_BYTES),
            (Kind::Screenshot, _) => return plain(415, "a screenshot is image/png or image/jpeg"),
            (Kind::Logs, _) => return plain(415, "logs are text/plain"),
            _ => return plain(409, "this job has no file"),
        };
        let mut bytes = Vec::new();
        if let Some(mut body) = body {
            while let Some(chunk) = body.chunk().await {
                if bytes.len() + chunk.len() > limit {
                    return plain(413, "too large");
                }
                bytes.extend_from_slice(&chunk);
            }
        }
        let valid = match extension {
            "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
            _ => std::str::from_utf8(&bytes).is_ok(),
        };
        if !valid {
            return plain(415, "the body is not what its content-type says");
        }
        let name = format!("{job}.{extension}");
        let path = self.file_path(&name);
        let _ = roamgate_base::private::create_private_dir(&self.dir.join("files"));
        if let Err(error) = self
            .context
            .replace_data_file_async(&path, bytes.clone(), 0o600)
            .await
        {
            self.log
                .warn(&format!("phone job file not saved: {error}"), None);
            return plain(500, "not saved");
        }
        let attached = {
            let mut state = self.state.lock().unwrap();
            let attached = state.attach_file(
                job,
                JobFile {
                    name: name.clone(),
                    content_type: content_type.clone(),
                    size: bytes.len() as u64,
                },
                self.clock.now(),
            );
            if attached.is_ok() {
                self.changed(&state);
            }
            attached
        };
        match attached {
            Ok(old) => {
                if let Some(old) = old.filter(|old| *old != name) {
                    let _ = std::fs::remove_file(self.file_path(&old));
                }
                HttpResponse::status(204)
            }
            Err(refusal) => {
                let _ = std::fs::remove_file(&path);
                match refusal {
                    Refusal::Unknown => plain(404, "no such job"),
                    _ => plain(409, "this job is finished"),
                }
            }
        }
    }

    // ---- the agent socket ----

    /// `phone_devices`, `phone_run` and `phone_job`: `{command, local,
    /// sshHost?, caller, address?, form}`; `git` reaches the asking pane's
    /// SSH host.
    pub(crate) async fn agent(
        &self,
        input: &Value,
        git: Option<GitContext>,
    ) -> Result<Value, RpcError> {
        let form = input.get("form").cloned().unwrap_or_else(|| json!({}));
        let place = Place {
            ssh: input
                .get("sshHost")
                .and_then(Value::as_str)
                .filter(|host| !host.is_empty())
                .map(str::to_owned)
                .zip(git),
        };
        match input.get("command").and_then(Value::as_str).unwrap_or("") {
            "phone_devices" => {
                let state = self.state.lock().unwrap();
                Ok(state.devices_view(|id| self.online(id)))
            }
            "phone_job" => {
                let id = {
                    let state = self.state.lock().unwrap();
                    state
                        .find_job(text(&form, "job").unwrap_or(""))
                        .map_err(|message| status_error(message, 404))?
                        .id
                        .clone()
                };
                let wait = wait_of(&form, MAX_WAIT_S)?;
                self.wait(&id, wait).await;
                self.answer(&id, &place).await
            }
            "phone_run" => self.run(input, &form, &place).await,
            other => Err(status_error(format!("unknown command {other}"), 404)),
        }
    }

    async fn run(&self, input: &Value, form: &Value, place: &Place) -> Result<Value, RpcError> {
        let kind = text(form, "kind")
            .and_then(Kind::parse)
            .ok_or_else(|| bad("kind is install, launch, screenshot or logs"))?;
        let now = self.clock.now();
        let device = {
            let state = self.state.lock().unwrap();
            state
                .pick_device(text(form, "device"), |id| self.online(id))
                .map_err(|message| status_error(message, 409))?
                .id
                .clone()
        };
        let caller = text(input, "caller").unwrap_or("An agent");
        let mut job = Job::new(kind, &device, caller, now);
        job.address = text(input, "address").map(str::to_owned);
        match kind {
            Kind::Install => {
                let path = text(form, "apk_path").ok_or_else(|| bad("apk_path is required"))?;
                let apk = self.take_apk(path, text(form, "cwd"), place).await?;
                self.install_notes(&mut job, &apk, form, path, place).await;
                job.apk = Some(apk);
            }
            Kind::Launch => {
                let package = text(form, "package").ok_or_else(|| bad("package is required"))?;
                if !valid_package(package) {
                    return Err(bad("package is an Android package name (net.example.app)"));
                }
                job.package = Some(package.to_owned());
                if let Some(activity) = text(form, "activity") {
                    if !valid_activity(activity) {
                        return Err(bad(
                            "activity is a class (.MainActivity, net.example.app.MainActivity) or a component (net.example.app/.MainActivity)",
                        ));
                    }
                    job.activity = Some(activity.to_owned());
                }
            }
            Kind::Logs => {
                let package = text(form, "package").ok_or_else(|| bad("package is required"))?;
                if !valid_package(package) {
                    return Err(bad("package is an Android package name (net.example.app)"));
                }
                job.package = Some(package.to_owned());
                if let Some(since) = text(form, "since") {
                    job.since = Some(parse_since(since, now).map_err(bad)?);
                }
            }
            Kind::Screenshot => {}
        }
        if let Some(package) = &job.package {
            let state = self.state.lock().unwrap();
            state
                .check_target(&device, package, job.activity.as_deref())
                .map_err(|message| status_error(message, 403))?;
        }
        let wait = wait_of(
            form,
            if kind == Kind::Install {
                WAIT_INSTALL_S
            } else {
                WAIT_OTHER_S
            },
        )?;
        let id = job.id.clone();
        {
            let mut state = self.state.lock().unwrap();
            state
                .add(job.clone())
                .map_err(|message| status_error(message, 429))?;
            self.changed(&state);
        }
        self.log.info(
            "phone job queued",
            Some(&fields(json!({
                "job": id,
                "kind": kind.name(),
                "device": device,
                "online": self.online(&device),
                "caller": caller,
            }))),
        );
        if let Some(feed) = super::feed::current() {
            self.push(&feed, &job);
        }
        self.wait(&id, wait).await;
        self.answer(&id, place).await
    }

    /// An install's commit and notes: the agent's notes, else the subjects
    /// of the commits since the device's last install of that package
    /// ("First install" on the first), read in the caller's checkout;
    /// none when nothing can be told.
    async fn install_notes(
        &self,
        job: &mut Job,
        apk: &roamgate_phone::Apk,
        form: &Value,
        apk_path: &str,
        place: &Place,
    ) {
        let absolute = |dir: &str| dir.starts_with('/') || std::path::Path::new(dir).is_absolute();
        let apk_dir = apk_path
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .filter(|dir| absolute(dir));
        let dirs: Vec<&str> = match text(form, "repo") {
            Some(repo) => vec![repo],
            None => text(form, "cwd").into_iter().chain(apk_dir).collect(),
        };
        let dirs: Vec<&str> = dirs.into_iter().filter(|dir| absolute(dir)).collect();
        let wanted: Vec<String> = match text(form, "commit") {
            // A revision, never an option.
            Some(commit) if !commit.starts_with('-') && commit.len() <= 200 => {
                vec![commit.to_owned()]
            }
            Some(_) => Vec::new(),
            None => apk
                .file_name
                .as_deref()
                .map(commit_candidates)
                .unwrap_or_default(),
        };
        'found: for dir in &dirs {
            for commit in &wanted {
                let spec = format!("{commit}^{{commit}}");
                if let Some(sha) = self
                    .git(place, dir, &["rev-parse", "--verify", "--quiet", &spec])
                    .await
                    .map(|out| out.trim().to_owned())
                    .filter(|sha| sha.len() >= 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    job.commit = Some(sha);
                    job.repo = Some((*dir).to_owned());
                    break 'found;
                }
            }
        }
        if let Some(notes) = text(form, "notes").and_then(clean_notes) {
            job.notes = Some(notes);
            return;
        }
        let (first, last) = {
            let state = self.state.lock().unwrap();
            (
                state.first_install(&job.device, &apk.package),
                state
                    .last_install(&job.device, &apk.package)
                    .and_then(|last| last.commit.clone()),
            )
        };
        if first {
            job.notes = Some(FIRST_INSTALL.to_owned());
            return;
        }
        let (Some(last), Some(commit), Some(repo)) = (last, job.commit.clone(), job.repo.clone())
        else {
            return;
        };
        if last == commit {
            return;
        }
        let count = format!("--max-count={MAX_LOG_COMMITS}");
        let range = format!("{last}..{commit}");
        if let Some(out) = self
            .git(
                place,
                &repo,
                &["log", "--no-merges", "--format=%s", &count, &range, "--"],
            )
            .await
        {
            let subjects: Vec<String> = out.lines().map(str::to_owned).collect();
            job.notes = derived_notes(&subjects);
        }
    }

    /// `git -C dir args...` where the asking pane is: its stdout, when it
    /// exits 0.
    async fn git(&self, place: &Place, dir: &str, args: &[&str]) -> Option<String> {
        let mut argv: Vec<String> = vec!["git".into(), "-C".into(), dir.into()];
        argv.extend(args.iter().map(|arg| (*arg).to_owned()));
        let ran = match &place.ssh {
            None => {
                let git = GitContext::local(Arc::new(roamgate_git::exec::LocalRunner::system()));
                git.run(Invocation::local(argv), GIT_TIMEOUT).await
            }
            Some((host, git)) => {
                let command = argv
                    .iter()
                    .map(|arg| shell_quote(arg))
                    .collect::<Vec<_>>()
                    .join(" ");
                git.run(
                    Invocation::ssh_read(host, &command, Some("phone.notes")),
                    GIT_TIMEOUT,
                )
                .await
            }
        };
        match ran {
            Ok(ran) if ran.code == 0 => Some(ran.stdout),
            Ok(_) => None,
            Err(error) => {
                self.log.info(
                    "phone install notes: git did not run",
                    Some(&fields(json!({"error": error.0}))),
                );
                None
            }
        }
    }

    /// Waits until the job finishes, its phone goes away, or `seconds`.
    async fn wait(&self, id: &str, seconds: u64) {
        let deadline = self.clock.now() + (seconds as i64) * 1000;
        let mut changes = self.changed.subscribe();
        loop {
            let (finished, device) = {
                let state = self.state.lock().unwrap();
                match state.job(id) {
                    Some(job) => (job.status.finished(), job.device.clone()),
                    None => return,
                }
            };
            if finished || !self.online(&device) {
                return;
            }
            let left = deadline - self.clock.now();
            if left <= 0 {
                return;
            }
            tokio::select! {
                changed = changes.changed() => if changed.is_err() { return },
                _ = self.clock.sleep(Duration::from_millis(left as u64)) => return,
            }
        }
    }

    /// The job as the agent reads it: its view, one line saying where it
    /// is, and its file where the agent can read it.
    async fn answer(&self, id: &str, place: &Place) -> Result<Value, RpcError> {
        let now = self.clock.now();
        let (job, mut view, message) = {
            let state = self.state.lock().unwrap();
            let job = state
                .job(id)
                .cloned()
                .ok_or_else(|| status_error("this job is gone", 404))?;
            let name = state.device_name(&job.device);
            let online = self.online(&job.device);
            (
                job.clone(),
                job.view(&name),
                job.message(&name, online, now),
            )
        };
        if job.status == Status::Done
            && let Some(file) = &job.file
        {
            let local = self.file_path(&file.name);
            let bytes = tokio::fs::read(&local)
                .await
                .map_err(|error| status_error(format!("the job's file is gone: {error}"), 410))?;
            if job.kind == Kind::Logs {
                let tail = bytes.len().saturating_sub(LOG_TEXT_BYTES);
                let mut text = String::from_utf8_lossy(&bytes[tail..]).into_owned();
                if tail > 0 {
                    text = format!("[{} earlier bytes in the file]\n{text}", tail);
                }
                view["text"] = json!(text);
            }
            view["file"] = json!(match &place.ssh {
                None => local.to_string_lossy().into_owned(),
                Some((host, git)) => self.place_remote(git, host, &file.name, &bytes).await?,
            });
        }
        Ok(json!({"job": view, "message": message}))
    }

    /// A result's file on the asking pane's SSH host:
    /// `~/.cache/roamgate/phone/<job>.<ext>`.
    async fn place_remote(
        &self,
        git: &GitContext,
        host: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<String, RpcError> {
        let script = format!(
            "set -eu; d=\"$HOME/.cache/roamgate/phone\"; mkdir -p \"$d\"; chmod 700 \"$d\"; \
             base64 -d > \"$d/{name}.tmp\"; chmod 600 \"$d/{name}.tmp\"; mv \"$d/{name}.tmp\" \"$d/{name}\"; \
             printf '%s' \"$d/{name}\""
        );
        let ran = git
            .run_input(
                Invocation::ssh(
                    host,
                    &format!("sh -c {}", shell_quote(&script)),
                    Some("phone.file"),
                ),
                base64::engine::general_purpose::STANDARD.encode(bytes),
                REMOTE_TIMEOUT,
            )
            .await
            .map_err(|error| {
                status_error(format!("cannot copy the file to {host}: {}", error.0), 502)
            })?;
        if ran.code != 0 || ran.stdout.trim().is_empty() {
            return Err(status_error(
                format!("cannot copy the file to {host}: {}", ran.stderr.trim()),
                502,
            ));
        }
        Ok(ran.stdout.trim().to_owned())
    }

    /// Reads the APK where the agent has it, reads its manifest and keeps
    /// it by its sha256.
    async fn take_apk(
        &self,
        path: &str,
        cwd: Option<&str>,
        place: &Place,
    ) -> Result<roamgate_phone::Apk, RpcError> {
        let absolute_path = |value: &str| {
            if place.ssh.is_some() {
                value.starts_with('/')
            } else {
                std::path::Path::new(value).is_absolute()
            }
        };
        let absolute = if absolute_path(path) {
            path.to_owned()
        } else {
            match cwd.filter(|cwd| absolute_path(cwd)) {
                Some(cwd) => format!("{}/{path}", cwd.trim_end_matches('/')),
                None => return Err(bad("apk_path must be absolute")),
            }
        };
        let bytes = match &place.ssh {
            None => {
                let meta = tokio::fs::metadata(&absolute)
                    .await
                    .map_err(|error| bad(format!("cannot read {absolute}: {error}")))?;
                if !meta.is_file() {
                    return Err(bad(format!("{absolute} is not a file")));
                }
                if meta.len() > MAX_APK_BYTES {
                    return Err(status_error("the APK is too large", 413));
                }
                tokio::fs::read(&absolute)
                    .await
                    .map_err(|error| bad(format!("cannot read {absolute}: {error}")))?
            }
            Some((host, git)) => {
                let options = FileDownloadOptions {
                    max_bytes: Some(MAX_REMOTE_APK_BYTES),
                    ..FileDownloadOptions::default()
                };
                match download_remote_file(git, host, "/", &absolute, &options, None).await {
                    Ok(download) => match download.body {
                        FileBody::Bytes(bytes) => bytes,
                        _ => return Err(bad(format!("{absolute} is not a file"))),
                    },
                    Err(DownloadFailure::Refused(refused)) => {
                        return Err(status_error(refused.message, refused.status));
                    }
                    Err(DownloadFailure::Failed(error)) => {
                        return Err(bad(format!("cannot read {absolute} on {host}: {error}")));
                    }
                }
            }
        };
        let apk = read_apk(&bytes, Some(&absolute)).map_err(bad)?;
        let target = self.apk_path(&apk.sha256);
        let _ = roamgate_base::private::create_private_dir(&self.dir.join("apks"));
        self.context
            .replace_data_file_async(&target, bytes, 0o600)
            .await
            .map_err(|error| status_error(format!("cannot keep the APK: {error}"), 500))?;
        Ok(apk)
    }
}

/// Where the asking agent is: this machine, or an SSH host.
struct Place {
    ssh: Option<(String, GitContext)>,
}

/// `wait` of a request: seconds, at most [`MAX_WAIT_S`].
fn wait_of(form: &Value, default: u64) -> Result<u64, RpcError> {
    match form.get("wait") {
        None | Some(Value::Null) => Ok(default),
        Some(value) => {
            let number = match value {
                Value::Number(number) => number.as_f64(),
                Value::String(text) if text.trim().is_empty() => return Ok(default),
                Value::String(text) => text.trim().parse::<f64>().ok(),
                _ => None,
            }
            .filter(|number| number.is_finite() && *number >= 0.0)
            .ok_or_else(|| bad(format!("wait is seconds, 0 to {MAX_WAIT_S}")))?;
            Ok((number as u64).min(MAX_WAIT_S))
        }
    }
}

fn plain(status: u16, text: &str) -> HttpResponse {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let _ = tx.try_send(text.as_bytes().to_vec());
    HttpResponse {
        status,
        headers: vec![(
            "content-type".to_owned(),
            "text/plain;charset=utf-8".to_owned(),
        )],
        body: Some(rx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_seconds_up_to_a_limit() {
        assert_eq!(wait_of(&json!({}), 45).unwrap(), 45);
        assert_eq!(wait_of(&json!({"wait": "0"}), 45).unwrap(), 0);
        assert_eq!(wait_of(&json!({"wait": "30"}), 45).unwrap(), 30);
        assert_eq!(wait_of(&json!({"wait": "999"}), 45).unwrap(), MAX_WAIT_S);
        assert!(wait_of(&json!({"wait": "soon"}), 45).is_err());
        assert!(wait_of(&json!({"wait": "-1"}), 45).is_err());
    }
}
