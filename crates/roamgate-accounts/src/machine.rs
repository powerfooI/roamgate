//! An account's sign-in on another machine than the home (an SSH host,
//! a node): what that machine's Roamgate (`roamgate node accounts`) does
//! when the home asks, see [`crate::machines`] for the home's side.
//!
//! The home owns every sign-in and is the only one to refresh it: this
//! machine only holds the copies the home gives it, where its agents read
//! them, and tells the home of a newer one an agent left there (Claude
//! Code refreshing a sign-in by itself).
//!
//! - An account's copy is in its directory on this machine,
//!   `<data>/accounts/<agent>/<id>/`, prepared as the home prepares its
//!   own (the user's configuration here linked in): `.credentials.json`
//!   (0600) for Claude, `auth.json` for Codex; on macOS Claude's is the
//!   Keychain item Claude Code reads for that directory
//!   ([`crate::keychain`]).
//! - The user's own sign-in follows the account the home names, as on the
//!   home ([`crate::own`]): `~/.claude/.credentials.json` and
//!   `~/.codex/auth.json` become links to the account's; on macOS the bare
//!   `Claude Code-credentials` item takes the account's sign-in. Not while
//!   clauth runs here: it switches that sign-in itself.
//! - What Roamgate wrote last at each place (its token's fingerprint, when,
//!   for which account) is in `<data>/accounts/machine.json`: a copy that
//!   changed since, and is fresher than the home's, is an agent's own
//!   refresh, sent back to the home. A copy Roamgate never wrote is kept
//!   (`.before-roamgate-<date>`) before it is first replaced.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::clauth::{freshness, refresh_token};
use crate::files::{read_object, write_private, write_private_bytes};
use crate::keychain::{Item, Keychain, SERVICE, namespaced_service};
use crate::{AccountAgent, UserDirs, account_dir, accounts_root, fingerprint};

/// What the home asks.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Request {
    #[serde(default)]
    pub accounts: Vec<AccountPush>,
    #[serde(default)]
    pub own: Vec<OwnPush>,
    /// The home's time (ms): what this machine's decisions go by, so that
    /// they follow the home's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_ms: Option<i64>,
    /// Running Claude sessions to move to another account in place
    /// ([`crate::session_dir::switch`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swaps: Vec<SwapPush>,
}

/// A Claude session here to move from one account to another while it
/// runs.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SwapPush {
    pub session: String,
    pub from: String,
    pub to: String,
}

/// What became of a [`SwapPush`]: `swapped`, or `refused` (`error` says
/// why; the home restarts the session instead).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SwapReply {
    pub session: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// An account the home keeps here: its sign-in's fingerprint and freshness
/// at the home, and the sign-in itself when the home thinks this machine
/// lacks it.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct AccountPush {
    pub agent: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freshness: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Map<String, Value>>,
    /// Claude Code's `oauthAccount` of the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Value>,
}

impl std::fmt::Debug for AccountPush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountPush")
            .field("agent", &self.agent)
            .field("id", &self.id)
            .field("fingerprint", &self.fingerprint)
            .field("login", &self.login.as_ref().map(|_| ".."))
            .finish()
    }
}

/// The account an agent's own sign-in follows on this machine (None: left
/// as it is).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct OwnPush {
    pub agent: String,
    #[serde(default)]
    pub id: Option<String>,
}

/// What this machine answers.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Reply {
    /// `linux`, `macos`, ...
    pub platform: String,
    /// Claude's sign-ins are in the Keychain here.
    pub keychain: bool,
    pub accounts: Vec<AccountReply>,
    pub own: Vec<OwnReply>,
    /// The swaps asked, in order (none from a node older than them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swaps: Vec<SwapReply>,
    /// What was done, for the home's log.
    pub said: Vec<String>,
}

/// Where an account stands here.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct AccountReply {
    pub agent: String,
    pub id: String,
    /// The account's directory here: what its agent starts with.
    pub dir: String,
    /// `same` (the home's), `written` (the home's, written now), `newer`
    /// (an agent here refreshed it: `login`), `stale` (another, older:
    /// the home must send its own), `error`.
    pub state: String,
    /// The fingerprint of the sign-in here now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// An agent runs on it here (Linux tells).
    #[serde(default)]
    pub in_use: bool,
}

impl std::fmt::Debug for AccountReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountReply")
            .field("agent", &self.agent)
            .field("id", &self.id)
            .field("dir", &self.dir)
            .field("state", &self.state)
            .field("fingerprint", &self.fingerprint)
            .field("login", &self.login.as_ref().map(|_| ".."))
            .field("error", &self.error)
            .finish()
    }
}

