//! Decode bounded provider events into text and complete tool calls. Never
//! dispatch a partial call from a truncated or failed response.
use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Result, error, text};
use crate::driver::{RunEvent, RunInput};

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
    signature: Option<String>,
}

#[derive(Default)]
pub(super) struct Reply {
    pub content: String,
    pub calls: Vec<Value>,
    pub context: Option<String>,
    pub extra: Vec<Value>,
    pub thinking: String,
}

#[derive(Default)]
pub(super) struct Stream {
    reply: Reply,
    calls: BTreeMap<u64, Call>,
    finished: bool,
}

fn failed() -> crate::errors::AssistantError {
    error("The model returned an incomplete response")
}

impl Stream {
    fn event(&mut self, v: &Value) -> Result<()> {
        if v.get("error").is_some_and(|v| !v.is_null()) {
            return Err(failed());
        }
        let index = v["index"]
            .as_u64()
            .or_else(|| v["output_index"].as_u64())
            .unwrap_or(0);
        let item = &v["item"];
        let delta = &v["delta"];
        match text(v, "type") {
            "error" | "response.failed" | "response.incomplete" => return Err(failed()),
            "message_stop" | "response.completed" | "response.done" => {
                self.finished = true;
            }
            "content_block_start" => {
                let b = &v["content_block"];
                if b["type"] == "tool_use" {
                    self.calls.insert(
                        index,
                        Call {
                            id: text(b, "id").into(),
                            name: text(b, "name").into(),
                            ..Default::default()
                        },
                    );
                }
            }
            "content_block_delta" => match text(delta, "type") {
                "text_delta" => self.reply.content.push_str(text(delta, "text")),
                "input_json_delta" => self
                    .calls
                    .entry(index)
                    .or_default()
                    .arguments
                    .push_str(text(delta, "partial_json")),
                "thinking_delta" => self.reply.thinking.push_str(text(delta, "thinking")),
                _ => {}
            },
            "response.output_text.delta" => self.reply.content.push_str(text(v, "delta")),
            "response.reasoning_summary_text.delta" => {
                self.reply.thinking.push_str(text(v, "delta"))
            }
            "response.output_item.added" | "response.output_item.done"
                if item["type"] == "function_call" =>
            {
                let call = self.calls.entry(index).or_default();
                call.name = text(item, "name").into();
                call.id = text(item, "call_id").into();
                if !text(item, "arguments").is_empty() {
                    call.arguments = text(item, "arguments").into();
                }
            }
            "response.output_item.done" if item["type"] == "reasoning" => {
                self.reply.extra.push(item.clone())
            }
            "response.function_call_arguments.delta" => self
                .calls
                .entry(index)
                .or_default()
                .arguments
                .push_str(text(v, "delta")),
            "response.function_call_arguments.done" => {
                self.calls.entry(index).or_default().arguments = text(v, "arguments").into()
            }
            _ => {}
        }
        let choice = &v["choices"][0];
        let chunk = choice.get("delta").unwrap_or(&choice["message"]);
        self.reply.content.push_str(text(chunk, "content"));
        self.reply
            .thinking
            .push_str(text(chunk, "reasoning_content"));
        for (n, tool) in chunk["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let c = self
                .calls
                .entry(tool["index"].as_u64().unwrap_or(n as u64))
                .or_default();
            c.id.push_str(text(tool, "id"));
            c.name.push_str(text(&tool["function"], "name"));
            c.arguments.push_str(text(&tool["function"], "arguments"));
        }
        match text(choice, "finish_reason") {
            "stop" | "tool_calls" | "function_call" => self.finished = true,
            "length" | "content_filter" => return Err(failed()),
            _ => {}
        }
        let candidate = &v["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if part["thought"] == true {
                self.reply.thinking.push_str(text(part, "text"))
            } else {
                self.reply.content.push_str(text(part, "text"))
            }
            if let Some(call) = part.get("functionCall") {
                self.calls.insert(
                    self.calls.len() as u64,
                    Call {
                        id: roamgate_base::paths::random_uuid(),
                        name: text(call, "name").into(),
                        arguments: call["args"].to_string(),
                        signature: part["thoughtSignature"].as_str().map(str::to_owned),
                    },
                );
            }
        }
        if candidate["finishReason"] == "STOP" {
            self.finished = true;
        }
        if let Some(blocks) = v["output"]["message"]["content"].as_array() {
            for part in blocks {
                self.reply.content.push_str(text(part, "text"));
                if let Some(call) = part.get("toolUse") {
                    self.calls.insert(
                        self.calls.len() as u64,
                        Call {
                            id: text(call, "toolUseId").into(),
                            name: text(call, "name").into(),
                            arguments: call["input"].to_string(),
                            signature: None,
                        },
                    );
                }
            }
            self.finished = true;
        }
        if self.calls.len() > 64 {
            return Err(failed());
        }
        Ok(())
    }

    fn done(mut self) -> Result<Reply> {
        if !self.finished || (self.reply.content.is_empty() && self.calls.is_empty()) {
            return Err(failed());
        }
        for c in self.calls.into_values() {
            let args = if c.arguments.is_empty() {
                json!({})
            } else {
                serde_json::from_str(&c.arguments).map_err(|_| failed())?
            };
            if !args.is_object()
                || c.name.is_empty()
                || c.id.is_empty()
                || c.id.len() > 512
                || self.reply.calls.iter().any(|t| t["id"] == c.id)
            {
                return Err(failed());
            }
            self.reply
                .calls
                .push(json!({"id":c.id,"name":c.name,"args":args,"signature":c.signature}));
        }
        Ok(self.reply)
    }

    fn dispatch(&mut self, data: &[u8], input: &RunInput) -> Result<()> {
        let value: Value = serde_json::from_slice(data).map_err(|_| failed())?;
        let start = self.reply.content.len();
        self.event(&value)?;
        if self.reply.content.len() > start {
            (input.events)(RunEvent::Delta(self.reply.content[start..].into()));
        }
        Ok(())
    }
}

