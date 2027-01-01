//! The hands on the controllers for a character not drawn at its skeleton's size (0.9.213, `drawn_size`,
//! off by default: measured in the game with the simulated headset, not judged in a real one yet).
//!
//! The game draws a character larger or smaller than its skeleton, by a number of its model and from
//! the body's origin: 0.942 for Lucia, 1.027 for Jason (both also told by the gun in the hand, 31 Dec
//! 2026). This mod puts the hands' bones where the controllers are; drawn, Lucia's are 3 to 4 cm short
//! of them and Jason's about 2 cm past them. With the setting on the arms are posed for a goal that much
//! farther from the origin, or nearer to it, so that what is drawn is on the controller. What the game
//! hangs from a hand is where the hand is drawn, so it goes with it, and so does a shot's line, which is
//! taken from the gun as drawn.
//!
//! The number's place and the idea are from larp-vr v0.9.53 (GPL-3.0-or-later,
//! github.com/egaliTechnology/larp-vr, `body_size` in `crates/larp-hle/src/arm_ik.rs`, by ARVRgold).
//! Changed: written again for this mod's arms, and it measures, with the setting on or off, whether the
//! number is right: the gun hangs from its bone in the hand, so from how it moves with that bone comes the
//! size the game really draws at ([`Seen`]). The log gives it beside the model's number.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::math::Vec3;

use crate::grab::{conj, Cell};
use crate::head::rotate;
use crate::memok::readable;

/// An entity's model, and in it how large it is drawn (f32), build 1.0.2.1. The first is also in
/// ride.rs; the second was read in larp-vr (see the top), not looked for again here.
const ENTITY_MODEL: usize = 0x20;
const MODEL_DRAWN_SIZE: usize = 0x1CC;

/// The gun tells the size after this many looks, with the hand moved this much (m).
const LEAST_LOOKS: u32 = 100;
const MOVED_M: f32 = 0.05;

/// A model that did not say its size is asked again after this.
const AGAIN_US: u64 = 1_000_000;

static ON: AtomicBool = AtomicBool::new(false);
/// The model the size was read from, and the size (f32 bits; 0: none read).
static MODEL: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicU32 = AtomicU32::new(0);
static ASKED_US: AtomicU64 = AtomicU64::new(0);
/// How far a goal was moved, the last one and the most (m, f32 bits).
static MOVED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// The bone (`x`) and the gun (`y`) from the ped's origin, both turned into the bone's own axes: the gun
/// sits in one place on its bone, so `y = size x + that place`, and the size is the slope of the line
/// through all looks.
struct Seen {
    hash: u32,
    n: u32,
    x: Vec3,
    y: Vec3,
    xx: f32,
    xy: f32,
    yy: f32,
}

impl Seen {
    const NEW: Seen = Seen {
        hash: 0,
        n: 0,
        x: Vec3::new(0.0, 0.0, 0.0),
        y: Vec3::new(0.0, 0.0, 0.0),
        xx: 0.0,
        xy: 0.0,
        yy: 0.0,
    };

    fn add(&mut self, hash: u32, q: [f32; 4], bone: Vec3, gun: Vec3) {
        if self.hash != hash {
            *self = Seen { hash, ..Seen::NEW };
        }
        // (Enough: later ones would no longer change anything.)
        if self.n >= 1_000_000 {
            return;
        }
        self.n += 1;
        let part = 1.0 / self.n as f32;
        let (x, y) = (rotate(conj(q), bone), rotate(conj(q), gun));
        let (dx, dy) = (x - self.x, y - self.y);
        self.x = self.x + dx * part;
        self.y = self.y + dy * part;
        self.xx += dx.dot(x - self.x);
        self.xy += dx.dot(y - self.y);
        self.yy += dy.dot(y - self.y);
    }

    /// The size the gun tells, how far the hand moved for it and how far the gun was off that line (the
    /// usual distances, m). `None`: the hand has not moved enough to tell.
    fn told(&self) -> Option<(f32, f32, f32)> {
        let n = self.n as f32;
        if self.n < LEAST_LOOKS || self.xx < MOVED_M * MOVED_M * n {
            return None;
        }
        let k = self.xy / self.xx;
        let left = (self.yy - k * self.xy).max(0.0);
        k.is_finite()
            .then(|| (k, libm::sqrtf(self.xx / n), libm::sqrtf(left / n)))
    }
}

static SEEN: Cell<Seen> = Cell::new(Seen::NEW);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn believable(size: f32) -> bool {
    (0.8..1.25).contains(&size)
}

/// How large the player is drawn, if its model said.
fn size() -> Option<f32> {
    Some(f32::from_bits(SIZE.load(Ordering::Relaxed))).filter(|s| believable(*s))
}

/// Reads the player's size when it is another model, or that one did not say it yet (the hook; one read
/// of memory otherwise).
///
/// # Safety
/// `ped` is the live local player.
pub unsafe fn see(ped: usize, now_us: u64) {
    if !plausible(ped) {
        return;
    }
    let model = rd::<usize>(ped + ENTITY_MODEL);
    if MODEL.swap(model, Ordering::Relaxed) == model
        && (size().is_some() || now_us.saturating_sub(ASKED_US.load(Ordering::Relaxed)) < AGAIN_US)
    {
        return;
    }
    ASKED_US.store(now_us, Ordering::Relaxed);
    let size = if plausible(model) && readable(model + MODEL_DRAWN_SIZE, 4) {
        rd::<f32>(model + MODEL_DRAWN_SIZE)
    } else {
        0.0
    };
    let size = if believable(size) { size } else { 0.0 };
    SIZE.store(size.to_bits(), Ordering::Relaxed);
}

