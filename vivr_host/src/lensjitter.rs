//! (0.5.118) `lens_view` and the engine's raw reflections.
//!
//! With `lens_view` the mod draws each eye's view off the middle: the game's projection has a shift in
//! the same two numbers where it has the offset inside the pixel (the jitter). vodka-continued reads
//! both together as the jitter of the picture its reflections were traced for, and compares it with the
//! one the game gives the upscaler, which has no shift. They never agree, so it throws the reflections of
//! every picture away, and after some 300 it turns them off until the game is closed (measured
//! 2026-12-31, with a stop of over a second).
//!
//! So the game's call to the upscaler is given the jitter with the shift, as in the projection, and the
//! shift is taken out again when the engine asks NVIDIA for the picture (`before_evaluate`, called first
//! in our hook there): DLSS and Ray Reconstruction get the same numbers as ever (the engine's frame
//! generation does not: it is to be off in the headset anyway). The engine may record
//! the call later, on another thread: each one is known again by its numbers.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::depth::{mem_ok, ngx_f32, ngx_resource};
use crate::log;

/// The game's import slot of `amd_fidelityfx_loader_xbox.dll!ffxDispatch` in build 1.0.2.1 (RVA, from the
/// executable's import directory; `eyedlss.rs` has the next one, ffxQuery). The engine puts its own
/// upscaler's function in it before the game starts.
const IAT_FFX_DISPATCH: usize = 0x0679_3fd8;
/// `ffxDispatchDescUpscale` (FidelityFX API 1.x, `ffx_upscale.h`): its type, its size, and where it has
/// the jitter (two f32, pixels) and the size drawn (two u32).
const DISPATCH_UPSCALE: u64 = 0x0001_0001;
const DESC_SIZE: usize = 0x1B0;
const DESC_JITTER: usize = 0x168;
const DESC_RENDER: usize = 0x178;

/// The frames' viewports in build 1.0.2.1 (vivr `lens.rs`, `FRAME_VIEWPORTS`; vodka-continued has the
/// same table): four of `VIEWPORT_SIZE` bytes, and which one the threads that draw are at (the one
/// being made is in the four bytes before).
const VIEWPORTS: usize = 0x0A94_BBB0;
const VIEWPORT_SIZE: usize = 0x730;
const DRAWN_INDEX: usize = 0x0A21_0D14;
/// In one: how far off the middle it is drawn (two f32; vivr `lens.rs`, `SHIFT_X`).
const SHIFT: usize = 0x6F8;

type DispatchFn = unsafe extern "system" fn(*mut c_void, *const u8) -> u32;

static GAME: AtomicUsize = AtomicUsize::new(0);
static ORIG: AtomicUsize = AtomicUsize::new(0);
static TRIED: AtomicBool = AtomicBool::new(false);

/// The game's upscaler (its context), calls since it is that one, and calls since the last time NVIDIA
/// was asked for a picture with Ray Reconstruction: another maker's upscaler gets the numbers as they are
/// (but for up to `MOST_UNANSWERED` pictures at the change, if its context is made at the same place).
static CONTEXT: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
static UNANSWERED: AtomicU64 = AtomicU64::new(0);
const SETTLED: u64 = 8;
const MOST_UNANSWERED: u64 = 4;

/// For the log: calls given the shift, pictures it was taken out of, and those with an offset nobody
/// gave (they get none).
pub(crate) static GIVEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static TAKEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static STRANGE: AtomicU64 = AtomicU64::new(0);

/// The last calls that got the shift: (the jitter with it, the game's own), each two f32 in a u64.
struct Notes {
    slots: [[AtomicU64; 2]; 16],
    next: AtomicUsize,
}

static NOTES: Notes = Notes::new();

fn pack(v: [f32; 2]) -> u64 {
    u64::from(v[0].to_bits()) << 32 | u64::from(v[1].to_bits())
}

fn unpack(v: u64) -> [f32; 2] {
    [f32::from_bits((v >> 32) as u32), f32::from_bits(v as u32)]
}

impl Notes {
    const fn new() -> Self {
        Self {
            slots: [const { [const { AtomicU64::new(0) }; 2] }; 16],
            next: AtomicUsize::new(0),
        }
    }

    /// (One thread at a time calls the upscaler.)
    fn note(&self, given: [f32; 2], own: [f32; 2]) {
        let at = self.next.fetch_add(1, Ordering::Relaxed) % self.slots.len();
        let [g, o] = &self.slots[at];
        g.store(0, Ordering::SeqCst);
        o.store(pack(own), Ordering::SeqCst);
        g.store(pack(given), Ordering::SeqCst);
    }

