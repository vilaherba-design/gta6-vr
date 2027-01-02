//! The body follows the player's real crouch and lean (VRIK style).
//!
//! The headset's movement from where the player stood (lead.rs, in the ped's axes, scaled to the
//! character) already moves the picture. Here the character's body goes with it, in the pose
//! detour, after the game's pose and before the arms (pose.rs):
//!
//! - **Lean**: the spine bends over its joints (spine0 up to the last spine bone, the same share at
//!   each) so the head goes the headset's way sideways and forward, at most [`MAX_BEND`].
//! - **Crouch**: what is still too high after the bend comes off the whole body (the pelvis and
//!   all above it go down, at most [`MAX_DROP_M`]), and the legs bend to keep the feet where the
//!   game put them (two-bone IK, the knee in the plane it had).
//!
//! The bones in the parent table (the primary bones) get their new object transform, and their
//! local one to match. The other active bones (clothes, helpers; not in the parent table) go with
//! the primary bone nearest to them in the game's pose. The game's own head place is kept for the
//! camera ([`game_head`]): the eye point must not follow a head this module moved.
//!
//! Test without a headset: Ctrl+Alt+B cycles on (follows the headset) / test (a slow crouch and
//! lean forward and back) / test without the early feed / off.
//!
//! **Early feed (0.9.79)**: the clothes (the sweater) are not skinned from the bone buffer this
//! module writes: like the long sleeve (pose.rs `early_feed`), they follow the animation frame
//! the game's solvers and the pose function start from. So the bones whose local turn (or, for the
//! pelvis, place) this module changed are also written into that frame the next time the game
//! sets up a solver context for the player ([`feed_frame`], from pose.rs `solve_detour`). The
//! pose function then starts from this module's body; to plan from the GAME's body anyway, the
//! frame's own values found under the written ones are kept, and the game's pose is worked out
//! again from them ([`pose_body`]: where a bone's local is still what was written).
//!
//! **The head's goal is a fixed place (0.9.97)**: the body used to go by the lean from the head of
//! the game's pose as worked out from the frame. When the frame held something of what this
//! module wrote (a frame not made again, or the body written into a solver's own frame and
//! copied back from there), that pose was already bent, and the lean went on top again every
//! frame: the body folded. Now:
//!
//! - The head's goal does not come from the frame: the stance (head, pelvis) is taken from a
//!   pose no write of this module can be in ([`CLEAN_US`] after the last one) and kept while the
//!   body follows; the goal is that head plus the lean. A pose that is already bent only needs
//!   less; the drop is limited from the kept pelvis, both ways.
//! - The body is written into the main map's frames only, never into another map's (the game's
//!   solvers' own frames), unless `body_layers` says so.
//! - The game's own value of a bone is the one found in the frame that is none of the last
//!   [`HIST`] values written there (bit for bit), at the context whose frame the game has just
//!   made from its animation (pose.rs tells which; while it cannot, the first such value after a
//!   pose call); and where the pose shows a value written here, the game's stands in for it.
//! - A bone whose local no longer differs from the game's is not written: only an older value
//!   of this module still found for it is taken out.
//! - A stance is only taken from a body that stands or crouches ([`UPRIGHT`]), never from one
//!   lying or falling.
//! - A small lean leaves the game's pose alone ([`soft_lean`]); once following, the body goes
//!   on until the lean has been small for [`HOLD_US`]; the goal moves at most [`RATE_MPS`], and
//!   the body is handed to and from the game's pose with no jump.
//! - When the game takes the body somewhere else (the pelvis tips or moves away), or the pose
//!   keeps coming back far from what was written, the body is the game's for a while
//!   ([`PAUSE_US`]); if that keeps happening the module turns itself off and says so.
//! - When the body stops following, this module's own values still found in a frame are taken
//!   out again (the game's put back).
//! - The camera's eye point gets the kept head ([`game_head`]) while the body follows.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{
    AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::native_mesh as nm;
use viper_rt::math::Vec3;

use crate::head::{qmul, rotate, Xform};

/// The deepest the body goes down (m).
pub const MAX_DROP_M: f32 = 0.6;
/// The most the spine bends in all (radians, about 40 degrees).
pub const MAX_BEND: f32 = 0.70;
/// The legs never fold closer than this share of their full length (hip to foot).
const MIN_LEG_SHARE: f32 = 0.32;
/// 0.9.111: the crouch is a squat. Going down, the upper body tips forward about the head (the
/// hips go back, the knees forward): from this much down (m), the whole tip (radians, about 24
/// degrees) at this much. (Well under [`TILT_MAX`]: what this module writes may come back in a
/// frame.)
const SQUAT_FROM_M: f32 = 0.04;
const SQUAT_FULL_M: f32 = 0.45;
const SQUAT_TIP: f32 = 0.42;
/// 0.9.111: a leg's own bend says which way its knee goes only with the knee this far (m) off
/// the line from hip to foot; a straighter leg's knee goes forward and this much outward.
const KNEE_OWN_M: f32 = 0.06;
const KNEE_OUT: f32 = 0.2;
/// A lean older than this is not used (the hook stopped saying).
const STALE_US: u64 = 300_000;
/// Bones not in the parent table go with the nearest primary bone within this (m).
const NEAR_M: f32 = 0.30;
const MAX_BONES: usize = 2048;
const MAX_SPINE: usize = 6;

const C_NONE: u8 = 0;
const C_TORSO: u8 = 1;
/// Spine joint k: 2 + k.
const C_SPINE: u8 = 2;
/// Legs: thigh, calf, foot of the left (10, 11, 12) and the right (13, 14, 15).
const C_LEG: u8 = 10;
/// (sq4) The root the pelvis hangs from, and the bones below it that are in no other part: they
/// go with the root's place, which carries the pelvis's move.
const C_ROOT: u8 = 20;
/// The most bones written into the animation frame.
const FEED_MAX: usize = 32;
/// The body written into the frame is used for this long after it was planned (us).
const FEED_FRESH_US: u64 = 100_000;
/// A bone goes into the frame when its local changed by more than this (radians, m).
const FEED_TURN: f32 = 0.003;
const FEED_MOVE: f32 = 0.002;
/// One bone's entry in the frame's map (pose.rs `FRAME_ENTRY`): translation index at +0,
/// rotation at +2 (low 15 bits, in floats).
const FRAME_ENTRY: usize = 12;
/// A lean smaller than the first (m) is none: the game's pose stays; from the second on it is
/// followed whole; between them part of it (so the body starts with no jump). Sideways and
/// forward together, and down.
const DEAD_XY_M: f32 = 0.02;
const FULL_XY_M: f32 = 0.07;
const DEAD_Z_M: f32 = 0.03;
const FULL_Z_M: f32 = 0.09;
/// The most the head goes from its kept place (m): sideways and forward together, and down.
const MAX_LEAN_XY_M: f32 = 0.35;
const MAX_DOWN_M: f32 = 0.80;
/// The fastest the lean applied moves (m/s), and the fastest the head is handed to and from the
/// game's own place.
const RATE_MPS: f32 = 2.0;
const HAND_MPS: f32 = 0.6;
/// The longest step in time the goal moves by (s).
const MAX_STEP_S: f32 = 0.05;
/// Once following, the body goes on for this long after the lean became small (us).
const HOLD_US: u64 = 1_500_000;
/// The longest the head is handed back to the game's place for (us).
const HAND_BACK_US: u64 = 1_000_000;
/// A pose this long after a frame last held a value of this module (us) is the game's own.
const CLEAN_US: u64 = 500_000;
/// This long after that (us) the frames are no longer looked through for this module's values.
const RESTORE_US: u64 = 5_000_000;
/// A stance kept from before is used again when the body stopped following less than this ago.
const REUSE_US: u64 = 3_000_000;
/// The body is the game's for this long after the game took it somewhere else (us).
const PAUSE_US: u64 = 1_000_000;
/// The pelvis tipped by more than this from the kept one (radians), or moved by more than these
/// (m, sideways; up): the game took the body somewhere else.
const TILT_MAX: f32 = 0.6;
/// The pelvis never goes lower than this under the ped's own origin (m; head.rs `standing`
/// wants it within 0.7 m of it).
const PELVIS_FLOOR_M: f32 = 0.64;
/// A stance is one where the head is above the pelvis by at least this share of its distance
/// from it (about 45 degrees from upright at most): standing or crouching, not lying.
const UPRIGHT: f32 = 0.7;
const AWAY_SIDE_M: f32 = 0.5;
const AWAY_UP_M: f32 = 0.3;
/// The pose's head this far (m) from where it was written to be, this many poses in a row: the
/// frame's pose fights what is written. This many times within [`FIGHT_SPAN_US`]: off for good.
const FIGHT_M: f32 = 0.30;
const FIGHT_POSES: u32 = 45;
const FIGHT_TIMES: usize = 4;
const FIGHT_SPAN_US: u64 = 120_000_000;
/// How many of the values last written into the frame are remembered per bone.
const HIST: usize = 4;
/// A value found in a frame this near the game's own (per number) is the game's: nothing to
/// take out.
const SAME_EPS: f32 = 1e-6;
/// See [`STUCK_Q`].
const STUCK_MAX: u8 = 30;

// ---------------------------------------------------------------------------------------------
// Pure math (tested on any machine).
// ---------------------------------------------------------------------------------------------

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn normalized(v: Vec3) -> Option<Vec3> {
    let l = v.length();
    (l.is_finite() && l > 1e-6).then(|| v * (1.0 / l))
}

pub const QI: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn qnorm(q: [f32; 4]) -> [f32; 4] {
    let l = libm::sqrtf(q.iter().map(|v| v * v).sum());
    if l.is_finite() && l > 1e-9 {
        q.map(|v| v / l)
    } else {
        QI
    }
}

fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// `a` then `b` in `a`'s axes (an object from its parent's object and its local).
pub fn compose(a: Xform, b: Xform) -> Xform {
    Xform {
        q: qnorm(qmul(a.q, b.q)),
        t: a.t + rotate(a.q, b.t),
    }
}

/// `b` in `a`'s axes (a local from the parent's object and the bone's object).
pub fn relative(a: Xform, b: Xform) -> Xform {
    let inv = conj(a.q);
    Xform {
        q: qnorm(qmul(inv, b.q)),
        t: rotate(inv, b.t - a.t),
    }
}

/// Whether two locals differ by more than [`FEED_TURN`] / [`FEED_MOVE`]: (turn, place).
fn local_changed(a: Xform, b: Xform) -> (bool, bool) {
    (
        angle(qnorm(qmul(conj(a.q), b.q))) > FEED_TURN,
        (a.t - b.t).length() > FEED_MOVE,
    )
}

/// Whether a local read back is the one written (bit for bit, give or take rounding).
#[cfg(test)]
fn same_q(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// The shortest turn taking direction `u` to direction `v`.
pub fn from_to(u: Vec3, v: Vec3) -> [f32; 4] {
    let (Some(u), Some(v)) = (normalized(u), normalized(v)) else {
        return QI;
    };
    let d = u.dot(v);
    if d < -0.9999 {
        // Half a turn about any axis square to u.
        let axis = normalized(cross(u, Vec3::new(1.0, 0.0, 0.0)))
            .or_else(|| normalized(cross(u, Vec3::new(0.0, 1.0, 0.0))))
            .unwrap_or(Vec3::new(0.0, 0.0, 1.0));
        return [axis.x, axis.y, axis.z, 0.0];
    }
    let c = cross(u, v);
    qnorm([c.x, c.y, c.z, 1.0 + d])
}

/// The turn's angle (radians, 0 to pi).
pub fn angle(q: [f32; 4]) -> f32 {
    2.0 * libm::acosf(q[3].abs().min(1.0))
}

/// The same turn's axis, by `t` of its angle.
pub fn qpow(q: [f32; 4], t: f32) -> [f32; 4] {
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let a = angle(q);
    let s = libm::sinf(a / 2.0);
    if s.abs() < 1e-6 {
        return QI;
    }
    let axis = [q[0] / s, q[1] / s, q[2] / s];
    let h = a * t / 2.0;
    let sh = libm::sinf(h);
    qnorm([axis[0] * sh, axis[1] * sh, axis[2] * sh, libm::cosf(h)])
}

/// A rigid move of a body part: a point `x` of the game's pose goes to `to + q (x - from)`, and a
/// turn `r` to `q r`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delta {
    pub from: Vec3,
    pub to: Vec3,
    pub q: [f32; 4],
}

impl Delta {
    pub const NONE: Delta = Delta {
        from: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        to: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        q: QI,
    };

    pub fn point(&self, x: Vec3) -> Vec3 {
        self.to + rotate(self.q, x - self.from)
    }

    pub fn apply(&self, x: Xform) -> Xform {
        Xform {
            q: qnorm(qmul(self.q, x.q)),
            t: self.point(x.t),
        }
    }
}

/// One leg as the game posed it: hip, knee, foot (the ped's axes).
#[derive(Clone, Copy, Debug)]
pub struct Leg {
    pub hip: Vec3,
    pub knee: Vec3,
    pub foot: Vec3,
}

/// The body's joints as the game posed them.
#[derive(Clone, Copy, Debug)]
pub struct Joints {
    /// The spine joints from the lowest; `n_spine` of them are used.
    pub spine: [Vec3; MAX_SPINE],
    pub n_spine: usize,
    pub head: Vec3,
    pub legs: [Option<Leg>; 2],
}

/// What to do to the body.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub drop: f32,
    pub bend: f32,
    /// (0.9.111) How far the squat tips the upper body forward (radians).
    pub tip: f32,
    pub torso: Delta,
    pub spine: [Delta; MAX_SPINE],
    /// Per leg: thigh, calf, foot.
    pub legs: [[Delta; 3]; 2],
    pub legs_ok: [bool; 2],
    /// Where the head goes.
    pub head: Vec3,
}

/// A thigh or a calf shorter than this is no leg (m).
const MIN_LEG_BONE_M: f32 = 0.05;

/// The knee for a hip moved to `hip`, the foot staying: in the plane the leg had.
pub fn knee_for(leg: Leg, hip: Vec3) -> Option<Vec3> {
    let a = (leg.knee - leg.hip).length();
    let b = (leg.foot - leg.knee).length();
    // (0.9.162) A skeleton the game is changing (an arrest, seen) can have the knee and the foot
    // in one place: no leg to bend.
    if !(a > MIN_LEG_BONE_M && b > MIN_LEG_BONE_M) {
        return None;
    }
    let to_foot = leg.foot - hip;
    let c = crate::within(to_foot.length(), (a - b).abs() + 1e-3, a + b - 1e-4);
    let dir = normalized(to_foot)?;
    let line = normalized(leg.foot - leg.hip)?;
    let bent = leg.knee - leg.hip;
    let pole = bent - line * bent.dot(line);
    // (0.9.111) A leg that stands nearly straight has no bend of its own to go by (its knee
    // folded any way, sideways too, and far: a hand's width for a few centimetres down): the
    // straighter, the more the knee goes forward, a little outward. A hip that stays keeps
    // its knee.
    let ahead = normalized(Vec3::new(
        if leg.hip.x < 0.0 { -KNEE_OUT } else { KNEE_OUT },
        1.0,
        0.0,
    ))?;
    if (hip - leg.hip).length() < 1e-6 {
        return leg.knee.is_finite().then_some(leg.knee);
    }
    let share = 1.0 - ease(pole.length(), 0.0, KNEE_OWN_M);
    let pole = match normalized(pole) {
        Some(own) => own * (1.0 - share) + ahead * share,
        None => ahead,
    };
    let pole = normalized(pole - dir * pole.dot(dir)).or_else(|| {
        let f = Vec3::new(0.0, 1.0, 0.0);
        normalized(f - dir * f.dot(dir))
    })?;
    let x = (a * a - b * b + c * c) / (2.0 * c);
    let h = libm::sqrtf((a * a - x * x).max(0.0));
    let k = hip + dir * x + pole * h;
    k.is_finite().then_some(k)
}

/// The most the hips may go down with this leg keeping its foot: until the leg is folded to its
/// shortest, or, with the foot further out sideways than that (a stride), until the hip is level
/// with the foot. (Before 0.9.97 a foot that far out gave no room at all: the body sprang up at
/// every stride.)
#[cfg(test)]
fn leg_room(leg: Leg) -> f32 {
    let full = (leg.knee - leg.hip).length() + (leg.foot - leg.knee).length();
    let shortest = full * MIN_LEG_SHARE;
    let d = leg.hip - leg.foot;
    let side2 = d.x * d.x + d.y * d.y;
    (d.z - libm::sqrtf((shortest * shortest - side2).max(0.0))).max(0.0)
}

/// (0.9.111) Whether the leg keeps its foot with the hip at `hip`: not folded closer than its
/// shortest, and the hip not below the foot. (Straight down this is [`leg_room`].)
fn leg_fits(leg: Leg, hip: Vec3) -> bool {
    let full = (leg.knee - leg.hip).length() + (leg.foot - leg.knee).length();
    let shortest = full * MIN_LEG_SHARE;
    let d = hip - leg.foot;
    let side2 = d.x * d.x + d.y * d.y;
    d.z >= libm::sqrtf((shortest * shortest - side2).max(0.0))
}

/// (0.9.111) The squat that takes the head (at `head`) down by `d`: the upper body tipped
/// forward about the head, the more the further down; the move, and the tip (radians). Up
/// (`d` below zero) and for a small `d`, straight. `share` (0 to 1) of the tip: none while
/// the body walks (the frame's own pose under it), all of it standing still.
fn squat(head: Vec3, d: f32, share: f32) -> (Delta, f32) {
    let tip = SQUAT_TIP * ease(d, SQUAT_FROM_M, SQUAT_FULL_M) * share.clamp(0.0, 1.0);
    (
        Delta {
            from: head,
            to: head + Vec3::new(0.0, 0.0, -d),
            q: from_to(
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(0.0, libm::sinf(tip), libm::cosf(tip)),
            ),
        },
        tip,
    )
}

/// The spine bent so a turn about its lowest joint would take the head by `aim` (sideways and
/// forward), shared out over the joints: the joints' moves, the head's place, the whole angle.
fn bend_spine(j: &Joints, n: usize, aim: Vec3) -> ([Delta; MAX_SPINE], Vec3, f32) {
    let mut spine = [Delta::NONE; MAX_SPINE];
    let base = j.spine[0];
    let v0 = j.head - base;
    let mut whole = from_to(v0, v0 + aim);
    let mut bend = angle(whole);
    if bend > MAX_BEND {
        whole = qpow(whole, MAX_BEND / bend);
        bend = MAX_BEND;
    }
    let step = qpow(whole, 1.0 / n as f32);
    let mut q = QI;
    let mut at = base;
    for k in 0..n {
        if k > 0 {
            at = spine[k - 1].point(j.spine[k]);
        }
        q = qnorm(qmul(step, q));
        spine[k] = Delta {
            from: j.spine[k],
            to: at,
            q,
        };
    }
    (spine, spine[n - 1].point(j.head), bend)
}

/// The plan for a lean `lean` (the ped's axes, m: x right, y forward, z up) of the head from
/// where it is in `j`: down only, by at most [`MAX_DROP_M`].
#[cfg(test)]
pub fn plan(j: &Joints, lean: Vec3) -> Plan {
    let goal = Vec3::new(
        j.head.x + lean.x,
        j.head.y + lean.y,
        j.head.z + lean.z.min(0.0),
    );
    plan_to(j, goal, 0.0, MAX_DROP_M)
}

/// [`plan_with`], the squat's tip whole.
#[cfg(test)]
pub fn plan_to(j: &Joints, goal: Vec3, lo: f32, hi: f32) -> Plan {
    plan_with(j, goal, lo, hi, 1.0)
}

/// The plan that takes the head to `goal` (the ped's axes): the spine bends for sideways and
/// forward, and the whole body goes down by what is left, between `lo` (below zero: up) and
/// `hi`; `tip_share` of the squat's tip (see [`squat`]).
pub fn plan_with(j: &Joints, goal: Vec3, lo: f32, hi: f32, tip_share: f32) -> Plan {
    let n = j.n_spine.min(MAX_SPINE);
    let mut spine = [Delta::NONE; MAX_SPINE];
    // The bend: the whole turn about the lowest spine joint that takes the head the lean's way
    // sideways and forward, shared out over the joints.
    let mut bend = 0.0;
    let mut head = j.head;
    if n > 0 {
        // Shared out, the bend moves the head less than one turn at the lowest joint would: the
        // aim is corrected a few times so the head meets the lean.
        let want = Vec3::new(goal.x - j.head.x, goal.y - j.head.y, 0.0);
        let mut aim = want;
        for _ in 0..4 {
            let (d, h, b) = bend_spine(j, n, aim);
            spine = d;
            head = h;
            bend = b;
            let got = Vec3::new(h.x - j.head.x, h.y - j.head.y, 0.0);
            let miss = want - got;
            if miss.length() < 0.005 || b >= MAX_BEND - 1e-4 {
                break;
            }
            aim = aim + miss;
        }
    }
    // The crouch: what is still above where the headset says.
    let (lo, hi) = (lo.min(0.0), hi.max(0.0));
    let mut drop = if goal.z.is_finite() {
        crate::within(head.z - goal.z, lo, hi)
    } else {
        0.0
    };
    if drop > 0.0 {
        // (0.9.111) As far down as the legs have room for, the hips where the squat puts them.
        let fits = |d: f32| {
            let (t, _) = squat(head, d, tip_share);
            j.legs
                .iter()
                .flatten()
                .all(|leg| leg_fits(*leg, t.point(leg.hip)))
        };
        if !fits(drop) {
            let (mut a, mut b) = (0.0, drop);
            for _ in 0..14 {
                let m = 0.5 * (a + b);
                if fits(m) {
                    a = m;
                } else {
                    b = m;
                }
            }
            drop = a;
        }
    }
    // (0.9.111) The whole upper body goes down as a squat: tipped forward about the head, which
    // goes straight down to where the headset says; the hips go back.
    let (torso, tip) = squat(head, drop, tip_share);
    for d in spine.iter_mut().take(n) {
        d.to = torso.point(d.to);
        d.q = qnorm(qmul(torso.q, d.q));
    }
    head = torso.point(head);
    let mut legs = [[Delta::NONE; 3]; 2];
    let mut legs_ok = [false; 2];
    for (s, leg) in j.legs.iter().enumerate() {
        let Some(leg) = *leg else { continue };
        let hip = torso.point(leg.hip);
        let Some(knee) = knee_for(leg, hip) else {
            // The leg goes down with the body (the foot sinks), rather than tearing.
            legs[s] = [torso; 3];
            continue;
        };
        legs[s] = [
            Delta {
                from: leg.hip,
                to: hip,
                q: from_to(leg.knee - leg.hip, knee - hip),
            },
            Delta {
                from: leg.knee,
                to: knee,
                q: from_to(leg.foot - leg.knee, leg.foot - knee),
            },
            Delta::NONE,
        ];
        legs_ok[s] = true;
    }
    Plan {
        drop,
        bend,
        tip,
        torso,
        spine,
        legs,
        legs_ok,
        head,
    }
}

/// The plan's move for a bone of class `c`.
fn delta_of(p: &Plan, c: u8) -> Option<Delta> {
    match c {
        C_TORSO => Some(p.torso),
        c if (C_SPINE..C_SPINE + MAX_SPINE as u8).contains(&c) => {
            Some(p.spine[usize::from(c - C_SPINE)])
        }
        c if (C_LEG..C_LEG + 6).contains(&c) => {
            let k = usize::from(c - C_LEG);
            Some(p.legs[k / 3][k % 3])
        }
        _ => None,
    }
}

