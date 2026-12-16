use super::*;

fn tag(pid: i32) -> String {
    pid_tag(pid as u32)
}

fn dead_pid() -> i32 {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id() as i32;
    child.wait().unwrap();
    pid
}

/// A directory as a run left it when its process died: its lock, free.
fn dead_run_dir(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(path.join(OWNER_LOCK), "").unwrap();
}

fn names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_dead_run_s_directory_goes_a_live_run_s_stays() {
    let root = tempfile::tempdir().unwrap();
    let dead = format!("rt-{}-aaaaaa", tag(dead_pid()));
    let live = format!("rt-{}-bbbbbb", pid_tag(std::process::id()));
    dead_run_dir(&root.path().join(&dead).join("inside"));
    dead_run_dir(&root.path().join(&dead));
    std::fs::create_dir(root.path().join(&live)).unwrap();
    std::fs::create_dir(root.path().join("other-1-cccccc")).unwrap();
    assert_eq!(sweep("rt-", root.path()), vec![root.path().join(&dead)]);
    assert_eq!(names(root.path()), vec!["other-1-cccccc".to_owned(), live]);
}

#[test]
fn a_directory_without_its_process_goes_once_a_few_hours_old() {
    let root = tempfile::tempdir().unwrap();
    for name in ["rt-old", "rt-new", "rt-X-y"] {
        std::fs::create_dir(root.path().join(name)).unwrap();
    }
    let now = std::fs::metadata(root.path().join("rt-new"))
        .unwrap()
        .modified()
        .unwrap();
    let old = now - UNOWNED_GRACE - Duration::from_secs(60);
    crate::lock::open_dir(&root.path().join("rt-old"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    sweep_at("rt-", root.path(), now);
    assert_eq!(names(root.path()), vec!["rt-X-y", "rt-new"]);
}

#[test]
fn a_kept_run_goes_by_its_age_not_with_the_next_run() {
    let root = tempfile::tempdir().unwrap();
    let kept = root.path().join(format!("rt-{}-ffffff", tag(dead_pid())));
    std::fs::create_dir(&kept).unwrap();
    std::fs::write(kept.join(KEPT_MARKER), "").unwrap();
    let now = std::fs::metadata(&kept).unwrap().modified().unwrap();
    assert!(sweep_at("rt-", root.path(), now).is_empty());
    let later = now + UNOWNED_GRACE + Duration::from_secs(60);
    assert_eq!(sweep_at("rt-", root.path(), later), vec![kept]);
}

/// An SSH master a killed parity run left still has its control socket
/// in the run's directory: kept while it runs.
#[cfg(unix)]
#[test]
fn a_dead_run_s_directory_a_process_still_names_stays() {
    let root = tempfile::tempdir().unwrap();
    let name = format!("rt-{}-dddddd", tag(dead_pid()));
    let dir = root.path().join(&name);
    dead_run_dir(&dir);
    let mut holder = std::process::Command::new("sh")
        // Block in the shell itself. Killing a shell waiting for sleep
        // otherwise leaves that child holding the test output open.
        .args(["-c", "read -r line", "sh"])
        .stdin(std::process::Stdio::piped())
        .arg(dir.join("control.sock"))
        .spawn()
        .unwrap();
    let kept = sweep("rt-", root.path());
    holder.kill().unwrap();
    holder.wait().unwrap();
    assert!(kept.is_empty());
    assert!(dir.exists());
    assert_eq!(sweep("rt-", root.path()), vec![dir.clone()]);
    assert!(!dir.exists());
}

#[test]
fn a_run_s_directory_names_its_process_and_goes_when_dropped() {
    let root = tempfile::tempdir().unwrap();
    let dead = format!("rt-{}-eeeeee", tag(dead_pid()));
    dead_run_dir(&root.path().join(&dead));
    let made = run_tempdir("rt-", root.path()).unwrap();
    let name = made
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with(&format!("rt-{}-", pid_tag(std::process::id()))),
        "{name}"
    );
    assert_eq!(names(root.path()), vec![name]);
    assert!(made.path().join(OWNER_LOCK).exists());
    drop(made);
    assert!(names(root.path()).is_empty());
}

/// A run in another PID namespace (a sandboxed agent's shell) has a pid
/// that is dead, or someone else's, here: its lock keeps its directory.
#[test]
fn a_live_run_s_directory_stays_whatever_pid_its_name_says() {
    let root = tempfile::tempdir().unwrap();
    // Windows cannot rename a directory that contains an open file.
    // Create the foreign name first, then hold the same lock as run_tempdir.
    let foreign = root.path().join(format!("rt-{}-zz", tag(dead_pid())));
    std::fs::create_dir(&foreign).unwrap();
    let lock = std::fs::File::create(foreign.join(OWNER_LOCK)).unwrap();
    lock.lock().unwrap();
    let later = std::fs::metadata(&foreign).unwrap().modified().unwrap()
        + UNOWNED_GRACE
        + Duration::from_secs(60);
    assert!(sweep_at("rt-", root.path(), later).is_empty());
    assert!(foreign.join(OWNER_LOCK).exists());
    // Its process gone (the lock with it), the next run removes it.
    drop(lock);
    assert_eq!(sweep_once_free("rt-", root.path()), vec![foreign.clone()]);
}

/// [`sweep`] once nothing holds a freed lock any more: a child another
/// test's thread spawns holds this process' descriptors (and so their
/// locks) until it runs its program.
fn sweep_once_free(prefix: &str, root: &Path) -> Vec<PathBuf> {
    for _ in 0..100 {
        let removed = sweep(prefix, root);
        if !removed.is_empty() {
            return removed;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Vec::new()
}

/// Two runs at once, each sweeping as it starts: neither removes the
/// other's directory, held by another process.
#[cfg(unix)]
#[test]
fn two_runs_at_once_keep_each_other_s_directories() {
    if let Some(root) = std::env::var_os("STALE_TEMP_TEST_CHILD_ROOT") {
        let made = run_tempdir("rt-", Path::new(&root)).unwrap();
        println!("{}", made.path().display());
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        return;
    }
    use std::io::{BufRead, Write};
    let root = tempfile::tempdir().unwrap();
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stale_temp::tests::two_runs_at_once_keep_each_other_s_directories",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("STALE_TEMP_TEST_CHILD_ROOT", root.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufReader::new(other.stdout.take().unwrap()).lines();
    let theirs = loop {
        // After libtest's own `test ... ` on the same line.
        let line = lines.next().unwrap().unwrap();
        if let Some(at) = line.find(root.path().to_str().unwrap()) {
            break PathBuf::from(&line[at..]);
        }
    };
    // Named as if from another namespace: a pid dead here.
    let foreign = root.path().join(format!("rt-{}-zz", tag(dead_pid())));
    std::fs::rename(&theirs, &foreign).unwrap();
    let ours = run_tempdir("rt-", root.path()).unwrap();
    let later = std::fs::metadata(&foreign).unwrap().modified().unwrap()
        + UNOWNED_GRACE
        + Duration::from_secs(60);
    assert!(sweep_at("rt-", root.path(), later).is_empty());
    assert!(foreign.exists() && ours.path().exists());
    writeln!(other.stdin.take().unwrap()).unwrap();
    assert!(other.wait().unwrap().success());
    // The other run gone, ours removes what it could not.
    assert_eq!(sweep_once_free("rt-", root.path()), vec![foreign]);
    drop(ours);
}

#[test]
fn the_owner_is_the_base_36_pid_before_the_first_dash() {
    assert_eq!(pid_tag(0), "0");
    assert_eq!(pid_tag(11368), "8rs");
    assert_eq!(pid_tag(4_194_304), "2hwcg");
    assert_eq!(owner("rgp-", "rgp-8rs-aB"), Some(11368));
    assert_eq!(owner("rgp-", "rgp-123-abc"), Some(36 * 36 + 2 * 36 + 3));
    // An older run's name: its random characters, no pid.
    assert_eq!(owner("rgp-", "rgp-aBc123"), None);
    assert_eq!(owner("rgp-", "rgp--abc"), None);
    assert_eq!(owner("rgp-", "rgp-1A-abc"), None);
    assert_eq!(owner("rgp-", "other-1-abc"), None);
}

#[test]
fn a_directory_left_by_its_drop_goes_when_the_thread_ends() {
    let kept = std::thread::spawn(|| {
        let dir = tempdir_until_thread_exit();
        let path = dir.path().to_path_buf();
        // As a TempDir whose removal failed (Windows, a file open).
        let _ = dir.keep();
        assert!(path.exists());
        path
    })
    .join()
    .unwrap();
    assert!(!kept.exists());
}
