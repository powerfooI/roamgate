//! `roamgate phone ...`: phone jobs from a shell (docs/ARCHITECTURE.md,
//! Phone jobs), the agent socket's `phone_devices`, `phone_run` and
//! `phone_job`, as the agents' phone tools send them.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::review::{Env, Socket, Transport, socket_path};
use crate::{process, py};

/// The command's help (contract/cli/help/phone.txt).
pub const HELP: &str = include_str!("../../../contract/cli/help/phone.txt");

const EXIT_DONE: i32 = 0;
const EXIT_FAILED: i32 = 1;
const EXIT_USAGE: i32 = 2;
/// EX_TEMPFAIL: the job waits for the phone.
const EXIT_PENDING: i32 = 75;

/// What a run printed and its code.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: EXIT_USAGE,
        stdout: String::new(),
        stderr: format!("roamgate phone: {message}\nRun `roamgate phone --help` for usage.\n"),
    }
}

fn failed(message: &str) -> Outcome {
    Outcome {
        code: EXIT_FAILED,
        stdout: String::new(),
        stderr: format!("roamgate phone: {message}\n"),
    }
}

/// The parsed arguments: words, and options with their values.
#[derive(Default)]
pub(crate) struct Args {
    pub(crate) words: Vec<String>,
    pub(crate) options: Map<String, Value>,
    pub(crate) json: bool,
}

/// The words and `--name value` (or `--name=value`) options of a command
/// line, `--json` apart; `roamgate notify` reads its own the same way.
pub(crate) fn parse(args: &[String], allowed: &[&str]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--json" {
            out.json = true;
            continue;
        }
        if let Some(name) = arg.strip_prefix("--") {
            let (name, inline) = match name.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (name, None),
            };
            if !allowed.contains(&name) {
                return Err(format!("unknown option --{name}"));
            }
            let value = match inline {
                Some(value) => value,
                None => rest
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("--{name} needs a value"))?,
            };
            out.options.insert(name.to_owned(), json!(value));
            continue;
        }
        out.words.push(arg.clone());
    }
    Ok(out)
}

/// `roamgate phone ARGS` as the process: prints, and gives the code.
pub fn main(args: &[String]) -> i32 {
    let outcome = run(args, &Env::process(), &Socket);
    process::print(&outcome.stdout, &outcome.stderr);
    outcome.code
}

