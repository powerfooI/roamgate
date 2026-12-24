//! The account pool under load: about 40 Claude Code sessions with
//! subagents across the four members of the user's pool (office, work,
//! model:astra, perso), against fake upstreams that refuse with a usage
//! limit once an account's budget is spent. The pool's readings lag the
//! upstreams, as Roamgate's usage readings do.
//!
//! It shows that no request fails while any member has room, that a
//! conversation stays on its member until that member is full, and that a
//! request waits while every member is full: served when one frees within
//! the hold, refused with the first reset past it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use claude_code_proxy::{
    MessagesRequest,
    backend::{Backend, BackendOrder, BackendSettings, ClaudeUpstream, FailoverPolicy},
    config::AliasProvider,
    pool::{Pool, PoolMember, PoolSource, PoolView, Target, now_ms},
    provider::{CliHandlers, Provider, RequestContext},
    registry::Registry,
    request_identity::ConversationIdentity,
    server::{AppFeatures, app_with_pool},
};
use roamgate_accounts::UsageWindow;
use roamgate_accounts::chain::{Chain, Lines, Member};
use tower::util::ServiceExt;

const HOUR: i64 = 3_600_000;
const ASTRA: &str = "gpt-6.3-astra";
/// How stale the pool's readings are (ms).
const READING_LAG_MS: i64 = 150;

/// One account's budget at a fake upstream: requests it serves before its
/// usage limit, and those it served.
struct Budget {
    name: &'static str,
    limit: u64,
    used: AtomicU64,
    refused: AtomicU64,
    /// Usage-limit reset (epoch ms), for the refusal's header.
    resets_at: Mutex<i64>,
}

impl Budget {
    fn new(name: &'static str, limit: u64) -> Arc<Self> {
        Arc::new(Self {
            name,
            limit,
            used: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            resets_at: Mutex::new(now_ms() + HOUR),
        })
    }

    /// Takes one request's worth, or refuses as Anthropic does at a limit.
    fn take(&self) -> Result<(), Response> {
        let used = self.used.fetch_add(1, Ordering::SeqCst);
        if used >= self.limit {
            self.used.fetch_sub(1, Ordering::SeqCst);
            self.refused.fetch_add(1, Ordering::SeqCst);
            let reset = *self.resets_at.lock().unwrap() / 1000;
            return Err((
                StatusCode::TOO_MANY_REQUESTS,
                [
                    (header::CONTENT_TYPE, "application/json".to_string()),
                    (
                        header::HeaderName::from_static("anthropic-ratelimit-unified-reset"),
                        reset.to_string(),
                    ),
                ],
                r#"{"type":"error","error":{"type":"rate_limit_error","message":"usage limit"}}"#,
            )
                .into_response());
        }
        Ok(())
    }

    fn utilization(&self) -> f64 {
        self.used.load(Ordering::SeqCst) as f64 * 100.0 / self.limit as f64
    }

    /// Spent, or emptied by a reset at `resets_at`.
    fn set(&self, used: u64, resets_at: i64) {
        self.used.store(used, Ordering::SeqCst);
        *self.resets_at.lock().unwrap() = resets_at;
    }
}

const SSE: &str = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";

fn served() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/event-stream")],
        SSE,
    )
        .into_response()
}

