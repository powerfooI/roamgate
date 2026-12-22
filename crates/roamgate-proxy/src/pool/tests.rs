use std::sync::atomic::{AtomicI64, Ordering};

use roamgate_accounts::UsageWindow;
use roamgate_accounts::chain::Lines;

use super::*;

const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

fn iso(ms: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn window(label: &str, utilization: f64, resets_at: i64) -> UsageWindow {
    UsageWindow {
        label: label.into(),
        utilization,
        resets_at: Some(iso(resets_at)),
    }
}

fn account(name: &str, windows: Vec<UsageWindow>) -> PoolMember {
    PoolMember {
        member: Member {
            name: name.into(),
            agent: "claude".into(),
            signed_in: true,
            windows,
            history: Vec::new(),
            lines: None,
            read_at: Some(NOW),
        },
        target: Target::Account(PathBuf::from(format!("/accounts/claude/{name}"))),
    }
}

struct Fixed(Mutex<PoolView>, Mutex<HashMap<String, String>>);

impl PoolSource for Fixed {
    fn view(&self, _now_ms: i64) -> PoolView {
        self.0.lock().unwrap().clone()
    }

    fn pin(&self, session: &str) -> Option<String> {
        self.1.lock().unwrap().get(session).cloned()
    }
}

impl Fixed {
    fn pin_to(&self, session: &str, member: &str) {
        self.1.lock().unwrap().insert(session.into(), member.into());
    }
}

fn pool(members: Vec<PoolMember>) -> (Pool, Arc<Fixed>, Arc<AtomicI64>) {
    let source = Arc::new(Fixed(
        Mutex::new(PoolView {
            chain: Chain {
                lines: Lines {
                    five_hour: 90.0,
                    weekly: 98.0,
                },
                ..Chain::default()
            },
            members,
            hold_ms: 15 * 60_000,
        }),
        Mutex::default(),
    ));
    let clock = Arc::new(AtomicI64::new(NOW));
    let time = clock.clone();
    let pool = Pool::with_clock(
        source.clone(),
        Arc::new(move || time.load(Ordering::SeqCst)),
    );
    (pool, source, clock)
}

fn names(pick: &Pick) -> Vec<String> {
    match pick {
        Pick::Members(members) => members.iter().map(|m| m.name().to_owned()).collect(),
        Pick::Full { .. } => Vec::new(),
    }
}

fn four() -> Vec<PoolMember> {
    vec![
        account("office", vec![window("5h", 10.0, NOW + HOUR)]),
        account("work", vec![window("5h", 10.0, NOW + HOUR)]),
        PoolMember {
            target: Target::Model("astra".into()),
            ..account("model:astra", vec![window("5h", 10.0, NOW + HOUR)])
        },
        account("perso", vec![window("7d", 10.0, NOW + 48 * HOUR)]),
    ]
}

#[test]
fn a_new_conversation_takes_the_first_with_room() {
    let (pool, _, _) = pool(four());
    assert_eq!(
        names(&pool.pick(Some("a"))),
        ["office", "work", "model:astra", "perso"]
    );
}

#[test]
fn a_conversation_stays_on_its_member() {
    let (pool, source, _) = pool(four());
    pool.served(Some("a"), "work");
    assert_eq!(names(&pool.pick(Some("a")))[0], "work");
    // Still open, even with little room: it stays.
    source.0.lock().unwrap().members[1].member.windows = vec![window("5h", 88.0, NOW + HOUR)];
    assert_eq!(names(&pool.pick(Some("a")))[0], "work");
    // Past its line: it leaves.
    source.0.lock().unwrap().members[1].member.windows = vec![window("5h", 90.0, NOW + HOUR)];
    assert_eq!(
        names(&pool.pick(Some("a"))),
        ["office", "model:astra", "perso"]
    );
}

#[test]
fn new_conversations_spread_once_room_is_shared() {
    let mut members = four();
    // 8 points under its line: room for one conversation's share, then
    // under the target margin.
    members[0].member.windows = vec![window("5h", 82.0, NOW + HOUR)];
    let (pool, _, _) = pool(members);
    assert_eq!(names(&pool.pick(Some("a")))[0], "office");
    pool.served(Some("a"), "office");
    assert_eq!(names(&pool.pick(Some("b")))[0], "office");
    pool.served(Some("b"), "office");
    assert_eq!(names(&pool.pick(Some("c")))[0], "work");
}

#[test]
fn a_refusal_cools_the_member_until_its_reset() {
    let (pool, _, clock) = pool(four());
    pool.refused("office", NOW + 60_000);
    assert_eq!(names(&pool.pick(Some("a")))[0], "work");
    clock.store(NOW + 61_000, Ordering::SeqCst);
    assert_eq!(names(&pool.pick(Some("a")))[0], "office");
}

#[test]
fn astra_only_after_the_first_accounts() {
    let mut members = four();
    members[0].member.windows = vec![window("5h", 95.0, NOW + HOUR)];
    members[1].member.windows = vec![window("5h", 91.0, NOW + HOUR)];
    let (pool, _, _) = pool(members);
    assert_eq!(names(&pool.pick(Some("a"))), ["model:astra", "perso"]);
}

#[test]
fn a_conversation_returns_once_an_earlier_member_reset() {
    let mut members = four();
    members[0].member.windows = vec![window("5h", 95.0, NOW + HOUR)];
    let (pool, source, clock) = pool(members);
    assert_eq!(names(&pool.pick(Some("a")))[0], "work");
    pool.served(Some("a"), "work");
    // office's window reset, but within the dwell: stays.
    let later = NOW + 5 * 60_000;
    clock.store(later, Ordering::SeqCst);
    {
        let mut view = source.0.lock().unwrap();
        view.members[0].member.windows = vec![window("5h", 2.0, later + 5 * HOUR - 60_000)];
        view.members[0].member.read_at = Some(later);
    }
    assert_eq!(names(&pool.pick(Some("a")))[0], "work");
    // After the dwell: back.
    let later = NOW + 20 * 60_000;
    clock.store(later, Ordering::SeqCst);
    source.0.lock().unwrap().members[0].member.read_at = Some(later);
    assert_eq!(names(&pool.pick(Some("a")))[0], "office");
}

#[test]
fn perso_without_a_five_hour_window_is_judged_on_its_week() {
    let mut members = four();
    for member in &mut members[..3] {
        member.member.windows = vec![window("5h", 100.0, NOW + HOUR)];
    }
    let (pool, source, _) = pool(members);
    assert_eq!(names(&pool.pick(None)), ["perso"]);
    source.0.lock().unwrap().members[3].member.windows = vec![window("7d", 98.0, NOW + 2 * HOUR)];
    match pool.pick(None) {
        Pick::Full { frees } => assert_eq!(frees, Some((NOW + HOUR, "office".into()))),
        Pick::Members(members) => panic!("not full: {members:?}"),
    }
}

#[test]
fn signed_out_members_are_skipped() {
    let mut members = four();
    members[0].member.signed_in = false;
    let (pool, _, _) = pool(members);
    assert_eq!(names(&pool.pick(None))[0], "work");
}

#[test]
fn refusal_headers_say_until_when() {
    let mut headers = http::HeaderMap::new();
    assert_eq!(refusal_until(&headers, NOW), NOW + DEFAULT_COOLDOWN_MS);
    headers.insert("retry-after", "30".parse().unwrap());
    assert_eq!(refusal_until(&headers, NOW), NOW + 30_000);
    let reset = NOW / 1000 + 3600;
    headers.insert(
        "anthropic-ratelimit-unified-reset",
        reset.to_string().parse().unwrap(),
    );
    assert_eq!(refusal_until(&headers, NOW), reset * 1000);
}

#[test]
fn the_hold_comes_from_the_settings() {
    assert_eq!(hold_minutes(None), DEFAULT_HOLD_MINUTES);
    let settings = serde_json::json!({"profiles": {"proxy": {"hold_when_full_minutes": 0}}});
    assert_eq!(hold_minutes(Some(&settings)), 0);
}

#[test]
fn a_pinned_session_is_served_by_its_member() {
    let (pool, source, _) = pool(four());
    source.pin_to("pinned", "perso");
    // office has the most room, but the pin holds; the others follow
    // for a refusal.
    assert_eq!(
        names(&pool.pick(Some("pinned"))),
        ["perso", "office", "work", "model:astra"]
    );
    assert_eq!(pool.pinned_to(Some("pinned")).as_deref(), Some("perso"));
    // Even when the conversation was on another member before the pin.
    pool.served(Some("moved"), "office");
    source.pin_to("moved", "perso");
    assert_eq!(names(&pool.pick(Some("moved")))[0], "perso");
    // Unpinned sessions keep the pool's pick.
    assert_eq!(names(&pool.pick(Some("free")))[0], "office");
    assert_eq!(pool.pinned_to(Some("free")), None);
}

#[test]
fn a_pinned_session_stays_past_the_lines_until_the_hard_cap() {
    let mut members = four();
    members[3].member.windows = vec![window("7d", 99.0, NOW + 48 * HOUR)];
    let (pool, source, _) = pool(members);
    source.pin_to("pinned", "perso");
    // Past perso's weekly line (98), under the hard cap: it stays.
    assert_eq!(names(&pool.pick(Some("pinned")))[0], "perso");
    // An unpinned one leaves perso out.
    assert!(!names(&pool.pick(Some("free"))).contains(&"perso".to_string()));
    // At the hard cap it moves on, as the chain moves a pinned session.
    source.0.lock().unwrap().members[3].member.windows = vec![window("7d", 100.0, NOW + HOUR)];
    assert_eq!(
        names(&pool.pick(Some("pinned"))),
        ["office", "work", "model:astra"]
    );
}

#[test]
fn a_refused_pinned_member_sends_the_session_on() {
    let (pool, source, clock) = pool(four());
    source.pin_to("pinned", "perso");
    pool.refused("perso", NOW + 60_000);
    assert_eq!(
        names(&pool.pick(Some("pinned"))),
        ["office", "work", "model:astra"]
    );
    // Back once the cooldown ends.
    clock.store(NOW + 61_000, Ordering::SeqCst);
    assert_eq!(names(&pool.pick(Some("pinned")))[0], "perso");
}

#[test]
fn a_pin_to_a_profile_outside_the_pool_is_ignored() {
    let (pool, source, _) = pool(four());
    source.pin_to("pinned", "Proxy");
    assert_eq!(names(&pool.pick(Some("pinned")))[0], "office");
    assert_eq!(pool.pinned_to(Some("pinned")), None);
}

#[test]
fn roamgate_reads_a_pin_as_soon_as_it_changes() {
    let home = tempfile::tempdir().unwrap();
    let root = roamgate_connections::agent_profiles::store::data_root_for(home.path());
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("session-profiles.json");
    let write = |sessions: serde_json::Value| {
        std::fs::write(
            &file,
            serde_json::json!({"version": 1, "sessions": sessions}).to_string(),
        )
        .unwrap();
    };
    write(serde_json::json!({
        "a": {"profile": "perso", "at": "2026-12-22T10:00:00.000Z", "pinned": true},
        "b": {"profile": "office", "at": "2026-12-22T10:00:00.000Z"},
    }));
    let source = RoamgateSource::new(home.path().to_path_buf());
    assert_eq!(source.pin("a").as_deref(), Some("perso"));
    // A choice without the pin is no pin.
    assert_eq!(source.pin("b"), None);
    assert_eq!(source.pin("c"), None);
    // A live switch: the very next request sees it.
    write(serde_json::json!({
        "a": {"profile": "work", "at": "2026-12-22T10:00:01.000Z", "pinned": true},
        "b": {"profile": "office", "at": "2026-12-22T10:00:00.000Z", "pinned": true},
    }));
    assert_eq!(source.pin("a").as_deref(), Some("work"));
    assert_eq!(source.pin("b").as_deref(), Some("office"));
    // Unpinned again.
    write(serde_json::json!({
        "a": {"profile": "work", "at": "2026-12-22T10:00:02.000Z"},
    }));
    assert_eq!(source.pin("a"), None);
}
