//! The loader: runs VIper mods (`viper_vr.dll`, `viper_vr_hud.dll`...) without VIper.
//!
//! A VIper mod is a DLL with no imports and no entry point. VIper's patcher links it into a copy
//! of the game's executable (the `.victory` copy): it fills the mod's link block (`VIPER_LINK`:
//! the game's base, the game's import slots the mod borrows, where the hooked code continues, the
//! settings text) and makes the game's cheat-input handler call the mod's hook entry
//! (`viper_input_hook`) first. Everything else the mod does (natives, camera, peds...) is compiled
//! into the mod itself.
//!
//! Under larp, the game's executable is loaded as a real Windows module with `LoadLibraryExW`, and
//! larp has already loaded every DLL of its `mods` folders (this one and the mods). So this DLL
//! hooks larp's `LoadLibraryExW` import; when the module that comes back is the supported game
//! build (1.0.2.1) and was not patched by VIper (no `.viper` section), it does in memory what the
//! patcher does in the file, before larp starts the game:
//!
//! 1. checks the bytes of the cheat-input handler's prologue (and, as a note in the log, every other
//!    game address the VIper runtime uses);
//! 2. fills the link block of every VIper mod in this DLL's folder, chained in name order (the
//!    first mod's hook entry continues into the second's, the last into a trampoline that runs the
//!    handler's first instructions and jumps back into it), with its `<name>.toml` as settings;
//! 3. writes a `jmp` to a stub (within 2 GB of the game) over the handler's first 7 bytes.
//!
//! Without VIper's game table the runtime uses the 1.0.2.1 addresses: any other build is refused.
//! `VIPER_VR_LOADER=0` in the environment turns the loader off.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    VirtualAlloc, VirtualProtect, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
};
use windows::Win32::System::ProcessStatus::EnumProcessModules;
use windows::Win32::System::Threading::GetCurrentProcess;

use viper_layout::{
    game, link_offsets as lo, HookKind, ABI_VERSION, CONFIG_SIZE, HOOK_EXPORT, IMPORTS,
    IMPORT_COUNT, LINK_EXPORT, LINK_MAGIC,
};

use crate::log;

/// The game's import-address-table slot of each of VIper's [`IMPORTS`] in 1.0.2.1, read from the
/// executable's import directory (the loaded image no longer has its name tables intact).
const IAT_1_0_2_1: [(&str, &str, u32); 23] = [
    ("api-ms-win-crt-heap-l1-1-0.dll", "malloc", 0x067948f0),
    ("api-ms-win-crt-heap-l1-1-0.dll", "free", 0x067948e8),
    ("api-ms-win-crt-heap-l1-1-0.dll", "realloc", 0x067948f8),
    ("api-ms-win-crt-runtime-l1-1-0.dll", "abort", 0x06794548),
    ("VCRUNTIME140.dll", "memcpy", 0x06794358),
    ("VCRUNTIME140.dll", "memmove", 0x06794360),
    ("VCRUNTIME140.dll", "memset", 0x06794368),
    ("VCRUNTIME140.dll", "memcmp", 0x06794350),
    ("VCRUNTIME140.dll", "__CxxFrameHandler3", 0x067942e8),
    (
        "api-ms-win-core-processthreads-l1-1-0.dll",
        "CreateThread",
        0x067934a0,
    ),
    (
        "api-ms-win-core-processthreads-l1-1-0.dll",
        "GetCurrentThreadId",
        0x067934b8,
    ),
    ("api-ms-win-core-synch-l1-2-0.dll", "Sleep", 0x06793b98),
    (
        "api-ms-win-core-synch-l1-1-0.dll",
        "AcquireSRWLockExclusive",
        0x06793aa8,
    ),
    (
        "api-ms-win-core-synch-l1-1-0.dll",
        "ReleaseSRWLockExclusive",
        0x06793b00,
    ),
    (
        "api-ms-win-core-profile-l1-1-0.dll",
        "QueryPerformanceCounter",
        0x06793550,
    ),
    (
        "api-ms-win-core-profile-l1-1-0.dll",
        "QueryPerformanceFrequency",
        0x06793558,
    ),
    (
        "api-ms-win-core-debug-l1-1-0.dll",
        "OutputDebugStringA",
        0x06793be8,
    ),
    ("api-ms-win-core-file-l1-1-0.dll", "CreateFileW", 0x06793900),
    ("api-ms-win-core-file-l1-1-0.dll", "ReadFile", 0x06793970),
    ("api-ms-win-core-file-l1-1-0.dll", "WriteFile", 0x067939a0),
    (
        "api-ms-win-core-file-l1-1-0.dll",
        "FlushFileBuffers",
        0x06793930,
    ),
    (
        "api-ms-win-core-handle-l1-1-0.dll",
        "CloseHandle",
        0x067939e0,
    ),
    (
        "api-ms-win-core-libraryloader-l1-2-0.dll",
        "GetModuleFileNameW",
        0x06793518,
    ),
];

