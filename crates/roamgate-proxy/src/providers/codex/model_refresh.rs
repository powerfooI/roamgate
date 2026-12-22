//! Keeps the Codex model catalog current without a proxy release: at start-up
//! and then hourly, fetch the backend's `/models` listing (what the Codex CLI
//! caches in `models_cache.json`) and hand it to `model_catalog`. Failures,
//! including a missing Codex login, leave the Codex CLI's cache and the
//! compiled baseline in charge and are retried later. Only the default
//! ChatGPT backend is asked: a custom Codex base URL (a test double, a relay)
//! need not serve `/models`.

use std::time::Duration;

use crate::logging::create_logger;

use super::auth::constants::CODEX_API_ENDPOINT;
use super::client::CodexHttpClient;
use super::translate::model_catalog::{cached_client_version, set_remote_catalog};

/// Used when no Codex CLI cache tells which client version to ask for. The
/// backend hides models newer clients need, so keep it at a recent release.
pub const FALLBACK_CLIENT_VERSION: &str = "0.177.1";

const REFRESH_INTERVAL: Duration = Duration::from_secs(60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);

pub fn client_version() -> String {
    cached_client_version().unwrap_or_else(|| FALLBACK_CLIENT_VERSION.to_string())
}

/// One fetch; returns the number of models now in the fetched catalog.
pub async fn refresh_once(client: &CodexHttpClient) -> Result<usize, String> {
    let body = client
        .fetch_models(&client_version())
        .await
        .map_err(|err| err.to_string())?;
    set_remote_catalog(&body).ok_or_else(|| "unparseable Codex models listing".to_string())
}

/// Spawns the refresh loop on the current runtime, unless the proxy talks to
/// a custom Codex base URL.
pub fn spawn() -> Option<tokio::task::JoinHandle<()>> {
    if cfg!(test) || crate::config::codex_base_url(CODEX_API_ENDPOINT) != CODEX_API_ENDPOINT {
        return None;
    }
    Some(tokio::spawn(async move {
        let client = CodexHttpClient::new();
        let logger = create_logger("codex-models");
        loop {
            let wait = match refresh_once(&client).await {
                Ok(count) => {
                    logger.info(
                        "codex model catalog refreshed",
                        Some(serde_json::Map::from_iter([(
                            "models".to_string(),
                            serde_json::json!(count),
                        )])),
                    );
                    REFRESH_INTERVAL
                }
                Err(error) => {
                    logger.debug(
                        "codex model catalog refresh failed",
                        Some(serde_json::Map::from_iter([(
                            "error".to_string(),
                            serde_json::json!(error),
                        )])),
                    );
                    RETRY_INTERVAL
                }
            };
            tokio::time::sleep(wait).await;
        }
    }))
}
