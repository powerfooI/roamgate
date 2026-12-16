//! The user's order of the board: `position` of `bridge.work.update` and
//! of `work_update` (top, bottom, before or after an item). Each item may
//! have a rank (`work_rank_between`); a live column sorts the ranked items
//! by it, before the others in their own order (the last changed first),
//! and a feature's steps the same way among themselves. A move writes the
//! moved item's rank alone, but the first time it lands among items never
//! moved: those above it are ranked then, in the order they show.

use serde_json::Value;

use crate::model::{WorkItem, WorkLink};
use crate::shared::{
    WORK_RANK_MAX_CHARS, compare_work_order, compare_work_rank, work_project_family,
    work_rank_between, work_ranks_between, work_top_project,
};
use crate::store::{WorkError, WorkResult, WorkStore};
use crate::text::js_trim;

/// Where an item goes in its list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkPosition {
    Top,
    Bottom,
    /// Next to an item: among a feature's steps when `feature` is given
    /// (both are its steps), else in that item's column.
    Next {
        id: String,
        after: bool,
        feature: Option<String>,
    },
}

const SHAPE: &str = "position must be top, bottom, {before: <item>} or {after: <item>} (with feature: <item> for a feature's steps)";

fn reference(value: Option<&Value>, what: &str) -> WorkResult<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !js_trim(text).is_empty() => {
            Ok(Some(js_trim(text).to_owned()))
        }
        Some(_) => Err(WorkError::invalid(format!(
            "position.{what} must be an item's id"
        ))),
    }
}

/// `position` as given.
pub fn parse_work_position(value: &Value) -> WorkResult<WorkPosition> {
    match value {
        Value::String(text) => match js_trim(text) {
            "top" => Ok(WorkPosition::Top),
            "bottom" => Ok(WorkPosition::Bottom),
            _ => Err(WorkError::invalid(SHAPE)),
        },
        Value::Object(object) => {
            if object
                .keys()
                .any(|key| !matches!(key.as_str(), "before" | "after" | "feature"))
            {
                return Err(WorkError::invalid(SHAPE));
            }
            let before = reference(object.get("before"), "before")?;
            let after = reference(object.get("after"), "after")?;
            let feature = reference(object.get("feature"), "feature")?;
            match (before, after) {
                (Some(id), None) => Ok(WorkPosition::Next {
                    id,
                    after: false,
                    feature,
                }),
                (None, Some(id)) => Ok(WorkPosition::Next {
                    id,
                    after: true,
                    feature,
                }),
                _ => Err(WorkError::invalid(SHAPE)),
            }
        }
        _ => Err(WorkError::invalid(SHAPE)),
    }
}

fn is_step_of(item: &WorkItem, feature: &str) -> bool {
    item.links
        .iter()
        .any(|link| matches!(link, WorkLink::Part { id } if id == feature))
}

/// A column: the items of a state in the project's family (its top
/// project and every subproject: whatever part of it a board shows keeps
/// this order), as the board sorts them.
fn column<'a>(store: &'a WorkStore, project: &str, state: &str) -> Vec<&'a WorkItem> {
    let projects = store.projects();
    let family = work_project_family(projects, &work_top_project(projects, project));
    let mut out: Vec<&WorkItem> = store
        .items()
        .iter()
        .filter(|item| item.state == state && family.contains(&item.project))
        .collect();
    out.sort_by(|a, b| compare_work_order(a, b));
    out
}

/// A feature's steps, in the user's order, then the board's.
fn steps<'a>(store: &'a WorkStore, feature: &str) -> Vec<&'a WorkItem> {
    let mut out: Vec<&WorkItem> = store
        .items()
        .iter()
        .filter(|item| is_step_of(item, feature))
        .collect();
    out.sort_by(|a, b| compare_work_rank(a.rank.as_deref(), b.rank.as_deref()));
    out
}

fn state_name(state: &str) -> &str {
    match state {
        "you" => "For you",
        "doing" => "Doing",
        "verify" => "Verify",
        "open" => "Open",
        _ => "Done",
    }
}

