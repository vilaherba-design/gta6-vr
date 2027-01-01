//! Each eye draws only what that eye sees (0.9.203; host 0.5.107, `lens_view`).
//!
//! An eye in a headset sees further out than towards the nose, and further down than up. A view
//! with the same angle to both sides has to be as wide as the outer one: about a fifth of it is
//! never seen. The game's viewport has a shift of its own for its projection (all this in 1.0.2.1,
//! read in the function that makes the projection, image +0x4FA2370): +0x6F8 to a side and +0x6FC
//! up, as parts of half the picture, and +0x700, +0x704 those of the frame before, for the motion.
//! The function that makes the main viewport (viewport.rs, `making_viewport`) never writes the four,
//! so what is put there before it is drawn with, and stays until it is taken out.
//!
//! The headset says what the left eye sees (VRP1, `fov_left`); the right eye's is the same in the
//! mirror. The host is told how each frame was drawn (VRC1, `packed`).
//!
//! Some of the game's code works out what is in view from the angles alone and forgets the shift: what is
//! at the outer edge would be missing, and the light on skin and hair would come from another place.
//! Those places, and what is done at each, are adapted from larp-vr v0.9.43 (GPL-3.0-or-later,
//! github.com/egaliTechnology/larp-vr, `crates/larp-gpu/src/vr/dual/stereo_hooks.rs`, itself adapted
//! from dariulone's VI-vr-port). Changed: they go through pages that outlive this DLL (relay.rs, and
//! the ones here), the shift is recognised from what this mod wrote, and the call at 0x9E86FF
//! has its own little function in place of a compiled one.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};

use crate::memok::{readable, writable};
use crate::relay::{Moved, Relay};
use crate::viewport::{alloc_near, page_mark, patch_line, MARK_AT};

/// What the game's hook is given is this far before the viewport itself.
const VIEWPORT: usize = 0x10;
/// In the viewport: near, far; the half view's tangents; the shift; the shift of the frame before;
/// 1: a perspective.
const NEAR: usize = 0x6D0;
const FAR: usize = 0x6D4;
const TAN_X: usize = 0x6F0;
const TAN_Y: usize = 0x6F4;
const SHIFT_X: usize = 0x6F8;
const SHIFT_Y: usize = 0x6FC;
const PERSPECTIVE: usize = 0x714;
/// In the viewport: the camera (rows right, up, back, place; four floats each).
const CAMERA: usize = 0xC0;

/// A shift this small is none, and one this big is no headset's.
const LEAST: f32 = 0.01;
const MOST: f32 = 0.6;

/// A shift as the host is told it: both as signed 16-bit parts of 1/32767, the one to a side in the high
/// half. The lowest bit is always set: a mod that knows of this wrote it, with a shift or without.
fn packed(shift: [f32; 2]) -> u32 {
    let of = |v: f32| libm::roundf(v.clamp(-1.0, 1.0) * 32767.0) as i32 as i16 as u16;
    u32::from(of(shift[0])) << 16 | u32::from(of(shift[1]) | 1)
}

fn unpacked(v: u32) -> [f32; 2] {
    [(v >> 16) as i16, (v & 0xFFFE) as i16].map(|n| f32::from(n) / 32767.0)
}

/// The shift for the left eye that the angles (left, right, up, down; radians) ask for. `None`: the
/// same to both sides, or not angles.
fn shift_of(angles: [f32; 4]) -> Option<[f32; 2]> {
    let [l, r, u, d] = angles.map(libm::tanf);
    let (w, h) = (r - l, u - d);
    if !(w > 0.1 && h > 0.1) {
        return None;
    }
    let s = [(r + l) / w, (u + d) / h];
    (s.iter().all(|v| v.abs() < MOST) && s.iter().any(|v| v.abs() > LEAST)).then_some(s)
}

/// The left eye's shift wanted (`packed`; 0: none).
static WANTED: AtomicU32 = AtomicU32::new(0);
/// What the viewport has from us, and where it is (0: nothing was written there).
static WRITTEN: AtomicU32 = AtomicU32::new(0);
static AT: AtomicUsize = AtomicUsize::new(0);
/// The left eye's shift last drawn with (`packed`): the threads that draw are a frame or two behind.
static DRAWN: AtomicU32 = AtomicU32::new(0);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// What the headset's left eye sees (VRP1), or `None`: no shift.
pub fn set(angles: Option<[f32; 4]>) {
    WANTED.store(
        angles.and_then(shift_of).map_or(0, packed),
        Ordering::Release,
    );
}

/// The shift for an eye (1 left, 2 right), the left one's given.
fn for_eye(left: u32, eye: u32) -> [f32; 2] {
    let [x, y] = unpacked(left);
    match eye {
        1 => [x, y],
        2 => [-x, y],
        _ => [0.0; 2],
    }
}

