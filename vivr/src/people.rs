//! The people round the player, as far as a hand is concerned: where the parts of their bodies are
//! drawn, and a push at one of them. For strike.rs, limp.rs and bump.rs.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/people.rs` and `limp.rs`: which joints make the parts and how thick those
//! are, how a person is told from an animal (fingers), that who lies or sits low of their own will
//! is left alone, where a hand takes hold of who lies there, how a body is made limp and which part
//! of it a push goes to. The place of the
//! bones and the way to the physics come there from dariulone's VI-vr-port and from VIper (both
//! GPL-3.0-or-later). Changes: rewritten for this mod (`no_std`, VIper's commands, this mod's way
//! to the skeleton and the bones' names as numbers); who sits in a vehicle is left out, and who a
//! mission put there is told apart.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use viper::{EntityKind, Game, Result};
use viper_rt::command::{self as raw, Args};
use viper_rt::engine;
use viper_rt::layout::game::{self as g, native_mesh as nm};
use viper_rt::math::Vec3;

use crate::grab::handle;
use crate::magazine::{get, skeleton_of};

/// How near they are looked for (m) and how many at most.
const AROUND: f32 = 2.2;
const MOST: usize = 4;

pub const JOINTS: usize = 15;
/// The joints asked for (their names' hashes, as the game's bone table has them).
const NAMES: [u32; JOINTS] = [
    nm::BONE_PELVIS,
    nm::BONE_NECK0,
    nm::BONE_HEAD,
    nm::BONE_L_UPPER_ARM,
    nm::BONE_L_FOREARM,
    nm::BONE_L_HAND,
    nm::BONE_R_UPPER_ARM,
    nm::BONE_R_FOREARM,
    nm::BONE_R_HAND,
    nm::BONE_L_THIGH,
    nm::BONE_L_CALF,
    nm::BONE_L_FOOT,
    nm::BONE_R_THIGH,
    nm::BONE_R_CALF,
    nm::BONE_R_FOOT,
];
/// `SKEL_L_Finger30` (joaat of the lower-case name, as all of the above): people have it, the game's
/// animals do not, whose wings and legs have a person's names.
const FINGER: u32 = 0x9807_2D43;

/// The parts of a body: from which joint to which, and how thick (m).
pub const PARTS: [(usize, usize, f32); 10] = [
    (0, 1, 0.17),
    (1, 2, 0.08),
    (3, 4, 0.08),
    (4, 5, 0.08),
    (6, 7, 0.08),
    (7, 8, 0.08),
    (9, 10, 0.08),
    (10, 11, 0.08),
    (12, 13, 0.08),
    (13, 14, 0.08),
];
pub const TORSO: usize = 0;
pub const HEAD: usize = 1;
/// How far the head goes on above its joint (m).
const SKULL: f32 = 0.13;
/// A palm this near to who lies there can take hold of them (m, from the skin): a player on a chair
/// does not reach the ground. Above them distances count this much, for the same reason.
const REACH: f32 = 0.36;
const STOOP: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Who {
    pub ptr: usize,
    pub slot: u32,
}

impl Who {
    pub fn alive(self) -> bool {
        engine::Pool::Peds.slot_of(self.ptr) == Some(self.slot)
    }
}

/// Somebody near: where their joints are drawn now (world).
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub who: Who,
    /// Knocked out, dying or dead.
    pub lies: bool,
    /// A mission or another of the game's scripts has them, not the street.
    pub story: bool,
    pub joints: [Option<Vec3>; JOINTS],
}

/// The point of the line between two points nearest to `p`, and how far `p` is from it.
fn on_line(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.dot(along).max(1.0e-6)).clamp(0.0, 1.0);
    a + along * t
}
fn from_line(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    (p - on_line(p, a, b)).length()
}

