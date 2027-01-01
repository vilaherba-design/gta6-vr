//! VR inside a vehicle (0.9.88, "coche2"): the cockpit as a native VR game does it.
//!
//! - **The view is the vehicle's** (`veh_cockpit`): seated, the view's heading is the vehicle's
//!   heading plus the headset, not the game's chase camera (that one lags behind the turns, swings
//!   back behind the car on its own and follows the right stick). With `veh_tilt` (0 to 1) the
//!   vehicle's pitch and roll go on the view too: 1 = the cabin holds still round the player, as
//!   in a car; 0 = the horizon stays level.
//! - **A fixed seat eye point**: the camera no longer rides the driver's animated head (braking,
//!   turning and bumps throw it about); it sits where the eyes were once seated, like on foot
//!   (lead.rs), and only the headset moves it.
//! - **The headset's position in the cabin** (`veh_lean`): leaning towards the window or the
//!   windscreen moves the picture (on the game's viewport, never by attaching anew), measured
//!   from where the headset was once seated (or recentred) and kept inside the cabin.
//! - **Getting in and out** (`veh_follow`): for a moment after the ped gets in or out (and while
//!   the game says a seat change is pending), the picture follows the head bone smoothly, every
//!   frame, on the viewport: no more jump from the seat to the pavement.
//!
//! This file holds the arithmetic (tested); lib.rs wires it into the hook calls.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU64, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game as g;
use viper_rt::link::game_addr;
use viper_rt::math::{basis, heading_of, rotation_of, Rotation, Vec3};

/// The headset may move the picture this far in the cabin (vehicle axes, m): to each side,
/// back, ahead, down, up.
pub const CABIN_SIDE_M: f32 = 0.30;
pub const CABIN_BACK_M: f32 = 0.20;
pub const CABIN_AHEAD_M: f32 = 0.35;
pub const CABIN_DOWN_M: f32 = 0.35;
pub const CABIN_UP_M: f32 = 0.12;
/// After getting in or out, the picture follows the head bone this long (us).
pub const FOLLOW_US: u64 = 2_500_000;
/// ... smoothed this much (s): enough to take out a jolt, not to lag the move.
pub const FOLLOW_TAU_S: f32 = 0.06;
/// Seated this long (us) with no seat change pending before the headset's place is taken as
/// the seat's zero.
pub const SEAT_SETTLE_US: u64 = 600_000;
/// A camera moving this far (m) between two frames counts as a jump (for the log).
pub const JUMP_M: f32 = 0.25;

/// When the cockpit view goes on or off the view's heading jumps (often by more than 100
/// degrees): the host fades to black for this long (us), and the old view is held for the first
/// part of it, while the picture darkens (`veh_fade`, host 0.5.5).
pub const FADE_US: u64 = 320_000;
pub const HOLD_US: u64 = 120_000;
static FADE_UNTIL: AtomicU64 = AtomicU64::new(0);

/// A fade to black starts now.
pub fn start_fade(now_us: u64) {
    FADE_UNTIL.store(now_us + FADE_US, Ordering::Relaxed);
}

/// The host is to keep the picture dark now.
pub fn fading(now_us: u64) -> bool {
    now_us < FADE_UNTIL.load(Ordering::Relaxed)
}

/// (0.9.192, host 0.5.63 `wheel_two_hands`) VRG1 flag: the player drives a car and the left
/// controller is where the steering wheel is: its grip closed there takes the wheel, not the gun.
pub const GAME_AT_WHEEL: u32 = 1 << 30;
/// Where that is, from the seat's eye point (vehicle axes, m): to each side, how far ahead, and
/// how far below the eyes. The window (the gun's place) and the lap are out of it.
const WHEEL_SIDE_M: f32 = 0.37;
const WHEEL_AHEAD_M: [f32; 2] = [0.18, 0.80];
const WHEEL_UP_M: [f32; 2] = [-0.60, -0.08];
/// Once in it, this much further out still counts (m).
const WHEEL_KEEP_M: f32 = 0.04;
/// (0.9.193) This high (m from the eyes) a hand is on the rim only near the middle and well ahead:
/// to the side or nearer it aims from the window (on a real Quest the grip took the wheel).
const RAISED_M: f32 = -0.22;
const RAISED_SIDE_M: f32 = 0.28;
const RAISED_AHEAD_M: f32 = 0.26;
/// A lorry's wheel is wider, lower and flatter than a car's: the place grows to hold the game's
/// own hands with this much round them (m: to the side, nearer, below) ...
const WHEEL_ROUND_M: [f32; 3] = [0.08, 0.08, 0.14];
/// ... and never further than this (m), so that the window and the lap stay out of it. A hand of
/// the game's that is itself beyond [`OWN_SIDE_M`] or [`OWN_LOW_M`] (on the door, on the lap or
/// the gear lever) does not count.
const WHEEL_MOST_M: [f32; 3] = [0.42, 0.10, -0.74];
const OWN_SIDE_M: f32 = 0.40;
const OWN_LOW_M: f32 = -0.60;
/// The word counts while the hook calls go on (us).
const WHEEL_FRESH_US: u64 = 350_000;
static AT_WHEEL_US: AtomicU64 = AtomicU64::new(0);

/// How far the wheel's place goes in this vehicle: to each side, the nearest, the lowest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    side: f32,
    near: f32,
    low: f32,
}

impl Place {
    pub const CAR: Self = Self {
        side: WHEEL_SIDE_M,
        near: WHEEL_AHEAD_M[0],
        low: WHEEL_UP_M[0],
    };

    /// Grown to hold the game's own hands (from the seat's eye point, vehicle axes), which are on
    /// the wheel while they are the game's.
    pub fn with(mut self, own: [Vec3; 2]) -> Self {
        for h in own {
            let there = h.is_finite()
                && h.x.abs() <= OWN_SIDE_M
                && (0.0..=WHEEL_AHEAD_M[1]).contains(&h.y)
                && (OWN_LOW_M..=WHEEL_UP_M[1]).contains(&h.z);
            if there {
                let [side, near, low] = WHEEL_ROUND_M;
                let [side_most, near_most, low_most] = WHEEL_MOST_M;
                self.side = self.side.max((h.x.abs() + side).min(side_most));
                self.near = self.near.min((h.y - near).max(near_most));
                self.low = self.low.min((h.z - low).max(low_most));
            }
        }
        self
    }
}