/// Puts the shift on the viewport the game is about to make (`container`: what the hook is
/// given), or takes out what was put. `ours`: this frame is the headset's view, with its shape. Returns
/// what the host is told of this frame.
///
/// # Safety
/// `container` is what the game's call passes (viewport.rs).
pub unsafe fn put(container: usize, eye: u32, ours: bool) -> u32 {
    let wanted = WANTED.load(Ordering::Acquire);
    let now = if ours && wanted != 0 {
        packed(for_eye(wanted, eye))
    } else {
        packed([0.0; 2])
    };
    let none = packed([0.0; 2]);
    let at = AT.load(Ordering::Acquire);
    if now == none && at == 0 {
        return none;
    }
    let vp = container + VIEWPORT;
    // The four floats, and that they look like what they are.
    let known = plausible(container)
        && writable(vp + SHIFT_X, 16)
        && readable(vp + PERSPECTIVE, 1)
        && rd::<u8>(vp + PERSPECTIVE) <= 1
        && rd::<[f32; 4]>(vp + SHIFT_X).iter().all(|v| v.abs() < 4.0);
    if !known || (at != 0 && at != vp) {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        // (Another viewport: that one is not left with it.)
        clear();
        return none;
    }
    let before = if at == 0 {
        none
    } else {
        WRITTEN.load(Ordering::Relaxed)
    };
    let ([x, y], [px, py]) = (unpacked(now), unpacked(before));
    core::ptr::write_volatile((vp + SHIFT_X) as *mut [f32; 4], [x, y, px, py]);
    WRITTEN.store(now, Ordering::Relaxed);
    if now == none && before == none {
        // All four are 0 again: nothing of ours is there.
        AT.store(0, Ordering::Release);
        return none;
    }
    AT.store(vp, Ordering::Release);
    if now != none {
        DRAWN.store(wanted, Ordering::Release);
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }
    now
}

/// Takes our shift out of the viewport at once (nothing there: nothing done).
fn clear() {
    let vp = AT.swap(0, Ordering::AcqRel);
    WRITTEN.store(packed([0.0; 2]), Ordering::Relaxed);
    if vp != 0 && writable(vp + SHIFT_X, 16) {
        // SAFETY: the game's own viewport, where `put` wrote; just seen to be writable.
        unsafe { core::ptr::write_volatile((vp + SHIFT_X) as *mut [f32; 4], [0.0; 4]) };
    }
}

// --- What forgets the shift -----------------------------------------------------------------------

/// The box around what a viewport sees: (least, most, viewport).
const BOX_CODE: [u8; 16] = [
    0x48, 0x83, 0xEC, 0x58, 0xC5, 0x78, 0x29, 0x54, 0x24, 0x40, 0xC5, 0x78, 0x29, 0x4C, 0x24, 0x30,
];
static BOX: Relay = Relay::new(
    0x001C_CB50,
    &BOX_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRLENS1\0"),
);

/// How far the corners of the view are (a global, `RADIUS_AT`): (0: work it out).
const RADIUS_CODE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xF8,
    0x00, 0x00, 0x00,
];
static RADIUS: Relay = Relay::new(
    0x0004_B9B0,
    &RADIUS_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRLENS2\0"),
);
const RADIUS_AT: usize = 0x088C_D9BC;
/// The frames' viewports (four, `FRAME_SIZE` bytes each), and which one is being made.
const FRAME_VIEWPORTS: usize = 0x0A94_BBB0;
const FRAME_SIZE: usize = 1840;
const FRAME_INDEX: usize = 0x0A21_0D10;

/// The lights of one kind of the picture's tiles: (the drawing context's holder, the kind).
const TILES_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x48,
];
static TILES: Relay = Relay::new(
    0x035D_C270,
    &TILES_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRLENS3\0"),
);
/// The matrices given to the shaders: one block of `MATRICES_SIZE` bytes for each context (whose
/// number is at `CTX_NUMBER`), its place among the constants at `MATRICES_SLOT`; in the block, what
/// the projection adds to a side and up (the jitter, and the shift).
const MATRICES: usize = 0x075E_9580;
const MATRICES_SIZE: usize = 480;
const MATRICES_SLOT: usize = 0x075E_ACBA;
const ADDED: usize = 0x60;
const CTX_NUMBER: usize = 74128;
/// The game's function that says a context's constants changed, and one that calls it (looked at to
/// know that it is the one), with what that one writes after it.
const CHANGED: usize = 0x04DA_8E20;
const UPLOAD: usize = 0x04FA_2DC0;
const UPLOAD_LEN: usize = 0x600;
const CTX_BLOCKS: usize = 21824;
const CTX_SIZES: usize = 28864;
const CTX_FLAGS: usize = 32;
static TILES_OK: AtomicBool = AtomicBool::new(false);
static TILES_DONE: AtomicU32 = AtomicU32::new(0);

/// The viewport's shift, if it is a perspective with one.
unsafe fn shift_at(vp: usize) -> Option<[f32; 2]> {
    if rd::<u8>(vp + PERSPECTIVE) != 1 {
        return None;
    }
    let s = rd::<[f32; 2]>(vp + SHIFT_X);
    (s.iter().all(|v| v.abs() < 4.0) && s.iter().any(|v| v.abs() > 1e-6)).then_some(s)
}

