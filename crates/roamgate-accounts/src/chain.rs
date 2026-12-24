//! The account chain: when an account has crossed its lines, and which
//! account comes next. Pure functions over the accounts' usage readings.
//!
//! Adapted from clauth (https://github.com/uwuclxdy/clauth, MIT licence,
//! Copyright (c) 2026 cloudy), src/fallback.rs: the 5-hour line (95 %) and
//! the weekly line (98 %) judged on live windows only (a window whose reset
//! has passed has headroom again), the per-model weekly windows judged at
//! the weekly line, the 100 % hard cap, the per-account line overrides,
//! the preferred account and its days, the last resort, the walk orders
//! (the chain's own order, the soonest weekly reset, the most headroom)
//! and the burn-aware projection (an account whose recent burn would
//! cross a line before the next reading counts as crossed). clauth's spend
//! budget is left out (D10).

use crate::usage::{UsageSample, UsageWindow};

/// The default 5-hour line (percent used).
pub const DEFAULT_FIVE_HOUR_LINE: f64 = 95.0;
/// The default weekly line, for the aggregate and per-model weeks.
pub const DEFAULT_WEEKLY_LINE: f64 = 98.0;
/// No account serves past this.
pub const HARD_CAP: f64 = 100.0;
/// How far ahead the burn-aware projection looks (ms): about two readings.
pub const PROJECTION_MS: i64 = 3 * 60_000;
/// How far under its line (percent points, on every live window) an
/// account must be to take sessions the chain moves: one a little under
/// its line would be crossed again by the first sessions it takes.
pub const TARGET_MARGIN: f64 = 5.0;
/// What a session the chain moves onto an account is taken to use of it
/// before the next reading (percent points): the sessions one walk moves
/// spread over the accounts with room instead of all going to the first.
pub const SESSION_SHARE: f64 = 2.0;

/// The lines an account is judged at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    pub five_hour: f64,
    pub weekly: f64,
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            five_hour: DEFAULT_FIVE_HOUR_LINE,
            weekly: DEFAULT_WEEKLY_LINE,
        }
    }
}

/// In which order the walk tries the accounts with headroom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WalkOrder {
    /// The chain's own order.
    #[default]
    Chain,
    /// The account whose weekly window resets first.
    SoonestWeeklyReset,
    /// The account with the most headroom left.
    MostHeadroom,
}

impl WalkOrder {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "chain" => Some(Self::Chain),
            "soonest_reset" => Some(Self::SoonestWeeklyReset),
            "most_headroom" => Some(Self::MostHeadroom),
            _ => None,
        }
    }
}

/// One account of the chain, as the walk sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// The profile's name.
    pub name: String,
    /// `claude`, `codex` or `agy`.
    pub agent: String,
    pub signed_in: bool,
    /// Its last reading's windows (none: unknown, judged as headroom).
    pub windows: Vec<UsageWindow>,
    /// Its recent readings, oldest first, for the projection.
    pub history: Vec<UsageSample>,
    /// Its own lines, when it overrides the chain's.
    pub lines: Option<Lines>,
    /// When its last good reading was taken (epoch ms; None: never).
    pub read_at: Option<i64>,
}

/// The chain's settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chain {
    pub lines: Lines,
    pub walk: WalkOrder,
    /// Taken first on its days when it has headroom.
    pub preferred: Option<String>,
    /// The preferred account's days (0 Sunday to 6 Saturday); none: every
    /// day.
    pub preferred_days: Vec<u8>,
    /// Taken only when no other account has headroom (still not past the
    /// hard cap).
    pub last_resort: Option<String>,
}

fn reset_ms(window: &UsageWindow) -> Option<i64> {
    window
        .resets_at
        .as_deref()
        .and_then(roamgate_base::log::parse_iso_millis)
}

/// A window counts while its reset is still ahead (clauth's `window_live`).
pub fn window_live(window: &UsageWindow, now_ms: i64) -> bool {
    reset_ms(window).is_some_and(|reset| now_ms < reset)
}

fn is_five_hour(window: &UsageWindow) -> bool {
    window.label == "5h" || window.label.starts_with("5h ")
}

/// The line a window is judged at.
fn line_for(window: &UsageWindow, lines: Lines) -> f64 {
    if is_five_hour(window) {
        lines.five_hour
    } else {
        lines.weekly
    }
}

