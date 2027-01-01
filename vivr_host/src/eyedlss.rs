//! (0.5.60) DLSS with a memory of its own for each eye, for alternate-eye stereo (`dlss_per_eye`).
//!
//! With alternate eyes the mod moves the game's camera to the left and the right eye by turns, so
//! the picture DLSS gets each frame is from the other eye than the one before. DLSS builds every
//! picture out of the ones before it: where the two views differ (edges of near things, hair,
//! which the game draws in dots that only DLSS's memory fills in) what it kept is in the wrong
//! place, and the picture smears.
//!
//! What this module does, only while `dlss_per_eye` is on and the mod alternates:
//!
//! 1. **A second DLSS.** The first time a picture of the right eye comes, a twin of the game's
//!    DLSS (Super Resolution or Ray Reconstruction, whichever runs) is made with the same
//!    settings; the right eye's pictures go to the twin, the left eye's to the game's own. Still
//!    one upscaling per frame: the card's memory is what the twin costs, not time.
//! 2. **Motion over two frames.** The game's motion goes from this picture to the one before (the
//!    other eye's). A small compute pass joins it with the motion of the frame before, so it goes
//!    to this eye's own last picture. Where the point was hidden from the other eye, the motion
//!    comes from the depth and the frames' cameras (`cam.rs`).
//! 3. **The pixel evenly for each eye.** The game moves the camera inside the pixel by a sequence of
//!    offsets, one per frame. With one eye per frame each eye gets every second one, and those lie
//!    unevenly (with 32 offsets, more than a third of the pixel's width between two of them). While
//!    the eyes alternate both frames of a pair get the same offset, so each eye goes through the
//!    whole sequence. The game either asks for the offsets through its import `ffxQuery` or works
//!    them out by itself; in that case it is made to ask.
//!
//! Whatever is not as expected (a format, a missing camera, a DLSS that cannot be made) puts
//! everything back to one DLSS for both eyes, with a line in the log.
//!
//! The way the motion is joined (depth-checked, the camera's motion where that fails) is adapted
//! from larp-vr's `stereo_mvec` (GPL-3.0, github.com/egaliTechnology/larp-vr,
//! `crates/larp-gpu/src/dlss.rs` v0.9.36); the rest is our own.

use std::ffi::{c_char, c_void, CStr};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use windows::core::{s, Interface};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows::Win32::System::Memory::{
    VirtualProtect, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::cam::Cam;
use crate::capture::transition;
use crate::depth::{depth_view_format, method, motion_view_format, ngx_f32, ngx_resource, ngx_u32};
use crate::shm::GameFrame;
use crate::{cam, config, log, render};

type CreateFn = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> u32;
type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
pub(crate) type EvaluateFn =
    unsafe extern "system" fn(*mut c_void, *const c_void, *const c_void, *const c_void) -> u32;

/// `NVSDK_NGX_SUCCEED`.
pub(crate) fn succeeded(r: u32) -> bool {
    r & 0xFFF0_0000 != 0xBAD0_0000
}

/// `NVSDK_NGX_Feature_SuperSampling` and `NVSDK_NGX_Feature_RayReconstruction`.
const FEATURE_SR: i32 = 1;
const FEATURE_RR: i32 = 13;
/// "DLSS.Feature.Create.Flags" (`NVSDK_NGX_DLSS_Feature_Flags`): motion at the render size, motion
/// with the jitter in it, depth with 1 at the near plane.
pub(crate) const FLAG_MV_LOW_RES: i32 = 1 << 1;
pub(crate) const FLAG_MV_JITTERED: i32 = 1 << 2;
const FLAG_DEPTH_INVERTED: i32 = 1 << 3;

pub(crate) static ORIG_CREATE: AtomicUsize = AtomicUsize::new(0);
pub(crate) static ORIG_RELEASE: AtomicUsize = AtomicUsize::new(0);

/// Counters for the log: pictures given to the twin, with the motion joined, begun anew (this
/// eye's last picture was not two frames before), with no camera known (left as they were).
pub(crate) static TWIN: AtomicU64 = AtomicU64::new(0);
pub(crate) static JOINED: AtomicU64 = AtomicU64::new(0);
pub(crate) static RESTARTED: AtomicU64 = AtomicU64::new(0);
pub(crate) static NO_CAMERA: AtomicU64 = AtomicU64::new(0);

// --- Which DLSS a picture goes to -----------------------------------------------------------------

/// One DLSS of the game's and its twin.
struct Pair {
    game: usize,
    feature: i32,
    twin: Option<usize>,
    /// The step (upscalings counted) and the camera of the last picture each of the two had.
    last: [Option<(u64, Option<Cam>)>; 2],
    /// The game said to begin anew, and this one of the two has not yet.
    reset: [bool; 2],
}

/// The picture before: what its kept motion belongs to.
#[derive(Clone, Copy)]
struct Kept {
    step: u64,
    cam: Cam,
    jitter: [f32; 2],
    render: [u32; 2],
}

/// How the motion of a picture gets to the last picture of the same DLSS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// That one was the picture before: the game's motion is right as it is.
    Plain,
    /// It was the one before that: two motions joined.
    Join,
    /// Further away, or never: begin anew.
    Anew,
}

/// `last`: the step of the DLSS's last picture; `kept`: the step whose motion is kept.
fn way(last: Option<u64>, step: u64, kept: Option<u64>) -> Way {
    match last.map(|l| step.saturating_sub(l)) {
        Some(1) => Way::Plain,
        Some(2) if kept == Some(step - 1) => Way::Join,
        _ => Way::Anew,
    }
}

/// Pictures begun anew in a row of pictures: too many mean that the frames do not come as this
/// module takes them, and a DLSS that forgets all the time is worse than one for both eyes.
#[derive(Default)]
struct Watch {
    seen: u32,
    anew: u32,
}

impl Watch {
    const PICTURES: u32 = 240;
    const MOST: u32 = 60;

    /// Whether it is time to give up.
    fn note(&mut self, anew: bool) -> bool {
        self.seen += 1;
        self.anew += u32::from(anew);
        let bad = self.anew > Self::MOST;
        if self.seen >= Self::PICTURES {
            *self = Self::default();
        }
        bad
    }
}

