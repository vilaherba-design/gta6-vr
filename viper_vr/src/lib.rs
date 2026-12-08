//! VIper VR: first-person camera driven by a VR headset (Meta Quest 3 through OpenXR).
//!
//! The headset pose comes from a shared memory block (`Local\ViperVrPose`, see
//! `PROTOCOLO_POSE.md`) written by the VR host (`viper_vr_host.dll`, loaded by Darner). The mod
//! turns the script camera with the head: mouse = body (yaw), head = look. Without a headset, a
//! simulated head (numpad) lets you test the whole path on a monitor.
//!
//! **What the host is told.** Each time the camera is turned, the mod writes what it turned it
//! with to a second block (`Local\ViperVrGame`, made by the host): whether it was the headset's
//! pose, that pose's sequence number, and the field of view set. The host shows each game picture
//! in the headset with the head pose it was drawn with, and falls back to a flat screen while the
//! mod is not turning the camera with the head (VR off here, cutscenes, menus).
//!
//! **When the camera turns.** VIper runs timers only on the hook calls that land on its *home*
//! thread. The game runs the hook as a job on about eight worker threads (about 30 calls a second
//! in all), so a `g.every(1)` timer runs on a minority of frames, unevenly, and stops for at least
//! 0.5 s each time the home thread moves (`HOME_STALE_MS`). A camera turned from there follows the
//! mouse in jerks. So the rotation is written on *every* call of the hook entry, whatever thread
//! runs it (`every_call`, on by default): `viper::register!` evaluates its argument on every call,
//! before VIper's dispatcher, and [`on_hook_call`] runs there. That code has no `Game`: it uses
//! only [`FRAME`] (a lock it shares with the home thread, which it never waits for) and calls the
//! camera commands directly. The timer keeps the rest (cutscenes, death, re-creating and
//! re-attaching the camera, taking the screen back when another script switched script cameras
//! off) and writes a rate report to the log every 30 s while VR is on, and once more when it is
//! turned off (each log line is a synchronous write on a game thread, so not more often).
//!
//! **The body.** The camera sits where the eyes are, inside the head, so the head, the hair and
//! the mouth would fill the view. While VR is on, the player's ped is drawn invisible (alpha 0,
//! `hide_body`, on by default): the only verified way to hide the head, since VIper has no command
//! for the game's own first-person view or for hiding one part of a ped. It hides the whole body,
//! until a later version draws a body of its own. Turning VR off, a cutscene, death, another
//! script's camera on screen (a shop, a mission shot) and unloading the mod show it again. A copy
//! of the mod that finds the player invisible when it starts (one stopped without its unload)
//! shows it again too.
//!
//! **Numpad0 while another script camera has the screen** is refused, with a hint on screen; a
//! second press within 8 s (time to read the hint) switches script cameras off and turns VR on
//! anyway (a way out of a camera left frozen on screen).
//!
//! | Action      | Default        | What it does                                          |
//! |-------------|----------------|-------------------------------------------------------|
//! | `toggle`    | Numpad0        | VR camera on / off                                    |
//! | `recenter`  | Numpad5        | Recenter: the current head direction becomes "ahead"  |
//! | `simulate`  | Ctrl+Numpad5   | Simulated head on / off (Numpad 4/6, 8/2, 7/9 move it) |
//! | `lead_less` / `lead_more` | Ctrl+Num- / Ctrl+Num+ | Camera lead on foot one frame less / more (fixed) |
//! | `test_run` / `test_sprint` / `test_stop` | Ctrl+Num1 / Ctrl+Num3 / Ctrl+Num2 | Tests: run or sprint 25 m towards the view, stop |
//! | `model_mode` | Shift+Num-    | The game's models on the player's frame: with the mod's arm, not run, as the game (in turn) |
//! | `hand_aim`  | Shift+Num+     | The player's shots from the gun in the hand / from the camera |
//!
//! Settings (`[mod]`): `fov` (deg, without headset), `fov_from_headset` (true), `mouse_pitch`
//! (false), `invert_roll` (false), `foot_height`, `foot_forward`, `veh_height`, `veh_forward`,
//! `near_clip`, `veh_near_clip`, `eye_forward`, `eye_up`, `veh_eye_forward`, `veh_eye_up`,
//! `arms_in_vehicle` (false), `arms_on_fall` (false), `every_call` (true; false = turn the camera
//! from the timer only, as before, for comparison), `diag` (true: the rate report in the log),
//! `hide_body` (true: the player's ped is invisible while VR is on), `hide_on_fall` (true: hide
//! the player's ped while fallen / ragdolling even if `hide_body` is off), `fists` (false: punches
//! with the controllers hit other peds, see `fists.rs`), `fist_speed` (m/s, 3), `fist_damage`
//! (15, double on the head), `fist_push` (60, 0 = no push). Booleans take true/false,
//! 1/0, si/no, yes/no, on/off or verdadero/falso, any case; numbers take a decimal point or a
//! decimal comma. The settings in effect are logged when the mod starts.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod fists;
mod force;
mod head;
mod pose;
mod probe;
mod relay;
mod sidestep;
mod strafe;
mod watch;

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::{RefCell, UnsafeCell};
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::events::GameEvent;
use viper::{
    Camera, Chord, Error, Flow, Game, Key, Mod, Result, Rotation, ScriptHandle, TaskId, Vec3,
};
use viper_rt::command::{self as raw, Args};
use viper_rt::layout::game as cmd;
use viper_rt::math::{basis, heading_of, rotation_of, wrap_angle};

// The argument is evaluated by the hook entry on every call, on whatever thread the game runs the
// cheat-input job, before VIper's dispatcher (which runs actions and timers on its home thread
// only): that is where the per-call camera update runs.
#[cfg(not(test))]
viper::register!({
    on_hook_call();
    register
});

// --- Defaults --------------------------------------------------------------------------------------

const DEFAULT_FOV: f32 = 90.0;
const MIN_FOV: f32 = 60.0;
const MAX_FOV: f32 = 120.0;
const DEFAULT_FOOT_HEIGHT: f32 = 0.66;
const DEFAULT_FOOT_FORWARD: f32 = 0.15;
const DEFAULT_VEH_HEIGHT: f32 = 0.58;
const DEFAULT_VEH_FORWARD: f32 = 0.20;
const DEFAULT_NEAR_CLIP: f32 = 0.12;
/// Closer near clip inside a vehicle cabin so the roof liner and A-pillar are not sliced open.
const DEFAULT_VEH_NEAR_CLIP: f32 = 0.05;
/// The eyes from the head bone, in the ped's axes (metres): a little forward and up.
const DEFAULT_EYE_FORWARD: f32 = 0.10;
const DEFAULT_EYE_UP: f32 = 0.07;
/// In a vehicle, keep the eyes lower than on foot so the camera stays below the car roof.
const DEFAULT_VEH_EYE_FORWARD: f32 = 0.10;
const DEFAULT_VEH_EYE_UP: f32 = 0.02;
/// How quickly the camera follows the head (seconds to cover about two thirds of a move): enough
/// to take the jolts of the steps out without letting the head get in front of it.
const DEFAULT_HEAD_SMOOTH: f32 = 0.05;
/// While the head's layout is being looked for, a line with what was read every this long (us).
const HEAD_NOTE_US: u64 = 10_000_000;
/// Standing still, the body turns to where the player looks once that is this far from where it
/// faces (degrees), at this speed (degrees per second), until it faces the view again.
const DEFAULT_TURN_ANGLE: f32 = 45.0;
const DEFAULT_TURN_SPEED: f32 = 200.0;
/// Below this speed (m/s) the ped counts as standing still.
const STILL_SPEED: f32 = 0.3;
/// After a step to a side or back with empty hands, how long the ped may take to come to a stop
/// (microseconds) with its body still held (see [`stand_direction`]).
const STAND_GRACE_US: u64 = 1_500_000;
/// The player holds the aim from here (the game's aim input, 0 to 1).
const AIM_HELD: f32 = 0.3;
/// The stick rests below this (0 to 1).
const STICK_REST: f32 = 0.15;
/// The body has come round to the head within this (radians).
const STAND_ARRIVED: f32 = 0.09;
/// For the probe's line: what the last hook call held the body to (0 nothing, 1 a step to a side
/// or back, 2 standing).
static HOLD: AtomicU32 = AtomicU32::new(0);
/// On foot the camera is placed where the eyes go every call, ahead of where the ped is by its
/// velocity for this many frames (the ped may still move this frame after the call).
const DEFAULT_LEAD_FRAMES: f32 = 1.0;
/// In a vehicle the camera is attached anew only when the eyes are this far (m) from where it is,
/// and at most once in this long (us).
const VEHICLE_REATTACH_M: f32 = 0.05;
const VEHICLE_REATTACH_US: u64 = 1_000_000;
/// The same on foot with `head_move = raro` (the head bobs while running: a wider margin).
const FOOT_REATTACH_M: f32 = 0.10;
const FOOT_REATTACH_US: u64 = 1_000_000;
/// Large posture shift (entering a car, crouching, being knocked back): reattach sooner than the
/// 1 s `raro` cooldown so the camera does not sit inside the head or car roof.
const REATTACH_URGENT_M: f32 = 0.18;
const REATTACH_URGENT_US: u64 = 150_000;
/// Consecutive non-upright skeleton samples before arm IK pauses (ragdoll, knocked down).
const ARMS_FALL_STREAK: u32 = 3;
/// See [`Config::run_forward`].
const DEFAULT_RUN_FORWARD: f32 = 0.15;
/// A controller further than this from the headset (m) is not in a hand.
const MAX_HAND_FROM_HEAD: f32 = 1.3;
/// From the controller's grip (in the palm) to the wrist: back along the fingers, and towards the
/// back of the hand (m).
const DEFAULT_HAND_BACK: f32 = 0.08;
const DEFAULT_HAND_DEPTH: f32 = 0.02;

/// How the camera follows the head on foot (`head_move`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HeadMove {
    /// `raro` (the default): attached to the ped, attached anew only when the head has moved well
    /// away and at most once a second, like in a vehicle. The game moves an attached camera with
    /// the body when it draws it, so it never lags behind the head.
    Rare,
    /// `attach` (0.5): attached anew at every new offset; each new attachment makes the game drop
    /// what it kept of the frames before, and the picture smears while moving.
    Attach,
    /// `coord` (0.6): placed in the world every call, `lead_frames` ahead. The game draws it about
    /// half a metre behind where it was put while running, so the head shows.
    Coord,
}
/// The most frames of lead, set or learnt.
const MAX_LEAD_FRAMES: f32 = 6.0;
/// With `auto_lead`, where the drawn camera should be along the motion from the eyes now (m), and
/// how much of the gap one sample corrects.
const LEAD_TARGET_M: f32 = 0.05;
const LEAD_GAIN: f32 = 0.03;
/// Above this speed (m/s) the report measures where the drawn camera was.
const MOVING_SPEED: f32 = 1.5;
/// A turn ends this close to the view (radians).
const TURN_DONE: f32 = 0.05;
const MIN_FAR_CLIP: f32 = 1000.0;
/// Pose older than this (no new sequence number) counts as "no headset".
const STALE_MS: u64 = 500;
/// How often to try to open the shared block while it isn't there.
const RETRY_OPEN_MS: u64 = 1000;
/// Simulated head speed, radians per second.
const SIM_SPEED: f32 = 1.2;
/// Longest step of the simulated head, in seconds (a pause or a load in between).
const MAX_DT: f32 = 0.25;
/// Rotation order the camera commands use for (pitch, roll, heading), as in `viper::camera`.
const ROT_ORDER: u32 = 2;
/// How often the rate report goes to the log while VR is on (microseconds). Each line costs a
/// synchronous write and flush (a few ms) on the game worker that runs VIper's timer.
const DIAG_US: u64 = 30_000_000;
/// The report written when VR is turned off covers at least this long (microseconds).
const DIAG_FINAL_MIN_US: u64 = 1_000_000;
/// How long the home thread waits for a hook call that holds [`FRAME`] (microseconds). A hook call
/// holds it for a few command calls; a wait this long means that call is stuck behind something
/// the waiting thread itself holds further up its stack, and waiting on would never end.
const LOCK_WAIT_US: u64 = 50_000;
/// A second Numpad0 within this long (milliseconds) of one refused because another script camera
/// had the screen turns VR on anyway. Long enough to read the refusal's hint (about 100 characters)
/// and then press, as it says; a press after that is refused again, as a first one.
const FORCE_WINDOW_MS: u64 = 8_000;
/// After ours is put on screen, how long (game time, ms) `IS_CAM_RENDERING` may still report it
/// not rendering (its report lags a frame or two) before that means another camera has the screen.
const SCREEN_GRACE_MS: u32 = 250;
/// A gameplay-camera angle change smaller than this (radians) counts as "unchanged".
const ROT_EPS: f32 = 1e-5;
/// Distinct hook threads counted per report.
const MAX_THREADS: usize = 16;
/// With `every_call` on, the timer still turns the camera when no hook call did for this long
/// (microseconds): a safety net, counted as `timer_writes` in the report.
const FALLBACK_US: u64 = 250_000;

// --- Shared pose block (PROTOCOLO_POSE.md) ---------------------------------------------------------

const POSE_NAME: &str = "Local\\ViperVrPose";
const POSE_MAGIC: u32 = 0x3150_5256; // "VRP1"
const POSE_SIZE: usize = 128;
const FLAG_ORIENTATION: u32 = 1;
const FLAG_POSITION: u32 = 1 << 1;
const FLAG_FOV: u32 = 1 << 3;
const FILE_MAP_READ: u32 = 0x0004;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    flags: u32,
    /// OpenXR orientation (x, y, z, w): right-handed, +Y up, -Z ahead.
    orient: [f32; 4],
    /// Where the head is (metres, OpenXR LOCAL space); meaningful with `FLAG_POSITION`.
    pos: [f32; 3],
    /// Left eye fov (angleLeft, angleRight, angleUp, angleDown), radians.
    fov_left: [f32; 4],
}

type OpenFileMappingW = unsafe extern "system" fn(u32, i32, *const u16) -> *mut c_void;
type MapViewOfFile = unsafe extern "system" fn(*mut c_void, u32, u32, u32, usize) -> *mut c_void;

struct PoseLink {
    base: usize,
    next_try_ms: u64,
    last_seq: u32,
    last_change_ms: u64,
    /// Set when the block was just opened (the caller logs it, outside the lock).
    just_opened: bool,
}

impl PoseLink {
    const fn new() -> Self {
        Self {
            base: 0,
            next_try_ms: 0,
            last_seq: 0,
            last_change_ms: 0,
            just_opened: false,
        }
    }

    fn resolve(name: &str) -> Option<*const c_void> {
        unsafe {
            viper::host::resolve_proc("kernelbase.dll", name)
                .or_else(|| viper::host::resolve_proc("kernel32.dll", name))
        }
    }

    fn try_open(&mut self, now: u64) {
        if self.base != 0 || now < self.next_try_ms {
            return;
        }
        self.next_try_ms = now + RETRY_OPEN_MS;
        let (Some(open), Some(map)) = (
            Self::resolve("OpenFileMappingW"),
            Self::resolve("MapViewOfFile"),
        ) else {
            return;
        };
        let open: OpenFileMappingW = unsafe { core::mem::transmute(open) };
        let map: MapViewOfFile = unsafe { core::mem::transmute(map) };
        let mut name: alloc::vec::Vec<u16> = POSE_NAME.encode_utf16().collect();
        name.push(0);
        let h = unsafe { open(FILE_MAP_READ, 0, name.as_ptr()) };
        if h.is_null() {
            return;
        }
        let v = unsafe { map(h, FILE_MAP_READ, 0, 0, POSE_SIZE) };
        if v.is_null() {
            return;
        }
        self.base = v as usize;
        self.just_opened = true;
    }

    fn rd32(&self, off: usize) -> u32 {
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }

    fn rdf(&self, off: usize) -> f32 {
        f32::from_bits(self.rd32(off))
    }

    /// The latest pose, if the host is publishing one. After `Some`, `last_seq` is its sequence
    /// number.
    fn read(&mut self, now: u64) -> Option<Pose> {
        self.try_open(now);
        if self.base == 0 || self.rd32(0) != POSE_MAGIC {
            return None;
        }
        for _ in 0..4 {
            let s1 = self.rd32(8);
            if s1 & 1 == 1 {
                continue;
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            let p = Pose {
                flags: self.rd32(12),
                orient: [self.rdf(24), self.rdf(28), self.rdf(32), self.rdf(36)],
                pos: [self.rdf(40), self.rdf(44), self.rdf(48)],
                fov_left: [self.rdf(56), self.rdf(60), self.rdf(64), self.rdf(68)],
            };
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            if self.rd32(8) != s1 {
                continue;
            }
            if s1 != self.last_seq {
                self.last_seq = s1;
                self.last_change_ms = now;
            }
            if now.saturating_sub(self.last_change_ms) > STALE_MS || p.flags & FLAG_ORIENTATION == 0
            {
                return None;
            }
            return Some(p);
        }
        None
    }
}

// --- Shared hands block (PROTOCOLO_POSE.md) --------------------------------------------------------

const HANDS_NAME: &str = "Local\\ViperVrHands";
const HANDS_MAGIC: u32 = 0x3148_5256; // "VRH1"
const HANDS_SIZE: usize = 128;
/// Flags of one hand (the right hand's are shifted left by 8): orientation and position valid.
const HAND_PLACED: u32 = 0b11;

/// Where the two controllers are (left, right), from the host (0.3 or later): `None` for a hand
/// the headset cannot place. Same space as the head's pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hands {
    pos: [Option<[f32; 3]>; 2],
    /// How each controller is turned (its grip pose, a quaternion x y z w), for a hand placed.
    rot: [Option<[f32; 4]>; 2],
}

struct HandsLink {
    base: usize,
    next_try_ms: u64,
    last_seq: u32,
    last_change_ms: u64,
    just_opened: bool,
}

impl HandsLink {
    const fn new() -> Self {
        Self {
            base: 0,
            next_try_ms: 0,
            last_seq: 0,
            last_change_ms: 0,
            just_opened: false,
        }
    }

    fn try_open(&mut self, now: u64) {
        if self.base != 0 || now < self.next_try_ms {
            return;
        }
        self.next_try_ms = now + RETRY_OPEN_MS;
        let (Some(open), Some(map)) = (
            PoseLink::resolve("OpenFileMappingW"),
            PoseLink::resolve("MapViewOfFile"),
        ) else {
            return;
        };
        let open: OpenFileMappingW = unsafe { core::mem::transmute(open) };
        let map: MapViewOfFile = unsafe { core::mem::transmute(map) };
        let mut name: alloc::vec::Vec<u16> = HANDS_NAME.encode_utf16().collect();
        name.push(0);
        let h = unsafe { open(FILE_MAP_READ, 0, name.as_ptr()) };
        if h.is_null() {
            return;
        }
        let v = unsafe { map(h, FILE_MAP_READ, 0, 0, HANDS_SIZE) };
        if v.is_null() {
            return;
        }
        self.base = v as usize;
        self.just_opened = true;
    }

    fn rd32(&self, off: usize) -> u32 {
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }

    /// The hands now, if the host is publishing them.
    fn read(&mut self, now: u64) -> Option<Hands> {
        self.try_open(now);
        if self.base == 0 || self.rd32(0) != HANDS_MAGIC {
            return None;
        }
        for _ in 0..4 {
            let s1 = self.rd32(8);
            if s1 & 1 == 1 {
                continue;
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            let flags = self.rd32(12);
            let at = |i: usize| {
                let b = 32 + 40 * i + 16;
                [0, 4, 8].map(|o| f32::from_bits(self.rd32(b + o)))
            };
            let raw = [at(0), at(1)];
            let turned =
                |i: usize| [0, 4, 8, 12].map(|o| f32::from_bits(self.rd32(32 + 40 * i + o)));
            let quats = [turned(0), turned(1)];
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            if self.rd32(8) != s1 {
                continue;
            }
            if s1 != self.last_seq {
                self.last_seq = s1;
                self.last_change_ms = now;
            }
            if now.saturating_sub(self.last_change_ms) > STALE_MS {
                return None;
            }
            let placed = |i: usize| {
                ((flags >> (8 * i)) & HAND_PLACED == HAND_PLACED
                    && raw[i].iter().all(|v| v.is_finite()))
                .then_some(raw[i])
            };
            let unit = |q: [f32; 4]| (q.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 0.01;
            let rot = |i: usize| placed(i).and(Some(quats[i]).filter(|q| unit(*q)));
            return Some(Hands {
                pos: [placed(0), placed(1)],
                rot: [rot(0), rot(1)],
            });
        }
        None
    }
}

// --- Shared game block (PROTOCOLO_POSE.md) ---------------------------------------------------------

const GAME_NAME: &str = "Local\\ViperVrGame";
const GAME_MAGIC: u32 = 0x3147_5256; // "VRG1"
const GAME_SIZE: usize = 64;
/// The camera is on screen and was turned with a headset pose on this call.
const GAME_HEAD_DRIVEN: u32 = 1;
/// On foot and the stick points to a side or back: the host holds the aim (the pad's left
/// trigger), so the body keeps facing the view (see strafe.rs).
const GAME_STRAFE: u32 = 1 << 1;
const FILE_MAP_WRITE: u32 = 0x0002;

/// What this mod did with the pose, for the host (which makes the block): written on every call
/// that turns the camera. One writer at a time: only reached through [`FRAME`].
struct GameLink {
    base: usize,
    next_try_ms: u64,
    calls: u32,
    /// Set when the block was just opened (the caller logs it, outside the lock).
    just_opened: bool,
}

impl GameLink {
    const fn new() -> Self {
        Self {
            base: 0,
            next_try_ms: 0,
            calls: 0,
            just_opened: false,
        }
    }

    fn try_open(&mut self, now: u64) {
        if self.base != 0 || now < self.next_try_ms {
            return;
        }
        self.next_try_ms = now + RETRY_OPEN_MS;
        let (Some(open), Some(map)) = (
            PoseLink::resolve("OpenFileMappingW"),
            PoseLink::resolve("MapViewOfFile"),
        ) else {
            return;
        };
        let open: OpenFileMappingW = unsafe { core::mem::transmute(open) };
        let map: MapViewOfFile = unsafe { core::mem::transmute(map) };
        let mut name: alloc::vec::Vec<u16> = GAME_NAME.encode_utf16().collect();
        name.push(0);
        let access = FILE_MAP_READ | FILE_MAP_WRITE;
        let h = unsafe { open(access, 0, name.as_ptr()) };
        if h.is_null() {
            return;
        }
        let v = unsafe { map(h, access, 0, 0, GAME_SIZE) };
        if v.is_null() {
            return;
        }
        self.base = v as usize;
        self.just_opened = true;
    }

    fn rd32(&self, off: usize) -> u32 {
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }

    fn wr32(&self, off: usize, v: u32) {
        unsafe { core::ptr::write_volatile((self.base + off) as *mut u32, v) }
    }

    fn put(&self, flags: u32, seq: u32, fov: f32) {
        if self.base == 0 || self.rd32(0) != GAME_MAGIC {
            return;
        }
        // Sequence lock: odd while the fields change.
        let s = self.rd32(8).wrapping_add(1) | 1;
        self.wr32(8, s);
        core::sync::atomic::fence(Ordering::SeqCst);
        self.wr32(12, flags);
        self.wr32(16, seq);
        self.wr32(20, self.calls);
        self.wr32(24, fov.to_bits());
        core::sync::atomic::fence(Ordering::SeqCst);
        self.wr32(8, s.wrapping_add(1));
    }

    /// One call turned the camera: with the headset pose `seq` (`driven`) or without it.
    fn turned(&mut self, now: u64, driven: bool, seq: u32, fov: f32, strafe: bool) {
        self.try_open(now);
        self.calls = self.calls.wrapping_add(1);
        let strafe = if strafe { GAME_STRAFE } else { 0 };
        if driven {
            self.put(GAME_HEAD_DRIVEN | strafe, seq, fov);
        } else {
            self.put(strafe, 0, fov);
        }
    }

    /// The camera is no longer turned from here (VR off, camera gone, mod unloading).
    fn stopped(&mut self) {
        self.put(0, 0, 0.0);
    }
}

// --- Math ------------------------------------------------------------------------------------------

type Quat = [f32; 4]; // x, y, z, w

fn quat_mul(a: Quat, b: Quat) -> Quat {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn axis_quat(axis: usize, angle: f32) -> Quat {
    let (s, c) = (libm::sinf(angle * 0.5), libm::cosf(angle * 0.5));
    let mut q = [0.0, 0.0, 0.0, c];
    q[axis] = s;
    q
}

/// OpenXR (x right, y up, -z ahead) to game (x right, y ahead, z up).
fn xr_to_game(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], -v[2], v[1])
}

/// The head's right, forward and up vectors in the game's axes.
fn head_basis(q: Quat) -> Option<[Vec3; 3]> {
    let [x, y, z, w] = q;
    let n = libm::sqrtf(x * x + y * y + z * z + w * w);
    if !n.is_finite() || n < 1e-3 {
        return None;
    }
    let (x, y, z, w) = (x / n, y / n, z / n, w / n);
    let right = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + w * z),
        2.0 * (x * z - w * y),
    ];
    let up = [
        2.0 * (x * y - w * z),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + w * x),
    ];
    let back = [
        2.0 * (x * z + w * y),
        2.0 * (y * z - w * x),
        1.0 - 2.0 * (x * x + y * y),
    ];
    Some([
        xr_to_game(right),
        xr_to_game([-back[0], -back[1], -back[2]]),
        xr_to_game(up),
    ])
}

