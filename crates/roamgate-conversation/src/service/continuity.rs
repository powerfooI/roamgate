//! The service's side of continuity: recording a conversation's events in
//! its work session as they come, and `switch_agent`, which moves the
//! conversation to another agent with one writer at a time.

use std::collections::HashMap;
use std::sync::Mutex;

use roamgate_base::paths::random_uuid;
use serde_json::{Map, Value, json};

use roamgate_agents::subagent_handover::{
    IndexEntry, SubagentSnapshot, SubagentState, handover_dir, index_markdown, transcript_file,
};

use crate::continuity::export::agent_label;
use crate::continuity::{
    BootstrapOptions, CanonicalEventKind, ExternalJob, HandedSubagent, PriorMessage,
    QueuedHandoffMessage, Recovery, SubagentsHandover, WorkSession, conversion_note,
    export_bootstrap, reopen_note, subagent_relaunch_turn,
};
use crate::holder::hold_reply;
use crate::shared::{Obj, lease_str};
use roamgate_agents::session_convert::Transcript;

use super::{Inner, fail, obj_of, sv};

/// The id of the message that gives an agent the history it is switched
/// to: not the user's, so not recorded as theirs.
const BOOTSTRAP_PREFIX: &str = "roamgate-continuation-";

/// How long a switch waits for the outgoing agent's interrupted turn.
const SWITCH_INTERRUPT_WAIT_MS: u64 = 3000;

/// How long a switch waits for the transcript read of a conversation's
/// history from before its work session.
const PRIOR_HISTORY_READ_MS: u64 = 10_000;

/// How long a switch waits for the whole transcript it converts.
const CONVERSION_READ_MS: u64 = 20_000;
/// How long writing the converted session on the pane's host may take.
const CONVERSION_WRITE_MS: u64 = 30_000;

/// How long a switch waits for the outgoing agent's subagents to be read.
const SUBAGENTS_READ_MS: u64 = 20_000;
/// How many of a stopped subagent's last steps its handover tells.
const SUBAGENT_STEPS: usize = 8;

/// A pane's running tool calls: id to (name, input summary).
type RunningTools = HashMap<String, (String, String)>;

/// The incoming agent's session a switch wrote from the conversation.
struct Conversion {
    session_id: String,
    /// Its first message: where the history comes from, and what the
    /// session cannot hold.
    note: String,
    turns: usize,
    left_out: usize,
    path: String,
    source_agent: String,
}

/// The incoming agent's earlier session a switch back to it reopened.
struct Reopened {
    execution_id: String,
    session_id: String,
    /// Its first message: the conversation comes back, what was added.
    note: String,
    /// The messages it held, and those appended.
    held: usize,
    appended: usize,
    path: String,
    bytes: Vec<u8>,
}

/// A converted session the incoming agent was started on, until its
/// first turn ends: should the agent open another one instead (it could
/// not load the one written), the history goes to it as a message.
struct PendingConversion {
    session_id: String,
    fallback_text: String,
    fallback_images: Vec<String>,
}

#[derive(Default)]
pub(crate) struct ContinuityRuntime {
    /// Each pane's running tool calls (name, input summary), for the
    /// record of their results.
    tools: Mutex<HashMap<String, RunningTools>>,
    /// The images of messages sent, by id, until the agent has them (its
    /// replay counts them only).
    images: Mutex<HashMap<String, Vec<String>>>,
    /// Each pane's converted session, until its first turn ends.
    conversions: Mutex<HashMap<String, PendingConversion>>,
}

