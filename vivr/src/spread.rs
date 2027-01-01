//! 0.9.189 (`no_spread`): the player's bullets go exactly where the gun in the hand points (Axel).
//!
//! The game's function that readies one bullet (game+0x2528830) first keeps where the shot goes and
//! then moves that place at random, by the gun's accuracy, how long it has been firing and who
//! fires; it runs once a shot, also for a shotgun. In VR the hand itself is the aim, and the
//! line is already the gun's (pose.rs, `vector_detour`): after the game's function, for the player,
//! the place it kept is put back. Where the bullet leaves from is not touched.
//!
//! A shotgun's pellets are strewn after that (game+0x1535330), in a circle around that line as wide
//! as game+0x1535b90 says for how far the shot goes: with none wanted it says 0 for the player.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper_rt::engine::{plausible, rd};

use crate::relay::{Moved, Relay};

const READY_RVA: u32 = 0x0252_8830;
/// push r15, r14, r13, r12, rsi, rdi, rbp, rbx; sub rsp, 0x358.
const READY_CODE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x58,
    0x03, 0x00, 0x00,
];
static READY: Relay = Relay::new(
    READY_RVA,
    &READY_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSPRD1\0"),
);

/// How wide the circle of a shotgun's pellets is: (weapon, distance, who fires, on foot or not).
const WIDE_RVA: u32 = 0x0153_5B90;
/// push rsi, rbx; sub rsp, 0x38; vmovaps [rsp+0x20], xmm6; mov ebx, r9d.
const WIDE_CODE: [u8; 15] = [
    0x56, 0x53, 0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20, 0x44, 0x89, 0xCB,
];
static WIDE: Relay = Relay::new(
    WIDE_RVA,
    &WIDE_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSPRD2\0"),
);

/// In the shot's record: who fires, where the shot leaves from, where it goes
/// as aimed and where it goes in the end (four floats each).
const BY: usize = 0x50;
const FROM: usize = 0x110;
const AIMED: usize = 0x140;
const GOES: usize = 0x150;

/// The game's own spread; none but between a shotgun's pellets; none.
pub const GAMES: u32 = 0;
#[cfg(test)]
pub const PELLETS_ONLY: u32 = 1;
pub const NONE: u32 = 2;

static MODE: AtomicU32 = AtomicU32::new(NONE);
/// (0.9.231) `shot_from_muzzle`: the player's bullet leaves from the muzzle of the gun as it is seen.
static FROM_MUZZLE: AtomicBool = AtomicBool::new(false);
static MOVED_FROM: AtomicU32 = AtomicU32::new(0);
/// The last bullet against the gun's line, as the game had readied it (bits of f32): where it leaves
/// from, where it goes as aimed and where it goes in the end, each to the right of the line, above
/// it and ahead of the muzzle (m).
static LAST: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
/// Farther from the muzzle than this it is no place of the same gun (m).
const SAME_GUN_M: f32 = 3.0;
static LIVE_US: AtomicU64 = AtomicU64::new(0);
static N: AtomicU32 = AtomicU32::new(0);
static PUT_BACK: AtomicU32 = AtomicU32::new(0);
static NARROWED: AtomicU32 = AtomicU32::new(0);
/// The most the game moved one since the last note (thousandths of a degree).
static MOST: AtomicU32 = AtomicU32::new(0);

pub fn set_mode(mode: u32) {
    MODE.store(mode.min(NONE), Ordering::Relaxed);
}

pub fn set_from_muzzle(on: bool) {
    FROM_MUZZLE.store(on, Ordering::Relaxed);
}

