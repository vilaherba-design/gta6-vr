//! Loose things picked up with the hands and thrown (`hand_grab`): an empty hand by a small prop
//! (the controller buzzes) closes on it with the grip; let go in a swing, it flies the way the
//! hand went, else it drops. The game has nothing like it.
//!
//! The thing hangs from the hand's bone with the game's own attachment, so it goes wherever this
//! mod draws the hand. For the game the hand hangs in its animation, so when let go of the thing
//! is first put where it is seen. What is fixed to the world is found by a small push: a thing
//! that does not move is let be.
//!
//! [`hands`] (pose.rs) keeps the hands as drawn; [`grips`] (the hook) the grips and swings;
//! [`tick`] (the home thread) does the rest.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::{Entity, EntityKind, Game, Result};
use viper_rt::command::{self as raw, Args, Handle, Results};
use viper_rt::engine;
use viper_rt::math::Vec3;

use crate::head::{qmul, rotate};
use crate::memok::readable;
use crate::pose::quat_of;

type Q = [f32; 4];
/// How a thing is turned and where it is.
type Pose = (Q, Vec3);

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The game's script commands used here: their hash and their handler (1.0.2.1).
const ATTACH: (u64, usize) = (0x54F8_6920_9464_42C7, 0x03C0_5B90);
const DETACH: (u64, usize) = (0x4071_352C_9B32_1629, 0x03C0_71E0);
const ATTACHED: (u64, usize) = (0x40A6_3F48_1195_29C5, 0x03C0_DC90);
const DIMENSIONS: (u64, usize) = (0x2FAB_5818_2347_222A, 0x03E8_67B0);
const PLACE: (u64, usize) = (0x53E2_5C7A_DC65_CCAE, 0x03C1_36D0);
const TURN: (u64, usize) = (0x0121_BBE1_6337_CEB2, 0x03C1_4D00);
const WAKE: (u64, usize) = (0x0F1D_F8CF_8EFC_EE52, 0x044F_BB70);
const FROZEN: (u64, usize) = (0xA848_BFF0_F7C2_B682, 0x03C0_DE10);
const USED: [(u64, usize); 8] = [
    ATTACH, DETACH, ATTACHED, DIMENSIONS, PLACE, TURN, WAKE, FROZEN,
];
/// They are all where they were: 0 not looked at, 1 yes, 2 no.
static KNOWN: AtomicU32 = AtomicU32::new(0);

/// Each names itself with its hash (`mov rcx, hash`) near its start.
fn known() -> bool {
    match KNOWN.load(Ordering::Relaxed) {
        0 => {}
        k => return k == 1,
    }
    let base = viper_rt::link::game_base();
    let ok = USED.iter().all(|&(hash, rva)| {
        let at = base + rva;
        // SAFETY: only read, where the memory can be.
        readable(at, 0x400)
            && unsafe { core::slice::from_raw_parts(at as *const u8, 0x400) }
                .windows(8)
                .any(|w| w == hash.to_le_bytes())
    });
    KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    if !ok {
        viper::log!(
            "vr grab: the game's commands are not where they were: nothing can be picked up"
        );
    }
    ok
}

/// # Safety
/// [`known`], on the home thread, with what the command takes.
unsafe fn run(c: (u64, usize), a: &Args, results: u32) -> Results {
    raw::invoke(viper_rt::link::game_base() + c.1, a, results)
}

/// A grip closes at the first, opens under the second.
const CLOSED: f32 = 0.6;
const OPEN: f32 = 0.35;
/// How far the palm may be from the thing (m), and with it already in reach.
const REACH: f32 = 0.14;
const REACH_ON: f32 = 0.18;
/// The longest side and the second one of what a hand takes, and the least (m).
const LONG: f32 = 1.3;
const WIDE: f32 = 0.75;
const LEAST: f32 = 0.015;
/// How deep in the hand it sits (m).
const DEEP: f32 = 0.055;
/// The push, and how long it has to show (m/s, us, m).
const PUSH: f32 = 0.7;
const PUSH_US: u64 = 160_000;
/// (What is fixed does not move at all; what lies under a hand may hardly move.)
const MOVED: f32 = 0.0003;
/// For how long what did not move is let be (us).
const FIXED_US: u64 = 30_000_000;
/// Hands not drawn for this long: let go.
const FRESH_US: u64 = 400_000;
/// How much faster than the hand a thing flies, and the most (m/s); slower swings only drop it.
const GAIN: f32 = 1.6;
const MOST: f32 = 22.0;
const SWING: f32 = 0.8;

