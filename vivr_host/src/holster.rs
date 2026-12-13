//! The mod's holsters (viper_vr's holster.rs): while a hand is in a holster on the body the mod
//! says so in the shared game block (`GAME_HOLSTER_L`/`_R`). A grip pressed there draws or puts
//! away a weapon in the mod, so here:
//!
//! - that grip is kept from the game (the controllers' grips are the pad's LB/RB, which would open
//!   the weapon wheel or take cover). A grip's press reaches the game only after `DELAY` (so a
//!   press made just as the hand comes in, before the mod's next call has said so, is kept back
//!   too) and never while it started in a holster;
//! - the controller gives a short buzz as the hand comes into a holster, so the player feels it
//!   without looking.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::padmap::{LEFT_SHOULDER, RIGHT_SHOULDER};

/// VRG1 flags (PROTOCOLO_POSE.md).
pub(crate) const GAME_HOLSTER_L: u32 = 1 << 3;
pub(crate) const GAME_HOLSTER_R: u32 = 1 << 4;
/// A grip's press reaches the game this long after it began.
const DELAY: Duration = Duration::from_millis(80);
/// The mod's word counts while its calls went on this recently.
const STALE: Duration = Duration::from_millis(300);
/// The buzz on coming into a holster: strength (0 to 1) and length.
const BUZZ: f32 = 0.35;
const BUZZ_FOR: Duration = Duration::from_millis(45);

const BITS: [u16; 2] = [LEFT_SHOULDER, RIGHT_SHOULDER];

/// One grip, press to press.
#[derive(Clone, Copy, Default)]
struct Press {
    since: Option<Instant>,
    kept: bool,
}

/// Which grip presses the game sees.
#[derive(Default)]
pub(crate) struct Gate {
    press: [Press; 2],
}

impl Gate {
    /// The pad's bits to clear now, from the controllers' buttons and the hands in a holster.
    pub(crate) fn apply(&mut self, buttons: u16, inside: [bool; 2], now: Instant) -> u16 {
        let mut clear = 0;
        for k in 0..2 {
            let p = &mut self.press[k];
            if buttons & BITS[k] == 0 {
                *p = Press::default();
                continue;
            }
            let since = *p.since.get_or_insert(now);
            let young = now.duration_since(since) < DELAY;
            if inside[k] && (young || since == now) {
                p.kept = true;
            }
            if p.kept || young {
                clear |= BITS[k];
            }
        }
        clear
    }
}

/// The hands in a holster as the mod last said (none once its calls stop).
struct Word {
    calls: u32,
    at: Option<Instant>,
}

static WORD: Mutex<Word> = Mutex::new(Word { calls: 0, at: None });
static GATE: Mutex<Option<Gate>> = Mutex::new(None);
static BUZZER: Mutex<([bool; 2], [Option<Instant>; 2])> = Mutex::new(([false; 2], [None; 2]));

fn inside_now(now: Instant) -> [bool; 2] {
    let Some(g) = crate::shm::game_state() else {
        return [false; 2];
    };
    let mut w = WORD.lock().unwrap_or_else(|e| e.into_inner());
    if g.calls != w.calls || w.at.is_none() {
        w.calls = g.calls;
        w.at = Some(now);
    }
    if !w.at.is_some_and(|t| now.duration_since(t) < STALE) {
        return [false; 2];
    }
    [g.flags & GAME_HOLSTER_L != 0, g.flags & GAME_HOLSTER_R != 0]
}

/// In the pad hook: the bits of the controllers' pad (`controllers`) the game must not see now.
pub(crate) fn keep_from_game(controllers: u16) -> u16 {
    let now = Instant::now();
    let inside = inside_now(now);
    let mut g = GATE.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Gate::default)
        .apply(controllers, inside, now)
}

/// In the headset's loop: the controllers' rumble (left, right) with the holster buzz added.
pub(crate) fn with_buzz(strength: [f32; 2]) -> [f32; 2] {
    let now = Instant::now();
    let inside = inside_now(now);
    let mut b = BUZZER.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = strength;
    for k in 0..2 {
        if inside[k] && !b.0[k] {
            b.1[k] = Some(now + BUZZ_FOR);
        }
        b.0[k] = inside[k];
        if b.1[k].is_some_and(|until| now < until) {
            out[k] = out[k].max(BUZZ);
        } else {
            b.1[k] = None;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn a_press_outside_reaches_the_game_after_the_delay() {
        let (mut g, t0) = (Gate::default(), Instant::now());
        assert_eq!(g.apply(RIGHT_SHOULDER, [false; 2], t0), RIGHT_SHOULDER);
        assert_eq!(
            g.apply(RIGHT_SHOULDER, [false; 2], ms(t0, 40)),
            RIGHT_SHOULDER
        );
        assert_eq!(g.apply(RIGHT_SHOULDER, [false; 2], ms(t0, 90)), 0);
        // Coming into a holster later with the grip held changes nothing (the weapon wheel stays).
        assert_eq!(g.apply(RIGHT_SHOULDER, [false, true], ms(t0, 120)), 0);
    }

    #[test]
    fn a_press_in_a_holster_never_reaches_the_game() {
        let (mut g, t0) = (Gate::default(), Instant::now());
        assert_eq!(g.apply(LEFT_SHOULDER, [true, false], t0), LEFT_SHOULDER);
        // The hand leaves while the grip is still held: still kept.
        assert_eq!(
            g.apply(LEFT_SHOULDER, [false, false], ms(t0, 300)),
            LEFT_SHOULDER
        );
        // Let go, then a new press outside: the game gets it after the delay.
        assert_eq!(g.apply(0, [false, false], ms(t0, 320)), 0);
        assert_eq!(
            g.apply(LEFT_SHOULDER, [false, false], ms(t0, 340)),
            LEFT_SHOULDER
        );
        assert_eq!(g.apply(LEFT_SHOULDER, [false, false], ms(t0, 430)), 0);
    }

    #[test]
    fn the_mod_saying_so_just_after_the_press_still_keeps_it() {
        let (mut g, t0) = (Gate::default(), Instant::now());
        g.apply(RIGHT_SHOULDER, [false; 2], t0);
        assert_eq!(
            g.apply(RIGHT_SHOULDER, [false, true], ms(t0, 50)),
            RIGHT_SHOULDER
        );
        assert_eq!(
            g.apply(RIGHT_SHOULDER, [false, true], ms(t0, 500)),
            RIGHT_SHOULDER
        );
    }

    #[test]
    fn the_hands_are_apart() {
        let (mut g, t0) = (Gate::default(), Instant::now());
        let both = LEFT_SHOULDER | RIGHT_SHOULDER;
        g.apply(both, [false, true], t0);
        assert_eq!(g.apply(both, [false, true], ms(t0, 200)), RIGHT_SHOULDER);
    }
}
