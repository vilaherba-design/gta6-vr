//! 0.9.271: something the game lets the player pick up lies near (a weapon somebody dropped), on
//! foot. The game asks for LB there, tapped (held, it is the weapon wheel), and the left grip is
//! not LB for it (`left_grip = false` in the host). Told this, the host (0.5.179) makes a short
//! press of that grip by a free hand a tap of LB. Anywhere else the tap would put the gun in the
//! hand away, so it is only told while there is something, and it is near enough for the
//! game to take it: 0.9.273 told of things up to 2.5 m off, and with a rifle in hand a tap 2 m from
//! the weapon put the rifle away (seen in the game).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viper::{EntityKind, Game, Result, Vec3};
use viper_rt::engine;

use crate::ride::GAME_FLYING;

/// The host is told by two flags that never go together otherwise: on foot (lib.rs puts that one),
/// and the aircraft's.
const GAME_PICKUP: u32 = GAME_FLYING;
/// What is looked at, from the player's middle (a metre up): more than the reach, so that the log
/// also has what was too far.
const LOOK_M: f32 = 2.5;
/// How far the game takes one from, along the ground. Not measured exactly: in the test of 0.9.273
/// the player was put 1.2 and 1.5 m from where the weapon was let fall and took it, and did not at
/// 1.5 (another time), 1.7 and more. Too much here puts the gun away; too little is one more step.
/// The log line below gives the distance to settle it.
const REACH_M: f32 = 1.3;
/// Up or down from the player's middle: the ground under the feet is 1 m, a kerb or a step more.
const REACH_UP_M: f32 = 1.5;
/// The distance is written down again when it has changed by this much.
const MOVED_M: f32 = 0.25;
/// What was seen longer ago than this does not count.
const FRESH_US: u64 = 500_000;

static SEEN_US: AtomicU64 = AtomicU64::new(0);
/// The model last written down, and how many were.
static LAST: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU32 = AtomicU32::new(0);
/// How far that one was (f32 bits; below zero: out of reach).
static LAST_FAR: AtomicU32 = AtomicU32::new(0);

/// The home thread, a few times a second.
pub fn tick(g: &Game<'_>) -> Result<()> {
    if !crate::settled::yes() {
        SEEN_US.store(0, Ordering::Relaxed);
        return Ok(());
    }
    let at = g.player()?.position()?;
    // One in reach goes before one that is not; then the nearer.
    let mut nearest: Option<(bool, f32, f32, u64)> = None;
    for e in g.entities_near(EntityKind::Object, at, LOOK_M)? {
        // SAFETY: a live object, of this very call.
        if !unsafe { engine::is_pickup(e.address()) } {
            continue;
        }
        let Ok(there) = e.position() else { continue };
        let (flat, up) = apart(at, there);
        let reached = in_reach(flat, up);
        if nearest.is_none_or(|(r, f, ..)| if r == reached { flat < f } else { reached }) {
            // SAFETY: the same live object.
            nearest = Some((reached, flat, up, unsafe { engine::model_of(e.address()) }));
        }
    }
    let Some((reached, flat, up, model)) = nearest else {
        SEEN_US.store(0, Ordering::Relaxed);
        LAST.store(0, Ordering::Relaxed);
        return Ok(());
    };
    let seen = if reached {
        viper_rt::sys::now_us().max(1)
    } else {
        0
    };
    SEEN_US.store(seen, Ordering::Relaxed);
    let last = f32::from_bits(LAST_FAR.load(Ordering::Relaxed));
    let moved = (flat - last.abs()).abs() >= MOVED_M || last.is_sign_positive() != reached;
    if (LAST.load(Ordering::Relaxed) != model || moved)
        && WRITTEN.fetch_add(1, Ordering::Relaxed) < 120
    {
        LAST.store(model, Ordering::Relaxed);
        let signed = if reached { flat } else { -flat };
        LAST_FAR.store(signed.to_bits(), Ordering::Relaxed);
        let what = if reached {
            "a tap of the left grip is LB"
        } else {
            "too far to take"
        };
        viper::log!("vr ground: {model:#018x} can be picked up, {flat:.2} m away along the ground, {up:+.2} m up: {what}");
    }
    Ok(())
}

/// From the player's middle to a thing: along the ground, and up (metres).
fn apart(me: Vec3, thing: Vec3) -> (f32, f32) {
    let (x, y) = (thing.x - me.x, thing.y - me.y);
    (libm::sqrtf(x * x + y * y), thing.z - me.z)
}

/// Would the game take it from here? (NaN: no.)
fn in_reach(flat: f32, up: f32) -> bool {
    flat <= REACH_M && up.abs() <= REACH_UP_M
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

    #[test]
    fn only_what_the_game_would_take_is_told() {
        let me = Vec3::new(10.0, -5.0, 1.0);
        let told = |x: f32, y: f32, z: f32| {
            let (flat, up) = apart(me, Vec3::new(10.0 + x, -5.0 + y, z));
            in_reach(flat, up)
        };
        // On the ground, at the distances of the test in the game.
        assert!(told(0.0, 1.2, 0.0));
        assert!(!told(0.0, 1.7, 0.0) && !told(-2.2, 0.0, 0.0));
        // Along the ground in both ways, not each on its own.
        assert!(!told(1.2, 1.2, 0.0));
        // On a table, and on another floor.
        assert!(told(0.5, 0.0, 1.0));
        assert!(!told(0.5, 0.0, -2.0) && !told(0.5, 0.0, 3.0));
        assert!(!told(f32::NAN, 0.0, 0.0));
    }
}
