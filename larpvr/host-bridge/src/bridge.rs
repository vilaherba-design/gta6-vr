//! Puente larp-vr (0.5.19): this DLL inside larp-vr's `larp.exe`, which shows the game in the
//! headset itself (github.com/egaliTechnology/larp-vr, GPL-3.0; its OpenXR code is in
//! `crates/larp-gpu/src/vr/openxr.rs`). Here nothing is drawn and no OpenXR session is made: only
//! the loader runs (so `vivr.dll` gets its link block) and larp-vr's own OpenXR calls are watched
//! to give the mod the head and the controllers, in the blocks it already reads (VRP1 and VRH1,
//! `shm.rs`).
//!
//! How: larp-vr loads `openxr_loader.dll` at run time and asks it for `xrGetInstanceProcAddr` with
//! `GetProcAddress`. The program's `GetProcAddress` import is hooked; the `xrGetInstanceProcAddr`
//! it returns is ours, and that one hands out wrappers of:
//!
//! - `xrCreateAction` and `xrCreateActionSpace`: which action (larp-vr's names: `left_pose`,
//!   `glove_pose` = right grip, `right_pose` = right aim...) is which space;
//! - `xrGetActionStateFloat/Boolean/Vector2f`: the triggers, grips, buttons and sticks, by name;
//! - `xrLocateViews`: on every headset frame, the head (the two eyes' middle) is published, and
//!   both grips are located in the same space at the same time and published with the buttons.
//!
//! (0.5.18-puente.2) Our controls on top of larp-vr's: `xrSyncActions` is wrapped too. After each
//! sync the controllers are read here, made into an Xbox pad, changed as `pad.rs` changes it for
//! the game (the mod's strafe aim, snap turn, room steps, walking where the left hand points,
//! grips in a holster kept from the game, B = bullet time on foot, driving with the left stick,
//! the mod's menu at rest) and the action states larp-vr then asks for are answered from that pad.
//! larp-vr maps them to the game's pad as before (grips = LB/RB, A/B/X/Y, triggers, sticks).
//!
//! Turned on with `VIVR_PUENTE_LARPVR=1` in the environment (the launcher of the joint copy).

use std::collections::HashMap;
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use openxr_sys as xr;
use xr::pfn;
use xr::Handle as _;

use windows::core::{s, PCSTR};
use windows::Win32::Foundation::{FARPROC, HMODULE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

use crate::{log, shm};

/// Whether the launcher asked for the bridge.
pub(crate) fn wanted() -> bool {
    std::env::var("VIVR_PUENTE_LARPVR")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "si" | "on"))
}

static REAL_GPA: AtomicUsize = AtomicUsize::new(0);
static REAL_GIPA: AtomicUsize = AtomicUsize::new(0);
static REAL_CREATE_ACTION: AtomicUsize = AtomicUsize::new(0);
static REAL_CREATE_ACTION_SPACE: AtomicUsize = AtomicUsize::new(0);
static REAL_GET_FLOAT: AtomicUsize = AtomicUsize::new(0);
static REAL_GET_BOOL: AtomicUsize = AtomicUsize::new(0);
static REAL_GET_VEC2: AtomicUsize = AtomicUsize::new(0);
static REAL_LOCATE_VIEWS: AtomicUsize = AtomicUsize::new(0);
static REAL_LOCATE_SPACE: AtomicUsize = AtomicUsize::new(0);
static REAL_SYNC: AtomicUsize = AtomicUsize::new(0);
static REAL_APPLY_HAPTIC: AtomicUsize = AtomicUsize::new(0);
static REAL_STOP_HAPTIC: AtomicUsize = AtomicUsize::new(0);

static FRAMES: AtomicU32 = AtomicU32::new(0);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static LOGGED_HEAD: AtomicBool = AtomicBool::new(false);
static LOGGED_HANDS: AtomicBool = AtomicBool::new(false);
static LAST_REPORT_US: AtomicU64 = AtomicU64::new(0);

/// What the wrappers saw: actions by handle, the pose spaces by role, the newest input values.
#[derive(Default)]
struct Seen {
    actions: HashMap<u64, String>,
    /// [left grip, right grip, right aim, left aim].
    spaces: [u64; 4],
    floats: HashMap<String, f32>,
    bools: HashMap<String, bool>,
    sticks: HashMap<String, [f32; 2]>,
    /// Action handles by name (the reverse of `actions`).
    by_name: HashMap<String, u64>,
    /// What larp-vr is told after the newest sync (by action name).
    out_f: HashMap<String, f32>,
    out_b: HashMap<String, bool>,
    out_v: HashMap<String, [f32; 2]>,
    /// The left hand's heading from the head's, and when (bridge publish).
    hand_turn: Option<(f32, Instant)>,
    pad: PadState,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn with_seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Seen::default))
}

fn now_us() -> u64 {
    let mut g = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Instant::now).elapsed().as_micros() as u64
}

