//! In-process provider transports. Use a single transcript across APIs.
use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};

use super::history::State;
use super::models::Connection;
use super::stream::{Reply, decode};
use super::{Result, error, text};
use crate::driver::RunInput;
use crate::tools::RangerTool;

pub(super) fn client() -> Result<Client> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(180))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|_| error("Cannot start model client"))
}

fn calls(m: &Value) -> impl Iterator<Item = &Value> {
    m["calls"].as_array().into_iter().flatten()
}

fn chat(m: &Value) -> Value {
    let mut msg = json!({"role":m["role"],"content":m["content"]});
    if m["role"] == "tool" {
        msg["tool_call_id"] = m["id"].clone();
    }
    let tools:Vec<_>=calls(m).map(|c|json!({"type":"function","id":c["id"],"function":{"name":c["name"],"arguments":c["args"].to_string()}})).collect();
    if !tools.is_empty() {
        msg["tool_calls"] = json!(tools);
    }
    msg
}

fn responses(messages: &[Value]) -> Vec<Value> {
    let mut out = vec![];
    for m in messages {
        if m["role"] == "tool" {
            out.push(
                json!({"type":"function_call_output","call_id":m["id"],"output":m["content"]}),
            );
            continue;
        }
        out.extend(m["extra"].as_array().into_iter().flatten().cloned());
        if !text(m, "content").is_empty() {
            out.push(json!({"role":m["role"],"content":m["content"]}));
        }
        for c in calls(m) {
            out.push(json!({"type":"function_call","call_id":c["id"],"name":c["name"],"arguments":c["args"].to_string()}));
        }
    }
    out
}

fn blocks(messages: &[Value], api: &str) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let google = api.starts_with("google-");
    let aws = api == "bedrock-converse-stream";
    let parts = if google { "parts" } else { "content" };
    for m in messages {
        let role = if m["role"] == "assistant" {
            if google { "model" } else { "assistant" }
        } else {
            "user"
        };
        let mut content = vec![];
        if m["role"] == "tool" {
            content.push(if google {
                json!({"functionResponse":{"name":m["name"],"response":{"result":m["content"]}}})
            }else if aws{
                json!({"toolResult":{"toolUseId":m["id"],"content":[{"text":m["content"]}]}})
            }else{
                json!({"type":"tool_result","tool_use_id":m["id"],"content":m["content"],"is_error":m["failed"]==true})
            });
        } else {
            if !text(m, "content").is_empty() {
                content.push(if google || aws {
                    json!({"text":m["content"]})
                } else {
                    json!({"type":"text","text":m["content"]})
                });
            }
            for c in calls(m) {
                content.push(if google {
                    let mut part = json!({"functionCall":{"name":c["name"],"args":c["args"]}});
                    if c["signature"].is_string() {
                        part["thoughtSignature"] = c["signature"].clone();
                    }
                    part
                } else if aws {
                    json!({"toolUse":{"toolUseId":c["id"],"name":c["name"],"input":c["args"]}})
                } else {
                    json!({"type":"tool_use","id":c["id"],"name":c["name"],"input":c["args"]})
                });
            }
        }
        if let Some(last) = out.last_mut().filter(|last| last["role"] == role) {
            last[parts].as_array_mut().unwrap().extend(content);
        } else if !content.is_empty() {
            out.push(json!({"role":role,(parts):content}));
        }
    }
    out
}

