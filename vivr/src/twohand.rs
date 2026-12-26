//! Two-handed weapons, VRIK style (0.9.59).
//!
//! The right hand holds the gun where its controller is. When the left hand comes to the gun (its
//! palm near the barrel, ahead of the right hand, or near the right hand on a short gun such as a
//! pistol) it takes hold of it, with no button (the left grip is the game's LB, the weapon wheel):
//!
//! - **Long gun** (barrel well ahead of the right hand): the gun turns around the right palm so
//!   that the place where the left hand holds it lies on the line from the right palm to the left
//!   controller (the gun points where both hands say, as with a real rifle), and the left hand is
//!   put on the gun there, wherever its controller is along that line. The roll stays the right
//!   controller's (the shortest turn).
//! - **Short gun**: the left hand cups the right one (kept close to it); the gun is not turned.
//!
//! It lets go once the left hand is well away from where it holds. Taking hold and letting go
//! are eased (`EASE_US`), so the gun never jumps.
//!
//! All in the ped's axes from its origin (the pose function's object space), metres. Each hand
//! is given as its wrist (the hand bone's place, the arm's goal) and its directions: along the
//! fingers and to the thumb's side. The gun is given in the right hand's own frame made from
//! those directions (x along the fingers, y to the thumb's side, z = x cross y), from the wrist:
//! where its muzzle is and where it points ([`crate::pose`] learns it from the muzzle record).
//!
//! [`arrange`] runs once per pose call of the player's skeleton and keeps what it did; [`apply`]
//! does the same to a goal (also for the player's twin skeletons, which follow the player).

use alloc::format;
use alloc::string::String;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper_rt::math::Vec3;

use crate::action::{self, Act, Kind};
use crate::head::rotate;
use crate::kick::{self, Kick};
use crate::stock::Stock;

/// Off: the left hand never takes hold.
pub const OFF: u32 = 0;
/// On (the default).
pub const ON: u32 = 1;
/// On, and the hands test (Ctrl+Num*) holds the gun with both hands: the right hand in front of
/// the chest, the left one where it would hold the gun, swaying a few centimetres so the gun has
/// to follow it.
pub const TEST: u32 = 2;

/// A gun whose barrel reaches this far ahead of the right palm (m) is a long one.
pub const LONG_M: f32 = 0.30;
/// Where the left hand may hold a long gun: from this far ahead of the right palm...
const HOLD_FROM_M: f32 = 0.12;
/// ...to this far behind the muzzle.
const HOLD_TO_M: f32 = 0.04;
/// One known not to be a pistol, this far.
const SHORTEST_M: f32 = 0.15;
/// Guns with an upright handle for the left hand: how far behind the muzzle and below its line
/// the middle of it is (m; from pictures of the game, 26-12-2026).
const HANDLES: [(u32, f32, f32); 2] = [(0x7115_d13a, -0.005, 0.04), (0x3b20_9582, 0.04, 0.05)];
/// The palm is this far to its left.
const HANDLE_SIDE_M: f32 = 0.03;
/// The left palm sits this far below the barrel's line (towards the grip's side).
const BELOW_M: f32 = 0.03;
/// On a short gun the left palm is kept this far from the right one.
const CUP_M: f32 = 0.06;
/// Takes hold when the left palm is this near where it would hold (m)...
pub const TAKE_M: f32 = 0.09;
/// ...and lets go when it is this far from it.
pub const LET_GO_M: f32 = 0.20;
/// A long gun held: let go once the left hand is this far along the barrel from where it took
/// it, or further than this off the way the gun pointed in the right hand alone (cosine: 55 deg).
const HELD_ALONG_M: f32 = 0.15;
const HELD_COS: f32 = 0.574;
/// With the gun not seen for less than this while it is held, the last one seen goes on.
const GUN_KEEP_US: u64 = 400_000;
/// Time to take hold or let go, eased (us).
const EASE_US: u64 = 150_000;
/// The left hand gets to a slide or a handle, and off it, in this long.
const GRAB_US: f32 = 120_000.0;
/// A pause longer than this starts again (us).
const GAP_US: u64 = 300_000;
/// What [`apply`] does is forgotten after this long without [`arrange`] (us).
const FRESH_US: u64 = 200_000;

/// A hand's goal: its wrist and, when known, its directions (along the fingers, thumb's side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub wrist: Vec3,
    pub turn: Option<(Vec3, Vec3)>,
}

/// The gun in the right hand's frame (see the module's notes): muzzle and direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gun {
    pub muzzle: Vec3,
    pub dir: Vec3,
    /// The gun's own up (0.9.174), when known.
    pub up: Option<Vec3>,
    /// From the gun's bone to its muzzle (m; 0: not known).
    pub len: f32,
}

/// How the palm (where the controller's grip is) sits from the wrist: `back` m along the
/// fingers and `depth` m towards the palm's side (the mod's `hand_back`, `hand_depth`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palm {
    pub back: f32,
    pub depth: f32,
}

/// What is done to each hand's goal: turned by `q` around `pivot`, then moved by `shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twist {
    pub q: [f32; 4],
    pub pivot: Vec3,
    pub shift: Vec3,
}

impl Twist {
    pub const NONE: Twist = Twist {
        q: [0.0, 0.0, 0.0, 1.0],
        pivot: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        shift: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };

    pub fn wrist(&self, w: Vec3) -> Vec3 {
        self.pivot + rotate(self.q, w - self.pivot) + self.shift
    }

    pub fn turn(&self, t: (Vec3, Vec3)) -> (Vec3, Vec3) {
        (rotate(self.q, t.0), rotate(self.q, t.1))
    }
}

/// What [`arrange`] keeps between calls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Holding (the way to go), and how far over (0 to 1, not eased).
    pub held: bool,
    pub way: f32,
    /// Long gun: where along the barrel the left hand holds (m from the muzzle, below 0).
    pub long: bool,
    pub at: f32,
    pub time_us: u64,
    /// The virtual stock (stock.rs): its setting, the ped's axes in the world, and the filter.
    pub level: u32,
    pub axes: Option<[Vec3; 3]>,
    pub stock: Stock,
}

impl State {
    pub const NEW: State = State {
        held: false,
        way: 0.0,
        long: false,
        at: 0.0,
        time_us: 0,
        level: 0,
        axes: None,
        stock: Stock::NEW,
    };
}

/// What one call did, for the counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Done {
    /// The left palm's distance from where it would hold (m; NaN: nothing to hold).
    pub near: f32,
    pub took: bool,
    pub let_go: bool,
    /// How far (degrees) the gun was turned from the right controller's way.
    pub turned_deg: f32,
    /// How far (m) the left hand was moved from its controller's place.
    pub moved_m: f32,
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn unit(v: Vec3) -> Option<Vec3> {
    let n = v.length();
    (n.is_finite() && n > 1.0e-5).then(|| v * (1.0 / n))
}

