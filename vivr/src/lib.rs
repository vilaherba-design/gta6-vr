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
//! mod is not turning the camera with the head (VR off here, menus; cutscenes: scene.rs).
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
//! | `simulate_move` | Ctrl+Alt+N | With the simulated head: scripted headset movement on / off |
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
//! the player's ped while fallen / ragdolling even if `hide_body` is off), `snap_turn` (0: degrees
//! a flick of the right stick turns the view at once on foot, see snap.rs; 0 = smooth turn),
//! `sharp` (true: no motion blur, depth of field, vignette, chromatic aberration, grain or lens
//! distortion while VR is on, see sharp.rs), `postfx` (false; true: the game's motion blur off by its own
//! settings manager while VR is on, which can close the game, see postfx.rs), `rt_ab` (0: seconds a phase of the ray-tracing
//! test, postfx.rs) and `rt_ab_rounds` (3).
//! Booleans take true/false,
//! 1/0, si/no, yes/no, on/off or verdadero/falso, any case; numbers take a decimal point or a
//! decimal comma. The settings in effect are logged when the mod starts.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod action;
mod adjust;
mod airfire;
mod arsenal;
mod barrels;
mod blade;
mod body;
mod bodysize;
mod bump;
mod cadence;
mod camfind;
mod car;
mod carhands;
mod carry;
mod climb;
mod door;
mod eyes;
mod fingers;
mod follow;
mod food;
mod force;
mod gate;
mod gauges;
mod grab;
mod ground;
mod guide;
mod handback;
mod hands;
mod head;
mod holster;
mod horn;
mod inputs;
mod kick;
mod lamps;
mod lead;
mod lens;
mod limp;
mod lookback;
mod magazine;
mod memok;
mod menulaser;
mod minigame;
mod near;
mod offhand;
mod pedask;
mod people;
mod phone;
mod pose;
mod postfx;
mod probe;
mod props;
mod recoil;
mod relay;
mod reload;
mod ride;
mod roomstep;
mod scan;
mod scene;
mod scope;
mod screen;
mod settled;
mod sharp;
mod sidestep;
mod snap;
mod spanish;
mod spread;
mod stock;
mod strafe;
mod strike;
mod swim;
mod synced;
mod throw;
mod tool;
mod twohand;
mod viewport;
mod vrmenu;
mod wall;
mod watch;
mod wheel;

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

/// balas1: a weapon already carried gets no rounds from `give_weapon` (the inventory only adds
/// ammo with a new weapon): top the rounds carried up to 60 and fill the clip. Errors only logged.
fn top_up_ammo(me: &viper::Ped<'_>, w: viper::Weapon, who: &str) {
    let had = me.ammo(w);
    if had.as_ref().map_or(true, |&n| n < 60) {
        let set = me.set_ammo(w, 60);
        let fill = me.fill_clip(w);
        viper::log!(
            "{who}: ammo for {:#010x} was {:?}, set to 60: {:?}, clip filled: {:?}",
            w.hash(),
            had,
            set,
            fill
        );
    }
}
/// giro2: calls with the body held to the head under the player's aim.
pub static AIM_HEAD_N: AtomicU32 = AtomicU32::new(0);
/// giro3: calls with the armed body eased to the head while standing.
pub static TORSO_N: AtomicU32 = AtomicU32::new(0);
/// giro2: how long after a shot the body is held to the head.
const SHOT_HOLD_US: u64 = 1_500_000;

// ---- giro3: armed, the body follows the head (and the gun hand) all the time, eased ----

/// The right hand seen from the head (world): heading (radians) and how far out flat (m), f32
/// bits, and when (us).
static HAND_YAW: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static HAND_US: AtomicU64 = AtomicU64::new(0);
/// 0.9.146 (`aim_hold`): how long after a trigger goes down the game's own camera turn is kept
/// off the view (us), a trigger counting as down from this far, the right stick at rest below
/// this push and for this long (us), and a larger turn in one call taken as a jump of another
/// kind (radians), left alone.
const AIM_HOLD_US: u64 = 1_000_000;
const AIM_TRIGGER_ON: f32 = 0.5;
const AIM_STICK_REST: f32 = 0.15;
const AIM_STICK_QUIET_US: u64 = 300_000;
const AIM_MAX_STEP: f32 = 1.2;
/// 0.9.162: a turn this big in one call is a cut of the game's camera, never the stick (radians);
/// it is kept off the view this long after a trigger went down (us), and while an earlier kept
/// turn has not come round. Two reached the view in a player's log: 112 deg just after the first
/// second, and 69 deg with the stick let go a moment before. Calls further apart than
/// `AIM_GAP_US` are not compared (a scene or a loading in between).
const AIM_JUMP: f32 = 0.35;
const AIM_JUMP_US: u64 = 6_000_000;
const AIM_GAP_US: u64 = 500_000;

/// Whether a turn `d` of the game's camera is kept off the view. `open`: within `AIM_HOLD_US` of
/// a trigger; `quiet`: the right stick at rest; `since_us`: since a trigger last went down;
/// `kept`: what is still off from earlier turns.
fn aim_keeps(d: f32, open: bool, quiet: bool, since_us: u64, kept: f32) -> bool {
    let cut = d.abs() > AIM_JUMP && (since_us < AIM_JUMP_US || kept.abs() > AIM_JUMP);
    d.is_finite() && (cut || open && quiet)
}
static EASE_US: AtomicU64 = AtomicU64::new(0);
/// How fast the body comes round: the time constant of the easing (s).
const TORSO_TAU_S: f32 = 0.18;
/// The right hand counts from this far out (m), fully (`TORSO_HAND_W`) from `TORSO_HAND_FULL_M`.
const TORSO_HAND_FROM_M: f32 = 0.20;
const TORSO_HAND_FULL_M: f32 = 0.40;
const TORSO_HAND_W: f32 = 0.5;

/// `steady_view`: the turn kept off the view after the game's camera turned by `d` (radians) by
/// itself; a jump of another kind is left alone.
fn steady(off: f32, d: f32) -> f32 {
    if d.is_finite() && d.abs() < AIM_MAX_STEP {
        wrap_angle(off - d)
    } else {
        off
    }
}

/// (0.9.191) Whether a cut of the game's camera from the heading `from` to `to` put it where the
/// player looks (`look`): the game takes its camera there as it starts to aim (seen at a rifle's
/// scope: 96, 97, 97 and 76 deg, each to within 4 deg of the look). The view hangs from that camera
/// and would turn as much again, away from what the player aims at.
fn cut_to_look(from: f32, to: f32, look: f32) -> bool {
    let (before, after) = (wrap_angle(from - look).abs(), wrap_angle(to - look).abs());
    after < CUT_TO_LOOK && after < before * 0.5
}
/// The barrel at a scope, or an aim just begun, may be this far from the head's look (radians).
const CUT_TO_LOOK: f32 = 0.35;

/// Where an armed body should face: the head's heading, pulled towards the gun hand held out
/// ahead (within 90 deg of the head).
fn torso_target(face: f32, now: u64) -> f32 {
    if now.saturating_sub(HAND_US.load(Ordering::Relaxed)) > 200_000 {
        return face;
    }
    let hy = f32::from_bits(HAND_YAW[0].load(Ordering::Relaxed));
    let d = f32::from_bits(HAND_YAW[1].load(Ordering::Relaxed));
    let off = wrap_angle(hy - face);
    if !(hy.is_finite() && d.is_finite() && off.is_finite())
        || off.abs() > core::f32::consts::FRAC_PI_2
    {
        return face;
    }
    let w = ((d - TORSO_HAND_FROM_M) / (TORSO_HAND_FULL_M - TORSO_HAND_FROM_M)).clamp(0.0, 1.0)
        * TORSO_HAND_W;
    wrap_angle(face + off * w)
}

/// One step of easing the body's heading `from` towards `to` (radians).
fn torso_ease(from: f32, to: f32, now: u64) -> f32 {
    let last = EASE_US.swap(now, Ordering::Relaxed);
    if !from.is_finite() {
        return to;
    }
    let dt = (now.saturating_sub(last) as f32 / 1.0e6).clamp(0.0, 0.1);
    let k = 1.0 - libm::expf(-dt / TORSO_TAU_S);
    wrap_angle(from + wrap_angle(to - from) * k)
}
/// The viewport hook was asked for (lead.rs).
static LEAD_HOOK: AtomicBool = AtomicBool::new(false);
/// The hook of the view's shape was asked for (viewport.rs, 0.9.190).
static SHAPE_HOOK: AtomicBool = AtomicBool::new(false);
static LENS_HOOKS: AtomicBool = AtomicBool::new(false);
/// Whether the lamps' detour was tried (lamps.rs).
static LAMPS_HOOK: AtomicBool = AtomicBool::new(false);
static SCREEN_HOOK: AtomicBool = AtomicBool::new(false);
/// 0.9.158: when the script last said the body may turn to the view (us; 0: it may not).
static TURN_OK_US: AtomicU64 = AtomicU64::new(0);
/// ... and how long that holds (us): the script runs about six times per second.
const TURN_OK_FOR_US: u64 = 700_000;
/// Whether nothing solid is near enough to be met by the body going round the eyes: else it turns
/// on its own spot (put into a wall or a car, the game throws the character out).
static TURN_ROOM: AtomicBool = AtomicBool::new(false);
/// The eye point on the ped now (its axes, flat; f32 bits), for the script to look round it.
static TURN_EYE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Room kept for the body round its middle (m), and how far under the middle it is looked for (m:
/// between the knees and the hips, so that bonnets and low walls count).
const TURN_BODY_M: f32 = 0.40;
const TURN_LOOK_DOWN_M: f32 = 0.35;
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
/// (alc1) How fast the push ahead while moving ([`Config::run_forward`]) comes and goes (m/s).
const RUN_PUSH_MPS: f32 = 0.6;
/// The push ahead applied now (m, bits).
static RUN_PUSH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// `v` within `lo..=hi`. `f32::clamp` panics when the limits cross or are not numbers, and a panic
/// closes the game: limits worked out from the game's bones or guns go through here (then `lo`,
/// or 0 when that is no number).
pub(crate) fn within(v: f32, lo: f32, hi: f32) -> f32 {
    if lo <= hi {
        v.clamp(lo, hi)
    } else if lo.is_finite() {
        lo
    } else {
        0.0
    }
}

/// The push ahead now: a step of at most what `dt` seconds allow towards `want`.
fn run_push(want: f32, dt: f32) -> f32 {
    let now = f32::from_bits(RUN_PUSH.load(core::sync::atomic::Ordering::Relaxed));
    let step = RUN_PUSH_MPS * dt.clamp(0.0, 0.1);
    let next = if now.is_finite() && want.is_finite() {
        now + (want - now).clamp(-step, step)
    } else {
        0.0
    };
    RUN_PUSH.store(next.to_bits(), core::sync::atomic::Ordering::Relaxed);
    next
}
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
    /// The distance between the eyes the headset gives (m; 0: not known).
    ipd: f32,
}

/// The shape (width over height, as tangents) of the view the headset asks the game to draw. Host
/// 0.5.51 or later says a narrower one than 16:9 when it can show it (`square_view`).
fn shape_of(p: &Pose) -> Option<f32> {
    let [left, right, up, down] = p.fov_left.map(libm::tanf);
    let (w, h) = (right - left, up - down);
    (p.flags & FLAG_FOV != 0 && w > 0.1 && h > 0.1).then(|| w / h)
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
        gate::set_block(self.base);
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
                ipd: self.rdf(52),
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
/// VRH1 flag (host 0.4.3 or later): the right controller's stick is at offset 112 (x, f32) and
/// 116 (y, f32), -1 to 1, x to the right.
const HANDS_STICK: u32 = 1 << 16;
/// VRH1 flag (host 0.5.40): the left grip is the game's LB (the right stick was pressed with it).
const HANDS_WHEEL: u32 = 1 << 19;
/// VRH1 flag (host 0.5.77): the left hand holds the steering wheel (its grip is not told then).
const HANDS_STEERS: u32 = 1 << 20;
/// VRH1 flag (host 0.5.82): the direction pad is held down: the game shows its markers.
const HANDS_MAP: u32 = 1 << 21;
/// Held this long the view is given up for the wheel: a short press only draws or puts away.
const WHEEL_AFTER_US: u64 = 250_000;

/// Where the two controllers are (left, right), from the host (0.3 or later): `None` for a hand
/// the headset cannot place. Same space as the head's pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hands {
    pos: [Option<[f32; 3]>; 2],
    /// How each controller is turned (its grip pose, a quaternion x y z w), for a hand placed.
    rot: [Option<[f32; 4]>; 2],
    /// Each controller's trigger, grip and buttons (dedos; `None`: not sent).
    buttons: [Option<Buttons>; 2],
}

/// A controller's trigger and grip (0 to 1) and its buttons' bits (VRH1 hand+36, fingers.rs
/// `BTN_*` / `TOUCH_*`; `None` from a host that does not send them).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Buttons {
    trigger: f32,
    grip: f32,
    bits: Option<u32>,
}

/// VRH1 flag (host "dedos"): each hand's u32 at hand+36 holds its buttons.
const HANDS_BUTTONS: u32 = 1 << 17;

