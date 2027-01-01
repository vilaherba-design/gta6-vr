//! "The camera leads" (0.9.58, VRIK-like): on foot the camera no longer rides the animated head
//! bone (it breathes, bobs and fidgets, and the picture trembled with it); it sits at a fixed eye
//! point on the body, which only moves when the stance changes (crouching, cover). The headset's
//! own movement (leaning, crouching for real, the eyes swinging round the neck as the head turns)
//! is added to the picture every frame on the game's viewport (viewport.rs), never by attaching
//! the camera anew (that smears the picture). The character's head turns with the view and is
//! shrunk to nothing, so the camera never sees into it.
//!
//! Calibration (Ctrl+Alt+C): stand straight with both arms stretched out to the sides; after
//! a few seconds the mod measures the distance between the controllers (about your height, less
//! the hands), and from it your height, eye height and arm length. Your movements are then scaled
//! to the character: crouching to half your eye height takes the camera to half the character's,
//! and stretching your arm out stretches the character's arm out.
//!
//! This file holds the arithmetic (tested) and the two sides that run apart: the hook calls
//! (game thread) set what is wanted, and the pose detour (pose.rs, animation threads) writes the
//! head's bones.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::native_mesh as nm;
use viper_rt::math::Vec3;

use crate::head::{qmul, rotate, Xform};

// --- Settings and limits ------------------------------------------------------------------------

/// The stance changed (the head bone, smoothed, is this far from the eye point's height, m).
pub const RELEVEL_M: f32 = 0.20;
/// ... or this far to a side or ahead (m).
pub const RELEVEL_SIDE_M: f32 = 0.30;
/// (escala1) Upwards a smaller change is enough: standing straight is the highest the head stays,
/// so an eye point taken from a bent or stumbling body (e.g. when the VR is turned on) comes back
/// up to the standing head instead of staying low for the whole session.
pub const RELEVEL_UP_M: f32 = 0.08;
/// ... for at least this long (us), with the head bone held still at the new place (within
/// `STEADY_M` of the smoothed one) all that time: a jump or a stumble goes away again.
pub const RELEVEL_US: u64 = 700_000;
pub const STEADY_M: f32 = 0.06;
/// Smoothing of the head bone for the stance (s).
pub const STANCE_TAU_S: f32 = 0.4;
/// (0.9.174) The game crouches the character or stands it up: the eye point goes with the head
/// bone, this smoothly, instead of waiting for it to be still and jumping there (it came 1 to 2 s
/// after the body: the hands and the shoulders were off meanwhile). It starts when the body
/// module says so, or when the head has been this far up or down for this long; it goes on for
/// `CHASE_US` and until the eyes are there, `CHASE_MOST_US` at most.
const CHASE_FROM_M: f32 = 0.30;
const CHASE_AFTER_US: u64 = 200_000;
const CHASE_US: u64 = 1_300_000;
const CHASE_MOST_US: u64 = 2_500_000;
const CHASE_THERE_M: f32 = 0.03;
const CHASE_TAU_S: f32 = 0.10;
/// (0.9.182) An eye point taken while a scene or a load was still moving the body stayed up to
/// `RELEVEL_SIDE_M` off for good (seen 25-12-2026: 28 cm behind the head, the neck's inside in
/// view). The head still (`STEADY_M`) this far from it for this long: the eye point goes to it,
/// smoothly, until this near.
const REST_FROM_M: f32 = 0.10;
const REST_US: u64 = 2_000_000;
const REST_THERE_M: f32 = 0.02;
const REST_TAU_S: f32 = 0.35;
/// Swimming: see [`EyePoint::swim`].
pub const SWIM_SLACK_M: f32 = 0.12;
const SWIM_TAU_S: f32 = 0.12;
/// The headset may move the picture this far from the eye point: to a side or ahead, down, up (m).
pub const MAX_LEAN_M: f32 = 0.45;
pub const MAX_DOWN_M: f32 = 1.1;
pub const MAX_UP_M: f32 = 0.25;
/// The head turns with the view at most this much from the body (radians): yaw, pitch.
pub const MAX_HEAD_YAW: f32 = 1.4;
pub const MAX_HEAD_PITCH: f32 = 1.1;
/// The head's size while hidden.
pub const HIDDEN_SCALE: f32 = 0.01;
/// Calibration: from the grip (in the palm) to the finger tips (m); the width between the
/// shoulder JOINTS (where the character's upper arm starts, not the outer shoulders) and the
/// eye height as parts of the height (adult averages).
const GRIP_TO_TIP_M: f32 = 0.11;
const SHOULDERS_OF_HEIGHT: f32 = 0.19;
const EYES_OF_HEIGHT: f32 = 0.936;
/// From the wrist to the grip (m), as `hand_back`.
const WRIST_TO_GRIP_M: f32 = 0.08;
/// Calibration waits this long after the key (us), then measures for this long.
pub const CALIB_WAIT_US: u64 = 4_000_000;
pub const CALIB_MEASURE_US: u64 = 1_000_000;
/// The frame the viewport is made from must be this close to where the game says its camera is
/// (m) this many times before the headset's movement is put on it.
const VERIFY_M: f32 = 0.5;
const VERIFY_N: u32 = 30;
const VERIFY_KEEP: u32 = 4000;

// --- Calibration --------------------------------------------------------------------------------

/// The player's body, measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calib {
    /// Height and eye height (m).
    pub height: f32,
    pub eyes: f32,
    /// Shoulder to wrist (m).
    pub arm: f32,
    /// Where the headset was standing straight (OpenXR LOCAL, m): the zero of leaning and
    /// crouching.
    pub stand: [f32; 3],
}

/// From the headset and both grips (OpenXR LOCAL: +Y up) in a T pose: the player's body, or why
/// not.
pub fn calibrate(head: [f32; 3], left: [f32; 3], right: [f32; 3]) -> Result<Calib, String> {
    let d = |a: [f32; 3], b: [f32; 3]| {
        let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
        libm::sqrtf(x * x + y * y + z * z)
    };
    if [head, left, right].iter().flatten().any(|v| !v.is_finite()) {
        return Err("no headset or controller".into());
    }
    let span = d(left, right);
    if !(1.0..=2.4).contains(&span) {
        return Err(format!(
            "the hands are {span:.2} m apart: stretch both arms out to the sides"
        ));
    }
    // The hands at about shoulder height: 0.05 to 0.6 m below the eyes.
    for (name, h) in [("left", left), ("right", right)] {
        let below = head[1] - h[1];
        if !(-0.05..=0.6).contains(&below) {
            return Err(format!(
                "the {name} hand is {below:.2} m below the eyes: hold the arms level, at the shoulders"
            ));
        }
    }
    let height = span + 2.0 * GRIP_TO_TIP_M;
    let arm = span * 0.5 - height * SHOULDERS_OF_HEIGHT * 0.5 - WRIST_TO_GRIP_M;
    if !(0.35..=0.9).contains(&arm) {
        return Err(format!("an arm length of {arm:.2} m is not likely"));
    }
    Ok(Calib {
        height,
        eyes: height * EYES_OF_HEIGHT,
        arm,
        stand: head,
    })
}

/// How the player's movements are scaled to the character's body: (head, arms). 1 when either
/// side is not known.
pub fn scales(calib: Option<&Calib>, char_eyes: f32, char_arm: f32) -> (f32, f32) {
    let Some(c) = calib else { return (1.0, 1.0) };
    let head = if char_eyes > 0.8 && c.eyes > 0.8 {
        (char_eyes / c.eyes).clamp(0.6, 1.6)
    } else {
        1.0
    };
    let arm = if char_arm > 0.3 && c.arm > 0.3 {
        (char_arm / c.arm).clamp(0.6, 1.6)
    } else {
        1.0
    };
    (head, arm)
}

/// A headset this far above the standing height (m) for this long (us) raises it.
pub const RISE_M: f32 = 0.02;
pub const RISE_US: u64 = 800_000;

/// Standing straight is the highest the headset stays for a while: a headset that stays above
/// the standing height (`up` m above it now) for [`RISE_US`] raises it by the least it was above
/// in that time (a jump or a moment on tiptoe is over sooner). `since` and `least` are kept
/// between the calls. The rise to make now (m), if any.
pub fn stand_rise(since: &mut u64, least: &mut f32, up: f32, now_us: u64) -> Option<f32> {
    if !(up > RISE_M) {
        *since = 0;
        return None;
    }
    if *since == 0 {
        *since = now_us.max(1);
        *least = up;
        return None;
    }
    *least = least.min(up);
    if now_us.saturating_sub(*since) < RISE_US {
        return None;
    }
    *since = 0;
    Some(*least)
}

/// (0.9.168) The standing height also comes down. It only rose: a headset lifted off the head, or
/// a player who stood and then sat down, left it too high, and the body crouched for good. A
/// headset that rests in one band of heights below it is the player's own standing (or sitting)
/// height: after `SETTLE_NEAR_US` a little below, `SETTLE_FAR_US` far below (a crouch is held for
/// less, or moves), the standing height eases down to it.
const SETTLE_FROM_M: f32 = 0.03;
/// (0.9.174) The setting `seated` (default off): the player is in a chair. The height the headset
/// has when it is turned on or off is standing straight, and a calibrated height (measured on
/// foot, it would leave the body crouched for good) no longer holds it.
static SEATED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn set_seated(on: bool) {
    SEATED.store(on, core::sync::atomic::Ordering::Relaxed);
}

