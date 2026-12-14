//! The merge requests' records last read, by URL: a review opens on the one
//! it knows at once (its diff is the checkout's, for those SHAs) and reads
//! the forge's after, in the background. Kept on disk when a path is given
//! ([`persist_at`]), so a restarted server opens as fast.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use super::gitlab::MergeRequestInfo;

struct Known {
    info: MergeRequestInfo,
    /// When it was read (monotonic ms); none: loaded from disk, never read
    /// since.
    at: Option<f64>,
}

#[derive(Default)]
struct Store {
    records: HashMap<String, Known>,
    path: Option<PathBuf>,
    reading: HashSet<String>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the records in `path` (a JSON object by URL), loading the ones it
/// holds. Records already known stay.
pub fn persist_at(path: &Path) {
    let loaded: HashMap<String, MergeRequestInfo> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut store = store();
    store.path = Some(path.to_owned());
    for (url, info) in loaded {
        store.records.entry(url).or_insert(Known { info, at: None });
    }
}

/// The SHAs a diff is read at.
fn shas(info: &MergeRequestInfo) -> (&str, &str, &str) {
    (&info.base_sha, &info.start_sha, &info.head_sha)
}

/// Records `info` as `url`'s, read at `now` (monotonic ms); on disk when
/// its SHAs moved.
pub fn remember(url: &str, info: &MergeRequestInfo, now: f64) {
    let mut store = store();
    let moved = store
        .records
        .get(url)
        .is_none_or(|known| shas(&known.info) != shas(info));
    store.records.insert(
        url.to_owned(),
        Known {
            info: info.clone(),
            at: Some(now),
        },
    );
    if moved && let Some(path) = store.path.clone() {
        let all: HashMap<&String, &MergeRequestInfo> = store
            .records
            .iter()
            .map(|(url, known)| (url, &known.info))
            .collect();
        if let Ok(bytes) = serde_json::to_vec(&all) {
            write_atomically(&path, &bytes);
        }
    }
}

fn write_atomically(path: &Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&temp, bytes).is_ok() && std::fs::rename(&temp, path).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

/// `url`'s record, and whether it is older than `fresh` ms at `now` (or
/// never read by this server).
pub fn known(url: &str, fresh: f64, now: f64) -> Option<(MergeRequestInfo, bool)> {
    let store = store();
    let known = store.records.get(url)?;
    let stale = known.at.is_none_or(|at| now - at >= fresh);
    Some((known.info.clone(), stale))
}

/// What the review's code is at, as last read: changes when the merge
/// request's head or base moves. None: never read.
pub fn state_of(url: &str) -> Option<String> {
    let store = store();
    let known = store.records.get(url)?;
    let (base, start, head) = shas(&known.info);
    Some(format!("mr:{base}:{start}:{head}"))
}

/// Claims `url`'s background read: false when one is already going.
pub(crate) fn begin_read(url: &str) -> bool {
    store().reading.insert(url.to_owned())
}

pub(crate) fn end_read(url: &str) {
    store().reading.remove(url);
}

/// Records `info` as `url`'s as if read long ago (tests).
#[cfg(test)]
pub(crate) fn remember_stale(url: &str, info: &MergeRequestInfo) {
    store().records.insert(
        url.to_owned(),
        Known {
            info: info.clone(),
            at: None,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(head: &str) -> MergeRequestInfo {
        MergeRequestInfo {
            host: "gitlab.example".into(),
            project: "g/p".into(),
            iid: 1,
            forge: None,
            project_path: None,
            url: String::new(),
            title: String::new(),
            state: "opened".into(),
            base_sha: "b".into(),
            start_sha: "s".into(),
            head_sha: head.into(),
            updated_at: None,
        }
    }

    #[test]
    fn records_moved_are_kept_on_disk_and_loaded_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews").join("merge-requests.json");
        let url = "https://known.example/g/p/-/merge_requests/1";
        // Only this test sets a path: the others never write.
        persist_at(&path);
        remember(url, &info("h1"), 0.0);
        store().path = None;
        let saved: HashMap<String, MergeRequestInfo> =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved[url].head_sha, "h1");
        assert_eq!(state_of(url).as_deref(), Some("mr:b:s:h1"));
        // A restarted server: known from the file, as never read.
        store().records.remove(url);
        assert!(known(url, 30_000.0, 0.0).is_none());
        persist_at(&path);
        store().path = None;
        let (loaded, stale) = known(url, 30_000.0, 0.0).unwrap();
        assert_eq!(loaded.head_sha, "h1");
        assert!(stale);
        // Read now: fresh for 30 s.
        remember(url, &info("h1"), 1_000.0);
        assert!(!known(url, 30_000.0, 30_999.0).unwrap().1);
        assert!(known(url, 30_000.0, 31_000.0).unwrap().1);
    }
}
