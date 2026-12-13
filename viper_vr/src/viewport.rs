//! The frame the game makes its main viewport from (0.9.57, research for "use the game's
//! first-person camera in VR", step 2).
//!
//! In build 1.0.2.1 the game copies the frame of the camera it draws each tick and makes the main
//! viewport from the copy with one call: image +0x4A24896 `call` image +0x874E80 (`rcx` the
//! viewport, `rdx` the copy: a matrix, then at +0x50 the vertical field of view in degrees, near
//! and far). Found by larp (GPL-3, v1.3.1-rc.1, `larp-hle` `fov.rs`), which widens the copy's
//! field of view there; the projection, culling, the upscaler and frame generation all follow the
//! viewport, and the game's own camera is not written, so nothing builds up from frame to frame.
//! That makes it the place to put the headset's pose on the game's own first-person camera.
//!
//! Here the call is sent through a small page of our own next to the game's image: it calls this
//! copy of the mod (if one is loaded) and then whatever the call went to before (the game's
//! function, or larp's hook if a larp that has one is in front). The page outlives a hot reload:
//! the next copy finds it from the call's target and points it at itself; on unload it is pointed
//! at nothing, so the game's call goes straight through.
//!
//! This version only learns the frame: Ctrl+Alt+J puts the hook in (the first time) and
//! copies the frame of the next call for the log, next to the camera the game reports; and
//! Ctrl+Alt+V cycles a test on the copy (turned 30 degrees about the world's up, then lifted
//! half a metre, then off) to see that the picture follows it.

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// The call that makes the main viewport and the function it calls (image offsets, 1.0.2.1).
const CALL_RVA: usize = 0x4A2_4896;
const TARGET_RVA: usize = 0x87_4E80;
/// In the frame: the vertical field of view (degrees, f32).
pub const FRAME_FOV: usize = 0x50;

/// The page: code at 0, the mod's function at `FN_SLOT` (0: none), where to go on at
/// `ORIG_SLOT`, and the mark at `MARK_AT`.
const PAGE: usize = 0x1000;
const FN_SLOT: usize = 0x80;
const ORIG_SLOT: usize = 0x88;
const MARK_AT: usize = 0x90;
const MARK: u64 = u64::from_le_bytes(*b"VRVIEW1\0");

/// push rcx, rdx, r8, r9; sub rsp,0x68; keep xmm0-3; rax = [FN_SLOT]; if rax: call rax (rcx, rdx
/// as the game gave them); put xmm0-3 and the registers back; jmp [ORIG_SLOT]. Assembled with GNU
/// as and checked with objdump (the two rip offsets point at 0x80 and 0x88).
const CODE: [u8; 0x50] = [
    0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x48, 0x83, 0xEC, 0x68, 0x0F, 0x11, 0x44, 0x24, 0x20, 0x0F,
    0x11, 0x4C, 0x24, 0x30, 0x0F, 0x11, 0x54, 0x24, 0x40, 0x0F, 0x11, 0x5C, 0x24, 0x50, 0x48, 0x8B,
    0x05, 0x5B, 0x00, 0x00, 0x00, 0x48, 0x85, 0xC0, 0x74, 0x02, 0xFF, 0xD0, 0x0F, 0x10, 0x44, 0x24,
    0x20, 0x0F, 0x10, 0x4C, 0x24, 0x30, 0x0F, 0x10, 0x54, 0x24, 0x40, 0x0F, 0x10, 0x5C, 0x24, 0x50,
    0x48, 0x83, 0xC4, 0x68, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0xFF, 0x25, 0x38, 0x00, 0x00, 0x00,
];

/// Bytes of the frame copied for the log.
const DUMP: usize = 0x100;

static PAGE_AT: AtomicUsize = AtomicUsize::new(0);
static IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
/// Frames still to copy (0 or 1), and whether the copy is ready for the log.
static WANT_DUMP: AtomicU32 = AtomicU32::new(0);
static DUMP_READY: AtomicU32 = AtomicU32::new(0);
static DUMP_WORDS: [AtomicU32; DUMP / 4] = [const { AtomicU32::new(0) }; DUMP / 4];
static DUMP_FRAME: AtomicUsize = AtomicUsize::new(0);
static DUMP_VIEWPORT: AtomicUsize = AtomicUsize::new(0);
static DUMP_CALLS: AtomicU64 = AtomicU64::new(0);
/// The test on the copy: 0 off, 1 turned, 2 lifted. And how many calls it changed / refused.
static TEST: AtomicU32 = AtomicU32::new(0);
static TEST_DONE: AtomicU64 = AtomicU64::new(0);
static TEST_REFUSED: AtomicU64 = AtomicU64::new(0);