/// Whether a hand at `at` (from the seat's eye point, vehicle axes) is at the wheel; `was`: it was.
pub fn by_the_wheel(was: bool, place: Place, at: Vec3) -> bool {
    let k = if was { WHEEL_KEEP_M } else { 0.0 };
    let raised = at.z > RAISED_M + k;
    at.is_finite()
        && (!raised || at.x.abs() <= RAISED_SIDE_M + k && at.y >= RAISED_AHEAD_M - k)
        && at.x.abs() <= place.side + k
        && at.y >= place.near - k
        && at.y <= WHEEL_AHEAD_M[1] + k
        && at.z >= place.low - k
        && at.z <= WHEEL_UP_M[1] + k
}

/// Each call in a vehicle: where the left hand is (`None`: not driving a car, or not known), and
/// how far the wheel's place goes. Whether it has just come to the wheel.
pub fn left_hand(at: Option<Vec3>, place: Place, now_us: u64) -> bool {
    let was = at_wheel(now_us);
    let is = at.is_some_and(|at| by_the_wheel(was, place, at));
    AT_WHEEL_US.store(if is { now_us } else { 0 }, Ordering::Relaxed);
    is && !was
}

/// With the gun out in that hand (`gun`; `quiet`: not just fired) it takes the wheel only low on it:
/// raised, it aims.
pub fn may_take(gun: bool, quiet: bool, at: Vec3) -> bool {
    !gun || (quiet && at.z <= RAISED_M)
}

fn at_wheel(now_us: u64) -> bool {
    let t = AT_WHEEL_US.load(Ordering::Relaxed);
    t != 0 && now_us.saturating_sub(t) < WHEEL_FRESH_US
}

/// The flag of this module for the host.
pub fn flags(now_us: u64) -> u32 {
    if at_wheel(now_us) {
        GAME_AT_WHEEL
    } else {
        0
    }
}

/// Native turning (0.9.91): the view never turns by itself. Getting in or out, the jump between
/// the vehicle's heading and the game camera's is kept as an offset (the view keeps looking where
/// it looked); then, while the player turns the head, the view turns a little more or a little
/// less than the head (this part of the turn, below what can be noticed), always towards the
/// vehicle's front (or the game camera's), until the offset is gone. Turns of the head larger
/// than this in one call (radians) are a glitch, not a turn.
pub const GAIN_MAX_STEP: f32 = 0.3;
/// On foot after getting out, the game's camera is turned under the view (its right stick, as
/// snap turn does) until the offset is below this (radians), or for at most this long (us).
pub const ALIGN_DONE: f32 = 0.03;
pub const ALIGN_MAX_US: u64 = 6_000_000;
/// The stick's push while turning it, at least this part of a full push (0.9.197: with 0.35 the
/// camera was seen to stop some 12 degrees short, with 0.55 below 2); full from this offset
/// (radians).
const ALIGN_MIN_PUSH: f32 = 0.55;
const ALIGN_FULL: f32 = 0.6;

/// The offset after the head turned by `dh` (radians, this call), with the gain `k`.
pub fn gain(off: f32, dh: f32, k: f32) -> f32 {
    if off == 0.0 || !dh.is_finite() || dh.abs() > GAIN_MAX_STEP || k <= 0.0 {
        return off;
    }
    let take = (k * dh.abs()).min(off.abs());
    off - off.signum() * take
}

/// Sitting down: the offset kept no further from the vehicle's front than the body is (`room`,
/// radians), coming down by at most `step` (radians) this call.
pub fn sit_turn(off: f32, room: f32, step: f32) -> f32 {
    if !room.is_finite() || !step.is_finite() || off.abs() <= room {
        return off;
    }
    off.signum() * (off.abs() - step.max(0.0)).max(room)
}

/// The right stick's push (XInput) that turns the game's camera to take away `off` (heading,
/// left positive): a push to the right turns the camera right.
pub fn align_push(off: f32) -> i16 {
    let mag = (off.abs() / ALIGN_FULL).clamp(ALIGN_MIN_PUSH, 1.0);
    let dir = if off > 0.0 { -1.0 } else { 1.0 };
    (32767.0 * mag * dir) as i16
}

/// The frame `b` turned about the world's up by `yaw` (radians, left positive).
pub fn turn_frame(b: [Vec3; 3], yaw: f32) -> [Vec3; 3] {
    let [r, f, u] = basis(yaw);
    b.map(|v| r * v.x + f * v.y + u * v.z)
}

/// The frame `b` turned about its own up: in an aircraft, whose up may be anywhere.
pub fn turn_in_frame(b: [Vec3; 3], yaw: f32) -> [Vec3; 3] {
    basis(yaw).map(|v| in_frame(b, v))
}

/// `v` (in the frame `b`: right, forward, up) in world axes.
pub fn in_frame(b: [Vec3; 3], v: Vec3) -> Vec3 {
    b[0] * v.x + b[1] * v.y + b[2] * v.z
}

/// `v` in the view's frame `b`, in the axes of the ped in the seat (`ped`): what the view was turned
/// from the vehicle's front (getting in) or leans less than it (`veh_tilt`) does not count there.
pub fn on_seat(b: [Vec3; 3], ped: [Vec3; 3], v: Vec3) -> Vec3 {
    to_frame(ped, in_frame(b, v))
}

/// World `v` in the frame `b`'s axes.
pub fn to_frame(b: [Vec3; 3], v: Vec3) -> Vec3 {
    Vec3::new(v.dot(b[0]), v.dot(b[1]), v.dot(b[2]))
}

