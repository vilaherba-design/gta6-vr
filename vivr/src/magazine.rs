//! The magazine of the gun in the left hand (`mag_show`): reloading by hand ([`crate::twohand`]
//! sees the gesture, [`crate::reload`] fills the clip), the gun's own magazine leaves the gun,
//! comes up from the belt in the hand and goes into the gun, with the game's reload sounds
//! (`reload_sounds`). `reload_only_hand` also keeps the game from reloading by itself: an empty
//! gun is then loaded by hand.
//!
//! How the game keeps a weapon's moving parts, how they are put elsewhere around its draw, how a
//! magazine lies in the hand, the sounds and the reload's start are from **larp-vr** 0.9.34 by
//! egaliTechnology (https://github.com/egaliTechnology/larp-vr, `gunplay.rs`, `arm_ik.rs`,
//! GPL-3.0-or-later), which has the addresses and the bones' names from **VI-vr-port** by
//! dariulone (GPL-3.0-or-later). Changed for this mod (25-12-2026): our own gesture, no locks
//! that wait on the game nor memory taken on its draw, the parts put back when it is over.
//!
//! A weapon's skeleton has the bones' layout of every skeleton (see pose.rs): in its buffer the
//! turns and places below their parents, then the same from the skeleton's root. The magazine's
//! bones are written in both, before and after the weapon is drawn.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::math::Vec3;

use crate::action::{Info, Kind};
use crate::arsenal::{Fingers, Load};
use crate::head::{qmul, rotate};
use crate::memok::{readable, writable};
use crate::relay::{Moved, Relay};

/// The function that draws a weapon (its data, the entity, the frame, a mask).
const DRAW_RVA: u32 = 0x035A_B540;
/// push r15, r14, r13, r12, rsi, rdi, rbp, rbx; sub rsp, 0x168.
const DRAW_CODE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x68,
    0x01, 0x00, 0x00,
];
/// The start of the task that reloads a ped's gun (the task, a slot); 0: not started.
const RELOAD_RVA: u32 = 0x0169_79F0;
/// push r15, r14, rsi, rdi, rbp, rbx; sub rsp, 0x28; mov rdi, [rcx+0x10].
const RELOAD_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x79, 0x10,
];
/// The two functions that make the matrices a skeleton is drawn with (from Kestrel Next through
/// larp-vr): (the skeleton, where to, flags, a map, how many, two flags), and (where to, the
/// skeleton, a map, how many, a flag). The game sets a gun's bones again between two draws; just
/// before these the magazine is put where it goes, so no picture is made without it.
const SKIN_RVA: u32 = 0x04E3_32B0;
/// push r15, r14, r13, r12, rsi, rdi, rbp, rbx; sub rsp, 0x58.
const SKIN_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58,
];
const SKIN2_RVA: u32 = 0x0534_D620;
/// push r15, r14, r12, rsi, rdi, rbp, rbx; sub rsp, 0x110.
const SKIN2_CODE: [u8; 17] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x10, 0x01, 0x00,
    0x00,
];
/// In an entity: its drawing data; in that, the list of its parts; in that list, how many they are
/// and the bits of the hidden ones.
const E_DRAWN: usize = 0x28;
const D_PARTS: usize = 0x140;
const P_COUNT: usize = 0x10;
const P_HIDDEN: usize = 0x30;
const PARTS_VTABLE_RVA: usize = 0x061F_A6D0;
/// In the task: its ped.
const TASK_PED: usize = 0x10;
/// Plays a sound on a sound entity (it, the sound, two that may be 0).
const SOUND_RVA: usize = 0x004A_75B0;
const SOUND_CODE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48];
/// Gives an entity's skeleton (only looks it up).
const SKELETON_RVA: usize = 0x04E2_58A0;
const SKELETON_CODE: [u8; 9] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xE8];
/// In a weapon: its sound entity, the most rounds its clip takes, its entity, its flags.
const W_SOUND: usize = 848;
const W_MOST: usize = 4512;
const W_ENTITY: usize = 0x340;
const W_FLAGS: usize = 4555;
/// The game's own pistol reload.
const SND_OUT: u64 = 0xFFFF_FFFF_001B_4496;
const SND_TAKE: u64 = 0xFFFF_FFFF_001B_444E;
const SND_IN: u64 = 0xFFFF_FFFF_001B_441E;
const SND_SEAT: u64 = 0xFFFF_FFFF_001B_4436;
const SND_RACK: u64 = 0xFFFF_FFFF_001B_45DE;
/// Events waiting for the home thread.
const E_OUT: u32 = 1;
const E_IN: u32 = 2;
const E_RACK: u32 = 4;
const E_DROP: u32 = 8;
const E_TAKE: u32 = 16;
/// Barrels opened, shut (barrels.rs).
const E_OPEN: u32 = 32;
const E_SHUT: u32 = 64;
/// How a shotgun feels (`arsenal::Gun::feel`).
const SHOTGUN: u32 = 6;

/// In a weapon's skeleton: how many parts, the parts, and the counts of bones (all, in use).
const S_PARTS: usize = 20;
const S_PART: usize = 24;
const S_TOTAL: usize = 0x1D4;
const S_ACTIVE: usize = 0x1D8;
const BONE: usize = 48;

/// Going in takes this long; then the parts are kept at home this long, so what the game keeps
/// of them is theirs again.
const IN_US: u64 = 110_000;
const HOME_US: u64 = 600_000;
/// An empty gun lets go of its magazine after this long.
const DROP_US: u64 = 250_000;

type Bone = [f32; 12];
type Q = [f32; 4];

static SHOW: AtomicBool = AtomicBool::new(true);
static SOUNDS: AtomicBool = AtomicBool::new(true);
static ONLY_HAND: AtomicBool = AtomicBool::new(true);
static DRAW: Relay = Relay::new(
    DRAW_RVA,
    &DRAW_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRWDRW1\0"),
);
static RELOAD: Relay = Relay::new(
    RELOAD_RVA,
    &RELOAD_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRRLD01\0"),
);
static SKIN: Relay = Relay::new(
    SKIN_RVA,
    &SKIN_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSKIN1\0"),
);
static SKIN2: Relay = Relay::new(
    SKIN2_RVA,
    &SKIN2_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSKIN2\0"),
);
/// The skeleton of [`SHOWN`], for the calls that come for every skeleton.
static SHOWN_ON: AtomicUsize = AtomicUsize::new(0);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static TOLD: AtomicU32 = AtomicU32::new(0);
static EVENTS: AtomicU32 = AtomicU32::new(0);
/// The weapon in the hand has room for more rounds.
static ROOM: AtomicBool = AtomicBool::new(false);
/// A third of its rounds left, or fewer.
static LOW: AtomicBool = AtomicBool::new(false);

/// For the eyes (gauges.rs): the rounds in the gun in the hand, and the bit above them that they are
/// few (a quarter of what its clip takes, or less). `NO_GUN`: nothing with rounds.
static ROUNDS: AtomicU32 = AtomicU32::new(NO_GUN);
const NO_GUN: u32 = u32::MAX;
const FEW: u32 = 1 << 31;

/// And the rounds for it that are not in it. `NO_GUN`: not known.
static SPARE: AtomicU32 = AtomicU32::new(NO_GUN);

/// The rounds in the gun in the hand, whether they are few, and those kept for it, if known.
pub fn rounds() -> Option<(u32, bool, Option<u32>)> {
    let v = ROUNDS.load(Ordering::Relaxed);
    let spare = SPARE.load(Ordering::Relaxed);
    (v != NO_GUN).then_some((v & !FEW, v & FEW != 0, (spare != NO_GUN).then_some(spare)))
}

/// The rounds in it (barrels.rs shows only those in its chambers).
static CLIP: AtomicU32 = AtomicU32::new(0);
/// Not a round in it, and some to put in.
static EMPTY: AtomicBool = AtomicBool::new(false);
/// The empty magazine falls out by itself (0.9.183).
static DROPS: AtomicBool = AtomicBool::new(true);
/// Since when there is no round in it (us; 0: there is).
static EMPTY_US: AtomicU64 = AtomicU64::new(0);
pub fn drops_on() -> bool {
    DROPS.load(Ordering::Relaxed)
}
pub fn set_drops(on: bool) {
    DROPS.store(on, Ordering::Relaxed);
}
/// No round in it.
pub fn empty() -> bool {
    EMPTY.load(Ordering::Relaxed)
}

/// The gun (its hash) whose magazine the reload button let go of, until a new one is in (0.9.187).
static EJECTED: AtomicU32 = AtomicU32::new(0);

/// The reload button: whether `hash`'s magazine can be let go of now.
pub fn can_eject(hash: u32) -> bool {
    let now = viper_rt::sys::now_us();
    let mine = show_on()
        && only_hand()
        && DRAW.installed()
        && crate::reload::is_on()
        && crate::action::on_foot();
    let whole = crate::arsenal::of(hash).is_some_and(|a| a.load == Load::Magazine);
    mine && whole
        && EJECTED.load(Ordering::Relaxed) != hash
        && crate::twohand::can_reload(now)
        && STORE.with(|s| s.guns.iter().any(|g| g.hash == hash && !g.loose))
}
pub fn eject(hash: u32) {
    EJECTED.store(hash, Ordering::Relaxed);
}

