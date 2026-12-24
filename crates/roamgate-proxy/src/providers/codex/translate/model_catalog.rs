//! Advisory model metadata from two sources: the catalog the proxy fetches
//! from the Codex backend itself (`model_refresh`, kept in memory) and
//! `$CODEX_HOME/models_cache.json` (default `~/.codex/models_cache.json`), the
//! Codex CLI's copy of the same listing. A fetched entry wins over the file's
//! for the same slug; the file fills in when the fetch has not run or fails.
//! Reading the file needs no credentials and makes no network request. Cache
//! age, client version and provider identity do not establish authorization:
//! the upstream still decides access. Compiled models remain the baseline even
//! when both sources are absent or invalid.
//!
//! Snapshots are checked at most once per second and parsed only on metadata
//! changes. Invalid or missing files clear the extension, not the baseline.

use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

use serde::Deserialize;

const MAX_CACHE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_MODELS: usize = 4096;
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogModel {
    pub slug: String,
    pub use_responses_lite: bool,
    pub supported_in_api: bool,
    pub listed: bool,
    /// Codex's own window for the model, and the share of it Codex treats as
    /// usable (`effective_context_window_percent`).
    pub context_window: Option<u32>,
    pub effective_context_window_percent: Option<u32>,
}

/// Codex's default when an entry gives no `effective_context_window_percent`.
const DEFAULT_EFFECTIVE_PERCENT: u32 = 95;

impl CatalogModel {
    /// The input window Codex works with for this model: its catalog window
    /// scaled by the effective percent. What clients should compact against.
    pub fn effective_context_window(&self) -> Option<u32> {
        let window = self.context_window.filter(|&w| w > 0)?;
        let percent = self
            .effective_context_window_percent
            .filter(|&p| (1..=100).contains(&p))
            .unwrap_or(DEFAULT_EFFECTIVE_PERCENT);
        Some((u64::from(window) * u64::from(percent) / 100) as u32)
    }
}

#[derive(Deserialize)]
struct CacheFile {
    models: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct CacheClientVersion {
    client_version: Option<String>,
}

#[derive(Deserialize)]
struct CacheModel {
    slug: String,
    #[serde(default)]
    use_responses_lite: bool,
    supported_in_api: bool,
    visibility: Visibility,
    #[serde(default)]
    context_window: Option<u32>,
    #[serde(default)]
    effective_context_window_percent: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Visibility {
    List,
    Hide,
    None,
}

#[derive(Default)]
struct CacheState {
    path: Option<PathBuf>,
    checked_at: Option<Instant>,
    key: Option<(SystemTime, u64)>,
    models: Vec<CatalogModel>,
    client_version: Option<String>,
}

static CACHE: OnceLock<Mutex<CacheState>> = OnceLock::new();
static REMOTE: OnceLock<Mutex<Vec<CatalogModel>>> = OnceLock::new();

fn catalog_path() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty());
    let dir = home.or_else(|| {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .filter(|dir| !dir.is_empty())
            .map(|home| PathBuf::from(home).join(".codex").into_os_string())
    })?;
    Some(PathBuf::from(dir).join("models_cache.json"))
}

/// Slugs must not impersonate local aliases, tier suffixes or provider syntax.
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.as_bytes()[0].is_ascii_alphanumeric()
        && slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        && !slug.ends_with("-fast")
        && !slug.ends_with("-ultrafast")
        && !crate::registry::is_anthropic_alias(slug)
        && !crate::registry::is_cursor_model(slug)
}

/// Malformed entries are skipped; required metadata must not grant access by
/// default. The optional Lite field defaults to false, as it does in Codex.
fn parse_catalog(bytes: &[u8]) -> Option<Vec<CatalogModel>> {
    if bytes.len() as u64 > MAX_CACHE_BYTES {
        return None;
    }
    let file: CacheFile = serde_json::from_slice(bytes).ok()?;
    if file.models.len() > MAX_MODELS {
        return None;
    }
    let mut seen = HashSet::new();
    Some(
        file.models
            .into_iter()
            .filter_map(|value| serde_json::from_value::<CacheModel>(value).ok())
            .filter(|model| valid_slug(&model.slug) && seen.insert(model.slug.clone()))
            .map(|model| CatalogModel {
                listed: matches!(model.visibility, Visibility::List),
                slug: model.slug,
                use_responses_lite: model.use_responses_lite,
                supported_in_api: model.supported_in_api,
                context_window: model.context_window,
                effective_context_window_percent: model.effective_context_window_percent,
            })
            .collect(),
    )
}

