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
//! measured here; time is the game's own clock's; who does not move yet, or hangs
//! there and is heavy, is learnt sooner.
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
/// Once they hang still, the more they weigh so far, the sooner (for each kg): without it the last of a heavy one's weight took
/// many seconds to learn, and they hung 15 cm under the hand (0.9.234, in the game).
const LEARNS_KG: f32 = 0.10;
/// While they do not move (m/s) and the palm is away (m), three times as soon: a whole person is off the
/// ground in half the time (0.9.234; in the game they were 0.22 m behind over the first 4 s).
const LEARNS_STILL: f32 = 1500.0;
const STILL: f32 = 0.1;
const AWAY: f32 = 0.15;
/// From here on they should hang at the palm (s), for the log.
const LIFTED: f32 = 1.5;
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

/// Let go of where a loose thing would fly at least this fast (m/s; grab.rs, `flight`) they fly, with
/// this much of that, at most so fast.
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
    let learns = if speed.length() < STILL && way.length() > AWAY {
        LEARNS_STILL
    } else {
        LEARNS
    };
    let learns = if held > LIFTED && speed.length() < STILL {
        learns.max(LEARNS * (1.0 + LEARNS_KG * load.length() / 9.81))
    } else {
        learns
    };
    let load = cap(load + cap(way, LEARNS_OF) * (learns * dt), STRONG);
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
fn thrown(flung: Vec3) -> Option<Vec3> {
    let s = flung.length();
    (s.is_finite() && s >= SWING).then(|| flung * ((s * THROWN).min(MOST) / s))
}

/// One hand's hold of somebody.
#[derive(Clone, Copy)]
struct Hold {
    who: Who,
    since_us: u64,
    /// The part, and where on it (along its axes) the hand has it.
    part: u32,
    on: Vec3,
    /// When it was last looked at (us, and the game's own clock, ms), where that place was then, and
    /// the palm.
    was: Option<(u64, u32, Vec3, Vec3)>,
    /// The hand's speed.
    hand: Vec3,
    load: Vec3,
    near_us: u64,
    /// For the log: how far behind they were (the sum, m), in how many frames; at first, and once
    /// they should hang there.
    behind: [(f32, u32); 2],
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
            behind: [(0.0, 0); 2],
        })
    }

    /// Nobody was near the palm for too long.
    fn is_lost(&self, now: u64) -> bool {
        now.saturating_sub(self.near_us) > LOST_US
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
        // The body moves by the game's clock, which stands still in its menus and is slow with the
        // weapon wheel open: a push for time that did not pass there would throw them.
        let clock = match crate::synced::clock_ms() {
            0 => (now / 1000) as u32,
            ms => ms,
        };
        if self.was.is_some_and(|w| w.1 == clock) {
            return Ok(None);
        }
        // The game may have them come to rest in its own way for a moment.
        let Some(only_now) = people::go_limp(self.who.ptr) else {
            self.was = None;
            return if self.is_lost(now) {
                Err("not limp")
            } else {
                Ok(None)
            };
        };
        if only_now {
            RESTED.fetch_add(1, Ordering::Relaxed);
        }
        let (place, axes) = people::part(self.who.ptr, self.part).ok_or("no such part")?;
        let at = place + axes[0] * self.on.x + axes[1] * self.on.y + axes[2] * self.on.z;
        let Some((when, ms, at_was, palm_was)) = self
            .was
            .replace((now, clock, at, palm))
            .filter(|_| !only_now)
        else {
            return Ok(None);
        };
        let real = now.saturating_sub(when) as f32 / 1.0e6;
        let dt = clock.wrapping_sub(ms) as f32 / 1000.0;
        if !(DT[0]..1.0).contains(&dt) || real < DT[0] {
            return Ok(None);
        }
        // (What they did over the whole time; the push is for the next frame, no longer than that.)
        let speed = (at - at_was) * (1.0 / dt);
        let hand = cap((palm - palm_was) * (1.0 / real), FAST);
        self.hand = self.hand + (hand - self.hand) * (real / (real + HAND_IN));
        let dt = dt.min(DT[1]);
        let way = palm - at;
        let far = way.length();
        if far < FAR {
            self.near_us = now;
        }
        if !far.is_finite() || self.is_lost(now) {
            return Err("too far away");
        }
        let held = now.saturating_sub(self.since_us) as f32 / 1.0e6;
        let (give, load) = push(way, speed, self.hand, self.load, held, dt);
        self.load = load;
        if !people::push_part(self.who.ptr, self.part, at, give) {
            return Err("no push");
        }
        let b = &mut self.behind[usize::from(held > LIFTED)];
        *b = (b.0 + far, b.1 + 1);
        Ok(Some(far))
    }
}