impl Body {
    /// `at`: their own point, `player`: the player's (both a metre over the ground they stand on).
    /// Nobody for who lies on the player's shoulder, or low on the ground of their own will. `held`:
    /// they hang from a hand, wherever that is.
    fn new(
        who: Who,
        joints: [Option<Vec3>; JOINTS],
        at: Vec3,
        player: Vec3,
        lies: bool,
        held: bool,
    ) -> Option<Self> {
        let off = at - player;
        let carried = !held
            && libm::sqrtf(off.x * off.x + off.y * off.y) < 0.5
            && (0.35..0.95).contains(&off.z);
        // Who sits there has the head well above the hips.
        let low = !lies
            && matches!((joints[0], joints[2]), (Some(hips), Some(head))
                if hips.z < player.z - 0.5 && head.z - hips.z < 0.35);
        (!carried && !low).then_some(Self {
            who,
            lies,
            story: false,
            joints,
        })
    }

    /// The part of them that something this thick at `p` is in. The head first: its neck goes
    /// down into the body.
    pub fn touched(&self, p: Vec3, big: f32) -> Option<usize> {
        let far = |k: usize| {
            let (a, b, thick) = PARTS[k];
            let (a, mut b) = (self.joints[a]?, self.joints[b]?);
            if k == HEAD {
                let up = b - a;
                b = b + up * (SKULL / up.length().max(0.01));
            }
            Some(from_line(p, a, b) - thick - big)
        };
        [HEAD, TORSO]
            .into_iter()
            .chain(2..PARTS.len())
            .find(|&k| far(k).is_some_and(|d| d <= 0.0))
    }

    /// Where on who lies there a palm takes hold of them, if it is near enough, and how far that is.
    pub fn hold(&self, palm: Vec3) -> Option<(f32, Vec3)> {
        let from = match self.joints[0] {
            Some(hips) if palm.z > hips.z => {
                Vec3::new(palm.x, palm.y, hips.z + (palm.z - hips.z) * STOOP)
            }
            _ => palm,
        };
        let mut best: Option<(f32, Vec3)> = None;
        for &(a, b, thick) in &PARTS {
            let (Some(a), Some(b)) = (self.joints[a], self.joints[b]) else {
                continue;
            };
            let d = from_line(from, a, b) - thick;
            if d.is_finite() && d <= REACH && best.is_none_or(|x| d < x.0) {
                best = Some((d, on_line(from, a, b)));
            }
        }
        best
    }
}

/// Which bones the joints are in the skeletons seen, by the data those share; `None`: an animal.
pub struct Names(Vec<(usize, Option<[u16; JOINTS]>)>);

/// Knocked out, dying or dead.
///
/// # Safety
/// A live ped.
pub unsafe fn is_out(ped: usize) -> bool {
    engine::death_state(ped) != g::death_state::ALIVE
}

/// A bone the skeleton does not have.
const NO_BONE: u16 = u16::MAX;

impl Names {
    pub const NEW: Self = Self(Vec::new());

    /// # Safety
    /// `skel` is a live skeleton.
    unsafe fn of(&mut self, skel: usize) -> Option<[u16; JOINTS]> {
        let data = get::<usize>(skel + nm::SKEL_DATA_ARRAY)?;
        if let Some(k) = self.0.iter().find(|k| k.0 == data) {
            return k.1;
        }
        type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
        let index: BoneIndex = core::mem::transmute::<usize, BoneIndex>(viper_rt::link::game_addr(
            g::SKEL_CONVERT_BONE_ID_TO_IDX.rva,
        ));
        let find = |id: u32| {
            let mut i = -1i32;
            (index(skel, id, &mut i) && (0..1024).contains(&i)).then_some(i as u16)
        };
        let found = find(FINGER).map(|_| NAMES.map(|id| find(id).unwrap_or(NO_BONE)));
        if self.0.len() >= 64 {
            self.0.clear();
        }
        self.0.push((data, found));
        found
    }