/// 0 below `lo`, 1 above `hi`, smooth between.
fn ease(x: f32, lo: f32, hi: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The lean that is followed: none of a small one, all of a clear one, within the limits (down
/// only). None: the game's pose stays.
pub fn soft_lean(l: Vec3) -> Option<Vec3> {
    if !l.is_finite() {
        return None;
    }
    let m = libm::sqrtf(l.x * l.x + l.y * l.y);
    let k = ease(m, DEAD_XY_M, FULL_XY_M)
        * if m > MAX_LEAN_XY_M {
            MAX_LEAN_XY_M / m
        } else {
            1.0
        };
    let d = -l.z;
    let down = (d * ease(d, DEAD_Z_M, FULL_Z_M)).clamp(0.0, MAX_DOWN_M);
    (k > 0.0 || down > 0.0).then(|| Vec3::new(l.x * k, l.y * k, -down))
}

/// A lean already worked out (the test's) kept within the limits.
fn bounded_lean(l: Vec3) -> Vec3 {
    if !l.is_finite() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    let m = libm::sqrtf(l.x * l.x + l.y * l.y);
    let k = if m > MAX_LEAN_XY_M {
        MAX_LEAN_XY_M / m
    } else {
        1.0
    };
    Vec3::new(l.x * k, l.y * k, l.z.clamp(-MAX_DOWN_M, 0.0))
}

/// `now` taken toward `want` by at most `step` (m).
pub fn approach(now: Vec3, want: Vec3, step: f32) -> Vec3 {
    let d = want - now;
    let len = d.length();
    if !len.is_finite() {
        return now;
    }
    let step = step.max(0.0);
    if len <= step {
        want
    } else {
        now + d * (step / len)
    }
}

/// How far the turn `q` tips the up axis (radians).
fn tilt(q: [f32; 4]) -> f32 {
    let up = rotate(qnorm(q), Vec3::new(0.0, 0.0, 1.0));
    libm::acosf(up.z.clamp(-1.0, 1.0))
}

/// Whether a head over a pelvis is a body standing or crouching (see [`UPRIGHT`]).
pub fn upright(head: Vec3, pelvis: Vec3) -> bool {
    let d = head - pelvis;
    let len = d.length();
    len.is_finite() && len > 0.2 && d.z > UPRIGHT * len
}

/// How far the body may go up again (the first, zero or less) and still down (the second) with
/// the pelvis at height `pelvis_z`, the kept one at `kept_z`: never above the kept pelvis, never
/// more than [`MAX_DROP_M`] below it.
pub fn drop_room(kept_z: f32, pelvis_z: f32) -> (f32, f32) {
    let below = kept_z - pelvis_z;
    if !below.is_finite() {
        return (0.0, 0.0);
    }
    (
        -below.clamp(0.0, MAX_DROP_M),
        (MAX_DROP_M - below).clamp(0.0, MAX_DROP_M),
    )
}

/// Where `v` is among the last values written (`n` written so far), bit for bit: 0 the newest.
fn hist_age<const N: usize>(h: &[[u32; N]; HIST], n: u32, v: &[u32; N]) -> Option<usize> {
    let n = n as usize;
    (0..n.min(HIST)).find(|&age| h[(n - 1 - age) % HIST] == *v)
}

/// `v` written (kept among the last values, unless it is the newest already).
fn hist_push<const N: usize>(h: &mut [[u32; N]; HIST], n: &mut u32, v: [u32; N]) {
    if *n > 0 && h[(*n as usize - 1) % HIST] == v {
        return;
    }
    h[*n as usize % HIST] = v;
    // Far from wrapping: kept a multiple of HIST away from it anyway.
    *n = if *n >= u32::MAX - 1 {
        (HIST * 2) as u32 + (*n + 1) % HIST as u32
    } else {
        *n + 1
    };
}

/// Whether `v` read back is one of the last values written (give or take `eps`).
fn hist_like<const N: usize>(h: &[[u32; N]; HIST], n: u32, v: &[f32; N], eps: f32) -> bool {
    h[..(n as usize).min(HIST)].iter().any(|e| {
        e.iter()
            .zip(v)
            .all(|(a, b)| (f32::from_bits(*a) - b).abs() < eps)
    })
}

/// Whether the numbers found (`have`, bits) are the value `v`, give or take [`SAME_EPS`] (so a
/// zero with the other sign is the same).
fn same_value<const N: usize>(have: &[u32; N], v: &[f32; N]) -> bool {
    have.iter()
        .zip(v)
        .all(|(a, b)| (f32::from_bits(*a) - b).abs() <= SAME_EPS)
}

/// Whether a turn found in the frame is nearer this module's last one (`ours`) than the game's
/// last (`game`); None while those two are too alike to tell.
fn nearer_ours(have: [f32; 4], game: [f32; 4], ours: [f32; 4]) -> Option<bool> {
    let apart = |x: [f32; 4], y: [f32; 4]| angle(qnorm(qmul(conj(x), y)));
    if apart(game, ours) < 0.05 {
        return None;
    }
    Some(apart(have, ours) < apart(have, game))
}

// ---------------------------------------------------------------------------------------------
// The skeleton (learnt in pose.rs `prepare`) and the lean (from the hook).
// ---------------------------------------------------------------------------------------------

static SKEL: AtomicUsize = AtomicUsize::new(0);
static CLASS: [AtomicU8; MAX_BONES] = [const { AtomicU8::new(C_NONE) }; MAX_BONES];
static PARENT: [AtomicU16; MAX_BONES] = [const { AtomicU16::new(u16::MAX) }; MAX_BONES];
static PRIMARY: AtomicU32 = AtomicU32::new(0);
/// Bone indices: spine joints (lowest first), head, left/right thigh, calf, foot.
static SPINE: [AtomicU16; MAX_SPINE] = [const { AtomicU16::new(u16::MAX) }; MAX_SPINE];
static N_SPINE: AtomicU32 = AtomicU32::new(0);
static HEAD: AtomicU16 = AtomicU16::new(u16::MAX);
static PELVIS: AtomicU16 = AtomicU16::new(u16::MAX);
static LEGS: [AtomicU16; 6] = [const { AtomicU16::new(u16::MAX) }; 6];
/// The primary bones, parents before children (learnt with the classes).
static ORDER: [AtomicU16; MAX_BONES] = [const { AtomicU16::new(u16::MAX) }; MAX_BONES];

/// The early feed (see the top): on; off in the third mode of the key (test without it).
static FEED_ON: AtomicBool = AtomicBool::new(true);
/// Whether the body is written into the frames of other maps too (the game's solvers' own
/// frames; `body_layers`, off: what goes in there can come back into the main frame as if it
/// were the game's).
static LAYERS_TOO: AtomicBool = AtomicBool::new(false);
/// (Test) The same, switched by the key ([`cycle`]).
static LAYERS_KEY: AtomicBool = AtomicBool::new(false);
/// (sq3, test, switched by the key) A place found as all ones in a frame (there the pose
/// function takes the bone's default from the skeleton's data, pose.rs) is written over too.
/// Until now such a place was left alone: the pelvis's is one, so its drop got into no frame,
/// and what the game draws from the frame's pose (the clothes) stayed at standing height.
static EMPTY_TOO: AtomicBool = AtomicBool::new(false);
/// (sq3, test) With it, the place's fourth value is written as well (a live place's).
static EMPTY_W: AtomicBool = AtomicBool::new(false);
/// (sq3) The key's round ([`cycle`]).
static KEY_STEP: AtomicU8 = AtomicU8::new(0);
/// (sq6) Where this module's values are NOT written while the body follows (real10: what the
/// game does with each frame). Bits: 1 the main contexts before the animated one of a pose
/// (their frame holds the last pose's result), 2 the other maps' frames (the animation layers
/// the game blends into the main frame), 4 the main contexts after the animated one on a frame
/// that is not the animated context's (the game makes them from the animated frame), 8 (sq7)
/// those on the animated context's own frame (real11: the game takes the offset it keeps off
/// the root's place IN that frame, two contexts after the animated one; what is written there
/// goes into the game's next offset). 0: written everywhere, as before sq6; 15: only at the
/// animated context.
/// (sq7r) 15 from the load on: what is written anywhere else comes back as if it were the
/// game's own (Axel's headset session of 2026-12-13: the body broke little by little walking).
static WHERE: AtomicU8 = AtomicU8::new(15);
/// (sq7) The main contexts after the animated one on its own frame.
static F_SAME: AtomicU32 = AtomicU32::new(0);
/// (sq6) The frame of the last animated context; the contexts before the animated one, those
/// on another frame, and the contexts left alone (main ones, other maps').
static ANIM_FRAME: AtomicUsize = AtomicUsize::new(0);
static F_PRE: AtomicU32 = AtomicU32::new(0);
static F_ELSEWHERE: AtomicU32 = AtomicU32::new(0);
static F_LEFT: AtomicU32 = AtomicU32::new(0);
static F_LEFT_LAYERS: AtomicU32 = AtomicU32::new(0);
/// (sq6) Bursts are taken with the root's part off too, once the key was used.
static BURST_PLAIN: AtomicBool = AtomicBool::new(false);
/// (sq6) Whether the ped walked at the last pose (a burst begins where it begins to).
static BURST_WALKED: AtomicBool = AtomicBool::new(false);
/// (sq6) The frames a burst saw, in the order first seen.
static BURST_FRAMES: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
/// (sq3) A bone's default place below its parent (the skeleton's data), and whether it was read.
static REST_T: [[AtomicU32; 3]; MAX_BONES] =
    [const { [const { AtomicU32::new(0) }; 3] }; MAX_BONES];
static REST_OK: [AtomicBool; MAX_BONES] = [const { AtomicBool::new(false) }; MAX_BONES];
/// (sq4) The root the pelvis hangs from (u16::MAX: none such), the test's switch (the root is
/// left alone, as before sq4), the poses in which the root carried the pelvis's move, how far
/// (the last, the most), and the poses in which its local did not read as its object.
static ROOT: AtomicU16 = AtomicU16::new(u16::MAX);
static ROOT_OFF: AtomicBool = AtomicBool::new(false);
static N_ROOT: AtomicU32 = AtomicU32::new(0);
static ROOT_LAST: AtomicU32 = AtomicU32::new(0);
static ROOT_MOST: AtomicU32 = AtomicU32::new(0);
static ROOT_MISFIT: AtomicU32 = AtomicU32::new(0);
/// (sq5) While the root's place is written into the frames, the root's place found in a frame
/// is not the game's own (real9b: it answers to what was written before). The game's own is
/// worked out instead: its pose is put where its lowest foot is at the height the lowest foot
/// had in a pose of the game's own taken with no root write near ([`ROOT_REF`]: the root's x
/// and y there, and that height), the test's switch (no such estimate, as sq4), when the root's
/// place was last written into a frame (0: never), the estimate of the last pose (for taking
/// this module's value out of a frame), and the counts for the report.
static ROOT_EST_OFF: AtomicBool = AtomicBool::new(true);
static ROOT_REF: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static ROOT_REF_OK: AtomicBool = AtomicBool::new(false);
static ROOT_WROTE_US: AtomicU64 = AtomicU64::new(0);
static ROOT_EST: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static ROOT_EST_OK: AtomicBool = AtomicBool::new(false);
static N_EST: AtomicU32 = AtomicU32::new(0);
static EST_LAST: AtomicU32 = AtomicU32::new(0);
static EST_MOST: AtomicU32 = AtomicU32::new(0);
static N_REF: AtomicU32 = AtomicU32::new(0);
static N_REF_ODD: AtomicU32 = AtomicU32::new(0);
static N_KEPT_FIX: AtomicU32 = AtomicU32::new(0);
static KEPT_FIX_LAST: AtomicU32 = AtomicU32::new(0);
static KEPT_FIX_MOST: AtomicU32 = AtomicU32::new(0);
/// (sq5) For this long after a root write a pose's root is not trusted; a reference far from
/// the one before is only taken after the longer time.
const ROOT_DIRTY_US: u64 = 10_000_000;
const ROOT_REF_NEAR_M: f32 = 0.10;
const ROOT_REF_LONG_US: u64 = 60_000_000;
/// (sq5) The bones below the root (only while [`BUSY`] is held).
static mut UNDER: [bool; MAX_BONES] = [false; MAX_BONES];
/// (sq5) The burst: a row a pose call, from [`BURST_GEN0`] on. The contexts before the pose
/// (how many; then for each the root's place z found and flags: 1 main, 2 animated, 4 this
/// module's value, 8 an older one of its, 16 written over, 64 all ones, 128 odd, the top byte
/// of the fourth value << 8), then the pose's root z after the pose function, the z wanted,
/// the game's root z as recovered, its lowest foot, the estimate, how far down, flags, and
/// whether the pose ran. 0 none / 1 recording / 2 to be shown.
const BURST_POSES: usize = 72;
const BURST_CTX: usize = 12;
const BURST_P: usize = 1 + 2 * BURST_CTX;
const BURST_W: usize = BURST_P + 8;
static BURST: [[AtomicU32; BURST_W]; BURST_POSES] =
    [const { [const { AtomicU32::new(0) }; BURST_W] }; BURST_POSES];
static BURST_STATE: AtomicU8 = AtomicU8::new(0);
static BURST_GEN0: AtomicU32 = AtomicU32::new(0);
static BURST_AT: AtomicU64 = AtomicU64::new(0);
static BURST_DONE: AtomicU32 = AtomicU32::new(0);
static BURST_SHOWN: AtomicU32 = AtomicU32::new(0);
const BURST_EVERY_US: u64 = 20_000_000;
const BURST_MAX: u32 = 8;
const BURST_ROWS_A_NOTE: usize = 72;

/// (sq5) The lower of the two feet (z) where `at` gives a bone's place; none: no two legs.
fn lowest_foot(at: impl Fn(usize) -> Vec3, primary: usize) -> Option<f32> {
    let l = usize::from(LEGS[2].load(Ordering::Relaxed));
    let r = usize::from(LEGS[5].load(Ordering::Relaxed));
    if l >= primary || r >= primary {
        return None;
    }
    let (a, b) = (at(l).z, at(r).z);
    (a.is_finite() && b.is_finite()).then(|| a.min(b))
}

/// (sq5) Whether the root's place was written into a frame a short while ago.
fn root_dirty(now_us: u64) -> bool {
    let wrote = ROOT_WROTE_US.load(Ordering::Relaxed);
    wrote != 0 && now_us.saturating_sub(wrote) < ROOT_DIRTY_US
}

/// (sq5) How far up a pose with its lowest foot at `foot_z` has to go to be the game's own:
/// nothing where no root write is near (or there is no reference, or the test leaves the
/// estimate out).
fn root_dz(foot_z: Option<f32>, now_us: u64) -> f32 {
    match foot_z {
        Some(fz)
            if root_dirty(now_us)
                && ROOT_REF_OK.load(Ordering::Relaxed)
                && !ROOT_EST_OFF.load(Ordering::Relaxed) =>
        {
            let dz = f32::from_bits(ROOT_REF[2].load(Ordering::Relaxed)) - fz;
            if dz.is_finite() {
                dz
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

/// (sq5) A pose of the game's own with no root write near: the reference is taken from it (the
/// root's x and y, the lowest foot's height). One far from the reference before is taken only
/// when the root was never written, or long ago.
fn root_ref_take(foot_z: Option<f32>, root_t: Vec3, now_us: u64) {
    let Some(fz) = foot_z else {
        return;
    };
    if root_dirty(now_us) || !root_t.is_finite() {
        return;
    }
    let wrote = ROOT_WROTE_US.load(Ordering::Relaxed);
    let have = ROOT_REF_OK.load(Ordering::Relaxed);
    let near =
        !have || (fz - f32::from_bits(ROOT_REF[2].load(Ordering::Relaxed))).abs() < ROOT_REF_NEAR_M;
    if wrote == 0 || near || now_us.saturating_sub(wrote) > ROOT_REF_LONG_US {
        for (w, v) in ROOT_REF.iter().zip([root_t.x, root_t.y, fz]) {
            w.store(v.to_bits(), Ordering::Relaxed);
        }
        ROOT_REF_OK.store(true, Ordering::Relaxed);
        N_REF.fetch_add(1, Ordering::Relaxed);
    } else {
        N_REF_ODD.fetch_add(1, Ordering::Relaxed);
    }
}

/// (sq5) The burst's row of pose call `gen` (none: no burst is being recorded, or not there).
fn burst_row(gen: u32) -> Option<&'static [AtomicU32; BURST_W]> {
    if BURST_STATE.load(Ordering::Relaxed) != 1 {
        return None;
    }
    let row = gen.wrapping_sub(BURST_GEN0.load(Ordering::Relaxed)) as usize;
    BURST.get(row)
}

/// (sq5) One context's entry of the burst: the root's place slot as found. Returns the flags'
/// cell (for "written over").
///
/// # Safety
/// `frame` and `map` are what the game just set the context up with; [`BUSY`] is held.
unsafe fn burst_context(
    frame: usize,
    map: usize,
    main: bool,
    animated: bool,
) -> Option<&'static AtomicU32> {
    let root = usize::from(ROOT.load(Ordering::Relaxed));
    if root >= MAX_BONES {
        return None;
    }
    let row = burst_row(GEN.load(Ordering::Relaxed))?;
    let j = row[0].fetch_add(1, Ordering::Relaxed) as usize;
    if j >= BURST_CTX {
        return None;
    }
    let at = frame + usize::from(rd::<u16>(map + root * FRAME_ENTRY) & 0x7FFF) * 4;
    let mut flags = u32::from(main) | (u32::from(animated) << 1);
    let mut z = f32::NAN;
    if at & 15 == 0 {
        let have: [u32; 3] = [rd(at), rd(at + 4), rd(at + 8)];
        if have == [u32::MAX; 3] {
            flags |= 64;
        } else {
            z = f32::from_bits(have[2]);
            let hist_t = &*core::ptr::addr_of!(HIST_T);
            let hist_tn = &*core::ptr::addr_of!(HIST_TN);
            match hist_age(&hist_t[root], hist_tn[root], &have) {
                Some(0) => flags |= 4,
                Some(_) => flags |= 4 | 8,
                None => {}
            }
        }
        flags |= (rd::<u32>(at + 12) >> 24) << 8;
    } else {
        flags |= 128;
    }
    // (sq6) The left thigh's turn as found (bits 16-18: 1 this module's last, 2 an older one of
    // its, 3 another value, 4 all ones, 5 odd), and which frame (bits 20-23).
    let thigh = usize::from(LEGS[0].load(Ordering::Relaxed));
    if thigh < MAX_BONES {
        let at = frame + usize::from(rd::<u16>(map + thigh * FRAME_ENTRY + 2) & 0x7FFF) * 4;
        let kind = if at & 15 != 0 {
            5
        } else {
            let have: [u32; 4] = [rd(at), rd(at + 4), rd(at + 8), rd(at + 12)];
            if have == [u32::MAX; 4] {
                4
            } else {
                let hist_q = &*core::ptr::addr_of!(HIST_Q);
                let hist_qn = &*core::ptr::addr_of!(HIST_QN);
                match hist_age(&hist_q[thigh], hist_qn[thigh], &have) {
                    Some(0) => 1,
                    Some(_) => 2,
                    None => 3,
                }
            }
        };
        flags |= kind << 16;
    }
    let mut id = 15u32;
    for (k, a) in BURST_FRAMES.iter().enumerate() {
        let have = a.load(Ordering::Relaxed);
        if have == frame {
            id = k as u32;
            break;
        }
        if have == 0 {
            a.store(frame, Ordering::Relaxed);
            id = k as u32;
            break;
        }
    }
    flags |= id << 20;
    row[1 + 2 * j].store(z.to_bits(), Ordering::Relaxed);
    row[2 + 2 * j].store(flags, Ordering::Relaxed);
    Some(&row[2 + 2 * j])
}

/// (sq5) A burst begins with the next pose call.
fn burst_start(gen: u32, now_us: u64) {
    let nan = f32::NAN.to_bits();
    for row in BURST.iter() {
        for (k, a) in row.iter().enumerate() {
            a.store(
                if (BURST_P..BURST_P + 6).contains(&k) {
                    nan
                } else {
                    0
                },
                Ordering::Relaxed,
            );
        }
    }
    for a in BURST_FRAMES.iter() {
        a.store(0, Ordering::Relaxed);
    }
    BURST_GEN0.store(gen.wrapping_add(1), Ordering::Relaxed);
    BURST_AT.store(now_us, Ordering::Relaxed);
    BURST_SHOWN.store(0, Ordering::Relaxed);
    BURST_DONE.fetch_add(1, Ordering::Relaxed);
    BURST_STATE.store(1, Ordering::Release);
}

/// (sq5) The burst, for the report: some rows a time, until all were shown.
fn burst_note() -> String {
    if BURST_STATE.load(Ordering::Acquire) != 2 {
        return String::new();
    }
    let mm = |bits: u32| {
        let v = f32::from_bits(bits);
        if v.is_finite() {
            format!("{}", libm::roundf(v * 1000.0) as i32)
        } else {
            String::from("-")
        }
    };
    let from = BURST_SHOWN.load(Ordering::Relaxed) as usize;
    let to = (from + BURST_ROWS_A_NOTE).min(BURST_POSES);
    let mut s = format!(
        "; root burst {} rows {}-{} (pose calls from {}; a row a pose: the contexts before it, each m main or l another map, a animated, which frame (0, 1, ..: the order first seen; f: more than 8), the buffer's mark, the root's place z found in mm, then o this module's last value / p an older one of its / g another value / e all ones / x odd, w written over, n the context left alone, then after a slash the left thigh's turn found the same way; then p the pose's root z after, w the z wanted, b the game's root z as recovered, f its lowest foot's z, e the root z estimated, d down, then flags 1 on 2 following 4 fed 8 estimated 16 walking 32 clean 64 stopped 128 kept 256 the root's part on):",
        BURST_DONE.load(Ordering::Relaxed),
        from,
        to,
        BURST_GEN0.load(Ordering::Relaxed),
    );
    for (k, row) in BURST.iter().enumerate().take(to).skip(from) {
        let u = |i: usize| row[i].load(Ordering::Relaxed);
        if u(0) == 0 && u(BURST_P + 7) == 0 {
            continue;
        }
        s.push_str(&format!(" #{k}"));
        for j in 0..(u(0) as usize).min(BURST_CTX) {
            let fl = u(2 + 2 * j);
            s.push_str(&format!(
                " {}{}{:x}{:02x}:{}{}{}{}/{}",
                if fl & 1 != 0 { "m" } else { "l" },
                if fl & 2 != 0 { "a" } else { "" },
                (fl >> 20) & 0xf,
                (fl >> 8) & 0xff,
                mm(u(1 + 2 * j)),
                if fl & 64 != 0 {
                    "e"
                } else if fl & 128 != 0 {
                    "x"
                } else if fl & 8 != 0 {
                    "p"
                } else if fl & 4 != 0 {
                    "o"
                } else {
                    "g"
                },
                if fl & 16 != 0 { "w" } else { "" },
                if fl & 32 != 0 { "n" } else { "" },
                match (fl >> 16) & 7 {
                    1 => "o",
                    2 => "p",
                    3 => "g",
                    4 => "e",
                    5 => "x",
                    _ => "",
                },
            ));
        }
        if u(0) as usize > BURST_CTX {
            s.push_str(&format!(" (+{})", u(0) as usize - BURST_CTX));
        }
        if u(BURST_P + 7) != 0 {
            s.push_str(&format!(
                " | p{} w{} b{} f{} e{} d{} {}",
                mm(u(BURST_P)),
                mm(u(BURST_P + 1)),
                mm(u(BURST_P + 2)),
                mm(u(BURST_P + 3)),
                mm(u(BURST_P + 4)),
                mm(u(BURST_P + 5)),
                u(BURST_P + 6),
            ));
        } else {
            s.push_str(" | no pose");
        }
        s.push(';');
    }
    if to >= BURST_POSES {
        BURST_STATE.store(0, Ordering::Release);
    } else {
        BURST_SHOWN.store(to as u32, Ordering::Relaxed);
    }
    s
}
/// (sq3) Places of all ones written over, and all ones put back.
static F_EMPTY_WROTE: AtomicU32 = AtomicU32::new(0);
static F_EMPTY_BACK: AtomicU32 = AtomicU32::new(0);
/// (sq3) Places of all ones left alone because another primary bone has the same slot.
static F_EMPTY_SHARED: AtomicU32 = AtomicU32::new(0);
/// (sq3) The pelvis's place after the pose function, in the poses that came after its place
/// went into a main frame: this module's (within 2 cm), or not, and how far the last one was
/// (m); and, in the other poses, the most the pose's place was from the default (m).
static P_KEPT: AtomicU32 = AtomicU32::new(0);
static P_LOST: AtomicU32 = AtomicU32::new(0);
static P_LAST_OFF: AtomicU32 = AtomicU32::new(0);
static P_REST_OFF: AtomicU32 = AtomicU32::new(0);
static P_REST_N: AtomicU32 = AtomicU32::new(0);
/// (sq3) One look at where the places of the pelvis's parent, the pelvis and the lowest spine
/// joint are in the frames of the contexts between two poses (asked for deep in a crouch):
/// a row a context (what it is; then per bone the two slot indices, the four values found,
/// and what they are), how many contexts there were, 0 nothing / 1 looking / 2 to be shown,
/// when it was last asked for, how many primary bones have the pelvis's place slot, how far
/// down the body was, the pelvis's place wanted and the three bones' places after the pose.
const DUMP_CTX: usize = 12;
const DUMP_W: usize = 19;
static DUMP: [[AtomicU32; DUMP_W]; DUMP_CTX] =
    [const { [const { AtomicU32::new(0) }; DUMP_W] }; DUMP_CTX];
static DUMP_N: AtomicU32 = AtomicU32::new(0);
static DUMP_STATE: AtomicU8 = AtomicU8::new(0);
static DUMP_AT: AtomicU64 = AtomicU64::new(0);
static DUMP_SHARED: AtomicU32 = AtomicU32::new(0);
static DUMP_DOWN: AtomicU32 = AtomicU32::new(0);
static DUMP_WANT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static DUMP_POSE: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
const DUMP_EVERY_US: u64 = 8_000_000;
const DUMP_DOWN_M: f32 = 0.30;

/// (sq3) A bone's default place below its parent, if it was read.
fn rest_of(b: usize) -> Option<Vec3> {
    (b < MAX_BONES && REST_OK[b].load(Ordering::Relaxed)).then(|| {
        let v = |k: usize| f32::from_bits(REST_T[b][k].load(Ordering::Relaxed));
        Vec3::new(v(0), v(1), v(2))
    })
}

/// (sq3) One context's row of the look ([`DUMP`]).
///
/// # Safety
/// `frame` and `map` are what the game just set the context up with.
unsafe fn dump_context(frame: usize, map: usize, main: bool, animated: bool, feeding: bool) {
    let k = DUMP_N.fetch_add(1, Ordering::Relaxed) as usize;
    if k >= DUMP_CTX {
        return;
    }
    let row = &DUMP[k];
    row[0].store(
        u32::from(main) | (u32::from(animated) << 1) | (u32::from(feeding) << 2),
        Ordering::Relaxed,
    );
    let pelvis = usize::from(PELVIS.load(Ordering::Relaxed));
    let bones = [
        usize::from(PARENT[pelvis.min(MAX_BONES - 1)].load(Ordering::Relaxed)),
        pelvis,
        usize::from(SPINE[0].load(Ordering::Relaxed)),
    ];
    for (s, b) in bones.iter().enumerate() {
        let o = 1 + 6 * s;
        if *b >= MAX_BONES {
            row[o].store(u32::MAX, Ordering::Relaxed);
            row[o + 5].store(0, Ordering::Relaxed);
            continue;
        }
        let entry = map + b * FRAME_ENTRY;
        let (ti, ri) = (rd::<u16>(entry), rd::<u16>(entry + 2));
        row[o].store(u32::from(ti) | (u32::from(ri) << 16), Ordering::Relaxed);
        let at = frame + usize::from(ti & 0x7FFF) * 4;
        let mut state = 0u32;
        if at & 15 == 0 {
            let have: [u32; 4] = [rd(at), rd(at + 4), rd(at + 8), rd(at + 12)];
            for (i, v) in have.iter().enumerate() {
                row[o + 1 + i].store(*v, Ordering::Relaxed);
            }
            state = if have[..3] == [u32::MAX; 3] { 1 } else { 2 };
        }
        row[o + 5].store(state, Ordering::Relaxed);
    }
    if k == 0 && pelvis < MAX_BONES {
        let mine = rd::<u16>(map + pelvis * FRAME_ENTRY) & 0x7FFF;
        let primary = (PRIMARY.load(Ordering::Relaxed) as usize).min(MAX_BONES);
        let same = (0..primary)
            .filter(|b| rd::<u16>(map + b * FRAME_ENTRY) & 0x7FFF == mine)
            .count();
        DUMP_SHARED.store(same as u32, Ordering::Relaxed);
    }
}

/// (sq3) The look, for the report (once).
fn dump_note() -> String {
    if DUMP_STATE.load(Ordering::Acquire) != 2 {
        return String::new();
    }
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let v3 = |a: &[AtomicU32]| format!("({:.3},{:.3},{:.3})", f(&a[0]), f(&a[1]), f(&a[2]));
    let n = DUMP_N.load(Ordering::Relaxed) as usize;
    let pelvis = usize::from(PELVIS.load(Ordering::Relaxed));
    let mut s = format!(
        "; place slots, {:.2} m down (the root's place wanted {}, the pelvis's default {}, {} primary bones have the pelvis's place slot; {} contexts, each: m main a animated f feeding, then parent | pelvis | lowest spine joint as place-slot/turn-slot = the place found and its fourth value):",
        f(&DUMP_DOWN),
        v3(&DUMP_WANT),
        match rest_of(pelvis) {
            Some(r) => format!("({:.3},{:.3},{:.3})", r.x, r.y, r.z),
            None => String::from("not read"),
        },
        DUMP_SHARED.load(Ordering::Relaxed),
        n,
    );
    for (k, row) in DUMP.iter().enumerate().take(n.min(DUMP_CTX)) {
        let u = |i: usize| row[i].load(Ordering::Relaxed);
        s.push_str(&format!(
            " {}{}{}{}:",
            k + 1,
            if u(0) & 1 != 0 { "m" } else { "-" },
            if u(0) & 2 != 0 { "a" } else { "-" },
            if u(0) & 4 != 0 { "f" } else { "-" },
        ));
        for b in 0..3 {
            let o = 1 + 6 * b;
            if b > 0 {
                s.push_str(" |");
            }
            if u(o) == u32::MAX {
                s.push_str(" none");
                continue;
            }
            s.push_str(&format!(" {:04x}/{:04x}=", u(o) & 0xffff, u(o) >> 16));
            match u(o + 5) {
                1 => s.push_str("ones"),
                2 => s.push_str(&format!(
                    "({:.3},{:.3},{:.3})",
                    f32::from_bits(u(o + 1)),
                    f32::from_bits(u(o + 2)),
                    f32::from_bits(u(o + 3)),
                )),
                _ => s.push_str("odd"),
            }
            if u(o + 5) != 0 {
                s.push_str(&format!(" {:08x}", u(o + 4)));
            }
        }
        s.push(';');
    }
    s.push_str(&format!(
        " the pose after them gave the places: parent {}, pelvis {}, lowest spine joint {}",
        v3(&DUMP_POSE[0..3]),
        v3(&DUMP_POSE[3..6]),
        v3(&DUMP_POSE[6..9]),
    ));
    DUMP_STATE.store(0, Ordering::Release);
    s
}

/// Whether the body is written into the frames of the other bone maps too.
fn layers() -> bool {
    LAYERS_TOO.load(Ordering::Relaxed) || LAYERS_KEY.load(Ordering::Relaxed)
}
/// What [`feed_frame`] does now: nothing.
const DO_NOTHING: u8 = 0;
/// The body ([`FEED`]) is written into the frame.
const DO_FEED: u8 = 1;
/// The body stopped following: this module's own values still found in a frame are taken out
/// (the game's put back).
const DO_RESTORE: u8 = 2;
static FEED_DO: AtomicU8 = AtomicU8::new(DO_NOTHING);
/// How many bones [`FEED`] holds (0: none; read without the lock first).
static FEED_N: AtomicU32 = AtomicU32::new(0);
/// Counts each pose call of the player's body; the game's values taken from the frame are marked
/// with it ([`GEN_Q`]): one for each bone between two pose calls.
static GEN: AtomicU32 = AtomicU32::new(1);
/// The pose call count at the last write into a main frame.
static FED_GEN: AtomicU32 = AtomicU32::new(0);
/// The main frames' contexts since the last pose call.
static ORDER_NOW: AtomicU32 = AtomicU32::new(0);
/// The pose call count at the last main context the caller said was the one whose frame holds
/// the game's own animation (pose.rs `ANIMATED_STAGE_RVA`), and how many of those there were.
static ANIM_GEN: AtomicU32 = AtomicU32::new(0);
static F_ANIM: AtomicU32 = AtomicU32::new(0);
/// When a frame was last given a value of this module, or had one taken out.
static LAST_TOUCH_US: AtomicU64 = AtomicU64::new(0);
/// The body is the game's until then.
static PAUSE_UNTIL: AtomicU64 = AtomicU64::new(0);
/// The skeleton was learnt again and is another: what is kept is dropped at the next pose.
static RESET: AtomicBool = AtomicBool::new(false);
/// The body stopped following for good (the pose kept coming back far from what was written).
static GAVE_UP: AtomicBool = AtomicBool::new(false);
static F_CONTEXTS: AtomicU32 = AtomicU32::new(0);
static F_WROTE: AtomicU32 = AtomicU32::new(0);
static F_ALREADY: AtomicU32 = AtomicU32::new(0);
static F_EMPTY: AtomicU32 = AtomicU32::new(0);
static F_ODD: AtomicU32 = AtomicU32::new(0);
/// Contexts of other maps: written, and left alone (with this module's values seen there, and
/// other values).
static F_LAYERS: AtomicU32 = AtomicU32::new(0);
static F_OTHER: AtomicU32 = AtomicU32::new(0);
static O_OWN: AtomicU32 = AtomicU32::new(0);
static O_ELSE: AtomicU32 = AtomicU32::new(0);
static F_BUSY: AtomicU32 = AtomicU32::new(0);
static F_TOOK: AtomicU32 = AtomicU32::new(0);
static F_LOST: AtomicU32 = AtomicU32::new(0);
static F_RECOVERED: AtomicU32 = AtomicU32::new(0);
static F_BONES: AtomicU32 = AtomicU32::new(0);
static F_OVER: AtomicU32 = AtomicU32::new(0);
/// In the main frames: the game's own value taken; this module's newest value found, an older
/// one; a value that is neither, after the game's was taken already; values taken out again.
static F_FRESH: AtomicU32 = AtomicU32::new(0);
static F_STALE: AtomicU32 = AtomicU32::new(0);
static F_OLDER: AtomicU32 = AtomicU32::new(0);
static F_LATE: AtomicU32 = AtomicU32::new(0);
static F_RESTORED: AtomicU32 = AtomicU32::new(0);
/// Bones whose written values were forgotten (see [`STUCK_Q`]).
static F_UNSTUCK: AtomicU32 = AtomicU32::new(0);
/// Of the game's values taken: nearer this module's last value than the game's last, and not
/// (only where those two were apart enough to tell).
static F_NEAR_OURS: AtomicU32 = AtomicU32::new(0);
static F_NEAR_GAME: AtomicU32 = AtomicU32::new(0);
/// What the turns found in the main frames were, by the context's place since the pose call
/// (the first [`ORDERS`]): there already, this module's newest, an older one of its, the game's
/// (taken), another after that.
const ORDERS: usize = 8;
const K_ALREADY: usize = 0;
const K_OWN: usize = 1;
const K_OLDER: usize = 2;
const K_FRESH: usize = 3;
const K_LATE: usize = 4;
static BY_ORDER: [[AtomicU32; 5]; ORDERS] = [const { [const { AtomicU32::new(0) }; 5] }; ORDERS];
/// Poses while following that came after a write into a main frame, and with none.
static POSES_FED: AtomicU32 = AtomicU32::new(0);
static POSES_UNFED: AtomicU32 = AtomicU32::new(0);
/// The body began to follow; of those on a stance kept from before; poses a lean waited for a
/// pose of the game's own; the game took the body away (tipped, moved); the pose fought.
static N_STARTS: AtomicU32 = AtomicU32::new(0);
static N_REUSED: AtomicU32 = AtomicU32::new(0);
static N_WAITED: AtomicU32 = AtomicU32::new(0);
static N_TIPPED: AtomicU32 = AtomicU32::new(0);
/// 0.9.169: the last poses that looked taken away by the game, for the report: the frame's
/// pelvis from the kept one, how far it is tipped, the frame's root, the pose's own pelvis from
/// the kept one, whether the root was the estimate, standing still, and this module's values.
const AWAY_N: usize = 8;
static AWAY: [[AtomicU32; 12]; AWAY_N] = [const { [const { AtomicU32::new(0) }; 12] }; AWAY_N];
static AWAY_COUNT: AtomicU32 = AtomicU32::new(0);

fn away_note() -> String {
    let n = AWAY_COUNT.load(Ordering::Acquire);
    let mut s = String::from("; away poses (pelvis off the kept; tipped; root; the pose's pelvis off; estimated/still/fed; took/lost):");
    for k in n.saturating_sub(AWAY_N as u32)..n {
        let u = |i: usize| AWAY[k as usize % AWAY_N][i].load(Ordering::Relaxed);
        let f = |i: usize| f32::from_bits(u(i));
        s.push_str(&format!(
            " ({:.2},{:.2},{:.2}) {:.0} ({:.2},{:.2},{:.2}) ({:.2},{:.2},{:.2}) {:03b} {}/{};",
            f(0),
            f(1),
            f(2),
            f(3).to_degrees(),
            f(4),
            f(5),
            f(6),
            f(7),
            f(8),
            f(9),
            u(10),
            u(11) & 0xffff,
            u(11) >> 16,
        ));
    }
    s
}
static N_AWAY: AtomicU32 = AtomicU32::new(0);
static N_FIGHTS: AtomicU32 = AtomicU32::new(0);
/// Poses of the game's own that were no stance (the body lying or falling).
static N_LYING: AtomicU32 = AtomicU32::new(0);
/// For the report: 0 the game's pose, 1 following, 2 handing back; the lean applied; the kept
/// head's height; the furthest the game's head was from the kept one while following, and the
/// lowest the game's pelvis was under the kept one.
static NOW_STATE: AtomicU8 = AtomicU8::new(0);
/// (escala1) Posed this much lower than the game's own (m), the body's feet are not the
/// character's standing ones (lead.rs measures the character from them).
pub const POSED_DOWN_M: f32 = 0.03;

/// (escala1) This mod poses the body lower than the game would (the player crouches).
pub fn posed_down() -> bool {
    NOW_STATE.load(Ordering::Relaxed) == 1
        && f32::from_bits(LAST_DROP.load(Ordering::Relaxed)) > POSED_DOWN_M
}

/// (escala2) Bent this much (radians) by this mod, the body is not standing as the game has it.
pub const POSED_BENT_RAD: f32 = 0.17;

/// (escala2) This mod poses the body away from the game's own: lowered or bent (the player
/// crouches or leans). The head bone then follows the player, so it says nothing about the
/// game's stance (lib.rs does not take the eye point anew from it then).
pub fn posed_away() -> bool {
    posed_down()
        || (NOW_STATE.load(Ordering::Relaxed) == 1
            && f32::from_bits(LAST_BEND.load(Ordering::Relaxed)).abs() > POSED_BENT_RAD)
}
static NOW_APPLIED: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static NOW_KEPT_Z: AtomicU32 = AtomicU32::new(0);
static MAX_GAME_OFF: AtomicU32 = AtomicU32::new(0);
static MAX_GAME_LOW: AtomicU32 = AtomicU32::new(0);
/// The furthest a pose that started from what was written had its head from where it was
/// written to be (m).
static MAX_POSE_OFF: AtomicU32 = AtomicU32::new(0);
/// Poses in a row where the frame was written and none of it was kept by the pose function: at
/// [`FEED_GIVE_UP`] the feed goes off by itself (the clothes then do not follow the body).
static F_MISSES_IN_ROW: AtomicU32 = AtomicU32::new(0);
static F_GAVE_UP: AtomicBool = AtomicBool::new(false);
const FEED_GIVE_UP: u32 = 30;
/// A pose counts as "nothing kept" only when at least this many bones came back as neither the
/// game's nor this module's (0.9.98: one or two bones the game adjusts late, when little is
/// written, are no sign that the pose function does not start from the frame).
const FEED_MISS_BONES: u32 = 3;
/// The pose call at which the feed gave up (0: it did not), and the bones lost in that pose.
static F_GAVE_AT: AtomicU32 = AtomicU32::new(0);
static F_GAVE_LOST: AtomicU32 = AtomicU32::new(0);
/// Per bone (0.9.98, for the report): poses that kept this module's value, poses that showed
/// another; of those, the value found was the game's own (within [`LOST_NEAR`]), or near one of
/// this module's; and the last such value's distance from this module's nearest and from the
/// game's (radians for a turn, metres for a place).
const LOST_NEAR: f32 = 0.02;
static B_TOOK: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];
static B_LOST: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];
static B_LOST_GAME: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];
static B_LOST_OWN: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];
static B_LAST_OWN: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];
static B_LAST_GAME: [AtomicU32; MAX_BONES] = [const { AtomicU32::new(0) }; MAX_BONES];

