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
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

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
pub(crate) const MARK_AT: usize = 0x90;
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

// --- The view's shape (0.9.190) -----------------------------------------------------------------
//
// The game's picture is 16:9 and each eye of a headset sees about a square: with the picture as high
// as the eye needs, close to half of its width is of what no eye sees. So while the view is the
// headset's the main viewport is given a narrower aspect than the picture's: the same pixels, all on
// what is seen (the host shows the picture that much narrower). Only the camera's projection
// changes: the picture's size, the interface, the menus and the other viewports stay as they were.
//
// The function that makes the viewport (`TARGET_RVA`) takes the screen's aspect at +0x49B
// (`vmovss xmm6, [image +0x8013340]`), and gives xmm6 to what sets the perspective (+0x527 and
// +0x70D) and keeps it as the next frame's "previous aspect" (viewport +0x88C), so the motion
// vectors follow a change. Found by disassembling the function. Between the two is one call that
// runs every time and fits in a 16-byte line: it is sent through a page that puts our aspect in
// xmm6 (the callee keeps it) and goes on to the function called.

/// The call between, and where it goes (image offsets, 1.0.2.1).
const SHAPE_CALL_RVA: usize = 0x87_5341;
const SHAPE_TARGET_RVA: usize = 0x4FA_0510;
/// What must be there: the aspect's load, up to its address; and its use as the third parameter
/// (`vmovaps xmm2, xmm6`) on both ways.
const SHAPE_CODE: [(usize, [u8; 4]); 3] = [
    (0x87_531B, [0xC5, 0xFA, 0x10, 0x35]),
    (0x87_538B, [0xC5, 0xF8, 0x28, 0xD6]),
    (0x87_557E, [0xC5, 0xF8, 0x28, 0xD6]),
];
/// The page: code at 0, where to go on at `ORIG_SLOT`, the aspect (f32 bits, 0: the game's) at
/// `ASPECT_SLOT`, the mark at `MARK_AT`.
const ASPECT_SLOT: usize = 0x80;
const SHAPE_MARK: u64 = u64::from_le_bytes(*b"VRSHAPE\0");
/// xor eax,eax; xchg [ASPECT_SLOT],eax; test eax,eax; je +4; vmovd xmm6,eax; jmp [ORIG_SLOT].
/// (rax carries nothing into a call.) The aspect is taken out: it is good for the one viewport it
/// was put there for. (The function has one caller, `CALL_RVA`; this holds with more too.)
const SHAPE_PAGE_CODE: [u8; 0x16] = [
    0x31, 0xC0, 0x87, 0x05, 0x78, 0x00, 0x00, 0x00, 0x85, 0xC0, 0x74, 0x04, 0xC5, 0xF9, 0x6E, 0xF0,
    0xFF, 0x25, 0x72, 0x00, 0x00, 0x00,
];
static SHAPE_PAGE: AtomicUsize = AtomicUsize::new(0);
/// The aspect wanted (f32 bits, the high half) for frames of a vertical field of view (degrees,
/// f32 bits, the low half); 0: none. In one piece, so that no frame has half of each.
static SHAPE: AtomicU64 = AtomicU64::new(0);
/// Frames it is still good for: the mod says it again on every call while the view is its own.
static SHAPE_LEFT: AtomicU32 = AtomicU32::new(0);
const SHAPE_FRAMES: u32 = 8;
static SHAPE_DONE: AtomicU64 = AtomicU64::new(0);
/// Aspects that are taken. (0.9.191) Wider than the picture's 16:9 too: the host asks for that for
/// a moment while the head turns fast (`square_turn_ms`).
const SHAPE_LEAST: f32 = 0.7;
const SHAPE_MOST: f32 = 2.6;
/// This near 16:9 there is nothing to do.
const SHAPE_OWN: f32 = 16.0 / 9.0;
const SHAPE_OWN_OFF: f32 = 0.005;
/// A frame whose vertical field of view is further than this from the one said (degrees) is not
/// the headset's view (a cut to another camera, a scope).
const SHAPE_FOV_OFF: f32 = 0.5;

/// The shape of the view the headset asks for: its aspect (width over height, as tangents) for the
/// frames of the vertical field of view `fov` (degrees). `None`, or an aspect of 16:9: the game's.
pub fn set_shape(shape: Option<(f32, f32)>) {
    let shape = shape.filter(|(a, f)| {
        (SHAPE_LEAST..SHAPE_MOST).contains(a)
            && (a - SHAPE_OWN).abs() > SHAPE_OWN_OFF
            && *f >= SCOPE_FOV_MOST
    });
    match shape {
        Some((aspect, fov)) => {
            let both = u64::from(aspect.to_bits()) << 32 | u64::from(fov.to_bits());
            SHAPE.store(both, Ordering::Release);
            SHAPE_LEFT.store(SHAPE_FRAMES, Ordering::Release);
        }
        None => SHAPE.store(0, Ordering::Release),
    }
}

/// A shape is wanted, its hook is not in, and the viewport's own hook (it needs it) is.
pub fn shape_wanted() -> bool {
    SHAPE.load(Ordering::Relaxed) != 0
        && SHAPE_PAGE.load(Ordering::Relaxed) == 0
        && PAGE_AT.load(Ordering::Relaxed) != 0
}

/// The aspect for a frame of the vertical field of view `fov`, given what was asked (`SHAPE`).
fn shape_for(asked: u64, fov: f32) -> Option<f32> {
    let [aspect, of] = [(asked >> 32) as u32, asked as u32].map(f32::from_bits);
    (asked != 0 && (fov - of).abs() <= SHAPE_FOV_OFF).then_some(aspect)
}

/// Gives the frame being built its aspect, or leaves it the game's. Returns it (0: the game's).
unsafe fn put_shape(fov: f32, ours: bool) -> f32 {
    let page = SHAPE_PAGE.load(Ordering::Acquire);
    if page == 0 {
        return 0.0;
    }
    let left = SHAPE_LEFT.load(Ordering::Acquire);
    if left != 0 {
        // (Written again meanwhile: that stays.)
        let _ = SHAPE_LEFT.compare_exchange(left, left - 1, Ordering::AcqRel, Ordering::Relaxed);
    }
    let aspect = if ours && left != 0 {
        shape_for(SHAPE.load(Ordering::Acquire), fov).unwrap_or(0.0)
    } else {
        0.0
    };
    if aspect != 0.0 {
        SHAPE_DONE.fetch_add(1, Ordering::Relaxed);
    }
    // SAFETY: our own page; read by the game's call that follows on this same thread.
    core::ptr::write_volatile((page + ASPECT_SLOT) as *mut u32, aspect.to_bits());
    aspect
}

