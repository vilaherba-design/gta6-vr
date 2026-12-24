//! The game's phone in the right hand (0.9.164).
//!
//! The game holds the phone with its own arm. With the arm on the controller the phone lay on its
//! side, on the wrong face of the hand: this mod keeps the hand's prop bone where a gun goes
//! (pose.rs), with or without a gun. While the phone is out, that bone and the fingers stay as the
//! game animates them, and the hand is turned so that the screen looks at the eyes and stands
//! upright; where the hand is stays the controller's.

use core::sync::atomic::{AtomicBool, Ordering};

use viper::Vec3;

use crate::pedask::Ask;

/// Whether a ped runs the phone's task: `(Handle ped, bool) -> bool` (true with the phone out and
/// false with it put away, tried in the game; push rsi, rdi; sub rsp, 0x38;
/// cmp dword [rcx+0x10], 0; mov rsi, rcx).
static PHONE: Ask = Ask::new(
    "the phone's command",
    0x04BD_18B0,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(1),
);

/// The setting `phone_face`.
static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Looks whether `ped` has the phone out.
///
/// # Safety
/// Inside the hook; `ped` is a live ped.
pub unsafe fn look(ped: usize, now_us: u64) {
    if ON.load(Ordering::Relaxed) {
        PHONE.look(ped, now_us);
    }
}

/// Whether the player has the phone out now.
pub fn out(now_us: u64) -> bool {
    PHONE.yes(now_us)
}

/// How far the fingers lean from straight up towards the left, the phone upright (radians).
const LEAN: f32 = 0.80;
/// How far the screen is turned from the palm, around the upright phone (radians).
const YAW: f32 = 0.55;

/// Where the right hand's fingers and thumb point for the phone's screen to look at the eyes,
/// `hand` being the hand seen from them (world axes, z up).
pub fn facing(hand: Vec3) -> Option<(Vec3, Vec3)> {
    let unit = |v: Vec3| {
        let l = v.length();
        (l.is_finite() && l > 1e-3).then(|| v * (1.0 / l))
    };
    let ahead = unit(hand)?;
    // To the right of someone looking at the hand. Straight up or down there is none.
    let right = unit(Vec3::new(ahead.y, -ahead.x, 0.0))?;
    let up = Vec3::new(
        right.y * ahead.z - right.z * ahead.y,
        right.z * ahead.x - right.x * ahead.z,
        right.x * ahead.y - right.y * ahead.x,
    );
    let right = right * libm::cosf(YAW) - ahead * libm::sinf(YAW);
    let (s, c) = (libm::sinf(LEAN), libm::cosf(LEAN));
    Some((up * c - right * s, right * c + up * s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palm_faces_the_eyes_wherever_the_hand_is() {
        for hand in [
            Vec3::new(0.1, 0.4, -0.2),
            Vec3::new(-0.3, -0.2, 0.1),
            Vec3::new(0.0, 0.5, 0.0),
        ] {
            let (f, t) = facing(hand).unwrap();
            let ahead = hand * (1.0 / hand.length());
            assert!((f.length() - 1.0).abs() < 1e-4 && (t.length() - 1.0).abs() < 1e-4);
            assert!(f.dot(t).abs() < 1e-4);
            assert!(f.z > 0.0 && t.z > 0.0);
            // The palm looks at the eyes but for the screen's own turn.
            let back = Vec3::new(
                f.y * t.z - f.z * t.y,
                f.z * t.x - f.x * t.z,
                f.x * t.y - f.y * t.x,
            );
            assert!((back.dot(ahead).abs() - libm::cosf(YAW)).abs() < 1e-3);
        }
        assert!(facing(Vec3::new(0.0, 0.0, 0.0)).is_none());
        assert!(facing(Vec3::new(0.0, 0.0, -0.5)).is_none());
    }
}
