//! The Quest controllers' buttons in place of the game's Xbox pictures, as our controller layouts
//! have them (`padmap.rs`, `pad.rs`).
//!
//! A, B, X, Y, the triggers, the sticks, their presses and Menu keep the game's own pictures: they
//! are the same on a Touch controller. What a Touch controller does not have is drawn as the
//! movement that does it: the direction pad as the right stick with a triangle, the shoulders as the
//! game's own stick press lying on its side (the grip, pressed by a finger from the front), View as
//! Menu (the map opens from the pause menu).

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use super::gfx::{self, Contour, Edge, Point, ShapeBody};
use super::{
    controls, read_icons, Control, EmPoint, Glyph, Icons, Layout, Place, Refusal, BLACK,
    CELL_TWIPS, WHITE,
};

/// A position in twips, x right and y down.
type Twips = [f64; 2];

/// The grey of the game's own ring round a button to hold.
const RING: [u8; 4] = [0x75, 0x75, 0x75, 0xFF];
/// Everything below is in pixels of the icon's cell, 64 across.
const TWIPS: f64 = CELL_TWIPS as f64 / 64.0;
/// How thick the black outline is.
const OUTLINE: f64 = 3.0;

/// A way a stick is pushed, or the side of a picture a triangle is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Up,
    Right,
    Down,
    Left,
}

impl Side {
    /// The turn of a triangle that points up, clockwise.
    fn angle(self) -> f64 {
        match self {
            Self::Up => 0.0,
            Self::Right => PI / 2.0,
            Self::Down => PI,
            Self::Left => -PI / 2.0,
        }
    }
}

/// What an icon becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Redraw {
    /// A stick, not pressed, pushed one way.
    Push(char, Side),
    /// The right stick pressed.
    Press,
    /// The right stick pressed and pushed one of these ways.
    PressPush(&'static [Side]),
    /// A grip.
    Grip(Side),
    /// B held: the letter in a ring.
    HoldB,
    /// The menu button.
    Menu,
}

/// What holds in `place` with the player's settings: a vehicle that the left stick does not drive has
/// nothing of its own.
fn holds(place: Place, layout: Layout) -> Place {
    match place {
        Place::Driving if !layout.stick_drive => Place::Grips,
        other => other,
    }
}

/// What the icon of `controls` becomes in `place`; `None` when it keeps the game's picture.
fn redraw(controls: &[Control], place: Place, layout: Layout) -> Option<Redraw> {
    use Control as C;
    use Side::{Down, Left, Right, Up};
    let place = holds(place, layout);
    // In the game's menus, while the mod leaves the buttons as they are, and without the easy
    // layout, the whole direction pad is the right stick pressed and pushed.
    let plain = place == Place::Anywhere || !layout.easy;
    Some(match controls {
        [C::Up] if plain => Redraw::PressPush(&[Up]),
        [C::Up] => Redraw::Push('R', Up),
        [C::Down] if plain => Redraw::PressPush(&[Down]),
        [C::Down] => Redraw::Press,
        [C::Left] => Redraw::PressPush(&[Left]),
        [C::Right] => Redraw::PressPush(&[Right]),
        [C::Up, C::Down] => Redraw::PressPush(&[Up, Down]),
        [C::Left, C::Right] => Redraw::PressPush(&[Left, Right]),
        [C::Up, C::Down, C::Left, C::Right] => Redraw::PressPush(&[Up, Right, Down, Left]),
        [C::LeftShoulder] => Redraw::Grip(Left),
        [C::RightShoulder] => match place {
            Place::OnFoot if layout.easy => Redraw::HoldB,
            // The left trigger shoots: [`title_icon`].
            Place::Driving => return None,
            Place::Anywhere | Place::OnFoot | Place::Grips => Redraw::Grip(Right),
        },
        [C::RightTrigger] if place == Place::Driving => Redraw::Push('L', Up),
        [C::LeftTrigger] if place == Place::Driving => Redraw::Push('L', Down),
        // Looking back.
        [C::RightStick] if matches!(place, Place::Driving | Place::Grips) => {
            Redraw::Push('R', Down)
        }
        [C::View] => Redraw::Menu,
        _ => return None,
    })
}

