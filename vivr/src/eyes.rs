//! The camera on the character's eyes (`eye_follow`, 0.9.96): with the camera leading (lead.rs),
//! the camera stays attached at the eye point on the body, and the picture is moved (on the
//! viewport) from there to the eyes of the game's head bone, the head already turned to the view.
//! That shift follows the head bone through a critically damped spring per axis (the ped's axes:
//! x right, y ahead, z up), so the step's bounce does not shake the picture: up and down and to
//! the sides slowly, ahead and back fast (running, the head leans past the eye point and the
//! neck would show). A jump larger than [`SNAP_M`] (or a stance or vehicle change) is taken at
//! once.
//!
//! Pure math on `[f32; 3]` (no game access), so it is tested on its own.

/// A shift goal further than this from the shift now (m) is taken at once.
pub const SNAP_M: f32 = 0.6;
/// The longest step the spring takes at once (s).
const MAX_DT: f32 = 0.25;

/// `v` turned by the quaternion `q` (x, y, z, w).
pub fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let c1 = [
        y * v[2] - z * v[1],
        z * v[0] - x * v[2],
        x * v[1] - y * v[0],
    ];
    let c2 = [
        y * c1[2] - z * c1[1],
        z * c1[0] - x * c1[2],
        x * c1[1] - y * c1[0],
    ];
    [
        v[0] + 2.0 * (w * c1[0] + c2[0]),
        v[1] + 2.0 * (w * c1[1] + c2[1]),
        v[2] + 2.0 * (w * c1[2] + c2[2]),
    ]
}

/// The eyes of the head bone at `head` (the ped's axes) turned by `turn` (lead.rs
/// `view_turn`): `forward` ahead of it and `up` above it in the head's own axes, kept within
/// the same box as the fixed eye point (lead.rs `eye_point`).
pub fn turned_eye(head: [f32; 3], turn: [f32; 4], forward: f32, up: f32) -> [f32; 3] {
    let n: f32 = turn.iter().map(|v| v * v).sum();
    let turn = if n.is_finite() && (0.9..1.1).contains(&n) {
        turn
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let e = rotate(turn, [0.0, forward, up]);
    [
        (head[0] + e[0]).clamp(-0.5, 0.5),
        (head[1] + e[1]).clamp(-0.5, 0.9),
        (head[2] + e[2]).clamp(-0.2, 1.2),
    ]
}

/// The shift from the eye point to the eyes, followed by a critically damped spring per axis.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follow {
    pos: Option<[f32; 3]>,
    vel: [f32; 3],
    /// How many times a goal was taken at once.
    pub snaps: u32,
}

impl Follow {
    pub const NEW: Follow = Follow {
        pos: None,
        vel: [0.0; 3],
        snaps: 0,
    };

    /// Nothing followed any more (the count kept).
    pub fn forget(&mut self) {
        self.pos = None;
        self.vel = [0.0; 3];
    }

    /// The shift now.
    pub fn now(&self) -> [f32; 3] {
        self.pos.unwrap_or([0.0; 3])
    }

