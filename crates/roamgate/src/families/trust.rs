//! Folders the user trusted, shared between the agents (roamgate-trust):
//! a pass over a connection's machine, on this one or over its SSH
//! command, before each agent start Roamgate makes there and when the
//! Settings view lists them; and that view's calls
//! (`settings.trusted_folders.*`, served by the settings family).

use std::time::Duration;

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_channel::family::FamilyContext;
use roamgate_channel::protocol::RpcError;
use roamgate_trust::local::LocalPlaces;
use roamgate_trust::remote::RunFuture;
use roamgate_trust::{Report, StartRequest, TrustList};
use serde_json::{Value, json};

use super::conversation::{connection_host, run_argv_input};

/// One SSH command of a remote pass.
const REMOTE_TIMEOUT: Duration = Duration::from_secs(15);

fn data() -> DataContext {
    DataContext::from_env(&ProcessEnv)
}

/// Roamgate's list (`<data>/trusted-folders.json`).
pub(crate) fn list() -> TrustList {
    TrustList::in_data_root(&data().data_root())
}

fn local_places() -> LocalPlaces {
    let data = data();
    LocalPlaces::from_process(data.home.clone(), data.data_root())
}

/// Whether sharing is on (`conversation.share_trust`, on by default).
pub(crate) async fn sharing(cx: &FamilyContext) -> bool {
    super::settings::read_shared(cx)
        .await
        .conversation_share_trust()
}

/// One pass over the machine of `connection_id`: what its stores trust
/// joins the list, what the user removed is forgotten there, and a start
/// in a folder the list covers is trusted in that agent's stores first.
pub(crate) async fn pass(
    cx: &FamilyContext,
    connection_id: &str,
    start: Option<StartRequest>,
) -> Result<Report, String> {
    let (_, ssh) = connection_host(cx, Some(connection_id))
        .await
        .map_err(|error| error.message)?;
    let list = list();
    let now = cx.clock.now();
    match ssh {
        None => {
            let id = connection_id.to_owned();
            tokio::task::spawn_blocking(move || {
                roamgate_trust::local::sync(&list, &id, &local_places(), start.as_ref(), now)
            })
            .await
            .map_err(|error| error.to_string())
        }
        Some(ssh) => {
            let run = move |command: String, input: Vec<u8>| -> RunFuture {
                let argv = ssh.argv(&command);
                Box::pin(async move { run_argv_input(argv, Some(input), REMOTE_TIMEOUT).await })
            };
            roamgate_trust::remote::sync(&run, &list, connection_id, start.as_ref(), now).await
        }
    }
}

/// Logs a pass's outcome when it did or skipped anything.
pub(crate) fn describe(report: &Report) -> Option<Value> {
    if report.written.is_empty()
        && report.skipped.is_empty()
        && report.added == 0
        && report.unreadable.is_empty()
    {
        return None;
    }
    Some(json!({
        "added": report.added,
        "covered": report.covered,
        "written": report.written,
        "skipped": report
            .skipped
            .iter()
            .map(|(path, why)| format!("{path}: {why}"))
            .collect::<Vec<_>>(),
        "unreadable": report.unreadable,
    }))
}

/// `settings.trusted_folders.get` / `.remove`: the connection's list,
/// after a pass that brings it up to date (when sharing is on).
pub(crate) async fn rpc(
    cx: &FamilyContext,
    method: &str,
    params: &Value,
    connection_id: Option<&str>,
) -> Result<Value, RpcError> {
    let connection_id =
        connection_id.ok_or_else(|| RpcError::new(format!("{method} needs a connection")))?;
    let list = list();
    match method {
        "settings.trusted_folders.get" => {
            let allowed = params.as_object().is_some_and(|object| object.is_empty());
            if !allowed {
                return Err(RpcError::new(
                    "settings.trusted_folders.get takes no parameters",
                ));
            }
        }
        "settings.trusted_folders.remove" => {
            let path = params
                .as_object()
                .filter(|object| object.len() == 1)
                .and_then(|object| object.get("path"))
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .ok_or_else(|| {
                    RpcError::new("settings.trusted_folders.remove takes only a path")
                })?;
            list.remove(connection_id, path)
                .map_err(|error| RpcError::new(error.to_string()))?;
        }
        _ => return Err(RpcError::new(format!("unknown method {method}"))),
    }
    let mut error = None;
    if sharing(cx).await
        && let Err(failed) = pass(cx, connection_id, None).await
    {
        error = Some(failed);
    }
    let host = list.host(connection_id);
    let mut reply = json!({
        "folders": host.folders.iter().map(|folder| json!({
            "path": folder.path,
            "from": folder.from,
            "added_at": folder.added_at,
        })).collect::<Vec<_>>(),
        "pending_removal": host.removed,
    });
    if let Some(error) = error {
        reply["error"] = json!(error);
    }
    Ok(reply)
}

/// A start's request from its agent id, cwd and profile environment;
/// None for an agent with no trust store.
pub(crate) fn start_request(
    agent: &str,
    cwd: &str,
    env: Vec<(String, String)>,
) -> Option<StartRequest> {
    let agent = roamgate_trust::Agent::from_id(agent)?;
    (!cwd.is_empty()).then(|| StartRequest {
        agent,
        cwd: cwd.to_owned(),
        env,
    })
}
