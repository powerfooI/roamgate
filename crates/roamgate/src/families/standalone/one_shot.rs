//! One answer of a bare headless Claude (curation.ts `runClaudeModel`):
//! `claude -p` through the default profile's command and environment (its
//! account, clauth), with no tools, hooks, plugins, MCP servers or
//! CLAUDE.md, and no session kept. The merge request reviews' curation and
//! conversation mode's permission reviewer ask it.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use roamgate_channel::family::FamilyContext;
use roamgate_connections::agent_profiles::store::{as_command, command_env, helper_command};
use roamgate_exec::process::Command;
use roamgate_forge::review::cli::truthy;
use serde_json::{Value, json};

/// What is asked.
pub(super) struct OneShot<'a> {
    /// A Claude model or alias.
    pub model: &'a str,
    pub system: &'a str,
    /// Given on stdin.
    pub prompt: &'a str,
    /// `--effort`, when given.
    pub effort: Option<&'a str>,
    /// Variables set over the profile's (`MAX_THINKING_TOKENS`...).
    pub env: &'a [(&'a str, &'a str)],
    pub timeout: Duration,
}

/// The answer.
pub(super) struct OneShotAnswer {
    pub text: String,
    pub cost_usd: Option<f64>,
}

fn home() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

/// Runs the model once; the error says why it gave no answer.
pub(super) async fn run(cx: &FamilyContext, ask: &OneShot<'_>) -> Result<OneShotAnswer, String> {
    let settings = super::super::settings::read_shared(cx).await;
    let raw = Value::Object(settings.as_map().clone());
    static WARNED: AtomicBool = AtomicBool::new(false);
    let log = super::logger(&cx.clock, "bridge");
    let helper = helper_command(None, Some(&raw), &home(), &WARNED, |error| {
        log.info(
            "the default profile cannot be used; helpers run plain claude",
            Some(&super::fields(json!({"error": error}))),
        );
    });
    let command = as_command(Some(&helper));
    let base: indexmap::IndexMap<String, String> =
        roamgate_claude::background::background_claude_env(std::env::vars())
            .into_iter()
            .collect();
    let env = command_env(&command, &base);
    let mut argv = vec![
        command.program.clone(),
        "-p".into(),
        "--model".into(),
        ask.model.to_owned(),
    ];
    if let Some(effort) = ask.effort {
        argv.extend(["--effort".into(), effort.to_owned()]);
    }
    argv.extend([
        "--output-format".into(),
        "json".into(),
        "--tools".into(),
        String::new(),
        "--safe-mode".into(),
        "--strict-mcp-config".into(),
        "--no-session-persistence".into(),
        "--system-prompt".into(),
        ask.system.to_owned(),
    ]);
    let mut process = Command::new(argv)
        .cwd(std::env::temp_dir())
        .env_clear()
        .stdin(ask.prompt.as_bytes().to_vec())
        .timeout(ask.timeout);
    for (key, value) in env {
        process = process.env(key, value);
    }
    for (key, value) in ask.env {
        process = process.env(*key, *value);
    }
    let output = roamgate_exec::process::ProcessRunner::new(cx.clock.clone())
        .run(&process)
        .await
        .map_err(|error| error.to_string())?;
    let (stdout, stderr) = (output.stdout_text(), output.stderr_text());
    if output.code != 0 {
        let said = if stderr.is_empty() { &stdout } else { &stderr };
        let said = roamgate_agents::js::trim(said);
        let tail: String = {
            let units: Vec<u16> = said.encode_utf16().collect();
            let from = units.len().saturating_sub(300);
            String::from_utf16_lossy(&units[from..])
        };
        return Err(format!("claude exited {}: {tail}", output.code));
    }
    let answer: Value = serde_json::from_str(&stdout).map_err(|error| error.to_string())?;
    let result_text = |value: &Value| match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(roamgate_agents::js::to_text(other)),
    };
    if truthy(Some(&answer["is_error"])) {
        let said = result_text(&answer["result"]).unwrap_or_else(|| "error".into());
        return Err(roamgate_agents::js::head16(&said, 300));
    }
    Ok(OneShotAnswer {
        text: result_text(&answer["result"]).unwrap_or_default(),
        cost_usd: answer["total_cost_usd"].as_f64(),
    })
}