/// What a hand does now: whether it is free for this at all, its grip (closed, and closed just
/// now), where its palm is if it is drawn, and how a loose thing would fly as it last opened.
#[derive(Clone, Copy)]
pub struct Does {
    pub can: bool,
    pub closed: bool,
    pub pressed: bool,
    pub palm: Option<Vec3>,
    pub flung: Vec3,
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
/// How often the game had laid them to rest and they were made limp again.
static RESTED: AtomicU32 = AtomicU32::new(0);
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

    /// A hand, once a frame. Whether somebody is in reach of it, and whether it has them.
    pub fn step(
        &mut self,
        game: &Game<'_>,
        k: usize,
        now: u64,
        me: usize,
        h: Does,
    ) -> Result<(bool, bool)> {
        if let Some(mut hold) = self.hold[k] {
            self.near[k] = false;
            self.had_us[k] = now;
            // SAFETY: asked only of a live ped, on the home thread.
            let lies = hold.who.alive() && unsafe { people::is_out(hold.who.ptr) };
            let may = on() && lies && h.can;
            if may && h.closed {
                let went = match h.palm {
                    // SAFETY: as above.
                    Some(palm) => unsafe { hold.step(palm, now) },
                    // The controller is out of sight for a moment.
                    None => {
                        hold.was = None;
                        if hold.is_lost(now) {
                            Err("the hand is gone")
                        } else {
                            Ok(None)
                        }
                    }
                };
                self.hold[k] = went.is_ok().then_some(hold);
                match went {
                    Ok(Some(far)) => {
                        let mm = (far * 1000.0) as u32;
                        BEHIND[0].fetch_add(mm, Ordering::Relaxed);
                        BEHIND[1].fetch_add(1, Ordering::Relaxed);
                        BEHIND[2].fetch_max(mm, Ordering::Relaxed);
                    }
                    Ok(None) => {}
                    Err(why) => {
                        if LOST.fetch_add(1, Ordering::Relaxed) < 20 {
                            viper::log!("vr limp: hand {k} lost them: {why}");
                        }
                    }
                }
                return Ok((false, self.hold[k].is_some()));
            }
            self.hold[k] = None;
            let flies = thrown(h.flung).filter(|_| may);
            if let Some(v) = flies {
                FLOWN.fetch_add(1, Ordering::Relaxed);
                // SAFETY: as above.
                unsafe { engine::set_velocity(hold.who.ptr, v) };
            }
            let mean = |i: usize| hold.behind[i].0 / hold.behind[i].1.max(1) as f32;
            if TAKEN.load(Ordering::Relaxed) <= 20 {
                viper::log!(
                    "vr limp: hand {k} lets go of them (still out {lies}), at {:.1} m/s, a load of {:.0} N, {:.2} m behind the hand at first ({} frames) and {:.2} then ({})",
                    flies.map_or(0.0, |v| v.length()),
                    hold.load.length(),
                    mean(0),
                    hold.behind[0].1,
                    mean(1),
                    hold.behind[1].1
                );
            }
            return Ok((false, false));
        }
        let (closed, pressed) = (h.closed, h.pressed);
        // (Asked last: it looks at the game's code.)
        let Some(palm) = h.palm.filter(|_| on() && h.can && people::can_limp()) else {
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
            if let Some(h) = &self.hold[k] {
                if TAKEN.fetch_add(1, Ordering::Relaxed) < 20 {
                    viper::log!(
                        "vr limp: hand {k} takes somebody, {far:.2} m from the palm, by part {}",
                        h.part
                    );
                }
            } else if REFUSED.fetch_add(1, Ordering::Relaxed) < 6 {
                viper::log!("vr limp: hand {k} on somebody the game does not let go limp");
            }
        }
        Ok((self.near[k], self.hold[k].is_some()))
    }
}

