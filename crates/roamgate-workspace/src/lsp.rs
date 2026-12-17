//! The file viewer's language servers (`lsp.*`): go to definition, find
//! references, hover and workspace symbols for a file of a workspace's
//! checkout, answered by the language server of its project on the machine
//! that holds the checkout (this one, or an SSH host; a node's checkouts
//! are its own server's). The server is picked by the file's language and
//! its project's markers ([`pick`]), started through `lspmux client` when
//! the host has lspmux configured (one server per project shared with the
//! editors; never started without it there, a missing or stopped lspmux is
//! the failure shown) or directly on a host without lspmux, and stopped
//! after [`IDLE_TIMEOUT`] without a request.
//!
//! The browser handler also requires explicit operator trust for each
//! checkout before making any request to this relay: a local checkout
//! listed in [`LSP_TRUSTED_CHECKOUTS_ENV`], an SSH host's checkout listed
//! for that host in [`LSP_TRUSTED_SSH_CHECKOUTS_ENV`] (both paths resolved
//! on the host, [`trusted_ssh_target`]). File access alone does not grant
//! permission to run a language server.
//!
//! A review's diff asks with `root` (the repository its diff is of, when
//! not the workspace's own checkout) and `text`: the line it shows at the
//! position. The server's file must have that text at that line, else the
//! place is not known to the server and nothing is asked (the review shows
//! another version than the checkout's there). `lsp.status` with `head`
//! adds the checkout's HEAD, for the review to tell whether it shows it.

pub mod pick;
pub mod session;
pub mod uri;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use roamgate_exec::quote::shell_quote;
use roamgate_exec::ssh::command::{SSH_NONINTERACTIVE_ARGS, validate_ssh_destination};
use roamgate_git::Invocation;
use serde_json::{Value, json};

use crate::connection::{RpcResult, WorkspaceConnection, WorkspaceError};
use pick::{Choice, Facts};
use session::{LspError, Phase, Session, Transport};

/// The browser RPCs of the language servers.
pub const RPC_METHODS: &[&str] = &[
    "lsp.status",
    "lsp.definition",
    "lsp.references",
    "lsp.hover",
    "lsp.symbols",
];

/// A server with no request for this long is stopped.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often idle servers are looked for.
const REAP_EVERY: Duration = Duration::from_secs(30);
/// How long a request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a file's choice of server is kept before its host is probed
/// again.
const CHOICE_TTL: Duration = Duration::from_secs(120);
/// A failed server is not restarted before this.
const RETRY_AFTER: Duration = Duration::from_secs(20);
/// The most locations and symbols answered.
const MAX_RESULTS: usize = 500;
/// A location's line of text, cut.
const MAX_LINE_TEXT: usize = 240;
/// The largest file synced to a server.
const MAX_SYNC_BYTES: u64 = 8 * 1024 * 1024;
/// How long the SSH probe may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
/// `ROAMGATE_LSP_PATH`: directories searched for language servers before
/// `PATH` (tests point it at a fake server).
pub const LSP_PATH_ENV: &str = "ROAMGATE_LSP_PATH";

/// Exact local checkouts authorized to run language servers.
pub const LSP_TRUSTED_CHECKOUTS_ENV: &str = "ROAMGATE_LSP_TRUSTED_CHECKOUTS";

/// Exact SSH checkouts authorized to run language servers on their host:
/// `HOST:/absolute/path` entries separated by `;`, `HOST` being the SSH
/// profile's destination as written there.
pub const LSP_TRUSTED_SSH_CHECKOUTS_ENV: &str = "ROAMGATE_LSP_TRUSTED_SSH_CHECKOUTS";

/// Starts a server's process for a [`Choice`] on a host (None: here).
pub trait Spawner: Send + Sync {
    fn spawn(&self, host: Option<&str>, choice: &Choice) -> Result<Transport, String>;
}

/// Real processes: the argv here, or `ssh <host> 'cd <root> && exec ...'`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessSpawner;

impl Spawner for ProcessSpawner {
    fn spawn(&self, host: Option<&str>, choice: &Choice) -> Result<Transport, String> {
        let argv = choice.argv();
        let mut command = match host {
            None => {
                let mut command = tokio::process::Command::new(&argv[0]);
                command.args(&argv[1..]).current_dir(&choice.root);
                command
            }
            Some(host) => {
                let destination = validate_ssh_destination(host)
                    .map_err(|_| format!("invalid SSH destination {host}"))?;
                let words: Vec<String> = argv.iter().map(|arg| shell_quote(arg)).collect();
                let remote = format!(
                    "cd {} && exec {}",
                    shell_quote(&choice.root),
                    words.join(" ")
                );
                let mut command = tokio::process::Command::new("ssh");
                command
                    .args(SSH_NONINTERACTIVE_ARGS)
                    .arg("--")
                    .arg(destination)
                    .arg(remote);
                command
            }
        };
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|error| format!("{}: {error}", argv[0]))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take();
        let child = Arc::new(Mutex::new(Some(child)));
        // Reap it when it ends on its own.
        let waited = child.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let mut slot = waited.lock().unwrap();
                match slot.as_mut().map(tokio::process::Child::try_wait) {
                    Some(Ok(None)) => {}
                    _ => {
                        slot.take();
                        return;
                    }
                }
            }
        });
        Ok(Transport {
            reader: Box::new(stdout),
            writer: Box::new(stdin),
            stderr: stderr.map(|e| Box::new(e) as Box<dyn tokio::io::AsyncRead + Send + Unpin>),
            kill: Some(Box::new(move || {
                if let Some(mut child) = child.lock().unwrap().take() {
                    let _ = child.start_kill();
                    tokio::spawn(async move {
                        let _ = child.wait().await;
                    });
                }
            })),
        })
    }
}