/// The icon of the game's own that `number` is shown as in `place`: the right shoulder, which shoots
/// in a vehicle, is the left trigger there.
pub(super) fn title_icon(number: u32, place: Place, layout: Layout) -> Option<u32> {
    let is = |number: u32, control: Control| controls(number) == Some(&[control][..]);
    (holds(place, layout) == Place::Driving && is(number, Control::RightShoulder))
        .then(|| (0..u64::BITS).find(|&other| is(other, Control::LeftTrigger)))?
}

/// `corners` (clockwise on screen) grown by `by`, round at the outer corners.
fn grown(corners: &[Twips], by: f64) -> Vec<Twips> {
    let count = corners.len();
    let normal = |index: usize| {
        let ([x, y], [u, v]) = (corners[index % count], corners[(index + 1) % count]);
        let long = (u - x).hypot(v - y);
        [(v - y) / long, (x - u) / long]
    };
    let mut out = Vec::new();
    for (index, &[x, y]) in corners.iter().enumerate() {
        let ([a, b], [c, d]) = (normal(index + count - 1), normal(index));
        let (cross, dot) = (a * d - b * c, a * c + b * d);
        if cross <= 0.0 {
            // An inner corner, or none: where the two edges meet.
            let to = by / (1.0 + dot);
            out.push([x + (a + c) * to, y + (b + d) * to]);
            continue;
        }
        const STEPS: u32 = 4;
        let (from, turn) = (b.atan2(a), cross.atan2(dot));
        out.extend((0..=STEPS).map(|step| {
            let angle = from + turn * f64::from(step) / f64::from(STEPS);
            [x + by * angle.cos(), y + by * angle.sin()]
        }));
    }
    out
}

/// Where the picture is put: its middle, its size and its turn (clockwise).
#[derive(Clone, Copy)]
struct At {
    middle: Twips,
    scale: f64,
    angle: f64,
}

impl At {
    fn contour(self, corners: &[Twips]) -> Contour<Twips> {
        let (sin, cos) = self.angle.sin_cos();
        let placed: Vec<Twips> = corners
            .iter()
            .map(|&[x, y]| {
                let [x, y] = [x * self.scale, y * self.scale];
                [
                    (self.middle[0] + x * cos - y * sin) * TWIPS,
                    (self.middle[1] + x * sin + y * cos) * TWIPS,
                ]
            })
            .collect();
        polygon(&placed, true)
    }
}

/// A picture in two shapes: a black silhouette, and over it parts by colour
/// that do not overlap.
#[derive(Default)]
struct Picture {
    back: Vec<Contour<Twips>>,
    white: Vec<Contour<Twips>>,
    grey: Vec<Contour<Twips>>,
}

impl Picture {
    /// A triangle that points to `side`, its middle at `middle`.
    fn triangle(&mut self, middle: Twips, side: Side, scale: f64) {
        let corners = [[-10.0, 6.0], [0.0, -6.0], [10.0, 6.0]];
        let at = At {
            middle,
            scale,
            angle: side.angle(),
        };
        self.white.push(at.contour(&corners));
        self.back.push(at.contour(&grown(&corners, OUTLINE)));
    }

    /// The game's picture of a pressed stick (a cap on a stem, a triangle
    /// pressing on it), pressed from above before it is turned.
    fn press(&mut self, at: At) {
        let finger = [[-9.0, -30.0], [9.0, -30.0], [0.0, -20.0]];
        let cap = [
            [-25.0, -13.0],
            [-23.8, -15.8],
            [-21.0, -17.0],
            [21.0, -17.0],
            [23.8, -15.8],
            [25.0, -13.0],
            [25.0, -10.0],
            [23.2, -5.8],
            [19.0, -4.0],
            [15.0, -4.0],
            [15.0, 26.0],
            [-15.0, 26.0],
            [-15.0, -4.0],
            [-19.0, -4.0],
            [-23.2, -5.8],
            [-25.0, -10.0],
        ];
        self.white.extend([at.contour(&finger), at.contour(&cap)]);
        // The two outlines run into each other: one silhouette, so that no
        // part of it is filled twice.
        let top = cap[2][1] - OUTLINE;
        self.back.push(at.contour(&joined(
            &grown(&cap, OUTLINE),
            &grown(&finger, OUTLINE),
            top,
        )));
    }

