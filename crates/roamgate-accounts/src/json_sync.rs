//! Claude Code's `.claude.json` kept in step between the user's own and
//! each Claude account's: the newest write wins for every shared key, and
//! each file keeps its own account's keys ([`CLAUDE_JSON_OWN`]).
//!
//! Adapted from clauth (https://github.com/uwuclxdy/clauth, MIT licence,
//! Copyright (c) 2026 cloudy), src/claude_json.rs and src/jsonsync.rs:
//! "newest Claude Code write wins" at file granularity, the source's
//! shared fields overlaid on every other file with that file's own
//! per-account fields kept, written only on change, and a file caught
//! mid-write (not JSON) skipped until the next pass.
//!
//! clauth's guard against a stray Claude Code's first-start file comes
//! with it: a copy lacking more than [`MAX_SHARED_DELETIONS`] of another
//! member's shared keys, or the onboarding another has completed, is
//! never the source ([`refused_source`]), since merging one would delete
//! the operator's own keys. Where clauth then stops the pass, the newest
//! member that is not refused is the source, so the stray copy is given
//! the shared keys back. And a pass never deletes a shared key: a key the
//! source lacks stays in each member that has it.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::{Map, Value};

use crate::files::{read_object, write_private};
use crate::prepare::CLAUDE_JSON_OWN;

/// A source may lack at most this many of another member's shared keys
/// (clauth's `MAX_SHARED_DELETIONS`). One lacking more is almost never a
/// preference deletion but a copy that was never seeded: a Claude Code's
/// first start in an account directory.
const MAX_SHARED_DELETIONS: usize = 3;

/// Keys whose loss is destructive on its own, whatever the count (clauth's
/// protected keys): a source that lacks one another member holds, or
/// holds it false where another has it true, is refused. Without
/// `hasCompletedOnboarding` every Claude Code starts on the first-run
/// theme picker.
const PROTECTED_KEYS: &[&str] = &["hasCompletedOnboarding", "projects"];

fn is_own(key: &str) -> bool {
    CLAUDE_JSON_OWN.contains(&key)
}

/// Whether `candidate` must not be the source of a pass with `other` in
/// it: it lacks more than [`MAX_SHARED_DELETIONS`] of `other`'s shared
/// keys, or a [`PROTECTED_KEYS`] one `other` holds (or holds `true` where
/// `candidate` does not).
pub(crate) fn refused_source(candidate: &Map<String, Value>, other: &Map<String, Value>) -> bool {
    let dropped = other
        .keys()
        .filter(|key| !is_own(key) && !candidate.contains_key(key.as_str()))
        .count();
    if dropped > MAX_SHARED_DELETIONS {
        return true;
    }
    PROTECTED_KEYS.iter().any(|key| match other.get(*key) {
        None => false,
        Some(Value::Bool(true)) => candidate.get(*key) != Some(&Value::Bool(true)),
        Some(_) => !candidate.contains_key(*key),
    })
}

/// `member` with the shared keys of `source` (in the source's order), the
/// shared keys the source lacks kept (never deleted), and its own
/// account's keys kept.
fn overlay(source: &Map<String, Value>, member: &Map<String, Value>) -> Map<String, Value> {
    let mut next = Map::new();
    for (key, value) in source {
        if !is_own(key) {
            next.insert(key.clone(), value.clone());
        }
    }
    for (key, value) in member {
        if is_own(key) || !next.contains_key(key) {
            next.insert(key.clone(), value.clone());
        }
    }
    next
}