pub fn seated() -> bool {
    SEATED.load(core::sync::atomic::Ordering::Relaxed)
}

/// The height (OpenXR LOCAL, m) that counts as standing straight now: the one calibrated, on
/// foot, else where the neck is.
pub fn stand_height(calibrated: Option<f32>, neck: f32, seated: bool) -> f32 {
    calibrated.filter(|_| !seated).unwrap_or(neck)
}
const SETTLE_NEAR_M: f32 = 0.18;
const SETTLE_NEAR_US: u64 = 4_000_000;
const SETTLE_FAR_US: u64 = 10_000_000;
/// (0.9.252) Further below than any chair (m) the player is down on their own legs, and may stay there
/// keeping still: the view came up by itself after 10 s and a hand on the floor no longer reached it.
const SETTLE_LEGS_M: f32 = 0.52;
const SETTLE_LEGS_US: u64 = 90_000_000;
const SETTLE_BAND_M: f32 = 0.06;
const SETTLE_MPS: f32 = 0.08;

#[derive(Clone, Copy)]
pub struct Settle {
    low: f32,
    high: f32,
    since: u64,
    last: u64,
    going: bool,
}

impl Settle {
    pub const NONE: Self = Self {
        low: 0.0,
        high: 0.0,
        since: 0,
        last: 0,
        going: false,
    };

    pub fn reset(&mut self) {
        *self = Self::NONE;
    }

    pub fn going(&self) -> bool {
        self.going
    }

    /// How much to take off the standing height `stand` now (m), the headset's neck at `y`.
    pub fn step(&mut self, y: f32, stand: f32, now_us: u64) -> f32 {
        let below = stand - y;
        if !below.is_finite() || below <= if self.going { 0.002 } else { SETTLE_FROM_M } {
            self.reset();
            return 0.0;
        }
        let (low, high) = (self.low.min(y), self.high.max(y));
        if self.since == 0 || high - low > SETTLE_BAND_M {
            *self = Self {
                low: y,
                high: y,
                since: now_us.max(1),
                last: now_us,
                going: false,
            };
            return 0.0;
        }
        (self.low, self.high) = (low, high);
        let dt = now_us.saturating_sub(self.last).min(100_000) as f32 * 1.0e-6;
        self.last = now_us;
        let wait = if below < SETTLE_NEAR_M {
            SETTLE_NEAR_US
        } else if below < SETTLE_LEGS_M || self.going {
            SETTLE_FAR_US
        } else {
            SETTLE_LEGS_US
        };
        self.going = self.going || now_us.saturating_sub(self.since) >= wait;
        if self.going {
            (SETTLE_MPS * dt).min(below)
        } else {
            0.0
        }
    }
}

/// The headset's movement from where it stood (world axes, m, already scaled) kept within reach.
pub fn clamp_lean(v: Vec3) -> Vec3 {
    if !v.is_finite() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    let side = libm::sqrtf(v.x * v.x + v.y * v.y);
    let k = if side > MAX_LEAN_M {
        MAX_LEAN_M / side
    } else {
        1.0
    };
    Vec3::new(v.x * k, v.y * k, v.z.clamp(-MAX_DOWN_M, MAX_UP_M))
}

// --- The eye point on the body ------------------------------------------------------------------

/// (0.9.173) Below this much of the ped's own up axis along the world's, the body lies down. A
/// ragdoll's axes lie down with it (measured 24-12-2026: a 7 m fall put the camera 13 cm under
/// the ground, and the skeleton still read as upright, being read in those same axes).
pub const LYING_UP: f32 = 0.7;
/// Lying down, the eyes stay this far above the ped's own place at least (m).
const LYING_EYES_M: f32 = 0.25;

pub fn lying(up_z: f32) -> bool {
    up_z.is_finite() && up_z < LYING_UP
}

/// The camera's offset `off` (the ped's axes, whose world z parts are `z` = right, ahead, up)
/// raised along the world's up so that the eyes of a lying body are not under the ground.
pub fn above_ground(off: Vec3, z: Vec3) -> Vec3 {
    if !lying(z.z) || !z.is_finite() || !off.is_finite() {
        return off;
    }
    off + z * (LYING_EYES_M - off.dot(z)).max(0.0)
}

/// Where the camera sits on the body (the ped's axes), kept until the stance changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct EyePoint {
    /// The head bone, smoothed (the ped's axes).
    pub smooth: Option<Vec3>,
    /// The head bone's place the eye point was taken from.
    pub anchor: Option<Vec3>,
    /// Since when (us) the smoothed head is away from the anchor.
    pub away_since: u64,
    /// How many times the stance was taken anew.
    pub relevels: u32,
    /// Since when (us) it goes with the head (0: it does not), and since when the head is far.
    chase_from: u64,
    far_since: u64,
    /// Since when (us) the still head is a little away, and whether the eye point goes to it.
    rest_since: u64,
    resting: bool,
}

impl EyePoint {
    pub const NEW: EyePoint = EyePoint {
        smooth: None,
        anchor: None,
        away_since: 0,
        relevels: 0,
        chase_from: 0,
        far_since: 0,
        rest_since: 0,
        resting: false,
    };

    pub fn forget(&mut self) {
        *self = EyePoint::NEW;
    }

    /// The eye point alone, to go on from it later: the head it is measured against and the times
    /// start afresh.
    pub fn kept(&self) -> Option<EyePoint> {
        self.anchor.map(|_| EyePoint {
            anchor: self.anchor,
            relevels: self.relevels,
            ..EyePoint::NEW
        })
    }

    /// (0.9.172) In the water the body lies down and stands up again in half a second, the head
    /// 0.7 m ahead: the kept eye point showed the player's own back until the stance was taken
    /// anew. There the eye point goes after the head bone, [`SWIM_SLACK_M`] behind at most (so
    /// the strokes do not sway the picture).
    pub fn swim(&mut self, head: Option<Vec3>, dt_s: f32) {
        let (Some(h), Some(a)) = (head.filter(|h| h.is_finite()), self.anchor) else {
            return;
        };
        let d = h - a;
        let far = d.length();
        if !(far > SWIM_SLACK_M) || !(dt_s > 0.0) {
            return;
        }
        let k = 1.0 - libm::expf(-dt_s / SWIM_TAU_S);
        self.anchor = Some(a + d * ((far - SWIM_SLACK_M) / far * k));
        self.away_since = 0;
    }

    /// The stance is changing now: the eye point goes with the head from here.
    pub fn chase(&mut self, now_us: u64) {
        self.chase_from = now_us.max(1);
        self.far_since = 0;
    }

    /// One reading of the head bone as [`EyePoint::step`], going with it while the game changes
    /// the stance. Returns the anchor.
    pub fn follow(&mut self, head: Option<Vec3>, dt_s: f32, now_us: u64) -> Option<Vec3> {
        let head = head.filter(|h| h.is_finite());
        let (Some(a), true) = (self.anchor, dt_s > 0.0) else {
            return self.step(head, dt_s, now_us);
        };
        if self.chase_from == 0 {
            if let Some(h) = head {
                let side = libm::sqrtf((h.x - a.x) * (h.x - a.x) + (h.y - a.y) * (h.y - a.y));
                if (h.z - a.z).abs() <= CHASE_FROM_M || side > RELEVEL_SIDE_M {
                    self.far_since = 0;
                } else if self.far_since == 0 {
                    self.far_since = now_us.max(1);
                } else if now_us.saturating_sub(self.far_since) >= CHASE_AFTER_US {
                    self.chase(now_us);
                }
            }
        }
        if self.chase_from == 0 {
            return self.step(head, dt_s, now_us);
        }
        let mut there = false;
        if let Some(h) = head {
            let a = a + (h - a) * (1.0 - libm::expf(-dt_s / CHASE_TAU_S));
            there = (h - a).length() < CHASE_THERE_M;
            self.anchor = Some(a);
            self.smooth = Some(a);
        }
        self.away_since = 0;
        let been = now_us.saturating_sub(self.chase_from);
        if (there && been >= CHASE_US) || been >= CHASE_MOST_US {
            self.chase_from = 0;
            self.relevels += 1;
        }
        self.anchor
    }

    /// One reading of the head bone (`None`: not read). Returns the anchor (the head bone's
    /// place to put the eyes on), new or kept.
    pub fn step(&mut self, head: Option<Vec3>, dt_s: f32, now_us: u64) -> Option<Vec3> {
        if let Some(h) = head.filter(|h| h.is_finite()) {
            let s = match self.smooth {
                Some(s) if dt_s > 0.0 => {
                    let k = 1.0 - libm::expf(-dt_s / STANCE_TAU_S);
                    s + (h - s) * k
                }
                Some(s) => s,
                None => h,
            };
            self.smooth = Some(s);
            match self.anchor {
                None => self.anchor = Some(s),
                Some(a) => {
                    let side = libm::sqrtf((s.x - a.x) * (s.x - a.x) + (s.y - a.y) * (s.y - a.y));
                    let steady = (h - s).length() <= STEADY_M;
                    if !steady {
                        self.away_since = 0;
                    } else if (s.z - a.z).abs() > RELEVEL_M
                        || s.z - a.z > RELEVEL_UP_M
                        || side > RELEVEL_SIDE_M
                    {
                        if self.away_since == 0 {
                            self.away_since = now_us.max(1);
                        } else if now_us.saturating_sub(self.away_since) >= RELEVEL_US {
                            self.anchor = Some(s);
                            self.away_since = 0;
                            self.relevels += 1;
                        }
                    } else {
                        self.away_since = 0;
                        self.rest(a, s, steady, dt_s, now_us);
                    }
                }
            }
        }
        self.anchor
    }