/// Puts the shape's hook in, or finds the page of a previous copy.
///
/// # Safety
/// As [`install`].
pub unsafe fn install_shape() -> Result<&'static str, String> {
    if SHAPE_PAGE.load(Ordering::Acquire) != 0 {
        return Ok("already in");
    }
    if PAGE_AT.load(Ordering::Acquire) == 0 {
        return Err("the viewport's own hook is not in".into());
    }
    let base = viper_rt::hooks::game_base();
    for (at, want) in SHAPE_CODE {
        let mut got = alloc::vec::Vec::new();
        if crate::camfind::read_bytes(base + at, 4, &mut got) != 4 || got[..] != want {
            return Err(format!(
                "the viewport's code is not as known at +{at:#x}: another build?"
            ));
        }
    }
    let site = base + SHAPE_CALL_RVA;
    if core::ptr::read_volatile(site as *const u8) != 0xE8 {
        return Err("no call where the aspect is taken: another build?".into());
    }
    let rel = core::ptr::read_unaligned((site + 1) as *const i32);
    let dest = (site as isize + 5 + rel as isize) as usize;
    if page_mark(dest) == Some(SHAPE_MARK) {
        SHAPE_PAGE.store(dest, Ordering::Release);
        return Ok("found the page of a previous copy");
    }
    if dest != base + SHAPE_TARGET_RVA {
        return Err("the call where the aspect is taken goes somewhere else".into());
    }
    if (site & 0xF) + 5 > 16 {
        return Err("the call straddles a 16-byte line".into());
    }
    let page = alloc_near(site).ok_or("no free page within 2 GB of the game's code")?;
    core::ptr::copy_nonoverlapping(
        SHAPE_PAGE_CODE.as_ptr(),
        page as *mut u8,
        SHAPE_PAGE_CODE.len(),
    );
    core::ptr::write_volatile((page + ORIG_SLOT) as *mut usize, dest);
    core::ptr::write_volatile((page + MARK_AT) as *mut u64, SHAPE_MARK);
    let new_rel = page as i64 - (site as i64 + 5);
    if new_rel < i32::MIN as i64 || new_rel > i32::MAX as i64 {
        return Err("page out of reach".into());
    }
    patch_rel(site, rel, new_rel as i32)?;
    SHAPE_PAGE.store(page, Ordering::Release);
    Ok("in front of the game's function")
}

/// For the log: the shape asked for, and the frames drawn with it.
pub fn shape_note() -> String {
    let asked = SHAPE.load(Ordering::Relaxed);
    let [aspect, fov] = [(asked >> 32) as u32, asked as u32].map(f32::from_bits);
    format!(
        "view shape: {} (asked {aspect:.3} at {fov:.1} deg, frames {})",
        if asked == 0 { "the game's" } else { "ours" },
        SHAPE_DONE.load(Ordering::Relaxed)
    )
}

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
/// Half the distance between the eyes until the headset says its own (`set_eye_distance`).
const SWING_M: f32 = 0.032;
/// (0.9.156) Half the headset's own distance between the eyes (f32 bits). The host makes the eye
/// the game did not draw at that distance: with 32 mm here for everybody, a headset set to 61.7 mm
/// showed each eye 2.3 mm to one side every second frame (the whole picture trembled sideways).
static HALF_EYES: AtomicU32 = AtomicU32::new(SWING_M.to_bits());

/// The headset's distance between the eyes (m); anything no person has is not taken.
pub fn set_eye_distance(ipd: f32) {
    if (0.05..=0.08).contains(&ipd) {
        HALF_EYES.store((ipd * 0.5).to_bits(), Ordering::Relaxed);
    }
}

fn half_eyes() -> f32 {
    f32::from_bits(HALF_EYES.load(Ordering::Relaxed))
}
/// VRG1: the eye this frame is drawn for (0 none, 1 left, 2 right), written before the count.
const STAMP_EYE: usize = 52;
/// aer2: while this file exists the swing test is on (test only; no keys needed).
const SWING_FILE: &str = "vivr_pruebas\\aer\\ojos_alternos.on";
/// The swing test was turned on by the file (so its removal turns it off).
static SWING_BY_FILE: AtomicU32 = AtomicU32::new(0);
const TURN_DEG: f32 = 30.0;
const LIFT_M: f32 = 0.5;

/// The headset's movement put on the frame's place (0.9.58, lead.rs): on or off, the offset in
/// world metres (f32 bits), and how many calls it changed / refused.
static OFF_ON: AtomicU32 = AtomicU32::new(0);
/// 0.9.143 (larpvr_view): larp-vr moves the view itself: our offset and test swings are not put
/// on it, and the heading it drew is kept for the recentre (`drawn_yaw`).
static EXTERNAL: AtomicU32 = AtomicU32::new(0);
static DRAWN_YAW: AtomicU32 = AtomicU32::new(0);
static DRAWN_N: AtomicU64 = AtomicU64::new(0);
static DRAWN_READ: AtomicU64 = AtomicU64::new(0);

pub fn set_external(on: bool) {
    EXTERNAL.store(u32::from(on), Ordering::Release);
}

/// The heading of the newest frame drawn since the last call (radians, as `heading_of`), once.
pub fn drawn_yaw() -> Option<f32> {
    let n = DRAWN_N.load(Ordering::Acquire);
    if n == 0 || DRAWN_READ.swap(n, Ordering::AcqRel) == n {
        return None;
    }
    Some(f32::from_bits(DRAWN_YAW.load(Ordering::Relaxed)))
}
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

