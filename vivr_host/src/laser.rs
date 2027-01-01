//! (0.5.151, `menu_laser`) A laser on the flat screen while one of the game's own menus is open: the
//! right controller points, what it points at is chosen, and the trigger is A. The stick and the
//! buttons go on as they were.
//!
//! Here: where the ray meets the screen, the trigger, and what is seen of it (two small quads with
//! the rings' picture: a point and a beam). The mod (vivr 0.9.247, menulaser.rs) finds what lies there
//! in the game's menu and chooses it. They talk through the block `Local\VivrLaser1` (see
//! docs/PROTOCOLO_POSE.md). The trigger is only taken where the mod has found something to choose, so
//! on the map, in a scene or with an older mod it stays what it was.
//!
//! The idea, when a trigger counts and the moment the game is given to choose before A comes are from
//! ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 93f728d), `page_step` in
//! `crates/larp-hle/src/modules/gameinput/menumouse.rs`; written anew for this host.

use std::sync::atomic::{fence, AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::math::{rotate, Pose};

pub(crate) const MAGIC: u32 = 0x314C_5256; // "VRL1"
pub(crate) const SIZE: usize = 64;
/// The host's words (written between two counts of `SEQ`), then the mod's.
const SEQ: usize = 8;
/// 1: the laser is on the screen; 2: the setting is on.
const ON: usize = 12;
const X: usize = 16;
const Y: usize = 20;
const PRESSES: usize = 24;
const BEAT: usize = 32;
const FOUND: usize = 36;
const HEARD: usize = 40;

/// What the mod answers: a page of the game's menus listens; and something lies there to be chosen.
const LISTENS: u32 = 1;
const SOMETHING: u32 = 2;
/// An answer that has not been renewed for this long is none.
const FRESH: Duration = Duration::from_millis(250);

/// The trigger is pulled from here, and let go below the second.
const PULLED: f32 = 0.6;
const LET_GO: f32 = 0.4;
/// A comes once the mod says it has chosen what the laser is on for this pull, not at all if that takes
/// longer than this, and it lasts at least as long as the second.
const WAITS: Duration = Duration::from_millis(400);
const PULSE: Duration = Duration::from_millis(80);
/// A hand further from the screen than this points at nothing (m).
const FAR: f32 = 20.0;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_block(at: usize) {
    BLOCK.store(at, Ordering::Release);
}

pub(crate) fn has_block() -> bool {
    BLOCK.load(Ordering::Acquire) != 0
}

/// For the pad's hook: A is down, and the right trigger is the laser's.
static A_DOWN: AtomicBool = AtomicBool::new(false);
static TAKES: AtomicBool = AtomicBool::new(false);

pub(crate) fn pad() -> (bool, bool) {
    (
        A_DOWN.load(Ordering::Relaxed),
        TAKES.load(Ordering::Relaxed),
    )
}

/// A screen: its middle and turn, and its width and height (m).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    pub pose: Pose,
    pub size: [f32; 2],
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1.0e-4).then(|| a.map(|v| v / l))
}

/// Where a hand's ray (its -Z) meets the screen: the point, and its place on the picture (0 to 1, from
/// the top left).
pub(crate) fn hit(screen: &Screen, hand: &Pose) -> Option<([f32; 3], [f32; 2])> {
    let way = rotate(hand.q, [0.0, 0.0, -1.0]);
    let [right, up, out] =
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| rotate(screen.pose.q, axis));
    // From the front only.
    let (ahead, before) = (-dot(way, out), dot(sub(hand.p, screen.pose.p), out));
    if ahead < 0.05 || before <= 0.0 {
        return None;
    }
    let far = before / ahead;
    if !far.is_finite() || far > FAR {
        return None;
    }
    let at = add(hand.p, way, far);
    let from = sub(at, screen.pose.p);
    let on = [
        0.5 + dot(from, right) / screen.size[0],
        0.5 - dot(from, up) / screen.size[1],
    ];
    on.iter()
        .all(|v| (0.0..=1.0).contains(v))
        .then_some((at, on))
}

