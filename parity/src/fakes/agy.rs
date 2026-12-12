//! fake-agy: the Antigravity CLI.
//!
//! - `agy acp` speaks ACP ([`super::acp`]), with `session/resume` and
//!   `models: {currentModelId}`.
//! - Run by a fake Herdr terminal pane (`PARITY_CLAUDE_TUI`), the TUI:
//!   it stays until killed or its stdin closes.
//! - Otherwise (`agy -p /usage ...`) a rule's answer, as every fake.

use super::acp::{self, Flavor};
use super::respond;
use super::script::{Answer, Script};

const AGY: Flavor = Flavor {
    agent: "agy",
    session: "00000000-0000-4000-8000-0000000000a1",
    model: "gemini-fake",
    config_options: false,
    resume: true,
};

pub fn run(args: &[String], script: &Script, picked: Option<Answer>) -> i32 {
    if std::env::var_os("PARITY_CLAUDE_TUI").is_some() {
        let mut sink = String::new();
        while std::io::stdin()
            .read_line(&mut sink)
            .map(|n| n > 0)
            .unwrap_or(false)
        {
            sink.clear();
        }
        return 0;
    }
    if let Some(answer) = &picked {
        return respond(answer, &std::env::current_dir().unwrap_or_default());
    }
    if args.first().map(String::as_str) != Some("acp") {
        return match &script.default {
            Some(default) => respond(default, &std::env::current_dir().unwrap_or_default()),
            None => 0,
        };
    }
    acp::serve(script, &AGY)
}
