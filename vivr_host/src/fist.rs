//! (0.5.23) Fists: on foot with empty hands (the mod's `GAME_FISTS`, vivr 0.9.150), a trigger
//! closes that hand into a fist (the mod's fingers) and a fast swing of a closed hand is a punch:
//! the game gets X (its melee attack with empty hands, 0.5.24; it was RT) for a moment and that
//! controller buzzes. The controllers' own RT is not given to the game meanwhile (the trigger is
//! the fist); LT alone goes as ever (talk, pick up a body, loot, aim at someone), but not with
//! RT closed too or in a punch.
//!
//! The swing is measured from the head (so walking in the room never punches), as larp-vr 0.9.14
//! to 0.9.16 does it (GPL-3.0, github.com/egaliTechnology/larp-vr, `SwingMelee` in
//! `crates/larp-gpu/src/vr/mod.rs`): a hand moving at 1.75 m/s or more (not over 15 m/s, a
//! tracking jump) with its trigger at least 0.45 pulled punches; 90 ms of X, 380 ms before the
//! next punch, a buzz of 0.55 for 75 ms.
//!
//! (0.5.111) A knife or a bat hits the same way (the mod's `GAME_FISTS` and `GAME_NO_FIRE`
//! together, vivr 0.9.204): the right hand alone, with its trigger held. As in larp-vr 0.9.43 and
//! Rivas1985's LarpCity VR 0.9.340 (`melee_in_hand`, GPL-3.0-or-later).
//!
//! (0.5.130) With the mod's `real_punches` (`GAME_FISTS` and `GAME_AT_WHEEL` together, vivr 0.9.230)
//! the mod itself hits whoever the fist meets: a swing presses nothing and does not buzz here (the
//! mod asks for the buzz of a blow that lands). The triggers stay the fists' all the same.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::{log, shm};

const SPEED_MIN: f32 = 1.75;
const SPEED_MAX: f32 = 15.0;
const TRIGGER_HELD: f32 = 0.45;
const PULSE: Duration = Duration::from_millis(90);
const COOLDOWN: Duration = Duration::from_millis(380);
/// A fight goes on this long after the last punch.
const FIGHT: Duration = Duration::from_secs(4);
const BUZZ_FOR: Duration = Duration::from_millis(75);
pub(crate) const BUZZ: f32 = 0.55;
/// The mod's word counts while its hook calls go on (as in pad.rs).
const STALE: Duration = Duration::from_millis(300);

/// The swing detector: where each hand was from the head on the last headset frame.
#[derive(Default)]
struct Swing {
    prev: [Option<[f32; 3]>; 2],
    prev_at: Option<Instant>,
    cooldown_until: Option<Instant>,
}

impl Swing {
    /// One headset frame: the head, the hands (`None`: not placed) and which hands may punch
    /// (closed, fists on). Returns the hand that punched now, if any.
    fn step(
        &mut self,
        now: Instant,
        head: [f32; 3],
        hands: [Option<[f32; 3]>; 2],
        armed: [bool; 2],
    ) -> Option<usize> {
        let dt = self.prev_at.map(|t| now.saturating_duration_since(t));
        self.prev_at = Some(now);
        let valid_dt =
            dt.is_some_and(|d| d >= Duration::from_millis(4) && d <= Duration::from_millis(60));
        let secs = dt.map_or(0.0, |d| d.as_secs_f32());
        let ready = !self.cooldown_until.is_some_and(|t| now < t);
        let mut best: Option<(usize, f32)> = None;
        for (k, hand) in hands.into_iter().enumerate() {
            let Some(p) = hand else {
                self.prev[k] = None;
                continue;
            };
            let rel = [p[0] - head[0], p[1] - head[1], p[2] - head[2]];
            if let Some(o) = self.prev[k] {
                if armed[k] && valid_dt && ready {
                    let d = [rel[0] - o[0], rel[1] - o[1], rel[2] - o[2]];
                    let speed = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / secs;
                    // (0.5.43) A hand drawn back to the body, as after every punch, is not one.
                    if (SPEED_MIN..=SPEED_MAX).contains(&speed)
                        && !drawn_back(rel, d)
                        && best.is_none_or(|(_, s)| speed > s)
                    {
                        best = Some((k, speed));
                    }
                }
            }
            self.prev[k] = Some(rel);
        }
        let (k, _) = best?;
        self.cooldown_until = Some(now + COOLDOWN);
        Some(k)
    }
}