/// The gun in the hand has room for rounds and there are some to put in.
pub fn room() -> bool {
    ROOM.load(Ordering::Relaxed)
}

/// The gun wants a magazine: few rounds left, or one is already on its way in the hand.
pub fn wanted(now_us: u64) -> bool {
    LOW.load(Ordering::Relaxed)
        || EJECTED.load(Ordering::Relaxed) != 0 && ejected()
        || ROOM.load(Ordering::Relaxed) && crate::twohand::magazine(now_us).0
}
fn ejected() -> bool {
    let e = EJECTED.load(Ordering::Relaxed);
    e != 0 && e == crate::pose::gh_weapon()
}
/// The entity whose magazine is written now (0: none), for the draw's detour.
static SHOWN: AtomicUsize = AtomicUsize::new(0);
/// How much of the magazine's finger pose the left hand has (f32 bits), and when it was told.
static FINGERS_W: AtomicU32 = AtomicU32::new(0);
static FINGERS_US: AtomicU64 = AtomicU64::new(0);
/// Counts for the log.
static WRITES: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static UNDONE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static REFUSED: AtomicU32 = AtomicU32::new(0);
/// Times the round in the hand was among the parts the game hides.
static SHOWN_PARTS: AtomicU32 = AtomicU32::new(0);
static OUTS: AtomicU32 = AtomicU32::new(0);
static BLOCKED: AtomicU32 = AtomicU32::new(0);

pub fn show_on() -> bool {
    SHOW.load(Ordering::Relaxed)
}
pub fn set_show(on: bool) {
    SHOW.store(on, Ordering::Relaxed);
}
pub fn sounds_on() -> bool {
    SOUNDS.load(Ordering::Relaxed)
}
pub fn set_sounds(on: bool) {
    SOUNDS.store(on, Ordering::Relaxed);
}
pub fn only_hand() -> bool {
    ONLY_HAND.load(Ordering::Relaxed)
}
pub fn set_only_hand(on: bool) {
    ONLY_HAND.store(on, Ordering::Relaxed);
}

/// A bone of the magazine: its place in the buffer, its parent's, and both rest values.
#[derive(Clone, Copy)]
struct Part {
    entry: usize,
    /// The part of the weapon it belongs to, when the whole part does.
    of: Option<usize>,
    object: Bone,
    local: Bone,
    parent: Option<usize>,
}

/// A gun whose magazine is known.
struct Gun {
    hash: u32,
    entity: usize,
    skeleton: usize,
    active: usize,
    parts: Vec<Part>,
    /// The slide or the pump, with all that is on it.
    slide: Vec<Part>,
    /// Barrels that tip open, with all that is on them but the rounds, what they tip about (from
    /// the gun's origin), and each chamber's round with its place (barrels.rs).
    barrels: Vec<Part>,
    hinge: Vec3,
    rounds: Vec<(Vec<Part>, Vec3)>,
    /// A loose round, not a magazine, and where it is in the hand.
    loose: bool,
    round: Vec3,
    /// What its model says of it (action.rs).
    info: Info,
    /// Where its own origin is from the ped's weapon bone: every gun hangs from its grip, and its
    /// bones are told from its origin (0.9.187: up to 25 cm off; the magazine in the hand was too).
    origin: Vec3,
    /// From the palm to its seat point, in the hand (m).
    along: f32,
    /// Where the magazine is on the gun, which way it goes in and how far it comes (m).
    at: Vec3,
    up: Vec3,
    travel: f32,
}

/// What is shown of it now.
#[derive(Clone, Copy)]
struct State {
    gun: usize,
    out: bool,
    /// Its turn on the gun and where its seat point is, from the gun's origin.
    q: Q,
    t: Vec3,
    since_us: u64,
    inserts: u32,
    fall: Option<Fall>,
    /// Which of the chambers' rounds it is, on barrels that tip.
    round: usize,
}

/// The empty magazine on its way to the ground (the ped's axes).
#[derive(Clone, Copy)]
struct Fall {
    q: Q,
    at: Vec3,
    speed: Vec3,
    last_us: u64,
    down: bool,
}

/// The ground, from the ped's own place (m), and how fast things fall (m/s2).
const GROUND_M: f32 = -0.95;
const FALL: f32 = 9.8;

impl Fall {
    fn step(&mut self, now: u64) {
        let dt = (now.saturating_sub(self.last_us) as f32 * 1.0e-6).min(0.1);
        self.last_us = now;
        self.speed = self.speed - Vec3::new(0.0, 0.0, FALL * dt);
        self.at = self.at + self.speed * dt;
        self.down |= self.at.z < GROUND_M;
    }
    /// Its turn and place on the gun; on the ground it is out of sight.
    fn on_gun(&self, gq: Q, gt: Vec3) -> (Q, Vec3) {
        let back = conj(gq);
        if self.down {
            return (NO_TURN, rotate(back, Vec3::new(0.0, 0.0, -4.0)));
        }
        (norm(qmul(back, self.q)), rotate(back, self.at - gt))
    }
}

struct Store {
    guns: Vec<Gun>,
    state: Option<State>,
    /// The slide or the pump out of its place: of which gun, how far back (m), since when at home.
    slide: Option<(usize, f32, u64)>,
    /// The barrels tipped open: of which gun, how far (degrees), since when at home.
    tip: Option<(usize, f32, u64)>,
    inserts: Option<u32>,
}

impl Store {
    /// The gun some of whose parts are out of their place.
    fn shown_gun(&self) -> Option<usize> {
        self.state
            .map(|st| st.gun)
            .or(self.slide.map(|v| v.0))
            .or(self.tip.map(|v| v.0))
    }
}

struct Cell<T> {
    busy: AtomicBool,
    v: UnsafeCell<T>,
}
// SAFETY: the value is only touched with `busy` held.
unsafe impl<T: Send> Sync for Cell<T> {}
impl<T> Cell<T> {
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: `busy` is held. (No calls into the game nor logging inside.)
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}
static STORE: Cell<Store> = Cell {
    busy: AtomicBool::new(false),
    v: UnsafeCell::new(Store {
        guns: Vec::new(),
        state: None,
        slide: None,
        tip: None,
        inserts: None,
    }),
};

// --- Small maths ---------------------------------------------------------------------------------

/// A quarter turn about x: the gun's axes on its bone's.
const GUN_ON_BONE: Q = [
    -core::f32::consts::FRAC_1_SQRT_2,
    0.0,
    0.0,
    core::f32::consts::FRAC_1_SQRT_2,
];
const NO_TURN: Q = [0.0, 0.0, 0.0, 1.0];