// --- Install ---------------------------------------------------------------------------------------

unsafe fn rd<T: Copy>(base: usize, off: usize) -> T {
    ((base + off) as *const T).read_unaligned()
}

/// Points every import of `GetProcAddress` in the program (from kernel32 or the api-set dll) at
/// `hook`. Returns how many slots were changed.
unsafe fn patch_get_proc_address(hook: usize) -> usize {
    let Ok(m) = GetModuleHandleW(None) else {
        return 0;
    };
    let base = m.0 as usize;
    if rd::<u16>(base, 0) != 0x5A4D {
        return 0;
    }
    let nt = base + rd::<u32>(base, 0x3C) as usize;
    if rd::<u32>(nt, 0) != 0x0000_4550 || rd::<u16>(nt, 24) != 0x20B {
        return 0;
    }
    let import_rva = rd::<u32>(nt, 24 + 112 + 8) as usize;
    if import_rva == 0 {
        return 0;
    }
    let mut patched = 0;
    let mut desc = base + import_rva;
    loop {
        let original_first_thunk = rd::<u32>(desc, 0) as usize;
        let name_rva = rd::<u32>(desc, 12) as usize;
        let first_thunk = rd::<u32>(desc, 16) as usize;
        if name_rva == 0 && first_thunk == 0 {
            break;
        }
        let dll = CStr::from_ptr((base + name_rva) as *const c_char)
            .to_string_lossy()
            .to_ascii_lowercase();
        if (dll == "kernel32.dll" || dll.starts_with("api-ms-win-core-libraryloader"))
            && original_first_thunk != 0
        {
            let mut i = 0usize;
            loop {
                let entry = rd::<u64>(base + original_first_thunk, 8 * i);
                if entry == 0 {
                    break;
                }
                if entry >> 63 == 0 {
                    let by_name = base + (entry as usize & 0x7FFF_FFFF) + 2;
                    if CStr::from_ptr(by_name as *const c_char).to_bytes() == b"GetProcAddress" {
                        let slot = (base + first_thunk + 8 * i) as *mut usize;
                        let old = slot.read_volatile();
                        if old != hook && crate::hooks::write_ptr(slot, hook) {
                            if REAL_GPA.load(Ordering::SeqCst) == 0 {
                                REAL_GPA.store(old, Ordering::SeqCst);
                            }
                            patched += 1;
                        }
                    }
                }
                i += 1;
            }
        }
        desc += 20;
    }
    patched
}

/// Under the loader lock (DllMain): memory writes and plain kernel32 calls only.
pub(crate) fn install() {
    shm::create();
    // SAFETY: the program's own image, bound before any mod DLL loads; the original is kept.
    unsafe {
        if let Ok(k) = GetModuleHandleW(windows::core::w!("kernel32.dll")) {
            if let Some(p) = GetProcAddress(k, s!("GetProcAddress")) {
                REAL_GPA.store(p as usize, Ordering::SeqCst);
            }
        }
        let n = patch_get_proc_address(hook_get_proc_address as *const () as usize);
        if n == 0 {
            log!("puente larp-vr: the program does not import GetProcAddress: no head or hands for the mod");
        } else {
            log!("puente larp-vr: watching larp-vr's OpenXR ({n} GetProcAddress import(s)); this DLL draws nothing");
        }
    }
}

// --- GetProcAddress and xrGetInstanceProcAddr ------------------------------------------------------

type Gpa = unsafe extern "system" fn(HMODULE, PCSTR) -> FARPROC;

unsafe extern "system" fn hook_get_proc_address(module: HMODULE, name: PCSTR) -> FARPROC {
    let real: Gpa = std::mem::transmute(REAL_GPA.load(Ordering::SeqCst));
    let out = real(module, name);
    // An ordinal is a number below 0x10000, not a name.
    if out.is_some()
        && name.0 as usize > 0xFFFF
        && CStr::from_ptr(name.0 as *const c_char).to_bytes() == b"xrGetInstanceProcAddr"
    {
        REAL_GIPA.store(out.map_or(0, |f| f as usize), Ordering::SeqCst);
        log!("puente larp-vr: larp-vr asked for xrGetInstanceProcAddr: it gets ours");
        // SAFETY: same signature as the real one.
        return Some(std::mem::transmute::<
            pfn::GetInstanceProcAddr,
            unsafe extern "system" fn() -> isize,
        >(hook_gipa));
    }
    out
}