/// VRG1 flags: the host keeps that hand's grip from the game and buzzes as the thing comes in
/// reach (as in a holster).
use crate::holster::{GAME_HOLSTER_L, GAME_HOLSTER_R};

struct Cell<T> {
    busy: AtomicBool,
    v: UnsafeCell<T>,
}
// SAFETY: access only through `with`, one caller at a time.
unsafe impl<T: Send> Sync for Cell<T> {}
impl<T> Cell<T> {
    const fn new(v: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            v: UnsafeCell::new(v),
        }
    }
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: we hold `busy`.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        Some(r)
    }
}

/// A hand as drawn, in the ped's axes: its bone, how the bone is turned, where it is, and the way
/// of the fingers and of the thumb.
#[derive(Clone, Copy)]
pub struct Drawn {
    pub bone: u16,
    pub q: Q,
    pub at: Vec3,
    pub along: Vec3,
    pub thumb: Vec3,
}

static DRAWN: Cell<[Option<Drawn>; 2]> = Cell::new([None; 2]);
static DRAWN_US: AtomicU64 = AtomicU64::new(0);

/// pose.rs, once the arms are written.
pub fn hands(now_us: u64, h: [Option<Drawn>; 2]) {
    if on() && DRAWN.with(|d| *d = h).is_some() {
        DRAWN_US.store(now_us, Ordering::Release);
    }
}

/// Each grip (0 to 1, f32 bits; under 0: that hand can't take anything now) and the velocity the
/// hand had when it last opened (world, m/s).
static GRIP: [AtomicU32; 2] = [const { AtomicU32::new(0xBF80_0000) }; 2];
static SWUNG: Cell<[Vec3; 2]> = Cell::new([Vec3::new(0.0, 0.0, 0.0); 2]);
static GRIP_US: AtomicU64 = AtomicU64::new(0);

/// The hook: a hand's grip, if it is free, and its velocity if it opened in this call.
pub fn grip(now_us: u64, k: usize, grip: Option<f32>, opened: Option<Vec3>) {
    if let Some(v) = opened {
        SWUNG.with(|s| s[k] = v);
    }
    GRIP[k].store(grip.unwrap_or(-1.0).to_bits(), Ordering::Release);
    GRIP_US.store(now_us, Ordering::Release);
}

/// Bits 0 and 1: something in reach of the left, the right hand; 2 and 3: something in it.
static STATE: AtomicU32 = AtomicU32::new(0);

pub fn holds(k: usize) -> bool {
    STATE.load(Ordering::Relaxed) & (4 << k) != 0
}

/// The VRG1 flags now.
pub fn flags() -> u32 {
    let s = STATE.load(Ordering::Relaxed);
    (if s & 0b0101 != 0 { GAME_HOLSTER_L } else { 0 })
        | (if s & 0b1010 != 0 { GAME_HOLSTER_R } else { 0 })
}