/// The turn of a thin quad from `a` to `b` (its X) that faces `eye`, and its length.
pub(crate) fn beam(a: [f32; 3], b: [f32; 3], eye: [f32; 3]) -> Option<(Pose, f32)> {
    let long = sub(b, a);
    let x = unit(long)?;
    let mid = add(a, long, 0.5);
    let to = sub(eye, mid);
    let z = unit(add(to, x, -dot(to, x)))?;
    let y = cross(z, x);
    Some((
        Pose {
            q: of_axes(x, y, z),
            p: mid,
        },
        dot(long, long).sqrt(),
    ))
}

/// The turn whose X, Y and Z axes these are.
fn of_axes(x: [f32; 3], y: [f32; 3], z: [f32; 3]) -> [f32; 4] {
    let trace = x[0] + y[1] + z[2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (y[2] - z[1]) / s,
            (z[0] - x[2]) / s,
            (x[1] - y[0]) / s,
            0.25 * s,
        ]
    } else if x[0] > y[1] && x[0] > z[2] {
        let s = (1.0 + x[0] - y[1] - z[2]).sqrt() * 2.0;
        [
            0.25 * s,
            (y[0] + x[1]) / s,
            (z[0] + x[2]) / s,
            (y[2] - z[1]) / s,
        ]
    } else if y[1] > z[2] {
        let s = (1.0 + y[1] - x[0] - z[2]).sqrt() * 2.0;
        [
            (y[0] + x[1]) / s,
            0.25 * s,
            (z[1] + y[2]) / s,
            (z[0] - x[2]) / s,
        ]
    } else {
        let s = (1.0 + z[2] - x[0] - y[1]).sqrt() * 2.0;
        [
            (z[0] + x[2]) / s,
            (z[1] + y[2]) / s,
            0.25 * s,
            (x[1] - y[0]) / s,
        ]
    };
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / l)
}

/// The trigger while the laser is there.
#[derive(Default)]
struct Pull {
    down: bool,
    /// This pull is the laser's, until the trigger is let go.
    own: Option<Own>,
    presses: u32,
}

#[derive(Clone, Copy)]
enum Own {
    /// Since then the mod is asked to choose.
    Asked(Instant),
    /// It has: A, from then on.
    Chosen(Instant),
    /// It did not: nothing comes of this pull.
    Lost,
}

impl Pull {
    /// `found`: the laser is on something that can be chosen; `heard`: the last press the mod has
    /// chosen for. Gives whether A is down, and whether the trigger is the laser's.
    fn step(&mut self, found: bool, heard: u32, trigger: f32, now: Instant) -> (bool, bool) {
        let down = trigger > if self.down { LET_GO } else { PULLED };
        if down && !self.down && found {
            self.own = Some(Own::Asked(now));
            self.presses = self.presses.wrapping_add(1);
        } else if let Some(Own::Asked(since)) = self.own {
            if heard == self.presses {
                self.own = Some(Own::Chosen(now));
            } else if now.duration_since(since) > WAITS {
                self.own = Some(Own::Lost);
            }
        }
        self.down = down;
        match self.own {
            None => (false, found),
            Some(Own::Asked(_)) => (false, true),
            Some(Own::Chosen(from)) if down || now.duration_since(from) < PULSE => (true, true),
            Some(_) => {
                if !down {
                    self.own = None;
                }
                (false, true)
            }
        }
    }
}

/// What is shown of it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub from: [f32; 3],
    pub at: [f32; 3],
    /// On something that can be chosen.
    pub found: bool,
}

#[derive(Default)]
pub(crate) struct Laser {
    pull: Pull,
    beat: u32,
    beat_at: Option<Instant>,
    was_on: bool,
    said: u32,
}

