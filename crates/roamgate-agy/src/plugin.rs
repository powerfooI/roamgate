//! Roamgate's AGY plugin: what the Claude mod gives Claude Code, for the
//! Antigravity CLI. An AGY plugin is a folder with `plugin.json` that
//! bundles MCP servers (`mcp_config.json`), lifecycle hooks
//! (`hooks.json`), rules (`rules/AGENTS.md`) and skills
//! (`skills/<name>/SKILL.md`); `agy plugin install <dir>` copies it into
//! `~/.gemini/config/plugins/<name>`, where every AGY session (its TUI and
//! `agy acp`) loads it.
//!
//! Roamgate writes the plugin's folder at start under
//! [`AGY_PLUGIN_DIR`] (local host only: its MCP server and Stop hook are
//! this binary's `roamgate-review mcp` and `roamgate-review agy-hook
//! stop`, which an SSH host's Python client does not have). Installing is
//! the user's choice (Configuration > Integrations): Roamgate runs AGY's
//! own `agy plugin install`, then lets AGY run the plugin's tools without
//! asking (`mcp(roamgate/*)` in `settings.json`'s `permissions.allow`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

/// Under the home directory, beside the review client.
pub const AGY_PLUGIN_DIR: &str = ".cache/roamgate/agy-plugin";
pub const AGY_PLUGIN_NAME: &str = "roamgate";
/// Where `agy plugin install` puts it, under the home directory.
pub const AGY_INSTALLED_DIR: &str = ".gemini/config/plugins/roamgate";
/// The rule that lets AGY run the plugin's tools without asking.
pub const AGY_PERMISSION_RULE: &str = "mcp(roamgate/*)";
/// The client the plugin runs, under the home directory.
pub const REVIEW_CLIENT: &str = ".cache/roamgate/bin/roamgate-review";

const CHECKSUM_FILE: &str = ".roamgate-checksum";

/// `text` quoted for a POSIX shell.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn pretty(value: &Value) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(value).unwrap_or_default()
    )
}

/// The plugin's files for a home directory, by their path in the plugin.
pub fn plugin_files(home: &Path) -> Vec<(String, String)> {
    let client = home.join(REVIEW_CLIENT).to_string_lossy().into_owned();
    vec![
        (
            "plugin.json".into(),
            pretty(&json!({
                "name": AGY_PLUGIN_NAME,
                "version": "1.0.0",
                "description": "Roamgate's link to AGY sessions: tools to answer review and chat comments, keep the Work board and message other sessions, Roamgate's rules for the prompts it delivers, and a Stop hook that reminds the agent of the threads it left unanswered.",
                "author": "Roamgate",
            })),
        ),
        (
            "mcp_config.json".into(),
            pretty(&json!({
                "mcpServers": {
                    "roamgate": {
                        "command": client,
                        "args": ["mcp"],
                        "env": {roamgate_agent_client::mcp::RULES_ENV: "1"},
                    },
                },
            })),
        ),
        (
            "hooks.json".into(),
            pretty(&json!({
                "roamgate": {
                    "Stop": [{
                        "type": "command",
                        "command": format!("{} agy-hook stop", sh_quote(&client)),
                        "timeout": 10,
                    }],
                },
            })),
        ),
        (
            "rules/AGENTS.md".into(),
            roamgate_agent_client::agy_hook::rules(),
        ),
        (
            "skills/roamgate-review/SKILL.md".into(),
            roamgate_base::assets::REVIEW_SKILL_MD.to_owned(),
        ),
    ]
}

/// A short digest of the files, to tell a stale copy.
pub fn plugin_checksum(files: &[(String, String)]) -> String {
    // FNV-1a, stable across runs and builds.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for (path, text) in files {
        feed(path.as_bytes());
        feed(&[0]);
        feed(text.as_bytes());
        feed(&[0]);
    }
    format!("{hash:016x}")
}

/// The plugin's folder (what `agy plugin install` is given).
pub fn plugin_source(home: &Path) -> PathBuf {
    home.join(AGY_PLUGIN_DIR).join(AGY_PLUGIN_NAME)
}

