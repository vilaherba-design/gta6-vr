//! Short cuts of the VR picture (0.5.11, thread "Quitar el fotograma que corta la VR").
//!
//! Every now and then the player sees the VR picture go for a moment and come back. This module
//! keeps what is needed to say, in the log, when each kind of cut happened (with the PC's clock,
//! so it can be matched with what the player saw) and how long it lasted: the headset taking the
//! focus away for a moment, the runtime not asking for a picture, a headset frame with nothing to
//! show, the headset's position not known for a moment, the headset loop or the game stalling, a
//! picture drawn far from where the head was, and a picture that came without its depth.
//!
//! The lines start with `corte HH:MM:SS.mmm:`.

use std::time::{Duration, Instant};

/// A short focus loss (the runtime's own overlay for a moment) keeps giving the head's position
/// to the mod; only a longer one (the headset taken off, the runtime's menu) withholds it.
pub(crate) const FOCUS_GRACE: Duration = Duration::from_millis(1500);
/// A head position the runtime stops giving for a moment is held at its last place this long.
pub(crate) const PLACE_HOLD: Duration = Duration::from_millis(500);
/// A headset loop round longer than this is a stall worth a line.
pub(crate) const WAIT_GAP: Duration = Duration::from_millis(60);
/// No new game picture for this long is a freeze worth a line.
pub(crate) const PICTURE_GAP: Duration = Duration::from_millis(250);
/// A picture shown this far from the head (degrees, metres) is worth a line.
pub(crate) const POSE_FAR_DEG: f32 = 40.0;
pub(crate) const POSE_FAR_M: f32 = 0.30;
/// The game's field of view changing by more than this between two pictures (degrees).
pub(crate) const FOV_JUMP_DEG: f32 = 5.0;
/// For how long pictures of another camera (another field of view) are left out before they
/// are taken as a real change of the VR camera's field of view.
pub(crate) const FOREIGN_HOLD: Duration = Duration::from_millis(700);
/// Pictures without depth in a row that are left out (the last stereo picture stays) before
/// the picture goes flat for want of depth.
pub(crate) const FLAT_SKIP: u32 = 3;
/// No run writes more cut lines than this.
const MAX_LINES: u32 = 3000;

/// A run of headset frames in which something was so.
#[derive(Default)]
pub(crate) struct Run {
    since: Option<Instant>,
    frames: u32,
}