/// The burn rate of a window (percent per ms) over the member's recent
/// readings, when they rise.
fn burn_rate(member: &Member, window: &UsageWindow, now_ms: i64) -> Option<f64> {
    let samples: Vec<&UsageSample> = member
        .history
        .iter()
        .filter(|sample| sample.label == window.label && sample.at <= now_ms)
        .collect();
    let (first, last) = (samples.first()?, samples.last()?);
    let span = last.at - first.at;
    if span <= 0 || last.utilization < first.utilization {
        return None;
    }
    Some((last.utilization - first.utilization) / span as f64)
}

/// Why a member is off the walk: the window and its reading.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossing {
    pub label: String,
    pub utilization: f64,
    pub line: f64,
    /// Crossed by the projection, not yet by the reading.
    pub projected: bool,
}

/// The first live window past its line (or projected to cross it within
/// [`PROJECTION_MS`]); None: headroom. `cap` judges every window at the
/// hard cap instead.
pub fn crossing(member: &Member, chain: &Chain, now_ms: i64, cap: bool) -> Option<Crossing> {
    let lines = member.lines.unwrap_or(chain.lines);
    for window in &member.windows {
        if !window_live(window, now_ms) {
            continue;
        }
        let line = if cap {
            HARD_CAP
        } else {
            line_for(window, lines)
        };
        if window.utilization >= line {
            return Some(Crossing {
                label: window.label.clone(),
                utilization: window.utilization,
                line,
                projected: false,
            });
        }
        if !cap
            && let Some(rate) = burn_rate(member, window, now_ms)
            && window.utilization + rate * PROJECTION_MS as f64 >= line
        {
            return Some(Crossing {
                label: window.label.clone(),
                utilization: window.utilization,
                line,
                projected: true,
            });
        }
    }
    None
}

/// The least headroom of a member's live windows (100 when none).
fn headroom(member: &Member, now_ms: i64) -> f64 {
    member
        .windows
        .iter()
        .filter(|window| window_live(window, now_ms))
        .map(|window| 100.0 - window.utilization)
        .fold(100.0, f64::min)
}

/// When a member's weekly window resets (None: unknown, walked last).
fn weekly_reset(member: &Member, now_ms: i64) -> Option<i64> {
    member
        .windows
        .iter()
        .filter(|window| window.label == "7d" || window.label.starts_with("7d "))
        .filter(|window| window_live(window, now_ms))
        .filter_map(reset_ms)
        .min()
}

/// The weekday of `now_ms` (0 Sunday) at UTC offset `offset_ms`.
pub fn weekday(now_ms: i64, offset_ms: i64) -> u8 {
    // 1970-01-01 was a Thursday (4).
    ((((now_ms + offset_ms).div_euclid(86_400_000)) + 4).rem_euclid(7)) as u8
}

fn preferred_today(chain: &Chain, today: u8) -> bool {
    chain.preferred_days.is_empty() || chain.preferred_days.contains(&today)
}

/// The members in walk order, those without headroom left out. `agent`
/// keeps only that agent's members; `except` leaves one out (the account
/// being left).
pub fn walk<'m>(
    chain: &Chain,
    members: &'m [Member],
    except: Option<&str>,
    agent: Option<&str>,
    now_ms: i64,
    today: u8,
) -> Vec<&'m Member> {
    let mut open: Vec<(usize, &Member)> = members
        .iter()
        .enumerate()
        .filter(|(_, member)| {
            member.signed_in
                && Some(member.name.as_str()) != except
                && agent.is_none_or(|agent| member.agent == agent)
                && Some(&member.name) != chain.last_resort.as_ref()
                && crossing(member, chain, now_ms, false).is_none()
        })
        .collect();
    match chain.walk {
        WalkOrder::Chain => {}
        WalkOrder::SoonestWeeklyReset => open.sort_by_key(|(index, member)| {
            (weekly_reset(member, now_ms).unwrap_or(i64::MAX), *index)
        }),
        WalkOrder::MostHeadroom => open.sort_by(|(a_index, a), (b_index, b)| {
            headroom(b, now_ms)
                .total_cmp(&headroom(a, now_ms))
                .then(a_index.cmp(b_index))
        }),
    }
    if let Some(preferred) = &chain.preferred
        && preferred_today(chain, today)
        && let Some(at) = open
            .iter()
            .position(|(_, member)| &member.name == preferred)
    {
        let first = open.remove(at);
        open.insert(0, first);
    }
    let mut walked: Vec<&Member> = open.into_iter().map(|(_, member)| member).collect();
    // The last resort: when nothing else has headroom, still below the cap.
    if walked.is_empty()
        && let Some(last) = &chain.last_resort
        && let Some(member) = members.iter().find(|member| {
            &member.name == last
                && member.signed_in
                && Some(member.name.as_str()) != except
                && agent.is_none_or(|agent| member.agent == agent)
                && crossing(member, chain, now_ms, true).is_none()
        })
    {
        walked.push(member);
    }
    walked
}

