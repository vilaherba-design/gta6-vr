//! A limit on the game's rumble. The emulator passes an order on only when the game gives one, and
//! the last one is played until the next: when the game stops giving them with a motor on, the
//! controllers would shake for ever. So the rumble is silenced
//!
//! - after `SAME_FOR` without the slightest change (the game's own effects rise and fall), or
//! - on foot, after `ON_FOOT_FOR` without a pause, or
//! - (0.5.35) in a vehicle, after `DRIVING_FOR` without a pause: the engine and the road rumble all
//!   the time, never quite the same. Only what stands out from the usual level (a crash, a kerb, a
//!   shot) is played then,
//!
//! and comes back with the next new order (or, for the last two, after a pause).

use std::time::{Duration, Instant};

const SAME_FOR: Duration = Duration::from_millis(1500);
const ON_FOOT_FOR: Duration = Duration::from_secs(6);
const DRIVING_FOR: Duration = Duration::from_millis(1500);
/// How slowly the usual level follows the rumble in a vehicle (s), and how far above it a rumble
/// must be to be played.
const GAP: Duration = Duration::from_millis(700);
const USUAL_TAU_S: f32 = 1.0;
const OUT_BY: f32 = 0.10;
const OUT_TIMES: f32 = 1.35;
/// A change smaller than this is none; a rumble below it is a pause.
const LITTLE: f32 = 0.02;

/// Why the rumble was silenced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    Same,
    OnFoot,
    Driving,
}

#[derive(Default)]
pub(crate) struct Limit {
    level: (f32, f32),
    changed: Option<Instant>,
    began: Option<Instant>,
    cut: Option<Cut>,
    /// Since when the game asks for none.
    quiet: Option<Instant>,
    /// The usual level lately (the stronger motor), and when it was last brought up to date.
    usual: f32,
    usual_at: Option<Instant>,
}

impl Limit {
    /// The rumble to play for the game's `asked` (low, high), and the reason on the step that
    /// silences it.
    pub(crate) fn step(
        &mut self,
        asked: (f32, f32),
        on_foot: bool,
        now: Instant,
    ) -> ((f32, f32), Option<Cut>) {
        if asked.0.max(asked.1) < LITTLE {
            // An engine's rumble has short gaps: in a vehicle only a real pause starts over.
            let gap = *self.quiet.get_or_insert(now);
            if on_foot || now.duration_since(gap) >= GAP {
                *self = Self::default();
            }
            return (asked, None);
        }
        self.quiet = None;
        let began = *self.began.get_or_insert(now);
        let other =
            (asked.0 - self.level.0).abs() > LITTLE || (asked.1 - self.level.1).abs() > LITTLE;
        if other || self.changed.is_none() {
            self.level = asked;
            self.changed = Some(now);
        }
        let same = self
            .changed
            .is_some_and(|t| now.duration_since(t) >= SAME_FOR);
        let top = asked.0.max(asked.1);
        self.usual = match self.usual_at.replace(now) {
            Some(t) => {
                let dt = now.duration_since(t).as_secs_f32();
                self.usual + (top - self.usual) * (1.0 - (-dt / USUAL_TAU_S).exp())
            }
            None => top,
        };
        let driving = !on_foot
            && now.duration_since(began) >= DRIVING_FOR
            && top < self.usual * OUT_TIMES + OUT_BY;
        let long = on_foot && now.duration_since(began) >= ON_FOOT_FOR;
        let cut = match self.cut {
            Some(Cut::OnFoot) if on_foot => Some(Cut::OnFoot),
            _ if long => Some(Cut::OnFoot),
            _ if same => Some(Cut::Same),
            _ if driving => Some(Cut::Driving),
            _ => None,
        };
        let new = if self.cut.is_none() { cut } else { None };
        self.cut = cut;
        (if cut.is_some() { (0.0, 0.0) } else { asked }, new)
    }
}

/// (0.5.37) Each gun's own pulse. The game gives every gun the same full strength in both motors
/// and only a longer or shorter one (measured 25-12-2026: 0.78 and 0.98 for 0.15 s with a pistol,
/// 0.55 s with a shotgun). The mod (0.9.174) says in the flags which kind of gun has fired and
/// whether the left hand holds it: for a moment that gun's pulse is played in the hands that hold
/// it, and only a little of the game's own.
#[derive(Default)]
pub(crate) struct Guns {
    seen: u32,
    at: Option<Instant>,
    feel: usize,
    both: bool,
    pub(crate) shots: u32,
}

/// How strong, and for how long (ms): none, pistol, revolver, submachine gun, rifle, tactical
/// rifle, shotgun, sniper rifle, machine gun, launcher.
const FEELS: [(f32, u64); 10] = [
    (0.0, 0),
    (0.60, 70),
    (0.90, 130),
    (0.45, 45),
    (0.60, 55),
    (0.75, 90),
    (1.0, 190),
    (1.0, 230),
    (0.65, 60),
    (1.0, 320),
];
/// The game's own rumble of the shot comes some 90 ms later: it is over when it goes quiet after
/// `SOON`, at the latest after `GAMES`. This much of it is left meanwhile.
const SOON: Duration = Duration::from_millis(330);
const GAMES: Duration = Duration::from_millis(1100);
const QUIET: f32 = 0.05;
const GAMES_PART: f32 = 0.15;
/// The left hand on the gun gets this much.
const LEFT_PART: f32 = 0.7;