    /// One step towards `goal` after `dt` s, with the time constants `tau` (s; x side, y ahead,
    /// z up; 0: at once). `snap`: take the goal at once (stance or vehicle change).
    pub fn step(&mut self, goal: [f32; 3], dt: f32, tau: [f32; 3], snap: bool) -> [f32; 3] {
        if !goal.iter().all(|v| v.is_finite()) {
            return self.now();
        }
        let Some(pos) = self.pos else {
            self.pos = Some(goal);
            self.vel = [0.0; 3];
            return goal;
        };
        let d = [goal[0] - pos[0], goal[1] - pos[1], goal[2] - pos[2]];
        let far = libm::sqrtf(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) > SNAP_M;
        if snap || far {
            self.snaps += 1;
            self.pos = Some(goal);
            self.vel = [0.0; 3];
            return goal;
        }
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            0.0
        };
        let mut out = pos;
        for k in 0..3 {
            if !(tau[k] > 0.0) || !tau[k].is_finite() {
                out[k] = goal[k];
                self.vel[k] = 0.0;
                continue;
            }
            // x(t) = goal + (c1 + c2 t) e^(-w t), exact for any step.
            let w = 1.0 / tau[k];
            let c1 = pos[k] - goal[k];
            let c2 = self.vel[k] + w * c1;
            let e = libm::expf(-w * dt);
            out[k] = goal[k] + (c1 + c2 * dt) * e;
            self.vel[k] = (c2 - w * (c1 + c2 * dt)) * e;
            if !out[k].is_finite() || !self.vel[k].is_finite() {
                out[k] = goal[k];
                self.vel[k] = 0.0;
            }
        }
        self.pos = Some(out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAU: [f32; 3] = [0.35, 0.12, 0.25];

    fn near(a: [f32; 3], b: [f32; 3], e: f32) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= e)
    }

    #[test]
    fn level_head_puts_the_eyes_ahead_and_up() {
        let e = turned_eye([0.0, 0.0, 0.64], [0.0, 0.0, 0.0, 1.0], 0.10, 0.07);
        assert!(near(e, [0.0, 0.10, 0.71], 1e-5));
    }

    #[test]
    fn a_turned_head_carries_the_eyes_round() {
        // A quarter turn left about z (up): ahead (+y) becomes left (-x).
        let h = core::f32::consts::FRAC_PI_4;
        let q = [0.0, 0.0, libm::sinf(h), libm::cosf(h)];
        let e = turned_eye([0.0, 0.0, 0.64], q, 0.10, 0.0);
        assert!(near(e, [-0.10, 0.0, 0.64], 1e-5));
        // Looking down (pitch about x, negative): the eyes go forward and down.
        let p = -0.4_f32;
        let q = [libm::sinf(p), 0.0, 0.0, libm::cosf(p)];
        let e = turned_eye([0.0, 0.0, 0.64], q, 0.10, 0.07);
        assert!(e[2] < 0.64 + 0.07 && e[1] > 0.0);
    }

    #[test]
    fn a_bad_turn_counts_as_level() {
        let e = turned_eye([0.0, 0.0, 0.64], [0.0, 0.0, 0.0, 0.0], 0.10, 0.07);
        assert!(near(e, [0.0, 0.10, 0.71], 1e-5));
    }

    #[test]
    fn the_first_goal_is_taken_at_once() {
        let mut f = Follow::NEW;
        assert!(near(
            f.step([0.1, 0.2, 0.3], 0.016, TAU, false),
            [0.1, 0.2, 0.3],
            1e-6
        ));
        assert_eq!(f.snaps, 0);
    }

    #[test]
    fn it_settles_without_overshoot_ahead_faster_than_up() {
        let mut f = Follow::NEW;
        f.step([0.0; 3], 0.0, TAU, false);
        let goal = [0.2, 0.2, 0.2];
        let mut last = [0.0f32; 3];
        let mut at_200ms = [0.0f32; 3];
        for i in 1..=400 {
            let s = f.step(goal, 1.0 / 90.0, TAU, false);
            for k in 0..3 {
                assert!(s[k] <= goal[k] + 1e-6, "overshoot");
                assert!(s[k] + 1e-6 >= last[k], "went back");
            }
            last = s;
            if i == 18 {
                at_200ms = s;
            }
        }
        assert!(near(last, goal, 1e-3));
        // Ahead (tau 0.12) is further along than up (0.25), up than the side (0.35).
        assert!(at_200ms[1] > at_200ms[2] && at_200ms[2] > at_200ms[0]);
    }

    #[test]
    fn a_step_bounce_is_damped() {
        // The head bobbing 3 cm up and down twice a second: the picture moves far less.
        let mut f = Follow::NEW;
        f.step([0.0; 3], 0.0, TAU, false);
        let mut most = 0.0f32;
        for i in 0..400 {
            let t = i as f32 / 90.0;
            let z = 0.03 * libm::sinf(t * 2.0 * core::f32::consts::PI * 2.0);
            let s = f.step([0.0, 0.0, z], 1.0 / 90.0, TAU, false);
            if i > 90 {
                most = most.max(s[2].abs());
            }
        }
        assert!(most < 0.012, "bounce through: {most}");
    }

    #[test]
    fn a_far_jump_or_a_stance_change_is_taken_at_once() {
        let mut f = Follow::NEW;
        f.step([0.0; 3], 0.0, TAU, false);
        assert!(near(
            f.step([0.0, 0.0, -0.7], 0.016, TAU, false),
            [0.0, 0.0, -0.7],
            1e-6
        ));
        assert_eq!(f.snaps, 1);
        assert!(near(
            f.step([0.0, 0.1, -0.7], 0.016, TAU, true),
            [0.0, 0.1, -0.7],
            1e-6
        ));
        assert_eq!(f.snaps, 2);
    }

    #[test]
    fn bad_input_changes_nothing() {
        let mut f = Follow::NEW;
        f.step([0.1, 0.1, 0.1], 0.0, TAU, false);
        assert!(near(
            f.step([f32::NAN, 0.0, 0.0], 0.016, TAU, false),
            [0.1, 0.1, 0.1],
            1e-6
        ));
        let s = f.step([0.2, 0.2, 0.2], f32::INFINITY, TAU, false);
        assert!(s.iter().all(|v| v.is_finite()));
        // Tau 0: at once on that axis.
        let s = f.step([0.3, 0.3, 0.3], 0.016, [0.0, 0.12, 0.25], false);
        assert!((s[0] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn forget_starts_again_from_the_next_goal() {
        let mut f = Follow::NEW;
        f.step([0.1, 0.1, 0.1], 0.0, TAU, false);
        f.forget();
        assert_eq!(f.now(), [0.0; 3]);
        assert!(near(
            f.step([0.4, 0.0, 0.0], 0.016, TAU, false),
            [0.4, 0.0, 0.0],
            1e-6
        ));
    }
}
