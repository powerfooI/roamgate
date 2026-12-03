//! A started process and whatever it starts, ended together.
//!
//! A command runs in a group of its own: on Unix its process group (the
//! command is spawned with [`own_group`]), on Windows a job object it is
//! put in once started. A [`ProcessGroup`] dropped before its process was
//! reaped (its run's future dropped: a cancelled call, an aborted task)
//! kills the whole group, not only the process it started: a shell's
//! children (a `find` a timed out script was reading) would otherwise
//! outlive it, reparented to init, and pile up on every retry.
//!
//! The groups in flight are known to the process: [`kill_every_group`]
//! ends them all, for a process about to exit without dropping its tasks
//! (`roamgate node --stdio` when its link closes).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

/// What names a group to kill: the leader's pid (its process group's id)
/// on Unix, the job object's handle on Windows.
#[cfg(unix)]
type Handle = u32;
#[cfg(windows)]
type Handle = usize;
#[cfg(not(any(unix, windows)))]
type Handle = ();

static LIVE: LazyLock<Mutex<HashMap<u64, Handle>>> = LazyLock::new(Mutex::default);
static KEYS: AtomicU64 = AtomicU64::new(1);

/// Makes `command` start a group of its own (Unix: its process group).
pub fn own_group(command: &mut tokio::process::Command) {
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(not(unix))]
    let _ = command;
}

/// A started process's group, killed whole when dropped armed.
#[derive(Debug)]
pub struct ProcessGroup {
    key: u64,
    handle: Option<Handle>,
    armed: bool,
}

impl ProcessGroup {
    /// The group of `child`, spawned with [`own_group`].
    pub fn contain(child: &tokio::process::Child) -> Self {
        Self::of(handle_of(child))
    }

    fn of(handle: Option<Handle>) -> Self {
        let key = KEYS.fetch_add(1, Ordering::Relaxed);
        if let Some(handle) = handle {
            LIVE.lock().unwrap().insert(key, handle);
        }
        Self {
            key,
            handle,
            armed: true,
        }
    }

    /// Asks the group to stop (Unix: SIGTERM); nothing on Windows, where
    /// there is no asking.
    pub fn term(&self) {
        #[cfg(unix)]
        if let Some(pid) = self.handle {
            signal(pid, rustix::process::Signal::TERM);
        }
    }

    /// Kills every process of the group.
    pub fn kill(&self) {
        if let Some(handle) = self.handle {
            kill(handle);
        }
    }

    /// Its process ended and was reaped: dropping it no longer kills the
    /// group (what it left running on purpose stays).
    pub fn release(&mut self) {
        self.armed = false;
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        LIVE.lock().unwrap().remove(&self.key);
        let Some(handle) = self.handle else { return };
        if self.armed {
            kill(handle);
        }
        close(handle, self.armed);
    }
}

/// Kills every group still in flight in this process.
pub fn kill_every_group() {
    let live: Vec<Handle> = LIVE.lock().unwrap().values().copied().collect();
    for handle in live {
        kill(handle);
    }
}

#[cfg(unix)]
fn handle_of(child: &tokio::process::Child) -> Option<Handle> {
    child.id()
}

#[cfg(unix)]
fn signal(pid: u32, signal: rustix::process::Signal) {
    if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process_group(pid, signal);
    }
}

#[cfg(unix)]
fn kill(pid: Handle) {
    signal(pid, rustix::process::Signal::KILL);
}

#[cfg(unix)]
fn close(_pid: Handle, _armed: bool) {}

#[cfg(windows)]
#[allow(unsafe_code)] // Win32 job objects
fn handle_of(child: &tokio::process::Child) -> Option<Handle> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    let process = child.raw_handle()?;
    // SAFETY: plain Win32 calls on a handle this function owns and on the
    // child's process handle, which lives as long as `child`.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set == 0 || AssignProcessToJobObject(job, process as _) == 0 {
            CloseHandle(job);
            return None;
        }
        Some(job as usize)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)] // Win32 job objects
fn kill(job: Handle) {
    // SAFETY: `job` is a job handle this module owns until `close`.
    unsafe {
        windows_sys::Win32::System::JobObjects::TerminateJobObject(job as _, 1);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)] // Win32 job objects
fn close(job: Handle, armed: bool) {
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    // SAFETY: `job` is a job handle this module owns; closed once here.
    unsafe {
        if !armed {
            // Released: what the process left running on purpose stays,
            // so closing the job must not kill it.
            let limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            SetInformationJobObject(
                job as _,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
        }
        windows_sys::Win32::Foundation::CloseHandle(job as _);
    }
}

#[cfg(not(any(unix, windows)))]
fn handle_of(_child: &tokio::process::Child) -> Option<Handle> {
    None
}

#[cfg(not(any(unix, windows)))]
fn kill(_handle: Handle) {}

#[cfg(not(any(unix, windows)))]
fn close(_handle: Handle, _armed: bool) {}

#[cfg(all(test, unix))]
#[allow(clippy::disallowed_methods)] // real time: the kernel handles the signals
mod tests {
    use super::*;
    use std::time::Duration;

    /// Whether `pid` is alive: signalable, and not a zombie its new
    /// parent has yet to reap.
    fn alive(pid: i32) -> bool {
        let signalable = rustix::process::Pid::from_raw(pid)
            .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok());
        let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                let (_, after) = stat.rsplit_once(')')?;
                after.split_whitespace().next().map(|state| state == "Z")
            })
            .unwrap_or(false);
        signalable && !zombie
    }

    async fn gone(pid: i32) -> bool {
        for _ in 0..100 {
            if !alive(pid) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    /// A shell that starts a grandchild (its pid on stdout) and waits.
    fn shell_with_grandchild() -> (tokio::process::Child, ProcessGroup) {
        let mut command = tokio::process::Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true);
        own_group(&mut command);
        let child = command.spawn().unwrap();
        let group = ProcessGroup::contain(&child);
        (child, group)
    }

    async fn grandchild(child: &mut tokio::process::Child) -> i32 {
        use tokio::io::AsyncBufReadExt;
        let stdout = child.stdout.take().unwrap();
        let mut line = String::new();
        tokio::io::BufReader::new(stdout)
            .read_line(&mut line)
            .await
            .unwrap();
        line.trim().parse().unwrap()
    }

    #[tokio::test]
    async fn a_group_dropped_armed_kills_the_grandchildren_too() {
        let (mut child, group) = shell_with_grandchild();
        let sleeper = grandchild(&mut child).await;
        assert!(alive(sleeper));
        drop(group);
        drop(child);
        assert!(gone(sleeper).await, "the grandchild outlived its group");
    }

    #[tokio::test]
    async fn a_released_group_leaves_what_it_started() {
        let (mut child, mut group) = shell_with_grandchild();
        let sleeper = grandchild(&mut child).await;
        group.release();
        drop(group);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(alive(sleeper));
        let pid = rustix::process::Pid::from_raw(sleeper).unwrap();
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }

    #[tokio::test]
    async fn the_groups_in_flight_are_known_until_dropped() {
        // (`kill_every_group` itself would end the other tests' groups.)
        let (child, group) = shell_with_grandchild();
        let key = group.key;
        assert_eq!(LIVE.lock().unwrap().get(&key).copied(), child.id());
        drop(group);
        assert_eq!(LIVE.lock().unwrap().get(&key), None);
    }
}
