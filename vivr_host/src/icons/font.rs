//! The outlines of the letters on the icons, from the fonts of the PC: read through GDI, nothing is
//! drawn. From vodka-continued 1.1.5 and Darner (see `mod.rs`); changes: one face is enough here.

use windows::core::HSTRING;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject, GetGlyphIndicesW, GetGlyphOutlineW,
    GetTextFaceW, SelectObject, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_QUALITY, FIXED,
    FW_BOLD, GET_GLYPH_OUTLINE_FORMAT, GGI_MARK_NONEXISTING_GLYPHS, GGO_NATIVE, GGO_UNHINTED,
    GLYPHMETRICS, HDC, HFONT, MAT2, OUT_DEFAULT_PRECIS, TT_PRIM_LINE, TT_PRIM_QSPLINE,
};

use super::gfx::{Contour, Edge};
use super::{EmPoint, Glyph};

/// Segoe UI in bold, heavy like the letters of the game's own button pictures; Wine has Tahoma.
const FACES: [&str; 2] = ["Segoe UI", "Tahoma"];
/// The size outlines are taken at.
const EM_PIXELS: i32 = 1024;
/// The largest outline taken.
const LARGEST_OUTLINE_BYTES: u32 = 1 << 20;
/// The glyph index GDI gives a character the font lacks.
const MISSING_GLYPH: u16 = 0xFFFF;

/// The face the letters are drawn with, opened when the PC has one.
pub(super) struct Fonts(Option<Font>);

impl Fonts {
    /// The first of [`FACES`] the PC has, or what GDI draws in place of the first.
    pub(super) fn open() -> Self {
        Self(
            FACES
                .iter()
                .find_map(|name| Font::open(name).filter(|font| font.is_named(name)))
                .or_else(|| Font::open(FACES[0])),
        )
    }

    pub(super) fn glyph(&self, character: char) -> Option<Glyph> {
        self.0.as_ref()?.glyph(character)
    }
}

/// A face, selected into a memory device context.
struct Font {
    dc: HDC,
    font: HFONT,
}

impl Font {
    fn open(name: &str) -> Option<Self> {
        // SAFETY: plain GDI calls; the name outlives the call that reads it.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let font = CreateFontW(
                -EM_PIXELS,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                DEFAULT_QUALITY,
                0,
                &HSTRING::from(name),
            );
            if font.is_invalid() {
                let _ = DeleteDC(dc);
                return None;
            }
            SelectObject(dc, font.into());
            Some(Self { dc, font })
        }
    }

    /// Whether GDI gave this font the face `name` asked for.
    fn is_named(&self, name: &str) -> bool {
        let mut got = [0u16; 64];
        // SAFETY: a device context of ours and a buffer of its own length.
        let len = unsafe { GetTextFaceW(self.dc, Some(&mut got)) };
        let len = usize::try_from(len).unwrap_or(0).min(got.len());
        String::from_utf16_lossy(&got[..len])
            .trim_end_matches('\0')
            .eq_ignore_ascii_case(name)
    }

    /// The character's outline; `None` when the font has no glyph for it.
    fn glyph(&self, character: char) -> Option<Glyph> {
        let character = HSTRING::from(character.to_string());
        let [unit] = character[..] else {
            return None;
        };
        let one = FIXED { fract: 0, value: 1 };
        let identity = MAT2 {
            eM11: one,
            eM22: one,
            ..Default::default()
        };
        let format = GET_GLYPH_OUTLINE_FORMAT(GGO_NATIVE.0 | GGO_UNHINTED.0);
        let mut index = MISSING_GLYPH;
        let mut metrics = GLYPHMETRICS::default();
        // SAFETY: one UTF-16 unit in and one index out; the first outline call, with no buffer, only
        // measures, and the second writes as much to a buffer of that size.
        unsafe {
            GetGlyphIndicesW(
                self.dc,
                &character,
                1,
                &mut index,
                GGI_MARK_NONEXISTING_GLYPHS,
            );
            if index == MISSING_GLYPH {
                return None;
            }
            let unit = u32::from(unit);
            let size = GetGlyphOutlineW(self.dc, unit, format, &mut metrics, 0, None, &identity);
            // (GDI_ERROR is the largest number.)
            if size > LARGEST_OUTLINE_BYTES {
                return None;
            }
            let mut bytes = vec![0u8; size as usize];
            let to = Some(bytes.as_mut_ptr().cast());
            let written =
                GetGlyphOutlineW(self.dc, unit, format, &mut metrics, size, to, &identity);
            (written == size).then_some(Glyph {
                contours: contours(&bytes)?,
                advance_ems: f64::from(metrics.gmCellIncX) / f64::from(EM_PIXELS),
            })
        }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: both handles are ours and not used after this.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.font.into());
        }
    }
}