    /// Where the joints of a person are drawn (world); `None`: an animal, or not as expected.
    ///
    /// # Safety
    /// `ped` is a live ped, on the home thread.
    unsafe fn joints(&mut self, ped: usize) -> Option<[Option<Vec3>; JOINTS]> {
        let skel = skeleton_of(ped)?;
        let [buffer, root] = get::<[usize; 2]>(skel + nm::SKEL_BUFFER)?;
        let [primary, _, active] = get::<[u32; 3]>(skel + nm::SKEL_PRIMARY_BONES)?;
        // (The skeleton hangs from the ped's own matrix, 0x40 in it.)
        if root != ped + 0x40 || !(1..4096).contains(&primary) || !(1..4096).contains(&active) {
            return None;
        }
        let bones = self.of(skel)?;
        // The buffer: every drawn bone below its parent, the root, every drawn bone below the root,
        // and which of them each bone is (i16, -1: not drawn).
        let (n, size) = (active as usize, nm::TRANSFORM_V_SIZE);
        let first = buffer.checked_add((n + 1) * size)?;
        let places = first + n * size;
        let (at, [r, f, u]) = (engine::position(ped), engine::basis(ped));
        Some(bones.map(|b| {
            if u32::from(b) >= primary {
                return None;
            }
            let slot = usize::try_from(get::<i16>(places + 2 * usize::from(b))?).ok()?;
            if slot >= n {
                return None;
            }
            // (A turn, then the place.)
            let [x, y, z] = get::<[f32; 3]>(first + slot * size + 16)?;
            let p = Vec3::new(x, y, z);
            (p.is_finite() && p.length() < 4.0).then(|| at + r * p.x + f * p.y + u * p.z)
        }))
    }

    /// Whether it is a person.
    ///
    /// # Safety
    /// As [`Names::joints`].
    pub unsafe fn person(&mut self, ped: usize) -> bool {
        skeleton_of(ped).and_then(|s| self.of(s)).is_some()
    }

    /// Who is near the player, the nearest first (nobody in a vehicle). `held`: who hangs from a
    /// hand.
    pub fn around(
        &mut self,
        game: &Game<'_>,
        player: usize,
        held: &[Who],
        out: &mut Vec<Body>,
    ) -> Result<()> {
        out.clear();
        // SAFETY: the live player's ped.
        let feet = unsafe { engine::position(player) };
        for e in game.entities_near(EntityKind::Ped, feet, AROUND)? {
            if out.len() >= MOST {
                break;
            }
            let who = Who {
                ptr: e.address(),
                slot: e.slot(),
            };
            if who.ptr == player || !who.alive() {
                continue;
            }
            // SAFETY: a live ped, on the home thread.
            unsafe {
                if engine::ped_vehicle(who.ptr).is_some() {
                    continue;
                }
                let (lies, held) = (is_out(who.ptr), held.contains(&who));
                if let Some(j) = self.joints(who.ptr) {
                    let body = Body::new(who, j, engine::position(who.ptr), feet, lies, held);
                    out.extend(body.map(|b| Body {
                        story: !engine::is_ambient(who.ptr),
                        ..b
                    }));
                }
            }
        }
        Ok(())
    }
}

/// The bones' places of the people whose head is asked for ([`head_of`]).
struct Heads(core::cell::UnsafeCell<Names>);
// SAFETY: only the home thread is here, one call at a time.
unsafe impl Sync for Heads {}
static HEADS: Heads = Heads(core::cell::UnsafeCell::new(Names::NEW));

/// Where somebody's head is drawn (world), in a vehicle too; where its joint is not as expected,
/// about where it would be.
///
/// # Safety
/// `ped` is a live ped, on the home thread.
pub unsafe fn head_of(ped: usize) -> Vec3 {
    let names = &mut *HEADS.0.get();
    names
        .joints(ped)
        .and_then(|j| j[2])
        .unwrap_or_else(|| engine::position(ped) + Vec3::new(0.0, 0.0, 0.62))
}

// --- A push ----------------------------------------------------------------------------------------

/// (1.0.2.1) `fn(u32 ped number) -> usize`: the component of a ped that has its limp body, and
/// `fn(that, f32 time)`: makes it the one that counts. As larp-vr's `limp.rs` has them, with their
/// first bytes.
const LIMP_OF: (usize, [u8; 8]) = (
    0x050F_21C0,
    [0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D],
);
const GO_LIMP: (usize, [u8; 8]) = (
    0x01C5_4CA0,
    [0x56, 0x57, 0x48, 0x83, 0xEC, 0x78, 0xC5, 0xF8],
);
/// In that component: the limp body. In an entity: the body that counts now.
const L_BODY: usize = 0x28;
const E_BODY: usize = 0x38;

