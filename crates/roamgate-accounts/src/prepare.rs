//! An account directory made ready for its agent: what is the account's
//! own stays there, the rest is linked to the user's own configuration
//! (a symbolic link, a junction for a directory on Windows; a copy of the
//! user's settings where neither can be made).
//!
//! Parts adapted from clauth (https://github.com/uwuclxdy/clauth, MIT
//! licence, Copyright (c) 2026 cloudy): the per-account `.claude.json`
//! keys are `PER_PROFILE_FIELDS` of its src/claude_json.rs; the link walk,
//! the stores a shared tree links (`SHARED_STORES`), the dangling link
//! pruning and the link removal follow `build_runtime_dir_with_active_env`,
//! `ensure_store_links`, `prune_dangling_links` and `unlink_link` of its
//! src/runtime.rs.

use std::io;
use std::path::{Path, PathBuf};

use roamgate_base::private::create_private_dir;

use crate::files::{read_object, write_private};
use crate::{AccountAgent, agy_home};

/// The user's own configuration an account shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserDirs {
    /// The user's home.
    pub home: PathBuf,
    /// `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
    pub claude_dir: PathBuf,
    /// Claude Code's global config: `~/.claude.json`, or in
    /// `$CLAUDE_CONFIG_DIR`.
    pub claude_json: PathBuf,
    /// `$CODEX_HOME`, else `~/.codex`.
    pub codex_home: PathBuf,
}

impl UserDirs {
    /// The user's directories for a home and an environment.
    pub fn of(home: &Path, var: &dyn Fn(&str) -> Option<String>) -> Self {
        // A variable naming a Roamgate account directory is that account's,
        // not the user's own: a command run from a session on an account
        // inherits it, and an account seeded from another's (or its own)
        // copy would start on no configuration at all.
        let set = |name: &str| {
            var(name).filter(|value| !value.trim().is_empty() && !is_account_dir(Path::new(value)))
        };
        let claude_config = set("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        Self {
            home: home.to_path_buf(),
            claude_dir: claude_config
                .clone()
                .unwrap_or_else(|| home.join(".claude")),
            claude_json: claude_config
                .map_or_else(|| home.join(".claude.json"), |dir| dir.join(".claude.json")),
            codex_home: set("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex")),
        }
    }
}

/// Whether `dir` is an account's own directory,
/// `<data>/accounts/<agent>/<id>`.
fn is_account_dir(dir: &Path) -> bool {
    if crate::session_dir::is_session_dir(dir) {
        return true;
    }
    let mut names = dir.components().rev().filter_map(|part| match part {
        std::path::Component::Normal(name) => name.to_str(),
        _ => None,
    });
    let (Some(id), Some(agent), Some(accounts)) = (names.next(), names.next(), names.next()) else {
        return false;
    };
    accounts == "accounts" && AccountAgent::from_id(agent).is_some() && crate::account_id_valid(id)
}

/// What a preparation did, by entry name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// Linked to the user's own.
    pub linked: Vec<String>,
    /// Copied from the user's own (no link could be made).
    pub copied: Vec<String>,
    /// Left to the account (its own, or neither linked nor copied).
    pub own: Vec<String>,
}

/// How an agent's directory is shared.
struct Sharing {
    /// The account's own entries, never linked.
    own: &'static [&'static str],
    /// The user's stores made when missing so that they are linked: what
    /// the agent writes there (transcripts) lands in the user's.
    stores: &'static [&'static str],
    /// What is copied when no link can be made, and refreshed from the
    /// user's when theirs is newer.
    copied: &'static [&'static str],
}

const CLAUDE: Sharing = Sharing {
    own: &[".credentials.json", ".claude.json", ".claude.json.backup"],
    stores: &["projects", "sessions", "jobs"],
    copied: &[
        "settings.json",
        "CLAUDE.md",
        "keybindings.json",
        "agents",
        "commands",
        "hooks",
        "output-styles",
        "plugins",
        "skills",
    ],
};

const CODEX: Sharing = Sharing {
    own: &["auth.json", "models_cache.json"],
    stores: &["sessions"],
    copied: &[
        "config.toml",
        "AGENTS.md",
        ".credentials.json",
        "prompts",
        "rules",
        "skills",
    ],
};