/// `v` (in a frame turned by `heading`) in world axes.
fn turn(heading: f32, v: Vec3) -> Vec3 {
    let [r, f, u] = basis(heading);
    r * v.x + f * v.y + u * v.z
}

/// Camera rotation: body heading (mouse) + optional mouse pitch + head (recentered).
fn compose(
    body_yaw: f32,
    body_pitch: f32,
    head: [Vec3; 3],
    center_yaw: f32,
    invert_roll: bool,
) -> Rotation {
    let [r, f, u] = head.map(|v| turn(-center_yaw, v));
    let pitched = |v: Vec3| {
        // Rotate about the body's right axis (x) by body_pitch.
        let (s, c) = (libm::sinf(body_pitch), libm::cosf(body_pitch));
        Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
    };
    let [r, f, u] = [r, f, u].map(|v| turn(body_yaw, pitched(v)));
    let mut rot = rotation_of([r, f, u]);
    if invert_roll {
        rot.roll = -rot.roll;
    }
    rot
}

/// A vector from the head (OpenXR axes, headset's space) in world axes, turned as [`compose`]
/// turns the head: recentred, pitched with the body, then turned to the body's heading.
fn headset_to_world(v: [f32; 3], body_yaw: f32, body_pitch: f32, center_yaw: f32) -> Vec3 {
    let v = turn(-center_yaw, xr_to_game(v));
    let (s, c) = (libm::sinf(body_pitch), libm::cosf(body_pitch));
    turn(
        body_yaw,
        Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c),
    )
}

/// Where the fingers of a hand that holds a controller point, and its thumb's side, in the
/// headset's space (OpenXR axes), from the controller's grip pose `q`. In the grip's own axes
/// the open hand's fingers point along -Y and the thumb is towards -Z (X goes through the
/// palm). `tune` (degrees) corrects that for a controller: the hand rolled around its fingers,
/// swung towards the thumb, and bent towards the back of the hand.
fn grip_directions(q: [f32; 4], right: bool, tune: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    let about = |axis: Vec3, deg: f32| -> [f32; 4] {
        let (s, c) = (
            libm::sinf(deg.to_radians() * 0.5),
            libm::cosf(deg.to_radians() * 0.5),
        );
        [axis.x * s, axis.y * s, axis.z * s, c]
    };
    let cross = |a: Vec3, b: Vec3| {
        Vec3::new(
            a.y * b.z - a.z * b.y,
            a.z * b.x - a.x * b.z,
            a.x * b.y - a.y * b.x,
        )
    };
    let (mut along, mut thumb) = (Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
    // The back of the hand: fingers x thumb on a right hand, the other way on a left one.
    let back = |along: Vec3, thumb: Vec3| cross(along, thumb) * if right { 1.0 } else { -1.0 };
    // Rolled around the fingers (the thumb towards the back of the hand).
    thumb = head::rotate(about(along, if right { tune[0] } else { -tune[0] }), thumb);
    // Swung towards the thumb, around the line through the palm.
    let through = back(along, thumb);
    let swing = about(through, if right { tune[1] } else { -tune[1] });
    (along, thumb) = (head::rotate(swing, along), head::rotate(swing, thumb));
    // Bent towards the back of the hand, around the thumb's line.
    along = head::rotate(about(thumb, if right { -tune[2] } else { tune[2] }), along);
    let (a, t) = (head::rotate(q, along), head::rotate(q, thumb));
    (a.is_finite() && t.is_finite()).then_some(([a.x, a.y, a.z], [t.x, t.y, t.z]))
}

/// The wrist's place from the head, from the grip's (in the palm): `back` m back along the
/// fingers and `depth` m towards the back of the hand, when the hand's directions (`turn`: its
/// fingers and its thumb's side) are known.
fn wrist_from_grip(
    grip: Vec3,
    turn: Option<(Vec3, Vec3)>,
    right: bool,
    back: f32,
    depth: f32,
) -> Vec3 {
    let Some((along, thumb)) = turn else {
        return grip;
    };
    let cross = Vec3::new(
        along.y * thumb.z - along.z * thumb.y,
        along.z * thumb.x - along.x * thumb.z,
        along.x * thumb.y - along.y * thumb.x,
    );
    grip - along * back + cross * if right { depth } else { -depth }
}

/// Where a hand goes, in the ped's axes from its origin: the camera's offset on the ped (`eyes`)
/// plus the controller's place from the head (`from_head`, world axes), seen from the ped
/// (`ped_axes`: its right, forward and up in the world). `None` when it is no hand's place.
fn hand_goal(eyes: Vec3, from_head: Vec3, ped_axes: [Vec3; 3]) -> Option<Vec3> {
    let [r, f, u] = ped_axes;
    let g = eyes + Vec3::new(from_head.dot(r), from_head.dot(f), from_head.dot(u));
    (g.is_finite() && from_head.length() < MAX_HAND_FROM_HEAD).then_some(g)
}

/// One correction of the lead (frames) from one sample: the drawn camera was `ahead` metres
/// ahead of the eyes along the motion, while the ped moves `step` metres a frame.
fn next_lead(lead: f32, ahead: f32, step: f32) -> f32 {
    if step.is_nan() || step <= 0.01 || !ahead.is_finite() {
        return lead;
    }
    (lead + LEAD_GAIN * (LEAD_TARGET_M - ahead) / step).clamp(0.0, MAX_LEAD_FRAMES)
}

/// The last head, pelvis and root bone read, for the log.
fn head_line(f: &head::Follower) -> String {
    let hp = f.last.map_or(String::from("-"), |(h, p)| {
        alloc::format!(
            "head ({:.2}, {:.2}, {:.2}) pelvis ({:.2}, {:.2}, {:.2})",
            h.x,
            h.y,
            h.z,
            p.x,
            p.y,
            p.z
        )
    });
    let root = f.last_root.map_or(String::from("not a transform"), |r| {
        alloc::format!(
            "q ({:.2}, {:.2}, {:.2}, {:.2}) t ({:.2}, {:.2}, {:.2})",
            r.q[0],
            r.q[1],
            r.q[2],
            r.q[3],
            r.t.x,
            r.t.y,
            r.t.z
        )
    });
    alloc::format!(
        "{hp} root {root}{}",
        if f.with_root {
            " (added)"
        } else {
            " (left out)"
        }
    )
}

/// Where the eyes are from the head, in the ped's axes (x right, y forward): towards the view
/// (`view` heading) from the body's own (`body` heading).
fn eye_direction(view: f32, body: f32) -> Vec3 {
    let rel = wrap_angle(view - body);
    if rel.is_finite() {
        basis(rel)[1]
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    }
}

/// Standing with empty hands (the stick at rest), where the body is held facing, and whether it
/// is coming round to the head. The game itself would turn a standing ped to where it last
/// walked: after a step to a side that is a quarter turn away from the head, and the body swung
/// there and back (0.8.6). `stand`: where it is held now (`None`: it just stopped, so where it
/// faces, `heading`); `face`: where the head looks; `turn`: the angle past which the body comes
/// round to the head (`turn_body`), `None`: never. All radians. It also comes round when the
/// body itself is that far from the head, held or not: after the game's aim the game turned the
/// body away for a moment whatever it was held to (0.8.8).
fn stand_direction(
    stand: Option<f32>,
    follow: bool,
    heading: f32,
    face: f32,
    turn: Option<f32>,
) -> (f32, bool) {
    let at = stand.filter(|a| a.is_finite()).unwrap_or(heading);
    if !face.is_finite() || !at.is_finite() {
        return (at, false);
    }
    let follow = follow
        || turn.is_some_and(|t| {
            wrap_angle(face - at).abs() > t || wrap_angle(face - heading).abs() > t
        });
    if !follow {
        return (at, false);
    }
    // Coming round: held to the head itself, until the body is there.
    (face, wrap_angle(face - heading).abs() > STAND_ARRIVED)
}

/// One step of turning the body to the view while standing still: whether it is (still) turning,
/// and by how much to turn it now (radians, signed). `diff`: the view's heading less the body's.
fn body_turn(
    turning: bool,
    diff: f32,
    speed: f32,
    dt: f32,
    start: f32,
    rate: f32,
) -> (bool, Option<f32>) {
    let diff = wrap_angle(diff);
    if !diff.is_finite() || speed.is_nan() || speed >= STILL_SPEED {
        return (false, None);
    }
    if !turning && diff.abs() <= start {
        return (false, None);
    }
    let step = (rate * dt).clamp(0.0, diff.abs());
    let left = diff.abs() - step;
    (
        left > TURN_DONE,
        (step > 0.0).then_some(step * diff.signum()),
    )
}

// --- Configuration ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Config {
    fov: f32,
    fov_from_headset: bool,
    mouse_pitch: bool,
    invert_roll: bool,
    foot_height: f32,
    foot_forward: f32,
    veh_height: f32,
    veh_forward: f32,
    near_clip: f32,
    veh_near_clip: f32,
    /// Turn the camera on every hook call (any thread) instead of only from the timer.
    every_call: bool,
    /// Write the rate report to the log every 30 s while VR is on, and once when it goes off.
    diag: bool,
    /// Draw the player's ped invisible while VR is on (the camera is inside the head).
    hide_body: bool,
    /// Hide the player's ped while fallen / ragdolling (`hide_on_fall`; on by default so the
    /// tumbling head, hair and torso do not clip into the camera when `hide_body = false`).
    hide_on_fall: bool,
    /// The camera rides on the head bone (else on the fixed offsets above).
    follow_head: bool,
    eye_forward: f32,
    eye_up: f32,
    veh_eye_forward: f32,
    veh_eye_up: f32,
    head_smooth: f32,
    /// Standing still, turn the body to the view when the player looks far to a side or behind.
    turn_body: bool,
    turn_angle: f32,
    turn_speed: f32,
    /// How the camera follows the head on foot (`head_move`, see [`HeadMove`]); with `coord`, the
    /// ped's velocity for `lead_frames` frames is added.
    head_move: HeadMove,
    lead_frames: f32,
    /// Attached on foot: this much further ahead (m) while running.
    run_forward: f32,
    /// Correct `lead_frames` while running, from where the game drew the camera (`auto_lead`).
    auto_lead: bool,
    /// Add the skeleton's root bone (the body's posture) to the head's place (`head_root`).
    head_root: bool,
    /// The player's hands go where the VR controllers are (`arms`; host 0.3 or later).
    arms: bool,
    /// Keep arm IK active inside vehicles even when unarmed (`arms_in_vehicle`; off by default so
    /// the game's steering-wheel and handlebar animations are not fought by the controllers, while
    /// still keeping VR aiming active when a weapon is drawn).
    arms_in_vehicle: bool,
    /// Keep arm IK active while fallen / ragdolling (`arms_on_fall`; off by default).
    arms_on_fall: bool,
    /// Punches with the controllers hit other peds (`fists`; off by default, see `fists.rs`): a
    /// fist moving at `fist_speed` m/s or more against the body, with `fist_damage` (double on
    /// the head) and a push of `fist_push` N·s.
    fists: bool,
    fist_speed: f32,
    fist_damage: i32,
    fist_push: f32,
    /// The hands turn as the controllers do (`hand_turn`). The wrist is `hand_back` m behind the
    /// controller's grip along the fingers and `hand_depth` m towards the back of the hand; and
    /// the hand is turned from the grip by `hand_roll`, `hand_side` and `hand_bend` degrees (see
    /// [`grip_directions`]).
    hand_turn: bool,
    hand_back: f32,
    hand_depth: f32,
    hand_tune: [f32; 3],
    /// How much of the upper arm's turn the bones beside it take (`shoulder_follow`, 0 to 1): the
    /// shoulder's helpers, which the animation leaves as with the arm down. Off (0): turned whole
    /// they dent the shirt at the neck (0.9.1), and the sleeve is not theirs.
    shoulder_follow: f32,
    /// The clothes' bones around the arms (a sleeve's, a watch's) turn with them
    /// (`clothes_follow`): the game places them by the arm it animated, not by the arm the hands
    /// moved (0.9.2: the sleeves stayed hanging).
    clothes_follow: bool,
    /// The arm's turns are also written into the animation's frame (`arm_frame`), for what
    /// reads the arm from there and not from the skeleton's bones (0.9.6: a long sleeve stayed
    /// where the game's arm was).
    arm_frame: bool,
    /// The bones that lie on an arm without hanging from it in the skeleton turn with it
    /// (`body_follow`; 0.9.7: what a sleeve may be skinned to).
    body_follow: bool,
    /// The other skeletons the game makes from the player's body (0.9.8: maybe what the clothes
    /// are drawn from) get the player's arms too (`twin_follow`).
    twin_follow: bool,
    /// The bones that keep their place on a part of the game's arm while it moves, without
    /// hanging from the arm (`arm_follow`; 0.9.9), turn with the arms.
    arm_follow: bool,
    /// For the sleeve's diagnosis (0.9.21): how far the arms posed here are from the game's own
    /// goes to the log four times a second while they are posed (`arm_gap`, off; also
    /// Ctrl+Shift+NumPor).
    arm_gap: bool,
    /// What the detour of the game's models on the animation frame does for the player
    /// (`arm_model`; 0.9.10): `feed` (the arm goes into the frame before the model reads it),
    /// `skip` (the model is not run), `leave` (only counted out), `off` (`None`: no detour).
    arm_model: Option<u32>,
    /// The player's shots leave the gun in the hand along its barrel while the mod places the
    /// right arm, and not from the camera (`hand_aim`; 0.9.11). Since 0.9.12 the line the game
    /// gives from its own pose of the gun can be moved to the hand the mod places (`hand_move`,
    /// off unless asked for: 0.9.13 measures which hand the game's line rides on).
    hand_aim: bool,
    hand_move: bool,
    /// The player's gun's muzzle record (what the game reads before it lets a shot go):
    /// `fake` (made what it would be with the gun in the game's own hand, so that the game
    /// fires wherever the hand points; the shot then gets the gun's real line), `watch` (looked
    /// at, for the log: the game then fires only while the gun points about where it aims),
    /// `off` (`None`: no detour) (`aim_record`; 0.9.14, `fake` by default since 0.9.15).
    aim_record: Option<u32>,
    /// A dot where the bullet of the gun in the hand will hit (0.9.16; since 0.9.19 a small picture
    /// on screen where the first thing the gun's line meets is). `None`: off until Ctrl+Num0 turns
    /// it on; `Some(_)`: on (`aim_dot` = `off` or `auto`). Shift+NumMenos: its next size.
    aim_dot: Option<u32>,
    /// The dot's size (`aim_dot_scale`) and how far the gun's line is followed (`aim_dot_far`,
    /// metres; the pistol's range is 250).
    aim_dot_scale: f32,
    aim_dot_far: f32,
    /// On foot, the body keeps facing the view while the stick points to a side or back
    /// (`strafe`, see strafe.rs; host 0.3.1 or later presses the aim for it).
    strafe: bool,
    /// With empty hands, how the mod makes the game see the ped as strafing while the stick
    /// points to a side or back (`sidestep`: the words of sidestep.rs joined by "+", the one
    /// that works is "property+body"; anything else: not at all). Needs `strafe`.
    sidestep: Option<sidestep::Method>,
    /// With a weapon in the hands the same is done as with empty hands (`sidestep_armed`), and
    /// the mod does not ask for the game's aim (which raises the weapon and shows the reticle);
    /// while the player holds the aim, the game's own aim has the body. Needs `sidestep`.
    sidestep_armed: bool,
}

fn f32_setting(m: &Mod, key: &str, default: f32, min: f32, max: f32) -> f32 {
    // A decimal comma (`0,30`, as written in Spanish) reads like a point.
    m.setting(key)
        .and_then(|v| v.trim().replace(',', ".").parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.clamp(min, max))
}

/// The word of the setting `arm_model` for a way of the models' detour.
fn model_word(mode: u32) -> &'static str {
    match mode {
        pose::MODEL_FEED => "feed",
        pose::MODEL_SKIP => "skip",
        _ => "leave",
    }
}

fn bool_setting(m: &Mod, key: &str, default: bool) -> bool {
    // Any case, as VIper's own settings (`hide_body = False` must not fall back to the default).
    match m
        .setting(key)
        .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
        .as_deref()
    {
        Some("true" | "1" | "si" | "sí" | "yes" | "on" | "verdadero") => true,
        Some("false" | "0" | "no" | "off" | "falso") => false,
        _ => default,
    }
}

impl Config {
    const DEFAULT: Config = Config {
        fov: DEFAULT_FOV,
        fov_from_headset: true,
        mouse_pitch: false,
        invert_roll: false,
        foot_height: DEFAULT_FOOT_HEIGHT,
        foot_forward: DEFAULT_FOOT_FORWARD,
        veh_height: DEFAULT_VEH_HEIGHT,
        veh_forward: DEFAULT_VEH_FORWARD,
        near_clip: DEFAULT_NEAR_CLIP,
        veh_near_clip: DEFAULT_VEH_NEAR_CLIP,
        every_call: true,
        diag: true,
        hide_body: true,
        hide_on_fall: true,
        follow_head: true,
        eye_forward: DEFAULT_EYE_FORWARD,
        eye_up: DEFAULT_EYE_UP,
        veh_eye_forward: DEFAULT_VEH_EYE_FORWARD,
        veh_eye_up: DEFAULT_VEH_EYE_UP,
        head_smooth: DEFAULT_HEAD_SMOOTH,
        turn_body: true,
        turn_angle: DEFAULT_TURN_ANGLE,
        turn_speed: DEFAULT_TURN_SPEED,
        head_move: HeadMove::Rare,
        run_forward: DEFAULT_RUN_FORWARD,
        lead_frames: DEFAULT_LEAD_FRAMES,
        auto_lead: true,
        head_root: true,
        arms: true,
        arms_in_vehicle: false,
        arms_on_fall: false,
        fists: false,
        fist_speed: fists::DEFAULT_SPEED,
        fist_damage: fists::DEFAULT_DAMAGE,
        fist_push: fists::DEFAULT_PUSH,
        strafe: true,
        sidestep: None,
        sidestep_armed: true,
        hand_turn: true,
        hand_back: DEFAULT_HAND_BACK,
        hand_depth: DEFAULT_HAND_DEPTH,
        hand_tune: [0.0; 3],
        shoulder_follow: 1.0,
        clothes_follow: true,
        arm_frame: true,
        body_follow: true,
        twin_follow: true,
        arm_follow: true,
        arm_gap: false,
        arm_model: None,
        hand_aim: true,
        hand_move: false,
        aim_record: Some(pose::RECORD_FAKE),
        aim_dot: Some(0),
        aim_dot_scale: 1.0,
        aim_dot_far: 250.0,
    };