/// Right, forward, up of an orientation (the inverse of `rotation_of`): rolled about forward
/// (right side down), then pitched about right (nose up), then turned to the heading.
pub fn basis_of(r: Rotation) -> [Vec3; 3] {
    let (sr, cr) = (libm::sinf(r.roll), libm::cosf(r.roll));
    let (sp, cp) = (libm::sinf(r.pitch), libm::cosf(r.pitch));
    let pitch = |v: Vec3| Vec3::new(v.x, v.y * cp - v.z * sp, v.y * sp + v.z * cp);
    let right = pitch(Vec3::new(cr, 0.0, -sr));
    let forward = pitch(Vec3::new(0.0, 1.0, 0.0));
    let up = pitch(Vec3::new(sr, 0.0, cr));
    let [hr, hf, hu] = basis(r.yaw);
    let turn = |v: Vec3| hr * v.x + hf * v.y + hu * v.z;
    [turn(right), turn(forward), turn(up)]
}

/// The view's frame in a vehicle facing `veh` (its right, forward, up): its heading, with `tilt`
/// (0 to 1) of its pitch and roll. `None` for a frame that does not read as a rotation, and for a
/// vehicle on its roof, unless it `flies` (0.9.177: a loop or a steep bank threw the view out).
pub fn cockpit(veh: [Vec3; 3], tilt: f32, flies: bool) -> Option<[Vec3; 3]> {
    let ok = veh
        .iter()
        .all(|v| v.is_finite() && (v.length() - 1.0).abs() < 0.05)
        && veh[0].dot(veh[1]).abs() < 0.05
        && (flies || veh[2].z > 0.0);
    if !ok {
        return None;
    }
    let k = tilt.clamp(0.0, 1.0);
    if flies && k == 1.0 {
        return Some(veh);
    }
    let r = rotation_of(veh);
    Some(basis_of(Rotation {
        pitch: r.pitch * k,
        roll: r.roll * k,
        yaw: r.yaw,
    }))
}

/// The camera's rotation: the head (game axes, recentred by `center_yaw`) inside the frame `b`.
pub fn compose_in(b: [Vec3; 3], head: [Vec3; 3], center_yaw: f32, invert_roll: bool) -> Rotation {
    let [hr, hf, hu] = basis(-center_yaw);
    let recentre = |v: Vec3| hr * v.x + hf * v.y + hu * v.z;
    let mut rot = rotation_of(head.map(|v| in_frame(b, recentre(v))));
    if invert_roll {
        rot.roll = -rot.roll;
    }
    rot
}

/// The head's turn from the frame `b`'s front to the view `rot`: (yaw, pitch), radians.
pub fn turn_in(b: [Vec3; 3], rot: Rotation) -> (f32, f32) {
    let local = rotation_of(basis_of(rot).map(|v| to_frame(b, v)));
    (local.yaw, local.pitch)
}

/// The headset's movement in the cabin (vehicle axes, m), kept inside it.
pub fn clamp_cabin(v: Vec3) -> Vec3 {
    if !v.is_finite() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    Vec3::new(
        v.x.clamp(-CABIN_SIDE_M, CABIN_SIDE_M),
        v.y.clamp(-CABIN_BACK_M, CABIN_AHEAD_M),
        v.z.clamp(-CABIN_DOWN_M, CABIN_UP_M),
    )
}

/// The seat change the game has pending for `ped` (`u32::MAX`: none), or `None` when it has no
/// vehicle component.
///
/// # Safety
/// Inside the hook; `ped` is the local player's ped.
pub unsafe fn pending_seat(ped: usize) -> Option<u32> {
    if !plausible(ped) {
        return None;
    }
    type Comp = extern "C" fn(u32) -> usize;
    // SAFETY: a verified site of the layout; signature as documented there.
    let get: Comp = core::mem::transmute::<usize, Comp>(game_addr(g::PED_COMPONENT_71.rva));
    let c = get(viper_rt::engine::entity_id(ped));
    if c == 0 {
        return None;
    }
    Some(rd::<u32>(c + g::PED_VEHCOMP_PENDING_SEAT))
}

/// Getting in and out: when the ped last went in or out, what the game says of the seat, and
/// what the log should hear about it.
#[derive(Clone, Copy, Debug)]
pub struct Track {
    /// In a vehicle at the last call (`None`: not seen yet).
    pub inside: Option<bool>,
    /// When the ped last went in or out (us; 0 never).
    pub changed_us: u64,
    /// The pending seat at the last call.
    pub pending: Option<u32>,
    /// Since when (us) seated with nothing pending (0: not).
    pub settled_since: u64,
    /// The head bone followed (smoothed, the ped's axes) while following.
    pub follow: Option<Vec3>,
    /// Where the camera was last drawn from (world) and the largest jump while following and
    /// outside it, since the last report.
    pub last_eye: Option<Vec3>,
    pub jump_follow: f32,
    pub jump_other: f32,
    /// Steps of the eyes longer than [`JUMP_M`] since the last report.
    pub jumps: u32,
    /// Counts since the session began: in, out, seat changes seen pending.
    pub ins: u32,
    pub outs: u32,
    pub pendings: u32,
}

impl Track {
    pub const NEW: Track = Track {
        inside: None,
        changed_us: 0,
        pending: None,
        settled_since: 0,
        follow: None,
        last_eye: None,
        jump_follow: 0.0,
        jump_other: 0.0,
        jumps: 0,
        ins: 0,
        outs: 0,
        pendings: 0,
    };

