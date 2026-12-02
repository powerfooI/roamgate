//! YouTube as a source of a call's music, beside Spotify
//! (`voice/voice-youtube.ts`): yt-dlp finds the video (a search or a link)
//! and its audio stream where Roamgate runs, and the voice helper plays
//! that stream's sound into the call's mix as its music (its
//! `call_youtube` op). Spotify and YouTube never play together: the helper
//! pauses the Spotify app when the call's background carries its sound,
//! and the companion's tools stop the video when they start Spotify on
//! the call's music device. A helper from before call_youtube answers it
//! as an unknown op: YouTube then says it needs the new helper.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use regex::Regex;
use roamgate_base::clock::{Clock, SystemClock, timeout};
use serde_json::{Map, Value, json};

pub mod watch;

use crate::config::VoiceConfig;
use crate::helper::{EventSink, VoiceHelper};
use crate::js;

/// The MPRIS bus name prefix of the Spotify app, paused by YouTube.
pub const SPOTIFY_MPRIS: &str = "org.mpris.MediaPlayer2.spotify";
/// How long yt-dlp may take to find a video and its stream.
pub const RESOLVE_MS: u64 = 45_000;
/// How long the helper may take to answer (a start waits for sound).
pub const COMMAND_MS: u64 = 40_000;
/// What a helper without call_youtube makes of it.
pub const NEEDS_HELPER: &str =
    "YouTube needs the new voice helper: the one installed cannot play it";
/// YouTube with no call up.
pub const NO_CALL: &str = "YouTube plays only as a call's music, and no call is up";
/// A video with no Opus audio (only AAC in M4A, which the helper cannot read).
pub const NO_OPUS: &str =
    "this video has no Opus (WebM) audio, only formats the voice helper cannot play (AAC in M4A)";
/// How far into a video a call must have played for its end to keep it
/// to take up again, and how far from its end it must still be.
pub const RESUME_MIN_S: f64 = 30.0;
/// How often a video playing looks for its call's end.
pub const CALL_WATCH_MS: u64 = 2_000;
/// What `play` takes to mean the video a call left.
pub const LAST: &str = "last";
/// Asked for the video a call left, when none was kept.
pub const NOTHING_LEFT: &str = "no video was left playing at the end of a call";
const UPDATE_HINT: &str = "(YouTube may have changed: yt-dlp likely needs an update, `yt-dlp -U`)";

/// A video found: what plays, and the stream the helper reads.
#[derive(Debug, Clone, PartialEq)]
pub struct YoutubeTrack {
    pub title: String,
    /// Its YouTube page.
    pub url: String,
    pub channel: Option<String>,
    /// In seconds; none for a live stream.
    pub duration: Option<f64>,
    /// The audio stream's URL and the HTTP headers it is read with.
    pub stream: String,
    pub headers: Map<String, Value>,
    /// Where it reports what was watched, signed in as the user (with
    /// voice.json's `youtube_account`).
    pub watch: Option<watch::WatchSource>,
}

/// A failure told as is: "the video could not be played: <reason>".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YoutubeError(pub String);

impl std::fmt::Display for YoutubeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for YoutubeError {}

fn error(message: impl Into<String>) -> YoutubeError {
    YoutubeError(message.into())
}

static YOUTUBE_HOSTS: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"^(?:www\.|m\.|music\.)?(?:youtube\.com|youtube-nocookie\.com)$|^youtu\.be$")
        .unwrap()
});

/// The host of an http(s) link, as `new URL(text).hostname` reads it
/// (lowercase, without port or credentials); None when it is not one.
fn link_host(text: &str) -> Option<String> {
    let rest = text.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        format!("[{}]", bracketed.split(']').next()?)
    } else {
        host_port.split(':').next()?.to_owned()
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(host.to_lowercase())
}

/// yt-dlp's target for what was asked: a YouTube link as is, any other
/// words as a search taking the first video. A link elsewhere is refused.
pub fn youtube_target(asked: &str) -> Result<String, YoutubeError> {
    let text = js::trim(asked);
    if text.is_empty() {
        return Err(error("nothing was asked for"));
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let Some(host) = link_host(text) else {
            return Err(error(format!("{text} is not a link")));
        };
        if !YOUTUBE_HOSTS.is_match(&host) {
            return Err(error(format!("{host} is not YouTube")));
        }
        return Ok(text.to_owned());
    }
    Ok(format!("ytsearch1:{text}"))
}

