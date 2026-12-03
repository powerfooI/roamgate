//! The home's node pages (docs/DEPLOYMENT.md, Node pages): settings.json's
//! `node_pages` section, one entry per connection whose host runs a node
//! page, keyed by the connection's id:
//!
//! ```json
//! "node_pages": {
//!   "mac": {"origin": "https://mac.example.ts.net", "managed": true,
//!           "platform": "darwin-arm64", "port": 8787, "tailscale": true,
//!           "home": "https://home.example.ts.net"}
//! }
//! ```
//!
//! `origin` is the page's own HTTPS address: the home answers its `/api/`
//! requests (CORS), lets it frame the preferences frame and sends a browser
//! on that machine there. `managed` says `roamgate setup node` installed
//! the node, so `roamgate update` updates it; `platform`, `port`,
//! `tailscale` (it set up `tailscale serve`) and `home` (the origin the
//! node was given) are what it set up. `ROAMGATE_NODE_ORIGINS` adds
//! origins to these.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// The settings.json key.
pub const SECTION: &str = "node_pages";

/// The default port a node page listens on, on its host's loopback.
pub const DEFAULT_PORT: u16 = 8787;

/// An `http(s)://host[:port]` origin, lowercased, without a trailing slash;
/// None for anything else (a path, a query, credentials, another scheme).
pub fn normalize_origin(raw: &str) -> Option<String> {
    let item = raw.trim().trim_end_matches('/');
    let (scheme, rest) = item.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http")
        || rest.is_empty()
        || rest.contains(['/', '?', '#', '@', ' ', '\t', '\n'])
    {
        return None;
    }
    Some(format!("{scheme}://{}", rest.to_ascii_lowercase()))
}

/// One connection's node page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodePage {
    pub origin: String,
    pub managed: bool,
    pub platform: Option<String>,
    pub port: Option<u16>,
    pub tailscale: bool,
    pub home: Option<String>,
}

impl NodePage {
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("origin".into(), json!(self.origin));
        if self.managed {
            map.insert("managed".into(), json!(true));
        }
        if let Some(platform) = &self.platform {
            map.insert("platform".into(), json!(platform));
        }
        if let Some(port) = self.port {
            map.insert("port".into(), json!(port));
        }
        if self.tailscale {
            map.insert("tailscale".into(), json!(true));
        }
        if let Some(home) = &self.home {
            map.insert("home".into(), json!(home));
        }
        Value::Object(map)
    }

    fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let origin = normalize_origin(object.get("origin")?.as_str()?)?;
        let platform = object
            .get("platform")
            .and_then(Value::as_str)
            .filter(|platform| {
                !platform.is_empty()
                    && platform.len() <= 40
                    && platform.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            })
            .map(str::to_owned);
        let port = object
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0);
        Some(Self {
            origin,
            managed: object.get("managed").and_then(Value::as_bool) == Some(true),
            platform,
            port,
            tailscale: object.get("tailscale").and_then(Value::as_bool) == Some(true),
            home: object
                .get("home")
                .and_then(Value::as_str)
                .and_then(normalize_origin),
        })
    }
}

/// Whether a connection id is one the section keeps (a profile's id).
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
}

/// The section as settings.json keeps it: valid entries only, None when
/// there is none.
pub fn normalize_section(raw: Option<&Value>) -> Option<Value> {
    let pages = parse(raw);
    if pages.is_empty() {
        return None;
    }
    Some(Value::Object(
        pages
            .into_iter()
            .map(|(id, page)| (id, page.to_value()))
            .collect(),
    ))
}

/// The entries of a raw section, by connection id.
pub fn parse(raw: Option<&Value>) -> BTreeMap<String, NodePage> {
    let mut pages = BTreeMap::new();
    let Some(Value::Object(entries)) = raw else {
        return pages;
    };
    for (id, value) in entries {
        if !valid_id(id) {
            continue;
        }
        if let Some(page) = NodePage::from_value(value) {
            pages.insert(id.clone(), page);
        }
    }
    pages
}

