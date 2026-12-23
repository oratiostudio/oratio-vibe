//! Short-term answers kept in memory, shared by the pages that ask for the same thing, and lost on quit.
//!
//! One read per key at a time (single flight): a second caller waits for the first and takes its answer. A caller says
//! how old an answer it accepts; with zero, only a read started at or after its request will do. Failures are not kept.
//!
//! Only the window's page reads use this. Approving a run, the hand-off, cleanup plans and actions, exports, the run
//! snapshot, the command line and MCP never do: they call the uncached functions, which take no cache at all.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

struct Held {
    started: Instant,
    at: SystemTime,
    value: String,
}

#[derive(Default)]
struct Slot {
    flight: Mutex<()>,
    held: Mutex<Option<Held>>,
}

pub struct Memo {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    max_entries: usize,
    max_bytes: usize,
}

impl Memo {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Memo {
            slots: Mutex::default(),
            max_entries,
            max_bytes,
        }
    }

    /// The answer for `key` and when it was read: the one held, when its read started no more than `max_age` before
    /// `asked`, else what `make` gives now.
    pub fn get(
        &self,
        key: &str,
        asked: Instant,
        max_age: Duration,
        make: impl FnOnce() -> Result<String, String>,
    ) -> Result<(String, SystemTime), String> {
        let slot = lock(&self.slots)
            .entry(key.to_string())
            .or_default()
            .clone();
        let _one = lock(&slot.flight);
        if let Some(h) = lock(&slot.held).as_ref() {
            // a read that started after the request is no older than zero
            if asked.saturating_duration_since(h.started) <= max_age {
                return Ok((h.value.clone(), h.at));
            }
        }
        let (started, at) = (Instant::now(), SystemTime::now());
        let value = make()?;
        *lock(&slot.held) = Some(Held {
            started,
            at,
            value: value.clone(),
        });
        self.evict();
        Ok((value, at))
    }

    pub fn clear(&self) {
        lock(&self.slots).clear();
    }

    /// Drop the oldest answers until both limits hold.
    fn evict(&self) {
        let mut slots = lock(&self.slots);
        let mut held: Vec<(Instant, usize, String)> = slots
            .iter()
            .filter_map(|(k, s)| {
                let h = lock(&s.held);
                h.as_ref().map(|h| (h.started, h.value.len(), k.clone()))
            })
            .collect();
        held.sort();
        let mut bytes: usize = held.iter().map(|h| h.1).sum();
        let mut count = held.len();
        for (_, size, key) in held {
            if count <= self.max_entries && bytes <= self.max_bytes {
                break;
            }
            slots.remove(&key);
            count -= 1;
            bytes -= size;
        }
        // keys whose reads failed hold nothing
        slots.retain(|_, s| Arc::strong_count(s) > 1 || lock(&s.held).is_some());
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn two_callers_at_once_share_one_read() {
        let (memo, reads) = (Memo::new(10, 100), AtomicUsize::new(0));
        let asked = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let got = memo.get("k", asked, HOUR, || {
                        std::thread::sleep(Duration::from_millis(50));
                        reads.fetch_add(1, Ordering::SeqCst);
                        Ok("v".into())
                    });
                    assert_eq!(got.unwrap().0, "v");
                });
            }
        });
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_answer_is_reused_within_its_lifetime_only_and_zero_always_reads() {
        let memo = Memo::new(10, 100);
        let read = |v: &str, max_age| {
            std::thread::sleep(Duration::from_millis(5));
            memo.get("k", Instant::now(), max_age, || Ok(v.into()))
                .unwrap()
                .0
        };
        assert_eq!(read("one", HOUR), "one");
        assert_eq!(read("two", HOUR), "one");
        assert_eq!(read("three", Duration::from_millis(1)), "three");
        assert_eq!(read("four", Duration::ZERO), "four");
    }

    #[test]
    fn failures_are_not_kept() {
        let memo = Memo::new(10, 100);
        let failed = memo.get("k", Instant::now(), HOUR, || Err("no".into()));
        assert_eq!(failed.unwrap_err(), "no");
        let next = memo.get("k", Instant::now(), HOUR, || Ok("yes".into()));
        assert_eq!(next.unwrap().0, "yes");
    }

    #[test]
    fn the_oldest_answers_go_first() {
        let memo = Memo::new(2, 100);
        let big = Memo::new(10, 3);
        for k in ["a", "b", "c"] {
            std::thread::sleep(Duration::from_millis(5));
            memo.get(k, Instant::now(), HOUR, || Ok(k.into())).unwrap();
            big.get(k, Instant::now(), HOUR, || Ok("xx".into()))
                .unwrap();
        }
        let held = |m: &Memo| {
            let mut k: Vec<String> = lock(&m.slots).keys().cloned().collect();
            k.sort();
            k
        };
        assert_eq!(held(&memo), ["b", "c"]);
        assert_eq!(held(&big), ["c"]);
    }
}