fn conj(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}
fn norm(q: Q) -> Q {
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    if n > 1.0e-6 {
        q.map(|v| v / n)
    } else {
        NO_TURN
    }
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
fn turn_of(b: &Bone) -> Q {
    [b[0], b[1], b[2], b[3]]
}
fn place_of(b: &Bone) -> Vec3 {
    Vec3::new(b[4], b[5], b[6])
}
fn with(mut b: Bone, q: Q, t: Vec3) -> Bone {
    b[..4].copy_from_slice(&q);
    b[4] = t.x;
    b[5] = t.y;
    b[6] = t.z;
    b
}

/// The turn whose first axis is `x` and whose second lies towards `y`.
fn frame(x: Vec3, y: Vec3) -> Q {
    let x = unit(x).unwrap_or(Vec3::new(1.0, 0.0, 0.0));
    let z = unit(cross(x, y)).unwrap_or(Vec3::new(0.0, 0.0, 1.0));
    crate::pose::quat_of(&[x, cross(z, x), z])
}

/// How a magazine lies in the left hand (x along the fingers, y to the thumb, z out of the palm):
/// its turn, and where its seat point is. The fist is round its lower end, the rest stands out
/// above the thumb.
fn in_hand(up_on_gun: Vec3, along: f32, round: Option<Vec3>) -> (Q, Vec3) {
    if let Some(round) = round {
        // A round pinched near its rim, the bullet ahead.
        let up = Vec3::new(1.0, 0.0, 0.0);
        let turn = qmul(
            frame(up, Vec3::new(0.0, 0.0, -1.0)),
            conj(frame(up_on_gun, Vec3::new(0.0, 1.0, 0.0))),
        );
        return (norm(turn), round);
    }
    let up = unit(Vec3::new(0.288, 0.958, 0.0)).unwrap_or(Vec3::new(0.0, 1.0, 0.0));
    let turn = qmul(
        frame(up, Vec3::new(0.0, 0.0, -1.0)),
        conj(frame(up_on_gun, Vec3::new(0.0, 1.0, 0.0))),
    );
    (norm(turn), Vec3::new(0.085, -0.005, 0.030) + up * along)
}

// --- Learning a gun's magazine (home thread) -------------------------------------------------------

pub(crate) unsafe fn get<T: Copy>(at: usize) -> Option<T> {
    // (Not `plausible`: that one also wants a pointer's alignment.)
    let ok = at >= 0x1_0000 && at >> 47 == 0 && readable(at, core::mem::size_of::<T>());
    ok.then(|| rd::<T>(at))
}

/// The skeleton an entity has now.
pub(crate) unsafe fn skeleton_of(entity: usize) -> Option<usize> {
    if !plausible(entity) || !readable(entity, 0x200) {
        return None;
    }
    let at = viper_rt::link::game_base() + SKELETON_RVA;
    if get::<[u8; 9]>(at) != Some(SKELETON_CODE) {
        return None;
    }
    let f: unsafe extern "system" fn(usize) -> usize = core::mem::transmute(at);
    Some(f(entity)).filter(|s| plausible(*s))
}

unsafe fn name_at(at: usize) -> Option<String> {
    let mut out = String::new();
    for i in 0..48 {
        match get::<u8>(at + i)? {
            0 => return (out.len() >= 3).then_some(out),
            b if b.is_ascii_alphanumeric() || b"_.-".contains(&b) => {
                out.push(b.to_ascii_lowercase() as char)
            }
            _ => return None,
        }
    }
    None
}

struct Named {
    part: usize,
    first: bool,
    name: String,
    /// Where it is at rest, in its part.
    at: Option<Vec3>,
}

/// The parts of what may be a skeleton at `s`.
unsafe fn parts_of(s: usize) -> Option<usize> {
    let [base, total, active] = get::<[u32; 3]>(s + 0x1D0)?;
    let parts = get::<u32>(s + S_PARTS)?;
    let sane = (1..=512).contains(&base)
        && (base..=1024).contains(&total)
        && (1..=total).contains(&active);
    (sane && (1..=32).contains(&parts)).then_some(())?;
    let first = get::<usize>(s + S_PART)?;
    let bones = get::<usize>(first + 0x28)?;
    name_at(get::<usize>(bones + 0x30)?)?;
    Some(parts as usize)
}

unsafe fn bones_of(s: usize, parts: usize) -> Option<Vec<Named>> {
    let mut all = Vec::new();
    for part in 0..parts {
        let data = get::<usize>(s + S_PART + 8 * part)?;
        let count = usize::from(get::<u16>(data + 0x6C)?);
        let (bones, inverse) = (get::<usize>(data + 0x28)?, get::<usize>(data + 0x30)?);
        if count > 512 {
            return None;
        }
        for b in 0..count {
            let name = get::<usize>(bones + b * 0x50 + 0x30)
                .and_then(|p| name_at(p))
                .unwrap_or_default();
            let at = get::<[f32; 16]>(inverse + b * 64).map(|m| {
                let c = |j: usize| -(0..3).map(|k| m[12 + k] * m[j * 4 + k]).sum::<f32>();
                Vec3::new(c(0), c(1), c(2))
            });
            all.push(Named {
                part,
                first: b == 0,
                name,
                at: at.filter(|v| v.is_finite() && v.length() < 3.0),
            });
        }
    }
    Some(all)
}

/// Where a part's origin is on the gun: its first bone `aap_x` sits on a bone `wap_x` of another
/// part, up to the gun's own.
fn part_at(all: &[Named], part: usize, depth: u32) -> Option<Vec3> {
    if part == 0 {
        return Some(Vec3::new(0.0, 0.0, 0.0));
    }
    if depth > 6 {
        return None;
    }
    let root = all
        .iter()
        .find(|p| p.part == part && p.first)?
        .name
        .strip_prefix("aap_")?;
    let on = all
        .iter()
        .find(|p| p.part != part && p.name.strip_prefix("wap_") == Some(root))?;
    Some(part_at(all, on.part, depth + 1)? + on.at?)
}

fn point(all: &[Named], name: &str) -> Option<Vec3> {
    all.iter()
        .filter(|p| p.name == name)
        .find_map(|p| Some(part_at(all, p.part, 0)? + p.at?))
}

/// In the names of a pump's bones (from larp-vr).
const PUMP: [&str; 4] = ["pump", "forend", "fore_end", "foregrip"];
/// In the names of what barrels tip about, and of what tips with them (from larp-vr).
const HINGE: [&str; 2] = ["hinge", "pivot"];
const TIPPING: [&str; 7] = [
    "handguard",
    "forend",
    "fore_end",
    "forearm",
    "foregrip",
    "frontgrip",
    "gripsecondary",
];

/// What barrels tip about, from the gun's origin: the bone that says so if it is by the chamber,
/// else a little ahead of the chamber and under it.
fn hinge_at(said: Option<Vec3>, chamber: Vec3) -> Vec3 {
    let at = said
        .filter(|h| (-0.02..0.14).contains(&(h.x - chamber.x)))
        .unwrap_or(chamber + Vec3::new(0.060, 0.0, -0.035));
    Vec3::new(at.x, 0.0, at.z)
}

/// The turn of barrels tipped `deg` down, about the gun's y.
fn tipped(deg: f32) -> Q {
    let (s, c) = libm::sincosf(deg.to_radians() * 0.5);
    [0.0, s, 0.0, c]
}

/// A bone on barrels tipped by `turn` about `hinge`.
fn tip(b: Bone, turn: Q, hinge: Vec3) -> Bone {
    with(
        b,
        norm(qmul(turn, turn_of(&b))),
        hinge + rotate(turn, place_of(&b) - hinge),
    )
}

/// (0.9.206) The gun whose barrels are drawn tipped (its entity; 0: none) and its hinge (f32
/// bits), in the gun's axes.
static TIPPED_ON: AtomicUsize = AtomicUsize::new(0);
static TIPPED_AT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Whether this gun's barrels are drawn tipped: only a look at memory of ours.
pub fn is_tipped(entity: usize) -> bool {
    entity != 0 && TIPPED_ON.load(Ordering::Acquire) == entity
}

/// The game keeps a gun's line from its muzzle, which hangs down with barrels that tip: the turn
/// that lifts it and the hinge that turn is about, in the gun's axes. `fwd`: where that line
/// points in the same axes. `None`: this gun's barrels are not drawn tipped, or not in this line.
pub fn untip(entity: usize, fwd: Vec3) -> Option<(Q, Vec3)> {
    if !is_tipped(entity) {
        return None;
    }
    let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(TIPPED_AT[i].load(Ordering::Relaxed)));
    Some((lift(fwd)?, Vec3::new(x, y, z)))
}

/// The turn about the gun's y that brings a line hanging down in its plane back along its x.
/// Read off the line itself: it may be a frame older than the barrels.
fn lift(fwd: Vec3) -> Option<Q> {
    let deg = libm::atan2f(-fwd.z, fwd.x).to_degrees();
    (deg > 1.0 && deg < crate::barrels::MOST_DEG + 6.0).then(|| conj(tipped(deg)))
}

/// Where a gun's own origin is from the ped's weapon bone, by where its grip is on it.
fn on_bone(grip: Vec3) -> Vec3 {
    let v = Vec3::new(-0.0235 - grip.x, 0.0, -0.0285 - grip.z);
    if v.is_finite() && v.length() < 0.5 {
        v
    } else {
        Vec3::default()
    }
}

