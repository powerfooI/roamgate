//! The Codex TUI's terminal driver: process detection, kept flags, screen
//! readiness, `/quit`, `codex resume <id>` to resume.
//!
//! Herdr names a Codex pane's session through its Codex integration (a
//! `SessionStart` hook that reports the thread with the pane's
//! `HERDR_PANE_ID`); the headless `codex app-server` runs the same hook,
//! so the pane keeps its session while Roamgate drives it.

use std::sync::LazyLock;

use regex::Regex;
use roamgate_agents::js;
use roamgate_conversation::driver::{
    PaneProcess, TerminalDriver, TerminalReadiness, UNNAMED_SESSION_ID,
};

use crate::flags;

static CODEX_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|/)codex(?:\.exe|\.js)?$").unwrap());
static CODEX_CMDLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s/])codex(?:\.exe|\.js)?(?:\s|$)").unwrap());
static PS_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d+)\s+(.*)$").unwrap());
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-9;:?]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])").unwrap()
});

/// Codex's subcommands that are not its TUI (`resume` and `fork` are).
const NOT_TUI: &[&str] = &[
    "exec",
    "e",
    "review",
    "login",
    "logout",
    "mcp",
    "mcp-server",
    "plugin",
    "app-server",
    "remote-control",
    "completion",
    "update",
    "doctor",
    "sandbox",
    "debug",
    "apply",
    "a",
    "cloud",
    "exec-server",
    "features",
    "help",
    "queue",
    "archive",
    "delete",
    "unarchive",
    "agents",
    "migrate-rollouts",
    "migrate-nfs-db",
    "proto",
];

/// The arguments after the `codex` program among `parts`, if one is.
fn after_codex<'a>(parts: &'a [&'a str]) -> Option<&'a [&'a str]> {
    let at = parts.iter().position(|part| CODEX_PART.is_match(part))?;
    Some(&parts[at + 1..])
}

/// The first word of Codex's arguments that is not a flag (or a flag's
/// value) is its subcommand.
fn subcommand<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        index += 1;
        if arg.starts_with('-') {
            let takes_value = matches!(
                arg,
                "-m" | "--model"
                    | "-s"
                    | "--sandbox"
                    | "-a"
                    | "--ask-for-approval"
                    | "-c"
                    | "--config"
                    | "--enable"
                    | "--disable"
                    | "-p"
                    | "--profile"
                    | "-C"
                    | "--cd"
                    | "--add-dir"
                    | "-i"
                    | "--image"
                    | "--remote"
                    | "--remote-auth-token-env"
                    | "--local-provider"
                    | "--env"
            );
            if takes_value {
                index += 1;
            }
            continue;
        }
        return Some(arg);
    }
    None
}

fn is_tui(parts: &[&str]) -> bool {
    match after_codex(parts) {
        Some(args) => !subcommand(args).is_some_and(|sub| NOT_TUI.contains(&sub)),
        None => false,
    }
}

fn is_tui_line(line: &str) -> bool {
    let parts: Vec<&str> = line.split_whitespace().collect();
    is_tui(&parts)
}

/// The interactive `codex` terminal driver.
pub struct CodexTerminalDriver;

impl TerminalDriver for CodexTerminalDriver {
    fn agent(&self) -> &str {
        "codex"
    }

    fn herdr_agent(&self) -> &str {
        "codex"
    }

    fn display_name(&self) -> &str {
        "Codex"
    }

    fn is_agent_process(&self, process: &PaneProcess) -> bool {
        let mut parts: Vec<&str> = vec![process.argv0.as_deref().unwrap_or("")];
        parts.extend(process.argv.iter().flatten().map(String::as_str));
        if after_codex(&parts).is_some() {
            return is_tui(&parts);
        }
        let cmdline = process.cmdline.as_deref().unwrap_or("");
        CODEX_CMDLINE.is_match(cmdline) && is_tui_line(cmdline)
    }

    fn kept_flags(&self, process: &PaneProcess) -> Vec<String> {
        let argv: &[String] = process.argv.as_deref().unwrap_or(&[]);
        let at = argv.iter().position(|arg| CODEX_PART.is_match(arg));
        flags::kept_flags(&argv[at.map_or(0, |at| at + 1)..])
    }

    fn readiness(&self, screen: &str) -> TerminalReadiness {
        let plain = ESCAPE.replace_all(screen, "").to_lowercase();
        let asking = [
            "would you like to run the following command",
            "would you like to make the following edits",
            "would you like to grant",
            "allow command?",
            "approve this",
        ];
        let refusal = asking
            .iter()
            .any(|text| plain.contains(text))
            .then(|| "Codex is asking for a permission in the terminal".to_owned());
        TerminalReadiness {
            background: None,
            background_known: true,
            agents_listed: 0,
            refusal,
        }
    }

