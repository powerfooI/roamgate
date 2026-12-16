//! Local model discovery. Listing connections never contacts a provider or runs
//! a credential command. Secrets stay separate from the public catalog.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use roamgate_base::paths::DataContext;
use roamgate_base::private::read_private_file;
use serde_json::{Value, json};

use super::{Native, Result, error, text};
use crate::driver::SaveModels;
use crate::wire::{ASSISTANT_THINKING_LEVELS, is_model_api, is_model_endpoint};

static BUILTINS: LazyLock<Value> = LazyLock::new(|| {
    let mut catalog: Value =
        serde_json::from_str(include_str!("catalog.json")).expect("Ranger model metadata");
    let mut legacy = catalog["azure"].clone();
    legacy["label"] = json!("Azure OpenAI (legacy ID)");
    catalog["azure-openai-responses"] = legacy;
    catalog
});
static AUTH_WRITE: Mutex<()> = Mutex::new(());

pub(super) struct Settings {
    dir: PathBuf,
    data: DataContext,
    auth: Value,
    providers: Value,
}

pub(super) struct Connection {
    pub provider: String,
    pub api: String,
    pub base: String,
    pub id: String,
    pub key: String,
    pub oauth: bool,
    pub account: Option<String>,
    pub effort: String,
    pub limit: u64,
    pub headers: Value,
}

fn read(data: &DataContext, path: &Path, default: Value) -> Result<Value> {
    data.assert_safe_data_path(path)
        .map_err(|_| error("Invalid model storage path"))?;
    let bytes = read_private_file(path, 3_000_000, "Invalid model storage")
        .map_err(|_| error("Cannot read model configuration"))?;
    let Some(bytes) = bytes else {
        return Ok(default);
    };
    // Accept the line comments, BOM and trailing commas in imported models.json.
    let mut clean = Vec::new();
    let (mut quoted, mut escape, mut comment) = (false, false, false);
    for &b in bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes) {
        if comment {
            if b != b'\n' {
                continue;
            }
            comment = false;
        }
        if quoted {
            if !escape && b == b'"' {
                quoted = false
            }
            escape = !escape && b == b'\\';
        } else if b == b'"' {
            quoted = true;
        } else if b == b'/' && clean.last() == Some(&b'/') {
            clean.pop();
            comment = true;
            continue;
        } else if b == b'}' || b == b']' {
            while clean.last().is_some_and(u8::is_ascii_whitespace) {
                clean.pop();
            }
            if clean.last() == Some(&b',') {
                clean.pop();
            }
        }
        clean.push(b);
    }
    serde_json::from_slice::<Value>(&clean)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| error("Invalid model configuration"))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}

fn api_key(provider: &str, credential: &Value, definition: &Value) -> Option<String> {
    if let Some(key) = credential["key"]
        .as_str()
        .or_else(|| credential["access"].as_str())
        .or_else(|| definition["apiKey"].as_str())
    {
        if key.starts_with('!') || key.is_empty() {
            return None;
        }
        return Some(
            if definition["apiKey"].as_str() == Some(key)
                && key
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            {
                env(key)?
            } else {
                key.to_string()
            },
        );
    }
    BUILTINS.get(provider)?;
    let names: &[&str] = match provider {
        "google" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "google-vertex" => &["GOOGLE_CLOUD_ACCESS_TOKEN"],
        "amazon-bedrock" => &["AWS_BEARER_TOKEN_BEDROCK"],
        "anthropic" => &[
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_OAUTH_TOKEN",
        ],
        "azure" | "azure-openai-responses" => &["AZURE_OPENAI_API_KEY"],
        "github-copilot" => &["COPILOT_API_KEY"],
        "opencode-go" => &["OPENCODE_GO_API_KEY", "OPENCODE_API_KEY"],
        "vercel-ai-gateway" => &["AI_GATEWAY_API_KEY"],
        "huggingface" => &["HF_TOKEN"],
        "kimi-coding" => &["KIMI_API_KEY"],
        "zai" | "zai-coding-cn" => &["ZAI_API_KEY", "Z_API_KEY"],
        _ => &[],
    };
    names.iter().find_map(|n| env(n)).or_else(|| {
        env(&format!(
            "{}_API_KEY",
            provider.to_ascii_uppercase().replace('-', "_")
        ))
    })
}