struct State {
    pairs: Vec<Pair>,
    step: u64,
    /// The mod's count of the frame of the last picture.
    count: u32,
    kept: Option<Kept>,
    watch: Watch,
    gpu: Option<Gpu>,
    failed: bool,
    /// Second DLSSs no longer used, and the upscalings left until no list can still use them.
    retired: Vec<(usize, u32)>,
    /// The last picture went through here (so the next one must be told if it does not).
    active: bool,
    /// How NGX's parameter map lays out its overloads (`depth.rs`), once known.
    reversed: Option<bool>,
    said_first: bool,
    said_specular: bool,
}

// SAFETY: the Direct3D objects in it are free-threaded, and all of it is behind a mutex.
unsafe impl Send for State {}

static STATE: Mutex<State> = Mutex::new(State {
    pairs: Vec::new(),
    step: 0,
    count: 0,
    kept: None,
    watch: Watch { seen: 0, anew: 0 },
    gpu: None,
    failed: false,
    retired: Vec::new(),
    active: false,
    reversed: None,
    said_first: false,
    said_specular: false,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The hook for `name` if it is DLSS's create or release (`found` the real one), else `None`.
/// Only the first NGX library that is asked for them: its handles are the ones known here.
pub(crate) unsafe fn wrap(name: &[u8], found: *mut c_void) -> Option<*mut c_void> {
    let (orig, hook) = match name {
        b"NVSDK_NGX_D3D12_CreateFeature" => (&ORIG_CREATE, hook_create as *const () as usize),
        b"NVSDK_NGX_D3D12_ReleaseFeature" => (&ORIG_RELEASE, hook_release as *const () as usize),
        _ => return None,
    };
    match orig.compare_exchange(0, found as usize, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => {
            log!(
                "hook: {} at {:#x} (for dlss_per_eye)",
                String::from_utf8_lossy(name),
                found as usize
            );
            Some(hook as *mut c_void)
        }
        Err(known) => (known == found as usize).then_some(hook as *mut c_void),
    }
}

unsafe extern "system" fn hook_create(
    list: *mut c_void,
    feature: i32,
    params: *mut c_void,
    out: *mut *mut c_void,
) -> u32 {
    let orig: CreateFn = std::mem::transmute(ORIG_CREATE.load(Ordering::SeqCst));
    let r = orig(list, feature, params, out);
    if succeeded(r) && matches!(feature, FEATURE_SR | FEATURE_RR) && !out.is_null() {
        let game = *out as usize;
        if game != 0 {
            crate::guarded("the DLSS create hook", || {
                let mut st = state();
                st.pairs.retain(|p| p.game != game);
                st.pairs.push(Pair {
                    game,
                    feature,
                    twin: None,
                    last: [None; 2],
                    reset: [false; 2],
                });
            });
        }
    }
    r
}

unsafe extern "system" fn hook_release(handle: *mut c_void) -> u32 {
    let orig: ReleaseFn = std::mem::transmute(ORIG_RELEASE.load(Ordering::SeqCst));
    let mut twin = None;
    crate::guarded("the DLSS release hook", || {
        let mut st = state();
        if let Some(i) = st.pairs.iter().position(|p| p.game == handle as usize) {
            crate::center::released(handle as usize);
            twin = st.pairs.swap_remove(i).twin;
            if st.pairs.is_empty() {
                // Another upscaler may come next: its offsets are its own.
                SPLIT.store(false, Ordering::Relaxed);
            }
        }
    });
    if let Some(twin) = twin {
        // The game lets go of its DLSS once every list that used it has run; the twin was only
        // ever used in those same lists.
        let r = orig(twin as *mut c_void);
        log!("dlss_per_eye: the game let go of its DLSS; the right eye's too ({r:#x})");
    }
    orig(handle)
}

/// How to run one upscaling: with which DLSS, and what to put back in the parameter map after it.
pub(crate) struct Plan {
    handle: *const c_void,
    game: *const c_void,
    reversed: bool,
    reset: Option<i32>,
    motion: Option<*mut c_void>,
    specular: Option<*mut c_void>,
    frame_ms: Option<f32>,
    /// The eye's place in `Pair::last`, and whether each has its own (for `center.rs`).
    side: usize,
    alone: bool,
}

/// The kind of a DLSS of the game's (none: not seen being made).
pub(crate) fn feature_of(game: usize) -> Option<i32> {
    let st = state();
    st.pairs.iter().find(|p| p.game == game).map(|p| p.feature)
}

/// Lets go of a DLSS made here. Only inside the engine's own NGX lock.
pub(crate) unsafe fn release(handle: usize) -> u32 {
    let orig = ORIG_RELEASE.load(Ordering::SeqCst);
    if orig == 0 {
        return 0;
    }
    let orig: ReleaseFn = std::mem::transmute(orig);
    orig(handle as *mut c_void)
}

/// Just before DLSS runs, inside the engine's own NGX lock. `None`: run it as it is.
pub(crate) unsafe fn before(
    list: *mut c_void,
    handle: *const c_void,
    params: *const c_void,
    frame: Option<GameFrame>,
) -> Option<Plan> {
    let cfg = config::get();
    let on = cfg.dlss_per_eye && cfg.stereo_alternate;
    if !on && !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    let mut st = state();
    let st = &mut *st;
    let on = on && !st.failed;
    st.let_go();
    if !on && !st.active {
        SPLIT.store(false, Ordering::Relaxed);
        // (Until the last second DLSS is gone, this goes on being asked.)
        ACTIVE.store(!st.retired.is_empty(), Ordering::Relaxed);
        return None;
    }
    if on {
        share_offsets();
        make_it_ask();
    }
    let index = st.pairs.iter().position(|p| p.game == handle as usize)?;
    let reversed = match st.reversed {
        Some(r) => r,
        None => {
            let r = [true, false]
                .into_iter()
                .find(|r| ngx_resource(params, c"MotionVectors", *r).is_some())?;
            st.reversed = Some(r);
            r
        }
    };
    let asked_reset = ngx_i32(params, c"Reset", reversed).unwrap_or(0);

    // The eye and the camera of the frame. The same frame again: the game is not drawing for the
    // headset now (a menu), so no eye's.
    let frame = frame.filter(|f| on && f.eye != 0 && f.count != 0 && f.count != st.count);
    st.count = frame.map_or(st.count, |f| f.count);
    let view = frame.and_then(|f| {
        let c = cam::lookup(f.count).filter(|c| c.sane() && c.eye == u32::from(f.eye));
        if c.is_none() {
            NO_CAMERA.fetch_add(1, Ordering::Relaxed);
        }
        c
    });
    st.step += 1;
    st.active = on;
    ACTIVE.store(true, Ordering::Relaxed);
    SPLIT.store(view.is_some(), Ordering::Relaxed);
    if asked_reset != 0 {
        st.pairs[index].reset = [true; 2];
        st.kept = None;
    }

    let mut side = usize::from(view.is_some_and(|c| c.eye == 2));
    // (0.5.112) With the box in the middle each eye has its DLSSs there (`center.rs`): this one would only take
    // memory.
    let centered = crate::center::makes_it();
    if centered {
        if let Some(twin) = st.pairs[index].twin.take() {
            st.retired.push((twin, RETIRE_AFTER));
        }
    }
    if side == 1 && !centered && st.pairs[index].twin.is_none() {
        match make_twin(list, st.pairs[index].feature, params) {
            Ok(twin) => {
                log!(
                    "dlss_per_eye: the right eye has its own DLSS now ({})",
                    name(st.pairs[index].feature)
                );
                st.pairs[index].twin = Some(twin);
            }
            Err(r) => {
                st.give_up(&format!(
                    "a second DLSS could not be made (NGX answers {r:#x})"
                ));
                side = 0;
            }
        }
    }
    let view = view.filter(|_| !st.failed);

    let mut plan = Plan {
        handle,
        game: handle,
        reversed,
        reset: None,
        motion: None,
        specular: None,
        frame_ms: None,
        side: 0,
        alone: on && !st.failed,
    };
    let kept = st.kept.take();
    let mut path = way(
        st.pairs[index].last[side].map(|l| l.0),
        st.step,
        kept.map(|k| k.step),
    );
    // (A jump of the camera is no sign of that: only the order the pictures come in.)
    let out_of_turn = path == Way::Anew;
    if let Some(now) = view {
        let own = st.pairs[index].last[side].and_then(|l| l.1);
        match pass(
            st,
            list,
            params,
            reversed,
            &now,
            own,
            kept,
            path == Way::Join,
        ) {
            Ok(Some(joined)) => {
                JOINED.fetch_add(1, Ordering::Relaxed);
                plan.motion = ngx_resource(params, c"MotionVectors", reversed);
                ngx_set_resource(params, c"MotionVectors", joined, reversed);
                plan.specular = drop_specular(st, params, reversed);
                // Two frames since this DLSS's last picture (as larp-vr tells it).
                plan.frame_ms = ngx_f32(params, c"FrameTimeDeltaInMsec", reversed)
                    .filter(|v| v.is_finite() && *v > 0.0);
                if let Some(ms) = plan.frame_ms {
                    ngx_set_f32(params, c"FrameTimeDeltaInMsec", ms * 2.0, reversed);
                }
            }
            // A jump of the camera, or another size: what is kept is of no use.
            Ok(None) if path == Way::Join => path = Way::Anew,
            Ok(None) => {}
            Err(why) => {
                st.give_up(&why);
                side = 0;
                path = Way::Anew;
            }
        }
    }
    if view.is_none() && path == Way::Join {
        // No eye's picture (a menu, no camera): nothing was joined.
        path = Way::Anew;
    }
    let pair = &mut st.pairs[index];
    let anew = std::mem::take(&mut pair.reset[side]) || path == Way::Anew;
    if anew && asked_reset == 0 {
        RESTARTED.fetch_add(1, Ordering::Relaxed);
        plan.reset = Some(asked_reset);
        ngx_set_i32(params, c"Reset", 1, reversed);
    }
    pair.last[side] = Some((st.step, view));
    plan.side = side;
    if side == 1 {
        TWIN.fetch_add(1, Ordering::Relaxed);
        plan.handle = pair.twin.map_or(handle, |t| t as *const c_void);
    }
    if view.is_some() && st.watch.note(out_of_turn) {
        st.give_up(
            "the two eyes' pictures do not come by turns (DLSS had to begin anew too often)",
        );
    }
    if !on {
        // The last one through here: from the next on nothing is touched.
        for p in &mut st.pairs {
            p.last = [None; 2];
            if let Some(twin) = p.twin.take() {
                st.retired.push((twin, RETIRE_AFTER));
            }
        }
    }
    Some(plan)
}

/// Runs the upscaling planned and puts the parameter map back. A twin that fails is not used
/// again: the picture is made with the game's own DLSS.
pub(crate) unsafe fn run(
    plan: Plan,
    orig: EvaluateFn,
    list: *mut c_void,
    params: *const c_void,
    callback: *const c_void,
    frame: Option<GameFrame>,
) -> u32 {
    let picture = crate::center::Picture {
        game: plan.game as usize,
        feature: feature_of(plan.game as usize),
        side: plan.side,
        alone: plan.alone,
        frame,
    };
    let mut r = crate::center::evaluate(orig, list, plan.handle, params, callback, picture);
    if let Some(motion) = plan.motion {
        ngx_set_resource(params, c"MotionVectors", motion, plan.reversed);
    }
    if let Some(specular) = plan.specular {
        ngx_set_resource(params, c"GBuffer.SpecularMvec", specular, plan.reversed);
    }
    if let Some(ms) = plan.frame_ms {
        ngx_set_f32(params, c"FrameTimeDeltaInMsec", ms, plan.reversed);
    }
    if !succeeded(r) && plan.handle != plan.game {
        crate::guarded("the DLSS hook (dlss_per_eye)", || {
            state().give_up(&format!("the right eye's DLSS failed ({r:#x})"));
        });
        ngx_set_i32(params, c"Reset", 1, plan.reversed);
        r = orig(list, plan.game, params, callback);
    }
    if let Some(reset) = plan.reset {
        ngx_set_i32(params, c"Reset", reset, plan.reversed);
    }
    r
}

pub(crate) fn name(feature: i32) -> &'static str {
    if feature == FEATURE_RR {
        "Ray Reconstruction"
    } else {
        "Super Resolution"
    }
}

/// Another DLSS of the kind and with the settings of the map `params`.
pub(crate) unsafe fn make_twin(
    list: *mut c_void,
    feature: i32,
    params: *const c_void,
) -> Result<usize, u32> {
    let orig = ORIG_CREATE.load(Ordering::SeqCst);
    if orig == 0 {
        return Err(0);
    }
    let orig: CreateFn = std::mem::transmute(orig);
    let mut twin: *mut c_void = std::ptr::null_mut();
    // The map the game's own was made with: the engine only adds each picture's inputs to it.
    let r = orig(list, feature, params.cast_mut(), &mut twin);
    if succeeded(r) && !twin.is_null() {
        Ok(twin as usize)
    } else {
        Err(r)
    }
}

/// Ray Reconstruction may be given the motion of what is seen in reflections, made by the engine
/// from the picture before (the other eye's). It finds that motion itself from the distance of
/// what is reflected and the cameras, per DLSS: with those there, the engine's is left out.
unsafe fn drop_specular(
    st: &mut State,
    params: *const c_void,
    reversed: bool,
) -> Option<*mut c_void> {
    let given = ngx_resource(params, c"GBuffer.SpecularMvec", reversed)?;
    let enough = ngx_resource(params, c"DLSSD.SpecularHitDistance", reversed).is_some()
        && ngx_has_pointer(params, c"WorldToViewMatrix", reversed)
        && ngx_has_pointer(params, c"ViewToClipMatrix", reversed);
    if !st.said_specular {
        st.said_specular = true;
        log!(
            "dlss_per_eye: reflections: {}",
            if enough {
                "their motion from their distance and each eye's cameras"
            } else {
                "no distance or cameras with them: the engine's own motion (between the eyes) stays"
            }
        );
    }
    if !enough {
        return None;
    }
    ngx_set_resource(
        params,
        c"GBuffer.SpecularMvec",
        std::ptr::null_mut(),
        reversed,
    );
    Some(given)
}

/// Upscalings after which every list that used a DLSS or a texture has run (a few frames are
/// under way at most).
pub(crate) const RETIRE_AFTER: u32 = 120;

impl State {
    /// Called at each upscaling (so inside the engine's NGX lock): releases the second DLSSs
    /// whose time has come.
    unsafe fn let_go(&mut self) {
        if self.retired.is_empty() {
            return;
        }
        let orig = ORIG_RELEASE.load(Ordering::SeqCst);
        self.retired.retain_mut(|(twin, left)| {
            *left = left.saturating_sub(1);
            if *left == 0 && orig != 0 {
                let orig: ReleaseFn = std::mem::transmute(orig);
                let r = orig(*twin as *mut c_void);
                log!("dlss_per_eye: the right eye's DLSS is not used any more: released ({r:#x})");
                return false;
            }
            true
        });
    }

    fn give_up(&mut self, why: &str) {
        self.failed = true;
        self.kept = None;
        SPLIT.store(false, Ordering::Relaxed);
        log!("dlss_per_eye: off for this run, one DLSS for both eyes again: {why}");
    }
}

// --- The offsets inside the pixel --------------------------------------------------------------------

/// The game's import slot of `amd_fidelityfx_loader_xbox.dll!ffxQuery` in build 1.0.2.1 (RVA, from
/// the executable's import directory; the next one after ffxDispatch, 0x6793fd8). larp and VODKA
/// put their own upscaler's function in it before the game starts.
const IAT_FFX_QUERY: usize = 0x0679_3fe0;
/// `ffxQueryDescUpscaleGetJitterOffset` (FidelityFX API 1.x, `ffx_upscale.h`): u64 type, pointer,
/// i32 index, i32 phase count and two pointers to f32.
const QUERY_OFFSET: u64 = 0x0001_0005;
const QUERY_OFFSET_SIZE: usize = 0x28;

type QueryFn = unsafe extern "system" fn(*mut c_void, *mut u8) -> u32;

static GAME: AtomicUsize = AtomicUsize::new(0);
static ORIG_QUERY: AtomicUsize = AtomicUsize::new(0);
static QUERY_TRIED: AtomicBool = AtomicBool::new(false);
/// The eyes alternate and have a DLSS each, as of the last picture.
static SPLIT: AtomicBool = AtomicBool::new(false);
/// `State::active`, or a second DLSS still to be released; to be read without the lock.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The import is ours; offsets the game asked it for; upscalings waited for the first.
static HOOKED: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);
/// The game was made to ask (`make_it_ask`): it is answered with its own sequence.
static OWN_SEQUENCE: AtomicBool = AtomicBool::new(false);
/// The last index asked for, and whether its count is on every second time round.
static LAST_INDEX: AtomicI32 = AtomicI32::new(0);
static SECOND_ROUND: AtomicBool = AtomicBool::new(false);
/// Offsets handed out shared by the two frames of a pair (for the log).
pub(crate) static SHARED: AtomicU64 = AtomicU64::new(0);

