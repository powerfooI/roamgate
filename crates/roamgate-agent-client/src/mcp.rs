//! `roamgate-review mcp [--agent <agent>]`: Roamgate's tools of an agent
//! session (the Claude mod's, [`crate::mod_tools`]) as a stdio MCP server,
//! for the agents that take MCP servers rather than a mod
//! ([`roamgate_base::assets::MCP_CLIENTS`]): AGY (the default), given it in
//! ACP's `session/new` by Roamgate or by Roamgate's AGY plugin, and maki,
//! through Roamgate's maki integration. Newline-delimited JSON-RPC 2.0
//! on stdin and stdout; each tool call is one request to the agent socket,
//! with the pane the server runs in (its environment) as the mod sends it.
//!
//! While it runs it tells Roamgate the pane's session has the tools
//! (`mod_tools`, now and then, and `gone` when its input closes), so the
//! prompts Roamgate delivers there name the tools.

use std::io::{BufRead, Write};
use std::time::Duration;

use roamgate_base::assets::{MCP_CLIENTS, McpClient, mcp_client};
use serde_json::{Map, Value, json};

use crate::mod_tools::{self, Identity, InputError};
use crate::review::{Env, Socket, Transport, socket_path};

/// The server's name, as the agent lists it.
pub const SERVER_NAME: &str = "roamgate";
/// The protocol version answered to a client that names none.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// How often Roamgate is told the tools are here (the mod's
/// `TOOLS_HELLO_MS`).
pub const HELLO_EVERY: Duration = Duration::from_secs(4 * 60);
/// Set by the AGY plugin and the maki integration, which carry the rules:
/// delivered prompts may be short.
pub const RULES_ENV: &str = "ROAMGATE_MCP_RULES";
/// The agent session the server runs for (conversation mode sets it).
pub const SESSION_ENV: &str = "ROAMGATE_AGENT_SESSION";
/// [`SESSION_ENV`]'s older name, which AGY processes started by an older
/// Roamgate still carry.
pub const AGY_SESSION_ENV: &str = "ROAMGATE_AGY_SESSION";

/// The MCP client agent `--agent` names (AGY without it); None for an
/// agent that is not one.
pub fn client_of(args: &[String]) -> Option<&'static McpClient> {
    let mut agent = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--agent" {
            agent = args.get(index + 1).map(String::as_str);
            index += 1;
        } else if let Some(value) = arg.strip_prefix("--agent=") {
            agent = Some(value);
        }
        index += 1;
    }
    match agent {
        None => Some(&MCP_CLIENTS[0]),
        Some(agent) => mcp_client(agent.trim()),
    }
}

const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

fn var(env: &Env, name: &str) -> String {
    (env.vars)(name).unwrap_or_default()
}

fn var_or(env: &Env, name: &str) -> Option<String> {
    (env.vars)(name).filter(|value| !value.is_empty())
}

/// Who asks: the pane the server runs in, as the mod says it.
pub fn identity(env: &Env, client: &McpClient) -> Identity {
    Identity {
        pane: var_or(env, "HERDR_PANE_ID").unwrap_or_else(|| var(env, "ROAMGATE_PANE_ID")),
        workspace: var(env, "HERDR_WORKSPACE_ID"),
        herdr_socket: var_or(env, "HERDR_SOCKET_PATH")
            .unwrap_or_else(|| var(env, "ROAMGATE_HERDR_SOCKET_PATH")),
        cwd: env.cwd.clone(),
        claude_session: var_or(env, SESSION_ENV).unwrap_or_else(|| var(env, AGY_SESSION_ENV)),
        via: client.via.to_owned(),
        agent: var_or(env, "ROAMGATE_REVIEW_AGENT").map(|agent| agent.trim().to_owned()),
    }
}

/// One request to the agent socket: its JSON answer, or why it failed.
fn request(
    env: &Env,
    transport: &dyn Transport,
    command: &str,
    body: &Map<String, Value>,
    timeout: Duration,
) -> Result<Value, String> {
    let socket = socket_path(env);
    if !transport.exists(&socket) {
        return Err(format!(
            "Roamgate is not running here (no review socket at {socket}). Tell the user; try again once it runs."
        ));
    }
    let text = serde_json::to_string(&Value::Object(body.clone())).unwrap_or_default();
    let response = transport
        .post(&socket, command, &text, timeout)
        .map_err(|error| format!("Roamgate: {error}"))?;
    let parsed: Value = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    if response.status >= 400 {
        let error = match parsed.get("error") {
            Some(Value::String(text)) => text.clone(),
            Some(other) if !other.is_null() => other.to_string(),
            _ => format!("HTTP {}", response.status),
        };
        return Err(format!("Roamgate: {error}"));
    }
    Ok(parsed)
}

