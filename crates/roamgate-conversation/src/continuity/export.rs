//! What the incoming agent of a switch is told: the work session's
//! checkpoint and the events its native session has not seen, as one
//! message in a `<roamgate-continuation>` block (the chat shows it as a
//! one-line notice, shared/injectedMessage.ts).

use roamgate_agents::shared::injected::CONTINUATION_TAG;

use crate::continuity::model::{CanonicalEvent, CanonicalEventKind, PriorMessage, WorkSession};

/// How much of the history goes in, in characters: past it, the oldest
/// missing events are left out and the agent told where they are.
pub const DEFAULT_BOOTSTRAP_BUDGET_CHARS: usize = 32_000;

#[derive(Clone, Debug)]
pub struct BootstrapOptions {
    pub budget_chars: usize,
    /// A new native session even where the agent's last one could be
    /// resumed.
    pub force_fresh_native_session: bool,
}

impl Default for BootstrapOptions {
    fn default() -> Self {
        Self {
            budget_chars: DEFAULT_BOOTSTRAP_BUDGET_CHARS,
            force_fresh_native_session: false,
        }
    }
}

/// The incoming agent's first message, and where it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootstrapPackage {
    pub prompt_text: String,
    /// The images of the events it carries, sent with it.
    pub images: Vec<String>,
    /// The events it carries: `from_seq..=through_seq` (`from_seq` past
    /// `through_seq` when there are none).
    pub from_seq: u64,
    pub through_seq: u64,
    /// The agent's earlier native session it resumes, if any.
    pub reused_execution_id: Option<String>,
    pub reused_native_session_id: Option<String>,
    /// Older events were left out for the budget.
    pub compacted: bool,
    /// The messages from before the work session it carries in full, and
    /// those it only outlines or leaves out.
    pub prior_messages: usize,
    pub prior_condensed: usize,
}

/// The name an actor goes by in the history.
pub fn agent_label(agent: &str) -> &str {
    match agent {
        "claude" => "Claude",
        "agy" => "AGY",
        "maki" => "Maki",
        "codex" => "Codex",
        "user" => "User",
        "roamgate" => "Roamgate",
        other => other,
    }
}

fn format_event(event: &CanonicalEvent) -> String {
    let seq = event.seq;
    let who = agent_label(&event.actor);
    match &event.kind {
        CanonicalEventKind::UserMessage { text, images } if images.is_empty() => {
            format!("[#{seq}] {who}: {text}")
        }
        CanonicalEventKind::UserMessage { text, images } => format!(
            "[#{seq}] {who}: {text} (attachments: {})",
            images.join(", ")
        ),
        CanonicalEventKind::AssistantMessage {
            text,
            model: Some(model),
        } if !model.is_empty() => format!("[#{seq}] {who} ({model}): {text}"),
        CanonicalEventKind::AssistantMessage { text, .. } => format!("[#{seq}] {who}: {text}"),
        CanonicalEventKind::ToolRecord {
            tool_call_id,
            name,
            input_summary,
            output_summary,
            is_error,
        } => format!(
            "[#{seq}] {who} ran {name} (id={tool_call_id}, {}; already done, not to run again)\n  input: {input_summary}\n  result: {output_summary}",
            if *is_error { "failed" } else { "ok" }
        ),
        CanonicalEventKind::BackendSwitch {
            from_agent,
            to_agent,
            reason,
            ..
        } => format!(
            "[#{seq}] Switched from {} to {} ({reason})",
            agent_label(from_agent),
            agent_label(to_agent)
        ),
        CanonicalEventKind::UncertainAction {
            tool_call_id,
            name,
            summary,
        } => format!(
            "[#{seq}] Cut off by the switch, outcome unknown: {name} (id={}): {summary}; check the actual state before acting",
            tool_call_id.as_deref().unwrap_or("unknown")
        ),
        CanonicalEventKind::PriorHistory {
            agent, messages, ..
        } => format!(
            "[#{seq}] The earlier conversation with {} ({} messages)",
            agent_label(agent),
            messages.len()
        ),
    }
}

/// How much of one earlier message goes in full, in characters.
const PRIOR_MESSAGE_SHOWN: usize = 3000;
/// How much of an older user message its outline line keeps.
const PRIOR_OUTLINE_CHARS: usize = 160;

