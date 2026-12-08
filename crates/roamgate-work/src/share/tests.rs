use std::path::Path;

use super::*;

fn share() -> ProjectShare {
    ProjectShare::new("gst2")
}

#[test]
fn a_page_is_named_after_its_project() {
    assert_eq!(page_name_of("gst2"), "gst2-board");
    assert_eq!(
        page_name_of("Server maintenance!"),
        "server-maintenance-board"
    );
    assert_eq!(page_name_of("///"), "board");
}

#[test]
fn the_first_publish_sets_access_and_expiry_later_ones_only_what_changed() {
    let folder = Path::new("/data/work/share/gst2");
    let mut share = share();
    assert_eq!(
        publish_args(folder, &share),
        [
            "publish",
            "/data/work/share/gst2",
            "--name",
            "gst2-board",
            "--no-comments",
            "--password-new",
            "--expires",
            "90d"
        ]
    );
    share.applied = Some(ShareApplied {
        access: ShareAccess::Passphrase,
        password: None,
        expires: "90d".into(),
    });
    // Again: the same link, access and passphrase.
    assert_eq!(
        publish_args(folder, &share),
        [
            "publish",
            "/data/work/share/gst2",
            "--name",
            "gst2-board",
            "--no-comments"
        ]
    );
    share.access = ShareAccess::Password;
    share.password = Some("collab".into());
    share.expires = "2027-03-01".into();
    assert_eq!(
        publish_args(folder, &share)[5..],
        ["--password", "collab", "--expires", "2027-03-01"]
    );
}

#[test]
fn a_publish_answers_its_link_and_the_passphrase_made_now() {
    let output = "Published https://share.thibaultsaunier.com/gst2-board/\n  name: gst2-board  access: password (page:gst2-board)  expires: 2027-03-08  comments: off  state: live\n  12 files, 80 KiB\n\n  passphrase (page:gst2-board): apple banana cherry date\n  Shown once: keep it in Bitwarden.\n";
    let (url, passphrase) = parse_publish_output(output);
    assert_eq!(
        url.as_deref(),
        Some("https://share.thibaultsaunier.com/gst2-board/")
    );
    assert_eq!(passphrase.as_deref(), Some("apple banana cherry date"));
    let shown = without_passphrase(output);
    assert!(!shown.contains("apple"));
    assert!(shown.contains("passphrase (page:gst2-board): (shown once, answered apart)"));
    assert_eq!(parse_publish_output("Updated https://x/y/\n").1, None);
}

#[test]
fn a_board_s_folder_is_replaced_whole() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("share").join("gst2");
    let mut files = BTreeMap::new();
    files.insert("index.html".to_owned(), "one".to_owned());
    files.insert("items/a.html".to_owned(), "a".to_owned());
    write_folder(&folder, &files).unwrap();
    files.remove("items/a.html");
    files.insert("index.html".to_owned(), "two".to_owned());
    write_folder(&folder, &files).unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("index.html")).unwrap(),
        "two"
    );
    assert!(!folder.join("items/a.html").exists());
    let names: Vec<String> = std::fs::read_dir(dir.path().join("share"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["gst2"]);
}
