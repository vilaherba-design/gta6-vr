//! Whether the VR host shows the game's interface on a panel of its own (viper_vr_host 0.5 with
//! larp's `LARP_VR_UI=1`): then the HUD is drawn by the game as it is (the panel is already in
//! front of the eyes and sharp), and this mod only hides the reticle.
//!
//! The host says so in larp's shared block `Local\LarpVrUi` ("LVU1"): `shown_ms` (u64 at 48) is
//! GetTickCount64 of the last headset frame that showed the panel.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const MAGIC: u32 = u32::from_le_bytes(*b"LVU1");
const SIZE: usize = 72;
const FILE_MAP_READ: u32 = 4;

static AT: AtomicUsize = AtomicUsize::new(0);
static TRIED_MS: AtomicU64 = AtomicU64::new(0);

type OpenFileMappingW = unsafe extern "system" fn(u32, i32, *const u16) -> *mut c_void;
type MapViewOfFile = unsafe extern "system" fn(*mut c_void, u32, u32, u32, usize) -> *mut c_void;
type GetTickCount64 = unsafe extern "system" fn() -> u64;

fn now_ms() -> u64 {
    // SAFETY: a lookup of the system's function, called without arguments.
    unsafe {
        match viper_rt::win32::resolve_proc("kernel32.dll", "GetTickCount64") {
            Some(f) => core::mem::transmute::<_, GetTickCount64>(f)(),
            None => 0,
        }
    }
}

fn block(now: u64) -> usize {
    open(now, &AT, &TRIED_MS, b"Local\\LarpVrUi", SIZE)
}

/// Opens a shared block by name (kept once found; looked for every 2 s until then).
fn open(now: u64, kept: &AtomicUsize, tried: &AtomicU64, name: &[u8], size: usize) -> usize {
    let at = kept.load(Ordering::Relaxed);
    if at != 0 {
        return at;
    }
    // The block appears when larp (or the host) makes it: looked for every 2 s.
    if now.saturating_sub(tried.load(Ordering::Relaxed)) < 2000 {
        return 0;
    }
    tried.store(now, Ordering::Relaxed);
    // SAFETY: lookups of the system's functions.
    let (Some(open), Some(map)) = (
        unsafe { viper_rt::win32::resolve_proc("kernel32.dll", "OpenFileMappingW") },
        unsafe { viper_rt::win32::resolve_proc("kernel32.dll", "MapViewOfFile") },
    ) else {
        return 0;
    };
    // Room for the longest name used here and its ending zero.
    let mut wide = [0u16; 32];
    for (w, b) in wide.iter_mut().take(31).zip(name) {
        *w = u16::from(*b);
    }
    // SAFETY: the system's functions; the view is kept for the life of the process.
    let at = unsafe {
        let open: OpenFileMappingW = core::mem::transmute(open);
        let map: MapViewOfFile = core::mem::transmute(map);
        let h = open(FILE_MAP_READ, 0, wide.as_ptr());
        if h.is_null() {
            return 0;
        }
        map(h, FILE_MAP_READ, 0, 0, size) as usize
    };
    kept.store(at, Ordering::Relaxed);
    at
}

/// The host showed the interface panel within the last half second.
pub fn shown() -> bool {
    let now = now_ms();
    let at = block(now);
    if at == 0 {
        return false;
    }
    // SAFETY: inside the mapped block, which lives for the process.
    unsafe {
        if core::ptr::read_volatile(at as *const u32) != MAGIC {
            return false;
        }
        let shown = (*((at + 48) as *const AtomicU64)).load(Ordering::Relaxed);
        shown != 0 && now.saturating_sub(shown) < 500
    }
}

const VIEW_MAGIC: u32 = u32::from_le_bytes(*b"VRV1");
const VIEW_SIZE: usize = 24;

static VIEW_AT: AtomicUsize = AtomicUsize::new(0);
static VIEW_TRIED_MS: AtomicU64 = AtomicU64::new(0);

/// (0.2.3) The headset shows the flat screen now (pause menu, map, scenes, VR off), so the
/// interface has to be as big as the game draws it. The host (0.5.31) says so in
/// `Local\VivrView1`: magic "VRV1", version, around the head (0/1), 0, and GetTickCount64 of the
/// last headset frame (u64 at 16). False without that block or with an old stamp.
pub fn flat() -> bool {
    let now = now_ms();
    let at = open(
        now,
        &VIEW_AT,
        &VIEW_TRIED_MS,
        b"Local\\VivrView1",
        VIEW_SIZE,
    );
    if at == 0 {
        return false;
    }
    // SAFETY: inside the mapped block, which lives for the process.
    unsafe {
        if core::ptr::read_volatile(at as *const u32) != VIEW_MAGIC {
            return false;
        }
        let stamp = (*((at + 16) as *const AtomicU64)).load(Ordering::Acquire);
        let around = core::ptr::read_volatile((at + 8) as *const u32);
        around == 0 && stamp != 0 && now.saturating_sub(stamp) < 1000
    }
}