/// yt-dlp's arguments: one video's JSON, its best audio-only stream in
/// WebM with Opus, the only one the voice helper reads.
pub fn yt_dlp_args(command: &[String], target: &str) -> Vec<String> {
    let mut args = command.to_vec();
    args.extend(
        [
            "--dump-json",
            "--no-playlist",
            "--no-warnings",
            "--format",
            "bestaudio[acodec=opus]/bestaudio[ext=webm]",
            "--",
            target,
        ]
        .map(String::from),
    );
    args
}

static ERROR_PREFIX: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"^ERROR:\s*").unwrap());
static EXTRACTOR: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"^\[[^\]]+\]\s*[\w-]+:\s*").unwrap());
static NOT_AVAILABLE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"(?i)requested format is not available").unwrap());
static OUTDATED: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"(?i)\b403\b|forbidden|sign in to confirm|signature|nsig|po token|unable to extract|player response")
        .unwrap()
});

/// Why yt-dlp failed, from what it wrote, with what to do about it.
pub fn yt_dlp_failure(stderr: &str, code: Option<i32>) -> String {
    let line = stderr
        .split('\n')
        .map(js::trim)
        .rfind(|each| each.starts_with("ERROR:"))
        .map(str::to_owned)
        .unwrap_or_else(|| {
            js::trim(js::trim(stderr).split('\n').next_back().unwrap_or("")).to_owned()
        });
    let stripped = ERROR_PREFIX.replace(&line, "");
    let stripped = EXTRACTOR.replace(&stripped, "");
    let mut reason = js::slice16(&stripped, 0, Some(300));
    if reason.is_empty() {
        reason = format!(
            "yt-dlp ended with {}",
            code.map_or("a signal".to_owned(), |c| c.to_string())
        );
    }
    if NOT_AVAILABLE.is_match(&reason) {
        return NO_OPUS.into();
    }
    if OUTDATED.is_match(&reason) {
        format!("{reason} {UPDATE_HINT}")
    } else {
        reason
    }
}

/// The track in yt-dlp's JSON output: its last JSON line.
pub fn parse_yt_dlp(stdout: &str) -> Result<YoutubeTrack, YoutubeError> {
    let Some(line) = stdout
        .split('\n')
        .map(js::trim)
        .rfind(|each| each.starts_with('{'))
    else {
        return Err(error("nothing was found on YouTube"));
    };
    let Ok(Value::Object(video)) = serde_json::from_str::<Value>(line) else {
        return Err(error("yt-dlp's answer could not be read"));
    };
    let stream = video.get("url").and_then(Value::as_str).unwrap_or("");
    if stream.is_empty() {
        return Err(error("the video has no audio stream"));
    }
    if video.get("acodec") != Some(&json!("opus")) && video.get("ext") != Some(&json!("webm")) {
        return Err(error(NO_OPUS));
    }
    let mut headers = Map::new();
    if let Some(Value::Object(given)) = video.get("http_headers") {
        for (key, value) in given {
            if value.is_string() {
                headers.insert(key.clone(), value.clone());
            }
        }
    }
    let text = |key: &str| {
        video
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let or = |a: String, b: String| if a.is_empty() { b } else { a };
    let channel = or(text("channel"), text("uploader"));
    Ok(YoutubeTrack {
        title: or(text("title"), "an untitled video".into()),
        url: or(text("webpage_url"), text("original_url")),
        channel: (!channel.is_empty()).then_some(channel),
        duration: video
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|d| *d > 0.0)
            .map(js::round),
        stream: stream.to_owned(),
        headers,
        watch: None,
    })
}

/// What a command run gave: its exit code (None: a signal) and output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ran {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// What runs yt-dlp: its arguments (program first) and how long it may
/// take; an error when it could not be run.
pub type RunCommand =
    Arc<dyn Fn(Vec<String>, u64) -> BoxFuture<'static, Result<Ran, String>> + Send + Sync>;

/// Runs a local program, killed past `timeout_ms`.
pub fn run_command() -> RunCommand {
    Arc::new(|args: Vec<String>, timeout_ms: u64| {
        Box::pin(async move {
            let (program, rest) = args.split_first().ok_or("no program")?;
            let child = tokio::process::Command::new(program)
                .args(rest)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| e.to_string())?;
            match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
                .await
            {
                Ok(Ok(output)) => Ok(Ran {
                    code: output.status.code(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                }),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Ok(Ran {
                    code: None,
                    stdout: String::new(),
                    stderr: format!(
                        "ERROR: no answer within {} s",
                        js::number_text(timeout_ms as f64 / 1000.0)
                    ),
                }),
            }
        })
    })
}

/// Finds `asked` (words or a YouTube link) with yt-dlp.
pub async fn resolve_youtube(
    asked: &str,
    command: &[String],
    run: &RunCommand,
) -> Result<YoutubeTrack, YoutubeError> {
    resolve_youtube_as(asked, command, run, None).await
}

