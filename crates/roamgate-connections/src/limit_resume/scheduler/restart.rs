//! The resumer's restart part (see [`crate::limit_resume::restart`]).
//!
//! Each scan notes every Claude pane, working or not. A pane noted working
//! that is no longer busy was cut by a restart when:
//! - conversation mode: its pane holder went away and left a bare shell
//!   (the lease's `holder_gone_at`);
//! - a terminal: it was noted under another run of the resumer (the core
//!   restarted) or another generation of its connection (Herdr came back).
//!   Herdr resumes the Claude panes it knows the session of; a terminal
//!   pane still not running Claude a while later gets `claude --resume`
//!   typed into its shell, and is continued once Claude runs there.
//!
//! Such a pane is continued with the resume message if the end of its
//! transcript says its last turn was cut; one stopped on a usage limit is
//! left to the limit resume (and the account chain), an interrupted or a
//! finished turn to the user. Without those signs the pane is just noted
//! idle. One step at a time, [`Timings::restart_stagger_ms`] apart, and
//! none while the hold (a game running) says so.

use std::collections::{HashMap, HashSet, VecDeque};

use super::*;
use crate::limit_resume::restart::{PaneRecord, RestartStore, TurnEnd, turn_end};
use crate::usage_limit::PaneOwner;

/// Whether restart resumes wait (a game runs).
pub type Hold = Arc<dyn Fn() -> BoxFuture<bool> + Send + Sync>;

/// What the restart part needs; without it the resumer only resumes
/// usage limits.
#[derive(Clone)]
pub struct RestartOptions {
    pub store: RestartStore,
    /// This run of the resumer, unlike any earlier one (its start time).
    pub run: String,
    pub hold: Option<Hold>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Send the resume message to the Claude running in the pane.
    Continue,
    /// Type `claude --resume` into the pane's shell first.
    Relaunch,
}

#[derive(Debug, Clone)]
struct Candidate {
    connection_id: String,
    pane_id: String,
    session_id: String,
    step: Step,
    attempts: u32,
}

#[derive(Default)]
pub(super) struct RestartState {
    queue: VecDeque<Candidate>,
    queued: HashSet<Key>,
    /// Panes `claude --resume` was typed into, with the session.
    relaunched: HashMap<Key, String>,
    /// Since when a terminal pane noted working has had no Claude.
    unlisted_since: HashMap<Key, i64>,
    pump: Option<AbortHandle>,
    next_at: i64,
    held: bool,
}

impl RestartState {
    pub(super) fn stop(&mut self) {
        if let Some(pump) = self.pump.take() {
            pump.abort();
        }
        self.queue.clear();
        self.queued.clear();
    }
}

/// The agent waits at its prompt: what it is sent is taken as typed.
fn ready(status: &str) -> bool {
    status == "idle" || status == "done"
}

fn end_name(end: TurnEnd) -> &'static str {
    match end {
        TurnEnd::InFlight => "in flight",
        TurnEnd::Finished => "finished",
        TurnEnd::Interrupted => "interrupted by the user",
        TurnEnd::UsageLimit => "stopped on a usage limit",
        TurnEnd::Unknown => "not found",
    }
}

impl LimitResumer {
    fn restart_options(&self) -> Option<&RestartOptions> {
        if self.inner.options.observer {
            return None;
        }
        self.inner.options.restart.as_ref()
    }

    fn note_pane(
        &self,
        store: &RestartStore,
        connection_id: &str,
        pane_id: &str,
        record: PaneRecord,
    ) {
        if let Err(error) = store.note(connection_id, pane_id, record) {
            self.log(
                LogLevel::Warn,
                "restart resume: the panes were not noted",
                fields(&[
                    ("connection", json!(connection_id)),
                    ("error", json!(error)),
                ]),
            );
        }
    }

    fn forget_pane(&self, store: &RestartStore, connection_id: &str, pane_id: &str) {
        let pane_key = key(connection_id, pane_id);
        {
            let mut state = self.state();
            state.restart.unlisted_since.remove(&pane_key);
            state.restart.relaunched.remove(&pane_key);
        }
        if let Err(error) = store.forget(connection_id, pane_id) {
            self.log(
                LogLevel::Warn,
                "restart resume: the panes were not noted",
                fields(&[
                    ("connection", json!(connection_id)),
                    ("error", json!(error)),
                ]),
            );
        }
    }

