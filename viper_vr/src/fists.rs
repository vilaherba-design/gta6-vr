//! Punches with the controllers (`fists`, off by default): a fist that moves fast enough through
//! another ped's head or body hits it there, with the game's own damage and a push along the punch.
//!
//! The mod already puts the player's hands where the controllers are (`Frame::reach` in lib.rs,
//! and `pose.rs`), after the game's animation. So the game's own punch animation would not show
//! on the arms, and the punch has to come from the controller itself.
//!
//! Two halves, because the hook calls have no `Game` and must not allocate, log or wait:
//! - Every hook call ([`Tracker::sample`], under the per-call lock) notes where each fist is,
//!   against the player's body (to tell a punch from walking or turning) and in the world. A
//!   stretch the fist covers at `fist_speed` or more against the body is kept. Only on foot,
//!   with empty hands (with a weapon the hands aim), while the mod places the arms.
//! - The timer ([`strike`]) takes the stretches kept since its last run, looks for peds around the
//!   player and tests each stretch against each ped's head and body ([`hit`]). The first one hit
//!   by a hand gets the damage ([`viper::Ped::damage`]: "the way the game does: hit reaction,
//!   downed, death") and a push at the point hit ([`viper::Entity::apply_force`]).
//!
//! What is not known yet, and needs testing in the game: how GTA VI's peds react to that damage
//! and push (the strength of both are settings), how well the simple body below matches theirs
//! (the mod does not read other peds' bones), and what the police make of it. VIper's damage has
//! no attacker, so the game may not count the player as the one who hit.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viper::query::Force;
use viper::{DeathState, Game};
use viper_rt::math::Vec3;

/// The body of another ped, in metres along the world's up from its origin (the place the game
/// gives for the ped). Not read from its bones: taken from the player's own, as this mod reads
/// them. On foot the eyes sit 0.66 m above the player's origin (`foot_height`, tuned in game),
/// so the head is a ball around that height, and the body a rounded column from the hips to the
/// shoulders. Approximate: a tester's log says how often each part is hit.
const HEAD_UP: f32 = 0.62;
const HEAD_RADIUS: f32 = 0.13;
const BODY_LOW: f32 = -0.25;
const BODY_HIGH: f32 = 0.45;
const BODY_RADIUS: f32 = 0.20;
/// A fist is about this thick around the controller's grip (m).
const FIST_RADIUS: f32 = 0.05;

/// Default of `fist_speed`: a hand moving at least this fast against the player's body (m/s) is
/// punching. Waving and reaching stay well below it; a real punch goes several times faster.
pub const DEFAULT_SPEED: f32 = 3.0;
/// Default of `fist_damage` (the game's health points per hit; a head hit counts double).
pub const DEFAULT_DAMAGE: i32 = 15;
/// Default of `fist_push`: the push given at the point hit (an impulse, N·s; 0: none).
pub const DEFAULT_PUSH: f32 = 60.0;

/// Peds are looked for this far around the player (m): an arm and a step.
const SEARCH_RADIUS: f32 = 2.5;
/// After a hit a hand hits again only this much later (us): one punch, one hit.
const HIT_GAP_US: u64 = 400_000;
/// Two samples further apart than this (us) are not one motion (VR paused, a stall).
const MAX_SAMPLE_GAP_US: u64 = 100_000;
/// Fast stretches kept per hand between two runs of the timer (which may stall for 0.5 s; then
/// the newest stretch grows instead).
const KEPT: usize = 24;

/// A stretch the fist covered fast, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: Vec3,
    pub to: Vec3,
    /// Against the player's body (m/s).
    pub speed: f32,
}

const NO_STRETCH: Stretch = Stretch {
    from: Vec3::ZERO,
    to: Vec3::ZERO,
    speed: 0.0,
};

/// The fast stretches of one hand, oldest first.
#[derive(Clone, Copy, Debug)]
pub struct Stretches {
    list: [Stretch; KEPT],
    n: usize,
}

