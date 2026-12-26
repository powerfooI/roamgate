//! The front owns both pipes. Losing a core or a browser never closes stdin.
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use roamgate_agent_client::hold::{conversation_start_env, new_or_resumed};
use roamgate_conversation::driver::{BoxFuture, HeadlessProcess, ProtocolDriver, StartOptions};
use roamgate_conversation::headless::{HeadlessSpawnOptions, SpawnHeadless};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

pub(super) struct Local(pub Arc<dyn ProtocolDriver>);

struct Process {
    pid: Option<u32>,
    input: Mutex<Option<mpsc::Sender<String>>>,
    output: tokio::sync::Mutex<BufReader<tokio::process::ChildStdout>>,
    stop: CancellationToken,
    exit: watch::Receiver<Option<i32>>,
}

impl SpawnHeadless for Local {
    fn spawn(
        &self,
        options: HeadlessSpawnOptions,
    ) -> BoxFuture<'_, Result<Option<Arc<dyn HeadlessProcess>>, String>> {
        Box::pin(async move {
            if options.attach_only {
                return Ok(None);
            }
            if options.signal.is_some_and(|s| s.is_cancelled()) {
                return Err("Start cancelled".into());
            }
            let command = self.0.start_command(&StartOptions {
                cwd: options.cwd.clone(),
                session_id: options.session_id,
                ..Default::default()
            });
            let argv: Vec<String> =
                serde_json::from_value(command["argv"].clone()).map_err(|e| e.to_string())?;
            let (mut env, _, _) = conversation_start_env(&command);
            env.retain(|name, _| {
                let key = name.to_ascii_uppercase();
                !key.starts_with("HERDR_") && !key.starts_with("ROAMGATE_") && key != "PWD"
            });
            let argv = if self.0.agent() == "claude" {
                new_or_resumed(&argv, &env, &options.cwd)
            } else {
                argv
            };
            let (program, args) = argv.split_first().ok_or("Missing agent command")?;
            // Resolve against the server's PATH, never the selected project.
            let path = roamgate_claude::driver::which(program)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| format!("{program} is not installed on the server PATH"))?;
            let mut child = tokio::process::Command::new(path)
                .args(args)
                .current_dir(&options.cwd)
                .env_clear()
                .envs(env)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| format!("Could not start {program}: {e}"))?;
            let pid = child.id();
            let output = tokio::sync::Mutex::new(BufReader::new(child.stdout.take().unwrap()));
            let mut stdin = child.stdin.take().unwrap();
            let (input, mut lines) = mpsc::channel::<String>(64);
            let (done, exit) = watch::channel(None);
            let stop = CancellationToken::new();
            let cancelled = stop.clone();
            let kill = stop.clone();
            tokio::spawn(async move {
                let writer = tokio::spawn(async move {
                    while let Some(line) = lines.recv().await {
                        if stdin.write_all(line.as_bytes()).await.is_err() {
                            cancelled.cancel();
                            break;
                        }
                    }
                });
                let status = tokio::select! {
                    status = child.wait() => status,
                    _ = kill.cancelled() => {
                        let _ = child.start_kill();
                        child.wait().await
                    }
                };
                writer.abort();
                done.send_replace(Some(status.ok().and_then(|s| s.code()).unwrap_or(-1)));
            });
            Ok(Some(Arc::new(Process {
                pid,
                input: Mutex::new(Some(input)),
                output,
                stop,
                exit,
            }) as Arc<dyn HeadlessProcess>))
        })
    }
}

impl HeadlessProcess for Process {
    fn next_line(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let mut out = self.output.lock().await;
            let mut line = String::new();
            let mut exit = self.exit.clone();
            // Drain buffered output on exit even if a grandchild inherited the pipe.
            let mut reader = (&mut *out).take(8 * 1024 * 1024);
            let read = tokio::select! {
                biased;
                result = reader.read_line(&mut line) => result,
                _ = exit.wait_for(Option::is_some) => return None,
            };
            match read {
                Ok(0) => None,
                Ok(_) if reader.limit() > 0 => Some(line.trim_end_matches(['\r', '\n']).to_owned()),
                _ => {
                    self.kill();
                    None
                }
            }
        })
    }
    fn write(&self, line: &str) -> Result<(), String> {
        self.input
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("Agent stopped")?
            .try_send(line.to_owned())
            .map_err(|e| format!("Agent input: {e}"))
    }
    fn end(&self) {
        self.input.lock().unwrap().take();
    }
    fn kill(&self) {
        self.stop.cancel();
    }
    fn pid(&self) -> Option<u32> {
        self.pid
    }
    fn exited(&self) -> BoxFuture<'_, i32> {
        Box::pin(async move {
            let mut exit = self.exit.clone();
            let _ = exit.wait_for(Option::is_some).await;
            (*exit.borrow()).unwrap_or(-1)
        })
    }
}
