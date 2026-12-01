//! The getting-started proof of a packaged target, on its own platform:
//! the documented install line of site/install.json, run as it is shown
//! (`curl ... | sh`, or `irm ... | iex` in Windows PowerShell) with its
//! base a loopback mirror of this run's package and the installers
//! (`ROAMGATE_RELEASE_BASE_URL` pointing there too), in a sandbox; then
//! that the line also left Herdr installed and running (`roamgate herdr
//! status`; on Windows ARM64, which has no Herdr release, its note), then
//! the documented start (`roamgate`, on its default port) and login (the
//! link `roamgate url` prints, opened as a browser does).
//!
//! The sandbox's PATH holds no herdr, as on a fresh machine, and Herdr
//! starts in the background (`ROAMGATE_HERDR_SERVICE=0`): a user service
//! would be the runner's (or the developer's) own, outside the sandbox.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::sandbox::{Container, Sandbox, TempDir, request, wait_healthy};
use crate::targets::Target;

/// site/install.json: the lines README.md, docs/DEPLOYMENT.md and the site
/// show (scripts/install-lines.test.ts holds them equal).
#[derive(Debug, Deserialize)]
pub struct Lines {
    pub variable: String,
    pub unix: String,
    pub windows: String,
    pub start: String,
    pub url: String,
}

impl Lines {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join("site/install.json");
        let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        Ok(serde_json::from_str(&text)?)
    }

    /// The install line of `target`'s system, from `base`.
    pub fn install(&self, target: &Target, base: &str) -> String {
        let line = if target.os == "win32" {
            &self.windows
        } else {
            &self.unix
        };
        line.replace("{base}", base)
    }
}

/// The port `roamgate` serves on without options, which the printed login
/// link names.
const DEFAULT_PORT: u16 = 8787;

pub struct GettingStarted<'a> {
    /// The directory holding the target's package (target/dist).
    pub dist: &'a Path,
    pub target: &'a Target,
    pub version: &'a str,
    pub exec_prefix: Vec<String>,
    pub keep: Option<PathBuf>,
}

/// Where the installer puts `roamgate` under the sandbox's home.
fn installed(sandbox: &Sandbox, target: &Target) -> PathBuf {
    if target.os == "win32" {
        sandbox
            .home
            .join("AppData/Local/Programs/roamgate")
            .join(&target.binary)
    } else {
        sandbox.home.join(".local/bin").join(&target.binary)
    }
}

