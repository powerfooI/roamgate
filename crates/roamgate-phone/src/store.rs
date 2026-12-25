//! The phones that allow jobs and the jobs agents gave them
//! (`<data>/phone/state.json`): what the home keeps across restarts, and
//! every change a job goes through. Pure: the caller gives the time,
//! saves the state and sends what is to be sent.

use roamgate_base::json_store::Versioned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::apk::{Apk, valid_package};

/// A job not finished this long after it was made times out.
pub const JOB_TTL_MS: i64 = 30 * 60 * 1000;
/// Finished jobs, their files and their APKs are kept this long.
pub const KEEP_FINISHED_MS: i64 = 24 * 60 * 60 * 1000;
/// At most this many finished jobs are kept.
pub const MAX_FINISHED_JOBS: usize = 200;
/// At most this many unfinished jobs per device.
pub const MAX_PENDING_PER_DEVICE: usize = 50;
/// At most this many devices are remembered (the last seen ones).
pub const MAX_DEVICES: usize = 20;
const MAX_REASON_CHARS: usize = 1000;
const MAX_NAME_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Install,
    Launch,
    Screenshot,
    Logs,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "install" => Self::Install,
            "launch" => Self::Launch,
            "screenshot" => Self::Screenshot,
            "logs" => Self::Logs,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Launch => "launch",
            Self::Screenshot => "screenshot",
            Self::Logs => "logs",
        }
    }

    /// Whether its result is a file the phone uploads first.
    pub fn has_file(self) -> bool {
        matches!(self, Self::Screenshot | Self::Logs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Waiting for the phone (away, or not sent yet).
    Queued,
    /// Pushed to the phone, nothing heard back yet.
    Sent,
    /// The phone works on it (`stage` says how far).
    Running,
    Done,
    Refused,
    Failed,
    TimedOut,
}

impl Status {
    pub fn finished(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Refused | Self::Failed | Self::TimedOut
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Sent => "sent",
            Self::Running => "running",
            Self::Done => "done",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
        }
    }
}

/// What the phone says it is doing (`phone_status`).
pub const STAGES: [&str; 6] = [
    "received",
    "downloading",
    "installing",
    "awaiting_user",
    "awaiting_consent",
    "running",
];

/// A phone, as its app last said hello.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// The app's setting: agents may install and test apps on it.
    pub jobs: bool,
    pub first_seen: i64,
    pub last_seen: i64,
    /// The packages a done install job put on it: the only ones launch
    /// and logs jobs may name. A later refused or failed install keeps
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installed: Vec<String>,
    /// The last done install of each package: the commit it was built
    /// from, what the next install's notes count from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_installs: Vec<LastInstall>,
}

/// A device's last done install of a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastInstall {
    pub package: String,
    /// The commit the APK was built from (its full id), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The checkout it was found in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The notes the phone showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub job: String,
    pub at: i64,
}

/// The `device` of the app's hello (or `phone_device`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceHello {
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub sdk: Option<i64>,
    pub app: Option<String>,
    pub jobs: bool,
}

/// A device id: 8 to 64 letters, digits, `-` or `_`.
pub fn valid_device_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A job id: 16 lower-case hex digits.
pub fn valid_job_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A new job id.
pub fn new_job_id() -> String {
    format!("{:016x}", rand::random::<u64>())
}

fn clip(text: &str, chars: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(chars) {
        Some((at, _)) => text[..at].to_owned(),
        None => text.to_owned(),
    }
}

fn short_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(|text| clip(text, MAX_NAME_CHARS))
        .filter(|text| !text.is_empty())
}

/// The device a hello describes, or why it is not one.
pub fn parse_device(value: &Value) -> Result<DeviceHello, String> {
    let object = value.as_object().ok_or("device is an object")?;
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_device_id(id))
        .ok_or("device.id is 8 to 64 letters, digits, - or _")?;
    Ok(DeviceHello {
        id: id.to_owned(),
        name: short_text(object.get("name")).unwrap_or_else(|| "Android phone".into()),
        model: short_text(object.get("model")),
        sdk: object
            .get("sdk")
            .and_then(Value::as_i64)
            .filter(|sdk| (1..=1000).contains(sdk)),
        app: short_text(object.get("app")),
        jobs: object.get("jobs") == Some(&Value::Bool(true)),
    })
}

/// A file a job's result came with, under `<data>/phone/files/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobFile {
    pub name: String,
    pub content_type: String,
    pub size: u64,
}

/// A job: what an agent asked of a phone, and how it went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: Kind,
    /// The device's id.
    pub device: String,
    /// Who asked, as the phone shows it ("Claude in roamgate").
    pub agent: String,
    /// The asking session's address (CONNECTION/PANE), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub expires_at: i64,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apk: Option<Apk>,
    /// An install's notes: what is new, as the phone's notification
    /// lists it (the agent's, else the commits since the last install).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// The commit an install's APK was built from (its full id), and the
    /// checkout it was found in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// Logs since this time (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<JobFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
}

