//! (0.5.167) The pictures of the watch on the wrist and of the number beside the gun, drawn here
//! point by point (the game's own interface has neither): the hour, a ring with the health and one
//! within it with the armour, the wanted stars; and the rounds. Shapes only, no fonts: the figures
//! are strokes.
//!
//! A sheet holds the watch three times side by side: as it is, and the two looks it goes back and
//! forth between when a star is won, so that the flashing costs no new picture.

/// The side of the watch's picture, and the size of the sheet of three.
pub(crate) const DIAL: u32 = 384;
pub(crate) const DIALS: u32 = 3;
/// The picture of the rounds.
pub(crate) const ROUNDS: [u32; 2] = [448, 128];

/// What the watch shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Face {
    pub hour: u8,
    pub minute: u8,
    /// Hundredths.
    pub health: u8,
    /// Hundredths; `None`: no vest on.
    pub armour: Option<u8>,
    pub stars: u8,
    pub most: u8,
    /// A star was just won: the two other looks are drawn too.
    pub alert: bool,
}

/// What the number shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rounds {
    pub clip: u32,
    pub few: bool,
    /// Those kept for it, if the mod says.
    pub kept: Option<u32>,
}

type Rgb = [f32; 3];
const PLATE: Rgb = [0.035, 0.045, 0.060];
const WHITE: Rgb = [0.96, 0.97, 0.98];
const PALE: Rgb = [0.66, 0.71, 0.76];
const GREEN: Rgb = [0.36, 0.84, 0.47];
const AMBER: Rgb = [1.0, 0.69, 0.13];
const RED: Rgb = [1.0, 0.25, 0.20];
const BLUE: Rgb = [0.25, 0.60, 1.0];
const STAR: Rgb = [1.0, 0.86, 0.36];

/// Light (times its cover) and cover, a point each.
struct Canvas {
    wide: usize,
    high: usize,
    at: Vec<[f32; 4]>,
}

impl Canvas {
    fn new([wide, high]: [u32; 2]) -> Self {
        let (wide, high) = (wide as usize, high as usize);
        Self {
            wide,
            high,
            at: vec![[0.0; 4]; wide * high],
        }
    }

    /// Lays a colour over the box (left, top, right, bottom), as much as `cover` says at each point.
    fn paint(&mut self, area: [f32; 4], colour: Rgb, cover: impl Fn(f32, f32) -> f32) {
        let end = |v: f32, n: usize| (v.max(0.0) as usize).min(n);
        for y in end(area[1], self.high)..end(area[3] + 1.0, self.high) {
            for x in end(area[0], self.wide)..end(area[2] + 1.0, self.wide) {
                let a = cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                if a > 0.0 {
                    let p = &mut self.at[y * self.wide + x];
                    for (k, c) in colour.iter().enumerate() {
                        p[k] = p[k] * (1.0 - a) + c * a;
                    }
                    p[3] = p[3] * (1.0 - a) + a;
                }
            }
        }
    }

    /// The bytes for a picture of the headset. `srgb`: its colours are made light before they are
    /// laid over the game's, so the cover has to count as light too.
    fn bytes(&self, bgra: bool, srgb: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.at.len() * 4);
        for &[r, g, b, a] in &self.at {
            let c = [r, g, b].map(|v| {
                let v = if srgb && a > 0.0 {
                    encode(decode((v / a).min(1.0)) * a)
                } else {
                    v
                };
                (v * 255.0 + 0.5) as u8
            });
            let c = if bgra { [c[2], c[1], c[0]] } else { c };
            out.extend_from_slice(&[c[0], c[1], c[2], (a * 255.0 + 0.5) as u8]);
        }
        out
    }
}

fn decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// How far a point is from a line between two.
fn from_line([x, y]: [f32; 2], [ax, ay]: [f32; 2], [bx, by]: [f32; 2]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
    (x - ax - dx * t).hypot(y - ay - dy * t)
}

