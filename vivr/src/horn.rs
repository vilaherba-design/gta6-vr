//! The horn: an open hand pushed onto the middle of the steering wheel (`wheel_horn`, being tested).
//! The host presses the left stick for the game while it stays there (host 0.5.130).
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6): where the wheel
//! is, from the vehicle's own skeleton (`crates/larp-hle/src/helm.rs`), and when a hand is on its
//! middle (`atwheel.rs`: how far out, how deep, that it has to come from the front). Changes:
//! rewritten for this mod; the wheel's place is learnt while the vehicle hardly moves (its place and
//! the driver's may be a frame apart) and kept from the driver's own point; what does not look like
//! a wheel before the driver is not used.
//!
//! [`tick`] (the home thread) finds the wheel, [`hands`] (the hook) feels for it.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::{Game, Result};
use viper_rt::engine;
use viper_rt::layout::game::{self as g, native_mesh as nm};
use viper_rt::math::Vec3;

use crate::car::to_frame;
use crate::grab::Cell;
use crate::head::rotate;
use crate::magazine::{get, skeleton_of};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// VRG1 flags: in a vehicle and fists, which never go together otherwise (the fists' flag is for who
/// is on foot): the horn. (In a vehicle the first is told all the time.)
pub const GAME_HORN: u32 = 1 << 9;

/// The wheel's bone in a vehicle (joaat of `steeringwheel`).
const STEERINGWHEEL: u32 = 0x4EFA_9C74;
/// Nothing hangs deeper in a vehicle.
const DEEPEST: usize = 24;

/// How large a wheel is (m), and how far out its middle goes of that.
const RIM: f32 = 0.185;
const PAD: f32 = 0.62;
/// As near as this before the wheel the hand is on it, and back out by that much more it is off (m).
const TOUCHES: f32 = 0.03;
const LEAVES: f32 = 0.025;
/// Deeper than this, or further before the wheel, a hand is not on its way to it (m).
const THROUGH: f32 = 0.20;
const BEFORE: f32 = 0.30;
/// From the palm to the fingertips (m).
const TIPS: f32 = 0.085;
/// A hand whose grip was closed not longer ago than this just let go of the rim.
const LET_GO_US: u64 = 300_000;
const OPEN: f32 = 0.35;
/// Where a wheel is, from the driver's eyes (their axes, m): to a side, ahead, up.
const SIDE: f32 = 0.25;
const AHEAD: [f32; 2] = [0.15, 1.0];
const UP: [f32; 2] = [-0.85, -0.08];
/// The wheel is looked for this often, and learnt below this speed (m/s), a part of the way each time.
const LOOK_US: u64 = 200_000;
const SLOW: f32 = 1.0;
const LEARN: f32 = 0.3;
/// The hook's word that the player drives, and the horn's, count for this long.
const FRESH_US: u64 = 350_000;
const HORN_US: u64 = 80_000;
const FELT_US: u64 = 60_000;

/// The wheel in the driver's axes, from the driver's own point: its middle, and the way along its
/// column, away from the driver.
#[derive(Clone, Copy, Debug)]
struct Wheel {
    at: Vec3,
    along: Vec3,
}

static WHEEL: Cell<Option<Wheel>> = Cell::new(None);
static DRIVES_US: AtomicU64 = AtomicU64::new(0);
static HORN: AtomicU64 = AtomicU64::new(0);
static FELT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static N: AtomicU32 = AtomicU32::new(0);

// --- The home thread: where the wheel is ------------------------------------------------------------

/// A bone in the vehicle's axes, from its place on the one above it and so on up: its place and
/// its way ahead. `bone` gives each one's turn, place and the one above it.
fn placed(
    first: usize,
    mut bone: impl FnMut(usize) -> Option<([f32; 4], Vec3, Option<usize>)>,
) -> Option<(Vec3, Vec3)> {
    let (mut at, mut ahead) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
    let mut next = Some(first);
    for _ in 0..DEEPEST {
        let Some(i) = next else {
            return Some((at, ahead));
        };
        let (q, t, up) = bone(i)?;
        // (What is not written yet is no turn.)
        let long = q.iter().map(|v| v * v).sum::<f32>();
        if !(0.98..1.02).contains(&long) || !t.is_finite() || t.length() > 30.0 {
            return None;
        }
        at = rotate(q, at) + t;
        ahead = rotate(q, ahead);
        next = up;
    }
    None
}

