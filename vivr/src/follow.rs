//! 0.9.159 (`room_follow`): the character stays under the headset while the player moves in the
//! room, every frame, as VRIK does; roomstep.rs waited (0.3 m away for half a second) and then
//! slid at 0.8 m/s at most.
//!
//! What the player moves is given to the character's place at once and taken off the headset's
//! offset in the same call (lib.rs), so the picture only moves as the head does. Standing, the
//! body has a little slack ([`SLACK_M`]): the head's own sway bends the spine and moves nothing.
//! Moving, the slack closes. Crouching gets a lot of it: a crouch moves the head, not the feet.
//!
//! The legs: once it is a walk (not one step), the game's stick is pushed the same way so that
//! the game's own walk plays; where that walk takes the character does not matter, the place is
//! put right every frame.
//!
//! Walls: the character is moved here, not walked, so the script looks round it (rays, about six
//! times per second, [`Around`]) and nothing is moved nearer to something solid than [`BODY_M`].
//!
//! No game calls here: lib.rs gives the numbers and does the rest (tested below).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use libm::{cosf, sinf, sqrtf};

/// Standing, the head this far (m, flat) from over the body moves nothing.
const SLACK_M: f32 = 0.10;
/// ... moving, this far.
const MOVING_SLACK_M: f32 = 0.02;
/// ... and crouched or going down.
const CROUCH_SLACK_M: f32 = 0.35;
/// The slack closes at this speed (m/s); it opens at once.
const CLOSE_MPS: f32 = 0.6;
/// The head this fast (m/s, flat, smoothed over `SPEED_TAU_S`) is moving.
const MOVING_MPS: f32 = 0.25;
const SPEED_TAU_S: f32 = 0.10;
/// The headset lower than standing by this (m), or going down this fast (m/s): a crouch.
const CROUCHED_M: f32 = 0.12;
const SINKING_MPS: f32 = 0.25;
/// The character is moved at most this fast (m/s); after a jump of the headset's place, this.
const MOST_MPS: f32 = 3.0;
const AFTER_JUMP_MPS: f32 = 1.0;
/// The headset's place changed this much in one call: recentred or tracking lost, not a walk.
const JUMP_M: f32 = 0.5;
/// The legs walk once the head has gone this far (m) at `WALK_MPS` or more ...
const WALK_AFTER_M: f32 = 0.30;
const WALK_MPS: f32 = 0.45;
/// ... at least this long (us), and what the character still slides after counts this long.
const WALK_LEAST_US: u64 = 350_000;
const SETTLE_US: u64 = 700_000;
/// The stick's push.
const PUSH_LEAST: f32 = 0.40;
const PUSH_MOST: f32 = 0.65;
const PUSH_PER_MPS: f32 = 0.20;
/// The player's stick at rest below this; this far from the push it is the player's own.
const STICK_REST: f32 = 0.15;
const OVERRIDE: f32 = 0.35;
const OVERRIDE_AFTER_US: u64 = 200_000;
const HOLD_OFF_US: u64 = 1_000_000;

/// Sides looked at, how far (m), and the room kept round the character's middle (m).
pub const SIDES: usize = 12;
pub const LOOK_M: f32 = 1.5;
const BODY_M: f32 = 0.35;
/// A look older than this (us), or made farther than this from here (m), is not trusted.
const LOOK_FRESH_US: u64 = 500_000;
const LOOK_NEAR_M: f32 = 0.8;

fn len(v: [f32; 2]) -> f32 {
    sqrtf(v[0] * v[0] + v[1] * v[1])
}

/// The direction (world, flat) of side `k`.
pub fn side(k: usize) -> [f32; 2] {
    let a = k as f32 * core::f32::consts::TAU / SIDES as f32;
    [cosf(a), sinf(a)]
}

/// What was solid round the character at the script's last look.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    pub from: [f32; 2],
    pub free: [f32; SIDES],
    pub at_us: u64,
}

static FROM: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static FREE: [AtomicU32; SIDES] = [const { AtomicU32::new(0) }; SIDES];
static AT_US: AtomicU64 = AtomicU64::new(0);

/// The script's look (`None`: the character is not to be moved now).
pub fn set_around(a: Option<Around>) {
    AT_US.store(0, Ordering::Release);
    if let Some(a) = a {
        for (s, v) in FROM.iter().zip(a.from) {
            s.store(v.to_bits(), Ordering::Relaxed);
        }
        for (s, v) in FREE.iter().zip(a.free) {
            s.store(v.to_bits(), Ordering::Relaxed);
        }
        AT_US.store(a.at_us, Ordering::Release);
    }
}

