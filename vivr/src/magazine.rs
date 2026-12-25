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

use crate::arsenal::Fingers;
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
/// Events waiting for the home thread.
const E_OUT: u32 = 1;
const E_IN: u32 = 2;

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

type Bone = [f32; 12];
type Q = [f32; 4];

static SHOW: AtomicBool = AtomicBool::new(true);
static SOUNDS: AtomicBool = AtomicBool::new(true);
static ONLY_HAND: AtomicBool = AtomicBool::new(false);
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
/// The entity whose magazine is written now (0: none), for the draw's detour.
static SHOWN: AtomicUsize = AtomicUsize::new(0);
/// How much of the magazine's finger pose the left hand has (f32 bits), and when it was told.
static FINGERS_W: AtomicU32 = AtomicU32::new(0);
static FINGERS_US: AtomicU64 = AtomicU64::new(0);
/// Counts for the log.
static WRITES: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static UNDONE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static REFUSED: AtomicU32 = AtomicU32::new(0);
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
    /// Where the magazine is on the gun, which way it goes in and how far it comes (m).
    at: Vec3,
    up: Vec3,
    travel: f32,
    short: bool,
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
}

struct Store {
    guns: Vec<Gun>,
    state: Option<State>,
    inserts: Option<u32>,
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
fn in_hand(up_on_gun: Vec3, travel: f32, short: bool) -> (Q, Vec3) {
    let up = unit(Vec3::new(0.288, 0.958, 0.0)).unwrap_or(Vec3::new(0.0, 1.0, 0.0));
    let along = if short { 0.085 } else { travel * 0.5 + 0.050 };
    let turn = qmul(
        frame(up, Vec3::new(0.0, 0.0, -1.0)),
        conj(frame(up_on_gun, Vec3::new(0.0, 1.0, 0.0))),
    );
    (norm(turn), Vec3::new(0.085, -0.005, 0.030) + up * along)
}

// --- Learning a gun's magazine (home thread) -------------------------------------------------------

unsafe fn get<T: Copy>(at: usize) -> Option<T> {
    // (Not `plausible`: that one also wants a pointer's alignment.)
    let ok = at >= 0x1_0000 && at >> 47 == 0 && readable(at, core::mem::size_of::<T>());
    ok.then(|| rd::<T>(at))
}

/// The skeleton an entity has now.
unsafe fn skeleton_of(entity: usize) -> Option<usize> {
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

/// Reads where the magazine's bones are in `entity`'s skeleton.
unsafe fn read_gun(hash: u32, entity: usize, short: bool) -> Result<Gun, &'static str> {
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
    let mags: Vec<usize> = all
        .iter()
        .filter(|n| n.name == "aap_mag")
        .map(|n| n.part)
        .collect();
    let own = |i: usize| {
        all.get(i)
            .is_some_and(|n| n.name == "wap_mag" || mags.contains(&n.part))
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
        if at.is_none() || all[i].name == "wap_mag" {
            at = Some(place_of(&object));
        }
        out.push(Part {
            entry: e,
            object,
            local,
            parent: parent(i).and_then(entry),
        });
    }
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
    Ok(Gun {
        hash,
        entity,
        skeleton,
        active,
        parts: out,
        at,
        up,
        travel: travel.clamp(0.055, 0.18),
        short,
    })
}

/// Ten times a second on the home thread: `hash` in the hand (0 none) with `clip` rounds, calm
/// for `calm_us` (nothing fired, loaded or drawn).
pub fn look(hash: u32, clip: u32, calm_us: u64) {
    static TRIED: AtomicU32 = AtomicU32::new(0);
    static TRIES: AtomicU32 = AtomicU32::new(0);
    let weapon = crate::pose::held_weapon(viper_rt::sys::now_us());
    let (Some(weapon), true) = (weapon, hash != 0) else {
        ROOM.store(false, Ordering::Relaxed);
        return;
    };
    // SAFETY: read only, every address checked.
    unsafe {
        let most = get::<i32>(weapon + W_MOST).unwrap_or(0);
        ROOM.store((clip as i64) < i64::from(most), Ordering::Relaxed);
        let Some(entity) = get::<usize>(weapon + W_ENTITY) else {
            return;
        };
        let Some(known) = crate::arsenal::of(hash).filter(|a| a.magazine) else {
            return;
        };
        let skeleton = skeleton_of(entity);
        let known_one =
            |g: &Gun| g.hash == hash && g.entity == entity && Some(g.skeleton) == skeleton;
        if STORE.with(|s| s.guns.iter().any(known_one)) || calm_us < 1_000_000 {
            return;
        }
        if TRIED.swap(hash, Ordering::Relaxed) != hash {
            TRIES.store(0, Ordering::Relaxed);
        }
        let n = TRIES.fetch_add(1, Ordering::Relaxed);
        if n > 100 {
            return;
        }
        match read_gun(hash, entity, known.short) {
            Ok(gun) => {
                viper::log!(
                    "vr magazine: {} ({hash:#010x}): {} bones of {}, at [{:.3}, {:.3}, {:.3}], goes in along [{:.2}, {:.2}, {:.2}] for {:.3} m",
                    known.name, gun.parts.len(), gun.active, gun.at.x, gun.at.y, gun.at.z, gun.up.x, gun.up.y, gun.up.z, gun.travel
                );
                TRIES.store(0, Ordering::Relaxed);
                let old = STORE.with(|s| {
                    // Never the one shown: the state counts on its place in the list.
                    if s.state.is_some() {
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
    let (events, w) = STORE.with(|s| {
        let mut events = 0;
        let put_in = s.inserts.is_some_and(|i| i != inserts);
        s.inserts = Some(inserts);
        if put_in {
            events |= E_IN;
        }
        let index = s
            .guns
            .iter()
            .position(|g| g.entity == entity && g.hash == hash && entity != 0);
        if let Some(mut st) = s.state {
            if st.out {
                let same = index == Some(st.gun);
                if same && carried && show && inserts == st.inserts {
                    // (Not seen in this call: it stays where it was.)
                    let to = s.guns.get(st.gun).zip(left).zip(gun);
                    if let Some((q, t)) = to.and_then(|((g, l), (gq, gt))| {
                        on_gun(&l, gq, gt, in_hand(g.up, g.travel, g.short))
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
                SHOWN.store(0, Ordering::Release);
                SHOWN_ON.store(0, Ordering::Release);
            }
        }
        // (While the last one is kept at home a new one of the same gun may come.)
        let free = s.state.is_none_or(|st| !st.out && Some(st.gun) == index);
        if let (true, true, Some(i), Some(l), Some((gq, gt))) =
            (free && !put_in, carried && show, index, left, gun)
        {
            let g = &s.guns[i];
            if let Some((q, t)) = on_gun(&l, gq, gt, in_hand(g.up, g.travel, g.short)) {
                s.state = Some(State {
                    gun: i,
                    out: true,
                    q,
                    t,
                    since_us: now,
                    inserts,
                });
                SHOWN.store(g.entity, Ordering::Release);
                OUTS.fetch_add(1, Ordering::Relaxed);
                events |= E_OUT;
            }
        }
        (events, s.state.is_some_and(|st| st.out))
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

/// Writes the magazine of `entity` where it is to be seen. `route`: 0 before the draw, 1 after,
/// 2 before its matrices are made.
unsafe fn put(entity: usize, route: usize) {
    let now = viper_rt::sys::now_us();
    STORE.with(|s| {
        let Some(st) = s.state else { return };
        let Some(g) = s.guns.get(st.gun).filter(|g| g.entity == entity) else {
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
        let (q, to) = if st.out {
            (st.q, st.t)
        } else {
            let x = (now.saturating_sub(st.since_us) as f32 / IN_US as f32).min(1.0);
            (NO_TURN, g.at - g.up * (g.travel * (1.0 - x)))
        };
        let home = !st.out && now.saturating_sub(st.since_us) >= IN_US;
        let mut undone = false;
        for p in &g.parts {
            let b = if home {
                p.object
            } else {
                with(
                    p.object,
                    norm(qmul(q, turn_of(&p.object))),
                    to + rotate(q, place_of(&p.object) - g.at),
                )
            };
            let at = objects + p.entry * BONE;
            undone |= (place_of(&rd::<Bone>(at)) - place_of(&b)).length() > 0.002;
            core::ptr::write_volatile(at as *mut Bone, b);
        }
        // The same below the parents, from which the game works the ones above out again.
        for p in &g.parts {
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
        let st = s.state.as_mut()?;
        (st.out, st.since_us) = (false, 0);
        s.guns.get(st.gun).map(|g| g.entity)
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
    let e = EVENTS.swap(0, Ordering::Relaxed);
    if e == 0 {
        return;
    }
    if TOLD.fetch_add(1, Ordering::Relaxed) < 40 {
        viper::log!(
            "vr magazine:{}{}{}{}",
            if e & E_OUT != 0 {
                " out in the hand"
            } else {
                ""
            },
            if e & E_IN != 0 { " put in" } else { "" },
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
            (E_IN, SND_IN),
            (E_IN, SND_SEAT),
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
        " | magazine (shown {}, sounds {}, only by hand {}): taken {} times, written {} before the draw ({} undone by the game) and {} after ({}) and {} before its matrices ({}), refused {}; the game's own reload kept from starting {} times",
        if show_on() { "on" } else { "off" },
        if sounds_on() { "on" } else { "off" },
        if only_hand() { "on" } else { "off" },
        c(&OUTS), c(&WRITES[0]), c(&UNDONE[0]), c(&WRITES[1]), c(&UNDONE[1]), c(&WRITES[2]), c(&UNDONE[2]), c(&REFUSED), c(&BLOCKED)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) {
        assert!((a - b).length() < 1.0e-3, "{a:?} {b:?}");
    }

    #[test]
    fn a_magazine_stands_out_above_the_thumb() {
        let up = unit(Vec3::new(0.29, 0.0, 0.957)).unwrap();
        let (q, t) = in_hand(up, 0.10, true);
        near(rotate(q, up), unit(Vec3::new(0.288, 0.958, 0.0)).unwrap());
        assert!(t.y > 0.05 && t.y < 0.10);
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
        let (q, _) = on_gun(&l, gq, gt, in_hand(up, 0.1, false)).unwrap();
        assert!(rotate(q, up).z > 0.9);
    }
}
