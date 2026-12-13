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
    let at = AT.load(Ordering::Relaxed);
    if at != 0 {
        return at;
    }
    // The block appears when larp (or the host) makes it: looked for every 2 s.
    if now.saturating_sub(TRIED_MS.load(Ordering::Relaxed)) < 2000 {
        return 0;
    }
    TRIED_MS.store(now, Ordering::Relaxed);
    // SAFETY: lookups of the system's functions.
    let (Some(open), Some(map)) = (
        unsafe { viper_rt::win32::resolve_proc("kernel32.dll", "OpenFileMappingW") },
        unsafe { viper_rt::win32::resolve_proc("kernel32.dll", "MapViewOfFile") },
    ) else {
        return 0;
    };
    let name: [u16; 15] = {
        let mut n = [0u16; 15];
        for (i, b) in b"Local\\LarpVrUi".iter().enumerate() {
            n[i] = u16::from(*b);
        }
        n
    };
    // SAFETY: the system's functions; the view is kept for the life of the process.
    let at = unsafe {
        let open: OpenFileMappingW = core::mem::transmute(open);
        let map: MapViewOfFile = core::mem::transmute(map);
        let h = open(FILE_MAP_READ, 0, name.as_ptr());
        if h.is_null() {
            return 0;
        }
        map(h, FILE_MAP_READ, 0, 0, SIZE) as usize
    };
    AT.store(at, Ordering::Relaxed);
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
