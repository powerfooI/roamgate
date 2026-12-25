//! Which conversation agents a pane's host has (`agent_chat.agents`): the
//! program each would start with, looked up on the host itself (over SSH
//! for a remote one) with the user's login shell, as a `!` line runs, and
//! kept a while per connection. A switch to an agent the host does not
//! have is refused before the running one is stopped.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::driver::{CommandOutput, StartOptions};
use crate::holder_script::shell_word;
use crate::shared::lease_str;

use super::Inner;

/// How long a probe's "found" is kept.
const FOUND_TTL_MS: i64 = 5 * 60 * 1000;
/// How long a "missing" is kept for the switcher's list: the user may be
/// installing it right now. A switch never takes a kept "missing": it
/// asks the host again.
const MISSING_TTL_MS: i64 = 30 * 1000;
/// A probe is a `command -v`: it never takes long.
const PROBE_TIMEOUT_MS: u64 = 15_000;

const FOUND: &str = "roamgate-agent:found";
const MISSING: &str = "roamgate-agent:missing";

/// What a probe found on the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Probe {
    Found,
    /// Not there; `looked`: where it was looked for, as said to the user
    /// ("maki on PATH and /Users/me/.local/bin/maki").
    Missing {
        looked: String,
    },
}

/// The probes' answers, by host (the connection) and program: (answer,
/// when, on the service's clock).
#[derive(Default)]
pub(crate) struct AgentProbes {
    known: Mutex<HashMap<(String, String), (Probe, i64)>>,
}

impl AgentProbes {
    fn get(&self, host: &str, program: &str, now: i64) -> Option<Probe> {
        let known = self.known.lock().unwrap();
        let (probe, at) = known.get(&(host.to_owned(), program.to_owned()))?;
        let ttl = match probe {
            Probe::Found => FOUND_TTL_MS,
            Probe::Missing { .. } => MISSING_TTL_MS,
        };
        (now - at < ttl).then(|| probe.clone())
    }

    fn set(&self, host: &str, program: &str, probe: Probe, now: i64) {
        self.known
            .lock()
            .unwrap()
            .insert((host.to_owned(), program.to_owned()), (probe, now));
    }
}