/// The steering wheel of a vehicle, in its own axes.
///
/// # Safety
/// A live vehicle, on the home thread.
unsafe fn wheel_of(vehicle: usize) -> Option<(Vec3, Vec3)> {
    let skel = skeleton_of(vehicle)?;
    let data = get::<usize>(skel + nm::SKEL_DATA_ARRAY)?;
    let places = get::<usize>(skel + nm::SKEL_BUFFER)?;
    let count = usize::from(get::<u16>(data + nm::SKEL_DATA_NUM_BONES)?).min(1024);
    let parents = get::<usize>(data + nm::SKEL_DATA_PARENTS)?;
    type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
    let index: BoneIndex = core::mem::transmute::<usize, BoneIndex>(viper_rt::link::game_addr(
        g::SKEL_CONVERT_BONE_ID_TO_IDX.rva,
    ));
    let mut i = -1i32;
    if !index(skel, STEERINGWHEEL, &mut i) || !(0..count as i32).contains(&i) {
        return None;
    }
    placed(i as usize, |b| {
        let [x, y, z, w, a, b_, c] = get::<[f32; 7]>(places + b * nm::TRANSFORM_V_SIZE)?;
        let up = get::<i16>(parents + 2 * b)?;
        let up = usize::try_from(up).ok().filter(|u| *u < count);
        Some(([x, y, z, w], Vec3::new(a, b_, c), up))
    })
}

/// Home thread, about once a frame.
pub fn tick(game: &Game<'_>) -> Result<()> {
    static LOOKED: AtomicU64 = AtomicU64::new(0);
    static VEHICLE: AtomicUsize = AtomicUsize::new(0);
    let now = viper_rt::sys::now_us();
    let drives = DRIVES_US.load(Ordering::Relaxed);
    if !on() || now.saturating_sub(drives) > FRESH_US || !crate::settled::yes() {
        return Ok(());
    }
    if now.saturating_sub(LOOKED.load(Ordering::Relaxed)) < LOOK_US {
        return Ok(());
    }
    LOOKED.store(now, Ordering::Relaxed);
    let me = game.player()?;
    let Some(v) = me.vehicle()?.map(|v| v.entity().address()) else {
        return Ok(());
    };
    let new = VEHICLE.swap(v, Ordering::Relaxed) != v;
    let ped = me.entity().address();
    // SAFETY: both live, on the home thread.
    let (found, speed) = unsafe {
        let found = wheel_of(v).map(|(at, along)| {
            let (out, into) = (engine::basis(v), engine::basis(ped));
            let world = |p: Vec3| out[0] * p.x + out[1] * p.y + out[2] * p.z;
            let from = engine::position(v) - engine::position(ped);
            Wheel {
                at: to_frame(into, from + world(at)),
                along: to_frame(into, world(along)),
            }
        });
        (found, engine::velocity(v).map_or(0.0, |v| v.length()))
    };
    if new {
        viper::log!(
            "vr horn: the steering wheel, from the driver's own point: {}",
            match found {
                Some(w) => alloc::format!(
                    "({:.2}, {:.2}, {:.2}), its column along ({:.2}, {:.2}, {:.2}), at {speed:.1} m/s",
                    w.at.x, w.at.y, w.at.z, w.along.x, w.along.y, w.along.z
                ),
                None => String::from("not found (no horn by hand here)"),
            }
        );
    }
    WHEEL.with(|w| {
        *w = match (*w, found) {
            (Some(was), Some(now)) if !new => Some(if speed < SLOW {
                Wheel {
                    at: was.at + (now.at - was.at) * LEARN,
                    along: now.along,
                }
            } else {
                was
            }),
            // (The first time too: at speed the two places may be a metre apart.)
            (_, found) => found.filter(|_| speed < SLOW),
        };
    });
    Ok(())
}