impl Stretches {
    const NONE: Stretches = Stretches {
        list: [NO_STRETCH; KEPT],
        n: 0,
    };

    pub fn as_slice(&self) -> &[Stretch] {
        &self.list[..self.n]
    }

    fn push(&mut self, s: Stretch) {
        if self.n < KEPT {
            self.list[self.n] = s;
            self.n += 1;
        } else {
            let last = &mut self.list[KEPT - 1];
            last.to = s.to;
            last.speed = last.speed.max(s.speed);
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Hand {
    /// The last sample: when, against the body (the player's axes) and in the world.
    last: Option<(u64, Vec3, Vec3)>,
    kept: Stretches,
}

/// Each fist from one hook call to the next (left, right).
pub struct Tracker {
    hands: [Hand; 2],
}

impl Tracker {
    pub const fn new() -> Self {
        let hand = Hand {
            last: None,
            kept: Stretches::NONE,
        };
        Self {
            hands: [hand, hand],
        }
    }

    /// One hook call: where fist `k` (0 left, 1 right) is against the body (`body`, the player's
    /// axes) and in the world (`world`); `None` when it is not placed. A stretch covered at
    /// `min_speed` or more against the body is kept for the timer.
    pub fn sample(&mut self, now_us: u64, k: usize, at: Option<(Vec3, Vec3)>, min_speed: f32) {
        let Some(hand) = self.hands.get_mut(k) else {
            return;
        };
        let Some((body, world)) = at.filter(|(b, w)| b.is_finite() && w.is_finite()) else {
            hand.last = None;
            return;
        };
        if let Some((then, body0, world0)) = hand.last {
            let dt = now_us.saturating_sub(then);
            if dt > 0 && dt <= MAX_SAMPLE_GAP_US {
                let speed = (body - body0).length() / (dt as f32 / 1_000_000.0);
                if speed >= min_speed {
                    hand.kept.push(Stretch {
                        from: world0,
                        to: world,
                        speed,
                    });
                }
            }
        }
        hand.last = Some((now_us, body, world));
    }

    /// The stretches kept since the last take (left, right), which are then forgotten.
    pub fn take(&mut self) -> [Stretches; 2] {
        let out = [self.hands[0].kept, self.hands[1].kept];
        for hand in &mut self.hands {
            hand.kept = Stretches::NONE;
        }
        out
    }

    /// Forgets everything (VR off, the arms paused, another ped).
    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

/// The part of a ped a punch lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Body,
}

/// The point of segment `a`..`b` closest to point `p`, as the fraction along it.
fn closest_on_segment(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    let d = b - a;
    let len2 = d.dot(d);
    if len2 <= f32::EPSILON {
        return 0.0;
    }
    ((p - a).dot(d) / len2).clamp(0.0, 1.0)
}

/// The closest points of segments `p1`..`q1` and `p2`..`q2`, as fractions along each
/// (Ericson, Real-Time Collision Detection, 5.1.9).
fn closest_between_segments(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (f32, f32) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    if a <= f32::EPSILON && e <= f32::EPSILON {
        return (0.0, 0.0);
    }
    if a <= f32::EPSILON {
        return (0.0, (f / e).clamp(0.0, 1.0));
    }
    let c = d1.dot(r);
    if e <= f32::EPSILON {
        return ((-c / a).clamp(0.0, 1.0), 0.0);
    }
    let b = d1.dot(d2);
    let denom = a * e - b * b;
    let mut s = if denom > f32::EPSILON {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (s, t)
}

/// Whether a fist going from `from` to `to` (world) touches the ped whose origin is at `origin`
/// (see [`HEAD_UP`]), and where: the part and the point of the fist's path closest to it. The
/// head wins when both are touched.
pub fn hit(from: Vec3, to: Vec3, origin: Vec3) -> Option<(Part, Vec3)> {
    if !from.is_finite() || !to.is_finite() || !origin.is_finite() {
        return None;
    }
    let up = Vec3::new(0.0, 0.0, 1.0);
    let path = |s: f32| from + (to - from) * s;
    let head = origin + up * HEAD_UP;
    let s = closest_on_segment(from, to, head);
    if (path(s) - head).length() <= HEAD_RADIUS + FIST_RADIUS {
        return Some((Part::Head, path(s)));
    }
    let (low, high) = (origin + up * BODY_LOW, origin + up * BODY_HIGH);
    let (s, t) = closest_between_segments(from, to, low, high);
    let axis = low + (high - low) * t;
    if (path(s) - axis).length() <= BODY_RADIUS + FIST_RADIUS {
        return Some((Part::Body, path(s)));
    }
    None
}

/// The damage of a hit on `part` (a head hit counts double).
pub fn damage_for(part: Part, base: i32) -> i32 {
    match part {
        Part::Head => base.saturating_mul(2),
        Part::Body => base,
    }
}

/// When each hand last hit (us), for [`HIT_GAP_US`].
static LAST_HIT_US: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// For the log: fast stretches looked at, hits on heads and bodies, runs that found no ped near,
/// and damage or pushes the game refused.
static STRETCHES: AtomicU32 = AtomicU32::new(0);
static HEADS: AtomicU32 = AtomicU32::new(0);
static BODIES: AtomicU32 = AtomicU32::new(0);
static NOBODY: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// What the timer does with the stretches of one run (`stretches`, left and right). Returns a log
/// line for the first hit of the session only (each log line is a synchronous write).
pub fn strike(
    g: &Game<'_>,
    now_us: u64,
    stretches: &[Stretches; 2],
    damage: i32,
    push: f32,
) -> Option<alloc::string::String> {
    let total = stretches[0].n + stretches[1].n;
    if total == 0 {
        return None;
    }
    STRETCHES.fetch_add(total as u32, Ordering::Relaxed);
    let Ok(peds) = g.nearby_peds(SEARCH_RADIUS) else {
        return None;
    };
    let mut targets: alloc::vec::Vec<(viper::Ped<'_>, Vec3)> = alloc::vec::Vec::new();
    for p in peds {
        if !matches!(p.death_state(), Ok(DeathState::Alive)) {
            continue;
        }
        if !matches!(p.vehicle(), Ok(None)) {
            continue;
        }
        if let Ok(at) = p.position() {
            targets.push((p, at));
        }
    }
    if targets.is_empty() {
        NOBODY.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let mut first = None;
    for (k, hand) in stretches.iter().enumerate() {
        if now_us.saturating_sub(LAST_HIT_US[k].load(Ordering::Relaxed)) < HIT_GAP_US {
            continue;
        }
        let landed = hand.as_slice().iter().find_map(|s| {
            targets.iter().find_map(|(p, at)| {
                hit(s.from, s.to, *at).map(|(part, point)| (p, *at, part, point, s))
            })
        });
        let Some((ped, at, part, point, s)) = landed else {
            continue;
        };
        LAST_HIT_US[k].store(now_us, Ordering::Relaxed);
        match part {
            Part::Head => HEADS.fetch_add(1, Ordering::Relaxed),
            Part::Body => BODIES.fetch_add(1, Ordering::Relaxed),
        };
        let mut refused = ped.damage(damage_for(part, damage)).is_err();
        let along = s.to - s.from;
        let len = along.length();
        if push > 0.0 && len > f32::EPSILON {
            let e = ped.entity();
            // The point hit, in the ped's own axes from its centre (what the push takes).
            let offset = e
                .basis()
                .map(|[r, f, u]| {
                    let d = point - at;
                    Vec3::new(d.dot(r), d.dot(f), d.dot(u))
                })
                .unwrap_or(Vec3::ZERO);
            let _ = e.activate_physics();
            refused |= e
                .apply_force(Force::Impulse, along * (push / len), offset, false)
                .is_err();
        }
        if refused {
            REFUSED.fetch_add(1, Ordering::Relaxed);
        }
        if first.is_none() && HEADS.load(Ordering::Relaxed) + BODIES.load(Ordering::Relaxed) == 1 {
            first = Some(alloc::format!(
                "vr fists: first hit, {} hand on the {} at {:.1} m/s ({} damage, push {:.0}){}",
                if k == 0 { "left" } else { "right" },
                if part == Part::Head { "head" } else { "body" },
                s.speed,
                damage_for(part, damage),
                push,
                if refused {
                    "; the game refused the damage or the push"
                } else {
                    ""
                }
            ));
        }
    }
    first
}

/// The counts since the last call, for the log when VR goes off.
pub fn describe() -> alloc::string::String {
    alloc::format!(
        "{} fast stretches, hits head {} body {}, no ped near {} times, refused {}",
        STRETCHES.swap(0, Ordering::Relaxed),
        HEADS.swap(0, Ordering::Relaxed),
        BODIES.swap(0, Ordering::Relaxed),
        NOBODY.swap(0, Ordering::Relaxed),
        REFUSED.swap(0, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    #[test]
    fn a_fast_hand_is_kept_and_a_slow_one_is_not() {
        let mut t = Tracker::new();
        // 2 cm in 33 ms against the body: 0.6 m/s, a reach.
        t.sample(
            0,
            1,
            Some((v(0.2, 0.3, 0.4), v(10.2, 0.3, 0.4))),
            DEFAULT_SPEED,
        );
        t.sample(
            33_000,
            1,
            Some((v(0.2, 0.32, 0.4), v(10.2, 0.32, 0.4))),
            DEFAULT_SPEED,
        );
        assert_eq!(t.take()[1].n, 0);
        // 20 cm in 33 ms: 6 m/s, a punch.
        t.sample(
            66_000,
            1,
            Some((v(0.2, 0.52, 0.4), v(10.2, 0.52, 0.4))),
            DEFAULT_SPEED,
        );
        let taken = t.take();
        assert_eq!(taken[0].n, 0);
        assert_eq!(taken[1].n, 1);
        let s = taken[1].as_slice()[0];
        assert_eq!((s.from, s.to), (v(10.2, 0.32, 0.4), v(10.2, 0.52, 0.4)));
        assert!((s.speed - 6.06).abs() < 0.05);
        // Taken once only.
        assert_eq!(t.take()[1].n, 0);
    }

    #[test]
    fn walking_moves_the_fist_in_the_world_but_is_no_punch() {
        let mut t = Tracker::new();
        // Running at 7 m/s with the hand still against the body.
        t.sample(
            0,
            0,
            Some((v(-0.2, 0.3, 0.4), v(0.0, 0.0, 0.0))),
            DEFAULT_SPEED,
        );
        t.sample(
            33_000,
            0,
            Some((v(-0.2, 0.3, 0.4), v(0.0, 0.23, 0.0))),
            DEFAULT_SPEED,
        );
        assert_eq!(t.take()[0].n, 0);
    }

    #[test]
    fn a_gap_or_a_lost_hand_is_no_motion() {
        let mut t = Tracker::new();
        t.sample(
            0,
            1,
            Some((v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0))),
            DEFAULT_SPEED,
        );
        // 1 m in 0.5 s would be 2 m/s anyway, but a gap that long is not one motion.
        t.sample(
            500_000,
            1,
            Some((v(0.0, 2.0, 0.0), v(0.0, 2.0, 0.0))),
            DEFAULT_SPEED,
        );
        assert_eq!(t.take()[1].n, 0);
        // The hand is lost, then back far away: no stretch across the loss.
        t.sample(533_000, 1, None, DEFAULT_SPEED);
        t.sample(
            566_000,
            1,
            Some((v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0))),
            DEFAULT_SPEED,
        );
        assert_eq!(t.take()[1].n, 0);
        // Bad numbers are a lost hand.
        t.sample(
            599_000,
            1,
            Some((v(f32::NAN, 0.0, 0.0), v(0.0, 0.0, 0.0))),
            DEFAULT_SPEED,
        );
        t.sample(
            632_000,
            1,
            Some((v(0.0, 0.5, 0.0), v(0.0, 0.5, 0.0))),
            DEFAULT_SPEED,
        );
        assert_eq!(t.take()[1].n, 0);
    }

    #[test]
    fn a_full_list_grows_its_newest_stretch() {
        let mut t = Tracker::new();
        let mut y = 0.0;
        for i in 0..(KEPT as u64 + 5) {
            t.sample(
                i * 33_000,
                0,
                Some((v(0.0, y, 0.0), v(0.0, y, 0.0))),
                DEFAULT_SPEED,
            );
            y += 0.2;
        }
        let taken = t.take();
        assert_eq!(taken[0].n, KEPT);
        let last = taken[0].as_slice()[KEPT - 1];
        assert!((last.to.y - (y - 0.2)).abs() < 1e-4);
    }

    #[test]
    fn a_punch_to_the_face_hits_the_head() {
        let origin = v(0.0, 1.0, 0.0);
        let (part, point) = hit(v(0.0, 0.3, 0.6), v(0.0, 0.95, 0.62), origin).unwrap();
        assert_eq!(part, Part::Head);
        assert!((point.y - 0.95).abs() < 0.01);
    }

    #[test]
    fn a_punch_to_the_belly_hits_the_body() {
        let origin = v(0.0, 1.0, 0.0);
        let (part, _) = hit(v(0.0, 0.3, 0.1), v(0.0, 0.9, 0.1), origin).unwrap();
        assert_eq!(part, Part::Body);
    }

    #[test]
    fn a_punch_short_of_the_ped_or_past_its_side_misses() {
        let origin = v(0.0, 1.0, 0.0);
        // Stops 40 cm in front of the body.
        assert!(hit(v(0.0, 0.2, 0.2), v(0.0, 0.5, 0.2), origin).is_none());
        // Passes 40 cm to its side.
        assert!(hit(v(0.45, 0.6, 0.2), v(0.45, 1.4, 0.2), origin).is_none());
        // Over its head, under its feet.
        assert!(hit(v(0.0, 0.6, 1.2), v(0.0, 1.4, 1.2), origin).is_none());
        assert!(hit(v(0.0, 0.6, -0.9), v(0.0, 1.4, -0.9), origin).is_none());
        // Bad numbers.
        assert!(hit(v(f32::NAN, 0.0, 0.0), v(0.0, 1.0, 0.0), origin).is_none());
    }

    #[test]
    fn a_hook_across_the_jaw_hits_even_without_ending_in_it() {
        let origin = v(0.0, 1.0, 0.0);
        // From the side, through the head and out the other side within one call.
        let (part, point) = hit(v(-0.5, 0.95, 0.62), v(0.5, 0.95, 0.62), origin).unwrap();
        assert_eq!(part, Part::Head);
        assert!(point.x.abs() < 0.01);
    }

    #[test]
    fn closest_points_of_crossing_and_parallel_segments() {
        let (s, t) = closest_between_segments(
            v(-1.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(0.0, -1.0, 1.0),
            v(0.0, 1.0, 1.0),
        );
        assert!((s - 0.5).abs() < 1e-5 && (t - 0.5).abs() < 1e-5);
        let (s, _) = closest_between_segments(
            v(0.0, 0.0, 0.0),
            v(0.0, 0.0, 0.0),
            v(0.0, -1.0, 0.0),
            v(0.0, 1.0, 0.0),
        );
        assert_eq!(s, 0.0);
        let (s, t) = closest_between_segments(
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(0.0, 1.0, 0.0),
            v(1.0, 1.0, 0.0),
        );
        assert!(s.is_finite() && t.is_finite());
    }

    #[test]
    fn the_head_counts_double() {
        assert_eq!(damage_for(Part::Head, 15), 30);
        assert_eq!(damage_for(Part::Body, 15), 15);
        assert_eq!(damage_for(Part::Head, i32::MAX), i32::MAX);
    }
}
