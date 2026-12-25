use std::path::Path;

use super::*;
use crate::compare::tests::{git, git_env};
use crate::exec::testing::local;

fn commit(root: &Path, file: &str, text: &str) -> String {
    std::fs::write(root.join(file), text).unwrap();
    git(root, &["add", file]);
    git_env(
        root,
        &["commit", "-q", "-m", &format!("Write {file}")],
        &[
            ("GIT_AUTHOR_DATE", "@1000 +0000"),
            ("GIT_COMMITTER_DATE", "@1000 +0000"),
        ],
    );
    git(root, &["rev-parse", "HEAD"])
}

/// main, then a stack: one on main, two on one, three on two.
fn stack() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    commit(root, "base", "base");
    git(root, &["switch", "-q", "-c", "one"]);
    commit(root, "one", "1");
    git(root, &["switch", "-q", "-c", "two"]);
    commit(root, "two", "2");
    commit(root, "two-b", "2b");
    git(root, &["switch", "-q", "-c", "three"]);
    commit(root, "three", "3");
    git(root, &["switch", "-q", "main"]);
    dir
}

async fn read(root: &Path, branch: &str, asked: Option<&str>) -> Option<BranchStack> {
    read_branch_stack(&local(), root.to_str().unwrap(), branch, asked, true, None)
        .await
        .unwrap()
}

fn subjects(stack: &BranchStack) -> Vec<&str> {
    stack
        .commits
        .iter()
        .flatten()
        .map(|c| c.subject.as_str())
        .collect()
}

#[tokio::test]
async fn each_branch_of_a_stack_is_compared_with_the_branch_below_it_and_shows_only_its_own_commits()
 {
    let dir = stack();
    let root = dir.path();
    let three = read(root, "three", None).await.unwrap();
    assert_eq!(
        (three.base.as_str(), three.base_from),
        ("two", BaseFrom::Stack)
    );
    assert_eq!(subjects(&three), ["Write three"]);
    assert_eq!(three.head_sha, git(root, &["rev-parse", "three"]));
    let two = read(root, "two", None).await.unwrap();
    assert_eq!((two.base.as_str(), two.base_from), ("one", BaseFrom::Stack));
    assert_eq!(subjects(&two), ["Write two-b", "Write two"]);
    let one = read(root, "one", None).await.unwrap();
    assert_eq!(
        (one.base.as_str(), one.base_from),
        ("main", BaseFrom::Default)
    );
    assert_eq!(subjects(&one), ["Write one"]);
    // A name for the same commit is the same branch, not its base.
    git(root, &["branch", "three-copy", "three"]);
    let three = read(root, "three", None).await.unwrap();
    assert_eq!(three.base, "two");
    // Not a branch here.
    assert_eq!(read(root, "nope", None).await, None);
}

#[tokio::test]
async fn the_link_s_own_base_is_kept_while_it_names_a_branch_here() {
    let dir = stack();
    let root = dir.path();
    let three = read(root, "three", Some("one")).await.unwrap();
    assert_eq!(
        (three.base.as_str(), three.base_from),
        ("one", BaseFrom::Link)
    );
    assert_eq!(
        subjects(&three),
        ["Write three", "Write two-b", "Write two"]
    );
    // Gone, or the branch itself: the stack's.
    let three = read(root, "three", Some("gone")).await.unwrap();
    assert_eq!(
        (three.base.as_str(), three.base_from),
        ("two", BaseFrom::Stack)
    );
    let three = read(root, "three", Some("three")).await.unwrap();
    assert_eq!(three.base, "two");
}