/// Tells Roamgate this pane's session has the tools (or no longer:
/// `gone`). Nothing outside a pane; failures are ignored.
pub fn hello(env: &Env, transport: &dyn Transport, agent: &McpClient, client: &str, gone: bool) {
    let identity = identity(env, agent);
    if identity.pane.is_empty() {
        return;
    }
    let mut body = mod_tools::identity_body(&identity);
    body.insert("session".into(), json!(identity.claude_session));
    body.insert("client".into(), json!(client));
    body.insert("tools".into(), json!(mod_tools::tools().len()));
    body.insert("work".into(), json!("1"));
    if var(env, RULES_ENV) == "1" {
        body.insert("rules".into(), json!("1"));
    }
    if gone {
        body.insert("gone".into(), json!("1"));
    }
    let _ = request(env, transport, "mod_tools", &body, HELLO_TIMEOUT);
}

fn text_result(text: String, is_error: bool) -> Value {
    let mut result = json!({"content": [{"type": "text", "text": text}]});
    if is_error {
        result["isError"] = json!(true);
    }
    result
}

/// A tool call's result: the server's JSON as text, or the reason it
/// failed as an error result.
pub fn call_tool(
    env: &Env,
    transport: &dyn Transport,
    agent: &McpClient,
    name: &str,
    arguments: &Value,
) -> Value {
    let Some(tool) = mod_tools::tool(name) else {
        return text_result(format!("Unknown tool: {name}"), true);
    };
    let arguments = if arguments.is_null() {
        json!({})
    } else {
        arguments.clone()
    };
    let (command, body) = match mod_tools::tool_request(&tool, &arguments, &identity(env, agent)) {
        Ok(call) => call,
        Err(InputError(error)) => return text_result(format!("{name}: {error}"), true),
    };
    match request(env, transport, &command, &body, TOOL_TIMEOUT) {
        Ok(answer) => text_result(mod_tools::tool_result_text(&answer), false),
        Err(error) => text_result(error, true),
    }
}

/// How `agent` calls the tool `name` of Roamgate's server.
pub fn tool_name(agent: &McpClient, name: &str) -> String {
    format!("{}{name}", agent.tool_prefix)
}

/// The rules the server, the AGY plugin and the maki integration give
/// their agent: the mod's, and how the tool names delivered prompts use
/// (Claude's) map to the agent's own.
pub fn rules(agent: &McpClient) -> String {
    let prefix = crate::mod_tools::CLAUDE_TOOL_PREFIX;
    let mapping = if agent.tool_prefix == prefix {
        format!("`{prefix}<name>` is the `<name>` tool of the `{SERVER_NAME}` MCP server.")
    } else {
        format!(
            "`{prefix}<name>` is the `<name>` tool of the `{SERVER_NAME}` MCP server, which you call as `{}<name>`.",
            agent.tool_prefix
        )
    };
    format!(
        "{}\n- In these prompts, {mapping}\n",
        mod_tools::rules_section(&|name: &str| tool_name(agent, name))
    )
}

/// The answer to one JSON-RPC line; None for a notification.
pub fn handle(
    env: &Env,
    transport: &dyn Transport,
    agent: &McpClient,
    line: &str,
) -> Option<Value> {
    let message: Value = match serde_json::from_str(line) {
        Ok(message) => message,
        Err(error) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": format!("Parse error: {error}")},
            }));
        }
    };
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
            "instructions": rules(agent),
        }),
        "ping" => json!({}),
        "tools/list" => json!({
            "tools": mod_tools::tools()
                .into_iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                }))
                .collect::<Vec<_>>(),
        }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
            call_tool(env, transport, agent, name, &arguments)
        }
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("Method not found: {method}")},
            }));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Serves `input` until it closes, answering on `output`.