    /// The still head `s` a little away from the anchor `a`, see [`REST_FROM_M`].
    fn rest(&mut self, a: Vec3, s: Vec3, steady: bool, dt_s: f32, now_us: u64) {
        let far = (s - a).length();
        if !steady
            || far
                <= if self.resting {
                    REST_THERE_M
                } else {
                    REST_FROM_M
                }
        {
            self.rest_since = 0;
            self.resting = false;
            return;
        }
        if self.rest_since == 0 {
            self.rest_since = now_us.max(1);
        }
        self.resting |= now_us.saturating_sub(self.rest_since) >= REST_US;
        if self.resting && dt_s > 0.0 {
            self.anchor = Some(a + (s - a) * (1.0 - libm::expf(-dt_s / REST_TAU_S)));
        }
    }
}

/// The eye point from the anchor: straight up the body's front (not where the view looks: the
/// headset's own movement swings the eyes round the neck), as the ped's axes.
pub fn eye_point(anchor: Vec3, forward: f32, up: f32) -> Vec3 {
    let g = anchor + Vec3::new(0.0, forward, up);
    Vec3::new(
        g.x.clamp(-0.5, 0.5),
        g.y.clamp(-0.5, 0.9),
        g.z.clamp(-0.2, 1.2),
    )
}

// --- The head turned with the view and hidden (pose detour side) ---------------------------------

/// The turn of the head from the body's front to the view (the ped's axes: x right, y ahead, z
/// up), `rel_yaw` (radians, left positive as headings) and `pitch` (up positive), clamped.
pub fn view_turn(rel_yaw: f32, pitch: f32) -> [f32; 4] {
    let y = rel_yaw.clamp(-MAX_HEAD_YAW, MAX_HEAD_YAW) * 0.5;
    let p = pitch.clamp(-MAX_HEAD_PITCH, MAX_HEAD_PITCH) * 0.5;
    let qy = [0.0, 0.0, libm::sinf(y), libm::cosf(y)];
    let qp = [libm::sinf(p), 0.0, 0.0, libm::cosf(p)];
    qmul(qy, qp)
}

/// A bone of the head at `t` turned by `q` and shrunk by `s` round the head's place `pivot`.
pub fn head_place(pivot: Vec3, q: [f32; 4], s: f32, t: Vec3) -> Vec3 {
    pivot + rotate(q, (t - pivot) * s)
}

const MAX_HEAD_BONES: usize = 512;
/// Bones that do not hang from the head but sit inside it (the face's, the eyes', the hair's of
/// other parts): within this of the head bone, and not below it (m).
const NEAR_HEAD_M: f32 = 0.20;
const NEAR_HEAD_BELOW_M: f32 = 0.02;
static H_SKEL: AtomicUsize = AtomicUsize::new(0);
static H_HEAD: AtomicU32 = AtomicU32::new(u32::MAX);
static H_PARENT: AtomicU32 = AtomicU32::new(u32::MAX);
static H_COUNT: AtomicU32 = AtomicU32::new(0);
static H_LIST: [AtomicU16; MAX_HEAD_BONES] = [const { AtomicU16::new(0) }; MAX_HEAD_BONES];
/// (pelo2) The other bones of the parts only some of whose bones (fewer than half) hang from
/// the head: hidden with it only in the body key's test step 2. Their count; how many bones of
/// parts mostly on the head are in [`H_LIST`]; the poses the test step hid these in.
static H_LIST_B: [AtomicU16; MAX_HEAD_BONES] = [const { AtomicU16::new(0) }; MAX_HEAD_BONES];
static H_COUNT_B: AtomicU32 = AtomicU32::new(0);
static H_WHOLE: AtomicU32 = AtomicU32::new(0);
static H_B_WRITES: AtomicU32 = AtomicU32::new(0);
/// (pelo3, test) Where the hidden head is put in the body key's steps 1 and 3: the first bone up the
/// head's parents that is at least [`SINK_BELOW_M`] below the head bone when learnt (u32::MAX:
/// none), its height from the head's then, and the poses it was used in.
static H_SINK: AtomicU32 = AtomicU32::new(u32::MAX);
static H_SINK_DZ: AtomicU32 = AtomicU32::new(0);
static H_SINK_WRITES: AtomicU32 = AtomicU32::new(0);
const SINK_BELOW_M: f32 = 0.18;
/// What is wanted: 0 nothing, 1 turned, 2 turned and hidden; the turn; when it was set.
static H_WANT: AtomicU32 = AtomicU32::new(0);
static H_Q: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static H_AT: AtomicU64 = AtomicU64::new(0);
/// Counts for the log.
static H_WRITES: AtomicU32 = AtomicU32::new(0);
static H_ODD_SCALE: AtomicU32 = AtomicU32::new(0);
static H_MISFIT: AtomicU32 = AtomicU32::new(0);
static H_SCALE_SEEN: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// The character as measured from its pose: eye height above its feet, arm length (f32 bits).
static C_FEET: AtomicU32 = AtomicU32::new(0);
static C_ARM: AtomicU32 = AtomicU32::new(0);
/// A wanted turn older than this is not written (us).
const H_STALE_US: u64 = 300_000;

/// From the home thread or a hook call: what the head should do (`None`: leave it to the game).
pub fn set_head(turn: Option<[f32; 4]>, hide: bool, now_us: u64) {
    match turn {
        Some(q) if q.iter().all(|v| v.is_finite()) => {
            for (w, v) in H_Q.iter().zip(q) {
                w.store(v.to_bits(), Ordering::Relaxed);
            }
            H_AT.store(now_us, Ordering::Relaxed);
            H_WANT.store(if hide { 2 } else { 1 }, Ordering::Release);
        }
        _ => H_WANT.store(0, Ordering::Release),
    }
}