impl Job {
    /// A queued job of `kind` for `device`, made `now`.
    pub fn new(kind: Kind, device: &str, agent: &str, now: i64) -> Self {
        Self {
            id: new_job_id(),
            kind,
            device: device.to_owned(),
            agent: clip(agent, 200),
            address: None,
            created_at: now,
            updated_at: now,
            expires_at: now + JOB_TTL_MS,
            status: Status::Queued,
            stage: None,
            reason: None,
            apk: None,
            notes: None,
            commit: None,
            repo: None,
            package: None,
            activity: None,
            since: None,
            file: None,
            sent_at: None,
            finished_at: None,
        }
    }

    fn finish(&mut self, status: Status, reason: Option<String>, now: i64) {
        self.status = status;
        self.reason = reason;
        self.stage = None;
        self.updated_at = now;
        self.finished_at = Some(now);
    }

    /// The `phone_job` event the phone is sent.
    pub fn event(&self) -> Value {
        let mut event = json!({
            "event": "phone_job",
            "job": self.id,
            "kind": self.kind.name(),
            "at": self.created_at,
            "expires_at": self.expires_at,
            "agent": self.agent,
        });
        if let Some(apk) = &self.apk {
            let mut out = json!({
                "url": format!("/api/phone/apk/{}.apk", apk.sha256),
                "sha256": apk.sha256,
                "size": apk.size,
                "package": apk.package,
                "version_code": apk.version_code,
            });
            if let Some(name) = &apk.version_name {
                out["version_name"] = json!(name);
            }
            if let Some(name) = &apk.file_name {
                out["file_name"] = json!(name);
            }
            event["apk"] = out;
            if let Some(notes) = &self.notes {
                event["notes"] = json!(notes);
            }
        }
        if let Some(package) = &self.package {
            event["package"] = json!(package);
        }
        if let Some(activity) = &self.activity {
            event["activity"] = json!(activity);
        }
        if self.kind == Kind::Logs {
            event["since"] = json!(self.since);
        }
        event
    }

    /// The job as an agent reads it (without its file's place, which the
    /// caller adds).
    pub fn view(&self, device_name: &str) -> Value {
        let mut out = json!({
            "id": self.id,
            "kind": self.kind.name(),
            "device": self.device,
            "device_name": device_name,
            "status": self.status.name(),
        });
        if let Some(stage) = &self.stage {
            out["stage"] = json!(stage);
        }
        if let Some(reason) = &self.reason {
            out["reason"] = json!(reason);
        }
        out["created_at"] = json!(self.created_at);
        out["updated_at"] = json!(self.updated_at);
        out["expires_at"] = json!(self.expires_at);
        if let Some(apk) = &self.apk {
            out["apk"] = serde_json::to_value(apk).unwrap_or(Value::Null);
        }
        if let Some(notes) = &self.notes {
            out["notes"] = json!(notes);
        }
        if let Some(commit) = &self.commit {
            out["commit"] = json!(commit);
        }
        if let Some(package) = &self.package {
            out["package"] = json!(package);
        }
        if let Some(activity) = &self.activity {
            out["activity"] = json!(activity);
        }
        if let Some(since) = self.since {
            out["since"] = json!(since);
        }
        out
    }

    /// One line saying where the job is, for the agent.
    pub fn message(&self, device_name: &str, online: bool, now: i64) -> String {
        let wait = format!("phone_job {{job: \"{}\"}} waits for its result", self.id);
        let minutes = ((self.expires_at - now).max(0) + 59_999) / 60_000;
        let what = match self.kind {
            Kind::Install => "installing",
            Kind::Launch => "launching",
            Kind::Screenshot => "taking the screenshot",
            Kind::Logs => "reading the logs",
        };
        match self.status {
            Status::Queued | Status::Sent if !online => format!(
                "{device_name} is away: the job is queued and runs when the Roamgate app \
                 reconnects, until it expires in {minutes} min; {wait}."
            ),
            Status::Queued | Status::Sent | Status::Running => {
                let stage = match self.stage.as_deref() {
                    Some("awaiting_user") => " (waiting for the user to confirm on the phone)",
                    Some("awaiting_consent") => {
                        " (waiting for the user to allow screen capture on the phone)"
                    }
                    Some("downloading") => " (downloading the APK)",
                    _ => "",
                };
                format!("Still {what} on {device_name}{stage}; {wait}.")
            }
            Status::Done => match self.kind {
                Kind::Install => {
                    let apk = self.apk.as_ref();
                    format!(
                        "Installed {} {}(versionCode {}) on {device_name}.",
                        apk.map_or("", |apk| apk.package.as_str()),
                        apk.and_then(|apk| apk.version_name.as_deref())
                            .map(|name| format!("{name} "))
                            .unwrap_or_default(),
                        apk.map_or(0, |apk| apk.version_code),
                    )
                }
                Kind::Launch => format!(
                    "Launched {} on {device_name}.",
                    self.activity
                        .as_deref()
                        .or(self.package.as_deref())
                        .unwrap_or("the app")
                ),
                Kind::Screenshot => format!("Took a screenshot of {device_name}."),
                Kind::Logs => format!(
                    "Read the logs of {} from {device_name}.",
                    self.package.as_deref().unwrap_or("the app")
                ),
            },
            Status::Refused => format!(
                "{device_name} refused: {}.",
                self.reason.as_deref().unwrap_or("no reason given")
            ),
            Status::Failed => format!(
                "Failed on {device_name}: {}.",
                self.reason.as_deref().unwrap_or("no reason given")
            ),
            Status::TimedOut => format!(
                "Timed out: {}.",
                self.reason
                    .as_deref()
                    .unwrap_or("the phone did not finish it")
            ),
        }
    }
}