/// The game (build 1.0.2.1, checked by the loader) is at `base`.
pub(crate) fn game_mapped(base: usize) {
    GAME.store(base, Ordering::SeqCst);
}

/// Takes the game's import `ffxQuery`, once, when the setting is first in use.
unsafe fn share_offsets() {
    if QUERY_TRIED.swap(true, Ordering::SeqCst) {
        return;
    }
    let base = GAME.load(Ordering::SeqCst);
    if base == 0 {
        log!("dlss_per_eye: the game was not found: the offsets inside the pixel stay as they are (each eye sees half of every pixel)");
        return;
    }
    let slot = (base + IAT_FFX_QUERY) as *mut usize;
    let current = if crate::depth::mem_ok(slot as usize, 8, false) {
        slot.read_volatile()
    } else {
        0
    };
    if !crate::depth::mem_ok(current, 16, true) {
        log!("dlss_per_eye: the game's import ffxQuery is not where it was expected: the offsets inside the pixel stay as they are (each eye sees half of every pixel)");
        return;
    }
    ORIG_QUERY.store(current, Ordering::SeqCst);
    if crate::hooks::write_ptr(slot, hook_query as *const () as usize) {
        HOOKED.store(true, Ordering::SeqCst);
        log!("hook: the game's import ffxQuery (dlss_per_eye: both eyes go through all the offsets inside the pixel)");
    } else {
        log!("dlss_per_eye: the game's import ffxQuery could not be changed: the offsets inside the pixel stay as they are");
    }
}