    /// One hook call: in a vehicle or not, and the game's pending seat. Returns a line for the
    /// log when something changed.
    pub fn step(&mut self, inside: bool, pending: Option<u32>, now_us: u64) -> Option<String> {
        let mut line = None;
        let first = self.inside.is_none();
        if let Some(was) = self.inside {
            if was != inside {
                self.changed_us = now_us.max(1);
                self.follow = None;
                if inside {
                    self.ins += 1;
                } else {
                    self.outs += 1;
                }
                line = Some(format!(
                    "vr car: {} (pending seat {})",
                    if inside { "got in" } else { "got out" },
                    seat_name(pending)
                ));
            }
        }
        self.inside = Some(inside);
        if pending != self.pending {
            if is_pending(pending) && !is_pending(self.pending) {
                self.pendings += 1;
            }
            if line.is_none() && !first {
                line = Some(format!(
                    "vr car: pending seat {} -> {} ({})",
                    seat_name(self.pending),
                    seat_name(pending),
                    if inside { "inside" } else { "on foot" }
                ));
            }
            self.pending = pending;
        }
        if inside && !is_pending(pending) {
            if self.settled_since == 0 {
                self.settled_since = now_us.max(1);
            }
        } else {
            self.settled_since = 0;
        }
        line
    }

    /// The game stood still (its menu) for `us` while the ped was getting in or out: that time does
    /// not count, and the head is followed for as long as was left. (Taken sooner or later in the
    /// ped's moves than usual, the seat's eye point is another one.)
    pub fn stood_still(&mut self, us: u64) {
        if self.changed_us != 0 {
            self.changed_us += us;
        }
        self.follow = None;
    }

    /// The picture follows the head bone now (a moment after getting in or out, or while a seat
    /// change is pending).
    pub fn following(&self, now_us: u64) -> bool {
        is_pending(self.pending)
            || (self.changed_us != 0 && now_us.saturating_sub(self.changed_us) < FOLLOW_US)
    }

    /// The game has a seat for the ped to change to.
    pub fn seat_pending(&self) -> bool {
        is_pending(self.pending)
    }

    /// Seated long enough, nothing pending: the headset's place can be the seat's zero.
    pub fn settled(&self, now_us: u64) -> bool {
        self.settled_since != 0 && now_us.saturating_sub(self.settled_since) >= SEAT_SETTLE_US
    }

    /// The head bone (the ped's axes), smoothed for following.
    pub fn follow_head(&mut self, head: Vec3, dt_s: f32) -> Vec3 {
        let s = match self.follow {
            Some(s) if dt_s > 0.0 => s + (head - s) * (1.0 - libm::expf(-dt_s / FOLLOW_TAU_S)),
            Some(s) => s,
            None => head,
        };
        self.follow = Some(s);
        s
    }

    /// Where the picture is drawn from this call (world), for the jumps in the log.
    pub fn note_eye(&mut self, eye: Vec3, following: bool) {
        if let Some(l) = self.last_eye {
            let d = (eye - l).length();
            if d.is_finite() {
                if d > JUMP_M {
                    self.jumps += 1;
                }
                if following {
                    self.jump_follow = self.jump_follow.max(d);
                } else {
                    self.jump_other = self.jump_other.max(d);
                }
            }
        }
        self.last_eye = Some(eye);
    }

    pub fn describe(&mut self) -> String {
        let s = format!(
            "car: in {} out {} pending {} now {}; biggest step of the eyes {:.2} m following, {:.2} m else, {} over {JUMP_M} m",
            self.ins,
            self.outs,
            self.pendings,
            seat_name(self.pending),
            self.jump_follow,
            self.jump_other,
            self.jumps
        );
        self.jumps = 0;
        self.jump_follow = 0.0;
        self.jump_other = 0.0;
        s
    }
}

fn is_pending(p: Option<u32>) -> bool {
    p.is_some_and(|p| p != u32::MAX)
}

/// (0.9.247) How long the eye point still goes after the head once the player sits (us), and how
/// long a head has to be away from it (m) after that for it to be how the ped sits now (us).
const SEAT_TAKE_US: u64 = 4_000_000;
const SEAT_AWAY_M: f32 = 0.10;
const SEAT_AGAIN_US: u64 = 60_000_000;

/// The seat's eye point stays where it was taken. Until 0.9.247 it went to any head that kept still
/// for a while: a blow or shots bent the driver ahead and the view was left up to 30 cm off the seat,
/// coming back only as slowly (a Quest's log, 1-1-2027).
#[derive(Clone, Copy, Debug)]
pub struct SeatHold {
    since: u64,
    away_since: u64,
}

impl SeatHold {
    pub const NEW: SeatHold = SeatHold {
        since: 0,
        away_since: 0,
    };

    pub fn forget(&mut self) {
        *self = SeatHold::NEW;
    }

    /// Whether the eye point stays at `anchor` on this call, whatever the head bone does.
    pub fn holds(&mut self, anchor: Option<Vec3>, head: Option<Vec3>, now_us: u64) -> bool {
        let Some(a) = anchor else {
            self.forget();
            return false;
        };
        if self.since == 0 {
            self.since = now_us.max(1);
        }
        if now_us.saturating_sub(self.since) < SEAT_TAKE_US {
            return false;
        }
        if let Some(h) = head.filter(|h| h.is_finite()) {
            if (h - a).length() <= SEAT_AWAY_M {
                self.away_since = 0;
            } else if self.away_since == 0 {
                self.away_since = now_us.max(1);
            } else if now_us.saturating_sub(self.away_since) >= SEAT_AGAIN_US {
                // Taken anew, and time again to settle there.
                self.since = now_us.max(1);
                self.away_since = 0;
                return false;
            }
        }
        true
    }
}

/// Ducking in the seat (B held): the seat's eye point only goes to a head that has kept still at
/// a new place, which took close to 4 s, and then the picture jumped there (22 cm, 27-12-2026). While the
/// head is this far below the eye point (m), for this long (us), the picture goes with it.
const DUCK_FROM_M: f32 = 0.14;
const DUCK_AFTER_US: u64 = 80_000;
/// ... until it is this near again (m).
const DUCK_BACK_M: f32 = 0.08;
/// The picture's time constant on the way down and back (s), and how far the head sways under it
/// without moving it (m): the car's bumps shake the head bone.
const DUCK_TAU_S: f32 = 0.10;
const DUCK_SLACK_M: f32 = 0.03;
/// Back at the eye point (m).
const DUCK_DONE_M: f32 = 0.005;
/// Low for this long (us), it is how the ped sits: the eye point is taken there as before (and
/// from there the picture goes up with the head too, if it was a long duck after all).
const DUCK_MOST_US: u64 = 60_000_000;

