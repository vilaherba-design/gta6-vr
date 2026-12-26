//! The game's interface (HUD, menus, map) as larp hands it over (`LARP_VR_UI=1`, our larp patch
//! `larp-vrui.patch`): in the shared block `Local\LarpVrUi` ("LVU1", 72 bytes), written by larp
//! right before each Present of the swap chain, the texture of larp's device its interface was
//! copied to for that present. While this DLL says (`shown_ms`, at least once a second) that it
//! shows the interface on a panel of its own, larp leaves the interface out of the picture.
//!
//! Layout (little-endian): magic u32 @0, version u32 @4, seq u32 @8 (odd while larp writes),
//! texture u64 @16 (`ID3D12Resource*`, 0 = none), width u32 @24, height u32 @28, DXGI format
//! u32 @32, frame u64 @40 (counts presents with an interface), shown_ms u64 @48 (written here:
//! GetTickCount64 when the panel was last shown), composites u64 @56, left_out u64 @64.

use std::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::core::w;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE,
};
use windows::Win32::System::SystemInformation::GetTickCount64;

pub(crate) const MAGIC: u32 = u32::from_le_bytes(*b"LVU1");
pub(crate) const SIZE: usize = 72;

static AT: AtomicUsize = AtomicUsize::new(0);

/// The interface larp copied for the present now being made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Handed {
    pub texture: u64,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub frame: u64,
}

fn block() -> usize {
    let at = AT.load(Ordering::Acquire);
    if at != 0 {
        return at;
    }
    // SAFETY: a page-file mapping of the block's size (opened if larp made it first; larp opens
    // ours otherwise); the view is kept for the life of the process.
    let at = unsafe {
        match CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            SIZE as u32,
            w!("Local\\LarpVrUi"),
        ) {
            Ok(h) => MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, SIZE).Value as usize,
            Err(_) => 0,
        }
    };
    if at != 0
        && AT
            .compare_exchange(0, at, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        // Another thread mapped it first: one more view of the same block, harmless.
        return AT.load(Ordering::Acquire);
    }
    at
}

fn u32_at(at: usize, offset: usize) -> &'static AtomicU32 {
    // SAFETY: inside the mapped block (aligned), which lives for the process.
    unsafe { &*((at + offset) as *const AtomicU32) }
}

fn u64_at(at: usize, offset: usize) -> &'static AtomicU64 {
    // SAFETY: as above.
    unsafe { &*((at + offset) as *const AtomicU64) }
}

/// What larp handed over last (None: no larp with `LARP_VR_UI` here, or nothing yet).
pub(crate) fn latest() -> Option<Handed> {
    let at = block();
    if at == 0 || u32_at(at, 0).load(Ordering::Acquire) != MAGIC {
        // No larp patch here: the HUD this DLL takes itself (`titleui`), if any.
        let (texture, width, height, format, frame) = crate::titleui::latest()?;
        return (frame > 0).then_some(Handed {
            texture,
            width,
            height,
            format,
            frame,
        });
    }
    for _ in 0..4 {
        let s0 = u32_at(at, 8).load(Ordering::Acquire);
        if s0 & 1 != 0 {
            std::hint::spin_loop();
            continue;
        }
        let h = Handed {
            texture: u64_at(at, 16).load(Ordering::Relaxed),
            width: u32_at(at, 24).load(Ordering::Relaxed),
            height: u32_at(at, 28).load(Ordering::Relaxed),
            format: u32_at(at, 32).load(Ordering::Relaxed),
            frame: u64_at(at, 40).load(Ordering::Relaxed),
        };
        fence(Ordering::Acquire);
        if u32_at(at, 8).load(Ordering::Relaxed) == s0 {
            if h.texture == 0 && crate::titleui::enabled() {
                // The block is ours (made for vivr_hud's sake), larp hands nothing: our own HUD.
                let (texture, width, height, format, frame) = crate::titleui::latest()?;
                return (frame > 0).then_some(Handed {
                    texture,
                    width,
                    height,
                    format,
                    frame,
                });
            }
            return (h.texture != 0 && h.width > 0 && h.height > 0).then_some(h);
        }
    }
    None
}

/// The panel is in the headset now: larp leaves the interface out of the picture (for a second).
pub(crate) fn mark_shown() {
    crate::titleui::mark_shown();
    let at = block();
    if at != 0
        && u32_at(at, 0).load(Ordering::Relaxed) != MAGIC
        && crate::titleui::enabled()
        && u64_at(at, 16).load(Ordering::Relaxed) == 0
    {
        // No larp patch: the block is marked here so that vivr_hud (which reads `shown_ms` only
        // in a block with the magic) knows the panel is in the headset and keeps the HUD as is.
        u32_at(at, 0).store(MAGIC, Ordering::Release);
    }
    if at != 0 && u32_at(at, 0).load(Ordering::Relaxed) == MAGIC {
        // SAFETY: no arguments.
        u64_at(at, 48).store(unsafe { GetTickCount64() }, Ordering::Release);
    }
}

/// The headset went over to the flat screen (the weapon wheel, the pause menu): the interface goes
/// back into the picture now, not a second later (25-12-2026: the wheel opened empty).
pub(crate) fn mark_hidden() {
    crate::titleui::mark_hidden();
    let at = block();
    if at != 0 && u32_at(at, 0).load(Ordering::Relaxed) == MAGIC {
        u64_at(at, 48).store(0, Ordering::Release);
    }
}

/// larp's counters: interface composites seen, and of those left out.
pub(crate) fn counters() -> Option<(u64, u64)> {
    let at = block();
    if (at == 0
        || u32_at(at, 0).load(Ordering::Relaxed) != MAGIC
        || u64_at(at, 16).load(Ordering::Relaxed) == 0)
        && crate::titleui::enabled()
    {
        return Some((
            crate::titleui::COMPOSITES.load(Ordering::Relaxed),
            crate::titleui::LEFT_OUT.load(Ordering::Relaxed),
        ));
    }
    (at != 0 && u32_at(at, 0).load(Ordering::Relaxed) == MAGIC).then(|| {
        (
            u64_at(at, 56).load(Ordering::Relaxed),
            u64_at(at, 64).load(Ordering::Relaxed),
        )
    })
}
