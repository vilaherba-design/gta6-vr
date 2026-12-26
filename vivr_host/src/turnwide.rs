//! (0.5.52) A wider view while the head turns (`square_turn_ms`). A picture reaches the eyes some
//! hundredths of a second after the head pose it was drawn with; with the head turning fast the
//! eye on that side looks past the picture's edge, and black shows there. So the view asked of the
//! game grows with the head's turn, by what the head will have turned meanwhile, and goes back
//! once the head is quiet. The head pose itself is not touched.
//!
//! In steps, not little by little: each change is one frame in which the pictures of before are of
//! less use (the other eye's gaps, `capture.rs`), and a step up covers the whole turn at once.

use crate::math::Pose;

/// The steps over the usual view, in degrees to each side.
const STEP_DEG: f32 = 5.5;
/// No wider than this to a side (degrees): beyond, the pixels are spread too thin.
const SIDE_MOST_DEG: f32 = 70.0;
/// A little more than the turn itself (degrees).
const SPARE_DEG: f32 = 0.5;
/// How long the turn must ask for less before the view narrows (s).
const HOLD_S: f32 = 0.4;
/// The speed is measured over at least this long (s): the poses of single headset frames tremble.
const OVER_S: f32 = 0.02;
/// Poses further apart (s), or a faster turn (degrees a second), are not a head's turn.
const GAP_S: f32 = 0.2;
const RATE_MOST: f32 = 900.0;

#[derive(Default)]
pub(crate) struct TurnWide {
    /// The pose the speed is measured from, and its time (ns).
    from: Option<([f32; 4], i64)>,
    /// The last speed (degrees a second, to a side); not known just after a gap.
    rate: Option<f32>,
    /// The step in use, and since when less is asked (ns).
    step: u32,
    less_since: Option<i64>,
    /// Times the view was widened, for the log.
    pub times: u32,
}

/// How far (degrees) the view turned to a side from `a` to `b`: up and down, and the head's tilt,
/// do not count.
fn turned_deg(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ahead = crate::math::rotate(b, [0.0, 0.0, -1.0]);
    let back = [-a[0], -a[1], -a[2], a[3]];
    let v = crate::math::rotate(back, ahead);
    v[0].atan2(-v[2]).to_degrees()
}

impl TurnWide {
    /// The head's pose for the time `at_ns`. How far it may turn to a side in `ahead_s` (degrees),
    /// with the speed it has and is gaining.
    fn lead_deg(&mut self, head: Option<Pose>, at_ns: i64, ahead_s: f32) -> f32 {
        let Some(q) = head.map(|h| h.q) else {
            self.from = None;
            self.rate = None;
            return 0.0;
        };
        let mut gain = 0.0;
        match self.from {
            None => self.from = Some((q, at_ns)),
            Some((was, t)) => {
                let dt = (at_ns - t) as f32 / 1e9;
                if !(0.0..GAP_S).contains(&dt) {
                    self.from = Some((q, at_ns));
                    self.rate = None;
                } else if dt >= OVER_S {
                    let rate = turned_deg(was, q) / dt;
                    self.from = Some((q, at_ns));
                    if rate.is_nan() || rate.abs() >= RATE_MOST {
                        self.rate = None;
                        return 0.0;
                    }
                    if let Some(old) = self.rate.filter(|old| rate * old >= 0.0) {
                        gain = ((rate.abs() - old.abs()) / dt).max(0.0);
                    }
                    self.rate = Some(rate);
                }
            }
        }
        self.rate.map_or(0.0, f32::abs) * ahead_s + 0.5 * gain * ahead_s * ahead_s
    }

    /// No view of the headset's own now: the next one starts with the head taken as still.
    pub(crate) fn reset(&mut self) {
        self.from = None;
        self.rate = None;
        self.step = 0;
        self.less_since = None;
    }

