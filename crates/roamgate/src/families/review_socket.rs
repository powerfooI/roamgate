//! The review family's agent socket in the core: roamgate-review's
//! [`AgentSocket`], served while the core owns the family. What the socket
//! asks of families Bun still owns (the connections' checkouts, the
//! boards, notifications, the agent messenger, conversation mode's holder,
//! prepared launches, and the Claude mod's hub while Bun runs it:
//! families/claude_mod.rs) is the `review.socket` reverse call; the
//! `claude_mod.*` calls of the Integrations page run roamgate-claude's
//! install on the connection's host (`host.run`).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use roamgate_base::env::ProcessEnv;
use roamgate_channel::family::FamilyContext;
use roamgate_channel::protocol::RpcError;
use roamgate_claude::plugin::{ClaudeModAction, claude_mod_host_script, claude_mod_integration};
use roamgate_review::agent_socket::{
    AgentConnection, AgentExchange, AgentSocket, AgentSocketHost, AgentSocketOptions, ClaudeMods,
    Form, HostAsk, HostError, HostFeatures, LOCAL_SOCKET_KEY,
};
use roamgate_review::error::{ReviewError, ReviewResult};
use roamgate_review::service::{BoxFut, ReviewService};
use roamgate_review::storage::review_directory;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// A reverse call's error as the socket answers it: Bun says the status
/// in `data`.
fn host_error(error: RpcError) -> HostError {
    HostError {
        status: error
            .data
            .as_ref()
            .and_then(|data| data.get("status"))
            .and_then(Value::as_u64)
            .and_then(|status| u16::try_from(status).ok()),
        code: error.code,
        message: error.message,
    }
}

/// What the socket asks of Bun.
pub struct ReverseSocketHost {
    pub cx: FamilyContext,
}

impl ReverseSocketHost {
    fn ask<T: DeserializeOwned + Send + 'static>(
        &self,
        op: &'static str,
        args: Value,
    ) -> HostAsk<T> {
        let cx = self.cx.clone();
        Box::pin(async move {
            let answer = cx
                .reverse("review.socket", json!({"op": op, "input": args}))
                .await
                .map_err(host_error)?;
            serde_json::from_value(answer)
                .map_err(|error| HostError::status(format!("unexpected answer: {error}"), 500))
        })
    }
}

impl AgentSocketHost for ReverseSocketHost {
    fn features(&self) -> HostFeatures {
        HostFeatures {
            notify: true,
            workspaces: true,
            reviews: true,
            work: true,
            messages: true,
            claude_start: true,
            holder: true,
            phone: true,
        }
    }

    fn connections(&self) -> HostAsk<Vec<AgentConnection>> {
        let asked: HostAsk<Vec<Value>> = self.ask("connections", json!({}));
        Box::pin(async move {
            Ok(asked
                .await?
                .into_iter()
                .map(|each| {
                    let text = |key: &str| each.get(key).and_then(Value::as_str).map(str::to_owned);
                    AgentConnection {
                        id: text("id").unwrap_or_default(),
                        herdr_socket_path: text("herdrSocketPath"),
                        ssh_host: text("sshHost"),
                        last_steps: each.get("lastSteps") == Some(&Value::Bool(true)),
                    }
                })
                .collect())
        })
    }

    fn read_root(&self, connection_id: &str, path: &str) -> HostAsk<String> {
        self.ask(
            "readRoot",
            json!({"connectionId": connection_id, "path": path}),
        )
    }

    fn read_default_base(&self, connection_id: &str, root: &str) -> HostAsk<String> {
        self.ask(
            "readDefaultBase",
            json!({"connectionId": connection_id, "root": root}),
        )
    }

    fn read_last_step(
        &self,
        connection_id: &str,
        root: &str,
        workspace_id: &str,
    ) -> HostAsk<Option<Value>> {
        self.ask(
            "readLastStep",
            json!({"connectionId": connection_id, "root": root, "workspaceId": workspace_id}),
        )
    }

    fn has_viewers(&self) -> HostAsk<Option<bool>> {
        self.ask("hasViewers", json!({}))
    }

