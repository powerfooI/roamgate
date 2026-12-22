//! What Roamgate's supervisor needs to replace a running proxy with a new
//! binary's without dropping a request: which build a proxy runs, a drain
//! (stop accepting, finish what is in flight, exit), and a listener a new
//! proxy can bind while the old one still holds the port (unix).

use std::sync::OnceLock;

use tokio::sync::Notify;

/// The build of a binary: its size and modification time. A deploy that
/// installs a new binary changes it; the running proxy keeps the one it
/// started with.
pub fn build_of(path: &std::path::Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!("{}-{}", metadata.len(), modified.as_nanos()))
}

/// This process's build, read once at its start.
pub fn build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| build_of(&exe))
            .unwrap_or_default()
    })
}

/// Rung by `POST /control/drain`: the server stops accepting and exits
/// once the requests in flight are done.
pub fn drain() -> &'static Notify {
    static DRAIN: OnceLock<Notify> = OnceLock::new();
    DRAIN.get_or_init(Notify::new)
}

/// Set by Roamgate's supervisor on the proxy it starts to take over from a
/// running one: only then may two proxies share the port.
pub const HANDOVER_ENV: &str = "ROAMGATE_PROXY_HANDOVER";

/// Binds the proxy's port; on unix with `SO_REUSEPORT`, so the next proxy
/// binds it too while this one drains. Outside a handover
/// (`ROAMGATE_PROXY_HANDOVER` unset) it refuses while another listener
/// answers on the port: a second proxy would split its requests.
pub fn bind(addr: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    bind_with(addr, std::env::var_os(HANDOVER_ENV).is_some())
}

/// `bind`, saying whether this is a handover.
pub fn bind_with(
    addr: std::net::SocketAddr,
    handover: bool,
) -> std::io::Result<tokio::net::TcpListener> {
    if !handover && addr.port() != 0 && someone_listens(addr) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            format!("another proxy already listens on {addr}"),
        ));
    }
    let socket = if addr.is_ipv4() {
        tokio::net::TcpSocket::new_v4()?
    } else {
        tokio::net::TcpSocket::new_v6()?
    };
    #[cfg(unix)]
    {
        socket.set_reuseaddr(true)?;
        socket.set_reuseport(true)?;
    }
    socket.bind(addr)?;
    socket.listen(1024)
}

/// Whether something accepts connections on `addr` (an unspecified address
/// is checked on loopback).
fn someone_listens(addr: std::net::SocketAddr) -> bool {
    let mut target = addr;
    if target.ip().is_unspecified() {
        target.set_ip(if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    std::net::TcpStream::connect_timeout(&target, std::time::Duration::from_millis(500)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_second_proxy_is_refused_outside_a_handover() {
        let first = bind_with("127.0.0.1:0".parse().unwrap(), false).unwrap();
        let addr = first.local_addr().unwrap();
        let second = bind_with(addr, false);
        assert_eq!(
            second.map(|_| ()).unwrap_err().kind(),
            std::io::ErrorKind::AddrInUse
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_handover_shares_the_port() {
        let first = bind_with("127.0.0.1:0".parse().unwrap(), false).unwrap();
        let addr = first.local_addr().unwrap();
        assert!(bind_with(addr, true).is_ok());
    }
}