/// Where an agent's own sign-in stands here.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct OwnReply {
    pub agent: String,
    pub id: Option<String>,
    /// `linked` (it follows the account), `skipped`, `error`, `none`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// This machine, as the account work sees it.
pub struct Machine {
    pub user: UserDirs,
    pub data_root: PathBuf,
    pub keychain: Option<Keychain>,
    /// `~/.clauth`: while its daemon runs, the user's own sign-in is
    /// clauth's to switch.
    pub clauth_dir: PathBuf,
    pub now_ms: i64,
}

impl Machine {
    /// This process's machine: its home, environment and Keychain.
    pub fn of_process(now_ms: i64) -> Option<Self> {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        let var = |name: &str| std::env::var(name).ok();
        Some(Self {
            user: UserDirs::of(&home, &var),
            data_root: crate::data_root_of(&home, &var),
            keychain: Keychain::of_env(&var),
            clauth_dir: home.join(".clauth"),
            now_ms,
        })
    }
}

/// `<data>/accounts/machine.json`.
fn record_path(data_root: &Path) -> PathBuf {
    accounts_root(data_root).join("machine.json")
}

/// What Roamgate last wrote at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Written {
    fingerprint: String,
    at: i64,
    /// `<agent>/<id>`.
    owner: String,
}

struct Record {
    path: PathBuf,
    object: Map<String, Value>,
}

impl Record {
    fn read(data_root: &Path) -> Self {
        let path = record_path(data_root);
        let object = read_object(&path).unwrap_or_default();
        Self { path, object }
    }

    fn written(&self, place: &str) -> Option<Written> {
        let entry = self.object.get("written")?.get(place)?;
        Some(Written {
            fingerprint: entry.get("fingerprint")?.as_str()?.to_owned(),
            at: entry.get("at").and_then(Value::as_i64).unwrap_or(0),
            owner: entry
                .get("owner")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        })
    }

    fn set(&mut self, place: &str, written: &Written) {
        let all = self.object.entry("written").or_insert_with(|| json!({}));
        if !all.is_object() {
            *all = json!({});
        }
        all[place] = json!({
            "fingerprint": written.fingerprint,
            "at": written.at,
            "owner": written.owner,
        });
    }

    fn save(&self) -> io::Result<()> {
        roamgate_base::private::create_private_dir(
            self.path.parent().unwrap_or_else(|| Path::new(".")),
        )?;
        write_private(&self.path, &self.object)
    }
}

/// Where an account's sign-in is read and written here.
enum Place {
    File(PathBuf),
    Item(String),
}

impl Place {
    fn key(&self) -> String {
        match self {
            Place::File(path) => format!("file:{}", path.display()),
            Place::Item(service) => format!("keychain:{service}"),
        }
    }
}

/// The part of a sign-in file the home and this machine exchange:
/// Claude's `claudeAiOauth`, Codex's whole `auth.json`.
pub fn login_part(agent: AccountAgent, file: &Map<String, Value>) -> Option<Map<String, Value>> {
    match agent {
        AccountAgent::Codex => refresh_token(agent, file).map(|_| file.clone()),
        _ => {
            let oauth = file.get("claudeAiOauth")?.clone();
            let mut part = Map::new();
            part.insert("claudeAiOauth".into(), oauth);
            refresh_token(agent, &part).map(|_| part)
        }
    }
}

fn sign_in_file(agent: AccountAgent, dir: &Path) -> PathBuf {
    dir.join(match agent {
        AccountAgent::Codex => "auth.json",
        _ => ".credentials.json",
    })
}

impl Machine {
    fn place(&self, agent: AccountAgent, dir: &Path) -> Place {
        match (agent, &self.keychain) {
            (AccountAgent::Claude, Some(_)) => Place::Item(namespaced_service(dir)),
            _ => Place::File(sign_in_file(agent, dir)),
        }
    }

    /// Where Roamgate keeps what it must not lose here (garbled Keychain
    /// items, items it replaced first).
    fn kept_dir(&self) -> PathBuf {
        accounts_root(&self.data_root).join("keychain-kept")
    }

    /// The whole object at a place (None: nothing there, or garbled).
    fn read_place(&self, place: &Place) -> Result<Option<Map<String, Value>>, String> {
        match place {
            Place::File(path) => Ok(read_object(path)),
            Place::Item(service) => {
                let keychain = self.keychain.as_ref().ok_or("no Keychain here")?;
                Ok(match keychain.read(service)? {
                    Item::Object(object) => Some(object),
                    _ => None,
                })
            }
        }
    }