pub fn serve(
    env: &Env,
    transport: &dyn Transport,
    agent: &McpClient,
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = handle(env, transport, agent, &line) {
            let text = serde_json::to_string(&answer).unwrap_or_default();
            writeln!(output, "{text}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// `roamgate-review mcp [--agent <agent>]`: serves stdio until it closes.
pub fn main(args: &[String]) -> i32 {
    let Some(agent) = client_of(args) else {
        let known: Vec<&str> = MCP_CLIENTS.iter().map(|client| client.agent).collect();
        eprintln!(
            "roamgate-review mcp: --agent is one of {}",
            known.join(", ")
        );
        return 2;
    };
    let env = Env::process();
    let client = uuid::Uuid::new_v4().to_string();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let hello_client = client.clone();
    let hellos = std::thread::spawn(move || {
        let env = Env::process();
        loop {
            hello(&env, &Socket, agent, &hello_client, false);
            match stopped.recv_timeout(HELLO_EVERY) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                _ => break,
            }
        }
    });
    let served = serve(
        &env,
        &Socket,
        agent,
        std::io::stdin().lock(),
        std::io::stdout().lock(),
    );
    let _ = stop.send(());
    let _ = hellos.join();
    hello(&env, &Socket, agent, &client, true);
    if let Err(error) = served {
        eprintln!("roamgate-review mcp: {error}");
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::http::{Response, Unreachable};

    struct Fake {
        exists: bool,
        status: u16,
        reply: String,
        sent: RefCell<Vec<(String, Value)>>,
    }

    impl Fake {
        fn new(status: u16, reply: &str) -> Self {
            Self {
                exists: true,
                status,
                reply: reply.into(),
                sent: RefCell::new(Vec::new()),
            }
        }
    }

    impl Transport for Fake {
        fn exists(&self, _socket: &str) -> bool {
            self.exists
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
                status: self.status,
                body: self.reply.as_bytes().to_vec(),
            })
        }
    }

    fn env(vars: &[(&str, &str)]) -> Env {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Env {
            vars: Box::new(move |name| {
                vars.iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.clone())
            }),
            cwd: "/work".into(),
        }
    }

    fn pane_env() -> Env {
        env(&[
            ("HERDR_PANE_ID", "p1"),
            ("HERDR_WORKSPACE_ID", "w1"),
            ("HERDR_SOCKET_PATH", "/run/herdr.sock"),
            ("ROAMGATE_AGY_SESSION", "s-1"),
            ("ROAMGATE_REVIEW_SOCKET", "/run/review.sock"),
        ])
    }

    fn call(env: &Env, fake: &Fake, message: Value) -> Value {
        handle(env, fake, &MCP_CLIENTS[0], &message.to_string()).unwrap()
    }

    #[test]
    fn initializes_and_lists_the_mod_s_tools() {
        let fake = Fake::new(200, "{}");
        let env = pane_env();
        let init = call(
            &env,
            &fake,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "roamgate");
        assert!(
            init["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("review_reply")
        );
        assert!(
            handle(
                &env,
                &fake,
                &MCP_CLIENTS[0],
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
        );
        let list = call(
            &env,
            &fake,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        );
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), mod_tools::tools().len());
        assert!(names.contains(&"review_reply") && names.contains(&"work_update"));
        assert!(list["result"]["tools"][0]["inputSchema"].is_object());
        assert!(fake.sent.borrow().is_empty());
    }

    #[test]
    fn a_tool_call_is_one_request_with_the_pane_s_identity() {
        let fake = Fake::new(200, r#"{"ok":true,"comment":{"id":"c2"}}"#);
        let env = pane_env();
        let answer = call(
            &env,
            &fake,
            json!({"jsonrpc": "2.0", "id": "a", "method": "tools/call",
                   "params": {"name": "review_reply", "arguments": {"comment_id": "c1", "text": "Done."}}}),
        );
        assert_eq!(
            answer["result"],
            json!({"content": [{"type": "text", "text": r#"{"ok":true,"comment":{"id":"c2"}}"#}]})
        );
        let sent = fake.sent.borrow();
        assert_eq!(sent[0].0, "reply");
        assert_eq!(
            sent[0].1,
            json!({"pane": "p1", "workspace": "w1", "herdr_socket": "/run/herdr.sock",
                   "cwd": "/work", "claude_session": "s-1", "via": "agy-mcp",
                   "comment": "c1", "text": "Done."})
        );
    }

    #[test]
    fn refusals_and_failures_are_error_results() {
        let env = pane_env();
        let fake = Fake::new(200, "{}");
        let refused = call(
            &env,
            &fake,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "review_reply", "arguments": {"text": "x"}}}),
        );
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(
            refused["result"]["content"][0]["text"],
            "review_reply: comment_id is required"
        );
        assert!(fake.sent.borrow().is_empty());

        let failing = Fake::new(404, r#"{"error":"no such review"}"#);
        let failed = call(
            &env,
            &failing,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                   "params": {"name": "review_get", "arguments": {}}}),
        );
        assert_eq!(failed["result"]["isError"], true);
        assert_eq!(
            failed["result"]["content"][0]["text"],
            "Roamgate: no such review"
        );

        let mut absent = Fake::new(200, "{}");
        absent.exists = false;
        let missing = call(
            &env,
            &absent,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                   "params": {"name": "agent_sessions"}}),
        );
        assert!(
            missing["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("Roamgate is not running here (no review socket at /run/review.sock)")
        );

        let unknown = call(
            &env,
            &fake,
            json!({"jsonrpc": "2.0", "id": 4, "method": "resources/list"}),
        );
        assert_eq!(unknown["error"]["code"], -32601);
        assert_eq!(
            handle(&env, &fake, &MCP_CLIENTS[0], "not json").unwrap()["error"]["code"],
            -32700
        );
    }

    #[test]
    fn hello_says_the_pane_has_the_tools_and_when_they_go() {
        let fake = Fake::new(200, "{}");
        hello(&pane_env(), &fake, &MCP_CLIENTS[0], "c-1", false);
        let rules = env(&[("HERDR_PANE_ID", "p1"), (RULES_ENV, "1")]);
        hello(&rules, &fake, &MCP_CLIENTS[0], "c-1", true);
        hello(&env(&[]), &fake, &MCP_CLIENTS[0], "c-1", false);
        let sent = fake.sent.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].0, "mod_tools");
        assert_eq!(sent[0].1["session"], "s-1");
        assert_eq!(sent[0].1["work"], "1");
        assert!(sent[0].1.get("rules").is_none() && sent[0].1.get("gone").is_none());
        assert_eq!(sent[1].1["rules"], "1");
        assert_eq!(sent[1].1["gone"], "1");
    }

    #[test]
    fn serve_answers_each_line_in_order() {
        let fake = Fake::new(200, "[]");
        let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"agent_sessions\",\"arguments\":{}}}\n";
        let mut out = Vec::new();
        serve(&pane_env(), &fake, &MCP_CLIENTS[0], &input[..], &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        assert_eq!(lines[1]["result"]["content"][0]["text"], "[]");
    }

    #[test]
    fn the_agent_flag_names_the_requests_and_the_tools() {
        let args = |list: &[&str]| {
            list.iter()
                .map(|each| (*each).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(client_of(&args(&[])).unwrap().agent, "agy");
        let maki = client_of(&args(&["--agent", "maki"])).unwrap();
        assert_eq!(maki.via, "maki-mcp");
        assert_eq!(client_of(&args(&["--agent=maki"])).unwrap().agent, "maki");
        assert!(client_of(&args(&["--agent", "pi"])).is_none());

        let fake = Fake::new(200, "{}");
        let env = env(&[
            ("HERDR_PANE_ID", "p1"),
            (SESSION_ENV, "m-1"),
            (AGY_SESSION_ENV, "old"),
        ]);
        call_tool(&env, &fake, maki, "agent_sessions", &Value::Null);
        let sent = fake.sent.borrow();
        assert_eq!(sent[0].1["via"], "maki-mcp");
        assert_eq!(sent[0].1["claude_session"], "m-1");
        drop(sent);
        let old = Fake::new(200, "{}");
        call_tool(
            &pane_env(),
            &old,
            &MCP_CLIENTS[0],
            "agent_sessions",
            &Value::Null,
        );
        assert_eq!(old.sent.borrow()[0].1["claude_session"], "s-1");

        let rules = rules(maki);
        assert!(rules.contains("roamgate__review_reply"));
        assert!(!rules.contains("mcp__roamgate__review_reply comment_id"));
        assert!(rules.ends_with(
            "`mcp__roamgate__<name>` is the `<name>` tool of the `roamgate` MCP server, which you call as `roamgate__<name>`.\n"
        ));
        let init = handle(
            &env,
            &fake,
            maki,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .unwrap();
        assert_eq!(init["result"]["instructions"], json!(rules));
    }
}
