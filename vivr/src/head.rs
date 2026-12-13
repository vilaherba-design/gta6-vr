//! Where the player's head is: the camera rides on it, so the body may be shown without the camera
//! ending up inside it, or the head in front of it, when an animation bends the body.
//!
//! The game keeps each bone of a ped's skeleton (`CPED_GET_SKELETON`, verified by VIper's patcher)
//! as a transform relative to its parent bone: a rotation (quaternion x, y, z, w), a position and a
//! scale, 0x30 bytes each, in the buffer at the skeleton's start (seen in the game, v0.4's log).
//! The head's place on the body is found by walking from the head up to the root through the
//! parents (the skeleton data's parent table) and adding the transforms up. Where the skeleton data
//! and its parent table are is not documented either: the likely places are tried, and one is only
//! used when its bone ids say head and pelvis at the indices the game gives for them
//! (`SKEL_CONVERT_BONE_ID_TO_IDX`). The result must also look like a body standing up, sample after
//! sample, before the camera uses it. Until then (or if it never does) the camera keeps the fixed
//! offset of the settings, and the log says what was read.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::{self as g, native_mesh as nm};
use viper_rt::link::game_addr;
use viper_rt::math::Vec3;

/// A bone's transform relative to its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform {
    pub q: [f32; 4],
    pub t: Vec3,
}

impl Xform {
    pub const IDENTITY: Xform = Xform {
        q: [0.0, 0.0, 0.0, 1.0],
        t: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };

    /// `self` (the parent's place) followed by `child` (relative to the parent).
    pub fn then(self, child: Xform) -> Xform {
        Xform {
            q: qmul(self.q, child.q),
            t: self.t + rotate(self.q, child.t),
        }
    }
}

pub fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub fn rotate(q: [f32; 4], v: Vec3) -> Vec3 {
    // v + 2w (u x v) + 2 u x (u x v), u = (x, y, z)
    let u = Vec3::new(q[0], q[1], q[2]);
    let cross = |a: Vec3, b: Vec3| {
        Vec3::new(
            a.y * b.z - a.z * b.y,
            a.z * b.x - a.x * b.z,
            a.x * b.y - a.y * b.x,
        )
    };
    let c = cross(u, v);
    v + c * (2.0 * q[3]) + cross(u, c) * 2.0
}

fn normalized(q: [f32; 4]) -> Option<[f32; 4]> {
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    (n.is_finite() && (0.5..1.5).contains(&n)).then(|| q.map(|v| v / n))
}

/// Whether `head` and `pelvis` (ped axes, from the ped's origin) look like a body standing up:
/// the pelvis near the origin, the head above it at a body's distance, over it or leaning
/// forward (a rider over a bike's bars: head 0.55 m ahead of the pelvis and only 0.1 m above).
pub fn standing(head: Vec3, pelvis: Vec3) -> bool {
    let d = head - pelvis;
    head.is_finite()
        && pelvis.is_finite()
        && pelvis.length() < 0.7
        && (0.35..0.95).contains(&d.length())
        && (0.05..1.0).contains(&d.z)
        && d.x.abs() < 0.5
        && (-0.5..0.85).contains(&d.y)
        && head.length() < 1.3
}

/// The chain from a bone up to (not including) the root, bone first.
pub fn chain(bone: usize, parent: impl Fn(usize) -> Option<i32>) -> Option<Vec<usize>> {
    chain_and_root(bone, parent).map(|(c, _)| c)
}

/// [`chain`], and the root's index.
pub fn chain_and_root(
    bone: usize,
    parent: impl Fn(usize) -> Option<i32>,
) -> Option<(Vec<usize>, usize)> {
    let mut out = Vec::new();
    let mut i = bone;
    for _ in 0..64 {
        let p = parent(i)?;
        if p < 0 {
            // `i` is the root: its transform is added (or not) by the caller.
            return Some((out, i));
        }
        out.push(i);
        if p as usize == i {
            return None;
        }
        i = p as usize;
    }
    None
}

/// The bone at the end of `path` (bone first, as [`chain`] gives it), placed by `root`.
pub fn place(root: Xform, path: &[usize], local: impl Fn(usize) -> Option<Xform>) -> Option<Vec3> {
    let mut x = root;
    for &i in path.iter().rev() {
        x = x.then(local(i)?);
    }
    Some(x.t)
}