    /// `letter`, black on the white part round `middle`, `height` tall.
    fn letter(
        &mut self,
        letter: &str,
        glyphs: &HashMap<char, Glyph>,
        [x, y]: Twips,
        height: f64,
    ) -> Option<()> {
        let half = height / 2.0;
        let room = [x - half, y - half, x + half, y + half].map(|edge| edge * TWIPS);
        let contours = lettering(letter, glyphs, room)?.concat();
        self.white.extend(contours.iter().map(reversed));
        Some(())
    }

    fn disc(parts: &mut Vec<Contour<Twips>>, [x, y]: Twips, radius: f64, filled: bool) {
        parts.push(circle([x * TWIPS, y * TWIPS], radius * TWIPS, filled));
    }
}

/// `lower` with the part of `upper` above `line` standing on its edge along
/// `line`, as one outline.
fn joined(lower: &[Twips], upper: &[Twips], line: f64) -> Vec<Twips> {
    let crossing = |[x, y]: Twips, [u, v]: Twips| [x + (u - x) * (line - y) / (v - y), line];
    let count = upper.len();
    // Clockwise, the left side goes up through the line.
    let up = (0..count).find(|&i| upper[i][1] >= line && upper[(i + 1) % count][1] < line);
    let edge = (0..lower.len()).find(|&i| {
        let ([x, y], [u, v]) = (lower[i], lower[(i + 1) % lower.len()]);
        (y - line).abs() < 1e-6 && (v - line).abs() < 1e-6 && x < 0.0 && u > 0.0
    });
    let (Some(up), Some(edge)) = (up, edge) else {
        return lower.to_vec();
    };
    let mut out = lower[..=edge].to_vec();
    for i in up..up + count {
        let (from, to) = (upper[i % count], upper[(i + 1) % count]);
        match (from[1] < line, to[1] < line) {
            (false, true) => out.extend([crossing(from, to), to]),
            (true, true) => out.push(to),
            (true, false) => {
                out.push(crossing(from, to));
                break;
            }
            (false, false) => {}
        }
    }
    out.extend(&lower[edge + 1..]);
    out
}

fn picture(redraw: Redraw, glyphs: &HashMap<char, Glyph>) -> Option<Picture> {
    let mut picture = Picture::default();
    match redraw {
        Redraw::Push(letter, side) => {
            let (stick, arrow) = match side {
                Side::Up => ([32.0, 41.0], [32.0, 10.0]),
                Side::Down => ([32.0, 23.0], [32.0, 54.0]),
                Side::Left => ([41.0, 32.0], [10.0, 32.0]),
                Side::Right => ([23.0, 32.0], [54.0, 32.0]),
            };
            picture.triangle(arrow, side, 1.0);
            // (A hair smaller than would touch the triangle's outline.)
            Picture::disc(&mut picture.back, stick, 21.9, true);
            Picture::disc(&mut picture.white, stick, 18.9, true);
            picture.letter(letter.encode_utf8(&mut [0; 4]), glyphs, stick, 19.0)?;
        }
        Redraw::Press => {
            picture.press(At {
                middle: [32.0, 34.0],
                scale: 1.0,
                angle: 0.0,
            });
            picture.letter("R", glyphs, [32.0, 41.0], 20.0)?;
        }
        Redraw::PressPush(sides) => {
            // The stick's middle and size, how far its letter is below, and the triangles' size.
            let (middle, scale, arrows) = match sides {
                [Side::Left] => ([39.2, 34.0], 0.84, 0.85),
                [Side::Right] => ([24.8, 34.0], 0.84, 0.85),
                [Side::Up] => ([32.0, 40.2], 0.74, 0.85),
                [Side::Down] => ([32.0, 24.8], 0.74, 0.85),
                [Side::Left, Side::Right] => ([32.0, 33.0], 0.62, 0.75),
                _ => ([32.0, 33.0], 0.58, 0.75),
            };
            picture.press(At {
                middle,
                scale,
                angle: 0.0,
            });
            let [x, y] = middle;
            picture.letter("R", glyphs, [x, y + 7.0 * scale], 24.0 * scale)?;
            for &side in sides {
                // A triangle and its outline reach 9 to each side of its middle.
                let near = 9.0 * arrows + 0.1;
                let far = 64.0 - near;
                let at = match side {
                    Side::Up => [x, near],
                    Side::Down => [x, far],
                    Side::Left => [near, y],
                    Side::Right => [far, y],
                };
                picture.triangle(at, side, arrows);
            }
        }
        Redraw::Grip(side) => {
            // The finger presses from the side the other hand is on.
            let (x, letter, text, angle) = match side {
                Side::Left => (30.0, 20.0, "L", PI / 2.0),
                _ => (34.0, 44.0, "R", -PI / 2.0),
            };
            picture.press(At {
                middle: [x, 32.0],
                scale: 1.0,
                angle,
            });
            picture.letter(text, glyphs, [letter, 32.0], 21.0)?;
        }
        Redraw::HoldB => {
            let middle = [32.0, 32.0];
            Picture::disc(&mut picture.back, middle, 31.0, true);
            Picture::disc(&mut picture.grey, middle, 29.0, true);
            Picture::disc(&mut picture.grey, middle, 23.5, false);
            Picture::disc(&mut picture.white, middle, 21.0, true);
            picture.letter("B", glyphs, middle, 18.0)?;
        }
        Redraw::Menu => {
            let middle = [32.0, 32.0];
            Picture::disc(&mut picture.back, middle, 30.5, true);
            Picture::disc(&mut picture.white, middle, 27.5, true);
            for y in [21.5, 32.0, 42.5] {
                let bar = [
                    [15.5, y - 1.6],
                    [48.5, y - 1.6],
                    [48.5, y + 1.6],
                    [15.5, y + 1.6],
                ];
                picture
                    .white
                    .push(polygon(&bar.map(|[x, y]| [x * TWIPS, y * TWIPS]), false));
            }
        }
    }
    Some(picture)
}

