//! A connection's node page, from the server (docs/DEPLOYMENT.md, Node
//! pages): `connections.node_status` (the node link's state, the page the
//! settings name and whether it answers) and `POST /api/node-setup`
//! (roamgate-cli's `setup node` flow run here, its progress streamed as
//! JSON lines), the profile service and the settings family the state it
//! changes.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roamgate_base::env::{ProcessEnv, roamgate_env};
use roamgate_base::node_pages::{self, NodePage};
use roamgate_channel::family::FamilyContext;
use roamgate_channel::peer::{BodyReceiver, BoxFuture, HttpRequest, HttpResponse};
use roamgate_channel::protocol::RpcError;
use roamgate_cli::setup_node::cli::{Line, RealChecks, home_platform, public_dir_of, ssh_hosts};
use roamgate_cli::setup_node::{Home, HomeState, Progress, SetupOptions, Step};
use roamgate_connections::profiles::ConnectionProfile;
use serde_json::{Value, json};

use super::{Inner, Running};

/// The path of the setup.
pub const SETUP_PATH: &str = "/api/node-setup";

/// The connections whose setup runs now: one at a time each.
static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

struct ServerState {
    running: Running,
    cx: FamilyContext,
}

impl HomeState for ServerState {
    fn profiles(&self) -> roamgate_cli::BoxFuture<Result<Vec<ConnectionProfile>, String>> {
        let profiles = self.running.service.list().map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .filter_map(|id| self.running.service.profile(id))
                .collect()
        });
        Box::pin(async move { profiles })
    }

    fn put_profile(
        &self,
        profile: ConnectionProfile,
        existing: bool,
    ) -> roamgate_cli::BoxFuture<Result<(), String>> {
        let running = self.running.clone();
        let cx = self.cx.clone();
        Box::pin(async move {
            let id = profile.id().to_owned();
            let result = if existing {
                running.service.update(json!(id), profile.to_value()).await
            } else {
                running.service.create(profile.to_value()).await
            };
            // The front's copy follows, as after a browser's change.
            let _ = cx.reverse("host.status", Inner::list(&running)).await;
            result.map(|_| ()).map_err(|error| error.message)
        })
    }

    fn node_pages(&self) -> roamgate_cli::BoxFuture<Result<BTreeMap<String, NodePage>, String>> {
        let cx = self.cx.clone();
        Box::pin(async move {
            let settings = crate::families::settings::read_shared(&cx).await;
            Ok(node_pages::parse(settings.get(node_pages::SECTION)))
        })
    }

    fn set_node_page(
        &self,
        id: String,
        page: Option<NodePage>,
    ) -> roamgate_cli::BoxFuture<Result<(), String>> {
        let cx = self.cx.clone();
        Box::pin(async move {
            crate::families::settings::update_shared(
                &cx,
                json!({"method": "node_setup", "connection_id": id}),
                |current| Some(node_pages::with_page(current.as_map(), &id, page.as_ref())),
            )
            .await
            .map(|_| ())
            .map_err(|error| error.message)
        })
    }

    fn link_status(&self, id: &str) -> Option<Value> {
        let runtime = self.running.manager.current_runtime(id).ok().flatten()?;
        runtime.node_status().map(|status| status.to_value())
    }
}

/// The home's origin a browser's request came to.
fn request_origin(request: &HttpRequest) -> Option<String> {
    let header = |name: &str| super::super::update::header(request, name);
    if let Some(origin) = header("origin").and_then(|origin| node_pages::normalize_origin(&origin))
    {
        return Some(origin);
    }
    let host = header("x-forwarded-host").or_else(|| header("host"))?;
    let scheme = header("x-forwarded-proto").unwrap_or_else(|| "http".into());
    node_pages::normalize_origin(&format!("{scheme}://{}", host.split(',').next()?.trim()))
}

/// The home of a server-side run.
fn server_home(running: Running, cx: FamilyContext, request_origin: Option<String>) -> Home {
    let env = ProcessEnv;
    let front = super::super::update::front_executable(&env);
    let data = roamgate_base::paths::DataContext::from_env(&env);
    Home {
        version: crate::VERSION.to_owned(),
        public_dir: public_dir_of(&env, &front.path),
        executable: front.path,
        platform: home_platform(
            roamgate_exec::service::node_platform(),
            roamgate_exec::service::node_arch(),
        ),
        config_dir: data.data_root(),
        update_base: roamgate_cli::update::normalize_update_base_url(
            roamgate_env(&env, "UPDATE_BASE_URL").as_deref(),
        )
        .unwrap_or_else(|_| roamgate_cli::update::DEFAULT_UPDATE_BASE_URL.to_owned()),
        run_process: roamgate_cli::update::system_run_process(
            roamgate_exec::process::ProcessRunner::system(),
        ),
        runner: roamgate_exec::process::ProcessRunner::system(),
        state: Arc::new(ServerState { running, cx }),
        checks: Arc::new(RealChecks {
            version: crate::VERSION.to_owned(),
        }),
        host: ssh_hosts(),
        request_origin,
    }
}

