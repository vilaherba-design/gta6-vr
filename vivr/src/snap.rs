//! Snap turn (`snap_turn`, degrees; 0 = the game's smooth turn): on foot with the headset, a
//! flick of the right controller's stick turns the view by a fixed step at once, as VR games do
//! for comfort, instead of the smooth turn that makes many players sick.
//!
//! The view's heading is the game's gameplay camera's (the body: what the stick turns and what
//! the game walks the player along) plus the head. So the game's own camera must really turn,
//! or a walk ahead would no longer go where the player looks. While the mod asks for it
//! (`GAME_SNAP` in the shared game block, host 0.4.3 or later), the host keeps the right stick's
//! sideways push from the game and gives it the push the mod asks for instead (`turn_rx`). A
//! flick starts a turn: the mod pushes the stick fully to that side until the game's camera has
//! turned by the step (less what it went on turning by itself after the last turn), then lets go
//! and waits until the camera has settled. All that time the view keeps the heading it had (the
//! head still turns it), then jumps to where the game's camera came to rest: one jump, no
//! smooth turn seen.
//!
//! The stick comes from the host (the right controller's, in the hands block); the mod cannot
//! read it from the game, which no longer sees it.

/// A push of the stick further than this (0 to 1) to a side starts a turn.
pub const FLICK: f32 = 0.65;
/// The stick must come back below this before the next flick counts.
pub const REARM: f32 = 0.30;
/// A turn that has not reached the step in this long stops pushing (a wall, a menu).
pub const TURN_MAX_US: u64 = 700_000;
/// After the push, the camera counts as settled once a call turns it less than this (radians)...
pub const SETTLE_EPS: f32 = 0.004;
/// ...or after this long.
pub const SETTLE_MAX_US: u64 = 300_000;
/// The coast learned (radians) is kept within this.
const COAST_MAX: f32 = 0.35;

/// The stick's push the game is given while turning (XInput's full push).
pub const PUSH: i16 = 32767;

/// The heading `a - b`, from -pi to pi.
pub fn wrap(a: f32) -> f32 {
    let tau = core::f32::consts::TAU;
    let mut d = libm::fmodf(a, tau);
    if d > core::f32::consts::PI {
        d -= tau;
    } else if d < -core::f32::consts::PI {
        d += tau;
    }
    d
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    /// Pushing the stick to `dir` (-1 left, 1 right) since `since_us`, from the camera's heading
    /// `start`; the view stays at `shown`.
    Turning {
        dir: i8,
        start: f32,
        shown: f32,
        since_us: u64,
    },
    /// Let go at `pushed` (the camera's heading then) at `since_us`; the view stays at `shown`.
    Settling {
        shown: f32,
        start: f32,
        pushed: f32,
        last: f32,
        since_us: u64,
        turn_us: u64,
    },
}

/// What one call does: the heading to show for the body (instead of the camera's), and the
/// stick's sideways push the game is given (`None`: the mod does not hold the stick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Out {
    pub body_yaw: f32,
    pub turn_rx: Option<i16>,
}

/// One finished turn, for the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done {
    /// The step asked for, how far the camera turned in all (degrees), with how much of it after
    /// the push (degrees); how long the push and the settling took (ms).
    pub step_deg: f32,
    pub turned_deg: f32,
    pub coast_deg: f32,
    pub push_ms: u32,
    pub settle_ms: u32,
    /// The push stopped at [`TURN_MAX_US`] before the step.
    pub cut: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Snap {
    phase: Phase,
    armed: bool,
    /// How far the camera went on turning after the last pushes let go (radians, averaged): the
    /// next push lets go that much before the step.
    coast: f32,
    /// A turn finished on this call (the caller logs it).
    pub done: Option<Done>,
}

