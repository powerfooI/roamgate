//! The root checkout is also the workspace identity. Tabs refer to an
//! immutable canonical checkout path, so older transcripts need no rewrite.
use std::path::Path;

use roamgate_base::paths::DataContext;
use roamgate_base::private::read_private_file;
use roamgate_channel::protocol::RpcError;
use roamgate_git::{GIT_DIFF_TIMEOUT, Invocation};
use roamgate_workspace::worktree::{
    command_template::validate_worktree_branch_name, create::WORKTREE_COMMAND_TIMEOUT,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Result, field, project};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Checkout {
    pub workspace: String,
    pub cwd: String,
    pub agent: String,
    pub branch: Option<String>,
}

impl Checkout {
    pub fn root(cwd: &str, agent: &str) -> Self {
        Self {
            workspace: cwd.into(),
            cwd: cwd.into(),
            agent: agent.into(),
            branch: None,
        }
    }
}

const FILE: &str = "local-workspaces.json";
const LIMIT: usize = 4 * 1024 * 1024;

pub(super) async fn load(data: &DataContext) -> Result<Vec<Checkout>> {
    let path = data.data_root().join(FILE);
    data.assert_safe_data_path(&path)
        .map_err(|e| RpcError::new(e.to_string()))?;
    let bytes = tokio::task::spawn_blocking(move || {
        read_private_file(&path, LIMIT as u64, "Local workspaces")
    })
    .await
    .map_err(|e| RpcError::new(e.to_string()))?
    .map_err(|e| RpcError::new(e.to_string()))?;
    match bytes {
        Some(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| RpcError::new(format!("Cannot load workspaces: {e}"))),
        None => Ok(vec![]),
    }
}

pub(super) async fn save(data: &DataContext, trees: &[Checkout]) -> Result<()> {
    let bytes = serde_json::to_vec(trees).unwrap();
    if bytes.len() > LIMIT {
        return Err(RpcError::new("Workspace registry is full"));
    }
    data.replace_data_file_async(&data.data_root().join(FILE), bytes, 0o600)
        .await
        .map_err(|e| RpcError::new(format!("Cannot save workspaces: {e}")))
}

async fn git(root: &str, args: &[&str]) -> Result<String> {
    let argv = ["git", "-C", root].into_iter().chain(args.iter().copied());
    let timeout = if args.first() == Some(&"worktree") {
        WORKTREE_COMMAND_TIMEOUT
    } else {
        GIT_DIFF_TIMEOUT
    };
    let result = project::local()
        .run(Invocation::local(argv), timeout)
        .await
        .map_err(|e| RpcError::new(e.to_string()))?;
    if result.code != 0 {
        return Err(RpcError::new(
            result.stderr.trim().chars().take(1000).collect::<String>(),
        ));
    }
    Ok(result.stdout.trim_end_matches(['\r', '\n']).to_owned())
}

async fn repo(cwd: &str) -> Result<String> {
    let top = git(cwd, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|_| {
            RpcError::new(
                "Worktrees require a Git repository. Open its root folder as a workspace.",
            )
        })?;
    if project(&top).await? != cwd {
        return Err(RpcError::new("Choose the root of the Git checkout"));
    }
    project(
        &git(
            cwd,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .await?,
    )
    .await
}

async fn add(trees: &[Checkout], root: &str, branch: &str) -> Result<String> {
    validate_worktree_branch_name(branch).map_err(RpcError::new)?;
    // Preserve Unicode names and flatten Git's namespace to one sibling directory.
    let slug = branch.replace('/', "-");
    let root_path = Path::new(root);
    let name = root_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| RpcError::new("Invalid workspace name"))?;
    let dest = root_path.with_file_name(format!("{name}-{slug}"));
    let target = dest
        .to_str()
        .ok_or_else(|| RpcError::new("Invalid checkout path"))?;
    if trees
        .iter()
        .any(|t| t.cwd == target || t.workspace == target)
    {
        return Err(RpcError::new("This worktree path is already registered"));
    }
    match tokio::fs::symlink_metadata(&dest).await {
        Ok(_) => {
            return Err(RpcError::new(format!(
                "Folder already exists: {target}. Link an existing worktree or choose a different branch."
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(RpcError::new(e.to_string())),
    }
    git(root, &["rev-parse", "--verify", "HEAD^{commit}"])
        .await
        .map_err(|_| {
            RpcError::new("Commit the workspace's first revision before creating a worktree.")
        })?;
    git(
        root,
        &["worktree", "add", "-b", branch, "--", target, "HEAD"],
    )
    .await?;
    project(target).await
}

pub(super) async fn create(trees: &[Checkout], args: &Value, agent: &str) -> Result<Checkout> {
    let root = field(args, "workspace")?;
    if !trees.iter().any(|c| c.workspace == root && c.cwd == root) {
        return Err(RpcError::new("Unknown parent workspace"));
    }
    let common = repo(root).await?;
    let (cwd, branch) = if args.get("cwd").is_some() {
        if args.get("branch").is_some() {
            return Err(RpcError::new("Choose a new branch or an existing checkout"));
        }
        let cwd = project(field(args, "cwd")?).await?;
        if cwd == root || repo(&cwd).await? != common {
            return Err(RpcError::new(
                "Choose another checkout of the same repository",
            ));
        }
        let branch = git(&cwd, &["branch", "--show-current"]).await?;
        (cwd, (!branch.is_empty()).then_some(branch))
    } else {
        let branch = field(args, "branch")?;
        (add(trees, root, branch).await?, Some(branch.to_string()))
    };
    if trees
        .iter()
        .any(|t| t.cwd == cwd && t.workspace != cwd || t.workspace == cwd && t.cwd != cwd)
    {
        return Err(RpcError::new(
            "This checkout already belongs to a workspace with linked worktrees",
        ));
    }
    Ok(Checkout {
        workspace: root.into(),
        cwd,
        agent: agent.into(),
        branch,
    })
}