/// Samples in a row that must read as a body standing up before the camera uses them, and how
/// many in a row may not (a fall, a ragdoll) before the camera goes back to the fixed offset.
const TRUST_AFTER: u32 = 5;
const DOUBT_AFTER: u32 = 90;

/// What was found of the skeleton of one ped.
pub struct Bones {
    ped: usize,
    skel: usize,
    head_path: Vec<usize>,
    pelvis_path: Vec<usize>,
    root: usize,
    /// Where the parent table was found, for the log.
    pub source: String,
}

/// Follows the head, sample after sample.
pub struct Follower {
    pub bones: Option<Bones>,
    /// Why the skeleton could not be read last time (to log each cause once).
    pub failure: Option<String>,
    good_streak: u32,
    bad_streak: u32,
    pub trusted: bool,
    pub samples: u32,
    pub good: u32,
    /// The last head and pelvis read (ped axes), for the log.
    pub last: Option<(Vec3, Vec3)>,
    /// Add the root bone's own transform (the body's posture: seated, leaning), else leave it out
    /// as 0.5 to 0.6.1 did (`head_root` setting).
    pub with_root: bool,
    /// The root bone's transform last read, for the log (None: it did not read as one, and was
    /// left out).
    pub last_root: Option<Xform>,
}

/// What a sample says.
pub enum Read {
    /// The head, in the ped's axes from its origin (trusted).
    Head(Vec3),
    /// Read, but not trusted (yet, or any more).
    Doubtful,
    /// Could not be read: why.
    Failed(String),
}

impl Follower {
    pub const fn new() -> Self {
        Self {
            bones: None,
            failure: None,
            good_streak: 0,
            bad_streak: 0,
            trusted: false,
            samples: 0,
            good: 0,
            last: None,
            with_root: true,
            last_root: None,
        }
    }

    /// One reading of head and pelvis; returns the head while trusted. `news`: trust was just
    /// gained (true) or lost (false).
    pub fn judge(&mut self, head: Vec3, pelvis: Vec3) -> (Option<Vec3>, Option<bool>) {
        self.samples += 1;
        self.last = Some((head, pelvis));
        if standing(head, pelvis) {
            self.good += 1;
            self.bad_streak = 0;
            self.good_streak += 1;
            if !self.trusted && self.good_streak >= TRUST_AFTER {
                self.trusted = true;
                return (Some(head), Some(true));
            }
            return (self.trusted.then_some(head), None);
        }
        self.good_streak = 0;
        self.bad_streak += 1;
        if self.trusted && self.bad_streak >= DOUBT_AFTER {
            self.trusted = false;
            return (None, Some(false));
        }
        (None, None)
    }

    /// Whether the ped appears to have fallen (ragdoll, knocked down, swimming): the skeleton was
    /// read as upright before, and the last `after` samples in a row did not.
    pub fn fallen(&self, after: u32) -> bool {
        self.good > 0 && self.bad_streak >= after
    }

    /// Reads `ped` (the local player's `CPed*`).
    ///
    /// # Safety
    /// Inside the hook, with `ped` the live local player ped.
    pub unsafe fn read(&mut self, ped: usize) -> (Read, Option<bool>) {
        match self.read_raw(ped) {
            Ok((h, p)) => {
                self.failure = None;
                let (head, news) = self.judge(h, p);
                (head.map_or(Read::Doubtful, Read::Head), news)
            }
            Err(e) => (Read::Failed(e), None),
        }
    }

    #[allow(clippy::redundant_closure_call)]
    unsafe fn read_raw(&mut self, ped: usize) -> Result<(Vec3, Vec3), String> {
        if !plausible(ped) {
            return Err("no player ped".into());
        }
        type GetSkeleton = extern "C" fn(usize) -> usize;
        // SAFETY: the site is verified by the patcher for this build; signature as documented.
        let get: GetSkeleton =
            core::mem::transmute::<usize, GetSkeleton>(game_addr(g::CPED_GET_SKELETON.rva));
        let skel = get(ped);
        if !plausible(skel) {
            return Err("the player has no skeleton".into());
        }
        if !self
            .bones
            .as_ref()
            .is_some_and(|b| b.ped == ped && b.skel == skel)
        {
            self.bones = None;
            self.bones = Some(find(ped, skel)?);
        }
        let b = self
            .bones
            .as_ref()
            .ok_or_else(|| String::from("no skeleton"))?;
        let buffer: usize = rd(skel + nm::SKEL_BUFFER);
        if !plausible(buffer) {
            return Err("the skeleton's bone buffer is not a pointer".into());
        }
        let local = |i: usize| -> Option<Xform> {
            let at = buffer + i * nm::TRANSFORM_V_SIZE;
            let q = normalized([
                rd::<f32>(at),
                rd::<f32>(at + 4),
                rd::<f32>(at + 8),
                rd::<f32>(at + 12),
            ])?;
            let t = Vec3::new(rd::<f32>(at + 16), rd::<f32>(at + 20), rd::<f32>(at + 24));
            (t.is_finite() && t.length() < 2.0).then_some(Xform { q, t })
        };
        self.last_root = local(b.root);
        let root = if self.with_root {
            self.last_root.unwrap_or(Xform::IDENTITY)
        } else {
            Xform::IDENTITY
        };
        let head = place(root, &b.head_path, local).ok_or_else(|| {
            String::from("a bone on the way to the head did not read as a transform")
        })?;
        let pelvis = place(root, &b.pelvis_path, local).ok_or_else(|| {
            String::from("a bone on the way to the pelvis did not read as a transform")
        })?;
        Ok((head, pelvis))
    }
}

