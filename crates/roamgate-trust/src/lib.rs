//! Folders the user trusted, shared between the agents.
//!
//! Each agent asks once per folder whether to trust it, and keeps the
//! answer in its own store ([`stores`]). Roamgate keeps one list per
//! machine of the folders trusted in any of them ([`list`]): a pass over
//! a machine's stores ([`plan`]) adds what they trust to the list, makes
//! them forget what the user removed in Settings, and, before an agent
//! starts in a folder the list covers (the folder, a parent, or a
//! worktree's main repository), marks it trusted in that agent's stores,
//! so switching agents never asks again. [`local`] runs a pass on this
//! machine, [`remote`] over a connection's SSH command.

pub mod cksum;
pub mod list;
pub mod local;
pub mod paths;
pub mod plan;
pub mod remote;
pub mod stores;

pub use list::{Folder, HostList, ListFile, TrustList};
pub use plan::{Layout, Plan, Start, Texts, Write};
pub use stores::Repo;

/// An agent with a trust store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Agent {
    Claude,
    Codex,
    Agy,
    Pi,
}

impl Agent {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Agy, Self::Pi];

    /// Roamgate's agent id ("claude", "codex", "agy", "pi").
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.id() == id)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
            Self::Pi => "pi",
        }
    }
}

/// An agent about to start: where, and the environment its profile sets
/// (an account's `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or AGY's `HOME`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRequest {
    pub agent: Agent,
    pub cwd: String,
    pub env: Vec<(String, String)>,
}

/// The stores a profile's environment points the starting agent at,
/// besides the user's own.
pub fn profile_stores(agent: Agent, env: &[(String, String)]) -> Vec<String> {
    let var = |name: &str| {
        env.iter()
            .find(|(key, value)| key == name && !value.is_empty())
            .map(|(_, value)| value.trim_end_matches('/').to_owned())
    };
    match agent {
        Agent::Claude => var("CLAUDE_CONFIG_DIR")
            .map(|dir| format!("{dir}/.claude.json"))
            .into_iter()
            .collect(),
        Agent::Codex => var("CODEX_HOME")
            .map(|dir| format!("{dir}/config.toml"))
            .into_iter()
            .collect(),
        Agent::Agy => var("HOME")
            .map(|home| format!("{home}/{AGY_SETTINGS}"))
            .into_iter()
            .collect(),
        Agent::Pi => var("PI_CODING_AGENT_DIR")
            .map(|dir| format!("{dir}/trust.json"))
            .into_iter()
            .collect(),
    }
}

/// AGY's settings under a home.
pub const AGY_SETTINGS: &str = ".gemini/antigravity-cli/settings.json";

/// What a pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Folders new to the list.
    pub added: usize,
    pub covered: bool,
    /// Stores written.
    pub written: Vec<String>,
    /// Stores left as they were: changed meanwhile, or a write failed
    /// (path, why).
    pub skipped: Vec<(String, String)>,
    pub unreadable: Vec<String>,
}

#[cfg(test)]
mod tests;
