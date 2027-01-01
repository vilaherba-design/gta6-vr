//! Looking back with the right stick (`look_back`, 0.9.197), what a pad does with R3 held: the
//! game's own turns a camera that is not on screen in VR.
//!
//! - **In a vehicle**, the stick pulled back and held shows what is behind, at once, and ahead
//!   again when it is let go. Only the picture turns: the hands stay at the wheel and the body in
//!   its seat. In a car it is drawn from between the seats, where a driver leans to look back.
//! - **On foot**, a pull turns the player round, at once: half a turn of the view, with the body
//!   and the game's camera (under the view, as after getting out of a car) coming round behind it.
//!
//! The stick must come from its middle and go straight back: a push to a side that slips down is
//! the turn it was.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use viper_rt::math::Vec3;

/// Pulled back this far (0 to 1) it counts ...
const PULL: f32 = 0.75;
/// ... with no more than this much to a side for each unit back (about 27 degrees) ...
const ASKEW: f32 = 0.5;
/// ... and it is let go nearer the middle than this.
const LET_GO: f32 = 0.45;
/// Both ways nearer the middle than this: the next pull counts.
const REARM: f32 = 0.30;

/// The body turns at most this fast (radians/s) while it comes round behind the view, for this long
/// (us), and slower the less is left (1/s): what it is told shows a few frames later, and at one
/// speed to the end it was seen to go up to 45 degrees too far.
const BODY_RATE: f32 = 12.0;
const BODY_EASE: f32 = 6.0;
const BODY_LEAST: f32 = 1.0;
pub const BODY_US: u64 = 800_000;

/// How fast the body turns with `left` (radians) to go; `always` when that is not known.
pub fn body_rate(left: f32, always: f32) -> f32 {
    if !left.is_finite() {
        return always;
    }
    (left.abs() * BODY_EASE).clamp(BODY_LEAST, BODY_RATE)
}

/// (0.9.221) The body turned round comes at once, in the picture the view turns in: coming round at
/// a speed, the eyes were for a moment over its chest or its open neck. What it is told shows a few
/// frames later, so for this long (us) after, it is told nothing more; what is left then goes as above.
pub const ROUND_WAIT_US: u64 = 150_000;

/// One call of the body coming round, `since` (us) after the view was: how much of `left` (radians)
/// to turn now (`None`: at `body_rate`). `told`: it has been turned for this pull already.
pub fn round_step(told: &mut bool, since: u64, left: f32) -> Option<f32> {
    if !left.is_finite() {
        return None;
    }
    if !core::mem::replace(told, true) {
        return Some(left);
    }
    (since < ROUND_WAIT_US).then_some(0.0)
}

/// The player's own smooth turn while the game's camera comes round (radians/s at a full push):
/// about the game's.
const OWN_RATE: f32 = 2.0;
const OWN_DEAD: f32 = 0.15;

/// No look back for this long (us) after Y, and not until the stick has been let go of.
pub const DOOR_US: u64 = 1_500_000;

/// The left grip open: less than what the host takes for held.
pub const LEFT_OPEN: f32 = 0.35;

/// The picture goes no further to the car's middle than this (m).
const MIDDLE_MOST_M: f32 = 0.45;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The stick's pull, from call to call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    armed: bool,
    held: bool,
}

impl Pull {
    pub const NEW: Self = Self {
        armed: false,
        held: false,
    };

    /// One call: the right stick (x to the right, y ahead; `None`: not known, or something else's
    /// now). Whether it is held back, and whether it has just been pulled.
    pub fn step(&mut self, stick: Option<[f32; 2]>) -> (bool, bool) {
        let Some([x, y]) = stick.filter(|s| s.iter().all(|v| v.is_finite())) else {
            // What was pulled before it was ours does not count.
            *self = Self::NEW;
            return (false, false);
        };
        if self.held {
            self.held = y <= -LET_GO;
            return (self.held, false);
        }
        if self.armed && y <= -PULL && x.abs() <= ASKEW * -y {
            *self = Self {
                armed: false,
                held: true,
            };
            return (true, true);
        }
        if x.abs() < REARM && y.abs() < REARM {
            self.armed = true;
        } else if x.abs() >= LET_GO && x.abs() > y.abs() {
            // Gone to a side first: a turn, wherever it goes from there.
            self.armed = false;
        }
        (false, false)
    }
}

