//! (0.5.36) B while the phone is out, on foot. The B that closes the phone is followed by about a
//! second and a half in which the phone still counts as out, and a second B at the end of it
//! crouches the player (tried in the game: pressed 1.15 to 1.5 s after the first). So a B
//! pressed that long after one that went to the game waits until it is over, and goes to the game
//! only if the phone is still held up (a step back in its menus).

use std::time::{Duration, Instant};

const FROM: Duration = Duration::from_millis(900);
const TO: Duration = Duration::from_millis(1700);
const PULSE: Duration = Duration::from_millis(120);

pub(crate) struct PhoneB {
    down: bool,
    /// This press goes to the game.
    given: bool,
    passed: [Option<Instant>; 6],
    waits: Option<Instant>,
    pulse: Option<Instant>,
}

impl PhoneB {
    pub(crate) const NEW: Self = Self {
        down: false,
        given: false,
        passed: [None; 6],
        waits: None,
        pulse: None,
    };

    fn pass(&mut self, now: Instant) {
        self.passed.rotate_right(1);
        self.passed[0] = Some(now);
    }

    /// Whether the game gets B now: `b` the controllers' button, `held` the phone is held up and
    /// not going away.
    pub(crate) fn step(&mut self, b: bool, held: bool, now: Instant) -> bool {
        if b && !self.down {
            let end = self
                .passed
                .iter()
                .flatten()
                .filter(|t| (FROM..TO).contains(&now.saturating_duration_since(**t)))
                .max()
                .map(|t| *t + TO);
            self.given = held && end.is_none();
            if self.given {
                self.pass(now);
            } else if held {
                self.waits = end;
            }
        }
        self.down = b;
        if self.waits.is_some_and(|t| now >= t) {
            self.waits = None;
            if held {
                self.pulse = Some(now + PULSE);
                self.pass(now);
            }
        }
        if !held {
            (self.given, self.waits, self.pulse) = (false, None, None);
        }
        held && (b && self.given || self.pulse.is_some_and(|t| now < t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B down for 100 ms at each of `at` (ms); the phone held up until `until`. When the game got B.
    fn run(at: &[u64], until: u64) -> Vec<u64> {
        let (mut p, t0) = (PhoneB::NEW, Instant::now());
        let (mut out, mut was) = (vec![], false);
        for ms in (0..6000).step_by(10) {
            let b = at.iter().any(|a| (*a..*a + 100).contains(&ms));
            let g = p.step(b, ms < until, t0 + Duration::from_millis(ms));
            if g && !was {
                out.push(ms);
            }
            was = g;
        }
        out
    }

    #[test]
    fn a_second_b_as_the_phone_goes_away_never_reaches_the_game() {
        for second in (1000..3000).step_by(50) {
            // Closed by the B at 0: held up for 1.35 s more.
            assert!(run(&[0, second], 1350).iter().all(|t| *t < 900), "{second}");
        }
        assert_eq!(run(&[0, 600, 1200, 1800], 1350), vec![0, 600]);
    }

    #[test]
    fn steps_back_in_the_menus_all_arrive() {
        assert_eq!(run(&[0, 500, 2500], 9000), vec![0, 500, 2500]);
        // One that falls in the wait arrives late.
        assert_eq!(run(&[0, 1200], 9000), vec![0, 1700]);
    }
}
