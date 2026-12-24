//! Real steps in the room (0.9.107, VRIK-like): when the player walks in the room, the character
//! walks in the game too, with the game's own walking (legs, collisions, slopes), until it stands
//! under the headset again.
//!
//! How: the headset's place from where the player stands (`stand_ref` in lib.rs) is what the
//! camera and the body's lean follow; the body can only lean so far (body.rs, ~0.35 m). Once the
//! headset is farther than `start` from the body (or a lot farther at once), this module pushes
//! the game's movement stick (through the host, VRG1 flag `GAME_ROOM_STEP`, offsets 44/48) towards
//! the headset, in the game camera's axes. The stick pushed to a side or back makes the
//! character sidestep facing the view (sidestep.rs), ahead it walks ahead.
//!
//! While it walks, whatever the character moved is taken off the headset's offset at once, every
//! call (`follow`): lib.rs moves `stand_ref` by it, so the camera stays where the player's head is
//! and the body comes in under it, smoothly (no jump of the lean asked of body.rs). It lets go of
//! the stick a little before the character gets there (what it still slides when the stick is let
//! go), and goes on taking off what it moves until it stands still.
//!
//! The player's own stick always wins: if the game's stick is not the one pushed here, it stops
//! and waits. Walking into a wall (pushed but hardly moving) also stops it.
//!
//! This file has no game calls: lib.rs gives it the numbers and does the rest (tested below).

use core::sync::atomic::{AtomicBool, Ordering};

use libm::{cosf, sinf, sqrtf};

/// The character walks for the room now (pushed or still sliding to a stop): for body.rs, which
/// gives the legs back to the game's walk while walking.
static WALKING: AtomicBool = AtomicBool::new(false);

/// The same for follow.rs, which does the walking with `room_follow`.
pub fn set_walking(on: bool) {
    WALKING.store(on, Ordering::Relaxed);
}

/// Whether the character walks for the room now (any thread).
pub fn walking_now() -> bool {
    WALKING.load(Ordering::Relaxed)
}

/// Settings (viper_vr.toml).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// The headset this far from the body (m, flat, the character's size) for `start_hold_us`
    /// starts a step.
    pub start: f32,
    /// ... and this far starts one at once.
    pub start_now: f32,
    /// Done when this near (m), or when what the character will still slide covers the rest.
    pub stop: f32,
    /// The stick's push: least and most (0..1; more than ~0.7 runs).
    pub push_min: f32,
    pub push_max: f32,
}

impl Default for Tune {
    fn default() -> Self {
        Self {
            start: 0.30,
            start_now: 0.55,
            stop: 0.08,
            push_min: 0.40,
            push_max: 0.65,
        }
    }
}

