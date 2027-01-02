//! Where the player is, for the icons: what the mod tells the host (VRG1), from which pad.rs also
//! decides what each controller button is.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use crate::shm::{
    game_paused, game_state, GAME_CHUTE, GAME_FLYING, GAME_IN_VEHICLE, GAME_ON_FOOT, GAME_PHONE,
    GAME_RB, GAME_USING,
};

/// What the player does, as far as it changes what the controllers' buttons are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// In a menu, with the phone out, or not known.
    #[default]
    Anywhere,
    OnFoot,
    /// In a vehicle.
    Driving,
    /// Where the right grip is the right shoulder: flying, swimming or in the radio's menu.
    Grips,
}

impl Place {
    pub(crate) const ALL: [Self; 4] = [Self::Anywhere, Self::OnFoot, Self::Driving, Self::Grips];
}

/// The mod's state is old when it made no call for this long (as pad.rs).
const STALE_MS: u64 = 300;

/// The place for the mod's `flags`, with the game's menu open or not, and the radio's.
fn place_of(flags: u32, paused: bool, radio: bool) -> Place {
    let told = |flag| flags & flag != 0;
    if paused || told(GAME_PHONE | GAME_USING | GAME_CHUTE) {
        Place::Anywhere
    } else if told(GAME_ON_FOOT) && told(GAME_RB) {
        Place::Grips
    } else if told(GAME_ON_FOOT) {
        // (With the vehicle's flag too: a hand lets go of something thrown. With the aircraft's:
        // something to pick up lies near.)
        Place::OnFoot
    } else if told(GAME_FLYING) {
        Place::Grips
    } else if told(GAME_IN_VEHICLE) && radio {
        Place::Grips
    } else if told(GAME_IN_VEHICLE) {
        Place::Driving
    } else {
        Place::Anywhere
    }
}

/// Where the player is now. Every icon on screen asks on each frame: a few words read, no lock.
pub(super) fn now() -> Place {
    static START: OnceLock<Instant> = OnceLock::new();
    static CALLS: AtomicU32 = AtomicU32::new(0);
    static CALLED_MS: AtomicU64 = AtomicU64::new(0);
    static LAST: AtomicU32 = AtomicU32::new(Place::Anywhere as u32);
    let Some(state) = game_state() else {
        // Written over all along: what it was a moment ago.
        let last = LAST.load(Ordering::Relaxed) as usize;
        return Place::ALL.get(last).copied().unwrap_or_default();
    };
    // (From 1 on: 0 is that the mod has never called.)
    let now = START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    if CALLS.swap(state.calls, Ordering::Relaxed) != state.calls {
        CALLED_MS.store(now, Ordering::Relaxed);
    }
    let called = CALLED_MS.load(Ordering::Relaxed);
    let place = if called != 0 && now.saturating_sub(called) < STALE_MS {
        place_of(state.flags, game_paused(), crate::pad::radio())
    } else {
        Place::Anywhere
    };
    LAST.store(place as u32, Ordering::Relaxed);
    place
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_is_what_the_mod_gives_the_buttons_for() {
        for (flags, place) in [
            (0, Place::Anywhere),
            (GAME_ON_FOOT, Place::OnFoot),
            (GAME_ON_FOOT | GAME_IN_VEHICLE, Place::OnFoot),
            (GAME_ON_FOOT | GAME_FLYING, Place::OnFoot),
            (GAME_ON_FOOT | GAME_RB, Place::Grips),
            (GAME_ON_FOOT | GAME_PHONE, Place::Anywhere),
            (GAME_ON_FOOT | GAME_USING | GAME_RB, Place::Anywhere),
            (GAME_ON_FOOT | GAME_CHUTE, Place::Anywhere),
            (GAME_IN_VEHICLE, Place::Driving),
            (GAME_IN_VEHICLE | GAME_FLYING, Place::Grips),
            (GAME_FLYING, Place::Grips),
        ] {
            assert_eq!(place_of(flags, false, false), place, "{flags:#x}");
            assert_eq!(
                place_of(flags, true, true),
                Place::Anywhere,
                "{flags:#x} paused"
            );
        }
        // The radio's menu: the grips go through the stations, and only in a vehicle.
        assert_eq!(place_of(GAME_IN_VEHICLE, false, true), Place::Grips);
        assert_eq!(place_of(GAME_ON_FOOT, false, true), Place::OnFoot);
    }
}