/// Stands in for api.anthropic.com: one budget per account token.
async fn fake_anthropic(budgets: HashMap<String, Arc<Budget>>) -> String {
    let budgets = Arc::new(budgets);
    let app = Router::new().fallback(move |request: Request<Body>| {
        let budgets = budgets.clone();
        async move {
            let token = request
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("Bearer "))
                .unwrap_or_default()
                .to_owned();
            let Some(budget) = budgets.get(&token) else {
                return (StatusCode::UNAUTHORIZED, "unknown token").into_response();
            };
            // Upstream latency, so requests overlap.
            tokio::time::sleep(Duration::from_millis(5)).await;
            match budget.take() {
                Ok(()) => served(),
                Err(refusal) => refusal,
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

struct NoCli;
static NO_CLI: NoCli = NoCli;
impl CliHandlers for NoCli {
    fn login(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn device(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn status(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn logout(&self) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Stands in for the Codex backend serving astra, with its own budget.
struct FakeCodex {
    budget: Arc<Budget>,
    models_seen: Mutex<Vec<String>>,
}

impl FakeCodex {
    async fn answer(&self, body: &MessagesRequest) -> Response {
        self.models_seen
            .lock()
            .unwrap()
            .push(body.model.clone().unwrap_or_default());
        tokio::time::sleep(Duration::from_millis(5)).await;
        match self.budget.take() {
            Ok(()) => served(),
            Err(refusal) => refusal,
        }
    }
}

#[async_trait]
impl Provider for FakeCodex {
    fn name(&self) -> &'static str {
        "codex"
    }
    fn supported_models(&self) -> Vec<String> {
        vec!["gpt-6.2-astra".into(), ASTRA.into(), "gpt-6-luna".into()]
    }
    fn cli(&self) -> &'static dyn CliHandlers {
        &NO_CLI
    }
    async fn handle_messages(&self, body: MessagesRequest, _ctx: RequestContext) -> Response {
        self.answer(&body).await
    }
    async fn handle_messages_with_conversation_identity(
        &self,
        body: MessagesRequest,
        _ctx: RequestContext,
        _identity: Option<ConversationIdentity>,
    ) -> Response {
        self.answer(&body).await
    }
    async fn handle_count_tokens(&self, _body: MessagesRequest, _ctx: RequestContext) -> Response {
        (StatusCode::OK, r#"{"input_tokens":1}"#).into_response()
    }
}

/// The pool's view of the budgets, as Roamgate's readings give it: a
/// reading of each, at most `READING_LAG_MS` old.
struct Readings {
    members: Vec<(Arc<Budget>, Target, &'static str, Option<Lines>)>,
    chain: Chain,
    hold_ms: i64,
    cache: Mutex<Option<(i64, PoolView)>>,
    /// Sessions pinned to a member, as the account menu pins them.
    pins: Mutex<HashMap<String, String>>,
}

impl PoolSource for Readings {
    fn view(&self, now: i64) -> PoolView {
        let mut cache = self.cache.lock().unwrap();
        if let Some((at, view)) = cache.as_ref()
            && now - at < READING_LAG_MS
        {
            return view.clone();
        }
        let members = self
            .members
            .iter()
            .map(|(budget, target, label, lines)| PoolMember {
                member: Member {
                    name: budget.name.into(),
                    agent: "claude".into(),
                    signed_in: true,
                    windows: vec![UsageWindow {
                        label: (*label).into(),
                        utilization: budget.utilization(),
                        resets_at: Some(iso(*budget.resets_at.lock().unwrap())),
                    }],
                    history: Vec::new(),
                    lines: *lines,
                    read_at: Some(now),
                },
                target: target.clone(),
            })
            .collect();
        let view = PoolView {
            chain: self.chain.clone(),
            members,
            hold_ms: self.hold_ms,
        };
        *cache = Some((now, view.clone()));
        view
    }

    fn pin(&self, session: &str) -> Option<String> {
        self.pins.lock().unwrap().get(session).cloned()
    }
}

fn iso(ms: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

/// An account directory with its token, as Roamgate keeps it.
fn account_dir(root: &std::path::Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(".credentials.json"),
        serde_json::json!({"claudeAiOauth": {
            "accessToken": format!("token-{name}"),
            "expiresAt": now_ms() + 24 * HOUR,
        }})
        .to_string(),
    )
    .unwrap();
    dir
}

struct Fixture {
    app: Router,
    budgets: Vec<Arc<Budget>>,
    codex: Arc<FakeCodex>,
    readings: Arc<Readings>,
    _accounts: tempfile::TempDir,
}

impl Fixture {
    fn pin(&self, session: &str, member: &str) {
        self.readings
            .pins
            .lock()
            .unwrap()
            .insert(session.into(), member.into());
    }
}

/// The user's pool: office and work (5-hour line 90), astra (90, the
/// own Codex sign-in's reading), perso (no 5-hour window, weekly line 98).
async fn fixture(limits: [u64; 4], hold_ms: i64) -> Fixture {
    let accounts = tempfile::tempdir().unwrap();
    let office = Budget::new("office", limits[0]);
    let work = Budget::new("work", limits[1]);
    let astra = Budget::new("model:astra", limits[2]);
    let perso = Budget::new("perso", limits[3]);
    let base = fake_anthropic(HashMap::from([
        ("token-office".to_string(), office.clone()),
        ("token-work".to_string(), work.clone()),
        ("token-perso".to_string(), perso.clone()),
    ]))
    .await;
    let five = |line| {
        Some(Lines {
            five_hour: line,
            weekly: 98.0,
        })
    };
    let readings = Arc::new(Readings {
        members: vec![
            (
                office.clone(),
                Target::Account(account_dir(accounts.path(), "office")),
                "5h",
                five(90.0),
            ),
            (
                work.clone(),
                Target::Account(account_dir(accounts.path(), "work")),
                "5h",
                five(90.0),
            ),
            (
                astra.clone(),
                Target::Model("astra".into()),
                "5h",
                five(90.0),
            ),
            (
                perso.clone(),
                Target::Account(account_dir(accounts.path(), "perso")),
                "7d",
                None,
            ),
        ],
        chain: Chain {
            lines: Lines {
                five_hour: 94.0,
                weekly: 98.0,
            },
            ..Chain::default()
        },
        hold_ms,
        cache: Mutex::new(None),
        pins: Mutex::default(),
    });
    let codex = Arc::new(FakeCodex {
        budget: astra.clone(),
        models_seen: Mutex::new(Vec::new()),
    });
    let registry = Arc::new(Registry::from_providers(
        AliasProvider::Codex,
        [codex.clone() as Arc<dyn Provider>],
    ));
    let settings = BackendSettings {
        order: BackendOrder::new(vec![Backend::Claude, Backend::Codex]).unwrap(),
        failover: FailoverPolicy::default(),
        upstream: ClaudeUpstream::from_base_url(Some(&base)).unwrap(),
        upstreams: Default::default(),
    };
    let pool = Arc::new(Pool::new(readings.clone()));
    Fixture {
        app: app_with_pool(registry, None, AppFeatures::default(), settings, Some(pool)),
        budgets: vec![office, work, astra, perso],
        codex,
        readings,
        _accounts: accounts,
    }
}

fn request(session: &str, agent: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/v1/messages?beta=true")
        .header(header::CONTENT_TYPE, "application/json")
        // What Claude Code on the Proxy launch profile sends: the pane's own
        // account's token, which the pool replaces.
        .header(header::AUTHORIZATION, "Bearer pane-own-token")
        .header("x-claude-code-session-id", session);
    if let Some(agent) = agent {
        builder = builder.header("x-claude-code-agent-id", agent);
    }
    builder
        .body(Body::from(
            r#"{"model":"claude-opus-5-5","max_tokens":16,"stream":true,"messages":[{"role":"user","content":"hi"}]}"#,
        ))
        .unwrap()
}

/// One answer: its status, the member that served it, its body.
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Option<String>, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let account = response
        .headers()
        .get("x-claude-code-proxy-account")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, account, String::from_utf8_lossy(&body).into_owned())
}

const ORDER: [&str; 4] = ["office", "work", "model:astra", "perso"];

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn forty_sessions_with_subagents_across_the_pool() {
    const SESSIONS: usize = 40;
    const AGENTS: usize = 3; // the main agent and two subagents
    const TURNS: usize = 8;
    // Limits of 400 + 400 + 100 + 600: the 960 requests need office's
    // and work's, then astra's, then some of perso's.
    let fixture = fixture([400, 400, 100, 600], 60_000).await;
    let started = Instant::now();
    let mut tasks = Vec::new();
    for session in 0..SESSIONS {
        for agent in 0..AGENTS {
            let app = fixture.app.clone();
            tasks.push(tokio::spawn(async move {
                let session_id = format!("session-{session}");
                let agent_id = (agent > 0).then(|| format!("agent-{session}-{agent}"));
                let mut answers = Vec::new();
                for _ in 0..TURNS {
                    answers.push(send(&app, request(&session_id, agent_id.as_deref())).await);
                    // Claude Code thinks between turns.
                    tokio::time::sleep(Duration::from_millis(2 + (session % 5) as u64)).await;
                }
                ((session, agent), answers)
            }));
        }
    }
    let mut by_agent: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    let mut failures = Vec::new();
    for task in tasks {
        let (agent, answers) = task.await.unwrap();
        for (status, account, body) in answers {
            if status != StatusCode::OK {
                failures.push(format!("{agent:?}: {status} {body}"));
                continue;
            }
            by_agent
                .entry(agent)
                .or_default()
                .push(account.expect("a served answer names its account"));
        }
    }
    let elapsed = started.elapsed();
    let served: HashMap<&str, u64> = fixture
        .budgets
        .iter()
        .map(|budget| (budget.name, budget.used.load(Ordering::SeqCst)))
        .collect();
    let replayed: u64 = fixture
        .budgets
        .iter()
        .map(|budget| budget.refused.load(Ordering::SeqCst))
        .sum();
    let requests = SESSIONS * AGENTS * TURNS;
    // Stickiness: an agent's requests seldom move. The pool keeps a
    // conversation (the session) on its member, not each agent: while the
    // session's agents run at once, one served elsewhere moves the
    // session, and an agent can follow it to an earlier member that still
    // had room, so the moves are counted, not ordered.
    let mut moves = 0;
    for accounts in by_agent.values() {
        let mut own = 0;
        for pair in accounts.windows(2) {
            if pair[0] != pair[1] {
                assert!(ORDER.contains(&pair[1].as_str()), "{accounts:?}");
                own += 1;
            }
        }
        // At most once per member that filled up.
        assert!(own <= 3, "{accounts:?}");
        moves += own;
    }
    let kept = 1.0 - moves as f64 / requests as f64;
    println!(
        "pool load: {requests} requests from {SESSIONS} sessions x {AGENTS} agents in {elapsed:?}; \
         served {served:?}; {replayed} usage-limit refusals replayed on the next member; \
         {moves} member changes ({:.1}% of requests stayed on their conversation's member); \
         {} failures",
        kept * 100.0,
        failures.len()
    );
    assert!(failures.is_empty(), "failures: {failures:#?}");
    for name in ORDER {
        assert!(served[name] > 0, "{name} served nothing: {served:?}");
    }
    // Every request served while a member had room: no failure above. The
    // first members filled up to their limits, not further.
    assert!(served["office"] <= 400 && served["work"] <= 400);
    // Each agent moves at most once per member that filled up (three
    // here): every other request stayed where its conversation was.
    assert!(moves <= SESSIONS * AGENTS * 3, "{moves} moves");
    assert!(kept > 0.6, "only {kept} kept their member");
    // astra got the step's latest model.
    assert!(
        fixture
            .codex
            .models_seen
            .lock()
            .unwrap()
            .iter()
            .all(|model| model == ASTRA)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_pool_holds_then_serves_the_first_member_that_frees() {
    let fixture = fixture([100, 100, 100, 100], 5_000).await;
    let soon = now_ms() + 1_200;
    for budget in &fixture.budgets {
        budget.set(budget.limit, now_ms() + HOUR);
    }
    // work's window resets in a little over a second.
    fixture.budgets[1].set(100, soon);
    let app = fixture.app.clone();
    let work = fixture.budgets[1].clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1_200)).await;
        work.set(0, now_ms() + 5 * HOUR);
    });
    let started = Instant::now();
    let (status, account, body) = send(&app, request("held", None)).await;
    let waited = started.elapsed();
    println!("pool hold: served by {account:?} after {waited:?}");
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(account.as_deref(), Some("work"));
    assert!(waited >= Duration::from_millis(1_000), "{waited:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_pool_refuses_past_the_hold_with_the_first_reset() {
    let fixture = fixture([100, 100, 100, 100], 1_500).await;
    for budget in &fixture.budgets {
        budget.set(budget.limit, now_ms() + HOUR);
    }
    fixture.budgets[3].set(100, now_ms() + 2 * HOUR);
    let started = Instant::now();
    let (status, account, body) = send(&fixture.app, request("refused", None)).await;
    let waited = started.elapsed();
    println!("pool hold: refused after {waited:?}: {body}");
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(account, None);
    assert!(waited >= Duration::from_millis(1_400), "{waited:?}");
    assert!(
        body.contains("Every account of the proxy's pool is full"),
        "{body}"
    );
    assert!(body.contains("office, work, model:astra, perso"), "{body}");
    assert!(body.contains("The first to free is office"), "{body}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_hold_refuses_at_once() {
    let fixture = fixture([1, 1, 1, 1], 0).await;
    for budget in &fixture.budgets {
        budget.set(budget.limit, now_ms() + HOUR);
    }
    let started = Instant::now();
    let (status, _, _) = send(&fixture.app, request("now", None)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limit_before_the_reading_is_replayed_on_the_next_member() {
    let fixture = fixture([100, 100, 100, 100], 1_000).await;
    // A first request has the pool read the budgets...
    let (_, account, _) = send(&fixture.app, request("warm", None)).await;
    assert_eq!(account.as_deref(), Some("office"));
    // ...then office is spent upstream while the reading says 1%.
    fixture.budgets[0].used.store(100, Ordering::SeqCst);
    let (status, account, body) = send(&fixture.app, request("replayed", None)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(account.as_deref(), Some("work"));
    assert_eq!(fixture.budgets[0].refused.load(Ordering::SeqCst), 1);
    // And the conversation stays there.
    fixture.budgets[0].used.store(0, Ordering::SeqCst);
    let (_, account, _) = send(&fixture.app, request("replayed", None)).await;
    assert_eq!(account.as_deref(), Some("work"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn pinned_sessions_stay_on_their_account_under_load() {
    const SESSIONS: usize = 40;
    const PINNED: usize = 10;
    const AGENTS: usize = 3;
    const TURNS: usize = 8;
    let fixture = fixture([400, 400, 100, 600], 60_000).await;
    // A quarter of the sessions pinned to perso, the last of the chain: the
    // pool would send them to office, which has the most room.
    for session in 0..PINNED {
        fixture.pin(&format!("session-{session}"), "perso");
    }
    let mut tasks = Vec::new();
    for session in 0..SESSIONS {
        for agent in 0..AGENTS {
            let app = fixture.app.clone();
            tasks.push(tokio::spawn(async move {
                let session_id = format!("session-{session}");
                let agent_id = (agent > 0).then(|| format!("agent-{session}-{agent}"));
                let mut answers = Vec::new();
                for _ in 0..TURNS {
                    answers.push(send(&app, request(&session_id, agent_id.as_deref())).await);
                    tokio::time::sleep(Duration::from_millis(2 + (session % 5) as u64)).await;
                }
                (session, answers)
            }));
        }
    }
    let mut pinned_served = 0;
    let mut unpinned: HashMap<String, u64> = HashMap::new();
    for task in tasks {
        let (session, answers) = task.await.unwrap();
        for (status, account, body) in answers {
            assert_eq!(status, StatusCode::OK, "session-{session}: {body}");
            let account = account.expect("a served answer names its account");
            if session < PINNED {
                assert_eq!(account, "perso", "session-{session} left its pin");
                pinned_served += 1;
            } else {
                *unpinned.entry(account).or_default() += 1;
            }
        }
    }
    assert_eq!(pinned_served, PINNED * AGENTS * TURNS);
    // The others keep the pool's order: the first account first.
    assert!(
        unpinned.get("office").copied().unwrap_or(0) > 0,
        "{unpinned:?}"
    );
    assert!(fixture.budgets[3].used.load(Ordering::SeqCst) >= pinned_served as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pinned_account_at_its_hard_cap_sends_the_session_on() {
    let fixture = fixture([100, 100, 100, 100], 5_000).await;
    fixture.pin("pinned", "perso");
    // perso past its weekly line (98) but under the hard cap: it serves.
    fixture.budgets[3].set(99, now_ms() + HOUR);
    let (status, account, body) = send(&fixture.app, request("pinned", None)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(account.as_deref(), Some("perso"));
    // At its limit (the hard cap): the chain moves a pinned session on.
    fixture.budgets[3].set(100, now_ms() + HOUR);
    tokio::time::sleep(Duration::from_millis(READING_LAG_MS as u64 + 50)).await;
    let (status, account, body) = send(&fixture.app, request("pinned", None)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(account.as_deref(), Some("office"));
}
