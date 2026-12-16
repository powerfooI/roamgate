//! The Roamgate nodes whose pages fetch the home's `/api/` routes: a page a
//! node served (the Mac's, on its own tailnet name) runs on another origin
//! than the home's, and reads and writes the home's shared state from there
//! with the home's cookie. The home answers those origins, and only those,
//! with CORS headers that let the page read the answers, and their
//! preflights before any login (a preflight carries no cookie). Configured
//! by settings.json's `node_pages` section (`roamgate setup node` writes
//! it) and `ROAMGATE_NODE_ORIGINS`: origins separated by commas or spaces,
//! added to the settings' ones.

/// The node origins the home answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeOrigins(Vec<String>);

const ALLOWED_METHODS: &str = "GET, HEAD, POST, PUT, PATCH, DELETE";

/// The frame a node's page opens on the home to share the home page's
/// browser preferences (`web/src/homePreferences.ts`) and to take, once,
/// everything else the home's page kept in the browser
/// (`web/src/homeCopy.ts`).
pub const PREFERENCES_PATH: &str = "/node-preferences";

/// The frame's script: it answers the node origins' reads and writes of
/// the `roamgate:` keys of the home's storage (as `browserStorage.ts` keeps
/// them), forwards the keys they read when another tab changes them, and
/// exports the whole storage and the page's databases. `__ORIGINS__` is
/// the JSON list of the node origins.
const PREFERENCES_SCRIPT: &str = include_str!("node_preferences_frame.js");

impl NodeOrigins {
    /// The origins of `raw`, each `http(s)://host[:port]` without a path;
    /// anything else is ignored.
    pub fn parse(raw: Option<&str>) -> Self {
        Self(roamgate_base::node_pages::origins(None, raw))
    }

