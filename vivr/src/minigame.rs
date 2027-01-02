//! The right trigger in the game's minigames (`minigame_trigger`, 0.9.272). With empty hands on foot
//! the triggers make fists, and the game never gets its RT (`vivr_host/src/fist.rs`). While the player
//! uses something (`pedask::ROAMING` says no) they are its own; but at a locked door with the lock-pick
//! gun, which wants RT tapped again and again, the game goes on saying that the player moves about as
//! ever (log of 2027-01-02: fists on from first to last, no `GAME_USING`), and no tap got there.
//!
//! So it is told by the hand: the trigger tapped again with the hand where it was, or held with nobody
//! near, is no blow. Then the host hears `GAME_USING`, and both triggers, B and the right grip are
//! the game's, until a moment after the last pull, a walk or a swing. The first tap is lost.
//! Only held, a pull of the left trigger ends it: the two together are the guard, and for the game a
//! weapon drawn. Tapped it does not: a lock with two sides may want the left one held meanwhile.
//! (In free play RT with empty hands takes hold of whoever is in reach, and does nothing alone.)
//!
//! (0.9.274) The slim jim at a car's door, a safe and a drill are told for sure, by what the game has
//! tied to the right stick and the triggers (inputs.rs): the stick turned the view there.
//!
//! Each time the log names the tasks the player has then and has not at ease: with the lock-pick gun's
//! among them, the minigame can be asked for by its own number, as in pedask.rs.

use alloc::string::String;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use viper_rt::math::Vec3;

use crate::inputs::Takes;

static ON: AtomicBool = AtomicBool::new(true);
/// When the trigger was last the game's, and the right stick with it (tapped, not only held).
static PLAYS_US: AtomicU64 = AtomicU64::new(0);
static STICK_US: AtomicU64 = AtomicU64::new(0);
/// Not said again for this long (us), it is over: a menu, no controllers.
const SAID_US: u64 = 300_000;

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn said(at: &AtomicU64, now_us: u64) -> bool {
    let at = at.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < SAID_US
}

/// When the player was last on foot with nothing of the mod's going on (the wheel, the phone, a menu,
/// a scene), and when with empty hands besides.
static FREE_US: AtomicU64 = AtomicU64::new(0);
static EMPTY_US: AtomicU64 = AtomicU64::new(0);

/// The hook, each call: `free` and `empty` as above.
pub fn may(now_us: u64, free: bool, empty: bool) {
    for (yes, at) in [(free, &FREE_US), (free && empty, &EMPTY_US)] {
        at.store(if yes { now_us.max(1) } else { 0 }, Ordering::Relaxed);
    }
}

/// What the game's own inputs say (inputs.rs): a minigame has the right stick, or both triggers. A
/// stick that only has no look counts with empty hands: with a gun it may be some aim not known here.
fn told(t: Takes, free: bool, empty: bool) -> (bool, bool) {
    (free && t.stick || empty && t.maybe, free && t.triggers)
}

fn told_now(now_us: u64) -> (bool, bool) {
    if !on() {
        return (false, false);
    }
    let (free, empty) = (said(&FREE_US, now_us), said(&EMPTY_US, now_us));
    told(crate::inputs::takes(now_us), free, empty)
}

/// Told by the game's inputs: the hands are at work, no fists.
pub fn busy(now_us: u64) -> bool {
    let (stick, triggers) = told_now(now_us);
    stick || triggers
}

/// The triggers, B and the right grip are the game's now.
pub fn plays(now_us: u64) -> bool {
    busy(now_us) || said(&PLAYS_US, now_us)
}

/// The right stick too: it turns no view.
pub fn has_stick(now_us: u64) -> bool {
    // (Both triggers alone, as in a workout, leave the view to it.)
    told_now(now_us).0 || said(&STICK_US, now_us)
}

