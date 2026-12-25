//! Ladders climbed with the hands (`climb_hands`).
//!
//! On a ladder a hand that closes its grip holds on; pulling it down climbs, pushing it up goes
//! down, by as much as the hand moved. The character's own climb does it: this only pushes the
//! left stick (the way the room walk does, `GAME_ROOM_STEP`) until the character has gone that
//! far. The player's own stick wins, and works as ever.

use core::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A grip holds from here, and lets go below the other.
const HOLD: f32 = 0.6;
const LET_GO: f32 = 0.4;
/// The climb starts when this much is owed, and stops at (nearly) nothing (m). The game climbs by
/// whole steps of up to half a metre: a hand that only shakes must not start one.
const START_M: f32 = 0.12;
const STOP_M: f32 = 0.01;
/// Never owes more than this (m): about one long pull.
const MOST_M: f32 = 0.6;
/// What a step went past the pull comes off the next pulls the same way, up to this (m).
const OVER_M: f32 = 0.35;
/// A hand that jumps more than this in one call was lost and found by the headset (m).
const JUMP_M: f32 = 0.25;
/// Pushed this long without the character moving: the ladder ends here.
const STUCK_US: u64 = 1_200_000;
const MOVED_M: f32 = 0.02;

pub struct Climb {
    /// Each hand's grip is closed.
    held: [bool; 2],
    /// Each hand's height on the last call (m, the headset's space).
    hand: [Option<f32>; 2],
    /// The hand that holds: the last one closed.
    by: Option<usize>,
    /// How far the character still has to go (m, up is more).
    owed: f32,
    /// How far the last step went past what was asked (m, up is more).
    over: f32,
    /// The character's height on the last call.
    ped: Option<f32>,
    /// Which way it is pushed now (1, 0, -1).
    push: f32,
    /// Which way it was pushed last.
    way: f32,
    moved_us: u64,
    /// Pulls that climbed, for the report.
    pub pulls: u32,
}

impl Climb {
    pub const fn new() -> Self {
        Self {
            held: [false; 2],
            hand: [None; 2],
            by: None,
            owed: 0.0,
            over: 0.0,
            ped: None,
            push: 0.0,
            way: 0.0,
            moved_us: 0,
            pulls: 0,
        }
    }

    /// Off the ladder, or the setting is off.
    pub fn leave(&mut self) {
        let pulls = self.pulls;
        *self = Self {
            pulls,
            ..Self::new()
        };
    }