impl CacheState {
    fn load(&mut self, path: Option<&Path>, now: Instant) -> Vec<CatalogModel> {
        if self.path.as_deref() != path {
            *self = Self {
                path: path.map(Path::to_path_buf),
                ..Self::default()
            };
        }
        if self
            .checked_at
            .is_some_and(|last| now.duration_since(last) < CHECK_INTERVAL)
        {
            return self.models.clone();
        }
        self.checked_at = Some(now);
        let metadata = path
            .and_then(|p| fs::metadata(p).ok())
            .filter(|meta| meta.is_file() && meta.len() <= MAX_CACHE_BYTES);
        let key = metadata.and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        if key.is_some() && key == self.key {
            return self.models.clone();
        }
        self.key = None;
        self.client_version = None;
        self.models = path
            .filter(|_| key.is_some())
            .and_then(|p| {
                let file = fs::File::open(p).ok()?;
                let mut bytes = Vec::new();
                file.take(MAX_CACHE_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
                self.key = key;
                self.client_version = parse_client_version(&bytes);
                parse_catalog(&bytes)
            })
            .unwrap_or_default();
        self.models.clone()
    }
}

fn parse_client_version(bytes: &[u8]) -> Option<String> {
    serde_json::from_slice::<CacheClientVersion>(bytes)
        .ok()?
        .client_version
        .filter(|version| {
            !version.is_empty()
                && version.len() <= 64
                && version
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+'))
        })
}

fn with_file_cache<T>(f: impl FnOnce(&mut CacheState) -> T) -> T {
    let mut state = CACHE
        .get_or_init(|| Mutex::new(CacheState::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut state)
}

fn remote_models() -> Vec<CatalogModel> {
    REMOTE
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Fetched entries first, then file entries for slugs the fetch did not list.
fn merge(remote: Vec<CatalogModel>, file: Vec<CatalogModel>) -> Vec<CatalogModel> {
    let mut seen: HashSet<String> = remote.iter().map(|model| model.slug.clone()).collect();
    let mut out = remote;
    out.extend(
        file.into_iter()
            .filter(|model| seen.insert(model.slug.clone())),
    );
    out
}

/// Replaces the fetched catalog with a backend `/models` response body. An
/// unparseable body leaves the previous catalog in place and returns `None`;
/// otherwise returns how many models were kept.
pub fn set_remote_catalog(bytes: &[u8]) -> Option<usize> {
    let models = parse_catalog(bytes)?;
    let count = models.len();
    *REMOTE
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = models;
    Some(count)
}

/// The Codex CLI version recorded in its model cache, so a fetch asks the
/// backend for the same listing the installed CLI sees.
pub fn cached_client_version() -> Option<String> {
    let path = catalog_path();
    with_file_cache(|state| {
        state.load(path.as_deref(), Instant::now());
        state.client_version.clone()
    })
}

pub fn catalog_models() -> Vec<CatalogModel> {
    let path = catalog_path();
    let file = with_file_cache(|state| state.load(path.as_deref(), Instant::now()));
    merge(remote_models(), file)
}

pub fn catalog_model(slug: &str) -> Option<CatalogModel> {
    catalog_models()
        .into_iter()
        .find(|model| model.slug == slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(slug: &str) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"fetched_at":"2020-01-01T00:00:00Z", "client_version":"old", "models":[
                {"slug":slug,"supported_in_api":true,"visibility":"list","use_responses_lite":true}
            ]}),
        )
        .unwrap()
    }

