//! An experiment (Ctrl+Num/): who writes and who reads one of the player's bones? While on, every
//! other thread of the process has a hardware data breakpoint (debug registers 0 and 1) on the
//! right upper arm's rotation in the skeleton's bone buffer, and a vectored exception handler
//! counts the instructions that wrote it (Dr0, writes) and that read or wrote it (Dr1). The
//! instructions are logged as game RVAs, to find the code that animates the bones (the arm must
//! be written after it, the hook calls come before it: see [`crate::head::ArmTest`]).
//!
//! Each thread stops trapping after [`MAX_HITS`] hits, so a thread that reads the bone all the
//! time cannot slow the game down for long. Threads started after the watch was set are not
//! watched; the thread that sets it (VIper's home thread) neither.
//!
//! Turning the watch off must leave no thread with a breakpoint and nobody to answer it: 0.9.6
//! closed the game that way (an unhandled single-step exception). Two ways a thread kept one:
//! the thread that turns the watch off was skipped, and under larp it is often another thread
//! than the one that turned it on; and a thread stopped inside the handler gets its debug
//! registers back from the handler's copy when it goes on. So now: turning off clears every
//! thread, the calling one too, twice a moment apart; the handler stays in until the mod is
//! unloaded ([`unload`]); and while no watch is on, the handler takes the breakpoints off any
//! thread that still traps.

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const SLOTS: usize = 48;
const MAX_HITS: u32 = 4000;
const EXCEPTION_SINGLE_STEP: u32 = 0x8000_0004;
const CONTINUE_EXECUTION: i32 = -1;
const CONTINUE_SEARCH: i32 = 0;
const CONTEXT_DEBUG_REGISTERS: u32 = 0x0010_0010;
const TH32CS_SNAPTHREAD: u32 = 4;
const THREAD_ACCESS: u32 = 0x0002 | 0x0008 | 0x0010; // suspend/resume, get, set context
                                                     // CONTEXT (x64) offsets.
const CTX_FLAGS: usize = 0x30;
const CTX_DR0: usize = 0x48;
const CTX_DR1: usize = 0x50;
const CTX_DR6: usize = 0x68;
const CTX_DR7: usize = 0x70;
const CTX_RIP: usize = 0xF8;
const CTX_RSP: usize = 0x98;

/// The value filter (0.9.25, the sleeve): while on, a write that leaves a float within 0.01 of
/// [`WANT`] at [`WANT_AT`] counts as kind 2, and the first game addresses on the writer's stack
/// as kind 3 (its callers, roughly). Off: zero.
static WANT_AT: AtomicUsize = AtomicUsize::new(0);
static WANT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static GAME_LO: AtomicUsize = AtomicUsize::new(0);
static GAME_HI: AtomicUsize = AtomicUsize::new(0);
/// How near the three floats must be to [`WANT`] (0.9.36: a wider band follows a turn that
/// breathes; with a wide band the other writes are kept too, as plain writes).
static TOL: AtomicU32 = AtomicU32::new(0);
/// Writes of the wanted value (for the log).
static WANTED: AtomicU32 = AtomicU32::new(0);
/// Accesses in filter mode while the arm was not there (other users of the memory).
static OTHER: AtomicU32 = AtomicU32::new(0);

/// Sets the value filter for the next [`set`] (`None`: off). `game`: the game image's range.
/// `at`: where the three floats start (x); all three must match (0.9.30: one float matched
/// too many unrelated writes, e.g. pushes on a worker's stack).
pub fn want(at_value: Option<(usize, [f32; 3])>, game: (usize, usize)) {
    want_within(at_value, game, 0.003);
}

/// As [`want`], with the band given (0.9.36). A band over 0.01 is for memory that holds one
/// thing all the time (not per-frame scratch): there the writes of other values are kept too.
pub fn want_within(at_value: Option<(usize, [f32; 3])>, game: (usize, usize), tol: f32) {
    TOL.store(tol.to_bits(), Ordering::Relaxed);
    GAME_LO.store(game.0, Ordering::Relaxed);
    GAME_HI.store(game.1, Ordering::Relaxed);
    match at_value {
        Some((at, v)) => {
            for (w, x) in WANT.iter().zip(v) {
                w.store(x.to_bits(), Ordering::Relaxed);
            }
            WANT_AT.store(at, Ordering::Release);
        }
        None => WANT_AT.store(0, Ordering::Release),
    }
}