/// The contours of a native glyph outline: polygon records (a size, a type
/// and a start point) of curve records (a kind, a count and that many
/// points), every point a pair of 16.16 fixed-point pixels.
fn contours(bytes: &[u8]) -> Option<Vec<Contour<EmPoint>>> {
    let word = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let long = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let point = |at: usize| -> Option<EmPoint> {
        let fixed = |at: usize| Some(f64::from(long(at)? as i32) / 65536.0 / f64::from(EM_PIXELS));
        Some([fixed(at)?, fixed(at.checked_add(4)?)?])
    };
    let mut found = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let size = usize::try_from(long(at)?).ok()?;
        let end = at
            .checked_add(size)
            .filter(|&end| size >= 16 && end <= bytes.len())?;
        let start = point(at + 8)?;
        let mut edges = Vec::new();
        let mut from = start;
        let mut record = at + 16;
        while record < end {
            let (kind, count) = (u32::from(word(record)?), usize::from(word(record + 2)?));
            let next = record + 4 + count * 8;
            if next > end {
                return None;
            }
            let points = (0..count)
                .map(|i| point(record + 4 + i * 8))
                .collect::<Option<Vec<_>>>()?;
            match kind {
                TT_PRIM_LINE => edges.extend(points.iter().map(|&to| Edge::Line(to))),
                // A spline's points are controls, each curve ending midway
                // to the next control, and the last point is the last end.
                TT_PRIM_QSPLINE => edges.extend(points.windows(2).enumerate().map(|(i, pair)| {
                    let (control, next) = (pair[0], pair[1]);
                    let to = if i + 2 == points.len() {
                        next
                    } else {
                        [(control[0] + next[0]) / 2.0, (control[1] + next[1]) / 2.0]
                    };
                    Edge::Curve { control, to }
                })),
                _ => return None,
            }
            from = edges
                .last()
                .map_or(from, |edge: &Edge<EmPoint>| edge.points()[1]);
            record = next;
        }
        if from != start {
            edges.push(Edge::Line(start));
        }
        found.push(Contour { start, edges });
        at = end;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_letters_are_outlined_within_their_advance() {
        let fonts = Fonts::open();
        for character in "LRB".chars() {
            let glyph = fonts.glyph(character).expect("a font of the PC");
            let advance = glyph.advance_ems;
            assert!(advance > 0.1 && advance < 1.5, "{character} {advance}");
            assert!(!glyph.contours.is_empty(), "{character}");
            // Ems, not the font's design units.
            for [x, y] in glyph.contours.iter().flat_map(Contour::points) {
                assert!((-0.1..=advance + 0.1).contains(&x), "{character} x {x}");
                assert!((-0.4..=1.2).contains(&y), "{character} y {y}");
            }
        }
    }

    fn fixed(pixels: i32) -> [u8; 4] {
        (pixels << 16).to_le_bytes()
    }

    fn point(x: i32, y: i32) -> Vec<u8> {
        [fixed(x), fixed(y)].concat()
    }

    #[test]
    fn a_polygon_of_a_line_and_a_spline_is_closed_back_to_its_start() {
        let em = EM_PIXELS;
        let mut bytes = Vec::new();
        // One polygon: 16 header bytes, a line record of one point and a
        // spline record of three points.
        bytes.extend(56u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(point(em, 0));
        bytes.extend([2, 0, 3, 0]);
        bytes.extend(point(em, em));
        bytes.extend(point(0, em));
        bytes.extend(point(0, em / 2));

        assert_eq!(
            contours(&bytes),
            Some(vec![Contour {
                start: [0.0, 0.0],
                edges: vec![
                    Edge::Line([1.0, 0.0]),
                    Edge::Curve {
                        control: [1.0, 1.0],
                        to: [0.5, 1.0]
                    },
                    Edge::Curve {
                        control: [0.0, 1.0],
                        to: [0.0, 0.5]
                    },
                    Edge::Line([0.0, 0.0]),
                ],
            }])
        );
    }

    #[test]
    fn a_record_past_the_buffer_is_refused() {
        let mut bytes = Vec::new();
        bytes.extend(64u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));

        assert_eq!(contours(&bytes), None);
    }

    #[test]
    fn a_curve_count_past_its_polygon_is_refused() {
        // The first polygon's line names two points and holds one; the
        // second point would be the next polygon's header.
        let mut bytes = Vec::new();
        bytes.extend(28u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));
        bytes.extend([1, 0, 2, 0]);
        bytes.extend(point(1, 1));
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));

        assert_eq!(contours(&bytes), None);
    }
}
