//! Pi and the standard ACP pickers describe thinking choices only for
//! the active model. Never guess another model's levels or let the browser
//! supply a config key. Only public labels and opaque ids leave the front.
use super::{Chat, Map, Proc, Result, RpcError, Settings, Value, json};

pub(super) fn supported(agent: &str) -> bool {
    matches!(agent, "pi" | "kimi" | "dsh")
}

#[derive(Default)]
pub(super) struct Live {
    pub models: Vec<Value>,
    pub current: Option<String>,
    effort: Option<String>,
    levels: Vec<String>,
    mode: Option<String>,
    modes: Vec<String>,
}

fn ids(values: &Value) -> Vec<String> {
    values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().or_else(|| v["value"].as_str()))
        .filter(|v| !v.is_empty() && v.len() <= 64)
        .map(str::to_owned)
        .collect()
}

fn pi_id(model: &Value) -> Option<String> {
    let provider = model["provider"].as_str()?;
    let id = model["id"].as_str()?;
    if provider.is_empty() || provider.contains('/') || id.is_empty() {
        return None;
    }
    Some(format!("{provider}/{id}"))
}

fn option<'a>(data: &'a Value, id: &str) -> &'a Value {
    data["configOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|opt| opt["type"] == "select" && opt["id"] == id)
        .unwrap_or(&Value::Null)
}

fn effort_key(agent: &str) -> &'static str {
    if agent == "kimi" {
        "thinking"
    } else {
        "reasoning_effort"
    }
}

fn acp_choices(agent: &str, data: &Value) -> Live {
    let model = option(data, "model");
    let effort = option(data, effort_key(agent));
    let mode = option(data, "mode");
    let mut choices = Live {
        current: model["currentValue"].as_str().map(str::to_owned),
        effort: effort["currentValue"].as_str().map(str::to_owned),
        levels: ids(&effort["options"]),
        mode: mode["currentValue"].as_str().map(str::to_owned),
        modes: ids(&mode["options"])
            .into_iter()
            .filter(|m| super::modes(agent).contains(&m.as_str()))
            .collect(),
        ..Default::default()
    };
    for row in model["options"].as_array().into_iter().flatten() {
        // DSH groups models by provider. Its option value is an opaque
        // string, even when it happens to contain serialized JSON.
        let group = row["options"].as_array();
        let provider = group.and_then(|_| row["name"].as_str());
        for item in group
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(row))
        {
            let Some(value) = item["value"].as_str() else {
                continue;
            };
            let name = item["name"].as_str().unwrap_or(value);
            let label = provider.map_or_else(|| name.to_owned(), |p| format!("{p} / {name}"));
            choices.push(value, &label);
        }
    }
    choices
}

impl Live {
    fn push(&mut self, value: &str, label: &str) {
        if value.trim().is_empty() || value.len() > 512 {
            return;
        }
        let mut row = json!({"value":value,"label":label});
        if self.current.as_deref() == Some(value) {
            row["efforts"] = json!(self.levels);
            row["default_effort"] = json!(self.effort);
        }
        self.models.push(row);
    }

    pub fn options(&self) -> Value {
        json!({"models":self.models,"current":self.current,"effort":self.effort,
            "modes":self.modes,"mode":self.mode,"active_model_only":true})
    }

    pub fn offers(&self, id: &str) -> bool {
        self.models.iter().any(|m| m["value"] == id)
    }
}

impl Chat {
    pub(super) async fn live_choices(&self, child: &Proc, agent: &str) -> Result<Live> {
        if agent != "pi" {
            return match self.control(child, "get_config_options", Map::new()).await {
                Ok(data) => Ok(acp_choices(agent, &data)),
                Err(error) => {
                    // A refused session/new leaves the ACP server listening
                    // without a session. Retry with a fresh handshake, e.g.
                    // after the user completes sign-in on the host.
                    self.session.stop_process().await;
                    Err(error)
                }
            };
        }
        let state = self.control(child, "get_state", Map::new()).await?;
        let models = self
            .control(child, "get_available_models", Map::new())
            .await?;
        let levels = self
            .control(child, "get_available_thinking_levels", Map::new())
            .await?;
        let mut choices = Live {
            current: pi_id(&state["model"]),
            effort: state["thinkingLevel"].as_str().map(str::to_owned),
            levels: ids(&levels["levels"]),
            ..Default::default()
        };
        // A single "off" means Pi has no thinking support for this model.
        if choices.levels == ["off"] {
            choices.levels.clear();
        }
        for model in models["models"].as_array().into_iter().flatten() {
            if let Some(id) = pi_id(model) {
                choices.push(&id, &id);
            }
        }
        Ok(choices)
    }