/// 0.9.102: a trace for the report, one pose a second of the last [`TRACE_N`] s: what was asked,
/// what was written, and what the pose function made of the last write. A row: the second, the
/// state and its flags, the lean given (3), the lean applied (3), the head written from the kept
/// one (3), how far that is from the lean given, how far the pose left the head, the pelvis, the
/// knees and the feet from where the last pose wrote them (6), down, bend, kept | lost << 16.
const TRACE_N: usize = 40;
const TRACE_W: usize = 30;
static TRACE: [[AtomicU32; TRACE_W]; TRACE_N] =
    [const { [const { AtomicU32::new(0) }; TRACE_W] }; TRACE_N];
/// The samples taken, the second of the last one, and how many the report has shown.
static TRACE_COUNT: AtomicU32 = AtomicU32::new(0);
static TRACE_SEC: AtomicU64 = AtomicU64::new(u64::MAX);
static TRACE_SHOWN: AtomicU32 = AtomicU32::new(0);
/// For the trace: the pose call count at the last sample.
static TRACE_GEN: AtomicU32 = AtomicU32::new(0);
/// 0.9.104: the frame's upper body (the head from the pelvis) further than this from the kept
/// stance's is not a pose to plan from (a blend from this module's own values, another pose of
/// the game's altogether): the spine's turns are then taken from the kept stance, until the
/// frame's shape is this near again.
const SHAPE_MAX_M: f32 = 0.20;
const SHAPE_BACK_M: f32 = 0.10;
static N_SHAPE: AtomicU32 = AtomicU32::new(0);
static MAX_SHAPE_OFF: AtomicU32 = AtomicU32::new(0);
/// 0.9.109: the ped's speed (m/s) from which it walks, and below which it stands again; how
/// long the plan's base takes to go over from the frame's pose to the kept stance and back (s).
const WALK_ON_MPS: f32 = 0.35;
const WALK_OFF_MPS: f32 = 0.20;
const STILL_BLEND_S: f32 = 0.25;
/// The stance's bones: the pelvis, the spine joints, the legs' three joints each.
const N_STANCE: usize = 1 + MAX_SPINE + 6;
/// The ped's speed from the hook, and when (0: none given).
static SPEED: AtomicU32 = AtomicU32::new(0);
static SPEED_AT: AtomicU64 = AtomicU64::new(0);
/// Poses planned from the kept stance (wholly or in part), and how much of it now.
static N_STILL: AtomicU32 = AtomicU32::new(0);
/// 0.9.111: since when the ped stands still (0: it does not, or no speed is given); the stance
/// is taken once it has stood this long, and the body is held with no lean after this long.
static STILL_SINCE: AtomicU64 = AtomicU64::new(0);
const STAND_US: u64 = 600_000;
const HOLD_STILL_US: u64 = 800_000;
/// With no stance kept (after a fall, a seat, a pause), the head has to stay within this
/// much (m) for this long before one is taken, or until this long has passed (walking it bobs):
/// the body bent by a hard landing was kept, and held with the eyes 20 cm low until the next jump.
const CALM_M: f32 = 0.04;
const CALM_US: u64 = 500_000;
const CALM_MOST_US: u64 = 2_500_000;
/// Poses held in the kept stance with no lean; the squat's tip now and the most (radians).
static N_HELD: AtomicU32 = AtomicU32::new(0);
static LAST_TIP: AtomicU32 = AtomicU32::new(0);
static MAX_TIP: AtomicU32 = AtomicU32::new(0);
static NOW_STILL: AtomicU32 = AtomicU32::new(0);
/// 0.9.109: the game changed the stance (its own crouch, or up again): the frame's pelvis is
/// this much lower or higher than the kept one (m) for this long (us). Lower only counts while
/// this module itself has not lowered the pelvis by more than `STANCE_OWN_M` for
/// `STANCE_QUIET_US` (its own crouch may come back in the frame).
const STANCE_Z_M: f32 = 0.18;
const STANCE_US: u64 = 400_000;
const STANCE_OWN_M: f32 = 0.05;
const STANCE_QUIET_US: u64 = 1_000_000;
/// (0.9.174) Lower than that and than the most this module lowered it lately, by this much more,
/// counts at once: a headset resting 5 to 12 cm under the standing height kept the body a little
/// down all the time, and the game's own crouch went unseen: the hands went down and the eyes did
/// not (and up again from it, the shirt was before the eyes).
const STANCE_OVER_M: f32 = 0.05;

/// Whether the frame's pelvis, `dz` over the kept one, says the game changed the stance. `top`:
/// the most this module lowered it lately; `quiet`: it has not for a while.
fn stance_left(dz: f32, top: f32, quiet: bool) -> bool {
    let top = if quiet || !top.is_finite() {
        0.0
    } else {
        top.max(0.0)
    };
    dz > STANCE_Z_M || dz < -(STANCE_Z_M + if top > 0.0 { top + STANCE_OVER_M } else { 0.0 })
}
static N_STANCE_CHG: AtomicU32 = AtomicU32::new(0);
const T_GAME: u32 = 0;
const T_FOLLOWS: u32 = 1;
const T_BACK: u32 = 2;
const T_WAITS: u32 = 3;
const T_STOPPED: u32 = 4;
const T_NO_LEAN: u32 = 5;
const T_ENDS: u32 = 6;
const T_KEPT: u32 = 1 << 8;
const T_CLEAN: u32 = 1 << 9;
const T_FED: u32 = 1 << 10;
const T_LEG_MISS: u32 = 1 << 11;
const T_SHAPE: u32 = 1 << 12;
const T_STILL: u32 = 1 << 13;

/// Whether this pose is the first of a new second (the trace takes it).
fn trace_due(now_us: u64) -> bool {
    let sec = now_us / 1_000_000;
    TRACE_SEC.swap(sec, Ordering::Relaxed) != sec
}

/// One sample into the trace.
#[allow(clippy::too_many_arguments)]
fn trace_put(
    now_us: u64,
    state: u32,
    raw: Vec3,
    applied: Vec3,
    head: Vec3,
    back: [f32; 6],
    down: f32,
    bend: f32,
    more: [f32; 9],
    counts: u32,
) {
    let n = TRACE_COUNT.load(Ordering::Relaxed);
    let row = &TRACE[n as usize % TRACE_N];
    let apart = (raw - head).length();
    let v = [
        raw.x, raw.y, raw.z, applied.x, applied.y, applied.z, head.x, head.y, head.z, apart,
        back[0], back[1], back[2], back[3], back[4], back[5], down, bend,
    ];
    row[0].store((now_us / 1_000_000) as u32, Ordering::Relaxed);
    row[1].store(state, Ordering::Relaxed);
    for (w, x) in row[2..].iter().zip(v) {
        w.store(x.to_bits(), Ordering::Relaxed);
    }
    for (w, x) in row[20..].iter().zip(more) {
        w.store(x.to_bits(), Ordering::Relaxed);
    }
    row[TRACE_W - 1].store(counts, Ordering::Relaxed);
    TRACE_COUNT.store(n.wrapping_add(1), Ordering::Release);
}

/// What goes into the frame (only while [`BUSY`] is held): every bone whose local this module
/// changed since the body began to follow.
#[derive(Clone, Copy)]
struct Feed {
    time_us: u64,
    n: usize,
    bone: [u16; FEED_MAX],
    local: [Xform; FEED_MAX],
    /// Whether the place is looked at too (else the turn only).
    place: [bool; FEED_MAX],
    /// Whether the turn, and the place, differ from the game's own in this plan: those are
    /// written. The others are only taken out where an older value of this module is found.
    q_own: [bool; FEED_MAX],
    t_own: [bool; FEED_MAX],
}

static mut FEED: Feed = Feed {
    time_us: 0,
    n: 0,
    bone: [u16::MAX; FEED_MAX],
    local: [Xform::IDENTITY; FEED_MAX],
    place: [false; FEED_MAX],
    q_own: [false; FEED_MAX],
    t_own: [false; FEED_MAX],
};
/// The game's own value last found in a main frame, per bone (bit 0 of [`ORIG_OK`]: the turn is
/// known, bit 1: the place), and the pose call count it was taken at (only while [`BUSY`] is
/// held).
static mut ORIG_Q: [[f32; 4]; MAX_BONES] = [QI; MAX_BONES];
static mut ORIG_T: [[f32; 3]; MAX_BONES] = [[0.0; 3]; MAX_BONES];
static mut ORIG_OK: [u8; MAX_BONES] = [0; MAX_BONES];
/// (sq3) The game's own place for the bone is "all ones" (its default; [`ORIG_T`] holds the
/// default then), and the fourth value found with it.
static mut ORIG_T_NONE: [bool; MAX_BONES] = [false; MAX_BONES];
static mut ORIG_W: [u32; MAX_BONES] = [u32::MAX; MAX_BONES];
static mut GEN_Q: [u32; MAX_BONES] = [0; MAX_BONES];
static mut GEN_T: [u32; MAX_BONES] = [0; MAX_BONES];
/// The last [`HIST`] values written into a frame per bone (bits), and how many were written: a
/// value found in a frame that is one of them is this module's own, not the game's (taking one
/// for the game's folded the body more every frame).
static mut HIST_Q: [[[u32; 4]; HIST]; MAX_BONES] = [[[0; 4]; HIST]; MAX_BONES];
static mut HIST_T: [[[u32; 3]; HIST]; MAX_BONES] = [[[0; 3]; HIST]; MAX_BONES];
static mut HIST_QN: [u32; MAX_BONES] = [0; MAX_BONES];
static mut HIST_TN: [u32; MAX_BONES] = [0; MAX_BONES];
/// The pose call count at which a value of this module's own last went into a main frame (or
/// was there already), per bone: only such a bone can be "not kept" by the pose function.
static mut OWN_GEN_Q: [u32; MAX_BONES] = [0; MAX_BONES];
static mut OWN_GEN_T: [u32; MAX_BONES] = [0; MAX_BONES];
/// (0.9.104) The pose call count for which the frame at the animated stage held, bit for bit,
/// the turn this module was about to write for the bone.
static mut EQ_GEN_Q: [u32; MAX_BONES] = [0; MAX_BONES];
/// How many times a value of this module was taken out of a frame for a bone since one was last
/// written there: past [`STUCK_MAX`] it is no value of this module's after all (the game's own
/// happens to have the same bits), and the bone's written values are forgotten.
static mut STUCK_Q: [u8; MAX_BONES] = [0; MAX_BONES];
static mut STUCK_T: [u8; MAX_BONES] = [0; MAX_BONES];
/// The bones written into the frame since the body began to follow (bit 0: the turn, bit 1: the
/// place): they stay in the feed until it stops.
static mut TRACK: [u8; MAX_BONES] = [0; MAX_BONES];
/// The game's pose worked out again, and the new one (only while [`BUSY`] is held).
static mut BASE: [Xform; MAX_BONES] = [Xform::IDENTITY; MAX_BONES];
static mut NEW: [Xform; MAX_BONES] = [Xform::IDENTITY; MAX_BONES];
static mut MOVED: [bool; MAX_BONES] = [false; MAX_BONES];

const ZERO: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

/// How the body follows (only while [`BUSY`] is held).
#[derive(Clone, Copy)]
struct Follow {
    /// The stance: the head and the pelvis of a pose that was the game's own.
    kept: bool,
    /// With none kept: whether the head is at rest, so that this pose may give one.
    calm: Calm,
    head: Vec3,
    pelvis: Xform,
    /// Whether the body follows now; its first pose; when it last stopped.
    on: bool,
    start: bool,
    ended_us: u64,
    /// The lean applied, and how far the goal still is from the kept head toward the game's own
    /// (the hand-over to and from the game's pose).
    applied: Vec3,
    bias: Vec3,
    /// When a lean was last asked for, and when the hand-back began (0: not handing back).
    asked_us: u64,
    back_from_us: u64,
    last_us: u64,
    /// Where the head was last written to be, and the poses in a row that came back far from it.
    goal: Vec3,
    has_goal: bool,
    fights: u32,
    fought: [u64; FIGHT_TIMES],
    n_fought: usize,
    /// (0.9.104) The spine joints' own turns in the kept stance, how many of them, and whether
    /// the plan starts from them now (the frame's upper body is not one to plan from).
    spine_q: [[f32; 4]; MAX_SPINE],
    spine_n: usize,
    shaped: bool,
    /// (0.9.109) The stance's bones in the kept pose (the ped's axes): the pelvis, the spine
    /// joints, the legs; whether all were read; whether the ped walks; how much of the plan's
    /// base is the kept stance now (0: the frame's pose, 1: the stance).
    stance: [Xform; N_STANCE],
    stance_ok: bool,
    /// (0.9.169) The root's place in that pose (none: its local did not read as its object).
    root: Option<Vec3>,
    /// (0.9.169) The height of its lowest foot.
    foot: Option<f32>,
    walking: bool,
    still_w: f32,
    /// (0.9.109) Since when the frame's pelvis is far below or above the kept one (0: it is
    /// not); when this module last lowered the pelvis itself; by how much in the last pose.
    stance_off_us: u64,
    lowered_us: u64,
    own_drop: f32,
    own_top: f32,
}

impl Follow {
    const NEW: Follow = Follow {
        kept: false,
        calm: Calm::NEW,
        head: ZERO,
        pelvis: Xform::IDENTITY,
        on: false,
        start: false,
        ended_us: 0,
        applied: ZERO,
        bias: ZERO,
        asked_us: 0,
        back_from_us: 0,
        last_us: 0,
        goal: ZERO,
        has_goal: false,
        fights: 0,
        fought: [0; FIGHT_TIMES],
        n_fought: 0,
        spine_q: [QI; MAX_SPINE],
        spine_n: 0,
        shaped: false,
        stance: [Xform::IDENTITY; N_STANCE],
        stance_ok: false,
        root: None,
        foot: None,
        walking: true,
        still_w: 0.0,
        stance_off_us: 0,
        lowered_us: 0,
        own_drop: 0.0,
        own_top: 0.0,
    };

    /// The body is the game's again.
    fn end(&mut self, now_us: u64) {
        self.on = false;
        self.start = false;
        self.ended_us = now_us;
        self.applied = ZERO;
        self.bias = ZERO;
        self.back_from_us = 0;
        self.has_goal = false;
        self.fights = 0;
        self.shaped = false;
        self.still_w = 0.0;
        self.stance_off_us = 0;
        self.own_drop = 0.0;
    }
}

/// The stance bone at slot `s` of [`Follow::stance`] (none: the skeleton has none there).
fn stance_bone(s: usize, n_spine: usize) -> Option<usize> {
    let b = if s == 0 {
        PELVIS.load(Ordering::Relaxed)
    } else if s <= MAX_SPINE {
        if s - 1 >= n_spine {
            return None;
        }
        SPINE[s - 1].load(Ordering::Relaxed)
    } else if s < N_STANCE {
        LEGS[s - 1 - MAX_SPINE].load(Ordering::Relaxed)
    } else {
        return None;
    };
    (b != u16::MAX).then_some(usize::from(b))
}

/// Between two poses of a bone: `w` 0 the first, 1 the second.
fn mix(a: Xform, b: Xform, w: f32) -> Xform {
    if w >= 1.0 {
        return b;
    }
    let same = a.q.iter().zip(b.q).map(|(x, y)| x * y).sum::<f32>();
    let s = if same < 0.0 { -w } else { w };
    let mut q = [0.0; 4];
    for k in 0..4 {
        q[k] = a.q[k] * (1.0 - w) + b.q[k] * s;
    }
    Xform {
        q: qnorm(q),
        t: a.t * (1.0 - w) + b.t * w,
    }
}

/// How still the head is while there is no stance: see [`CALM_M`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Calm {
    z: f32,
    /// Since when (us) it is at `z`, and since when it is looked at (0: it is not).
    since: u64,
    from: u64,
}

