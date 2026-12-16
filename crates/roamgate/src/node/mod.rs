//! `roamgate node`: a machine's node beside the home (the desktop).
//!
//! - `roamgate node --stdio`: the home's link over ssh ([`stdio`]).
//! - `roamgate node accounts`: the home's account work on this machine
//!   ([`accounts`]).
//! - `roamgate node --listen <host:port> --home <origin>`: the same front
//!   and standalone core as the server, serving the browser this
//!   machine's own connection only ([`listen`]); its core's families are
//!   [`families`]'.
//! - [`offline`]: the node's copy of its home and its outbox, for the
//!   page while the home is unreachable.

pub mod accounts;
pub mod families;
pub mod listen;
pub mod offline;
pub mod page;
pub mod redirect;
pub mod stdio;

pub use families::{home_method, node_families, served_by_home};

/// Runs the node with its flags; returns the exit code.
pub async fn run(args: &[String]) -> u8 {
    if args.first().map(String::as_str) == Some("accounts") {
        let args = args[1..].to_vec();
        return tokio::task::spawn_blocking(move || accounts::run(&args))
            .await
            .unwrap_or(1);
    }
    if args.iter().any(|arg| arg == "--stdio") {
        return stdio::run_stdio(args).await;
    }
    listen::run(args).await
}

/// What a node's page is told of it (its hello's `node`, `GET
/// /api/node`): the home's origin, its connection, its version and, when
/// it was given one, its own origin on the home's site; None outside a
/// node.
pub fn advertisement() -> Option<serde_json::Value> {
    let home = roamgate_base::node::process_home()?;
    let mut node = serde_json::json!({
        "home": home,
        "connection_id": roamgate_base::node::NODE_CONNECTION_ID,
        "version": crate::VERSION,
    });
    if let Some(public) = roamgate_base::node::process_public_origin() {
        node["public_origin"] = public.into();
    }
    Some(node)
}
