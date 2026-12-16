//! A machine's node page as its home's link sees it (`node.page`,
//! contract/wire/node-link.md): `roamgate node --listen` writes what it is
//! ([`PAGE_FILE`] in its config directory), and the link's node
//! (`roamgate node --stdio`) answers the home with the machine's
//! addresses and that page when it answers its `/healthz` now. The home
//! sends a browser on this machine to it ([`super::redirect`]).

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use roamgate_base::env::Env;
use roamgate_channel::node::{NodePage, PAGE_FILE, PageFile, PageReply};

/// The machine's addresses a test or a machine behind a translation adds
/// to its interfaces': addresses separated by commas or spaces.
pub const NODE_ADDRESSES_ENV: &str = "ROAMGATE_NODE_ADDRESSES";

/// How long the page has to answer its `/healthz`.
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// The node's config directory as `roamgate node --listen` defaults it:
/// `ROAMGATE_NODE_CONFIG_DIR`, else `~/.config/roamgate-node`.
pub fn config_dir(env: &dyn Env) -> Option<PathBuf> {
    env.var("ROAMGATE_NODE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env.var("HOME")
                .filter(|home| !home.is_empty())
                .map(|home| PathBuf::from(home).join(".config").join("roamgate-node"))
        })
}

/// Writes the page's file (`--public-origin` given), or removes a stale
/// one: a page without a public origin is not one a home sends to.
pub fn write_page_file(
    config_dir: &Path,
    public_origin: Option<&str>,
    host: &str,
    port: u16,
) -> std::io::Result<()> {
    let file = config_dir.join(PAGE_FILE);
    let Some(public_origin) = public_origin else {
        return match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let page = PageFile {
        public_origin: public_origin.to_owned(),
        listen: listen_text(host, port),
    };
    let text = serde_json::to_string_pretty(&page).map_err(std::io::Error::other)? + "\n";
    std::fs::write(file, text)
}

fn listen_text(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Where to probe a page listening on `listen`: a wildcard host is this
/// machine's loopback.
pub fn probe_url(listen: &str) -> Option<String> {
    let (host, port) = listen.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = match host {
        "" | "0.0.0.0" => "127.0.0.1".to_owned(),
        "::" => "[::1]".to_owned(),
        host if host.contains(':') => format!("[{host}]"),
        host => host.to_owned(),
    };
    Some(format!("http://{host}:{port}/healthz"))
}

/// The addresses in `text` (commas or spaces), the unparsable left out.
pub fn parse_addresses(text: &str) -> Vec<IpAddr> {
    text.split([',', ' ', '\t', '\n'])
        .filter_map(|word| word.trim().parse::<IpAddr>().ok())
        .collect()
}

/// This machine's addresses: its interfaces' but loopback, and the
/// environment's.
pub fn machine_addresses(env: &dyn Env) -> Vec<String> {
    let mut addresses: Vec<IpAddr> = if_addrs::get_if_addrs()
        .map(|interfaces| {
            interfaces
                .into_iter()
                .map(|interface| interface.ip())
                .filter(|ip| !ip.is_loopback())
                .collect()
        })
        .unwrap_or_default();
    if let Some(extra) = env.var(NODE_ADDRESSES_ENV) {
        addresses.extend(parse_addresses(&extra));
    }
    let mut seen = Vec::new();
    for address in addresses {
        let text = address.to_string();
        if !seen.contains(&text) {
            seen.push(text);
        }
    }
    seen
}

/// The page of `config_dir` when it says it has a public origin and
/// answers its `/healthz` now.
pub async fn live_page(config_dir: Option<&Path>) -> Option<NodePage> {
    let text = tokio::fs::read_to_string(config_dir?.join(PAGE_FILE))
        .await
        .ok()?;
    let page: PageFile = serde_json::from_str(&text).ok()?;
    if page.public_origin.is_empty() {
        return None;
    }
    let url = probe_url(&page.listen)?;
    let client = reqwest::Client::builder()
        .timeout(PROBE_TIMEOUT)
        .no_proxy()
        .build()
        .ok()?;
    let answer = client.get(url).send().await.ok()?;
    answer.status().is_success().then_some(NodePage {
        public_origin: page.public_origin,
    })
}

/// The `node.page` answer of this machine.
pub async fn page_reply(env: &dyn Env) -> PageReply {
    PageReply {
        addresses: machine_addresses(env),
        page: live_page(config_dir(env).as_deref()).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wildcard_page_is_probed_on_loopback() {
        assert_eq!(
            probe_url("127.0.0.1:8787").as_deref(),
            Some("http://127.0.0.1:8787/healthz")
        );
        assert_eq!(
            probe_url("0.0.0.0:9000").as_deref(),
            Some("http://127.0.0.1:9000/healthz")
        );
        assert_eq!(
            probe_url("[::]:9000").as_deref(),
            Some("http://[::1]:9000/healthz")
        );
        assert_eq!(
            probe_url("[fd00::2]:80").as_deref(),
            Some("http://[fd00::2]:80/healthz")
        );
        assert_eq!(probe_url("nowhere"), None);
        assert_eq!(listen_text("::1", 8787), "[::1]:8787");
    }

    #[test]
    fn the_environment_adds_addresses() {
        assert_eq!(
            parse_addresses("100.64.0.9, fd7a::1 nonsense"),
            vec![
                "100.64.0.9".parse::<IpAddr>().unwrap(),
                "fd7a::1".parse().unwrap()
            ]
        );
        let env = [(NODE_ADDRESSES_ENV, "100.64.0.9")];
        let addresses = machine_addresses(&env);
        assert!(addresses.contains(&"100.64.0.9".to_owned()));
        assert!(!addresses.iter().any(|a| a == "127.0.0.1" || a == "::1"));
    }

    #[tokio::test]
    async fn a_page_is_written_and_only_a_live_one_is_offered() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(live_page(Some(dir.path())).await, None);
        // Nothing listens on this port: the page is not up.
        let unused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = unused.local_addr().unwrap().port();
        drop(unused);
        write_page_file(dir.path(), Some("https://mac.example"), "127.0.0.1", port).unwrap();
        let page: PageFile =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(PAGE_FILE)).unwrap())
                .unwrap();
        assert_eq!(page.listen, format!("127.0.0.1:{port}"));
        assert_eq!(live_page(Some(dir.path())).await, None);
        // A page that answers its /healthz is offered.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let live = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0u8; 1024];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nOk",
                    )
                    .await;
            }
        });
        write_page_file(dir.path(), Some("https://mac.example"), "0.0.0.0", live).unwrap();
        assert_eq!(
            live_page(Some(dir.path())).await,
            Some(NodePage {
                public_origin: "https://mac.example".into()
            })
        );
        write_page_file(dir.path(), None, "127.0.0.1", port).unwrap();
        assert!(!dir.path().join(PAGE_FILE).exists());
        write_page_file(dir.path(), None, "127.0.0.1", port).unwrap();
    }

    #[test]
    fn the_config_dir_defaults_as_the_page_s() {
        assert_eq!(
            config_dir(&[("HOME", "/Users/u")]),
            Some(PathBuf::from("/Users/u/.config/roamgate-node"))
        );
        assert_eq!(
            config_dir(&[("HOME", "/Users/u"), ("ROAMGATE_NODE_CONFIG_DIR", "/c")]),
            Some(PathBuf::from("/c"))
        );
    }
}