    /// Writes a sign-in at a place, keeping the rest of what is there.
    fn write_place(
        &self,
        agent: AccountAgent,
        place: &Place,
        login: &Map<String, Value>,
    ) -> Result<(), String> {
        match place {
            Place::File(path) => {
                let object = match agent {
                    AccountAgent::Codex => login.clone(),
                    _ => {
                        let mut object = read_object(path).unwrap_or_default();
                        for (key, value) in login {
                            object.insert(key.clone(), value.clone());
                        }
                        object
                    }
                };
                write_private(path, &object).map_err(|error| error.to_string())
            }
            Place::Item(service) => {
                let keychain = self.keychain.as_ref().ok_or("no Keychain here")?;
                keychain
                    .put(service, login, &self.kept_dir(), self.now_ms)
                    .map(|_| ())
            }
        }
    }

    /// Keeps what a place holds before Roamgate first replaces it.
    fn keep_before(&self, place: &Place) -> Result<Option<PathBuf>, String> {
        match place {
            Place::File(path) => {
                if !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
                    return Ok(None);
                }
                let kept = crate::own::free_name(path, "before-roamgate", self.now_ms);
                if std::fs::hard_link(path, &kept).is_err() {
                    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
                    write_private_bytes(&kept, &bytes).map_err(|error| error.to_string())?;
                }
                Ok(Some(kept))
            }
            Place::Item(service) => {
                let keychain = self.keychain.as_ref().ok_or("no Keychain here")?;
                let Some(raw) = keychain.read_raw(service)? else {
                    return Ok(None);
                };
                let dir = self.kept_dir();
                roamgate_base::private::create_private_dir(&dir)
                    .map_err(|error| error.to_string())?;
                let kept = crate::own::free_name(
                    &dir.join(format!("{}.json", service.replace(' ', "_"))),
                    "before-roamgate",
                    self.now_ms,
                );
                write_private_bytes(&kept, raw.trim_end().as_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(Some(kept))
            }
        }
    }

    /// Whether clauth's daemon runs here.
    fn clauth_runs(&self) -> bool {
        let Some(pid) = std::fs::read_to_string(self.clauth_dir.join("clauthd.pid"))
            .ok()
            .and_then(|text| text.trim().parse::<i32>().ok())
        else {
            return false;
        };
        roamgate_base::process::pid_alive(pid)
    }

    /// Does what the home asks; see the module.
    pub fn handle(&self, request: &Request) -> Reply {
        let mut record = Record::read(&self.data_root);
        let mut said = Vec::new();
        // A newer sign-in Claude Code left in the user's own Keychain item
        // goes to the account it was written for first, so that the
        // accounts' pass sends it home.
        if self.keychain.is_some() && !self.clauth_runs() {
            self.adopt_own_item(&mut record, &mut said);
        }
        // A sign-in Claude Code refreshed in a session's own directory goes
        // to its account first, so that the accounts' pass sends it home.
        self.reconcile_sessions(&mut said);
        let mut accounts = Vec::new();
        for push in &request.accounts {
            accounts.push(self.account(push, &mut record, &mut said));
        }
        let mut own = Vec::new();
        for push in &request.own {
            own.push(self.own(push, &mut record));
        }
        // And a sign-in the home just gave an account goes to its sessions.
        self.reconcile_sessions(&mut said);
        let swaps = request.swaps.iter().map(|swap| self.swap(swap)).collect();
        if let Some(keychain) = self.keychain.as_ref()
            && let Err(error) = crate::mcp_share::share_keychain_logins(
                &self.sessions_root(),
                keychain,
                self.now_ms,
            )
        {
            said.push(format!("MCP logins could not be shared: {error}"));
        }
        for gone in crate::session_dir::collect(
            &self.sessions_root(),
            &crate::live::session_in_use,
            std::time::SystemTime::now(),
            self.keychain.as_ref(),
        ) {
            said.push(format!("{}: removed, nothing runs on it", gone.display()));
        }
        self.keep_in_step(&accounts, &mut said);
        if let Err(error) = record.save() {
            said.push(format!(
                "{} could not be written: {error}",
                record.path.display()
            ));
        }
        Reply {
            platform: std::env::consts::OS.to_owned(),
            keychain: self.keychain.is_some(),
            accounts,
            own,
            swaps,
            said,
        }
    }