const PULLED: f32 = 0.5;
const LET_GO: f32 = 0.25;
/// A tap this long (us) after the one before is another of the same, the hand no further (m) from it.
const AGAIN_US: u64 = 1_200_000;
const STILL_M: f32 = 0.08;
/// So many taps in a row: with nobody near, and with somebody (or where that is not known).
const TAPS: [u32; 2] = [2, 3];
/// Held this long (us), the other one open, nobody near.
const HELD_US: u64 = 600_000;
/// It is over this long (us) after the trigger was last down: once tapped, and once only held.
const KEPT_US: [u64; 2] = [5_000_000, 1_000_000];
/// The right stick is its own only this long (us) after the trigger was last down: it turns the view.
const STICK_KEPT_US: u64 = 1_500_000;
/// Or when the player is this far (m) from where it began, or the closed hand from where it closed.
const WALKED_M: f32 = 1.0;
const SWUNG_M: f32 = 0.20;

/// What a call sees.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub left: f32,
    pub right: f32,
    /// The right hand from the head, and the player in the world.
    pub hand: Vec3,
    pub at: Vec3,
    /// Somebody is in reach, or it is not known.
    pub near: bool,
    /// Blows were given a moment ago.
    pub fights: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Tapped,
    Held,
}

#[derive(Clone, Copy, Debug)]
pub struct Taps {
    how: Option<How>,
    down: bool,
    taps: u32,
    /// When the trigger last went down, and was last down.
    press_us: u64,
    down_us: u64,
    hand: Vec3,
    at: Vec3,
    /// The call before this one.
    last_us: u64,
}

const ZERO: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

impl Taps {
    pub const NEW: Taps = Taps {
        how: None,
        down: false,
        taps: 0,
        press_us: 0,
        down_us: 0,
        hand: ZERO,
        at: ZERO,
        last_us: 0,
    };

    /// Each call; `None`: the hands are not free. Whether the trigger is the game's, and why.
    pub fn step(&mut self, now_us: u64, seen: Option<Seen>) -> Option<How> {
        // In a vehicle, in a fall or without the controllers nobody asks: what was is over.
        let gone = now_us.saturating_sub(self.last_us) > SAID_US;
        if gone {
            *self = Taps {
                down: seen.is_some_and(|s| s.right > LET_GO),
                ..Taps::NEW
            };
        }
        self.last_us = now_us;
        let Some(s) = seen.filter(|s| !s.fights && s.hand.is_finite() && s.at.is_finite()) else {
            *self = Taps {
                // Closed from before, it is no new tap.
                down: seen.is_some_and(|s| s.right > LET_GO),
                last_us: now_us,
                ..Taps::NEW
            };
            return None;
        };
        let moved = (s.hand - self.hand).length();
        let mut walked = (s.at - self.at).length() > WALKED_M;
        let was = self.down;
        self.down = s.right > if was { LET_GO } else { PULLED };
        if self.down && !was {
            let again = self.taps > 0
                && now_us.saturating_sub(self.press_us) < AGAIN_US
                && moved < STILL_M
                && !walked;
            if !again && self.how.is_none() {
                self.taps = 0;
                self.at = s.at;
                walked = false;
            }
            self.taps += 1;
            self.press_us = now_us;
            self.hand = s.hand;
        } else if self.down && moved > SWUNG_M {
            // A blow. (The next pull begins anew.)
            *self = Taps {
                down: true,
                last_us: now_us,
                ..Taps::NEW
            };
            return None;
        }
        if self.how == Some(How::Held) && s.left > LET_GO {
            self.how = None;
            self.taps = 0;
        }
        if self.down {
            self.down_us = now_us;
        }
        if walked {
            self.how = None;
            self.taps = 0;
        }
        if self.taps >= TAPS[usize::from(s.near)] {
            self.how = Some(How::Tapped);
        } else if self.how.is_none()
            && self.down
            && self.taps > 0
            && !s.near
            && s.left < LET_GO
            && moved < STILL_M
            && now_us.saturating_sub(self.press_us) > HELD_US
        {
            self.how = Some(How::Held);
        }
        if let Some(how) = self.how {
            if now_us.saturating_sub(self.down_us) > KEPT_US[how as usize] {
                *self = Taps::NEW;
            }
        }
        self.how
    }

