//! Whether the hands may touch people and things now: the world goes on, and with the same player
//! for a while.
//!
//! Not in a menu, and not while a game is loaded: then people and things go without a word, and the
//! game shows somebody for a moment before it is ready. A blow in between can close the game, its
//! author found.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 93f728d),
//! `settled` in `crates/larp-hle/src/grab.rs` and `in_play` in `vehicle.rs` (the flags' addresses,
//! build 1.0.2.1, are larp's). Changes: rewritten for this mod; asked once by the timer and kept for
//! the others, and after a menu there is a moment more, for the hands to be drawn again (what one
//! holds stays in it).
//!
//! [`tick`] (the home thread) looks, [`yes`] is the answer.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper::Game;

use crate::grab::Cell;
use crate::memok::readable;
use crate::people::Who;

/// One byte each, 1 while it is so: the front end is up, and the game is paused by the player, by a
/// menu, by the system.
const STOPS: [usize; 4] = [0x0984_8C01, 0x0ABB_E2E0, 0x0ABB_E2E1, 0x0744_6278];

/// So long after somebody else is the player nobody is touched yet.
const SETTLES_US: u64 = 1_500_000;
/// And so long after the world goes on again.
const BACK_US: u64 = 120_000;

struct Gate {
    who: Option<Who>,
    who_us: u64,
    back_us: u64,
}

impl Gate {
    const NEW: Self = Self {
        who: None,
        who_us: 0,
        back_us: 0,
    };

    /// `who`: the player, if there is one. `goes`: the world goes on.
    fn step(&mut self, who: Option<Who>, goes: bool, now: u64) -> bool {
        if !goes {
            self.back_us = now;
        }
        if who != self.who {
            self.who = who;
            self.who_us = now;
        }
        goes && who.is_some()
            && now.saturating_sub(self.who_us) >= SETTLES_US
            && now.saturating_sub(self.back_us) >= BACK_US
    }
}

static GATE: Cell<Gate> = Cell::new(Gate::NEW);
static IS: AtomicBool = AtomicBool::new(false);
static SAID: AtomicU32 = AtomicU32::new(0);

/// Whether hands may touch the world.
pub fn yes() -> bool {
    IS.load(Ordering::Acquire)
}

/// Which of the game's own flags say that it does not go on (one bit each).
fn stops() -> u32 {
    let base = viper_rt::hooks::game_base();
    // (A flag that cannot be read says nothing.)
    STOPS.iter().enumerate().fold(0u32, |w, (i, rva)| {
        let at = base + rva;
        // SAFETY: the byte is checked readable first.
        let on = base != 0
            && readable(at, 1)
            && unsafe { core::ptr::read_volatile(at as *const u8) } != 0;
        w | u32::from(on) << i
    })
}

/// Whether the front end is up or the game is paused, looked up now (any thread).
pub fn stopped_now() -> bool {
    stops() != 0
}

/// Home thread, about once a frame, before those that ask.
pub fn tick(game: &Game<'_>) {
    let stops = stops();
    let who = game.player().ok().map(|p| Who {
        ptr: p.entity().address(),
        slot: p.entity().slot(),
    });
    let now = viper_rt::sys::now_us();
    let goes = stops == 0 && !crate::synced::game_paused();
    let is = GATE
        .with(|g| g.step(who.filter(|w| w.alive()), goes, now))
        .unwrap_or(false);
    if IS.swap(is, Ordering::AcqRel) != is && SAID.fetch_add(1, Ordering::Relaxed) < 20 {
        viper::log!(
            "vr hands: {} (stops {stops:#06b}, a player {})",
            if is {
                "may touch people and things"
            } else {
                "touch nothing for now"
            },
            who.is_some()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUCIA: Option<Who> = Some(Who {
        ptr: 0x10000,
        slot: 3,
    });
    const T: u64 = 50_000_000;

    #[test]
    fn a_new_player_is_waited_for() {
        let mut g = Gate::NEW;
        assert!(!g.step(LUCIA, true, T));
        assert!(!g.step(LUCIA, true, T + SETTLES_US - 1));
        assert!(g.step(LUCIA, true, T + SETTLES_US));
        // A game is loaded: nobody, then the same place in memory with another number.
        let t = T + 10_000_000;
        assert!(!g.step(None, true, t));
        let other = LUCIA.map(|w| Who {
            slot: w.slot + 256,
            ..w
        });
        assert!(!g.step(other, true, t + 100_000));
        assert!(!g.step(other, true, t + 1_000_000));
        assert!(g.step(other, true, t + 100_000 + SETTLES_US));
        // Nobody for one look is a new beginning too.
        assert!(!g.step(None, true, t + 5_000_000));
        assert!(!g.step(other, true, t + 5_010_000));
    }

    #[test]
    fn after_a_menu_it_goes_on_almost_at_once() {
        let mut g = Gate::NEW;
        g.step(LUCIA, true, T);
        let t = T + 2_000_000;
        assert!(g.step(LUCIA, true, t));
        assert!(!g.step(LUCIA, false, t + 10_000));
        assert!(!g.step(LUCIA, false, t + 9_000_000));
        assert!(!g.step(LUCIA, true, t + 9_010_000));
        assert!(g.step(LUCIA, true, t + 9_000_000 + BACK_US));
    }
}