/// The script that prints whether `program` is on the host: on the login
/// shell's PATH or in `~/.local/bin` (where the agents' installers put
/// them, which a login shell's PATH may lack), or, for a path, executable;
/// "missing" with the host's `$HOME`, to say where it looked. It is
/// given to the user's login shell, which may not be POSIX (fish): that
/// shell only runs `sh -c '<script>' sh <program>`, a line every shell
/// reads the same, and `sh` runs the script with the login shell's PATH.
pub(crate) fn probe_script(program: &str) -> String {
    let (check, arg) = if let Some(rest) = program.strip_prefix("~/") {
        (r#"[ -x "$HOME/$1" ]"#, rest)
    } else if program.contains(['/', '\\']) {
        (r#"[ -x "$1" ]"#, program)
    } else {
        (
            r#"command -v -- "$1" >/dev/null 2>&1 || [ -x "$HOME/.local/bin/$1" ]"#,
            program,
        )
    };
    let script = format!(r#"if {check}; then echo {FOUND}; else echo {MISSING} "$HOME"; fi"#);
    match shell_word(arg) {
        Some(word) => format!("sh -c '{script}' sh {word}"),
        // A backslash (a Windows path): only a POSIX shell reads it the
        // same, which is what a Windows host's login shell (Git Bash) is.
        None => format!("set -- {}; {script}", sh_quote(arg)),
    }
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Where a probe of `program` looked, with the host's home.
pub(crate) fn looked_for(program: &str, home: Option<&str>) -> String {
    let home = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| !home.is_empty())
        .unwrap_or("~");
    if let Some(rest) = program.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else if program.contains(['/', '\\']) {
        program.to_owned()
    } else {
        format!("{program} on PATH and {home}/.local/bin/{program}")
    }
}

/// What a probe's run says: None when it cannot tell. Only the script's
/// own last line counts, and a "missing" only from a run that ended
/// well: a shell that failed (a folder gone, a shell error) tells nothing.
pub(crate) fn probe_answer(program: &str, output: &CommandOutput) -> Option<Probe> {
    let line = output
        .stdout
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())?;
    if line == FOUND {
        return Some(Probe::Found);
    }
    let home = line.strip_prefix(MISSING)?;
    if !(home.is_empty() || home.starts_with(' ')) || output.code != Some(0) {
        return None;
    }
    let home = home.trim();
    Some(Probe::Missing {
        looked: looked_for(program, (!home.is_empty()).then_some(home)),
    })
}

/// Whether a start's refusal says `program` is not there: the OS's words
/// for it, and when they name a file (the holder's `[Errno 2] No such
/// file or directory: '<file>'`), that file is the program, not the
/// folder it was to run in.
pub(crate) fn refusal_says_missing(reason: &str, program: &str) -> bool {
    const PYTHON: &str = "No such file or directory: ";
    if let Some((_, named)) = reason.rsplit_once(PYTHON) {
        let named = named.trim().trim_matches(['\'', '"']);
        let base = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
        return named == program || base(named) == base(program);
    }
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
    /// tell (no shell there, the host unreachable, the probe's own shell
    /// failed), which never refuses. `ask_again`: a kept "missing" is not
    /// taken (a switch: the user may have installed it since).
    pub(crate) async fn agent_probe(
        &self,
        pane_id: &str,
        agent: &str,
        ask_again: bool,
    ) -> Option<Probe> {
        self.options.run_shell.as_ref()?;
        let program = self.agent_program(pane_id, agent);
        let host = &self.options.connection_id;
        match self.agent_probes.get(host, &program, self.now()) {
            Some(Probe::Missing { .. }) if ask_again => {}
            Some(known) => return Some(known),
            None => {}
        }
        let script = probe_script(&program);
        let run = self.command_runner(pane_id);
        let answer = match run(script, PROBE_TIMEOUT_MS).await {
            Ok(output) => {
                let answer = probe_answer(&program, &output);
                if answer.is_none() {
                    self.log(
                        "the agent probe could not tell",
                        json!({"pane": pane_id, "agent": agent, "program": program,
                               "code": output.code, "stdout": output.stdout, "stderr": output.stderr}),
                    );
                }
                answer
            }
            Err(error) => {
                self.log(
                    "the agent probe did not run",
                    json!({"pane": pane_id, "agent": agent, "program": program, "error": error}),
                );
                None
            }
        };
        if let Some(answer) = &answer {
            self.agent_probes
                .set(host, &program, answer.clone(), self.now());
        }
        answer
    }

    /// A start of `agent` said its program is not there (`error`): the
    /// host is asked again, and the switch says what it found. Some(text):
    /// the agent is missing; None: it is there, and the start failed for
    /// another reason, said in its own words.
    pub(crate) async fn missing_start_text(
        &self,
        pane_id: &str,
        agent: &str,
        staying_on: &str,
    ) -> Option<String> {
        let program = self.agent_program(pane_id, agent);
        let looked = match self.agent_probe(pane_id, agent, true).await {
            Some(Probe::Found) => return None,
            Some(Probe::Missing { looked }) => looked,
            None => {
                let looked = format!("{program} on the pane's PATH");
                self.agent_probes.set(
                    &self.options.connection_id,
                    &program,
                    Probe::Missing {
                        looked: looked.clone(),
                    },
                    self.now(),
                );
                looked
            }
        };
        Some(self.not_installed_text(agent, staying_on, &looked))
    }

    /// The sentence a switch to an agent the host does not have says.
    pub(crate) fn not_installed_text(&self, agent: &str, staying_on: &str, looked: &str) -> String {
        let name = self.options.drivers.of(Some(agent)).protocol.display_name();
        let staying = self
            .options
            .drivers
            .of(Some(staying_on))
            .protocol
            .display_name();
        format!(
            "{name} wasn't found on {} (looked for {looked}); staying on {staying}",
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
                self.agent_probe(pane_id, agent, false)
                    .await
                    .map(|probe| probe == Probe::Found)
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

    fn ran(code: Option<i32>, stdout: &str) -> CommandOutput {
        CommandOutput {
            code,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    #[test]
    fn the_probe_says_found_or_missing_and_nothing_else_counts() {
        assert_eq!(
            probe_answer("agy", &ran(Some(0), "roamgate-agent:found\n")),
            Some(Probe::Found)
        );
        assert_eq!(
            probe_answer(
                "agy",
                &ran(Some(0), "motd\nroamgate-agent:missing /home/me\n")
            ),
            Some(Probe::Missing {
                looked: "agy on PATH and /home/me/.local/bin/agy".into()
            })
        );
        assert_eq!(probe_answer("agy", &ran(Some(0), "")), None);
        assert_eq!(
            probe_answer("agy", &ran(Some(127), "sh: not found\n")),
            None
        );
        assert_eq!(
            probe_answer("agy", &ran(Some(0), "roamgate-agent:missingly\n")),
            None
        );
    }

    #[test]
    fn a_missing_from_a_shell_that_failed_cannot_tell() {
        // The probe's folder gone, or its shell erring after the line.
        assert_eq!(
            probe_answer("agy", &ran(Some(126), "roamgate-agent:missing /home/me\n")),
            None
        );
        assert_eq!(
            probe_answer("agy", &ran(None, "roamgate-agent:missing /home/me\n")),
            None
        );
    }

    #[test]
    fn the_probe_is_one_sh_line_any_login_shell_reads_the_same() {
        assert_eq!(
            probe_script("agy"),
            r#"sh -c 'if command -v -- "$1" >/dev/null 2>&1 || [ -x "$HOME/.local/bin/$1" ]; then echo roamgate-agent:found; else echo roamgate-agent:missing "$HOME"; fi' sh agy"#
        );
        assert!(
            probe_script("/opt/it's/agy").ends_with(r#"[ -x "$1" ]; then echo roamgate-agent:found; else echo roamgate-agent:missing "$HOME"; fi' sh '/opt/it'\''s/agy'"#)
        );
        assert!(probe_script("~/bin/agy").contains(r#"[ -x "$HOME/$1" ]; then"#));
        assert!(probe_script("~/bin/agy").ends_with(" sh bin/agy"));
        // fish reads a backslash in single quotes otherwise: a Windows
        // path goes to the POSIX shell such a host has as it is.
        assert!(
            probe_script(r"C:\Tools\agy.exe")
                .starts_with(r#"set -- 'C:\Tools\agy.exe'; if [ -x "$1" ]"#)
        );
    }

    #[test]
    fn where_a_probe_looked_names_the_host_s_files() {
        assert_eq!(
            looked_for("maki", Some("/Users/me/")),
            "maki on PATH and /Users/me/.local/bin/maki"
        );
        assert_eq!(
            looked_for("maki", None),
            "maki on PATH and ~/.local/bin/maki"
        );
        assert_eq!(
            looked_for("~/bin/maki", Some("/Users/me")),
            "/Users/me/bin/maki"
        );
        assert_eq!(looked_for("/opt/maki", Some("/Users/me")), "/opt/maki");
    }

    #[test]
    fn a_missing_program_is_told_from_other_start_failures() {
        assert!(refusal_says_missing(
            "agy did not start: [Errno 2] No such file or directory: 'agy'",
            "agy"
        ));
        assert!(refusal_says_missing(
            "agy did not start: [Errno 2] No such file or directory: '/opt/bin/agy'",
            "agy"
        ));
        assert!(refusal_says_missing(
            "No such file or directory (os error 2)",
            "agy"
        ));
        assert!(!refusal_says_missing(
            "agy did not start: [Errno 13] Permission denied",
            "agy"
        ));
        // The folder it was to run in is gone: the program is there.
        assert!(!refusal_says_missing(
            "maki did not start: [Errno 2] No such file or directory: '/Users/me/gone'",
            "maki"
        ));
    }

    #[test]
    fn answers_are_kept_per_host_and_a_missing_not_for_long() {
        let probes = AgentProbes::default();
        let missing = Probe::Missing {
            looked: "maki on PATH and ~/.local/bin/maki".into(),
        };
        probes.set("desktop", "maki", missing.clone(), 0);
        probes.set("mac", "maki", Probe::Found, 0);
        assert_eq!(probes.get("desktop", "maki", 1_000), Some(missing));
        assert_eq!(probes.get("mac", "maki", 1_000), Some(Probe::Found));
        assert_eq!(probes.get("laptop", "maki", 1_000), None);
        assert_eq!(probes.get("desktop", "maki", MISSING_TTL_MS), None);
        assert_eq!(
            probes.get("mac", "maki", MISSING_TTL_MS),
            Some(Probe::Found)
        );
        assert_eq!(probes.get("mac", "maki", FOUND_TTL_MS), None);
    }
}
