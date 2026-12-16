//! The node's service on its host: the launchd agent (macOS) and the
//! systemd user unit (Linux) that run `roamgate node --listen`, the text
//! each is written with, and what a run reads back of an installed one.
//!
//! The layout on the host (nothing else is touched):
//!
//! ```text
//! ~/.local/share/roamgate-node/versions/<name>/{roamgate,public/,.built-from}
//! ~/.local/share/roamgate-node/bin -> versions/<name>   (one symlink)
//! ~/.local/share/roamgate-node/previous   the version before the last switch
//! ~/.local/share/roamgate-node/roamgate-node   the host-side helper
//! ~/.local/share/roamgate-node/data/      the node's data
//! ~/.config/roamgate-node/                the node's config (auth-token,
//!                                         session-secret.json, page.json)
//! ~/Library/LaunchAgents/dev.roamgate.node.plist   (macOS)
//! ~/.config/systemd/user/roamgate-node.service     (Linux)
//! ```

/// The launchd label.
pub const LAUNCHD_LABEL: &str = "dev.roamgate.node";
/// The systemd user unit.
pub const SYSTEMD_UNIT: &str = "roamgate-node.service";

/// The install directory, under the host's HOME.
pub const ROOT: &str = ".local/share/roamgate-node";
/// The node's config directory, under the host's HOME.
pub const CONFIG: &str = ".config/roamgate-node";

/// What runs on the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitSpec {
    /// The host's HOME (launchd takes no `~`).
    pub home_dir: String,
    pub port: u16,
    /// The home's origin (`--home`).
    pub home: String,
    /// The node page's origin (`--public-origin`).
    pub public_origin: String,
}

/// The host's operating system, as the node runs on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOs {
    Macos,
    Linux,
}

impl HostOs {
    /// The unit's path under the host's HOME.
    pub fn unit_path(self) -> String {
        match self {
            Self::Macos => format!("Library/LaunchAgents/{LAUNCHD_LABEL}.plist"),
            Self::Linux => format!(".config/systemd/user/{SYSTEMD_UNIT}"),
        }
    }

    /// The unit's text.
    pub fn unit(self, spec: &UnitSpec) -> String {
        match self {
            Self::Macos => plist(spec),
            Self::Linux => systemd_unit(spec),
        }
    }

    /// The name in update packages (`darwin-arm64`).
    pub fn package_os(self) -> &'static str {
        match self {
            Self::Macos => "darwin",
            Self::Linux => "linux",
        }
    }
}

/// The launchd agent: the same keys as the desktop's first deploy script,
/// so a node installed by hand is recognised.
pub fn plist(spec: &UnitSpec) -> String {
    let home = &spec.home_dir;
    let port = spec.port;
    let home_origin = &spec.home;
    let public = &spec.public_origin;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `roamgate setup node` on the home: the Roamgate node. -->
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LAUNCHD_LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{home}/{ROOT}/bin/roamgate</string>
		<string>node</string>
		<string>--listen</string>
		<string>127.0.0.1:{port}</string>
		<string>--home</string>
		<string>{home_origin}</string>
		<string>--public-origin</string>
		<string>{public}</string>
	</array>
	<key>EnvironmentVariables</key>
	<dict>
		<key>PATH</key>
		<string>{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
		<key>LANG</key>
		<string>en_US.UTF-8</string>
		<key>ROAMGATE_NODE_CONFIG_DIR</key>
		<string>{home}/{CONFIG}</string>
		<key>ROAMGATE_NODE_DATA_DIR</key>
		<string>{home}/{ROOT}/data</string>
		<key>PUBLIC_DIR</key>
		<string>{home}/{ROOT}/bin/public</string>
		<key>ROAMGATE_DISABLE_UPDATE_CHECK</key>
		<string>1</string>
	</dict>
	<key>WorkingDirectory</key>
	<string>{home}/{ROOT}</string>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>10</integer>
	<!-- Light, but not Background: Background throttles I/O and coalesces
	     timers, which terminals feel. -->
	<key>ProcessType</key>
	<string>Standard</string>
	<key>Nice</key>
	<integer>5</integer>
	<key>StandardOutPath</key>
	<string>{home}/Library/Logs/roamgate-node.log</string>
	<key>StandardErrorPath</key>
	<string>{home}/Library/Logs/roamgate-node.log</string>
</dict>
</plist>
"#
    )
}