impl Connection {
    fn request(
        &self,
        client: &Client,
        prompt: &str,
        messages: &[Value],
        tools: &[RangerTool],
    ) -> Result<RequestBuilder> {
        let api = self.api.as_str();
        let model = &self.id;
        let base = &self.base;
        let mut body = json!({"model":model,"stream":true});
        let mut function_defs: Vec<_> = tools
            .iter()
            .map(|t| json!({"name":t.name,"description":t.description,"parameters":t.parameters}))
            .collect();
        let thinking = !matches!(self.effort.as_str(), "off" | "none" | "");
        let path = match api {
            "openai-completions" => {
                let mut all = vec![json!({"role":"system","content":prompt})];
                all.extend(messages.iter().map(chat));
                body["messages"] = json!(all);
                body["tools"] = json!(
                    function_defs
                        .into_iter()
                        .map(|f| json!({"type":"function","function":f}))
                        .collect::<Vec<_>>()
                );
                if thinking {
                    body["reasoning_effort"] = json!(self.effort)
                }
                format!("{base}/chat/completions")
            }
            "openai-responses" | "openai-codex-responses" | "azure-openai-responses" => {
                for f in &mut function_defs {
                    f["type"] = json!("function");
                    f["strict"] = json!(false);
                }
                body["instructions"] = json!(prompt);
                body["input"] = json!(responses(messages));
                body["tools"] = json!(function_defs);
                body["store"] = json!(false);
                if thinking {
                    body["reasoning"] = json!({"effort":self.effort,"summary":"auto"});
                    body["include"] = json!(["reasoning.encrypted_content"]);
                }
                if api == "openai-codex-responses" {
                    format!("{base}/codex/responses")
                } else {
                    format!("{base}/responses")
                }
            }
            "anthropic-messages" => {
                body["system"] = json!(prompt);
                body["max_tokens"] = json!(self.limit);
                body["messages"] = json!(blocks(messages, api));
                body["tools"]=json!(tools.iter().map(|t|json!({"name":t.name,"description":t.description,"input_schema":t.parameters})).collect::<Vec<_>>());
                if thinking {
                    if model.contains("-4-6")
                        || model.contains("-4-7")
                        || model.contains("-5-")
                        || model.ends_with("-5") && !model.ends_with("4-5")
                    {
                        body["thinking"] = json!({"type":"adaptive"});
                        body["output_config"] = json!({"effort":self.effort});
                    } else if self.limit > 1024 {
                        let budget = match self.effort.as_str() {
                            "low" | "minimal" => 1024,
                            "medium" => 4096,
                            _ => 8192,
                        };
                        body["thinking"] = json!({"type":"enabled","budget_tokens":self.limit.saturating_sub(1).min(budget)});
                    }
                }
                if base.ends_with("/v1") {
                    format!("{base}/messages")
                } else {
                    format!("{base}/v1/messages")
                }
            }
            "google-generative-ai" | "google-vertex" => {
                body = json!({"systemInstruction":{"parts":[{"text":prompt}]},"contents":blocks(messages,api),"tools":[{"functionDeclarations":function_defs}]});
                if thinking {
                    body["generationConfig"] =
                        json!({"thinkingConfig":{"thinkingLevel":self.effort.to_uppercase()}});
                }
                format!("{base}/models/{model}:streamGenerateContent?alt=sse")
            }
            "bedrock-converse-stream" => {
                body = json!({"system":[{"text":prompt}],"messages":blocks(messages,api),"toolConfig":{"tools":tools.iter().map(|t|json!({"toolSpec":{"name":t.name,"description":t.description,"inputSchema":{"json":t.parameters}}})).collect::<Vec<_>>()}});
                let id: String = url::form_urlencoded::byte_serialize(model.as_bytes()).collect();
                format!("{base}/model/{id}/converse")
            }
            _ => return Err(error("Unsupported model protocol")),
        };
        let mut request = client.post(path).json(&body);
        if api == "anthropic-messages" {
            request = request.header("anthropic-version", "2023-06-01");
        }
        request = match api {
            "anthropic-messages" if !self.oauth && !self.key.starts_with("sk-ant-oat") => {
                request.header("x-api-key", &self.key)
            }
            "anthropic-messages" => request
                .bearer_auth(&self.key)
                .header("anthropic-beta", "oauth-2025-04-20"),
            "google-generative-ai" if !self.oauth => request.header("x-goog-api-key", &self.key),
            "azure-openai-responses" => request.header("api-key", &self.key),
            _ => request.bearer_auth(&self.key),
        };
        if let Some(account) = self
            .account
            .as_ref()
            .filter(|_| api == "openai-codex-responses")
        {
            request = request.header("chatgpt-account-id", account);
        }
        if let Some(headers) = self.headers.as_object() {
            for (k, v) in headers {
                if let Some(s) = v.as_str().filter(|s| !s.starts_with('!')) {
                    request = request.header(k.as_str(), s);
                }
            }
        }
        Ok(request)
    }

