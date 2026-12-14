//! `roamgate debug claude-launch [--cwd <dir>] [--exec -- <args>...]`: how
//! this host starts a new conversation session's headless claude when no
//! account was chosen for it. The default profile's command (an account
//! profile's directory made ready, as a start does), the claude driver's
//! holder start command, and the environment the pane holder would give
//! it from this process's own (`roamgate_agent_client::hold`): the same
//! code a start runs, nothing written but what a start writes (an account
//! directory's links and launch mark).
//!
//! Without `--exec` it prints that launch as JSON: the profile, the program,
//! the directory, the variables set and removed (names only: a profile may
//! carry secrets) and Claude's configuration directory. With `--exec` it
//! runs the profile's program with `<args>` instead of the headless ones,
//! in that environment and directory, and exits with its code: the
//! dogfood deploy's sign-in probe (`claude auth status`, `claude -p`).
//!
//! It is the launch of this host: a pane on another connection runs its
//! holder there, so its probe runs that host's `roamgate`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use roamgate_claude::conversation::claude::holder_start_command;
use roamgate_connections::agent_profiles::shared::profile_agent;
use roamgate_connections::agent_profiles::store::{default_command, profile_for_session};
use roamgate_conversation::driver::{StartOptions, StartProfile};
use serde_json::{Value, json};

const USAGE: &str = "usage: roamgate debug claude-launch [--cwd <dir>] [--profile <name>] [--session <id>] [--exec -- <args>...]";

/// The session id the printed argv names: a start resumes its own.
const SESSION_PLACEHOLDER: &str = "<session>";

pub fn cli(args: &[String]) -> u8 {
    match args.first().map(String::as_str) {
        Some("claude-launch") => claude_launch(&args[1..]),
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            u8::from(args.is_empty()) * 2
        }
        Some(other) => {
            eprintln!("roamgate debug: unknown topic {other}\n{USAGE}");
            2
        }
    }
}

struct LaunchArgs {
    cwd: Option<String>,
    /// A session's id: on an account, it runs on the session's own
    /// directory, as the pane holder starts it (its account can then be
    /// switched in place).
    session: Option<String>,
    /// An account profile to start on (through the default launch
    /// profile) instead of the default one.
    profile: Option<String>,
    exec: Option<Vec<String>>,
}

fn parse(args: &[String]) -> Result<LaunchArgs, String> {
    let mut parsed = LaunchArgs {
        cwd: None,
        session: None,
        profile: None,
        exec: None,
    };
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--cwd" => {
                let dir = args.get(index + 1).ok_or("--cwd needs a directory")?;
                parsed.cwd = Some(expand_home(dir));
                index += 2;
            }
            "--profile" => {
                let profile = args.get(index + 1).ok_or("--profile needs a name")?;
                parsed.profile = Some(profile.clone());
                index += 2;
            }
            "--session" => {
                let session = args.get(index + 1).ok_or("--session needs an id")?;
                parsed.session = Some(session.clone());
                index += 2;
            }
            "--exec" => {
                let mut rest = &args[index + 1..];
                if rest.first().map(String::as_str) == Some("--") {
                    rest = &rest[1..];
                }
                parsed.exec = Some(rest.to_vec());
                break;
            }
            other => {
                if let Some(dir) = other.strip_prefix("--cwd=") {
                    parsed.cwd = Some(expand_home(dir));
                    index += 1;
                } else {
                    return Err(format!("unknown argument {other}"));
                }
            }
        }
    }
    Ok(parsed)
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn expand_home(dir: &str) -> String {
    match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", home().to_string_lossy())
        }
        _ => dir.to_owned(),
    }
}

