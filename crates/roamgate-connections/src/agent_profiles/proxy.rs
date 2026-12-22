//! Roamgate's Claude proxy (`roamgate proxy serve`, crates/roamgate-proxy)
//! as the launch settings see it: whether the default launch profile goes
//! through it, whether it is on (`profiles.proxy.enabled`) and up (what
//! the supervisor last saw), and the direct path new Claude panes take
//! when it is not.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use super::store::{default_launch_profile, profiles_list, profiles_of};

/// The proxy's port, the one the Proxy launch profile names.
pub const PROXY_PORT: u16 = 18765;

/// Whether new Claude panes skip the proxy: set by the supervisor when
/// the proxy is off or down. Off until a supervisor says so.
static DIRECT: AtomicBool = AtomicBool::new(false);

pub fn set_direct(direct: bool) {
    DIRECT.store(direct, Ordering::SeqCst);
}

pub fn direct() -> bool {
    DIRECT.load(Ordering::SeqCst)
}

/// `profiles.proxy.enabled` (on unless false).
pub fn enabled(settings: Option<&Value>) -> bool {
    profiles_of(settings)
        .pointer("/proxy/enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// The port of an `ANTHROPIC_BASE_URL` that is the local proxy's
/// (`http://127.0.0.1:18765`, `http://localhost:18765/`): Some(port).
pub fn proxy_port(url: &str) -> Option<u16> {
    let rest = url.trim().strip_prefix("http://")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = rest.rsplit_once(':')?;
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        return None;
    }
    port.parse::<u16>().ok().filter(|port| *port == PROXY_PORT)
}

/// The proxy's port when the default launch profile goes through it.
pub fn launch_port(settings: Option<&Value>) -> Option<u16> {
    default_launch_profile(settings)
        .pointer("/env/ANTHROPIC_BASE_URL")
        .and_then(Value::as_str)
        .and_then(proxy_port)
}

/// The proxy's port when any profile goes through it: the default launch
/// profile, or another profile of the list (a model profile such as one
/// answered by GPT through the proxy's Codex backend, while Claude itself
/// starts as installed). The supervisor keeps the proxy running for either;
/// its pool only serves when the launch profile goes through it
/// (`launch_port`).
pub fn served_port(settings: Option<&Value>) -> Option<u16> {
    launch_port(settings).or_else(|| {
        profiles_list(&profiles_of(settings))
            .iter()
            .find_map(|profile| {
                profile
                    .pointer("/env/ANTHROPIC_BASE_URL")
                    .and_then(Value::as_str)
                    .and_then(proxy_port)
            })
    })
}

/// Whether the proxy's pool serves new and running Claude sessions: on,
/// up, and the launch profile's endpoint. The account chain then leaves
/// their accounts alone: the pool picks one per request.
pub fn serves_claude(settings: Option<&Value>) -> bool {
    enabled(settings) && !direct() && launch_port(settings).is_some()
}

/// Whether a session's profile sends its requests through a proxy that is
/// up: an `ANTHROPIC_BASE_URL` of its own, Roamgate's proxy only while it
/// is on and up (its chain's model steps need one).
pub fn through_proxy(settings: Option<&Value>, profile: &Value) -> bool {
    match super::model_step::endpoint_of(profile) {
        Some(url) if proxy_port(url).is_some() => enabled(settings) && !direct(),
        Some(_) => true,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_session_goes_through_a_proxy_of_its_profile_while_it_is_up() {
        let local = json!({"env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:18765"}});
        let other = json!({"env": {"ANTHROPIC_BASE_URL": "http://proxy.example:9000"}});
        let off = json!({"profiles": {"proxy": {"enabled": false}}});
        assert!(through_proxy(None, &local));
        assert!(!through_proxy(Some(&off), &local));
        assert!(through_proxy(Some(&off), &other));
        assert!(!through_proxy(None, &json!({"env": {}})));
    }

    #[test]
    fn only_the_local_proxy_port_is_the_proxy() {
        assert_eq!(proxy_port("http://127.0.0.1:18765"), Some(18765));
        assert_eq!(proxy_port(" http://localhost:18765/ "), Some(18765));
        assert_eq!(proxy_port("http://127.0.0.1:8080"), None);
        assert_eq!(proxy_port("https://ai.example.com"), None);
        assert_eq!(proxy_port("http://example.com:18765"), None);
    }

    #[test]
    fn the_launch_profile_names_the_proxy() {
        let settings = json!({"profiles": {
            "list": [{"name": "Proxy", "agent": "claude",
                      "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:18765"}}],
            "default": "Claude", "launch": "Proxy"}});
        assert_eq!(launch_port(Some(&settings)), Some(18765));
        assert!(enabled(Some(&settings)));
        let off = json!({"profiles": {
            "list": settings["profiles"]["list"], "default": "Claude", "launch": "Proxy",
            "proxy": {"enabled": false}}});
        assert!(!enabled(Some(&off)));
        assert!(!serves_claude(Some(&off)));
        assert_eq!(launch_port(Some(&json!({}))), None);
        assert_eq!(served_port(Some(&settings)), Some(18765));
    }

    #[test]
    fn a_model_profile_through_the_proxy_keeps_it_served_without_the_pool() {
        // The Mac's settings: Claude starts as installed, one profile runs
        // Claude Code on a GPT model through the proxy.
        let settings = json!({"profiles": {
            "list": [
                {"name": "Kimi", "agent": "claude",
                 "env": {"ANTHROPIC_BASE_URL": "https://ai.example.com"}},
                {"name": "OpenAI Luna", "agent": "claude",
                 "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:18765",
                         "ANTHROPIC_MODEL": "gpt-6-luna"}}],
            "default": "Claude"}});
        assert_eq!(launch_port(Some(&settings)), None);
        assert_eq!(served_port(Some(&settings)), Some(18765));
        assert!(!serves_claude(Some(&settings)));
        let none = json!({"profiles": {"list": [
            {"name": "Kimi", "agent": "claude",
             "env": {"ANTHROPIC_BASE_URL": "https://ai.example.com"}}],
            "default": "Claude"}});
        assert_eq!(served_port(Some(&none)), None);
    }
}
