//! (0.5.167) What the mod says of the player for the watch on the left wrist (vivr 0.9.258,
//! gauges.rs), and what is felt of it: two short buzzes of the left controller and a flashing watch
//! when a star is won, and a heart in both hands when there is little health left.
//!
//! The block `Local\VivrWatch1` ("VRW1", 64 bytes): 0 magic, 4 version, 8 sequence (odd while it is
//! written), 12 a count that goes up each time (ten a second), 16 flags (1 the rest is true, 2 alive,
//! 4 armour on, 8 a gun with rounds in the hand), 20 the game's hour (times 256) and minute, 24 health
//! and 28 armour (f32, 0 to 1), 32 wanted stars and (times 256) the most there are now, 36 the rounds in the gun.

use std::sync::atomic::{fence, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::dial::Face;

pub(crate) const MAGIC: u32 = 0x3157_5256; // "VRW1"
pub(crate) const SIZE: usize = 64;

const SAID: u32 = 1;
const ALIVE: u32 = 1 << 1;
const ARMOUR: u32 = 1 << 2;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_block(at: usize) {
    BLOCK.store(at, Ordering::Release);
}

pub(crate) fn has_block() -> bool {
    BLOCK.load(Ordering::Acquire) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Said {
    beat: u32,
    alive: bool,
    hour: u32,
    minute: u32,
    health: f32,
    armour: Option<f32>,
    stars: u32,
    most: u32,
}

fn read() -> Option<Said> {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 {
        return None;
    }
    // SAFETY: our own mapping of SIZE bytes, never unmapped; every offset below is inside it.
    let rd = |off: usize| unsafe { std::ptr::read_volatile((b + off) as *const u32) };
    for _ in 0..3 {
        let seq = rd(8);
        if seq & 1 != 0 {
            continue;
        }
        fence(Ordering::SeqCst);
        let v: [u32; 6] = std::array::from_fn(|k| rd(12 + 4 * k));
        fence(Ordering::SeqCst);
        if rd(8) == seq {
            return said_of(v);
        }
    }
    None
}

fn said_of([beat, flags, clock, health, armour, stars]: [u32; 6]) -> Option<Said> {
    let share = |v: u32| {
        let v = f32::from_bits(v);
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    (flags & SAID != 0).then(|| Said {
        beat,
        alive: flags & ALIVE != 0,
        hour: clock >> 8 & 0xff,
        minute: clock & 0xff,
        health: share(health),
        armour: (flags & ARMOUR != 0).then(|| share(armour)),
        stars: stars & 0xff,
        most: stars >> 8 & 0xff,
    })
}

/// The mod said nothing for this long: what it said is not true any more.
const OLD: Duration = Duration::from_millis(1500);
/// How long the watch flashes for a new star, and how fast it changes sides.
const ALERT: Duration = Duration::from_millis(4500);
const FLASH_MS: u128 = 220;
/// The two buzzes of the left controller: when (ms) and how strong.
const BUZZES: [(u128, u128); 2] = [(0, 130), (230, 400)];
const BUZZ: f32 = 0.75;

#[derive(Default)]
pub(crate) struct Watch {
    said: Option<Said>,
    /// The last count heard, also when it was too long ago: the block still has it then.
    beat: Option<u32>,
    at: Option<Instant>,
    alert: Option<Instant>,
    heart: Heart,
    game: Going,
}

/// The game's own rumble, going on: for longer than a shot's or a knock's, with no longer pause than
/// between its waves (with little health, after a crash or a fall, it has one every 330 ms).
#[derive(Default)]
struct Going {
    from: Option<Instant>,
    last: Option<Instant>,
}

impl Going {
    const FELT: f32 = 0.05;
    const PAUSE: Duration = Duration::from_millis(300);
    const LONG: Duration = Duration::from_millis(700);

    fn step(&mut self, strength: f32, now: Instant) -> bool {
        if self
            .last
            .is_none_or(|t| now.duration_since(t) > Self::PAUSE)
        {
            self.from = None;
        }
        if strength > Self::FELT {
            self.last = Some(now);
            self.from.get_or_insert(now);
        }
        self.from
            .is_some_and(|t| now.duration_since(t) > Self::LONG)
    }
}

impl Watch {
    /// Every headset frame.
    pub(crate) fn look(&mut self, now: Instant) {
        self.hear(read(), now);
    }

    fn hear(&mut self, said: Option<Said>, now: Instant) {
        let fresh = said.filter(|s| self.beat != Some(s.beat));
        if let Some(s) = fresh {
            // (A star the player already had when the mod began to tell is not won now.)
            let more = self.said.is_some_and(|l| s.stars > l.stars);
            if more && s.alive {
                self.alert = Some(now);
            } else if s.stars == 0 {
                self.alert = None;
            }
            self.beat = Some(s.beat);
            self.said = Some(s);
            self.at = Some(now);
        } else if self.at.is_some_and(|t| now.duration_since(t) > OLD) {
            (self.said, self.at, self.alert) = (None, None, None);
        }
        if self.alert.is_some_and(|t| now.duration_since(t) > ALERT) {
            self.alert = None;
        }
    }

    /// The mod says that there are no stars.
    pub(crate) fn calm(&self) -> bool {
        self.said.is_some_and(|s| s.stars == 0)
    }

    /// What the watch shows, if the mod says it. `alert`: new stars make it flash.
    pub(crate) fn face(&self, alert: bool) -> Option<Face> {
        let s = self.said?;
        let of_100 = |v: f32| (v * 100.0).round() as u8;
        // (Somebody alive has some of it.)
        let health = of_100(s.health).max(u8::from(s.alive));
        Some(Face {
            hour: (s.hour % 24) as u8,
            minute: (s.minute % 60) as u8,
            health: if s.alive { health } else { 0 },
            armour: s.armour.map(of_100),
            stars: s.stars.min(6) as u8,
            most: s.most.min(6) as u8,
            alert: alert && self.alert.is_some(),
        })
    }

    /// Which of the sheet's three looks is shown now: 0 as it is, 1 and 2 the flashing ones.
    pub(crate) fn flash(&self, now: Instant) -> u32 {
        self.alert.map_or(0, |t| {
            1 + (now.duration_since(t).as_millis() / FLASH_MS % 2) as u32
        })
    }

    /// The controllers' rumble (left, right) with the star's buzz and the heart's beats, each if it
    /// is wanted. `still`: the game is paused or shows a scene.
    pub(crate) fn with_buzz(
        &mut self,
        strength: [f32; 2],
        [star, heart]: [bool; 2],
        vibration: f32,
        still: bool,
        now: Instant,
    ) -> [f32; 2] {
        let buzz = self.alert.filter(|_| star && !still).is_some_and(|t| {
            let ms = now.duration_since(t).as_millis();
            BUZZES.iter().any(|(a, b)| (*a..*b).contains(&ms))
        });
        let health = self
            .said
            .filter(|s| heart && !still && s.alive)
            .map(|s| s.health);
        // (Two rhythms at once are neither: while the game's own rumble goes on, the heart is not felt.)
        let busy = self.game.step(strength[0].max(strength[1]), now);
        let beat = self.heart.step(health.filter(|_| !busy), now) * vibration;
        let left = if buzz { BUZZ * vibration } else { 0.0 };
        [strength[0].max(left).max(beat), strength[1].max(beat)]
    }
}

/// A heart that is felt with little health: from `LITTLE` of it down, until there is `ENOUGH` again.
const LITTLE: f32 = 0.25;
const ENOUGH: f32 = 0.32;
/// Beats a minute with `LITTLE` health and with none, and how strong then.
const RATE: [f32; 2] = [72.0, 132.0];
const STRONG: [f32; 2] = [0.30, 0.62];
/// The two sounds of a beat: when they begin and how long they are (s), and their part of it.
const SOUNDS: [(f32, f32, f32); 2] = [(0.0, 0.075, 1.0), (0.17, 0.065, 0.65)];

#[derive(Default)]
struct Heart {
    /// Since when this beat goes on (s), while it is felt.
    into: Option<f32>,
    at: Option<Instant>,
}

impl Heart {
    fn step(&mut self, health: Option<f32>, now: Instant) -> f32 {
        let dt = self
            .at
            .replace(now)
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.2));
        let most = if self.into.is_some() { ENOUGH } else { LITTLE };
        let Some(health) = health.filter(|h| *h < most) else {
            self.into = None;
            return 0.0;
        };
        let worse = (1.0 - health / LITTLE).clamp(0.0, 1.0);
        let of = |[a, b]: [f32; 2]| a + (b - a) * worse;
        let long = 60.0 / of(RATE);
        // (A beat begins at once the first time.)
        let into = self.into.map_or(0.0, |t| (t + dt) % long);
        self.into = Some(into);
        SOUNDS
            .iter()
            .find(|(from, lasts, _)| (*from..from + lasts).contains(&into))
            .map_or(0.0, |(.., part)| part * of(STRONG))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(beat: u32, health: f32, stars: u32) -> Option<Said> {
        said_of([
            beat,
            SAID | ALIVE | ARMOUR,
            14 << 8 | 7,
            health.to_bits(),
            0.5f32.to_bits(),
            stars | 5 << 8,
        ])
    }

    const BOTH: [bool; 2] = [true; 2];

    #[test]
    fn the_heart_waits_while_the_games_rumble_goes_on() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut g = Going::default();
        // A shot, and another much later.
        assert!(!(0..10).any(|k| g.step(0.8, at(k * 10))));
        assert!(!(10..90).any(|k| g.step(0.0, at(k * 10))));
        assert!(!g.step(0.8, at(900)));
        // Waves with pauses of 200 ms.
        let wave = |ms: u64| if ms % 330 < 130 { 0.5 } else { 0.0 };
        assert!((90..160).all(|k| !g.step(wave(k * 10), at(k * 10))));
        assert!((170..400).all(|k| g.step(wave(k * 10), at(k * 10))));
        // And it is over.
        assert!(!g.step(0.0, at(4400)));
    }

    #[test]
    fn a_new_star_buzzes_twice_on_the_left_and_flashes() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut w = Watch::default();
        // Two stars when the mod begins to tell: no news.
        w.hear(said(1, 1.0, 2), at(0));
        assert_eq!((w.flash(at(0)), w.face(true).unwrap().alert), (0, false));
        w.hear(said(2, 1.0, 3), at(100));
        let f = w.face(true).unwrap();
        assert_eq!(
            (f.hour, f.minute, f.health, f.armour),
            (14, 7, 100, Some(50))
        );
        assert!(f.alert && f.stars == 3 && f.most == 5 && !w.face(false).unwrap().alert);
        assert_eq!(
            [w.flash(at(110)), w.flash(at(400)), w.flash(at(600))],
            [1, 2, 1]
        );
        let mut felt = 0;
        let mut was = false;
        for ms in (100..1100).step_by(10) {
            let b = w.with_buzz([0.1, 0.2], BOTH, 1.0, false, at(ms));
            assert_eq!(b[1], 0.2);
            felt += i32::from(b[0] > 0.5 && !was);
            was = b[0] > 0.5;
        }
        assert_eq!(felt, 2);
        // Switched off, in the menu, and with no vibration at all.
        assert_eq!(
            w.with_buzz([0.0; 2], [false, true], 1.0, false, at(110)),
            [0.0; 2]
        );
        assert_eq!(w.with_buzz([0.0; 2], BOTH, 1.0, true, at(110)), [0.0; 2]);
        assert_eq!(w.with_buzz([0.0; 2], BOTH, 0.0, false, at(110)), [0.0; 2]);
        // It ends by itself, and at once when the police lose the player; fewer stars are no news.
        w.hear(said(3, 1.0, 3), at(4000));
        assert!(w.face(true).unwrap().alert);
        w.hear(said(4, 1.0, 3), at(4700));
        assert!(!w.face(true).unwrap().alert);
        w.hear(said(5, 1.0, 4), at(4800));
        w.hear(said(6, 1.0, 0), at(4900));
        assert_eq!(w.flash(at(4900)), 0);
        // The mod says nothing any more.
        w.hear(said(6, 1.0, 0), at(7000));
        assert!(w.face(true).is_none());
        // And what the block still has is no news, until it says something again.
        w.hear(said(6, 0.1, 0), at(7011));
        assert!(w.face(true).is_none());
        assert_eq!(w.with_buzz([0.0; 2], BOTH, 1.0, false, at(7011)), [0.0; 2]);
        w.hear(said(7, 1.0, 0), at(7022));
        assert!(w.face(true).is_some());
    }

    #[test]
    fn the_heart_is_felt_with_little_health_and_faster_with_less() {
        let t = Instant::now();
        let beats = |health: f32| {
            let mut h = Heart::default();
            let (mut n, mut was) = (0, 0.0);
            for k in 0..1000u64 {
                let v = h.step(Some(health), t + Duration::from_millis(10 * k));
                n += i32::from(v > was);
                was = v;
            }
            n
        };
        assert_eq!(beats(0.6), 0);
        // (Two sounds a beat, ten seconds.)
        assert!((22..=26).contains(&beats(0.249)), "{}", beats(0.249));
        assert!((38..=44).contains(&beats(0.02)), "{}", beats(0.02));
        // A little more health does not make it stop and start.
        let mut h = Heart::default();
        assert!(h.step(Some(0.2), t) > 0.0);
        h.step(Some(0.28), t);
        assert!(h.into.is_some());
        h.step(Some(0.4), t);
        assert!(h.into.is_none() && h.step(Some(0.28), t) == 0.0);
        assert_eq!(h.step(None, t), 0.0);
    }

    #[test]
    fn what_is_no_number_is_none_of_it() {
        let s = said_of([1, SAID, 99 << 8 | 99, f32::NAN.to_bits(), 0, 0xFFFF]).unwrap();
        assert!(!s.alive && s.health == 0.0 && s.armour.is_none());
        let mut w = Watch::default();
        w.hear(Some(s), Instant::now());
        let f = w.face(true).unwrap();
        assert!(f.hour < 24 && f.minute < 60 && f.stars <= 6 && f.most <= 6);
        assert!(said_of([1, 0, 0, 0, 0, 0]).is_none());
    }
}
