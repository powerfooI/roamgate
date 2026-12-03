//! A pass on another machine, through its connection's SSH command: one
//! command reads its home, the real cwd, the cwd's repository and every
//! store ([`probe_command`]); each write is one more, the new text on its
//! stdin, done only if the file's `cksum` is still that of the text read
//! ([`write_command`]). Both run under `/bin/sh`, whatever the login
//! shell.

use std::future::Future;
use std::pin::Pin;

use crate::cksum::cksum;
use crate::list::TrustList;
use crate::plan::{self, Layout, Start, Texts, Write};
use crate::stores::Repo;
use crate::{AGY_SETTINGS, Agent, Report, StartRequest, profile_stores};

pub type RunFuture = Pin<Box<dyn Future<Output = Result<(i32, Vec<u8>), String>> + Send>>;

/// Runs a shell command on the machine, `stdin` its input: its exit code
/// and output.
pub type Run<'a> = &'a (dyn Fn(String, Vec<u8>) -> RunFuture + Send + Sync);

/// The exit code of a write whose file changed since it was read.
pub const CHANGED: i32 = 3;
/// The exit code of a write Pi's lock refused.
pub const LOCKED: i32 = 5;

/// Single-quoted for any POSIX shell.
pub fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

const PROBE: &str = r#"export LC_ALL=C
emit() {
  if [ -f "$2" ]; then
    n=$(wc -c < "$2" | tr -d ' ')
    printf 'F %s %s %s\n%s' "$1" "${#2}" "$n" "$2"
    cat -- "$2"
  else
    printf 'F %s %s -1\n%s' "$1" "${#2}" "$2"
  fi
}
printf 'H %s\n%s' "${#HOME}" "$HOME"
cwd=$1
shift
real=
if [ -n "$cwd" ]; then real=$(cd -- "$cwd" 2>/dev/null && pwd -P); fi
printf 'C %s\n%s' "${#real}" "$real"
d=$real
while [ -n "$d" ]; do
  if [ -e "$d/.git" ]; then
    printf 'G %s\n%s' "${#d}" "$d"
    if [ -f "$d/.git" ]; then
      g=$(sed -n 's/^gitdir: //p' "$d/.git" | head -n 1)
      printf 'W %s\n%s' "${#g}" "$g"
    fi
    break
  fi
  [ "$d" = / ] && break
  d=$(dirname -- "$d")
done
emit claude "${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json"
emit codex "${CODEX_HOME:-$HOME/.codex}/config.toml"
emit agy "$HOME/AGY_SETTINGS"
emit pi "${PI_CODING_AGENT_DIR:-$HOME/.pi/agent}/trust.json"
for each in "$@"; do
  emit "${each%%=*}" "${each#*=}"
done
"#;

/// The probe of a pass: `cwd` the start's folder (empty: none), `extra`
/// more stores (a profile's).
pub fn probe_command(cwd: &str, extra: &[(Agent, String)]) -> String {
    let script = PROBE.replace("AGY_SETTINGS", AGY_SETTINGS);
    let mut command = format!("exec /bin/sh -c {} sh {}", sh_quote(&script), sh_quote(cwd));
    for (agent, path) in extra {
        command.push(' ');
        command.push_str(&sh_quote(&format!("{}={path}", agent.id())));
    }
    command
}

const WRITE: &str = r#"p=$1
e=$2
l=$3
if [ -L "$p" ]; then
  r=$(readlink -f -- "$p" 2>/dev/null) && [ -n "$r" ] && p=$r
fi
if [ -n "$l" ]; then
  mkdir -- "$l" 2>/dev/null || exit 5
  trap 'rmdir -- "$l" 2>/dev/null' EXIT
fi
if [ "$e" = - ]; then
  [ -e "$p" ] && exit 3
  mkdir -p -- "$(dirname -- "$p")" || exit 4
else
  [ -f "$p" ] || exit 3
  set -- $(cksum < "$p")
  [ "$1 $2" = "$e" ] || exit 3
fi
t="$p.roamgate-tmp.$$"
if [ -e "$p" ]; then
  cp -p -- "$p" "$t" || exit 4
else
  (umask 077; : > "$t") || exit 4
fi
cat > "$t" || { rm -f -- "$t"; exit 4; }
mv -f -- "$t" "$p" || { rm -f -- "$t"; exit 4; }
"#;

/// Writes `change.new` (given on stdin) over `change.path` if it still
/// holds `change.old`; Pi's store under Pi's lock.
pub fn write_command(agent: Agent, change: &Write) -> String {
    let expected = change
        .old
        .as_deref()
        .map(|old| cksum(old.as_bytes()))
        .unwrap_or_else(|| "-".into());
    let lock = if agent == Agent::Pi {
        format!("{}.lock", change.path)
    } else {
        String::new()
    };
    format!(
        "exec /bin/sh -c {} sh {} {} {}",
        sh_quote(WRITE),
        sh_quote(&change.path),
        sh_quote(&expected),
        sh_quote(&lock)
    )
}

/// What the probe read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probed {
    pub home: String,
    /// The cwd's real path; empty when it could not be resolved.
    pub real: String,
    pub repo: Repo,
    pub layout: Layout,
    pub texts: Texts,
}

