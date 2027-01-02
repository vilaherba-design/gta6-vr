//! (0.5.167) The subtitles by who speaks: the strip of the game's interface they are written in is cut
//! out of the panel and shown under the speaker's head, as far away as they are, and never further
//! from where the player looks than where it can be read.

use std::time::Instant;

use crate::math::{self, Pose};

/// Where the game writes them on its 16:9 interface (left, top, right, bottom, 0 to 1): from the radar
/// (to 449 of 1920) to the notices on the right (from 1492), three lines high (one more goes over the
/// others), and
/// above the mission's objective, which has its own row from 0.947 down and stays on the panel.
/// Their middle is the interface's. Measured in the game's pictures.
const STRIP: [f32; 4] = [0.2333, 0.790, 0.7735, 0.932];
/// The radar's icons stand out of it (to 475): this is the left of all but the widest words, which reach
/// the radar (447 to 1475) and go over them.
const LEFT: f32 = 0.2484;
/// The middle of the last line, the only one most times.
const LINE: f32 = 0.898;
/// How near and how far they are put (m).
const NEAR_M: f32 = 0.6;
const FAR_M: f32 = 12.0;
/// How much larger than on the panel.
const LARGER: f32 = 1.12;
/// From the head's joint down to the last line: as far as from the head to the chest, and this much
/// as seen from here (radians).
const BELOW_M: f32 = 0.27;
const BELOW: f32 = 0.055;
/// As far from the look as they go: to a side, down and up (radians: 23, 22 and 9 degrees).
const SIDE: f32 = 0.40;
const DOWN: f32 = 0.38;
const UP: f32 = 0.16;
/// How fast they follow (s).
const EASE_S: f32 = 0.10;

/// The strip in an interface whose height over width is `shape`. `wide`: the words are.
pub(crate) fn strip(shape: f32, wide: bool) -> [f32; 4] {
    let [left, top, right, bottom] = STRIP;
    let left = if wide { left } else { LEFT };
    math::part_in([left, top, right, bottom], shape)
}

/// The four parts of the panel round the strip: what it keeps.
pub(crate) fn round_it([left, top, right, bottom]: [f32; 4]) -> [[f32; 4]; 4] {
    [
        [0.0, 0.0, 1.0, top],
        [0.0, top, left, bottom],
        [right, top, 1.0, bottom],
        [0.0, bottom, 1.0, 1.0],
    ]
}

#[derive(Default)]
pub(crate) struct Speech {
    /// Heading, pitch and how far, as it is shown, and when.
    at: Option<([f32; 3], Instant)>,
}

impl Speech {
    /// Nobody to put them by.
    pub(crate) fn none(&mut self) {
        self.at = None;
    }