    /// The sessions' own directories here kept in step with their accounts
    /// ([`crate::session_dir::reconcile`]).
    fn reconcile_sessions(&self, said: &mut Vec<String>) {
        for session in crate::session_dir::session_dirs(&self.sessions_root()) {
            match crate::session_dir::reconcile(&session, self.keychain.as_ref()) {
                Ok(crate::session_dir::Reconciled::Linked) => {}
                Ok(crate::session_dir::Reconciled::Relinked { kept }) => said.push(format!(
                    "{}: {}",
                    session.display(),
                    if kept {
                        "the sign-in Claude Code refreshed there taken into its account"
                    } else {
                        "its account's newer sign-in given to it"
                    }
                )),
                Err(error) => said.push(format!("{}: {error}", session.display())),
            }
        }
    }

    /// Where the sessions' own directories are. Claude Code names a
    /// directory's Keychain item after the real path it is given (the
    /// accounts' are canonical, see [`Self::account`]), so with a Keychain
    /// the sessions' are read by their real paths too (macOS's temporary
    /// and /var directories are links to /private).
    fn sessions_root(&self) -> PathBuf {
        let root = accounts_root(&self.data_root);
        if self.keychain.is_some() {
            std::fs::canonicalize(&root).unwrap_or(root)
        } else {
            root
        }
    }

    /// Moves a running Claude session to another account here, in place.
    fn swap(&self, push: &SwapPush) -> SwapReply {
        let dir = |id: &str| {
            crate::account_id_valid(id).then(|| {
                let dir = account_dir(&self.data_root, AccountAgent::Claude, id);
                std::fs::canonicalize(&dir).unwrap_or(dir)
            })
        };
        let result = match (dir(&push.from), dir(&push.to)) {
            (Some(from), Some(to)) => {
                crate::session_dir::switch(&push.session, &from, &to, self.keychain.as_ref())
            }
            _ => Err("not an account id".to_owned()),
        };
        SwapReply {
            session: push.session.clone(),
            state: if result.is_ok() { "swapped" } else { "refused" }.into(),
            error: result.err(),
        }
    }

    fn account(
        &self,
        push: &AccountPush,
        record: &mut Record,
        said: &mut Vec<String>,
    ) -> AccountReply {
        let mut reply = AccountReply {
            agent: push.agent.clone(),
            id: push.id.clone(),
            state: "error".into(),
            ..AccountReply::default()
        };
        let agent = match AccountAgent::from_id(&push.agent) {
            Some(agent @ (AccountAgent::Claude | AccountAgent::Codex)) => agent,
            _ => {
                reply.error = Some(format!("{} accounts stay on their machine", push.agent));
                return reply;
            }
        };
        if !crate::account_id_valid(&push.id) {
            reply.error = Some("not an account id".into());
            return reply;
        }
        let dir = account_dir(&self.data_root, agent, &push.id);
        if let Err(error) = crate::prepare(agent, &dir, &self.user) {
            reply.error = Some(format!("{} cannot be prepared: {error}", dir.display()));
            return reply;
        }
        // Claude Code names its Keychain item after the directory it is
        // given: the real path, given as is.
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        reply.dir = dir.to_string_lossy().into_owned();
        reply.in_use = crate::live::in_use(agent, &dir, self.now_ms);
        if agent == AccountAgent::Claude
            && let Some(identity) = push
                .identity
                .as_ref()
                .filter(|identity| identity.is_object())
        {
            let path = dir.join(".claude.json");
            let mut config = read_object(&path).unwrap_or_default();
            if config.get("oauthAccount") != Some(identity) {
                config.insert("oauthAccount".into(), identity.clone());
                if let Err(error) = write_private(&path, &config) {
                    said.push(format!("{}: {error}", path.display()));
                }
            }
        }
        let place = self.place(agent, &dir);
        let key = place.key();
        let current = match self.read_place(&place) {
            Ok(current) => current.and_then(|object| login_part(agent, &object)),
            Err(error) => {
                reply.error = Some(error);
                return reply;
            }
        };
        let here = current
            .as_ref()
            .and_then(|login| refresh_token(agent, login))
            .map(|token| fingerprint(&token));
        let owner = format!("{}/{}", agent.id(), push.id);
        if here.is_some() && here == push.fingerprint {
            if record.written(&key).map(|written| written.fingerprint) != here {
                record.set(
                    &key,
                    &Written {
                        fingerprint: here.clone().unwrap_or_default(),
                        at: self.now_ms,
                        owner,
                    },
                );
            }
            reply.state = "same".into();
            reply.fingerprint = here;
            return reply;
        }
        let written = record.written(&key);
        let changed_since = written
            .as_ref()
            .is_some_and(|written| here.is_some() && here.as_deref() != Some(&written.fingerprint));
        let fresher = current.as_ref().and_then(|login| freshness(agent, login))
            > Some(push.freshness.unwrap_or(i64::MIN));
        if changed_since && fresher {
            reply.state = "newer".into();
            reply.fingerprint = here;
            reply.login = current;
            return reply;
        }
        let Some(login) = &push.login else {
            reply.state = "stale".into();
            reply.fingerprint = here;
            return reply;
        };
        if written.is_none()
            && current.is_some()
            && let Ok(Some(kept)) = self.keep_before(&place)
        {
            said.push(format!(
                "{}: the sign-in found there kept as {}",
                dir.display(),
                kept.display()
            ));
        }
        if let Err(error) = self.write_place(agent, &place, login) {
            reply.error = Some(error);
            return reply;
        }
        let token = refresh_token(agent, login).map(|token| fingerprint(&token));
        record.set(
            &key,
            &Written {
                fingerprint: token.clone().unwrap_or_default(),
                at: self.now_ms,
                owner,
            },
        );
        reply.state = "written".into();
        reply.fingerprint = token;
        reply
    }

