//! Whether a place of the game's memory can be read or written, cheaply (0.9.154).
//!
//! The question was put to Windows with `VirtualQuery`, which also works out how long the region
//! is, page by page: with the game's big regions (27 GB committed) that is slow, and it was asked
//! many times a frame on the game's own threads. Reading: one byte is copied with
//! `ReadProcessMemory`, which only looks at that page. Writing: `VirtualQuery` still, but a page
//! found good is taken as good for [`KEEP_US`].

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// The setting `fast_checks` (default on); off: as before.
static FAST: AtomicBool = AtomicBool::new(true);
/// The setting `checks_ab` (tests): changes [`FAST`] at every report.
static AB: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicU64 = AtomicU64::new(0);
static SPENT_US: AtomicU64 = AtomicU64::new(0);
static REPORT_US: AtomicU64 = AtomicU64::new(0);
const EVERY_US: u64 = 15_000_000;

/// Pages found writable: the page's number and when (one word each), by the page's low bits.
const SLOTS: usize = 256;
static PAGES: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
const KEEP_US: u64 = 2_000_000;

pub fn configure(fast: bool, ab: bool) {
    FAST.store(fast, Ordering::Relaxed);
    AB.store(ab, Ordering::Relaxed);
}

/// Whether the first and the last of `len` bytes at `addr` can be read.
pub fn readable(addr: usize, len: usize) -> bool {
    timed(|| {
        let last = addr + len.max(1) - 1;
        if FAST.load(Ordering::Relaxed) {
            if let Some(a) = peek(addr) {
                return a && (last >> 12 == addr >> 12 || peek(last) == Some(true));
            }
        }
        [addr, last]
            .iter()
            .all(|&a| viper_rt::sys::query(a).is_some_and(|r| r.readable()))
    })
}

/// Whether the first and the last of `len` bytes at `addr` can be read and written.
pub fn writable(addr: usize, len: usize) -> bool {
    timed(|| {
        let last = addr + len.max(1) - 1;
        page_writable(addr) && (last >> 12 == addr >> 12 || page_writable(last))
    })
}

fn page_writable(addr: usize) -> bool {
    let fast = FAST.load(Ordering::Relaxed);
    let page = (addr >> 12) as u64;
    let slot = &PAGES[page as usize % SLOTS];
    // 36 bits of the page's number (all a user address has), 28 of the time in 1/64 s.
    let now = viper_rt::sys::now_us() / 15_625 & 0xFFF_FFFF;
    if fast {
        let v = slot.load(Ordering::Relaxed);
        if v >> 28 == page && now.wrapping_sub(v & 0xFFF_FFFF) & 0xFFF_FFFF < KEEP_US / 15_625 {
            return true;
        }
    }
    let ok = viper_rt::sys::query(addr).is_some_and(|r| r.readable() && r.writable());
    if ok && fast {
        slot.store(page << 28 | now, Ordering::Relaxed);
    }
    ok
}

type Rpm = unsafe extern "system" fn(*mut c_void, usize, *mut u8, usize, *mut usize) -> i32;
static RPM: AtomicUsize = AtomicUsize::new(0);

/// Whether the byte at `addr` can be read; `None` without the export.
fn peek(addr: usize) -> Option<bool> {
    let mut p = RPM.load(Ordering::Relaxed);
    if p == 0 {
        p = crate::pose::kernel_proc("ReadProcessMemory")? as usize;
        RPM.store(p, Ordering::Relaxed);
    }
    let (mut byte, mut got) = (0u8, 0usize);
    // SAFETY: the documented signature; -1 is this process; one byte into one of our own.
    let ok = unsafe {
        core::mem::transmute::<usize, Rpm>(p)(-1isize as *mut c_void, addr, &mut byte, 1, &mut got)
    };
    Some(ok != 0 && got == 1)
}

fn timed(f: impl FnOnce() -> bool) -> bool {
    let t = viper_rt::sys::now_us();
    let r = f();
    CALLS.fetch_add(1, Ordering::Relaxed);
    SPENT_US.fetch_add(viper_rt::sys::now_us().saturating_sub(t), Ordering::Relaxed);
    r
}

/// Once a hook call: what the checks took, every [`EVERY_US`].
pub fn report(now_us: u64) {
    let at = REPORT_US.load(Ordering::Relaxed);
    if now_us.saturating_sub(at) < EVERY_US
        || REPORT_US
            .compare_exchange(at, now_us, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    let (n, us) = (
        CALLS.swap(0, Ordering::Relaxed),
        SPENT_US.swap(0, Ordering::Relaxed),
    );
    let fast = FAST.load(Ordering::Relaxed);
    if at != 0 && n > 0 {
        let s = (now_us - at) as f32 / 1e6;
        viper::log!(
            "vr checks ({}): {:.0} a second, {:.1} ms of every second, {:.1} us each",
            if fast { "fast" } else { "as before" },
            n as f32 / s,
            us as f32 / 1000.0 / s,
            us as f32 / n as f32
        );
    }
    if AB.load(Ordering::Relaxed) {
        FAST.store(!fast, Ordering::Relaxed);
    }
}