/// What an agy account's home links to the user's own home.
const AGY_HOME_SHARED: &[&str] = &[".gitconfig", ".config/git", ".ssh", ".gnupg"];

/// The `.claude.json` keys that belong to one account (clauth's
/// `PER_PROFILE_FIELDS`): its identity, and the caches of its plan,
/// organisation and models.
pub(crate) const CLAUDE_JSON_OWN: &[&str] = &[
    "oauthAccount",
    "overageCreditGrantCache",
    "passesEligibilityCache",
    "passesLastSeenRemaining",
    "cachedExtraUsageDisabledReason",
    "cachedUsageUtilization",
    "cachedArtifactRoster",
    "artifactRosterDenied",
    "groveConfigCache",
    "promoStartupStatusCache",
    "metricsStatusCacheByPrincipal",
    "metricsStatusCache",
    "clientDataCacheSlots",
    "clientDataCache",
    "cachedGrowthBookFeatures",
    "cachedGrowthBookFeaturesAt",
    "cachedExperimentFeatures",
    "cachedExperimentData",
    "orgModelDefaultCache",
    "lastSeenOrgDefaultUpdatedAt",
    "modelAccessCache",
    "additionalModelCostsCache",
    "additionalModelOptionsCache",
    "additionalModelOptionsAnsweredAt",
    "githubWebConnectionStatusCache",
    "autoCompactWindowsCache",
    "startupPrefetchedAt",
    "primaryApiKey",
    "customApiKeyResponses",
];

