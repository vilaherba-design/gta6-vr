//! Reload by hand, VR style (no animation): the left hand takes a magazine from the belt (goes
//! well below the gun) and puts it in (comes back to where the magazine goes, under the gun);
//! then the clip is filled from the rounds carried ([`crate::twohand`] sees the gesture). Also
//! tells in the log what the game's own reload control and clip do, to learn which button the
//! game reloads with (dosmanos11: larp's "reload" key, Ctrl, is the pad's B, crouch here).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper::{controls, Flow, Game, Result};

static ON: AtomicBool = AtomicBool::new(true);
/// The weapon last in the hand (hash; 0 none), its clip, and whether the game's control was down.
static LAST_W: AtomicU32 = AtomicU32::new(0);
static LAST_CLIP: AtomicU32 = AtomicU32::new(u32::MAX);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
/// Counts for the log: reloads by hand, by the game, presses of its control.
static BY_HAND: AtomicU32 = AtomicU32::new(0);
static BY_GAME: AtomicU32 = AtomicU32::new(0);
static PRESSES: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
/// The holds kept in the store were read (once per load).
static GRIPS_READ: AtomicBool = AtomicBool::new(false);
/// The two-hands test left the clip at 2 rounds once since it started (so the hand can fill it).
static TEST_EMPTIED: AtomicBool = AtomicBool::new(false);
/// When a weapon was last seen in the player's hand (us; 0 never).
static ARMED_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Whether the player held a weapon in the last half second (the game's own word, not the
/// muzzle records near the hands: a rifle slung on the back passes near them, dosmanos12).
pub fn armed(now_us: u64) -> bool {
    let at = ARMED_US.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < 2_000_000
}

/// The setting `reload_hand` (default on).
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Starts the watch (once per load), ten times a second.
pub fn start(g: &Game<'_>) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    g.every(100, |g| {
        let _ = step(g);
        Ok(Flow::Continue)
    });
}

fn step(g: &Game<'_>) -> Result<()> {
    let me = g.player()?;
    let w = me.weapon_in_hand()?.filter(|w| {
        w.hash() != viper::weapons::HANDS.hash() && w.hash() != viper::weapons::UNARMED.hash()
    });
    let hash = w.map_or(0, |w| w.hash());
    crate::pose::set_weapon(hash);
    // The holds learnt (agarre8): read once from the mod's store, kept there as they are learnt.
    if !GRIPS_READ.swap(true, Ordering::Relaxed) {
        let mut n = 0;
        for (k, v) in g.store().with_prefix("grip.") {
            let Ok(h) = u32::from_str_radix(k.trim(), 16) else {
                continue;
            };
            let f: alloc::vec::Vec<f32> = v
                .split(',')
                .filter_map(|x| x.trim().parse::<f32>().ok())
                .collect();
            if f.len() == 7 && crate::pose::gh_load(h, [f[0], f[1], f[2], f[3]], [f[4], f[5], f[6]])
            {
                n += 1;
            }
        }
        viper::log!("vr grip: {n} holds read from the store");
        let mut m = 0;
        for (k, v) in g.store().with_prefix("fing.") {
            let Ok(h) = u32::from_str_radix(k.trim(), 16) else {
                continue;
            };
            let f: alloc::vec::Vec<f32> = v
                .split(',')
                .filter_map(|x| x.trim().parse::<f32>().ok())
                .collect();
            if crate::fingers::grip_load(h, &f) {
                m += 1;
            }
        }
        viper::log!("vr grip: {m} guns' fingers read from the store");
    }
    if let Some((h, q, t)) = crate::pose::gh_to_save() {
        let r = g.store().set(
            &alloc::format!("grip.{h:08x}"),
            alloc::format!(
                "{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5}",
                q[0],
                q[1],
                q[2],
                q[3],
                t[0],
                t[1],
                t[2]
            ),
        );
        viper::log!("vr grip: the hold of {h:#010x} kept in the store ({r:?})");
    }
    if let Some((h, q)) = crate::fingers::grip_to_save() {
        let mut s = alloc::string::String::new();
        for (i, v) in q.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&alloc::format!("{v:.4}"));
        }
        let r = g.store().set(&alloc::format!("fing.{h:08x}"), s);
        viper::log!("vr grip: the fingers on {h:#010x} kept in the store ({r:?})");
    }
    if hash != 0 {
        ARMED_US.store(viper_rt::sys::now_us().max(1), Ordering::Relaxed);
    } else {
        // No weapon: at once (the time above only covers a late timer, agarre10).
        ARMED_US.store(0, Ordering::Relaxed);
    }
    let clip = if w.is_some() {
        me.clip_in_hand().unwrap_or(0)
    } else {
        0
    };
    let down = controls::pressed(g, controls::RELOAD);
    if down && !CTRL_DOWN.swap(true, Ordering::Relaxed) {
        PRESSES.fetch_add(1, Ordering::Relaxed);
        viper::log!("vr reload: the game's reload control (INPUT_RELOAD) went down; weapon {hash:#010x}, clip {clip}");
    } else if !down {
        CTRL_DOWN.store(false, Ordering::Relaxed);
    }
    let (last_w, last) = (
        LAST_W.swap(hash, Ordering::Relaxed),
        LAST_CLIP.load(Ordering::Relaxed),
    );
    if last_w == hash && hash != 0 && last != u32::MAX && clip > last {
        BY_GAME.fetch_add(1, Ordering::Relaxed);
        viper::log!("vr reload: the game filled the clip of {hash:#010x}: {last} -> {clip}");
    }
    let mut clip = clip;
    if crate::twohand::mode() != crate::twohand::TEST {
        TEST_EMPTIED.store(false, Ordering::Relaxed);
    } else if let Some(w) = w.filter(|_| clip > 2 && !TEST_EMPTIED.swap(true, Ordering::Relaxed)) {
        let r = me.set_clip(w, 2);
        let now = me.clip_in_hand().unwrap_or(clip);
        viper::log!("vr reload: the test left 2 rounds in the clip of {hash:#010x}: {clip} -> {now} ({r:?})");
        clip = now;
    }
    let wanted = crate::twohand::take_reloads();
    if wanted > 0 {
        match w {
            Some(w) if ON.load(Ordering::Relaxed) => {
                let r = me.fill_clip(w);
                let now = me.clip_in_hand().unwrap_or(clip);
                BY_HAND.fetch_add(1, Ordering::Relaxed);
                viper::log!(
                    "vr reload: by hand ({}): clip of {hash:#010x} {clip} -> {now} ({r:?}){}",
                    BY_HAND.load(Ordering::Relaxed),
                    crate::twohand::reload_note()
                );
                clip = now;
            }
            _ => viper::log!(
                "vr reload: the hand put a magazine in, but {}",
                if w.is_none() {
                    "no gun is in the hand"
                } else {
                    "reload_hand is off"
                }
            ),
        }
    }
    LAST_CLIP.store(if hash == 0 { u32::MAX } else { clip }, Ordering::Relaxed);
    Ok(())
}

/// For the log.
pub fn note() -> alloc::string::String {
    alloc::format!(
        " | reloads (reload_hand {}): by hand {}, by the game {}, its control pressed {} times",
        if ON.load(Ordering::Relaxed) {
            "on"
        } else {
            "off"
        },
        BY_HAND.load(Ordering::Relaxed),
        BY_GAME.load(Ordering::Relaxed),
        PRESSES.load(Ordering::Relaxed)
    )
}
