//! Spy on the native calls the game makes into its HUD movies' ActionScript (diagnostic, 0.1.3).
//!
//! The game puts the root of its main HUD movie back to x 0, y 0, scale 1 several times a
//! second, which undoes the mod's placement for a frame or more (a visible blink). To learn who
//! does it, the two vtable slots of the AS3 root class that the game calls from native code,
//! `Invoke(root, path, out, args, n)` and `SetVariable(root, path, value, 1)`, are pointed at
//! wrappers that note the call (which root, which path, the first number argument) and then run
//! the original. All roots share the class's vtable, so every movie is seen. The notes are kept in
//! a small table and written to the log by the mod's timer (never from the game's threads).
//!
//! The slots are put back on `uninstall` (switch-off and unload): the wrappers live in this DLL.

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Vtable slots (byte offsets) of the AS3 root, from VIper's layout.
const VT_INVOKE: usize = 456;
const VT_SET_VARIABLE: usize = 392;

const MAX_ENTRIES: usize = 96;
const PATH_LEN: usize = 48;
const RECENT: usize = 24;

#[derive(Clone, Copy)]
pub struct Entry {
    pub root: usize,
    pub set: bool,
    pub path: [u8; PATH_LEN],
    pub count: u32,
    pub window: u32,
    /// The first argument's GFx type and, if a number, its value.
    pub arg_type: u32,
    pub arg_num: f64,
    pub n_args: u32,
}

#[derive(Clone, Copy)]
pub struct Recent {
    pub entry: u16,
    pub us: u64,
}

struct Table {
    entries: [Entry; MAX_ENTRIES],
    len: usize,
    dropped: u32,
    recent: [Recent; RECENT],
    recent_at: usize,
}

const EMPTY: Entry = Entry {
    root: 0,
    set: false,
    path: [0; PATH_LEN],
    count: 0,
    window: 0,
    arg_type: 0,
    arg_num: 0.0,
    n_args: 0,
};

static LOCK: AtomicBool = AtomicBool::new(false);
static mut TABLE: Table = Table {
    entries: [EMPTY; MAX_ENTRIES],
    len: 0,
    dropped: 0,
    recent: [Recent {
        entry: u16::MAX,
        us: 0,
    }; RECENT],
    recent_at: 0,
};

static ORIG_INVOKE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SET: AtomicUsize = AtomicUsize::new(0);
/// The vtable whose slots were changed (0 = none).
static VTABLE: AtomicUsize = AtomicUsize::new(0);

fn locked<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    // SAFETY: the spin lock above gives exclusive access.
    let r = f(unsafe { &mut *core::ptr::addr_of_mut!(TABLE) });
    LOCK.store(false, Ordering::Release);
    r
}

fn now_us() -> u64 {
    viper_rt::sys::now_us()
}

unsafe fn note(root: usize, set: bool, path: *const u8, arg: *const u8, n: u32) {
    if path.is_null() {
        return;
    }
    let mut buf = [0u8; PATH_LEN];
    let mut i = 0;
    while i < PATH_LEN - 1 {
        let c = *path.add(i);
        if c == 0 {
            break;
        }
        buf[i] = c;
        i += 1;
    }
    let (arg_type, arg_num) = if !arg.is_null() && n > 0 {
        let t = core::ptr::read_unaligned(arg.add(24) as *const u32) & 0x3F;
        let v = if t == 5 {
            core::ptr::read_unaligned(arg.add(32) as *const f64)
        } else if t == 3 {
            core::ptr::read_unaligned(arg.add(32) as *const i32) as f64
        } else {
            0.0
        };
        (t, v)
    } else {
        (0, 0.0)
    };
    let us = now_us();
    locked(|t| {
        let found = t.entries[..t.len]
            .iter()
            .position(|e| e.root == root && e.set == set && e.path == buf);
        let idx = match found {
            Some(i) => i,
            None if t.len < MAX_ENTRIES => {
                t.entries[t.len] = Entry {
                    root,
                    set,
                    path: buf,
                    ..EMPTY
                };
                t.len += 1;
                t.len - 1
            }
            None => {
                t.dropped += 1;
                return;
            }
        };
        let e = &mut t.entries[idx];
        e.count += 1;
        e.window += 1;
        e.arg_type = arg_type;
        e.arg_num = arg_num;
        e.n_args = n;
        let at = t.recent_at % RECENT;
        t.recent[at] = Recent {
            entry: idx as u16,
            us,
        };
        t.recent_at += 1;
    });
}

extern "C" fn invoke_hook(
    root: usize,
    path: *const u8,
    out: *mut c_void,
    args: *const u8,
    n: u32,
) -> bool {
    // SAFETY: the game's own arguments; read only.
    unsafe { note(root, false, path, args, n) };
    let f: extern "C" fn(usize, *const u8, *mut c_void, *const u8, u32) -> bool =
        unsafe { core::mem::transmute(ORIG_INVOKE.load(Ordering::Relaxed)) };
    f(root, path, out, args, n)
}

