//! The game's recoil on the gameplay camera, which the view in VR takes its heading from
//! (Axel, 0.9.104: "al apretar el gatillo la camara gira de angulo", the pistol moves and turns
//! on a shot): while VR is on, a shake of the gameplay camera is stopped as soon as it is seen
//! (`recoil_off`, on unless set false), and what that camera did after each of the player's
//! shots goes to the log.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use viper_rt::command::{self as raw, Args};
use viper_rt::layout::game as cmd;
use viper_rt::math::wrap_angle;

/// How long after a shot the camera is watched.
const WINDOW_US: u64 = 600_000;
/// Shots told one by one; after that, every twentieth.
const TOLD: u32 = 40;

static ON: AtomicBool = AtomicBool::new(true);
static STOPPED: AtomicU32 = AtomicU32::new(0);
static SHOTS: AtomicU32 = AtomicU32::new(u32::MAX);
static SHOT_US: AtomicU64 = AtomicU64::new(0);
static SHOT_N: AtomicU32 = AtomicU32::new(0);
/// The camera at the last look before the shot was seen, and the most it went from there since
/// (f32 bits: yaw, pitch; then most sideways, most up, most down, all radians).
static AT: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static LAST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static SHAKES: AtomicU32 = AtomicU32::new(0);
static LOOKS: AtomicU32 = AtomicU32::new(0);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

fn f(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

/// Once a run of the timer with the VR camera on: the gameplay camera's `yaw` and `pitch`
/// (radians) as just read, and the player's shots so far.
pub fn tick(now: u64, yaw: f32, pitch: f32, shots: u32) {
    // SAFETY: IS_GAMEPLAY_CAM_SHAKING is `() -> bool`, STOP_GAMEPLAY_CAM_SHAKING `(bool now)`;
    // called from the timer, as the other camera commands here.
    let shaking = unsafe { raw::call(&cmd::IS_GAMEPLAY_CAM_SHAKING, &Args::new(), 1) }.bool();
    if shaking && ON.load(Ordering::Relaxed) {
        let mut a = Args::new();
        a.bool(true);
        unsafe { raw::call(&cmd::STOP_GAMEPLAY_CAM_SHAKING, &a, 0) };
        STOPPED.fetch_add(1, Ordering::Relaxed);
    }
    if !(yaw.is_finite() && pitch.is_finite()) {
        return;
    }
    let before = SHOTS.swap(shots, Ordering::Relaxed);
    let open = SHOT_US.load(Ordering::Relaxed);
    if open != 0 {
        let (dy, dp) = (wrap_angle(yaw - f(&AT[0])), pitch - f(&AT[1]));
        if dy.abs() > f(&AT[2]) {
            AT[2].store(dy.abs().to_bits(), Ordering::Relaxed);
        }
        if dp > f(&AT[3]) {
            AT[3].store(dp.to_bits(), Ordering::Relaxed);
        }
        if -dp > f(&AT[4]) {
            AT[4].store((-dp).to_bits(), Ordering::Relaxed);
        }
        LOOKS.fetch_add(1, Ordering::Relaxed);
        SHAKES.fetch_add(u32::from(shaking), Ordering::Relaxed);
        if now.saturating_sub(open) > WINDOW_US || (before != u32::MAX && shots != before) {
            SHOT_US.store(0, Ordering::Relaxed);
            let n = SHOT_N.load(Ordering::Relaxed);
            if n <= TOLD || n % 20 == 0 {
                viper::log!(
                    "vr recoil: shot {n}: in the {:.2} s after it the game's camera went at most {:.2} deg sideways, {:.2} up, {:.2} down from where it was, now {:.2} sideways {:.2} up; shaking at {} of {} looks; shakes stopped so far {} (recoil_off {})",
                    now.saturating_sub(open) as f32 / 1.0e6,
                    f(&AT[2]).to_degrees(),
                    f(&AT[3]).to_degrees(),
                    f(&AT[4]).to_degrees(),
                    dy.to_degrees(),
                    dp.to_degrees(),
                    SHAKES.load(Ordering::Relaxed),
                    LOOKS.load(Ordering::Relaxed),
                    STOPPED.load(Ordering::Relaxed),
                    if ON.load(Ordering::Relaxed) { "on" } else { "off" }
                );
            }
        }
    }
    if before != u32::MAX && shots != before && SHOT_US.load(Ordering::Relaxed) == 0 {
        // The camera as it was at the look before this one: before the shot.
        AT[0].store(LAST[0].load(Ordering::Relaxed), Ordering::Relaxed);
        AT[1].store(LAST[1].load(Ordering::Relaxed), Ordering::Relaxed);
        for a in &AT[2..] {
            a.store(0, Ordering::Relaxed);
        }
        LOOKS.store(0, Ordering::Relaxed);
        SHAKES.store(0, Ordering::Relaxed);
        SHOT_N.fetch_add(1, Ordering::Relaxed);
        SHOT_US.store(now.max(1), Ordering::Relaxed);
    }
    LAST[0].store(yaw.to_bits(), Ordering::Relaxed);
    LAST[1].store(pitch.to_bits(), Ordering::Relaxed);
}

// ---- giro1: the body's turn on a shot ----

/// How long after a shot the body is watched.
const BODY_US: u64 = 2_500_000;
static B_SHOTS: AtomicU32 = AtomicU32::new(u32::MAX);
static B_US: AtomicU64 = AtomicU64::new(0);
static B_N: AtomicU32 = AtomicU32::new(0);
/// f32 bits: body, head, camera at the look before the shot; the body's look before; most turn
/// (signed, from the start); the body then; head and camera then (head NaN: no VR view).
static B: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static B_HELD: AtomicU32 = AtomicU32::new(0);
static B_AIM: AtomicBool = AtomicBool::new(false);
static B_LAST: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// giro1b: body lines in a game session (the shot lines' own cap of 40 cut them off).
const BODY_TOLD: u32 = 400;
static B_TOLD: AtomicU32 = AtomicU32::new(0);
/// giro2: the lib's count of calls with the body held to the head under the aim, at the shot.
static B_AH: AtomicU32 = AtomicU32::new(0);

fn deg(a: f32) -> f32 {
    wrap_angle(a).to_degrees()
}

fn body_line(now: u64) {
    let n = B_N.load(Ordering::Relaxed);
    if B_TOLD.fetch_add(1, Ordering::Relaxed) >= BODY_TOLD {
        return;
    }
    let (b0, h0, c0, most) = (f(&B[0]), f(&B[1]), f(&B[2]), f(&B[4]));
    let (b1, h1, c1) = (f(&B[5]), f(&B[6]), f(&B[7]));
    let towards = |b: f32| -> &'static str {
        let (to_h, to_c) = (wrap_angle(h0 - b0), wrap_angle(c0 - b0));
        if most.abs() < 0.035 {
            "none"
        } else if to_c.abs() > 0.05
            && most.signum() == to_c.signum()
            && (most - to_c).abs() < (most - to_h).abs()
        {
            "the game's camera"
        } else if to_h.abs() > 0.05 && most.signum() == to_h.signum() {
            "the head"
        } else {
            let _ = b;
            "elsewhere"
        }
    };
    viper::log!(
        "vr shot turn: shot {n} ({}, held {}): before it the body was {:.1} deg from the head and {:.1} from the game's camera (head {:.1} from the camera); in the {:.2} s after it the body turned at most {:.1} deg (towards {}); then {:.1} deg from the head, {:.1} from the camera; meanwhile the game's camera turned {:.1} deg and the head {:.1} (the player's own turn); the body held to the head under the aim for {} calls",
        if B_AIM.load(Ordering::Relaxed) { "aim camera on" } else { "aim camera off" },
        ["no", "step", "standing"][B_HELD.load(Ordering::Relaxed).min(2) as usize],
        deg(b0 - h0),
        deg(b0 - c0),
        deg(h0 - c0),
        now.saturating_sub(B_US.load(Ordering::Relaxed)) as f32 / 1.0e6,
        most.to_degrees(),
        towards(b1),
        deg(b1 - h1),
        deg(b1 - c1),
        deg(c1 - c0),
        deg(h1 - h0),
        crate::AIM_HEAD_N.load(Ordering::Relaxed).wrapping_sub(B_AH.load(Ordering::Relaxed))
    );
}