    /// Notes a connection's panes as a scan saw them, and queues those a
    /// restart cut mid-turn. `limited`: the panes paused by a usage limit.
    pub(super) fn restart_look(
        &self,
        connection: &Arc<dyn LimitConnection>,
        panes: &[LimitPane],
        limited: &HashSet<String>,
        settings: &LimitResumeSettings,
    ) {
        let Some(options) = self.restart_options() else {
            return;
        };
        let store = &options.store;
        let id = connection.id().to_owned();
        let generation = connection.generation();
        let timings = *self.timings();
        let now = self.now();
        let noted = store.panes(&id);
        let mut listed = HashSet::new();
        let mut wanted = Vec::new();
        for pane in panes {
            listed.insert(pane.pane_id.clone());
            let pane_key = key(&id, &pane.pane_id);
            self.state().restart.unlisted_since.remove(&pane_key);
            let record = |working: bool| PaneRecord {
                session_id: pane.session_id.clone(),
                owner: pane.owner,
                working,
                run: options.run.clone(),
                generation,
                at: String::new(),
            };
            if busy(&pane.status) {
                self.state().restart.relaunched.remove(&pane_key);
                self.note_pane(store, &id, &pane.pane_id, record(true));
                continue;
            }
            let Some(before) = noted
                .get(&pane.pane_id)
                .filter(|before| before.session_id == pane.session_id && before.working)
            else {
                self.note_pane(store, &id, &pane.pane_id, record(false));
                continue;
            };
            let relaunched =
                self.state().restart.relaunched.get(&pane_key) == Some(&pane.session_id);
            let earlier = before.run != options.run;
            let cut = match pane.owner {
                PaneOwner::Conversation => pane.holder_gone,
                PaneOwner::Terminal => relaunched || earlier || before.generation != generation,
            };
            if cut && settings.after_restart && !limited.contains(&pane.pane_id) {
                // Noted working until its turn is looked at; a Claude
                // still starting (its status not known yet) is looked at
                // again by the next look.
                if !ready(&pane.status) {
                    continue;
                }
                wanted.push(Candidate {
                    connection_id: id.clone(),
                    pane_id: pane.pane_id.clone(),
                    session_id: pane.session_id.clone(),
                    step: Step::Continue,
                    attempts: 0,
                });
                continue;
            }
            // A conversation noted by an earlier run, its holder not read
            // again yet: whether it still works is not known.
            if !cut && earlier && pane.owner == PaneOwner::Conversation {
                continue;
            }
            self.state().restart.relaunched.remove(&pane_key);
            self.note_pane(store, &id, &pane.pane_id, record(false));
        }
        for (pane_id, before) in &noted {
            if listed.contains(pane_id) {
                continue;
            }
            let pane_key = key(&id, pane_id);
            let cut = before.owner == PaneOwner::Terminal
                && before.working
                && (before.run != options.run || before.generation != generation);
            if !cut || !settings.after_restart {
                // No Claude there any more (it ended, or the pane closed).
                self.forget_pane(store, &id, pane_id);
                continue;
            }
            let since = *self
                .state()
                .restart
                .unlisted_since
                .entry(pane_key.clone())
                .or_insert(now);
            if now - since >= timings.restart_give_up_ms {
                self.log(
                    LogLevel::Info,
                    "restart resume: no Claude came back in the pane; given up",
                    fields(&[
                        ("connection", json!(id)),
                        ("pane", json!(pane_id)),
                        ("session", json!(before.session_id)),
                    ]),
                );
                self.forget_pane(store, &id, pane_id);
                continue;
            }
            // Herdr resumes the sessions it knows by itself: give it time.
            let typed = self.state().restart.relaunched.contains_key(&pane_key);
            if now - since >= timings.restart_settle_ms && !typed {
                wanted.push(Candidate {
                    connection_id: id.clone(),
                    pane_id: pane_id.clone(),
                    session_id: before.session_id.clone(),
                    step: Step::Relaunch,
                    attempts: 0,
                });
            }
        }
        for candidate in wanted {
            self.restart_queue(candidate);
        }
    }

