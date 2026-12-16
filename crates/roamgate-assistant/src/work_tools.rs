//! Ranger's tools over the Work board (`assistant/work-tools.ts`):
//! read-only, the agents' `work_list` (roamgate-work's tools) run for the
//! user. `work_boards` is `work_list {boards: true}`, `work_items` its item
//! filters, `work_item` `work_list {item}`. Their names, schemas and
//! parameter checks are the catalog's ([`crate::tools`]); this is their
//! handler.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

use crate::errors::AssistantResult;
use crate::tools::{BoxFuture, Handler, ToolResult};

/// Runs the board's `work_list` with these parameters: its answer's text.
pub type WorkList = Arc<
    dyn Fn(Value, Option<CancellationToken>) -> BoxFuture<AssistantResult<String>> + Send + Sync,
>;

/// The `work_list` parameters of a Ranger work tool (by its kind), from
/// its checked parameters.
pub fn work_list_params(kind: &str, params: &Value) -> Value {
    match kind {
        "boards" => json!({"boards": true}),
        "item" => json!({"item": params.get("item").cloned().unwrap_or(Value::Null)}),
        _ => {
            let mut out = Map::new();
            for key in ["project", "state", "open", "tags", "query", "workspace"] {
                if let Some(value) = params.get(key).filter(|value| !value.is_null()) {
                    out.insert(key.into(), value.clone());
                }
            }
            Value::Object(out)
        }
    }
}

/// The handler of Ranger's work tools.
pub fn work_tool_handler(list: WorkList) -> Handler {
    Arc::new(move |kind, params, signal| {
        let list = list.clone();
        Box::pin(async move {
            let text = list(work_list_params(kind, &params), signal).await?;
            Ok(ToolResult::text(text))
        })
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::errors::AssistantError;
    use crate::tools::{Family, call_tool};

    fn recording() -> (WorkList, Arc<Mutex<Vec<Value>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let list: WorkList = Arc::new(move |params, _| {
            kept.lock().unwrap().push(params);
            Box::pin(async { Ok("listed".to_owned()) })
        });
        (list, seen)
    }

    #[tokio::test]
    async fn each_tool_is_a_work_list_call() {
        let (list, seen) = recording();
        let handler = work_tool_handler(list);
        for (name, params) in [
            ("work_boards", json!({})),
            (
                "work_items",
                json!({"project": "gym", "open": true, "query": "squat"}),
            ),
            ("work_items", json!({"state": "you"})),
            ("work_item", json!({"item": "98e95ece"})),
        ] {
            let result = call_tool(Family::Work, name, params, &handler, None)
                .await
                .unwrap();
            assert_eq!(result.text, "listed");
        }
        assert_eq!(
            *seen.lock().unwrap(),
            [
                json!({"boards": true}),
                json!({"project": "gym", "open": true, "query": "squat"}),
                json!({"state": "you"}),
                json!({"item": "98e95ece"}),
            ]
        );
    }

    #[tokio::test]
    async fn the_tools_take_nothing_beyond_their_reads() {
        let (list, seen) = recording();
        let handler = work_tool_handler(list);
        for (name, params) in [
            ("work_boards", json!({"boards": false})),
            ("work_items", json!({"owner": "desktop/w1:p1"})),
            ("work_items", json!({"item": "98e95ece"})),
            ("work_items", json!({"state": "later"})),
            ("work_item", json!({})),
            ("work_item", json!({"item": "98e95ece", "versions": true})),
        ] {
            let error = call_tool(Family::Work, name, params, &handler, None)
                .await
                .unwrap_err();
            assert_eq!(error.message(), "Invalid work board tool parameters.");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_board_s_refusals_reach_the_model_and_its_failures_are_masked() {
        let refusing: WorkList =
            Arc::new(|_, _| Box::pin(async { Err(AssistantError::user("no such item")) }));
        let error = call_tool(
            Family::Work,
            "work_item",
            json!({"item": "zzzzzzzz"}),
            &work_tool_handler(refusing),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.message(), "no such item");
        let failing: WorkList =
            Arc::new(|_, _| Box::pin(async { Err(AssistantError::internal("socket gone")) }));
        let error = call_tool(
            Family::Work,
            "work_boards",
            json!({}),
            &work_tool_handler(failing),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.message(), "The Work board is unavailable right now.");
    }
}
