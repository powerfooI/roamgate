//! The `maki` TUI's terminal driver: process detection, kept flags,
//! screen readiness, `/exit`, `maki -s <id>` to resume, and the session a
//! running TUI holds.
//!
//! Herdr recognises maki from its screen and reports no session id. A
//! running maki holds its live session's file open: the TUI its log
//! (`<state>/maki/sessions/<id>.jsonl`, appended to once the session has a
//! message), `maki acp` its lock (`<state>/maki/sessions/locks/<id>`), so
//! the pane's session is read from its process's open files on the pane's
//! host.

use std::sync::LazyLock;

use regex::Regex;
use roamgate_agents::js;
use roamgate_conversation::driver::{
    PaneProcess, TerminalDriver, TerminalReadiness, UNNAMED_SESSION_ID,
};

use crate::flags;

static MAKI_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|/)maki(?:\.exe)?$").unwrap());
static MAKI_CMDLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s/])maki(?:\.exe)?(?:\s|$)").unwrap());
static PS_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d+)\s+(.*)$").unwrap());
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-9;:?]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])").unwrap()
});
/// A live session's lock (`maki acp`) or log (the TUI, which appends to
/// it), as `readlink` or `lsof -Fn` names it.
static SESSION_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[/\\]maki[/\\]sessions[/\\](?:locks[/\\]([A-Za-z0-9_-]+)|([A-Za-z0-9_-]+)\.jsonl)\s*$",
    )
    .unwrap()
});

/// `maki acp`, `maki -p`, `maki auth ...`: not the TUI.
fn is_not_tui(parts: &[&str]) -> bool {
    parts.iter().any(|part| {
        matches!(
            *part,
            "acp" | "-p" | "--print" | "auth" | "models" | "mcp" | "prompt" | "migrate" | "index"
        ) || part.starts_with("--output-format")
            || part.starts_with("--input-format")
    })
}

fn is_not_tui_line(line: &str) -> bool {
    is_not_tui(&line.split_whitespace().collect::<Vec<_>>())
}

/// The interactive `maki` terminal driver.
pub struct MakiTerminalDriver;

impl TerminalDriver for MakiTerminalDriver {
    fn agent(&self) -> &str {
        "maki"
    }

    fn herdr_agent(&self) -> &str {
        "maki"
    }

    fn display_name(&self) -> &str {
        "Maki"
    }

    fn is_agent_process(&self, process: &PaneProcess) -> bool {
        let mut parts: Vec<&str> = vec![process.argv0.as_deref().unwrap_or("")];
        parts.extend(process.argv.iter().flatten().map(String::as_str));
        let cmdline = process.cmdline.as_deref().unwrap_or("");
        if is_not_tui(&parts) || (!cmdline.is_empty() && is_not_tui_line(cmdline)) {
            return false;
        }
        parts.iter().any(|part| MAKI_PART.is_match(part)) || MAKI_CMDLINE.is_match(cmdline)
    }

    fn kept_flags(&self, process: &PaneProcess) -> Vec<String> {
        let argv: &[String] = process.argv.as_deref().unwrap_or(&[]);
        let at = argv.iter().rposition(|arg| MAKI_PART.is_match(arg));
        flags::kept_flags(&argv[at.map_or(0, |at| at + 1)..])
    }

    fn readiness(&self, screen: &str) -> TerminalReadiness {
        let plain = ESCAPE.replace_all(screen, "").to_lowercase();
        let refusal = if plain.contains("permission required") {
            Some("Maki is asking for a permission in the terminal".to_owned())
        } else if plain.contains("plan complete") && plain.contains("enter confirm") {
            Some("Maki is waiting for its plan to be confirmed in the terminal".to_owned())
        } else {
            None
        };
        TerminalReadiness {
            background: None,
            background_known: true,
            refusal,
        }
    }

    fn exit_command(&self) -> &str {
        "/exit"
    }

    fn exit_dialog(&self, _screen: &str) -> Option<String> {
        None
    }

    fn background_work(&self, _screen: &str) -> Option<String> {
        None
    }

    fn resume_argv(&self, session_id: &str, flags: &[String]) -> Vec<String> {
        let mut argv = vec!["maki".to_owned()];
        argv.extend(flags.iter().cloned());
        if !session_id.is_empty() && session_id != UNNAMED_SESSION_ID {
            argv.push("-s".to_owned());
            argv.push(session_id.to_owned());
        }
        argv
    }

