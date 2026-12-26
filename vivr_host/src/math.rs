//! Small pose maths in OpenXR's axes (+X right, +Y up, -Z ahead; quaternions x, y, z, w).

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub q: [f32; 4],
    pub p: [f32; 3],
}

impl Pose {
    pub(crate) const IDENTITY: Pose = Pose {
        q: [0.0, 0.0, 0.0, 1.0],
        p: [0.0; 3],
    };
}

/// `q` rotates `v`.
pub(crate) fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    // v + 2w(u x v) + 2 u x (u x v), with u = (x, y, z)
    let c1 = [
        y * v[2] - z * v[1],
        z * v[0] - x * v[2],
        x * v[1] - y * v[0],
    ];
    let c2 = [
        y * c1[2] - z * c1[1],
        z * c1[0] - x * c1[2],
        x * c1[1] - y * c1[0],
    ];
    [
        v[0] + 2.0 * (w * c1[0] + c2[0]),
        v[1] + 2.0 * (w * c1[1] + c2[1]),
        v[2] + 2.0 * (w * c1[2] + c2[2]),
    ]
}

/// The heading of `q` about +Y (radians, 0 = looking down -Z, positive to the left).
pub(crate) fn yaw_of(q: [f32; 4]) -> f32 {
    let f = rotate(q, [0.0, 0.0, -1.0]);
    if f[0].abs() < 1e-6 && f[2].abs() < 1e-6 {
        return 0.0; // looking straight up or down
    }
    (-f[0]).atan2(-f[2])
}

/// The heading of `q`'s forward (-Z) about +Y as [`yaw_of`] counts it, or `None` when that
/// forward points nearly straight up or down (|y| > 0.9: its heading means nothing then).
pub(crate) fn flat_yaw(q: [f32; 4]) -> Option<f32> {
    let f = rotate(q, [0.0, 0.0, -1.0]);
    let n = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    if !n.is_finite() || n < 1e-6 || (f[1] / n).abs() > 0.9 {
        return None;
    }
    Some((-f[0]).atan2(-f[2]))
}

/// The rotation by `yaw` about +Y.
pub(crate) fn from_yaw(yaw: f32) -> [f32; 4] {
    let (s, c) = (yaw * 0.5).sin_cos();
    [0.0, s, 0.0, c]
}

pub(crate) fn is_unit(q: [f32; 4]) -> bool {
    let n = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    n.is_finite() && (n - 1.0).abs() < 0.01
}

/// The yaw-only pose a flat screen is hung from: where the head is, turned to where it looks.
pub(crate) fn anchor_of(head: Pose) -> Pose {
    Pose {
        q: from_yaw(yaw_of(head.q)),
        p: head.p,
    }
}

/// The centre of a flat screen `distance` metres in front of `anchor`, facing it.
pub(crate) fn screen_pose(anchor: Pose, distance: f32) -> Pose {
    let ahead = rotate(anchor.q, [0.0, 0.0, -distance]);
    Pose {
        q: anchor.q,
        p: [
            anchor.p[0] + ahead[0],
            anchor.p[1] + ahead[1],
            anchor.p[2] + ahead[2],
        ],
    }
}

/// Tangents of the half angles (horizontal, vertical) a picture whose view has the shape
/// `aspect` (width over height), drawn with the field of view `fov_deg` (vertical, or horizontal with `horizontal`) covers, times `scale`.
pub(crate) fn fov_tangents(fov_deg: f32, aspect: f32, horizontal: bool, scale: f32) -> (f32, f32) {
    let t = (fov_deg.clamp(10.0, 170.0).to_radians() * 0.5).tan();
    let (th, tv) = if horizontal {
        (t, t / aspect)
    } else {
        (t * aspect, t)
    };
    (th * scale, tv * scale)
}

/// (0.5.51) The shape (width over height) of the view to ask of the game, whose vertical half angle
/// has the tangent `tv`, for eyes that see up to the tangent `side` to a side: just what they see,
/// and `margin` times that for the head's turns while the picture is on its way. `None`: not
/// known, or no narrower than the picture's own `widest`.
pub(crate) fn square_aspect(side: f32, tv: f32, margin: f32, widest: f32) -> Option<f32> {
    let aspect = side * margin / tv;
    (side > 0.3 && tv > 0.3 && aspect.is_finite() && aspect < widest * 0.95)
        .then_some(aspect.max(0.75))
}

