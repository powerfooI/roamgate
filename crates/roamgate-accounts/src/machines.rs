//! The home's side of the accounts on other machines (see
//! [`crate::machine`] for theirs): which accounts each connection's machine
//! holds, what the home gave it last, and the newer sign-ins it sends back.
//!
//! `<data>/accounts/machines.json`, by connection: each account's
//! directory there, the fingerprint of the sign-in the machine holds as
//! far as the home knows, whether an agent runs on it there, and when it
//! was last heard of. Fingerprints only, never a token.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::clauth::{freshness, refresh_token};
use crate::files::{DirLock, clear_quarantine, read_object, write_private};
use crate::machine::{AccountPush, OwnPush, Reply, Request, login_part};
use crate::{AccountAgent, accounts_root, fingerprint};

/// How long an account a machine said runs an agent counts as in use
/// there without news.
pub const IN_USE_FRESH_MS: i64 = 10 * 60 * 1000;

/// An account the home keeps on a machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub agent: AccountAgent,
    pub id: String,
    /// Its directory on the home.
    pub dir: PathBuf,
}

/// `<data>/accounts/machines.json`.
pub fn record_path(data_root: &Path) -> PathBuf {
    accounts_root(data_root).join("machines.json")
}

fn key(agent: AccountAgent, id: &str) -> String {
    format!("{}/{id}", agent.id())
}

fn read_record(data_root: &Path) -> Map<String, Value> {
    read_object(&record_path(data_root)).unwrap_or_default()
}

fn write_record(data_root: &Path, record: &Map<String, Value>) -> std::io::Result<()> {
    roamgate_base::private::create_private_dir(&accounts_root(data_root))?;
    write_private(&record_path(data_root), record)
}

