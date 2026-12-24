//! The account chain's model steps in the family (roamgate-connections'
//! agent_profiles::model_step): which steps a live session can take, and a
//! move onto or off one, by a live model switch of its conversation
//! (`internal.conversation.set_model`, as /model does): no restart.

use std::sync::Arc;

use roamgate_channel::family::FamilyContext;
use roamgate_connections::agent_profiles::chain::{ChainSettings, LiveSession, SessionMove};
use roamgate_connections::agent_profiles::model_step::{
    StepState, StepStore, endpoint_of, is_model_step, reachable_steps,
};
use roamgate_connections::agent_profiles::shared::profile_agent;
use roamgate_connections::agent_profiles::store::SessionProfiles;
use serde_json::{Value, json};

/// `accounts/model-steps.json`.
fn step_store() -> StepStore {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    StepStore::new(&roamgate_connections::agent_profiles::store::data_root_for(
        &home,
    ))
}

/// When the chain put `session_id` on its model step, if it is on one.
pub(super) fn stepped_at(session_id: &str) -> Option<i64> {
    step_store().get(session_id).map(|state| state.at)
}

/// The model the session chose (`session-profiles.json`), if any.
fn chosen_model(store: &SessionProfiles, session_id: &str) -> Option<String> {
    store.get(Some(session_id)).and_then(|choice| {
        choice
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned)
    })
}

/// The model step a session is on, and those it can take (its endpoint's
/// list, kept an hour by the profiles' model discovery): a Claude
/// conversation only, on a chain with model steps.
pub(super) async fn session_steps(
    cx: &FamilyContext,
    chain: &ChainSettings,
    store: &SessionProfiles,
    session_id: &str,
    conversation: bool,
    profile: &Value,
) -> (Option<String>, Vec<(String, String)>) {
    if chain.steps.is_empty() || !conversation || profile_agent(profile) != "claude" {
        return (None, Vec::new());
    }
    let step = step_store()
        .current(session_id, chosen_model(store, session_id).as_deref())
        .map(|state| state.step)
        .filter(|step| chain.steps.contains(step));
    let steps = if endpoint_of(profile).is_some() {
        let listed = super::super::standalone::model_discovery(cx)
            .models(profile, false)
            .await;
        let models: Vec<String> = listed
            .get("models")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|model| model.as_str().map(str::to_owned))
            .collect();
        reachable_steps(&chain.steps, &models)
    } else {
        Vec::new()
    };
    (step, steps)
}

/// Who answers a model step's model: Codex for OpenAI's GPT families (the
/// proxy routes a `gpt-*` model to its Codex provider), the bare family
/// otherwise.
pub(super) fn step_provider(model: &str) -> &'static str {
    if model.starts_with("gpt-") {
        "codex"
    } else {
        "other"
    }
}

/// A step as the account menu shows it: `{step, family, model, provider}`.
pub(super) fn step_view(step: &str, model: &str) -> Value {
    json!({
        "step": step,
        "family": roamgate_connections::agent_profiles::model_step::model_family(step),
        "model": model,
        "provider": step_provider(model),
    })
}

/// The model a move onto a step sets (`gpt-6.3-astra`), for what the user
/// is told.
pub(super) fn step_model(movement: &SessionMove) -> Option<&str> {
    movement
        .session
        .steps
        .iter()
        .find(|(step, _)| *step == movement.to)
        .map(|(_, model)| model.as_str())
}

/// Whether the chain makes this move itself for the session: a session on
/// the user's own sign-in only moves onto or off its model steps (its
/// account moves with the user's own, for every such session).
pub(super) fn session_moves(movement: &SessionMove) -> bool {
    !movement.session.own || is_model_step(&movement.to) || movement.session.step.is_some()
}

async fn set_model(cx: &FamilyContext, session: &LiveSession, model: &str) -> Result<(), String> {
    match super::super::standalone::call(
        cx,
        "internal.conversation.set_model",
        json!({
            "connection_id": session.connection_id,
            "pane_id": session.pane_id,
            "model": model,
        }),
    )
    .await
    {
        Ok(answer) if answer.get("ok") == Some(&Value::Bool(true)) => Ok(()),
        Ok(answer) => Err(answer
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("the model switch was refused")
            .to_owned()),
        Err(error) => Err(error.message),
    }
}

/// A move onto or off a model step. Onto one: the session's model is
/// switched to the step's, what it chose before kept to give back.
/// Off one: that model is given back first; a move back onto its own
/// account (or, on the user's own sign-in, onto any Claude account) ends
/// there. Some: the move is done (or failed); None: the account or agent
/// move goes on.
pub(super) async fn step_move(
    cx: &FamilyContext,
    store: &Arc<SessionProfiles>,
    movement: &SessionMove,
) -> Option<Result<(), String>> {
    let session = &movement.session;
    let steps = step_store();
    if is_model_step(&movement.to) {
        let Some(model) = step_model(movement) else {
            return Some(Err(format!(
                "its endpoint lists no model of {}",
                movement.to
            )));
        };
        // From one step to another: what it chose before the first.
        let restore = match steps.get(&session.session_id) {
            Some(state) if session.step.is_some() => state.restore,
            _ => chosen_model(store, &session.session_id),
        };
        if let Err(error) = set_model(cx, session, model).await {
            return Some(Err(error));
        }
        let state = StepState {
            step: movement.to.clone(),
            model: model.to_owned(),
            restore,
            at: cx.clock.now(),
        };
        return Some(steps.set(&session.session_id, state));
    }
    session.step.as_ref()?;
    let state = steps.get(&session.session_id);
    let restore = state
        .as_ref()
        .map_or("default", |state| state.restore_model())
        .to_owned();
    if let Err(error) = set_model(cx, session, &restore).await {
        return Some(Err(error));
    }
    let _ = steps.remove(&session.session_id);
    let home_account = movement.to == session.profile;
    let own_claude = session.own && movement.to_agent == "claude" && !movement.cross_agent;
    (home_account || own_claude).then_some(Ok(()))
}