impl Laser {
    /// Every headset frame (the XR thread). `screen`: the flat screen, if it is shown; `hand`: where
    /// the right controller points from, if that is known; `trigger`: its trigger, also without the
    /// two (a pull goes on until the finger lets go). `wanted`: the setting, for the mod to be ready
    /// before the first menu.
    pub(crate) fn frame(
        &mut self,
        wanted: bool,
        screen: Option<Screen>,
        hand: Option<Pose>,
        trigger: f32,
    ) -> Option<Seen> {
        let now = Instant::now();
        let on = screen.zip(hand).and_then(|(s, h)| hit(&s, &h));
        let (state, heard) = self.answer(now);
        let found = on.is_some() && state >= SOMETHING;
        let (a, takes) = self.pull.step(found, heard, trigger, now);
        // (A does not go on into what comes after the menu.)
        A_DOWN.store(a && screen.is_some(), Ordering::Relaxed);
        TAKES.store(takes, Ordering::Relaxed);
        if wanted || self.was_on {
            publish(wanted, on.map(|o| o.1), self.pull.presses);
        }
        self.was_on = wanted;
        if found && self.said < 1 {
            self.said = 1;
            crate::log!("laser: the right controller chooses in the game's menu (menu_laser)");
        }
        let (from, at) = (hand?.p, on?.0);
        (state >= LISTENS).then_some(Seen { from, at, found })
    }

    fn answer(&mut self, now: Instant) -> (u32, u32) {
        let b = BLOCK.load(Ordering::Acquire);
        if b == 0 {
            return (0, 0);
        }
        // SAFETY: aligned words of our own mapping of SIZE bytes, never unmapped.
        let (beat, found, heard) = unsafe { (rd(b, BEAT), rd(b, FOUND), rd(b, HEARD)) };
        if beat != self.beat {
            (self.beat, self.beat_at) = (beat, Some(now));
        }
        if self.beat_at.is_some_and(|t| now.duration_since(t) < FRESH) {
            (found, heard)
        } else {
            (0, heard)
        }
    }

    /// No frames for the headset now: nothing is pressed, and the mod has nothing to look for.
    pub(crate) fn stop(&mut self) {
        A_DOWN.store(false, Ordering::Relaxed);
        TAKES.store(false, Ordering::Relaxed);
        if self.pull.own.is_some() {
            self.pull.own = Some(Own::Lost);
        }
        if std::mem::take(&mut self.was_on) {
            publish(false, None, self.pull.presses);
        }
    }
}

unsafe fn rd(b: usize, off: usize) -> u32 {
    std::ptr::read_volatile((b + off) as *const u32)
}
unsafe fn wr(b: usize, off: usize, v: u32) {
    std::ptr::write_volatile((b + off) as *mut u32, v);
}

