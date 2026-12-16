use super::*;

#[test]
fn trust_requires_an_absolute_drive_path() {
    assert!(is_windows_absolute(r"C:\work"));
    assert!(is_windows_absolute(r"\\?\C:\work"));
    assert!(!is_windows_absolute(r"C:work"));
    assert!(!is_windows_absolute(r"\\?\C:work"));
}

const CLAUDE: &str = r#"{
  "numStartups": 12,
  "hasCompletedOnboarding": true,
  "projects": {
    "/w/a": {
      "allowedTools": [],
      "hasTrustDialogAccepted": true,
      "lastCost": 1.5
    },
    "/w/b": {
      "hasTrustDialogAccepted": false
    }
  },
  "oauthAccount": {
    "emailAddress": "me@example.com"
  }
}"#;

const CODEX: &str = r#"# My Codex settings
model = "gpt-5.5" # the model

[projects."/w/a"]
trust_level = "trusted"

# kept as is
[projects."/w/b"]
trust_level = "untrusted"

[tui]
notifications = true
"#;

#[test]
fn claude_round_trip_keeps_every_other_key() {
    assert_eq!(trusted(Agent::Claude, CLAUDE).unwrap(), vec!["/w/a"]);
    let repo = Repo::default();
    assert!(trusts(Agent::Claude, Some(CLAUDE), "/w/a/sub", &repo).unwrap());
    assert!(!trusts(Agent::Claude, Some(CLAUDE), "/w/b", &repo).unwrap());
    assert_eq!(trust(Agent::Claude, Some(CLAUDE), "/w/a").unwrap(), None);
    let next = trust(Agent::Claude, Some(CLAUDE), "/w/c/")
        .unwrap()
        .unwrap();
    let parsed: Value = serde_json::from_str(&next).unwrap();
    assert_eq!(parsed["projects"]["/w/c"]["hasTrustDialogAccepted"], true);
    assert_eq!(parsed["projects"]["/w/a"]["lastCost"], 1.5);
    assert_eq!(parsed["oauthAccount"]["emailAddress"], "me@example.com");
    assert_eq!(parsed["numStartups"], 12);
    // The order of keys stays, the new project last.
    let keys: Vec<&String> = parsed["projects"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["/w/a", "/w/b", "/w/c"]);
    // An existing entry keeps its keys.
    let b = trust(Agent::Claude, Some(CLAUDE), "/w/b").unwrap().unwrap();
    let parsed: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(parsed["projects"]["/w/b"]["hasTrustDialogAccepted"], true);
    // Two-space layout, the rest of the text unchanged.
    let back = untrust(Agent::Claude, Some(&b), "/w/b").unwrap().unwrap();
    assert_eq!(back, CLAUDE);
}

#[test]
fn claude_json_is_never_created_nor_written_when_unreadable() {
    assert_eq!(trust(Agent::Claude, None, "/w/a").unwrap(), None);
    assert!(trust(Agent::Claude, Some("{\"projects\":"), "/w/a").is_err());
    assert!(trusted(Agent::Claude, "[]").is_err());
}

#[test]
fn codex_keeps_comments_and_layout() {
    assert_eq!(trusted(Agent::Codex, CODEX).unwrap(), vec!["/w/a"]);
    let next = trust(Agent::Codex, Some(CODEX), "/w/c").unwrap().unwrap();
    // The new project goes after the others, everything else as it was.
    assert_eq!(
        next,
        CODEX.replace(
            "\n[tui]",
            "\n[projects.\"/w/c\"]\ntrust_level = \"trusted\"\n\n[tui]"
        ),
        "{next}"
    );
    // An untrusted entry becomes trusted in place.
    let b = trust(Agent::Codex, Some(CODEX), "/w/b").unwrap().unwrap();
    assert_eq!(
        b,
        CODEX.replace("trust_level = \"untrusted\"", "trust_level = \"trusted\"")
    );
    assert_eq!(trust(Agent::Codex, Some(CODEX), "/w/a").unwrap(), None);
    // Forgotten: the key goes, the table and its comments stay.
    let back = untrust(Agent::Codex, Some(CODEX), "/w/a").unwrap().unwrap();
    assert_eq!(
        back,
        CODEX.replace("\"/w/a\"]\ntrust_level = \"trusted\"\n", "\"/w/a\"]\n")
    );
    assert_eq!(trusted(Agent::Codex, &back).unwrap(), Vec::<String>::new());
}

#[test]
fn codex_trusts_a_repository_root_and_a_worktree_main() {
    let repo = Repo {
        root: Some("/w/a".into()),
        main: None,
    };
    assert!(trusts(Agent::Codex, Some(CODEX), "/w/a/src", &repo).unwrap());
    let worktree = Repo {
        root: Some("/t/wt".into()),
        main: Some("/w/a".into()),
    };
    assert!(trusts(Agent::Codex, Some(CODEX), "/t/wt", &worktree).unwrap());
    assert!(!trusts(Agent::Codex, Some(CODEX), "/w/a/src", &Repo::default()).unwrap());
}

#[test]
fn codex_store_made_when_missing() {
    let made = trust(Agent::Codex, None, "/w/a").unwrap().unwrap();
    assert_eq!(made, "[projects.\"/w/a\"]\ntrust_level = \"trusted\"\n");
    assert_eq!(trusted(Agent::Codex, &made).unwrap(), vec!["/w/a"]);
}

#[test]
fn agy_appends_to_its_list() {
    let settings = "{\n  \"colorScheme\": \"dark\",\n  \"mode\": \"auto\",\n  \"trustedWorkspaces\": [\n    \"/w/a\"\n  ]\n}";
    assert_eq!(trusted(Agent::Agy, settings).unwrap(), vec!["/w/a"]);
    let next = trust(Agent::Agy, Some(settings), "/w/b").unwrap().unwrap();
    assert_eq!(
        next,
        "{\n  \"colorScheme\": \"dark\",\n  \"mode\": \"auto\",\n  \"trustedWorkspaces\": [\n    \"/w/a\",\n    \"/w/b\"\n  ]\n}"
    );
    assert_eq!(trust(Agent::Agy, Some(&next), "/w/b").unwrap(), None);
    assert_eq!(
        untrust(Agent::Agy, Some(&next), "/w/b").unwrap().unwrap(),
        settings
    );
    let made = trust(Agent::Agy, None, "/w/c").unwrap().unwrap();
    assert_eq!(
        made,
        "{\n  \"trustedWorkspaces\": [\n    \"/w/c\"\n  ]\n}\n"
    );
    // AGY trusts the folder itself only.
    assert!(!trusts(Agent::Agy, Some(settings), "/w/a/sub", &Repo::default()).unwrap());
}

#[test]
fn pi_nearest_entry_decides_and_its_layout_is_kept() {
    let store = "{\n  \"/w\": true,\n  \"/w/no\": false\n}\n";
    let repo = Repo::default();
    assert!(trusts(Agent::Pi, Some(store), "/w/x", &repo).unwrap());
    assert!(!trusts(Agent::Pi, Some(store), "/w/no/x", &repo).unwrap());
    let next = trust(Agent::Pi, Some(store), "/w/no/x").unwrap().unwrap();
    assert_eq!(
        next,
        "{\n  \"/w\": true,\n  \"/w/no\": false,\n  \"/w/no/x\": true\n}\n"
    );
    assert_eq!(
        untrust(Agent::Pi, Some(&next), "/w/no/x").unwrap().unwrap(),
        store
    );
    assert!(trusted(Agent::Pi, "{\"/w\": 1}").is_err());
}