/// Upscalings with the setting on after which a game that has not asked for one offset works them
/// out by itself.
const ASKS_WITHIN: u64 = 120;

/// Build 1.0.2.1, in the function that works out a frame's offset (RVA 0x28ef560; found in the
/// executable as the one caller of ffxQuery with `QUERY_OFFSET`): a compare of a byte of the
/// upscaler's object with 1 (and a load that leaves the flags alone), then a short `jne` to where
/// it asks ffxQuery. With 1, as the game has it, it goes on to its own R2 sequence (`r2`) and never
/// asks. Both ways end in the same code, with the offset stored as it is. Made to jump always, it
/// asks for each.
const BRANCH: usize = 0x028e_f574;
const BRANCH_CODE: [u8; 16] = [
    0x80, 0xB9, 0x49, 0x01, 0x00, 0x00, 0x01, // cmp byte ptr [rcx+149h], 1
    0x8B, 0x84, 0x99, 0x10, 0x01, 0x00, 0x00, // mov eax, [rcx+rbx*4+110h]
    0x75, 0x57, // jne
];
/// The `jne` in it.
const BRANCH_JUMP: usize = 14;

/// The game asks for no offsets: turns the branch above, once, so that it does.
unsafe fn make_it_ask() {
    if !HOOKED.load(Ordering::Relaxed)
        || ASKED.load(Ordering::Relaxed) != 0
        || WAITED.fetch_add(1, Ordering::Relaxed) + 1 != ASKS_WITHIN
    {
        return;
    }
    let at = GAME.load(Ordering::SeqCst) + BRANCH;
    let code = crate::depth::mem_ok(at, BRANCH_CODE.len(), true)
        .then(|| (at as *const [u8; BRANCH_CODE.len()]).read_unaligned());
    if code != Some(BRANCH_CODE) {
        log!("dlss_per_eye: the game's code for the offsets inside the pixel is not what was expected ({code:02x?}): they stay as they are");
        return;
    }
    let jump = (at + BRANCH_JUMP) as *mut u8;
    let (mut old, mut back) = (PAGE_PROTECTION_FLAGS(0), PAGE_PROTECTION_FLAGS(0));
    if VirtualProtect(jump.cast(), 1, PAGE_EXECUTE_READWRITE, &mut old).is_err() {
        log!("dlss_per_eye: the game's code for the offsets inside the pixel could not be changed: they stay as they are");
        return;
    }
    OWN_SEQUENCE.store(true, Ordering::SeqCst);
    // One byte (jne to jmp): whole for whoever runs it now.
    jump.write_volatile(0xEB);
    let _ = VirtualProtect(jump.cast(), 1, old, &mut back);
    let _ = FlushInstructionCache(GetCurrentProcess(), Some(jump as *const c_void), 1);
    log!("dlss_per_eye: the game worked out the offsets inside the pixel by itself; it asks for them now, and both eyes share them");
}

