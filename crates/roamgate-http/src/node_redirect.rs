//! A browser on a node's machine sent from the home's page to the node's
//! own (docs/ARCHITECTURE.md, Node pages): the rules the front applies to
//! a page navigation, and the client address the core matches against
//! the nodes' machines.
//!
//! - Only a page navigation is sent: `GET`, HTML accepted, a document
//!   (`Sec-Fetch-Dest` and `Sec-Fetch-Mode` when the browser says them),
//!   never `/api/`, `/ws`, rendered pages, the login or the preferences
//!   frame. A node page's own requests to the home (its sockets, its
//!   `/api/` fetches, its preferences frame) are none of those, so they
//!   never loop.
//! - `?stay=home` keeps this browser on the home until it closes: the
//!   front answers with the same address without it and a session cookie
//!   ([`STAY_COOKIE`]).
//! - The redirect keeps the path and query; the fragment, which servers
//!   never see, stays with the browser, which keeps it across a redirect
//!   whose `Location` has none (RFC 9110, 10.2.2).

use std::net::IpAddr;

use http::HeaderMap;

use crate::public_origin::is_loopback_address;
use crate::response::header;

/// The core's answer to where a page navigation goes (`{origin, reason}`).
pub const REDIRECT_PATH: &str = "/api/node-redirect";

/// The query parameter that keeps a browser on the home: `stay=home`.
pub const STAY_PARAM: &str = "stay";
pub const STAY_VALUE: &str = "home";

/// The session cookie `?stay=home` sets.
pub const STAY_COOKIE: &str = "roamgate_stay_home";

/// The interface setting (`ui`) that turns the redirect off when false.
pub const SETTING_KEY: &str = "nodePageRedirect";

/// The paths a page navigation never leaves the home for.
fn is_home_only(path: &str) -> bool {
    path == "/api"
        || path.starts_with("/api/")
        || path == "/ws"
        || path.starts_with("/rendered/")
        || path == "/login"
        || path == crate::node_origins::PREFERENCES_PATH
        || path == "/health"
        || path == "/healthz"
}

/// Whether a request is a page navigation the home may send elsewhere.
pub fn is_page_navigation(method: &str, path: &str, headers: &HeaderMap) -> bool {
    if method != "GET" || is_home_only(path) {
        return false;
    }
    if !header(headers, "accept").is_some_and(|accept| accept.contains("text/html")) {
        return false;
    }
    if header(headers, "upgrade").is_some() {
        return false;
    }
    let dest_ok = header(headers, "sec-fetch-dest").is_none_or(|dest| dest == "document");
    let mode_ok = header(headers, "sec-fetch-mode").is_none_or(|mode| mode == "navigate");
    dest_ok && mode_ok
}

/// The address with `stay=home` taken out of its query, when it has it.
pub fn without_stay(path_and_query: &str) -> Option<String> {
    let (path, query) = path_and_query.split_once('?')?;
    let mut found = false;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let stay = name == STAY_PARAM && value == STAY_VALUE;
            found |= stay;
            !stay && !pair.is_empty()
        })
        .collect();
    if !found {
        return None;
    }
    Some(if kept.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", kept.join("&"))
    })
}

