//! (0.9.223, `car_hands`) The player's own hands inside a car, with empty hands.
//!
//! Until now the arms in a vehicle were the game's: it takes one hand off the wheel, to the lap or
//! to the door, when it likes, also while the player's own held it. Now a hand that holds the wheel
//! (its grip closed, as the host steers with it) is drawn on the rim, where the controller is round
//! it, and goes round with it; the other hand, a passenger's two and a parked driver's are where the
//! controllers are. Driving with the stick, nothing held, both stay the game's: on the wheel.
//!
//! The rim is not measured: the game's own hands show how it is held. Whenever one of them is at the
//! wheel (the place of the wheel's own bone), its wrist and the way it points are kept, and turned
//! about the wheel's axis they fit anywhere else on the rim; mirrored, they fit the other hand.
//!
//! All places are in the ped's axes from its origin (m): x to the right, y ahead, z up. No game calls
//! but [`look`]'s, from the script.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use libm::{atan2f, cosf, sinf};
use viper_rt::command::Handle as ScriptHandle;
use viper_rt::math::Vec3;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The grip closes and opens (as the host's, wheel.rs there).
const CLOSED: f32 = 0.6;
const OPEN: f32 = 0.4;
/// Faster than this (m/s) the car is driven; slower than the second it has stopped ...
const DRIVEN_MPS: f32 = 1.5;
const STOPPED_MPS: f32 = 0.5;
/// ... once it has been for this long (us).
const STOPPED_US: u64 = 900_000;
/// A wrist is at the rim this far from the wheel's axis (m), and this far along it, to the player.
const RIM_M: [f32; 2] = [0.10, 0.34];
const ALONG_M: [f32; 2] = [-0.06, 0.20];
/// The controller nearer the axis than this (m) says nothing of where round it the hand is.
const HUB_M: f32 = 0.05;
/// A car's wheel leans back this much (degrees from upright); a lorry's more, which the hands show.
const LEAN_DEG: f32 = 25.0;

/// How one hand holds the wheel: its wrist, and where the fingers and the thumb's side point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub at: Vec3,
    pub along: Vec3,
    pub thumb: Vec3,
}

/// The wheel: its middle, and its axis (to the player, of length 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub middle: Vec3,
    pub axis: Vec3,
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

/// `v` turned by `a` (radians) about `axis` (of length 1).
fn about(axis: Vec3, v: Vec3, a: f32) -> Vec3 {
    let (s, c) = (sinf(a), cosf(a));
    v * c + cross(axis, v) * s + axis * (axis.dot(v) * (1.0 - c))
}

/// Left and right changed over.
fn mirrored(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

impl Rim {
    /// A wheel in the middle of the seat with its middle there.
    pub fn of(middle: Vec3) -> Self {
        let a = LEAN_DEG.to_radians();
        Self {
            middle,
            axis: Vec3::new(0.0, -cosf(a), sinf(a)),
        }
    }

    /// How far from the axis `at` is, and how far along it.
    fn off_axis(&self, at: Vec3) -> (f32, f32) {
        let v = at - self.middle;
        let along = v.dot(self.axis);
        ((v - self.axis * along).length(), along)
    }

    /// Whether a wrist there can be that of a hand on the rim.
    pub fn has(&self, at: Vec3) -> bool {
        let (out, along) = self.off_axis(at);
        at.is_finite()
            && (RIM_M[0]..=RIM_M[1]).contains(&out)
            && (ALONG_M[0]..=ALONG_M[1]).contains(&along)
    }

    /// Where round the axis `at` is (radians from the top, against the clock as the player sees it).
    fn round(&self, at: Vec3) -> Option<f32> {
        let v = at - self.middle;
        let v = v - self.axis * v.dot(self.axis);
        // To the right, and up along the wheel.
        let right = Vec3::new(1.0, 0.0, 0.0);
        let up = cross(self.axis, right);
        (v.is_finite() && v.length() > HUB_M).then(|| atan2f(-v.dot(right), v.dot(up)))
    }

    /// The hold `h` gone round the rim to where the controller's hand `to` is.
    pub fn held(&self, h: &Hold, to: Vec3) -> Option<Hold> {
        let by = self.round(to)? - self.round(h.at)?;
        let turned = |v: Vec3| about(self.axis, v, by);
        let hold = Hold {
            at: self.middle + turned(h.at - self.middle),
            along: turned(h.along),
            thumb: turned(h.thumb),
        };
        (hold.at.is_finite() && hold.along.is_finite() && hold.thumb.is_finite()).then_some(hold)
    }

    /// The same hold of the other hand.
    fn other(&self, h: &Hold) -> Hold {
        let v = h.at - self.middle;
        Hold {
            at: self.middle + mirrored(v),
            along: mirrored(h.along),
            thumb: mirrored(h.thumb),
        }
    }
}

// ---- What the script finds out and the game's hands show, for the hook's calls ----

/// The middle of the wheel (NaN: not known), and when it was looked at (us; 0: never).
static MIDDLE: [AtomicU32; 3] = [const { AtomicU32::new(f32::NAN.to_bits()) }; 3];
static LOOKED_US: AtomicU64 = AtomicU64::new(0);
/// Per hand: the game's last hold of it.
static HELD: [[AtomicU32; 9]; 2] = [const { [const { AtomicU32::new(f32::NAN.to_bits()) }; 9] }; 2];

fn store(to: &[AtomicU32], v: Vec3) {
    for (s, v) in to.iter().zip([v.x, v.y, v.z]) {
        s.store(v.to_bits(), Ordering::Relaxed);
    }
}

fn load(from: &[AtomicU32]) -> Vec3 {
    let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(from[i].load(Ordering::Relaxed)));
    Vec3::new(x, y, z)
}