/// (0.5.54) The shape as it is asked of the mod. vivr takes them up to 2.6 (viewport.rs), and 16:9 is
/// how it is told to leave the game's own: one that is really wanted goes a little over it (with a
/// picture that is not 16:9 the game's own would be narrower).
pub(crate) fn asked_shape(shape: f32) -> f32 {
    const NONE: f32 = 16.0 / 9.0;
    if (shape - NONE).abs() < 0.02 {
        NONE + 0.02
    } else {
        shape.min(2.5)
    }
}

/// How far sideways (as a part of the picture's width) one eye sees something at depth 1 (the
/// near plane, `near` metres away) moved, in a picture whose half width is `th` (a tangent), with
/// the eyes `ipd` metres apart. Something `z` metres away has the title's inverted depth
/// `near / z`, and moves by that depth times this.
///
/// (One eye is `ipd / 2` to the side; at `z` that is `ipd / (2 z th)` of the half width, so
/// `ipd / (4 z th)` of the width.)
pub(crate) fn stereo_shift(ipd: f32, near: f32, th: f32) -> f32 {
    if !(ipd > 0.0 && near > 0.0 && th > 0.0) {
        return 0.0;
    }
    ipd / (4.0 * near * th)
}

/// `width` x `height` made to fit in `max_w` x `max_h`, keeping its shape.
pub(crate) fn fit(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 || max_w == 0 || max_h == 0 || (width <= max_w && height <= max_h)
    {
        return (width.max(1), height.max(1));
    }
    let k = (max_w as f64 / width as f64).min(max_h as f64 / height as f64);
    (
        ((width as f64 * k) as u32).max(1),
        ((height as f64 * k) as u32).max(1),
    )
}

/// DXGI formats the headset's swapchain may have, best first: R8G8B8A8_UNORM_SRGB,
/// B8G8R8A8_UNORM_SRGB, R8G8B8A8_UNORM, B8G8R8A8_UNORM.
pub(crate) const TARGET_FORMATS: [i64; 4] = [29, 91, 28, 87];

pub(crate) fn choose_format(offered: &[i64]) -> Option<i64> {
    TARGET_FORMATS.iter().copied().find(|f| offered.contains(f))
}

/// The format keeps blue first.
pub(crate) fn is_bgra(format: i64) -> bool {
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
    };
    format == i64::from(DXGI_FORMAT_B8G8R8A8_UNORM.0)
        || format == i64::from(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB.0)
}

/// `a` then `b` applied first: the rotation `a * b`.
pub(crate) fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Where `q` looks: heading about +Y (as `yaw_of`) and pitch (radians, positive up).
pub(crate) fn look_of(q: [f32; 4]) -> (f32, f32) {
    let f = rotate(q, [0.0, 0.0, -1.0]);
    (yaw_of(q), f[1].clamp(-1.0, 1.0).asin())
}

/// The smallest signed difference `a - b` of two angles (radians).
pub(crate) fn angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (a - b) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

/// A panel that floats in front of the head without being stuck to it: it keeps its direction
/// (heading, pitch) until the head looks more than `follow` radians away from it, then glides
/// back in front (`dt`: seconds since the last call). `follow` 0: always in front.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LazyFollow {
    pub dir: Option<(f32, f32)>,
    pub gliding: bool,
}

impl LazyFollow {
    pub(crate) fn step(&mut self, head: (f32, f32), follow: f32, dt: f32) -> (f32, f32) {
        let Some((yaw, pitch)) = self.dir else {
            self.dir = Some(head);
            return head;
        };
        if follow <= 0.0 {
            self.dir = Some(head);
            return head;
        }
        let dy = angle_diff(head.0, yaw);
        let dp = head.1 - pitch;
        if !self.gliding && (dy.abs() > follow || dp.abs() > follow * 0.75) {
            self.gliding = true;
        }
        let out = if self.gliding {
            // About a quarter of a second to get most of the way.
            let k = 1.0 - (-dt.clamp(0.0, 0.2) / 0.12).exp();
            let next = (yaw + dy * k, pitch + dp * k);
            if dy.abs() < 1.5f32.to_radians() && dp.abs() < 1.5f32.to_radians() {
                self.gliding = false;
            }
            next
        } else {
            (yaw, pitch)
        };
        self.dir = Some(out);
        out
    }
}

