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
pub const ALIGN_MAX_US: u64 = 3_000_000;
/// The stick's push while turning it, at least this part of a full push; full from this offset
/// (radians).
const ALIGN_MIN_PUSH: f32 = 0.35;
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

    /// The picture follows the head bone now (a moment after getting in or out, or while a seat
    /// change is pending).
    pub fn following(&self, now_us: u64) -> bool {
        is_pending(self.pending)
            || (self.changed_us != 0 && now_us.saturating_sub(self.changed_us) < FOLLOW_US)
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