// --- The hook: the hands -----------------------------------------------------------------------------

/// A hand at the horn: nowhere near, before it, or on it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Away,
    Before,
    On,
}

impl At {
    /// Only a push from the front sounds it, not a hand that comes from the lap or along the rim.
    fn step(self, deep: Option<f32>) -> Self {
        match (self, deep) {
            (_, None) => Self::Away,
            (Self::On, Some(d)) if d > -TOUCHES - LEAVES => Self::On,
            (Self::Before, Some(d)) if d > -TOUCHES => Self::On,
            (_, Some(d)) if d <= -TOUCHES => Self::Before,
            _ => Self::Away,
        }
    }
}

/// How deep a hand (its palm, and the way of its fingers) is in the middle of the wheel, from the
/// driver's side, if it is over it (m; under 0: before it).
fn deep(w: &Wheel, palm: Vec3, along: Vec3) -> Option<f32> {
    [palm, palm + along * TIPS]
        .into_iter()
        .filter_map(|p| {
            let d = p - w.at;
            let in_ = d.dot(w.along);
            let out = (d - w.along * in_).length();
            (out < RIM * PAD).then_some(in_)
        })
        .reduce(f32::max)
        .filter(|d| (-BEFORE..THROUGH).contains(d))
}

/// Whether that may be a steering wheel before who has their eyes there.
fn sane(w: &Wheel, eyes: Vec3) -> bool {
    let d = w.at - eyes;
    d.x.abs() < SIDE
        && (AHEAD[0]..AHEAD[1]).contains(&d.y)
        && (UP[0]..UP[1]).contains(&d.z)
        && w.along.y > 0.3
}

/// One hand as the hook sees it: its palm and the way of its fingers (the driver's axes, from the
/// driver's own point), how far its grip is closed, and whether it has nothing else to do.
#[derive(Clone, Copy)]
pub struct Hand {
    pub palm: Vec3,
    pub along: Vec3,
    pub grip: f32,
    pub free: bool,
}

pub struct Horn {
    at: [At; 2],
    /// When each hand was last seen closed or busy.
    busy_us: [u64; 2],
}

impl Horn {
    pub const fn new() -> Self {
        Self {
            at: [At::Away; 2],
            busy_us: [0; 2],
        }
    }

    /// Whether each hand is on the middle of the wheel now.
    fn step(&mut self, now: u64, wheel: &Wheel, hands: [Option<Hand>; 2]) -> [bool; 2] {
        for k in 0..2 {
            let open = hands[k].filter(|h| h.free && h.grip < OPEN);
            if open.is_none() {
                self.busy_us[k] = now;
            }
            let d = open
                .filter(|_| now.saturating_sub(self.busy_us[k]) >= LET_GO_US)
                .and_then(|h| deep(wheel, h.palm, h.along));
            self.at[k] = self.at[k].step(d);
        }
        self.at.map(|a| a == At::On)
    }