    /// The game's own jitter for the one NVIDIA is given. The engine can be set to give it negated.
    fn own(&self, given: [f32; 2]) -> Option<[f32; 2]> {
        let find = |wanted: u64| {
            self.slots.iter().find_map(|[g, o]| {
                if g.load(Ordering::SeqCst) != wanted {
                    return None;
                }
                let own = o.load(Ordering::SeqCst);
                (g.load(Ordering::SeqCst) == wanted).then(|| unpack(own))
            })
        };
        find(pack(given)).or_else(|| find(pack(given.map(|v| -v))).map(|own| own.map(|v| -v)))
    }
}

/// More pixels than this are no offset inside one.
const MOST_JITTER: f32 = 4.0;

/// The jitter (pixels of the picture drawn) that the projection has with `shift`: the engine reads it as
/// -x and +y of half the picture.
fn with_shift(own: [f32; 2], shift: [f32; 2], render: [u32; 2]) -> [f32; 2] {
    [
        own[0] - shift[0] * render[0] as f32 * 0.5,
        own[1] + shift[1] * render[1] as f32 * 0.5,
    ]
}

/// A shift of ours: numbers, less than half the picture, and not nothing.
fn real(shift: [f32; 2]) -> bool {
    shift.iter().all(|v| v.is_finite() && v.abs() < 0.5) && shift.iter().any(|v| v.abs() > 1e-6)
}

/// The game (build 1.0.2.1, checked by the loader) is at `base`.
pub(crate) fn game_mapped(base: usize) {
    GAME.store(base, Ordering::SeqCst);
}

/// Takes the game's import `ffxDispatch`, once.
unsafe fn install() {
    if TRIED.swap(true, Ordering::SeqCst) {
        return;
    }
    let base = GAME.load(Ordering::SeqCst);
    let why = "the engine will turn its raw reflections off";
    if base == 0 {
        log!("lens_view: the game was not found: {why}");
        return;
    }
    let slot = (base + IAT_FFX_DISPATCH) as *mut usize;
    let current = if mem_ok(slot as usize, 8, false) {
        slot.read_volatile()
    } else {
        0
    };
    if !mem_ok(current, 16, true)
        || !mem_ok(base + VIEWPORTS, 4 * VIEWPORT_SIZE, false)
        // (Both indices: `mem_ok` takes only whole eights.)
        || !mem_ok(base + DRAWN_INDEX - 4, 8, false)
    {
        log!("lens_view: the game's import ffxDispatch or its viewports are not where they were expected: {why}");
        return;
    }
    ORIG.store(current, Ordering::SeqCst);
    if crate::hooks::write_ptr(slot, hook_dispatch as *const () as usize) {
        log!("hook: the game's import ffxDispatch (lens_view: the raw reflections know each eye's view)");
    } else {
        log!("lens_view: the game's import ffxDispatch could not be changed: {why}");
    }
}

/// The shift of the frame the game is drawing now. The table was looked at in `install`.
unsafe fn shift_drawn() -> Option<[f32; 2]> {
    let base = GAME.load(Ordering::Relaxed);
    let index = ((base + DRAWN_INDEX) as *const i32).read_volatile();
    if !(0..4).contains(&index) {
        return None;
    }
    let at = base + VIEWPORTS + index as usize * VIEWPORT_SIZE + SHIFT;
    let shift = (at as *const [f32; 2]).read_volatile();
    real(shift).then_some(shift)
}

/// The call with the shift in its jitter, or `None`: as it is.
unsafe fn shifted(context: *mut c_void, desc: *const u8) -> Option<[u64; DESC_SIZE / 8]> {
    if desc.is_null() || desc.cast::<u64>().read_unaligned() != DISPATCH_UPSCALE {
        return None;
    }
    // (What the slot has: the engine's own object, another one after each change of upscaler.)
    let context = if context.is_null() {
        0
    } else {
        context.cast::<usize>().read_unaligned()
    };
    if CONTEXT.swap(context, Ordering::Relaxed) != context {
        CALLS.store(0, Ordering::Relaxed);
    }
    let calls = CALLS.fetch_add(1, Ordering::Relaxed);
    let unanswered = UNANSWERED.fetch_add(1, Ordering::Relaxed);
    if calls < SETTLED || unanswered >= MOST_UNANSWERED {
        return None;
    }
    let shift = shift_drawn()?;
    let own = desc.add(DESC_JITTER).cast::<[f32; 2]>().read_unaligned();
    let render = desc.add(DESC_RENDER).cast::<[u32; 2]>().read_unaligned();
    if !own.iter().all(|v| v.abs() < MOST_JITTER) || !render.iter().all(|v| (64..32768).contains(v))
    {
        return None;
    }
    let given = with_shift(own, shift, render);
    let mut copy = [0u64; DESC_SIZE / 8];
    let bytes = copy.as_mut_ptr().cast::<u8>();
    std::ptr::copy_nonoverlapping(desc, bytes, DESC_SIZE);
    bytes
        .add(DESC_JITTER)
        .cast::<[f32; 2]>()
        .write_unaligned(given);
    NOTES.note(given, own);
    GIVEN.fetch_add(1, Ordering::Relaxed);
    Some(copy)
}