/// How many writes left the wanted value.
pub fn wanted() -> u32 {
    WANTED.load(Ordering::Relaxed)
}

/// Instruction addresses (with the kind in the low bit of the key's slot) and their counts.
static KEYS: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static COUNTS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static KINDS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static HITS: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);
static HANDLER: AtomicUsize = AtomicUsize::new(0);
/// A watch is on (1) or not (0): with none on, a thread that traps is disarmed by the handler.
static ARMED: AtomicU32 = AtomicU32::new(0);
/// Threads the handler disarmed after the watch went off (for the log).
static HEALED: AtomicU32 = AtomicU32::new(0);

#[repr(C, align(16))]
struct Context([u8; 1232]);

#[repr(C)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    thread: u32,
    process: u32,
    base_pri: i32,
    delta_pri: i32,
    flags: u32,
}

#[repr(C)]
struct ExceptionPointers {
    record: *const u32,
    context: *mut u8,
}

fn proc(name: &str) -> Option<*const c_void> {
    // SAFETY: resolving an export by name.
    unsafe {
        viper::host::resolve_proc("kernel32.dll", name)
            .or_else(|| viper::host::resolve_proc("kernelbase.dll", name))
    }
}

fn note(rip: usize, kind: u32) {
    HITS.fetch_add(1, Ordering::Relaxed);
    let key = rip.wrapping_mul(8) | kind as usize;
    for i in 0..SLOTS {
        let k = KEYS[i].load(Ordering::Relaxed);
        let mine = k == key
            || (k == 0
                && match KEYS[i].compare_exchange(0, key, Ordering::AcqRel, Ordering::Relaxed) {
                    Ok(_) => {
                        KINDS[i].store(kind, Ordering::Relaxed);
                        true
                    }
                    Err(actual) => actual == key,
                });
        if mine {
            COUNTS[i].fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
    LOST.fetch_add(1, Ordering::Relaxed);
}

/// This thread's stack base (the TEB's StackBase, gs:[8]); 0 off Windows x64.
#[inline(always)]
pub(crate) fn stack_base() -> usize {
    #[cfg(all(target_arch = "x86_64", target_os = "windows"))]
    {
        let v: usize;
        // SAFETY: reads the current thread's TEB field.
        unsafe {
            core::arch::asm!("mov {}, gs:[8]", out(reg) v, options(nostack, readonly, preserves_flags))
        };
        v
    }
    #[cfg(not(all(target_arch = "x86_64", target_os = "windows")))]
    {
        0
    }
}

unsafe extern "system" fn handler(info: *mut ExceptionPointers) -> i32 {
    let rec = (*info).record;
    if rec.is_null() || *rec != EXCEPTION_SINGLE_STEP {
        return CONTINUE_SEARCH;
    }
    let ctx = (*info).context;
    let dr6 = (ctx.add(CTX_DR6) as *mut u64).read_unaligned();
    if dr6 & 3 == 0 {
        return CONTINUE_SEARCH;
    }
    (ctx.add(CTX_DR6) as *mut u64).write_unaligned(dr6 & !0xF);
    if ARMED.load(Ordering::Acquire) == 0 {
        // No watch is on: this thread kept its breakpoints. Off with them, and on it goes.
        let dr7 = (ctx.add(CTX_DR7) as *mut u64).read_unaligned();
        (ctx.add(CTX_DR7) as *mut u64).write_unaligned(dr7 & !0xF);
        HEALED.fetch_add(1, Ordering::Relaxed);
        return CONTINUE_EXECUTION;
    }
    // (The trap comes after the instruction: this is the address of the one that follows it.)
    let rip = (ctx.add(CTX_RIP) as *const u64).read_unaligned() as usize;
    // Dr0 is write-only, Dr1 read-or-write: a write hits both.
    let want_at = WANT_AT.load(Ordering::Acquire);
    if want_at != 0 {
        // Filter mode (the arm watch): only accesses while the game's arm is there are kept;
        // the rest is the per-frame memory's other users, counted and dropped.
        let p = want_at as *const f32;
        let tol = f32::from_bits(TOL.load(Ordering::Relaxed));
        let same = (0..3).all(|i| {
            let v = p.add(i).read_volatile();
            (v - f32::from_bits(WANT[i].load(Ordering::Relaxed))).abs() < tol
        });
        if same {
            let write = dr6 & 1 != 0;
            if write {
                WANTED.fetch_add(1, Ordering::Relaxed);
            }
            note(rip, if write { 2 } else { 4 });
            let (lo, hi) = (
                GAME_LO.load(Ordering::Relaxed),
                GAME_HI.load(Ordering::Relaxed),
            );
            let rsp = (ctx.add(CTX_RSP) as *const u64).read_unaligned() as usize;
            // The handler runs on the trapping thread: its stack ends at the TEB's StackBase
            // (gs:[8]); never read past it (0.9.27 read 48 words blindly and the game closed).
            let top = stack_base();
            let mut found = 0;
            for i in 0..48 {
                let at = rsp + i * 8;
                if top == 0 || at + 8 > top {
                    break;
                }
                let q = (at as *const usize).read_volatile();
                if q > lo && q < hi {
                    note(q, if write { 3 } else { 5 });
                    found += 1;
                    if found == 3 {
                        break;
                    }
                }
            }
        } else {
            let others = OTHER.fetch_add(1, Ordering::Relaxed);
            if tol > 0.01 && others < 2000 {
                note(rip, 1);
            }
        }
        // Keep the trap rate bounded (an exception storm is what other software watching
        // exceptions, e.g. an antivirus, may not survive): past the cap this thread stops.
        if HITS.load(Ordering::Relaxed) + OTHER.load(Ordering::Relaxed) > MAX_HITS * 8 {
            let dr7 = (ctx.add(CTX_DR7) as *mut u64).read_unaligned();
            (ctx.add(CTX_DR7) as *mut u64).write_unaligned(dr7 & !0xF);
        }
        return CONTINUE_EXECUTION;
    }
    note(rip, if dr6 & 1 != 0 { 1 } else { 0 });
    if HITS.load(Ordering::Relaxed) > MAX_HITS * 8 {
        // Enough: this thread stops trapping.
        let dr7 = (ctx.add(CTX_DR7) as *mut u64).read_unaligned();
        (ctx.add(CTX_DR7) as *mut u64).write_unaligned(dr7 & !0xF);
    }
    CONTINUE_EXECUTION
}

/// Sets the breakpoints on every other thread (`Some(addr)`), or clears them on every thread,
/// this one too (`None`). Returns how many threads were changed.
///
/// # Safety
/// Suspends and changes the threads of this process for a moment.
pub unsafe fn set(addr: Option<usize>) -> Result<u32, String> {
    if addr.is_none() {
        // From here on the handler disarms whatever still traps.
        ARMED.store(0, Ordering::Release);
        if HANDLER.load(Ordering::Acquire) == 0 {
            return Ok(0);
        }
        let first = pass(None)?;
        // A thread that was inside the handler has its breakpoints back by now: once more.
        if let Some(sleep) = proc("Sleep") {
            let sleep: unsafe extern "system" fn(u32) = core::mem::transmute(sleep);
            sleep(3);
        }
        return pass(None).map(|second| first.max(second));
    }
    for i in 0..SLOTS {
        KEYS[i].store(0, Ordering::Relaxed);
        COUNTS[i].store(0, Ordering::Relaxed);
    }
    HITS.store(0, Ordering::Relaxed);
    LOST.store(0, Ordering::Relaxed);
    WANTED.store(0, Ordering::Relaxed);
    OTHER.store(0, Ordering::Relaxed);
    if HANDLER.load(Ordering::Acquire) == 0 {
        type AddVeh = unsafe extern "system" fn(
            u32,
            unsafe extern "system" fn(*mut ExceptionPointers) -> i32,
        ) -> *mut c_void;
        let add: AddVeh = core::mem::transmute(
            proc("AddVectoredExceptionHandler").ok_or("AddVectoredExceptionHandler not found")?,
        );
        let h = add(1, handler);
        if h.is_null() {
            return Err("AddVectoredExceptionHandler failed".into());
        }
        HANDLER.store(h as usize, Ordering::Release);
    }
    ARMED.store(1, Ordering::Release);
    pass(addr)
}

/// Moves the breakpoints of a watch that is on to `addr`, keeping what was caught so far.
///
/// # Safety
/// As [`set`].
#[allow(dead_code)]
pub unsafe fn move_to(addr: usize) -> Result<u32, String> {
    if ARMED.load(Ordering::Acquire) == 0 {
        return Err("no watch on".into());
    }
    pass(Some(addr))
}

/// On unload: the watch off on every thread, then the handler out (its code goes away with this
/// copy of the mod). Returns a note for the log when there was something to undo.
///
/// # Safety
/// As [`set`].
pub unsafe fn unload() -> Option<String> {
    if HANDLER.load(Ordering::Acquire) == 0 {
        return None;
    }
    let r = set(None);
    let h = HANDLER.swap(0, Ordering::AcqRel);
    if h != 0 {
        if let Some(remove) = proc("RemoveVectoredExceptionHandler") {
            let remove: unsafe extern "system" fn(*mut c_void) -> u32 =
                core::mem::transmute(remove);
            remove(h as *mut c_void);
        }
    }
    Some(format!(
        "watch cleared on unload ({r:?} threads; {} disarmed by the handler)",
        HEALED.load(Ordering::Relaxed)
    ))
}

/// One walk over the process's threads: the breakpoints on (`Some`, every thread but this one)
/// or off (`None`, every thread; this one without suspending it).
unsafe fn pass(addr: Option<usize>) -> Result<u32, String> {
    type Snapshot = unsafe extern "system" fn(u32, u32) -> *mut c_void;
    type ThreadWalk = unsafe extern "system" fn(*mut c_void, *mut ThreadEntry) -> i32;
    type OpenThread = unsafe extern "system" fn(u32, i32, u32) -> *mut c_void;
    type Handle1 = unsafe extern "system" fn(*mut c_void) -> u32;
    type Ctx = unsafe extern "system" fn(*mut c_void, *mut Context) -> i32;
    type Close = unsafe extern "system" fn(*mut c_void) -> i32;
    type Id = unsafe extern "system" fn() -> u32;
    let need = |n: &str| proc(n).ok_or_else(|| format!("{n} not found"));
    let snapshot: Snapshot = core::mem::transmute(need("CreateToolhelp32Snapshot")?);
    let first: ThreadWalk = core::mem::transmute(need("Thread32First")?);
    let next: ThreadWalk = core::mem::transmute(need("Thread32Next")?);
    let open: OpenThread = core::mem::transmute(need("OpenThread")?);
    let suspend: Handle1 = core::mem::transmute(need("SuspendThread")?);
    let resume: Handle1 = core::mem::transmute(need("ResumeThread")?);
    let get: Ctx = core::mem::transmute(need("GetThreadContext")?);
    let put: Ctx = core::mem::transmute(need("SetThreadContext")?);
    let close: Close = core::mem::transmute(need("CloseHandle")?);
    let pid: Id = core::mem::transmute(need("GetCurrentProcessId")?);
    let tid: Id = core::mem::transmute(need("GetCurrentThreadId")?);

    let (me, process) = (tid(), pid());
    let snap = snapshot(TH32CS_SNAPTHREAD, 0);
    if snap.is_null() || snap as isize == -1 {
        return Err("no thread snapshot".into());
    }
    let mut e = ThreadEntry {
        size: core::mem::size_of::<ThreadEntry>() as u32,
        usage: 0,
        thread: 0,
        process: 0,
        base_pri: 0,
        delta_pri: 0,
        flags: 0,
    };
    let mut changed = 0u32;
    let mut ok = first(snap, &mut e);
    while ok != 0 {
        // This thread: never armed here, and cleared as it runs (it cannot wait for itself).
        let own = e.thread == me;
        if e.process == process && !(own && addr.is_some()) {
            let h = open(THREAD_ACCESS, 0, e.thread);
            if !h.is_null() {
                if own || suspend(h) != u32::MAX {
                    let mut c = Context([0; 1232]);
                    (c.0.as_mut_ptr().add(CTX_FLAGS) as *mut u32)
                        .write_unaligned(CONTEXT_DEBUG_REGISTERS);
                    if get(h, &mut c) != 0 {
                        let p = c.0.as_mut_ptr();
                        let mut dr7 = (p.add(CTX_DR7) as *const u64).read_unaligned();
                        // Slots 0 and 1: enable bits 0-3, conditions and lengths bits 16-23.
                        dr7 &= !(0xF | (0xFF << 16));
                        if let Some(a) = addr {
                            (p.add(CTX_DR0) as *mut u64).write_unaligned(a as u64);
                            (p.add(CTX_DR1) as *mut u64).write_unaligned(a as u64);
                            // Dr0: write, 4 bytes; Dr1: read or write, 4 bytes.
                            dr7 |= 1 | (0b01 << 16) | (0b11 << 18);
                            // Dr1 (reads too) only without the value filter: the handler reads
                            // the watched float itself, and with Dr1 on that read trapped again
                            // inside the handler (0.9.28 closed the game that way).
                            if WANT_AT.load(Ordering::Acquire) == 0 {
                                dr7 |= (1 << 2) | (0b11 << 20) | (0b11 << 22);
                            }
                        } else {
                            (p.add(CTX_DR0) as *mut u64).write_unaligned(0);
                            (p.add(CTX_DR1) as *mut u64).write_unaligned(0);
                        }
                        (p.add(CTX_DR7) as *mut u64).write_unaligned(dr7);
                        if put(h, &mut c) != 0 {
                            changed += 1;
                        }
                    }
                    if !own {
                        resume(h);
                    }
                }
                close(h);
            }
        }
        ok = next(snap, &mut e);
    }
    close(snap);
    Ok(changed)
}

/// What was caught, as game RVAs (or absolute addresses outside the game), most hits first.
pub fn report(game_base: usize) -> String {
    let mut rows: alloc::vec::Vec<(u32, usize, u32)> = (0..SLOTS)
        .filter_map(|i| {
            let k = KEYS[i].load(Ordering::Relaxed);
            (k != 0).then(|| {
                (
                    COUNTS[i].load(Ordering::Relaxed),
                    k / 8,
                    KINDS[i].load(Ordering::Relaxed),
                )
            })
        })
        .collect();
    rows.sort_by_key(|r| core::cmp::Reverse(r.0));
    let mut s = format!(
        "hits {} (other users {}; not kept {}; threads disarmed late {})",
        HITS.load(Ordering::Relaxed),
        OTHER.load(Ordering::Relaxed),
        LOST.load(Ordering::Relaxed),
        HEALED.load(Ordering::Relaxed)
    );
    for (n, rip, kind) in rows {
        let at = if rip >= game_base && rip < game_base + 0x1000_0000 {
            format!("game+{:#x}", rip - game_base)
        } else {
            module_of(rip).unwrap_or_else(|| format!("{rip:#x}"))
        };
        s.push_str(&format!(
            " | {} {} x{}",
            match kind {
                1 => "write",
                2 => "write-of-the-arm",
                3 => "  its-caller",
                4 => "read-of-the-arm",
                5 => "  reader's-caller",
                _ => "read",
            },
            at,
            n
        ));
    }
    s
}

type GetModuleHandleExW = unsafe extern "system" fn(u32, usize, *mut usize) -> i32;
type GetModuleFileNameW = unsafe extern "system" fn(usize, *mut u16, u32) -> u32;

/// "name.dll+0x.." for an address inside a loaded module other than the game (0.9.31: the
/// arm's busiest writer was outside the game image).
fn module_of(addr: usize) -> Option<String> {
    let get = proc("GetModuleHandleExW")?;
    let name = proc("GetModuleFileNameW")?;
    // SAFETY: both are kernel32 exports with these signatures; FROM_ADDRESS (4) |
    // UNCHANGED_REFCOUNT (2) takes no reference; the buffer is ours.
    unsafe {
        let get: GetModuleHandleExW = core::mem::transmute(get);
        let name: GetModuleFileNameW = core::mem::transmute(name);
        let mut module = 0usize;
        if get(6, addr, &mut module) == 0 || module == 0 {
            return None;
        }
        let mut buf = [0u16; 260];
        let n = name(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let full = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        let short = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        Some(format!("{}+{:#x}", short, addr - module))
    }
}