/// The box around the view of a camera (rows right, up, back, place) between two distances.
fn view_box(
    cam: &[[f32; 4]; 4],
    near: f32,
    far: f32,
    tan: [f32; 2],
    shift: [f32; 2],
) -> [[f32; 4]; 2] {
    let (mut least, mut most) = ([0.0f32; 4], [0.0f32; 4]);
    for k in 0..4 {
        let (mut lo, mut hi) = (-cam[2][k], -cam[2][k]);
        for a in 0..2 {
            let ends = [shift[a] - 1.0, shift[a] + 1.0].map(|e| cam[a][k] * e * tan[a]);
            lo += ends[0].min(ends[1]);
            hi += ends[0].max(ends[1]);
        }
        least[k] = (near * lo).min(far * lo) + cam[3][k];
        most[k] = (near * hi).max(far * hi) + cam[3][k];
    }
    [least, most]
}

unsafe extern "system" fn box_detour(least: usize, most: usize, vp: usize) -> usize {
    let original = BOX.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize, usize) -> usize = core::mem::transmute(original);
    let out = f(least, most, vp);
    if AT.load(Ordering::Acquire) == 0 || least == 0 || most == 0 || !plausible(vp) {
        return out;
    }
    if let Some(shift) = shift_at(vp) {
        let [lo, hi] = view_box(
            &rd::<[[f32; 4]; 4]>(vp + CAMERA),
            rd(vp + NEAR),
            rd(vp + FAR),
            [rd(vp + TAN_X), rd(vp + TAN_Y)],
            shift,
        );
        if lo.iter().chain(&hi).all(|v| v.is_finite()) {
            core::ptr::write_unaligned(least as *mut [f32; 4], lo);
            core::ptr::write_unaligned(most as *mut [f32; 4], hi);
        }
    }
    out
}

/// How far the corners at the distance `near` are.
fn corner(near: f32, tan: [f32; 2], shift: [f32; 2]) -> f32 {
    let [x, y] = [0, 1].map(|a| tan[a] * (1.0 + shift[a].abs()));
    libm::sqrtf(1.0 + x * x + y * y) * near
}

unsafe extern "system" fn radius_detour(flag: u32) -> usize {
    let original = RADIUS.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(u32) -> usize = core::mem::transmute(original);
    let out = f(flag);
    if flag & 0xFF != 0 || AT.load(Ordering::Acquire) == 0 {
        return out;
    }
    let base = viper_rt::hooks::game_base();
    let index = rd::<i32>(base + FRAME_INDEX);
    if !(0..4).contains(&index) {
        return out;
    }
    let vp = base + FRAME_VIEWPORTS + index as usize * FRAME_SIZE;
    if let Some(shift) = shift_at(vp) {
        let far = corner(rd(vp + NEAR), [rd(vp + TAN_X), rd(vp + TAN_Y)], shift);
        let at = base + RADIUS_AT;
        if far.is_finite() && far > rd::<f32>(at) && writable(at, 4) {
            core::ptr::write_volatile(at as *mut f32, far);
        }
    }
    out
}

/// Tells the game that the matrices of a context changed (as its own `UPLOAD` ends).
unsafe fn changed(base: usize, ctx: usize, block: usize, slot: u16) {
    let f: unsafe extern "system" fn(usize, u16, usize) = core::mem::transmute(base + CHANGED);
    f(ctx, slot, 0);
    let k = usize::from(slot >> 2);
    core::ptr::write_volatile((ctx + CTX_BLOCKS + 8 * k) as *mut usize, block);
    core::ptr::write_volatile((ctx + CTX_SIZES + 2 * k) as *mut u16, MATRICES_SIZE as u16);
    let flags = (ctx + CTX_FLAGS) as *mut u64;
    core::ptr::write_volatile(
        flags,
        core::ptr::read_volatile(flags) | 4096u64 << (slot & 3),
    );
}

/// What the projection adds without the shift of either eye (what is left is the jitter), or
/// `None`: it is not one of our two.
fn jitter_alone(added: [f32; 2], left: u32) -> Option<[f32; 2]> {
    if left == 0 {
        return None;
    }
    [1, 2].iter().find_map(|&eye| {
        let s = for_eye(left, eye);
        let j = [added[0] - s[0], added[1] - s[1]];
        // (The jitter is less than a pixel, or two of a small picture.)
        j.iter().all(|v| v.abs() < 0.01).then_some(j)
    })
}

/// The lights of skin and hair (these four kinds of tile) take what the projection adds for the
/// jitter alone and take it out again: the shift is out of there while they are drawn.
unsafe extern "system" fn tiles_detour(holder: usize, kind: i32) -> usize {
    let original = TILES.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, i32) -> usize = core::mem::transmute(original);
    let left = DRAWN.load(Ordering::Acquire);
    if left == 0
        || !matches!(kind, 8 | 17 | 26 | 27)
        || !TILES_OK.load(Ordering::Relaxed)
        || !plausible(holder)
    {
        return f(holder, kind);
    }
    let base = viper_rt::hooks::game_base();
    let ctx = rd::<usize>(holder);
    if !plausible(ctx) || !readable(ctx + CTX_NUMBER, 4) {
        return f(holder, kind);
    }
    let (number, slot) = (rd::<i32>(ctx + CTX_NUMBER), rd::<u16>(base + MATRICES_SLOT));
    // (No more blocks than fit before the next thing known there, `MATRICES_SLOT`.)
    let blocks = ((MATRICES_SLOT - MATRICES) / MATRICES_SIZE) as i32;
    if !(0..blocks).contains(&number) || slot == 0 {
        return f(holder, kind);
    }
    let block = base + MATRICES + number as usize * MATRICES_SIZE;
    let added = rd::<[f32; 2]>(block + ADDED);
    let Some(jitter) = jitter_alone(added, left) else {
        return f(holder, kind);
    };
    let at = (block + ADDED) as *mut [f32; 2];
    core::ptr::write_volatile(at, jitter);
    changed(base, ctx, block, slot);
    let out = f(holder, kind);
    core::ptr::write_volatile(at, added);
    changed(base, ctx, block, slot);
    TILES_DONE.fetch_add(1, Ordering::Relaxed);
    out
}