    fn notify(&self, input: Value) -> HostAsk<()> {
        let asked: HostAsk<Value> = self.ask("notify", input);
        Box::pin(async move { asked.await.map(|_| ()) })
    }

    fn script_notify(&self, input: Value) -> HostAsk<()> {
        let asked: HostAsk<Value> = self.ask("scriptNotify", input);
        Box::pin(async move { asked.await.map(|_| ()) })
    }

    fn workspaces(&self, input: Value) -> HostAsk<Value> {
        self.ask("workspaces", input)
    }

    fn reviews(&self, input: Value) -> HostAsk<String> {
        self.ask("reviews", input)
    }

    fn work(&self, input: Value) -> HostAsk<String> {
        self.ask("work", input)
    }

    fn messages_list(&self) -> HostAsk<Vec<Value>> {
        self.ask("messagesList", json!({}))
    }

    fn messages_send(&self, input: Value) -> HostAsk<Value> {
        self.ask("messagesSend", input)
    }

    fn claude_start(&self, input: Value) -> HostAsk<Value> {
        self.ask("claudeStart", input)
    }

    fn launch(&self, input: Value) -> HostAsk<Option<Value>> {
        self.ask("launch", input)
    }

    fn holder_hold(&self, input: Value) -> HostAsk<Value> {
        self.ask("hold", input)
    }

    fn holder_output(&self, input: Value) -> HostAsk<Value> {
        self.ask("holdOutput", input)
    }

    fn holder_handback(&self, input: Value) -> HostAsk<Value> {
        self.ask("handback", input)
    }

    fn holder_fg(&self, input: Value) -> HostAsk<Value> {
        self.ask("fg", input)
    }

    fn phone(&self, input: Value) -> HostAsk<Value> {
        self.ask("phone", input)
    }
}

/// The Claude mod's requests, answered by Bun's hub while it runs there
/// (the core runs it only while it owns review and conversation:
/// families/claude_mod.rs).
pub struct ReverseMods {
    pub cx: FamilyContext,
}

impl ClaudeMods for ReverseMods {
    fn request(
        &self,
        connection_id: String,
        command: String,
        form: Form,
    ) -> BoxFut<ReviewResult<Value>> {
        let cx = self.cx.clone();
        Box::pin(async move {
            cx.reverse(
                "review.socket",
                json!({"op": "mod", "input": {
                    "connectionId": connection_id,
                    "command": command,
                    "form": form.to_value(),
                }}),
            )
            .await
            .map_err(|error| {
                let error = host_error(error);
                ReviewError::status(error.message, error.status.unwrap_or(500))
            })
        })
    }
}

/// The socket while the core owns the family, and the keys it should
/// listen on (`@local`, and each SSH connection Bun forwards to it).
#[derive(Default)]
pub struct Sockets {
    pub socket: Option<AgentSocket>,
    pub wanted: BTreeSet<String>,
    pub listening: BTreeSet<String>,
}

impl Sockets {
    /// Starts the socket on the service just opened.
    pub fn start(&mut self, cx: &FamilyContext, service: ReviewService) {
        self.stop();
        // HOME, USERPROFILE on Windows.
        let home = roamgate_base::paths::DataContext::from_env(&ProcessEnv).home;
        self.socket = Some(AgentSocket::new(AgentSocketOptions {
            service,
            directory: review_directory(&ProcessEnv),
            home,
            host: Arc::new(ReverseSocketHost { cx: cx.clone() }),
            claude_mod: Some(Arc::new(super::claude_mod::SwitchMods {
                reverse: ReverseMods { cx: cx.clone() },
            })),
            // The parity suite's proof that the core served the socket.
            on_exchange: Some(Arc::new(|exchange: &AgentExchange| {
                roamgate_channel::core::note_served(
                    &ProcessEnv,
                    "review",
                    &format!("agent {}", exchange.command),
                );
            })),
        }));
        // Beside Bun's, then moved over its paths in one step: a client
        // reaches Bun's listener or this one, never neither.
        self.sync_at(true);
        self.commit();
    }