/// Writes the plugin's folder under `home` unless this version is there.
pub fn write_agy_plugin(home: &Path) -> std::io::Result<bool> {
    let files = plugin_files(home);
    let checksum = plugin_checksum(&files);
    let base = plugin_source(home);
    if std::fs::read_to_string(base.join(CHECKSUM_FILE)).is_ok_and(|text| text.trim() == checksum) {
        return Ok(false);
    }
    for (path, text) in &files {
        let target = base.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = PathBuf::from(format!("{}.{}.tmp", target.display(), std::process::id()));
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, &target)?;
    }
    std::fs::write(base.join(CHECKSUM_FILE), format!("{checksum}\n"))?;
    Ok(true)
}

/// Whether the installed copy under `home` is this version's files.
pub fn installed_is_current(home: &Path) -> bool {
    let installed = home.join(AGY_INSTALLED_DIR);
    plugin_files(home).iter().all(|(path, text)| {
        std::fs::read_to_string(installed.join(path)).is_ok_and(|have| &have == text)
    })
}

/// Whether the plugin is installed for the AGY whose home is `home`.
pub fn installed(home: &Path) -> bool {
    home.join(AGY_INSTALLED_DIR).join("plugin.json").is_file()
}

/// What the host script is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgyPluginAction {
    Status,
    Install,
    Uninstall,
}

impl AgyPluginAction {
    /// The action an `agy_plugin.<action>` call names.
    pub fn parse(action: &str) -> Option<Self> {
        match action {
            "status" => Some(Self::Status),
            "install" => Some(Self::Install),
            "uninstall" => Some(Self::Uninstall),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Install => "install",
            Self::Uninstall => "uninstall",
        }
    }
}

/// A POSIX shell script that runs AGY's plugin command on the host: finds
/// `agy` (PATH, else its usual places), prints its version, then the
/// command's output and the plugin list.
pub fn agy_plugin_host_script(action: AgyPluginAction) -> String {
    let source = format!("\"$HOME/{AGY_PLUGIN_DIR}/{AGY_PLUGIN_NAME}\"");
    let command = match action {
        AgyPluginAction::Install => {
            format!("\"$a\" plugin install {source} 2>&1; echo \"ROAMGATE_EXIT=$?\"")
        }
        AgyPluginAction::Uninstall => {
            format!("\"$a\" plugin uninstall {AGY_PLUGIN_NAME} 2>&1; echo \"ROAMGATE_EXIT=$?\"")
        }
        AgyPluginAction::Status => "true".to_owned(),
    };
    [
        "a=\"$(command -v agy 2>/dev/null || true)\"".to_owned(),
        "if [ -z \"$a\" ]; then for p in \"$HOME/.local/bin/agy\" /opt/homebrew/bin/agy /usr/local/bin/agy; do if [ -x \"$p\" ]; then a=\"$p\"; break; fi; done; fi".to_owned(),
        "if [ -z \"$a\" ]; then echo \"ROAMGATE_AGY=\"; exit 0; fi".to_owned(),
        "echo \"ROAMGATE_AGY=$a\"".to_owned(),
        "echo \"ROAMGATE_VERSION=$(\"$a\" --version 2>/dev/null | head -n 1)\"".to_owned(),
        command,
        "echo \"ROAMGATE_LIST_BEGIN\"".to_owned(),
        "\"$a\" plugin list --json 2>/dev/null || true".to_owned(),
    ]
    .join("\n")
}

/// What the host script printed, read.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyPluginHostOutput {
    pub agy: Option<String>,
    pub version: String,
    pub exit: Option<i64>,
    pub action_output: String,
    /// The plugin as `agy plugin list --json` lists it.
    pub plugin: Option<Map<String, Value>>,
}

/// Reads what the host script printed.
pub fn parse_agy_plugin_host_output(output: &str) -> AgyPluginHostOutput {
    static AGY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^ROAMGATE_AGY=(.*)$").unwrap());
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^ROAMGATE_VERSION=(.*)$").unwrap());
    static EXIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^ROAMGATE_EXIT=(\d+)$").unwrap());
    let field = |re: &Regex| {
        re.captures(output)
            .and_then(|c| c.get(1))
            .map_or(String::new(), |m| m.as_str().trim().to_owned())
    };
    let agy = field(&AGY);
    let version = field(&VERSION);
    let exit = EXIT.captures(output).and_then(|c| c[1].parse::<i64>().ok());
    let begin = output.find("ROAMGATE_LIST_BEGIN");
    let version_end = output
        .find("ROAMGATE_VERSION=")
        .and_then(|at| output[at..].find('\n').map(|n| at + n));
    let action_output = match (version_end, begin) {
        (Some(end), Some(begin)) if begin > end => {
            EXIT.replace(&output[end + 1..begin], "").trim().to_owned()
        }
        _ => String::new(),
    };
    let plugin = begin.and_then(|begin| {
        let rest = output[begin + "ROAMGATE_LIST_BEGIN".len()..].trim();
        // "No plugins installed." when there is none.
        match serde_json::from_str::<Value>(rest).ok()? {
            Value::Array(listed) => listed.into_iter().find_map(|each| match each {
                Value::Object(each)
                    if each.get("name").and_then(Value::as_str) == Some(AGY_PLUGIN_NAME) =>
                {
                    Some(each)
                }
                _ => None,
            }),
            _ => None,
        }
    });
    AgyPluginHostOutput {
        agy: (!agy.is_empty()).then_some(agy),
        version,
        exit,
        action_output,
        plugin,
    }
}

