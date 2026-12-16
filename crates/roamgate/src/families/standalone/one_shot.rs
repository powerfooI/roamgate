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
#[derive(Debug)]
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
    parse_output(output.code, &stdout, &stderr)
}

fn result_text(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(other) => Some(roamgate_agents::js::to_text(other)),
    }
}

fn json_error_message(answer: &Value) -> Option<String> {
    if let Some(said) = result_text(answer.get("result")) {
        let trimmed = roamgate_agents::js::trim(&said);
        if !trimmed.is_empty() {
            return Some(roamgate_agents::js::head16(trimmed, 300));
        }
    }
    let api_error = answer
        .get("api_error")
        .and_then(Value::as_str)
        .map(roamgate_agents::js::trim)
        .filter(|text| !text.is_empty());
    let api_status = answer.get("api_error_status").and_then(Value::as_u64);
    match (api_error, api_status) {
        (Some(error), Some(status)) => Some(roamgate_agents::js::head16(
            &format!("{error} (HTTP {status})"),
            300,
        )),
        (Some(error), None) => Some(roamgate_agents::js::head16(error, 300)),
        (None, Some(status)) => Some(format!("HTTP {status}")),
        (None, None) => None,
    }
}

fn parse_output(code: i32, stdout: &str, stderr: &str) -> Result<OneShotAnswer, String> {
    if code != 0 {
        if let Ok(answer) = serde_json::from_str::<Value>(stdout)
            && let Some(message) = json_error_message(&answer)
        {
            return Err(message);
        }
        let said = if stderr.is_empty() { stdout } else { stderr };
        let said = roamgate_agents::js::trim(said);
        if said.is_empty() {
            return Err(format!("claude exited {code}"));
        }
        let tail: String = {
            let units: Vec<u16> = said.encode_utf16().collect();
            let from = units.len().saturating_sub(300);
            String::from_utf16_lossy(&units[from..])
        };
        return Err(format!("claude exited {code}: {tail}"));
    }
    let answer: Value = serde_json::from_str(stdout).map_err(|error| error.to_string())?;
    if truthy(Some(&answer["is_error"])) {
        let message = json_error_message(&answer).unwrap_or_else(|| "error".into());
        return Err(message);
    }
    Ok(OneShotAnswer {
        text: result_text(answer.get("result")).unwrap_or_default(),
        cost_usd: answer["total_cost_usd"].as_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_zero_exit_extracts_json_result_message() {
        let stdout = r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your limit - resets Dec 7, 11:01am (UTC)","api_error_status":429,"api_error_origin":"first_party","api_error":"usage_limit_reached"}"#;
        let error = parse_output(1, stdout, "").unwrap_err();
        assert_eq!(error, "You've hit your limit - resets Dec 7, 11:01am (UTC)");
    }

    #[test]
    fn non_zero_exit_falls_back_to_api_error_when_json_result_is_empty() {
        let stdout = r#"{"type":"result","subtype":"success","is_error":true,"result":"","api_error_status":429,"api_error":"usage_limit_reached"}"#;
        let error = parse_output(1, stdout, "").unwrap_err();
        assert_eq!(error, "usage_limit_reached (HTTP 429)");
    }

    #[test]
    fn non_zero_exit_keeps_stderr_tail_for_plain_failures() {
        let error = parse_output(1, "", "unknown option '--bogus'\n").unwrap_err();
        assert_eq!(error, "claude exited 1: unknown option '--bogus'");
    }

    #[test]
    fn non_zero_exit_without_output_reports_exit_code() {
        let error = parse_output(2, "", "").unwrap_err();
        assert_eq!(error, "claude exited 2");
    }

    #[test]
    fn zero_exit_with_is_error_returns_result_message() {
        let stdout = r#"{"type":"result","is_error":true,"result":"rate limited"}"#;
        let error = parse_output(0, stdout, "").unwrap_err();
        assert_eq!(error, "rate limited");
    }

    #[test]
    fn zero_exit_returns_answer_text_and_cost() {
        let stdout = r#"{"type":"result","is_error":false,"result":"<block>no</block>","total_cost_usd":0.002}"#;
        let answer = parse_output(0, stdout, "").unwrap();
        assert_eq!(answer.text, "<block>no</block>");
        assert_eq!(answer.cost_usd, Some(0.002));
    }
}
