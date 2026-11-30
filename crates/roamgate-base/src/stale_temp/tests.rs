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
    std::fs::create_dir_all(root.path().join(&dead).join("inside")).unwrap();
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
    let old = filetime::FileTime::from_system_time(now - UNOWNED_GRACE - Duration::from_secs(60));
    filetime::set_file_mtime(root.path().join("rt-old"), old).unwrap();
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
    std::fs::create_dir(&dir).unwrap();
    let mut holder = std::process::Command::new("sh")
        .args(["-c", "sleep 30; :", "sh"])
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
    std::fs::create_dir(root.path().join(&dead)).unwrap();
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
    drop(made);
    assert!(names(root.path()).is_empty());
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