// --- The figures ---------------------------------------------------------------------------------------

/// A figure's width, for a height of 1, and half of its stroke.
const WIDE: f32 = 0.56;
const HALF: f32 = 0.066;
const GAP: f32 = 0.23;
const COLON: f32 = 0.12;

/// Part of an ellipse as a line of points (degrees; 0 to the right, 90 down).
fn arc(out: &mut Vec<[f32; 2]>, mid: [f32; 2], r: [f32; 2], from: f32, to: f32) {
    let n = ((to - from).abs() / 12.0).ceil().max(1.0) as i32;
    for k in 0..=n {
        let (s, c) = (from + (to - from) * k as f32 / n as f32)
            .to_radians()
            .sin_cos();
        out.push([mid[0] + r[0] * c, mid[1] + r[1] * s]);
    }
}

/// The strokes of a figure in a box `WIDE` by 1.
fn strokes(figure: u8) -> Vec<Vec<[f32; 2]>> {
    const M: f32 = WIDE * 0.5;
    let mut a = Vec::new();
    let mut b = Vec::new();
    match figure {
        0 => {
            arc(&mut a, [M, M], [M, M], 180.0, 360.0);
            arc(&mut a, [M, 1.0 - M], [M, M], 0.0, 180.0);
            a.push([0.0, M]);
        }
        1 => a.extend([[0.10, 0.20], [0.34, 0.0], [0.34, 1.0]]),
        2 => {
            arc(&mut a, [M, M], [M, M], 188.0, 396.0);
            a.extend([[0.0, 1.0], [WIDE, 1.0]]);
        }
        3 => {
            arc(&mut a, [M, 0.24], [M - 0.02, 0.24], 200.0, 450.0);
            arc(&mut b, [M, 0.73], [M, 0.27], 270.0, 520.0);
        }
        4 => a.extend([[0.42, 1.0], [0.42, 0.0], [0.0, 0.70], [WIDE, 0.70]]),
        5 => {
            a.extend([[0.50, 0.0], [0.08, 0.0], [0.04, 0.46]]);
            arc(&mut a, [M - 0.01, 0.68], [M + 0.01, 0.32], 222.0, 505.0);
        }
        6 => {
            arc(&mut a, [M, 0.69], [M, 0.31], 180.0, 540.0);
            arc(&mut b, [0.50, 0.62], [0.50, 0.62], 180.0, 268.0);
        }
        7 => a.extend([[0.0, 0.0], [WIDE, 0.0], [0.19, 1.0]]),
        8 => {
            arc(&mut a, [M, 0.235], [M - 0.035, 0.235], 0.0, 360.0);
            arc(&mut b, [M, 0.735], [M, 0.265], 0.0, 360.0);
        }
        9 => {
            return strokes(6)
                .into_iter()
                .map(|s| s.into_iter().map(|[x, y]| [WIDE - x, 1.0 - y]).collect())
                .collect()
        }
        _ => {}
    }
    [a, b].into_iter().filter(|s| !s.is_empty()).collect()
}

/// Writes figures (and ':') `high` points high with their middle at `mid`.
fn write(to: &mut Canvas, text: &str, mid: [f32; 2], high: f32, colour: Rgb) {
    let wide = |c: char| if c == ':' { COLON } else { WIDE };
    let all: f32 = text.chars().map(|c| wide(c) + GAP).sum::<f32>() - GAP;
    let mut x = mid[0] - all * high * 0.5;
    let y = mid[1] - high * 0.5;
    let half = HALF * high;
    for c in text.chars() {
        let w = wide(c) * high;
        let area = [
            x - half - 1.0,
            y - half - 1.0,
            x + w + half + 1.0,
            y + high + half + 1.0,
        ];
        if let Some(figure) = c.to_digit(10) {
            let lines = strokes(figure as u8);
            to.paint(area, colour, |px, py| {
                let p = [(px - x) / high, (py - y) / high];
                let far = lines
                    .iter()
                    .flat_map(|s| s.windows(2))
                    .map(|l| from_line(p, l[0], l[1]))
                    .fold(f32::INFINITY, f32::min);
                half + 0.5 - far * high
            });
        } else if c == ':' {
            to.paint(area, colour, |px, py| {
                let far = [0.30, 0.72]
                    .map(|d| (px - x - w * 0.5).hypot(py - y - d * high))
                    .into_iter()
                    .fold(f32::INFINITY, f32::min);
                half * 1.15 + 0.5 - far
            });
        }
        x += w + GAP * high;
    }
}

