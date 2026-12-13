//! The game's own first-person view, and where the game keeps that camera (0.9.56, research for
//! "use the game's first-person camera in VR").
//!
//! * **The view** ([`set_native`], Ctrl+Alt+F): the game picks its first-person camera when
//!   its "view mode" is 2. The mode is a u32 at +0x98 in the object an accessor of the game gives
//!   (image +0x5073C20, no arguments), read by the camera selector (image +0x8317A0); both found
//!   by larp (GPL-3, `larp-game` `hooks.rs` `FirstPerson`, build 1.0.2.1), which holds the mode at
//!   the selector's entry for its F7. Here the mode is held from this mod's hook calls instead
//!   (no detour: under larp the selector already carries larp's), and the value found is put
//!   back when it is switched off. The selector's first bytes are checked first: another build
//!   leaves it off.
//! * **The search** ([`start`], Ctrl+Alt+K, VR off, the game's first-person view on, the
//!   player still): a thread of its own reads every readable and writable region and looks for
//!   the drawn camera's place (three floats in a row, within 2 cm) and its forward axis (three
//!   floats in a row or 16 bytes apart, within 0.01), as the game reported them when the key was
//!   pressed. Each hit is told with its region, and the 256 bytes around the first ones are
//!   written to a file, to find the camera's own record (then, in a later version, the code that
//!   writes it, and the place to put the headset's pose).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use viper_rt::math::Vec3;
use viper_rt::sys::WidePath;

/// The camera selector (image offset) and its first bytes in build 1.0.2.1 (push r15, r14, rsi,
/// rdi, rbx).
const SELECT_RVA: usize = 0x83_17A0;
const SELECT_ENTRY: [u8; 7] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53];
/// The accessor of the object holding the view mode, and where the mode is in it.
const STATE_RVA: usize = 0x507_3C20;
const MODE_AT: usize = 0x98;
const FIRST_PERSON: u32 = 2;

static NATIVE: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(0);
/// 0 not checked, 1 this build has the selector, 2 it does not.
static BUILD: AtomicU32 = AtomicU32::new(0);
/// For the log: the mode as last seen (u32::MAX: unknown).
static SEEN: AtomicU32 = AtomicU32::new(u32::MAX);

/// Where the view mode is now, if this build has it.
fn mode_ptr() -> Option<*mut u32> {
    let base = viper_rt::hooks::game_base();
    if base == 0 {
        return None;
    }
    match BUILD.load(Ordering::Relaxed) {
        1 => {}
        2 => return None,
        _ => {
            let mut got = Vec::new();
            let ok = copy(base + SELECT_RVA, SELECT_ENTRY.len(), &mut got) == SELECT_ENTRY.len()
                && got[..] == SELECT_ENTRY[..];
            BUILD.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
            if !ok {
                return None;
            }
        }
    }
    // SAFETY: the game's own accessor with no arguments (larp calls it the same way), in build
    // 1.0.2.1, whose selector's bytes were just checked.
    let state =
        unsafe { core::mem::transmute::<usize, extern "C" fn() -> usize>(base + STATE_RVA)() };
    (state != 0).then_some((state + MODE_AT) as *mut u32)
}

/// The game's first-person view on or off (held from [`hold`]). Returns what happened.
pub fn set_native(on: bool) -> &'static str {
    if mode_ptr().is_none() {
        return "this game build is not 1.0.2.1 (the camera selector's bytes differ): left off";
    }
    NATIVE.store(on, Ordering::Release);
    if on {
        "the game's first-person view: ON"
    } else {
        "the game's first-person view: OFF (the game's mode put back)"
    }
}

pub fn native() -> bool {
    NATIVE.load(Ordering::Acquire)
}

/// From every hook call: holds the view mode at first person while on; puts the game's back once.
pub fn hold() {
    let on = NATIVE.load(Ordering::Acquire);
    if !on && !HELD.load(Ordering::Relaxed) {
        return;
    }
    let Some(p) = mode_ptr() else { return };
    // SAFETY: the game's live view mode (u32), as larp reads and writes it.
    let now = unsafe { p.read_unaligned() };
    SEEN.store(now, Ordering::Relaxed);
    if on {
        if now != FIRST_PERSON {
            if !HELD.swap(true, Ordering::Relaxed) {
                SAVED.store(now, Ordering::Relaxed);
            }
            // SAFETY: as above.
            unsafe { p.write_unaligned(FIRST_PERSON) };
        }
    } else if HELD.swap(false, Ordering::Relaxed) {
        // SAFETY: as above.
        unsafe { p.write_unaligned(SAVED.load(Ordering::Relaxed)) };
    }
}

/// The view mode as last seen, and the game's own one kept while held (for the log).
pub fn mode_note() -> String {
    let seen = SEEN.load(Ordering::Relaxed);
    format!(
        "view mode {} (game's own {}), held {}",
        if seen == u32::MAX {
            String::from("?")
        } else {
            format!("{seen}")
        },
        SAVED.load(Ordering::Relaxed),
        HELD.load(Ordering::Relaxed)
    )
}

// --- The search ------------------------------------------------------------------------------------

