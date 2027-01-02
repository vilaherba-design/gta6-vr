//! 0.9.271: something the game lets the player pick up lies near (a weapon somebody dropped), on
//! foot. The game asks for LB there, tapped (held, it is the weapon wheel), and the left grip is
//! not LB for it (`left_grip = false` in the host). Told this, the host (0.5.179) makes a short
//! press of that grip by a free hand a tap of LB. Anywhere else the tap would put the gun in the
//! hand away, so it is only told while there is something.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viper::{EntityKind, Game, Result};
use viper_rt::engine;

use crate::ride::GAME_FLYING;

/// The host is told by two flags that never go together otherwise: on foot (lib.rs puts that one),
/// and the aircraft's.
const GAME_PICKUP: u32 = GAME_FLYING;
/// From the player's middle (a metre up). How near the game itself asks is not measured yet: the log
/// line below says how far the thing was.
const NEAR_M: f32 = 2.5;
/// What was seen longer ago than this does not count.
const FRESH_US: u64 = 500_000;

static SEEN_US: AtomicU64 = AtomicU64::new(0);
/// The model last written down, and how many were.
static LAST: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU32 = AtomicU32::new(0);

/// The home thread, a few times a second.
pub fn tick(g: &Game<'_>) -> Result<()> {
    if !crate::settled::yes() {
        SEEN_US.store(0, Ordering::Relaxed);
        return Ok(());
    }
    let at = g.player()?.position()?;
    let found = g
        .entities_near(EntityKind::Object, at, NEAR_M)?
        .into_iter()
        // SAFETY: a live object, of this very call.
        .find(|e| unsafe { engine::is_pickup(e.address()) });
    let Some(e) = found else {
        SEEN_US.store(0, Ordering::Relaxed);
        LAST.store(0, Ordering::Relaxed);
        return Ok(());
    };
    SEEN_US.store(viper_rt::sys::now_us().max(1), Ordering::Relaxed);
    // SAFETY: the same live object.
    let model = unsafe { engine::model_of(e.address()) };
    if LAST.swap(model, Ordering::Relaxed) != model && WRITTEN.fetch_add(1, Ordering::Relaxed) < 40
    {
        let far = e.position()?.distance(at);
        viper::log!("vr ground: {model:#018x} can be picked up, {far:.2} m away: a tap of the left grip is LB");
    }
    Ok(())
}

fn near(seen_us: u64, now_us: u64) -> bool {
    seen_us != 0 && now_us.saturating_sub(seen_us) < FRESH_US
}

/// The VRG1 flag, for a player on foot.
pub fn flags(now_us: u64) -> u32 {
    if near(SEEN_US.load(Ordering::Relaxed), now_us) {
        GAME_PICKUP
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_seen_counts_for_a_moment() {
        assert!(!near(0, 100));
        assert!(near(1_000_000, 1_000_000));
        assert!(near(1_000_000, 1_499_999));
        assert!(!near(1_000_000, 1_500_000));
    }
}