    /// The user's own Keychain item (macOS): a sign-in Claude Code
    /// refreshed there by itself, since Roamgate wrote that account's,
    /// goes to that account's own item.
    fn adopt_own_item(&self, record: &mut Record, said: &mut Vec<String>) {
        let Some(keychain) = &self.keychain else {
            return;
        };
        let bare = Place::Item(SERVICE.to_owned());
        let Some(written) = record.written(&bare.key()) else {
            return;
        };
        if self.now_ms < written.at + crate::own::ADOPT_AFTER_MS {
            return;
        }
        let Ok(Item::Object(item)) = keychain.read(SERVICE) else {
            return;
        };
        let Some(found) = login_part(AccountAgent::Claude, &item) else {
            return;
        };
        let token = refresh_token(AccountAgent::Claude, &found).map(|token| fingerprint(&token));
        if token.as_deref() == Some(written.fingerprint.as_str()) {
            return;
        }
        let Some(id) = written.owner.strip_prefix("claude/") else {
            return;
        };
        let dir = account_dir(&self.data_root, AccountAgent::Claude, id);
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        let place = self.place(AccountAgent::Claude, &dir);
        let account = self
            .read_place(&place)
            .ok()
            .flatten()
            .and_then(|object| login_part(AccountAgent::Claude, &object));
        if freshness(AccountAgent::Claude, &found)
            <= account
                .as_ref()
                .and_then(|login| freshness(AccountAgent::Claude, login))
        {
            return;
        }
        match self.write_place(AccountAgent::Claude, &place, &found) {
            Ok(()) => {
                // The item now holds what the user's own item holds: what
                // Roamgate wrote there stays the earlier sign-in, so the
                // account's pass sends this one home.
                record.set(
                    &bare.key(),
                    &Written {
                        fingerprint: token.unwrap_or_default(),
                        at: written.at,
                        owner: written.owner.clone(),
                    },
                );
                said.push(format!(
                    "claude/{id}: the sign-in Claude Code refreshed in {SERVICE} taken into the account"
                ));
            }
            Err(error) => said.push(format!("claude/{id}: {error}")),
        }
    }