    /// `maki acp` is told its session over the protocol: its command line
    /// never names it.
    fn headless_probe(&self, ps: &str, session_ids: &[String]) -> bool {
        let ids: Vec<&str> = session_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.is_empty())
            .collect();
        !ids.is_empty()
            && ps.split('\n').any(|line| {
                MAKI_CMDLINE.is_match(line)
                    && line.contains(" acp")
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
                || !MAKI_CMDLINE.is_match(args)
                || is_not_tui_line(args)
            {
                continue;
            }
            if ids.iter().any(|id| {
                args.contains(&format!("-s {id}"))
                    || args.contains(&format!("--session {id}"))
                    || args.contains(&format!("--session={id}"))
            }) {
                return (pid >= 0.0 && pid <= f64::from(u32::MAX)).then_some(pid as u32);
            }
        }
        None
    }

    fn session_probe(&self, pid: u32) -> Option<String> {
        Some(format!(
            "for f in /proc/{pid}/fd/*; do readlink \"$f\"; done 2>/dev/null; \
             if command -v lsof >/dev/null 2>&1; then lsof -p {pid} -Fn 2>/dev/null; fi; true"
        ))
    }

    /// The last live session the process holds (its newest).
    fn session_from_probe(&self, output: &str) -> Option<String> {
        output
            .lines()
            .rev()
            .filter_map(|line| SESSION_FILE.captures(line))
            .find_map(|found| found.get(1).or_else(|| found.get(2)))
            .map(|found| found.as_str().to_owned())
    }
}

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
    fn the_tui_is_told_from_maki_acp_print_and_its_subcommands() {
        let tui = process(&[
            "/usr/local/bin/maki",
            "-m",
            "igalia/kimi-k3",
            "-s",
            "abc",
            "--yolo",
        ]);
        assert!(MakiTerminalDriver.is_agent_process(&tui));
        assert_eq!(
            MakiTerminalDriver.kept_flags(&tui),
            ["-m", "igalia/kimi-k3", "--yolo"]
        );
        for headless in [
            &["maki", "acp"][..],
            &["maki", "--no-jit", "acp"],
            &["maki", "-p", "say ok"],
            &["maki", "auth", "status"],
        ] {
            assert!(
                !MakiTerminalDriver.is_agent_process(&process(headless)),
                "{headless:?}"
            );
        }
        assert!(!MakiTerminalDriver.is_agent_process(&process(&["makisu"])));
    }

    #[test]
    fn it_resumes_with_s_and_finds_a_tui_writing_the_session() {
        assert_eq!(
            MakiTerminalDriver.resume_argv("Chv1", &["--yolo".into()]),
            ["maki", "--yolo", "-s", "Chv1"]
        );
        assert_eq!(
            MakiTerminalDriver.resume_argv(UNNAMED_SESSION_ID, &[]),
            ["maki"]
        );
        let ps = " 101 maki acp -m a/b\n 202 maki -s Chv1\n 303 /usr/bin/maki --session=Chv2\n";
        let ids = |id: &str| vec![id.to_owned()];
        assert_eq!(
            MakiTerminalDriver.interactive_writer(ps, &ids("Chv1"), &[]),
            Some(202)
        );
        assert_eq!(
            MakiTerminalDriver.interactive_writer(ps, &ids("Chv1"), &[202]),
            None
        );
        assert_eq!(
            MakiTerminalDriver.interactive_writer(ps, &ids("Chv2"), &[]),
            Some(303)
        );
    }

    #[test]
    fn a_running_maki_s_session_is_the_lock_it_holds() {
        let script = MakiTerminalDriver.session_probe(42).unwrap();
        assert!(script.contains("/proc/42/fd/*"));
        assert!(script.contains("lsof -p 42 -Fn"));
        let linux = "/dev/pts/3\n/home/u/.local/logs/maki/maki.log\n\
                     /home/u/.local/state/maki/sessions/locks/ChvKbUU3pzvWJvptDGt7D\n";
        assert_eq!(
            MakiTerminalDriver.session_from_probe(linux).as_deref(),
            Some("ChvKbUU3pzvWJvptDGt7D")
        );
        let mac = "p42\nfcwd\nn/Users/u\nn/Users/u/.local/state/maki/sessions/locks/A1\nn/Users/u/.local/state/maki/sessions/locks/B2\n";
        assert_eq!(
            MakiTerminalDriver.session_from_probe(mac).as_deref(),
            Some("B2")
        );
        assert_eq!(MakiTerminalDriver.session_from_probe("/tmp/x\n"), None);
    }

    #[test]
    fn a_permission_or_plan_form_in_the_terminal_holds_the_switch() {
        assert!(
            MakiTerminalDriver
                .readiness("\x1b[1mpermission required\x1b[0m\n bash: ls  y allow  n deny")
                .refusal
                .is_some()
        );
        assert!(
            MakiTerminalDriver
                .readiness(" ⠋ [BUILD] igalia/kimi-k3")
                .refusal
                .is_none()
        );
    }
}
