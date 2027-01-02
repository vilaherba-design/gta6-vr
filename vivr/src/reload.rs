//! Reload by hand, VR style (no animation): the left hand takes a magazine from the belt (goes
//! well below the gun) and puts it in (comes back to where the magazine goes, under the gun);
//! then the clip is filled from the rounds carried ([`crate::twohand`] sees the gesture). Also
//! tells in the log what the game's own reload control and clip do, to learn which button the
//! game reloads with (dosmanos11: larp's "reload" key, Ctrl, is the pad's B, crouch here).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper::{controls, Flow, Game, Result};
use viper_rt::command::{self as raw, Args};
use viper_rt::engine;
use viper_rt::layout::game::{self as cmd, inventory as inv};

static ON: AtomicBool = AtomicBool::new(true);
/// The weapon last in the hand (hash; 0 none), its clip, and whether the game's control was down.
static LAST_W: AtomicU32 = AtomicU32::new(0);
static LAST_CLIP: AtomicU32 = AtomicU32::new(u32::MAX);
static PRESSED: AtomicBool = AtomicBool::new(false);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
/// Counts for the log: reloads by hand, by the game, presses of its control.
static BY_HAND: AtomicU32 = AtomicU32::new(0);
static BY_GAME: AtomicU32 = AtomicU32::new(0);
static PRESSES: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
/// The holds kept in the store were read (once per load).
static ADJUST_READ: AtomicBool = AtomicBool::new(false);
/// The two-hands test left the clip at 2 rounds once since it started (so the hand can fill it).
static TEST_EMPTIED: AtomicBool = AtomicBool::new(false);
/// When the weapon in the hand or its clip last changed (us).
static CHANGED_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// When a weapon was last seen in the player's hand (us; 0 never).
static ARMED_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Whether the player held a weapon in the last half second (the game's own word, not the
/// muzzle records near the hands: a rifle slung on the back passes near them, dosmanos12).
pub fn armed(now_us: u64) -> bool {
    let at = ARMED_US.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < 2_000_000
}

/// The weapon last seen in the player's hand (hash; 0 none).
pub fn weapon() -> u32 {
    LAST_W.load(Ordering::Relaxed)
}

/// The setting `reload_hand` (default on).
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Whether the hand reloads (`reload_hand`).
pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The game says "menu open" as well while its own scope is up (a sniper rifle aimed, 0.9.186):
/// told apart by what was there first, the aim or the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Menu {
    /// Runs in a row with a scoped rifle aimed.
    aimed: u8,
    said: bool,
    by_scope: bool,
    /// Runs in a row without the aim.
    idle: u8,
}

impl Menu {
    const NEW: Menu = Menu {
        aimed: 0,
        said: false,
        by_scope: false,
        idle: 0,
    };

    fn step(&mut self, said: bool, aiming: bool) -> bool {
        if said && !self.said {
            self.by_scope = self.aimed >= 4;
        }
        self.said = said;
        self.aimed = if aiming {
            self.aimed.saturating_add(1)
        } else {
            0
        };
        self.idle = if aiming {
            0
        } else {
            self.idle.saturating_add(1)
        };
        // The aim is long over and it still says so: the menu was opened from the scope.
        if self.idle >= 8 {
            self.by_scope = false;
        }
        said && !self.by_scope
    }
}

/// The game's clock standing still is a menu too (0.9.194): its big map was up for two minutes with
/// `MENU_OPEN_RVA` not 1, and the host made every B bullet time, so B did not close it. In play the
/// clock moves with every picture; in the weapon wheel it only goes slower.
#[derive(Clone, Copy, Debug)]
struct Still {
    clock: u32,
    since_us: u64,
    /// Runs in a row that read the same clock (one long picture is not a menu).
    runs: u8,
}

const STILL_US: u64 = 300_000;
const STILL_RUNS: u8 = 6;

impl Still {
    const NEW: Still = Still {
        clock: 0,
        since_us: 0,
        runs: 0,
    };

