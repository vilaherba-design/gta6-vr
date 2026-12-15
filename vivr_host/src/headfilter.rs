//! (0.5.18) The head pose given to the game, smoothed: a One-Euro filter (a low-pass whose
//! cut-off rises with the speed: still when the head is still, no lag when it moves) on the
//! orientation and the position, and a dead zone on the position (it is dragged along only once
//! the head is `dead_zone` metres from it). The game's camera, its shadows and its TAA then stay
//! quiet while the player looks at something; the picture is still sent with the pose it was
//! drawn with, and the runtime turns it to where the head really is.
//!
//! Idea and constants from larp-vr's head filter (GPL-3.0, github.com/egaliTechnology/larp-vr,
//! `crates/larp-gpu/src/vr/mod.rs`, v0.9.8: One-Euro on the camera's quaternion and position,
//! 1 cm dead zone); this code is our own.

use std::time::Instant;

use crate::math::Pose;

/// Jumps larger than these (a recentre, a lost and found tracking) are taken at once.
const JUMP_RAD: f32 = 0.35;
const JUMP_M: f32 = 0.35;

#[derive(Default)]
pub(crate) struct HeadFilter {
    q: Option<[f32; 4]>,
    p: Option<[f32; 3]>,
    hold: Option<[f32; 3]>,
    at: Option<Instant>,
}

/// The low-pass weight of a new sample `dt` seconds after the last, at `cutoff` Hz.
fn alpha(dt: f32, cutoff: f32) -> f32 {
    let tau = 1.0 / (std::f32::consts::TAU * cutoff);
    dt / (dt + tau)
}

fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    let mut q = [0.0f32; 4];
    for i in 0..4 {
        q[i] = a[i] + (s * b[i] - a[i]) * t;
    }
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 1e-6 && n.is_finite() {
        q.map(|x| x / n)
    } else {
        b
    }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl HeadFilter {
    /// Forget the past: the next pose is taken as it is.
    pub(crate) fn reset(&mut self) {
        *self = HeadFilter::default();
    }

    /// The pose to give the game for the head `pose` now (`placed`: its position is real).
    pub(crate) fn step(&mut self, pose: Pose, placed: bool, dead_zone: f32, now: Instant) -> Pose {
        let dt = self
            .at
            .map_or(0.011, |t| now.duration_since(t).as_secs_f32())
            .clamp(0.002, 0.1);
        self.at = Some(now);
        // Orientation: min. cut-off 3.5 Hz, rising 45 Hz per rad/s (larp-vr's camera filter).
        let q = match self.q {
            Some(f) => {
                let dot = f
                    .iter()
                    .zip(pose.q.iter())
                    .map(|(x, y)| x * y)
                    .sum::<f32>()
                    .abs()
                    .min(1.0);
                let angle = 2.0 * dot.acos();
                if angle > JUMP_RAD {
                    pose.q
                } else {
                    nlerp(
                        f,
                        pose.q,
                        alpha(dt, 3.5 + 45.0 * angle / dt).clamp(0.12, 1.0),
                    )
                }
            }
            None => pose.q,
        };
        self.q = Some(q);
        if !placed {
            self.p = None;
            self.hold = None;
            return Pose { q, p: pose.p };
        }
        // Position: min. cut-off 1.5 Hz, rising 20 Hz per m/s.
        let p = match self.p {
            Some(f) => {
                let d = dist(f, pose.p);
                if d > JUMP_M {
                    self.hold = None;
                    pose.p
                } else {
                    let a = alpha(dt, 1.5 + 20.0 * d / dt).clamp(0.05, 1.0);
                    [
                        f[0] + (pose.p[0] - f[0]) * a,
                        f[1] + (pose.p[1] - f[1]) * a,
                        f[2] + (pose.p[2] - f[2]) * a,
                    ]
                }
            }
            None => pose.p,
        };
        self.p = Some(p);
        // The dead zone: what is given is dragged along by the filtered position once it is
        // farther than `dead_zone` from it.
        let held = match self.hold {
            Some(h) if dead_zone > 0.0 => {
                let d = dist(h, p);
                if d > dead_zone {
                    let s = (d - dead_zone) / d;
                    [
                        h[0] + (p[0] - h[0]) * s,
                        h[1] + (p[1] - h[1]) * s,
                        h[2] + (p[2] - h[2]) * s,
                    ]
                } else {
                    h
                }
            }
            _ => p,
        };
        self.hold = Some(held);
        Pose { q, p: held }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn still_head_stays_and_jumps_pass() {
        let mut f = HeadFilter::default();
        let t0 = Instant::now();
        let a = Pose {
            q: [0.0, 0.0, 0.0, 1.0],
            p: [0.0, 1.6, 0.0],
        };
        assert_eq!(f.step(a, true, 0.01, t0).p, a.p);
        // 5 mm of tremor: inside the dead zone.
        let b = Pose {
            q: a.q,
            p: [0.005, 1.6, 0.0],
        };
        let out = f.step(b, true, 0.01, t0 + Duration::from_millis(11));
        assert_eq!(out.p, a.p);
        // A recentre-sized jump is taken at once (less the dead zone).
        let c = Pose {
            q: a.q,
            p: [1.0, 1.6, 0.0],
        };
        let out = f.step(c, true, 0.01, t0 + Duration::from_millis(22));
        assert!((out.p[0] - 1.0).abs() < 1e-6);
    }
}
