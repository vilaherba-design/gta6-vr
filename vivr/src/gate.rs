//! With the host's frame lock (`fps_lock`) reached, the game waits here, just before the head and
//! the hands are read, and not at the end of the frame (`early_wait`, host 0.5.38).
//!
//! The lock holds the game's presents. A game that could go faster then fills the frames between
//! its tick and the present, and every picture is some 20 ms older than it need be (measured
//! 25-12-2026: 5.1 headset refreshes from the head's pose to the headset, against 3.7 without
//! the lock). The host tells how long each present had to be held: what is over `SPARE_US` is
//! waited here instead, a little more each frame, so nothing piles up. When the game can't keep
//! up the present comes late and the wait goes away in a few frames.
//!
//! A game that never reaches the lock (4K) is held by the card instead, and its frames pile up
//! before the card. Then the frames are begun a little further apart than the card needs (`Pace`),
//! by how old the pictures are when the headset gets them.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

static ON: AtomicBool = AtomicBool::new(true);
/// The host's pose block (VRP1); its last 32 bytes: 96 the lock's period (us, 0: no lock), 100
/// how long the last present was held (us, i32; under 0: it came late), 104 the presents so far,
/// 108 how old the last picture's head pose was when the headset got it (us; 0: not known), 112
/// which OpenXR runtime has the headset (`runtime`).
static BLOCK: AtomicUsize = AtomicUsize::new(0);
const PERIOD_AT: usize = 96;
const HELD_AT: usize = 100;
const COUNT_AT: usize = 104;
const AGE_AT: usize = 108;
const RUNTIME_AT: usize = 112;
const MAGIC: u32 = 0x3150_5256; // "VRP1"

/// What the host says of the headset's OpenXR runtime (host 0.5.165; one before it says 0).
pub const RUNTIME_OLD_HOST: u32 = 0;
pub const RUNTIME_OTHER: u32 = 2;
pub const RUNTIME_STEAMVR: u32 = 3;