/// When the player's skeleton is found (pose.rs `prepare`): the head and every bone below it.
///
/// # Safety
/// `skel` is the player's live skeleton.
pub unsafe fn learn_head(skel: usize, head: u16) -> String {
    H_SKEL.store(0, Ordering::Release);
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if !plausible(data) {
        return String::from(" | head: no skeleton data");
    }
    let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES).min(2048);
    if !plausible(parents) || u32::from(head) >= primary {
        return String::from(" | head: no parent table");
    }
    let parent = |i: u16| rd::<i16>(parents + 2 * usize::from(i));
    let mut count = 0usize;
    for b in 0..primary as u16 {
        let mut i = i32::from(b);
        for _ in 0..64 {
            if i == i32::from(head) {
                if count < MAX_HEAD_BONES {
                    H_LIST[count].store(b, Ordering::Relaxed);
                }
                count += 1;
                break;
            }
            if i < 0 || i as u32 >= primary {
                break;
            }
            i = i32::from(parent(i as u16));
        }
    }
    if count > MAX_HEAD_BONES {
        return format!(" | head: {count} bones below it, more than {MAX_HEAD_BONES}: left alone");
    }
    let below = count;
    // (pelo1) The bones past the primary ones (the other parts': the hair's among them) that
    // hang from the head through their own parents: the skeleton's table of those bones'
    // parents (an index in the whole skeleton each), as the pose function looks a parent up.
    // Long hair hangs below the head bone and further than the "inside it" bones below: it
    // was never listed, and showed in the camera when squatting with the head down.
    const SKEL_EXTRA_PARENTS: usize = 0x198;
    let all = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(2048);
    let extra: usize = rd(skel + SKEL_EXTRA_PARENTS);
    let mut hung = 0usize;
    // (For the log: where the other ones' chains first meet a primary bone.)
    let mut meets: [(i32, u32); 16] = [(-2, 0); 16];
    // (pelo2) For each of those bones: whether it hangs from the head, else the first primary
    // bone its chain meets.
    let mut on_head = [false; 2048];
    let mut met_by = [-1i16; 2048];
    if all > primary && plausible(extra) && plausible((extra + 2 * (all - primary) as usize) & !7) {
        for b in primary..all {
            let mut i = b as i32;
            let mut met = -1i32;
            let mut is_head = false;
            for _ in 0..64 {
                if i < 0 || i as u32 >= all {
                    break;
                }
                if (i as u32) < primary && met < 0 {
                    met = i;
                }
                if i == i32::from(head) {
                    is_head = true;
                    break;
                }
                i = if (i as u32) < primary {
                    i32::from(parent(i as u16))
                } else {
                    i32::from(rd::<i16>(extra + 2 * (i as u32 - primary) as usize))
                };
            }
            on_head[b as usize] = is_head;
            met_by[b as usize] = met as i16;
            if is_head {
                if count < MAX_HEAD_BONES {
                    H_LIST[count].store(b as u16, Ordering::Relaxed);
                    count += 1;
                    hung += 1;
                }
            } else if let Some(m) = meets.iter_mut().find(|m| m.0 == met || m.1 == 0) {
                *m = (met, m.1 + 1);
            }
        }
    }
    meets.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    let mut others = String::new();
    for (bone, k) in meets.iter().take(6).filter(|m| m.1 > 0) {
        if !others.is_empty() {
            others.push_str(", ");
        }
        if *bone < 0 {
            others.push_str(&format!("none x{k}"));
        } else {
            others.push_str(&format!("{bone} x{k}"));
        }
    }
    // (pelo2) Part by part (the sub-skeletons after the first, their bones one after the other
    // past the primary ones, as pose.rs `sub_ranges` reads them): the hair's locks that fall
    // over the shoulders hang from the spine, not from the head; they showed as a tuft in
    // front of the chest. A part with half or more of its bones on the head goes with the head
    // whole; one with fewer of them only in the test step.
    let subs = (rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS) as usize).min(17);
    let mut parts = String::new();
    let (mut whole, mut some) = (0usize, 0usize);
    {
        let buf: usize = rd(skel + nm::SKEL_BUFFER);
        let size = nm::TRANSFORM_V_SIZE;
        let z_of = |i: u32| rd::<f32>(buf + (all as usize + 1 + i as usize) * size + 24);
        let seen = plausible(buf) && u32::from(head) < all;
        let head_z = if seen { z_of(u32::from(head)) } else { 0.0 };
        let mut at = primary;
        for k in 1..subs {
            let data: usize = rd(skel + nm::SKEL_DATA_ARRAY + 8 * k);
            if !plausible(data) {
                break;
            }
            let bones = u32::from(rd::<u16>(data + nm::SKEL_DATA_NUM_BONES));
            if bones == 0 || at + bones > all {
                break;
            }
            let h = (at..at + bones).filter(|b| on_head[*b as usize]).count() as u32;
            let mut most = (-2i32, 0usize);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for b in at..at + bones {
                if seen {
                    let z = z_of(b) - head_z;
                    if z.is_finite() {
                        lo = lo.min(z);
                        hi = hi.max(z);
                    }
                }
                if on_head[b as usize] {
                    continue;
                }
                let m = met_by[b as usize];
                let c = (at..at + bones)
                    .filter(|x| !on_head[*x as usize] && met_by[*x as usize] == m)
                    .count();
                if c > most.1 {
                    most = (i32::from(m), c);
                }
            }
            parts.push_str(&format!(" {k}: {h} of {bones}"));
            if most.1 > 0 {
                if most.0 < 0 {
                    parts.push_str(&format!(", else none x{}", most.1));
                } else {
                    parts.push_str(&format!(", else {} x{}", most.0, most.1));
                }
            }
            if lo <= hi {
                parts.push_str(&format!(", {lo:.2}..{hi:.2} m"));
            }
            parts.push(';');
            if h > 0 && h < bones {
                let all_of_it = 2 * h >= bones;
                for b in at..at + bones {
                    if on_head[b as usize] {
                        continue;
                    }
                    if all_of_it {
                        if count < MAX_HEAD_BONES {
                            H_LIST[count].store(b as u16, Ordering::Relaxed);
                            count += 1;
                            whole += 1;
                        }
                    } else if some < MAX_HEAD_BONES {
                        H_LIST_B[some].store(b as u16, Ordering::Relaxed);
                        some += 1;
                    }
                }
            }
            at += bones;
        }
    }
    H_COUNT_B.store(some as u32, Ordering::Relaxed);
    H_WHOLE.store(whole as u32, Ordering::Relaxed);
    // 0.9.59 test: the eyes showed while jumping: bones of the face that are not below the head
    // in the parent table (the other parts of the body, after the first bones). Those within
    // the head, as posed now, go with it.
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(2048);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let mut near = 0usize;
    let mut not_its = 0usize;
    let mut sink = u32::MAX;
    let mut sink_dz = 0.0f32;
    if plausible(buf) && u32::from(head) < n {
        let size = nm::TRANSFORM_V_SIZE;
        let at = |i: u32| {
            let o = buf + (n as usize + 1 + i as usize) * size;
            Vec3::new(rd::<f32>(o + 16), rd::<f32>(o + 20), rd::<f32>(o + 24))
        };
        let pivot = at(u32::from(head));
        // (pelo3) The bone of the spine the hidden head can be put at.
        let mut i = i32::from(parent(head));
        for _ in 0..8 {
            if i < 0 || i as u32 >= primary || i as u32 >= n {
                break;
            }
            let t = at(i as u32);
            if t.is_finite() && pivot.is_finite() && t.z <= pivot.z - SINK_BELOW_M {
                sink = i as u32;
                sink_dz = t.z - pivot.z;
                break;
            }
            i = i32::from(parent(i as u16));
        }
        let listed = |b: u16, c: usize| (0..c).any(|i| H_LIST[i].load(Ordering::Relaxed) == b);
        // 0.9.189: never a hand that is at the face now. Its fingers were listed as the head's for
        // as long as this skeleton lived, and went with the head: drawn out of the hand to it.
        // (The primary bones all have their own place in the table above; those of the other
        // parts may hang from the spine, up to the head, but not from an arm.)
        let up_to_head = |m: i16| {
            let mut i = i32::from(parent(head));
            for _ in 0..64 {
                if i < 0 || i as u32 >= primary {
                    return false;
                }
                if i == i32::from(m) {
                    return true;
                }
                i = i32::from(parent(i as u16));
            }
            false
        };
        for b in 0..n as u16 {
            if count >= MAX_HEAD_BONES {
                break;
            }
            let t = at(u32::from(b));
            if !t.is_finite()
                || (t - pivot).length() > NEAR_HEAD_M
                || t.z < pivot.z + NEAR_HEAD_BELOW_M
                || listed(b, count)
            {
                continue;
            }
            if u32::from(b) < primary
                || (met_by[usize::from(b)] >= 0 && !up_to_head(met_by[usize::from(b)]))
            {
                not_its += 1;
                continue;
            }
            H_LIST[count].store(b, Ordering::Relaxed);
            count += 1;
            near += 1;
        }
    }
    let p = parent(head);
    H_SINK.store(sink, Ordering::Relaxed);
    H_SINK_DZ.store(sink_dz.to_bits(), Ordering::Relaxed);
    let sink_s = if sink == u32::MAX {
        String::from("none")
    } else {
        format!("{sink}")
    };
    H_PARENT.store(if p < 0 { u32::MAX } else { p as u32 }, Ordering::Relaxed);
    H_HEAD.store(u32::from(head), Ordering::Relaxed);
    H_COUNT.store(count as u32, Ordering::Relaxed);
    H_SKEL.store(skel, Ordering::Release);
    format!(
        " | head: bone {head} (parent {p}) and {} bones below it, {hung} more of the other parts hang from it (the rest of those first meet the primary bones: {others}), and {near} more inside it ({not_its} there now that are not its own: a hand's or the neck's, left alone), turn with the view; by part (its bones that hang from the head, the others' most usual first primary bone, its heights from the head's):{parts} {whole} more bones of parts mostly on the head go with it, {some} of parts partly on it only in the test step 4; but in the test steps 1, 3 and 4 the hidden head is put at bone {sink_s} ({sink_dz:.2} m from the head's height)",
        below - 1
    )
}

unsafe fn rd_xs(at: usize) -> (Xform, [f32; 3]) {
    let f = |o: usize| rd::<f32>(at + o);
    (
        Xform {
            q: [f(0), f(4), f(8), f(12)],
            t: Vec3::new(f(16), f(20), f(24)),
        },
        [f(32), f(36), f(40)],
    )
}

unsafe fn wr(at: usize, v: f32) {
    core::ptr::write_volatile(at as *mut f32, v);
}

unsafe fn wr_qt(at: usize, q: [f32; 4], t: Option<Vec3>) {
    for (k, v) in q.iter().enumerate() {
        wr(at + 4 * k, *v);
    }
    if let Some(t) = t {
        wr(at + 16, t.x);
        wr(at + 20, t.y);
        wr(at + 24, t.z);
    }
}

