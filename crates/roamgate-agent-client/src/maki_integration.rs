//! Roamgate's maki integration: what the Claude mod gives Claude Code (and
//! Roamgate's AGY plugin gives AGY), for maki. maki has no plugin folder
//! of its own to install, so the integration is four entries in maki's own
//! configuration directory ([`config_dir`]), each written beside what the
//! user keeps there and taken out again on uninstall:
//!
//! - `mcp.toml`: the `[mcp.roamgate]` server, this binary's `roamgate-review
//!   mcp --agent maki` ([`crate::mcp`]), its tools loaded up front;
//! - `permissions.toml`: `default = "allow"` under `[mcp.roamgate]`, so
//!   maki runs the server's tools without asking;
//! - `skills/roamgate-review/SKILL.md`: the review skill;
//! - `AGENTS.md`: Roamgate's rules, between [`RULES_BEGIN`] and
//!   [`RULES_END`] (maki 0.4 reads no MCP server's instructions).
//!
//! These are text transforms; the caller reads the files and writes them
//! with the trusted folders' compare-and-swap.

use std::path::{Path, PathBuf};

use roamgate_base::assets::{McpClient, mcp_client};
use serde_json::{Map, Value, json};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, value};

use crate::mcp::{RULES_ENV, SERVER_NAME};

/// The MCP servers' file, in maki's configuration directory.
pub const MCP_FILE: &str = "mcp.toml";
/// The permission rules' file.
pub const PERMISSIONS_FILE: &str = "permissions.toml";
/// The review skill.
pub const SKILL_FILE: &str = "skills/roamgate-review/SKILL.md";
/// The global instructions.
pub const RULES_FILE: &str = "AGENTS.md";
/// The client the integration runs, under the home directory.
pub const REVIEW_CLIENT: &str = ".cache/roamgate/bin/roamgate-review";
/// Where Roamgate's rules start and end in `AGENTS.md`.
pub const RULES_BEGIN: &str =
    "<!-- roamgate: begin (Roamgate's maki integration writes this block) -->";
pub const RULES_END: &str = "<!-- roamgate: end -->";

/// maki, as an MCP client of Roamgate's server.
pub fn maki() -> &'static McpClient {
    mcp_client("maki").expect("maki is an MCP client")
}

/// maki's global configuration directory: `$XDG_CONFIG_HOME/maki`, else
/// `~/.config/maki` (maki also reads the legacy `~/.maki`, which its own
/// `maki migrate xdg` moves there).
pub fn config_dir(home: &Path, xdg_config_home: Option<&str>) -> PathBuf {
    match xdg_config_home.filter(|dir| Path::new(dir).is_absolute()) {
        Some(dir) => PathBuf::from(dir).join("maki"),
        None => home.join(".config").join("maki"),
    }
}

/// The server's command, for the client under `home`.
pub fn server_command(home: &Path) -> Vec<String> {
    vec![
        home.join(REVIEW_CLIENT).to_string_lossy().into_owned(),
        "mcp".into(),
        "--agent".into(),
        maki().agent.into(),
    ]
}

fn parse(text: Option<&str>) -> Option<DocumentMut> {
    text.unwrap_or("").parse::<DocumentMut>().ok()
}

fn render(doc: &DocumentMut, old: Option<&str>) -> Option<String> {
    let new = doc.to_string();
    (new != old.unwrap_or("")).then_some(new)
}

/// The `[mcp.roamgate]` table of a document, if any.
fn roamgate_table(doc: &DocumentMut) -> Option<&dyn toml_edit::TableLike> {
    doc.get("mcp")?
        .as_table_like()?
        .get(SERVER_NAME)?
        .as_table_like()
}