impl Guns {
    /// `flags`: the mod's now (0: none). `strength`: left, right.
    pub(crate) fn step(
        &mut self,
        flags: u32,
        strength: [f32; 2],
        how: f32,
        now: Instant,
    ) -> [f32; 2] {
        let feel = (flags >> 19 & 15) as usize;
        let count = (feel != 0).then_some(flags >> 16 & 7);
        if let Some(n) = count.filter(|n| *n != self.seen) {
            self.seen = n;
            if feel < FEELS.len() {
                self.shots = self.shots.wrapping_add(1);
                (self.at, self.feel, self.both) = (Some(now), feel, flags >> 23 & 1 != 0);
            }
        }
        let Some(since) = self
            .at
            .map(|t| now.duration_since(t))
            .filter(|d| *d < GAMES && (*d < SOON || strength.iter().any(|v| *v >= QUIET)))
        else {
            self.at = None;
            return strength;
        };
        let (power, ms) = FEELS[self.feel];
        // The second half of a pulse dies away.
        let x = since.as_secs_f32() * 1000.0 / ms as f32;
        let own = how
            * power
            * if x < 0.5 {
                1.0
            } else {
                (2.0 * (1.0 - x)).max(0.0)
            };
        let left = if self.both { own * LEFT_PART } else { 0.0 };
        [
            (strength[0] * GAMES_PART).max(left),
            (strength[1] * GAMES_PART).max(own),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn an_order_never_taken_back_is_silenced_and_a_new_one_plays() {
        let (mut l, t) = (Limit::default(), Instant::now());
        assert_eq!(l.step((0.5, 0.2), false, t), ((0.5, 0.2), None));
        assert_eq!(l.step((0.5, 0.2), false, at(t, 1400)).0, (0.5, 0.2));
        assert_eq!(
            l.step((0.5, 0.2), false, at(t, 1500)),
            ((0.0, 0.0), Some(Cut::Same))
        );
        assert_eq!(l.step((0.5, 0.2), false, at(t, 9000)), ((0.0, 0.0), None));
        assert_eq!(l.step((0.8, 0.2), false, at(t, 9010)).0, (0.8, 0.2));
    }

    #[test]
    fn a_changing_rumble_is_silenced_on_foot_and_in_a_vehicle() {
        for on_foot in [false, true] {
            let (mut l, t) = (Limit::default(), Instant::now());
            let mut cuts = 0;
            let mut last = (0.0, 0.0);
            for i in 0..200 {
                let v = if i % 2 == 0 { 0.3 } else { 0.5 };
                let (out, cut) = l.step((v, v), on_foot, at(t, i * 100));
                cuts += u32::from(cut.is_some());
                last = out;
            }
            assert_eq!((cuts, last), (1, (0.0, 0.0)));
            // In a vehicle a crash still comes through.
            assert_eq!(
                l.step((1.0, 0.8), on_foot, at(t, 20_000)).0 == (1.0, 0.8),
                !on_foot
            );
            // A pause gives it back.
            l.step((0.0, 0.0), on_foot, at(t, 20_100));
            // (In a vehicle a short gap is not one.)
            assert_eq!(
                l.step((0.4, 0.4), on_foot, at(t, 20_200)).0 == (0.4, 0.4),
                on_foot
            );
            l.step((0.0, 0.0), on_foot, at(t, 20_300));
            l.step((0.0, 0.0), on_foot, at(t, 21_100));
            assert_eq!(l.step((0.4, 0.4), on_foot, at(t, 21_200)).0, (0.4, 0.4));
        }
    }

    fn flags(shots: u32, feel: u32, both: bool) -> u32 {
        (shots & 7) << 16 | feel << 19 | u32::from(both) << 23 | 1
    }

    #[test]
    fn a_pistol_shakes_the_hand_that_holds_it() {
        let (mut g, t) = (Guns::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        // Nothing fired: the game's rumble as it was, also with no mod.
        assert_eq!(g.step(1, [0.3, 0.4], 1.0, at(0)), [0.3, 0.4]);
        assert_eq!(g.step(0, [0.3, 0.4], 1.0, at(10)), [0.3, 0.4]);
        let v = g.step(flags(1, 1, false), [0.78, 0.98], 1.0, at(20));
        assert!(v[0] < 0.13 && (v[1] - 0.60).abs() < 0.01, "{v:?}");
        let v = g.step(flags(1, 1, false), [0.78, 0.98], 1.0, at(120));
        assert!(v[1] < 0.16, "{v:?}");
        assert_eq!(
            g.step(flags(1, 1, false), [0.0, 0.0], 1.0, at(400)),
            [0.0; 2]
        );
        // The shot is over: another rumble (a blow) is played whole.
        assert_eq!(
            g.step(flags(1, 1, false), [0.5, 0.5], 1.0, at(420)),
            [0.5, 0.5]
        );
    }

    #[test]
    fn every_shot_of_a_burst_is_felt_and_a_shotgun_is_longer() {
        let (mut g, t) = (Guns::default(), Instant::now());
        let (mut up, mut was) = (0, 0.0);
        for ms in (0..1000).step_by(11) {
            let v = g.step(
                flags(1 + ms / 100, 4, true),
                [0.0; 2],
                1.0,
                t + Duration::from_millis(ms.into()),
            );
            up += u32::from(v[1] > 0.5 && was < 0.2);
            was = v[1];
            assert!(v[0] <= v[1]);
        }
        assert_eq!(up, 10);
        let (mut g, t) = (Guns::default(), Instant::now());
        g.step(flags(1, 6, true), [0.0; 2], 0.5, t);
        let v = g.step(
            flags(1, 6, true),
            [0.0; 2],
            0.5,
            t + Duration::from_millis(90),
        );
        assert!((v[1] - 0.5).abs() < 0.01 && v[0] > 0.3);
    }
}
