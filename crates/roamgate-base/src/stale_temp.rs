//! Temporary directories a run makes under the system's temporary root,
//! named so that the next run can tell a dead run's from a live one's
//! (scripts/stale-temp.ts does the same for `bun test`).
//!
//! A run removes what it makes when it ends, but one killed (a timeout,
//! ^C, a crash) cannot: on 2026-11-25 and 2026-11-30 such leftovers took
//! every inode of /tmp (a tmpfs) and broke every shell and test of the
//! machine. So the name carries the process that made it (`<prefix><pid>-XX`,
//! the pid in base 36: as short as the six random characters it replaces,
//! for the Unix socket paths under it), and a run first removes the ones of
//! its prefix whose process is gone and that no process still names in its
//! arguments (an SSH master a dead run left, its control socket in there).
//!
//! The pid alone cannot tell: a run in another PID namespace (a sandboxed
//! agent's shell, a container sharing /tmp) has a pid that means nothing
//! here, and on 2026-12-01 a run removed such a live run's directory under
//! it. So a run also holds an exclusive lock on [`OWNER_LOCK`] in its
//! directory while it lives: the kernel drops it with the process, whatever
//! its namespace, and a directory whose lock another holds is never removed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::process::pid_alive;

/// A name without a process (an older run's) is left this long.
pub const UNOWNED_GRACE: Duration = Duration::from_secs(6 * 60 * 60);

/// A file in a run's directory kept on purpose (`PARITY_KEEP`): it goes
/// as one without its process does, a few hours old, not with the next run.
pub const KEPT_MARKER: &str = ".kept";

/// The file in a run's directory its process holds locked while it lives.
pub const OWNER_LOCK: &str = ".owner.lock";

/// A directory without [`OWNER_LOCK`] (an older run's, or one being made)
/// whose process looks gone is left this long: the lock comes right after
/// the directory.
pub const UNLOCKED_GRACE: Duration = Duration::from_secs(60);

/// Whether a run's process holds `dir`'s [`OWNER_LOCK`]: None when the
/// directory has none.
fn lock_held(dir: &Path) -> Option<bool> {
    let file = std::fs::File::open(dir.join(OWNER_LOCK)).ok()?;
    Some(match file.try_lock() {
        Ok(()) => false,
        Err(std::fs::TryLockError::WouldBlock) => true,
        // Cannot tell: as held, kept.
        Err(std::fs::TryLockError::Error(_)) => true,
    })
}

/// The process `name` (under `prefix`) says made it, if it says one.
fn owner(prefix: &str, name: &str) -> Option<i32> {
    let rest = name.strip_prefix(prefix)?;
    let (pid, _) = rest.split_once('-')?;
    if pid.is_empty()
        || !pid
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    {
        return None;
    }
    i32::from_str_radix(pid, 36).ok()
}