/// The picture going with a ducking driver's or passenger's head (the ped's axes).
#[derive(Clone, Copy, Debug)]
pub struct Duck {
    /// Where the picture's head is while it is away from the eye point's.
    at: Option<Vec3>,
    /// Since when (us) the head is low (0: it is not), and whether it counts as ducked.
    low_since: u64,
    down: bool,
    /// The height of the eye point before a long duck, which had it taken anew low.
    long: Option<f32>,
    /// How many times, for the log.
    pub times: u32,
}

impl Duck {
    pub const NEW: Duck = Duck {
        at: None,
        low_since: 0,
        down: false,
        long: None,
        times: 0,
    };

    /// Nothing followed any more (the count kept).
    pub fn forget(&mut self) {
        *self = Duck {
            times: self.times,
            ..Duck::NEW
        };
    }

    /// The eye point is to stay where it is now.
    pub fn holds(&self) -> bool {
        self.low_since != 0 && self.long.is_none()
    }

    /// One reading of the head bone against the eye point's `anchor`: where the picture's head
    /// goes now (`None`: the picture is the camera's own). `rest`: where the camera has it (the
    /// `anchor`, but for the little that the camera is not attached anew for).
    pub fn step(
        &mut self,
        head: Option<Vec3>,
        anchor: Vec3,
        rest: Vec3,
        dt_s: f32,
        now_us: u64,
    ) -> Option<Vec3> {
        let head = head.filter(|h| h.is_finite());
        if let Some(h) = head {
            let below = anchor.z - h.z;
            // Taken up there again.
            self.long = self.long.filter(|z| anchor.z < z - DUCK_BACK_M);
            let from = if self.down { DUCK_BACK_M } else { DUCK_FROM_M };
            if below > from || (self.long.is_some() && -below > from) {
                if self.low_since == 0 {
                    self.low_since = now_us.max(1);
                }
                let been = now_us.saturating_sub(self.low_since);
                if !self.down && been >= DUCK_AFTER_US {
                    self.down = true;
                    self.times += 1;
                }
                if been >= DUCK_MOST_US {
                    self.long.get_or_insert(anchor.z);
                }
            } else {
                self.low_since = 0;
                self.down = false;
            }
        }
        let goal = head.filter(|_| self.down).unwrap_or(rest);
        let slack = if self.down { DUCK_SLACK_M } else { 0.0 };
        let at = match self.at {
            Some(a) => a,
            None if self.down => rest,
            None => return None,
        };
        let (d, far) = (goal - at, (goal - at).length());
        let at = if dt_s > 0.0 && far > slack {
            at + d * ((far - slack) / far * (1.0 - libm::expf(-dt_s / DUCK_TAU_S)))
        } else {
            at
        };
        self.at = (self.down || (goal - at).length() > DUCK_DONE_M).then_some(at);
        self.at
    }
}

fn seat_name(p: Option<u32>) -> String {
    match p {
        None => String::from("-"),
        Some(u32::MAX) => String::from("none"),
        Some(n) => format!("{n}"),
    }
}