unsafe extern "system" fn hook_gipa(
    instance: xr::Instance,
    name: *const c_char,
    function: *mut Option<pfn::VoidFunction>,
) -> xr::Result {
    let real: pfn::GetInstanceProcAddr = std::mem::transmute(REAL_GIPA.load(Ordering::SeqCst));
    let r = real(instance, name, function);
    if r.into_raw() < 0 || name.is_null() || function.is_null() {
        return r;
    }
    let Some(f) = *function else { return r };
    let n = CStr::from_ptr(name).to_bytes();
    let swap = |store: &AtomicUsize, hook: usize| {
        store.store(f as usize, Ordering::SeqCst);
        // SAFETY: a function pointer of the same signature as the real one.
        *function = Some(std::mem::transmute::<usize, pfn::VoidFunction>(hook));
    };
    match n {
        b"xrCreateAction" => swap(
            &REAL_CREATE_ACTION,
            hook_create_action as *const () as usize,
        ),
        b"xrCreateActionSpace" => swap(
            &REAL_CREATE_ACTION_SPACE,
            hook_create_action_space as *const () as usize,
        ),
        b"xrGetActionStateFloat" => swap(&REAL_GET_FLOAT, hook_get_float as *const () as usize),
        b"xrGetActionStateBoolean" => swap(&REAL_GET_BOOL, hook_get_bool as *const () as usize),
        b"xrGetActionStateVector2f" => swap(&REAL_GET_VEC2, hook_get_vec2 as *const () as usize),
        b"xrLocateViews" => swap(&REAL_LOCATE_VIEWS, hook_locate_views as *const () as usize),
        b"xrSyncActions" => swap(&REAL_SYNC, hook_sync as *const () as usize),
        // (puente.3) The punches' buzz on top of larp-vr's rumble (fist.rs).
        b"xrApplyHapticFeedback" => {
            swap(&REAL_APPLY_HAPTIC, hook_apply_haptic as *const () as usize)
        }
        b"xrStopHapticFeedback" => swap(&REAL_STOP_HAPTIC, hook_stop_haptic as *const () as usize),
        // Not wrapped: kept to locate the grips ourselves.
        b"xrLocateSpace" => REAL_LOCATE_SPACE.store(f as usize, Ordering::SeqCst),
        _ => {}
    }
    r
}

// --- Actions ----------------------------------------------------------------------------------------

unsafe extern "system" fn hook_create_action(
    set: xr::ActionSet,
    info: *const xr::ActionCreateInfo,
    action: *mut xr::Action,
) -> xr::Result {
    let real: pfn::CreateAction = std::mem::transmute(REAL_CREATE_ACTION.load(Ordering::SeqCst));
    let r = real(set, info, action);
    if r.into_raw() >= 0 && !info.is_null() && !action.is_null() {
        let raw = &(*info).action_name;
        let bytes: Vec<u8> = raw
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect();
        let name = String::from_utf8_lossy(&bytes).into_owned();
        let handle = (*action).into_raw();
        crate::guarded("the bridge's action hook", || {
            with_seen(|s| {
                s.by_name.insert(name.clone(), handle);
                s.actions.insert(handle, name);
            })
        });
    }
    r
}

unsafe extern "system" fn hook_create_action_space(
    session: xr::Session,
    info: *const xr::ActionSpaceCreateInfo,
    space: *mut xr::Space,
) -> xr::Result {
    let real: pfn::CreateActionSpace =
        std::mem::transmute(REAL_CREATE_ACTION_SPACE.load(Ordering::SeqCst));
    let r = real(session, info, space);
    if r.into_raw() >= 0 && !info.is_null() && !space.is_null() {
        let action = (*info).action.into_raw();
        let sp = (*space).into_raw();
        crate::guarded("the bridge's space hook", || {
            with_seen(|s| {
                let role = match s.actions.get(&action).map(String::as_str) {
                    Some("left_pose") => Some(0),
                    Some("glove_pose") => Some(1),
                    Some("right_pose") => Some(2),
                    Some("left_pointer") => Some(3),
                    _ => None,
                };
                if let Some(i) = role {
                    s.spaces[i] = sp;
                    log!(
                        "puente larp-vr: pose space {} = {}",
                        ["left grip", "right grip", "right aim", "left aim"][i],
                        s.actions.get(&action).cloned().unwrap_or_default()
                    );
                }
            })
        });
    }
    r
}

fn action_name(info: *const xr::ActionStateGetInfo) -> Option<String> {
    if info.is_null() {
        return None;
    }
    // SAFETY: larp-vr's own valid get-info.
    let a = unsafe { (*info).action.into_raw() };
    with_seen(|s| s.actions.get(&a).cloned())
}

unsafe extern "system" fn hook_get_float(
    session: xr::Session,
    info: *const xr::ActionStateGetInfo,
    state: *mut xr::ActionStateFloat,
) -> xr::Result {
    let real: pfn::GetActionStateFloat = std::mem::transmute(REAL_GET_FLOAT.load(Ordering::SeqCst));
    let r = real(session, info, state);
    if r.into_raw() >= 0 && !state.is_null() {
        let v = if (*state).is_active.into() {
            (*state).current_state
        } else {
            0.0
        };
        crate::guarded("the bridge's input hook", || {
            if let Some(n) = action_name(info) {
                let o = with_seen(|s| {
                    s.floats.insert(n.clone(), v);
                    s.out_f.get(&n).copied()
                });
                if let Some(o) = o.filter(|_| bool::from((*state).is_active)) {
                    (*state).current_state = o;
                }
            }
        });
    }
    r
}

