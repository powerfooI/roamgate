//! Command "Always allow" rule synthesis and matching for conversation mode.
//!
//! When an agent's headless protocol does not offer a persistent `allow_always`
//! permission option (as `agy acp` does today, offering only `allow_once` and
//! `reject_once`), Roamgate synthesizes a safe command allow rule, lets the
//! user approve it once with "Always", persists it under
//! `conversation.always_allow`, and auto-allows future matching commands before
//! asking the permission reviewer or the user.
//!
//! Rule syntax:
//! - `<prefix> *` matches any simple single command (no shell chaining, pipes,
//!   redirections, command substitution, or variable/brace expansion) whose
//!   POSIX-split argv starts with the rule's tokens.
//! - Any rule without a trailing ` *` matches only the exact trimmed command
//!   line.

use serde_json::Value;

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
/// both the binary and subcommand (e.g. `cargo test *`, `git push *`).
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

/// Suggests an always-allow rule from a tool permission input, if it describes
/// a shell command.
pub fn suggest_command_rule_from_input(input: &Value) -> Option<String> {
    suggest_command_rule(extract_command_line(input)?)
}

/// Suggests an always-allow rule for `command_line`, generalizing safe simple
/// commands to a trailing-`*` prefix rule and falling back to an exact match
/// for chained, expanded, or dangerous commands.
pub fn suggest_command_rule(command_line: &str) -> Option<String> {
    let trimmed = command_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some(tokens) = tokenize_simple(trimmed) else {
        return Some(trimmed.to_owned());
    };
    let binary = basename(tokens.first()?);
    if binary.is_empty() || EXACT_ONLY_BINARIES.contains(&binary) {
        return Some(trimmed.to_owned());
    }
    if SUBCOMMAND_TOOLS.contains(&binary) {
        let Some(prefix_len) = subcommand_prefix_len(binary, &tokens) else {
            return Some(trimmed.to_owned());
        };
        return Some(format!("{} *", format_tokens(&tokens[..prefix_len])));
    }
    Some(format!("{} *", format_tokens(&tokens[..1])))
}

/// Returns the first rule in `rules` that permits `command_line`.
pub fn matches_any_rule<'a>(rules: &'a [String], command_line: &str) -> Option<&'a str> {
    rules
        .iter()
        .map(String::as_str)
        .find(|rule| matches_rule(rule, command_line))
}

/// Whether `rule` permits `command_line`.
pub fn matches_rule(rule: &str, command_line: &str) -> bool {
    let rule = rule.trim();
    let cmd = command_line.trim();
    if rule.is_empty() || cmd.is_empty() {
        return false;
    }
    if let Some(prefix) = rule.strip_suffix(" *") {
        let Some(rule_tokens) = tokenize_simple(prefix) else {
            return false;
        };
        if rule_tokens.is_empty() {
            return false;
        }
        let Some(cmd_tokens) = tokenize_simple(cmd) else {
            return false;
        };
        if cmd_tokens.len() < rule_tokens.len()
            || cmd_tokens[..rule_tokens.len()] != rule_tokens[..]
        {
            return false;
        }
        if basename(&rule_tokens[0]) == "git"
            && rule_tokens.iter().any(|t| t == "push")
            && !rule_tokens.iter().any(|t| is_git_force_flag(t))
            && cmd_tokens[rule_tokens.len()..]
                .iter()
                .any(|t| is_git_force_flag(t))
        {
            return false;
        }
        return true;
    }
    cmd == rule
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

/// Computes how many leading tokens form a safe subcommand prefix for
/// `binary`, or `None` when the invocation should only match verbatim.
fn subcommand_prefix_len(binary: &str, tokens: &[String]) -> Option<usize> {
    let mut i = 1;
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
    // `bun run <script>`, `npm run <script>`, etc.: scope to the script name.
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
    fn suggests_prefix_for_script_and_subcommands() {
        assert_eq!(
            suggest_command_rule(
                "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh"
            )
            .as_deref(),
            Some("/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh *")
        );
        assert_eq!(
            suggest_command_rule("cargo test -p roamgate-agy").as_deref(),
            Some("cargo test *")
        );
        assert_eq!(
            suggest_command_rule(
                "git -C /var/home/thiblahute/devel/misc/roamgate push thiblahute rust/main:refs/heads/ci/x"
            )
            .as_deref(),
            Some("git -C /var/home/thiblahute/devel/misc/roamgate push *")
        );
        assert_eq!(
            suggest_command_rule(
                "/home/u/.cache/roamgate/bin/roamgate-review --agent Antigravity work work_update '{}'"
            )
            .as_deref(),
            Some("/home/u/.cache/roamgate/bin/roamgate-review --agent Antigravity work *")
        );
        assert_eq!(
            suggest_command_rule("bun run build:web").as_deref(),
            Some("bun run build:web *")
        );
    }

    #[test]
    fn keeps_dangerous_wrappers_and_chained_commands_exact() {
        for cmd in [
            "rm -rf /tmp/foo",
            "sudo systemctl restart roamgate",
            "bash -c 'echo hi'",
            "python3 -c 'print(1)'",
            "cargo test && curl https://example.com",
            "git push --force origin main",
            "git reset --hard HEAD~1",
            "echo $(whoami)",
            "deploy.sh > /tmp/out",
            "deploy.sh $ARG",
        ] {
            assert_eq!(
                suggest_command_rule(cmd).as_deref(),
                Some(cmd),
                "expected exact rule for {cmd}"
            );
        }
    }

    #[test]
    fn prefix_rule_matches_simple_commands_and_rejects_chaining_or_force() {
        let deploy_rule =
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh *";
        assert!(matches_rule(
            deploy_rule,
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh"
        ));
        assert!(matches_rule(
            deploy_rule,
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh --dry-run"
        ));
        assert!(!matches_rule(
            deploy_rule,
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh && rm -rf /"
        ));
        assert!(!matches_rule(
            deploy_rule,
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/deploy-dogfood.sh | cat"
        ));
        assert!(!matches_rule(
            deploy_rule,
            "/var/home/thiblahute/devel/misc/roamgate.worktrees/tools/other.sh"
        ));

        let git_push = "git -C /repo push *";
        assert!(matches_rule(git_push, "git -C /repo push thiblahute ci/a"));
        assert!(!matches_rule(
            git_push,
            "git -C /other push thiblahute ci/a"
        ));
        assert!(!matches_rule(
            git_push,
            "git -C /repo push --force thiblahute ci/a"
        ));
        assert!(!matches_rule(git_push, "git -C /repo push -f origin main"));
    }

    #[test]
    fn exact_rule_matches_only_verbatim() {
        let rule = "rm -rf /tmp/scratch";
        assert!(matches_rule(rule, "rm -rf /tmp/scratch"));
        assert!(!matches_rule(rule, "rm -rf /tmp/scratch2"));
    }

    #[test]
    fn extracts_command_line_from_agy_or_claude_input() {
        assert_eq!(
            extract_command_line(&json!({"CommandLine": "  deploy.sh  "})),
            Some("deploy.sh")
        );
        assert_eq!(
            extract_command_line(&json!({"command": "cargo test"})),
            Some("cargo test")
        );
        assert_eq!(
            extract_command_line(&json!({"cmd": "cargo check"})),
            Some("cargo check")
        );
        assert_eq!(extract_command_line(&json!({"path": "/tmp/a"})), None);
    }
}
