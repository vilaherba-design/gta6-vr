//! (0.5.41) Steering by hand (`wheel_hand`): in a vehicle, the right grip takes hold of the wheel
//! and the hand turns it. The wheel is taken to be a circle before the player: its middle on the
//! line the head looks along, and the hand on its rim (at the side, or on the upper part when
//! nearer the middle). Let go of, it is the stick's again. The left hand stays free for the gun.
//!
//! The game itself turns the drawn wheel, and the hands on it.

/// The least the rim is from the middle (m).
const RIM_M: f32 = 0.17;
/// Nearer the middle than this (m) the hand says nothing about the turn.
const HUB_M: f32 = 0.05;
/// The turn that is the stick's whole push, and what is let pass as still (degrees).
const FULL_DEG: f32 = 80.0;
const STILL_DEG: f32 = 3.0;
/// The grip closes and opens.
const CLOSED: f32 = 0.6;
const OPEN: f32 = 0.4;

#[derive(Clone, Copy, Debug)]
struct Held {
    /// The middle of the wheel (OpenXR LOCAL, m) and the way to the right, level.
    middle: [f32; 3],
    right: [f32; 2],
    /// Where the hand was last on the rim, and how far it has gone since it took hold (radians,
    /// clockwise).
    at: f32,
    turned: f32,
}

#[derive(Default)]
pub(crate) struct Wheel {
    held: Option<Held>,
    closed: bool,
}

/// The hand from the middle: to the right, up.
fn on_rim(h: &Held, hand: [f32; 3]) -> [f32; 2] {
    let d = [hand[0] - h.middle[0], hand[2] - h.middle[2]];
    [d[0] * h.right[0] + d[1] * h.right[1], hand[1] - h.middle[1]]
}

impl Wheel {
    /// One headset frame: the head (place, and its forward: x, z), the right hand and its grip,
    /// and whether the player drives. The stick's push it stands for while the wheel is held.
    pub(crate) fn step(
        &mut self,
        driving: bool,
        head: Option<([f32; 3], [f32; 2])>,
        hand: Option<[f32; 3]>,
        grip: f32,
    ) -> Option<i16> {
        let was = self.closed;
        self.closed = grip >= if was { OPEN } else { CLOSED };
        if !driving || !self.closed {
            self.held = None;
            return None;
        }
        let hand = hand.filter(|h| h.iter().all(|v| v.is_finite()));
        // A hand lost for a moment keeps the wheel where it was.
        let Some(hand) = hand else {
            return self.held.map(|h| push(h.turned));
        };
        if !was {
            self.held = head.and_then(|(at, f)| take(at, f, hand));
        }
        let h = self.held.as_mut()?;
        let [x, y] = on_rim(h, hand);
        if x.hypot(y) > HUB_M {
            // Clockwise as the player sees it.
            let now = x.atan2(y);
            let mut d = now - h.at;
            if d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            } else if d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            h.at = now;
            h.turned += d;
        }
        Some(push(h.turned))
    }
}

/// The hand closes: where the wheel is.
fn take(head: [f32; 3], forward: [f32; 2], hand: [f32; 3]) -> Option<Held> {
    let n = forward[0].hypot(forward[1]);
    if !(n > 0.2) || !head.iter().all(|v| v.is_finite()) {
        return None;
    }
    let f = [forward[0] / n, forward[1] / n];
    // OpenXR: ahead is -Z, the right +X.
    let right = [-f[1], f[0]];
    let side = (hand[0] - head[0]) * right[0] + (hand[2] - head[2]) * right[1];
    let up = if side.abs() < RIM_M {
        (RIM_M * RIM_M - side * side).sqrt()
    } else {
        0.0
    };
    let middle = [
        hand[0] - right[0] * side,
        hand[1] - up,
        hand[2] - right[1] * side,
    ];
    Some(Held {
        middle,
        right,
        at: side.atan2(up),
        turned: 0.0,
    })
}

/// The turn (radians, clockwise) as the stick's push.
fn push(turned: f32) -> i16 {
    let deg = turned.to_degrees();
    let part = ((deg.abs() - STILL_DEG) / (FULL_DEG - STILL_DEG)).clamp(0.0, 1.0);
    (32767.0 * part * deg.signum()) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: Option<([f32; 3], [f32; 2])> = Some(([0.0, 1.2, 0.0], [0.0, -1.0]));

    fn rim(deg: f32, r: f32) -> Option<[f32; 3]> {
        let a = deg.to_radians();
        Some([r * a.sin(), 0.8 + r * a.cos(), -0.4])
    }

    #[test]
    fn the_hand_turns_the_wheel_both_ways_and_past_half_a_turn() {
        for r in [0.17, 0.22] {
            let mut w = Wheel::default();
            assert_eq!(w.step(true, HEAD, rim(90.0, r), 0.0), None);
            assert_eq!(w.step(true, HEAD, rim(90.0, r), 1.0), Some(0));
            let half = w.step(true, HEAD, rim(131.5, r), 1.0).unwrap();
            assert!((half - 16383).abs() < 300, "{half}");
            assert_eq!(w.step(true, HEAD, rim(179.0, r), 1.0), Some(32767));
            assert_eq!(w.step(true, HEAD, rim(200.0, r), 1.0), Some(32767));
            assert!(w.step(true, HEAD, rim(91.0, r), 1.0).unwrap().abs() < 10);
            assert_eq!(w.step(true, HEAD, rim(5.0, r), 1.0), Some(-32767));
            // Let go of: the stick's again.
            assert_eq!(w.step(true, HEAD, rim(5.0, r), 0.1), None);
        }
    }

    #[test]
    fn taken_at_the_top_and_looking_to_a_side() {
        let mut w = Wheel::default();
        // At the top of the wheel, a little to the right.
        let top = 0.8 + (0.17f32 * 0.17 - 0.05 * 0.05).sqrt();
        assert_eq!(w.step(true, HEAD, Some([0.05, top, -0.4]), 1.0), Some(0));
        assert!(w.step(true, HEAD, rim(60.0, 0.17), 1.0).unwrap() > 10000);
        // The player faces +X: the right is +Z.
        let mut w = Wheel::default();
        let east = Some(([0.0, 1.2, 0.0], [1.0, 0.0]));
        assert_eq!(w.step(true, east, Some([0.4, 0.8, 0.2]), 1.0), Some(0));
        assert!(w.step(true, east, Some([0.4, 0.7, 0.17]), 1.0).unwrap() > 5000);
    }

    #[test]
    fn not_out_of_a_vehicle_nor_with_the_grip_closed_from_before() {
        let mut w = Wheel::default();
        assert_eq!(w.step(false, HEAD, rim(90.0, 0.2), 1.0), None);
        // Getting in with the grip closed: only once it is closed anew.
        assert_eq!(w.step(true, HEAD, rim(90.0, 0.2), 1.0), None);
        assert_eq!(w.step(true, HEAD, None, 0.0), None);
        assert_eq!(w.step(true, HEAD, rim(90.0, 0.2), 1.0), Some(0));
        // The hand is lost for a moment.
        let on = w.step(true, HEAD, rim(130.0, 0.2), 1.0);
        assert_eq!(w.step(true, HEAD, None, 1.0), on);
    }
}