/// For the log.
pub fn note() -> String {
    let [sum, n, most] = [0, 1, 2].map(|i| BEHIND[i].load(Ordering::Relaxed));
    alloc::format!(
        " | hand_people {}: {} taken, {} let go in a swing, {} lost, {} times limp again, {:.2} m behind the hand on average and {:.2} at most ({n} frames)",
        if on() { "on" } else { "off" },
        TAKEN.load(Ordering::Relaxed),
        FLOWN.load(Ordering::Relaxed),
        LOST.load(Ordering::Relaxed),
        RESTED.load(Ordering::Relaxed),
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
    fn a_whole_person_is_off_the_ground_within_a_second() {
        let (mut at, mut v, mut load, dt) = (0.0f32, 0.0f32, ZERO, 1.0 / 28.0);
        for i in 0..28 {
            let up = |z: f32| Vec3::new(0.0, 0.0, z);
            let (give, l) = push(up(0.7 - at), up(v), ZERO, load, i as f32 * dt, dt);
            load = l;
            let was = at;
            at = (at + (v + give.z / 60.0 - 9.81 * dt) * dt).max(0.0);
            v = (at - was) / dt;
        }
        assert!(at > 0.55, "{at}");
    }

    #[test]
    fn a_heavy_one_hangs_at_the_palm_and_not_under_it() {
        // As the hand went in the game: up 0.4 m in a second, then still.
        for (kg, dt) in [(60.0, 1.0 / 44.0), (80.0, 1.0 / 44.0), (80.0, 1.0 / 28.0)] {
            let (mut at, mut v, mut load) = (0.0f32, 0.0f32, ZERO);
            let (mut sum, mut n) = (0.0, 0.0);
            for i in 0..(5.0 / dt) as usize {
                let t = i as f32 * dt;
                let up = |z: f32| Vec3::new(0.0, 0.0, z);
                let (palm, hand) = (0.15 + 0.4 * t.min(1.0), if t < 1.0 { 0.4 } else { 0.0 });
                let (give, l) = push(up(palm - at), up(v), up(hand), load, t, dt);
                load = l;
                let was = at;
                at = (at + (v + give.z / kg - 9.81 * dt) * dt).max(0.0);
                v = (at - was) / dt;
                if t > LIFTED {
                    (sum, n) = (sum + (palm - at).abs(), n + 1.0);
                }
            }
            assert!(sum / n < 0.07, "{kg} kg, {dt} s: {}", sum / n);
        }
    }

    #[test]
    fn a_light_part_does_not_jump_to_and_fro() {
        let cases = [(1.0 / 28.0, 0.0), (1.0 / 18.0, 0.0), (1.0 / 18.0, 700.0)];
        // (Just taken, and once it hangs there.)
        for ((dt, load), held) in cases.iter().flat_map(|c| [(*c, 1.0), (*c, 3.0)]) {
            let (kg, mut at, mut v) = (if load > 0.0 { 3.0 } else { 0.7 }, 0.1f32, 0.0f32);
            for i in 0..60 {
                let x = |x: f32| Vec3::new(x, 0.0, 0.0);
                let (give, _) = push(x(-at), x(v), ZERO, Vec3::new(0.0, 0.0, load), held, dt);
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
