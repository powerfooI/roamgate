//! Local Pi RPC test double. A prompt echoes the actual active settings,
//! including after the front has had to restore them on a new process.
use super::script::Script;
use serde_json::{Value, json};
use std::io::BufRead;

pub fn serve(script: &Script) -> i32 {
    let Some(models) = script.extra.get("models").and_then(Value::as_array) else {
        return 1;
    };
    let Some(mut selected) = models.first() else {
        return 1;
    };
    let mut level = "off".to_owned();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let data = match msg["type"].as_str().unwrap_or_default() {
            "get_state" => json!({"model":selected,"thinkingLevel":level}),
            "get_available_models" => json!({"models":models}),
            "get_available_thinking_levels" => json!({"levels":selected["levels"]}),
            "set_model" => {
                let Some(next) = models
                    .iter()
                    .find(|m| m["provider"] == msg["provider"] && m["id"] == msg["modelId"])
                else {
                    return 1;
                };
                selected = next;
                selected.clone()
            }
            "set_thinking_level" => {
                level = msg["level"].as_str().unwrap_or_default().to_owned();
                Value::Null
            }
            "prompt" => {
                let text = format!(
                    "{} / {}",
                    selected["id"].as_str().unwrap_or_default(),
                    level
                );
                println!(
                    "{}",
                    json!({"type":"message_start","message":{"role":"assistant"}})
                );
                println!(
                    "{}",
                    json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":text}]}})
                );
                println!("{}", json!({"type":"agent_settled"}));
                continue;
            }
            _ => return 1,
        };
        println!(
            "{}",
            json!({"type":"response","command":msg["type"],"success":true,"id":msg["id"],"data":data})
        );
    }
    0
}
