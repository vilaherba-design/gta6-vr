//! The people round the player, as far as a hand is concerned: where the parts of their bodies are
//! drawn, and a push at one of them. For strike.rs.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/people.rs` and `limp.rs`: which joints make the parts and how thick those
//! are, how a person is told from an animal (fingers), that who lies or sits low of their own will
//! is left alone, how a body is made limp and which part of it a push goes to. The place of the
//! bones and the way to the physics come there from dariulone's VI-vr-port and from VIper (both
//! GPL-3.0-or-later). Changes: rewritten for this mod (`no_std`, VIper's commands, this mod's way
//! to the skeleton and the bones' names as numbers); who sits in a vehicle is left out, and who a
//! mission put there is told apart.

use alloc::vec::Vec;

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

/// How far `p` is from the line between two points.
fn from_line(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.dot(along).max(1.0e-6)).clamp(0.0, 1.0);
    (p - (a + along * t)).length()
}

impl Body {
    /// `at`: their own point, `player`: the player's (both a metre over the ground they stand on).
    /// Nobody for who lies on the player's shoulder, or low on the ground of their own will.
    fn new(
        who: Who,
        joints: [Option<Vec3>; JOINTS],
        at: Vec3,
        player: Vec3,
        lies: bool,
    ) -> Option<Self> {
        let off = at - player;
        let carried =
            libm::sqrtf(off.x * off.x + off.y * off.y) < 0.5 && (0.35..0.95).contains(&off.z);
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
}

/// Which bones the joints are in the skeletons seen, by the data those share; `None`: an animal.
pub struct Names(Vec<(usize, Option<[u16; JOINTS]>)>);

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

    /// Who is near the player, the nearest first (nobody in a vehicle).
    pub fn around(&mut self, game: &Game<'_>, player: usize, out: &mut Vec<Body>) -> Result<()> {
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
                let lies = engine::death_state(who.ptr) != g::death_state::ALIVE;
                if let Some(j) = self.joints(who.ptr) {
                    let body = Body::new(who, j, engine::position(who.ptr), feet, lies);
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

/// Makes sure somebody's body is limp: what they do about it is the game's (they find their feet
/// again, or fall).
///
/// # Safety
/// A live ped, on the home thread.
unsafe fn go_limp(ped: usize) -> bool {
    let (Some(of), Some(go)) = (there(LIMP_OF), there(GO_LIMP)) else {
        return false;
    };
    // (Some may not fall: the game says which.)
    if engine::ragdoll_blocked(ped) != Some(false) {
        return false;
    }
    let of: extern "C" fn(u32) -> usize = core::mem::transmute(of);
    let go: extern "C" fn(usize, f32) = core::mem::transmute(go);
    let c = of(engine::entity_id(ped));
    let Some(body) = get::<usize>(c.wrapping_add(L_BODY)).filter(|b| *b >= 0x1_0000) else {
        return false;
    };
    let limp = || get::<usize>(ped + E_BODY) == Some(body);
    if !limp() {
        go(c, 0.0);
    }
    limp()
}

/// The part of a limp body nearest to `at` (world).
///
/// # Safety
/// As [`go_limp`].
unsafe fn nearest_part(ped: usize, at: Vec3) -> Option<u32> {
    // (larp-vr, `limp.rs`, `parts`: the body, its shape, of kind 6 (many parts), how many and their
    // matrices, 64 bytes each, in the ped's axes.)
    let shape = get::<usize>(get::<usize>(get::<usize>(ped + E_BODY)? + 8)? + 0x20)?;
    let (kind, count) = (get::<u8>(shape + 0x10)?, get::<u16>(shape + 0x9A)?);
    if kind != 6 || !(1..=64).contains(&count) {
        return None;
    }
    let table = get::<usize>(shape + 0x78)?;
    let (own, [r, f, u]) = (engine::position(ped), engine::basis(ped));
    let mut best: Option<(f32, u32)> = None;
    for i in 0..u32::from(count) {
        let [x, y, z] = get::<[f32; 3]>(table + i as usize * 64 + 48)?;
        let d = (own + r * x + f * y + u * z - at).length();
        if d.is_finite() && best.is_none_or(|b| d < b.0) {
            best = Some((d, i));
        }
    }
    best.map(|b| b.1)
}

/// Pushes somebody at a place on them (world) with this much (N s). Whether it did.
///
/// # Safety
/// A live ped, on the home thread.
pub unsafe fn shove(ped: usize, at: Vec3, give: Vec3) -> bool {
    if !give.is_finite() || give.length() > 400.0 || !at.is_finite() || !go_limp(ped) {
        return false;
    }
    let Some(part) = nearest_part(ped, at) else {
        return false;
    };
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

#[cfg(test)]
pub mod tests {
    use super::*;

    const NOBODY: Who = Who { ptr: 1, slot: 1 };
    const PLAYER: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    fn with(hips: Vec3, neck: Vec3, head: Vec3, lies: bool) -> Option<Body> {
        let mut j = [None; JOINTS];
        (j[0], j[1], j[2]) = (Some(hips), Some(neck), Some(head));
        Body::new(NOBODY, j, hips, PLAYER, lies)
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
}