type LoadLibraryExW = unsafe extern "system" fn(PCWSTR, *mut c_void, u32) -> *mut c_void;

static ORIG_LOAD_LIBRARY_EX_W: AtomicUsize = AtomicUsize::new(0);
/// The game image was handled (linked, refused, or VIper's own copy): nothing more to do.
static DONE: AtomicBool = AtomicBool::new(false);

/// Whether the loader is on (`VIVR_LOADER=0`, or the old name `VIPER_VR_LOADER=0`, turns it off).
fn enabled() -> bool {
    let off =
        |k: &str| std::env::var(k).is_ok_and(|v| matches!(v.trim(), "0" | "no" | "off" | "false"));
    !(off("VIVR_LOADER") || off("VIPER_VR_LOADER"))
}

/// Called from `DllMain` (loader lock held): only patches an import and starts the fallback thread.
pub(crate) fn install() {
    if !enabled() {
        log!("loader: off (VIVR_LOADER=0)");
        return;
    }
    // SAFETY: the program's own image, mapped and bound before any mod DLL loads.
    match unsafe {
        crate::hooks::patch_import(
            "kernel32.dll",
            "LoadLibraryExW",
            hook_load_library_ex_w as *const () as usize,
        )
    } {
        Some(old) => {
            ORIG_LOAD_LIBRARY_EX_W.store(old, Ordering::SeqCst);
            log!("loader: waiting for the game's executable (import kernel32.dll!LoadLibraryExW of {})", crate::logger::exe_name());
            crate::patcher::install();
        }
        None => {
            log!("loader: {} does not import kernel32.dll!LoadLibraryExW: looking for the game among the loaded modules instead", crate::logger::exe_name());
            std::thread::spawn(poll_modules);
        }
    }
}

unsafe extern "system" fn hook_load_library_ex_w(
    name: PCWSTR,
    file: *mut c_void,
    flags: u32,
) -> *mut c_void {
    let orig: LoadLibraryExW = std::mem::transmute(ORIG_LOAD_LIBRARY_EX_W.load(Ordering::SeqCst));
    // (0.5.61) The runtime's patcher sees the game only once it is loaded, and nobody else touches
    // it (neither we nor, as it is this thread that would, the runtime) until the patcher is done.
    let mut load = None;
    if !DONE.load(Ordering::SeqCst) {
        crate::guarded("the look for the runtime's patcher", || {
            load = crate::patcher::load_begins();
        });
    }
    let module = orig(name, file, flags);
    // A load that failed has nothing to show (and no headers to read).
    let id = (!module.is_null())
        .then(|| pe_id(module as usize))
        .flatten();
    if let (Some(load), Some((stamp, size))) = (load, id) {
        let game = (stamp, size) == (game::TIMESTAMP, game::SIZE_OF_IMAGE);
        crate::guarded("the start of the game", || {
            if load.ends((module as usize, size), game) {
                crate::loadscreen::install(module as usize);
                crate::icons::install(module as usize);
            }
        });
    }
    if !module.is_null() && !DONE.load(Ordering::SeqCst) {
        check(module as usize);
    }
    module
}