pub fn run(proof: &GettingStarted) -> Result<()> {
    let target = proof.target;
    let root = crate::repo_root();
    let lines = Lines::load(&root)?;
    // Herdr's sockets live in the sandbox's home and, unlike Roamgate's,
    // must fit a Unix socket path (104 bytes on macOS): a short /tmp home
    // there, not /var/folders/... as a real ~/.config is.
    let (_temp, dir) = if cfg!(target_os = "macos") && proof.keep.is_none() {
        let temp = TempDir::new_in(Path::new("/tmp"), "gs")?;
        let dir = temp.0.clone();
        (Some(temp), dir)
    } else {
        TempDir::or_keep("getting-started", proof.keep.as_deref())?
    };

    // The mirror: the latest archive and its checksum, as a release holds
    // them, and the installers.
    let mirror = dir.join("mirror");
    std::fs::create_dir_all(&mirror)?;
    let archive = target.latest_archive();
    for name in [archive.clone(), format!("{archive}.sha256")] {
        std::fs::copy(proof.dist.join(&name), mirror.join(&name))
            .with_context(|| format!("{} in {}", name, proof.dist.display()))?;
    }
    for name in ["install-roamgate.sh", "install-roamgate.ps1"] {
        std::fs::copy(root.join("scripts").join(name), mirror.join(name))?;
    }
    let (address, asked) = crate::proof::mirror(mirror)?;
    let base = format!("http://{address}");

    let mut sandbox = Sandbox::new(
        &dir,
        proof.exec_prefix.clone(),
        &[
            (lines.variable.as_str(), base.clone()),
            ("ROAMGATE_HERDR_SERVICE", "0".into()),
        ],
    )?;
    without_herdr_on_path(&mut sandbox);
    let line = lines.install(target, &base);
    eprintln!("xtask: getting started: $ {line}");
    let (program, args): (PathBuf, Vec<&str>) = if target.os == "win32" {
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        (
            PathBuf::from(system_root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
            vec![
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &line,
            ],
        )
    } else {
        (PathBuf::from("sh"), vec!["-c", &line])
    };
    let output = sandbox.run(&program, &args)?;
    ensure!(
        output.status.success(),
        "the install line failed ({}); the mirror was asked {:?}",
        output.status,
        asked.lock().expect("mirror log")
    );
    let bin = installed(&sandbox, target);
    ensure!(
        sandbox.version(&bin)? == proof.version,
        "{} is not roamgate {}",
        bin.display(),
        proof.version
    );
    eprintln!("xtask: getting started: installed {}", bin.display());

    // Herdr, set up by the same line.
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    let _herdr = if target.platform == "windows-arm64" {
        ensure!(
            printed.contains("has no Windows ARM64 release"),
            "the install line said nothing of Herdr on Windows ARM64"
        );
        eprintln!("xtask: getting started: no Herdr on Windows ARM64, as the line said");
        None
    } else {
        let herdr = herdr_installed(&sandbox, target);
        let stop = StopHerdr {
            sandbox: &sandbox,
            herdr: herdr.clone(),
        };
        ensure!(
            herdr.exists(),
            "the install line left no Herdr at {}",
            herdr.display()
        );
        let status = sandbox.run(&bin, &["herdr", "status"])?;
        let status = String::from_utf8_lossy(&status.stdout).into_owned();
        let said = format!("{printed}{}", String::from_utf8_lossy(&output.stderr));
        let running = status.starts_with("Herdr is running (version ");
        // GitHub's Windows runners run elevated, where Herdr's server does
        // not start (Windows error 1314): there the line must have said so
        // plainly, Herdr installed and Roamgate working without it.
        let windows_said_why = target.os == "win32"
            && !running
            && status.starts_with("Herdr is installed but not running")
            && said.contains("Herdr said (")
            && said.contains("Roamgate is installed, but Herdr could not be set up");
        if windows_said_why {
            eprintln!(
                "xtask: getting started: Herdr installed at {}; its server did not start here, and the line said why",
                herdr.display()
            );
        } else if !running {
            // What the background Herdr said.
            let log = if target.os == "win32" {
                herdr.with_file_name("herdr-server.log")
            } else {
                sandbox.home.join(".config/roamgate/herdr-server.log")
            };
            eprintln!(
                "xtask: {}:\n{}",
                log.display(),
                std::fs::read_to_string(&log).unwrap_or_else(|error| error.to_string())
            );
        }
        ensure!(
            running || windows_said_why,
            "Herdr is not running after the install line: {status}"
        );
        if running {
            eprintln!(
                "xtask: getting started: {} {}",
                herdr.display(),
                status.lines().next().unwrap_or_default()
            );
        }
        Some(stop)
    };

    // `roamgate`, as documented: no options, the default port, which must
    // be free (another Roamgate there would answer for this one).
    ensure!(
        std::net::TcpListener::bind(("127.0.0.1", DEFAULT_PORT)).is_ok(),
        "port {DEFAULT_PORT} is taken: the documented `roamgate` serves there"
    );
    let mut server = sandbox.start(&bin, &[], &[])?;
    let served: SocketAddr = ([127, 0, 0, 1], DEFAULT_PORT).into();
    wait_healthy(&mut server, served)?;
    eprintln!("xtask: getting started: `{}` serves", lines.start);

    // `roamgate url`: its local link, opened as a browser does.
    let mut url_args: Vec<&str> = lines.url.split_whitespace().skip(1).collect();
    url_args.push("--json");
    let printed = sandbox.run(&bin, &url_args)?;
    ensure!(printed.status.success(), "`{}` failed", lines.url);
    let json: serde_json::Value = serde_json::from_slice(&printed.stdout)?;
    let link = json["local"]
        .as_str()
        .context("`roamgate url` printed no local link")?
        .to_owned();
    let path = link
        .strip_prefix(&format!("http://localhost:{DEFAULT_PORT}"))
        .with_context(|| format!("the login link {link} is not this server's"))?;
    ensure!(
        path.starts_with("/?token="),
        "the login link {link} has no token"
    );
    let opened = request(served, "GET", path, &[("Accept", "text/html")], &[])?;
    ensure!(
        opened.status == 303 && opened.header("location") == Some("/"),
        "opening the login link answered {} {:?}",
        opened.status,
        opened.header("location")
    );
    let cookie = opened
        .header("set-cookie")
        .and_then(|cookie| cookie.split(';').next())
        .context("opening the login link logged nobody in")?
        .to_owned();
    let app = request(
        served,
        "GET",
        "/",
        &[("Accept", "text/html"), ("Cookie", &cookie)],
        &[],
    )?;
    ensure!(
        app.status == 200 && app.text().contains("<title>Roamgate</title>"),
        "/ after the login answered {}",
        app.status
    );
    drop(server);
    eprintln!(
        "xtask: getting started on {}: the documented line installed roamgate {}, `{}` served, and its `{}` link logged in",
        target.platform, proof.version, lines.start, lines.url
    );
    Ok(())
}

/// Where `roamgate herdr setup` puts Herdr under the sandbox's home.
fn herdr_installed(sandbox: &Sandbox, target: &Target) -> PathBuf {
    if target.os == "win32" {
        let dir = sandbox.home.join("AppData/Roaming/roamgate/herdr");
        // The one version directory the setup made.
        std::fs::read_dir(&dir)
            .ok()
            .and_then(|mut entries| entries.next())
            .and_then(Result::ok)
            .map(|entry| entry.path().join("herdr.exe"))
            .unwrap_or_else(|| dir.join("herdr.exe"))
    } else {
        sandbox.home.join(".local/bin/herdr")
    }
}

/// The sandbox's PATH without the directories holding a herdr: the
/// runner's (or the developer's) own Herdr would be used as is.
fn without_herdr_on_path(sandbox: &mut Sandbox) {
    if !sandbox.prefix.is_empty() {
        return;
    }
    let separator = if cfg!(windows) { ';' } else { ':' };
    for (key, value) in &mut sandbox.env {
        if key == "PATH" {
            *value = value
                .split(separator)
                .filter(|dir| {
                    !["herdr", "herdr.exe"]
                        .iter()
                        .any(|name| Path::new(dir).join(name).exists())
                })
                .collect::<Vec<_>>()
                .join(&separator.to_string());
        }
    }
}

/// Stops the sandbox's Herdr server when dropped.
struct StopHerdr<'a> {
    sandbox: &'a Sandbox,
    herdr: PathBuf,
}