/// (0.9.143) The camera block for the host (`Local\\VivrCam1`, "VRC1", made by the host 0.5.19 or
/// later; 0: not open): every frame built here, the camera it was drawn with (after the headset's
/// offset and the eye's swing), so the host can make the other eye's picture from this one
/// (PureDark AFW, idea from larp-vr, GPL-3.0). Header: 0 magic, 4 version, 8 newest count.
/// Then `CAM_SLOTS` slots of `CAM_SLOT` bytes at `CAM_HEAD` + (count % CAM_SLOTS) * CAM_SLOT:
/// 0 count (written last), 4 eye (0 none, 1 left, 2 right), 8 vertical fov (deg), 12 near,
/// 16 far, 20 the VRP1 pose seq, 24..88 the frame's matrix (rows right, forward, up, place;
/// world, Z up; 16 f32 as the game keeps them), 88 (0.9.190, version 2) the aspect the frame is
/// drawn with when it is not the picture's own (f32, width over height; 0: the picture's), 92 (0.9.203,
/// version 3) how far off the middle it is drawn (lens.rs, `packed`; 0: a mod that does not say).
static CAM_BLOCK: AtomicUsize = AtomicUsize::new(0);
pub const CAM_MAGIC: u32 = 0x3143_5256; // "VRC1"
pub const CAM_HEAD: usize = 16;
pub const CAM_SLOT: usize = 96;
pub const CAM_SLOTS: usize = 8;
pub const CAM_SIZE: usize = CAM_HEAD + CAM_SLOT * CAM_SLOTS;
const FRAME_NEAR: usize = 0x54;
const FRAME_FAR: usize = 0x58;

/// The host's camera block, once open (0: none).
pub fn set_cam_block(base: usize) {
    CAM_BLOCK.store(base, Ordering::Release);
}

/// The host's camera block, if it is there and is one (0: no).
fn cam_block() -> usize {
    let base = CAM_BLOCK.load(Ordering::Acquire);
    // SAFETY: the host's mapping, kept for the life of the process.
    if base != 0 && unsafe { core::ptr::read_volatile(base as *const u32) } == CAM_MAGIC {
        base
    } else {
        0
    }
}

/// Writes the frame's camera (as it will be drawn) into the host's camera block.
///
/// # Safety
/// `frame` is the game's frame copy of the current call (at least 0x60 bytes).
unsafe fn publish_cam(frame: usize, eye: u32, seq: u32, count: u32, aspect: f32, shift: u32) {
    let base = cam_block();
    if base == 0 || count == 0 {
        return;
    }
    let slot = base + CAM_HEAD + (count as usize % CAM_SLOTS) * CAM_SLOT;
    let w = |off: usize, v: u32| core::ptr::write_volatile((slot + off) as *mut u32, v);
    // Mark the slot as being written (count 0), fill it, then the count with Release.
    (*((slot) as *const AtomicU32)).store(0, Ordering::Release);
    w(4, eye);
    w(
        8,
        fov_degrees(core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32)).to_bits(),
    );
    w(
        12,
        core::ptr::read_unaligned((frame + FRAME_NEAR) as *const u32),
    );
    w(
        16,
        core::ptr::read_unaligned((frame + FRAME_FAR) as *const u32),
    );
    w(20, seq);
    w(88, aspect.to_bits());
    w(92, shift);
    for k in 0..16 {
        w(
            24 + k * 4,
            core::ptr::read_unaligned((frame + k * 4) as *const u32),
        );
    }
    (*((slot) as *const AtomicU32)).store(count, Ordering::Release);
    (*((base + 8) as *const AtomicU32)).store(count, Ordering::Release);
}

/// (0.9.141) The game's published global camera (1.0.2.1): image +0x0A02CF40, a frame of rows
/// right/forward/up/place, the place (3 f32) at +0x30. Hair and clothes (groom) are drawn with
/// this camera, not with the frame the viewport is made from, so while the viewport's place is
/// moved (the headset's 6DoF offset, the alternate eyes' swing) the same move is put here too, or
/// the hair is drawn out of place or not at all. Idea from larp-vr (GPL-3,
/// github.com/egaliTechnology/larp-vr, `crates/larp-hle/src/vrcam.rs`); this code is our own.
const GLOBAL_CAM_RVA: usize = 0x0A02_CF40;
const GLOBAL_CAM_POS: usize = 0x30;
/// A place further than this from the world's origin is not a camera's: not written.
const GLOBAL_CAM_MAX: f32 = 100_000.0;
/// The setting `global_cam` (1: on, the default).
static GLOBAL_ON: AtomicU32 = AtomicU32::new(1);
/// What was last written there and the move it carried (f32 bits), if `GLOBAL_LAST` is 1; taken
/// by `GLOBAL_BUSY` (a call that finds it taken leaves the global camera alone that time).
static GLOBAL_BUSY: AtomicBool = AtomicBool::new(false);
static GLOBAL_LAST: AtomicU32 = AtomicU32::new(0);
static GLOBAL_WROTE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static GLOBAL_DELTA: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static GLOBAL_WRITES: AtomicU64 = AtomicU64::new(0);
static GLOBAL_REFUSED: AtomicU64 = AtomicU64::new(0);

// --- Our own view (0.9.188, wheel.rs) -----------------------------------------------------------
//
// While the weapon wheel is open the mod's camera has not got the screen, so the frame is that of the
// game's camera behind the character. Then the whole frame is replaced with the one our camera
// would give: the ped's place now, the eye point on it, and the way the head looks.

/// The view to draw instead of the game's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    /// The local player's ped: the view goes only on the frames where it still is.
    pub ped: usize,
    /// Right, forward, up (world, unit).
    pub axes: [[f32; 3]; 3],
    /// From the ped to the eye point, in the ped's axes.
    pub off: [f32; 3],
    /// The headset's movement from there (world; [`set_offset`]), given with the rest so that a
    /// frame never has one call's place and another's turn.
    pub moved: [f32; 3],
    /// What the frames' places are counted from (world, x and y; `lead::Verify`).
    pub origin: [f32; 2],
    /// Vertical field of view (degrees) and near plane (m).
    pub fov: f32,
    pub near: f32,
    /// The headset pose all this was made with (0: none).
    pub seq: u32,
}

const OWN_WORDS: usize = 20;
const OWN_SLOTS: usize = 4;
/// Written in turn by the per-call update (one writer: under `FRAME`), so that the game's render
/// path never waits: `OWN_N` is the newest one's number, `OWN_PED` 0 while there is none.
static OWN: [[AtomicU32; OWN_WORDS]; OWN_SLOTS] =
    [const { [const { AtomicU32::new(0) }; OWN_WORDS] }; OWN_SLOTS];