    fn own(&self, push: &OwnPush, record: &mut Record) -> OwnReply {
        let mut reply = OwnReply {
            agent: push.agent.clone(),
            id: push.id.clone(),
            state: "none".into(),
            said: None,
        };
        let Some(agent) =
            AccountAgent::from_id(&push.agent).filter(|agent| *agent != AccountAgent::Agy)
        else {
            reply.state = "error".into();
            reply.said = Some(format!(
                "{} has no sign-in of its own to follow",
                push.agent
            ));
            return reply;
        };
        let Some(id) = push.id.as_deref().filter(|id| crate::account_id_valid(id)) else {
            return reply;
        };
        if self.clauth_runs() {
            reply.state = "skipped".into();
            reply.said = Some(
                "clauth runs here and switches this sign-in itself: stop it for Roamgate to".into(),
            );
            return reply;
        }
        let dir = account_dir(&self.data_root, agent, id);
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        if let Err(error) =
            crate::own::set_own_account(&self.data_root, agent, Some(id), self.now_ms)
        {
            reply.state = "error".into();
            reply.said = Some(error.to_string());
            return reply;
        }
        if agent == AccountAgent::Claude && self.keychain.is_some() {
            return self.own_item(&dir, id, record, reply);
        }
        let since = crate::own::own_account(&self.data_root, agent).map_or(0, |own| own.since);
        match crate::own::keep_own_linked(
            &self.user,
            &self.data_root,
            agent,
            &dir,
            since,
            self.now_ms,
        ) {
            Ok(crate::own::OwnLink::Linked) => reply.state = "linked".into(),
            Ok(crate::own::OwnLink::Made { kept, adopted, .. }) => {
                reply.state = "linked".into();
                reply.said = Some(format!(
                    "{} now follows {}{}{}",
                    crate::own::user_sign_in(&self.user, agent).display(),
                    id,
                    kept.map(|kept| format!(", the file found kept as {}", kept.display()))
                        .unwrap_or_default(),
                    if adopted {
                        ", its fresher sign-in taken into the account"
                    } else {
                        ""
                    }
                ));
            }
            Ok(crate::own::OwnLink::Skipped(why)) => {
                reply.state = "skipped".into();
                reply.said = Some(why);
            }
            Err(error) => {
                reply.state = "error".into();
                reply.said = Some(error.to_string());
            }
        }
        reply
    }

    /// macOS: the user's own `claude` reads the bare item; it takes the
    /// account's sign-in, the MCP logins there kept.
    fn own_item(&self, dir: &Path, id: &str, record: &mut Record, mut reply: OwnReply) -> OwnReply {
        let account = self
            .read_place(&self.place(AccountAgent::Claude, dir))
            .ok()
            .flatten()
            .and_then(|object| login_part(AccountAgent::Claude, &object));
        let Some(login) = account else {
            reply.state = "skipped".into();
            reply.said = Some("the account is not signed in here yet".into());
            return reply;
        };
        let token = refresh_token(AccountAgent::Claude, &login)
            .map(|token| fingerprint(&token))
            .unwrap_or_default();
        let bare = Place::Item(SERVICE.to_owned());
        let owner = format!("claude/{id}");
        let written = record.written(&bare.key());
        if written
            .as_ref()
            .is_some_and(|written| written.fingerprint == token && written.owner == owner)
        {
            reply.state = "linked".into();
            return reply;
        }
        let mut said = Vec::new();
        if written.is_none()
            && let Ok(Some(kept)) = self.keep_before(&bare)
        {
            said.push(format!("the item found kept as {}", kept.display()));
        }
        if let Err(error) = self.write_place(AccountAgent::Claude, &bare, &login) {
            reply.state = "error".into();
            reply.said = Some(error);
            return reply;
        }
        record.set(
            &bare.key(),
            &Written {
                fingerprint: token,
                at: self.now_ms,
                owner,
            },
        );
        let _ = crate::own::sync_identity(&self.user, AccountAgent::Claude, dir);
        reply.state = "linked".into();
        said.insert(0, format!("{SERVICE} now holds {id}'s sign-in"));
        reply.said = Some(said.join(", "));
        reply
    }

    /// The accounts' `.claude.json` kept in step with the user's here, and
    /// (where they are files) the MCP logins shared, as on the home.
    fn keep_in_step(&self, accounts: &[AccountReply], said: &mut Vec<String>) {
        let claude: Vec<PathBuf> = accounts
            .iter()
            .filter(|account| account.agent == "claude" && !account.dir.is_empty())
            .map(|account| PathBuf::from(&account.dir))
            .collect();
        if claude.is_empty() {
            return;
        }
        let members: Vec<PathBuf> = std::iter::once(self.user.claude_json.clone())
            .chain(claude.iter().map(|dir| dir.join(".claude.json")))
            .collect();
        if let Err(error) = crate::json_sync::sync_claude_json(&members) {
            said.push(format!(".claude.json could not be kept in step: {error}"));
        }
        if self.keychain.is_none() {
            let stores: Vec<PathBuf> = claude
                .iter()
                .map(|dir| dir.join(".credentials.json"))
                .collect();
            let record = accounts_root(&self.data_root)
                .join("claude")
                .join(".mcp-sync.json");
            if let Err(error) = crate::mcp_sync::sync_mcp_logins(
                &self.user.claude_dir.join(".credentials.json"),
                &stores,
                &record,
            ) {
                said.push(format!("MCP logins could not be shared: {error}"));
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
