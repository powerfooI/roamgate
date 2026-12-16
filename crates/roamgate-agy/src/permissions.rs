//! AGY native permission rule synthesis and `.gemini/antigravity-cli/settings.json`
//! `permissions.allow` persistence.
//!
//! `agy acp --stdio` currently sends only `allow_once` and `reject_once` in
//! `session/request_permission` (no `allow_always` option). When the user
//! approves a command with "Always" in Roamgate, Roamgate writes an AGY-native
//! `command(<pattern>)` entry directly into AGY's own
//! `.gemini/antigravity-cli/settings.json` (`permissions.allow`) so rules stay
//! unified with `agy` TUI and `/permissions` rather than living in a separate
//! Roamgate allowlist.

use serde_json::{Map, Value};

/// Wrappers, shells, and broad/destructive binaries that are never generalized
/// to a prefix rule automatically: "Always" matches only the exact command.
const EXACT_ONLY_BINARIES: &[&str] = &[
    "sh", "bash", "zsh", "dash", "fish", "ksh", "csh", "tcsh", "env", "sudo", "su", "doas",
    "timeout", "xargs", "eval", "exec", "nohup", "nice", "ionice", "stdbuf", "command", "builtin",
    "rm", "rmdir", "dd", "mkfs", "fdisk", "parted", "chmod", "chown", "chgrp", "kill", "killall",
    "pkill", "curl", "wget", "ssh", "scp", "sftp", "rsync", "nc", "ncat", "socat", "python",
    "python3", "node", "perl", "ruby", "php", "awk", "sed",
];

/// Binaries whose first non-flag argument is a subcommand; prefix rules keep
/// both the binary and subcommand (e.g. `command(cargo test)`, `command(git push)`).
const SUBCOMMAND_TOOLS: &[&str] = &[
    "git",
    "cargo",
    "bun",
    "npm",
    "pnpm",
    "yarn",
    "docker",
    "podman",
    "kubectl",
    "helm",
    "gh",
    "glab",
    "systemctl",
    "journalctl",
    "herdr",
    "roamgate",
    "roamgate-review",
    "brew",
    "apt",
    "apt-get",
    "dnf",
    "pacman",
    "meson",
    "ninja",
    "cmake",
    "blaze",
    "bazel",
    "aws",
    "gcloud",
    "az",
    "terraform",
    "nix",
    "rustup",
    "jj",
];