/// Reads where the magazine's bones are in `entity`'s skeleton.
unsafe fn read_gun(
    hash: u32,
    entity: usize,
    known: &crate::arsenal::Gun,
) -> Result<Gun, &'static str> {
    let skeleton = skeleton_of(entity).ok_or("no skeleton")?;
    let parts = parts_of(skeleton).ok_or("not a skeleton")?;
    let all = bones_of(skeleton, parts).ok_or("no bones")?;
    let buffer = get::<usize>(skeleton).ok_or("no buffer")?;
    let (total, active) = (
        rd::<u32>(skeleton + S_TOTAL) as usize,
        rd::<u32>(skeleton + S_ACTIVE) as usize,
    );
    let locals = buffer;
    let objects = buffer + 0x30 + active * BONE;
    let table = objects + active * BONE;
    if !readable(buffer, 0x30 + 2 * active * BONE) || !readable(table, total * 4) {
        return Err("its buffer cannot be read");
    }
    let entry = |i: usize| {
        usize::try_from(rd::<i16>(table + 2 * i))
            .ok()
            .filter(|v| *v < active)
    };
    let parent = |i: usize| {
        usize::try_from(rd::<i16>(table + 2 * total + 2 * i))
            .ok()
            .filter(|p| *p != i && *p < total)
    };
    // What hangs from a bone (`socket`) or a part (`part`) or from any bone `loose` says.
    let tree = |socket: &str, part: &str, loose: &dyn Fn(&str) -> bool| {
        let parts: Vec<usize> = all
            .iter()
            .filter(|n| !part.is_empty() && n.name == part)
            .map(|n| n.part)
            .collect();
        let own = |i: usize| {
            all.get(i).is_some_and(|n| {
                !socket.is_empty() && n.name == socket || parts.contains(&n.part) || loose(&n.name)
            })
        };
        let belongs = |mut i: usize| {
            for _ in 0..32 {
                if own(i) {
                    return true;
                }
                match parent(i) {
                    Some(p) => i = p,
                    None => return false,
                }
            }
            false
        };
        let mut out = Vec::new();
        let mut at = None;
        for i in (0..total.min(all.len())).filter(|i| belongs(*i)) {
            let Some(e) = entry(i) else { continue };
            let (object, local) = (
                rd::<Bone>(objects + e * BONE),
                rd::<Bone>(locals + e * BONE),
            );
            if !object.iter().chain(&local).all(|v| v.is_finite()) {
                continue;
            }
            if at.is_none() || all[i].name == socket {
                at = Some(place_of(&object));
            }
            out.push(Part {
                entry: e,
                of: all
                    .iter()
                    .position(|n| n.first && n.part == all[i].part)
                    .filter(|first| belongs(*first))
                    .map(|_| all[i].part),
                object,
                local,
                parent: parent(i).and_then(entry),
            });
        }
        (out, at)
    };
    let pumps = |n: &str| PUMP.iter().any(|w| n.contains(w));
    let pump = known.load == Load::Tube && all.iter().any(|n| n.name.contains("pump"));
    let (slide, slide_at): (Vec<Part>, Option<Vec3>) = if pump {
        tree("wap_slide", "aap_slide", &pumps)
    } else if known.short && known.magazine {
        tree("wap_slide", "aap_slide", &|_| false)
    } else {
        (Vec::new(), None)
    };
    if known.load != Load::Magazine {
        let names: Vec<&str> = all.iter().map(|n| n.name.as_str()).collect();
        viper::log!(
            "vr action: {} ({hash:#010x}): its bones: {}",
            known.name,
            names.join(" ")
        );
    }
    // Where the hand works it: the slide's own place, the pump's.
    let eject = point(&all, "wpn_vfx_eject");
    let (kind, slide, place) = if pump {
        (
            Kind::Pump,
            slide,
            all.iter()
                .find(|n| pumps(&n.name))
                .and_then(|n| point(&all, &n.name))
                .or(slide_at),
        )
    } else if known.short {
        // By its rear end, over the port.
        let at = point(&all, "wap_slide").or(slide_at);
        (
            Kind::Slide,
            slide,
            at.map(|v| Vec3::new(eject.map_or(v.x, |e| e.x), v.y, v.z)),
        )
    } else if matches!(known.load, Load::Magazine | Load::Tube) {
        // The bolt with its handle: every gun has them elsewhere, and says where.
        let (bolt, at) = tree("wap_bolt", "aap_bolt", &|n| n == "aap_charge");
        let handle = ["wpn_loc_cock", "aap_charge"]
            .into_iter()
            .find_map(|n| point(&all, n));
        let side = point(&all, "wpn_loc_bolt").filter(|v| v.y.abs() > 0.010);
        (
            Kind::Handle,
            bolt,
            handle.or(side).or(point(&all, "aap_bolt")).or(at),
        )
    } else {
        (Kind::Slide, Vec::new(), None)
    };
    // A round's way back out of the chamber is the way of what is drawn back.
    let chamber = point(&all, "wpn_loc_ammo_01");
    let way = [point(&all, "wpn_loc_ammo_02"), eject]
        .into_iter()
        .flatten()
        .filter_map(|v| Some(chamber?.x - v.x))
        .find(|d| *d > 0.02);
    let travel = match kind {
        Kind::Pump => 0.070,
        Kind::Slide => way.unwrap_or(0.035).clamp(0.028, 0.055),
        Kind::Handle => way.unwrap_or(0.080).clamp(0.045, 0.080),
    };
    let part = place
        .filter(|v| !slide.is_empty() && v.is_finite() && v.length() < 0.8)
        .map(|at| (kind, at));
    let hold = point(&all, "wpn_loc_gripsecondary");
    // The hands are told from the ped's own weapon bone, and every gun sits elsewhere on it: its
    // grip always at the same place. (Read in the game on 31 guns, 25-12-2026: a bolt rifle's
    // bolt was looked for 25 cm behind it.)
    let on_bone = point(&all, "wpn_loc_gripprimary").map_or(Vec3::default(), on_bone);
    let part = part.map(|(k, at)| (k, at + on_bone));
    let hold = hold
        .map(|v| v + on_bone)
        .filter(|v| !known.short && v.x > 0.05 && v.z.abs() < 0.08);
    let (hold, hold_x) = (hold.map(|v| v.z), hold.map(|v| v.x));
    viper::log!("vr action: {} ({hash:#010x}): {part:?}, {} bones, goes back {travel:.3} m; the left hand at {hold:?}, {hold_x:?} along", known.name, slide.len());
    let info = Info {
        part,
        travel,
        hold,
        hold_x,
        load: None,
        mouth: None,
        hinge: None,
    };
    let round = Vec3::new(known.round[0], known.round[1], known.round[2]);
    let magazine = known.load == Load::Magazine
        && all
            .iter()
            .any(|n| n.name == "wap_mag" || n.name == "aap_mag");
    if !magazine {
        // Shells go in at the port under it.
        let port = point(&all, "wpn_loc_latch").filter(|_| known.load == Load::Tube);
        // (A bolt rifle's port is above, open: the hand comes from its left. So it does to a
        // cylinder and to barrels tipped open, at their chamber.)
        let above = eject.filter(|v| port.is_none() && v.length() < 0.5);
        let load = port
            .map(|v| v - Vec3::new(0.0, 0.0, 0.07))
            .or(above.map(|v| v + Vec3::new(0.0, 0.05, 0.0)));
        let info = Info {
            load: load.map(|v| v + on_bone),
            mouth: port.or(above).map(|v| v + on_bone),
            ..info
        };
        // One loose round: the first of the gun's own.
        let own = ["wpn_loc_ammo_01", "wpn_anim_ammo_01", "wpn_loc_ammo"]
            .into_iter()
            .find(|w| all.iter().any(|n| n.name == *w));
        let (parts, at) = own.map_or((Vec::new(), None), |r| tree("", "", &|n| n == r));
        let up = Vec3::new(1.0, 0.0, 0.0);
        let at = at.unwrap_or(Vec3::new(0.08, 0.0, 0.0));
        // (0.9.204) A shotgun's barrels, which tip open: they need bones of their own.
        let (mut barrels, mut rounds, mut hinge) = (Vec::new(), Vec::new(), Vec3::default());
        let mut info = info;
        if known.load == Load::Barrels && known.feel == SHOTGUN {
            let on_them = |n: &str| {
                matches!(n, "wpn_loc_barrel" | "wpn_anim_barrel")
                    || TIPPING.iter().any(|w| n.contains(w))
            };
            let own = all.iter().any(|n| {
                matches!(
                    n.name.as_str(),
                    "wap_barrel" | "aap_barrel" | "wpn_loc_barrel" | "wpn_anim_barrel"
                )
            });
            if own {
                barrels = tree("wap_barrel", "aap_barrel", &on_them).0;
            }
            for i in 1..=2 {
                let names = [
                    format!("wpn_loc_ammo_{i:02}"),
                    format!("wpn_anim_ammo_{i:02}"),
                ];
                let (parts, at) = tree("", "", &|n| names.iter().any(|w| w == n));
                if let Some(at) = at {
                    rounds.push((parts, at));
                }
            }
            barrels.retain(|b| {
                !rounds
                    .iter()
                    .any(|r: &(Vec<Part>, Vec3)| r.0.iter().any(|p| p.entry == b.entry))
            });
            let chamber = ["wpn_anim_ammo_01", "wpn_loc_ammo_01"]
                .into_iter()
                .find_map(|n| point(&all, n))
                .or(eject)
                .unwrap_or(at);
            let said = all
                .iter()
                .find(|n| HINGE.iter().any(|w| n.name.contains(w)))
                .and_then(|n| point(&all, &n.name));
            hinge = hinge_at(said, chamber);
            if !barrels.is_empty() && hinge.length() < 0.6 {
                info.hinge = Some(hinge + on_bone);
            }
            viper::log!(
                "vr barrels: {} ({hash:#010x}): {} bones tip about [{:.3}, {:.3}, {:.3}] ({}), {} rounds, the first at [{:.3}, {:.3}, {:.3}]{}",
                known.name,
                barrels.len(),
                hinge.x, hinge.y, hinge.z,
                if said.is_some() { "its hinge" } else { "by its chamber" },
                rounds.len(),
                chamber.x, chamber.y, chamber.z,
                if info.hinge.is_some() { "" } else { ": it does not open by hand" }
            );
        }
        return Ok(Gun {
            barrels,
            rounds,
            hinge,
            hash,
            entity,
            skeleton,
            active,
            parts,
            slide,
            info,
            along: 0.0,
            loose: true,
            round,
            at,
            up,
            travel: 0.045,
            origin: on_bone,
        });
    }
    let (out, at) = tree("wap_mag", "aap_mag", &|_| false);
    let at = at.ok_or("no magazine among its bones")?;
    // Where the rest pose has it: a magazine caught on its way (the game reloading) is not kept.
    let seat = point(&all, "wap_mag")
        .or_else(|| point(&all, "wpn_loc_mag"))
        .ok_or("no seat")?;
    if (at - seat).length() > 0.03 {
        return Err("the magazine is not at home now");
    }
    let mouth = point(&all, "wap_magwell").unwrap_or(seat - Vec3::new(0.02, 0.0, 0.09));
    let way = seat - mouth;
    let (up, travel) = match unit(way).filter(|_| way.length() > 0.03 && way.z > 0.0) {
        Some(u) => (u, way.length()),
        None => (Vec3::new(0.0, 0.0, 1.0), 0.09),
    };
    let travel = travel.clamp(0.055, 0.18);
    let along = known.in_hand.unwrap_or(if known.short {
        0.085
    } else {
        travel * 0.5 + 0.050
    });
    let info = Info {
        load: Some(on_bone + seat - up * (travel * 0.45 + along.max(0.05))),
        mouth: Some(on_bone + seat - up * (travel * 0.9)),
        ..info
    };
    Ok(Gun {
        barrels: Vec::new(),
        rounds: Vec::new(),
        hinge: Vec3::default(),
        hash,
        entity,
        skeleton,
        active,
        parts: out,
        slide,
        info,
        along,
        loose: false,
        round,
        at,
        up,
        travel,
        origin: on_bone,
    })
}