unsafe extern "system" fn hook_dispatch(context: *mut c_void, desc: *const u8) -> u32 {
    let orig: DispatchFn = std::mem::transmute(ORIG.load(Ordering::SeqCst));
    match shifted(context, desc) {
        Some(copy) => orig(context, copy.as_ptr().cast()),
        None => orig(context, desc),
    }
}

/// First thing in the hook of NVIDIA's upscaling: its jitter without the shift.
pub(crate) unsafe fn before_evaluate(params: *const c_void) {
    let given = GIVEN.load(Ordering::Relaxed) != 0;
    if !given && !crate::config::get().lens_view {
        return;
    }
    // (None: another thing of NVIDIA's, not an upscaling.)
    let Some(reversed) = [true, false]
        .into_iter()
        .find(|r| ngx_resource(params, c"Depth", *r).is_some())
    else {
        return;
    };
    // Only Ray Reconstruction is given the normals, and only with it are there raw reflections. Any other
    // call (DLSS 5, frame warp) must not count: the picture could be another maker's.
    if ngx_resource(params, c"GBuffer.Normals", reversed).is_some() {
        install();
        UNANSWERED.store(0, Ordering::Relaxed);
    }
    if !given {
        return;
    }
    let names = [c"Jitter.Offset.X", c"Jitter.Offset.Y"];
    let (Some(x), Some(y)) = (
        ngx_f32(params, names[0], reversed),
        ngx_f32(params, names[1], reversed),
    ) else {
        STRANGE.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let own = match NOTES.own([x, y]) {
        Some(own) => {
            TAKEN.fetch_add(1, Ordering::Relaxed);
            own
        }
        // Nobody's: far better none than hundreds of pixels.
        None if [x, y].iter().any(|v| v.abs() > MOST_JITTER) => {
            STRANGE.fetch_add(1, Ordering::Relaxed);
            [0.0; 2]
        }
        None => return,
    };
    for (name, v) in names.into_iter().zip(own) {
        crate::eyedlss::ngx_set_f32(params, name, v, reversed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shift_goes_in_and_comes_out() {
        let render = [2228, 1253];
        let notes = Notes::new();
        // The two eyes of a Quest 3, and offsets as the game has them.
        for (k, shift) in [[-0.2091f32, -0.1932], [0.2091, -0.1932]]
            .into_iter()
            .cycle()
            .take(40)
            .enumerate()
        {
            let own = [k as f32 * 0.02 - 0.4, 0.4 - k as f32 * 0.013];
            let given = with_shift(own, shift, render);
            // What the engine makes of the projection (its hit.rs, `jitter_pixels`), and how near the
            // two must be.
            let added = [
                shift[0] - own[0] * 2.0 / render[0] as f32,
                shift[1] + own[1] * 2.0 / render[1] as f32,
            ];
            let traced = [
                added[0] * render[0] as f32 * -0.5,
                added[1] * render[1] as f32 * 0.5,
            ];
            assert!((0..2).all(|i| (traced[i] - given[i]).abs() < 0.015));
            assert!(given.iter().all(|v| v.abs() > 100.0));
            notes.note(given, own);
            assert_eq!(notes.own(given), Some(own));
            assert_eq!(notes.own(given.map(|v| -v)), Some(own.map(|v| -v)));
            // Not the game's own, nor another's.
            assert_eq!(notes.own(own), None);
            assert_eq!(notes.own([given[0] + 1.0, given[1]]), None);
        }
    }

    #[test]
    fn only_a_shift_of_ours_counts() {
        assert!(real([-0.2091, -0.1932]) && real([0.0, 0.1]));
        assert!(!real([0.0; 2]) && !real([f32::NAN, 0.1]) && !real([0.9, 0.0]));
    }
}