    fn restart_queue(&self, candidate: Candidate) {
        let pane_key = key(&candidate.connection_id, &candidate.pane_id);
        let mut state = self.state();
        if state.stopped || !state.restart.queued.insert(pane_key) {
            return;
        }
        self.log(
            LogLevel::Info,
            "restart resume: a session a restart stopped is queued",
            fields(&[
                ("connection", json!(candidate.connection_id)),
                ("pane", json!(candidate.pane_id)),
                ("session", json!(candidate.session_id)),
                (
                    "step",
                    json!(match candidate.step {
                        Step::Continue => "continue",
                        Step::Relaunch => "relaunch",
                    }),
                ),
            ]),
        );
        state.restart.queue.push_back(candidate);
        if state.restart.pump.is_none() {
            let this = self.clone();
            state.restart.pump =
                Some(tokio::spawn(async move { this.restart_pump().await }).abort_handle());
        }
    }

    async fn restart_pump(self) {
        let timings = *self.timings();
        loop {
            let at = self.state().restart.next_at;
            if at > self.now() {
                self.inner.options.clock.sleep_until(at).await;
            }
            let next = {
                let mut state = self.state();
                let next = state.restart.queue.pop_front();
                if next.is_none() {
                    state.restart.pump = None;
                }
                next
            };
            let Some(candidate) = next else {
                return;
            };
            let hold = self
                .restart_options()
                .and_then(|options| options.hold.clone());
            let held = match hold {
                Some(hold) => hold().await,
                None => false,
            };
            let was_held = std::mem::replace(&mut self.state().restart.held, held);
            if held {
                if !was_held {
                    self.log(
                        LogLevel::Info,
                        "restart resume: held while a game runs",
                        LogFields::new(),
                    );
                }
                let mut state = self.state();
                state.restart.queue.push_front(candidate);
                state.restart.next_at = self.now() + timings.restart_hold_retry_ms;
                continue;
            }
            self.restart_step(candidate).await;
            self.state().restart.next_at = self.now() + timings.restart_stagger_ms;
        }
    }

    fn restart_done(&self, candidate: &Candidate) {
        self.state()
            .restart
            .queued
            .remove(&key(&candidate.connection_id, &candidate.pane_id));
    }

    fn restart_retry(&self, mut candidate: Candidate, reason: &str) {
        candidate.attempts += 1;
        let fields_of = |candidate: &Candidate| {
            fields(&[
                ("connection", json!(candidate.connection_id)),
                ("pane", json!(candidate.pane_id)),
                ("session", json!(candidate.session_id)),
                ("error", json!(reason)),
            ])
        };
        if candidate.attempts >= self.timings().restart_max_attempts {
            self.log(
                LogLevel::Warn,
                "restart resume: the session could not be continued; given up",
                fields_of(&candidate),
            );
            self.restart_settled(&candidate, None);
            return;
        }
        self.log(
            LogLevel::Warn,
            "restart resume: the session could not be continued; tried again later",
            fields_of(&candidate),
        );
        self.state().restart.queue.push_back(candidate);
    }

    /// The candidate is done with: its pane noted idle (with the pane's
    /// owner when it is known), out of the queue.
    fn restart_settled(&self, candidate: &Candidate, pane: Option<(&LimitPane, Option<u64>)>) {
        self.restart_done(candidate);
        let Some(options) = self.restart_options() else {
            return;
        };
        let pane_key = key(&candidate.connection_id, &candidate.pane_id);
        self.state().restart.relaunched.remove(&pane_key);
        let Some(before) = options
            .store
            .get(&candidate.connection_id, &candidate.pane_id)
        else {
            return;
        };
        let (owner, generation) = match pane {
            Some((pane, generation)) => (pane.owner, generation),
            None => (before.owner, before.generation),
        };
        self.note_pane(
            &options.store,
            &candidate.connection_id,
            &candidate.pane_id,
            PaneRecord {
                session_id: candidate.session_id.clone(),
                owner,
                working: false,
                run: options.run.clone(),
                generation,
                at: String::new(),
            },
        );
    }

