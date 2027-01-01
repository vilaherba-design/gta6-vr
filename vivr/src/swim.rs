//! Swimming with the arms (`swim_arms`, being tested): in the water a hand that pushes back towards
//! the body carries the character ahead, the way the head looks, and they glide on for a moment.
//! The game's own swimming does it: this only pushes the left stick, as climb.rs does on a ladder.
//! The player's own stick wins, and works as ever.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/swim.rs`: how a stroke is told from a hand that keeps still, how much it
//! carries and how long it lasts. Changes: rewritten for this mod (`no_std`, this mod's own word
//! for "swimming", pedask.rs); a pose the host sent before is not taken for a hand that stood still.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// For the log: strokes, and calls in the water that pushed, that did not, and without the hands.
static STROKES: AtomicU32 = AtomicU32::new(0);
static CALLS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// One call in the water: whether the hands were known, and whether they pushed.
pub fn told(hands: bool, pushed: bool) {
    let i = match (hands, pushed) {
        (_, true) => 0,
        (true, false) => 1,
        (false, false) => 2,
    };
    CALLS[i].fetch_add(1, Ordering::Relaxed);
}

/// For the log.
pub fn note() -> alloc::string::String {
    let [pushed, still, none] = [0, 1, 2].map(|i| CALLS[i].load(Ordering::Relaxed));
    alloc::format!(
        " | swim_arms {}: {} strokes; calls in the water: {pushed} pushed, {still} hands still, {none} without hands",
        if on() { "on" } else { "off" },
        STROKES.load(Ordering::Relaxed)
    )
}

type V = [f32; 3];

/// Slower than this a hand only keeps still in the water (m/s); a stroke that began goes on down
/// to this much of it.
const LEAST: f32 = 0.35;
const KEEPS: f32 = 0.6;
/// How much of full speed one metre of a stroke gives, and how long it lasts (s).
const GAIN: f32 = 2.2;
const GLIDE: f32 = 1.1;
/// Below this nothing is pushed; the game needs this much of the stick to move at all.
const STILL: f32 = 0.12;
const FROM: f32 = 0.4;
/// A hand that is faster was lost and found again (m/s).
const JUMP: f32 = 9.0;
/// How long the speed of a hand is taken over (s).
const SMOOTH: f32 = 0.04;
/// The same hands again are an old pose for no longer than this; after a gap this long they say
/// nothing (us).
const SAME_US: u64 = 60_000;
const GAP_US: u64 = 250_000;

pub struct Swim {
    last_us: u64,
    hand: [Option<V>; 2],
    /// How fast each hand goes back towards the body (m/s).
    back: [f32; 2],
    strokes: [bool; 2],
    speed: f32,
    /// Strokes so far.
    n: u32,
}

/// Where the head looks, level, in the room (OpenXR: y up, ahead is -z). Nothing when it looks
/// straight up or down.
fn ahead([x, y, z, w]: [f32; 4]) -> Option<V> {
    let (a, b) = (-2.0 * (x * z + w * y), 2.0 * (x * x + y * y) - 1.0);
    let n = libm::sqrtf(a * a + b * b);
    (n.is_finite() && n > 0.05).then(|| [a / n, 0.0, b / n])
}

impl Swim {
    pub const fn new() -> Self {
        Self {
            last_us: 0,
            hand: [None; 2],
            back: [0.0; 2],
            strokes: [false; 2],
            speed: 0.0,
            n: 0,
        }
    }

    /// Out of the water, or the setting is off.
    pub fn leave(&mut self) {
        *self = Self {
            n: self.n,
            ..Self::new()
        };
    }

    fn push(&self) -> Option<f32> {
        (self.speed > STILL).then_some(FROM + (1.0 - FROM) * self.speed)
    }

