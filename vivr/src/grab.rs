//! Loose things picked up with the hands and thrown (`hand_grab`): an empty hand by a small prop
//! (the controller buzzes) closes on it with the grip; let go in a swing, it flies the way the
//! hand went, else it drops. The game has nothing like it.
//!
//! The thing hangs from the hand's bone with the game's own attachment, so it goes wherever this
//! mod draws the hand. For the game the hand hangs in its animation, so when let go of the thing
//! is first put where it is seen. What is fixed to the world is found by a small push: a thing
//! that does not move is let be.
//!
//! The goods on a shop's shelves are real things the game keeps frozen (`shelf_goods`, being
//! tested): a hand that closes on a small one frees it, and what stands on it comes down with it.
//! What then does not move is frozen again. That, the command, how small they are and what stands
//! on what: from ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/grab.rs`, rewritten for this mod.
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
use crate::magazine::get;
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
static GOODS: AtomicBool = AtomicBool::new(false);

pub fn set_goods(on: bool) {
    GOODS.store(on, Ordering::Relaxed);
}
pub fn goods_on() -> bool {
    GOODS.load(Ordering::Relaxed)
}
/// The hands are needed: for loose things, for what food.rs puts in them, for doors, for people or
/// for blows.
pub fn live() -> bool {
    on() || crate::food::on() || crate::door::on() || crate::strike::on() || crate::limp::on()
}

/// The game's script commands used here: their hash and their handler (1.0.2.1).
const ATTACH: (u64, usize) = (0x54F8_6920_9464_42C7, 0x03C0_5B90);
const DETACH: (u64, usize) = (0x4071_352C_9B32_1629, 0x03C0_71E0);
const ATTACHED: (u64, usize) = (0x40A6_3F48_1195_29C5, 0x03C0_DC90);
const DIMENSIONS: (u64, usize) = (0x2FAB_5818_2347_222A, 0x03E8_67B0);
const PLACE: (u64, usize) = (0x53E2_5C7A_DC65_CCAE, 0x03C1_36D0);
const TURN: (u64, usize) = (0x0121_BBE1_6337_CEB2, 0x03C1_4D00);
const WAKE: (u64, usize) = (0x0F1D_F8CF_8EFC_EE52, 0x044F_BB70);
pub const FROZEN: (u64, usize) = (0xA848_BFF0_F7C2_B682, 0x03C0_DE10);
/// Freezes a thing where it is, or frees it (entity, bool). Only for the goods: apart from [`USED`].
const FREEZE: (u64, usize) = (0x294E_68AB_8261_0485, 0x03C0_8A00);
/// A door's number from its entity, and how far it stands open (number, -1 to 1, bool, int): door.rs.
pub const DOOR_ID: (u64, usize) = (0x00D3_1BCE_4663_9701, 0x03CD_1AA0);
pub const DOOR_SET: (u64, usize) = (0x63A4_C87D_28A7_8ABD, 0x03CD_6F80);
pub const DOOR_STATE: (u64, usize) = (0xC450_2554_656C_40E2, 0x03CD_19D0);
const USED: [(u64, usize); 11] = [
    ATTACH, DETACH, ATTACHED, DIMENSIONS, PLACE, TURN, WAKE, FROZEN, DOOR_ID, DOOR_SET, DOOR_STATE,
];
/// They are all where they were: 0 not looked at, 1 yes, 2 no.
static KNOWN: AtomicU32 = AtomicU32::new(0);
static KNOWN_FREEZE: AtomicU32 = AtomicU32::new(0);

/// Each names itself with its hash (`mov rcx, hash`) near its start.
pub fn there(all: &[(u64, usize)], known: &AtomicU32, without: &str) -> bool {
    match known.load(Ordering::Relaxed) {
        0 => {}
        k => return k == 1,
    }
    let base = viper_rt::link::game_base();
    let ok = all.iter().all(|&(hash, rva)| {
        let at = base + rva;
        // SAFETY: only read, where the memory can be.
        readable(at, 0x400)
            && unsafe { core::slice::from_raw_parts(at as *const u8, 0x400) }
                .windows(8)
                .any(|w| w == hash.to_le_bytes())
    });
    known.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    if !ok {
        viper::log!("vr grab: the game's commands are not where they were: {without}");
    }
    ok
}

