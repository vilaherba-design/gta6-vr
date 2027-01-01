//! Who is knocked out, taken by hand (`hand_people`, being tested): an empty hand's grip closed on
//! somebody who lies there takes hold of that part of them, and the rest hangs from it or drags
//! along the ground. Let go of in a swing they fly a little. Both hands can hold one, or one each.
//! The button that lifts them to the shoulder, and searches them, is the game's as ever.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/limp.rs` and `people.rs`: that the game's own physics move the body, a push
//! each of its frames on the part held; how big that push is, what it learns of the weight, all its
//! numbers, and when somebody is lost. Changes: rewritten for this mod; they are taken as the grip
//! closes (no squeeze that searches, no lift from here, and nobody who stands); only who the street
//! has, not a mission's; a hand over them counts only below the player's hips; the hand's speed is
//! measured here.
//!
//! All of it runs from `grab::tick`, on the home thread, after the loose things and the doors.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper::{Game, Result};
use viper_rt::engine;
use viper_rt::math::Vec3;

use crate::people::{self, Body, Names, Who};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// How fast the way to the palm is made up for (1/s), but no more than this much of it in one
/// frame, and the most at the start and later (m/s).
///
/// The game moves bodies once a frame, and a hand that wants more than these at 20 frames a second
/// makes a whole person bounce (larp-vr chose them on a chain of weights, at 18 and 28 a second).
const SOON: f32 = 10.0;
const AT_MOST: f32 = 0.6;
const SLOW: f32 = 1.5;
const FAST: f32 = 7.0;
/// Over this long it gets from one to the other (s).
const EASES: f32 = 0.35;
/// What a part counts for (kg): a lifeless hand moves as if it weighed one. And of the weight that
/// hangs from it, along its pull and across.
const PART: f32 = 1.0;
const HANGS: f32 = 0.1;
const ACROSS: f32 = 0.05;
/// How soon the weight that hangs from it is learned (N for each m in a second, and for no more
/// than so many m), and the most a hand pulls with (N): enough for a whole person.
const LEARNS: f32 = 500.0;
const LEARNS_OF: f32 = 0.5;
const STRONG: f32 = 1300.0;
/// This far behind the palm (m) for this long, the hand has lost them.
const FAR: f32 = 1.1;
const LOST_US: u64 = 700_000;
/// The hand may be this far from the part's own point (m).
const ON_PART: f32 = 0.12;
/// Steps shorter than this are none, longer ones count as this (s).
const DT: [f32; 2] = [0.002, 0.05];
/// How soon the hand's measured speed follows (s).
const HAND_IN: f32 = 0.04;

/// Let go of at least this fast (m/s) they fly, with this much of the hand's speed, at most that.
const SWING: f32 = 1.8;
const THROWN: f32 = 0.6;
const MOST: f32 = 6.0;

/// The palm is at least this far below the player's own point, which is at the hips (m): a hand that
/// hangs by who stands beside a body is not on it.
const LOW: f32 = 0.12;
/// How often who lies there is looked for.
const LOOK_US: u64 = 100_000;
/// Who was just let go of gets no ring of light for this long.
const QUIET_US: u64 = 800_000;

const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);

fn cap(v: Vec3, most: f32) -> Vec3 {
    let l = v.length();
    if l > most {
        v * (most / l)
    } else {
        v
    }
}

/// The push (N s) for this frame, and the load learned so far (N). `way`: from the part to the palm;
/// `speed`: the part's; `hand`: the hand's; `held`: for how long (s).
fn push(way: Vec3, speed: Vec3, hand: Vec3, load: Vec3, held: f32, dt: f32) -> (Vec3, Vec3) {
    let most = SLOW + (FAST - SLOW) * (held / EASES).min(1.0);
    let wants = cap(way * SOON.min(AT_MOST / dt) + hand, most);
    let load = cap(load + cap(way, LEARNS_OF) * (LEARNS * dt), STRONG);
    let weight = load.length();
    let kg = weight / 9.81;
    let more = wants - speed;
    let along = if weight > 1.0e-3 {
        let u = load * (1.0 / weight);
        u * u.dot(more)
    } else {
        ZERO
    };
    let force = along * (PART + HANGS * kg) + (more - along) * (PART + ACROSS * kg);
    (cap(load + force * (1.0 / dt), STRONG) * dt, load)
}