    async fn change_live(&self, child: &Proc, agent: &str, key: &str, value: &str) -> Result<Live> {
        let (kind, params) = match (agent, key) {
            ("pi", "model") => (
                "set_model",
                Map::from_iter([("model".into(), json!(value))]),
            ),
            ("pi", "thinking") => (
                "set_thinking_level",
                Map::from_iter([("level".into(), json!(value))]),
            ),
            ("pi", _) => return Err(RpcError::new("Unsupported Pi setting")),
            _ => (
                "set_config_option",
                Map::from_iter([
                    ("configId".into(), json!(key)),
                    ("value".into(), json!(value)),
                ]),
            ),
        };
        self.control(child, kind, params).await?;
        let fresh = self.live_choices(child, agent).await?;
        let actual = match key {
            "model" => &fresh.current,
            "mode" => &fresh.mode,
            _ => &fresh.effort,
        };
        if actual.as_deref() != Some(value) {
            return Err(RpcError::new(format!("{} did not apply {key}", self.label)));
        }
        Ok(fresh)
    }

    pub(super) async fn select_live_model(
        &self,
        child: &Proc,
        agent: &str,
        choices: Live,
        model: Option<&str>,
    ) -> Result<Live> {
        if let Some(model) = model
            && choices.current.as_deref() != Some(model)
        {
            if !choices.offers(model) {
                return Err(RpcError::new("This model is not available"));
            }
            return self.change_live(child, agent, "model", model).await;
        }
        Ok(choices)
    }

    pub(super) async fn apply_live(
        &self,
        child: &Proc,
        agent: &str,
        settings: &Settings,
        choices: Live,
    ) -> Result<Live> {
        let mut choices = self
            .select_live_model(child, agent, choices, settings.model.as_deref())
            .await?;
        if let Some(level) = &settings.effort {
            if !choices.levels.contains(level) {
                return Err(RpcError::new(
                    "This model does not support that reasoning effort",
                ));
            }
            if choices.effort.as_ref() != Some(level) {
                let key = if agent == "pi" {
                    "thinking"
                } else {
                    effort_key(agent)
                };
                choices = self.change_live(child, agent, key, level).await?;
            }
        }
        if let Some(mode) = &settings.mode {
            if !choices.modes.contains(mode) {
                return Err(RpcError::new("Unsupported permission mode"));
            }
            // A loaded Kimi session can advertise Default while still
            // planning. An explicit selection must leave Plan in that case.
            if choices.mode.as_ref() != Some(mode) || (agent == "kimi" && mode == "default") {
                choices = self.change_live(child, agent, "mode", mode).await?;
            }
        }
        Ok(choices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsh_preserves_opaque_ids_but_only_exposes_levels_for_the_active_model() {
        let id = r#"["provider","some/model"]"#;
        let data = json!({"configOptions":[
            {"id":"model","type":"select","currentValue":id,"options":[
                {"group":"provider","name":"Team","options":[{"value":id,"name":"Pro"},{"value":"next","name":"Next"}]}
            ]},
            {"id":"reasoning_effort","type":"select","currentValue":"high","options":[{"value":"low"},{"value":"high"}]},
            {"id":"mode","type":"select","options":[{"value":"yolo"}]}
        ]});
        let choices = acp_choices("dsh", &data);
        assert_eq!(choices.models[0]["value"], id);
        assert_eq!(choices.models[0]["label"], "Team / Pro");
        assert_eq!(choices.models[0]["efforts"], json!(["low", "high"]));
        assert!(choices.models[1].get("efforts").is_none());
        assert!(choices.modes.is_empty());
    }

    #[test]
    fn kimi_thinking_and_plan_must_be_offered() {
        let mut data = json!({"configOptions":[
            {"id":"model","type":"select","currentValue":"main","options":[{"value":"main"}]},
            {"id":"thinking","type":"select","currentValue":"on","options":[{"value":"on"},{"value":"off"}]},
            {"id":"mode","type":"select","options":[{"value":"plan"},{"value":"auto"},{"value":"yolo"}]}
        ]});
        let choices = acp_choices("kimi", &data);
        assert_eq!(choices.modes, ["plan"]);
        assert_eq!(choices.models[0]["efforts"], json!(["on", "off"]));
        data["configOptions"].as_array_mut().unwrap().truncate(1);
        let next = acp_choices("kimi", &data);
        assert!(next.levels.is_empty());
        assert!(next.modes.is_empty());
    }
}