unsafe extern "system" fn hook_get_bool(
    session: xr::Session,
    info: *const xr::ActionStateGetInfo,
    state: *mut xr::ActionStateBoolean,
) -> xr::Result {
    let real: pfn::GetActionStateBoolean =
        std::mem::transmute(REAL_GET_BOOL.load(Ordering::SeqCst));
    let r = real(session, info, state);
    if r.into_raw() >= 0 && !state.is_null() {
        let v = bool::from((*state).is_active) && bool::from((*state).current_state);
        crate::guarded("the bridge's input hook", || {
            if let Some(n) = action_name(info) {
                let o = with_seen(|s| {
                    s.bools.insert(n.clone(), v);
                    s.out_b.get(&n).copied()
                });
                if let Some(o) = o.filter(|_| bool::from((*state).is_active)) {
                    (*state).current_state = o.into();
                }
            }
        });
    }
    r
}

unsafe extern "system" fn hook_get_vec2(
    session: xr::Session,
    info: *const xr::ActionStateGetInfo,
    state: *mut xr::ActionStateVector2f,
) -> xr::Result {
    let real: pfn::GetActionStateVector2f =
        std::mem::transmute(REAL_GET_VEC2.load(Ordering::SeqCst));
    let r = real(session, info, state);
    if r.into_raw() >= 0 && !state.is_null() {
        let v = if (*state).is_active.into() {
            [(*state).current_state.x, (*state).current_state.y]
        } else {
            [0.0; 2]
        };
        crate::guarded("the bridge's input hook", || {
            if let Some(n) = action_name(info) {
                let o = with_seen(|s| {
                    s.sticks.insert(n.clone(), v);
                    s.out_v.get(&n).copied()
                });
                if let Some(o) = o.filter(|_| bool::from((*state).is_active)) {
                    (*state).current_state = xr::Vector2f { x: o[0], y: o[1] };
                }
            }
        });
    }
    r
}

// --- Every headset frame -----------------------------------------------------------------------------

unsafe extern "system" fn hook_locate_views(
    session: xr::Session,
    info: *const xr::ViewLocateInfo,
    state: *mut xr::ViewState,
    capacity: u32,
    count: *mut u32,
    views: *mut xr::View,
) -> xr::Result {
    let real: pfn::LocateViews = std::mem::transmute(REAL_LOCATE_VIEWS.load(Ordering::SeqCst));
    let r = real(session, info, state, capacity, count, views);
    if r.into_raw() >= 0
        && !info.is_null()
        && !state.is_null()
        && !count.is_null()
        && !views.is_null()
        && *count >= 2
        && capacity >= 2
    {
        let v = std::slice::from_raw_parts(views, 2);
        let flags = (*state).view_state_flags.into_raw();
        let (space, time) = ((*info).space, (*info).display_time);
        crate::guarded("the bridge's frame hook", || publish(v, flags, space, time));
    }
    r
}