/// Places that read the tangents in the middle of a function: right after, they are made as much larger
/// as the shift asks for (never less than what is seen).
struct Tangents {
    rva: usize,
    /// The instructions there (whole ones, that run anywhere).
    code: &'static [u8],
    /// What was read: into which register, the viewport is in r14 (or rdx), which shift, and
    /// whether the value is in all four of the register.
    read: &'static [(u8, bool, usize, bool)],
}
const TANGENTS: [Tangents; 4] = [
    Tangents {
        rva: 0x0542_1F22,
        code: &[
            0xC4, 0xC1, 0x72, 0x59, 0x8E, 0xF0, 0x06, 0x00, 0x00, 0xC4, 0xC1, 0x7A, 0x59, 0x86,
            0xF4, 0x06, 0x00, 0x00,
        ],
        read: &[(1, true, SHIFT_X, false), (0, true, SHIFT_Y, false)],
    },
    Tangents {
        rva: 0x053B_6AF3,
        code: &[0xC4, 0xE2, 0x79, 0x18, 0x92, 0xF0, 0x06, 0x00, 0x00],
        read: &[(2, false, SHIFT_X, true)],
    },
    Tangents {
        rva: 0x053B_6B11,
        code: &[0xC4, 0xE2, 0x79, 0x18, 0x92, 0xF4, 0x06, 0x00, 0x00],
        read: &[(2, false, SHIFT_Y, true)],
    },
    Tangents {
        rva: 0x0004_6913,
        code: &[
            0xC4, 0xC1, 0x7A, 0x10, 0x86, 0xF4, 0x06, 0x00, 0x00, 0xC4, 0xC1, 0x7A, 0x10, 0xB6,
            0xF0, 0x06, 0x00, 0x00,
        ],
        read: &[(0, true, SHIFT_Y, false), (6, true, SHIFT_X, false)],
    },
];
const TANGENTS_MARK: u64 = u64::from_le_bytes(*b"VRLENS4\0");
/// In a page: its code (and the mark at `MARK_AT`, before it).
const PAGE_CODE: usize = 0x100;

/// The tangent in xmm`reg` times 1 + |shift|, for a perspective with a shift (else as it was). Uses
/// rax, the flags, xmm14 and xmm15.
fn widen(code: &mut Vec<u8>, (reg, r14, shift, all): (u8, bool, usize, bool)) {
    // cmp byte ptr [vp+0x714], 1
    code.extend_from_slice(if r14 {
        &[0x41, 0x80, 0xBE]
    } else {
        &[0x80, 0xBA]
    });
    code.extend_from_slice(&(PERSPECTIVE as u32).to_le_bytes());
    code.push(1);
    let mut skips = [0usize; 3];
    code.extend_from_slice(&[0x75, 0]); // jne out
    skips[0] = code.len();
    // mov eax, [vp+shift]; and eax, 0x7fffffff
    code.extend_from_slice(if r14 {
        &[0x41, 0x8B, 0x86]
    } else {
        &[0x8B, 0x82]
    });
    code.extend_from_slice(&(shift as u32).to_le_bytes());
    code.extend_from_slice(&[0x25, 0xFF, 0xFF, 0xFF, 0x7F]);
    code.extend_from_slice(&[0x74, 0]); // je out
    skips[1] = code.len();
    code.extend_from_slice(&[0x3D, 0x00, 0x00, 0x80, 0x40]); // cmp eax, 4.0
    code.extend_from_slice(&[0x77, 0]); // ja out
    skips[2] = code.len();
    code.extend_from_slice(&[0xC4, 0x61, 0x79, 0x6E, 0xF0]); // vmovd xmm14, eax
    code.extend_from_slice(&[0xB8, 0x00, 0x00, 0x80, 0x3F]); // mov eax, 1.0
    code.extend_from_slice(&[0xC4, 0x61, 0x79, 0x6E, 0xF8]); // vmovd xmm15, eax
    code.extend_from_slice(&[0xC4, 0x41, 0x0A, 0x58, 0xF7]); // vaddss xmm14, xmm14, xmm15
                                                             // vmulss reg, reg, xmm14
    let from = ((!reg & 0xF) << 3) | 2;
    code.extend_from_slice(&[0xC4, 0xC1, from, 0x59, 0xC6 | (reg & 7) << 3]);
    if all {
        // vbroadcastss reg, reg (xmm0 to xmm7)
        code.extend_from_slice(&[0xC4, 0xE2, 0x79, 0x18, 0xC0 | (reg & 7) << 3 | (reg & 7)]);
    }
    let end = code.len();
    for at in skips {
        code[at - 1] = (end - at) as u8;
    }
}