/// Without the import hook: every 2 ms for ten minutes, the process's modules.
fn poll_modules() {
    for _ in 0..300_000 {
        if DONE.load(Ordering::SeqCst) {
            return;
        }
        let mut modules = vec![HMODULE::default(); 1024];
        let mut needed = 0u32;
        // SAFETY: a buffer of the size given.
        let ok = unsafe {
            EnumProcessModules(
                GetCurrentProcess(),
                modules.as_mut_ptr(),
                (modules.len() * size_of::<HMODULE>()) as u32,
                &mut needed,
            )
        };
        if ok.is_ok() {
            let n = (needed as usize / size_of::<HMODULE>()).min(modules.len());
            for m in &modules[..n] {
                check(m.0 as usize);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    log!("loader: the game's executable never showed up among the modules");
}

unsafe fn rd<T: Copy>(at: usize) -> T {
    std::ptr::read_unaligned(at as *const T)
}

/// `(timestamp, size of image)` of the PE image at `base`, if it is one.
fn pe_id(base: usize) -> Option<(u32, u32)> {
    // SAFETY: a module handle is the base of a mapped image (its headers readable).
    unsafe {
        if rd::<u16>(base) != 0x5A4D {
            return None;
        }
        let nt = base + rd::<u32>(base + 0x3C) as usize;
        if rd::<u32>(nt) != 0x4550 || rd::<u16>(nt + 24) != 0x20B {
            return None;
        }
        Some((rd::<u32>(nt + 8), rd::<u32>(nt + 24 + 56)))
    }
}

fn has_section(base: usize, name: &[u8; 8]) -> bool {
    // SAFETY: as `pe_id`; section headers follow the optional header.
    unsafe {
        let nt = base + rd::<u32>(base + 0x3C) as usize;
        let count = rd::<u16>(nt + 6) as usize;
        let first = nt + 24 + rd::<u16>(nt + 20) as usize;
        (0..count).any(|i| {
            let raw: [u8; 8] = rd(first + 40 * i);
            &raw == name
        })
    }
}

/// A module that was just loaded: the game or not.
fn check(base: usize) {
    let Some((timestamp, size)) = pe_id(base) else {
        return;
    };
    if size < 0x0100_0000 {
        return; // far smaller than any build of the game: not it
    }
    let is_game = timestamp == game::TIMESTAMP && size == game::SIZE_OF_IMAGE;
    let looks_like_game = is_game || has_section(base, &viper_layout::SECTION_NAME);
    if is_game {
        crate::titleui::game_mapped(base);
        crate::eyedlss::game_mapped(base);
        crate::lensjitter::game_mapped(base);
    }
    if !looks_like_game || DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    if std::panic::catch_unwind(|| attach(base, timestamp, size)).is_err() {
        log!("loader: PANIC while linking the mods: they do not run in this session (the game goes on)");
    }
}

/// One VIper mod found in the folder.
struct Mod {
    name: String,
    link: usize,
    entry: usize,
    config: Vec<u8>,
}

fn attach(base: usize, timestamp: u32, size: u32) {
    if has_section(base, &viper_layout::SECTION_NAME) {
        log!("loader: the game at {base:#x} was already patched by another mod loader: that one runs the mods, this loader does nothing");
        return;
    }
    if timestamp != game::TIMESTAMP || size != game::SIZE_OF_IMAGE {
        log!("loader: the game at {base:#x} is not 1.0.2.1 (timestamp {timestamp:#x}, size {size:#x}): the mods are not run");
        return;
    }
    log!("loader: game 1.0.2.1 loaded at {base:#x}");
    crate::icons::tell_if_left_out();
    if base as u64 != game::PREFERRED_BASE {
        log!(
            "loader: (not at its preferred base {:#x}: relocated)",
            game::PREFERRED_BASE
        );
    }
    if !imports_match() {
        log!("loader: this DLL's import table does not match the expected list (other mod format version?): the mods are not run");
        return;
    }

    // The hook site must be exactly as expected: it is overwritten.
    let hook = game::SUPPORTED.input_dispatch;
    let HookKind::Prologue { len } = hook.kind else {
        log!("loader: the input hook of this mod format version is not a prologue hook: not supported");
        return;
    };
    let len = len as usize;
    let site = base + hook.site.rva as usize;
    // SAFETY: inside the mapped image (the rva is below SizeOfImage, checked by the size).
    let found: Vec<u8> =
        unsafe { std::slice::from_raw_parts(site as *const u8, hook.site.bytes.len()) }.to_vec();
    if found != hook.site.bytes {
        log!(
            "loader: the bytes at {} (rva {:#x}) are not the expected ones (found {}, expected {}): another program changed them; the mods are not run",
            hook.site.name,
            hook.site.rva,
            hex(&found),
            hex(hook.site.bytes)
        );
        return;
    }
    note_other_sites(base);

    let mods = find_mods();
    if mods.is_empty() {
        log!(
            "loader: no game mod in {}: nothing to run",
            own_dir().display()
        );
        return;
    }

    // A page within 2 GB of the hook site: [stub: jmp [rip]; first entry] [trampoline: the first
    // `len` bytes; jmp [rip]; site + len].
    let Some(page) = alloc_near(site) else {
        log!("loader: no memory free within 2 GB of the game: the mods are not run");
        return;
    };
    let stub = page;
    let tramp = page + 64;
    // SAFETY: a fresh read-write-execute page of ours.
    unsafe {
        write_abs_jmp(stub, mods[0].entry);
        std::ptr::copy_nonoverlapping(site as *const u8, tramp as *mut u8, len);
        write_abs_jmp(tramp + len, site + len);
        let mut old = PAGE_PROTECTION_FLAGS(0);
        let _ = VirtualProtect(page as *const c_void, 4096, PAGE_EXECUTE_READ, &mut old);
    }

    // The link blocks, each mod continuing into the next and the last into the trampoline.
    let count = mods.len();
    let mut linked = 0usize;
    for (i, m) in mods.iter().enumerate() {
        let resume = mods.get(i + 1).map_or(tramp, |next| next.entry);
        // The slot as VIper's hot-reload host gives it (after one linked mod): logs go to
        // `mods\<name>.log`, menus get scenes of their own.
        let index = (1 + i) as u16;
        let slot = (index, index.saturating_add(1).max(2));
        // SAFETY: the block was checked to be an unfilled VIper link block of this ABI.
        unsafe { fill_link(m.link, base, timestamp, slot, resume, &m.config) };
        log!(
            "loader: {} linked (mod {} of {count}, settings {} bytes, hook entry {:#x})",
            m.name,
            i + 1,
            m.config.len(),
            m.entry
        );
        linked += 1;
    }

    // Last, the jump into the stub: from the next call of the handler on, the mods run.
    let mut rel = [0x90u8; 16];
    let disp = stub as i64 - (site as i64 + 5);
    rel[0] = 0xE9;
    rel[1..5].copy_from_slice(&(disp as i32).to_le_bytes());
    // SAFETY: the handler's first `len` (>= 5) bytes, checked above; the game has not started yet.
    unsafe {
        let mut old = PAGE_PROTECTION_FLAGS(0);
        if VirtualProtect(site as *const c_void, len, PAGE_EXECUTE_READWRITE, &mut old).is_err() {
            log!("loader: the game's code could not be made writable: the mods are not run");
            return;
        }
        std::ptr::copy_nonoverlapping(rel.as_ptr(), site as *mut u8, len);
        let mut back = PAGE_PROTECTION_FLAGS(0);
        let _ = VirtualProtect(site as *const c_void, len, old, &mut back);
        let _ = FlushInstructionCache(GetCurrentProcess(), Some(site as *const c_void), len);
    }
    log!(
        "loader: {} hooked ({:#x} -> stub {stub:#x}, trampoline {tramp:#x}): {linked} mod(s) run from its next call",
        hook.site.name,
        site
    );
}

fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every name of VIper's import list has a slot in [`IAT_1_0_2_1`].
fn imports_match() -> bool {
    IMPORTS.len() == IMPORT_COUNT && IMPORTS.iter().all(|(dll, f)| iat_rva(dll, f).is_some())
}

fn iat_rva(dll: &str, func: &str) -> Option<u32> {
    IAT_1_0_2_1
        .iter()
        .find(|(d, f, _)| d.eq_ignore_ascii_case(dll) && *f == func)
        .map(|e| e.2)
}

/// The other game addresses the runtime uses, checked in memory. VIper checks them in the file, so
/// a difference here (a program that patches the game in memory, or a relocated address in a
/// signature) is only noted; the features that use them may misbehave.
fn note_other_sites(base: usize) {
    let mut bad = Vec::new();
    let mut checked = 0;
    for s in game::SUPPORTED
        .sites
        .iter()
        .chain([game::SUPPORTED.early_dispatch.site].iter())
    {
        if s.bytes.is_empty() || s.rva == 0 {
            continue;
        }
        checked += 1;
        // SAFETY: inside the mapped image.
        let found = unsafe {
            std::slice::from_raw_parts((base + s.rva as usize) as *const u8, s.bytes.len())
        };
        if found != s.bytes {
            bad.push(s.name);
        }
    }
    let mut bad_slots = 0;
    for v in game::SUPPORTED.vtable_slots {
        // SAFETY: inside the mapped image.
        let found = unsafe { rd::<u64>(base + (v.vtable + v.slot) as usize) };
        if found != base as u64 + v.target as u64 {
            bad_slots += 1;
        }
    }
    if bad.is_empty() && bad_slots == 0 {
        log!(
            "loader: all {checked} game addresses and {} method slots as expected",
            game::SUPPORTED.vtable_slots.len()
        );
    } else {
        log!(
            "loader: WARNING {} of {checked} game addresses differ in memory ({}), {bad_slots} method slot(s) differ: the mods run, but what uses them may not work",
            bad.len(),
            bad.iter().take(12).copied().collect::<Vec<_>>().join(", ")
        );
    }
}

fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    // SAFETY: a buffer of the length given.
    let n = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// The folder this DLL was loaded from (larp's `bin\mods`).
fn own_dir() -> PathBuf {
    let own = HMODULE(crate::MODULE.load(Ordering::SeqCst) as *mut c_void);
    module_path(own)
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Every DLL of this DLL's folder that exports a VIper link block, in name order.
fn find_mods() -> Vec<Mod> {
    let dir = own_dir();
    let own = HMODULE(crate::MODULE.load(Ordering::SeqCst) as *mut c_void);
    let own_path = module_path(own);
    let mut files: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    && own_path.as_ref().is_none_or(|o| !o.eq(p))
            })
            .collect(),
        Err(e) => {
            log!("loader: cannot read {}: {e}", dir.display());
            return Vec::new();
        }
    };
    files.sort_by_key(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
    });
    let mut mods = Vec::new();
    for path in files {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let wide: Vec<u16> = path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        // larp has loaded it already (this only counts a reference); a VIper mod has no entry point.
        // SAFETY: a NUL-terminated path.
        let module = match unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
            Ok(m) => m,
            Err(e) => {
                log!("loader: {name}: could not be loaded ({e})");
                continue;
            }
        };
        let export = |n: &str| {
            let c: Vec<u8> = n.bytes().chain(Some(0)).collect();
            // SAFETY: a loaded module and a NUL-terminated name.
            unsafe { GetProcAddress(module, PCSTR(c.as_ptr())) }.map(|f| f as usize)
        };
        let (Some(link), Some(entry)) = (export(LINK_EXPORT), export(HOOK_EXPORT)) else {
            continue; // not a VIper mod (another larp mod)
        };
        // SAFETY: the exported link block of a VIper mod (at least its header readable).
        let (magic, abi, filled) = unsafe {
            (
                rd::<u64>(link + lo::MAGIC),
                rd::<u32>(link + lo::ABI),
                rd::<u32>(link + lo::LINKED),
            )
        };
        if magic != LINK_MAGIC {
            log!("loader: {name}: its {LINK_EXPORT} is not a mod link block: skipped");
            continue;
        }
        if abi != ABI_VERSION {
            log!("loader: {name}: built for mod link ABI {abi}, this loader has {ABI_VERSION}: skipped (rebuild it)");
            continue;
        }
        if filled != 0 {
            log!("loader: {name}: already linked by another loader: skipped");
            continue;
        }
        let toml = dir.join(format!("{name}.toml"));
        let mut config = std::fs::read(&toml).unwrap_or_default();
        if config.len() > CONFIG_SIZE {
            let whole = config.len();
            config = without_comments(&config);
            log!("loader: {name}: its settings are {whole} bytes, over {CONFIG_SIZE}: read without the comments ({} bytes)", config.len());
        }
        if config.len() > CONFIG_SIZE {
            log!(
                "loader: {name}: {} is over {CONFIG_SIZE} bytes: skipped",
                toml.display()
            );
            continue;
        }
        mods.push(Mod {
            name,
            link,
            entry,
            config,
        });
    }
    mods
}

