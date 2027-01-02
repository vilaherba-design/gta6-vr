//! (0.5.42) Rings of light at the places where a hand has something to do: where the magazine is
//! taken and where it goes in, a door or a loose thing in reach. The mod (vivr 0.9.180, guide.rs)
//! says where they are, in the headset's space and for the head pose it drew the frame with; here
//! each is a small quad of its own that faces the head, shown with the picture of that same pose,
//! so it stays on the gun however old the picture is.
//!
//! The block `Local\VivrMarks1` ("VRK1", 192 bytes; 128 before version 4): 0 magic, 4 version, 8 sequence (odd while it
//! is written), 12 the VRP1 pose, 16 how many, then from 32 for each: x, y, z, radius (m, f32) and
//! kind (u32: 0 go there, 1 there it is; version 3: 3 the aim dot; version 4: 4 the gun's rounds, 5 the
//! head of who speaks).
//! (0.5.47) Kind 2 is no ring: while the player's eye is at a rifle's scope the game's picture is
//! what is seen in it (vivr 0.9.186, scope.rs), and this says where it is shown and how big.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{fence, AtomicUsize, Ordering};

use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

pub(crate) const MAGIC: u32 = 0x314B_5256; // "VRK1"
pub(crate) const SIZE: usize = 192;
pub(crate) const MOST: usize = 6;
const FIRST: usize = 32;
const EACH: usize = 20;
/// Sets kept, for a picture some frames old.
const KEPT: usize = 32;
/// A set this many poses older than the picture's is no longer true.
const OLD: u32 = 40;

/// (0.5.127) The aim dot, where the gun will hit (vivr 0.9.230).
pub(crate) const DOT: u32 = 3;

/// (0.5.167) The rounds in the gun, beside it (vivr 0.9.258, gauges.rs): above the kind's byte how many
/// (12 bits), whether they are few and (vivr 0.9.270, from bit 21) how many are kept for it and one
/// more, 0 if it is not said; and the head of who says the line on the screen, whose words may
/// be wide (the same bit).
const ROUNDS: u32 = 4;
const FEW: u32 = 1 << 20;
const SPEAKER: u32 = 5;
const WIDE: u32 = 1 << 20;

/// The picture: a ring of each kind side by side, and the dot.
pub(crate) const SIDE: u32 = 128;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_block(at: usize) {
    BLOCK.store(at, Ordering::Release);
}

pub(crate) fn has_block() -> bool {
    BLOCK.load(Ordering::Acquire) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Mark {
    pub at: [f32; 3],
    pub radius: f32,
    pub kind: u32,
}

#[derive(Clone, Copy, Default)]
struct Set {
    pose: u32,
    n: usize,
    marks: [Mark; MOST],
}

fn read() -> Option<Set> {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 {
        return None;
    }
    // SAFETY: our own mapping of SIZE bytes, never unmapped; every offset below is inside it.
    let rd = |off: usize| unsafe { std::ptr::read_volatile((b + off) as *const u32) };
    for _ in 0..3 {
        let seq = rd(8);
        if seq & 1 != 0 {
            continue;
        }
        fence(Ordering::SeqCst);
        let mut s = Set {
            pose: rd(12),
            n: (rd(16) as usize).min(MOST),
            ..Set::default()
        };
        for (i, m) in s.marks.iter_mut().enumerate() {
            let at = FIRST + EACH * i;
            let f = |k: usize| f32::from_bits(rd(at + 4 * k));
            *m = Mark {
                at: [f(0), f(1), f(2)],
                radius: f(3),
                kind: rd(at + 16),
            };
        }
        fence(Ordering::SeqCst);
        if rd(8) == seq {
            return Some(s);
        }
    }
    None
}

#[derive(Default)]
pub(crate) struct Marks {
    sets: Vec<Set>,
}

impl Marks {
    /// Every headset frame: what the mod says now is kept.
    pub(crate) fn look(&mut self) {
        if let Some(s) = read() {
            self.keep(s);
        }
    }

    fn keep(&mut self, s: Set) {
        if s.pose == 0 {
            self.sets.clear();
            return;
        }
        match self.sets.last_mut() {
            Some(l) if l.pose == s.pose => *l = s,
            _ => {
                if self.sets.len() >= KEPT {
                    self.sets.remove(0);
                }
                self.sets.push(s);
            }
        }
    }

    /// The marks for a picture drawn with the head pose `pose`: its own, or the last before it.
    pub(crate) fn of(&self, pose: u32) -> impl Iterator<Item = Mark> + '_ {
        let set =
            self.sets.iter().rev().find(|s| {
                (pose.wrapping_sub(s.pose) as i32) >= 0 && pose.wrapping_sub(s.pose) <= OLD
            });
        set.into_iter()
            .flat_map(|s| s.marks[..s.n].iter().copied())
            .filter(|m| m.at.iter().all(|v| v.is_finite()) && (0.005..0.5).contains(&m.radius))
    }
}