/// The history from before the work session within `budget` characters:
/// its latest messages in full, the user's requests before them as an
/// outline, and how many are left out. The text, the messages in full,
/// the messages outlined or left out.
fn format_prior(
    agent: &str,
    native_session_id: &str,
    messages: &[PriorMessage],
    left_out: usize,
    budget: usize,
) -> (String, usize, usize) {
    let who = |m: &PriorMessage| {
        if m.role == "user" {
            "User"
        } else {
            agent_label(agent)
        }
    };
    let full: Vec<String> = messages
        .iter()
        .map(|m| {
            format!(
                "{}: {}",
                who(m),
                truncate(m.text.trim(), PRIOR_MESSAGE_SHOWN)
            )
        })
        .collect();
    // The latest in full, within three quarters of the budget (all of it
    // when everything fits).
    let total: usize = full.iter().map(|line| line.len() + 1).sum();
    let full_budget = if total <= budget {
        budget
    } else {
        budget * 3 / 4
    };
    let mut kept = 0usize;
    let mut used = 0usize;
    for line in full.iter().rev() {
        let cost = line.len() + 1;
        if kept > 0 && used + cost > full_budget {
            break;
        }
        used += cost;
        kept += 1;
    }
    let first_full = messages.len() - kept;
    // Before them, the user's requests, one line each, the latest first
    // to go in.
    let mut outline: Vec<String> = Vec::new();
    for m in messages[..first_full].iter().rev() {
        if m.role != "user" {
            continue;
        }
        let line = format!(
            "- {}",
            truncate(
                &m.text.split_whitespace().collect::<Vec<_>>().join(" "),
                PRIOR_OUTLINE_CHARS
            )
        );
        if used + line.len() + 1 > budget {
            break;
        }
        used += line.len() + 1;
        outline.push(line);
    }
    outline.reverse();
    let outlined_from = first_full;
    let mut out = format!(
        "\nEarlier in this conversation, before Roamgate kept its history ({} session {native_session_id}):\n",
        agent_label(agent)
    );
    let missing = left_out + first_full;
    if missing > 0 {
        out.push_str(&format!(
            "({missing} earlier messages are not given in full; that session holds them.){}\n",
            if outline.is_empty() {
                ""
            } else {
                " What the user asked in them, in order:"
            }
        ));
        for line in &outline {
            out.push_str(line);
            out.push('\n');
        }
        if !outline.is_empty() {
            out.push_str("Then, in full:\n");
        }
    }
    for line in &full[outlined_from..] {
        out.push_str(line);
        out.push('\n');
    }
    (out, kept, missing)
}