    fn from_mod(m: &Mod) -> Self {
        Self {
            fov: f32_setting(m, "fov", DEFAULT_FOV, MIN_FOV, MAX_FOV),
            fov_from_headset: bool_setting(m, "fov_from_headset", true),
            mouse_pitch: bool_setting(m, "mouse_pitch", false),
            invert_roll: bool_setting(m, "invert_roll", false),
            foot_height: f32_setting(m, "foot_height", DEFAULT_FOOT_HEIGHT, 0.2, 1.0),
            foot_forward: f32_setting(m, "foot_forward", DEFAULT_FOOT_FORWARD, 0.0, 0.5),
            veh_height: f32_setting(m, "veh_height", DEFAULT_VEH_HEIGHT, 0.2, 1.0),
            veh_forward: f32_setting(m, "veh_forward", DEFAULT_VEH_FORWARD, 0.0, 0.6),
            near_clip: f32_setting(m, "near_clip", DEFAULT_NEAR_CLIP, 0.05, 0.6),
            veh_near_clip: f32_setting(m, "veh_near_clip", DEFAULT_VEH_NEAR_CLIP, 0.03, 0.6),
            every_call: bool_setting(m, "every_call", true),
            diag: bool_setting(m, "diag", true),
            hide_body: bool_setting(m, "hide_body", true),
            hide_on_fall: bool_setting(m, "hide_on_fall", true),
            follow_head: bool_setting(m, "follow_head", true),
            eye_forward: f32_setting(m, "eye_forward", DEFAULT_EYE_FORWARD, -0.1, 0.3),
            eye_up: f32_setting(m, "eye_up", DEFAULT_EYE_UP, -0.1, 0.3),
            veh_eye_forward: f32_setting(m, "veh_eye_forward", DEFAULT_VEH_EYE_FORWARD, -0.1, 0.3),
            veh_eye_up: f32_setting(m, "veh_eye_up", DEFAULT_VEH_EYE_UP, -0.15, 0.3),
            head_smooth: f32_setting(m, "head_smooth", DEFAULT_HEAD_SMOOTH, 0.0, 0.5),
            turn_body: bool_setting(m, "turn_body", true),
            turn_angle: f32_setting(m, "turn_angle", DEFAULT_TURN_ANGLE, 10.0, 170.0),
            turn_speed: f32_setting(m, "turn_speed", DEFAULT_TURN_SPEED, 30.0, 720.0),
            head_move: match m
                .setting("head_move")
                .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
                .as_deref()
            {
                Some("attach" | "pegar") => HeadMove::Attach,
                Some("coord") => HeadMove::Coord,
                _ => HeadMove::Rare,
            },
            run_forward: f32_setting(m, "run_forward", DEFAULT_RUN_FORWARD, 0.0, 0.5),
            lead_frames: f32_setting(m, "lead_frames", DEFAULT_LEAD_FRAMES, 0.0, MAX_LEAD_FRAMES),
            auto_lead: bool_setting(m, "auto_lead", true),
            head_root: bool_setting(m, "head_root", true),
            arms: bool_setting(m, "arms", true),
            arms_in_vehicle: bool_setting(m, "arms_in_vehicle", false),
            arms_on_fall: bool_setting(m, "arms_on_fall", false),
            fists: bool_setting(m, "fists", false),
            fist_speed: f32_setting(m, "fist_speed", fists::DEFAULT_SPEED, 1.0, 10.0),
            fist_damage: f32_setting(m, "fist_damage", fists::DEFAULT_DAMAGE as f32, 1.0, 1000.0)
                as i32,
            fist_push: f32_setting(m, "fist_push", fists::DEFAULT_PUSH, 0.0, 500.0),
            hand_turn: bool_setting(m, "hand_turn", true),
            hand_back: f32_setting(m, "hand_back", DEFAULT_HAND_BACK, 0.0, 0.2),
            hand_depth: f32_setting(m, "hand_depth", DEFAULT_HAND_DEPTH, -0.1, 0.1),
            hand_tune: ["hand_roll", "hand_side", "hand_bend"]
                .map(|key| f32_setting(m, key, 0.0, -180.0, 180.0)),
            shoulder_follow: f32_setting(m, "shoulder_follow", 1.0, 0.0, 1.0),
            clothes_follow: bool_setting(m, "clothes_follow", true),
            arm_frame: bool_setting(m, "arm_frame", true),
            body_follow: bool_setting(m, "body_follow", true),
            twin_follow: bool_setting(m, "twin_follow", true),
            arm_follow: bool_setting(m, "arm_follow", true),
            arm_gap: bool_setting(m, "arm_gap", false),
            arm_model: match m
                .setting("arm_model")
                .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
                .as_deref()
            {
                Some("feed") => Some(pose::MODEL_FEED),
                Some("skip") => Some(pose::MODEL_SKIP),
                Some("leave") => Some(pose::MODEL_LEAVE),
                _ => None,
            },
            hand_aim: bool_setting(m, "hand_aim", true),
            hand_move: bool_setting(m, "hand_move", false),
            aim_record: match m
                .setting("aim_record")
                .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
                .as_deref()
            {
                Some("off") => None,
                Some("watch") => Some(pose::RECORD_WATCH),
                _ => Some(pose::RECORD_FAKE),
            },
            aim_dot: match m
                .setting("aim_dot")
                .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
                .as_deref()
            {
                Some("off" | "no" | "false" | "0") => None,
                None | Some("" | "auto" | "on" | "true" | "si" | "sí") => Some(0),
                Some(w) => Some(
                    w.strip_prefix("0x")
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .unwrap_or_else(|| viper_rt::hash::joaat(w)),
                ),
            },
            aim_dot_scale: f32_setting(m, "aim_dot_scale", 1.0, 0.01, 50.0),
            aim_dot_far: f32_setting(m, "aim_dot_far", 250.0, 1.0, 250.0),
            strafe: bool_setting(m, "strafe", true),
            sidestep: sidestep::Method::parse(
                m.setting("sidestep")
                    .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
                    .as_deref(),
            ),
            sidestep_armed: bool_setting(m, "sidestep_armed", true),
        }
    }

    fn offset_for(&self, in_vehicle: bool) -> Vec3 {
        if in_vehicle {
            Vec3::new(0.0, self.veh_forward, self.veh_height)
        } else {
            Vec3::new(0.0, self.foot_forward, self.foot_height)
        }
    }

    fn near_clip_for(&self, in_vehicle: bool) -> f32 {
        if in_vehicle {
            self.veh_near_clip
        } else {
            self.near_clip
        }
    }

    fn eye_offset_for(&self, on_foot: bool) -> (f32, f32) {
        if on_foot {
            (self.eye_forward, self.eye_up)
        } else {
            (self.veh_eye_forward, self.veh_eye_up)
        }
    }
}

/// Whether VR arm IK should run on this call or pause so the game's own animation keeps the arms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArmPause {
    Active,
    Vehicle,
    Fallen,
}

fn arm_pause(
    on_foot: bool,
    armed: bool,
    fallen: bool,
    arms_in_vehicle: bool,
    arms_on_fall: bool,
) -> ArmPause {
    if !on_foot && !armed && !arms_in_vehicle {
        ArmPause::Vehicle
    } else if fallen && !arms_on_fall {
        ArmPause::Fallen
    } else {
        ArmPause::Active
    }
}

fn should_hide_body(hide_body: bool, hide_on_fall: bool, lost_screen: bool, fallen: bool) -> bool {
    !lost_screen && (hide_body || (hide_on_fall && fallen))
}

/// Whether an attached camera should be re-attached at `off` (in ped axes) now, `since_us` after
/// the previous attachment.
fn should_reattach(
    applied: Option<Vec3>,
    off: Vec3,
    since_us: u64,
    on_foot: bool,
    rare: bool,
) -> bool {
    let Some(a) = applied else { return true };
    let dist = (a - off).length();
    if dist < 0.002 {
        return false;
    }
    if !rare {
        return true;
    }
    let (far, every) = if on_foot {
        (FOOT_REATTACH_M, FOOT_REATTACH_US)
    } else {
        (VEHICLE_REATTACH_M, VEHICLE_REATTACH_US)
    };
    (dist >= far && since_us >= every)
        || (dist >= REATTACH_URGENT_M && since_us >= REATTACH_URGENT_US)
}

// --- State of the home thread (actions, timer) -------------------------------------------------------

struct State {
    config: Config,
    enabled: bool,
    paused_for_cutscene: bool,
    cam: Option<Camera>,
    tick: Option<TaskId>,
    attached: Option<(usize, u32, bool)>,
    /// The ped drawn invisible (`hide_body`), to show again: kept by handle, so a ped the game
    /// switched away from (another character) still gets its alpha back.
    hidden: Option<ScriptHandle>,
    /// The game has reported our camera on screen since we last put it there, in a report taken at
    /// least [`SCREEN_GRACE_MS`] after (`IS_CAM_RENDERING` lags a frame or two behind
    /// `render_cameras`, so a sooner report may still describe the frames before). Then "not
    /// rendering" means that another script's camera took the screen.
    seen_on_screen: bool,
    /// `IS_CAM_RENDERING` has reported one of our cameras on screen at least once (it sees VIper's
    /// cameras): then "not rendering" also means another camera has the screen once
    /// [`SCREEN_GRACE_MS`] have passed since ours was put there, even if no run saw it in between
    /// (a mission shot that starts right after ours took the screen back).
    ever_seen: bool,
    /// Game time (ms) when ours was last put on screen (VR on, re-created, taken back).
    rendered_at: u32,
    /// When (VIper's clock, ms) Numpad0 was last refused because another script camera had the
    /// screen: a second press soon after forces VR on.
    refused_at: Option<u64>,
    /// A [`deactivate`] that could not take [`FRAME`] is queued for the next run: until it has run,
    /// VR is not turned on again (it would turn that new session off and leave its camera behind).
    pending_off: bool,
    /// The body is being turned to the view (`turn_body`), and when the last run was (us).
    turning: bool,
    turn_us: u64,
    /// Body turns made since VR was switched on (the first one is logged).
    turns: u32,
}

type Shared = Rc<RefCell<State>>;

// --- State of the per-call update (any thread) -------------------------------------------------------

/// A lock around state that VIper's home thread (actions, timer) and every hook call (any thread)
/// share. Each side holds it for a few command calls (microseconds). Not re-entrant: never take it
/// inside its own closure.
struct Locked<T> {
    busy: AtomicBool,
    /// The thread holding it (0: none), so a thread never waits for itself.
    owner: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: `value` is only reached while `busy` is held; its acquire/release order the accesses.
unsafe impl<T: Send> Sync for Locked<T> {}

impl<T> Locked<T> {
    const fn new(value: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            owner: AtomicU32::new(0),
            value: UnsafeCell::new(value),
        }
    }

    fn run<R>(&self, thread: u32, f: impl FnOnce(&mut T) -> R) -> R {
        self.owner.store(thread, Ordering::Relaxed);
        // SAFETY: `busy` is held by this thread.
        let r = f(unsafe { &mut *self.value.get() });
        self.owner.store(0, Ordering::Relaxed);
        self.busy.store(false, Ordering::Release);
        r
    }

    /// Runs `f`, or returns `None` at once while another thread holds the lock (hook calls: a
    /// game thread never waits for us).
    fn try_with<R>(&self, thread: u32, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        Some(self.run(thread, f))
    }

    /// Runs `f`, waiting while a hook call on another thread holds the lock (home thread only:
    /// actions and timer). `None` if this thread holds it further up its stack (a hook call
    /// re-entered from inside a command, never seen), or after [`LOCK_WAIT_US`] (the holder is
    /// stuck behind something this thread holds, such as the game's script lock): waiting would
    /// never end. Every caller copes with `None` (skips, retries later, or reports busy).
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let me = viper_rt::sys::thread_id();
        let mut spins = 0u32;
        let mut since_us = 0u64;
        loop {
            if !self.busy.load(Ordering::Relaxed) && !self.busy.swap(true, Ordering::Acquire) {
                return Some(self.run(me, f));
            }
            if self.owner.load(Ordering::Relaxed) == me {
                return None;
            }
            spins = spins.wrapping_add(1);
            if spins & 63 == 0 {
                let now = viper_rt::sys::now_us();
                if since_us == 0 {
                    since_us = now;
                } else if now.saturating_sub(since_us) > LOCK_WAIT_US {
                    return None;
                }
                viper_rt::sys::sleep_ms(0);
            } else {
                core::hint::spin_loop();
            }
        }
    }
}

/// Set while the camera is shown and the per-call update may turn it. Read without the lock, so a
/// hook call costs one load while VR is off; also keeps hook calls away from the game until VIper
/// has set the mod up (it is only set from an action or the timer).
static LIVE: AtomicBool = AtomicBool::new(false);
/// When the arms test's counts go to the log (us; 0: not waiting): a few seconds after it starts.
static ARM_REPORT_US: AtomicU64 = AtomicU64::new(0);
/// When the arms' gap next goes to the log (us; see `arm_gap`).
static GAP_REPORT_US: AtomicU64 = AtomicU64::new(0);
/// Hook calls skipped because the home thread held [`FRAME`] (for the report).
static SKIPPED: AtomicU32 = AtomicU32::new(0);
/// The per-call update's state.
static FRAME: Locked<Frame> = Locked::new(Frame::new());

// Log lines owed by the per-call update, written once the lock is released.
const EV_POSE_OPENED: u8 = 1;
const EV_HEADSET_LIVE: u8 = 2;
const EV_HEADSET_LOST: u8 = 4;
const EV_CAMERA_GONE: u8 = 8;
const EV_GAME_OPENED: u8 = 16;

fn log_events(ev: u8) {
    if ev & EV_POSE_OPENED != 0 {
        viper::log!("vr: shared pose block opened");
    }
    if ev & EV_HEADSET_LIVE != 0 {
        viper::log!("vr: headset pose live");
    }
    if ev & EV_HEADSET_LOST != 0 {
        viper::log!("vr: headset pose lost");
    }
    if ev & EV_CAMERA_GONE != 0 {
        viper::log!("vr: the camera is gone; the timer makes a new one");
    }
    if ev & EV_GAME_OPENED != 0 {
        viper::log!("vr: shared game block opened (the VR host is listening)");
    }
}

/// How often one path ran over a report window: count, gaps between runs (microseconds) and how
/// many runs saw the gameplay camera turned since the run before.
#[derive(Clone, Copy)]
struct Rate {
    n: u32,
    gaps: u32,
    sum_us: u64,
    min_us: u64,
    max_us: u64,
    last_us: u64,
    gp_seen: u32,
    gp_changed: u32,
    last_gp: Option<Rotation>,
}

impl Rate {
    const fn new() -> Self {
        Self {
            n: 0,
            gaps: 0,
            sum_us: 0,
            min_us: u64::MAX,
            max_us: 0,
            last_us: 0,
            gp_seen: 0,
            gp_changed: 0,
            last_gp: None,
        }
    }

    /// The next window: counts start over, the last run stays (so its gap to the next counts).
    fn carry(&self) -> Self {
        Self {
            last_us: self.last_us,
            last_gp: self.last_gp,
            ..Self::new()
        }
    }

    fn note(&mut self, now_us: u64, gp: Option<Rotation>) {
        self.n += 1;
        if self.last_us != 0 {
            let gap = now_us.saturating_sub(self.last_us);
            self.gaps += 1;
            self.sum_us += gap;
            self.min_us = self.min_us.min(gap);
            self.max_us = self.max_us.max(gap);
        }
        self.last_us = now_us;
        if let Some(gp) = gp {
            if let Some(p) = self.last_gp {
                self.gp_seen += 1;
                if (p.yaw - gp.yaw).abs() > ROT_EPS || (p.pitch - gp.pitch).abs() > ROT_EPS {
                    self.gp_changed += 1;
                }
            }
            self.last_gp = Some(gp);
        }
    }

    fn describe(&self, secs: f32) -> String {
        let per_s = if secs > 0.0 {
            self.n as f32 / secs
        } else {
            0.0
        };
        if self.gaps == 0 {
            return alloc::format!(
                "{per_s:.1}/s n={} gap_us min/avg/max=-/-/- gp_changed={}/{}",
                self.n,
                self.gp_changed,
                self.gp_seen
            );
        }
        alloc::format!(
            "{per_s:.1}/s n={} gap_us min/avg/max={}/{}/{} gp_changed={}/{}",
            self.n,
            self.min_us,
            self.sum_us / u64::from(self.gaps),
            self.max_us,
            self.gp_changed,
            self.gp_seen
        )
    }
}

/// The rate report's numbers for one window.
struct Diag {
    since_us: u64,
    /// Hook calls that reached the per-call update, and runs of VIper's timer.
    calls: Rate,
    timer: Rate,
    /// The thread the timer last ran on (VIper's home thread then).
    home_thread: u32,
    home_calls: u32,
    threads: [u32; MAX_THREADS],
    nthreads: usize,
    /// Game time at the previous call: calls that see the same value ran in the same game frame.
    last_game_ms: Option<u32>,
    same_frame: u32,
    new_frames: u32,
    game_ms: u64,
    cost_sum_us: u64,
    cost_max_us: u64,
    gone: u32,
    /// Timer runs that turned the camera (all of them with `every_call` off).
    timer_writes: u32,
}

impl Diag {
    const fn new() -> Self {
        Self {
            since_us: 0,
            calls: Rate::new(),
            timer: Rate::new(),
            home_thread: 0,
            home_calls: 0,
            threads: [0; MAX_THREADS],
            nthreads: 0,
            last_game_ms: None,
            same_frame: 0,
            new_frames: 0,
            game_ms: 0,
            cost_sum_us: 0,
            cost_max_us: 0,
            gone: 0,
            timer_writes: 0,
        }
    }

    fn next_window(&mut self, now_us: u64) {
        *self = Self {
            since_us: now_us,
            calls: self.calls.carry(),
            timer: self.timer.carry(),
            home_thread: self.home_thread,
            last_game_ms: self.last_game_ms,
            ..Self::new()
        };
    }
}

/// What the per-call update needs. Only reached through [`FRAME`].
struct Frame {
    config: Config,
    /// The camera to turn while it is shown (`live`).
    cam: Option<Camera>,
    live: bool,
    applied_fov: f32,
    link: PoseLink,
    hands: HandsLink,
    /// A line about the arms for the log (written by the timer when `note` is free), and for
    /// the report: hook calls that gave the arms a goal (left, right), or paused them (vehicle,
    /// fallen).
    arm_note: Option<String>,
    arm_goals: [u32; 2],
    arm_paused: [u32; 2],
    /// Where each fist went, call after call, for the punches (`fists`).
    fists: fists::Tracker,
    /// The last call asked for the aim, to walk back or sideways facing the view (strafe.rs).
    strafing: bool,
    /// The stick asks for a step to a side or back with empty hands, and `sidestep` is set.
    sidestepping: bool,
    /// With empty hands and the stick at rest, the body is held to `stand` (see
    /// [`stand_direction`]); `stand_follow`: it is coming round to the head; `side_us`: when the
    /// stick last asked for a step to a side or back (or the player last aimed); `aimed`: the
    /// last call saw the player's own aim, with a weapon the mod steps with.
    standing: bool,
    stand: Option<f32>,
    stand_follow: bool,
    side_us: u64,
    aimed: bool,
    game: GameLink,
    center_yaw: f32,
    want_recenter: bool,
    simulate: bool,
    sim: [f32; 3], // yaw, pitch, roll
    /// When the head was last updated (microseconds), for the simulated head's step.
    last_us: u64,
    had_headset: bool,
    /// The head the last update used: 0 none, 1 simulated, 2 headset (for the report).
    head_kind: u8,
    /// Log lines owed (`EV_*`).
    events: u8,
    /// "Camera gone" was logged since VR was switched on (later ones only count in the report).
    gone_logged: bool,
    /// The camera the per-call update found destroyed, for the timer: the game may hand its id to
    /// another script's new camera, so the timer must not take that one for ours.
    lost: Option<Camera>,
    diag: Diag,
    /// Following the head: the ped the camera rides on, and what was found of its head.
    target: Option<Target>,
    follower: head::Follower,
    /// The last head read well (ped axes), the offset the camera is easing to it with, and the
    /// one last given to the game.
    last_head: Option<Vec3>,
    cam_off: Option<Vec3>,
    applied_off: Option<Vec3>,
    follow_us: u64,
    /// A line for the log, written by the timer; when the last periodic one was made; the last
    /// reason the head could not be read.
    note: Option<String>,
    note_at_us: u64,
    /// For the report: the camera's offsets given to the game in this window (min, max), and
    /// how many times.
    off_range: Option<(Vec3, Vec3)>,
    attaches: u32,
    /// Where the camera looks (heading, radians), as the last update turned it.
    view_yaw: Option<f32>,
    /// For the report, while the ped moves (above [`MOVING_SPEED`]): samples, and the sums of its
    /// speed, the frame time, and how far the last drawn camera was ahead of where the eyes are
    /// now along the motion (negative: behind), with its lowest and highest.
    mv: Moving,
    /// When the camera was last attached (us), in a vehicle.
    attach_us: u64,
    /// The lead in use (frames): `lead_frames`, corrected while running with `auto_lead`.
    lead: Option<f32>,
    /// The lead was set by hand (Ctrl+Num+ / Ctrl+Num-): `auto_lead` leaves it alone.
    lead_fixed: bool,
    /// For the report: where the ped was at the last placement (and when), and where the camera
    /// was placed then.
    prev_at: Option<(Vec3, u64)>,
    last_world: Option<Vec3>,
}

/// See [`Frame::mv`].
#[derive(Clone, Copy, Default)]
struct Moving {
    n: u32,
    speed: f32,
    frame: f32,
    ahead: f32,
    lo: f32,
    hi: f32,
    /// How far the ped really moved between two placements, against its velocity over that time
    /// (1: the velocity is right; negative: it points backwards).
    vn: u32,
    vchk: f32,
    /// How far the drawn camera was ahead of where this mod last placed it, along the motion
    /// (0: the game draws the camera where it was put).
    dn: u32,
    dset: f32,
}

impl Moving {
    const NONE: Moving = Moving {
        n: 0,
        speed: 0.0,
        frame: 0.0,
        ahead: 0.0,
        lo: 0.0,
        hi: 0.0,
        vn: 0,
        vchk: 0.0,
        dn: 0,
        dset: 0.0,
    };

    fn note(&mut self, speed: f32, frame: f32, ahead: f32) {
        if self.n == 0 {
            (self.lo, self.hi) = (ahead, ahead);
        }
        self.n += 1;
        self.speed += speed;
        self.frame += frame;
        self.ahead += ahead;
        self.lo = self.lo.min(ahead);
        self.hi = self.hi.max(ahead);
    }

    fn describe(&self) -> String {
        if self.n == 0 {
            return String::from("not moving");
        }
        let n = self.n as f32;
        alloc::format!(
            "moving n={} speed={:.1}m/s frame={:.0}ms drawn camera ahead of the eyes avg/min/max={:.2}/{:.2}/{:.2}m",
            self.n,
            self.speed / n,
            self.frame / n * 1000.0,
            self.ahead / n,
            self.lo,
            self.hi
        ) + &alloc::format!(
            "; real move / velocity {:.2} (n={}); drawn camera ahead of where it was put {:.2}m (n={})",
            self.vchk / self.vn.max(1) as f32,
            self.vn,
            self.dset / self.dn.max(1) as f32,
            self.dn
        )
    }
}

/// What the camera rides on, as the timer last saw it.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    ped: usize,
    handle: ScriptHandle,
    /// The fixed offset of the settings (on foot or in a vehicle): used while the head is unknown.
    base: Vec3,
    /// On foot (else in a vehicle, where the camera stays attached at the fixed offset).
    on_foot: bool,
    /// A weapon in the hands (as the timer last saw it). Only then does the game's aim keep the
    /// body facing the view; with empty hands the same button talks to people (strafe.rs).
    armed: bool,
}

impl Frame {
    const fn new() -> Self {
        Self {
            config: Config::DEFAULT,
            cam: None,
            live: false,
            applied_fov: 0.0,
            link: PoseLink::new(),
            hands: HandsLink::new(),
            arm_note: None,
            arm_goals: [0; 2],
            arm_paused: [0; 2],
            fists: fists::Tracker::new(),
            strafing: false,
            sidestepping: false,
            standing: false,
            stand: None,
            stand_follow: false,
            side_us: 0,
            aimed: false,
            game: GameLink::new(),
            center_yaw: 0.0,
            want_recenter: true,
            simulate: false,
            sim: [0.0; 3],
            last_us: 0,
            had_headset: false,
            head_kind: 0,
            events: 0,
            gone_logged: false,
            lost: None,
            diag: Diag::new(),
            target: None,
            follower: head::Follower::new(),
            last_head: None,
            cam_off: None,
            applied_off: None,
            follow_us: 0,
            note: None,
            note_at_us: 0,
            off_range: None,
            attaches: 0,
            view_yaw: None,
            mv: Moving::NONE,
            attach_us: 0,
            lead: None,
            lead_fixed: false,
            prev_at: None,
            last_world: None,
        }
    }

    /// VR was switched on: recenter, and start the report afresh.
    fn start(&mut self, now_us: u64) {
        self.want_recenter = true;
        self.last_us = 0;
        self.gone_logged = false;
        self.lost = None;
        self.diag = Diag::new();
        self.diag.since_us = now_us;
        SKIPPED.store(0, Ordering::Relaxed);
    }

    /// Hands the camera to the per-call update (again). `fov` is the one it was made with.
    fn publish(&mut self, cam: Camera, fov: f32) {
        if self.cam != Some(cam) {
            self.cam = Some(cam);
            self.applied_fov = fov;
        }
        self.live = true;
        LIVE.store(true, Ordering::Release);
    }

