//! What the chat says of a turn an agent's provider failed
//! ([`crate::acp::turn_error_of`]'s `turn_error` on a `result` event), or
//! of a turn that ended without a word (`silent`), and the usage-limit
//! stop the usage limit resumer is given for it (the lease's
//! `limit_stop`, listed by `conversation.owned_panes`).

use roamgate_agents::js::{self, Obj};
use roamgate_base::log::parse_iso_millis;
use roamgate_base::settings::sections::limit_kind_label;
use serde_json::{Value, json};

fn text<'a>(error: &'a Obj, key: &str) -> Option<&'a str> {
    error
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// When the limit resets (epoch ms): its `resets_at` (unix seconds or ms,
/// or an RFC 3339 date), else `retry_after` seconds from `now`.
pub fn resets_at(error: &Obj, now: i64) -> Option<i64> {
    let at = match error.get("resets_at") {
        Some(Value::Number(n)) => n.as_f64().filter(|n| n.is_finite() && *n > 0.0).map(|n| {
            if n < 1e12 {
                (n * 1000.0) as i64
            } else {
                n as i64
            }
        }),
        Some(Value::String(date)) => parse_iso_millis(date),
        _ => None,
    };
    at.or_else(|| {
        let after = error.get("retry_after")?.as_f64()?;
        (after.is_finite() && after > 0.0).then(|| now + (after * 1000.0) as i64)
    })
}

/// "42 min", "2 h 5 min": how long until `at`.
fn wait_words(at: i64, now: i64) -> String {
    let minutes = ((at - now).max(0) + 59_999) / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// The chat's notice of a failed turn of `agent`: `(kind, text)`,
/// `usage_limit` ("Codex usage limit reached (via proxy), resets in 42
/// min") or `turn_failed` (a provider's failure, or an error the agent
/// does not explain, `kind` `error`: "Maki could not finish the turn:
/// rate limited, try again in a moment").
pub fn notice(agent: &str, error: &Obj, now: i64) -> (&'static str, String) {
    let provider = text(error, "provider");
    let model = text(error, "model");
    let message = text(error, "message");
    if js::sv(error.get("kind")) == "usage_limit" {
        // Whose limit it is: the subscription's when the agent knows it,
        // reached through the provider; else the provider's.
        // Its window, as Claude's and Codex's pauses name theirs.
        let window = text(error, "window")
            .map(|window| format!("{} ", limit_kind_label(window)))
            .unwrap_or_default();
        let mut words = match (text(error, "subscription"), provider) {
            (Some(plan), Some(provider)) => {
                format!("{plan} {window}usage limit reached (via {provider})")
            }
            (Some(plan), None) => format!("{plan} {window}usage limit reached"),
            (None, Some(provider)) => {
                let words = format!("{window}usage limit of the {provider} provider reached");
                let mut chars = words.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect())
                    .unwrap_or(words)
            }
            (None, None) => format!("The provider's {window}usage limit was reached"),
        };
        if let Some(model) = model {
            words.push_str(&format!(" with {model}"));
        }
        match resets_at(error, now) {
            Some(at) if at > now => {
                words.push_str(&format!("; it resets in {}", wait_words(at, now)))
            }
            _ => {}
        }
        if let Some(message) = message {
            words.push_str(&format!(": {message}"));
        }
        return ("usage_limit", words);
    }
    if js::sv(error.get("kind")) == "error" {
        return (
            "turn_failed",
            match message {
                Some(message) => format!("{agent} could not finish the turn: {message}"),
                None => format!("{agent} could not finish the turn"),
            },
        );
    }
    let mut words = match provider {
        Some(provider) => format!("The {provider} provider failed"),
        None => "The provider failed".to_owned(),
    };
    if let Some(model) = model {
        words.push_str(&format!(" with {model}"));
    }
    if let Some(message) = message {
        words.push_str(&format!(": {message}"));
    }
    ("turn_failed", words)
}

/// What the chat says of a turn that ended without a word.
pub fn silent_notice(agent: &str) -> String {
    format!("{agent} ended the turn without answering")
}