unsafe fn publish(v: &[xr::View], view_flags: u64, space: xr::Space, time: xr::Time) {
    let (a, b) = (v[0].pose.position, v[1].pose.position);
    let pos = [(a.x + b.x) * 0.5, (a.y + b.y) * 0.5, (a.z + b.z) * 0.5];
    let o = v[0].pose.orientation;
    let orient = [o.x, o.y, o.z, o.w];
    let ipd = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt();
    let mut flags = 0;
    if view_flags & xr::ViewStateFlags::ORIENTATION_VALID.into_raw() != 0
        && crate::math::is_unit(orient)
    {
        flags |= shm::FLAG_ORIENTATION;
        if view_flags & xr::ViewStateFlags::POSITION_VALID.into_raw() != 0
            && pos.iter().all(|x| x.is_finite())
        {
            flags |= shm::FLAG_POSITION;
        }
    }
    let frame = FRAMES.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    let t = now_us();
    // No field of view is given: larp-vr sets the game's own.
    let seq = shm::publish_pose(&shm::PoseSample {
        flags,
        time_us: t,
        orient,
        pos,
        ipd: if ipd.is_finite() { ipd } else { 0.0 },
        fov: [0.0; 4],
        frame,
    });
    if flags != 0 && !LOGGED_HEAD.swap(true, Ordering::Relaxed) {
        log!(
            "puente larp-vr: head published for the mod (at {pos:.2?}, ipd {:.1} mm)",
            ipd * 1000.0
        );
    }

    // The controllers, located in the head's space at the head's time.
    let (spaces, floats, bools, sticks) = with_seen(|s| {
        (
            s.spaces,
            s.floats.clone(),
            s.bools.clone(),
            s.sticks.clone(),
        )
    });
    let locate_ptr = REAL_LOCATE_SPACE.load(Ordering::SeqCst);
    let mut hands = [shm::Hand::default(); 2];
    if locate_ptr != 0 {
        let locate: pfn::LocateSpace = std::mem::transmute(locate_ptr);
        for (i, &sp) in [spaces[0], spaces[1]].iter().enumerate() {
            if sp == 0 {
                continue;
            }
            let mut loc = xr::SpaceLocation {
                ty: xr::StructureType::SPACE_LOCATION,
                next: std::ptr::null_mut(),
                location_flags: xr::SpaceLocationFlags::EMPTY,
                pose: xr::Posef {
                    orientation: xr::Quaternionf {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 1.0,
                    },
                    position: xr::Vector3f {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                },
            };
            if locate(xr::Space::from_raw(sp), space, time, &mut loc).into_raw() < 0 {
                continue;
            }
            let lf = loc.location_flags;
            let q = [
                loc.pose.orientation.x,
                loc.pose.orientation.y,
                loc.pose.orientation.z,
                loc.pose.orientation.w,
            ];
            let p = [
                loc.pose.position.x,
                loc.pose.position.y,
                loc.pose.position.z,
            ];
            if !lf.contains(xr::SpaceLocationFlags::ORIENTATION_VALID) || !crate::math::is_unit(q) {
                continue;
            }
            let mut f = shm::HAND_ORIENTATION;
            let placed = lf.contains(xr::SpaceLocationFlags::POSITION_VALID)
                && p.iter().all(|x| x.is_finite());
            if placed {
                f |= shm::HAND_POSITION;
            }
            if lf.contains(xr::SpaceLocationFlags::ORIENTATION_TRACKED)
                && lf.contains(xr::SpaceLocationFlags::POSITION_TRACKED)
            {
                f |= shm::HAND_TRACKED;
            }
            hands[i] = shm::Hand {
                flags: f,
                orient: q,
                pos: if placed { p } else { [0.0; 3] },
                ..Default::default()
            };
        }
    }
    let fl = |n: &str| floats.get(n).copied().unwrap_or(0.0);
    let bo = |n: &str| bools.get(n).copied().unwrap_or(false);
    let bit = |on: bool, b: u32| if on { b } else { 0 };
    hands[0].trigger = fl("left_trigger");
    hands[0].grip = fl("left_grip");
    hands[1].trigger = fl("right_trigger");
    hands[1].grip = fl("right_grip");
    let (x, y, a_, b_) = (bo("btn_x"), bo("btn_y"), bo("btn_a"), bo("btn_b"));
    hands[0].buttons = bit(x, shm::BTN_FACE1 | shm::TOUCH_FACE1)
        | bit(y, shm::BTN_FACE2 | shm::TOUCH_FACE2)
        | bit(bo("left_stick_click"), shm::BTN_STICK | shm::TOUCH_STICK)
        | bit(bo("btn_menu"), shm::BTN_MENU)
        | bit(hands[0].trigger > 0.05, shm::TOUCH_TRIGGER);
    hands[1].buttons = bit(a_, shm::BTN_FACE1 | shm::TOUCH_FACE1)
        | bit(b_, shm::BTN_FACE2 | shm::TOUCH_FACE2)
        | bit(bo("btn_a_touch"), shm::TOUCH_FACE1)
        | bit(bo("btn_b_touch"), shm::TOUCH_FACE2)
        | bit(bo("right_stick_click"), shm::BTN_STICK | shm::TOUCH_STICK)
        | bit(bo("right_thumbrest"), shm::TOUCH_REST)
        | bit(hands[1].trigger > 0.05, shm::TOUCH_TRIGGER);
    let right_stick = sticks.get("right_stick").copied();
    let left_stick = sticks.get("left_stick").copied();
    shm::publish_hands(&hands, right_stick, left_stick, true, t, seq, frame);
    // (puente.3) Fists: a fast swing of a closed hand is a punch (fist.rs).
    let placed = |h: &shm::Hand| (h.flags & shm::HAND_POSITION != 0).then_some(h.pos);
    crate::fist::frame(
        (flags & shm::FLAG_POSITION != 0).then_some(pos),
        [placed(&hands[0]), placed(&hands[1])],
        [hands[0].trigger, hands[1].trigger],
    );
    // For walking where the left hand points (`move_dir = hand`).
    let head_yaw = if flags & shm::FLAG_ORIENTATION != 0 {
        crate::math::flat_yaw(orient)
    } else {
        None
    };
    let hand_yaw = (hands[0].flags & shm::HAND_ORIENTATION != 0)
        .then(|| crate::math::flat_yaw(hands[0].orient))
        .flatten();
    if let (Some(a), Some(b)) = (hand_yaw, head_yaw) {
        let d = crate::padmap::hand_turn(a, b);
        with_seen(|s| s.hand_turn = Some((d, Instant::now())));
    }
    if hands.iter().any(|h| h.flags != 0) && !LOGGED_HANDS.swap(true, Ordering::Relaxed) {
        log!(
            "puente larp-vr: controllers published for the mod (left at {:.2?}, right at {:.2?})",
            hands[0].pos,
            hands[1].pos
        );
    }
    // About every 30 s: one line saying the bridge is alive.
    if t.saturating_sub(LAST_REPORT_US.load(Ordering::Relaxed)) > 30_000_000 {
        LAST_REPORT_US.store(t, Ordering::Relaxed);
        log!(
            "puente larp-vr: {frame} headset frames; head flags {flags}; hands flags {}/{}; spaces {}/{}",
            hands[0].flags,
            hands[1].flags,
            u8::from(spaces[0] != 0),
            u8::from(spaces[1] != 0)
        );
    }
}

// --- Our controls on top of larp-vr's (0.5.18-puente.2) -----------------------------------------------

use crate::padmap::{self, Pad};

/// The mod's word counts while its hook calls went on this recently (as pad.rs).
const STALE: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(Default)]
struct PadState {
    game_calls: u32,
    game_at: Option<Instant>,
    menu_beat: u32,
    menu_at: Option<Instant>,
    /// For the log: what is on now.
    said: u32,
}

