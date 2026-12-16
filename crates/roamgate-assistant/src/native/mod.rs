//! Ranger's in-process driver for model APIs and remote agents.
mod auth;
mod history;
mod models;
mod stream;
mod transport;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use roamgate_base::paths::DataContext;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::driver::{AssistantDriver, LoginInteraction, RunEvent, RunInput, SaveModels};
use crate::errors::{AssistantError, AssistantResult as Result};
use crate::tools::{BoxFuture, RangerTool, Replay, ranger_system_prompt, ranger_tools};
use crate::wire::{ASSISTANT_MAX_TOOL_ARGUMENTS, ASSISTANT_MAX_TOOL_OUTPUT};

use self::history::{History, detail};

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn error(message: &str) -> AssistantError {
    AssistantError::user(message)
}

struct Running {
    cancel: CancellationToken,
    done: CancellationToken,
    queue: Vec<Value>,
    accepting: bool,
}

#[derive(Clone)]
pub(crate) struct Native {
    directory: PathBuf,
    credentials: PathBuf,
    data: DataContext,
    running: Arc<Mutex<Option<Running>>>,
}

struct Guard(Native);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(run) = self.0.running.lock().unwrap().take() {
            run.cancel.cancel();
            run.done.cancel();
        }
    }
}

impl Native {
    pub fn new(directory: &Path, credentials: &Path, data: DataContext) -> Self {
        Self {
            directory: directory.into(),
            credentials: credentials.into(),
            data,
            running: Arc::default(),
        }
    }

    fn drain(&self, history: &mut History, input: &RunInput, final_turn: bool) -> Result<bool> {
        let mut lock = self.running.lock().unwrap();
        let running = lock
            .as_mut()
            .ok_or_else(|| error("Ranger is not running"))?;
        let queued = std::mem::take(&mut running.queue);
        let mut accepted = vec![];
        for steer in queued {
            let id = text(&steer, "requestId").to_string();
            if !history.state.steers.contains(&id) {
                let value = text(&steer, "text").to_string();
                history.state.steers.push(id.clone());
                history
                    .state
                    .messages
                    .push(json!({"role":"user","content":value}));
                accepted.push(RunEvent::Steered {
                    request_id: Some(id),
                    text: value,
                });
            }
        }
        if final_turn && accepted.is_empty() {
            running.accepting = false
        }
        drop(lock);
        if accepted.is_empty() {
            return Ok(false);
        }
        history.save()?;
        for event in accepted {
            (input.events)(event)
        }
        Ok(true)
    }

    async fn execute(&self, input: RunInput, cancel: &CancellationToken) -> Result<Vec<Value>> {
        let source = text(&input.config, "credential_source");
        let provider = text(&input.config, "provider");
        if matches!(provider, "openai-codex" | "kimi-coding") {
            auth::refresh(&self.settings(source)?, provider).await?;
        }
        let model = self.settings(source)?.resolve(&input.config)?;
        let agent = (model.api == "a2a-jsonrpc")
            .then(|| [model.provider.clone(), model.base.clone(), model.id.clone()]);
        let mut history = History::open(&self.data, &self.directory, &input, agent)?;
        history.save()?;
        if let Some(checkpoint) = &input.checkpoint {
            checkpoint(history.pointer.clone()).await?;
        }
        if input.recover {
            for item in &history.state.messages {
                if item["role"] == "tool" && item["request"] == history.state.request {
                    report_tool(&input, item);
                }
            }
        }
        if let Some(answer) = &history.state.answer {
            (input.events)(RunEvent::Replace(answer.clone()));
            return Ok(history.pointer);
        }
        if history.state.agent.is_some() {
            if history.state.running.is_some() {
                return Err(error(
                    "Interrupted remote agent request. Check the remote session before retrying.",
                ));
            }
            let prompt = input
                .user_text
                .as_deref()
                .ok_or_else(|| error("Missing agent message"))?;
            history.state.running = Some(history.state.request.clone());
            history.save()?;
            let reply = model.agent(&history.state, prompt).await?;
            history.state.running = None;
            history.state.context = reply.context;
            history.state.answer = Some(reply.content.clone());
            history.save()?;
            (input.events)(RunEvent::Message(reply.content));
            return Ok(history.pointer);
        }
        if let Some(run) = self.running.lock().unwrap().as_mut() {
            run.accepting = true;
        }
        let automatic = input.config["approval_mode"] == "auto";
        let tools = ranger_tools(&input.handlers, automatic);
        let prompt = ranger_system_prompt(automatic);
        let mut thinking = Vec::new();
        for _ in 0..64 {
            while let Some(call) = history.state.pending.first().cloned() {
                execute_tool(&mut history, &input, &tools, &call, cancel).await?;
            }
            self.drain(&mut history, &input, false)?;
            let reply = model
                .complete(&input, &history.state, &tools, &prompt)
                .await?;
            history.state.running = None;
            if !reply.thinking.is_empty() {
                thinking.push(reply.thinking);
                (input.events)(RunEvent::Thinking(thinking.clone()));
            }
            let message = json!({
                "role":"assistant", "content":reply.content,
                "calls":reply.calls, "extra":reply.extra
            });
            history.state.messages.push(message);
            history.state.pending = reply.calls;
            (input.events)(RunEvent::Message(reply.content.clone()));
            if history.state.pending.is_empty() && !self.drain(&mut history, &input, true)? {
                history.state.answer = Some(reply.content);
                history.save()?;
                return Ok(history.pointer);
            }
            history.save()?;
        }
        Err(error("Ranger reached the tool round limit"))
    }
}

