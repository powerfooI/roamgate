//! Local-only protocols without a Herdr handoff. ACP reuses the same
//! JSON-RPC state machine as AGY and Maki. Pi speaks its own NDJSON RPC.
use roamgate_conversation::acp::{self, AcpCodec, AcpFlavor};
use roamgate_conversation::driver::{
    DriverCodec, DriverEvent, DriverMessage, DriverPrompt, HolderStartCommand, InputKind, Object,
    ProtocolDriver, StartOptions, UNNAMED_SESSION_ID, WrittenMessage,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default)]
struct Standard;
impl AcpFlavor for Standard {
    const ID_PREFIX: &'static str = "local";
    const NEGOTIATE_IMAGES: bool = true;
    const LIVE_CONFIG: bool = true;
}

pub(super) struct Direct {
    pub program: String,
    pub name: String,
    pub args: Vec<String>,
}

impl ProtocolDriver for Direct {
    fn agent(&self) -> &str {
        &self.program
    }
    fn display_name(&self) -> &str {
        &self.name
    }
    fn capabilities(&self) -> Value {
        json!({"steer":false,"questions":false,"alwaysAllow":false,"models":matches!(self.program.as_str(),"pi"|"kimi"|"dsh"),"mcp":false,"images":"base64"})
    }
    fn start_command(&self, options: &StartOptions) -> HolderStartCommand {
        let mut args = self.args.clone();
        if self.program == "pi" {
            args.extend(["--mode", "rpc", "--session-id", &options.session_id].map(str::to_owned));
        }
        acp::holder_start_command(
            options,
            &self.program,
            args,
            roamgate_agent_client::mcp::SESSION_ENV,
        )
    }
    fn create_codec(&self) -> Box<dyn DriverCodec> {
        if self.program == "pi" {
            Box::<Pi>::default()
        } else {
            Box::<AcpCodec<Standard>>::default()
        }
    }
    fn new_session_id(&self) -> String {
        if self.program == "pi" {
            roamgate_base::paths::random_uuid()
        } else {
            UNNAMED_SESSION_ID.into()
        }
    }
    fn prompt_of(&self, request: &DriverEvent) -> DriverPrompt {
        DriverPrompt {
            tool: request
                .get("tool_name")
                .and_then(Value::as_str)
                .unwrap_or("Tool")
                .to_owned(),
            input: request.get("input").cloned().unwrap_or_default(),
            can_always: false,
            always_label: None,
            questions: None,
        }
    }
    fn input_kind(&self, line: &str) -> InputKind {
        if self.program != "pi" {
            return acp::input_kind(line);
        }
        let v: Value = serde_json::from_str(line).unwrap_or_default();
        InputKind {
            kind: v["type"].as_str().unwrap_or_default().into(),
            request_id: v["id"].as_str().map(str::to_owned),
        }
    }
    fn answer_kind(&self) -> &str {
        if self.program == "pi" {
            "extension_ui_response"
        } else {
            acp::ANSWER_KIND
        }
    }
    fn parse_written_message(&self, line: &str) -> Option<WrittenMessage> {
        if self.program != "pi" {
            return acp::parse_written_message(line);
        }
        let v: Value = serde_json::from_str(line).ok()?;
        if v["type"] != "prompt" {
            return None;
        }
        Some(WrittenMessage {
            uuid: v["id"].as_str().map(str::to_owned),
            text: v["message"].as_str()?.into(),
        })
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Pi {
    message: u64,
    error: Option<String>,
    writes: Vec<String>,
}

fn event(value: Value) -> DriverEvent {
    value.as_object().unwrap().clone()
}

impl Pi {
    fn finish(&mut self, interrupted: bool) -> DriverEvent {
        let error = self.error.take();
        event(
            json!({"kind":"result","subtype":if error.is_some() {"error"} else {"success"},
            "interrupted":interrupted,"is_error":error.is_some(),"text":error.unwrap_or_default()}),
        )
    }
}

impl DriverCodec for Pi {
    fn line(&mut self, line: &str) -> Vec<DriverEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return vec![];
        };
        let msg = &v["message"];
        let part = &v["assistantMessageEvent"];
        let message_id = format!("pi-{}", self.message);
        let item = match v["type"].as_str().unwrap_or_default() {
            "message_start" if msg["role"] == "assistant" => {
                self.message += 1;
                self.error = None;
                return vec![];
            }
            "message_update" if part["type"] == "text_delta" => json!({
                "kind":"delta","message_id":message_id,"index":part["contentIndex"],"text":part["delta"]
            }),
            "message_end" if msg["role"] == "assistant" => {
                if msg["stopReason"] == "error" {
                    self.error = Some(
                        msg["errorMessage"]
                            .as_str()
                            .unwrap_or("Pi request failed")
                            .into(),
                    );
                }
                return msg["content"].as_array().into_iter().flatten().enumerate()
                    .filter(|(_,b)| b["type"]=="text").map(|(i,b)| event(json!({
                        "kind":"assistant_text","message_id":message_id,"index":i,"text":b["text"]
                    }))).collect();
            }
            "tool_execution_start" => json!({"kind":"tool_use","message_id":message_id,"index":0,
                "tool_use_id":v["toolCallId"],"name":v["toolName"],"input":v["args"]}),
            "tool_execution_end" => json!({"kind":"tool_result","tool_use_id":v["toolCallId"],
                "is_error":v["isError"],"text":v["result"]["content"].as_array().into_iter().flatten()
                    .filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n")}),
            "agent_settled" => return vec![self.finish(v["aborted"] == true)],
            "response" if v["command"] == "prompt" && v["success"] == false => {
                self.error = Some(
                    v["error"]
                        .as_str()
                        .unwrap_or("Pi refused the prompt")
                        .into(),
                );
                return vec![self.finish(false)];
            }
            "response" if v["command"] != "prompt" && v["id"].is_string() => {
                let mut answer =
                    json!({"kind":"control_response","request_id":v["id"],"response":v["data"]});
                if v["success"] != true && v["command"] != "abort" {
                    answer["error"] =
                        json!(v["error"].as_str().unwrap_or("Pi rejected the request"));
                }
                answer
            }
            "extension_ui_request" if v["method"] == "confirm" => json!({
                "kind":"permission_request","request_id":v["id"],"tool_name":v["title"],"input":v["message"]
            }),
            "extension_ui_request" => {
                if matches!(v["method"].as_str(), Some("input" | "select" | "editor")) {
                    self.writes.push(
                        json!({"type":"extension_ui_response","id":v["id"],"cancelled":true})
                            .to_string(),
                    );
                }
                return vec![];
            }
            _ => return vec![],
        };
        vec![event(item)]
    }
    fn message(&mut self, message: &DriverMessage) -> Vec<String> {
        let mut request = json!({"type":"prompt","id":message.uuid,"message":message.text});
        if !message.images.is_empty() {
            request["images"] = Value::Array(message.images.iter().map(|image|
                json!({"type":"image","mimeType":image.media_type,"data":image.data})
            ).collect());
        }
        vec![request.to_string()]
    }
    fn interrupt(&mut self, id: &str) -> Vec<String> {
        vec![json!({"type":"abort","id":id}).to_string()]
    }
    fn answer(&mut self, request: &DriverEvent, answer: Option<&Value>) -> Vec<String> {
        vec![
            json!({"type":"extension_ui_response","id":request["request_id"],
            "confirmed":answer.and_then(Value::as_str)==Some("allow")})
            .to_string(),
        ]
    }
    fn request(&mut self, kind: &str, params: &Object, id: &str) -> Option<Vec<String>> {
        let mut request = json!({"type":kind,"id":id});
        match kind {
            "get_state" | "get_available_models" | "get_available_thinking_levels" => {}
            "set_model" => {
                let (provider, model) = params.get("model")?.as_str()?.split_once('/')?;
                request["provider"] = json!(provider);
                request["modelId"] = json!(model);
            }
            "set_thinking_level" => request["level"] = params.get("level")?.clone(),
            _ => return None,
        }
        Some(vec![request.to_string()])
    }
    fn pending_writes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.writes)
    }
    fn save(&self) -> Value {
        json!(self)
    }
    fn restore(&mut self, state: &Value) {
        *self = serde_json::from_value(state.clone()).unwrap_or_default();
    }
}