unsafe extern "system" fn hook_sync(
    session: xr::Session,
    info: *const xr::ActionsSyncInfo,
) -> xr::Result {
    let real: pfn::SyncActions = std::mem::transmute(REAL_SYNC.load(Ordering::SeqCst));
    let r = real(session, info);
    if r.into_raw() >= 0 {
        crate::guarded("the bridge's pad", || after_sync(session));
        crate::guarded("the bridge's punch buzz", || punch_buzz(session));
    }
    r
}

// --- The punches' buzz (puente.3, fist.rs) -----------------------------------------------------------

/// Which hand (0 left, 1 right) a haptic action of larp-vr's is, by its name.
fn haptic_hand(action: xr::Action) -> Option<usize> {
    with_seen(
        |s| match s.actions.get(&action.into_raw()).map(String::as_str) {
            Some("left_haptic") => Some(0),
            Some("right_haptic") => Some(1),
            _ => None,
        },
    )
}

/// Starts a new punch's buzz in its controller (larp-vr's haptic action for that hand).
unsafe fn punch_buzz(session: xr::Session) {
    let (new, dur) = crate::fist::take_new_buzz();
    let apply = REAL_APPLY_HAPTIC.load(Ordering::SeqCst);
    if !new.iter().any(|b| *b) || apply == 0 {
        return;
    }
    let apply: pfn::ApplyHapticFeedback = std::mem::transmute(apply);
    for (k, name) in ["left_haptic", "right_haptic"].iter().enumerate() {
        let Some(action) = new[k]
            .then(|| with_seen(|s| s.by_name.get(*name).copied()))
            .flatten()
        else {
            continue;
        };
        let info = xr::HapticActionInfo {
            ty: xr::StructureType::HAPTIC_ACTION_INFO,
            next: std::ptr::null(),
            action: xr::Action::from_raw(action),
            subaction_path: xr::Path::NULL,
        };
        let vib = xr::HapticVibration {
            ty: xr::StructureType::HAPTIC_VIBRATION,
            next: std::ptr::null(),
            duration: xr::Duration::from_nanos(dur.as_nanos() as i64),
            frequency: xr::FREQUENCY_UNSPECIFIED,
            amplitude: crate::fist::BUZZ,
        };
        let r = apply(session, &info, (&vib as *const xr::HapticVibration).cast());
        static LOGGED: AtomicBool = AtomicBool::new(false);
        if !LOGGED.swap(true, Ordering::Relaxed) {
            log!(
                "puente larp-vr: first punch buzz ({} hand, result {})",
                if k == 0 { "left" } else { "right" },
                r.into_raw()
            );
        }
    }
}

/// larp-vr's rumble: while a punch buzzes in that controller, at least the punch's strength.
unsafe extern "system" fn hook_apply_haptic(
    session: xr::Session,
    info: *const xr::HapticActionInfo,
    feedback: *const xr::HapticBaseHeader,
) -> xr::Result {
    let real: pfn::ApplyHapticFeedback =
        std::mem::transmute(REAL_APPLY_HAPTIC.load(Ordering::SeqCst));
    if !info.is_null()
        && !feedback.is_null()
        && (*feedback).ty == xr::StructureType::HAPTIC_VIBRATION
    {
        if let Some(k) = haptic_hand((*info).action) {
            if crate::fist::buzzing()[k] {
                let mut v = *(feedback as *const xr::HapticVibration);
                if v.amplitude < crate::fist::BUZZ {
                    v.amplitude = crate::fist::BUZZ;
                    return real(session, info, (&v as *const xr::HapticVibration).cast());
                }
            }
        }
    }
    real(session, info, feedback)
}