    /// Moves the staged sockets over the paths Bun's listen on.
    fn commit(&mut self) {
        let Some(socket) = &self.socket else {
            return;
        };
        for key in &self.listening {
            if let Err(error) = socket.commit(key) {
                tracing::warn!(scope = "review", key = %key, error = %error, "agent socket not taken over");
            }
        }
    }

    /// Listens on the keys wanted, stops the others.
    pub fn sync(&mut self) {
        self.sync_at(false);
    }

    fn sync_at(&mut self, staged: bool) {
        let Some(socket) = &self.socket else {
            return;
        };
        for key in self
            .listening
            .difference(&self.wanted)
            .cloned()
            .collect::<Vec<_>>()
        {
            socket.stop(Some(&key));
            self.listening.remove(&key);
        }
        for key in self
            .wanted
            .difference(&self.listening)
            .cloned()
            .collect::<Vec<_>>()
        {
            let listened = match (key == LOCAL_SOCKET_KEY, staged) {
                (true, false) => socket.install_local(),
                (true, true) => socket.install_local_staged(),
                (false, false) => socket.listen(&key).map(|_| ()),
                (false, true) => socket.listen_staged(&key).map(|_| ()),
            };
            match listened {
                Ok(()) => {
                    if key == LOCAL_SOCKET_KEY {
                        // Roamgate's AGY plugin: installed only if the user asks.
                        let home = roamgate_base::paths::DataContext::from_env(&ProcessEnv).home;
                        if let Err(error) = roamgate_agy::plugin::write_agy_plugin(&home) {
                            tracing::warn!(scope = "review", error = %error, "agy plugin files not written");
                        }
                    }
                    tracing::info!(scope = "review", key = %key, "agent socket listening");
                    self.listening.insert(key);
                }
                Err(error) => {
                    tracing::warn!(scope = "review", key = %key, error = %error, "review agent socket unavailable");
                }
            }
        }
    }

    /// Every listener closed, the well-known link removed when it is ours.
    pub fn stop(&mut self) {
        if let Some(socket) = self.socket.take() {
            socket.stop(None);
        }
        self.listening.clear();
    }
}

pub type SharedSockets = Arc<Mutex<Sockets>>;

/// The ready connection `connection_id` (`connections.ready`'s entry).
async fn ready_connection(cx: &FamilyContext, connection_id: &str) -> Result<Value, RpcError> {
    let ready = cx.reverse("connections.ready", json!({})).await?;
    ready
        .as_array()
        .into_iter()
        .flatten()
        .find(|each| each.get("id").and_then(Value::as_str) == Some(connection_id))
        .cloned()
        .ok_or_else(|| RpcError::new("this connection is not ready"))
}

/// Runs a POSIX shell script on the connection's host: its stdout and
/// stderr, or why it did not run (as a ROAMGATE_SCRIPT_FAILED line).
async fn host_sh(cx: &FamilyContext, connection_id: &str, script: String) -> String {
    match cx
        .reverse(
            "host.run",
            json!({
                "connection_id": connection_id,
                "argv": ["/bin/sh", "-lc", script],
                "timeout_ms": 120_000,
            }),
        )
        .await
    {
        Ok(result) => {
            let text = |key: &str| {
                result
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            };
            format!("{}\n{}", text("stdout"), text("stderr"))
        }
        Err(error) => format!("\nROAMGATE_SCRIPT_FAILED {}", error.message),
    }
}

