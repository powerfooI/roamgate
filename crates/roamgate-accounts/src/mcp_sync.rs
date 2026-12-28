//! MCP server logins shared between the user's Claude Code and each Claude
//! account. Claude Code keeps them in `.credentials.json` (`mcpOAuth`),
//! beside the account's own sign-in, which never moves.
//!
//! Adapted from clauth (https://github.com/uwuclxdy/clauth, MIT licence,
//! Copyright (c) 2026 cloudy), src/mcp_sync.rs, simplified: every pass
//! reads each source's logins; a source that held a server's login on the
//! previous pass and lacks it now (its file read cleanly) signed out of
//! it, so that login (by fingerprint) is removed from every store and
//! never brought back while any source still holds it; otherwise each
//! server's freshest login (the latest `expiresAt`) reaches every store
//! that lacks it or holds an older one. The record keeps fingerprints,
//! never tokens.
//!
//! The user's own `.credentials.json` is only read: while clauth manages
//! it (its global account link), Roamgate never writes there.
//!
//! An MCP server's refresh token may be good for one use only: the
//! user's own servers (mcp-auth-proxy) rotate it on each refresh, the one
//! spent still taken for a minute, then refused (`invalid_grant`). So a
//! machine keeps one live copy of each login: [`crate::mcp_share`] runs a
//! pass every few seconds, well within that minute, and each store is
//! written under Claude Code's own locks on its directory
//! ([`crate::session_dir::StoreLocks`]), read again under them, never
//! with an older login over a newer one. On macOS the logins are in the
//! accounts' Keychain items ([`sync_mcp_items`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::files::{fingerprint, read_object, write_private};
use crate::keychain::{Item, Keychain, namespaced_service};
use crate::session_dir::StoreLocks;

const KEY: &str = "mcpOAuth";

/// One pass at a time in this process (the minute's upkeep and the quick
/// share both run one): the record is read and written whole.
static PASS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Puts in `into` each server's login of `from` it lacks or holds an
/// older one of (an earlier `expiresAt`); true when it changed.
pub(crate) fn take_newer(into: &mut Map<String, Value>, from: &Map<String, Value>) -> bool {
    let mut changed = false;
    for (server, login) in from {
        if into
            .get(server)
            .is_none_or(|kept| expires(kept) < expires(login))
        {
            into.insert(server.clone(), login.clone());
            changed = true;
        }
    }
    changed
}