/// `movie` with a Touch controller's buttons in the known icons, as they are
/// in `place`, the lettering drawn with `glyph`'s outlines.
pub(super) fn draw(
    movie: &[u8],
    glyph: &dyn Fn(char) -> Option<Glyph>,
    place: Place,
    layout: Layout,
) -> Result<Vec<u8>, Refusal> {
    let Icons { movie, icons } = read_icons(movie)?;
    let glyphs: HashMap<char, Glyph> = "LRB"
        .chars()
        .filter_map(|character| Some((character, glyph(character)?)))
        .collect();
    let mut bodies: Vec<ShapeBody> = Vec::new();
    for (number, shapes) in &icons {
        // As the key caps: the back shape is the silhouette, the next one the
        // parts on it, and any further ones nothing.
        let [back, front, rest @ ..] = shapes.as_slice() else {
            continue;
        };
        let Some(picture) = controls(*number)
            .and_then(|controls| redraw(controls, place, layout))
            .and_then(|redraw| picture(redraw, &glyphs))
        else {
            continue;
        };
        let (white, grey) = (rounded(&picture.white), rounded(&picture.grey));
        let mut fills = vec![(WHITE, white.as_slice())];
        if !grey.is_empty() {
            fills.push((RING, grey.as_slice()));
        }
        let (Some(silhouette), Some(parts)) = (
            gfx::shape(*back, BLACK, &rounded(&picture.back)),
            gfx::shape_fills(*front, &fills),
        ) else {
            continue;
        };
        bodies.extend([silhouette, parts]);
        for &shape in rest {
            bodies.push(gfx::shape(shape, BLACK, &[]).ok_or(Refusal::Unreadable)?);
        }
    }
    if bodies.is_empty() {
        return Err(Refusal::NothingDrawn);
    }
    movie.replace_shapes(&bodies).ok_or(Refusal::Unreadable)
}

/// Twice the signed area of a polygon: above zero when it runs clockwise
/// on the screen (y down).
fn turning(points: &[Twips]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
}

/// A closed polygon through `points`, turned clockwise for a filled outline
/// or the other way for a hole, as [`gfx::shape`] fills them.
fn polygon(points: &[Twips], filled: bool) -> Contour<Twips> {
    let mut points = points.to_vec();
    if (turning(&points) > 0.0) != filled {
        points.reverse();
    }
    let start = points[0];
    Contour {
        start,
        edges: points[1..]
            .iter()
            .chain([&start])
            .map(|&point| Edge::Line(point))
            .collect(),
    }
}