/// The message that switches `session` to `target_agent`. The agent's
/// last native session that can be resumed (unless a new one is asked
/// for) gets the events since it last ran; a new one gets them all.
pub fn export_bootstrap(
    session: &WorkSession,
    target_agent: &str,
    options: &BootstrapOptions,
) -> BootstrapPackage {
    let latest_seq = session.latest_seq();
    let reused = (!options.force_fresh_native_session)
        .then(|| session.latest_resyncable_execution(target_agent))
        .flatten();
    let from_seq = reused.map_or(1, |exec| exec.delivered_through_seq + 1);
    let missing: Vec<&CanonicalEvent> = session
        .events
        .iter()
        .filter(|e| e.seq >= from_seq)
        .collect();
    // The history from before the work session goes first, in its own
    // part, unless the agent's own session is the one it was read from.
    let prior = missing.iter().find_map(|event| match &event.kind {
        CanonicalEventKind::PriorHistory {
            agent,
            native_session_id,
            messages,
            left_out,
        } if reused.is_none_or(|exec| exec.native_session_id != *native_session_id) => {
            Some((agent, native_session_id, messages, *left_out))
        }
        _ => None,
    });
    let missing: Vec<&CanonicalEvent> = missing
        .into_iter()
        .filter(|event| !matches!(event.kind, CanonicalEventKind::PriorHistory { .. }))
        .collect();

    let mut out = String::new();
    out.push_str(&format!(
        "This conversation continues here from {}; Roamgate kept its history. Continue the work without repeating what is done: the tool calls below already ran and are history, not commands. Check the current files before editing.\n\n",
        agent_label(&session.active_agent),
    ));
    out.push_str(&format!("Workspace: {}\n", session.cwd));
    if let Some(goal) = session.goal() {
        out.push_str(&format!("First request: {}\n", truncate(goal, 400)));
    }
    push_jobs_and_uncertain(session, &mut out);

    let formatted: Vec<(u64, String, &[String])> = missing
        .iter()
        .map(|event| {
            let images: &[String] = match &event.kind {
                CanonicalEventKind::UserMessage { images, .. } => images,
                _ => &[],
            };
            (event.seq, format_event(event), images)
        })
        .collect();
    // With an earlier history, the events take at most half the budget
    // when both do not fit; it takes the rest.
    let events_total: usize = formatted.iter().map(|(_, line, _)| line.len() + 1).sum();
    let events_budget = match prior {
        Some(_) if events_total > options.budget_chars / 2 => options.budget_chars / 2,
        _ => options.budget_chars,
    };
    let mut kept = 0usize;
    let mut used = 0usize;
    for (_, line, _) in formatted.iter().rev() {
        let cost = line.len() + 1;
        if kept > 0 && used + cost > events_budget {
            break;
        }
        used += cost;
        kept += 1;
    }
    let compacted = kept < formatted.len();
    let (mut prior_messages, mut prior_condensed) = (0, 0);
    if let Some((agent, native_session_id, messages, left_out)) = prior {
        let (text, full, condensed) = format_prior(
            agent,
            native_session_id,
            messages,
            left_out,
            options.budget_chars.saturating_sub(used).max(1),
        );
        out.push_str(&text);
        prior_messages = full;
        prior_condensed = condensed;
    }
    let mut images = Vec::new();
    if !formatted.is_empty() {
        out.push_str(if reused.is_some() {
            "\nWhat happened since you last had this conversation:\n"
        } else if prior.is_some() {
            "\nThen, as Roamgate kept it:\n"
        } else {
            "\nThe conversation so far:\n"
        });
        let first_kept = formatted[formatted.len() - kept].0;
        if compacted {
            let sessions: Vec<String> = session
                .executions
                .iter()
                .filter(|exec| !exec.native_session_id.is_empty())
                .map(|exec| format!("{} {}", agent_label(&exec.agent), exec.native_session_id))
                .collect();
            out.push_str(&format!(
                "(Events #{from_seq} to #{} are left out for length; the native sessions hold them: {}.)\n",
                first_kept - 1,
                sessions.join(", ")
            ));
        }
        for (_, line, event_images) in &formatted[formatted.len() - kept..] {
            out.push_str(line);
            out.push('\n');
            for image in *event_images {
                if !images.contains(image) {
                    images.push(image.clone());
                }
            }
        }
    }
    let prompt_text = continuation_block(&session.active_agent, &out);

    BootstrapPackage {
        prompt_text,
        images,
        from_seq: if formatted.is_empty() && prior.is_none() {
            latest_seq + 1
        } else {
            from_seq
        },
        through_seq: latest_seq,
        reused_execution_id: reused.map(|e| e.id.clone()),
        reused_native_session_id: reused.map(|e| e.native_session_id.clone()),
        compacted,
        prior_messages,
        prior_condensed,
    }
}

/// The jobs Roamgate runs outside the agent and the tool calls a switch
/// cut off, where the incoming agent is told them.
fn push_jobs_and_uncertain(session: &WorkSession, out: &mut String) {
    let jobs = &session.checkpoint.running_jobs;
    if !jobs.is_empty() {
        out.push_str("\nJobs Roamgate runs outside the agent (read their results, do not start them again):\n");
        for job in jobs {
            out.push_str(&format!("- {} ({}): {}", job.label, job.kind, job.status));
            if let Some(code) = job.exit_code {
                out.push_str(&format!(", exit {code}"));
            }
            if let Some(tail) = job.output_tail.as_deref().filter(|t| !t.is_empty()) {
                out.push_str(&format!(", output ends: {}", tail.replace('\n', " ")));
            }
            out.push('\n');
        }
    }
    let uncertain: Vec<&str> = session.uncertain_actions().collect();
    if !uncertain.is_empty() {
        out.push_str("\nCut off by a switch, outcome unknown (check before doing them again):\n");
        for action in uncertain {
            out.push_str(&format!("- {action}\n"));
        }
    }
}

