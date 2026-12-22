//! `roamgate notify --title T [--body B] [--url URL] [--tag TAG]`: a script
//! on the machine tells the user something (docs/ARCHITECTURE.md, Script
//! notifications), through the agent socket's `script_notify`, as the
//! phone jobs reach it.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::phone::{Outcome, parse};
use crate::review::{Env, Socket, Transport, socket_path};
use crate::{process, py};

/// The command's help (contract/cli/help/notify.txt).
pub const HELP: &str = include_str!("../../../contract/cli/help/notify.txt");

const EXIT_FAILED: i32 = 1;
const EXIT_USAGE: i32 = 2;

fn usage(message: &str) -> Outcome {
    Outcome {
        code: EXIT_USAGE,
        stdout: String::new(),
        stderr: format!("roamgate notify: {message}\nRun `roamgate notify --help` for usage.\n"),
    }
}

fn failed(message: &str) -> Outcome {
    Outcome {
        code: EXIT_FAILED,
        stdout: String::new(),
        stderr: format!("roamgate notify: {message}\n"),
    }
}

/// `roamgate notify ARGS` as the process: prints, and gives the code.
pub fn main(args: &[String]) -> i32 {
    let outcome = run(args, &Env::process(), &Socket);
    process::print(&outcome.stdout, &outcome.stderr);
    outcome.code
}

/// `roamgate notify ARGS` against `transport`.
pub fn run(args: &[String], env: &Env, transport: &dyn Transport) -> Outcome {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help" | "help"))
    {
        return Outcome {
            code: 0,
            stdout: HELP.to_owned(),
            stderr: String::new(),
        };
    }
    let parsed = match parse(args, &["title", "body", "url", "tag"]) {
        Ok(parsed) => parsed,
        Err(message) => return usage(&message),
    };
    if let Some(word) = parsed.words.first() {
        return usage(&format!("unexpected argument {word}"));
    }
    let has_title = parsed
        .options
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(|title| !title.trim().is_empty());
    if !has_title {
        return usage("--title is required");
    }
    let body: Map<String, Value> = parsed.options;
    let socket = socket_path(env);
    if !transport.exists(&socket) {
        return failed(&format!(
            "Roamgate is not running here (no socket at {socket})"
        ));
    }
    let response = match transport.post(
        &socket,
        "script_notify",
        &py::dumps(&Value::Object(body)),
        Duration::from_secs(30),
    ) {
        Ok(response) => response,
        Err(error) => return failed(&format!("Roamgate is not running here: {error}")),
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
            code: 0,
            stdout: format!("{}\n", py::dumps(&answer)),
            stderr: String::new(),
        };
    }
    if answer["dropped"] == json!("rate") {
        // Not the script's fault: it carries on, the user is not flooded.
        return Outcome {
            code: 0,
            stdout: String::new(),
            stderr: "roamgate notify: dropped, over 20 notifications in the last hour\n".into(),
        };
    }
    Outcome::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Response, Unreachable};
    use std::cell::RefCell;

    struct Fake {
        running: bool,
        answer: (u16, Value),
        sent: RefCell<Vec<(String, Value)>>,
    }

    impl Fake {
        fn answering(status: u16, answer: Value) -> Self {
            Self {
                running: true,
                answer: (status, answer),
                sent: RefCell::default(),
            }
        }
    }

    impl Transport for Fake {
        fn exists(&self, _socket: &str) -> bool {
            self.running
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
            vars: Box::new(|name| {
                (name == "ROAMGATE_REVIEW_SOCKET").then(|| "/run/rg.sock".into())
            }),
            cwd: "/work".into(),
        }
    }

    fn words(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn a_note_goes_to_the_socket_and_prints_nothing() {
        let fake = Fake::answering(200, json!({"notified": true}));
        let outcome = run(
            &words(&[
                "--title",
                "Shared",
                "--body",
                "2 comments",
                "--url=https://x.example/r",
                "--tag",
                "share",
            ]),
            &env(),
            &fake,
        );
        assert_eq!(outcome, Outcome::default());
        assert_eq!(
            fake.sent.borrow().as_slice(),
            &[(
                "script_notify".to_owned(),
                json!({"title": "Shared", "body": "2 comments",
                       "url": "https://x.example/r", "tag": "share"})
            )]
        );
    }

    #[test]
    fn not_running_or_refused_exits_1_and_usage_2() {
        let mut fake = Fake::answering(200, json!({}));
        fake.running = false;
        let outcome = run(&words(&["--title", "t"]), &env(), &fake);
        assert_eq!(outcome.code, 1);
        assert!(outcome.stderr.contains("Roamgate is not running here"));
        let fake = Fake::answering(400, json!({"error": "url is an https:// link"}));
        let outcome = run(&words(&["--title", "t", "--url", "ftp://x"]), &env(), &fake);
        assert_eq!(
            (outcome.code, outcome.stderr.as_str()),
            (1, "roamgate notify: url is an https:// link\n")
        );
        for args in [
            &[][..],
            &["--title", " "],
            &["--title", "t", "extra"],
            &["--when", "1"],
        ] {
            assert_eq!(run(&words(args), &env(), &fake).code, 2, "{args:?}");
        }
    }

    #[test]
    fn a_dropped_note_still_exits_0() {
        let fake = Fake::answering(200, json!({"notified": false, "dropped": "rate"}));
        let outcome = run(&words(&["--title", "t"]), &env(), &fake);
        assert_eq!(outcome.code, 0);
        assert!(outcome.stderr.contains("dropped"));
    }
}