/// 0.9.112: held for longer (0.25 s gave a step every second, on the head's own sway).
const START_HOLD_US: u64 = 500_000;
/// A push lasts at least this long (shorter ones only turned the character on the spot).
const MIN_PUSH_US: u64 = 450_000;
/// The slide counted when letting go is at most this (m): the game stops a walk quickly.
const MAX_SLIDE_M: f32 = 0.20;
/// A step that walked less than this (m) gets a longer pause before the next.
const SHORT_STEP_M: f32 = 0.15;
const SHORT_PAUSE_US: u64 = 2_500_000;
/// The headset's offset jumped this much in one call (recentring, tracking lost): no step on it.
const JUMP_GAP_M: f32 = 0.5;
/// 0.9.114 (Axel: "the game's steps are too big, it should take small steps to the exact spot"):
/// a gap up to `WALK_FROM` m is closed by sliding the character there (`slide`), not by the
/// game's walk, which cannot stop that precisely. Farther, the game walks until `WALK_TO` m are
/// left, and the rest is slid too.
const WALK_FROM: f32 = 0.60;
const WALK_TO: f32 = 0.35;
/// Sliding: at most this fast (m/s), slower near the end (gap times `SLIDE_GAIN` per second),
/// done within `SLIDE_DONE` m, never longer than `SLIDE_MAX_US`.
const SLIDE_SPEED: f32 = 0.8;
/// 0.9.119: a small gap that stays (the player stands still with the headset 0.10-0.30 m off the
/// body, e.g. 0.25 m behind for minutes) is slid away slowly, so the body stands under the head
/// and body.rs's spine lean only covers what is small and brief. Held this long, steady within
/// `DRIFT_STEADY_M` (flat) and `DRIFT_STEADY_Z` (height), standing (not lower than `DRIFT_LOW`).
const DRIFT_FROM: f32 = 0.10;
const DRIFT_HOLD_US: u64 = 2_000_000;
const DRIFT_STEADY_M: f32 = 0.05;
const DRIFT_STEADY_Z: f32 = 0.04;
const DRIFT_LOW: f32 = 0.08;
const DRIFT_SPEED: f32 = 0.25;
const SLIDE_GAIN: f32 = 4.0;
const SLIDE_DONE: f32 = 0.03;
const SLIDE_MAX_US: u64 = 2_500_000;
/// Crouched this far (the headset lower than standing, m): reaching for something, not stepping.
/// 0.9.116: 0.12 (was 0.30): a real crouch moves the head 20-45 cm flat too, which started a
/// walk on 0.9.113.
const CROUCHED_M: f32 = 0.12;
/// The head going down faster than this (m/s): crouching, not stepping.
const SINKING_MPS: f32 = 0.25;
/// Pushing and the gap grew this much over where the push began: the walk goes the wrong way.
const WRONG_WAY_M: f32 = 0.15;
const WRONG_WAY_PAUSE_US: u64 = 3_000_000;
/// What the character still slides when the stick is let go: speed times this (s).
const SLIDE_S: f32 = 0.15;
/// Push from `push_min` up by this much per metre still to go.
const PUSH_PER_M: f32 = 0.9;
/// The game's stick farther than this from the push: the player's own stick.
const OVERRIDE: f32 = 0.35;
/// ... after the push had this long to reach the game.
const OVERRIDE_AFTER_US: u64 = 200_000;
/// The player's stick at rest below this.
const STICK_REST: f32 = 0.15;
/// After the player's stick or a wall: no step for this long.
const HOLD_OFF_US: u64 = 1_000_000;
/// Pushed this long and still slower than `STUCK_SPEED` (m/s): a wall.
const STUCK_US: u64 = 900_000;
const STUCK_SPEED: f32 = 0.25;
/// A step never pushes longer than this.
const MAX_PUSH_US: u64 = 4_000_000;
/// After letting go: done once slower than `STILL_SPEED` for `STILL_US`, or after `SETTLE_MAX_US`.
const STILL_SPEED: f32 = 0.15;
const STILL_US: u64 = 150_000;
const SETTLE_MAX_US: u64 = 1_500_000;
/// The character moved more than this in one call: a teleport or a load, nothing taken off.
const JUMP_M: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Push,
    Settle,
    Slide,
}

/// What a step ended with (counted for the report).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub steps: u32,
    pub arrived: u32,
    pub by_player: u32,
    pub walls: u32,
    pub too_long: u32,
    pub cut: u32,
    pub slides: u32,
    pub wrong_way: u32,
    /// Slow slides of a gap that stayed (0.9.119).
    pub drifts: u32,
    /// Metres the character walked under the headset, all steps.
    pub walked: f32,
    /// Seconds pushed, all steps.
    pub pushed_s: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RoomStep {
    pub phase: Phase,
    over_since: u64,
    phase_at: u64,
    hold_off_until: u64,
    still_since: u64,
    /// The gap last call (for jumps) and what this step has walked so far (m).
    prev_gap: Option<f32>,
    /// The headset's height last call (m) and how fast it goes down (m/s, smoothed).
    prev_z: Option<f32>,
    sink: f32,
    /// The gap when the push began.
    gap0: f32,
    step_walked: f32,
    last_ped: Option<[f32; 3]>,
    /// The push given last call (stick x right, y ahead; -1..1).
    push: Option<[f32; 2]>,
    push_since: u64,
    pub counts: Counts,
    /// Lines for the log since last asked (start and end of steps).
    note: Option<&'static str>,
    pub last_gap: f32,
    /// Set by `decide`: the character is to be moved this much now (world, flat, m).
    pub slide: Option<[f32; 2]>,
    last_us: u64,
    /// The steady small gap being watched: since when, where (flat) and how high.
    drift_since: u64,
    drift_at: [f32; 3],
    /// This slide is a slow one (a gap that stayed).
    slow: bool,
}

/// What the hook call knows.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// The headset from where the body stands (world axes, m, the character's size; not clamped).
    pub head: [f32; 3],
    /// The character's flat speed (m/s).
    pub speed: f32,
    /// The game camera's heading (radians, as `viper_rt::math::basis`): the stick's frame.
    pub cam_yaw: f32,
    /// The game's movement stick now (x right, y ahead; -1..1): the player's, or the push.
    pub stick: [f32; 2],
    /// On foot, VR on, the headset's place known and on the picture, the VR menu closed.
    pub allowed: bool,
}