/// How deep a point is in a star with five tips (negative: outside), `r` from its middle to a tip.
fn in_star(x: f32, y: f32, r: f32) -> f32 {
    use std::f32::consts::PI;
    // Folded into half a tip: the edge goes from the tip to the corner between two.
    let turn = PI / 5.0;
    let a = (x.atan2(-y)).rem_euclid(2.0 * turn);
    let a = if a > turn { 2.0 * turn - a } else { a };
    let d = x.hypot(y);
    let (px, py) = (d * a.sin(), d * a.cos());
    let inner = r * 0.46;
    let (cx, cy) = (inner * turn.sin(), inner * turn.cos());
    let (ex, ey) = (cx, cy - r);
    // (More than none on the middle's side of it.)
    (ey * px - ex * (py - r)) / ex.hypot(ey)
}

// --- The pictures ----------------------------------------------------------------------------------------

/// Three looks of the watch side by side: `DIALS * DIAL` by `DIAL` points.
pub(crate) fn dials(face: &Face, bgra: bool, srgb: bool) -> Vec<u8> {
    let mut c = Canvas::new([DIALS * DIAL, DIAL]);
    dial(&mut c, 0.0, face, None);
    if face.alert {
        dial(&mut c, DIAL as f32, face, Some(false));
        dial(&mut c, 2.0 * DIAL as f32, face, Some(true));
    }
    c.bytes(bgra, srgb)
}

/// A watch whose picture starts at `left`. `lit`: the red and the blue light are on, on this side or
/// on the other.
fn dial(c: &mut Canvas, left: f32, face: &Face, lit: Option<bool>) {
    let m = DIAL as f32 * 0.5;
    let mid = [left + m, m];
    let all = [left, 0.0, left + DIAL as f32 - 1.0, DIAL as f32 - 1.0];
    let from = |x: f32, y: f32| (x - mid[0]).hypot(y - mid[1]);
    c.paint(all, PLATE, |x, y| (m - 3.0 - from(x, y)).min(0.80));
    if let Some(other) = lit {
        for (colour, right) in [(RED, other), (BLUE, !other)] {
            c.paint(all, colour, |x, y| {
                let side =
                    ((x - mid[0]) / 40.0 * if right { 1.0 } else { -1.0 } + 0.5).clamp(0.0, 1.0);
                let r = from(x, y);
                // Strong at the edge, soft behind the figures.
                let glow = 0.30 + 0.62 * ((r - 100.0) / 84.0).clamp(0.0, 1.0);
                (m - 3.0 - r).clamp(0.0, 1.0) * side * glow
            });
        }
    }
    c.paint(all, WHITE, |x, y| {
        (1.6 - (from(x, y) - (m - 5.0)).abs()) * 0.28
    });

    let health = f32::from(face.health.min(100)) * 0.01;
    let colour = match face.health {
        0..=25 => RED,
        26..=50 => AMBER,
        _ => GREEN,
    };
    ring(c, mid, 164.0, 10.0, health, colour);
    if let Some(armour) = face.armour {
        ring(c, mid, 139.0, 6.5, f32::from(armour.min(100)) * 0.01, BLUE);
    }

    let text = format!("{:02}:{:02}", face.hour % 24, face.minute % 60);
    let stars = face.stars > 0;
    let y = if stars { mid[1] - 20.0 } else { mid[1] };
    write(c, &text, [mid[0], y], 64.0, WHITE);
    if stars {
        let most = face.most.clamp(face.stars, 6);
        let step = (196.0 / f32::from(most)).min(38.0);
        for k in 0..most {
            let x = mid[0] + (f32::from(k) - f32::from(most - 1) * 0.5) * step;
            let (y, r) = (mid[1] + 58.0, step * 0.45);
            let won = k < face.stars;
            let (colour, cover) = if won { (STAR, 1.0) } else { (WHITE, 0.20) };
            c.paint([x - r, y - r, x + r, y + r], colour, |px, py| {
                (in_star(px - x, py - y, r) + 0.5).clamp(0.0, 1.0) * cover
            });
        }
    }
}

