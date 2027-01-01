//! Who is walked into staggers (`people_stagger`, being tested): a passer-by the player meets
//! faster than at a stroll is pushed away, as much as both were fast, and empty hands feel it. The
//! game only stops the two there. Whether they catch themselves or fall is the game's.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/bump.rs`: how near is touching, that the fastest they came together in the
//! last moments counts, from which speed on, how big the push is and where, and how long they are
//! left alone after it. Changes: rewritten for this mod; who a mission has is left alone, and who
//! sits in a vehicle; a hand that drags somebody does not stop it; the hook says when the player is on foot with nothing else going on.
//!
//! The hook ([`may`]) says whether it may be; [`tick`] (the home thread) does the rest.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::{EntityKind, Game, Result};
use viper_rt::engine;
use viper_rt::math::Vec3;

use crate::grab::Cell;
use crate::people::{self, Names, Who};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// How often it looks (us).
const LOOK_US: u64 = 33_000;
/// How near (m) they are kept in mind, and how near two bodies touch: between both own points, over
/// the ground. One on the next floor is no neighbour.
const AROUND: f32 = 3.0;
const TOUCH: f32 = 0.72;
const FLOOR: f32 = 0.9;
/// How fast they came together (m/s): from the first on it is a bump, from the second a hard one.
/// Before they touch the game slows both, so the fastest this long before counts, over at least the
/// second of them (us).
const LEAST: f32 = 1.5;
const HARD: f32 = 5.0;
const BEFORE_US: u64 = 400_000;
const OVER_US: u64 = 90_000;
/// The push of both (N s), and how much of it goes up.
const PUSHES: [f32; 2] = [45.0, 170.0];
const UP: f32 = 0.12;
/// It acts at the chest: this high over their own point, which is at the hips (m).
const CHEST: f32 = 0.35;
/// The same one is left alone for this long, and forgotten when out of reach for this long (us).
const RESTS_US: u64 = 1_500_000;
const GONE_US: u64 = 500_000;
/// Nobody moves further than this between two looks (m): one of them was put there.
const LEAPS: f32 = 1.0;
/// The hook's word counts for this long (us).
const FRESH_US: u64 = 250_000;
/// How many are kept in mind, and how many looks of each.
const MOST: usize = 8;
const KEEPS: usize = 13;

/// When the hook last said it may be, and whether the hands are empty.
static MAY_US: AtomicU64 = AtomicU64::new(0);
static EMPTY: AtomicBool = AtomicBool::new(false);

/// The hook: whether the player is on foot with nothing else going on, and with empty hands.
pub fn may(now_us: u64, yes: bool, empty: bool) {
    EMPTY.store(empty, Ordering::Relaxed);
    MAY_US.store(if yes { now_us } else { 0 }, Ordering::Release);
}

/// Somebody near: how far they were, and when they were last pushed (us, 0: not).
#[derive(Clone, Copy)]
struct Near {
    who: Who,
    gaps: [(u64, f32); KEEPS],
    n: usize,
    pushed: u64,
}

impl Near {
    const fn new(who: Who) -> Self {
        Self {
            who,
            gaps: [(0, 0.0); KEEPS],
            n: 0,
            pushed: 0,
        }
    }

    fn last(&self) -> Option<(u64, f32)> {
        self.n.checked_sub(1).map(|i| self.gaps[i])
    }

    /// `gap`: how far they are now. How fast they came, once they touch.
    fn step(&mut self, gap: f32, now: u64) -> Option<f32> {
        if self.last().is_some_and(|l| (l.1 - gap).abs() > LEAPS) {
            self.n = 0;
        }
        let old = self.gaps[..self.n]
            .iter()
            .take_while(|g| now.saturating_sub(g.0) > BEFORE_US)
            .count()
            .max((self.n + 1).saturating_sub(KEEPS));
        self.gaps.copy_within(old..self.n, 0);
        self.n -= old;
        self.gaps[self.n] = (now, gap);
        self.n += 1;
        if gap > TOUCH || self.pushed != 0 && now.saturating_sub(self.pushed) < RESTS_US {
            return None;
        }
        let g = &self.gaps[..self.n];
        let speed = g
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let b = g[i..].iter().find(|b| b.0.saturating_sub(a.0) >= OVER_US)?;
                Some((a.1 - b.1) * 1.0e6 / b.0.saturating_sub(a.0) as f32)
            })
            .fold(0.0, f32::max);
        (speed >= LEAST).then(|| {
            self.pushed = now;
            speed
        })
    }
}

/// How hard it was, 0 to 1.
fn hard(speed: f32) -> f32 {
    ((speed - LEAST) / (HARD - LEAST)).clamp(0.0, 1.0)
}

struct Store {
    looked_us: u64,
    near: Vec<Near>,
    names: Names,
}

static STORE: Cell<Store> = Cell::new(Store {
    looked_us: 0,
    near: Vec::new(),
    names: Names::NEW,
});
static BUMPS: AtomicU32 = AtomicU32::new(0);
static MOVED: AtomicU32 = AtomicU32::new(0);