/// How far a member is under its lines (percent points): the least of its
/// live windows'. A window it has no reading of (perso without a 5-hour
/// window) is no data, not full: 100 with none at all.
pub fn room(member: &Member, chain: &Chain, now_ms: i64) -> f64 {
    let lines = member.lines.unwrap_or(chain.lines);
    member
        .windows
        .iter()
        .filter(|window| window_live(window, now_ms))
        .map(|window| line_for(window, lines) - window.utilization)
        .fold(100.0, f64::min)
}

/// Where a session the chain moves goes: the first of the walk with room
/// for it, `TARGET_MARGIN` under its lines once the sessions already sent
/// there by the same walk (`sent`, by name) took `SESSION_SHARE` each;
/// when none has that room, the first of the walk, as before.
pub fn spread_move<'m>(
    chain: &Chain,
    members: &'m [Member],
    except: Option<&str>,
    sent: &std::collections::HashMap<String, usize>,
    now_ms: i64,
    today: u8,
) -> Option<&'m Member> {
    let walked = walk(chain, members, except, None, now_ms, today);
    walked
        .iter()
        .copied()
        .find(|member| {
            let taken = sent.get(&member.name).copied().unwrap_or(0) as f64 * SESSION_SHARE;
            room(member, chain, now_ms) - taken >= TARGET_MARGIN
        })
        .or_else(|| walked.first().copied())
}

/// A move the chain makes, and the reading behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub from: String,
    pub to: String,
    /// The window that made it move (None: the preferred account's day).
    pub crossing: Option<Crossing>,
}

/// Where the global default goes: away from an account past its lines to
/// the first of the walk, or back to the preferred account on its days.
/// None: it stays.
pub fn default_move(
    chain: &Chain,
    members: &[Member],
    current: &str,
    now_ms: i64,
    today: u8,
) -> Option<Move> {
    let current_member = members.iter().find(|member| member.name == current);
    let crossed = current_member.and_then(|member| crossing(member, chain, now_ms, false));
    if let Some(crossed) = crossed {
        let next = walk(chain, members, Some(current), None, now_ms, today)
            .into_iter()
            .next()?;
        return Some(Move {
            from: current.to_owned(),
            to: next.name.clone(),
            crossing: Some(crossed),
        });
    }
    // Back on the preferred account on its days, once it has headroom.
    let preferred = chain.preferred.as_ref()?;
    if preferred == current || !preferred_today(chain, today) || current_member.is_none() {
        return None;
    }
    let first = walk(chain, members, None, None, now_ms, today)
        .into_iter()
        .next()?;
    (&first.name == preferred).then(|| Move {
        from: current.to_owned(),
        to: preferred.clone(),
        crossing: None,
    })
}

/// Where a session limited on `current` goes: the first of the walk with
/// room for it ([`spread_move`]), the limited account left out (its limit
/// is known now, whatever its last reading said).
pub fn limit_move<'m>(
    chain: &Chain,
    members: &'m [Member],
    current: &str,
    now_ms: i64,
    today: u8,
) -> Option<&'m Member> {
    spread_move(
        chain,
        members,
        Some(current),
        &std::collections::HashMap::new(),
        now_ms,
        today,
    )
}