/// The hand's frame: along the fingers, the thumb's side (at right angles), and their cross.
pub fn frame(turn: (Vec3, Vec3)) -> Option<[Vec3; 3]> {
    let a = unit(turn.0)?;
    let t = unit(turn.1 - a * turn.1.dot(a))?;
    Some([a, t, cross(a, t)])
}

fn in_frame(f: &[Vec3; 3], v: Vec3) -> Vec3 {
    f[0] * v.x + f[1] * v.y + f[2] * v.z
}

/// The palm (the controller's grip) from the wrist: the opposite of the mod's wrist from grip
/// (`grip - along * back + (along x thumb) * depth` on the right hand, `- depth` on the left).
pub fn palm_of(wrist: Vec3, f: &[Vec3; 3], right: bool, p: Palm) -> Vec3 {
    let side = if right { 1.0 } else { -1.0 };
    wrist + f[0] * p.back - f[2] * (side * p.depth)
}

/// The shortest turn from direction `a` to direction `b` (both unit).
pub fn arc(a: Vec3, b: Vec3) -> [f32; 4] {
    let d = a.dot(b);
    if d < -0.9999 {
        let other = if a.x.abs() < 0.9 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let axis = unit(cross(a, other)).unwrap_or(Vec3::new(0.0, 0.0, 1.0));
        return [axis.x, axis.y, axis.z, 0.0];
    }
    let c = cross(a, b);
    let q = [c.x, c.y, c.z, 1.0 + d];
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    q.map(|v| v / n)
}

/// Part `f` (0 to 1) of turn `q` (from no turn).
pub fn part(q: [f32; 4], f: f32) -> [f32; 4] {
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let f = f.clamp(0.0, 1.0);
    let w = q[3].clamp(-1.0, 1.0);
    let half = libm::acosf(w);
    let s = libm::sinf(half);
    if s < 1.0e-5 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let h = half * f;
    let k = libm::sinf(h) / s;
    [q[0] * k, q[1] * k, q[2] * k, libm::cosf(h)]
}

pub fn turn_deg(q: [f32; 4]) -> f32 {
    2.0 * libm::acosf(q[3].abs().min(1.0)).to_degrees()
}

fn ease(x: f32) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    x * x * (3.0 - 2.0 * x)
}

/// How far round a long gun the left palm may be: from flat under it to on its left side (degrees).
const ROUND_DEG: (f32, f32) = (0.0, 18.0);
/// The fingers go across the gun, this far from the way it points (degrees).
const ACROSS_DEG: f32 = 65.0;

/// The left hand's fingers and thumb on a long gun that points along `dir`, `up` its own up: the
/// palm against it, from below or from the left as the controller's own (`palm`) is nearer to,
/// the fingers across it and the thumb along it.
fn support_turn(dir: Vec3, up: Vec3, palm: Vec3) -> Option<(Vec3, Vec3)> {
    let up = unit(up - dir * up.dot(dir))?;
    let right = cross(dir, up);
    let round = libm::atan2f(palm.dot(right), palm.dot(up)).to_degrees();
    // (Well past the side it is the far way round: a palm turned down or out.)
    let round = if round.is_finite() && round > -120.0 {
        round
    } else {
        180.0
    };
    let (s, c) = libm::sincosf(crate::within(round, ROUND_DEG.0, ROUND_DEG.1).to_radians());
    let out = up * c + right * s;
    let over = right * c - up * s;
    let (s, c) = libm::sincosf(ACROSS_DEG.to_radians());
    let fingers = dir * c + over * s;
    Some((fingers, cross(out, fingers)))
}

/// Where the gun is now (from the right hand as given): muzzle, direction (unit), the right
/// palm, the barrel's "down" (towards the grip, across the barrel) and how far ahead of the
/// palm the muzzle is.
struct Laid {
    muzzle: Vec3,
    dir: Vec3,
    palm: Vec3,
    down: Vec3,
    /// The gun's own down (its grip's way), for the magazine and the kick: `down` above is only
    /// from the palm to the line of the gun's bone, which on a pistol pass within 2 cm of each
    /// other and gave any side at all (0.9.174: a pistol was never reloaded by hand).
    below: Vec3,
    reach: f32,
    /// The left hand holds it up ahead of the right one.
    long: bool,
    /// It does by an upright handle: how far along from the muzzle (below 0).
    handle: Option<f32>,
    /// From the line of the gun's bone to where the left palm holds it.
    low: Vec3,
    /// Where the left palm brings the magazine, when the gun's model says so (0.9.183).
    load: Option<Vec3>,
    mouth: Option<Vec3>,
}

fn lay(right: &Hand, gun: &Gun, p: Palm) -> Option<(Laid, [Vec3; 3])> {
    let f = frame(right.turn?)?;
    let muzzle = right.wrist + in_frame(&f, gun.muzzle);
    let dir = unit(in_frame(&f, gun.dir))?;
    let palm = palm_of(right.wrist, &f, true, p);
    let back = palm - muzzle;
    let reach = -back.dot(dir);
    let down = unit(back - dir * back.dot(dir)).unwrap_or(f[2] * -1.0);
    let below = gun
        .up
        .map(|u| in_frame(&f, u) * -1.0)
        .and_then(|d| unit(d - dir * d.dot(dir)))
        .unwrap_or(down);
    let hash = if gun.len > 0.0 {
        crate::pose::gh_weapon()
    } else {
        0
    };
    let handle = HANDLES.iter().find(|v| v.0 == hash);
    let low = match handle {
        // On its left side, the fingers round its front.
        Some(h) => below * h.2 - cross(below, dir) * HANDLE_SIDE_M,
        None => action::hold(hash).map_or(down * BELOW_M, |z| below * -z),
    };
    let known_long = crate::arsenal::of(hash).is_some_and(|a| !a.short);
    let long = reach > if known_long { SHORTEST_M } else { LONG_M };
    let on_it =
        |v: Vec3| muzzle + dir * (v.x - gun.len) + cross(below * -1.0, dir) * v.y - below * v.z;
    let (load, mouth) = (
        action::load(hash).map(on_it),
        action::mouth(hash).map(on_it),
    );
    (muzzle.is_finite() && reach.is_finite()).then_some((
        Laid {
            muzzle,
            dir,
            palm,
            down,
            below,
            reach,
            long,
            handle: handle.map(|h| -h.1),
            low,
            load,
            mouth,
        },
        f,
    ))
}

/// How far along a long gun from its muzzle (below 0) the left palm holds it, nearest to `at`.
fn along(l: &Laid, at: f32) -> f32 {
    l.handle
        .unwrap_or_else(|| crate::within(at, -l.reach + HOLD_FROM_M, -HOLD_TO_M))
}

/// Where the left palm would hold the gun, from where its controller is: on a long gun the
/// nearest place of the barrel it may hold (and how far along from the muzzle); on a short one
/// next to the right palm.
fn hold_place(l: &Laid, left_palm: Vec3) -> (Vec3, f32, bool) {
    if l.long {
        let at = along(l, (left_palm - l.muzzle).dot(l.dir));
        (l.muzzle + l.dir * at + l.low, at, true)
    } else {
        let to = unit(left_palm - l.palm).unwrap_or(l.down);
        (l.palm + to * CUP_M, 0.0, false)
    }
}