pub const TEST_OFF: u32 = 0;
pub const TEST_TURN: u32 = 1;
pub const TEST_LIFT: u32 = 2;
/// aer1: the place swings +-SWING_M along the frame's right axis every frame (eyes alternating).
pub const TEST_SWING: u32 = 3;
const SWING_M: f32 = 0.032;
/// VRG1: the eye this frame is drawn for (0 none, 1 left, 2 right), written before the count.
const STAMP_EYE: usize = 52;
/// aer2: while this file exists the swing test is on (test only; no keys needed).
const SWING_FILE: &str = "viper_vr_pruebas\\aer\\ojos_alternos.on";
/// The swing test was turned on by the file (so its removal turns it off).
static SWING_BY_FILE: AtomicU32 = AtomicU32::new(0);
const TURN_DEG: f32 = 30.0;
const LIFT_M: f32 = 0.5;

/// The headset's movement put on the frame's place (0.9.58, lead.rs): on or off, the offset in
/// world metres (f32 bits), and how many calls it changed / refused.
static OFF_ON: AtomicU32 = AtomicU32::new(0);
static OFF_V: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static OFF_DONE: AtomicU64 = AtomicU64::new(0);
static OFF_REFUSED: AtomicU64 = AtomicU64::new(0);
/// The frame's place as the game made it (before any offset), f32 bits, and calls seen.
static SEEN_AT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static SEEN_N: AtomicU64 = AtomicU64::new(0);
/// The host's game block (VRG1, lib.rs) and the headset pose last applied to the camera
/// (its seq, 0: none): each frame built here is stamped there for the host (agreed with the
/// larp/host thread): offset 32 the pose seq, 36 the frame's vertical fov (degrees), 40 a count
/// of frames, written last.
static GAME_BLOCK: AtomicUsize = AtomicUsize::new(0);
static APPLIED_SEQ: AtomicU32 = AtomicU32::new(0);
static STAMPS: AtomicU32 = AtomicU32::new(0);
const GAME_MAGIC: u32 = 0x3147_5256;
const STAMP_SEQ: usize = 32;
const STAMP_FOV: usize = 36;
const STAMP_COUNT: usize = 40;

/// The host's game block, once open (0: none).
pub fn set_game_block(base: usize) {
    GAME_BLOCK.store(base, Ordering::Release);
}

/// The headset pose the camera was last turned with (0: none).
pub fn set_applied_seq(seq: u32) {
    APPLIED_SEQ.store(seq, Ordering::Release);
}

/// Frames stamped for the host so far.
pub fn stamps() -> u32 {
    STAMPS.load(Ordering::Relaxed)
}

/// A vertical fov as degrees (a value under 3.2 is taken as radians).
fn fov_degrees(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else if v < 3.2 {
        v.to_degrees()
    } else {
        v
    }
}

/// Stamps the frame being built for the host.
unsafe fn stamp(frame: usize, eye: u32) {
    let base = GAME_BLOCK.load(Ordering::Acquire);
    if base == 0 || core::ptr::read_volatile(base as *const u32) != GAME_MAGIC {
        return;
    }
    let fov = fov_degrees(core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32));
    core::ptr::write_volatile(
        (base + STAMP_SEQ) as *mut u32,
        APPLIED_SEQ.load(Ordering::Acquire),
    );
    core::ptr::write_volatile((base + STAMP_FOV) as *mut u32, fov.to_bits());
    core::ptr::write_volatile((base + STAMP_EYE) as *mut u32, eye);
    let n = STAMPS.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    // SAFETY: aligned u32 in the shared block; written last, with Release, for the host.
    (*((base + STAMP_COUNT) as *const AtomicU32)).store(n, Ordering::Release);
}

