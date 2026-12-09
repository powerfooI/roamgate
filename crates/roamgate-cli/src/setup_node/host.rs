//! The node's host, reached over SSH: the scripts each step runs there
//! (POSIX `sh`, macOS and Linux alike) and what they print back.

use std::collections::BTreeMap;
use std::time::Duration;

use roamgate_exec::quote::shell_quote;

use super::units::{CONFIG, HostOs, LAUNCHD_LABEL, ROOT, SYSTEMD_UNIT};
use crate::BoxFuture;
use crate::update::Ran;

/// A host the flow runs scripts on.
pub trait Host: Send + Sync {
    /// The SSH destination (for messages and the node link).
    fn destination(&self) -> &str;
    /// Runs `script` with `sh` on the host, `stdin` fed to it.
    fn run(
        &self,
        script: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> BoxFuture<Result<Ran, String>>;
}

/// The real host: `ssh -o BatchMode=yes <destination> sh -c '<script>'`.
pub struct SshHost {
    pub destination: String,
    pub runner: roamgate_exec::process::ProcessRunner,
}

impl Host for SshHost {
    fn destination(&self) -> &str {
        &self.destination
    }

    fn run(
        &self,
        script: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> BoxFuture<Result<Ran, String>> {
        let mut command = roamgate_exec::process::Command::new([
            "ssh".to_owned(),
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "ConnectTimeout=10".into(),
            "--".into(),
            self.destination.clone(),
            format!("sh -c {}", shell_quote(&script)),
        ])
        .timeout(timeout);
        if let Some(stdin) = stdin {
            command = command.stdin(stdin);
        }
        let runner = self.runner.clone();
        Box::pin(async move {
            let output = runner
                .run(&command)
                .await
                .map_err(|error| error.to_string())?;
            Ok(Ran {
                code: output.code,
                stdout: output.stdout_text(),
                stderr: output.stderr_text(),
            })
        })
    }
}

/// What a script printed, `key=value` per line.
pub fn key_values(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect()
}

/// The script that says what the host is and what of the node it has.
pub fn detect_script() -> String {
    format!(
        r#"R="$HOME/{ROOT}"
os=$(uname -s 2>/dev/null || echo unknown)
echo "os=$os"
echo "arch=$(uname -m 2>/dev/null)"
echo "home=$HOME"
libc=gnu
if [ "$os" = Linux ] && ldd --version 2>&1 | grep -qi musl; then libc=musl; fi
echo "libc=$libc"
echo "current=$(readlink "$R/bin" 2>/dev/null | sed 's|^versions/||')"
echo "previous=$(cat "$R/previous" 2>/dev/null)"
if [ -x "$R/bin/roamgate" ]; then echo "installed_version=$("$R/bin/roamgate" --version 2>/dev/null | head -n1)"; fi
for name in auth-token session-secret.json; do [ -f "$HOME/{CONFIG}/$name" ] && echo "config_$name=1"; done
if [ "$os" = Darwin ]; then
    unit="$HOME/Library/LaunchAgents/{LAUNCHD_LABEL}.plist"
    launchctl print "gui/$(id -u)/{LAUNCHD_LABEL}" >/dev/null 2>&1 && echo "loaded=1"
else
    unit="$HOME/.config/systemd/user/{SYSTEMD_UNIT}"
    command -v systemctl >/dev/null 2>&1 && echo "systemd=1"
    systemctl --user is-active --quiet {SYSTEMD_UNIT} 2>/dev/null && echo "loaded=1"
    command -v loginctl >/dev/null 2>&1 && echo "linger=$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null)"
fi
[ -f "$unit" ] && echo "unit_b64=$(base64 < "$unit" | tr -d '\n')"
ts=$(command -v tailscale 2>/dev/null)
[ -z "$ts" ] && [ -x /Applications/Tailscale.app/Contents/MacOS/Tailscale ] && ts=/Applications/Tailscale.app/Contents/MacOS/Tailscale
if [ -n "$ts" ]; then
    echo "tailscale=$ts"
    # A tailscaled that is not running makes the CLI wait: 4 s at most,
    # and its serve status is not asked then.
    T=
    command -v timeout >/dev/null 2>&1 && T="timeout 4"
    dns=$($T "$ts" status --json 2>/dev/null | sed -n 's/.*"DNSName": *"\([^"]*\)".*/\1/p' | head -n1)
    echo "tailscale_dns=$dns"
    [ -n "$dns" ] && echo "tailscale_serve_b64=$($T "$ts" serve status --json 2>/dev/null | base64 | tr -d '\n')"
fi
command -v curl >/dev/null 2>&1 && echo "curl=1"
true
"#
    )
}

/// What [`detect_script`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detected {
    pub os: Option<HostOs>,
    /// `uname -s` as given (for the refusal of another system).
    pub os_name: String,
    /// The package's arch (`arm64`, `x64`), None for another one.
    pub arch: Option<&'static str>,
    pub arch_name: String,
    pub musl: bool,
    pub home: String,
    /// The version `bin` points at, and the one before it.
    pub current: Option<String>,
    pub previous: Option<String>,
    pub installed_version: Option<String>,
    pub config_seeded: bool,
    pub unit: Option<String>,
    pub loaded: bool,
    pub systemd: bool,
    pub linger: Option<bool>,
    pub tailscale: Option<String>,
    pub tailscale_dns: Option<String>,
    pub tailscale_serve: Option<serde_json::Value>,
    pub curl: bool,
}

impl Detected {
    /// The update package's platform of the host (`darwin-arm64`,
    /// `linux-x64-musl`).
    pub fn platform(&self) -> Option<String> {
        let os = self.os?;
        let arch = self.arch?;
        let musl = if self.musl && os == HostOs::Linux {
            "-musl"
        } else {
            ""
        };
        Some(format!("{}-{arch}{musl}", os.package_os()))
    }

