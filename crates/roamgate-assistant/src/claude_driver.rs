//! Ranger's Claude Code side (`createClaudeCodeDriver` with Ranger's
//! tools and system prompt): `roamgate-claude`'s generic driver, its turn
//! given Ranger's tools as MCP tools and its events as Ranger's.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use roamgate_base::env::ProcessEnv;
use roamgate_base::paths::DataContext;
use roamgate_base::settings::{Settings, read_current};
use roamgate_claude::driver::{resets_in, unix_now};
use roamgate_claude::live::{LIVE_NAME, LiveHooks, LiveOptions, LiveSession, adopted, spawn_live};
use roamgate_claude::mcp::RANGER_MCP_SERVER;
use roamgate_claude::{
    ClaudeCodeDriver, ClaudeCodeOptions, ClaudeCommand, ClaudeError, ClaudeMcp, ClaudeTurn,
    CommandSource, LimitNotice, McpTool, McpToolResult, TurnEvent,
};
use roamgate_connections::agent_profiles::store::{AgentCommand, ranger_command};
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

use crate::driver::{AssistantDriver, DriverHooks, LoginInteraction, RunEvent, RunInput};
use crate::errors::{AssistantError, AssistantResult};
use crate::tools::{
    BoxFuture, Handler, RangerHandlers, RangerTool, ranger_system_prompt, ranger_tools,
};

/// `sharedMcp`: one loopback server for every Ranger directory.
fn shared_mcp() -> ClaudeMcp {
    static MCP: OnceLock<ClaudeMcp> = OnceLock::new();
    MCP.get_or_init(|| ClaudeMcp::new(RANGER_MCP_SERVER))
        .clone()
}

fn from_claude(error: ClaudeError) -> AssistantError {
    match error {
        ClaudeError::User(message) => AssistantError::User(message),
        ClaudeError::Internal(message) => AssistantError::Internal(message),
    }
}

fn to_claude(error: AssistantError) -> ClaudeError {
    if error.surfaced() {
        ClaudeError::User(error.message().to_owned())
    } else {
        ClaudeError::Internal(error.message().to_owned())
    }
}

/// A Ranger tool as the loopback MCP server lists and runs it.
pub(crate) fn mcp_tool(tool: RangerTool) -> McpTool {
    let ranger = tool.clone();
    McpTool {
        name: tool.name,
        description: tool.description,
        parameters: tool.parameters,
        call: Arc::new(move |params, cancel| {
            let called = ranger.call(params, Some(cancel));
            Box::pin(async move {
                called
                    .await
                    .map(|result| McpToolResult {
                        text: result.text,
                        sources: result.sources,
                    })
                    .map_err(to_claude)
            })
        }),
    }
}

/// A Claude Code turn's event as Ranger's run reports it.
pub fn run_event(event: TurnEvent) -> RunEvent {
    match event {
        TurnEvent::Delta(text) => RunEvent::Delta(text),
        TurnEvent::Message(text) => RunEvent::Message(text),
        TurnEvent::Tool {
            id,
            name,
            status,
            arguments,
            output,
        } => {
            // The TS passes `{arguments, output}` with the absent ones left
            // out of the JSON.
            let mut details = Map::new();
            if let Some(arguments) = arguments {
                details.insert("arguments".into(), json!(arguments));
            }
            if let Some(output) = output {
                details.insert("output".into(), json!(output));
            }
            RunEvent::Tool {
                id,
                name,
                status: status.as_str().to_owned(),
                details: Some(Value::Object(details)),
            }
        }
        TurnEvent::Thinking(steps) => RunEvent::Thinking(steps),
        TurnEvent::Sources(sources) => RunEvent::Sources(Value::Array(sources)),
        TurnEvent::Error => RunEvent::Error,
        TurnEvent::Joined(text) => RunEvent::Steered {
            request_id: None,
            text,
        },
    }
}