/// Ten times a second on the home thread: `hash` in the hand (0 none) with `clip` rounds, calm
/// for `calm_us` (nothing fired, loaded or drawn). `kept`: the rounds for it that are not in it.
pub fn look(hash: u32, clip: u32, kept: Option<u32>, calm_us: u64) {
    SPARE.store(kept.unwrap_or(NO_GUN), Ordering::Relaxed);
    // (Not known: there are.)
    let spare = kept.is_none_or(|n| n > 0);
    static TRIED: AtomicU32 = AtomicU32::new(0);
    static TRIES: AtomicU32 = AtomicU32::new(0);
    let weapon = crate::pose::held_weapon(viper_rt::sys::now_us());
    let (Some(weapon), true) = (weapon, hash != 0) else {
        ROOM.store(false, Ordering::Relaxed);
        EMPTY_US.store(0, Ordering::Relaxed);
        LOW.store(false, Ordering::Relaxed);
        ROUNDS.store(NO_GUN, Ordering::Relaxed);
        return;
    };
    // SAFETY: read only, every address checked.
    unsafe {
        let most = get::<i32>(weapon + W_MOST).unwrap_or(0);
        // (A knife and a stick of dynamite have no clip to speak of.)
        let gun = (1..1000).contains(&most) && crate::arsenal::of(hash).is_some();
        let few = i64::from(clip) * 4 <= i64::from(most);
        ROUNDS.store(
            if gun {
                clip.min(999) | if few { FEW } else { 0 }
            } else {
                NO_GUN
            },
            Ordering::Relaxed,
        );
        CLIP.store(clip, Ordering::Relaxed);
        // (0.9.180) Without a round to spare there is no magazine to take.
        ROOM.store(spare && (clip as i64) < i64::from(most), Ordering::Relaxed);
        let empty = spare && clip == 0;
        EMPTY.store(empty, Ordering::Relaxed);
        if !empty {
            EMPTY_US.store(0, Ordering::Relaxed);
        } else if EMPTY_US.load(Ordering::Relaxed) == 0 {
            EMPTY_US.store(viper_rt::sys::now_us().max(1), Ordering::Relaxed);
        }
        LOW.store(
            spare && most > 1 && i64::from(clip) * 3 <= i64::from(most),
            Ordering::Relaxed,
        );
        let Some(entity) = get::<usize>(weapon + W_ENTITY) else {
            return;
        };
        let Some(known) = crate::arsenal::of(hash) else {
            return;
        };
        let skeleton = skeleton_of(entity);
        let known_one =
            |g: &Gun| g.hash == hash && g.entity == entity && Some(g.skeleton) == skeleton;
        let work = STORE.with(|s| s.guns.iter().find(|g| known_one(g)).map(|g| g.info));
        crate::action::set_gun(hash, work);
        crate::barrels::set_gun(hash, work.and_then(|i| i.hinge));
        // The weapon seen in the hand may still be the one before: another gun's bones are not this
        // one's (Axel's game, 26-12-2026: a shotgun learnt with a rifle's).
        if work.is_none()
            && STORE.with(|s| {
                s.guns
                    .iter()
                    .any(|g| g.hash != hash && g.entity == entity && Some(g.skeleton) == skeleton)
            })
        {
            return;
        }
        if work.is_some() || calm_us < 1_000_000 || known.short && clip == 0 {
            return;
        }
        if TRIED.swap(hash, Ordering::Relaxed) != hash {
            TRIES.store(0, Ordering::Relaxed);
        }
        let n = TRIES.fetch_add(1, Ordering::Relaxed);
        if n > 100 {
            return;
        }
        match read_gun(hash, entity, known) {
            Ok(gun) => {
                viper::log!(
                    "vr magazine: {} ({hash:#010x}): {} bones of {}, at [{:.3}, {:.3}, {:.3}], goes in along [{:.2}, {:.2}, {:.2}] for {:.3} m",
                    known.name, gun.parts.len(), gun.active, gun.at.x, gun.at.y, gun.at.z, gun.up.x, gun.up.y, gun.up.z, gun.travel
                );
                TRIES.store(0, Ordering::Relaxed);
                let old = STORE.with(|s| {
                    // Never the one shown: the state counts on its place in the list.
                    if s.state.is_some() || s.slide.is_some() || s.tip.is_some() {
                        return Some(gun);
                    }
                    // One entity, one gun: what was at its address before is gone.
                    let gone = s
                        .guns
                        .iter()
                        .position(|g| g.entity == entity)
                        .or((s.guns.len() >= 12).then_some(0));
                    let old = gone.map(|i| s.guns.remove(i));
                    s.guns.push(gun);
                    old
                });
                drop(old);
            }
            Err(why) if n == 0 || n == 100 => {
                viper::log!("vr magazine: {} ({hash:#010x}): {why}", known.name)
            }
            Err(_) => {}
        }
    }
}

// --- The pose call -------------------------------------------------------------------------------

/// The player's left hand as posed now: its bone, then along the fingers and the thumb's side.
#[derive(Clone, Copy)]
pub struct Left {
    pub at: Vec3,
    pub along: Vec3,
    pub thumb: Vec3,
}

/// The magazine in the hand seen from the gun (`gq`, `gt`): its turn and its seat point's place.
fn on_gun(l: &Left, gq: Q, gt: Vec3, (turn, off): (Q, Vec3)) -> Option<(Q, Vec3)> {
    // z out of the left palm: along the fingers cross the thumb's side.
    let hq = frame(l.along, l.thumb);
    let back = conj(gq);
    let q = norm(qmul(back, qmul(hq, turn)));
    let t = rotate(back, l.at + rotate(hq, off) - gt);
    (q.iter().all(|v| v.is_finite()) && t.is_finite() && t.length() < 2.0).then_some((q, t))
}

