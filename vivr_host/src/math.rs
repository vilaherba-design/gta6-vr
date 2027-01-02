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

/// (0.5.107) What an eye sees, as tangents: out to its own side, towards the nose, up and down. The
/// other eye's is the same in the mirror.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct EyeView {
    pub out: f32,
    pub nose: f32,
    pub up: f32,
    pub down: f32,
}

impl EyeView {
    /// All that either eye sees, from each one's angles (left, right, up, down; radians). `None`: not a view
    /// that a picture can be made of.
    pub(crate) fn of(left: [f32; 4], right: [f32; 4]) -> Option<EyeView> {
        if !left.iter().chain(&right).all(|a| a.is_finite()) {
            return None;
        }
        let most = |a: f32, b: f32| a.max(b).min(1.4).tan();
        let v = EyeView {
            out: most(-left[0], right[1]),
            nose: most(left[1], -right[0]),
            up: most(left[2], right[2]),
            down: most(-left[3], -right[3]),
        };
        let all = [v.out, v.nose, v.up, v.down];
        all.iter()
            .all(|t| t.is_finite() && (0.2..6.0).contains(t))
            .then_some(v)
    }

    /// Wider to both sides by `side` (times the tangents, as `square_margin`) and higher both ways by
    /// `tall` (times the angles, as `fov_margin`: the view without a shift is as high).
    pub(crate) fn times(self, side: f32, tall: f32) -> EyeView {
        EyeView {
            out: self.out * side,
            nose: self.nose * side,
            up: (self.up.atan() * tall).min(1.4).tan(),
            down: (self.down.atan() * tall).min(1.4).tan(),
        }
    }

    /// Wider to both sides by as many degrees as takes the outer one to the tangent `out`.
    pub(crate) fn turned(self, out: f32) -> EyeView {
        let more = (out.atan() - self.out.atan()).max(0.0);
        EyeView {
            out: self.out.max(out),
            nose: (self.nose.atan() + more).min(1.4).tan(),
            ..self
        }
    }

    /// Half its width and half its height.
    pub(crate) fn half(&self) -> (f32, f32) {
        ((self.out + self.nose) * 0.5, (self.up + self.down) * 0.5)
    }

    /// The vertical angle of a view as high with as much up as down (degrees).
    pub(crate) fn fov_deg(&self) -> f32 {
        2.0 * self.half().1.atan().to_degrees()
    }

    /// The left eye's angles as the mod takes them (left, right, up, down; radians), of the shape
    /// `aspect` (about the same middle).
    pub(crate) fn angles(&self, aspect: f32) -> [f32; 4] {
        let half = self.half().1 * aspect;
        let middle = (self.nose - self.out) * 0.5;
        [middle - half, middle + half, self.up, -self.down].map(f32::atan)
    }
}