extern "C" fn set_hook(root: usize, path: *const u8, value: *const u8, n: u32) -> bool {
    // SAFETY: as above.
    unsafe { note(root, true, path, value, n.max(1)) };
    let f: extern "C" fn(usize, *const u8, *const u8, u32) -> bool =
        unsafe { core::mem::transmute(ORIG_SET.load(Ordering::Relaxed)) };
    f(root, path, value, n)
}

type VirtualProtect = unsafe extern "system" fn(*mut c_void, usize, u32, *mut u32) -> i32;

unsafe fn write_slot(at: usize, value: usize) -> bool {
    let Some(vp) = viper_rt::win32::resolve_proc("kernel32.dll", "VirtualProtect") else {
        return false;
    };
    let vp: VirtualProtect = core::mem::transmute(vp);
    let mut old = 0u32;
    if vp(at as *mut c_void, 8, 0x04, &mut old) == 0 {
        return false;
    }
    core::ptr::write_volatile(at as *mut usize, value);
    let mut back = 0u32;
    vp(at as *mut c_void, 8, old, &mut back);
    true
}

/// Points the root class's two slots at the wrappers. `root` is a live AS3 root.
pub fn install(root: usize) -> Result<(), &'static str> {
    if VTABLE.load(Ordering::Acquire) != 0 {
        return Ok(());
    }
    if root == 0 {
        return Err("no root");
    }
    // SAFETY: a live object; its first field is its vtable.
    unsafe {
        let vt = core::ptr::read_unaligned(root as *const usize);
        if vt < 0x10000 {
            return Err("no vtable");
        }
        let inv = core::ptr::read_unaligned((vt + VT_INVOKE) as *const usize);
        let set = core::ptr::read_unaligned((vt + VT_SET_VARIABLE) as *const usize);
        if inv == invoke_hook as *const () as usize || set == set_hook as *const () as usize {
            return Err("already ours (an older copy?)");
        }
        ORIG_INVOKE.store(inv, Ordering::Relaxed);
        ORIG_SET.store(set, Ordering::Relaxed);
        if !write_slot(vt + VT_INVOKE, invoke_hook as *const () as usize) {
            return Err("VirtualProtect failed");
        }
        if !write_slot(vt + VT_SET_VARIABLE, set_hook as *const () as usize) {
            write_slot(vt + VT_INVOKE, inv);
            return Err("VirtualProtect failed");
        }
        VTABLE.store(vt, Ordering::Release);
    }
    Ok(())
}

/// Puts the original slots back.
pub fn uninstall() {
    let vt = VTABLE.swap(0, Ordering::AcqRel);
    if vt == 0 {
        return;
    }
    // SAFETY: the slots we changed, back to what they were.
    unsafe {
        write_slot(vt + VT_INVOKE, ORIG_INVOKE.load(Ordering::Relaxed));
        write_slot(vt + VT_SET_VARIABLE, ORIG_SET.load(Ordering::Relaxed));
    }
}

pub fn installed() -> bool {
    VTABLE.load(Ordering::Acquire) != 0
}

fn path_str(p: &[u8; PATH_LEN]) -> String {
    let end = p.iter().position(|&c| c == 0).unwrap_or(PATH_LEN);
    String::from_utf8_lossy(&p[..end]).into_owned()
}

/// One line per call kind seen since the last report (`name_of` names a root), then forgets the
/// window counts.
pub fn report(name_of: &dyn Fn(usize) -> String) -> Vec<String> {
    locked(|t| {
        let mut out = Vec::new();
        for e in t.entries[..t.len].iter_mut() {
            if e.window == 0 {
                continue;
            }
            out.push(alloc::format!(
                "{} {} \"{}\" x{} (total {}) n {} first arg type {} {:.3}",
                name_of(e.root),
                if e.set { "SET" } else { "INVOKE" },
                path_str(&e.path),
                e.window,
                e.count,
                e.n_args,
                e.arg_type,
                e.arg_num
            ));
            e.window = 0;
        }
        if t.dropped > 0 {
            out.push(alloc::format!("{} calls not noted (table full)", t.dropped));
        }
        out
    })
}

/// The last calls, oldest first, as "ms-ago name KIND path".
pub fn recent(name_of: &dyn Fn(usize) -> String, n: usize) -> String {
    let now = now_us();
    locked(|t| {
        let mut s = String::new();
        let total = t.recent_at.min(RECENT);
        for k in (0..total.min(n)).rev() {
            let at = (t.recent_at - 1 - k) % RECENT;
            let r = t.recent[at];
            if r.entry as usize >= t.len {
                continue;
            }
            let e = &t.entries[r.entry as usize];
            s.push_str(&alloc::format!(
                " | -{}ms {} {} {}",
                now.saturating_sub(r.us) / 1000,
                name_of(e.root),
                if e.set { "SET" } else { "INV" },
                path_str(&e.path)
            ));
        }
        s
    })
}