    /// The tangent to a side the view should reach now: `usual` (a tangent, what is drawn with the
    /// head still), or more in a turn, for eyes that see up to the tangent `side`. `ahead_ms`: how
    /// long a picture takes to the eyes, and stays there; 0: always `usual`.
    pub(crate) fn step(
        &mut self,
        head: Option<Pose>,
        at_ns: i64,
        side: f32,
        usual: f32,
        ahead_ms: f32,
    ) -> f32 {
        let lead = self.lead_deg(head, at_ns, ahead_ms / 1000.0);
        let base = usual.atan().to_degrees();
        let most = ((SIDE_MOST_DEG - base) / STEP_DEG).ceil().max(0.0) as u32;
        let over = side.atan().to_degrees() + lead + SPARE_DEG - base;
        // (Not for the spare alone: with no turn the view is the usual one, whatever its margin.)
        let want = if ahead_ms > 0.0 && lead > SPARE_DEG && over > 0.0 {
            ((over / STEP_DEG).ceil() as u32).min(most)
        } else {
            0
        };
        if want >= self.step {
            if want > self.step && self.step == 0 {
                self.times = self.times.wrapping_add(1);
            }
            self.step = want;
            self.less_since = None;
        } else {
            let since = *self.less_since.get_or_insert(at_ns);
            if (at_ns - since) as f32 / 1e9 >= HOLD_S || head.is_none() {
                self.step = want;
                self.less_since = None;
            }
        }
        if self.step == 0 {
            return usual;
        }
        (base + STEP_DEG * self.step as f32)
            .min(SIDE_MOST_DEG)
            .to_radians()
            .tan()
            .max(usual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a Quest 3's eye sees to its outer side, and the usual margin.
    const SIDE: f32 = 1.376;
    const USUAL: f32 = SIDE * 1.2;

    fn yaw(deg: f32) -> Option<Pose> {
        Some(Pose {
            q: crate::math::from_yaw(deg.to_radians()),
            p: [0.0; 3],
        })
    }

    /// Runs the head along `yaw_at` (degrees at a time in s) at 90 Hz; the half width (degrees)
    /// asked for at each time.
    fn run(until: f32, yaw_at: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
        let mut w = TurnWide::default();
        (0..(until * 90.0) as i64)
            .map(|k| {
                let t = k as f32 / 90.0;
                let ns = k * 1_000_000_000 / 90;
                let tan = w.step(yaw(yaw_at(t)), ns, SIDE, USUAL, 80.0);
                (t, tan.atan().to_degrees())
            })
            .collect()
    }

    #[test]
    fn a_quiet_or_slow_head_keeps_the_usual_view() {
        let usual = USUAL.atan().to_degrees();
        for (_, deg) in run(3.0, |t| 0.05 * (t * 40.0).sin()) {
            assert!((deg - usual).abs() < 1e-3, "{deg}");
        }
        for (_, deg) in run(3.0, |t| 30.0 * t) {
            assert!((deg - usual).abs() < 1e-3, "{deg}");
        }
    }

    #[test]
    fn a_turn_widens_it_at_once_and_it_comes_back_after() {
        // Half a second still, 80 degrees at 120 a second (either way), and still again.
        for way in [1.0, -1.0] {
            let seen = run(2.5, |t| way * ((t - 0.5) * 120.0).clamp(0.0, 80.0));
            let side = SIDE.atan().to_degrees();
            for (t, deg) in &seen {
                if (0.56..1.16).contains(t) {
                    assert!(*deg >= side + 120.0 * 0.08, "{t}: {deg}");
                }
                assert!(*deg <= SIDE_MOST_DEG + 1e-3);
            }
            let usual = USUAL.atan().to_degrees();
            assert!((seen.first().unwrap().1 - usual).abs() < 1e-3);
            assert!((seen.last().unwrap().1 - usual).abs() < 1e-3);
            // Few changes: each costs a little.
            let changes = seen.windows(2).filter(|w| w[0].1 != w[1].1).count();
            assert!(changes <= 4, "{changes}");
        }
    }

    #[test]
    fn looking_up_or_tilting_the_head_is_no_turn_to_a_side() {
        let mut w = TurnWide::default();
        for k in 0..200i64 {
            let a = (k as f32 * 1.5).to_radians() * 0.5;
            let q = if k < 60 {
                [a.sin(), 0.0, 0.0, a.cos()]
            } else {
                [0.0, 0.0, a.sin(), a.cos()]
            };
            if k == 60 {
                w = TurnWide::default();
            }
            let head = Some(Pose { q, p: [0.0; 3] });
            assert_eq!(w.step(head, k * 11_111_111, SIDE, USUAL, 80.0), USUAL);
        }
    }

    #[test]
    fn off_lost_or_jumping_it_is_the_usual_view() {
        let mut w = TurnWide::default();
        for k in 0..100i64 {
            let head = yaw(k as f32 * 3.0);
            assert_eq!(w.step(head, k * 11_111_111, SIDE, USUAL, 0.0), USUAL);
        }
        // A recentre: 90 degrees in one frame.
        let mut w = TurnWide::default();
        for k in 0..100i64 {
            let head = yaw(if k < 50 { 0.0 } else { 90.0 });
            assert_eq!(w.step(head, k * 11_111_111, SIDE, USUAL, 80.0), USUAL);
        }
        // Lost in the middle of a turn.
        let mut w = TurnWide::default();
        for k in 0..50i64 {
            w.step(yaw(k as f32 * 2.0), k * 11_111_111, SIDE, USUAL, 80.0);
        }
        assert!(w.step(yaw(100.0), 50 * 11_111_111, SIDE, USUAL, 80.0) > USUAL);
        assert_eq!(w.step(None, 51 * 11_111_111, SIDE, USUAL, 80.0), USUAL);
        // The clock going back.
        assert_eq!(w.step(yaw(0.0), 0, SIDE, USUAL, 80.0), USUAL);
    }
}