    async fn restart_step(&self, candidate: Candidate) {
        let Some(connection) = self.connection_named(&candidate.connection_id).await else {
            self.restart_done(&candidate);
            return;
        };
        match (self.inner.options.settings)().await {
            Ok(settings) if settings.after_restart => {
                self.restart_with(connection, candidate, &settings).await
            }
            Ok(_) => self.restart_settled(&candidate, None),
            Err(error) => self.restart_retry(candidate, &error),
        }
    }

    async fn restart_with(
        &self,
        connection: Arc<dyn LimitConnection>,
        candidate: Candidate,
        settings: &LimitResumeSettings,
    ) {
        let panes = match connection.panes().await {
            Ok(panes) => panes,
            Err(error) => return self.restart_retry(candidate, &error),
        };
        let generation = connection.generation();
        let pane_key = key(&candidate.connection_id, &candidate.pane_id);
        let pane = panes.into_iter().find(|pane| {
            pane.pane_id == candidate.pane_id && pane.session_id == candidate.session_id
        });
        let log_fields = |extra: &[(&str, Value)]| {
            let mut all = vec![
                ("connection", json!(candidate.connection_id)),
                ("pane", json!(candidate.pane_id)),
                ("session", json!(candidate.session_id)),
            ];
            all.extend(extra.iter().cloned());
            fields(&all)
        };
        if candidate.step == Step::Relaunch {
            if pane.is_some() {
                // Claude came back meanwhile (Herdr's own resume): the
                // next look continues it.
                self.state()
                    .restart
                    .relaunched
                    .insert(pane_key, candidate.session_id.clone());
                self.restart_done(&candidate);
                self.poke(&candidate.connection_id, Some(&candidate.pane_id));
                return;
            }
            match connection
                .resume_in_shell(&candidate.pane_id, &candidate.session_id)
                .await
            {
                Ok(true) => {
                    self.log(
                        LogLevel::Info,
                        "restart resume: the session is resumed in its pane's shell",
                        log_fields(&[]),
                    );
                    self.state()
                        .restart
                        .relaunched
                        .insert(pane_key, candidate.session_id.clone());
                    self.restart_done(&candidate);
                }
                Ok(false) => {
                    self.log(
                        LogLevel::Info,
                        "restart resume: the pane is not at its shell; left alone",
                        log_fields(&[]),
                    );
                    // Not typed again; the pane's record goes with time.
                    self.state()
                        .restart
                        .relaunched
                        .insert(pane_key, candidate.session_id.clone());
                    self.restart_done(&candidate);
                }
                Err(error) => self.restart_retry(candidate, &error),
            }
            return;
        }
        let Some(pane) = pane else {
            // Closed, or another session there now: the looks see to it.
            self.restart_done(&candidate);
            return;
        };
        if busy(&pane.status) {
            // Working again (the user wrote to it): nothing to do.
            self.restart_done(&candidate);
            return;
        }
        if !ready(&pane.status) {
            // Still starting: the next look queues it again.
            self.restart_done(&candidate);
            return;
        }
        let end = match connection.transcript_tail(&pane.pane_id).await {
            Ok(Some(tail)) => turn_end(&tail),
            Ok(None) => TurnEnd::Unknown,
            Err(error) => return self.restart_retry(candidate, &error),
        };
        if end != TurnEnd::InFlight {
            self.log(
                LogLevel::Info,
                "restart resume: not continued",
                log_fields(&[("turn", json!(end_name(end)))]),
            );
            return self.restart_settled(&candidate, Some((&pane, generation)));
        }
        if !self.claim_send(&pane.session_id) {
            self.restart_done(&candidate);
            return;
        }
        if let Err(error) = connection.deliver(&pane, &settings.restart_message).await {
            self.state().sending.remove(&pane.session_id);
            return self.restart_retry(candidate, &error);
        }
        self.log(
            LogLevel::Info,
            "restart resume: the session a restart cut mid-turn is continued",
            log_fields(&[("owner", json!(pane.owner.as_str()))]),
        );
        self.restart_settled(&candidate, Some((&pane, generation)));
        self.poke(&candidate.connection_id, Some(&candidate.pane_id));
    }
}