    pub(super) async fn complete(
        &self,
        input: &RunInput,
        state: &State,
        tools: &[RangerTool],
        prompt: &str,
    ) -> Result<Reply> {
        let client = client()?;
        let response = self
            .request(&client, prompt, &state.messages, tools)?
            .send()
            .await
            .map_err(|_| error("Cannot reach the model provider"))?;
        if !response.status().is_success() {
            return Err(error("The model provider rejected the request"));
        }
        decode(response, input).await
    }

    // A2A 0.3 blocking message/send. Remote replies are text only.
    pub(super) async fn agent(&self, state: &State, prompt: &str) -> Result<Reply> {
        let client = client()?;
        let mut message = json!({
            "kind":"message", "messageId":state.request, "role":"user",
            "parts":[{"kind":"text","text":prompt}]
        });
        if let Some(context) = &state.context {
            message["contextId"] = json!(context);
        }
        let request = json!({
            "jsonrpc":"2.0", "id":state.request, "method":"message/send",
            "params":{
                "message":message,
                "configuration":{"blocking":true,"acceptedOutputModes":["text/plain"]}
            }
        });
        let mut response = client
            .post(&self.base)
            .bearer_auth(&self.key)
            .json(&request)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| error("Agent RPC failed"))?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| error("Agent RPC failed"))?
        {
            if bytes.len() + chunk.len() > 4_000_000 {
                return Err(error("Agent RPC response too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|_| error("Invalid Agent RPC reply"))?;
        agent_reply(&state.request, &value)
    }
}

fn agent_reply(id: &str, v: &Value) -> Result<Reply> {
    let r = &v["result"];
    if v["jsonrpc"] != "2.0" || v["id"] != id || v.get("error").is_some() {
        return Err(error("Invalid Agent RPC reply"));
    }
    let mut parts = vec![];
    match text(r, "kind") {
        "message" => parts.push(&r["parts"]),
        "task" if matches!(text(&r["status"], "state"), "completed" | "input-required") => {
            for a in r["artifacts"].as_array().into_iter().flatten() {
                parts.push(&a["parts"]);
            }
            if parts.is_empty() {
                parts.push(&r["status"]["message"]["parts"]);
            }
        }
        _ => return Err(error("Agent did not complete the request")),
    }
    let content = parts
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|p| p["kind"] == "text")
        .map(|p| text(p, "text"))
        .collect::<Vec<_>>()
        .join("\n");
    if content.is_empty() {
        return Err(error("Agent returned no text"));
    }
    Ok(Reply {
        content,
        context: r["contextId"].as_str().map(str::to_owned),
        ..Reply::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rpc_requires_matching_id_and_only_takes_text() {
        let v = json!({"jsonrpc":"2.0","id":"r","result":{"kind":"task","contextId":"c","status":{"state":"completed"},"artifacts":[{"parts":[{"kind":"text","text":"ok"},{"kind":"data","data":{"tool":"request"}}]}]}});
        assert!(agent_reply("wrong", &v).is_err());
        let reply = agent_reply("r", &v).unwrap();
        assert_eq!(reply.content, "ok");
        assert_eq!(reply.context.as_deref(), Some("c"));
        assert!(reply.calls.is_empty());
    }
    #[test]
    fn tools_match_their_request_in_each_wire_format() {
        let m = vec![
            json!({"role":"assistant","calls":[{"id":"call","name":"status","args":{}}]}),
            json!({"role":"tool","id":"call","name":"status","content":"done"}),
        ];
        assert_eq!(chat(&m[1])["tool_call_id"], "call");
        assert_eq!(responses(&m)[1]["call_id"], "call");
        assert_eq!(
            blocks(&m, "anthropic-messages")[1]["content"][0]["tool_use_id"],
            "call"
        );
        assert_eq!(
            blocks(&m, "google-generative-ai")[1]["parts"][0]["functionResponse"]["name"],
            "status"
        );
    }
}