/// Whether a hand at `rel` from the head that moved by `d` was coming back to the body: mostly
/// towards the shoulders' height over it (25 cm under the eyes).
fn drawn_back(rel: [f32; 3], d: [f32; 3]) -> bool {
    let out = [rel[0], rel[1] + 0.25, rel[2]];
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let along = d[0] * out[0] + d[1] * out[1] + d[2] * out[2];
    along < -0.5 * len(d) * len(out)
}

/// (0.5.30) A hand counts as fast from this speed (m/s, from the head), measured over about
/// `FAST_OVER`, and until `FAST_KEEP` after it was last so (the game's picture comes later).
const FAST_SPEED: f32 = 0.35;
const FAST_OVER: Duration = Duration::from_millis(40);
const FAST_KEEP: Duration = Duration::from_millis(250);

/// Whether a hand moves fast (afw.rs asks from the drawing thread).
static HAND_FAST: AtomicBool = AtomicBool::new(false);

pub(crate) fn hand_fast() -> bool {
    HAND_FAST.load(Ordering::Relaxed)
}

/// Where the hands were from the head when last looked at, and when one was last fast.
#[derive(Default)]
struct Fast {
    prev: [Option<[f32; 3]>; 2],
    at: Option<Instant>,
    last: Option<Instant>,
}

impl Fast {
    fn step(&mut self, now: Instant, head: [f32; 3], hands: [Option<[f32; 3]>; 2]) -> bool {
        let dt = self.at.map(|t| now.saturating_duration_since(t));
        if dt.is_none_or(|d| d >= FAST_OVER) {
            // Longer than that, the headset frames had stopped: only a new start.
            let secs = dt.filter(|d| *d < FAST_OVER * 4).map(|d| d.as_secs_f32());
            for (k, hand) in hands.into_iter().enumerate() {
                let rel = hand.map(|p| [p[0] - head[0], p[1] - head[1], p[2] - head[2]]);
                if let (Some(a), Some(b), Some(secs)) = (self.prev[k], rel, secs) {
                    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let speed = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / secs;
                    if (FAST_SPEED..=SPEED_MAX).contains(&speed) {
                        self.last = Some(now);
                    }
                }
                self.prev[k] = rel;
            }
            self.at = Some(now);
        }
        self.last
            .is_some_and(|t| now.saturating_duration_since(t) < FAST_KEEP)
    }
}