/// Once a pose call of the player's skeleton, after the hands are placed. `gun`: the held gun's
/// bone (its x along the barrel, its y the gun's up), as placed. All in the ped's axes.
pub fn posed(now: u64, left: Option<Left>, gun: Option<(Q, Vec3)>) {
    // The gun's own axes are x along the barrel, y to its left, z up.
    let gun = gun.map(|(q, t)| (norm(qmul(q, GUN_ON_BONE)), t));
    let (carried, inserts) = crate::twohand::magazine(now);
    let entity = crate::pose::held_weapon(now).map_or(0, |w| {
        // SAFETY: the held gun's weapon, read by the record's detour a moment ago.
        unsafe { get::<usize>(w + W_ENTITY) }.unwrap_or(0)
    });
    let hash = crate::pose::gh_weapon();
    let show = SHOW.load(Ordering::Relaxed) && ROOM.load(Ordering::Relaxed) && DRAW.installed();
    // An empty gun lets its magazine fall, when only the hand puts one in.
    let drops = {
        let since = EMPTY_US.load(Ordering::Relaxed);
        let mine = (DROPS.load(Ordering::Relaxed) || ejected())
            && ONLY_HAND.load(Ordering::Relaxed)
            && crate::reload::is_on()
            && crate::action::on_foot();
        show && mine
            && (ejected() || since != 0 && now.saturating_sub(since) > DROP_US)
            && crate::twohand::can_reload(now)
    };
    let (events, w) = STORE.with(|s| {
        let mut events = 0;
        let put_in = s.inserts.is_some_and(|i| i != inserts);
        s.inserts = Some(inserts);
        if put_in {
            EJECTED.store(0, Ordering::Relaxed);
            events |= E_IN;
        }
        let index = s
            .guns
            .iter()
            .position(|g| g.entity == entity && g.hash == hash && entity != 0);
        // From here on the gun's own origin, not the bone it hangs from.
        let gun = gun.map(|(gq, gt)| {
            (
                gq,
                gt + rotate(gq, index.map_or(Vec3::default(), |i| s.guns[i].origin)),
            )
        });
        if let (None, true, Some(i), Some((gq, gt))) =
            (s.state, drops && !carried && !put_in, index, gun)
        {
            let g = &s.guns[i];
            if !g.loose {
                let fall = Fall {
                    q: gq,
                    at: gt + rotate(gq, g.at),
                    speed: rotate(gq, g.up) * -0.6,
                    last_us: now,
                    down: false,
                };
                s.state = Some(State {
                    gun: i,
                    out: true,
                    q: NO_TURN,
                    t: g.at,
                    since_us: now,
                    inserts,
                    fall: Some(fall),
                    round: 0,
                });
                events |= E_DROP;
            }
        }
        if let Some(mut st) = s.state {
            if st.out
                && !carried
                && drops
                && index == Some(st.gun)
                && !s.guns[st.gun].loose
                && inserts == st.inserts
                && gun.is_some()
            {
                // On its way down, or let go of on the way to an empty gun.
                if let Some((gq, gt)) = gun {
                    let mut f = st.fall.unwrap_or(Fall {
                        q: norm(qmul(gq, st.q)),
                        at: gt + rotate(gq, st.t),
                        speed: Vec3::new(0.0, 0.0, 0.0),
                        last_us: now,
                        down: false,
                    });
                    f.step(now);
                    (st.q, st.t) = f.on_gun(gq, gt);
                    st.fall = Some(f);
                }
                s.state = Some(st);
            } else if st.out {
                if carried && st.fall.take().is_some() {
                    OUTS.fetch_add(1, Ordering::Relaxed);
                    events |= E_TAKE;
                }
                let same = index == Some(st.gun);
                if same && carried && show && inserts == st.inserts {
                    // (Not seen in this call: it stays where it was.)
                    let to = s.guns.get(st.gun).zip(left).zip(gun);
                    if let Some((q, t)) = to.and_then(|((g, l), (gq, gt))| {
                        on_gun(
                            &l,
                            gq,
                            gt,
                            in_hand(g.up, g.along, g.loose.then_some(g.round)),
                        )
                    }) {
                        (st.q, st.t) = (q, t);
                    }
                } else {
                    // Put in, or let go of: home, along its way in if it was put in.
                    st.out = false;
                    st.since_us = if inserts != st.inserts {
                        now
                    } else {
                        now.saturating_sub(IN_US)
                    };
                }
                s.state = Some(st);
            } else if now.saturating_sub(st.since_us) > IN_US + HOME_US {
                s.state = None;
            }
        }
        // (While the last one is kept at home a new one of the same gun may come.)
        let free = s.state.is_none_or(|st| !st.out && Some(st.gun) == index);
        if let (true, true, Some(i), Some(l), Some((gq, gt))) =
            (free && !put_in, carried && show, index, left, gun)
        {
            let g = &s.guns[i];
            if let Some((q, t)) = on_gun(
                &l,
                gq,
                gt,
                in_hand(g.up, g.along, g.loose.then_some(g.round)),
            ) {
                s.state = Some(State {
                    gun: i,
                    out: true,
                    q,
                    t,
                    since_us: now,
                    inserts,
                    fall: None,
                    round: (CLIP.load(Ordering::Relaxed) as usize)
                        .min(g.rounds.len().saturating_sub(1)),
                });
                OUTS.fetch_add(1, Ordering::Relaxed);
                events |= E_OUT;
            }
        }
        // The slide or the pump (action.rs): where it is to be, then at home for a while.
        let back = index
            .filter(|_| DRAW.installed())
            .and_then(|i| Some((i, crate::action::shown(hash, now)?)));
        s.slide = match (back, s.slide) {
            (Some((i, m)), _) => Some((i, m, now)),
            (None, Some((i, _, at))) if now.saturating_sub(at) < HOME_US => Some((i, 0.0, at)),
            _ => None,
        };
        // Barrels that tip (barrels.rs), the same way.
        let down = index
            .filter(|_| DRAW.installed())
            .and_then(|i| Some((i, crate::barrels::shown(hash, now)?)));
        s.tip = match (down, s.tip) {
            (Some((i, deg)), _) => Some((i, deg, now)),
            (None, Some((i, _, at))) if now.saturating_sub(at) < HOME_US => Some((i, 0.0, at)),
            _ => None,
        };
        // Told to the game's record of the gun's line (pose.rs), whose muzzle is on them.
        match s.tip.filter(|v| v.1 > 0.0).and_then(|v| s.guns.get(v.0)) {
            Some(g) => {
                for (to, v) in TIPPED_AT.iter().zip([g.hinge.x, g.hinge.y, g.hinge.z]) {
                    to.store(v.to_bits(), Ordering::Relaxed);
                }
                TIPPED_ON.store(g.entity, Ordering::Release);
            }
            // (Shut just now: a line from the frame before may still hang.)
            None if s.tip.is_none() => TIPPED_ON.store(0, Ordering::Release),
            None => {}
        }
        let entity = s
            .shown_gun()
            .and_then(|i| s.guns.get(i))
            .map_or(0, |g| g.entity);
        if SHOWN.swap(entity, Ordering::AcqRel) != entity {
            SHOWN_ON.store(0, Ordering::Release);
        }
        (
            events,
            s.state.is_some_and(|st| st.out && st.fall.is_none()),
        )
    });
    if events != 0 {
        EVENTS.fetch_or(events, Ordering::Relaxed);
    }
    FINGERS_W.store(if w { 1.0f32 } else { 0.0 }.to_bits(), Ordering::Relaxed);
    FINGERS_US.store(now, Ordering::Relaxed);
}

/// The left hand's fingers on the magazine it carries, if it carries one now.
pub fn fingers(now: u64) -> Option<&'static Fingers> {
    let fresh = now.saturating_sub(FINGERS_US.load(Ordering::Relaxed)) < 150_000;
    (fresh && f32::from_bits(FINGERS_W.load(Ordering::Relaxed)) > 0.5)
        .then(|| crate::arsenal::of(crate::pose::gh_weapon()))
        .flatten()
        .map(|a| &a.on_magazine)
}

// --- The game's own calls ------------------------------------------------------------------------

/// The same parts below their parents, from which the game works the ones above out again.
unsafe fn put_locals(buffer: usize, objects: usize, parts: &[Part], home: bool) {
    for p in parts {
        let local = if home {
            p.local
        } else {
            let Some(over) = p.parent.map(|e| rd::<Bone>(objects + e * BONE)) else {
                continue;
            };
            let own = rd::<Bone>(objects + p.entry * BONE);
            let back = conj(norm(turn_of(&over)));
            with(
                p.local,
                norm(qmul(back, turn_of(&own))),
                rotate(back, place_of(&own) - place_of(&over)),
            )
        };
        if local.iter().all(|v| v.is_finite()) {
            core::ptr::write_volatile((buffer + p.entry * BONE) as *mut Bone, local);
        }
    }
}

/// The word of an entity's list of hidden parts, a bit each (its drawing data, their list, the
/// bits), and how many parts that list has.
unsafe fn hidden_parts(entity: usize) -> Option<(usize, usize)> {
    let list = get::<usize>(get::<usize>(entity + E_DRAWN)? + D_PARTS)?;
    let of_the_game = get::<usize>(list)? == viper_rt::link::game_base() + PARTS_VTABLE_RVA;
    let count = get::<u32>(list + P_COUNT)? as usize;
    let bits = get::<usize>(list + P_HIDDEN)?;
    (of_the_game && (1..=32).contains(&count) && bits % 4 == 0 && writable(bits, 4))
        .then_some((bits, count))
}

/// The bits of these parts, among `count`.
fn bits_of(parts: impl Iterator<Item = usize>, count: usize) -> u32 {
    parts
        .filter(|p| *p < count.min(32))
        .fold(0, |bits, p| bits | 1 << p)
}

/// (0.9.199) A launcher that takes a single grenade has it as a part of its own, and the game
/// hides that part while the gun is empty: every frame, so nothing is to be put back. It is drawn
/// all the same while the hand has it. Says whether it was hidden.
unsafe fn unhide(entity: usize, parts: &[Part]) -> bool {
    let Some((at, count)) = hidden_parts(entity) else {
        return false;
    };
    let ours = bits_of(parts.iter().filter_map(|p| p.of), count);
    let word = &*(at as *const AtomicU32);
    ours != 0 && word.load(Ordering::Relaxed) & ours != 0 && {
        word.fetch_and(!ours, Ordering::AcqRel);
        true
    }
}