fn roamgate_table_mut(doc: &mut DocumentMut) -> &mut Table {
    if !doc.get("mcp").is_some_and(Item::is_table) {
        let mut mcp = Table::new();
        mcp.set_implicit(true);
        doc.insert("mcp", Item::Table(mcp));
    }
    let mcp = doc["mcp"].as_table_mut().expect("a table");
    if !mcp.get(SERVER_NAME).is_some_and(Item::is_table) {
        mcp.insert(SERVER_NAME, Item::Table(Table::new()));
    }
    mcp[SERVER_NAME].as_table_mut().expect("a table")
}

/// Drops `[mcp]` when nothing is left in it.
fn prune_mcp(doc: &mut DocumentMut) {
    if doc
        .get("mcp")
        .and_then(Item::as_table_like)
        .is_some_and(|mcp| mcp.is_empty())
    {
        doc.remove("mcp");
    }
}

fn command_of(table: &dyn toml_edit::TableLike) -> Option<Vec<String>> {
    table
        .get("command")?
        .as_array()?
        .iter()
        .map(|each| each.as_str().map(str::to_owned))
        .collect()
}

/// Whether `mcp.toml` has Roamgate's server (a `roamgate` server that runs
/// a `roamgate-review`, whichever home it is in).
pub fn has_server(mcp: Option<&str>) -> bool {
    parse(mcp)
        .as_ref()
        .and_then(roamgate_table)
        .and_then(command_of)
        .and_then(|command| command.first().cloned())
        .is_some_and(|program| program.ends_with("roamgate-review"))
}

/// Whether `mcp.toml` has the server as this version writes it for `home`.
pub fn server_current(mcp: Option<&str>, home: &Path) -> bool {
    let Some(doc) = parse(mcp) else {
        return false;
    };
    let Some(table) = roamgate_table(&doc) else {
        return false;
    };
    let rules = table
        .get("environment")
        .and_then(Item::as_table_like)
        .and_then(|env| env.get(RULES_ENV))
        .and_then(Item::as_str);
    command_of(table) == Some(server_command(home))
        && rules == Some("1")
        && table.get("always_load").and_then(Item::as_bool) == Some(true)
        && table.get("enabled").and_then(Item::as_bool) != Some(false)
}

/// `mcp.toml` with Roamgate's server, every other server and key kept;
/// None when it is already there as written, or the file is not TOML
/// (never rewritten then: the error says so).
pub fn with_server(mcp: Option<&str>, home: &Path) -> Result<Option<String>, String> {
    if server_current(mcp, home) {
        return Ok(None);
    }
    let mut doc = parse(mcp).ok_or_else(|| format!("{MCP_FILE} is not valid TOML"))?;
    let table = roamgate_table_mut(&mut doc);
    let mut command = Array::new();
    for part in server_command(home) {
        command.push(part);
    }
    table.insert("command", value(command));
    let mut environment = InlineTable::new();
    environment.insert(RULES_ENV, "1".into());
    table.insert("environment", value(environment));
    table.insert("always_load", value(true));
    table.remove("enabled");
    Ok(render(&doc, mcp))
}

/// `mcp.toml` without Roamgate's server; None when it has none.
pub fn without_server(mcp: Option<&str>) -> Option<String> {
    if !has_server(mcp) {
        return None;
    }
    let mut doc = parse(mcp)?;
    doc.get_mut("mcp")?.as_table_like_mut()?.remove(SERVER_NAME);
    prune_mcp(&mut doc);
    render(&doc, mcp)
}

/// Whether `permissions.toml` lets maki run the server's tools without
/// asking.
pub fn has_permission(permissions: Option<&str>) -> bool {
    parse(permissions)
        .as_ref()
        .and_then(roamgate_table)
        .and_then(|table| table.get("default"))
        .and_then(Item::as_str)
        == Some("allow")
}

/// `permissions.toml` with `default = "allow"` under `[mcp.roamgate]`,
/// every other rule kept; None when it is there already.
pub fn with_permission(permissions: Option<&str>) -> Result<Option<String>, String> {
    if has_permission(permissions) {
        return Ok(None);
    }
    let mut doc =
        parse(permissions).ok_or_else(|| format!("{PERMISSIONS_FILE} is not valid TOML"))?;
    roamgate_table_mut(&mut doc).insert("default", value("allow"));
    Ok(render(&doc, permissions))
}