/// How somebody let go of flies on.
fn thrown(hand: Vec3) -> Option<Vec3> {
    let s = hand.length();
    (s.is_finite() && s >= SWING).then(|| hand * ((s * THROWN).min(MOST) / s))
}

/// One hand's hold of somebody.
#[derive(Clone, Copy)]
struct Hold {
    who: Who,
    since_us: u64,
    /// The part, and where on it (along its axes) the hand has it.
    part: u32,
    on: Vec3,
    /// When it last moved, where that place was then, and the palm.
    was: Option<(u64, Vec3, Vec3)>,
    /// The hand's speed.
    hand: Vec3,
    load: Vec3,
    near_us: u64,
}

impl Hold {
    /// Takes hold of the part nearest to `at`, a point on them.
    ///
    /// # Safety
    /// A live ped, on the home thread.
    unsafe fn new(who: Who, at: Vec3, now: u64) -> Option<Self> {
        people::go_limp(who.ptr)?;
        let (part, _) = people::nearest_part(who.ptr, at)?;
        let (place, axes) = people::part(who.ptr, part)?;
        let off = cap(at - place, ON_PART);
        let [x, y, z] = axes.map(|a| a.dot(off));
        Some(Self {
            who,
            since_us: now,
            part,
            on: Vec3::new(x, y, z),
            was: None,
            hand: ZERO,
            load: ZERO,
            near_us: now,
        })
    }

    /// Once a frame. How far behind the palm they are, or why they are lost.
    ///
    /// # Safety
    /// As [`Hold::new`].
    unsafe fn step(
        &mut self,
        palm: Vec3,
        now: u64,
    ) -> core::result::Result<Option<f32>, &'static str> {
        let lost = now.saturating_sub(self.near_us) > LOST_US;
        // The game may have them come to rest in its own way for a moment.
        let Some(only_now) = people::go_limp(self.who.ptr) else {
            self.was = None;
            return if lost { Err("not limp") } else { Ok(None) };
        };
        let (place, axes) = people::part(self.who.ptr, self.part).ok_or("no such part")?;
        let at = place + axes[0] * self.on.x + axes[1] * self.on.y + axes[2] * self.on.z;
        let Some((when, at_was, palm_was)) = self.was.filter(|_| !only_now) else {
            self.was = Some((now, at, palm));
            return Ok(None);
        };
        let dt = now.saturating_sub(when) as f32 / 1.0e6;
        if dt < DT[0] {
            return Ok(None);
        }
        self.was = Some((now, at, palm));
        // (What it did over the whole time; the push is for the next frame, no longer than that.)
        let speed = (at - at_was) * (1.0 / dt);
        let hand = cap((palm - palm_was) * (1.0 / dt), FAST);
        self.hand = self.hand + (hand - self.hand) * (dt / (dt + HAND_IN));
        let dt = dt.min(DT[1]);
        let way = palm - at;
        let far = way.length();
        if far < FAR {
            self.near_us = now;
        }
        if !far.is_finite() || lost {
            return Err("too far away");
        }
        let held = now.saturating_sub(self.since_us) as f32 / 1.0e6;
        let (give, load) = push(way, speed, self.hand, self.load, held, dt);
        self.load = load;
        if !people::push_part(self.who.ptr, self.part, at, give) {
            return Err("no push");
        }
        Ok(Some(far))
    }
}

pub struct Hands {
    hold: [Option<Hold>; 2],
    near: [bool; 2],
    names: Names,
    around: Vec<Body>,
    looked_us: u64,
    /// When each hand last had somebody.
    had_us: [u64; 2],
}

static TAKEN: AtomicU32 = AtomicU32::new(0);
static FLOWN: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);
/// How far behind the hands they were: the sum (mm) and how many frames, and the most (mm).
static BEHIND: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

