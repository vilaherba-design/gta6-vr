//! Walking backwards and sideways without turning round, as VRIK and FRIK do.
//!
//! On foot the game turns the whole body to where the stick points. Only while the player aims
//! does the body keep facing the view and step back or sideways (measured: 1.35 m/s, forwards
//! 1.47 m/s; walking 2.0 m/s and sprinting about 7 m/s without aiming). So the mod asks for the
//! aim whenever the stick points to a side or back, and leaves the game's own walking and running
//! alone while it points ahead.
//!
//! Only with a weapon in the hands (measured with 0.7.3): with empty hands the game ignores the
//! aim, turns the body as ever, and the same button talks to the people nearby.
//!
//! The aim itself is the game's left trigger. The host presses it on the pad when it sees
//! `GAME_STRAFE` in the shared game block (host 0.3.1 or later). For tests without a headset, with
//! Darner's keyboard and mouse on, this module can hold the right mouse button instead
//! ([`set_mouse`], Ctrl+Numpad8).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The stick counts as pushed from here (0 to 1), and stops counting below [`STICK_OFF`].
const STICK_ON: f32 = 0.30;
const STICK_OFF: f32 = 0.15;
/// How far from straight ahead (degrees) the stick has to point for the aim to start, and where
/// it ends again: the gap keeps a stick near the edge from switching back and forth.
const ANGLE_ON: f32 = 60.0;
const ANGLE_OFF: f32 = 40.0;

/// Whether the body should keep facing the view now. `lr`: -1 left to 1 right; `ud`: -1 ahead to
/// 1 back (the game's INPUT_MOVE_LR and INPUT_MOVE_UD); `was`: the answer of the call before.
pub fn wanted(was: bool, lr: f32, ud: f32) -> bool {
    if !lr.is_finite() || !ud.is_finite() {
        return false;
    }
    let pushed = libm::sqrtf(lr * lr + ud * ud);
    if pushed < if was { STICK_OFF } else { STICK_ON } {
        return false;
    }
    // 0 straight ahead, 90 to a side, 180 back.
    let angle = libm::atan2f(libm::fabsf(lr), -ud).to_degrees();
    angle > if was { ANGLE_OFF } else { ANGLE_ON }
}

/// The test path is on: this module holds the right mouse button while strafing.
static MOUSE: AtomicBool = AtomicBool::new(false);
/// The right mouse button is held by us.
static HELD: AtomicBool = AtomicBool::new(false);
/// For the log: what the last call decided, how often it changed, calls in all and strafing, and
/// presses of the mouse button.
static NOW: AtomicBool = AtomicBool::new(false);
static CHANGES: AtomicU32 = AtomicU32::new(0);
static CALLS: AtomicU32 = AtomicU32::new(0);
static STRAFING: AtomicU32 = AtomicU32::new(0);
static PRESSES: AtomicU32 = AtomicU32::new(0);

const INPUT_MOUSE: u32 = 0;
const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;

