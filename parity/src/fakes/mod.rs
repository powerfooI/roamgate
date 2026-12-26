//! The fakes of the plan's section 5.3.
//!
//! Command fakes are one binary (`parity-fake`) installed in the run's
//! `bin/` under every name below, so the server under test finds them
//! first on its PATH. Socket fakes run inside the harness: `herdr` (the
//! control and client sockets, on Herdr's own types), `http` (push
//! services, model downloads, an OpenAI-style endpoint, update mirrors).

pub mod acp;
pub mod agent_socket;
pub mod agy;
pub mod claude;
pub mod codex;
pub mod forge;
pub mod herdr;
pub mod herdr_panes;
pub mod http;
pub mod maki;
pub mod pi;
pub mod script;
pub mod sessions;
pub mod ssh;
pub mod voice;

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use script::Answer;

/// Every program the command fakes stand for, by fake.
pub const COMMAND_FAKES: &[(&str, &[&str])] = &[
    ("fake-ssh", &["ssh"]),
    ("fake-glab", &["glab"]),
    ("fake-gh", &["gh"]),
    ("fake-claude", &["claude"]),
    ("fake-agy", &["agy"]),
    ("fake-maki", &["maki"]),
    ("fake-acp", &["dsh", "kimi"]),
    ("fake-pi", &["pi"]),
    ("fake-codex", &["codex"]),
    ("fake-voice-helper", &["roamgate-voice"]),
    ("fake-provider", &["time-report-provider"]),
    (
        "fake-svc",
        &[
            "clauth",
            "systemctl",
            "journalctl",
            "launchctl",
            "schtasks",
            "powershell",
            "pwsh",
            "nvidia-smi",
            "rocm-smi",
            "system_profiler",
            "gamemoded",
            "host-spawn",
            "lsof",
            "ss",
            "ps",
            "xdg-open",
            "open",
            "explorer",
        ],
    ),
    ("fake-rsync", &["rsync"]),
    ("fake-ytdlp", &["yt-dlp"]),
    ("fake-herdr-cli", &["herdr"]),
];

/// Installs the fake binary under every program name in `bin`.
pub fn install(fake: &Path, bin: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(bin)?;
    for (_, programs) in COMMAND_FAKES {
        for program in *programs {
            install_as(fake, &bin.join(exe(program)))?;
        }
    }
    Ok(())
}

pub fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// Invoke the fake binary as the program named by `path`.
pub fn install_as(fake: &Path, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(path);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        // Once a launcher resolves the symlink, argv[0] names parity-fake
        // and the first argument is mistaken for a program. Use its
        // explicit invocation form and exec so signals still reach it.
        let executable = fake
            .to_str()
            .ok_or_else(|| std::io::Error::other("non-UTF-8 fake path"))?;
        let quoted = executable.replace('\'', "'\\''");
        let launcher = format!("#!/bin/sh\nexec '{quoted}' \"${{0##*/}}\" \"$@\"\n");
        std::fs::write(path, launcher)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::os::unix::fs::symlink(fake, path)
    }
    #[cfg(not(unix))]
    {
        std::fs::copy(fake, path).map(|_| ())
    }
}

/// Writes an answer's output and gives its exit code.
pub fn respond(answer: &Answer, base: &Path) -> i32 {
    if let Some(delay) = answer.delay_ms {
        std::thread::sleep(Duration::from_millis(delay));
    }
    for (path, content) in &answer.files {
        let path = base.join(path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, content);
    }
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(answer.stdout_text().as_bytes());
    let _ = stdout.flush();
    if let Some(text) = &answer.stderr {
        let _ = std::io::stderr().write_all(text.as_bytes());
    }
    answer.exit.unwrap_or(0)
}
