//! Grenades and bottles thrown with the arm (`hand_throw`, 0.9.174). The game's own way: the
//! trigger takes the pin, letting it go throws it, far and to where the view looks whatever the
//! hand does. Here a hand that lets the trigger go in a swing gives the thing its own way and
//! strength once the game has let go of it; let go with the hand still, it is the game's throw.
//!
//! The hook hands over the hand's place ([`hand`]); a timer watches for the thing in the air
//! ([`tick`]) and sets its velocity once.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::{EntityKind, Game, Result};
use viper_rt::command::{self as raw, Args};
use viper_rt::layout::game as cmd;
use viper_rt::math::Vec3;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Frag grenade, molotov, flash grenade, sticky bomb.
const THROWN: [u32; 4] = [0xC24E_18BF, 0x517A_B3F0, 0x82AC_E2D4, 0x25EA_E03C];

/// VRG1 (host 0.5.154): "in a vehicle", said on foot: the game's trigger is pulled for the mod. (Every
/// bit is taken.)
pub const GAME_FIRE: u32 = 1 << 8;
/// For this long (us): the game takes the pin; then it is let go, and it throws.
const PULL_US: u64 = 160_000;
/// Since when until when it is pulled.
static PULL_UNTIL: AtomicU64 = AtomicU64::new(0);
/// The left hand took the thing out of its holster: its grip throws it too.
static BY_LEFT: AtomicBool = AtomicBool::new(false);

/// holster.rs: which hand drew the weapon that comes to the hands now.
pub fn drawn_by(hand: usize) {
    BY_LEFT.store(hand == 0, Ordering::Relaxed);
}

/// Whether the grip of that hand holds the thing (the game has it in the right hand always).
pub fn held_by(k: usize) -> bool {
    k == 1 || BY_LEFT.load(Ordering::Relaxed)
}

/// (0.9.252) The hook: the hand let go of its grip in a swing: thrown, the trigger pulled for it.
pub fn let_go(now_us: u64, hand: Vec3, v: Vec3) {
    if now_us < PULL_UNTIL.load(Ordering::Relaxed) || AT.load(Ordering::Relaxed) != 0 {
        return;
    }
    PULL_UNTIL.store(now_us + PULL_US, Ordering::Relaxed);
    thrown(now_us + PULL_US, hand, v);
}

pub fn flags(now_us: u64) -> u32 {
    if now_us < PULL_UNTIL.load(Ordering::Relaxed) {
        GAME_FIRE
    } else {
        0
    }
}

pub fn is_thrown(hash: u32) -> bool {
    THROWN.contains(&hash)
}

const PULLED: f32 = 0.6;
const LET_GO: f32 = 0.35;
/// The swing is the hand's best speed over about `OVER_US` in the last `BACK_US` before the
/// trigger is let go; slower than this (m/s) it is no throw.
const OVER_US: u64 = 50_000;
const BACK_US: u64 = 220_000;
const SWING_MPS: f32 = 1.5;
/// A hand faster than this was lost by the headset.
const LOST_MPS: f32 = 15.0;
/// How much faster than the hand the thing flies, and the least and most (m/s).
const GAIN: f32 = 3.0;
const LEAST_MPS: f32 = 4.0;
const MOST_MPS: f32 = 26.0;
/// The game lets go of it this long after the trigger at most.
const WAIT_US: u64 = 1_200_000;

const KEPT: usize = 32;

/// The hand's last places, from the head (world axes, m).
pub struct Arm {
    at: [(u64, Vec3); KEPT],
    n: usize,
    pulled: bool,
}

impl Arm {
    pub const fn new() -> Self {
        Self {
            at: [(0, Vec3::new(0.0, 0.0, 0.0)); KEPT],
            n: 0,
            pulled: false,
        }
    }

    /// One call: where the hand is and its trigger. The thing's velocity when it throws now.
    pub fn step(&mut self, now_us: u64, hand: Option<(Vec3, f32)>) -> Option<Vec3> {
        self.opened(now_us, hand).and_then(flight)
    }

    /// (0.9.252: `trigger` may be the grip.) The same, with the hand's own velocity when it lets go now (grab.rs).
    pub fn opened(&mut self, now_us: u64, hand: Option<(Vec3, f32)>) -> Option<Vec3> {
        let Some((p, trigger)) = hand.filter(|(p, t)| p.is_finite() && t.is_finite()) else {
            *self = Self::new();
            return None;
        };
        self.at[self.n % KEPT] = (now_us.max(1), p);
        self.n += 1;
        if trigger >= PULLED {
            self.pulled = true;
            return None;
        }
        if !self.pulled || trigger > LET_GO {
            return None;
        }
        self.pulled = false;
        Some(self.swing(now_us))
    }

