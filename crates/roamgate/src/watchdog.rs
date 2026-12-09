//! The core's own look at its load: a WARN line when its resident memory
//! passes [`RSS_WARN_BYTES`] or a runtime worker stays busy for a minute,
//! with what it holds at that moment (its tasks, threads and the RPCs in
//! flight, by method). On 2026-12-09 a core ran at two pegged workers and
//! 3 GB for ten minutes with nothing in its log to say so.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use roamgate_base::env::ProcessEnv;
use roamgate_base::log::{LogFields, LogLevel, Logger, LoggerOptions, parse_log_level};
use serde_json::json;

/// Resident memory past which the core says so.
pub const RSS_WARN_BYTES: u64 = 1536 * 1024 * 1024;

/// How often the load is looked at.
const TICK: Duration = Duration::from_secs(10);

/// A worker this busy in a tick (of [`TICK`]) is busy for it.
const BUSY_SHARE: f64 = 0.95;

/// Busy ticks in a row that make a busy worker worth a line: a minute.
const BUSY_TICKS: u32 = 6;

/// While memory stays high or a worker busy, the line again at most this
/// often, or as soon as memory grew by [`RSS_WARN_STEP_BYTES`].
const REPEAT: Duration = Duration::from_secs(600);
const RSS_WARN_STEP_BYTES: u64 = 512 * 1024 * 1024;

/// The RPCs being answered, by method.
static IN_FLIGHT: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Default::default);

/// One RPC being answered, until dropped.
pub struct Flight(String);

impl Drop for Flight {
    fn drop(&mut self) {
        let mut flights = IN_FLIGHT.lock().unwrap();
        if let Some(count) = flights.get_mut(&self.0) {
            *count -= 1;
            if *count == 0 {
                flights.remove(&self.0);
            }
        }
    }
}

/// Counts an RPC of `method` in flight while the result lives.
pub fn in_flight(method: &str) -> Flight {
    *IN_FLIGHT
        .lock()
        .unwrap()
        .entry(method.to_owned())
        .or_default() += 1;
    Flight(method.to_owned())
}

/// The methods with the most RPCs in flight, most first, at most `n`.
pub fn top_in_flight(n: usize) -> Vec<(String, usize)> {
    let mut top: Vec<(String, usize)> = IN_FLIGHT
        .lock()
        .unwrap()
        .iter()
        .map(|(method, count)| (method.clone(), *count))
        .collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(n);
    top
}

/// The process's resident memory, in bytes (Linux; None elsewhere).
pub fn resident_bytes() -> Option<u64> {
    status_field("VmRSS:").map(|kb| kb * 1024)
}

/// A number of `/proc/self/status` (its first word: kB for sizes).
fn status_field(name: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
}

fn thread_count() -> Option<u64> {
    status_field("Threads:")
}

/// What one look found, to decide on a line.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Look {
    pub rss: Option<u64>,
    /// Each worker's busy time in the tick, in seconds.
    pub busy: Vec<f64>,
}

/// The decisions between looks: which workers have been busy how long,
/// and when each line was last given.
#[derive(Debug, Default)]
pub struct Watch {
    busy_ticks: Vec<u32>,
    rss_warned: Option<(u64, f64)>,
    busy_warned: Option<f64>,
}

/// Why a look is worth a line.
#[derive(Debug, PartialEq)]
pub enum Alarm {
    Memory,
    Busy { workers: Vec<usize> },
}

impl Watch {
    /// The alarms of `look`, taken at `now_s` seconds, `tick_s` after the
    /// previous one.
    pub fn look(&mut self, look: &Look, tick_s: f64, now_s: f64) -> Vec<Alarm> {
        let mut alarms = Vec::new();
        if let Some(rss) = look.rss {
            if rss >= RSS_WARN_BYTES {
                let again = match self.rss_warned {
                    None => true,
                    Some((at_rss, at)) => {
                        rss >= at_rss + RSS_WARN_STEP_BYTES || now_s - at >= REPEAT.as_secs_f64()
                    }
                };
                if again {
                    self.rss_warned = Some((rss, now_s));
                    alarms.push(Alarm::Memory);
                }
            } else {
                self.rss_warned = None;
            }
        }
        self.busy_ticks.resize(look.busy.len(), 0);
        for (ticks, busy) in self.busy_ticks.iter_mut().zip(&look.busy) {
            if *busy >= tick_s * BUSY_SHARE {
                *ticks += 1;
            } else {
                *ticks = 0;
            }
        }
        let workers: Vec<usize> = self
            .busy_ticks
            .iter()
            .enumerate()
            .filter(|(_, ticks)| **ticks >= BUSY_TICKS)
            .map(|(worker, _)| worker)
            .collect();
        if workers.is_empty() {
            self.busy_warned = None;
        } else if self
            .busy_warned
            .is_none_or(|at| now_s - at >= REPEAT.as_secs_f64())
        {
            self.busy_warned = Some(now_s);
            alarms.push(Alarm::Busy { workers });
        }
        alarms
    }
}

fn logger() -> Logger {
    let level = roamgate_base::env::roamgate_env(&ProcessEnv, "LOG_LEVEL")
        .and_then(|value| parse_log_level(&value).ok())
        .unwrap_or(LogLevel::Info);
    Logger::with(LoggerOptions {
        level: Some(level),
        scope: Some("core.watchdog".into()),
        ..LoggerOptions::default()
    })
}