/// B held this long (us) in a seat ducks; let go, the body is up again after this.
const DUCK_HELD_US: u64 = 200_000;
const DUCK_UP_US: u64 = 1_200_000;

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

    /// The right controller's stick, sideways (-1 left to 1 right), if the host publishes it
    /// (0.4.3 or later) and the hands are fresh.
    fn right_stick(&mut self, now: u64) -> Option<f32> {
        self.right_stick_both(now).map(|[x, _]| x)
    }

    /// The same stick both ways: x to the right, y ahead.
    fn right_stick_both(&mut self, now: u64) -> Option<[f32; 2]> {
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
            let at = [112, 116].map(|o| f32::from_bits(self.rd32(o)));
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
            return (flags & HANDS_STICK != 0 && at.iter().all(|v| v.is_finite()))
                .then_some(at.map(|v| v.clamp(-1.0, 1.0)));
        }
        None
    }

    /// The hands now, if the host is publishing them.
    /// One controller's grip (0 to 1), straight from the block (holster.rs); `None` without it.
    fn grip(&self, k: usize) -> Option<f32> {
        if self.base == 0 || self.rd32(0) != HANDS_MAGIC {
            return None;
        }
        Some(f32::from_bits(self.rd32(32 + 40 * k.min(1) + 32))).filter(|g| g.is_finite())
    }

    /// The buttons pressed on one controller, straight from the block (fingers.rs `BTN_*`; none
    /// from a host that does not send them).
    fn pressed(&self, k: usize) -> u32 {
        if self.base == 0
            || self.rd32(0) != HANDS_MAGIC
            || self.rd32(12) & HANDS_BUTTONS == 0
            || viper_rt::sys::now_ms().saturating_sub(self.last_change_ms) > STALE_MS
        {
            return 0;
        }
        self.rd32(32 + 40 * k.min(1) + 36)
    }

    /// The left grip is the game's LB now (host 0.5.40): the weapon wheel, once held.
    fn wheel(&self) -> bool {
        self.base != 0 && self.rd32(0) == HANDS_MAGIC && self.rd32(12) & HANDS_WHEEL != 0
    }

    /// Down is held on the direction pad (host 0.5.82): the markers in the world, once held.
    fn map(&self) -> bool {
        self.base != 0 && self.rd32(0) == HANDS_MAGIC && self.rd32(12) & HANDS_MAP != 0
    }

    /// The left hand holds the steering wheel (host 0.5.77).
    fn steers(&self) -> bool {
        self.base != 0 && self.rd32(0) == HANDS_MAGIC && self.rd32(12) & HANDS_STEERS != 0
    }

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
            let pressed = |i: usize| {
                let b = 32 + 40 * i;
                (
                    f32::from_bits(self.rd32(b + 28)),
                    f32::from_bits(self.rd32(b + 32)),
                    self.rd32(b + 36),
                )
            };
            let pressed = [pressed(0), pressed(1)];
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
            let buttons = |i: usize| {
                let (trigger, grip, bits) = pressed[i];
                let sent = flags & HANDS_BUTTONS != 0;
                (sent || (flags >> (8 * i)) & 1 != 0).then_some(Buttons {
                    trigger,
                    grip,
                    bits: sent.then_some(bits),
                })
            };
            return Some(Hands {
                pos: [placed(0), placed(1)],
                rot: [rot(0), rot(1)],
                buttons: [buttons(0), buttons(1)],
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
/// Snap turn (snap.rs; host 0.4.3 or later): the host keeps the right stick's sideways push
/// from the game and gives it `turn_rx` (offset 28, i32) instead.
const GAME_SNAP: u32 = 1 << 2;
/// (Bits 3 and 4: the holsters, holster.rs.) 0.9.87: VR is on, the player is on foot (not in a
/// vehicle) and the VR menu is closed: the host (0.5.4, `move_dir = hand`) turns the controllers'
/// left stick so that it walks where the left hand points.
const GAME_ON_FOOT: u32 = 1 << 5;
/// The view is about to jump (getting in or out of a vehicle, car.rs): the host (0.5.5) fades to
/// black for a moment.
const GAME_FADE: u32 = 1 << 6;
/// 0.9.107 (roomstep.rs, host 0.5.7): the player walked in the room: the host gives the game's
/// left stick the push at offsets 44 (x, right) and 48 (y, ahead), i32 -32767..32767, while the
/// controllers' own left stick is at rest.
const GAME_ROOM_STEP: u32 = 1 << 7;
/// 0.9.150 (host 0.5.23 / puente.3): VR is on, the player is on foot with empty hands (no weapon,
/// not even a melee one), the arms follow the controllers and the VR menu is closed: the host
/// gives the game no RT from the controllers' triggers (they close the hands into fists here,
/// fingers.rs) and presses RT for a moment when a hand with its trigger held swings fast (a
/// punch), with a buzz in that controller. LT goes to the game as ever (talk, pick up, aim).
const GAME_FISTS: u32 = 1 << 9;
// 0.9.230 (host 0.5.130): `GAME_FISTS` with `GAME_AT_WHEEL` (car.rs), which never go together
// otherwise: the mod itself hits with the fists (strike.rs), and the host presses nothing for them.
/// 0.9.204 (host 0.5.111): with `GAME_NO_FIRE` (action.rs) as well, the hand is not empty but holds
/// a knife or a bat (blade.rs): the right hand alone swings it, and nothing is a fist.
/// (An older host takes both for fists that swing: the right one hits just the same.)
const GAME_BLADE: u32 = GAME_FISTS | action::GAME_NO_FIRE;
/// 0.9.180: the player sits in a vehicle, and (host 0.5.42) that this mod says so: "not on foot"
/// alone is not a seat (a scene, a load, the first calls after VR is turned on).
const GAME_IN_VEHICLE: u32 = 1 << 8;
const GAME_SEAT_TOLD: u32 = 1 << 25;
/// 0.9.164 (host 0.5.32): the player has the phone out (phone.rs): the host makes the controllers'
/// right stick the direction pad and leaves B as it is.
const GAME_PHONE: u32 = 1 << 10;
/// 0.9.166 (host 0.5.33): swimming, or something to eat in the hand: the right grip goes to the game as RB (dive, eat) even with
/// `right_grip = false`.
const GAME_RB: u32 = 1 << 11;
/// 0.9.167 (host 0.5.34): on foot but using something (a cash machine...): the buttons are the
/// game's own, B is B (leave).
const GAME_USING: u32 = 1 << 12;
/// 0.9.168 (host 0.5.36): on foot, the phone comes out or goes away: B is kept from the game (it
/// crouches then, and a B too many on closing the phone left the player crouched).
const GAME_NO_B: u32 = 1 << 13;
/// (0.9.200, host 0.5.104) A cutscene of the game's, drawn around the head (scene.rs).
const GAME_SCENE: u32 = 1 << 31;
const FILE_MAP_WRITE: u32 = 0x0002;

/// What this mod did with the pose, for the host (which makes the block): written on every call
/// that turns the camera. One writer at a time: only reached through [`FRAME`].
struct GameLink {
    base: usize,
    next_try_ms: u64,
    calls: u32,
    /// Set when the block was just opened (the caller logs it, outside the lock).
    just_opened: bool,
    /// The room step's push for the host (roomstep.rs), XInput axes.
    step: Option<[i16; 2]>,
}

impl GameLink {
    const fn new() -> Self {
        Self {
            base: 0,
            next_try_ms: 0,
            calls: 0,
            just_opened: false,
            step: None,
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
        viewport::set_game_block(self.base);
        // 0.9.143: the host's camera block (host 0.5.19 or later; none with an older host).
        let mut cam: alloc::vec::Vec<u16> = "Local\\VivrCam1".encode_utf16().collect();
        cam.push(0);
        let hc = unsafe { open(access, 0, cam.as_ptr()) };
        if !hc.is_null() {
            let vc = unsafe { map(hc, access, 0, 0, viewport::CAM_SIZE) };
            if !vc.is_null() {
                viewport::set_cam_block(vc as usize);
            }
        }
        // 0.9.180: the host's block for the rings of light (host 0.5.42 or later).
        let mut marks: alloc::vec::Vec<u16> = guide::NAME.encode_utf16().collect();
        marks.push(0);
        let hm = unsafe { open(access, 0, marks.as_ptr()) };
        if !hm.is_null() {
            // (All there is of it: a host before 0.5.167 made it smaller.)
            let vm = unsafe { map(hm, access, 0, 0, 0) };
            if !vm.is_null() {
                guide::set_block(vm as usize);
            }
        }
        // 0.9.258: what the watch on the wrist shows (host 0.5.167 or later).
        let mut watch: alloc::vec::Vec<u16> = gauges::NAME.encode_utf16().collect();
        watch.push(0);
        let hw = unsafe { open(access, 0, watch.as_ptr()) };
        if !hw.is_null() {
            let vw = unsafe { map(hw, access, 0, 0, gauges::SIZE) };
            if !vw.is_null() {
                gauges::set_block(vw as usize);
            }
        }
        // 0.9.247: the laser on the game's menus (host 0.5.151 or later).
        let mut laser: alloc::vec::Vec<u16> = menulaser::NAME.encode_utf16().collect();
        laser.push(0);
        let hl = unsafe { open(access, 0, laser.as_ptr()) };
        if !hl.is_null() {
            let vl = unsafe { map(hl, access, 0, 0, menulaser::SIZE) };
            if !vl.is_null() {
                menulaser::set_block(vl as usize);
            }
        }
    }

    fn rd32(&self, off: usize) -> u32 {
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }

    fn wr32(&self, off: usize, v: u32) {
        unsafe { core::ptr::write_volatile((self.base + off) as *mut u32, v) }
    }

    fn put(&self, flags: u32, seq: u32, fov: f32, turn_rx: i16) {
        // The pose the camera now has, for the viewport's stamp (viewport.rs).
        viewport::set_applied_seq(if flags & GAME_HEAD_DRIVEN != 0 {
            seq
        } else {
            0
        });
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
        self.wr32(28, i32::from(turn_rx) as u32);
        let step = self.step.filter(|_| flags != 0);
        let [sx, sy] = step.unwrap_or([0, 0]);
        self.wr32(44, i32::from(sx) as u32);
        self.wr32(48, i32::from(sy) as u32);
        if step.is_some() {
            self.wr32(12, flags | GAME_ROOM_STEP);
        }
        core::sync::atomic::fence(Ordering::SeqCst);
        self.wr32(8, s.wrapping_add(1));
    }

    /// One call turned the camera: with the headset pose `seq` (`driven`) or without it.
    /// `turn_rx`: snap turn on, with the right stick's sideways push the game is to see.
    fn turned(
        &mut self,
        now: u64,
        driven: bool,
        seq: u32,
        fov: f32,
        strafe: bool,
        turn_rx: Option<i16>,
        on_foot: bool,
        seated: bool,
        fists: bool,
        blade: bool,
    ) {
        self.try_open(now);
        self.calls = self.calls.wrapping_add(1);
        let now_us = viper_rt::sys::now_us();
        let phone = phone::out(now_us);
        // Fishing, that stick pulls at the fish: a step in the room walks nobody into the water.
        if tool::fishing(now_us) {
            self.step = None;
        }
        let strafe = if strafe { GAME_STRAFE } else { 0 }
            | GAME_SEAT_TOLD
            | if seated { GAME_IN_VEHICLE } else { 0 }
            | if on_foot { GAME_ON_FOOT } else { 0 }
            | if on_foot && fists { GAME_FISTS } else { 0 }
            | if on_foot && fists && strike::hits(now_us) {
                car::GAME_AT_WHEEL
            } else {
                0
            }
            | if on_foot && blade { GAME_BLADE } else { 0 }
            | if phone { GAME_PHONE } else { 0 }
            // (0.9.269) Without the phone: fishing, and with GAME_USING it says so; or at the binoculars,
            // where the right stick is their zoom. The host keeps the right grip, closed on them.
            | if on_foot
                && (phone && pedask::HELD_UP.just_no()
                    || tool::fishing(now_us)
                    || tool::looking(now_us))
            {
                GAME_NO_B
            } else {
                0
            }
            | if pedask::SWIMMING.yes(now_us) || !phone && pedask::HOLDING.yes(now_us) {
                GAME_RB
            } else {
                0
            }
            // (0.9.269) Fishing, the sticks and buttons are the game's (tool.rs).
            // (0.9.272) The triggers and buttons in a minigame that the game does not tell (minigame.rs).
            | if on_foot
                && (pedask::ROAMING.no(now_us)
                    || pedask::LADDER.yes(now_us)
                    || tool::fishing(now_us)
                    || minigame::plays(now_us))
            {
                GAME_USING
            } else {
                0
            };
        let snap = if turn_rx.is_some() { GAME_SNAP } else { 0 };
        let rx = turn_rx.unwrap_or(0);
        let strafe = strafe
            | holster::flags(viper_rt::sys::now_us())
            | grab::flags()
            | food::flags(viper_rt::sys::now_us())
            | strike::flags(now_us)
            | horn::flags(now_us, seated && !on_foot)
            | kick::flags()
            | action::flags(now_us)
            | twohand::flags(now_us)
            | ride::flags(now_us)
            | if on_foot { throw::flags(now_us) | ground::flags(now_us) } else { 0 }
            | wheel::flags()
            // (Just out of a car the wheel's word may linger: with the fists it means another thing.)
            | if on_foot { 0 } else { car::flags(now_us) };
        let strafe = strafe
            | if car::fading(viper_rt::sys::now_us()) {
                GAME_FADE
            } else {
                0
            };
        wheel::watch(now_us, holster::left_grip(), strafe);
        if driven {
            self.put(GAME_HEAD_DRIVEN | strafe | snap, seq, fov, rx);
        } else {
            self.put(strafe | snap, 0, fov, rx);
        }
    }

    /// One call of a cutscene drawn around the head (scene.rs), with the headset pose `seq` (0:
    /// without it): nothing of the player's is asked of the host meanwhile.
    fn scene(&mut self, now: u64, seq: u32, fov: f32) {
        self.try_open(now);
        self.calls = self.calls.wrapping_add(1);
        self.step = None;
        let driven = if seq != 0 { GAME_HEAD_DRIVEN } else { 0 };
        self.put(driven | GAME_SCENE | GAME_SEAT_TOLD, seq, fov, 0);
    }

    /// The camera is no longer turned from here (VR off, camera gone, mod unloading).
    fn stopped(&mut self) {
        self.step = None;
        guide::publish(0, core::iter::empty());
        self.put(0, 0, 0.0, 0);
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

/// Where the camera was drawn (`drawn`, world) from the ped `ped`, in its axes: a moving
/// vehicle does not count as the eyes jumping.
fn eye_on_ped(ped: usize, drawn: Vec3) -> Vec3 {
    // SAFETY: `ped` is the live local player ped (checked by the callers).
    let (at, b) = unsafe {
        (
            viper_rt::engine::position(ped),
            viper_rt::engine::basis(ped),
        )
    };
    car::to_frame(b, drawn - at)
}

/// The player lies on the ground (a ragdoll: its axes lie down with it), not swimming.
fn lying_down(ped: usize, on_foot: bool, now_us: u64) -> bool {
    // SAFETY: `ped` is the live local player ped (checked by the callers).
    on_foot
        && !pedask::SWIMMING.yes(now_us)
        && lead::lying(unsafe { viper_rt::engine::basis(ped) }[2].z)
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
/// Where the eyes sit from the point the head turns about (the neck), in the headset's own axes
/// (+Y up, -Z ahead), metres.
const NECK_TO_EYES: [f32; 3] = [0.0, 0.11, -0.09];
/// After how long without a place from the headset (taken off) where the player stands is
/// taken again once it gives one.
const POSITION_LOST_US: u64 = 500_000;

/// The simulated headset movement's neck height when no standing place is known yet (OpenXR
/// LOCAL metres; only the movement from it counts).
const SIM_STAND_NECK_Y: f32 = 1.5;

/// The simulated headset movement `t` seconds after it was switched on: rounds of 8 s like
/// the body's own test. 0-4 s straight down and up again (0.45 m at 2 s), 4-6 s forward
/// 0.25 m and back, 6-8 s right 0.20 m and back; each leg 0.5 - 0.5 cos. Forward and right
/// are the headset's own at `yaw` (about +Y, as the simulated head turns); OpenXR axes.
fn sim_move_offset(t: f32, yaw: f32) -> [f32; 3] {
    let bump = |x: f32| 0.5 - 0.5 * libm::cosf(core::f32::consts::TAU * x);
    let t = t.max(0.0);
    let r = t - 8.0 * libm::floorf(t / 8.0);
    let (down, fwd, right) = if r < 4.0 {
        (0.45 * bump(r / 4.0), 0.0, 0.0)
    } else if r < 6.0 {
        (0.0, 0.25 * bump((r - 4.0) / 2.0), 0.0)
    } else {
        (0.0, 0.0, 0.20 * bump((r - 6.0) / 2.0))
    };
    let q = axis_quat(1, yaw);
    let f = xr_rotate(q, [0.0, 0.0, -1.0]);
    let s = xr_rotate(q, [1.0, 0.0, 0.0]);
    [f[0] * fwd + s[0] * right, -down, f[2] * fwd + s[2] * right]
}

/// `v` turned by the quaternion `q` (x, y, z, w).
fn xr_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let c1 = [
        y * v[2] - z * v[1],
        z * v[0] - x * v[2],
        x * v[1] - y * v[0],
    ];
    let c2 = [
        y * c1[2] - z * c1[1],
        z * c1[0] - x * c1[2],
        x * c1[1] - y * c1[0],
    ];
    [
        v[0] + 2.0 * (w * c1[0] + c2[0]),
        v[1] + 2.0 * (w * c1[1] + c2[1]),
        v[2] + 2.0 * (w * c1[2] + c2[2]),
    ]
}

/// Whether a quaternion reads as a turn.
fn xr_turn_ok(q: [f32; 4]) -> bool {
    let n: f32 = q.iter().map(|v| v * v).sum();
    n.is_finite() && (0.9..1.1).contains(&n)
}

/// The neck (the point the head turns about) from the headset's pose (OpenXR LOCAL space).
fn neck_of(p: &Pose) -> [f32; 3] {
    if !xr_turn_ok(p.orient) {
        return [p.pos[0], p.pos[1] - NECK_TO_EYES[1], p.pos[2]];
    }
    let e = xr_rotate(p.orient, NECK_TO_EYES);
    [p.pos[0] - e[0], p.pos[1] - e[1], p.pos[2] - e[2]]
}

/// How far the eyes are from where they would be with the head level (same heading): what
/// looking up or down moves them round the neck (OpenXR axes).
fn eyes_from_level(p: &Pose) -> [f32; 3] {
    if !xr_turn_ok(p.orient) {
        return [0.0; 3];
    }
    let f = xr_rotate(p.orient, [0.0, 0.0, -1.0]);
    let yaw = libm::atan2f(-f[0], -f[2]);
    let level = [0.0, libm::sinf(yaw * 0.5), 0.0, libm::cosf(yaw * 0.5)];
    let a = xr_rotate(p.orient, NECK_TO_EYES);
    let b = xr_rotate(level, NECK_TO_EYES);
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn headset_to_world(v: [f32; 3], body_yaw: f32, body_pitch: f32, center_yaw: f32) -> Vec3 {
    let v = turn(-center_yaw, xr_to_game(v));
    let (s, c) = (libm::sinf(body_pitch), libm::cosf(body_pitch));
    turn(
        body_yaw,
        Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c),
    )
}

/// The inverse of [`headset_to_world`]: a world vector in the headset's space (OpenXR axes).
fn world_to_headset(w: Vec3, body_yaw: f32, body_pitch: f32, center_yaw: f32) -> [f32; 3] {
    let v = turn(-body_yaw, w);
    let (s, c) = (libm::sinf(body_pitch), libm::cosf(body_pitch));
    let v = Vec3::new(v.x, v.y * c + v.z * s, -v.y * s + v.z * c);
    let g = turn(center_yaw, v);
    [g.x, g.z, -g.y]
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

/// The script director's state with no script camera on the screen (`cam_render_state`).
const CAM_STATE_OFF: u32 = 3;
/// How far the character must move (flat) for the point `off` on it (its axes) to stay where it is
/// in the world when it turns from `heading` to `heading + step`.
fn turn_round(off: Vec3, heading: f32, step: f32) -> [f32; 2] {
    let flat = Vec3::new(off.x, off.y, 0.0);
    let d = turn(heading, flat) - turn(heading + step, flat);
    [d.x, d.y]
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
    /// 0.9.158: turned every frame, round the eyes (see [`Frame::turn_body_tick`]), not by the script.
    turn_smooth: bool,
    /// 0.9.158: script cameras switched off under ours: back in the same frame.
    keep_screen: bool,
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
    /// With the gun out in a vehicle, the body does not bend with the game's shot (body.rs).
    veh_hold_body: bool,
    /// Keep arm IK active while fallen / ragdolling (`arms_on_fall`; off by default).
    arms_on_fall: bool,
    /// The hands turn as the controllers do (`hand_turn`). The wrist is `hand_back` m behind the
    /// controller's grip along the fingers and `hand_depth` m towards the back of the hand; and
    /// the hand is turned from the grip by `hand_roll`, `hand_side` and `hand_bend` degrees (see
    /// [`grip_directions`]).
    hand_turn: bool,
    /// 0.9.164: the phone's screen turned to the eyes (phone.rs).
    phone_face: bool,
    /// The fingers follow the controllers (`fingers`; fingers.rs), and the palm's side turned
    /// over by hand (`finger_flip`) if they close the wrong way.
    fingers: bool,
    finger_flip: bool,
    /// (0.9.150) Fists (`fists`, idea from larp-vr 0.9.14-0.9.16, GPL-3.0,
    /// github.com/egaliTechnology/larp-vr): on foot with empty hands, a trigger closes that hand
    /// into a fist and the host (`GAME_FISTS`) turns a fast swing of it into a punch (the pad's
    /// RT for a moment) with a buzz; the triggers' own RT is not given to the game then, LT is.
    fists: bool,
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
    /// The arm posed here also goes into the animation's frame before the game's own pose
    /// solvers read it, so that the clothes the game works out there (the long sleeve) are on
    /// this arm (`arm_early`, on; 0.9.38; also Ctrl+Alt+U).
    arm_early: bool,
    /// With `arm_early`: the game's other animation layers (an idle gesture played over the
    /// standing pose, ...) get the arm too (`arm_early_layers`, on; 0.9.39).
    arm_early_layers: bool,
    /// The arms are bent by the elbows' hinges, learnt from the game's animation: the same arm
    /// whatever pose it starts from (`arm_hinge`, on; 0.9.40).
    arm_hinge: bool,
    /// Whether the game's own arm solver (the animation networks' solver of type 14) may run
    /// for the player while the arms are posed here. Off: it is blocked by the game's own
    /// block flag, so the sleeves and what hangs from the hands stay with the arms
    /// (`arm_game_solver`, off; 0.9.48).
    arm_game_solver: bool,
    /// Whether the game's idle gestures (fidgets, idle variations: arms up, hand to the face...)
    /// may play for the player while the arms are posed here. Off: they are blocked by the game's
    /// own attributes, so the arms stay the player's (`arm_game_idles`, off; 0.9.49).
    arm_game_idles: bool,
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
    /// giro2: under the player's aim with the VR view the body is held to where the head looks
    /// (`aim_body_head`), not left to the game, which turns it to its own camera (only the
    /// stick's heading in VR). Needs `sidestep_armed`.
    aim_body_head: bool,
    /// While VR is on, the game's motion blur, depth of field, vignette, chromatic aberration,
    /// grain and lens distortion are off (sharp.rs).
    sharp: bool,
    /// While VR is on, the game's motion blur is off through its settings manager (postfx.rs: it
    /// can close the game).
    postfx: bool,
    /// The ray-tracing test (postfx.rs): seconds a phase (0: none) and rounds of four phases.
    rt_ab: u32,
    rt_ab_rounds: u32,
    /// The camera leads (0.9.58, lead.rs): on foot it sits at a fixed eye point on the body, not
    /// on the animated head bone; the headset's own movement is put on the viewport
    /// (`head_position`); the character's head turns with the view and is shrunk (`head_hide`).
    camera_lead: bool,
    head_position: bool,
    head_hide: bool,
    /// The body crouches and leans with the headset (body.rs; `body_lean`, on by default).
    body_lean: bool,
    /// Real steps in the room walk the character (roomstep.rs; `room_step`, on by default), once
    /// the headset is `room_step_start` m from the body.
    room_step: bool,
    /// 0.9.159: the character stays under the headset every frame (follow.rs), not step by step.
    room_follow: bool,
    room_step_start: f32,
    /// The body's own test for this many seconds from its first pose after loading (body.rs;
    /// `body_test_s`, 0 = none): it crouches and leans by itself, then does what `body_lean`
    /// says. For a check with no keys and no headset.
    body_test_s: u32,
    /// The body is written into the frames of the other bone maps too (body.rs; `body_layers`,
    /// off by default: the main map only).
    body_layers: bool,
    /// (alc1) The chest turns and the shoulder goes towards a hand the arm does not reach
    /// (body.rs; `reach_help`).
    reach_help: bool,
    /// The camera on the eyes of the game's head bone, the head turned to the view (eyes.rs;
    /// `eye_follow`, experimental, off by default; on foot, with `camera_lead`), followed with these time
    /// constants (s): up and down, to the sides, ahead and back.
    eye_follow: bool,
    eye_follow_up: f32,
    eye_follow_side: f32,
    eye_follow_fwd: f32,
    /// The player's height and arm length (m; 0: measure with Ctrl+Alt+C).
    player_height: f32,
    arm_length: f32,
    /// (0.9.141) The viewport's moves (6DoF offset, alternate eyes) are put on the game's global
    /// camera too, so hair and clothes are drawn in place (viewport.rs).
    global_cam: bool,
    /// 0.9.142: with the alternate eyes, the game's clock stands still for the right eye's
    /// frame (both eyes show the same moment). Test, off by default (synced.rs).
    synced_eyes: bool,
    /// 0.9.157: each frame is drawn for one eye, in turn (`viewport::set_alternate`).
    alternate_eyes: bool,
    /// 0.9.143: inside larp-vr (it shows the game and turns the drawn view by the head itself):
    /// our camera keeps only the body's heading, the head's turn is larp-vr's; the recentre
    /// follows what larp-vr draws, and the viewport's place is not moved (larp-vr does 6DoF).
    larpvr_view: bool,
    /// Snap turn (snap.rs): on foot with the headset, a flick of the right stick turns the view
    /// by this many degrees at once; 0 = the game's smooth turn.
    snap_turn: f32,
    /// In a vehicle (car.rs): the view is the vehicle's (`veh_cockpit`; false = the old way, the
    /// game's chase camera and the head bone), with this much of its pitch and roll
    /// (`veh_tilt`, 0 to 1); the headset moves the picture in the cabin (`veh_lean`); getting in
    /// and out, the picture follows the head bone smoothly (`veh_follow`).
    veh_cockpit: bool,
    veh_tilt: f32,
    veh_lean: bool,
    veh_follow: bool,
    /// A short fade to black when the view jumps getting in or out (car.rs; host 0.5.5). Off by
    /// default: the view keeps its heading instead (`veh_keep_view`), and the difference goes
    /// away as the head turns (`veh_turn_gain`, 0 to 0.4) and, on foot, by turning the game's
    /// camera under the view.
    veh_fade: bool,
    veh_keep_view: bool,
    veh_turn_gain: f32,
    /// Sitting down, the view comes round with the body at most this fast (degrees a second;
    /// 0 = only as the head turns).
    veh_sit_turn: f32,
    /// 0.9.146: on foot, the game's own turn of its camera right after a trigger is pressed (its
    /// aim, about 15 degrees) is kept off the view (the view stays; it comes round as the head
    /// turns, as after getting out of a vehicle). false = as before.
    aim_hold: bool,
    /// 0.9.151: VR comes back by itself after the player died (`back_after_death`).
    back_on_respawn: bool,
    /// 0.9.151: on foot, only the head and the right stick turn the view (see `steady_tick`).
    steady_view: bool,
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
        turn_smooth: true,
        keep_screen: true,
        head_move: HeadMove::Rare,
        run_forward: DEFAULT_RUN_FORWARD,
        lead_frames: DEFAULT_LEAD_FRAMES,
        auto_lead: true,
        head_root: true,
        arms: true,
        arms_in_vehicle: false,
        veh_hold_body: true,
        arms_on_fall: false,
        strafe: true,
        sidestep: None,
        sidestep_armed: true,
        aim_body_head: true,
        sharp: true,
        postfx: false,
        rt_ab: 0,
        rt_ab_rounds: 3,
        camera_lead: true,
        head_position: true,
        head_hide: true,
        body_lean: true,
        room_step: true,
        room_follow: true,
        room_step_start: 0.30,
        body_test_s: 0,
        body_layers: false,
        reach_help: true,
        eye_follow: false,
        eye_follow_up: 0.25,
        eye_follow_side: 0.35,
        eye_follow_fwd: 0.12,
        player_height: 0.0,
        arm_length: 0.0,
        global_cam: true,
        synced_eyes: false,
        alternate_eyes: false,
        larpvr_view: false,
        snap_turn: 0.0,
        veh_cockpit: true,
        veh_tilt: 1.0,
        veh_lean: true,
        veh_follow: true,
        veh_fade: false,
        veh_keep_view: true,
        veh_turn_gain: 0.15,
        veh_sit_turn: 90.0,
        aim_hold: true,
        steady_view: true,
        back_on_respawn: true,
        hand_turn: true,
        phone_face: true,
        fingers: true,
        finger_flip: false,
        fists: true,
        hand_back: DEFAULT_HAND_BACK,
        hand_depth: DEFAULT_HAND_DEPTH,
        hand_tune: [0.0; 3],
        shoulder_follow: 1.0,
        clothes_follow: true,
        arm_frame: true,
        body_follow: true,
        twin_follow: true,
        arm_follow: false,
        arm_early: true,
        arm_early_layers: true,
        arm_hinge: true,
        arm_game_solver: false,
        arm_game_idles: false,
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
            turn_smooth: bool_setting(m, "turn_smooth", true),
            keep_screen: bool_setting(m, "keep_screen", true),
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
            veh_hold_body: bool_setting(m, "veh_hold_body", true),
            arms_on_fall: bool_setting(m, "arms_on_fall", false),
            hand_turn: bool_setting(m, "hand_turn", true),
            phone_face: bool_setting(m, "phone_face", true),
            fingers: bool_setting(m, "fingers", true),
            finger_flip: bool_setting(m, "finger_flip", false),
            fists: bool_setting(m, "fists", true),
            hand_back: f32_setting(m, "hand_back", DEFAULT_HAND_BACK, 0.0, 0.2),
            hand_depth: f32_setting(m, "hand_depth", DEFAULT_HAND_DEPTH, -0.1, 0.1),
            hand_tune: ["hand_roll", "hand_side", "hand_bend"]
                .map(|key| f32_setting(m, key, 0.0, -180.0, 180.0)),
            shoulder_follow: f32_setting(m, "shoulder_follow", 1.0, 0.0, 1.0),
            clothes_follow: bool_setting(m, "clothes_follow", true),
            arm_frame: bool_setting(m, "arm_frame", true),
            body_follow: bool_setting(m, "body_follow", true),
            twin_follow: bool_setting(m, "twin_follow", true),
            arm_follow: bool_setting(m, "arm_follow", false),
            arm_early: bool_setting(m, "arm_early", true),
            arm_early_layers: bool_setting(m, "arm_early_layers", true),
            arm_hinge: bool_setting(m, "arm_hinge", true),
            arm_game_solver: bool_setting(m, "arm_game_solver", false),
            arm_game_idles: bool_setting(m, "arm_game_idles", false),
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
            aim_body_head: bool_setting(m, "aim_body_head", true),
            sharp: bool_setting(m, "sharp", true),
            postfx: bool_setting(m, "postfx", false),
            rt_ab: f32_setting(m, "rt_ab", 0.0, 0.0, 120.0) as u32,
            rt_ab_rounds: f32_setting(m, "rt_ab_rounds", 3.0, 1.0, 20.0) as u32,
            camera_lead: bool_setting(m, "camera_lead", true),
            head_position: bool_setting(m, "head_position", true),
            head_hide: bool_setting(m, "head_hide", true),
            body_lean: bool_setting(m, "body_lean", true),
            room_step: bool_setting(m, "room_step", true),
            room_follow: bool_setting(m, "room_follow", true),
            room_step_start: f32_setting(m, "room_step_start", 0.30, 0.15, 1.0),
            body_test_s: f32_setting(m, "body_test_s", 0.0, 0.0, 600.0) as u32,
            body_layers: bool_setting(m, "body_layers", false),
            reach_help: bool_setting(m, "reach_help", true),
            eye_follow: bool_setting(m, "eye_follow", false),
            eye_follow_up: f32_setting(m, "eye_follow_up", 0.25, 0.0, 2.0),
            eye_follow_side: f32_setting(m, "eye_follow_side", 0.35, 0.0, 2.0),
            eye_follow_fwd: f32_setting(m, "eye_follow_fwd", 0.12, 0.0, 2.0),
            player_height: f32_setting(m, "player_height", 0.0, 0.0, 2.3),
            arm_length: f32_setting(m, "arm_length", 0.0, 0.0, 0.9),
            global_cam: bool_setting(m, "global_cam", true),
            synced_eyes: bool_setting(m, "synced_eyes", false),
            alternate_eyes: bool_setting(m, "alternate_eyes", false),
            larpvr_view: bool_setting(m, "larpvr_view", false),
            snap_turn: f32_setting(m, "snap_turn", 0.0, 0.0, 90.0),
            veh_cockpit: bool_setting(m, "veh_cockpit", true),
            veh_tilt: f32_setting(m, "veh_tilt", 1.0, 0.0, 1.0),
            veh_lean: bool_setting(m, "veh_lean", true),
            veh_follow: bool_setting(m, "veh_follow", true),
            veh_fade: bool_setting(m, "veh_fade", false),
            veh_keep_view: bool_setting(m, "veh_keep_view", true),
            veh_turn_gain: f32_setting(m, "veh_turn_gain", 0.15, 0.0, 0.4),
            veh_sit_turn: f32_setting(m, "veh_sit_turn", 90.0, 0.0, 360.0),
            aim_hold: bool_setting(m, "aim_hold", true),
            steady_view: bool_setting(m, "steady_view", true),
            back_on_respawn: bool_setting(m, "back_on_respawn", true),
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

/// 0.9.152: the game draws a camera of its own over ours while `IS_CAM_RENDERING` still names ours:
/// the shot after an arrest or a respawn, which holds until the player moves. The frames tell: they
/// have that camera's field of view (38 degrees there), not ours (99). Shown around the head they
/// would be a wrong picture stuck to it, with the character headless in it: meanwhile the view is
/// given up, as in a cutscene, and the host shows the flat screen.
#[derive(Clone, Copy, Debug, Default)]
struct OtherView {
    since_us: u64,
    frames: u64,
    on: bool,
}

/// How far apart (deg) the two fields of view are when the frame is another camera's.
const OTHER_FOV_DEG: f32 = 4.0;
/// How long the frames have to be another camera's: a script that switches ours off for a moment
/// is over sooner (0.5 s at most in the logs), and the host leaves out such frames for 0.7 s.
const OTHER_VIEW_US: u64 = 600_000;
/// How far (m) the player may have gone meanwhile for the view to go on where it looked.
const OTHER_STAYED_M: f32 = 4.0;
/// And how long it may have lasted: the shot after an arrest holds until the player moves.
const OTHER_SHORT_US: u64 = 5_000_000;

impl OtherView {
    /// One timer run: the newest frame's fov and count, the fov ours was given, and the one a camera of
    /// ours is made with. Whether another camera has the picture now.
    ///
    /// 0.9.184: `made` too. After a death or the weapon wheel ours is a new camera, still with the fov
    /// it was made with (90, not the headset's 99): taken for another's, the view stayed flat until VR
    /// was turned off and on.
    fn step(&mut self, now_us: u64, (drawn, frames): (f32, u64), ours: f32, made: f32) -> bool {
        // No new frame (loading), or a number that is no fov: as it was.
        if frames == self.frames
            || !(1.0..=170.0).contains(&drawn)
            || !(1.0..=170.0).contains(&ours)
        {
            return self.on;
        }
        self.frames = frames;
        if (drawn - ours).abs() <= OTHER_FOV_DEG || (drawn - made).abs() <= OTHER_FOV_DEG {
            self.since_us = 0;
            self.on = false;
        } else if self.since_us == 0 {
            self.since_us = now_us.max(1);
        } else if now_us.saturating_sub(self.since_us) >= OTHER_VIEW_US {
            self.on = true;
        }
        self.on
    }
}

/// (0.9.220, `shots_3d`) A shot of the game's that is no cutscene (a shop's counter, a phone call, an
/// arrest), drawn around the head as the cutscenes are (scene.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shot {
    /// None, since ours has had the screen.
    #[default]
    No,
    /// Another script's camera has had the screen since then (us): soon a shot.
    Soon(u64),
    /// By another script's camera.
    Script,
    /// By a camera of the game's own, over ours ([`OtherView`]).
    Game,
    /// (0.9.242) A shop's list of goods, since then (us): what is chosen in it is put in front of the
    /// game's own camera, out of our sight. Ours is off the screen meanwhile.
    Shop(u64),
}

/// The game's camera is in the frames this long (us) after ours was switched off.
const SHOP_SETTLES_US: u64 = 200_000;

/// A narrower view than this (deg) is an optic's or a zoom's: from the head, with the headset's wide
/// one, nothing of what it is for could be seen. The narrowest shots seen in the logs have 33.
const SHOT_FOV_DEG: f32 = 25.0;

impl Shot {
    fn on(self) -> bool {
        matches!(self, Self::Script | Self::Game | Self::Shop(_))
    }

    /// One timer run with another script's camera on the screen or not: whether its shot is to start.
    /// (Scripts also take the screen for a moment: as with `OtherView`, those are over sooner.)
    fn script(&mut self, now_us: u64, lost_screen: bool) -> bool {
        match *self {
            _ if !lost_screen => *self = Self::No,
            Self::No => *self = Self::Soon(now_us),
            Self::Soon(since) => return now_us.saturating_sub(since) >= OTHER_VIEW_US,
            Self::Script | Self::Game | Self::Shop(_) => {}
        }
        false
    }
}

/// Whether a shot with this field of view (deg) is one to be in.
fn shot_wide(fov: f32) -> bool {
    (SHOT_FOV_DEG..=170.0).contains(&fov)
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
    /// 0.9.152: a camera of the game's own is drawn over ours (see [`OtherView`]).
    other_view: OtherView,
    /// Where the player was when it began.
    other_from: Option<(Vec3, u64)>,
    /// 0.9.220: a shot of the game's that is no cutscene (see [`Shot`]).
    shot: Shot,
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
    /// The view is given up for the weapon wheel, and since when its button is held.
    wheel: bool,
    wheel_since: u64,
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
    /// (0.9.186) The eye at a rifle's scope (scope.rs): its state, what it sees in this call,
    /// and where the head looks (world).
    scope: scope::Scope,
    /// The rounds beside the gun, as far as they have come (gauges.rs).
    rounds: gauges::Look,
    scope_view: Option<scope::View>,
    /// What is seen in the binoculars, and the rod's line (tool.rs).
    optic: tool::Optic,
    line: tool::Line,
    /// The right trigger in the game's minigames (minigame.rs).
    taps: minigame::Taps,
    learn: minigame::Learn,
    /// The right grip closed while that hand was at work: it is no holster's until it opens.
    tool_grip: bool,
    look: Vec3,
    link: PoseLink,
    hands: HandsLink,
    /// A line about the arms for the log (written by the timer when `note` is free), and for
    /// the report: hook calls that gave the arms a goal (left, right), or paused them (vehicle,
    /// fallen).
    arm_note: Option<String>,
    arm_goals: [u32; 2],
    arm_paused: [u32; 2],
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
    /// Snap turn (snap.rs), the push it asks the game to see (`None`: off), and a line about
    /// the last turn for the log.
    snap: snap::Snap,
    turn_rx: Option<i16>,
    snap_note: Option<String>,
    game: GameLink,
    center_yaw: f32,
    /// 0.9.144 (larpvr_view): whether larp-vr adds the head's turn to the drawn view now (it
    /// does not while a trigger is held: its "aiming"), the votes towards changing that, and the
    /// heading this camera was last given.
    larp_adds: bool,
    larp_votes: u8,
    larp_set_yaw: Option<f32>,
    want_recenter: bool,
    simulate: bool,
    sim: [f32; 3], // yaw, pitch, roll
    /// Simulated headset movement (Ctrl+Alt+N, with the simulated head on): since when (us; 0
    /// off), the neck's place it moves from (OpenXR LOCAL space) and the heading it moves in.
    sim_move_from_us: u64,
    /// The simulated headset movement is the room walk (Ctrl+Alt+L, roomstep.rs `sim_walk`).
    sim_walk: bool,
    /// Real steps in the room (roomstep.rs).
    room: roomstep::RoomStep,
    /// Ladders climbed with the hands (climb.rs), and each hand's height and grip for it.
    climb: climb::Climb,
    arm: throw::Arm,
    /// ... and by each hand's grip (0.9.247).
    grip_arms: [throw::Arm; 2],
    /// The seat's eye point stays (car.rs).
    seat_hold: car::SeatHold,
    /// The hands' swings for what they carry (grab.rs).
    grab_arms: [throw::Arm; 2],
    climb_hands: [Option<(f32, f32)>; 2],
    /// Swimming with the arms (swim.rs), and the hands in the room and how the head is turned for it.
    swim: swim::Swim,
    swim_hands: Option<([Option<[f32; 3]>; 2], [f32; 4])>,
    /// A hand on the middle of the steering wheel (horn.rs).
    horn: horn::Horn,
    sim_move_neck: [f32; 3],
    sim_move_yaw: f32,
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
    /// The camera leads (lead.rs): the eye point on the body, the player's body as measured (this
    /// session), where the headset stood (OpenXR LOCAL), the calibration under way (when the key
    /// was pressed, and the sums of head, left and right grips, and how many), the headset's
    /// movement put on the picture now (world, and the ped's axes, for the hands), the check of
    /// the viewport, and lines for the log and the screen.
    eye: lead::EyePoint,
    /// The stance changes seen by body.rs.
    stances: u32,
    calib: Option<lead::Calib>,
    /// `seated` as it was in the last call.
    was_seated: bool,
    stand_ref: Option<[f32; 3]>,
    /// Since when the headset gives no place (0: it does).
    pos_lost_us: u64,
    /// The headset staying above the standing height (lead.rs `stand_rise`): since when (us; 0
    /// not), the least it was above in that time (m), and how many times it raised it.
    rise_since: u64,
    /// 0.9.168: the standing height coming down (lead.rs `Settle`).
    settle: lead::Settle,
    rise_least: f32,
    stand_rises: u32,
    calib_at: u64,
    calib_sum: [[f32; 3]; 3],
    calib_n: u32,
    lean: Vec3,
    lean_ped: Vec3,
    /// The body is being turned to the view, and the last call (us; [`Frame::turn_body_tick`]).
    turning: bool,
    turn_us: u64,
    /// The character under the headset (follow.rs), and where the last call left it.
    follow_room: follow::Follow,
    follow_ped: Option<[f32; 2]>,
    /// The camera on the eyes (eyes.rs): the game's head bone as last read (the ped's axes),
    /// the shift followed from the eye point to the eyes, the shift put on the picture now (the
    /// ped's axes, for the hands), when it last stepped, and the stance count it last saw.
    eye_head: Option<Vec3>,
    eye_follow: eyes::Follow,
    eye_shift: Vec3,
    eye_follow_us: u64,
    eye_relevels: u32,
    verify: lead::Verify,
    lead_note: Option<String>,
    calib_msg: Option<String>,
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
    /// In a vehicle (car.rs): getting in and out as seen, the view's frame this call (the
    /// vehicle's), where the headset was once seated (OpenXR LOCAL), the headset's place in the
    /// cabin now (vehicle axes), the eye point that follows the head bone (the ped's axes) and
    /// whether it did on the last call, and a line for the log.
    car: car::Track,
    veh_frame: Option<[Vec3; 3]>,
    seat_ref: Option<[f32; 3]>,
    car_lean: Vec3,
    /// What the player sits in (ride.rs).
    ride: ride::Ride,
    ride_veh: usize,
    car_follow_eye: Option<Vec3>,
    /// Ducking in the seat (car.rs), and whether it has the picture now.
    duck: car::Duck,
    ducking: bool,
    /// Since when (us) B is held in the seat (0: it is not), and until when the body is the game's
    /// for it.
    duck_held_us: u64,
    duck_until_us: u64,
    /// When (us) Y was last down, which gets the player in or out of a vehicle.
    door_us: u64,
    /// The eyes held before a wall (wall.rs): the picture's move, the same in the ped's axes for
    /// the hands, and when it was last done (us).
    wall: wall::Hold,
    wall_ped: Vec3,
    wall_us: u64,
    car_following: bool,
    car_note: Option<String>,
    /// 0.9.192: the seat's eye point as it was when the game's menu took the screen, and the
    /// vehicle it is for: the view goes on from there (it was taken anew from the animated head).
    seat_eye: Option<(usize, lead::EyePoint)>,
    /// 0.9.192: when (us) that menu came, if still getting in (the picture followed the head): the
    /// game stood still meanwhile, and the following goes on for the time it had left.
    seat_paused: u64,
    /// 0.9.192: how many times the left hand's coming to the wheel was logged.
    wheel_notes: u32,
    /// 0.9.193: how high the left hand is from the seat's eye point (m), and whether it held the
    /// wheel and had its grip closed at the last look (for the log).
    left_up: Option<f32>,
    left_was: [bool; 2],
    /// The cockpit view as the vehicle last said (before any hold), and the old view's frame
    /// held until then while the picture fades.
    cockpit_on: bool,
    hold: Option<(u64, Option<[Vec3; 3]>)>,
    /// Native turning (car.rs): the view's heading kept from getting in or out (radians, left
    /// positive), the headset's heading at the last call, and on foot the game's camera being
    /// turned under the view (since when, us; 0 not) with its heading at the last call.
    car_off: f32,
    prev_head_yaw: Option<f32>,
    aligning_since: u64,
    /// 0.9.197 (lookback.rs): the right stick pulled back; the picture is turned to what is behind
    /// the vehicle now; and when the player last turned round on foot (us, 0 never).
    pull: lookback::Pull,
    back: bool,
    round_us: u64,
    /// The body has been turned round for it.
    round_told: bool,
    /// 0.9.223 (carhands.rs): whose the hands are in a car.
    car_own: carhands::Own,
    car_ease: carhands::Ease,
    own_turn: lookback::OwnTurn,
    /// When the turning of the game's camera under the view was last looked at (us).
    align_call_us: u64,
    prev_gp: Option<f32>,
    car_turn_us: u64,
    /// 0.9.146 (`aim_hold`): a trigger held at the last call, when one last went down (us; 0
    /// never), when the right stick was last pushed (us), the game camera's heading at the last
    /// call, and the turn kept off the view since the trigger went down (radians).
    aim_trig: bool,
    aim_down_us: u64,
    aim_stick_us: u64,
    aim_prev_gp: Option<f32>,
    /// 0.9.162: when a trigger last went down, and this check's last call (us).
    aim_last_us: u64,
    aim_call_us: u64,
    /// 0.9.151 (`steady_view`): the turns the game's camera made by itself on foot, kept off the
    /// view (radians, added to its heading), its heading at the last call, and when the player (or
    /// this mod's own push of the stick) last turned it or held a gun's trigger (us).
    steady_off: f32,
    /// 0.9.191: the last cut of the game's camera to the look, kept off the view (radians).
    cut_kept: f32,
    steady_prev: Option<f32>,
    /// 0.9.152: the heading given last, and whether to go on with it whatever the game's camera did
    /// meanwhile (a short camera of the game's own, `OtherView`, the player where they were).
    steady_held: Option<f32>,
    steady_resume: bool,
    /// With the parachute open: the body's heading the call before (the view turns with it).
    chute_heading: Option<f32>,
    chute_us: u64,
    steady_busy_us: u64,
    /// 0.9.167: when the player was last using something (a cash machine...; us, 0 never), and
    /// where they stood at the last call: the big turn the game's camera makes there is kept off
    /// the view too, while they stay where they are.
    steady_using_us: u64,
    steady_at: Option<Vec3>,
    aim_kept: f32,
    /// 0.9.188: the weapon wheel in the 3D view (wheel.rs): where that is.
    wheel: wheel::Phase,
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

/// How many times the left hand's coming to the wheel is logged (car.rs).
const WHEEL_NOTES: u32 = 40;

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
    /// In a vehicle with doors (not a motorcycle or a quad).
    cabin: bool,
    /// 0.9.192: such a vehicle, and the player is its driver.
    drives: bool,
}

impl Frame {
    const fn new() -> Self {
        Self {
            config: Config::DEFAULT,
            cam: None,
            live: false,
            applied_fov: 0.0,
            scope: scope::Scope::NEW,
            rounds: gauges::Look::NEW,
            scope_view: None,
            optic: tool::Optic::NEW,
            line: tool::Line::NEW,
            taps: minigame::Taps::NEW,
            learn: minigame::Learn::NEW,
            tool_grip: false,
            look: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            link: PoseLink::new(),
            hands: HandsLink::new(),
            arm_note: None,
            arm_goals: [0; 2],
            arm_paused: [0; 2],
            strafing: false,
            sidestepping: false,
            standing: false,
            stand: None,
            stand_follow: false,
            side_us: 0,
            aimed: false,
            snap: snap::Snap::new(),
            turn_rx: None,
            snap_note: None,
            game: GameLink::new(),
            center_yaw: 0.0,
            larp_adds: true,
            larp_votes: 0,
            larp_set_yaw: None,
            want_recenter: true,
            simulate: false,
            sim: [0.0; 3],
            sim_move_from_us: 0,
            sim_walk: false,
            room: roomstep::RoomStep::new(),
            climb: climb::Climb::new(),
            arm: throw::Arm::new(),
            grip_arms: [throw::Arm::new(), throw::Arm::new()],
            seat_hold: car::SeatHold::NEW,
            grab_arms: [throw::Arm::new(), throw::Arm::new()],
            climb_hands: [None; 2],
            swim: swim::Swim::new(),
            swim_hands: None,
            horn: horn::Horn::new(),
            sim_move_neck: [0.0; 3],
            sim_move_yaw: 0.0,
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
            eye: lead::EyePoint::NEW,
            stances: 0,
            calib: None,
            was_seated: false,
            stand_ref: None,
            pos_lost_us: 0,
            rise_since: 0,
            settle: lead::Settle::NONE,
            rise_least: 0.0,
            stand_rises: 0,
            calib_at: 0,
            calib_sum: [[0.0; 3]; 3],
            calib_n: 0,
            lean: Vec3::new(0.0, 0.0, 0.0),
            lean_ped: Vec3::new(0.0, 0.0, 0.0),
            turning: false,
            turn_us: 0,
            follow_room: follow::Follow::NEW,
            follow_ped: None,
            eye_head: None,
            eye_follow: eyes::Follow::NEW,
            eye_shift: Vec3::new(0.0, 0.0, 0.0),
            eye_follow_us: 0,
            eye_relevels: 0,
            verify: lead::Verify::NEW,
            lead_note: None,
            calib_msg: None,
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
            car: car::Track::NEW,
            veh_frame: None,
            seat_ref: None,
            car_lean: Vec3::new(0.0, 0.0, 0.0),
            ride: ride::Ride::Other,
            ride_veh: 0,
            car_follow_eye: None,
            duck: car::Duck::NEW,
            ducking: false,
            duck_held_us: 0,
            duck_until_us: 0,
            door_us: 0,
            wall: wall::Hold::NEW,
            wall_ped: Vec3::new(0.0, 0.0, 0.0),
            wall_us: 0,
            car_following: false,
            car_note: None,
            seat_eye: None,
            seat_paused: 0,
            wheel_notes: 0,
            left_up: None,
            left_was: [false; 2],
            cockpit_on: false,
            hold: None,
            car_off: 0.0,
            prev_head_yaw: None,
            aligning_since: 0,
            pull: lookback::Pull::NEW,
            back: false,
            round_us: 0,
            round_told: true,
            car_own: carhands::Own::NEW,
            car_ease: carhands::Ease::NEW,
            own_turn: lookback::OwnTurn::NEW,
            align_call_us: 0,
            prev_gp: None,
            car_turn_us: 0,
            aim_trig: false,
            aim_down_us: 0,
            aim_stick_us: 0,
            aim_prev_gp: None,
            aim_last_us: 0,
            aim_call_us: 0,
            steady_off: 0.0,
            cut_kept: 0.0,
            steady_prev: None,
            steady_held: None,
            steady_resume: false,
            chute_heading: None,
            chute_us: 0,
            steady_busy_us: 0,
            steady_using_us: 0,
            steady_at: None,
            aim_kept: 0.0,
            wheel: wheel::Phase::Off,
        }
    }

    /// VR was switched on: recenter, and start the report afresh.
    fn start(&mut self, now_us: u64) {
        self.want_recenter = true;
        self.steady_off = 0.0;
        self.steady_prev = None;
        self.steady_held = None;
        self.steady_resume = false;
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
        // With the weapon wheel open the camera has not got the screen, nor is to have it.
        screen::keep(self.config.keep_screen && self.wheel == wheel::Phase::Off);
    }

    /// Takes the camera away from the per-call update: once this returns, no hook call touches it.
    fn unpublish(&mut self) {
        self.seat_eye = None;
        self.seat_paused = 0;
        self.target = None;
        self.applied_off = None;
        self.cam_off = None;
        self.view_yaw = None;
        self.pull = lookback::Pull::NEW;
        self.back = false;
        self.prev_at = None;
        self.last_world = None;
        self.live = false;
        self.cam = None;
        LIVE.store(false, Ordering::Release);
        screen::keep(false);
        self.wheel_over();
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
        self.lead_off();
        self.eye.forget();
        self.snap.off();
        self.turn_rx = None;
        self.game.stopped();
        scene::set_live(false);
    }

    /// One hook call of a cutscene drawn around the head (scene.rs): how the player looks, for the
    /// frames themselves. The game's menu, or no headset: the frames are the scene's own, flat.
    fn on_scene(&mut self, now_us: u64) -> u8 {
        if !scene::live() {
            return 0;
        }
        let (head, pose) = self.head(now_us);
        let Some(axes) = head.filter(|_| !viewport::paused()) else {
            // (First the pose: no frame of the game's own is to go as the headset's.)
            self.game.stopped();
            scene::set(None);
            return core::mem::take(&mut self.events);
        };
        self.applied_fov = self.fov_for(pose);
        let seq = if pose.is_some() {
            self.link.last_seq
        } else {
            0
        };
        scene::set(Some(scene::View {
            axes: axes.map(|v| [v.x, v.y, v.z]),
            at: pose
                .filter(|p| p.flags & FLAG_POSITION != 0 && self.config.head_position)
                .map(|p| xr_to_game(p.pos))
                .map(|v| [v.x, v.y, v.z]),
            fov: self.applied_fov,
            near: self.config.near_clip,
            seq,
        }));
        self.game.scene(now_us / 1000, seq, self.applied_fov);
        if core::mem::take(&mut self.game.just_opened) {
            self.events |= EV_GAME_OPENED;
        }
        core::mem::take(&mut self.events)
    }

    /// The vertical field of view (degrees): the headset's when it publishes one.
    fn fov_for(&self, pose: Option<Pose>) -> f32 {
        match pose {
            Some(p) if self.config.fov_from_headset && p.flags & FLAG_FOV != 0 => {
                // (Of a view with as much up as down, that is as high: the same but with a shift, lens.rs.)
                let [up, down] = [p.fov_left[2], p.fov_left[3]].map(libm::tanf);
                let v = 2.0 * libm::atanf((up - down) * 0.5).to_degrees();
                if v.is_finite() {
                    v.clamp(MIN_FOV, MAX_FOV)
                } else {
                    self.config.fov
                }
            }
            _ => self.config.fov,
        }
    }

    /// The weapon wheel in the view is over (wheel.rs): the frames are the game's again.
    fn wheel_over(&mut self) {
        self.wheel = wheel::Phase::Off;
        wheel::tell(false);
        viewport::set_own(None);
    }

    /// Whether the picture can be kept from the head without our camera (wheel.rs): all that
    /// [`Self::own_view`] needs is known, and the frame's places have been checked (lead.rs).
    fn can_keep_view(&self) -> bool {
        self.live
            && !self.config.larpvr_view
            && self.config.camera_lead
            && self.config.head_position
            // (Placed in the world, the camera goes ahead of the ped: not what `own_view` gives.)
            && self.config.head_move != HeadMove::Coord
            && self.verify.ok()
            && self.applied_off.is_some()
            && self.view_yaw.is_some()
            && self.here().is_some()
    }

    /// One call with the wheel open: the view our camera has, for the frames themselves.
    fn own_view(&self, rot: Rotation, seq: u32) {
        let (Some(t), Some(off)) = (self.target, self.applied_off) else {
            return;
        };
        // Places are counted from the world's origin, or from one the game moves.
        let from = |v: f32| if v.abs() > 1.0 { v } else { 0.0 };
        let o = self.verify.origin.unwrap_or(Vec3::new(0.0, 0.0, 0.0));
        viewport::set_own(Some(viewport::Own {
            ped: t.ped,
            axes: dot_axes(rot).map(|v| [v.x, v.y, v.z]),
            off: [off.x, off.y, off.z],
            moved: viewport::offset(),
            origin: [from(o.x), from(o.y)],
            fov: self.applied_fov,
            near: self.config.near_clip_for(!t.on_foot),
            seq,
        }));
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
                scene::restart();
                self.events |= EV_HEADSET_LIVE;
            }
            self.head_kind = 2;
            viewport::set_eye_distance(p.ipd);
            // (0.9.190) As wide as the headset sees, no more (viewport.rs, `set_shape`).
            viewport::set_shape(
                (self.config.fov_from_headset && !self.config.larpvr_view)
                    .then(|| shape_of(&p))
                    .flatten()
                    .map(|aspect| (aspect, self.applied_fov)),
            );
            // (0.9.203) And only what each eye sees, when the host says it (lens.rs).
            lens::set(
                (self.config.fov_from_headset
                    && !self.config.larpvr_view
                    && p.flags & FLAG_FOV != 0)
                    .then_some(p.fov_left),
            );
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
        // Simulated headset movement: a place as a real headset gives it (FLAG_POSITION, the
        // eyes in front of the neck as the head is turned), so everything after this sees it as
        // if the player moved.
        if self.sim_move_from_us == 0 {
            return (head_basis(q), None);
        }
        let t = now_us.saturating_sub(self.sim_move_from_us) as f32 / 1_000_000.0;
        let o = if self.sim_walk {
            let (ahead, right) = roomstep::sim_walk(t);
            let q = axis_quat(1, self.sim_move_yaw);
            let f = xr_rotate(q, [0.0, 0.0, -1.0]);
            let s = xr_rotate(q, [1.0, 0.0, 0.0]);
            [
                f[0] * ahead + s[0] * right,
                0.0,
                f[2] * ahead + s[2] * right,
            ]
        } else {
            sim_move_offset(t, self.sim_move_yaw)
        };
        let neck = [
            self.sim_move_neck[0] + o[0],
            self.sim_move_neck[1] + o[1],
            self.sim_move_neck[2] + o[2],
        ];
        let e = xr_rotate(q, NECK_TO_EYES);
        let pose = Pose {
            ipd: 0.0,
            flags: FLAG_POSITION,
            orient: q,
            pos: [neck[0] + e[0], neck[1] + e[1], neck[2] + e[2]],
            fov_left: [0.0; 4],
        };
        (head_basis(q), Some(pose))
    }

    /// Ctrl+Alt+N: the simulated headset movement on or off (only with the simulated head on).
    /// It moves from where the player stands now (`stand_ref`) in the simulated head's heading.
    fn sim_move_toggle(&mut self, now_us: u64) -> Option<bool> {
        if !self.simulate {
            self.sim_move_from_us = 0;
            return None;
        }
        if self.sim_move_from_us != 0 {
            self.sim_move_from_us = 0;
            return Some(false);
        }
        let neck = self.stand_ref.unwrap_or([0.0, SIM_STAND_NECK_Y, 0.0]);
        self.stand_ref = Some(neck);
        self.sim_move_neck = neck;
        self.sim_move_yaw = self.sim[0];
        self.sim_move_from_us = now_us.max(1);
        Some(true)
    }

    /// 0.9.146 (`aim_hold`): on foot with the headset, for [`AIM_HOLD_US`] after a trigger goes
    /// down and with the right stick at rest (and not just let go), a turn of the game's camera
    /// is the game's own aim, not the player's: it goes into `car_off`, so the view stays where
    /// it looked (the offset then comes off as the head turns, `car::gain`).
    fn aim_hold_tick(&mut self, now_us: u64, gp_yaw: f32, can: bool) {
        let now_ms = now_us / 1000;
        let trig = self.hands.read(now_ms).is_some_and(|h| {
            h.buttons
                .iter()
                .any(|b| b.is_some_and(|b| b.trigger > AIM_TRIGGER_ON))
        });
        if trig && !self.aim_trig {
            self.aim_down_us = now_us.max(1);
            self.aim_last_us = self.aim_down_us;
            self.aim_kept = 0.0;
        }
        self.aim_trig = trig;
        if self
            .hands
            .right_stick(now_ms)
            .is_some_and(|x| x.abs() > AIM_STICK_REST)
        {
            self.aim_stick_us = now_us;
        }
        let open = self.aim_down_us != 0 && now_us.saturating_sub(self.aim_down_us) < AIM_HOLD_US;
        if !open && self.aim_down_us != 0 {
            if self.aim_kept.abs() > 0.01 {
                viper::log!(
                    "vr aim hold: the game's camera turned {:.1} deg by itself after the trigger; kept off the view ({:.1} deg left to come round as the head turns)",
                    self.aim_kept.to_degrees(),
                    self.car_off.to_degrees()
                );
            }
            self.aim_down_us = 0;
            self.aim_kept = 0.0;
        }
        let on_foot = self.target.is_some_and(|t| t.on_foot);
        let quiet = now_us.saturating_sub(self.aim_stick_us) > AIM_STICK_QUIET_US;
        let near = now_us.saturating_sub(self.aim_call_us) < AIM_GAP_US;
        self.aim_call_us = now_us;
        if let Some(p) = self.aim_prev_gp.filter(|_| near) {
            let since_us = if self.aim_last_us == 0 {
                u64::MAX
            } else {
                now_us.saturating_sub(self.aim_last_us)
            };
            let d = wrap_angle(gp_yaw - p);
            // 0.9.155: big turns in one step, for the log (a view that jumped 80 deg at a trigger).
            if on_foot && d.is_finite() && d.abs() > 0.35 {
                viper::log!(
                    "vr view step: the heading the view hangs from turned {:.1} deg in one step | trigger window open {} can {} quiet {} aligning {} | steady_off {:.1} car_off {:.1}",
                    d.to_degrees(),
                    open,
                    can,
                    quiet,
                    self.aligning_since != 0,
                    self.steady_off.to_degrees(),
                    self.car_off.to_degrees()
                );
            }
            if self.config.aim_hold
                && can
                && on_foot
                && self.aligning_since == 0
                // 0.9.155: of any size. The aim starts with a cut of up to half a turn (52 deg seen
                // kept, 80 deg seen on the view when steps over `AIM_MAX_STEP` were let through).
                && aim_keeps(d, open, quiet, since_us, self.car_off)
            {
                self.car_off = wrap_angle(self.car_off - d);
                self.aim_kept += d;
            }
        }
        self.aim_prev_gp = gp_yaw.is_finite().then_some(gp_yaw);
    }

    /// 0.9.151 (`steady_view`): the character walks where the camera drawn looks (the head), and
    /// the game's own camera comes round behind it by itself. The view hangs from that camera, so
    /// walking with the head turned made the whole world turn, on and on (30 deg: some 10 deg a
    /// second). Those turns are taken off here, before anything uses the heading; the right stick's
    /// (and this mod's pushes of it), and what the game turns with a gun's trigger held, stay.
    /// The heading the view hangs from.
    fn steady_tick(&mut self, now_us: u64, gp_yaw: f32, can: bool) -> f32 {
        let now_ms = now_us / 1000;
        let stick = self.hands.right_stick(now_ms);
        let trig = !fingers::fists_wanted()
            && !(self.config.arms && blade::swings())
            && self.hands.read(now_ms).is_some_and(|h| {
                h.buttons
                    .iter()
                    .any(|b| b.is_some_and(|b| b.trigger > AIM_TRIGGER_ON))
            });
        if trig || self.turn_rx.is_some() || stick.is_some_and(|x| x.abs() > AIM_STICK_REST) {
            self.steady_busy_us = now_us;
        }
        let quiet = now_us.saturating_sub(self.steady_busy_us) > AIM_STICK_QUIET_US;
        if let Some(p) = self.steady_prev {
            if can && quiet && stick.is_some() && self.aligning_since == 0 {
                let d = wrap_angle(gp_yaw - p);
                self.steady_off = if d.abs() >= AIM_MAX_STEP
                    && (self.turned_by_using(now_us) || self.cut_to_aim(now_us, p, gp_yaw))
                {
                    wrap_angle(self.steady_off - d)
                } else {
                    steady(self.steady_off, d)
                };
            }
        }
        if core::mem::take(&mut self.steady_resume) && can {
            if let Some(h) = self.steady_held {
                self.steady_off = wrap_angle(h - gp_yaw);
            }
        }
        // 0.9.188: with the weapon wheel open the stick chooses, and the game's camera is on screen
        // as far as the game knows: whatever it turns, the view stays.
        // (0.9.269) Fishing too: there the right stick goes round and round.
        let held =
            self.wheel != wheel::Phase::Off || tool::fishing(now_us) || minigame::has_stick(now_us);
        if let (true, true, Some(h)) = (can, held, self.steady_held) {
            self.steady_off = wrap_angle(h - gp_yaw);
        }
        // 0.9.177: hanging from the parachute the view turns with the body, as with a vehicle (the
        // game turns the body alone: the view ended up beside or behind it), and comes round to
        // where it faces.
        let chute = (can && ride::chute(now_us) && ride::chute_turns())
            .then(|| self.here())
            .flatten()
            // SAFETY: inside the hook; the local player's ped right now.
            .map(|ped| unsafe { viper_rt::engine::heading(ped) })
            .filter(|h| h.is_finite());
        if let (Some(h), Some(held)) = (chute, self.steady_held) {
            let dt = (now_us.saturating_sub(self.chute_us) as f32 / 1_000_000.0).min(0.1);
            // What getting out of the vehicle left between the view and the game's camera goes in
            // too, once: that camera is not turned to the view here.
            let left = if self.chute_heading.is_none() {
                self.car_off
            } else {
                0.0
            };
            if self.aligning_since != 0 {
                self.aligning_since = 0;
                self.prev_gp = None;
                self.turn_rx = None;
            }
            self.car_off = 0.0;
            let with = held + left + wrap_angle(h - self.chute_heading.unwrap_or(h));
            self.steady_off = wrap_angle(ride::come_round(with, h, dt) - gp_yaw);
        }
        self.chute_heading = chute;
        self.chute_us = now_us;
        self.steady_prev = Some(gp_yaw);
        if pedask::ROAMING.no(now_us) {
            self.steady_using_us = now_us;
        }
        // SAFETY: inside the hook; the local player's ped right now.
        self.steady_at = self
            .here()
            .map(|ped| unsafe { viper_rt::engine::position(ped) });
        let out = wrap_angle(gp_yaw + self.steady_off);
        self.steady_held = Some(out);
        out
    }

    /// The local player's ped, if it is the one the camera is on.
    fn here(&self) -> Option<usize> {
        self.target
            .map(|t| t.ped)
            .filter(|&p| viper_rt::engine::local_ped() == p)
    }

    /// (0.9.191) A big turn of the game's camera, to where the player looks, with the player
    /// standing where they were: its aim starting ([`cut_to_look`]), not a scene or a new place.
    /// So is the cut that takes it back after.
    fn cut_to_aim(&mut self, now_us: u64, from: f32, to: f32) -> bool {
        // (`chute_us` is of the last `steady_tick`: what is known is of just before.)
        if now_us.saturating_sub(self.chute_us) > AIM_GAP_US {
            self.cut_kept = 0.0;
            return false;
        }
        let (Some(ped), Some(at)) = (self.here(), self.steady_at) else {
            return false;
        };
        // SAFETY: inside the hook; the local player's ped right now.
        let moved = unsafe { viper_rt::engine::position(ped) } - at;
        let flat = Vec3::new(self.look.x, self.look.y, 0.0);
        if !(moved.length() < 1.0 && flat.length() > 0.1) {
            self.cut_kept = 0.0;
            return false;
        }
        let d = wrap_angle(to - from);
        let (there, back) = (
            cut_to_look(from, to, heading_of(flat)),
            self.cut_kept != 0.0 && wrap_angle(d + self.cut_kept).abs() < CUT_TO_LOOK,
        );
        if there || back {
            viper::log!(
                "vr steady view: a cut of the game's camera kept off the view: {:.1} deg, {}",
                d.to_degrees(),
                if there {
                    "to where the player looks"
                } else {
                    "back from there"
                }
            );
        }
        self.cut_kept = if there { d } else { 0.0 };
        there || back
    }

    /// 0.9.167: whether a big turn of the game's camera now comes from the player starting or
    /// ending the use of something (a cash machine turns the player to it), standing where they
    /// were: not a scene or a new place, which the view should face.
    fn turned_by_using(&mut self, now_us: u64) -> bool {
        let (Some(ped), Some(at)) = (self.here(), self.steady_at) else {
            return false;
        };
        // SAFETY: inside the hook; the local player's ped right now.
        let (moved, roaming) = unsafe {
            (
                viper_rt::engine::position(ped) - at,
                pedask::ROAMING.now(ped, now_us),
            )
        };
        if roaming == Some(false) {
            self.steady_using_us = now_us;
        }
        let near = moved.x * moved.x + moved.y * moved.y + moved.z * moved.z < 1.0;
        near && self.steady_using_us != 0 && now_us.saturating_sub(self.steady_using_us) < 1_000_000
    }

    /// 0.9.158 (`keep_screen`, screen.rs): a script of the game switched the script cameras off:
    /// the VR camera is made the active one again and, if it went, gets the screen back now.
    fn keep_screen(&mut self, cam: Camera, now_us: u64) {
        if !self.config.keep_screen || self.wheel != wheel::Phase::Off {
            return;
        }
        let off = viper_rt::engine::cam_render_state() == Some(CAM_STATE_OFF);
        if !screen::owed() && !(off && screen::may_keep(now_us)) {
            return;
        }
        let mut a = Args::new();
        a.i32(cam.id()).bool(true);
        // SAFETY: SET_CAM_ACTIVE is `(i32 cam, bool)`; inside the hook with VR live.
        unsafe { raw::call(&cmd::SET_CAM_ACTIVE, &a, 0) };
        if off {
            viper_rt::engine::cam_start_rendering(0);
        }
    }

    /// Turns the camera: body from the gameplay camera (`gp`: the mouse), head on top.
    fn update(&mut self, now_us: u64, gp: Rotation) {
        let Some(cam) = self.cam else { return };
        if !self.live {
            return;
        }
        self.keep_screen(cam, now_us);
        let cfg = self.config;
        let body_pitch = if cfg.mouse_pitch && gp.pitch.is_finite() {
            gp.pitch.clamp(-1.4, 1.4)
        } else {
            0.0
        };
        let body_yaw = if gp.yaw.is_finite() { gp.yaw } else { 0.0 };
        let (head, pose) = self.head(now_us);
        // In a vehicle the view turns with the vehicle, not the game's chase camera (car.rs).
        let fresh = self.cockpit_frame(now_us);
        let body_yaw = if cfg.steady_view && !cfg.larpvr_view {
            let on_foot = self.target.is_some_and(|t| t.on_foot);
            self.steady_tick(
                now_us,
                body_yaw,
                head.is_some() && fresh.is_none() && on_foot,
            )
        } else {
            body_yaw
        };
        // The cockpit view goes on or off: the view's heading jumps; a short fade to black
        // (host 0.5.5), the old view held while the picture darkens.
        let switched = fresh.is_some() != self.cockpit_on;
        if switched {
            self.cockpit_on = fresh.is_some();
            if cfg.veh_fade {
                car::start_fade(now_us);
                self.hold = Some((now_us + car::HOLD_US, self.veh_frame));
            }
        }
        let veh_frame = match self.hold {
            Some((until, held)) if now_us < until => held,
            _ => {
                self.hold = None;
                fresh
            }
        };
        // Snap turn: on foot with the headset, the view's heading turns in steps (snap.rs).
        let wheel = self.wheel != wheel::Phase::Off;
        let snap_on = self.aligning_since == 0
            && !wheel
            && cfg.snap_turn > 0.0
            && !phone::out(now_us)
            && !tool::fishing(now_us)
            && !minigame::has_stick(now_us)
            && head.is_some()
            && pose.is_some()
            && self.target.is_some_and(|t| t.on_foot);
        let stick_x = if snap_on {
            self.hands.right_stick(now_us / 1000)
        } else {
            None
        };
        let body_yaw = match stick_x {
            Some(x) => {
                let o = self
                    .snap
                    .step(now_us, body_yaw, x, cfg.snap_turn.to_radians());
                self.turn_rx = o.turn_rx;
                if let Some(d) = self.snap.done {
                    self.snap_note = Some(alloc::format!(
                        "vr snap: asked {:.0} deg, the game's camera turned {:.1} deg ({:.1} of it after letting go){} | push {} ms, settle {} ms",
                        d.step_deg,
                        d.turned_deg,
                        d.coast_deg,
                        if d.cut { ", CUT: did not reach the step" } else { "" },
                        d.push_ms,
                        d.settle_ms
                    ));
                }
                o.body_yaw
            }
            None => {
                self.snap.off();
                self.turn_rx = None;
                body_yaw
            }
        };
        if let Some(h) = head {
            if self.want_recenter {
                self.want_recenter = false;
                self.center_yaw = heading_of(Vec3::new(h[1].x, h[1].y, 0.0));
                self.seat_ref = None;
                self.car_off = 0.0;
                self.aligning_since = 0;
                // Where the headset is now is "standing straight here", its height too (0.9.167:
                // the height only ever rose, and one taken too high left the body crouched with
                // no way back; pressed while crouching, standing up raises it again). A height
                // calibrated this session stays.
                if let Some(p) = pose.filter(|p| p.flags & FLAG_POSITION != 0) {
                    let n = neck_of(&p);
                    let y = lead::stand_height(
                        self.calib.map(|c| c.stand[1] - NECK_TO_EYES[1]),
                        n[1],
                        lead::seated(),
                    );
                    self.stand_ref = Some([n[0], y, n[2]]);
                }
                self.rise_since = 0;
            }
        }
        // Native turning (car.rs): the head's turn eats the offset kept from getting in or out;
        // on foot, the game's camera turned under the view comes off it (the view stays).
        let head_yaw = head.map(|h| heading_of(Vec3::new(h[1].x, h[1].y, 0.0)));
        if let (Some(a), Some(b)) = (head_yaw, self.prev_head_yaw) {
            self.car_off = car::gain(self.car_off, wrap_angle(a - b), cfg.veh_turn_gain);
        }
        self.prev_head_yaw = head_yaw;
        self.aim_hold_tick(
            now_us,
            body_yaw,
            head.is_some()
                && stick_x.is_none()
                && veh_frame.is_none()
                && self.chute_heading.is_none(),
        );
        // Sitting down, the view comes round with the body as it turns to the seat: never
        // further from the vehicle's front than the body is, and no faster than `veh_sit_turn`.
        let call_dt = if self.car_turn_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.car_turn_us) as f32 / 1_000_000.0).min(0.1)
        };
        self.car_turn_us = now_us;
        if let (Some(b), Some(t)) = (veh_frame, self.target) {
            if self.car_off != 0.0
                && cfg.veh_sit_turn > 0.0
                && viper_rt::engine::local_ped() == t.ped
            {
                // SAFETY: `t.ped` is the live local player ped (checked here).
                let body = unsafe { viper_rt::engine::heading(t.ped) };
                let room = wrap_angle(body - car::heading(b)).abs();
                self.car_off =
                    car::sit_turn(self.car_off, room, cfg.veh_sit_turn.to_radians() * call_dt);
            }
        }
        if self.aligning_since != 0 && veh_frame.is_none() {
            if let Some(p) = self.prev_gp {
                self.car_off = wrap_angle(self.car_off - wrap_angle(body_yaw - p));
            }
            self.prev_gp = Some(body_yaw);
        }
        // 0.9.143 (larpvr_view): the recentre follows the view larp-vr drew, so the hands and the
        // body (headset_to_world) agree with it: drawn = body + head - centre.
        // 0.9.144: larp-vr leaves the head's turn out while a trigger is held (its "aiming"):
        // seen from the drawn heading against the one this camera was given (with or without
        // the head's turn added); 3 frames in a row change the mode. Then this camera turns with
        // the head itself (as without larp-vr) and the recentre is left alone.
        if cfg.larpvr_view {
            if let (Some(hy), Some(drawn)) = (head_yaw, viewport::drawn_yaw()) {
                let rel = wrap_angle(hy - self.center_yaw);
                if let Some(set) = self.larp_set_yaw.filter(|_| rel.abs() > 0.1) {
                    let with = wrap_angle(drawn - (set + rel)).abs();
                    let without = wrap_angle(drawn - set).abs();
                    let says_adds = with < without;
                    if says_adds != self.larp_adds && (with - without).abs() > 0.05 {
                        self.larp_votes += 1;
                        if self.larp_votes >= 3 {
                            self.larp_adds = says_adds;
                            self.larp_votes = 0;
                            viper::log!(
                                "vr larp-vr: {} (head {:.0} deg from the centre)",
                                if says_adds {
                                    "larp-vr turns the view by the head again"
                                } else {
                                    "larp-vr holds the view (trigger held): this camera turns with the head"
                                },
                                rel.to_degrees()
                            );
                        }
                    } else {
                        self.larp_votes = 0;
                    }
                }
                if self.larp_adds {
                    let want = wrap_angle(hy + body_yaw - drawn);
                    let d = wrap_angle(want - self.center_yaw);
                    self.center_yaw =
                        wrap_angle(self.center_yaw + if d.abs() > 0.35 { d } else { d * 0.05 });
                }
            }
        }
        let larpvr = cfg.larpvr_view && self.larp_adds;
        let center_yaw = self.center_yaw;
        let flies = self.ride == ride::Ride::Flying;
        // The right stick pulled back (lookback.rs): behind the vehicle while it is held, or the
        // player turned round on foot.
        // Y gets in and out: from then on the body is on its way (the game tells of a seat to be
        // left only once it is), and the open neck would come through a view that looks back.
        if self.hands.pressed(0) & fingers::BTN_FACE2 != 0 {
            self.door_us = now_us.max(1);
        }
        let stick = self
            .may_look_back(
                now_us,
                head.is_some() && pose.is_some(),
                veh_frame.is_some(),
            )
            .then(|| self.hands.right_stick_both(now_us / 1000))
            .flatten();
        let (held, pulled) = self.pull.step(stick);
        let back = held && veh_frame.is_some() && !self.car.following(now_us);
        if back && !self.back {
            self.car_say(String::from("looking back (right stick)"));
        }
        self.back = back;
        lookback::set_beside(
            back && !flies && self.target.is_some_and(|t| !t.on_foot && t.cabin),
            now_us,
        );
        let make = |off: f32| {
            let vf = veh_frame.map(|b| {
                if flies {
                    car::turn_in_frame(b, off)
                } else {
                    car::turn_frame(b, off)
                }
            });
            let by = body_yaw + off;
            // Only the picture looks back: the hands and the body go by `vf`.
            let seen = vf.map(|b| {
                if back {
                    car::turn_in_frame(b, core::f32::consts::PI)
                } else {
                    b
                }
            });
            let rot = match (head, seen) {
                // larp-vr adds the head's turn to whatever camera is drawn.
                (Some(_), Some(b)) if larpvr => rotation_of(b),
                (Some(_), None) if larpvr => Rotation {
                    pitch: 0.0,
                    roll: 0.0,
                    yaw: by,
                },
                (Some(h), Some(b)) => car::compose_in(b, h, center_yaw, cfg.invert_roll),
                (None, Some(b)) => rotation_of(b),
                (Some(h), None) => compose(by, body_pitch, h, center_yaw, cfg.invert_roll),
                (None, None) => Rotation {
                    pitch: if cfg.mouse_pitch {
                        body_pitch
                    } else {
                        gp.pitch.clamp(-1.4, 1.4)
                    },
                    roll: 0.0,
                    yaw: by,
                },
            };
            (vf, by, rot)
        };
        let (mut vf, mut by, mut rot) = make(self.car_off);
        if switched && cfg.veh_keep_view && !cfg.veh_fade {
            if let Some(v) = self.view_yaw {
                // Getting in or out: the view keeps looking where it looked.
                let d = wrap_angle(v - rot.yaw);
                self.car_off = wrap_angle(self.car_off + d);
                (vf, by, rot) = make(self.car_off);
                self.car_say(alloc::format!(
                    "vr car: the view keeps its heading ({:.0} deg kept); it comes round as the head turns{}",
                    self.car_off.to_degrees(),
                    if vf.is_none() { ", and the game's camera turns under it" } else { "" }
                ));
                // On foot, the game's camera is turned under the view; in a vehicle, not.
                self.aligning_since = if vf.is_none() { now_us.max(1) } else { 0 };
                self.prev_gp = vf.is_none().then_some(body_yaw);
            }
        }
        if pulled && vf.is_none() {
            // Turned round: half a turn of the view at once, and the game's camera turned under it.
            self.car_off = wrap_angle(self.car_off + core::f32::consts::PI);
            (vf, by, rot) = make(self.car_off);
            self.aligning_since = now_us.max(1);
            self.prev_gp = Some(body_yaw);
            self.round_us = now_us.max(1);
            self.round_told = false;
            // Whether there is room to turn round the eyes was asked for another way of facing:
            // on the spot until the timer has asked again.
            TURN_ROOM.store(false, Ordering::Relaxed);
            self.car_say(String::from("turned round on foot (right stick)"));
        }
        // On foot after getting out: the game's camera turned (its right stick) towards the view.
        // (Not counting the time it could not: the weapon wheel open, or no call at all, a menu.)
        let gap = now_us.saturating_sub(self.align_call_us);
        self.align_call_us = now_us;
        let mut wait = wheel || gap > AIM_GAP_US;
        if self.aligning_since != 0 && vf.is_none() && !wheel && !phone::out(now_us) {
            // The mod has the stick meanwhile: the player's own turn goes on the view.
            let x = self.hands.right_stick(now_us / 1000).unwrap_or(0.0);
            let dt = (gap as f32 / 1_000_000.0).min(0.1);
            let d = self.own_turn.step(x, cfg.snap_turn.to_radians(), dt);
            if d != 0.0 {
                self.car_off = wrap_angle(self.car_off + d);
                (vf, by, rot) = make(self.car_off);
                wait = true;
            }
        } else {
            self.own_turn = lookback::OwnTurn::NEW;
        }
        if self.aligning_since != 0 && wait {
            self.aligning_since = (self.aligning_since + gap).min(now_us);
        }
        if self.aligning_since != 0 {
            if vf.is_some()
                || self.car_off.abs() < car::ALIGN_DONE
                || now_us.saturating_sub(self.aligning_since) > car::ALIGN_MAX_US
            {
                self.car_say(alloc::format!(
                    "vr car: the game's camera came round to the view ({:.1} deg left over, {} ms)",
                    self.car_off.to_degrees(),
                    now_us.saturating_sub(self.aligning_since) / 1000
                ));
                self.aligning_since = 0;
                self.prev_gp = None;
                self.turn_rx = None;
            } else {
                self.turn_rx = (!wheel).then(|| car::align_push(self.car_off));
            }
        }
        let veh_frame = vf;
        let body_yaw = by;
        if veh_frame.is_some() != self.veh_frame.is_some() {
            self.car_say(alloc::format!(
                "vr car: cockpit view {}; the view's heading changed by {:.0} deg",
                if veh_frame.is_some() {
                    "on (the vehicle's)"
                } else {
                    "off (the game's camera)"
                },
                self.view_yaw
                    .map_or(0.0, |v| wrap_angle(rot.yaw - v).to_degrees())
            ));
        }
        self.veh_frame = veh_frame;
        // Seated, the arms and the headset go by the vehicle's heading.
        let (body_yaw, body_pitch) =
            veh_frame.map_or((body_yaw, body_pitch), |b| (car::heading(b), 0.0));
        let turned = rot.pitch.is_finite() && rot.yaw.is_finite() && rot.roll.is_finite();
        if turned {
            // Where the player faces: a look back from the seat is not a turn.
            self.view_yaw = Some(if back {
                wrap_angle(rot.yaw + core::f32::consts::PI)
            } else {
                rot.yaw
            });
            self.larp_set_yaw = Some(rot.yaw);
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
        self.turn_body_tick(now_us);
        self.follow_head(cam, now_us);
        self.lead_tick(now_us, body_yaw, body_pitch, pose, turned.then_some(rot));
        // The body goes down and bends with the headset (body.rs).
        // (0.9.160) With the gun out in a vehicle the body is held as if standing still: the
        // game's shot bends it to the window, and the open neck came into the picture.
        // Not while getting in or out; nor on a motorcycle: there the neck does not show, and a
        // body held away from the game's pose was left undrawn in some frames.
        // Nor ducking (B held, the game's own button for it): the body is the game's then, and the
        // picture goes down with it.
        let b_held = self.target.is_some_and(|t| !t.on_foot)
            && self.hands.pressed(1) & fingers::BTN_FACE2 != 0;
        if !b_held {
            self.duck_held_us = 0;
        } else if self.duck_held_us == 0 {
            self.duck_held_us = now_us.max(1);
        } else if now_us.saturating_sub(self.duck_held_us) >= DUCK_HELD_US {
            self.duck_until_us = now_us + DUCK_UP_US;
        }
        let seated_gun = self.config.veh_hold_body
            && !self.car.following(now_us)
            && now_us >= self.duck_until_us
            && self.target.is_some_and(|t| {
                !t.on_foot && t.cabin && t.armed && viper_rt::engine::local_ped() == t.ped
            });
        body::set_seated(seated_gun);
        body::set_lean(
            (self.lean_ped.length() > 0.0 || seated_gun).then_some(self.lean_ped),
            now_us,
        );
        // (0.9.109) And the ped's speed: standing still, the body is planned from its kept
        // stance, not from the game's pose (body.rs). While a real step in the room pushes the
        // ped (roomstep.rs) it walks, whatever its speed is yet.
        body::set_speed(
            self.target
                .filter(|t| t.on_foot && viper_rt::engine::local_ped() == t.ped)
                // SAFETY: `t.ped` is the local player's ped right now.
                .and_then(|t| unsafe { viper_rt::engine::velocity(t.ped) })
                .filter(|v| v.is_finite())
                .map(|v| {
                    if crate::roomstep::walking_now() {
                        v.length().max(1.0)
                    } else {
                        v.length()
                    }
                })
                .or(seated_gun.then_some(0.0)),
            now_us,
        );
        self.look = viper_rt::math::look_direction(rot);
        self.scope_view = None;
        self.reach(now_us, body_yaw, body_pitch, pose);
        // The eye at a rifle's scope: the picture is what is seen in it (scope.rs).
        match self.scope_view.filter(|_| turned) {
            Some(v) => {
                let flat = libm::sqrtf(v.dir.x * v.dir.x + v.dir.y * v.dir.y);
                let along = Rotation {
                    pitch: libm::atan2f(v.dir.z, flat),
                    roll: 0.0,
                    yaw: heading_of(Vec3::new(v.dir.x, v.dir.y, 0.0)),
                };
                if cam.set_rotation(along).is_ok() {
                    viewport::set_scope(Some([v.by.x, v.by.y, v.by.z]));
                } else {
                    self.scope_view = None;
                    viewport::set_scope(None);
                }
            }
            None => viewport::set_scope(None),
        }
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
            // (Fishing, the left stick pulls at the fish.)
            (cfg.strafe
                && !testing
                && !tool::fishing(now_us)
                && me.is_some_and(|t| t.armed || cfg.sidestep.is_some()))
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
                    let (mut at, mut follow) =
                        stand_direction(self.stand, self.stand_follow, heading, face, turn);
                    // giro3: armed, the body comes round to the head (and gun hand) all the time.
                    if turned && cfg.aim_body_head && t.armed {
                        at = torso_ease(
                            self.stand.unwrap_or(heading),
                            torso_target(face, now_us),
                            now_us,
                        );
                        follow = false;
                        TORSO_N.fetch_add(1, Ordering::Relaxed);
                    }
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
        // giro2/giro3b: armed, the body is held to the head (eased) also with the stick moved or
        // the ped moving (giro3b: walking with the pistol drawn it stayed 50 deg off and the first
        // shot swung it 100 deg), unless it steps to a side or the player aims (above / below).
        if !side && !standing && turned && cfg.aim_body_head && !aiming {
            if let (Some(method), Some(t)) = (cfg.sidestep, me.filter(|t| t.armed && own)) {
                if SHOT_HOLD_US > 0 {
                    // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                    let from = self
                        .stand
                        .unwrap_or_else(|| unsafe { viper_rt::engine::heading(t.ped) });
                    let at = torso_ease(from, torso_target(face, now_us), now_us);
                    // SAFETY: as above.
                    unsafe { sidestep::apply(method, t.ped, now_us, Some(at)) };
                    self.stand = Some(at);
                    self.stand_follow = false;
                    standing = true;
                    AIM_HEAD_N.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if !side && !standing {
            // Under the player's aim the game has the body, at the head: when the aim ends with
            // the stick at rest, the body is held there at once, as after a step.
            let prev_stand = self.stand;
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
                if turned && cfg.aim_body_head {
                    // giro2: the body to the head, strafing still said (the game's own answer);
                    // giro3: eased from where it stood.
                    // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                    let from =
                        prev_stand.unwrap_or_else(|| unsafe { viper_rt::engine::heading(t.ped) });
                    let at = torso_ease(from, torso_target(face, now_us), now_us);
                    self.stand = Some(at);
                    // SAFETY: as above.
                    unsafe { sidestep::apply(method, t.ped, now_us, Some(at)) };
                    AIM_HEAD_N.fetch_add(1, Ordering::Relaxed);
                } else {
                    // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                    unsafe { sidestep::apply(method.only_strafing(), t.ped, now_us, None) };
                }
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
        let fov = self.fov_for(pose);
        let fov = if self.scope_view.is_some() {
            scope::fov(self.zoom_now(now_us))
        } else {
            fov
        };
        if (self.applied_fov - fov).abs() > 0.05 && cam.set_fov(fov).is_ok() {
            self.applied_fov = fov;
        }
        // For the host: what this call turned the camera with.
        let driven = pose.is_some() && head.is_some() && turned;
        // On foot with the VR menu closed: the host may turn the left stick to the left hand.
        let on_foot = me.is_some() && !vrmenu::is_open();
        // 0.9.150: empty hands with the arms on: the triggers make fists, a swing punches.
        // 0.9.164: is the phone out? (On foot and in a vehicle; phone.rs.)
        phone::set_on(cfg.phone_face);
        if let Some(t) = self
            .target
            .filter(|t| viper_rt::engine::local_ped() == t.ped)
        {
            // SAFETY: inside the hook; the local player's ped right now.
            unsafe {
                phone::look(t.ped, now_us);
                pedask::SWIMMING.look(t.ped, now_us);
                pedask::HOLDING.look(t.ped, now_us);
                // Every call with the phone out: B must stop at once as it goes away.
                if phone::out(now_us) {
                    pedask::HELD_UP.now(t.ped, now_us);
                }
                pedask::ROAMING.look(t.ped, now_us);
                pedask::LADDER.look(t.ped, now_us);
                ride::look(t.ped, t.on_foot, now_us);
            }
            // On a ladder the hands climb it (climb.rs): the push goes where the room walk's does.
            let ladder = pedask::LADDER.yes(now_us) && !pedask::LADDER.just_no();
            if ladder && climb::on() && cfg.arms && !vrmenu::is_open() {
                // SAFETY: as above.
                let z = unsafe { viper_rt::engine::position(t.ped) }.z;
                let push = self
                    .climb
                    .step(now_us, core::mem::take(&mut self.climb_hands), z);
                self.game.step = push.map(|y| roomstep::to_xinput([0.0, y]));
            } else {
                self.climb.leave();
            }
            // In the water the arms swim (swim.rs), with the same push.
            let hands = core::mem::take(&mut self.swim_hands);
            let swims = swim::on() && !ladder && pedask::SWIMMING.yes(now_us);
            if swims && cfg.arms && !vrmenu::is_open() {
                let push = hands.and_then(|(h, head)| self.swim.step(now_us, h, head));
                swim::told(hands.is_some(), push.is_some());
                if let Some(y) = push {
                    self.game.step = Some(roomstep::to_xinput([0.0, y]));
                }
            } else {
                self.swim.leave();
            }
            // Who is run into staggers (bump.rs), while the player just moves about on foot.
            if bump::on() {
                let fallen = self.follower.fallen(ARMS_FALL_STREAK);
                let free = t.on_foot && !fallen && !ladder && !swims && !scene::live();
                let free = free && pedask::ROAMING.yes(now_us) && !vrmenu::is_open();
                bump::may(now_us, free, !t.armed && !tool::out(now_us));
            }
        }
        let seated = self
            .target
            .is_some_and(|t| !t.on_foot && viper_rt::engine::local_ped() == t.ped);
        // 0.9.269: nor with the binoculars, the rod or the flashlight in the hand (tool.rs).
        let fists = cfg.fists
            && cfg.arms
            && me.is_some_and(|t| !t.armed)
            && !phone::out(now_us)
            && !tool::out(now_us);
        // 0.9.204: a knife or a bat hits with the arm's swing too.
        let blade =
            cfg.arms && me.is_some_and(|t| t.armed) && blade::swings() && !phone::out(now_us);
        fingers::set_fists(fists && on_foot);
        let free = on_foot
            && self.wheel == wheel::Phase::Off
            && !self.hands.wheel()
            && !self.hands.map()
            && !phone::out(now_us)
            && !scene::live()
            && !ride::chute(now_us);
        let empty = me.is_some_and(|t| !t.armed) && !tool::out(now_us);
        minigame::may(now_us, free, empty);
        self.game.turned(
            now_us / 1000,
            driven,
            self.link.last_seq,
            self.applied_fov,
            // At a scope the game is told the player aims: its bullets go then where the cross is.
            !wheel && (self.strafing || self.scope_view.is_some()),
            self.turn_rx,
            on_foot,
            seated,
            fists && !wheel,
            blade && !wheel,
        );
        if wheel && turned {
            self.own_view(rot, if driven { self.link.last_seq } else { 0 });
        }
        if core::mem::take(&mut self.game.just_opened) {
            self.events |= EV_GAME_OPENED;
        }
    }

    /// 0.9.192: whether the left controller is at the steering wheel (car.rs), for the host: its grip
    /// takes the wheel there, and the gun anywhere else.
    fn left_at_wheel(&mut self, now_us: u64, t: Target, hands: Option<Hands>, pose: Option<Pose>) {
        let at = hands
            .and_then(|h| h.pos[0])
            .zip(pose.filter(|p| p.flags & FLAG_POSITION != 0))
            .zip(self.veh_frame)
            .map(|((h, p), b)| {
                let from_head = [h[0] - p.pos[0], h[1] - p.pos[1], h[2] - p.pos[2]];
                let v = turn(-self.center_yaw, xr_to_game(from_head)) * self.scales().1;
                let lean = if self.config.head_position && self.verify.ok() {
                    self.car_lean
                } else {
                    Vec3::new(0.0, 0.0, 0.0)
                };
                // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
                let axes = unsafe { viper_rt::engine::basis(t.ped) };
                car::on_seat(b, axes, lean + v)
            });
        self.left_up = at.map(|v| v.z);
        // The wheel is where it was, though the eyes are lower.
        let at = at.map(|v| v + self.duck_off());
        self.left_grips(at);
        let quiet = holster::car_quiet(now_us);
        let at = at.filter(|v| t.drives && !vrmenu::is_open() && car::may_take(t.armed, quiet, *v));
        // The game's own hands are on the wheel: they say how far its place goes.
        let eyes = self.applied_off.unwrap_or(t.base);
        let own = pose::own_hands().map(|h| h - eyes);
        let place = car::Place::CAR.with(own);
        // The first times it comes there are logged, with the game's own hands to compare.
        if car::left_hand(at, place, now_us) && self.wheel_notes < WHEEL_NOTES {
            self.wheel_notes += 1;
            let [l, r] = own;
            let at = at.unwrap_or(l);
            self.car_say(alloc::format!(
                "the left hand is at the wheel: ({:.2}, {:.2}, {:.2}) from the eyes; the game's own hands at ({:.2}, {:.2}, {:.2}) and ({:.2}, {:.2}, {:.2})",
                at.x, at.y, at.z, l.x, l.y, l.z, r.x, r.y, r.z
            ));
        }
    }

    /// (0.9.223, carhands.rs) In a car, seated: whose each hand is.
    fn car_hands(&mut self, now_us: u64, t: Target) -> [carhands::Whose; 2] {
        let may = carhands::on()
            && !t.on_foot
            && t.cabin
            && !ride::flying(now_us)
            && !self.back
            && !self.car_following
            && !self.car.following(now_us)
            && !vrmenu::is_open()
            && !phone::out(now_us);
        if !may {
            self.car_own = carhands::Own::NEW;
            return [carhands::Whose::Game; 2];
        }
        // SAFETY: inside the hook (or the timer); `t.ped` is the local player's ped right now.
        let speed = unsafe { viper_rt::engine::velocity(t.ped) }.map_or(0.0, |v| v.length());
        self.car_own.step(
            &carhands::Seen {
                drives: t.drives,
                speed,
                grips: [self.hands.grip(0), self.hands.grip(1)],
                left_steers: self.hands.steers(),
            },
            now_us,
        )
    }

    /// An open hand on the middle of the steering wheel (horn.rs). Both hands as [`Self::left_at_wheel`]
    /// has the left one.
    fn horn_hands(&mut self, now_us: u64, t: Target, hands: Option<Hands>, pose: Option<Pose>) {
        if !horn::on() || !t.drives || vrmenu::is_open() {
            return;
        }
        let (Some(h), Some(p), Some(b)) = (
            hands,
            pose.filter(|p| p.flags & FLAG_POSITION != 0),
            self.veh_frame,
        ) else {
            return;
        };
        let scale = self.scales().1;
        let lean = if self.config.head_position && self.verify.ok() {
            self.car_lean
        } else {
            Vec3::new(0.0, 0.0, 0.0)
        };
        // SAFETY: inside the hook; `t.ped` is the local player's ped right now.
        let axes = unsafe { viper_rt::engine::basis(t.ped) };
        let seat = |v: Vec3| car::on_seat(b, axes, v);
        let eyes = self.applied_off.unwrap_or(t.base);
        let off = eyes + self.duck_off();
        let steers = self.hands.steers();
        let tune = self.config.hand_tune;
        let both = [0, 1].map(|k| {
            let at = h.pos[k]?;
            let from_head = [at[0] - p.pos[0], at[1] - p.pos[1], at[2] - p.pos[2]];
            let v = turn(-self.center_yaw, xr_to_game(from_head)) * scale;
            let (along, _) = grip_directions(h.rot[k]?, k == 1, tune)?;
            Some(horn::Hand {
                palm: off + seat(lean + v),
                along: seat(turn(-self.center_yaw, xr_to_game(along))),
                grip: h.buttons[k]?.grip,
                // (In a vehicle the game's gun is in the left hand.)
                free: k == 1 || !steers && !t.armed,
            })
        });
        self.horn.hands(now_us, eyes, both);
    }

    /// How many times closer what is seen in a scope or in the binoculars is.
    fn zoom_now(&self, now_us: u64) -> f32 {
        if tool::looking(now_us) {
            self.optic.zoom()
        } else {
            scope::zoom()
        }
    }

    /// For the log: where the left grip closes in a vehicle, and what it takes there.
    fn left_grips(&mut self, at: Option<Vec3>) {
        let steers = self.hands.steers();
        let closed = holster::car_held(self.left_was[1], self.hands.grip(0).unwrap_or(0.0));
        let was = core::mem::replace(&mut self.left_was, [steers, closed]);
        let took = if steers && !was[0] {
            "the wheel"
        } else if closed && !was[1] {
            "the gun"
        } else {
            return;
        };
        if let Some(at) = at.filter(|_| self.wheel_notes < WHEEL_NOTES) {
            self.wheel_notes += 1;
            self.car_say(alloc::format!(
                "the left grip closed on {took} at ({:.2}, {:.2}, {:.2}) from the eyes",
                at.x,
                at.y,
                at.z
            ));
        }
    }

    /// The left hand for the gun in a vehicle (holster.rs).
    fn car_hand(&self, now_us: u64, t: Target, hands: Option<Hands>) -> Option<holster::CarHand> {
        let grip = self.hands.grip(0).filter(|_| !ride::flying(now_us))?;
        Some(holster::CarHand {
            grip,
            trigger: hands.and_then(|h| h.buttons[0]).map_or(0.0, |b| {
                if b.trigger.is_finite() {
                    b.trigger
                } else {
                    0.0
                }
            }),
            steers: self.hands.steers(),
            armed: t.armed,
            up: self.left_up,
        })
    }

    /// With empty hands on foot (`bare`): is the right trigger a fist, or a minigame's (minigame.rs)?
    fn minigame(&mut self, now_us: u64, ped: usize, h: Hands, head: [f32; 3], bare: bool) {
        // SAFETY: the caller's: inside the hook (or the timer), the local player's ped right now.
        let at = unsafe { viper_rt::engine::position(ped) };
        let pulls = h.buttons.map(|b| b.map_or(0.0, |b| b.trigger));
        let seen = h.pos[1].filter(|_| bare).map(|o| minigame::Seen {
            left: pulls[0],
            right: pulls[1],
            hand: Vec3::new(o[0] - head[0], o[1] - head[1], o[2] - head[2]),
            at,
            near: !strike::alone(now_us),
            fights: strike::fights(now_us),
        });
        let how = self.taps.tick(now_us, seen);
        if !minigame::on() || !bare {
            return;
        }
        let idle = pulls[1] < 0.1 && !minigame::plays(now_us) && pedask::ROAMING.yes(now_us);
        // SAFETY: as above.
        let has = |n| unsafe { pedask::ROAMING.other(ped, n) };
        if let Some(line) = self.learn.step(now_us, how, idle, has) {
            // The timer writes it, not the camera's hook.
            self.arm_note = Some(line);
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
        action::set_on_foot(t.on_foot);
        let own = self.car_hands(now_us, t);
        let eased = self.car_ease.step(own, now_us);
        let mine = own != [carhands::Whose::Game; 2];
        let fallen = self.follower.fallen(ARMS_FALL_STREAK) || lying_down(t.ped, t.on_foot, now_us);
        // Before the pause below: in a fall the arms may be the game's.
        let pulled = self.hands.read(now_us / 1000).map_or(0.0, |h| {
            h.buttons[pose::gun_hand()].map_or(0.0, |b| b.trigger)
        });
        // SAFETY: inside the hook (or the timer); `t.ped` is the local player's ped right now.
        unsafe {
            let free = !fallen
                && !pedask::SWIMMING.yes(now_us)
                && !pedask::LADDER.yes(now_us)
                && !ride::flying(now_us)
                && !ride::chute(now_us)
                // A weapon that fires: not a bat, not something to throw.
                && !blade::swings()
                && !throw::is_thrown(reload::weapon());
            airfire::frame(now_us, t.ped, t.on_foot && t.armed && free, pulled)
        };
        // Before the pause below: who swims flat counts as fallen there.
        if swim::on() && pedask::SWIMMING.yes(now_us) {
            let hands = self.hands.read(now_us / 1000);
            self.swim_hands = hands.zip(pose).map(|(h, p)| (h.pos, p.orient));
        }
        match arm_pause(
            t.on_foot,
            t.armed,
            fallen,
            self.config.arms_in_vehicle || mine,
            self.config.arms_on_fall,
        ) {
            ArmPause::Vehicle => {
                let hands = self.hands.read(now_us / 1000);
                self.left_at_wheel(now_us, t, hands, pose);
                self.horn_hands(now_us, t, hands, pose);
                holster::in_car(now_us, self.car_hand(now_us, t, hands));
                self.arm_paused[0] += 1;
                pose::set_goals(now_us, [None; 2], [None; 2]);
                // The arms stay the game's, but the skeleton is still learnt: the head is hidden
                // in a vehicle too (lead.rs), also when the mod starts with the player in one.
                if self.config.camera_lead && self.config.head_hide {
                    // SAFETY: inside the hook (or the timer); `t.ped` is the local player's ped.
                    if let Some(line) = unsafe { pose::prepare(t.ped) } {
                        self.arm_note = Some(line);
                    }
                }
                return;
            }
            ArmPause::Fallen => {
                holster::clear();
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
        // SAFETY: as above.
        unsafe { bodysize::see(t.ped, now_us) };
        let hands = self.hands.read(now_us / 1000);
        self.climb_hands = [0, 1].map(|k| {
            let h = hands.as_ref()?;
            Some((h.pos[k]?[1], h.buttons[k]?.grip))
        });
        self.left_at_wheel(now_us, t, hands, pose);
        self.horn_hands(now_us, t, hands, pose);
        if core::mem::take(&mut self.hands.just_opened) {
            self.arm_note.get_or_insert_with(|| {
                String::from("vr arms: shared hands block opened (host 0.3 or later)")
            });
        }
        let mut goals = [None; 2];
        let mut turns = [None; 2];
        let mut holster_goals: [Option<Vec3>; 2] = [None; 2];
        let mut food_free = [false; 2];
        let mut marks: [Option<guide::Mark>; 3] = [None; 3];
        let mut in_scope: Option<guide::Mark> = None;
        let mut dot: Option<guide::Mark> = None;
        let mut gauge: [Option<guide::Mark>; 2] = [None; 2];
        let mut gun_hand: Option<scope::Hand> = None;
        if let (Some(h), Some(p), Some(eyes)) = (
            hands,
            pose.filter(|p| p.flags & FLAG_POSITION != 0),
            self.applied_off,
        ) {
            let cfg = self.config;
            // Where the picture is: the eye point, the headset's movement and the camera on the
            // eyes (eyes.rs), so the hands stay where the controllers are in the view.
            let eyes = eyes + self.lean_ped + self.eye_shift + self.wall_ped;
            airfire::eyes(eyes);
            let arm_scale = self.scales().1;
            // SAFETY: as above.
            let axes = unsafe { viper_rt::engine::basis(t.ped) };
            // 0.9.192: in a vehicle the headset moves the picture in the cabin (`car_tick`): leaning
            // to the window left the hand with the gun behind.
            let eyes = match self.veh_frame {
                Some(b) if !t.on_foot && cfg.head_position && self.verify.ok() => {
                    eyes + car::on_seat(b, axes, self.car_lean) + self.duck_off()
                }
                _ => eyes,
            };
            // And the view leans with the vehicle on a slope: the hands with it.
            let frame = self.veh_frame.filter(|_| !t.on_foot);
            let world = |v: [f32; 3]| match frame {
                Some(b) => car::in_frame(b, turn(-self.center_yaw, xr_to_game(v))),
                None => headset_to_world(v, body_yaw, body_pitch, self.center_yaw),
            };
            // Fists (strike.rs): empty hands on foot, with nothing else to do.
            let bare = cfg.fists
                && cfg.arms
                && t.on_foot
                && !t.armed
                && !tool::out(now_us)
                && self.wheel == wheel::Phase::Off
                && !vrmenu::is_open()
                && !phone::out(now_us)
                && !pedask::LADDER.yes(now_us)
                && !pedask::SWIMMING.yes(now_us)
                && !ride::chute(now_us)
                && (!pedask::ROAMING.no(now_us) || strike::fights(now_us));
            let fists = bare && strike::on() && !minigame::busy(now_us);
            let mut from_eyes: [Option<Vec3>; 2] = [None; 2];
            let mut may_hit = [false; 2];
            for (k, goal) in goals.iter_mut().enumerate() {
                let Some(at) = h.pos[k] else { continue };
                let grip = world([at[0] - p.pos[0], at[1] - p.pos[1], at[2] - p.pos[2]]);
                from_eyes[k] = Some(grip);
                may_hit[k] = fists && !grab::holds(k) && (k == 1 || !food::busy(now_us));
                // Loose things (grab.rs): an empty hand with nothing else to do.
                let free = grab::live()
                    && (self.wheel == wheel::Phase::Off || grab::holds(k))
                    && t.on_foot
                    && !vrmenu::is_open()
                    && !(climb::on() && pedask::LADDER.yes(now_us))
                    && if k == 1 {
                        !t.armed && !phone::out(now_us) && !tool::out(now_us)
                    } else {
                        twohand::holding(now_us) <= 0.0
                            && !twohand::magazine(now_us).0
                            && !twohand::belt_claims(now_us)
                    }
                    && (grab::holds(k) || !holster::inside(now_us, k));
                food_free[k] = free;
                let free = free && (k == 1 || grab::holds(0) || !food::busy(now_us));
                let squeeze = h.buttons[k].map(|b| b.grip).filter(|_| free);
                let opened = self.grab_arms[k].opened(now_us, squeeze.map(|g| (grip, g)));
                grab::grip(now_us, k, squeeze, opened);
                // Something to throw in the hand (throw.rs).
                let thing = throw::on()
                    && t.on_foot
                    && !vrmenu::is_open()
                    && throw::is_thrown(reload::weapon());
                let held = h.buttons[k].filter(|_| thing && throw::held_by(k));
                if let Some(v) = self.grip_arms[k].step(now_us, held.map(|b| (grip, b.grip))) {
                    throw::let_go(now_us, grip, v);
                }
                if k == 1 {
                    let hand = h.buttons[1].filter(|_| thing).map(|b| (grip, b.trigger));
                    if let Some(v) = self.arm.step(now_us, hand) {
                        throw::thrown(now_us, grip, v);
                    }
                    // giro3: where the gun hand is, seen from the head.
                    let flat = Vec3::new(grip.x, grip.y, 0.0);
                    let d = libm::sqrtf(flat.x * flat.x + flat.y * flat.y);
                    if d.is_finite() && d > 0.05 {
                        HAND_YAW[0].store(heading_of(flat).to_bits(), Ordering::Relaxed);
                        HAND_YAW[1].store(d.to_bits(), Ordering::Relaxed);
                        HAND_US.store(now_us, Ordering::Relaxed);
                    }
                }
                // How the hand is turned, if the controller says: its fingers and its thumb's side.
                let turn = h.rot[k]
                    .filter(|_| cfg.hand_turn)
                    .and_then(|q| grip_directions(q, k == 1, cfg.hand_tune))
                    .map(|(a, t)| (world(a), world(t)));
                if k == 1 {
                    gun_hand = turn.map(|(a, t)| (grip, a, t));
                }
                // 0.9.164: with the phone out, its screen looks at the eyes (phone.rs).
                let turn = if k == 1 && t.on_foot && phone::out(now_us) {
                    phone::facing(grip).or(turn)
                } else {
                    turn
                };
                *goal = hand_goal(
                    eyes,
                    wrist_from_grip(grip, turn, k == 1, cfg.hand_back, cfg.hand_depth) * arm_scale,
                    axes,
                );
                self.arm_goals[k] += u32::from(goal.is_some());
                holster_goals[k] = *goal;
                let [r, f, u] = axes;
                turns[k] = goal.and(turn).map(|(a, t)| {
                    (
                        Vec3::new(a.dot(r), a.dot(f), a.dot(u)),
                        Vec3::new(t.dot(r), t.dot(f), t.dot(u)),
                    )
                });
            }
            if strike::on() {
                let trigger = h.buttons.map(|b| b.map_or(0.0, |b| b.trigger));
                let axes = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]].map(&world);
                strike::real([0, 1].map(|k| {
                    let at = xr_to_game(h.pos[k]?);
                    Some(strike::Real {
                        us: now_us,
                        at,
                        axes,
                    })
                }));
                strike::hands(now_us, may_hit, trigger, from_eyes, self.look);
            }
            self.minigame(now_us, t.ped, h, p.pos, bare);
            // The eye at a rifle's scope (scope.rs): only with a host that can show it.
            let sighted = scope::on()
                && self.wheel == wheel::Phase::Off
                && t.on_foot
                && t.armed
                && !vrmenu::is_open()
                && !phone::out(now_us)
                && guide::has_scope()
                && arsenal::has_scope(reload::weapon());
            if let Some(line) = pose::gun_line().filter(|_| sighted) {
                let [r, f, u] = axes;
                // SAFETY: as above.
                let eye = unsafe { viper_rt::engine::position(t.ped) }
                    + r * eyes.x
                    + f * eyes.y
                    + u * eyes.z;
                self.scope_view = {
                    let (start, dir) = self.scope.line(now_us, eye, gun_hand, line.start, line.dir);
                    self.scope.step(now_us, eye, self.look, start, dir)
                };
            }
            // The binoculars at the eyes, or raised with the left trigger (tool.rs).
            let pulls = [0, 1].map(|k| h.buttons[k].map_or(0.0, |b| b.trigger));
            let free = t.on_foot && self.wheel == wheel::Phase::Off && !vrmenu::is_open();
            let free = free && !phone::out(now_us);
            if free && guide::has_scope() && tool::is_optic(now_us) {
                let far = from_eyes[1].map(|v| v.length());
                let push = self
                    .hands
                    .right_stick_both(now_us / 1000)
                    .map_or(0.0, |s| s[1]);
                self.scope_view = self.optic.step(now_us, self.look, pulls[0], far, push);
            } else {
                self.optic.off();
            }
            let b = h.buttons[1].and_then(|b| b.bits);
            let b = b.is_some_and(|b| b & fingers::BTN_FACE2 != 0);
            let walks = tool::fishing(now_us) && {
                let (lr, ud) = stick_now();
                let reel = self.hands.right_stick_both(now_us / 1000);
                libm::hypotf(lr, ud) > 0.5 && reel.is_none_or(|[x, y]| libm::hypotf(x, y) < 0.3)
            };
            let pulls = tool::Pulls {
                left: pulls[0],
                right: pulls[1],
                b,
                walks,
            };
            // SAFETY: as above.
            let at = unsafe { viper_rt::engine::position(t.ped) };
            self.line.tick(now_us, free, pulls, at);
            let zoom = self.zoom_now(now_us);
            in_scope = self.scope_view.map(|v| {
                let d =
                    world_to_headset(v.dir * scope::AT_M, body_yaw, body_pitch, self.center_yaw);
                guide::Mark {
                    at: [p.pos[0] + d[0], p.pos[1] + d[1], p.pos[2] + d[2]],
                    radius: scope::RADIUS_M,
                    kind: scope::kind(zoom),
                }
            });
            // The aim dot (0.9.230), in the place itself and not in the interface, which hangs on a
            // panel that is no window on the world.
            if let Some(l) = pose::gun_line().filter(|_| {
                DOT_ON.load(Ordering::Relaxed)
                    && pose::hand_aim()
                    && guide::has_dot()
                    && in_scope.is_none()
                    && !vrmenu::is_open()
            }) {
                let [r, f, u] = axes;
                // SAFETY: as above.
                let camera = unsafe { viper_rt::engine::position(t.ped) }
                    + r * eyes.x
                    + f * eyes.y
                    + u * eyes.z;
                let ahead = f32::from_bits(DOT_LAST_M.load(Ordering::Relaxed));
                let d = world_to_headset(
                    l.start + l.dir * ahead - camera,
                    body_yaw,
                    body_pitch,
                    self.center_yaw,
                );
                // For the log: the same seen from the head, and from where (see `dot_tick`).
                let q = p.orient;
                let seen = head::rotate([-q[0], -q[1], -q[2], q[3]], Vec3::new(d[0], d[1], d[2]));
                let [side, high] = dot_angles(seen.x, seen.y, -seen.z);
                for (to, n) in DOT_CHECK
                    .iter()
                    .zip([side, high, camera.x, camera.y, camera.z])
                {
                    to.store(n.to_bits(), Ordering::Relaxed);
                }
                dot = guide::dot_at(d, dot_side() / DOT_SIDE)
                    .filter(|_| ahead > 0.0)
                    .map(|(v, radius)| guide::Mark {
                        at: [p.pos[0] + v[0], p.pos[1] + v[1], p.pos[2] + v[2]],
                        radius,
                        kind: guide::DOT,
                    });
            }
            DOT_IN_SPACE.store(dot.is_some(), Ordering::Relaxed);
            // The rounds beside the gun and who speaks (gauges.rs).
            if guide::has_gauges() {
                // (As the hands go to the world, in a vehicle on a slope too.)
                let place = |d: Vec3| {
                    let v = match frame {
                        Some(b) => {
                            let g = turn(self.center_yaw, car::to_frame(b, d));
                            [g.x, g.z, -g.y]
                        }
                        None => world_to_headset(d, body_yaw, body_pitch, self.center_yaw),
                    };
                    [p.pos[0] + v[0], p.pos[1] + v[1], p.pos[2] + v[2]]
                };
                let gun = magazine::rounds().filter(|_| {
                    t.armed
                        && in_scope.is_none()
                        && self.wheel == wheel::Phase::Off
                        && !vrmenu::is_open()
                        && !phone::out(now_us)
                });
                let seen = gun.zip(gun_hand).zip(pose::gun_line());
                let to = seen.and_then(|((_, (grip, _, thumb)), l)| {
                    let long = arsenal::of(reload::weapon()).is_some_and(|a| !a.short);
                    gauges::place(grip, l.dir, thumb, long).map(|at| (at, self.look, l.dir))
                });
                let big = self.rounds.step(now_us, to);
                gauge[0] =
                    to.zip(gun)
                        .filter(|_| big > 0.3)
                        .map(|((at, ..), (clip, few, kept))| guide::Mark {
                            at: place(at),
                            radius: gauges::HALF_M * big,
                            kind: gauges::kind(clip, few, kept),
                        });
                // (Not with a menu on the panel: their strip would be cut out of it.)
                let free = self.wheel == wheel::Phase::Off && !vrmenu::is_open();
                gauge[1] = gauges::speaker(now_us)
                    .filter(|_| free)
                    .map(|(head, kind)| {
                        let [r, f, u] = axes;
                        // SAFETY: as above.
                        let camera = unsafe { viper_rt::engine::position(t.ped) }
                            + r * eyes.x
                            + f * eyes.y
                            + u * eyes.z;
                        guide::Mark {
                            at: place(head - camera),
                            radius: 0.1,
                            kind,
                        }
                    });
            }
            // The rings of light (guide.rs): from the eyes, as the picture shows things.
            if guide::on() && !vrmenu::is_open() && in_scope.is_none() {
                let place = |d: Vec3, radius: f32, kind: u32| {
                    let v = world_to_headset(d, body_yaw, body_pitch, self.center_yaw);
                    let at = [p.pos[0] + v[0], p.pos[1] + v[1], p.pos[2] + v[2]];
                    guide::Mark { at, radius, kind }
                };
                let [r, f, u] = axes;
                let in_world = |v: Vec3| r * v.x + f * v.y + u * v.z;
                // Told among the skeleton's bones: where they are drawn (bodysize.rs).
                let drawn = bodysize::factor();
                if t.on_foot && reload::is_on() && t.armed && magazine::wanted(now_us) {
                    marks[2] = twohand::reload_goal(now_us).map(|(at, gun, there)| {
                        place(
                            in_world(at * drawn - eyes),
                            if gun { 0.032 } else { 0.045 },
                            u32::from(there),
                        )
                    });
                }
                // The slide or the pump that waits for the hand, unless rounds are on their way.
                if let Some((at, there)) = twohand::act_goal(now_us).filter(|_| {
                    t.on_foot && t.armed && !magazine::empty() && !twohand::magazine(now_us).0
                }) {
                    marks[2] = Some(place(in_world(at * drawn - eyes), 0.032, u32::from(there)));
                }
                // SAFETY: as above.
                let camera = unsafe { viper_rt::engine::position(t.ped) } + in_world(eyes);
                for (k, mark) in marks[..2].iter_mut().enumerate() {
                    *mark = guide::near(k, now_us).map(|at| place(at - camera, 0.022, 1));
                }
            }
        }
        guide::publish(
            self.link.last_seq,
            in_scope
                .into_iter()
                .chain(dot)
                .chain(gauge.into_iter().flatten())
                .chain(marks.into_iter().flatten()),
        );
        // The fingers as the controllers' trigger, grip and buttons say (fingers.rs); the
        // support hand of the two-hand hold round the barrel.
        fingers::set_support(0, now_us, twohand::holding(now_us));
        fingers::set_input(
            now_us,
            hands.map_or([None; 2], |h| {
                let mut k = 0;
                h.buttons.map(|b| {
                    // Round something picked up the forefinger closes too.
                    let all = grab::holds(k);
                    k += 1;
                    // Round the steering wheel all of them (the host keeps that grip to itself).
                    let wheel = own[k - 1] == carhands::Whose::Wheel;
                    b.map(|b| {
                        let grip = if wheel { 1.0 } else { b.grip };
                        (
                            if all || wheel {
                                b.trigger.max(grip)
                            } else {
                                b.trigger
                            },
                            grip,
                            b.bits,
                        )
                    })
                })
            }),
            t.armed,
        );
        if let Some(eyes) = self.applied_off {
            // Held before a wall (wall.rs) the picture moves, and the hands with it; the body's own
            // places are as far from the eyes as before.
            let body_eyes = eyes + self.wall_ped;
            // On a ladder the grips hold on to it: no gun comes out of a holster.
            let climbing = climb::on() && pedask::LADDER.yes(now_us);
            // (0.9.269) A cast goes over the shoulder with the grip closed on the rod.
            let works = tool::busy(now_us) || tool::looking(now_us);
            self.tool_grip =
                works || self.tool_grip && self.hands.grip(1).is_some_and(|g| g > tool::GRIP_OPEN);
            let grips = [0, 1].map(|k| {
                holster_goals[k]
                    .and(self.hands.grip(k))
                    .filter(|_| k == 0 || !self.tool_grip)
                    .map(|g| if climbing { 0.0 } else { g })
            });
            // Food from the chest (food.rs): the left hand.
            let left = holster_goals[0]
                .zip(self.hands.grip(0))
                .filter(|_| food_free[0] && !climbing);
            food::observe(
                now_us,
                left.map(|(at, g)| {
                    let wrist = at - body_eyes;
                    (
                        wrist,
                        wrist + turns[0].map_or(Vec3::new(0.0, 0.05, 0.05), |t| t.0 * 0.09),
                        g,
                    )
                }),
            );
            if t.on_foot {
                // (0.9.247) How far the head is turned from the body, and whether the hands are empty.
                let turned = self.view_yaw.map_or(0.0, |v| {
                    // SAFETY: `t.ped` is the live local player ped (`set_target`).
                    wrap_angle(v - unsafe { viper_rt::engine::heading(t.ped) })
                });
                holster::observe(
                    now_us,
                    holster_goals,
                    body_eyes,
                    grips,
                    holster::Reach {
                        turned,
                        down: -self.lean_ped.z,
                        empty: !t.armed && !grab::holds(1) && !tool::out(now_us),
                    },
                );
            } else {
                holster::in_car(now_us, self.car_hand(now_us, t, hands));
            }
        }
        // (0.9.160) In a vehicle the game holds the gun in the left hand (the window's): only that
        // arm follows its controller; the right hand stays at the wheel.
        // (0.9.223) Or, with `car_hands`, where carhands.rs has them.
        if !t.on_foot && !self.config.arms_in_vehicle {
            for k in 0..2 {
                let keeps = own[k] != carhands::Whose::Game || (k == 0 && t.armed);
                if !keeps {
                    (goals[k], turns[k]) = (None, None);
                } else if let (Some(at), true) = (goals[k], eased[k] > 0.0) {
                    let Some(rim) = carhands::on_rim(k, at) else {
                        // How the wheel is held is not known: the game's hand, as before.
                        if own[k] == carhands::Whose::Wheel {
                            (goals[k], turns[k]) = (None, None);
                        }
                        continue;
                    };
                    let (along, thumb) = turns[k].unwrap_or((rim.along, rim.thumb));
                    let hold =
                        carhands::between(carhands::Hold { at, along, thumb }, rim, eased[k]);
                    (goals[k], turns[k]) = (Some(hold.at), Some((hold.along, hold.thumb)));
                }
            }
        }
        pose::set_gun_hand(usize::from(t.on_foot));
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
        // In a vehicle too (car.rs): a fixed seat eye point. Getting in or out, the picture
        // follows the head bone on the viewport while the eye point holds.
        let lead_on = cfg.camera_lead && (t.on_foot || cfg.veh_cockpit);
        let following = lead_on && cfg.veh_follow && self.car.following(now_us);
        let done = self.car_following && !following;
        if done {
            // Done: the eye point is taken anew where the head is, and the camera put there now.
            self.eye.forget();
            self.seat_hold.forget();
            self.applied_off = None;
        }
        self.car_following = following;
        self.car_follow_eye = None;
        self.ducking = false;
        // Back from the game's menu in the same seat: the eye point it had.
        if let Some((veh, eye)) = self.seat_eye.take() {
            if lead_on
                && !t.on_foot
                && !following
                && veh == self.ride_veh
                && self.eye.anchor.is_none()
            {
                self.eye = eye;
            }
        }
        let lead_goal = if lead_on {
            let edt = if self.follow_us == 0 {
                0.0
            } else {
                (now_us.saturating_sub(self.follow_us) as f32 / 1_000_000.0).min(MAX_DT)
            };
            let before = self.eye.relevels;
            // The eye point from the game's own head, not the one body.rs moved.
            let head = head.map(|h| body::game_head(now_us).unwrap_or(h));
            // The camera on the eyes (eyes.rs) follows this head bone, on foot.
            self.eye_head = head.filter(|h| t.on_foot && h.is_finite());
            if following {
                if let Some(h) = head {
                    let s = self.car.follow_head(h, edt);
                    self.car_follow_eye = Some(lead::eye_point(s, eye_forward, eye_up));
                }
            }
            let stances = body::stance_changes();
            if stances != self.stances {
                self.stances = stances;
                if t.on_foot && !following {
                    self.eye.chase(now_us);
                }
            }
            // Ducking in the seat: the eye point waits and the picture goes with the head. (On a
            // motorbike the eye point goes after the head as it is, below.)
            let ducks = !t.on_foot && !following && cfg.veh_follow && self.ride != ride::Ride::Bike;
            self.ducking = false;
            if let Some(a) = self.eye.anchor.filter(|_| ducks) {
                let own = lead::eye_point(a, eye_forward, eye_up);
                let rest = a + self
                    .applied_off
                    .map_or(Vec3::new(0.0, 0.0, 0.0), |o| o - own);
                if let Some(p) = self.duck.step(head, a, rest, edt, now_us) {
                    self.car_follow_eye = Some(lead::eye_point(p, eye_forward, eye_up));
                    self.ducking = true;
                }
            } else {
                self.duck.forget();
            }
            let anchor = if following && self.eye.anchor.is_some() {
                self.eye.anchor
            } else {
                // (escala2) Not from a body this mod bends or lowers: the head bone follows the
                // player's own lean then, which the camera already gets (it took it twice).
                // (0.9.174) The kept stance's head does not: a crouch of the game's is followed
                // also with the headset a little low.
                let told = !body::posed_away() || body::head_kept(now_us);
                let head = head.filter(|_| told);
                if t.on_foot {
                    self.eye.follow(head, edt, now_us)
                } else if ducks
                    && (self.seat_hold.holds(self.eye.anchor, head, now_us) || self.duck.holds())
                {
                    self.eye.anchor
                } else {
                    self.eye.step(head, edt, now_us)
                }
            };
            // (0.9.177) Hanging from the parachute too: the body swings well away from where
            // it stands, and the view was left outside it.
            // On a bicycle or a motorbike as well: standing on the pedals, a hop or a wheelie
            // took the body into the view.
            let riding = !t.on_foot && self.ride == ride::Ride::Bike;
            let loose = t.on_foot && (pedask::SWIMMING.yes(now_us) || ride::chute(now_us));
            let anchor = if !following && (loose || riding) {
                self.eye.swim(head, edt);
                self.eye.anchor
            } else {
                anchor
            };
            let crouched =
                t.on_foot && !following && anchor.is_some_and(|a| a.z < pose::CROUCHED_HEAD_M);
            pose::set_crouched(crouched);
            ride::set_ducked(crouched && !pedask::SWIMMING.yes(now_us), now_us);
            if self.eye.relevels != before {
                self.lead_note = Some(alloc::format!(
                    "vr lead: the stance changed: the eye point goes to the head bone's new height {:.2} (change {})",
                    anchor.map_or(0.0, |a| a.z),
                    self.eye.relevels
                ));
            }
            if done && !t.on_foot {
                let v = |p: Option<Vec3>| {
                    p.map_or(String::from("-"), |p| {
                        alloc::format!("({:.3}, {:.3}, {:.3})", p.x, p.y, p.z)
                    })
                };
                let line = alloc::format!(
                    "seated: the eye point is taken from the head at {} (the head now {})",
                    v(anchor),
                    v(head)
                );
                self.car_say(line);
            }
            Some(anchor.map_or(t.base, |a| lead::eye_point(a, eye_forward, eye_up)))
        } else {
            self.eye.forget();
            self.duck.forget();
            self.eye_head = None;
            None
        };
        let goal = match head {
            _ if lead_goal.is_some() => lead_goal.unwrap_or(t.base),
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
            // Attached (not placed): a bit further ahead while running, where the head leans (also with
            // camera_lead: the running head leans past the fixed eye point). Not with the camera on
            // the eyes: the head bone it follows already goes ahead.
            // Nor while the game walks for the player's own steps in the room (follow.rs): the view is
            // the headset's then, and this push went on after they had stopped.
            let ahead = !place
                && speed > MOVING_SPEED
                && !(lead_on && cfg.eye_follow)
                && !self.follow_room.walking(now_us);
            // (alc1) Not while body.rs holds the head at the kept head (the body follows the
            // headset): the head does not lean past the eye point then, and the push only took
            // the camera, and the hands with it, away from the shoulders. By degrees.
            let want = if ahead && !body::holds_head(now_us) {
                cfg.run_forward
            } else {
                0.0
            };
            let push = run_push(want, frame);
            pose::reach_bucket(push > 0.02);
            off.y += push;
            if !pedask::SWIMMING.yes(now_us) && !ride::chute(now_us) {
                off = lead::above_ground(off, Vec3::new(r.z, f.z, u.z));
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

    /// The player's body for this session: measured with the key, or from the settings.
    fn body(&self) -> Option<lead::Calib> {
        self.calib.or_else(|| {
            let c = self.config;
            (c.player_height > 1.0 && c.arm_length > 0.3).then(|| lead::Calib {
                height: c.player_height,
                eyes: c.player_height * 0.936,
                arm: c.arm_length,
                stand: self.stand_ref.unwrap_or([0.0; 3]),
            })
        })
    }

    /// How the player's movements are scaled to the character's body: (head, arms).
    fn scales(&self) -> (f32, f32) {
        let eyes_z = self.applied_off.map_or(0.0, |o| o.z);
        let (c_eyes, c_arm) = lead::character(eyes_z);
        lead::scales(self.body().as_ref(), c_eyes, c_arm)
    }

    /// A line for the log about the vehicle, after any not yet written.
    fn car_say(&mut self, line: String) {
        self.car_note = Some(match self.car_note.take() {
            Some(before) => alloc::format!("{before} || {line}"),
            None => line,
        });
    }

    /// One hook call: in a vehicle or not (getting in and out, car.rs), and the view's frame if
    /// the player sits in one (`veh_cockpit`).
    fn cockpit_frame(&mut self, now_us: u64) -> Option<[Vec3; 3]> {
        let t = self.target?;
        if viper_rt::engine::local_ped() != t.ped {
            return None;
        }
        // SAFETY: inside the hook; `t.ped` is the live local player ped (checked above).
        let (veh, pending) = unsafe {
            (
                viper_rt::engine::ped_vehicle(t.ped),
                car::pending_seat(t.ped),
            )
        };
        // Read once per vehicle.
        if veh.unwrap_or(0) != self.ride_veh {
            self.ride_veh = veh.unwrap_or(0);
            pose::forget_own_hands();
            carhands::forget();
            self.ride = ride::of(self.ride_veh);
            let line = alloc::format!("rides {:?}", self.ride);
            self.car_say(line);
        }
        ride::set_flying(self.ride == ride::Ride::Flying, now_us);
        if let Some(line) = self.car.step(veh.is_some(), pending, now_us) {
            self.car_say(line);
        }
        if !self.config.veh_cockpit {
            return None;
        }
        // SAFETY: a live vehicle the game just gave as the player's.
        let b = unsafe { viper_rt::engine::basis(veh?) };
        car::cockpit(b, self.config.veh_tilt, self.ride == ride::Ride::Flying)
    }

    /// The frame the picture is drawn from in a vehicle: `veh_frame`, turned to what is behind
    /// while the player looks back.
    fn seen_frame(&self) -> Option<[Vec3; 3]> {
        self.veh_frame.map(|b| {
            if self.back {
                car::turn_in_frame(b, core::f32::consts::PI)
            } else {
                b
            }
        })
    }

    /// Whether a pull of the right stick is a look back now: with the headset, and nothing else
    /// that the stick is for.
    fn may_look_back(&self, now_us: u64, headset: bool, seated: bool) -> bool {
        let Some(t) = self.target else {
            return false;
        };
        lookback::on()
            && headset
            && (self.door_us == 0 || now_us.saturating_sub(self.door_us) >= lookback::DOOR_US)
            && !self.car.seat_pending()
            && !self.config.larpvr_view
            && self.wheel == wheel::Phase::Off
            // (The host's word comes before the wheel is seen to open; the markers' too.)
            && !self.hands.wheel()
            && !self.hands.map()
            && !vrmenu::is_open()
            && !phone::out(now_us)
            && !tool::fishing(now_us)
            && !minigame::has_stick(now_us)
            // The left grip closing may be the weapon wheel's, whose stick this is; in a vehicle, with
            // it closed on the gun, the right stick drives (host, padmap.rs).
            // (On foot, closed on a long gun, it is neither.)
            && (self.hands.grip(0).is_none_or(|g| g < lookback::LEFT_OPEN)
                || t.on_foot && twohand::holding(now_us) > 0.0)
            && if seated {
                !t.on_foot
            } else {
                t.on_foot
                    && self.chute_heading.is_none()
                    && self.scope_view.is_none()
                    && !pedask::ROAMING.no(now_us)
                    && !pedask::LADDER.yes(now_us)
            }
    }

    /// Ducking in the seat: how far that has the picture from where the camera is attached (the
    /// ped's axes, m).
    fn duck_off(&self) -> Vec3 {
        match (self.car_follow_eye, self.applied_off) {
            (Some(e), Some(a)) if self.ducking && self.config.head_position && self.verify.ok() => {
                e - a
            }
            _ => Vec3::new(0.0, 0.0, 0.0),
        }
    }

    /// Getting in or out: from where the camera is attached to the eye point that follows the
    /// head bone (world axes; nothing when not following).
    fn follow_world(&self, t: Target) -> Vec3 {
        let zero = Vec3::new(0.0, 0.0, 0.0);
        let (Some(e), Some(a)) = (self.car_follow_eye, self.applied_off) else {
            return zero;
        };
        // SAFETY: `t.ped` is the live local player ped (checked by the callers).
        let w = car::in_frame(unsafe { viper_rt::engine::basis(t.ped) }, e - a);
        if w.is_finite() && w.length() < 3.0 {
            w
        } else {
            zero
        }
    }

    /// Seated: the headset's place in the cabin, and the head followed getting in or out, on
    /// the picture (car.rs).
    fn car_tick(&mut self, now_us: u64, placed: Option<Pose>, t: Target) {
        let cfg = self.config;
        let mut world = self.follow_world(t);
        if !self.car.settled(now_us) {
            self.seat_ref = None;
        } else if self.seat_ref.is_none() {
            self.seat_ref = placed.map(|p| p.pos);
        }
        self.car_lean = Vec3::new(0.0, 0.0, 0.0);
        if let (true, Some(p), Some(r0), Some(b)) =
            (cfg.veh_lean, placed, self.seat_ref, self.veh_frame)
        {
            // Seated, one to one: the character's eye height says nothing about a seat.
            let raw = [p.pos[0] - r0[0], p.pos[1] - r0[1], p.pos[2] - r0[2]];
            let cab = car::clamp_cabin(turn(-self.center_yaw, xr_to_game(raw)));
            self.car_lean = cab;
            // Looking back, the picture moves as the headset does there.
            world = world + car::in_frame(self.seen_frame().unwrap_or(b), cab);
            // 0.9.177: on a motorbike or a bicycle the body's lean is the stick's ahead and back.
            if self.ride == ride::Ride::Bike && ride::lean_on() && !vrmenu::is_open() {
                let push = ride::lean_push(cab.y);
                self.game.step = (push != 0.0).then(|| roomstep::to_xinput([0.0, push]));
            }
        }
        if let Some(b) = self.veh_frame.filter(|_| self.back) {
            let veh = self.ride_veh;
            if viper_rt::engine::plausible(veh) {
                // SAFETY: the vehicle the game gave as the player's on this call (`cockpit_frame`).
                let from =
                    unsafe { viper_rt::engine::position(t.ped) - viper_rt::engine::position(veh) };
                let flies = self.ride == ride::Ride::Flying;
                world = world + car::in_frame(b, lookback::place(from.dot(b[0]), t.cabin, flies));
            }
        }
        // (Not with the weapon wheel open: the game's camera is not ours then.)
        if cfg.head_position && self.wheel == wheel::Phase::Off {
            // SAFETY: GET_FINAL_RENDERED_CAM_COORD takes no arguments and returns a Vec3.
            let drawn =
                unsafe { raw::call(&cmd::GET_FINAL_RENDERED_CAM_COORD, &Args::new(), 2) }.vec3();
            self.verify
                .sample(viewport::seen().0, drawn, viewport::offset_now());
            let following = self.car_following;
            self.car.note_eye(eye_on_ped(t.ped, drawn), following);
        }
        if cfg.head_position && self.verify.ok() && world.length() > 0.0005 {
            viewport::set_offset(Some([world.x, world.y, world.z]));
        } else {
            viewport::set_offset(None);
        }
    }

    /// For the report: the vehicle.
    fn car_line(&mut self) -> String {
        let l = self.car_lean;
        alloc::format!(
            "{}; ducked {} times; cockpit {}; view kept {:.1} deg{}; headset in the cabin ({:.2}, {:.2}, {:.2}){}",
            self.car.describe(),
            self.duck.times,
            if self.veh_frame.is_some() {
                "on"
            } else {
                "off"
            },
            self.car_off.to_degrees(),
            if self.aligning_since != 0 {
                " (turning the game's camera)"
            } else {
                ""
            },
            l.x,
            l.y,
            l.z,
            if self.seat_ref.is_some() {
                ""
            } else {
                " (no seat zero yet)"
            }
        )
    }

    /// The camera no longer leads: nothing on the viewport, the head back to the game.
    fn lead_off(&mut self) {
        viewport::set_offset(None);
        self.room.cut(viper_rt::sys::now_us());
        self.follow_room.cut();
        self.follow_ped = None;
        self.game.step = None;
        lead::set_head(None, false, 0);
        self.lean = Vec3::new(0.0, 0.0, 0.0);
        self.lean_ped = Vec3::new(0.0, 0.0, 0.0);
        self.eye_follow.forget();
        self.eye_follow_us = 0;
        self.eye_shift = Vec3::new(0.0, 0.0, 0.0);
    }

    /// One hook call with the camera turned to `rot`: the calibration under way, the headset's
    /// movement on the picture, and the head turned with the view (lead.rs).
    fn lead_tick(
        &mut self,
        now_us: u64,
        body_yaw: f32,
        body_pitch: f32,
        pose: Option<Pose>,
        rot: Option<Rotation>,
    ) {
        let cfg = self.config;
        let placed = pose.filter(|p| p.flags & FLAG_POSITION != 0);
        // The calibration: wait, then average the headset and both grips for a moment.
        if self.calib_at != 0 {
            let since = now_us.saturating_sub(self.calib_at);
            if since >= lead::CALIB_WAIT_US {
                let hands = self.hands.read(now_us / 1000);
                if let (Some(p), Some([Some(l), Some(r)])) = (placed, hands.map(|h| h.pos)) {
                    for (sum, v) in self.calib_sum.iter_mut().zip([p.pos, l, r]) {
                        for k in 0..3 {
                            sum[k] += v[k];
                        }
                    }
                    self.calib_n += 1;
                }
                if since >= lead::CALIB_WAIT_US + lead::CALIB_MEASURE_US {
                    self.calib_at = 0;
                    let n = self.calib_n.max(1) as f32;
                    let [h, l, r] = self.calib_sum.map(|v| v.map(|x| x / n));
                    let got = if self.calib_n < 5 {
                        Err(alloc::format!(
                            "only {} readings with the headset and both controllers",
                            self.calib_n
                        ))
                    } else {
                        lead::calibrate(h, l, r)
                    };
                    match got {
                        Ok(c) => {
                            self.calib = Some(c);
                            // Where the neck was, at the height measured (standing straight).
                            let y = c.stand[1] - NECK_TO_EYES[1];
                            self.stand_ref =
                                Some(placed.map_or([c.stand[0], y, c.stand[2]], |p| {
                                    let n = neck_of(&p);
                                    [n[0], y, n[2]]
                                }));
                            self.lead_note = Some(alloc::format!(
                                "vr lead: calibrated: height {:.2} m, eyes {:.2} m, arm {:.2} m (put player_height = {:.2} and arm_length = {:.2} in vivr.toml to keep it)",
                                c.height, c.eyes, c.arm, c.height, c.arm
                            ));
                            self.calib_msg = Some(if spanish::on() {
                                alloc::format!(
                                    "VR: calibrado. Altura {:.2} m, brazo {:.2} m",
                                    c.height,
                                    c.arm
                                )
                            } else {
                                alloc::format!(
                                    "VR: calibrated. Height {:.2} m, arm {:.2} m",
                                    c.height,
                                    c.arm
                                )
                            });
                        }
                        Err(e) => {
                            self.lead_note =
                                Some(alloc::format!("vr lead: calibration failed: {e}"));
                            self.calib_msg = Some(String::from(spanish::t(
                                "VR: calibration failed. Stand straight, arms out to the sides, and try again",
                            )));
                        }
                    }
                }
            }
        }
        self.wall_ped = Vec3::new(0.0, 0.0, 0.0);
        let Some(t) = self
            .target
            .filter(|t| cfg.camera_lead && viper_rt::engine::local_ped() == t.ped)
        else {
            pose::set_stoop(0.0);
            self.lead_off();
            return;
        };
        if !t.on_foot {
            pose::set_stoop(0.0);
            self.room.cut(now_us);
            self.follow_room.cut();
            self.follow_ped = None;
            self.game.step = None;
            // In a vehicle the camera stays at its seat eye point, but the head still turns
            // with the view and stays hidden: braking and speeding up throw it into the view.
            self.lean = Vec3::new(0.0, 0.0, 0.0);
            self.lean_ped = Vec3::new(0.0, 0.0, 0.0);
            // The camera on the eyes is for on foot: taken anew (at once) when out again.
            self.eye_follow.forget();
            self.eye_follow_us = 0;
            self.eye_shift = Vec3::new(0.0, 0.0, 0.0);
            match rot {
                Some(r) => {
                    let (rel, pitch) = match self.seen_frame() {
                        Some(b) => {
                            let (y, p) = car::turn_in(b, r);
                            (wrap_angle(y + self.car_off), p)
                        }
                        None => {
                            // SAFETY: `t.ped` is the live local player ped (checked above).
                            let heading = unsafe { viper_rt::engine::heading(t.ped) };
                            (wrap_angle(r.yaw - heading), r.pitch)
                        }
                    };
                    lead::set_head(Some(lead::view_turn(rel, pitch)), cfg.head_hide, now_us);
                }
                None => lead::set_head(None, false, 0),
            }
            if cfg.veh_cockpit {
                self.car_tick(now_us, placed, t);
            } else {
                viewport::set_offset(None);
            }
            return;
        }
        // SAFETY: `t.ped` is the live local player ped (checked above).
        let heading = unsafe { viper_rt::engine::heading(t.ped) };
        // The head turned with the view, and hidden.
        let view = match rot {
            Some(r) => {
                let rel = wrap_angle(r.yaw - heading);
                let q = lead::view_turn(rel, r.pitch);
                lead::set_head(Some(q), cfg.head_hide, now_us);
                Some(q)
            }
            None => {
                lead::set_head(None, false, 0);
                None
            }
        };
        // The camera on the eyes (eyes.rs): from the eye point the camera is attached at to the
        // eyes of the head bone, turned to the view (world axes; nothing when off).
        let shift = self.eye_step(now_us, heading, view);
        // The headset's movement from where it stood, scaled to the character, on the picture
        // once the viewport's frame is known to be the camera's.
        // Measured at the neck: looking down is not crouching. The headset taken off (no place
        // for a while): where the player stands is taken again sideways when it gives one (the
        // height kept).
        match placed {
            None => {
                if self.pos_lost_us == 0 {
                    self.pos_lost_us = now_us.max(1);
                }
            }
            Some(p) => {
                if self.pos_lost_us != 0
                    && now_us.saturating_sub(self.pos_lost_us) >= POSITION_LOST_US
                {
                    if let Some(r0) = self.stand_ref {
                        let n = neck_of(&p);
                        // 0.9.168: its height too, unless calibrated: it was off the head.
                        let y = lead::stand_height(self.calib.map(|_| r0[1]), n[1], lead::seated());
                        self.stand_ref = Some([n[0], y, n[2]]);
                        self.lead_note = Some(alloc::format!(
                            "vr lead: the headset gives its place again: where you stand is taken again (height moved {:.2} m)",
                            y - r0[1]
                        ));
                    }
                }
                self.pos_lost_us = 0;
            }
        }
        if self.stand_ref.is_none() {
            self.stand_ref = placed.map(|p| neck_of(&p));
        }
        // (0.9.174) Sat down to play, or up again (`seated`): the height now is the one that counts.
        if let (Some(p), true) = (placed, lead::seated() != self.was_seated) {
            self.was_seated = lead::seated();
            if let Some(r) = self.stand_ref.as_mut() {
                let (was, now) = (r[1], neck_of(&p)[1]);
                r[1] = now;
                self.rise_since = 0;
                self.settle.reset();
                self.lead_note = Some(alloc::format!(
                    "vr lead: play seated {}: your height now is standing straight (moved {:.2} m)",
                    if self.was_seated { "on" } else { "off" },
                    now - was
                ));
            }
        }
        // Standing straight is the highest the headset stays: one that stays above the reference
        // raises it (lead.rs). On foot only (the vehicle branch returned above); not with the
        // simulated head.
        if let (Some(p), Some(r0), true) = (placed, self.stand_ref, self.head_kind == 2) {
            let up = neck_of(&p)[1] - r0[1];
            if let Some(rise) =
                lead::stand_rise(&mut self.rise_since, &mut self.rise_least, up, now_us)
            {
                self.stand_ref = Some([r0[0], r0[1] + rise, r0[2]]);
                self.stand_rises += 1;
                self.lead_note = Some(alloc::format!(
                    "vr lead: the headset stays {:.2} m above where you stood straight: that height is now standing straight (rise {})",
                    rise, self.stand_rises
                ));
            }
            if self.calib.is_none() || lead::seated() {
                if let Some(r) = self.stand_ref.as_mut() {
                    let was = self.settle.going();
                    let d = self.settle.step(neck_of(&p)[1], r[1], now_us);
                    r[1] -= d;
                    if d > 0.0 && !was {
                        self.lead_note = Some(alloc::format!(
                            "vr lead: the headset rests {:.2} m below where you stood straight: that height comes down to it",
                            r[1] + d - neck_of(&p)[1]
                        ));
                    }
                }
            }
        } else {
            self.rise_since = 0;
            self.settle.reset();
        }
        // Real steps in the room (roomstep.rs): what the character walked for the room comes off
        // the headset's offset every call, so the camera stays and the body comes in under it.
        if !cfg.room_follow {
            // SAFETY: `t.ped` is the live local player ped (checked above).
            let at = unsafe { viper_rt::engine::position(t.ped) };
            let d = self.room.follow([at.x, at.y, at.z]);
            if let (true, Some(r0)) = (d[0] != 0.0 || d[1] != 0.0, self.stand_ref) {
                let back = world_to_headset(
                    Vec3::new(d[0], d[1], 0.0),
                    body_yaw,
                    body_pitch,
                    self.center_yaw,
                );
                let k = 1.0 / self.scales().0.max(0.05);
                self.stand_ref = Some([r0[0] + back[0] * k, r0[1], r0[2] + back[2] * k]);
            }
        }
        let (Some(p), Some(r0)) = (placed, self.stand_ref) else {
            self.room.cut(now_us);
            self.follow_room.cut();
            self.follow_ped = None;
            self.game.step = None;
            self.lean = Vec3::new(0.0, 0.0, 0.0);
            self.lean_ped = Vec3::new(0.0, 0.0, 0.0);
            // No place from the headset: the camera still goes on the eyes.
            if cfg.head_position && self.verify.ok() {
                let out = shift + self.wall_step(now_us, t, shift);
                viewport::set_offset((out.length() > 0.0005).then_some([out.x, out.y, out.z]));
            } else {
                viewport::set_offset(None);
                self.eye_shift = Vec3::new(0.0, 0.0, 0.0);
            }
            return;
        };
        let n = neck_of(&p);
        let raw = [n[0] - r0[0], n[1] - r0[1], n[2] - r0[2]];
        let scale = self.scales().0;
        let world = headset_to_world(raw, body_yaw, body_pitch, self.center_yaw) * scale;
        let world = if cfg.room_follow {
            self.follow_tick(now_us, t, world, (body_yaw, body_pitch), scale)
        } else {
            world
        };
        self.lean = lead::clamp_lean(world);
        // The headset farther than the body can lean: the character walks there (roomstep.rs).
        if !cfg.room_follow {
            // SAFETY: `t.ped` is the live local player ped (checked above).
            let speed = unsafe { viper_rt::engine::velocity(t.ped) }
                .map_or(0.0, |v| libm::sqrtf(v.x * v.x + v.y * v.y));
            let (lr, ud) = stick_now();
            let seen = roomstep::Seen {
                head: [world.x, world.y, world.z],
                speed,
                cam_yaw: gameplay_rotation().yaw,
                stick: [lr, -ud],
                allowed: cfg.room_step
                    && cfg.head_position
                    && self.verify.ok()
                    && !vrmenu::is_open()
                    && !ride::chute(now_us)
                    && !pedask::LADDER.yes(now_us),
            };
            let tune = roomstep::Tune {
                start: cfg.room_step_start,
                ..roomstep::Tune::default()
            };
            self.game.step = self
                .room
                .decide(seen, &tune, now_us)
                .map(roomstep::to_xinput);
            // Small gaps (and what a walk left) are slid exactly (roomstep.rs, 0.9.114).
            if let Some(d) = self.room.slide {
                // SAFETY: `t.ped` is the live local player ped (checked above).
                unsafe {
                    let at = viper_rt::engine::position(t.ped);
                    viper_rt::engine::set_ped_position(
                        t.ped,
                        Vec3::new(at.x + d[0], at.y + d[1], at.z),
                        false,
                    );
                }
            }
            if let Some(n) = self.room.take_note() {
                let line = alloc::format!("vr room step: {} | {}", n, self.room.line());
                self.lead_note = Some(match self.lead_note.take() {
                    Some(b) => alloc::format!("{b} || {line}"),
                    None => line,
                });
            }
        }
        // The eyes on the picture: the neck's movement and the eyes round it. With the camera
        // on the eyes the head bone, turned to the view, already swings them round the neck.
        let eyes = if cfg.eye_follow {
            self.lean + shift
        } else {
            let swing =
                headset_to_world(eyes_from_level(&p), body_yaw, body_pitch, self.center_yaw)
                    * scale;
            self.lean + swing
        };
        // (Not with the weapon wheel open: the game's camera is not ours then.)
        if cfg.head_position && self.wheel == wheel::Phase::Off {
            // SAFETY: GET_FINAL_RENDERED_CAM_COORD takes no arguments and returns a Vec3.
            let drawn =
                unsafe { raw::call(&cmd::GET_FINAL_RENDERED_CAM_COORD, &Args::new(), 2) }.vec3();
            // The frame's place as the game made it (before this mod's offset) against where the
            // game says its camera is: the same, if the frame is the camera's.
            self.verify
                .sample(viewport::seen().0, drawn, viewport::offset_now());
            let following = self.car_following;
            self.car.note_eye(eye_on_ped(t.ped, drawn), following);
        }
        if cfg.head_position && self.verify.ok() {
            let fol = self.follow_world(t);
            let out = eyes + fol;
            let out = out + self.wall_step(now_us, t, out);
            viewport::set_offset(Some([out.x, out.y, out.z]));
            let [r, f, u] = basis(heading);
            let w = self.wall.now();
            self.wall_ped = Vec3::new(w.dot(r), w.dot(f), w.dot(u));
            self.lean_ped = Vec3::new(self.lean.dot(r), self.lean.dot(f), self.lean.dot(u));
            pose::set_stoop(-self.lean_ped.z);
        } else {
            viewport::set_offset(None);
            self.lean_ped = Vec3::new(0.0, 0.0, 0.0);
            self.eye_shift = Vec3::new(0.0, 0.0, 0.0);
        }
    }

    /// The eyes `off` (world axes, m) from where the camera is attached: how far a wall moves them
    /// (wall.rs), and where they are for the script's next look.
    fn wall_step(&mut self, now_us: u64, t: Target, off: Vec3) -> Vec3 {
        let dt = now_us.saturating_sub(core::mem::replace(&mut self.wall_us, now_us));
        let eye = self
            .applied_off
            .filter(|_| {
                wall::on()
                    && !self.car_following
                    && !ride::chute(now_us)
                    && !pedask::LADDER.yes(now_us)
            })
            .map(|a| {
                // SAFETY: `t.ped` is the live local player ped (checked by the caller).
                let (at, b) = unsafe {
                    (
                        viper_rt::engine::position(t.ped),
                        viper_rt::engine::basis(t.ped),
                    )
                };
                at + car::in_frame(b, a) + off
            });
        wall::set_eye(eye, now_us);
        if dt > 500_000 {
            // A long pause (a menu): nothing to ease from.
            self.wall.forget();
        }
        let goal = eye.map_or(Vec3::new(0.0, 0.0, 0.0), |e| {
            wall::push(&wall::walls(now_us), e)
        });
        self.wall.step(goal, (dt as f32 / 1e6).min(0.1))
    }

    /// The camera on the eyes (eyes.rs), on foot: the shift from where the camera is attached
    /// (the eye point) to the eyes of the game's head bone turned by `view` (lead.rs
    /// `view_turn`), followed slowly up and to the sides and fast ahead; kept in the ped's axes
    /// for the hands, returned in world axes for the picture. Nothing when off or not known.
    fn eye_step(&mut self, now_us: u64, heading: f32, view: Option<[f32; 4]>) -> Vec3 {
        let zero = Vec3::new(0.0, 0.0, 0.0);
        let cfg = self.config;
        let goal = match (cfg.eye_follow, self.eye_head, self.applied_off, view) {
            (true, Some(h), Some(a), Some(q)) if a.is_finite() => {
                let (forward, up) = cfg.eye_offset_for(true);
                let e = eyes::turned_eye([h.x, h.y, h.z], q, forward, up);
                Some([e[0] - a.x, e[1] - a.y, e[2] - a.z])
            }
            _ => None,
        };
        let Some(goal) = goal else {
            self.eye_follow.forget();
            self.eye_follow_us = 0;
            self.eye_shift = zero;
            return zero;
        };
        let dt = if self.eye_follow_us == 0 {
            0.0
        } else {
            now_us.saturating_sub(self.eye_follow_us) as f32 / 1_000_000.0
        };
        self.eye_follow_us = now_us;
        // A new stance: the eye point jumped with it, the shift is taken anew at once.
        let snap = self.eye.relevels != self.eye_relevels;
        self.eye_relevels = self.eye.relevels;
        let s = self.eye_follow.step(
            goal,
            dt,
            [cfg.eye_follow_side, cfg.eye_follow_fwd, cfg.eye_follow_up],
            snap,
        );
        let s = Vec3::new(s[0], s[1], s[2]);
        if !s.is_finite() {
            self.eye_follow.forget();
            self.eye_shift = zero;
            return zero;
        }
        self.eye_shift = s;
        let [r, f, u] = basis(heading);
        r * s.x + f * s.y + u * s.z
    }

    /// The character under the headset (follow.rs): `world` is the headset from over the body;
    /// what the character is moved now is taken off it, and off where the player stands, at once.
    /// Returns what is left.
    fn follow_tick(
        &mut self,
        now_us: u64,
        t: Target,
        world: Vec3,
        (yaw, pitch): (f32, f32),
        scale: f32,
    ) -> Vec3 {
        let cfg = self.config;
        // SAFETY: `t.ped` is the live local player ped (checked by the caller).
        let at = unsafe { viper_rt::engine::position(t.ped) };
        // What the game's own walk moved while it played for the room.
        let walked = match self.follow_ped {
            Some(l) if self.follow_room.walking(now_us) => {
                let d = [at.x - l[0], at.y - l[1]];
                if libm::hypotf(d[0], d[1]) < 1.0 {
                    d
                } else {
                    [0.0; 2]
                }
            }
            _ => [0.0; 2],
        };
        let world = world - Vec3::new(walked[0], walked[1], 0.0);
        let (lr, ud) = stick_now();
        let (d, push) = self.follow_room.step(
            follow::Seen {
                head: [world.x, world.y, world.z],
                walked,
                ped: [at.x, at.y],
                cam_yaw: gameplay_rotation().yaw,
                stick: [lr, -ud],
                allowed: cfg.room_step
                    && cfg.head_position
                    && self.verify.ok()
                    && !vrmenu::is_open()
                    && !ride::chute(now_us)
                    && !pedask::LADDER.yes(now_us),
            },
            &follow::around(),
            now_us,
        );
        self.game.step = push.map(roomstep::to_xinput);
        roomstep::set_walking(self.follow_room.walking(now_us));
        if d != [0.0; 2] {
            // SAFETY: as above.
            unsafe {
                viper_rt::engine::set_ped_position(
                    t.ped,
                    Vec3::new(at.x + d[0], at.y + d[1], at.z),
                    false,
                );
            }
        }
        self.follow_ped = Some([at.x + d[0], at.y + d[1]]);
        let off = Vec3::new(walked[0] + d[0], walked[1] + d[1], 0.0);
        if let (true, Some(r0)) = (off.length() > 0.0, self.stand_ref) {
            let back = world_to_headset(off, yaw, pitch, self.center_yaw);
            let k = 1.0 / scale.max(0.05);
            self.stand_ref = Some([r0[0] + back[0] * k, r0[1], r0[2] + back[2] * k]);
        }
        // The game's walk goes on by about as much before this picture is drawn, and the camera hangs
        // on the character: taken off beforehand (it is counted for real on the next call).
        world - Vec3::new(d[0] + walked[0], d[1] + walked[1], 0.0)
    }

    /// Standing still, the body turns to where the player looks once that is far to a side
    /// (`turn_body`): a little every frame, and round the eyes, so the picture does not move.
    /// (The script alone did it before 0.9.158, about six times per second: steps of up to 20
    /// degrees, each moving the camera, which hangs on the body, some 5 cm at once.)
    fn turn_body_tick(&mut self, now_us: u64) {
        let cfg = self.config;
        let ok = TURN_OK_US.load(Ordering::Acquire);
        let may = cfg.turn_body
            && cfg.turn_smooth
            && ok != 0
            && now_us.saturating_sub(ok) < TURN_OK_FOR_US
            && !roomstep::walking_now();
        let target = self
            .target
            .filter(|t| may && t.on_foot && viper_rt::engine::local_ped() == t.ped);
        let (Some(t), Some(view)) = (target, self.view_yaw) else {
            self.turning = false;
            self.turn_us = 0;
            return;
        };
        let dt = if self.turn_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.turn_us) as f32 / 1_000_000.0).min(0.1)
        };
        self.turn_us = now_us;
        if let Some(o) = self.applied_off {
            TURN_EYE[0].store(o.x.to_bits(), Ordering::Relaxed);
            TURN_EYE[1].store(o.y.to_bits(), Ordering::Relaxed);
        }
        // SAFETY: `t.ped` is the live local player ped (checked above).
        let (heading, vel) = unsafe {
            (
                viper_rt::engine::heading(t.ped),
                viper_rt::engine::velocity(t.ped),
            )
        };
        let speed = vel.map_or(f32::INFINITY, |v| v.length());
        let (turning, step) = body_turn(
            self.turning,
            view - heading,
            speed,
            dt,
            cfg.turn_angle.to_radians(),
            // Behind a view turned round the body comes at once, or the arms would reach back.
            if self.round_us != 0 && now_us.saturating_sub(self.round_us) < lookback::BODY_US {
                lookback::body_rate(wrap_angle(view - heading), cfg.turn_speed.to_radians())
            } else {
                cfg.turn_speed.to_radians()
            },
        );
        self.turning = turning;
        // (Walking, `step` is none: the game's own walk turns the body.)
        let since = now_us.saturating_sub(self.round_us);
        let step = step.map(|s| {
            if self.round_us == 0 || since >= lookback::BODY_US {
                return s;
            }
            lookback::round_step(&mut self.round_told, since, wrap_angle(view - heading))
                .unwrap_or(s)
        });
        let Some(step) = step.filter(|s| s.is_finite() && *s != 0.0) else {
            return;
        };
        // SAFETY: as above.
        if !unsafe { viper_rt::engine::set_entity_heading(t.ped, wrap_angle(heading + step)) } {
            return;
        }
        let Some(off) = self
            .applied_off
            .filter(|_| TURN_ROOM.load(Ordering::Relaxed))
        else {
            return;
        };
        let d = turn_round(off, heading, step);
        if d[0].is_finite() && d[1].is_finite() && libm::hypotf(d[0], d[1]) < 0.3 {
            // SAFETY: as above.
            unsafe {
                let at = viper_rt::engine::position(t.ped);
                viper_rt::engine::set_ped_position(
                    t.ped,
                    Vec3::new(at.x + d[0], at.y + d[1], at.z),
                    false,
                );
            }
        }
    }

    /// For the report: the camera leading.
    fn lead_line(&self) -> String {
        if !self.config.camera_lead {
            return String::from("lead off");
        }
        let (sh, sa) = self.scales();
        let (c_eyes, c_arm) = lead::character(self.applied_off.map_or(0.0, |o| o.z));
        alloc::format!(
            "lead: eye point {} (stance changes {}); body {}; character eyes {:.2} arm {:.2}; scales head {:.2} arms {:.2}; headset moved ({:.2}, {:.2}, {:.2}); viewport check {} good {} bad; {}; lens: {}; {}; frames stamped for the host {}; {} | eyes: follow {}, shift ({:.2}, {:.2}, {:.2}), snaps {} | screen kept {} | {} | {}",
            self.eye.anchor.map_or(String::from("-"), |a| alloc::format!("({:.2}, {:.2}, {:.2})", a.x, a.y, a.z)),
            self.eye.relevels,
            self.body().map_or(String::from("not measured"), |c| alloc::format!("{:.2} m, arm {:.2}", c.height, c.arm)),
            c_eyes,
            c_arm,
            sh,
            sa,
            self.lean.x,
            self.lean.y,
            self.lean.z,
            self.verify.good,
            self.verify.bad,
            viewport::offset_note(),
            lens::note(),
            lead::head_note(),
            viewport::stamps(),
            body::note(),
            if self.config.eye_follow { "on" } else { "off" },
            self.eye_shift.x,
            self.eye_shift.y,
            self.eye_shift.z,
            self.eye_follow.snaps,
            screen::kept(),
            self.follow_room.line(),
            self.wall.line()
        )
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
        // The game's recoil on its camera, at every call (agarre7; the timer alone saw 2 looks a shot).
        recoil::tick(now_us, gp.yaw, gp.pitch, pose::shots_mine());
        // giro1: the body's turn on a shot.
        {
            let ped = viper_rt::engine::local_ped();
            if viper_rt::engine::plausible(ped) {
                // SAFETY: `ped` is the local player's ped right now.
                let h = unsafe { viper_rt::engine::heading(ped) };
                recoil::body_tick(
                    now_us,
                    pose::shots_mine(),
                    h,
                    self.view_yaw,
                    gp.yaw,
                    HOLD.load(Ordering::Acquire),
                );
            }
        }
        if diag {
            // One more command per call, only for the report: calls in the same game frame.
            let game_ms = game_timer();
            let d = &mut self.diag;
            match d.last_game_ms {
                Some(prev) if prev == game_ms => d.same_frame += 1,
                Some(prev) => {
                    d.new_frames += 1;
                    postfx::FRAMES.fetch_add(1, Ordering::Relaxed);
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
        let car_line = self.car_line();
        let d = &self.diag;
        let ms_per_frame = if d.new_frames > 0 {
            d.game_ms as f32 / d.new_frames as f32
        } else {
            0.0
        };
        let cost_avg = d.cost_sum_us.checked_div(u64::from(d.calls.n)).unwrap_or(0);
        let head = match self.head_kind {
            2 => "headset",
            1 if self.sim_move_from_us != 0 => "simulated+moving",
            1 => "simulated",
            _ => "none",
        };
        let line = alloc::format!(
            "vr diag {secs:.1}s{} rotation_by={} | calls {} threads={} on_home={} skipped={} same_frame={} game_ms/frame={ms_per_frame:.1} cost_us avg/max={cost_avg}/{} gone={} | timer {} timer_writes={} | head={head} | follow {}/{} read well, {}; camera offset {} times, x/y/z {} | {} | last {} | {}",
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
            alloc::format!("{} | {} | {}", self.lead_line(), self.room.line(), car_line),
        );
        // The reach measure (pose.rs; its counts go back to 0 here, once a diag).
        let line = if self.config.arms {
            alloc::format!("{line} | {}{}", pose::reach_note(), pose::slide_note())
        } else {
            line
        };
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
/// Whether the player holds the aim now (home thread).
fn aims_now() -> bool {
    control_now(viper::controls::AIM) >= AIM_HELD
}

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
/// The host draws the dot (guide.rs): none in the interface.
static DOT_IN_SPACE: AtomicBool = AtomicBool::new(false);
/// Where the host's dot is from the head (degrees to the right and up) and the place its way
/// starts at (world): for the log.
static DOT_CHECK: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
/// How far to the right and up something is (degrees), by how far it is to the right, up and ahead.
fn dot_angles(right: f32, up: f32, ahead: f32) -> [f32; 2] {
    [
        libm::atan2f(right, ahead).to_degrees(),
        libm::atan2f(up, libm::hypotf(right, ahead)).to_degrees(),
    ]
}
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
        let name = alloc::format!("vivr_dot{which}_{:x}", game_timer());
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
/// vertical one, degrees; the picture is 16:9: the host asks for a narrower view, viewport.rs, only
/// with the interface out of the picture). `None` behind the eyes or outside the picture.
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
    g.notify(spanish::t(if on {
        "VR: aim dot ON"
    } else {
        "VR: aim dot OFF"
    }))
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
    g.notify(&alloc::format!("VR: aim dot: size {:.0}", dot_side()))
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
        "dot: {}{}, side {:.0}, {} runs with a gun line, {} lines met something, {} runs with the dot on screen, last {:.2} m ahead, dot {}, muzzle mark {}",
        if DOT_ON.load(Ordering::Relaxed) { "on" } else { "off" },
        if DOT_IN_SPACE.load(Ordering::Relaxed) { " (drawn by the host)" } else { "" },
        dot_side(),
        DOT_RUNS.load(Ordering::Relaxed),
        DOT_HITS.load(Ordering::Relaxed),
        DOT_DRAWN.load(Ordering::Relaxed),
        f32::from_bits(DOT_LAST_M.load(Ordering::Relaxed)),
        at(DOT_SHOWN[0].load(Ordering::Relaxed)),
        at(DOT_SHOWN[1].load(Ordering::Relaxed))
    )
}

/// How far each side of the character is free (follow.rs), from `at` (its middle).
fn look_around(g: &Game<'_>, at: Vec3, now_us: u64) -> Option<follow::Around> {
    let from = at - Vec3::new(0.0, 0.0, TURN_LOOK_DOWN_M);
    if !from.is_finite() {
        return None;
    }
    let me = g.player().ok().map(|p| p.entity());
    let hits = viper::query::Hits::MAP
        | viper::query::Hits::VEHICLES
        | viper::query::Hits::PEDS
        | viper::query::Hits::OBJECTS;
    let free = core::array::from_fn(|k| {
        let n = follow::side(k);
        let to = from + Vec3::new(n[0], n[1], 0.0) * follow::LOOK_M;
        match g.raycast(from, to, hits, me.as_ref()) {
            Ok(None) => follow::LOOK_M,
            Ok(Some(h)) => (h.position - from).length().min(follow::LOOK_M - 0.01),
            Err(_) => 0.0,
        }
    });
    Some(follow::Around {
        from: [at.x, at.y],
        free,
        at_us: now_us.max(1),
    })
}

/// The walls between the character (its middle at `at`) and its eyes (wall.rs): what stands still,
/// and doors, moving or not (`eye_doors`). Not people, who walk about, nor loose things, as the gun
/// in the hands may be one; and a vehicle that moves (a boat with the player on board) is somewhere
/// else by the next frame.
fn look_ahead(g: &Game<'_>, at: Vec3, eye: Vec3) -> [Option<wall::Wall>; 2] {
    const STILL_MPS: f32 = 0.3;
    let me = g.player().ok().map(|p| p.entity());
    let hits = viper::query::Hits::MAP | viper::query::Hits::VEHICLES;
    let still = |a: Vec3, b: Vec3| {
        let hit = g.raycast(a, b, hits, me.as_ref()).ok().flatten()?;
        let speed = hit.entity.as_ref().and_then(|e| e.speed().ok());
        speed
            .is_none_or(|v| v < STILL_MPS)
            .then_some((hit.position, hit.normal))
    };
    // A ray of their own: the gun in the hands would hide the wall behind it from the other.
    let door = |a: Vec3, b: Vec3| {
        wall::past_loose(a, b, |a, b| {
            let hit = g
                .raycast(a, b, viper::query::Hits::OBJECTS, me.as_ref())
                .ok()
                .flatten()?;
            let size = hit.entity.as_ref().and_then(grab::standing_box);
            let counts = size.is_some_and(|(lo, hi)| wall::like_a_door(lo, hi));
            if let (true, Some((lo, hi))) = (counts, size) {
                let n = wall::met_door();
                if n < 6 {
                    let d = hi - lo;
                    viper::log!(
                        "vr eyes: a door before them, {:.2} x {:.2} x {:.2} m, {:.2} m from the body",
                        d.x, d.y, d.z, (hit.position - a).length()
                    );
                }
            }
            Some((hit.position, hit.normal, counts))
        })
    };
    let doors = wall::doors();
    wall::look(at, eye, |a, b| {
        wall::first(a, still(a, b), if doors { door(a, b) } else { None })
    })
}

/// Whether the body can go round the eyes from `at` (its middle) facing `heading`: nothing solid
/// within its reach on any of eight sides of the eye point.
fn room_to_turn(g: &Game<'_>, at: Vec3, heading: f32) -> bool {
    let [x, y] = [0, 1].map(|k| f32::from_bits(TURN_EYE[k].load(Ordering::Relaxed)));
    let eye = at + turn(heading, Vec3::new(x, y, -TURN_LOOK_DOWN_M));
    let far = libm::hypotf(x, y) + TURN_BODY_M;
    if !eye.is_finite() || !(far < 1.5) {
        return false;
    }
    let me = g.player().ok().map(|p| p.entity());
    let hits = viper::query::Hits::MAP
        | viper::query::Hits::VEHICLES
        | viper::query::Hits::PEDS
        | viper::query::Hits::OBJECTS;
    (0..8).all(|k| {
        let to = eye
            + turn(
                k as f32 * core::f32::consts::FRAC_PI_4,
                Vec3::new(0.0, far, 0.0),
            );
        matches!(g.raycast(eye, to, hits, me.as_ref()), Ok(None))
    })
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
            within((hit.position - l.start).length(), 0.3, far)
        }
        _ => far,
    };
    DOT_LAST_M.store(ahead.to_bits(), Ordering::Relaxed);
    let view = g.rendered_camera();
    let side = dot_side();
    let [dot, mark] = pictures;
    let at = dot_screen(&view, l.start + l.dir * ahead);
    let test = pose::mode() == pose::SIM;
    let in_space = DOT_IN_SPACE.load(Ordering::Relaxed) && !test;
    dot_put(g, dot, 0, at.filter(|_| !in_space), side);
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
        // The two ways to the same place must agree: by the headset, as the host draws it, and by the
        // camera the game drew with.
        let c: [f32; 5] =
            core::array::from_fn(|i| f32::from_bits(DOT_CHECK[i].load(Ordering::Relaxed)));
        let [right, fwd, up] = dot_axes(view.rotation);
        let d = l.start + l.dir * ahead - view.position;
        let [side, high] = dot_angles(d.dot(right), d.dot(up), d.dot(fwd));
        let off = Vec3::new(c[2], c[3], c[4]) - view.position;
        viper::log!(
            "vr dot: from the head {:.2} deg right {:.2} up, in the game's picture {side:.2} right {high:.2} up; the eyes used are [{:.3}, {:.3}, {:.3}] m (right, ahead, up) from its camera",
            c[0], c[1], off.dot(right), off.dot(fwd), off.dot(up)
        );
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
    let _ = g.notify(spanish::t("VR: busy, press again"));
    Error::Refused("the VR camera was busy; nothing changed")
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
    // The settings menu's input (vrmenu.rs).
    vrmenu::on_hook_call(now_us);
    // The game's own arm solver: a block bit left set is cleared once the arms stop.
    // SAFETY: inside the hook; the local player's ped right now (checked there).
    unsafe { pose::block_tick(viper_rt::engine::local_ped(), now_us) };
    // The game's idle gestures are blocked for the player while the arms are posed here.
    // SAFETY: inside the hook; the local player's ped right now (checked there).
    unsafe { pose::idle_tick(viper_rt::engine::local_ped(), now_us) };
    // The timer of the weapon in the hand (cadence.rs).
    cadence::tick();
    memok::report(now_us);
    probe::tick(now_us);
    // The game's own first-person view, held while switched on (camfind.rs).
    camfind::hold();
    for line in force::tick(now_us, force_sample) {
        viper::log!("{line}");
    }
    for line in sidestep::tick(now_us, sidestep_sample) {
        viper::log!("{line}");
    }
    if let Some(line) = pose::shot_line() {
        viper::log!("{line}");
    }
    // The search for the game's other copy of the arm (0.9.23): its report, once done.
    if let Some(report) = scan::take_report() {
        for line in report.lines() {
            viper::log!("{line}");
        }
    }
    // The search for the game's first-person camera (0.9.56): its report, once done.
    if let Some(report) = camfind::take_report() {
        for line in report.lines() {
            viper::log!("{line}");
        }
    }
    // The frame the main viewport is made from (0.9.57): the copy asked for, once taken.
    if let Some(report) = viewport::take_dump() {
        for line in report.lines() {
            viper::log!("{line}");
        }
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
    let in_scene = scene::live();
    if !in_scene && !LIVE.load(Ordering::Acquire) {
        return;
    }
    let thread = viper_rt::sys::thread_id();
    gate::wait(game_timer);
    let now_us = viper_rt::sys::now_us();
    match FRAME.try_with(thread, |f| {
        if in_scene {
            f.on_scene(now_us)
        } else {
            f.on_call(now_us, thread)
        }
    }) {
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
        .description("VR: first-person camera that follows your head (Numpad0)");
    let config = Config::from_mod(m);
    viewport::set_global_cam(config.global_cam);
    synced::set_wanted(config.synced_eyes && !config.larpvr_view);
    viewport::set_alternate(config.alternate_eyes && !config.larpvr_view);
    viewport::set_external(config.larpvr_view);
    if config.larpvr_view {
        viper::log!("vr: larpvr_view = true: larp-vr turns the view by the head and moves it (6DoF, eyes); this camera keeps the body's heading");
    }
    viper::log!(
        "vr: settings global_cam={} synced_eyes={} alternate_eyes={}",
        config.global_cam,
        config.synced_eyes,
        config.alternate_eyes
    );
    holster::configure(
        bool_setting(m, "holster", true),
        bool_setting(m, "holster_instant", true),
        f32_setting(m, "holster_size", 1.0, 0.5, 2.0),
    );
    holster::configure_all(bool_setting(m, "instant_draw", false));
    holster::configure_car(
        bool_setting(m, "veh_draw", true),
        bool_setting(m, "veh_gun_stays", true),
    );
    viper::log!("vr: settings {}", holster::settings_line());
    // The settings in effect (viper.toml's `[mod]` wins over viper_vr.toml; a value that doesn't
    // read is the default), so a test log says what was tested.
    viper::log!(
        "vr: settings fov={} fov_from_headset={} mouse_pitch={} invert_roll={} foot={}/{} veh={}/{} near_clip={} veh_near_clip={} every_call={} diag={} hide_body={} hide_on_fall={} follow_head={} eye={}/{} veh_eye={}/{} head_smooth={} turn_body={} turn={}/{} head_move={} run_forward={} lead_frames={} auto_lead={} head_root={} arms={} arms_in_vehicle={} arms_on_fall={} strafe={} sidestep={} sidestep_armed={} hand_turn={} hand={}/{} hand_tune={}/{}/{} shoulder_follow={} clothes_follow={} arm_frame={} body_follow={} twin_follow={} arm_follow={} arm_model={} hand_aim={} hand_move={} aim_record={} aim_dot={} dot={}/{} arm_gap={} arm_early={} arm_early_layers={} arm_hinge={} arm_game_solver={} arm_game_idles={} snap_turn={} sharp={} postfx={} rt_ab={}x{} camera_lead={} head_position={} head_hide={} body_lean={} body_test_s={} body_layers={} eye_follow={} player_height={} arm_length={}",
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
        config.arm_gap,
        config.arm_early,
        config.arm_early_layers,
        config.arm_hinge,
        config.arm_game_solver,
        config.arm_game_idles,
        config.snap_turn,
        config.sharp,
        config.postfx,
        config.rt_ab,
        config.rt_ab_rounds,
        config.camera_lead,
        config.head_position,
        config.head_hide,
        config.body_lean,
        config.body_test_s,
        config.body_layers,
        config.eye_follow,
        config.player_height,
        config.arm_length
    );
    viper::log!(
        "vr eyes: eye_follow={} (camera on the eyes of the head bone, turned to the view; on foot, with camera_lead={}), followed up {:.2} s, side {:.2} s, ahead {:.2} s, taken at once past {:.1} m; run_forward {} while on",
        config.eye_follow,
        config.camera_lead,
        config.eye_follow_up,
        config.eye_follow_side,
        config.eye_follow_fwd,
        eyes::SNAP_M,
        if config.eye_follow && config.camera_lead { "not used" } else { "used" }
    );
    viper::log!(
        "vr car: settings veh_cockpit={} veh_tilt={} veh_lean={} veh_follow={} veh_fade={} veh_keep_view={} veh_turn_gain={} veh_sit_turn={}",
        config.veh_cockpit,
        config.veh_tilt,
        config.veh_lean,
        config.veh_follow,
        config.veh_fade,
        config.veh_keep_view,
        config.veh_turn_gain,
        config.veh_sit_turn
    );
    viper::log!("vr aim hold: aim_hold={}", config.aim_hold);
    viper::log!(
        "vr: steady_view={} (on foot the view turns only with the head and the right stick)",
        config.steady_view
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
    pose::set_early_wanted(config.arm_early, config.arm_early_layers);
    pose::set_hinge(config.arm_hinge);
    fingers::set_on(config.fingers);
    fingers::set_flip(config.finger_flip);
    viper::log!(
        "vr: fists={} (empty hands on foot: the triggers make fists, a fast swing punches; host 0.5.23 or puente.3)",
        config.fists
    );
    pose::set_game_solver(config.arm_game_solver);
    pose::set_game_idles(config.arm_game_idles);
    pose::set_model_mode(
        config.arm_model.unwrap_or(pose::MODEL_LEAVE),
        config.arm_model.is_some(),
    );
    pose::set_hand_aim(config.hand_aim);
    // Two-handed weapons (twohand.rs): on unless `two_hand = false`.
    twohand::set_palm(config.hand_back, config.hand_depth);
    reload::set_on(bool_setting(m, "reload_hand", true));
    // Shots kick the gun in the hands (kick.rs), the magazine in the left hand (magazine.rs) and
    // its fingers on each gun (arsenal.rs), from larp-vr 0.9.34.
    kick::set(f32_setting(m, "gun_kick", 1.0, 0.0, 2.0));
    kick::set_rumble(bool_setting(m, "gun_rumble", true));
    magazine::set_show(bool_setting(m, "mag_show", true));
    magazine::set_sounds(bool_setting(m, "reload_sounds", true));
    magazine::set_only_hand(bool_setting(m, "reload_only_hand", true));
    action::set_slide(bool_setting(m, "rack_slide", true));
    action::set_pump(bool_setting(m, "pump_shots", true));
    action::set_loose(bool_setting(m, "loose_rounds", true));
    blade::set_on(bool_setting(m, "blade_swing", true));
    barrels::set_on(bool_setting(m, "break_open", true));
    action::set_bolt(bool_setting(m, "pull_bolt", true));
    magazine::set_drops(bool_setting(m, "mag_drops", true));
    offhand::set_on(bool_setting(m, "gun_on_back", true));
    handback::set_steal(f32_setting(m, "fingers_back_test", 0.0, 0.0, 1.0));
    handback::set(
        bool_setting(m, "fingers_back", true),
        f32_setting(m, "fingers_back_after", 0.0, 0.0, 600.0),
    );
    climb::set_on(bool_setting(m, "climb_hands", true));
    swim::set_on(bool_setting(m, "swim_arms", false));
    horn::set_on(bool_setting(m, "wheel_horn", false));
    gate::set_on(bool_setting(m, "early_wait", true));
    grab::set_on(bool_setting(m, "hand_grab", true));
    grab::set_goods(bool_setting(m, "shelf_goods", false));
    strike::set_on(bool_setting(m, "real_punches", false));
    limp::set_on(bool_setting(m, "hand_people", false));
    bump::set_on(bool_setting(m, "people_stagger", false));
    door::set_on(bool_setting(m, "hand_doors", true));
    guide::set_on(bool_setting(m, "guides", true));
    tool::set_on(bool_setting(m, "hand_tools", true));
    minigame::set_on(bool_setting(m, "minigame_trigger", true));
    scope::set_on(bool_setting(m, "scope", true));
    scope::set_zoom(f32_setting(
        m,
        "scope_zoom",
        4.0,
        scope::ZOOM_MIN,
        scope::ZOOM_MAX,
    ));
    // The timers once a frame, whatever thread the game gives us (0.9.180; before, on the one frame
    // in four or five that came on the same thread: doors and things in the hands went in jerks).
    viper::set_home_stale_ms(if bool_setting(m, "every_frame", true) {
        8
    } else {
        500
    });
    food::set_on(bool_setting(m, "body_food", true));
    ride::set_lean(bool_setting(m, "bike_lean", true));
    ride::set_chute_turns(bool_setting(m, "chute_turns", true));
    throw::set_on(bool_setting(m, "hand_throw", true));
    lead::set_seated(bool_setting(m, "seated", false));
    fingers::set_gun_poses(bool_setting(m, "gun_fingers", true));
    wheel::set_on(bool_setting(m, "wheel_3d", true));
    scene::set_on(bool_setting(m, "scenes_3d", true));
    scene::set_shots(bool_setting(m, "shots_3d", true));
    carhands::set_on(bool_setting(m, "car_hands", true));
    scene::set_tilt(bool_setting(m, "scenes_tilt", false));
    lamps::set_on(bool_setting(m, "steady_lamps", false));
    bodysize::set_on(bool_setting(m, "drawn_size", false));
    scene::set_trace(bool_setting(m, "scene_trace", false));
    lookback::set_on(bool_setting(m, "look_back", true));
    wall::set_on(bool_setting(m, "eye_walls", true));
    wall::set_doors(bool_setting(m, "eye_doors", true));
    stock::set_level(f32_setting(
        m,
        "virtual_stock",
        stock::DEFAULT as f32,
        0.0,
        3.0,
    ));
    pose::set_grip_game(bool_setting(m, "grip_game", true));
    recoil::set_on(bool_setting(m, "recoil_off", true));
    recoil::set_early(bool_setting(m, "shake_early", true));
    spread::set_mode(f32_setting(m, "no_spread", spread::NONE as f32, 0.0, 2.0) as u32);
    airfire::set_on(bool_setting(m, "air_fire", true));
    airfire::set_parts(f32_setting(m, "air_fire_parts", airfire::ALL as f32, 0.0, 511.0) as u32);
    airfire::set_trace(bool_setting(m, "air_fire_trace", false));
    airfire::set_ab(f32_setting(m, "air_fire_ab", 0.0, 0.0, 4.0) as u32);
    // Weapons as fast as they should at every frame rate (cadence.rs, from Fire Rate Fix by lagman).
    let fire_rate = bool_setting(m, "fire_rate", true);
    cadence::set_on(fire_rate);
    memok::configure(
        bool_setting(m, "fast_checks", true),
        bool_setting(m, "checks_ab", false),
    );
    viper::log!("vr: fire_rate={fire_rate}");
    twohand::set_mode(if bool_setting(m, "two_hand", true) {
        twohand::ON
    } else {
        twohand::OFF
    });
    pose::set_hand_move(config.hand_move);
    pose::set_record_mode(config.aim_record.unwrap_or(0));
    if let Some(raw) = m.setting("sidestep") {
        let word = raw.trim().trim_matches('"').to_ascii_lowercase();
        if config.sidestep.is_none() && !matches!(word.as_str(), "" | "off" | "no" | "false" | "0")
        {
            viper::log!("vr: sidestep = '{word}' not understood (words joined by +, as in property+body): off");
        }
    }
    body::set_layers(config.body_layers);
    body::set_reach(config.reach_help);
    body::set_follow(config.body_lean);
    body::set_test(config.body_test_s);
    let _ = FRAME.with(|f| f.config = config);
    let shared: Shared = Rc::new(RefCell::new(State {
        config,
        enabled: false,
        paused_for_cutscene: false,
        other_view: OtherView::default(),
        other_from: None,
        shot: Shot::No,
        cam: None,
        tick: None,
        attached: None,
        hidden: None,
        seen_on_screen: false,
        ever_seen: false,
        rendered_at: 0,
        refused_at: None,
        pending_off: false,
        wheel: false,
        wheel_since: 0,
        turning: false,
        turn_us: 0,
        turns: 0,
    }));

    // The settings menu (vrmenu.rs): Ctrl+Alt+M or both thumbsticks held in.
    vrmenu::register(m, shared.clone());

    let s = shared.clone();
    m.action("toggle", Key::Numpad0, move |g| toggle(g, &s));
    m.action("recenter", Key::Numpad5, |g| {
        FRAME
            .with(|f| f.want_recenter = true)
            .ok_or_else(|| busy(g))?;
        scene::restart();
        g.notify(spanish::t("VR: recentered"))
    });
    m.action("simulate", Chord::new(Key::Numpad5).ctrl(), |g| {
        let (on, was_moving) = FRAME
            .with(|f| {
                f.simulate = !f.simulate;
                f.sim = [0.0; 3];
                f.want_recenter = true;
                scene::restart();
                // The simulated headset movement goes with the simulated head.
                let was_moving = f.sim_move_from_us != 0;
                f.sim_move_from_us = 0;
                (f.simulate, was_moving)
            })
            .ok_or_else(|| busy(g))?;
        viper::log!("vr: simulated head {}", if on { "on" } else { "off" });
        if was_moving {
            viper::log!("vr: simulated headset movement off");
        }
        g.notify(if on {
            "VR: simulated head ON (Num 4/6 turn, 8/2 up/down, 7/9 tilt)"
        } else {
            "VR: simulated head OFF"
        })
    });
    // With the simulated head on: a scripted headset movement (8 s rounds: down 0.45 m, forward
    // 0.25 m, right 0.20 m) fed in where a real headset's place comes in.
    m.action("simulate_move", Chord::new(Key::N).alt().ctrl(), |g| {
        let now = viper_rt::sys::now_us();
        let on = FRAME
            .with(|f| {
                f.sim_walk = false;
                f.sim_move_toggle(now)
            })
            .ok_or_else(|| busy(g))?;
        match on {
            Some(on) => {
                viper::log!(
                    "vr: simulated headset movement {}",
                    if on { "on" } else { "off" }
                );
                g.notify(if on {
                    "VR: simulated headset movement ON (crouch, forward, right; 8 s)"
                } else {
                    "VR: simulated headset movement OFF"
                })
            }
            None => {
                viper::log!(
                    "vr: simulated headset movement: the simulated head is off (Ctrl+Num5 first)"
                );
                g.notify("VR: turn on the simulated head first (Ctrl+Num5)")
            }
        }
    });

    // With the simulated head on: the simulated room walk (roomstep.rs `sim_walk`: a square of
    // 1.0 m ahead, 0.8 m right, back and left, 20 s a round), for the real steps in the room.
    m.action("simulate_walk", Chord::new(Key::L).alt().ctrl(), |g| {
        let now = viper_rt::sys::now_us();
        let on = FRAME
            .with(|f| {
                if f.sim_move_from_us != 0 && !f.sim_walk {
                    f.sim_move_toggle(now);
                }
                f.sim_walk = true;
                let r = f.sim_move_toggle(now);
                if r != Some(true) {
                    f.sim_walk = false;
                }
                r
            })
            .ok_or_else(|| busy(g))?;
        match on {
            Some(on) => {
                viper::log!("vr: simulated room walk {}", if on { "on" } else { "off" });
                g.notify(if on {
                    "VR: simulated walk ON (1 m forward, right, back, left; 20 s)"
                } else {
                    "VR: simulated walk OFF"
                })
            }
            None => {
                viper::log!("vr: simulated room walk: the simulated head is off (Ctrl+Num5 first)");
                g.notify("VR: turn on the simulated head first (Ctrl+Num5)")
            }
        }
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
    // (alc1) The arms' test (Ctrl+Num* first) with the hands far ahead: Ctrl+Alt+Num-, each press the next step:
    // the right hand past the arm's reach, both hands, the right hand with the reach help off,
    // as it was. The log gets the reach measure of the step that ends.
    m.action(
        "arm_reach",
        Chord::new(Key::NumpadSubtract).ctrl().alt(),
        |g| {
            let step = (pose::sim_far() + 1) % 4;
            pose::set_sim_far(step);
            body::set_reach_test_off(step == 3);
            viper::log!(
                "vr reach: test step {step}; before it: {}",
                pose::reach_note()
            );
            g.notify(match step {
                1 => "VR: reach TEST 1: right hand far",
                2 => "VR: reach TEST 2: both hands far",
                3 => "VR: reach TEST 3: right hand far WITHOUT chest and shoulder help",
                _ => "VR: reach test OFF",
            })
        },
    );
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
            return g.notify("VR: arms test OFF");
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
                // SAFETY: on the home thread; patches the game's context set-up the first time.
                viper::log!("vr early: {}", unsafe { pose::start_early() });
                // SAFETY: on the home thread; patches the game's shot function the first time.
                viper::log!(
                    "vr aim: shot detour: {}; muzzle detour: {}",
                    unsafe { pose::start_vector() },
                    unsafe { pose::start_record() }
                );
                // SAFETY: on the home thread; patches the game's functions the first time.
                viper::log!("vr magazine: {}", unsafe { magazine::start() });
                viper::log!(
                    "vr bullets: spread detour: {}; camera shake detour: {}",
                    unsafe { spread::start() },
                    unsafe { recoil::start() }
                );
                // SAFETY: on the home thread; patches the game's functions the first time.
                viper::log!("vr air fire: {}", unsafe { airfire::start() });
                start_dot(g);
                g.notify("VR: arms test ON")
            }
            Err(e) => {
                viper::log!("vr arms: test not started: {e}");
                g.notify("VR: the arms test could not start (see the log)")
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
        let Some((stage, at)) = next else { return g.notify("VR: bone watch OFF") };
        // SAFETY: an experiment the player starts; see watch.rs.
        let r = unsafe { watch::set(Some(at)) };
        if r.is_ok() {
            STAGE.store(stage, Ordering::Release);
        }
        viper::log!("vr bone watch: {} on at {at:#x} ({:?} threads), game base {base:#x}, this mod's code near {:#x}", NAMES[stage as usize], r, pose::watch_places as *const () as usize);
        g.notify("VR: bone watch ON")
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
                return g.notify("VR: run the armed probe first (Ctrl+Num4)");
            }
        };
        let fields: alloc::vec::Vec<force::Field> = force::fields(&hits)
            .into_iter()
            .filter(|f| !f.pointer)
            .filter(|f| watch_list.is_empty() || watch_list.iter().any(|n| *n == f.name()))
            .collect();
        if fields.is_empty() {
            viper::log!("vr aim watch: no fields (list {:?}, {} probe bytes)", watch_list, hits.len());
            return g.notify("VR: no fields to watch");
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
        g.notify("VR: field watch ON")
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
            "VR: movement probe ON"
        } else {
            "VR: movement probe OFF"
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
            "VR: sidestep with the mouse ON"
        } else {
            "VR: sidestep with the mouse OFF"
        })
    });
    // Ctrl+Num4: what changes inside the player's ped while it aims (probe.rs). The list goes
    // to the log, a few lines at a time.
    m.action("aim_probe", Chord::new(Key::Numpad4).ctrl(), |g| {
        if force::active() || sidestep::active() {
            viper::log!("vr probe: not started: another test is on");
            return g.notify("VR: another test is running");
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
                g.notify("VR: aim probe running (10 s, don't touch anything)")
            }
            Err(e) => {
                viper::log!("vr probe: not started: {e}");
                g.notify("VR: the aim probe could not start (see the log)")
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
            return g.notify("VR: force test stopped");
        }
        if sidestep::active() || probe::active() {
            viper::log!("vr force: not started: another test is on");
            return g.notify("VR: another test is running");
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
                g.notify("VR: force test running (don't touch anything)")
            }
            Err(e) => {
                viper::log!("vr force: not started: {e}");
                g.notify("VR: the force test could not start (see the log)")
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
                pose::MODEL_FEED => "VR: clothing models: with the mod's arm",
                pose::MODEL_SKIP => "VR: clothing models: off",
                _ => "VR: clothing models: as the game",
            })
        },
    );
    // The player's shots from the gun in the hand, or from the camera as the game has them. The
    // counts so far go to the log first.
    // Two-handed weapons: on, on with the hands test holding the gun in both hands (Ctrl+Num*
    // runs the hands test), off. The counts so far go to the log first.
    m.action("two_hand", Chord::new(Key::D).alt().ctrl(), |g| {
        let next = match twohand::mode() {
            twohand::ON => twohand::TEST,
            twohand::TEST => twohand::OFF,
            _ => twohand::ON,
        };
        viper::log!(
            "vr two hands: {} from now | until now:{}",
            match next {
                twohand::TEST => "on, the hands test holds the gun in both hands",
                twohand::OFF => "off",
                _ => "on",
            },
            twohand::note() + &reload::note()
        );
        twohand::reset_counts();
        twohand::set_mode(next);
        // The test wants a long gun in the hands: one the player carries (dosmanos2: the game's
        // list has none of the rifle groups loaded, and the GTA V hashes are not weapons here).
        if next == twohand::TEST {
            let me = g.player()?;
            let all = g.weapons();
            viper::log!(
                "vr two hands: weapons the game lists (carried marked *): {}",
                all.iter()
                    .map(|m| alloc::format!(
                        "{}{} ({}, {:#010x})",
                        if me.has_weapon(m.weapon).unwrap_or(false) {
                            "*"
                        } else {
                            ""
                        },
                        m.label(),
                        m.group,
                        m.weapon.hash()
                    ))
                    .collect::<alloc::vec::Vec<_>>()
                    .join(", ")
            );
            // The game's list gives no groups (dosmanos3), so the long guns by their hashes:
            // the assault rifle, else the shotgun, given with 60 rounds and drawn.
            for w in [0xE33B_F980_u32, 0xA13B_CF8E].map(viper::Weapon::from_hash) {
                let r = me.give_weapon(w, 60);
                top_up_ammo(&me, w, "vr two hands");
                viper::log!("vr two hands: long gun {:#010x} given: {:?}", w.hash(), r);
                if r.is_ok() {
                    break;
                }
            }
        }
        g.notify(match next {
            twohand::TEST => "VR: two hands: test (Ctrl+Num* with a weapon in hand)",
            twohand::OFF => "VR: two hands: off",
            _ => "VR: two hands: on",
        })
    });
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
            "VR: shots come from the camera (game)"
        } else if fake {
            "VR: shots come from the gun in your hand"
        } else {
            "VR: shots come from the gun in your hand (only when it aims where the game does)"
        })
    });
    // The search for where else the game keeps the player's arm (0.9.23): needs the arms posed
    // here (the hands test or VR); the report goes to the log when the search is done.
    m.action("arm_scan", Chord::new(Key::Y).alt().ctrl(), |g| {
        let ped = viper_rt::engine::local_ped();
        if !viper_rt::engine::plausible(ped) {
            viper::log!("vr scan: no player ped");
            return Ok(());
        }
        // SAFETY: the local player's ped, live now.
        let (ped_at, ped_axes) = unsafe {
            (
                viper_rt::engine::position(ped),
                viper_rt::engine::basis(ped),
            )
        };
        let said = scan::start(scan::Frames {
            ped_at,
            ped_axes,
            camera_at: g.rendered_camera().position,
        });
        viper::log!("vr scan: {said}");
        g.notify("VR: arm search")
    });
    // The game's own first-person view on/off (0.9.56, camfind.rs).
    m.action("native_fp", Chord::new(Key::F).alt().ctrl(), |g| {
        let said = camfind::set_native(!camfind::native());
        viper::log!("vr camfind: {said}; {}", camfind::mode_note());
        g.notify(if camfind::native() {
            "VR: game's first person ON"
        } else {
            "VR: game's first person OFF"
        })
    });
    // The search for where the game keeps its drawn camera (0.9.56): VR off, the player still.
    m.action("camfind", Chord::new(Key::K).alt().ctrl(), |g| {
        if LIVE.load(Ordering::Acquire) {
            viper::log!("vr camfind: turn VR off first (the drawn camera must be the game's)");
            return g.notify("VR: turn VR off to search for the game's camera");
        }
        let view = g.rendered_camera();
        let fwd = viper_rt::math::look_direction(view.rotation);
        let said = camfind::start(camfind::Want {
            at: view.position,
            fwd,
            fov: view.fov,
        });
        viper::log!("vr camfind: {said}; {}", camfind::mode_note());
        g.notify("VR: searching for the game's camera")
    });
    // The frame the game makes its main viewport from (0.9.57, viewport.rs): the hook in (the
    // first time) and the next frame copied for the log, next to the camera the game reports.
    m.action("viewport_dump", Chord::new(Key::J).alt().ctrl(), |g| {
        let view = g.rendered_camera();
        let fwd = viper_rt::math::look_direction(view.rotation);
        let said = viewport::dump();
        viper::log!(
            "vr viewport: {said}; the game's camera now at [{:.3}, {:.3}, {:.3}] rot p/r/y [{:.2}, {:.2}, {:.2}] fwd [{:.4}, {:.4}, {:.4}] fov {:.2}; {}",
            view.position.x, view.position.y, view.position.z,
            view.rotation.pitch, view.rotation.roll, view.rotation.yaw,
            fwd.x, fwd.y, fwd.z,
            view.fov,
            camfind::mode_note()
        );
        g.notify("VR: camera framing copied")
    });
    // A test on that frame (0.9.57): turned 30 degrees, lifted half a metre, off.
    // Calibration (0.9.58, lead.rs): stand straight with both arms stretched out to the sides;
    // the mod measures after 4 s.
    // The body's crouch and lean (body.rs): follows the headset, test, off.
    m.action("body", Chord::new(Key::B).alt().ctrl(), |g| {
        let said = body::cycle(viper_rt::sys::now_us());
        viper::log!("vr body: {said}");
        // The body goes into the game's animation frame through the solvers' detour (0.9.80).
        viper::log!("vr early (body): {}", unsafe { pose::start_early() });
        g.notify(said)
    });
    // The game's solver of type 3 blocked while the arms are posed (0.9.86, pose.rs): on / off.
    m.action("arm_block3", Chord::new(Key::G).alt().ctrl(), |g| {
        let on = !pose::block3_on();
        pose::set_block3(on);
        viper::log!(
            "vr arms: game solver type 3 {}",
            if on { "blocked" } else { "allowed" }
        );
        g.notify(if on {
            "VR: game solver 3 blocked"
        } else {
            "VR: game solver 3 allowed"
        })
    });
    // The forearms' roll (0.9.84, pose.rs): on / off, to compare the sleeve behind the cuff.
    m.action("arm_roll", Chord::new(Key::R).alt().ctrl(), |g| {
        let on = !pose::roll_on();
        pose::set_roll(on);
        viper::log!("vr arms: forearm roll {}", if on { "on" } else { "off" });
        g.notify(if on {
            "VR: forearm twist on"
        } else {
            "VR: forearm twist off"
        })
    });
    m.action("calibrate", Chord::new(Key::C).alt().ctrl(), |g| {
        FRAME
            .with(|f| {
                f.calib_at = viper_rt::sys::now_us().max(1);
                f.calib_sum = [[0.0; 3]; 3];
                f.calib_n = 0;
            })
            .ok_or_else(|| busy(g))?;
        viper::log!("vr lead: calibration asked: measuring in 4 s");
        g.notify(spanish::t(
            "VR: calibrating. Stand straight with your arms out to the sides (4 s)",
        ))
    });
    m.action("viewport_test", Chord::new(Key::V).alt().ctrl(), |g| {
        let (t, said) = viewport::next_test();
        viper::log!("vr viewport: {said}");
        g.notify(match t {
            viewport::TEST_TURN => "VR: framing test turned 30",
            viewport::TEST_LIFT => "VR: framing test raised 0.5 m",
            viewport::TEST_SWING => "VR: alternate eyes test +-32 mm",
            _ => "VR: framing test OFF",
        })
    });
    // The early feed on/off (0.9.37; the key was the arm watch's, 0.9.25 to 0.9.36): the arm
    // posed here also goes into the animation's frame before the game's own pose solvers read
    // it, so that what the game works out from the arm before the pose function (the sleeve?)
    // gets this arm. Needs the arms posed here (the hands test or VR).
    m.action("arm_early", Chord::new(Key::U).alt().ctrl(), |g| {
        let next = pose::early_next(pose::early_kind());
        // SAFETY: on the home thread; patches the game's context set-up the first time.
        let said = unsafe { pose::set_early(next) };
        viper::log!("vr early: {said}");
        g.notify(match pose::early_kind() {
            pose::EARLY_ALL => "VR: arm in the animation ON (all layers)",
            pose::EARLY_MAIN => "VR: arm in the animation ON (main layer only)",
            _ => "VR: arm in the animation OFF",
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
                "VR: sleeve measure ON"
            } else {
                "VR: sleeve measure OFF"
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
                return g.notify("VR: sidestep test stopped");
            }
            if force::active() || probe::active() {
                viper::log!("vr sidestep: not started: another test is on");
                return g.notify("VR: another test is running");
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
                    g.notify("VR: sidestep test running (don't touch anything)")
                }
                Err(e) => {
                    viper::log!("vr sidestep: not started: {e}");
                    g.notify("VR: the sidestep test could not start (see the log)")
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
                "VR: weapon put away"
            } else {
                "VR: the weapon could not be put away"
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
                    "VR: weapon in hand"
                } else {
                    "VR: the weapon could not be drawn"
                })
            }
            None => {
                viper::log!("vr strafe: no gun to draw");
                g.notify("VR: you carry no firearm")
            }
        }
    });
    // Grip check (pose.rs): how the hands hold each weapon, measured only. Each press logs the
    // last weapon's report and draws the next (pistol, shotgun, assault rifle, knife) with both
    // hands in the test (two hands on its test); the press after the last ends it.
    m.action("grip_check", Chord::new(Key::NumpadDivide).ctrl().alt(), |g| {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        const LIST: [(u32, &str); 3] = [
            (0x362C_337E, "pistol"),
            (0xE33B_F980, "shotgun"),
            (0xA13B_CF8E, "assault rifle"),
        ];
        if let Some(line) = pose::grip_report() {
            viper::log!("vr grip: {line}");
        }
        let i = NEXT.fetch_add(1, Ordering::Relaxed) as usize;
        if i >= LIST.len() {
            NEXT.store(0, Ordering::Relaxed);
            pose::grip_start(None);
            twohand::set_mode(twohand::ON);
            viper::log!("vr grip: check over");
            return g.notify("VR: grip check finished");
        }
        let (hash, name) = LIST[i];
        let me = g.player()?;
        let w = viper::Weapon::from_hash(hash);
        let given = me.give_weapon(w, 60);
        top_up_ammo(&me, w, "vr grip");
        let drawn = me.select_weapon(w);
        twohand::set_mode(twohand::TEST);
        pose::grip_start(Some(name));
        viper::log!("vr grip: {name} ({hash:#010x}) given {given:?}, drawn {drawn:?}; two hands on its test");
        g.notify(&alloc::format!("VR: grip: {name}"))
    });
    // The weapon held as the game holds it, or as the rest pose has it (agarre3): to compare.
    m.action(
        "grip_game",
        Chord::new(Key::NumpadMultiply).ctrl().alt(),
        |g| {
            let on = pose::flip_grip_game();
            viper::log!(
                "vr grip: as the game holds it {}{}",
                if on { "ON" } else { "OFF (rest pose)" },
                pose::gh_note()
            );
            g.notify(if on {
                "VR: weapon as the game holds it"
            } else {
                "VR: weapon as at rest"
            })
        },
    );
    // What the player carries and what hangs near the hands (carry.rs, holsters thread).
    m.action("carry_probe", Chord::new(Key::O).ctrl().alt(), |g| {
        viper::log!("{}", carry::items_line(g));
        viper::log!(
            "vr carry: {}",
            pose::near_hands_note()
                .unwrap_or_else(|| alloc::string::String::from("no skeleton yet"))
        );
        g.notify("VR: inventory and bones near the hands (log)")
    });
    m.action("holster_test", Chord::new(Key::H).ctrl().alt(), |g| {
        holster::start(g);
        let place = holster::test_grab(viper_rt::sys::now_us());
        viper::log!("vr holster: test grab at the {}", place.name());
        g.notify(&alloc::format!("VR: holster test: {}", place.nombre()))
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
                if s.borrow().config.back_on_respawn {
                    back_after_death(g, &s);
                }
            }
        }
        Ok(())
    });

    // A copy of this mod stopped without its unload hooks (a hot reload that had to cut it off)
    // may have left the player invisible, and nothing else would ever show it again. (Right after
    // a clean reload the alpha may also still read 0 for a frame: the old copy's reset shows from
    // the next frame. Resetting again is harmless; the log line names no cause.)
    m.on_start(|g| {
        // Reload by hand and the game's reload control in the log (reload.rs).
        reload::start(g);
        holster::start(g);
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
        screen::unload();
        spread::unload();
        airfire::unload();
        recoil::unload();
        lamps::unload();
        menulaser::unload();
        probe::stop();
        // SAFETY: on the home thread; clears what a watch left on the threads.
        if let Some(note) = unsafe { watch::unload() } {
            viper::log!("vr: {note}");
        }
        dot_hide(g);
        viewport::unload();
        pose::unload();
        deactivate(g, &s, true);
        sharp::unload(g);
        postfx::unload();
        Ok(())
    });
}