/// A profile's command as the Claude Code driver runs it.
pub fn claude_command(command: AgentCommand) -> ClaudeCommand {
    ClaudeCommand {
        program: command.program,
        env: command.env.into_iter().collect(),
        unset: command.unset,
        profile: !command.plain,
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Ranger's command, read from settings.json at each run: its account
/// (`ranger.account`), never moved by the account chain; `direct` without
/// the launch profile (Remote Control's session).
pub fn ranger_command_source(direct: bool) -> CommandSource {
    CommandSource::Resolve(Arc::new(move || {
        let settings = read_current(&ProcessEnv).map(Settings::into_value);
        ranger_command(settings.as_ref(), &home(), direct)
            .map(claude_command)
            .map_err(ClaudeError::User)
    }))
}

/// What a Ranger turn stopped at its account's usage limit says: Ranger
/// stays on its account.
pub fn ranger_limit_message(account: Option<&str>, resets_at: Option<i64>, now: i64) -> String {
    let resets = resets_in(resets_at, now);
    match account {
        Some(account) => format!(
            "Ranger's account {account} has reached its usage limit{resets}. Ranger stays on {account}: it does not move to another account."
        ),
        None => format!("Claude Code has reached its usage limit{resets}."),
    }
}

/// [`ranger_limit_message`] with the account settings.json names now.
pub fn ranger_limit_notice() -> LimitNotice {
    Arc::new(|resets_at| {
        let settings = read_current(&ProcessEnv);
        ranger_limit_message(
            settings.as_ref().and_then(Settings::ranger_account),
            resets_at,
            unix_now(),
        )
    })
}

/// The tools Ranger's chat lists before a turn gave its own: every family
/// a chat turn has (a scheduled run's notification aside).
pub fn chat_listing(automatic: bool) -> Vec<McpTool> {
    let unbound: Handler = Arc::new(|_, _, _| {
        Box::pin(async { Err(AssistantError::internal("No Ranger turn is running")) })
    });
    let handlers = RangerHandlers {
        read: unbound.clone(),
        propose: Some(unbound.clone()),
        task: Some(unbound.clone()),
        notify: None,
        show: Some(unbound.clone()),
        arrange: Some(unbound.clone()),
        threads: Some(unbound.clone()),
        archive: Some(unbound.clone()),
        work: Some(unbound),
    };
    ranger_tools(&handlers, automatic)
        .into_iter()
        .map(mcp_tool)
        .collect()
}

/// Ranger's chat kept open while settings.json's `ranger.remote_control`
/// is on: on its account with Claude as installed, reachable from the
/// Claude app as "Ranger".
fn ranger_live(directory: PathBuf, data: DataContext) -> LiveSession {
    LiveSession::new(LiveOptions {
        directory,
        data,
        mcp: shared_mcp(),
        spawn: spawn_live(ranger_command_source(true)),
        system_prompt: Arc::new(ranger_system_prompt),
        limit_notice: ranger_limit_notice(),
        listing: Arc::new(chat_listing),
        wanted: Arc::new(|| {
            read_current(&ProcessEnv).is_some_and(|settings| settings.ranger_remote_control())
        }),
        identity: Arc::new(|| {
            read_current(&ProcessEnv)
                .and_then(|settings| settings.ranger_account().map(str::to_owned))
                .unwrap_or_default()
        }),
        name: LIVE_NAME.to_owned(),
    })
}

/// Ranger's driver for its own provider.
#[derive(Clone)]
pub struct RangerClaude(ClaudeCodeDriver);

impl RangerClaude {
    /// `createClaudeCodeDriver({directory, mcp: sharedMcp})`; `live`: the
    /// chat's, which may be kept open ([`ranger_live`]).
    pub fn new(directory: PathBuf, data: DataContext, command: CommandSource, live: bool) -> Self {
        let live = live.then(|| ranger_live(directory.clone(), data.clone()));
        Self(ClaudeCodeDriver::new(ClaudeCodeOptions {
            directory,
            data,
            mcp: shared_mcp(),
            command,
            spawn: None,
            available: None,
            system_prompt: Arc::new(ranger_system_prompt),
            limit_notice: Some(ranger_limit_notice()),
            live,
        }))
    }

    /// Over a driver made elsewhere (tests).
    pub fn with(driver: ClaudeCodeDriver) -> Self {
        Self(driver)
    }
}

impl AssistantDriver for RangerClaude {
    fn catalog(&self, _source: &str) -> BoxFuture<AssistantResult<Value>> {
        let catalog = self.0.catalog();
        Box::pin(async move { Ok(catalog) })
    }

    fn login(
        &self,
        _provider: &str,
        _method: &str,
        _source: &str,
        _interaction: Arc<dyn LoginInteraction>,
        _cancel: CancellationToken,
    ) -> BoxFuture<AssistantResult<()>> {
        Box::pin(async {
            Err(AssistantError::internal(
                "Claude Code signs in with `claude` on this machine",
            ))
        })
    }

    fn run(
        &self,
        input: RunInput,
        cancel: CancellationToken,
    ) -> BoxFuture<AssistantResult<Vec<Value>>> {
        let driver = self.0.clone();
        let handlers = input.handlers.clone();
        let events = input.events.clone();
        let checkpoint = input.checkpoint.clone().map(|checkpoint| {
            Arc::new(move |entries: Vec<Value>| {
                let saved = checkpoint(entries);
                Box::pin(async move { saved.await.map_err(to_claude) })
                    as futures_util::future::BoxFuture<'static, Result<(), ClaudeError>>
            }) as roamgate_claude::driver::Checkpoint
        });
        let turn = ClaudeTurn {
            config: input.config,
            entries: input.entries,
            text: input.text,
            recover: input.recover,
            tools: Box::new(move |automatic| {
                ranger_tools(&handlers, automatic)
                    .into_iter()
                    .map(mcp_tool)
                    .collect()
            }),
            checkpoint,
            events: Arc::new(move |event| events(run_event(event))),
            adopt: adopted(input.request_id.as_deref()),
        };
        Box::pin(async move { driver.run(turn, cancel).await.map_err(from_claude) })
    }

    fn stop(&self) -> BoxFuture<AssistantResult<()>> {
        let driver = self.0.clone();
        Box::pin(async move {
            driver.stop().await;
            Ok(())
        })
    }

    fn dispose(&self) -> BoxFuture<AssistantResult<()>> {
        let driver = self.0.clone();
        Box::pin(async move {
            driver.dispose().await;
            Ok(())
        })
    }

    fn sync(&self, config: &Value, entries: &[Value]) {
        if let Some(live) = self.0.live() {
            live.sync(config.clone(), entries.to_vec());
        }
    }

    fn set_hooks(&self, hooks: DriverHooks) {
        if let Some(live) = self.0.live() {
            live.set_hooks(LiveHooks {
                inbound: hooks.inbound,
                changed: hooks.changed,
            });
        }
    }

    fn remote_status(&self) -> Option<Value> {
        Some(self.0.live()?.status().to_value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_claude::ToolStatus;

    #[test]
    fn claude_events_reach_ranger_as_its_run_reports_them() {
        assert_eq!(
            run_event(TurnEvent::Tool {
                id: "t".into(),
                name: "workspace_list".into(),
                status: ToolStatus::Running,
                arguments: None,
                output: None,
            }),
            RunEvent::Tool {
                id: "t".into(),
                name: "workspace_list".into(),
                status: "running".into(),
                details: Some(json!({})),
            }
        );
        assert_eq!(
            run_event(TurnEvent::Tool {
                id: "t".into(),
                name: "workspace_list".into(),
                status: ToolStatus::Failed,
                arguments: Some("{}".into()),
                output: Some("no".into()),
            }),
            RunEvent::Tool {
                id: "t".into(),
                name: "workspace_list".into(),
                status: "failed".into(),
                details: Some(json!({"arguments": "{}", "output": "no"})),
            }
        );
        assert_eq!(
            run_event(TurnEvent::Sources(vec![json!({"kind": "terminal"})])),
            RunEvent::Sources(json!([{"kind": "terminal"}]))
        );
    }

    #[test]
    fn rangers_usage_limit_names_its_account_and_says_it_stays() {
        assert_eq!(
            ranger_limit_message(Some("perso"), Some(1_000 + 3_600), 1_000),
            "Ranger's account perso has reached its usage limit (resets in 1 h 00 min). Ranger stays on perso: it does not move to another account."
        );
        assert_eq!(
            ranger_limit_message(None, None, 1_000),
            "Claude Code has reached its usage limit."
        );
    }

    #[test]
    fn a_user_error_stays_one_both_ways_and_others_stay_masked() {
        assert_eq!(
            from_claude(ClaudeError::User("Pick one".into())),
            AssistantError::User("Pick one".into())
        );
        assert_eq!(
            to_claude(AssistantError::internal("/run/x.sock")),
            ClaudeError::Internal("/run/x.sock".into())
        );
        assert_eq!(
            to_claude(AssistantError::Platform("Not on Windows".into())),
            ClaudeError::User("Not on Windows".into())
        );
    }
}