fn known() -> bool {
    there(&USED, &KNOWN, "nothing can be picked up")
}
fn can_free() -> bool {
    goods_on() && there(&[FREEZE], &KNOWN_FREEZE, "goods stay on their shelves")
}

/// # Safety
/// [`known`], on the home thread, with what the command takes.
pub unsafe fn run(c: (u64, usize), a: &Args, results: u32) -> Results {
    raw::invoke(viper_rt::link::game_base() + c.1, a, results)
}

/// A grip closes at the first, opens under the second.
const CLOSED: f32 = 0.6;
const OPEN: f32 = 0.35;
/// How far the palm may be from the thing (m), and with it already in reach.
const REACH: f32 = 0.17;
const REACH_ON: f32 = 0.21;
/// A thing just let go of gets no ring for this long.
const QUIET_US: u64 = 800_000;
/// The longest side and the second one of what a hand takes, and the least (m).
const LONG: f32 = 1.3;
const WIDE: f32 = 0.75;
const LEAST: f32 = 0.015;
/// The longest side and the second one of what the game keeps frozen: goods, not furniture.
const GOODS_LONG: f32 = 0.95;
const GOODS_WIDE: f32 = 0.60;
/// What stands this near on top of something comes loose with it, this often on top of each other,
/// looked for this far around (m), and at most so many.
const ON_TOP: f32 = 0.05;
const STACK: usize = 4;
const TOPPLES: f32 = 2.0;
const MANY: usize = 48;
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
/// For how long what was just put in a hand waits for its grip (us).
const GRACE_US: u64 = 200_000;
/// How much faster than the hand a thing flies, and the most (m/s); slower swings only drop it.
const GAIN: f32 = 1.6;
const MOST: f32 = 22.0;
const SWING: f32 = 0.8;

/// VRG1 flags: the host keeps that hand's grip from the game and buzzes as the thing comes in
/// reach (as in a holster).
use crate::holster::{GAME_HOLSTER_L, GAME_HOLSTER_R};