/// The accounts the home keeps on a connection's machine: `(agent, id)`.
pub fn kept_on(data_root: &Path, connection: &str) -> Vec<(AccountAgent, String)> {
    read_record(data_root)
        .get(connection)
        .and_then(|entry| entry.get("accounts"))
        .and_then(Value::as_object)
        .map(|accounts| {
            accounts
                .keys()
                .filter_map(|key| {
                    let (agent, id) = key.split_once('/')?;
                    Some((AccountAgent::from_id(agent)?, id.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An account's directory on a connection's machine, once it was given
/// there.
pub fn dir_on(data_root: &Path, connection: &str, agent: AccountAgent, id: &str) -> Option<String> {
    read_record(data_root)
        .get(connection)?
        .get("accounts")?
        .get(key(agent, id))?
        .get("dir")?
        .as_str()
        .map(str::to_owned)
}

/// Whether an agent runs on the account on another machine, as that
/// machine last said (within [`IN_USE_FRESH_MS`]): a Codex there keeps its
/// sign-in in memory, so the home does not rotate it.
pub fn in_use_elsewhere(data_root: &Path, agent: AccountAgent, id: &str, now_ms: i64) -> bool {
    read_record(data_root).values().any(|entry| {
        entry
            .get("accounts")
            .and_then(|accounts| accounts.get(key(agent, id)))
            .is_some_and(|account| {
                account.get("in_use") == Some(&Value::Bool(true))
                    && account
                        .get("at")
                        .and_then(Value::as_i64)
                        .is_some_and(|at| now_ms - at < IN_USE_FRESH_MS)
            })
    })
}

/// Forgets a connection's accounts but those listed (profiles removed).
pub fn forget_others(data_root: &Path, keep: &[(AccountAgent, String)]) {
    let mut record = read_record(data_root);
    let wanted: Vec<String> = keep.iter().map(|(agent, id)| key(*agent, id)).collect();
    let mut changed = false;
    for entry in record.values_mut() {
        if let Some(accounts) = entry.get_mut("accounts").and_then(Value::as_object_mut) {
            let before = accounts.len();
            accounts.retain(|key, _| wanted.contains(key));
            changed |= accounts.len() != before;
        }
    }
    if changed {
        let _ = write_record(data_root, &record);
    }
}

fn sign_in_file(agent: AccountAgent, dir: &Path) -> PathBuf {
    dir.join(match agent {
        AccountAgent::Codex => "auth.json",
        _ => ".credentials.json",
    })
}

/// The state of the sign-in the home gives a machine of an account: the
/// one in its sign-in file, what [`request`] sends, also on macOS (where
/// [`crate::auth_state`] cannot tell, the Keychain holding the home's own).
pub fn given_auth_state(agent: AccountAgent, dir: &Path) -> crate::AuthState {
    match agent {
        AccountAgent::Claude if crate::clauth::broken_profile(dir).is_some() => {
            crate::AuthState::NeedsRelogin
        }
        AccountAgent::Claude => crate::claude_auth::auth_state(dir),
        _ => crate::auth_state(agent, dir),
    }
}

/// What the home asks a connection's machine: each account's fingerprint
/// and freshness here, its sign-in when the machine may lack it (`force`:
/// always), and the account each agent's own sign-in follows. An account
/// not signed in here is left out.
pub fn request(
    data_root: &Path,
    connection: &str,
    accounts: &[Account],
    own: &[(AccountAgent, Option<String>)],
    force: bool,
) -> Request {
    let record = read_record(data_root);
    let held = |agent: AccountAgent, id: &str| {
        record
            .get(connection)
            .and_then(|entry| entry.get("accounts"))
            .and_then(|accounts| accounts.get(key(agent, id)))
            .and_then(|account| account.get("fingerprint"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let mut pushes = Vec::new();
    for account in accounts {
        if account.agent == AccountAgent::Agy {
            continue;
        }
        let Some(login) = read_object(&sign_in_file(account.agent, &account.dir))
            .and_then(|file| login_part(account.agent, &file))
        else {
            continue;
        };
        let token = refresh_token(account.agent, &login).map(|token| fingerprint(&token));
        let identity = (account.agent == AccountAgent::Claude)
            .then(|| read_object(&account.dir.join(".claude.json")))
            .flatten()
            .and_then(|config| config.get("oauthAccount").cloned())
            .filter(Value::is_object);
        let send = force || held(account.agent, &account.id) != token;
        pushes.push(AccountPush {
            agent: account.agent.id().to_owned(),
            id: account.id.clone(),
            freshness: freshness(account.agent, &login),
            fingerprint: token,
            login: send.then_some(login),
            identity,
        });
    }
    Request {
        now_ms: None,
        accounts: pushes,
        own: own
            .iter()
            .map(|(agent, id)| OwnPush {
                agent: agent.id().to_owned(),
                id: id.clone(),
            })
            .collect(),
        swaps: Vec::new(),
    }
}

/// What a machine's reply did on the home.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// For the log.
    pub said: Vec<String>,
    /// The accounts whose newer sign-in the home took: `agent/id`.
    pub adopted: Vec<String>,
    /// The machine holds an older sign-in the home did not send: ask again
    /// with every sign-in.
    pub stale: bool,
    /// Each account's directory there, by `agent/id`.
    pub dirs: BTreeMap<String, String>,
    /// The accounts the machine could not take, by `agent/id`: why.
    pub errors: BTreeMap<String, String>,
}

/// Takes a newer sign-in a machine sent into the home's account, under its
/// refresh lock, when it is still another and fresher one there.
fn adopt(agent: AccountAgent, dir: &Path, login: &Map<String, Value>) -> Result<bool, String> {
    if crate::clauth::managed_by_clauth(dir).is_some() {
        return Err("clauth manages its sign-in here".into());
    }
    let lock = match agent {
        AccountAgent::Codex => "codex-refresh.lock",
        _ => "claude-refresh.lock",
    };
    let Ok(Some(_lock)) = DirLock::try_take(dir, lock) else {
        return Ok(false);
    };
    let path = sign_in_file(agent, dir);
    let mut file = read_object(&path).unwrap_or_default();
    let another = refresh_token(agent, login).is_some()
        && refresh_token(agent, login) != refresh_token(agent, &file);
    if !another || freshness(agent, login) <= freshness(agent, &file) {
        return Ok(false);
    }
    match agent {
        AccountAgent::Codex => file = login.clone(),
        _ => {
            for (key, value) in login {
                file.insert(key.clone(), value.clone());
            }
        }
    }
    write_private(&path, &file).map_err(|error| error.to_string())?;
    clear_quarantine(dir);
    Ok(true)
}

/// Applies a machine's reply: newer sign-ins taken, what it holds noted.
pub fn apply(
    data_root: &Path,
    connection: &str,
    accounts: &[Account],
    reply: &Reply,
    now_ms: i64,
) -> Applied {
    let mut applied = Applied::default();
    let mut record = read_record(data_root);
    let entry = record
        .entry(connection.to_owned())
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry["platform"] = json!(reply.platform);
    entry["keychain"] = json!(reply.keychain);
    entry["at"] = json!(now_ms);
    if !entry.get("accounts").is_some_and(Value::is_object) {
        entry["accounts"] = json!({});
    }
    for said in &reply.said {
        applied.said.push(format!("{connection}: {said}"));
    }
    for answer in &reply.accounts {
        let name = format!("{}/{}", answer.agent, answer.id);
        let Some(account) = accounts
            .iter()
            .find(|account| account.agent.id() == answer.agent && account.id == answer.id)
        else {
            continue;
        };
        if !answer.dir.is_empty() {
            applied.dirs.insert(name.clone(), answer.dir.clone());
        }
        let mut held = answer.fingerprint.clone();
        match answer.state.as_str() {
            "same" => {}
            "written" => applied
                .said
                .push(format!("{connection}: {name}: its sign-in given there")),
            "newer" => match answer
                .login
                .as_ref()
                .map(|login| adopt(account.agent, &account.dir, login))
            {
                Some(Ok(true)) => {
                    applied.adopted.push(name.clone());
                    applied.said.push(format!(
                        "{connection}: {name}: the newer sign-in an agent made there taken here"
                    ));
                }
                Some(Ok(false)) => held = None,
                Some(Err(error)) => {
                    applied.said.push(format!(
                        "{connection}: {name}: its newer sign-in not taken: {error}"
                    ));
                    held = None;
                }
                None => held = None,
            },
            "stale" => {
                applied.stale = true;
                held = None;
            }
            _ => {
                let error = answer.error.clone().unwrap_or_else(|| "it failed".into());
                applied.said.push(format!("{connection}: {name}: {error}"));
                applied.errors.insert(name.clone(), error);
                continue;
            }
        }
        let accounts_entry = &mut entry["accounts"];
        accounts_entry[&name] = json!({
            "dir": answer.dir,
            "fingerprint": held,
            "in_use": answer.in_use,
            "at": now_ms,
        });
    }
    for own in &reply.own {
        // Said once: what changed, or a reason that is new.
        let before = entry
            .get("own")
            .and_then(|before| before.get(&own.agent))
            .cloned()
            .unwrap_or(Value::Null);
        let same = before.get("state").and_then(Value::as_str) == Some(own.state.as_str())
            && before.get("id") == Some(&json!(own.id))
            && before.get("said").and_then(Value::as_str) == own.said.as_deref();
        if let Some(said) = own.said.as_ref().filter(|_| !same) {
            applied
                .said
                .push(format!("{connection}: own {}: {said}", own.agent));
        }
    }
    entry["own"] = json!(
        reply
            .own
            .iter()
            .map(|own| {
                (
                    own.agent.clone(),
                    json!({"id": own.id, "state": own.state, "said": own.said}),
                )
            })
            .collect::<Map<String, Value>>()
    );
    if let Err(error) = write_record(data_root, &record) {
        applied.said.push(format!(
            "{} could not be written: {error}",
            record_path(data_root).display()
        ));
    }
    applied
}
