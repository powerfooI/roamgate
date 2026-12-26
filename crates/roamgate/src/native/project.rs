//! Read-only project views use the same checkout helpers as the terminal
//! workspace. The project root is taken only from the selected conversation.
use std::path::Path;
use std::sync::Arc;

use roamgate_channel::protocol::RpcError;
use roamgate_git::diff::{FilesArgs, SummaryArgs, read_diff_file, read_diff_summary};
use roamgate_git::exec::LocalRunner;
use roamgate_git::{GitContext, sanitize_explorer_path};
use roamgate_workspace::local_files::{list_local_files, read_local_file};
use serde_json::{Value, json};

use super::Result;

pub(super) fn local() -> GitContext {
    GitContext::local(Arc::new(LocalRunner::system()))
}

fn relative(value: &Value) -> Result<String> {
    let raw = value.as_str().unwrap_or_default();
    let path = sanitize_explorer_path(Some(value)).map_err(|e| RpcError::new(e.to_string()))?;
    if roamgate_workspace::file_paths::is_absolute(raw)
        || Path::new(&path).is_absolute()
        || raw.starts_with('\\')
    {
        return Err(RpcError::new("Expected a relative project path"));
    }
    Ok(path)
}

pub(super) async fn inspect(root: String, id: &str, op: &str, args: &Value) -> Result<Value> {
    if super::project(&root).await? != root {
        return Err(RpcError::new("Project directory changed"));
    }
    let path = relative(&args["path"])?;
    match op {
        "files" | "preview" => {
            let list = op == "files";
            tokio::task::spawn_blocking(move || {
                if list {
                    let result = list_local_files(&root, &path, false, false)
                        .map_err(|e| RpcError::new(e.message))?;
                    Ok(json!({"entries":result.entries,"truncated":result.truncated}))
                } else {
                    let file =
                        read_local_file(&root, &path).map_err(|e| RpcError::new(e.message))?;
                    Ok(json!({"text":file.decoded.text,"truncated":file.truncated}))
                }
            })
            .await
            .map_err(|e| RpcError::new(e.to_string()))?
        }
        "changes" => {
            let summary = read_diff_summary(SummaryArgs {
                cx: &local(),
                workspace_id: id,
                workspace: &Value::Null,
                root: &root,
                params: &Value::Null,
                last_steps: None,
            })
            .await
            .map_err(|e| RpcError::new(e.to_string()))?;
            Ok(json!({"entries":summary["entries"]}))
        }
        "diff" => {
            let old = relative(&args["old_path"])?;
            // A no-index diff can read an untracked file. Check its real
            // path too, including intermediate directory links.
            if args["kind"] == "untracked" {
                let target = tokio::fs::canonicalize(Path::new(&root).join(&path))
                    .await
                    .map_err(|e| RpcError::new(e.to_string()))?;
                if !target.starts_with(&root) || !target.is_file() {
                    return Err(RpcError::new("Invalid untracked file"));
                }
            }
            let params = json!({"path":path,"kind":args["kind"],"old_path":old});
            let file = read_diff_file(FilesArgs {
                cx: &local(),
                workspace_id: id,
                root: &root,
                params: &params,
                last_steps: None,
            })
            .await
            .map_err(|e| RpcError::new(e.to_string()))?;
            Ok(json!({"text":file["diff"],"truncated":file["truncated"]}))
        }
        _ => unreachable!(),
    }
}
