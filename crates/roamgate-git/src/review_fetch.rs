//! A merge request's (or pull request's) commits fetched into its review's
//! checkout, so its diff, its commits and its files are read with Git: a
//! local `git diff` takes tens of milliseconds where the forge's diff API
//! takes seconds and pages.
//!
//! The forge keeps each request's head under a ref of the project it
//! targets (`refs/merge-requests/<iid>/head` on GitLab, `refs/pull/<n>/head`
//! on GitHub). The checkout's remote for that project is found by its URL,
//! and only that ref is fetched: no branch, tag or FETCH_HEAD is written,
//! the objects alone land in the repository.

use std::time::Duration;

use crate::exec::GitContext;
use crate::shell::git_only_command;
use crate::{GitError, Result, shell_quote};

/// A fetch slower than this is given up: the forge's diff is read instead.
pub const MR_FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// The request to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRef {
    /// The forge's host, `gitlab.freedesktop.org`, `github.com`.
    pub host: String,
    /// The target project's path, `gstreamer/gstreamer`.
    pub project: String,
    /// The ref holding the request's head.
    pub head_ref: String,
    /// The commits the review needs: the request's base and head.
    pub shas: Vec<String>,
}

impl RequestRef {
    /// A GitLab merge request's.
    pub fn gitlab(host: &str, project: &str, iid: i64, shas: Vec<String>) -> Self {
        Self {
            host: host.to_owned(),
            project: project.to_owned(),
            head_ref: format!("refs/merge-requests/{iid}/head"),
            shas,
        }
    }

    /// A GitHub pull request's.
    pub fn github(host: &str, project: &str, number: i64, shas: Vec<String>) -> Self {
        Self {
            host: host.to_owned(),
            project: project.to_owned(),
            head_ref: format!("refs/pull/{number}/head"),
            shas,
        }
    }
}

/// Exit codes of the script.
const NO_REMOTE: i32 = 3;
const FETCH_FAILED: i32 = 4;
const STILL_MISSING: i32 = 5;

fn has_all(shas: &[String]) -> String {
    shas.iter()
        .map(|sha| {
            format!(
                "git cat-file -e {} 2>/dev/null",
                shell_quote(&format!("{sha}^{{commit}}"))
            )
        })
        .collect::<Vec<_>>()
        .join(" && ")
}

/// The script: nothing to do when the commits are there; else the remote
/// whose URL ends in the project on that host, and its request ref.
pub fn request_fetch_script(root: &str, request: &RequestRef) -> Result<String> {
    if request.shas.is_empty() {
        return Err(GitError::message("no commits to fetch"));
    }
    let all = has_all(&request.shas);
    let lines = [
        format!("cd {} 2>/dev/null || exit 2", shell_quote(root)),
        format!("if {all}; then exit 0; fi"),
        format!("host={}", shell_quote(&request.host)),
        format!("project={}", shell_quote(&request.project)),
        "remote=".to_owned(),
        "for r in $(git remote); do".to_owned(),
        "  for u in $(git config --get-all \"remote.$r.url\"); do".to_owned(),
        "    u=${u%/}; u=${u%.git}".to_owned(),
        "    case \"$u\" in *\"$host\"[:/]\"$project\") remote=$r; break 2;; esac".to_owned(),
        "  done".to_owned(),
        "done".to_owned(),
        format!(
            "[ -n \"$remote\" ] || {{ echo 'no remote for the project' >&2; exit {NO_REMOTE}; }}"
        ),
        format!(
            "GIT_TERMINAL_PROMPT=0 git fetch --quiet --no-tags --no-write-fetch-head --refmap= \"$remote\" {} || exit {FETCH_FAILED}",
            shell_quote(&request.head_ref)
        ),
        format!("{all} || exit {STILL_MISSING}"),
    ];
    Ok(lines.join("\n"))
}