fn merge(into: &mut Value, from: &Value) {
    if let Some(fields) = from.as_object() {
        for (k, v) in fields {
            into[k] = v.clone();
        }
    }
}

fn levels(m: &Value) -> Vec<&str> {
    if m["reasoning"] == false {
        return vec!["off"];
    }
    ASSISTANT_THINKING_LEVELS
        .into_iter()
        .filter(|level| {
            if let Some(map) = m["thinkingLevelMap"].get(level) {
                return !map.is_null();
            }
            if let Some(levels) = m["levels"].as_array() {
                return levels.iter().any(|v| v == level);
            }
            *level == "off" || (m["reasoning"] == true && !matches!(*level, "max" | "xhigh"))
        })
        .collect()
}

impl Native {
    pub(super) fn settings(&self, source: &str) -> Result<Settings> {
        let dir = match source {
            "assistant" => self.credentials.clone(),
            "pi" => env("PI_CODING_AGENT_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| self.data.home.join(".pi/agent")),
            _ => return Err(error("Invalid credential source")),
        };
        let auth = read(&self.data, &dir.join("auth.json"), json!({}))?;
        let providers = read(
            &self.data,
            &dir.join("models.json"),
            json!({"providers":{}}),
        )?;
        if !providers["providers"].is_object() {
            return Err(error("Invalid model configuration"));
        }
        Ok(Settings {
            dir,
            data: self.data.clone(),
            auth,
            providers,
        })
    }
}

impl Settings {
    pub(super) fn store(&self, id: &str, credential: Value) -> Result<()> {
        let _guard = AUTH_WRITE.lock().unwrap();
        let path = self.dir.join("auth.json");
        let mut auth = read(&self.data, &path, json!({}))?;
        if auth[id] != self.auth[id] {
            return Err(error("Credentials changed. Try signing in again."));
        }
        auth[id] = credential;
        self.data
            .replace_data_file(&path, auth.to_string().as_bytes(), 0o600)
            .map_err(|_| error("Cannot save provider credentials"))
    }

    pub(super) fn credential(&self, id: &str) -> &Value {
        &self.auth[id]
    }