    /// [`Taps::step`], for the rest of the mod. Says so as it begins.
    pub fn tick(&mut self, now_us: u64, seen: Option<Seen>) -> Option<How> {
        let was = self.how;
        let how = self.step(now_us, seen.filter(|_| on()));
        let say = |at: &AtomicU64, yes: bool| {
            at.store(if yes { now_us.max(1) } else { 0 }, Ordering::Relaxed);
        };
        say(&PLAYS_US, how.is_some());
        let lately = now_us.saturating_sub(self.down_us) < STICK_KEPT_US;
        say(&STICK_US, how == Some(How::Tapped) && lately);
        how.filter(|_| how != was)
    }
}

/// The tasks asked for, and how many in a call (each is a command of the game's, under 1 us).
const TASKS: usize = 800;
const AT_ONCE: usize = 25;
/// At ease for this long (us) before the tasks of free play are noted.
const EASE_US: u64 = 3_000_000;
const LINES: u32 = 12;

type Set = [u32; TASKS / 32];

/// Which tasks a minigame has that free play has not, for the log.
pub struct Learn {
    ease: Option<Set>,
    ease_us: u64,
    last_us: u64,
    now: Set,
    /// The next one to ask for; none: not asking.
    next: Option<usize>,
    why: Option<How>,
    lines: u32,
    /// Once told that there is none.
    nothing: bool,
}

impl Learn {
    pub const NEW: Learn = Learn {
        ease: None,
        ease_us: 0,
        last_us: 0,
        now: [0; TASKS / 32],
        next: None,
        why: None,
        lines: 0,
        nothing: false,
    };

    fn ask(&mut self, why: Option<How>) {
        self.now = [0; TASKS / 32];
        self.next = Some(0);
        self.why = why;
    }

    /// Each call with the hands free or playing: `began`, it has just begun; `idle`, the trigger is
    /// open and nothing is played; `has`, whether the player has that task (`None`: cannot be asked).
    pub fn step(
        &mut self,
        now_us: u64,
        began: Option<How>,
        idle: bool,
        has: impl Fn(i32) -> Option<bool>,
    ) -> Option<String> {
        // The hands were at something else in between: an unfinished list is of two moments.
        let gone = now_us.saturating_sub(self.last_us) > SAID_US;
        self.last_us = now_us;
        if gone {
            self.next = None;
            self.why = None;
        }
        if !idle || gone {
            self.ease_us = now_us;
        }
        if began.is_some() && self.lines < LINES {
            self.ask(began);
        } else if self.next.is_none()
            && self.ease.is_none()
            && now_us.saturating_sub(self.ease_us) > EASE_US
        {
            self.ask(None);
        } else if self.why.is_none() && !idle {
            self.next = None;
        }
        let from = self.next?;
        let to = (from + AT_ONCE).min(TASKS);
        for n in from..to {
            let Some(yes) = has(n as i32) else {
                self.next = None;
                return None;
            };
            self.now[n / 32] |= u32::from(yes) << (n % 32);
        }
        self.next = (to < TASKS).then_some(to);
        if self.next.is_some() {
            return None;
        }
        let Some(why) = self.why.take() else {
            self.ease = Some(self.now);
            return Some(line("at ease, the tasks", &self.now, None));
        };
        let none = (0..self.now.len()).all(|i| self.now[i] & !self.ease.map_or(0, |e| e[i]) == 0);
        if none && self.nothing {
            return None;
        }
        self.nothing |= none;
        self.lines += u32::from(!none);
        let what = match why {
            How::Tapped => "the right trigger tapped with the hand still: it, B, the right grip and the right stick are the game's. Tasks",
            How::Held => "the right trigger held with the hand still: it, B and the right grip are the game's. Tasks",
        };
        Some(line(what, &self.now, self.ease.as_ref()))
    }
}