/// The user's YouTube sign-in yt-dlp reads, to keep their watch position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YoutubeAccount {
    /// `--cookies-from-browser <browser>` (`chrome`, `firefox:profile`...).
    Browser(String),
    /// `--cookies <file>`, a Netscape cookies file.
    Cookies(PathBuf),
}

/// The account and where a browser's cookies are written for the
/// reports (a private directory; the file is removed once read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub account: YoutubeAccount,
    pub jar_dir: PathBuf,
}

/// yt-dlp's arguments signed in: the cookies, and the pages it read
/// (`--dump-pages`), whose player response has the report URLs.
pub fn signed_in_args(account: &YoutubeAccount, jar: &Path) -> Vec<String> {
    let mut args: Vec<String> = match account {
        YoutubeAccount::Browser(browser) => vec![
            "--cookies-from-browser".into(),
            browser.clone(),
            "--cookies".into(),
            jar.to_string_lossy().into_owned(),
        ],
        YoutubeAccount::Cookies(file) => {
            vec!["--cookies".into(), file.to_string_lossy().into_owned()]
        }
    };
    args.extend(["--dump-pages".into(), "--no-quiet".into()]);
    args
}

/// [`resolve_youtube`], signed in when `signed_in` is given: the track
/// then carries where it reports what was watched (none when yt-dlp gave
/// no report URL or no cookie: it plays all the same).
pub async fn resolve_youtube_as(
    asked: &str,
    command: &[String],
    run: &RunCommand,
    signed_in: Option<&SignedIn>,
) -> Result<YoutubeTrack, YoutubeError> {
    let target = youtube_target(asked)?;
    let jar = signed_in.map(|s| s.jar_dir.join(format!("cookies-{}.txt", watch::new_cpn())));
    let mut args = command.to_vec();
    if let (Some(signed_in), Some(jar)) = (signed_in, &jar) {
        let _ = roamgate_base::private::create_private_dir(&signed_in.jar_dir);
        args.extend(signed_in_args(&signed_in.account, jar));
    }
    let args = yt_dlp_args(&args, &target);
    let ran = run(args, RESOLVE_MS).await;
    let cookie_file = match signed_in.map(|s| &s.account) {
        Some(YoutubeAccount::Cookies(file)) => Some(file.clone()),
        Some(YoutubeAccount::Browser(_)) => jar.clone(),
        None => None,
    };
    let cookie = cookie_file
        .and_then(|file| watch::cookie_from_file(&file, jiff::Timestamp::now().as_second()));
    if let (Some(YoutubeAccount::Browser(_)), Some(jar)) = (signed_in.map(|s| &s.account), &jar) {
        let _ = std::fs::remove_file(jar);
    }
    let done = ran.map_err(|message| {
        error(format!(
            "{} could not be run ({message}): install yt-dlp, or set voice.json's yt_dlp",
            command.first().map_or("", String::as_str)
        ))
    })?;
    if done.code != Some(0) {
        return Err(error(yt_dlp_failure(&done.stderr, done.code)));
    }
    let mut track = parse_yt_dlp(&done.stdout)?;
    if signed_in.is_some() {
        track.watch = match (watch::report_urls(&done.stdout), cookie) {
            (Some((playback, watchtime)), Some(cookie)) => Some(watch::WatchSource {
                playback,
                watchtime,
                cookie,
            }),
            _ => {
                crate::server_log::server_log("voice-youtube").warn(
                    "youtube: no watch reports for this video (no report URL or no cookie)",
                    None,
                );
                None
            }
        };
    }
    Ok(track)
}

/// The voice helper as YouTube uses it: call_youtube on the call running,
/// and its events.
pub trait YoutubeHelper: Send + Sync {
    /// Whether a call runs: YouTube plays only in one.
    fn in_call(&self) -> bool;
    /// A call_youtube request to the call running, its music put on first
    /// with `music_on`: the helper's answer, or its error.
    fn call_youtube(
        &self,
        command: Map<String, Value>,
        music_on: bool,
    ) -> BoxFuture<'_, Result<Map<String, Value>, String>>;
    /// Listens to the helper's call_youtube events.
    fn on_youtube(&self, listener: EventSink);
}

impl YoutubeHelper for VoiceHelper {
    fn in_call(&self) -> bool {
        VoiceHelper::in_call(self)
    }

    fn call_youtube(
        &self,
        command: Map<String, Value>,
        music_on: bool,
    ) -> BoxFuture<'_, Result<Map<String, Value>, String>> {
        Box::pin(VoiceHelper::call_youtube(self, command, music_on))
    }

    fn on_youtube(&self, listener: EventSink) {
        VoiceHelper::on_youtube(self, listener);
    }
}