/// `permissions.toml` without that rule (the server's other rules kept);
/// None when it has none.
pub fn without_permission(permissions: Option<&str>) -> Option<String> {
    if !has_permission(permissions) {
        return None;
    }
    let mut doc = parse(permissions)?;
    let mcp = doc.get_mut("mcp")?.as_table_like_mut()?;
    let table = mcp.get_mut(SERVER_NAME)?.as_table_like_mut()?;
    table.remove("default");
    if table.is_empty() {
        mcp.remove(SERVER_NAME);
    }
    prune_mcp(&mut doc);
    render(&doc, permissions)
}

/// Roamgate's rules as the block written in `AGENTS.md`.
pub fn rules_block() -> String {
    format!("{RULES_BEGIN}\n{}{RULES_END}\n", crate::mcp::rules(maki()))
}

/// Where the block is in `text`: its start and end (past its last line).
fn block_range(text: &str) -> Option<(usize, usize)> {
    let start = text.find(RULES_BEGIN)?;
    let end = start + text[start..].find(RULES_END)? + RULES_END.len();
    let end = if text[end..].starts_with('\n') {
        end + 1
    } else {
        end
    };
    Some((start, end))
}

/// Whether `AGENTS.md` has Roamgate's rules, and as this version writes
/// them.
pub fn rules_state(rules: Option<&str>) -> (bool, bool) {
    let text = rules.unwrap_or("");
    match block_range(text) {
        Some((start, end)) => (true, text[start..end] == rules_block()),
        None => (false, false),
    }
}

/// `AGENTS.md` with the block (in place of an older one, else at its end
/// after a blank line); None when it is there as written.
pub fn with_rules(rules: Option<&str>) -> Option<String> {
    let text = rules.unwrap_or("");
    let block = rules_block();
    let new = match block_range(text) {
        Some((start, end)) => format!("{}{block}{}", &text[..start], &text[end..]),
        None if text.trim().is_empty() => block,
        None => {
            let sep = if text.ends_with("\n\n") {
                ""
            } else if text.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            format!("{text}{sep}{block}")
        }
    };
    (new != text).then_some(new)
}

/// `AGENTS.md` without the block (and the blank line written before it);
/// None when it has none. Empty text: the file is to be removed.
pub fn without_rules(rules: Option<&str>) -> Option<String> {
    let text = rules?;
    let (start, end) = block_range(text)?;
    let before = &text[..start];
    let before = before.strip_suffix("\n\n").map_or(before, |kept| {
        // The separator with_rules wrote: keep the line's own end.
        &before[..kept.len() + 1]
    });
    Some(format!("{before}{}", &text[end..]))
}

/// What the integration's files hold, as read (None: no file).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Files {
    pub mcp: Option<String>,
    pub permissions: Option<String>,
    pub skill: Option<String>,
    pub rules: Option<String>,
}

impl Files {
    /// Reads them from maki's configuration directory.
    pub fn read(dir: &Path) -> Self {
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        Self {
            mcp: read(MCP_FILE),
            permissions: read(PERMISSIONS_FILE),
            skill: read(SKILL_FILE),
            rules: read(RULES_FILE),
        }
    }
}

/// One file to write: its path in the configuration directory, what was
/// read, and what is to be there (None: removed).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub file: &'static str,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// The changes that install (or update) the integration for `home`.
pub fn install_changes(files: &Files, home: &Path) -> Result<Vec<Change>, String> {
    let mut changes = Vec::new();
    if let Some(new) = with_server(files.mcp.as_deref(), home)? {
        changes.push(Change {
            file: MCP_FILE,
            old: files.mcp.clone(),
            new: Some(new),
        });
    }
    if let Some(new) = with_permission(files.permissions.as_deref())? {
        changes.push(Change {
            file: PERMISSIONS_FILE,
            old: files.permissions.clone(),
            new: Some(new),
        });
    }
    let skill = roamgate_base::assets::REVIEW_SKILL_MD;
    if files.skill.as_deref() != Some(skill) {
        changes.push(Change {
            file: SKILL_FILE,
            old: files.skill.clone(),
            new: Some(skill.to_owned()),
        });
    }
    if let Some(new) = with_rules(files.rules.as_deref()) {
        changes.push(Change {
            file: RULES_FILE,
            old: files.rules.clone(),
            new: Some(new),
        });
    }
    Ok(changes)
}