/// Writes the magazine of `entity` where it is to be seen. `route`: 0 before the draw, 1 after,
/// 2 before its matrices are made.
unsafe fn put(entity: usize, route: usize) {
    let now = viper_rt::sys::now_us();
    STORE.with(|s| {
        let state = s.state;
        let slide = s.slide;
        let Some(which) = s.shown_gun() else {
            return;
        };
        let down = s.tip.filter(|v| v.0 == which).map(|v| v.1);
        let Some(g) = s.guns.get(which).filter(|g| g.entity == entity) else {
            return;
        };
        // The entity is the game's to replace: only the skeleton it still has is written.
        if skeleton_of(entity) != Some(g.skeleton)
            || !readable(g.skeleton, S_ACTIVE + 4)
            || rd::<u32>(g.skeleton + S_ACTIVE) as usize != g.active
        {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let buffer = rd::<usize>(g.skeleton);
        if !plausible(buffer) || !writable(buffer, 0x30 + 2 * g.active * BONE) {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        SHOWN_ON.store(g.skeleton, Ordering::Release);
        let objects = buffer + 0x30 + g.active * BONE;
        // The slide first: a round or a magazine may hang from it.
        let mut undone = false;
        if let Some((_, back, _)) = slide.filter(|v| v.0 == which) {
            for p in &g.slide {
                let mut b = p.object;
                b[4] -= back;
                let at = objects + p.entry * BONE;
                undone |= (place_of(&rd::<Bone>(at)) - place_of(&b)).length() > 0.002;
                core::ptr::write_volatile(at as *mut Bone, b);
            }
            put_locals(buffer, objects, &g.slide, back == 0.0);
        }
        // The barrels, then the rounds in them: only those the gun has, while it is open.
        let on_barrels = |b: Bone| match down {
            Some(deg) if deg > 0.0 => tip(b, tipped(deg), g.hinge),
            _ => b,
        };
        let open = down.is_some_and(|deg| deg > 0.0);
        if down.is_some() {
            for p in &g.barrels {
                let b = on_barrels(p.object);
                let at = objects + p.entry * BONE;
                undone |= (place_of(&rd::<Bone>(at)) - place_of(&b)).length() > 0.002;
                core::ptr::write_volatile(at as *mut Bone, b);
            }
            put_locals(buffer, objects, &g.barrels, !open);
            let clip = CLIP.load(Ordering::Relaxed) as usize;
            for (i, (parts, _)) in g.rounds.iter().enumerate() {
                if state.is_some_and(|st| st.round == i) {
                    continue;
                }
                for p in parts {
                    let mut b = on_barrels(p.object);
                    if open && i >= clip {
                        b[8..11].fill(0.0);
                    }
                    core::ptr::write_volatile((objects + p.entry * BONE) as *mut Bone, b);
                }
                put_locals(buffer, objects, parts, !open);
                if open && i >= clip {
                    // Not to be seen: a chamber with no round.
                    for p in parts {
                        let at = (buffer + p.entry * BONE) as *mut Bone;
                        let mut b = rd::<Bone>(at as usize);
                        b[8..11].fill(0.0);
                        core::ptr::write_volatile(at, b);
                    }
                }
            }
        }
        let Some(st) = state else {
            WRITES[route].fetch_add(1, Ordering::Relaxed);
            UNDONE[route].fetch_add(u32::from(undone), Ordering::Relaxed);
            return;
        };
        // (On barrels that tip, the round of the chamber it goes into.)
        let (parts, seat) = g
            .rounds
            .get(st.round)
            .filter(|_| g.info.hinge.is_some())
            .map_or((&g.parts, g.at), |r| (&r.0, r.1));
        let (q, to) = if st.out {
            (st.q, st.t)
        } else {
            let x = (now.saturating_sub(st.since_us) as f32 / IN_US as f32).min(1.0);
            (NO_TURN, seat - g.up * (g.travel * (1.0 - x)))
        };
        let home = !st.out && now.saturating_sub(st.since_us) >= IN_US;
        for p in parts {
            let b = if home {
                p.object
            } else {
                with(
                    p.object,
                    norm(qmul(q, turn_of(&p.object))),
                    to + rotate(q, place_of(&p.object) - seat),
                )
            };
            let b = if st.out { b } else { on_barrels(b) };
            let at = objects + p.entry * BONE;
            undone |= (place_of(&rd::<Bone>(at)) - place_of(&b)).length() > 0.002;
            core::ptr::write_volatile(at as *mut Bone, b);
        }
        put_locals(buffer, objects, parts, home && !open);
        if g.loose {
            SHOWN_PARTS.fetch_add(u32::from(unhide(entity, parts)), Ordering::Relaxed);
        }
        WRITES[route].fetch_add(1, Ordering::Relaxed);
        if undone {
            UNDONE[route].fetch_add(1, Ordering::Relaxed);
        }
    });
}

unsafe extern "system" fn draw_detour(data: usize, entity: usize, frame: u32, mask: u64) -> u64 {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    if entity != 0 {
        crate::offhand::drawn(entity);
    }
    let ours = entity != 0 && SHOWN.load(Ordering::Acquire) == entity;
    if ours {
        put(entity, 0);
    }
    let orig = DRAW.original();
    let r = if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, u32, u64) -> u64 =
            core::mem::transmute(orig);
        f(data, entity, frame, mask)
    } else {
        0
    };
    if ours {
        put(entity, 1);
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    r
}

/// Before a skeleton's matrices are made: the magazine where it goes, if it is that gun's.
unsafe fn before_skin(skeleton: usize) {
    if skeleton != 0 && SHOWN_ON.load(Ordering::Acquire) == skeleton {
        let entity = SHOWN.load(Ordering::Acquire);
        if entity != 0 {
            put(entity, 2);
        }
    }
}
unsafe extern "system" fn skin_detour(
    s: usize,
    out: usize,
    flags: u32,
    map: usize,
    n: u16,
    a: u8,
    b: u8,
) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    before_skin(s);
    let orig = SKIN.original();
    let r = if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, u32, usize, u16, u8, u8) -> usize =
            core::mem::transmute(orig);
        f(s, out, flags, map, n, a, b)
    } else {
        0
    };
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    r
}
unsafe extern "system" fn skin2_detour(out: usize, s: usize, map: usize, n: u32, a: u8) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    before_skin(s);
    let orig = SKIN2.original();
    let r = if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, u32, u8) -> usize =
            core::mem::transmute(orig);
        f(out, s, map, n, a)
    } else {
        0
    };
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    r
}
unsafe extern "system" fn reload_detour(task: usize, slot: i32) -> u8 {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let mine = ONLY_HAND.load(Ordering::Relaxed)
        && plausible(task)
        && crate::pose::is_player(rd::<usize>(task + TASK_PED))
        && crate::reload::is_on()
        && crate::action::on_foot()
        && crate::twohand::can_reload(viper_rt::sys::now_us());
    let orig = RELOAD.original();
    let r = if mine || orig == 0 {
        BLOCKED.fetch_add(1, Ordering::Relaxed);
        0
    } else {
        let f: unsafe extern "system" fn(usize, i32) -> u8 = core::mem::transmute(orig);
        f(task, slot)
    };
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    r
}

/// Puts both detours in (home thread). The text says how it went.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start() -> String {
    let word = |r: Result<&'static str, String>| match r {
        Ok(how) => String::from(how),
        Err(e) => format!("NOT in: {e}"),
    };
    format!(
        "draw detour: {}; reload detour: {}; skin detours: {}, {}; place detour: {}",
        word(DRAW.install(draw_detour as *const () as usize)),
        word(RELOAD.install(reload_detour as *const () as usize)),
        word(SKIN.install(skin_detour as *const () as usize)),
        word(SKIN2.install(skin2_detour as *const () as usize)),
        word(crate::offhand::start())
    )
}

/// On unload: the magazine back in the gun, the game's functions as they were.
pub fn unload() {
    let entity = STORE.with(|s| {
        if let Some(st) = s.state.as_mut() {
            (st.out, st.since_us) = (false, 0);
        }
        if let Some(v) = s.slide.as_mut() {
            v.1 = 0.0;
        }
        if let Some(v) = s.tip.as_mut() {
            v.1 = 0.0;
        }
        let i = s.shown_gun()?;
        s.guns.get(i).map(|g| g.entity)
    });
    if let Some(e) = entity.filter(|e| *e != 0 && SHOWN.load(Ordering::Acquire) == *e) {
        // SAFETY: the skeleton is checked before it is written.
        unsafe { put(e, 0) };
    }
    SHOWN.store(0, Ordering::Release);
    SHOWN_ON.store(0, Ordering::Release);
    DRAW.release();
    RELOAD.release();
    SKIN.release();
    SKIN2.release();
    crate::offhand::unload();
    let start = viper_rt::sys::now_us();
    while IN_FLIGHT.load(Ordering::Acquire) != 0
        && viper_rt::sys::now_us().saturating_sub(start) < 100_000
    {
        core::hint::spin_loop();
    }
}