/// The ranks a move of `moved` (as it will be: its state and project
/// after the change) to `position` writes: the moved item's last, before
/// it those of the items ranked on the way.
pub fn work_place(
    store: &WorkStore,
    moved: &WorkItem,
    position: &WorkPosition,
) -> WorkResult<Vec<(String, String)>> {
    let find = |reference: &str| {
        store
            .find(reference)
            .ok_or_else(|| WorkError::not_found(format!("position: no item {reference}")))
    };
    let refuse_done = |state: &str| {
        if state == "done" {
            Err(WorkError::invalid(
                "position: Done keeps the order its items were done in",
            ))
        } else {
            Ok(())
        }
    };
    let (list, at) = match position {
        WorkPosition::Top | WorkPosition::Bottom => {
            refuse_done(&moved.state)?;
            let list: Vec<&WorkItem> = column(store, &moved.project, &moved.state)
                .into_iter()
                .filter(|item| item.id != moved.id)
                .collect();
            let at = if *position == WorkPosition::Top {
                0
            } else {
                list.len()
            };
            (list, at)
        }
        WorkPosition::Next { id, after, feature } => {
            let target = find(id)?;
            if target.id == moved.id {
                return Err(WorkError::invalid(
                    "position: an item cannot go next to itself",
                ));
            }
            let all = match feature {
                Some(feature) => {
                    let feature = find(feature)?;
                    if !is_step_of(moved, &feature.id) || !is_step_of(target, &feature.id) {
                        return Err(WorkError::invalid(format!(
                            "position: both items must be steps of {}",
                            feature.id
                        )));
                    }
                    steps(store, &feature.id)
                }
                None => {
                    refuse_done(&target.state)?;
                    if target.state != moved.state {
                        return Err(WorkError::invalid(format!(
                            "position: {} is in {}, this item in {}: give the state too, or an item of its own column",
                            target.id,
                            state_name(&target.state),
                            state_name(&moved.state)
                        )));
                    }
                    column(store, &target.project, &target.state)
                }
            };
            let list: Vec<&WorkItem> = all.into_iter().filter(|item| item.id != moved.id).collect();
            let at = list
                .iter()
                .position(|item| item.id == target.id)
                .expect("the target is in its own list");
            (list, if *after { at + 1 } else { at })
        }
    };
    Ok(ranks_for(&list, at, &moved.id))
}