/// A ring from the top round to the right, as far as `share` of it, over its own dim track.
fn ring(c: &mut Canvas, mid: [f32; 2], r: f32, half: f32, share: f32, colour: Rgb) {
    use std::f32::consts::TAU;
    let out = r + half + 1.0;
    let area = [mid[0] - out, mid[1] - out, mid[0] + out, mid[1] + out];
    let band = |x: f32, y: f32| half + 0.5 - ((x - mid[0]).hypot(y - mid[1]) - r).abs();
    c.paint(area, WHITE, |x, y| band(x, y).clamp(0.0, 1.0) * 0.13);
    if share <= 0.0 {
        return;
    }
    let end = share.min(1.0) * TAU;
    let tip = |a: f32| [mid[0] + r * a.sin(), mid[1] - r * a.cos()];
    let tips = [tip(0.0), tip(end)];
    c.paint(area, colour, |x, y| {
        let a = (x - mid[0]).atan2(mid[1] - y).rem_euclid(TAU);
        if a <= end {
            band(x, y)
        } else {
            // Round ends.
            tips.iter()
                .map(|t| half + 0.5 - (x - t[0]).hypot(y - t[1]))
                .fold(0.0, f32::max)
        }
    });
}

/// How wide `text` (figures alone) is, `high` points high.
fn figures(text: &str, high: f32) -> f32 {
    (text.len() as f32 * (WIDE + GAP) - GAP) * high
}