/// The headset's runtime, one of the above or 1 (none opened yet). `None`: the block is not there.
pub fn runtime() -> Option<u32> {
    let base = BLOCK.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    // SAFETY: the host's block (128 bytes), mapped for the life of the process.
    unsafe {
        ((base as *const u32).read_volatile() == MAGIC)
            .then(|| ((base + RUNTIME_AT) as *const u32).read_volatile())
    }
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn set_block(base: usize) {
    BLOCK.store(base, Ordering::Release);
}

/// What the presents keep to spare (us): it starts here, grows with every late one and comes back
/// slowly, so each game and card finds its own.
const SPARE_US: f32 = 4_000.0;
const LEAST_SPARE_US: f32 = 2_500.0;
const MOST_SPARE_US: f32 = 9_000.0;
const SPARE_LATE_US: f32 = 1_000.0;
const SPARE_BACK_US: f32 = 4.0;
/// The spare is judged by the worst of this many presents, and half of what is over is taken, at
/// most `MOST_MORE_US`.
const WINDOW: u32 = 6;
const MOST_MORE_US: f32 = 2_500.0;
/// After a late present, or a change, this many presents say nothing: they are of frames begun
/// before it.
const DEAF: u32 = 4;
/// No present for this long: the lock is not running.
const STALE_US: u64 = 200_000;
/// Never waits longer than this in one frame (us).
const LONGEST_US: u64 = 25_000;

/// When the last frame began and what the presents said.
struct Beat {
    began_us: u64,
    count: u32,
    count_us: u64,
    /// The game's clock at the last frame: it moves once a frame.
    game_ms: u32,
    spare_us: f32,
    least_us: f32,
    seen: u32,
    deaf: u32,
    pace: Pace,
}

impl Beat {
    const fn new() -> Self {
        Self {
            began_us: 0,
            count: 0,
            count_us: 0,
            game_ms: 0,
            spare_us: SPARE_US,
            least_us: f32::MAX,
            seen: 0,
            deaf: 0,
            pace: Pace::new(),
        }
    }

    /// One present's word: how much later (us, under 0: earlier) the frames should begin.
    fn heard(&mut self, held_us: f32) -> f32 {
        self.spare_us = (self.spare_us - SPARE_BACK_US).max(LEAST_SPARE_US);
        if self.deaf > 0 {
            self.deaf -= 1;
            return 0.0;
        }
        self.least_us = self.least_us.min(held_us);
        self.seen += 1;
        let late = held_us <= 0.0;
        if !late && self.seen < WINDOW {
            return 0.0;
        }
        let over = self.least_us - self.spare_us;
        self.least_us = f32::MAX;
        self.seen = 0;
        self.deaf = DEAF;
        if late {
            self.spare_us = (self.spare_us + SPARE_LATE_US).min(MOST_SPARE_US);
            return -self.spare_us;
        }
        (over * 0.5).clamp(-MOST_MORE_US, MOST_MORE_US)
    }

    /// A frame is about to begin: until when it waits (us), if at all.
    fn step(
        &mut self,
        now_us: u64,
        game_ms: u32,
        period_us: u32,
        held_us: i32,
        count: u32,
        age_us: u32,
    ) -> Option<u64> {
        if !(5_000..=60_000).contains(&period_us) {
            *self = Self::new();
            return None;
        }
        // A second call within the same frame.
        if game_ms == self.game_ms {
            return None;
        }
        self.game_ms = game_ms;
        let mut by = 0.0;
        if count != self.count {
            self.count = count;
            self.count_us = now_us;
            by = self.heard(held_us as f32);
        }
        let running = now_us.saturating_sub(self.count_us) < STALE_US;
        let since = now_us.saturating_sub(self.began_us) as f32;
        let due = match self.pace.step(since, held_us <= 0, age_us as f32) {
            Some(pace) => self.began_us + pace as u64,
            None => (self.began_us + u64::from(period_us)).saturating_add_signed(by as i64),
        };
        let wait = running && self.began_us != 0 && due > now_us && due - now_us <= LONGEST_US;
        self.began_us = if wait { due } else { now_us };
        wait.then_some(due)
    }
}

/// The part of late presents from which the card, not the lock, sets the pace.
const CARD_LATE: f32 = 0.5;
/// How old a picture should be, in the game's frames, and how fast the pace follows (us a frame,
/// for each frame of age over it) and how much it holds back at once (us, the same).
const AGE_FRAMES: f32 = 1.5;
const FOLLOW_US: f32 = 15.0;
const HOLD_US: f32 = 1_500.0;
/// Never slower than the card's own pace by more than this part; past it, it did not help, and it
/// is left for `REST` frames.
const MOST_SLOWER: f32 = 0.05;
const REST: u32 = 400;

/// The time between frames when the card sets it.
struct Pace {
    /// Late presents (0 to 1), the frames' interval and the pictures' age (us), smoothed.
    late: f32,
    interval_us: f32,
    age_us: f32,
    /// The pace held (us; 0: none) and the card's own when it began.
    pace_us: f32,
    /// What this frame was held to (us).
    held_us: f32,
    own_us: f32,
    /// Frames in a row that came later than the pace.
    behind: u32,
    rest: u32,
}

impl Pace {
    const fn new() -> Self {
        Self {
            late: 0.0,
            interval_us: 0.0,
            age_us: 0.0,
            pace_us: 0.0,
            held_us: 0.0,
            own_us: 0.0,
            behind: 0,
            rest: 0,
        }
    }

    /// The time from the last frame's beginning to this one's (us), if one is to be held.
    fn step(&mut self, since_us: f32, late: bool, age_us: f32) -> Option<f32> {
        self.late += (f32::from(u8::from(late)) - self.late) * 0.05;
        if since_us > 80_000.0 || age_us <= 0.0 {
            self.pace_us = 0.0;
            return None;
        }
        let ease = |v: &mut f32, to: f32| *v = if *v <= 0.0 { to } else { *v + (to - *v) * 0.05 };
        // What the last frame really took: `since_us` is before any wait.
        ease(&mut self.interval_us, since_us.max(self.held_us));
        self.held_us = 0.0;
        ease(&mut self.age_us, age_us);
        self.age_us += (age_us - self.age_us) * 0.1;
        if self.rest > 0 {
            self.rest -= 1;
            return None;
        }
        if self.late < CARD_LATE {
            self.pace_us = 0.0;
            return None;
        }
        // The card got slower (another place): its own pace again.
        self.behind = if since_us > self.pace_us + 500.0 {
            self.behind + 1
        } else {
            0
        };
        if self.pace_us <= 0.0 || self.behind > 8 {
            self.pace_us = self.interval_us;
            self.own_us = self.interval_us;
            self.behind = 0;
        }
        let over = self.age_us / self.interval_us - AGE_FRAMES;
        self.pace_us += over.clamp(-1.0, 2.0) * FOLLOW_US;
        self.own_us = self.own_us.min(self.pace_us);
        if self.pace_us > self.own_us * (1.0 + MOST_SLOWER) {
            self.pace_us = 0.0;
            self.rest = REST;
            return None;
        }
        self.held_us = self.pace_us + (over * HOLD_US).clamp(-HOLD_US, HOLD_US);
        Some(self.held_us)
    }
}

struct Guarded(core::cell::UnsafeCell<Beat>);
// SAFETY: only touched by who holds BUSY.
unsafe impl Sync for Guarded {}
static BEAT: Guarded = Guarded(core::cell::UnsafeCell::new(Beat::new()));
static SPARE_NOW: AtomicU32 = AtomicU32::new(0);
static PACE_NOW: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static WAITED: AtomicU32 = AtomicU32::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);

