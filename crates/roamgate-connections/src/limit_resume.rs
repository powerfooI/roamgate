//! Resuming the sessions a usage limit stopped, once it resets
//! (server/src/limit-resume): [`store`] keeps what was seen and resumed
//! across restarts, [`connection`] is a connection's Claude panes as the
//! resumer sees them, [`scheduler`] looks and resumes. The same resumer
//! continues the sessions a Herdr restart or a reboot cut mid-turn
//! ([`restart`]: what it keeps of each pane, and how a transcript says
//! its last turn was cut).

pub mod connection;
pub mod restart;
pub mod scheduler;
pub mod store;