    /// The origin `tailscale serve` already gives the node's port, if it
    /// does.
    pub fn tailscale_origin_for(&self, port: u16) -> Option<String> {
        let serve = self.tailscale_serve.as_ref()?;
        let web = serve.get("Web")?.as_object()?;
        let targets = [
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
            format!("127.0.0.1:{port}"),
            format!("localhost:{port}"),
        ];
        for (host_port, entry) in web {
            let Some(handlers) = entry.get("Handlers").and_then(|value| value.as_object()) else {
                continue;
            };
            let proxies = handlers.get("/").and_then(|handler| handler.get("Proxy"));
            let Some(proxy) = proxies.and_then(|value| value.as_str()) else {
                continue;
            };
            if targets
                .iter()
                .any(|target| proxy.trim_end_matches('/') == target)
            {
                let host = host_port.strip_suffix(":443").unwrap_or(host_port);
                return Some(format!("https://{}", host.to_ascii_lowercase()));
            }
        }
        None
    }
}

fn some(value: Option<&String>) -> Option<String> {
    value.filter(|value| !value.is_empty()).cloned()
}

fn decode_b64(text: Option<&String>) -> Option<String> {
    use base64::Engine as _;
    let text = some(text)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.as_bytes())
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// Reads [`detect_script`]'s output.
pub fn parse_detected(text: &str) -> Detected {
    let values = key_values(text);
    let os_name = values.get("os").cloned().unwrap_or_default();
    let arch_name = values.get("arch").cloned().unwrap_or_default();
    Detected {
        os: match os_name.as_str() {
            "Darwin" => Some(HostOs::Macos),
            "Linux" => Some(HostOs::Linux),
            _ => None,
        },
        arch: match arch_name.as_str() {
            "arm64" | "aarch64" => Some("arm64"),
            "x86_64" | "amd64" => Some("x64"),
            _ => None,
        },
        os_name,
        arch_name,
        musl: values.get("libc").map(String::as_str) == Some("musl"),
        home: values.get("home").cloned().unwrap_or_default(),
        current: some(values.get("current")),
        previous: some(values.get("previous")),
        installed_version: some(values.get("installed_version")),
        config_seeded: values.contains_key("config_auth-token")
            && values.contains_key("config_session-secret.json"),
        unit: decode_b64(values.get("unit_b64")),
        loaded: values.contains_key("loaded"),
        systemd: values.contains_key("systemd"),
        linger: values.get("linger").and_then(|value| match value.as_str() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }),
        tailscale: some(values.get("tailscale")),
        tailscale_dns: some(values.get("tailscale_dns"))
            .map(|name| name.trim_end_matches('.').to_ascii_lowercase()),
        tailscale_serve: decode_b64(values.get("tailscale_serve_b64"))
            .and_then(|text| serde_json::from_str(&text).ok()),
        curl: values.contains_key("curl"),
    }
}