/// Fetches the request's commits into the checkout, unless it has them.
/// Ok once the checkout holds every commit asked.
pub async fn fetch_request_commits(
    cx: &GitContext,
    root: &str,
    request: &RequestRef,
) -> Result<()> {
    let script = request_fetch_script(root, request)?;
    let invocation = git_only_command(&script, cx.host()).map_err(GitError::Message)?;
    let ran = cx.run(invocation, MR_FETCH_TIMEOUT).await?;
    match ran.code {
        0 => Ok(()),
        NO_REMOTE => Err(GitError::message(
            "the checkout has no remote for the request's project",
        )),
        FETCH_FAILED => Err(GitError::message(format!(
            "git fetch of {} failed: {}",
            request.head_ref,
            ran.stderr.trim()
        ))),
        STILL_MISSING => Err(GitError::message(
            "the request's commits are not in its fetched head",
        )),
        code => Err(GitError::message(format!(
            "fetching the request's commits exited {code}: {}",
            ran.stderr.trim()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_fetches_only_the_requests_ref_from_its_projects_remote() {
        let request = RequestRef::gitlab(
            "gitlab.freedesktop.org",
            "gstreamer/gstreamer",
            13215,
            vec!["aaaa".into(), "bbbb".into()],
        );
        let script = request_fetch_script("/repo", &request).unwrap();
        assert!(script.contains("git cat-file -e 'aaaa^{commit}' 2>/dev/null && git cat-file -e 'bbbb^{commit}' 2>/dev/null"));
        assert!(script.contains("host='gitlab.freedesktop.org'"));
        assert!(script.contains("project='gstreamer/gstreamer'"));
        assert!(script.contains(
            "git fetch --quiet --no-tags --no-write-fetch-head --refmap= \"$remote\" 'refs/merge-requests/13215/head'"
        ));
    }

    #[test]
    fn a_pull_request_is_fetched_from_its_pull_ref() {
        let request = RequestRef::github("github.com", "o/r", 7, vec!["cccc".into()]);
        assert_eq!(request.head_ref, "refs/pull/7/head");
    }

    #[test]
    fn nothing_to_fetch_is_refused() {
        let request = RequestRef::github("github.com", "o/r", 7, Vec::new());
        assert!(request_fetch_script("/repo", &request).is_err());
    }

    /// The script against real repositories: a remote standing for the
    /// forge's project, with a request ref the clone does not have.
    #[tokio::test]
    async fn a_clone_gets_the_requests_commits_from_its_remote() {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("rg-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let forge = dir.join("forge.example/group/project");
        std::fs::create_dir_all(&forge).unwrap();
        let git = |cwd: &std::path::Path, args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(cwd)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        git(&forge, &["init", "-q", "-b", "main"]);
        git(&forge, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let base = git(&forge, &["rev-parse", "HEAD"]);
        let clone = dir.join("clone");
        git(&dir, &["clone", "-q", forge.to_str().unwrap(), "clone"]);
        git(&forge, &["commit", "-q", "--allow-empty", "-m", "request"]);
        let head = git(&forge, &["rev-parse", "HEAD"]);
        git(&forge, &["update-ref", "refs/merge-requests/4/head", &head]);
        git(&forge, &["reset", "-q", "--hard", &base]);
        // The clone's remote URL names the project on its "host".
        git(
            &clone,
            &["remote", "set-url", "origin", forge.to_str().unwrap()],
        );
        let cx = crate::exec::testing::local();
        let request = RequestRef::gitlab(
            "forge.example",
            "group/project",
            4,
            vec![base, head.clone()],
        );
        let root = clone.to_str().unwrap();
        assert!(
            Command::new("git")
                .args(["cat-file", "-e", &head])
                .current_dir(&clone)
                .status()
                .unwrap()
                .code()
                != Some(0)
        );
        fetch_request_commits(&cx, root, &request).await.unwrap();
        git(&clone, &["cat-file", "-e", &format!("{head}^{{commit}}")]);
        // No ref and no FETCH_HEAD were written.
        assert!(!clone.join(".git/FETCH_HEAD").exists());
        assert!(git(&clone, &["for-each-ref", "--contains", &head]).is_empty());
        // A project the clone has no remote for.
        let other = RequestRef::gitlab(
            "forge.example",
            "else/where",
            4,
            vec!["0123456789abcdef0123456789abcdef01234567".into()],
        );
        assert!(fetch_request_commits(&cx, root, &other).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