impl Hands {
    pub const NEW: Self = Self {
        hold: [None; 2],
        near: [false; 2],
        names: Names::NEW,
        around: Vec::new(),
        looked_us: 0,
        had_us: [0; 2],
    };

    /// That hand has somebody.
    pub fn holds(&self, k: usize) -> bool {
        self.hold[k].is_some()
    }

    /// Nothing stays in the hands.
    pub fn drop_all(&mut self) {
        self.hold = [None; 2];
        self.near = [false; 2];
    }

    /// A hand, once a frame. `palm`: where it is, if it is free for this; `closed`, `pressed`: its
    /// grip; `swung`: how fast it went as that last opened. Whether somebody is in reach of it, and
    /// whether it has them.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        game: &Game<'_>,
        k: usize,
        now: u64,
        me: usize,
        palm: Option<Vec3>,
        (closed, pressed): (bool, bool),
        swung: Vec3,
    ) -> Result<(bool, bool)> {
        if let Some(mut hold) = self.hold[k] {
            self.near[k] = false;
            self.had_us[k] = now;
            // SAFETY: asked only of a live ped, on the home thread.
            let lies = hold.who.alive() && unsafe { people::is_out(hold.who.ptr) };
            match palm.filter(|_| on() && lies) {
                Some(palm) if closed => {
                    // SAFETY: as above.
                    match unsafe { hold.step(palm, now) } {
                        Ok(far) => {
                            if let Some(far) = far {
                                let mm = (far * 1000.0) as u32;
                                BEHIND[0].fetch_add(mm, Ordering::Relaxed);
                                BEHIND[1].fetch_add(1, Ordering::Relaxed);
                                BEHIND[2].fetch_max(mm, Ordering::Relaxed);
                            }
                            self.hold[k] = Some(hold);
                        }
                        Err(why) => {
                            self.hold[k] = None;
                            if LOST.fetch_add(1, Ordering::Relaxed) < 20 {
                                viper::log!("vr limp: hand {k} lost them: {why}");
                            }
                        }
                    }
                }
                free => {
                    self.hold[k] = None;
                    let flies = free.and(thrown(swung));
                    if let Some(v) = flies {
                        FLOWN.fetch_add(1, Ordering::Relaxed);
                        // SAFETY: as above.
                        unsafe { engine::set_velocity(hold.who.ptr, v) };
                    }
                    if TAKEN.load(Ordering::Relaxed) <= 20 {
                        viper::log!(
                            "vr limp: hand {k} lets go of them (still out {lies}), at {:.1} m/s, a load of {:.0} N",
                            flies.map_or(0.0, |v| v.length()),
                            hold.load.length()
                        );
                    }
                }
            }
            return Ok((false, self.hold[k].is_some()));
        }
        let Some(palm) = palm.filter(|_| on()) else {
            self.near[k] = false;
            return Ok((false, false));
        };
        // SAFETY: the live player's ped.
        let hips = unsafe { engine::position(me) };
        let other = self.hold[1 - k].map(|h| h.who);
        if other.is_none() && palm.z > hips.z - LOW {
            self.near[k] = false;
            return Ok((false, false));
        }
        if pressed || now.saturating_sub(self.looked_us) >= LOOK_US {
            self.looked_us = now;
            self.names
                .around(game, me, other.as_slice(), &mut self.around)?;
        }
        let mut best: Option<(f32, Vec3, Who, bool)> = None;
        for b in self.around.iter().filter(|b| b.lies && b.who.alive()) {
            if let Some((far, at)) = b.hold(palm) {
                if best.is_none_or(|x| far < x.0) {
                    best = Some((far, at, b.who, b.story));
                }
            }
        }
        let Some((far, at, who, _)) = best.filter(|b| !b.3) else {
            if pressed && best.is_some() && REFUSED.fetch_add(1, Ordering::Relaxed) < 6 {
                viper::log!("vr limp: hand {k} on somebody a mission has: let be");
            }
            self.near[k] = false;
            return Ok((false, false));
        };
        self.near[k] = !closed;
        if !closed && now.saturating_sub(self.had_us[k]) > QUIET_US {
            crate::guide::set_near(k, Some(at), now);
        }
        if pressed {
            // SAFETY: a live ped, on the home thread.
            self.hold[k] = unsafe { Hold::new(who, at, now) };
            let n = TAKEN.fetch_add(1, Ordering::Relaxed);
            if n < 20 {
                viper::log!(
                    "vr limp: hand {k} takes somebody, {far:.2} m from the palm: part {:?}",
                    self.hold[k].map(|h| h.part)
                );
            }
        }
        Ok((self.near[k], self.hold[k].is_some()))
    }
}

