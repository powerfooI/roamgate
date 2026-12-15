//! Which language server answers for a file, and where it runs from: the
//! language by the file's extension, the project root by its markers
//! (Cargo.toml, compile_commands.json, meson.build...), the program found
//! among the host's binaries, and `lspmux client` in front of it when the
//! host runs lspmux. Pure over [`Facts`], which the local probe reads from
//! this machine and the SSH probe from one command on the host.

use std::collections::{BTreeMap, BTreeSet};

/// One language server Roamgate knows how to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerSpec {
    /// Its name in the viewer's status (`rust-analyzer`, `clangd`...).
    pub name: &'static str,
    /// The programs tried in order, each with its arguments.
    pub programs: &'static [(&'static str, &'static [&'static str])],
    /// The files whose directory is a project root.
    pub markers: &'static [&'static str],
    /// Whether a file with no marker above it still gets the server, rooted
    /// at the checkout.
    pub checkout_fallback: bool,
}

const RUST: ServerSpec = ServerSpec {
    name: "rust-analyzer",
    programs: &[("rust-analyzer", &[])],
    markers: &["Cargo.toml"],
    checkout_fallback: false,
};

const C: ServerSpec = ServerSpec {
    name: "clangd",
    programs: &[("clangd", &[])],
    markers: &[
        "compile_commands.json",
        "compile_flags.txt",
        ".clangd",
        "meson.build",
        "CMakeLists.txt",
    ],
    checkout_fallback: true,
};

const TYPESCRIPT: ServerSpec = ServerSpec {
    name: "typescript-language-server",
    programs: &[("typescript-language-server", &["--stdio"])],
    markers: &["tsconfig.json", "jsconfig.json", "package.json"],
    checkout_fallback: true,
};

const PYTHON: ServerSpec = ServerSpec {
    name: "pyright",
    programs: &[
        ("pyright-langserver", &["--stdio"]),
        ("basedpyright-langserver", &["--stdio"]),
        ("pylsp", &[]),
    ],
    markers: &[
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "requirements.txt",
    ],
    checkout_fallback: true,
};

const GO: ServerSpec = ServerSpec {
    name: "gopls",
    programs: &[("gopls", &[])],
    markers: &["go.mod"],
    checkout_fallback: false,
};

/// Every server, for the probe's list of binaries.
pub const SERVERS: [ServerSpec; 5] = [RUST, C, TYPESCRIPT, PYTHON, GO];

/// The directories under a C project root clangd's compilation database is
/// looked for in, when the root has none itself (gstreamer's `builddir`).
pub const BUILD_DIRS: [&str; 4] = ["build", "builddir", "_build", "out"];

/// A file's language: its server and its LSP language id.
pub fn language_of(path: &str) -> Option<(ServerSpec, &'static str)> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map(|(_, ext)| ext)?;
    let found = match extension.to_ascii_lowercase().as_str() {
        "rs" => (RUST, "rust"),
        "c" => (C, "c"),
        "h" => (C, "c"),
        "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "h++" | "ipp" | "tcc" => (C, "cpp"),
        "m" => (C, "objective-c"),
        "mm" => (C, "objective-cpp"),
        "ts" | "mts" | "cts" => (TYPESCRIPT, "typescript"),
        "tsx" => (TYPESCRIPT, "typescriptreact"),
        "js" | "mjs" | "cjs" => (TYPESCRIPT, "javascript"),
        "jsx" => (TYPESCRIPT, "javascriptreact"),
        "py" | "pyi" => (PYTHON, "python"),
        "go" => (GO, "go"),
        _ => return None,
    };
    Some(found)
}

/// What a probe of the host found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// The candidate paths (markers, build directories' databases) that
    /// exist.
    pub existing: BTreeSet<String>,
    /// The Cargo.toml files among them that declare a `[workspace]`.
    pub cargo_workspaces: BTreeSet<String>,
    /// The programs found, by name: their absolute path.
    pub binaries: BTreeMap<String, String>,
    /// `lspmux`'s path, when the host runs it.
    pub lspmux: Option<String>,
    /// Why the host's lspmux, configured, cannot front a server (not
    /// installed, not running): no server is started then, never one
    /// without it.
    pub lspmux_problem: Option<String>,
}