    /// One call in the water: the hands in the room and how the head is turned. How far to push the
    /// left stick ahead (0 to 1), if at all.
    pub fn step(&mut self, now_us: u64, hands: [Option<V>; 2], head: [f32; 4]) -> Option<f32> {
        let hands = hands.map(|h| h.filter(|h| h.iter().all(|v| v.is_finite())));
        let since = now_us.saturating_sub(self.last_us);
        // Several calls come with one pose of the host's.
        if self.last_us != 0 && hands == self.hand && since < SAME_US {
            return self.push();
        }
        let was = core::mem::replace(&mut self.hand, hands);
        let started = self.last_us != 0;
        self.last_us = now_us;
        if !started || !(500..GAP_US).contains(&since) {
            self.back = [0.0; 2];
            self.strokes = [false; 2];
            self.speed = 0.0;
            return None;
        }
        let dt = since as f32 / 1.0e6;
        self.speed *= libm::expf(-dt / GLIDE);
        let Some(ahead) = ahead(head) else {
            return self.push();
        };
        for k in 0..2 {
            let along = match (was[k], hands[k]) {
                (Some(a), Some(b)) => {
                    let v = [0, 1, 2].map(|i| (b[i] - a[i]) / dt);
                    let fast = libm::sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
                    (fast < JUMP).then(|| v[0] * ahead[0] + v[1] * ahead[1] + v[2] * ahead[2])
                }
                _ => None,
            };
            let Some(along) = along else {
                (self.back[k], self.strokes[k]) = (0.0, false);
                continue;
            };
            self.back[k] += (-along - self.back[k]) * (1.0 - libm::expf(-dt / SMOOTH));
            let least = if self.strokes[k] {
                LEAST * KEEPS
            } else {
                LEAST
            };
            let strokes = self.back[k] > least;
            if strokes && !self.strokes[k] {
                self.n += 1;
                STROKES.fetch_add(1, Ordering::Relaxed);
            }
            self.strokes[k] = strokes;
            if strokes {
                self.speed = (self.speed + self.back[k] * dt * GAIN).min(1.0);
            }
        }
        self.push()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT_US: u64 = 22_222;
    const HEAD: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    struct Run(Swim, u64, [V; 2]);
    impl Run {
        fn new() -> Self {
            Self(
                Swim::new(),
                1_000_000,
                [[-0.2, 1.2, -0.3], [0.2, 1.2, -0.3]],
            )
        }
        /// Both hands go this fast ahead (-z) for so long (s), each pose seen by three calls. The
        /// stick at the end, and how many strokes began.
        fn go(&mut self, speed: f32, secs: f32) -> (f32, u32) {
            let (mut last, before) = (0.0, self.0.n);
            for _ in 0..(secs * 1.0e6 / DT_US as f32) as usize {
                self.1 += DT_US;
                for h in &mut self.2 {
                    h[2] -= speed * DT_US as f32 / 1.0e6;
                }
                for c in 0..3 {
                    let push = self.0.step(self.1 + 5_000 * c, self.2.map(Some), HEAD);
                    last = push.unwrap_or(0.0);
                }
            }
            (last, self.0.n - before)
        }
    }

    #[test]
    fn strokes_carry_ahead_and_the_hands_coming_forward_again_do_not() {
        let mut r = Run::new();
        assert_eq!(r.go(1.0, 0.5), (0.0, 0));
        let (push, begun) = r.go(-1.0, 0.5);
        assert!(push > 0.9 && begun == 2, "{push} {begun}");
        // Glides on while they come forward for the next one, and stops without one.
        assert!(r.go(1.0, 0.5).0 > 0.6);
        assert!(r.go(-1.0, 0.5).0 > 0.9);
        assert_eq!(r.go(0.0, 3.0).0, 0.0);
    }

    #[test]
    fn hands_that_only_tread_water_do_not_swim() {
        let mut r = Run::new();
        for i in 0..20 {
            let v = if i % 2 == 0 { 0.25 } else { -0.25 };
            assert_eq!(r.go(v, 0.3), (0.0, 0));
        }
    }

    #[test]
    fn a_hand_that_jumps_is_no_stroke() {
        let mut r = Run::new();
        r.go(0.0, 0.2);
        let now = r.1 + 2 * DT_US;
        assert_eq!(r.0.step(now, [Some([0.0, 1.2, 0.6]), None], HEAD), None);
        assert_eq!(r.0.n, 0);
    }

    #[test]
    fn ahead_is_where_the_head_looks() {
        let near = |q: [f32; 4], b: V| {
            let a = ahead(q).unwrap();
            assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1.0e-3), "{a:?} {b:?}");
        };
        near(HEAD, [0.0, 0.0, -1.0]);
        // A quarter turn to the left, and looking down.
        let h = core::f32::consts::FRAC_1_SQRT_2;
        near([0.0, h, 0.0, h], [-1.0, 0.0, 0.0]);
        near([-0.3, 0.0, 0.0, libm::sqrtf(0.91)], [0.0, 0.0, -1.0]);
    }
}