static OWN_N: AtomicU32 = AtomicU32::new(0);
static OWN_PED: AtomicUsize = AtomicUsize::new(0);
/// Frames in a row that were our camera's without it; how far off the last one was (degrees, m,
/// as f32 bits); frames replaced.
static OWN_SAME: AtomicU32 = AtomicU32::new(0);
static OWN_OFF: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static OWN_DONE: AtomicU32 = AtomicU32::new(0);
/// The matrix last put on the global camera (rows of three): a frame that is that one is not the
/// game's, which copies the frame from there. Its place is put off by the last bit of its x, so
/// that a camera of the mod's that stands still is not taken for it.
static OWN_GLOBAL: [AtomicU32; 12] = [const { AtomicU32::new(0) }; 12];
/// A frame within this of our view is our camera's (degrees, m).
const OWN_SAME_DEG: f32 = 8.0;
const OWN_SAME_M: f32 = 0.15;
/// In the frame: how much of the camera's depth of field (f32, 0 none; larp-vr, `vrcam.rs`).
const FRAME_DOF: usize = 0xA0;

/// The view to draw instead of the game's, from the next frame on, or `None`.
pub fn set_own(own: Option<Own>) {
    let Some(o) = own.filter(|o| {
        o.axes
            .iter()
            .flatten()
            .chain(&o.off)
            .chain(&o.origin)
            .chain(&o.moved)
            .all(|v| v.is_finite())
            && (1.0..=170.0).contains(&o.fov)
            && (0.001..1.0).contains(&o.near)
    }) else {
        OWN_PED.store(0, Ordering::Release);
        return;
    };
    let n = OWN_N.load(Ordering::Relaxed).wrapping_add(1);
    let words = o.axes.iter().flatten().chain(&o.off).chain(&o.origin);
    let words = words
        .chain([&o.fov, &o.near])
        .chain(&o.moved)
        .map(|v| v.to_bits());
    let slot = &OWN[n as usize % OWN_SLOTS];
    for (w, v) in slot.iter().zip(words.chain([o.seq])) {
        w.store(v, Ordering::Release);
    }
    OWN_N.store(n, Ordering::Release);
    OWN_PED.store(o.ped, Ordering::Release);
}

fn own() -> Option<Own> {
    for _ in 0..4 {
        let ped = OWN_PED.load(Ordering::Acquire);
        if ped == 0 {
            return None;
        }
        let n = OWN_N.load(Ordering::Acquire);
        let slot = &OWN[n as usize % OWN_SLOTS];
        let w: [u32; OWN_WORDS] = core::array::from_fn(|k| slot[k].load(Ordering::Acquire));
        // Its slot is written again only after all the others.
        if OWN_N.load(Ordering::Acquire).wrapping_sub(n) >= OWN_SLOTS as u32 - 1 {
            continue;
        }
        let f = |k: usize| f32::from_bits(w[k]);
        return Some(Own {
            ped,
            axes: core::array::from_fn(|r| core::array::from_fn(|k| f(r * 3 + k))),
            off: core::array::from_fn(|k| f(9 + k)),
            origin: [f(12), f(13)],
            fov: f(14),
            near: f(15),
            moved: core::array::from_fn(|k| f(16 + k)),
            seq: w[19],
        });
    }
    None
}

/// The headset's movement as last given to [`set_offset`].
pub fn offset() -> [f32; 3] {
    if OFF_ON.load(Ordering::Acquire) == 0 {
        return [0.0; 3];
    }
    core::array::from_fn(|k| f32::from_bits(OFF_V[k].load(Ordering::Relaxed)))
}

/// Starts counting [`own_same`] anew.
pub fn own_restart() {
    OWN_SAME.store(0, Ordering::Release);
}

/// Frames in a row that were our camera's by themselves.
pub fn own_same() -> u32 {
    OWN_SAME.load(Ordering::Acquire)
}

/// How far the game's frame was from our view (degrees, m), and the frames replaced so far.
pub fn own_off() -> (f32, f32, u32) {
    let [d, m] = [0, 1].map(|k| f32::from_bits(OWN_OFF[k].load(Ordering::Relaxed)));
    (d, m, OWN_DONE.load(Ordering::Relaxed))
}

/// The frame's matrix with our view in it (the fourth of each row as it was), the eye at `eye`
/// (as the frames count places); and how far the game's was from it (degrees, m). `None`: one of
/// the two is no camera's.
fn own_matrix(m: [f32; 16], axes: &[[f32; 3]; 3], eye: [f32; 3]) -> Option<([f32; 16], f32, f32)> {
    let mut out = m;
    for r in 0..3 {
        out[r * 4..r * 4 + 3].copy_from_slice(&axes[r]);
    }
    out[12..15].copy_from_slice(&eye);
    if !basis_ok(&m) || !basis_ok(&out) {
        return None;
    }
    // The angle of the turn from one to the other: 1 + 2 cos = the sum of the rows' products.
    let sum: f32 = (0..3)
        .flat_map(|r| (0..3).map(move |k| (r, k)))
        .map(|(r, k)| m[r * 4 + k] * axes[r][k])
        .sum();
    let deg = libm::acosf(((sum - 1.0) * 0.5).clamp(-1.0, 1.0)).to_degrees();
    let [x, y, z]: [f32; 3] = core::array::from_fn(|k| m[12 + k] - eye[k]);
    Some((out, deg, libm::sqrtf(x * x + y * y + z * z)))
}

/// The place the frames are counted from moves with the camera on the screen, in whole tiles (seen
/// in the game, 26-12-2026: a jump of 32.00 m in x as the camera changed).
const TILE_M: f32 = 32.0;

/// `eye` counted from where this frame is: the game's camera, at `game`, is taken to be within
/// half a tile of the character on each axis (with the wheel open it is the one behind them).
fn same_tile(eye: f32, game: f32) -> f32 {
    let by = libm::roundf((game - eye) / TILE_M) * TILE_M;
    if by.is_finite() {
        eye + by
    } else {
        eye
    }
}

/// The frame's matrix is the one last put on the global camera, not the game's.
fn from_global(m: &[f32; 16]) -> bool {
    (0..12).all(|k| {
        let v = m[k / 3 * 4 + k % 3].to_bits();
        v == OWN_GLOBAL[k].load(Ordering::Relaxed)
    })
}

/// (0.9.200) A cutscene as the player sees it from its camera's place (scene.rs). Returns the pose
/// it was made with, or `None` with nothing changed.
///
/// # Safety
/// `frame` is the game's frame copy of the current call.
unsafe fn put_scene(frame: usize, eye: u32) -> Option<u32> {
    if !crate::scene::wanted() {
        return None;
    }
    let m = core::ptr::read_unaligned(frame as *const [f32; 16]);
    if !basis_ok(&m) {
        return None;
    }
    let ours = from_global(&m);
    let (out, v) = crate::scene::put(&m, ours).filter(|(m, _)| basis_ok(m))?;
    crate::scene::trace(eye, &m, &out, ours, v.seq);
    core::ptr::write_unaligned(frame as *mut [f32; 16], out);
    lens(frame, v.fov, v.near);
    Some(v.seq)
}

