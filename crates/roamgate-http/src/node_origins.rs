//! The Roamgate nodes whose pages fetch the home's `/api/` routes: a page a
//! node served (the Mac's, on its own tailnet name) runs on another origin
//! than the home's, and reads and writes the home's shared state from there
//! with the home's cookie. The home answers those origins, and only those,
//! with CORS headers that let the page read the answers, and their
//! preflights before any login (a preflight carries no cookie). Configured
//! by `ROAMGATE_NODE_ORIGINS`: origins separated by commas or spaces.

/// The node origins the home answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeOrigins(Vec<String>);

const ALLOWED_METHODS: &str = "GET, HEAD, POST, PUT, PATCH, DELETE";

/// The frame a node's page opens on the home to share the home page's
/// browser preferences (`web/src/homePreferences.ts`).
pub const PREFERENCES_PATH: &str = "/node-preferences";

/// The frame's script: it answers the node origins' reads and writes of
/// the `roamgate:` keys of the home's storage (as `browserStorage.ts`
/// keeps them) and forwards the keys they read when another tab changes
/// them. `__ORIGINS__` is the JSON list of the node origins.
const PREFERENCES_SCRIPT: &str = r#"(() => {
  const allowed = new Set(__ORIGINS__);
  const PREFIX = "roamgate:";
  const DELETED = "roamgate:deleted:";
  const watched = new Map();
  const read = (key) => {
    const current = localStorage.getItem(PREFIX + key);
    if (current !== null) return current;
    if (localStorage.getItem(DELETED + encodeURIComponent(key)) !== null) return null;
    return localStorage.getItem(key);
  };
  const write = (key, value) => {
    if (value === null) {
      localStorage.setItem(DELETED + encodeURIComponent(key), "1");
      localStorage.removeItem(PREFIX + key);
    } else {
      localStorage.removeItem(DELETED + encodeURIComponent(key));
      localStorage.setItem(PREFIX + key, value);
    }
  };
  const valid = (key) => typeof key === "string" && key.length > 0 && key.length < 200;
  addEventListener("message", (event) => {
    if (!allowed.has(event.origin) || event.source !== parent) return;
    const message = event.data;
    if (!message || message.roamgate !== "node-preferences") return;
    try {
      if (message.type === "read" && Array.isArray(message.keys)) {
        const keys = message.keys.filter(valid).slice(0, 200);
        watched.set(event.origin, new Set(keys));
        const values = {};
        for (const key of keys) values[key] = read(key);
        parent.postMessage({ roamgate: "node-preferences", type: "values", values }, event.origin);
      } else if (message.type === "write" && message.values && typeof message.values === "object") {
        const keys = watched.get(event.origin);
        for (const [key, value] of Object.entries(message.values)) {
          if (keys && keys.has(key) && (value === null || typeof value === "string")) write(key, value);
        }
      }
    } catch {}
  });
  addEventListener("storage", (event) => {
    if (event.storageArea !== localStorage || !event.key) return;
    let key = event.key;
    if (key.startsWith(DELETED)) key = decodeURIComponent(key.slice(DELETED.length));
    else if (key.startsWith(PREFIX)) key = key.slice(PREFIX.length);
    for (const [origin, keys] of watched) {
      if (!keys.has(key)) continue;
      parent.postMessage({ roamgate: "node-preferences", type: "values", values: { [key]: read(key) } }, origin);
    }
  });
})();"#;

impl NodeOrigins {
    /// The origins of `raw`, each `http(s)://host[:port]` without a path;
    /// anything else is ignored.
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(raw) = raw else {
            return Self::default();
        };
        let mut origins = Vec::new();
        for item in raw.split([',', ' ', '\n', '\t']) {
            let item = item.trim().trim_end_matches('/');
            let Some((scheme, rest)) = item.split_once("://") else {
                continue;
            };
            if !matches!(scheme, "https" | "http")
                || rest.is_empty()
                || rest.contains(['/', '?', '#', '@'])
            {
                continue;
            }
            let origin = format!("{scheme}://{}", rest.to_ascii_lowercase());
            if !origins.contains(&origin) {
                origins.push(origin);
            }
        }
        Self(origins)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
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
    }

    #[test]
    fn a_preflight_allows_what_it_asked_for() {
        let headers =
            NodeOrigins::preflight_headers("https://mac.example.ts.net", Some("content-type"));
        assert!(headers.contains(&("access-control-allow-headers", "content-type".to_owned())));
        assert!(headers.contains(&("access-control-allow-credentials", "true".to_owned())));
    }
}