pub fn around() -> Around {
    let get = |v: &AtomicU32| f32::from_bits(v.load(Ordering::Relaxed));
    Around {
        at_us: AT_US.load(Ordering::Acquire),
        from: [get(&FROM[0]), get(&FROM[1])],
        free: core::array::from_fn(|k| get(&FREE[k])),
    }
}

impl Around {
    /// `d` from `ped` without what would bring the character too near to something solid (it
    /// goes along a wall). Nothing when the look is old or was made elsewhere.
    fn limit(&self, ped: [f32; 2], mut d: [f32; 2], now_us: u64) -> [f32; 2] {
        let off = [ped[0] - self.from[0], ped[1] - self.from[1]];
        if self.at_us == 0
            || now_us.saturating_sub(self.at_us) > LOOK_FRESH_US
            || !(len(off) < LOOK_NEAR_M)
        {
            return [0.0, 0.0];
        }
        // Twice: what one side takes off may go against another (a corner).
        for _ in 0..2 {
            for k in 0..SIDES {
                if self.free[k] >= LOOK_M {
                    continue;
                }
                let n = side(k);
                let room = (self.free[k] - BODY_M - (off[0] * n[0] + off[1] * n[1])).max(0.0);
                let over = d[0] * n[0] + d[1] * n[1] - room;
                if over > 0.0 {
                    d = [d[0] - over * n[0], d[1] - over * n[1]];
                }
            }
        }
        d
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// The headset from over the body (world, m, the character's size; not clamped), what the
    /// character walked by itself (`walked`) already taken off.
    pub head: [f32; 3],
    pub walked: [f32; 2],
    pub ped: [f32; 2],
    /// The game camera's heading: the stick's frame.
    pub cam_yaw: f32,
    /// The game's movement stick now (x right, y ahead).
    pub stick: [f32; 2],
    pub allowed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Follow {
    /// The headset's offset as the last call left it.
    last: Option<[f32; 3]>,
    last_us: u64,
    vel: [f32; 2],
    sink: f32,
    slack: f32,
    slow: bool,
    gone: f32,
    push: Option<[f32; 2]>,
    push_us: u64,
    let_go_us: u64,
    hold_off_until: u64,
    /// For the report: metres moved, walks, times stopped by a wall, the greatest gap left.
    pub moved: f32,
    pub walks: u32,
    pub walls: u32,
    pub gap: f32,
}

impl Follow {
    pub const NEW: Follow = Follow {
        last: None,
        last_us: 0,
        vel: [0.0; 2],
        sink: 0.0,
        slack: SLACK_M,
        slow: false,
        gone: 0.0,
        push: None,
        push_us: 0,
        let_go_us: 0,
        hold_off_until: 0,
        moved: 0.0,
        walks: 0,
        walls: 0,
        gap: 0.0,
    };

    /// Nothing known this call (no headset place, a vehicle, VR off).
    pub fn cut(&mut self) {
        *self = Follow {
            moved: self.moved,
            walks: self.walks,
            walls: self.walls,
            ..Follow::NEW
        };
    }

    /// The game's walk plays for the room now, or still slides to a stop: what the character
    /// moves by itself is not the player's stick.
    pub fn walking(&self, now_us: u64) -> bool {
        self.push.is_some()
            || (self.let_go_us != 0 && now_us.saturating_sub(self.let_go_us) < SETTLE_US)
    }

    /// One call: how far the character is to be moved now (world, flat) and the stick, if any.
    pub fn step(&mut self, s: Seen, look: &Around, now_us: u64) -> ([f32; 2], Option<[f32; 2]>) {
        let dt = if self.last_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.last_us) as f32 / 1e6).min(0.1)
        };
        self.last_us = now_us;
        if !s.allowed || !s.head.iter().all(|v| v.is_finite()) || !s.cam_yaw.is_finite() {
            self.cut();
            return ([0.0; 2], None);
        }
        let flat = [s.head[0], s.head[1]];
        let gap = len(flat);
        if let Some(l) = self.last {
            // How the head itself moved in the room.
            let m = [flat[0] + s.walked[0] - l[0], flat[1] + s.walked[1] - l[1]];
            if len(m) > JUMP_M {
                self.slow = true;
                self.vel = [0.0; 2];
            } else if dt > 0.0 {
                let k = 1.0 - libm::expf(-dt / SPEED_TAU_S);
                for i in 0..2 {
                    self.vel[i] += (m[i] / dt - self.vel[i]) * k;
                }
                self.sink += ((l[2] - s.head[2]) / dt - self.sink) * k;
            }
        }
        let speed = len(self.vel);
        let crouch = s.head[2] < -CROUCHED_M || self.sink > SINKING_MPS;
        let want = if crouch {
            CROUCH_SLACK_M
        } else if speed > MOVING_MPS || self.slow {
            MOVING_SLACK_M
        } else {
            SLACK_M
        };
        self.slack = if want >= self.slack {
            want
        } else {
            (self.slack.min(gap.max(want)) - CLOSE_MPS * dt).max(want)
        };
        // The character comes in under the head.
        let mut d = [0.0; 2];
        if gap > self.slack {
            let most = if self.slow { AFTER_JUMP_MPS } else { MOST_MPS } * dt;
            let by = (gap - self.slack).min(most);
            let ask = [flat[0] / gap * by, flat[1] / gap * by];
            d = look.limit(s.ped, ask, now_us);
            if len([ask[0] - d[0], ask[1] - d[1]]) > 0.005 {
                self.walls = self.walls.wrapping_add(1);
            }
        } else {
            self.slow = false;
        }
        self.moved += len(d);
        self.last = Some([flat[0] - d[0], flat[1] - d[1], s.head[2]]);
        self.gap = len([flat[0] - d[0], flat[1] - d[1]]);
        (d, self.legs(s, speed, crouch, dt, now_us))
    }

    fn legs(
        &mut self,
        s: Seen,
        speed: f32,
        crouch: bool,
        dt: f32,
        now_us: u64,
    ) -> Option<[f32; 2]> {
        self.gone = if speed > WALK_MPS && !crouch && !self.slow {
            self.gone + speed * dt
        } else if speed < MOVING_MPS {
            0.0
        } else {
            self.gone
        };
        let stick = len(s.stick);
        let since = now_us.saturating_sub(self.push_us);
        let own = match self.push {
            Some(p) => {
                since > OVERRIDE_AFTER_US
                    && stick > STICK_REST
                    && len([s.stick[0] - p[0], s.stick[1] - p[1]]) > OVERRIDE
            }
            None => stick > STICK_REST && !self.walking(now_us),
        };
        if own {
            self.hold_off_until = now_us + HOLD_OFF_US;
            self.push = None;
            self.let_go_us = 0;
            self.gone = 0.0;
            return None;
        }
        let go = match self.push {
            Some(_) => !crouch && (speed > MOVING_MPS || since < WALK_LEAST_US),
            None => self.gone > WALK_AFTER_M && now_us >= self.hold_off_until,
        };
        if !go {
            if self.push.take().is_some() {
                self.let_go_us = now_us.max(1);
                self.gone = 0.0;
            }
            return None;
        }
        if self.push.is_none() {
            self.push_us = now_us;
            self.walks = self.walks.wrapping_add(1);
        }
        if speed > 0.05 {
            let (sn, c) = (sinf(s.cam_yaw), cosf(s.cam_yaw));
            let m = (PUSH_LEAST + PUSH_PER_MPS * speed).min(PUSH_MOST) / speed;
            let v = self.vel;
            self.push = Some([(v[0] * c + v[1] * sn) * m, (v[1] * c - v[0] * sn) * m]);
        }
        self.push
    }

    /// For the report.
    pub fn line(&self) -> alloc::string::String {
        alloc::format!(
            "room follow: gap {:.2} m, moved {:.1} m, walks {}, held by something solid {} calls",
            self.gap,
            self.moved,
            self.walks,
            self.walls
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 36.0;

    /// The game's side: the stick walks the character with a lag, moves are done as told.
    struct Sim {
        f: Follow,
        head: [f32; 3],
        ped: [f32; 2],
        vel: [f32; 2],
        push: Option<[f32; 2]>,
        now: u64,
        free: [f32; SIDES],
        worst: f32,
    }

    impl Sim {
        fn new() -> Sim {
            Sim {
                f: Follow::NEW,
                head: [0.0; 3],
                ped: [5.0, 9.0],
                vel: [0.0; 2],
                push: None,
                now: 1,
                free: [LOOK_M; SIDES],
                worst: 0.0,
            }
        }
        fn go(&mut self, secs: f32, v: [f32; 3]) {
            for _ in 0..(secs / DT) as u32 {
                self.now += (DT * 1e6) as u64;
                let p = self.push.unwrap_or([0.0; 2]);
                let mut walked = [0.0; 2];
                for i in 0..2 {
                    self.vel[i] += (p[i] * 2.5 - self.vel[i]) * (DT / 0.2);
                    walked[i] = self.vel[i] * DT;
                    self.ped[i] += walked[i];
                    self.head[i] += v[i] * DT - walked[i];
                }
                self.head[2] += v[2] * DT;
                let look = Around {
                    from: self.ped,
                    free: self.free,
                    at_us: self.now,
                };
                let (d, push) = self.f.step(
                    Seen {
                        head: self.head,
                        walked,
                        ped: self.ped,
                        cam_yaw: 0.0,
                        stick: p,
                        allowed: true,
                    },
                    &look,
                    self.now,
                );
                for i in 0..2 {
                    self.ped[i] += d[i];
                    self.head[i] -= d[i];
                }
                self.push = push;
                self.worst = self.worst.max(len([self.head[0], self.head[1]]));
            }
        }
    }

    #[test]
    fn a_walk_is_followed_at_once() {
        let mut s = Sim::new();
        s.go(1.5, [0.0, 1.0, 0.0]);
        assert!(s.worst < 0.12, "behind by {}", s.worst);
        assert!(s.push.is_some());
        s.go(2.0, [0.0; 3]);
        assert!(s.push.is_none() && s.f.walks == 1);
        assert!(
            (s.ped[1] - 10.5).abs() < 0.12 && (s.ped[0] - 5.0).abs() < 0.02,
            "{:?}",
            s.ped
        );
    }

    #[test]
    fn one_step_is_followed_without_walking() {
        let mut s = Sim::new();
        s.go(0.5, [0.6, 0.0, 0.0]);
        s.go(1.0, [0.0; 3]);
        assert!(s.f.walks == 0 && s.worst < 0.12);
        assert!((s.ped[0] - 5.3).abs() < 0.11);
    }

    #[test]
    fn a_swaying_head_moves_nothing() {
        let mut s = Sim::new();
        for k in 0..60 {
            let v = if k % 2 == 0 { 0.12 } else { -0.12 };
            s.go(0.5, [0.0, v, 0.0]);
        }
        assert!(s.f.moved < 0.03 && s.f.walks == 0, "{}", s.f.moved);
    }

    #[test]
    fn a_crouch_leaves_the_feet() {
        let mut s = Sim::new();
        s.go(0.6, [0.0, 0.5, -0.8]);
        s.go(1.0, [0.0; 3]);
        assert!(s.f.moved < 0.08, "{}", s.f.moved);
        s.go(0.6, [0.0, -0.5, 0.8]);
        s.go(1.0, [0.0; 3]);
        assert!(s.f.walks == 0 && s.f.moved < 0.35, "{}", s.f.moved);
    }

    #[test]
    fn a_wall_stops_the_body_and_it_goes_along_it() {
        let ped = [0.0, 0.0];
        let mut free = [LOOK_M; SIDES];
        free[0] = 0.40;
        let look = Around {
            from: ped,
            free,
            at_us: 1,
        };
        let d = look.limit(ped, [0.2, 0.1], 2);
        assert!((d[0] - 0.05).abs() < 1e-5 && (d[1] - 0.1).abs() < 1e-5);
        // Nearer already: not pushed back, not let on.
        free[0] = 0.20;
        let d = Around {
            from: ped,
            free,
            at_us: 1,
        }
        .limit(ped, [0.2, 0.0], 2);
        assert!(len(d) < 1e-5);
        // Old, never made, or made elsewhere: nothing.
        assert_eq!(look.limit(ped, [0.0, 0.1], 2_000_000), [0.0; 2]);
        assert_eq!(look.limit([3.0, 0.0], [0.0, 0.1], 2), [0.0; 2]);
    }

    #[test]
    fn a_jump_is_no_walk() {
        let mut s = Sim::new();
        s.go(0.2, [0.0; 3]);
        s.head[1] += 1.0;
        s.go(0.1, [0.0; 3]);
        assert!(s.ped[1] - 9.0 < 0.15 && s.f.walks == 0);
        s.go(2.0, [0.0; 3]);
        assert!(s.f.walks == 0 && s.ped[1] - 9.0 > 0.85);
    }

    #[test]
    fn the_players_stick_wins() {
        let mut f = Follow::NEW;
        let look = Around {
            from: [0.0; 2],
            free: [LOOK_M; SIDES],
            at_us: 1,
        };
        let mut now = 1;
        for k in 0..60 {
            now += 27_000;
            let s = Seen {
                head: [0.0, 0.027 + 0.02 * (k > 0) as u32 as f32, 0.0],
                walked: [0.0; 2],
                ped: [0.0; 2],
                cam_yaw: 0.0,
                stick: [1.0, 0.0],
                allowed: true,
            };
            assert!(f.step(s, &look, now).1.is_none());
        }
    }
}