/// The frame's field of view (degrees) and near plane, and no depth of field.
///
/// # Safety
/// `frame` is the game's frame copy of the current call.
unsafe fn lens(frame: usize, fov: f32, near: f32) {
    let was = core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32);
    let fov = if was > 0.0 && was < 3.2 {
        fov.to_radians()
    } else {
        fov
    };
    core::ptr::write_unaligned((frame + FRAME_FOV) as *mut f32, fov);
    core::ptr::write_unaligned((frame + FRAME_NEAR) as *mut f32, near);
    if (0.0..=1.0).contains(&core::ptr::read_unaligned(
        (frame + FRAME_DOF) as *const f32,
    )) {
        core::ptr::write_unaligned((frame + FRAME_DOF) as *mut f32, 0.0);
    }
}

/// Puts our view on the frame. Returns the pose it was made with, or `None` with nothing changed.
///
/// # Safety
/// `frame` is the game's frame copy of the current call.
unsafe fn put_own(frame: usize) -> Option<u32> {
    let o = own()?;
    if viper_rt::engine::local_ped() != o.ped || !viper_rt::engine::plausible(o.ped) {
        return None;
    }
    let at = viper_rt::engine::position(o.ped);
    let [r, f, u] = viper_rt::engine::basis(o.ped);
    let eye = at + r * o.off[0] + f * o.off[1] + u * o.off[2];
    let eye = [eye.x - o.origin[0], eye.y - o.origin[1], eye.z];
    let m = core::ptr::read_unaligned(frame as *const [f32; 16]);
    let eye = [same_tile(eye[0], m[12]), same_tile(eye[1], m[13]), eye[2]];
    let (out, deg, far) = own_matrix(m, &o.axes, eye)?;
    if !from_global(&m) {
        OWN_OFF[0].store(deg.to_bits(), Ordering::Relaxed);
        OWN_OFF[1].store(far.to_bits(), Ordering::Relaxed);
        if deg < OWN_SAME_DEG && far < OWN_SAME_M {
            OWN_SAME.fetch_add(1, Ordering::AcqRel);
        } else {
            OWN_SAME.store(0, Ordering::Release);
        }
    }
    let out = offset_by(out, o.moved).unwrap_or(out);
    core::ptr::write_unaligned(frame as *mut [f32; 16], out);
    lens(frame, o.fov, o.near);
    OWN_DONE.fetch_add(1, Ordering::Relaxed);
    Some(o.seq)
}

/// The global camera (`GLOBAL_CAM_RVA`) given our view too, for the hair: `out` is the frame as it
/// will be drawn, `game` its place as the game made it. Only a camera that is there, by either.
unsafe fn own_global(out: &[f32; 16], game: [f32; 3]) {
    if GLOBAL_ON.load(Ordering::Relaxed) == 0 || GLOBAL_BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let base = viper_rt::hooks::game_base();
    let at = base + GLOBAL_CAM_RVA;
    if base != 0 && rw(at, 0x40) {
        let g = core::ptr::read_unaligned(at as *const [f32; 16]);
        let near = |p: [f32; 3]| (0..3).all(|k| (g[12 + k] - p[k]).abs() < 1.0);
        if basis_ok(&g) && (near(game) || near([out[12], out[13], out[14]])) {
            let mut new = g;
            for (k, w) in OWN_GLOBAL.iter().enumerate() {
                let i = k / 3 * 4 + k % 3;
                new[i] = if k == 9 {
                    f32::from_bits(out[i].to_bits() ^ 1)
                } else {
                    out[i]
                };
                w.store(new[i].to_bits(), Ordering::Relaxed);
            }
            core::ptr::write_unaligned(at as *mut [f32; 16], new);
            GLOBAL_WRITES.fetch_add(1, Ordering::Relaxed);
        } else {
            GLOBAL_REFUSED.fetch_add(1, Ordering::Relaxed);
        }
    }
    // Nothing of the moves of before is on it now.
    GLOBAL_LAST.store(0, Ordering::Relaxed);
    GLOBAL_BUSY.store(false, Ordering::Release);
}

/// The host's game block, once open (0: none).
pub fn set_game_block(base: usize) {
    GAME_BLOCK.store(base, Ordering::Release);
}

/// VRG1 offset 56 (0.9.161, host 0.5.31): 1 while the game's menu or map is open. The camera is
/// not turned then, so it does not go with the flags: the mod's timer writes it, one u32 on its
/// own. The host leaves the middle of the interface alone meanwhile (the map's mark is there).
const GAME_PAUSED: usize = 56;

static PAUSED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The game's menu or map is open (a rifle's scope is not taken for it).
pub fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::Relaxed);
    let base = GAME_BLOCK.load(Ordering::Acquire);
    if base != 0 {
        // SAFETY: inside the host's block (64 bytes), mapped for the life of the process.
        unsafe { core::ptr::write_volatile((base + GAME_PAUSED) as *mut u32, u32::from(paused)) }
    }
}

/// The headset pose the camera was last turned with (0: none).
pub fn set_applied_seq(seq: u32) {
    APPLIED_SEQ.store(seq, Ordering::Release);
}

/// The viewport's hook is in.
pub fn hooked() -> bool {
    PAGE_AT.load(Ordering::Acquire) != 0
}

/// Frames stamped for the host so far.
pub fn stamps() -> u32 {
    STAMPS.load(Ordering::Relaxed)
}

/// (0.9.152) The vertical fov (deg, f32 bits) of the newest frame built, and how many so far.
static DRAWN_FOV: AtomicU32 = AtomicU32::new(0);

/// (0.9.220) The same as the game made it, before this mod put a view of its own on it.
static GAME_FOV: AtomicU32 = AtomicU32::new(0);

pub fn game_fov() -> f32 {
    f32::from_bits(GAME_FOV.load(Ordering::Relaxed))
}