    /// The strip's pose and size (m). `speaker`: their head; `panel`: how wide the panel is and how
    /// far; `shape`, `long`: as in [`strip`].
    pub(crate) fn place(
        &mut self,
        head: Pose,
        speaker: [f32; 3],
        panel: [f32; 2],
        (shape, long): (f32, bool),
        now: Instant,
    ) -> (Pose, [f32; 2]) {
        let v: [f32; 3] = std::array::from_fn(|k| speaker[k] - head.p[k]);
        let flat = v[0].hypot(v[2]);
        let far = flat.hypot(v[1]).max(0.05);
        let look = math::look_of(head.q);
        // (Heading as `yaw_of`: to the left is more; right over or under the head it says nothing.)
        let yaw = if flat > 0.05 {
            (-v[0]).atan2(-v[2])
        } else {
            look.0
        };
        let pitch = v[1].atan2(flat.max(0.05)) - (BELOW_M / far.max(0.4)).atan() - BELOW;
        let want = [
            look.0 + math::angle_diff(yaw, look.0).clamp(-SIDE, SIDE),
            pitch.clamp(look.1 - DOWN, look.1 + UP),
            far.clamp(NEAR_M, FAR_M),
        ];
        let is = match self.at {
            Some((was, t)) => {
                let dt = now.duration_since(t).as_secs_f32().min(0.2);
                let k = 1.0 - (-dt / EASE_S).exp();
                [
                    was[0] + math::angle_diff(want[0], was[0]) * k,
                    was[1] + (want[1] - was[1]) * k,
                    was[2] + (want[2] - was[2]) * k,
                ]
            }
            None => want,
        };
        self.at = Some((is, now));
        let [left, top, right, bottom] = strip(shape, long);
        // As large to the eye as on the panel, at any distance.
        let wide = panel[0] / panel[1].max(0.1) * is[2] * LARGER;
        let size = [(right - left) * wide, (bottom - top) * wide * shape];
        let mut pose = math::panel_pose(head.p, (is[0], is[1]), is[2], 0.0);
        // The words are in the interface's middle and on their line, which are not the strip's.
        let line = math::part_in([0.5, LINE, 0.5, LINE], shape)[1];
        let o = [
            ((left + right) * 0.5 - 0.5) * wide,
            (line - (top + bottom) * 0.5) * wide * shape,
            0.0,
        ];
        let o = math::rotate(pose.q, o);
        for (p, o) in pose.p.iter_mut().zip(o) {
            *p += o;
        }
        (pose, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SHAPE: f32 = 9.0 / 16.0;
    const PANEL: [f32; 2] = [1.54, 1.5];

    /// Where the words' middle is, seen from the head at the middle: to the right, up, ahead.
    fn words(p: &Pose, size: [f32; 2]) -> [f32; 3] {
        let [left, top, right, bottom] = strip(SHAPE, true);
        let whole = size[0] / (right - left);
        let o = [
            (0.5 - (left + right) * 0.5) * whole,
            ((top + bottom) * 0.5 - LINE) * whole * SHAPE,
            0.0,
        ];
        let o = math::rotate(p.q, o);
        std::array::from_fn(|k| p.p[k] + o[k])
    }

    #[test]
    fn they_are_under_the_head_of_who_speaks() {
        let t = Instant::now();
        for (at, near) in [
            ([0.3f32, 0.05, -2.0], true),
            ([-1.5, 0.0, -7.0], true),
            ([0.0, 0.0, -0.5], false),
        ] {
            let (p, size) = Speech::default().place(Pose::IDENTITY, at, PANEL, (SHAPE, true), t);
            let w = words(&p, size);
            assert!((w[0] / w[2] - at[0] / at[2]).abs() < 0.02, "{at:?} {w:?}");
            let down = (w[1] / w[2].hypot(w[0])).atan() - (at[1] / at[2].hypot(at[0])).atan();
            assert!((-0.39..-0.07).contains(&down), "{at:?} {down}");
            // As far as they are, and the same size to the eye.
            let far = w[0].hypot(w[1]).hypot(w[2]);
            if near {
                assert!((far - at[0].hypot(at[1]).hypot(at[2])).abs() < 0.02);
            }
            assert!((size[0] / far - 0.5402 * 1.54 / 1.5 * LARGER).abs() < 0.01);
        }
    }

    #[test]
    fn they_are_always_where_they_can_be_read() {
        let t = Instant::now();
        // Behind, far to a side, over the head, under it.
        for at in [
            [0.2, 0.0, 3.0],
            [5.0, 0.0, 0.1],
            [0.0, 2.0, 0.0],
            [0.0, -2.0, -0.01],
        ] {
            let (p, size) = Speech::default().place(Pose::IDENTITY, at, PANEL, (SHAPE, true), t);
            let w = words(&p, size);
            let ahead = -w[2] / w[0].hypot(w[1]).hypot(w[2]);
            assert!(ahead > 0.85, "{at:?} {ahead}");
        }
    }

    #[test]
    fn they_glide_when_another_speaks() {
        let t = Instant::now();
        let mut s = Speech::default();
        let (a, b) = ([-0.5, 0.0, -2.0], [0.5, 0.0, -2.0]);
        let x = |s: &mut Speech, at, ms| {
            s.place(
                Pose::IDENTITY,
                at,
                PANEL,
                (SHAPE, true),
                t + Duration::from_millis(ms),
            )
            .0
            .p[0]
        };
        let first = x(&mut s, a, 0);
        let soon = x(&mut s, b, 11);
        assert!(soon > first && soon - first < 0.2);
        (0..60).for_each(|k| {
            x(&mut s, b, 22 + 11 * k);
        });
        let there = x(&mut s, b, 700);
        assert!((there - first - 1.0).abs() < 0.05, "{first} {there}");
        // The next conversation starts where it is.
        s.none();
        assert!((x(&mut s, a, 800) - first).abs() < 1e-3);
    }

    /// Rows of a 1080 high picture of the game's, with their black edge.
    #[test]
    fn the_strip_has_the_words_and_not_the_objective() {
        let [_, top, _, bottom] = strip(SHAPE, true).map(|v| v * 1080.0);
        let [left, _, right, _] = strip(SHAPE, true).map(|v| v * 1920.0);
        assert!(left < 448.5 && right > 1478.0 && right < 1490.0);
        assert!(strip(SHAPE, false)[0] * 1920.0 > 476.0);
        assert!(top < 905.0 - 48.0 && bottom > 989.0 + 10.0 && bottom < 1023.0 - 10.0);
    }

    #[test]
    fn the_panel_keeps_all_but_the_strip() {
        for shape in [SHAPE, 0.9] {
            let s = strip(shape, false);
            let area = |p: [f32; 4]| (p[2] - p[0]) * (p[3] - p[1]);
            let all: f32 = round_it(s).into_iter().map(area).sum::<f32>() + area(s);
            assert!((all - 1.0).abs() < 1e-5);
            assert!(round_it(s).iter().all(|p| p[2] > p[0] && p[3] > p[1]));
        }
    }
}