/// For the log.
pub fn note() -> String {
    let [sum, n, most] = [0, 1, 2].map(|i| BEHIND[i].load(Ordering::Relaxed));
    alloc::format!(
        " | hand_people {}: {} taken, {} let go in a swing, {} lost, {:.2} m behind the hand on average and {:.2} at most ({n} frames)",
        if on() { "on" } else { "off" },
        TAKEN.load(Ordering::Relaxed),
        FLOWN.load(Ordering::Relaxed),
        LOST.load(Ordering::Relaxed),
        sum as f32 / 1000.0 / n.max(1) as f32,
        most as f32 / 1000.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A weight that lies on the ground, on the push alone: how far over the palm it goes, and where
    /// it ends.
    fn hangs(kg: f32, dt: f32) -> (f32, f32) {
        let (mut at, mut v, mut load) = (0.0f32, 0.0f32, ZERO);
        let (mut worst, mut last) = (0.0f32, 0.0f32);
        for i in 0..(9.0 / dt) as usize {
            let up = |z: f32| Vec3::new(0.0, 0.0, z);
            let (give, l) = push(up(0.7 - at), up(v), ZERO, load, i as f32 * dt, dt);
            load = l;
            let was = at;
            v += give.z / kg - 9.81 * dt;
            at = (at + v * dt).max(0.0);
            v = (at - was) / dt;
            worst = worst.max(at - 0.7);
            last = at;
        }
        (worst, last)
    }

    #[test]
    fn a_weight_comes_to_the_palm_and_hangs_there() {
        for dt in [1.0 / 60.0, 1.0 / 28.0, 1.0 / 18.0] {
            for kg in [4.0, 20.0, 60.0, 80.0] {
                let (over, at) = hangs(kg, dt);
                assert!(
                    over < 0.3 && (at - 0.7).abs() < 0.1,
                    "{kg} kg, {dt} s: {over} over, at {at}"
                );
            }
        }
    }

    #[test]
    fn a_light_part_does_not_jump_to_and_fro() {
        for (dt, load) in [(1.0 / 28.0, 0.0), (1.0 / 18.0, 0.0), (1.0 / 18.0, 700.0)] {
            let (kg, mut at, mut v) = (if load > 0.0 { 3.0 } else { 0.7 }, 0.1f32, 0.0f32);
            for i in 0..60 {
                let x = |x: f32| Vec3::new(x, 0.0, 0.0);
                let (give, _) = push(x(-at), x(v), ZERO, Vec3::new(0.0, 0.0, load), 1.0, dt);
                v += give.x / kg;
                at += v * dt;
                assert!(at.abs() < 0.11, "{dt} s, {load} N: at {at} after {i}");
            }
            assert!(at.abs() < 0.01, "{dt} s, {load} N: still at {at}");
        }
    }

    #[test]
    fn a_push_has_a_limit_and_a_throw_too() {
        let far = Vec3::new(5.0, 0.0, 0.0);
        let (give, load) = push(far, ZERO, ZERO, ZERO, 1.0, 0.02);
        assert!(give.length() <= STRONG * 0.02 + 0.01 && load.length() <= STRONG);
        // The most a frame can give is less than what a push may be (people.rs).
        assert!(STRONG * DT[1] < 400.0);
        assert!(thrown(Vec3::new(0.5, 0.0, 0.2)).is_none());
        assert!(thrown(far * 4.0).unwrap().length() <= MOST + 0.01);
        assert!(thrown(Vec3::new(f32::NAN, 0.0, 0.0)).is_none());
    }
}