/// What a probe needs to know of the host beyond the paths.
#[derive(Debug, Clone, Default)]
pub struct ProbeEnv {
    /// `ROAMGATE_LSP_PATH`.
    pub extra_path: Option<String>,
    /// This machine's `PATH`.
    pub path: Option<String>,
    /// This machine's home.
    pub home: String,
}

struct Running {
    session: Arc<Session>,
    choice: Choice,
    started: Instant,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Running>,
    choices: HashMap<String, (Instant, Result<Choice, String>)>,
    reaping: bool,
}

struct Inner {
    state: Mutex<State>,
    spawner: Arc<dyn Spawner>,
    idle: Duration,
}

/// The language servers a connection runs for its viewers.
#[derive(Clone)]
pub struct Relay(Arc<Inner>);

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay").finish_non_exhaustive()
    }
}

impl Default for Relay {
    fn default() -> Self {
        Self::new(Arc::new(ProcessSpawner), IDLE_TIMEOUT)
    }
}

fn host_key(host: Option<&str>) -> String {
    host.unwrap_or("").to_owned()
}

fn error(message: impl Into<String>) -> WorkspaceError {
    WorkspaceError::new(message)
}

fn lsp_error(error: LspError) -> WorkspaceError {
    if error.is_busy() {
        return WorkspaceError::new("the language server is still indexing; try again shortly");
    }
    WorkspaceError::new(error.message)
}

/// A file the viewer asks about: where it is on its host.
#[derive(Debug, Clone)]
pub struct Target {
    /// The checkout as the host resolves it (its real path here).
    pub checkout: String,
    /// The file's absolute path on the host.
    pub file: String,
}

impl Target {
    /// A path as the viewer opens it: relative inside the checkout,
    /// absolute outside.
    pub fn display(&self, path: &str) -> String {
        let checkout = self.checkout.trim_end_matches('/');
        if checkout.is_empty() {
            return path.to_owned();
        }
        match path.strip_prefix(checkout) {
            Some("") => String::new(),
            Some(rest) if rest.starts_with('/') => rest[1..].to_owned(),
            _ => path.to_owned(),
        }
    }
}

/// The file `requested` (relative to the checkout or absolute) of this
/// machine's `checkout`, refused outside it.
pub fn local_target(checkout: &str, requested: &str) -> Result<Target, WorkspaceError> {
    let root = std::fs::canonicalize(checkout)
        .map_err(|e| error(format!("cannot read the checkout {checkout}: {e}")))?;
    let wanted = if requested.starts_with('/') || Path::new(requested).is_absolute() {
        Path::new(requested).to_path_buf()
    } else {
        root.join(requested)
    };
    let file = std::fs::canonicalize(&wanted)
        .map_err(|e| error(format!("cannot read {requested}: {e}")))?;
    if !file.starts_with(&root) || file == root {
        return Err(error("the file is outside the workspace's checkout"));
    }
    let text = |p: &Path| p.to_string_lossy().replace('\\', "/");
    Ok(Target {
        checkout: text(&root),
        file: text(&file),
    })
}

/// Resolve the operator's absolute paths, but do not inherit trust from a parent checkout.
pub(crate) fn trusted_local_checkout(allowlist: &str, checkout: &str) -> bool {
    std::env::split_paths(allowlist)
        .filter(|path| path.is_absolute())
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .any(|path| path.to_string_lossy().replace('\\', "/") == checkout)
}

/// The absolute paths `allowlist` ([`LSP_TRUSTED_SSH_CHECKOUTS_ENV`])
/// lists for the SSH destination `host`, exactly as written: an entry for
/// another destination, with a relative path, or not of the
/// `HOST:/absolute/path` form is left out. A destination never holds a
/// `:`, so the first one ends it.
pub(crate) fn trusted_ssh_entries(allowlist: &str, host: &str) -> Vec<String> {
    allowlist
        .split(';')
        .map(str::trim)
        .filter_map(|entry| {
            let (name, path) = entry.split_once(':')?;
            let listed = name == host
                && validate_ssh_destination(name).is_ok()
                && path.starts_with('/')
                && !path.contains(['\0', '\n']);
            listed.then(|| path.to_owned())
        })
        .collect()
}