    /// Takes the camera away from the per-call update: once this returns, no hook call touches it.
    fn unpublish(&mut self) {
        self.target = None;
        self.applied_off = None;
        self.cam_off = None;
        self.view_yaw = None;
        self.prev_at = None;
        self.last_world = None;
        self.live = false;
        self.cam = None;
        LIVE.store(false, Ordering::Release);
        self.strafing = false;
        strafe::stop();
        self.sidestepping = false;
        self.standing = false;
        self.stand = None;
        self.stand_follow = false;
        HOLD.store(0, Ordering::Release);
        if !sidestep::active() {
            sidestep::rest();
        }
        pose::set_goals(0, [None; 2], [None; 2]);
        self.fists.clear();
        self.game.stopped();
    }

    /// The head now: the headset if it publishes, else the simulated head when on.
    fn head(&mut self, now_us: u64) -> (Option<[Vec3; 3]>, Option<Pose>) {
        let dt = if self.last_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.last_us) as f32 / 1_000_000.0).min(MAX_DT)
        };
        self.last_us = now_us;
        let pose = self.link.read(now_us / 1000);
        if core::mem::take(&mut self.link.just_opened) {
            self.events |= EV_POSE_OPENED;
        }
        // The simulated head, when on, wins over a headset (one lying on the desk during a test).
        if let Some(p) = pose.filter(|_| !self.simulate) {
            if !self.had_headset {
                self.had_headset = true;
                self.want_recenter = true;
                self.events |= EV_HEADSET_LIVE;
            }
            self.head_kind = 2;
            return (head_basis(p.orient), Some(p));
        }
        if self.had_headset {
            self.had_headset = false;
            self.events |= EV_HEADSET_LOST;
        }
        if !self.simulate {
            self.head_kind = 0;
            return (None, None);
        }
        self.head_kind = 1;
        let held = |vk: i32| viper::host::async_key_down(vk);
        let step = SIM_SPEED * dt;
        if held(0x64) {
            self.sim[0] += step;
        } // Numpad4: left
        if held(0x66) {
            self.sim[0] -= step;
        } // Numpad6: right
        if held(0x68) {
            self.sim[1] += step;
        } // Numpad8: up
        if held(0x62) {
            self.sim[1] -= step;
        } // Numpad2: down
        if held(0x67) {
            self.sim[2] += step;
        } // Numpad7: roll
        if held(0x69) {
            self.sim[2] -= step;
        } // Numpad9: roll
        self.sim[1] = self.sim[1].clamp(-1.4, 1.4);
        // Same order as a real headset: yaw about +Y, then pitch about +X, then roll about +Z.
        let q = quat_mul(
            quat_mul(axis_quat(1, self.sim[0]), axis_quat(0, self.sim[1])),
            axis_quat(2, self.sim[2]),
        );
        (head_basis(q), None)
    }

    /// Turns the camera: body from the gameplay camera (`gp`: the mouse), head on top.
    fn update(&mut self, now_us: u64, gp: Rotation) {
        let Some(cam) = self.cam else { return };
        if !self.live {
            return;
        }
        let cfg = self.config;
        let body_pitch = if cfg.mouse_pitch && gp.pitch.is_finite() {
            gp.pitch.clamp(-1.4, 1.4)
        } else {
            0.0
        };
        let body_yaw = if gp.yaw.is_finite() { gp.yaw } else { 0.0 };
        let (head, pose) = self.head(now_us);
        if let Some(h) = head {
            if self.want_recenter {
                self.want_recenter = false;
                self.center_yaw = heading_of(Vec3::new(h[1].x, h[1].y, 0.0));
            }
        }
        let rot = match head {
            Some(h) => compose(body_yaw, body_pitch, h, self.center_yaw, cfg.invert_roll),
            None => Rotation {
                pitch: if cfg.mouse_pitch {
                    body_pitch
                } else {
                    gp.pitch.clamp(-1.4, 1.4)
                },
                roll: 0.0,
                yaw: body_yaw,
            },
        };
        let turned = rot.pitch.is_finite() && rot.yaw.is_finite() && rot.roll.is_finite();
        if turned {
            self.view_yaw = Some(rot.yaw);
            if let Err(Error::EntityGone) = cam.set_rotation(rot) {
                // Destroyed under us (a load, another script): stop until the timer makes a new one.
                self.unpublish();
                self.lost = Some(cam);
                self.diag.gone += 1;
                if !self.gone_logged {
                    self.gone_logged = true;
                    self.events |= EV_CAMERA_GONE;
                }
                return;
            }
        }
        self.follow_head(cam, now_us);
        self.reach(now_us, body_yaw, body_pitch, pose);
        // On foot, the stick to a side or back: the body keeps facing the view. The mod makes the
        // game see the ped as strafing (sidestep.rs, when `sidestep` is set): with empty hands,
        // where the game ignores the aim, and with a weapon in the hands too (`sidestep_armed`),
        // unless the player aims. Without those settings and with a weapon, the mod asks for the
        // game's aim (strafe.rs).
        let me = self
            .target
            .filter(|t| t.on_foot && viper_rt::engine::local_ped() == t.ped);
        let was = self.strafing || self.sidestepping;
        // A test walks the ped with the keys this reads as the stick: while one is on, neither
        // the aim nor the setting is asked for (the test does its own). And the stick is read
        // only where its answer is used.
        let testing = sidestep::active() || force::active();
        let stick =
            (cfg.strafe && !testing && me.is_some_and(|t| t.armed || cfg.sidestep.is_some()))
                .then(stick_now);
        let want = stick.is_some_and(|(lr, ud)| strafe::wanted(was, lr, ud));
        let armed = me.is_some_and(|t| t.armed);
        // With a weapon in the hands the mod does it itself (`own`), except while the player
        // holds the aim (`aiming`; an input that cannot be read counts as held).
        let own = armed && cfg.sidestep.is_some() && cfg.sidestep_armed;
        let aiming = own && stick.is_some() && !(control_now(viper::controls::AIM) < AIM_HELD);
        self.strafing = want && armed && !own;
        strafe::apply(self.strafing);
        // The body faces where the head looks, as it does when the ped walks ahead (the game
        // takes the stick from the camera, which the head turns): with the stick's own direction
        // (0.8.5) a head turned to a side saw its own shoulder, and the step to the side became
        // a walk ahead.
        let face = if turned { rot.yaw } else { body_yaw };
        let (mut side, mut standing) = (false, false);
        if let (Some(method), Some(t), Some((lr, ud))) = (
            cfg.sidestep,
            me.filter(|t| !t.armed || (own && !aiming)),
            stick,
        ) {
            if want {
                // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                unsafe { sidestep::apply(method, t.ped, now_us, Some(face)) };
                side = true;
                self.side_us = now_us;
                self.stand = Some(face);
                self.stand_follow = false;
            } else if method.holds_body()
                && lr.is_finite()
                && ud.is_finite()
                && libm::sqrtf(lr * lr + ud * ud) < STICK_REST
            {
                // The stick at rest: the body stays as it stands (after a step: as the step left
                // it, while the ped comes to a stop), and comes round to the head once that
                // looks far to a side. Only standing still: a ped the game itself walks (to a
                // car's door) is the game's.
                // SAFETY: `t.ped` is the local player's ped right now.
                let (heading, vel) = unsafe {
                    (
                        viper_rt::engine::heading(t.ped),
                        viper_rt::engine::velocity(t.ped),
                    )
                };
                let still = vel.is_some_and(|v| libm::sqrtf(v.x * v.x + v.y * v.y) < STILL_SPEED);
                let stopping =
                    self.stand.is_some() && now_us.saturating_sub(self.side_us) < STAND_GRACE_US;
                if heading.is_finite() && (still || stopping) {
                    let turn = cfg.turn_body.then(|| cfg.turn_angle.to_radians());
                    let (at, follow) =
                        stand_direction(self.stand, self.stand_follow, heading, face, turn);
                    self.stand = Some(at);
                    self.stand_follow = follow;
                    // Coming to a stop (after a step, or after the aim) the game still has to
                    // see the ped as strafing: a ped that slides to a side and no longer
                    // strafes turns to where it slides, whatever its body is held to (0.8.9:
                    // 69 degrees away for two seconds after the aim). Once it stands, the
                    // body's direction is enough.
                    let how = if stopping {
                        method
                    } else {
                        sidestep::Method::BODY
                    };
                    // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                    unsafe { sidestep::apply(how, t.ped, now_us, Some(at)) };
                    standing = true;
                }
            }
        }
        if !side && !standing {
            // Under the player's aim the game has the body, at the head: when the aim ends with
            // the stick at rest, the body is held there at once, as after a step.
            self.stand = aiming.then_some(face);
            if aiming {
                self.side_us = now_us;
            }
            self.stand_follow = false;
            // The aim that ends into a walk ahead leaves the ped to the game at once, as a step
            // does.
            if (self.sidestepping || self.standing || (self.aimed && !aiming))
                && !sidestep::active()
            {
                sidestep::rest();
            }
            // While the player aims the game itself says "strafing": the mod says so too
            // (nothing changes), so that the answer does not drop to "no" for the calls between
            // the end of the aim and the hold above.
            if let (true, Some(method), Some(t)) = (aiming, cfg.sidestep, me) {
                // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                unsafe { sidestep::apply(method.only_strafing(), t.ped, now_us, None) };
            }
        }
        self.aimed = aiming && !side && !standing;
        self.sidestepping = side;
        self.standing = standing;
        HOLD.store(
            if side {
                1
            } else if standing {
                2
            } else {
                0
            },
            Ordering::Release,
        );
        // Field of view: the headset's vertical fov when it publishes one.
        let fov = match pose {
            Some(p) if cfg.fov_from_headset && p.flags & FLAG_FOV != 0 => {
                let v = (p.fov_left[2] - p.fov_left[3]).to_degrees();
                if v.is_finite() {
                    v.clamp(MIN_FOV, MAX_FOV)
                } else {
                    cfg.fov
                }
            }
            _ => cfg.fov,
        };
        if (self.applied_fov - fov).abs() > 0.05 && cam.set_fov(fov).is_ok() {
            self.applied_fov = fov;
        }
        // For the host: what this call turned the camera with.
        let driven = pose.is_some() && head.is_some() && turned;
        self.game.turned(
            now_us / 1000,
            driven,
            self.link.last_seq,
            self.applied_fov,
            self.strafing,
        );
        if core::mem::take(&mut self.game.just_opened) {
            self.events |= EV_GAME_OPENED;
        }
    }

    /// The arms' goals for [`pose`]: where each controller is from the headset, put where it is
    /// from the camera on the ped. Without a headset that says where it and they are, the arms are
    /// left to the animation.
    fn reach(&mut self, now_us: u64, body_yaw: f32, body_pitch: f32, pose: Option<Pose>) {
        if !self.config.arms {
            return;
        }
        let Some(t) = self
            .target
            .filter(|t| viper_rt::engine::local_ped() == t.ped)
        else {
            return;
        };
        match arm_pause(
            t.on_foot,
            t.armed,
            self.follower.fallen(ARMS_FALL_STREAK),
            self.config.arms_in_vehicle,
            self.config.arms_on_fall,
        ) {
            ArmPause::Vehicle => {
                self.arm_paused[0] += 1;
                pose::set_goals(now_us, [None; 2], [None; 2]);
                return;
            }
            ArmPause::Fallen => {
                self.arm_paused[1] += 1;
                pose::set_goals(now_us, [None; 2], [None; 2]);
                return;
            }
            ArmPause::Active => {}
        }
        // SAFETY: inside the hook (or the timer); `t.ped` is the local player's ped right now.
        if let Some(line) = unsafe { pose::prepare(t.ped) } {
            self.arm_note = Some(line);
        }
        let hands = self.hands.read(now_us / 1000);
        if core::mem::take(&mut self.hands.just_opened) {
            self.arm_note.get_or_insert_with(|| {
                String::from("vr arms: shared hands block opened (host 0.3 or later)")
            });
        }
        let mut goals = [None; 2];
        let mut turns = [None; 2];
        // Where each fist (the controller's grip) is against the body and in the world, for the
        // punches: on foot with empty hands only (with a weapon the hands aim).
        let punching = self.config.fists && t.on_foot && !t.armed;
        let mut fist_at = [None; 2];
        if let (Some(h), Some(p), Some(eyes)) = (
            hands,
            pose.filter(|p| p.flags & FLAG_POSITION != 0),
            self.applied_off,
        ) {
            let cfg = self.config;
            // SAFETY: as above.
            let axes = unsafe { viper_rt::engine::basis(t.ped) };
            // SAFETY: as above.
            let origin = punching.then(|| unsafe { viper_rt::engine::position(t.ped) });
            let world = |v: [f32; 3]| headset_to_world(v, body_yaw, body_pitch, self.center_yaw);
            for (k, goal) in goals.iter_mut().enumerate() {
                let Some(at) = h.pos[k] else { continue };
                let grip = world([at[0] - p.pos[0], at[1] - p.pos[1], at[2] - p.pos[2]]);
                if let Some(o) = origin {
                    let [r, f, u] = axes;
                    fist_at[k] =
                        hand_goal(eyes, grip, axes).map(|b| (b, o + r * b.x + f * b.y + u * b.z));
                }
                // How the hand is turned, if the controller says: its fingers and its thumb's side.
                let turn = h.rot[k]
                    .filter(|_| cfg.hand_turn)
                    .and_then(|q| grip_directions(q, k == 1, cfg.hand_tune))
                    .map(|(a, t)| (world(a), world(t)));
                *goal = hand_goal(
                    eyes,
                    wrist_from_grip(grip, turn, k == 1, cfg.hand_back, cfg.hand_depth),
                    axes,
                );
                self.arm_goals[k] += u32::from(goal.is_some());
                let [r, f, u] = axes;
                turns[k] = goal.and(turn).map(|(a, t)| {
                    (
                        Vec3::new(a.dot(r), a.dot(f), a.dot(u)),
                        Vec3::new(t.dot(r), t.dot(f), t.dot(u)),
                    )
                });
            }
        }
        if self.config.fists {
            for (k, at) in fist_at.into_iter().enumerate() {
                self.fists.sample(now_us, k, at, self.config.fist_speed);
            }
        }
        pose::set_goals(now_us, goals, turns);
    }

    /// The ped the camera rides on (from the timer). A new one, or a camera attached anew with the
    /// fixed offset, is attached again on the next call.
    fn set_target(&mut self, t: Option<Target>) {
        if self.target != t {
            if self.target.map(|o| o.ped) != t.map(|n| n.ped) {
                self.cam_off = None;
                self.last_head = None;
            }
            self.target = t;
            self.applied_off = None;
        }
    }

    /// Moves the camera to the head (eased), when the head can be read; else to the fixed offset.
    fn follow_head(&mut self, cam: Camera, now_us: u64) {
        let Some(t) = self.target else { return };
        let cfg = self.config;
        // Placed in the world every call (on foot), or attached anew at a new offset.
        let place = t.on_foot && cfg.head_move == HeadMove::Coord;
        // In a vehicle the camera stays attached (a ped placed in the world every call lags a fast
        // vehicle), attached anew only when the head has moved well away, and at most once every
        // VEHICLE_REATTACH_US: the seat's posture (leaning over a bike's bars) holds still, and
        // each new attachment smears one picture.
        let rare = !place && cfg.head_move != HeadMove::Attach;
        if viper_rt::engine::local_ped() != t.ped || !(cfg.follow_head || place) {
            return;
        }
        self.follower.with_root = cfg.head_root;
        let (read, news) = if cfg.follow_head {
            // SAFETY: inside the hook; `t.ped` is the local player's ped right now (checked above).
            unsafe { self.follower.read(t.ped) }
        } else {
            (head::Read::Failed(String::from("off")), None)
        };
        let f = &self.follower;
        let source = || f.bones.as_ref().map_or(String::new(), |b| b.source.clone());
        let last = || head_line(f);
        match news {
            Some(true) => {
                self.note = Some(alloc::format!(
                    "vr head: found ({}); the camera rides on the head now | {}",
                    source(),
                    last()
                ))
            }
            Some(false) => {
                self.note = Some(alloc::format!(
                    "vr head: no longer reads as a body standing up: back to the fixed offset | {}",
                    last()
                ))
            }
            None => {}
        }
        let head = match read {
            head::Read::Head(h) => {
                self.last_head = Some(h);
                Some(h)
            }
            // A short run of bad reads keeps the last good head.
            head::Read::Doubtful => {
                if !self.follower.trusted
                    && (self.note_at_us == 0
                        || now_us.saturating_sub(self.note_at_us) > HEAD_NOTE_US)
                {
                    self.note_at_us = now_us;
                    self.note = Some(alloc::format!(
                        "vr head: read, not trusted yet ({}) | {}",
                        source(),
                        last()
                    ));
                }
                if self.follower.trusted {
                    self.last_head
                } else {
                    None
                }
            }
            head::Read::Failed(why) => {
                if cfg.follow_head && self.follower.failure.as_ref() != Some(&why) {
                    self.note = Some(alloc::format!(
                        "vr head: {why}: the camera keeps the fixed offset"
                    ));
                    self.follower.failure = Some(why);
                }
                None
            }
        };
        // The eyes go ahead of the head where the player looks, not where the body faces: running
        // to a side, or looking back with the stick, the head stays behind the camera.
        let ahead = match self.view_yaw {
            // SAFETY: `t.ped` is the live local player ped (checked above).
            Some(v) => eye_direction(v, unsafe { viper_rt::engine::heading(t.ped) }),
            None => Vec3::new(0.0, 1.0, 0.0),
        };
        let (eye_forward, eye_up) = cfg.eye_offset_for(t.on_foot);
        let goal = match head {
            Some(h) => {
                let g = h + ahead * eye_forward + Vec3::new(0.0, 0.0, eye_up);
                Vec3::new(
                    g.x.clamp(-0.5, 0.5),
                    g.y.clamp(-0.5, 0.9),
                    g.z.clamp(-0.2, 1.2),
                )
            }
            None => t.base,
        };
        let dt = if self.follow_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.follow_us) as f32 / 1_000_000.0).min(MAX_DT)
        };
        self.follow_us = now_us;
        let ease = if cfg.head_smooth <= 0.0 {
            1.0
        } else {
            1.0 - libm::expf(-dt / cfg.head_smooth)
        };
        let off = match self.cam_off {
            Some(c) if !rare => c + (goal - c) * ease,
            _ => goal,
        };
        self.cam_off = Some(off);
        if !off.is_finite() {
            return;
        }
        let mut off = off;
        if t.on_foot {
            // SAFETY: `t.ped` is the live local player ped (checked above).
            let (at, [r, f, u], vel) = unsafe {
                (
                    viper_rt::engine::position(t.ped),
                    viper_rt::engine::basis(t.ped),
                    viper_rt::engine::velocity(t.ped),
                )
            };
            let frame = {
                // SAFETY: GET_FRAME_TIME takes no arguments and returns an f32.
                let s = unsafe { raw::call(&cmd::GET_FRAME_TIME, &Args::new(), 1) }.f32();
                if s.is_finite() {
                    s.clamp(0.0, 0.1)
                } else {
                    0.0
                }
            };
            let vel = vel
                .filter(|v| v.is_finite() && v.length() < 50.0)
                .unwrap_or(Vec3::new(0.0, 0.0, 0.0));
            let speed = vel.length();
            // Attached (not placed): a bit further ahead while running, where the head leans.
            if !place && speed > MOVING_SPEED {
                off.y += cfg.run_forward;
            }
            let eyes = at + r * off.x + f * off.y + u * off.z;
            let mut lead_frames = self.lead.unwrap_or(cfg.lead_frames);
            if speed > MOVING_SPEED && (cfg.diag || cfg.auto_lead) {
                // Where the game drew the camera last, against where the eyes are now and where
                // this mod last put it (placed: the world point; attached: the offset on the ped now).
                // SAFETY: GET_FINAL_RENDERED_CAM_COORD takes no arguments and returns a Vec3.
                let drawn =
                    unsafe { raw::call(&cmd::GET_FINAL_RENDERED_CAM_COORD, &Args::new(), 2) }
                        .vec3();
                let dir = vel * (1.0 / speed);
                let along = |v: Vec3| v.x * dir.x + v.y * dir.y + v.z * dir.z;
                let ahead = along(drawn - eyes);
                if drawn.is_finite() && ahead.abs() < 3.0 {
                    self.mv.note(speed, frame, ahead);
                    if place && cfg.auto_lead && !self.lead_fixed && frame > 0.0 {
                        lead_frames = next_lead(lead_frames, ahead, speed * frame);
                    }
                    let put = if place {
                        self.last_world
                    } else {
                        self.applied_off.map(|o| at + r * o.x + f * o.y + u * o.z)
                    };
                    if let Some(w) = put {
                        let d = along(drawn - w);
                        if d.abs() < 3.0 {
                            self.mv.dn += 1;
                            self.mv.dset += d;
                        }
                    }
                }
                if let Some((pa, pt)) = self.prev_at {
                    let dt = now_us.saturating_sub(pt) as f32 / 1_000_000.0;
                    if (0.005..0.2).contains(&dt) {
                        let r = along(at - pa) / (speed * dt);
                        if r.is_finite() && r.abs() < 5.0 {
                            self.mv.vn += 1;
                            self.mv.vchk += r;
                        }
                    }
                }
            }
            self.prev_at = Some((at, now_us));
            if place {
                self.lead = Some(lead_frames);
                let lead = vel * (frame * lead_frames);
                let world = eyes + lead;
                if !world.is_finite() {
                    return;
                }
                self.last_world = Some(world);
                let mut a = Args::new();
                a.i32(cam.id()).vec3(world).bool(false);
                // SAFETY: SET_CAM_COORD is `(i32 cam, Vec3, bool)`; inside the hook with VR live.
                unsafe { raw::call(&cmd::SET_CAM_COORD, &a, 0) };
                self.applied_off = Some(off);
                self.note_offset(off);
                return;
            }
        }
        if !should_reattach(
            self.applied_off,
            off,
            now_us.saturating_sub(self.attach_us),
            t.on_foot,
            rare,
        ) {
            return;
        }
        self.attach_us = now_us;
        let mut a = Args::new();
        a.i32(cam.id()).handle(t.handle).vec3(off).bool(true);
        // SAFETY: ATTACH_CAM_TO_ENTITY is `(i32 cam, Handle entity, Vec3 offset, bool relative)`;
        // called inside the hook with VR live (the camera was just turned, so it exists).
        unsafe { raw::call(&cmd::ATTACH_CAM_TO_ENTITY, &a, 0) };
        self.applied_off = Some(off);
        self.note_offset(off);
    }

    /// For the report: one more placing of the camera, at `off` from the ped.
    fn note_offset(&mut self, off: Vec3) {
        self.attaches += 1;
        let min = |a: Vec3, b: Vec3| Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z));
        let max = |a: Vec3, b: Vec3| Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z));
        self.off_range = Some(match self.off_range {
            Some((lo, hi)) => (min(lo, off), max(hi, off)),
            None => (off, off),
        });
    }

    /// One hook call (any thread), with the lock held. Returns the log lines owed.
    fn on_call(&mut self, now_us: u64, thread: u32) -> u8 {
        if !self.live {
            return 0;
        }
        let d = &mut self.diag;
        if d.nthreads < MAX_THREADS && !d.threads[..d.nthreads].contains(&thread) {
            d.threads[d.nthreads] = thread;
            d.nthreads += 1;
        }
        if thread == d.home_thread {
            d.home_calls += 1;
        }
        if !self.config.every_call {
            // The timer turns the camera (as before): only count the calls.
            self.diag.calls.note(now_us, None);
            return 0;
        }
        let gp = gameplay_rotation();
        let diag = self.config.diag;
        if diag {
            // One more command per call, only for the report: calls in the same game frame.
            let game_ms = game_timer();
            let d = &mut self.diag;
            match d.last_game_ms {
                Some(prev) if prev == game_ms => d.same_frame += 1,
                Some(prev) => {
                    d.new_frames += 1;
                    d.game_ms += u64::from(game_ms.wrapping_sub(prev));
                }
                None => {}
            }
            d.last_game_ms = Some(game_ms);
        }
        // Counted with or without the report: the timer's safety net reads the last call's time.
        self.diag.calls.note(now_us, Some(gp));
        self.update(now_us, gp);
        if diag {
            let cost = viper_rt::sys::now_us().saturating_sub(now_us);
            self.diag.cost_sum_us += cost;
            self.diag.cost_max_us = self.diag.cost_max_us.max(cost);
        }
        core::mem::take(&mut self.events)
    }

    /// One run of VIper's timer (home thread), with the lock held: the report when due, and the
    /// log lines owed.
    fn on_timer(&mut self, now_us: u64, thread: u32, gp: Rotation) -> (Option<String>, u8) {
        self.diag.home_thread = thread;
        self.diag.timer.note(now_us, Some(gp));
        // The timer turns the camera when `every_call` is off, and as a safety net when no hook
        // call did lately (none would if `register!` stopped evaluating its argument per call).
        if !self.config.every_call || now_us.saturating_sub(self.diag.calls.last_us) > FALLBACK_US {
            self.diag.timer_writes += 1;
            self.update(now_us, gp);
        }
        (
            self.report(now_us, false),
            core::mem::take(&mut self.events),
        )
    }

    /// The rate report, once every [`DIAG_US`] (then a new window); with `last` (VR being turned
    /// off), now, for the window so far if it is at least [`DIAG_FINAL_MIN_US`] long.
    fn report(&mut self, now_us: u64, last: bool) -> Option<String> {
        let span = now_us.saturating_sub(self.diag.since_us);
        if !self.config.diag || span < if last { DIAG_FINAL_MIN_US } else { DIAG_US } {
            return None;
        }
        let secs = span as f32 / 1_000_000.0;
        let moving = alloc::format!(
            "{} lead {:.2} frames",
            self.mv.describe(),
            self.lead.unwrap_or(self.config.lead_frames)
        );
        let d = &self.diag;
        let ms_per_frame = if d.new_frames > 0 {
            d.game_ms as f32 / d.new_frames as f32
        } else {
            0.0
        };
        let cost_avg = d.cost_sum_us.checked_div(u64::from(d.calls.n)).unwrap_or(0);
        let head = match self.head_kind {
            2 => "headset",
            1 => "simulated",
            _ => "none",
        };
        let line = alloc::format!(
            "vr diag {secs:.1}s{} rotation_by={} | calls {} threads={} on_home={} skipped={} same_frame={} game_ms/frame={ms_per_frame:.1} cost_us avg/max={cost_avg}/{} gone={} | timer {} timer_writes={} | head={head} | follow {}/{} read well, {}; camera offset {} times, x/y/z {} | {} | last {}",
            if last { " (vr off)" } else { "" },
            if self.config.every_call { "every_call" } else { "timer" },
            d.calls.describe(secs),
            d.nthreads,
            d.home_calls,
            SKIPPED.swap(0, Ordering::Relaxed),
            d.same_frame,
            d.cost_max_us,
            d.gone,
            d.timer.describe(secs),
            d.timer_writes,
            self.follower.good,
            self.follower.samples,
            if self.follower.trusted { "trusted" } else { "not trusted" },
            self.attaches,
            self.off_range.map_or(String::from("-"), |(lo, hi)| alloc::format!(
                "{:.2}..{:.2}/{:.2}..{:.2}/{:.2}..{:.2}",
                lo.x, hi.x, lo.y, hi.y, lo.z, hi.z
            )),
            moving,
            head_line(&self.follower),
        );
        self.diag.next_window(now_us);
        self.off_range = None;
        self.attaches = 0;
        self.mv = Moving::NONE;
        Some(line)
    }
}