/// Each call with the VR camera on: the player's body heading, the VR view's heading (`head`),
/// the game's camera heading (radians), the stand hold's state and the player's shots so far.
pub fn body_tick(now: u64, shots: u32, body: f32, head: Option<f32>, cam: f32, held: u32) {
    let head = head.unwrap_or(f32::NAN);
    if !(body.is_finite() && cam.is_finite()) {
        return;
    }
    let before = B_SHOTS.swap(shots, Ordering::Relaxed);
    let open = B_US.load(Ordering::Relaxed);
    let shot = before != u32::MAX && shots != before;
    if open != 0 {
        let d = wrap_angle(body - f(&B[0]));
        if d.abs() > f(&B[4]).abs() {
            B[4].store(d.to_bits(), Ordering::Relaxed);
        }
        B[5].store(body.to_bits(), Ordering::Relaxed);
        B[6].store(head.to_bits(), Ordering::Relaxed);
        B[7].store(cam.to_bits(), Ordering::Relaxed);
        if now.saturating_sub(open) > BODY_US || shot {
            body_line(now);
            B_US.store(0, Ordering::Relaxed);
        }
    }
    if shot && B_US.load(Ordering::Relaxed) == 0 {
        for (i, a) in B_LAST.iter().enumerate() {
            B[i].store(a.load(Ordering::Relaxed), Ordering::Relaxed);
        }
        B[4].store(0f32.to_bits(), Ordering::Relaxed);
        B[5].store(body.to_bits(), Ordering::Relaxed);
        B[6].store(head.to_bits(), Ordering::Relaxed);
        B[7].store(cam.to_bits(), Ordering::Relaxed);
        B_HELD.store(held, Ordering::Relaxed);
        B_AH.store(crate::AIM_HEAD_N.load(Ordering::Relaxed), Ordering::Relaxed);
        // SAFETY: IS_AIM_CAM_ACTIVE takes no arguments and returns a bool; once a shot.
        B_AIM.store(
            unsafe { raw::call(&cmd::IS_AIM_CAM_ACTIVE, &Args::new(), 1) }.bool(),
            Ordering::Relaxed,
        );
        B_N.fetch_add(1, Ordering::Relaxed);
        B_US.store(now.max(1), Ordering::Relaxed);
    }
    B_LAST[0].store(body.to_bits(), Ordering::Relaxed);
    B_LAST[1].store(head.to_bits(), Ordering::Relaxed);
    B_LAST[2].store(cam.to_bits(), Ordering::Relaxed);
}