/// The page's code for a place: its instructions, the widening, and back to what follows.
fn tangents_code(t: &Tangents, back: usize) -> Vec<u8> {
    let mut code = Vec::from(t.code);
    // pushfq; push rax; sub rsp,0x40; vmovups [rsp],ymm14; vmovups [rsp+0x20],ymm15 (whole: what is
    // done to their lower half clears the upper one)
    code.extend_from_slice(&[0x9C, 0x50, 0x48, 0x83, 0xEC, 0x40]);
    code.extend_from_slice(&[0xC5, 0x7C, 0x11, 0x34, 0x24]);
    code.extend_from_slice(&[0xC5, 0x7C, 0x11, 0x7C, 0x24, 0x20]);
    for r in t.read {
        widen(&mut code, *r);
    }
    code.extend_from_slice(&[0xC5, 0x7C, 0x10, 0x7C, 0x24, 0x20]);
    code.extend_from_slice(&[0xC5, 0x7C, 0x10, 0x34, 0x24]);
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x40, 0x58, 0x9D]);
    // jmp qword ptr [rip+0]; the address
    code.extend_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code.extend_from_slice(&(back as u64).to_le_bytes());
    code
}

/// # Safety
/// The game's code as loaded, on a script run. The page stays for good and needs nothing of this DLL.
unsafe fn install_tangents(base: usize, t: &Tangents) -> Result<&'static str, String> {
    let site = base + t.rva;
    let mut got = Vec::new();
    if crate::camfind::read_bytes(site, t.code.len(), &mut got) != t.code.len() {
        return Err("not readable".into());
    }
    if got[0] == 0xE9 && got[5..] == t.code[5..] {
        let rel = i32::from_le_bytes([got[1], got[2], got[3], got[4]]);
        let to = (site as isize + 5 + rel as isize) as usize;
        return if page_mark(to.wrapping_sub(PAGE_CODE)) == Some(TANGENTS_MARK) {
            Ok("found")
        } else {
            Err("someone else's jump is there".into())
        };
    }
    if got != t.code {
        return Err("other code there".into());
    }
    if (site & 0xF) + 5 > 16 {
        return Err("it straddles a 16-byte line".into());
    }
    let page = alloc_near(site).ok_or("no free page near")?;
    let code = tangents_code(t, site + t.code.len());
    core::ptr::copy_nonoverlapping(code.as_ptr(), (page + PAGE_CODE) as *mut u8, code.len());
    core::ptr::write_volatile((page + MARK_AT) as *mut u64, TANGENTS_MARK);
    let rel = (page + PAGE_CODE) as i64 - (site as i64 + 5);
    let rel = i32::try_from(rel).map_err(|_| "page out of reach")?;
    let mut jump = [0xE9u8; 5];
    jump[1..].copy_from_slice(&rel.to_le_bytes());
    patch_line(site, &t.code[..5], &jump)?;
    Ok("in")
}

/// The call that makes four planes of a view from its tangents: (out, the camera in the viewport, the
/// tangents to a side, and up; four floats each).
const PLANES_CALL: usize = 0x009E_86FF;
const PLANES_TARGET: usize = 0x0537_B700;
const PLANES_MARK: u64 = u64::from_le_bytes(*b"VRLENS5\0");
/// In its page: where the call goes on.
const PLANES_ORIG: usize = 0x88;
/// The tangents times 1 + |shift| in our own stack, and the call with those. Assembled with GNU as
/// and checked with objdump:
/// sub rsp,0x48; cmp byte [rdx+0x654],1; jne 1f; xmm2 = the mask of a float without its sign; xmm3 = 1.0;
/// xmm0 = (|[rdx+0x638]| + 1) * [r8]; [rsp+0x20] = xmm0; xmm1 = (|[rdx+0x63c]| + 1) * [r9];
/// [rsp+0x30] = xmm1; r8 = rsp+0x20; r9 = rsp+0x30; 1: call [rip+0x17]; add rsp,0x48; ret.
const PLANES_CODE: [u8; 0x76] = [
    0x48, 0x83, 0xEC, 0x48, 0x80, 0xBA, 0x54, 0x06, 0x00, 0x00, 0x01, 0x75, 0x5E, 0xB8, 0xFF, 0xFF,
    0xFF, 0x7F, 0xC5, 0xF9, 0x6E, 0xD0, 0xC4, 0xE2, 0x79, 0x18, 0xD2, 0xB8, 0x00, 0x00, 0x80, 0x3F,
    0xC5, 0xF9, 0x6E, 0xD8, 0xC4, 0xE2, 0x79, 0x18, 0xDB, 0xC4, 0xE2, 0x79, 0x18, 0x82, 0x38, 0x06,
    0x00, 0x00, 0xC5, 0xF8, 0x54, 0xC2, 0xC5, 0xF8, 0x58, 0xC3, 0xC4, 0xC1, 0x78, 0x59, 0x00, 0xC5,
    0xF8, 0x29, 0x44, 0x24, 0x20, 0xC4, 0xE2, 0x79, 0x18, 0x8A, 0x3C, 0x06, 0x00, 0x00, 0xC5, 0xF0,
    0x54, 0xCA, 0xC5, 0xF0, 0x58, 0xCB, 0xC4, 0xC1, 0x70, 0x59, 0x09, 0xC5, 0xF8, 0x29, 0x4C, 0x24,
    0x30, 0x4C, 0x8D, 0x44, 0x24, 0x20, 0x4C, 0x8D, 0x4C, 0x24, 0x30, 0xFF, 0x15, 0x17, 0x00, 0x00,
    0x00, 0x48, 0x83, 0xC4, 0x48, 0xC3,
];