/// Why the helper failed, as the tools tell it.
pub fn helper_failure(message: &str) -> String {
    if message.contains("unknown op call_youtube") {
        return NEEDS_HELPER.into();
    }
    if message == "no call"
        || message.starts_with("no call")
            && !message[7..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
    {
        return NO_CALL.into();
    }
    message.to_owned()
}

/// What YouTube plays, as the companion's tools tell it.
#[derive(Debug, Clone, PartialEq)]
pub struct YoutubeStatus {
    /// playing, paused or stopped.
    pub state: String,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// 0 to 100.
    pub volume: f64,
    /// title, url and channel.
    pub track: Option<(String, String, Option<String>)>,
    /// Why it stopped by itself: the video ended, Spotify started, ...
    pub ended: Option<String>,
    /// Whether starting or resuming it paused the Spotify app.
    pub spotify_paused: bool,
    /// The call's music was put off since: the video is not heard.
    pub music_off: bool,
}

impl YoutubeStatus {
    /// As the tools give it (the TS object, its keys in order).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("state".into(), json!(self.state));
        if let Some(position) = self.position {
            out.insert("position".into(), js::number(position));
        }
        if let Some(duration) = self.duration {
            out.insert("duration".into(), js::number(duration));
        }
        out.insert("volume".into(), js::number(self.volume));
        if let Some((title, url, channel)) = &self.track {
            let mut track = Map::new();
            track.insert("title".into(), json!(title));
            track.insert("url".into(), json!(url));
            if let Some(channel) = channel {
                track.insert("channel".into(), json!(channel));
            }
            out.insert("track".into(), Value::Object(track));
        }
        if let Some(ended) = &self.ended {
            out.insert("ended".into(), json!(ended));
        }
        if self.spotify_paused {
            out.insert("spotifyPaused".into(), json!(true));
        }
        if self.music_off {
            out.insert("musicOff".into(), json!(true));
        }
        Value::Object(out)
    }
}

/// A video a call left playing: where to take it up again, in the next
/// call or in the user's own YouTube (its [`SavedYoutube::link`]).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedYoutube {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Seconds into it.
    pub position: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Epoch milliseconds.
    pub saved_at: i64,
}

/// A video's id in a YouTube link (`watch?v=`, `youtu.be/`, `shorts/`,
/// `live/`, `embed/`).
fn video_id(url: &str) -> Option<String> {
    static ID: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?:[?&]v=|youtu\.be/|/shorts/|/live/|/embed/)([A-Za-z0-9_-]{6,})").unwrap()
    });
    ID.captures(url).map(|caps| caps[1].to_owned())
}

impl SavedYoutube {
    /// Its link at the second it was left (`https://youtu.be/ID?t=123s`),
    /// which opens the YouTube app there.
    pub fn link(&self) -> String {
        let seconds = self.position.max(0.0).floor() as u64;
        match video_id(&self.url) {
            Some(id) => format!("https://youtu.be/{id}?t={seconds}s"),
            None => self.url.clone(),
        }
    }

    /// Where it was left, `m:ss` or `h:mm:ss`.
    pub fn at(&self) -> String {
        let total = self.position.max(0.0).floor() as u64;
        let (h, m, sec) = (total / 3600, total / 60 % 60, total % 60);
        if h > 0 {
            format!("{h}:{m:02}:{sec:02}")
        } else {
            format!("{m}:{sec:02}")
        }
    }

    pub fn read(file: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
    }

    fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            roamgate_base::private::create_private_dir(dir)?;
        }
        let temp = file.with_extension("json.tmp");
        std::fs::write(
            &temp,
            serde_json::to_string_pretty(self).unwrap_or_default(),
        )?;
        roamgate_base::private::set_mode(&temp, 0o600)?;
        std::fs::rename(&temp, file)
    }
}

/// Told when a call's end left a video to take up again (a Web Push with
/// its link).
pub type OnSaved = Arc<dyn Fn(&SavedYoutube) + Send + Sync>;

/// Where a call's end keeps the video it left, and who is told.
#[derive(Clone)]
pub struct YoutubeSaving {
    pub file: PathBuf,
    pub on_saved: Option<OnSaved>,
}

/// The file the video a call left is kept in, in the voice data dir.
pub fn last_youtube_path(voice_data: &Path) -> PathBuf {
    voice_data.join("last-youtube.json")
}

