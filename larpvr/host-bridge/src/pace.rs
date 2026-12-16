//! (0.5.17) Frame lock: the game's presents are held to a whole part of the headset's refresh
//! (half: 45 a second at 90 Hz, 36 at 72 Hz; a third: 30 / 24), so each picture stays in the
//! headset for the same number of refreshes and the runtime's reprojection fills the rest
//! evenly. A game running freely between 26 and 58 a second makes the picture judder.
//!
//! The headset loop gives the refresh (`set_period`, from xrWaitFrame); the present hook waits
//! (`wait`) until the next slot of the lock: a sleep to 2 ms before it, then short yields. A
//! frame later than a whole slot starts the count again (no catch-up burst).
//!
//! Idea from larp-vr's VR FPS lock (GPL-3.0, github.com/egaliTechnology/larp-vr,
//! `crates/larp-gpu/src/vr/cadence.rs`, v0.9.8); this code is our own.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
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

/// Periods under 5 ms or over 50 ms are not a headset's (not used).
pub(crate) fn set_period(ns: i64) {
    if (5_000_000..=50_000_000).contains(&ns) {
        PERIOD_NS.store(ns as u64, Ordering::Relaxed);
    }
}

/// Before the game's present: waits for the lock's next slot (`divisor` refreshes a picture;
/// 0 or 1: off).
pub(crate) fn wait(divisor: u32) {
    let period = PERIOD_NS.load(Ordering::Relaxed);
    let Ok(mut next) = NEXT.lock() else { return };
    if divisor < 2 || period == 0 {
        *next = None;
        return;
    }
    let slot = Duration::from_nanos(period * u64::from(divisor));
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
        "frame lock: 1/{divisor} of {:.1} Hz = {:.1} pictures a second; held {held} presents (avg {:.1} ms), late {}",
        if period > 0 { 1e9 / period as f64 } else { 0.0 },
        if period > 0 { 1e9 / (period as f64 * f64::from(divisor.max(1))) } else { 0.0 },
        if held > 0 { HELD_US.load(Ordering::Relaxed) as f64 / held as f64 / 1000.0 } else { 0.0 },
        LATE.load(Ordering::Relaxed)
    )
}