/// `claude_mod.status|install|uninstall` on a connection's host.
pub async fn claude_mod_call(
    cx: &FamilyContext,
    connection_id: &str,
    action: &str,
) -> Result<Value, RpcError> {
    let action = ClaudeModAction::parse(action)
        .ok_or_else(|| RpcError::with_code("unknown action", "unknown_method"))?;
    let connection = ready_connection(cx, connection_id).await?;
    let sessions = match super::claude_mod::current() {
        Some(hub) => hub.panes(connection_id).len() as i64,
        None => cx
            .reverse("claude_mod.panes", json!({"connection_id": connection_id}))
            .await?
            .as_array()
            .map_or(0, |panes| panes.len() as i64),
    };
    let remote = connection.get("remote_platform").and_then(Value::as_str);
    let unix = match remote {
        Some(platform) => platform != "windows",
        None => !cfg!(windows),
    };
    let connection_id = connection_id.to_owned();
    Ok(claude_mod_integration(action, unix, sessions, |which| {
        let cx = cx.clone();
        let connection_id = connection_id.clone();
        async move {
            let script = claude_mod_host_script(which);
            match cx
                .reverse(
                    "host.run",
                    json!({
                        "connection_id": connection_id,
                        "argv": ["/bin/sh", "-lc", script],
                        "timeout_ms": 120_000,
                    }),
                )
                .await
            {
                Ok(result) => {
                    let text = |key: &str| {
                        result
                            .get(key)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned()
                    };
                    let code = result.get("code").and_then(Value::as_i64);
                    let failed = if code == Some(0) {
                        String::new()
                    } else {
                        format!("ROAMGATE_SCRIPT_FAILED {}", text("stderr"))
                    };
                    format!("{}\n{failed}", text("stdout"))
                }
                Err(error) => format!("\nROAMGATE_SCRIPT_FAILED {}", error.message),
            }
        }
    })
    .await)
}

/// `agy_plugin.status|install|uninstall` on a connection's host: Roamgate's
/// AGY plugin (crates/roamgate-agy/src/plugin.rs). This machine only: the
/// plugin runs this binary's client.
pub async fn agy_plugin_call(
    cx: &FamilyContext,
    connection_id: &str,
    action: &str,
) -> Result<Value, RpcError> {
    use roamgate_agy::plugin::{self, AgyPluginAction};
    let action = AgyPluginAction::parse(action)
        .ok_or_else(|| RpcError::with_code("unknown action", "unknown_method"))?;
    let connection = ready_connection(cx, connection_id).await?;
    if connection
        .get("remote_platform")
        .is_some_and(|p| !p.is_null())
    {
        return Ok(plugin::agy_plugin_unavailable(
            "The AGY plugin runs Roamgate's own client: install it on the machine Roamgate runs on",
        ));
    }
    if cfg!(windows) {
        return Ok(plugin::agy_plugin_unavailable(
            "The AGY plugin needs a Unix host",
        ));
    }
    let home = roamgate_base::paths::DataContext::from_env(&ProcessEnv).home;
    let settings = home.join(roamgate_trust::AGY_SETTINGS);
    let run =
        |which: AgyPluginAction| host_sh(cx, connection_id, plugin::agy_plugin_host_script(which));
    let read_settings = || std::fs::read_to_string(&settings).ok();
    // The rule in AGY's settings, written only if the file is still what
    // was read (the trust feature's write), every other key kept.
    let set_rule = |add: bool| -> Result<(), String> {
        let old = read_settings();
        let new = if add {
            roamgate_agy::permissions::add_permission_allow(
                old.as_deref(),
                plugin::AGY_PERMISSION_RULE,
            )?
        } else {
            plugin::remove_permission_rule(old.as_deref())
        };
        let Some(new) = new else {
            return Ok(());
        };
        let change = roamgate_trust::Write {
            path: settings.to_string_lossy().into_owned(),
            old,
            new,
        };
        match roamgate_trust::local::write(roamgate_trust::Agent::Agy, &change) {
            Ok(true) => Ok(()),
            Ok(false) => Err("AGY's settings.json changed meanwhile; try again".into()),
            Err(error) => Err(error.to_string()),
        }
    };
    let state = |output: &str, reason: Option<String>| {
        plugin::agy_plugin_state(
            output,
            plugin::installed_is_current(&home),
            plugin::has_permission_rule(read_settings().as_deref()),
            reason,
        )
    };
    let before = run(AgyPluginAction::Status).await;
    if action == AgyPluginAction::Status
        || plugin::parse_agy_plugin_host_output(&before).agy.is_none()
    {
        return Ok(state(&before, None));
    }
    if action == AgyPluginAction::Install
        && let Err(error) = plugin::write_agy_plugin(&home)
    {
        return Ok(state(
            &before,
            Some(format!("the plugin's files could not be written: {error}")),
        ));
    }
    let output = run(action).await;
    let mut reason = plugin::agy_plugin_failure(action, &output);
    if reason.is_none()
        && let Err(error) = set_rule(action == AgyPluginAction::Install)
    {
        reason = Some(format!("AGY's settings.json was not changed: {error}"));
    }
    tracing::info!(action = action.as_str(), failed = ?reason, "agy plugin {}", action.as_str());
    Ok(state(&output, reason))
}