    fn exit_command(&self) -> &str {
        "/quit"
    }

    fn exit_dialog(&self, _screen: &str) -> Option<String> {
        None
    }

    /// Codex's "Update available" at its start: Esc skips it this once,
    /// changing nothing.
    fn dismissable_prompt(&self, screen: &str) -> Option<(String, String)> {
        let plain = ESCAPE.replace_all(screen, "").to_lowercase();
        (plain.contains("update available") && plain.contains("esc skip"))
            .then(|| ("Escape".to_owned(), "its update prompt".to_owned()))
    }

    fn background_work(&self, _screen: &str) -> Option<String> {
        None
    }

    fn resume_argv(&self, session_id: &str, flags: &[String]) -> Vec<String> {
        let mut argv = vec!["codex".to_owned()];
        if !session_id.is_empty() && session_id != UNNAMED_SESSION_ID {
            argv.push("resume".to_owned());
            argv.extend(flags.iter().cloned());
            argv.push(session_id.to_owned());
        } else {
            argv.extend(flags.iter().cloned());
        }
        argv
    }

    /// `codex app-server` is told its thread over the protocol: its
    /// command line never names it.
    fn headless_probe(&self, ps: &str, session_ids: &[String]) -> bool {
        let ids: Vec<&str> = session_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.is_empty())
            .collect();
        !ids.is_empty()
            && ps.split('\n').any(|line| {
                CODEX_CMDLINE.is_match(line)
                    && line.contains(" app-server")
                    && ids.iter().any(|id| line.contains(id))
            })
    }

    fn interactive_writer(
        &self,
        ps: &str,
        session_ids: &[String],
        except_pids: &[u32],
    ) -> Option<u32> {
        let ids: Vec<&str> = session_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.is_empty())
            .collect();
        if ids.is_empty() {
            return None;
        }
        for line in ps.split('\n') {
            let Some(found) = PS_LINE.captures(line) else {
                continue;
            };
            let pid = js::number_from_text(&found[1]);
            let args = &found[2];
            if except_pids.iter().any(|except| f64::from(*except) == pid)
                || !CODEX_CMDLINE.is_match(args)
                || !is_tui_line(args)
            {
                continue;
            }
            let words: Vec<&str> = args.split_whitespace().collect();
            let resumes = words
                .iter()
                .position(|word| *word == "resume" || *word == "fork")
                .is_some_and(|at| words[at..].iter().any(|word| ids.contains(word)));
            if resumes {
                return (pid >= 0.0 && pid <= f64::from(u32::MAX)).then_some(pid as u32);
            }
        }
        None
    }

    /// Herdr learns a Codex pane's session from Codex's SessionStart hook,
    /// which a resumed TUI runs only at its first message: until then the
    /// session is the rollout the TUI holds open.
    fn session_probe(&self, pid: u32) -> Option<String> {
        Some(roamgate_agents::utils::open_files_script(pid))
    }

    /// The first rollout the process opened: its own thread's (its
    /// subagents' come after).
    fn session_from_probe(&self, output: &str) -> Option<String> {
        output
            .lines()
            .find_map(|line| ROLLOUT.captures(line))
            .map(|found| found[1].to_owned())
    }
}

/// A rollout, as `readlink` or `lsof -Fn` names it.
static ROLLOUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[/\\]sessions[/\\]\d{4}[/\\]\d{2}[/\\]\d{2}[/\\]rollout-[^/\\]*?([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\.jsonl\s*$",
    )
    .unwrap()
});

#[cfg(test)]
mod tests {
    use super::*;

    fn process(argv: &[&str]) -> PaneProcess {
        PaneProcess {
            pid: 10,
            argv: Some(argv.iter().map(|word| (*word).to_owned()).collect()),
            ..Default::default()
        }
    }

    #[test]
    fn the_tui_is_told_from_the_app_server_exec_and_other_subcommands() {
        let tui = process(&[
            "node",
            "/home/u/.npm-global/bin/codex",
            "-m",
            "gpt-6",
            "--no-daemon",
            "resume",
            "01a2",
        ]);
        assert!(CodexTerminalDriver.is_agent_process(&tui));
        assert_eq!(
            CodexTerminalDriver.kept_flags(&tui),
            ["-m", "gpt-6", "--no-daemon"]
        );
        assert!(CodexTerminalDriver.is_agent_process(&process(&["codex"])));
        assert!(CodexTerminalDriver.is_agent_process(&process(&[
            "/usr/bin/codex",
            "-c",
            "model=\"x\"",
            "fix the build"
        ])));
        for headless in [
            &["codex", "app-server"][..],
            &["/v/bin/codex", "-c", "a=1", "app-server"],
            &["codex", "exec", "--json", "hi"],
            &["codex", "mcp-server"],
            &["codex", "login", "status"],
        ] {
            assert!(
                !CodexTerminalDriver.is_agent_process(&process(headless)),
                "{headless:?}"
            );
        }
        assert!(!CodexTerminalDriver.is_agent_process(&process(&["codexer"])));
    }