/// The position last read from the helper, when, and whether it moved on.
#[derive(Debug, Clone, Copy)]
struct Heard {
    position: f64,
    monotonic: f64,
    playing: bool,
}

impl Heard {
    fn now(&self, monotonic: f64) -> f64 {
        if self.playing {
            self.position + ((monotonic - self.monotonic) / 1000.0).max(0.0)
        } else {
            self.position
        }
    }
}

#[derive(Default)]
struct PlayerState {
    track: Option<YoutubeTrack>,
    ended: Option<String>,
    paused_spotify: bool,
    heard: Option<Heard>,
    /// The playback's watch reports, signed in.
    sync: Option<watch::WatchSync>,
}

type Sent = (String, Vec<(String, String)>);

impl PlayerState {
    /// The watch-time report of what played up to now, the next span from
    /// `next` (where a seek went; else where it is), the reports ending
    /// with it when `end`.
    fn flush(&mut self, monotonic: f64, next: Option<f64>, end: bool) -> Option<Sent> {
        let position = self.heard.map(|heard| heard.now(monotonic));
        let sent = match (&mut self.sync, position) {
            (Some(sync), Some(position)) => {
                sync.span(position, next.unwrap_or(position), monotonic)
            }
            _ => None,
        };
        if end {
            self.sync = None;
        }
        sent
    }

    /// A playing video's report when it is due.
    fn tick(&mut self, monotonic: f64) -> Option<Sent> {
        let heard = self.heard?;
        if !heard.playing || !self.sync.as_ref()?.due(monotonic) {
            return None;
        }
        self.flush(monotonic, None, false)
    }
}

impl PlayerState {
    fn hear(&mut self, reply: &Map<String, Value>, monotonic: f64) {
        let Some(position) = reply.get("position").and_then(Value::as_f64) else {
            return;
        };
        let playing = match reply.get("state").and_then(Value::as_str) {
            Some(state) => state == "playing",
            None => self.heard.is_none_or(|heard| heard.playing),
        };
        self.heard = Some(Heard {
            position,
            monotonic,
            playing,
        });
    }
}

/// The call ended: what played ended with it, kept to take up again when
/// it was far enough into it (and not near its end).
fn call_gone(
    state: &Mutex<PlayerState>,
    clock: &dyn Clock,
    saving: Option<&YoutubeSaving>,
    report: &watch::Report,
) {
    let (track, heard, last) = {
        let mut state = state.lock().unwrap();
        let Some(track) = state.track.take() else {
            return;
        };
        state.ended = Some("the call ended".into());
        let last = state.flush(clock.monotonic(), None, true);
        (track, state.heard.take(), last)
    };
    if let Some(last) = last {
        watch::send(report, last);
    }
    let (Some(saving), Some(heard)) = (saving, heard) else {
        return;
    };
    let position = heard.now(clock.monotonic());
    let position = match track.duration.filter(|d| *d > 0.0) {
        Some(duration) => position.min(duration),
        None => position,
    };
    if position < RESUME_MIN_S
        || track
            .duration
            .is_some_and(|duration| duration > 0.0 && duration - position < RESUME_MIN_S)
    {
        return;
    }
    let saved = SavedYoutube {
        title: track.title,
        url: track.url,
        channel: track.channel.filter(|c| !c.is_empty()),
        position,
        duration: track.duration.filter(|d| *d > 0.0),
        saved_at: clock.now(),
    };
    let log = crate::server_log::server_log("voice-youtube");
    let mut fields = roamgate_base::log::LogFields::new();
    fields.insert("position".into(), json!(js::round(position)));
    match saved.write(&saving.file) {
        Ok(()) => log.info("youtube kept at the call's end", Some(&fields)),
        Err(error) => log.warn(
            &format!("youtube could not be kept at the call's end: {error}"),
            Some(&fields),
        ),
    }
    if let Some(on_saved) = &saving.on_saved {
        on_saved(&saved);
    }
}

/// Finds what was asked for.
pub type Resolve =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<YoutubeTrack, YoutubeError>> + Send + Sync>;

/// The YouTube player of the companion's tools, driving the helper's
/// call_youtube; each command waits for its answer.
pub struct YoutubePlayer {
    helper: Arc<dyn YoutubeHelper>,
    resolve: Resolve,
    timeout_ms: u64,
    mpris: String,
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<PlayerState>>,
    /// 0 to 1, kept for the next video.
    level: Mutex<f64>,
    /// Where a call's end keeps the video it left.
    saving: Option<YoutubeSaving>,
    /// Whether a task looks for the call's end.
    watching: Arc<AtomicBool>,
    /// Sends the watch reports.
    report: watch::Report,
    /// The same, as the helper's events use it.
    reporting: Arc<Mutex<watch::Report>>,
}