/// The usage-limit stop a failed turn is, for the usage limit resumer:
/// `{kind, resets_at, stopped_at, message}` (its `UsageLimitStop`), None
/// unless it is a usage limit whose reset is known.
pub fn limit_stop(error: &Obj, now: i64) -> Option<Obj> {
    if js::sv(error.get("kind")) != "usage_limit" {
        return None;
    }
    let resets_at = resets_at(error, now)?;
    json!({
        // The window names the pause ("The 5-hour limit resets at ...").
        "kind": text(error, "window").unwrap_or("usage"),
        "resets_at": resets_at,
        "stopped_at": now,
        "message": notice("", error, now).1,
    })
    .as_object()
    .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(value: Value) -> Obj {
        value.as_object().cloned().unwrap()
    }

    const NOW: i64 = 1_797_000_000_000;

    #[test]
    fn a_usage_limit_says_whose_and_when_it_resets() {
        let limit = error(json!({
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": "Codex", "message": null, "retry_after": null,
            "resets_at": (NOW + 42 * 60_000) / 1000,
        }));
        assert_eq!(
            notice("Maki", &limit, NOW),
            (
                "usage_limit",
                "Codex usage limit reached (via proxy) with gpt-6.1-sol; it resets in 42 min"
                    .into()
            )
        );
        assert_eq!(
            limit_stop(&limit, NOW).map(Value::Object),
            Some(json!({
                "kind": "usage",
                "resets_at": NOW + 42 * 60_000,
                "stopped_at": NOW,
                "message": "Codex usage limit reached (via proxy) with gpt-6.1-sol; it resets in 42 min",
            }))
        );
    }

    #[test]
    fn a_reset_is_a_date_or_seconds_to_wait_and_may_be_unknown() {
        let dated = error(json!({"kind": "usage_limit", "resets_at": "2026-12-12T20:00:00Z"}));
        assert_eq!(
            resets_at(&dated, NOW),
            parse_iso_millis("2026-12-12T20:00:00Z")
        );
        let waited = error(json!({"kind": "usage_limit", "retry_after": 125}));
        assert_eq!(resets_at(&waited, NOW), Some(NOW + 125_000));
        assert_eq!(
            notice("Maki", &waited, NOW).1,
            "The provider's usage limit was reached; it resets in 3 min"
        );
        let unknown = error(
            json!({"kind": "usage_limit", "provider": "proxy", "message": "The usage limit has been reached"}),
        );
        assert_eq!(
            notice("Maki", &unknown, NOW).1,
            "Usage limit of the proxy provider reached: The usage limit has been reached"
        );
        // No reset known: nothing to resume at; the chat still says it.
        assert_eq!(limit_stop(&unknown, NOW), None);
    }

    #[test]
    fn another_provider_failure_is_an_error_notice_and_no_limit() {
        let failed = error(
            json!({"kind": "provider_error", "provider": "proxy", "model": "m", "message": "HTTP 500"}),
        );
        assert_eq!(
            notice("Maki", &failed, NOW),
            (
                "turn_failed",
                "The proxy provider failed with m: HTTP 500".into()
            )
        );
        assert_eq!(limit_stop(&failed, NOW), None);
    }

    #[test]
    fn an_error_the_agent_does_not_explain_is_said_in_its_words() {
        let plain =
            error(json!({"kind": "error", "message": "rate limited, try again in a moment"}));
        assert_eq!(
            notice("Maki", &plain, NOW),
            (
                "turn_failed",
                "Maki could not finish the turn: rate limited, try again in a moment".into()
            )
        );
        assert_eq!(limit_stop(&plain, NOW), None);
    }

    #[test]
    fn maki_s_usage_limit_with_nothing_known_but_its_words() {
        let limit = error(json!({
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": null, "message": "The usage limit has been reached",
            "retry_after": null, "resets_at": null,
        }));
        assert_eq!(
            notice("Maki", &limit, NOW).1,
            "Usage limit of the proxy provider reached with gpt-6.1-sol: The usage limit has been reached"
        );
        assert_eq!(limit_stop(&limit, NOW), None);
    }

    #[test]
    fn the_limit_s_window_is_named_and_kept_for_the_pause() {
        let limit = error(json!({
            "kind": "usage_limit", "provider": "proxy", "model": "gpt-6.1-sol",
            "subscription": "Codex", "window": "five_hour", "message": null,
            "retry_after": null, "resets_at": "2026-12-12T22:00:00Z",
        }));
        let now = parse_iso_millis("2026-12-12T20:30:00Z").unwrap();
        assert_eq!(
            notice("Maki", &limit, now).1,
            "Codex 5-hour usage limit reached (via proxy) with gpt-6.1-sol; it resets in 1 h 30 min"
        );
        let stop = limit_stop(&limit, now).unwrap();
        assert_eq!(stop["kind"], "five_hour");
        assert_eq!(
            stop["resets_at"],
            json!(parse_iso_millis("2026-12-12T22:00:00Z"))
        );
        // An unknown window is said as it comes; none known is "usage".
        let weekly =
            error(json!({"kind": "usage_limit", "window": "seven_day", "retry_after": 60}));
        assert_eq!(limit_stop(&weekly, now).unwrap()["kind"], "seven_day");
        let plain = error(json!({"kind": "usage_limit", "retry_after": 60}));
        assert_eq!(limit_stop(&plain, now).unwrap()["kind"], "usage");
        let proxied =
            error(json!({"kind": "usage_limit", "provider": "proxy", "window": "five_hour"}));
        assert_eq!(
            notice("Maki", &proxied, now).1,
            "5-hour usage limit of the proxy provider reached"
        );
    }
}