impl Drop for StopHerdr<'_> {
    fn drop(&mut self) {
        // The sockets the background Herdr was told to serve (Roamgate's
        // defaults), which Herdr's own may not be (a HOME on Windows).
        let config = if cfg!(windows) && self.sandbox.prefix.is_empty() {
            self.sandbox.home.join("AppData/Roaming/herdr")
        } else {
            self.sandbox.home.join(".config/herdr")
        };
        let socket = config.join("herdr.sock").display().to_string();
        let client = config.join("herdr-client.sock").display().to_string();
        let _ = self
            .sandbox
            .command_with(
                &[
                    ("HERDR_SOCKET_PATH", &socket),
                    ("HERDR_CLIENT_SOCKET_PATH", &client),
                ],
                &self.herdr,
                &["server", "stop"],
            )
            .stdin(std::process::Stdio::null())
            .output();
    }
}

/// [`run`] in a container of `image`: the line runs there.
pub fn run_in_container(proof: &GettingStarted, image: &str) -> Result<()> {
    let container = Container::start(image)?;
    run(&GettingStarted {
        dist: proof.dist,
        target: proof.target,
        version: proof.version,
        exec_prefix: container.prefix(),
        keep: Some(container.shared.join("run")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_render_for_each_system() {
        let root = crate::repo_root();
        let lines = Lines::load(&root).unwrap();
        let targets = crate::targets::load(&root).unwrap();
        for target in &targets {
            let line = lines.install(target, "http://127.0.0.1:9");
            if target.os == "win32" {
                assert_eq!(line, "irm http://127.0.0.1:9/install-roamgate.ps1 | iex");
            } else {
                assert_eq!(
                    line,
                    "curl -fsSL http://127.0.0.1:9/install-roamgate.sh | sh"
                );
            }
        }
        assert_eq!(lines.variable, "ROAMGATE_RELEASE_BASE_URL");
    }
}