    /// One call on the ladder: each hand's height and grip, and the character's height. The left
    /// stick's push ahead (1) or back (-1), if any.
    pub fn step(&mut self, now_us: u64, hands: [Option<(f32, f32)>; 2], ped: f32) -> Option<f32> {
        for (k, h) in hands.iter().enumerate() {
            let Some((at, grip)) = h.filter(|(a, g)| a.is_finite() && g.is_finite()) else {
                self.held[k] = false;
                self.hand[k] = None;
                continue;
            };
            let held = grip >= if self.held[k] { LET_GO } else { HOLD };
            if held && !self.held[k] {
                self.by = Some(k);
                self.hand[k] = None;
            }
            self.held[k] = held;
            if let (true, Some(was)) = (held && self.by == Some(k), self.hand[k]) {
                let pulled = was - at;
                if pulled.abs() < JUMP_M {
                    // A pull the same way as the last step pays first for what that went too far.
                    let paid = if pulled * self.over > 0.0 {
                        pulled.signum() * pulled.abs().min(self.over.abs())
                    } else {
                        0.0
                    };
                    self.over -= paid;
                    self.owed = (self.owed + pulled - paid).clamp(-MOST_M, MOST_M);
                }
            }
            self.hand[k] = Some(at);
        }
        if self.by.is_some_and(|k| !self.held[k]) {
            // The other hand may still hold.
            self.by = (0..2).find(|&k| self.held[k]);
        }
        if ped.is_finite() {
            if let Some(gone) = self.ped.map(|was| ped - was).filter(|_| self.way != 0.0) {
                // Only what goes the way it was pushed counts, also as the step ends by itself.
                let along = (gone * self.way).max(0.0);
                let due = (self.owed * self.way).max(0.0);
                self.owed -= along.min(due) * self.way;
                self.over =
                    (self.over + (along - along.min(due)) * self.way).clamp(-OVER_M, OVER_M);
                if gone.abs() > MOVED_M * 0.05 {
                    self.moved_us = now_us;
                }
            }
            self.ped = Some(ped);
        }
        if self.push != 0.0 && now_us.saturating_sub(self.moved_us) > STUCK_US {
            self.owed = 0.0;
        }
        let was = self.push;
        self.push = if self.owed * self.push > STOP_M {
            self.push
        } else if self.owed.abs() > START_M {
            self.owed.signum()
        } else {
            0.0
        };
        if self.push != 0.0 && self.push != was {
            if self.push != self.way {
                self.over = 0.0;
            }
            self.way = self.push;
            self.moved_us = now_us;
            self.pulls = self.pulls.wrapping_add(1);
        }
        (self.push != 0.0).then_some(self.push)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: u64 = 11_000;

    /// Moves the hand by `by` m over 40 calls while the character climbs at 1.5 m/s when pushed.
    fn pull(c: &mut Climb, now: &mut u64, z: &mut f32, hand: &mut f32, by: f32, grip: f32) {
        for i in 0..160 {
            if i < 40 {
                *hand += by / 40.0;
            }
            *now += DT;
            if let Some(p) = c.step(*now, [Some((*hand, 0.0)), Some((*hand, grip))], *z) {
                *z += p * 1.5 * 0.011;
            }
        }
    }

    #[test]
    fn a_pull_climbs_as_far_as_the_hand_went() {
        let (mut c, mut now, mut z, mut h) = (Climb::new(), 1, 60.0, 0.3);
        pull(&mut c, &mut now, &mut z, &mut h, -0.4, 1.0);
        assert!((z - 60.4).abs() < START_M + 0.02, "{z}");
        // The hand goes up open, takes the next rung, and pulls again.
        pull(&mut c, &mut now, &mut z, &mut h, 0.4, 0.0);
        assert!((z - 60.4).abs() < START_M + 0.02, "{z}");
        pull(&mut c, &mut now, &mut z, &mut h, -0.4, 1.0);
        assert!((z - 60.8).abs() < START_M + 0.02, "{z}");
        // Pushed up closed: down again.
        pull(&mut c, &mut now, &mut z, &mut h, 0.4, 1.0);
        assert!((z - 60.4).abs() < START_M + 0.04, "{z}");
    }

    #[test]
    fn a_step_too_far_comes_off_the_next_pull() {
        // The game ends the step it began: 0.5 m for any pull.
        let (mut c, mut now, mut z, mut left) = (Climb::new(), 1, 60.0f32, 0.0f32);
        let mut h = 1.5;
        let mut after = [0.0; 6];
        for a in &mut after {
            for i in 0..200 {
                if i < 30 {
                    h -= 0.2 / 30.0;
                }
                now += DT;
                let p = c.step(now, [None, Some((h, 1.0))], z);
                if left <= 0.0 && p == Some(1.0) {
                    left = 0.5;
                }
                if left > 0.0 {
                    z += 0.0125;
                    left -= 0.0125;
                }
            }
            *a = z - 60.0;
        }
        // 1.2 m pulled in all, never more than a step ahead of the hand.
        assert!((after[5] - 1.2).abs() < 0.36, "{after:?}");
    }

    #[test]
    fn open_or_still_hands_do_not_climb() {
        let (mut c, mut now, mut z, mut h) = (Climb::new(), 1, 60.0, 0.3);
        pull(&mut c, &mut now, &mut z, &mut h, -0.4, 0.2);
        pull(&mut c, &mut now, &mut z, &mut h, -0.08, 1.0);
        assert_eq!(z, 60.0);
    }

    #[test]
    fn it_gives_up_where_the_ladder_ends_and_forgets_on_leaving() {
        let mut c = Climb::new();
        let mut now = 1;
        let mut h = 0.5;
        let mut last = None;
        for i in 0..300 {
            if i < 30 {
                h -= 0.01;
            }
            now += DT;
            last = c.step(now, [None, Some((h, 1.0))], 60.0);
        }
        assert_eq!(last, None);
        h -= 0.2;
        assert_eq!(c.step(now + DT, [None, Some((h, 1.0))], 60.0), Some(1.0));
        c.leave();
        assert_eq!(c.step(now + 2 * DT, [None, Some((h, 1.0))], 60.0), None);
    }
}