/// `pid` in base 36, as names carry it.
fn pid_tag(pid: u32) -> String {
    let mut digits = Vec::new();
    let mut rest = pid;
    loop {
        digits.push(char::from_digit(rest % 36, 36).unwrap_or('0'));
        rest /= 36;
        if rest == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// The command lines of the processes running now, as far as they can be
/// read: none on Windows (no SSH masters there).
fn command_lines() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .filter_map(|entry| std::fs::read(entry.path().join("cmdline")).ok())
            .map(|raw| String::from_utf8_lossy(&raw).replace('\0', " "))
            .collect()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("ps")
            .args(["-axww", "-o", "command="])
            .output()
            .map(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        Vec::new()
    }
}

/// Removes the directories `prefix` names under `root` whose process is
/// gone (those without one, or kept, once older than [`UNOWNED_GRACE`])
/// and that no running process names. Never fails: what it cannot remove
/// stays.
// The ages are the file system's modification times: the real clock's.
#[allow(clippy::disallowed_methods)]
pub fn sweep(prefix: &str, root: &Path) -> Vec<PathBuf> {
    sweep_at(prefix, root, SystemTime::now())
}

fn sweep_at(prefix: &str, root: &Path, now: SystemTime) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let stale: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) {
                return None;
            }
            let path = entry.path();
            let age = || {
                entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| now.duration_since(modified).ok())
            };
            let older = |grace: Duration| age().is_some_and(|age| age >= grace);
            let kept = path.join(KEPT_MARKER).exists();
            let gone = if kept {
                older(UNOWNED_GRACE)
            } else {
                let pid_gone = |pid: i32| pid as u32 != std::process::id() && !pid_alive(pid);
                match (lock_held(&path), owner(prefix, &name)) {
                    (Some(true), _) => false,
                    // Its process is gone, whatever namespace it ran in.
                    (Some(false), _) => true,
                    (None, Some(pid)) => pid_gone(pid) && older(UNLOCKED_GRACE),
                    (None, None) => older(UNOWNED_GRACE),
                }
            };
            gone.then(|| entry.path())
        })
        .collect();
    if stale.is_empty() {
        return stale;
    }
    let running = command_lines();
    stale
        .into_iter()
        // By its name: a process may name it through another path to the
        // same root (macOS' /private/tmp for /tmp).
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            !running.iter().any(|line| line.contains(name.as_ref()))
        })
        .filter(|path| std::fs::remove_dir_all(path).is_ok())
        .collect()
}

/// A run's directory (see [`run_tempdir`]): removed when dropped, its
/// [`OWNER_LOCK`] held until then.
pub struct RunTempDir {
    // Declared first, dropped first: Windows removes no open file.
    lock: Option<std::fs::File>,
    dir: tempfile::TempDir,
}

impl RunTempDir {
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Leaves the directory, unlocked, for the sweep to remove by its age
    /// (with [`KEPT_MARKER`]) or as a dead run's.
    pub fn keep(mut self) -> PathBuf {
        drop(self.lock.take());
        self.dir.keep()
    }
}

/// A new directory `<prefix><pid>-XX` under `root`, locked by this process
/// and removed when dropped, once the dead runs' of that prefix are removed.
pub fn run_tempdir(prefix: &str, root: &Path) -> std::io::Result<RunTempDir> {
    sweep(prefix, root);
    let dir = tempfile::Builder::new()
        .prefix(&format!("{prefix}{}-", pid_tag(std::process::id())))
        .rand_bytes(2)
        .tempdir_in(root)?;
    let lock = std::fs::File::create(dir.path().join(OWNER_LOCK))?;
    lock.lock()?;
    Ok(RunTempDir {
        lock: Some(lock),
        dir,
    })
}

/// The directories [`tempdir_until_thread_exit`] made, removed again when
/// the thread ends: a while, if a file there is still open (a blocking task
/// the runtime left running ends soon after).
struct AtThreadExit(std::cell::RefCell<Vec<PathBuf>>);

impl Drop for AtThreadExit {
    fn drop(&mut self) {
        for path in self.0.borrow().iter() {
            for _ in 0..100 {
                if std::fs::remove_dir_all(path).is_ok() || !path.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

thread_local! {
    static AT_THREAD_EXIT: AtThreadExit = const { AtThreadExit(std::cell::RefCell::new(Vec::new())) };
}

/// A test's temporary directory, removed when dropped and, if that failed,
/// again when the test's thread ends. Windows cannot remove a file still
/// open: a SQLite database a task of the test's runtime still holds (a
/// service's clone) stays open until the runtime is gone, after the test's
/// own values, or until a blocking task it left ends; the thread ends after
/// the runtime.
pub fn tempdir_until_thread_exit() -> tempfile::TempDir {
    until_thread_exit(tempfile::tempdir().expect("a temporary directory"))
}

/// [`tempdir_until_thread_exit`] for a directory made otherwise (a prefix,
/// a root of its own).
pub fn until_thread_exit(dir: tempfile::TempDir) -> tempfile::TempDir {
    let path = dir.path().to_path_buf();
    AT_THREAD_EXIT.with(|later| later.0.borrow_mut().push(path));
    dir
}

#[cfg(test)]
mod tests;
