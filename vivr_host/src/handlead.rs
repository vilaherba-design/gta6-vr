//! (0.5.123) `hands_ahead`: the picture shows the hands where the controllers were when the game was
//! given them, some headset frames before (the head has not that delay: the runtime turns the picture
//! to where it is now). Here the mod gets them where the runtime expects them when the picture is
//! shown. The expectation also makes the trembling of a still hand larger, so a hand that hardly
//! moves keeps its own place.

use crate::cuts::{angle_deg, distance};
use crate::math::Pose;

/// Longer than this nothing can tell where a hand will be (seconds).
const MOST: f32 = 0.07;
/// Between these a hand goes from its own place to the expected one (metres, degrees).
const MOVED_M: (f32, f32) = (0.002, 0.010);
const MOVED_DEG: (f32, f32) = (0.5, 2.5);
/// Farther than this it is no movement of a hand in that time, but a lost controller.
const LOST_M: f32 = 0.6;
const LOST_DEG: f32 = 90.0;

/// How old the pictures are that the headset shows (seconds, smoothed).
#[derive(Default)]
pub(crate) struct Delay(f32);

impl Delay {
    /// A picture is shown this long after its pose was given to the game.
    pub(crate) fn saw(&mut self, seconds: f32) {
        // (A stall of the game is not its usual delay.)
        if (0.0..0.25).contains(&seconds) {
            self.0 += (seconds - self.0) * 0.05;
        }
    }
    /// How far ahead to ask for the hands (seconds; 0: not at all), for a share of the delay.
    pub(crate) fn ahead(&self, share: f32) -> f32 {
        (self.0 * share).clamp(0.0, MOST)
    }
}

fn step((from, to): (f32, f32), x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The place to give the game, of the hand's place for now and the one expected.
pub(crate) fn lead(now: Pose, expected: Pose) -> Pose {
    let (way, turn) = (distance(now.p, expected.p), angle_deg(now.q, expected.q));
    // (Not a number: the same way out.)
    if !(way < LOST_M && turn < LOST_DEG) {
        return now;
    }
    let t = step(MOVED_M, way).max(step(MOVED_DEG, turn));
    let same = now
        .q
        .iter()
        .zip(&expected.q)
        .map(|(a, b)| a * b)
        .sum::<f32>();
    let side = if same < 0.0 { -1.0 } else { 1.0 };
    let q: [f32; 4] = std::array::from_fn(|i| now.q[i] + (side * expected.q[i] - now.q[i]) * t);
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    Pose {
        q: q.map(|v| v / long),
        p: std::array::from_fn(|i| now.p[i] + (expected.p[i] - now.p[i]) * t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, deg: f32) -> Pose {
        let (s, c) = (deg.to_radians() * 0.5).sin_cos();
        Pose {
            q: [0.0, s, 0.0, c],
            p: [x, 1.0, -0.4],
        }
    }

    #[test]
    fn a_still_hand_keeps_its_place_and_one_that_moves_goes_ahead() {
        assert_eq!(lead(at(0.0, 0.0), at(0.0015, 0.3)).p[0], 0.0);
        let far = lead(at(0.0, 0.0), at(0.05, 0.0));
        assert!((far.p[0] - 0.05).abs() < 1e-6);
        // Turned only: both go.
        let turned = lead(at(0.0, 0.0), at(0.001, 20.0));
        assert!(angle_deg(turned.q, at(0.0, 20.0).q) < 0.1);
        // No step on the way, and always a turn.
        let mut last = 0.0;
        for i in 0..200 {
            let got = lead(at(0.0, 0.0), at(i as f32 * 1e-4, 0.0)).p[0];
            assert!(got >= last && got - last < 4e-4, "{i}: {last} {got}");
            last = got;
        }
        assert!(crate::math::is_unit(lead(at(0.0, 0.0), at(0.004, 1.0)).q));
    }

    #[test]
    fn the_same_turn_written_the_other_way_round_is_no_turn() {
        let other = Pose {
            q: at(0.0, 10.0).q.map(|v| -v),
            ..at(0.05, 0.0)
        };
        let got = lead(at(0.0, 10.0), other);
        assert!(angle_deg(got.q, at(0.0, 10.0).q) < 0.1);
    }

    #[test]
    fn a_lost_controller_is_not_followed() {
        let now = at(0.0, 0.0);
        assert_eq!(lead(now, at(0.9, 0.0)).p, now.p);
        assert_eq!(lead(now, at(f32::NAN, 0.0)).p, now.p);
    }

    #[test]
    fn the_delay_is_smoothed_and_has_an_end() {
        let mut d = Delay::default();
        assert_eq!(d.ahead(1.0), 0.0);
        for _ in 0..200 {
            d.saw(0.05);
        }
        d.saw(3.0);
        assert!((d.ahead(1.0) - 0.05).abs() < 1e-3 && (d.ahead(0.5) - 0.025).abs() < 1e-3);
        for _ in 0..200 {
            d.saw(0.2);
        }
        assert_eq!(d.ahead(1.0), MOST);
    }
}