    fn models(&self, id: &str) -> Vec<Value> {
        let custom = &self.providers["providers"][id];
        let mut models = BUILTINS[id]["models"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for m in &mut models {
            for name in ["api", "baseUrl", "headers"] {
                if let Some(v) = custom.get(name) {
                    m[name] = v.clone()
                }
            }
        }
        for item in custom["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["id"].is_string())
        {
            if let Some(old) = models.iter_mut().find(|m| m["id"] == item["id"]) {
                merge(old, item);
            } else {
                let mut m = json!({"baseUrl":custom["baseUrl"],"api":custom["api"],"headers":custom["headers"]});
                merge(&mut m, item);
                models.push(m);
            }
        }
        for m in &mut models {
            let override_entry = &custom["modelOverrides"][text(m, "id")];
            merge(m, override_entry);
        }
        models.retain(|m| m.get("type").is_none_or(|t| t == "chat"));
        models
    }

    pub(super) fn catalog(&self) -> Value {
        let saved = &self.providers["providers"];
        let ids: BTreeSet<_> = BUILTINS
            .as_object()
            .unwrap()
            .keys()
            .chain(saved.as_object().unwrap().keys())
            .collect();
        let mut providers = vec![];
        let mut models = vec![];
        for id in ids {
            if id == "claude-code" {
                continue;
            }
            let custom = &saved[id];
            let builtin = &BUILTINS[id];
            let cred = &self.auth[id];
            let configured = api_key(id, cred, custom).is_some();
            let methods = if id == "openai-codex" {
                json!(["oauth"])
            } else if id == "kimi-coding" {
                json!(["oauth", "api_key"])
            } else {
                json!(["api_key"])
            };
            let mut p = json!({"id":id,"label":builtin["label"].as_str().unwrap_or(id),"configured":configured,"methods":methods});
            if matches!(text(cred, "type"), "oauth" | "api_key") {
                p["credential_method"] = cred["type"].clone()
            }
            if builtin.is_null()
                && is_model_endpoint(&custom["baseUrl"])
                && is_model_api(&custom["api"])
            {
                p["custom"] = json!({"base_url":custom["baseUrl"],"api":custom["api"]});
            }
            providers.push(p);
            if !configured {
                continue;
            }
            for model in self.models(id) {
                let efforts = levels(&model);
                let mut m = json!({"provider":id,"id":model["id"],"label":model["name"].as_str().unwrap_or(text(&model,"id")),"thinking_levels":efforts});
                if let Some(first) = efforts.first() {
                    m["default_thinking_level"] = json!(
                        efforts
                            .iter()
                            .find(|v| **v == text(&model, "effort"))
                            .unwrap_or(first)
                    )
                }
                if builtin.is_null()
                    && is_model_endpoint(&model["baseUrl"])
                    && is_model_api(&model["api"])
                {
                    m["custom"] = json!({"base_url":model["baseUrl"],"api":model["api"]});
                    if model["reasoning"].is_boolean() {
                        m["custom"]["reasoning"] = model["reasoning"].clone()
                    }
                }
                models.push(m);
            }
        }
        json!({"providers":providers,"models":models})
    }

    pub(super) fn configure(&mut self, input: &Value, save: SaveModels) -> Result<()> {
        let id = text(input, "provider");
        if BUILTINS.get(id).is_some() || id.is_empty() || id == "claude-code" {
            return Err(error("Use a distinct custom provider identifier"));
        }
        if !is_model_endpoint(&input["base_url"]) || !is_model_api(&input["api"]) {
            return Err(error("Invalid model configuration"));
        }
        let provider = &mut self.providers["providers"][id];
        let key = text(input, "api_key").trim();
        if key.starts_with('!') {
            return Err(error("Credential commands are not supported"));
        }
        // A provider shares one secret across all of its models. Never let a
        // model edit redirect this secret to a second endpoint.
        if !provider.is_null() && provider["baseUrl"] != input["base_url"] {
            return Err(error("Use a separate provider ID for each endpoint"));
        }
        if key.is_empty() && (provider.is_null() || api_key(id, &self.auth[id], provider).is_none())
        {
            return Err(error("Enter an API key for this provider"));
        }
        if provider.is_null() {
            *provider = json!({"baseUrl":input["base_url"],"api":input["api"],"models":[]});
        }
        if !provider.is_object() {
            return Err(error("Invalid model configuration"));
        }
        if provider["models"].is_null() {
            provider["models"] = json!([])
        }
        let ids = input["models"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![input["model"].clone()]);
        for name in ids {
            let model_id = name.as_str().ok_or_else(|| error("Invalid model"))?;
            let overrides = provider["modelOverrides"][model_id].clone();
            let models = provider["models"]
                .as_array_mut()
                .ok_or_else(|| error("Invalid model configuration"))?;
            let n = models
                .iter()
                .position(|m| m["id"] == name)
                .unwrap_or_else(|| {
                    models.push(json!({"id":name}));
                    models.len() - 1
                });
            let model = &mut models[n];
            if model.get("type").is_some_and(|t| t != "chat") {
                return Err(error("Select a chat model"));
            }
            model["api"] = input["api"].clone();
            model["baseUrl"] = input["base_url"].clone();
            let mut changes = json!({});
            if let Some(levels) = input["thinking_levels"].as_array() {
                changes["reasoning"] = json!(levels.iter().any(|level| level != "off"));
                let mut map = json!({});
                for level in ASSISTANT_THINKING_LEVELS {
                    if !levels.iter().any(|v| v == level) {
                        map[level] = Value::Null;
                    } else if let Some(value) = overrides["thinkingLevelMap"][level]
                        .as_str()
                        .or_else(|| model["thinkingLevelMap"][level].as_str())
                    {
                        map[level] = json!(value);
                    } else {
                        map[level] = json!(level);
                    }
                }
                changes["thinkingLevelMap"] = map;
            } else if input["reasoning"].is_boolean() {
                changes["reasoning"] = input["reasoning"].clone();
            }
            merge(model, &changes);
            if overrides.is_object() {
                merge(&mut provider["modelOverrides"][model_id], &changes);
            }
        }
        save(
            self.dir.join("models.json").to_string_lossy().into_owned(),
            self.providers.clone(),
        )?;
        if !key.is_empty() {
            self.store(id, json!({"type":"api_key","key":key}))?;
        }
        Ok(())
    }

    pub(super) fn resolve(&self, config: &Value) -> Result<Connection> {
        let provider = text(config, "provider");
        let id = text(config, "model");
        let m = self
            .models(provider)
            .into_iter()
            .find(|m| m["id"] == id)
            .ok_or_else(|| error("Model unavailable"))?;
        let credential = &self.auth[provider];
        let key = api_key(provider, credential, &self.providers["providers"][provider])
            .ok_or_else(|| error("Sign in to the model provider first"))?;
        let supported = levels(&m);
        let effort = config["thinking_level"]
            .as_str()
            .or_else(|| m["effort"].as_str().filter(|e| supported.contains(e)))
            .or_else(|| supported.first().copied())
            .unwrap_or("off");
        if !supported.contains(&effort) {
            return Err(error("Unsupported thinking effort"));
        }
        let mut base = text(&m, "baseUrl").to_owned();
        if matches!(provider, "azure" | "azure-openai-responses") && base.is_empty() {
            base = env("AZURE_OPENAI_ENDPOINT")
                .or_else(|| {
                    env("AZURE_OPENAI_RESOURCE_NAME")
                        .map(|n| format!("https://{n}.openai.azure.com"))
                })
                .ok_or_else(|| error("Set AZURE_OPENAI_ENDPOINT"))?;
            base = format!("{}/openai/v1", base.trim_end_matches('/'));
        }
        for key in ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_GATEWAY_ID"] {
            base = base.replace(&format!("{{{key}}}"), &env(key).unwrap_or_default());
        }
        if provider == "amazon-bedrock" {
            base = base.replace(
                "us-east-1",
                &env("AWS_REGION").unwrap_or_else(|| "us-east-1".into()),
            );
        }
        if provider == "google-vertex" {
            let location = env("GOOGLE_CLOUD_LOCATION").unwrap_or_else(|| "us-central1".into());
            let project =
                env("GOOGLE_CLOUD_PROJECT").ok_or_else(|| error("Set GOOGLE_CLOUD_PROJECT"))?;
            base = format!(
                "{}/v1/projects/{project}/locations/{location}/publishers/google",
                base.replace("{location}", &location)
            );
        }
        if !is_model_endpoint(&json!(base)) {
            return Err(error("Invalid model endpoint"));
        }
        Ok(Connection {
            provider: provider.into(),
            api: text(&m, "api").into(),
            base: base.trim_end_matches('/').into(),
            id: id.into(),
            key,
            oauth: credential["type"] == "oauth"
                || provider == "google-vertex"
                || (provider == "anthropic"
                    && env("ANTHROPIC_AUTH_TOKEN")
                        .is_some_and(|t| t == text(credential, "key") || credential.is_null())),
            account: credential["accountId"].as_str().map(str::to_owned),
            effort: m["thinkingLevelMap"][effort]
                .as_str()
                .unwrap_or(effort)
                .into(),
            limit: m["maxTokens"].as_u64().unwrap_or(8192).clamp(1, 16384),
            headers: m["headers"].clone(),
        })
    }
}