/// How far under its line a window must be for the chain to return to its
/// account when that window has not reset since the move (percent points).
pub const RETURN_MARGIN: f64 = 5.0;
/// A reading older than this (ms) never makes the chain return: it waits
/// for a newer one (a rate-limited poll keeps the last one, as cached).
pub const RETURN_FRESH_MS: i64 = 15 * 60_000;
/// How long a session stays on the account the chain moved it to before
/// any return (ms): a return never follows a move within minutes.
pub const RETURN_DWELL_MS: i64 = 15 * 60_000;

/// How long a window lasts (ms), from its label: `5h...` or `7d...`.
fn period_ms(window: &UsageWindow) -> Option<i64> {
    if is_five_hour(window) {
        Some(5 * 3_600_000)
    } else if window.label == "7d" || window.label.starts_with("7d ") {
        Some(7 * 86_400_000)
    } else {
        None
    }
}

/// Whether a window started again after `since`: it reset since then.
fn reset_since(window: &UsageWindow, since: i64) -> bool {
    match (reset_ms(window), period_ms(window)) {
        (Some(reset), Some(period)) => reset - period > since,
        _ => false,
    }
}

/// Why the chain may return to a member the chain moved away from at
/// `since`: a move of known time at least [`RETURN_DWELL_MS`] ago, signed
/// in, a fresh reading, no line crossed (nor projected), at least one of
/// its windows reset since the move (or no longer live), and each other
/// window under its line by [`RETURN_MARGIN`]. An account merely under its
/// line, with no reset since the move, is not one to go back to: the move
/// away may have been its limit (a reading lags). Some: the reading that
/// says so (`5h reset, 7d at 53.0%`); None: not yet (and never for a move
/// of unknown time).
pub fn ready_to_return(
    member: &Member,
    chain: &Chain,
    now_ms: i64,
    since: Option<i64>,
) -> Option<String> {
    let since = since?;
    if now_ms - since < RETURN_DWELL_MS {
        return None;
    }
    if !member.signed_in
        || member
            .read_at
            .is_none_or(|read_at| now_ms - read_at > RETURN_FRESH_MS)
        || crossing(member, chain, now_ms, false).is_some()
    {
        return None;
    }
    let lines = member.lines.unwrap_or(chain.lines);
    let mut words = Vec::new();
    let mut any_reset = false;
    for window in &member.windows {
        if !window_live(window, now_ms) {
            any_reset = true;
            words.push(format!("{} reset", window.label));
            continue;
        }
        let reset = reset_since(window, since);
        any_reset |= reset;
        if !reset && window.utilization > line_for(window, lines) - RETURN_MARGIN {
            return None;
        }
        words.push(if reset {
            format!("{} reset, at {:.1}%", window.label, window.utilization)
        } else {
            format!("{} at {:.1}%", window.label, window.utilization)
        });
    }
    if !any_reset && !member.windows.is_empty() {
        return None;
    }
    Some(if words.is_empty() {
        "no reading past its lines".to_owned()
    } else {
        words.join(", ")
    })
}

/// How near a window's reset is to a usage limit's for that limit to be
/// the window's: Claude Code rounds the reset it says to the minute, the
/// readings say it to the second.
pub const LIMIT_RESET_SLACK_MS: i64 = 10 * 60_000;
/// How full a window that a usage limit is said for reads at least (a
/// reading taken a little before the limit).
pub const LIMITED_AT: f64 = 90.0;

/// Whose a usage limit that resets at `resets_at` is: the `agent`'s member
/// with a window at least [`LIMITED_AT`] full whose reset is within
/// [`LIMIT_RESET_SLACK_MS`] of it (the fullest when several are). None: no
/// reading says.
pub fn limited_by<'a>(members: &'a [Member], agent: &str, resets_at: i64) -> Option<&'a Member> {
    members
        .iter()
        .filter(|member| member.agent == agent)
        .filter_map(|member| {
            let fullest = member
                .windows
                .iter()
                .filter(|window| window.utilization >= LIMITED_AT)
                .filter(|window| {
                    reset_ms(window)
                        .is_some_and(|reset| (reset - resets_at).abs() <= LIMIT_RESET_SLACK_MS)
                })
                .map(|window| window.utilization)
                .fold(None, |best: Option<f64>, each| {
                    Some(best.map_or(each, |best| best.max(each)))
                })?;
            Some((member, fullest))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(member, _)| member)
}