impl YoutubePlayer {
    pub fn new(helper: Arc<dyn YoutubeHelper>, resolve: Resolve) -> Self {
        Self::with(helper, resolve, COMMAND_MS, Arc::new(SystemClock))
    }

    pub fn with(
        helper: Arc<dyn YoutubeHelper>,
        resolve: Resolve,
        timeout_ms: u64,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let state: Arc<Mutex<PlayerState>> = Arc::default();
        let events = state.clone();
        let heard_at = clock.clone();
        let report = watch::http_report();
        let reporting = Arc::new(Mutex::new(report.clone()));
        let event_report = reporting.clone();
        helper.on_youtube(Arc::new(move |event| {
            let report = event_report.lock().unwrap().clone();
            youtube_event(&events, &event, heard_at.monotonic(), &report)
        }));
        Self {
            helper,
            resolve,
            timeout_ms,
            mpris: SPOTIFY_MPRIS.into(),
            clock,
            state,
            level: Mutex::new(1.0),
            saving: None,
            watching: Arc::default(),
            report,
            reporting,
        }
    }

    /// Sends the watch reports with `report` (tests: a fake).
    pub fn with_report(mut self, report: watch::Report) -> Self {
        *self.reporting.lock().unwrap() = report.clone();
        self.report = report;
        self
    }

    fn send_report(&self, sent: Option<Sent>) {
        if let Some(sent) = sent {
            watch::send(&self.report, sent);
        }
    }

    /// What played up to now reported, the next span from `next`.
    fn flush(&self, next: Option<f64>, end: bool) {
        let sent = self
            .state
            .lock()
            .unwrap()
            .flush(self.clock.monotonic(), next, end);
        self.send_report(sent);
    }

    /// Keeps, at a call's end, the video it left (`saving.file`), and
    /// tells `saving.on_saved`.
    pub fn saving(mut self, saving: YoutubeSaving) -> Self {
        self.saving = Some(saving);
        self
    }

    /// Looks for the call's end while a video is there, so the video a
    /// call left is kept even when nothing asks the player again.
    /// and a playing video reports its watch time when due.
    fn watch_call(&self) {
        let syncing = self.state.lock().unwrap().sync.is_some();
        if (self.saving.is_none() && !syncing) || self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let (helper, state, clock, saving, watching, report) = (
            self.helper.clone(),
            self.state.clone(),
            self.clock.clone(),
            self.saving.clone(),
            self.watching.clone(),
            self.report.clone(),
        );
        tokio::spawn(async move {
            loop {
                clock.sleep(Duration::from_millis(CALL_WATCH_MS)).await;
                let due = {
                    let mut state = state.lock().unwrap();
                    if state.track.is_none() {
                        watching.store(false, Ordering::SeqCst);
                        return;
                    }
                    if helper.in_call() {
                        state.tick(clock.monotonic())
                    } else {
                        None
                    }
                };
                if let Some(due) = due {
                    watch::send(&report, due);
                }
                if !helper.in_call() {
                    call_gone(&state, &*clock, saving.as_ref(), &report);
                    watching.store(false, Ordering::SeqCst);
                    return;
                }
            }
        });
    }

    /// The video a call left, if one was kept.
    pub fn last_left(&self) -> Option<SavedYoutube> {
        SavedYoutube::read(&self.saving.as_ref()?.file)
    }

    /// Plays the video a call left from where it was (a few seconds
    /// before), and forgets it.
    pub async fn resume_last(&self) -> Result<YoutubeStatus, YoutubeError> {
        let saved = self.last_left().ok_or_else(|| error(NOTHING_LEFT))?;
        self.play(&saved.url).await?;
        let status = self
            .seek(Some((saved.position - 5.0).max(0.0)), None)
            .await?;
        if let Some(saving) = &self.saving {
            let _ = std::fs::remove_file(&saving.file);
        }
        Ok(status)
    }

    fn level(&self) -> f64 {
        *self.level.lock().unwrap()
    }

