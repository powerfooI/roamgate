//! contract/vectors/mod-tool-requests.json: the tools AGY's MCP server and
//! Stop hook run send what the Claude mod's send, and say what it says.

use roamgate_agent_client::mod_tools::{self, Identity};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    serde_json::to_string(value).unwrap()
}

#[test]
fn the_rust_tools_do_what_the_mod_does() {
    let doc = roamgate_protocol::vectors::load_raw("mod-tool-requests");
    let id = &doc["identity"];
    let field = |key: &str| id[key].as_str().unwrap().to_owned();
    let identity = Identity {
        pane: field("pane"),
        workspace: field("workspace"),
        herdr_socket: field("herdr_socket"),
        cwd: field("cwd"),
        claude_session: field("claude_session"),
        via: field("via"),
        agent: None,
    };
    let mut failures = vec![];
    for case in doc["requests"].as_array().unwrap() {
        let name = case["tool"].as_str().unwrap();
        let tool = mod_tools::tool(name).unwrap_or_else(|| panic!("no tool {name}"));
        let got = match mod_tools::tool_request(&tool, &case["input"], &identity) {
            Ok((command, body)) => json!({"result": {"command": command, "body": body}}),
            Err(error) => json!({"throws": error.0}),
        };
        let want = match case.get("throws") {
            Some(throws) => json!({"throws": throws}),
            None => json!({"result": case["result"]}),
        };
        if text(&got) != text(&want) {
            failures.push(format!(
                "{name} {}:\n  got  {}\n  want {}",
                case["input"],
                text(&got),
                text(&want)
            ));
        }
    }
    for case in doc["stop_check"].as_array().unwrap() {
        let prefix = case["prefix"].as_str().unwrap().to_owned();
        let got = mod_tools::stop_check_text(&case["answer"], &|name| format!("{prefix}{name}"));
        let want = case["result"].as_str().map(str::to_owned);
        if got != want {
            failures.push(format!(
                "stop_check {}:\n  got  {got:?}\n  want {want:?}",
                case["answer"]
            ));
        }
    }
    for case in doc["rules"].as_array().unwrap() {
        let prefix = case["prefix"].as_str().unwrap().to_owned();
        let got = mod_tools::rules_section(&|name| format!("{prefix}{name}"));
        if got != case["result"].as_str().unwrap() {
            failures.push(format!("rules {prefix:?}:\n  got  {got}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