pub struct Cell<T> {
    busy: AtomicBool,
    v: UnsafeCell<T>,
}
// SAFETY: access only through `with`, one caller at a time.
unsafe impl<T: Send> Sync for Cell<T> {}
impl<T> Cell<T> {
    pub const fn new(v: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            v: UnsafeCell::new(v),
        }
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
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
    if live() && DRAWN.with(|d| *d = h).is_some() {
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

/// Something in reach of that empty hand.
pub fn near(k: usize) -> bool {
    STATE.load(Ordering::Relaxed) & (1 << k) != 0
}

/// The VRG1 flags now.
pub fn flags() -> u32 {
    let s = STATE.load(Ordering::Relaxed);
    (if s & 0b0101 != 0 { GAME_HOLSTER_L } else { 0 })
        | (if s & 0b1010 != 0 { GAME_HOLSTER_R } else { 0 })
}

pub fn conj(q: Q) -> Q {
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
pub fn nearest(min: Vec3, max: Vec3, p: Vec3) -> Vec3 {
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

/// The same for what is frozen.
fn is_goods(min: Vec3, max: Vec3) -> bool {
    let d = max - min;
    let mut s = [d.x, d.y, d.z];
    s.sort_unstable_by(|a, b| b.total_cmp(a));
    fits(min, max) && s[0] <= GOODS_LONG && s[1] <= GOODS_WIDE
}

/// The room a thing takes: the corners of the box around its box, along the world's axes.
type Room = (Vec3, Vec3);

fn room((q, at): Pose, lo: Vec3, hi: Vec3) -> Room {
    let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
    let [x, y, z] = [
        Vec3::new(half.x, 0.0, 0.0),
        Vec3::new(0.0, half.y, 0.0),
        Vec3::new(0.0, 0.0, half.z),
    ]
    .map(|v| rotate(q, v));
    let h = Vec3::new(
        x.x.abs() + y.x.abs() + z.x.abs(),
        x.y.abs() + y.y.abs() + z.y.abs(),
        x.z.abs() + y.z.abs() + z.z.abs(),
    );
    let c = at + rotate(q, middle);
    (c - h, c + h)
}

/// Which of these stand on that one, or on one that does.
fn stands_on(all: &[Room], from: Room) -> Vec<usize> {
    let on = |a: &Room, b: &Room| {
        (a.0.z - b.1.z).abs() < ON_TOP
            && a.0.x < b.1.x - 0.01
            && a.1.x > b.0.x + 0.01
            && a.0.y < b.1.y - 0.01
            && a.1.y > b.0.y + 0.01
    };
    let mut out: Vec<usize> = Vec::new();
    let mut seen = 0;
    for _ in 0..STACK {
        let under: Vec<Room> = if out.is_empty() {
            [from].into_iter().collect()
        } else {
            out[seen..].iter().map(|&i| all[i]).collect()
        };
        seen = out.len();
        for (i, a) in all.iter().enumerate() {
            if !out.contains(&i) && under.iter().any(|u| on(a, u)) {
                out.push(i);
            }
        }
        if out.len() == seen {
            break;
        }
    }
    out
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
pub struct Thing {
    pub ptr: usize,
    slot: u32,
}

enum Hand {
    Empty,
    /// Pushed at this time, from this place. The room it took, if it was frozen.
    Pushed(Thing, u64, Vec3, Option<Room>),
    /// In the hand: how it sits on the hand's bone.
    Held(Thing, Pose),
}

pub struct Store {
    hand: [Hand; 2],
    near: [Option<Thing>; 2],
    /// When each hand last had something.
    had_us: [u64; 2],
    was: [bool; 2],
    /// Boxes of the models seen (their hash, the corners).
    boxes: Vec<(u64, Vec3, Vec3)>,
    /// What did not move when pushed: its model, where it is and when that was.
    fixed: Vec<(u64, Vec3, u64)>,
    /// Put there by [`put`], at this time: let go of, it is gone.
    mine: [Option<u64>; 2],
    pub n: u32,
    /// Doors (door.rs).
    pub door: [crate::door::Door; 2],
    /// People (limp.rs).
    limp: crate::limp::Hands,
}

static STORE: Cell<Store> = Cell::new(Store {
    hand: [const { Hand::Empty }; 2],
    near: [None; 2],
    had_us: [0; 2],
    was: [false; 2],
    boxes: Vec::new(),
    fixed: Vec::new(),
    mine: [None; 2],
    n: 0,
    door: [crate::door::Door::NEW; 2],
    limp: crate::limp::Hands::NEW,
});
static TAKEN: AtomicU32 = AtomicU32::new(0);
static THROWN: AtomicU32 = AtomicU32::new(0);
static MISSED: AtomicU32 = AtomicU32::new(0);
static FIXED: AtomicU32 = AtomicU32::new(0);
static FREED: AtomicU32 = AtomicU32::new(0);
static BUILT: AtomicU32 = AtomicU32::new(0);
static PLAYER: AtomicUsize = AtomicUsize::new(0);

pub fn thing(e: &Entity<'_>) -> Thing {
    Thing {
        ptr: e.address(),
        slot: e.slot(),
    }
}

pub fn alive(t: Thing) -> bool {
    engine::Pool::Objects.slot_of(t.ptr) == Some(t.slot)
}

pub fn handle(ptr: usize) -> Handle {
    // SAFETY: a live entity.
    Handle(unsafe { engine::script_handle(ptr) })
}

/// The box of a model (its corners), read once.
pub fn box_of(s: &mut Store, model: u64) -> Option<(Vec3, Vec3)> {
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

/// Home thread: the box of a live object's model, if it stands on its own (what hangs from a ped,
/// as the gun in its hands, does not).
pub fn standing_box(e: &Entity<'_>) -> Option<(Vec3, Vec3)> {
    if !known() || e.kind() != EntityKind::Object {
        return None;
    }
    let t = thing(e);
    if !alive(t) {
        return None;
    }
    // SAFETY: a live object; the command takes it and gives a bool.
    let (model, hangs) = unsafe {
        (
            engine::model_of(t.ptr),
            run(ATTACHED, Args::new().handle(handle(t.ptr)), 1).bool(),
        )
    };
    if hangs {
        return None;
    }
    STORE.with(|s| box_of(s, model)).flatten()
}

/// A thing in the world: its turn and place.
pub fn pose_of(ptr: usize) -> Pose {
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

/// Home thread: when the hands were last drawn, and where each palm was then, in the world (with the
/// ped as it stands now) and in the ped's axes (strike.rs).
pub fn palms(ped: usize) -> (u64, [Option<(Vec3, Vec3)>; 2]) {
    // (The time first: hands written in between are newer than it says, and looked at again.)
    let drawn_us = DRAWN_US.load(Ordering::Acquire);
    let drawn = DRAWN.with(|d| *d).unwrap_or([None; 2]);
    let body = pose_of(ped);
    let still: Pose = ([0.0, 0.0, 0.0, 1.0], Vec3::new(0.0, 0.0, 0.0));
    (
        drawn_us,
        [0, 1].map(|k| {
            let h = drawn[k]?;
            let (world, own) = (in_world(body, k, &h).1, in_world(still, k, &h).1);
            (world.is_finite() && own.is_finite()).then_some((world, own))
        }),
    )
}

/// Home thread, every few ms.
pub fn tick(g: &Game<'_>) -> Result<()> {
    if !live() && STATE.load(Ordering::Relaxed) == 0 {
        return Ok(());
    }
    if !known() {
        return Ok(());
    }
    if !crate::settled::yes() {
        // A menu, or a game being loaded: nothing is touched, and what a hand has stays in it.
        STATE.store(0, Ordering::Release);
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
    let free = live() && same && fresh(&DRAWN_US) && fresh(&GRIP_US);
    let drawn = DRAWN.with(|d| *d).unwrap_or([None; 2]);
    let body = pose_of(ped);
    let mut state = 0;
    for k in 0..2 {
        let grip = f32::from_bits(GRIP[k].load(Ordering::Acquire));
        let can = free && grip >= 0.0;
        let closed = can && grip >= if s.was[k] { OPEN } else { CLOSED };
        let mut pressed = closed && !s.was[k];
        // A hand that was busy with something else (a gun, a holster, the wheel) and comes free with
        // its grip still closed takes nothing until it closes anew.
        s.was[k] = closed || (fresh(&GRIP_US) && grip < 0.0);
        let hand = drawn[k]
            .filter(|_| free)
            .map(|h| (h.bone, in_world(body, k, &h)));
        let next = match core::mem::replace(&mut s.hand[k], Hand::Empty) {
            Hand::Held(t, sits) if alive(t) => {
                if closed || s.mine[k].is_some_and(|at| now.saturating_sub(at) < GRACE_US) {
                    Hand::Held(t, sits)
                } else if s.mine[k].is_some() {
                    delete(t);
                    Hand::Empty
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
            Hand::Pushed(t, at, from, was_frozen) if alive(t) => {
                let here = pose_of(t.ptr).1;
                if (here - from).length() > MOVED {
                    // What stood on it does not stay in the air, whether the hand has it or not.
                    if let Some(room) = was_frozen {
                        let _ = topple(g, s, t, room);
                    }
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
                    if was_frozen.is_some() {
                        freeze(t, true);
                    }
                    // The next one, then (a cup on a table that is fixed).
                    s.near[k] = None;
                    pressed = closed;
                    Hand::Empty
                } else {
                    push(t, PUSH);
                    Hand::Pushed(t, at, from, was_frozen)
                }
            }
            _ => Hand::Empty,
        };
        s.hand[k] = next;
        if !matches!(s.hand[k], Hand::Held(..)) {
            s.mine[k] = None;
        }
        // (Somebody in it: limp.rs.)
        let has_one = s.limp.holds(k);
        if has_one {
            s.near[k] = None;
        }
        if on() && matches!(s.hand[k], Hand::Empty) && !has_one {
            // What is in reach, looked for about ten times a second (the timer runs once a frame), a hand at a time.
            if (s.n as usize + 2 * k) % 4 == 0 || (pressed && s.near[k].is_none()) {
                s.near[k] = match hand.filter(|_| can && !closed || pressed) {
                    Some((_, (_, palm))) => reach(g, s, k, palm, pressed)?,
                    None => None,
                };
            }
            if let (true, Some(t)) = (pressed, s.near[k].filter(|t| alive(*t))) {
                let pose = pose_of(t.ptr);
                // SAFETY: a live object.
                let model = unsafe { engine::model_of(t.ptr) };
                let was_frozen = box_of(s, model)
                    .filter(|_| can_free() && is_frozen(t))
                    .map(|(lo, hi)| room(pose, lo, hi));
                if was_frozen.is_some() {
                    freeze(t, false);
                    if FREED.fetch_add(1, Ordering::Relaxed) < 20 {
                        viper::log!("vr grab: {model:#018x} was frozen: freed");
                    }
                }
                if push(t, PUSH) {
                    s.hand[k] = Hand::Pushed(t, now, pose.1, was_frozen);
                } else if was_frozen.is_some() {
                    freeze(t, true);
                }
            }
        }
        // Its ring of light (guide.rs); the door's comes from there.
        if !matches!(s.hand[k], Hand::Empty) {
            s.had_us[k] = now;
        }
        let quiet = now.saturating_sub(s.had_us[k]) > QUIET_US;
        let spot = s.near[k]
            .filter(|t| quiet && can && !closed && matches!(s.hand[k], Hand::Empty) && alive(*t))
            .map(|t| {
                let (q, at) = pose_of(t.ptr);
                // SAFETY: a live object.
                let model = unsafe { engine::model_of(t.ptr) };
                box_of(s, model).map_or(at, |(lo, hi)| at + rotate(q, (lo + hi) * 0.5))
            });
        crate::guide::set_near(k, spot, now);
        // A door, if there is nothing loose to take.
        let empty = matches!(s.hand[k], Hand::Empty) && s.near[k].is_none();
        let palm = hand.filter(|_| can && empty).map(|h| (h.1).1);
        let at_door = palm.filter(|_| !has_one);
        let door = crate::door::step(g, s, k, now, at_door, closed, pressed)?;
        // And somebody who lies there, if there is neither. With a gun in the right hand the left one
        // is for its magazines: it takes nobody then.
        let gun = k == 0 && f32::from_bits(GRIP[1].load(Ordering::Acquire)) < 0.0;
        let does = crate::limp::Does {
            can,
            closed,
            pressed,
            palm: if has_one {
                hand.map(|h| (h.1).1)
            } else {
                palm.filter(|_| !(door.0 || door.1 || gun))
            },
            flung: flight(SWUNG.with(|v| v[k]).unwrap_or(Vec3::new(0.0, 0.0, 0.0))),
        };
        let limp = s.limp.step(g, k, now, ped, does)?;
        state |= u32::from(limp.0) << k | u32::from(limp.1) << (k + 2);
        state |= u32::from(door.0) << k | u32::from(door.1) << (k + 2);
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
fn push(t: Thing, up: f32) -> bool {
    // SAFETY: a live object.
    unsafe {
        run(WAKE, Args::new().handle(handle(t.ptr)), 0);
        engine::set_velocity(t.ptr, Vec3::new(0.0, 0.0, up))
    }
}

/// Whether one of the game's scripts has it: a mission's thing, not a shop's (the goods in the
/// Mini-Mart are no script's own: seen in the game, 1 Jan 2027).
fn is_scripts(t: Thing) -> bool {
    let of = viper_rt::link::game_addr(viper_rt::layout::game::ENTITY_SCRIPT_OWNER.rva);
    // SAFETY: a live entity; the function gives the script that owns it, or 0.
    unsafe { core::mem::transmute::<usize, extern "C" fn(usize) -> usize>(of)(t.ptr) != 0 }
}

/// How firmly a thing is fixed where it is, as the game knows of its body: 0 for what lies or stands
/// by itself (build 1.0.2.1). From ARVRgold's larp-vr (as above, 93f728d), measured there in a store
/// and a house: of 126 models that fall when they are lifted one says more than 0, and 49 of 66 that
/// hang in the air do. `None`: it has no body, or that cannot be read.
fn held_by(t: Thing) -> Option<f32> {
    // SAFETY: `get` checks that each address can be read.
    held_from(t.ptr, |at| unsafe { get::<u32>(at) })
}
fn held_from(entity: usize, word: impl Fn(usize) -> Option<u32>) -> Option<f32> {
    const BODY: usize = 0x38;
    const DEFINITION: usize = 0x1A8;
    const HELD_BY: usize = 0xBC;
    let pointer = |at: usize| {
        let p = (word(at + 4)? as usize) << 32 | word(at)? as usize;
        (p >= 0x1_0000).then_some(p)
    };
    let definition = pointer(pointer(entity + BODY)? + DEFINITION)?;
    Some(f32::from_bits(word(definition + HELD_BY)?)).filter(|by| by.is_finite())
}

/// Whether the game keeps it where it is.
fn is_frozen(t: Thing) -> bool {
    // SAFETY: a live object; the command gives a bool.
    unsafe { run(FROZEN, Args::new().handle(handle(t.ptr)), 1) }.bool()
}

/// (Only where [`can_free`] said the command is there.)
fn freeze(t: Thing, on: bool) {
    // SAFETY: a live object and a bool.
    unsafe { run(FREEZE, Args::new().handle(handle(t.ptr)).bool(on), 0) };
}

/// Lets loose the goods that stood on one that was taken, and what stands on those.
fn topple(g: &Game<'_>, s: &mut Store, t: Thing, from: Room) -> Result<()> {
    let mut near: Vec<(Thing, Room)> = Vec::new();
    for e in g.entities_near(EntityKind::Object, (from.0 + from.1) * 0.5, TOPPLES)? {
        let o = thing(&e);
        if o == t || near.len() >= MANY || !alive(o) {
            continue;
        }
        // SAFETY: a live object.
        let model = unsafe { engine::model_of(o.ptr) };
        if let Some((lo, hi)) = box_of(s, model).filter(|b| is_goods(b.0, b.1)) {
            near.push((o, room(pose_of(o.ptr), lo, hi)));
        }
    }
    let rooms: Vec<Room> = near.iter().map(|n| n.1).collect();
    let mut gone = 0;
    for i in stands_on(&rooms, from) {
        let o = near[i].0;
        // SAFETY: a live object; the command gives a bool.
        let hangs = unsafe { run(ATTACHED, Args::new().handle(handle(o.ptr)), 1) }.bool();
        if !hangs && is_frozen(o) && !is_scripts(o) {
            freeze(o, false);
            push(o, 0.0);
            gone += 1;
        }
    }
    if gone > 0 && FREED.load(Ordering::Relaxed) < 20 {
        viper::log!("vr grab: {gone} on top of it came loose");
    }
    Ok(())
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
        // SAFETY: takes the entity and gives a bool.
        if unsafe { run(ATTACHED, Args::new().handle(handle(t.ptr)), 1) }.bool()
            || is_frozen(t) && !(can_free() && is_goods(lo, hi) && !is_scripts(t))
        {
            continue;
        }
        // (A till, a card terminal, the filled-in back of a shelf.)
        if let Some(by) = held_by(t).filter(|by| *by != 0.0) {
            if pressed && BUILT.fetch_add(1, Ordering::Relaxed) < 12 {
                viper::log!("vr grab: {model:#018x} is part of the building ({by:.1}): let be");
            }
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
    let taken = TAKEN.fetch_add(1, Ordering::Relaxed);
    let first = taken < 40;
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

/// A thing this module made goes.
fn delete(t: Thing) {
    if alive(t) {
        // SAFETY: a live object, made by `put`.
        unsafe {
            run(
                DETACH,
                Args::new().handle(handle(t.ptr)).bool(true).bool(true),
                0,
            );
            engine::delete_object(t.ptr);
        }
    }
}

/// Home thread: a new thing of this model (loaded) in an empty hand. Whether it is there.
pub fn put(g: &Game<'_>, k: usize, model: u64) -> bool {
    if !known() {
        return false;
    }
    STORE
        .with(|s| {
            if !matches!(s.hand[k], Hand::Empty) {
                return false;
            }
            let Ok(ped) = g.player().map(|p| p.entity().address()) else {
                return false;
            };
            let now = viper_rt::sys::now_us();
            if now.saturating_sub(DRAWN_US.load(Ordering::Acquire)) > FRESH_US {
                return false;
            }
            let Some(h) = DRAWN.with(|d| d[k]).flatten() else {
                return false;
            };
            let (bone, palm) = in_world(pose_of(ped), k, &h);
            if !palm.is_finite() {
                return false;
            }
            // The middle of it at the palm (`take` moves it so that the fist goes round it).
            let half = box_of(s, model).map_or(0.0, |b| (b.0.z + b.1.z) * 0.5);
            let ptr = engine::create_object(model, palm - Vec3::new(0.0, 0.0, half), 0.0);
            let Some(slot) = engine::Pool::Objects.slot_of(ptr).filter(|_| ptr != 0) else {
                return false;
            };
            let t = Thing { ptr, slot };
            match take(s, ped, t, h.bone, bone, palm) {
                Some(sits) => {
                    s.hand[k] = Hand::Held(t, sits);
                    s.near[k] = None;
                    s.mine[k] = Some(now);
                    STATE.fetch_or(4 << k, Ordering::AcqRel);
                    true
                }
                None => {
                    delete(t);
                    false
                }
            }
        })
        .unwrap_or(false)
}

/// Home thread: what [`put`] put in that hand goes.
pub fn vanish(k: usize) {
    STORE.with(|s| {
        if s.mine[k].take().is_some() {
            if let Hand::Held(t, _) = core::mem::replace(&mut s.hand[k], Hand::Empty) {
                delete(t);
            }
            STATE.fetch_and(!(4 << k), Ordering::AcqRel);
        }
    });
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

/// The mod goes, or VR is switched off: nothing stays on the hands. (Whether things are picked up
/// at all is the player's choice and stays: until 0.9.186 it was turned off here, and after VR off
/// and on nothing could be picked up.)
pub fn unload() {
    STORE.with(|s| {
        s.limp.drop_all();
        for (h, mine) in s.hand.iter_mut().zip(&mut s.mine) {
            if let Hand::Pushed(t, _, _, Some(_)) = h {
                if alive(*t) {
                    freeze(*t, true);
                }
            }
            if let Hand::Held(t, _) = core::mem::replace(h, Hand::Empty) {
                if mine.take().is_some() {
                    delete(t);
                } else if alive(t) {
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
        " | things in the hands (hand_grab {}): {} taken, {} thrown, {} fixed to the world, shelf_goods {}: {} freed",
        if on() { "on" } else { "off" },
        TAKEN.load(Ordering::Relaxed),
        THROWN.load(Ordering::Relaxed),
        FIXED.load(Ordering::Relaxed),
        if goods_on() { "on" } else { "off" },
        FREED.load(Ordering::Relaxed)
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
    fn the_game_says_what_is_part_of_the_building() {
        const ENTITY: usize = 0x2_0000_1000;
        const BODY: usize = 0x2_0000_2000;
        const DEFINITION: usize = 0x2_0000_3000;
        let says = |body: usize, by: f32| {
            held_from(ENTITY, |at| match at {
                _ if at == ENTITY + 0x38 => Some(body as u32),
                _ if at == ENTITY + 0x3C => Some((body >> 32) as u32),
                _ if at == BODY + 0x1A8 => Some(DEFINITION as u32),
                _ if at == BODY + 0x1AC => Some((DEFINITION >> 32) as u32),
                _ if at == DEFINITION + 0xBC => Some(by.to_bits()),
                _ => None,
            })
        };
        assert_eq!(says(BODY, 0.0), Some(0.0));
        assert_eq!(says(BODY, 150.0), Some(150.0));
        // What cannot be read, or has no body, says nothing.
        assert_eq!(says(BODY, f32::NAN), None);
        assert_eq!(says(0, 150.0), None);
        assert_eq!(says(BODY + 8, 150.0), None);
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
    fn what_stands_on_a_can_comes_down_with_it() {
        let b = |x: f32, z: f32| (Vec3::new(x, 0.0, z), Vec3::new(x + 0.2, 0.2, z + 0.2));
        // Two in a row at the bottom, one across both, one on top of that; one far up, one beside.
        let all = [
            b(0.2, 0.0),
            b(0.1, 0.2),
            b(0.1, 0.41),
            b(0.0, 1.5),
            b(0.6, 0.2),
        ];
        assert_eq!(stands_on(&all, b(0.0, 0.0)), [1, 2]);
        assert!(stands_on(&all, all[2]).is_empty());
        // Turned a quarter, its long side is the other one.
        let q = turned(Vec3::new(0.0, 0.0, core::f32::consts::FRAC_PI_2));
        let (lo, hi) = room(
            (q, Vec3::new(1.0, 2.0, 3.0)),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.4, 0.2, 0.1),
        );
        assert!((hi - lo - Vec3::new(0.2, 0.4, 0.1)).length() < 1.0e-4);
        assert!((lo.z - 3.0).abs() < 1.0e-4);
    }

    #[test]
    fn a_pail_is_goods_and_a_cabinet_is_not() {
        let b = |x: f32, y: f32, z: f32| {
            is_goods(
                Vec3::new(-x / 2.0, -y / 2.0, 0.0),
                Vec3::new(x / 2.0, y / 2.0, z),
            )
        };
        assert!(b(0.48, 0.46, 0.43) && b(0.11, 0.05, 0.05) && b(0.85, 0.52, 0.58));
        assert!(!b(1.02, 0.65, 0.5) && !b(1.2, 0.2, 0.2));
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