/// The systemd user unit.
pub fn systemd_unit(spec: &UnitSpec) -> String {
    let port = spec.port;
    let home_origin = &spec.home;
    let public = &spec.public_origin;
    format!(
        "# Written by `roamgate setup node` on the home: the Roamgate node.
[Unit]
Description=Roamgate node
After=network-online.target

[Service]
Type=simple
ExecStart=%h/{ROOT}/bin/roamgate node --listen 127.0.0.1:{port} --home {home_origin} --public-origin {public}
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
Environment=LANG=C.UTF-8
Environment=ROAMGATE_NODE_CONFIG_DIR=%h/{CONFIG}
Environment=ROAMGATE_NODE_DATA_DIR=%h/{ROOT}/data
Environment=PUBLIC_DIR=%h/{ROOT}/bin/public
Environment=ROAMGATE_DISABLE_UPDATE_CHECK=1
WorkingDirectory=%h/{ROOT}
Restart=always
RestartSec=10
Nice=5

[Install]
WantedBy=default.target
"
    )
}

/// The text without its comments (`<!-- -->` in a plist, `#` lines in a
/// unit) and blank lines: what the service manager loads. Two units equal
/// here need no reload.
pub fn loaded_part(os: HostOs, text: &str) -> String {
    let mut out = String::new();
    match os {
        HostOs::Macos => {
            let mut rest = text;
            while let Some(start) = rest.find("<!--") {
                out.push_str(&rest[..start]);
                rest = match rest[start..].find("-->") {
                    Some(end) => &rest[start + end + 3..],
                    None => "",
                };
            }
            out.push_str(rest);
        }
        HostOs::Linux => {
            for line in text.lines() {
                if !line.trim_start().starts_with(['#', ';']) {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What an installed unit runs: its `--listen` port, `--home` and
/// `--public-origin`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledUnit {
    pub port: Option<u16>,
    pub home: Option<String>,
    pub public_origin: Option<String>,
}

/// Reads them back from a unit's text (either kind).
pub fn read_unit(text: &str) -> InstalledUnit {
    // The words of the program's arguments: a plist's <string>s, or the
    // unit's ExecStart.
    let words: Vec<String> = if text.contains("<plist") {
        let mut words = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("<string>") {
            let after = &rest[start + 8..];
            let Some(end) = after.find("</string>") else {
                break;
            };
            words.push(after[..end].trim().to_owned());
            rest = &after[end..];
        }
        words
    } else {
        text.lines()
            .find_map(|line| line.trim().strip_prefix("ExecStart="))
            .map(|line| line.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let after = |flag: &str| {
        words
            .iter()
            .position(|word| word == flag)
            .and_then(|index| words.get(index + 1))
            .cloned()
    };
    InstalledUnit {
        port: after("--listen")
            .and_then(|listen| listen.rsplit_once(':').map(|(_, port)| port.to_owned()))
            .and_then(|port| port.parse().ok()),
        home: after("--home"),
        public_origin: after("--public-origin"),
    }
}

/// The host-side helper beside the versions (never on PATH): status,
/// versions, rollback, restart and remove, for launchd and systemd alike.
pub const HELPER: &str = r#"#!/bin/sh
# roamgate-node: this machine's Roamgate node, as `roamgate setup node`
# installed it from the home.
#   roamgate-node status              current version, service state, healthz
#   roamgate-node versions            installed versions
#   roamgate-node rollback [<ver>]    switch bin to the previous (or <ver>) and restart
#   roamgate-node restart             restart the service
set -eu
ROOT=$HOME/.local/share/roamgate-node
LABEL=dev.roamgate.node
UNIT=roamgate-node.service
current() { readlink "$ROOT/bin" 2>/dev/null | sed 's|^versions/||'; }
port() {
    p=$(sed -n 's/.*--listen[^0-9]*127\.0\.0\.1:\([0-9]*\).*/\1/p' "$HOME/Library/LaunchAgents/$LABEL.plist" "$HOME/.config/systemd/user/$UNIT" 2>/dev/null | head -n1)
    [ -n "$p" ] || p=$(sed -n '/--listen/{n;s/.*127\.0\.0\.1:\([0-9]*\).*/\1/p;}' "$HOME/Library/LaunchAgents/$LABEL.plist" 2>/dev/null | head -n1)
    echo "${p:-8787}"
}
restart() {
    if [ "$(uname -s)" = Darwin ]; then
        launchctl kickstart -k "gui/$(id -u)/$LABEL"
    else
        systemctl --user restart "$UNIT"
    fi
}
healthz() {
    i=0
    while [ $i -lt 30 ]; do
        [ "$(curl -s -m 3 "http://127.0.0.1:$(port)/healthz")" = Ok ] && { echo "healthz Ok"; return 0; }
        sleep 1; i=$((i + 1))
    done
    echo "healthz did not answer Ok within 30 s" >&2
    return 1
}
case ${1:-status} in
status)
    echo "version: $(current) ($("$ROOT/bin/roamgate" --version 2>/dev/null || echo 'no binary'))"
    echo "previous: $(cat "$ROOT/previous" 2>/dev/null || echo none)"
    if [ "$(uname -s)" = Darwin ]; then
        launchctl print "gui/$(id -u)/$LABEL" 2>/dev/null | grep -E '^\s*(state|pid|last exit code) =' || echo "agent: not loaded"
    else
        echo "service: $(systemctl --user is-active "$UNIT" 2>/dev/null || true)"
    fi
    echo "healthz: $(curl -s -m 3 "http://127.0.0.1:$(port)/healthz" || echo down)"
    ;;
versions) ls -1t "$ROOT/versions" | sed "s/^$(current)\$/& (current)/" ;;
rollback)
    to=${2:-$(cat "$ROOT/previous" 2>/dev/null || true)}
    [ -n "$to" ] || { echo "no previous version recorded: roamgate-node rollback <version>" >&2; exit 1; }
    [ -x "$ROOT/versions/$to/roamgate" ] || { echo "no version $to in $ROOT/versions" >&2; exit 1; }
    cur=$(current)
    ln -s "versions/$to" "$ROOT/bin.new"
    mv -fh "$ROOT/bin.new" "$ROOT/bin" 2>/dev/null || mv -fT "$ROOT/bin.new" "$ROOT/bin"
    [ -z "$cur" ] || [ "$cur" = "$to" ] || echo "$cur" > "$ROOT/previous"
    echo "bin -> versions/$to (was ${cur:-none})"
    restart; healthz
    ;;
restart) restart; healthz ;;
*) sed -n '2,8p' "$0"; exit 2 ;;
esac
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> UnitSpec {
        UnitSpec {
            home_dir: "/Users/ada".into(),
            port: 8787,
            home: "https://home.example.ts.net".into(),
            public_origin: "https://mac.example.ts.net".into(),
        }
    }

    #[test]
    fn the_plist_runs_the_node_page() {
        let text = plist(&spec());
        assert!(
            text.contains("<string>/Users/ada/.local/share/roamgate-node/bin/roamgate</string>")
        );
        assert!(text.contains("<string>127.0.0.1:8787</string>"));
        assert!(text.contains("<string>/Users/ada/.config/roamgate-node</string>"));
        assert!(!text.contains('~'));
        assert_eq!(
            read_unit(&text),
            InstalledUnit {
                port: Some(8787),
                home: Some("https://home.example.ts.net".into()),
                public_origin: Some("https://mac.example.ts.net".into()),
            }
        );
    }

    #[test]
    fn the_systemd_unit_runs_the_node_page() {
        let text = systemd_unit(&UnitSpec {
            port: 9000,
            ..spec()
        });
        assert!(text.contains(
            "ExecStart=%h/.local/share/roamgate-node/bin/roamgate node --listen 127.0.0.1:9000 --home https://home.example.ts.net --public-origin https://mac.example.ts.net\n"
        ));
        assert!(text.contains("WantedBy=default.target"));
        assert_eq!(read_unit(&text).port, Some(9000));
        assert_eq!(
            HostOs::Linux.unit_path(),
            ".config/systemd/user/roamgate-node.service"
        );
    }

    /// The plist the first deploy script wrote (its comment differs): what
    /// launchd loads is the same, so no reload.
    #[test]
    fn a_hand_installed_plist_is_recognised() {
        let ours = plist(&spec());
        let theirs = ours.replace(
            "<!-- Written by `roamgate setup node` on the home: the Roamgate node. -->",
            "<!-- Written by the desktop's tools/deploy-mac-node.sh: the Roamgate Mac node. -->",
        );
        assert_ne!(ours, theirs);
        assert_eq!(
            loaded_part(HostOs::Macos, &ours),
            loaded_part(HostOs::Macos, &theirs)
        );
        let moved = plist(&UnitSpec {
            public_origin: "https://other.example.ts.net".into(),
            ..spec()
        });
        assert_ne!(
            loaded_part(HostOs::Macos, &ours),
            loaded_part(HostOs::Macos, &moved)
        );
    }

    #[test]
    fn a_unit_s_comments_are_not_what_it_loads() {
        let ours = systemd_unit(&spec());
        let edited = format!("# a note\n{ours}\n\n");
        assert_eq!(
            loaded_part(HostOs::Linux, &ours),
            loaded_part(HostOs::Linux, &edited)
        );
    }
}