impl Run {
    /// One headset frame; when a run ends, how many frames and how long it lasted.
    pub(crate) fn step(&mut self, on: bool, now: Instant) -> Option<(u32, Duration)> {
        match (on, self.since) {
            (true, None) => {
                self.since = Some(now);
                self.frames = 1;
                None
            }
            (true, Some(_)) => {
                self.frames += 1;
                None
            }
            (false, Some(t)) => {
                self.since = None;
                Some((self.frames, now.duration_since(t)))
            }
            (false, None) => None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn active(&self) -> bool {
        self.since.is_some()
    }
}

#[derive(Default)]
pub(crate) struct Cuts {
    /// When the session last stopped being focused (none while focused).
    pub unfocused_at: Option<Instant>,
    /// Frames the runtime said not to render, while the session runs.
    pub no_render: Run,
    /// Frames that were to show a picture and showed nothing.
    pub empty: Run,
    /// Frames without the headset's position.
    pub no_place: Run,
    /// The head's last known place, and when.
    pub last_place: Option<([f32; 3], Instant)>,
    /// When the last headset frame's wait came back.
    pub last_wait: Option<Instant>,
    /// When the last new game picture was taken, and its field of view.
    pub last_picture: Option<Instant>,
    pub last_fov: f32,
    /// Pictures without depth in a row, and how many were left out.
    pub no_depth_run: u32,
    pub no_depth_skipped: u32,
    /// Pictures of another camera being left out: since when, how many, their field of view;
    /// and how many were left out in all.
    pub foreign_since: Option<Instant>,
    pub foreign_n: u32,
    pub foreign_fov: f32,
    pub foreign_hidden: u32,
    /// Counted for the stats line: cuts of each kind since the start.
    pub total: u32,
    lines: u32,
}

impl Cuts {
    /// Whether one more cut line may be written (and counts it).
    pub(crate) fn line(&mut self) -> bool {
        self.total += 1;
        self.lines += 1;
        self.lines <= MAX_LINES
    }

    /// The head's position for this frame: the runtime's, or for a moment after it stops giving
    /// one the last known place (`held` then).
    pub(crate) fn place(
        &mut self,
        given: Option<[f32; 3]>,
        now: Instant,
    ) -> (Option<[f32; 3]>, bool) {
        match given {
            Some(p) => {
                self.last_place = Some((p, now));
                (Some(p), false)
            }
            None => match self.last_place {
                Some((p, at)) if now.duration_since(at) < PLACE_HOLD => (Some(p), true),
                _ => (None, false),
            },
        }
    }

    /// Whether the head's position is withheld from the mod for want of focus: only once the
    /// focus has been away for longer than a short overlay.
    pub(crate) fn focus_withheld(&self, focused: bool, now: Instant) -> bool {
        !focused
            && self
                .unfocused_at
                .is_none_or(|t| now.duration_since(t) >= FOCUS_GRACE)
    }
}

/// Angle between two unit quaternions (degrees).
pub(crate) fn angle_deg(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3])
        .abs()
        .min(1.0);
    2.0 * dot.acos().to_degrees()
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[macro_export]
macro_rules! cut {
    ($cuts:expr, $($arg:tt)*) => {
        if $cuts.line() {
            $crate::logger::write(format_args!("corte {}: {}", $crate::logger::clock(), format_args!($($arg)*)))
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_reports_its_length_when_it_ends() {
        let t0 = Instant::now();
        let mut r = Run::default();
        assert_eq!(r.step(false, t0), None);
        assert_eq!(r.step(true, t0), None);
        assert_eq!(r.step(true, t0 + Duration::from_millis(11)), None);
        assert!(r.active());
        let end = r.step(false, t0 + Duration::from_millis(22)).unwrap();
        assert_eq!(end.0, 2);
        assert_eq!(end.1, Duration::from_millis(22));
        assert!(!r.active());
    }

    #[test]
    fn a_lost_position_is_held_for_a_moment_only() {
        let t0 = Instant::now();
        let mut c = Cuts::default();
        assert_eq!(
            c.place(Some([1.0, 2.0, 3.0]), t0),
            (Some([1.0, 2.0, 3.0]), false)
        );
        assert_eq!(
            c.place(None, t0 + Duration::from_millis(100)),
            (Some([1.0, 2.0, 3.0]), true)
        );
        assert_eq!(
            c.place(None, t0 + PLACE_HOLD + Duration::from_millis(1)),
            (None, false)
        );
    }

    #[test]
    fn a_short_focus_loss_keeps_the_position() {
        let t0 = Instant::now();
        let mut c = Cuts::default();
        assert!(!c.focus_withheld(true, t0));
        c.unfocused_at = Some(t0);
        assert!(!c.focus_withheld(false, t0 + Duration::from_millis(600)));
        assert!(c.focus_withheld(false, t0 + FOCUS_GRACE));
        // Never focused yet (start of the session): withheld.
        assert!(Cuts::default().focus_withheld(false, t0));
    }

    #[test]
    fn angles_between_quaternions() {
        let id = [0.0, 0.0, 0.0, 1.0];
        assert!(angle_deg(id, id) < 0.01);
        let h = std::f32::consts::FRAC_PI_4; // 90 degrees about y
        let q = [0.0, h.sin(), 0.0, h.cos()];
        assert!((angle_deg(id, q) - 90.0).abs() < 0.1);
        assert!((distance([0.0; 3], [3.0, 4.0, 0.0]) - 5.0).abs() < 1e-6);
    }
}
