//! The long gun the game leaves in the left hand goes on the back (`gun_on_back`).
//!
//! With a pistol or the phone in the right hand, the game carries the long gun in the left one.
//! Its animations keep that arm hanging; in VR the arm is the player's, and the stock went
//! through the forearm and hid the fingers. While a gun is there it is drawn on the back
//! instead, and the hand is free. Only its picture moves (the matrix the game draws it with): for
//! the game the gun is still in the hand.
//!
//! [`place`] (pose.rs, once the arms are written) keeps where the back is and which bones are the
//! left hand's; the matrix's detour asks the game's own table, for the weapons drawn lately
//! ([`drawn`]), which bone each hangs from.
//! Nothing is allocated or logged here.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::math::Vec3;

use crate::head::{qmul, rotate};
use crate::memok::readable;
use crate::relay::{Moved, Relay};

type Q = [f32; 4];

/// The game's table of what hangs from what: (a thing's handle) gives its record, or null. From
/// Kestrel Next through larp-vr. Called, never patched.
const LOOKUP_RVA: usize = 0x050E_D6C0;
/// mov eax, 0x511; lea rdx, [rip+...].
const LOOKUP_CODE: [u8; 8] = [0xB8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8D, 0x15];
/// In an entity: its handle. In the record: the entity it hangs from, and from which of its bones
/// (16 bits; negative: none).
const ENTITY_HANDLE: usize = 0x9C;
const RECORD_ON: usize = 0x10;
const RECORD_BONE: usize = 0x148;
/// Hung from the hand this many times in a row, it is held there.
const DRAWS: u32 = 4;
/// The gun of the hand not drawn for this long: forgotten.
const GONE_US: u64 = 250_000;
/// What [`place`] left is good for this long.
const FRESH_US: u64 = 150_000;

/// A turn and a place.
pub type Pose = (Q, Vec3);