fn len2(v: [f32; 2]) -> f32 {
    sqrtf(v[0] * v[0] + v[1] * v[1])
}

impl RoomStep {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            over_since: 0,
            phase_at: 0,
            hold_off_until: 0,
            still_since: 0,
            prev_gap: None,
            prev_z: None,
            sink: 0.0,
            gap0: 0.0,
            step_walked: 0.0,
            last_ped: None,
            push: None,
            push_since: 0,
            counts: Counts {
                steps: 0,
                arrived: 0,
                by_player: 0,
                walls: 0,
                too_long: 0,
                cut: 0,
                slides: 0,
                wrong_way: 0,
                drifts: 0,
                walked: 0.0,
                pushed_s: 0.0,
            },
            note: None,
            last_gap: 0.0,
            slide: None,
            last_us: 0,
            drift_since: 0,
            drift_at: [0.0, 0.0, 0.0],
            slow: false,
        }
    }

    /// The start or end of a step, once.
    pub fn take_note(&mut self) -> Option<&'static str> {
        self.note.take()
    }

    fn end(&mut self, now_us: u64, why: &'static str) {
        if self.phase == Phase::Push {
            self.counts.pushed_s += now_us.saturating_sub(self.push_since) as f32 / 1e6;
        }
        self.push = None;
        self.note = Some(why);
    }

    /// Nothing known this call (no headset place, VR off, in a vehicle): any step stops.
    pub fn cut(&mut self, now_us: u64) {
        if self.phase != Phase::Idle {
            self.counts.cut += 1;
            self.end(now_us, "cut (no headset place, a vehicle or VR off)");
        }
        self.phase = Phase::Idle;
        self.over_since = 0;
        self.last_ped = None;
        self.prev_gap = None;
        self.prev_z = None;
        self.sink = 0.0;
        WALKING.store(false, Ordering::Relaxed);
    }

    /// First, every call: where the character is. Returns how far it moved for the room since the
    /// last call (world, flat), to be taken off the headset's offset; zero when not stepping.
    pub fn follow(&mut self, ped: [f32; 3]) -> [f32; 2] {
        let last = self.last_ped.replace(ped);
        if self.phase == Phase::Idle {
            return [0.0, 0.0];
        }
        let Some(l) = last else { return [0.0, 0.0] };
        let d = [ped[0] - l[0], ped[1] - l[1]];
        if !(d[0].is_finite() && d[1].is_finite()) || len2(d) > JUMP_M {
            return [0.0, 0.0];
        }
        self.counts.walked += len2(d);
        self.step_walked += len2(d);
        d
    }

    /// Then, with the headset's offset as it is after `follow`'s move: the stick to push now
    /// (x right, y ahead; -1..1), if any.
    pub fn decide(&mut self, s: Seen, tune: &Tune, now_us: u64) -> Option<[f32; 2]> {
        self.slide = None;
        let dt = if self.last_us == 0 {
            0.0
        } else {
            (now_us.saturating_sub(self.last_us) as f32 / 1e6).min(0.05)
        };
        self.last_us = now_us;
        let p = self.decide_inner(s, tune, now_us, dt);
        WALKING.store(self.phase != Phase::Idle, Ordering::Relaxed);
        p
    }

    fn decide_inner(&mut self, s: Seen, tune: &Tune, now_us: u64, dt: f32) -> Option<[f32; 2]> {
        let flat = [s.head[0], s.head[1]];
        let gap = len2(flat);
        self.last_gap = gap;
        let jumped = self
            .prev_gap
            .replace(gap)
            .is_some_and(|p| (gap - p).abs() > JUMP_GAP_M);
        if jumped && s.allowed {
            // Recentred or the headset's place came back: not a step. Any step stops.
            if matches!(self.phase, Phase::Push | Phase::Slide) {
                self.counts.cut += 1;
                self.end(now_us, "stopped: the headset's place jumped");
                self.settle(now_us);
            }
            self.over_since = 0;
            self.hold_off_until = now_us + HOLD_OFF_US;
            return None;
        }
        if !s.allowed || !gap.is_finite() || !s.cam_yaw.is_finite() {
            self.cut(now_us);
            return None;
        }
        let player_stick = len2(s.stick);
        if let Some(z0) = self.prev_z.replace(s.head[2]) {
            if dt > 0.0 {
                let v = (z0 - s.head[2]) / dt;
                self.sink += (v - self.sink) * (dt / 0.15).min(1.0);
            }
        }
        match self.phase {
            Phase::Idle => {
                let crouched = s.head[2] < -CROUCHED_M || self.sink > SINKING_MPS;
                let free = now_us >= self.hold_off_until && player_stick < STICK_REST && !crouched;
                if !free || gap < tune.start {
                    self.over_since = 0;
                    if free && self.drifted(s.head, gap, now_us) {
                        self.counts.drifts += 1;
                        self.note = Some(
                            "start: sliding slowly under the headset (it stayed off the body)",
                        );
                        self.start_slide(now_us);
                        self.slow = true;
                        return self.slide_now(flat, gap, dt);
                    }
                    if !free {
                        self.drift_since = 0;
                    }
                    return None;
                }
                self.drift_since = 0;
                if self.over_since == 0 {
                    self.over_since = now_us.max(1);
                }
                if gap < tune.start_now && now_us.saturating_sub(self.over_since) < START_HOLD_US {
                    return None;
                }
                self.over_since = 0;
                self.counts.steps += 1;
                self.step_walked = 0.0;
                if gap <= WALK_FROM {
                    self.note = Some("start: sliding under the headset");
                    self.start_slide(now_us);
                    return self.slide_now(flat, gap, dt);
                }
                self.phase = Phase::Push;
                self.phase_at = now_us;
                self.push_since = now_us;
                self.gap0 = gap;
                self.note = Some("start: walking");
                self.push_now(flat, gap, s, tune)
            }
            Phase::Push => {
                let since = now_us.saturating_sub(self.push_since);
                // The player's own stick: not the push given last call.
                if let Some(p) = self.push {
                    let off = len2([s.stick[0] - p[0], s.stick[1] - p[1]]);
                    // Only a stick the game reads as pushed counts: one at rest means the push
                    // does not reach the game (no pad), which the wall test below ends.
                    if since > OVERRIDE_AFTER_US && off > OVERRIDE && player_stick > STICK_REST {
                        self.counts.by_player += 1;
                        self.end(now_us, "stopped: the player's stick");
                        self.hold_off_until = now_us + HOLD_OFF_US;
                        self.settle(now_us);
                        return None;
                    }
                }
                if s.speed < STUCK_SPEED {
                    if self.still_since == 0 {
                        self.still_since = now_us.max(1);
                    }
                } else {
                    self.still_since = 0;
                }
                if since > STUCK_US
                    && self.still_since != 0
                    && now_us.saturating_sub(self.still_since) > STUCK_US / 2
                {
                    self.counts.walls += 1;
                    self.end(now_us, "stopped: the character does not get on (a wall?)");
                    self.hold_off_until = now_us + HOLD_OFF_US;
                    self.settle(now_us);
                    return None;
                }
                if gap > self.gap0 + WRONG_WAY_M {
                    self.counts.wrong_way += 1;
                    self.end(
                        now_us,
                        "stopped: the walk goes away from the headset (stick's frame?)",
                    );
                    self.hold_off_until = now_us + WRONG_WAY_PAUSE_US;
                    self.settle(now_us);
                    return None;
                }
                // Crouching while pushed: stop, a crouch is not a step.
                if s.head[2] < -CROUCHED_M {
                    self.counts.cut += 1;
                    self.end(now_us, "stopped: crouching");
                    self.hold_off_until = now_us + HOLD_OFF_US;
                    self.settle(now_us);
                    return None;
                }
                if since > MAX_PUSH_US {
                    self.counts.too_long += 1;
                    self.end(now_us, "stopped: pushed too long");
                    self.hold_off_until = now_us + HOLD_OFF_US;
                    self.settle(now_us);
                    return None;
                }
                let slide = (s.speed * SLIDE_S).min(MAX_SLIDE_M) + 0.5 * tune.stop;
                if gap <= tune.stop || (since >= MIN_PUSH_US && gap <= slide.max(WALK_TO)) {
                    self.counts.arrived += 1;
                    self.end(now_us, "let go: under the headset (sliding the rest)");
                    self.settle(now_us);
                    return None;
                }
                self.push_now(flat, gap, s, tune)
            }
            Phase::Slide => {
                if player_stick > STICK_REST {
                    self.counts.by_player += 1;
                    self.end(now_us, "stopped sliding: the player's stick");
                    self.hold_off_until = now_us + HOLD_OFF_US;
                    self.phase = Phase::Idle;
                    return None;
                }
                if gap <= SLIDE_DONE {
                    self.counts.arrived += 1;
                    self.end(now_us, "slid: under the headset");
                    self.phase = Phase::Idle;
                    return None;
                }
                if now_us.saturating_sub(self.phase_at)
                    > if self.slow {
                        2 * SLIDE_MAX_US
                    } else {
                        SLIDE_MAX_US
                    }
                {
                    self.counts.walls += 1;
                    self.end(now_us, "stopped sliding: it does not get there (a wall?)");
                    self.hold_off_until = now_us + HOLD_OFF_US;
                    self.phase = Phase::Idle;
                    return None;
                }
                self.slide_now(flat, gap, dt)
            }
            Phase::Settle => {
                if s.speed < STILL_SPEED {
                    if self.still_since == 0 {
                        self.still_since = now_us.max(1);
                    }
                } else {
                    self.still_since = 0;
                }
                let still =
                    self.still_since != 0 && now_us.saturating_sub(self.still_since) >= STILL_US;
                if still || now_us.saturating_sub(self.phase_at) > SETTLE_MAX_US {
                    self.phase = Phase::Idle;
                    self.still_since = 0;
                    // What the walk left: slid, unless the player's stick or a wall ended it.
                    if gap > 2.0 * SLIDE_DONE
                        && now_us >= self.hold_off_until
                        && player_stick < STICK_REST
                        && gap <= WALK_FROM * 1.5
                    {
                        self.note = Some("walk done: sliding the rest");
                        self.start_slide(now_us);
                        return self.slide_now(flat, gap, dt);
                    }
                    if self.step_walked < SHORT_STEP_M {
                        self.hold_off_until = self.hold_off_until.max(now_us + SHORT_PAUSE_US);
                    }
                }
                None
            }
        }
    }

    /// A small gap that has stayed put, standing, for `DRIFT_HOLD_US`.
    fn drifted(&mut self, head: [f32; 3], gap: f32, now_us: u64) -> bool {
        if gap < DRIFT_FROM || head[2] < -DRIFT_LOW {
            self.drift_since = 0;
            return false;
        }
        let a = self.drift_at;
        let moved = len2([head[0] - a[0], head[1] - a[1]]) > DRIFT_STEADY_M
            || (head[2] - a[2]).abs() > DRIFT_STEADY_Z;
        if self.drift_since == 0 || moved {
            self.drift_since = now_us.max(1);
            self.drift_at = head;
            return false;
        }
        if now_us.saturating_sub(self.drift_since) < DRIFT_HOLD_US {
            return false;
        }
        self.drift_since = 0;
        true
    }

    fn start_slide(&mut self, now_us: u64) {
        self.slow = false;
        self.drift_since = 0;
        self.phase = Phase::Slide;
        self.phase_at = now_us;
        self.counts.slides += 1;
        self.push = None;
    }

    /// Moves the character towards the headset this call (`slide`); no stick.
    fn slide_now(&mut self, flat: [f32; 2], gap: f32, dt: f32) -> Option<[f32; 2]> {
        let top = if self.slow { DRIFT_SPEED } else { SLIDE_SPEED };
        let step = (top.min(gap * SLIDE_GAIN) * dt).min(gap);
        if step > 0.0 && gap > 1e-4 {
            self.slide = Some([flat[0] / gap * step, flat[1] / gap * step]);
        }
        None
    }

    fn settle(&mut self, now_us: u64) {
        self.phase = Phase::Settle;
        self.phase_at = now_us;
        self.still_since = 0;
    }

    fn push_now(&mut self, flat: [f32; 2], gap: f32, s: Seen, tune: &Tune) -> Option<[f32; 2]> {
        let p = stick_towards(flat, gap, s.cam_yaw, tune);
        self.push = Some(p);
        Some(p)
    }

    /// For the report.
    pub fn line(&self) -> alloc::string::String {
        let c = self.counts;
        alloc::format!(
            "room step: {:?}, gap {:.2} m; steps {} (arrived {}, player's stick {}, wall {}, too long {}, cut {}, slides {}, wrong way {}, slow slides {}), moved {:.1} m, {:.1} s pushed",
            self.phase, self.last_gap, c.steps, c.arrived, c.by_player, c.walls, c.too_long, c.cut, c.slides, c.wrong_way, c.drifts, c.walked, c.pushed_s
        )
    }
}