/// The number beside the gun: `ROUNDS` points. Those in it, a stroke, and smaller those kept for it.
pub(crate) fn rounds(of: &Rounds, bgra: bool, srgb: bool) -> Vec<u8> {
    let mut c = Canvas::new(ROUNDS);
    let [w, h] = ROUNDS.map(|v| v as f32);
    let text = of.clip.min(999).to_string();
    let colour = match (of.clip, of.few) {
        (0, _) => RED,
        (_, true) => AMBER,
        _ => WHITE,
    };
    // A plate with round ends, as wide as the number needs.
    let high = 74.0;
    let first = figures(&text, high);
    let (small, lean, room) = (50.0, 13.0, 15.0);
    let kept = of.kept.map(|n| n.min(999).to_string());
    let wide = first
        + kept
            .as_ref()
            .map_or(0.0, |k| 2.0 * (room + lean) + figures(k, small));
    let (r, reach) = (h * 0.5 - 4.0, (wide * 0.5 - 24.0).max(0.0));
    c.paint([0.0, 0.0, w - 1.0, h - 1.0], PLATE, |x, y| {
        let p = [x, y];
        let far = from_line(
            p,
            [w * 0.5 - reach, h * 0.5],
            [w * 0.5 + reach + 0.01, h * 0.5],
        );
        (r + 0.5 - far).min(0.72)
    });
    let left = (w - wide) * 0.5;
    write(&mut c, &text, [left + first * 0.5, h * 0.5], high, colour);
    if let Some(kept) = kept {
        let x = left + first + room + lean;
        let (top, foot) = ([x + lean, h * 0.5 - 32.0], [x - lean, h * 0.5 + 32.0]);
        c.paint(
            [x - lean - 4.0, top[1] - 4.0, x + lean + 4.0, foot[1] + 4.0],
            PALE,
            |px, py| 2.5 + 0.5 - from_line([px, py], foot, top),
        );
        let to = x + lean + room + figures(&kept, small) * 0.5;
        // (On the same line as the others.)
        let colour = if kept == "0" { RED } else { PALE };
        write(
            &mut c,
            &kept,
            [to, h * 0.5 + (high - small) * 0.5],
            small,
            colour,
        );
    }
    c.bytes(bgra, srgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(p: &[u8], wide: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * wide + x) * 4) as usize;
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    }

    const FACE: Face = Face {
        hour: 14,
        minute: 37,
        health: 50,
        armour: Some(25),
        stars: 2,
        most: 5,
        alert: true,
    };

    #[test]
    fn the_watch_shows_half_the_health_as_half_a_ring() {
        for srgb in [false, true] {
            let p = dials(&FACE, false, srgb);
            assert_eq!(p.len(), (DIALS * DIAL * DIAL * 4) as usize);
            // Never more light than cover.
            assert!(p.chunks(4).all(|c| {
                let most = f32::from(c[0].max(c[1]).max(c[2])) / 255.0;
                let light = if srgb { decode(most) } else { most };
                light <= f32::from(c[3]) / 255.0 + 0.006
            }));
            let at = |x: u32, y: u32| point(&p, DIALS * DIAL, x, y);
            assert_eq!(at(0, 0)[3], 0);
            // On the right amber (half of it), on the left the dim track.
            let (right, left) = (at(192 + 164, 192), at(192 - 164, 192));
            assert!(right[0] > 200 && right[3] == 255, "{right:?}");
            assert!(left[0] < 120 && left[3] < 240, "{left:?}");
        }
        // The alert's looks: red on one side and blue on the other, and then the other way round.
        let p = dials(&FACE, false, false);
        let edge = |n: u32, side: i32| {
            let [r, _, b, _] = point(
                &p,
                DIALS * DIAL,
                (n * DIAL) + (192 + side * 182) as u32,
                192,
            );
            r > b
        };
        assert!(edge(1, -1) && !edge(1, 1) && !edge(2, -1) && edge(2, 1));
        let calm = dials(
            &Face {
                alert: false,
                ..FACE
            },
            false,
            false,
        );
        assert_eq!(point(&calm, DIALS * DIAL, DIAL + 192, 192)[3], 0);
    }

    #[test]
    fn blue_goes_first_when_asked() {
        let [a, b] = [false, true].map(|bgra| {
            let p = rounds(
                &Rounds {
                    clip: 0,
                    few: true,
                    kept: None,
                },
                bgra,
                true,
            );
            p.chunks(4).fold([0u8; 3], |m, c| {
                [m[0].max(c[0]), m[1].max(c[1]), m[2].max(c[2])]
            })
        });
        assert!(a[0] > 240 && a[2] < 80);
        assert_eq!([a[2], a[1], a[0]], b);
    }

    #[test]
    fn every_figure_is_its_own() {
        let all: Vec<Vec<u8>> = (0..10)
            .map(|k| {
                rounds(
                    &Rounds {
                        clip: k,
                        few: false,
                        kept: None,
                    },
                    false,
                    false,
                )
            })
            .collect();
        for (a, x) in all.iter().enumerate() {
            for y in &all[a + 1..] {
                let apart = x
                    .iter()
                    .zip(y)
                    .filter(|(p, q)| p.abs_diff(**q) > 90)
                    .count();
                assert!(apart > 400, "{a}: {apart}");
            }
        }
    }

    #[test]
    fn a_star_has_its_tip_up() {
        assert!(in_star(0.0, 0.0, 20.0) > 5.0);
        assert!(in_star(0.0, -19.0, 20.0) > 0.0 && in_star(0.0, 19.0, 20.0) < 0.0);
        assert!(in_star(0.0, -21.0, 20.0) < 0.0);
    }
}