/// Whether a failed run looks like a Windows host (no POSIX `sh`).
pub fn looks_like_windows(ran: &Ran) -> bool {
    let text = format!("{}\n{}", ran.stdout, ran.stderr).to_ascii_lowercase();
    text.contains("is not recognized as an internal or external command")
        || text.contains("is not recognized as the name of a cmdlet")
        || text.contains("mingw")
        || text.contains("msys_nt")
        || text.contains("cygwin_nt")
        || text.contains("windows_nt")
}

/// A name that is safe in the host's paths (a version directory).
pub fn valid_version_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

/// Unpacks the tar on stdin as `versions/<name>` (complete before it gets
/// its name), and checks the binary runs.
pub fn install_script(name: &str) -> String {
    format!(
        r#"set -e
V="$HOME/{ROOT}/versions"
N={name}
mkdir -p "$V" "$HOME/{ROOT}/data"
rm -rf "$V/$N.tmp"
mkdir "$V/$N.tmp"
tar -xf - -C "$V/$N.tmp"
chmod 755 "$V/$N.tmp/roamgate"
"$V/$N.tmp/roamgate" --version >/dev/null
rm -rf "$V/$N"
mv "$V/$N.tmp" "$V/$N"
"#,
        name = shell_quote(name)
    )
}

/// Points `bin` at `versions/<name>` in one rename; prints the version it
/// pointed at before (recorded as `previous` when it differs).
pub fn switch_script(name: &str) -> String {
    format!(
        r#"set -e
R="$HOME/{ROOT}"
N={name}
[ -x "$R/versions/$N/roamgate" ] || {{ echo "no version $N in $R/versions" >&2; exit 1; }}
cur=$(readlink "$R/bin" 2>/dev/null | sed 's|^versions/||' || true)
rm -f "$R/bin.new"
ln -s "versions/$N" "$R/bin.new"
mv -fh "$R/bin.new" "$R/bin" 2>/dev/null || mv -fT "$R/bin.new" "$R/bin"
if [ -n "$cur" ] && [ "$cur" != "$N" ]; then echo "$cur" > "$R/previous"; fi
echo "$cur"
"#,
        name = shell_quote(name)
    )
}

/// Deletes the versions beyond the `keep` newest, besides the current and
/// previous ones; prints what it deleted.
pub fn prune_script(keep: usize) -> String {
    format!(
        r#"R="$HOME/{ROOT}"
cur=$(readlink "$R/bin" 2>/dev/null | sed 's|^versions/||')
prev=$(cat "$R/previous" 2>/dev/null || true)
[ -d "$R/versions" ] || exit 0
ls -1t "$R/versions" | grep -vx -e "$cur" -e "$prev" | grep -v '\.tmp$' | tail -n +{start} | while read -r v; do rm -rf "$R/versions/$v"; echo "$v"; done
true
"#,
        start = keep + 1
    )
}

/// Writes the host-side helper; prints `same` or `changed`.
pub fn helper_script() -> String {
    format!(
        r#"set -e
R="$HOME/{ROOT}"
mkdir -p "$R"
cat > "$R/roamgate-node.new"
chmod 755 "$R/roamgate-node.new"
if cmp -s "$R/roamgate-node.new" "$R/roamgate-node"; then rm -f "$R/roamgate-node.new"; echo same; else mv -f "$R/roamgate-node.new" "$R/roamgate-node"; echo changed; fi
"#
    )
}

/// Copies the home's secrets (a tar on stdin) into the node's config, once:
/// files already there are kept.
pub fn seed_config_script() -> String {
    format!(
        r#"set -e
umask 077
C="$HOME/{CONFIG}"
mkdir -p "$C"
chmod 700 "$C"
T=$(mktemp -d "$C/.seed.XXXXXX")
tar -xf - -C "$T"
for f in auth-token session-secret.json; do
    if [ -f "$T/$f" ] && [ ! -e "$C/$f" ]; then mv "$T/$f" "$C/$f"; chmod 600 "$C/$f"; echo "copied $f"; fi
done
rm -rf "$T"
"#
    )
}