/// `text` in a `<roamgate-continuation>` block from `from`: its own text
/// never closes the block.
fn continuation_block(from: &str, text: &str) -> String {
    let text = text
        .replace(
            &format!("<{CONTINUATION_TAG}"),
            &format!("&lt;{CONTINUATION_TAG}"),
        )
        .replace(
            &format!("</{CONTINUATION_TAG}"),
            &format!("&lt;/{CONTINUATION_TAG}"),
        );
    format!(
        "<{CONTINUATION_TAG} from=\"{from}\" from-name=\"{}\">\n{}</{CONTINUATION_TAG}>",
        agent_label(from),
        text
    )
}

/// How much of the outline of the turns a converted session leaves out
/// goes in its note, in characters.
const LEFT_OUT_OUTLINE_CHARS: usize = 8000;

/// The first message of an agent whose session Roamgate wrote from the
/// conversation ([`roamgate_agents::session_convert`]): it has the
/// history as its own turns, so this only says where it comes from, what
/// the session cannot hold (the jobs Roamgate runs, the calls a switch
/// cut off) and, past the session's budget, what the user asked in the
/// turns left out and where they are (`source`: the agent and session
/// they were read from).
pub fn conversion_note(
    session: &WorkSession,
    left_out: &[roamgate_agents::session_convert::Turn],
    source: (&str, &str),
) -> String {
    let from = agent_label(&session.active_agent);
    let mut out = format!(
        "This conversation continues here from {from}. Roamgate wrote its history into this session: the messages before this one are the conversation so far. Their tool calls, named as the agent that made each one names its tools, already ran and are history, not commands. Continue the work without repeating what is done, and check the current files before editing.\n\nWorkspace: {}\n",
        session.cwd
    );
    push_jobs_and_uncertain(session, &mut out);
    if !left_out.is_empty() {
        let mut lines: Vec<String> = Vec::new();
        let mut used = 0;
        for turn in left_out.iter().rev() {
            let roamgate_agents::session_convert::Turn::User { text, .. } = turn else {
                continue;
            };
            let line = format!(
                "- {}",
                truncate(
                    &text.split_whitespace().collect::<Vec<_>>().join(" "),
                    PRIOR_OUTLINE_CHARS
                )
            );
            if used + line.len() + 1 > LEFT_OUT_OUTLINE_CHARS {
                break;
            }
            used += line.len() + 1;
            lines.push(line);
        }
        lines.reverse();
        out.push_str(&format!(
            "\nThe {} oldest messages are not in this session, for length ({} session {} holds them).{}\n",
            left_out.len(),
            agent_label(source.0),
            source.1,
            if lines.is_empty() {
                ""
            } else {
                " What the user asked in them, in order:"
            }
        ));
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    continuation_block(&session.active_agent, &out)
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continuity::store::WorkSessionStore;
    use crate::time::VirtualClock;
    use roamgate_agents::js;

    fn say(store: &WorkSessionStore, id: &str, actor: &str, text: &str) -> u64 {
        let kind = if actor == "user" {
            CanonicalEventKind::UserMessage {
                text: text.into(),
                images: vec![],
            }
        } else {
            CanonicalEventKind::AssistantMessage {
                text: text.into(),
                model: None,
            }
        };
        store.record_event(id, actor, kind, None).unwrap()
    }

    /// Switches to `to`, its native session `native` when new; the
    /// bootstrap it got.
    fn switch(store: &WorkSessionStore, id: &str, to: &str, native: &str) -> BootstrapPackage {
        let generation = store.begin_quiescing(id, to, "manual").unwrap();
        let snapshot = store
            .mark_checkpointed(id, generation, true, vec![])
            .unwrap();
        let package = export_bootstrap(&snapshot, to, &BootstrapOptions::default());
        store
            .begin_starting_replacement(
                id,
                generation,
                package
                    .reused_native_session_id
                    .as_deref()
                    .unwrap_or(native),
                package.reused_execution_id.as_deref(),
            )
            .unwrap();
        store.finish_switch(id, generation).unwrap();
        package
    }

    #[test]
    fn each_return_gets_exactly_the_events_it_missed() {
        let clock = VirtualClock::new();
        let store = WorkSessionStore::new("local", None, None, clock.shared());
        let id = store.create("w1:p1", "agy", "agy-1", "/repo");
        say(&store, &id, "user", "Use tabs");
        say(&store, &id, "agy", "OK, tabs");

        let to_claude = switch(&store, &id, "claude", "claude-1");
        assert_eq!((to_claude.from_seq, to_claude.through_seq), (1, 2));
        assert!(to_claude.reused_execution_id.is_none());
        assert!(to_claude.prompt_text.starts_with(
            "<roamgate-continuation from=\"agy\" from-name=\"AGY\">\nThis conversation continues here from AGY"
        ));
        assert!(to_claude.prompt_text.contains("[#1] User: Use tabs"));
        assert!(to_claude.prompt_text.ends_with("</roamgate-continuation>"));

        // #3 is the switch.
        say(&store, &id, "user", "Actually, spaces");
        say(&store, &id, "claude", "Switched to spaces");

        let to_agy = switch(&store, &id, "agy", "unused");
        assert_eq!(to_agy.reused_native_session_id.as_deref(), Some("agy-1"));
        assert_eq!((to_agy.from_seq, to_agy.through_seq), (3, 5));
        assert!(!to_agy.prompt_text.contains("[#1] User: Use tabs"));
        assert!(to_agy.prompt_text.contains("First request: Use tabs"));
        assert!(to_agy.prompt_text.contains("[#4] User: Actually, spaces"));

        say(&store, &id, "user", "Add a test");
        let to_claude_again = switch(&store, &id, "claude", "unused");
        assert_eq!(
            to_claude_again.reused_native_session_id.as_deref(),
            Some("claude-1")
        );
        assert_eq!(
            (to_claude_again.from_seq, to_claude_again.through_seq),
            (6, 7)
        );
        assert!(
            to_claude_again
                .prompt_text
                .contains("[#7] User: Add a test")
        );
        assert!(!to_claude_again.prompt_text.contains("Actually, spaces"));
    }

    #[test]
    fn over_budget_keeps_the_latest_events_and_names_the_native_sessions() {
        let clock = VirtualClock::new();
        let store = WorkSessionStore::new("local", None, None, clock.shared());
        let id = store.create("w1:p1", "claude", "claude-1", "/repo");
        for n in 0..50 {
            say(
                &store,
                &id,
                "user",
                &format!("message {n} {}", "x".repeat(80)),
            );
        }
        let generation = store.begin_quiescing(&id, "agy", "manual").unwrap();
        let snapshot = store
            .mark_checkpointed(&id, generation, true, vec![])
            .unwrap();
        let package = export_bootstrap(
            &snapshot,
            "agy",
            &BootstrapOptions {
                budget_chars: 1000,
                force_fresh_native_session: false,
            },
        );
        assert!(package.compacted);
        assert!(package.prompt_text.contains("message 49"));
        assert!(!package.prompt_text.contains("[#1] User"));
        assert!(package.prompt_text.contains("Claude claude-1"));
    }

    /// A clock on 2026-01-01, after the earlier messages.
    fn clock_now() -> VirtualClock {
        let clock = VirtualClock::new();
        clock.set(js::date_parse("2026-01-01T00:00:00.000Z") as i64);
        clock
    }

    fn prior(n: usize, chars: usize) -> Vec<PriorMessage> {
        (0..n)
            .map(|i| PriorMessage {
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                text: format!("message {i} {}", "x".repeat(chars)),
                at: "2020-01-01T00:00:00.000Z".into(),
            })
            .collect()
    }

    #[test]
    fn a_conversation_older_than_its_work_session_carries_its_earlier_messages() {
        let clock = clock_now();
        let store = WorkSessionStore::new("local", None, None, clock.shared());
        let id = store.create("w1:p1", "claude", "claude-1", "/repo");
        say(&store, &id, "user", "message 9 now");
        assert_eq!(
            store.prior_history_source(&id),
            Some(("claude".into(), "claude-1".into()))
        );
        let mut messages = prior(4, 10);
        // Said after the work session began, or already among its events:
        // not taken again.
        messages.push(PriorMessage {
            role: "user".into(),
            text: "message 9 now".into(),
            at: String::new(),
        });
        messages.push(PriorMessage {
            role: "assistant".into(),
            text: "later".into(),
            at: "2999-01-01T00:00:00.000Z".into(),
        });
        let (seq, kept) = store
            .import_prior_history(&id, "claude", "claude-1", messages)
            .unwrap();
        assert_eq!((seq, kept), (2, 4));
        assert_eq!(store.prior_history_source(&id), None);
        assert!(
            store
                .import_prior_history(&id, "claude", "claude-1", prior(2, 1))
                .is_none()
        );

        let to_agy = switch(&store, &id, "agy", "agy-1");
        let text = &to_agy.prompt_text;
        assert_eq!(to_agy.prior_messages, 4);
        assert!(text.contains("First request: message 0"));
        let earlier = text
            .find("Earlier in this conversation, before Roamgate kept its history (Claude session claude-1):\nUser: message 0")
            .unwrap();
        let then = text
            .find("Then, as Roamgate kept it:\n[#1] User: message 9 now")
            .unwrap();
        assert!(earlier < then);
        assert!(text.contains("Claude: message 3 "));
        assert!(!text.contains("later"));

        // Back to Claude's own session: it has them already.
        say(&store, &id, "user", "next");
        let back = switch(&store, &id, "claude", "unused");
        assert_eq!(back.reused_native_session_id.as_deref(), Some("claude-1"));
        assert!(!back.prompt_text.contains("Earlier in this conversation"));
        // A new AGY session gets them again.
        let generation = store.begin_quiescing(&id, "agy", "manual").unwrap();
        let snapshot = store
            .mark_checkpointed(&id, generation, true, vec![])
            .unwrap();
        let fresh = export_bootstrap(
            &snapshot,
            "agy",
            &BootstrapOptions {
                force_fresh_native_session: true,
                ..BootstrapOptions::default()
            },
        );
        assert!(fresh.prompt_text.contains("User: message 0"));
    }

    #[test]
    fn a_long_earlier_conversation_keeps_its_latest_messages_and_outlines_the_rest() {
        let clock = clock_now();
        let store = WorkSessionStore::new("local", None, None, clock.shared());
        let id = store.create("w1:p1", "claude", "claude-1", "/repo");
        store
            .import_prior_history(&id, "claude", "claude-1", prior(120, 500))
            .unwrap();
        let generation = store.begin_quiescing(&id, "agy", "manual").unwrap();
        let snapshot = store
            .mark_checkpointed(&id, generation, true, vec![])
            .unwrap();
        let package = export_bootstrap(
            &snapshot,
            "agy",
            &BootstrapOptions {
                budget_chars: 8000,
                force_fresh_native_session: false,
            },
        );
        let text = &package.prompt_text;
        assert!(package.prior_messages > 0);
        assert_eq!(package.prior_messages + package.prior_condensed, 120);
        assert!(text.contains("Claude: message 119 "));
        assert!(text.contains("earlier messages are not given in full; that session holds them.) What the user asked in them, in order:\n- message "));
        assert!(text.len() < 8000 + 2000);
    }

    #[test]
    fn a_converted_session_s_note_says_only_what_the_session_cannot_hold() {
        use roamgate_agents::session_convert::Turn;
        let clock = VirtualClock::new();
        let store = WorkSessionStore::new("local", None, None, clock.shared());
        let id = store.create("w1:p1", "claude", "claude-1", "/repo");
        say(&store, &id, "user", "Use tabs");
        let generation = store.begin_quiescing(&id, "agy", "manual").unwrap();
        let snapshot = store
            .mark_checkpointed(&id, generation, true, vec![])
            .unwrap();
        let left_out = vec![
            Turn::User {
                text: "Plan the\nfeature".into(),
                images: vec![],
                images_left_out: 0,
                at: None,
            },
            Turn::Assistant {
                text: "Planned".into(),
                calls: vec![],
                model: None,
                at: None,
            },
        ];
        let note = conversion_note(&snapshot, &left_out, ("claude", "claude-1"));
        assert!(note.starts_with(
            "<roamgate-continuation from=\"claude\" from-name=\"Claude\">\nThis conversation continues here from Claude. Roamgate wrote its history into this session"
        ));
        assert!(note.contains("Workspace: /repo\n"));
        assert!(note.contains("The 2 oldest messages are not in this session, for length (Claude session claude-1 holds them). What the user asked in them, in order:\n- Plan the feature\n"));
        // The history itself is the session's, not the note's.
        assert!(!note.contains("Use tabs"));
        assert!(note.ends_with("</roamgate-continuation>"));
        assert!(
            !conversion_note(&snapshot, &[], ("claude", "claude-1")).contains("oldest messages")
        );
    }
}