/// # Safety
/// As [`install_tangents`].
unsafe fn install_planes(base: usize) -> Result<&'static str, String> {
    let site = base + PLANES_CALL;
    let mut got = Vec::new();
    if crate::camfind::read_bytes(site, 5, &mut got) != 5 || got[0] != 0xE8 {
        return Err("no call there".into());
    }
    let old: [u8; 4] = [got[1], got[2], got[3], got[4]];
    let dest = (site as isize + 5 + i32::from_le_bytes(old) as isize) as usize;
    let page_of = dest.wrapping_sub(PAGE_CODE);
    if page_mark(page_of) == Some(PLANES_MARK) {
        return Ok("found");
    }
    if dest != base + PLANES_TARGET {
        return Err("the call goes somewhere else".into());
    }
    let page = alloc_near(site).ok_or("no free page near")?;
    let code = page + PAGE_CODE;
    core::ptr::copy_nonoverlapping(PLANES_CODE.as_ptr(), code as *mut u8, PLANES_CODE.len());
    core::ptr::write_volatile((code + PLANES_ORIG) as *mut usize, dest);
    core::ptr::write_volatile((page + MARK_AT) as *mut u64, PLANES_MARK);
    let rel = code as i64 - (site as i64 + 5);
    let rel = i32::try_from(rel).map_err(|_| "page out of reach")?;
    // (The call lies over two 16-byte lines; its address, the four bytes that change, is in one.)
    patch_line(site + 1, &old, &rel.to_le_bytes())?;
    Ok("in")
}

/// The picture (128 x 72, made by the processor) in which the game looks for what hides what: the
/// function that sets up its projection (+0xB281F0) works on a copy (rbx) of the viewport it is given
/// (rdi) and adds the shifts of both, so it counts it twice. The picture is then moved by one more shift,
/// and what is at the nose's side and at the top of the view falls outside of it and can be taken for
/// hidden (a tree came and went). Read in the function's code (1.0.2.1):
/// `vaddss xmm1,xmm1,[rbx+0x6FC]`, `vaddss xmm0,xmm0,[rbx+0x6F8]`, then the same two of rdi.
const HIDING: [(usize, [u8; 8]); 2] = [
    (
        0x00B2_82C8,
        [0xC5, 0xF2, 0x58, 0x8B, 0xFC, 0x06, 0x00, 0x00],
    ),
    (
        0x00B2_82D0,
        [0xC5, 0xFA, 0x58, 0x83, 0xF8, 0x06, 0x00, 0x00],
    ),
];
/// What follows them, looked at to know the place: the same two of the viewport given (rdi).
const HIDING_NEXT: [u8; 16] = [
    0xC5, 0xF2, 0x58, 0x8F, 0xFC, 0x06, 0x00, 0x00, 0xC5, 0xFA, 0x58, 0x87, 0xF8, 0x06, 0x00, 0x00,
];
/// An instruction of eight bytes that does nothing (nop dword ptr [rax+rax+0]).
const NOTHING: [u8; 8] = [0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00];

/// Which of the two still add the copy's shift, or `None`: not the code known.
fn hiding_left(code: &[u8]) -> Option<[bool; 2]> {
    if code.len() != 32 || code[16..] != HIDING_NEXT {
        return None;
    }
    let mut left = [false; 2];
    for (k, l) in left.iter_mut().enumerate() {
        let now = &code[8 * k..8 * k + 8];
        *l = now == HIDING[k].1;
        if !*l && now != NOTHING {
            return None;
        }
    }
    Some(left)
}

/// Takes the copy's two additions out. They add 0 for a view without a shift, and the game was not seen
/// to put one on any view itself, so it is as it was then, and this can stay in after an unload.
///
/// # Safety
/// As [`install_tangents`].
unsafe fn install_hiding(base: usize) -> Result<&'static str, String> {
    let mut got = Vec::new();
    crate::camfind::read_bytes(base + HIDING[0].0, 32, &mut got);
    let left = hiding_left(&got).ok_or("other code there")?;
    for ((rva, code), left) in HIDING.iter().zip(left) {
        if left {
            patch_line(base + rva, code, &NOTHING).map_err(|e| format!("at {rva:#x}: {e}"))?;
        }
    }
    Ok(if left == [false; 2] { "found" } else { "in" })
}

/// Whether the code at `at` calls `to`.
fn calls(code: &[u8], at: usize, to: usize) -> bool {
    code.windows(5).enumerate().any(|(k, w)| {
        let rel = i32::from_le_bytes([w[1], w[2], w[3], w[4]]);
        w[0] == 0xE8 && (at + k + 5).wrapping_add(rel as isize as usize) == to
    })
}