/// Whether AGY's `settings.json` text lets the plugin's tools run.
pub fn has_permission_rule(settings: Option<&str>) -> bool {
    settings
        .and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
        .and_then(|value| value.pointer("/permissions/allow").cloned())
        .and_then(|allow| allow.as_array().cloned())
        .is_some_and(|allow| {
            allow
                .iter()
                .any(|rule| rule.as_str() == Some(AGY_PERMISSION_RULE))
        })
}

/// `settings.json` without the plugin's rule, every other key kept; None
/// when it has none (or is not a JSON object: never rewritten then).
pub fn remove_permission_rule(settings: Option<&str>) -> Option<String> {
    let text = settings?;
    let mut root = match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok()? {
        Value::Object(root) => root,
        _ => return None,
    };
    let allow = root
        .get_mut("permissions")?
        .as_object_mut()?
        .get_mut("allow")?
        .as_array_mut()?;
    let before = allow.len();
    allow.retain(|rule| rule.as_str() != Some(AGY_PERMISSION_RULE));
    if allow.len() == before {
        return None;
    }
    let mut rendered = serde_json::to_string_pretty(&Value::Object(root)).ok()?;
    rendered.push('\n');
    Some(rendered)
}

/// The state the Integrations row shows: AGY found and its version, the
/// plugin installed, enabled and current, the rule in its settings.
pub fn agy_plugin_state(
    output: &str,
    current: bool,
    permission: bool,
    reason: Option<String>,
) -> Value {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+\.\d+\.\d+").unwrap());
    let parsed = parse_agy_plugin_host_output(output);
    let plugin = parsed.plugin.as_ref();
    let installed = plugin.is_some();
    let mut out = Map::new();
    out.insert("available".into(), json!(parsed.agy.is_some()));
    out.insert("installed".into(), json!(installed));
    out.insert(
        "enabled".into(),
        json!(installed && plugin.and_then(|p| p.get("enabled")) != Some(&Value::Bool(false))),
    );
    out.insert("current".into(), json!(installed && current));
    out.insert("permission".into(), json!(permission));
    if let Some(version) = VERSION.find(&parsed.version) {
        out.insert("agy_version".into(), json!(version.as_str()));
    }
    let reason = reason.or_else(|| {
        parsed
            .agy
            .is_none()
            .then(|| "AGY (agy) was not found on this host".to_owned())
    });
    if let Some(reason) = reason {
        out.insert("reason".into(), json!(reason));
    }
    Value::Object(out)
}

/// The state on a host where the plugin cannot be installed.
pub fn agy_plugin_unavailable(reason: &str) -> Value {
    json!({
        "available": false,
        "reason": reason,
        "installed": false,
        "enabled": false,
        "current": false,
        "permission": false,
    })
}