/// What the drawn camera was when the key was pressed.
#[derive(Clone, Copy)]
pub struct Want {
    pub at: Vec3,
    pub fwd: Vec3,
    pub fov: f32,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static REPORT: AtomicUsize = AtomicUsize::new(0);

const MAX_REGION: usize = 1 << 30;
const PIECE: usize = 1 << 20;
const MAX_HITS: usize = 400;
const MAX_TOLD: usize = 60;
const MAX_WINDOWS: usize = 24;
const WINDOW: usize = 0x100;
const AT_EPS: f32 = 0.02;
const FWD_EPS: f32 = 0.01;
pub const DIR: &str = "viper_vr_pruebas\\camara-nativa";

#[derive(Clone, Copy)]
struct Hit {
    at: usize,
    /// 0 place, 1 forward in a row, 2 forward 16 bytes apart.
    kind: u8,
    region: usize,
    region_len: usize,
}

type Rpm = unsafe extern "system" fn(*mut c_void, usize, *mut u8, usize, *mut usize) -> i32;
type Me = unsafe extern "system" fn() -> *mut c_void;

fn reader() -> Option<(Rpm, Me)> {
    let (Some(rpm), Some(me)) = (
        crate::pose::kernel_proc("ReadProcessMemory"),
        crate::pose::kernel_proc("GetCurrentProcess"),
    ) else {
        return None;
    };
    // SAFETY: the documented signatures.
    Some(unsafe {
        (
            core::mem::transmute::<_, Rpm>(rpm),
            core::mem::transmute::<_, Me>(me),
        )
    })
}

/// Copies `len` bytes at `at` (pages that cannot be read stay zero). Returns the bytes read.
/// Copies `len` bytes at `at` (unreadable pages left 0); the bytes read.
pub fn read_bytes(at: usize, len: usize, out: &mut Vec<u8>) -> usize {
    copy(at, len, out)
}

fn copy(at: usize, len: usize, out: &mut Vec<u8>) -> usize {
    out.clear();
    out.resize(len, 0);
    let Some((rpm, me)) = reader() else { return 0 };
    let mut got = 0usize;
    // SAFETY: our own buffer of `len` bytes; the OS checks the source.
    if unsafe { rpm(me(), at, out.as_mut_ptr(), len, &mut got) } != 0 && got == len {
        return len;
    }
    let (mut total, mut off) = (0usize, 0usize);
    while off < len {
        let n = (0x1000 - (at + off) % 0x1000).min(len - off);
        let mut g = 0usize;
        // SAFETY: as above, inside our buffer.
        if unsafe { rpm(me(), at + off, out.as_mut_ptr().add(off), n, &mut g) } != 0 {
            total += g;
        }
        off += n;
    }
    total
}

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// Starts the search (the report comes later through [`take_report`]).
pub fn start(w: Want) -> &'static str {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return "a search is already running";
    }
    let arg = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(w)) as *mut c_void;
    // SAFETY: `run` takes the box back and only reads memory the OS says is there.
    if unsafe { viper_rt::sys::spawn_thread(run, arg) } {
        "started (some seconds; keep the player still)"
    } else {
        // SAFETY: the thread did not start, so the box is still ours.
        drop(unsafe { alloc::boxed::Box::from_raw(arg as *mut Want) });
        RUNNING.store(false, Ordering::Release);
        "the thread did not start"
    }
}

pub fn take_report() -> Option<String> {
    let p = REPORT.swap(0, Ordering::AcqRel);
    // SAFETY: made by `run` with `Box::into_raw`.
    (p != 0).then(|| *unsafe { alloc::boxed::Box::from_raw(p as *mut String) })
}