async fn read_body(body: Option<BodyReceiver>) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    if let Some(mut body) = body {
        while let Some(chunk) = body.chunk().await {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > 64 * 1024 {
                return Err("request body too large");
            }
        }
    }
    Ok(bytes)
}

fn text(status: u16, message: &str) -> HttpResponse {
    super::super::update::json_response(status, &json!({"error": message}))
}

/// `POST /api/node-setup` (`SetupOptions` as JSON): 200 with one JSON
/// line per step, then `{"summary": ...}`; 409 while the connection's
/// setup runs.
pub(super) fn http(
    inner: Arc<Inner>,
    cx: FamilyContext,
    request: HttpRequest,
    body: Option<BodyReceiver>,
) -> BoxFuture<Result<HttpResponse, RpcError>> {
    Box::pin(async move {
        let path = super::super::update::path_of(&request.url);
        if path != SETUP_PATH {
            return Ok(HttpResponse::status(404));
        }
        if !request.method.eq_ignore_ascii_case("POST") {
            return Ok(text(405, "method not allowed"));
        }
        // A custom header: a cross-site form cannot send it.
        if super::super::update::header(&request, "x-roamgate-node-setup").as_deref() != Some("1") {
            return Ok(text(403, "x-roamgate-node-setup: 1 is required"));
        }
        let bytes = match read_body(body).await {
            Ok(bytes) => bytes,
            Err(message) => return Ok(text(413, message)),
        };
        let options: SetupOptions = match serde_json::from_slice(&bytes) {
            Ok(options) => options,
            Err(error) => return Ok(text(400, &format!("bad setup options: {error}"))),
        };
        let running = match inner.running_or_wait().await {
            Ok(running) => running,
            Err(error) => return Ok(text(503, &error.message)),
        };
        let key = options.target.clone();
        {
            let mut guard = RUNNING.lock().unwrap();
            let set = guard.get_or_insert_with(HashSet::new);
            if !set.insert(key.clone()) {
                return Ok(text(409, &format!("a setup of {key} runs already")));
            }
        }
        roamgate_channel::core::note_served(&ProcessEnv, super::FAMILY, "http node-setup");
        let home = server_home(running, cx, request_origin(&request));
        let (lines, mut queued) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
        tokio::spawn(async move {
            while let Some(line) = queued.recv().await {
                if tx.send(line).await.is_err() {
                    break;
                }
            }
        });
        let step_lines = lines.clone();
        let progress: Progress = Arc::new(move |step: &Step| {
            let mut line = serde_json::to_vec(&Line::Step(step.clone())).unwrap_or_default();
            line.push(b'\n');
            let _ = step_lines.send(line);
        });
        tokio::spawn(async move {
            let summary = roamgate_cli::setup_node::setup(&home, &options, progress).await;
            let mut line = serde_json::to_vec(&Line::Done { summary }).unwrap_or_default();
            line.push(b'\n');
            let _ = lines.send(line);
            if let Some(set) = RUNNING.lock().unwrap().as_mut() {
                set.remove(&key);
            }
        });
        Ok(HttpResponse {
            status: 200,
            headers: vec![
                ("content-type".into(), "application/x-ndjson".into()),
                ("cache-control".into(), "no-store".into()),
                ("x-accel-buffering".into(), "no".into()),
            ],
            body: Some(rx),
        })
    })
}

/// `connections.node_status {id}`: the profile's node flag, its link's
/// state, the page the settings name and whether it answers now.
pub(super) async fn node_status(
    running: &Running,
    cx: &FamilyContext,
    params: &Value,
) -> Result<Value, RpcError> {
    let id = params
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::new("connection id is required"))?;
    let profile = running
        .service
        .profile(id)
        .ok_or_else(|| RpcError::new(format!("unknown connection: {id}")))?;
    let (node, ssh) = match &profile {
        ConnectionProfile::Ssh(ssh) => (ssh.node, !ssh.remote_platform_windows),
        ConnectionProfile::Local(_) => (false, false),
    };
    let link = running
        .manager
        .current_runtime(id)
        .ok()
        .flatten()
        .and_then(|runtime| runtime.node_status())
        .map(|status| status.to_value());
    let settings = crate::families::settings::read_shared(cx).await;
    let page = node_pages::parse(settings.get(node_pages::SECTION)).remove(id);
    // From the home, else as the node reports it (its page answers on the
    // host): a home on another network path may not reach the page.
    let page_up = match &page {
        Some(page) => {
            let mut up =
                roamgate_cli::setup_node::cli::origin_healthz(&page.origin, Duration::ZERO)
                    .await
                    .is_ok();
            if !up
                && let Some(link) = running
                    .manager
                    .current_runtime(id)
                    .ok()
                    .flatten()
                    .and_then(|runtime| runtime.node_link())
                && let Ok(reply) = link.page(Duration::from_secs(3)).await
            {
                up = reply
                    .page
                    .is_some_and(|reported| reported.public_origin == page.origin);
            }
            Some(up)
        }
        None => None,
    };
    Ok(json!({
        "id": id,
        "node_capable": ssh,
        "node": node,
        "link": link,
        "page": page.as_ref().map(NodePage::to_value),
        "page_up": page_up,
    }))
}