/// `maki_integration.status|install|uninstall` on a connection's host:
/// Roamgate's maki integration
/// (crates/roamgate-agent-client/src/maki_integration.rs). This machine
/// only: its MCP server is this binary's client.
pub async fn maki_integration_call(
    cx: &FamilyContext,
    connection_id: &str,
    action: &str,
) -> Result<Value, RpcError> {
    use roamgate_agent_client::maki_integration as maki;
    if !matches!(action, "status" | "install" | "uninstall") {
        return Err(RpcError::with_code("unknown action", "unknown_method"));
    }
    let connection = ready_connection(cx, connection_id).await?;
    if connection
        .get("remote_platform")
        .is_some_and(|p| !p.is_null())
    {
        return Ok(maki::unavailable(
            "The maki integration runs Roamgate's own client: install it on the machine Roamgate runs on",
        ));
    }
    if cfg!(windows) {
        return Ok(maki::unavailable("The maki integration needs a Unix host"));
    }
    let home = roamgate_base::paths::DataContext::from_env(&ProcessEnv).home;
    let dir = maki::config_dir(&home, std::env::var("XDG_CONFIG_HOME").ok().as_deref());
    let version = maki::parse_host_output(&host_sh(cx, connection_id, maki::host_script()).await);
    let files = maki::Files::read(&dir);
    if action == "status" || version.is_none() {
        return Ok(maki::state(version.as_deref(), &files, &home, None));
    }
    let changes = if action == "install" {
        maki::install_changes(&files, &home)
    } else {
        Ok(maki::uninstall_changes(&files))
    };
    let reason = match changes {
        Err(error) => Some(format!("maki's configuration was not changed: {error}")),
        Ok(changes) => changes.iter().find_map(|change| {
            let path = dir.join(change.file);
            let written = match &change.new {
                Some(new) => roamgate_trust::local::write_unchanged(&roamgate_trust::Write {
                    path: path.to_string_lossy().into_owned(),
                    old: change.old.clone(),
                    new: new.clone(),
                }),
                None => match std::fs::read_to_string(&path).ok() == change.old {
                    true => std::fs::remove_file(&path).map(|()| {
                        // The folders it made (the skill's), once empty.
                        let mut parent = path.parent();
                        while let Some(folder) = parent.filter(|folder| *folder != dir.as_path()) {
                            if std::fs::remove_dir(folder).is_err() {
                                break;
                            }
                            parent = folder.parent();
                        }
                        true
                    }),
                    false => Ok(false),
                },
            };
            match written {
                Ok(true) => None,
                Ok(false) => Some(format!(
                    "maki's {} changed meanwhile; try again",
                    change.file
                )),
                Err(error) => Some(format!("maki's {} was not written: {error}", change.file)),
            }
        }),
    };
    tracing::info!(action, failed = ?reason, "maki integration {action}");
    Ok(maki::state(
        version.as_deref(),
        &maki::Files::read(&dir),
        &home,
        reason,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_error_keeps_bun_s_status_and_code() {
        let mut error = RpcError::with_code("no such review", "not_found");
        error.data = Some(json!({"status": 404}));
        assert_eq!(
            host_error(error),
            HostError {
                message: "no such review".into(),
                status: Some(404),
                code: Some("not_found".into()),
            }
        );
        assert_eq!(host_error(RpcError::new("x")).status, None);
    }
}