unsafe extern "system" fn run(arg: *mut c_void) -> u32 {
    // SAFETY: made by `start` from a `Box<Want>`.
    let w = *unsafe { alloc::boxed::Box::from_raw(arg as *mut Want) };
    let t0 = viper_rt::sys::now_us();
    let mut hits: Vec<Hit> = Vec::with_capacity(MAX_HITS);
    let mut counts = [0u32; 3];
    let mut piece: Vec<u8> = Vec::with_capacity(PIECE + 64);
    let own_lo = hits.as_ptr() as usize;
    let own_hi = own_lo + MAX_HITS * core::mem::size_of::<Hit>();
    let (piece_lo, piece_hi) = (
        piece.as_ptr() as usize,
        piece.as_ptr() as usize + PIECE + 64,
    );
    let want_at = &w as *const Want as usize;
    let (mut regions, mut bytes) = (0u32, 0usize);
    let mut addr = 0x10000usize;
    while addr < 0x7FFF_FFFF_0000 {
        let Some(r) = viper_rt::sys::query(addr) else {
            break;
        };
        let next = r.base.saturating_add(r.size.max(0x1000));
        if next <= addr {
            break;
        }
        if r.readable() && r.writable() && !r.executable() && r.size <= MAX_REGION {
            regions += 1;
            bytes += r.size;
            let mut off = 0usize;
            while off < r.size {
                let len = (PIECE + 48).min(r.size - off);
                if copy(r.base + off, len, &mut piece) == 0 {
                    off += PIECE;
                    continue;
                }
                let f = |i: usize| -> f32 {
                    f32::from_le_bytes([piece[i], piece[i + 1], piece[i + 2], piece[i + 3]])
                };
                let mut i = 0usize;
                while i + 40 <= len && i < PIECE {
                    let x = f(i);
                    let here = r.base + off + i;
                    let mine = (here >= own_lo && here < own_hi)
                        || (here >= piece_lo && here < piece_hi)
                        || (here >= want_at.saturating_sub(4096) && here < want_at + 4096);
                    if !mine && x.is_finite() {
                        let mut found = None;
                        if near(x, w.at.x, AT_EPS)
                            && near(f(i + 4), w.at.y, AT_EPS)
                            && near(f(i + 8), w.at.z, AT_EPS)
                        {
                            found = Some(0u8);
                        } else if near(x, w.fwd.x, FWD_EPS) {
                            if near(f(i + 4), w.fwd.y, FWD_EPS) && near(f(i + 8), w.fwd.z, FWD_EPS)
                            {
                                found = Some(1);
                            } else if near(f(i + 16), w.fwd.y, FWD_EPS)
                                && near(f(i + 32), w.fwd.z, FWD_EPS)
                            {
                                found = Some(2);
                            }
                        }
                        if let Some(kind) = found {
                            counts[kind as usize] += 1;
                            if hits.len() < MAX_HITS {
                                hits.push(Hit {
                                    at: here,
                                    kind,
                                    region: r.base,
                                    region_len: r.size,
                                });
                            }
                        }
                    }
                    i += 4;
                }
                off += PIECE;
            }
        }
        addr = next;
    }
    let mut s = format!(
        "vr camfind: done in {} ms, {regions} regions, {} MB; camera at ({:.2}, {:.2}, {:.2}) forward ({:.3}, {:.3}, {:.3}) fov {:.1}; hits: place {}, forward in a row {}, forward 16 apart {}",
        (viper_rt::sys::now_us() - t0) / 1000,
        bytes >> 20,
        w.at.x,
        w.at.y,
        w.at.z,
        w.fwd.x,
        w.fwd.y,
        w.fwd.z,
        w.fov,
        counts[0],
        counts[1],
        counts[2]
    );
    // Places near a forward hit first: a camera record holds both.
    let close = |h: &Hit| {
        hits.iter()
            .any(|o| o.kind != h.kind && o.at.abs_diff(h.at) <= 0x80)
    };
    let mut order: Vec<usize> = (0..hits.len()).collect();
    order.sort_by_key(|&k| (!close(&hits[k]), hits[k].kind, hits[k].at));
    let names = ["place", "forward", "forward/16"];
    for &k in order.iter().take(MAX_TOLD) {
        let h = hits[k];
        s.push_str(&format!(
            "\nvr camfind: {} at 0x{:x} (region 0x{:x} +0x{:x}, {} KB){}",
            names[h.kind as usize],
            h.at,
            h.region,
            h.at - h.region,
            h.region_len >> 10,
            if close(&h) {
                " | place and forward together"
            } else {
                ""
            }
        ));
    }
    // The bytes round the first hits, as floats, in a file.
    let dir = WidePath::join(&[], DIR);
    if viper_rt::sys::create_dir(&dir) {
        let mut text = String::new();
        let mut data = Vec::new();
        for &k in order.iter().take(MAX_WINDOWS) {
            let h = hits[k];
            let from = (h.at - WINDOW / 2) & !0xF;
            if copy(from, WINDOW, &mut data) == 0 {
                continue;
            }
            text.push_str(&format!(
                "== {} at 0x{:x} (window from 0x{from:x})\n",
                names[h.kind as usize], h.at
            ));
            for row in 0..WINDOW / 16 {
                let b = row * 16;
                let v = |j: usize| {
                    f32::from_le_bytes([
                        data[b + j],
                        data[b + j + 1],
                        data[b + j + 2],
                        data[b + j + 3],
                    ])
                };
                let q = u64::from_le_bytes(data[b..b + 8].try_into().unwrap_or([0; 8]));
                text.push_str(&format!(
                    "0x{:x}: {:>12.4} {:>12.4} {:>12.4} {:>12.4}   0x{q:016x}\n",
                    from + b,
                    v(0),
                    v(4),
                    v(8),
                    v(12)
                ));
            }
        }
        let name = format!("\\camfind-{}.txt", t0 / 1000);
        let path = WidePath::join(&[dir.units()], &name);
        let ok = viper_rt::sys::write_file_atomic(&path, text.as_bytes());
        s.push_str(&format!(
            "\nvr camfind: windows {} {DIR}{name}",
            if ok { "written to" } else { "NOT written to" }
        ));
    }
    let p = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(s)) as usize;
    let old = REPORT.swap(p, Ordering::AcqRel);
    if old != 0 {
        // SAFETY: an untaken older report.
        drop(unsafe { alloc::boxed::Box::from_raw(old as *mut String) });
    }
    RUNNING.store(false, Ordering::Release);
    0
}