/// The centre of a panel `distance` metres from `eye` towards `dir` (heading, pitch), facing the
/// eye, `up` metres above that line (along the panel's own up).
pub(crate) fn panel_pose(eye: [f32; 3], dir: (f32, f32), distance: f32, up: f32) -> Pose {
    let (s, c) = (dir.1 * 0.5).sin_cos();
    let q = qmul(from_yaw(dir.0), [s, 0.0, 0.0, c]);
    let o = rotate(q, [0.0, up, -distance]);
    Pose {
        q,
        p: [eye[0] + o[0], eye[1] + o[1], eye[2] + o[2]],
    }
}

/// How near the head's look and the back of the wrist must point at each other (cosines): to
/// show what is on it, and to keep it shown.
const WRIST_FACING: [f32; 2] = [0.70, 0.55];
const WRIST_LOOKED: [f32; 2] = [0.86, 0.78];

/// The left wrist as a watch: the centre of its face and how it is turned (right: along the
/// fingers, up: away from the thumb, towards the eyes: out of the back of the hand), from the
/// controller's grip pose, if the head looks at it.
pub(crate) fn wrist_pose(hand: Pose, head: Pose, shown: bool) -> Option<Pose> {
    // OpenXR's grip on a left hand: X out of the palm, Y from the fingers to the wrist, Z away from
    // the thumb. The face's X, Y and Z are the grip's -Y, Z and -X.
    let q = qmul(hand.q, [0.5, -0.5, -0.5, 0.5]);
    let o = rotate(hand.q, [-0.045, 0.13, 0.0]);
    let p = [hand.p[0] + o[0], hand.p[1] + o[1], hand.p[2] + o[2]];
    let to = [head.p[0] - p[0], head.p[1] - p[1], head.p[2] - p[2]];
    let l = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
    if !(0.05..1.2).contains(&l) {
        return None;
    }
    let dot = |a: [f32; 3]| (a[0] * to[0] + a[1] * to[1] + a[2] * to[2]) / l;
    let k = usize::from(shown);
    let facing = dot(rotate(hand.q, [-1.0, 0.0, 0.0]));
    let looked = dot(rotate(head.q, [0.0, 0.0, 1.0]));
    (facing > WRIST_FACING[k] && looked > WRIST_LOOKED[k]).then_some(Pose { q, p })
}

/// Part of a picture (left, top, right, bottom; 0 to 1) in its pixels: offset and size.
pub(crate) fn part_of(width: u32, height: u32, part: [f32; 4]) -> ([i32; 2], [i32; 2]) {
    let at = |v: f32, n: u32| ((v.clamp(0.0, 1.0) * n as f32).round() as i32).min(n as i32);
    let (x, y) = (at(part[0], width), at(part[1], height));
    (
        [x, y],
        [
            (at(part[2], width) - x).max(1),
            (at(part[3], height) - y).max(1),
        ],
    )
}

/// Height over width of the game's interface as it is laid out for its own 16:9 pictures.
pub(crate) const UI_SHAPE: f32 = 9.0 / 16.0;