fn publish(wanted: bool, on: Option<[f32; 2]>, presses: u32) {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 {
        return;
    }
    // SAFETY: as in `answer`; only this thread writes these words.
    unsafe {
        let seq = rd(b, SEQ) | 1;
        wr(b, SEQ, seq);
        fence(Ordering::SeqCst);
        wr(b, ON, u32::from(on.is_some()) | u32::from(wanted) << 1);
        let [x, y] = on.unwrap_or_default();
        wr(b, X, x.to_bits());
        wr(b, Y, y.to_bits());
        wr(b, PRESSES, presses);
        fence(Ordering::SeqCst);
        wr(b, SEQ, seq.wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{from_yaw, screen_pose};

    fn screen(yaw: f32) -> Screen {
        let anchor = Pose {
            q: from_yaw(yaw),
            p: [0.3, 1.6, -0.2],
        };
        Screen {
            pose: screen_pose(anchor, 2.2),
            size: [3.2, 1.8],
        }
    }

    #[test]
    fn the_ray_meets_the_screen_where_it_points() {
        for yaw in [0.0f32, 1.3, -2.6] {
            let s = screen(yaw);
            // A hand 0.3 m to the right of the head and 0.4 lower, straight ahead.
            let o = rotate(s.pose.q, [0.3, -0.4, 0.0]);
            let hand = Pose {
                q: s.pose.q,
                p: [0.3 + o[0], 1.6 + o[1], -0.2 + o[2]],
            };
            let (at, on) = hit(&s, &hand).unwrap();
            assert!((on[0] - (0.5 + 0.3 / 3.2)).abs() < 1.0e-4, "{on:?}");
            assert!((on[1] - (0.5 + 0.4 / 1.8)).abs() < 1.0e-4, "{on:?}");
            let d = sub(at, hand.p);
            assert!((dot(d, d).sqrt() - 2.2).abs() < 1.0e-3);
            // Turned away, beside it, and from behind.
            let away = Pose {
                q: crate::math::qmul(s.pose.q, from_yaw(3.0)),
                ..hand
            };
            assert!(hit(&s, &away).is_none());
            let aside = Pose {
                q: crate::math::qmul(s.pose.q, from_yaw(0.9)),
                ..hand
            };
            assert!(hit(&s, &aside).is_none());
            let o = rotate(s.pose.q, [0.0, 0.0, -5.0]);
            let behind = Pose {
                p: [hand.p[0] + o[0], hand.p[1], hand.p[2] + o[2]],
                ..hand
            };
            assert!(hit(&s, &behind).is_none());
        }
    }

    #[test]
    fn the_beam_goes_from_the_hand_to_the_point_and_faces_the_eyes() {
        let eye = [0.0, 1.6, 0.0];
        for (a, b) in [
            ([0.3, 1.2, -0.3], [0.5, 1.9, -2.2]),
            ([-0.3, 1.0, 0.2], [2.0, 1.0, 1.0]),
            ([0.2, 1.1, 0.3], [-0.4, 0.3, 2.2]),
        ] {
            let (pose, long) = beam(a, b, eye).unwrap();
            let x = rotate(pose.q, [1.0, 0.0, 0.0]);
            let end = add(pose.p, x, long * 0.5);
            assert!(
                sub(end, b).iter().all(|v| v.abs() < 1.0e-3),
                "{end:?} {b:?}"
            );
            let z = rotate(pose.q, [0.0, 0.0, 1.0]);
            assert!(dot(z, sub(eye, pose.p)) > 0.0);
        }
        assert!(beam(eye, eye, eye).is_none());
    }

    #[test]
    fn a_pull_on_something_is_a_and_the_rest_stays_the_triggers() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut p = Pull::default();
        // Nothing there: the game's own.
        assert_eq!(p.step(false, 0, 1.0, at(0)), (false, false));
        // Moved onto something with the trigger held: no press, but not for the game either.
        assert_eq!(p.step(true, 0, 1.0, at(10)), (false, true));
        assert_eq!(p.step(true, 0, 0.1, at(20)), (false, true));
        // A pull: A comes when the mod has chosen, and as long as it is held.
        assert_eq!(p.step(true, 0, 0.9, at(30)), (false, true));
        assert_eq!(p.presses, 1);
        assert_eq!(p.step(true, 0, 0.9, at(130)), (false, true));
        assert_eq!(p.step(true, 1, 0.9, at(140)), (true, true));
        assert_eq!(p.step(false, 1, 0.9, at(500)), (true, true));
        // The menu has gone: the same pull does not shoot.
        assert_eq!(p.step(false, 1, 0.0, at(510)), (false, true));
        assert_eq!(p.step(false, 1, 0.0, at(520)), (false, false));
        assert_eq!(p.step(false, 1, 1.0, at(530)), (false, false));
        // A quick one is long enough for the game.
        p.step(true, 1, 0.0, at(600));
        assert_eq!(p.step(true, 1, 1.0, at(610)), (false, true));
        assert_eq!(p.step(true, 1, 0.0, at(620)), (false, true));
        assert_eq!(p.step(true, 2, 0.0, at(680)), (true, true));
        assert_eq!(p.step(true, 2, 0.0, at(770)), (false, true));
        assert!(p.own.is_none());
        // The mod does not answer: no A, also not when it does at last, and the next pull is a new one.
        p.step(true, 2, 1.0, at(1000));
        assert_eq!(p.step(true, 2, 1.0, at(1401)), (false, true));
        assert_eq!(p.step(true, 3, 1.0, at(1410)), (false, true));
        assert_eq!(p.step(true, 3, 0.0, at(1420)), (false, true));
        p.step(true, 3, 1.0, at(1430));
        assert_eq!(p.step(true, 4, 1.0, at(1440)), (true, true));
    }
}