/// Why the phone's word on a job is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No such job of this device.
    Unknown,
    /// The job already finished (answered, timed out).
    Finished,
    /// A screenshot or logs said done before its file came.
    NoFile,
    /// A status or stage this protocol does not have.
    Invalid,
}

impl Refusal {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Finished => "finished",
            Self::NoFile => "no_file",
            Self::Invalid => "invalid",
        }
    }
}

/// `phone/state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub version: u64,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default)]
    pub jobs: Vec<Job>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            devices: Vec::new(),
            jobs: Vec::new(),
        }
    }
}

impl Versioned for State {
    const VERSION: u64 = 1;

    fn normalize(mut self) -> Self {
        self.devices.retain(|device| valid_device_id(&device.id));
        self.jobs.retain(|job| valid_job_id(&job.id));
        for device in &mut self.devices {
            device.installed.retain(|package| valid_package(package));
            device
                .last_installs
                .retain(|last| valid_package(&last.package));
        }
        // The installs kept from before the devices said what they hold.
        let mut done: Vec<Job> = self
            .jobs
            .iter()
            .filter(|job| job.kind == Kind::Install && job.status == Status::Done)
            .filter(|job| job.apk.is_some())
            .cloned()
            .collect();
        done.sort_by_key(|job| job.finished_at.unwrap_or(job.updated_at));
        for job in done {
            self.installed(&job.device, &job.apk.as_ref().unwrap().package);
            let known = self.device(&job.device).is_some_and(|device| {
                device.last_installs.iter().any(|last| {
                    Some(&last.package) == job.apk.as_ref().map(|apk| &apk.package)
                        && last.at >= job.finished_at.unwrap_or(job.updated_at)
                })
            });
            if !known {
                self.record_install(&job);
            }
        }
        self
    }
}