/// The player's own turn while the mod has the right stick for the game's camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnTurn {
    armed: bool,
}

impl OwnTurn {
    pub const NEW: Self = Self { armed: false };

    /// One call of `dt` seconds with the stick `x` to the right: how far the view turns (radians,
    /// left positive), smoothly or, with `snap` above 0, that much for each flick.
    pub fn step(&mut self, x: f32, snap: f32, dt: f32) -> f32 {
        if !x.is_finite() || !dt.is_finite() {
            return 0.0;
        }
        if snap > 0.0 {
            if x.abs() < crate::snap::REARM {
                self.armed = true;
            } else if self.armed && x.abs() > crate::snap::FLICK {
                self.armed = false;
                return -snap * x.signum();
            }
            return 0.0;
        }
        if x.abs() <= OWN_DEAD {
            return 0.0;
        }
        -x.signum() * (x.abs() - OWN_DEAD) / (1.0 - OWN_DEAD) * OWN_RATE * dt
    }
}

/// Where the eyes go for the look back (vehicle axes, m, from where they are ahead): between the
/// seats in a car; in an aircraft and on a motorbike also behind the neck, as a head that turns
/// puts them (the open neck was in the picture).
pub fn place(from_middle: f32, cabin: bool, flies: bool) -> Vec3 {
    if cabin || flies {
        Vec3::new(
            to_middle(from_middle),
            if flies { -NECK_M } else { 0.0 },
            0.0,
        )
    } else {
        Vec3::new(0.0, -OPEN_BACK_M, OPEN_UP_M)
    }
}

/// When (us) the picture was last drawn from beside the player's own body (0: it is not now).
static BESIDE_US: AtomicU64 = AtomicU64::new(0);
const BESIDE_FRESH_US: u64 = 300_000;

/// Every frame, from the hook.
pub fn set_beside(on: bool, now_us: u64) {
    BESIDE_US.store(if on { now_us.max(1) } else { 0 }, Ordering::Relaxed);
}

/// For the script: the body is not to be drawn, as the picture is from beside it.
pub fn beside(now_us: u64) -> bool {
    let at = BESIDE_US.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < BESIDE_FRESH_US
}

/// Tried in the game (0.9.197): with less, the character's clothes or the gun on its back are in the
/// picture; with 0.40 in an aircraft the eyes are inside a helicopter's seat.
const NECK_M: f32 = 0.30;
const OPEN_BACK_M: f32 = 0.60;
const OPEN_UP_M: f32 = 0.22;