/// Another vehicle, or none: nothing is known of its wheel.
pub fn forget() {
    let none = Vec3::new(f32::NAN, f32::NAN, f32::NAN);
    store(&MIDDLE, none);
    LOOKED_US.store(0, Ordering::Relaxed);
    for h in &HELD {
        h.as_chunks::<3>().0.iter().for_each(|c| store(c, none));
    }
}

pub fn rim() -> Option<Rim> {
    Some(load(&MIDDLE)).filter(|m| m.is_finite()).map(Rim::of)
}

/// Each pose of the player: where the game itself has hand `k`, and how it points. In a vehicle
/// only, and on the wheel only, it is kept.
pub fn game_hand(k: usize, hold: Hold) {
    if rim().is_some_and(|r| r.has(hold.at)) && hold.along.is_finite() && hold.thumb.is_finite() {
        let to = &HELD[k.min(1)];
        store(&to[..3], hold.at);
        store(&to[3..6], hold.along);
        store(&to[6..], hold.thumb);
    }
}

/// How hand `k` holds the wheel (from the other's, if the game never had that one on it).
fn hold(rim: &Rim, k: usize) -> Option<Hold> {
    let kept = |k: usize| {
        let h = &HELD[k];
        let hold = Hold {
            at: load(&h[..3]),
            along: load(&h[3..6]),
            thumb: load(&h[6..]),
        };
        (hold.at.is_finite() && hold.along.is_finite()).then_some(hold)
    };
    kept(k).or_else(|| kept(1 - k).map(|h| rim.other(&h)))
}

/// Hand `k` on the wheel, the controller's wrist at `to`.
pub fn on_rim(k: usize, to: Vec3) -> Option<Hold> {
    let rim = rim()?;
    rim.held(&hold(&rim, k.min(1))?, to)
}

/// Whether the place of the wheel is to be looked for (again).
const LOOK_EVERY_US: u64 = 2_000_000;
/// The game's commands for a vehicle's bones: their hash and where they are (build 1.0.2.1; grab.rs
/// tells how they are checked).
const BONE_INDEX: (u64, usize) = (0x3893_EDB1_4535_7016, 0x03C0_9B00);
const BONE_AT: (u64, usize) = (0xCB97_E35A_7D30_5AF1, 0x03C0_CCF0);
/// What the wheel's bone is called.
const NAMES: [&str; 2] = ["steeringwheel", "steering_wheel"];
static KNOWN: AtomicU32 = AtomicU32::new(0);

/// The script's run with the player seated in `vehicle`: where its wheel is. `ped`: the player's
/// place and axes in the same moment. What the log should hear.
///
/// # Safety
/// On the home thread; `vehicle` is a live vehicle's handle.
pub unsafe fn look(
    vehicle: &ScriptHandle,
    ped: (Vec3, [Vec3; 3]),
    now_us: u64,
) -> Option<alloc::string::String> {
    let last = LOOKED_US.load(Ordering::Relaxed);
    if last != 0 && now_us.saturating_sub(last) < LOOK_EVERY_US {
        return None;
    }
    let first = LOOKED_US.swap(now_us.max(1), Ordering::Relaxed) == 0;
    if !crate::grab::there(&KNOWN, &[BONE_INDEX, BONE_AT]) {
        return None;
    }
    let bone = NAMES.iter().find_map(|name| {
        let mut a = viper_rt::command::Args::new();
        a.handle(*vehicle);
        a.u32(viper_rt::hash::joaat(name));
        Some(crate::grab::run(BONE_INDEX, &a, 1).i32()).filter(|b| *b > 0)
    });
    let Some(bone) = bone else {
        return first.then(|| "vr car hands: this vehicle names no steering wheel".into());
    };
    let mut a = viper_rt::command::Args::new();
    a.handle(*vehicle);
    a.i32(bone);
    let at = crate::grab::run(BONE_AT, &a, 2).vec3();
    let d = at - ped.0;
    let [r, f, u] = ped.1;
    let m = Vec3::new(d.dot(r), d.dot(f), d.dot(u));
    if !before_the_seat(m) {
        store(&MIDDLE, Vec3::new(f32::NAN, f32::NAN, f32::NAN));
        return first.then(|| {
            alloc::format!(
                "vr car hands: the wheel's bone {bone} is at ({:.2}, {:.2}, {:.2}): not this seat's",
                m.x,
                m.y,
                m.z
            )
        });
    }
    store(&MIDDLE, m);
    first.then(|| {
        alloc::format!(
            "vr car hands: the steering wheel (bone {bone}) is at ({:.2}, {:.2}, {:.2}) from the player",
            m.x,
            m.y,
            m.z
        )
    })
}