impl Calm {
    pub const NEW: Calm = Calm {
        z: 0.0,
        since: 0,
        from: 0,
    };

    /// One pose with the head at `z`: whether its stance may be taken.
    pub fn step(&mut self, z: f32, now_us: u64) -> bool {
        if !z.is_finite() {
            return false;
        }
        if self.from == 0 {
            self.from = now_us.max(1);
        }
        if self.since == 0 || !((z - self.z).abs() <= CALM_M) {
            self.z = z;
            self.since = now_us.max(1);
        }
        now_us.saturating_sub(self.since) >= CALM_US
            || now_us.saturating_sub(self.from) >= CALM_MOST_US
    }
}

static mut FOLLOW: Follow = Follow::NEW;

/// 0 off, 1 follows the headset, 2 test, 3 test without the early feed.
static MODE: AtomicU8 = AtomicU8::new(1);
static LEAN: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static LEAN_AT: AtomicU64 = AtomicU64::new(0);
static TEST_FROM: AtomicU64 = AtomicU64::new(0);
/// The test asked for by the setting `body_test_s`: running now; for how long (s); until when
/// (0: not begun, it begins at the next pose).
static TEST_BY_SETTING: AtomicBool = AtomicBool::new(false);
static TEST_S: AtomicU32 = AtomicU32::new(0);
static TEST_UNTIL: AtomicU64 = AtomicU64::new(0);
/// What the setting `body_lean` says (the mode after a test by the setting).
static FOLLOW_SET: AtomicBool = AtomicBool::new(true);

/// The game's head place before this module (the ped's axes), and when.
static GAME_HEAD: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static GAME_HEAD_AT: AtomicU64 = AtomicU64::new(0);
/// The head given while the body is posed is the kept stance's, not one worked out.
static HEAD_KEPT: AtomicBool = AtomicBool::new(false);

/// How many times the game changed the stance (crouched, or up again), as this module saw it.
pub fn stance_changes() -> u32 {
    N_STANCE_CHG.load(Ordering::Relaxed)
}

/// [`game_head`] is the game's own although the body is posed: it says where the stance is.
pub fn head_kept(now_us: u64) -> bool {
    HEAD_KEPT.load(Ordering::Relaxed) && game_head(now_us).is_some()
}

static BUSY: AtomicBool = AtomicBool::new(false);
/// When the last plan was made (0: the game's pose stands).
static PLAN_AT: AtomicU64 = AtomicU64::new(0);

// --- (alc1) Reach: the chest turns and the shoulder goes towards a hand the arm does not reach ---
//
// Axel's headset session of 2026-12-13 (reach measure): the wrist's goal was past the stretched
// arm in a third of the poses standing, by 13 to 15 cm on average, 0.6 m ahead of the shoulder.
// A person who stretches an arm turns the chest and brings the shoulder forward; the character's
// shoulder stayed where the spine had it. Here the spine's joints share a turn about the upright
// axis, and the bone the upper arm hangs from turns towards the goal, each no further than the
// goal needs, both through the plan (so the frame, the clothes and the twins get them too).

/// The chest turns at most this far (radians) towards a hand the arm does not reach.
pub const REACH_TURN_MAX: f32 = 0.61;
/// The bone the upper arm hangs from turns at most this far (radians) towards it.
pub const REACH_SHRUG_MAX: f32 = 0.35;
/// How fast both go at most (radians a second), and the time (s) in which they take up most of
/// what is asked (so a hand that trembles at the arm's end does not shake the chest).
const REACH_RATE: f32 = 5.0;
const REACH_EASE_S: f32 = 0.08;
/// The help begins where the goal is past this share of the arm's length (the arm keeps a
/// little bend).
pub const REACH_SOFT: f32 = 0.97;
/// One step of the search (radians: a degree).
const REACH_STEP: f32 = 0.017_453_3;
/// An arm pose.rs told of is used this long.
const REACH_FRESH_US: u64 = 150_000;

/// The setting (`reach_help`), and the test's step that leaves the help out.
static REACH_ON: AtomicBool = AtomicBool::new(true);
static REACH_TEST_OFF: AtomicBool = AtomicBool::new(false);
/// Per arm (0 left, 1 right), from pose.rs: when; the upper arm's bone and (<< 16) its parent;
/// the wrist's goal (the ped's axes) and the arm's length.
static ARM_AT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static ARM_BONES: [AtomicU32; 2] = [const { AtomicU32::new(u32::MAX) }; 2];
static ARM_GOAL: [[AtomicU32; 4]; 2] = [const { [const { AtomicU32::new(0) }; 4] }; 2];
/// For the log: the chest's turn and the two shoulders' now and at most (radians), and the poses
/// with each.
static REACH_NOW: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static REACH_MOST: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static REACH_POSES: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// Arms told of whose bones were not as thought (no bone of its own between the spine and the
/// upper arm, or not under the spine).
static REACH_ODD: AtomicU32 = AtomicU32::new(0);

/// The help's state (only while [`BUSY`] is held): the chest's turn and the spine joint the arms
/// hung from when it was made, the shoulders' turns.
struct Reach {
    turn: f32,
    top: usize,
    shrug: [[f32; 4]; 2],
}

static mut REACH: Reach = Reach {
    turn: 0.0,
    top: 0,
    shrug: [QI; 2],
};

/// The setting `reach_help`.
pub fn set_reach(on: bool) {
    REACH_ON.store(on, Ordering::Relaxed);
}

/// The arms' test (lib.rs, Ctrl+Alt+Num*): its step without the help.
pub fn set_reach_test_off(off: bool) {
    REACH_TEST_OFF.store(off, Ordering::Relaxed);
}

/// pose.rs, each pose of an arm with a goal given now: the upper arm's bone and its parent, the
/// wrist's goal (the ped's axes) and the arm's length.
pub fn arm_seen(k: usize, upper: u16, parent: u16, goal: Vec3, len: f32, far: f32, now_us: u64) {
    if k > 1 || !goal.is_finite() || !len.is_finite() {
        return;
    }
    // (alc2) The goal past the arm as it is posed now (the help in it or not).
    if far.is_finite() && far > len * REACH_SOFT {
        REACH_SHORT_AT[k].store(now_us.max(1), Ordering::Relaxed);
    }
    ARM_BONES[k].store(
        u32::from(upper) | (u32::from(parent) << 16),
        Ordering::Relaxed,
    );
    for (w, v) in ARM_GOAL[k].iter().zip([goal.x, goal.y, goal.z, len]) {
        w.store(v.to_bits(), Ordering::Relaxed);
    }
    ARM_AT[k].store(now_us.max(1), Ordering::Release);
}

/// (alc2) When pose.rs last told of an arm whose goal was past it (0: never).
static REACH_SHORT_AT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Poses the body was made to follow (with no lean of its own) for a hand past the arm.
static REACH_FORCED: AtomicU32 = AtomicU32::new(0);

/// (alc2) Whether a hand past the arm wants the body to follow (so the reach help can act, also
/// walking upright or standing with no lean): an arm told of as short lately, or the help still
/// in the pose (it goes back by degrees only while the body follows).
fn reach_wanted(now_us: u64) -> bool {
    if !REACH_ON.load(Ordering::Relaxed) || REACH_TEST_OFF.load(Ordering::Relaxed) {
        return false;
    }
    let short = REACH_SHORT_AT.iter().any(|a| {
        let at = a.load(Ordering::Relaxed);
        at != 0 && now_us.saturating_sub(at) <= REACH_FRESH_US
    });
    let active = REACH_NOW
        .iter()
        .any(|a| f32::from_bits(a.load(Ordering::Relaxed)).abs() > 1e-3);
    short || active
}

/// Whether this module holds the body's head at the kept head now (lib.rs: then the camera is
/// not pushed ahead while the ped moves; the head does not lean past the eye point).
pub fn holds_head(now_us: u64) -> bool {
    let at = PLAN_AT.load(Ordering::Acquire);
    at != 0 && now_us.saturating_sub(at) <= STALE_US && NOW_STATE.load(Ordering::Relaxed) == 1
}

/// A turn by `a` (radians) about the upright axis: seen from above, to the left (the right
/// shoulder goes ahead).
fn turn_z(a: f32) -> [f32; 4] {
    [0.0, 0.0, libm::sinf(0.5 * a), libm::cosf(0.5 * a)]
}

/// The plan with its spine turned by `angle` about the upright axis: the joints up to `top` (the
/// one the arms hang from) share the turn, each about the upright line through itself, and what
/// is above `top` goes with it. The pelvis and the legs stay.
pub fn turn_plan(p: &Plan, n: usize, top: usize, angle: f32) -> Plan {
    let n = n.min(MAX_SPINE);
    let mut out = *p;
    if n == 0 || !angle.is_finite() {
        return out;
    }
    let top = top.min(n - 1);
    let step = turn_z(angle / (top + 1) as f32);
    // What the joints below did to a point of the plan: `at + q (x - from)`.
    let (mut from, mut at, mut q) = (ZERO, ZERO, QI);
    for k in 0..n {
        let d = p.spine[k];
        let pivot = at + rotate(q, d.to - from);
        if k <= top {
            q = qnorm(qmul(step, q));
        }
        from = d.to;
        at = pivot;
        out.spine[k] = Delta {
            from: d.from,
            to: pivot,
            q: qnorm(qmul(q, d.q)),
        };
    }
    out.head = at + rotate(q, p.head - from);
    out
}

/// How far `dist` (a goal's distance from the shoulder after a turn by its argument) says to
/// turn, up to `max`: nothing while the goal is within `want`; else the least turn, to the side
/// that brings the shoulder nearer, that brings the goal within `want`, or the turn where it is
/// nearest.
fn least_turn(dist: impl Fn(f32) -> f32, want: f32, max: f32) -> f32 {
    let d0 = dist(0.0);
    if !d0.is_finite() || !(d0 > want) {
        return 0.0;
    }
    let (plus, minus) = (dist(REACH_STEP), dist(-REACH_STEP));
    let sign = if plus < minus { 1.0 } else { -1.0 };
    if !(plus.min(minus) < d0 - 1e-5) {
        return 0.0;
    }
    let steps = (max / REACH_STEP) as usize;
    let mut before = d0;
    for i in 1..=steps {
        let d = dist(sign * REACH_STEP * i as f32);
        if !d.is_finite() || d >= before {
            return sign * REACH_STEP * (i - 1) as f32;
        }
        if d <= want {
            let part = (before - want) / (before - d);
            return sign * REACH_STEP * ((i - 1) as f32 + part.clamp(0.0, 1.0));
        }
        before = d;
    }
    sign * REACH_STEP * steps as f32
}

/// The chest's turn (radians, see [`turn_z`]) for the arms' goals: per arm (its shoulder in the
/// game's pose, the wrist's goal, the arm's length) the least turn that brings the goal within
/// reach, added up (two hands stretched ahead ask for opposite turns: none).
pub fn reach_turn(p: &Plan, n: usize, top: usize, arms: &[Option<(Vec3, Vec3, f32)>; 2]) -> f32 {
    let mut sum = 0.0;
    for (s, goal, len) in arms.iter().flatten() {
        let at = top.min(n.min(MAX_SPINE).saturating_sub(1));
        let dist = |a: f32| (*goal - turn_plan(p, n, top, a).spine[at].point(*s)).length();
        sum += least_turn(dist, len * REACH_SOFT, REACH_TURN_MAX);
    }
    if sum.is_finite() {
        sum.clamp(-REACH_TURN_MAX, REACH_TURN_MAX)
    } else {
        0.0
    }
}

/// The turn of the bone the upper arm hangs from (at `c`; the shoulder at `s`) towards a goal
/// the arm does not reach: the shoulder goes round `c` towards the goal's side, no further than
/// the goal needs.
pub fn reach_shrug(c: Vec3, s: Vec3, goal: Vec3, len: f32) -> [f32; 4] {
    let v = s - c;
    let Some(axis) = normalized(cross(v, goal - c)) else {
        return QI;
    };
    let about = |a: f32| {
        let h = 0.5 * a;
        let k = libm::sinf(h);
        [axis.x * k, axis.y * k, axis.z * k, libm::cosf(h)]
    };
    let dist = |a: f32| {
        if a < 0.0 {
            f32::MAX
        } else {
            (goal - (c + rotate(about(a), v))).length()
        }
    };
    let a = least_turn(dist, len * REACH_SOFT, REACH_SHRUG_MAX);
    if a > 0.0 {
        about(a)
    } else {
        QI
    }
}

/// `now` a step towards `want`: the share `part` of the way, at most `step` (radians).
fn turn_towards(now: [f32; 4], want: [f32; 4], step: f32, part: f32) -> [f32; 4] {
    let d = qnorm(qmul(want, conj(now)));
    let a = angle(d);
    if !a.is_finite() || a < 1e-4 {
        return want;
    }
    let go = (a * part.clamp(0.0, 1.0)).min(step);
    qnorm(qmul(qpow(d, go / a), now))
}

/// Whether the primary bone `i` is `top` or hangs from it.
fn hangs_from(i: usize, top: usize, primary: usize) -> bool {
    let mut i = i;
    for _ in 0..64 {
        if i == top {
            return true;
        }
        if i >= primary || i >= MAX_BONES {
            return false;
        }
        i = usize::from(PARENT[i].load(Ordering::Relaxed));
    }
    false
}

/// The shoulders' turns for the bone `i`, if it hangs from one of them.
fn shrug_of(shrug: &[Option<(usize, Delta)>; 2], i: usize, primary: usize) -> Option<Delta> {
    shrug
        .iter()
        .flatten()
        .find(|(top, _)| hangs_from(i, *top, primary))
        .map(|(_, d)| *d)
}

/// The plan with the reach help in it, and per arm the bone the upper arm hangs from with its
/// turn about itself (after the plan). `live`: the plan is written (else the help is over at
/// once); `help`: the body follows (else the help goes back by degrees).
///
/// # Safety
/// Only while [`BUSY`] is held.
unsafe fn reach_help(
    p: Plan,
    base: &[Xform],
    primary: usize,
    n_spine: usize,
    live: bool,
    help: bool,
    dt: f32,
    now_us: u64,
) -> (Plan, [Option<(usize, Delta)>; 2]) {
    let st = &mut *core::ptr::addr_of_mut!(REACH);
    let on = live
        && help
        && n_spine > 0
        && REACH_ON.load(Ordering::Relaxed)
        && !REACH_TEST_OFF.load(Ordering::Relaxed);
    // The arms told of lately: the bones, the shoulder in the game's pose, the goal, the length.
    let mut arms: [Option<(usize, usize, Vec3, f32)>; 2] = [None; 2];
    let mut top = usize::MAX;
    if on {
        for k in 0..2 {
            let at = ARM_AT[k].load(Ordering::Acquire);
            if at == 0 || now_us.saturating_sub(at) > REACH_FRESH_US {
                continue;
            }
            let b = ARM_BONES[k].load(Ordering::Relaxed);
            let (u, c) = ((b & 0xFFFF) as usize, (b >> 16) as usize);
            let v = |i: usize| f32::from_bits(ARM_GOAL[k][i].load(Ordering::Relaxed));
            let (goal, len) = (Vec3::new(v(0), v(1), v(2)), v(3));
            if u >= primary || c >= primary || u >= base.len() || c >= base.len() {
                continue;
            }
            let class = CLASS[u].load(Ordering::Relaxed);
            let fits = (C_SPINE..C_SPINE + n_spine.min(MAX_SPINE) as u8).contains(&class)
                && CLASS[c].load(Ordering::Relaxed) == class
                && usize::from(PARENT[u].load(Ordering::Relaxed)) == c
                && (0..n_spine.min(MAX_SPINE))
                    .all(|s| usize::from(SPINE[s].load(Ordering::Relaxed)) != c)
                && (0.03..0.35).contains(&(base[u].t - base[c].t).length())
                && (0.2..1.2).contains(&len)
                && goal.is_finite();
            if !fits {
                REACH_ODD.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            top = top.min(usize::from(class - C_SPINE));
            arms[k] = Some((u, c, goal, len));
        }
    }
    let any = arms.iter().any(Option::is_some);
    if any {
        st.top = top;
    }
    let step = REACH_RATE * dt.max(0.0);
    let part = 1.0 - libm::expf(-dt.max(0.0) / REACH_EASE_S);
    // The chest.
    let want = if any {
        reach_turn(
            &p,
            n_spine,
            st.top,
            &arms.map(|a| a.map(|(u, _, goal, len)| (base[u].t, goal, len))),
        )
    } else {
        0.0
    };
    st.turn = if live {
        st.turn + ((want - st.turn) * part).clamp(-step, step)
    } else {
        0.0
    };
    if !st.turn.is_finite() || (want == 0.0 && st.turn.abs() < 1e-4) {
        st.turn = 0.0;
    }
    // (No arm told of any more: the turn goes back shared out as it was made.)
    let p = if st.turn.abs() > 1e-4 && n_spine > 0 {
        turn_plan(&p, n_spine, st.top, st.turn)
    } else {
        p
    };
    // The shoulders, from where the turned plan has them.
    let mut out = [None; 2];
    for k in 0..2 {
        let want = match arms[k] {
            Some((u, c, goal, len)) => {
                let class = CLASS[u].load(Ordering::Relaxed);
                match delta_of(&p, class) {
                    Some(d) => reach_shrug(d.point(base[c].t), d.point(base[u].t), goal, len),
                    None => QI,
                }
            }
            None => QI,
        };
        st.shrug[k] = if live {
            turn_towards(st.shrug[k], want, step, part)
        } else {
            QI
        };
        let a = angle(st.shrug[k]);
        if a > 1e-4 {
            // (An arm no longer told of: its turn goes back about the bone it was told with.)
            let b = ARM_BONES[k].load(Ordering::Relaxed);
            let c = (b >> 16) as usize;
            if c < primary && c < base.len() {
                if let Some(d) = delta_of(&p, CLASS[c].load(Ordering::Relaxed)) {
                    let at = d.point(base[c].t);
                    out[k] = Some((
                        c,
                        Delta {
                            from: at,
                            to: at,
                            q: st.shrug[k],
                        },
                    ));
                }
            }
        }
        let a = if out[k].is_some() { a } else { 0.0 };
        REACH_NOW[1 + k].store(a.to_bits(), Ordering::Relaxed);
        if a > 1e-4 {
            REACH_POSES[1 + k].fetch_add(1, Ordering::Relaxed);
            if a > f32::from_bits(REACH_MOST[1 + k].load(Ordering::Relaxed)) {
                REACH_MOST[1 + k].store(a.to_bits(), Ordering::Relaxed);
            }
        }
    }
    REACH_NOW[0].store(st.turn.to_bits(), Ordering::Relaxed);
    if st.turn.abs() > 1e-4 {
        REACH_POSES[0].fetch_add(1, Ordering::Relaxed);
        if st.turn.abs() > f32::from_bits(REACH_MOST[0].load(Ordering::Relaxed)) {
            REACH_MOST[0].store(st.turn.abs().to_bits(), Ordering::Relaxed);
        }
    }
    (p, out)
}

/// For the log: the reach help.
fn reach_help_note() -> String {
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed)).to_degrees();
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        "; reach help ({}): the chest turned towards a hand in {} poses (now {:.0} deg, the most {:.0}), the left shoulder in {} (now {:.0} deg, the most {:.0}), the right one in {} (now {:.0} deg, the most {:.0}), arms told of with other bones than thought {}, the body made to follow for a hand past the arm in {} poses",
        if !REACH_ON.load(Ordering::Relaxed) {
            "off by the setting"
        } else if REACH_TEST_OFF.load(Ordering::Relaxed) {
            "TEST: off"
        } else {
            "on"
        },
        c(&REACH_POSES[0]),
        f(&REACH_NOW[0]),
        f(&REACH_MOST[0]),
        c(&REACH_POSES[1]),
        f(&REACH_NOW[1]),
        f(&REACH_MOST[1]),
        c(&REACH_POSES[2]),
        f(&REACH_NOW[2]),
        f(&REACH_MOST[2]),
        c(&REACH_ODD),
        c(&REACH_FORCED),
    )
}
static TWIN_WRITES: AtomicU32 = AtomicU32::new(0);
static TWIN_OTHER: AtomicU32 = AtomicU32::new(0);
static TWIN_BUSY: AtomicU32 = AtomicU32::new(0);
static TWIN_BONES: AtomicU32 = AtomicU32::new(0);

/// [`BUSY`] taken, waiting a little for another thread's turn.
fn lock() -> bool {
    for _ in 0..4000 {
        if !BUSY.swap(true, Ordering::Acquire) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}
static WRITES: AtomicU32 = AtomicU32::new(0);
static LAST_DROP: AtomicU32 = AtomicU32::new(0);
static LAST_BEND: AtomicU32 = AtomicU32::new(0);
static MAX_SEEN_DROP: AtomicU32 = AtomicU32::new(0);
static LEG_MISSES: AtomicU32 = AtomicU32::new(0);
static EXTRA: AtomicU32 = AtomicU32::new(0);
static MISFIT: AtomicU32 = AtomicU32::new(0);

/// The lean from the hook (lead.rs's headset movement in the ped's axes), or none.
pub fn set_lean(lean: Option<Vec3>, now_us: u64) {
    match lean.filter(|l| l.is_finite()) {
        Some(l) => {
            for (w, v) in LEAN.iter().zip([l.x, l.y, l.z]) {
                w.store(v.to_bits(), Ordering::Relaxed);
            }
            LEAN_AT.store(now_us, Ordering::Release);
        }
        None => LEAN_AT.store(0, Ordering::Release),
    }
}

/// (0.9.112) The last time the hook gave the on-foot ped's speed: the VR view is on, on foot.
static ON_FOOT_AT: AtomicU64 = AtomicU64::new(0);
/// How long after it [`on_foot_lately`] still says so.
const ON_FOOT_US: u64 = 2_000_000;

/// (0.9.112) Whether the VR view was on, on foot, in the last [`ON_FOOT_US`]: the game's idle
/// gestures stay blocked then (pose.rs's idle_tick), with or without controllers.
pub fn on_foot_lately(now_us: u64) -> bool {
    let at = ON_FOOT_AT.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < ON_FOOT_US
}

/// (0.9.160) Seated in a vehicle with the gun out: the game's shot moves the pelvis half a metre
/// to the window. That is not a fall: the body stays held (none of the checks that give it back).
static SEATED: AtomicBool = AtomicBool::new(false);

/// From the hook, with the lean: whether the body is held in the seat ([`SEATED`]).
pub fn set_seated(on: bool) {
    SEATED.store(on, Ordering::Relaxed);
}

/// The right hand's bone, from pose.rs (`u32::MAX`: not known).
static WHEEL_BONE: AtomicU32 = AtomicU32::new(u32::MAX);
/// Where the game had the right hand (the turn and the place, the ped's axes) in the pose the
/// stance was taken from: on the wheel, in a seat.
static WHEEL_HAND: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];
static WHEEL_OK: AtomicBool = AtomicBool::new(false);

/// From pose.rs, before the body is posed: which bone the right hand is.
pub fn set_wheel_bone(bone: u32) {
    WHEEL_BONE.store(bone, Ordering::Relaxed);
}

/// While the body is held in the seat: where the right hand was on the wheel. The held chest
/// takes the arm away from it.
pub fn wheel_hand() -> Option<Xform> {
    if !SEATED.load(Ordering::Relaxed)
        || NOW_STATE.load(Ordering::Relaxed) == 0
        || !WHEEL_OK.load(Ordering::Acquire)
    {
        return None;
    }
    let v = |k: usize| f32::from_bits(WHEEL_HAND[k].load(Ordering::Relaxed));
    Some(Xform {
        q: [v(0), v(1), v(2), v(3)],
        t: Vec3::new(v(4), v(5), v(6)),
    })
}

/// (0.9.109) From the hook, with the lean: the ped's speed (m/s), or none (not known). While
/// it stands still the body is planned from the kept stance, not from the frame's pose.
pub fn set_speed(mps: Option<f32>, now_us: u64) {
    match mps.filter(|v| v.is_finite()) {
        Some(v) => {
            ON_FOOT_AT.store(now_us.max(1), Ordering::Relaxed);
            SPEED.store(v.to_bits(), Ordering::Relaxed);
            SPEED_AT.store(now_us.max(1), Ordering::Release);
            if v < WALK_OFF_MPS {
                if STILL_SINCE.load(Ordering::Relaxed) == 0 {
                    STILL_SINCE.store(now_us.max(1), Ordering::Relaxed);
                }
            } else {
                STILL_SINCE.store(0, Ordering::Relaxed);
            }
        }
        None => {
            SPEED_AT.store(0, Ordering::Release);
            STILL_SINCE.store(0, Ordering::Relaxed);
        }
    }
}

/// (pelo2) The key's test step now (lead.rs, pelo4: the hidden head is put inside the chest
/// except in steps 1, 3 and 4; in step 4 more of the hair is hidden).
pub fn key_step() -> u8 {
    KEY_STEP.load(Ordering::Relaxed)
}

/// (pelo2) For the tests of lead.rs.
#[cfg(test)]
pub fn set_key_step(step: u8) {
    KEY_STEP.store(step, Ordering::Relaxed);
}

/// Ctrl+Alt+B: on, test, off. Returns the new mode's note.
pub fn cycle(now_us: u64) -> &'static str {
    let next = (MODE.load(Ordering::Relaxed) + 1) % 4;
    MODE.store(next, Ordering::Relaxed);
    TEST_FROM.store(now_us, Ordering::Relaxed);
    TEST_BY_SETTING.store(false, Ordering::Relaxed);
    // Asked for by hand: whatever turned itself off gets another go.
    GAVE_UP.store(false, Ordering::Relaxed);
    F_GAVE_UP.store(false, Ordering::Relaxed);
    F_GAVE_AT.store(0, Ordering::Relaxed);
    F_MISSES_IN_ROW.store(0, Ordering::Relaxed);
    PAUSE_UNTIL.store(0, Ordering::Relaxed);
    // (Test) Every time the key comes round to "follows", the other maps' frames are written
    // too, or not again.
    // (sq3) And then the places of all ones (the pelvis's drop), without and with the fourth
    // value, each without and with the other maps.
    // (sq4) Now: the root's part off (as before sq4), or on again.
    // (sq5) The root's part is off until asked for: on with the game's pose estimated from
    // its feet (1), on as in sq4 (2), off again (0).
    BURST_DONE.store(0, Ordering::Relaxed);
    // (A burst on its way is dropped: the new step's first burst is the one wanted.)
    if next == 1 {
        BURST_STATE.store(0, Ordering::Release);
    }
    // (sq6) Now: where this module writes ([`WHERE`]).
    // (sq7) Only at the animated context, with the root's part on (1) or off (2); then plain
    // again (0). The estimate of sq5 is off in all.
    // (sq7r) Only at the animated context, the root's part off, is the way from the load on
    // (0). The steps: the same with the hidden head put inside the chest by lead.rs (1), the
    // root's part on (2), both (3), the old way (4: written everywhere and in the other maps'
    // frames, the root's part off), then the default again (0).
    if next == 1 {
        let step = (KEY_STEP.load(Ordering::Relaxed) + 1) % 5;
        KEY_STEP.store(step, Ordering::Relaxed);
        // (sq7t) The root's part on and the hidden head inside the chest are the way from the
        // load on (0). The steps take them away: the head not put in the chest (1), the root's
        // part off (2), both (3: as sq7r was), the old way (4).
        ROOT_OFF.store(step >= 2, Ordering::Relaxed);
        ROOT_EST_OFF.store(true, Ordering::Relaxed);
        WHERE.store(if step == 4 { 0 } else { 15 }, Ordering::Relaxed);
        BURST_PLAIN.store(true, Ordering::Relaxed);
        match step {
            1 => return "VR: body follows the headset, TEST 1: hair not tucked into the chest",
            2 => return "VR: body follows the headset, TEST 2: no hips at the root",
            3 => return "VR: body follows the headset, TEST 3: no hips at the root and hair not tucked into the chest",
            4 => return "VR: body follows the headset, TEST 4: old mode, written in every context",
            _ => {}
        }
    }
    match next {
        1 => "VR: body follows the headset (crouch and lean)",
        2 => "VR: body test (crouches and leans by itself)",
        3 => "VR: body test WITHOUT the clothes (frame not written)",
        _ => "VR: body still (no crouch or lean)",
    }
}