/// Writes the unit from stdin (checked with plutil on macOS).
pub fn write_unit_script(os: HostOs) -> String {
    let path = os.unit_path();
    let lint = match os {
        HostOs::Macos => {
            r#"if command -v plutil >/dev/null 2>&1; then plutil -lint -s "$P.new"; fi"#
        }
        HostOs::Linux => "true",
    };
    format!(
        r#"set -e
P="$HOME/{path}"
mkdir -p "$(dirname "$P")"
cat > "$P.new"
{lint}
mv -f "$P.new" "$P"
"#
    )
}

/// Loads the unit, or reloads it (`reload`: its text changed), or restarts
/// it (`restart`: the binary changed); prints what it did.
pub fn load_script(os: HostOs, reload: bool, restart: bool) -> String {
    let reload = if reload { 1 } else { 0 };
    let restart = if restart { 1 } else { 0 };
    match os {
        HostOs::Macos => format!(
            r#"D="gui/$(id -u)"
L={LAUNCHD_LABEL}
P="$HOME/Library/LaunchAgents/$L.plist"
mkdir -p "$HOME/Library/Logs"
if launchctl print "$D/$L" >/dev/null 2>&1; then
    if [ {reload} = 1 ]; then
        launchctl bootout "$D/$L" 2>/dev/null || true
        i=0
        while [ $i -lt 20 ] && launchctl print "$D/$L" >/dev/null 2>&1; do sleep 0.5; i=$((i + 1)); done
        launchctl bootstrap "$D" "$P" && echo reloaded
    elif [ {restart} = 1 ]; then
        launchctl kickstart -k "$D/$L" && echo restarted
    else
        echo running
    fi
else
    launchctl bootstrap "$D" "$P" && echo started
fi
"#
        ),
        HostOs::Linux => format!(
            r#"set -e
U={SYSTEMD_UNIT}
systemctl --user daemon-reload
systemctl --user enable "$U" >/dev/null 2>&1 || systemctl --user enable "$U"
if systemctl --user is-active --quiet "$U"; then
    if [ {reload} = 1 ] || [ {restart} = 1 ]; then
        systemctl --user restart "$U" && echo restarted
    else
        echo running
    fi
else
    systemctl --user start "$U" && echo started
fi
"#
        ),
    }
}