#[derive(Default)]
struct State {
    swing: Swing,
    fast: Fast,
    /// The mod's count of hook calls as last seen, and when it last moved.
    calls: u32,
    calls_at: Option<Instant>,
    /// X is pressed for the game until then.
    pulse_until: Option<Instant>,
    /// Each controller buzzes until then.
    buzz_until: [Option<Instant>; 2],
    /// A punch's buzz not yet started by the bridge (puente: larp-vr owns the haptics).
    buzz_new: [bool; 2],
    /// The last punch.
    punched: Option<Instant>,
    /// For the log.
    on: bool,
    blade: bool,
    real: bool,
    punches: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// Whether the mod asks for fists now (its flag, its hook calls going on).
///
/// (0.5.42) Not while the player uses something (the triggers are the game's own there), but a
/// fight going on is not that.
///
/// (0.5.130) In a vehicle the same flag is the horn ([`horn`]).
pub(crate) fn wanted() -> bool {
    told(shm::GAME_FISTS)
        && !told(shm::GAME_IN_VEHICLE)
        && (!using() || with(|s| s.punched.is_some_and(|t| t.elapsed() < FIGHT)))
}

/// (0.5.111) Whether what swings is a knife or a bat in the right hand, not the fists. A gun with
/// no round in its chamber has `GAME_NO_FIRE` alone.
pub(crate) fn blade() -> bool {
    told(shm::GAME_FISTS | shm::GAME_NO_FIRE)
}

/// (0.5.130) Whether the mod itself hits with the fists: no X for a swing.
fn real() -> bool {
    told(shm::GAME_FISTS | shm::GAME_AT_WHEEL)
}

/// (0.5.130) Whether a hand pushes the middle of the steering wheel (the mod's `wheel_horn`, vivr
/// 0.9.230, horn.rs): the flags of a vehicle and of fists together.
pub(crate) fn horn() -> bool {
    told(shm::GAME_FISTS | shm::GAME_IN_VEHICLE)
}

/// (0.5.152) Whether the mod throws what the hand let go of: the trigger is pulled for it.
pub(crate) fn throws() -> bool {
    told(shm::GAME_ON_FOOT | shm::GAME_IN_VEHICLE)
}

/// Whether the mod says the phone is out now.
pub(crate) fn phone_out() -> bool {
    told(shm::GAME_PHONE)
}

/// Whether the mod says RB does something other than cover now (dive, eat).
pub(crate) fn wants_rb() -> bool {
    told(shm::GAME_RB)
}

/// Whether the mod says B must not reach the game now (the phone coming out or going away).
pub(crate) fn no_b() -> bool {
    told(shm::GAME_NO_B)
}

/// (0.5.176) Whether the line of the fishing rod is in the water (vivr 0.9.268, tool.rs): the flags of
/// using something and of no B together. The buttons are the game's own, B with them.
pub(crate) fn fishing() -> bool {
    told(shm::GAME_USING | shm::GAME_NO_B)
}

/// Whether the mod says the player is using something (a cash machine...).
pub(crate) fn using() -> bool {
    told(shm::GAME_USING)
}

fn told(flag: u32) -> bool {
    let Some(g) = shm::game_state() else {
        return false;
    };
    let now = Instant::now();
    with(|s| {
        if g.calls != s.calls {
            s.calls = g.calls;
            s.calls_at = Some(now);
        }
        s.calls_at.is_some_and(|t| now.duration_since(t) < STALE) && g.flags & flag == flag
    })
}

/// Every headset frame: the head's place and the hands' (the same space), and the triggers.
pub(crate) fn frame(head: Option<[f32; 3]>, hands: [Option<[f32; 3]>; 2], triggers: [f32; 2]) {
    let on = wanted();
    let blade = on && blade();
    let real = on && !blade && real();
    let now = Instant::now();
    with(|s| {
        if on != s.on || blade != s.blade || real != s.real {
            s.on = on;
            s.blade = blade;
            s.real = real;
            log!(
                "puños: {} (punches so far: {})",
                if blade {
                    "on (a knife or a bat in the hand: right trigger held, a fast swing is X for the game)"
                } else if real {
                    "on (empty hands on foot: the mod itself hits whoever a fist meets)"
                } else if on {
                    "on (empty hands on foot: the triggers make fists, a fast swing is X for the game)"
                } else {
                    "off"
                },
                s.punches
            );
        }
        let Some(head) = head.filter(|h| h.iter().all(|v| v.is_finite())) else {
            s.swing.prev = [None; 2];
            s.fast = Fast::default();
            HAND_FAST.store(false, Ordering::Relaxed);
            return;
        };
        HAND_FAST.store(s.fast.step(now, head, hands), Ordering::Relaxed);
        let armed = [0, 1].map(|k| on && may_swing(k, triggers[k], blade));
        let swung = s.swing.step(now, head, hands, armed);
        if real {
            // (A fight goes on, for `wanted`; the rest is the mod's.)
            s.punched = swung.map(|_| now).or(s.punched);
            s.pulse_until = None;
        } else if let Some(k) = swung {
            s.pulse_until = Some(now + PULSE);
            s.punched = Some(now);
            s.buzz_until[k] = Some(now + BUZZ_FOR);
            s.buzz_new[k] = true;
            s.punches += 1;
            if s.punches <= 3 || s.punches % 25 == 0 {
                log!(
                    "puños: punch {} with the {} hand{}",
                    s.punches,
                    if k == 0 { "left" } else { "right" },
                    if blade { "'s knife or bat" } else { "" }
                );
            }
        }
    });
}

/// Whether the hand `k` (0 left) may hit: its trigger held, and with a blade only the one that has it.
fn may_swing(k: usize, trigger: f32, blade: bool) -> bool {
    trigger.is_finite() && trigger >= TRIGGER_HELD && (k == 1 || !blade)
}

/// In the pad: whether X is pressed for a punch now. X is the game's melee with empty hands; RT
/// is its grapple (nothing at all with no one in reach), and RT with LT draws a weapon (0.5.24,
/// as larp-vr's af1a1eb and bcb1ee9 found; checked in the game on 24-12-2026).
pub(crate) fn punching() -> bool {
    let now = Instant::now();
    wanted() && with(|s| s.pulse_until.is_some_and(|t| now < t))
}

/// In the pad: the LT and RT the game gets from the controllers' own (`lt`, `rt`) with fists on.
pub(crate) fn game_triggers(lt: u8, rt: u8) -> (u8, u8) {
    if !wanted() {
        return (lt, rt);
    }
    if blade() {
        // The left hand is no fist: its trigger (lock on to someone) rests only for the hit.
        return (if punching() { 0 } else { lt }, 0);
    }
    fist_triggers(lt, rt, punching())
}

/// The right trigger is the fist, never the game's RT. The left one alone goes on (loot, talk,
/// lock on); with both closed (the guard) or in a punch it is a fist too.
fn fist_triggers(lt: u8, rt: u8, punch: bool) -> (u8, u8) {
    let both = f32::from(rt) >= TRIGGER_HELD * 255.0;
    (if punch || both { 0 } else { lt }, 0)
}

/// The controllers' rumble (left, right) with a punch's buzz added.
#[allow(dead_code)] // only the VODKA host vibrates the controllers itself
pub(crate) fn with_buzz(strength: [f32; 2]) -> [f32; 2] {
    let b = buzzing();
    [0, 1].map(|k| {
        if b[k] {
            strength[k].max(BUZZ)
        } else {
            strength[k]
        }
    })
}

/// The punches' buzzes to start now (each once), and for how long.
#[allow(dead_code)] // only the bridge (puente) starts the buzz itself
pub(crate) fn take_new_buzz() -> ([bool; 2], Duration) {
    (with(|s| std::mem::take(&mut s.buzz_new)), BUZZ_FOR)
}

/// Which controllers buzz for a punch now.
pub(crate) fn buzzing() -> [bool; 2] {
    let now = Instant::now();
    with(|s| s.buzz_until.map(|t| t.is_some_and(|t| now < t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_is_fast_only_while_it_moves_from_the_head() {
        let (mut f, t0) = (Fast::default(), Instant::now());
        let mut x = 0.0;
        let mut got = [false; 4];
        for n in 0..180u64 {
            // 90 a second: still, then 1 m/s, then still; the head walks all the time.
            if (45..75).contains(&n) {
                x += 0.011;
            }
            let walk = n as f32 * 0.02;
            let on = f.step(
                at(t0, n * 11),
                [walk, 1.6, 0.0],
                [None, Some([walk + x, 1.3, -0.3])],
            );
            match n {
                40 => got[0] = on,
                60 => got[1] = on,
                85 => got[2] = on,
                120 => got[3] = on,
                _ => {}
            }
        }
        assert_eq!(got, [false, true, true, false]);
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn a_fast_closed_hand_punches_once() {
        let (mut s, t0) = (Swing::default(), Instant::now());
        let head = [0.0, 1.6, 0.0];
        assert_eq!(
            s.step(t0, head, [None, Some([0.2, 1.3, -0.2])], [false, true]),
            None
        );
        // 3 cm in 11 ms: 2.7 m/s.
        assert_eq!(
            s.step(
                at(t0, 11),
                head,
                [None, Some([0.2, 1.3, -0.23])],
                [false, true]
            ),
            Some(1)
        );
        // Still fast, but within the cooldown.
        assert_eq!(
            s.step(
                at(t0, 22),
                head,
                [None, Some([0.2, 1.3, -0.26])],
                [false, true]
            ),
            None
        );
        assert_eq!(
            s.step(
                at(t0, 400),
                head,
                [None, Some([0.2, 1.3, -0.26])],
                [false, true]
            ),
            None
        );
        assert_eq!(
            s.step(
                at(t0, 411),
                head,
                [None, Some([0.2, 1.3, -0.30])],
                [false, true]
            ),
            Some(1)
        );
    }

    #[test]
    fn a_hand_drawn_back_does_not_and_a_hook_does() {
        let (mut s, t0) = (Swing::default(), Instant::now());
        let head = [0.0, 1.6, 0.0];
        s.step(t0, head, [None, Some([0.1, 1.45, -0.6])], [false, true]);
        assert_eq!(
            s.step(
                at(t0, 11),
                head,
                [None, Some([0.11, 1.44, -0.57])],
                [false, true]
            ),
            None
        );
        // Across, from the side to the front.
        s.step(
            at(t0, 22),
            head,
            [None, Some([0.3, 1.4, -0.4])],
            [false, true],
        );
        assert_eq!(
            s.step(
                at(t0, 33),
                head,
                [None, Some([0.27, 1.4, -0.42])],
                [false, true]
            ),
            Some(1)
        );
    }

    #[test]
    fn an_open_hand_or_a_slow_one_does_not() {
        let (mut s, t0) = (Swing::default(), Instant::now());
        let head = [0.0, 1.6, 0.0];
        s.step(t0, head, [Some([-0.2, 1.3, -0.2]), None], [false, false]);
        assert_eq!(
            s.step(
                at(t0, 11),
                head,
                [Some([-0.2, 1.3, -0.25]), None],
                [false, false]
            ),
            None
        );
        // 0.5 cm in 11 ms: 0.45 m/s.
        assert_eq!(
            s.step(
                at(t0, 22),
                head,
                [Some([-0.2, 1.3, -0.255]), None],
                [true, false]
            ),
            None
        );
    }

    #[test]
    fn the_triggers_are_fists_and_lt_alone_goes_on() {
        assert_eq!(fist_triggers(255, 0, false), (255, 0));
        assert_eq!(fist_triggers(0, 255, false), (0, 0));
        assert_eq!(fist_triggers(255, 255, false), (0, 0));
        assert_eq!(fist_triggers(255, 0, true), (0, 0));
    }

    #[test]
    fn a_blade_hits_with_the_right_hand_alone() {
        assert!(may_swing(1, 0.5, true) && !may_swing(0, 1.0, true));
        assert!(!may_swing(1, 0.2, true) && !may_swing(1, f32::NAN, true));
        assert!(may_swing(0, 0.5, false) && may_swing(1, 0.5, false));
    }

    #[test]
    fn walking_with_the_head_does_not() {
        let (mut s, t0) = (Swing::default(), Instant::now());
        s.step(
            t0,
            [0.0, 1.6, 0.0],
            [Some([0.2, 1.3, -0.2]), Some([-0.2, 1.3, -0.2])],
            [true; 2],
        );
        // Head and hands 3 cm ahead together.
        assert_eq!(
            s.step(
                at(t0, 11),
                [0.0, 1.6, -0.03],
                [Some([0.2, 1.3, -0.23]), Some([-0.2, 1.3, -0.23])],
                [true; 2]
            ),
            None
        );
    }

    #[test]
    fn a_tracking_jump_or_a_long_gap_does_not() {
        let (mut s, t0) = (Swing::default(), Instant::now());
        let head = [0.0, 1.6, 0.0];
        s.step(t0, head, [None, Some([0.2, 1.3, -0.2])], [false, true]);
        // 30 cm in 11 ms: 27 m/s.
        assert_eq!(
            s.step(
                at(t0, 11),
                head,
                [None, Some([0.2, 1.3, -0.5])],
                [false, true]
            ),
            None
        );
        // 200 ms without a frame.
        assert_eq!(
            s.step(
                at(t0, 211),
                head,
                [None, Some([0.2, 1.3, -0.6])],
                [false, true]
            ),
            None
        );
    }
}