/// The heading of a frame (radians).
pub fn heading(b: [Vec3; 3]) -> f32 {
    heading_of(Vec3::new(b[1].x, b[1].y, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_seats_eye_point_stays_though_the_driver_is_bent_for_a_while() {
        let seat = Vec3::new(0.08, -0.09, 0.40);
        let bent = Vec3::new(0.14, 0.20, 0.34);
        let mut s = SeatHold::NEW;
        assert!(!s.holds(None, Some(seat), 1_000_000));
        // Just sat down: still free to settle.
        assert!(!s.holds(Some(seat), Some(seat), 2_000_000));
        assert!(!s.holds(Some(seat), Some(bent), 5_000_000));
        let mut t = 6_100_000;
        assert!(s.holds(Some(seat), Some(seat), t));
        // Bent ahead for 20 s, and back.
        for _ in 0..200 {
            t += 100_000;
            assert!(s.holds(Some(seat), Some(bent), t));
        }
        assert!(s.holds(Some(seat), Some(seat), t));
        // For good: that is how the ped sits.
        let mut free = false;
        for _ in 0..700 {
            t += 100_000;
            free |= !s.holds(Some(seat), Some(bent), t);
        }
        assert!(free);
    }

    #[test]
    fn the_left_hand_at_the_wheel() {
        // On the rim: at the left, at the top, at the bottom.
        for at in [(-0.19, 0.45, -0.35), (0.0, 0.50, -0.17), (0.0, 0.38, -0.52)] {
            assert!(
                by_the_wheel(false, Place::CAR, Vec3::new(at.0, at.1, at.2)),
                "{at:?}"
            );
        }
        // Out of the window, up before the eyes, in the lap, at the chest, behind.
        for at in [
            (-0.55, 0.35, -0.20),
            (-0.10, 0.55, 0.0),
            (-0.15, 0.25, -0.70),
            (-0.15, 0.08, -0.35),
            (-0.2, -0.3, -0.3),
        ] {
            assert!(
                !by_the_wheel(false, Place::CAR, Vec3::new(at.0, at.1, at.2)),
                "{at:?}"
            );
        }
        // Raised to aim from the window or beside the face; with the gun out, also over the rim.
        for at in [(-0.35, 0.33, -0.15), (-0.20, 0.20, -0.15)] {
            assert!(
                !by_the_wheel(false, Place::CAR, Vec3::new(at.0, at.1, at.2)),
                "{at:?}"
            );
        }
        let (over, low) = (Vec3::new(0.0, 0.50, -0.17), Vec3::new(-0.19, 0.45, -0.35));
        assert!(may_take(false, false, over) && !may_take(true, true, over));
        assert!(may_take(true, true, low) && !may_take(true, false, low));
        // It does not flicker at the edge.
        let edge = Vec3::new(-0.39, 0.45, -0.35);
        assert!(!by_the_wheel(false, Place::CAR, edge) && by_the_wheel(true, Place::CAR, edge));
        assert!(!by_the_wheel(
            true,
            Place::CAR,
            Vec3::new(f32::NAN, 0.4, -0.3)
        ));
        // The word for the host, and that it goes stale.
        let rim = Some(Vec3::new(-0.19, 0.45, -0.35));
        assert!(left_hand(rim, Place::CAR, 1_000_000) && !left_hand(rim, Place::CAR, 1_020_000));
        assert_eq!(flags(1_100_000), GAME_AT_WHEEL);
        assert_eq!(flags(1_500_000), 0);
        left_hand(rim, Place::CAR, 1_600_000);
        left_hand(None, Place::CAR, 1_620_000);
        assert_eq!(flags(1_620_000), 0);
    }

    #[test]
    fn a_menu_while_getting_in_does_not_use_up_the_following() {
        let mut t = Track::NEW;
        t.step(false, None, 1_000_000);
        t.step(true, None, 2_000_000);
        assert!(t.following(2_900_000) && !t.following(8_000_000));
        // The menu from 2.9 s to 8 s.
        t.stood_still(5_100_000);
        t.step(true, None, 8_020_000);
        let left = FOLLOW_US - 900_000;
        assert!(t.following(8_000_000 + left - 1) && !t.following(8_000_000 + left));
    }

    #[test]
    fn the_place_grows_with_the_games_own_hands() {
        let v = Vec3::new;
        // A lorry (measured in the game): the hand where the game has its own, and lower on the rim.
        let lorry = Place::CAR.with([v(-0.34, 0.20, -0.58), v(0.24, 0.17, -0.58)]);
        for at in [
            v(-0.40, 0.20, -0.58),
            v(-0.34, 0.12, -0.62),
            v(0.0, 0.12, -0.70),
        ] {
            assert!(
                !by_the_wheel(false, Place::CAR, at) && by_the_wheel(false, lorry, at),
                "{at:?}"
            );
        }
        // The window and the lap stay out of it.
        for at in [
            v(-0.55, 0.35, -0.20),
            v(-0.15, 0.20, -0.80),
            v(-0.15, 0.03, -0.40),
        ] {
            assert!(!by_the_wheel(true, lorry, at), "{at:?}");
        }
        // A car's hands (measured too): only nearer, where its rim is; the lap is out of it.
        let car = Place::CAR.with([v(-0.13, 0.34, -0.13), v(0.16, 0.08, -0.48)]);
        assert!(car.side == Place::CAR.side && car.near == 0.10 && car.low > -0.63);
        assert!(!by_the_wheel(true, car, v(-0.15, 0.25, -0.70)));
        // A hand on the door, on the lap or unknown does not count.
        let off = [
            v(-0.50, 0.20, -0.30),
            v(0.20, 0.20, -0.70),
            v(f32::NAN, 0.2, -0.3),
        ];
        assert_eq!(Place::CAR.with([off[0], off[1]]), Place::CAR);
        assert_eq!(Place::CAR.with([off[2], v(0.0, 0.0, 0.0)]), Place::CAR);
    }

    #[test]
    fn the_wheel_is_where_it_is_on_a_slope_and_with_the_view_turned() {
        let rim = Vec3::new(0.0, 0.50, -0.17);
        for pitch in [-0.45, 0.0, 0.45] {
            let r = Rotation {
                pitch,
                roll: 0.2,
                yaw: 1.0,
            };
            let ped = basis_of(r);
            // The view as the vehicle: what the player sees there is there.
            assert!(near(on_seat(ped, ped, rim), rim));
            // The view still turned from the front by 0.6: the wheel is that much to a side of it.
            let view = turn_in_frame(ped, 0.6);
            let seen = to_frame(view, in_frame(ped, rim));
            assert!(!near(seen, rim) && near(on_seat(view, ped, seen), rim));
        }
    }

    #[test]
    fn basis_of_undoes_rotation_of() {
        for &(p, r, y) in &[
            (0.0, 0.0, 0.0),
            (0.3, 0.0, 1.0),
            (0.0, -0.4, -2.5),
            (-0.2, 0.25, 3.0),
            (0.6, -0.7, 0.4),
        ] {
            let rot = Rotation {
                pitch: p,
                roll: r,
                yaw: y,
            };
            let back = rotation_of(basis_of(rot));
            assert!((back.pitch - p).abs() < 1e-4, "{back:?}");
            assert!((back.roll - r).abs() < 1e-4, "{back:?}");
            assert!(
                viper_rt::math::wrap_angle(back.yaw - y).abs() < 1e-4,
                "{back:?}"
            );
        }
    }

    #[test]
    fn full_tilt_is_the_vehicle_and_none_is_level() {
        let veh = basis_of(Rotation {
            pitch: 0.2,
            roll: -0.3,
            yaw: 1.2,
        });
        let full = cockpit(veh, 1.0, false).unwrap();
        for k in 0..3 {
            assert!(near(full[k], veh[k]));
        }
        let level = cockpit(veh, 0.0, false).unwrap();
        let flat = basis(1.2);
        for k in 0..3 {
            assert!(near(level[k], flat[k]));
        }
        // On its roof or broken: no frame.
        let over = [
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
        ];
        assert!(cockpit(over, 1.0, false).is_none());
        // Its own up stays when the view is turned in it; level, it is the same turn.
        assert!(near(turn_in_frame(over, 0.4)[2], over[2]));
        let level = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::UP];
        assert!(turn_in_frame(level, 0.4)
            .iter()
            .zip(turn_frame(level, 0.4))
            .all(|(a, b)| near(*a, b)));
        // An aircraft may fly on its back.
        assert!(cockpit(over, 1.0, true)
            .unwrap()
            .iter()
            .zip(over)
            .all(|(a, b)| near(*a, b)));
        assert!(cockpit(
            [
                Vec3::new(f32::NAN, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::UP
            ],
            1.0,
            true
        )
        .is_none());
    }

    #[test]
    fn looking_straight_ahead_in_a_car_looks_along_it() {
        let veh = basis_of(Rotation {
            pitch: 0.1,
            roll: 0.05,
            yaw: -0.8,
        });
        let head = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::UP];
        let rot = compose_in(veh, head, 0.0, false);
        assert!(near(basis_of(rot)[1], veh[1]));
        // The head turned 90 degrees left (heading +): the view looks along the car's left.
        let left = basis(core::f32::consts::FRAC_PI_2);
        let rot = compose_in(cockpit(veh, 0.0, false).unwrap(), left, 0.0, false);
        assert!(
            (viper_rt::math::wrap_angle(rot.yaw - (-0.8 + core::f32::consts::FRAC_PI_2))).abs()
                < 1e-4
        );
        let (y, p) = turn_in(cockpit(veh, 0.0, false).unwrap(), rot);
        assert!(
            (y - core::f32::consts::FRAC_PI_2).abs() < 1e-3 && p.abs() < 1e-3,
            "{y} {p}"
        );
    }

    #[test]
    fn compose_in_a_level_frame_is_the_old_compose() {
        // Old compose: pitched about x by body_pitch, then turned by body_yaw.
        let (yaw, pitch) = (0.7f32, 0.2f32);
        let head = basis_of(Rotation {
            pitch: -0.3,
            roll: 0.1,
            yaw: 0.4,
        });
        let frame = basis_of(Rotation {
            pitch,
            roll: 0.0,
            yaw,
        });
        let a = compose_in(frame, head, 0.25, false);
        let (s, c) = (libm::sinf(pitch), libm::cosf(pitch));
        let old = head.map(|v| {
            let [r, f, u] = basis(-0.25);
            let v = r * v.x + f * v.y + u * v.z;
            let v = Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c);
            let [r, f, u] = basis(yaw);
            r * v.x + f * v.y + u * v.z
        });
        let b = rotation_of(old);
        assert!((a.pitch - b.pitch).abs() < 1e-4 && (a.roll - b.roll).abs() < 1e-4);
        assert!(viper_rt::math::wrap_angle(a.yaw - b.yaw).abs() < 1e-4);
    }

    #[test]
    fn the_head_turn_eats_the_offset_slowly_and_never_past_zero() {
        // Turning the head 0.1 rad (either way) takes 15% of it off the offset.
        assert!((gain(1.0, 0.1, 0.15) - 0.985).abs() < 1e-6);
        assert!((gain(1.0, -0.1, 0.15) - 0.985).abs() < 1e-6);
        assert!((gain(-1.0, 0.1, 0.15) + 0.985).abs() < 1e-6);
        assert_eq!(gain(0.01, 0.2, 0.15), 0.0);
        // A glitch, no gain, nothing to take.
        assert_eq!(gain(1.0, 0.5, 0.15), 1.0);
        assert_eq!(gain(1.0, f32::NAN, 0.15), 1.0);
        assert_eq!(gain(0.0, 0.1, 0.15), 0.0);
        assert_eq!(gain(1.0, 0.1, 0.0), 1.0);
        // Looking round from the door to the wheel and back a few times (2.2 rad, 125 degrees):
        let mut off = 2.2f32;
        let mut sweeps = 0;
        while off > 0.0 && sweeps < 40 {
            for _ in 0..30 {
                off = gain(off, 0.05, 0.15);
            }
            sweeps += 1;
        }
        assert!(off == 0.0 && sweeps <= 10, "{off} after {sweeps}");
    }

    #[test]
    fn sitting_down_the_view_comes_round_with_the_body_and_no_faster() {
        // The body still faces the door (1.5 rad off the car): the view waits.
        assert_eq!(sit_turn(1.2, 1.5, 0.02), 1.2);
        // The body has turned to 0.5: the view follows, 0.02 a call.
        assert!((sit_turn(1.2, 0.5, 0.02) - 1.18).abs() < 1e-6);
        assert!((sit_turn(-1.2, 0.5, 0.02) + 1.18).abs() < 1e-6);
        // Never past the body, never past zero.
        assert!((sit_turn(0.51, 0.5, 0.02) - 0.5).abs() < 1e-6);
        assert_eq!(sit_turn(0.01, 0.0, 0.02), 0.0);
        assert_eq!(sit_turn(1.0, f32::NAN, 0.02), 1.0);
    }

    #[test]
    fn the_game_camera_is_pushed_towards_the_view() {
        // The view is left of the game's camera (offset +): push left (negative).
        assert!(align_push(1.0) == -32767);
        assert!(align_push(-1.0) == 32767);
        let small = align_push(0.05);
        assert!(small < 0 && small > -20000, "{small}");
    }

    #[test]
    fn turning_a_frame_turns_its_view() {
        let veh = basis_of(Rotation {
            pitch: 0.1,
            roll: -0.2,
            yaw: 0.5,
        });
        let head = basis(0.3);
        let a = compose_in(veh, head, 0.0, false);
        let b = compose_in(turn_frame(veh, 0.4), head, 0.0, false);
        assert!(viper_rt::math::wrap_angle(b.yaw - a.yaw - 0.4).abs() < 1e-4);
        assert!((b.pitch - a.pitch).abs() < 1e-4 && (b.roll - a.roll).abs() < 1e-4);
    }

    #[test]
    fn a_fade_lasts_its_time() {
        assert!(!fading(5));
        start_fade(1_000);
        assert!(fading(1_000) && fading(1_000 + FADE_US - 1) && !fading(1_000 + FADE_US));
        assert!(HOLD_US < FADE_US);
    }

    #[test]
    fn the_cabin_keeps_the_headset_inside() {
        let v = clamp_cabin(Vec3::new(0.9, -0.5, 0.4));
        assert!(near(v, Vec3::new(CABIN_SIDE_M, -CABIN_BACK_M, CABIN_UP_M)));
        assert!(near(
            clamp_cabin(Vec3::new(f32::NAN, 0.0, 0.0)),
            Vec3::new(0.0, 0.0, 0.0)
        ));
    }

    #[test]
    fn getting_in_follows_for_a_moment_and_then_settles() {
        let mut t = Track::NEW;
        assert!(t.step(false, Some(u32::MAX), 1_000).is_none());
        assert!(!t.following(1_000));
        // A seat change pending: following, not settled.
        assert!(t.step(false, Some(0), 2_000).is_some());
        assert!(t.following(2_000));
        // In: still following for FOLLOW_US.
        let line = t.step(true, Some(u32::MAX), 3_000_000).unwrap();
        assert!(line.contains("got in"), "{line}");
        assert!(t.following(3_000_000 + FOLLOW_US - 1));
        assert!(!t.following(3_000_000 + FOLLOW_US));
        assert!(!t.settled(3_000_000 + SEAT_SETTLE_US - 1));
        t.step(true, Some(u32::MAX), 3_000_000 + SEAT_SETTLE_US);
        assert!(t.settled(3_000_000 + SEAT_SETTLE_US));
        assert_eq!((t.ins, t.outs, t.pendings), (1, 0, 1));
        // Out.
        assert!(t
            .step(false, Some(u32::MAX), 9_000_000)
            .unwrap()
            .contains("got out"));
        assert!(t.following(9_000_001));
        assert!(!t.settled(9_000_001));
    }

    #[test]
    fn ducking_in_the_seat_takes_the_picture_down_and_back_without_a_jump() {
        let seat = Vec3::new(0.0, 0.05, 0.60);
        let low = Vec3::new(0.10, 0.25, 0.20);
        let mut d = Duck::NEW;
        let (mut t, mut was, mut most) = (1_000_000u64, seat, 0.0f32);
        // Seated for a second, the road shaking the head: the picture is the eye point's.
        for i in 0..40u32 {
            t += 25_000;
            let shake = 0.05 * libm::sinf(i as f32 * 1.7);
            assert!(d
                .step(
                    Some(seat + Vec3::new(0.0, shake, shake)),
                    seat,
                    seat,
                    0.025,
                    t
                )
                .is_none());
        }
        // Down in 0.3 s and kept there, the car shaking the head: there within a second.
        for i in 0..120u32 {
            t += 25_000;
            let k = (i as f32 / 12.0).min(1.0);
            let shake = 0.02 * libm::sinf(i as f32 * 1.7);
            let h = seat + (low - seat) * k + Vec3::new(0.0, 0.0, shake);
            let now = d.step(Some(h), seat, seat, 0.025, t).unwrap_or(seat);
            most = most.max((now - was).length());
            was = now;
            if i == 40 {
                assert!((now - low).length() < 0.06, "{now:?}");
            }
        }
        assert!(d.holds() && d.times == 1);
        // One reading lost: the picture does not go anywhere with it.
        let kept = d.step(None, seat, seat, 0.0, t).unwrap();
        assert!((kept - was).length() < 1e-6);
        // And up again: at the eye point itself in the end.
        let mut last = Some(was);
        for i in 0..80u32 {
            t += 25_000;
            let k = (i as f32 / 12.0).min(1.0);
            last = d.step(Some(low + (seat - low) * k), seat, seat, 0.025, t);
            let now = last.unwrap_or(seat);
            most = most.max((now - was).length());
            was = now;
        }
        assert!(last.is_none() && !d.holds());
        assert!(most < 0.12, "{most}");
    }

    #[test]
    fn a_seat_that_is_low_for_good_is_let_be_taken_anew() {
        let (seat, low) = (Vec3::new(0.0, 0.0, 0.6), Vec3::new(0.0, 0.0, 0.3));
        let mut d = Duck::NEW;
        let mut t = 1_000_000u64;
        for _ in 0..2_390 {
            t += 25_000;
            d.step(Some(low), seat, seat, 0.025, t);
        }
        assert!(d.holds());
        t += 1_000_000;
        d.step(Some(low), seat, seat, 0.025, t);
        assert!(!d.holds());
        // Taken there: the picture ends at the new eye point.
        let mut was = low;
        for _ in 0..80 {
            t += 25_000;
            was = d.step(Some(low), low, low, 0.025, t).unwrap_or(low);
        }
        assert!((was - low).length() < 0.04);
        // A long duck after all: up again with the head, and at rest once the eye point is.
        let (mut most, mut last) = (0.0f32, None);
        for i in 0..80u32 {
            t += 25_000;
            let h = low + (seat - low) * (i as f32 / 12.0).min(1.0);
            let anchor = if i < 60 { low } else { seat };
            last = d.step(Some(h), anchor, anchor, 0.025, t);
            let now = last.unwrap_or(anchor);
            most = most.max((now - was).length());
            was = now;
            if i == 40 {
                assert!((now - seat).length() < 0.05, "{now:?}");
            }
        }
        assert!(last.is_none() && most < 0.08, "{most}");
    }

    #[test]
    fn following_smooths_and_jumps_are_kept_apart() {
        let mut t = Track::NEW;
        let a = t.follow_head(Vec3::new(0.0, 0.0, 0.6), 0.0);
        assert!(near(a, Vec3::new(0.0, 0.0, 0.6)));
        let b = t.follow_head(Vec3::new(0.0, 0.0, 0.0), 0.011);
        assert!(b.z < 0.6 && b.z > 0.0);
        t.note_eye(Vec3::new(0.0, 0.0, 0.0), false);
        t.note_eye(Vec3::new(0.1, 0.0, 0.0), true);
        t.note_eye(Vec3::new(0.6, 0.0, 0.0), false);
        assert!((t.jump_follow - 0.1).abs() < 1e-5 && (t.jump_other - 0.5).abs() < 1e-5);
        let line = t.describe();
        assert!(line.contains("0.10 m following"), "{line}");
        assert_eq!(t.jump_other, 0.0);
    }
}