async fn execute_tool(
    history: &mut History,
    input: &RunInput,
    tools: &[RangerTool],
    call: &Value,
    cancel: &CancellationToken,
) -> Result<()> {
    let id = text(call, "id");
    let name = text(call, "name");
    let tool = tools.iter().find(|tool| tool.name == name);
    let unsafe_replay = tool.is_some_and(|t| t.replay == Replay::Unsafe);
    let interrupted = history.state.running.is_some();
    let args = detail(
        &serde_json::to_string_pretty(&call["args"]).unwrap_or_default(),
        ASSISTANT_MAX_TOOL_ARGUMENTS,
    );
    (input.events)(RunEvent::Tool {
        id: id.into(),
        name: name.into(),
        status: "running".into(),
        details: Some(json!({"arguments":args})),
    });
    let result = match tool {
        None => Err(error("Tool unavailable for this conversation")),
        Some(_) if interrupted && unsafe_replay => {
            Err(error("Interrupted tool. Check its result before retrying."))
        }
        Some(tool) => {
            history.state.running = Some(id.to_string());
            history.save()?;
            tool.call(call["args"].clone(), Some(cancel.clone())).await
        }
    };
    let failed = result.is_err();
    let (mut output, sources) = match result {
        Ok(result) => (result.text, result.sources.unwrap_or_default()),
        Err(e) if e.surfaced() => (e.message().into(), vec![]),
        Err(_) => ("Unable to complete this tool call.".into(), vec![]),
    };
    if !sources.is_empty() {
        output.push_str("\n\nSources: ");
        output.push_str(&json!(sources).to_string());
    }
    history.state.running = None;
    history.state.pending.remove(0);
    history.state.messages.push(json!({
        "role":"tool", "id":id, "name":name, "content":output, "failed":failed,
        "request":history.state.request, "arguments":args, "sources":sources
    }));
    history.save()?;
    if let Some(item) = history.state.messages.last() {
        report_tool(input, item);
    }
    Ok(())
}

// Rebuild a recovered draft from committed results, including the source IDs
// available to the model. Never re-run a completed tool to rebuild its UI.
fn report_tool(input: &RunInput, item: &Value) {
    if item["sources"].as_array().is_some_and(|s| !s.is_empty()) {
        (input.events)(RunEvent::Sources(item["sources"].clone()));
    }
    let status = if item["failed"] == true {
        "failed"
    } else {
        "completed"
    };
    (input.events)(RunEvent::Tool {
        id: text(item, "id").into(),
        name: text(item, "name").into(),
        status: status.into(),
        details: Some(json!({
            "arguments":item["arguments"],
            "output":detail(text(item,"content"), ASSISTANT_MAX_TOOL_OUTPUT)
        })),
    });
}

