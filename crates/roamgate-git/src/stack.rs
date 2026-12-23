//! A branch in a stack of branches: the branch it sits on (its base) and
//! its own commits, read with the refs already here (never a fetch). A
//! work item's branch link shows these commits, and its review compares
//! the branch with that base, so both follow the branch and its stack as
//! they move.
//!
//! The base is the link's own when it names a branch here; else the
//! nearest branch below the branch's tip, the scope picker's stack
//! neighbours ([`crate::compare::branches_below`]), the default branch's
//! remote-tracking ref counting too; else the default branch (the
//! review's merge base then).

use std::time::Duration;

use roamgate_base::assets::{BRANCH_COMMITS_SH, BRANCH_STACK_SH, fill_template};
use serde::{Deserialize, Serialize};

use crate::compare::{branches_below, history_distances};
use crate::diff_base::{
    Listed, Ref, choose_default_base, default_base_candidates, parse_refs_output, read_invocation,
    short_ref_name,
};
use crate::exec::GitContext;
use crate::review::is_metadata_ref;
use crate::{GitError, Result, first_text, shell_quote};

/// How far down a branch's first-parent history its base is looked for.
pub const STACK_HISTORY: usize = 1000;
/// The most commits of a branch listed.
pub const STACK_COMMITS_LISTED: usize = 50;

/// Where a branch's base came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseFrom {
    /// The link named it.
    Link,
    /// The nearest branch below the branch's tip.
    Stack,
    /// The repository's default branch.
    Default,
}

/// One of a branch's own commits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackCommit {
    pub sha: String,
    pub subject: String,
}

/// A branch, its base and its own commits, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchStack {
    pub branch: String,
    pub head_sha: String,
    /// As a review writes a base: `task/props-macro`, `origin/main`.
    pub base: String,
    pub base_from: BaseFrom,
    pub commits: Vec<StackCommit>,
    /// More commits than [`STACK_COMMITS_LISTED`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// What the stack script read: the refs, the branch's commit and its
/// first-parent history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StackRead {
    pub listed: Listed,
    pub head_sha: Option<String>,
    pub history: String,
}

/// A branch name a script may be given: a ref, never an option.
pub fn is_branch_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name.len() <= 300
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn stack_script(root: &str, branch: &str) -> String {
    let git = format!("git -C {}", shell_quote(root));
    fill_template(
        BRANCH_STACK_SH,
        &[
            ("git", git.into()),
            ("head", shell_quote(&format!("{branch}^{{commit}}")).into()),
            ("history", (STACK_HISTORY as i64).into()),
        ],
    )
    .expect("branch-stack.sh")
}

pub fn commits_script(root: &str, base: &str, branch: &str) -> String {
    let git = format!("git -C {}", shell_quote(root));
    fill_template(
        BRANCH_COMMITS_SH,
        &[
            ("git", git.into()),
            ("base", shell_quote(base).into()),
            ("head", shell_quote(branch).into()),
            ("count", ((STACK_COMMITS_LISTED + 1) as i64).into()),
        ],
    )
    .expect("branch-commits.sh")
}

pub fn parse_stack_output(stdout: &str) -> StackRead {
    let (refs, rest) = stdout
        .split_once("\n--stack-head--\n")
        .unwrap_or((stdout, ""));
    let (head, history) = rest
        .split_once("\n--stack-history--\n")
        .unwrap_or((rest, ""));
    let head_sha = head
        .split('\n')
        .map(str::trim)
        .rfind(|line| line.len() >= 40 && line.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned);
    StackRead {
        listed: parse_refs_output(refs),
        head_sha,
        history: history.to_owned(),
    }
}

pub fn parse_commits_output(stdout: &str) -> (Vec<StackCommit>, bool) {
    let mut commits: Vec<StackCommit> = stdout
        .split('\n')
        .filter_map(|line| {
            let (sha, subject) = line.split_once('\t').unwrap_or((line, ""));
            let sha = sha.trim();
            (sha.len() >= 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| StackCommit {
                sha: sha.to_owned(),
                subject: subject.trim_end().to_owned(),
            })
        })
        .collect();
    let more = commits.len() > STACK_COMMITS_LISTED;
    commits.truncate(STACK_COMMITS_LISTED);
    (commits, more)
}

/// The full name of a branch as the refs list it: `refs/heads/NAME`, a
/// full name as given, or a remote-tracking `refs/remotes/NAME`.
fn full_name<'a>(refs: &'a [Ref], name: &str) -> Option<&'a Ref> {
    let name = name.trim();
    [
        name.to_owned(),
        format!("refs/heads/{name}"),
        format!("refs/remotes/{name}"),
    ]
    .into_iter()
    .find_map(|full| {
        refs.iter()
            .find(|r| r.symbolic.is_none() && r.name == full && r.sha.is_some())
    })
}