/// How to start the server for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub server: &'static str,
    /// The project root: the server's working directory and root URI.
    pub root: String,
    /// The language server's own program and arguments.
    pub program: String,
    pub args: Vec<String>,
    /// `lspmux`'s path when it fronts the server.
    pub lspmux: Option<String>,
    /// Why the host's lspmux, configured, cannot front it: the server is
    /// then not started at all (never without lspmux), and this is its
    /// failure.
    pub lspmux_problem: Option<String>,
}

impl Choice {
    /// The argv to spawn: `lspmux client --server-path <program> [args]`,
    /// or the program itself.
    pub fn argv(&self) -> Vec<String> {
        let mut argv = match &self.lspmux {
            Some(lspmux) => vec![
                lspmux.clone(),
                "client".into(),
                "--server-path".into(),
                self.program.clone(),
            ],
            None => vec![self.program.clone()],
        };
        if self.lspmux.is_some() && !self.args.is_empty() {
            argv.push("--".into());
        }
        argv.extend(self.args.iter().cloned());
        argv
    }

    /// The key a running server is shared under.
    pub fn key(&self) -> String {
        format!("{}\0{}\0{}", self.server, self.root, self.args.join("\0"))
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The directories from the file's own up to the checkout, nearest first.
/// Empty when the file is not inside the checkout.
pub fn ancestors(checkout: &str, file: &str) -> Vec<String> {
    let checkout = checkout.trim_end_matches('/');
    let checkout = if checkout.is_empty() { "/" } else { checkout };
    let inside = checkout == "/" || file.starts_with(&format!("{checkout}/"));
    if !inside {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut dir = file.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
    loop {
        let current = if dir.is_empty() { "/".to_owned() } else { dir };
        out.push(current.clone());
        if current == checkout || current == "/" {
            break;
        }
        dir = current
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir)
            .to_owned();
    }
    out
}

/// Every path the probe must check for `file`: each ancestor's markers
/// and, for C, its build directories' compilation databases.
pub fn candidates(spec: &ServerSpec, checkout: &str, file: &str) -> Vec<String> {
    let mut out = Vec::new();
    for dir in ancestors(checkout, file) {
        for marker in spec.markers {
            out.push(join(&dir, marker));
        }
        if spec.name == C.name {
            for build in BUILD_DIRS {
                out.push(join(&join(&dir, build), "compile_commands.json"));
            }
        }
    }
    out
}

/// The server to start for `file`, inside `checkout`; Err with why there
/// is none.
pub fn choose(checkout: &str, file: &str, facts: &Facts) -> Result<Choice, String> {
    let Some((spec, _)) = language_of(file) else {
        return Err("no language server for this file type".into());
    };
    let dirs = ancestors(checkout, file);
    if dirs.is_empty() {
        return Err("the file is outside the workspace's checkout".into());
    }
    let has = |dir: &str, name: &str| facts.existing.contains(&join(dir, name));
    let marked: Vec<&String> = dirs
        .iter()
        .filter(|dir| spec.markers.iter().any(|marker| has(dir, marker)))
        .collect();
    let root = if spec.name == RUST.name {
        // The outermost Cargo workspace holds the file's crate; with none,
        // the nearest crate.
        dirs.iter()
            .rev()
            .find(|dir| facts.cargo_workspaces.contains(&join(dir, "Cargo.toml")))
            .or_else(|| marked.first().copied())
            .cloned()
    } else {
        // The outermost marked directory: a monorepo's top meson.build or
        // package.json rather than a subproject's.
        marked.last().map(|dir| (*dir).clone())
    };
    let root = match root {
        Some(root) => root,
        None if spec.checkout_fallback => dirs.last().cloned().unwrap_or_default(),
        None => {
            return Err(format!(
                "no {} above this file for {}",
                spec.markers.join(" or "),
                spec.name
            ));
        }
    };
    let Some((program, args)) = spec
        .programs
        .iter()
        .find_map(|(name, args)| facts.binaries.get(*name).map(|path| (path, args)))
    else {
        let names: Vec<&str> = spec.programs.iter().map(|(name, _)| *name).collect();
        return Err(format!("{} is not installed", names.join(" or ")));
    };
    let mut args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    if spec.name == C.name
        && !has(&root, "compile_commands.json")
        && let Some(build) = BUILD_DIRS
            .iter()
            .map(|build| join(&root, build))
            .find(|build| has(build, "compile_commands.json"))
    {
        args.push(format!("--compile-commands-dir={build}"));
    }
    Ok(Choice {
        server: spec.name,
        root,
        program: program.clone(),
        args,
        lspmux: facts.lspmux.clone(),
        lspmux_problem: facts.lspmux_problem.clone(),
    })
}

/// The programs a probe looks for: every server's and lspmux.
pub fn program_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = SERVERS
        .iter()
        .flat_map(|spec| spec.programs.iter().map(|(name, _)| *name))
        .collect();
    names.push("lspmux");
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(existing: &[&str], binaries: &[&str]) -> Facts {
        Facts {
            existing: existing.iter().map(|p| (*p).to_owned()).collect(),
            cargo_workspaces: BTreeSet::new(),
            binaries: binaries
                .iter()
                .map(|name| ((*name).to_owned(), format!("/usr/bin/{name}")))
                .collect(),
            lspmux: None,
            lspmux_problem: None,
        }
    }

    #[test]
    fn a_rust_file_takes_the_outermost_cargo_workspace() {
        let mut found = facts(
            &["/r/Cargo.toml", "/r/crates/a/Cargo.toml"],
            &["rust-analyzer"],
        );
        found.cargo_workspaces.insert("/r/Cargo.toml".into());
        let choice = choose("/r", "/r/crates/a/src/lib.rs", &found).unwrap();
        assert_eq!(choice.root, "/r");
        assert_eq!(choice.argv(), ["/usr/bin/rust-analyzer"]);
    }

    #[test]
    fn a_rust_crate_outside_any_workspace_is_its_own_root() {
        let found = facts(
            &["/r/Cargo.toml", "/r/tools/x/Cargo.toml"],
            &["rust-analyzer"],
        );
        let choice = choose("/r", "/r/tools/x/src/main.rs", &found).unwrap();
        assert_eq!(choice.root, "/r/tools/x");
    }

    #[test]
    fn rust_needs_a_cargo_toml() {
        let error = choose("/r", "/r/a.rs", &facts(&[], &["rust-analyzer"])).unwrap_err();
        assert!(error.contains("Cargo.toml"), "{error}");
    }

    #[test]
    fn a_c_file_finds_the_build_directory_database() {
        let found = facts(
            &[
                "/g/meson.build",
                "/g/subprojects/gstreamer/meson.build",
                "/g/builddir/compile_commands.json",
            ],
            &["clangd"],
        );
        let choice = choose("/g", "/g/subprojects/gstreamer/gst/gst.c", &found).unwrap();
        assert_eq!(choice.root, "/g");
        assert_eq!(choice.args, ["--compile-commands-dir=/g/builddir"]);
    }

    #[test]
    fn c_without_markers_is_rooted_at_the_checkout() {
        let choice = choose("/g", "/g/src/x.h", &facts(&[], &["clangd"])).unwrap();
        assert_eq!(choice.root, "/g");
        assert!(choice.args.is_empty());
    }

    #[test]
    fn lspmux_fronts_the_server_and_passes_its_arguments() {
        let mut found = facts(&["/w/package.json"], &["typescript-language-server"]);
        found.lspmux = Some("/h/.cargo/bin/lspmux".into());
        let choice = choose("/w", "/w/src/a.tsx", &found).unwrap();
        assert_eq!(
            choice.argv(),
            [
                "/h/.cargo/bin/lspmux",
                "client",
                "--server-path",
                "/usr/bin/typescript-language-server",
                "--",
                "--stdio"
            ]
        );
    }

    #[test]
    fn a_missing_server_or_file_type_or_outside_file_is_said() {
        assert!(
            choose("/r", "/r/a.py", &facts(&[], &[]))
                .unwrap_err()
                .contains("not installed")
        );
        assert!(
            choose("/r", "/r/a.txt", &facts(&[], &[]))
                .unwrap_err()
                .contains("file type")
        );
        assert!(
            choose("/r", "/etc/a.c", &facts(&[], &["clangd"]))
                .unwrap_err()
                .contains("outside")
        );
    }

    #[test]
    fn python_falls_back_to_pylsp() {
        let choice = choose("/p", "/p/a.py", &facts(&[], &["pylsp"])).unwrap();
        assert_eq!(choice.argv(), ["/usr/bin/pylsp"]);
    }

    #[test]
    fn ancestors_stop_at_the_checkout() {
        assert_eq!(ancestors("/r/", "/r/a/b.rs"), ["/r/a", "/r"]);
        assert_eq!(ancestors("/r", "/r/b.rs"), ["/r"]);
        assert!(ancestors("/r", "/rx/b.rs").is_empty());
    }
}