    fn step(&mut self, clock: u32, now_us: u64) -> bool {
        if self.since_us == 0 || clock != self.clock {
            *self = Still {
                clock,
                since_us: now_us.max(1),
                runs: 0,
            };
            return false;
        }
        self.runs = self.runs.saturating_add(1);
        self.runs >= STILL_RUNS && now_us.saturating_sub(self.since_us) >= STILL_US
    }
}

/// Starts the watch (once per load), ten times a second.
pub fn start(g: &Game<'_>) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::arsenal::start();
    g.every(20, |g| {
        crate::magazine::sounds();
        let down = controls::pressed(g, controls::RELOAD);
        if down && !CTRL_DOWN.swap(down, Ordering::Relaxed) {
            PRESSED.store(true, Ordering::Relaxed);
        }
        CTRL_DOWN.store(down, Ordering::Relaxed);
        Ok(Flow::Continue)
    });
    let mut menu = Menu::NEW;
    let mut still = Still::NEW;
    let mut by_clock = false;
    g.every(5, move |g| {
        // Here and not in VR's own timer: with VR off that one stops, and the host would go on with
        // the last word (the menu open).
        let said = menu.step(
            crate::synced::game_paused(),
            (crate::arsenal::has_scope(weapon()) || crate::tool::is_optic(viper_rt::sys::now_us()))
                && crate::aims_now(),
        );
        let stopped = still.step(crate::game_timer(), viper_rt::sys::now_us());
        crate::viewport::set_paused(said || stopped);
        if by_clock != (stopped && !said) {
            by_clock = !by_clock;
            viper::log!(
                "vr: the game's clock {}",
                if by_clock {
                    "stands still and it names no menu: taken for one (its map)"
                } else {
                    "goes on, or it names the menu itself"
                }
            );
        }
        crate::settled::tick(g);
        #[cfg(not(test))]
        crate::menulaser::tick();
        let _ = crate::throw::tick(g);
        let _ = crate::grab::tick(g);
        let _ = crate::strike::tick(g);
        let _ = crate::bump::tick(g);
        let _ = crate::horn::tick(g);
        let _ = crate::food::tick(g);
        Ok(Flow::Continue)
    });
    g.every(33, |_| {
        crate::gauges::listen();
        Ok(Flow::Continue)
    });
    g.every(100, |g| {
        let _ = step(g);
        let _ = crate::gauges::tick(g);
        Ok(Flow::Continue)
    });
    let mut inputs = crate::inputs::Watch::NEW;
    g.every(100, move |_| {
        inputs.tick(viper_rt::sys::now_us());
        Ok(Flow::Continue)
    });
    g.every(200, |g| {
        let _ = crate::ground::tick(g);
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
    crate::blade::look(hash);
    crate::tool::look(&me, hash, viper_rt::sys::now_us());
    // The holds learnt (agarre8): read from the mod's store, kept there as they are learnt;
    // (0.9.207) read again when another body is played, each with its own.
    if let Some(body) = crate::hands::to_load() {
        crate::pose::gh_forget();
        crate::fingers::grips_forget();
        let mut n = 0;
        for (k, v) in g.store().with_prefix(&crate::hands::key(body, "grip.")) {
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
        viper::log!("vr grip: {n} holds read from the store (body {body})");
        let mut m = 0;
        for (k, v) in g.store().with_prefix(&crate::hands::key(body, "fing.")) {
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
        crate::hands::loaded(body);
    }
    if !ADJUST_READ.swap(true, Ordering::Relaxed) {
        let mut a = 0;
        for (k, v) in g.store().with_prefix("adj.") {
            let hash = u32::from_str_radix(k.trim(), 16).ok();
            if let Some((h, v)) = hash.zip(crate::adjust::parse(&v)) {
                a += u32::from(crate::adjust::set(h, v));
            }
        }
        viper::log!("vr adjust: {a} weapons moved in the hand, read from the store");
    }
    let body = crate::hands::ready().unwrap_or(crate::hands::LUCIA);
    if let Some((h, q, t)) = crate::pose::gh_to_save() {
        let r = g.store().set(
            &alloc::format!("{}{h:08x}", crate::hands::key(body, "grip.")),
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
    crate::fingers::tell_put_back();
    crate::pose::tell_followers();
    crate::handback::tell();
    if let Some((h, q)) = crate::fingers::grip_to_save() {
        let mut s = alloc::string::String::new();
        for (i, v) in q.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&alloc::format!("{v:.4}"));
        }
        let r = g.store().set(
            &alloc::format!("{}{h:08x}", crate::hands::key(body, "fing.")),
            s,
        );
        viper::log!("vr grip: the fingers on {h:#010x} kept in the store ({r:?})");
    }
    if hash != 0 {
        ARMED_US.store(viper_rt::sys::now_us().max(1), Ordering::Relaxed);
    } else {
        // No weapon: at once (the time above only covers a late timer, agarre10).
        ARMED_US.store(0, Ordering::Relaxed);
    }
    let mut clip = if w.is_some() {
        me.clip_in_hand().unwrap_or(0)
    } else {
        0
    };
    if PRESSED.swap(false, Ordering::Relaxed) {
        PRESSES.fetch_add(1, Ordering::Relaxed);
        // (0.9.204) Barrels that tip are opened or shut.
        if crate::barrels::press(hash, viper_rt::sys::now_us()) {
            viper::log!("vr barrels: the reload control asks to open or shut {hash:#010x}");
        }
        // (0.9.187) Reloading by hand the button lets go of the magazine. Its rounds go back to
        // the ones carried; the one in the chamber stays.
        let mut did = "";
        if let Some(w) = w.filter(|w| {
            clip > 0
                && !crate::synced::game_paused()
                && me.ammo(*w).is_ok_and(|all| all > 1)
                && crate::magazine::can_eject(hash)
        }) {
            if clip > 1 {
                let _ = me.set_clip(w, 1);
                if me.clip_in_hand().unwrap_or(1) > 1 {
                    fill_copies(me.address(), hash, me.handle().ok(), Some(1));
                }
            }
            let now = me.clip_in_hand().unwrap_or(clip);
            if now <= 1 {
                crate::magazine::eject(hash);
                clip = now;
                did = "; its magazine let go of";
            }
        }
        viper::log!("vr reload: the game's reload control (INPUT_RELOAD) went down; weapon {hash:#010x}, clip {clip}{did}");
    }
    let (last_w, last) = (
        LAST_W.swap(hash, Ordering::Relaxed),
        LAST_CLIP.load(Ordering::Relaxed),
    );
    if last_w == hash && hash != 0 && last != u32::MAX && clip > last {
        BY_GAME.fetch_add(1, Ordering::Relaxed);
        crate::action::loaded_by_game();
        viper::log!("vr reload: the game filled the clip of {hash:#010x}: {last} -> {clip}");
    }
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
                // What has no magazine takes its rounds one by one.
                let one = crate::action::loose_on()
                    && crate::arsenal::of(hash)
                        .is_some_and(|a| a.load != crate::arsenal::Load::Magazine);
                let to = one.then_some(clip + wanted);
                let r = match to {
                    Some(n) => me.set_clip(w, n),
                    None => me.fill_clip(w),
                };
                let mut now = me.clip_in_hand().unwrap_or(clip);
                if now <= clip && fill_copies(me.address(), hash, me.handle().ok(), to) > 1 {
                    now = me.clip_in_hand().unwrap_or(clip);
                }
                if clip == 0 && now > 0 {
                    crate::action::loaded_empty(hash);
                }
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
    // The magazine that is seen in the hand (magazine.rs): learnt while nothing happens.
    let now_us = viper_rt::sys::now_us();
    if last_w != hash || last != clip {
        CHANGED_US.store(now_us, Ordering::Relaxed);
    }
    let calm = now_us
        .saturating_sub(CHANGED_US.load(Ordering::Relaxed))
        .min(crate::pose::since_shot_us(now_us).unwrap_or(u64::MAX));
    // (All its rounds, the clip's among them; not known: there are.)
    let spare = w
        .and_then(|w| me.ammo(w).ok())
        .map(|all| all.saturating_sub(clip));
    crate::magazine::look(hash, clip, spare, calm);
    LAST_CLIP.store(if hash == 0 { u32::MAX } else { clip }, Ordering::Relaxed);
    Ok(())
}

/// (0.9.174) The player can carry two of the same gun (found in the test game: the one in the hand
/// had 4 rounds, the one `fill_clip` finds had 5): fills the clip of each (or leaves `to` rounds
/// in it). Returns how many.
fn fill_copies(
    ped: usize,
    hash: u32,
    handle: Option<viper::ScriptHandle>,
    to: Option<u32>,
) -> usize {
    let Some(h) = handle.filter(|_| ped != 0) else {
        return 0;
    };
    // SAFETY: the player's ped, alive (it just gave its handle); the items are the inventory's
    // own and their key is copied before the command, which takes (Handle, WeaponRef*).
    unsafe {
        let inventory = engine::inventory(ped);
        if inventory == 0 {
            return 0;
        }
        let items = engine::find_items(inventory, hash);
        for &item in &items {
            let k0 = engine::rd::<u64>(item + inv::ITEM_KEY);
            let k1 = engine::rd::<u64>(item + inv::ITEM_KEY + 8);
            let key = [(k0 >> 32) as u32, k0 as u32, (k1 >> 32) as u32, k1 as u32];
            let mut a = Args::new();
            a.handle(h).ptr(key.as_ptr());
            if let Some(n) = to {
                // (Handle, WeaponRef*, i32), as in viper's `set_clip`.
                a.i32(n as i32);
                raw::call(&cmd::SET_AMMO_IN_CLIP, &a, 1);
            } else {
                raw::call(&cmd::FILL_CLIP, &a, 1);
            }
        }
        items.len()
    }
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
    ) + &crate::magazine::note()
        + &crate::action::note()
        + &crate::barrels::note()
        + &crate::offhand::note()
        + &crate::handback::note()
        + &crate::spread::note()
        + &crate::recoil::note()
        + &crate::lamps::note()
        + &crate::menulaser::note()
        + &crate::bodysize::note()
        + &crate::throw::note()
        + &crate::grab::note()
        + &crate::strike::note()
        + &crate::limp::note()
        + &crate::bump::note()
        + &crate::horn::note()
        + &crate::swim::note()
        + &crate::door::note()
        + &crate::guide::note()
        + &crate::gauges::note()
        + &crate::food::note()
        + &crate::gate::note()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_that_stands_still_is_a_menu() {
        let mut c = Still::NEW;
        // Play, and the slow clock of the weapon wheel (a picture every 22 ms).
        assert!((0..100u32).all(|i| !c.step(1000 + i * 8, u64::from(i + 1) * 22_000)));
        let (at, t0) = (1000 + 99 * 8, 100 * 22_000);
        // One picture that takes 0.8 s, and the clock goes on.
        assert!(!c.step(at, t0 + 800_000) && !c.step(at + 33, t0 + 822_000));
        // The map: known within half a second, and over with the first new time.
        let t1 = t0 + 822_000;
        let seen = (1..100u64).position(|i| c.step(at + 33, t1 + i * 22_000));
        assert!(seen.is_some_and(|i| (12..=15).contains(&i)), "{seen:?}");
        assert!(c.step(at + 33, t1 + 60_000_000) && !c.step(at + 34, t1 + 60_022_000));
    }

    #[test]
    fn the_games_own_scope_is_no_menu() {
        let mut m = Menu::NEW;
        assert!((0..9).all(|_| !m.step(false, true)));
        assert!(!m.step(true, true) && !m.step(true, false) && !m.step(false, false));
        // The menu opened from the scope: known once the aim is over.
        assert!(
            (0..9).all(|_| !m.step(false, true))
                && !m.step(true, true)
                && !(0..9).all(|_| !m.step(true, false))
        );
        assert!(!m.step(false, false));
        // The menu, opened with no aim; a trigger pulled in it changes nothing.
        assert!(m.step(true, false) && (0..9).all(|_| m.step(true, true)));
        assert!(!m.step(false, false));
    }
}