fn summarize(value: Option<&Value>, max_chars: usize) -> String {
    let raw = match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    let single = raw.replace('\n', " ");
    let mut out: String = single.chars().take(max_chars).collect();
    if single.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The subagents read once the outgoing agent stopped (`after`) over
/// those read before (`before`): the transcripts as they ended, the state
/// as it was before the stop, unless one finished meanwhile (a stop's
/// killing a running one does not make it failed). A subagent first seen
/// after is kept as read.
fn merge_subagents(
    before: Vec<SubagentSnapshot>,
    mut after: Vec<SubagentSnapshot>,
) -> Vec<SubagentSnapshot> {
    let steps = |s: &SubagentSnapshot| {
        s.trajectory
            .get("steps")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let mut out = Vec::with_capacity(before.len().max(after.len()));
    for mut earlier in before {
        if let Some(index) = after.iter().position(|later| later.id == earlier.id) {
            let later = after.remove(index);
            let finished = later.state() == SubagentState::Finished;
            if steps(&later) >= steps(&earlier) {
                earlier.trajectory = later.trajectory;
            }
            if later.source_path.is_some() {
                earlier.source_path = later.source_path;
            }
            if finished {
                earlier.status = later.status;
                earlier.ended_at = later.ended_at.or(earlier.ended_at);
                earlier.summary = later.summary.or(earlier.summary);
            }
        }
        out.push(earlier);
    }
    out.extend(after);
    out
}

/// A subagent as the incoming agent is told it.
fn handed_subagent(subagent: &SubagentSnapshot, transcript_path: Option<String>) -> HandedSubagent {
    let state = subagent.state();
    let finished = state == SubagentState::Finished;
    HandedSubagent {
        id: subagent.id.clone(),
        agent_id: subagent.agent_id.clone(),
        title: subagent.title.clone(),
        kind: subagent.kind.clone(),
        detail: subagent.detail.clone(),
        model: subagent.model(),
        state: state.as_str().to_owned(),
        status: subagent.status.clone(),
        prompt: subagent.prompt().unwrap_or_default(),
        report: if finished {
            subagent.report()
        } else {
            subagent.last_message().or_else(|| subagent.summary.clone())
        },
        progress: if finished {
            Vec::new()
        } else {
            subagent.last_steps(SUBAGENT_STEPS)
        },
        files: subagent.files_touched(),
        transcript_path,
        source_path: subagent.source_path.clone(),
    }
}

fn queue_item(message: &QueuedHandoffMessage) -> Value {
    json!({
        "id": message.id,
        "text": message.text,
        "images": message.images,
        "queued_at": message.queued_at,
    })
}

impl Inner {
    /// Keeps a message's images for its record.
    pub(crate) fn remember_images(&self, id: &str, images: &[String]) {
        if !images.is_empty() {
            self.continuity_rt
                .images
                .lock()
                .unwrap()
                .insert(id.to_owned(), images.to_vec());
        }
    }

    /// The pane's work session, created with its lease's first event.
    pub(crate) fn work_session_id(&self, pane_id: &str) -> Option<String> {
        let _guard = self.lease_lock.lock().unwrap();
        let mut lease = self.lease(pane_id)?;
        if lease_str(&lease, "phase") != Some("conversation") {
            return None;
        }
        if let Some(id) = lease_str(&lease, "work_session_id") {
            return Some(id.to_owned());
        }
        let id = self.continuity.create(
            pane_id,
            lease_str(&lease, "agent").unwrap_or("claude"),
            lease_str(&lease, "session_id").unwrap_or(""),
            lease_str(&lease, "cwd").unwrap_or(""),
        );
        lease.insert("work_session_id".into(), json!(id));
        self.set_lease(lease);
        Some(id)
    }

    /// A conversation that began before its work session (its first
    /// agent still runs it, nothing of before read yet): what it said
    /// then is read from that agent's transcript, as the lease names it,
    /// and kept as the work session's earlier history, so the incoming
    /// agent of the switch gets it. Logged either way.
    async fn import_prior_history(&self, pane_id: &str, ws: &str) {
        let Some((agent, native)) = self.continuity.prior_history_source(ws) else {
            return;
        };
        let Some(read) = self.options.read_messages.clone() else {
            return;
        };
        let read = tokio::time::timeout(
            std::time::Duration::from_millis(PRIOR_HISTORY_READ_MS),
            read(pane_id.to_owned()),
        )
        .await;
        let messages: Vec<PriorMessage> = match read {
            Ok(Ok(Some(messages))) => messages
                .iter()
                .map(|m| PriorMessage {
                    role: sv(m.get("role")).to_owned(),
                    text: sv(m.get("text")).to_owned(),
                    at: sv(m.get("sent_at")).to_owned(),
                })
                .collect(),
            Ok(Ok(None)) => Vec::new(),
            Ok(Err(error)) => {
                self.log(
                    "the conversation's earlier history could not be read",
                    json!({"pane": pane_id, "agent": agent, "why": error}),
                );
                return;
            }
            Err(_) => {
                self.log(
                    "the conversation's earlier history took too long to read",
                    json!({"pane": pane_id, "agent": agent}),
                );
                return;
            }
        };
        let read_count = messages.len();
        let imported = self
            .continuity
            .import_prior_history(ws, &agent, &native, messages);
        self.log(
            "the conversation's earlier history was read for the switch",
            json!({
                "pane": pane_id,
                "agent": agent,
                "native_session_id": native,
                "read": read_count,
                "kept": imported.map_or(0, |(_, kept)| kept),
                "seq": imported.map(|(seq, _)| seq),
            }),
        );
    }

    /// The pane's `!` lines, as the incoming agent of a switch reads them.
    fn external_jobs(&self, pane_id: &str) -> Vec<ExternalJob> {
        self.shell_list(pane_id)
            .into_iter()
            .map(|shell| {
                let status = sv(shell.get("status"));
                let output = [sv(shell.get("stdout")), sv(shell.get("stderr"))]
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                let tail: String = {
                    let chars: Vec<char> = output.chars().collect();
                    chars[chars.len().saturating_sub(300)..].iter().collect()
                };
                ExternalJob {
                    id: sv(shell.get("id")).to_owned(),
                    kind: "shell".into(),
                    label: sv(shell.get("command")).to_owned(),
                    status: if status.is_empty() {
                        "running".into()
                    } else {
                        status.to_owned()
                    },
                    exit_code: shell
                        .get("exit_code")
                        .and_then(Value::as_i64)
                        .map(|code| code as i32),
                    output_tail: (!tail.is_empty()).then_some(tail),
                }
            })
            .collect()
    }

    /// The pane's agent's subagents, read for a switch; none when they
    /// cannot be (logged).
    async fn read_subagents(&self, pane_id: &str) -> Vec<SubagentSnapshot> {
        let Some(read) = self.options.read_subagents.clone() else {
            return Vec::new();
        };
        let read = tokio::time::timeout(
            std::time::Duration::from_millis(SUBAGENTS_READ_MS),
            read(pane_id.to_owned()),
        )
        .await;
        match read {
            Ok(Ok(subagents)) => subagents,
            Ok(Err(error)) => {
                self.log(
                    "the agent's subagents could not be read for the switch",
                    json!({"pane": pane_id, "why": error}),
                );
                Vec::new()
            }
            Err(_) => {
                self.log(
                    "the agent's subagents took too long to read for the switch",
                    json!({"pane": pane_id}),
                );
                Vec::new()
            }
        }
    }

    /// Writes each subagent's whole transcript, and their index, as
    /// readable files on the pane's host, in a handover directory of the
    /// switch next to the converted session (under `target_agent`'s
    /// sessions root): what the incoming agent is told of them.
    async fn hand_over_subagents(
        &self,
        pane_id: &str,
        ws: &str,
        generation: u64,
        from_agent: &str,
        target_agent: &str,
        subagents: &[SubagentSnapshot],
    ) -> SubagentsHandover {
        let mut handover = SubagentsHandover {
            from_agent: from_agent.to_owned(),
            index_path: None,
            subagents: Vec::new(),
        };
        if subagents.is_empty() {
            return handover;
        }
        let write = self.options.write_session.clone();
        let env = self
            .lease(pane_id)
            .and_then(|lease| lease_str(&lease, "session_id").map(str::to_owned))
            .and_then(|session| self.command_of_for(&session, target_agent).ok().flatten())
            .map(|command| command.env)
            .unwrap_or_default();
        let dir = handover_dir(ws, &format!("{generation}-{}", &random_uuid()[..8]));
        let from_name = agent_label(from_agent);
        let write_file = |path: String, text: String| {
            let write = write.clone();
            let env = env.clone();
            async move {
                let write = write?;
                let written = tokio::time::timeout(
                    std::time::Duration::from_millis(CONVERSION_WRITE_MS),
                    write(
                        target_agent.to_owned(),
                        env,
                        path.clone(),
                        text.into_bytes(),
                    ),
                )
                .await;
                match written {
                    Ok(Ok(path)) => Some(path),
                    Ok(Err(error)) => {
                        self.log(
                            "a subagent handover file could not be written",
                            json!({"pane": pane_id, "path": path, "why": error}),
                        );
                        None
                    }
                    Err(_) => {
                        self.log(
                            "a subagent handover file took too long to write",
                            json!({"pane": pane_id, "path": path}),
                        );
                        None
                    }
                }
            }
        };
        let mut written: Vec<Option<String>> = Vec::with_capacity(subagents.len());
        for (n, subagent) in subagents.iter().enumerate() {
            let path = transcript_file(&dir, n, subagent);
            written.push(write_file(path, subagent.transcript_markdown(from_name)).await);
        }
        let entries: Vec<IndexEntry<'_>> = subagents
            .iter()
            .zip(&written)
            .map(|(subagent, path)| IndexEntry {
                subagent,
                transcript: path.as_deref(),
            })
            .collect();
        let index = index_markdown(from_name, agent_label(target_agent), &entries);
        handover.index_path = write_file(format!("{dir}/index.md"), index).await;
        handover.subagents = subagents
            .iter()
            .zip(written)
            .map(|(subagent, path)| handed_subagent(subagent, path))
            .collect();
        self.log(
            "the agent's subagents were handed over",
            json!({
                "pane": pane_id,
                "from": from_agent,
                "to": target_agent,
                "subagents": handover.subagents.len(),
                "running": handover.to_relaunch().count(),
                "index": handover.index_path,
            }),
        );
        handover
    }

    /// The subagents the pane's agent relays as at work that its session
    /// does not have yet (maki stores a subagent with the turn that ran
    /// it), as far as it relayed them.
    fn relayed_subagents(
        &self,
        pane_id: &str,
        stored: &[SubagentSnapshot],
    ) -> Vec<SubagentSnapshot> {
        let Some(session) = self.sessions.lock().unwrap().get(pane_id).cloned() else {
            return Vec::new();
        };
        let tools = self
            .continuity_rt
            .tools
            .lock()
            .unwrap()
            .get(pane_id)
            .cloned()
            .unwrap_or_default();
        session
            .live_subagents()
            .into_iter()
            .filter(|(id, _)| !stored.iter().any(|subagent| &subagent.id == id))
            .filter_map(|(id, trajectory)| {
                // Its title, the `task` call's description.
                let title = tools
                    .get(&id)
                    .and_then(|(_, input)| serde_json::from_str::<Value>(input).ok())
                    .and_then(|input| {
                        input
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let task = json!({"id": id, "kind": "agent", "title": title, "agentId": id,
                    "status": "running"});
                SubagentSnapshot::from_task(task.as_object()?, None, trajectory)
            })
            .collect()
    }

    /// Records the subagents the incoming agent was told to relaunch.
    fn record_relaunched(&self, ws: &str, handover: &SubagentsHandover, to_agent: &str) {
        for subagent in handover.to_relaunch() {
            self.continuity.record_event(
                ws,
                "roamgate",
                CanonicalEventKind::SubagentRelaunched {
                    task_id: subagent.id.clone(),
                    title: subagent.title.clone(),
                    from_agent: handover.from_agent.clone(),
                    to_agent: to_agent.to_owned(),
                    transcript_path: subagent.transcript_path.clone(),
                },
                Some(format!("relaunch:{to_agent}:{}", subagent.id)),
            );
        }
    }

    /// Records what the session says in the pane's work session: the
    /// user's messages once the agent has them, tool calls once they
    /// ended, each turn's answer.
    pub(crate) fn observe_session_event(&self, pane_id: &str, event: &Obj) {
        match sv(event.get("type")) {
            "user" => {
                let uuid = sv(event.get("uuid"));
                if uuid.starts_with(BOOTSTRAP_PREFIX) {
                    return;
                }
                let images = self
                    .continuity_rt
                    .images
                    .lock()
                    .unwrap()
                    .remove(uuid)
                    .unwrap_or_default();
                let Some(id) = self.work_session_id(pane_id) else {
                    return;
                };
                self.continuity.record_event(
                    &id,
                    "user",
                    CanonicalEventKind::UserMessage {
                        text: sv(event.get("text")).to_owned(),
                        images,
                    },
                    (!uuid.is_empty()).then(|| format!("user:{uuid}")),
                );
            }
            "tool_use" => {
                let tool_id = sv(event.get("tool_use_id"));
                if tool_id.is_empty() {
                    return;
                }
                let name = match sv(event.get("name")) {
                    "" => "tool",
                    name => name,
                };
                self.continuity_rt
                    .tools
                    .lock()
                    .unwrap()
                    .entry(pane_id.to_owned())
                    .or_default()
                    .insert(
                        tool_id.to_owned(),
                        (name.to_owned(), summarize(event.get("input"), 240)),
                    );
            }
            "tool_result" => {
                let tool_id = sv(event.get("tool_use_id"));
                if tool_id.is_empty() {
                    return;
                }
                let (name, input_summary) = self
                    .continuity_rt
                    .tools
                    .lock()
                    .unwrap()
                    .get_mut(pane_id)
                    .and_then(|tools| tools.remove(tool_id))
                    .unwrap_or_else(|| ("tool".into(), String::new()));
                let Some(id) = self.work_session_id(pane_id) else {
                    return;
                };
                let agent = self.driver_of(pane_id).protocol.agent().to_owned();
                self.continuity.record_event(
                    &id,
                    &agent,
                    CanonicalEventKind::ToolRecord {
                        tool_call_id: tool_id.to_owned(),
                        name,
                        input_summary,
                        output_summary: summarize(event.get("text"), 400),
                        is_error: event.get("is_error") == Some(&Value::Bool(true)),
                    },
                    Some(format!("tool:{tool_id}")),
                );
            }
            "session" => self.check_conversion_loaded(
                pane_id,
                sv(event.get("session_id")),
                sv(event.get("previous")),
            ),
            "result" => {
                self.continuity_rt
                    .conversions
                    .lock()
                    .unwrap()
                    .remove(pane_id);
                let text = sv(event.get("text"));
                if event.get("is_error") == Some(&Value::Bool(true)) || text.trim().is_empty() {
                    return;
                }
                let Some(id) = self.work_session_id(pane_id) else {
                    return;
                };
                let agent = self.driver_of(pane_id).protocol.agent().to_owned();
                let model = self.session(pane_id).and_then(|s| s.model());
                self.continuity.record_event(
                    &id,
                    &agent,
                    CanonicalEventKind::AssistantMessage {
                        text: text.to_owned(),
                        model,
                    },
                    None,
                );
            }
            _ => {}
        }
    }

    /// The outgoing agent's whole transcript, read once for a switch (to
    /// reopen the incoming agent's earlier session, else to convert it):
    /// its agent and turns; None when it cannot be (logged).
    async fn read_outgoing(
        &self,
        pane_id: &str,
        target_agent: &str,
    ) -> Option<(String, Transcript)> {
        let read = self.options.read_conversation.clone()?;
        let not_read = |why: String| {
            self.log(
                "the conversation was not converted for the switch; it goes as a message",
                json!({"pane": pane_id, "to": target_agent, "why": why}),
            );
        };
        let read = tokio::time::timeout(
            std::time::Duration::from_millis(CONVERSION_READ_MS),
            read(pane_id.to_owned()),
        )
        .await;
        match read {
            Ok(Ok(Some((_, transcript)))) if transcript.turns.is_empty() => {
                not_read("the transcript has no messages".into());
                None
            }
            Ok(Ok(Some(found))) => Some(found),
            Ok(Ok(None)) => {
                not_read("no transcript".into());
                None
            }
            Ok(Err(error)) => {
                not_read(error);
                None
            }
            Err(_) => {
                not_read("the transcript took too long to read".into());
                None
            }
        }
    }

    /// The incoming agent's earlier session of this conversation, the
    /// one it would resume, with what was said since it was left (read
    /// from the outgoing agent's transcript, from the note that opened
    /// the next agent's session on) appended in its own format, so that
    /// it gets its own session back whole rather than a converted copy;
    /// None when it cannot be (no writer, no earlier session, gone or
    /// unreadable, holding less than the conversation had when it was
    /// left, the transcript not reaching back to it, a failed write:
    /// logged), and the switch converts the conversation instead.
    async fn reopen_for_switch(
        &self,
        pane_id: &str,
        snapshot: &WorkSession,
        target_agent: &str,
        outgoing: Option<&(String, Transcript)>,
    ) -> Option<Reopened> {
        use roamgate_agents::session_convert::{WriteContext, append, writer};
        writer(target_agent)?;
        let read = self.options.read_native_session.clone()?;
        self.options.replace_session.as_ref()?;
        let exec = snapshot.latest_resyncable_execution(target_agent)?.clone();
        let not_reopened = |why: String| {
            self.log(
                "the agent's earlier session was not reopened; the conversation is converted instead",
                json!({"pane": pane_id, "to": target_agent, "session": exec.native_session_id, "why": why}),
            );
        };
        let Some((_, transcript)) = outgoing else {
            not_reopened("no transcript".into());
            return None;
        };
        // The switches since it was left, its own first: each sent the
        // next agent a note, carried into every later session.
        let switches = snapshot
            .events
            .iter()
            .filter(|event| {
                event.seq > exec.delivered_through_seq
                    && matches!(event.kind, CanonicalEventKind::BackendSwitch { .. })
            })
            .count();
        let names = [
            target_agent,
            crate::continuity::export::agent_label(target_agent),
        ];
        let Some(at) = transcript.left_at(&names, switches) else {
            not_reopened("the transcript does not reach back to where it was left".into());
            return None;
        };
        let cwd = self
            .lease(pane_id)
            .and_then(|lease| lease_str(&lease, "cwd").map(str::to_owned))
            .unwrap_or_else(|| snapshot.cwd.clone());
        let file = match tokio::time::timeout(
            std::time::Duration::from_millis(CONVERSION_READ_MS),
            read(
                target_agent.to_owned(),
                exec.native_session_id.clone(),
                cwd.clone(),
            ),
        )
        .await
        {
            Ok(Ok(Some(file))) => file,
            Ok(Ok(None)) => {
                not_reopened("the session is gone".into());
                return None;
            }
            Ok(Err(error)) => {
                not_reopened(error);
                return None;
            }
            Err(_) => {
                not_reopened("the session took too long to read".into());
                return None;
            }
        };
        // It must hold what the conversation had when it was left: a
        // session a lossy conversion made does not.
        let had = Transcript {
            turns: transcript.turns[..at].to_vec(),
        }
        .normalized()
        .turns
        .len();
        let holds = file.transcript.clone().normalized().turns.len();
        if holds * 10 < had * 9 {
            not_reopened(format!(
                "the session holds {holds} of the {had} messages the conversation had when it was left"
            ));
            return None;
        }
        let since = Transcript {
            turns: transcript.turns[at..].to_vec(),
        };
        let ctx = WriteContext {
            session_id: exec.native_session_id.clone(),
            cwd,
            now_ms: self.now(),
            model: None,
        };
        let (bytes, appended) = match append(target_agent, &file.bytes, since, &ctx)? {
            Ok(done) => done,
            Err(error) => {
                not_reopened(error);
                return None;
            }
        };
        if bytes.len() > roamgate_agents::session_convert::MAX_SESSION_BYTES {
            not_reopened("the appended session exceeds the native session size limit".into());
            return None;
        }
        Some(Reopened {
            execution_id: exec.id,
            session_id: exec.native_session_id,
            note: reopen_note(snapshot, appended),
            held: holds,
            appended,
            path: file.path,
            bytes,
        })
    }

    /// The conversation written as a new session of `target_agent`'s on
    /// the pane's host (the outgoing agent's whole transcript, converted
    /// by [`roamgate_agents::session_convert`]), with the note its first
    /// message is; None when it cannot be (no writer for the agent, no
    /// transcript, a failed read or write: logged), and the switch tells
    /// the history in a message instead.
    async fn convert_for_switch(
        &self,
        pane_id: &str,
        snapshot: &WorkSession,
        target_agent: &str,
        outgoing: Option<(String, Transcript)>,
    ) -> Option<Conversion> {
        use roamgate_agents::session_convert::{WriteContext, convert, writer};
        let writer = writer(target_agent)?;
        let write = self.options.write_session.clone()?;
        let (source_agent, transcript) = outgoing?;
        let lease = self.lease(pane_id)?;
        let source_session = lease_str(&lease, "session_id").unwrap_or("").to_owned();
        let cwd = lease_str(&lease, "cwd").unwrap_or("").to_owned();
        let not_converted = |why: String| {
            self.log(
                "the conversation was not converted for the switch; it goes as a message",
                json!({"pane": pane_id, "to": target_agent, "why": why}),
            );
        };
        let now = self.now();
        let session_id = writer.new_session_id(now);
        let env = self
            .command_of_for(&session_id, target_agent)
            .ok()
            .flatten()
            .map(|command| command.env)
            .unwrap_or_default();
        let ctx = WriteContext {
            session_id: session_id.clone(),
            cwd,
            now_ms: now,
            model: None,
        };
        let native = match convert(target_agent, transcript, &ctx)? {
            Ok(native) => native,
            Err(error) => {
                not_converted(error);
                return None;
            }
        };
        let written = tokio::time::timeout(
            std::time::Duration::from_millis(CONVERSION_WRITE_MS),
            write(
                target_agent.to_owned(),
                env.clone(),
                native.relative_path.clone(),
                native.bytes,
            ),
        )
        .await;
        let path = match written {
            Ok(Ok(path)) => path,
            Ok(Err(error)) => {
                not_converted(error);
                return None;
            }
            Err(_) => {
                not_converted("writing the session took too long".into());
                return None;
            }
        };
        // What did not fit, whole in a file beside it, for the agent to
        // read.
        let mut earlier = None;
        if !native.left_out.is_empty() {
            let text = roamgate_agents::session_convert::left_out_markdown(
                &native.left_out,
                &format!(
                    "{} session {source_session}",
                    crate::continuity::export::agent_label(&source_agent)
                ),
            );
            match write(
                target_agent.to_owned(),
                env.clone(),
                format!("{}.earlier.md", native.relative_path),
                text.into_bytes(),
            )
            .await
            {
                Ok(path) => earlier = Some(path),
                Err(error) => self.log(
                    "the turns a converted session left out were not written",
                    json!({"pane": pane_id, "to": target_agent, "why": error}),
                ),
            }
        }
        let note = conversion_note(
            snapshot,
            &native.left_out,
            (&source_agent, &source_session),
            earlier.as_deref(),
        );
        Some(Conversion {
            session_id,
            note,
            turns: native.turns,
            left_out: native.left_out.len(),
            path,
            source_agent,
        })
    }

    /// The agent of a pane started on a converted session named another
    /// one (`session_id`, it opened a new session instead of loading
    /// `previous`): the history goes to it as a message, as when nothing
    /// is converted.
    fn check_conversion_loaded(&self, pane_id: &str, session_id: &str, previous: &str) {
        let pending = {
            let mut conversions = self.continuity_rt.conversions.lock().unwrap();
            match conversions.get(pane_id) {
                Some(pending)
                    if pending.session_id == previous && pending.session_id != session_id =>
                {
                    conversions.remove(pane_id)
                }
                _ => None,
            }
        };
        let Some(pending) = pending else {
            return;
        };
        self.log(
            "the agent did not load the converted session; the history goes as a message",
            json!({"pane": pane_id, "written": pending.session_id, "opened": session_id}),
        );
        let Some(session) = self.session(pane_id) else {
            return;
        };
        let id = format!("{BOOTSTRAP_PREFIX}{}", &random_uuid()[..8]);
        tokio::spawn(async move {
            let _ = session
                .send(&pending.fallback_text, pending.fallback_images, Some(id))
                .await;
        });
    }

    /// Keeps a message sent while the pane's agent is being switched, for
    /// the incoming agent; None when no switch runs.
    pub(crate) fn queue_during_switch(
        &self,
        pane_id: &str,
        text: &str,
        images: &[String],
        uuid: Option<String>,
    ) -> Option<Value> {
        let lease = self.lease(pane_id)?;
        lease.get("handoff_phase")?;
        let ws = lease_str(&lease, "work_session_id")?;
        let id = uuid.unwrap_or_else(random_uuid);
        let message = QueuedHandoffMessage {
            id: id.clone(),
            text: text.to_owned(),
            images: images.to_vec(),
            queued_at: self.iso_now(),
        };
        self.continuity
            .queue_during_handoff(ws, message)
            .then(|| json!({"status": "queued", "id": id}))
    }

    /// `agent_chat.state`'s work session fields.
    pub(crate) fn populate_continuity_state(&self, pane_id: &str, state: &mut Map<String, Value>) {
        let Some(lease) = self.lease(pane_id) else {
            return;
        };
        if let Some(id) = lease_str(&lease, "work_session_id") {
            state.insert("work_session_id".into(), json!(id));
        }
        if let Some(phase) = lease_str(&lease, "handoff_phase") {
            state.insert("handoff_phase".into(), json!(phase));
        }
    }

    fn set_lease_handoff_phase(&self, pane_id: &str, phase: Option<&str>) {
        let _guard = self.lease_lock.lock().unwrap();
        let Some(mut lease) = self.lease(pane_id) else {
            return;
        };
        match phase {
            Some(phase) => {
                lease.insert("handoff_phase".into(), json!(phase));
            }
            None => {
                lease.shift_remove("handoff_phase");
            }
        }
        self.set_lease(lease);
    }

    /// Gives messages back to the pane's lease queue: they go out with the
    /// next process.
    fn requeue(&self, pane_id: &str, first: Option<Value>, messages: &[QueuedHandoffMessage]) {
        if first.is_none() && messages.is_empty() {
            return;
        }
        let _guard = self.lease_lock.lock().unwrap();
        let Some(mut lease) = self.lease(pane_id) else {
            return;
        };
        let mut queue: Vec<Value> = first.into_iter().collect();
        queue.extend(messages.iter().map(queue_item));
        if let Some(Value::Array(earlier)) = lease.get("queue") {
            queue.extend(earlier.iter().cloned());
        }
        lease.insert("queue".into(), Value::Array(queue));
        self.set_lease(lease);
    }

    /// Ends the switches a restart cut short, before any process starts:
    /// one agent writes. Then forgets the work sessions no lease names.
    pub(crate) fn recover_switches(&self) {
        let mut used = Vec::new();
        for lease in self.options.leases.all() {
            let Some(id) = lease_str(&lease, "work_session_id").map(str::to_owned) else {
                continue;
            };
            used.push(id.clone());
            let pane = lease_str(&lease, "pane_id").unwrap_or("").to_owned();
            let agent = self.driver_of(&pane).protocol.agent().to_owned();
            let Some(recovery) = self.continuity.recover(&id, &agent) else {
                if lease.contains_key("handoff_phase") {
                    self.set_lease_handoff_phase(&pane, None);
                }
                continue;
            };
            self.set_lease_handoff_phase(&pane, None);
            match recovery {
                Recovery::RolledBack { phase, queued } => {
                    self.log(
                        "a switch to another agent was cut short; the conversation stays",
                        json!({"pane": pane, "phase": phase.as_str(), "agent": agent}),
                    );
                    self.requeue(&pane, None, &queued);
                }
                Recovery::Finished { queued } => {
                    self.log(
                        "a switch to another agent was cut short once it had moved; it is finished",
                        json!({"pane": pane, "agent": agent}),
                    );
                    // Whether the agent got the history is not known: it
                    // gets it again, first.
                    let bootstrap = self.continuity.read_with(&id, |session| {
                        let mut previous = session.clone();
                        if let Some(from) =
                            session
                                .events
                                .iter()
                                .rev()
                                .find_map(|event| match &event.kind {
                                    CanonicalEventKind::BackendSwitch { from_agent, .. } => {
                                        Some(from_agent.clone())
                                    }
                                    _ => None,
                                })
                        {
                            previous.active_agent = from;
                        }
                        export_bootstrap(
                            &previous,
                            &agent,
                            &BootstrapOptions {
                                force_fresh_native_session: true,
                                ..BootstrapOptions::default()
                            },
                        )
                    });
                    let first = bootstrap.map(|package| {
                        json!({
                            "id": format!("{BOOTSTRAP_PREFIX}{}", &random_uuid()[..8]),
                            "text": package.prompt_text,
                            "images": package.images,
                            "queued_at": self.iso_now(),
                        })
                    });
                    // The subagents that ran, unless they were relaunched
                    // before the restart.
                    let relaunch = self
                        .continuity
                        .read_with(&id, |session| {
                            let handover = &session.checkpoint.subagents;
                            let relaunched = handover.to_relaunch().all(|subagent| {
                                session.events.iter().any(|event| {
                                    matches!(
                                        &event.kind,
                                        CanonicalEventKind::SubagentRelaunched { task_id, to_agent, .. }
                                            if *task_id == subagent.id && *to_agent == agent
                                    )
                                })
                            });
                            (!relaunched)
                                .then(|| subagent_relaunch_turn(handover, &agent))
                                .flatten()
                                .map(|text| (text, handover.clone()))
                        })
                        .flatten();
                    let mut queued = queued;
                    if let Some((text, handover)) = relaunch {
                        queued.insert(
                            0,
                            QueuedHandoffMessage {
                                id: format!("{BOOTSTRAP_PREFIX}subagents-{}", &random_uuid()[..8]),
                                text,
                                images: Vec::new(),
                                queued_at: self.iso_now(),
                            },
                        );
                        self.record_relaunched(&id, &handover, &agent);
                    }
                    self.requeue(&pane, first, &queued);
                }
            }
        }
        self.continuity.remove_unused(&used);
    }

    /// Moves an owned conversation to another agent (`switch_agent`):
    /// the outgoing agent is stopped (its turn interrupted, what it cut
    /// off recorded), the lease names the incoming one, which is given the
    /// history it has not seen, then the messages sent meanwhile.
    pub(crate) async fn switch_agent(
        &self,
        pane_id: &str,
        target_agent: &str,
        reason: &str,
        fresh_session: bool,
    ) -> Value {
        if self.closed() {
            return fail("The connection is closing");
        }
        let Some(lease) = self.lease(pane_id) else {
            return fail("Conversation mode does not own this pane");
        };
        let from_agent = self.driver_of(pane_id).protocol.agent().to_owned();
        if lease_str(&lease, "phase") != Some("conversation") || self.handover.running(pane_id) {
            let text = "This session is being handed over; try again shortly".to_owned();
            return self.switch_refused(pane_id, &from_agent, target_agent, reason, text, false);
        }
        if !self
            .options
            .drivers
            .all()
            .iter()
            .any(|d| d.protocol.agent() == target_agent)
        {
            let text = format!("Conversation mode cannot drive {target_agent}");
            return self.switch_refused(pane_id, &from_agent, target_agent, reason, text, false);
        }
        let Some(ws) = self.work_session_id(pane_id) else {
            return fail("Conversation mode does not own this pane");
        };
        if from_agent == target_agent {
            return json!({
                "ok": true,
                "unchanged": true,
                "agent": target_agent,
                "work_session_id": ws,
                "session_id": lease_str(&lease, "session_id"),
            });
        }
        // An agent the host does not have is refused before the running
        // one is stopped.
        // The host is asked again: a "missing" kept from earlier may be
        // out of date (the user installed it since).
        if let Some(super::agents::Probe::Missing { looked }) =
            self.agent_probe(pane_id, target_agent, true).await
        {
            let text = self.not_installed_text(target_agent, &from_agent, &looked);
            return self.switch_refused(pane_id, &from_agent, target_agent, reason, text, true);
        }

        // Running -> Quiescing: the outgoing agent stops.
        let generation = match self.continuity.begin_quiescing(&ws, target_agent, reason) {
            Ok(generation) => generation,
            Err(error) => return fail(error),
        };
        self.set_lease_handoff_phase(pane_id, Some("quiescing"));
        // Its subagents, as they stand before it stops (stopping it ends
        // them): the incoming agent is told each one, and relaunches
        // those that ran.
        let mut subagents_before = self.read_subagents(pane_id).await;
        let relayed = self.relayed_subagents(pane_id, &subagents_before);
        subagents_before.extend(relayed);
        let relaunching: Vec<String> = subagents_before
            .iter()
            .filter(|s| s.state() == SubagentState::Running)
            .map(|s| s.id.clone())
            .collect();
        let mut resync_safe = true;
        let outgoing = self.sessions.lock().unwrap().remove(pane_id);
        if let Some(old) = outgoing {
            let running: Vec<String> = strings(old.state().get("running_tools"));
            if old.busy() {
                let _ = old.interrupt().await;
                if !old.wait_for_result(SWITCH_INTERRUPT_WAIT_MS).await {
                    resync_safe = false;
                }
            }
            for tool_id in running {
                if relaunching.contains(&tool_id) {
                    // A running subagent's call: relaunched, not uncertain.
                    self.continuity_rt
                        .tools
                        .lock()
                        .unwrap()
                        .get_mut(pane_id)
                        .and_then(|tools| tools.remove(&tool_id));
                    continue;
                }
                let (name, input) = self
                    .continuity_rt
                    .tools
                    .lock()
                    .unwrap()
                    .get_mut(pane_id)
                    .and_then(|tools| tools.remove(&tool_id))
                    .unwrap_or_else(|| ("tool".into(), String::new()));
                self.continuity.record_event(
                    &ws,
                    &from_agent,
                    CanonicalEventKind::UncertainAction {
                        tool_call_id: Some(tool_id.clone()),
                        summary: format!("{name} ({input})"),
                        name,
                    },
                    Some(format!("uncertain:{tool_id}")),
                );
            }
            // What waited in its queue goes to the incoming agent, once.
            for item in old.take_queue() {
                self.continuity.queue_during_handoff(
                    &ws,
                    QueuedHandoffMessage {
                        id: sv(item.get("id")).to_owned(),
                        text: sv(item.get("text")).to_owned(),
                        images: strings(item.get("images")),
                        queued_at: sv(item.get("queued_at")).to_owned(),
                    },
                );
            }
            self.save_queue(pane_id, Vec::new());
            if !old.stop().await {
                resync_safe = false;
            }
            old.dispose(false);
        }
        self.continuity_rt.tools.lock().unwrap().remove(pane_id);
        // Its transcript is whole now: what it said before the work
        // session is kept for the incoming agent.
        self.import_prior_history(pane_id, &ws).await;
        // Their transcripts as they ended.
        let subagents = if subagents_before.is_empty() {
            Vec::new()
        } else {
            merge_subagents(subagents_before, self.read_subagents(pane_id).await)
        };

        // Quiescing -> Checkpointed.
        let snapshot = match self.continuity.mark_checkpointed(
            &ws,
            generation,
            resync_safe,
            self.external_jobs(pane_id),
        ) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let queued = self.continuity.abort_switch(&ws, generation);
                self.set_lease_handoff_phase(pane_id, None);
                self.requeue(pane_id, None, &queued);
                return fail(error);
            }
        };
        self.set_lease_handoff_phase(pane_id, Some("checkpointed"));
        let snapshot = if subagents.is_empty() {
            snapshot
        } else {
            let handover = self
                .hand_over_subagents(
                    pane_id,
                    &ws,
                    generation,
                    &from_agent,
                    target_agent,
                    &subagents,
                )
                .await;
            match self
                .continuity
                .set_checkpoint_subagents(&ws, generation, handover)
            {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    let queued = self.continuity.abort_switch(&ws, generation);
                    self.set_lease_handoff_phase(pane_id, None);
                    self.requeue(pane_id, None, &queued);
                    return fail(error);
                }
            }
        };

        // Checkpointed -> StartingReplacement: the lease names the
        // incoming agent, its terminal flags dropped (the outgoing
        // agent's).
        let bootstrap = export_bootstrap(
            &snapshot,
            target_agent,
            &BootstrapOptions {
                force_fresh_native_session: fresh_session,
                ..BootstrapOptions::default()
            },
        );
        // The incoming agent's earlier session of this conversation,
        // reopened with what was said since appended; else the history
        // as a new session of its own, where it can be written: it
        // resumes that, told only what it cannot hold.
        let outgoing = self.read_outgoing(pane_id, target_agent).await;
        let mut reopened = if fresh_session {
            None
        } else {
            self.reopen_for_switch(pane_id, &snapshot, target_agent, outgoing.as_ref())
                .await
        };
        let conversion = match reopened {
            Some(_) => None,
            None => {
                self.convert_for_switch(pane_id, &snapshot, target_agent, outgoing)
                    .await
            }
        };
        let (native, reused_execution) = match (&reopened, &conversion) {
            (Some(reopened), _) => (
                reopened.session_id.clone(),
                Some(reopened.execution_id.clone()),
            ),
            (None, Some(conversion)) => (conversion.session_id.clone(), None),
            (None, None) => (
                bootstrap
                    .reused_native_session_id
                    .clone()
                    .unwrap_or_else(|| {
                        self.options
                            .drivers
                            .of(Some(target_agent))
                            .protocol
                            .new_session_id()
                    }),
                bootstrap.reused_execution_id.clone(),
            ),
        };
        if let Err(error) = self.continuity.begin_starting_replacement(
            &ws,
            generation,
            &native,
            reused_execution.as_deref(),
        ) {
            let queued = self.continuity.abort_switch(&ws, generation);
            self.set_lease_handoff_phase(pane_id, None);
            self.requeue(pane_id, None, &queued);
            return fail(error);
        }
        // Persist the replacement reservation first. A crash or failure
        // with the outgoing lease still active marks this reused execution
        // unsafe to append to again.
        if let Some(reopened) = reopened.as_mut() {
            let replace = self
                .options
                .replace_session
                .as_ref()
                .expect("reopen checked writer");
            let result = match self.continuity.save_replacement(&ws, generation) {
                Ok(()) => match tokio::time::timeout(
                    std::time::Duration::from_millis(CONVERSION_WRITE_MS),
                    replace(reopened.path.clone(), std::mem::take(&mut reopened.bytes)),
                )
                .await
                {
                    Ok(result) => result.map(|_| ()),
                    Err(_) => Err("writing the session took too long".into()),
                },
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                let queued = self.continuity.abort_switch(&ws, generation);
                self.set_lease_handoff_phase(pane_id, None);
                self.requeue(pane_id, None, &queued);
                let detail = self.start_failure_text(target_agent, &from_agent, &error);
                return self.switch_refused(
                    pane_id,
                    &from_agent,
                    target_agent,
                    reason,
                    detail,
                    false,
                );
            }
        }
        let previous = {
            let _guard = self.lease_lock.lock().unwrap();
            let Some(previous) = self.lease(pane_id) else {
                drop(_guard);
                self.continuity.abort_switch(&ws, generation);
                return fail("Conversation mode does not own this pane any more");
            };
            let mut next = previous.clone();
            next.insert("agent".into(), json!(target_agent));
            next.insert("session_id".into(), json!(native));
            next.insert("handoff_phase".into(), json!("starting_replacement"));
            // The usage limit the outgoing agent's provider stopped it on
            // is not the incoming one's.
            for key in ["asleep_at", "interrupted", "holder", "limit_stop"] {
                next.shift_remove(key);
            }
            // Each agent keeps its own terminal flags.
            let mut kept = match next.shift_remove("agent_terminal_args") {
                Some(Value::Object(kept)) => kept,
                _ => Map::new(),
            };
            if let Some(args) = next.shift_remove("terminal_args") {
                kept.insert(from_agent.clone(), args);
            }
            if let Some(args) = kept.remove(target_agent) {
                next.insert("terminal_args".into(), args);
            }
            if !kept.is_empty() {
                next.insert("agent_terminal_args".into(), Value::Object(kept));
            }
            self.set_lease(next);
            previous
        };
        self.holders.send(pane_id, &hold_reply(&native));

        let replacement = match self.session_for(pane_id) {
            Ok(session) => session,
            Err(error) => {
                self.roll_back_switch(pane_id, &ws, generation, previous);
                return fail(error);
            }
        };
        let bootstrap_id = format!("{BOOTSTRAP_PREFIX}{}", &random_uuid()[..8]);
        let written = match (&reopened, &conversion) {
            (Some(reopened), _) => Some((reopened.session_id.clone(), reopened.note.clone())),
            (None, Some(conversion)) => {
                Some((conversion.session_id.clone(), conversion.note.clone()))
            }
            (None, None) => None,
        };
        let (first_text, first_images) = match written {
            Some((session_id, note)) => {
                // Should the agent not load it, the history as a message.
                let fallback = export_bootstrap(
                    &snapshot,
                    target_agent,
                    &BootstrapOptions {
                        force_fresh_native_session: true,
                        ..BootstrapOptions::default()
                    },
                );
                self.continuity_rt.conversions.lock().unwrap().insert(
                    pane_id.to_owned(),
                    PendingConversion {
                        session_id,
                        fallback_text: fallback.prompt_text,
                        fallback_images: fallback.images,
                    },
                );
                (note, Vec::new())
            }
            None => (bootstrap.prompt_text.clone(), bootstrap.images.clone()),
        };
        if let Err(error) = replacement
            .send(&first_text, first_images, Some(bootstrap_id))
            .await
        {
            self.continuity_rt
                .conversions
                .lock()
                .unwrap()
                .remove(pane_id);
            self.sessions.lock().unwrap().remove(pane_id);
            replacement.dispose(false);
            self.roll_back_switch(pane_id, &ws, generation, previous);
            let program = self.agent_program(pane_id, target_agent);
            let missing = if super::agents::refusal_says_missing(&error, &program) {
                self.missing_start_text(pane_id, target_agent, &from_agent)
                    .await
            } else {
                None
            };
            let not_installed = missing.is_some();
            let text = missing
                .unwrap_or_else(|| self.start_failure_text(target_agent, &from_agent, &error));
            return self.switch_refused(
                pane_id,
                &from_agent,
                target_agent,
                reason,
                text,
                not_installed,
            );
        }
        // The subagents that ran start again right away, the incoming
        // agent's own, from where they stopped.
        if let Some(relaunch) = subagent_relaunch_turn(&snapshot.checkpoint.subagents, target_agent)
        {
            let id = format!("{BOOTSTRAP_PREFIX}subagents-{}", &random_uuid()[..8]);
            match replacement.send(&relaunch, Vec::new(), Some(id)).await {
                Ok(_) => self.record_relaunched(&ws, &snapshot.checkpoint.subagents, target_agent),
                Err(error) => {
                    self.log(
                        "the subagents' relaunch could not be sent",
                        json!({"pane": pane_id, "to": target_agent, "why": error}),
                    );
                    for subagent in snapshot.checkpoint.subagents.to_relaunch() {
                        self.continuity.record_event(
                            &ws,
                            &from_agent,
                            CanonicalEventKind::UncertainAction {
                                tool_call_id: Some(subagent.id.clone()),
                                name: "subagent".into(),
                                summary: format!("subagent \"{}\"", subagent.title),
                            },
                            Some(format!("uncertain:{}", subagent.id)),
                        );
                    }
                }
            }
        }
        // What was sent so far goes now, behind the history.
        for queued in self.continuity.take_handoff_queue(&ws) {
            self.remember_images(&queued.id, &queued.images);
            let _ = replacement
                .send(&queued.text, queued.images, Some(queued.id))
                .await;
        }

        // StartingReplacement -> Running.
        let (updated, late) = match self.continuity.finish_switch(&ws, generation) {
            Ok(done) => done,
            Err(error) => {
                self.set_lease_handoff_phase(pane_id, None);
                return fail(error);
            }
        };
        self.set_lease_handoff_phase(pane_id, None);
        for queued in late {
            self.remember_images(&queued.id, &queued.images);
            let _ = replacement
                .send(&queued.text, queued.images, Some(queued.id))
                .await;
        }
        // The session the lease named for the incoming agent before its
        // first message: none for an agent that names its own sessions,
        // which it may do before this answers (the state says it then).
        let session_id = (native != crate::driver::UNNAMED_SESSION_ID).then_some(native);
        let reused = reused_execution.is_some();
        let (from_seq, through_seq) = match (&reopened, &conversion) {
            (None, Some(_)) => (1, bootstrap.through_seq),
            _ => (bootstrap.from_seq, bootstrap.through_seq),
        };
        match (&reopened, &conversion) {
            (Some(reopened), _) => self.log(
                "conversation moved to another agent",
                json!({
                    "pane": pane_id,
                    "from": from_agent,
                    "to": target_agent,
                    "reason": reason,
                    "reopened": true,
                    "path": reopened.path,
                    "held": reopened.held,
                    "appended": reopened.appended,
                    "bytes": reopened.note.len(),
                    "through_seq": through_seq,
                }),
            ),
            (None, Some(conversion)) => self.log(
                "conversation moved to another agent",
                json!({
                    "pane": pane_id,
                    "from": from_agent,
                    "to": target_agent,
                    "reason": reason,
                    "converted": true,
                    "source": conversion.source_agent,
                    "path": conversion.path,
                    "turns": conversion.turns,
                    "left_out": conversion.left_out,
                    "bytes": conversion.note.len(),
                    "through_seq": through_seq,
                }),
            ),
            (None, None) => self.log(
                "conversation moved to another agent",
                json!({
                    "pane": pane_id,
                    "from": from_agent,
                    "to": target_agent,
                    "reason": reason,
                    "converted": false,
                    "from_seq": from_seq,
                    "through_seq": through_seq,
                    "reused": reused,
                    "bytes": bootstrap.prompt_text.len(),
                    "compacted": bootstrap.compacted,
                    "prior_messages": bootstrap.prior_messages,
                    "prior_condensed": bootstrap.prior_condensed,
                }),
            ),
        }
        self.emit_lease(pane_id);
        self.emit(
            pane_id,
            obj_of(json!({
                "type": "backend_switched",
                "from_agent": from_agent,
                "to_agent": target_agent,
                "work_session_id": ws,
                "session_id": session_id,
                "reason": reason,
                "capabilities": self.options.drivers.of(Some(target_agent)).protocol.capabilities(),
                "at": self.iso_now(),
            })),
        );
        self.report(pane_id, "working");
        json!({
            "ok": true,
            "work_session_id": ws,
            "from_agent": from_agent,
            "agent": target_agent,
            "session_id": session_id,
            "checkpoint_version": updated.checkpoint.version,
            "from_seq": from_seq,
            "through_seq": through_seq,
            "reused_session": reused,
        })
    }

    /// The incoming agent did not start: the lease is the outgoing
    /// agent's again, and what was sent meanwhile waits for it.
    fn roll_back_switch(&self, pane_id: &str, ws: &str, generation: u64, mut previous: Obj) {
        let queued = self.continuity.abort_switch(ws, generation);
        {
            let _guard = self.lease_lock.lock().unwrap();
            previous.shift_remove("handoff_phase");
            self.set_lease(previous);
        }
        self.requeue(pane_id, None, &queued);
        self.emit_lease(pane_id);
    }

    /// A switch that did not happen: said once, plainly, and logged; the
    /// conversation stays on `from_agent`. `not_installed`: the host does
    /// not have the agent (the fallback does not ask again).
    fn switch_refused(
        &self,
        pane_id: &str,
        from_agent: &str,
        target_agent: &str,
        reason: &str,
        text: String,
        not_installed: bool,
    ) -> Value {
        self.log(
            "the conversation did not move to another agent",
            json!({
                "pane": pane_id,
                "from": from_agent,
                "to": target_agent,
                "reason": reason,
                "why": text,
            }),
        );
        let mut answer = fail(text);
        if not_installed {
            answer["not_installed"] = json!(true);
        }
        answer
    }

    /// What a switch whose agent did not start says: the start's own
    /// words, without the holder's "<program> did not start: ".
    fn start_failure_text(&self, target_agent: &str, from_agent: &str, error: &str) -> String {
        let name = self
            .options
            .drivers
            .of(Some(target_agent))
            .protocol
            .display_name();
        let staying = self
            .options
            .drivers
            .of(Some(from_agent))
            .protocol
            .display_name();
        let why = error
            .split_once(" did not start: ")
            .map_or(error, |(_, why)| why)
            .trim();
        format!(
            "{name} did not start on {} ({why}); staying on {staying}",
            self.host_label()
        )
    }
}