/// A return of the chain: back to an earlier account once it is ready.
#[derive(Clone, Debug, PartialEq)]
pub struct Return {
    pub from: String,
    pub to: String,
    /// The reading of the account it returns to ([`ready_to_return`]).
    pub reading: String,
}

/// Where something the chain moved to `current` (at `since`) returns: the
/// earliest member of the chain before it that is ready again
/// ([`ready_to_return`]; the last resort never). None: it stays, also on
/// the preferred account on its day.
pub fn return_move(
    chain: &Chain,
    members: &[Member],
    current: &str,
    since: Option<i64>,
    now_ms: i64,
    today: u8,
) -> Option<Return> {
    let at = members.iter().position(|member| member.name == current)?;
    if chain.preferred.as_deref() == Some(current) && preferred_today(chain, today) {
        return None;
    }
    members[..at]
        .iter()
        .filter(|member| Some(&member.name) != chain.last_resort.as_ref())
        .find_map(|member| {
            let reading = ready_to_return(member, chain, now_ms, since)?;
            Some(Return {
                from: current.to_owned(),
                to: member.name.clone(),
                reading,
            })
        })
}

/// The log line of a return.
pub fn return_log(back: &Return, why: &str) -> String {
    format!("{why}: {} -> {} ({})", back.from, back.to, back.reading)
}