    /// Finds `asked` and plays it in the call, its music put on, pausing
    /// Spotify when it plays here; what plays.
    pub async fn play(&self, asked: &str) -> Result<YoutubeStatus, YoutubeError> {
        if js::trim(asked).eq_ignore_ascii_case(LAST) {
            return Box::pin(self.resume_last()).await;
        }
        // A helper that cannot, or no call, is told before yt-dlp runs.
        self.send(json!({"action": "status"}), false).await?;
        let track = (self.resolve)(asked.to_owned()).await?;
        // What played before is reported up to where it was.
        self.flush(None, true);
        let reply = self
            .send(
                json!({
                    "action": "play",
                    "url": track.stream,
                    "headers": track.headers,
                    "volume": js::number(self.level()),
                    "pause_mpris": self.mpris,
                }),
                true,
            )
            .await?;
        {
            let mut state = self.state.lock().unwrap();
            state.track = Some(track);
            state.ended = None;
            state.paused_spotify = reply.get("spotify_paused") == Some(&json!(true));
            state.heard = None;
        }
        let status = self.status(&reply);
        let started = {
            let mut state = self.state.lock().unwrap();
            let source = state.track.as_ref().and_then(|t| t.watch.clone());
            let headers: Vec<(String, String)> = state
                .track
                .as_ref()
                .map(|t| {
                    t.headers
                        .iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            state.sync = source.map(|source| {
                watch::WatchSync::new(
                    source,
                    headers,
                    status.position.unwrap_or(0.0),
                    self.clock.monotonic(),
                )
            });
            state.sync.as_ref().map(watch::WatchSync::started)
        };
        self.send_report(started);
        self.watch_call();
        Ok(status)
    }

    pub async fn pause(&self) -> Result<YoutubeStatus, YoutubeError> {
        self.flush(None, false);
        let reply = self.send(json!({"action": "pause"}), false).await?;
        Ok(self.status(&reply))
    }

    /// Plays again what was paused, pausing Spotify when it plays here.
    pub async fn resume(&self) -> Result<YoutubeStatus, YoutubeError> {
        let reply = self
            .send(json!({"action": "resume", "pause_mpris": self.mpris}), true)
            .await?;
        {
            let mut state = self.state.lock().unwrap();
            state.paused_spotify = reply.get("spotify_paused") == Some(&json!(true));
            let now = self.clock.monotonic();
            if let Some(sync) = state.sync.as_mut() {
                sync.reported_at = now;
            }
        }
        Ok(self.status(&reply))
    }

    /// Stops the video; nothing to do without a call.
    pub async fn stop(&self) -> Result<YoutubeStatus, YoutubeError> {
        if !self.helper.in_call() {
            return Ok(self.gone());
        }
        self.flush(None, true);
        let reply = self.send(json!({"action": "stop"}), false).await?;
        self.state.lock().unwrap().track = None;
        Ok(self.status(&reply))
    }

    /// The video's own volume, 0 to 100 (the call sets the music's level).
    pub async fn volume(&self, percent: f64) -> Result<YoutubeStatus, YoutubeError> {
        let level = percent.clamp(0.0, 100.0) / 100.0;
        *self.level.lock().unwrap() = level;
        if !self.helper.in_call() {
            return Ok(self.gone());
        }
        let reply = self
            .send(
                json!({"action": "volume", "volume": js::number(level)}),
                false,
            )
            .await?;
        Ok(self.status(&reply))
    }

    /// Goes to `position` seconds, or `by` seconds from where it is.
    pub async fn seek(
        &self,
        position: Option<f64>,
        by: Option<f64>,
    ) -> Result<YoutubeStatus, YoutubeError> {
        let position = match position {
            Some(position) => position,
            None => {
                let now = self.send(json!({"action": "status"}), false).await?;
                now.get("position").and_then(Value::as_f64).unwrap_or(0.0) + by.unwrap_or(0.0)
            }
        };
        self.flush(Some(position.max(0.0)), false);
        let reply = self
            .send(
                json!({"action": "seek", "position": js::number(position.max(0.0))}),
                false,
            )
            .await?;
        Ok(self.status(&reply))
    }

    /// What plays now.
    pub async fn now_playing(&self) -> Result<YoutubeStatus, YoutubeError> {
        if !self.helper.in_call() {
            return Ok(self.gone());
        }
        let reply = self.send(json!({"action": "status"}), false).await?;
        Ok(self.status(&reply))
    }

    /// Spotify started: YouTube stops, so they never play together.
    pub async fn spotify_started(&self) {
        if self.state.lock().unwrap().track.is_none() || !self.helper.in_call() {
            return;
        }
        let _ = self.stop().await;
        self.state.lock().unwrap().ended = Some("Spotify started playing".into());
    }

    /// No call: whatever played ended with it (kept to take up again).
    fn gone(&self) -> YoutubeStatus {
        call_gone(
            &self.state,
            &*self.clock,
            self.saving.as_ref(),
            &self.report,
        );
        self.status(&Map::new())
    }

    fn status(&self, reply: &Map<String, Value>) -> YoutubeStatus {
        let state_name = reply
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("stopped")
            .to_owned();
        let stopped = state_name == "stopped";
        let mut state = self.state.lock().unwrap();
        if !stopped {
            state.hear(reply, self.clock.monotonic());
        }
        // The helper lost it (its call was made again after a restart).
        if stopped && state.track.take().is_some() && state.ended.is_none() {
            state.ended = Some("the call's audio restarted".into());
        }
        let track = state.track.as_ref().filter(|_| !stopped);
        YoutubeStatus {
            position: reply.get("position").and_then(Value::as_f64),
            duration: reply
                .get("duration")
                .and_then(Value::as_f64)
                .or_else(|| track.and_then(|t| t.duration).filter(|d| *d != 0.0)),
            volume: js::round(self.level() * 100.0),
            track: track.map(|t| {
                (
                    t.title.clone(),
                    t.url.clone(),
                    t.channel.clone().filter(|c| !c.is_empty()),
                )
            }),
            ended: if stopped { state.ended.clone() } else { None },
            spotify_paused: state.paused_spotify && state_name == "playing",
            music_off: reply.get("music_muted") == Some(&json!(true)) && !stopped,
            state: state_name,
        }
    }

    /// A call_youtube request; `music_on`: the call's music put on first.
    async fn send(
        &self,
        command: Value,
        music_on: bool,
    ) -> Result<Map<String, Value>, YoutubeError> {
        let Value::Object(command) = command else {
            unreachable!("commands are objects")
        };
        let asked = self.helper.call_youtube(command, music_on);
        match timeout(&*self.clock, Duration::from_millis(self.timeout_ms), asked).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(message)) => Err(error(helper_failure(&message))),
            Err(_) => Err(error(helper_failure("the voice helper did not answer"))),
        }
    }
}