/// The game's own offset number `i` (pixels), as its code works it out: the R2 sequence, in single
/// precision with one rounding for the product and the sum.
fn r2(i: i32) -> [f32; 2] {
    [0.754_877_6f32, 0.569_840_25].map(|step| {
        let v = (i as f32).mul_add(step, 0.5);
        v - v.floor() - 0.5
    })
}

/// The offset a frame gets when the two frames of a pair, one per eye, share it. The game counts
/// its frames from 0 to `count` less one and again: `second` says that this is every second time
/// round, so that all `count` offsets come up in two rounds.
fn shared_index(index: i32, count: i32, second: bool) -> i32 {
    (index + if second { count } else { 0 }).div_euclid(2)
}

/// Whether the game's count went round between `last` and `index`.
fn went_round(last: i32, index: i32, count: i32) -> bool {
    last - index > count / 2
}

unsafe extern "system" fn hook_query(context: *mut c_void, desc: *mut u8) -> u32 {
    let orig: QueryFn = std::mem::transmute(ORIG_QUERY.load(Ordering::SeqCst));
    if desc.is_null() || desc.cast::<u64>().read_unaligned() != QUERY_OFFSET {
        return orig(context, desc);
    }
    ASKED.fetch_add(1, Ordering::Relaxed);
    let asked = desc.add(0x10).cast::<i32>().read_unaligned();
    let count = desc.add(0x14).cast::<i32>().read_unaligned();
    let mut index = asked;
    if count > 0 {
        // (Only the thread that builds the frame asks.)
        if went_round(LAST_INDEX.swap(asked, Ordering::Relaxed), asked, count) {
            SECOND_ROUND.fetch_xor(true, Ordering::Relaxed);
        }
        if SPLIT.load(Ordering::Relaxed) {
            index = shared_index(asked, count, SECOND_ROUND.load(Ordering::Relaxed));
            SHARED.fetch_add(1, Ordering::Relaxed);
        }
    }
    if OWN_SEQUENCE.load(Ordering::Relaxed) {
        let out = [0x18, 0x20].map(|at| desc.add(at).cast::<*mut f32>().read_unaligned());
        if out.iter().all(|p| !p.is_null()) {
            for (p, v) in out.into_iter().zip(r2(index)) {
                p.write_unaligned(v);
            }
            return 0;
        }
    }
    if index == asked {
        return orig(context, desc);
    }
    let mut own = [0u64; QUERY_OFFSET_SIZE / 8];
    let own = own.as_mut_ptr().cast::<u8>();
    std::ptr::copy_nonoverlapping(desc, own, QUERY_OFFSET_SIZE);
    own.add(0x10).cast::<i32>().write(index);
    orig(context, own)
}

// --- NGX's parameter map (the slots are explained in depth.rs) ------------------------------------------

unsafe fn ngx_i32(params: *const c_void, name: &CStr, reversed: bool) -> Option<i32> {
    type Get = unsafe extern "system" fn(*const c_void, *const c_char, *mut i32) -> u32;
    let f: Get = std::mem::transmute(method(params, if reversed { 12 } else { 11 })?);
    let mut out = 0i32;
    succeeded(f(params, name.as_ptr(), &mut out)).then_some(out)
}

unsafe fn ngx_has_pointer(params: *const c_void, name: &CStr, reversed: bool) -> bool {
    type Get = unsafe extern "system" fn(*const c_void, *const c_char, *mut *mut c_void) -> u32;
    let Some(f) = method(params, if reversed { 15 } else { 8 }) else {
        return false;
    };
    let f: Get = std::mem::transmute(f);
    let mut out: *mut c_void = std::ptr::null_mut();
    succeeded(f(params, name.as_ptr(), &mut out)) && !out.is_null()
}

unsafe fn ngx_set_i32(params: *const c_void, name: &CStr, value: i32, reversed: bool) {
    type Set = unsafe extern "system" fn(*const c_void, *const c_char, i32);
    if let Some(f) = method(params, if reversed { 4 } else { 3 }) {
        let f: Set = std::mem::transmute(f);
        f(params, name.as_ptr(), value);
    }
}