    #[test]
    fn parses_metadata_without_trusting_incomplete_entries() {
        let models = parse_catalog(br#"{"models":[
            {"slug":"gpt-future","supported_in_api":true,"visibility":"list","use_responses_lite":true},
            {"slug":"gpt-hidden","supported_in_api":true,"visibility":"hide"},
            {"slug":"gpt-denied","supported_in_api":false,"visibility":"list"},
            {"slug":"gpt-incomplete"},
            {"slug":"gpt-bad","supported_in_api":"true","visibility":"list"},
            {"slug":"gpt-future","supported_in_api":false,"visibility":"hide"},
            {"slug":"gpt-unknown-visibility","supported_in_api":true,"visibility":"unknown"}
        ]}"#).unwrap();
        assert_eq!(models.len(), 3);
        assert!(models[0].use_responses_lite);
        assert!(!models[1].listed);
        assert!(!models[1].use_responses_lite);
        assert!(!models[2].supported_in_api);
    }

    #[test]
    fn rejects_reserved_or_unsafe_slugs() {
        for slug in [
            "",
            "../gpt-test",
            "gpt-test\n",
            "gpt-test[1m]",
            "gpt-test-fast",
            "gpt-test-ultrafast",
            "opus",
            "claude-sonnet-5",
            "cursor",
            "cursor:test",
            "-test",
        ] {
            assert!(!valid_slug(slug), "{slug:?}");
        }
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(valid_slug("gpt-7.2-codex"));
    }

    #[test]
    fn invalid_or_oversized_catalog_is_not_an_extension() {
        for bytes in [b"not json".as_slice(), b"[]", b"{}", b"{\"models\":null}"] {
            assert!(parse_catalog(bytes).is_none());
        }
        assert!(parse_catalog(&vec![b' '; MAX_CACHE_BYTES as usize + 1]).is_none());
        let many = serde_json::to_vec(&json!({"models":vec![json!({}); MAX_MODELS + 1]})).unwrap();
        assert!(parse_catalog(&many).is_none());
        assert_eq!(parse_catalog(b"{\"models\":[]}").unwrap(), vec![]);
    }

    #[test]
    fn fetched_entries_win_and_file_fills_in() {
        let remote = parse_catalog(
            br#"{"models":[
            {"slug":"gpt-new","supported_in_api":true,"visibility":"list"},
            {"slug":"gpt-both","supported_in_api":true,"visibility":"hide"}
        ]}"#,
        )
        .unwrap();
        let file = parse_catalog(
            br#"{"models":[
            {"slug":"gpt-both","supported_in_api":true,"visibility":"list"},
            {"slug":"gpt-old","supported_in_api":true,"visibility":"list"}
        ]}"#,
        )
        .unwrap();
        let merged = merge(remote, file);
        let slugs: Vec<_> = merged.iter().map(|m| m.slug.as_str()).collect();
        assert_eq!(slugs, ["gpt-new", "gpt-both", "gpt-old"]);
        assert!(!merged[1].listed, "the fetched entry decides visibility");
    }

    #[test]
    fn client_version_is_read_only_when_well_formed() {
        assert_eq!(
            parse_client_version(br#"{"client_version":"0.177.1","models":[]}"#).as_deref(),
            Some("0.177.1")
        );
        for bytes in [
            br#"{"models":[]}"#.as_slice(),
            br#"{"client_version":"","models":[]}"#,
            br#"{"client_version":"1.0&x=y","models":[]}"#,
            br#"{"client_version":7,"models":[]}"#,
        ] {
            assert_eq!(parse_client_version(bytes), None);
        }
    }

    #[test]
    fn snapshots_refresh_and_never_cross_paths() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        fs::write(&a, fixture("gpt-a")).unwrap();
        fs::write(&b, fixture("gpt-b")).unwrap();
        let now = Instant::now();
        let later = now + CHECK_INTERVAL;
        let mut state = CacheState::default();
        assert_eq!(state.load(Some(&a), now)[0].slug, "gpt-a");
        // Switching paths bypasses the polling interval, even at equal size.
        assert_eq!(state.load(Some(&b), now)[0].slug, "gpt-b");
        fs::write(&b, b"broken").unwrap();
        assert_eq!(state.load(Some(&b), now)[0].slug, "gpt-b");
        assert!(state.load(Some(&b), later).is_empty());
        fs::write(&b, fixture("gpt-restored")).unwrap();
        assert_eq!(
            state.load(Some(&b), later + CHECK_INTERVAL)[0].slug,
            "gpt-restored"
        );
        fs::remove_file(&b).unwrap();
        assert!(state.load(Some(&b), later + CHECK_INTERVAL * 2).is_empty());
        assert!(state.load(None, later + CHECK_INTERVAL * 3).is_empty());
        assert!(
            state
                .load(Some(dir.path()), later + CHECK_INTERVAL * 4)
                .is_empty()
        );
    }

    #[test]
    fn effective_context_window_scales_the_catalog_window() {
        let models = parse_catalog(br#"{"models":[
            {"slug":"gpt-a","supported_in_api":true,"visibility":"list","context_window":272000,"effective_context_window_percent":95},
            {"slug":"gpt-b","supported_in_api":true,"visibility":"list","context_window":500000},
            {"slug":"gpt-c","supported_in_api":true,"visibility":"list"}
        ]}"#)
        .unwrap();
        let windows: Vec<_> = models
            .iter()
            .map(CatalogModel::effective_context_window)
            .collect();
        assert_eq!(windows, vec![Some(258_400), Some(475_000), None]);
    }
}
