//! Conversation mode's Codex drivers: `codex app-server` headless (the
//! protocol driver and its JSON-RPC codec), the `codex` TUI (the terminal
//! driver) and the companion's memory directory, implementing
//! roamgate-conversation's driver traits.

pub mod app_server;
pub mod flags;
pub mod memory;
pub mod tui;

use std::sync::Arc;

use roamgate_conversation::driver::ConversationDriver;

pub use app_server::{CodexCodec, CodexProtocolDriver, codex_capabilities};
pub use memory::CodexMemoryDriver;
pub use tui::CodexTerminalDriver;

/// Codex's drivers: headless over its app server, TUI and memory.
pub fn codex_driver() -> ConversationDriver {
    ConversationDriver {
        protocol: Arc::new(CodexProtocolDriver),
        terminal: Arc::new(CodexTerminalDriver),
        memory: Arc::new(CodexMemoryDriver),
    }
}