/// `MOUSEINPUT`.
#[repr(C)]
struct MouseInput {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

/// `INPUT` with its mouse member (the largest of the union: 40 bytes in all).
#[repr(C)]
struct Input {
    kind: u32,
    mouse: MouseInput,
}

type SendInput = unsafe extern "system" fn(u32, *const Input, i32) -> u32;

/// Presses or releases the right mouse button. `false`: the program has no `SendInput`.
pub(crate) fn right_button(down: bool) -> bool {
    // SAFETY: looks an export up in a loaded system DLL.
    let Some(f) = (unsafe { viper::host::resolve_proc("user32.dll", "SendInput") }) else {
        return false;
    };
    let input = Input {
        kind: INPUT_MOUSE,
        mouse: MouseInput {
            dx: 0,
            dy: 0,
            data: 0,
            flags: if down {
                MOUSEEVENTF_RIGHTDOWN
            } else {
                MOUSEEVENTF_RIGHTUP
            },
            time: 0,
            extra: 0,
        },
    };
    // SAFETY: `SendInput(count, inputs, size of one)` with one well-formed mouse input.
    let f: SendInput = unsafe { core::mem::transmute::<*const c_void, SendInput>(f) };
    unsafe { f(1, &input, core::mem::size_of::<Input>() as i32) == 1 }
}

/// One hook call's decision: counted, and on the test path the right mouse button follows it.
/// The button is only touched while the game's window is in front: a click sent now would land
/// on whatever window is. A button left held when the game went to the back is released the next
/// time the game is in front and no strafing is wanted.
pub fn apply(want: bool) {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if want {
        STRAFING.fetch_add(1, Ordering::Relaxed);
    }
    if NOW.swap(want, Ordering::Relaxed) != want {
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
    let hold = want && MOUSE.load(Ordering::Relaxed);
    if HELD.load(Ordering::Relaxed) == hold || viper_rt::win32::focused_window().is_none() {
        return;
    }
    // Only the call that changes the flag sends the click (hook calls run on several threads).
    if HELD
        .compare_exchange(!hold, hold, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        if hold {
            PRESSES.fetch_add(1, Ordering::Relaxed);
        }
        if !right_button(hold) {
            HELD.store(false, Ordering::Release);
        }
    }
}

/// Nothing asks for the aim any more (VR off, in a vehicle, the mod unloading): the button goes up.
pub fn stop() {
    apply(false);
    // Not in front: `apply` left the button alone. Let it go all the same when the mod is the
    // one holding it; the release lands on the window in front, which at worst opens its menu.
    if HELD.swap(false, Ordering::AcqRel) {
        right_button(false);
    }
}

/// The test path on or off (Ctrl+Numpad8).
pub fn set_mouse(on: bool) {
    MOUSE.store(on, Ordering::Relaxed);
}

pub fn mouse() -> bool {
    MOUSE.load(Ordering::Relaxed)
}

/// What the last hook call decided.
pub fn now() -> bool {
    NOW.load(Ordering::Relaxed)
}

/// For the log, and the counts start again.
pub fn describe() -> alloc::string::String {
    let calls = CALLS.swap(0, Ordering::Relaxed);
    let strafing = STRAFING.swap(0, Ordering::Relaxed);
    alloc::format!(
        "strafing in {strafing} of {calls} calls, {} changes, right mouse button pressed {} times",
        CHANGES.swap(0, Ordering::Relaxed),
        PRESSES.swap(0, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ahead_walks_as_the_game_does_and_the_rest_strafes() {
        // Ahead, and ahead to a side (W+A on a keyboard): the game's own walking.
        assert!(!wanted(false, 0.0, -1.0));
        assert!(!wanted(false, -0.7, -0.7));
        assert!(!wanted(false, 0.7, -0.7));
        // To a side, back, and back to a side.
        assert!(wanted(false, -1.0, 0.0));
        assert!(wanted(false, 1.0, 0.0));
        assert!(wanted(false, 0.0, 1.0));
        assert!(wanted(false, 0.7, 0.7));
        // No stick, or a broken value: nothing.
        assert!(!wanted(false, 0.0, 0.0));
        assert!(!wanted(true, 0.0, 0.0));
        assert!(!wanted(false, f32::NAN, 1.0));
    }

    #[test]
    fn the_switch_has_a_gap() {
        // 50 degrees from ahead: stays what it was.
        let (lr, ud) = (
            libm::sinf(50f32.to_radians()),
            -libm::cosf(50f32.to_radians()),
        );
        assert!(!wanted(false, lr, ud));
        assert!(wanted(true, lr, ud));
        // 30 degrees: ahead whatever it was; 70: strafing whatever it was.
        let (lr, ud) = (
            libm::sinf(30f32.to_radians()),
            -libm::cosf(30f32.to_radians()),
        );
        assert!(!wanted(true, lr, ud));
        let (lr, ud) = (
            -libm::sinf(70f32.to_radians()),
            -libm::cosf(70f32.to_radians()),
        );
        assert!(wanted(false, lr, ud));
        // A stick pushed a little: starts at 0.30, ends below 0.15.
        assert!(!wanted(false, 0.2, 0.0));
        assert!(wanted(true, 0.2, 0.0));
        assert!(!wanted(true, 0.1, 0.0));
    }

    #[test]
    fn the_input_is_the_size_windows_expects() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(core::mem::size_of::<Input>(), 40);
    }
}