/// `roamgate phone ARGS` against `transport`.
pub fn run(args: &[String], env: &Env, transport: &dyn Transport) -> Outcome {
    let Some(action) = args.first().map(String::as_str) else {
        return usage("say what to do: devices, install, launch, screenshot, logs or job");
    };
    if matches!(action, "-h" | "--help" | "help") {
        return Outcome {
            code: 0,
            stdout: HELP.to_owned(),
            stderr: String::new(),
        };
    }
    let (allowed, words): (&[&str], usize) = match action {
        "devices" => (&[], 0),
        "install" => (&["notes", "commit", "repo", "device", "wait"], 1),
        "launch" => (&["activity", "device", "wait"], 1),
        "screenshot" => (&["out", "device", "wait"], 0),
        "logs" => (&["since", "out", "device", "wait"], 1),
        "job" => (&["wait"], 1),
        other => return usage(&format!("unknown action {other}")),
    };
    let parsed = match parse(&args[1..], allowed) {
        Ok(parsed) => parsed,
        Err(message) => return usage(&message),
    };
    if parsed.words.len() != words {
        return usage(&format!(
            "{action} takes {}",
            match action {
                "install" => "the APK's path",
                "launch" | "logs" => "the app's package",
                "job" => "the job's id",
                _ => "no argument",
            }
        ));
    }
    let mut options = parsed.options.clone();
    let out = options
        .remove("out")
        .and_then(|out| out.as_str().map(str::to_owned));
    let mut body = Map::new();
    let var = |name: &str| (env.vars)(name).unwrap_or_default();
    body.insert("pane".into(), json!(var("HERDR_PANE_ID")));
    body.insert("workspace".into(), json!(var("HERDR_WORKSPACE_ID")));
    body.insert("herdr_socket".into(), json!(var("HERDR_SOCKET_PATH")));
    body.insert("cwd".into(), json!(env.cwd));
    let agent = (env.vars)("ROAMGATE_REVIEW_AGENT")
        .filter(|agent| !agent.is_empty())
        .unwrap_or_else(|| "roamgate phone".into());
    body.insert("agent".into(), json!(agent));
    let command = match action {
        "devices" => "phone_devices",
        "job" => {
            body.insert("job".into(), json!(parsed.words[0]));
            "phone_job"
        }
        kind => {
            body.insert("kind".into(), json!(kind));
            match kind {
                "install" => {
                    let path = py::realpath(&py::expanduser(&parsed.words[0]));
                    body.insert("apk_path".into(), json!(path));
                }
                "launch" | "logs" => {
                    body.insert("package".into(), json!(parsed.words[0]));
                }
                _ => {}
            }
            "phone_run"
        }
    };
    let wait = options
        .get("wait")
        .and_then(Value::as_str)
        .map(|wait| wait.trim().parse::<u64>());
    let wait = match wait {
        Some(Ok(wait)) => Some(wait),
        Some(Err(_)) => return usage("--wait is seconds"),
        None => None,
    };
    body.extend(options);
    let socket = socket_path(env);
    if !transport.exists(&socket) {
        return failed(&format!(
            "Roamgate is not running here (no socket at {socket})"
        ));
    }
    let timeout = Duration::from_secs(wait.unwrap_or(100).min(100) + 30);
    let response = match transport.post(&socket, command, &py::dumps(&Value::Object(body)), timeout)
    {
        Ok(response) => response,
        Err(error) => return failed(&format!("cannot reach Roamgate: {error}")),
    };
    let answer: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    if response.status != 200 {
        let message = answer["error"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("HTTP {}", response.status));
        return failed(&message);
    }
    if parsed.json {
        return Outcome {
            code: code_of(&answer),
            stdout: format!("{}\n", py::dumps(&answer)),
            stderr: String::new(),
        };
    }
    if command == "phone_devices" {
        return Outcome {
            code: EXIT_DONE,
            stdout: devices_text(&answer),
            stderr: String::new(),
        };
    }
    let job = &answer["job"];
    let mut stdout = format!("{}\n", answer["message"].as_str().unwrap_or("").trim_end());
    let id = job["id"].as_str().unwrap_or("");
    stdout.push_str(&format!(
        "job {id}: {}\n",
        job["status"].as_str().unwrap_or("?")
    ));
    if let Some(notes) = job["notes"].as_str() {
        stdout.push_str("notes:\n");
        for line in notes.lines() {
            stdout.push_str(&format!("  {line}\n"));
        }
    }
    if let Some(file) = job["file"].as_str() {
        match &out {
            Some(out) => {
                if let Err(error) = std::fs::copy(file, out) {
                    return failed(&format!("cannot write {out}: {error}"));
                }
                stdout.push_str(&format!("file: {out}\n"));
            }
            None => stdout.push_str(&format!("file: {file}\n")),
        }
    }
    if let Some(text) = job["text"].as_str()
        && out.is_none()
    {
        stdout.push_str(text);
        if !text.ends_with('\n') {
            stdout.push('\n');
        }
    }
    Outcome {
        code: code_of(&answer),
        stdout,
        stderr: String::new(),
    }
}

fn code_of(answer: &Value) -> i32 {
    match answer["job"]["status"].as_str() {
        None | Some("done") => EXIT_DONE,
        Some("queued" | "sent" | "running") => EXIT_PENDING,
        Some(_) => EXIT_FAILED,
    }
}

