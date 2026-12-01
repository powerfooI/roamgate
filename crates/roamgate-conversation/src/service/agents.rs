//! Which conversation agents a pane's host has (`agent_chat.agents`): the
//! program each would start with, looked up on the host itself (over SSH
//! for a remote one) with the user's login shell, as a `!` line runs, and
//! kept a while per connection. A switch to an agent the host does not
//! have is refused before the running one is stopped.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::driver::StartOptions;
use crate::shared::lease_str;

use super::Inner;

/// How long a probe's answer is kept.
const PROBE_TTL: Duration = Duration::from_secs(5 * 60);
/// A probe is a `command -v`: it never takes long.
const PROBE_TIMEOUT_MS: u64 = 15_000;

const FOUND: &str = "roamgate-agent:found";
const MISSING: &str = "roamgate-agent:missing";

/// The probes' answers, by program: (installed, when).
#[derive(Default)]
pub(crate) struct AgentProbes {
    known: Mutex<HashMap<String, (bool, Instant)>>,
}

impl AgentProbes {
    fn get(&self, program: &str) -> Option<bool> {
        let known = self.known.lock().unwrap();
        let (installed, at) = known.get(program)?;
        (at.elapsed() < PROBE_TTL).then_some(*installed)
    }

    fn set(&self, program: &str, installed: bool) {
        self.known
            .lock()
            .unwrap()
            .insert(program.to_owned(), (installed, Instant::now()));
    }
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// The script that prints whether `program` is on the host: on the login
/// shell's PATH or in `~/.local/bin` (where the agents' installers put
/// them, which a login shell's PATH may lack), or, for a path, executable.
pub(crate) fn probe_script(program: &str) -> String {
    let check = if let Some(rest) = program.strip_prefix("~/") {
        format!("[ -x \"$HOME\"/{} ]", sh_quote(rest))
    } else if program.contains('/') {
        format!("[ -x {} ]", sh_quote(program))
    } else {
        let quoted = sh_quote(program);
        format!("command -v -- {quoted} >/dev/null 2>&1 || [ -x \"$HOME\"/.local/bin/{quoted} ]")
    };
    format!("if {check}; then echo {FOUND}; else echo {MISSING}; fi")
}

/// What a probe's output says: Some(installed), None when it cannot tell.
pub(crate) fn probe_answer(stdout: &str) -> Option<bool> {
    let line = stdout
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())?;
    match line {
        FOUND => Some(true),
        MISSING => Some(false),
        _ => None,
    }
}

/// Whether a start's refusal says the program is not there (the holder's
/// `missing` marker, or the OS's own words for it).
pub(crate) fn refusal_says_missing(reason: &str) -> bool {
    reason.contains("No such file or directory")
        || reason.contains("[Errno 2]")
        || reason.contains("os error 2")
        || reason.contains("cannot find the file")
}