/// What VIper's patcher writes into a mod's link block, the `linked` flag last.
unsafe fn fill_link(
    link: usize,
    base: usize,
    timestamp: u32,
    slot: (u16, u16),
    resume: usize,
    config: &[u8],
) {
    let p = link as *mut u8;
    let w64 = |o: usize, v: u64| std::ptr::write_unaligned(p.add(o) as *mut u64, v);
    let w32 = |o: usize, v: u32| std::ptr::write_unaligned(p.add(o) as *mut u32, v);
    w64(lo::GAME_BASE, base as u64);
    w64(lo::HOOK_RESUME, resume as u64);
    w32(lo::PAYLOAD_RVA, 0);
    w32(lo::PAYLOAD_SIZE, 0);
    w32(lo::GAME_TIMESTAMP, timestamp);
    w32(lo::MODS, slot.0 as u32 | (slot.1 as u32) << 16);
    for (i, (dll, func)) in IMPORTS.iter().enumerate() {
        let rva = iat_rva(dll, func).unwrap_or(0);
        w64(lo::IMPORTS + 8 * i, (base + rva as usize) as u64);
    }
    std::ptr::write_bytes(p.add(lo::CONFIG), 0, CONFIG_SIZE);
    std::ptr::copy_nonoverlapping(config.as_ptr(), p.add(lo::CONFIG), config.len());
    std::sync::atomic::fence(Ordering::SeqCst);
    std::ptr::write_volatile(p.add(lo::LINKED) as *mut u32, 1);
}