/// Where `p` is from the line that leaves `start` along `dir` (the world's axes, z up): to its
/// right, above it and along it. `None`: no numbers, or a line straight up.
fn beside(start: [f32; 3], dir: [f32; 3], p: [f32; 3]) -> Option<[f32; 3]> {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let flat = libm::hypotf(dir[0], dir[1]);
    if !(flat > 0.01) {
        return None;
    }
    let right = [dir[1] / flat, -dir[0] / flat, 0.0];
    let up = [
        right[1] * dir[2],
        -right[0] * dir[2],
        right[0] * dir[1] - right[1] * dir[0],
    ];
    let d = [p[0] - start[0], p[1] - start[1], p[2] - start[2]];
    let out = [dot(d, right), dot(d, up), dot(d, dir)];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// VR has the view now (us).
pub fn live(now_us: u64) {
    LIVE_US.store(now_us, Ordering::Relaxed);
}

pub fn is_live() -> bool {
    viper_rt::sys::now_us().saturating_sub(LIVE_US.load(Ordering::Relaxed)) < 300_000
}

/// Whether a shotgun's pellets all go along the gun's line.
fn no_circle(mode: u32) -> bool {
    mode == NONE
}

/// How far apart two places are as seen from a third (degrees); `None`: not three real places.
fn apart(from: [f32; 3], a: [f32; 3], b: [f32; 3]) -> Option<f32> {
    let to = |p: [f32; 3]| [p[0] - from[0], p[1] - from[1], p[2] - from[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (a, b) = (to(a), to(b));
    let len = libm::sqrtf(dot(a, a) * dot(b, b));
    if !len.is_finite() || len < 1.0e-4 {
        return None;
    }
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    // (Small angles: by the distance across, the cosine has no digits left there.)
    let across = libm::sqrtf(dot(d, d) / len);
    Some((2.0 * libm::asinf((across * 0.5).min(1.0))).to_degrees())
}

unsafe extern "system" fn ready_detour(weapon: usize, shot: usize) -> usize {
    let original = READY.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize) -> usize = core::mem::transmute(original);
    let out = f(weapon, shot);
    let mode = MODE.load(Ordering::Relaxed);
    if mode == GAMES || !plausible(shot) || !is_live() {
        return out;
    }
    let player = viper_rt::engine::local_ped();
    if player == 0 || rd::<usize>(shot + BY) != player {
        return out;
    }
    N.fetch_add(1, Ordering::Relaxed);
    let aimed = rd::<[f32; 4]>(shot + AIMED);
    let goes = rd::<[f32; 4]>(shot + GOES);
    let v = |p: [f32; 4]| [p[0], p[1], p[2]];
    if let Some(l) = crate::pose::gun_line() {
        let (start, dir) = (
            [l.start.x, l.start.y, l.start.z],
            [l.dir.x, l.dir.y, l.dir.z],
        );
        let from = rd::<[f32; 4]>(shot + FROM);
        if let Some(off) = beside(start, dir, v(from)) {
            let told = [aimed, goes].map(|p| beside(start, dir, v(p)).unwrap_or([f32::NAN; 3]));
            for (to, n) in LAST
                .iter()
                .zip(off.into_iter().chain(told.into_iter().flatten()))
            {
                to.store(n.to_bits(), Ordering::Relaxed);
            }
            let far = libm::hypotf(libm::hypotf(off[0], off[1]), off[2]);
            if FROM_MUZZLE.load(Ordering::Relaxed) && far < SAME_GUN_M {
                let there = [start[0], start[1], start[2], from[3]];
                core::ptr::write_volatile((shot + FROM) as *mut [f32; 4], there);
                MOVED_FROM.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    if let Some(deg) = apart(v(rd::<[f32; 4]>(shot + FROM)), v(aimed), v(goes)) {
        MOST.fetch_max((deg * 1000.0) as u32, Ordering::Relaxed);
        core::ptr::write_volatile((shot + GOES) as *mut [f32; 4], aimed);
        PUT_BACK.fetch_add(1, Ordering::Relaxed);
    }
    out
}

unsafe extern "system" fn wide_detour(weapon: usize, dist: f32, by: usize, foot: u32) -> f32 {
    if no_circle(MODE.load(Ordering::Relaxed)) && by != 0 && is_live() {
        if by == viper_rt::engine::local_ped() {
            NARROWED.fetch_add(1, Ordering::Relaxed);
            return 0.0;
        }
    }
    let original = WIDE.original();
    if original == 0 {
        return 0.0;
    }
    let f: unsafe extern "system" fn(usize, f32, usize, u32) -> f32 =
        core::mem::transmute(original);
    f(weapon, dist, by, foot)
}

/// Puts the detours in (home thread). The text says how it went.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start() -> String {
    let say = |r| match r {
        Ok(how) => String::from(how),
        Err(e) => alloc::format!("NOT in: {e}"),
    };
    let ready = say(READY.install(ready_detour as *const () as usize));
    let wide = say(WIDE.install(wide_detour as *const () as usize));
    alloc::format!("{ready}, pellets: {wide}")
}

pub fn unload() {
    READY.release();
    WIDE.release();
}

/// For the log.
pub fn note() -> String {
    let l: [f32; 9] = core::array::from_fn(|i| f32::from_bits(LAST[i].load(Ordering::Relaxed)));
    let (from, aimed, goes) = (&l[..3], &l[3..6], &l[6..]);
    alloc::format!(
        " | bullets (no_spread {}): {} of the player's, {} put back on the gun's line; the game had moved one by up to {:.2} deg; pellets kept together {} times; the last one against the gun's line (m right, above, ahead of the muzzle): from {from:.3?}, aimed at {aimed:.3?}, went to {goes:.3?} before that; {} put on the muzzle (shot_from_muzzle {})",
        MODE.load(Ordering::Relaxed),
        N.load(Ordering::Relaxed),
        PUT_BACK.load(Ordering::Relaxed),
        MOST.swap(0, Ordering::Relaxed) as f32 / 1000.0,
        NARROWED.load(Ordering::Relaxed),
        MOVED_FROM.load(Ordering::Relaxed),
        FROM_MUZZLE.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shotgun_may_keep_its_pellets_apart() {
        assert!(no_circle(NONE));
        assert!(!no_circle(PELLETS_ONLY) && !no_circle(GAMES));
    }

    #[test]
    fn a_place_beside_the_line_is_told_by_its_sides() {
        // Ahead along +y: the right is +x, and up is +z.
        let b = beside([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], [1.4, 1.5, 3.1]).unwrap();
        assert!(
            (b[0] - 0.4).abs() < 1e-5 && (b[1] - 0.1).abs() < 1e-5 && (b[2] + 0.5).abs() < 1e-5
        );
        // Aimed down it is still to the right, and above is ahead and up.
        let s = core::f32::consts::FRAC_1_SQRT_2;
        let b = beside([0.0; 3], [0.0, s, -s], [0.0, s, s]).unwrap();
        assert!(
            b[0].abs() < 1e-5 && (b[1] - 1.0).abs() < 1e-5 && b[2].abs() < 1e-5,
            "{b:?}"
        );
        assert!(beside([0.0; 3], [0.0, 0.0, 1.0], [1.0; 3]).is_none());
        assert!(beside([f32::NAN; 3], [0.0, 1.0, 0.0], [1.0; 3]).is_none());
    }

    #[test]
    fn the_spread_is_told_in_degrees() {
        let o = [0.0; 3];
        let d = apart(o, [100.0, 0.0, 0.0], [100.0, 1.7455, 0.0]).unwrap();
        assert!((d - 1.0).abs() < 0.01, "{d}");
        assert_eq!(apart(o, o, [1.0, 0.0, 0.0]), None);
        assert!(apart(o, [f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]).is_none());
    }
}
