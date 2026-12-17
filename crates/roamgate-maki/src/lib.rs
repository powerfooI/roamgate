//! Conversation mode's maki drivers: `maki acp` headless (the protocol
//! driver over conversation mode's shared ACP codec), the `maki` TUI (the
//! terminal driver) and the companion's memory directory, implementing
//! roamgate-conversation's driver traits.

pub mod acp;
pub mod flags;
pub mod memory;
pub mod tui;

use std::sync::Arc;

use roamgate_conversation::driver::ConversationDriver;

pub use acp::{MAKI_MODELS, MakiAcpCodec, MakiFlavor, MakiProtocolDriver, maki_capabilities};
pub use memory::MakiMemoryDriver;
pub use tui::MakiTerminalDriver;

/// maki's drivers: headless over ACP, TUI and memory.
pub fn maki_driver() -> ConversationDriver {
    ConversationDriver {
        protocol: Arc::new(MakiProtocolDriver),
        terminal: Arc::new(MakiTerminalDriver),
        memory: Arc::new(MakiMemoryDriver),
    }
}