/// One pose call: the hands' goals as given (left, right), the gun in the right hand (if any),
/// the palm's offsets, the mode. Gives what to do to each hand and what was done.
pub fn arrange(
    st: &mut State,
    now_us: u64,
    hands: [Option<Hand>; 2],
    gun: Option<Gun>,
    p: Palm,
    mode: u32,
) -> ([Twist; 2], Done) {
    let mut done = Done {
        near: f32::NAN,
        ..Done::default()
    };
    let dt = if st.time_us == 0 || now_us < st.time_us || now_us - st.time_us > GAP_US {
        st.way = 0.0;
        st.held = false;
        st.stock = Stock::NEW;
        0
    } else {
        now_us - st.time_us
    };
    st.time_us = now_us;
    let laid = match (mode != OFF, hands, gun) {
        (true, [Some(l), Some(r)], Some(g)) => lay(&r, &g, p).and_then(|(laid, _)| {
            let lf = frame(l.turn?)?;
            Some((laid, palm_of(l.wrist, &lf, false, p)))
        }),
        _ => None,
    };
    // Take hold or let go.
    let mut want = false;
    if let Some((laid, left_palm)) = laid.as_ref() {
        let place = if st.held && st.long && laid.long {
            // Held: where it was taken (the hand does not slide along the barrel).
            laid.muzzle + laid.dir * along(laid, st.at) + laid.low
        } else {
            hold_place(laid, *left_palm).0
        };
        let turning = st.held && st.long && laid.long;
        let near = if turning {
            // Held, the gun turns to the left hand: what counts is how far along the barrel the
            // hand has gone from where it took it, and a hand well off to the side (agarre7:
            // measured against the gun as the right hand alone has it, a turn over some 27
            // degrees let go, and the gun sprang back).
            let (a, b) = (place - laid.palm, *left_palm - laid.palm);
            match (unit(a), unit(b)) {
                (Some(x), Some(y)) if x.dot(y) >= HELD_COS => (a.length() - b.length()).abs(),
                _ => f32::INFINITY,
            }
        } else {
            (*left_palm - place).length()
        };
        done.near = near;
        want = if turning {
            near < HELD_ALONG_M
        } else if st.held {
            near < LET_GO_M
        } else {
            near < TAKE_M
        };
        if want && !st.held {
            let (_, at, long) = hold_place(laid, *left_palm);
            st.at = at;
            st.long = long;
            done.took = true;
        } else if want && st.long != (laid.long) {
            // The gun's length was read anew (dosmanos4: taken while the rifle still read short,
            // the left hand stayed cupping the right one): hold it as what it is now.
            let (_, at, long) = hold_place(laid, *left_palm);
            st.at = at;
            st.long = long;
        }
    }
    if st.held && !want {
        done.let_go = true;
    }
    st.held = want;
    let step = dt as f32 / EASE_US as f32;
    st.way = if want {
        (st.way + step).min(1.0)
    } else {
        (st.way - step).max(0.0)
    };
    let w = ease(st.way);
    if w <= 0.0 {
        st.stock = Stock::NEW;
    }
    let mut out = [Twist::NONE; 2];
    let Some((laid, left_palm)) = laid else {
        return (out, done);
    };
    if w <= 0.0 {
        return (out, done);
    }
    let [Some(l), Some(_)] = hands else {
        return (out, done);
    };
    if st.long && laid.long {
        // Where the left hand holds, as the right hand alone has the gun.
        let at = along(&laid, st.at);
        let hold = laid.muzzle + laid.dir * at + laid.low;
        let (Some(from), Some(to)) = (unit(hold - laid.palm), unit(left_palm - laid.palm)) else {
            return (out, done);
        };
        // (0.9.188) The tremble of the hands off it, as with a stock at the shoulder.
        let to = st.stock.steady(st.level, to, st.axes, now_us);
        let q = part(arc(from, to), w);
        out[1] = Twist {
            q,
            pivot: laid.palm,
            shift: Vec3::new(0.0, 0.0, 0.0),
        };
        done.turned_deg = turn_deg(q);
        // The left hand on the gun where it now holds, its palm turned to it (0.9.187: it stayed as
        // its controller was turned, and the fingers went into the gun).
        let held = laid.palm + rotate(q, hold - laid.palm);
        let turn = l
            .turn
            .and_then(|t| Some((t, frame(t)?)))
            .and_then(|(t, f)| {
                let (dir, up) = (rotate(q, laid.dir), rotate(q, laid.below * -1.0));
                if laid.handle.is_some() {
                    return Some((crate::pose::frame_turn(t.0, t.1, dir, up)?, held));
                }
                let (a, b) = support_turn(dir, up, f[2])?;
                // Round the gun as it is turned, as far from its line as right under it.
                let far = laid.low.dot(laid.below).max(0.0);
                Some((
                    crate::pose::frame_turn(t.0, t.1, a, b)?,
                    held - rotate(q, laid.below) * far - cross(a, b) * far,
                ))
            });
        let held = turn.map_or(held, |t| t.1);
        let turn = turn.map_or([0.0, 0.0, 0.0, 1.0], |t| part(t.0, w));
        let shift = (held - (l.wrist + rotate(turn, left_palm - l.wrist))) * w;
        out[0] = Twist {
            q: turn,
            pivot: l.wrist,
            shift,
        };
        done.moved_m = shift.length();
    } else {
        let (place, _, _) = hold_place(&laid, left_palm);
        let shift = (place - left_palm) * w;
        out[0] = Twist {
            q: [0.0, 0.0, 0.0, 1.0],
            pivot: l.wrist,
            shift,
        };
        done.moved_m = shift.length();
    }
    (out, done)
}