/// From the pose detour, after the arms, for the player's skeleton: measures the character and
/// turns (and hides) the head. `buf`: the bone buffer (locals, the root entry, objects), `n` the
/// bones in it; `arm`: the right arm's upper arm, forearm and hand bones.
///
/// # Safety
/// `skel` is the player's skeleton being posed, `buf` its buffer with `n` bones.
pub unsafe fn pose_head(skel: usize, buf: usize, n: u32, arm: Option<[u16; 3]>, now_us: u64) {
    let size = nm::TRANSFORM_V_SIZE;
    let object = |i: u32| buf + (n as usize + 1 + i as usize) * size;
    let local = |i: u32| buf + i as usize * size;
    // The character: its feet (the lowest of its first bones) and its arm.
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES).min(n);
    let mut low = f32::MAX;
    for b in 0..primary {
        let z = rd::<f32>(object(b) + 24);
        if z.is_finite() && z < low {
            low = z;
        }
    }
    // (escala1) Not while this mod poses the body lower than the game's (crouching with the
    // headset): the feet would read lower, the character's eyes higher, and the head scale would
    // grow the deeper the player crouches (a loop that took the camera to the floor).
    if low.is_finite() && low < 0.0 && !crate::body::posed_down() {
        C_FEET.store(low.to_bits(), Ordering::Relaxed);
    }
    if let Some([u, f, h]) = arm.filter(|a| a.iter().all(|b| u32::from(*b) < n)) {
        let p = |b: u16| rd_xs(object(u32::from(b))).0.t;
        let len = (p(f) - p(u)).length() + (p(h) - p(f)).length();
        if len.is_finite() && (0.3..1.2).contains(&len) {
            C_ARM.store(len.to_bits(), Ordering::Relaxed);
        }
    }
    let want = H_WANT.load(Ordering::Acquire);
    if want == 0 || H_SKEL.load(Ordering::Acquire) != skel {
        return;
    }
    if now_us.saturating_sub(H_AT.load(Ordering::Relaxed)) > H_STALE_US {
        return;
    }
    let (head, parent, count) = (
        H_HEAD.load(Ordering::Relaxed),
        H_PARENT.load(Ordering::Relaxed),
        (H_COUNT.load(Ordering::Relaxed) as usize).min(MAX_HEAD_BONES),
    );
    if head >= n || parent >= n {
        return;
    }
    let q: [f32; 4] = core::array::from_fn(|k| f32::from_bits(H_Q[k].load(Ordering::Relaxed)));
    let (po, _) = rd_xs(object(parent));
    let (ho, hs) = rd_xs(object(head));
    let (hl, _) = rd_xs(local(head));
    // The layout as read: the head's object is its parent's followed by its local.
    if ((po.t + rotate(po.q, hl.t)) - ho.t).length() > 0.01 {
        H_MISFIT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    for (w, v) in H_SCALE_SEEN.iter().zip(hs) {
        w.store(v.to_bits(), Ordering::Relaxed);
    }
    // Shrink only where the scale reads as a scale (about 1 on each axis).
    let s = if want == 2 && hs.iter().all(|v| (v - 1.0).abs() < 0.25) {
        HIDDEN_SCALE
    } else {
        if want == 2 {
            H_ODD_SCALE.fetch_add(1, Ordering::Relaxed);
        }
        1.0
    };
    let pivot = ho.t;
    // (pelo3, test) In the body key's steps 1 and 3 the shrunk head is put at a bone of the spine,
    // inside the chest (the hair's strands hang from wherever their roots are).
    let sink = H_SINK.load(Ordering::Relaxed);
    let mut to = pivot;
    if s != 1.0 && sink < n && matches!(crate::body::key_step(), 0 | 2) {
        let (so, _) = rd_xs(object(sink));
        if so.t.is_finite() {
            to = so.t;
            H_SINK_WRITES.fetch_add(1, Ordering::Relaxed);
        }
    }
    let put = |b: u32| {
        if b >= n {
            return;
        }
        let at = object(b);
        let (o, sc) = rd_xs(at);
        wr_qt(
            at,
            qmul(q, o.q),
            Some(to + (head_place(pivot, q, s, o.t) - pivot)),
        );
        if s != 1.0 {
            for (k, v) in sc.iter().enumerate() {
                wr(at + 32 + 4 * k, v * s);
            }
        }
    };
    for i in 0..count {
        put(u32::from(H_LIST[i].load(Ordering::Relaxed)));
    }
    // (pelo2, test) In the body key's step 4 (pelo3; it was 2) the parts only partly on the
    // head go with it too.
    if s != 1.0 && crate::body::key_step() == 4 {
        let more = (H_COUNT_B.load(Ordering::Relaxed) as usize).min(MAX_HEAD_BONES);
        for i in 0..more {
            put(u32::from(H_LIST_B[i].load(Ordering::Relaxed)));
        }
        H_B_WRITES.fetch_add(1, Ordering::Relaxed);
    }
    // The head's local to match (its place on the neck is the same).
    let new_head = qmul(q, ho.q);
    let lq = qmul([-po.q[0], -po.q[1], -po.q[2], po.q[3]], new_head);
    wr_qt(local(head), lq, None);
    if s != 1.0 {
        let (_, ls) = rd_xs(local(head));
        for (k, v) in ls.iter().enumerate() {
            wr(local(head) + 32 + 4 * k, v * s);
        }
    }
    H_WRITES.fetch_add(1, Ordering::Relaxed);
}

/// The character as measured: eye height above its feet for an eye point `eyes_z` (the ped's
/// axes), and its arm length (0: not known yet).
pub fn character(eyes_z: f32) -> (f32, f32) {
    let feet = f32::from_bits(C_FEET.load(Ordering::Relaxed));
    let arm = f32::from_bits(C_ARM.load(Ordering::Relaxed));
    let eyes = if feet < 0.0 && feet.is_finite() {
        eyes_z - feet
    } else {
        0.0
    };
    (eyes, arm)
}

pub fn head_note() -> String {
    let sc: [f32; 3] =
        core::array::from_fn(|k| f32::from_bits(H_SCALE_SEEN[k].load(Ordering::Relaxed)));
    format!(
        "head turned with the view {} times (hidden: {}), misfits {}, scale not as thought {} (last read {:.2?}); hair: {} bones of parts mostly on the head hidden with it, {} of parts partly on it hidden in {} poses of the test step 4, the hidden head put inside the chest (bone {}) in {} poses",
        H_WRITES.load(Ordering::Relaxed),
        if H_WANT.load(Ordering::Relaxed) == 2 { "yes" } else { "no" },
        H_MISFIT.load(Ordering::Relaxed),
        H_ODD_SCALE.load(Ordering::Relaxed),
        sc,
        H_WHOLE.load(Ordering::Relaxed),
        H_COUNT_B.load(Ordering::Relaxed),
        H_B_WRITES.load(Ordering::Relaxed),
        H_SINK.load(Ordering::Relaxed) as i32,
        H_SINK_WRITES.load(Ordering::Relaxed)
    )
}

// --- The viewport check ---------------------------------------------------------------------------

/// Whether the viewport's frame is the camera's, counted over calls: only then is the headset's
/// movement put on it. The frame's place is not in world numbers: the game draws round a nearby
/// origin (viewport1 test: frame (-1.21, -25.99, 3.57) for the camera at (-2337.21, -5529.99,
/// 3.57)), so the height must match and the origin (the camera less the frame) must hold still.
#[derive(Clone, Copy, Debug, Default)]
pub struct Verify {
    pub good: u32,
    pub bad: u32,
    pub origin: Option<Vec3>,
}

impl Verify {
    pub const NEW: Verify = Verify {
        good: 0,
        bad: 0,
        origin: None,
    };

    /// `moved`: what this module put on the frame. The game tells its camera's place now with it
    /// and now without (1-1-2027): crouched further than `VERIFY_M`, every look with it counted
    /// against, and after some seconds the view stood up by itself.
    pub fn sample(&mut self, frame: Option<[f32; 3]>, camera: Vec3, moved: Option<[f32; 3]>) {
        let Some(f) = frame else { return };
        let bare = camera - Vec3::new(f[0], f[1], f[2]);
        let o = match moved.map(|m| bare - Vec3::new(m[0], m[1], m[2])) {
            Some(with) if with.z.abs() < bare.z.abs() => with,
            _ => bare,
        };
        if !o.is_finite() {
            self.bad = self.bad.saturating_add(1);
            return;
        }
        // Long ago counts less: a bad while does not stay for the whole game.
        if self.good.saturating_add(self.bad) >= VERIFY_KEEP {
            self.good /= 2;
            self.bad /= 2;
        }
        let same = self
            .origin
            .is_some_and(|p| (o.x - p.x).abs() < VERIFY_M && (o.y - p.y).abs() < VERIFY_M);
        if o.z.abs() < VERIFY_M && same {
            self.good = self.good.saturating_add(1);
        } else {
            self.bad = self.bad.saturating_add(1);
        }
        self.origin = Some(o);
    }