/// A circle of eight curves, clockwise when `filled`.

/// A circle of eight curves, clockwise when `filled`.
fn circle(middle: Twips, radius: f64, filled: bool) -> Contour<Twips> {
    const CURVES: u32 = 8;
    let step = TAU / f64::from(CURVES) * if filled { 1.0 } else { -1.0 };
    let reach = radius / (step / 2.0).cos();
    let at = |angle: f64, from: f64| {
        [
            middle[0] + from * angle.cos(),
            middle[1] + from * angle.sin(),
        ]
    };
    let start = at(0.0, radius);
    let edges = (1..=CURVES)
        .map(|index| Edge::Curve {
            control: at((f64::from(index) - 0.5) * step, reach),
            to: if index == CURVES {
                start
            } else {
                at(f64::from(index) * step, radius)
            },
        })
        .collect();
    Contour { start, edges }
}

/// `contour` run the other way round: a filled outline becomes a hole.
fn reversed(contour: &Contour<Twips>) -> Contour<Twips> {
    // The points the edges run through, the start first and last.
    let mut points = vec![contour.start];
    points.extend(contour.edges.iter().map(|edge| match *edge {
        Edge::Line(to) | Edge::Curve { to, .. } => to,
    }));
    let edges = contour
        .edges
        .iter()
        .enumerate()
        .rev()
        .map(|(index, edge)| match *edge {
            Edge::Line(_) => Edge::Line(points[index]),
            Edge::Curve { control, .. } => Edge::Curve {
                control,
                to: points[index],
            },
        })
        .collect();
    Contour {
        start: *points.last().unwrap_or(&contour.start),
        edges,
    }
}

/// The left, top, right and bottom edges of a shape or of contours.
type Room = [f64; 4];

fn middle([left, top, right, bottom]: Room) -> Twips {
    [(left + right) / 2.0, (top + bottom) / 2.0]
}