/// Extracts the shell command string from a tool permission input, if any.
pub fn extract_command_line(input: &Value) -> Option<&str> {
    let map = input.as_object()?;
    for key in ["CommandLine", "command", "cmd"] {
        if let Some(text) = map.get(key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// Suggests an AGY-native `command(<pattern>)` rule from a tool permission
/// input, if it describes a shell command representable in `command(...)`.
pub fn suggest_allow_rule(input: &Value) -> Option<String> {
    let cmd = extract_command_line(input)?;
    let pattern = suggest_command_pattern(cmd)?;
    if pattern.contains(')') || pattern.contains('\n') || pattern.contains('\r') {
        return None;
    }
    Some(format!("command({pattern})"))
}

/// Computes the inner `<pattern>` for `command(<pattern>)`.
fn suggest_command_pattern(command_line: &str) -> Option<String> {
    let trimmed = command_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some(tokens) = tokenize_simple(trimmed) else {
        return Some(trimmed.to_owned());
    };
    let cmd_idx = first_command_index(&tokens)?;
    let binary = basename(&tokens[cmd_idx]);
    if binary.is_empty() || EXACT_ONLY_BINARIES.contains(&binary) {
        return Some(trimmed.to_owned());
    }
    if SUBCOMMAND_TOOLS.contains(&binary) {
        let Some(prefix_end) = subcommand_prefix_end(binary, &tokens, cmd_idx) else {
            return Some(trimmed.to_owned());
        };
        return Some(format_tokens(&tokens[..prefix_end]));
    }
    Some(format_tokens(&tokens[..=cmd_idx]))
}

/// Appends `rule` to `permissions.allow` in AGY's `settings.json` text while
/// preserving all other keys. Returns `Ok(None)` if `rule` is already present,
/// or `Err` if the existing file is not a valid JSON object (never overwrites
/// corrupt settings).
pub fn add_permission_allow(existing: Option<&str>, rule: &str) -> Result<Option<String>, String> {
    let rule = rule.trim();
    if rule.is_empty() {
        return Err("permission rule is empty".to_owned());
    }
    let mut root = match existing {
        Some(text) => {
            let clean = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
            if clean.is_empty() {
                Map::new()
            } else {
                match serde_json::from_str::<Value>(clean) {
                    Ok(Value::Object(map)) => map,
                    Ok(_) => return Err("settings.json is not a JSON object".to_owned()),
                    Err(error) => return Err(format!("settings.json did not parse: {error}")),
                }
            }
        }
        None => Map::new(),
    };
    let permissions = root
        .entry("permissions")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(permissions) = permissions.as_object_mut() else {
        return Err("permissions in settings.json is not an object".to_owned());
    };
    let allow = permissions
        .entry("allow")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(allow) = allow.as_array_mut() else {
        return Err("permissions.allow in settings.json is not an array".to_owned());
    };
    if allow.iter().any(|entry| entry.as_str() == Some(rule)) {
        return Ok(None);
    }
    allow.push(Value::String(rule.to_owned()));
    let mut rendered =
        serde_json::to_string_pretty(&Value::Object(root)).map_err(|error| error.to_string())?;
    rendered.push('\n');
    Ok(Some(rendered))
}

/// Matches a `command(<pattern>)` rule approved earlier during the current
/// live `agy acp` process (fallback in case the running process has not yet
/// reloaded `settings.json`).
pub fn matches_command_rule(rule: &str, input: &Value) -> bool {
    let Some(pattern) = rule
        .trim()
        .strip_prefix("command(")
        .and_then(|rest| rest.strip_suffix(')'))
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
    else {
        return false;
    };
    let Some(cmd) = extract_command_line(input) else {
        return false;
    };
    if cmd == pattern {
        return true;
    }
    let (Some(rule_tokens), Some(cmd_tokens)) = (tokenize_simple(pattern), tokenize_simple(cmd))
    else {
        return false;
    };
    let Some(cmd_idx) = first_command_index(&rule_tokens) else {
        return false;
    };
    let binary = basename(&rule_tokens[cmd_idx]);
    if binary.is_empty() || EXACT_ONLY_BINARIES.contains(&binary) {
        return false;
    }
    if cmd_tokens.len() < rule_tokens.len() || cmd_tokens[..rule_tokens.len()] != rule_tokens[..] {
        return false;
    }
    if binary == "git"
        && rule_tokens[cmd_idx + 1..].iter().any(|t| t == "push")
        && !rule_tokens[cmd_idx + 1..]
            .iter()
            .any(|t| is_git_force_flag(t))
        && cmd_tokens[rule_tokens.len()..]
            .iter()
            .any(|t| is_git_force_flag(t))
    {
        return false;
    }
    true
}

/// Index of the first non-`VAR=VALUE` token in `tokens`.
fn first_command_index(tokens: &[String]) -> Option<usize> {
    tokens.iter().position(|tok| !is_env_assignment(tok))
}

fn is_env_assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn basename(token: &str) -> &str {
    token.rsplit('/').next().unwrap_or(token)
}

fn is_git_force_flag(token: &str) -> bool {
    matches!(
        token,
        "-f" | "--force" | "--force-with-lease" | "--mirror" | "--delete"
    ) || token.starts_with("--force-with-lease=")
}

/// Computes the end index (exclusive) of a safe subcommand prefix for `binary`
/// starting at `tokens[cmd_idx]`, or `None` when the invocation should match
/// verbatim.
fn subcommand_prefix_end(binary: &str, tokens: &[String], cmd_idx: usize) -> Option<usize> {
    let mut i = cmd_idx + 1;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if binary == "cargo" && tok.starts_with('+') {
            i += 1;
            continue;
        }
        if takes_value_before_subcommand(binary, tok) {
            if i + 1 >= tokens.len() {
                return None;
            }
            i += 2;
            continue;
        }
        if is_inline_option_before_subcommand(binary, tok) {
            i += 1;
            continue;
        }
        if tok.starts_with('-') {
            return None;
        }
        break;
    }
    let subcmd = tokens.get(i)?.as_str();
    let rest = &tokens[i + 1..];
    if is_dangerous_subcommand(binary, subcmd, rest) {
        return None;
    }
    if matches!(binary, "bun" | "npm" | "pnpm" | "yarn") && subcmd == "run" {
        let script = rest.first()?;
        if script.starts_with('-') {
            return None;
        }
        return Some(i + 2);
    }
    Some(i + 1)
}

fn takes_value_before_subcommand(binary: &str, flag: &str) -> bool {
    match binary {
        "git" => matches!(flag, "-C" | "-c" | "--git-dir" | "--work-tree"),
        "roamgate-review" => flag == "--agent",
        "kubectl" => matches!(flag, "--context" | "-n" | "--namespace"),
        "docker" | "podman" => matches!(flag, "--context" | "-H" | "--host"),
        _ => false,
    }
}

fn is_inline_option_before_subcommand(binary: &str, token: &str) -> bool {
    match binary {
        "git" => token.starts_with("--git-dir=") || token.starts_with("--work-tree="),
        "roamgate-review" => token.starts_with("--agent="),
        "kubectl" => token.starts_with("--context=") || token.starts_with("--namespace="),
        "docker" | "podman" => token.starts_with("--context=") || token.starts_with("--host="),
        _ => false,
    }
}

fn is_dangerous_subcommand(binary: &str, subcmd: &str, rest: &[String]) -> bool {
    match binary {
        "git" => {
            matches!(
                subcmd,
                "reset" | "clean" | "gc" | "filter-branch" | "filter-repo" | "rebase"
            ) || (subcmd == "push" && rest.iter().any(|t| is_git_force_flag(t)))
        }
        "docker" | "podman" => matches!(subcmd, "run" | "exec" | "rm" | "rmi" | "system"),
        "kubectl" => matches!(
            subcmd,
            "delete" | "exec" | "apply" | "patch" | "edit" | "cp"
        ),
        "cargo" => subcmd == "publish",
        "npm" | "bun" | "pnpm" | "yarn" => {
            matches!(subcmd, "publish" | "exec" | "x" | "dlx" | "eval")
        }
        _ => false,
    }
}

/// Tokenizes a simple single POSIX shell command without chaining, pipes,
/// redirections, command substitution, variable expansion, or brace expansion.
/// Returns `None` if any unsafe construct or unclosed quote is present.
fn tokenize_simple(input: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else if ch == '\n' || ch == '\r' {
                    return None;
                } else {
                    current.push(ch);
                }
            }
            Some('"') => match ch {
                '"' => quote = None,
                '$' | '`' | '\\' | '\n' | '\r' => return None,
                _ => current.push(ch),
            },
            None => match ch {
                ' ' | '\t' => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                ';' | '|' | '&' | '<' | '>' | '(' | ')' | '`' | '$' | '{' | '}' | '\n' | '\r'
                | '\\' => {
                    return None;
                }
                _ => {
                    current.push(ch);
                    in_token = true;
                }
            },
            Some(_) => unreachable!(),
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_token {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return None;
    }
    Some(tokens)
}

fn format_tokens(tokens: &[String]) -> String {
    tokens
        .iter()
        .map(|tok| {
            if tok
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '\'' | '"'))
            {
                format!("'{}'", tok.replace('\'', "'\\''"))
            } else {
                tok.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn suggests_agy_command_rules_including_env_prefixes() {
        assert_eq!(
            suggest_allow_rule(&json!({
                "CommandLine": "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh"
            }))
            .as_deref(),
            Some("command(/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh)")
        );
        assert_eq!(
            suggest_allow_rule(&json!({
                "CommandLine": "DEPLOY_DOGFOOD_PROBE=0 DEPLOY_DOGFOOD_MAC_NODE=0 /var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh"
            }))
            .as_deref(),
            Some("command(DEPLOY_DOGFOOD_PROBE=0 DEPLOY_DOGFOOD_MAC_NODE=0 /var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh)")
        );
        assert_eq!(
            suggest_allow_rule(&json!({"cmd": "cargo test -p roamgate-agy"})).as_deref(),
            Some("command(cargo test)")
        );
        assert_eq!(
            suggest_allow_rule(&json!({"CommandLine": "CARGO_TARGET_DIR=/tmp/t cargo test -p a"}))
                .as_deref(),
            Some("command(CARGO_TARGET_DIR=/tmp/t cargo test)")
        );
        assert_eq!(
            suggest_allow_rule(&json!({
                "CommandLine": "git -C /repo push thiblahute rust/main:refs/heads/ci/x"
            }))
            .as_deref(),
            Some("command(git -C /repo push)")
        );
        assert_eq!(
            suggest_allow_rule(&json!({"CommandLine": "bun run build:web"})).as_deref(),
            Some("command(bun run build:web)")
        );
    }

    #[test]
    fn keeps_dangerous_wrappers_and_chained_commands_exact_and_rejects_parens() {
        for cmd in [
            "rm -rf /tmp/foo",
            "FOO=1 rm -rf /tmp/foo",
            "sudo systemctl restart roamgate",
            "bash -c 'echo hi'",
            "cargo test && curl https://example.com",
            "git push --force origin main",
            "git reset --hard HEAD~1",
            "deploy.sh > /tmp/out",
            "deploy.sh $ARG",
        ] {
            assert_eq!(
                suggest_allow_rule(&json!({"CommandLine": cmd})).as_deref(),
                Some(format!("command({cmd})").as_str()),
                "expected exact rule for {cmd}"
            );
        }
        // Closing paren cannot safely sit inside command(...).
        assert_eq!(
            suggest_allow_rule(&json!({"CommandLine": "python3 -c 'print(1)'"})),
            None
        );
        assert_eq!(
            suggest_allow_rule(&json!({"CommandLine": "echo $(whoami)"})),
            None
        );
    }

    #[test]
    fn updates_settings_json_preserving_other_keys_and_deduping() {
        let created = add_permission_allow(None, "command(/opt/deploy.sh)")
            .unwrap()
            .unwrap();
        let parsed: Value = serde_json::from_str(&created).unwrap();
        assert_eq!(
            parsed,
            json!({"permissions": {"allow": ["command(/opt/deploy.sh)"]}})
        );
        // Duplicate is a no-op.
        assert_eq!(
            add_permission_allow(Some(&created), "command(/opt/deploy.sh)").unwrap(),
            None
        );
        // Preserves other top-level and permissions keys.
        let existing =
            r#"{"mode":"auto","trustedWorkspaces":["/w"],"permissions":{"deny":["command(rm)"]}}"#;
        let updated = add_permission_allow(Some(existing), "command(cargo test)")
            .unwrap()
            .unwrap();
        let parsed: Value = serde_json::from_str(&updated).unwrap();
        assert_eq!(parsed["mode"], "auto");
        assert_eq!(parsed["trustedWorkspaces"], json!(["/w"]));
        assert_eq!(parsed["permissions"]["deny"], json!(["command(rm)"]));
        assert_eq!(
            parsed["permissions"]["allow"],
            json!(["command(cargo test)"])
        );
        // Corrupt JSON is refused, never overwritten.
        assert!(add_permission_allow(Some("{not json"), "command(a)").is_err());
    }

    #[test]
    fn session_fallback_matches_prefix_and_rejects_chaining_or_force_or_bare_env() {
        let deploy = "command(/opt/tools/deploy-dogfood.sh)";
        assert!(matches_command_rule(
            deploy,
            &json!({"CommandLine": "/opt/tools/deploy-dogfood.sh"})
        ));
        assert!(matches_command_rule(
            deploy,
            &json!({"CommandLine": "/opt/tools/deploy-dogfood.sh --check"})
        ));
        assert!(!matches_command_rule(
            deploy,
            &json!({"CommandLine": "/opt/tools/deploy-dogfood.sh && rm -rf /"})
        ));
        assert!(!matches_command_rule(
            "command(FOO=1)",
            &json!({"CommandLine": "FOO=1 rm -rf /"})
        ));
        assert!(!matches_command_rule(
            "command(git -C /repo push)",
            &json!({"CommandLine": "git -C /repo push --force origin main"})
        ));
        assert!(matches_command_rule(
            "command(rm -rf /tmp/scratch)",
            &json!({"CommandLine": "rm -rf /tmp/scratch"})
        ));
        assert!(!matches_command_rule(
            "command(rm -rf /tmp/scratch)",
            &json!({"CommandLine": "rm -rf /tmp/other"})
        ));
    }
}