    /// The fastest the hand went lately (m/s, with its way).
    fn swing(&self, now_us: u64) -> Vec3 {
        let mut best = Vec3::new(0.0, 0.0, 0.0);
        let recent = |t: u64| t != 0 && now_us.saturating_sub(t) <= BACK_US;
        for &(t1, b) in self.at.iter().filter(|a| recent(a.0)) {
            // The place closest to `OVER_US` before this one.
            let before = self
                .at
                .iter()
                .filter(|a| recent(a.0) && a.0 + OVER_US / 2 <= t1)
                .min_by_key(|a| (t1 - a.0).abs_diff(OVER_US));
            if let Some(&(t0, a)) = before {
                let v = (b - a) * (1.0e6 / (t1 - t0) as f32);
                if v.length() > best.length() && v.length() <= LOST_MPS {
                    best = v;
                }
            }
        }
        best
    }
}

/// How the thing flies from a swing (m/s); `None`: too slow to be one.
fn flight(swing: Vec3) -> Option<Vec3> {
    let s = swing.length();
    (s.is_finite() && s >= SWING_MPS).then(|| swing * ((s * GAIN).clamp(LEAST_MPS, MOST_MPS) / s))
}

/// The throw waiting for the thing to be in the air: when, how it must fly and where the
/// hand was (from the camera).
static AT: AtomicU64 = AtomicU64::new(0);
static V: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static HAND: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static SWUNG: AtomicU32 = AtomicU32::new(0);
static GIVEN: AtomicU32 = AtomicU32::new(0);

/// In the air it goes at least this fast (m/s), away from the player (this much of its way), this
/// near (m). What flies has another model than what was in the hand (measured 25-12-2026).
const FLIES_MPS: f32 = 8.0;
const AWAY: f32 = 0.8;
const NEAR_M: f32 = 9.0;
/// The ground is about this far below the player's place (m).
const GROUND_M: f32 = 1.0;
const GRAVITY: f32 = 9.8;

fn put(to: &[AtomicU32; 3], v: Vec3) {
    for (s, v) in to.iter().zip([v.x, v.y, v.z]) {
        s.store(v.to_bits(), Ordering::Relaxed);
    }
}

fn take(from: &[AtomicU32; 3]) -> Vec3 {
    let f = |k: usize| f32::from_bits(from[k].load(Ordering::Relaxed));
    Vec3::new(f(0), f(1), f(2))
}

/// The hook: the hand (this far from the camera, world axes) threw, with this velocity.
pub fn thrown(now_us: u64, hand: Vec3, v: Vec3) {
    put(&V, v);
    put(&HAND, hand);
    SWUNG.fetch_add(1, Ordering::Relaxed);
    AT.store(now_us.max(1), Ordering::Release);
}

/// The timer: the thing just let go of by the game gets the hand's throw.
pub fn tick(g: &Game<'_>) -> Result<()> {
    let at = AT.load(Ordering::Acquire);
    if at == 0 {
        return Ok(());
    }
    let since = viper_rt::sys::now_us().saturating_sub(at);
    if since > WAIT_US {
        AT.store(0, Ordering::Relaxed);
        viper::log!("vr throw: a swing, but nothing flying was found{}", note());
        return Ok(());
    }
    let here = g.player()?.position()?;
    for e in g.entities_near(EntityKind::Object, here, NEAR_M)? {
        let was = e.velocity().unwrap_or(Vec3::new(0.0, 0.0, 0.0));
        if !leaves(e.position()? - here, was) {
            continue;
        }
        AT.store(0, Ordering::Relaxed);
        let v = take(&V);
        // SAFETY: GET_FINAL_RENDERED_CAM_COORD takes no arguments and returns a Vec3.
        let eyes = unsafe { raw::call(&cmd::GET_FINAL_RENDERED_CAM_COORD, &Args::new(), 2) }.vec3();
        let hand = eyes + take(&HAND);
        // Only a camera on the player's eyes says where the hand is.
        let from_hand = (hand - here).length() < 2.5;
        let v = if from_hand {
            landing(hand, e.position()?, here.z - GROUND_M, v)
        } else {
            v
        };
        let r = e.set_velocity(v);
        GIVEN.fetch_add(1, Ordering::Relaxed);
        viper::log!(
            "vr throw: after {} ms the game threw it ({:?}) at {:.1?}, the hand throws it at {:.1?} ({:?}{})",
            since / 1000,
            e.model(),
            [was.x, was.y, was.z],
            [v.x, v.y, v.z],
            r,
            if from_hand { ", to land as from the hand" } else { "" }
        );
        return Ok(());
    }
    Ok(())
}

/// Whether something at `at` from the player, going at `v`, was just thrown by them.
fn leaves(at: Vec3, v: Vec3) -> bool {
    let (d, s) = (at.length(), v.length());
    d.is_finite() && s.is_finite() && s >= FLIES_MPS && (d < 0.8 || at.dot(v) >= AWAY * d * s)
}