pub(super) async fn decode(mut response: reqwest::Response, input: &RunInput) -> Result<Reply> {
    let mut stream = Stream::default();
    let mut buffer = vec![];
    let mut total = 0;
    let json = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.starts_with("application/json"));
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        total += chunk.len();
        if total > 8 * 1024 * 1024 {
            return Err(failed());
        }
        buffer.extend_from_slice(&chunk);
        if json {
            continue;
        }
        let mut used = 0;
        while let Some(n) = buffer[used..].iter().position(|b| *b == b'\n') {
            let line = buffer[used..used + n].trim_ascii();
            used += n + 1;
            if let Some(data) = line.strip_prefix(b"data:") {
                let data = data.trim_ascii();
                if data == b"[DONE]" {
                    return stream.done();
                }
                if !data.is_empty() {
                    stream.dispatch(data, input)?
                }
                if stream.finished {
                    return stream.done();
                }
            }
        }
        buffer.drain(..used);
    }
    if json {
        stream.dispatch(&buffer, input)?
    }
    stream.done()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streamed_calls_wait_for_completion() {
        let mut stream = Stream::default();
        stream.event(&json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"workspace_status","arguments":"{"}}]}}]})).unwrap();
        stream.event(&json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]},"finish_reason":"tool_calls"}]})).unwrap();
        let reply = stream.done().unwrap();
        assert_eq!(reply.calls[0]["args"], json!({}));
        let mut stream = Stream::default();
        stream
            .event(&json!({"type":"response.output_text.delta","delta":"partial"}))
            .unwrap();
        assert!(stream.done().is_err());
    }
    #[test]
    fn responses_uses_call_id_and_final_arguments_once() {
        let mut stream = Stream::default();
        stream.event(&json!({"type":"response.output_item.added","item":{"type":"function_call","id":"fc1","call_id":"c1","name":"read"}})).unwrap();
        stream
            .event(&json!({"type":"response.function_call_arguments.delta","delta":"{}"}))
            .unwrap();
        stream
            .event(&json!({"type":"response.function_call_arguments.done","arguments":"{}"}))
            .unwrap();
        stream.event(&json!({"type":"response.completed"})).unwrap();
        assert_eq!(stream.done().unwrap().calls[0]["id"], "c1");
    }
}