/// The changes that take it out again: only what it wrote.
pub fn uninstall_changes(files: &Files) -> Vec<Change> {
    let mut changes = Vec::new();
    // A file left with nothing in it goes, as install made it.
    let kept = |text: String| (!text.trim().is_empty()).then_some(text);
    if let Some(new) = without_server(files.mcp.as_deref()) {
        changes.push(Change {
            file: MCP_FILE,
            old: files.mcp.clone(),
            new: kept(new),
        });
    }
    if let Some(new) = without_permission(files.permissions.as_deref()) {
        changes.push(Change {
            file: PERMISSIONS_FILE,
            old: files.permissions.clone(),
            new: kept(new),
        });
    }
    // The skill only while it is Roamgate's (any version of it).
    if files
        .skill
        .as_deref()
        .is_some_and(|text| text.contains("name: roamgate-review"))
    {
        changes.push(Change {
            file: SKILL_FILE,
            old: files.skill.clone(),
            new: None,
        });
    }
    if let Some(new) = without_rules(files.rules.as_deref()) {
        changes.push(Change {
            file: RULES_FILE,
            old: files.rules.clone(),
            new: kept(new),
        });
    }
    changes
}

/// The state the Integrations row shows: maki found and its version
/// (`version`: None when it was not found), the server in `mcp.toml`, the
/// whole integration as this version writes it, the permission rule.
pub fn state(version: Option<&str>, files: &Files, home: &Path, reason: Option<String>) -> Value {
    let installed = has_server(files.mcp.as_deref());
    let current = installed
        && server_current(files.mcp.as_deref(), home)
        && files.skill.as_deref() == Some(roamgate_base::assets::REVIEW_SKILL_MD)
        && rules_state(files.rules.as_deref()).1;
    let mut out = Map::new();
    out.insert("available".into(), json!(version.is_some()));
    out.insert("installed".into(), json!(installed));
    out.insert("current".into(), json!(current));
    out.insert(
        "permission".into(),
        json!(has_permission(files.permissions.as_deref())),
    );
    if let Some(version) = version.and_then(semver_of) {
        out.insert("maki_version".into(), json!(version));
    }
    let reason = reason.or_else(|| {
        version
            .is_none()
            .then(|| "maki was not found on this host".to_owned())
    });
    if let Some(reason) = reason {
        out.insert("reason".into(), json!(reason));
    }
    Value::Object(out)
}

/// The state on a host where the integration cannot be installed.
pub fn unavailable(reason: &str) -> Value {
    json!({
        "available": false,
        "reason": reason,
        "installed": false,
        "current": false,
        "permission": false,
    })
}

/// `maki 0.4.5` -> `0.4.5`.
fn semver_of(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|word| {
            let parts: Vec<&str> = word.split('.').collect();
            parts.len() >= 3 && parts[..3].iter().all(|part| part.parse::<u64>().is_ok())
        })
        .map(str::to_owned)
}

/// A POSIX shell script that finds maki on the host (PATH, else its usual
/// places) and prints it and its version.
pub fn host_script() -> String {
    [
        "m=\"$(command -v maki 2>/dev/null || true)\"",
        "if [ -z \"$m\" ]; then for p in \"$HOME/.local/bin/maki\" \"$HOME/.cargo/bin/maki\" /opt/homebrew/bin/maki /usr/local/bin/maki; do if [ -x \"$p\" ]; then m=\"$p\"; break; fi; done; fi",
        "echo \"ROAMGATE_MAKI=$m\"",
        "if [ -n \"$m\" ]; then echo \"ROAMGATE_VERSION=$(\"$m\" --version 2>/dev/null | head -n 1)\"; fi",
    ]
    .join("\n")
}