/// Where the right upper arm's rotation is in `ped`'s bone buffer (for the watch experiment).
///
/// # Safety
/// `ped` must be the live local player ped.
pub unsafe fn upper_arm_addr(ped: usize) -> Result<usize, String> {
    if !plausible(ped) {
        return Err("no player ped".into());
    }
    type GetSkeleton = extern "C" fn(usize) -> usize;
    type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
    // SAFETY: verified sites; signatures as documented.
    let get: GetSkeleton =
        core::mem::transmute::<usize, GetSkeleton>(game_addr(g::CPED_GET_SKELETON.rva));
    let index: BoneIndex =
        core::mem::transmute::<usize, BoneIndex>(game_addr(g::SKEL_CONVERT_BONE_ID_TO_IDX.rva));
    let skel = get(ped);
    if !plausible(skel) {
        return Err("no skeleton".into());
    }
    let mut u = -1i32;
    if !index(skel, nm::BONE_R_UPPER_ARM, &mut u) || !(0..1024).contains(&u) {
        return Err("no upper arm bone".into());
    }
    let buffer = rd_ptr(skel + nm::SKEL_BUFFER).unwrap_or(0);
    let at = buffer + u as usize * nm::TRANSFORM_V_SIZE;
    if !readable(at, 16) {
        return Err("the bone buffer does not read".into());
    }
    Ok(at)
}

/// `len` bytes at `addr` can be read (asked of the system: the guesses below may point anywhere).
pub(crate) fn readable(addr: usize, len: usize) -> bool {
    if !plausible(addr & !7) {
        return false;
    }
    let (Some(a), Some(b)) = (
        viper_rt::sys::query(addr),
        viper_rt::sys::query(addr + len.max(1) - 1),
    ) else {
        return false;
    };
    a.readable() && b.readable()
}

/// A pointer-sized value at `addr`, if it can be read.
unsafe fn rd_ptr(addr: usize) -> Option<usize> {
    readable(addr, 8).then(|| rd::<usize>(addr))
}

/// Bone ids of a skeleton data block (`crSkeletonData`): the array at `+SKEL_DATA_BONES`, one bone
/// every `BONE_DATA_STRIDE` bytes, its id at `+BONE_DATA_ID_OFF`.
unsafe fn bone_id(data: usize, i: usize) -> Option<u32> {
    let bones = rd_ptr(data + nm::SKEL_DATA_BONES)?;
    let at = bones + i * nm::BONE_DATA_STRIDE + nm::BONE_DATA_ID_OFF;
    readable(at, 4).then(|| rd::<u32>(at))
}

