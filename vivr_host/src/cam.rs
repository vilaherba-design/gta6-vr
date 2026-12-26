//! (0.5.19) The camera each game frame was drawn with, from the mod (`Local\VivrCam1`, "VRC1").
//!
//! vivr 0.9.143 or later writes, for every frame its viewport hook builds, the camera as drawn
//! (after the headset's offset and the eye's swing). The host makes the block; the mod opens it.
//! Layout (vivr `viewport.rs`, `publish_cam`): header 16 bytes (0 magic "VRC1", 4 version, 8 the
//! newest count); then 8 slots of 96 bytes at 16 + (count % 8) * 96: 0 count (written last, 0
//! while the slot is written), 4 eye (0 none, 1 left, 2 right), 8 vertical fov (degrees), 12 near,
//! 16 far, 20 the VRP1 pose seq, 24..88 the frame's matrix (rows right, forward, up, place; world,
//! Z up), 88 (version 2, vivr 0.9.190) the aspect the frame was drawn with when it is not the
//! picture's own (f32, width over height; 0: the picture's). The count is the same as the frame's stamp in VRG1 (`shm::game_frame`).
//!
//! The other eye's picture is made from this camera (PureDark AFW, `afw.rs`).

use std::sync::atomic::{fence, AtomicUsize, Ordering};

use windows::core::w;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE,
};

pub(crate) const MAGIC: u32 = 0x3143_5256; // "VRC1"
const HEAD: usize = 16;
const SLOT: usize = 96;
const SLOTS: usize = 8;
pub(crate) const SIZE: usize = HEAD + SLOT * SLOTS;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

/// One frame's camera.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cam {
    /// 0 none, 1 left, 2 right.
    pub eye: u32,
    pub fov_deg: f32,
    pub near: f32,
    pub far: f32,
    #[allow(dead_code)]
    pub pose_seq: u32,
    /// Rows right, forward, up, place (world, Z up), as the game keeps them.
    pub m: [f32; 16],
    /// (0.5.51) The aspect (width over height, as tangents) the frame was drawn with when it is
    /// narrower than the picture (`square_view`); 0: the picture's own.
    pub aspect: f32,
}

impl Cam {
    /// The camera as a view-to-world matrix in the Direct3D right-handed convention the
    /// PureDark plugin takes (rows right, up, back, place; the fourth column 0, 0, 0, 1), as
    /// larp-vr gives it (the game's viewport record, rows right, up, back, position).
    pub(crate) fn view_to_world(&self) -> [f32; 16] {
        let m = &self.m;
        [
            m[0], m[1], m[2], 0.0, //
            m[8], m[9], m[10], 0.0, //
            -m[4], -m[5], -m[6], 0.0, //
            m[12], m[13], m[14], 1.0,
        ]
    }

    /// The matrix is a rotation (rows of length 1 at right angles) and a place.
    pub(crate) fn sane(&self) -> bool {
        let r = |i: usize| [self.m[i * 4], self.m[i * 4 + 1], self.m[i * 4 + 2]];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (a, b, c) = (r(0), r(1), r(2));
        self.m.iter().all(|v| v.is_finite())
            && (dot(a, a) - 1.0).abs() < 0.02
            && (dot(b, b) - 1.0).abs() < 0.02
            && (dot(c, c) - 1.0).abs() < 0.02
            && dot(a, b).abs() < 0.02
            && dot(a, c).abs() < 0.02
            && dot(b, c).abs() < 0.02
            && self.near > 0.0
            && self.far > self.near
            && self.far.is_finite()
            && (5.0..170.0).contains(&self.fov_deg)
    }
}

/// Makes the block (once; a fresh mapping is zero-filled). Returns whether it is there.
pub(crate) fn create() -> bool {
    if BLOCK.load(Ordering::Acquire) != 0 {
        return true;
    }
    // SAFETY: a named page-file mapping of SIZE bytes; the handle is kept for the process's life.
    unsafe {
        let Ok(h) = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            SIZE as u32,
            w!("Local\\VivrCam1"),
        ) else {
            return false;
        };
        let base = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, SIZE).Value as usize;
        if base == 0 {
            return false;
        }
        std::ptr::write_volatile((base + 4) as *mut u32, 2);
        fence(Ordering::SeqCst);
        std::ptr::write_volatile(base as *mut u32, MAGIC);
        BLOCK.store(base, Ordering::Release);
    }
    true
}

/// The block is there.
pub(crate) fn ready() -> bool {
    BLOCK.load(Ordering::Acquire) != 0
}

/// The camera of the frame with stamp `count`, if the mod wrote it and it is still in the ring.
pub(crate) fn lookup(count: u32) -> Option<Cam> {
    let base = BLOCK.load(Ordering::Acquire);
    if base == 0 || count == 0 {
        return None;
    }
    let slot = base + HEAD + (count as usize % SLOTS) * SLOT;
    let rd = |off: usize| unsafe { std::ptr::read_volatile((slot + off) as *const u32) };
    // SAFETY: our own mapping of SIZE bytes; the slot is inside it.
    for _ in 0..3 {
        if rd(0) != count {
            return None;
        }
        fence(Ordering::Acquire);
        let mut m = [0f32; 16];
        for (k, v) in m.iter_mut().enumerate() {
            *v = f32::from_bits(rd(24 + k * 4));
        }
        let cam = Cam {
            eye: rd(4),
            fov_deg: f32::from_bits(rd(8)),
            near: f32::from_bits(rd(12)),
            far: f32::from_bits(rd(16)),
            pose_seq: rd(20),
            m,
            aspect: f32::from_bits(rd(88)),
        };
        fence(Ordering::Acquire);
        if rd(0) == count {
            return Some(cam);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_basis() {
        // Looking along +Y (north), Z up: right is +X.
        let c = Cam {
            eye: 1,
            fov_deg: 60.0,
            near: 0.05,
            far: 1000.0,
            pose_seq: 0,
            m: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 6.0, 7.0, 1.0,
            ],
            aspect: 0.0,
        };
        assert!(c.sane());
        let v = c.view_to_world();
        // View -Z (forward) maps to world +Y; view +Y (up) to world +Z.
        assert_eq!(&v[8..11], &[0.0, -1.0, 0.0]);
        assert_eq!(&v[4..7], &[0.0, 0.0, 1.0]);
        assert_eq!(&v[12..15], &[5.0, 6.0, 7.0]);
        // Right-handed: right x up = back.
        let (r, u, b) = ([v[0], v[1], v[2]], [v[4], v[5], v[6]], [v[8], v[9], v[10]]);
        let cross = [
            r[1] * u[2] - r[2] * u[1],
            r[2] * u[0] - r[0] * u[2],
            r[0] * u[1] - r[1] * u[0],
        ];
        assert_eq!(cross, b);
    }
}
