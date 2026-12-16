//! The home's side of sending a browser on a node's machine to that
//! node's page (`GET /api/node-redirect`, docs/ARCHITECTURE.md, Node
//! pages): the client's address against the machines of the node links
//! that are up, each asked `node.page` ([`super::page`]) for its
//! addresses and its page when one is up there.
//!
//! The answers are kept a while: a machine's addresses for a minute, so a
//! navigation from another machine costs no round trip once known; and
//! whether its page is up for 5 s, so a browser on it is never sent to a
//! page that went away since.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use roamgate_channel::node::PageReply;
use roamgate_connections::node_host::NodeLink;
use roamgate_http::node_redirect::parse_address;
use serde_json::{Value, json};

/// How long a machine's addresses are believed, in ms of the core's
/// clock.
const ADDRESSES_FRESH_MS: i64 = 60_000;
/// How long a page's being up (or a failed answer) is believed.
const PAGE_FRESH_MS: i64 = 5_000;
/// How long a link has to answer `node.page`.
const PAGE_WAIT: Duration = Duration::from_millis(2000);

/// Where a page navigation goes, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// To this node page's origin.
    Node(String),
    /// It stays on the home, for this reason.
    Stay(&'static str),
}

impl Decision {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Node(origin) => json!({ "origin": origin, "reason": "node_machine" }),
            Self::Stay(reason) => json!({ "origin": null, "reason": reason }),
        }
    }
}

/// Whether `client` is one of `addresses`.
pub fn is_machine_of(client: IpAddr, addresses: &[String]) -> bool {
    addresses
        .iter()
        .filter_map(|address| parse_address(address))
        .any(|address| address == client)
}

/// Where a navigation from `client` goes, given each node machine's
/// answer: the first machine it is on, to its page when one is up.
pub fn decide(client: Option<IpAddr>, replies: &[PageReply]) -> Decision {
    let Some(client) = client else {
        return Decision::Stay("no_client_address");
    };
    let mut down = false;
    for reply in replies {
        if !is_machine_of(client, &reply.addresses) {
            continue;
        }
        match &reply.page {
            Some(page) if !page.public_origin.is_empty() => {
                return Decision::Node(page.public_origin.clone());
            }
            _ => down = true,
        }
    }
    Decision::Stay(if down {
        "node_page_down"
    } else {
        "not_a_node_machine"
    })
}

struct Seen {
    reply: PageReply,
    /// The call failed: nothing is known, asked again soon.
    failed: bool,
    /// When it was asked, on the core's clock.
    at: i64,
}

fn seen() -> &'static Mutex<HashMap<String, Seen>> {
    static SEEN: OnceLock<Mutex<HashMap<String, Seen>>> = OnceLock::new();
    SEEN.get_or_init(Mutex::default)
}

/// A link's answer as `client` needs it: none when what is known says
/// the client is not on its machine.
async fn reply_for(link: &NodeLink, client: IpAddr, now: i64) -> Option<PageReply> {
    let destination = link.destination().to_owned();
    {
        let seen = seen().lock().unwrap();
        if let Some(entry) = seen.get(&destination) {
            let age = now.saturating_sub(entry.at);
            if (0..PAGE_FRESH_MS).contains(&age) {
                return Some(entry.reply.clone());
            }
            if !entry.failed
                && (0..ADDRESSES_FRESH_MS).contains(&age)
                && !is_machine_of(client, &entry.reply.addresses)
            {
                return None;
            }
        }
    }
    let (reply, failed) = match link.page(PAGE_WAIT).await {
        Ok(reply) => (reply, false),
        Err(error) => {
            tracing::debug!(target: "node.redirect", "{destination}: {error}");
            (PageReply::default(), true)
        }
    };
    seen().lock().unwrap().insert(
        destination,
        Seen {
            reply: reply.clone(),
            failed,
            at: now,
        },
    );
    Some(reply)
}

/// Where a navigation from `client` goes, over the links that are up;
/// `now` is the core's clock, in ms.
pub async fn target(links: Vec<NodeLink>, client: Option<IpAddr>, now: i64) -> Decision {
    let Some(address) = client else {
        return decide(None, &[]);
    };
    if links.is_empty() {
        return Decision::Stay("no_node_link");
    }
    let replies =
        futures_util::future::join_all(links.iter().map(|link| reply_for(link, address, now)))
            .await;
    let replies: Vec<PageReply> = replies.into_iter().flatten().collect();
    decide(client, &replies)
}

/// Whether the interface settings leave the redirect on (the default).
pub fn enabled(ui: Option<&Value>) -> bool {
    ui.and_then(|ui| ui.get(roamgate_http::node_redirect::SETTING_KEY))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use roamgate_channel::node::NodePage;

    fn mac(page: Option<&str>) -> PageReply {
        PageReply {
            addresses: vec![
                "100.106.195.58".into(),
                "192.168.1.82".into(),
                "fd7a::5".into(),
            ],
            page: page.map(|origin| NodePage {
                public_origin: origin.into(),
            }),
        }
    }

    fn ip(text: &str) -> Option<IpAddr> {
        Some(text.parse().unwrap())
    }

    #[test]
    fn a_browser_on_a_node_machine_goes_to_its_page() {
        let replies = [mac(Some("https://mac.example.ts.net"))];
        assert_eq!(
            decide(ip("100.106.195.58"), &replies),
            Decision::Node("https://mac.example.ts.net".into())
        );
        assert_eq!(
            decide(ip("fd7a::5"), &replies),
            Decision::Node("https://mac.example.ts.net".into())
        );
        // IPv4-mapped reads as IPv4.
        assert_eq!(
            decide(
                ip("::ffff:192.168.1.82").map(|ip| ip.to_canonical()),
                &replies
            ),
            Decision::Node("https://mac.example.ts.net".into())
        );
    }

    #[test]
    fn anyone_else_stays_on_the_home() {
        let replies = [mac(Some("https://mac.example.ts.net"))];
        assert_eq!(
            decide(ip("100.76.190.105"), &replies),
            Decision::Stay("not_a_node_machine")
        );
        assert_eq!(decide(None, &replies), Decision::Stay("no_client_address"));
        assert_eq!(
            decide(ip("100.106.195.58"), &[mac(None)]),
            Decision::Stay("node_page_down")
        );
        assert_eq!(
            decide(ip("100.106.195.58"), &[]),
            Decision::Stay("not_a_node_machine")
        );
    }

    #[test]
    fn the_answer_says_where_and_why() {
        assert_eq!(
            Decision::Node("https://m".into()).to_json(),
            json!({"origin": "https://m", "reason": "node_machine"})
        );
        assert_eq!(
            Decision::Stay("off").to_json(),
            json!({"origin": null, "reason": "off"})
        );
    }

    #[test]
    fn the_setting_is_on_unless_turned_off() {
        assert!(enabled(None));
        assert!(enabled(Some(&json!({}))));
        assert!(enabled(Some(&json!({"nodePageRedirect": true}))));
        assert!(!enabled(Some(&json!({"nodePageRedirect": false}))));
    }
}