/// The helper's call_youtube events: a video stopping by itself.
fn youtube_event(
    state: &Mutex<PlayerState>,
    event: &Map<String, Value>,
    monotonic: f64,
    report: &watch::Report,
) {
    let log = crate::server_log::server_log("voice-youtube");
    if event.get("state") == Some(&json!("playing")) {
        state.lock().unwrap().hear(event, monotonic);
        let mut fields = roamgate_base::log::LogFields::new();
        if let Some(duration) = event.get("duration") {
            fields.insert("duration".into(), duration.clone());
        }
        log.info("youtube plays", Some(&fields));
        return;
    }
    if event.get("state") != Some(&json!("stopped")) {
        return;
    }
    let ended = match event.get("why").and_then(Value::as_str) {
        Some("ended") => "the video ended".to_owned(),
        Some("spotify") => "Spotify started playing".to_owned(),
        _ => event
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("it stopped")
            .to_owned(),
    };
    let mut fields = roamgate_base::log::LogFields::new();
    fields.insert("reason".into(), json!(ended));
    log.info("youtube stopped", Some(&fields));
    let mut state = state.lock().unwrap();
    if let Some(last) = state.flush(monotonic, None, true) {
        watch::send(report, last);
    }
    state.ended = Some(ended);
    state.track = None;
}

/// voice.json's YouTube: the yt-dlp command; None when it is off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YoutubeConfig {
    pub yt_dlp: Vec<String>,
    /// voice.json's `youtube_account`: the user's sign-in, to keep their
    /// watch position (off when unset).
    pub account: Option<YoutubeAccount>,
}

/// voice.json's `youtube_account`: `{"browser": "chrome"}` (yt-dlp's
/// `--cookies-from-browser`) or `{"cookies": "/path/cookies.txt"}`.
pub fn youtube_account(value: Option<&Value>) -> Option<YoutubeAccount> {
    let value = value?.as_object()?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(js::trim)
            .filter(|text| !text.is_empty())
    };
    if let Some(browser) = text("browser") {
        return Some(YoutubeAccount::Browser(browser.to_owned()));
    }
    text("cookies").map(|file| YoutubeAccount::Cookies(PathBuf::from(file)))
}

/// Whether the companion has YouTube for a call's music, and how: with
/// call_background set, unless `youtube` is false. The keys of the player
/// YouTube had before the helper played it are ignored.
pub fn youtube_config(config: &VoiceConfig) -> Option<YoutubeConfig> {
    if config.get("youtube") == Some(&json!(false))
        || config
            .str("call_background")
            .map(js::trim)
            .unwrap_or("")
            .is_empty()
    {
        return None;
    }
    let yt_dlp = config.strings("yt_dlp").filter(|list| !list.is_empty());
    Some(YoutubeConfig {
        yt_dlp: yt_dlp.unwrap_or_else(|| vec!["yt-dlp".into()]),
        account: youtube_account(config.get("youtube_account")),
    })
}

#[cfg(test)]
mod tests;
