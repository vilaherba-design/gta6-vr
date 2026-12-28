//! (0.5.17) Frame lock: the game's presents are held to a whole part of the headset's refresh
//! (half: 45 a second at 90 Hz, 36 at 72 Hz; a third: 30 / 24), so each picture stays in the
//! headset for the same number of refreshes and the runtime's reprojection fills the rest
//! evenly. A game running freely between 26 and 58 a second makes the picture judder.
//!
//! The headset loop gives the refresh (`set_period`, from xrWaitFrame); the present hook waits
//! (`wait`) until the next slot of the lock: a sleep to 2 ms before it, then short yields. A
//! frame later than a whole slot starts the count again (no catch-up burst).
//!
//! (0.5.22) Synced to the headset: each xrWaitFrame return is counted, and a present waits for
//! N headset frames since the last one instead of a free clock (a clock at the same rate drifts
//! against the headset: some pictures shown twice, others skipped). N is measured from the real
//! time between xrWaitFrame returns, so a runtime spacewarp (VD SSW / ASW) that halves the loop
//! while reporting the full period still gives the right count. A refresh the runtime reports
//! as a whole multiple (a missed refresh) does not change the period. Off with
//! `fps_lock_sync = false` (the clock of 0.5.17); the clock is also used while the headset loop
//! is not running (more than 250 ms since its last frame).
//!
//! Idea from larp-vr's VR FPS lock (GPL-3.0, github.com/egaliTechnology/larp-vr,
//! `crates/larp-gpu/src/vr/cadence.rs` v0.9.8; headset sync and period filter v0.9.13, from
//! Rivas1985/larp-vr); this code is our own.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// The headset's refresh period (ns; 0: not known yet).
static PERIOD_NS: AtomicU64 = AtomicU64::new(0);
/// The next slot of the lock.
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
/// Counts for the log: presents held, how long in all (us), presents late.
static HELD: AtomicU64 = AtomicU64::new(0);
static HELD_US: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicU64 = AtomicU64::new(0);

/// (0.5.22) Headset frames begun (xrWaitFrame returns), with the condvar a present waits on.
static SEQ: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
/// Measured time between xrWaitFrame returns (ns, average), and when the last one came.
static INTERVAL_NS: AtomicU64 = AtomicU64::new(0);
static LAST_WAIT: Mutex<Option<Instant>> = Mutex::new(None);
/// The headset frame the last synced present went at (0: none yet).
static LAST_SEQ: AtomicU64 = AtomicU64::new(0);
static SYNCED: AtomicU64 = AtomicU64::new(0);
/// The period filter's state.
static FILTER: Mutex<Period> = Mutex::new(Period {
    stable: 0,
    slower: 0,
});

/// Keeps a steady period when the runtime reports a whole multiple of it for a missed refresh
/// (up to 30 such reports in a row; a real change of refresh is taken after that).
pub(crate) struct Period {
    stable: u64,
    slower: u32,
}

impl Period {
    pub(crate) fn observe(&mut self, raw: u64) -> u64 {
        if self.stable != 0 && raw > self.stable + 200_000 {
            self.slower += 1;
            let multiple = (raw + self.stable / 2) / self.stable;
            if (multiple >= 2 && raw.abs_diff(self.stable * multiple) < 300_000) || self.slower < 30
            {
                self.slower = self.slower.min(30);
                return self.stable;
            }
        }
        self.slower = 0;
        self.stable = raw;
        raw
    }
}

/// The headset's refresh period (ns; 0: not known yet).
pub(crate) fn period_ns() -> u64 {
    PERIOD_NS.load(Ordering::Relaxed)
}

/// After each xrWaitFrame: the period it reported (periods under 5 ms or over 50 ms are not a
/// headset's, not used) and one headset frame counted.
pub(crate) fn set_period(ns: i64) {
    if (5_000_000..=50_000_000).contains(&ns) {
        let ns = FILTER
            .lock()
            .map(|mut f| f.observe(ns as u64))
            .unwrap_or(ns as u64);
        PERIOD_NS.store(ns, Ordering::Relaxed);
    }
    let now = Instant::now();
    if let Ok(mut last) = LAST_WAIT.lock() {
        if let Some(prev) = last.replace(now) {
            let dt = now.duration_since(prev).as_nanos() as u64;
            if (3_000_000..=60_000_000).contains(&dt) {
                let ema = INTERVAL_NS.load(Ordering::Relaxed);
                INTERVAL_NS.store(
                    if ema == 0 { dt } else { (ema * 7 + dt) / 8 },
                    Ordering::Relaxed,
                );
            }
        }
    }
    let (lock, cv) = &SEQ;
    if let Ok(mut seq) = lock.lock() {
        *seq += 1;
    }
    cv.notify_all();
}

/// The time between two poses of the headset loop (ns).
pub(crate) fn interval_ns() -> u64 {
    INTERVAL_NS.load(Ordering::Relaxed)
}