pub(crate) unsafe fn ngx_set_f32(params: *const c_void, name: &CStr, value: f32, reversed: bool) {
    type Set = unsafe extern "system" fn(*const c_void, *const c_char, f32);
    if let Some(f) = method(params, if reversed { 1 } else { 6 }) {
        let f: Set = std::mem::transmute(f);
        f(params, name.as_ptr(), value);
    }
}

unsafe fn ngx_set_resource(params: *const c_void, name: &CStr, value: *mut c_void, reversed: bool) {
    type Set = unsafe extern "system" fn(*const c_void, *const c_char, *mut c_void);
    if let Some(f) = method(params, if reversed { 6 } else { 1 }) {
        let f: Set = std::mem::transmute(f);
        f(params, name.as_ptr(), value);
    }
}

// --- The cameras ---------------------------------------------------------------------------------------

/// The frames' places are counted from a point that moves with the camera in whole tiles of this
/// size (m; vivr `viewport.rs`, `TILE_M`).
const TILE_M: f64 = 32.0;
/// A camera that went further than this from one frame to the next (m) jumped. (Twice this for two
/// frames is as far as a distance can be told apart from the next tile's.)
const JUMP_M: f64 = 8.0;

/// Clip space of the camera `now` to clip space of `then` (row vectors, depth 1 at the near
/// plane), for points of the world that do not move. `aspect`: the picture's, for a frame without
/// its own; `frames`: how many frames apart the two are. `None`: the camera jumped.
fn clip_to_clip(now: &Cam, then: &Cam, aspect: f64, frames: u32) -> Option<[f32; 16]> {
    let (a, b) = (now.view_to_world(), then.view_to_world());
    let row = |m: &[f32; 16], i: usize| [0, 1, 2].map(|k| f64::from(m[i * 4 + k]));
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (at, was) = (row(&a, 3), row(&b, 3));
    let mut moved = [at[0] - was[0], at[1] - was[1], at[2] - was[2]];
    for v in &mut moved[..2] {
        *v -= (*v / TILE_M).round() * TILE_M;
    }
    let most = JUMP_M * f64::from(frames);
    if dot(moved, moved) > most * most {
        return None;
    }
    // (1 / tan across, 1 / tan up, and depth = b / distance - a.)
    // (0.5.107) And how far off the middle each was drawn (`lens_view`).
    let (sa, sb) = (now.shift.map(f64::from), then.shift.map(f64::from));
    let lens = |c: &Cam| {
        let up = 1.0 / (f64::from(c.fov_deg).to_radians() * 0.5).tan();
        let shape = if c.aspect > 0.0 {
            f64::from(c.aspect)
        } else {
            aspect
        };
        let (n, f) = (f64::from(c.near), f64::from(c.far));
        (up / shape, up, n / (f - n), n * f / (f - n))
    };
    let (nx, ny, na, nb) = lens(now);
    let (tx, ty, ta, tb) = lens(then);
    let from_clip = [
        [1.0 / nx, 0.0, 0.0, 0.0],
        [0.0, 1.0 / ny, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0 / nb],
        [sa[0] / nx, sa[1] / ny, -1.0, na / nb],
    ];
    let mut view = [[0f64; 4]; 4];
    for (i, r) in view.iter_mut().enumerate().take(3) {
        for (j, v) in r.iter_mut().enumerate().take(3) {
            *v = dot(row(&a, i), row(&b, j));
        }
    }
    for (j, v) in view[3].iter_mut().enumerate().take(3) {
        *v = dot(moved, row(&b, j));
    }
    view[3][3] = 1.0;
    let to_clip = [
        [tx, 0.0, 0.0, 0.0],
        [0.0, ty, 0.0, 0.0],
        [sb[0], sb[1], ta, -1.0],
        [0.0, 0.0, tb, 0.0],
    ];
    let mul = |x: &[[f64; 4]; 4], y: &[[f64; 4]; 4]| -> [[f64; 4]; 4] {
        std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| x[i][k] * y[k][j]).sum()))
    };
    let m = mul(&mul(&from_clip, &view), &to_clip);
    Some(std::array::from_fn(|i| m[i / 4][i % 4] as f32))
}

// --- Joining the motion ----------------------------------------------------------------------------------

const SHADER: &str = r#"
cbuffer C : register(b0) {
    // Clip space of this picture to that of this eye's last one, and to that of the picture
    // before (the other eye's), for what stands still.
    row_major float4x4 to_own;
    row_major float4x4 to_before;
    uint2 size;
    float2 scale;   // the motion's units to pixels
    float2 grid;    // the offset inside the pixel of the picture before less this one's
    uint join;
    uint unused;
};
Texture2D<float>  depth : register(t0);
Texture2D<float4> motion : register(t1);
Texture2D<float4> last : register(t2);      // the picture before: motion (pixels), depth, known
RWTexture2D<float2> joined : register(u0);
RWTexture2D<float4> keep : register(u1);

// Where the point is with the other camera, in pixels; its depth there. False: behind it.
bool place(float4 c, row_major float4x4 m, out float2 at, out float d) {
    float4 o = mul(c, m);
    bool ahead = o.w > 1e-6;
    float w = ahead ? o.w : 1.0;
    at = float2(o.x / w * 0.5 + 0.5, 0.5 - o.y / w * 0.5) * float2(size);
    d = o.z / w;
    return ahead;
}

bool near_to(float a, float b) { return abs(a - b) <= max(1e-5, 0.04 * abs(b)); }