/// The velocity that takes the thing, already in the air at `at`, to where it would land leaving
/// `hand` at `v`: the game lets go of it late, some two metres off (what it throws can't be moved
/// with the setters viper knows).
fn landing(hand: Vec3, at: Vec3, ground: f32, v: Vec3) -> Vec3 {
    let high = (hand.z - ground).max(0.0);
    let t = (v.z + libm::sqrtf(v.z * v.z + 2.0 * GRAVITY * high)) / GRAVITY;
    let t = if t.is_finite() {
        t.clamp(0.3, 1.5)
    } else {
        1.0
    };
    let w = v + (hand - at) * (1.0 / t);
    if w.is_finite() && w.length() <= MOST_MPS * 1.5 {
        w
    } else {
        v
    }
}

/// For the log.
pub fn note() -> alloc::string::String {
    alloc::format!(
        " | thrown with the arm (hand_throw {}): {} swings, {} given the hand's way",
        if on() { "on" } else { "off" },
        SWUNG.load(Ordering::Relaxed),
        GIVEN.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grip_let_go_pulls_the_trigger_once() {
        let v = Vec3::new(0.0, 6.0, 2.0);
        assert!(is_thrown(0x25EA_E03C));
        let_go(5_000_000, Vec3::new(0.0, 0.3, 0.0), v);
        assert_eq!(flags(5_000_001), GAME_FIRE);
        assert_eq!(flags(5_000_000 + PULL_US), 0);
        assert_eq!(AT.load(Ordering::Relaxed), 5_000_000 + PULL_US);
        // Still on its way: not again.
        let_go(5_400_000, Vec3::new(0.0, 0.3, 0.0), v);
        assert_eq!(flags(5_400_001), 0);
        AT.store(0, Ordering::Relaxed);
        drawn_by(0);
        assert!(held_by(0) && held_by(1));
        drawn_by(1);
        assert!(!held_by(0));
    }

    /// The hand goes from `a` to `b` in `ms`, the trigger let go at the end (every 11 ms).
    fn swing(a: Vec3, b: Vec3, ms: u64) -> Option<Vec3> {
        let mut arm = Arm::new();
        let mut t = 1_000_000u64;
        for _ in 0..30 {
            t += 11_000;
            assert!(arm.step(t, Some((a, 1.0))).is_none());
        }
        let n = ms / 11;
        for k in 1..=n {
            t += 11_000;
            assert!(arm
                .step(t, Some((a + (b - a) * (k as f32 / n as f32), 1.0)))
                .is_none());
        }
        t += 11_000;
        arm.step(t, Some((b, 0.0)))
    }

    #[test]
    fn a_swing_throws_its_own_way() {
        let v = swing(Vec3::new(0.2, -0.1, 0.0), Vec3::new(0.2, 0.6, 0.2), 220).unwrap();
        assert!(v.y > 6.0 && v.z > 1.5 && v.x.abs() < 0.2, "{v:?}");
        // Twice as fast, further.
        let w = swing(Vec3::new(0.2, -0.1, 0.0), Vec3::new(0.2, 0.6, 0.2), 110).unwrap();
        assert!(w.length() > v.length() * 1.6 && w.length() <= MOST_MPS + 0.01);
    }

    #[test]
    fn only_what_flies_off_from_the_player_is_the_thing_thrown() {
        // As seen in the game: 2.3, -1.6, 1.0 from the player at 18 m/s.
        let at = Vec3::new(2.32, -1.55, 1.01);
        assert!(leaves(at, Vec3::new(15.5, -9.3, 3.0)));
        assert!(!leaves(at, Vec3::new(-15.5, 9.3, 0.0)));
        assert!(!leaves(at, Vec3::new(1.5, -0.9, 0.3)));
        assert!(!leaves(at, Vec3::new(f32::NAN, 0.0, 0.0)));
    }

    #[test]
    fn it_lands_as_if_it_had_left_the_hand() {
        let hand = Vec3::new(0.0, 0.3, 1.5);
        let (at, v) = (Vec3::new(2.0, 1.0, 1.9), Vec3::new(0.0, 8.0, 2.0));
        let w = landing(hand, at, 0.0, v);
        // Both on the ground at the same time and place.
        let t = (v.z + libm::sqrtf(v.z * v.z + 2.0 * GRAVITY * hand.z)) / GRAVITY;
        let end = |p: Vec3, v: Vec3| p + v * t - Vec3::new(0.0, 0.0, 0.5 * GRAVITY * t * t);
        assert!((end(at, w) - end(hand, v)).length() < 0.01);
        assert!(end(at, w).z.abs() < 0.01);
    }

    #[test]
    fn a_still_hand_leaves_the_games_own_throw() {
        let a = Vec3::new(0.2, 0.3, -0.2);
        assert!(swing(a, a + Vec3::new(0.0, 0.05, 0.0), 220).is_none());
    }

    #[test]
    fn a_hand_lost_and_found_throws_nothing() {
        let a = Vec3::new(0.2, 0.3, -0.2);
        assert!(swing(a, a + Vec3::new(0.0, 3.0, 0.0), 22).is_none());
        let mut arm = Arm::new();
        assert!(arm.step(1, Some((a, 1.0))).is_none());
        assert!(arm.step(2, None).is_none());
        assert!(arm.step(3, Some((a, 0.0))).is_none());
    }
}