/// How far to a side (m, to the right) the picture goes for the look back from a seat `from_middle`
/// to the right of the car's middle.
fn to_middle(from_middle: f32) -> f32 {
    if from_middle.is_finite() {
        (-from_middle).clamp(-MIDDLE_MOST_M, MIDDLE_MOST_M)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_from_the_middle_looks_back_until_it_is_let_go() {
        let mut p = Pull::NEW;
        // Held back from before: nothing until it has been in the middle.
        assert_eq!(p.step(Some([0.0, -1.0])), (false, false));
        assert_eq!(p.step(Some([0.0, 0.0])), (false, false));
        assert_eq!(p.step(Some([0.1, -0.5])), (false, false));
        assert_eq!(p.step(Some([0.2, -0.9])), (true, true));
        assert_eq!(p.step(Some([0.6, -0.6])), (true, false));
        assert_eq!(p.step(Some([0.0, -0.4])), (false, false));
        // Not again until the middle.
        assert_eq!(p.step(Some([0.0, -1.0])), (false, false));
        p.step(Some([0.0, 0.0]));
        assert_eq!(p.step(Some([0.0, -1.0])), (true, true));
        // Something else takes the stick: ahead at once.
        assert_eq!(p.step(None), (false, false));
        assert_eq!(p.step(Some([0.0, -1.0])), (false, false));
    }

    #[test]
    fn a_turn_that_slips_down_is_a_turn() {
        let mut p = Pull::NEW;
        p.step(Some([0.0, 0.0]));
        assert_eq!(p.step(Some([0.7, -0.7])), (false, false));
        assert_eq!(p.step(Some([0.95, -0.1])), (false, false));
        assert_eq!(p.step(Some([0.2, -0.95])), (false, false));
        p.step(Some([0.0, 0.0]));
        // Not a whole push either.
        p.step(Some([0.72, -0.1]));
        p.step(Some([0.6, -0.5]));
        assert_eq!(p.step(Some([0.3, -0.9])), (false, false));
        p.step(Some([0.0, 0.0]));
        assert_eq!(p.step(Some([f32::NAN, -1.0])), (false, false));
    }

    #[test]
    fn the_body_slows_down_as_it_comes_round() {
        let always = 200f32.to_radians();
        assert_eq!(body_rate(3.1, always), BODY_RATE);
        assert_eq!(body_rate(-1.0, always), BODY_EASE);
        assert_eq!(body_rate(0.1, always), BODY_LEAST);
        assert_eq!(body_rate(f32::NAN, always), always);
        // Told two frames late, it still does not go past where the player looks.
        let (mut at, mut told) = (0.0f32, [0.0f32; 2]);
        for _ in 0..60 {
            let left = 3.0 - at;
            assert!(left > -0.15, "{left}");
            let step = (body_rate(left, always) * 0.025).min(left.abs()) * left.signum();
            at += told[0];
            told = [told[1], step];
        }
        assert!((3.0 - at).abs() < 0.15, "{at}");
    }

    #[test]
    fn the_body_comes_round_at_once_and_only_once() {
        let mut told = false;
        assert_eq!(round_step(&mut told, 0, 3.0), Some(3.0));
        // Not seen yet: it is not turned the same again.
        assert_eq!(round_step(&mut told, 30_000, 3.0), Some(0.0));
        assert_eq!(round_step(&mut told, ROUND_WAIT_US, 0.2), None);
        let mut told = false;
        assert_eq!(round_step(&mut told, 0, f32::NAN), None);
        assert!(!told);
    }

    #[test]
    fn the_player_goes_on_turning_while_the_camera_comes_round() {
        let mut t = OwnTurn::NEW;
        // Smooth: to the right is negative, nothing at rest.
        assert!((t.step(1.0, 0.0, 0.1) + 0.2).abs() < 1e-5);
        assert!(t.step(-0.5, 0.0, 0.1) > 0.0);
        assert_eq!(t.step(0.1, 0.0, 0.1), 0.0);
        // Snap: once for each flick, and one held from before does not count.
        assert_eq!(t.step(0.9, 0.5, 0.1), 0.0);
        t.step(0.0, 0.5, 0.1);
        assert_eq!(t.step(0.9, 0.5, 0.1), -0.5);
        assert_eq!(t.step(0.9, 0.5, 0.1), 0.0);
        assert_eq!(t.step(f32::NAN, 0.5, 0.1), 0.0);
    }

    #[test]
    fn the_body_is_drawn_again_when_the_look_back_ends_or_stalls() {
        set_beside(true, 1_000);
        assert!(beside(2_000) && !beside(1_000 + BESIDE_FRESH_US));
        set_beside(false, 2_000);
        assert!(!beside(2_000));
    }

    #[test]
    fn a_driver_looks_back_from_between_the_seats() {
        assert_eq!(to_middle(-0.38), 0.38);
        assert_eq!(to_middle(0.38), -0.38);
        // A bus's seat is further off; a motorbike's is in the middle.
        assert_eq!(to_middle(-1.1), MIDDLE_MOST_M);
        assert_eq!(to_middle(0.0), 0.0);
        assert_eq!(to_middle(f32::NAN), 0.0);
    }
}