/// Restarts the service (after a rollback).
pub fn restart_script(os: HostOs) -> String {
    match os {
        HostOs::Macos => format!(r#"launchctl kickstart -k "gui/$(id -u)/{LAUNCHD_LABEL}""#),
        HostOs::Linux => format!("systemctl --user restart {SYSTEMD_UNIT}"),
    }
}

/// Stops and deletes the unit.
pub fn unload_script(os: HostOs) -> String {
    let path = os.unit_path();
    match os {
        HostOs::Macos => format!(
            r#"D="gui/$(id -u)"
launchctl bootout "$D/{LAUNCHD_LABEL}" 2>/dev/null && echo stopped
rm -f "$HOME/{path}"
true
"#
        ),
        HostOs::Linux => format!(
            r#"if systemctl --user is-enabled --quiet {SYSTEMD_UNIT} 2>/dev/null || systemctl --user is-active --quiet {SYSTEMD_UNIT} 2>/dev/null; then
    systemctl --user disable --now {SYSTEMD_UNIT} >/dev/null 2>&1 && echo stopped
fi
rm -f "$HOME/{path}"
systemctl --user daemon-reload 2>/dev/null
true
"#
        ),
    }
}

/// Deletes what an install left: the versions, `bin`, `previous`, the
/// helper and the secrets copied from the home. The node's data stays.
pub fn uninstall_script() -> String {
    format!(
        r#"R="$HOME/{ROOT}"
C="$HOME/{CONFIG}"
rm -rf "$R/versions" "$R/bin" "$R/bin.new" "$R/previous" "$R/failed" "$R/roamgate-node"
rm -f "$C/auth-token" "$C/session-secret.json" "$C/page.json"
true
"#
    )
}

/// Turns on `tailscale serve` for the node's port.
pub fn tailscale_serve_script(tailscale: &str, port: u16) -> String {
    format!(
        "{} serve --bg --https=443 http://127.0.0.1:{port}",
        shell_quote(tailscale)
    )
}

/// Turns it off.
pub fn tailscale_off_script(tailscale: &str) -> String {
    format!("{} serve --https=443 off", shell_quote(tailscale))
}

/// Waits for the node's `/healthz` on its port (40 s at most).
pub fn healthz_script(port: u16) -> String {
    format!(
        r#"i=0
while [ $i -lt 40 ]; do
    [ "$(curl -s -m 3 http://127.0.0.1:{port}/healthz 2>/dev/null)" = Ok ] && {{ echo Ok; exit 0; }}
    sleep 1
    i=$((i + 1))
done
echo "http://127.0.0.1:{port}/healthz did not answer Ok within 40 s" >&2
if [ "$(uname -s)" = Darwin ]; then tail -20 "$HOME/Library/Logs/roamgate-node.log" >&2 2>/dev/null; else journalctl --user -u {SYSTEMD_UNIT} -n 20 --no-pager >&2 2>/dev/null; fi
exit 1
"#
    )
}

/// Whether a Claude session still starts signed in on the host, as the
/// node starts one: the node binary's `debug claude-launch --exec`, in a
/// fresh login shell's environment, runs `claude auth status`. Prints
/// `no-claude` when the login shell has no claude.
///
/// On macOS the probe runs as a one-shot launchd job in the user's GUI
/// domain, where the node's agent runs: an ssh login is another security
/// session whose login keychain stays locked, so Claude Code there cannot
/// read the sign-in the node's sessions use.
pub fn claude_probe_script(limit_seconds: u32) -> String {
    let wait = limit_seconds + 15;
    format!(
        r#"q() {{ printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\''/g")"; }}
cd "$HOME" || exit 1
job=$(mktemp -d "${{TMPDIR:-/tmp}}/roamgate-probe.XXXXXX") || exit 1
{{
    printf 'HOME=%s USER=%s S=%s\n' "$(q "$HOME")" "$(q "$USER")" "$(q "${{SHELL:-/bin/sh}}")"
    cat <<'ROAMGATE_PROBE'
B="$HOME/{ROOT}/bin/roamgate"
clean() {{ env -i HOME="$HOME" USER="$USER" LOGNAME="$USER" PATH=/usr/bin:/bin:/usr/sbin:/sbin LANG=en_US.UTF-8 TERM=dumb ROAMGATE_DATA_ROOT="$HOME/{CONFIG}" "$S" -l -c "$1" </dev/null 2>&1; }}
if ! clean 'command -v claude' >/dev/null 2>&1; then echo no-claude; exit 0; fi
cd "$HOME" || exit 1
if "$B" debug claude-launch --help >/dev/null 2>&1; then
    run="'$B' debug claude-launch --cwd '$HOME' --exec -- auth status"
else
    run="env -u ANTHROPIC_API_KEY -u CLAUDECODE ROAMGATE_HEADLESS=1 claude auth status"
fi
if command -v timeout >/dev/null 2>&1; then
    clean "timeout {limit_seconds} $run"
else
    clean "perl -e 'alarm shift; exec @ARGV' {limit_seconds} sh -c \"$run\""
fi
ROAMGATE_PROBE
}} > "$job/run"
uid=$(id -u)
if [ "$(uname -s)" = Darwin ] && launchctl print "gui/$uid" >/dev/null 2>&1; then
    label=dev.roamgate.probe.$$
    printf '/bin/sh %s > %s 2>&1\necho $? > %s.tmp\nmv %s.tmp %s\n' "$(q "$job/run")" "$(q "$job/out")" "$(q "$job/rc")" "$(q "$job/rc")" "$(q "$job/rc")" > "$job/job"
    cat > "$job/$label.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>$label</string>
<key>ProgramArguments</key><array><string>/bin/sh</string><string>$job/job</string></array>
<key>WorkingDirectory</key><string>$HOME</string>
<key>RunAtLoad</key><true/>
</dict></plist>
PLIST
    if launchctl bootstrap "gui/$uid" "$job/$label.plist"; then
        waited=0
        while [ ! -e "$job/rc" ] && [ "$waited" -lt {wait} ]; do
            sleep 1
            waited=$((waited + 1))
        done
        launchctl bootout "gui/$uid/$label" >/dev/null 2>&1
        cat "$job/out" 2>/dev/null
        if [ -e "$job/rc" ]; then rc=$(cat "$job/rc"); else echo "the probe's launchd job did not finish in $waited s"; rc=124; fi
    else
        echo "launchctl bootstrap gui/$uid of the probe's job failed"
        rc=1
    fi
else
    /bin/sh "$job/run"
    rc=$?
fi
rm -rf "$job"
exit $rc
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_detection_is_read() {
        use base64::Engine as _;
        let unit = base64::engine::general_purpose::STANDARD.encode("<plist>x</plist>");
        let serve = base64::engine::general_purpose::STANDARD.encode(
            r#"{"Web": {"mac.example.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:8787"}}}}}"#,
        );
        let detected = parse_detected(&format!(
            "os=Darwin\narch=arm64\nhome=/Users/ada\nlibc=gnu\ncurrent=a8bcde55dc\nprevious=\ninstalled_version=roamgate 0.8.15\nconfig_auth-token=1\nconfig_session-secret.json=1\nloaded=1\nunit_b64={unit}\ntailscale=/opt/homebrew/bin/tailscale\ntailscale_dns=Mac.example.ts.net.\ntailscale_serve_b64={serve}\ncurl=1\n"
        ));
        assert_eq!(detected.os, Some(HostOs::Macos));
        assert_eq!(detected.platform().as_deref(), Some("darwin-arm64"));
        assert_eq!(detected.current.as_deref(), Some("a8bcde55dc"));
        assert_eq!(detected.previous, None);
        assert!(detected.config_seeded && detected.loaded && detected.curl);
        assert_eq!(detected.unit.as_deref(), Some("<plist>x</plist>"));
        assert_eq!(
            detected.tailscale_dns.as_deref(),
            Some("mac.example.ts.net")
        );
        assert_eq!(
            detected.tailscale_origin_for(8787).as_deref(),
            Some("https://mac.example.ts.net")
        );
        assert_eq!(detected.tailscale_origin_for(9000), None);
    }

    #[test]
    fn the_claude_probe_is_a_shell_script() {
        let script = claude_probe_script(20);
        if std::env::var_os("ROAMGATE_PRINT_CLAUDE_PROBE").is_some() {
            println!("{script}");
        }
        let checked = std::process::Command::new("sh")
            .args(["-n", "-c", &script])
            .status()
            .expect("sh runs");
        assert!(checked.success());
        assert!(script.contains("launchctl bootstrap \"gui/$uid\""));
    }

    #[test]
    fn a_musl_linux_and_another_system_are_told_apart() {
        let linux = parse_detected("os=Linux\narch=x86_64\nlibc=musl\n");
        assert_eq!(linux.platform().as_deref(), Some("linux-x64-musl"));
        let bsd = parse_detected("os=FreeBSD\narch=amd64\n");
        assert_eq!(bsd.os, None);
        assert_eq!(bsd.platform(), None);
    }

    #[test]
    fn windows_is_recognised_by_its_shells() {
        let ran = Ran {
            code: 1,
            stdout: String::new(),
            stderr: "'sh' is not recognized as an internal or external command,".into(),
        };
        assert!(looks_like_windows(&ran));
        assert!(!looks_like_windows(&Ran {
            code: 255,
            stdout: String::new(),
            stderr: "ssh: connect to host mac port 22: Connection refused".into(),
        }));
    }

    #[test]
    fn version_names_stay_in_their_directory() {
        assert!(valid_version_name("0.8.15"));
        assert!(valid_version_name("a8bcde55dc"));
        assert!(valid_version_name("0.8.15-1a2b3c4d"));
        for bad in ["", "..", "../x", "a/b", ".hidden", "a b"] {
            assert!(!valid_version_name(bad), "{bad}");
        }
        assert!(install_script("0.8.15").contains("N='0.8.15'"));
    }
}