/// From the skeleton to what is drawn: the player's size with the setting on, else 1.
pub fn factor() -> f32 {
    size().filter(|_| on()).unwrap_or(1.0)
}

/// Where the skeleton's wrist goes for the drawn one to be at `goal` (the ped's axes, from its origin).
pub fn goal(goal: Vec3) -> Vec3 {
    let k = factor();
    if k == 1.0 {
        return goal;
    }
    let to = goal * (1.0 / k);
    let by = (to - goal).length();
    if by.is_finite() {
        MOVED[0].store(by.to_bits(), Ordering::Relaxed);
        if by > f32::from_bits(MOVED[1].load(Ordering::Relaxed)) {
            MOVED[1].store(by.to_bits(), Ordering::Relaxed);
        }
    }
    to
}

/// The gun held calmly in the hand as the game has it (`gun`), and its bone as this mod wrote it (`q`,
/// `bone`); the ped's axes, from its origin.
pub fn weapon(hash: u32, q: [f32; 4], bone: Vec3, gun: Vec3) {
    if size().is_some() && bone.is_finite() && gun.is_finite() {
        SEEN.with(|s| s.add(hash, q, bone, gun));
    }
}

/// Logs what was seen and starts anew (home thread: turned off, or VR off).
pub fn tell() {
    let text = note();
    if !text.is_empty() {
        viper::log!("vr drawn size:{}", text.trim_start_matches(" |"));
    }
    SEEN.with(|s| *s = Seen::NEW);
    for m in &MOVED {
        m.store(0, Ordering::Relaxed);
    }
}

/// For the log; nothing before the player's model was read.
pub fn note() -> String {
    if MODEL.load(Ordering::Relaxed) == 0 {
        return String::new();
    }
    let Some(size) = size() else {
        return String::from(" | drawn size: not told by the model");
    };
    let mut out = alloc::format!(
        " | drawn size (drawn_size {}): {size:.4} of the skeleton",
        if on() { "on" } else { "off" }
    );
    let [last, most] = [0, 1].map(|i: usize| f32::from_bits(MOVED[i].load(Ordering::Relaxed)));
    if most > 0.0 {
        out += &alloc::format!(
            ", hands moved {:.1} cm (most {:.1})",
            last * 100.0,
            most * 100.0
        );
    }
    if let Some((looks, told)) = SEEN.with(|s| (s.n, s.told())) {
        out += &match told {
            Some((k, moved, off)) => alloc::format!(
                ", the gun in the hand says {k:.4} ({looks} looks, hand moved {:.0} cm, off {:.1} mm)",
                moved * 100.0,
                off * 1000.0
            ),
            None => alloc::format!(", the gun in the hand says nothing yet ({looks} looks)"),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head::qmul;

    /// All that uses the player's own numbers in one test: they are shared.
    #[test]
    fn the_drawn_hand_is_on_the_controller() {
        let want = Vec3::new(0.3, 0.5, 0.4);
        SIZE.store(1.027f32.to_bits(), Ordering::Relaxed);
        // Off: as before, whatever the size.
        set_on(false);
        assert_eq!(goal(want), want);
        assert_eq!(factor(), 1.0);
        set_on(true);
        let bone = goal(want);
        assert!((bone * 1.027 - want).length() < 1e-6);
        let by = (bone - want).length();
        assert!((0.015..0.025).contains(&by), "{by}");
        // A number that cannot be a size changes nothing.
        for odd in [0.0, f32::NAN, 30.0, -1.0, f32::INFINITY] {
            SIZE.store(odd.to_bits(), Ordering::Relaxed);
            assert_eq!(goal(want), want);
        }
        set_on(false);
        SIZE.store(0, Ordering::Relaxed);
    }

    #[test]
    fn only_a_believable_size_counts() {
        assert!(believable(1.0) && believable(1.027) && believable(0.95));
        assert!(!believable(f32::NAN) && !believable(0.0) && !believable(1.3));
    }

    #[test]
    fn the_gun_tells_the_size_it_is_drawn_at() {
        let sits = Vec3::new(0.02, -0.01, 0.23);
        for real in [1.0f32, 1.027, 0.95] {
            let mut seen = Seen::NEW;
            for i in 0..2000 {
                let a = i as f32 * 0.1;
                let q = qmul(
                    [libm::sinf(a * 0.2), 0.0, 0.0, libm::cosf(a * 0.2)],
                    [0.0, 0.0, libm::sinf(a * 0.35), libm::cosf(a * 0.35)],
                );
                let bone = Vec3::new(
                    0.2 * libm::sinf(a),
                    0.4 + 0.1 * libm::cosf(a * 0.7),
                    0.3 + 0.1 * libm::sinf(a * 0.4),
                );
                // A look a little early or late, up to 1 cm.
                let late = Vec3::new(libm::sinf(a * 7.3), libm::cosf(a * 5.1), 0.0) * 0.01;
                seen.add(7, q, bone, bone * real + rotate(q, sits) + late);
            }
            let (k, moved, off) = seen.told().unwrap();
            assert!((k - real).abs() < 0.003, "{k} for {real}");
            assert!(moved > 0.1 && off < 0.011, "{moved} {off}");
            // Another gun starts anew, and a hand kept still tells nothing.
            for _ in 0..LEAST_LOOKS * 2 {
                seen.add(8, [0.0, 0.0, 0.0, 1.0], sits, sits);
            }
            assert_eq!(seen.n, LEAST_LOOKS * 2);
            assert!(seen.told().is_none());
        }
    }
}