/// One SSH command resolving, on the host, the checkout, the file's
/// directory and every listed path (`cd -P` then `pwd -P`: every link
/// followed). Each answer is a tag and a path ended by NUL, so no name
/// can pass for another answer: `C` the checkout, `F` the file (a regular
/// file, not a link), `T` a listed path. What cannot be resolved is
/// left out.
pub fn trust_script(lexical: &Target, entries: &[String]) -> String {
    // A sentinel keeps command substitution from trimming bytes in the path.
    let quoted: Vec<String> = entries.iter().map(|entry| shell_quote(entry)).collect();
    let mut script = format!(
        "physical() {{ r=$(pwd -P && printf '.') || return; r=${{r%?}}; r=${{r%?}}; }}; \
         real() {{ (cd -P -- \"$1\" 2>/dev/null && physical && printf '%s%s\\0' \"$2\" \"$r\"); }}; \
         real {} C; \
         f={}; b=${{f##*/}}; d=${{f%/*}}; \
         (cd -P -- \"${{d:-/}}\" 2>/dev/null && physical && [ -f \"./$b\" ] && [ ! -L \"./$b\" ] && \
         printf 'F%s/%s\\0' \"${{r%/}}\" \"$b\"); ",
        shell_quote(&lexical.checkout),
        shell_quote(&lexical.file),
    );
    if !quoted.is_empty() {
        script.push_str(&format!(
            "for p in {}; do real \"$p\" T; done; ",
            quoted.join(" ")
        ));
    }
    script.push_str("true");
    script
}

/// [`trust_script`]'s answers: the target on the host's real paths when
/// its resolved checkout is exactly one of the resolved listed paths
/// (None: not trusted, a parent or child of a listed path included).
pub fn trusted_from_resolution(
    output: &str,
    requested: &str,
) -> Result<Option<Target>, WorkspaceError> {
    if !output.is_empty() && !output.ends_with('\0') {
        return Err(error("incomplete SSH path resolution"));
    }
    let (mut checkout, mut file, mut trusted) = (None, None, Vec::new());
    for answer in output.split('\0') {
        let (Some(tag), Some(path)) = (answer.get(..1), answer.get(1..)) else {
            continue;
        };
        if !path.starts_with('/') || path.contains(['\n', '\u{FFFD}']) {
            continue;
        }
        match tag {
            "C" if checkout.is_none() => checkout = Some(path.to_owned()),
            "F" if file.is_none() => file = Some(path.to_owned()),
            "C" | "F" => return Err(error("ambiguous SSH path resolution")),
            "T" => trusted.push(path),
            _ => {}
        }
    }
    let Some(checkout) = checkout else {
        return Err(error("cannot read the checkout"));
    };
    let Some(file) = file else {
        return Err(error(format!("cannot read {requested}")));
    };
    if file == checkout || !file.starts_with(&format!("{}/", checkout.trim_end_matches('/'))) {
        return Err(error("the file is outside the workspace's checkout"));
    }
    Ok(trusted
        .contains(&checkout.as_str())
        .then_some(Target { checkout, file }))
}

/// The file `requested` of the SSH host's `checkout` when that checkout is
/// listed for the host: both resolved on the host in one SSH command,
/// never compared by their words (None: not trusted).
pub async fn trusted_ssh_target(
    conn: &WorkspaceConnection,
    host: &str,
    checkout: &str,
    requested: &str,
    entries: &[String],
) -> Result<Option<Target>, WorkspaceError> {
    let lexical = remote_target(checkout, requested)?;
    let ran = conn
        .git
        .run(
            Invocation::ssh_read(host, &trust_script(&lexical, entries), Some("lsp")),
            PROBE_TIMEOUT,
        )
        .await
        .map_err(|e| error(e.0))?;
    trusted_from_resolution(&ran.stdout, requested)
}

/// [`local_target`] on an SSH host: by the path's words alone (a sanitized
/// path has no `..`).
pub fn remote_target(checkout: &str, requested: &str) -> Result<Target, WorkspaceError> {
    let checkout = checkout.trim_end_matches('/').to_owned();
    let file = if requested.starts_with('/') {
        requested.to_owned()
    } else {
        format!("{checkout}/{requested}")
    };
    if !file.starts_with(&format!("{checkout}/")) {
        return Err(error("the file is outside the workspace's checkout"));
    }
    Ok(Target { checkout, file })
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// The directories this machine's programs are looked for in.
fn search_dirs(env: &ProbeEnv) -> Vec<String> {
    let separator = if cfg!(windows) { ';' } else { ':' };
    let mut dirs: Vec<String> = Vec::new();
    for list in [env.extra_path.as_deref(), env.path.as_deref()]
        .into_iter()
        .flatten()
    {
        dirs.extend(
            list.split(separator)
                .filter(|d| !d.is_empty())
                .map(str::to_owned),
        );
    }
    if !env.home.is_empty() {
        dirs.push(format!("{}/.local/bin", env.home));
        dirs.push(format!("{}/.cargo/bin", env.home));
    }
    dirs.extend(["/usr/local/bin".to_owned(), "/usr/bin".to_owned()]);
    dirs
}

fn find_program(dirs: &[String], name: &str) -> Option<String> {
    let names: Vec<String> = if cfg!(windows) {
        vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            name.to_owned(),
        ]
    } else {
        vec![name.to_owned()]
    };
    dirs.iter().find_map(|dir| {
        names.iter().find_map(|name| {
            let path = Path::new(dir).join(name);
            is_executable(&path).then(|| path.to_string_lossy().into_owned())
        })
    })
}

