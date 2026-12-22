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

/// Binds the proxy's port; on unix with `SO_REUSEPORT`, so the next proxy
/// binds it too while this one drains.
pub fn bind(addr: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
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
