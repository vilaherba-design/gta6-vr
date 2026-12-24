//! 0.9.158 (`keep_screen`): scripts of the game switch every script camera off at certain places
//! (some just because the player looks at something), which took the screen from the VR camera
//! until this mod took it back: one to four frames of the camera behind the character, a flash.
//!
//! The game's function that does it is detoured (relay.rs): while the VR camera is live, the
//! script director is told nothing, and the per-frame update makes the VR camera the active one
//! again. A script that insists (more than [`MOST`] times in [`IN_US`]) gets its way: the timer
//! (lib.rs) then decides who has the screen, as before.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::relay::{Moved, Relay};

/// `void camBaseDirector::StopRendering(dir, u32 blend_ms, bool)`, build 1.0.2.1 (VIper's table,
/// `CAM_DIRECTOR_STOP_RENDERING`); its first 14 bytes: seven pushes, `sub rsp, 28h`, `test edx, edx`
/// (the jump that follows reads the flags, which the relay's jump back leaves alone).
const STOP_RVA: u32 = 0x018E_DFA0;
const STOP_CODE: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x85, 0xd2,
];
static STOP: Relay = Relay::new(
    STOP_RVA,
    &STOP_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSCRN1\0"),
);

/// The screen is kept (or taken back) at most this many times in this long (us).
const MOST: u32 = 3;
const IN_US: u64 = 1_000_000;

/// The VR camera is live and is to keep the screen.
static KEEP: AtomicBool = AtomicBool::new(false);
/// A stop was not passed on: the VR camera is to be made the active one again.
static OWED: AtomicBool = AtomicBool::new(false);
static SINCE_US: AtomicU64 = AtomicU64::new(0);
static N: AtomicU32 = AtomicU32::new(0);
static KEPT: AtomicU32 = AtomicU32::new(0);

/// Whether the screen may be kept once more: [`MOST`] times per [`IN_US`] since the first.
fn allowed(since: u64, n: u32, now_us: u64) -> (bool, u64, u32) {
    let (since, n) = if since == 0 || now_us.saturating_sub(since) > IN_US {
        (now_us.max(1), 1)
    } else {
        (since, n.saturating_add(1))
    };
    (n <= MOST, since, n)
}

/// Counts one more and says whether it may be.
pub fn may_keep(now_us: u64) -> bool {
    let (ok, since, n) = allowed(
        SINCE_US.load(Ordering::Relaxed),
        N.load(Ordering::Relaxed),
        now_us,
    );
    SINCE_US.store(since, Ordering::Relaxed);
    N.store(n, Ordering::Relaxed);
    if ok {
        KEPT.fetch_add(1, Ordering::Relaxed);
    }
    ok
}

extern "C" fn stop_detour(dir: usize, blend_ms: u32, flag: u8) {
    if KEEP.load(Ordering::Acquire)
        && dir != 0
        && dir == viper_rt::engine::cam_director()
        && may_keep(viper_rt::sys::now_us())
    {
        OWED.store(true, Ordering::Release);
        return;
    }
    let original = STOP.original();
    if original != 0 {
        // SAFETY: the relay's copy of the function's start, which goes on in the function itself.
        let f: extern "C" fn(usize, u32, u8) = unsafe { core::mem::transmute(original) };
        f(dir, blend_ms, flag);
    }
}

/// Puts the detour in (once; later calls only point it at this copy).
///
/// # Safety
/// From a script run, with the game's code as loaded (see [`Relay::install`]).
pub unsafe fn install() -> Result<&'static str, String> {
    STOP.install(stop_detour as *const () as usize)
}

/// The VR camera has the screen (`true`), or gives it up.
pub fn keep(on: bool) {
    KEEP.store(on, Ordering::Release);
    if !on {
        OWED.store(false, Ordering::Release);
    }
}

/// Whether the VR camera is owed being made active again (asked once per stop kept away).
pub fn owed() -> bool {
    OWED.swap(false, Ordering::AcqRel)
}

/// How many times the screen was kept or taken back.
pub fn kept() -> u32 {
    KEPT.load(Ordering::Relaxed)
}

/// This copy goes: the game's function as it was.
pub fn unload() {
    keep(false);
    STOP.release();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_insists_gets_the_screen() {
        let (mut since, mut n, mut ok) = (0, 0, true);
        for k in 0..3 {
            (ok, since, n) = allowed(since, n, 5 + k * 1000);
            assert!(ok);
        }
        (ok, since, n) = allowed(since, n, 9_000);
        assert!(!ok);
        // A second later, again.
        (ok, _, n) = allowed(since, n, 1_100_000);
        assert!(ok && n == 1);
    }
}