impl State {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|device| device.id == id)
    }

    /// The device's name, or its id when it is not known any more.
    pub fn device_name(&self, id: &str) -> String {
        self.device(id)
            .map_or_else(|| id.to_owned(), |device| device.name.clone())
    }

    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    /// The jobs whose id starts with `prefix` (4 characters at least).
    pub fn find_job(&self, prefix: &str) -> Result<&Job, String> {
        let prefix = prefix.trim().to_ascii_lowercase();
        if prefix.len() < 4 {
            return Err("give the job's id (4 characters at least)".into());
        }
        let found: Vec<&Job> = self
            .jobs
            .iter()
            .filter(|job| job.id.starts_with(&prefix))
            .collect();
        match found.as_slice() {
            [job] => Ok(job),
            [] => Err(format!("no phone job {prefix}")),
            _ => Err(format!("{prefix} names several jobs: give more of its id")),
        }
    }

    /// The app said hello (or changed its setting): the device is
    /// remembered as it says; with jobs off, its unfinished jobs are
    /// refused. Answers the jobs refused.
    pub fn hello(&mut self, hello: DeviceHello, now: i64) -> Vec<String> {
        match self.devices.iter_mut().find(|device| device.id == hello.id) {
            Some(device) => {
                device.name = hello.name;
                device.model = hello.model;
                device.sdk = hello.sdk;
                device.app = hello.app;
                device.jobs = hello.jobs;
                device.last_seen = now;
            }
            None => self.devices.push(Device {
                id: hello.id.clone(),
                name: hello.name,
                model: hello.model,
                sdk: hello.sdk,
                app: hello.app,
                jobs: hello.jobs,
                first_seen: now,
                last_seen: now,
                installed: Vec::new(),
                last_installs: Vec::new(),
            }),
        }
        if self.devices.len() > MAX_DEVICES {
            self.devices
                .sort_by_key(|device| std::cmp::Reverse(device.last_seen));
            self.devices.truncate(MAX_DEVICES);
        }
        if hello.jobs {
            return Vec::new();
        }
        let name = self.device_name(&hello.id);
        let mut refused = Vec::new();
        for job in &mut self.jobs {
            if job.device == hello.id && !job.status.finished() {
                job.finish(
                    Status::Refused,
                    Some(format!(
                        "agent jobs are off on {name} (the Roamgate app's settings)"
                    )),
                    now,
                );
                refused.push(job.id.clone());
            }
        }
        refused
    }

    /// The device a job goes to: the one asked (its id, the start of its
    /// id, or its name), else the only one allowing jobs, else the only
    /// one of those online.
    pub fn pick_device(
        &self,
        asked: Option<&str>,
        online: impl Fn(&str) -> bool,
    ) -> Result<&Device, String> {
        let allowing: Vec<&Device> = self.devices.iter().filter(|device| device.jobs).collect();
        let off = |device: &Device| {
            format!(
                "agent jobs are off on {}: turn on \"Let agents install and test apps\" in the Roamgate app's settings",
                device.name
            )
        };
        if let Some(asked) = asked.map(str::trim).filter(|asked| !asked.is_empty()) {
            let lower = asked.to_lowercase();
            let found: Vec<&Device> = self
                .devices
                .iter()
                .filter(|device| device.id == asked || device.name.to_lowercase() == lower)
                .collect();
            let found = if found.is_empty() && asked.len() >= 4 {
                self.devices
                    .iter()
                    .filter(|device| device.id.starts_with(asked))
                    .collect()
            } else {
                found
            };
            return match found.as_slice() {
                [device] if device.jobs => Ok(device),
                [device] => Err(off(device)),
                [] => Err(format!("no phone {asked}; phone_devices lists them")),
                _ => Err(format!("{asked} names several phones: give its id")),
            };
        }
        match allowing.as_slice() {
            [device] => Ok(device),
            [] => Err(match self.devices.as_slice() {
                [] => "no phone has connected: install the Roamgate app on the phone, sign in, and turn on \"Let agents install and test apps\" in its settings".into(),
                [device] => off(device),
                _ => "no phone allows agent jobs: turn on \"Let agents install and test apps\" in the Roamgate app's settings".into(),
            }),
            several => {
                let up: Vec<&&Device> = several.iter().filter(|d| online(&d.id)).collect();
                match up.as_slice() {
                    [device] => Ok(device),
                    _ => Err(format!(
                        "several phones allow jobs ({}): say which with device",
                        several
                            .iter()
                            .map(|d| format!("{} {}", d.id, d.name))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                }
            }
        }
    }

    /// Adds a job; refused when its device has too many waiting.
    pub fn add(&mut self, job: Job) -> Result<(), String> {
        let waiting = self
            .jobs
            .iter()
            .filter(|each| each.device == job.device && !each.status.finished())
            .count();
        if waiting >= MAX_PENDING_PER_DEVICE {
            return Err(format!(
                "{} jobs already wait for this phone",
                MAX_PENDING_PER_DEVICE
            ));
        }
        self.jobs.push(job);
        Ok(())
    }

    /// The device's unfinished jobs, oldest first.
    pub fn pending(&self, device: &str, now: i64) -> Vec<Job> {
        let mut out: Vec<Job> = self
            .jobs
            .iter()
            .filter(|job| job.device == device && !job.status.finished() && job.expires_at > now)
            .cloned()
            .collect();
        out.sort_by_key(|job| job.created_at);
        out
    }

    /// The job was pushed to its phone.
    pub fn sent(&mut self, id: &str, now: i64) {
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id)
            && job.status == Status::Queued
        {
            job.status = Status::Sent;
            job.sent_at = Some(now);
            job.updated_at = now;
        }
    }

    fn own_job(&mut self, device: &str, id: &str) -> Result<&mut Job, Refusal> {
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id && job.device == device)
            .ok_or(Refusal::Unknown)?;
        if job.status.finished() {
            return Err(Refusal::Finished);
        }
        Ok(job)
    }

    /// `phone_status`: the phone works on the job.
    pub fn stage(&mut self, device: &str, id: &str, stage: &str, now: i64) -> Result<(), Refusal> {
        if !STAGES.contains(&stage) {
            return Err(Refusal::Invalid);
        }
        let job = self.own_job(device, id)?;
        job.status = Status::Running;
        job.stage = Some(stage.to_owned());
        job.sent_at.get_or_insert(now);
        job.updated_at = now;
        Ok(())
    }

    /// `phone_result`: done, refused or failed (with its reason).
    pub fn result(
        &mut self,
        device: &str,
        id: &str,
        status: &str,
        reason: Option<&str>,
        now: i64,
    ) -> Result<(), Refusal> {
        let status = match status {
            "done" => Status::Done,
            "refused" => Status::Refused,
            "failed" => Status::Failed,
            _ => return Err(Refusal::Invalid),
        };
        let job = self.own_job(device, id)?;
        if status == Status::Done && job.kind.has_file() && job.file.is_none() {
            return Err(Refusal::NoFile);
        }
        let reason = reason
            .map(|reason| clip(reason, MAX_REASON_CHARS))
            .filter(|reason| !reason.is_empty())
            .or_else(|| match status {
                Status::Done => None,
                Status::Refused => Some("the user said no".into()),
                _ => Some("the phone gave no reason".into()),
            });
        job.finish(status, reason, now);
        if status == Status::Done && job.kind == Kind::Install {
            let job = job.clone();
            if let Some(apk) = &job.apk {
                self.installed(device, &apk.package);
                self.record_install(&job);
            }
        }
        Ok(())
    }

    /// A done install is its device's last of its package.
    fn record_install(&mut self, job: &Job) {
        let Some(apk) = &job.apk else {
            return;
        };
        let Some(device) = self.devices.iter_mut().find(|each| each.id == job.device) else {
            return;
        };
        device
            .last_installs
            .retain(|last| last.package != apk.package);
        device.last_installs.push(LastInstall {
            package: apk.package.clone(),
            commit: job.commit.clone(),
            repo: job.repo.clone(),
            notes: job.notes.clone(),
            job: job.id.clone(),
            at: job.finished_at.unwrap_or(job.updated_at),
        });
    }

    /// The device's last done install of `package`.
    pub fn last_install(&self, device: &str, package: &str) -> Option<&LastInstall> {
        self.device(device)?
            .last_installs
            .iter()
            .find(|last| last.package == package)
    }

    /// Whether no install job put `package` on `device` yet.
    pub fn first_install(&self, device: &str, package: &str) -> bool {
        !self
            .device(device)
            .is_some_and(|each| each.installed.iter().any(|each| each == package))
    }

    /// The device holds `package`, installed by a job.
    fn installed(&mut self, device: &str, package: &str) {
        if let Some(device) = self.devices.iter_mut().find(|each| each.id == device)
            && !device.installed.iter().any(|each| each == package)
        {
            device.installed.push(package.to_owned());
        }
    }

    /// A launch or logs job may name `package` (and `activity`) on
    /// `device`: only an app an install job put there, and a component
    /// only of that package.
    pub fn check_target(
        &self,
        device: &str,
        package: &str,
        activity: Option<&str>,
    ) -> Result<(), String> {
        if let Some((owner, _)) = activity.and_then(|activity| activity.split_once('/'))
            && owner != package
        {
            return Err(format!(
                "activity {} is in {owner}, not in {package}: give a class of {package} (.MainActivity) or a component of it ({package}/.MainActivity)",
                activity.unwrap_or_default()
            ));
        }
        let installed = self
            .device(device)
            .is_some_and(|each| each.installed.iter().any(|each| each == package));
        if !installed {
            return Err(format!(
                "{package} is not an app Roamgate installed on {}: launch and logs jobs take only a package phone_install installed there",
                self.device_name(device)
            ));
        }
        Ok(())
    }

    /// A job's file came: answers the earlier one's name to delete.
    pub fn attach_file(
        &mut self,
        id: &str,
        file: JobFile,
        now: i64,
    ) -> Result<Option<String>, Refusal> {
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or(Refusal::Unknown)?;
        if job.status.finished() {
            return Err(Refusal::Finished);
        }
        if !job.kind.has_file() {
            return Err(Refusal::Invalid);
        }
        let old = job.file.replace(file).map(|old| old.name);
        job.updated_at = now;
        Ok(old)
    }

    /// Times out the jobs past their time; answers their ids.
    pub fn expire(&mut self, now: i64) -> Vec<String> {
        let mut out = Vec::new();
        for job in &mut self.jobs {
            if !job.status.finished() && job.expires_at <= now {
                let reason = if job.sent_at.is_none() {
                    "the phone stayed away for 30 minutes"
                } else {
                    "the phone did not finish it within 30 minutes"
                };
                job.finish(Status::TimedOut, Some(reason.into()), now);
                out.push(job.id.clone());
            }
        }
        out
    }

    /// Forgets finished jobs older than a day (and the oldest beyond 200);
    /// answers their files to delete.
    pub fn prune(&mut self, now: i64) -> Vec<String> {
        let mut files = Vec::new();
        let mut finished: Vec<(i64, String)> = self
            .jobs
            .iter()
            .filter(|job| job.status.finished())
            .map(|job| (job.finished_at.unwrap_or(job.updated_at), job.id.clone()))
            .collect();
        finished.sort();
        let extra = finished.len().saturating_sub(MAX_FINISHED_JOBS);
        let dropped: Vec<String> = finished
            .iter()
            .enumerate()
            .filter(|(at, (when, _))| *at < extra || *when + KEEP_FINISHED_MS <= now)
            .map(|(_, (_, id))| id.clone())
            .collect();
        self.jobs.retain(|job| {
            let drop = dropped.contains(&job.id);
            if drop && let Some(file) = &job.file {
                files.push(file.name.clone());
            }
            !drop
        });
        files
    }

    /// Whether a kept job needs this APK.
    pub fn apk_in_use(&self, sha256: &str) -> bool {
        self.jobs
            .iter()
            .any(|job| job.apk.as_ref().is_some_and(|apk| apk.sha256 == sha256))
    }

    /// The devices as `phone_devices` lists them.
    pub fn devices_view(&self, online: impl Fn(&str) -> bool) -> Value {
        let devices: Vec<Value> = self
            .devices
            .iter()
            .map(|device| {
                let pending = self
                    .jobs
                    .iter()
                    .filter(|job| job.device == device.id && !job.status.finished())
                    .count();
                let mut out = json!({"id": device.id, "name": device.name});
                if let Some(model) = &device.model {
                    out["model"] = json!(model);
                }
                if let Some(sdk) = device.sdk {
                    out["sdk"] = json!(sdk);
                }
                if let Some(app) = &device.app {
                    out["app"] = json!(app);
                }
                out["jobs"] = json!(device.jobs);
                out["online"] = json!(online(&device.id));
                out["last_seen"] = json!(device.last_seen);
                out["pending"] = json!(pending);
                out
            })
            .collect();
        json!({ "devices": devices })
    }
}

