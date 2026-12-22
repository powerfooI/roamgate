//! A test run never writes the user's real proxy log: cargo sets
//! `CCP_STATE_DIR` (the workspace's `.cargo/config.toml`), and the log and
//! state directory resolve under it.

use std::path::PathBuf;

#[test]
fn tests_write_the_proxy_log_under_the_harness_state_dir() {
    let dir = std::env::var_os("CCP_STATE_DIR").map(PathBuf::from).expect(
        "CCP_STATE_DIR is not set: run the tests through cargo, which sets it from .cargo/config.toml",
    );
    let log = claude_code_proxy::paths::log_file();
    assert!(
        log.starts_with(&dir),
        "{} is not under {}",
        log.display(),
        dir.display()
    );
    assert!(claude_code_proxy::paths::state_dir().starts_with(&dir));
    let home = std::env::var("HOME").unwrap_or_default();
    let real = PathBuf::from(home).join(".local/state/claude-code-proxy");
    assert!(!log.starts_with(&real), "{} is the real log", log.display());
}