    pub fn ok(&self) -> bool {
        self.good >= VERIFY_N && self.good >= self.bad * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that learn a head use the same statics: one at a time.
    static HEAD_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_t_pose_gives_a_body() {
        // 1.75 m person: fingertip span ~1.75, grips 0.22 inside that.
        let c = calibrate([0.0, 0.0, 0.0], [-0.765, -0.15, 0.0], [0.765, -0.15, 0.0]).unwrap();
        assert!((c.height - 1.75).abs() < 0.01);
        assert!((c.eyes - 1.638).abs() < 0.01);
        // 0.765 - 0.16625 - 0.08 = 0.52
        assert!((c.arm - 0.519).abs() < 0.01, "{}", c.arm);
        assert_eq!(c.stand, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn arms_down_or_together_are_refused() {
        assert!(calibrate([0.0; 3], [-0.2, -0.6, 0.0], [0.2, -0.6, 0.0]).is_err());
        assert!(calibrate([0.0; 3], [-0.7, -0.9, 0.0], [0.7, -0.9, 0.0]).is_err());
        assert!(calibrate([0.0; 3], [f32::NAN, 0.0, 0.0], [0.7, -0.1, 0.0]).is_err());
    }

    #[test]
    fn a_headset_that_stays_higher_raises_the_standing_height() {
        let (mut since, mut least) = (0u64, 0.0f32);
        // A jump: 0.5 s above, then back.
        for k in 0..50u64 {
            assert_eq!(
                stand_rise(&mut since, &mut least, 0.20, 1_000_000 + k * 10_000),
                None
            );
        }
        assert_eq!(stand_rise(&mut since, &mut least, 0.0, 1_500_000), None);
        assert_eq!(since, 0);
        // Standing 0.25 m above (a little less for a moment): after 0.8 s it rises by the least.
        let mut rose = None;
        for k in 0..=80u64 {
            let up = if k == 40 { 0.22 } else { 0.25 };
            rose = stand_rise(&mut since, &mut least, up, 2_000_000 + k * 10_000);
            assert!(rose.is_none() || k == 80);
        }
        assert!((rose.unwrap() - 0.22).abs() < 1e-6);
        // Within the 2 cm, a crouch, or no number: nothing, and the wait starts again.
        for up in [0.02, -0.4, f32::NAN] {
            assert_eq!(stand_rise(&mut since, &mut least, 0.3, 5_000_000), None);
            assert_eq!(stand_rise(&mut since, &mut least, up, 5_100_000), None);
            assert_eq!(since, 0);
        }
    }

    #[test]
    fn a_standing_height_too_high_comes_down_and_a_crouch_does_not_move_it() {
        // `y` over `s` seconds at 40 calls a second; the standing height at the end.
        fn run(k: &mut Settle, now: &mut u64, stand: &mut f32, s: f32, y: impl Fn(f32) -> f32) {
            for i in 0..(s * 40.0) as u32 {
                *now += 25_000;
                *stand -= k.step(y(i as f32 / 40.0), *stand, *now);
            }
        }
        let (mut k, mut now, mut stand) = (Settle::NONE, 1_000_000, 1.6f32);
        // Crouching for real for 8 s, and up again: nothing.
        run(&mut k, &mut now, &mut stand, 8.0, |_| 1.1);
        run(&mut k, &mut now, &mut stand, 2.0, |_| 1.6);
        assert_eq!(stand, 1.6);
        // Moving up and down below it: nothing.
        run(&mut k, &mut now, &mut stand, 20.0, |t| {
            1.4 + 0.08 * libm::sinf(t * 2.0)
        });
        assert_eq!(stand, 1.6);
        run(&mut k, &mut now, &mut stand, 0.1, |_| 1.6);
        // A little below for a while: it comes down to there, slowly.
        run(&mut k, &mut now, &mut stand, 4.5, |_| 1.49);
        assert!(stand < 1.6 && stand > 1.54);
        run(&mut k, &mut now, &mut stand, 3.0, |_| 1.49);
        assert!((stand - 1.49).abs() < 0.003);
        // Down on the legs, a hand on the floor, for a minute: nothing.
        run(&mut k, &mut now, &mut stand, 60.0, |_| 0.8);
        assert!((stand - 1.49).abs() < 0.003);
        // Sitting down: half a metre, after the longer wait.
        run(&mut k, &mut now, &mut stand, 9.0, |_| 1.0);
        assert!((stand - 1.49).abs() < 0.003);
        run(&mut k, &mut now, &mut stand, 9.0, |_| 1.0);
        assert!((stand - 1.0).abs() < 0.003);
        assert_eq!(k.step(f32::NAN, stand, now), 0.0);
    }

    #[test]
    fn scales_follow_the_two_bodies() {
        let c = Calib {
            height: 1.9,
            eyes: 1.8,
            arm: 0.6,
            stand: [0.0; 3],
        };
        let (h, a) = scales(Some(&c), 1.62, 0.54);
        assert!((h - 0.9).abs() < 1e-4 && (a - 0.9).abs() < 1e-4);
        assert_eq!(scales(None, 1.6, 0.5), (1.0, 1.0));
        assert_eq!(scales(Some(&c), 0.0, 0.0), (1.0, 1.0));
    }

    #[test]
    fn leaning_is_kept_within_reach() {
        let v = clamp_lean(Vec3::new(0.9, 0.0, -2.0));
        assert!(near(v, Vec3::new(MAX_LEAN_M, 0.0, -MAX_DOWN_M)));
        let w = clamp_lean(Vec3::new(0.1, -0.1, 0.05));
        assert!(near(w, Vec3::new(0.1, -0.1, 0.05)));
        assert!(near(
            clamp_lean(Vec3::new(f32::NAN, 0.0, 0.0)),
            Vec3::new(0.0, 0.0, 0.0)
        ));
    }

    #[test]
    fn an_eye_point_taken_low_comes_back_up_to_the_standing_head() {
        let mut e = EyePoint::default();
        // Taken from a body bent forward: 0.12 m low and 0.14 m ahead.
        let bent = Vec3::new(0.0, 0.14, 0.42);
        assert!(near(e.step(Some(bent), 0.0, 1).unwrap(), bent));
        let stand = Vec3::new(0.0, 0.02, 0.54);
        let mut t = 1u64;
        for _ in 0..120 {
            t += 16_000;
            e.step(Some(stand), 0.016, t);
        }
        assert_eq!(e.relevels, 1);
        assert!((e.anchor.unwrap().z - stand.z).abs() < 0.02);
        // Down by the same 0.12 m (a lean of the game's own, not a stance): kept.
        for _ in 0..120 {
            t += 16_000;
            e.step(Some(bent), 0.016, t);
        }
        assert_eq!(e.relevels, 1);
    }

    #[test]
    fn the_eye_point_goes_with_the_body_when_the_game_changes_the_stance() {
        // Told by the body module, or not (then the head being far starts it).
        for told in [true, false] {
            let mut e = EyePoint::default();
            let stand = Vec3::new(0.0, 0.05, 0.55);
            let mut t = 1u64;
            e.step(Some(stand), 0.0, t);
            if told {
                e.chase(t);
            }
            // The head goes down 0.57 m in 0.4 s and stays: the eyes never jump, and are there
            // within a second.
            let (mut jump, mut was) = (0.0f32, stand);
            for i in 0..60u32 {
                t += 16_000;
                let h = stand - Vec3::new(0.0, 0.0, 0.57 * (i as f32 / 25.0).min(1.0));
                let a = e.follow(Some(h), 0.016, t).unwrap();
                jump = jump.max((a - was).length());
                was = a;
            }
            assert!(jump < 0.09, "{jump}");
            assert!((was.z + 0.02).abs() < 0.03, "{told} {}", was.z);
            for _ in 0..200 {
                t += 16_000;
                was = e
                    .follow(Some(Vec3::new(0.0, 0.05, -0.02)), 0.016, t)
                    .unwrap();
            }
            assert!((was.z + 0.02).abs() < 0.031);
            assert_eq!(e.relevels, 1);
        }
    }

    #[test]
    fn a_head_that_dips_for_a_moment_does_not_take_the_eyes_with_it() {
        let mut e = EyePoint::default();
        let stand = Vec3::new(0.0, 0.05, 0.55);
        let mut t = 1u64;
        e.step(Some(stand), 0.0, t);
        for i in 0..200u32 {
            t += 16_000;
            let dip = if i % 50 < 10 { 0.4 } else { 0.0 };
            let a = e
                .follow(Some(stand - Vec3::new(0.0, 0.0, dip)), 0.016, t)
                .unwrap();
            assert!(near(a, stand));
        }
    }

    #[test]
    fn in_a_chair_the_height_calibrated_on_foot_does_not_hold() {
        assert_eq!(stand_height(Some(1.5), 1.05, false), 1.5);
        assert_eq!(stand_height(Some(1.5), 1.05, true), 1.05);
        assert_eq!(stand_height(None, 1.05, false), 1.05);
    }

    #[test]
    fn breathing_does_not_move_the_eye_point_but_crouching_does() {
        let mut e = EyePoint::default();
        let stand = Vec3::new(0.0, 0.05, 0.62);
        assert!(near(e.step(Some(stand), 0.0, 1).unwrap(), stand));
        // Breathing and idle: 3 cm up and down for 5 s.
        let mut t = 1u64;
        for i in 0..300 {
            t += 16_000;
            let bob = 0.03 * libm::sinf(i as f32 * 0.2);
            let a = e
                .step(Some(stand + Vec3::new(0.01, 0.0, bob)), 0.016, t)
                .unwrap();
            assert!(near(a, stand));
        }
        // Crouch: the head goes 0.45 m down and stays.
        let crouch = stand + Vec3::new(0.0, 0.1, -0.45);
        let mut moved_at = None;
        for _ in 0..120 {
            t += 16_000;
            let a = e.step(Some(crouch), 0.016, t).unwrap();
            if moved_at.is_none() && !near(a, stand) {
                moved_at = Some(t);
            }
        }
        assert!(moved_at.is_some());
        assert_eq!(e.relevels, 1);
        assert!((e.anchor.unwrap().z - crouch.z).abs() < 0.15);
        // A jump: up 0.4 m and down again within 0.8 s: no change.
        let before = e.relevels;
        let base = e.anchor.unwrap();
        for i in 0..50 {
            t += 16_000;
            let up = 0.4 * libm::sinf(core::f32::consts::PI * (i as f32 / 50.0));
            e.step(Some(crouch + Vec3::new(0.0, 0.0, up)), 0.016, t);
        }
        for _ in 0..60 {
            t += 16_000;
            e.step(Some(crouch), 0.016, t);
        }
        assert_eq!(e.relevels, before);
        assert!(near(e.anchor.unwrap(), base));
        // A head that cannot be read keeps the anchor.
        assert!(e.step(None, 0.016, t + 16_000).is_some());
    }

    #[test]
    fn the_head_turns_to_the_view() {
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        // A quarter turn to the left: ahead becomes -x.
        let q = view_turn(core::f32::consts::FRAC_PI_2 * 0.9, 0.0);
        let f = rotate(q, ahead);
        assert!(f.x < -0.9 && f.z.abs() < 1e-4, "{f:?}");
        // Looking up.
        let f = rotate(view_turn(0.0, 0.5), ahead);
        assert!(f.z > 0.47 && f.x.abs() < 1e-4);
        // Clamped behind the shoulder.
        let f = rotate(view_turn(3.0, 0.0), ahead);
        assert!(f.y > -0.2, "{f:?}");
    }

    /// (pelo1) The bones of the other parts that hang from the head are listed with it, however
    /// far below it they are; those that hang from another bone are not.
    #[test]
    fn the_hair_below_the_head_is_listed_with_it() {
        let _one = HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        #[repr(align(16))]
        struct Mem<const N: usize>([u8; N]);
        const PRIMARY: usize = 6;
        const ALL: usize = 11;
        let size = nm::TRANSFORM_V_SIZE;
        let mut skel = Box::new(Mem([0u8; 0x200]));
        let mut data = Box::new(Mem([0u8; 0x80]));
        let mut buf = Box::new(Mem([0u8; (2 * ALL + 1) * 0x30]));
        // root, spine, neck, head, jaw, arm; then hair (three in a row from the head), a
        // sleeve's bone on the arm, and one that hangs from nothing.
        let mut parents = Box::new(Mem([0u8; 16]));
        for (i, p) in [-1i16, 0, 1, 2, 3, 1].iter().enumerate() {
            parents.0[2 * i..2 * i + 2].copy_from_slice(&p.to_le_bytes());
        }
        let mut extra = Box::new(Mem([0u8; 16]));
        for (i, p) in [3i16, 6, 7, 5, -1].iter().enumerate() {
            extra.0[2 * i..2 * i + 2].copy_from_slice(&p.to_le_bytes());
        }
        let z = [0.0f32, 0.3, 0.5, 0.6, 0.62, 0.4, 0.55, 0.35, 0.15, 0.4, 0.0];
        unsafe {
            let s = skel.0.as_mut_ptr() as usize;
            let d = data.0.as_mut_ptr() as usize;
            let b = buf.0.as_mut_ptr() as usize;
            ((s + nm::SKEL_BUFFER) as *mut usize).write_unaligned(b);
            ((s + nm::SKEL_DATA_ARRAY) as *mut usize).write_unaligned(d);
            ((s + 0x198) as *mut usize).write_unaligned(extra.0.as_ptr() as usize);
            ((s + nm::SKEL_PRIMARY_BONES) as *mut u32).write_unaligned(PRIMARY as u32);
            ((s + nm::SKEL_TOTAL_BONES) as *mut u32).write_unaligned(ALL as u32);
            ((s + nm::SKEL_ACTIVE_BONES) as *mut u32).write_unaligned(ALL as u32);
            ((d + nm::SKEL_DATA_PARENTS) as *mut usize)
                .write_unaligned(parents.0.as_ptr() as usize);
            for (i, z) in z.iter().enumerate() {
                let o = b + (ALL + 1 + i) * size;
                // (The hair hangs 0.3 m in front, far from the head bone.)
                let y = if (6..9).contains(&i) { 0.3f32 } else { 0.0 };
                ((o + 20) as *mut f32).write_unaligned(y);
                ((o + 24) as *mut f32).write_unaligned(*z);
            }
            let said = learn_head(s, 3);
            let count = H_COUNT.load(Ordering::Relaxed) as usize;
            let mut list: Vec<u16> = (0..count)
                .map(|i| H_LIST[i].load(Ordering::Relaxed))
                .collect();
            list.sort_unstable();
            assert_eq!(list, [3, 4, 6, 7, 8], "{said}");
            assert!(
                said.contains("and 1 bones below it, 3 more of the other parts hang from it"),
                "{said}"
            );
            assert!(
                said.contains("first meet the primary bones: 5 x1, none x1)"),
                "{said}"
            );
            assert!(said.contains("and 0 more inside it"), "{said}");
            H_SKEL.store(0, Ordering::Release);
        }
    }

    /// (pelo2) A part with most of its bones on the head is hidden whole; one with fewer of
    /// them only in the body key's test step 2.
    #[test]
    fn a_part_mostly_on_the_head_is_hidden_whole() {
        let _one = HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        #[repr(align(16))]
        struct Mem<const N: usize>([u8; N]);
        const PRIMARY: usize = 6;
        const ALL: usize = 13;
        let size = nm::TRANSFORM_V_SIZE;
        let mut skel = Box::new(Mem([0u8; 0x200]));
        let mut data = Box::new(Mem([0u8; 0x80]));
        let mut d1 = Box::new(Mem([0u8; 0x80]));
        let mut d2 = Box::new(Mem([0u8; 0x80]));
        let mut buf = Box::new(Mem([0u8; (2 * ALL + 1) * 0x30]));
        // root, spine, neck, head, jaw, arm; part 1 (the hair, 4 bones): three in a row from
        // the head and a lock that hangs from the spine; part 2 (a hood, 3 bones): one on the
        // head, two on the spine.
        let mut parents = Box::new(Mem([0u8; 16]));
        for (i, p) in [-1i16, 0, 1, 2, 3, 1].iter().enumerate() {
            parents.0[2 * i..2 * i + 2].copy_from_slice(&p.to_le_bytes());
        }
        let mut extra = Box::new(Mem([0u8; 16]));
        for (i, p) in [3i16, 6, 7, 1, 3, 1, 11].iter().enumerate() {
            extra.0[2 * i..2 * i + 2].copy_from_slice(&p.to_le_bytes());
        }
        let z = [
            0.0f32, 0.3, 0.5, 0.6, 0.62, 0.4, 0.55, 0.35, 0.15, 0.3, 0.65, 0.5, 0.45,
        ];
        unsafe {
            let s = skel.0.as_mut_ptr() as usize;
            let d = data.0.as_mut_ptr() as usize;
            let b = buf.0.as_mut_ptr() as usize;
            ((s + nm::SKEL_BUFFER) as *mut usize).write_unaligned(b);
            ((s + nm::SKEL_DATA_ARRAY) as *mut usize).write_unaligned(d);
            ((s + nm::SKEL_DATA_ARRAY + 8) as *mut usize)
                .write_unaligned(d1.0.as_mut_ptr() as usize);
            ((s + nm::SKEL_DATA_ARRAY + 16) as *mut usize)
                .write_unaligned(d2.0.as_mut_ptr() as usize);
            ((d1.0.as_mut_ptr() as usize + nm::SKEL_DATA_NUM_BONES) as *mut u16).write_unaligned(4);
            ((d2.0.as_mut_ptr() as usize + nm::SKEL_DATA_NUM_BONES) as *mut u16).write_unaligned(3);
            ((s + nm::SKEL_NUM_SUB_SKELS) as *mut u32).write_unaligned(3);
            ((s + 0x198) as *mut usize).write_unaligned(extra.0.as_ptr() as usize);
            ((s + nm::SKEL_PRIMARY_BONES) as *mut u32).write_unaligned(PRIMARY as u32);
            ((s + nm::SKEL_TOTAL_BONES) as *mut u32).write_unaligned(ALL as u32);
            ((s + nm::SKEL_ACTIVE_BONES) as *mut u32).write_unaligned(ALL as u32);
            ((d + nm::SKEL_DATA_PARENTS) as *mut usize)
                .write_unaligned(parents.0.as_ptr() as usize);
            for (i, z) in z.iter().enumerate() {
                for o in [b + i * size, b + (ALL + 1 + i) * size] {
                    ((o + 12) as *mut f32).write_unaligned(1.0);
                    for k in 0..3 {
                        ((o + 32 + 4 * k) as *mut f32).write_unaligned(1.0);
                    }
                }
                let o = b + (ALL + 1 + i) * size;
                // (Everything past the primary bones 0.3 m in front, far from the head bone.)
                let y = if i >= PRIMARY { 0.3f32 } else { 0.0 };
                ((o + 20) as *mut f32).write_unaligned(y);
                ((o + 24) as *mut f32).write_unaligned(*z);
            }
            // The head's local: its place on the neck.
            ((b + 3 * size + 24) as *mut f32).write_unaligned(z[3] - z[2]);
            let said = learn_head(s, 3);
            let count = H_COUNT.load(Ordering::Relaxed) as usize;
            let mut list: Vec<u16> = (0..count)
                .map(|i| H_LIST[i].load(Ordering::Relaxed))
                .collect();
            list.sort_unstable();
            assert_eq!(list, [3, 4, 6, 7, 8, 9, 10], "{said}");
            let more: Vec<u16> = (0..H_COUNT_B.load(Ordering::Relaxed) as usize)
                .map(|i| H_LIST_B[i].load(Ordering::Relaxed))
                .collect();
            assert_eq!(more, [11, 12], "{said}");
            assert!(
                said.contains(" 1: 3 of 4, else 1 x1, -0.45..-0.05 m;"),
                "{said}"
            );
            assert!(
                said.contains(" 2: 1 of 3, else 1 x2, -0.15..0.05 m;"),
                "{said}"
            );
            assert!(
                said.contains(
                    "1 more bones of parts mostly on the head go with it, 2 of parts partly on it"
                ),
                "{said}"
            );
            // Posed: the hair's lock on the spine is at the head with the rest; the hood's
            // bones on the spine stay, but in the test step.
            let place = |i: usize| {
                let o = b + (ALL + 1 + i) * size;
                Vec3::new(
                    ((o + 16) as *const f32).read_unaligned(),
                    ((o + 20) as *const f32).read_unaligned(),
                    ((o + 24) as *const f32).read_unaligned(),
                )
            };
            let head = place(3);
            set_head(Some([0.0, 0.0, 0.0, 1.0]), true, 1_000);
            // (pelo4) The test step 1: the hidden head stays at the head bone.
            crate::body::set_key_step(1);
            pose_head(s, b, ALL as u32, None, 1_000);
            crate::body::set_key_step(0);
            assert_eq!(H_MISFIT.load(Ordering::Relaxed), 0);
            for i in [4usize, 6, 7, 8, 9, 10] {
                assert!((place(i) - head).length() < 0.01, "{i}: {:?}", place(i));
            }
            for i in [11usize, 12] {
                assert!((place(i) - head).length() > 0.25, "{i}: {:?}", place(i));
            }
            // (The game makes the buffer anew every pose.)
            for (i, z) in z.iter().enumerate() {
                let o = b + (ALL + 1 + i) * size;
                for k in 0..3 {
                    ((o + 32 + 4 * k) as *mut f32).write_unaligned(1.0);
                }
                let y = if i >= PRIMARY { 0.3f32 } else { 0.0 };
                ((o + 16) as *mut f32).write_unaligned(0.0);
                ((o + 20) as *mut f32).write_unaligned(y);
                ((o + 24) as *mut f32).write_unaligned(*z);
            }
            crate::body::set_key_step(4);
            pose_head(s, b, ALL as u32, None, 1_000);
            crate::body::set_key_step(0);
            for i in [11usize, 12] {
                assert!((place(i) - head).length() < 0.01, "{i}: {:?}", place(i));
            }
            assert!(head_note().contains("hair: 1 bones of parts mostly on the head hidden with it, 2 of parts partly on it hidden in 1 poses"), "{}", head_note());
            // (pelo4) Without a test step the hidden head and the hair are at the spine bone
            // well below the head (the neck is too near it).
            assert!(
                said.contains("the hidden head is put at bone 1 (-0.30 m"),
                "{said}"
            );
            for (i, z) in z.iter().enumerate() {
                let o = b + (ALL + 1 + i) * size;
                for k in 0..3 {
                    ((o + 32 + 4 * k) as *mut f32).write_unaligned(1.0);
                }
                let y = if i >= PRIMARY { 0.3f32 } else { 0.0 };
                ((o + 16) as *mut f32).write_unaligned(0.0);
                ((o + 20) as *mut f32).write_unaligned(y);
                ((o + 24) as *mut f32).write_unaligned(*z);
            }
            let spine = place(1);
            pose_head(s, b, ALL as u32, None, 1_000);
            for i in [3usize, 4, 6, 7, 8, 9, 10] {
                assert!((place(i) - spine).length() < 0.01, "{i}: {:?}", place(i));
            }
            assert!((place(1) - spine).length() < 1e-6 && (place(2).z - 0.5).abs() < 1e-6);
            for i in [11usize, 12] {
                assert!((place(i) - spine).length() > 0.1, "{i}: {:?}", place(i));
            }
            assert!(
                head_note().contains("put inside the chest (bone 1) in 1 poses"),
                "{}",
                head_note()
            );
            set_head(None, false, 1_000);
            // 0.9.189: a hand at the face while the skeleton is learnt, and what a sleeve hangs
            // from it, are not the head's; the hair's lock on the spine there is.
            crate::body::set_key_step(0);
            let put = |i: usize, z: f32| {
                let o = b + (ALL + 1 + i) * size;
                ((o + 20) as *mut f32).write_unaligned(0.0);
                ((o + 24) as *mut f32).write_unaligned(z);
            };
            let now = place(3);
            for i in [5usize, 11, 12] {
                put(i, now.z + 0.05);
            }
            extra.0[12..14].copy_from_slice(&5i16.to_le_bytes());
            let said = learn_head(s, 3);
            let list: Vec<u16> = (0..H_COUNT.load(Ordering::Relaxed) as usize)
                .map(|i| H_LIST[i].load(Ordering::Relaxed))
                .collect();
            assert!(!list.contains(&5) && !list.contains(&12), "{list:?} {said}");
            assert!(list.contains(&11), "{list:?} {said}");
            H_SKEL.store(0, Ordering::Release);
        }
    }

    #[test]
    fn the_hidden_head_shrinks_round_the_neck() {
        let pivot = Vec3::new(0.0, 0.0, 0.6);
        let top = Vec3::new(0.0, 0.0, 0.8);
        let p = head_place(pivot, [0.0, 0.0, 0.0, 1.0], HIDDEN_SCALE, top);
        assert!(near(p, Vec3::new(0.0, 0.0, 0.602)));
        let p = head_place(pivot, view_turn(0.0, 0.0), 1.0, top);
        assert!(near(p, top));
    }

    #[test]
    fn an_eye_point_taken_off_the_head_goes_to_it_when_still() {
        let mut e = EyePoint::NEW;
        e.step(Some(Vec3::new(0.0, -0.23, 0.60)), 0.03, 1);
        let head = Vec3::new(0.0, 0.05, 0.55);
        let mut now = 1u64;
        for _ in 0..200 {
            now += 30_000;
            e.follow(Some(head), 0.03, now);
        }
        assert!((e.anchor.unwrap() - head).length() < 0.04, "{:?}", e.anchor);
        // Swaying a few centimetres it stays where it is.
        let kept = e.anchor;
        for k in 0..200 {
            now += 30_000;
            let x = if k / 20 % 2 == 0 { 0.04 } else { -0.04 };
            e.follow(Some(head + Vec3::new(x, 0.0, 0.0)), 0.03, now);
        }
        assert_eq!(e.anchor, kept);
    }

    #[test]
    fn a_seat_s_eye_point_goes_on_after_a_menu() {
        assert!(EyePoint::NEW.kept().is_none());
        let sat = Vec3::new(0.0, 0.10, 0.60);
        let mut e = EyePoint::NEW;
        e.step(Some(sat), 0.02, 1_000_000);
        // The driver's head is 8 cm ahead (turning the wheel) when the menu closes.
        let mut e = e.kept().unwrap();
        let ahead = Vec3::new(0.0, 0.18, 0.60);
        assert_eq!(e.step(Some(ahead), 0.02, 90_000_000), Some(sat));
        assert_eq!(e.step(Some(ahead), 0.02, 90_020_000), Some(sat));
    }

    #[test]
    fn swimming_the_eye_point_goes_after_the_head() {
        let mut e = EyePoint::NEW;
        let up = Vec3::new(0.0, 0.0, 0.5);
        e.step(Some(up), 0.0, 1);
        // A stroke's sway: the eye point stays.
        e.swim(Some(up + Vec3::new(0.0, 0.1, 0.0)), 0.03);
        assert!((e.anchor.unwrap() - up).length() < 1e-6);
        // The body lies down: half a second later the eye point is with the head.
        let flat = Vec3::new(0.0, 0.75, 0.05);
        for _ in 0..15 {
            e.swim(Some(flat), 0.033);
        }
        assert!((e.anchor.unwrap() - flat).length() < SWIM_SLACK_M + 0.03);
        e.swim(Some(Vec3::new(f32::NAN, 0.0, 0.0)), 0.03);
        assert!(e.anchor.unwrap().is_finite());
    }

    #[test]
    fn a_lying_body_keeps_the_eyes_above_the_ground() {
        let off = Vec3::new(0.0, 0.2, 0.65);
        // Upright, or a little tilted: as it was.
        assert_eq!(above_ground(off, Vec3::new(0.0, 0.0, 1.0)), off);
        assert_eq!(above_ground(off, Vec3::new(0.6, 0.0, 0.8)), off);
        // On its side, on its back and head down: the eyes at the least height.
        for z in [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
        ] {
            let o = above_ground(off, z);
            assert!((o.dot(z) - LYING_EYES_M).abs() < 1e-5);
        }
        assert_eq!(above_ground(off, Vec3::new(f32::NAN, 0.0, 0.0)), off);
    }

    #[test]
    fn the_viewport_is_trusted_after_enough_matches() {
        let mut v = Verify::NEW;
        // The camera walks; the frame is drawn round a far origin that holds still.
        for i in 0..31 {
            let cam = Vec3::new(-2337.0 + 0.05 * i as f32, -5530.0, 3.57);
            v.sample(Some([cam.x + 2336.0, cam.y + 5504.0, 3.57]), cam, None);
        }
        assert!(v.ok(), "{v:?}");
        // Crouched 0.7 m for a minute, told with the movement and without by turns.
        let down = [0.1, 0.0, -0.7];
        for i in 0..2700 {
            let cam = Vec3::new(-2335.5, -5530.0, 3.57);
            let d = if i % 2 == 0 {
                Vec3::new(0.1, 0.0, -0.7)
            } else {
                Vec3::new(0.0, 0.0, 0.0)
            };
            v.sample(
                Some([cam.x + 2336.0, cam.y + 5504.0, 3.57]),
                cam + d,
                Some(down),
            );
            assert!(v.ok(), "{v:?}");
        }
        assert_eq!(v.bad, 1);
        // A frame at another height, or an origin that jumps every time: not the camera's.
        let mut w = Verify::NEW;
        for i in 0..40 {
            let cam = Vec3::new(10.0, 20.0, 30.0);
            w.sample(Some([i as f32, 0.0, 30.0]), cam, None);
        }
        assert!(!w.ok());
        let mut z = Verify::NEW;
        for _ in 0..40 {
            z.sample(Some([0.0, 0.0, 31.0]), Vec3::new(0.0, 0.0, 30.0), None);
        }
        assert!(!z.ok());
        z.sample(None, Vec3::new(0.0, 0.0, 30.0), None);
        assert_eq!(z.bad, 40);
    }
}
