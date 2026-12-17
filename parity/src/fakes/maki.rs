//! fake-maki: maki.
//!
//! - `maki [global flags] acp [-m ...] [--yolo]` speaks ACP
//!   ([`super::acp`]) as maki 0.4.5 does: `session/load` and no
//!   `session/resume`, the model as the `model` configuration option.
//! - Run by a fake Herdr terminal pane (`PARITY_CLAUDE_TUI`), the TUI:
//!   it stays until killed or its stdin closes, holding the log of the
//!   script's `tui_session` open (`<state>/maki/sessions/<id>.jsonl`), as
//!   maki's TUI does.
//! - Otherwise (`maki -p ...`) a rule's answer, as every fake.

use super::acp::{self, Flavor};
use super::respond;
use super::script::{Answer, Script};

const MAKI: Flavor = Flavor {
    agent: "maki",
    session: "ChvKEvuSHHGgTLWM5Ku7w",
    model: "fake/maki-model",
    config_options: true,
    resume: false,
};

pub fn run(args: &[String], script: &Script, picked: Option<Answer>) -> i32 {
    if std::env::var_os("PARITY_CLAUDE_TUI").is_some() {
        // Held open while the TUI runs, as maki's TUI holds its session's.
        let _lock = script
            .extra
            .get("tui_session")
            .and_then(serde_json::Value::as_str)
            .and_then(hold_session_lock);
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
    if !args.iter().any(|arg| arg == "acp") {
        return match &script.default {
            Some(default) => respond(default, &std::env::current_dir().unwrap_or_default()),
            None => 0,
        };
    }
    acp::serve(script, &MAKI)
}

/// Opens (creating it) the log maki's TUI appends a live session to.
fn hold_session_lock(session: &str) -> Option<std::fs::File> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".local/state"))
        })?;
    let sessions = state.join("maki").join("sessions");
    std::fs::create_dir_all(&sessions).ok()?;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(sessions.join(format!("{session}.jsonl")))
        .ok()
}
