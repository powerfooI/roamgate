//! `bridge.work.*` (server/src/work/rpc.ts): the Work board for every
//! browser, machine-wide. The pages read the board and write the user's
//! changes; agents write through the tools with `by: agent`.

use serde_json::{Value, json};

use crate::model::By;
use crate::service::{WorkMeta, WorkService};
use crate::store::{Params, WorkError, WorkResult};
use crate::text::slice_utf16;

pub fn is_work_method(method: &str) -> bool {
    method.starts_with("bridge.work.")
}

fn meta_of(params: &Params) -> WorkMeta {
    if params.get("by").and_then(Value::as_str) == Some("agent") {
        WorkMeta {
            by: By::Agent,
            caller: None,
            address: None,
            subagent: None,
            summary: params
                .get("summary")
                .and_then(Value::as_str)
                .map(|summary| slice_utf16(summary, 200).to_owned()),
        }
    } else {
        WorkMeta::user()
    }
}

/// A `bridge.work.*` call's result.
pub async fn handle_work_rpc(
    service: &WorkService,
    method: &str,
    params: &Params,
) -> WorkResult<Value> {
    let meta = meta_of(params);
    Ok(match method {
        "bridge.work.board" => service.board().await?,
        "bridge.work.list" => json!({"items": service.list(params, None).await?}),
        "bridge.work.place" => match service.place(params).await? {
            Some(board) => json!({"project": board.project, "new": board.new}),
            None => json!({"project": null, "new": false}),
        },
        "bridge.work.project.set" => json!({"project": service.project_set(params, &meta).await?}),
        "bridge.work.add" => {
            let added = service.add_or_update(params, &meta).await?;
            let mut out = json!({"item": added.item});
            if added.updated {
                out["updated"] = json!(true);
            }
            out
        }
        "bridge.work.update" => json!({"item": service.update(params, &meta).await?}),
        "bridge.work.done" => json!({"item": service.done(params, &meta)?}),
        "bridge.work.reopen" => json!({"item": service.reopen(params, &meta).await?}),
        "bridge.work.remove" => json!({"item": service.remove(params, &meta)?}),
        "bridge.work.threads" => {
            let reference = params
                .get("item")
                .and_then(Value::as_str)
                .ok_or_else(|| WorkError::invalid("item is required"))?;
            let open = params.get("open") == Some(&Value::Bool(true));
            let snapshot = service.threads(reference, open).await?;
            json!({"snapshot": snapshot.map(|snapshot| snapshot.raw)})
        }
        "bridge.work.promote" => json!({"item": service.promote(params, &meta).await?}),
        "bridge.work.owner_target" => {
            json!({"target": service.owner_target(params).await?.map(|target| target.to_json())})
        }
        "bridge.work.session_target" => match service.session_target(params).await? {
            Ok(target) => json!({"target": target.to_json()}),
            Err(miss) => json!({"target": null, "reason": miss.as_str()}),
        },
        "bridge.work.link_target" => {
            json!({"target": service.link_target(params).await?.to_json()})
        }
        "bridge.work.branch" => service.branch(params).await?,
        // The items ids written in a text name (a chat's "item 1a2b3c4d"),
        // for the page to link them.
        "bridge.work.locate" => {
            let ids: Vec<String> = params
                .get("ids")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            json!({"found": service.locate(&ids)})
        }
        "bridge.work.adopt" => json!({"item": service.adopt(params, &meta).await?}),
        // A design repository's RFCs and tracking files, moved onto the
        // board once (crate::import).
        "bridge.work.import_docs" => {
            serde_json::to_value(crate::import::import_docs(service, params).await?).expect("JSON")
        }
        "bridge.work.check" => serde_json::to_value(service.check().await?).expect("JSON"),
        other => {
            return Err(WorkError::not_found(format!(
                "unknown method {}",
                slice_utf16(other, 60)
            )));
        }
    })
}