/// The vertical fov (degrees) the newest frame is drawn with, and the frames counted so far.
pub fn drawn_fov() -> (f32, u64) {
    (
        f32::from_bits(DRAWN_FOV.load(Ordering::Relaxed)),
        SEEN_N.load(Ordering::Relaxed),
    )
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

/// Stamps the frame being built for the host, drawn with the headset pose `seq`.
unsafe fn stamp(frame: usize, eye: u32, seq: u32) {
    let base = GAME_BLOCK.load(Ordering::Acquire);
    if base == 0 || core::ptr::read_volatile(base as *const u32) != GAME_MAGIC {
        return;
    }
    let fov = fov_degrees(core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32));
    core::ptr::write_volatile((base + STAMP_SEQ) as *mut u32, seq);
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
        // SAFETY: the game's local copy of the camera frame, its matrix first.
        let game = core::ptr::read_unaligned(frame as *const [f32; 16]);
        let external = EXTERNAL.load(Ordering::Relaxed) != 0;
        // (Not of a frame made again from what was left in the global camera.)
        if !from_global(&game) {
            GAME_FOV.store(
                fov_degrees(core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32)).to_bits(),
                Ordering::Relaxed,
            );
        }
        // (0.9.188) The mod's own view while the weapon wheel is open: before the stamp, which
        // says the field of view and the pose the frame is drawn with.
        // (0.9.200) Or a cutscene from the head (scene.rs).
        let own = if external {
            None
        } else {
            put_own(frame).or_else(|| put_scene(frame, eye))
        };
        // Wanted and not put on (another ped...): the picture is no view of the headset's.
        let seq = match own {
            Some(seq) => seq,
            None if OWN_PED.load(Ordering::Acquire) != 0 || crate::scene::wanted() => 0,
            None => APPLIED_SEQ.load(Ordering::Acquire),
        };
        stamp(frame, eye, seq);
        // 0.9.142: synced eyes (the clock stands still for the right eye; synced.rs).
        crate::synced::after_frame(eye);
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
        let place_before = [m[12], m[13], m[14]];
        for (w, v) in SEEN_AT.iter().zip([game[12], game[13], game[14]]) {
            w.store(v.to_bits(), Ordering::Relaxed);
        }
        DRAWN_FOV.store(
            fov_degrees(core::ptr::read_unaligned((frame + FRAME_FOV) as *const f32)).to_bits(),
            Ordering::Relaxed,
        );
        SEEN_N.fetch_add(1, Ordering::Relaxed);
        if external && (m[4].abs() + m[5].abs()) > 1e-4 {
            let h = viper_rt::math::heading_of(viper_rt::math::Vec3::new(m[4], m[5], 0.0));
            DRAWN_YAW.store(h.to_bits(), Ordering::Relaxed);
            DRAWN_N.fetch_add(1, Ordering::Release);
        }
        if OFF_ON.load(Ordering::Acquire) != 0 && !external && own.is_none() {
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
        // (0.9.186) What is seen in a scope, from the muzzle: only a frame that already has the
        // scope's narrow field of view, and the same place for both eyes.
        let scoped = !external && own.is_none() && {
            let fov = f32::from_bits(DRAWN_FOV.load(Ordering::Relaxed));
            SCOPE_ON.load(Ordering::Acquire) != 0 && fov > 0.5 && fov < SCOPE_FOV_MOST
        };
        if scoped {
            let m = core::ptr::read_unaligned(frame as *const [f32; 16]);
            let by: [f32; 3] =
                core::array::from_fn(|k| f32::from_bits(SCOPE_BY[k].load(Ordering::Relaxed)));
            if let Some(out) = offset_by(m, by) {
                // SAFETY: as above; only the place changes.
                core::ptr::write_unaligned(frame as *mut [f32; 16], out);
                SCOPE_DONE.fetch_add(1, Ordering::Relaxed);
            }
        }
        match if external || scoped {
            TEST_OFF
        } else {
            TEST.load(Ordering::Relaxed)
        } {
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
        // Everything this call added to the place (the headset's offset and the eye's swing).
        // SAFETY: as above.
        let after = core::ptr::read_unaligned(frame as *const [f32; 16]);
        let delta: [f32; 3] = core::array::from_fn(|k| after[12 + k] - place_before[k]);
        if own.is_some() {
            own_global(&after, [game[12], game[13], game[14]]);
        } else {
            global_cam(delta);
        }
        // 0.9.143: the camera as drawn, for the host (same count as this frame's stamp).
        // (0.9.190) Its shape: narrower than the picture only on the headset's own view, and when
        // the host can be told.
        let fov = f32::from_bits(DRAWN_FOV.load(Ordering::Relaxed));
        let aspect = put_shape(fov, seq != 0 && !external && !paused() && cam_block() != 0);
        // (0.9.203) And only what this eye sees (lens.rs).
        let shift = crate::lens::put(viewport, eye, aspect != 0.0);
        let count = STAMPS.load(Ordering::Relaxed);
        publish_cam(frame, eye, seq, count, aspect, shift);
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
}

/// Puts this call's move of the viewport's place on the game's global camera too (see
/// `GLOBAL_CAM_RVA`): the move of the call before is taken off first if the game has not
/// written the camera since (its place is still what we wrote); no move: the last one is taken
/// off and forgotten.
fn global_cam(delta: [f32; 3]) {
    let on = GLOBAL_ON.load(Ordering::Relaxed) != 0;
    let moved = delta.iter().any(|v| *v != 0.0) && delta.iter().all(|v| v.is_finite());
    if !moved && GLOBAL_LAST.load(Ordering::Relaxed) == 0 {
        return;
    }
    if GLOBAL_BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let base = viper_rt::hooks::game_base();
    if base != 0 {
        let at = base + GLOBAL_CAM_RVA + GLOBAL_CAM_POS;
        if rw(at, 12) {
            // SAFETY: `GLOBAL_BUSY` is ours; the system says the 12 bytes read and write.
            unsafe { global_cam_at(at, if on && moved { Some(delta) } else { None }) };
        } else {
            GLOBAL_REFUSED.fetch_add(1, Ordering::Relaxed);
        }
    }
    GLOBAL_BUSY.store(false, Ordering::Release);
}

/// # Safety
/// Only with `GLOBAL_BUSY` taken, and 12 bytes at `at` that read and write.
unsafe fn global_cam_at(at: usize, delta: Option<[f32; 3]>) {
    let mut g = core::ptr::read_unaligned(at as *const [f32; 3]);
    if GLOBAL_LAST.load(Ordering::Relaxed) != 0 {
        let wrote: [f32; 3] =
            core::array::from_fn(|k| f32::from_bits(GLOBAL_WROTE[k].load(Ordering::Relaxed)));
        let off: f32 = (0..3).map(|k| (g[k] - wrote[k]).abs()).sum();
        if off < 1e-3 {
            // The game has not written it since: our last move is still on it.
            for (k, d) in GLOBAL_DELTA.iter().enumerate() {
                g[k] -= f32::from_bits(d.load(Ordering::Relaxed));
            }
        }
    }
    let Some(d) = delta else {
        GLOBAL_LAST.store(0, Ordering::Relaxed);
        if global_place_ok(&g) {
            core::ptr::write_unaligned(at as *mut [f32; 3], g);
        }
        return;
    };
    for k in 0..3 {
        g[k] += d[k];
    }
    if !global_place_ok(&g) {
        GLOBAL_LAST.store(0, Ordering::Relaxed);
        GLOBAL_REFUSED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    core::ptr::write_unaligned(at as *mut [f32; 3], g);
    for k in 0..3 {
        GLOBAL_WROTE[k].store(g[k].to_bits(), Ordering::Relaxed);
        GLOBAL_DELTA[k].store(d[k].to_bits(), Ordering::Relaxed);
    }
    GLOBAL_LAST.store(1, Ordering::Relaxed);
    GLOBAL_WRITES.fetch_add(1, Ordering::Relaxed);
}

/// The three values are finite and within `GLOBAL_CAM_MAX` of the origin.
fn global_place_ok(g: &[f32; 3]) -> bool {
    g.iter().all(|v| v.is_finite() && v.abs() < GLOBAL_CAM_MAX)
}

/// `len` bytes at `addr` can be read and written (asked of the system).
fn rw(addr: usize, len: usize) -> bool {
    crate::memok::writable(addr, len)
}

/// The setting `global_cam`: the viewport's moves are put on the game's global camera too.
pub fn set_global_cam(on: bool) {
    GLOBAL_ON.store(on as u32, Ordering::Relaxed);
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
            let s = if eye_of(n) == 2 {
                half_eyes()
            } else {
                -half_eyes()
            };
            for k in 0..3 {
                out[12 + k] += s * m[k];
            }
        }
        _ => return None,
    }
    Some(out)
}