/// The game's own settings back after VR (postfx.rs): again every 100 ms, for up to 10 s, until
/// done (VR on again meanwhile: the timer has them).
fn postfx_back(g: &Game<'_>) {
    if !postfx::keep(false, false, 0, 0, viper_rt::sys::now_us()) {
        POSTFX_TRIES.store(0, Ordering::Relaxed);
        postfx_retry(g);
    }
}

static POSTFX_TRIES: AtomicU32 = AtomicU32::new(0);

fn postfx_retry(g: &Game<'_>) {
    g.after(100, |g| {
        // VR on again: the timer has the settings.
        if LIVE.load(Ordering::Acquire) {
            return Ok(());
        }
        if postfx::keep(false, false, 0, 0, viper_rt::sys::now_us()) {
            return Ok(());
        }
        if POSTFX_TRIES.fetch_add(1, Ordering::Relaxed) < 100 {
            postfx_retry(g);
        } else {
            viper::log!("vr postfx: the game's settings manager stayed busy: its own values were not put back");
        }
        Ok(())
    });
}

/// 0.9.151 (`back_on_respawn`): VR went off because the player died. Once the player is alive again,
/// with no scene nor another script's camera on screen for two seconds, it goes on by itself: with
/// the headset on, nobody reaches for the keyboard. Gives up after two minutes, or if VR is on.
fn back_after_death(g: &Game<'_>, shared: &Shared) {
    const EVERY_MS: u64 = 250;
    let s = shared.clone();
    let (mut runs, mut good) = (0u32, 0u32);
    let _ = g.every(EVERY_MS, move |g| {
        runs += 1;
        if s.borrow().enabled || runs > 480 {
            return Ok(Flow::Stop);
        }
        let alive = g
            .player()
            .and_then(|p| p.death_state())
            .is_ok_and(|d| !d.is_dead());
        let free =
            alive && !g.cutscene_active() && !g.cameras_rendering() && !s.borrow().pending_off;
        good = if free { good + 1 } else { 0 };
        if good < 8 {
            return Ok(Flow::Continue);
        }
        good = 0;
        match toggle(g, &s) {
            Ok(()) => viper::log!("vr: back on after the respawn"),
            Err(e) => viper::log!("vr: not back on yet after the respawn: {e}"),
        }
        Ok(Flow::Continue)
    });
}