/// Headset frames one picture takes (`divisor`, or half under a spacewarp), if the headset loop
/// is running.
fn headset_frames(divisor: u32) -> Option<u64> {
    let period = PERIOD_NS.load(Ordering::Relaxed) as f64;
    let interval = INTERVAL_NS.load(Ordering::Relaxed) as f64;
    let fresh = LAST_WAIT
        .lock()
        .ok()?
        .map_or(false, |t| t.elapsed() < Duration::from_millis(250));
    if !fresh || period <= 0.0 || interval <= 0.0 {
        return None;
    }
    Some(((f64::from(divisor) * period / interval).round() as u64).max(1))
}

/// The synced lock; false when it cannot be used (then the clock lock runs).
fn wait_synced(divisor: u32, slot: Duration) -> bool {
    let Some(frames) = headset_frames(divisor) else {
        LAST_SEQ.store(0, Ordering::Relaxed);
        return false;
    };
    let (lock, cv) = &SEQ;
    let Ok(guard) = lock.lock() else { return false };
    let now_seq = *guard;
    let last = LAST_SEQ.load(Ordering::Relaxed);
    let reached = if last == 0 || now_seq >= last + frames {
        // First, or late: start again from here (no catch-up burst).
        if last != 0 {
            LATE.fetch_add(1, Ordering::Relaxed);
        }
        crate::shm::publish_lock(slot.as_micros() as u32, -4_000);
        now_seq
    } else {
        let start = Instant::now();
        let target = last + frames;
        let (guard, _) = match cv.wait_timeout_while(guard, slot * 2, |s| *s < target) {
            Ok(r) => r,
            Err(e) => e.into_inner(),
        };
        HELD.fetch_add(1, Ordering::Relaxed);
        let held = start.elapsed().as_micros();
        HELD_US.fetch_add(held as u64, Ordering::Relaxed);
        crate::shm::publish_lock(slot.as_micros() as u32, held as i32);
        *guard
    };
    LAST_SEQ.store(reached, Ordering::Relaxed);
    SYNCED.fetch_add(1, Ordering::Relaxed);
    true
}

/// Before the game's present: waits for the lock's next slot (`divisor` refreshes a picture;
/// 0 or 1: off).
pub(crate) fn wait(divisor: u32) {
    let period = PERIOD_NS.load(Ordering::Relaxed);
    let Ok(mut next) = NEXT.lock() else { return };
    if divisor < 2 || period == 0 {
        *next = None;
        crate::shm::publish_lock(0, 0);
        return;
    }
    let slot = Duration::from_nanos(period * u64::from(divisor));
    if crate::config::get().fps_lock_sync && wait_synced(divisor, slot) {
        *next = None;
        drop(next);
        let n = SAID.fetch_add(1, Ordering::Relaxed);
        if n % 2700 == 0 {
            crate::log!("{}", note(divisor));
        }
        return;
    }
    let now = Instant::now();
    let due = match *next {
        Some(t) if now + slot >= t => t,
        // First frame, or the slot is further than one slot away (the refresh changed): now.
        _ => now,
    };
    if now < due {
        let left = due - now;
        if left > Duration::from_millis(2) {
            std::thread::sleep(left - Duration::from_millis(2));
        }
        while Instant::now() < due {
            std::thread::yield_now();
        }
        HELD.fetch_add(1, Ordering::Relaxed);
        HELD_US.fetch_add(left.as_micros() as u64, Ordering::Relaxed);
        *next = Some(due + slot);
    } else if now > due + slot {
        // Later than a whole slot: start again from now.
        LATE.fetch_add(1, Ordering::Relaxed);
        *next = Some(now + slot);
    } else {
        // A little late: keep the grid.
        *next = Some(due + slot);
    }
    drop(next);
    // To the log at the first held present, then about every minute.
    let n = SAID.fetch_add(1, Ordering::Relaxed);
    if n % 2700 == 0 {
        crate::log!("{}", note(divisor));
    }
}

pub(crate) fn note(divisor: u32) -> String {
    let period = PERIOD_NS.load(Ordering::Relaxed);
    let held = HELD.load(Ordering::Relaxed);
    format!(
        "frame lock: 1/{divisor} of {:.1} Hz = {:.1} pictures a second; held {held} presents (avg {:.1} ms), late {}; synced to the headset {} (headset loop every {:.1} ms)",
        if period > 0 { 1e9 / period as f64 } else { 0.0 },
        if period > 0 { 1e9 / (period as f64 * f64::from(divisor.max(1))) } else { 0.0 },
        if held > 0 { HELD_US.load(Ordering::Relaxed) as f64 / held as f64 / 1000.0 } else { 0.0 },
        LATE.load(Ordering::Relaxed),
        SYNCED.load(Ordering::Relaxed),
        INTERVAL_NS.load(Ordering::Relaxed) as f64 / 1e6
    )
}

#[cfg(test)]
mod tests {
    use super::Period;

    #[test]
    fn missed_refreshes_keep_the_period() {
        let p = 13_888_889u64; // 72 Hz
        let mut f = Period {
            stable: 0,
            slower: 0,
        };
        assert_eq!(f.observe(p), p);
        assert_eq!(f.observe(p * 2), p);
        assert_eq!(f.observe(p * 3), p);
        assert_eq!(f.observe(p), p);
        // A real change (72 -> 60 Hz) is taken after 30 reports.
        let q = 16_666_667u64;
        let mut last = 0;
        for _ in 0..31 {
            last = f.observe(q);
        }
        assert_eq!(last, q);
    }
}