/// The socket lspmux's configuration connects to, when it names one.
fn lspmux_socket(config: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "connect")
            .then(|| value.trim().trim_matches('"').to_owned())
            .filter(|socket| socket.starts_with('/'))
    })
}

/// lspmux for a host whose configuration is there: its path, or why it
/// cannot front a server (Err). None: lspmux is not configured.
fn lspmux_of(
    configured: bool,
    binary: Option<String>,
    missing_socket: Option<&str>,
) -> Option<Result<String, String>> {
    if !configured {
        return None;
    }
    Some(match (binary, missing_socket) {
        (None, _) => Err("lspmux is configured but not installed".into()),
        (Some(_), Some(socket)) => Err(format!("lspmux is not running (no socket at {socket})")),
        (Some(path), None) => Ok(path),
    })
}

/// Sets `facts`' lspmux from what was found.
fn apply_lspmux(facts: &mut Facts, found: Option<Result<String, String>>) {
    match found {
        Some(Ok(path)) => facts.lspmux = Some(path),
        Some(Err(problem)) => facts.lspmux_problem = Some(problem),
        None => {}
    }
}

fn declares_cargo_workspace(text: &str) -> bool {
    text.lines().any(|line| line.trim() == "[workspace]")
}

/// This machine's facts for `target`.
pub fn probe_local(target: &Target, env: &ProbeEnv) -> Facts {
    let mut facts = Facts::default();
    if let Some((spec, _)) = pick::language_of(&target.file) {
        for candidate in pick::candidates(&spec, &target.checkout, &target.file) {
            if Path::new(&candidate).exists() {
                if candidate.ends_with("/Cargo.toml")
                    && std::fs::read_to_string(&candidate)
                        .is_ok_and(|text| declares_cargo_workspace(&text))
                {
                    facts.cargo_workspaces.insert(candidate.clone());
                }
                facts.existing.insert(candidate);
            }
        }
    }
    let dirs = search_dirs(env);
    for name in pick::program_names() {
        if let Some(path) = find_program(&dirs, name) {
            facts.binaries.insert(name.to_owned(), path);
        }
    }
    let binary = facts.binaries.remove("lspmux");
    let config = std::fs::read_to_string(Path::new(&env.home).join(".config/lspmux/config.toml"));
    let missing = config
        .as_deref()
        .ok()
        .and_then(lspmux_socket)
        .filter(|socket| !Path::new(socket).exists());
    let found = lspmux_of(config.is_ok(), binary, missing.as_deref());
    apply_lspmux(&mut facts, found);
    facts
}

/// The one command that probes an SSH host for `target`.
pub fn probe_script(target: &Target) -> String {
    let candidates = pick::language_of(&target.file)
        .map(|(spec, _)| pick::candidates(&spec, &target.checkout, &target.file))
        .unwrap_or_default();
    let quoted = |items: &[String]| -> String {
        items
            .iter()
            .map(|item| shell_quote(item))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let cargo: Vec<String> = candidates
        .iter()
        .filter(|c| c.ends_with("/Cargo.toml"))
        .cloned()
        .collect();
    let names: Vec<String> = pick::program_names()
        .iter()
        .map(|n| (*n).to_owned())
        .collect();
    let mut script = String::new();
    if !candidates.is_empty() {
        script.push_str(&format!(
            "for p in {}; do [ -e \"$p\" ] && printf 'E %s\\n' \"$p\"; done; ",
            quoted(&candidates)
        ));
    }
    if !cargo.is_empty() {
        script.push_str(&format!(
            "for p in {}; do [ -f \"$p\" ] && grep -qx '[[:space:]]*\\[workspace\\][[:space:]]*' \"$p\" 2>/dev/null && printf 'W %s\\n' \"$p\"; done; ",
            quoted(&cargo)
        ));
    }
    script.push_str("PATH=\"$PATH:$HOME/.local/bin:$HOME/.cargo/bin\"; ");
    script.push_str(&format!(
        "for b in {}; do c=$(command -v \"$b\" 2>/dev/null) && printf 'B %s %s\\n' \"$b\" \"$c\"; done; ",
        quoted(&names)
    ));
    script.push_str(
        "m=\"$HOME/.config/lspmux/config.toml\"; if [ -f \"$m\" ]; then printf 'M\\n'; \
         s=$(sed -n 's/^[[:space:]]*connect[[:space:]]*=[[:space:]]*\"\\{0,1\\}\\([^\"]*\\)\"\\{0,1\\}.*/\\1/p' \"$m\" | head -n 1); \
         case \"$s\" in /*) [ -e \"$s\" ] || printf 'S %s\\n' \"$s\";; esac; fi; true",
    );
    script
}

/// The facts of [`probe_script`]'s output.
pub fn parse_probe(output: &str) -> Facts {
    let mut facts = Facts::default();
    let mut lspmux_configured = false;
    let mut missing_socket = None;
    for line in output.lines() {
        if let Some(path) = line.strip_prefix("E ") {
            facts.existing.insert(path.to_owned());
        } else if let Some(path) = line.strip_prefix("W ") {
            facts.cargo_workspaces.insert(path.to_owned());
        } else if let Some(rest) = line.strip_prefix("B ") {
            if let Some((name, path)) = rest.split_once(' ')
                && path.starts_with('/')
            {
                facts.binaries.insert(name.to_owned(), path.to_owned());
            }
        } else if line == "M" {
            lspmux_configured = true;
        } else if let Some(socket) = line.strip_prefix("S ") {
            missing_socket = Some(socket.to_owned());
        }
    }
    let binary = facts.binaries.remove("lspmux");
    let found = lspmux_of(lspmux_configured, binary, missing_socket.as_deref());
    apply_lspmux(&mut facts, found);
    facts
}

/// Why a position of a review's diff is not asked: its line differs from
/// the server's file there.
pub const NOT_KNOWN: &str =
    "this place is not known to the language server: its file differs from the review here";

/// The line `params` shows at its position (`text`), when it gives one:
/// the file's line there must be that text, ignoring a carriage return.
pub fn check_shown_line(params: &Value, text: &str) -> Result<(), WorkspaceError> {
    let Some(shown) = params.get("text").and_then(Value::as_str) else {
        return Ok(());
    };
    let line = params
        .get("line")
        .and_then(Value::as_u64)
        .and_then(|line| usize::try_from(line).ok());
    let found = line
        .and_then(|line| text.split('\n').nth(line))
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    if found == Some(shown.strip_suffix('\r').unwrap_or(shown)) {
        Ok(())
    } else {
        Err(error(NOT_KNOWN))
    }
}

/// A position the viewer asks at.
fn position(params: &Value) -> Result<Value, WorkspaceError> {
    let number = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_u64)
            .filter(|n| *n <= u64::from(u32::MAX))
            .ok_or_else(|| error(format!("lsp needs a {key}")))
    };
    Ok(json!({ "line": number("line")?, "character": number("character")? }))
}

