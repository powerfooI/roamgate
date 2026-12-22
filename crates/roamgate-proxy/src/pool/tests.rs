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

struct Fixed(Mutex<PoolView>);

impl PoolSource for Fixed {
    fn view(&self, _now_ms: i64) -> PoolView {
        self.0.lock().unwrap().clone()
    }
}

fn pool(members: Vec<PoolMember>) -> (Pool, Arc<Fixed>, Arc<AtomicI64>) {
    let source = Arc::new(Fixed(Mutex::new(PoolView {
        chain: Chain {
            lines: Lines {
                five_hour: 90.0,
                weekly: 98.0,
            },
            ..Chain::default()
        },
        members,
        hold_ms: 15 * 60_000,
    })));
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