/// The ranks that put an item at `at` of `list` (the list without it).
fn ranks_for(list: &[&WorkItem], at: usize, moved: &str) -> Vec<(String, String)> {
    let mut ranks: Vec<Option<String>> = list.iter().map(|item| item.rank.clone()).collect();
    let mut writes: Vec<(String, String)> = Vec::new();
    // Ranked items come first: the never-moved ones above the place are
    // ranked after them, in the order they show.
    if at > 0 && ranks[at - 1].is_none() {
        let first = ranks
            .iter()
            .position(Option::is_none)
            .expect("an unranked item");
        let base = first.checked_sub(1).and_then(|i| ranks[i].clone());
        for (i, rank) in (first..at).zip(work_ranks_between(base.as_deref(), None, at - first)) {
            ranks[i] = Some(rank.clone());
            writes.push((list[i].id.clone(), rank));
        }
    }
    let previous = at.checked_sub(1).and_then(|i| ranks[i].clone());
    let next = ranks.get(at).cloned().flatten();
    let fits = match (&previous, &next) {
        (Some(previous), Some(next)) => previous < next,
        _ => true,
    };
    let rank = fits
        .then(|| work_rank_between(previous.as_deref(), next.as_deref()))
        .filter(|rank| rank.len() <= WORK_RANK_MAX_CHARS);
    match rank {
        Some(rank) => {
            writes.push((moved.to_owned(), rank));
            writes
        }
        None => {
            // Two equal ranks, or one grown too long: the ranked items and
            // the moved one are ranked anew, evenly.
            let ranked = ranks.iter().take_while(|rank| rank.is_some()).count();
            let mut ordered: Vec<String> =
                list[..ranked].iter().map(|item| item.id.clone()).collect();
            let place = at.min(ranked);
            ordered.insert(place, moved.to_owned());
            let fresh = work_ranks_between(None, None, ordered.len());
            let mut out: Vec<(String, String)> = ordered.into_iter().zip(fresh).collect();
            let mine = out.remove(place);
            out.push(mine);
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::By;

    fn item(id: &str, rank: Option<&str>, updated: &str) -> WorkItem {
        WorkItem {
            id: id.into(),
            project: "p".into(),
            title: id.into(),
            state: "open".into(),
            tags: vec![],
            owner: None,
            source: None,
            links: vec![],
            created_at: updated.into(),
            updated_at: updated.into(),
            done_at: None,
            by: By::User,
            review: None,
            needs_triage: false,
            ask: None,
            answers: None,
            questions: None,
            rank: rank.map(str::to_owned),
        }
    }

    /// The list's ids in their order once the writes are applied.
    fn after(list: &[WorkItem], moved: &WorkItem, writes: &[(String, String)]) -> Vec<String> {
        let mut all: Vec<WorkItem> = list.to_vec();
        all.push(moved.clone());
        for (id, rank) in writes {
            all.iter_mut().find(|item| &item.id == id).unwrap().rank = Some(rank.clone());
        }
        all.sort_by(compare_work_order);
        all.into_iter().map(|item| item.id).collect()
    }

    #[test]
    fn a_move_among_ranked_items_writes_its_own_rank_alone() {
        let list = [
            item("a", Some("F"), "1"),
            item("b", Some("V"), "1"),
            item("c", Some("k"), "1"),
        ];
        let moved = item("m", None, "9");
        let refs: Vec<&WorkItem> = list.iter().collect();
        let writes = ranks_for(&refs, 1, "m");
        assert_eq!(writes, vec![("m".to_owned(), "N".to_owned())]);
        assert_eq!(after(&list, &moved, &writes), ["a", "m", "b", "c"]);
        assert_eq!(ranks_for(&refs, 0, "m").len(), 1);
        assert_eq!(
            after(&list, &moved, &ranks_for(&refs, 3, "m")),
            ["a", "b", "c", "m"]
        );
    }

    #[test]
    fn a_move_below_never_moved_items_ranks_those_above_it() {
        // b and c were never moved: the newest first.
        let list = [
            item("a", Some("V"), "1"),
            item("b", None, "8"),
            item("c", None, "7"),
            item("d", None, "6"),
        ];
        let moved = item("m", None, "9");
        let refs: Vec<&WorkItem> = list.iter().collect();
        let writes = ranks_for(&refs, 3, "m");
        assert_eq!(writes.len(), 3);
        assert_eq!(writes.last().unwrap().0, "m");
        assert_eq!(after(&list, &moved, &writes), ["a", "b", "c", "m", "d"]);
        // The top: one write, whatever is below.
        let writes = ranks_for(&refs, 0, "m");
        assert_eq!(writes.len(), 1);
        assert_eq!(after(&list, &moved, &writes), ["m", "a", "b", "c", "d"]);
    }

    #[test]
    fn equal_ranks_are_ranked_anew() {
        let list = [
            item("a", Some("V"), "2"),
            item("b", Some("V"), "1"),
            item("c", None, "1"),
        ];
        let moved = item("m", None, "9");
        let refs: Vec<&WorkItem> = list.iter().collect();
        let writes = ranks_for(&refs, 1, "m");
        assert_eq!(writes.len(), 3);
        assert_eq!(writes.last().unwrap().0, "m");
        assert_eq!(after(&list, &moved, &writes), ["a", "m", "b", "c"]);
    }

    #[test]
    fn repeated_moves_to_the_same_place_stay_short() {
        let mut list = vec![item("a", Some("V"), "1"), item("b", Some("W"), "1")];
        for n in 0..400 {
            let id = format!("m{n}");
            let refs: Vec<&WorkItem> = list.iter().collect();
            let writes = ranks_for(&refs, 1, &id);
            let mut moved = item(&id, None, "1");
            for (id, rank) in &writes {
                if *id == moved.id {
                    moved.rank = Some(rank.clone());
                } else {
                    list.iter_mut().find(|each| &each.id == id).unwrap().rank = Some(rank.clone());
                }
            }
            list.insert(1, moved);
            list.sort_by(compare_work_order);
            assert_eq!(list[1].id, id);
            assert!(
                list.iter()
                    .all(|each| each.rank.as_ref().unwrap().len() <= WORK_RANK_MAX_CHARS)
            );
        }
    }

    #[test]
    fn positions_parse() {
        assert_eq!(
            parse_work_position(&serde_json::json!("top")).unwrap(),
            WorkPosition::Top
        );
        assert_eq!(
            parse_work_position(&serde_json::json!("bottom")).unwrap(),
            WorkPosition::Bottom
        );
        assert_eq!(
            parse_work_position(&serde_json::json!({"after": "1a2b3c4d", "feature": "5e6f7a8b"}))
                .unwrap(),
            WorkPosition::Next {
                id: "1a2b3c4d".into(),
                after: true,
                feature: Some("5e6f7a8b".into())
            }
        );
        for bad in [
            serde_json::json!("middle"),
            serde_json::json!({}),
            serde_json::json!({"before": "a", "after": "b"}),
            serde_json::json!({"before": 3}),
            serde_json::json!({"before": "a", "under": "b"}),
            serde_json::json!(4),
        ] {
            assert!(parse_work_position(&bad).is_err(), "{bad}");
        }
    }
}