/// The pistol the tests draw (Ctrl+Num9): the player's first one, a Girardi ES9.
const TEST_PISTOL: viper::Weapon = viper::Weapon::from_hash(0x362C_337E);

/// The gameplay camera's rotation (radians), from its command: what `Game::gameplay_camera` reads,
/// without a `Game` (and without its position and fov, which aren't used).
fn gameplay_rotation() -> Rotation {
    let mut a = Args::new();
    a.u32(ROT_ORDER);
    // SAFETY: GET_GAMEPLAY_CAM_ROT is `(i32 order) -> Vec3` (two result slots); called inside the
    // hook, after VIper set the mod up (from the timer, or with LIVE set).
    let v = unsafe { raw::call(&cmd::GET_GAMEPLAY_CAM_ROT, &a, 2) }.vec3();
    Rotation {
        pitch: v.x,
        roll: v.y,
        yaw: v.z,
    }
}

/// The movement stick as the game reads it now (`viper::controls::value` without a `Game`):
/// left/right (-1 to 1) and ahead/back (-1 ahead to 1 back).
fn stick_now() -> (f32, f32) {
    (
        control_now(viper::controls::MOVE_LR),
        control_now(viper::controls::MOVE_UD),
    )
}

/// One of the game's inputs as it reads it now (`viper::controls::value` without a `Game`).
fn control_now(c: viper::controls::Control) -> f32 {
    let mut a = Args::new();
    a.i32(0).u32(c.hash());
    // SAFETY: GET_CONTROL_NORMAL is `(i32 pad, u32 control) -> f32`; called inside the hook, with
    // LIVE set. It only reads the game's last input update.
    unsafe { raw::call(&cmd::GET_CONTROL_NORMAL, &a, 1) }.f32()
}

/// Milliseconds of game time (`viper::commands::game_timer` without a `Game`). It moves once per
/// game frame, so two hook calls that read the same value ran in the same frame.
fn game_timer() -> u32 {
    // SAFETY: GET_GAME_TIMER is `() -> i32`; called inside the hook, after VIper set the mod up
    // (from an action or the timer, or with LIVE set).
    unsafe { raw::call(&cmd::GET_GAME_TIMER, &Args::new(), 1) }.u32()
}

// --- The dot where the bullet will hit (0.9.16 to 0.9.20) -------------------------------------
//
// 0.9.16 to 0.9.18 tried the game's particle effects for it: none shows as a dot (0.9.18's
// captures: from the eyes, nothing at all). Since 0.9.19 the dot is a small picture made here
// (`Game::create_texture`) that the game's own UI shows (`Game::show_image`) where the place the
// gun's line meets is on screen, worked out from the view the last frame was drawn from. The
// headset shows the game's picture, so the dot is in it too.

/// The ids of the dot's two images on screen: the dot, and the mark on the muzzle (hands test).
const DOT_IMAGE: u32 = 0x5644_0001;
/// The side of the dot's picture (pixels) and of the dot on the UI's 1920 x 1080 screen at size 1.
const DOT_PX: u32 = 32;
const DOT_SIDE: f32 = 14.0;
/// The UI's own pixels for one of the 1920 x 1080 used here: this game's UI is 3840 x 2160
/// whatever the window's size (0.9.19's captures: everything at half the place and half the size).
const DOT_UI: f32 = 2.0;
/// The sizes Shift+NumMenos goes through (times `aim_dot_scale`).
const DOT_SIZES: [f32; 4] = [1.0, 1.6, 2.5, 0.6];
/// Whether the dot is on (the setting `aim_dot`, then Ctrl+Num0).
static DOT_ON: AtomicBool = AtomicBool::new(true);
/// Which of [`DOT_SIZES`] the dot has (Shift+NumMenos adds one).
static DOT_PICK: AtomicU32 = AtomicU32::new(0);
static DOT_SCALE: AtomicU32 = AtomicU32::new(0x3F80_0000);
static DOT_FAR: AtomicU32 = AtomicU32::new(0x437A_0000);
/// Whether the dot's task runs.
static DOT_TASK: AtomicBool = AtomicBool::new(false);
/// Where the two images are on screen now (0: not shown; see [`dot_pack`]).
static DOT_SHOWN: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Counts for the log: runs with a gun line, lines that met something, runs with the dot on
/// screen, the last distance (bits of an f32, metres).
static DOT_RUNS: AtomicU32 = AtomicU32::new(0);
static DOT_HITS: AtomicU32 = AtomicU32::new(0);
static DOT_DRAWN: AtomicU32 = AtomicU32::new(0);
static DOT_LAST_M: AtomicU32 = AtomicU32::new(0);

/// One of the dot's pictures: asked of the game, then ready (its dictionary and name hash).
#[derive(Default)]
struct DotPicture {
    asked: Option<(viper::textures::RuntimeTexture, u32)>,
    ready: Option<(viper::textures::TextureDict, u32)>,
    failed: bool,
}

/// Starts the dot's task (once per copy of the mod): it runs at every hook call from then on.
fn start_dot(g: &Game<'_>) {
    if DOT_TASK.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut pictures = [DotPicture::default(), DotPicture::default()];
    let _ = g.every(1, move |g| dot_tick(g, &mut pictures));
    viper::log!("vr dot: task started");
}

/// The dot's picture: a disc of `rgb` with a dark rim, clear around it (RGBA, rows top down).
fn dot_pixels(rgb: [u8; 3]) -> alloc::vec::Vec<u8> {
    let mut px = alloc::vec::Vec::with_capacity((DOT_PX * DOT_PX * 4) as usize);
    let mid = (DOT_PX as f32 - 1.0) * 0.5;
    for y in 0..DOT_PX {
        for x in 0..DOT_PX {
            let (dx, dy) = (x as f32 - mid, y as f32 - mid);
            let r = libm::sqrtf(dx * dx + dy * dy);
            px.extend_from_slice(&if r <= 10.5 {
                [rgb[0], rgb[1], rgb[2], 255]
            } else if r <= 14.5 {
                [0, 0, 0, 220]
            } else {
                [0, 0, 0, 0]
            });
        }
    }
    px
}

/// The picture `which` (0 the red dot, 1 the green mark) once the game has made it.
fn dot_picture(
    g: &Game<'_>,
    p: &mut DotPicture,
    which: usize,
) -> Option<(viper::textures::TextureDict, u32)> {
    if p.ready.is_some() || p.failed {
        return p.ready;
    }
    let Some((tex, hash)) = p.asked else {
        // A name of its own per copy of the mod: the one before may still be loaded.
        let name = alloc::format!("viper_vr_dot{which}_{:x}", game_timer());
        match g.create_texture(
            &name,
            DOT_PX,
            DOT_PX,
            &dot_pixels([[255, 30, 20], [40, 255, 60]][which]),
        ) {
            Ok(tex) => p.asked = Some((tex, viper::textures::hash(&name))),
            Err(e) => {
                p.failed = true;
                viper::log!("vr dot: picture {which}: the game did not take it: {e}");
            }
        }
        return None;
    };
    if tex.failed(g) {
        p.failed = true;
        viper::log!("vr dot: picture {which}: the game could not make it");
    } else if let Some(dict) = tex.dict(g) {
        p.ready = Some((dict, hash));
        viper::log!("vr dot: picture {which} ready");
    }
    p.ready
}

/// The axes right, forward, up of a view turned by `r` (yaw first, then pitch, then roll: what
/// `rotation_of` reads back).
fn dot_axes(r: Rotation) -> [Vec3; 3] {
    let fwd = viper_rt::math::look_direction(r);
    let right0 = Vec3::new(libm::cosf(r.yaw), libm::sinf(r.yaw), 0.0);
    let up0 = Vec3::new(
        right0.y * fwd.z - right0.z * fwd.y,
        right0.z * fwd.x - right0.x * fwd.z,
        right0.x * fwd.y - right0.y * fwd.x,
    );
    let (s, c) = (libm::sinf(r.roll), libm::cosf(r.roll));
    [right0 * c - up0 * s, fwd, up0 * c + right0 * s]
}

/// Where a place of the world is on the UI's 1920 x 1080 screen, seen from `view` (its fov is the
/// vertical one, degrees; the picture is 16:9). `None` behind the eyes or outside the picture.
fn dot_screen(view: &viper::CameraView, place: Vec3) -> Option<(f32, f32)> {
    let [right, fwd, up] = dot_axes(view.rotation);
    let d = place - view.position;
    let depth = d.dot(fwd);
    let t = libm::tanf(view.fov.to_radians() * 0.5);
    let seen = depth > 0.2 && t > 0.01 && t < 50.0;
    if !seen {
        return None;
    }
    let (x, y) = (
        d.dot(right) / (depth * t * (16.0 / 9.0)),
        d.dot(up) / (depth * t),
    );
    (x.abs() <= 1.0 && y.abs() <= 1.0).then_some((960.0 + 960.0 * x, 540.0 - 540.0 * y))
}

/// An image's place and side as one number (never 0), to tell when it moved.
fn dot_pack(x: f32, y: f32, side: f32) -> u64 {
    (1 << 63) | ((x as u64 & 0xFFFF) << 32) | ((y as u64 & 0xFFFF) << 16) | (side as u64 & 0xFFFF)
}

/// Puts image `which` with its middle at `at` (whole pixels), or takes it away (`None`).
fn dot_put(g: &Game<'_>, p: &mut DotPicture, which: usize, at: Option<(f32, f32)>, side: f32) {
    let shown = &DOT_SHOWN[which];
    let Some(((x, y), (dict, hash))) = at.zip(dot_picture(g, p, which)) else {
        if shown.swap(0, Ordering::Relaxed) != 0 {
            g.hide_image(DOT_IMAGE + which as u32);
        }
        return;
    };
    let (x, y) = (libm::roundf(x), libm::roundf(y));
    let pack = dot_pack(x, y, side);
    if shown.swap(pack, Ordering::Relaxed) != pack {
        let rect = viper::textures::ImageRect {
            x: (x - side * 0.5) * DOT_UI,
            y: (y - side * 0.5) * DOT_UI,
            width: side * DOT_UI,
            height: side * DOT_UI,
        };
        if let Err(e) = g.show_image(DOT_IMAGE + which as u32, dict, hash, rect) {
            viper::log!("vr dot: image {which} not shown: {e}");
        }
    }
}

/// Takes the dot's images off the screen (the dot off, no gun line, the arms no longer posed).
fn dot_hide(g: &Game<'_>) {
    for (which, shown) in DOT_SHOWN.iter().enumerate() {
        if shown.swap(0, Ordering::Relaxed) != 0 {
            g.hide_image(DOT_IMAGE + which as u32);
        }
    }
}

/// The dot's side on screen now (UI pixels).
fn dot_side() -> f32 {
    let pick = DOT_PICK.load(Ordering::Relaxed) as usize % DOT_SIZES.len();
    (DOT_SIDE * DOT_SIZES[pick] * f32::from_bits(DOT_SCALE.load(Ordering::Relaxed)))
        .clamp(2.0, 400.0)
}

/// Ctrl+Num0: the dot on or off.
fn dot_switch(g: &Game<'_>) -> Result<()> {
    let on = !DOT_ON.load(Ordering::Relaxed);
    DOT_ON.store(on, Ordering::Relaxed);
    start_dot(g);
    if !on {
        dot_hide(g);
    }
    viper::log!(
        "vr dot: {} from now | {}",
        if on { "on" } else { "off" },
        dot_note()
    );
    g.notify(if on {
        "VR: punto de impacto ON"
    } else {
        "VR: punto de impacto OFF"
    })
}

/// Shift+NumMenos: the dot's next size (and the dot on).
fn dot_next(g: &Game<'_>) -> Result<()> {
    DOT_PICK.store(
        (DOT_PICK.load(Ordering::Relaxed) + 1) % DOT_SIZES.len() as u32,
        Ordering::Relaxed,
    );
    DOT_ON.store(true, Ordering::Relaxed);
    start_dot(g);
    viper::log!(
        "vr dot: side {:.0} of the screen's 1920 from now | {}",
        dot_side(),
        dot_note()
    );
    g.notify(&alloc::format!(
        "VR: punto de impacto: medida {:.0}",
        dot_side()
    ))
}

/// For the log: what the dot did so far.
fn dot_note() -> String {
    let at = |n: u64| {
        if n == 0 {
            String::from("not shown")
        } else {
            alloc::format!("at [{}, {}]", (n >> 32) & 0xFFFF, (n >> 16) & 0xFFFF)
        }
    };
    alloc::format!(
        "dot: {}, side {:.0}, {} runs with a gun line, {} lines met something, {} runs with the dot on screen, last {:.2} m ahead, dot {}, muzzle mark {}",
        if DOT_ON.load(Ordering::Relaxed) { "on" } else { "off" },
        dot_side(),
        DOT_RUNS.load(Ordering::Relaxed),
        DOT_HITS.load(Ordering::Relaxed),
        DOT_DRAWN.load(Ordering::Relaxed),
        f32::from_bits(DOT_LAST_M.load(Ordering::Relaxed)),
        at(DOT_SHOWN[0].load(Ordering::Relaxed)),
        at(DOT_SHOWN[1].load(Ordering::Relaxed))
    )
}

/// One run of the dot: with a gun in the hands posed here, the dot where the first thing the
/// gun's line meets is on screen (the end of the line while it meets nothing). In the hands test
/// a second, green mark goes on the muzzle: it shows in the captures whether the places on screen
/// are worked out right.
fn dot_tick(g: &Game<'_>, pictures: &mut [DotPicture; 2]) -> Result<Flow> {
    let Some(l) = pose::gun_line().filter(|_| DOT_ON.load(Ordering::Relaxed) && pose::hand_aim())
    else {
        dot_hide(g);
        return Ok(Flow::Continue);
    };
    let runs = DOT_RUNS.fetch_add(1, Ordering::Relaxed);
    let far = f32::from_bits(DOT_FAR.load(Ordering::Relaxed));
    let me = g.player().ok().map(|p| p.entity());
    let hits = viper::query::Hits::MAP
        | viper::query::Hits::VEHICLES
        | viper::query::Hits::PEDS
        | viper::query::Hits::OBJECTS;
    let ahead = match g.raycast(
        l.start + l.dir * 0.3,
        l.start + l.dir * far,
        hits,
        me.as_ref(),
    ) {
        Ok(Some(hit)) => {
            DOT_HITS.fetch_add(1, Ordering::Relaxed);
            (hit.position - l.start).length().clamp(0.3, far)
        }
        _ => far,
    };
    DOT_LAST_M.store(ahead.to_bits(), Ordering::Relaxed);
    let view = g.rendered_camera();
    let side = dot_side();
    let [dot, mark] = pictures;
    let at = dot_screen(&view, l.start + l.dir * ahead);
    dot_put(g, dot, 0, at, side);
    let test = pose::mode() == pose::SIM;
    dot_put(
        g,
        mark,
        1,
        dot_screen(&view, l.start).filter(|_| test),
        libm::roundf(side * 0.6).max(2.0),
    );
    if at.is_some() {
        DOT_DRAWN.fetch_add(1, Ordering::Relaxed);
    }
    if runs.is_multiple_of(60) {
        viper::log!(
            "vr dot: fov {:.1}, eyes [{:.2}, {:.2}, {:.2}], muzzle [{:.2}, {:.2}, {:.2}] | {}",
            view.fov,
            view.position.x,
            view.position.y,
            view.position.z,
            l.start.x,
            l.start.y,
            l.start.z,
            dot_note()
        );
    }
    Ok(Flow::Continue)
}

/// [`FRAME`] could not be taken in time (a hook call that holds it is stuck): nothing changed. Says
/// so on screen, as the other refusals do (VIper's own text for `Error::Busy` blames another mod).
fn busy(g: &Game<'_>) -> Error {
    let _ = g.notify("VR: ocupado, pulsa otra vez");
    Error::Refused("la camara VR estaba ocupada; nada ha cambiado")
}