/// Makes an account's directory ready before its agent starts: created
/// (0700), the user's shared configuration linked in. The user's own
/// directories are only ever read, but for the stores made when missing.
/// Run before each start: what the user added since is linked then.
pub fn prepare(agent: AccountAgent, dir: &Path, user: &UserDirs) -> io::Result<Prepared> {
    create_private_dir(dir)?;
    match agent {
        AccountAgent::Claude => {
            // A sign-in clauth manages starts as the link to its file.
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as i64);
            let _ = crate::clauth::keep_linked(dir, agent, now_ms);
            let mut prepared = share(&user.claude_dir, dir, &CLAUDE)?;
            if seed_claude_json(&user.claude_json, &dir.join(".claude.json"))? {
                prepared.copied.push(".claude.json".into());
            }
            Ok(prepared)
        }
        AccountAgent::Codex => share(&user.codex_home, dir, &CODEX),
        AccountAgent::Agy => {
            // TODO(accounts plan, Work item 315289b9, D11): agy's own
            // settings are not shared yet. Its isolated home gets the user's
            // git, ssh and gpg configuration, so that the tools it runs behave
            // as the user's.
            let home = agy_home(dir);
            create_private_dir(&home)?;
            let mut prepared = Prepared::default();
            for name in AGY_HOME_SHARED {
                let from = user.home.join(name);
                let to = home.join(name);
                if std::fs::symlink_metadata(&from).is_err() || user.home.starts_with(dir) {
                    continue;
                }
                if is_link(&to) && !to.exists() {
                    unlink(&to);
                }
                if std::fs::symlink_metadata(&to).is_ok() {
                    prepared.linked.push((*name).to_owned());
                    continue;
                }
                if let Some(parent) = to.parent() {
                    create_private_dir(parent)?;
                }
                if link(&from, &to).is_ok() {
                    prepared.linked.push((*name).to_owned());
                } else {
                    prepared.own.push((*name).to_owned());
                }
            }
            Ok(prepared)
        }
    }
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Removes a link, never what it points at (a directory link or junction
/// on Windows goes with `remove_dir`).
fn unlink(path: &Path) {
    if std::fs::remove_file(path).is_err() {
        let _ = std::fs::remove_dir(path);
    }
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> io::Result<()> {
    if target.is_dir() {
        // A junction needs no developer mode.
        std::os::windows::fs::symlink_dir(target, link)
            .or_else(|_| roamgate_base::junction::create(target, link))
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[cfg(not(any(unix, windows)))]
fn link(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "no links here"))
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn share(user: &Path, dir: &Path, sharing: &Sharing) -> io::Result<Prepared> {
    let mut prepared = Prepared::default();
    // The user's directory inside the accounts' (a misconfiguration): there
    // is nothing of the user's to share.
    if !user.is_dir() || user.starts_with(dir) || dir.starts_with(user) {
        return Ok(prepared);
    }
    // Links whose target is gone (the user moved it away) are dropped,
    // then made again if it is back.
    for entry in std::fs::read_dir(dir)?.filter_map(Result::ok) {
        let path = entry.path();
        if is_link(&path) && !path.exists() {
            unlink(&path);
        }
    }
    for store in sharing.stores {
        let path = user.join(store);
        if std::fs::symlink_metadata(&path).is_err() {
            // A store that cannot be made stays the account's own.
            let _ = create_private_dir(&path);
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(user)?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .collect();
    names.sort();
    for name in names {
        if sharing.own.contains(&name.as_str()) {
            continue;
        }
        let from = user.join(&name);
        let to = dir.join(&name);
        if is_link(&to) {
            prepared.linked.push(name);
            continue;
        }
        let copied = sharing.copied.contains(&name.as_str());
        if to.exists() {
            // A copy made before: refreshed when the user's is newer (a
            // file only; a directory copy is made once).
            if copied && to.is_file() && modified(&from) > modified(&to) {
                std::fs::copy(&from, &to)?;
                prepared.copied.push(name);
            } else {
                prepared.own.push(name);
            }
            continue;
        }
        if link(&from, &to).is_ok() {
            prepared.linked.push(name);
        } else if copied && copy_tree(&from, &to).is_ok() {
            prepared.copied.push(name);
        } else {
            prepared.own.push(name);
        }
    }
    Ok(prepared)
}

/// An account's `.claude.json`: on its first start, the user's without
/// what belongs to the user's account; afterwards kept in step with the
/// user's ([`crate::json_sync`]), each keeping its own account's fields.
/// True when it wrote.
///
/// Claude Code is never started on an unseeded config: its first start
/// writes a fresh one, which loses the onboarding, the projects and the
/// MCP servers. So a user's config that exists but cannot be read (after
/// a short wait for a write in progress), or an account's that is still
/// not a seeded copy of it after the sync, is an error, and the start is
/// refused. Only a user with no config at all starts the account on an
/// empty one.
fn seed_claude_json(user: &Path, own: &Path) -> io::Result<bool> {
    let user_exists = std::fs::symlink_metadata(user).is_ok();
    let Some(user_config) = read_settled(user) else {
        if user_exists {
            return Err(io::Error::other(format!(
                "{} cannot be read, so the account's .claude.json cannot be seeded from it",
                user.display()
            )));
        }
        // No config of the user's to start from: an empty one, which
        // Claude Code fills in on its first start.
        if std::fs::symlink_metadata(own).is_err() {
            write_private(own, &serde_json::Map::new())?;
            return Ok(true);
        }
        return Ok(false);
    };
    if std::fs::symlink_metadata(own).is_err() {
        let mut seeded = user_config;
        for key in CLAUDE_JSON_OWN {
            seeded.shift_remove(*key);
        }
        write_private(own, &seeded)?;
        return Ok(true);
    }
    let wrote = crate::json_sync::sync_claude_json(&[user.to_path_buf(), own.to_path_buf()])? > 0;
    match read_settled(own) {
        Some(own_config) if !crate::json_sync::refused_source(&own_config, &user_config) => {
            Ok(wrote)
        }
        Some(_) => Err(io::Error::other(format!(
            "{} is not a seeded copy of {} and could not be made one",
            own.display(),
            user.display()
        ))),
        None => Err(io::Error::other(format!(
            "{} cannot be read",
            own.display()
        ))),
    }
}

/// A JSON object file, read again for a moment while it does not parse:
/// Claude Code rewrites its `.claude.json` in place.
fn read_settled(path: &Path) -> Option<serde_json::Map<String, serde_json::Value>> {
    for attempt in 0..20 {
        if let Some(object) = read_object(path) {
            return Some(object);
        }
        if attempt == 0 && std::fs::symlink_metadata(path).is_err() {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    None
}