fn devices_text(answer: &Value) -> String {
    let devices = answer["devices"].as_array().cloned().unwrap_or_default();
    if devices.is_empty() {
        return "No phone has connected: install the Roamgate app on the phone and sign in.\n"
            .into();
    }
    let mut out = String::new();
    for device in devices {
        out.push_str(&format!(
            "{}  {}  {}{}{}\n",
            device["id"].as_str().unwrap_or(""),
            device["name"].as_str().unwrap_or(""),
            if device["online"] == true {
                "connected"
            } else {
                "away"
            },
            if device["jobs"] == true {
                ""
            } else {
                ", agent jobs off"
            },
            match device["pending"].as_u64() {
                Some(0) | None => String::new(),
                Some(n) => format!(", {n} waiting"),
            },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Response, Unreachable};
    use std::cell::RefCell;

    struct Fake {
        answer: (u16, Value),
        sent: RefCell<Vec<(String, Value)>>,
    }

    impl Transport for Fake {
        fn exists(&self, _socket: &str) -> bool {
            true
        }
        fn post(
            &self,
            _socket: &str,
            command: &str,
            body: &str,
            _timeout: Duration,
        ) -> Result<Response, Unreachable> {
            self.sent
                .borrow_mut()
                .push((command.into(), serde_json::from_str(body).unwrap()));
            Ok(Response {
                status: self.answer.0,
                body: self.answer.1.to_string().into_bytes(),
            })
        }
    }

    fn env() -> Env {
        Env {
            vars: Box::new(|name| (name == "HERDR_PANE_ID").then(|| "p1".to_owned())),
            cwd: "/work".into(),
        }
    }

    fn words(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn a_launch_asks_the_socket_and_prints_the_answer() {
        let fake = Fake {
            answer: (
                200,
                json!({"job": {"id": "0123456789abcdef", "status": "done"}, "message": "Launched net.x.app on Pixel."}),
            ),
            sent: RefCell::default(),
        };
        let outcome = run(
            &words(&["launch", "net.x.app", "--activity", ".Main", "--wait=10"]),
            &env(),
            &fake,
        );
        assert_eq!(outcome.code, 0);
        assert_eq!(
            outcome.stdout,
            "Launched net.x.app on Pixel.\njob 0123456789abcdef: done\n"
        );
        let sent = fake.sent.borrow();
        assert_eq!(sent[0].0, "phone_run");
        assert_eq!(sent[0].1["kind"], "launch");
        assert_eq!(sent[0].1["package"], "net.x.app");
        assert_eq!(sent[0].1["activity"], ".Main");
        assert_eq!(sent[0].1["wait"], "10");
        assert_eq!(sent[0].1["pane"], "p1");
        assert_eq!(sent[0].1["agent"], "roamgate phone");
    }

    #[test]
    fn an_install_sends_its_notes_and_prints_them() {
        let fake = Fake {
            answer: (
                200,
                json!({"job": {"id": "0123456789abcdef", "status": "done", "notes": "Faster start\nNew settings"}, "message": "Installed net.x.app 1.0 (versionCode 1) on Pixel."}),
            ),
            sent: RefCell::default(),
        };
        let outcome = run(
            &words(&[
                "install",
                "/work/app.apk",
                "--notes",
                "Faster start\nNew settings",
                "--commit=783fbfc",
                "--repo",
                "/work",
            ]),
            &env(),
            &fake,
        );
        assert_eq!(outcome.code, 0);
        assert_eq!(
            outcome.stdout,
            "Installed net.x.app 1.0 (versionCode 1) on Pixel.\njob 0123456789abcdef: done\nnotes:\n  Faster start\n  New settings\n"
        );
        let sent = fake.sent.borrow();
        assert_eq!(sent[0].1["notes"], "Faster start\nNew settings");
        assert_eq!(sent[0].1["commit"], "783fbfc");
        assert_eq!(sent[0].1["repo"], "/work");
    }

    #[test]
    fn a_queued_job_exits_75_and_a_refusal_1() {
        let queued = Fake {
            answer: (
                200,
                json!({"job": {"id": "0123456789abcdef", "status": "queued"}, "message": "Pixel is away."}),
            ),
            sent: RefCell::default(),
        };
        assert_eq!(
            run(&words(&["screenshot"]), &env(), &queued).code,
            EXIT_PENDING
        );
        let refused = Fake {
            answer: (409, json!({"error": "no phone allows agent jobs"})),
            sent: RefCell::default(),
        };
        let outcome = run(&words(&["job", "0123abcd"]), &env(), &refused);
        assert_eq!(outcome.code, 1);
        assert_eq!(
            outcome.stderr,
            "roamgate phone: no phone allows agent jobs\n"
        );
    }

    #[test]
    fn usage_errors_exit_2() {
        let fake = Fake {
            answer: (200, json!({})),
            sent: RefCell::default(),
        };
        assert_eq!(run(&words(&[]), &env(), &fake).code, 2);
        assert_eq!(run(&words(&["install"]), &env(), &fake).code, 2);
        assert_eq!(
            run(&words(&["launch", "x", "--out", "y"]), &env(), &fake).code,
            2
        );
        assert_eq!(
            run(&words(&["job", "x", "--wait", "soon"]), &env(), &fake).code,
            2
        );
        assert_eq!(run(&words(&["--help"]), &env(), &fake).stdout, HELP);
        assert!(fake.sent.borrow().is_empty());
    }

    #[test]
    fn devices_are_listed_one_a_line() {
        let text = devices_text(&json!({"devices": [
            {"id": "pixel-8-0123", "name": "Pixel 8", "online": true, "jobs": true, "pending": 0},
            {"id": "tab-0000-1111", "name": "Tab", "online": false, "jobs": false, "pending": 2},
        ]}));
        assert_eq!(
            text,
            "pixel-8-0123  Pixel 8  connected\ntab-0000-1111  Tab  away, agent jobs off, 2 waiting\n"
        );
    }
}