impl Snap {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            armed: false,
            coast: 0.0,
            done: None,
        }
    }

    /// Whether a turn is under way (the view is held).
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Off (VR off, in a vehicle, setting off, no stick from the host): the view is the camera's.
    /// A flick held from before does not count when it comes back on.
    pub fn off(&mut self) {
        self.phase = Phase::Idle;
        self.armed = false;
    }

    /// One call: `cam_yaw` the game's camera's heading now, `stick_x` the right stick's sideways
    /// push (-1 left to 1 right), `step` the turn (radians, above 0).
    pub fn step(&mut self, now_us: u64, cam_yaw: f32, stick_x: f32, step: f32) -> Out {
        self.done = None;
        let x = if stick_x.is_finite() { stick_x } else { 0.0 };
        match self.phase {
            Phase::Idle => {
                if self.armed && x.abs() > FLICK && cam_yaw.is_finite() {
                    self.armed = false;
                    let dir = if x > 0.0 { 1 } else { -1 };
                    self.phase = Phase::Turning {
                        dir,
                        start: cam_yaw,
                        shown: cam_yaw,
                        since_us: now_us,
                    };
                    return Out {
                        body_yaw: cam_yaw,
                        turn_rx: Some(PUSH * i16::from(dir)),
                    };
                }
                if x.abs() < REARM {
                    self.armed = true;
                }
                Out {
                    body_yaw: cam_yaw,
                    turn_rx: Some(0),
                }
            }
            Phase::Turning {
                dir,
                start,
                shown,
                since_us,
            } => {
                if x.abs() < REARM {
                    self.armed = true;
                }
                let turned = wrap(cam_yaw - start).abs();
                let took = now_us.saturating_sub(since_us);
                let enough = turned >= (step - self.coast).max(step * 0.5);
                if enough || took >= TURN_MAX_US || !cam_yaw.is_finite() {
                    self.phase = Phase::Settling {
                        shown,
                        start,
                        pushed: cam_yaw,
                        last: cam_yaw,
                        since_us: now_us,
                        turn_us: took,
                    };
                    return Out {
                        body_yaw: shown,
                        turn_rx: Some(0),
                    };
                }
                Out {
                    body_yaw: shown,
                    turn_rx: Some(PUSH * i16::from(dir)),
                }
            }
            Phase::Settling {
                shown,
                start,
                pushed,
                last,
                since_us,
                turn_us,
            } => {
                if x.abs() < REARM {
                    self.armed = true;
                }
                let moved = wrap(cam_yaw - last).abs();
                let took = now_us.saturating_sub(since_us);
                if (moved < SETTLE_EPS && took > 0) || took >= SETTLE_MAX_US || !cam_yaw.is_finite()
                {
                    let coast = wrap(cam_yaw - pushed).abs();
                    let cut = wrap(pushed - start).abs() < (step - self.coast).max(step * 0.5);
                    if cam_yaw.is_finite() && !cut {
                        // Learn the coast slowly: one odd turn (a wall) must not throw the next.
                        self.coast =
                            (self.coast * 0.6 + coast * 0.4).clamp(0.0, COAST_MAX.min(step * 0.5));
                    }
                    self.done = Some(Done {
                        step_deg: step.to_degrees(),
                        turned_deg: wrap(cam_yaw - start).abs().to_degrees(),
                        coast_deg: coast.to_degrees(),
                        push_ms: (turn_us / 1000) as u32,
                        settle_ms: (took / 1000) as u32,
                        cut,
                    });
                    self.phase = Phase::Idle;
                    return Out {
                        body_yaw: if cam_yaw.is_finite() { cam_yaw } else { shown },
                        turn_rx: Some(0),
                    };
                }
                self.phase = Phase::Settling {
                    shown,
                    start,
                    pushed,
                    last: cam_yaw,
                    since_us,
                    turn_us,
                };
                Out {
                    body_yaw: shown,
                    turn_rx: Some(0),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f32 = 0.5236; // 30 degrees
    const FRAME: u64 = 40_000;

    /// A game camera that turns at `rate` rad/s while pushed and coasts `coast` rad after.
    struct Cam {
        yaw: f32,
        rate: f32,
        coast_left: f32,
        coast: f32,
        pushed: bool,
    }

    impl Cam {
        fn tick(&mut self, rx: Option<i16>) {
            let dt = FRAME as f32 / 1e6;
            match rx {
                Some(r) if r != 0 => {
                    self.yaw -= self.rate * dt * f32::from(r.signum());
                    self.pushed = true;
                    self.coast_left = self.coast * f32::from(r.signum());
                }
                _ => {
                    if self.pushed {
                        let c = self.coast_left;
                        self.yaw -= c * 0.5;
                        self.coast_left -= c * 0.5;
                        if self.coast_left.abs() < 1e-4 {
                            self.pushed = false;
                        }
                    }
                }
            }
        }
    }

    fn run(s: &mut Snap, cam: &mut Cam, sticks: &[f32]) -> (Vec<f32>, Vec<Done>) {
        let mut shown = Vec::new();
        let mut done = Vec::new();
        let mut t = 1_000_000;
        let mut rx = None;
        for &x in sticks {
            cam.tick(rx);
            let o = s.step(t, cam.yaw, x, STEP);
            shown.push(o.body_yaw);
            rx = o.turn_rx;
            if let Some(d) = s.done {
                done.push(d);
            }
            t += FRAME;
        }
        (shown, done)
    }

    #[test]
    fn a_flick_turns_the_view_in_one_jump() {
        let mut s = Snap::new();
        let mut cam = Cam {
            yaw: 0.0,
            rate: 4.0,
            coast_left: 0.0,
            coast: 0.0,
            pushed: false,
        };
        let mut sticks = vec![0.0; 2];
        sticks.extend([1.0; 3]);
        sticks.extend([0.0; 20]);
        let (shown, done) = run(&mut s, &mut cam, &sticks);
        assert_eq!(done.len(), 1, "{done:?}");
        // The view holds, then jumps once: every value is the start or the end.
        let end = *shown.last().unwrap();
        assert!(shown.iter().all(|v| *v == 0.0 || *v == end), "{shown:?}");
        let jumped = wrap(end).abs();
        assert!((jumped - STEP).abs() < 0.2, "{jumped}");
        assert!(!s.busy());
    }

    #[test]
    fn holding_the_stick_turns_only_once() {
        let mut s = Snap::new();
        let mut cam = Cam {
            yaw: 0.0,
            rate: 4.0,
            coast_left: 0.0,
            coast: 0.0,
            pushed: false,
        };
        let mut sticks = vec![0.0; 2];
        sticks.extend([1.0; 40]);
        let (_, done) = run(&mut s, &mut cam, &sticks);
        assert_eq!(done.len(), 1);
        // Back to rest and again: a second turn.
        let (_, done) = run(
            &mut s,
            &mut cam,
            &[
                0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ],
        );
        assert_eq!(done.len(), 1);
    }

    #[test]
    fn a_stick_held_when_it_comes_on_does_not_turn() {
        let mut s = Snap::new();
        let mut cam = Cam {
            yaw: 0.0,
            rate: 4.0,
            coast_left: 0.0,
            coast: 0.0,
            pushed: false,
        };
        let (shown, done) = run(&mut s, &mut cam, &[1.0; 10]);
        assert!(done.is_empty());
        assert!(shown.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_coast_is_learned() {
        let mut s = Snap::new();
        let mut cam = Cam {
            yaw: 0.0,
            rate: 6.0,
            coast_left: 0.0,
            coast: 0.15,
            pushed: false,
        };
        let mut errs = Vec::new();
        for _ in 0..6 {
            let mut sticks = vec![0.0; 2];
            sticks.extend([1.0; 2]);
            sticks.extend([0.0; 25]);
            let (_, done) = run(&mut s, &mut cam, &sticks);
            assert_eq!(done.len(), 1);
            errs.push((done[0].turned_deg - 30.0).abs());
        }
        assert!(errs[5] < errs[0], "{errs:?}");
    }

    #[test]
    fn a_camera_that_does_not_turn_lets_go() {
        let mut s = Snap::new();
        let mut cam = Cam {
            yaw: 1.0,
            rate: 0.0,
            coast_left: 0.0,
            coast: 0.0,
            pushed: false,
        };
        let mut sticks = vec![0.0; 2];
        sticks.extend([1.0; 40]);
        let (shown, done) = run(&mut s, &mut cam, &sticks);
        assert_eq!(done.len(), 1);
        assert!(done[0].cut);
        assert!(shown.iter().all(|v| *v == 1.0));
        assert!(!s.busy());
    }

    #[test]
    fn wrap_stays_within_half_a_turn() {
        assert!((wrap(3.5) - (3.5 - core::f32::consts::TAU)).abs() < 1e-5);
        assert!((wrap(-3.5) - (-3.5 + core::f32::consts::TAU)).abs() < 1e-5);
        assert!((wrap(0.3) - 0.3).abs() < 1e-6);
    }
}