#[tokio::test]
async fn the_base_follows_the_stack_as_its_branches_are_rebased_land_and_go() {
    let dir = stack();
    let root = dir.path();
    // The middle branch amended: the top one still sits on its old
    // commits, so its nearest branch below is the bottom one, and its
    // commits are the old middle's and its own until it is rebased.
    git(root, &["switch", "-q", "two"]);
    std::fs::write(root.join("two-b"), "2b amended").unwrap();
    git(root, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let three = read(root, "three", None).await.unwrap();
    assert_eq!(three.base, "one");
    assert_eq!(
        subjects(&three),
        ["Write three", "Write two-b", "Write two"]
    );
    // Rebased onto the amended middle: on it again, its one commit with a
    // new sha.
    let before = git(root, &["rev-parse", "three"]);
    git(root, &["rebase", "-q", "--onto", "two", "three~1", "three"]);
    let three = read(root, "three", None).await.unwrap();
    assert_eq!(three.base, "two");
    assert_eq!(subjects(&three), ["Write three"]);
    assert_ne!(three.commits.as_ref().unwrap()[0].sha, before);
    // The bottom branch lands on main and is deleted: the middle one is on
    // main now.
    git(root, &["switch", "-q", "main"]);
    git(root, &["merge", "-q", "--ff-only", "one"]);
    git(root, &["branch", "-q", "-D", "one"]);
    let two = read(root, "two", None).await.unwrap();
    assert_eq!(
        (two.base.as_str(), two.base_from),
        ("main", BaseFrom::Default)
    );
    assert_eq!(subjects(&two), ["Write two-b", "Write two"]);
    // The remote-tracking default branch counts too, the local one first
    // on a tie.
    git(root, &["update-ref", "refs/remotes/origin/main", "main"]);
    git(
        root,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    assert_eq!(read(root, "two", None).await.unwrap().base, "main");
    git(root, &["update-ref", "refs/remotes/origin/main", "two~1"]);
    assert_eq!(read(root, "two", None).await.unwrap().base, "origin/main");
}

#[test]
fn a_branch_is_compared_with_the_default_branch_when_nothing_is_below_it_in_reach() {
    let read = StackRead {
        listed: Listed {
            refs: vec![
                Ref {
                    name: "refs/heads/main".into(),
                    symbolic: None,
                    sha: Some("a".repeat(40)),
                },
                Ref {
                    name: "refs/heads/feature".into(),
                    symbolic: None,
                    sha: Some("b".repeat(40)),
                },
            ],
            configured_default: String::new(),
        },
        head_sha: Some("b".repeat(40)),
        history: format!("{}\n{}\n", "b".repeat(40), "c".repeat(40)),
        reached: BTreeMap::new(),
    };
    assert_eq!(
        choose_stack_base(&read, "feature", None),
        Some(("main".into(), BaseFrom::Default))
    );
    assert_eq!(choose_stack_base(&read, "main", None), None);
}

#[tokio::test]
async fn a_branch_that_merges_main_back_in_sits_on_main_not_on_an_old_branch_below_its_fork() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    commit(root, "base", "base");
    // An old branch at a commit of main's, and main moving on.
    git(root, &["branch", "old"]);
    commit(root, "m1", "m1");
    git(root, &["switch", "-q", "-c", "agent"]);
    commit(root, "a1", "a1");
    git(root, &["switch", "-q", "main"]);
    git(root, &["switch", "-q", "-c", "feature"]);
    commit(root, "f1", "f1");
    git(root, &["switch", "-q", "main"]);
    git(root, &["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    commit(root, "m2", "m2");
    // Moved on, not merged back: main's fork point is nearer than old.
    let agent = read(root, "agent", None).await.unwrap();
    assert_eq!(
        (agent.base.as_str(), agent.base_from, agent.count),
        ("main", BaseFrom::Default, 1)
    );
    // Main merged back in, twice: still main, its merges neither counted
    // nor listed, nor main's commits.
    git(root, &["switch", "-q", "agent"]);
    git(root, &["merge", "-q", "--no-edit", "main"]);
    commit(root, "a2", "a2");
    git(root, &["switch", "-q", "main"]);
    commit(root, "m3", "m3");
    git(root, &["switch", "-q", "agent"]);
    git(root, &["merge", "-q", "--no-edit", "main"]);
    git(root, &["switch", "-q", "main"]);
    let agent = read(root, "agent", None).await.unwrap();
    assert_eq!((agent.base.as_str(), agent.count), ("main", 2));
    assert_eq!(subjects(&agent), ["Write a2", "Write a1"]);
    // A branch stacked on it that merges main in sits on it, not on main.
    git(root, &["switch", "-q", "-c", "top", "agent"]);
    commit(root, "t1", "t1");
    git(root, &["switch", "-q", "main"]);
    commit(root, "m4", "m4");
    git(root, &["switch", "-q", "top"]);
    git(root, &["merge", "-q", "--no-edit", "main"]);
    git(root, &["switch", "-q", "main"]);
    let top = read(root, "top", None).await.unwrap();
    assert_eq!(
        (top.base.as_str(), top.base_from),
        ("agent", BaseFrom::Stack)
    );
    // Counted only: no list read.
    let counted = read_branch_stack(&local(), root.to_str().unwrap(), "agent", None, false, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((counted.count, counted.commits), (2, None));
}

#[test]
fn branch_names_given_to_scripts_are_refs_never_options() {
    assert!(is_branch_name("task/pad-lists"));
    assert!(!is_branch_name("-x"));
    assert!(!is_branch_name("a..b"));
    assert!(!is_branch_name("a b"));
    assert!(!is_branch_name(""));
}