/// The camera hook, before it takes anything: waits when the lock has time to spare.
pub fn wait(game_ms: impl Fn() -> u32) {
    let base = BLOCK.load(Ordering::Acquire);
    if base == 0 || !ON.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    // SAFETY: the host's block of 128 bytes, mapped for the life of the process.
    let rd = |at: usize| unsafe { core::ptr::read_volatile((base + at) as *const u32) };
    let now = viper_rt::sys::now_us();
    // SAFETY: BUSY is ours.
    let beat = unsafe { &mut *BEAT.0.get() };
    let due = beat.step(
        now,
        game_ms(),
        rd(PERIOD_AT),
        rd(HELD_AT) as i32,
        rd(COUNT_AT),
        rd(AGE_AT),
    );
    PACE_NOW.store(beat.pace.pace_us as u32, Ordering::Relaxed);
    SPARE_NOW.store(beat.spare_us as u32, Ordering::Relaxed);
    BUSY.store(false, Ordering::Release);
    let Some(due) = due else { return };
    WAITED.fetch_add(1, Ordering::Relaxed);
    WAITED_US.fetch_add(due - now, Ordering::Relaxed);
    loop {
        let left = due.saturating_sub(viper_rt::sys::now_us());
        match left {
            0 => break,
            // The system's sleep may come back some 1 ms late.
            2_500.. => viper_rt::sys::sleep_ms((left / 1000 - 1) as u32),
            _ => viper_rt::sys::sleep_ms(0),
        }
    }
}