/// (0.9.157, `alternate_eyes`) Every frame is drawn for one eye, left and right in turn. The host
/// shows them so with `stereo_alternate`.
pub fn set_alternate(on: bool) {
    if on && TEST.load(Ordering::Relaxed) == TEST_OFF {
        TEST.store(TEST_SWING, Ordering::Relaxed);
    }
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

/// (0.9.186) From the eye to where a scope's picture is taken (world), or `None`: see `making_viewport`.
static SCOPE_ON: AtomicU32 = AtomicU32::new(0);
static SCOPE_BY: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static SCOPE_DONE: AtomicU32 = AtomicU32::new(0);

/// Frames taken from the muzzle, for the log.
pub fn scoped() -> u32 {
    SCOPE_DONE.load(Ordering::Relaxed)
}
/// A frame with a wider field of view (degrees) is not a scope's.
const SCOPE_FOV_MOST: f32 = 30.0;

pub fn set_scope(by: Option<[f32; 3]>) {
    match by.filter(|v| v.iter().all(|x| x.is_finite())) {
        Some(v) => {
            for (w, x) in SCOPE_BY.iter().zip(v) {
                w.store(x.to_bits(), Ordering::Relaxed);
            }
            SCOPE_ON.store(1, Ordering::Release);
        }
        None => SCOPE_ON.store(0, Ordering::Release),
    }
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

/// What is being put on the frame now.
pub fn offset_now() -> Option<[f32; 3]> {
    (OFF_ON.load(Ordering::Acquire) != 0)
        .then(|| core::array::from_fn(|k| f32::from_bits(OFF_V[k].load(Ordering::Relaxed))))
}

/// The frame's place as the game last made it (before the offset), and the calls seen so far.
pub fn seen() -> (Option<[f32; 3]>, u64) {
    let n = SEEN_N.load(Ordering::Relaxed);
    let at: [f32; 3] = core::array::from_fn(|k| f32::from_bits(SEEN_AT[k].load(Ordering::Relaxed)));
    ((n > 0 && at.iter().all(|v| v.is_finite())).then_some(at), n)
}

pub fn offset_note() -> String {
    format!(
        "headset movement on the viewport: {} (frames moved {}, refused {}, calls {}; frame test {} by file {}, changed {}; global cam {} {} writes, {} refused; {})",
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
        TEST_DONE.load(Ordering::Relaxed),
        if GLOBAL_ON.load(Ordering::Relaxed) != 0 { "on" } else { "off" },
        GLOBAL_WRITES.load(Ordering::Relaxed),
        GLOBAL_REFUSED.load(Ordering::Relaxed),
        format_args!("{}; {}", shape_note(), crate::synced::note())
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
    page_mark(p) == Some(MARK)
}

/// The mark of the page of ours that would be at `p`.
pub(crate) fn page_mark(p: usize) -> Option<u64> {
    let mut got = alloc::vec::Vec::new();
    if p == 0 || crate::camfind::read_bytes(p + MARK_AT, 8, &mut got) != 8 {
        return None;
    }
    got[..].try_into().ok().map(u64::from_le_bytes)
}

/// A page of executable memory within reach of a rel32 from `site`.
pub(crate) unsafe fn alloc_near(site: usize) -> Option<usize> {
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
    patch_line(site + 1, &old.to_le_bytes(), &new.to_le_bytes())
}

/// Changes the bytes at `at` from `old` to `new` (as many; all in one 16-byte line) the same way.
pub(crate) unsafe fn patch_line(at: usize, old: &[u8], new: &[u8]) -> Result<(), String> {
    if old.len() != new.len() || (at & 0xF) + old.len() > 16 {
        return Err("not within one 16-byte line".into());
    }
    type Protect = unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32;
    type Flush = unsafe extern "system" fn(*mut c_void, *const c_void, usize) -> i32;
    type Cur = unsafe extern "system" fn() -> *mut c_void;
    let protect: Protect = core::mem::transmute(proc("VirtualProtect").ok_or("no VirtualProtect")?);
    let line = at & !0xF;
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
    let part = at - line..at - line + old.len();
    let ok_before = bytes[part.clone()] == *old;
    let mut done = false;
    if ok_before {
        bytes[part].copy_from_slice(new);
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
        Err("the code changed while it was patched".into())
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
    set_own(None);
    global_cam([0.0; 3]);
    crate::synced::unload();
    set_shape(None);
    let page = PAGE_AT.swap(0, Ordering::AcqRel);
    if page == 0 {
        crate::lens::unload();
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
    crate::lens::unload();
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
    fn our_own_view_goes_whole_on_the_frame() {
        let mut game = ident();
        game[3] = 7.0;
        // 90 degrees to the left: right is ahead, ahead is left.
        let axes = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let (out, deg, far) = own_matrix(game, &axes, [10.0, 23.0, 34.0]).unwrap();
        assert!((deg - 90.0).abs() < 0.1 && (far - 5.0).abs() < 1e-4);
        assert_eq!(out[..8], [0.0, 1.0, 0.0, 7.0, -1.0, 0.0, 0.0, 0.0]);
        assert_eq!(out[12..], [10.0, 23.0, 34.0, 1.0]);
        // The same view: nothing between them.
        let (_, deg, far) = own_matrix(out, &axes, [10.0, 23.0, 34.0]).unwrap();
        assert!(deg < 0.1 && far < 1e-4);
        // Not a camera's: left alone.
        game[0] = 0.5;
        assert!(own_matrix(game, &axes, [0.0; 3]).is_none());
        assert!(own_matrix(ident(), &[[0.0; 3]; 3], [0.0; 3]).is_none());
    }

    #[test]
    fn our_own_view_is_counted_from_where_the_frame_is() {
        // As seen: the character at -27.87, the game's camera a few metres off, a tile further.
        assert!((same_tile(-27.87, 7.5) - 4.13).abs() < 1e-3);
        assert!((same_tile(-1.80, -30.0) - -33.80).abs() < 1e-3);
        // The same tile: nothing changes.
        assert_eq!(same_tile(25.71, 21.0), 25.71);
        assert_eq!(same_tile(25.71, f32::NAN), 25.71);
    }

    #[test]
    fn our_own_view_is_read_as_it_was_given() {
        let o = Own {
            ped: 0x1234_5678,
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            off: [0.1, 0.2, 0.7],
            moved: [0.3, 0.0, -0.2],
            origin: [4096.0, -8192.0],
            fov: 99.0,
            near: 0.05,
            seq: 77,
        };
        for seq in 0..9 {
            set_own(Some(Own { seq, ..o }));
            assert_eq!(own(), Some(Own { seq, ..o }));
        }
        // A view with a number that is none is not given.
        set_own(Some(Own { fov: f32::NAN, ..o }));
        assert_eq!(own(), None);
        set_own(Some(o));
        set_own(None);
        assert_eq!(own(), None);
    }

    #[test]
    fn the_global_cam_takes_off_its_last_move_before_the_next() {
        let mut cam = [1.0f32, 2.0, 3.0];
        let at = cam.as_mut_ptr() as usize;
        GLOBAL_LAST.store(0, Ordering::Relaxed);
        unsafe { global_cam_at(at, Some([0.5, 0.0, 0.0])) };
        assert_eq!(cam, [1.5, 2.0, 3.0]);
        unsafe { global_cam_at(at, Some([-0.25, 0.0, 0.1])) };
        assert!((cam[0] - 0.75).abs() < 1e-6 && (cam[2] - 3.1).abs() < 1e-6);
        // The game writes it again: nothing is taken off.
        cam = [10.0, 20.0, 30.0];
        unsafe { global_cam_at(at, Some([1.0, 0.0, 0.0])) };
        assert_eq!(cam, [11.0, 20.0, 30.0]);
        // No move: the last one comes off and is forgotten.
        unsafe { global_cam_at(at, None) };
        assert_eq!(cam, [10.0, 20.0, 30.0]);
        assert_eq!(GLOBAL_LAST.load(Ordering::Relaxed), 0);
        // A place that is not a camera's is not written.
        cam = [f32::NAN, 0.0, 0.0];
        unsafe { global_cam_at(at, Some([1.0, 0.0, 0.0])) };
        assert!(cam[0].is_nan());
        cam = [99_999.5, 0.0, 0.0];
        unsafe { global_cam_at(at, Some([1.0, 0.0, 0.0])) };
        assert_eq!(cam, [99_999.5, 0.0, 0.0]);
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
        // The headset's own distance between the eyes; nonsense changes nothing.
        set_eye_distance(0.0617);
        set_eye_distance(0.0);
        set_eye_distance(f32::NAN);
        let (r, l) = (
            tested(ident(), TEST_SWING, 1).unwrap(),
            tested(ident(), TEST_SWING, 2).unwrap(),
        );
        set_eye_distance(2.0 * SWING_M);
        assert!((r[12] - l[12] - 0.0617).abs() < 1e-5);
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
    fn the_shape_goes_only_on_frames_of_the_headsets_view() {
        set_shape(Some((1.08, 99.0)));
        let asked = SHAPE.load(Ordering::Relaxed);
        assert_eq!(shape_for(asked, 99.0), Some(1.08));
        assert_eq!(shape_for(asked, 99.3), Some(1.08));
        // A cut to a camera of the game's; nothing asked.
        assert_eq!(shape_for(asked, 60.0), None);
        assert_eq!(shape_for(asked, f32::NAN), None);
        assert_eq!(shape_for(0, 0.0), None);
        // Wider than the picture, for a turn of the head.
        set_shape(Some((2.3, 99.0)));
        assert_eq!(shape_for(SHAPE.load(Ordering::Relaxed), 99.0), Some(2.3));
        // The picture's own shape, nonsense, a scope's view: nothing to do.
        for no in [
            (16.0 / 9.0, 99.0),
            (f32::NAN, 99.0),
            (0.1, 99.0),
            (3.5, 99.0),
            (1.08, 12.0),
        ] {
            set_shape(Some(no));
            assert_eq!(SHAPE.load(Ordering::Relaxed), 0, "{no:?}");
        }
    }

    #[test]
    fn the_shape_page_reads_its_slots() {
        // xchg [rip+0x78],eax (next 8) -> 0x80; jmp [rip+0x72] at 0x10 (next 0x16) -> 0x88.
        assert_eq!(0x08 + 0x78, ASPECT_SLOT);
        assert_eq!(0x16 + 0x72, ORIG_SLOT);
        // je +4 goes over the vmovd to the jmp.
        assert_eq!(SHAPE_PAGE_CODE[0x0B] as usize + 0x0C, 0x10);
        assert_eq!((SHAPE_CALL_RVA & 0xF) + 5, 6);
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