/// Looks at the core's load every [`TICK`] on the current runtime, first
/// running `collect` (the allocator's: let the OS have back what was
/// freed) when given.
pub fn start(collect: Option<fn()>) {
    let handle = tokio::runtime::Handle::current();
    tokio::spawn(async move {
        let metrics = handle.metrics();
        let logger = logger();
        let started = std::time::Instant::now();
        let mut watch = Watch::default();
        let busy_of = |metrics: &tokio::runtime::RuntimeMetrics| -> Vec<Duration> {
            (0..metrics.num_workers())
                .map(|worker| metrics.worker_total_busy_duration(worker))
                .collect()
        };
        let mut before = busy_of(&metrics);
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        let mut last = std::time::Instant::now();
        loop {
            interval.tick().await;
            if let Some(collect) = collect {
                collect();
            }
            let now = std::time::Instant::now();
            let tick_s = now.duration_since(last).as_secs_f64();
            last = now;
            let after = busy_of(&metrics);
            let busy: Vec<f64> = after
                .iter()
                .zip(before.iter().chain(std::iter::repeat(&Duration::ZERO)))
                .map(|(a, b)| a.saturating_sub(*b).as_secs_f64())
                .collect();
            before = after;
            let look = Look {
                rss: resident_bytes(),
                busy,
            };
            let alarms = watch.look(&look, tick_s, started.elapsed().as_secs_f64());
            for alarm in alarms {
                let mut fields = LogFields::new();
                if let Some(rss) = look.rss {
                    fields.insert("rss_mb".into(), json!(rss / (1024 * 1024)));
                }
                fields.insert("tasks".into(), json!(metrics.num_alive_tasks()));
                fields.insert("workers".into(), json!(metrics.num_workers()));
                fields.insert("queued".into(), json!(metrics.global_queue_depth()));
                if let Some(threads) = thread_count() {
                    fields.insert("threads".into(), json!(threads));
                }
                let rpcs: Vec<String> = top_in_flight(8)
                    .into_iter()
                    .map(|(method, count)| format!("{method}x{count}"))
                    .collect();
                fields.insert("rpcs_in_flight".into(), json!(rpcs.join(",")));
                match alarm {
                    Alarm::Memory => logger.warn("core memory is high", Some(&fields)),
                    Alarm::Busy { workers } => {
                        fields.insert("busy_workers".into(), json!(workers));
                        logger.warn("core workers busy for over a minute", Some(&fields));
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn memory_past_the_mark_is_said_once_then_on_growth_or_later() {
        let mut watch = Watch::default();
        let look = |rss| Look {
            rss: Some(rss),
            busy: vec![],
        };
        assert!(watch.look(&look(GB), 10.0, 0.0).is_empty());
        assert_eq!(watch.look(&look(2 * GB), 10.0, 10.0), vec![Alarm::Memory]);
        assert!(watch.look(&look(2 * GB), 10.0, 20.0).is_empty());
        assert_eq!(watch.look(&look(3 * GB), 10.0, 30.0), vec![Alarm::Memory]);
        assert_eq!(watch.look(&look(3 * GB), 10.0, 640.0), vec![Alarm::Memory]);
        // Down and up again: said again.
        assert!(watch.look(&look(GB), 10.0, 650.0).is_empty());
        assert_eq!(watch.look(&look(2 * GB), 10.0, 660.0), vec![Alarm::Memory]);
    }

    #[test]
    fn a_worker_busy_a_whole_minute_is_said() {
        let mut watch = Watch::default();
        let look = |busy: Vec<f64>| Look { rss: None, busy };
        for tick in 0..5 {
            assert!(
                watch
                    .look(&look(vec![10.0, 2.0]), 10.0, tick as f64 * 10.0)
                    .is_empty()
            );
        }
        assert_eq!(
            watch.look(&look(vec![9.9, 2.0]), 10.0, 50.0),
            vec![Alarm::Busy { workers: vec![0] }]
        );
        assert!(watch.look(&look(vec![10.0, 2.0]), 10.0, 60.0).is_empty());
        // A pause starts the count again.
        assert!(watch.look(&look(vec![1.0, 2.0]), 10.0, 70.0).is_empty());
        for tick in 8..13 {
            assert!(
                watch
                    .look(&look(vec![10.0, 10.0]), 10.0, tick as f64 * 10.0)
                    .is_empty()
            );
        }
    }

    #[test]
    fn rpcs_in_flight_are_counted_by_method() {
        let a = in_flight("watchdog.test.a");
        let b = in_flight("watchdog.test.a");
        let c = in_flight("watchdog.test.b");
        let top = top_in_flight(usize::MAX);
        assert!(top.contains(&("watchdog.test.a".into(), 2)));
        assert!(top.contains(&("watchdog.test.b".into(), 1)));
        drop((a, b, c));
        assert!(
            !top_in_flight(usize::MAX)
                .iter()
                .any(|(m, _)| m.starts_with("watchdog.test."))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_its_own_resident_memory() {
        assert!(resident_bytes().is_some_and(|rss| rss > 0));
    }
}