/// The angles a picture covers (left, right, up, down; radians): half its width and height as
/// tangents, and its shift (`Cam::shift`).
pub(crate) fn covers((th, tv): (f32, f32), shift: [f32; 2]) -> [f32; 4] {
    [
        th * (shift[0] - 1.0),
        th * (shift[0] + 1.0),
        tv * (shift[1] + 1.0),
        tv * (shift[1] - 1.0),
    ]
    .map(f32::atan)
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
const WRIST_CALLS: f32 = 0.25;

/// The left wrist as a watch: the centre of its face and how it is turned (right: along the
/// fingers, up: away from the thumb, towards the eyes: out of the back of the hand), from the
/// controller's grip pose, if the head looks at it. `calls` (0.5.167): it flashes, and is there as
/// soon as its face can be seen at all.
pub(crate) fn wrist_pose(hand: Pose, head: Pose, shown: bool, calls: bool) -> Option<Pose> {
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
    (calls && facing > WRIST_CALLS || facing > WRIST_FACING[k] && looked > WRIST_LOOKED[k])
        .then_some(Pose { q, p })
}

/// A place on the same plane as `at`, so far to its right and above it (m).
pub(crate) fn beside(at: Pose, by: [f32; 2]) -> Pose {
    let o = rotate(at.q, [by[0], by[1], 0.0]);
    Pose {
        q: at.q,
        p: [at.p[0] + o[0], at.p[1] + o[1], at.p[2] + o[2]],
    }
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

/// (0.5.86) The markers in the world. The rows of the 16:9 interface above and below them (the bars
/// and the compass; the radar and the buttons) stay on the panel, to be read.
const MARKERS_TOP: f32 = 0.13;
const MARKERS_BOTTOM: f32 = 0.75;
/// Where the game writes about the marker looked at: a box always centred up and down, and what can
/// be done with it below (left, top, right, bottom of the 16:9 interface).
const CARD: [f32; 4] = [0.533, 0.33, 0.820, 0.75];
/// (0.5.95) The radar is at the left of the rows below; an icon at its top edge sticks out into the
/// rows of the markers, by up to `RADAR_OVER` of the 16:9 interface's height.
pub(crate) const RADAR_WIDE: f32 = 0.26;
pub(crate) const RADAR_OVER: f32 = 0.045;
/// How much larger than on the panel that is shown.
const CARD_LARGER: f32 = 1.25;
/// How far away the markers are shown (m): far enough to be single over what they mark.
const MARKERS_FAR: f32 = 50.0;
/// Empty rows between the parts of the panel's picture.
const PARTS_GAP: u32 = 4;

/// The rows with the markers in an interface of the height over width `shape`: from, to.
pub(crate) fn markers_rows(shape: f32) -> [f32; 2] {
    [
        part_in([0.0, 0.0, 1.0, MARKERS_TOP], shape)[3],
        part_in([0.0, MARKERS_BOTTOM, 1.0, 1.0], shape)[1],
    ]
}

/// What the game writes about a marker, in an interface of that shape.
pub(crate) fn card_part(shape: f32) -> [f32; 4] {
    let k = if shape.is_finite() && shape > UI_SHAPE {
        UI_SHAPE / shape
    } else {
        1.0
    };
    let [left, top, right, bottom] = CARD;
    [left, 0.5 + (top - 0.5) * k, right, 0.5 + (bottom - 0.5) * k]
}

/// What sticks out over the radar's top, in an interface of that shape.
pub(crate) fn radar_top(shape: f32) -> [f32; 4] {
    let k = if shape.is_finite() && shape > UI_SHAPE {
        UI_SHAPE / shape
    } else {
        1.0
    };
    let bottom = markers_rows(shape)[1];
    [0.0, bottom - RADAR_OVER * k, RADAR_WIDE, bottom]
}

/// The rows the panel's images have below the interface's own `height`, for the markers without
/// what is written, and that alone, and the wrist's parts.
pub(crate) fn markers_room(height: u32) -> u32 {
    let [radar, corner] = WRIST_PARTS.map(|p| p[3] - p[1]);
    wrist_row(height) - height + (height as f32 * radar.max(corner)).ceil() as u32 + 2
}

/// (0.5.176) What of the game's interface is shown on the left wrist: the radar with what sticks out of it,
/// and the corner with the stars, the rounds and the gun.
pub(crate) const WRIST_PARTS: [[f32; 4]; 2] = [
    [0.0, 790.0 / 1080.0, 481.0 / 1920.0, 1.0],
    [
        1640.0 / 1920.0,
        11.0 / 1080.0,
        1901.0 / 1920.0,
        197.0 / 1080.0,
    ],
];
/// That corner's height with no stars in it.
pub(crate) const CORNER_LOW: f32 = 0.110;
/// What is then left out of the panel: each of those, and the health (the watch's).
pub(crate) const OFF_RADAR: u32 = 1;
pub(crate) const OFF_CORNER: u32 = 2;
pub(crate) const OFF_HEALTH: u32 = 4;
/// No stars: that corner goes no further down than `CORNER_LOW`.
pub(crate) const OFF_LOW: u32 = 8;

/// The first row of the wrist's parts, under the markers'.
fn wrist_row(height: u32) -> u32 {
    height + height + (height as f32 * (CARD[3] - CARD[1])).ceil() as u32 + 3 * PARTS_GAP
}

/// As `markers_room`, without room for the wrist's parts.
pub(crate) fn markers_room_alone(height: u32) -> u32 {
    wrist_row(height) - height
}

/// Where the wrist's parts are in the panel's images, as `markers_at`.
pub(crate) fn wrist_at(width: u32, height: u32, shape: f32) -> [[i32; 4]; 2] {
    let y = wrist_row(height) as i32;
    let [radar, corner] = WRIST_PARTS.map(|p| part_of(width, height, part_in(p, shape)).1);
    [
        [0, y, radar[0], radar[1]],
        [radar[0] + PARTS_GAP as i32, y, corner[0], corner[1]],
    ]
}

/// Where those two, and `radar_top`, are in the panel's images (pixels: left, top, width, height), for an interface
/// drawn `width` x `height` of the shape `shape`.
pub(crate) fn markers_at(width: u32, height: u32, shape: f32) -> [[i32; 4]; 3] {
    let [top, bottom] = markers_rows(shape);
    let (_, all) = part_of(width, height, [0.0, top, 1.0, bottom]);
    let (_, card) = part_of(width, height, card_part(shape));
    let (_, radar) = part_of(width, height, radar_top(shape));
    let y = (height + PARTS_GAP) as i32;
    let below = y + all[1] + PARTS_GAP as i32;
    [
        [0, y, all[0], all[1]],
        [0, below, card[0], card[1]],
        [card[0] + PARTS_GAP as i32, below, radar[0], radar[1]],
    ]
}

/// A flat piece `part` of a picture that covers `size` (width and height, m, or tangents times a
/// distance) with its middle at `pose`: its own middle and size.
pub(crate) fn piece(pose: Pose, size: [f32; 2], part: [f32; 4]) -> (Pose, [f32; 2]) {
    let [left, top, right, bottom] = part;
    let o = rotate(
        pose.q,
        [
            ((left + right) * 0.5 - 0.5) * size[0],
            (0.5 - (top + bottom) * 0.5) * size[1],
            0.0,
        ],
    );
    (
        Pose {
            q: pose.q,
            p: [pose.p[0] + o[0], pose.p[1] + o[1], pose.p[2] + o[2]],
        },
        [(right - left) * size[0], (bottom - top) * size[1]],
    )
}

/// The markers over their places, and what is written about one beside the middle: middle and size
/// of each. `head`: the pose the game drew them with, for a view of the tangents `tan` to a side and
/// up. The panel is `panel` tangents wide.
pub(crate) fn markers_places(
    head: Pose,
    tan: (f32, f32),
    shape: f32,
    panel: f32,
) -> [(Pose, [f32; 2]); 2] {
    let ahead = rotate(head.q, [0.0, 0.0, -MARKERS_FAR]);
    let middle = Pose {
        q: head.q,
        p: [
            head.p[0] + ahead[0],
            head.p[1] + ahead[1],
            head.p[2] + ahead[2],
        ],
    };
    let size = [2.0 * tan.0 * MARKERS_FAR, 2.0 * tan.1 * MARKERS_FAR];
    let [top, bottom] = markers_rows(shape);
    // As large as on the panel and a little more, never larger than over the whole view; it stays
    // where it begins, and centred up and down on the middle.
    let small = (panel * CARD_LARGER / (2.0 * tan.0).max(0.1)).min(1.0);
    let card = card_part(shape);
    let wide = [size[0] * small, size[0] * small * shape];
    let (mut at, card_size) = piece(middle, wide, card);
    let back = rotate(head.q, [(card[0] - 0.5) * (size[0] - wide[0]), 0.0, 0.0]);
    at.p = [at.p[0] + back[0], at.p[1] + back[1], at.p[2] + back[2]];
    [
        piece(middle, size, [0.0, top, 1.0, bottom]),
        (at, card_size),
    ]
}

/// Whether the markers are open, from the mod's word (`told`: the picture is kept as with the weapon
/// wheel) and the direction pad (`held`: down). A touch only shows the radar, so only once it was
/// held for a moment, whenever the mod says it; and for a moment more after either ends, while they
/// fade: not on the small panel meanwhile (0.5.95).
#[derive(Default)]
pub(crate) struct Markers {
    open: bool,
    /// Since when it is held; and, open, since when it is no longer told and held.
    held: Option<std::time::Instant>,
    ended: Option<std::time::Instant>,
}

const MARKERS_AFTER: std::time::Duration = std::time::Duration::from_millis(200);
/// How long the game takes to fade them away.
const MARKERS_FADE: std::time::Duration = std::time::Duration::from_millis(350);

impl Markers {
    pub(crate) fn open(&self) -> bool {
        self.open
    }

    pub(crate) fn step(&mut self, told: bool, held: bool, now: std::time::Instant) -> bool {
        let since = |t: std::time::Instant| now.duration_since(t);
        if !held {
            self.held = None;
        }
        let long = held && since(*self.held.get_or_insert(now)) >= MARKERS_AFTER;
        if told && held {
            self.ended = None;
            self.open |= long;
        } else if self.open && since(*self.ended.get_or_insert(now)) >= MARKERS_FADE {
            self.open = false;
            self.ended = None;
        }
        self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_eye_is_asked_what_it_sees() {
        let rad = |a: [f32; 4]| a.map(f32::to_radians);
        let (left, right) = ([-54.0, 42.0, 44.0, -55.0], [-42.0, 54.0, 44.0, -55.0]);
        let v = EyeView::of(rad(left), rad(right)).unwrap();
        let ((tx, ty), a) = (v.half(), v.angles(v.half().0 / v.half().1));
        for (a, want) in a.iter().zip(rad(left)) {
            assert!((a - want).abs() < 1e-5);
        }
        assert!((v.fov_deg() - 100.2).abs() < 0.2 && (tx / ty - 0.951).abs() < 0.002);
        // What it covers is what was asked, from the shift the mod draws it with.
        let shift = [(v.nose - v.out) / (2.0 * tx), (v.up - v.down) / (2.0 * ty)];
        for (a, want) in covers((tx, ty), shift).iter().zip(rad(left)) {
            assert!((a - want).abs() < 1e-5);
        }
        // No shift: as it always was.
        let c = covers((1.2, 0.9), [0.0; 2]);
        assert_eq!([c[0], c[3]], [-c[1], -c[2]]);
        // Wider in a turn: by the same angle to both sides.
        let t = v.turned(60f32.to_radians().tan());
        assert!((t.nose.atan().to_degrees() - 48.0).abs() < 1e-3 && t.up == v.up);
        assert_eq!(v.turned(0.1), v);
        // With a margin it is about as high as the view without a shift: no other camera's.
        for margin in [1.0f32, 1.1, 1.2] {
            let plain = 99.0 * margin;
            assert!((v.times(1.0, margin).fov_deg() - plain).abs() < 3.0);
        }
        assert!(EyeView::of([0.0; 4], [0.0; 4]).is_none());
        assert!(EyeView::of([f32::NAN; 4], [f32::NAN; 4]).is_none());
    }

    #[test]
    fn the_markers_open_when_held_and_close_when_told() {
        let t = std::time::Instant::now();
        let at = |ms| t + std::time::Duration::from_millis(ms);
        let mut m = Markers::default();
        // A touch: the radar only.
        assert!(!m.step(false, true, at(0)) && !m.step(true, true, at(150)));
        assert!(!m.step(true, false, at(160)) && !m.step(true, true, at(300)));
        assert!(!m.step(true, false, at(400)));
        // Held: as soon as the mod says it, when that is later.
        assert!(!m.step(false, true, at(500)) && !m.step(false, true, at(750)));
        assert!(m.step(true, true, at(760)));
        // Let go: a moment more, while they fade, also when the mod says it first.
        assert!(m.step(true, false, at(900)) && m.step(false, false, at(970)));
        assert!(m.step(false, false, at(1240)) && !m.step(false, false, at(1260)));
        // The weapon wheel right after them is not them.
        assert!(!m.step(true, false, at(1270)) && !m.step(true, false, at(1500)));
    }

    #[test]
    fn the_markers_are_over_their_places() {
        // Photos of the game, simulated headset (tangents 1.652 and 1.171): with the head turned,
        // the icon of one place goes over the interface as these numbers (of its half) say.
        let (tan, place) = ((1.652f32, 1.171f32), 181.1f32);
        for (yaw, icon) in [(130.0f32, -0.748f32), (150.0, -0.365), (170.0, -0.119)] {
            let head = Pose {
                q: from_yaw(yaw.to_radians()),
                p: [0.1, 1.6, -0.2],
            };
            let [(at, size), _] = markers_places(head, tan, UI_SHAPE, 1.027);
            let [top, bottom] = markers_rows(UI_SHAPE);
            let o = rotate(
                at.q,
                [
                    icon * 0.5 * size[0],
                    ((top + bottom) * 0.5 - 0.5) / (bottom - top) * size[1],
                    0.0,
                ],
            );
            let d = [0, 1, 2].map(|i| at.p[i] + o[i] - head.p[i]);
            // Seen from the head: at the place's own direction, level.
            let seen = (-d[0]).atan2(-d[2]).to_degrees().rem_euclid(360.0);
            assert!((seen - place).abs() < 0.3, "{yaw}: {seen}");
            assert!(d[1].abs() < 0.05, "{yaw}: {}", d[1]);
        }
    }

    #[test]
    fn what_is_written_stays_near_the_middle() {
        let tan = (1.652, 1.171);
        for shape in [UI_SHAPE, 2.0 / 3.0] {
            let [_, (at, size)] = markers_places(Pose::IDENTITY, tan, shape, 1.027);
            let side = |x: f32| (x / MARKERS_FAR).atan().to_degrees();
            let (from, to) = (side(at.p[0] - size[0] * 0.5), side(at.p[0] + size[0] * 0.5));
            assert!(
                (5.5..7.0).contains(&from) && (24.0..28.0).contains(&to),
                "{from} {to}"
            );
            // Its box is centred on the middle, and its pixels are square.
            let card = card_part(shape);
            let up = at.p[1] + size[1] * 0.5;
            assert!((up - size[1] * (0.5 - card[1]) / (card[3] - card[1])).abs() < 0.01);
            let k = (card[2] - card[0]) / ((card[3] - card[1]) * shape);
            assert!((size[0] / size[1] - k).abs() < 1e-3);
        }
    }

    #[test]
    fn the_markers_parts_have_room() {
        for (w, h, shape) in [
            (1920, 1080, UI_SHAPE),
            (1920, 1280, 2.0 / 3.0),
            (640, 268, 0.4188),
        ] {
            let [all, card, radar] = markers_at(w, h, shape);
            assert!(radar[0] > card[2] && radar[0] + radar[2] <= w as i32 && radar[3] <= card[3]);
            assert!(all[1] > h as i32 && card[1] > all[1] + all[3]);
            assert!(card[1] + card[3] <= (h + markers_room(h)) as i32);
            assert!(all[2] == w as i32 && card[2] < all[2]);
        }
    }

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
        let w = wrist_pose(hand, Pose::IDENTITY, false, false).expect("looked at");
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
        assert!(wrist_pose(hand, away, true, false).is_none());
        // Flashing it is there all the same; but never through the palm.
        assert!(wrist_pose(hand, away, false, true).is_some());
        let palm = Pose {
            q: qmul(from_yaw(std::f32::consts::PI), hand.q),
            p: hand.p,
        };
        assert!(wrist_pose(palm, Pose::IDENTITY, true, true).is_none());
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