fn there(f: (usize, [u8; 8])) -> Option<usize> {
    let at = viper_rt::link::game_base() + f.0;
    // SAFETY: only read, where it can be.
    (unsafe { get::<[u8; 8]>(at) } == Some(f.1)).then_some(at)
}

/// The functions that make somebody limp are where they were (looked at once).
pub fn can_limp() -> bool {
    static KNOWN: AtomicU32 = AtomicU32::new(0);
    if KNOWN.load(Ordering::Relaxed) == 0 {
        let ok = there(LIMP_OF).is_some() && there(GO_LIMP).is_some();
        KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
        if !ok {
            viper::log!("vr people: the game's limp bodies are not where they were: none is moved");
        }
    }
    KNOWN.load(Ordering::Relaxed) == 1
}

/// Makes sure somebody's body is limp: what they do about it is the game's (they find their feet
/// again, or fall). Whether it became so only now; `None`: it is not.
///
/// # Safety
/// A live ped, on the home thread.
pub unsafe fn go_limp(ped: usize) -> Option<bool> {
    let (of, go) = (there(LIMP_OF)?, there(GO_LIMP)?);
    // (Some may not fall: the game says which.)
    if engine::ragdoll_blocked(ped) != Some(false) {
        return None;
    }
    let of: extern "C" fn(u32) -> usize = core::mem::transmute(of);
    let go: extern "C" fn(usize, f32) = core::mem::transmute(go);
    let c = of(engine::entity_id(ped));
    let body = get::<usize>(c.wrapping_add(L_BODY)).filter(|b| *b >= 0x1_0000)?;
    let limp = || get::<usize>(ped + E_BODY) == Some(body);
    if limp() {
        return Some(false);
    }
    go(c, 0.0);
    limp().then_some(true)
}

/// The parts of a limp body: how many, and their matrices, 64 bytes each, in the ped's axes.
///
/// # Safety
/// As [`go_limp`].
unsafe fn parts(ped: usize) -> Option<(u32, usize)> {
    // (larp-vr, `limp.rs`, `parts`: the body, its shape, of kind 6 (many parts), and those.)
    let shape = get::<usize>(get::<usize>(get::<usize>(ped + E_BODY)? + 8)? + 0x20)?;
    let (kind, count) = (get::<u8>(shape + 0x10)?, get::<u16>(shape + 0x9A)?);
    if kind != 6 || !(1..=64).contains(&count) {
        return None;
    }
    Some((u32::from(count), get::<usize>(shape + 0x78)?))
}

/// Where a part of a limp body is, and its axes (world).
///
/// # Safety
/// As [`go_limp`].
pub unsafe fn part(ped: usize, which: u32) -> Option<(Vec3, [Vec3; 3])> {
    let (count, table) = parts(ped)?;
    if which >= count {
        return None;
    }
    let m = get::<[[f32; 4]; 4]>(table + which as usize * 64)?;
    let (own, [r, f, u]) = (engine::position(ped), engine::basis(ped));
    let out = |k: usize| r * m[k][0] + f * m[k][1] + u * m[k][2];
    let (at, axes) = (own + out(3), [out(0), out(1), out(2)]);
    (at.is_finite() && axes.iter().all(|a| a.is_finite())).then_some((at, axes))
}