fn claude_launch(args: &[String]) -> u8 {
    // Before --exec only: what follows it is the program's.
    let own = args.iter().take_while(|arg| *arg != "--exec");
    if own.into_iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{USAGE}");
        return 0;
    }
    let args = match parse(args) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("roamgate debug claude-launch: {message}\n{USAGE}");
            return 2;
        }
    };
    let settings = crate::families::conversation::read_settings();
    let named = args.profile.as_deref().map(|name| {
        use roamgate_connections::agent_profiles::shared::profile_named;
        use roamgate_connections::agent_profiles::store::{
            default_launch_profile, profiles_list, profiles_of, with_launch,
        };
        let list = profiles_list(&profiles_of(settings.as_ref()));
        profile_named(&list, Some(name))
            .map(|profile| with_launch(&profile, &default_launch_profile(settings.as_ref())))
            .ok_or_else(|| format!("no profile is named {name}"))
    });
    let profile = match &named {
        Some(Ok(profile)) => profile.clone(),
        _ => profile_for_session(settings.as_ref(), None, None),
    };
    let command = match named.map(|named| {
        named.and_then(|profile| {
            roamgate_connections::agent_profiles::store::profile_command(&profile, &home())
        })
    }) {
        Some(command) => command,
        None => default_command(settings.as_ref(), &home()),
    };
    let command = match command {
        Ok(command) => command,
        Err(error) => {
            eprintln!("roamgate debug claude-launch: the default profile cannot start: {error}");
            return 1;
        }
    };
    // As the conversation service's `profile_of_for`: a plain profile, or
    // one of another agent, starts the driver's own program.
    let start_profile = (!command.plain && command.agent == "claude").then(|| StartProfile {
        program: command.program.clone(),
        env: command.env.clone().into_iter().collect(),
        unset: command.unset.clone(),
    });
    let cwd = args.cwd.clone().unwrap_or_else(|| {
        std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let start = holder_start_command(&StartOptions {
        session_id: args
            .session
            .clone()
            .unwrap_or_else(|| SESSION_PLACEHOLDER.into()),
        pane_id: None,
        cwd: cwd.clone(),
        flags: None,
        api_key_answer: None,
        profile: start_profile,
    });
    let (mut env, cwd, api_key) = roamgate_agent_client::hold::conversation_start_env(&start);
    if args.session.is_some()
        && let Some(event) = roamgate_agent_client::hold::run_on_session_dir(&start, &mut env)
    {
        eprintln!("roamgate debug claude-launch: {event}");
    }
    let argv: Vec<String> = start
        .get("argv")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let Some(program) = argv.first().cloned() else {
        eprintln!("roamgate debug claude-launch: the start command has no program");
        return 1;
    };

    let Some(exec) = args.exec else {
        let before: BTreeSet<String> = std::env::vars_os()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        let set: Vec<&String> = start
            .get("set")
            .and_then(Value::as_object)
            .map(|set| set.keys().collect())
            .unwrap_or_default();
        let removed: Vec<&String> = before
            .iter()
            .filter(|name| !env.contains_key(*name))
            .collect();
        let other_agent = profile_agent(&profile) != "claude";
        let report = json!({
            "profile": command.profile,
            "agent": command.agent,
            "plain": command.plain,
            "program": program,
            "argv": argv,
            "cwd": cwd,
            "config_dir": env.get("CLAUDE_CONFIG_DIR"),
            "set": set,
            "removed": removed,
            "api_key": if api_key.is_empty() { Value::Null } else { Value::String(api_key) },
            "note": other_agent.then_some(
                "the default profile is another agent's: a claude start takes the account \
                 chain's first claude account with headroom when there is a chain, else plain claude"
            ),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
        return 0;
    };

    let mut process = std::process::Command::new(&program);
    process.args(&exec).current_dir(&cwd).env_clear().envs(&env);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = process.exec();
        eprintln!("roamgate debug claude-launch: {program} did not start: {error}");
        127
    }
    #[cfg(not(unix))]
    {
        match process.status() {
            Ok(status) => status
                .code()
                .map_or(1, |code| u8::try_from(code).unwrap_or(1)),
            Err(error) => {
                eprintln!("roamgate debug claude-launch: {program} did not start: {error}");
                127
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn exec_takes_every_word_after_it() {
        let args = parse(&strings(&[
            "--cwd", "/tmp", "--exec", "--", "auth", "--cwd",
        ]))
        .unwrap();
        assert_eq!(args.cwd.as_deref(), Some("/tmp"));
        assert_eq!(args.exec, Some(strings(&["auth", "--cwd"])));
    }

    #[test]
    fn an_unknown_argument_is_refused() {
        assert!(parse(&strings(&["--connection"])).is_err());
    }
}