/// The test's hands (mode [`TEST`]), in the ped's axes from the head bone: the right hand in
/// front of the chest pointing ahead (thumb up), the left one where it would hold `gun` (in the
/// right hand's frame; `None`: not seen yet, then beside the right hand), swaying some 4 cm
/// across the barrel every two seconds so the gun has to follow it. Gives (left, right): wrist,
/// then fingers and thumb's side.
pub fn test_hands(now_us: u64, gun: Option<Gun>, p: Palm) -> [(Vec3, (Vec3, Vec3)); 2] {
    let phase = (now_us % 2_000_000) as f32 / 2_000_000.0 * core::f32::consts::TAU;
    let (s, c) = (libm::sinf(phase), libm::cosf(phase));
    let rt = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
    let right = Hand {
        wrist: Vec3::new(0.12, 0.18, -0.22),
        turn: Some(rt),
    };
    let lt = (Vec3::new(0.3, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
    let lf = frame(lt).unwrap_or([
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.0),
    ]);
    let rf = frame(rt).unwrap_or(lf);
    let r_palm = palm_of(right.wrist, &rf, true, p);
    let l_palm = match gun.and_then(|g| lay(&right, &g, p)) {
        Some((l, _)) if l.long => {
            let side = unit(cross(l.dir, l.down)).unwrap_or(Vec3::new(1.0, 0.0, 0.0));
            let at = along(&l, -l.reach * 0.5);
            l.muzzle + l.dir * at + l.low + side * (0.04 * c) + l.down * (0.04 * s)
        }
        Some((l, _)) => {
            l.palm + Vec3::new(-CUP_M, 0.0, -0.01) + Vec3::new(0.0, 0.015 * c, 0.015 * s)
        }
        None => r_palm + Vec3::new(-CUP_M, 0.0, -0.01),
    };
    // Every 8 s the test also reloads by hand: the left palm to the belt, then to the magazine.
    let r8 = now_us % 8_000_000;
    let l_palm = match gun.and_then(|g| lay(&right, &g, p)) {
        Some((l, _)) if (5_000_000..5_700_000).contains(&r8) => l.palm + l.below * (FETCH_M + 0.10),
        Some((l, _)) if (5_700_000..6_400_000).contains(&r8) => mag_place(&l),
        _ => l_palm,
    };
    // Wrist from palm, the other way round from palm_of.
    let lw = l_palm - lf[0] * p.back - lf[2] * p.depth;
    [(lw, lt), (right.wrist, rt)]
}

// --- What the player's last pose call did, for the other skeletons and the log. ---

struct Cell<T: Copy> {
    busy: AtomicBool,
    v: UnsafeCell<T>,
}

// SAFETY: the value is only touched with `busy` held.
unsafe impl<T: Copy> Sync for Cell<T> {}

impl<T: Copy> Cell<T> {
    const fn new(v: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            v: UnsafeCell::new(v),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: `busy` is held.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}

#[derive(Clone, Copy)]
struct Kept {
    /// The kick of the gun's shots (kick.rs).
    kick: Kick,
    /// When both hands and a gun were last given (us): a magazine can be put in by hand.
    ready_us: u64,
    mag: Mag,
    left_busy: bool,
    /// The slide or the pump in the left hand (action.rs).
    act: Act,
    /// How much the left hand is drawn to the slide or the handle, and by how far.
    grab: (f32, Vec3),
    /// Where the left hand goes next, whether that is the gun, and whether it is there.
    goal: Option<(Vec3, bool, bool)>,
    /// Where the slide or the pump waits for it, whether it is there, and when (us).
    act_goal: Option<(Vec3, bool, u64)>,
    state: State,
    twist: [Twist; 2],
    time_us: u64,
    calls: u32,
    with_gun: u32,
    holding: u32,
    took: u32,
    let_go: u32,
    long: u32,
    max_deg: f32,
    max_moved: f32,
    last_near: f32,
    reach: f32,
    gun: [f32; 6],
    /// The gun last seen and when; calls that went on with it; why it was let go.
    last_gun: Option<Gun>,
    last_gun_us: u64,
    bridged: u32,
    go_no_gun: u32,
    go_no_hands: u32,
    go_far: u32,
    go_shot: u32,
    /// The gun as the call before had it; lines told so far.
    prev_gun: Option<Gun>,
    told: u32,
}

static KEPT: Cell<Kept> = Cell::new(Kept {
    kick: Kick::NEW,
    ready_us: 0,
    mag: Mag::NEW,
    left_busy: false,
    act: Act::NEW,
    grab: (
        0.0,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    ),
    goal: None,
    act_goal: None,
    state: State::NEW,
    twist: [Twist::NONE; 2],
    time_us: 0,
    calls: 0,
    with_gun: 0,
    holding: 0,
    took: 0,
    let_go: 0,
    long: 0,
    max_deg: 0.0,
    max_moved: 0.0,
    last_near: f32::NAN,
    reach: f32::NAN,
    gun: [f32::NAN; 6],
    last_gun: None,
    last_gun_us: 0,
    bridged: 0,
    go_no_gun: 0,
    go_no_hands: 0,
    go_far: 0,
    go_shot: 0,
    prev_gun: None,
    told: 0,
});
static MODE: AtomicU32 = AtomicU32::new(ON);
static PALM: [AtomicU32; 2] = [AtomicU32::new(0x3da3_d70a), AtomicU32::new(0x3ca3_d70a)];

pub fn set_mode(mode: u32) {
    MODE.store(mode.min(TEST), Ordering::Relaxed);
}

pub fn mode() -> u32 {
    MODE.load(Ordering::Relaxed)
}

/// The palm's offsets from the wrist (the mod's `hand_back`, `hand_depth`).
pub fn set_palm(back: f32, depth: f32) {
    if back.is_finite() && depth.is_finite() {
        PALM[0].store(back.to_bits(), Ordering::Relaxed);
        PALM[1].store(depth.to_bits(), Ordering::Relaxed);
    }
}

pub fn palm() -> Palm {
    Palm {
        back: f32::from_bits(PALM[0].load(Ordering::Relaxed)),
        depth: f32::from_bits(PALM[1].load(Ordering::Relaxed)),
    }
}

/// How far the gun reaches ahead of the right palm, from the right hand as given (for the test).
pub fn reach_of(right: &Hand, gun: &Gun) -> Option<f32> {
    lay(right, gun, palm()).map(|(l, _)| l.reach)
}

/// The player's pose call: works out and keeps what is done to each hand (see [`arrange`]).
pub fn arrange_player(now_us: u64, hands: [Option<Hand>; 2], gun: Option<Gun>) {
    let p = palm();
    let mode = mode();
    let reach = match (hands[1], gun) {
        (Some(r), Some(g)) => reach_of(&r, &g),
        _ => None,
    };
    let ped = viper_rt::engine::local_ped();
    let axes = viper_rt::engine::plausible(ped)
        // SAFETY: the player's pose call: the local player's ped is there.
        .then(|| unsafe { viper_rt::engine::basis(ped) })
        .filter(|a| a.iter().all(|v| v.is_finite()));
    let line = KEPT.with(|k| {
        let mut line: Option<String> = None;
        let gun = match gun {
            Some(g) => {
                k.last_gun = Some(g);
                k.last_gun_us = now_us;
                Some(g)
            }
            None if k.state.held && now_us.saturating_sub(k.last_gun_us) < GUN_KEEP_US => {
                k.bridged += 1;
                k.last_gun
            }
            None => None,
        };
        let hash = crate::pose::gh_weapon();
        let wants = action::wants(hash);
        // A hand that goes to a pistol's slide does not take hold of the pistol.
        let slides = wants.is_some_and(|(kind, _)| kind != Kind::Pump);
        k.state.level = crate::stock::level();
        k.state.axes = axes;
        let (mut twist, done) = arrange(&mut k.state, now_us, hands, gun, p, if slides || k.mag.carried { OFF } else { mode });
        // The shots kick the gun in the hands (kick.rs).
        let how = kick::how();
        if let (true, Some(right), Some(g)) = (how > 0.0, hands[1], gun) {
            if let Some((l, _)) = lay(&right, &g, p) {
                let hold = ease(k.state.way);
                let known = crate::arsenal::of(crate::pose::gh_weapon()).map(|a| (a.kick, !a.short, a.feel));
                let by = k.kick.step(now_us, crate::pose::shots_mine(), known, hold > 0.5);
                kick::add(&mut twist, by.map(|v| v * how), l.dir, l.below, right.wrist, hold);
            }
        }
        if done.let_go {
            let why = if gun.is_none() {
                k.go_no_gun += 1;
                "no gun seen"
            } else if hands[0].is_none() || hands[1].is_none() {
                k.go_no_hands += 1;
                "a hand not given"
            } else {
                k.go_far += 1;
                "the left hand away"
            };
            if crate::pose::since_shot_us(now_us).is_some_and(|d| d < 1_000_000) {
                k.go_shot += 1;
            }
            if k.told < 60 {
                k.told += 1;
                line = Some(format!(
                    "vr two hands: let go ({why}): the left palm {:.2} m from where it held, the gun reaches {:.2} m, held {:.2} m from the muzzle, {} after a shot; the gun now {}, the call before {}",
                    done.near,
                    k.reach,
                    k.state.at,
                    shot_word(now_us),
                    gun_word(gun),
                    gun_word(k.prev_gun)
                ));
            }
        }
        // The hand taken to the slide or the handle, and eased off it.
        let mut at_part = None;
        let grab_step = now_us.saturating_sub(k.time_us) as f32 / GRAB_US;
        // Reload by hand: the left controller fetched a magazine and put it in (reload.rs).
        if let (true, Some(left), Some(right), Some(g)) = (mode != OFF, hands[0], hands[1], gun) {
            if let (Some((l, _)), Some(f)) = (lay(&right, &g, p), left.turn.and_then(frame)) {
                k.ready_us = now_us;
                let palm = palm_of(left.wrist, &f, false, p);
                let holds = k.state.held;
                k.mag.carry(holds, (palm - mag_place(&l)).length(), (palm - l.palm).dot(l.below), crate::magazine::none_in());
                if mag_step(&mut k.mag, now_us, palm, &l) {
                    RELOADS.fetch_add(1, Ordering::Relaxed);
                }
                let off = palm - l.palm;
                let along = crate::within(off.dot(l.dir), 0.0, l.reach);
                k.left_busy = holds || k.mag.carried || (off - l.dir * along).length() < AT_GUN_M;
                let fetched = k.mag.fetched_us != 0;
                let at = if fetched { mag_place(&l) } else { fetch_place(&l) };
                let there = (palm - at).length() < INSERT_SEEN_M + 0.06;
                // (On the gun, not where the palm under it goes.)
                k.goal = Some((if fetched { l.mouth.unwrap_or(at - l.below * 0.035) } else { at }, fetched, there));
                // The slide or the pump (action.rs).
                let back = if g.len > 0.0 {
                    let (up, bone) = (l.below * -1.0, l.muzzle - l.dir * g.len);
                    let side = cross(up, l.dir);
                    let d = palm - bone;
                    let on_gun = Vec3::new(d.dot(l.dir), d.dot(side), d.dot(up));
                    let reach = (holds && k.state.long).then(|| (palm - l.palm).length());
                    let (back, held) = action::step(&mut k.act, hash, on_gun, reach, crate::pose::shots_mine(), now_us);
                    let place = |v: Vec3| bone + l.dir * v.x + side * v.y + up * v.z;
                    at_part = held.map(|v| place(v) - palm);
                    if let Some((kind, at)) = action::wants(hash) {
                        let back = if kind == Kind::Slide { action::shown(hash, now_us).unwrap_or(0.0) } else { back };
                        let at = bone + l.dir * (at.x - back) + side * at.y + up * at.z;
                        let there = if kind == Kind::Pump { holds } else { (palm - at).length() < 0.11 };
                        k.act_goal = Some((twist[1].wrist(at), there, now_us));
                    }
                    back
                } else {
                    0.0
                };
                // The hand goes back with the pump.
                twist[0].shift = twist[0].shift - rotate(twist[1].q, l.dir) * (back * ease(k.state.way));
            }
        }
        k.grab = match at_part {
            Some(shift) => ((k.grab.0 + grab_step).min(1.0), shift),
            None => ((k.grab.0 - grab_step).max(0.0), k.grab.1),
        };
        twist[0].shift = twist[0].shift + k.grab.1 * ease(k.grab.0);
        k.twist = twist;
        k.time_us = now_us;
        k.calls = k.calls.wrapping_add(1);
        if gun.is_some() {
            k.with_gun += 1;
        }
        if k.state.held {
            k.holding += 1;
            if k.state.long {
                k.long += 1;
            }
        }
        k.took += u32::from(done.took);
        k.let_go += u32::from(done.let_go);
        if done.turned_deg.is_finite() && done.turned_deg > k.max_deg {
            k.max_deg = done.turned_deg;
        }
        if done.moved_m.is_finite() && done.moved_m > k.max_moved {
            k.max_moved = done.moved_m;
        }
        k.last_near = done.near;
        if let Some(r) = reach {
            k.reach = r;
        }
        if let Some(g) = gun {
            k.gun = [g.muzzle.x, g.muzzle.y, g.muzzle.z, g.dir.x, g.dir.y, g.dir.z];
        }
        // The gun as read in the hand, from one call to the next: a jump (over 15 degrees or
        // 10 cm) is told (agarre8: the gun twisted in the frame of a shot).
        if let (Some(a), Some(b)) = (k.prev_gun, gun) {
            let jumped = a.dir.dot(b.dir) < 0.966 || (a.muzzle - b.muzzle).length() > 0.10;
            if jumped && line.is_none() && k.told < 60 {
                k.told += 1;
                line = Some(format!(
                    "vr two hands: the gun read in the hand jumped{}: {} then {}, {} after a shot",
                    if k.state.held { " (held by the left hand)" } else { "" },
                    gun_word(Some(a)),
                    gun_word(Some(b)),
                    shot_word(now_us)
                ));
            }
        }
        k.prev_gun = gun;
        line
    });
    if let Some(l) = line {
        viper::log!("{l}");
    }
}

fn gun_word(g: Option<Gun>) -> String {
    g.map_or(String::from("none"), |g| {
        format!(
            "muzzle [{:.3}, {:.3}, {:.3}] pointing [{:.3}, {:.3}, {:.3}]",
            g.muzzle.x, g.muzzle.y, g.muzzle.z, g.dir.x, g.dir.y, g.dir.z
        )
    })
}

fn shot_word(now_us: u64) -> String {
    crate::pose::since_shot_us(now_us).map_or(String::from("no shot yet"), |d| {
        format!("{:.0} ms", d as f32 / 1000.0)
    })
}

/// What the player's last pose call does to hand `k`'s goal (none if it is old).
pub fn twist(k: usize, now_us: u64) -> Twist {
    KEPT.with(|kept| {
        if kept.time_us == 0 || now_us.saturating_sub(kept.time_us) > FRESH_US {
            Twist::NONE
        } else {
            kept.twist[k.min(1)]
        }
    })
}

/// How far the left hand holds the gun now (0: not at all, 1: fully; eased), for the fingers.
pub fn holding(now_us: u64) -> f32 {
    KEPT.with(|k| {
        if k.time_us == 0 || now_us.saturating_sub(k.time_us) > FRESH_US {
            0.0
        } else {
            ease(k.state.way)
        }
    })
}

/// For the log.
pub fn note() -> String {
    KEPT.with(|k| {
        let r = k.reach;
        format!(
            " | two hands ({}): {} calls, {} with a gun in the right hand (last reaches {} ahead of the palm: {}), held in {} ({} on a long gun), took hold {} times, let go {}, the gun turned at most {:.0} degrees, the left hand moved at most {:.2} m, the left palm last {} from where it would hold",
            match mode() {
                OFF => "off",
                TEST => "on, test hands",
                _ => "on",
            },
            k.calls,
            k.with_gun,
            if r.is_finite() { format!("{r:.2} m") } else { String::from("?") },
            if !r.is_finite() { "?" } else if r > LONG_M { "long gun" } else { "short gun" },
            k.holding,
            k.long,
            k.took,
            k.let_go,
            k.max_deg,
            k.max_moved,
            if k.last_near.is_finite() { format!("{:.2} m", k.last_near) } else { String::from("?") },
        ) + &format!(
            "; let go for: no gun seen {}, a hand not given {}, the left hand away {} (within 1 s of a shot {}); calls gone on with the last gun seen {}",
            k.go_no_gun, k.go_no_hands, k.go_far, k.go_shot, k.bridged
        ) + &format!(
            "; the gun last in the right hand's frame (x fingers, y thumb, z cross; from the wrist): muzzle [{:.3}, {:.3}, {:.3}] pointing [{:.3}, {:.3}, {:.3}]",
            k.gun[0], k.gun[1], k.gun[2], k.gun[3], k.gun[4], k.gun[5]
        )
    })
}

/// Clears the counts (not the state).
pub fn reset_counts() {
    KEPT.with(|k| {
        k.calls = 0;
        k.with_gun = 0;
        k.holding = 0;
        k.took = 0;
        k.let_go = 0;
        k.long = 0;
        k.max_deg = 0.0;
        k.max_moved = 0.0;
        k.bridged = 0;
        k.go_no_gun = 0;
        k.go_no_hands = 0;
        k.go_far = 0;
        k.go_shot = 0;
    });
}

// --- Reload by hand (VR, no animation; reload.rs fills the clip). ---

/// Where a magazine goes, from the right palm: on a long gun this far ahead and below the
/// barrel; on a short one (in the grip) straight below the palm.
const MAG_AHEAD_M: f32 = 0.10;
const MAG_BELOW_M: f32 = 0.12;
const MAG_GRIP_BELOW_M: f32 = 0.10;
/// The left palm this far below the right one (along the gun's down) has fetched a magazine...
const FETCH_M: f32 = 0.30;
/// ...which goes in when the palm comes this near where it goes, within this long.
const INSERT_M: f32 = 0.08;
/// ...a little more with the magazine seen in the hand: before the hand takes hold of the gun.
const INSERT_SEEN_M: f32 = 0.11;
/// The left palm this near the gun is at it.
const AT_GUN_M: f32 = 0.18;
const FETCH_KEEP_US: u64 = 4_000_000;
/// Once seen in the hand it is held this long.
const CARRY_KEEP_US: u64 = 15_000_000;
/// Back at the belt by this much more it is put away.
const BACK_M: f32 = 0.05;
/// The magazine is seen in the hand from this near to where it goes (m).
const SEEN_M: f32 = 0.26;

#[derive(Clone, Copy)]
struct Mag {
    fetched_us: u64,
    fetches: u32,
    inserts: u32,
    nearest: f32,
    /// In the left hand on its way up to the gun, to be seen there (magazine.rs).
    carried: bool,
}

impl Mag {
    const NEW: Mag = Mag {
        fetched_us: 0,
        fetches: 0,
        inserts: 0,
        nearest: f32::NAN,
        carried: false,
    };

    /// Whether the magazine fetched is seen in the hand: from near the gun on (an arm that just
    /// hangs has "fetched" one all the time), or as it leaves the belt if the gun has none; not in
    /// a hand that holds the gun. Once in the hand it stays there until it is put in or taken back
    /// to the belt (0.9.187: a hand a little further off lost it). `far`: the palm from where it
    /// goes in (m); `low`: how far below the gun's palm it is.
    fn carry(&mut self, holds: bool, far: f32, low: f32, none_in: bool) {
        self.carried = self.fetched_us != 0
            && if self.carried {
                low < FETCH_M + BACK_M
            } else {
                !holds && low < FETCH_M && (none_in || far < SEEN_M)
            };
    }
}

/// Reloads asked for by the hand and not yet done.
static RELOADS: AtomicU32 = AtomicU32::new(0);

/// The gun in the hand is a revolver: its rounds go into the cylinder, ahead of the grip.
fn cylinder() -> bool {
    crate::arsenal::of(crate::pose::gh_weapon())
        .is_some_and(|a| a.short && a.load == crate::arsenal::Load::Cylinder)
}

fn mag_place(l: &Laid) -> Vec3 {
    if let Some(at) = l.load {
        return at;
    }
    if l.reach > LONG_M {
        l.palm + l.dir * MAG_AHEAD_M + l.below * MAG_BELOW_M
    } else {
        l.palm
            + if cylinder() {
                l.dir * 0.09 + l.below * 0.01
            } else {
                l.below * MAG_GRIP_BELOW_M
            }
    }
}

/// One look at the left palm: `true` when it has just put a magazine in.
fn mag_step(m: &mut Mag, now_us: u64, left_palm: Vec3, l: &Laid) -> bool {
    if (left_palm - l.palm).dot(l.below) > FETCH_M {
        if m.fetched_us == 0 {
            m.fetches += 1;
        }
        m.fetched_us = now_us.max(1);
        return false;
    }
    if m.fetched_us == 0 {
        return false;
    }
    if now_us.saturating_sub(m.fetched_us)
        > if m.carried {
            CARRY_KEEP_US
        } else {
            FETCH_KEEP_US
        }
    {
        (m.fetched_us, m.carried) = (0, false);
        return false;
    }
    let d = (left_palm - mag_place(l)).length();
    if !(m.nearest <= d) {
        m.nearest = d;
    }
    if d < if m.carried { INSERT_SEEN_M } else { INSERT_M } {
        m.fetched_us = 0;
        m.inserts += 1;
        return true;
    }
    false
}

/// The magazine in the left hand, for the eyes (magazine.rs): whether it is on its way to the gun
/// and how many were put in so far.
pub fn magazine(now_us: u64) -> (bool, u32) {
    KEPT.with(|k| {
        (
            k.mag.carried && now_us.saturating_sub(k.ready_us) < FRESH_US,
            k.mag.inserts,
        )
    })
}

/// For the eyes (guide.rs): where the left hand goes next to reload (the ped's axes), whether that
/// is the gun (else where a magazine is taken), and whether the palm is about there.
pub fn reload_goal(now_us: u64) -> Option<(Vec3, bool, bool)> {
    KEPT.with(|k| {
        k.goal
            .filter(|_| now_us.saturating_sub(k.ready_us) < FRESH_US)
    })
}

/// For the eyes: where the slide or the pump waits for the left hand, and whether it is there.
pub fn act_goal(now_us: u64) -> Option<(Vec3, bool)> {
    KEPT.with(|k| {
        k.act_goal
            .filter(|g| now_us.saturating_sub(g.2) < 100_000)
            .map(|g| (g.0, g.1))
    })
}

/// Where a magazine is taken: a little further down than it has to be, on the left of the belt.
fn fetch_place(l: &Laid) -> Vec3 {
    let at = l.palm + l.below * (FETCH_M + 0.05) - Vec3::new(0.10, 0.0, 0.0);
    Vec3::new(at.x, at.y * 0.8, at.z)
}

/// The left hand holds the gun, is at it, or has a magazine: its grip is not the weapon wheel's.
pub fn flags(now_us: u64) -> u32 {
    /// VRG1 (host 0.5.48).
    const GAME_LEFT_BUSY: u32 = 1 << 27;
    const GAME_AT_BELT: u32 = 1 << 28;
    KEPT.with(|k| match now_us.saturating_sub(k.ready_us) < 200_000 {
        true if k.left_busy => GAME_LEFT_BUSY,
        true if k.mag.fetched_us != 0 => GAME_AT_BELT,
        _ => 0,
    })
}

/// Whether a magazine can be put in by hand now: both hands are the player's, one with a gun.
pub fn can_reload(now_us: u64) -> bool {
    KEPT.with(|k| k.ready_us != 0 && now_us.saturating_sub(k.ready_us) < 500_000) && mode() != OFF
}

/// Takes the reloads the hand asked for since the last call.
pub fn take_reloads() -> u32 {
    RELOADS.swap(0, Ordering::Relaxed)
}

/// For the log.
pub fn reload_note() -> String {
    KEPT.with(|k| {
        format!(
            "; magazines fetched {}, put in {}, nearest to the magazine's place {}",
            k.mag.fetches,
            k.mag.inserts,
            if k.mag.nearest.is_finite() {
                format!("{:.2} m", k.mag.nearest)
            } else {
                String::from("?")
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Palm = Palm {
        back: 0.08,
        depth: 0.02,
    };

    fn near(a: Vec3, b: Vec3, m: f32) -> bool {
        (a - b).length() < m
    }

    /// A rifle: muzzle 0.7 m ahead of the wrist along the fingers, a little above (thumb side).
    fn rifle() -> Gun {
        Gun {
            muzzle: Vec3::new(0.70, 0.05, 0.0),
            dir: Vec3::new(1.0, 0.0, 0.0),
            up: None,
            len: 0.0,
        }
    }

    fn pistol() -> Gun {
        Gun {
            muzzle: Vec3::new(0.22, 0.06, 0.0),
            dir: Vec3::new(1.0, 0.0, 0.0),
            up: None,
            len: 0.0,
        }
    }

    fn right() -> Hand {
        Hand {
            wrist: Vec3::new(0.15, 0.30, 1.30),
            turn: Some((Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0))),
        }
    }

    fn left_at(palm: Vec3) -> Hand {
        let turn = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
        let f = frame(turn).unwrap();
        // wrist so that palm_of(wrist) == palm on the left hand
        let wrist = palm - f[0] * P.back - f[2] * P.depth;
        let h = Hand {
            wrist,
            turn: Some(turn),
        };
        assert!(near(palm_of(h.wrist, &f, false, P), palm, 1.0e-5));
        h
    }

    fn run(st: &mut State, t0: u64, hands: [Option<Hand>; 2], gun: Gun) -> ([Twist; 2], Done) {
        let mut last = arrange(st, t0, hands, Some(gun), P, ON);
        for i in 1..=20 {
            last = arrange(st, t0 + i * 20_000, hands, Some(gun), P, ON);
        }
        last
    }

    #[test]
    fn a_magazine_stays_in_the_hand() {
        let mut m = Mag {
            fetched_us: 1,
            ..Mag::NEW
        };
        // Out of the belt but far from the gun: only for a gun with none in.
        m.carry(false, 0.5, 0.2, false);
        assert!(!m.carried);
        m.carry(false, 0.5, 0.2, true);
        assert!(m.carried);
        // Held far away, and at the edge of the belt; put away further down.
        m.carry(false, 0.9, -0.3, false);
        assert!(m.carried);
        m.carry(false, 0.4, 0.32, false);
        assert!(m.carried);
        m.carry(false, 0.4, 0.36, false);
        assert!(!m.carried);
        // Not in a hand that already holds the gun.
        m.carry(true, 0.1, 0.1, true);
        assert!(!m.carried);
    }

    #[test]
    fn reload_by_hand() {
        let r = right();
        let (l, _) = lay(&r, &rifle(), P).unwrap();
        let mut m = Mag::NEW;
        // Near the magazine without fetching one: nothing (taking hold of the gun).
        assert!(!mag_step(&mut m, 1_000, mag_place(&l), &l));
        // Down to the belt, then up into the gun: a reload, once.
        assert!(!mag_step(&mut m, 2_000, l.palm + l.down * 0.4, &l));
        assert!(!mag_step(&mut m, 3_000, l.palm + l.down * 0.2, &l));
        assert!(mag_step(&mut m, 4_000, mag_place(&l) + l.down * 0.03, &l));
        assert!(!mag_step(&mut m, 5_000, mag_place(&l), &l));
        // Too slow: forgotten.
        assert!(!mag_step(&mut m, 6_000, l.palm + l.down * 0.4, &l));
        assert!(!mag_step(
            &mut m,
            6_000 + FETCH_KEEP_US + 1,
            mag_place(&l),
            &l
        ));
        assert_eq!((m.fetches, m.inserts), (2, 1));
    }

    #[test]
    fn the_palm_and_the_wrist_agree_with_the_mod() {
        // lib.rs: wrist = grip - along * back + (along x thumb) * (right ? depth : -depth)
        let turn = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
        let f = frame(turn).unwrap();
        let grip = Vec3::new(0.1, 0.2, 0.3);
        for right in [true, false] {
            let s = if right { 1.0 } else { -1.0 };
            let wrist = grip - f[0] * P.back + f[2] * (s * P.depth);
            assert!(near(palm_of(wrist, &f, right, P), grip, 1.0e-6));
        }
    }

    #[test]
    fn a_left_hand_far_away_holds_nothing() {
        let mut st = State::NEW;
        let l = left_at(Vec3::new(-0.3, 0.2, 1.0));
        let (tw, d) = run(&mut st, 1_000_000, [Some(l), Some(right())], rifle());
        assert!(!st.held);
        assert_eq!(tw, [Twist::NONE; 2]);
        assert!(d.near > LET_GO_M);
    }

    #[test]
    fn a_left_hand_under_the_barrel_takes_a_rifle_and_aims_it() {
        let mut st = State::NEW;
        let r = right();
        let g = rifle();
        let (laid, _) = lay(&r, &g, P).unwrap();
        assert!(laid.reach > LONG_M);
        // The left controller 0.35 m ahead of the right palm, 4 cm lower and 3 cm to the left
        // of the barrel: the gun should turn to point from the right palm through it.
        let hold = laid.muzzle + laid.dir * -0.30 + laid.down * BELOW_M;
        let l_palm = hold + Vec3::new(-0.03, 0.0, -0.04);
        let l = left_at(l_palm);
        let (tw, d) = run(&mut st, 1_000_000, [Some(l), Some(r)], g);
        assert!(st.held && st.long);
        assert!(
            d.turned_deg > 1.0 && d.turned_deg < 20.0,
            "{}",
            d.turned_deg
        );
        // Where the left hand holds, after the turn, is on the line from the right palm to the
        // left controller.
        let held = tw[1].pivot + rotate(tw[1].q, hold - tw[1].pivot);
        let want = unit(l_palm - laid.palm).unwrap();
        let got = unit(held - laid.palm).unwrap();
        assert!(want.dot(got) > 0.9999, "{:?} {:?}", want, got);
        // And the left hand is put there.
        let lw = tw[0].wrist(l.wrist);
        let lf = frame(tw[0].turn(l.turn.unwrap())).unwrap();
        assert!(near(palm_of(lw, &lf, false, P), held, 0.025));
        // The right palm stays where its controller is.
        let rf = frame(r.turn.unwrap()).unwrap();
        let rw = tw[1].wrist(r.wrist);
        let rf2 = frame(tw[1].turn(r.turn.unwrap())).unwrap();
        assert!(near(
            palm_of(rw, &rf2, true, P),
            palm_of(r.wrist, &rf, true, P),
            1.0e-4
        ));
    }

    #[test]
    fn the_palm_lies_against_a_long_gun() {
        let (y, z, x) = (
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        // The palm up, to the right, down: up, half way up the left side, the same.
        for (palm, deg) in [
            (z, 0.0f32),
            (x, 18.0),
            (z * -1.0 + x * 0.1, 18.0),
            (x * -1.0, 0.0),
        ] {
            let (f, t) = support_turn(y, z, palm).unwrap();
            let n = cross(f, t);
            let r = deg.to_radians();
            assert!(near(n, z * r.cos() + x * r.sin(), 1.0e-4), "{n:?}");
            assert!(f.dot(x) > 0.3 && f.dot(y) > 0.3 && t.dot(y) > 0.8);
        }
    }

    #[test]
    fn a_rifle_lets_go_only_well_away_and_eases() {
        let mut st = State::NEW;
        let r = right();
        let g = rifle();
        let (laid, _) = lay(&r, &g, P).unwrap();
        let hold = laid.muzzle + laid.dir * -0.30 + laid.down * BELOW_M;
        run(&mut st, 1_000_000, [Some(left_at(hold)), Some(r)], g);
        assert!(st.held);
        // 12 cm off: still held.
        let (_, d) = run(
            &mut st,
            1_420_000,
            [Some(left_at(hold + Vec3::new(-0.12, 0.0, 0.0))), Some(r)],
            g,
        );
        assert!(st.held && !d.let_go);
        // 22 cm off to the side: the gun turns to it, still held (agarre7).
        let (_, d) = run(
            &mut st,
            1_840_000,
            [Some(left_at(hold + Vec3::new(-0.22, 0.0, 0.0))), Some(r)],
            g,
        );
        assert!(st.held && !d.let_go);
        // 70 cm off to the side: let go, and eased away: half way after 75 ms.
        let away = [Some(left_at(hold + Vec3::new(-0.70, 0.0, 0.0))), Some(r)];
        let (_, d) = arrange(&mut st, 2_260_000, away, Some(g), P, ON);
        assert!(!st.held && d.let_go);
        let (tw, _) = arrange(&mut st, 2_335_000, away, Some(g), P, ON);
        assert!(st.way > 0.3 && st.way < 0.7, "{}", st.way);
        assert!(tw[0].shift.length() > 0.01);
        let (tw, _) = arrange(&mut st, 2_520_000, away, Some(g), P, ON);
        assert_eq!(tw, [Twist::NONE; 2]);
    }

    #[test]
    fn a_pistol_is_cupped_and_not_turned() {
        let mut st = State::NEW;
        let r = right();
        let g = pistol();
        let (laid, _) = lay(&r, &g, P).unwrap();
        assert!(laid.reach < LONG_M);
        let l_palm = laid.palm + Vec3::new(-0.07, 0.0, -0.04);
        let l = left_at(l_palm);
        let (tw, _) = run(&mut st, 1_000_000, [Some(l), Some(r)], g);
        assert!(st.held && !st.long);
        assert_eq!(tw[1].q, [0.0, 0.0, 0.0, 1.0]);
        let lf = frame(l.turn.unwrap()).unwrap();
        let lp = palm_of(tw[0].wrist(l.wrist), &lf, false, P);
        assert!(((lp - laid.palm).length() - CUP_M).abs() < 1.0e-4);
    }

    #[test]
    fn no_gun_or_off_does_nothing() {
        let mut st = State::NEW;
        let r = right();
        let l = left_at(Vec3::new(0.1, 0.5, 1.3));
        let (tw, _) = arrange(&mut st, 1_000_000, [Some(l), Some(r)], None, P, ON);
        assert_eq!(tw, [Twist::NONE; 2]);
        let (laid, _) = lay(&r, &rifle(), P).unwrap();
        let l = left_at(laid.muzzle + laid.dir * -0.3);
        for i in 0..10 {
            let (tw, _) = arrange(
                &mut st,
                2_000_000 + i * 20_000,
                [Some(l), Some(r)],
                Some(rifle()),
                P,
                OFF,
            );
            assert_eq!(tw, [Twist::NONE; 2]);
        }
    }

    #[test]
    fn the_test_hands_hold_the_gun() {
        for (g, long) in [(rifle(), true), (pistol(), false)] {
            let mut st = State::NEW;
            let mut held = 0;
            for i in 0..200u64 {
                let t = 1_000_000 + i * 20_000;
                let [(lw, lt), (rw, rt)] = test_hands(t, Some(g), P);
                let r = Hand {
                    wrist: rw,
                    turn: Some(rt),
                };
                let (_, _) = arrange(
                    &mut st,
                    t,
                    [
                        Some(Hand {
                            wrist: lw,
                            turn: Some(lt),
                        }),
                        Some(r),
                    ],
                    Some(g),
                    P,
                    TEST,
                );
                held += u32::from(st.held && st.long == long);
            }
            assert!(held > 190, "{held}");
        }
    }

    #[test]
    fn part_and_arc_agree() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = unit(Vec3::new(1.0, 1.0, 0.0)).unwrap();
        let q = arc(a, b);
        assert!((turn_deg(q) - 45.0).abs() < 0.01);
        assert!((turn_deg(part(q, 0.5)) - 22.5).abs() < 0.01);
        assert!(near(rotate(q, a), b, 1.0e-5));
    }
}
