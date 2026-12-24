//! (0.5.31) Says whether the headset shows the picture around the head or on the flat screen, in
//! a small block of its own, `Local\VivrView1`: "VRV1", version (1), around (0/1), 0, and the
//! GetTickCount64 of the last headset frame (u64 at 16). `vivr_hud` reads it: the game's
//! interface is shrunk to the middle only for the view around the head, not for the flat screen
//! (pause menu, map, scenes).

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::core::w;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE,
};
use windows::Win32::System::SystemInformation::GetTickCount64;

const MAGIC: u32 = u32::from_le_bytes(*b"VRV1");
const SIZE: usize = 24;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

/// Makes the block (once; a fresh mapping is zero-filled).
fn create() -> usize {
    // SAFETY: a named page-file mapping of SIZE bytes; the handle is kept for the process's life.
    unsafe {
        let Ok(h) = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            SIZE as u32,
            w!("Local\\VivrView1"),
        ) else {
            return 0;
        };
        let base = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, SIZE).Value as usize;
        if base != 0 {
            (*((base + 4) as *const AtomicU32)).store(1, Ordering::Relaxed);
            (*(base as *const AtomicU32)).store(MAGIC, Ordering::Release);
        }
        base
    }
}

/// Every headset frame (the XR thread only).
pub(crate) fn publish(around: bool) {
    let mut base = BLOCK.load(Ordering::Relaxed);
    if base == 0 {
        base = create();
        if base == 0 {
            return;
        }
        BLOCK.store(base, Ordering::Relaxed);
    }
    // SAFETY: aligned words inside our own mapping, which is never unmapped.
    unsafe {
        (*((base + 8) as *const AtomicU32)).store(u32::from(around), Ordering::Relaxed);
        (*((base + 16) as *const AtomicU64)).store(GetTickCount64(), Ordering::Release);
    }
}