/// The characters of `text` set in one row from `glyphs`, each its own
/// contours, y down from the baseline; and the room they take.
fn set(text: &str, glyphs: &HashMap<char, Glyph>) -> Option<(Vec<Vec<Contour<EmPoint>>>, Room)> {
    let mut pen = 0.0;
    let mut characters = Vec::new();
    for character in text.chars() {
        let glyph = glyphs.get(&character)?;
        let place = |[x, y]: EmPoint| [x + pen, -y];
        characters.push(
            glyph
                .contours
                .iter()
                .map(|contour| contour.map(place))
                .collect::<Vec<_>>(),
        );
        pen += glyph.advance_ems;
    }
    let room = characters.iter().flatten().flat_map(Contour::points).fold(
        [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        |[l, t, r, b], [x, y]| [l.min(x), t.min(y), r.max(x), b.max(y)],
    );
    (room[2] > room[0] && room[3] > room[1]).then_some((characters, room))
}

/// `text` from `glyphs`, as large as fits in `room` and centred in it,
/// each character's contours apart.
fn lettering(
    text: &str,
    glyphs: &HashMap<char, Glyph>,
    room: Room,
) -> Option<Vec<Vec<Contour<Twips>>>> {
    let (characters, own) = set(text, glyphs)?;
    let scale =
        ((room[2] - room[0]) / (own[2] - own[0])).min((room[3] - room[1]) / (own[3] - own[1]));
    let (to, from) = (middle(room), middle(own));
    let place = |[x, y]: EmPoint| [to[0] + (x - from[0]) * scale, to[1] + (y - from[1]) * scale];
    Some(
        characters
            .iter()
            .map(|contours| contours.iter().map(|contour| contour.map(place)).collect())
            .collect(),
    )
}

// Every point lies near the game's own icons, so the conversion keeps it.
fn rounded(contours: &[Contour<Twips>]) -> Vec<Contour> {
    contours
        .iter()
        .map(|contour| {
            contour.map(|[x, y]| Point {
                x: x.round() as i32,
                y: y.round() as i32,
            })
        })
        .collect()
}

/// A shoulder's tag in the middle of `frame`, for lettering `letters` tall

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::fixtures::{known_icons, square, title_like};
    use super::super::gfx::{Contour, Edge, Movie};
    use super::super::{controls, Control, Glyph, Layout, Place, Refusal, ICONS};
    use super::{draw, grown, joined, picture, redraw, title_icon, Redraw, Side, Twips};

    const EASY: Layout = Layout {
        easy: true,
        stick_drive: true,
    };
    const LAYOUTS: [Layout; 3] = [
        EASY,
        Layout {
            easy: false,
            stick_drive: true,
        },
        Layout {
            easy: true,
            stick_drive: false,
        },
    ];

    fn glyphs() -> HashMap<char, Glyph> {
        "LRB".chars().map(|c| (c, square(c).unwrap())).collect()
    }

    /// Every drawing some icon gets somewhere.
    fn drawings() -> Vec<Redraw> {
        let mut all: Vec<Redraw> = Vec::new();
        for redraw in Place::ALL
            .iter()
            .flat_map(|&place| LAYOUTS.map(|layout| (place, layout)))
            .flat_map(|(place, layout)| {
                ICONS
                    .iter()
                    .filter_map(move |(_, c)| redraw(c, place, layout))
            })
        {
            if !all.contains(&redraw) {
                all.push(redraw);
            }
        }
        all
    }

    /// The corners of a contour, its curves cut into short lines.
    fn corners(contour: &Contour<Twips>) -> Vec<Twips> {
        let mut out = vec![contour.start];
        for edge in &contour.edges {
            let from = *out.last().unwrap();
            match *edge {
                Edge::Line(to) => out.push(to),
                Edge::Curve { control, to } => out.extend((1..=6).map(|step| {
                    let t = f64::from(step) / 6.0;
                    let at = |i: usize| {
                        (1.0 - t).powi(2) * from[i]
                            + 2.0 * t * (1.0 - t) * control[i]
                            + t * t * to[i]
                    };
                    [at(0), at(1)]
                })),
            }
        }
        out.pop();
        out
    }

    /// How many times round the contours run about a point.
    fn winding(contours: &[Vec<Twips>], [x, y]: Twips) -> i32 {
        contours
            .iter()
            .flat_map(|points| {
                (0..points.len()).map(move |i| (points[i], points[(i + 1) % points.len()]))
            })
            .map(|([ax, ay], [bx, by])| {
                let right = (bx - ax) * (y - ay) - (x - ax) * (by - ay);
                match (ay <= y, by <= y) {
                    (true, false) if right > 0.0 => 1,
                    (false, true) if right < 0.0 => -1,
                    _ => 0,
                }
            })
            .sum()
    }

    #[test]
    fn what_a_button_is_changes_with_the_place() {
        use Control as C;
        use Place::{Anywhere, Driving, Grips, OnFoot};
        let all = |control: C| Place::ALL.map(|place| redraw(&[control], place, EASY));
        let right = Some(Redraw::Grip(Side::Right));
        assert_eq!(
            all(C::RightShoulder),
            [right, Some(Redraw::HoldB), None, right]
        );
        assert_eq!(all(C::LeftShoulder), [Some(Redraw::Grip(Side::Left)); 4]);
        let pedal = |side| [None, None, Some(Redraw::Push('L', side)), None];
        assert_eq!(all(C::RightTrigger), pedal(Side::Up));
        assert_eq!(all(C::LeftTrigger), pedal(Side::Down));
        let back = Some(Redraw::Push('R', Side::Down));
        assert_eq!(all(C::RightStick), [None, None, back, back]);
        let phone = Some(Redraw::Push('R', Side::Up));
        assert_eq!(
            all(C::Up),
            [Some(Redraw::PressPush(&[Side::Up])), phone, phone, phone]
        );
        assert_eq!(redraw(&[C::Down], OnFoot, EASY), Some(Redraw::Press));
        assert_eq!(
            redraw(&[C::Down], Anywhere, EASY),
            Some(Redraw::PressPush(&[Side::Down]))
        );
        for place in [Anywhere, OnFoot, Driving, Grips] {
            assert_eq!(redraw(&[C::View], place, EASY), Some(Redraw::Menu));
            for kept in [C::A, C::B, C::X, C::Y, C::LeftStick, C::Menu] {
                assert_eq!(redraw(&[kept], place, EASY), None, "{kept:?}");
            }
        }
        // Every icon that shows the direction pad is drawn, whatever it shows.
        for (number, shown) in ICONS {
            if shown
                .iter()
                .any(|c| matches!(c, C::Up | C::Down | C::Left | C::Right))
            {
                assert!(redraw(shown, Anywhere, EASY).is_some(), "{number}");
            }
        }
    }

    #[test]
    fn the_drawings_stay_in_the_cell_and_no_part_is_filled_twice() {
        for redraw in drawings() {
            let drawn = picture(redraw, &glyphs()).unwrap();
            let parts = [&drawn.back, &drawn.white, &drawn.grey]
                .map(|part| part.iter().map(corners).collect::<Vec<_>>());
            for &[x, y] in parts.iter().flatten().flatten() {
                assert!(
                    x >= 0.0 && y >= 0.0 && x <= 1280.0 && y <= 1280.0,
                    "{redraw:?}: {x} {y}"
                );
            }
            for row in 0..64 {
                for column in 0..64 {
                    let at = [f64::from(column) * 20.0 + 9.7, f64::from(row) * 20.0 + 10.3];
                    let [back, white, grey] = [0, 1, 2].map(|part| winding(&parts[part], at));
                    assert!(
                        (0..=1).contains(&back),
                        "{redraw:?}: silhouette {back} at {at:?}"
                    );
                    assert!(
                        (0..=1).contains(&(white + grey)),
                        "{redraw:?}: {white} {grey} at {at:?}"
                    );
                    assert!(
                        white >= 0 && grey >= 0 && white + grey <= back,
                        "{redraw:?}: {at:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_outline_is_as_far_as_asked_from_the_shape() {
        let box_ = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let out = grown(&box_, 2.0);
        let most = |i: usize| out.iter().map(|p| p[i]).fold(f64::MIN, f64::max);
        let least = |i: usize| out.iter().map(|p| p[i]).fold(f64::MAX, f64::min);
        for (got, want) in [
            (most(0), 12.0),
            (most(1), 12.0),
            (least(0), -2.0),
            (least(1), -2.0),
        ] {
            assert!((got - want).abs() < 1e-9, "{got} {want}");
        }
        // What does not meet the line is left out, not guessed.
        assert_eq!(
            joined(&box_, &[[0.0, 5.0], [1.0, 5.0], [1.0, 6.0]], -3.0),
            box_
        );
    }

    #[test]
    fn each_place_redraws_its_icons_and_leaves_the_others() {
        let movie = title_like();
        let look = |movie: &[u8], id| Movie::parse(movie).unwrap().shape_look(id);
        for place in Place::ALL {
            let drawn = draw(&movie, &square, place, EASY).unwrap();
            for (number, shapes) in known_icons() {
                let changed = redraw(controls(number).unwrap(), place, EASY).is_some();
                let same = shapes
                    .iter()
                    .all(|&id| look(&drawn, id) == look(&movie, id));
                assert_eq!(same, !changed, "{place:?} {number}");
            }
        }
        assert!(matches!(
            draw(b"GFX", &square, Place::OnFoot, EASY),
            Err(Refusal::NotIconMovie | Refusal::Unreadable)
        ));
    }

    #[test]
    fn with_the_players_old_settings_the_buttons_are_the_old_ones() {
        use Control as C;
        let [easy, old, trigger_drive] = LAYOUTS;
        let up = [C::Up];
        for place in Place::ALL {
            assert_eq!(
                redraw(&up, place, old),
                Some(Redraw::PressPush(&[Side::Up]))
            );
        }
        let cover = |layout| redraw(&[C::RightShoulder], Place::OnFoot, layout);
        assert_eq!(cover(easy), Some(Redraw::HoldB));
        assert_eq!(cover(old), Some(Redraw::Grip(Side::Right)));
        // Driven with the triggers, they are what the game shows.
        let gas = |layout| redraw(&[C::RightTrigger], Place::Driving, layout);
        assert_eq!(gas(easy), Some(Redraw::Push('L', Side::Up)));
        assert_eq!(gas(trigger_drive), None);
        let shoot = |layout| title_icon(36, Place::Driving, layout);
        assert_eq!((shoot(easy), shoot(trigger_drive)), (Some(35), None));
        assert_eq!(title_icon(36, Place::OnFoot, easy), None);
        assert_eq!(title_icon(35, Place::Driving, easy), None);
    }
}
