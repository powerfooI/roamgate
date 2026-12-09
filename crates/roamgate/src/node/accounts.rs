//! `roamgate node accounts`: the home's account work on this machine
//! (roamgate_accounts::machine). The request is JSON on stdin, the reply
//! JSON on stdout; it holds sign-ins, so it never reaches a log or an
//! argument.
//!
//! On macOS the login Keychain is unlocked only in the user's GUI session,
//! and an ssh login (the home's command master, the node link) is another
//! security session where it stays locked: the work then runs as a
//! one-shot launchd job in `gui/<uid>` (`--in`/`--out` name its request
//! and reply, files only the user reads in a directory of their own,
//! removed after), as `roamgate setup node`'s Claude probe does.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use roamgate_accounts::machine::{Machine, Reply, Request};

/// Set in the launchd job: the work runs here, not in another job.
const IN_GUI_JOB: &str = "ROAMGATE_ACCOUNTS_GUI_JOB";

/// How long the job may take (each `security` call has 10 s).
const JOB_WAIT: Duration = Duration::from_secs(90);

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn value_of<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|at| args.get(at + 1))
        .map(String::as_str)
}

/// Runs the account work; returns the exit code.
pub fn run(args: &[String]) -> u8 {
    let (input, output) = (value_of(args, "--in"), value_of(args, "--out"));
    let request = match input {
        Some(path) => std::fs::read(path),
        None => {
            let mut bytes = Vec::new();
            std::io::stdin().read_to_end(&mut bytes).map(|_| bytes)
        }
    };
    let request: Request = match request
        .map_err(|error| error.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
    {
        Ok(request) => request,
        Err(error) => {
            eprintln!("roamgate node accounts: the request does not read: {error}");
            return 2;
        }
    };
    let reply = if gui_job_needed() {
        match in_gui_job(&request) {
            Ok(reply) => reply,
            Err(error) => {
                eprintln!("roamgate node accounts: {error}");
                return 1;
            }
        }
    } else {
        let Some(machine) = Machine::of_process(request.now_ms.unwrap_or_else(now_ms)) else {
            eprintln!("roamgate node accounts: no HOME");
            return 1;
        };
        machine.handle(&request)
    };
    let Ok(text) = serde_json::to_vec(&reply) else {
        return 1;
    };
    match output {
        Some(path) => {
            // Written whole, then renamed: the waiting side reads it once.
            let staged = format!("{path}.part");
            if write_private(Path::new(&staged), &text).is_err()
                || std::fs::rename(&staged, path).is_err()
            {
                return 1;
            }
        }
        None => {
            let mut stdout = std::io::stdout();
            if stdout.write_all(&text).is_err() || stdout.flush().is_err() {
                return 1;
            }
        }
    }
    0
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)?;
    roamgate_base::private::set_mode(path, 0o600)
}

/// macOS, outside the launchd job, with a GUI session to run it in.
fn gui_job_needed() -> bool {
    if !cfg!(target_os = "macos") || std::env::var_os(IN_GUI_JOB).is_some() {
        return false;
    }
    gui_domain().is_some()
}

/// `gui/<uid>`, when the user has a GUI session.
fn gui_domain() -> Option<String> {
    let uid = roamgate_base::process::uid()?;
    let domain = format!("gui/{uid}");
    std::process::Command::new("launchctl")
        .args(["print", &domain])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()
        .filter(|status| status.success())
        .map(|_| domain)
}

/// A plist string.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The work as a one-shot launchd job in the user's GUI session.
fn in_gui_job(request: &Request) -> Result<Reply, String> {
    let domain = gui_domain().ok_or("no GUI session to reach the Keychain in")?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let base = std::env::var_os("TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let job = base.join(format!("roamgate-accounts.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&job);
    roamgate_base::private::create_private_dir(&job).map_err(|error| error.to_string())?;
    let done = (|| {
        let input = job.join("request.json");
        let output = job.join("reply.json");
        write_private(
            &input,
            &serde_json::to_vec(request).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let label = format!("dev.roamgate.accounts.{}", std::process::id());
        let mut env = String::new();
        for name in ["HOME", "USER", "LOGNAME", "ROAMGATE_SECURITY_PROGRAM"] {
            if let Ok(value) = std::env::var(name) {
                env.push_str(&format!(
                    "<key>{}</key><string>{}</string>",
                    escape(name),
                    escape(&value)
                ));
            }
        }
        env.push_str(&format!("<key>{IN_GUI_JOB}</key><string>1</string>"));
        let arguments = [
            exe.to_string_lossy().into_owned(),
            "node".into(),
            "accounts".into(),
            "--in".into(),
            input.to_string_lossy().into_owned(),
            "--out".into(),
            output.to_string_lossy().into_owned(),
        ]
        .iter()
        .map(|arg| format!("<string>{}</string>", escape(arg)))
        .collect::<String>();
        let plist = job.join(format!("{label}.plist"));
        write_private(
            &plist,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>{arguments}</array>
<key>EnvironmentVariables</key><dict>{env}</dict>
<key>StandardErrorPath</key><string>{}</string>
<key>RunAtLoad</key><true/>
</dict></plist>
"#,
                escape(&job.join("stderr").to_string_lossy())
            )
            .as_bytes(),
        )
        .map_err(|error| error.to_string())?;
        let booted = std::process::Command::new("launchctl")
            .args(["bootstrap", &domain])
            .arg(&plist)
            .status()
            .map_err(|error| error.to_string())?;
        if !booted.success() {
            return Err(format!("launchctl bootstrap {domain} of the job failed"));
        }
        let until = Instant::now() + JOB_WAIT;
        while !output.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = std::process::Command::new("launchctl")
            .args(["bootout", &format!("{domain}/{label}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let bytes = std::fs::read(&output).map_err(|_| {
            let said = std::fs::read_to_string(job.join("stderr")).unwrap_or_default();
            format!(
                "the launchd job did not answer within {} s{}",
                JOB_WAIT.as_secs(),
                said.lines()
                    .last()
                    .map(|line| format!(": {line}"))
                    .unwrap_or_default()
            )
        })?;
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())
    })();
    let _ = std::fs::remove_dir_all(&job);
    done
}