fn conj(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

/// The angles (pitch, roll, yaw; radians) the game's commands take for a turn, order 2.
fn angles(q: Q) -> Vec3 {
    let (r, f, u) = (
        rotate(q, Vec3::new(1.0, 0.0, 0.0)),
        rotate(q, Vec3::new(0.0, 1.0, 0.0)),
        rotate(q, Vec3::new(0.0, 0.0, 1.0)),
    );
    Vec3::new(
        libm::asinf(f.z.clamp(-1.0, 1.0)),
        libm::atan2f(-r.z, u.z),
        libm::atan2f(-f.x, f.y),
    )
}

/// The point of a thing's box nearest to `p`, all in the thing's axes.
fn nearest(min: Vec3, max: Vec3, p: Vec3) -> Vec3 {
    Vec3::new(
        p.x.clamp(min.x, max.x),
        p.y.clamp(min.y, max.y),
        p.z.clamp(min.z, max.z),
    )
}

/// A point of the box's surface, `DEEP` towards the middle (no further than half its least side).
fn inside(lo: Vec3, hi: Vec3, p: Vec3) -> Vec3 {
    let d = hi - lo;
    let deep = (d.x.min(d.y).min(d.z) * 0.5).clamp(0.0, DEEP);
    let to = (lo + hi) * 0.5 - p;
    let l = to.length();
    if l > 1.0e-3 {
        p + to * (deep.min(l) / l)
    } else {
        p
    }
}

/// Whether a hand can take something of this box.
fn fits(min: Vec3, max: Vec3) -> bool {
    let d = max - min;
    let mut s = [d.x, d.y, d.z];
    s.sort_unstable_by(|a, b| b.total_cmp(a));
    s.iter().all(|v| v.is_finite()) && s[0] <= LONG && s[1] <= WIDE && s[1] >= LEAST && s[2] >= 0.0
}

/// How a thing let go of flies.
fn flight(v: Vec3) -> Vec3 {
    let s = v.length();
    if !s.is_finite() || s < SWING {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    v * ((s * GAIN).min(MOST) / s)
}

#[derive(Clone, Copy, PartialEq)]
struct Thing {
    ptr: usize,
    slot: u32,
}

enum Hand {
    Empty,
    /// Pushed at this time, from this place.
    Pushed(Thing, u64, Vec3),
    /// In the hand: how it sits on the hand's bone.
    Held(Thing, Pose),
}

struct Store {
    hand: [Hand; 2],
    near: [Option<Thing>; 2],
    was: [bool; 2],
    /// Boxes of the models seen (their hash, the corners).
    boxes: Vec<(u64, Vec3, Vec3)>,
    /// What did not move when pushed: its model, where it is and when that was.
    fixed: Vec<(u64, Vec3, u64)>,
    n: u32,
}

static STORE: Cell<Store> = Cell::new(Store {
    hand: [const { Hand::Empty }; 2],
    near: [None; 2],
    was: [false; 2],
    boxes: Vec::new(),
    fixed: Vec::new(),
    n: 0,
});
static TAKEN: AtomicU32 = AtomicU32::new(0);
static THROWN: AtomicU32 = AtomicU32::new(0);
static MISSED: AtomicU32 = AtomicU32::new(0);
static FIXED: AtomicU32 = AtomicU32::new(0);
static PLAYER: AtomicUsize = AtomicUsize::new(0);

fn thing(e: &Entity<'_>) -> Thing {
    Thing {
        ptr: e.address(),
        slot: e.slot(),
    }
}

fn alive(t: Thing) -> bool {
    engine::Pool::Objects.slot_of(t.ptr) == Some(t.slot)
}

fn handle(ptr: usize) -> Handle {
    // SAFETY: a live entity.
    Handle(unsafe { engine::script_handle(ptr) })
}

/// The box of a model (its corners), read once.
fn box_of(s: &mut Store, model: u64) -> Option<(Vec3, Vec3)> {
    if let Some(b) = s.boxes.iter().find(|b| b.0 == model) {
        return Some((b.1, b.2));
    }
    #[repr(C, align(16))]
    struct Out([f32; 8]);
    let (mut lo, mut hi) = (Out([0.0; 8]), Out([0.0; 8]));
    // SAFETY: the command writes a vector in each.
    unsafe {
        run(
            DIMENSIONS,
            Args::new().u64(model).ptr(&mut lo).ptr(&mut hi),
            0,
        )
    };
    let v = |o: &Out| Vec3::new(o.0[0], o.0[1], o.0[2]);
    let (lo, hi) = (v(&lo), v(&hi));
    if !(lo.is_finite() && hi.is_finite()) {
        return None;
    }
    if s.boxes.len() >= 256 {
        s.boxes.clear();
    }
    s.boxes.push((model, lo, hi));
    Some((lo, hi))
}

/// A thing in the world: its turn and place.
fn pose_of(ptr: usize) -> Pose {
    // SAFETY: a live entity.
    unsafe { (quat_of(&engine::basis(ptr)), engine::position(ptr)) }
}

/// The hand's bone and its palm in the world.
fn in_world(ped: Pose, k: usize, h: &Drawn) -> (Pose, Vec3) {
    let palm = if k == 0 {
        cross(h.along, h.thumb)
    } else {
        cross(h.thumb, h.along)
    };
    let to = |v: Vec3| ped.1 + rotate(ped.0, v);
    (
        (qmul(ped.0, h.q), to(h.at)),
        to(h.at + h.along * 0.09 + palm * 0.03),
    )
}

/// Home thread, every few ms.
pub fn tick(g: &Game<'_>) -> Result<()> {
    if !on() && STATE.load(Ordering::Relaxed) == 0 {
        return Ok(());
    }
    if !known() {
        return Ok(());
    }
    STORE.with(|s| step(g, s)).unwrap_or(Ok(()))
}

fn step(g: &Game<'_>, s: &mut Store) -> Result<()> {
    let now = viper_rt::sys::now_us();
    s.n = s.n.wrapping_add(1);
    let me = g.player()?;
    let ped = me.entity().address();
    let same = PLAYER.swap(ped, Ordering::Relaxed) == ped;
    let fresh = |t: &AtomicU64| now.saturating_sub(t.load(Ordering::Acquire)) < FRESH_US;
    let free = on() && same && fresh(&DRAWN_US) && fresh(&GRIP_US);
    let drawn = DRAWN.with(|d| *d).unwrap_or([None; 2]);
    let body = pose_of(ped);
    let mut state = 0;
    for k in 0..2 {
        let grip = f32::from_bits(GRIP[k].load(Ordering::Acquire));
        let can = free && grip >= 0.0;
        let closed = can && grip >= if s.was[k] { OPEN } else { CLOSED };
        let mut pressed = closed && !s.was[k];
        s.was[k] = closed;
        let hand = drawn[k]
            .filter(|_| free)
            .map(|h| (h.bone, in_world(body, k, &h)));
        let next = match core::mem::replace(&mut s.hand[k], Hand::Empty) {
            Hand::Held(t, sits) if alive(t) => {
                if closed {
                    Hand::Held(t, sits)
                } else {
                    let v = if can {
                        SWUNG.with(|v| v[k]).unwrap_or(Vec3::new(0.0, 0.0, 0.0))
                    } else {
                        Vec3::new(0.0, 0.0, 0.0)
                    };
                    let_go(g, t, hand.map(|h| (h.1).0), sits, flight(v));
                    Hand::Empty
                }
            }
            Hand::Pushed(t, at, from) if alive(t) => {
                let here = pose_of(t.ptr).1;
                if (here - from).length() > MOVED {
                    match hand.filter(|_| closed) {
                        Some((bone, (h, palm))) => {
                            let sits = take(s, ped, t, bone, h, palm);
                            sits.map_or(Hand::Empty, |sits| Hand::Held(t, sits))
                        }
                        None => Hand::Empty,
                    }
                } else if now.saturating_sub(at) > PUSH_US {
                    if s.fixed.len() >= 64 {
                        s.fixed.remove(0);
                    }
                    // SAFETY: a live object.
                    s.fixed
                        .push((unsafe { engine::model_of(t.ptr) }, here, now));
                    if FIXED.fetch_add(1, Ordering::Relaxed) < 6 {
                        // SAFETY: a live object.
                        let v = unsafe { engine::velocity(t.ptr) };
                        viper::log!(
                            "vr grab: {:#018x} does not move ({:.4} m, {v:.2?})",
                            unsafe { engine::model_of(t.ptr) },
                            (here - from).length()
                        );
                    }
                    // The next one, then (a cup on a table that is fixed).
                    s.near[k] = None;
                    pressed = closed;
                    Hand::Empty
                } else {
                    push(t);
                    Hand::Pushed(t, at, from)
                }
            }
            _ => Hand::Empty,
        };
        s.hand[k] = next;
        if matches!(s.hand[k], Hand::Empty) {
            // What is in reach, looked for ten times a second, a hand at a time.
            if (s.n as usize + 10 * k) % 20 == 0 || (pressed && s.near[k].is_none()) {
                s.near[k] = match hand.filter(|_| can && !closed || pressed) {
                    Some((_, (_, palm))) => reach(g, s, k, palm, pressed)?,
                    None => None,
                };
            }
            if let (true, Some(t)) = (pressed, s.near[k].filter(|t| alive(*t))) {
                let from = pose_of(t.ptr).1;
                if push(t) {
                    s.hand[k] = Hand::Pushed(t, now, from);
                }
            }
        }
        state |= u32::from(can && s.near[k].is_some()) << k;
        state |= u32::from(!matches!(s.hand[k], Hand::Empty)) << (k + 2);
    }
    STATE.store(state, Ordering::Release);
    Ok(())
}

/// Found fixed not long ago, and still in that place.
fn is_fixed(fixed: &[(u64, Vec3, u64)], model: u64, at: Vec3, now: u64) -> bool {
    fixed
        .iter()
        .any(|f| f.0 == model && (f.1 - at).length() < 0.01 && now.saturating_sub(f.2) < FIXED_US)
}

/// A thing at rest sleeps, and asleep it doesn't take the velocity: woken first.
fn push(t: Thing) -> bool {
    // SAFETY: a live object.
    unsafe {
        run(WAKE, Args::new().handle(handle(t.ptr)), 0);
        engine::set_velocity(t.ptr, Vec3::new(0.0, 0.0, PUSH))
    }
}

/// The nearest thing the palm can take.
fn reach(
    g: &Game<'_>,
    s: &mut Store,
    k: usize,
    palm: Vec3,
    pressed: bool,
) -> Result<Option<Thing>> {
    let now = viper_rt::sys::now_us();
    let had = s.near[k];
    let other = match &s.hand[1 - k] {
        Hand::Held(t, _) | Hand::Pushed(t, ..) => Some(*t),
        Hand::Empty => None,
    };
    let mut best: Option<(f32, Thing)> = None;
    let mut missed: Option<(f32, u64)> = None;
    for e in g.entities_near(EntityKind::Object, palm, 1.5)? {
        let t = thing(&e);
        if Some(t) == other || e.velocity().is_err() {
            continue;
        }
        // SAFETY: a live object.
        let (model, pickup) = unsafe { (engine::model_of(t.ptr), engine::is_pickup(t.ptr)) };
        let Some((lo, hi)) = box_of(s, model).filter(|b| !pickup && fits(b.0, b.1)) else {
            continue;
        };
        let (q, at) = pose_of(t.ptr);
        if is_fixed(&s.fixed, model, at, now) {
            continue;
        }
        let p = rotate(conj(q), palm - at);
        let d = (p - nearest(lo, hi, p)).length();
        if d > if had == Some(t) { REACH_ON } else { REACH } {
            if missed.is_none_or(|m| d < m.0) {
                missed = Some((d, model));
            }
            continue;
        }
        if best.is_some_and(|b| b.0 <= d) {
            continue;
        }
        // (Hats, phones, what a passer-by carries.)
        // SAFETY: each takes the entity and gives a bool.
        if [ATTACHED, FROZEN]
            .iter()
            .any(|c| unsafe { run(*c, Args::new().handle(handle(t.ptr)), 1) }.bool())
        {
            continue;
        }
        best = Some((d, t));
    }
    if let (None, Some((d, model)), true) = (best, missed, pressed) {
        if MISSED.fetch_add(1, Ordering::Relaxed) < 6 {
            viper::log!(
                "vr grab: closed on nothing; the nearest, {model:#018x}, {d:.2} m from the palm"
            );
        }
    }
    Ok(best.map(|b| b.1))
}

/// Hangs the thing from the hand's bone as it lies now, its surface at the palm. How it sits.
fn take(s: &mut Store, ped: usize, t: Thing, bone: u16, h: Pose, palm: Vec3) -> Option<Pose> {
    let (q, at) = pose_of(t.ptr);
    // SAFETY: a live object.
    let (lo, hi) = box_of(s, unsafe { engine::model_of(t.ptr) })?;
    let p = rotate(conj(q), palm - at);
    // A little inside: the fingers go round it.
    let touch = at + rotate(q, inside(lo, hi, nearest(lo, hi, p)));
    let at = at + (palm - touch);
    let sits = (qmul(conj(h.0), q), rotate(conj(h.0), at - h.1));
    if !(sits.1.is_finite() && sits.1.length() < 2.0 && sits.0.iter().all(|v| v.is_finite())) {
        return None;
    }
    let hang = |sits: Pose| {
        let mut a = Args::new();
        a.handle(handle(t.ptr))
            .handle(handle(ped))
            .i32(i32::from(bone))
            .vec3(sits.1)
            .vec3(angles(sits.0));
        a.bool(false).bool(false).bool(false).bool(false).i32(2);
        // SAFETY: the command's own arguments, both entities live.
        unsafe { run(ATTACH, &a, 0) };
        pose_of(t.ptr).0
    };
    let first = TAKEN.fetch_add(1, Ordering::Relaxed) < 3;
    let bare = first.then(|| hang(([0.0, 0.0, 0.0, 1.0], sits.1)));
    let turned = hang(sits);
    if let Some(bare) = bare {
        // The turn the game gave it against the one asked for (0 when the angles mean the same).
        let got = qmul(conj(bare), turned);
        let d = got
            .iter()
            .zip(sits.0)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs()
            .min(1.0);
        viper::log!(
            "vr grab: took {:#018x} ({:.2} x {:.2} x {:.2} m) at bone {bone}, {:.2} m from it, its turn {:.1} deg off",
            // SAFETY: a live object.
            unsafe { engine::model_of(t.ptr) },
            (hi - lo).x,
            (hi - lo).y,
            (hi - lo).z,
            sits.1.length(),
            2.0 * libm::acosf(d).to_degrees()
        );
    }
    Some(sits)
}

/// Lets go of the thing where it is seen, with this velocity.
fn let_go(g: &Game<'_>, t: Thing, hand: Option<Pose>, sits: Pose, v: Vec3) {
    let e = handle(t.ptr);
    // SAFETY: each command with its own arguments and a live object.
    unsafe { run(DETACH, Args::new().handle(e).bool(true).bool(true), 0) };
    let here = g.player().and_then(|p| p.position()).ok();
    let to = hand.map(|h| (qmul(h.0, sits.0), h.1 + rotate(h.0, sits.1)));
    if let (Some((q, at)), Some(here)) = (to, here) {
        if at.is_finite() && (at - here).length() < 3.0 {
            unsafe {
                run(
                    PLACE,
                    Args::new()
                        .handle(e)
                        .vec3(at)
                        .bool(false)
                        .bool(false)
                        .bool(false)
                        .f32(0.0),
                    0,
                );
                run(
                    TURN,
                    Args::new().handle(e).vec3(angles(q)).i32(2).bool(true),
                    0,
                );
            }
        }
    }
    let given = unsafe { engine::set_velocity(t.ptr, v) };
    let s = v.length();
    if s > 0.0 {
        THROWN.fetch_add(1, Ordering::Relaxed);
    }
    if TAKEN.load(Ordering::Relaxed) <= 12 {
        viper::log!(
            "vr grab: let go at {s:.1} m/s ({:.1?}, {given})",
            [v.x, v.y, v.z]
        );
    }
}

/// The mod goes: nothing stays on the hands.
pub fn unload() {
    ON.store(false, Ordering::Relaxed);
    STORE.with(|s| {
        for h in &mut s.hand {
            if let Hand::Held(t, _) = core::mem::replace(h, Hand::Empty) {
                if alive(t) {
                    // SAFETY: as in `let_go`.
                    unsafe {
                        run(
                            DETACH,
                            Args::new().handle(handle(t.ptr)).bool(true).bool(true),
                            0,
                        )
                    };
                }
            }
        }
    });
    STATE.store(0, Ordering::Relaxed);
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | things in the hands (hand_grab {}): {} taken, {} thrown, {} fixed to the world",
        if on() { "on" } else { "off" },
        TAKEN.load(Ordering::Relaxed),
        THROWN.load(Ordering::Relaxed),
        FIXED.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rz * Rx * Ry, as the game's order 2.
    fn turned(a: Vec3) -> Q {
        let about = |v: Vec3, t: f32| {
            let (s, c) = (libm::sinf(t / 2.0), libm::cosf(t / 2.0));
            [v.x * s, v.y * s, v.z * s, c]
        };
        let (x, y, z) = (
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        qmul(about(z, a.z), qmul(about(x, a.x), about(y, a.y)))
    }

    #[test]
    fn the_angles_give_the_turn_back() {
        for a in [
            Vec3::new(0.3, -0.8, 2.4),
            Vec3::new(-1.2, 2.9, -3.0),
            Vec3::new(0.0, 0.0, 1.57),
        ] {
            let q = turned(a);
            let b = turned(angles(q));
            let d: f32 = q.iter().zip(b).map(|(a, b)| a * b).sum();
            assert!(d.abs() > 0.99999, "{a:?}");
        }
    }

    #[test]
    fn a_cup_fits_and_a_car_door_or_a_lamp_post_does_not() {
        let b = |x: f32, y: f32, z: f32| {
            fits(
                Vec3::new(-x / 2.0, -y / 2.0, 0.0),
                Vec3::new(x / 2.0, y / 2.0, z),
            )
        };
        assert!(b(0.13, 0.13, 0.12) && b(0.4, 0.3, 0.3) && b(0.05, 0.05, 1.1));
        assert!(!b(1.0, 0.1, 2.1) && !b(0.2, 0.2, 6.0) && !b(1.2, 1.2, 0.5) && !b(0.0, 0.0, 0.0));
    }

    #[test]
    fn a_cup_sits_in_the_fist_and_a_plate_is_not_pulled_through() {
        let (lo, hi) = (
            Vec3::new(-0.065, -0.065, 0.0),
            Vec3::new(0.065, 0.065, 0.12),
        );
        let p = inside(lo, hi, Vec3::new(0.0, -0.065, 0.06));
        assert!((p.y + 0.01).abs() < 1.0e-3);
        let p = inside(
            Vec3::new(-0.1, -0.1, 0.0),
            Vec3::new(0.1, 0.1, 0.02),
            Vec3::new(0.0, 0.0, 0.02),
        );
        assert!((p.z - 0.01).abs() < 1.0e-3);
    }

    #[test]
    fn fixed_is_a_place_and_does_not_last() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let f = [(7, at, 1000)];
        assert!(is_fixed(&f, 7, at, 2000));
        assert!(!is_fixed(&f, 8, at, 2000));
        assert!(!is_fixed(&f, 7, at + Vec3::new(0.1, 0.0, 0.0), 2000));
        assert!(!is_fixed(&f, 7, at, 2000 + FIXED_US));
    }

    #[test]
    fn a_swing_throws_and_a_still_hand_drops() {
        assert_eq!(flight(Vec3::new(0.3, 0.0, 0.0)).length(), 0.0);
        let v = flight(Vec3::new(0.0, 4.0, 1.0));
        assert!(v.y > 6.0 && v.z > 1.5);
        assert!(flight(Vec3::new(0.0, 15.0, 0.0)).length() <= MOST);
        assert_eq!(flight(Vec3::new(f32::NAN, 0.0, 0.0)).length(), 0.0);
    }
}
