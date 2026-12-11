//! The `maki` TUI's flags that its headless run (`maki acp`) and its
//! resumed TUI keep.

/// Where a kept flag goes in `maki ... acp ...`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Before the subcommand (`maki --no-jit acp`).
    Global,
    /// After it: `maki acp` takes only `-m` and `--yolo`.
    Acp,
}

/// A kept flag: whether it takes a value, and where it goes.
fn kept(flag: &str) -> Option<(bool, Place)> {
    Some(match flag {
        "-m" | "--model" => (true, Place::Acp),
        "--yolo" | "--dangerously-skip-permissions" => (false, Place::Acp),
        "--no-jit" | "--no-plugins" | "--no-commands" | "--no-rtk" => (false, Place::Global),
        "--allowed-tools" | "--allowedTools" | "--disallowed-tools" | "--disallowedTools" => {
            (true, Place::Global)
        }
        _ => return None,
    })
}

/// Each kept flag of `args` (a TUI's arguments after the program), with
/// its value and place; the rest (the prompt, `-s`, `-c`) is dropped.
fn kept_words(args: &[String]) -> Vec<(Vec<String>, Place)> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, _)) if flag.starts_with("--") => (flag, true),
            _ => (arg.as_str(), false),
        };
        index += 1;
        let Some((takes_value, place)) = kept(flag) else {
            continue;
        };
        if !takes_value {
            if !inline {
                out.push((vec![arg.clone()], place));
            }
            continue;
        }
        if inline {
            out.push((vec![arg.clone()], place));
        } else if let Some(value) = args.get(index) {
            out.push((vec![arg.clone(), value.clone()], place));
            index += 1;
        }
    }
    out
}

/// The flags of a TUI's arguments that its headless run and resumed TUI
/// keep, as typed.
pub fn kept_flags(args: &[String]) -> Vec<String> {
    kept_words(args)
        .into_iter()
        .flat_map(|(words, _)| words)
        .collect()
}

/// `maki`'s arguments for the headless run of a TUI's kept flags: the
/// global ones, `acp`, then `-m` and `--yolo`.
pub fn headless_args(flags: &[String]) -> Vec<String> {
    let words = kept_words(flags);
    let mut args: Vec<String> = words
        .iter()
        .filter(|(_, place)| *place == Place::Global)
        .flat_map(|(words, _)| words.iter().cloned())
        .collect();
    args.push("acp".into());
    for (words, place) in &words {
        if *place != Place::Acp {
            continue;
        }
        if words[0] == "--dangerously-skip-permissions" {
            args.push("--yolo".into());
        } else {
            args.extend(words.iter().cloned());
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn a_tui_keeps_its_model_permissions_and_loading_flags_only() {
        assert_eq!(
            kept_flags(&words(
                "-m igalia/kimi-k3 -s abc --yolo --no-jit -c --allowed-tools read,grep fix it"
            )),
            words("-m igalia/kimi-k3 --yolo --no-jit --allowed-tools read,grep")
        );
        assert_eq!(
            kept_flags(&words("--model=a/b --print --verbose")),
            words("--model=a/b")
        );
        // A flag missing its value is dropped.
        assert_eq!(kept_flags(&words("-m")), Vec::<String>::new());
    }

    #[test]
    fn the_headless_run_puts_global_flags_before_acp_and_the_rest_after() {
        assert_eq!(
            headless_args(&words(
                "-m igalia/kimi-k3 --dangerously-skip-permissions --no-jit --allowedTools read"
            )),
            words("--no-jit --allowedTools read acp -m igalia/kimi-k3 --yolo")
        );
        assert_eq!(headless_args(&[]), words("acp"));
    }
}