/// Looks for the skeleton data and its parent table, and the two chains.
unsafe fn find(ped: usize, skel: usize) -> Result<Bones, String> {
    type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
    // SAFETY: verified site; signature as documented.
    let index: BoneIndex =
        core::mem::transmute::<usize, BoneIndex>(game_addr(g::SKEL_CONVERT_BONE_ID_TO_IDX.rva));
    let (mut h, mut p) = (-1i32, -1i32);
    if !index(skel, nm::BONE_HEAD, &mut h)
        || !index(skel, nm::BONE_PELVIS, &mut p)
        || !(0..1024).contains(&h)
        || !(0..1024).contains(&p)
    {
        return Err("the head or pelvis bone is not in the skeleton".into());
    }
    let (head, pelvis) = (h as usize, p as usize);
    // The skeleton data: a pointer in the skeleton's first fields, or the first of an array
    // pointed to by one of them.
    let mut tried = String::new();
    for off in (0x00..0x40usize).step_by(8) {
        let Some(first) = rd_ptr(skel + off).filter(|p| plausible(*p)) else {
            continue;
        };
        let second = rd_ptr(first).unwrap_or(0);
        for (data, how) in [(first, "direct"), (second, "array")] {
            if !plausible(data) || !readable(data, nm::SKEL_DATA_NUM_BONES + 2) {
                continue;
            }
            let ids = (bone_id(data, head), bone_id(data, pelvis));
            tried.push_str(&format!(" [+{off:#x} {how} {data:#x}: ids {:?}]", ids));
            if ids != (Some(nm::BONE_HEAD), Some(nm::BONE_PELVIS)) {
                continue;
            }
            let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
            if !plausible(parents) || !readable(parents, 4) {
                tried.push_str(" (no parent table)");
                continue;
            }
            let count = rd::<u16>(data + nm::SKEL_DATA_NUM_BONES) as usize;
            if count <= head.max(pelvis) || count > 4096 {
                tried.push_str(&format!(" (bone count {count})"));
                continue;
            }
            let buffer = rd_ptr(skel + nm::SKEL_BUFFER).unwrap_or(0);
            if !readable(buffer, count * nm::TRANSFORM_V_SIZE) {
                tried.push_str(" (bone buffer too short)");
                continue;
            }
            // Parent indices: 16-bit, or 32-bit, -1 for the root.
            for size in [2usize, 4] {
                if !readable(parents, count * size) {
                    continue;
                }
                let parent = |i: usize| -> Option<i32> {
                    if i >= count {
                        return None;
                    }
                    let v = if size == 2 {
                        i32::from(rd::<i16>(parents + 2 * i))
                    } else {
                        rd::<i32>(parents + 4 * i)
                    };
                    (v >= -1 && (v as i64) < count as i64).then_some(v)
                };
                let (Some((head_path, root)), Some(pelvis_path)) =
                    (chain_and_root(head, parent), chain(pelvis, parent))
                else {
                    continue;
                };
                // The pelvis hangs from the root (directly or nearly) and the head is far down
                // the tree: a short pelvis chain, a longer head chain through it or a sibling.
                if head_path.len() < 4 || pelvis_path.is_empty() || pelvis_path.len() > 3 {
                    tried.push_str(&format!(
                        " (parents x{size}: chains {} and {})",
                        head_path.len(),
                        pelvis_path.len()
                    ));
                    continue;
                }
                return Ok(Bones {
                    ped,
                    skel,
                    source: format!("skeleton +{off:#x} ({how}), parents {size}-byte, {count} bones, head chain {:?}", head_path),
                    head_path,
                    pelvis_path,
                    root,
                });
            }
        }
    }
    let mut fields = String::new();
    for off in (0x00..0x40usize).step_by(8) {
        fields.push_str(&format!(" {:#x}", rd_ptr(skel + off).unwrap_or(0)));
    }
    Err(format!(
        "the skeleton's parent table was not found (head bone {head}, pelvis bone {pelvis}; skeleton {skel:#x} fields{fields}; counts {} {} {};{tried})",
        if readable(skel + nm::SKEL_PRIMARY_BONES, 12) { rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) } else { 0 },
        if readable(skel + nm::SKEL_PRIMARY_BONES, 12) { rd::<u32>(skel + nm::SKEL_TOTAL_BONES) } else { 0 },
        if readable(skel + nm::SKEL_PRIMARY_BONES, 12) { rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) } else { 0 },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn rotation_turns_x_into_y_about_z() {
        let h = libm::sqrtf(0.5);
        let q = [0.0, 0.0, h, h]; // 90 degrees about +z
        assert!(close(
            rotate(q, Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        ));
    }

    #[test]
    fn chain_and_place_add_up_the_parents() {
        // root(0) <- pelvis(1) <- spine(2) <- neck(3) <- head(4)
        let parents = [-1, 0, 1, 2, 3];
        let parent = |i: usize| parents.get(i).copied();
        let path = chain(4, parent).unwrap();
        assert_eq!(path, [4, 3, 2, 1]);
        let h = libm::sqrtf(0.5);
        let local = |i: usize| {
            Some(match i {
                // The spine is turned 90 degrees about y: its +x is the body's -z... so its
                // children go up along its -x... kept simple: the spine turns +x into +z.
                2 => Xform {
                    q: [0.0, -h, 0.0, h],
                    t: Vec3::new(0.0, 0.0, 0.1),
                },
                3 => Xform {
                    q: [0.0, 0.0, 0.0, 1.0],
                    t: Vec3::new(0.4, 0.0, 0.0),
                },
                4 => Xform {
                    q: [0.0, 0.0, 0.0, 1.0],
                    t: Vec3::new(0.1, 0.0, 0.0),
                },
                _ => Xform::IDENTITY,
            })
        };
        let head = place(Xform::IDENTITY, &path, local).unwrap();
        assert!(close(head, Vec3::new(0.0, 0.0, 0.6)), "{head:?}");
        assert!(standing(head, Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn the_root_turns_and_moves_the_chain() {
        // A seated body: the root leans the chain back 90 degrees about x and lifts it 0.1.
        let h = libm::sqrtf(0.5);
        let root = Xform {
            q: [h, 0.0, 0.0, h],
            t: Vec3::new(0.0, 0.0, 0.1),
        };
        let up = |_: usize| {
            Some(Xform {
                q: [0.0, 0.0, 0.0, 1.0],
                t: Vec3::new(0.0, 0.3, 0.0),
            })
        };
        // Two bones of 0.3 along y, turned by the root onto z.
        let head = place(root, &[2, 1], up).unwrap();
        assert!(close(head, Vec3::new(0.0, 0.0, 0.7)), "{head:?}");
        let parents = [-1, 0, 1];
        assert_eq!(
            chain_and_root(2, |i| parents.get(i).copied()),
            Some((alloc::vec![2, 1], 0))
        );
    }

    #[test]
    fn a_rider_leaning_over_the_bars_stands() {
        // Read on a bike (2026-12-04): head far ahead of the pelvis and little above it.
        assert!(standing(
            Vec3::new(0.02, 0.71, 0.35),
            Vec3::new(-0.01, 0.17, 0.12)
        ));
        assert!(standing(
            Vec3::new(0.00, 0.73, 0.23),
            Vec3::new(-0.01, 0.17, 0.12)
        ));
        // Upside down or head under the pelvis: not a body.
        assert!(!standing(
            Vec3::new(0.0, 0.3, -0.2),
            Vec3::new(0.0, 0.0, 0.1)
        ));
    }

    #[test]
    fn loops_and_bad_parents_give_no_chain() {
        let parents = [-1, 2, 1];
        assert!(chain(2, |i| parents.get(i).copied()).is_none());
        assert!(chain(5, |i| parents.get(i).copied()).is_none());
    }

    #[test]
    fn trust_comes_after_a_streak_and_goes_after_a_long_doubt() {
        let mut f = Follower::new();
        let up = (Vec3::new(0.0, 0.05, 0.62), Vec3::new(0.0, 0.0, 0.0));
        let down = (Vec3::new(0.0, 0.05, -0.62), Vec3::new(0.0, 0.0, 0.0));
        for _ in 0..TRUST_AFTER - 1 {
            assert_eq!(f.judge(up.0, up.1), (None, None));
        }
        assert_eq!(f.judge(up.0, up.1), (Some(up.0), Some(true)));
        for _ in 0..DOUBT_AFTER - 1 {
            assert_eq!(f.judge(down.0, down.1), (None, None));
        }
        assert_eq!(f.judge(down.0, down.1), (None, Some(false)));
        assert!(!f.trusted);
    }

    #[test]
    fn fallen_after_streak_and_recovers_on_standing() {
        let mut f = Follower::new();
        let up = (Vec3::new(0.0, 0.05, 0.62), Vec3::new(0.0, 0.0, 0.0));
        let down = (Vec3::new(0.0, 0.05, -0.62), Vec3::new(0.0, 0.0, 0.0));
        // Never read upright yet: never counts as fallen (fail-safe when follow_head is off).
        for _ in 0..5 {
            f.judge(down.0, down.1);
            assert!(!f.fallen(3));
        }
        // Once seen upright, a brief glitch does not trip it, a sustained fall does.
        f.judge(up.0, up.1);
        assert!(!f.fallen(3));
        f.judge(down.0, down.1);
        f.judge(down.0, down.1);
        assert!(!f.fallen(3));
        f.judge(down.0, down.1);
        assert!(f.fallen(3));
        // Back upright: recovers at once.
        f.judge(up.0, up.1);
        assert!(!f.fallen(3));
    }
}