/// Whether a wheel there is the one before the player's own seat.
fn before_the_seat(m: Vec3) -> bool {
    m.is_finite() && m.x.abs() < 0.25 && (0.15..0.95).contains(&m.y) && m.z.abs() < 0.8
}

/// Which hands are the player's own, from call to call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    closed: [bool; 2],
    /// Driven with nothing held, and since when it has stood still (us; 0: it goes).
    driven: bool,
    still_us: u64,
}

/// What one call says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub drives: bool,
    /// The vehicle's speed (m/s).
    pub speed: f32,
    /// The grips (`None`: not known), and the host's word that the left one holds the wheel.
    pub grips: [Option<f32>; 2],
    pub left_steers: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whose {
    /// The game's.
    #[default]
    Game,
    /// Where the controller is.
    Player,
    /// On the wheel, where the controller is round it.
    Wheel,
}

impl Own {
    pub const NEW: Self = Self {
        closed: [false; 2],
        driven: false,
        still_us: 0,
    };

    pub fn step(&mut self, s: &Seen, now_us: u64) -> [Whose; 2] {
        for (c, g) in self.closed.iter_mut().zip(s.grips) {
            *c = g.unwrap_or(0.0) >= if *c { OPEN } else { CLOSED };
        }
        if !s.drives {
            self.driven = false;
            return [Whose::Player; 2];
        }
        let speed = s.speed.abs();
        if speed > DRIVEN_MPS || speed.is_nan() {
            (self.driven, self.still_us) = (true, 0);
        } else if speed >= STOPPED_MPS {
            self.still_us = 0;
        } else if self.still_us == 0 {
            self.still_us = now_us.max(1);
        } else if now_us.saturating_sub(self.still_us) >= STOPPED_US {
            self.driven = false;
        }
        let holds = [s.left_steers, self.closed[1]];
        holds.map(|h| {
            if h {
                Whose::Wheel
            } else if self.driven && holds == [false; 2] {
                Whose::Game
            } else {
                Whose::Player
            }
        })
    }
}

/// A hand goes to the rim, and comes off it, in this long (us).
const EASE_US: f32 = 120_000.0;

/// How far each hand is on its way to the rim (0 to 1), from call to call.
#[derive(Clone, Copy, Debug)]
pub struct Ease {
    part: [f32; 2],
    at_us: u64,
}

impl Ease {
    pub const NEW: Self = Self {
        part: [0.0; 2],
        at_us: 0,
    };

    /// One call: how much of the rim's hold each hand has now.
    pub fn step(&mut self, whose: [Whose; 2], now_us: u64) -> [f32; 2] {
        let by = now_us.saturating_sub(self.at_us) as f32 / EASE_US;
        self.at_us = now_us;
        for (p, w) in self.part.iter_mut().zip(whose) {
            *p = match w {
                Whose::Wheel => (*p + by).min(1.0),
                Whose::Player => (*p - by).max(0.0),
                Whose::Game => 0.0,
            };
        }
        self.part
    }
}