/// A worktree's main repository from its `.git` file's `gitdir:`
/// (`<main>/.git/worktrees/<name>`); None for anything else (a
/// submodule's `.git/modules/...`).
pub fn main_repository(root: &str, gitdir: &str) -> Option<String> {
    let gitdir = gitdir
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))
        .unwrap_or(gitdir)
        .trim();
    if gitdir.is_empty() {
        return None;
    }
    let absolute = if gitdir.starts_with('/') {
        gitdir.to_owned()
    } else {
        format!("{root}/{gitdir}")
    };
    let index = absolute.find("/.git/worktrees/")?;
    let main = &absolute[..index];
    (!main.is_empty()).then(|| crate::paths::normalize(main))
}

/// Reads the probe's output; None when it is cut short.
pub fn parse_probe(out: &[u8]) -> Option<Probed> {
    let mut probed = Probed::default();
    let mut at = 0;
    let header = |at: &mut usize| -> Option<Vec<String>> {
        let end = out[*at..].iter().position(|byte| *byte == b'\n')? + *at;
        let line = std::str::from_utf8(&out[*at..end]).ok()?;
        *at = end + 1;
        Some(line.split(' ').map(str::to_owned).collect())
    };
    let take = |at: &mut usize, length: usize| -> Option<String> {
        let bytes = out.get(*at..*at + length)?;
        *at += length;
        Some(String::from_utf8_lossy(bytes).into_owned())
    };
    while at < out.len() {
        let words = header(&mut at)?;
        match words.first().map(String::as_str) {
            Some("H") => probed.home = take(&mut at, words.get(1)?.parse().ok()?)?,
            Some("C") => probed.real = take(&mut at, words.get(1)?.parse().ok()?)?,
            Some("G") => probed.repo.root = Some(take(&mut at, words.get(1)?.parse().ok()?)?),
            Some("W") => {
                let gitdir = take(&mut at, words.get(1)?.parse().ok()?)?;
                if let Some(root) = &probed.repo.root {
                    probed.repo.main = main_repository(root, &gitdir);
                }
            }
            Some("F") => {
                let agent = Agent::from_id(words.get(1)?)?;
                let path = take(&mut at, words.get(2)?.parse().ok()?)?;
                let length: i64 = words.get(3)?.parse().ok()?;
                let text = if length < 0 {
                    None
                } else {
                    Some(take(&mut at, usize::try_from(length).ok()?)?)
                };
                if !probed.layout.stores.iter().any(|(_, each)| *each == path) {
                    probed.layout.stores.push((agent, path.clone()));
                    probed.texts.insert(path, text);
                }
            }
            _ => return None,
        }
    }
    Some(probed)
}

/// One pass on the machine `run` reaches, for `connection_id`'s list.
pub async fn sync(
    run: Run<'_>,
    list: &TrustList,
    connection_id: &str,
    start: Option<&StartRequest>,
    now_ms: i64,
) -> Result<Report, String> {
    let extra: Vec<(Agent, String)> = start
        .map(|request| {
            profile_stores(request.agent, &request.env)
                .into_iter()
                .map(|path| (request.agent, path))
                .collect()
        })
        .unwrap_or_default();
    let cwd = start.map(|request| request.cwd.as_str()).unwrap_or("");
    let (code, out) = run(probe_command(cwd, &extra), Vec::new()).await?;
    if code != 0 {
        return Err(format!("the probe exited {code}"));
    }
    let probed = parse_probe(&out).ok_or("the probe's output was cut short")?;
    let host = list.host(connection_id);
    let start = start.map(|request| Start {
        agent: request.agent,
        cwd: request.cwd.clone(),
        real: (!probed.real.is_empty()).then(|| probed.real.clone()),
        repo: probed.repo.clone(),
    });
    let mut planned = plan::plan(
        &probed.layout,
        &probed.texts,
        &host.paths(),
        &host.removed,
        start.as_ref(),
    );
    // Only the user's own stores are made where missing: a profile's
    // that is not there is its agent's to make.
    let user_own = 4;
    planned.writes.retain(|change| {
        change.old.is_some()
            || probed
                .layout
                .stores
                .iter()
                .position(|(_, path)| *path == change.path)
                .is_some_and(|index| index < user_own)
    });
    let mut outcomes = Vec::new();
    for change in &planned.writes {
        let agent = probed
            .layout
            .stores
            .iter()
            .find(|(_, path)| *path == change.path)
            .map(|(agent, _)| *agent)
            .unwrap_or(Agent::Claude);
        let outcome = match run(
            write_command(agent, change),
            change.new.clone().into_bytes(),
        )
        .await
        {
            Ok((0, _)) => Ok(true),
            Ok((CHANGED | LOCKED, _)) => Ok(false),
            Ok((code, _)) => Err(format!("exited {code}")),
            Err(error) => Err(error),
        };
        outcomes.push(outcome);
    }
    let mut outcomes = outcomes.into_iter();
    Ok(crate::local::finish(
        list,
        connection_id,
        &probed.layout,
        planned,
        now_ms,
        |_, _| outcomes.next().unwrap_or(Ok(false)),
    ))
}
