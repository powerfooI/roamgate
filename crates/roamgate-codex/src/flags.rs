//! The Codex TUI's flags that its headless run (`codex app-server`) and its
//! resumed TUI (`codex resume ... <id>`) keep.
//!
//! `codex app-server` takes configuration overrides only (`-c key=value`,
//! `--enable`, `--disable`): the TUI's model, sandbox, approval policy and
//! web search become the `-c` overrides they stand for there. What only a
//! TUI means (`--no-daemon`, `--no-alt-screen`, `--add-dir`, `-p`) is kept
//! for the resumed TUI alone.

/// A kept flag: whether it takes a value.
fn kept(flag: &str) -> Option<bool> {
    Some(match flag {
        "-m" | "--model" | "-s" | "--sandbox" | "-a" | "--ask-for-approval" | "-c" | "--config"
        | "--enable" | "--disable" | "-p" | "--profile" | "--add-dir" | "--local-provider" => true,
        "--search"
        | "--oss"
        | "--no-daemon"
        | "--no-alt-screen"
        | "--strict-config"
        | "--approve-for-me"
        | "--dangerously-bypass-approvals-and-sandbox"
        | "--dangerously-bypass-hook-trust" => false,
        _ => return None,
    })
}

/// Each kept flag of `args` (a TUI's arguments after the program) as
/// `(flag, value)`, the value None for a switch; the rest (the prompt,
/// `resume` and its session, `-C`, `-i`, `--remote`) is dropped.
fn kept_pairs(args: &[String]) -> Vec<(String, Option<String>, bool)> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (arg.as_str(), None),
        };
        let Some(takes_value) = kept(flag) else {
            continue;
        };
        if !takes_value {
            if inline.is_none() {
                out.push((flag.to_owned(), None, false));
            }
            continue;
        }
        match inline {
            Some(value) => out.push((flag.to_owned(), Some(value.to_owned()), true)),
            None => {
                if let Some(value) = args.get(index) {
                    out.push((flag.to_owned(), Some(value.clone()), false));
                    index += 1;
                }
            }
        }
    }
    out
}

/// The flags of a TUI's arguments that its headless run and resumed TUI
/// keep, as typed.
pub fn kept_flags(args: &[String]) -> Vec<String> {
    kept_pairs(args)
        .into_iter()
        .flat_map(|(flag, value, inline)| match (value, inline) {
            (Some(value), true) => vec![format!("{flag}={value}")],
            (Some(value), false) => vec![flag, value],
            (None, _) => vec![flag],
        })
        .collect()
}

/// A TOML basic string (JSON's quoting is TOML's).
fn toml_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

/// `codex app-server`'s arguments for the headless run of a TUI's kept
/// flags: `app-server`, then each as the configuration override it
/// stands for.
pub fn headless_args(flags: &[String]) -> Vec<String> {
    let mut args = vec!["app-server".to_owned()];
    let mut config = |text: String| {
        args.push("-c".into());
        args.push(text);
    };
    let mut rest = Vec::new();
    for (flag, value, _) in kept_pairs(flags) {
        match (flag.as_str(), value) {
            ("-m" | "--model", Some(model)) => config(format!("model={}", toml_string(&model))),
            ("-s" | "--sandbox", Some(mode)) => {
                config(format!("sandbox_mode={}", toml_string(&mode)));
            }
            ("-a" | "--ask-for-approval", Some(policy)) => {
                config(format!("approval_policy={}", toml_string(&policy)));
            }
            ("-c" | "--config", Some(pair)) => config(pair),
            ("--search", None) => config("web_search=\"live\"".into()),
            ("--enable" | "--disable", Some(feature)) => rest.push((flag, feature)),
            ("--strict-config", None) => rest.push((flag, String::new())),
            _ => {}
        }
    }
    for (flag, value) in rest {
        args.push(flag);
        if !value.is_empty() {
            args.push(value);
        }
    }
    args
}

/// The value of the last `flag` (any of its spellings) in kept flags.
fn value_of<'a>(flags: &'a [(String, Option<String>, bool)], names: &[&str]) -> Option<&'a str> {
    flags
        .iter()
        .rev()
        .find(|(flag, _, _)| names.contains(&flag.as_str()))
        .and_then(|(_, value, _)| value.as_deref())
}

/// The mode a TUI's flags ran Codex in ([`crate::app_server::MODES`]):
/// `full-access` or `read-only` for its sandbox, else Roamgate's `auto`
/// (the workspace sandbox, what Codex still asks judged by the permission
/// reviewer). None: the TUI chose its approvals itself (`-a untrusted`,
/// `-a never`), which its flags keep, the user asked for what Codex asks.
pub fn start_mode(flags: &[String]) -> Option<String> {
    let pairs = kept_pairs(flags);
    let has = |name: &str| pairs.iter().any(|(flag, _, _)| flag == name);
    if has("--dangerously-bypass-approvals-and-sandbox") {
        return Some(crate::app_server::FULL_ACCESS_MODE.into());
    }
    let sandbox = value_of(&pairs, &["-s", "--sandbox"]);
    let approval = value_of(&pairs, &["-a", "--ask-for-approval"]);
    match (sandbox, approval) {
        (Some("danger-full-access"), _) => Some(crate::app_server::FULL_ACCESS_MODE.into()),
        (Some("read-only"), _) => Some(crate::app_server::READ_ONLY_MODE.into()),
        (_, Some("untrusted" | "never")) => None,
        _ => Some(crate::app_server::AUTO_MODE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn a_tui_keeps_its_model_sandbox_config_and_daemon_flags_only() {
        assert_eq!(
            kept_flags(&words(
                "-m gpt-6 resume 01a2 -C /w --no-daemon -c model_reasoning_effort=high -i x.png fix it"
            )),
            words("-m gpt-6 --no-daemon -c model_reasoning_effort=high")
        );
        assert_eq!(
            kept_flags(&words("--model=o3 --sandbox=read-only --last")),
            words("--model=o3 --sandbox=read-only")
        );
        // A flag missing its value is dropped.
        assert_eq!(kept_flags(&words("-m")), Vec::<String>::new());
    }

    #[test]
    fn the_headless_run_takes_them_as_configuration_overrides() {
        assert_eq!(
            headless_args(&words(
                "-m gpt-6 -s read-only -a on-request --search --no-daemon -c a.b=1 --enable x"
            )),
            vec![
                "app-server",
                "-c",
                "model=\"gpt-6\"",
                "-c",
                "sandbox_mode=\"read-only\"",
                "-c",
                "approval_policy=\"on-request\"",
                "-c",
                "web_search=\"live\"",
                "-c",
                "a.b=1",
                "--enable",
                "x",
            ]
        );
        assert_eq!(headless_args(&[]), words("app-server"));
    }

    #[test]
    fn the_start_mode_follows_the_tui_s_sandbox_and_approvals() {
        let mode = |text: &str| start_mode(&words(text));
        assert_eq!(mode("").as_deref(), Some("auto"));
        assert_eq!(mode("-m gpt-6 --no-daemon").as_deref(), Some("auto"));
        assert_eq!(mode("-s read-only").as_deref(), Some("read-only"));
        assert_eq!(
            mode("--dangerously-bypass-approvals-and-sandbox").as_deref(),
            Some("full-access")
        );
        assert_eq!(
            mode("-s danger-full-access").as_deref(),
            Some("full-access")
        );
        assert_eq!(mode("-a untrusted"), None);
        assert_eq!(mode("-a never"), None);
    }
}