impl AssistantDriver for Native {
    fn catalog(&self, source: &str) -> BoxFuture<Result<Value>> {
        let this = self.clone();
        let source = source.to_owned();
        Box::pin(async move { this.settings(&source).map(|s| s.catalog()) })
    }
    fn configures_models(&self) -> bool {
        true
    }
    fn configure_model(&self, input: Value, save: SaveModels) -> BoxFuture<Result<()>> {
        let this = self.clone();
        Box::pin(async move {
            this.settings(text(&input, "credential_source"))?
                .configure(&input, save)
        })
    }
    fn reads_tool_details(&self) -> bool {
        true
    }
    fn read_tool_details(
        &self,
        entries: Vec<Value>,
        mut messages: Value,
        source_directory: Option<PathBuf>,
    ) -> BoxFuture<Result<Value>> {
        let root = source_directory.unwrap_or_else(|| self.directory.clone());
        let data = self.data.clone();
        Box::pin(async move {
            history::details(&data, &root, &entries, &mut messages);
            Ok(messages)
        })
    }
    fn login(
        &self,
        provider: &str,
        method: &str,
        source: &str,
        interaction: Arc<dyn LoginInteraction>,
        cancel: CancellationToken,
    ) -> BoxFuture<Result<()>> {
        let settings = self.settings(source);
        let provider = provider.to_owned();
        let method = method.to_owned();
        Box::pin(async move {
            let settings = settings?;
            let login = async {
                let cred = match method.as_str() {
                    "api_key" => {
                        let key = interaction
                            .prompt(
                                json!({"type":"secret","message":"Enter the provider API key"}),
                                cancel.clone(),
                            )
                            .await?;
                        if key.trim().is_empty() || key.trim().starts_with('!') {
                            return Err(error("Invalid API key"));
                        }
                        json!({"type":"api_key","key":key.trim()})
                    }
                    "oauth" if provider == "openai-codex" => {
                        auth::device(interaction.as_ref()).await?
                    }
                    "oauth" if provider == "kimi-coding" => {
                        auth::kimi_device(interaction.as_ref()).await?
                    }
                    _ => return Err(error("Unsupported login method")),
                };
                settings.store(&provider, cred)
            };
            tokio::select! {biased; _=cancel.cancelled()=>Err(error("Login cancelled")), result=login=>result}
        })
    }
    fn run(&self, input: RunInput, cancel: CancellationToken) -> BoxFuture<Result<Vec<Value>>> {
        let this = self.clone();
        let signal = cancel.child_token();
        Box::pin(async move {
            {
                let mut running = this.running.lock().unwrap();
                if running.is_some() {
                    return Err(error("Ranger is already running"));
                }
                *running = Some(Running {
                    cancel: signal.clone(),
                    done: CancellationToken::new(),
                    queue: input.steers.clone().unwrap_or_default(),
                    accepting: false,
                });
            }
            let _guard = Guard(this.clone());
            tokio::select! {biased; _=signal.cancelled()=>Err(error("Ranger stopped")), result=this.execute(input,&signal)=>result}
        })
    }
    fn steers(&self) -> bool {
        true
    }
    fn steer(&self, text: &str, request_id: &str) -> BoxFuture<Result<()>> {
        let mut guard = self.running.lock().unwrap();
        if let Some(run) = guard.as_mut().filter(|r| r.accepting) {
            run.queue.push(json!({"requestId":request_id,"text":text}));
            Box::pin(async { Ok(()) })
        } else {
            Box::pin(async { Err(error("Ranger is not running")) })
        }
    }
    fn stop(&self) -> BoxFuture<Result<()>> {
        let done = self.running.lock().unwrap().as_ref().map(|r| {
            r.cancel.cancel();
            r.done.clone()
        });
        Box::pin(async move {
            if let Some(done) = done {
                done.cancelled().await;
            }
            Ok(())
        })
    }
    fn dispose(&self) -> BoxFuture<Result<()>> {
        self.stop()
    }
}