/// The setting `body_lean`: whether the body follows the headset (the test modes of the key
/// stay as they are).
pub fn set_follow(on: bool) {
    FOLLOW_SET.store(on, Ordering::Relaxed);
    let m = MODE.load(Ordering::Relaxed);
    if m <= 1 {
        MODE.store(u8::from(on), Ordering::Relaxed);
    }
}

/// The setting `body_test_s` (seconds, 0: none), for a run with no keys: from the next pose of
/// the player's body on, the test (a slow crouch and lean by itself) runs for that long; then
/// the body does what `body_lean` says. A test that ran is not begun again by the same number.
pub fn set_test(seconds: u32) {
    let was = TEST_S.swap(seconds, Ordering::Relaxed);
    if seconds > 0 && seconds != was {
        TEST_UNTIL.store(0, Ordering::Relaxed);
        TEST_BY_SETTING.store(true, Ordering::Relaxed);
        MODE.store(2, Ordering::Relaxed);
    } else if seconds == 0 && TEST_BY_SETTING.swap(false, Ordering::Relaxed) {
        MODE.store(
            u8::from(FOLLOW_SET.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
    }
}

/// The setting `body_layers`: whether the body is written into the frames of other maps too.
pub fn set_layers(on: bool) {
    LAYERS_TOO.store(on, Ordering::Relaxed);
}

/// Whether [`feed_frame`] has something to do now (so pose.rs only finds out which stage set a
/// context up when it matters).
pub fn feeding() -> bool {
    FEED_DO.load(Ordering::Acquire) != DO_NOTHING && FEED_N.load(Ordering::Acquire) != 0
}

/// Whether the early feed is wanted now.
fn feed_wanted() -> bool {
    FEED_ON.load(Ordering::Relaxed)
        && MODE.load(Ordering::Relaxed) != 3
        && !F_GAVE_UP.load(Ordering::Relaxed)
}

/// The game's head place before this module moved it (the ped's axes), if fresh.
pub fn game_head(now_us: u64) -> Option<Vec3> {
    let at = GAME_HEAD_AT.load(Ordering::Acquire);
    if at == 0 || now_us.saturating_sub(at) > STALE_US {
        return None;
    }
    let v = |k: usize| f32::from_bits(GAME_HEAD[k].load(Ordering::Relaxed));
    Some(Vec3::new(v(0), v(1), v(2)))
}

fn test_lean(now_us: u64) -> Vec3 {
    // 8 s round: stand, crouch 0.45 m, lean forward 0.25 m, lean right 0.2 m.
    let t = now_us.saturating_sub(TEST_FROM.load(Ordering::Relaxed)) as f32 / 1_000_000.0;
    let phase = (t - 8.0 * libm::floorf(t / 8.0)) / 8.0;
    let wave = |a: f32| 0.5 - 0.5 * libm::cosf(2.0 * core::f32::consts::PI * a);
    if phase < 0.5 {
        Vec3::new(0.0, 0.0, -0.45 * wave(phase * 2.0))
    } else if phase < 0.75 {
        Vec3::new(0.0, 0.25 * wave((phase - 0.5) * 4.0), 0.0)
    } else {
        Vec3::new(0.2 * wave((phase - 0.75) * 4.0), 0.0, 0.0)
    }
}

/// When the player's skeleton is found (pose.rs `prepare`): which bones go with which part.
/// `index`: a bone id to its index (the game's `SKEL_CONVERT_BONE_ID_TO_IDX`).
///
/// # Safety
/// `skel` is the player's live skeleton.
pub unsafe fn learn(skel: usize, index: impl Fn(u32) -> Option<u16>) -> String {
    let before = (
        SKEL.load(Ordering::Acquire),
        PRIMARY.load(Ordering::Relaxed),
        HEAD.load(Ordering::Relaxed),
        PELVIS.load(Ordering::Relaxed),
        N_SPINE.load(Ordering::Relaxed),
    );
    SKEL.store(0, Ordering::Release);
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if !plausible(data) {
        return String::from(" | body: no skeleton data");
    }
    let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES).min(MAX_BONES as u32);
    if !plausible(parents) || primary == 0 {
        return String::from(" | body: no parent table");
    }
    let parent = |i: u16| rd::<i16>(parents + 2 * usize::from(i));
    // (sq3) The primary bones' default places (0x50 a bone: the turn, then the place at +0x10).
    {
        let bones: usize = rd(data + nm::SKEL_DATA_BONES);
        let there = plausible(bones)
            && (cfg!(test) || crate::head::readable(bones, primary as usize * 0x50));
        for b in 0..primary as usize {
            let mut ok = false;
            if there {
                let t = rd_x(bones + 0x50 * b).t;
                if t.is_finite() && t.length() < 4.0 {
                    for (w, v) in REST_T[b].iter().zip([t.x, t.y, t.z]) {
                        w.store(v.to_bits(), Ordering::Relaxed);
                    }
                    ok = true;
                }
            }
            REST_OK[b].store(ok, Ordering::Relaxed);
        }
    }
    let Some(pelvis) = index(nm::BONE_PELVIS) else {
        return String::from(" | body: no pelvis bone");
    };
    let Some(head) = index(nm::BONE_HEAD) else {
        return String::from(" | body: no head bone");
    };
    // The spine joints that lie between the pelvis (or the root) and the head.
    let ids = [
        nm::BONE_SPINE0,
        nm::BONE_SPINE1,
        nm::BONE_SPINE2,
        nm::BONE_SPINE3,
        nm::BONE_SPINE4,
        nm::BONE_SPINE5,
    ];
    let above_head = |b: u16| {
        let mut i = i32::from(head);
        for _ in 0..64 {
            if i == i32::from(b) {
                return true;
            }
            if i < 0 || i as u32 >= primary {
                return false;
            }
            i = i32::from(parent(i as u16));
        }
        false
    };
    let mut n_spine = 0;
    for id in ids {
        if let Some(b) = index(id).filter(|b| u32::from(*b) < primary && above_head(*b)) {
            SPINE[n_spine].store(b, Ordering::Relaxed);
            n_spine += 1;
        }
    }
    let leg_ids = [
        nm::BONE_L_THIGH,
        nm::BONE_L_CALF,
        nm::BONE_L_FOOT,
        nm::BONE_R_THIGH,
        nm::BONE_R_CALF,
        nm::BONE_R_FOOT,
    ];
    let mut legs = [u16::MAX; 6];
    for (slot, id) in legs.iter_mut().zip(leg_ids) {
        *slot = index(id)
            .filter(|b| u32::from(*b) < primary)
            .unwrap_or(u16::MAX);
    }
    // A leg only with all three bones, each below the one before.
    let mut n_legs = 0;
    for s in 0..2 {
        let [t, c, f] = [legs[3 * s], legs[3 * s + 1], legs[3 * s + 2]];
        let ok = t != u16::MAX
            && c != u16::MAX
            && f != u16::MAX
            && parent(c) == t as i16
            && parent(f) == c as i16;
        if !ok {
            legs[3 * s..3 * s + 3].fill(u16::MAX);
        } else {
            n_legs += 1;
        }
    }
    // Each primary bone's part: the deepest of the marked bones it hangs from.
    let mut marks: [(u16, u8); 2 + MAX_SPINE + 6] = [(u16::MAX, C_NONE); 2 + MAX_SPINE + 6];
    marks[0] = (pelvis, C_TORSO);
    for k in 0..n_spine {
        marks[1 + k] = (SPINE[k].load(Ordering::Relaxed), C_SPINE + k as u8);
    }
    for (k, b) in legs.iter().enumerate() {
        marks[1 + MAX_SPINE + k] = (*b, C_LEG + k as u8);
    }
    let mut counts = [0u32; 4];
    for b in 0..primary as u16 {
        let mut class = C_NONE;
        let mut i = i32::from(b);
        'up: for _ in 0..64 {
            if i < 0 || i as u32 >= primary {
                break;
            }
            for (m, c) in marks.iter() {
                if *m != u16::MAX && i == i32::from(*m) {
                    class = *c;
                    break 'up;
                }
            }
            i = i32::from(parent(i as u16));
        }
        CLASS[usize::from(b)].store(class, Ordering::Relaxed);
        let p = parent(b);
        PARENT[usize::from(b)].store(if p < 0 { u16::MAX } else { p as u16 }, Ordering::Relaxed);
        counts[match class {
            C_NONE => 0,
            C_TORSO => 1,
            c if c < C_LEG => 2,
            _ => 3,
        }] += 1;
    }
    // (sq4) The root the pelvis hangs from (a primary bone with no parent), and its part: the
    // bones below it that are in no other part.
    let root = {
        let r = parent(pelvis);
        if r >= 0 && (r as u32) < primary && parent(r as u16) < 0 {
            r as u16
        } else {
            u16::MAX
        }
    };
    let mut with_root = 0u32;
    if root != u16::MAX {
        for b in 0..primary as u16 {
            if CLASS[usize::from(b)].load(Ordering::Relaxed) != C_NONE {
                continue;
            }
            let mut i = i32::from(b);
            let mut under = false;
            for _ in 0..64 {
                if i == i32::from(root) {
                    under = true;
                    break;
                }
                if i < 0 || i as u32 >= primary {
                    break;
                }
                i = i32::from(parent(i as u16));
            }
            if under {
                CLASS[usize::from(b)].store(C_ROOT, Ordering::Relaxed);
                with_root += 1;
            }
        }
    }
    ROOT.store(root, Ordering::Relaxed);
    // Parents before children: by depth.
    let mut depth = [0u8; MAX_BONES];
    for b in 0..primary as u16 {
        let mut d = 0u8;
        let mut i = i32::from(parent(b));
        while i >= 0 && (i as u32) < primary && d < 63 {
            d += 1;
            i = i32::from(parent(i as u16));
        }
        depth[usize::from(b)] = d;
    }
    let mut k = 0;
    for d in 0..64u8 {
        for b in 0..primary as u16 {
            if depth[usize::from(b)] == d {
                ORDER[k].store(b, Ordering::Relaxed);
                k += 1;
            }
        }
    }
    N_SPINE.store(n_spine as u32, Ordering::Relaxed);
    HEAD.store(head, Ordering::Relaxed);
    PELVIS.store(pelvis, Ordering::Relaxed);
    // Another skeleton (or other bones): what is kept about the old one (the stance, the values
    // written, the bones in the feed) is dropped at the next pose.
    if before != (skel, primary, head, pelvis, n_spine as u32) {
        RESET.store(true, Ordering::Release);
    }
    for (w, v) in LEGS.iter().zip(legs) {
        w.store(v, Ordering::Relaxed);
    }
    PRIMARY.store(primary, Ordering::Relaxed);
    SKEL.store(skel, Ordering::Release);
    format!(
        " | body: pelvis {pelvis}, {n_spine} spine joints, {n_legs} legs; bones: {} stay, {} torso, {} spine, {} legs; root {} ({} of those that stay go with it)",
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        if root == u16::MAX { String::from("none") } else { format!("{root}") },
        with_root
    )
}

unsafe fn rd_x(at: usize) -> Xform {
    let f = |o: usize| rd::<f32>(at + o);
    Xform {
        q: [f(0), f(4), f(8), f(12)],
        t: Vec3::new(f(16), f(20), f(24)),
    }
}

unsafe fn wr_x(at: usize, x: Xform) {
    let w = |o: usize, v: f32| core::ptr::write_volatile((at + o) as *mut f32, v);
    for (k, v) in x.q.iter().enumerate() {
        w(4 * k, *v);
    }
    w(16, x.t.x);
    w(20, x.t.y);
    w(24, x.t.z);
}

/// The game's pose of the primary bones, kept while this runs (the pose detour runs on one
/// thread at a time for the player; [`BUSY`] makes sure).
static mut OLD: [Xform; MAX_BONES] = [Xform::IDENTITY; MAX_BONES];

/// The values written into the frames are forgotten: none of them can be in one any more.
///
/// # Safety
/// Only while [`BUSY`] is held.
unsafe fn forget_written() {
    (*core::ptr::addr_of_mut!(HIST_QN)).fill(0);
    (*core::ptr::addr_of_mut!(HIST_TN)).fill(0);
    (*core::ptr::addr_of_mut!(STUCK_Q)).fill(0);
    (*core::ptr::addr_of_mut!(STUCK_T)).fill(0);
    (*core::ptr::addr_of_mut!(OWN_GEN_Q)).fill(0);
    (*core::ptr::addr_of_mut!(OWN_GEN_T)).fill(0);
}

/// The frame is no longer written; what is left of this module in it is taken out when found.
fn stop_feed() {
    let _ = FEED_DO.compare_exchange(DO_FEED, DO_RESTORE, Ordering::AcqRel, Ordering::Relaxed);
}