fn toggle(g: &Game<'_>, shared: &Shared) -> Result<()> {
    if shared.borrow().enabled {
        deactivate(g, shared, false);
        viper::log!("vr: off (Numpad0)");
        return g.notify(spanish::t("VR: OFF"));
    }
    // Refusals say why on screen too: VIper only logs a failed action.
    if shared.borrow().pending_off {
        let _ = g.notify(spanish::t("VR: turning off, press again in a moment"));
        return Err(Error::Refused("VR is still turning off"));
    }
    if g.cutscene_active() {
        let _ = g.notify(spanish::t("VR: not possible during a cutscene"));
        return Err(Error::Refused("not possible during a cutscene"));
    }
    if g.player()?.death_state().is_ok_and(|d| d.is_dead()) {
        let _ = g.notify(spanish::t("VR: wait until you respawn"));
        return Err(Error::Refused("the player is dead"));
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
            let _ = g.notify(spanish::t("VR: another camera is active (scene or shop). If there is none, press Numpad0 again to force VR on"));
            return Err(Error::Refused("another script camera is active"));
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
                // SAFETY: on the home thread; patches the game's context set-up the first time.
                viper::log!("vr early: {}", unsafe { pose::start_early() });
                // SAFETY: on the home thread; patches the game's shot function the first time.
                viper::log!(
                    "vr aim: shot detour: {}; muzzle detour: {}",
                    unsafe { pose::start_vector() },
                    unsafe { pose::start_record() }
                );
                // SAFETY: on the home thread; patches the game's functions the first time.
                viper::log!("vr magazine: {}", unsafe { magazine::start() });
                viper::log!(
                    "vr bullets: spread detour: {}; camera shake detour: {}",
                    unsafe { spread::start() },
                    unsafe { recoil::start() }
                );
                // SAFETY: on the home thread; patches the game's functions the first time.
                viper::log!("vr air fire: {}", unsafe { airfire::start() });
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
        st.other_view = OtherView::default();
        st.shot = Shot::No;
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
    g.notify(spanish::t(if headset {
        "VR: ON (headset found). Numpad5 = recenter"
    } else {
        "VR: ON without headset. Ctrl+Numpad5 = simulated head"
    }))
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
    g.notify(&alloc::format!("VR: lead {now:.0} frames"))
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

/// The game's command that shows or hides what a ped has in its hand (ped, whether, bool, bool): its
/// hash and where it is (build 1.0.2.1).
const GUN_VISIBLE: (u64, usize) = (0x0212_658F_F8DA_5B33, 0x04A9_0A10);
/// It is hidden by [`show_gun`].
static GUN_HIDDEN: AtomicBool = AtomicBool::new(false);

/// The gun in the player's hand is drawn or not; only what was hidden here is shown again. While it
/// is hidden it is asked for every run: the game shows it with each change of weapon.
fn show_gun(g: &Game<'_>, show: bool) {
    if show && !GUN_HIDDEN.load(Ordering::Relaxed) {
        return;
    }
    let Ok(me) = g.player() else { return };
    let at = viper_rt::link::game_base() + GUN_VISIBLE.1;
    // SAFETY: only read, where the memory can be: the command names itself with its hash.
    let there = head::readable(at, 0x400)
        && unsafe { core::slice::from_raw_parts(at as *const u8, 0x400) }
            .windows(8)
            .any(|w| w == GUN_VISIBLE.0.to_le_bytes());
    if !there {
        return;
    }
    let mut a = viper_rt::command::Args::new();
    a.handle(grab::handle(me.entity().address()))
        .bool(show)
        .bool(false)
        .bool(false);
    // SAFETY: the command is there and takes these; home thread, the live player's ped.
    unsafe { viper_rt::command::invoke(at, &a, 0) };
    if GUN_HIDDEN.swap(!show, Ordering::Relaxed) == show {
        viper::log!(
            "vr: the gun in the hand is {}",
            if show {
                "drawn again"
            } else {
                "not drawn: on the ground"
            }
        );
    }
}

/// Shows the ped hidden by [`hide_player_now`] again, if any.
fn show_player(g: &Game<'_>, shared: &Shared) {
    show_gun(g, true);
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
    screen::keep(false);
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
        )
    }) {
        Some((line, lost, goals, paused, arms)) => {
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
            if was_on {
                lamps::tell();
                bodysize::tell();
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
        st.other_view = OtherView::default();
        st.shot = Shot::No;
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
    sharp::release(g);
    // The game's own settings back (postfx.rs), retried while its settings manager is busy (at
    // unload, postfx::unload tries once: no task may outlive this copy of the mod).
    if !unloading {
        postfx_back(g);
    }
    // The arms: nothing more to pose, unless the test is on.
    if pose::mode() != pose::SIM {
        dot_hide(g);
        pose::unload();
    }
    // The strafing detours: out of the game's way, unless their test is on.
    sidestep::idle();
}

/// The weapon wheel in the 3D view (wheel.rs), one run of the timer. Whether the wheel has to go
/// on the flat screen; `None`: [`FRAME`] was taken. (0.9.196) The same for the markers in the
/// world (`map`), which are taken to be there while its button is held.
fn wheel_step(
    g: &Game<'_>,
    shared: &Shared,
    cam: Option<Camera>,
    (held, long, map): (bool, bool, bool),
    now_us: u64,
) -> Option<bool> {
    let phase = FRAME.with(|f| f.wheel)?;
    if !held && phase == wheel::Phase::Off {
        return Some(false);
    }
    let open = phase.open();
    let shown = if map {
        Some(true)
    } else if open || long && phase == wheel::Phase::Off {
        wheel::shown()
    } else {
        None
    };
    let other = open && g.cameras_rendering();
    let (before, what) = FRAME.with(|f| {
        let seen = wheel::Seen {
            held,
            long,
            able: wheel::on() && cam.is_some() && f.can_keep_view() && !vrmenu::is_open(),
            shown,
            other,
            same: viewport::own_same(),
        };
        let before = f.wheel;
        // The camera went meanwhile: the timer makes a new one.
        if before != wheel::Phase::Off && (cam.is_none() || f.lost.is_some()) {
            f.wheel_over();
            return (before, wheel::Do::Nothing);
        }
        let what = f.wheel.step(seen, now_us);
        match what {
            wheel::Do::Start => {
                screen::keep(false);
                viewport::own_restart();
                wheel::tell(true);
            }
            wheel::Do::End => f.wheel_over(),
            // The timer gives the view up right after; until then no picture is the headset's.
            wheel::Do::Flat(_) => {
                f.wheel_over();
                viewport::set_applied_seq(0);
            }
            _ => {}
        }
        (before, what)
    })?;
    let (deg, far, n) = viewport::own_off();
    if let (wheel::Phase::Open { since, seen: 0, .. }, Some(true), false) = (before, shown, map) {
        viper::log!(
            "vr wheel: the game shows the weapon wheel, {} ms after our camera was switched off",
            now_us.saturating_sub(since) / 1000
        );
    }
    match what {
        wheel::Do::Nothing | wheel::Do::Start => {}
        wheel::Do::CameraOff => {
            let _ = g.stop_rendering_cameras(0);
            viper::log!(
                "vr wheel: our own view is on the picture ({deg:.1} deg and {far:.3} m from the camera's); the camera is off for the {}",
                if map { "markers" } else { "wheel" }
            );
        }
        wheel::Do::CameraOn => {
            viewport::own_restart();
            let back = cam.is_some_and(|c| g.render_cameras(&c, 0).is_ok());
            let shown_at = game_timer();
            let mut st = shared.borrow_mut();
            st.rendered_at = shown_at;
            st.seen_on_screen = false;
            if held {
                // Closed with its button still down: no other until that is let go.
                st.wheel_since = u64::MAX;
            }
            drop(st);
            viper::log!(
                "vr wheel: closed: the camera {} the screen again; the wheel was {}, {n} pictures from our own view so far",
                if back { "gets" } else { "did NOT get" },
                match before {
                    wheel::Phase::Open { seen: 0, .. } => "not seen",
                    _ => "seen",
                }
            );
        }
        wheel::Do::End => {
            if let wheel::Phase::Back(at) = before {
                viper::log!(
                    "vr wheel: the camera has the picture again after {} ms ({deg:.1} deg and {far:.3} m from our own view)",
                    now_us.saturating_sub(at) / 1000
                );
            } else if before.open() {
                shared.borrow_mut().wheel_since = u64::MAX;
                viper::log!(
                    "vr wheel: another script's camera took the screen: it has the picture"
                );
            }
        }
        wheel::Do::Flat(why) => {
            if wheel::on() {
                viper::log!(
                    "vr wheel: not in the view: {why} (last seen {deg:.1} deg and {far:.3} m apart): the flat screen"
                );
            }
            return Some(true);
        }
    }
    Some(false)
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

/// In a cutscene, with our camera given up: the view goes on around the head (scene.rs), if that is
/// wanted and can be.
fn scene_live(shared: &Shared) {
    if !scene::on() || scene::live() || shared.borrow().config.larpvr_view || !viewport::hooked() {
        return;
    }
    scene::set_live(true);
    viper::log!("vr scene: drawn around the head");
}

/// Whether the player is still where they were as another camera took the picture, not long ago.
fn stayed_put(from: Option<(Vec3, u64)>, now: Option<Vec3>, now_us: u64) -> bool {
    match (from, now) {
        (Some((a, at)), Some(b)) => {
            (a - b).length() < OTHER_STAYED_M && now_us.saturating_sub(at) < OTHER_SHORT_US
        }
        _ => false,
    }
}

/// Takes the view away from the per-call update for a while, keeping the seat it was in.
fn pause_view(f: &mut Frame) {
    // (Not while getting in: the eye point is still the one on foot.)
    let sat = f.ride_veh != 0 && !f.car_following;
    let getting_in = f.ride_veh != 0 && f.car_following;
    let seat = f.eye.kept().filter(|_| sat).map(|e| (f.ride_veh, e));
    f.unpublish();
    f.seat_eye = seat;
    if getting_in {
        f.seat_paused = viper_rt::sys::now_us();
    }
}

/// The view goes on after that: `same`, looking where it did.
fn resume_view(f: &mut Frame, same: bool) {
    f.steady_resume = same;
    let at = core::mem::take(&mut f.seat_paused);
    if at != 0 {
        f.car
            .stood_still(viper_rt::sys::now_us().saturating_sub(at));
    }
}

/// (0.9.220) A shot of the game's starts, by `kind`'s camera: the view goes into it, around the head.
/// Our camera stays as it is, below the other. `false`: the shot is to be seen as before.
fn shot_start(shared: &Shared, kind: Shot) -> bool {
    let fov = viewport::game_fov();
    if !(scene::shots() && scene::on())
        || shared.borrow().config.larpvr_view
        || !viewport::hooked()
        || viewport::paused()
        || !shot_wide(fov)
        // (The phone's own camera: its picture is the one on the phone.)
        || phone::out(viper_rt::sys::now_us())
    {
        return false;
    }
    let was = {
        let Ok(mut st) = shared.try_borrow_mut() else {
            return false;
        };
        core::mem::replace(&mut st.shot, kind)
    };
    // A hook call holds the camera right now: on the next run.
    if FRAME.with(pause_view).is_none() {
        shared.borrow_mut().shot = was;
        return false;
    }
    scene::set_live(true);
    viper::log!(
        "vr shot: {} (field of view {fov:.0}): drawn around the head",
        match kind {
            Shot::Script => "another script's camera",
            Shot::Shop(_) => "a shop's list, by the game's own camera",
            _ => "a camera of the game's own",
        }
    );
    true
}

/// (0.9.220) One timer run in such a shot: whether it goes on.
fn shot_goes_on(g: &Game<'_>, shared: &Shared, kind: Shot) -> bool {
    let fov = viewport::game_fov();
    let shop = matches!(kind, Shot::Shop(_));
    if !(scene::shots() && scene::on()) || !(shop || shot_wide(fov)) {
        return false;
    }
    if g.player()
        .is_ok_and(|me| me.death_state().is_ok_and(|d| d.is_dead()))
    {
        return false;
    }
    if let Shot::Shop(since) = kind {
        // The first frames may still be our camera's: the shot starts again from the game's.
        if viper_rt::sys::now_us().saturating_sub(since) < SHOP_SETTLES_US {
            scene::restart();
        }
        if viewport::paused() || !wheel::shop() {
            return false;
        }
        // A close look at a part of a gun is a zoom: flat, and around the head again after it.
        if scene::live() != shot_wide(fov) {
            FRAME.with(|f| {
                f.game.stopped();
                scene::restart();
                scene::set_live(shot_wide(fov));
            });
        }
        return true;
    }
    let cam = shared.borrow().cam.filter(|c| c.exists());
    let ours = cam.is_some_and(|c| c.is_rendering());
    if kind == Shot::Script {
        return g.cameras_rendering() && !ours;
    }
    // The game's own: until the frames have our field of view again, or the script cameras are
    // switched off (ours with them: nobody would bring it back, and the game's camera behind the
    // player would be taken for the shot going on).
    if !g.cameras_rendering() {
        return false;
    }
    let (at, frames) = (viper_rt::sys::now_us(), viewport::drawn_fov().1);
    let wanted = FRAME.with(|f| f.applied_fov).unwrap_or(0.0);
    let mut st = shared.borrow_mut();
    let made = st.config.fov;
    st.other_view.step(at, (fov, frames), wanted, made)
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
    let in_scene = g.cutscene_active();
    scene::traced(|line| viper::log!("{line}"));
    // 0.9.200 (`scenes_3d`): it is drawn around the head (scene.rs), not on the flat screen.
    // (`None`: a hook call holds the view right now: on the next run.)
    let shot = shared.borrow().shot;
    if shot.on() && !in_scene {
        if shot_goes_on(g, shared, shot) {
            return Ok(Flow::Continue);
        }
        let (frames, shots) = scene::counts();
        // (`None`: a hook call holds the view right now: on the next run. What `pause_view` kept stays.)
        let over = FRAME.with(|f| {
            f.game.stopped();
            scene::set_live(false);
        });
        if over.is_none() {
            return Ok(Flow::Continue);
        }
        shared.borrow_mut().shot = Shot::No;
        viper::log!("vr shot: over: {frames} pictures from the head, in {shots} shots");
        if matches!(shot, Shot::Shop(_)) {
            FRAME.with(|f| resume_view(f, true));
        } else if shot == Shot::Script {
            let from = shared.borrow_mut().other_from.take();
            let stayed = g.player().is_ok_and(|me| {
                stayed_put(from, me.entity().position().ok(), viper_rt::sys::now_us())
            });
            FRAME.with(|f| resume_view(f, stayed));
        }
    } else if in_scene && shot != Shot::No {
        shared.borrow_mut().shot = Shot::No;
    }
    if scene::live() && !(in_scene && scene::on()) {
        let (frames, shots) = scene::counts();
        if FRAME.with(|f| f.unpublish()).is_none() {
            return Ok(Flow::Continue);
        }
        viper::log!("vr scene: over: {frames} pictures from the head, in {shots} shots");
    }
    if in_scene {
        if shared.borrow().paused_for_cutscene {
            scene_live(shared);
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
            if scene::on() && !viewport::hooked() {
                viper::log!("vr scene: on the flat screen: the picture's hook is not in (it needs camera_lead and head_position)");
            }
        }
        show_player(g, shared);
        sharp::release(g);
        scene_live(shared);
        return Ok(Flow::Continue);
    }
    // 0.9.177: the game opened no weapon wheel with our camera on the screen (tried in the game).
    // 0.9.188 (`wheel_3d`): while its button is held only the camera is given up, and the view goes
    // on without it (wheel.rs). Without the setting, or if anything there is not as expected, the
    // view is given up too, as in a cutscene: the host shows the flat screen, with the wheel on it.
    let now_us = viper_rt::sys::now_us();
    // 0.9.196: the same with the markers in the world (down held on the direction pad): under a
    // script camera the game does not offer all that goes with them.
    let (held, map) = FRAME
        .with(|f| {
            let wheel = f.hands.wheel();
            (wheel, !wheel && f.hands.map() && !phone::out(now_us))
        })
        .unwrap_or((false, false));
    let held = held || map;
    // 0.9.187: nor does the game show its big map while the view is ours: only the marks on it.
    // 0.9.242: a shop's list of goods goes there too if it is not to be seen around the head.
    let menu = viewport::paused() || !(scene::shots() && scene::on()) && wheel::shop();
    let (long, was, cam, blocked) = {
        let mut st = shared.borrow_mut();
        if !held {
            st.wheel_since = 0;
        } else if st.wheel_since == 0 {
            st.wheel_since = now_us.max(1);
        }
        (
            held && now_us.saturating_sub(st.wheel_since) >= WHEEL_AFTER_US,
            st.wheel,
            st.cam.filter(|c| c.exists()),
            st.other_view.on || st.paused_for_cutscene,
        )
    };
    let wheel = if menu || was {
        menu || long
    } else {
        // `None`: a hook call holds the camera right now: on the next run.
        let Some(flat) = wheel_step(
            g,
            shared,
            cam.filter(|_| !blocked),
            (held, long, map),
            now_us,
        ) else {
            return Ok(Flow::Continue);
        };
        flat
    };
    shared.borrow_mut().wheel = wheel;
    if wheel {
        if was {
            return Ok(Flow::Continue);
        }
        let Some(lost) = FRAME.with(|f| {
            pause_view(f);
            f.lost.take()
        }) else {
            shared.borrow_mut().wheel = false;
            return Ok(Flow::Continue);
        };
        if let Some(lost) = lost {
            forget_camera(shared, lost);
        }
        let cam = {
            let mut st = shared.borrow_mut();
            st.attached = None;
            st.cam.take()
        };
        if let Some(cam) = cam {
            release(g, cam);
            viper::log!(
                "vr: {}: flat while it is open",
                if menu {
                    "the game's menu"
                } else if map {
                    "the markers"
                } else {
                    "the weapon wheel"
                }
            );
        }
        show_player(g, shared);
        sharp::release(g);
        return Ok(Flow::Continue);
    }
    if was {
        FRAME.with(|f| resume_view(f, true));
        viper::log!("vr: the menu or the weapon wheel is closed: the VR view goes on");
    }
    let Ok(me) = g.player() else {
        return Ok(Flow::Continue);
    };
    if me.death_state().is_ok_and(|d| d.is_dead()) {
        deactivate(g, shared, false);
        viper::log!("vr: the player is dead, camera released");
        // 0.9.152: this run may see the death before the game's event comes (which then finds VR
        // off and does nothing): VR comes back from here too.
        if shared.borrow().config.back_on_respawn {
            back_after_death(g, shared);
        }
        return Ok(Flow::Stop);
    }

    // (0.9.242) A shop's list of goods: seen from the game's own camera, which it is laid out for.
    if cam.is_some() && !blocked && wheel::shop() && shot_start(shared, Shot::Shop(now_us)) {
        screen::keep(false);
        scene::restart();
        let _ = g.stop_rendering_cameras(0);
        show_player(g, shared);
        sharp::release(g);
        return Ok(Flow::Continue);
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
                sharp::release(g);
                let now_us = viper_rt::sys::now_us();
                let start = shared.borrow_mut().shot.script(now_us, true);
                if start && shot_start(shared, Shot::Script) {
                    shared.borrow_mut().other_from = None;
                }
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
    // Nor while the weapon wheel is open in the view: it was us (wheel.rs).
    // (A hook call that holds the camera right now: nothing is decided on this run.)
    let wheel_open = FRAME.with(|f| f.wheel.open()).unwrap_or(true);
    if !wheel_open
        && !g.cameras_rendering()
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
    let rendering = wheel_open || cam.is_rendering();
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
    // 0.9.152: a camera of the game's own drawn over ours (`OtherView`). Ours stays below it: once
    // the frames have our field of view again, the view goes on.
    let ours = FRAME.with(|f| f.applied_fov).unwrap_or(0.0);
    let (was, other) = {
        let mut st = shared.borrow_mut();
        let was = st.other_view.on;
        let now_us = viper_rt::sys::now_us();
        (
            was,
            st.other_view
                .step(now_us, viewport::drawn_fov(), ours, cfg.fov),
        )
    };
    if other {
        if !was {
            // A hook call holds the camera right now: on the next run.
            let drawn = viewport::drawn_fov().0;
            let in_it = shot_start(shared, Shot::Game);
            if !in_it && FRAME.with(pause_view).is_none() {
                shared.borrow_mut().other_view.on = false;
                return Ok(Flow::Continue);
            }
            viper::log!(
                "vr: the game draws a camera of its own (field of view {drawn:.0}, ours {ours:.0}){}",
                if in_it { "" } else { ": flat until it ends" }
            );
            shared.borrow_mut().other_from = me
                .entity()
                .position()
                .ok()
                .map(|p| (p, viper_rt::sys::now_us()));
            show_player(g, shared);
            sharp::release(g);
        }
        return Ok(Flow::Continue);
    }
    if was {
        // Still where they were: the view goes on looking where it did, not where the game's
        // camera was left. Taken elsewhere (an arrest, a respawn): the game's heading.
        let from = shared.borrow_mut().other_from.take();
        let stayed = stayed_put(from, me.entity().position().ok(), viper_rt::sys::now_us());
        FRAME.with(|f| resume_view(f, stayed));
        viper::log!(
            "vr: the game's own camera is over: the VR view goes on{}",
            if stayed { ", looking where it did" } else { "" }
        );
    }
    // 0.9.220: another script's camera has the screen: a shot to be in, once it lasts.
    let now_us = viper_rt::sys::now_us();
    let start = shared.borrow_mut().shot.script(now_us, lost_screen);
    if start && shot_start(shared, Shot::Script) {
        shared.borrow_mut().other_from = me.entity().position().ok().map(|p| (p, now_us));
        show_player(g, shared);
        sharp::release(g);
        return Ok(Flow::Continue);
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
    recoil::tick(now_us, gp.yaw, gp.pitch, pose::shots_mine());
    airfire::tick(now_us);
    let vehicle = me.vehicle().ok().flatten();
    let cabin = vehicle
        .as_ref()
        .is_some_and(|v| v.door_count().is_ok_and(|n| n > 0));
    if let Some(v) = vehicle.as_ref().filter(|_| cabin && carhands::on()) {
        let ped = me.entity().address();
        // SAFETY: on the home thread; both are alive in this run.
        let said = v.entity().handle().ok().and_then(|h| unsafe {
            let at = (
                viper_rt::engine::position(ped),
                viper_rt::engine::basis(ped),
            );
            carhands::look(&h, at, now_us)
        });
        let said = said.or_else(carhands::learnt);
        if let Some(line) = said {
            viper::log!("{line}");
        }
    }
    let target = me.entity().handle().ok().map(|handle| Target {
        ped: me.entity().address(),
        handle,
        base: cfg.offset_for(in_vehicle),
        on_foot: !in_vehicle,
        armed: me.is_armed().unwrap_or(false),
        cabin,
        drives: cabin
            && vehicle
                .and_then(|v| v.driver().ok().flatten())
                .is_some_and(|d| d.entity().address() == me.entity().address()),
    });
    let Some((report, events, note, view_yaw, fallen, calib_msg)) = FRAME.with(|f| {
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
            f.note
                .take()
                .or_else(|| f.snap_note.take())
                .or_else(|| f.arm_note.take())
                .or_else(|| f.lead_note.take())
                .or_else(|| f.car_note.take()),
            f.view_yaw,
            f.follower.fallen(ARMS_FALL_STREAK)
                || f.target.is_some_and(|t| {
                    viper_rt::engine::local_ped() == t.ped && lying_down(t.ped, t.on_foot, now_us)
                }),
            f.calib_msg.take(),
        )
    }) else {
        return Ok(Flow::Continue);
    };
    if let Some(msg) = calib_msg {
        let _ = g.notify(&msg);
    }
    // The game's own switching off of script cameras (screen.rs): its hook, once.
    if cfg.keep_screen && !SCREEN_HOOK.swap(true, Ordering::AcqRel) {
        // SAFETY: a script run, the game's code as loaded.
        match unsafe { screen::install() } {
            Ok(how) => viper::log!("vr screen: hook {how}: scripts that switch the cameras off no longer take the screen from the VR camera"),
            Err(e) => viper::log!("vr screen: no hook ({e}): the screen is taken back a frame later"),
        }
    }
    // The headset's movement goes on the game's viewport (lead.rs): its hook, once.
    if cfg.camera_lead && cfg.head_position && !LEAD_HOOK.swap(true, Ordering::AcqRel) {
        match viewport::ensure() {
            Ok(how) => viper::log!("vr lead: viewport hook {how}: the headset's movement can go on the picture once the frame is checked"),
            Err(e) => viper::log!("vr lead: no viewport hook ({e}): the camera stays at the eye point, without the headset's movement"),
        }
    }
    // The view as wide as the headset sees (viewport.rs): its hook, once the headset asks for it.
    if viewport::shape_wanted() && !SHAPE_HOOK.swap(true, Ordering::AcqRel) {
        // SAFETY: a script run, the game's code as loaded.
        match unsafe { viewport::install_shape() } {
            Ok(how) => viper::log!("vr shape: hook {how}: {}", viewport::shape_note()),
            Err(e) => viper::log!("vr shape: no hook ({e}): the picture stays 16:9"),
        }
    }
    // Each eye only what it sees (lens.rs): the game's code that would not know of it, once.
    if lens::wanted() && !LENS_HOOKS.swap(true, Ordering::AcqRel) {
        // SAFETY: a script run, the game's code as loaded.
        let how = unsafe { lens::install() };
        viper::log!("vr lens: {}; the game's code: {how}", lens::note());
    }
    // Lamps at the edges do not go off and on (lamps.rs): its detour, once it is wanted (larp-vr has
    // its own).
    if lamps::on() && !cfg.larpvr_view && !LAMPS_HOOK.swap(true, Ordering::AcqRel) {
        // SAFETY: a script run, the game's code as loaded.
        match unsafe { lamps::install() } {
            Ok(how) => viper::log!("vr lamps: detour: {how}"),
            Err(e) => {
                viper::log!("vr lamps: detour NOT in: {e}: the game's lights are left alone");
                let _ = g.notify("Steady lamps could not start (see the log)");
            }
        }
    }
    // A sharp picture while our camera has the screen (sharp.rs).
    sharp::keep(g, cfg.sharp && !lost_screen);
    // The game's motion blur off by its own settings while VR is on (postfx.rs).
    postfx::keep(
        true,
        cfg.postfx,
        cfg.rt_ab,
        cfg.rt_ab_rounds,
        viper_rt::sys::now_us(),
    );
    // Nor the driver's body in the look back from between the seats: turned to it, the player would
    // see their own open neck from beside it.
    let from_beside = in_vehicle && lookback::beside(viper_rt::sys::now_us());
    if should_hide_body(
        cfg.hide_body || from_beside,
        cfg.hide_on_fall,
        lost_screen,
        fallen,
    ) {
        hide_player_now(g, shared);
        // On the ground the hands are not drawn: nor is what they hold, which hung in the air.
        show_gun(g, !fallen);
    } else {
        show_player(g, shared);
    }
    // Standing still, the body turns to where the player looks once that is far to a side (the
    // stick turning the view, or the head): else the camera, ahead of the head in the view,
    // looks at the body from in front of it, or back over its shoulder.
    // Not while aiming: the game turns the body to the aim itself.
    let may_follow = cfg.room_step && cfg.room_follow && !in_vehicle && !lost_screen && !fallen;
    follow::set_around(
        me.position()
            .ok()
            .filter(|_| may_follow)
            .and_then(|at| look_around(g, at, now_us)),
    );
    // What is solid before the eyes (wall.rs).
    let now_us = viper_rt::sys::now_us();
    if wall::due(now_us) {
        let on = wall::on() && !in_vehicle && !lost_screen && !fallen;
        wall::set_walls(
            wall::eye(now_us)
                .filter(|_| on)
                .zip(me.position().ok())
                .map_or([None; 2], |(eye, at)| look_ahead(g, at, eye)),
            now_us,
        );
    }
    let may_turn = cfg.turn_body && !in_vehicle && !lost_screen && !fallen && !g.is_aiming();
    let by_frame = cfg.turn_smooth && cfg.every_call;
    if may_turn && by_frame {
        if let (Some(view), Ok(body), Ok(at)) = (view_yaw, me.heading(), me.position()) {
            // About to turn: whether there is room to do it round the eyes.
            if wrap_angle(view - body).abs() > cfg.turn_angle.to_radians() * 0.5 {
                TURN_ROOM.store(room_to_turn(g, at, body), Ordering::Relaxed);
            }
        }
    }
    TURN_OK_US.store(
        if may_turn && by_frame {
            now_us.max(1)
        } else {
            0
        },
        Ordering::Release,
    );
    if may_turn && !by_frame {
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
    fn turning_round_the_eyes_keeps_them_in_place() {
        let off = Vec3::new(0.05, 0.28, 0.66);
        for (h, step) in [(0.0f32, 0.12f32), (2.9, 0.4), (-1.3, -0.35)] {
            let d = turn_round(off, h, step);
            let was = turn(h, off);
            let is = turn(h + step, off) + Vec3::new(d[0], d[1], 0.0);
            assert!(close(was.x, is.x) && close(was.y, is.y) && close(was.z, is.z));
        }
        assert_eq!(turn_round(off, 1.0, 0.0), [0.0, 0.0]);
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
    fn the_camera_coming_round_leaves_the_view_still() {
        let (mut gp, mut off) = (3.0f32, 0.0f32);
        for _ in 0..200 {
            gp = wrap_angle(gp + 0.02);
            off = steady(off, 0.02);
            assert!(wrap_angle(gp + off - 3.0).abs() < 1e-3);
        }
        assert_eq!(steady(0.5, 2.0), 0.5);
        assert_eq!(steady(0.5, f32::NAN), 0.5);
    }

    #[test]
    fn the_games_camera_cut_to_the_look_is_told_from_other_cuts() {
        let rad = f32::to_radians;
        // As logged: the head 98.7 deg from the game's camera, and a cut of 97.1.
        assert!(cut_to_look(rad(0.0), rad(97.1), rad(98.7)));
        assert!(cut_to_look(
            rad(150.0),
            rad(150.0 + 76.3 - 360.0),
            rad(229.7)
        ));
        // A scene that faces somewhere else, a turn away from the look, one from it to it.
        assert!(!cut_to_look(rad(0.0), rad(140.0), rad(20.0)));
        assert!(!cut_to_look(rad(20.0), rad(-80.0), rad(20.0)));
        assert!(!cut_to_look(rad(20.0), rad(25.0), rad(20.0)));
        assert!(!cut_to_look(0.0, f32::NAN, 0.0) && !cut_to_look(0.0, 1.5, f32::NAN));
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
    fn another_scripts_camera_is_a_shot_once_it_lasts() {
        let mut s = Shot::default();
        assert!(!s.script(1_000, true) && s == Shot::Soon(1_000));
        assert!(!s.script(1_000 + OTHER_VIEW_US - 1, true));
        // Ours had the screen in between: from the start again.
        assert!(!s.script(500_000, false) && s == Shot::No);
        assert!(!s.script(2_000_000, true));
        assert!(s.script(2_000_000 + OTHER_VIEW_US, true) && !s.on());
        // In it, it does not start again.
        s = Shot::Script;
        assert!(!s.script(9_000_000, true) && s.on());
    }

    #[test]
    fn a_zoom_is_no_shot_to_be_in() {
        assert!([33.0, 45.0, 99.0].into_iter().all(shot_wide));
        assert!(![0.0, 4.0, 20.0, f32::NAN].into_iter().any(shot_wide));
    }

    #[test]
    fn the_player_stays_put_only_near_and_for_a_short_time() {
        let now = 50_000_000;
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        assert!(stayed_put(Some((at(0.0), now)), Some(at(1.0)), now + 1));
        assert!(!stayed_put(
            Some((at(0.0), now)),
            Some(at(1.0)),
            now + OTHER_SHORT_US
        ));
        assert!(!stayed_put(Some((at(0.0), now)), Some(at(9.0)), now));
        assert!(!stayed_put(None, Some(at(0.0)), now));
        assert!(!stayed_put(Some((at(0.0), now)), None, now));
    }

    #[test]
    fn a_lasting_other_fov_is_another_camera() {
        let mut o = OtherView::default();
        // Ours; then a short switch-off (0.5 s of the game's 50 degrees): nothing.
        assert!(!o.step(1_000_000, (99.0, 1), 99.0, 90.0));
        assert!(!o.step(2_000_000, (50.0, 2), 99.0, 90.0));
        assert!(!o.step(2_500_000, (50.0, 3), 99.0, 90.0));
        assert!(!o.step(2_600_000, (99.0, 4), 99.0, 90.0));
        // The shot after an arrest: held while it lasts, loading frames or not.
        assert!(!o.step(3_000_000, (38.2, 5), 99.0, 90.0));
        assert!(!o.step(3_700_000, (38.2, 5), 99.0, 90.0));
        assert!(o.step(3_800_000, (38.2, 6), 99.0, 90.0));
        assert!(o.step(60_000_000, (38.2, 6), 99.0, 90.0));
        assert!(o.step(60_100_000, (f32::NAN, 7), 99.0, 90.0));
        // Over at the first frame of ours.
        assert!(!o.step(60_200_000, (99.0, 8), 99.0, 90.0));
        assert!(!o.step(60_300_000, (50.0, 9), 99.0, 90.0));
        // Our fov not known yet: never.
        assert!(!o.step(70_000_000, (50.0, 10), 0.0, 90.0));
        // After a respawn: ours is a new camera, still with the fov it was made with.
        let mut o = OtherView::default();
        assert!(!o.step(1_000_000, (39.0, 1), 99.0, 90.0));
        assert!(o.step(1_700_000, (39.0, 2), 99.0, 90.0));
        assert!(!o.step(1_800_000, (90.0, 3), 99.0, 90.0));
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

#[cfg(test)]
mod aim_keeps_tests {
    use super::{aim_keeps, AIM_JUMP_US};

    #[test]
    fn cuts_after_a_shot_never_reach_the_view() {
        // Inside the first second, stick at rest: of any size.
        assert!(aim_keeps(0.01, true, true, 100_000, 0.0));
        assert!(aim_keeps(-2.5, true, true, 100_000, 0.0));
        // The two seen: after the window, and with the stick just let go.
        assert!(aim_keeps(1.96, false, true, 1_200_000, -2.36));
        assert!(aim_keeps(1.20, true, false, 400_000, 1.0));
    }

    #[test]
    fn the_players_own_turns_stay() {
        assert!(!aim_keeps(0.05, true, false, 100_000, 0.0));
        assert!(!aim_keeps(0.05, false, true, 2_000_000, 1.0));
        // Long after a shot with nothing kept: the game's own new heading (a scene, a teleport).
        assert!(!aim_keeps(2.0, false, true, AIM_JUMP_US, 0.0));
        assert!(!aim_keeps(f32::NAN, true, true, 0, 0.0));
    }
}

#[cfg(test)]
mod within_tests {
    use super::within;

    #[test]
    fn crossed_limits_never_panic() {
        assert_eq!(within(5.0, 0.0, 1.0), 1.0);
        // The limits that closed the game at an arrest.
        assert_eq!(within(0.5, 0.105_561_89, 0.104_461_886), 0.105_561_89);
        assert_eq!(within(0.5, f32::NAN, 1.0), 0.0);
        assert_eq!(within(0.5, 0.2, f32::NAN), 0.2);
    }

    #[test]
    fn a_leg_with_the_foot_on_the_knee_is_left_alone() {
        use viper::Vec3;
        let leg = crate::body::Leg {
            hip: Vec3::new(0.0, 0.0, 0.9),
            knee: Vec3::new(0.0, 0.1, 0.87),
            foot: Vec3::new(0.0, 0.1, 0.87),
        };
        assert!(crate::body::knee_for(leg, Vec3::new(0.0, 0.0, 0.8)).is_none());
    }
}