fn same(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    let sorted = |map: &Map<String, Value>| {
        map.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    sorted(a) == sorted(b)
}

/// One pass over `members` (the user's `.claude.json` first, then the
/// accounts'): the most recently modified one that is not refused
/// ([`refused_source`] against any other member) is the source of the
/// shared keys. Members that are missing are left out; a member that does
/// not parse stops the pass (it is being written), and so does a pass
/// where every member is refused. Returns how many files it wrote.
pub fn sync_claude_json(members: &[PathBuf]) -> io::Result<usize> {
    let mut read: Vec<(PathBuf, Map<String, Value>, SystemTime)> = Vec::new();
    for path in members {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        let Some(object) = read_object(path) else {
            return Ok(0);
        };
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        read.push((path.clone(), object, modified));
    }
    if read.len() < 2 {
        return Ok(0);
    }
    let refused = |index: usize| {
        read.iter()
            .enumerate()
            .any(|(other, (_, object, _))| other != index && refused_source(&read[index].1, object))
    };
    let Some(newest) = read
        .iter()
        .enumerate()
        .filter(|(index, _)| !refused(*index))
        .max_by_key(|(index, (_, _, modified))| (*modified, std::cmp::Reverse(*index)))
        .map(|(index, _)| index)
    else {
        return Ok(0);
    };
    let source = read[newest].1.clone();
    let mut written = 0;
    for (index, (path, member, _)) in read.iter().enumerate() {
        if index == newest {
            continue;
        }
        let next = overlay(&source, member);
        if same(&next, member) {
            continue;
        }
        write_private(path, &next)?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &std::path::Path, value: Value) {
        std::fs::write(path, value.to_string()).unwrap();
    }

    fn read(path: &std::path::Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn age(path: &std::path::Path, seconds: u64) {
        let at = SystemTime::now() - std::time::Duration::from_secs(seconds);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    #[test]
    fn the_newest_write_wins_and_each_keeps_its_account() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.json");
        let work = temp.path().join("work.json");
        write(
            &user,
            json!({"oauthAccount": {"e": "me"}, "projects": {"/a": {}}, "tips": 1}),
        );
        write(
            &work,
            json!({"oauthAccount": {"e": "work"}, "projects": {"/a": {}, "/b": {"trusted": true}}}),
        );
        age(&user, 60);
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 1);
        let user_now = read(&user);
        assert_eq!(user_now["oauthAccount"]["e"], "me");
        assert_eq!(user_now["projects"]["/b"]["trusted"], true);
        // A shared key the source lacks is never deleted.
        assert_eq!(user_now["tips"], 1);
        assert_eq!(read(&work)["oauthAccount"]["e"], "work");
        // The user's, now the newest, gives work the key it lacked; then
        // nothing is left to do.
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 1);
        assert_eq!(read(&work)["tips"], 1);
        assert_eq!(read(&work)["oauthAccount"]["e"], "work");
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 0);
    }

    #[test]
    fn a_file_being_written_stops_the_pass() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.json");
        let work = temp.path().join("work.json");
        write(&user, json!({"a": 1}));
        std::fs::write(&work, "{\"a\": ").unwrap();
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 0);
        assert_eq!(read(&user), json!({"a": 1}));
        // A missing member is left out.
        let gone = temp.path().join("gone.json");
        assert_eq!(sync_claude_json(&[user, gone]).unwrap(), 0);
    }

    /// A `.claude.json` as Claude Code leaves it after months of use.
    fn seasoned(account: &str) -> Value {
        let projects: Map<String, Value> = (0..56)
            .map(|n| (format!("/p/{n}"), json!({"hasTrustDialogAccepted": true})))
            .collect();
        json!({
            "oauthAccount": {"emailAddress": account},
            "numStartups": 900,
            "installMethod": "native",
            "autoUpdates": false,
            "theme": "dark",
            "hasCompletedOnboarding": true,
            "lastOnboardingVersion": "2.1.300",
            "userID": "u",
            "firstStartTime": "2025-01-01T00:00:00.000Z",
            "projects": projects,
            "mcpServers": {"roamgate": {"type": "http", "url": "http://x"}},
            "tipsHistory": {"a": 1},
            "editorMode": "vim",
        })
    }

    /// What a Claude Code's first start writes in an empty config dir.
    fn first_start() -> Value {
        json!({
            "numStartups": 1,
            "installMethod": "native",
            "autoUpdates": false,
            "userID": "u2",
            "firstStartTime": "2026-12-01T21:49:38.000Z",
            "projects": {"/p/0": {"hasTrustDialogAccepted": false}},
            "oauthAccount": {"emailAddress": "work"},
        })
    }

    fn shared_of(value: &Value) -> Value {
        let mut map = value.as_object().unwrap().clone();
        map.retain(|key, _| !is_own(key));
        Value::Object(map)
    }

    /// Dec 1: a Claude Code started in an account directory with no seeded
    /// config wrote a first-start file, the newest member. It must never
    /// be the source: the user's and the other account's keep everything,
    /// and the first-start copy is given the shared keys back.
    #[test]
    fn a_first_start_file_is_never_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let accounts = home.join(".config/roamgate/accounts/claude");
        std::fs::create_dir_all(accounts.join("perso")).unwrap();
        std::fs::create_dir_all(accounts.join("work")).unwrap();
        let user = home.join(".claude.json");
        let perso = accounts.join("perso/.claude.json");
        let work = accounts.join("work/.claude.json");
        write(&user, seasoned("me"));
        write(&perso, seasoned("perso"));
        write(&work, first_start());
        age(&user, 120);
        age(&perso, 60);
        let members = [user.clone(), perso.clone(), work.clone()];
        assert_eq!(sync_claude_json(&members).unwrap(), 1);
        assert_eq!(read(&user), seasoned("me"));
        assert_eq!(read(&perso), seasoned("perso"));
        let healed = read(&work);
        assert_eq!(shared_of(&healed), shared_of(&seasoned("me")));
        assert_eq!(healed["oauthAccount"]["emailAddress"], "work");
        assert_eq!(healed["projects"].as_object().unwrap().len(), 56);
        assert_eq!(healed["hasCompletedOnboarding"], true);
        // Settled: a later pass, the healed copy now newest, writes nothing.
        assert_eq!(sync_claude_json(&members).unwrap(), 0);
        assert_eq!(read(&user), seasoned("me"));
    }

    /// A copy that only lost the onboarding is refused too, whatever else
    /// it holds.
    #[test]
    fn a_copy_without_the_onboarding_is_never_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.json");
        let work = temp.path().join("work.json");
        write(&user, seasoned("me"));
        let mut fresh = seasoned("work");
        fresh
            .as_object_mut()
            .unwrap()
            .remove("hasCompletedOnboarding");
        fresh["theme"] = json!("light");
        write(&work, fresh);
        age(&user, 60);
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 1);
        assert_eq!(read(&user), seasoned("me"));
        assert_eq!(read(&work)["hasCompletedOnboarding"], true);
        assert_eq!(read(&work)["theme"], "dark");
    }

    /// Two members that each lack the other's keys: no source, no write.
    #[test]
    fn a_pass_with_every_member_refused_writes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.json");
        let work = temp.path().join("work.json");
        let mine = json!({"a": 1, "b": 2, "c": 3, "d": 4});
        let theirs = json!({"e": 1, "f": 2, "g": 3, "h": 4});
        write(&user, mine.clone());
        write(&work, theirs.clone());
        assert_eq!(sync_claude_json(&[user.clone(), work.clone()]).unwrap(), 0);
        assert_eq!(read(&user), mine);
        assert_eq!(read(&work), theirs);
    }
}