/// The log line of a move: from, to, and the reading that caused it.
pub fn move_log(movement: &Move, why: &str) -> String {
    match &movement.crossing {
        Some(crossing) => format!(
            "{why}: {} -> {} ({} at {:.1}% {} line {:.0}%)",
            movement.from,
            movement.to,
            crossing.label,
            crossing.utilization,
            if crossing.projected {
                "projected past its"
            } else {
                "past its"
            },
            crossing.line
        ),
        None => format!(
            "{why}: {} -> {} (the preferred account's day)",
            movement.from, movement.to
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn window(label: &str, utilization: f64, resets_in: i64) -> UsageWindow {
        UsageWindow {
            label: label.into(),
            utilization,
            resets_at: Some(roamgate_base::log::iso_millis(NOW + resets_in)),
        }
    }

    fn member(name: &str, windows: Vec<UsageWindow>) -> Member {
        Member {
            name: name.into(),
            agent: "claude".into(),
            signed_in: true,
            windows,
            ..Member::default()
        }
    }

    fn names(walked: &[&Member]) -> Vec<String> {
        walked.iter().map(|member| member.name.clone()).collect()
    }

    #[test]
    fn a_limit_is_the_account_whose_full_window_resets_then() {
        // 2026-12-15: a Mac pane stopped by Acme's 5h limit (reset
        // 12:50) while the own sign-in followed work (reset 15:40).
        let limit = NOW + HOUR + 61_000;
        let members = vec![
            member("work", vec![window("5h", 47.0, 4 * HOUR)]),
            member("perso", vec![window("5h", 20.0, 2 * HOUR)]),
            member("Acme", vec![window("5h", 100.0, HOUR)]),
        ];
        assert_eq!(
            limited_by(&members, "claude", limit).map(|m| m.name.as_str()),
            Some("Acme")
        );
        // Another agent's member is never it.
        assert!(limited_by(&members, "codex", limit).is_none());
        // A full window resetting at another time is not this limit.
        assert!(limited_by(&members, "claude", NOW + 3 * HOUR).is_none());
        // A window resetting then but far from full is not either.
        let low = vec![member("work", vec![window("5h", 60.0, HOUR)])];
        assert!(limited_by(&low, "claude", limit).is_none());
        // Two candidates: the fullest.
        let two = vec![
            member("a", vec![window("5h", 92.0, HOUR)]),
            member("b", vec![window("7d", 100.0, HOUR + 120_000)]),
        ];
        assert_eq!(
            limited_by(&two, "claude", limit).map(|m| m.name.as_str()),
            Some("b")
        );
    }

    #[test]
    fn the_lines_are_judged_on_live_windows_only() {
        let chain = Chain::default();
        let at = |w| crossing(&member("a", vec![w]), &chain, NOW, false);
        assert!(at(window("5h", 94.9, HOUR)).is_none());
        assert_eq!(at(window("5h", 95.0, HOUR)).unwrap().line, 95.0);
        assert!(at(window("7d", 97.0, HOUR)).is_none());
        assert!(at(window("7d", 98.0, HOUR)).is_some());
        // A per-model week is judged at the weekly line.
        assert!(at(window("7d opus", 98.5, HOUR)).is_some());
        // agy's groups too.
        assert!(at(window("5h gemini models", 96.0, HOUR)).is_some());
        // A window whose reset passed has headroom again.
        assert!(at(window("5h", 100.0, -1)).is_none());
        // No reading: headroom.
        assert!(crossing(&member("a", vec![]), &chain, NOW, false).is_none());
    }

    #[test]
    fn an_account_s_own_lines_win_and_the_cap_is_absolute() {
        let chain = Chain::default();
        let mut low = member("a", vec![window("5h", 80.0, HOUR)]);
        low.lines = Some(Lines {
            five_hour: 75.0,
            weekly: 90.0,
        });
        assert!(crossing(&low, &chain, NOW, false).is_some());
        assert!(crossing(&low, &chain, NOW, true).is_none());
        let full = member("b", vec![window("7d", 100.0, HOUR)]);
        assert_eq!(crossing(&full, &chain, NOW, true).unwrap().line, 100.0);
    }

    #[test]
    fn a_fast_burn_counts_as_crossed_before_the_reading_does() {
        let chain = Chain::default();
        let mut hot = member("a", vec![window("5h", 90.0, HOUR)]);
        hot.history = vec![
            UsageSample {
                at: NOW - 3 * 60_000,
                label: "5h".into(),
                utilization: 84.0,
            },
            UsageSample {
                at: NOW,
                label: "5h".into(),
                utilization: 90.0,
            },
        ];
        let crossed = crossing(&hot, &chain, NOW, false).unwrap();
        assert!(crossed.projected);
        // A slow burn does not.
        hot.history[0].utilization = 89.9;
        assert!(crossing(&hot, &chain, NOW, false).is_none());
    }

    #[test]
    fn the_walk_orders_and_skips() {
        let mut chain = Chain::default();
        let members = vec![
            member("work", vec![window("5h", 96.0, HOUR)]),
            member("perso", vec![window("7d", 50.0, 5 * 24 * HOUR)]),
            member("spare", vec![window("7d", 10.0, 2 * 24 * HOUR)]),
            Member {
                signed_in: false,
                ..member("out", vec![])
            },
        ];
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 0)),
            ["perso", "spare"]
        );
        chain.walk = WalkOrder::SoonestWeeklyReset;
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 0)),
            ["spare", "perso"]
        );
        chain.walk = WalkOrder::MostHeadroom;
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 0)),
            ["spare", "perso"]
        );
        chain.walk = WalkOrder::Chain;
        // The preferred account first on its days only.
        chain.preferred = Some("spare".into());
        chain.preferred_days = vec![0];
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 0)),
            ["spare", "perso"]
        );
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 3)),
            ["perso", "spare"]
        );
        // Only one agent's accounts.
        assert!(walk(&chain, &members, None, Some("codex"), NOW, 0).is_empty());
    }

    #[test]
    fn the_last_resort_comes_only_when_nothing_else_can() {
        let chain = Chain {
            last_resort: Some("spare".into()),
            ..Chain::default()
        };
        let mut members = vec![
            member("work", vec![window("5h", 50.0, HOUR)]),
            member("spare", vec![window("5h", 97.0, HOUR)]),
        ];
        assert_eq!(names(&walk(&chain, &members, None, None, NOW, 0)), ["work"]);
        members[0].windows[0].utilization = 99.0;
        // Past its soft line, below the cap: still taken last.
        assert_eq!(
            names(&walk(&chain, &members, None, None, NOW, 0)),
            ["spare"]
        );
        members[1].windows[0].utilization = 100.0;
        assert!(walk(&chain, &members, None, None, NOW, 0).is_empty());
    }

    #[test]
    fn the_default_moves_on_a_crossing_and_back_on_the_preferred_day() {
        let mut chain = Chain::default();
        let members = vec![
            member("work", vec![window("5h", 95.5, HOUR)]),
            member("perso", vec![window("5h", 10.0, HOUR)]),
        ];
        let moved = default_move(&chain, &members, "work", NOW, 0).unwrap();
        assert_eq!((moved.from.as_str(), moved.to.as_str()), ("work", "perso"));
        assert_eq!(
            move_log(&moved, "default account"),
            "default account: work -> perso (5h at 95.5% past its line 95%)"
        );
        assert!(default_move(&chain, &members, "perso", NOW, 0).is_none());
        chain.preferred = Some("perso".into());
        let back = default_move(&chain, &members, "work", NOW, 0).unwrap();
        assert_eq!(back.to, "perso");
        // Nowhere to go: it stays.
        let spent = vec![member("work", vec![window("5h", 99.0, HOUR)])];
        assert!(default_move(&Chain::default(), &spent, "work", NOW, 0).is_none());
    }

    #[test]
    fn a_limited_session_leaves_its_account_whatever_its_reading() {
        let chain = Chain::default();
        let members = vec![
            member("work", vec![window("5h", 20.0, HOUR)]),
            member("perso", vec![]),
        ];
        assert_eq!(
            limit_move(&chain, &members, "work", NOW, 0).unwrap().name,
            "perso"
        );
        assert!(limit_move(&chain, &members[..1], "work", NOW, 0).is_none());
    }

    /// `contract/vectors/account-chain.json`: the return after a reset.
    #[test]
    fn the_return_vectors() {
        use serde_json::Value;
        const MINUTE: i64 = 60_000;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contract/vectors/account-chain.json"
        );
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let number = |value: &Value, key: &str| value.get(key).and_then(Value::as_f64);
        let text =
            |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        for case in doc["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let raw = &case["chain"];
            let lines = Lines {
                five_hour: number(raw, "five_hour_line").unwrap(),
                weekly: number(raw, "weekly_line").unwrap(),
            };
            let chain = Chain {
                lines,
                preferred: text(raw, "preferred"),
                preferred_days: raw
                    .get("preferred_days")
                    .and_then(Value::as_array)
                    .map(|days| days.iter().map(|day| day.as_u64().unwrap() as u8).collect())
                    .unwrap_or_default(),
                last_resort: text(raw, "last_resort"),
                ..Chain::default()
            };
            let members: Vec<Member> = case["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|raw| Member {
                    name: text(raw, "name").unwrap(),
                    agent: text(raw, "agent").unwrap_or_else(|| "claude".into()),
                    signed_in: raw.get("signed_in") != Some(&Value::Bool(false)),
                    read_at: number(raw, "read_ago").map(|ago| NOW - ago as i64 * MINUTE),
                    lines: raw.get("lines").map(|own| Lines {
                        five_hour: number(own, "five_hour").unwrap_or(lines.five_hour),
                        weekly: number(own, "weekly").unwrap_or(lines.weekly),
                    }),
                    windows: raw["windows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|window| UsageWindow {
                            label: text(window, "label").unwrap(),
                            utilization: number(window, "utilization").unwrap(),
                            resets_at: number(window, "resets_in").map(|minutes| {
                                roamgate_base::log::iso_millis(NOW + minutes as i64 * MINUTE)
                            }),
                        })
                        .collect(),
                    ..Member::default()
                })
                .collect();
            let since = number(case, "since_ago").map(|ago| NOW - ago as i64 * MINUTE);
            let got = return_move(
                &chain,
                &members,
                case["current"].as_str().unwrap(),
                since,
                NOW,
                case["today"].as_u64().unwrap() as u8,
            );
            let want = &case["result"];
            match got {
                Some(back) => {
                    assert_eq!(Some(back.to.as_str()), want["to"].as_str(), "{name}");
                    assert_eq!(
                        Some(back.reading.as_str()),
                        want["reading"].as_str(),
                        "{name}"
                    );
                    assert_eq!(back.from, case["current"].as_str().unwrap(), "{name}");
                }
                None => assert!(want.is_null(), "{name}: stayed"),
            }
        }
    }

    #[test]
    fn weekdays_count_from_sunday() {
        // 2026-11-26 is a Thursday.
        let thursday = roamgate_base::log::parse_iso_millis("2026-11-26T12:00:00.000Z").unwrap();
        assert_eq!(weekday(thursday, 0), 4);
        assert_eq!(weekday(thursday, 13 * HOUR), 5);
    }
}