/// `jmp qword ptr [rip+0]` followed by the target.
pub(crate) unsafe fn write_abs_jmp(at: usize, target: usize) {
    let p = at as *mut u8;
    let code: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
    std::ptr::copy_nonoverlapping(code.as_ptr(), p, 6);
    std::ptr::write_unaligned(p.add(6) as *mut u64, target as u64);
}

/// A read-write-execute page within reach of a `jmp rel32` from `site`.
pub(crate) fn alloc_near(site: usize) -> Option<usize> {
    const GRAN: usize = 0x1_0000;
    const REACH: usize = 0x7000_0000;
    let lo_limit = site.saturating_sub(REACH);
    let hi_limit = site + REACH;
    // Above the image first (the game's own image is about 180 MB), then below it.
    let start_up = (site + 0x0C00_0000) & !(GRAN - 1);
    let start_down = site.saturating_sub(0x0100_0000) & !(GRAN - 1);
    let mut up = start_up;
    let mut down = start_down;
    while up < hi_limit || down > lo_limit {
        for at in [up, down] {
            if at == 0 || at < lo_limit || at >= hi_limit {
                continue;
            }
            // SAFETY: asking for a fixed address; null when it is taken.
            let p = unsafe {
                VirtualAlloc(
                    Some(at as *const c_void),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            if !p.is_null() {
                let p = p as usize;
                if p.abs_diff(site) < REACH {
                    return Some(p);
                }
            }
        }
        up += GRAN;
        down = down.saturating_sub(GRAN);
    }
    None
}

/// A settings file without its comment lines and empty lines (the block for them is small, and a
/// mod left out for a long comment is a mod that does not start).
fn without_comments(toml: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(toml.len());
    for line in toml.split(|&b| b == b'\n') {
        let t = line.trim_ascii();
        if !t.is_empty() && !t.starts_with(b"#") {
            out.extend_from_slice(t);
            out.push(b'\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_settings_file_loses_only_its_comments() {
        let t = b"# long\r\n[mod]\r\n\r\na = 1\r\n  # more\r\nb = \"x # y\"\r\n";
        assert_eq!(without_comments(t), b"[mod]\na = 1\nb = \"x # y\"\n");
    }

    #[test]
    fn every_viper_import_has_a_slot() {
        assert!(imports_match());
        assert_eq!(IAT_1_0_2_1.len(), IMPORT_COUNT);
    }

    #[test]
    fn the_hook_is_a_prologue_of_seven_bytes() {
        assert_eq!(
            game::SUPPORTED.input_dispatch.kind,
            HookKind::Prologue { len: 7 }
        );
        assert_eq!(
            &game::SUPPORTED.input_dispatch.site.bytes[..7],
            &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30]
        );
    }

    #[test]
    fn link_is_filled_like_the_patcher() {
        let mut block = vec![0u8; lo::SIZE];
        unsafe {
            std::ptr::write_unaligned(block.as_mut_ptr() as *mut u64, LINK_MAGIC);
            fill_link(
                block.as_mut_ptr() as usize,
                0x1_4000_0000,
                game::TIMESTAMP,
                (1, 2),
                0xABCD,
                b"[mod]\nx = 1\n",
            );
        }
        let u64_at = |o: usize| u64::from_le_bytes(block[o..o + 8].try_into().unwrap());
        assert_eq!(u64_at(lo::GAME_BASE), 0x1_4000_0000);
        assert_eq!(u64_at(lo::HOOK_RESUME), 0xABCD);
        assert_eq!(u64_at(lo::IMPORTS), 0x1_4000_0000 + 0x067948f0);
        assert_eq!(&block[lo::CONFIG..lo::CONFIG + 6], b"[mod]\n");
        assert_eq!(block[lo::LINKED], 1);
    }

    #[test]
    fn a_page_near_is_found() {
        let here = a_page_near_is_found as usize;
        let p = alloc_near(here).expect("a page");
        assert!(p.abs_diff(here) < 0x7000_0000);
    }
}