/// Runs on every call of VIper's hook entry (see `register!` above), on whatever worker thread the
/// game ran the cheat-input job, before VIper's dispatcher. Never waits: while the home thread
/// holds [`FRAME`], this call is skipped (counted in the report).
fn on_hook_call() {
    // The first hook call of a copy comes before VIper's dispatcher has put the link in, and
    // everything below (the clock first of all) goes through the link.
    if !viper_rt::link::is_linked() {
        return;
    }
    let now_us = viper_rt::sys::now_us();
    probe::tick(now_us);
    for line in force::tick(now_us, force_sample) {
        viper::log!("{line}");
    }
    for line in sidestep::tick(now_us, sidestep_sample) {
        viper::log!("{line}");
    }
    if let Some(line) = pose::shot_line() {
        viper::log!("{line}");
    }
    // The sleeve's diagnosis: the arms' gap to the game's own, four times a second.
    if pose::gap_on() {
        let at = GAP_REPORT_US.load(Ordering::Relaxed);
        if now_us >= at
            && GAP_REPORT_US
                .compare_exchange(at, now_us + 250_000, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            if let Some(note) = pose::gap_note(now_us) {
                viper::log!("vr gap: {note}");
            }
        }
    }
    if pose::mode() == pose::SIM {
        // SAFETY: inside the hook; the local player's ped right now.
        if let Some(line) = unsafe { pose::prepare(viper_rt::engine::local_ped()) } {
            viper::log!("{line}");
        }
        // The counts once, a few seconds into the test (0.9.6's never reached the log: the game
        // closed before the test went off).
        let at = ARM_REPORT_US.load(Ordering::Relaxed);
        if at != 0
            && now_us >= at
            && ARM_REPORT_US
                .compare_exchange(at, 0, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            viper::log!("vr arms: 5 s into the test | {}", pose::describe());
        }
    }
    if !LIVE.load(Ordering::Acquire) {
        return;
    }
    let now_us = viper_rt::sys::now_us();
    let thread = viper_rt::sys::thread_id();
    match FRAME.try_with(thread, |f| f.on_call(now_us, thread)) {
        Some(events) => log_events(events),
        None => {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

// --- Registration and actions ----------------------------------------------------------------------

#[cfg_attr(test, allow(dead_code))]
fn register(m: &mut Mod) {
    m.author("Axel")
        .description("VR: camara en primera persona que sigue la cabeza (Numpad0)");
    let config = Config::from_mod(m);
    // The settings in effect (viper.toml's `[mod]` wins over viper_vr.toml; a value that doesn't
    // read is the default), so a test log says what was tested.
    viper::log!(
        "vr: settings fov={} fov_from_headset={} mouse_pitch={} invert_roll={} foot={}/{} veh={}/{} near_clip={} veh_near_clip={} every_call={} diag={} hide_body={} hide_on_fall={} follow_head={} eye={}/{} veh_eye={}/{} head_smooth={} turn_body={} turn={}/{} head_move={} run_forward={} lead_frames={} auto_lead={} head_root={} arms={} arms_in_vehicle={} arms_on_fall={} fists={} fist={}/{}/{} strafe={} sidestep={} sidestep_armed={} hand_turn={} hand={}/{} hand_tune={}/{}/{} shoulder_follow={} clothes_follow={} arm_frame={} body_follow={} twin_follow={} arm_follow={} arm_model={} hand_aim={} hand_move={} aim_record={} aim_dot={} dot={}/{} arm_gap={}",
        config.fov,
        config.fov_from_headset,
        config.mouse_pitch,
        config.invert_roll,
        config.foot_height,
        config.foot_forward,
        config.veh_height,
        config.veh_forward,
        config.near_clip,
        config.veh_near_clip,
        config.every_call,
        config.diag,
        config.hide_body,
        config.hide_on_fall,
        config.follow_head,
        config.eye_forward,
        config.eye_up,
        config.veh_eye_forward,
        config.veh_eye_up,
        config.head_smooth,
        config.turn_body,
        config.turn_angle,
        config.turn_speed,
        match config.head_move {
            HeadMove::Attach => "attach",
            HeadMove::Coord => "coord",
            HeadMove::Rare => "raro",
        },
        config.run_forward,
        config.lead_frames,
        config.auto_lead,
        config.head_root,
        config.arms,
        config.arms_in_vehicle,
        config.arms_on_fall,
        config.fists,
        config.fist_speed,
        config.fist_damage,
        config.fist_push,
        config.strafe,
        config.sidestep.map_or_else(|| String::from("off"), sidestep::Method::name),
        config.sidestep_armed,
        config.hand_turn,
        config.hand_back,
        config.hand_depth,
        config.hand_tune[0],
        config.hand_tune[1],
        config.hand_tune[2],
        config.shoulder_follow,
        config.clothes_follow,
        config.arm_frame,
        config.body_follow,
        config.twin_follow,
        config.arm_follow,
        config.arm_model.map_or("off", model_word),
        config.hand_aim,
        config.hand_move,
        ["off", "watch", "fake"][config.aim_record.unwrap_or(0).min(2) as usize],
        match config.aim_dot {
            None => String::from("off"),
            Some(0) => String::from("auto"),
            Some(h) => alloc::format!("{h:#x}"),
        },
        config.aim_dot_scale,
        config.aim_dot_far,
        config.arm_gap
    );
    DOT_ON.store(config.aim_dot.is_some(), Ordering::Relaxed);
    DOT_SCALE.store(config.aim_dot_scale.to_bits(), Ordering::Relaxed);
    DOT_FAR.store(config.aim_dot_far.to_bits(), Ordering::Relaxed);
    pose::set_shoulder_follow(config.shoulder_follow);
    pose::set_clothes_follow(config.clothes_follow);
    pose::set_frame_write(config.arm_frame);
    pose::set_body_follow(config.body_follow);
    pose::set_twin_follow(config.twin_follow);
    pose::set_arm_follow(config.arm_follow);
    pose::set_gap(config.arm_gap);
    pose::set_model_mode(
        config.arm_model.unwrap_or(pose::MODEL_LEAVE),
        config.arm_model.is_some(),
    );
    pose::set_hand_aim(config.hand_aim);
    pose::set_hand_move(config.hand_move);
    pose::set_record_mode(config.aim_record.unwrap_or(0));
    if let Some(raw) = m.setting("sidestep") {
        let word = raw.trim().trim_matches('"').to_ascii_lowercase();
        if config.sidestep.is_none() && !matches!(word.as_str(), "" | "off" | "no" | "false" | "0")
        {
            viper::log!("vr: sidestep = '{word}' not understood (words joined by +, as in property+body): off");
        }
    }
    let _ = FRAME.with(|f| f.config = config);
    let shared: Shared = Rc::new(RefCell::new(State {
        config,
        enabled: false,
        paused_for_cutscene: false,
        cam: None,
        tick: None,
        attached: None,
        hidden: None,
        seen_on_screen: false,
        ever_seen: false,
        rendered_at: 0,
        refused_at: None,
        pending_off: false,
        turning: false,
        turn_us: 0,
        turns: 0,
    }));

    let s = shared.clone();
    m.action("toggle", Key::Numpad0, move |g| toggle(g, &s));
    m.action("recenter", Key::Numpad5, |g| {
        FRAME
            .with(|f| f.want_recenter = true)
            .ok_or_else(|| busy(g))?;
        g.notify("VR: recentrado")
    });
    m.action("simulate", Chord::new(Key::Numpad5).ctrl(), |g| {
        let on = FRAME
            .with(|f| {
                f.simulate = !f.simulate;
                f.sim = [0.0; 3];
                f.want_recenter = true;
                f.simulate
            })
            .ok_or_else(|| busy(g))?;
        viper::log!("vr: simulated head {}", if on { "on" } else { "off" });
        g.notify(if on {
            "VR: cabeza simulada ON (Num 4/6 girar, 8/2 arriba/abajo, 7/9 inclinar)"
        } else {
            "VR: cabeza simulada OFF"
        })
    });

    // Tests without anyone at the controls: the player runs (Ctrl+Num1) or sprints (Ctrl+Num3)
    // 25 m towards where the camera looks, and Ctrl+Num2 stops it.
    m.action("test_run", Chord::new(Key::Numpad1).ctrl(), |g| {
        test_run(g, viper::Gait::Run)
    });
    m.action("test_sprint", Chord::new(Key::Numpad3).ctrl(), |g| {
        test_run(g, viper::Gait::Sprint)
    });
    // The lead by hand (auto_lead then leaves it alone): the report of the runs so far goes to
    // the log first, so each lead gets its own numbers.
    m.action("lead_less", Chord::new(Key::NumpadSubtract).ctrl(), |g| {
        set_lead(g, -1.0)
    });
    m.action("lead_more", Chord::new(Key::NumpadAdd).ctrl(), |g| {
        set_lead(g, 1.0)
    });
    // A test of the arms without a headset (see pose.rs): both hands circle, at the sides and
    // in front of the chest. On/off; the counts go to the log each time.
    m.action("arm_test", Chord::new(Key::NumpadMultiply).ctrl(), |g| {
        if pose::mode() == pose::SIM {
            viper::log!("vr arms: test off | {}", pose::describe());
            ARM_REPORT_US.store(0, Ordering::Relaxed);
            pose::set_mode(pose::OFF);
            if !LIVE.load(Ordering::Acquire) {
                dot_hide(g);
                pose::unload();
            }
            return g.notify("VR: prueba de brazos OFF");
        }
        // SAFETY: on the home thread; patches the game's pose function the first time.
        match unsafe { pose::start() } {
            Ok(how) => {
                pose::reset_counts();
                pose::set_mode(pose::SIM);
                ARM_REPORT_US.store(viper_rt::sys::now_us() + 5_000_000, Ordering::Relaxed);
                viper::log!("vr arms: test on ({how})");
                // SAFETY: on the home thread; patches the game's model function the first time.
                viper::log!("vr arms: model detour: {}", unsafe { pose::start_model() });
                // SAFETY: on the home thread; patches the game's shot function the first time.
                viper::log!(
                    "vr aim: shot detour: {}; muzzle detour: {}",
                    unsafe { pose::start_vector() },
                    unsafe { pose::start_record() }
                );
                start_dot(g);
                g.notify("VR: prueba de brazos ON")
            }
            Err(e) => {
                viper::log!("vr arms: test not started: {e}");
                g.notify("VR: la prueba de brazos no ha podido empezar (mira el log)")
            }
        }
    });
    // Experiment: who writes and reads the right upper arm (hardware breakpoints, see watch.rs).
    // With the arms on (the test or the controllers), three presses: the arm's rotation in the
    // animation's frame; then its object entry in the skeleton's bones; then off. Each press
    // logs what the watch before it caught. Without the arms: the bone's local entry, on/off.
    m.action("bone_watch", Chord::new(Key::NumpadDivide).ctrl(), |g| {
        static STAGE: AtomicU32 = AtomicU32::new(0);
        const NAMES: [&str; 4] = ["", "the rotation in the frame", "the object entry", "the local entry"];
        let base = viper_rt::link::game_base();
        let was = STAGE.swap(0, Ordering::AcqRel);
        if was != 0 {
            // SAFETY: clears what `set(Some)` set.
            let r = unsafe { watch::set(None) };
            viper::log!("vr bone watch: {} off ({:?} threads) | {}", NAMES[was as usize], r, watch::report(base));
        }
        // SAFETY: the player's skeleton, on the home thread.
        let places = unsafe { pose::watch_places() };
        let next = match (was, places) {
            (0, Some((dof, _))) => Some((1, dof)),
            (1, Some((_, object))) => Some((2, object)),
            // SAFETY: the local player's ped, on the home thread.
            (0, None) => match unsafe { head::upper_arm_addr(viper_rt::engine::local_ped()) } {
                Ok(a) => Some((3, a)),
                Err(e) => {
                    viper::log!("vr bone watch: not started: {e}");
                    None
                }
            },
            _ => None,
        };
        let Some((stage, at)) = next else { return g.notify("VR: vigilancia del hueso OFF") };
        // SAFETY: an experiment the player starts; see watch.rs.
        let r = unsafe { watch::set(Some(at)) };
        if r.is_ok() {
            STAGE.store(stage, Ordering::Release);
        }
        viper::log!("vr bone watch: {} on at {at:#x} ({:?} threads), game base {base:#x}, this mod's code near {:#x}", NAMES[stage as usize], r, pose::watch_places as *const () as usize);
        g.notify("VR: vigilancia del hueso ON")
    });
    // Experiment (Shift+Num/): which code writes and reads the bytes that follow the aim only
    // with a weapon (probe.rs, Ctrl+Num4 first)? Each press stops the watch on the field before
    // (its writers and readers go to the log as game RVAs) and starts it on the next field, from
    // `watch_fields` (names apart by commas, as the force sweep logs them) or else every field
    // the probe kept. The code that writes them decides "aiming"; somewhere near it the game
    // checks for a weapon.
    let watch_list: alloc::vec::Vec<String> = m
        .setting("watch_fields")
        .map(|v| {
            v.split(',')
                .map(|n| String::from(n.trim()))
                .filter(|n| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    m.action("aim_watch", Chord::new(Key::NumpadDivide).shift(), move |g| {
        static ON: AtomicBool = AtomicBool::new(false);
        static NEXT: AtomicU32 = AtomicU32::new(0);
        static CUR: AtomicU32 = AtomicU32::new(0);
        let base = viper_rt::link::game_base();
        if ON.swap(false, Ordering::AcqRel) {
            // SAFETY: clears what `set(Some)` set.
            let r = unsafe { watch::set(None) };
            viper::log!("vr aim watch: #{} off ({:?} threads) | {}", CUR.load(Ordering::Relaxed), r, watch::report(base));
        }
        let hits = match probe::candidates() {
            Ok(h) => h,
            Err(e) => {
                viper::log!("vr aim watch: no fields: {e}");
                return g.notify("VR: primero la sonda con arma (Ctrl+Num4)");
            }
        };
        let fields: alloc::vec::Vec<force::Field> = force::fields(&hits)
            .into_iter()
            .filter(|f| !f.pointer)
            .filter(|f| watch_list.is_empty() || watch_list.iter().any(|n| *n == f.name()))
            .collect();
        if fields.is_empty() {
            viper::log!("vr aim watch: no fields (list {:?}, {} probe bytes)", watch_list, hits.len());
            return g.notify("VR: no hay campos que vigilar");
        }
        let i = NEXT.fetch_add(1, Ordering::Relaxed) as usize % fields.len();
        let f = &fields[i];
        let at = f.addr & !3;
        // SAFETY: an experiment the player starts; see watch.rs.
        let r = unsafe { watch::set(Some(at)) };
        if r.is_ok() {
            ON.store(true, Ordering::Release);
            CUR.store(i as u32, Ordering::Relaxed);
        }
        viper::log!(
            "vr aim watch: #{i} of {} {} at {at:#x} (idle {:02x?} aim {:02x?}) on ({:?} threads), game base {base:#x}",
            fields.len(),
            f.name(),
            &f.idle[..f.len],
            &f.aim[..f.len],
            r
        );
        g.notify("VR: vigilancia del campo ON")
    });
    // A probe of how the player moves (Ctrl+Num7): four lines a second in the log, to learn in
    // which of the game's states the body keeps facing the view while it walks back or sideways.
    m.action("move_probe", Chord::new(Key::Numpad7).ctrl(), |g| {
        static RUN: AtomicU32 = AtomicU32::new(0);
        // Odd while on; each start has its own number, so a timer of an earlier start ends.
        let run = RUN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let on = run & 1 == 1;
        viper::log!("vr move: probe {}", if on { "on" } else { "off" });
        if on {
            g.every(250, move |g| {
                if RUN.load(Ordering::Acquire) != run {
                    return Ok(Flow::Stop);
                }
                viper::log!("{}", move_line(g));
                Ok(Flow::Continue)
            });
        }
        g.notify(if on {
            "VR: sonda de movimiento ON"
        } else {
            "VR: sonda de movimiento OFF"
        })
    });
    // Tests of the walking sideways and backwards (strafe.rs) without a headset, with Darner's
    // keyboard and mouse on: Ctrl+Num8 lets the mod hold the right mouse button (the aim) itself.
    m.action("strafe_mouse", Chord::new(Key::Numpad8).ctrl(), |g| {
        let on = !strafe::mouse();
        if !on {
            // Let a held button go before the path closes.
            strafe::stop();
        }
        strafe::set_mouse(on);
        viper::log!(
            "vr strafe: the mod holds the right mouse button itself: {}",
            if on { "on" } else { "off" }
        );
        g.notify(if on {
            "VR: paso lateral con el raton ON"
        } else {
            "VR: paso lateral con el raton OFF"
        })
    });
    // Ctrl+Num4: what changes inside the player's ped while it aims (probe.rs). The list goes
    // to the log, a few lines at a time.
    m.action("aim_probe", Chord::new(Key::Numpad4).ctrl(), |g| {
        if force::active() || sidestep::active() {
            viper::log!("vr probe: not started: another test is on");
            return g.notify("VR: hay otra prueba en marcha");
        }
        let armed = g.player().ok().and_then(|p| p.is_armed().ok());
        match probe::start(viper_rt::sys::now_us(), armed.unwrap_or(false)) {
            Ok(what) => {
                viper::log!(
                    "vr probe: started, armed {}: {what}",
                    armed.map_or("?", |a| if a { "yes" } else { "no" })
                );
                g.every(200, |_| {
                    let (lines, over) = probe::drain(40);
                    for line in lines {
                        viper::log!("{line}");
                    }
                    Ok(if over { Flow::Stop } else { Flow::Continue })
                });
                g.notify("VR: sonda de apuntar en marcha (10 s, no toques nada)")
            }
            Err(e) => {
                viper::log!("vr probe: not started: {e}");
                g.notify("VR: la sonda de apuntar no ha podido empezar (mira el log)")
            }
        }
    });
    // Ctrl+Num6: with empty hands, forces what the probe runs found to follow the aim only with
    // a weapon, to find what makes the ped walk sideways facing the view (force.rs). Again: stop.
    let force_options = force::Options::parse(
        m.setting("force_from"),
        m.setting("force_skip"),
        m.setting("force_aim"),
    );
    m.action("force_sweep", Chord::new(Key::Numpad6).ctrl(), move |g| {
        if force::active() {
            for line in force::stop(force_sample) {
                viper::log!("{line}");
            }
            return g.notify("VR: prueba de forzar parada");
        }
        if sidestep::active() || probe::active() {
            viper::log!("vr force: not started: another test is on");
            return g.notify("VR: hay otra prueba en marcha");
        }
        let armed = g.player()?.is_armed()?;
        match force::start(viper_rt::sys::now_us(), armed, &force_options) {
            Ok(what) => {
                viper::log!(
                    "vr force: started: {what}; from '{}', skip {:?}, rounds {:?}",
                    force_options.from,
                    force_options.skip,
                    force_options.rounds
                );
                g.notify("VR: prueba de forzar en marcha (no toques nada)")
            }
            Err(e) => {
                viper::log!("vr force: not started: {e}");
                g.notify("VR: la prueba de forzar no ha podido empezar (mira el log)")
            }
        }
    });
    // Shift+Num*: the sidestep test (sidestep.rs). With empty hands: nothing, the two detours,
    // the command, and a detour with the command, each to the left, to the right and back. With a
    // weapon in the hands: the game's own aim, then a detour without the aim. Again: stop.
    // What the models' detour does for the player (see pose.rs): feed, skip, leave, in turn.
    // The counts so far go to the log first, so each way gets its own numbers.
    // The dot where the bullet will hit: on/off, and its next size.
    m.action("aim_dot", Chord::new(Key::Numpad0).ctrl(), dot_switch);
    m.action(
        "aim_dot_next",
        Chord::new(Key::NumpadSubtract).shift(),
        dot_next,
    );
    m.action(
        "model_mode",
        Chord::new(Key::NumpadSubtract).shift().ctrl(),
        |g| {
            let next = match pose::model_mode() {
                pose::MODEL_FEED => pose::MODEL_SKIP,
                pose::MODEL_SKIP => pose::MODEL_LEAVE,
                _ => pose::MODEL_FEED,
            };
            viper::log!(
                "vr arms: model mode {} from now | until now: {}",
                model_word(next),
                pose::describe()
            );
            pose::reset_model_counts();
            pose::set_model_mode(next, pose::model_allowed());
            g.notify(match next {
                pose::MODEL_FEED => "VR: modelos de la ropa: con el brazo del mod",
                pose::MODEL_SKIP => "VR: modelos de la ropa: apagados",
                _ => "VR: modelos de la ropa: como el juego",
            })
        },
    );
    // The player's shots from the gun in the hand, or from the camera as the game has them. The
    // counts so far go to the log first.
    m.action("hand_aim", Chord::new(Key::NumpadAdd).shift(), |g| {
        // Three ways in turn: from the gun with its muzzle record made as the game wants it (the
        // game fires wherever the hand points; the shot gets the gun's real line), from the gun
        // with the record left alone (the game fires only while the gun points about where it
        // aims), from the camera.
        let (on, fake) = match (pose::hand_aim(), pose::record_mode() == pose::RECORD_FAKE) {
            (true, true) => (true, false),
            (true, false) => (false, true),
            (false, _) => (true, true),
        };
        viper::log!(
            "vr aim: hand aim {} from now | until now: {}",
            if !on {
                "off"
            } else if fake {
                "on"
            } else {
                "on with the record left alone"
            },
            pose::describe()
        );
        pose::reset_vector_counts();
        pose::set_hand_aim(on);
        if pose::record_mode() != 0 {
            pose::set_record_mode(if fake {
                pose::RECORD_FAKE
            } else {
                pose::RECORD_WATCH
            });
        }
        g.notify(if !on {
            "VR: el disparo sale de la camara (juego)"
        } else if fake {
            "VR: el disparo sale del arma de la mano"
        } else {
            "VR: el disparo sale del arma de la mano (solo si apunta donde el juego)"
        })
    });
    // The sleeve's diagnosis on/off: the gap between the arms posed here and the game's own.
    m.action(
        "arm_gap",
        Chord::new(Key::NumpadMultiply).shift().ctrl(),
        |g| {
            let on = !pose::gap_on();
            pose::set_gap(on);
            viper::log!("vr gap: {} from now", if on { "on" } else { "off" });
            g.notify(if on {
                "VR: medida de la manga ON"
            } else {
                "VR: medida de la manga OFF"
            })
        },
    );
    m.action(
        "sidestep_test",
        Chord::new(Key::NumpadMultiply).shift(),
        |g| {
            if sidestep::active() {
                for line in sidestep::stop_test(sidestep_sample) {
                    viper::log!("{line}");
                }
                return g.notify("VR: prueba de paso lateral parada");
            }
            if force::active() || probe::active() {
                viper::log!("vr sidestep: not started: another test is on");
                return g.notify("VR: hay otra prueba en marcha");
            }
            let armed = g.player()?.is_armed()?;
            // SAFETY: on the home thread; patches the game's two strafing functions the first time.
            match unsafe { sidestep::start_test(viper_rt::sys::now_us(), armed) } {
                Ok(what) => {
                    // With VR on the camera is the mod's and the host may press the aim: said, so
                    // that a log tells under what it was made.
                    viper::log!(
                        "vr sidestep: started: {what}; VR {}, the mod's own right mouse button {}",
                        if LIVE.load(Ordering::Acquire) {
                            "on"
                        } else {
                            "off"
                        },
                        if strafe::mouse() { "on" } else { "off" }
                    );
                    g.notify("VR: prueba de paso lateral en marcha (no toques nada)")
                }
                Err(e) => {
                    viper::log!("vr sidestep: not started: {e}");
                    g.notify("VR: la prueba de paso lateral no ha podido empezar (mira el log)")
                }
            }
        },
    );
    // Ctrl+Num9 puts the weapon away, or with empty hands draws one again: the one this key put
    // away, else a pistol the player carries, else any other gun (the same tests with and
    // without a weapon).
    m.action("holster", Chord::new(Key::Numpad9).ctrl(), |g| {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let me = g.player()?;
        if let Some(w) = me.weapon_in_hand()? {
            LAST.store(w.hash(), Ordering::Relaxed);
            let r = me.holster_weapon();
            viper::log!("vr strafe: weapon put away: {:?}", r);
            return g.notify(if r.is_ok() {
                "VR: arma guardada"
            } else {
                "VR: no se ha podido guardar el arma"
            });
        }
        let last = Some(LAST.load(Ordering::Relaxed))
            .filter(|h| *h != 0)
            .map(viper::Weapon::from_hash);
        let carried = || {
            let all = g.weapons();
            let has = |m: &&viper::WeaponModel| me.has_weapon(m.weapon).unwrap_or(false);
            // The game's list leaves out a weapon whose data is not loaded yet (one not drawn
            // since the game started), so the pistol of the story's start is asked for by its
            // hash first.
            Some(TEST_PISTOL)
                .filter(|w| me.has_weapon(*w).unwrap_or(false))
                .or_else(|| {
                    all.iter()
                        .filter(|m| m.group.contains("istol"))
                        .find(has)
                        .map(|m| m.weapon)
                })
                .or_else(|| {
                    all.iter()
                        .filter(|m| !m.group.is_empty() && !m.group.contains("elee"))
                        .find(has)
                        .map(|m| m.weapon)
                })
        };
        match last.or_else(carried) {
            Some(w) => {
                let r = me.select_weapon(w);
                viper::log!("vr strafe: weapon {:#x} drawn: {:?}", w.hash(), r);
                g.notify(if r.is_ok() {
                    "VR: arma en la mano"
                } else {
                    "VR: no se ha podido sacar el arma"
                })
            }
            None => {
                viper::log!("vr strafe: no gun to draw");
                g.notify("VR: no llevas ningun arma de fuego")
            }
        }
    });
    m.action("test_stop", Chord::new(Key::Numpad2).ctrl(), |g| {
        let me = g.player()?;
        // In a vehicle: drive to where it is (it brakes and the task ends); clearing the tasks
        // at once could throw the ped off.
        match me.vehicle()? {
            Some(v) => me.drive_to(&v, me.position()?, 1.0, viper::DrivingStyle::NORMAL, 1000.0)?,
            None => me.clear_tasks()?,
        }
        viper::log!("vr test: stopped");
        Ok(())
    });

    let s = shared.clone();
    m.on_game_event(move |g, ev| {
        if let GameEvent::PlayerDied = ev {
            if s.borrow().enabled {
                deactivate(g, &s, false);
                viper::log!("vr: player died, camera released");
            }
        }
        Ok(())
    });

    // A copy of this mod stopped without its unload hooks (a hot reload that had to cut it off)
    // may have left the player invisible, and nothing else would ever show it again. (Right after
    // a clean reload the alpha may also still read 0 for a frame: the old copy's reset shows from
    // the next frame. Resetting again is harmless; the log line names no cause.)
    m.on_start(|g| {
        let me = g.player()?;
        let body = me.entity();
        if matches!(body.alpha(), Ok(0)) {
            body.reset_alpha()?;
            viper::log!("vr: the player's alpha read 0 when the mod started; reset");
        }
        Ok(())
    });

    let s = shared.clone();
    m.on_unload(move |g| {
        for line in force::stop(force_sample) {
            viper::log!("{line}");
        }
        for line in sidestep::stop_test(sidestep_sample) {
            viper::log!("{line}");
        }
        sidestep::unload();
        probe::stop();
        // SAFETY: on the home thread; clears what a watch left on the threads.
        if let Some(note) = unsafe { watch::unload() } {
            viper::log!("vr: {note}");
        }
        dot_hide(g);
        pose::unload();
        deactivate(g, &s, true);
        Ok(())
    });
}

fn toggle(g: &Game<'_>, shared: &Shared) -> Result<()> {
    if shared.borrow().enabled {
        deactivate(g, shared, false);
        viper::log!("vr: off (Numpad0)");
        return g.notify("VR: OFF");
    }
    // Refusals say why on screen too: VIper only logs a failed action.
    if shared.borrow().pending_off {
        let _ = g.notify("VR: apagandose, pulsa otra vez en un momento");
        return Err(Error::Refused("la VR aun se esta apagando"));
    }
    if g.cutscene_active() {
        let _ = g.notify("VR: no se puede durante una cinematica");
        return Err(Error::Refused("no se puede durante una cinematica"));
    }
    if g.player()?.death_state().is_ok_and(|d| d.is_dead()) {
        let _ = g.notify("VR: espera a reaparecer");
        return Err(Error::Refused("el jugador esta muerto"));
    }
    if g.cameras_rendering() {
        let now = g.now_ms();
        let second = {
            let mut st = shared.borrow_mut();
            let second = st
                .refused_at
                .is_some_and(|t| now.saturating_sub(t) <= FORCE_WINDOW_MS);
            st.refused_at = if second { None } else { Some(now) };
            second
        };
        if !second {
            // Forcing takes the screen from a mission's or a shop's own shot: the hint says when to.
            let _ = g.notify("VR: hay otra camara activa (escena o tienda). Si no hay ninguna, pulsa Numpad0 otra vez para forzar");
            return Err(Error::Refused("otra camara de script esta activa"));
        }
        // A second press soon after: switch script cameras off (a mission's shot, or a camera left
        // frozen on screen by a copy of this mod stopped without its unload) and turn VR on.
        let _ = g.stop_rendering_cameras(0);
        viper::log!("vr: second Numpad0: script cameras switched off to turn VR on");
    }
    shared.borrow_mut().refused_at = None;
    let cam = create_camera(g, shared)?;
    if let Err(e) = g.render_cameras(&cam, 0) {
        cam.destroy();
        return Err(e);
    }
    let cfg = shared.borrow().config;
    if cfg.arms {
        // SAFETY: on the home thread; patches the game's pose function the first time.
        match unsafe { pose::start() } {
            Ok(how) => {
                if pose::mode() != pose::SIM {
                    pose::reset_counts();
                }
                viper::log!("vr arms: ready ({how}); the hands follow the controllers once the host says where they are");
                // SAFETY: on the home thread; patches the game's model function the first time.
                viper::log!("vr arms: model detour: {}", unsafe { pose::start_model() });
                // SAFETY: on the home thread; patches the game's shot function the first time.
                viper::log!(
                    "vr aim: shot detour: {}; muzzle detour: {}",
                    unsafe { pose::start_vector() },
                    unsafe { pose::start_record() }
                );
                start_dot(g);
            }
            Err(e) => viper::log!("vr arms: off: {e}"),
        }
    }
    if let Some(method) = cfg.sidestep {
        // SAFETY: on the home thread; patches the strafing functions the method uses, the first
        // time.
        let (how, all) = unsafe { sidestep::start(method) };
        viper::log!(
            "vr sidestep: {} ({how}), method {}",
            if all { "ready" } else { "NOT ready" },
            method.name()
        );
    }
    let now_us = viper_rt::sys::now_us();
    let Some(headset) = FRAME.with(|f| {
        f.arm_goals = [0; 2];
        f.start(now_us);
        f.publish(cam, cfg.fov);
        f.link.read(now_us / 1000).is_some()
    }) else {
        release(g, cam);
        return Err(busy(g));
    };
    let shown_at = game_timer();
    {
        let mut st = shared.borrow_mut();
        st.enabled = true;
        st.paused_for_cutscene = false;
        st.turning = false;
        st.turn_us = 0;
        st.turns = 0;
        st.cam = Some(cam);
        st.seen_on_screen = false;
        st.rendered_at = shown_at;
        if let Some(t) = st.tick.take() {
            g.cancel(t);
        }
    }
    let s = shared.clone();
    let task = g.every(1, move |g| tick(g, &s));
    shared.borrow_mut().tick = Some(task);
    if cfg.hide_body {
        hide_player_now(g, shared);
    }
    viper::log!(
        "vr: enabled (rotation written {}; rate report {}; body {})",
        if cfg.every_call {
            "on every hook call, any thread"
        } else {
            "by the timer only"
        },
        if cfg.diag {
            "every 30 s and when VR goes off"
        } else {
            "off"
        },
        if cfg.hide_body { "hidden" } else { "shown" }
    );
    g.notify(if headset {
        "VR: ON (gafas detectadas). Numpad5 = recentrar"
    } else {
        "VR: ON sin gafas. Ctrl+Numpad5 = cabeza simulada"
    })
}

/// What [`move_line`] says of one sample: the speed over the ground, where the ped moves to
/// measured from where its body faces, and where its body faces measured from the view (degrees,
/// 0 ahead, positive to the left, 180 behind). `None` for the direction while it hardly moves.
fn move_angles(heading: f32, view: f32, vel: Vec3) -> (f32, Option<f32>, f32) {
    let speed = libm::sqrtf(vel.x * vel.x + vel.y * vel.y);
    let to = (speed > 0.3).then(|| wrap_angle(heading_of(vel) - heading).to_degrees());
    (speed, to, wrap_angle(heading - view).to_degrees())
}

/// The ped's movement now, for the sweep of force.rs (inside the hook, once an action started it).
fn force_sample() -> Option<force::Sample> {
    let ped = viper_rt::engine::local_ped();
    if !viper_rt::engine::plausible(ped) {
        return None;
    }
    // SAFETY: `ped` is the local player's ped right now.
    let (heading, vel) = unsafe {
        (
            viper_rt::engine::heading(ped),
            viper_rt::engine::velocity(ped),
        )
    };
    let (speed, to, body) = move_angles(heading, gameplay_rotation().yaw, vel?);
    Some(force::Sample { speed, body, to })
}

/// The ped's movement now, for the test of sidestep.rs (inside the hook, once an action started
/// it): as [`force_sample`], with the two directions themselves (degrees in the world).
fn sidestep_sample() -> Option<sidestep::Sample> {
    let ped = viper_rt::engine::local_ped();
    if !viper_rt::engine::plausible(ped) {
        return None;
    }
    // SAFETY: `ped` is the local player's ped right now.
    let (heading, vel) = unsafe {
        (
            viper_rt::engine::heading(ped),
            viper_rt::engine::velocity(ped),
        )
    };
    let view = gameplay_rotation().yaw;
    let (speed, to, body) = move_angles(heading, view, vel?);
    Some(sidestep::Sample {
        speed,
        body,
        to,
        heading: heading.to_degrees(),
        view: view.to_degrees(),
    })
}

/// One line of the movement probe.
fn move_line(g: &Game<'_>) -> String {
    use viper::controls;
    let ped = viper_rt::engine::local_ped();
    if !viper_rt::engine::plausible(ped) {
        return String::from("vr move: no player ped");
    }
    // SAFETY: on the home thread, `ped` is the local player's ped right now.
    let (heading, vel) = unsafe {
        (
            viper_rt::engine::heading(ped),
            viper_rt::engine::velocity(ped),
        )
    };
    let view = gameplay_rotation().yaw;
    let (speed, to, body) = move_angles(heading, view, vel.unwrap_or(Vec3::new(0.0, 0.0, 0.0)));
    // SAFETY: IS_AIM_CAM_ACTIVE takes no arguments and returns a bool.
    let aim_cam = unsafe { raw::call(&cmd::IS_AIM_CAM_ACTIVE, &Args::new(), 1) }.bool();
    let armed = g.player().ok().and_then(|p| p.is_armed().ok());
    // With the VR on: where the head looks from the stick's view, and the body from the head.
    let head = FRAME
        .with(|f| f.view_yaw)
        .flatten()
        .map_or_else(String::new, |v| {
            alloc::format!(
                " | head {:.0} deg from the stick's view, body {:.0} deg from the head, held: {}",
                wrap_angle(v - view).to_degrees(),
                wrap_angle(heading - v).to_degrees(),
                ["no", "step", "standing"][HOLD.load(Ordering::Acquire).min(2) as usize]
            )
        });
    alloc::format!(
        "vr move: speed {:.2} m/s, moving {} from the body, body {:.0} deg from the view | stick lr {:.2} ud {:.2}, aim {:.2}, sprint {:.2} | aim camera {}, armed {}, strafe {}{head}",
        speed,
        to.map_or(String::from("-"), |a| alloc::format!("{a:.0} deg")),
        body,
        controls::value(g, controls::MOVE_LR),
        controls::value(g, controls::MOVE_UD),
        controls::value(g, controls::AIM),
        controls::value(g, controls::SPRINT),
        aim_cam,
        armed.map_or("?", |a| if a { "yes" } else { "no" }),
        if strafe::now() { "yes" } else { "no" }
    )
}

/// The player runs (or sprints) 25 m towards where the camera looks (a test without anyone at
/// the controls).
fn set_lead(g: &Game<'_>, step: f32) -> Result<()> {
    let (was, now, runs) = FRAME
        .with(|f| {
            let was = f.lead.unwrap_or(f.config.lead_frames);
            let now = (libm::roundf(was) + step).clamp(0.0, MAX_LEAD_FRAMES);
            let runs = f.mv.describe();
            f.mv = Moving::NONE;
            f.lead = Some(now);
            f.lead_fixed = true;
            (was, now, runs)
        })
        .ok_or_else(|| busy(g))?;
    viper::log!(
        "vr: lead {:.2} -> {:.0} frames (fixed) | before: {}",
        was,
        now,
        runs
    );
    g.notify(&alloc::format!("VR: adelanto {now:.0} fotogramas"))
}

fn test_run(g: &Game<'_>, gait: viper::Gait) -> Result<()> {
    let me = g.player()?;
    let yaw = FRAME
        .with(|f| f.view_yaw)
        .flatten()
        .unwrap_or_else(|| gameplay_rotation().yaw);
    let from = me.position()?;
    // In a vehicle (a bike too) the ped drives 60 m that way, at 6 m/s (Run) or 10 m/s (Sprint).
    if let Some(v) = me.vehicle()? {
        let to = from + basis(yaw)[1] * 60.0;
        let speed = if gait == viper::Gait::Sprint {
            10.0
        } else {
            6.0
        };
        me.drive_to(&v, to, speed, viper::DrivingStyle::NORMAL, 3.0)?;
        viper::log!(
            "vr test: drive at {:.0} m/s from ({:.1}, {:.1}, {:.1}) to ({:.1}, {:.1}, {:.1})",
            speed,
            from.x,
            from.y,
            from.z,
            to.x,
            to.y,
            to.z
        );
        return Ok(());
    }
    let to = from + basis(yaw)[1] * 25.0;
    me.go_to(to, gait)?;
    viper::log!(
        "vr test: {:?} from ({:.1}, {:.1}, {:.1}) to ({:.1}, {:.1}, {:.1})",
        gait,
        from.x,
        from.y,
        from.z,
        to.x,
        to.y,
        to.z
    );
    Ok(())
}

fn create_camera(g: &Game<'_>, shared: &Shared) -> Result<Camera> {
    let me = g.player()?;
    let cfg = shared.borrow().config;
    let in_vehicle = me.vehicle()?.is_some();
    let offset = cfg.offset_for(in_vehicle);
    let gp = g.gameplay_camera();
    let cam = g.create_camera(
        me.position()? + Vec3::new(0.0, 0.0, offset.z),
        Rotation {
            pitch: 0.0,
            roll: 0.0,
            yaw: gp.rotation.yaw,
        },
        cfg.fov,
    )?;
    let _ = cam.set_clip(
        cfg.near_clip_for(in_vehicle),
        g.rendered_clip().1.max(MIN_FAR_CLIP),
    );
    if let Err(e) = cam.attach_to(&me.entity(), offset) {
        cam.destroy();
        return Err(e);
    }
    shared.borrow_mut().attached = Some((me.entity().address(), me.entity().slot(), in_vehicle));
    Ok(cam)
}

fn release(g: &Game<'_>, cam: Camera) {
    let _ = g.stop_rendering_cameras(0);
    cam.destroy();
}

/// Draws the player's ped invisible (`hide_body` or `hide_on_fall`), and keeps it so: the game
/// may reset the alpha (a respawn, a cutscene, another character), so the timer calls this every
/// run. If the player is now another ped, the one hidden before is shown again first.
fn hide_player_now(g: &Game<'_>, shared: &Shared) {
    let Ok(me) = g.player() else { return };
    let body = me.entity();
    let Ok(h) = body.handle() else { return };
    let before = shared.borrow().hidden;
    if before != Some(h) {
        if let Some(old) = before {
            show_ped(g, old);
        }
        shared.borrow_mut().hidden = Some(h);
    }
    if !matches!(body.alpha(), Ok(0)) {
        let _ = body.set_alpha(0);
    }
}

/// Shows the ped hidden by [`hide_player_now`] again, if any.
fn show_player(g: &Game<'_>, shared: &Shared) {
    let hidden = shared.borrow_mut().hidden.take();
    if let Some(h) = hidden {
        show_ped(g, h);
    }
}

fn show_ped(g: &Game<'_>, h: ScriptHandle) {
    if let Some(p) = g.ped_from_handle(h) {
        let _ = p.entity().reset_alpha();
    }
}

/// Turns VR off: the camera goes and the body shows. `unloading`: called from `on_unload`, after
/// which no timer of this copy ever runs, so nothing may be left for later.
fn deactivate(g: &Game<'_>, shared: &Shared, unloading: bool) {
    // From here on no hook call starts turning the camera.
    LIVE.store(false, Ordering::Release);
    // A queued retry (`pending_off`) still owes the session's last report.
    let was_on = {
        let st = shared.borrow();
        st.enabled || st.pending_off
    };
    let now_us = viper_rt::sys::now_us();
    let mut keep_cam = false;
    // Take the camera away from the per-call update (this waits for one in flight on another
    // thread), so no hook call touches it once it is destroyed; and the last rate report.
    match FRAME.with(|f| {
        let line = if was_on { f.report(now_us, true) } else { None };
        f.unpublish();
        (
            line,
            f.lost.take(),
            f.arm_goals,
            f.arm_paused,
            f.config.arms,
            f.config.fists,
        )
    }) {
        Some((line, lost, goals, paused, arms, fists_on)) => {
            if arms && was_on {
                viper::log!(
                    "vr arms: goals given L {} R {}, paused veh {} fallen {} | {}",
                    goals[0],
                    goals[1],
                    paused[0],
                    paused[1],
                    pose::describe()
                );
            }
            if fists_on && was_on {
                viper::log!("vr fists: {}", fists::describe());
            }
            if was_on {
                viper::log!("vr strafe: {}", strafe::describe());
            }
            if let Some(lost) = lost {
                forget_camera(shared, lost);
            }
            if let Some(line) = line {
                viper::log!("{line}");
            }
        }
        None if !unloading => {
            // A hook call that holds the camera is stuck, or is this thread's own further up the
            // stack: the timer stops, and the camera goes on the next run, once that one is over.
            // Until then VR is not turned on again (`pending_off`).
            {
                let mut st = shared.borrow_mut();
                st.enabled = false;
                st.pending_off = true;
            }
            let s = shared.clone();
            g.after(1, move |g| {
                deactivate(g, &s, false);
                Ok(())
            });
            return;
        }
        None => {
            // No later run would come, and the hook call that holds the camera may be between a
            // command's DOES_CAM_EXIST check and the command itself: switch script cameras off and
            // show the body now, but leave the camera in place rather than destroy it under that
            // call (one camera, not shown, stays in the game).
            viper::log!(
                "vr: unloading while a hook call holds the camera; view switched off, camera left"
            );
            keep_cam = true;
        }
    }
    let (cam, tick) = {
        let mut st = shared.borrow_mut();
        st.enabled = false;
        st.pending_off = false;
        st.paused_for_cutscene = false;
        st.attached = None;
        (st.cam.take(), st.tick.take())
    };
    if let Some(t) = tick {
        g.cancel(t);
    }
    if let Some(cam) = cam {
        if keep_cam {
            let _ = g.stop_rendering_cameras(0);
        } else {
            release(g, cam);
        }
    }
    show_player(g, shared);
    // The arms: nothing more to pose, unless the test is on.
    if pose::mode() != pose::SIM {
        dot_hide(g);
        pose::unload();
    }
    // The strafing detours: out of the game's way, unless their test is on.
    sidestep::idle();
}

/// Forgets `lost` if it is our camera: the per-call update found it destroyed, and a camera with
/// its id may now be another script's, which we must neither turn, show nor destroy.
fn forget_camera(shared: &Shared, lost: Camera) {
    let mut st = shared.borrow_mut();
    if st.cam == Some(lost) {
        st.cam = None;
        st.attached = None;
    }
}

/// VIper's timer, on its home thread: everything but turning the camera (unless `every_call` is
/// off), plus the rate report. Never returns an error: that would stop it for good.
fn tick(g: &Game<'_>, shared: &Shared) -> Result<Flow> {
    if !shared.borrow().enabled {
        return Ok(Flow::Stop);
    }
    if let Some(lost) = FRAME.with(|f| f.lost.take()).flatten() {
        forget_camera(shared, lost);
    }
    if g.cutscene_active() {
        if shared.borrow().paused_for_cutscene {
            return Ok(Flow::Continue);
        }
        let Some(lost) = FRAME.with(|f| {
            f.unpublish();
            f.lost.take()
        }) else {
            return Ok(Flow::Continue);
        };
        if let Some(lost) = lost {
            forget_camera(shared, lost);
        }
        let cam = {
            let mut st = shared.borrow_mut();
            st.paused_for_cutscene = true;
            st.attached = None;
            st.cam.take()
        };
        if let Some(cam) = cam {
            release(g, cam);
            viper::log!("vr: paused for cutscene");
        }
        show_player(g, shared);
        return Ok(Flow::Continue);
    }
    let Ok(me) = g.player() else {
        return Ok(Flow::Continue);
    };
    if me.death_state().is_ok_and(|d| d.is_dead()) {
        deactivate(g, shared, false);
        return Ok(Flow::Stop);
    }

    // (Re)create the camera after a cutscene or if something destroyed it. While no camera of ours
    // is on screen, the body is shown.
    let cam = match shared.borrow().cam {
        Some(c) if c.exists() => Some(c),
        _ => None,
    };
    let mut fresh = false;
    let cam = match cam {
        Some(c) => c,
        None => {
            if g.cameras_rendering() {
                // Another script's camera is on screen: the player shows in it.
                show_player(g, shared);
                return Ok(Flow::Continue);
            }
            let Ok(c) = create_camera(g, shared) else {
                show_player(g, shared);
                return Ok(Flow::Continue);
            };
            if g.render_cameras(&c, 0).is_err() {
                c.destroy();
                show_player(g, shared);
                return Ok(Flow::Continue);
            }
            fresh = true;
            let shown_at = game_timer();
            let mut st = shared.borrow_mut();
            st.cam = Some(c);
            st.seen_on_screen = false;
            st.rendered_at = shown_at;
            if st.paused_for_cutscene {
                st.paused_for_cutscene = false;
                viper::log!("vr: resumed after cutscene");
            }
            c
        }
    };

    let cfg = shared.borrow().config;
    let in_vehicle = me.vehicle().ok().flatten().is_some();
    let key = (me.entity().address(), me.entity().slot(), in_vehicle);
    if shared.borrow().attached != Some(key) {
        let _ = cam.set_clip(
            cfg.near_clip_for(in_vehicle),
            g.rendered_clip().1.max(MIN_FAR_CLIP),
        );
        if in_vehicle || cfg.head_move != HeadMove::Coord {
            let _ = cam.attach_to(&me.entity(), cfg.offset_for(in_vehicle));
        } else {
            // On foot the per-call update places it (see `Frame::follow_head`).
            let _ = cam.detach();
        }
        shared.borrow_mut().attached = Some(key);
    }

    // Script cameras switched off under ours (another script ended its shot, which takes the screen
    // from every script camera): ours takes the screen back, with the per-call update held off
    // meanwhile. Logged only when ours had been seen on screen, so a script that keeps switching
    // them off doesn't fill the log. Not a camera a hook call found destroyed since this run began
    // (its id may be another script's now).
    if !g.cameras_rendering()
        && FRAME
            .with(|f| (f.lost != Some(cam)).then(|| g.render_cameras(&cam, 0)))
            .flatten()
            .is_some_and(|r| r.is_ok())
    {
        let shown_at = game_timer();
        let mut st = shared.borrow_mut();
        if st.seen_on_screen {
            viper::log!(
                "vr: script cameras were switched off; the VR camera takes the screen back"
            );
        }
        st.seen_on_screen = false;
        st.rendered_at = shown_at;
    }
    // The body is hidden only while ours is the camera on screen: when another script's camera has
    // the screen (a shop, a mission shot), the player shows in it, and is hidden again once ours is
    // back. Right after ours was put on screen, "not rendering" may be the report's lag; once the
    // game has shown it reports our cameras, it is trusted after SCREEN_GRACE_MS even if no run saw
    // ours on screen in between (a mission shot that starts right after ours took the screen back).
    let rendering = cam.is_rendering();
    let settled = game_timer().wrapping_sub(shared.borrow().rendered_at) > SCREEN_GRACE_MS;
    let (lost_screen, first_seen) = {
        let mut st = shared.borrow_mut();
        let first_seen = rendering && !st.ever_seen;
        st.ever_seen |= rendering;
        // Only a report taken SCREEN_GRACE_MS after ours was put on screen counts as "seen": one
        // taken sooner may still describe the frames before (ours, just before another script
        // switched script cameras off), and the next run's lagged "not rendering" would then show
        // the body inside the head.
        st.seen_on_screen |= rendering && settled;
        (
            !rendering && (st.seen_on_screen || (st.ever_seen && settled)),
            first_seen,
        )
    };
    if first_seen {
        viper::log!("vr: the game reports the VR camera on screen");
    }
    if lost_screen {
        show_player(g, shared);
    } else if cfg.hide_body {
        hide_player_now(g, shared);
    }

    // Hand the camera to the per-call update (again, if it found it gone), count this run, and
    // turn the camera here only when `every_call` is off.
    let now_us = viper_rt::sys::now_us();
    let thread = viper_rt::sys::thread_id();
    let gp = gameplay_rotation();
    let target = me.entity().handle().ok().map(|handle| Target {
        ped: me.entity().address(),
        handle,
        base: cfg.offset_for(in_vehicle),
        on_foot: !in_vehicle,
        armed: me.is_armed().unwrap_or(false),
    });
    let Some((report, events, note, view_yaw, fallen, stretches)) = FRAME.with(|f| {
        if fresh {
            // A new camera, made with `cfg.fov`: the game may give it the id of the one that is
            // gone, so the fov applied to that one must not carry over, and that id, ours again,
            // must not be forgotten as lost.
            f.cam = None;
            f.lost = None;
            f.applied_off = None;
        }
        f.set_target(target);
        // Unless a hook call found it destroyed since this run began: the next run sees to that.
        if f.lost != Some(cam) {
            f.publish(cam, cfg.fov);
        }
        let (report, events) = f.on_timer(now_us, thread, gp);
        (
            report,
            events,
            f.note.take().or_else(|| f.arm_note.take()),
            f.view_yaw,
            f.follower.fallen(ARMS_FALL_STREAK),
            f.fists.take(),
        )
    }) else {
        return Ok(Flow::Continue);
    };
    // The punches the hook calls saw since the last run land here (the game's commands).
    let first_hit = (cfg.fists && !in_vehicle && !lost_screen && !fallen)
        .then(|| fists::strike(g, now_us, &stretches, cfg.fist_damage, cfg.fist_push))
        .flatten();
    if should_hide_body(cfg.hide_body, cfg.hide_on_fall, lost_screen, fallen) {
        hide_player_now(g, shared);
    } else {
        show_player(g, shared);
    }
    // Standing still, the body turns to where the player looks once that is far to a side (the
    // stick turning the view, or the head): else the camera, ahead of the head in the view,
    // looks at the body from in front of it, or back over its shoulder.
    // Not while aiming: the game turns the body to the aim itself.
    if cfg.turn_body && !in_vehicle && !lost_screen && !fallen && !g.is_aiming() {
        if let (Some(view), Ok(body)) = (view_yaw, me.heading()) {
            let speed = me.entity().speed().unwrap_or(f32::INFINITY);
            let mut st = shared.borrow_mut();
            let dt = if st.turn_us == 0 {
                0.0
            } else {
                (now_us.saturating_sub(st.turn_us) as f32 / 1_000_000.0).min(0.1)
            };
            st.turn_us = now_us;
            let (turning, step) = body_turn(
                st.turning,
                view - body,
                speed,
                dt,
                cfg.turn_angle.to_radians(),
                cfg.turn_speed.to_radians(),
            );
            if turning && !st.turning {
                st.turns += 1;
                if st.turns == 1 {
                    viper::log!("vr: the body turns to the view (standing still, looking {:.0} degrees away)", wrap_angle(view - body).to_degrees());
                }
            }
            st.turning = turning;
            drop(st);
            if let Some(step) = step {
                let _ = me.set_heading(body + step);
            }
        }
    } else {
        let mut st = shared.borrow_mut();
        st.turning = false;
        st.turn_us = 0;
    }
    log_events(events);
    if let Some(line) = note {
        viper::log!("{line}");
    }
    if let Some(line) = first_hit {
        viper::log!("{line}");
    }
    if let Some(line) = report {
        viper::log!("{line}");
    }
    Ok(Flow::Continue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_screen_places() {
        // The axes are the ones the rotation is read back from.
        for r in [
            Rotation {
                pitch: 0.3,
                roll: -0.4,
                yaw: 1.1,
            },
            Rotation {
                pitch: -0.7,
                roll: 0.9,
                yaw: -2.5,
            },
        ] {
            let back = rotation_of(dot_axes(r));
            assert!(
                (back.pitch - r.pitch).abs() < 1e-4
                    && (back.roll - r.roll).abs() < 1e-4
                    && (back.yaw - r.yaw).abs() < 1e-4,
                "{back:?}"
            );
        }
        let mut view = viper::CameraView {
            position: Vec3::new(10.0, 20.0, 5.0),
            rotation: Rotation {
                pitch: 0.2,
                roll: 0.3,
                yaw: 0.7,
            },
            fov: 60.0,
        };
        let fwd = dot_axes(view.rotation)[1];
        let (x, y) = dot_screen(&view, view.position + fwd * 30.0).unwrap();
        assert!((x - 960.0).abs() < 0.01 && (y - 540.0).abs() < 0.01);
        assert!(dot_screen(&view, view.position - fwd * 30.0).is_none());
        // Level, looking along +y: half way up to the top edge, and the same angle to the right.
        view.rotation = Rotation::default();
        let half = 10.0 * libm::tanf(30f32.to_radians()) * 0.5;
        let (x, y) = dot_screen(&view, view.position + Vec3::new(0.0, 10.0, half)).unwrap();
        assert!(
            (x - 960.0).abs() < 0.01 && (y - 270.0).abs() < 0.01,
            "{x} {y}"
        );
        let (x, y) = dot_screen(&view, view.position + Vec3::new(half, 10.0, 0.0)).unwrap();
        assert!(
            (x - 1230.0).abs() < 0.01 && (y - 540.0).abs() < 0.01,
            "{x} {y}"
        );
        assert!(dot_screen(&view, view.position + Vec3::new(0.0, 10.0, half * 2.1)).is_none());
        // The head tilted right side down: what is above goes to the left of the picture.
        view.rotation.roll = core::f32::consts::FRAC_PI_2;
        let (x, y) = dot_screen(&view, view.position + Vec3::new(0.0, 10.0, half)).unwrap();
        assert!(x < 960.0 && (y - 540.0).abs() < 0.01, "{x} {y}");
        assert_ne!(dot_pack(0.0, 0.0, 2.0), 0);
        assert_ne!(dot_pack(700.0, 300.0, 14.0), dot_pack(701.0, 300.0, 14.0));
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_lead_grows_while_the_camera_is_drawn_behind() {
        // 0.2 m a frame; the camera drawn 0.15 m behind: more lead, by a fraction of a frame.
        let l = next_lead(2.0, -0.15, 0.2);
        assert!(l > 2.0 && l < 2.1, "{l}");
        // Drawn well ahead: less lead; never below 0 or past the most.
        assert!(next_lead(2.0, 0.6, 0.2) < 2.0);
        assert_eq!(next_lead(0.0, 50.0, 0.2), 0.0);
        assert_eq!(next_lead(MAX_LEAD_FRAMES, -50.0, 0.2), MAX_LEAD_FRAMES);
        // Standing still: unchanged.
        assert_eq!(next_lead(2.0, -1.0, 0.0), 2.0);
    }

    #[test]
    fn eyes_go_towards_the_view() {
        use core::f32::consts::{FRAC_PI_2, PI};
        let ahead = eye_direction(1.0, 1.0);
        assert!(close(ahead.x, 0.0) && close(ahead.y, 1.0));
        // Looking left of the body (heading grows counter-clockwise): the eyes go to its left.
        let left = eye_direction(FRAC_PI_2, 0.0);
        assert!(close(left.x, -1.0) && close(left.y, 0.0), "{left:?}");
        // Looking back over the shoulder: behind the head, which then stays out of the view.
        let back = eye_direction(PI - 0.01 + 3.0, 3.0);
        assert!(back.y < -0.99, "{back:?}");
    }

    #[test]
    fn a_controller_says_where_the_fingers_and_the_thumb_point() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1.0e-4);
        // A controller held level (the grip's axes are the headset's): fingers along -Y, thumb -Z.
        let (a, t) = grip_directions([0.0, 0.0, 0.0, 1.0], true, [0.0; 3]).unwrap();
        assert!(
            near(a, [0.0, -1.0, 0.0]) && near(t, [0.0, 0.0, -1.0]),
            "{a:?} {t:?}"
        );
        // Turned a quarter around X (as a controller held upright is): fingers ahead (-Z), thumb up (+Y).
        let h = core::f32::consts::FRAC_1_SQRT_2;
        let (a, t) = grip_directions([h, 0.0, 0.0, h], true, [0.0; 3]).unwrap();
        assert!(
            near(a, [0.0, 0.0, -1.0]) && near(t, [0.0, 1.0, 0.0]),
            "{a:?} {t:?}"
        );
        // Bent 90 degrees towards the back of the hand (a right hand's back is +X here).
        let (a, t) = grip_directions([0.0, 0.0, 0.0, 1.0], true, [0.0, 0.0, 90.0]).unwrap();
        assert!(
            near(a, [1.0, 0.0, 0.0]) && near(t, [0.0, 0.0, -1.0]),
            "{a:?} {t:?}"
        );
        // A left hand's back is the other way.
        let (a, _) = grip_directions([0.0, 0.0, 0.0, 1.0], false, [0.0, 0.0, 90.0]).unwrap();
        assert!(near(a, [-1.0, 0.0, 0.0]), "{a:?}");
        // Swung 90 degrees towards the thumb: the fingers where the thumb was.
        let (a, _) = grip_directions([0.0, 0.0, 0.0, 1.0], true, [0.0, 90.0, 0.0]).unwrap();
        assert!(near(a, [0.0, 0.0, -1.0]), "{a:?}");
        let (a, _) = grip_directions([0.0, 0.0, 0.0, 1.0], false, [0.0, 90.0, 0.0]).unwrap();
        assert!(near(a, [0.0, 0.0, -1.0]), "{a:?}");
        // Rolled 90 degrees: the thumb towards the back of the hand.
        let (a, t) = grip_directions([0.0, 0.0, 0.0, 1.0], true, [90.0, 0.0, 0.0]).unwrap();
        assert!(
            near(a, [0.0, -1.0, 0.0]) && near(t, [1.0, 0.0, 0.0]),
            "{a:?} {t:?}"
        );
        let (_, t) = grip_directions([0.0, 0.0, 0.0, 1.0], false, [90.0, 0.0, 0.0]).unwrap();
        assert!(near(t, [-1.0, 0.0, 0.0]), "{t:?}");
    }

    #[test]
    fn the_wrist_is_behind_the_grip() {
        let grip = Vec3::new(0.2, 0.4, -0.3);
        assert_eq!(wrist_from_grip(grip, None, true, 0.08, 0.02), grip);
        // Fingers ahead, thumb up: a right hand's back is to the right, a left hand's to the left.
        let turn = Some((Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)));
        let w = wrist_from_grip(grip, turn, true, 0.08, 0.02);
        assert!((w - Vec3::new(0.22, 0.32, -0.3)).length() < 1.0e-5, "{w:?}");
        let w = wrist_from_grip(grip, turn, false, 0.08, 0.02);
        assert!((w - Vec3::new(0.18, 0.32, -0.3)).length() < 1.0e-5, "{w:?}");
    }

    #[test]
    fn a_standing_body_stays_until_the_head_looks_far_to_a_side() {
        let turn = Some(45f32.to_radians());
        // It just stopped: held where it faces; a head a little to a side changes nothing.
        assert_eq!(stand_direction(None, false, 1.0, 1.3, turn), (1.0, false));
        // After a step to a side: held where the step left it, while the body is near the head.
        assert_eq!(
            stand_direction(Some(0.5), false, 0.9, 0.6, turn),
            (0.5, false)
        );
        // The body itself far from the head (the game turned it away): it comes round.
        assert_eq!(
            stand_direction(Some(0.5), false, 2.0, 0.6, turn),
            (0.6, true)
        );
        // The head far to a side: held to the head, coming round until the body is there.
        assert_eq!(
            stand_direction(Some(0.5), false, 0.5, 1.5, turn),
            (1.5, true)
        );
        assert_eq!(
            stand_direction(Some(1.5), true, 1.0, 1.6, turn),
            (1.6, true)
        );
        assert_eq!(
            stand_direction(Some(1.6), true, 1.58, 1.6, turn),
            (1.6, false)
        );
        // Across the back the short way round counts: 3.0 and -3.0 are 0.28 apart.
        assert_eq!(
            stand_direction(Some(3.0), false, 3.0, -3.0, turn),
            (3.0, false)
        );
        // `turn_body` off: never comes round.
        assert_eq!(
            stand_direction(Some(0.5), false, 0.5, 3.0, None),
            (0.5, false)
        );
        // A head that cannot be read: stays.
        assert_eq!(
            stand_direction(Some(0.5), true, 0.5, f32::NAN, turn),
            (0.5, false)
        );
    }

    #[test]
    fn body_turns_only_standing_still_and_past_the_angle() {
        let (start, rate) = (45f32.to_radians(), 200f32.to_radians());
        // A small look to a side: nothing.
        assert_eq!(body_turn(false, 0.5, 0.0, 0.05, start, rate), (false, None));
        // Moving: nothing, and a turn under way stops.
        assert_eq!(body_turn(true, 1.5, 2.0, 0.05, start, rate), (false, None));
        // Far to the left: turns left by rate * dt, and goes on.
        let (turning, step) = body_turn(false, 1.5, 0.0, 0.05, start, rate);
        assert!(turning && close(step.unwrap(), rate * 0.05));
        // Under way it goes on below the starting angle, and ends at the view, not past it.
        let (turning, step) = body_turn(true, -0.1, 0.0, 0.05, start, rate);
        assert!(!turning && close(step.unwrap(), -0.1));
        // Across the back the short way round.
        let (_, step) = body_turn(false, 5.0, 0.0, 0.05, start, rate);
        assert!(step.unwrap() < 0.0);
    }

    #[test]
    fn a_hand_ahead_of_the_head_is_ahead_of_the_eyes_whatever_the_heading() {
        let eyes = Vec3::new(0.0, 0.1, 0.66);
        for yaw in [0.0f32, 1.2, -2.5] {
            // 0.3 m ahead, 0.2 m to the right, 0.25 m down, from the headset (OpenXR: -z ahead).
            let from_head = headset_to_world([0.2, -0.25, -0.3], yaw, 0.0, 0.0);
            let g = hand_goal(eyes, from_head, basis(yaw)).unwrap();
            assert!(
                close(g.x, 0.2) && close(g.y, 0.4) && close(g.z, 0.41),
                "{yaw}: {g:?}"
            );
        }
        // Looking to the left of the body, the hand goes with the view.
        let from_head = headset_to_world([0.0, 0.0, -0.3], core::f32::consts::FRAC_PI_2, 0.0, 0.0);
        let g = hand_goal(eyes, from_head, basis(0.0)).unwrap();
        assert!(close(g.y, 0.1) && close(g.x.abs(), 0.3), "{g:?}");
        // A controller left on a table two metres away is no hand.
        assert!(hand_goal(eyes, Vec3::new(0.0, 2.0, 0.0), basis(0.0)).is_none());
    }

    #[test]
    fn the_probe_tells_walking_back_from_turning_round() {
        // Body facing the view (heading 0.5), moving the opposite way: strafing backwards.
        let back = basis(0.5)[1] * -1.2;
        let (speed, to, body) = move_angles(0.5, 0.5, back);
        assert!(close(speed, 1.2) && close(to.unwrap().abs(), 180.0) && close(body, 0.0));
        // Body turned round and walking ahead of itself.
        let (_, to, body) = move_angles(0.5 + core::f32::consts::PI, 0.5, back);
        assert!(to.unwrap().abs() < 0.01 && close(body.abs(), 180.0));
        // Standing: no direction.
        assert!(move_angles(0.0, 0.0, Vec3::new(0.0, 0.1, 0.0)).1.is_none());
    }

    #[test]
    fn identity_head_looks_ahead() {
        let h = head_basis([0.0, 0.0, 0.0, 1.0]).unwrap();
        assert!(close(h[1].y, 1.0) && close(h[0].x, 1.0) && close(h[2].z, 1.0));
        let r = compose(0.0, 0.0, h, 0.0, false);
        assert!(close(r.yaw, 0.0) && close(r.pitch, 0.0) && close(r.roll, 0.0));
    }

    #[test]
    fn head_yaw_left_adds_to_body() {
        let h = head_basis(axis_quat(1, 0.5)).unwrap();
        let r = compose(1.0, 0.0, h, 0.0, false);
        assert!(close(r.yaw, 1.5), "{r:?}");
    }

    #[test]
    fn head_pitch_up() {
        let h = head_basis(axis_quat(0, 0.3)).unwrap();
        let r = compose(2.0, 0.0, h, 0.0, false);
        assert!(close(r.pitch, 0.3) && close(r.yaw, 2.0), "{r:?}");
    }

    #[test]
    fn recenter_removes_head_yaw() {
        let h = head_basis(axis_quat(1, 0.7)).unwrap();
        let c = heading_of(Vec3::new(h[1].x, h[1].y, 0.0));
        let r = compose(0.2, 0.0, h, c, false);
        assert!(close(r.yaw, 0.2), "{r:?}");
    }

    #[test]
    fn rate_counts_gaps_and_turns() {
        let rot = |yaw: f32| Rotation {
            pitch: 0.0,
            roll: 0.0,
            yaw,
        };
        let mut r = Rate::new();
        r.note(1_000_000, Some(rot(0.0)));
        r.note(1_033_000, Some(rot(0.0)));
        r.note(1_100_000, Some(rot(0.5)));
        assert_eq!(
            (r.n, r.gaps, r.min_us, r.max_us, r.sum_us),
            (3, 2, 33_000, 67_000, 100_000)
        );
        assert_eq!((r.gp_seen, r.gp_changed), (2, 1));
        let next = r.carry();
        assert_eq!(
            (next.n, next.last_us, next.min_us),
            (0, 1_100_000, u64::MAX)
        );
        assert!(
            r.describe(1.0)
                .starts_with("3.0/s n=3 gap_us min/avg/max=33000/50000/67000 gp_changed=1/2"),
            "{}",
            r.describe(1.0)
        );
    }

    #[test]
    fn report_every_window() {
        let rot = |yaw: f32| Rotation {
            pitch: 0.0,
            roll: 0.0,
            yaw,
        };
        let mut f = Frame::new();
        f.start(10_000_000);
        // 30 s of calls, one every 33 333 us.
        for i in 0..900u64 {
            f.diag
                .calls
                .note(10_000_000 + i * 33_333, Some(rot(i as f32 * 0.01)));
        }
        f.diag.timer.note(10_100_000, Some(rot(0.0)));
        f.diag.timer.note(10_700_000, Some(rot(1.0)));
        assert!(f.report(39_999_999, false).is_none());
        let line = f.report(40_000_000, false).unwrap();
        assert!(line.starts_with("vr diag 30.0s rotation_by=every_call | calls 30.0/s n=900 gap_us min/avg/max=33333/33333/33333 gp_changed=899/899"), "{line}");
        assert!(
            line.contains(
                "| timer 0.1/s n=2 gap_us min/avg/max=600000/600000/600000 gp_changed=1/1"
            ),
            "{line}"
        );
        // A new window: counts start over, the last samples stay.
        assert_eq!(
            (f.diag.calls.n, f.diag.since_us, f.diag.calls.last_us),
            (0, 40_000_000, 10_000_000 + 899 * 33_333)
        );
        std::println!("{line}");
    }

    #[test]
    fn last_report_when_vr_goes_off() {
        let rot = |yaw: f32| Rotation {
            pitch: 0.0,
            roll: 0.0,
            yaw,
        };
        let mut f = Frame::new();
        f.start(10_000_000);
        for i in 0..60u64 {
            f.diag.calls.note(10_000_000 + i * 33_333, Some(rot(0.0)));
        }
        // Too short a window: nothing.
        assert!(f.report(10_999_999, true).is_none());
        let line = f.report(12_000_000, true).unwrap();
        assert!(
            line.starts_with("vr diag 2.0s (vr off) rotation_by=every_call | calls 30.0/s n=60"),
            "{line}"
        );
        // Off in the settings: never.
        let mut g = Frame::new();
        g.config.diag = false;
        g.start(10_000_000);
        assert!(g.report(50_000_000, true).is_none() && g.report(50_000_000, false).is_none());
    }

    #[test]
    fn arms_pause_in_vehicle_and_when_fallen_unless_overridden() {
        assert_eq!(
            arm_pause(true, false, false, false, false),
            ArmPause::Active
        );
        assert_eq!(
            arm_pause(false, false, false, false, false),
            ArmPause::Vehicle
        );
        assert_eq!(
            arm_pause(false, true, false, false, false),
            ArmPause::Active
        );
        assert_eq!(
            arm_pause(false, false, false, true, false),
            ArmPause::Active
        );
        assert_eq!(arm_pause(true, false, true, false, false), ArmPause::Fallen);
        assert_eq!(arm_pause(true, false, true, false, true), ArmPause::Active);
        assert_eq!(arm_pause(false, true, true, false, false), ArmPause::Fallen);
        // Vehicle check wins over fallen when unarmed and neither override is set.
        assert_eq!(
            arm_pause(false, false, true, false, false),
            ArmPause::Vehicle
        );
        // Even with arms_in_vehicle enabled, fallen still pauses unless arms_on_fall is set.
        assert_eq!(arm_pause(false, false, true, true, false), ArmPause::Fallen);
    }

    #[test]
    fn hide_body_during_fall_unless_disabled_or_lost_screen() {
        assert!(!should_hide_body(false, true, false, false));
        assert!(should_hide_body(false, true, false, true));
        assert!(!should_hide_body(false, false, false, true));
        assert!(should_hide_body(true, false, false, false));
        assert!(!should_hide_body(true, true, true, true));
    }

    #[test]
    fn urgent_reattach_fires_on_large_posture_shifts() {
        let base = Vec3::new(0.0, 0.10, 0.65);
        // First attach always runs.
        assert!(should_reattach(None, base, 0, true, true));
        // Tiny move (< 2 mm) never reattaches.
        assert!(!should_reattach(
            Some(base),
            base + Vec3::new(0.0, 0.0, 0.001),
            5_000_000,
            true,
            true
        ));
        // Normal bob (12 cm on foot) waits for the 1 s cooldown in rare mode.
        let bob = base + Vec3::new(0.0, 0.0, 0.12);
        assert!(!should_reattach(Some(base), bob, 300_000, true, true));
        assert!(should_reattach(
            Some(base),
            bob,
            FOOT_REATTACH_US,
            true,
            true
        ));
        // Large shift (25 cm, e.g. ducking into a car) reattaches after the short urgent cooldown.
        let duck = base - Vec3::new(0.0, 0.0, 0.25);
        assert!(!should_reattach(Some(base), duck, 50_000, true, true));
        assert!(should_reattach(
            Some(base),
            duck,
            REATTACH_URGENT_US,
            true,
            true
        ));
        // Non-rare (Attach) mode always reattaches past 2 mm.
        assert!(should_reattach(
            Some(base),
            base + Vec3::new(0.0, 0.0, 0.01),
            0,
            true,
            false
        ));
    }

    #[test]
    fn vehicle_uses_closer_clip_and_lower_eyes() {
        let cfg = Config::DEFAULT;
        assert!(cfg.near_clip_for(true) < cfg.near_clip_for(false));
        assert!(cfg.eye_offset_for(false).1 < cfg.eye_offset_for(true).1);
    }
}