/// The branch `branch` sits on, as a review writes a base, and where it
/// came from: `asked` when it names a branch here (but the branch
/// itself); else the nearest local branch below its tip (one at its very
/// tip is the same branch under another name, passed over), the default
/// branch's local and remote-tracking refs counting too (the default
/// branch first, then local before remote, on a tie); else the default
/// branch. None: there is no default branch either.
pub fn choose_stack_base(
    read: &StackRead,
    branch: &str,
    asked: Option<&str>,
) -> Option<(String, BaseFrom)> {
    let refs = &read.listed.refs;
    let own = full_name(refs, branch).map(|r| r.name.clone());
    if let Some(asked) = asked.filter(|asked| is_branch_name(asked))
        && let Some(found) = full_name(refs, asked)
        && Some(&found.name) != own.as_ref()
    {
        return Some((short_ref_name(&found.name), BaseFrom::Link));
    }
    let candidates = default_base_candidates(refs, &read.listed.configured_default);
    let defaults: Vec<&str> = [&candidates.local, &candidates.remote]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .filter(|name| Some(*name) != own.as_deref())
        .collect();
    let distance = history_distances(&read.history);
    let mut below: Vec<(&Ref, usize)> = branches_below(refs, &distance, own.as_deref())
        .into_iter()
        .filter(|(r, _)| !is_metadata_ref(&r.name))
        .collect();
    if let Some(remote) = &candidates.remote
        && let Some(found) = refs.iter().find(|r| &r.name == remote)
        && let Some(at) = found.sha.as_deref().and_then(|sha| distance.get(sha))
    {
        below.push((found, *at));
    }
    let rank = |r: &Ref| -> u8 {
        if candidates.local.as_deref() == Some(r.name.as_str()) {
            0
        } else if candidates.remote.as_deref() == Some(r.name.as_str()) {
            1
        } else {
            2
        }
    };
    let nearest = below
        .into_iter()
        .filter(|(_, at)| *at > 0)
        .min_by(|(a, at_a), (b, at_b)| {
            at_a.cmp(at_b)
                .then_with(|| rank(a).cmp(&rank(b)))
                .then_with(|| a.name.cmp(&b.name))
        });
    if let Some((found, _)) = nearest {
        let from = if defaults.contains(&found.name.as_str()) {
            BaseFrom::Default
        } else {
            BaseFrom::Stack
        };
        return Some((short_ref_name(&found.name), from));
    }
    choose_default_base(&candidates, None)
        .filter(|base| Some(base) != own.as_ref())
        .map(|base| (short_ref_name(&base), BaseFrom::Default))
}

async fn run(cx: &GitContext, script: &str, tag: &str, timeout: Duration) -> Result<String> {
    let ran = cx.run(read_invocation(cx, script, tag)?, timeout).await?;
    if ran.code != 0 {
        return Err(GitError::Message(first_text(
            &[&ran.stderr, &ran.stdout],
            "Unable to read the branch",
            1000,
        )));
    }
    Ok(ran.stdout)
}

/// The base `branch` is compared with ([`choose_stack_base`]), or None
/// when it is not a branch here.
pub async fn read_stack_base(
    cx: &GitContext,
    root: &str,
    branch: &str,
    asked: Option<&str>,
    timeout: Option<Duration>,
) -> Result<Option<(String, BaseFrom, String)>> {
    if !is_branch_name(branch) {
        return Err(GitError::message("not a branch name"));
    }
    let timeout = timeout.unwrap_or(Duration::from_millis(10_000));
    let read =
        parse_stack_output(&run(cx, &stack_script(root, branch), "git.stack", timeout).await?);
    let Some(head_sha) = read.head_sha.clone() else {
        return Ok(None);
    };
    Ok(choose_stack_base(&read, branch, asked).map(|(base, from)| (base, from, head_sha)))
}

/// `branch`, its base and its own commits; None when it is not a branch
/// here or has nothing to be compared with.
pub async fn read_branch_stack(
    cx: &GitContext,
    root: &str,
    branch: &str,
    asked: Option<&str>,
    timeout: Option<Duration>,
) -> Result<Option<BranchStack>> {
    let Some((base, base_from, head_sha)) =
        read_stack_base(cx, root, branch, asked, timeout).await?
    else {
        return Ok(None);
    };
    let timeout = timeout.unwrap_or(Duration::from_millis(10_000));
    let listed = run(
        cx,
        &commits_script(root, &base, &head_sha),
        "git.stack",
        timeout,
    )
    .await?;
    let (commits, more) = parse_commits_output(&listed);
    Ok(Some(BranchStack {
        branch: branch.trim().to_owned(),
        head_sha,
        base,
        base_from,
        commits,
        more,
    }))
}

#[cfg(test)]
mod tests;