[numthreads(8, 8, 1)]
void cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    float2 full = float2(size);
    float2 at = float2(id.xy) + 0.5;
    float d = depth.Load(int3(id.xy, 0));
    float2 m = motion.Load(int3(id.xy, 0)).xy * scale;
    bool known = all(abs(m) < full);        // (false for what is not a number)
    if (!known) m = float2(0, 0);
    keep[id.xy] = float4(m, d, known ? 1.0 : 0.0);
    float2 o = m;
    if (join != 0) {
        float4 c = float4(at.x / full.x * 2.0 - 1.0, 1.0 - at.y / full.y * 2.0, d, 1.0);
        float2 own, before;
        float own_d, before_d;
        bool has_own = place(c, to_own, own, own_d);
        bool has_before = place(c, to_before, before, before_d);
        // Without the picture before: as the world stands still, and what the point moved by
        // itself in the last frame, twice.
        if (has_own) {
            o = own - at;
            if (known && has_before) o += 2.0 * (m - (before - at));
        }
        float2 q = at + m + grid;
        if (known && all(q >= 0) && all(q < full)) {
            // The point in the picture before: at the depth it should have there if it stands
            // still, or at the depth it has now (a cabin, a held gun, that go with the camera).
            // At an edge the nearest pixel may be of something else: the closest of the four
            // around that fits, never a mix.
            float4 old = last.Load(int3(int2(q), 0));
            bool fits = old.w > 0.5 && ((has_before && near_to(old.z, before_d)) || near_to(old.z, d));
            if (!fits) {
                float best = 2.0;
                int2 base = int2(floor(q - 0.5));
                [unroll] for (int i = 0; i < 4; i++) {
                    int2 t = base + int2(i & 1, i >> 1);
                    if (any(t < 0) || any(t >= int2(size))) continue;
                    float4 k = last.Load(int3(t, 0));
                    float2 way = float2(t) + 0.5 - q;
                    float gap = dot(way, way);
                    if (gap < best && k.w > 0.5
                        && ((has_before && near_to(k.z, before_d)) || near_to(k.z, d))) {
                        best = gap;
                        old = k;
                        fits = true;
                    }
                }
            }
            if (fits) o = m + old.xy;
        }
        if (!all(abs(o) < full * 4.0)) o = m;
    }
    joined[id.xy] = o / scale;
}
"#;

/// Descriptors per picture: depth, motion, last (read), joined, keep (written).
const DESCS: usize = 5;
/// Pictures whose descriptors are kept apart (lists recorded and not yet run).
const SLOTS: usize = 8;
/// Textures the joined motion goes round.
const JOINED_TEXTURES: usize = 4;
const KEEP_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// The state our textures are in whenever no pass of ours writes them (DLSS reads them).
pub(crate) const READABLE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(
    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0,
);

#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    to_own: [f32; 16],
    to_before: [f32; 16],
    size: [u32; 2],
    scale: [f32; 2],
    grid: [f32; 2],
    join: u32,
    unused: u32,
}
const CONSTANTS: u32 = (size_of::<Constants>() / 4) as u32;

struct Gpu {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    increment: usize,
    joined: Vec<ID3D12Resource>,
    /// The motion (pixels) and depth kept: the last picture's first, then the one to write.
    keep: Vec<ID3D12Resource>,
    size: (u32, u32),
    /// Textures of sizes before, and the picture they were last used in.
    old: Vec<(usize, Vec<ID3D12Resource>)>,
    next: usize,
}

/// The pass over one picture, recorded into the title's list right before DLSS. Keeps its motion
/// for the next picture and, with `join`, gives the motion to this eye's own last picture.
/// `Ok(None)`: not joined.
#[allow(clippy::too_many_arguments)]
unsafe fn pass(
    st: &mut State,
    list: *mut c_void,
    params: *const c_void,
    reversed: bool,
    now: &Cam,
    own: Option<Cam>,
    kept: Option<Kept>,
    join: bool,
) -> Result<Option<*mut c_void>, String> {
    let texture = |name: &CStr| {
        ngx_resource(params, name, reversed).and_then(|p| {
            windows::core::IUnknown::from_raw_borrowed(&p)
                .and_then(|u| u.cast::<ID3D12Resource>().ok())
        })
    };
    let (Some(depth), Some(motion)) = (texture(c"Depth"), texture(c"MotionVectors")) else {
        return Err("DLSS was given no depth or no motion".into());
    };
    let flags = ngx_i32(params, c"DLSS.Feature.Create.Flags", reversed).unwrap_or(0);
    if flags & (FLAG_MV_LOW_RES | FLAG_DEPTH_INVERTED | FLAG_MV_JITTERED)
        != FLAG_MV_LOW_RES | FLAG_DEPTH_INVERTED
    {
        return Err(format!(
            "the motion or the depth is of another kind (DLSS made with flags {flags:#x})"
        ));
    }
    let (md, dd) = (motion.GetDesc(), depth.GetDesc());
    let (width, height) = (md.Width as u32, md.Height);
    let u32_of = |name: &CStr| ngx_u32(params, name, reversed).filter(|v| *v > 0);
    let render = [
        u32_of(c"DLSS.Render.Subrect.Dimensions.Width").unwrap_or(width),
        u32_of(c"DLSS.Render.Subrect.Dimensions.Height").unwrap_or(height),
    ];
    if render[0] > width
        || render[1] > height
        || u64::from(render[0]) > dd.Width
        || render[1] > dd.Height
        || md.SampleDesc.Count != 1
        || dd.SampleDesc.Count != 1
    {
        return Err(format!(
            "the motion ({width}x{height}) or the depth ({}x{}) does not cover the picture ({}x{})",
            dd.Width, dd.Height, render[0], render[1]
        ));
    }
    let f32_of = |name: &CStr| ngx_f32(params, name, reversed).filter(|v| v.is_finite());
    let scale =
        [c"MV.Scale.X", c"MV.Scale.Y"].map(|n| f32_of(n).filter(|v| *v != 0.0).unwrap_or(1.0));
    let jitter =
        [c"Jitter.Offset.X", c"Jitter.Offset.Y"].map(|n| f32_of(n).unwrap_or(0.0).clamp(-1.0, 1.0));
    let aspect = match (u32_of(c"OutWidth"), u32_of(c"OutHeight")) {
        (Some(w), Some(h)) => f64::from(w) / f64::from(h),
        _ => f64::from(render[0]) / f64::from(render[1]),
    };

    let Some(unknown) = windows::core::IUnknown::from_raw_borrowed(&list) else {
        return Err("DLSS was given no command list".into());
    };
    let Ok(glist) = unknown.cast::<ID3D12GraphicsCommandList>() else {
        return Err("DLSS was not given a Direct3D 12 command list".into());
    };
    if st.gpu.is_none() {
        let mut device: Option<ID3D12Device> = None;
        motion
            .GetDevice(&mut device)
            .map_err(|e| format!("the motion texture's device: {e}"))?;
        st.gpu = Some(Gpu::new(device.ok_or("the motion texture has no device")?)?);
    }
    let Some(gpu) = st.gpu.as_mut() else {
        return Ok(None);
    };
    let fresh = gpu.ensure(width, height)?;
    let ways = match (own, kept) {
        (Some(own), Some(k)) if join && !fresh && k.render == render => {
            clip_to_clip(now, &own, aspect, 2).zip(clip_to_clip(now, &k.cam, aspect, 1))
        }
        _ => None,
    };
    let consts = Constants {
        to_own: ways.map_or([0.0; 16], |w| w.0),
        to_before: ways.map_or([0.0; 16], |w| w.1),
        size: render,
        scale,
        // (A point is drawn at its place plus the offset, as the game's projection and vodka's
        // `jitter_pixels` have it; the motion has no offsets in it.)
        grid: kept.map_or([0.0; 2], |k| {
            [k.jitter[0] - jitter[0], k.jitter[1] - jitter[1]]
        }),
        join: u32::from(ways.is_some()),
        unused: 0,
    };
    let joined = gpu.record(&glist, &depth, &motion, &consts)?;
    st.kept = Some(Kept {
        step: st.step,
        cam: *now,
        jitter,
        render,
    });
    if ways.is_some() && !st.said_first {
        st.said_first = true;
        log!(
            "dlss_per_eye: first motion joined: {}x{} of {width}x{height}, format {}, depth format {}, scale {scale:?}, flags {flags:#x}, fov {:.1}, shape {:.3}",
            render[0],
            render[1],
            md.Format.0,
            dd.Format.0,
            now.fov_deg,
            if now.aspect > 0.0 { f64::from(now.aspect) } else { aspect }
        );
    }
    // (DLSS gets it without a reference of its own: the ring keeps it alive.)
    Ok(ways.map(|_| joined.as_raw()))
}

