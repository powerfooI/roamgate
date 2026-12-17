//! The companion's memory directory for Codex: a background session in
//! the directory, its sandbox letting it write there only.

use roamgate_conversation::driver::{BackgroundMemoryLaunch, CompanionMemoryDriver};

pub struct CodexMemoryDriver;

impl CompanionMemoryDriver for CodexMemoryDriver {
    fn reader(&self, _dir: &str) -> Option<BackgroundMemoryLaunch> {
        // Codex is given the memory index inline in its prompt.
        None
    }

    fn writer(&self, dir: &str) -> BackgroundMemoryLaunch {
        BackgroundMemoryLaunch {
            args: vec!["--sandbox".into(), "workspace-write".into()],
            tools: String::new(),
            cwd: Some(dir.to_owned()),
        }
    }
}
