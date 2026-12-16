//! `roamgate-review agy-hook stop`: the Stop hook of Roamgate's AGY plugin.
//! AGY runs it when its execution loop ends, with the conversation on
//! stdin; it asks Roamgate (`stop_check`, as the Claude mod does at the end
//! of a turn) what was delivered to this session and left unanswered, and
//! answers `continue` with the reminder so the agent goes on. Anything
//! else, and every failure, answers `{}`: AGY stops as it would.

use std::io::Read;
use std::time::Duration;

use serde_json::{Value, json};

use crate::mcp;
use crate::mod_tools;
use crate::review::{Env, Socket, Transport, socket_path};

const TIMEOUT: Duration = Duration::from_secs(8);

/// How the AGY session calls Roamgate's tools in what Roamgate tells it:
/// the names delivered prompts use (the plugin's rules say they are its
/// MCP server's).
pub fn tool_name(name: &str) -> String {
    format!("{}{name}", mod_tools::CLAUDE_TOOL_PREFIX)
}

/// The rules the plugin and the MCP server give AGY: the mod's, and how
/// its tool names map to AGY's.
pub fn rules() -> String {
    format!(
        "{}\n- In these prompts, `{}<name>` is the `<name>` tool of the `{}` MCP server.\n",
        mod_tools::rules_section(&tool_name),
        mod_tools::CLAUDE_TOOL_PREFIX,
        mcp::SERVER_NAME
    )
}

/// The Stop hook's answer to AGY's payload.
pub fn stop(env: &Env, transport: &dyn Transport, payload: &Value) -> Value {
    let skip = json!({});
    let mut identity = mcp::identity(env);
    if identity.pane.is_empty() {
        return skip;
    }
    // A Stop hook that asked to go on is not asked again until the user's
    // next message: no loop.
    if payload.get("continuationActive").and_then(Value::as_bool) == Some(true) {
        return skip;
    }
    let reason = payload
        .get("terminationReason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !reason.is_empty() && reason != "NO_TOOL_CALL" {
        return skip;
    }
    if let Some(conversation) = payload
        .get("conversationId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        && identity.claude_session.is_empty()
    {
        identity.claude_session = conversation.to_owned();
    }
    if let Some(cwd) = payload
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|cwd| !cwd.is_empty())
    {
        identity.cwd = cwd.to_owned();
    }
    let socket = socket_path(env);
    if !transport.exists(&socket) {
        return skip;
    }
    let mut body = mod_tools::identity_body(&identity);
    body.insert("ended_ms_ago".into(), json!("0"));
    let text = serde_json::to_string(&Value::Object(body)).unwrap_or_default();
    let Ok(response) = transport.post(&socket, "stop_check", &text, TIMEOUT) else {
        return skip;
    };
    if response.status >= 400 {
        return skip;
    }
    let answer: Value = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    match mod_tools::stop_check_text(&answer, &tool_name) {
        Some(reminder) => json!({"decision": "continue", "reason": reminder}),
        None => skip,
    }
}

/// `roamgate-review agy-hook <event>`: prints the hook's answer.
pub fn main(args: &[String]) -> i32 {
    let env = Env::process();
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let payload: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let answer = match args.first().map(String::as_str) {
        Some("stop") => stop(&env, &Socket, &payload),
        _ => json!({}),
    };
    println!("{answer}");
    0
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::http::{Response, Unreachable};

    struct Fake {
        reply: String,
        sent: RefCell<Vec<Value>>,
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
            assert_eq!(command, "stop_check");
            self.sent
                .borrow_mut()
                .push(serde_json::from_str(body).unwrap());
            Ok(Response {
                status: 200,
                body: self.reply.as_bytes().to_vec(),
            })
        }
    }

    fn env(pane: &str) -> Env {
        let pane = pane.to_owned();
        Env {
            vars: Box::new(move |name| (name == "HERDR_PANE_ID").then(|| pane.clone())),
            cwd: "/x".into(),
        }
    }

    fn fake(reply: &str) -> Fake {
        Fake {
            reply: reply.into(),
            sent: RefCell::new(Vec::new()),
        }
    }

    #[test]
    fn an_unanswered_thread_keeps_the_agent_going() {
        let fake = fake(r#"{"threads":[{"id":"abcd1234","title":"Header"}],"triage":[]}"#);
        let payload = json!({"conversationId": "conv-1", "terminationReason": "NO_TOOL_CALL",
                             "continuationActive": false, "cwd": "/repo"});
        let answer = stop(&env("p1"), &fake, &payload);
        assert_eq!(answer["decision"], "continue");
        assert_eq!(
            answer["reason"],
            "Not answered yet: [abcd1234] in \"Header\": mcp__roamgate__review_reply comment_id=abcd1234.\nDo it now; one that waits on purpose: say so in it with mcp__roamgate__review_working."
        );
        let sent = fake.sent.borrow();
        assert_eq!(sent[0]["pane"], "p1");
        assert_eq!(sent[0]["claude_session"], "conv-1");
        assert_eq!(sent[0]["cwd"], "/repo");
        assert_eq!(sent[0]["via"], "agy-mcp");
    }

    #[test]
    fn nothing_waits_or_nothing_to_ask_lets_it_stop() {
        let quiet = fake(r#"{"threads":[],"triage":[]}"#);
        assert_eq!(stop(&env("p1"), &quiet, &json!({})), json!({}));
        let busy = fake(r#"{"threads":[{"id":"abcd1234"}]}"#);
        for payload in [
            json!({"continuationActive": true}),
            json!({"terminationReason": "USER_CANCELED"}),
        ] {
            assert_eq!(stop(&env("p1"), &busy, &payload), json!({}));
        }
        assert_eq!(stop(&env(""), &busy, &json!({})), json!({}));
        assert!(busy.sent.borrow().is_empty());
    }

    #[test]
    fn the_rules_map_the_delivered_names_to_the_server_s_tools() {
        let rules = rules();
        assert!(rules.starts_with("# Roamgate\n"));
        assert!(rules.contains("mcp__roamgate__review_reply"));
        assert!(rules.ends_with(
            "`mcp__roamgate__<name>` is the `<name>` tool of the `roamgate` MCP server.\n"
        ));
    }
}