/// The MCP logins of a credentials object (none: empty).
pub(crate) fn logins_in(credentials: &Map<String, Value>) -> Map<String, Value> {
    credentials
        .get(KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn login_fingerprint(login: &Value) -> String {
    let token = login
        .get("refreshToken")
        .or_else(|| login.get("accessToken"))
        .and_then(Value::as_str)
        .map_or_else(|| login.to_string(), str::to_owned);
    fingerprint(&token)
}

fn expires(login: &Value) -> i64 {
    login.get("expiresAt").and_then(Value::as_i64).unwrap_or(0)
}

/// The record of the previous pass: what each source held (server to
/// fingerprint) and the logins signed out of.
#[derive(Default)]
struct Record {
    held: BTreeMap<String, BTreeMap<String, String>>,
    tombstones: BTreeSet<String>,
}

impl Record {
    fn read(path: &Path) -> Self {
        let Some(object) = read_object(path) else {
            return Self::default();
        };
        let held = object
            .get("held")
            .and_then(Value::as_object)
            .map(|held| {
                held.iter()
                    .map(|(source, servers)| {
                        let servers = servers
                            .as_object()
                            .map(|servers| {
                                servers
                                    .iter()
                                    .filter_map(|(server, fp)| {
                                        Some((server.clone(), fp.as_str()?.to_owned()))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        (source.clone(), servers)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tombstones = object
            .get("tombstones")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|fp| fp.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Self { held, tombstones }
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let mut object = Map::new();
        object.insert("version".into(), json!(1));
        object.insert("held".into(), json!(self.held));
        object.insert("tombstones".into(), json!(self.tombstones));
        write_private(path, &object)
    }
}

/// A source's logins: None when its file is missing or holds no
/// `mcpOAuth` (nothing to learn a sign-out from).
fn logins_of(path: &Path) -> Result<Option<Map<String, Value>>, ()> {
    if !path.exists() {
        return Ok(None);
    }
    let Some(credentials) = read_object(path) else {
        return Err(());
    };
    Ok(credentials.get(KEY).and_then(Value::as_object).cloned())
}

/// One pass. `user` is read only; `stores` (the accounts' credentials
/// files) are read and written; `record` is this sync's own file.
/// Returns how many stores it wrote.
pub fn sync_mcp_logins(user: &Path, stores: &[PathBuf], record_path: &Path) -> io::Result<usize> {
    let _pass = PASS.lock().unwrap_or_else(|e| e.into_inner());
    let mut record = Record::read(record_path);
    let sources: Vec<(PathBuf, bool)> = std::iter::once((user.to_path_buf(), false))
        .chain(stores.iter().map(|store| (store.clone(), true)))
        .collect();
    let mut current: Vec<Option<Map<String, Value>>> = Vec::new();
    for (path, _) in &sources {
        // A file caught being written: the next pass.
        let Ok(logins) = logins_of(path) else {
            return Ok(0);
        };
        current.push(logins);
    }
    // Sign-outs since the previous pass.
    for ((path, _), logins) in sources.iter().zip(&current) {
        let (Some(logins), Some(held)) = (
            logins,
            record.held.get(&path.to_string_lossy().into_owned()),
        ) else {
            continue;
        };
        for (server, fp) in held {
            if !logins.contains_key(server) {
                record.tombstones.insert(fp.clone());
            }
        }
    }
    // Each server's freshest login nobody signed out of.
    let mut best: BTreeMap<String, Value> = BTreeMap::new();
    for logins in current.iter().flatten() {
        for (server, login) in logins {
            if record.tombstones.contains(&login_fingerprint(login)) {
                continue;
            }
            if best
                .get(server)
                .is_none_or(|kept| expires(login) > expires(kept))
            {
                best.insert(server.clone(), login.clone());
            }
        }
    }
    let mut written = 0;
    for ((path, writable), logins) in sources.iter().zip(current.iter_mut()) {
        if !*writable || path.parent().is_none_or(|dir| !dir.is_dir()) {
            continue;
        }
        let mut next = logins.clone().unwrap_or_default();
        next.retain(|_, login| !record.tombstones.contains(&login_fingerprint(login)));
        take_newer(&mut next, &Map::from_iter(best.clone()));
        if Some(&next) == logins.as_ref() || (logins.is_none() && next.is_empty()) {
            continue;
        }
        // Under Claude Code's locks on the store's directory, read again:
        // a login it refreshed meanwhile is kept, never written over.
        let Some(dir) = path.parent() else { continue };
        let Ok(_locks) = StoreLocks::acquire(dir) else {
            // Claude Code refreshing or saving there: the next pass.
            continue;
        };
        let mut credentials = match read_object(path) {
            Some(credentials) => credentials,
            None if !path.exists() && logins.is_none() => Map::new(),
            None => continue,
        };
        let now = logins_in(&credentials);
        if logins
            .as_ref()
            .is_some_and(|before| before.keys().any(|server| !now.contains_key(server)))
        {
            // A sign-out after the snapshot: preserve it and let the next
            // pass detect it using the old record, not restore it now.
            continue;
        }
        let mut next = now.clone();
        next.retain(|_, login| !record.tombstones.contains(&login_fingerprint(login)));
        take_newer(&mut next, &Map::from_iter(best.clone()));
        if next == now {
            *logins = Some(now);
            continue;
        }
        credentials.insert(KEY.into(), Value::Object(next.clone()));
        write_private(path, &credentials)?;
        *logins = Some(next);
        written += 1;
    }
    // What each source holds now; a tombstone ends once nobody holds it.
    let mut held_now = BTreeSet::new();
    record.held.clear();
    for ((path, _), logins) in sources.iter().zip(&current) {
        let Some(logins) = logins else { continue };
        let servers: BTreeMap<String, String> = logins
            .iter()
            .map(|(server, login)| (server.clone(), login_fingerprint(login)))
            .collect();
        held_now.extend(servers.values().cloned());
        record
            .held
            .insert(path.to_string_lossy().into_owned(), servers);
    }
    record.tombstones.retain(|fp| held_now.contains(fp));
    record.write(record_path)?;
    Ok(written)
}

/// Share MCP logins across the accounts and their session Keychain items.
/// The caller lists sessions before accounts, following reconcile's lock
/// order. Take the locks before the snapshot: neither a refresh nor an
/// explicit sign-out can be overwritten by a stale snapshot. If a store is
/// busy, release the group and retry on the next pass.
/// The record holds only fingerprints; known signed-out logins are not
/// copied back from another item.
pub fn sync_mcp_items(
    keychain: &Keychain,
    dirs: &[PathBuf],
    quarantine: &Path,
    record_path: &Path,
    now_ms: i64,
) -> io::Result<usize> {
    let _pass = PASS.lock().unwrap_or_else(|e| e.into_inner());
    let mut locks = Vec::new();
    let mut seen = BTreeSet::new();
    let mut sources = Vec::new();
    for dir in dirs {
        let real = std::fs::canonicalize(dir)?;
        if !seen.insert(real.clone()) {
            continue;
        }
        match StoreLocks::try_acquire(&real) {
            Ok(lock) => locks.push(lock),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(0),
            Err(error) => return Err(error),
        }
        sources.push(namespaced_service(&real));
    }
    let mut current = BTreeMap::new();
    for service in sources {
        match keychain.read(&service).map_err(io::Error::other)? {
            Item::Object(object) => {
                current.insert(service, logins_in(&object));
            }
            // An absent item is not an explicit per-server sign-out.
            Item::Absent => {}
            // A broken read is not evidence of a sign-out or safe to write.
            Item::Garbled(_) => return Ok(0),
        }
    }
    let mut record = Record::read(record_path);
    let mut signed_out = BTreeSet::new();
    for (service, logins) in &current {
        if let Some(held) = record.held.get(service) {
            for (server, fp) in held {
                if !logins.contains_key(server) {
                    signed_out.insert(server.clone());
                    record.tombstones.insert(fp.clone());
                }
            }
        }
    }
    // Revoke previous fingerprints as well as the versions visible now.
    for held in record.held.values() {
        for (server, fp) in held {
            if signed_out.contains(server) {
                record.tombstones.insert(fp.clone());
            }
        }
    }
    // Any still-held version of a signed-out server's login is stale,
    // including a token another store refreshed since the previous pass.
    for logins in current.values() {
        for (server, login) in logins {
            if signed_out.contains(server) {
                record.tombstones.insert(login_fingerprint(login));
            }
        }
    }
    // Persist revocation intent before making changes. If a write or the
    // process fails partway through, the next pass cannot restore a login
    // from an item we did not get to update.
    if !signed_out.is_empty() {
        record.write(record_path)?;
    }
    let mut best = Map::new();
    for logins in current.values() {
        let eligible = logins
            .iter()
            .filter(|(_, login)| !record.tombstones.contains(&login_fingerprint(login)))
            .map(|(server, login)| (server.clone(), login.clone()))
            .collect();
        take_newer(&mut best, &eligible);
    }
    let mut written = 0;
    for (service, logins) in &mut current {
        let mut next = logins.clone();
        next.retain(|_, login| !record.tombstones.contains(&login_fingerprint(login)));
        take_newer(&mut next, &best);
        if next != *logins {
            let mut keys = Map::new();
            keys.insert(KEY.into(), Value::Object(next.clone()));
            keychain
                .put(service, &keys, quarantine, now_ms)
                .map_err(io::Error::other)?;
            *logins = next;
            written += 1;
        }
    }
    let held = current
        .into_iter()
        .map(|(service, logins)| {
            (
                service,
                logins
                    .into_iter()
                    .map(|(server, login)| (server, login_fingerprint(&login)))
                    .collect(),
            )
        })
        .collect();
    if record.held != held || !signed_out.is_empty() {
        record.held = held;
        record.write(record_path)?;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, logins: Value) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            json!({"claudeAiOauth": {"refreshToken": "own"}, "mcpOAuth": logins}).to_string(),
        )
        .unwrap();
    }

    fn logins(path: &Path) -> Value {
        read_object(path).unwrap()[KEY].clone()
    }

    #[test]
    fn logins_reach_every_account_and_sign_outs_spread() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user/.credentials.json");
        let work = temp.path().join("work/.credentials.json");
        let perso = temp.path().join("perso/.credentials.json");
        let record = temp.path().join("record.json");
        write(
            &user,
            json!({"gh": {"refreshToken": "g1", "expiresAt": 10}}),
        );
        write(
            &work,
            json!({"gh": {"refreshToken": "g0", "expiresAt": 5}, "lin": {"refreshToken": "l1", "expiresAt": 1}}),
        );
        std::fs::create_dir_all(perso.parent().unwrap()).unwrap();
        let stores = [work.clone(), perso.clone()];

        assert_eq!(sync_mcp_logins(&user, &stores, &record).unwrap(), 2);
        assert_eq!(logins(&work)["gh"]["refreshToken"], "g1");
        assert_eq!(logins(&perso)["lin"]["refreshToken"], "l1");
        // The account's own sign-in is never touched; the user's file never
        // written.
        assert_eq!(
            read_object(&work).unwrap()["claudeAiOauth"]["refreshToken"],
            "own"
        );
        assert!(logins(&user).get("lin").is_none());
        assert_eq!(sync_mcp_logins(&user, &stores, &record).unwrap(), 0);

        // perso signs out of lin: it leaves work too, and does not come back.
        let mut credentials = read_object(&perso).unwrap();
        credentials[KEY].as_object_mut().unwrap().remove("lin");
        write_private(&perso, &credentials).unwrap();
        assert_eq!(sync_mcp_logins(&user, &stores, &record).unwrap(), 1);
        assert!(logins(&work).get("lin").is_none());
        assert_eq!(sync_mcp_logins(&user, &stores, &record).unwrap(), 0);

        // A new login to lin is shared again.
        let mut credentials = read_object(&work).unwrap();
        credentials[KEY]["lin"] = json!({"refreshToken": "l2", "expiresAt": 2});
        write_private(&work, &credentials).unwrap();
        sync_mcp_logins(&user, &stores, &record).unwrap();
        assert_eq!(logins(&perso)["lin"]["refreshToken"], "l2");
    }

    #[test]
    fn a_file_being_written_stops_the_pass() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.json");
        let work = temp.path().join("work.json");
        std::fs::write(&user, "{").unwrap();
        write(&work, json!({}));
        assert_eq!(
            sync_mcp_logins(&user, &[work], &temp.path().join("r.json")).unwrap(),
            0
        );
    }
}