    #[test]
    fn it_resumes_with_resume_and_finds_a_tui_writing_the_session() {
        assert_eq!(
            CodexTerminalDriver.resume_argv("01a2", &["--no-daemon".into()]),
            ["codex", "resume", "--no-daemon", "01a2"]
        );
        assert_eq!(
            CodexTerminalDriver.resume_argv(UNNAMED_SESSION_ID, &["-m".into(), "o3".into()]),
            ["codex", "-m", "o3"]
        );
        let ps = " 101 codex app-server -c model=\"x\"\n 202 node /bin/codex resume 01a2\n 303 /usr/bin/codex resume --no-daemon 01a3\n";
        let ids = |id: &str| vec![id.to_owned()];
        assert_eq!(
            CodexTerminalDriver.interactive_writer(ps, &ids("01a2"), &[]),
            Some(202)
        );
        assert_eq!(
            CodexTerminalDriver.interactive_writer(ps, &ids("01a2"), &[202]),
            None
        );
        assert_eq!(
            CodexTerminalDriver.interactive_writer(ps, &ids("01a3"), &[]),
            Some(303)
        );
    }

    #[test]
    fn a_resumed_tui_s_session_is_the_first_rollout_it_holds() {
        let script = CodexTerminalDriver.session_probe(42).unwrap();
        assert!(script.contains("/proc/42/fd"));
        assert!(script.contains("lsof -p 42 -Fn"));
        let linux = "/home/u/.codex/state_5.sqlite\n\
                     /home/u/.codex/thread-writer-locks/01a26b4b-a3cc-7ce3-90c3-6701ef622245.lock\n\
                     /home/u/.codex/sessions/2026/12/12/rollout-2026-12-12T14-27-28-01a26b4b-a3cc-7ce3-90c3-6701ef622245.jsonl\n\
                     /home/u/.codex/sessions/2026/12/12/rollout-2026-12-12T14-29-00-01a26b51-601c-7542-abe9-294d171b6f64.jsonl\n";
        assert_eq!(
            CodexTerminalDriver.session_from_probe(linux).as_deref(),
            Some("01a26b4b-a3cc-7ce3-90c3-6701ef622245")
        );
        let mac = "p42\nfcwd\nn/Users/u/.codex/sessions/2026/12/12/rollout-2026-12-12T14-27-28-01a26b4b-a3cc-7ce3-90c3-6701ef622245.jsonl\n";
        assert_eq!(
            CodexTerminalDriver.session_from_probe(mac).as_deref(),
            Some("01a26b4b-a3cc-7ce3-90c3-6701ef622245")
        );
        // A TUI with no message yet holds only its lock: no session.
        assert_eq!(
            CodexTerminalDriver.session_from_probe(
                "/home/u/.codex/thread-writer-locks/01a26b51-601c-7542-abe9-294d171b6f64.lock\n"
            ),
            None
        );
    }

    #[test]
    fn codex_s_update_prompt_is_skipped_with_escape() {
        let screen = "  Update available · 0.174.0 → 0.177.3\n  Release notes: https://github.com/openai/codex/releases/latest\n› 1. Update now (runs `npm install -g @openai/codex`)\n  2. Skip\n  3. Skip until next version\n\n  enter continue · esc skip\n";
        assert_eq!(
            CodexTerminalDriver.dismissable_prompt(screen),
            Some(("Escape".to_owned(), "its update prompt".to_owned()))
        );
        assert_eq!(
            CodexTerminalDriver.dismissable_prompt("› Ask Codex to do anything\n"),
            None
        );
    }

    #[test]
    fn an_approval_in_the_terminal_holds_the_switch() {
        assert!(
            CodexTerminalDriver
                .readiness(
                    "\x1b[1mWould you like to run the following command?\x1b[0m\n $ rm -rf x"
                )
                .refusal
                .is_some()
        );
        assert!(
            CodexTerminalDriver
                .readiness("› Ask Codex to do anything\n  gpt-6 high · 100% left")
                .refusal
                .is_none()
        );
    }
}