/// A pose other threads read (f32 bits; a torn read is only a bad look).
struct Kept([AtomicU32; 7]);
impl Kept {
    const NEW: Kept = Kept([const { AtomicU32::new(0) }; 7]);
    fn set(&self, (q, t): Pose) {
        for (slot, v) in self.0.iter().zip([q[0], q[1], q[2], q[3], t.x, t.y, t.z]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
    }
    fn get(&self) -> Pose {
        let v = |i: usize| f32::from_bits(self.0[i].load(Ordering::Relaxed));
        ([v(0), v(1), v(2), v(3)], Vec3::new(v(4), v(5), v(6)))
    }
}

/// The last weapons drawn (their entities): only theirs are looked at.
static WEAPONS: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
static NEXT: AtomicU32 = AtomicU32::new(0);
static ON: AtomicBool = AtomicBool::new(true);
/// The gun in the hand (its entity), the last one tried, and how often in a row.
static GUN: AtomicUsize = AtomicUsize::new(0);
static TRIED: AtomicUsize = AtomicUsize::new(0);
static DRAWN: AtomicU32 = AtomicU32::new(0);
static SEEN_US: AtomicU64 = AtomicU64::new(0);
/// As [`place`] last left them: the player's ped, the hand's first and last bones (one beside the
/// other), and the back in the ped's axes.
static PED: AtomicUsize = AtomicUsize::new(0);
static BONES: AtomicU32 = AtomicU32::new(0);
static BACK: Kept = Kept::NEW;
static LEFT_US: AtomicU64 = AtomicU64::new(0);
static LOOKUP: AtomicUsize = AtomicUsize::new(0);
static TIMES: AtomicU32 = AtomicU32::new(0);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Is a gun of the left hand drawn on the back now?
pub fn there() -> bool {
    GUN.load(Ordering::Relaxed) != 0
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = v.length();
    (l.is_finite() && l > 1.0e-4).then(|| v * (1.0 / l))
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn conj(q: Q) -> Q {
    [-q[0], -q[1], -q[2], q[3]]
}
/// `b`, given in `a`'s axes, in the axes `a` is in.
fn on_top(a: Pose, b: Pose) -> Pose {
    (qmul(a.0, b.0), a.1 + rotate(a.0, b.1))
}
fn inverse((q, t): Pose) -> Pose {
    (conj(q), rotate(conj(q), t) * -1.0)
}
/// Does that weapon hang from the player's left hand?
unsafe fn in_left_hand(entity: usize) -> bool {
    let (lookup, ped) = (LOOKUP.load(Ordering::Relaxed), PED.load(Ordering::Relaxed));
    if lookup == 0 || ped == 0 || !plausible(entity) {
        return false;
    }
    let f: unsafe extern "system" fn(u32) -> usize = core::mem::transmute(lookup);
    let record = f(rd::<u32>(entity + ENTITY_HANDLE));
    if !plausible(record)
        || !readable(record, RECORD_BONE + 4)
        || rd::<usize>(record + RECORD_ON) != ped
    {
        return false;
    }
    let bones = BONES.load(Ordering::Relaxed);
    u32::try_from(rd::<i16>(record + RECORD_BONE))
        .is_ok_and(|b| (bones & 0xFFFF..=bones >> 16).contains(&b))
}

fn forget() {
    GUN.store(0, Ordering::Relaxed);
    DRAWN.store(0, Ordering::Relaxed);
    TRIED.store(0, Ordering::Relaxed);
}

/// A weapon is being drawn (any of the world's, any thread).
pub fn drawn(entity: usize) {
    if on() && !WEAPONS.iter().any(|w| w.load(Ordering::Relaxed) == entity) {
        let n = NEXT.fetch_add(1, Ordering::Relaxed) as usize % WEAPONS.len();
        WEAPONS[n].store(entity, Ordering::Relaxed);
    }
}

/// How a weapon the game is about to draw at `gun` (in the ped's axes) moves, in its own axes, if
/// it is in the left hand.
fn to_back(entity: usize, gun: Pose) -> Option<Pose> {
    let had = GUN.load(Ordering::Relaxed);
    if had != 0 && had != entity {
        return None;
    }
    let now = viper_rt::sys::now_us();
    if now.saturating_sub(LEFT_US.load(Ordering::Acquire)) > FRESH_US {
        return None;
    }
    if !unsafe { in_left_hand(entity) } {
        if had == entity || TRIED.load(Ordering::Relaxed) == entity {
            forget();
        }
        return None;
    }
    if had != entity {
        if TRIED.swap(entity, Ordering::Relaxed) != entity {
            DRAWN.store(0, Ordering::Relaxed);
        }
        if DRAWN.fetch_add(1, Ordering::Relaxed) + 1 < DRAWS {
            return None;
        }
        GUN.store(entity, Ordering::Relaxed);
        TIMES.fetch_add(1, Ordering::Relaxed);
    }
    SEEN_US.store(now, Ordering::Relaxed);
    let to = on_top(inverse(gun), BACK.get());
    (to.1.is_finite() && to.1.length() < 3.0 && to.0.iter().all(|v| v.is_finite())).then_some(to)
}

/// Where a gun is on the back, from the shoulders' joints and the way up the spine: across it,
/// flat, the stock under the right shoulder and the barrel down to the left. The chest turns with
/// the arms and the eyes do not: only half of that turn counts, and the stock ends well below the
/// shoulders, or it came past the player's cheek.
fn back(left: Vec3, right: Vec3, spine: Vec3) -> Option<(Q, Vec3)> {
    let r = unit(unit(right - left)? + Vec3::new(1.0, 0.0, 0.0))?;
    let up = unit(spine - r * spine.dot(r))?;
    let out = cross(r, up);
    let x = unit(r * -0.45 - up * 0.89)?;
    let z = unit(r * 0.89 - up * 0.45)?;
    let y = cross(z, x);
    let t = (left + right) * 0.5 + out * 0.19 + r * 0.03 - up * 0.40;
    t.is_finite().then(|| (crate::pose::quat_of(&[x, y, z]), t))
}

/// The player's ped, its left hand's first and last bones, and where the shoulders and the
/// spine's way up are now (the ped's axes).
pub fn place(now: u64, ped: usize, hand: (u16, u16), left: Vec3, right: Vec3, spine: Vec3) {
    if GUN.load(Ordering::Relaxed) != 0
        && (!on() || now.saturating_sub(SEEN_US.load(Ordering::Relaxed)) > GONE_US)
    {
        forget();
    }
    let Some(b) = back(left, right, spine) else {
        return;
    };
    PED.store(ped, Ordering::Relaxed);
    BONES.store(
        u32::from(hand.0) | u32::from(hand.1) << 16,
        Ordering::Relaxed,
    );
    BACK.set(b);
    LEFT_US.store(now, Ordering::Release);
}

/// The game's function that gives the matrix a thing is drawn with: (where to, the entity, a
/// flag); says whether it gave one. From Kestrel Next through larp-vr, which take the entry that
/// only swaps the first two arguments and jumps here.
const MATRIX_RVA: u32 = 0x04FA_A1E0;
/// push rsi, rdi, rbx; sub rsp, 0x110; vmovaps [rsp+0x100], xmm12.
const MATRIX_CODE: [u8; 19] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x10, 0x01, 0x00, 0x00, 0xC5, 0x78, 0x29, 0xA4, 0x24, 0x00,
    0x01, 0x00, 0x00,
];
static MATRIX: Relay = Relay::new(
    MATRIX_RVA,
    &MATRIX_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRMTRX1\0"),
);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// Matrices changed.
static MOVED: AtomicU32 = AtomicU32::new(0);

type Rows = [[f32; 4]; 4];

/// A matrix (its rows the thing's axes and its place) moved by `to`, in the thing's own axes.
fn moved(m: &Rows, to: &Pose) -> Rows {
    let along = |v: Vec3, k: usize| v.x * m[0][k] + v.y * m[1][k] + v.z * m[2][k];
    let axes = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];
    // (The fourth of each row is the game's.)
    let mut out = *m;
    for k in 0..3 {
        for (i, a) in axes.iter().enumerate() {
            out[i][k] = along(rotate(to.0, *a), k);
        }
        out[3][k] = m[3][k] + along(to.1, k);
    }
    out
}