/// The low byte of the kind; above it the zoom, in hundredths.
pub(crate) const SCOPE: u32 = 2;
/// How far from the head the mod puts it (m).
const SCOPE_AT_M: f32 = 1.0;
/// A picture with a wider field of view (degrees) is not a scope's.
pub(crate) const SCOPE_FOV_MOST: f32 = 30.0;
/// The scope's frame: black with a round hole and a cross; its side in pixels, and in radii of
/// the hole.
pub(crate) const FRAME_SIDE: u32 = 1024;
pub(crate) const FRAME_RADII: f32 = 2.12;

impl Marks {
    /// Where a scope's picture drawn with `pose` is shown, if it is one.
    pub(crate) fn scope(&self, pose: u32, fov_deg: f32) -> Option<Mark> {
        (fov_deg > 0.5 && fov_deg < SCOPE_FOV_MOST)
            .then(|| self.of(pose).find(|m| m.kind & 0xff == SCOPE))
            .flatten()
    }
}

impl Marks {
    /// The rounds to show beside the gun in a picture drawn with `pose`, and where.
    pub(crate) fn rounds(&self, pose: u32) -> Option<(Mark, crate::dial::Rounds)> {
        let m = self.of(pose).find(|m| m.kind & 0xff == ROUNDS)?;
        let clip = m.kind >> 8 & 0xfff;
        let few = m.kind & FEW != 0;
        let kept = (m.kind >> 21).checked_sub(1);
        Some((m, crate::dial::Rounds { clip, few, kept }))
    }

    /// Where the head of who speaks is, and whether the words are wide.
    pub(crate) fn speaker(&self, pose: u32) -> Option<([f32; 3], bool)> {
        self.of(pose)
            .find(|m| m.kind & 0xff == SPEAKER)
            .map(|m| (m.at, m.kind & WIDE != 0))
    }
}

/// The part (0 to 1) of a scope's picture, `fov_deg` high, that fills the glass for the zoom asked.
pub(crate) fn scope_part(m: &Mark, fov_deg: f32) -> f32 {
    let zoom = (m.kind >> 8) as f32 * 0.01;
    if zoom < 1.0 {
        1.0
    } else {
        (m.radius / SCOPE_AT_M / zoom / (fov_deg.to_radians() * 0.5).tan()).clamp(0.1, 1.0)
    }
}

