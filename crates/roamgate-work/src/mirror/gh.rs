//! `gh api`, as the GitHub mirror runs it: only ever on the one repository
//! the user set in the project's settings ([`Repo`]), every path checked
//! against it before `gh` runs ([`Gh::guard`]), and every write preceded by
//! the check that the repository exists and is private
//! ([`Gh::check_private`]).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use regex::Regex;
use serde_json::Value;

use crate::service::BoxFuture;

/// How long one `gh` run may take.
const GH_TIMEOUT: Duration = Duration::from_secs(60);
/// The writes of a run sent at once; after them, one a second (GitHub
/// asks for a pause between content-creating requests).
pub const WRITE_BURST: usize = 20;
pub const WRITE_PACE: Duration = Duration::from_secs(1);

static REPO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})/[A-Za-z0-9._-]{1,100}$").unwrap()
});

/// A repository's `owner/name`, as the user set it: the only one the
/// mirror ever names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo(String);

impl Repo {
    pub fn parse(name: &str) -> Result<Self, String> {
        let name = name.trim();
        let (_, repo) = name.split_once('/').unwrap_or(("", ""));
        if !REPO.is_match(name) || repo == "." || repo == ".." {
            return Err(format!(
                "{}: not a GitHub repository (owner/name)",
                crate::text::slice_utf16(name, 120)
            ));
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `repos/<owner>/<name>`.
    pub fn api_path(&self) -> String {
        format!("repos/{}", self.0)
    }
}

/// What one `gh` run gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GhOutput {
    /// None when it could not run.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs `gh`.
pub trait GhRunner: Send + Sync {
    fn run(&self, args: Vec<String>, stdin: Option<Vec<u8>>) -> BoxFuture<'_, GhOutput>;
}

/// `gh` as a process: on PATH, or in the user's own bin folders.
pub struct ProcessGh {
    pub program: String,
}

impl Default for ProcessGh {
    fn default() -> Self {
        Self {
            program: "gh".into(),
        }
    }
}

impl ProcessGh {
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
            dirs.push(PathBuf::from(home).join("bin"));
        }
        dirs.into_iter()
            .map(|dir| {
                let path = dir.join(program);
                if cfg!(windows) && path.extension().is_none() {
                    path.with_extension("exe")
                } else {
                    path
                }
            })
            .find(|candidate| candidate.is_file())
    }
}

impl GhRunner for ProcessGh {
    fn run(&self, args: Vec<String>, stdin: Option<Vec<u8>>) -> BoxFuture<'_, GhOutput> {
        Box::pin(async move {
            let Some(program) = self.resolved() else {
                return GhOutput {
                    code: None,
                    stdout: String::new(),
                    stderr: format!("{} is not installed here", self.program),
                };
            };
            let mut command = tokio::process::Command::new(program);
            command
                .args(&args)
                // The host is named on the command line, never taken from
                // the environment.
                .env_remove("GH_HOST")
                .env_remove("GH_REPO")
                .stdin(if stdin.is_some() {
                    std::process::Stdio::piped()
                } else {
                    std::process::Stdio::null()
                })
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            let run = async {
                let mut child = command.spawn()?;
                if let (Some(bytes), Some(mut input)) = (stdin, child.stdin.take()) {
                    use tokio::io::AsyncWriteExt;
                    // A gh that exits without reading its input answers
                    // by its exit code and output.
                    let _ = input.write_all(&bytes).await;
                    drop(input);
                }
                child.wait_with_output().await
            };
            match tokio::time::timeout(GH_TIMEOUT, run).await {
                Err(_) => GhOutput {
                    code: None,
                    stdout: String::new(),
                    stderr: "gh took too long".into(),
                },
                Ok(Err(error)) => GhOutput {
                    code: None,
                    stdout: String::new(),
                    stderr: error.to_string(),
                },
                Ok(Ok(output)) => GhOutput {
                    code: output.status.code(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                },
            }
        })
    }
}

/// Why a `gh` call did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GhError {
    /// A path off the allowed repository: never run.
    Refused(String),
    /// The repository is not private (or not the one named).
    NotPrivate(String),
    /// Whether it is private could not be checked.
    CheckFailed(String),
    /// GitHub's rate limit: try again later.
    RateLimited(String),
    Failed(String),
}

impl GhError {
    pub fn message(&self) -> &str {
        match self {
            Self::Refused(message)
            | Self::NotPrivate(message)
            | Self::CheckFailed(message)
            | Self::RateLimited(message)
            | Self::Failed(message) => message,
        }
    }

    /// Whether the mirror stops for it (and asks the user).
    pub fn stops(&self) -> bool {
        matches!(
            self,
            Self::Refused(_) | Self::NotPrivate(_) | Self::CheckFailed(_)
        )
    }
}