    /// The origins of the settings' `node_pages` section, then those of
    /// `env` (`ROAMGATE_NODE_ORIGINS`).
    pub fn from_settings(settings: Option<&serde_json::Value>, env: Option<&str>) -> Self {
        Self(roamgate_base::node_pages::origins(settings, env))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `origin` is one of them.
    pub fn contains(&self, origin: &str) -> bool {
        let origin = origin.trim_end_matches('/').to_ascii_lowercase();
        self.0.contains(&origin)
    }

    /// The preferences frame (`PREFERENCES_PATH`): its headers and page.
    /// Only the node origins may frame it, and only they are answered.
    pub fn preferences_page(&self) -> (Vec<(&'static str, String)>, String) {
        let origins = serde_json::to_string(&self.0).unwrap_or_else(|_| "[]".into());
        let script = PREFERENCES_SCRIPT.replace("__ORIGINS__", &origins);
        let headers = vec![
            ("content-type", "text/html; charset=utf-8".to_owned()),
            ("cache-control", "no-store".to_owned()),
            (
                "content-security-policy",
                format!(
                    "default-src 'none'; script-src 'unsafe-inline'; frame-ancestors {}",
                    self.0.join(" ")
                ),
            ),
            ("referrer-policy", "no-referrer".to_owned()),
        ];
        let page = format!("<!doctype html><meta charset=\"utf-8\"><script>{script}</script>");
        (headers, page)
    }

    /// The origin a request came from, when it is a node's and the request
    /// is for an `/api/` route.
    pub fn matching(&self, origin: Option<&str>, path: &str) -> Option<String> {
        let origin = origin?;
        if !(path == "/api" || path.starts_with("/api/")) {
            return None;
        }
        self.0.iter().find(|item| item.as_str() == origin).cloned()
    }

    /// A rendered page's policy (`rendered_pages::rendered_csp`) framed by
    /// a node's page too: the Files preview on a node's page frames the
    /// home's `/rendered/<token>/` (the token is the home's), which
    /// `frame-ancestors 'self'` alone refuses, leaving the frame blank.
    /// None when there is nothing to add.
    pub fn framing_rendered(&self, csp: &str) -> Option<String> {
        const SELF_ONLY: &str = "frame-ancestors 'self'";
        if self.0.is_empty() {
            return None;
        }
        let at = csp.find(SELF_ONLY)?;
        let end = at + SELF_ONLY.len();
        if csp[end..].starts_with(|c: char| c != ';') {
            return None;
        }
        Some(format!(
            "{}{SELF_ONLY} {}{}",
            &csp[..at],
            self.0.join(" "),
            &csp[end..]
        ))
    }

    /// The headers of a node's request's answer.
    pub fn headers(origin: &str) -> Vec<(&'static str, String)> {
        vec![
            ("access-control-allow-origin", origin.to_owned()),
            ("access-control-allow-credentials", "true".to_owned()),
            ("vary", "Origin".to_owned()),
        ]
    }

    /// The headers of a node's preflight's answer: the methods and the
    /// headers it asked for.
    pub fn preflight_headers(
        origin: &str,
        requested_headers: Option<&str>,
    ) -> Vec<(&'static str, String)> {
        let mut headers = Self::headers(origin);
        headers.push(("access-control-allow-methods", ALLOWED_METHODS.to_owned()));
        if let Some(requested) = requested_headers.filter(|value| !value.trim().is_empty()) {
            headers.push(("access-control-allow-headers", requested.to_owned()));
        }
        headers.push(("access-control-max-age", "600".to_owned()));
        headers
    }
}

/// The settings file's stamp (modified time and length) the origins were
/// read at, and the origins.
type Cached = (
    Option<(std::time::SystemTime, u64)>,
    std::sync::Arc<NodeOrigins>,
);

/// Where a home's node origins come from: settings.json's `node_pages`
/// (read again when the file changes) and `ROAMGATE_NODE_ORIGINS`, or a
/// fixed list.
pub struct NodeOriginsSource {
    settings: Option<std::path::PathBuf>,
    env: Option<String>,
    cache: std::sync::Mutex<Cached>,
}

impl NodeOriginsSource {
    /// Always these origins.
    pub fn fixed(origins: NodeOrigins) -> Self {
        Self {
            settings: None,
            env: None,
            cache: std::sync::Mutex::new((None, std::sync::Arc::new(origins))),
        }
    }

    /// The settings file's pages and `env`'s origins.
    pub fn settings(path: std::path::PathBuf, env: Option<String>) -> Self {
        let initial = NodeOrigins::parse(env.as_deref());
        let source = Self {
            settings: Some(path),
            env,
            cache: std::sync::Mutex::new((None, std::sync::Arc::new(initial))),
        };
        source.refresh();
        source
    }

    fn refresh(&self) -> std::sync::Arc<NodeOrigins> {
        let Some(path) = &self.settings else {
            return self.cache.lock().unwrap().1.clone();
        };
        let stamp = std::fs::metadata(path)
            .ok()
            .map(|meta| (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len()));
        let mut cache = self.cache.lock().unwrap();
        if cache.0.is_some() && cache.0 == stamp {
            return cache.1.clone();
        }
        let section = stamp.and_then(|_| {
            let text = std::fs::read_to_string(path).ok()?;
            let raw: serde_json::Value = serde_json::from_str(&text).ok()?;
            raw.get(roamgate_base::node_pages::SECTION).cloned()
        });
        let origins = std::sync::Arc::new(NodeOrigins::from_settings(
            section.as_ref(),
            self.env.as_deref(),
        ));
        // A missing file is read again next time (it may come).
        *cache = (stamp, origins.clone());
        origins
    }

    /// The origins now.
    pub fn current(&self) -> std::sync::Arc<NodeOrigins> {
        self.refresh()
    }
}

impl Default for NodeOriginsSource {
    fn default() -> Self {
        Self::fixed(NodeOrigins::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_origins_and_ignores_the_rest() {
        let origins = NodeOrigins::parse(Some(
            "https://Mac-Roamgate.example.ts.net/, http://127.0.0.1:8787 ftp://x https://a/b https://u@h",
        ));
        assert_eq!(
            origins,
            NodeOrigins(vec![
                "https://mac-roamgate.example.ts.net".to_owned(),
                "http://127.0.0.1:8787".to_owned(),
            ])
        );
        assert!(NodeOrigins::parse(None).is_empty());
        assert!(NodeOrigins::parse(Some("")).is_empty());
    }

    #[test]
    fn answers_only_its_origins_on_api_routes() {
        let origins = NodeOrigins::parse(Some("https://mac.example.ts.net"));
        let mac = Some("https://mac.example.ts.net");
        assert_eq!(
            origins.matching(mac, "/api/history").as_deref(),
            Some("https://mac.example.ts.net")
        );
        assert_eq!(origins.matching(mac, "/ws"), None);
        assert_eq!(origins.matching(mac, "/"), None);
        assert_eq!(
            origins.matching(Some("https://evil.example"), "/api/history"),
            None
        );
        assert_eq!(origins.matching(None, "/api/history"), None);
    }

    #[test]
    fn the_preferences_frame_answers_and_is_framed_by_its_origins_only() {
        let origins = NodeOrigins::parse(Some("https://mac.example.ts.net"));
        let (headers, page) = origins.preferences_page();
        let csp = headers
            .iter()
            .find(|(name, _)| *name == "content-security-policy")
            .map(|(_, value)| value.as_str())
            .unwrap();
        assert!(csp.ends_with("frame-ancestors https://mac.example.ts.net"));
        assert!(page.contains(r#"new Set(["https://mac.example.ts.net"])"#));
        assert!(!page.contains("__ORIGINS__"));
        // The node page's one-time copy of the home page's browser state.
        assert!(page.contains(r#"message.type === "export""#));
    }

    #[test]
    fn a_rendered_page_is_framed_by_the_node_pages_too() {
        let origins = NodeOrigins::parse(Some("https://mac.example.ts.net"));
        assert_eq!(
            origins
                .framing_rendered("sandbox allow-scripts; frame-ancestors 'self'")
                .as_deref(),
            Some("sandbox allow-scripts; frame-ancestors 'self' https://mac.example.ts.net")
        );
        assert_eq!(
            origins
                .framing_rendered("frame-ancestors 'self'; base-uri 'self'")
                .as_deref(),
            Some("frame-ancestors 'self' https://mac.example.ts.net; base-uri 'self'")
        );
        assert_eq!(origins.framing_rendered("default-src 'none'"), None);
        assert_eq!(
            NodeOrigins::default().framing_rendered("frame-ancestors 'self'"),
            None
        );
    }

    #[test]
    fn a_preflight_allows_what_it_asked_for() {
        let headers =
            NodeOrigins::preflight_headers("https://mac.example.ts.net", Some("content-type"));
        assert!(headers.contains(&("access-control-allow-headers", "content-type".to_owned())));
        assert!(headers.contains(&("access-control-allow-credentials", "true".to_owned())));
    }

    #[test]
    fn the_settings_file_is_read_again_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let source =
            NodeOriginsSource::settings(path.clone(), Some("http://127.0.0.1:8787".into()));
        assert!(source.current().contains("http://127.0.0.1:8787"));
        assert!(!source.current().contains("https://mac.example.ts.net"));
        std::fs::write(
            &path,
            r#"{"node_pages": {"mac": {"origin": "https://mac.example.ts.net"}}}"#,
        )
        .unwrap();
        assert!(source.current().contains("https://mac.example.ts.net"));
        assert!(source.current().contains("http://127.0.0.1:8787"));
        std::fs::write(
            &path,
            r#"{"node_pages": {}, "title_suffix": "a longer file"}"#,
        )
        .unwrap();
        assert!(!source.current().contains("https://mac.example.ts.net"));
    }
}