/// The scope's frame, its light already times its cover.
pub(crate) fn frame_pixels(bgra: bool) -> Vec<u8> {
    let n = FRAME_SIDE as f32;
    let mid = (n - 1.0) * 0.5;
    let hole = n / FRAME_RADII;
    let mut out = Vec::with_capacity((FRAME_SIDE * FRAME_SIDE * 4) as usize);
    for y in 0..FRAME_SIDE {
        for x in 0..FRAME_SIDE {
            let (dx, dy) = ((x as f32 - mid).abs(), (y as f32 - mid).abs());
            let r = dx.hypot(dy);
            // Black outside, and a soft shade on the last tenth of the glass.
            let outside = ((r - hole * 0.985) / 3.0).clamp(0.0, 1.0);
            let shade = ((r / hole - 0.88) / 0.12).clamp(0.0, 1.0).powi(2) * 0.75;
            // Thin lines that leave the middle free, thick ones towards the edge, a red dot.
            let (along, off) = if dx > dy { (dx, dy) } else { (dy, dx) };
            let half = if along > hole * 0.45 { 4.0 } else { 0.9 };
            let line = if along > hole * 0.035 {
                (half + 0.5 - off).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dot = (3.4 - r).clamp(0.0, 1.0);
            let cover = outside.max(shade).max(line).max(dot);
            let red = (235.0 * dot) as u8;
            let a = (255.0 * cover) as u8;
            out.extend_from_slice(&if bgra {
                [0, 0, red.min(a), a]
            } else {
                [red.min(a), 0, 0, a]
            });
        }
    }
    out
}

/// The turn of a quad at `at` that faces `head` (its +Z to the head, level).
pub(crate) fn facing(at: [f32; 3], head: [f32; 3]) -> [f32; 4] {
    let d = [head[0] - at[0], head[1] - at[1], head[2] - at[2]];
    let flat = d[0].hypot(d[2]);
    let (yaw, pitch) = (d[0].atan2(d[2]), -d[1].atan2(flat));
    let (sy, cy) = (yaw * 0.5).sin_cos();
    let (sp, cp) = (pitch * 0.5).sin_cos();
    crate::math::qmul([0.0, sy, 0.0, cy], [sp, 0.0, 0.0, cp])
}

/// How many pictures side by side `pixels` makes.
pub(crate) const TILES: u32 = 3;

/// Which of them a mark has; none for what is no ring nor dot.
pub(crate) fn tile(kind: u32) -> Option<u32> {
    match kind {
        0 | 1 => Some(kind),
        DOT => Some(2),
        _ => None,
    }
}

/// The rings and the dot: `TILES * SIDE` by `SIDE` pixels, 4 bytes each, their light already times
/// their cover. The dot is red with a dark rim.
/// Kind 0 amber, kind 1 green with its middle lit; round them a dark rim, to be seen on anything.
pub(crate) fn pixels(bgra: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((TILES * SIDE * SIDE * 4) as usize);
    let mid = (SIDE as f32 - 1.0) * 0.5;
    let band = |r: f32, at: f32, half: f32| (half + 1.0 - (r - at).abs()).clamp(0.0, 1.0);
    for y in 0..SIDE {
        for x in 0..TILES * SIDE {
            let kind = x / SIDE;
            let r = ((x % SIDE) as f32 - mid).hypot(y as f32 - mid);
            if kind == 2 {
                let (red, all) = ((38.0 - r).clamp(0.0, 1.0), (48.0 - r).clamp(0.0, 1.0));
                let c = [(255.0 * red) as u8, (30.0 * red) as u8, (20.0 * red) as u8];
                let c = if bgra { [c[2], c[1], c[0]] } else { c };
                let cover = red.max(0.8 * all);
                out.extend_from_slice(&[c[0], c[1], c[2], (255.0 * cover) as u8]);
                continue;
            }
            let ring = band(r, 48.0, 5.0).max(if kind == 1 {
                (30.0 - r).clamp(0.0, 1.0) * 0.45
            } else {
                (7.0 - r).clamp(0.0, 1.0)
            });
            let glow =
                ((62.0 - r) / 14.0).clamp(0.0, 1.0) * (1.0 - ring) * band(r, 48.0, 13.0) * 0.45;
            let rgb = if kind == 1 {
                [70.0, 255.0, 110.0]
            } else {
                [255.0, 176.0, 32.0]
            };
            let c = rgb.map(|v| (v * ring) as u8);
            let c = if bgra { [c[2], c[1], c[0]] } else { c };
            out.extend_from_slice(&[c[0], c[1], c[2], (255.0 * (ring + glow).min(1.0)) as u8]);
        }
    }
    out
}

/// Puts `data` (4 bytes a pixel, `width` across: a multiple of 64) into an image of the headset's swapchain, and waits until it is there.
///
/// # Safety
/// `image` is an acquired D3D12 swapchain image of the size of `data` in `format`, made on
/// the device of `queue`.
pub(crate) unsafe fn fill(
    queue: &ID3D12CommandQueue,
    image: *mut c_void,
    format: DXGI_FORMAT,
    width: u32,
    data: &[u8],
) -> windows::core::Result<()> {
    let Some(tex) = ID3D12Resource::from_raw_borrowed(&image) else {
        return Ok(());
    };
    let mut device: Option<ID3D12Device> = None;
    queue.GetDevice(&mut device)?;
    let Some(device) = device else { return Ok(()) };
    let row = (width * 4) as usize; // a multiple of 256, as a copy wants its rows
    let height = (data.len() / row) as u32;
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_UPLOAD,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: data.len() as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut staging: Option<ID3D12Resource> = None;
    device.CreateCommittedResource(
        &heap,
        D3D12_HEAP_FLAG_NONE,
        &desc,
        D3D12_RESOURCE_STATE_GENERIC_READ,
        None,
        &mut staging,
    )?;
    let Some(staging) = staging else {
        return Ok(());
    };
    let mut at: *mut c_void = std::ptr::null_mut();
    staging.Map(0, None, Some(&mut at))?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), at as *mut u8, data.len());
    staging.Unmap(0, None);

    let allocator: ID3D12CommandAllocator =
        device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
    let list: ID3D12GraphicsCommandList =
        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
    let borrowed = |r: &ID3D12Resource| {
        ManuallyDrop::new(std::mem::transmute_copy::<
            ID3D12Resource,
            Option<ID3D12Resource>,
        >(r))
    };
    let to = D3D12_TEXTURE_COPY_LOCATION {
        pResource: borrowed(tex),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    let from = D3D12_TEXTURE_COPY_LOCATION {
        pResource: borrowed(&staging),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: width,
                    Height: height,
                    Depth: 1,
                    RowPitch: row as u32,
                },
            },
        },
    };
    // The runtime hands its images over (and wants them back) as render targets.
    list.ResourceBarrier(&[crate::capture::transition(
        tex,
        D3D12_RESOURCE_STATE_RENDER_TARGET,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )]);
    list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
    list.ResourceBarrier(&[crate::capture::transition(
        tex,
        D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_STATE_RENDER_TARGET,
    )]);
    list.Close()?;
    let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
    let event = CreateEventW(None, false, false, None)?;
    queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>()?)]);
    let done = queue
        .Signal(&fence, 1)
        .and_then(|()| fence.SetEventOnCompletion(1, event));
    if done.is_err() || WaitForSingleObject(event, 2_000) != WAIT_OBJECT_0 {
        // The card may still read these: left alone for good.
        std::mem::forget((staging, allocator, list));
    }
    let _ = CloseHandle(event);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_the_marks_of_its_own_pose() {
        let mut m = Marks::default();
        let set = |pose: u32, x: f32| Set {
            pose,
            n: 1,
            marks: [Mark {
                at: [x, 0.0, 0.0],
                radius: 0.03,
                kind: 0,
            }; MOST],
        };
        for k in 1..=60u32 {
            m.keep(set(2 * k, k as f32));
        }
        let x = |m: &Marks, pose| m.of(pose).next().map(|k| k.at[0]);
        assert_eq!(x(&m, 100), Some(50.0));
        assert_eq!(x(&m, 101), Some(50.0));
        assert_eq!(x(&m, 130), Some(60.0));
        assert_eq!(x(&m, 200), None);
        assert_eq!(x(&m, 40), None);
        m.keep(Set::default());
        assert_eq!(x(&m, 120), None);
        m.keep(set(122, f32::NAN));
        assert_eq!(x(&m, 122), None);
    }

    #[test]
    fn a_mark_faces_the_head() {
        for at in [[0.0, 0.0, -1.0], [0.3, -0.4, -0.3], [-1.0, 0.5, 0.2]] {
            let head = [0.0, 0.0, 0.0];
            let z = crate::math::rotate(facing(at, head), [0.0, 0.0, 1.0]);
            let n = (at[0] * at[0] + at[1] * at[1] + at[2] * at[2]).sqrt();
            for k in 0..3 {
                assert!((z[k] + at[k] / n).abs() < 1e-4, "{at:?} {z:?}");
            }
        }
    }

    #[test]
    fn a_scope_is_shown_only_with_its_own_narrow_picture() {
        let mut m = Marks::default();
        let ring = Mark {
            at: [0.0; 3],
            radius: 0.03,
            kind: 0,
        };
        let scope = Mark {
            at: [0.0, 0.0, -1.0],
            radius: 0.34,
            kind: SCOPE,
        };
        m.keep(Set {
            pose: 10,
            n: 2,
            marks: [scope, ring, ring, ring, ring, ring],
        });
        m.keep(Set {
            pose: 12,
            n: 1,
            marks: [ring; MOST],
        });
        assert_eq!(m.scope(10, 9.7), Some(scope));
        assert_eq!(m.scope(10, 100.0), None);
        assert_eq!(m.scope(12, 9.7), None);
        let zoomed = |z: u32| {
            scope_part(
                &Mark {
                    kind: SCOPE | z << 8,
                    ..scope
                },
                11.5,
            )
        };
        assert_eq!(zoomed(0), 1.0);
        assert_eq!(zoomed(200), 1.0);
        assert!((zoomed(400) - 0.844).abs() < 0.01 && (zoomed(1000) - 0.338).abs() < 0.01);
    }

    #[test]
    fn the_rounds_and_who_speaks_are_no_rings() {
        let of = |kind: u32, x: f32| Mark {
            at: [x, 0.0, -1.0],
            radius: 0.019,
            kind,
        };
        let mut m = Marks::default();
        let mut marks = [Mark::default(); MOST];
        (marks[0], marks[1]) = (
            of(ROUNDS | 17 << 8 | FEW | 46 << 21, 0.1),
            of(SPEAKER | WIDE, 2.0),
        );
        m.keep(Set {
            pose: 8,
            n: 2,
            marks,
        });
        let (at, r) = m.rounds(8).unwrap();
        assert_eq!((at.at[0], r.clip, r.few, r.kept), (0.1, 17, true, Some(45)));
        assert_eq!(m.speaker(9), Some(([2.0, 0.0, -1.0], true)));
        assert!(m.of(8).all(|m| tile(m.kind).is_none()));
        assert!(m.rounds(100).is_none() && m.speaker(7).is_none());
    }

    #[test]
    fn the_scope_is_open_in_the_middle_and_black_around() {
        let p = frame_pixels(false);
        assert_eq!(p.len(), (FRAME_SIDE * FRAME_SIDE * 4) as usize);
        assert!(p.chunks(4).all(|c| c[0].max(c[1]).max(c[2]) <= c[3]));
        let at = |x: u32, y: u32| {
            let i = ((y * FRAME_SIDE + x) * 4) as usize;
            [p[i], p[i + 3]]
        };
        assert_eq!(at(0, 0), [0, 255]);
        assert_eq!(at(512, 1), [0, 255]);
        assert_eq!(at(600, 650)[1], 0);
        assert!(at(700, 512)[1] > 200);
        assert!(at(512, 512)[0] > 200);
    }

    #[test]
    fn the_rings_are_premultiplied() {
        for bgra in [false, true] {
            let p = pixels(bgra);
            assert_eq!(p.len(), (TILES * SIDE * SIDE * 4) as usize);
            assert!(p.chunks(4).all(|c| c[0].max(c[1]).max(c[2]) <= c[3]));
            assert_eq!(p[3], 0);
            // The dot: red in its middle.
            let at = ((SIDE / 2 * TILES * SIDE + 2 * SIDE + SIDE / 2) * 4) as usize;
            assert_eq!(p[at + if bgra { 2 } else { 0 }], 255);
        }
        assert_eq!(tile(SCOPE), None);
        assert_eq!(tile(SCOPE | 400 << 8), None);
    }
}