    /// The hook, each call while the player drives: the hands, and the eyes (the driver's axes, from
    /// the driver's own point).
    pub fn hands(&mut self, now: u64, eyes: Vec3, hands: [Option<Hand>; 2]) {
        DRIVES_US.store(now, Ordering::Relaxed);
        // (Being written just now: as it was a moment ago.)
        let Some(w) = WHEEL.with(|w| *w) else {
            return;
        };
        let Some(w) = w.filter(|w| sane(w, eyes)) else {
            self.at = [At::Away; 2];
            return;
        };
        let was = self.at;
        let on = self.step(now, &w, hands);
        for k in 0..2 {
            if on[k] {
                HORN.store(now, Ordering::Relaxed);
                if was[k] != At::On {
                    FELT[k].store(now, Ordering::Relaxed);
                    N.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

/// The VRG1 flags: the horn, and the buzz of the hand that found it.
pub fn flags(now_us: u64, seated: bool) -> u32 {
    let within = |t: &AtomicU64, us: u64| {
        let at = t.load(Ordering::Relaxed);
        seated && at != 0 && now_us.saturating_sub(at) < us
    };
    (if within(&HORN, HORN_US) { GAME_HORN } else { 0 })
        | if within(&FELT[0], FELT_US) {
            crate::holster::GAME_HOLSTER_L
        } else {
            0
        }
        | if within(&FELT[1], FELT_US) {
            crate::holster::GAME_HOLSTER_R
        } else {
            0
        }
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | wheel_horn {}: {} times",
        if on() { "on" } else { "off" },
        N.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    /// As in a car of the game: the column leans, the wheel sits at its end (larp-vr's numbers).
    fn bone(i: usize) -> Option<([f32; 4], Vec3, Option<usize>)> {
        Some(match i {
            2 => ([0.0, 0.0, 0.0, 1.0], v(0.0, -0.350, 0.0), Some(1)),
            1 => ([-0.216, 0.0, 0.0, 0.9764], v(-0.363, 0.587, 0.315), Some(0)),
            0 => ([0.0, 0.0, 0.0, 1.0], v(0.0, 0.0, 0.0), None),
            _ => return None,
        })
    }

    #[test]
    fn a_wheel_is_where_the_bones_above_it_put_it() {
        let (at, along) = placed(2, bone).unwrap();
        assert!((at - v(-0.363, 0.270, 0.463)).length() < 2.0e-3, "{at:?}");
        // Along the column is ahead and down.
        assert!(along.y > 0.9 && along.z < -0.4, "{along:?}");
        // What is not written yet, and a ring of bones, are nothing.
        assert!(placed(2, |i| bone(i).map(|b| ([7.0, 0.0, 0.0, 1.0], b.1, b.2))).is_none());
        assert!(placed(2, |_| bone(2).map(|b| (b.0, b.1, Some(2)))).is_none());
    }

    fn wheel() -> Wheel {
        Wheel {
            at: v(0.0, 0.45, 0.25),
            along: v(0.0, 0.9, -0.436),
        }
    }

    #[test]
    fn a_wheel_is_before_the_driver() {
        let eyes = v(0.0, 0.05, 0.65);
        assert!(sane(&wheel(), eyes));
        let w = |at: Vec3| Wheel { at, ..wheel() };
        // The passenger's side, behind, overhead.
        assert!(!sane(&w(v(-0.7, 0.45, 0.25)), eyes));
        assert!(!sane(&w(v(0.0, -0.3, 0.25)), eyes) && !sane(&w(v(0.0, 0.45, 0.9)), eyes));
    }

    /// An open hand so far before (+) the wheel's middle, and so far to a side of it.
    fn hand(before: f32, side: f32, grip: f32) -> Option<Hand> {
        let w = wheel();
        Some(Hand {
            palm: w.at - w.along * (before + TIPS) + v(side, 0.0, 0.0),
            along: w.along,
            grip,
            free: true,
        })
    }

    #[test]
    fn a_push_from_the_front_sounds_it_until_the_hand_is_back() {
        let (w, mut h) = (wheel(), Horn::new());
        let mut go = |ms: u64, before: f32, side: f32, grip: f32| {
            h.step(1_000_000 + ms * 1000, &w, [None, hand(before, side, grip)])[1]
        };
        assert!(!go(0, 0.2, 0.0, 0.0) && !go(400, 0.1, 0.0, 0.0));
        assert!(go(420, 0.02, 0.0, 0.0) && go(440, -0.05, 0.0, 0.0) && go(460, 0.05, 0.0, 0.0));
        assert!(!go(480, 0.08, 0.0, 0.0));
        // Along the rim into it, and out of the lap: no push from the front.
        assert!(!go(500, 0.0, 0.2, 0.0) && !go(520, 0.0, 0.05, 0.0));
        // The hand that holds the rim, and the one that just let go of it.
        assert!(!go(600, 0.1, 0.0, 1.0) && !go(700, 0.1, 0.0, 0.0) && !go(720, 0.0, 0.0, 0.0));
        assert!(!go(1_100, 0.1, 0.0, 0.0) && go(1_120, 0.0, 0.0, 0.0));
    }
}
