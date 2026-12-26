//! Per-tab preferences. Only the driver's own model ids and the modes
//! below are selectable. No arbitrary control request comes from the browser.
mod live;

use super::{Chat, Result, RpcError, project};
use roamgate_conversation::session::Proc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
}

pub(super) fn supported(agent: &str) -> bool {
    live::supported(agent) || matches!(agent, "codex" | "claude" | "agy" | "maki")
}

fn modes(agent: &str) -> &'static [&'static str] {
    match agent {
        "codex" => &["read-only", "default"],
        "claude" => &["plan", "default", "acceptEdits"],
        "kimi" => &["plan", "default"],
        _ => &[],
    }
}

fn codex_models(data: &Value) -> Vec<Value> {
    let mut models = Vec::new();
    for m in data.as_array().into_iter().flatten() {
        if m["hidden"] == true {
            continue;
        }
        let Some(id) = m["id"].as_str().or_else(|| m["model"].as_str()) else {
            continue;
        };
        let label = m["displayName"]
            .as_str()
            .filter(|l| !l.is_empty())
            .unwrap_or(id);
        let efforts: Vec<_> = m["supportedReasoningEfforts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["reasoningEffort"].as_str())
            .filter(|value| !value.is_empty() && value.len() <= 64)
            .collect();
        models.push(json!({
            "value": id, "label": label, "efforts": efforts,
            "default_effort": m["defaultReasoningEffort"]
        }));
    }
    models
}

impl Settings {
    fn validate(&self, agent: &str, models: &[Value], old: &Settings) -> Result<()> {
        if let Some(mode) = &self.mode
            && !modes(agent).contains(&mode.as_str())
        {
            return Err(RpcError::new("Unsupported permission mode"));
        }
        // Omitting an override does not undo it on an already running CLI.
        if old.mode.is_some() && self.mode.is_none() || old.model.is_some() && self.model.is_none()
        {
            return Err(RpcError::new("Select a replacement for the saved setting"));
        }
        let row = if let Some(id) = &self.model {
            models
                .iter()
                .find(|m| m["value"] == *id)
                .ok_or_else(|| RpcError::new("This model is not available"))?
        } else {
            &Value::Null
        };
        let efforts = row["efforts"].as_array();
        if let Some(effort) = &self.effort {
            if !efforts.is_some_and(|opts| opts.iter().any(|v| v == effort)) {
                return Err(RpcError::new(
                    "This model does not support that reasoning effort",
                ));
            }
        } else if agent == "codex" && efforts.is_some_and(|opts| !opts.is_empty()) {
            return Err(RpcError::new("Choose a reasoning effort for this model"));
        }
        Ok(())
    }
}

impl Chat {
    pub(super) async fn start_agent(&self) -> Result<Proc> {
        self.session
            .ensure_process(false)
            .await
            .map_err(RpcError::new)?
            .ok_or_else(|| RpcError::new("Agent did not start"))
    }

    async fn control(&self, child: &Proc, kind: &str, params: Map<String, Value>) -> Result<Value> {
        let answer = self
            .session
            .control(child, kind, params, 10000)
            .await
            .ok_or_else(|| RpcError::new(format!("{} did not answer in time", self.label)))?;
        if let Some(error) = answer.error.filter(|e| !e.is_empty()) {
            return Err(RpcError::new(error));
        }
        Ok(Value::Object(answer.response.unwrap_or_default()))
    }

    pub(super) async fn options(&self, op: &str, args: &Value) -> Result<Value> {
        let (agent, cwd, saved) = {
            let r = self.view.record.lock().unwrap();
            (r.agent.clone(), r.cwd.clone(), r.settings.clone())
        };
        if !supported(&agent) {
            return Err(RpcError::new("This agent has no chat settings"));
        }
        if self.session.busy() {
            return Err(RpcError::new("Wait for this turn to finish"));
        }
        if project(&cwd).await? != cwd {
            return Err(RpcError::new("Project directory changed"));
        }
        let child = self.start_agent().await?;
        if live::supported(&agent) {
            let mut choices = self.live_choices(&child, &agent).await?;
            if op == "options" {
                // Restore the saved model after a restart to discover its
                // levels. If it disappeared, still offer a replacement.
                if let Some(model) = saved.model.as_deref()
                    && choices.offers(model)
                {
                    choices = self
                        .select_live_model(&child, &agent, choices, Some(model))
                        .await?;
                }
                return Ok(json!({"settings":saved,"options":choices.options()}));
            }
            let settings: Settings = serde_json::from_value(args["settings"].clone())
                .map_err(|_| RpcError::new("Invalid chat settings"))?;
            settings.validate(&agent, &choices.models, &saved)?;
            let choices = self.apply_live(&child, &agent, &settings, choices).await?;
            self.save_settings(&saved, &settings);
            return Ok(json!({"settings":settings,"options":choices.options()}));
        }
        let (mut models, current, effort) = if agent == "codex" {
            let data = self.control(&child, "model_options", Map::new()).await?;
            (
                codex_models(&data["models"]),
                data["model"].clone(),
                data["effort"].clone(),
            )
        } else {
            let models =
                self.session.list_models().await.ok_or_else(|| {
                    RpcError::new(format!("{} did not list its models", self.label))
                })?;
            (models, json!(self.session.model()), Value::Null)
        };
        models.retain(|m| {
            m["disabled"] != true
                && m["value"]
                    .as_str()
                    .is_some_and(|id| !id.trim().is_empty() && id.len() <= 256)
        });
        if op == "options" {
            return Ok(
                json!({"settings":saved, "options":{"models":models, "modes":modes(&agent),"current":current,"effort":effort}}),
            );
        }
        let settings: Settings = serde_json::from_value(args["settings"].clone())
            .map_err(|_| RpcError::new("Invalid chat settings"))?;
        settings.validate(&agent, &models, &saved)?;
        self.save_settings(&saved, &settings);
        Ok(json!({"settings":settings}))
    }

    fn save_settings(&self, saved: &Settings, settings: &Settings) {
        if settings != saved {
            self.view.record.lock().unwrap().settings = settings.clone();
            self.view.changed();
            self.view.save();
        }
    }

    // Reapply for each turn, including after a restart. On refusal leave
    // the message unsent so it can be retried with different preferences.
    pub(super) async fn apply_settings(&self, child: &Proc) -> Result<()> {
        let (agent, settings) = {
            let record = self.view.record.lock().unwrap();
            (record.agent.clone(), record.settings.clone())
        };
        if live::supported(&agent) {
            // Wait for ACP session/new even without overrides, so startup
            // errors (e.g. missing login) fail before accepting the prompt.
            if agent != "pi" || settings != Settings::default() {
                let choices = self.live_choices(child, &agent).await?;
                self.apply_live(child, &agent, &settings, choices).await?;
            }
            return Ok(());
        }
        if let Some(model) = settings.model {
            self.session
                .set_model(&model)
                .await
                .map_err(RpcError::new)?;
        }
        if let Some(effort) = settings.effort {
            self.control(
                child,
                "set_effort",
                Map::from_iter([("effort".into(), json!(effort))]),
            )
            .await?;
        }
        if let Some(mode) = settings.mode {
            if !modes(&agent).contains(&mode.as_str()) {
                return Err(RpcError::new("Unsupported permission mode"));
            }
            let kind = if agent == "claude" {
                "set_permission_mode"
            } else {
                "set_mode"
            };
            self.control(child, kind, Map::from_iter([("mode".into(), json!(mode))]))
                .await?;
        }
        Ok(())
    }
}