impl Inner {
    /// The connection's name in what is said of its host.
    pub(crate) fn host_label(&self) -> String {
        self.options
            .host_label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| "this host".to_owned())
    }

    /// The program a start of `agent` would run in the pane: its profile's
    /// (an account's), else the driver's own.
    pub(crate) fn agent_program(&self, pane_id: &str, agent: &str) -> String {
        let session_id = self
            .lease(pane_id)
            .and_then(|lease| lease_str(&lease, "session_id").map(str::to_owned))
            .unwrap_or_default();
        if let Ok(Some(command)) = self.command_of_for(&session_id, agent)
            && !command.program.is_empty()
        {
            return command.program;
        }
        let driver = self.options.drivers.of(Some(agent));
        driver
            .protocol
            .start_command(&StartOptions::default())
            .get("argv")
            .and_then(Value::as_array)
            .and_then(|argv| argv.first())
            .and_then(Value::as_str)
            .unwrap_or(agent)
            .to_owned()
    }

    /// Whether the pane's host has `agent`'s program: None when it cannot
    /// tell (no shell there, the host unreachable), which never refuses.
    pub(crate) async fn agent_installed(&self, pane_id: &str, agent: &str) -> Option<bool> {
        self.options.run_shell.as_ref()?;
        let program = self.agent_program(pane_id, agent);
        if let Some(known) = self.agent_probes.get(&program) {
            return Some(known);
        }
        let run = self.command_runner(pane_id);
        let answer = match run(probe_script(&program), PROBE_TIMEOUT_MS).await {
            Ok(output) => probe_answer(&output.stdout),
            Err(error) => {
                self.log(
                    "the agent probe did not run",
                    json!({"pane": pane_id, "agent": agent, "program": program, "error": error}),
                );
                None
            }
        };
        if let Some(installed) = answer {
            self.agent_probes.set(&program, installed);
        }
        answer
    }

    /// A start found `agent`'s program missing: the next probe need not ask.
    pub(crate) fn note_agent_missing(&self, pane_id: &str, agent: &str) {
        let program = self.agent_program(pane_id, agent);
        self.agent_probes.set(&program, false);
    }

    /// The sentence a switch to an agent the host does not have says.
    pub(crate) fn not_installed_text(&self, agent: &str, staying_on: &str) -> String {
        let name = self.options.drivers.of(Some(agent)).protocol.display_name();
        let staying = self
            .options
            .drivers
            .of(Some(staying_on))
            .protocol
            .display_name();
        format!(
            "{name} isn't installed on {}; staying on {staying}",
            self.host_label()
        )
    }

    /// `agent_chat.agents`: each conversation agent, whether the pane's
    /// host has it (null: cannot tell) and which one runs.
    pub(crate) async fn agents(&self, pane_id: &str) -> Value {
        let current = self.driver_of(pane_id).protocol.agent().to_owned();
        let drivers: Vec<(String, String)> = self
            .options
            .drivers
            .all()
            .iter()
            .map(|driver| {
                (
                    driver.protocol.agent().to_owned(),
                    driver.protocol.display_name().to_owned(),
                )
            })
            .collect();
        let probes = drivers.iter().map(|(agent, _)| async {
            // The running one is there.
            if *agent == current && self.owns(pane_id) {
                Some(true)
            } else {
                self.agent_installed(pane_id, agent).await
            }
        });
        let installed = futures_util::future::join_all(probes).await;
        let agents: Vec<Value> = drivers
            .iter()
            .zip(installed)
            .map(|((agent, name), installed)| {
                json!({
                    "agent": agent,
                    "name": name,
                    "installed": installed,
                    "current": *agent == current,
                })
            })
            .collect();
        json!({"agents": agents, "host": self.host_label()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_says_found_or_missing_and_nothing_else_counts() {
        assert_eq!(probe_answer("roamgate-agent:found\n"), Some(true));
        assert_eq!(probe_answer("motd\nroamgate-agent:missing\n"), Some(false));
        assert_eq!(probe_answer(""), None);
        assert_eq!(probe_answer("sh: not found\n"), None);
    }

    #[test]
    fn the_probe_script_quotes_the_program_and_looks_in_local_bin() {
        assert_eq!(
            probe_script("agy"),
            "if command -v -- 'agy' >/dev/null 2>&1 || [ -x \"$HOME\"/.local/bin/'agy' ]; \
             then echo roamgate-agent:found; else echo roamgate-agent:missing; fi"
        );
        assert!(probe_script("/opt/it's/agy").contains("[ -x '/opt/it'\\''s/agy' ]"));
        assert!(probe_script("~/bin/agy").contains("[ -x \"$HOME\"/'bin/agy' ]"));
    }

    #[test]
    fn a_missing_program_is_told_from_other_start_failures() {
        assert!(refusal_says_missing(
            "agy did not start: [Errno 2] No such file or directory: 'agy'"
        ));
        assert!(!refusal_says_missing(
            "agy did not start: [Errno 13] Permission denied"
        ));
    }
}