/// What the host script printed: maki's version line (`Some("")` when it
/// is there but said none), None without maki.
pub fn parse_host_output(output: &str) -> Option<String> {
    let field = |name: &str| {
        output
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(|value| value.trim().to_owned())
    };
    field("ROAMGATE_MAKI=").filter(|path| !path.is_empty())?;
    Some(field("ROAMGATE_VERSION=").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/me";

    #[test]
    fn the_directory_is_maki_s_xdg_one() {
        let home = Path::new(HOME);
        let own = home.join(".config").join("maki");
        // An absolute directory of this platform's.
        let xdg = if cfg!(windows) { "C:\\xdg" } else { "/xdg" };
        assert_eq!(config_dir(home, None), own);
        assert_eq!(config_dir(home, Some(xdg)), Path::new(xdg).join("maki"));
        assert_eq!(config_dir(home, Some("relative")), own);
    }

    #[test]
    fn the_server_comes_and_goes_with_the_user_s_servers_kept() {
        let home = Path::new(HOME);
        let mine = "# my servers\n[mcp.github]\ncommand = [\"gh\", \"mcp-server\"] # gh\n\ndefer_tools = 3\n";
        assert!(!has_server(Some(mine)));
        let added = with_server(Some(mine), home).unwrap().unwrap();
        assert!(added.starts_with(mine.trim_end_matches('\n')));
        // The client's path as TOML quotes it (a literal string where it
        // has a Windows backslash).
        let client = toml_edit::Value::from(server_command(home)[0].as_str()).to_string();
        assert!(added.contains(&format!(
            "[mcp.roamgate]\ncommand = [{client}, \"mcp\", \"--agent\", \"maki\"]\nenvironment = {{ ROAMGATE_MCP_RULES = \"1\" }}\nalways_load = true\n"
        )));
        assert!(has_server(Some(&added)) && server_current(Some(&added), home));
        assert!(!server_current(Some(&added), Path::new("/home/you")));
        assert_eq!(with_server(Some(&added), home).unwrap(), None);
        assert_eq!(without_server(Some(&added)).unwrap(), mine);
        assert_eq!(without_server(Some(mine)), None);
        // From nothing, and back to nothing.
        let fresh = with_server(None, home).unwrap().unwrap();
        assert!(fresh.starts_with("[mcp.roamgate]\n"));
        assert_eq!(without_server(Some(&fresh)).unwrap(), "");
        // A turned-off server is turned on again.
        let off = added.replace("always_load = true", "always_load = true\nenabled = false");
        assert!(!server_current(Some(&off), home));
        assert!(server_current(
            Some(&with_server(Some(&off), home).unwrap().unwrap()),
            home
        ));
        assert!(with_server(Some("[mcp"), home).is_err());
    }

    #[test]
    fn the_permission_comes_and_goes_with_every_other_rule_kept() {
        let mine = "[bash]\nallow = [\"cargo *\"]\n\n[mcp.roamgate]\ndeny = [\"work_done\"]\n";
        assert!(!has_permission(Some(mine)));
        let added = with_permission(Some(mine)).unwrap().unwrap();
        assert!(has_permission(Some(&added)));
        assert!(added.contains("deny = [\"work_done\"]\ndefault = \"allow\"\n"));
        assert_eq!(without_permission(Some(&added)).unwrap(), mine);
        let fresh = with_permission(None).unwrap().unwrap();
        assert_eq!(fresh, "[mcp.roamgate]\ndefault = \"allow\"\n");
        assert_eq!(without_permission(Some(&fresh)).unwrap(), "");
        assert_eq!(with_permission(Some(&fresh)).unwrap(), None);
        assert_eq!(without_permission(Some(mine)), None);
    }

    #[test]
    fn the_rules_are_one_block_among_the_user_s() {
        let block = rules_block();
        assert!(block.starts_with(RULES_BEGIN) && block.ends_with(&format!("{RULES_END}\n")));
        assert!(block.contains("roamgate__review_reply"));
        let mine = "# My rules\n\nBe brief.\n";
        let added = with_rules(Some(mine)).unwrap();
        assert_eq!(added, format!("{mine}\n{block}"));
        assert_eq!(rules_state(Some(&added)), (true, true));
        assert_eq!(with_rules(Some(&added)), None);
        assert_eq!(without_rules(Some(&added)).unwrap(), mine);
        // An older block is replaced where it is.
        let old = format!("{mine}\n{RULES_BEGIN}\nold\n{RULES_END}\nAfter.\n");
        assert_eq!(rules_state(Some(&old)), (true, false));
        assert_eq!(
            with_rules(Some(&old)).unwrap(),
            format!("{mine}\n{block}After.\n")
        );
        assert_eq!(
            without_rules(Some(&old)).unwrap(),
            format!("{mine}After.\n")
        );
        assert_eq!(with_rules(None).unwrap(), block);
        assert_eq!(without_rules(Some(&block)).unwrap(), "");
        assert_eq!(without_rules(Some(mine)), None);
    }

    #[test]
    fn installs_and_uninstalls_only_what_it_wrote() {
        let home = Path::new(HOME);
        let mut files = Files {
            permissions: Some("[bash]\nallow = [\"ls *\"]\n".into()),
            rules: Some("Mine.\n".into()),
            ..Files::default()
        };
        let before = state(Some("maki 0.4.5"), &files, home, None);
        assert_eq!(
            before,
            json!({"available": true, "installed": false, "current": false,
                   "permission": false, "maki_version": "0.4.5"})
        );
        let changes = install_changes(&files, home).unwrap();
        let names: Vec<&str> = changes.iter().map(|change| change.file).collect();
        assert_eq!(names, [MCP_FILE, PERMISSIONS_FILE, SKILL_FILE, RULES_FILE]);
        for change in &changes {
            let slot = match change.file {
                MCP_FILE => &mut files.mcp,
                PERMISSIONS_FILE => &mut files.permissions,
                SKILL_FILE => &mut files.skill,
                _ => &mut files.rules,
            };
            assert_eq!(*slot, change.old);
            *slot = change.new.clone();
        }
        assert_eq!(
            state(Some("maki 0.4.5"), &files, home, None),
            json!({"available": true, "installed": true, "current": true,
                   "permission": true, "maki_version": "0.4.5"})
        );
        assert!(install_changes(&files, home).unwrap().is_empty());
        let out = uninstall_changes(&files);
        let after: Vec<(&str, Option<&str>)> = out
            .iter()
            .map(|change| (change.file, change.new.as_deref()))
            .collect();
        assert_eq!(
            after,
            [
                (MCP_FILE, None),
                (PERMISSIONS_FILE, Some("[bash]\nallow = [\"ls *\"]\n")),
                (SKILL_FILE, None),
                (RULES_FILE, Some("Mine.\n")),
            ]
        );
        assert_eq!(
            state(None, &Files::default(), home, None)["reason"],
            "maki was not found on this host"
        );
    }

    #[test]
    fn reads_the_host_script_s_output() {
        assert_eq!(
            parse_host_output("ROAMGATE_MAKI=/usr/local/bin/maki\nROAMGATE_VERSION=maki 0.4.5\n")
                .as_deref(),
            Some("maki 0.4.5")
        );
        assert_eq!(parse_host_output("ROAMGATE_MAKI=\n"), None);
        assert_eq!(semver_of("maki 0.4.5").as_deref(), Some("0.4.5"));
        assert!(host_script().contains("command -v maki"));
    }
}