/// The tasks in `set` and not in `less`.
fn line(what: &str, set: &Set, less: Option<&Set>) -> String {
    let mut s = String::from("vr minigame: ");
    s.push_str(what);
    if less.is_some() {
        s.push_str(" not had at ease");
    }
    s.push(':');
    let mut any = false;
    for n in 0..TASKS {
        let bit = |s: &Set| s[n / 32] >> (n % 32) & 1 != 0;
        if bit(set) && !less.is_some_and(bit) {
            any = true;
            let _ = write!(s, " {n}");
        }
    }
    if !any {
        s.push_str(" none");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000;

    fn seen(right: f32) -> Seen {
        Seen {
            left: 0.0,
            right,
            hand: Vec3::new(0.2, 0.4, -0.3),
            at: Vec3::new(10.0, 20.0, 3.0),
            near: false,
            fights: false,
        }
    }

    /// Taps of 100 ms every `every` ms from `from`, 40 calls a second; what it says after the last.
    fn tap(
        t: &mut Taps,
        from: u64,
        n: u64,
        every: u64,
        with: impl Fn(Seen) -> Seen,
    ) -> Option<How> {
        let mut last = None;
        for at in (from - 50..from + n * every - every + 101).step_by(25) {
            let pulled = at >= from && (at - from) % every < 100;
            last = t.step(at * MS, Some(with(seen(if pulled { 1.0 } else { 0.0 }))));
        }
        last
    }

    /// The trigger open from one moment to the other (ms).
    fn rest(t: &mut Taps, from: u64, to: u64) -> Option<How> {
        let mut last = None;
        for at in (from..=to).step_by(50) {
            last = t.step(at * MS, Some(seen(0.0)));
        }
        last
    }

    #[test]
    fn the_games_inputs_count_on_foot_and_a_guess_only_with_empty_hands() {
        let t = |stick, maybe, triggers| Takes {
            stick,
            maybe,
            triggers,
        };
        assert_eq!(told(t(true, false, false), true, false), (true, false));
        assert_eq!(told(t(false, true, false), true, false), (false, false));
        assert_eq!(told(t(false, true, false), true, true), (true, false));
        assert_eq!(told(t(false, false, true), true, true), (false, true));
        // Driving, in the wheel or a menu: nothing of it.
        assert_eq!(told(t(true, true, true), false, false), (false, false));
    }

    #[test]
    fn a_tap_again_is_the_games_and_one_is_a_fist() {
        let mut t = Taps::NEW;
        assert_eq!(tap(&mut t, 1_000, 1, 200, |s| s), None);
        assert_eq!(tap(&mut t, 1_200, 1, 200, |s| s), Some(How::Tapped));
        // It goes on between taps, and ends by itself.
        assert_eq!(rest(&mut t, 1_300, 5_000), Some(How::Tapped));
        assert_eq!(rest(&mut t, 5_000, 6_400), None);
        // After a gap in the calls it is over, closed or not.
        let mut t = Taps::NEW;
        tap(&mut t, 1_000, 2, 200, |s| s);
        assert_eq!(t.step(3_000 * MS, Some(seen(1.0))), None);
        // With the left one held too.
        let left = |s| Seen { left: 1.0, ..s };
        assert_eq!(tap(&mut Taps::NEW, 1_000, 2, 200, left), Some(How::Tapped));
        // Two far apart are two fists.
        let mut t = Taps::NEW;
        assert_eq!(tap(&mut t, 1_000, 4, 1_500, |s| s), None);
    }

    #[test]
    fn with_somebody_near_it_takes_one_more_and_no_hold() {
        let near = |s| Seen { near: true, ..s };
        let mut t = Taps::NEW;
        assert_eq!(tap(&mut t, 1_000, 2, 200, near), None);
        assert_eq!(tap(&mut t, 1_400, 1, 200, near), Some(How::Tapped));
        let mut t = Taps::NEW;
        rest(&mut t, 900, 950);
        for k in 0..60 {
            assert_eq!(t.step((1_000 + k * 33) * MS, Some(near(seen(1.0)))), None);
        }
    }

    #[test]
    fn held_still_alone_it_is_the_games_until_let_go() {
        let mut t = Taps::NEW;
        let mut began = 0;
        rest(&mut t, 900, 950);
        for k in 0..60 {
            let ms = 1_000 + k * 33;
            if t.step(ms * MS, Some(seen(1.0))).is_some() && began == 0 {
                began = ms;
            }
        }
        assert!((1_600..1_680).contains(&began), "{began}");
        // The left one ends it: never the two at once.
        let both = Seen {
            left: 1.0,
            ..seen(1.0)
        };
        assert_eq!(t.clone().step(2_980 * MS, Some(both)), None);
        assert_eq!(rest(&mut t, 2_980, 3_500), Some(How::Held));
        assert_eq!(rest(&mut t, 3_500, 4_100), None);
        // Both closed are the guard, not that.
        let mut t = Taps::NEW;
        rest(&mut t, 900, 950);
        for k in 0..60 {
            let s = Seen {
                left: 1.0,
                ..seen(1.0)
            };
            assert_eq!(t.step((1_000 + k * 33) * MS, Some(s)), None);
        }
    }

    #[test]
    fn a_blow_a_walk_a_fight_and_busy_hands_end_it() {
        let begun = || {
            let mut t = Taps::NEW;
            assert!(tap(&mut t, 1_000, 2, 200, |s| s).is_some());
            t
        };
        let mut t = begun();
        t.step(1_400 * MS, Some(seen(1.0)));
        let out = Seen {
            hand: Vec3::new(0.2, 0.7, -0.2),
            ..seen(1.0)
        };
        assert_eq!(t.step(1_500 * MS, Some(out)), None);
        // Still closed, it does not begin again by itself.
        assert_eq!(t.step(3_000 * MS, Some(out)), None);
        let away = Seen {
            at: Vec3::new(11.5, 20.0, 3.0),
            ..seen(0.0)
        };
        assert_eq!(begun().step(1_400 * MS, Some(away)), None);
        let fights = Seen {
            fights: true,
            ..seen(0.0)
        };
        assert_eq!(begun().step(1_400 * MS, Some(fights)), None);
        assert_eq!(begun().step(1_400 * MS, None), None);
    }

    #[test]
    fn fast_taps_with_a_moving_hand_are_blows() {
        let mut t = Taps::NEW;
        rest(&mut t, 900, 950);
        for k in 0..8u64 {
            let hand = Vec3::new(0.2, if k % 2 == 0 { 0.3 } else { 0.6 }, -0.2);
            let s = |right| Seen {
                hand,
                ..seen(right)
            };
            let at = 1_000 + k * 300;
            assert_eq!(t.step(at * MS, Some(s(1.0))), None);
            assert_eq!(t.step((at + 100) * MS, Some(s(0.0))), None);
        }
    }

    #[test]
    fn the_log_names_what_free_play_has_not() {
        let mut l = Learn::NEW;
        let ease = |n: i32| Some(n == 14 || n == 300);
        let mut got = None;
        for k in 0..200 {
            let line = l.step((10_000 + k * 33) * MS, None, true, ease);
            got = got.or(line);
        }
        assert_eq!(
            got.as_deref(),
            Some("vr minigame: at ease, the tasks: 14 300")
        );
        let play = |n: i32| Some(n == 14 || n == 421);
        let mut got = l.step(20_000 * MS, Some(How::Tapped), false, play);
        for k in 1..40 {
            got = got.or(l.step((20_000 + k * 33) * MS, None, false, play));
        }
        assert!(got.unwrap().ends_with("not had at ease: 421"));
        // Where it cannot be asked nothing is said.
        let mut l = Learn::NEW;
        assert_eq!(l.step(20_000 * MS, Some(How::Held), false, |_| None), None);
    }
}