impl Gpu {
    unsafe fn new(device: ID3D12Device) -> Result<Gpu, String> {
        let e = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 2,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANTS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let root = render::serialize_root(&device, &desc)?;
        let code = render::compile(SHADER, s!("cs"), s!("cs_5_0"))?;
        let pso: ID3D12PipelineState = device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                // SAFETY: a copy of the pointer without a reference of its own, never dropped.
                pRootSignature: ManuallyDrop::new(std::mem::transmute_copy(&root)),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            })
            .map_err(e("CreateComputePipelineState (dlss_per_eye)"))?;
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (SLOTS * DESCS) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .map_err(e("CreateDescriptorHeap (dlss_per_eye)"))?;
        let increment = device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        Ok(Gpu {
            device,
            root,
            pso,
            heap,
            increment,
            joined: Vec::new(),
            keep: Vec::new(),
            size: (0, 0),
            old: Vec::new(),
            next: 0,
        })
    }

    /// Our textures at this size; whether they are new (nothing kept in them).
    unsafe fn ensure(&mut self, width: u32, height: u32) -> Result<bool, String> {
        let next = self.next;
        self.old
            .retain(|(at, _)| next.wrapping_sub(*at) < RETIRE_AFTER as usize);
        if self.size == (width, height) && self.keep.len() == 2 {
            return Ok(false);
        }
        // Lists not yet run may still use the old ones: kept for some pictures more.
        let mut old = std::mem::take(&mut self.joined);
        old.append(&mut self.keep);
        self.old.push((self.next, old));
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let make = |format| -> Result<ID3D12Resource, String> {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Alignment: 0,
                Width: u64::from(width),
                Height: height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            };
            let mut tex: Option<ID3D12Resource> = None;
            self.device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    READABLE,
                    None,
                    &mut tex,
                )
                .map_err(|e| format!("CreateCommittedResource (dlss_per_eye): {e}"))?;
            tex.ok_or_else(|| "CreateCommittedResource gave no texture".to_string())
        };
        let joined = (0..JOINED_TEXTURES)
            .map(|_| make(DXGI_FORMAT_R16G16_FLOAT))
            .collect::<Result<Vec<_>, _>>()?;
        self.keep = vec![make(KEEP_FORMAT)?, make(KEEP_FORMAT)?];
        self.joined = joined;
        self.size = (width, height);
        log!("dlss_per_eye: textures of {width}x{height} for the motion");
        Ok(true)
    }

    /// Records the pass; gives the texture the joined motion is written to.
    unsafe fn record(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        depth: &ID3D12Resource,
        motion: &ID3D12Resource,
        consts: &Constants,
    ) -> Result<ID3D12Resource, String> {
        let (df, mf) = (depth.GetDesc().Format, motion.GetDesc().Format);
        let (Some(df), Some(mf)) = (depth_view_format(df), motion_view_format(mf)) else {
            return Err(format!(
                "the depth or the motion has a format this build does not read ({}, {})",
                df.0, mf.0
            ));
        };
        let slot = self.next % SLOTS;
        let joined = self.joined[self.next % JOINED_TEXTURES].clone();
        self.next = self.next.wrapping_add(1);
        let (last, keep) = (self.keep[0].clone(), self.keep[1].clone());
        let cpu = self.heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: cpu + (slot * DESCS + i) * self.increment,
        };
        for (i, (tex, format)) in [(depth, df), (motion, mf), (&last, KEEP_FORMAT)]
            .into_iter()
            .enumerate()
        {
            self.device.CreateShaderResourceView(
                tex,
                Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                            PlaneSlice: 0,
                            ResourceMinLODClamp: 0.0,
                        },
                    },
                }),
                at(i),
            );
        }
        for (i, (tex, format)) in [(&joined, DXGI_FORMAT_R16G16_FLOAT), (&keep, KEEP_FORMAT)]
            .into_iter()
            .enumerate()
        {
            self.device.CreateUnorderedAccessView(
                tex,
                None,
                Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_UAV {
                            MipSlice: 0,
                            PlaneSlice: 0,
                        },
                    },
                }),
                at(3 + i),
            );
        }
        let mut table = self.heap.GetGPUDescriptorHandleForHeapStart();
        table.ptr += (slot * DESCS * self.increment) as u64;
        // (The depth and the motion are readable here, as DLSS is about to read them. DLSS sets
        // its own heaps and pipeline after this, and the engine the title's again after DLSS.)
        list.ResourceBarrier(&[
            transition(&joined, READABLE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            transition(&keep, READABLE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
        list.SetComputeRootSignature(&self.root);
        list.SetPipelineState(&self.pso);
        list.SetComputeRootDescriptorTable(0, table);
        list.SetComputeRoot32BitConstants(1, CONSTANTS, std::ptr::from_ref(consts).cast(), 0);
        list.Dispatch(consts.size[0].div_ceil(8), consts.size[1].div_ceil(8), 1);
        list.ResourceBarrier(&[
            transition(&joined, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, READABLE),
            transition(&keep, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, READABLE),
        ]);
        self.keep.swap(0, 1);
        Ok(joined)
    }
}

#[cfg(test)]
#[path = "eyedlss_tests.rs"]
pub(crate) mod tests;