/// (0.5.53) Where a part of the 16:9 interface (left, top, right, bottom, 0 to 1) is in the one of a
/// picture whose height over width is `shape`. In a taller picture its things are as big and stay by
/// the edge they are at (the upper half's by the top, the lower half's by the bottom); in a wider
/// one they are taken as where they were.
pub(crate) fn part_in(part: [f32; 4], shape: f32) -> [f32; 4] {
    if !shape.is_finite() || shape <= UI_SHAPE {
        return part;
    }
    let k = UI_SHAPE / shape;
    let [left, top, right, bottom] = part;
    if top + bottom < 1.0 {
        [left, top * k, right, bottom * k]
    } else {
        [left, 1.0 - (1.0 - top) * k, right, 1.0 - (1.0 - bottom) * k]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrist_parts_stay_by_their_edge() {
        let (radar, ammo) = ([0.0, 0.75, 0.25, 1.0], [0.75, 0.0, 1.0, 0.125]);
        assert_eq!(part_in(radar, UI_SHAPE), radar);
        assert_eq!(part_in(ammo, 0.4), ammo);
        // 3:2: 27/32 of the height each.
        let k = 27.0 / 32.0;
        let at = part_in(radar, 2.0 / 3.0);
        assert!((at[1] - (1.0 - 0.25 * k)).abs() < 1e-6 && at[3] == 1.0);
        assert_eq!([at[0], at[2]], [0.0, 0.25]);
        let at = part_in(ammo, 2.0 / 3.0);
        assert!(at[1] == 0.0 && (at[3] - 0.125 * k).abs() < 1e-6);
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn yaw_turns_left() {
        let q = from_yaw(std::f32::consts::FRAC_PI_2);
        assert!(
            close(rotate(q, [0.0, 0.0, -1.0]), [-1.0, 0.0, 0.0]),
            "90 degrees left of -Z is -X"
        );
        assert!((yaw_of(q) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(yaw_of(Pose::IDENTITY.q).abs() < 1e-6);
    }

    #[test]
    fn yaw_ignores_pitch() {
        // 30 degrees up about +X, then 40 degrees left about +Y: q = yaw * pitch.
        let (sp, cp) = (15f32.to_radians().sin(), 15f32.to_radians().cos());
        let pitch = [sp, 0.0, 0.0, cp];
        let yaw = from_yaw(40f32.to_radians());
        let q = mul(yaw, pitch);
        assert!((yaw_of(q) - 40f32.to_radians()).abs() < 1e-4);
        assert!(is_unit(q));
    }

    #[test]
    fn screen_hangs_in_front_of_where_the_head_looks() {
        // Looking 90 degrees left (towards -X), tilted: the screen is 2 m towards -X, upright.
        let tilt = mul(
            from_yaw(std::f32::consts::FRAC_PI_2),
            [0.2f32.sin(), 0.0, 0.0, 0.2f32.cos()],
        );
        let anchor = anchor_of(Pose {
            q: tilt,
            p: [1.0, 1.5, 0.0],
        });
        let s = screen_pose(anchor, 2.0);
        assert!(close(s.p, [-1.0, 1.5, 0.0]), "{:?}", s.p);
        assert!(close(rotate(s.q, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn tangents_follow_the_shape() {
        let (th, tv) = fov_tangents(90.0, 16.0 / 9.0, false, 1.0);
        assert!((tv - 1.0).abs() < 1e-5 && (th - 16.0 / 9.0).abs() < 1e-4);
        let (th, tv) = fov_tangents(90.0, 16.0 / 9.0, true, 2.0);
        assert!((th - 2.0).abs() < 1e-5 && (tv - 2.0 * 9.0 / 16.0).abs() < 1e-4);
    }

    #[test]
    fn the_view_is_no_wider_than_the_eyes_see() {
        let wide = 16.0 / 9.0;
        let a = square_aspect(1.2, 1.1708, 1.06, wide).unwrap();
        // What is asked covers the eyes, with the margin.
        let (th, tv) = fov_tangents(99.0, a, false, 1.0);
        assert!((th - 1.2 * 1.06).abs() < 1e-3 && (tv - 1.1708).abs() < 1e-3);
        // As wide as the picture already, or nothing known: the picture's own.
        assert_eq!(square_aspect(2.0, 1.17, 1.06, wide), None);
        assert_eq!(square_aspect(0.0, 1.17, 1.06, wide), None);
        assert_eq!(square_aspect(f32::NAN, 1.17, 1.06, wide), None);
        assert_eq!(square_aspect(1.2, 0.0, 1.06, wide), None);
    }

    #[test]
    fn stereo_shift_is_half_the_eyes_apart_over_the_width_seen() {
        // 64 mm between the eyes, a picture 2 m wide at 1 m (th = 1): something 1 m away moves
        // 32 mm of 2 m = 0.016 for one eye; with the near plane at 0.1 m its depth is 0.1.
        let k = stereo_shift(0.064, 0.1, 1.0);
        assert!((k * 0.1 - 0.016).abs() < 1e-6, "{k}");
        assert_eq!(stereo_shift(0.0, 0.1, 1.0), 0.0);
    }

    #[test]
    fn fits_and_formats() {
        assert_eq!(fit(1920, 1080, 4096, 4096), (1920, 1080));
        assert_eq!(fit(3840, 2160, 1920, 4096), (1920, 1080));
        assert_eq!(choose_format(&[87, 28, 10]), Some(28));
        assert_eq!(choose_format(&[10, 91]), Some(91));
        assert_eq!(choose_format(&[10]), None);
    }

    fn mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
        let [ax, ay, az, aw] = a;
        let [bx, by, bz, bw] = b;
        [
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw,
            aw * bw - ax * bx - ay * by - az * bz,
        ]
    }

    #[test]
    fn panel_looks_where_asked() {
        let q = qmul(from_yaw(0.5), [0.2f32.sin(), 0.0, 0.0, 0.2f32.cos()]);
        let (y, p) = look_of(q);
        assert!((y - 0.5).abs() < 1e-4 && (p - 0.4).abs() < 1e-4, "{y} {p}");
        let pose = panel_pose([0.0, 1.0, 0.0], (0.0, 0.0), 2.0, 0.0);
        assert!(close(pose.p, [0.0, 1.0, -2.0]));
        assert!((angle_diff(3.0, -3.0) - (6.0 - std::f32::consts::TAU)).abs() < 1e-5);
    }

    #[test]
    fn a_wrist_is_read_like_a_watch() {
        // The left forearm across the chest: the fingers to the right, the back of the hand at the
        // eyes (behind it, +Z), the thumb down. Grip X = -Z, Y = -X, Z = +Y.
        let hand = Pose {
            q: [-0.5, 0.5, 0.5, 0.5],
            p: [0.0, 0.0, -0.4],
        };
        assert!(close(rotate(hand.q, [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]));
        assert!(close(rotate(hand.q, [0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]));
        let w = wrist_pose(hand, Pose::IDENTITY, false).expect("looked at");
        assert!(
            close(rotate(w.q, [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0])
                && close(rotate(w.q, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0])
        );
        assert!(w.p[0] < -0.1);
        // Looking elsewhere, or the palm at the eyes: nothing.
        let away = Pose {
            q: from_yaw(1.2),
            p: [0.0; 3],
        };
        assert!(wrist_pose(hand, away, true).is_none());
        let palm = Pose {
            q: qmul(from_yaw(std::f32::consts::PI), hand.q),
            p: hand.p,
        };
        assert!(wrist_pose(palm, Pose::IDENTITY, true).is_none());
    }

    #[test]
    fn a_part_stays_in_the_picture() {
        assert_eq!(
            part_of(1920, 1080, [0.0, 0.75, 0.25, 1.0]),
            ([0, 810], [480, 270])
        );
        let (o, s) = part_of(1000, 500, [0.9, 0.5, 1.2, 1.1]);
        assert!(o[0] + s[0] <= 1000 && o[1] + s[1] <= 500);
    }

    #[test]
    fn panel_waits_then_glides() {
        let mut f = LazyFollow::default();
        assert_eq!(f.step((0.0, 0.0), 0.35, 0.011), (0.0, 0.0));
        // A small look aside: the panel stays.
        assert_eq!(f.step((0.2, 0.0), 0.35, 0.011), (0.0, 0.0));
        // Past the limit: it glides, and ends in front.
        let mut d = (0.0, 0.0);
        for _ in 0..200 {
            d = f.step((0.6, 0.0), 0.35, 0.011);
        }
        assert!((d.0 - 0.6).abs() < 0.03 && !f.gliding, "{d:?}");
    }

    #[test]
    fn a_shape_near_the_words_for_none_is_asked_a_little_wider() {
        for a in [1.775, 16.0 / 9.0, 1.79] {
            let got = asked_shape(a);
            assert!(got > a && got - 16.0 / 9.0 > 0.01, "{a}: {got}");
        }
        assert_eq!(asked_shape(1.41), 1.41);
        assert_eq!(asked_shape(3.0), 2.5);
    }
}