/// The settings with `id`'s entry set (None removes it), as a raw value for
/// [`crate::settings::SettingsStore::update`].
pub fn with_page(settings: &Map<String, Value>, id: &str, page: Option<&NodePage>) -> Value {
    let mut map = settings.clone();
    let mut pages = parse(map.get(SECTION));
    match page {
        Some(page) => {
            pages.insert(id.to_owned(), page.clone());
        }
        None => {
            pages.remove(id);
        }
    }
    if pages.is_empty() {
        map.remove(SECTION);
    } else {
        map.insert(
            SECTION.into(),
            Value::Object(
                pages
                    .into_iter()
                    .map(|(id, page)| (id, page.to_value()))
                    .collect(),
            ),
        );
    }
    Value::Object(map)
}

/// The node origins a home answers: the settings' pages, then those of
/// `ROAMGATE_NODE_ORIGINS` (`env`: origins separated by commas or spaces),
/// each once.
pub fn origins(settings: Option<&Value>, env: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for page in parse(settings).into_values() {
        if !out.contains(&page.origin) {
            out.push(page.origin);
        }
    }
    for item in env.unwrap_or("").split([',', ' ', '\n', '\t']) {
        if let Some(origin) = normalize_origin(item)
            && !out.contains(&origin)
        {
            out.push(origin);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_scheme_and_host_only() {
        assert_eq!(
            normalize_origin(" https://Mac.Example.ts.net/ ").as_deref(),
            Some("https://mac.example.ts.net")
        );
        assert_eq!(
            normalize_origin("http://127.0.0.1:8787").as_deref(),
            Some("http://127.0.0.1:8787")
        );
        for bad in [
            "ftp://x",
            "https://a/b",
            "https://u@h",
            "https://",
            "mac",
            "",
        ] {
            assert_eq!(normalize_origin(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_section_keeps_valid_entries_only() {
        let raw = json!({
            "mac": {"origin": "https://MAC.example.ts.net/", "managed": true,
                    "platform": "darwin-arm64", "port": 8787, "tailscale": true,
                    "home": "https://home.example.ts.net", "extra": 1},
            "box": {"origin": "http://box:9000", "managed": "yes", "port": 0},
            "bad": {"origin": "https://a/b"},
            "worse": "https://x",
        });
        assert_eq!(
            normalize_section(Some(&raw)),
            Some(json!({
                "box": {"origin": "http://box:9000"},
                "mac": {"origin": "https://mac.example.ts.net", "managed": true,
                        "platform": "darwin-arm64", "port": 8787, "tailscale": true,
                        "home": "https://home.example.ts.net"},
            }))
        );
        assert_eq!(normalize_section(Some(&json!({}))), None);
        assert_eq!(normalize_section(Some(&json!([1]))), None);
        assert_eq!(normalize_section(None), None);
    }

    #[test]
    fn origins_merge_the_settings_and_the_environment() {
        let section = json!({"mac": {"origin": "https://mac.example.ts.net"}});
        assert_eq!(
            origins(
                Some(&section),
                Some("https://MAC.example.ts.net, http://127.0.0.1:8787 bogus")
            ),
            vec!["https://mac.example.ts.net", "http://127.0.0.1:8787"]
        );
        assert!(origins(None, None).is_empty());
    }

    #[test]
    fn an_entry_is_set_and_removed() {
        let page = NodePage {
            origin: "https://mac.example.ts.net".into(),
            managed: true,
            ..NodePage::default()
        };
        let set = with_page(&Map::new(), "mac", Some(&page));
        assert_eq!(
            set,
            json!({"node_pages": {"mac": {"origin": "https://mac.example.ts.net", "managed": true}}})
        );
        let removed = with_page(set.as_object().unwrap(), "mac", None);
        assert_eq!(removed, json!({}));
    }
}
