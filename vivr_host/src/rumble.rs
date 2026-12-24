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
}