/// A shift is wanted: the places that forget it are to be seen to ([`install`], once).
pub fn wanted() -> bool {
    WANTED.load(Ordering::Relaxed) != 0
}

/// Puts everything above in, each by itself: one that is not as known is left as it is. What was done,
/// for the log.
///
/// # Safety
/// The game's code as loaded, on a script run.
pub unsafe fn install() -> String {
    let base = viper_rt::hooks::game_base();
    if base == 0 {
        return "no game".into();
    }
    let say = |r: Result<&'static str, String>| match r {
        Ok(how) => String::from(how),
        Err(e) => format!("NOT in ({e})"),
    };
    let mut upload = Vec::new();
    crate::camfind::read_bytes(base + UPLOAD, UPLOAD_LEN, &mut upload);
    let known = calls(&upload, base + UPLOAD, base + CHANGED)
        && readable(base + MATRICES, MATRICES_SIZE)
        && readable(base + MATRICES_SLOT, 2);
    let tiles = if known {
        TILES.install(tiles_detour as *const () as usize)
    } else {
        Err("the function that says the matrices changed is not where it was".into())
    };
    TILES_OK.store(tiles.is_ok(), Ordering::Release);
    let globals = readable(base + FRAME_VIEWPORTS, 4 * FRAME_SIZE)
        && readable(base + FRAME_INDEX, 4)
        && readable(base + RADIUS_AT, 4);
    let radius = if globals {
        RADIUS.install(radius_detour as *const () as usize)
    } else {
        Err("its values are not there".into())
    };
    let mut s = format!(
        "box {}, corners {}, planes {}, skin and hair {}, what hides {}, tangents",
        say(BOX.install(box_detour as *const () as usize)),
        say(radius),
        say(install_planes(base)),
        say(tiles),
        say(install_hiding(base)),
    );
    for t in &TANGENTS {
        s.push_str(&format!(" {}", say(install_tangents(base, t))));
    }
    s
}

/// For the log: the shift asked for the left eye, and what was done with it.
pub fn note() -> String {
    let [x, y] = unpacked(WANTED.load(Ordering::Relaxed));
    format!(
        "shift ({x:+.4}, {y:+.4}) for the left eye, frames {} (refused {}), skin and hair {}",
        FRAMES.load(Ordering::Relaxed),
        REFUSED.load(Ordering::Relaxed),
        TILES_DONE.load(Ordering::Relaxed)
    )
}