unsafe extern "system" fn matrix_detour(out: *mut Rows, entity: usize, flag: u8) -> u8 {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    if entity != 0 && WEAPONS.iter().any(|w| w.load(Ordering::Relaxed) == entity) {
        crate::handback::look(2);
    }
    let orig = MATRIX.original();
    let r = if orig != 0 {
        let f: unsafe extern "system" fn(*mut Rows, usize, u8) -> u8 = core::mem::transmute(orig);
        f(out, entity, flag)
    } else {
        0
    };
    if r != 0 && entity != 0 && on() && WEAPONS.iter().any(|w| w.load(Ordering::Relaxed) == entity)
    {
        // (Always from what the game has just written: `out` may be the entity's own matrix, and
        // that one is where this left it the last time.)
        let was = out.read_unaligned();
        if let Some(to) = crate::pose::matrix_on_ped(&was).and_then(|gun| to_back(entity, gun)) {
            let new = moved(&was, &to);
            if new.iter().flatten().all(|v| v.is_finite()) {
                out.write_unaligned(new);
                MOVED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    r
}

/// Puts the detour in (home thread).
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start() -> Result<&'static str, String> {
    let at = viper_rt::link::game_base() + LOOKUP_RVA;
    if !readable(at, LOOKUP_CODE.len()) || rd::<[u8; 8]>(at) != LOOKUP_CODE {
        return Err(String::from("the game's table is not where it was"));
    }
    LOOKUP.store(at, Ordering::Relaxed);
    MATRIX.install(matrix_detour as *const () as usize)
}
pub fn unload() {
    MATRIX.release();
    let start = viper_rt::sys::now_us();
    while IN_FLIGHT.load(Ordering::Acquire) != 0
        && viper_rt::sys::now_us().saturating_sub(start) < 100_000
    {
        core::hint::spin_loop();
    }
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | the long gun on the back ({}): {} times, {}, drawn there {} times",
        if on() { "on" } else { "off" },
        TIMES.load(Ordering::Relaxed),
        if GUN.load(Ordering::Relaxed) != 0 {
            "there now"
        } else {
            "not now"
        },
        MOVED.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gun_lies_flat_behind_the_shoulders() {
        let (l, r) = (Vec3::new(-0.18, 0.0, 0.5), Vec3::new(0.18, 0.0, 0.5));
        let (q, t) = back(l, r, Vec3::new(0.0, 0.1, 0.5)).unwrap();
        assert!(t.y < -0.1 && t.z < 0.5);
        let x = rotate(q, Vec3::new(1.0, 0.0, 0.0));
        let side = rotate(q, Vec3::new(0.0, 1.0, 0.0));
        // The barrel down and to the left, the gun's side against the back.
        assert!(x.z < -0.7 && x.x < -0.3);
        assert!(side.y.abs() > 0.9);
    }

    #[test]
    fn a_matrix_is_moved_in_the_things_own_axes() {
        // A thing turned a quarter: its x is the world's y.
        let m = [
            [0.0, 1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [5.0, 6.0, 7.0, 9.0],
        ];
        assert_eq!(
            moved(&m, &([0.0, 0.0, 0.0, 1.0], Vec3::new(2.0, 0.0, 1.0)))[3],
            [5.0, 8.0, 8.0, 9.0]
        );
        // Turned another quarter about its z: its x is now the world's -x.
        let h = core::f32::consts::FRAC_1_SQRT_2;
        let x = moved(&m, &([0.0, 0.0, h, h], Vec3::new(0.0, 0.0, 0.0)))[0];
        assert!((x[0] + 1.0).abs() < 1.0e-5 && x[1].abs() < 1.0e-5);
    }

    #[test]
    fn a_pose_and_its_inverse_leave_things_where_they_were() {
        let a = (
            crate::pose::quat_of(&[
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(-1.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ]),
            Vec3::new(0.1, 0.2, 0.3),
        );
        let (q, t) = on_top(a, inverse(a));
        assert!(t.length() < 1.0e-5 && q[3].abs() > 0.9999);
    }
}
