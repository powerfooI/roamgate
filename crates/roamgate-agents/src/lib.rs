//! Roamgate's agent sessions (Rust migration plan, section 6.2): the
//! transcript readers of the eight agents (Claude, Codex, Pi, OMP, Kimi,
//! Grok, Muse, Antigravity), the history projection, tasks, artifacts,
//! commands, ATIF, token usage, compaction, tail reads, the history watch,
//! seen marks, session resolution and the agent messenger. Ported from
//! `server/src/agent/` decision for decision; what Bun's readers give is
//! what these give (held to the `contract/vectors/session-*.json` cases).

#[macro_use]
pub mod js;

pub mod activity;
pub mod antigravity;
pub mod artifacts;
pub mod codex_injected;
pub mod codex_layout;
pub mod codex_recovery;
pub mod codex_tasks;
pub mod commands;
pub mod compaction;
pub mod cwd_sessions;
pub mod extract;
pub mod files;
pub mod grok;
pub mod handlers;
pub mod history;
pub mod history_watch;
pub mod holders;
pub mod images;
pub mod index_store;
pub mod maki;
pub mod messages;
pub mod messenger;
pub mod owned_panes;
pub mod paths;
pub mod projection;
pub mod registry;
pub mod resolver;
pub mod rewind;
pub mod seen;
pub mod session;
pub mod session_convert;
pub mod shared;
pub mod subagent_handover;
pub mod tail;
pub mod tasks;
pub mod title;
pub mod token_usage;
pub mod trajectory;
pub mod utils;

pub use registry::*;

#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod rewind_history_tests;
#[cfg(test)]
mod tail_tests;
#[cfg(test)]
mod vectors_tests;