/// On unload, once the viewport's hook no longer runs: the viewport as the game had it.
pub fn unload() {
    set(None);
    clear();
    BOX.release();
    RADIUS.release();
    TILES.release();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Quest 3's left eye, about (54 out, 42 in, 44 up, 55 down).
    fn quest() -> [f32; 4] {
        [-54f32, 42.0, 44.0, -55.0].map(f32::to_radians)
    }

    #[test]
    fn the_shift_puts_the_edges_where_the_eye_sees_to() {
        let s = shift_of(quest()).unwrap();
        assert!(
            (s[0] + 0.209).abs() < 0.002 && (s[1] + 0.193).abs() < 0.002,
            "{s:?}"
        );
        let [l, r, u, d] = quest().map(libm::tanf);
        let (tx, ty) = ((r - l) / 2.0, (u - d) / 2.0);
        for (at, tan, shift, edge) in [
            (l, tx, s[0], -1.0),
            (r, tx, s[0], 1.0),
            (u, ty, s[1], 1.0),
            (d, ty, s[1], -1.0),
        ] {
            assert!((at / tan - shift - edge).abs() < 1e-5);
        }
        // The same to both sides (every host before), and what is no view.
        assert!(shift_of([-0.8, 0.8, 0.7, -0.7]).is_none());
        assert!(shift_of([0.0; 4]).is_none());
        assert!(shift_of([f32::NAN; 4]).is_none());
        assert!(shift_of([-1.4, 0.05, 0.7, -0.7]).is_none());
    }

    #[test]
    fn the_host_is_told_what_is_drawn() {
        let left = packed(shift_of(quest()).unwrap());
        let [x, y] = unpacked(left);
        assert!((x + 0.209).abs() < 0.002 && (y + 0.193).abs() < 0.002);
        assert_eq!(for_eye(left, 1), [x, y]);
        assert_eq!(for_eye(left, 2), [-x, y]);
        assert_eq!(for_eye(left, 0), [0.0; 2]);
        // What is told again is the same number: what is written is what the host reads.
        for eye in [1, 2] {
            let s = for_eye(left, eye);
            assert_eq!(unpacked(packed(s)), s);
        }
        // None is told as such, and is not what a mod that knows nothing of this leaves there.
        assert_eq!(packed([0.0; 2]), 1);
        assert_eq!(unpacked(1), [0.0; 2]);
    }

    #[test]
    fn the_box_holds_all_that_is_seen() {
        let cam = [
            [0.8f32, 0.6, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.6, -0.8, 0.0, 0.0],
            [10.0, 20.0, 30.0, 1.0],
        ];
        let (tan, shift) = ([1.138f32, 1.197], [-0.209f32, -0.193]);
        let [lo, hi] = view_box(&cam, 0.05, 100.0, tan, shift);
        let mut seen = [[f32::MAX; 3], [f32::MIN; 3]];
        for z in [0.05f32, 100.0] {
            for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                for k in 0..3 {
                    let v = cam[3][k]
                        + z * (cam[0][k] * (a + shift[0]) * tan[0]
                            + cam[1][k] * (b + shift[1]) * tan[1]
                            - cam[2][k]);
                    seen[0][k] = seen[0][k].min(v);
                    seen[1][k] = seen[1][k].max(v);
                }
            }
        }
        for k in 0..3 {
            assert!((lo[k] - seen[0][k]).abs() < 1e-2 && (hi[k] - seen[1][k]).abs() < 1e-2);
        }
        assert!(corner(1.0, tan, shift) > corner(1.0, tan, [0.0; 2]));
    }

    #[test]
    fn the_shift_is_told_from_the_jitter() {
        let left = packed([-0.209, -0.193]);
        for eye in [1, 2] {
            let s = for_eye(left, eye);
            let j = jitter_alone([s[0] + 0.0004, s[1] - 0.0007], left).unwrap();
            assert!((j[0] - 0.0004).abs() < 1e-6 && (j[1] + 0.0007).abs() < 1e-6);
        }
        // A view without it (a mirror, a shadow), or none wanted: left alone.
        assert!(jitter_alone([0.0004, 0.0007], left).is_none());
        assert!(jitter_alone([f32::NAN; 2], left).is_none());
        assert!(jitter_alone([0.0; 2], 0).is_none());
    }

    #[test]
    fn the_shift_is_counted_once_for_what_hides() {
        for (rva, code) in &HIDING {
            assert!((rva & 0xF) + code.len() <= 16);
        }
        assert_eq!(HIDING[1].0, HIDING[0].0 + 8);
        let mut code = [HIDING[0].1, HIDING[1].1].concat();
        code.extend_from_slice(&HIDING_NEXT);
        assert_eq!(hiding_left(&code), Some([true; 2]));
        // Done by a copy of the mod before this one, whole or by half.
        code[..8].copy_from_slice(&NOTHING);
        assert_eq!(hiding_left(&code), Some([false, true]));
        code[8..16].copy_from_slice(&NOTHING);
        assert_eq!(hiding_left(&code), Some([false; 2]));
        // Anything else is not touched.
        code[3] ^= 1;
        assert!(hiding_left(&code).is_none());
        assert!(hiding_left(&[]).is_none());
    }

    #[test]
    fn a_call_is_found_by_where_it_goes() {
        let mut code = [0x90u8; 32];
        code[7] = 0xE8;
        code[8..12].copy_from_slice(&(-0x100i32).to_le_bytes());
        assert!(calls(&code, 0x1000, 0x1000 + 12 - 0x100));
        assert!(!calls(&code, 0x1000, 0x1000));
    }

    #[test]
    fn the_sites_can_be_patched_at_once() {
        for t in &TANGENTS {
            assert!((t.rva & 0xF) + 5 <= 16 && t.code.len() >= 5, "{:x}", t.rva);
        }
        assert!(((PLANES_CALL + 1) & 0xF) + 4 <= 16);
        // call [rip+0x17] at 0x6b (next 0x71) reads where the call goes on; jne goes there.
        assert_eq!(&PLANES_CODE[0x6B..0x6D], &[0xFF, 0x15]);
        assert_eq!(0x71 + PLANES_CODE[0x6D] as usize, PLANES_ORIG);
        assert_eq!(0x0D + PLANES_CODE[0x0C] as usize, 0x6B);
    }

    /// The pages' code, run: with the viewport in rdx (the only one a test can call with).
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    #[test]
    fn the_tangents_are_widened_when_run() {
        extern "C" {
            fn mmap(at: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
        }
        let t = &TANGENTS[1];
        // SAFETY: a page of our own; the code reads the viewport in rdx and gives xmm2.
        unsafe {
            let page = mmap(0, 0x1000, 7, 0x22, -1, 0);
            assert!(!page.is_null() && page as isize != -1);
            let back = page as usize + 0x800;
            let code = tangents_code(t, back);
            core::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            // vmovaps xmm0, xmm2; ret
            core::ptr::copy_nonoverlapping(
                [0xC5u8, 0xF8, 0x28, 0xC2, 0xC3].as_ptr(),
                back as *mut u8,
                5,
            );
            let run = |vp: &[f32; 0x200]| -> [f32; 4] {
                let out: core::arch::x86_64::__m128;
                core::arch::asm!(
                    "call {f}",
                    f = in(reg) page,
                    in("rdx") vp.as_ptr(),
                    out("xmm0") out,
                    out("xmm2") _,
                );
                core::mem::transmute(out)
            };
            if !std::is_x86_feature_detected!("avx") {
                return;
            }
            let mut vp = [0f32; 0x200];
            vp[TAN_X / 4] = 1.138;
            assert_eq!(run(&vp), [1.138; 4]);
            vp[PERSPECTIVE / 4] = f32::from_bits(1);
            assert_eq!(run(&vp), [1.138; 4]);
            vp[SHIFT_X / 4] = -0.209;
            let got = run(&vp);
            assert!(
                got.iter().all(|v| (v - 1.138 * 1.209).abs() < 1e-5),
                "{got:?}"
            );
        }
    }
}