/// The callback, from the game's render path: (viewport, frame copy).
unsafe extern "system" fn making_viewport(viewport: usize, frame: usize) {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let n = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
    if n % 120 == 0 {
        poll_swing_file();
    }
    if frame != 0 {
        let eye = if TEST.load(Ordering::Relaxed) == TEST_SWING {
            eye_of(n)
        } else {
            0
        };
        stamp(frame, eye);
        if WANT_DUMP.load(Ordering::Acquire) != 0 && DUMP_READY.load(Ordering::Acquire) == 0 {
            for (i, w) in DUMP_WORDS.iter().enumerate() {
                // SAFETY: the game's local copy of the camera frame; 0x100 bytes stay inside
                // the caller's stack frame (the copy is followed by more locals).
                w.store(
                    core::ptr::read_unaligned((frame + i * 4) as *const u32),
                    Ordering::Relaxed,
                );
            }
            DUMP_FRAME.store(frame, Ordering::Relaxed);
            DUMP_VIEWPORT.store(viewport, Ordering::Relaxed);
            DUMP_CALLS.store(n, Ordering::Relaxed);
            WANT_DUMP.store(0, Ordering::Release);
            DUMP_READY.store(1, Ordering::Release);
        }
        // SAFETY: as above; the matrix is the first 0x40 bytes of the copy.
        let m = core::ptr::read_unaligned(frame as *const [f32; 16]);
        for (w, v) in SEEN_AT.iter().zip([m[12], m[13], m[14]]) {
            w.store(v.to_bits(), Ordering::Relaxed);
        }
        SEEN_N.fetch_add(1, Ordering::Relaxed);
        if OFF_ON.load(Ordering::Acquire) != 0 {
            let v: [f32; 3] =
                core::array::from_fn(|k| f32::from_bits(OFF_V[k].load(Ordering::Relaxed)));
            match offset_by(m, v) {
                Some(out) => {
                    // SAFETY: as above; only the place (m[12..15]) changes.
                    core::ptr::write_unaligned(frame as *mut [f32; 16], out);
                    OFF_DONE.fetch_add(1, Ordering::Relaxed);
                }
                None => {
                    OFF_REFUSED.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        match TEST.load(Ordering::Relaxed) {
            TEST_OFF => {}
            t => {
                // SAFETY: as above; only the matrix (0x40 bytes) is changed.
                let m = core::ptr::read_unaligned(frame as *const [f32; 16]);
                match tested(m, t, n) {
                    Some(out) => {
                        core::ptr::write_unaligned(frame as *mut [f32; 16], out);
                        TEST_DONE.fetch_add(1, Ordering::Relaxed);
                    }
                    None => {
                        TEST_REFUSED.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
}

/// The matrix with the test applied, if its first three rows are an orthonormal basis (rows of
/// four floats: three axes, then the place); `None` otherwise (layout not as thought: left alone).
fn tested(m: [f32; 16], test: u32, n: u64) -> Option<[f32; 16]> {
    if !basis_ok(&m) {
        return None;
    }
    let mut out = m;
    match test {
        TEST_TURN => {
            let (s, co) = libm::sincosf(TURN_DEG.to_radians());
            for r in 0..3 {
                let (x, y) = (m[r * 4], m[r * 4 + 1]);
                out[r * 4] = x * co - y * s;
                out[r * 4 + 1] = x * s + y * co;
            }
        }
        TEST_LIFT => out[14] += LIFT_M,
        TEST_SWING => {
            let s = if eye_of(n) == 2 { SWING_M } else { -SWING_M };
            for k in 0..3 {
                out[12 + k] += s * m[k];
            }
        }
        _ => return None,
    }
    Some(out)
}

/// aer2: turns the swing test on while `SWING_FILE` exists, off when the file that turned it on
/// is gone. Never touches another test.
fn poll_swing_file() {
    type Attr = unsafe extern "system" fn(*const u16) -> u32;
    let Some(f) = proc("GetFileAttributesW") else {
        return;
    };
    let mut w: alloc::vec::Vec<u16> = SWING_FILE.encode_utf16().collect();
    w.push(0);
    // SAFETY: GetFileAttributesW takes a NUL-terminated wide path and only reads it.
    let there = unsafe { (core::mem::transmute::<_, Attr>(f))(w.as_ptr()) } != u32::MAX;
    let cur = TEST.load(Ordering::Relaxed);
    if there && cur == TEST_OFF {
        TEST.store(TEST_SWING, Ordering::Relaxed);
        SWING_BY_FILE.store(1, Ordering::Relaxed);
    } else if !there && cur == TEST_SWING && SWING_BY_FILE.swap(0, Ordering::Relaxed) == 1 {
        TEST.store(TEST_OFF, Ordering::Relaxed);
    }
}

/// The eye a call is drawn for while the swing test is on: odd calls right (2), even left (1).
fn eye_of(n: u64) -> u32 {
    if n & 1 == 1 {
        2
    } else {
        1
    }
}

/// The first three rows are an orthonormal basis (rows of four floats: three axes, then the place).
fn basis_ok(m: &[f32; 16]) -> bool {
    let row = |r: usize| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (a, b, c) = (row(0), row(1), row(2));
    [a, b, c].iter().all(|v| (dot(*v, *v) - 1.0).abs() <= 0.02)
        && dot(a, b).abs() <= 0.02
        && dot(a, c).abs() <= 0.02
        && dot(b, c).abs() <= 0.02
        && m[12..15].iter().all(|v| v.is_finite())
}

/// The matrix with its place moved by `v` (world metres), if it reads as a camera frame and `v`
/// is small (under 2 m).
fn offset_by(m: [f32; 16], v: [f32; 3]) -> Option<[f32; 16]> {
    let len = libm::sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    if !basis_ok(&m) || !len.is_finite() || len > 2.0 {
        return None;
    }
    let mut out = m;
    for k in 0..3 {
        out[12 + k] += v[k];
    }
    Some(out)
}

/// Hooks the call if it is not yet (0.9.58: the headset's movement needs it with VR on).
pub fn ensure() -> Result<&'static str, String> {
    // SAFETY: on the home thread; patches one call of the game the first time.
    unsafe { install() }
}

/// The headset's movement to put on the frame's place every call (world metres), or `None`.
pub fn set_offset(v: Option<[f32; 3]>) {
    match v {
        Some(v) if v.iter().all(|x| x.is_finite()) => {
            for (w, x) in OFF_V.iter().zip(v) {
                w.store(x.to_bits(), Ordering::Relaxed);
            }
            OFF_ON.store(1, Ordering::Release);
        }
        _ => OFF_ON.store(0, Ordering::Release),
    }
}

/// The frame's place as the game last made it (before the offset), and the calls seen so far.
pub fn seen() -> (Option<[f32; 3]>, u64) {
    let n = SEEN_N.load(Ordering::Relaxed);
    let at: [f32; 3] = core::array::from_fn(|k| f32::from_bits(SEEN_AT[k].load(Ordering::Relaxed)));
    ((n > 0 && at.iter().all(|v| v.is_finite())).then_some(at), n)
}

pub fn offset_note() -> String {
    format!(
        "headset movement on the viewport: {} (frames moved {}, refused {}, calls {}; frame test {} by file {}, changed {})",
        if OFF_ON.load(Ordering::Relaxed) != 0 {
            "on"
        } else {
            "off"
        },
        OFF_DONE.load(Ordering::Relaxed),
        OFF_REFUSED.load(Ordering::Relaxed),
        SEEN_N.load(Ordering::Relaxed),
        TEST.load(Ordering::Relaxed),
        SWING_BY_FILE.load(Ordering::Relaxed),
        TEST_DONE.load(Ordering::Relaxed)
    )
}

fn proc(name: &str) -> Option<*const c_void> {
    crate::pose::kernel_proc(name)
}

/// Puts the hook in, or finds the page a previous copy left and points it at this copy.
///
/// # Safety
/// Patches the game's code (one call's target, written in one 16-byte locked store).
unsafe fn install() -> Result<&'static str, String> {
    if PAGE_AT.load(Ordering::Acquire) != 0 {
        return Ok("already in");
    }
    let base = viper_rt::hooks::game_base();
    if base == 0 {
        return Err("game image not linked".into());
    }
    let site = base + CALL_RVA;
    let op = core::ptr::read_volatile(site as *const u8);
    if op != 0xE8 {
        return Err(format!(
            "no call at the viewport's call site (byte {op:#04x}): another build?"
        ));
    }
    let rel = core::ptr::read_unaligned((site + 1) as *const i32);
    let dest = (site as isize + 5 + rel as isize) as usize;
    if mark_at(dest) {
        core::ptr::write_volatile(
            (dest + FN_SLOT) as *mut usize,
            making_viewport as *const () as usize,
        );
        PAGE_AT.store(dest, Ordering::Release);
        return Ok("found the page of a previous copy");
    }
    let how = if dest == base + TARGET_RVA {
        "in front of the game's function"
    } else {
        // larp 1.3.1's field-of-view hook (or another mod's) is there: go on to it.
        "in front of a hook already there (larp's field of view?)"
    };
    if (site & 0xF) + 5 > 16 {
        return Err("the call straddles a 16-byte line".into());
    }
    let page = alloc_near(site).ok_or("no free page within 2 GB of the game's code")?;
    core::ptr::copy_nonoverlapping(CODE.as_ptr(), page as *mut u8, CODE.len());
    core::ptr::write_volatile((page + ORIG_SLOT) as *mut usize, dest);
    core::ptr::write_volatile(
        (page + FN_SLOT) as *mut usize,
        making_viewport as *const () as usize,
    );
    core::ptr::write_volatile((page + MARK_AT) as *mut u64, MARK);
    let new_rel = page as i64 - (site as i64 + 5);
    if new_rel < i32::MIN as i64 || new_rel > i32::MAX as i64 {
        return Err("page out of reach".into());
    }
    patch_rel(site, rel, new_rel as i32)?;
    PAGE_AT.store(page, Ordering::Release);
    Ok(how)
}

fn mark_at(p: usize) -> bool {
    if p == 0 {
        return false;
    }
    let mut got = alloc::vec::Vec::new();
    crate::camfind::read_bytes(p + MARK_AT, 8, &mut got) == 8
        && u64::from_le_bytes([
            got[0], got[1], got[2], got[3], got[4], got[5], got[6], got[7],
        ]) == MARK
}

/// A page of executable memory within reach of a rel32 from `site`.
unsafe fn alloc_near(site: usize) -> Option<usize> {
    type Alloc = unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut u8;
    let alloc: Alloc = core::mem::transmute(proc("VirtualAlloc")?);
    let gran = 0x1_0000usize;
    let start = site & !(gran - 1);
    // Below the image first (it is usually free there), then above.
    for k in 1..0x7000usize {
        for want in [start.checked_sub(k * gran), start.checked_add(k * gran)] {
            let Some(want) = want else { continue };
            // MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE (the slots change at run time).
            let got = alloc(want as *const c_void, PAGE, 0x3000, 0x40) as usize;
            if got != 0 {
                let d = got as i64 - (site as i64 + 5);
                if d > i32::MIN as i64 + 0x1000 && d < i32::MAX as i64 - 0x1000 {
                    return Some(got);
                }
            }
        }
    }
    None
}

/// Changes the call's rel32 from `old` to `new` with one locked 16-byte compare-and-swap over the
/// line holding the whole instruction (a thread running the call sees the old or the new one).
unsafe fn patch_rel(site: usize, old: i32, new: i32) -> Result<(), String> {
    type Protect = unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32;
    type Flush = unsafe extern "system" fn(*mut c_void, *const c_void, usize) -> i32;
    type Cur = unsafe extern "system" fn() -> *mut c_void;
    let protect: Protect = core::mem::transmute(proc("VirtualProtect").ok_or("no VirtualProtect")?);
    let line = site & !0xF;
    let mut was = 0u32;
    if protect(line as *const c_void, 16, 0x40, &mut was) == 0 {
        return Err("VirtualProtect refused".into());
    }
    let cur = [
        core::ptr::read_volatile(line as *const u64),
        core::ptr::read_volatile((line + 8) as *const u64),
    ];
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&cur[0].to_le_bytes());
    bytes[8..].copy_from_slice(&cur[1].to_le_bytes());
    let off = site - line + 1;
    let ok_before = bytes[off..off + 4] == old.to_le_bytes();
    let mut done = false;
    if ok_before {
        bytes[off..off + 4].copy_from_slice(&new.to_le_bytes());
        let lo = u64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8]));
        let hi = u64::from_le_bytes(bytes[8..].try_into().unwrap_or([0; 8]));
        done = cas16(line, cur[0], cur[1], lo, hi);
    }
    let mut ignore = 0u32;
    protect(line as *const c_void, 16, was, &mut ignore);
    if let (Some(f), Some(c)) = (proc("FlushInstructionCache"), proc("GetCurrentProcess")) {
        let f: Flush = core::mem::transmute(f);
        let c: Cur = core::mem::transmute(c);
        f(c(), line as *const c_void, 16);
    }
    if done {
        Ok(())
    } else {
        Err("the call changed while it was patched".into())
    }
}

/// lock cmpxchg16b at `p` (16-byte aligned): true if it held (old_lo, old_hi) and now holds the new.
unsafe fn cas16(p: usize, old_lo: u64, old_hi: u64, new_lo: u64, new_hi: u64) -> bool {
    let ok: u8;
    core::arch::asm!(
        "mov {keep}, rbx",
        "mov rbx, {nlo}",
        "lock cmpxchg16b xmmword ptr [{p}]",
        "sete {ok}",
        "mov rbx, {keep}",
        p = in(reg) p,
        nlo = in(reg) new_lo,
        keep = out(reg) _,
        ok = out(reg_byte) ok,
        inout("rax") old_lo => _,
        inout("rdx") old_hi => _,
        in("rcx") new_hi,
    );
    ok != 0
}

/// Ctrl+Alt+J: the hook in (first time) and the next frame copied for the log.
pub fn dump() -> String {
    // SAFETY: on the home thread; patches one call of the game the first time.
    let how = match unsafe { install() } {
        Ok(h) => h,
        Err(e) => return format!("not hooked: {e}"),
    };
    DUMP_READY.store(0, Ordering::Release);
    WANT_DUMP.store(1, Ordering::Release);
    format!(
        "hook {how}; copying the next frame ({} calls so far)",
        CALLS.load(Ordering::Relaxed)
    )
}

/// Ctrl+Alt+V: the next test (off, turned, lifted). Returns the new one and a note.
pub fn next_test() -> (u32, String) {
    // SAFETY: as in `dump`.
    if let Err(e) = unsafe { install() } {
        TEST.store(TEST_OFF, Ordering::Relaxed);
        return (TEST_OFF, format!("not hooked: {e}"));
    }
    let next = (TEST.load(Ordering::Relaxed) + 1) % 4;
    TEST.store(next, Ordering::Relaxed);
    let what = match next {
        TEST_TURN => "turned 30 degrees about the world's up",
        TEST_LIFT => "lifted 0.5 m",
        TEST_SWING => "eyes alternating: +-32 mm along the right axis every frame",
        _ => "off",
    };
    (
        next,
        format!(
            "test on the frame: {what} (calls changed so far {}, refused {})",
            TEST_DONE.load(Ordering::Relaxed),
            TEST_REFUSED.load(Ordering::Relaxed)
        ),
    )
}

/// The copied frame, once ready, as log lines (rows of four floats, with the raw words).
pub fn take_dump() -> Option<String> {
    if DUMP_READY.swap(0, Ordering::AcqRel) == 0 {
        return None;
    }
    let mut s = format!(
        "vr viewport: frame copy at {:#x} (viewport {:#x}), call {}; test {} (changed {}, refused {})",
        DUMP_FRAME.load(Ordering::Relaxed),
        DUMP_VIEWPORT.load(Ordering::Relaxed),
        DUMP_CALLS.load(Ordering::Relaxed),
        TEST.load(Ordering::Relaxed),
        TEST_DONE.load(Ordering::Relaxed),
        TEST_REFUSED.load(Ordering::Relaxed)
    );
    let fov = f32::from_bits(DUMP_WORDS[FRAME_FOV / 4].load(Ordering::Relaxed));
    s.push_str(&format!(" | vertical fov at +{FRAME_FOV:#x}: {fov:.2}"));
    for r in 0..DUMP / 16 {
        let w: [u32; 4] = core::array::from_fn(|i| DUMP_WORDS[r * 4 + i].load(Ordering::Relaxed));
        let f = w.map(f32::from_bits);
        s.push_str(&format!(
            "\nvr viewport:   +{:#05x}  {:>12.4} {:>12.4} {:>12.4} {:>12.4}   {:08x} {:08x} {:08x} {:08x}",
            r * 16,
            f[0], f[1], f[2], f[3], w[0], w[1], w[2], w[3]
        ));
    }
    Some(s)
}

/// On unload: the page goes straight on to the game's call; waits for calls in our code.
pub fn unload() {
    TEST.store(TEST_OFF, Ordering::Relaxed);
    OFF_ON.store(0, Ordering::Release);
    let page = PAGE_AT.swap(0, Ordering::AcqRel);
    if page == 0 {
        return;
    }
    // SAFETY: our own page; the slot is an aligned pointer-sized field.
    unsafe { core::ptr::write_volatile((page + FN_SLOT) as *mut usize, 0) };
    let start = viper_rt::sys::now_us();
    while IN_FLIGHT.load(Ordering::Acquire) != 0
        && viper_rt::sys::now_us().saturating_sub(start) < 100_000
    {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident() -> [f32; 16] {
        let mut m = [0.0; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = 1.0;
        m[12] = 10.0;
        m[13] = 20.0;
        m[14] = 30.0;
        m[15] = 1.0;
        m
    }

    #[test]
    fn the_turn_keeps_the_basis_and_the_place() {
        let out = tested(ident(), TEST_TURN, 0).unwrap();
        let c = libm::cosf(TURN_DEG.to_radians());
        assert!((out[0] - c).abs() < 1e-5 && (out[5] - c).abs() < 1e-5);
        assert!((out[10] - 1.0).abs() < 1e-6);
        assert_eq!(&out[12..15], &[10.0, 20.0, 30.0]);
    }

    #[test]
    fn the_swing_alternates_along_the_right_axis() {
        let r = tested(ident(), TEST_SWING, 1).unwrap();
        let l = tested(ident(), TEST_SWING, 2).unwrap();
        assert!((r[12] - (10.0 + SWING_M)).abs() < 1e-6 && (l[12] - (10.0 - SWING_M)).abs() < 1e-6);
        assert_eq!(&r[13..15], &[20.0, 30.0]);
        assert_eq!(&l[..12], &ident()[..12]);
        assert_eq!((eye_of(1), eye_of(2)), (2, 1));
    }

    #[test]
    fn the_lift_moves_only_the_height() {
        let out = tested(ident(), TEST_LIFT, 0).unwrap();
        assert_eq!(out[14], 30.5);
        assert_eq!(&out[..12], &ident()[..12]);
    }

    #[test]
    fn the_fov_goes_to_the_host_in_degrees() {
        assert!((fov_degrees(60.0) - 60.0).abs() < 1e-6);
        assert!((fov_degrees(1.0472) - 60.0).abs() < 0.01);
        assert_eq!(fov_degrees(f32::NAN), 0.0);
    }

    #[test]
    fn the_headset_moves_only_the_place() {
        let m = ident();
        let out = offset_by(m, [0.1, -0.2, 0.3]).unwrap();
        assert_eq!(&out[..12], &m[..12]);
        assert!((out[12] - 10.1).abs() < 1e-5 && (out[13] - 19.8).abs() < 1e-5);
        assert!((out[14] - 30.3).abs() < 1e-4);
        assert!(offset_by(m, [3.0, 0.0, 0.0]).is_none());
        let mut bad = m;
        bad[0] = 2.0;
        assert!(offset_by(bad, [0.1, 0.0, 0.0]).is_none());
    }

    #[test]
    fn a_frame_that_is_not_a_basis_is_left_alone() {
        let mut m = ident();
        m[0] = 2.0;
        assert!(tested(m, TEST_TURN, 0).is_none());
    }

    #[test]
    fn the_page_code_jumps_through_its_slots() {
        // mov rax,[rip+0x5b] at 0x1e (next 0x25) -> 0x80; jmp [rip+0x38] at 0x4a (next 0x50) -> 0x88.
        assert_eq!(0x25 + 0x5b, FN_SLOT);
        assert_eq!(0x50 + 0x38, ORIG_SLOT);
        assert_eq!(&CODE[0x1e..0x21], &[0x48, 0x8B, 0x05]);
        assert_eq!(&CODE[0x4a..0x4c], &[0xFF, 0x25]);
    }
}