/// Often on the home thread: the sounds of what the hand did.
pub fn sounds() {
    let [opened, shut] = crate::barrels::take_did();
    let bit = |yes: bool, e: u32| if yes { e } else { 0 };
    let e = EVENTS.swap(0, Ordering::Relaxed)
        | bit(crate::action::take_racked(), E_RACK)
        | bit(opened, E_OPEN)
        | bit(shut, E_SHUT);
    if e == 0 {
        return;
    }
    if TOLD.fetch_add(1, Ordering::Relaxed) < 400 {
        viper::log!(
            "vr magazine:{}{}{}{}{}{}",
            match (opened, shut) {
                (true, _) => " barrels opened",
                (_, true) => " barrels shut",
                _ => "",
            },
            if e & E_RACK != 0 {
                " slide or pump worked"
            } else {
                ""
            },
            if e & E_OUT != 0 {
                " out in the hand"
            } else {
                ""
            },
            if e & E_IN != 0 {
                " put in"
            } else if e & E_DROP != 0 {
                " the empty one falls"
            } else {
                ""
            },
            crate::twohand::reload_note(),
            note()
        );
    }
    if !SOUNDS.load(Ordering::Relaxed) {
        return;
    }
    let Some(weapon) = crate::pose::held_weapon(viper_rt::sys::now_us()) else {
        return;
    };
    let play = viper_rt::link::game_base() + SOUND_RVA;
    // SAFETY: the game's own call on the sound entity of a live weapon, on its home thread; the
    // code is checked to be the function's.
    unsafe {
        if get::<[u8; 8]>(play) != Some(SOUND_CODE)
            || get::<u8>(weapon + W_FLAGS).is_none_or(|f| f & 2 == 0)
        {
            return;
        }
        let f: unsafe extern "system" fn(usize, u64, usize, usize) -> u64 =
            core::mem::transmute(play);
        for (event, sound) in [
            (E_OUT, SND_OUT),
            (E_OUT, SND_TAKE),
            (E_DROP, SND_OUT),
            (E_TAKE, SND_TAKE),
            (E_IN, SND_IN),
            (E_IN, SND_SEAT),
            (E_RACK, SND_RACK),
            (E_OPEN, SND_OUT),
            (E_SHUT, SND_RACK),
        ] {
            if e & event != 0 {
                f(weapon + W_SOUND, sound, 0, 0);
            }
        }
    }
}

/// For the log.
pub fn note() -> String {
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        " | magazine (shown {}, sounds {}, only by hand {}): taken {} times, written {} before the draw ({} undone by the game) and {} after ({}) and {} before its matrices ({}), refused {}, hidden by the game {}; the game's own reload kept from starting {} times",
        if show_on() { "on" } else { "off" },
        if sounds_on() { "on" } else { "off" },
        if only_hand() { "on" } else { "off" },
        c(&OUTS), c(&WRITES[0]), c(&UNDONE[0]), c(&WRITES[1]), c(&UNDONE[1]), c(&WRITES[2]), c(&UNDONE[2]), c(&REFUSED), c(&SHOWN_PARTS), c(&BLOCKED)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) {
        assert!((a - b).length() < 1.0e-3, "{a:?} {b:?}");
    }

    #[test]
    fn a_line_from_a_muzzle_that_hangs_is_lifted_back() {
        let hinge = Vec3::new(0.16, 0.0, 0.015);
        let (muzzle, x) = (Vec3::new(0.70, 0.0, 0.05), Vec3::new(1.0, 0.0, 0.0));
        for deg in [5.0, 20.0, 32.0] {
            let q = tipped(deg);
            let (at, fwd) = (hinge + rotate(q, muzzle - hinge), rotate(q, x));
            assert!(fwd.z < 0.0);
            let back = lift(fwd).unwrap();
            near(hinge + rotate(back, at - hinge), muzzle);
            near(rotate(back, fwd), x);
        }
        // Along the gun already, or no way barrels hang: left as it is.
        assert!(lift(x).is_none());
        assert!(lift(Vec3::new(0.7, 0.0, 0.7)).is_none());
        assert!(lift(Vec3::new(0.0, 0.0, -1.0)).is_none());
        assert!(untip(0, x).is_none());
    }

    #[test]
    fn barrels_tip_their_muzzle_down_about_the_hinge() {
        let bone = |v: Vec3| {
            with(
                [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                NO_TURN,
                v,
            )
        };
        let chamber = Vec3::new(0.10, 0.012, 0.05);
        let hinge = hinge_at(None, chamber);
        near(hinge, Vec3::new(0.16, 0.0, 0.015));
        near(
            hinge_at(Some(Vec3::new(0.15, 0.01, 0.0)), chamber),
            Vec3::new(0.15, 0.0, 0.0),
        );
        // One that is nowhere near is another thing's.
        near(hinge_at(Some(Vec3::new(-0.2, 0.0, 0.0)), chamber), hinge);
        let q = tipped(32.0);
        let muzzle = place_of(&tip(bone(Vec3::new(0.70, 0.0, 0.05)), q, hinge));
        assert!(muzzle.z < -0.2 && muzzle.x > 0.55, "{muzzle:?}");
        // The breech comes up, and what is on the hinge stays.
        assert!(place_of(&tip(bone(chamber), q, hinge)).z > chamber.z + 0.02);
        near(place_of(&tip(bone(hinge), q, hinge)), hinge);
        // A shell put in along the barrel goes in along the tipped one.
        let ahead = rotate(q, Vec3::new(1.0, 0.0, 0.0));
        assert!(ahead.z < -0.5 && ahead.x > 0.8);
    }

    #[test]
    fn a_magazine_stands_out_above_the_thumb() {
        let up = unit(Vec3::new(0.29, 0.0, 0.957)).unwrap();
        let (q, t) = in_hand(up, 0.085, None);
        near(rotate(q, up), unit(Vec3::new(0.288, 0.958, 0.0)).unwrap());
        assert!(t.y > 0.05 && t.y < 0.10);
    }

    #[test]
    fn only_the_rounds_own_part_is_shown() {
        // The Boomer: all its bones of the round's own part, 5 of 7.
        assert_eq!(bits_of([5, 5, 5].into_iter(), 7), 0x20);
        assert_eq!(bits_of([3, 3, 5].into_iter(), 7), 0x28);
        assert_eq!(bits_of([7, 40].into_iter(), 7), 0);
    }
    #[test]
    fn the_guns_up_is_its_bones_y() {
        near(
            rotate(GUN_ON_BONE, Vec3::new(0.0, 0.0, 1.0)),
            Vec3::new(0.0, 1.0, 0.0),
        );
        near(
            rotate(GUN_ON_BONE, Vec3::new(0.0, 1.0, 0.0)),
            Vec3::new(0.0, 0.0, -1.0),
        );
    }

    #[test]
    fn the_hand_is_seen_from_the_gun() {
        // The gun along the ped's y, its up the ped's z; the hand 10 cm under it, thumb up.
        let gq = frame(Vec3::new(0.0, 1.0, 0.0), Vec3::new(-1.0, 0.0, 0.0));
        near(
            rotate(gq, Vec3::new(0.0, 0.0, 1.0)),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let gt = Vec3::new(0.1, 0.4, 1.3);
        let l = Left {
            at: gt - Vec3::new(0.0, 0.0, 0.1),
            along: Vec3::new(1.0, 0.0, 0.0),
            thumb: Vec3::new(0.0, 0.0, 1.0),
        };
        let (_, t) = on_gun(&l, gq, gt, (NO_TURN, Vec3::new(0.0, 0.0, 0.0))).unwrap();
        near(t, Vec3::new(0.0, 0.0, -0.1));
        // Its upright magazine stays upright on the gun.
        let up = Vec3::new(0.0, 0.0, 1.0);
        let (q, _) = on_gun(&l, gq, gt, in_hand(up, 0.1, None)).unwrap();
        assert!(rotate(q, up).z > 0.9);
    }

    #[test]
    fn a_gun_sits_on_the_hand_by_its_grip() {
        // The drawn weapon's place in the bone's axes, read in the game: a sniper, a bullpup.
        let far = |a: Vec3, b: Vec3| (a - b).length();
        assert!(
            far(
                on_bone(Vec3::new(-0.271, 0.0, -0.045)),
                Vec3::new(0.248, 0.0, 0.016)
            ) < 0.002
        );
        assert!(
            far(
                on_bone(Vec3::new(0.035, 0.0, -0.066)),
                Vec3::new(-0.056, 0.0, 0.036)
            ) < 0.005
        );
        assert_eq!(on_bone(Vec3::new(9.0, 9.0, 9.0)).length(), 0.0);
    }

    #[test]
    fn an_empty_one_falls_to_the_ground() {
        let gt = Vec3::new(0.1, 0.4, 0.4);
        let mut f = Fall {
            q: NO_TURN,
            at: gt,
            speed: Vec3::new(0.0, 0.0, -0.6),
            last_us: 1,
            down: false,
        };
        for i in 1..20u64 {
            f.step(i * 11_000);
        }
        assert!(!f.down && f.at.z < 0.2);
        near(f.on_gun(NO_TURN, gt).1, f.at - gt);
        for i in 20..80u64 {
            f.step(i * 11_000);
        }
        assert!(f.down);
        assert!(f.on_gun(NO_TURN, gt).1.z < -3.0);
    }
}