/// Home thread, about once a frame.
pub fn tick(game: &Game<'_>) -> Result<()> {
    if !on() {
        return Ok(());
    }
    if !crate::settled::yes() {
        // (Who was near may be gone without a word.)
        STORE.with(|s| s.near.clear());
        return Ok(());
    }
    STORE.with(|s| step(game, s)).unwrap_or(Ok(()))
}

fn step(game: &Game<'_>, s: &mut Store) -> Result<()> {
    let now = viper_rt::sys::now_us();
    if now.saturating_sub(s.looked_us) < LOOK_US {
        return Ok(());
    }
    s.looked_us = now;
    let may = MAY_US.load(Ordering::Acquire);
    if may == 0 || now.saturating_sub(may) > FRESH_US {
        s.near.clear();
        return Ok(());
    }
    let me = game.player()?.entity().address();
    // SAFETY: the live player's ped.
    let here = unsafe { engine::position(me) };
    s.near
        .retain(|n| n.who.alive() && n.last().is_some_and(|l| now.saturating_sub(l.0) < GONE_US));
    for e in game.entities_near(EntityKind::Ped, here, AROUND)? {
        let who = Who {
            ptr: e.address(),
            slot: e.slot(),
        };
        if who.ptr == me || !who.alive() {
            continue;
        }
        // SAFETY: a live ped, on the home thread.
        let at = unsafe {
            let at = engine::position(who.ptr);
            if (at.z - here.z).abs() > FLOOR
                || !engine::is_ambient(who.ptr)
                || people::is_out(who.ptr)
                || engine::ped_vehicle(who.ptr).is_some()
                || !s.names.person(who.ptr)
            {
                continue;
            }
            at
        };
        let i = match s.near.iter().position(|n| n.who == who) {
            Some(i) => i,
            None if s.near.len() < MOST => {
                s.near.push(Near::new(who));
                s.near.len() - 1
            }
            None => continue,
        };
        let to = Vec3::new(at.x - here.x, at.y - here.y, 0.0);
        let gap = to.length();
        let Some(speed) = s.near[i].step(gap, now).filter(|_| gap > 0.05) else {
            continue;
        };
        // Who is held by the player is close all the time.
        // SAFETY: as above, the live player.
        if unsafe { crate::pedask::GRAPPLING.now(me, now) } == Some(true) {
            continue;
        }
        let much = PUSHES[0] + (PUSHES[1] - PUSHES[0]) * hard(speed);
        let give = Vec3::new(to.x / gap, to.y / gap, UP) * much;
        // SAFETY: as above.
        let pushed = unsafe { people::shove(who.ptr, at + Vec3::new(0.0, 0.0, CHEST), give) };
        if pushed {
            MOVED.fetch_add(1, Ordering::Relaxed);
            // (The host keeps a grip that closes in that moment from the game: not with a gun out.)
            if EMPTY.load(Ordering::Relaxed) {
                crate::strike::felt(now);
            }
        }
        if BUMPS.fetch_add(1, Ordering::Relaxed) < 20 {
            viper::log!(
                "vr bump: met somebody at {speed:.1} m/s, {gap:.2} m apart: {much:.0} N s, pushed {pushed}"
            );
        }
    }
    Ok(())
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | people_stagger {}: {} met, {} pushed",
        if on() { "on" } else { "off" },
        BUMPS.load(Ordering::Relaxed),
        MOVED.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 5_000_000;

    fn somebody() -> Near {
        Near::new(Who { ptr: 1, slot: 1 })
    }

    /// Both come together at `speed` until they are `stops` apart, then stand there.
    fn meets(near: &mut Near, t: u64, ms: u64, speed: f32, stops: f32) -> Vec<f32> {
        (0..2000 / ms)
            .filter_map(|i| {
                let gap = (2.5 - speed * (ms * i) as f32 / 1000.0).max(stops);
                near.step(gap, t + ms * 1000 * i)
            })
            .collect()
    }

    #[test]
    fn a_run_into_somebody_pushes_once_and_harder_than_a_walk() {
        for ms in [33, 50] {
            let [walk, run] = [2.0, 5.5].map(|v| meets(&mut somebody(), T, ms, v, 0.6));
            assert!(walk.len() == 1 && run.len() == 1, "{walk:?} {run:?}");
            assert!((walk[0] - 2.0).abs() < 0.1 && hard(walk[0]) < 0.2 && hard(run[0]) == 1.0);
        }
    }

    #[test]
    fn a_stroll_and_somebody_who_is_only_passed_are_left_alone() {
        assert!(meets(&mut somebody(), T, 33, 1.2, 0.6).is_empty());
        assert!(meets(&mut somebody(), T, 33, 4.0, 0.9).is_empty());
        // Put next to somebody: nobody came.
        let mut near = somebody();
        assert!(near.step(2.9, T).is_none());
        assert!(near.step(0.5, T + 33_000).is_none());
        assert!(near.step(0.5, T + 200_000).is_none());
    }

    #[test]
    fn the_same_one_is_pushed_again_later() {
        let mut near = somebody();
        assert_eq!(meets(&mut near, T, 33, 3.0, 0.6).len(), 1);
        assert_eq!(meets(&mut near, T + 4_000_000, 33, 3.0, 0.6).len(), 1);
    }
}
