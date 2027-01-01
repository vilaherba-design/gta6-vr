//! Lamps at the edges of the view do not go off and on by themselves (0.9.211, `steady_lamps`, off
//! by default: not seen in the game yet).
//!
//! Before it draws a light, the game asks whether something hides all of it, on a picture of what
//! is in front made by the processor, only 128 x 72 cells big. In a view as wide as a headset's a
//! cell is close to a degree, so a lamp near something at the edge can be taken for hidden in one
//! frame and not in the next. While VR has the view the answer is always "to be seen"; that the light is
//! in the view and near enough is asked elsewhere, before this, and goes on as it was. The price is the
//! lights that were rightly left out: they are drawn too.
//!
//! The place, its first instructions and the idea are from larp-vr v0.9.50 (GPL-3.0-or-later,
//! github.com/egaliTechnology/larp-vr, `hk_light_softocc_test` in
//! `crates/larp-gpu/src/vr/dual/stereo_hooks.rs`). Changed: written again for a detour that outlives
//! this DLL (relay.rs), it is only put in when the setting is on, and it now and then asks the game's own
//! function, to tell in the log how many lights this keeps. larp-vr puts it in before the game's threads
//! start; here, as this mod's other detours, it goes in with the game running: a thread that is in those
//! first 19 bytes at that very moment could close the game.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::relay::{Moved, Relay};

/// `bool visible(light)`, build 1.0.2.1 (read in larp-vr, see the top; not disassembled again here):
/// push rsi, rdi, rbx; sub rsp, 0x170; vmovdqa [rsp+0x160], xmm15.
const TEST_RVA: u32 = 0x0022_6BF0;
const TEST_CODE: [u8; 19] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x70, 0x01, 0x00, 0x00, 0xC5, 0x79, 0x7F, 0xBC, 0x24, 0x60,
    0x01, 0x00, 0x00,
];
static TEST: Relay = Relay::new(
    TEST_RVA,
    &TEST_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRLAMP1\0"),
);

/// One light in this many is asked of the game too, for the log.
const SAMPLE: u32 = 64;

static ON: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU32 = AtomicU32::new(0);
static SAMPLED: AtomicU32 = AtomicU32::new(0);
static HIDDEN: AtomicU32 = AtomicU32::new(0);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Logs what was counted since the last time, and counts anew (home thread: turned off, or VR off).
pub fn tell() {
    if ASKED.load(Ordering::Relaxed) == 0 {
        return;
    }
    viper::log!("vr lamps:{}", note().trim_start_matches(" |"));
    for n in [&ASKED, &SAMPLED, &HIDDEN] {
        n.store(0, Ordering::Relaxed);
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// What the game is told of a light: `game` is its own answer, asked only when it is needed.
fn answer(ours: bool, game: impl FnOnce() -> u8) -> u8 {
    if !ours {
        return game();
    }
    if ASKED.fetch_add(1, Ordering::Relaxed).is_multiple_of(SAMPLE) {
        SAMPLED.fetch_add(1, Ordering::Relaxed);
        if game() == 0 {
            HIDDEN.fetch_add(1, Ordering::Relaxed);
        }
    }
    1
}

unsafe extern "system" fn test_detour(light: usize) -> u8 {
    let original = TEST.original();
    if original == 0 {
        // (Never: the original is known before the detour is in.) As if nothing were in front.
        return 1;
    }
    let f: unsafe extern "system" fn(usize) -> u8 = core::mem::transmute(original);
    let ours = on() && (crate::spread::is_live() || crate::scene::live());
    // SAFETY: the game's own function with what the game gave it.
    answer(ours, || unsafe { f(light) })
}

/// Puts the detour in (home thread).
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn install() -> Result<&'static str, alloc::string::String> {
    TEST.install(test_detour as *const () as usize)
}

pub fn unload() {
    TEST.release();
}

/// For the log; nothing while it was never in.
pub fn note() -> alloc::string::String {
    if !TEST.installed() {
        return alloc::string::String::new();
    }
    alloc::format!(
        " | lamps (steady_lamps {}): {} asked, the game would hide {} of {} looked at",
        if on() { "on" } else { "off" },
        ASKED.load(Ordering::Relaxed),
        HIDDEN.load(Ordering::Relaxed),
        SAMPLED.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_are_the_games_own_affair_without_vr() {
        assert_eq!(answer(false, || 0), 0);
        assert_eq!(answer(false, || 1), 1);
        // With VR every one is seen, whatever the game would say, and it is asked now and then.
        let mut asked = 0;
        for _ in 0..SAMPLE * 3 {
            assert_eq!(
                answer(true, || {
                    asked += 1;
                    0
                }),
                1
            );
        }
        assert_eq!(asked, 3);
        assert_eq!(HIDDEN.load(Ordering::Relaxed), 3);
    }
}
