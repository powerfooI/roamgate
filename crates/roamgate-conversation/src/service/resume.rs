//! A chat's /resume (`agent_chat.sessions`, `agent_chat.resume`): the
//! sessions the pane's agent kept for its folder, and another of them put
//! in the pane.
//!
//! Resuming another native session is a new work session: the pane's
//! lease drops its `work_session_id`, so the resumed conversation's next
//! event begins its own (and a later switch to another agent reads the
//! resumed transcript as its earlier history), while the work session it
//! leaves keeps its events and its native sessions, which stay in the
//! list to be resumed in turn. The process ends and starts again on the
//! session (Claude's `--resume`, AGY's `session/resume`), as a restart
//! does.

use serde_json::{Value, json};

use crate::holder::hold_reply;
use crate::shared::lease_str;

use super::ConversationService;
use super::recover::holder_gone_lease;

/// What a resume says while the session cannot be left.
fn resume_refusal(refusal: &str) -> String {
    match refusal {
        "it works" => {
            "A turn is running; resume another session once it ends, or stop it first".into()
        }
        "it asks the user something" => {
            "The agent is waiting for your answer; answer it, then resume".into()
        }
        "the API key question waits" => {
            "The agent waits for the API key question; answer it, then resume".into()
        }
        "messages wait in its queue" => {
            "Messages wait in the agent's queue; resume once they are sent, or take them back"
                .into()
        }
        "background work runs" => {
            "The agent runs background tasks that a restart would stop; resume once they end, or stop them".into()
        }
        "a shell line runs" => "A shell line still runs; resume once it ends".into(),
        "it is not idle" => "The agent is not idle; try again in a moment".into(),
        other => format!("The session cannot be left now: {other}"),
    }
}

const NOT_OWNED: &str = "Conversation mode does not own this session";

impl ConversationService {
    /// The pane's agent, its folder and its session, while conversation
    /// mode owns it.
    fn resume_place(&self, pane_id: &str) -> Option<(String, String, String)> {
        let lease = self.inner.lease(pane_id)?;
        if lease_str(&lease, "phase") != Some("conversation") {
            return None;
        }
        let agent = self.inner.driver_of(pane_id).protocol.agent().to_owned();
        Some((
            agent,
            lease_str(&lease, "cwd").unwrap_or("").to_owned(),
            lease_str(&lease, "session_id").unwrap_or("").to_owned(),
        ))
    }

    async fn listed_sessions(&self, agent: &str, cwd: &str) -> Result<Vec<Value>, String> {
        match self.inner.options.list_sessions.clone() {
            Some(list) => list(agent.to_owned(), cwd.to_owned()).await,
            None => Ok(Vec::new()),
        }
    }

    /// `agent_chat.sessions`: the sessions of the pane's folder its agent
    /// kept, newest first, the one it runs marked (and listed, even with
    /// no transcript yet).
    pub async fn sessions(&self, pane_id: &str) -> Result<Value, String> {
        let (agent, cwd, current) = self.resume_place(pane_id).ok_or(NOT_OWNED)?;
        let mut sessions = self.listed_sessions(&agent, &cwd).await?;
        let mut found = false;
        for row in &mut sessions {
            let here = row.get("session_id").and_then(Value::as_str) == Some(current.as_str());
            found |= here;
            if let Value::Object(row) = row {
                row.insert("current".into(), json!(here));
            }
        }
        if !found && !current.is_empty() {
            sessions.insert(
                0,
                json!({
                    "agent": agent,
                    "session_id": current,
                    "title": null,
                    "prompt": null,
                    "updated_at": null,
                    "size": null,
                    "current": true,
                }),
            );
        }
        Ok(json!({"agent": agent, "current": current, "sessions": sessions}))
    }

    /// `agent_chat.resume`: puts one of the folder's sessions in the pane
    /// (`{ok}`), refused while the session cannot be left (`{ok: false,
    /// busy: true, reason}`) or when the folder has no such session.
    pub async fn resume(&self, pane_id: &str, session_id: &str) -> Value {
        let fail = |reason: &str| json!({"ok": false, "busy": false, "reason": reason});
        let Some((agent, cwd, current)) = self.resume_place(pane_id) else {
            return fail(NOT_OWNED);
        };
        if self.inner.handover.running(pane_id) {
            return fail(NOT_OWNED);
        }
        if current == session_id {
            // Kept stopped after its holder went away: resuming it starts
            // it again in its pane.
            if self
                .inner
                .lease(pane_id)
                .is_some_and(|lease| holder_gone_lease(&lease))
                && let Err(reason) = self.inner.start_again(pane_id).await
            {
                return fail(&reason);
            }
            return json!({"ok": true, "session_id": session_id});
        }
        if let Some(session) = self.inner.session(pane_id)
            && let Some(refusal) = self.inner.restart_refusal_of(pane_id, &session)
        {
            return json!({"ok": false, "busy": true, "reason": resume_refusal(&refusal)});
        }
        let listed = match self.listed_sessions(&agent, &cwd).await {
            Ok(listed) => listed,
            Err(error) => return fail(&format!("The sessions could not be read: {error}")),
        };
        if !listed
            .iter()
            .any(|row| row.get("session_id").and_then(Value::as_str) == Some(session_id))
        {
            return fail("This folder has no such session");
        }
        let inner = &self.inner;
        if let Some(session) = inner.session(pane_id) {
            if session.alive() && !session.asleep() && !session.sleep_process().await {
                return json!({"ok": false, "busy": true, "reason": resume_refusal("it is not idle")});
            }
            inner.sessions.lock().unwrap().remove(pane_id);
            session.dispose(false);
        }
        inner.clear_lost(pane_id);
        inner.clear_stuck(pane_id);
        {
            let _guard = inner.lease_lock.lock().unwrap();
            let Some(mut next) = inner.lease(pane_id) else {
                return fail(NOT_OWNED);
            };
            next.insert("session_id".into(), json!(session_id));
            // Another conversation: its next event begins its own work
            // session; what the process held is the left session's.
            for key in ["asleep_at", "interrupted", "holder", "work_session_id"] {
                next.shift_remove(key);
            }
            inner.set_lease(next);
        }
        inner.log(
            "conversation resumes another session",
            json!({"pane": pane_id, "agent": agent}),
        );
        inner.holders.send(pane_id, &hold_reply(session_id));
        inner.set_model_notice(pane_id, None);
        inner.report(pane_id, "idle");
        inner.emit_lease(pane_id);
        match inner.start_again(pane_id).await {
            Ok(()) => json!({"ok": true, "session_id": session_id}),
            Err(reason) => fail(&reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resume_refusal;

    #[test]
    fn a_resume_says_why_the_session_cannot_be_left() {
        assert_eq!(
            resume_refusal("it works"),
            "A turn is running; resume another session once it ends, or stop it first"
        );
        assert_eq!(
            resume_refusal("something else"),
            "The session cannot be left now: something else"
        );
    }
}
