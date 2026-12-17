//! The companion's memory directory for maki: a background session's file
//! tools pre-approved, in the directory.

use roamgate_conversation::driver::{BackgroundMemoryLaunch, CompanionMemoryDriver};

pub struct MakiMemoryDriver;

impl CompanionMemoryDriver for MakiMemoryDriver {
    fn reader(&self, _dir: &str) -> Option<BackgroundMemoryLaunch> {
        // maki is given the memory index inline in its prompt.
        None
    }

    fn writer(&self, dir: &str) -> BackgroundMemoryLaunch {
        BackgroundMemoryLaunch {
            args: vec!["--allowed-tools".into(), "read,write,edit,glob,grep".into()],
            tools: "read,write,edit,glob,grep".into(),
            cwd: Some(dir.to_owned()),
        }
    }
}