/// The stick (x right, y ahead) that walks towards `flat` (world) with the camera heading
/// `cam_yaw`: right = (cos, sin), ahead = (-sin, cos), as `viper_rt::math::basis`.
pub fn stick_towards(flat: [f32; 2], gap: f32, cam_yaw: f32, tune: &Tune) -> [f32; 2] {
    let (sn, c) = (sinf(cam_yaw), cosf(cam_yaw));
    let x = flat[0] * c + flat[1] * sn;
    let y = -flat[0] * sn + flat[1] * c;
    let n = len2([x, y]).max(1e-6);
    let m = crate::within(
        tune.push_min + PUSH_PER_M * (gap - tune.stop).max(0.0),
        tune.push_min,
        tune.push_max,
    );
    [x / n * m, y / n * m]
}

/// The stick as the host gives it to the game (XInput: y up = ahead).
pub fn to_xinput(p: [f32; 2]) -> [i16; 2] {
    let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
    [q(p[0]), q(p[1])]
}

/// The simulated room walk (Ctrl+Alt+P, with the simulated head): a square, 20 s a round, each
/// side walked in 2 s then held 3 s: 1.0 m ahead, 0.8 m right, back, left. (ahead, right) in m.
pub fn sim_walk(t: f32) -> (f32, f32) {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let t = t.max(0.0);
    let r = t - 20.0 * libm::floorf(t / 20.0);
    let k = (r / 5.0) as u32;
    let a = ease((r - 5.0 * k as f32) / 2.0);
    match k {
        0 => (1.0 * a, 0.0),
        1 => (1.0, 0.8 * a),
        2 => (1.0 - a, 0.8),
        _ => (0.0, 0.8 - 0.8 * a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A character that walks at up to 1.6 m/s towards where the stick (in the camera's axes)
    /// points, speeding up and slowing down in ~0.2 s, and a head that walks off in the room.
    struct Sim {
        ped: [f32; 2],
        vel: [f32; 2],
        /// The headset's offset from the body (world), as lib.rs keeps it.
        head: [f32; 2],
        cam_yaw: f32,
    }

    impl Sim {
        fn step(
            &mut self,
            rs: &mut RoomStep,
            tune: &Tune,
            now: u64,
            dt: f32,
            room_move: [f32; 2],
            player: Option<[f32; 2]>,
            push: &mut Option<[f32; 2]>,
        ) {
            // The player walks in the room.
            self.head[0] += room_move[0];
            self.head[1] += room_move[1];
            // The game moves the character with last call's stick.
            let stick = player.or(*push).unwrap_or([0.0, 0.0]);
            let (s, c) = (sinf(self.cam_yaw), cosf(self.cam_yaw));
            let want = [
                (stick[0] * c - stick[1] * s) * 1.6 / 0.65,
                (stick[0] * s + stick[1] * c) * 1.6 / 0.65,
            ];
            let k = (dt / 0.2).min(1.0);
            self.vel[0] += (want[0] - self.vel[0]) * k;
            self.vel[1] += (want[1] - self.vel[1]) * k;
            self.ped[0] += self.vel[0] * dt;
            self.ped[1] += self.vel[1] * dt;
            let d = rs.follow([self.ped[0], self.ped[1], 0.0]);
            self.head[0] -= d[0];
            self.head[1] -= d[1];
            let p = rs.decide(
                Seen {
                    head: [self.head[0], self.head[1], 0.0],
                    speed: len2(self.vel),
                    cam_yaw: self.cam_yaw,
                    stick,
                    allowed: true,
                },
                tune,
                now,
            );
            *push = p;
            if let Some(d) = rs.slide {
                self.ped[0] += d[0];
                self.ped[1] += d[1];
            }
        }
    }

    fn run(cam_yaw: f32, walk: [f32; 2]) -> (Sim, RoomStep) {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let mut sim = Sim {
            ped: [10.0, 20.0],
            vel: [0.0, 0.0],
            head: [0.0, 0.0],
            cam_yaw,
        };
        let mut push = None;
        let dt = 1.0 / 60.0;
        for i in 0..(60 * 6) {
            let t = i as f32 * dt;
            // The player walks `walk` in the first second.
            let m = if t < 1.0 {
                [walk[0] * dt, walk[1] * dt]
            } else {
                [0.0, 0.0]
            };
            sim.step(&mut rs, &tune, (t * 1e6) as u64 + 1, dt, m, None, &mut push);
        }
        (sim, rs)
    }

    #[test]
    fn a_step_ahead_walks_the_body_under_the_head() {
        let (sim, rs) = run(0.0, [0.0, 1.0]);
        assert_eq!(rs.phase, Phase::Idle);
        assert_eq!(rs.counts.steps, 1, "{:?}", rs.counts);
        assert!(len2(sim.head) < 0.06, "left {:?}", sim.head);
        assert!((sim.ped[1] - 21.0).abs() < 0.06, "ped {:?}", sim.ped);
    }

    #[test]
    fn a_step_back_and_turned_camera() {
        let (sim, rs) = run(1.2, [0.6, -0.8]);
        assert!(rs.counts.steps >= 1);
        assert!(len2(sim.head) < 0.15, "left {:?}", sim.head);
    }

    /// A head that sways 0.2 m round a spot 0.25 m away never starts a run of little steps.
    #[test]
    fn a_swaying_head_does_not_shuffle() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let mut sim = Sim {
            ped: [0.0, 0.0],
            vel: [0.0, 0.0],
            head: [0.0, 0.25],
            cam_yaw: 0.0,
        };
        let mut push = None;
        let dt = 1.0 / 60.0;
        let mut sway_prev = 0.0;
        for i in 0..(60 * 60) {
            let t = i as f32 * dt;
            let sway = 0.1 * sinf(t * 1.3);
            let m = [0.0, sway - sway_prev];
            sway_prev = sway;
            sim.step(&mut rs, &tune, (t * 1e6) as u64 + 1, dt, m, None, &mut push);
        }
        assert!(rs.counts.steps <= 3, "{:?}", rs.counts);
    }

    #[test]
    fn a_head_jump_is_not_a_step() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let s = Seen {
            head: [0.0, 0.0, 0.0],
            speed: 0.0,
            cam_yaw: 0.0,
            stick: [0.0, 0.0],
            allowed: true,
        };
        rs.decide(s, &tune, 1);
        let s2 = Seen {
            head: [0.0, 2.0, 0.0],
            ..s
        };
        for i in 1..40u64 {
            assert!(rs.decide(s2, &tune, i * 16_000).is_none());
        }
    }

    #[test]
    fn a_small_step_is_slid_exactly() {
        let (sim, rs) = run(0.4, [0.0, 0.45]);
        assert_eq!(rs.counts.slides, 1, "{:?}", rs.counts);
        assert!(len2(sim.head) < 0.04, "left {:?}", sim.head);
        assert!(rs.counts.pushed_s == 0.0);
    }

    #[test]
    fn a_walk_the_wrong_way_stops() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let mut g = 0.8;
        let mut p = None;
        for i in 0..60u64 {
            let s = Seen {
                head: [0.0, g, 0.0],
                speed: 1.5,
                cam_yaw: 0.0,
                stick: p.unwrap_or([0.0, 0.0]),
                allowed: true,
            };
            p = rs.decide(s, &tune, i * 16_000 + 1);
            g += 0.02;
        }
        assert_eq!(rs.counts.wrong_way, 1, "{:?}", rs.counts);
    }

    #[test]
    fn a_crouch_does_not_step() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        for i in 0..120u64 {
            let k = (i as f32 / 60.0).min(1.0);
            let s = Seen {
                head: [0.30 * k, 0.08 * k, -0.25 * k],
                speed: 0.0,
                cam_yaw: 0.0,
                stick: [0.0, 0.0],
                allowed: true,
            };
            assert!(
                rs.decide(s, &tune, i * 16_000 + 1).is_none() && rs.slide.is_none(),
                "step at {i}"
            );
        }
    }

    #[test]
    fn a_lean_does_not_step() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let s = Seen {
            head: [0.0, 0.25, -0.1],
            speed: 0.0,
            cam_yaw: 0.0,
            stick: [0.0, 0.0],
            allowed: true,
        };
        for i in 0..200 {
            assert!(rs.decide(s, &tune, i * 16_000 + 1).is_none());
        }
        // Crouched and reaching far: no step either.
        let s = Seen {
            head: [0.0, 0.5, -0.4],
            ..s
        };
        for i in 0..200 {
            assert!(rs.decide(s, &tune, 4_000_000 + i * 16_000).is_none());
        }
    }

    /// Standing still 0.25 m behind the body for a while: slid slowly under the head (0.9.119).
    #[test]
    fn a_gap_that_stays_is_slid_slowly() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let mut sim = Sim {
            ped: [0.0, 0.0],
            vel: [0.0, 0.0],
            head: [0.0, -0.25],
            cam_yaw: 0.0,
        };
        let mut push = None;
        let dt = 1.0 / 60.0;
        let mut most = 0.0f32;
        for i in 0..(60 * 6) {
            let t = i as f32 * dt;
            let before = sim.ped;
            sim.step(
                &mut rs,
                &tune,
                (t * 1e6) as u64 + 1,
                dt,
                [0.0, 0.0],
                None,
                &mut push,
            );
            most = most.max(len2([sim.ped[0] - before[0], sim.ped[1] - before[1]]) / dt);
            if t < 1.9 {
                assert_eq!(rs.phase, Phase::Idle, "too soon at {t}");
            }
        }
        assert_eq!(rs.counts.drifts, 1, "{:?}", rs.counts);
        assert_eq!(rs.counts.steps, 0);
        assert!(len2(sim.head) < 0.04, "left {:?}", sim.head);
        assert!(most <= DRIFT_SPEED + 1e-3, "too fast {most}");
        assert!(push.is_none());
    }

    /// A head that keeps moving round a small gap is not slid.
    #[test]
    fn a_moving_small_gap_is_left_to_the_lean() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        for i in 0..600u64 {
            let t = i as f32 / 60.0;
            let s = Seen {
                head: [0.0, 0.18 + 0.06 * sinf(t * 2.0), 0.0],
                speed: 0.0,
                cam_yaw: 0.0,
                stick: [0.0, 0.0],
                allowed: true,
            };
            rs.decide(s, &tune, i * 16_667 + 1);
            assert!(rs.slide.is_none(), "slid at {t}");
        }
    }

    #[test]
    fn the_players_stick_wins() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let s = Seen {
            head: [0.0, 0.8, 0.0],
            speed: 0.0,
            cam_yaw: 0.0,
            stick: [0.0, 0.0],
            allowed: true,
        };
        assert!(rs.decide(s, &tune, 1).is_some());
        let s2 = Seen {
            stick: [-1.0, 0.0],
            speed: 1.0,
            ..s
        };
        assert!(rs.decide(s2, &tune, 300_000).is_none());
        assert_eq!(rs.counts.by_player, 1);
        // And no new step while it holds off.
        let s3 = Seen {
            speed: 0.0,
            stick: [0.0, 0.0],
            ..s
        };
        assert!(rs.decide(s3, &tune, 600_000).is_none());
    }

    #[test]
    fn a_push_that_does_not_reach_the_game_is_not_the_players_stick() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let s = Seen {
            head: [0.0, 0.8, 0.0],
            speed: 0.0,
            cam_yaw: 0.0,
            stick: [0.0, 0.0],
            allowed: true,
        };
        for i in 0..120u64 {
            rs.decide(s, &tune, i * 16_000 + 1);
        }
        assert_eq!(rs.counts.by_player, 0, "{:?}", rs.counts);
        assert_eq!(rs.counts.walls, 1, "{:?}", rs.counts);
    }

    #[test]
    fn a_wall_stops_it() {
        let tune = Tune::default();
        let mut rs = RoomStep::new();
        let s = Seen {
            head: [0.0, 0.8, 0.0],
            speed: 0.0,
            cam_yaw: 0.0,
            stick: [0.0, 0.0],
            allowed: true,
        };
        let mut last = None;
        for i in 0..120u64 {
            let st = Seen {
                stick: last.unwrap_or([0.0, 0.0]),
                ..s
            };
            last = rs.decide(st, &tune, i * 16_000 + 1);
        }
        assert_eq!(rs.counts.walls, 1, "{:?}", rs.counts);
        assert!(last.is_none());
    }

    #[test]
    fn stick_frame_matches_basis() {
        let t = Tune::default();
        // Camera facing +y (heading 0): world +y is ahead.
        let p = stick_towards([0.0, 1.0], 1.0, 0.0, &t);
        assert!(p[1] > 0.3 && p[0].abs() < 1e-4);
        // Heading 90 deg (left turn): ahead is world -x; world +y is to the right.
        let p = stick_towards([0.0, 1.0], 1.0, core::f32::consts::FRAC_PI_2, &t);
        assert!(p[0] > 0.3 && p[1].abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn sim_walk_is_a_square() {
        assert_eq!(sim_walk(0.0), (0.0, 0.0));
        assert_eq!(sim_walk(4.0), (1.0, 0.0));
        assert_eq!(sim_walk(9.0), (1.0, 0.8));
        assert_eq!(sim_walk(14.0), (0.0, 0.8));
        assert_eq!(sim_walk(19.0), (0.0, 0.0));
    }
}