/// Whether the browser asked to stay on the home this session.
pub fn stays_home(headers: &HeaderMap) -> bool {
    headers
        .get_all(http::header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .any(|pair| {
            pair.trim()
                .split_once('=')
                .is_some_and(|(name, value)| name == STAY_COOKIE && value == "1")
        })
}

/// The `Set-Cookie` of `?stay=home`: for this browser session, this host.
pub fn stay_cookie() -> String {
    format!("{STAY_COOKIE}=1; Path=/; HttpOnly; SameSite=Lax")
}

/// The address a request came from: behind a proxy on this machine
/// (`tailscale serve`), the last `X-Forwarded-For` entry, the one that
/// proxy added; the peer's own otherwise. IPv4-mapped addresses read as
/// IPv4.
pub fn client_address(peer: Option<&str>, forwarded_for: Option<&str>) -> Option<IpAddr> {
    let peer = peer?;
    let text = if is_loopback_address(peer) {
        match forwarded_for
            .and_then(|value| value.rsplit(',').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(forwarded) => forwarded,
            None => peer,
        }
    } else {
        peer
    };
    parse_address(text)
}

/// An address as a header or a peer writes it: bare, `[v6]`, `v4:port`,
/// `[v6]:port`.
pub fn parse_address(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    let address = text.parse::<IpAddr>().ok().or_else(|| {
        let host = match text.strip_prefix('[') {
            Some(rest) => rest.split_once(']').map(|(host, _)| host)?,
            None => text.rsplit_once(':').map(|(host, _)| host)?,
        };
        host.parse::<IpAddr>().ok()
    })?;
    Some(address.to_canonical())
}

/// Where a navigation of `path_and_query` goes on `origin`.
pub fn location(origin: &str, path_and_query: &str) -> String {
    format!("{}{path_and_query}", origin.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::parts;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        parts("GET", "/", pairs).headers
    }

    const PAGE: &[(&str, &str)] = &[
        ("accept", "text/html,application/xhtml+xml"),
        ("sec-fetch-dest", "document"),
        ("sec-fetch-mode", "navigate"),
    ];

    #[test]
    fn only_page_navigations_are_sent() {
        assert!(is_page_navigation("GET", "/", &headers(PAGE)));
        assert!(is_page_navigation("GET", "/work/item", &headers(PAGE)));
        // An older browser says neither.
        assert!(is_page_navigation(
            "GET",
            "/",
            &headers(&[("accept", "text/html")])
        ));
        assert!(!is_page_navigation("HEAD", "/", &headers(PAGE)));
        assert!(!is_page_navigation("POST", "/", &headers(PAGE)));
        for path in [
            "/api/health",
            "/api",
            "/ws",
            "/rendered/t/index.html",
            "/login",
            "/node-preferences",
            "/healthz",
        ] {
            assert!(!is_page_navigation("GET", path, &headers(PAGE)), "{path}");
        }
        // A frame, a fetch, a script: never.
        assert!(!is_page_navigation(
            "GET",
            "/",
            &headers(&[("accept", "text/html"), ("sec-fetch-dest", "iframe")])
        ));
        assert!(!is_page_navigation(
            "GET",
            "/",
            &headers(&[("accept", "text/html"), ("sec-fetch-mode", "cors")])
        ));
        assert!(!is_page_navigation(
            "GET",
            "/assets/app.js",
            &headers(&[("accept", "*/*")])
        ));
        assert!(!is_page_navigation(
            "GET",
            "/",
            &headers(&[("accept", "text/html"), ("upgrade", "websocket")])
        ));
    }

    #[test]
    fn stay_home_is_taken_out_of_the_query() {
        assert_eq!(without_stay("/?stay=home").as_deref(), Some("/"));
        assert_eq!(
            without_stay("/work?item=1&stay=home&x=2").as_deref(),
            Some("/work?item=1&x=2")
        );
        assert_eq!(without_stay("/work?stay=node"), None);
        assert_eq!(without_stay("/work"), None);
        assert_eq!(without_stay("/work?item=1"), None);
    }

    #[test]
    fn the_stay_cookie_is_read() {
        assert!(stays_home(&headers(&[(
            "cookie",
            "roamgate_session=x; roamgate_stay_home=1"
        )])));
        assert!(!stays_home(&headers(&[("cookie", "roamgate_session=x")])));
        assert!(!stays_home(&headers(&[("cookie", "roamgate_stay_home=0")])));
        assert!(stay_cookie().starts_with("roamgate_stay_home=1; Path=/"));
        assert!(!stay_cookie().contains("Max-Age"));
    }

    #[test]
    fn the_client_is_the_proxy_s_last_forwarded_address() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        assert_eq!(
            client_address(Some("127.0.0.1"), Some("100.106.195.58")),
            Some(ip("100.106.195.58"))
        );
        // A forged entry first, the proxy's last.
        assert_eq!(
            client_address(Some("127.0.0.1"), Some("100.64.0.1, 100.106.195.58")),
            Some(ip("100.106.195.58"))
        );
        // Only a proxy on this machine is believed.
        assert_eq!(
            client_address(Some("192.168.1.82"), Some("100.106.195.58")),
            Some(ip("192.168.1.82"))
        );
        assert_eq!(
            client_address(Some("::ffff:127.0.0.1"), None),
            Some(ip("127.0.0.1"))
        );
        assert_eq!(
            client_address(Some("::ffff:192.168.1.82"), None),
            Some(ip("192.168.1.82"))
        );
        assert_eq!(client_address(None, Some("100.106.195.58")), None);
        assert_eq!(parse_address("[fd7a::1]:443"), Some(ip("fd7a::1")));
        assert_eq!(parse_address("100.64.0.1:80"), Some(ip("100.64.0.1")));
        assert_eq!(parse_address("unknown"), None);
    }

    #[test]
    fn the_location_keeps_the_path_and_query() {
        assert_eq!(
            location("https://mac.example.ts.net", "/work?item=1"),
            "https://mac.example.ts.net/work?item=1"
        );
        assert_eq!(
            location("https://mac.example/", "/"),
            "https://mac.example/"
        );
    }
}