/// For the log.
pub fn note() -> alloc::string::String {
    let n = WAITED.load(Ordering::Relaxed);
    alloc::format!(
        " | waiting before the frame (early_wait {}): {} frames, {:.1} ms on average, {:.1} ms to spare, the card's pace {:.1} ms",
        if ON.load(Ordering::Relaxed) { "on" } else { "off" },
        n,
        WAITED_US.load(Ordering::Relaxed) as f32 / 1000.0 / n.max(1) as f32,
        SPARE_NOW.load(Ordering::Relaxed) as f32 / 1000.0,
        PACE_NOW.load(Ordering::Relaxed) as f32 / 1000.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: u32 = 22_222;

    /// A game that makes a frame in 6 ms and a card in `card_us` (and up to `jitter_us` more),
    /// two frames ahead of the presents at most. Gives, of the second half, the part of late
    /// presents and the frames' mean age when shown.
    fn run(card_us: f32, jitter_us: f32, gated: bool) -> (f32, f32) {
        let mut b = Beat::new();
        let (mut now, mut card, mut slot) = (0.0f64, 0.0f64, 0.0f64);
        let mut out: alloc::collections::VecDeque<f64> = alloc::collections::VecDeque::new();
        let (mut held, mut ages, mut late, mut seed) = (0.0f64, 0.0f64, 0u32, 7u32);
        for n in 1..=4000u32 {
            if out.len() >= 2 {
                now = now.max(out.pop_front().unwrap());
            }
            if gated {
                if let Some(due) = b.step(now as u64 + 1_000_000, n, P, held as i32, n, 0) {
                    now = due as f64 - 1_000_000.0;
                }
            }
            let began = now;
            now += 6_000.0;
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let j = f64::from((seed >> 16) & 0x7FFF) / 32_768.0;
            card = card.max(now) + f64::from(card_us) + j * f64::from(jitter_us);
            let due = slot + f64::from(P);
            // Late: the next refresh of the headset, and the slots go on from there.
            held = if card < due { due - card } else { -4_000.0 };
            slot = if card < due {
                due
            } else {
                due + ((card - due) / 11_111.0).ceil() * 11_111.0
            };
            if n > 2000 {
                ages += slot - began;
                late += u32::from(held < 0.0);
            }
            out.push_back(slot);
        }
        (late as f32 / 2000.0, (ages / 2000.0) as f32)
    }

    #[test]
    fn with_time_to_spare_nothing_piles_up() {
        for (card, jitter) in [
            (10_000.0, 1_000.0),
            (14_000.0, 4_000.0),
            (18_000.0, 2_000.0),
        ] {
            let (_, before) = run(card, jitter, false);
            let (late, age) = run(card, jitter, true);
            assert!(late < 0.02, "{card} {jitter}: late {late}");
            assert!(
                age < before - 6_000.0,
                "{card} {jitter}: age {age}, was {before}"
            );
        }
    }

    #[test]
    fn a_game_that_cannot_keep_up_is_never_held() {
        let mut b = Beat::new();
        let mut now = 1_000_000;
        for n in 0..200 {
            assert_eq!(b.step(now, n + 1, P, -3_000, n, 0), None);
            now += 28_000;
        }
    }

    /// A card that needs `card_us` a frame, more than the lock's period, with three frames waiting
    /// for it when nobody holds them back. Gives the mean interval and age of the second half.
    fn card(card_us: f32, floor_us: f32, paced: bool) -> (f32, f32) {
        let mut p = Pace::new();
        let (mut now, mut busy, mut began) = (0.0f64, 0.0f64, 0.0f64);
        let mut out: alloc::collections::VecDeque<f64> = alloc::collections::VecDeque::new();
        let (mut age, mut ages, mut from) = (0.0f64, 0.0f64, 0.0f64);
        for n in 1..=6000u32 {
            if out.len() >= 2 {
                now = now.max(out.pop_front().unwrap());
            }
            let since = (now - began) as f32;
            if let Some(pace) = p.step(since, true, if paced { age as f32 } else { 0.0 }) {
                now = now.max(began + f64::from(pace));
            }
            began = now;
            now += 6_000.0;
            busy = busy.max(now) + f64::from(card_us);
            out.push_back(busy);
            age = busy - began + f64::from(floor_us);
            if n == 3000 {
                from = busy;
            }
            if n > 3000 {
                ages += age;
            }
        }
        (((busy - from) / 3000.0) as f32, (ages / 3000.0) as f32)
    }

    #[test]
    fn a_full_card_gets_no_queue() {
        let (own, before) = card(24_000.0, 0.0, false);
        let (paced, age) = card(24_000.0, 0.0, true);
        assert!(paced < own * 1.03, "{paced} of {own}");
        assert!(age < before - 6_000.0, "{age} of {before}");
    }

    #[test]
    fn an_age_that_waiting_does_not_mend_costs_little() {
        let (own, _) = card(24_000.0, 30_000.0, false);
        let (paced, _) = card(24_000.0, 30_000.0, true);
        assert!(paced < own * 1.05, "{paced} of {own}");
    }

    #[test]
    fn no_lock_a_stopped_host_or_a_second_call_do_not_wait() {
        let mut b = Beat::new();
        assert_eq!(b.step(1_000_000, 1, 0, 9_000, 1, 0), None);
        assert_eq!(b.step(1_000_000, 2, P, 9_000, 1, 0), None);
        assert_eq!(b.step(1_003_000, 2, P, 9_000, 1, 0), None);
        assert!(b.step(1_015_000, 3, P, 9_000, 2, 0).is_some());
        // The presents stop.
        let mut now = 1_040_000;
        for n in 0..20 {
            now += 22_000;
            b.step(now, 10 + n, P, 9_000, 2, 0);
        }
        assert_eq!(b.step(now + 15_000, 50, P, 9_000, 2, 0), None);
    }
}