/// The part of a limp body nearest to `at` (world), and where it is.
///
/// # Safety
/// As [`go_limp`].
pub unsafe fn nearest_part(ped: usize, at: Vec3) -> Option<(u32, Vec3)> {
    let (count, table) = parts(ped)?;
    let (own, [r, f, u]) = (engine::position(ped), engine::basis(ped));
    let mut best: Option<(f32, u32, Vec3)> = None;
    for i in 0..count {
        let [x, y, z] = get::<[f32; 3]>(table + i as usize * 64 + 48)?;
        let p = own + r * x + f * y + u * z;
        let d = (p - at).length();
        if d.is_finite() && best.is_none_or(|b| d < b.0) {
            best = Some((d, i, p));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// The most one push may be (N s).
const MOST_PUSH: f32 = 400.0;

/// Pushes a part of a limp body at a place on it (world) with this much (N s). Whether it did.
///
/// # Safety
/// As [`go_limp`].
pub unsafe fn push_part(ped: usize, part: u32, at: Vec3, give: Vec3) -> bool {
    if !give.is_finite() || give.length() > MOST_PUSH || !at.is_finite() {
        return false;
    }
    let mut a = Args::new();
    // (entity, 1: an impulse, how much, where from the entity's own point (world axes), the part,
    // five switches)
    a.handle(handle(ped))
        .u32(1)
        .vec3(give)
        .vec3(at - engine::position(ped))
        .u32(part);
    a.bool(false)
        .bool(false)
        .bool(false)
        .bool(false)
        .bool(false);
    raw::call(&g::APPLY_FORCE_TO_ENTITY, &a, 0);
    true
}

/// Pushes somebody at a place on them (world) with this much (N s). Whether it did.
///
/// # Safety
/// A live ped, on the home thread.
pub unsafe fn shove(ped: usize, at: Vec3, give: Vec3) -> bool {
    if !give.is_finite() || give.length() > MOST_PUSH || !at.is_finite() || go_limp(ped).is_none() {
        return false;
    }
    nearest_part(ped, at).is_some_and(|(part, _)| push_part(ped, part, at, give))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const NOBODY: Who = Who { ptr: 1, slot: 1 };
    const PLAYER: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    fn with(hips: Vec3, neck: Vec3, head: Vec3, lies: bool) -> Option<Body> {
        let mut j = [None; JOINTS];
        (j[0], j[1], j[2]) = (Some(hips), Some(neck), Some(head));
        Body::new(NOBODY, j, hips, PLAYER, lies, false)
    }

    /// Somebody upright a metre ahead of the player (who stands at 0, 0, 1).
    pub fn somebody() -> Body {
        let at = |z: f32| Vec3::new(0.0, 1.0, z);
        with(at(1.0), at(1.5), at(1.6), false).unwrap()
    }

    #[test]
    fn the_head_the_body_and_the_air() {
        let b = somebody();
        let at = |y: f32, z: f32| b.touched(Vec3::new(0.0, y, z), 0.05);
        assert_eq!(at(0.85, 1.25), Some(TORSO));
        assert_eq!(at(0.92, 1.68), Some(HEAD));
        // Over the head, and short of them.
        assert_eq!(at(1.0, 1.95), None);
        assert_eq!(at(0.6, 1.25), None);
    }

    #[test]
    fn who_is_on_the_shoulder_or_lies_there_on_purpose_is_let_be() {
        let flat = |z: f32, lies: bool| {
            with(
                Vec3::new(0.0, 1.0, z),
                Vec3::new(0.5, 1.0, z),
                Vec3::new(0.6, 1.0, z),
                lies,
            )
        };
        assert!(flat(0.2, false).is_none());
        assert!(flat(0.2, true).is_some());
        // Sitting: the head is well above the hips.
        let hips = Vec3::new(0.0, 1.0, 0.45);
        assert!(with(
            hips,
            hips + Vec3::new(0.0, 0.0, 0.5),
            hips + Vec3::new(0.0, 0.0, 0.6),
            false
        )
        .is_some());
        let up = Vec3::new(0.1, 0.0, 1.6);
        assert!(with(up, up, up, true).is_none());
    }

    #[test]
    fn a_palm_over_who_lies_there_takes_hold_of_them() {
        let at = |x: f32| Vec3::new(x, 1.0, 0.15);
        let b = with(at(0.0), at(0.5), at(0.6), true).unwrap();
        // An arm hanging down by who stands over them, without stooping.
        let (_, on) = b.hold(Vec3::new(0.2, 1.1, 0.85)).unwrap();
        assert!((on - at(0.2)).length() < 1.0e-3);
        // Beside them, and with the arm bent.
        assert!(b.hold(Vec3::new(0.2, 1.7, 0.85)).is_none());
        assert!(b.hold(Vec3::new(0.2, 1.1, 1.6)).is_none());
    }

    #[test]
    fn who_hangs_from_a_hand_is_not_on_the_shoulder() {
        let at = Vec3::new(0.1, 0.0, 1.6);
        let j = [Some(at); JOINTS];
        assert!(Body::new(NOBODY, j, at, PLAYER, true, false).is_none());
        assert!(Body::new(NOBODY, j, at, PLAYER, true, true).is_some());
    }
}