/// From the controller's hand `a` to the rim's `b`.
pub fn between(a: Hold, b: Hold, part: f32) -> Hold {
    if part >= 1.0 {
        return b;
    }
    let mix = |a: Vec3, b: Vec3| a * (1.0 - part) + b * part;
    let way = |a: Vec3, b: Vec3| {
        let v = mix(a, b);
        let n = v.length();
        if n > 0.05 {
            v * (1.0 / n)
        } else {
            b
        }
    };
    Hold {
        at: mix(a.at, b.at),
        along: way(a.along, b.along),
        thumb: way(a.thumb, b.thumb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    /// The right hand at three o'clock.
    fn three(r: &Rim) -> Hold {
        Hold {
            at: r.middle + v(0.20, 0.0, 0.0) + r.axis * 0.06,
            along: cross(r.axis, v(1.0, 0.0, 0.0)),
            thumb: r.axis,
        }
    }

    #[test]
    fn a_hold_goes_round_the_rim_with_the_hand() {
        let r = Rim::of(v(0.0, 0.5, 0.3));
        let h = three(&r);
        assert!(r.has(h.at));
        // The same place: the same hold, however far from the rim the controller is.
        let same = r.held(&h, r.middle + v(0.35, 0.0, 0.0)).unwrap();
        assert!(near(same.at, h.at) && near(same.along, h.along));
        // At the top: as far from the middle, its fingers then to the left.
        let up = cross(r.axis, v(1.0, 0.0, 0.0));
        assert!(up.z > 0.8, "{up:?}");
        let top = r.held(&h, r.middle + up * 0.15).unwrap();
        assert!(
            near(top.at, r.middle + up * 0.20 + r.axis * 0.06),
            "{top:?}"
        );
        assert!(near(top.along, v(-1.0, 0.0, 0.0)) && near(top.thumb, r.axis));
        // On the hub there is no telling.
        assert!(r.held(&h, r.middle + r.axis * 0.2).is_none());
    }

    #[test]
    fn the_other_hand_holds_it_mirrored() {
        let r = Rim::of(v(0.05, 0.5, 0.3));
        let left = r.other(&three(&r));
        assert!(near(left.at, r.middle + v(-0.20, 0.0, 0.0) + r.axis * 0.06));
        assert!(near(r.other(&left).at, three(&r).at));
    }

    #[test]
    fn only_hands_on_the_rim_are_kept() {
        forget();
        let r = Rim::of(v(0.0, 0.5, 0.3));
        game_hand(1, three(&r));
        assert!(on_rim(1, r.middle + v(0.2, 0.0, 0.0)).is_none());
        store(&MIDDLE, r.middle);
        // In the lap.
        let lap = Hold {
            at: v(0.15, 0.25, 0.0),
            ..three(&r)
        };
        game_hand(1, lap);
        assert!(on_rim(1, r.middle + v(0.2, 0.0, 0.0)).is_none());
        game_hand(1, three(&r));
        game_hand(1, lap);
        let held = on_rim(1, r.middle + v(0.2, 0.0, 0.0)).unwrap();
        assert!(near(held.at, three(&r).at));
        // And the left one from it.
        let left = on_rim(0, r.middle + v(-0.2, 0.0, 0.0)).unwrap();
        assert!(near(left.at, r.other(&three(&r)).at));
        forget();
        assert!(rim().is_none());
        assert!(before_the_seat(v(0.0, 0.45, 0.2)) && !before_the_seat(v(-0.75, 0.45, 0.2)));
    }

    #[test]
    fn a_hand_goes_to_the_rim_by_degrees() {
        let mut e = Ease::NEW;
        e.step([Whose::Player; 2], 1_000_000);
        let p = e.step([Whose::Wheel, Whose::Player], 1_060_000);
        assert!((p[0] - 0.5).abs() < 1e-3 && p[1] == 0.0);
        assert_eq!(e.step([Whose::Wheel; 2], 2_000_000), [1.0; 2]);
        assert_eq!(e.step([Whose::Game, Whose::Wheel], 2_000_001), [0.0, 1.0]);
        let r = Rim::of(v(0.0, 0.5, 0.3));
        let (a, b) = (three(&r), r.other(&three(&r)));
        assert_eq!(between(a, b, 1.0), b);
        assert!(near(between(a, b, 0.5).at, (a.at + b.at) * 0.5));
    }

    #[test]
    fn whose_the_hands_are() {
        use Whose::*;
        let mut o = Own::NEW;
        let seen = |speed: f32, left: bool, right: f32| Seen {
            drives: true,
            speed,
            grips: [Some(0.0), Some(right)],
            left_steers: left,
        };
        // Parked: the player's.
        assert_eq!(o.step(&seen(0.0, false, 0.0), 1), [Player; 2]);
        // Driven with the stick: the game's, and a while longer once it stands.
        assert_eq!(o.step(&seen(5.0, false, 0.0), 2), [Game; 2]);
        assert_eq!(o.step(&seen(0.1, false, 0.0), 10), [Game; 2]);
        assert_eq!(o.step(&seen(0.1, false, 0.0), 10 + STOPPED_US), [Player; 2]);
        // Held: on the wheel, and the other one free.
        assert_eq!(o.step(&seen(9.0, false, 1.0), 3_000_000), [Player, Wheel]);
        assert_eq!(o.step(&seen(9.0, true, 0.5), 3_000_001), [Wheel; 2]);
        assert_eq!(o.step(&seen(9.0, true, 0.1), 3_000_002), [Wheel, Player]);
        // A passenger's are never the game's.
        let rides = Seen {
            drives: false,
            ..seen(20.0, false, 1.0)
        };
        assert_eq!(o.step(&rides, 4_000_000), [Player; 2]);
    }
}