/// From the pose detour, after the game's pose and before the arms, for the player's skeleton.
///
/// # Safety
/// `buf` is `skel`'s bone buffer (locals, the root entry, objects) of `n` active bones.
pub unsafe fn pose_body(skel: usize, buf: usize, n: u32, now_us: u64) {
    // The pose call count the frame writes since the last call were marked with.
    let gen = GEN.fetch_add(1, Ordering::Relaxed);
    ORDER_NOW.store(0, Ordering::Relaxed);
    // (Not this module's skeleton, or it is being learnt again right now: nothing is posed
    // here this time. The frame keeps getting the last plan while it is fresh, so one pose
    // skipped does not show; after that this module's values are taken out by themselves.)
    if SKEL.load(Ordering::Acquire) != skel || !plausible(buf) {
        return;
    }
    let size = nm::TRANSFORM_V_SIZE;
    let object = |i: usize| buf + (n as usize + 1 + i) * size;
    let local = |i: usize| buf + i * size;
    let primary = (PRIMARY.load(Ordering::Relaxed) as usize).min(n as usize);
    let head = usize::from(HEAD.load(Ordering::Relaxed));
    let pelvis = usize::from(PELVIS.load(Ordering::Relaxed));
    if head >= primary || pelvis >= primary {
        return;
    }
    let root = usize::from(ROOT.load(Ordering::Relaxed));
    let publish_head = |h: Vec3| {
        if h.is_finite() {
            for (w, v) in GAME_HEAD.iter().zip([h.x, h.y, h.z]) {
                w.store(v.to_bits(), Ordering::Relaxed);
            }
            GAME_HEAD_AT.store(now_us, Ordering::Release);
        }
    };
    // Whether this pose came after a write into a main frame.
    let fed = FED_GEN.load(Ordering::Acquire) == gen;
    let mut mode = MODE.load(Ordering::Relaxed);
    if mode == 2 && TEST_BY_SETTING.load(Ordering::Relaxed) {
        // The test by the setting: begun at its first pose, over after its time.
        let until = TEST_UNTIL.load(Ordering::Relaxed);
        if until == 0 {
            TEST_FROM.store(now_us, Ordering::Relaxed);
            let long = u64::from(TEST_S.load(Ordering::Relaxed)) * 1_000_000;
            TEST_UNTIL.store((now_us + long).max(1), Ordering::Relaxed);
        } else if now_us >= until {
            TEST_BY_SETTING.store(false, Ordering::Relaxed);
            mode = u8::from(FOLLOW_SET.load(Ordering::Relaxed));
            MODE.store(mode, Ordering::Relaxed);
        }
    }
    // The lean the hook gives (none: no headset place, a vehicle, VR off), and what of it is
    // followed (none of a small one).
    // (0.9.111) How long the ped has stood still (none: it walks, or the hook gives no speed).
    let stood_us = {
        let at = SPEED_AT.load(Ordering::Acquire);
        let since = STILL_SINCE.load(Ordering::Relaxed);
        (at != 0 && now_us.saturating_sub(at) <= STALE_US && since != 0)
            .then(|| now_us.saturating_sub(since))
    };
    let speed_given = {
        let at = SPEED_AT.load(Ordering::Acquire);
        at != 0 && now_us.saturating_sub(at) <= STALE_US
    };
    let mut held = false;
    let (given, asked) = match mode {
        1 => {
            let at = LEAN_AT.load(Ordering::Acquire);
            let v = |k: usize| f32::from_bits(LEAN[k].load(Ordering::Relaxed));
            let given = at != 0 && now_us.saturating_sub(at) <= STALE_US;
            let soft = given
                .then(|| Vec3::new(v(0), v(1), v(2)))
                .and_then(soft_lean);
            // (0.9.111) Standing still under a headset in the middle, the body is held in the
            // kept stance with no lean: the game's idle sway does not come back.
            held = given && soft.is_none() && stood_us.is_some_and(|t| t >= HOLD_STILL_US);
            // (alc2) A hand past the arm: the body follows with no lean, so the chest and the
            // shoulder can help it.
            let reach = given && soft.is_none() && !held && reach_wanted(now_us);
            if reach {
                REACH_FORCED.fetch_add(1, Ordering::Relaxed);
            }
            (given, if held || reach { Some(ZERO) } else { soft })
        }
        2 | 3 => (true, Some(bounded_lean(test_lean(now_us)))),
        _ => (false, None),
    };
    // (For the trace: the lean as it was given, before the small ones are left out.)
    let nan3 = Vec3::new(f32::NAN, f32::NAN, f32::NAN);
    let raw = match mode {
        1 if given => {
            let v = |k: usize| f32::from_bits(LEAN[k].load(Ordering::Relaxed));
            Vec3::new(v(0), v(1), v(2))
        }
        2 | 3 => asked.unwrap_or(nan3),
        _ => nan3,
    };
    if !lock() {
        return;
    }
    // SAFETY: only while BUSY is ours.
    let st = &mut *core::ptr::addr_of_mut!(FOLLOW);
    let feed = &mut *core::ptr::addr_of_mut!(FEED);
    let track = &mut *core::ptr::addr_of_mut!(TRACK);
    let orig_ok = &mut *core::ptr::addr_of_mut!(ORIG_OK);
    if RESET.swap(false, Ordering::AcqRel) {
        *st = Follow::NEW;
        feed.n = 0;
        track.fill(0);
        orig_ok.fill(0);
        forget_written();
        FEED_N.store(0, Ordering::Release);
        FEED_DO.store(DO_NOTHING, Ordering::Release);
        ROOT_REF_OK.store(false, Ordering::Relaxed);
        ROOT_EST_OK.store(false, Ordering::Relaxed);
        ROOT_WROTE_US.store(0, Ordering::Relaxed);
    }
    // (sq5) The burst: this pose's row (it is full after the last row's pose).
    let burst = burst_row(gen);
    if burst.is_none()
        && BURST_STATE.load(Ordering::Relaxed) == 1
        && gen.wrapping_sub(BURST_GEN0.load(Ordering::Relaxed)) < 0x8000_0000
    {
        BURST_STATE.store(2, Ordering::Release);
    }
    if let Some(row) = burst {
        row[BURST_P + 7].store(1, Ordering::Relaxed);
        if root < primary {
            row[BURST_P].store(rd_x(local(root)).t.z.to_bits(), Ordering::Relaxed);
        }
    }
    // (sq3) The pelvis's place the pose function gave: this module's, where its place went into
    // a main frame for this pose; else against the default.
    {
        let own_gen_t = &*core::ptr::addr_of!(OWN_GEN_T);
        let hist_t = &*core::ptr::addr_of!(HIST_T);
        let hist_tn = &*core::ptr::addr_of!(HIST_TN);
        // (sq4: the root's place, which carries the pelvis's move now; the pelvis's own place
        // against its default as before.)
        let rt = usize::from(ROOT.load(Ordering::Relaxed));
        let watched = if rt < primary { rt } else { pelvis };
        let now_t = rd_x(local(watched)).t;
        if own_gen_t[watched] == gen && hist_tn[watched] > 0 {
            let mut d = f32::MAX;
            for e in hist_t[watched]
                .iter()
                .take((hist_tn[watched] as usize).min(HIST))
            {
                let e = e.map(f32::from_bits);
                d = d.min((Vec3::new(e[0], e[1], e[2]) - now_t).length());
            }
            P_LAST_OFF.store(d.to_bits(), Ordering::Relaxed);
            (if d < 0.02 { &P_KEPT } else { &P_LOST }).fetch_add(1, Ordering::Relaxed);
        } else if let Some(r) = rest_of(pelvis) {
            let d = (rd_x(local(pelvis)).t - r).length();
            if d.is_finite() {
                P_REST_N.fetch_add(1, Ordering::Relaxed);
                if d > f32::from_bits(P_REST_OFF.load(Ordering::Relaxed)) {
                    P_REST_OFF.store(d.to_bits(), Ordering::Relaxed);
                }
            }
        }
        // The look's contexts are over: the three bones' places in this pose go with it.
        if DUMP_STATE.load(Ordering::Relaxed) == 1 {
            let bones = [
                usize::from(PARENT[pelvis].load(Ordering::Relaxed)),
                pelvis,
                usize::from(SPINE[0].load(Ordering::Relaxed)),
            ];
            for (s, b) in bones.iter().enumerate() {
                let t = if *b < primary {
                    rd_x(local(*b)).t
                } else {
                    Vec3::new(f32::NAN, f32::NAN, f32::NAN)
                };
                for (w, v) in DUMP_POSE[3 * s..3 * s + 3].iter().zip([t.x, t.y, t.z]) {
                    w.store(v.to_bits(), Ordering::Relaxed);
                }
            }
            DUMP_STATE.store(2, Ordering::Release);
        }
    }
    let dt = if st.last_us == 0 {
        0.0
    } else {
        (now_us.saturating_sub(st.last_us) as f32 / 1_000_000.0).min(MAX_STEP_S)
    };
    st.last_us = now_us;
    let mut stop_now =
        GAVE_UP.load(Ordering::Relaxed) || now_us < PAUSE_UNTIL.load(Ordering::Relaxed);
    let doing = FEED_DO.load(Ordering::Relaxed);
    let since_touch = now_us.saturating_sub(LAST_TOUCH_US.load(Ordering::Relaxed));
    // No value of this module can be in this pose.
    let clean = doing != DO_FEED && since_touch > CLEAN_US;
    let posed_head = rd_x(object(head)).t;
    // (sq5) How far up this pose has to go to be the game's own (a root write is near).
    let posed_dz = root_dz(lowest_foot(|b| rd_x(object(b)).t, primary), now_us);
    if !st.on {
        // (0.9.111) With the speed given, the stance is the pose of a ped that has stood still
        // for a moment, not one in the middle of a stride (the body was held in it afterwards);
        // with none kept yet, one with the head at rest (not the bend of a landing).
        let settled = if st.kept {
            st.calm = Calm::NEW;
            !speed_given || stood_us.is_some_and(|t| t >= STAND_US)
        } else if clean && upright(posed_head, rd_x(object(pelvis)).t) {
            st.calm.step(posed_head.z, now_us)
        } else {
            // (Lying, falling: that is not a stance, and the time starts when it is up again.)
            st.calm = Calm::NEW;
            true
        };
        if clean && settled && posed_head.is_finite() {
            // The game's own pose: its stance, when it stands or crouches. Lying or falling
            // there is none (and the one from before is no longer true).
            let p = rd_x(object(pelvis));
            if p.t.is_finite() && p.q.iter().all(|v| v.is_finite()) {
                st.kept = upright(posed_head, p.t);
                if st.kept {
                    st.head = posed_head;
                    st.pelvis = p;
                    NOW_KEPT_Z.store(posed_head.z.to_bits(), Ordering::Relaxed);
                    // (0.9.104) And the spine joints' own turns in that pose.
                    let ns = (N_SPINE.load(Ordering::Relaxed) as usize).min(MAX_SPINE);
                    st.spine_n = 0;
                    for k in 0..ns {
                        let b = usize::from(SPINE[k].load(Ordering::Relaxed));
                        let par = usize::from(PARENT[b.min(MAX_BONES - 1)].load(Ordering::Relaxed));
                        if b >= primary || par >= primary {
                            break;
                        }
                        let l = relative(rd_x(object(par)), rd_x(object(b)));
                        if !l.q.iter().all(|v| v.is_finite()) {
                            break;
                        }
                        st.spine_q[k] = l.q;
                        st.spine_n = k + 1;
                    }
                    // (0.9.160) And the right hand (on the wheel, in a seat).
                    let hand = WHEEL_BONE.load(Ordering::Relaxed);
                    let x = (hand < n).then(|| rd_x(object(hand as usize)));
                    let x = x.filter(|x| x.t.is_finite() && x.q.iter().all(|v| v.is_finite()));
                    if let Some(x) = x {
                        let v = [x.q[0], x.q[1], x.q[2], x.q[3], x.t.x, x.t.y, x.t.z];
                        for (w, v) in WHEEL_HAND.iter().zip(v) {
                            w.store(v.to_bits(), Ordering::Relaxed);
                        }
                    }
                    WHEEL_OK.store(x.is_some(), Ordering::Release);
                    // (0.9.109) And the stance's bones as they are in it.
                    st.root = (root < primary)
                        .then(|| (rd_x(local(root)).t, rd_x(object(root)).t))
                        .filter(|(l, o)| o.is_finite() && (*l - *o).length() < 0.01)
                        .map(|(_, o)| o);
                    st.foot = lowest_foot(|b| rd_x(object(b)).t, primary);
                    st.stance_ok = true;
                    for s in 0..N_STANCE {
                        if let Some(b) = stance_bone(s, ns).filter(|b| *b < primary) {
                            let x = rd_x(object(b));
                            if x.t.is_finite() && x.q.iter().all(|v| v.is_finite()) {
                                st.stance[s] = x;
                            } else {
                                st.stance_ok = false;
                            }
                        }
                    }
                    // (sq5) A pose with a root write near: its root may still be what the game
                    // made of this module's (real9b: the stance was kept 0.2 m too low, and the
                    // game "changed the stance" when its own came back). The stance goes to
                    // where its lowest foot is at the reference's height. With no root write
                    // near, the pose gives the reference.
                    if posed_dz != 0.0 {
                        st.head.z += posed_dz;
                        st.pelvis.t.z += posed_dz;
                        if let Some(r) = st.root.as_mut() {
                            r.z += posed_dz;
                        }
                        st.foot = st.foot.map(|z| z + posed_dz);
                        for x in st.stance.iter_mut() {
                            x.t.z += posed_dz;
                        }
                        NOW_KEPT_Z.store(st.head.z.to_bits(), Ordering::Relaxed);
                        let far = posed_dz.abs();
                        KEPT_FIX_LAST.store(posed_dz.to_bits(), Ordering::Relaxed);
                        if far > f32::from_bits(KEPT_FIX_MOST.load(Ordering::Relaxed)) {
                            KEPT_FIX_MOST.store(far.to_bits(), Ordering::Relaxed);
                        }
                        if far > 0.005 {
                            N_KEPT_FIX.fetch_add(1, Ordering::Relaxed);
                        }
                    } else if root < primary {
                        root_ref_take(
                            lowest_foot(|b| rd_x(object(b)).t, primary),
                            rd_x(object(root)).t,
                            now_us,
                        );
                    }
                } else {
                    N_LYING.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if doing == DO_RESTORE && since_touch > RESTORE_US {
            // Nothing of this module was found in a frame for long: no more looking.
            FEED_DO.store(DO_NOTHING, Ordering::Release);
            FEED_N.store(0, Ordering::Release);
            feed.n = 0;
            track.fill(0);
            orig_ok.fill(0);
            forget_written();
        }
        if asked.is_some() && !stop_now {
            if st.kept && (clean || now_us.saturating_sub(st.ended_us) <= REUSE_US) {
                st.on = true;
                st.start = true;
                st.asked_us = now_us;
                st.back_from_us = 0;
                st.has_goal = false;
                st.fights = 0;
                N_STARTS.fetch_add(1, Ordering::Relaxed);
                if !clean {
                    N_REUSED.fetch_add(1, Ordering::Relaxed);
                }
            } else {
                N_WAITED.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !st.on {
            // The game's pose stays, here and in the twins. While something of this module may
            // still be in the pose, the eye point gets the kept head.
            publish_head(if clean || !st.kept {
                Vec3::new(posed_head.x, posed_head.y, posed_head.z + posed_dz)
            } else {
                st.head
            });
            // (sq5) The estimate of the last pose that followed is no longer true by now.
            if !root_dirty(now_us) {
                ROOT_EST_OK.store(false, Ordering::Relaxed);
            }
            if let Some(row) = burst {
                row[BURST_P + 6].store(
                    (u32::from(clean) << 5)
                        | (u32::from(stop_now) << 6)
                        | (u32::from(st.kept) << 7)
                        | (u32::from(!ROOT_OFF.load(Ordering::Relaxed)) << 8),
                    Ordering::Relaxed,
                );
            }
            PLAN_AT.store(0, Ordering::Release);
            LAST_DROP.store(0, Ordering::Relaxed);
            LAST_BEND.store(0, Ordering::Relaxed);
            NOW_STATE.store(0, Ordering::Relaxed);
            for w in NOW_APPLIED.iter() {
                w.store(0, Ordering::Relaxed);
            }
            if trace_due(now_us) {
                let what = if stop_now {
                    T_STOPPED
                } else if asked.is_some() {
                    T_WAITS
                } else if !given {
                    T_NO_LEAN
                } else {
                    T_GAME
                };
                let state = what
                    | if st.kept { T_KEPT } else { 0 }
                    | if clean { T_CLEAN } else { 0 }
                    | if fed { T_FED } else { 0 };
                let head = if st.kept { posed_head - st.head } else { nan3 };
                let calls = gen.wrapping_sub(TRACE_GEN.swap(gen, Ordering::Relaxed)) as f32;
                let mut more = [f32::NAN; 9];
                more[8] = calls;
                trace_put(
                    now_us,
                    state,
                    raw,
                    ZERO,
                    head,
                    [f32::NAN; 6],
                    0.0,
                    0.0,
                    more,
                    0,
                );
            }
            BUSY.store(false, Ordering::Release);
            return;
        }
    }
    let old = &mut *core::ptr::addr_of_mut!(OLD);
    let base = &mut *core::ptr::addr_of_mut!(BASE);
    let new = &mut *core::ptr::addr_of_mut!(NEW);
    let moved = &mut *core::ptr::addr_of_mut!(MOVED);
    for (i, o) in old.iter_mut().enumerate().take(primary) {
        *o = rd_x(object(i));
    }
    // (For the trace: how far the pose function left the joints from where the last pose wrote
    // them; `new` still holds that pose's.)
    let back = {
        let was = st.has_goal && fed;
        let off = |i: usize| {
            if was && i < primary {
                (old[i].t - new[i].t).length()
            } else {
                f32::NAN
            }
        };
        let leg = |k: usize| usize::from(LEGS[k].load(Ordering::Relaxed));
        [
            off(head),
            off(pelvis),
            off(leg(1)),
            off(leg(4)),
            off(leg(2)),
            off(leg(5)),
        ]
    };
    // The layout as read: a spine joint's object is its parent's followed by its local.
    let n_spine = (N_SPINE.load(Ordering::Relaxed) as usize).min(MAX_SPINE);
    if n_spine > 0 {
        let s0 = usize::from(SPINE[0].load(Ordering::Relaxed));
        let p = usize::from(PARENT[s0.min(MAX_BONES - 1)].load(Ordering::Relaxed));
        if s0 < primary && p < primary {
            let l = rd_x(local(s0));
            if ((old[p].t + rotate(old[p].q, l.t)) - old[s0].t).length() > 0.01 {
                MISFIT.fetch_add(1, Ordering::Relaxed);
                st.end(now_us);
                stop_feed();
                PLAN_AT.store(0, Ordering::Release);
                NOW_STATE.store(0, Ordering::Relaxed);
                BUSY.store(false, Ordering::Release);
                return;
            }
        }
    }
    // The game's pose: where the pose shows a value this module wrote into the frame, the
    // game's own value found in the frame stands in for it; the bones below go with them.
    base[..primary].copy_from_slice(&old[..primary]);
    moved[..primary].fill(false);
    let (mut took, mut lost) = (0u32, 0u32);
    if feed.n > 0 {
        let orig_q = &mut *core::ptr::addr_of_mut!(ORIG_Q);
        let eq_gen_q = &*core::ptr::addr_of!(EQ_GEN_Q);
        let orig_t = &*core::ptr::addr_of!(ORIG_T);
        let hist_q = &*core::ptr::addr_of!(HIST_Q);
        let hist_t = &*core::ptr::addr_of!(HIST_T);
        let hist_qn = &*core::ptr::addr_of!(HIST_QN);
        let hist_tn = &*core::ptr::addr_of!(HIST_TN);
        let own_gen_q = &*core::ptr::addr_of!(OWN_GEN_Q);
        let own_gen_t = &*core::ptr::addr_of!(OWN_GEN_T);
        let mut own: [Option<Xform>; FEED_MAX] = [None; FEED_MAX];
        for k in 0..feed.n.min(FEED_MAX) {
            let b = usize::from(feed.bone[k]);
            if b >= primary {
                continue;
            }
            let now = rd_x(local(b));
            let q_like = orig_ok[b] & 1 != 0
                && (hist_like(&hist_q[b], hist_qn[b], &now.q, 1e-5)
                    || hist_like(&hist_q[b], hist_qn[b], &now.q.map(|v| -v), 1e-5));
            let t_like = feed.place[k]
                && orig_ok[b] & 2 != 0
                && hist_like(&hist_t[b], hist_tn[b], &[now.t.x, now.t.y, now.t.z], 1e-4);
            // 0.9.99: a bone this module wrote into the frame for this very pose is never the
            // game's own here, whatever the pose shows. (The pose function often gives such a
            // value back a hair off, or an earlier one of this module's: taken for the game's,
            // it made the spine drift crooked under a head that stayed in its place, and the
            // feed's watch saw "nothing kept".) Its game's value is the one taken from the frame.
            let q_wrote = orig_ok[b] & 1 != 0 && own_gen_q[b] == gen;
            let t_wrote = feed.place[k] && orig_ok[b] & 2 != 0 && own_gen_t[b] == gen;
            let (q_in, t_in) = (q_like || q_wrote, t_like || t_wrote);
            // (0.9.104) While the spine is taken from the kept stance: a spine joint whose
            // value at the animated stage was the very one this module writes has that value
            // in the game too (the stage makes the frame anew: the two are the same). Without
            // this the value kept as the game's would stay whatever it last was.
            if q_wrote
                && st.shaped
                && eq_gen_q[b] == gen
                && (0..MAX_SPINE).any(|s| usize::from(SPINE[s].load(Ordering::Relaxed)) == b)
            {
                orig_q[b] = feed.local[k].q;
            }
            if q_in || t_in {
                let [x, y, z] = orig_t[b];
                own[k] = Some(Xform {
                    q: if q_in { orig_q[b] } else { now.q },
                    t: if t_in { Vec3::new(x, y, z) } else { now.t },
                });
            }
            if q_like || t_like {
                if !(q_wrote || t_wrote) {
                    // An older value of this module's, in a bone it no longer writes.
                    took += 1;
                    B_TOOK[b].fetch_add(1, Ordering::Relaxed);
                }
            }
            if q_wrote || t_wrote {
                // The feed's watch: did the pose start from what was written? Kept: the value
                // shown is this module's (bit for bit, or nearly, or clearly nearer it than the
                // game's). Lost: it is the game's own, or something else.
                let (d_own, d_game) = if q_wrote {
                    let apart = |x: [f32; 4]| angle(qnorm(qmul(conj(x), now.q)));
                    let mut d = f32::MAX;
                    for e in hist_q[b].iter().take((hist_qn[b] as usize).min(HIST)) {
                        d = d.min(apart(e.map(f32::from_bits)));
                    }
                    (
                        d,
                        if orig_ok[b] & 1 != 0 {
                            apart(orig_q[b])
                        } else {
                            f32::MAX
                        },
                    )
                } else {
                    let far = |x: [f32; 3]| (Vec3::new(x[0], x[1], x[2]) - now.t).length();
                    let mut d = f32::MAX;
                    for e in hist_t[b].iter().take((hist_tn[b] as usize).min(HIST)) {
                        d = d.min(far(e.map(f32::from_bits)));
                    }
                    (
                        d,
                        if orig_ok[b] & 2 != 0 {
                            far(orig_t[b])
                        } else {
                            f32::MAX
                        },
                    )
                };
                let exact = if q_wrote { q_like } else { t_like };
                if exact || d_own < LOST_NEAR || d_own < 0.5 * d_game {
                    took += 1;
                    B_TOOK[b].fetch_add(1, Ordering::Relaxed);
                    if !exact {
                        B_LOST_OWN[b].fetch_add(1, Ordering::Relaxed);
                    }
                } else {
                    lost += 1;
                    B_LOST[b].fetch_add(1, Ordering::Relaxed);
                    if d_game < LOST_NEAR {
                        B_LOST_GAME[b].fetch_add(1, Ordering::Relaxed);
                    }
                }
                if !exact {
                    B_LAST_OWN[b].store(d_own.to_bits(), Ordering::Relaxed);
                    B_LAST_GAME[b].store(d_game.to_bits(), Ordering::Relaxed);
                }
            }
        }
        if own.iter().any(Option::is_some) {
            F_RECOVERED.fetch_add(1, Ordering::Relaxed);
            for k in 0..primary {
                let i = usize::from(ORDER[k].load(Ordering::Relaxed));
                if i >= primary {
                    continue;
                }
                let p = usize::from(PARENT[i].load(Ordering::Relaxed));
                let mine = (0..feed.n.min(FEED_MAX))
                    .find(|&j| usize::from(feed.bone[j]) == i)
                    .and_then(|j| own[j]);
                if p >= primary {
                    // (sq4) A bone with no parent (the root): its local is its object.
                    if let Some(l) = mine {
                        base[i] = l;
                        moved[i] = true;
                    }
                    continue;
                }
                if let Some(l) = mine {
                    base[i] = compose(base[p], l);
                    moved[i] = true;
                } else if moved[p] {
                    base[i] = compose(base[p], relative(old[p], old[i]));
                    moved[i] = true;
                }
            }
        }
    }
    // 0.9.104: the frame's own pose, for the report, and whether its upper body is one to plan
    // from. Where its shape (the head from the pelvis) is far from the kept stance's, the spine
    // joints' turns are taken from the kept stance instead: the head's goal is met with a spine
    // that is a spine, whatever the frame held. The frame's own turns stay what this module's
    // are compared with for the feed.
    // (sq4) The root the pelvis hangs from, as the game has it, and the pelvis's place on it
    // (the game's own: the pose function takes no other). The root carries the pelvis's move
    // only where its local reads as its object.
    let root_fits = root < primary && {
        let l = rd_x(local(root));
        (l.t - old[root].t).length() < 0.01 && angle(qnorm(qmul(conj(l.q), old[root].q))) < 0.02
    };
    if root < primary && !root_fits {
        ROOT_MISFIT.fetch_add(1, Ordering::Relaxed);
    }
    // (sq5) With a root write near, the root's place of the game's pose as recovered is not
    // the game's own (the frame's answers to what this module wrote). The whole pose below the
    // root goes to where its lowest foot is at the reference's height, the root's x and y the
    // reference's: the game's turns (clean) say how high its hips are over its feet.
    let est_off = ROOT_EST_OFF.load(Ordering::Relaxed);
    let ref_ok = ROOT_REF_OK.load(Ordering::Relaxed);
    let root_on = root_fits && !ROOT_OFF.load(Ordering::Relaxed) && (est_off || ref_ok);
    let was_root_z = if root < primary {
        base[root].t.z
    } else {
        f32::NAN
    };
    let was_foot = lowest_foot(|b| base[b].t, primary);
    let mut estimated = false;
    // (0.9.169) With that estimate off, the root's place is the one of the kept stance: the
    // place found in the frame wanders off (0.5 m in seconds with the phone out), and it was
    // taken for "the game took the body away" and put back into the frame: the body showed for a
    // moment half a metre ahead of the view, about once every 2 s.
    let shift = if !root_fits || !root_dirty(now_us) {
        None
    } else if est_off {
        // (Its height goes by the lowest foot, as the game's own crouch lowers the root; only
        // while the ped stands still: a walking one lifts them.)
        let up = match (st.foot, was_foot) {
            (Some(kept), Some(now)) => (kept - now) * st.still_w,
            _ => 0.0,
        };
        st.root
            .filter(|_| st.kept)
            .map(|r| Vec3::new(r.x - base[root].t.x, r.y - base[root].t.y, up))
    } else if ref_ok {
        let r = |k: usize| f32::from_bits(ROOT_REF[k].load(Ordering::Relaxed));
        was_foot.map(|fz| Vec3::new(r(0) - base[root].t.x, r(1) - base[root].t.y, r(2) - fz))
    } else {
        None
    };
    {
        if let Some(shift) = shift {
            if shift.is_finite() {
                let under = &mut *core::ptr::addr_of_mut!(UNDER);
                under[..primary].fill(false);
                for k in 0..primary {
                    let i = usize::from(ORDER[k].load(Ordering::Relaxed));
                    if i >= primary {
                        continue;
                    }
                    let p = usize::from(PARENT[i].load(Ordering::Relaxed));
                    if i == root || (p < primary && under[p]) {
                        under[i] = true;
                        base[i].t = base[i].t + shift;
                        moved[i] = true;
                    }
                }
                estimated = true;
                let e = base[root].t;
                for (w, v) in ROOT_EST.iter().zip([e.x, e.y, e.z]) {
                    w.store(v.to_bits(), Ordering::Relaxed);
                }
                let far = shift.length();
                N_EST.fetch_add(1, Ordering::Relaxed);
                EST_LAST.store(far.to_bits(), Ordering::Relaxed);
                if far > f32::from_bits(EST_MOST.load(Ordering::Relaxed)) {
                    EST_MOST.store(far.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }
    ROOT_EST_OK.store(estimated, Ordering::Relaxed);
    if let Some(row) = burst {
        row[BURST_P + 2].store(was_root_z.to_bits(), Ordering::Relaxed);
        row[BURST_P + 3].store(was_foot.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
        if estimated {
            row[BURST_P + 4].store(base[root].t.z.to_bits(), Ordering::Relaxed);
        }
    }
    let frame_head = base[head].t;
    let frame_pelvis = base[pelvis];
    let pelvis_on_root = if root_fits {
        relative(base[root], frame_pelvis).t
    } else {
        ZERO
    };
    let mut spine_game = [Xform::IDENTITY; MAX_SPINE];
    let mut spine_swapped = false;
    let mut stance_game: [Option<Xform>; N_STANCE] = [None; N_STANCE];
    if st.on && st.kept {
        let off = ((frame_head - frame_pelvis.t) - (st.head - st.pelvis.t)).length();
        if off.is_finite() {
            if off > f32::from_bits(MAX_SHAPE_OFF.load(Ordering::Relaxed)) {
                MAX_SHAPE_OFF.store(off.to_bits(), Ordering::Relaxed);
            }
            st.shaped = n_spine > 0
                && st.spine_n == n_spine
                && (off > SHAPE_MAX_M || (st.shaped && off > SHAPE_BACK_M));
        }
        if st.shaped {
            N_SHAPE.fetch_add(1, Ordering::Relaxed);
            spine_swapped = true;
            // (`new` is free here: the frame's pose goes there while `base` is made again.)
            new[..primary].copy_from_slice(&base[..primary]);
            for k in 0..primary {
                let i = usize::from(ORDER[k].load(Ordering::Relaxed));
                if i >= primary {
                    continue;
                }
                let p = usize::from(PARENT[i].load(Ordering::Relaxed));
                if p >= primary {
                    continue;
                }
                let was = relative(new[p], new[i]);
                let joint =
                    (0..n_spine).find(|&s| usize::from(SPINE[s].load(Ordering::Relaxed)) == i);
                if let Some(s) = joint {
                    spine_game[s] = was;
                    base[i] = compose(
                        base[p],
                        Xform {
                            q: st.spine_q[s],
                            t: was.t,
                        },
                    );
                    moved[i] = true;
                } else if moved[p] {
                    base[i] = compose(base[p], was);
                    moved[i] = true;
                }
            }
        }
    }
    if fed {
        POSES_FED.fetch_add(1, Ordering::Relaxed);
        F_TOOK.fetch_add(took, Ordering::Relaxed);
        F_LOST.fetch_add(lost, Ordering::Relaxed);
        if took == 0 && lost >= FEED_MISS_BONES {
            if F_MISSES_IN_ROW.fetch_add(1, Ordering::Relaxed) + 1 >= FEED_GIVE_UP {
                // The pose function does not start from what is written: the clothes would not
                // follow a body moved here. Outside the tests the body stops following too.
                if !F_GAVE_UP.swap(true, Ordering::Relaxed) {
                    F_GAVE_AT.store(WRITES.load(Ordering::Relaxed).max(1), Ordering::Relaxed);
                    F_GAVE_LOST.store(lost, Ordering::Relaxed);
                }
                if mode == 1 {
                    GAVE_UP.store(true, Ordering::Relaxed);
                }
            }
        } else if took > 0 {
            F_MISSES_IN_ROW.store(0, Ordering::Relaxed);
        }
    } else {
        POSES_UNFED.fetch_add(1, Ordering::Relaxed);
    }
    // The game took the body somewhere else (a fall, a climb, a seat): it is the game's for a
    // while, and the stance is taken again after.
    let seated = SEATED.load(Ordering::Relaxed);
    if st.kept && !stop_now && !seated {
        // (0.9.109: read from the frame's pose, the game's own: standing still the pelvis in
        // the pose is this module's, the kept one.)
        let d = frame_pelvis.t - st.pelvis.t;
        let tipped = tilt(qmul(frame_pelvis.q, conj(st.pelvis.q))) > TILT_MAX;
        let away = libm::sqrtf(d.x * d.x + d.y * d.y) > AWAY_SIDE_M || d.z > AWAY_UP_M;
        if tipped || away {
            (if tipped { &N_TIPPED } else { &N_AWAY }).fetch_add(1, Ordering::Relaxed);
            let k = AWAY_COUNT.load(Ordering::Relaxed);
            let rt = if root < primary { base[root].t } else { nan3 };
            let o = old[pelvis].t - st.pelvis.t;
            let t = tilt(qmul(frame_pelvis.q, conj(st.pelvis.q)));
            let v = [d.x, d.y, d.z, t, rt.x, rt.y, rt.z, o.x, o.y, o.z];
            for (w, v) in AWAY[k as usize % AWAY_N].iter().zip(v) {
                w.store(v.to_bits(), Ordering::Relaxed);
            }
            AWAY[k as usize % AWAY_N][10].store(
                (u32::from(estimated) << 2) | (u32::from(stood_us.is_some()) << 1) | u32::from(fed),
                Ordering::Relaxed,
            );
            AWAY[k as usize % AWAY_N][11].store(took | (lost << 16), Ordering::Relaxed);
            AWAY_COUNT.store(k.wrapping_add(1), Ordering::Release);
            PAUSE_UNTIL.store(now_us + PAUSE_US, Ordering::Relaxed);
            st.kept = false;
            stop_now = true;
        }
    }
    // 0.9.109: the game changed the stance (its own crouch, or up again from it): the frame's
    // pelvis stays well below or above the kept one. The body is the game's for a moment, and
    // the stance is taken again from the new pose (where it is one to keep). Lower only counts
    // while this module has not lowered the pelvis itself for a while: its own crouch may come
    // back in the frame.
    if st.kept && !stop_now && !seated {
        if !(st.own_drop < STANCE_OWN_M) {
            st.lowered_us = now_us;
        }
        let dz = frame_pelvis.t.z - st.pelvis.t.z;
        let quiet = now_us.saturating_sub(st.lowered_us) > STANCE_QUIET_US;
        st.own_top = if quiet {
            st.own_drop
        } else {
            st.own_top.max(st.own_drop)
        };
        if stance_left(dz, st.own_top, quiet) {
            if st.stance_off_us == 0 {
                st.stance_off_us = now_us.max(1);
            }
            if now_us.saturating_sub(st.stance_off_us) > STANCE_US {
                N_STANCE_CHG.fetch_add(1, Ordering::Relaxed);
                PAUSE_UNTIL.store(now_us + PAUSE_US, Ordering::Relaxed);
                st.stance_off_us = 0;
                st.kept = false;
                stop_now = true;
            }
        } else {
            st.stance_off_us = 0;
        }
    }
    // The pose keeps coming back far from where the head was written to be: something else
    // moves what this module writes. The body is the game's for a while; again and again within
    // a short time, for good.
    if fed && took > 0 && st.has_goal && !stop_now && !seated {
        let off = (old[head].t - st.goal).length();
        if off.is_finite() && off > f32::from_bits(MAX_POSE_OFF.load(Ordering::Relaxed)) {
            MAX_POSE_OFF.store(off.to_bits(), Ordering::Relaxed);
        }
        if off > FIGHT_M {
            st.fights += 1;
        } else {
            st.fights = 0;
        }
        if st.fights >= FIGHT_POSES {
            st.fights = 0;
            N_FIGHTS.fetch_add(1, Ordering::Relaxed);
            let slot = st.n_fought % FIGHT_TIMES;
            let oldest = st.fought[slot];
            st.fought[slot] = now_us;
            st.n_fought += 1;
            if st.n_fought >= FIGHT_TIMES && now_us.saturating_sub(oldest) <= FIGHT_SPAN_US {
                GAVE_UP.store(true, Ordering::Relaxed);
            }
            PAUSE_UNTIL.store(now_us + 3 * PAUSE_US, Ordering::Relaxed);
            st.kept = false;
            stop_now = true;
        }
    }
    // 0.9.109: standing still, the plan starts from the kept stance, not from the frame's
    // pose: the pelvis, the spine and the legs are the kept ones (the other bones go with them,
    // each with its own local). The frame's pose under a headset that stands still is the
    // game's idle sway, and, in the real game while turning with the stick, values that are
    // neither the game's nor this module's: planned from, the body swayed, and folded. Walking
    // (the hook gives the ped's speed), the frame's pose is the base again: the legs are the
    // game's. No speed given: as before, always the frame's.
    {
        let at = SPEED_AT.load(Ordering::Acquire);
        let speed = if at != 0 && now_us.saturating_sub(at) <= STALE_US {
            f32::from_bits(SPEED.load(Ordering::Relaxed))
        } else {
            f32::NAN
        };
        if speed.is_nan() || speed > WALK_ON_MPS {
            st.walking = true;
        } else if speed < WALK_OFF_MPS {
            st.walking = false;
        }
        let will_follow = !stop_now
            && (asked.is_some() || (given && now_us.saturating_sub(st.asked_us) <= HOLD_US));
        let still = will_follow && st.kept && st.stance_ok && !st.walking && !speed.is_nan();
        let step = dt / STILL_BLEND_S;
        st.still_w = if still {
            (st.still_w + step).min(1.0)
        } else {
            (st.still_w - step).max(0.0)
        };
        if stop_now || !st.kept {
            st.still_w = 0.0;
        }
    }
    NOW_STILL.store(st.still_w.to_bits(), Ordering::Relaxed);
    if st.still_w > 0.0 {
        N_STILL.fetch_add(1, Ordering::Relaxed);
        let w = ease(st.still_w, 0.0, 1.0);
        let slot = |i: usize| (0..N_STANCE).find(|&s| stance_bone(s, n_spine) == Some(i));
        // (`new` is free here: the base so far goes there while `base` is made again.)
        new[..primary].copy_from_slice(&base[..primary]);
        if usize::from(PARENT[pelvis].load(Ordering::Relaxed)) >= primary {
            base[pelvis] = mix(new[pelvis], st.stance[0], w);
            moved[pelvis] = true;
        }
        for k in 0..primary {
            let i = usize::from(ORDER[k].load(Ordering::Relaxed));
            if i >= primary {
                continue;
            }
            let p = usize::from(PARENT[i].load(Ordering::Relaxed));
            if p >= primary {
                continue;
            }
            let was = relative(new[p], new[i]);
            if let Some(s) = slot(i) {
                // (The game's own local, for the feed: the frame's, also where the spine was
                // already taken from the kept turns.)
                stance_game[s] = Some(if spine_swapped && (1..=MAX_SPINE).contains(&s) {
                    spine_game[s - 1]
                } else {
                    was
                });
                base[i] = mix(new[i], st.stance[s], w);
                moved[i] = true;
            } else if moved[p] {
                base[i] = compose(base[p], was);
                moved[i] = true;
            }
        }
    }
    // The head's goal: the kept head plus the lean applied. The game's own head as worked out
    // here only says where the hand-over starts from and ends at, never where the goal is.
    let game_off = if st.kept {
        let o = base[head].t - st.head;
        if o.is_finite() {
            o
        } else {
            ZERO
        }
    } else {
        ZERO
    };
    let began = if mode == 1 { st.start } else { false };
    if st.start {
        st.start = false;
        st.applied = ZERO;
        st.bias = game_off;
    }
    let asked = if stop_now { None } else { asked };
    if asked.is_some() {
        st.asked_us = now_us;
    }
    // Once following, the body goes on a while after the lean became small (not when the hook
    // gives none at all).
    let following =
        asked.is_some() || (!stop_now && given && now_us.saturating_sub(st.asked_us) <= HOLD_US);
    st.applied = approach(st.applied, asked.unwrap_or(ZERO), RATE_MPS * dt);
    if following {
        st.back_from_us = 0;
        st.bias = approach(st.bias, ZERO, HAND_MPS * dt);
        let off = if st.kept {
            (frame_head - st.head).length()
        } else {
            0.0
        };
        if off.is_finite() && off > f32::from_bits(MAX_GAME_OFF.load(Ordering::Relaxed)) {
            MAX_GAME_OFF.store(off.to_bits(), Ordering::Relaxed);
        }
        let low = st.pelvis.t.z - frame_pelvis.t.z;
        if st.kept && low > f32::from_bits(MAX_GAME_LOW.load(Ordering::Relaxed)) {
            MAX_GAME_LOW.store(low.to_bits(), Ordering::Relaxed);
        }
    } else {
        if st.back_from_us == 0 {
            st.back_from_us = now_us.max(1);
        }
        st.bias = approach(st.bias, game_off, HAND_MPS * dt);
    }
    // Handed back: the game's pose stands again.
    let done = !following
        && (stop_now
            || !st.kept
            || (st.applied.length() < 1e-4 && (st.bias - game_off).length() < 0.005)
            || now_us.saturating_sub(st.back_from_us) > HAND_BACK_US);
    let goal = if done {
        base[head].t
    } else {
        st.head + st.applied + st.bias
    };
    let goal = if goal.is_finite() { goal } else { base[head].t };
    let (lo, hi) = if done {
        (0.0, 0.0)
    } else {
        let (lo, hi) = drop_room(st.pelvis.t.z, base[pelvis].t.z);
        // (And never so low that the head's reader, head.rs `standing`, takes the body for
        // fallen: the arms would stop and the body be hidden.)
        (lo, hi.min((base[pelvis].t.z + PELVIS_FLOOR_M).max(0.0)))
    };
    let mut j = Joints {
        spine: [ZERO; MAX_SPINE],
        n_spine,
        head: base[head].t,
        legs: [None; 2],
    };
    for k in 0..n_spine {
        let b = usize::from(SPINE[k].load(Ordering::Relaxed));
        j.spine[k] = base[b.min(primary - 1)].t;
    }
    for s in 0..2 {
        let b = |k: usize| usize::from(LEGS[3 * s + k].load(Ordering::Relaxed));
        if b(0) < primary && b(1) < primary && b(2) < primary {
            j.legs[s] = Some(Leg {
                hip: base[b(0)].t,
                knee: base[b(1)].t,
                foot: base[b(2)].t,
            });
        }
    }
    // The squat's tip only as far as the body is planned from the kept stance (standing
    // still): a walking body (or one a room step pushes) goes straight down.
    let p = plan_with(&j, goal, lo, hi, ease(st.still_w, 0.0, 1.0));
    if !p.head.is_finite() {
        st.end(now_us);
        stop_feed();
        publish_head(if st.kept { st.head } else { posed_head });
        PLAN_AT.store(0, Ordering::Release);
        NOW_STATE.store(0, Ordering::Relaxed);
        BUSY.store(false, Ordering::Release);
        return;
    }
    // (alc1) The reach help: the chest's turn and the shoulders' towards a hand past the arm.
    let (p, shrug) = reach_help(p, &base[..], primary, n_spine, !done, following, dt, now_us);
    // (sq4) The root's move: to where the new pelvis is the game's own place away from it.
    let root_move = if root_on {
        let np = match delta_of(&p, CLASS[pelvis].load(Ordering::Relaxed)) {
            Some(d) => d.apply(base[pelvis]),
            None => base[pelvis],
        };
        let m = np.t - rotate(base[root].q, pelvis_on_root) - base[root].t;
        m.is_finite().then_some(m)
    } else {
        None
    };
    if let Some(m) = root_move {
        let far = m.length();
        ROOT_LAST.store(far.to_bits(), Ordering::Relaxed);
        if far > f32::from_bits(ROOT_MOST.load(Ordering::Relaxed)) {
            ROOT_MOST.store(far.to_bits(), Ordering::Relaxed);
        }
        if far > FEED_MOVE {
            N_ROOT.fetch_add(1, Ordering::Relaxed);
        }
    }
    // The primary bones: objects, then their locals from the new objects.
    for i in 0..primary {
        let class = CLASS[i].load(Ordering::Relaxed);
        new[i] = match delta_of(&p, class) {
            Some(d) => d.apply(base[i]),
            None => match root_move {
                Some(m) if class == C_ROOT => Xform {
                    q: base[i].q,
                    t: base[i].t + m,
                },
                _ => base[i],
            },
        };
        // (alc1) What hangs from a shoulder turned towards its hand.
        if let Some(d) = shrug_of(&shrug, i, primary) {
            new[i] = d.apply(new[i]);
        }
        if moved[i] || class != C_NONE {
            wr_x(object(i), new[i]);
        }
    }
    let mut n_feed = 0;
    let mut over = 0;
    for k in 0..primary {
        let i = usize::from(ORDER[k].load(Ordering::Relaxed));
        if i >= primary || (CLASS[i].load(Ordering::Relaxed) == C_NONE && !moved[i]) {
            continue;
        }
        let par = usize::from(PARENT[i].load(Ordering::Relaxed));
        // (sq4) The root (no parent): its local is its object.
        let is_root = par >= primary && i == root && root_fits;
        if par >= primary && !is_root {
            continue;
        }
        let l = if is_root {
            new[i]
        } else {
            relative(new[par], new[i])
        };
        if l.q.iter().all(|v| v.is_finite()) && l.t.is_finite() {
            let at = local(i);
            let lt = rd_x(at);
            // Only where the local reads as the object's piece (else the layout is not as thought).
            if lt.t.is_finite() {
                wr_x(at, l);
            }
            // Into the frame: what differs from the game's own local. From then on, for as long
            // as the body follows, the bone stays in the list: when its local no longer differs,
            // an older value of this module still found in a frame is taken out (so a frame the
            // game does not make again never keeps an older body).
            // (With the frame's own turn where the spine was taken from the kept stance.)
            let games = if is_root {
                base[i]
            } else if let Some(g) = (0..N_STANCE)
                .find(|&s| stance_game[s].is_some() && stance_bone(s, n_spine) == Some(i))
                .and_then(|s| stance_game[s])
            {
                g
            } else if spine_swapped {
                (0..n_spine)
                    .find(|&s| usize::from(SPINE[s].load(Ordering::Relaxed)) == i)
                    .map_or(relative(base[par], base[i]), |s| spine_game[s])
            } else {
                relative(base[par], base[i])
            };
            let (turn, place) = local_changed(games, l);
            track[i] |= u8::from(turn) | (u8::from(place) << 1);
            if track[i] != 0 {
                if n_feed < FEED_MAX {
                    feed.bone[n_feed] = i as u16;
                    feed.local[n_feed] = l;
                    feed.place[n_feed] = track[i] & 2 != 0;
                    feed.q_own[n_feed] = turn;
                    feed.t_own[n_feed] = place;
                    n_feed += 1;
                } else {
                    over += 1;
                }
            }
        }
    }
    feed.n = n_feed;
    feed.time_us = now_us;
    F_BONES.store(n_feed as u32, Ordering::Relaxed);
    F_OVER.store(over, Ordering::Relaxed);
    FEED_N.store(n_feed as u32, Ordering::Release);
    if !done && feed_wanted() && n_feed > 0 {
        FEED_DO.store(DO_FEED, Ordering::Release);
    } else {
        stop_feed();
    }
    // The other active bones keep their place on the nearest primary bone.
    let mut extra = 0;
    for b in primary..n as usize {
        let x = rd_x(object(b));
        if !x.t.is_finite() {
            continue;
        }
        let mut best = (NEAR_M * NEAR_M, usize::MAX);
        for (i, o) in old.iter().enumerate().take(primary) {
            let d = o.t - x.t;
            let d2 = d.dot(d);
            if d2 < best.0 {
                best = (d2, i);
            }
        }
        let i = best.1;
        if i == usize::MAX || (CLASS[i].load(Ordering::Relaxed) == C_NONE && !moved[i]) {
            continue;
        }
        wr_x(object(b), compose(new[i], relative(old[i], x)));
        extra += 1;
    }
    // The camera's eye point must not follow a head this module moved, nor one worked out from
    // a frame this module wrote into: it gets the kept head.
    HEAD_KEPT.store(st.kept, Ordering::Relaxed);
    publish_head(if st.kept { st.head } else { base[head].t });
    let down = if st.kept {
        st.pelvis.t.z - new[pelvis].t.z
    } else {
        p.drop
    };
    // (How far below the kept pelvis this module writes it: that much may come back in a frame.)
    st.own_drop = if done { 0.0 } else { down };
    // (sq3) Deep in a crouch, now and then: a look at the place slots of the next contexts.
    if !done
        && down > DUMP_DOWN_M
        && DUMP_STATE.load(Ordering::Relaxed) == 0
        && now_us.saturating_sub(DUMP_AT.load(Ordering::Relaxed)) > DUMP_EVERY_US
    {
        DUMP_AT.store(now_us, Ordering::Relaxed);
        DUMP_DOWN.store(down.to_bits(), Ordering::Relaxed);
        let want = (0..n_feed)
            .find(|&k| usize::from(feed.bone[k]) == if root < primary { root } else { pelvis })
            .map_or(Vec3::new(f32::NAN, f32::NAN, f32::NAN), |k| feed.local[k].t);
        for (w, v) in DUMP_WANT.iter().zip([want.x, want.y, want.z]) {
            w.store(v.to_bits(), Ordering::Relaxed);
        }
        DUMP_N.store(0, Ordering::Relaxed);
        DUMP_STATE.store(1, Ordering::Release);
    }
    // (sq5) The burst's row of this pose; and a burst begins where the body begins to follow
    // with the root's part on, and now and then deep in a crouch.
    if let Some(row) = burst {
        row[BURST_P + 5].store(down.to_bits(), Ordering::Relaxed);
        row[BURST_P + 6].store(
            1 | (u32::from(following) << 1)
                | (u32::from(fed) << 2)
                | (u32::from(estimated) << 3)
                | (u32::from(st.walking) << 4)
                | (u32::from(clean) << 5)
                | (u32::from(stop_now) << 6)
                | (u32::from(st.kept) << 7)
                | (u32::from(root_on) << 8),
            Ordering::Relaxed,
        );
    }
    // (sq6) In every step once the key was used; and also where the ped begins to walk while
    // the body follows.
    let walk_began = !BURST_WALKED.swap(st.walking, Ordering::Relaxed) && st.walking && following;
    if (root_on || BURST_PLAIN.load(Ordering::Relaxed))
        && !done
        && BURST_STATE.load(Ordering::Relaxed) == 0
        && BURST_DONE.load(Ordering::Relaxed) < BURST_MAX
        && (began
            || walk_began
            || (down > DUMP_DOWN_M
                && now_us.saturating_sub(BURST_AT.load(Ordering::Relaxed)) > BURST_EVERY_US))
    {
        burst_start(gen, now_us);
    }
    if done {
        st.end(now_us);
        PLAN_AT.store(0, Ordering::Release);
        NOW_STATE.store(0, Ordering::Relaxed);
    } else {
        st.goal = p.head;
        st.has_goal = true;
        // For the twins (pose.rs: the clothes' skeletons posed from the same body).
        PLAN_AT.store(now_us.max(1), Ordering::Release);
        NOW_STATE.store(if following { 1 } else { 2 }, Ordering::Relaxed);
    }
    for (w, v) in NOW_APPLIED
        .iter()
        .zip([st.applied.x, st.applied.y, st.applied.z])
    {
        w.store(v.to_bits(), Ordering::Relaxed);
    }
    if trace_due(now_us) {
        let leg_miss = j
            .legs
            .iter()
            .zip(p.legs_ok)
            .any(|(l, ok)| l.is_some() && !ok);
        let what = if done {
            T_ENDS
        } else if following {
            T_FOLLOWS
        } else {
            T_BACK
        };
        let state = what
            | if st.kept { T_KEPT } else { 0 }
            | if clean { T_CLEAN } else { 0 }
            | if fed { T_FED } else { 0 }
            | if leg_miss { T_LEG_MISS } else { 0 }
            | if spine_swapped { T_SHAPE } else { 0 }
            | if st.still_w > 0.0 { T_STILL } else { 0 };
        let head = if st.kept { p.head - st.head } else { nan3 };
        let counts = took.min(0xffff) | (lost.min(0xffff) << 16);
        let calls = gen.wrapping_sub(TRACE_GEN.swap(gen, Ordering::Relaxed)) as f32;
        let more = if st.kept {
            let fh = frame_head - st.head;
            let fp = frame_pelvis.t - st.pelvis.t;
            let turned = rotate(
                qnorm(qmul(old[pelvis].q, conj(st.pelvis.q))),
                Vec3::new(0.0, 1.0, 0.0),
            );
            let yaw = libm::atan2f(-turned.x, turned.y).to_degrees();
            let tip = tilt(qmul(old[pelvis].q, conj(st.pelvis.q))).to_degrees();
            [fh.x, fh.y, fh.z, fp.x, fp.y, fp.z, yaw, tip, calls]
        } else {
            let mut m = [f32::NAN; 9];
            m[8] = calls;
            m
        };
        trace_put(
            now_us, state, raw, st.applied, head, back, down, p.bend, more, counts,
        );
    }
    BUSY.store(false, Ordering::Release);
    WRITES.fetch_add(1, Ordering::Relaxed);
    EXTRA.store(extra, Ordering::Relaxed);
    LAST_DROP.store(down.to_bits(), Ordering::Relaxed);
    LAST_BEND.store(p.bend.to_bits(), Ordering::Relaxed);
    LAST_TIP.store(p.tip.to_bits(), Ordering::Relaxed);
    if p.tip > f32::from_bits(MAX_TIP.load(Ordering::Relaxed)) {
        MAX_TIP.store(p.tip.to_bits(), Ordering::Relaxed);
    }
    if held && !done {
        N_HELD.fetch_add(1, Ordering::Relaxed);
    }
    if down.is_finite() && down > f32::from_bits(MAX_SEEN_DROP.load(Ordering::Relaxed)) {
        MAX_SEEN_DROP.store(down.to_bits(), Ordering::Relaxed);
    }
    if j.legs
        .iter()
        .zip(p.legs_ok)
        .any(|(l, ok)| l.is_some() && !ok)
    {
        LEG_MISSES.fetch_add(1, Ordering::Relaxed);
    }
}

/// From pose.rs `solve_detour`, each time the game sets up a solver context on the player's
/// animation frame (`frame`, its bones' places in `map`; `main`: the map the pose function is
/// given, else another map: a solver's own frame, left alone unless `body_layers`).
/// `animated`: whether this context is the one whose frame holds the game's own animation,
/// made anew every frame (None: the caller does not know which stage this is).
///
/// What is found in the frame for each of the body's bones ([`FEED`]) is looked at first: one
/// of the last values this module wrote (bit for bit) is its own; anything else is the game's,
/// and it is kept as the game's own value for [`pose_body`] when found at the animated context
/// (while the caller tells which that is; else the first such for a bone between two pose
/// calls). Then, while the body follows, a bone whose local differs from the game's in the
/// plan gets this module's value. A bone whose local is the game's (in the plan, or because the
/// body no longer follows) is left as found, unless what is found is an older value of this
/// module's: that is taken out (the game's own put back).
///
/// # Safety
/// `frame` and `map` are what the game just set the context up with.
pub unsafe fn feed_frame(
    frame: usize,
    map: usize,
    main: bool,
    animated: Option<bool>,
    now_us: u64,
) {
    if FEED_DO.load(Ordering::Acquire) == DO_NOTHING || FEED_N.load(Ordering::Acquire) == 0 {
        return;
    }
    if !plausible(frame) || !plausible(map) {
        return;
    }
    if !lock() {
        F_BUSY.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: only while BUSY is ours.
    let feed = &*core::ptr::addr_of!(FEED);
    let n = feed.n.min(FEED_MAX);
    let doing = FEED_DO.load(Ordering::Acquire);
    if doing == DO_NOTHING || n == 0 {
        BUSY.store(false, Ordering::Release);
        return;
    }
    let orig_q = &mut *core::ptr::addr_of_mut!(ORIG_Q);
    let orig_t = &mut *core::ptr::addr_of_mut!(ORIG_T);
    let orig_ok = &mut *core::ptr::addr_of_mut!(ORIG_OK);
    let gen_q = &mut *core::ptr::addr_of_mut!(GEN_Q);
    let gen_t = &mut *core::ptr::addr_of_mut!(GEN_T);
    let hist_q = &mut *core::ptr::addr_of_mut!(HIST_Q);
    let hist_t = &mut *core::ptr::addr_of_mut!(HIST_T);
    let hist_qn = &mut *core::ptr::addr_of_mut!(HIST_QN);
    let hist_tn = &mut *core::ptr::addr_of_mut!(HIST_TN);
    let gen = GEN.load(Ordering::Relaxed);
    F_CONTEXTS.fetch_add(1, Ordering::Relaxed);
    if DUMP_STATE.load(Ordering::Relaxed) == 1 {
        dump_context(frame, map, main, animated == Some(true), doing == DO_FEED);
    }
    // (sq5) The burst's entry of this context; the root, and its own place as estimated.
    let burst_cell = if BURST_STATE.load(Ordering::Relaxed) == 1 {
        burst_context(frame, map, main, animated == Some(true))
    } else {
        None
    };
    let root_i = usize::from(ROOT.load(Ordering::Relaxed));
    let root_back = ROOT_EST_OK
        .load(Ordering::Relaxed)
        .then(|| [0, 1, 2].map(|k| f32::from_bits(ROOT_EST[k].load(Ordering::Relaxed))));
    let orig_none = &mut *core::ptr::addr_of_mut!(ORIG_T_NONE);
    let orig_w = &mut *core::ptr::addr_of_mut!(ORIG_W);
    let leave = WHERE.load(Ordering::Relaxed);
    if !main && layers() && leave & 2 != 0 {
        F_LEFT_LAYERS.fetch_add(1, Ordering::Relaxed);
        if let Some(cell) = burst_cell {
            cell.fetch_or(32, Ordering::Relaxed);
        }
    }
    if !main && (!layers() || leave & 2 != 0) {
        // Another map's frame: left alone. Only counted: whether this module's values got there.
        let (mut own, mut other) = (0, 0);
        for k in 0..n {
            let bi = usize::from(feed.bone[k]);
            if bi >= MAX_BONES {
                continue;
            }
            let at = frame + usize::from(rd::<u16>(map + bi * FRAME_ENTRY + 2) & 0x7FFF) * 4;
            if at & 15 != 0 {
                continue;
            }
            let have: [u32; 4] = [rd(at), rd(at + 4), rd(at + 8), rd(at + 12)];
            if have == [u32::MAX; 4] {
                continue;
            }
            if hist_age(&hist_q[bi], hist_qn[bi], &have).is_some() {
                own += 1;
            } else {
                other += 1;
            }
        }
        BUSY.store(false, Ordering::Release);
        F_OTHER.fetch_add(1, Ordering::Relaxed);
        O_OWN.fetch_add(own, Ordering::Relaxed);
        O_ELSE.fetch_add(other, Ordering::Relaxed);
        return;
    }
    if !main {
        F_LAYERS.fetch_add(1, Ordering::Relaxed);
    }
    // Where the game's own value is taken from: the animated context, while the caller has
    // told of one since the pose call before the last; else the first value found that is not
    // this module's.
    let animated = main && animated == Some(true);
    // (sq6) A main context of this pose before its animated one (its frame holds the last
    // pose's result), and one after it on a frame that is not the animated context's.
    let pre = main && !animated && gen.wrapping_sub(ANIM_GEN.load(Ordering::Relaxed)) == 1;
    if animated {
        ANIM_GEN.store(gen, Ordering::Relaxed);
        ANIM_FRAME.store(frame, Ordering::Relaxed);
        F_ANIM.fetch_add(1, Ordering::Relaxed);
    }
    let strict = gen.wrapping_sub(ANIM_GEN.load(Ordering::Relaxed)) <= 1;
    let after = main && !animated && !pre && ANIM_GEN.load(Ordering::Relaxed) == gen;
    let elsewhere = after && ANIM_FRAME.load(Ordering::Relaxed) != frame;
    // (sq7) And one after it on the animated context's own frame.
    let same = after && !elsewhere;
    if pre {
        F_PRE.fetch_add(1, Ordering::Relaxed);
    }
    if elsewhere {
        F_ELSEWHERE.fetch_add(1, Ordering::Relaxed);
    }
    if same {
        F_SAME.fetch_add(1, Ordering::Relaxed);
    }
    let takes = |last: u32| main && if strict { animated } else { last != gen };
    // The body goes in while it follows and its plan is fresh; else this module's values only
    // come out.
    let write = doing == DO_FEED && now_us.saturating_sub(feed.time_us) <= FEED_FRESH_US;
    // (sq6) While the body follows, such a context is left as the game has it (where the test
    // says so): nothing of this module's goes in, and nothing is taken out.
    if write
        && ((pre && leave & 1 != 0) || (elsewhere && leave & 4 != 0) || (same && leave & 8 != 0))
    {
        F_LEFT.fetch_add(1, Ordering::Relaxed);
        if let Some(cell) = burst_cell {
            cell.fetch_or(32, Ordering::Relaxed);
        }
        BUSY.store(false, Ordering::Release);
        return;
    }
    let order = if main {
        (ORDER_NOW.fetch_add(1, Ordering::Relaxed) as usize).min(ORDERS - 1)
    } else {
        ORDERS - 1
    };
    let own_gen_q = &mut *core::ptr::addr_of_mut!(OWN_GEN_Q);
    let own_gen_t = &mut *core::ptr::addr_of_mut!(OWN_GEN_T);
    let stuck_q = &mut *core::ptr::addr_of_mut!(STUCK_Q);
    let stuck_t = &mut *core::ptr::addr_of_mut!(STUCK_T);
    let (mut wrote, mut already, mut restored) = (0, 0, 0);
    for k in 0..n {
        let bi = usize::from(feed.bone[k]);
        if bi >= MAX_BONES {
            continue;
        }
        let entry = map + bi * FRAME_ENTRY;
        let l = feed.local[k];
        // The turn. This module's own goes in; a bone whose turn is the game's now only has an
        // older value of this module taken out.
        'turn: {
            let at = frame + usize::from(rd::<u16>(entry + 2) & 0x7FFF) * 4;
            if at & 15 != 0 {
                F_ODD.fetch_add(1, Ordering::Relaxed);
                break 'turn;
            }
            let have: [u32; 4] = [rd(at), rd(at + 4), rd(at + 8), rd(at + 12)];
            let want = l.q.map(f32::to_bits);
            let mine = write && feed.q_own[k];
            let kind;
            if mine && have == want {
                already += 1;
                kind = K_ALREADY;
                if animated && strict {
                    (*core::ptr::addr_of_mut!(EQ_GEN_Q))[bi] = gen;
                }
            } else if have == [u32::MAX; 4] {
                F_EMPTY.fetch_add(1, Ordering::Relaxed);
                break 'turn;
            } else {
                let hq = have.map(f32::from_bits);
                let size: f32 = hq.iter().map(|v| v * v).sum();
                if !(0.9..1.1).contains(&size) {
                    F_ODD.fetch_add(1, Ordering::Relaxed);
                    break 'turn;
                }
                let age = hist_age(&hist_q[bi], hist_qn[bi], &have);
                match age {
                    Some(age) => {
                        // This module's own earlier value: the frame was not made again (or the
                        // value came back from somewhere). The game's stays the one found
                        // before.
                        F_STALE.fetch_add(1, Ordering::Relaxed);
                        if age > 0 {
                            F_OLDER.fetch_add(1, Ordering::Relaxed);
                        }
                        kind = if age == 0 { K_OWN } else { K_OLDER };
                    }
                    None if takes(gen_q[bi]) || orig_ok[bi] & 1 == 0 => {
                        // The game's own value (also wherever none is known yet for this bone:
                        // nothing is written over a value that was not kept first).
                        if orig_ok[bi] & 1 != 0 && hist_qn[bi] > 0 {
                            let ours =
                                hist_q[bi][(hist_qn[bi] as usize - 1) % HIST].map(f32::from_bits);
                            match nearer_ours(hq, orig_q[bi], ours) {
                                Some(true) => {
                                    F_NEAR_OURS.fetch_add(1, Ordering::Relaxed);
                                }
                                Some(false) => {
                                    F_NEAR_GAME.fetch_add(1, Ordering::Relaxed);
                                }
                                None => {}
                            }
                        }
                        orig_q[bi] = hq;
                        orig_ok[bi] |= 1;
                        gen_q[bi] = gen;
                        F_FRESH.fetch_add(1, Ordering::Relaxed);
                        kind = K_FRESH;
                    }
                    None => {
                        if main {
                            F_LATE.fetch_add(1, Ordering::Relaxed);
                        }
                        kind = K_LATE;
                    }
                }
                if mine {
                    for (o, v) in l.q.iter().enumerate() {
                        core::ptr::write_volatile((at + 4 * o) as *mut f32, *v);
                    }
                    wrote += 1;
                } else if age.is_some() && orig_ok[bi] & 1 != 0 && !same_value(&have, &orig_q[bi]) {
                    // Taken out: the game's own put back. (Not where it is the game's own value
                    // too: a bone the game holds still has the same numbers every time.)
                    if stuck_q[bi] < STUCK_MAX {
                        stuck_q[bi] += 1;
                        for (o, v) in orig_q[bi].iter().enumerate() {
                            core::ptr::write_volatile((at + 4 * o) as *mut f32, *v);
                        }
                        restored += 1;
                    } else {
                        // It is there again whatever is put back: the game's own after all.
                        hist_qn[bi] = 0;
                        stuck_q[bi] = 0;
                        F_UNSTUCK.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            if mine {
                hist_push(&mut hist_q[bi], &mut hist_qn[bi], want);
                stuck_q[bi] = 0;
                if main {
                    own_gen_q[bi] = gen;
                }
            }
            if main {
                BY_ORDER[order][kind].fetch_add(1, Ordering::Relaxed);
            }
        }
        if !feed.place[k] {
            continue;
        }
        // The place (x, y, z; the fourth value stays), the same way.
        let at = frame + usize::from(rd::<u16>(entry) & 0x7FFF) * 4;
        if at & 15 != 0 {
            F_ODD.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let have: [u32; 3] = [rd(at), rd(at + 4), rd(at + 8)];
        let want = [l.t.x, l.t.y, l.t.z].map(f32::to_bits);
        // (sq3: a place whose own value is all ones is this module's to write only while the
        // test says so; else what is left of it is taken out.)
        let empty_too = EMPTY_TOO.load(Ordering::Relaxed);
        let mine =
            write && feed.t_own[k] && (empty_too || !(orig_ok[bi] & 2 != 0 && orig_none[bi]));
        if mine && have == want {
            already += 1;
        } else if have == [u32::MAX; 3] {
            F_EMPTY.fetch_add(1, Ordering::Relaxed);
            // (sq3, test) All ones: the pose function takes the bone's default place. Left
            // alone as before, unless the test writes such places too and the default is
            // known: then the default is the game's own value here, and this module's goes in.
            let Some(rest) = rest_of(bi).filter(|_| empty_too) else {
                continue;
            };
            if takes(gen_t[bi]) || orig_ok[bi] & 2 == 0 {
                orig_t[bi] = [rest.x, rest.y, rest.z];
                orig_ok[bi] |= 2;
                gen_t[bi] = gen;
                orig_none[bi] = true;
                orig_w[bi] = rd(at + 12);
            }
            if !mine {
                continue;
            }
            // Only a slot that no other primary bone has (a write would move them all).
            {
                let slot = rd::<u16>(entry) & 0x7FFF;
                let primary = (PRIMARY.load(Ordering::Relaxed) as usize).min(MAX_BONES);
                if (0..primary)
                    .any(|b| b != bi && rd::<u16>(map + b * FRAME_ENTRY) & 0x7FFF == slot)
                {
                    F_EMPTY_SHARED.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
            for (o, v) in [l.t.x, l.t.y, l.t.z].iter().enumerate() {
                core::ptr::write_volatile((at + 4 * o) as *mut f32, *v);
            }
            if EMPTY_W.load(Ordering::Relaxed) {
                // The fourth value of a place that is one: the lowest spine joint's here.
                let s0 = usize::from(SPINE[0].load(Ordering::Relaxed));
                if s0 < MAX_BONES && s0 != bi {
                    let a0 = frame + usize::from(rd::<u16>(map + s0 * FRAME_ENTRY) & 0x7FFF) * 4;
                    if a0 & 15 == 0 && [rd::<u32>(a0), rd(a0 + 4), rd(a0 + 8)] != [u32::MAX; 3] {
                        core::ptr::write_volatile((at + 12) as *mut u32, rd::<u32>(a0 + 12));
                    }
                }
            }
            wrote += 1;
            F_EMPTY_WROTE.fetch_add(1, Ordering::Relaxed);
        } else {
            let ht = Vec3::new(
                f32::from_bits(have[0]),
                f32::from_bits(have[1]),
                f32::from_bits(have[2]),
            );
            if !ht.is_finite() || (mine && (ht - l.t).length() > 1.0) {
                F_ODD.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let age = hist_age(&hist_t[bi], hist_tn[bi], &have);
            match age {
                Some(age) => {
                    F_STALE.fetch_add(1, Ordering::Relaxed);
                    if age > 0 {
                        F_OLDER.fetch_add(1, Ordering::Relaxed);
                    }
                }
                None if takes(gen_t[bi]) || orig_ok[bi] & 2 == 0 => {
                    orig_t[bi] = [ht.x, ht.y, ht.z];
                    orig_ok[bi] |= 2;
                    gen_t[bi] = gen;
                    orig_none[bi] = false;
                    F_FRESH.fetch_add(1, Ordering::Relaxed);
                }
                None => {
                    if main {
                        F_LATE.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            // (sq5) The root's own place to put back is the estimate, where there is one: what
            // was found in a frame while the root was written is not the game's own. (A value
            // that is also what the game last showed there stays.)
            let back_t = root_back.filter(|_| bi == root_i).unwrap_or(orig_t[bi]);
            if mine {
                for (o, v) in [l.t.x, l.t.y, l.t.z].iter().enumerate() {
                    core::ptr::write_volatile((at + 4 * o) as *mut f32, *v);
                }
                wrote += 1;
            } else if age.is_some()
                && orig_ok[bi] & 2 != 0
                && !same_value(&have, &back_t)
                && !same_value(&have, &orig_t[bi])
            {
                if stuck_t[bi] < STUCK_MAX {
                    stuck_t[bi] += 1;
                    if orig_none[bi] {
                        // (sq3) The game's own was all ones: that goes back.
                        for o in 0..3 {
                            core::ptr::write_volatile((at + 4 * o) as *mut u32, u32::MAX);
                        }
                        core::ptr::write_volatile((at + 12) as *mut u32, orig_w[bi]);
                        F_EMPTY_BACK.fetch_add(1, Ordering::Relaxed);
                    } else {
                        for (o, v) in back_t.iter().enumerate() {
                            core::ptr::write_volatile((at + 4 * o) as *mut f32, *v);
                        }
                    }
                    restored += 1;
                } else {
                    hist_tn[bi] = 0;
                    stuck_t[bi] = 0;
                    F_UNSTUCK.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if mine && bi == root_i {
            ROOT_WROTE_US.store(now_us.max(1), Ordering::Relaxed);
            if let Some(cell) = burst_cell {
                cell.fetch_or(16, Ordering::Relaxed);
            }
            if let Some(row) = burst_row(gen) {
                row[BURST_P + 1].store(l.t.z.to_bits(), Ordering::Relaxed);
            }
        }
        if mine {
            hist_push(&mut hist_t[bi], &mut hist_tn[bi], want);
            stuck_t[bi] = 0;
            if main {
                own_gen_t[bi] = gen;
            }
        }
    }
    // A frame held this module's values, or got them, or had them taken out just now.
    if wrote > 0 || already > 0 || restored > 0 {
        LAST_TOUCH_US.store(now_us, Ordering::Relaxed);
    }
    if main && write && (wrote > 0 || already > 0) {
        FED_GEN.store(gen, Ordering::Release);
    }
    BUSY.store(false, Ordering::Release);
    F_WROTE.fetch_add(wrote, Ordering::Relaxed);
    F_ALREADY.fetch_add(already, Ordering::Relaxed);
    F_RESTORED.fetch_add(restored, Ordering::Relaxed);
}

/// A skeleton posed from the player's body (the clothes' "twins", pose.rs): while this module
/// moves the body, it gets the player's bones as they ended up (body, arms and head), and its
/// own other bones go with the nearest of them. Its entries are found through the 16-bit list
/// after its objects (an entry per primary bone, -1: not there). Only when its pose is the
/// player's as the game made it (nine in ten of its bones within 2 cm).
///
/// # Safety
/// `skel` is a live skeleton the pose function just posed.
pub unsafe fn pose_twin_body(skel: usize, now_us: u64) {
    let at = PLAN_AT.load(Ordering::Acquire);
    let me = SKEL.load(Ordering::Acquire);
    if at == 0 || now_us.saturating_sub(at) > STALE_US || me == 0 || me == skel {
        return;
    }
    let (n, total, primary) = (
        rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize,
        rd::<u32>(skel + nm::SKEL_TOTAL_BONES) as usize,
        rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize,
    );
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let (pn, pbuf) = (
        rd::<u32>(me + nm::SKEL_ACTIVE_BONES) as usize,
        rd::<usize>(me + nm::SKEL_BUFFER),
    );
    let body_primary = (PRIMARY.load(Ordering::Relaxed) as usize).min(pn);
    if n == 0
        || n > MAX_BONES
        || total > MAX_BONES
        || primary > total
        || !plausible(buf)
        || pn == 0
        || pn > MAX_BONES
        || !plausible(pbuf)
    {
        return;
    }
    let size = nm::TRANSFORM_V_SIZE;
    let slots = buf + (2 * n + 1) * size;
    let object = |s: usize| buf + (n + 1 + s) * size;
    let local = |s: usize| buf + s * size;
    let p_object = |b: usize| pbuf + (pn + 1 + b) * size;
    let p_local = |b: usize| pbuf + b * size;
    let lim = primary.min(body_primary);
    let slot = |b: usize| -> Option<usize> {
        if b >= lim {
            return None;
        }
        let s = rd::<i16>(slots + 2 * b);
        (s >= 0 && (s as usize) < n).then_some(s as usize)
    };
    if !lock() {
        TWIN_BUSY.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let old = &*core::ptr::addr_of!(OLD);
    // Its pose against the player's (as the game made it).
    let (mut there, mut same) = (0u32, 0u32);
    for b in 0..lim {
        if let Some(s) = slot(b) {
            there += 1;
            if (rd_x(object(s)).t - old[b].t).length() <= 0.02 {
                same += 1;
            }
        }
    }
    if there < 8 || same * 10 < there * 9 {
        BUSY.store(false, Ordering::Release);
        TWIN_OTHER.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // Which entry is which body bone (u16::MAX: none).
    let mut of = [u16::MAX; MAX_BONES];
    for b in 0..lim {
        if let Some(s) = slot(b) {
            of[s] = b as u16;
        }
    }
    // A body bone's move: from the game's pose to the player's as it ended up.
    let move_of = |b: usize| {
        let f = rd_x(p_object(b));
        Delta {
            from: old[b].t,
            to: f.t,
            q: qnorm(qmul(f.q, conj(old[b].q))),
        }
    };
    let mut moved = 0u32;
    // Entries of no body bone first (found by the body bones' places as the game had them).
    for s in 0..n {
        if of[s] != u16::MAX {
            continue;
        }
        let x = rd_x(object(s));
        if !x.t.is_finite() {
            continue;
        }
        let mut best = (NEAR_M * NEAR_M, usize::MAX);
        for b in 0..lim {
            if slot(b).is_none() {
                continue;
            }
            let d = old[b].t - x.t;
            let d2 = d.dot(d);
            if d2 < best.0 {
                best = (d2, b);
            }
        }
        if best.1 == usize::MAX {
            continue;
        }
        let d = move_of(best.1);
        if d.to.is_finite() && d.q.iter().all(|v| v.is_finite()) {
            wr_x(object(s), d.apply(x));
            moved += 1;
        }
    }
    // The body bones: the player's object, and its local (the same bone, the same parent).
    for b in 0..lim {
        let Some(s) = slot(b) else { continue };
        let (o, l) = (rd_x(p_object(b)), rd_x(p_local(b)));
        if !o.t.is_finite() || !l.t.is_finite() {
            continue;
        }
        wr_x(object(s), o);
        wr_x(local(s), l);
        moved += 1;
    }
    BUSY.store(false, Ordering::Release);
    TWIN_WRITES.fetch_add(1, Ordering::Relaxed);
    TWIN_BONES.store(moved, Ordering::Relaxed);
}

/// For the report.
pub fn note() -> String {
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        "body: {} ({}), posed {} times, now down {:.2} m bent {:.0} deg (deepest {:.2} m), legs not solved {}, other bones moved {}, layout misfits {}; twins posed {} ({} bones), not the player's pose {}, busy {}; {}: lean applied ({:.2}, {:.2}, {:.2}), kept head at {:.2}, began {} times ({} on a stance kept from before), poses waited for a pose of the game's own {}, poses with the body not upright {}, the game took the body away {} times (tipped {}, moved {}), the pose fought {} times; while following the game's head was up to {:.2} m from the kept one and its pelvis up to {:.2} m lower, and the pose's head up to {:.2} m from where it was written to be",
        match MODE.load(Ordering::Relaxed) {
            1 => "follows the headset",
            2 => "test",
            3 => "test without the early feed",
            _ => "off",
        },
        if SKEL.load(Ordering::Relaxed) != 0 { "skeleton known" } else { "no skeleton" },
        WRITES.load(Ordering::Relaxed),
        f(&LAST_DROP),
        f(&LAST_BEND).to_degrees(),
        f(&MAX_SEEN_DROP),
        LEG_MISSES.load(Ordering::Relaxed),
        EXTRA.load(Ordering::Relaxed),
        MISFIT.load(Ordering::Relaxed),
        TWIN_WRITES.load(Ordering::Relaxed),
        TWIN_BONES.load(Ordering::Relaxed),
        TWIN_OTHER.load(Ordering::Relaxed),
        TWIN_BUSY.load(Ordering::Relaxed),
        if GAVE_UP.load(Ordering::Relaxed) {
            "OFF BY ITSELF (the pose kept coming back far from what was written)"
        } else {
            match NOW_STATE.load(Ordering::Relaxed) {
                1 => "the body follows",
                2 => "the body is handed back",
                _ => "the game's pose stands",
            }
        },
        f(&NOW_APPLIED[0]),
        f(&NOW_APPLIED[1]),
        f(&NOW_APPLIED[2]),
        f(&NOW_KEPT_Z),
        c(&N_STARTS),
        c(&N_REUSED),
        c(&N_WAITED),
        c(&N_LYING),
        c(&N_TIPPED) + c(&N_AWAY),
        c(&N_TIPPED),
        c(&N_AWAY),
        c(&N_FIGHTS),
        f(&MAX_GAME_OFF),
        f(&MAX_GAME_LOW),
        f(&MAX_POSE_OFF),
    ) + &away_note()
        + &feed_note()
        + &trace_note()
        + &reach_help_note()
}

/// The trace, for the report (0.9.102): the samples not shown yet, the oldest first.
fn trace_note() -> String {
    let n = TRACE_COUNT.load(Ordering::Acquire);
    let shown = TRACE_SHOWN.swap(n, Ordering::Relaxed);
    let from = if n.wrapping_sub(shown) > TRACE_N as u32 {
        n.wrapping_sub(TRACE_N as u32)
    } else {
        shown
    };
    let mut s = format!(
        "; the spine was taken from the kept stance in {} poses (the frame's upper body was up to {:.2} m from the kept shape); standing still the whole body was planned from the kept stance in {} poses (now {:.0}% of it, speed {}); the game changed the stance {} times",
        N_SHAPE.load(Ordering::Relaxed),
        f32::from_bits(MAX_SHAPE_OFF.load(Ordering::Relaxed)),
        N_STILL.load(Ordering::Relaxed),
        100.0 * f32::from_bits(NOW_STILL.load(Ordering::Relaxed)),
        if SPEED_AT.load(Ordering::Relaxed) != 0 {
            format!("{:.2} m/s", f32::from_bits(SPEED.load(Ordering::Relaxed)))
        } else {
            String::from("not given")
        },
        N_STANCE_CHG.load(Ordering::Relaxed),
    );
    s.push_str(&format!(
        "; the squat tips the body {:.0} deg now (the most {:.0}); held with no lean in {} poses (stood still {})",
        f32::from_bits(LAST_TIP.load(Ordering::Relaxed)).to_degrees(),
        f32::from_bits(MAX_TIP.load(Ordering::Relaxed)).to_degrees(),
        N_HELD.load(Ordering::Relaxed),
        match STILL_SINCE.load(Ordering::Relaxed) {
            0 => String::from("no"),
            _ => String::from("yes"),
        },
    ));
    s.push_str(&format!(
        "; the root (bone {}) carried the pelvis's move in {} poses (now {:.3} m, the most {:.3} m; its local was not its object in {} poses{}); places of all ones written {} (all ones put back {}, left alone as other bones have the slot {}; key step {}{}{}); the root's place after the pose was this module's {} times, not {} (the last {:.3} m off); with nothing written it was up to {:.3} m from the default in {} poses",
        match ROOT.load(Ordering::Relaxed) {
            u16::MAX => String::from("none"),
            r => format!("{r}"),
        },
        N_ROOT.load(Ordering::Relaxed),
        f32::from_bits(ROOT_LAST.load(Ordering::Relaxed)),
        f32::from_bits(ROOT_MOST.load(Ordering::Relaxed)),
        ROOT_MISFIT.load(Ordering::Relaxed),
        if ROOT_OFF.load(Ordering::Relaxed) {
            "; the root is left alone"
        } else if ROOT_EST_OFF.load(Ordering::Relaxed) {
            "; TEST: the root carries it, the game's pose as found in the frame"
        } else {
            "; TEST: the root carries it, the game's pose from its feet"
        },
        F_EMPTY_WROTE.load(Ordering::Relaxed),
        F_EMPTY_BACK.load(Ordering::Relaxed),
        F_EMPTY_SHARED.load(Ordering::Relaxed),
        KEY_STEP.load(Ordering::Relaxed),
        if EMPTY_TOO.load(Ordering::Relaxed) { ", empty places written" } else { "" },
        if EMPTY_W.load(Ordering::Relaxed) { " with the fourth value" } else { "" },
        P_KEPT.load(Ordering::Relaxed),
        P_LOST.load(Ordering::Relaxed),
        f32::from_bits(P_LAST_OFF.load(Ordering::Relaxed)),
        f32::from_bits(P_REST_OFF.load(Ordering::Relaxed)),
        P_REST_N.load(Ordering::Relaxed),
    ));
    s.push_str(&format!(
        "; the game's pose was put by its lowest foot in {} poses (by {:.3} m now, the most {:.3} m; the reference {}: lowest foot at {:.3}, root at ({:.3}, {:.3}), taken {} times, not taken as far from it {}); a stance kept near a root write was moved {} times (the last by {:.3} m, the most {:.3} m)",
        N_EST.load(Ordering::Relaxed),
        f32::from_bits(EST_LAST.load(Ordering::Relaxed)),
        f32::from_bits(EST_MOST.load(Ordering::Relaxed)),
        if ROOT_REF_OK.load(Ordering::Relaxed) { "taken" } else { "none" },
        f32::from_bits(ROOT_REF[2].load(Ordering::Relaxed)),
        f32::from_bits(ROOT_REF[0].load(Ordering::Relaxed)),
        f32::from_bits(ROOT_REF[1].load(Ordering::Relaxed)),
        N_REF.load(Ordering::Relaxed),
        N_REF_ODD.load(Ordering::Relaxed),
        N_KEPT_FIX.load(Ordering::Relaxed),
        f32::from_bits(KEPT_FIX_LAST.load(Ordering::Relaxed)),
        f32::from_bits(KEPT_FIX_MOST.load(Ordering::Relaxed)),
    ));
    s.push_str(&format!(
        "; where it writes ({}): main contexts before the animated one {}, after it on another frame {}, after it on its own frame {}, main contexts left alone {}, other maps' left alone {}",
        match WHERE.load(Ordering::Relaxed) {
            0 => "TEST: everywhere, the old way",
            15 => "only the animated context",
            7 => "TEST: only the animated frame",
            2 => "TEST: everywhere but the other maps' frames",
            5 => "TEST: the other maps' frames and the animated frame",
            _ => "TEST: another mix",
        },
        F_PRE.load(Ordering::Relaxed),
        F_ELSEWHERE.load(Ordering::Relaxed),
        F_SAME.load(Ordering::Relaxed),
        F_LEFT.load(Ordering::Relaxed),
        F_LEFT_LAYERS.load(Ordering::Relaxed),
    ));
    s.push_str(&dump_note());
    s.push_str(&burst_note());
    s.push_str(
        "; trace, one pose a second (second state flags: lean given, applied, head written from the kept one, those two apart; the pose came back off by head pelvis knees feet; down, bend deg; kept/lost | the frame's head, its pelvis from the kept ones, pelvis turned and tipped deg, pose calls):",
    );
    if from == n {
        s.push_str(" nothing new");
        return s;
    }
    let mut k = from;
    while k != n {
        let row = &TRACE[k as usize % TRACE_N];
        let u = |i: usize| row[i].load(Ordering::Relaxed);
        let f = |i: usize| f32::from_bits(u(i));
        let m = |i: usize| {
            if f(i).is_finite() {
                format!("{:.2}", f(i))
            } else {
                String::from("-")
            }
        };
        let v3 = |i: usize| {
            if f(i).is_finite() && f(i + 1).is_finite() && f(i + 2).is_finite() {
                format!("({:.2},{:.2},{:.2})", f(i), f(i + 1), f(i + 2))
            } else {
                String::from("-")
            }
        };
        let state = u(1);
        s.push_str(&format!(
            " {} {} {}{}{}{}{}{}: {} {} {} {}; {} {} {}/{} {}/{}; {} {:.0}; {}/{} | {} {} {} {} {:.0};",
            u(0),
            match state & 0xff {
                T_FOLLOWS => "follows",
                T_BACK => "back",
                T_WAITS => "waits",
                T_STOPPED => "stopped",
                T_NO_LEAN => "no-lean",
                T_ENDS => "ends",
                _ => "game",
            },
            if state & T_KEPT != 0 { "K" } else { "-" },
            if state & T_CLEAN != 0 { "C" } else { "-" },
            if state & T_FED != 0 { "F" } else { "-" },
            if state & T_LEG_MISS != 0 { "L" } else { "-" },
            if state & T_SHAPE != 0 { "S" } else { "-" },
            if state & T_STILL != 0 { "Q" } else { "-" },
            v3(2),
            v3(5),
            v3(8),
            m(11),
            m(12),
            m(13),
            m(14),
            m(15),
            m(16),
            m(17),
            m(18),
            f(19).to_degrees(),
            u(TRACE_W - 1) & 0xffff,
            u(TRACE_W - 1) >> 16,
            v3(20),
            v3(23),
            m(26),
            m(27),
            f(28),
        ));
        k = k.wrapping_add(1);
    }
    s
}

/// The early feed, for the report.
fn feed_note() -> String {
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mut by_order = String::new();
    for (k, row) in BY_ORDER.iter().enumerate() {
        if row.iter().all(|a| c(a) == 0) {
            continue;
        }
        by_order.push_str(&format!(
            " {}{}: {}/{}/{}/{}/{}",
            k + 1,
            if k + 1 == ORDERS { "+" } else { "" },
            c(&row[K_ALREADY]),
            c(&row[K_OWN]),
            c(&row[K_OLDER]),
            c(&row[K_FRESH]),
            c(&row[K_LATE]),
        ));
    }
    format!(
        "; frame feed {}{}: {} bones now ({} more not), {} contexts ({} at the animated stage; {} of other maps written, {} left alone: this module's values seen there {}, others {}), wrote {}, already {}, empty {}, odd {}, busy {}, taken out again {} (bones that kept coming back and were left to the game {}); poses after a write {}, with none {}; game pose found again {} times (kept {}, lost {}); in the main frames the game's own value taken {} times (told apart {}: {} nearer this module's last), this module's newest found {} times, an older one {}, another value after the game's {}; turns by context since the pose (there/own/older/game's/after):{}",
        if F_GAVE_UP.load(Ordering::Relaxed) {
            "OFF BY ITSELF (the pose did not keep what was written)"
        } else if FEED_ON.load(Ordering::Relaxed) {
            "on"
        } else {
            "off"
        },
        if layers() {
            ", other maps too"
        } else {
            ""
        },
        c(&F_BONES),
        c(&F_OVER),
        c(&F_CONTEXTS),
        c(&F_ANIM),
        c(&F_LAYERS),
        c(&F_OTHER),
        c(&O_OWN),
        c(&O_ELSE),
        c(&F_WROTE),
        c(&F_ALREADY),
        c(&F_EMPTY),
        c(&F_ODD),
        c(&F_BUSY),
        c(&F_RESTORED),
        c(&F_UNSTUCK),
        c(&POSES_FED),
        c(&POSES_UNFED),
        c(&F_RECOVERED),
        c(&F_TOOK),
        c(&F_LOST),
        c(&F_FRESH),
        c(&F_NEAR_OURS) + c(&F_NEAR_GAME),
        c(&F_NEAR_OURS),
        c(&F_STALE) - c(&F_OLDER).min(c(&F_STALE)),
        c(&F_OLDER),
        c(&F_LATE),
        by_order,
    ) + &bone_note()
}

/// Per bone, for the report (0.9.98): how often the pose kept this module's value and how
/// often it showed another, and what that other was like.
fn bone_note() -> String {
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let mut s = String::new();
    let gave = c(&F_GAVE_AT);
    if gave != 0 {
        s.push_str(&format!(
            "; the feed gave up at pose {gave} ({} bones lost in it)",
            c(&F_GAVE_LOST)
        ));
    }
    s.push_str("; by bone (index class: kept/lost, of the lost the game's own/of the kept not bit for bit, last value not bit for bit from this module's/from the game's):");
    let mut any = false;
    for b in 0..MAX_BONES {
        let (took, lost) = (c(&B_TOOK[b]), c(&B_LOST[b]));
        if took == 0 && lost == 0 {
            continue;
        }
        any = true;
        s.push_str(&format!(
            " {b} c{}: {took}/{lost}",
            CLASS[b].load(Ordering::Relaxed)
        ));
        if lost > 0 || c(&B_LOST_OWN[b]) > 0 {
            let show = |v: f32| if v == f32::MAX { -1.0 } else { v };
            s.push_str(&format!(
                ", {}/{}, {:.3}/{:.3}",
                c(&B_LOST_GAME[b]),
                c(&B_LOST_OWN[b]),
                show(f(&B_LAST_OWN[b])),
                show(f(&B_LAST_GAME[b])),
            ));
        }
        s.push(';');
    }
    if !any {
        s.push_str(" none yet");
    }
    s
}

#[cfg(test)]
mod stance_tests {
    use super::{stance_left, Calm, CALM_MOST_US};

    #[test]
    fn the_games_crouch_is_seen_under_a_low_headset() {
        // The body 10 cm down for the player: only that much coming back is no crouch.
        assert!(!stance_left(-0.10, 0.10, false));
        assert!(!stance_left(-0.28, 0.10, false));
        assert!(stance_left(-0.45, 0.10, false));
        // Down 40 cm for the player: that may come back.
        assert!(!stance_left(-0.45, 0.40, false));
        // As before: nothing lowered lately, and up again.
        assert!(stance_left(-0.20, 0.0, true) && !stance_left(-0.15, 0.0, true));
        assert!(stance_left(0.20, 0.40, false));
    }

    #[test]
    fn the_bend_of_a_landing_is_not_taken_as_the_stance() {
        let mut calm = Calm::NEW;
        let (mut t, mut taken) = (1_000_000, None);
        // Down to 0.31 in 0.2 s, there for 0.25 s, up to 0.55 in 0.6 s, then standing.
        for k in 0..120 {
            let s = k as f32 * 0.025;
            let z = if s < 0.2 {
                0.55 - 1.2 * s
            } else if s < 0.45 {
                0.31
            } else {
                (0.31 + 0.4 * (s - 0.45)).min(0.55)
            };
            if calm.step(z, t) {
                taken = Some((s, z));
                break;
            }
            t += 25_000;
        }
        let (s, z) = taken.unwrap();
        assert!(z > 0.50 && s < 1.7, "{s} {z}");
        // Walking, the head goes up and down: after a while any pose will do.
        let mut calm = Calm::NEW;
        let n = (0..400)
            .find(|k| calm.step(if k / 10 % 2 == 0 { 0.5 } else { 0.6 }, 1 + k * 25_000))
            .unwrap();
        assert_eq!(n, CALM_MOST_US / 25_000);
        assert!(!Calm::NEW.step(f32::NAN, 5));
    }
}