/// larp-vr stopping its rumble does not cut a punch's buzz short.
unsafe extern "system" fn hook_stop_haptic(
    session: xr::Session,
    info: *const xr::HapticActionInfo,
) -> xr::Result {
    let real: pfn::StopHapticFeedback =
        std::mem::transmute(REAL_STOP_HAPTIC.load(Ordering::SeqCst));
    if !info.is_null() && haptic_hand((*info).action).is_some_and(|k| crate::fist::buzzing()[k]) {
        return xr::Result::SUCCESS;
    }
    real(session, info)
}

/// Reads every control larp-vr uses (straight from the runtime), and works out what larp-vr is
/// told about them until the next sync.
unsafe fn after_sync(session: xr::Session) {
    let by_name = with_seen(|s| s.by_name.clone());
    let info = |name: &str| -> Option<xr::ActionStateGetInfo> {
        by_name.get(name).map(|&a| xr::ActionStateGetInfo {
            ty: xr::StructureType::ACTION_STATE_GET_INFO,
            next: std::ptr::null(),
            action: xr::Action::from_raw(a),
            subaction_path: xr::Path::NULL,
        })
    };
    let (gf, gb, gv) = (
        REAL_GET_FLOAT.load(Ordering::SeqCst),
        REAL_GET_BOOL.load(Ordering::SeqCst),
        REAL_GET_VEC2.load(Ordering::SeqCst),
    );
    if gf == 0 || gb == 0 || gv == 0 {
        return;
    }
    let (gf, gb, gv): (
        pfn::GetActionStateFloat,
        pfn::GetActionStateBoolean,
        pfn::GetActionStateVector2f,
    ) = (
        std::mem::transmute(gf),
        std::mem::transmute(gb),
        std::mem::transmute(gv),
    );
    let f = |n: &str| -> f32 {
        let Some(i) = info(n) else { return 0.0 };
        let mut st: xr::ActionStateFloat = std::mem::zeroed();
        st.ty = xr::StructureType::ACTION_STATE_FLOAT;
        if gf(session, &i, &mut st).into_raw() >= 0 && bool::from(st.is_active) {
            st.current_state
        } else {
            0.0
        }
    };
    let b = |n: &str| -> bool {
        let Some(i) = info(n) else { return false };
        let mut st: xr::ActionStateBoolean = std::mem::zeroed();
        st.ty = xr::StructureType::ACTION_STATE_BOOLEAN;
        gb(session, &i, &mut st).into_raw() >= 0
            && bool::from(st.is_active)
            && bool::from(st.current_state)
    };
    let v = |n: &str| -> [f32; 2] {
        let Some(i) = info(n) else { return [0.0; 2] };
        let mut st: xr::ActionStateVector2f = std::mem::zeroed();
        st.ty = xr::StructureType::ACTION_STATE_VECTOR2F;
        if gv(session, &i, &mut st).into_raw() >= 0 && bool::from(st.is_active) {
            [st.current_state.x, st.current_state.y]
        } else {
            [0.0; 2]
        }
    };
    let axis = |x: f32| (x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    let trig = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (ls, rs) = (v("left_stick"), v("right_stick"));
    let bit = |on: bool, m: u16| if on { m } else { 0 };
    let quest = Pad {
        buttons: bit(b("btn_a"), padmap::A)
            | bit(b("btn_b"), padmap::B)
            | bit(b("btn_x"), padmap::X)
            | bit(b("btn_y"), padmap::Y)
            | bit(b("btn_menu"), padmap::START)
            | bit(b("left_stick_click"), padmap::LEFT_THUMB)
            | bit(b("right_stick_click"), padmap::RIGHT_THUMB)
            | bit(f("left_grip") > 0.5, padmap::LEFT_SHOULDER)
            | bit(f("right_grip") > 0.5, padmap::RIGHT_SHOULDER),
        lt: trig(f("left_trigger")),
        rt: trig(f("right_trigger")),
        lx: axis(ls[0]),
        ly: axis(ls[1]),
        rx: axis(rs[0]),
        ry: axis(rs[1]),
        focus: b("btn_b"),
    };
    let out = game_pad(quest);
    // Back to larp-vr's actions. Only what differs from the controllers is answered.
    let unaxis = |x: i16| f32::from(x) / 32767.0;
    let untrig = |x: u8| f32::from(x) / 255.0;
    let mut of = HashMap::new();
    let mut ob = HashMap::new();
    let mut ov = HashMap::new();
    if out.lt != quest.lt {
        of.insert("left_trigger".to_string(), untrig(out.lt));
    }
    if out.rt != quest.rt {
        of.insert("right_trigger".to_string(), untrig(out.rt));
    }
    for (bitm, name) in [
        (padmap::LEFT_SHOULDER, "left_grip"),
        (padmap::RIGHT_SHOULDER, "right_grip"),
    ] {
        if out.buttons & bitm != quest.buttons & bitm {
            of.insert(
                name.to_string(),
                if out.buttons & bitm != 0 { 1.0 } else { 0.0 },
            );
        }
    }
    for (bitm, name) in [
        (padmap::A, "btn_a"),
        (padmap::B, "btn_b"),
        (padmap::X, "btn_x"),
        (padmap::Y, "btn_y"),
        (padmap::START, "btn_menu"),
        (padmap::LEFT_THUMB, "left_stick_click"),
        (padmap::RIGHT_THUMB, "right_stick_click"),
    ] {
        if out.buttons & bitm != quest.buttons & bitm {
            ob.insert(name.to_string(), out.buttons & bitm != 0);
        }
    }
    if (out.lx, out.ly) != (quest.lx, quest.ly) {
        ov.insert("left_stick".to_string(), [unaxis(out.lx), unaxis(out.ly)]);
    }
    if (out.rx, out.ry) != (quest.rx, quest.ry) {
        ov.insert("right_stick".to_string(), [unaxis(out.rx), unaxis(out.ry)]);
    }
    with_seen(|s| {
        s.out_f = of;
        s.out_b = ob;
        s.out_v = ov;
    });
}

/// pad.rs's `hook_get_state` for the controllers alone: the pad the game is to get.
fn game_pad(quest: Pad) -> Pad {
    let now = Instant::now();
    let cfg = crate::config::get();
    let g = shm::game_state();
    let (fresh, menu, hand_turn) = with_seen(|s| {
        let p = &mut s.pad;
        if let Some(g) = g {
            if g.calls != p.game_calls {
                p.game_calls = g.calls;
                p.game_at = Some(now);
            }
        }
        let beat = shm::game_menu_beat();
        if beat != p.menu_beat {
            p.menu_beat = beat;
            p.menu_at = Some(now);
        }
        let fresh = p.game_at.is_some_and(|t| now.duration_since(t) < STALE);
        let menu = p.menu_at.is_some_and(|t| now.duration_since(t) < STALE);
        let turn = s
            .hand_turn
            .filter(|(_, at)| now.duration_since(*at) < STALE)
            .map(|(d, _)| d);
        (fresh, menu, turn)
    });
    let flags = if fresh { g.map_or(0, |g| g.flags) } else { 0 };
    let strafe = flags & shm::GAME_STRAFE != 0;
    let turn_rx = (flags & shm::GAME_SNAP != 0).then(|| g.map_or(0, |g| g.turn_rx));
    let on_foot = flags & shm::GAME_ON_FOOT != 0;
    let step = (flags & shm::GAME_ROOM_STEP != 0).then(|| g.map_or([0; 2], |g| g.step));
    let seated = fresh
        && (flags & shm::GAME_IN_VEHICLE != 0 || (flags & shm::GAME_HEAD_DRIVEN != 0 && !on_foot));

    let mut q = quest;
    if let Some(d) =
        hand_turn.filter(|_| on_foot && !menu && cfg.move_dir == crate::config::MoveDir::Hand)
    {
        (q.lx, q.ly) = padmap::turn_stick(q.lx, q.ly, d);
    }
    let mut out = q;
    let mut keep = crate::holster::keep_from_game(quest.buttons);
    if !cfg.right_grip {
        keep |= padmap::RIGHT_SHOULDER;
    }
    if !cfg.left_grip {
        keep |= padmap::LEFT_SHOULDER;
    }
    out.buttons &= !keep;
    let focus = quest.focus && on_foot && !menu && cfg.b_bullet_time;
    if focus {
        out.buttons = (out.buttons & !padmap::B) | padmap::LEFT_THUMB | padmap::RIGHT_THUMB;
    }
    let driving = !on_foot && !menu && cfg.stick_drive && seated;
    if driving {
        out = padmap::drive(out, q, Pad::default());
    }
    if menu {
        out = Pad::default();
    }
    const REST: i32 = 32767 * 15 / 100;
    let at_rest = i32::from(out.lx).abs() < REST && i32::from(out.ly).abs() < REST;
    let stepping = step.filter(|_| !menu && at_rest);
    if let Some([sx, sy]) = stepping {
        out.lx = sx;
        out.ly = sy;
    }
    if strafe && !menu {
        out.lt = u8::MAX;
    }
    // (puente.3) Fists (the mod's `GAME_FISTS`): the trigger is the fist, RT only for a punch.
    if !driving && !menu {
        out.rt = crate::fist::game_rt(out.rt);
    }
    if let Some(rx) = turn_rx.filter(|_| !menu) {
        out.rx = rx;
    }
    // One log line when what is on changes.
    let said = u32::from(strafe)
        | u32::from(turn_rx.is_some()) << 1
        | u32::from(stepping.is_some()) << 2
        | u32::from(focus) << 3
        | u32::from(driving) << 4
        | u32::from(menu) << 5
        | u32::from(keep != 0) << 6;
    let changed = with_seen(|s| std::mem::replace(&mut s.pad.said, said) != said);
    if changed {
        log!(
            "puente larp-vr pad: strafe {} snap {} room step {} bullet time {} driving {} menu {} grip kept {}",
            strafe, turn_rx.is_some(), stepping.is_some(), focus, driving, menu, keep != 0
        );
    }
    out
}