/// The last line `gh` printed on its error output, or its output.
fn last_line(output: &GhOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("gh failed")
        .trim();
    crate::text::slice_utf16(line, 300).to_owned()
}

fn rate_limited(output: &GhOutput) -> bool {
    let text = format!("{}\n{}", output.stderr, output.stdout).to_lowercase();
    text.contains("rate limit") || text.contains("http 429")
}

/// `gh api` on one repository.
pub struct Gh<'a> {
    pub runner: &'a dyn GhRunner,
    pub repo: &'a Repo,
    /// The pause between writes after the first [`WRITE_BURST`].
    pub pace: Duration,
    writes: AtomicUsize,
}

impl<'a> Gh<'a> {
    pub fn new(runner: &'a dyn GhRunner, repo: &'a Repo, pace: Duration) -> Self {
        Self {
            runner,
            repo,
            pace,
            writes: AtomicUsize::new(0),
        }
    }

    /// The writes sent so far.
    pub fn writes(&self) -> usize {
        self.writes.load(Ordering::Relaxed)
    }

    /// Whether `path` is the allowed repository's (`repos/<repo>` or under
    /// it, a query allowed); anything else is refused before `gh` runs.
    pub fn guard(&self, path: &str) -> Result<(), GhError> {
        let base = self.repo.api_path();
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let under = route == base
            || route
                .strip_prefix(base.as_str())
                .is_some_and(|rest| rest.starts_with('/'));
        let clean = !path.chars().any(|c| c.is_whitespace() || c.is_control())
            && !route.split('/').any(|part| part == ".." || part == ".")
            && !route.contains("//")
            && !query.contains('/');
        if under && clean {
            Ok(())
        } else {
            Err(GhError::Refused(format!(
                "refused: {} is not on {}, the repository set for this mirror",
                crate::text::slice_utf16(path, 120),
                self.repo.as_str()
            )))
        }
    }

    /// The argv of a call (after `gh`).
    pub fn args(&self, method: &str, path: &str, body: bool) -> Vec<String> {
        let mut args = vec![
            "api".to_owned(),
            "--hostname".to_owned(),
            "github.com".to_owned(),
            "--method".to_owned(),
            method.to_owned(),
            path.to_owned(),
        ];
        if body {
            args.push("--input".into());
            args.push("-".into());
        }
        args
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, GhError> {
        self.guard(path)?;
        let stdin = body.map(|body| serde_json::to_vec(body).expect("JSON"));
        let output = self
            .runner
            .run(self.args(method, path, stdin.is_some()), stdin)
            .await;
        if output.code != Some(0) {
            if rate_limited(&output) {
                return Err(GhError::RateLimited(format!(
                    "GitHub's rate limit: {}",
                    last_line(&output)
                )));
            }
            return Err(GhError::Failed(last_line(&output)));
        }
        if output.stdout.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&output.stdout)
            .map_err(|_| GhError::Failed(format!("{method} {path}: not JSON")))
    }

    /// A read of the repository's.
    pub async fn read(&self, path: &str) -> Result<Value, GhError> {
        self.call("GET", path, None).await
    }

    /// Whether the repository exists, is the one named, and is private.
    pub async fn check_private(&self) -> Result<(), GhError> {
        let path = self.repo.api_path();
        let found = match self.call("GET", &path, None).await {
            Ok(found) => found,
            Err(GhError::RateLimited(message)) => return Err(GhError::RateLimited(message)),
            Err(error) => {
                return Err(GhError::CheckFailed(format!(
                    "could not check that {} is private: {}",
                    self.repo.as_str(),
                    error.message()
                )));
            }
        };
        let name = found.get("full_name").and_then(Value::as_str).unwrap_or("");
        if !name.eq_ignore_ascii_case(self.repo.as_str()) {
            return Err(GhError::NotPrivate(format!(
                "GitHub answered {} for {}: not the repository set",
                if name.is_empty() {
                    "no repository"
                } else {
                    name
                },
                self.repo.as_str()
            )));
        }
        if found.get("private") != Some(&Value::Bool(true)) {
            return Err(GhError::NotPrivate(format!(
                "{} is not private any more",
                self.repo.as_str()
            )));
        }
        Ok(())
    }

    /// A write: the repository checked private first, then paced.
    pub async fn write(&self, method: &str, path: &str, body: &Value) -> Result<Value, GhError> {
        self.guard(path)?;
        self.check_private().await?;
        let sent = self.writes.fetch_add(1, Ordering::Relaxed);
        if sent >= WRITE_BURST && !self.pace.is_zero() {
            tokio::time::sleep(self.pace).await;
        }
        self.call(method, path, Some(body)).await
    }
}