/// A launch's activity, checked: a class name (`.Main`, `net.x.Main`) or
/// a component (`net.x/.Main`).
pub fn valid_activity(activity: &str) -> bool {
    let class = |name: &str| {
        let name = name.strip_prefix('.').unwrap_or(name);
        !name.is_empty()
            && name.len() <= 255
            && name.split('.').all(|part| {
                let mut chars = part.chars();
                chars
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
                    && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            })
    };
    match activity.split_once('/') {
        Some((package, name)) => valid_package(package) && class(name),
        None => class(activity),
    }
}

/// `since` of a logs job: a time in ms, an RFC 3339 time, or how long
/// ago (`90s`, `10m`, `2h`, `1d`).
pub fn parse_since(text: &str, now: i64) -> Result<i64, String> {
    let text = text.trim();
    let refused = || {
        "since is a time (RFC 3339, or ms since 1970) or how long ago (90s, 10m, 2h, 1d)".to_owned()
    };
    if let Ok(ms) = text.parse::<i64>() {
        return if ms > 0 { Ok(ms) } else { Err(refused()) };
    }
    if let Some(unit) = text.chars().last()
        && let Ok(count) = text[..text.len() - 1].parse::<i64>()
        && count >= 0
    {
        let ms = match unit {
            's' => 1000,
            'm' => 60_000,
            'h' => 3_600_000,
            'd' => 86_400_000,
            _ => return Err(refused()),
        };
        return Ok(now - count.saturating_mul(ms).min(now));
    }
    text.parse::<jiff::Timestamp>()
        .map(|time| time.as_millisecond())
        .map_err(|_| refused())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(id: &str, jobs: bool) -> DeviceHello {
        parse_device(&json!({"id": id, "name": format!("Phone {id}"), "jobs": jobs})).unwrap()
    }

    fn job(state: &mut State, kind: Kind, device: &str, now: i64) -> String {
        let job = Job::new(kind, device, "Claude in roamgate", now);
        let id = job.id.clone();
        state.add(job).unwrap();
        id
    }

    #[test]
    fn a_hello_names_a_device_and_says_whether_it_takes_jobs() {
        assert!(parse_device(&json!({"id": "short"})).is_err());
        assert!(parse_device(&json!({"id": "no spaces here"})).is_err());
        let device = parse_device(&json!({
            "id": "pixel-8-0123", "name": "  Pixel 8 ", "model": "Pixel 8",
            "sdk": 35, "app": "0.9.1", "jobs": true
        }))
        .unwrap();
        assert_eq!(device.name, "Pixel 8");
        assert_eq!(device.sdk, Some(35));
        assert!(device.jobs);
        // Only true turns jobs on.
        assert!(
            !parse_device(&json!({"id": "pixel-8-0123", "jobs": "yes"}))
                .unwrap()
                .jobs
        );
        assert_eq!(
            parse_device(&json!({"id": "pixel-8-0123"})).unwrap().name,
            "Android phone"
        );
    }

    #[test]
    fn picks_the_only_device_that_allows_jobs() {
        let mut state = State::default();
        assert!(
            state
                .pick_device(None, |_| false)
                .unwrap_err()
                .starts_with("no phone has connected")
        );
        state.hello(hello("phone-aaaa", false), 1);
        assert!(
            state
                .pick_device(None, |_| false)
                .unwrap_err()
                .starts_with("agent jobs are off on Phone phone-aaaa")
        );
        state.hello(hello("phone-bbbb", true), 2);
        assert_eq!(state.pick_device(None, |_| false).unwrap().id, "phone-bbbb");
        assert_eq!(
            state.pick_device(Some("phone b"), |_| false).unwrap_err(),
            "no phone phone b; phone_devices lists them"
        );
        assert_eq!(
            state
                .pick_device(Some("phone phone-bbbb"), |_| false)
                .unwrap()
                .id,
            "phone-bbbb"
        );
        assert_eq!(
            state.pick_device(Some("phone-b"), |_| false).unwrap().id,
            "phone-bbbb"
        );
        assert!(state.pick_device(Some("phone-aaaa"), |_| true).is_err());
        state.hello(hello("phone-cccc", true), 3);
        assert!(
            state
                .pick_device(None, |_| false)
                .unwrap_err()
                .starts_with("several phones allow jobs")
        );
        assert_eq!(
            state.pick_device(None, |id| id == "phone-cccc").unwrap().id,
            "phone-cccc"
        );
    }

    #[test]
    fn a_job_runs_and_finishes_once() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        let id = job(&mut state, Kind::Install, "phone-aaaa", 10);
        assert_eq!(state.pending("phone-aaaa", 11).len(), 1);
        state.sent(&id, 12);
        assert_eq!(state.job(&id).unwrap().status, Status::Sent);
        assert_eq!(
            state.stage("phone-bbbb", &id, "installing", 13),
            Err(Refusal::Unknown)
        );
        assert_eq!(
            state.stage("phone-aaaa", &id, "dancing", 13),
            Err(Refusal::Invalid)
        );
        state.stage("phone-aaaa", &id, "awaiting_user", 13).unwrap();
        let running = state.job(&id).unwrap();
        assert_eq!(running.status, Status::Running);
        assert!(
            running
                .message("Pixel", true, 13)
                .contains("confirm on the phone")
        );
        assert_eq!(
            state.result("phone-aaaa", &id, "maybe", None, 14),
            Err(Refusal::Invalid)
        );
        state
            .result("phone-aaaa", &id, "refused", None, 14)
            .unwrap();
        let done = state.job(&id).unwrap();
        assert_eq!(done.status, Status::Refused);
        assert_eq!(done.reason.as_deref(), Some("the user said no"));
        assert_eq!(done.stage, None);
        assert_eq!(
            state.result("phone-aaaa", &id, "done", None, 15),
            Err(Refusal::Finished)
        );
        assert!(state.pending("phone-aaaa", 15).is_empty());
    }

    #[test]
    fn a_screenshot_is_done_only_with_its_file() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        let id = job(&mut state, Kind::Screenshot, "phone-aaaa", 10);
        assert_eq!(
            state.result("phone-aaaa", &id, "done", None, 11),
            Err(Refusal::NoFile)
        );
        let file = |name: &str| JobFile {
            name: name.into(),
            content_type: "image/png".into(),
            size: 3,
        };
        assert_eq!(state.attach_file(&id, file("a.png"), 11), Ok(None));
        assert_eq!(
            state.attach_file(&id, file("b.png"), 12),
            Ok(Some("a.png".into()))
        );
        state.result("phone-aaaa", &id, "done", None, 13).unwrap();
        assert_eq!(
            state.attach_file(&id, file("c.png"), 14),
            Err(Refusal::Finished)
        );
        let install = job(&mut state, Kind::Install, "phone-aaaa", 10);
        assert_eq!(
            state.attach_file(&install, file("d.png"), 14),
            Err(Refusal::Invalid)
        );
    }

    #[test]
    fn jobs_time_out_after_30_minutes_and_go_after_a_day() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        let away = job(&mut state, Kind::Launch, "phone-aaaa", 0);
        let sent = job(&mut state, Kind::Launch, "phone-aaaa", 0);
        state.sent(&sent, 5);
        assert!(state.expire(JOB_TTL_MS - 1).is_empty());
        let mut expired = state.expire(JOB_TTL_MS);
        expired.sort();
        let mut both = vec![away.clone(), sent.clone()];
        both.sort();
        assert_eq!(expired, both);
        assert_eq!(
            state.job(&away).unwrap().reason.as_deref(),
            Some("the phone stayed away for 30 minutes")
        );
        assert_eq!(
            state.job(&sent).unwrap().reason.as_deref(),
            Some("the phone did not finish it within 30 minutes")
        );
        assert!(
            state
                .job(&away)
                .unwrap()
                .message("P", false, JOB_TTL_MS)
                .starts_with("Timed out")
        );
        assert!(state.prune(JOB_TTL_MS + KEEP_FINISHED_MS - 1).is_empty());
        assert_eq!(state.jobs.len(), 2);
        state.prune(JOB_TTL_MS + KEEP_FINISHED_MS);
        assert!(state.jobs.is_empty());
    }

    #[test]
    fn turning_jobs_off_refuses_the_waiting_ones() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        let id = job(&mut state, Kind::Install, "phone-aaaa", 2);
        assert_eq!(state.hello(hello("phone-aaaa", false), 3), vec![id.clone()]);
        let job = state.job(&id).unwrap();
        assert_eq!(job.status, Status::Refused);
        assert!(
            job.reason
                .as_deref()
                .unwrap()
                .starts_with("agent jobs are off")
        );
    }

    #[test]
    fn the_phone_is_sent_what_it_needs() {
        let mut job = Job::new(Kind::Install, "phone-aaaa", "Claude in roamgate", 1000);
        job.apk = Some(Apk {
            sha256: "ab".repeat(32),
            size: 10,
            package: "net.x.app".into(),
            version_code: 3,
            version_name: Some("0.3".into()),
            min_sdk: None,
            launcher: None,
            file_name: Some("app.apk".into()),
        });
        let event = job.event();
        assert_eq!(event["event"], "phone_job");
        assert_eq!(event["kind"], "install");
        assert_eq!(event["expires_at"], 1000 + JOB_TTL_MS);
        assert_eq!(
            event["apk"]["url"],
            format!("/api/phone/apk/{}.apk", "ab".repeat(32))
        );
        assert_eq!(event["apk"]["version_code"], 3);
        assert_eq!(event.get("notes"), None);
        job.notes = Some("Faster start\nNew settings".into());
        assert_eq!(job.event()["notes"], "Faster start\nNew settings");
        let logs = Job::new(Kind::Logs, "phone-aaaa", "Claude", 1);
        assert_eq!(logs.event()["since"], Value::Null);
    }

    #[test]
    fn a_done_install_is_the_last_one_its_notes_count_from() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        assert!(state.first_install("phone-aaaa", "net.x.app"));
        let install = |state: &mut State, commit: &str, status: &str, at: i64| {
            let mut job = Job::new(Kind::Install, "phone-aaaa", "Claude", at);
            job.apk = Some(Apk {
                sha256: "ab".repeat(32),
                size: 10,
                package: "net.x.app".into(),
                version_code: 1,
                version_name: None,
                min_sdk: None,
                launcher: None,
                file_name: None,
            });
            job.commit = Some(commit.into());
            job.notes = Some(format!("built from {commit}"));
            let id = job.id.clone();
            state.add(job).unwrap();
            state
                .result("phone-aaaa", &id, status, None, at + 1)
                .unwrap();
        };
        install(&mut state, "aaa", "done", 10);
        install(&mut state, "bbb", "failed", 20);
        assert!(!state.first_install("phone-aaaa", "net.x.app"));
        let last = state.last_install("phone-aaaa", "net.x.app").unwrap();
        assert_eq!(last.commit.as_deref(), Some("aaa"));
        assert_eq!(last.notes.as_deref(), Some("built from aaa"));
        install(&mut state, "ccc", "done", 30);
        let last = state.last_install("phone-aaaa", "net.x.app").unwrap();
        assert_eq!((last.commit.as_deref(), last.at), (Some("ccc"), 31));
        assert_eq!(state.device("phone-aaaa").unwrap().last_installs.len(), 1);
        // A state from before `last_installs` learns it from its done jobs.
        let mut old = state.clone();
        old.devices[0].last_installs.clear();
        let old = old.normalize();
        let last = old.last_install("phone-aaaa", "net.x.app").unwrap();
        assert_eq!(last.commit.as_deref(), Some("ccc"));
        assert_eq!(state.clone().normalize(), state);
    }

    #[test]
    fn launch_and_logs_take_only_what_an_install_put_there() {
        let mut state = State::default();
        state.hello(hello("phone-aaaa", true), 1);
        state.hello(hello("phone-bbbb", true), 1);
        let refused = state
            .check_target("phone-aaaa", "net.x.app", None)
            .unwrap_err();
        assert!(
            refused.starts_with("net.x.app is not an app Roamgate installed on Phone phone-aaaa")
        );
        let install = |state: &mut State, package: &str, status: &str| {
            let mut job = Job::new(Kind::Install, "phone-aaaa", "Claude", 2);
            job.apk = Some(Apk {
                sha256: "ab".repeat(32),
                size: 10,
                package: package.into(),
                version_code: 1,
                version_name: None,
                min_sdk: None,
                launcher: None,
                file_name: None,
            });
            let id = job.id.clone();
            state.add(job).unwrap();
            state.result("phone-aaaa", &id, status, None, 3).unwrap();
        };
        install(&mut state, "net.x.app", "refused");
        assert!(state.check_target("phone-aaaa", "net.x.app", None).is_err());
        install(&mut state, "net.x.app", "done");
        assert_eq!(state.check_target("phone-aaaa", "net.x.app", None), Ok(()));
        assert_eq!(
            state.check_target("phone-aaaa", "net.x.app", Some("net.x.app/.Main")),
            Ok(())
        );
        assert_eq!(
            state.check_target("phone-aaaa", "net.x.app", Some(".Main")),
            Ok(())
        );
        assert!(
            state
                .check_target("phone-aaaa", "net.x.app", Some("com.bank/.Main"))
                .unwrap_err()
                .starts_with("activity com.bank/.Main is in com.bank, not in net.x.app")
        );
        // Another device does not hold it.
        assert!(state.check_target("phone-bbbb", "net.x.app", None).is_err());
        // A later failed install keeps it, and so do a hello and a reload.
        install(&mut state, "net.x.app", "failed");
        state.hello(hello("phone-aaaa", true), 4);
        assert_eq!(state.device("phone-aaaa").unwrap().installed, ["net.x.app"]);
        let saved = serde_json::to_value(&state).unwrap();
        let loaded: State = serde_json::from_value(saved).unwrap();
        assert_eq!(
            loaded
                .normalize()
                .check_target("phone-aaaa", "net.x.app", None),
            Ok(())
        );
        // A state from before `installed` learns it from its done installs.
        let mut old = state.clone();
        old.devices[0].installed.clear();
        assert_eq!(
            old.normalize().device("phone-aaaa").unwrap().installed,
            ["net.x.app"]
        );
    }

    #[test]
    fn reads_since_and_activities() {
        assert_eq!(parse_since("10m", 3_600_000), Ok(3_000_000));
        assert_eq!(parse_since("2h", 3_600_000), Ok(0));
        assert_eq!(parse_since("1795000000000", 0), Ok(1_795_000_000_000));
        assert_eq!(parse_since("1970-01-01T00:00:01Z", 0), Ok(1000));
        assert!(parse_since("yesterday", 0).is_err());
        assert!(valid_activity(".MainActivity"));
        assert!(valid_activity("net.x.app/.MainActivity"));
        assert!(valid_activity("net.x.app.Settings$Inner"));
        assert!(!valid_activity("net.x/../x"));
        assert!(!valid_activity("a b"));
    }
}