/// Why an install or uninstall failed, from the host script's output.
pub fn agy_plugin_failure(action: AgyPluginAction, output: &str) -> Option<String> {
    let parsed = parse_agy_plugin_host_output(output);
    if parsed.exit == Some(0) {
        return None;
    }
    let said = parsed.action_output.trim();
    let tail: String = said
        .chars()
        .rev()
        .take(300)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Some(if tail.is_empty() {
        format!("agy plugin {} failed", action.as_str())
    } else {
        format!("agy plugin {} failed: {tail}", action.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_runs_this_home_s_client() {
        let home = Path::new("/home/me");
        let client = home.join(".cache/roamgate/bin/roamgate-review");
        let files = plugin_files(home);
        let names: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            names,
            [
                "plugin.json",
                "mcp_config.json",
                "hooks.json",
                "rules/AGENTS.md",
                "skills/roamgate-review/SKILL.md"
            ]
        );
        let mcp: Value = serde_json::from_str(&files[1].1).unwrap();
        assert_eq!(
            mcp["mcpServers"]["roamgate"],
            json!({"command": client, "args": ["mcp"],
                   "env": {"ROAMGATE_MCP_RULES": "1"}})
        );
        let hooks: Value = serde_json::from_str(&files[2].1).unwrap();
        assert_eq!(
            hooks["roamgate"]["Stop"][0]["command"],
            format!("'{}' agy-hook stop", client.display())
        );
        assert!(files[3].1.contains("mcp__roamgate__review_reply"));
        assert_ne!(
            plugin_checksum(&files),
            plugin_checksum(&plugin_files(Path::new("/home/you")))
        );
    }

    #[test]
    fn writes_the_folder_once_per_version_and_tells_a_current_copy() {
        let home = tempfile::tempdir().unwrap();
        assert!(write_agy_plugin(home.path()).unwrap());
        assert!(!write_agy_plugin(home.path()).unwrap());
        assert!(plugin_source(home.path()).join("rules/AGENTS.md").is_file());
        assert!(!installed(home.path()) && !installed_is_current(home.path()));
        // What `agy plugin install` does: a copy.
        let target = home.path().join(AGY_INSTALLED_DIR);
        for (path, text) in plugin_files(home.path()) {
            let file = target.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        assert!(installed(home.path()) && installed_is_current(home.path()));
        std::fs::write(target.join("rules/AGENTS.md"), "old").unwrap();
        assert!(!installed_is_current(home.path()));
    }

    #[test]
    fn reads_the_host_script_s_output() {
        let output = "ROAMGATE_AGY=/home/me/.local/bin/agy\nROAMGATE_VERSION=1.5.25\n  [ok]    roamgate\n          Installed to /x\nROAMGATE_EXIT=0\nROAMGATE_LIST_BEGIN\n[{\"name\":\"swarm\",\"enabled\":true},{\"name\":\"roamgate\",\"enabled\":true,\"path\":\"/x\"}]\n";
        let parsed = parse_agy_plugin_host_output(output);
        assert_eq!(parsed.agy.as_deref(), Some("/home/me/.local/bin/agy"));
        assert_eq!(parsed.exit, Some(0));
        assert_eq!(
            parsed.action_output,
            "[ok]    roamgate\n          Installed to /x"
        );
        assert_eq!(parsed.plugin.unwrap()["path"], "/x");
        assert_eq!(
            agy_plugin_state(output, true, true, None),
            json!({"available": true, "installed": true, "enabled": true, "current": true,
                   "permission": true, "agy_version": "1.5.25"})
        );
        let none = "ROAMGATE_AGY=/a\nROAMGATE_VERSION=1.5.25\nROAMGATE_LIST_BEGIN\nNo plugins installed.\n";
        assert_eq!(
            agy_plugin_state(none, true, false, None)["installed"],
            false
        );
        assert_eq!(
            agy_plugin_state("ROAMGATE_AGY=\n", false, false, None)["reason"],
            "AGY (agy) was not found on this host"
        );
        let failed = "ROAMGATE_AGY=/a\nROAMGATE_VERSION=1\nError: bad plugin\nROAMGATE_EXIT=1\nROAMGATE_LIST_BEGIN\n";
        assert_eq!(
            agy_plugin_failure(AgyPluginAction::Install, failed).as_deref(),
            Some("agy plugin install failed: Error: bad plugin")
        );
        assert_eq!(agy_plugin_failure(AgyPluginAction::Install, output), None);
    }

    #[test]
    fn the_rule_comes_and_goes_with_every_other_key_kept() {
        let settings = "{\n  \"mode\": \"auto\",\n  \"permissions\": {\n    \"allow\": [\n      \"command(git add)\"\n    ]\n  }\n}\n";
        assert!(!has_permission_rule(Some(settings)));
        let added = crate::permissions::add_permission_allow(Some(settings), AGY_PERMISSION_RULE)
            .unwrap()
            .unwrap();
        assert!(has_permission_rule(Some(&added)));
        let removed = remove_permission_rule(Some(&added)).unwrap();
        assert_eq!(removed, settings);
        assert_eq!(remove_permission_rule(Some(settings)), None);
        assert_eq!(remove_permission_rule(Some("not json")), None);
        assert!(!has_permission_rule(None));
    }
}