fn kind_name(kind: u64) -> &'static str {
    const NAMES: [&str; 26] = [
        "file",
        "module",
        "namespace",
        "package",
        "class",
        "method",
        "property",
        "field",
        "constructor",
        "enum",
        "interface",
        "function",
        "variable",
        "constant",
        "string",
        "number",
        "boolean",
        "array",
        "object",
        "key",
        "null",
        "enum_member",
        "struct",
        "event",
        "operator",
        "type_parameter",
    ];
    usize::try_from(kind)
        .ok()
        .and_then(|k| k.checked_sub(1))
        .and_then(|k| NAMES.get(k))
        .copied()
        .unwrap_or("symbol")
}

/// A server's location as (absolute path, range); None for a URI that is
/// no file of the host.
fn location_of(value: &Value) -> Option<(String, Value)> {
    let (uri, range) = if let Some(uri) = value.get("targetUri") {
        (
            uri,
            value
                .get("targetSelectionRange")
                .or_else(|| value.get("targetRange"))?,
        )
    } else {
        (value.get("uri")?, value.get("range")?)
    };
    let path = uri::uri_to_path(uri.as_str()?)?;
    Some((path, range.clone()))
}

/// Every location of a definition or references answer (a Location, a
/// list of them, or LocationLinks).
pub fn locations_of(result: &Value) -> Vec<(String, Value)> {
    match result {
        Value::Array(items) => items.iter().filter_map(location_of).collect(),
        Value::Object(_) => location_of(result).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// A hover's contents as one text: Markdown unless the server says plain.
pub fn hover_text(result: &Value) -> Option<(String, &'static str)> {
    fn marked(value: &Value) -> Option<String> {
        match value {
            Value::String(text) => Some(text.clone()),
            Value::Object(map) => {
                let text = map.get("value")?.as_str()?;
                Some(match map.get("language").and_then(Value::as_str) {
                    Some(language) => format!("```{language}\n{text}\n```"),
                    None => text.to_owned(),
                })
            }
            _ => None,
        }
    }
    let contents = result.get("contents")?;
    let (text, kind) = match contents {
        Value::Array(items) => (
            items
                .iter()
                .filter_map(marked)
                .collect::<Vec<_>>()
                .join("\n\n---\n\n"),
            "markdown",
        ),
        Value::Object(map) if map.contains_key("kind") => (
            map.get("value")?.as_str()?.to_owned(),
            if map.get("kind").and_then(Value::as_str) == Some("plaintext") {
                "plaintext"
            } else {
                "markdown"
            },
        ),
        other => (marked(other)?, "markdown"),
    };
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some((text, kind))
}

fn range_json(range: &Value) -> Value {
    let at = |side: &str, key: &str| {
        range
            .get(side)
            .and_then(|p| p.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    json!({
        "line": at("start", "line"),
        "character": at("start", "character"),
        "end_line": at("end", "line"),
        "end_character": at("end", "character"),
    })
}

/// The lines of text of local locations, by file.
fn local_lines(
    paths: &BTreeSet<String>,
    wanted: &BTreeMap<String, BTreeSet<u64>>,
) -> HashMap<(String, u64), String> {
    let mut out = HashMap::new();
    for path in paths {
        let Some(lines) = wanted.get(path) else {
            continue;
        };
        let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_SYNC_BYTES);
        let Some(text) = small.then(|| std::fs::read_to_string(path).ok()).flatten() else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let number = number as u64;
            if lines.contains(&number) {
                let mut line = line.trim().to_owned();
                if line.len() > MAX_LINE_TEXT {
                    let mut cut = MAX_LINE_TEXT;
                    while !line.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    line.truncate(cut);
                }
                out.insert((path.clone(), number), line);
            }
        }
    }
    out
}

impl Relay {
    pub fn new(spawner: Arc<dyn Spawner>, idle: Duration) -> Self {
        Self(Arc::new(Inner {
            state: Mutex::new(State::default()),
            spawner,
            idle,
        }))
    }

    /// The servers running, for tests and status.
    pub fn running(&self) -> usize {
        self.0.state.lock().unwrap().sessions.len()
    }

    /// The cached choice for a file, or a probe of its host.
    async fn choice(
        &self,
        conn: &WorkspaceConnection,
        target: &Target,
        env: &ProbeEnv,
    ) -> Result<Choice, String> {
        let key = format!("{}\0{}", host_key(conn.ssh_host()), target.file);
        if let Some((at, choice)) = self.0.state.lock().unwrap().choices.get(&key)
            && at.elapsed() < CHOICE_TTL
        {
            return choice.clone();
        }
        let facts = match conn.ssh_host() {
            None => {
                let (target, env) = (target.clone(), env.clone());
                tokio::task::spawn_blocking(move || probe_local(&target, &env))
                    .await
                    .map_err(|e| e.to_string())?
            }
            Some(host) => {
                let script = probe_script(target);
                let ran = conn
                    .git
                    .run(
                        Invocation::ssh_read(host, &script, Some("lsp")),
                        PROBE_TIMEOUT,
                    )
                    .await
                    .map_err(|e| e.0)?;
                parse_probe(&ran.stdout)
            }
        };
        let choice = pick::choose(&target.checkout, &target.file, &facts);
        // A stopped lspmux is probed again at once: started, it is used.
        if !choice.as_ref().is_ok_and(|c| c.lspmux_problem.is_some()) {
            self.0
                .state
                .lock()
                .unwrap()
                .choices
                .insert(key, (Instant::now(), choice.clone()));
        }
        choice
    }

    /// The running session for a choice, started when there is none (or
    /// its last one failed a while ago).
    fn session(&self, host: Option<&str>, choice: &Choice) -> Result<Arc<Session>, String> {
        let key = format!("{}\0{}", host_key(host), choice.key());
        if let Some(problem) = &choice.lspmux_problem {
            return Err(problem.clone());
        }
        let mut state = self.0.state.lock().unwrap();
        if let Some(running) = state.sessions.get(&key) {
            let failed = matches!(running.session.phase(), Phase::Failed(_));
            if !failed || running.started.elapsed() < RETRY_AFTER {
                running.session.touch();
                return Ok(running.session.clone());
            }
            // Started again as it was: through lspmux when the host has it,
            // never without it.
            state.sessions.remove(&key);
        }
        let choice = choice.clone();
        let transport = self.0.spawner.spawn(host, &choice)?;
        let session = Session::start(transport, &choice.root, choice.server);
        state.sessions.insert(
            key,
            Running {
                session: session.clone(),
                choice,
                started: Instant::now(),
            },
        );
        if !state.reaping {
            state.reaping = true;
            let weak = Arc::downgrade(&self.0);
            tokio::spawn(reap(weak));
        }
        Ok(session)
    }

    /// The session for a target, its document synced (and its text).
    async fn synced(
        &self,
        conn: &WorkspaceConnection,
        target: &Target,
        env: &ProbeEnv,
    ) -> Result<(Arc<Session>, String), WorkspaceError> {
        let choice = self.choice(conn, target, env).await.map_err(error)?;
        let session = self.session(conn.ssh_host(), &choice).map_err(error)?;
        session.ready(REQUEST_TIMEOUT).await.map_err(lsp_error)?;
        let text = read_text(conn, target).await?;
        let language = pick::language_of(&target.file).map_or("plaintext", |(_, id)| id);
        session
            .sync(&target.file, language, &text)
            .await
            .map_err(lsp_error)?;
        Ok((session, text))
    }

    /// A request, tried again while the server says it is busy indexing.
    async fn ask(session: &Session, method: &str, params: Value) -> Result<Value, WorkspaceError> {
        let mut tries = 0;
        loop {
            match session
                .request(method, params.clone(), REQUEST_TIMEOUT)
                .await
            {
                Err(e) if e.is_busy() && tries < 3 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                answer => return answer.map_err(lsp_error),
            }
        }
    }

    /// One `lsp.*` call on a file of the checkout.
    pub async fn rpc(
        &self,
        conn: &WorkspaceConnection,
        method: &str,
        params: &Value,
        target: Target,
        env: &ProbeEnv,
    ) -> RpcResult {
        match method {
            "lsp.status" => {
                let mut answer = self.status(conn, params, &target, env).await?;
                if params.get("head").and_then(Value::as_bool) == Some(true)
                    && let Some(head) = checkout_head(conn, &target.checkout).await
                {
                    answer["head"] = json!(head);
                }
                Ok(answer)
            }
            "lsp.definition" => {
                let request = match params.get("kind").and_then(Value::as_str) {
                    None | Some("definition") => "textDocument/definition",
                    Some("declaration") => "textDocument/declaration",
                    Some("type_definition") => "textDocument/typeDefinition",
                    Some("implementation") => "textDocument/implementation",
                    Some(other) => return Err(error(format!("unknown definition kind {other}"))),
                };
                let at = position(params)?;
                let (session, text) = self.synced(conn, &target, env).await?;
                check_shown_line(params, &text)?;
                let result = Self::ask(
                    &session,
                    request,
                    json!({
                        "textDocument": { "uri": uri::path_to_uri(&target.file) },
                        "position": at,
                    }),
                )
                .await?;
                Ok(json!({ "locations": self.locations(conn, &target, &result).await }))
            }
            "lsp.references" => {
                let include = params
                    .get("include_declaration")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let at = position(params)?;
                let (session, text) = self.synced(conn, &target, env).await?;
                check_shown_line(params, &text)?;
                let result = Self::ask(
                    &session,
                    "textDocument/references",
                    json!({
                        "textDocument": { "uri": uri::path_to_uri(&target.file) },
                        "position": at,
                        "context": { "includeDeclaration": include },
                    }),
                )
                .await?;
                Ok(json!({ "locations": self.locations(conn, &target, &result).await }))
            }
            "lsp.hover" => {
                let at = position(params)?;
                let (session, text) = self.synced(conn, &target, env).await?;
                check_shown_line(params, &text)?;
                let result = Self::ask(
                    &session,
                    "textDocument/hover",
                    json!({
                        "textDocument": { "uri": uri::path_to_uri(&target.file) },
                        "position": at,
                    }),
                )
                .await?;
                let hover = hover_text(&result).map(|(value, kind)| {
                    let mut hover = json!({ "kind": kind, "value": value });
                    if let Some(range) = result.get("range") {
                        hover["range"] = range_json(range);
                    }
                    hover
                });
                Ok(json!({ "hover": hover }))
            }
            "lsp.symbols" => {
                let query = params.get("query").and_then(Value::as_str).unwrap_or("");
                if query.chars().count() > 256 {
                    return Err(error("lsp.symbols query is too long"));
                }
                let (session, _) = self.synced(conn, &target, env).await?;
                let result =
                    Self::ask(&session, "workspace/symbol", json!({ "query": query })).await?;
                let symbols: Vec<Value> = result
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|symbol| {
                        let location = symbol.get("location")?;
                        let path = uri::uri_to_path(location.get("uri")?.as_str()?)?;
                        let range = location.get("range").map_or_else(
                            || json!({ "line": 0, "character": 0, "end_line": 0, "end_character": 0 }),
                            range_json,
                        );
                        let mut out = json!({
                            "name": symbol.get("name")?.as_str()?,
                            "kind": kind_name(symbol.get("kind").and_then(Value::as_u64).unwrap_or(0)),
                            "path": target.display(&path),
                            "inside": target.display(&path) != path,
                        });
                        if let Some(container) = symbol.get("containerName").and_then(Value::as_str)
                            && !container.is_empty()
                        {
                            out["container"] = json!(container);
                        }
                        let map = out.as_object_mut()?;
                        for (key, value) in range.as_object()? {
                            map.insert(key.clone(), value.clone());
                        }
                        Some(out)
                    })
                    .take(MAX_RESULTS)
                    .collect();
                Ok(json!({ "symbols": symbols }))
            }
            _ => Err(error(format!("unknown method {method}"))),
        }
    }

    async fn status(
        &self,
        conn: &WorkspaceConnection,
        params: &Value,
        target: &Target,
        env: &ProbeEnv,
    ) -> RpcResult {
        let choice = match self.choice(conn, target, env).await {
            Ok(choice) => choice,
            Err(reason) => return Ok(json!({ "state": "unavailable", "reason": reason })),
        };
        if let Some(problem) = &choice.lspmux_problem {
            return Ok(json!({
                "state": "failed",
                "server": choice.server,
                "root": target.display(&choice.root),
                "via": "lspmux",
                "reason": problem,
                "progress": [],
            }));
        }
        let start = params
            .get("start")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let key = format!("{}\0{}", host_key(conn.ssh_host()), choice.key());
        let running = {
            let state = self.0.state.lock().unwrap();
            state
                .sessions
                .get(&key)
                .map(|r| (r.session.clone(), r.choice.lspmux.is_some()))
        };
        let (session, via_lspmux) = match running {
            Some(running) => running,
            None if start => {
                let session = self.session(conn.ssh_host(), &choice).map_err(error)?;
                // Open the file once the server is up, so it starts on the
                // file's crate or translation unit.
                let relay = self.clone();
                let (conn, target, env) = (conn.clone(), target.clone(), env.clone());
                tokio::spawn(async move {
                    let _ = relay.synced(&conn, &target, &env).await;
                });
                let via = self
                    .0
                    .state
                    .lock()
                    .unwrap()
                    .sessions
                    .get(&key)
                    .is_some_and(|r| r.choice.lspmux.is_some());
                (session, via)
            }
            None => {
                return Ok(json!({
                    "state": "stopped",
                    "server": choice.server,
                    "root": target.display(&choice.root),
                }));
            }
        };
        let progress = session.progress();
        let (state, reason) = match session.phase() {
            Phase::Starting => ("starting", None),
            Phase::Ready if progress.is_empty() => ("ready", None),
            Phase::Ready => ("indexing", None),
            Phase::Failed(reason) => ("failed", Some(reason)),
        };
        let mut answer = json!({
            "state": state,
            "server": choice.server,
            "root": target.display(&choice.root),
            "via": if via_lspmux { "lspmux" } else { "direct" },
            "progress": progress,
        });
        if let Some(reason) = reason {
            answer["reason"] = json!(reason);
        }
        Ok(answer)
    }

    async fn locations(
        &self,
        conn: &WorkspaceConnection,
        target: &Target,
        result: &Value,
    ) -> Vec<Value> {
        let found: Vec<(String, Value)> =
            locations_of(result).into_iter().take(MAX_RESULTS).collect();
        let lines = if conn.ssh_host().is_none() {
            let mut wanted: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
            // Only the checkout's lines: the relay reads nothing else.
            for (path, range) in found
                .iter()
                .filter(|(path, _)| target.display(path) != *path)
            {
                let line = range
                    .pointer("/start/line")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                wanted.entry(path.clone()).or_default().insert(line);
            }
            let paths: BTreeSet<String> = wanted.keys().cloned().collect();
            tokio::task::spawn_blocking(move || local_lines(&paths, &wanted))
                .await
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        found
            .into_iter()
            .map(|(path, range)| {
                let mut location = range_json(&range);
                let line = location["line"].as_u64().unwrap_or(0);
                let display = target.display(&path);
                location["inside"] = json!(display != path);
                location["path"] = json!(display);
                if let Some(text) = lines.get(&(path, line)) {
                    location["text"] = json!(text);
                }
                location
            })
            .collect()
    }

    /// Stops every server (the connection went).
    pub fn stop_all(&self) -> BoxFuture<'static, ()> {
        let sessions: Vec<Arc<Session>> = self
            .0
            .state
            .lock()
            .unwrap()
            .sessions
            .drain()
            .map(|(_, r)| r.session)
            .collect();
        async move {
            futures_util::future::join_all(sessions.iter().map(|s| s.shutdown())).await;
        }
        .boxed()
    }
}

/// Stops the servers idle for longer than the relay's timeout, until the
/// relay is gone.
async fn reap(relay: Weak<Inner>) {
    loop {
        let every = relay
            .upgrade()
            .map_or(REAP_EVERY, |inner| inner.idle.min(REAP_EVERY));
        tokio::time::sleep(every).await;
        let Some(inner) = relay.upgrade() else { return };
        let idle: Vec<Arc<Session>> = {
            let mut state = inner.state.lock().unwrap();
            let keys: Vec<String> = state
                .sessions
                .iter()
                .filter(|(_, r)| {
                    (r.session.idle_for() >= inner.idle && !r.session.busy())
                        || (matches!(r.session.phase(), Phase::Failed(_))
                            && r.started.elapsed() >= inner.idle)
                })
                .map(|(key, _)| key.clone())
                .collect();
            keys.iter()
                .filter_map(|key| state.sessions.remove(key))
                .map(|r| r.session)
                .collect()
        };
        drop(inner);
        for session in idle {
            session.shutdown().await;
        }
    }
}

/// The commit the checkout has checked out, when it reads.
async fn checkout_head(conn: &WorkspaceConnection, checkout: &str) -> Option<String> {
    let invocation = match conn.ssh_host() {
        Some(host) => Invocation::ssh_read(
            host,
            &format!("git -C {} rev-parse HEAD", shell_quote(checkout)),
            Some("lsp"),
        ),
        None => Invocation::local(["git", "-C", checkout, "rev-parse", "HEAD"]),
    };
    let ran = conn.git.run(invocation, PROBE_TIMEOUT).await.ok()?;
    let head = ran.stdout.trim();
    (ran.code == 0 && !head.is_empty() && head.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| head.to_owned())
}

/// The file's text as the server is given it.
async fn read_text(conn: &WorkspaceConnection, target: &Target) -> Result<String, WorkspaceError> {
    match conn.ssh_host() {
        None => {
            let file = target.file.clone();
            tokio::task::spawn_blocking(move || {
                let meta = std::fs::metadata(&file).map_err(|e| error(e.to_string()))?;
                if meta.len() > MAX_SYNC_BYTES {
                    return Err(error("the file is too large for the language server"));
                }
                let bytes = std::fs::read(&file).map_err(|e| error(e.to_string()))?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            })
            .await
            .map_err(|e| error(e.to_string()))?
        }
        Some(host) => {
            let preview = crate::remote_files::read_remote_file(
                &conn.git,
                host,
                &target.checkout,
                &target.file,
            )
            .await?;
            if preview.truncated {
                return Err(error("the file is too large for the language server"));
            }
            preview
                .decoded
                .text
                .ok_or_else(|| error("the file is not text"))
        }
    }
}

#[cfg(test)]
mod tests;
