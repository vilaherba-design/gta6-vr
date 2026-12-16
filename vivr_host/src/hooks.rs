//! The hooks: the program's `CreateDXGIFactory1/2` imports, then `CreateSwapChainForHwnd` in the
//! factory's method table, then `Present`/`Present1` in the swap chain's.
//!
//! Method tables belong to DXGI's classes, not to one object: patching a slot once covers every
//! object of that class, so each hook finds the original it replaced by the table it was called
//! through.

use std::cell::Cell;
use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use windows::core::{Interface, GUID, HRESULT};
use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::Win32::Graphics::Dxgi::{IDXGIFactory2, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{VirtualProtect, PAGE_PROTECTION_FLAGS, PAGE_READWRITE};

use crate::{guarded, log};

type CreateFactory1 = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
type CreateFactory2 = unsafe extern "system" fn(u32, *const GUID, *mut *mut c_void) -> HRESULT;
type CreateSwapChainForHwnd = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut c_void,
    *const c_void,
    *const c_void,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type Present = unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT;
type Present1 = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void) -> HRESULT;

/// `IDXGIFactory2::CreateSwapChainForHwnd`.
const SLOT_CREATE_SWAP_CHAIN_FOR_HWND: usize = 15;
/// `IDXGISwapChain::Present` and `IDXGISwapChain1::Present1`.
const SLOT_PRESENT: usize = 8;
const SLOT_PRESENT1: usize = 22;
/// `ID3D12CommandQueue::ExecuteCommandLists`.
const SLOT_EXECUTE_COMMAND_LISTS: usize = 10;
type ExecuteCommandLists = unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void);
const DXGI_PRESENT_TEST: u32 = 1;

static ORIG_FACTORY1: AtomicUsize = AtomicUsize::new(0);
static ORIG_FACTORY2: AtomicUsize = AtomicUsize::new(0);

/// `(method table, slot, original)` of every slot patched.
static PATCHED: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());

fn original(table: usize, slot: usize) -> Option<usize> {
    let p = PATCHED.lock().unwrap_or_else(|e| e.into_inner());
    p.iter().find(|e| e.0 == table && e.1 == slot).map(|e| e.2)
}

/// Any original of `slot` (a call that came through a table we did not patch ourselves cannot
/// happen; this keeps even that case a call into DXGI rather than a null jump).
fn any_original(slot: usize) -> Option<usize> {
    let p = PATCHED.lock().unwrap_or_else(|e| e.into_inner());
    p.iter().find(|e| e.1 == slot).map(|e| e.2)
}

pub(crate) unsafe fn write_ptr(at: *mut usize, value: usize) -> bool {
    let mut old = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(at.cast(), size_of::<usize>(), PAGE_READWRITE, &mut old).is_err() {
        return false;
    }
    at.write_volatile(value);
    let mut back = PAGE_PROTECTION_FLAGS(0);
    let _ = VirtualProtect(at.cast(), size_of::<usize>(), old, &mut back);
    true
}

/// Puts `hook` in `slot` of the method table of `object` (once per table).
/// Returns whether the hook is in place.
unsafe fn patch_method(object: *mut c_void, slot: usize, hook: usize, what: &str) -> bool {
    let table = *(object as *const usize);
    let at = (table as *mut usize).add(slot);
    let mut patched = PATCHED.lock().unwrap_or_else(|e| e.into_inner());
    if patched.iter().any(|e| e.0 == table && e.1 == slot) {
        return true;
    }
    let current = at.read_volatile();
    if current == hook {
        return true;
    }
    // Recorded before the slot changes: a call through it finds its original at once.
    patched.push((table, slot, current));
    drop(patched);
    if write_ptr(at, hook) {
        log!("hook: {what} (method table {table:#x}, slot {slot})");
        true
    } else {
        let mut patched = PATCHED.lock().unwrap_or_else(|e| e.into_inner());
        patched.retain(|e| !(e.0 == table && e.1 == slot));
        log!("hook: {what} could NOT be installed (the method table is not writable)");
        false
    }
}

// --- The import table of the program -------------------------------------------------------------------

unsafe fn rd<T: Copy>(base: usize, off: usize) -> T {
    std::ptr::read_unaligned((base + off) as *const T)
}

/// Replaces the program's import `dll!name` with `hook`; returns what was there.
pub(crate) unsafe fn patch_import(dll: &str, name: &str, hook: usize) -> Option<usize> {
    let base = GetModuleHandleW(None).ok()?.0 as usize;
    if rd::<u16>(base, 0) != 0x5A4D {
        return None;
    }
    let nt = base + rd::<u32>(base, 0x3C) as usize;
    if rd::<u32>(nt, 0) != 0x0000_4550 || rd::<u16>(nt, 24) != 0x20B {
        return None;
    }
    // The optional header (PE32+) starts at nt + 24; its data directories at + 112; imports: #1.
    let import_rva = rd::<u32>(nt, 24 + 112 + 8) as usize;
    if import_rva == 0 {
        return None;
    }
    let mut desc = base + import_rva;
    loop {
        let original_first_thunk = rd::<u32>(desc, 0) as usize;
        let name_rva = rd::<u32>(desc, 12) as usize;
        let first_thunk = rd::<u32>(desc, 16) as usize;
        if name_rva == 0 && first_thunk == 0 {
            return None;
        }
        let dll_name = CStr::from_ptr((base + name_rva) as *const i8).to_string_lossy();
        if dll_name.eq_ignore_ascii_case(dll) && original_first_thunk != 0 {
            let mut i = 0usize;
            loop {
                let entry = rd::<u64>(base + original_first_thunk, 8 * i);
                if entry == 0 {
                    break;
                }
                if entry >> 63 == 0 {
                    let by_name = base + (entry as usize & 0x7FFF_FFFF) + 2;
                    if CStr::from_ptr(by_name as *const i8).to_bytes() == name.as_bytes() {
                        let slot = (base + first_thunk + 8 * i) as *mut usize;
                        let old = slot.read_volatile();
                        return write_ptr(slot, hook).then_some(old);
                    }
                }
                i += 1;
            }
        }
        desc += 20;
    }
}

pub(crate) fn install() {
    // SAFETY: the program's own image, mapped and bound by the loader before any mod DLL loads.
    unsafe {
        // The original is stored before the import changes hands; a call in between (none can
        // happen: the title has not started) would still find it.
        let mut any = false;
        for (name, hook, store) in [
            (
                "CreateDXGIFactory2",
                hook_create_factory2 as *const () as usize,
                &ORIG_FACTORY2,
            ),
            (
                "CreateDXGIFactory1",
                hook_create_factory1 as *const () as usize,
                &ORIG_FACTORY1,
            ),
        ] {
            match patch_import("dxgi.dll", name, hook) {
                Some(old) => {
                    store.store(old, Ordering::SeqCst);
                    any = true;
                    log!("hook: the program's import dxgi.dll!{name}");
                }
                None => log!("hook: the program does not import dxgi.dll!{name}"),
            }
        }
        if !any {
            log!("no DXGI factory import to hook: this program is not the Darner this DLL was written for; nothing will be shown in the headset");
        }
    }
    if crate::config::get().stereo_hooks {
        crate::depth::install();
    } else {
        log!("depth: stereo_hooks = false in the settings: the depth is not looked for, so no stereo picture in this run");
    }
    if crate::config::get().controllers {
        crate::pad::install();
    } else {
        log!("pad: controllers = false in the settings: the Quest controllers are not used as the pad");
    }
}

// --- Hooks ---------------------------------------------------------------------------------------------

unsafe extern "system" fn hook_create_factory2(
    flags: u32,
    riid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let orig = ORIG_FACTORY2.load(Ordering::SeqCst);
    if orig == 0 {
        return HRESULT(0x8000_4005u32 as i32); // E_FAIL: cannot happen (stored before the patch)
    }
    let orig: CreateFactory2 = std::mem::transmute(orig);
    let hr = orig(flags, riid, out);
    if hr.is_ok() && !out.is_null() && !(*out).is_null() {
        let factory = *out;
        guarded("the factory hook", || on_factory(factory));
    }
    hr
}

unsafe extern "system" fn hook_create_factory1(
    riid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let orig = ORIG_FACTORY1.load(Ordering::SeqCst);
    if orig == 0 {
        return HRESULT(0x8000_4005u32 as i32);
    }
    let orig: CreateFactory1 = std::mem::transmute(orig);
    let hr = orig(riid, out);
    if hr.is_ok() && !out.is_null() && !(*out).is_null() {
        let factory = *out;
        guarded("the factory hook", || on_factory(factory));
    }
    hr
}

unsafe fn on_factory(factory: *mut c_void) {
    // Whatever interface was asked for, the slot is counted on IDXGIFactory2's own table.
    let Some(unknown) = windows::core::IUnknown::from_raw_borrowed(&factory) else {
        return;
    };
    let Ok(f2) = unknown.cast::<IDXGIFactory2>() else {
        return;
    };
    patch_method(
        f2.as_raw(),
        SLOT_CREATE_SWAP_CHAIN_FOR_HWND,
        hook_create_swap_chain_for_hwnd as *const () as usize,
        "IDXGIFactory2::CreateSwapChainForHwnd",
    );
}

unsafe extern "system" fn hook_create_swap_chain_for_hwnd(
    this: *mut c_void,
    device: *mut c_void,
    hwnd: *mut c_void,
    desc: *const c_void,
    fullscreen: *const c_void,
    output: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    let table = *(this as *const usize);
    let Some(orig) = original(table, SLOT_CREATE_SWAP_CHAIN_FOR_HWND)
        .or_else(|| any_original(SLOT_CREATE_SWAP_CHAIN_FOR_HWND))
    else {
        return HRESULT(0x8000_4005u32 as i32);
    };
    let orig: CreateSwapChainForHwnd = std::mem::transmute(orig);
    let hr = orig(this, device, hwnd, desc, fullscreen, output, out);
    if hr.is_ok() && !out.is_null() && !(*out).is_null() && !device.is_null() {
        let chain = *out;
        guarded("the swap chain hook", || on_swap_chain(chain, device));
    }
    hr
}

unsafe fn on_swap_chain(chain: *mut c_void, device: *mut c_void) {
    // A Direct3D 12 swap chain is made on a command queue; anything else is not the game's.
    let Some(unknown) = windows::core::IUnknown::from_raw_borrowed(&device) else {
        return;
    };
    let Ok(queue) = unknown.cast::<ID3D12CommandQueue>() else {
        log!("a swap chain was made on something that is not a Direct3D 12 queue: left alone");
        return;
    };
    let Some(chain_unknown) = windows::core::IUnknown::from_raw_borrowed(&chain) else {
        return;
    };
    let Ok(chain1) = chain_unknown.cast::<IDXGISwapChain1>() else {
        return;
    };
    patch_method(
        chain1.as_raw(),
        SLOT_PRESENT,
        hook_present as *const () as usize,
        "IDXGISwapChain::Present",
    );
    patch_method(
        chain1.as_raw(),
        SLOT_PRESENT1,
        hook_present1 as *const () as usize,
        "IDXGISwapChain1::Present1",
    );
    if crate::config::get().stereo_hooks {
        // Every queue of the device is of the same class: the lists the title's frames are made
        // of pass through this, whichever queue larp submits them on.
        if patch_method(
            queue.as_raw(),
            SLOT_EXECUTE_COMMAND_LISTS,
            hook_execute_command_lists as *const () as usize,
            "ID3D12CommandQueue::ExecuteCommandLists",
        ) {
            crate::depth::EXECUTE_HOOKED.store(true, Ordering::SeqCst);
        }
    }
    let mut dev: Option<windows::Win32::Graphics::Direct3D12::ID3D12Device> = None;
    if queue.GetDevice(&mut dev).is_ok() {
        if let Some(dev) = &dev {
            crate::titleui::host_device(dev);
            if crate::config::get().aniso16 {
                patch_method(
                    dev.as_raw(),
                    SLOT_CREATE_SAMPLER,
                    hook_create_sampler as *const () as usize,
                    "ID3D12Device::CreateSampler (16x anisotropic)",
                );
            }
        }
    }
    crate::capture::swap_chain_made(chain1, queue);
}

// --- (0.5.22) 16x anisotropic filtering ------------------------------------------------------------------
//
// Samplers made after the swap chain (the world's textures are loaded later) that already filter
// anisotropically get MaxAnisotropy 16: sharper roads and walls seen at an angle in the headset.
// Left as made: comparison and min/max samplers, flat LOD ranges and every other filter (a
// changed filter on 3D/compute samplers can hang the GPU). Idea from larp-vr v0.9.13
// (crates/larp-gpu/src/mip_bias.rs, GPL-3.0); this code is our own.

/// `ID3D12Device::CreateSampler`.
const SLOT_CREATE_SAMPLER: usize = 22;
type CreateSampler = unsafe extern "system" fn(*mut c_void, *const SamplerDesc, usize);
static ANISO_RAISED: AtomicUsize = AtomicUsize::new(0);
static ANISO_SEEN: AtomicUsize = AtomicUsize::new(0);

/// `D3D12_SAMPLER_DESC`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct SamplerDesc {
    filter: u32,
    address: [u32; 3],
    mip_lod_bias: f32,
    max_anisotropy: u32,
    comparison: u32,
    border: [f32; 4],
    min_lod: f32,
    max_lod: f32,
}

/// The sampler with 16x, or None when it is kept as made.
pub(crate) fn raise_aniso(d: &SamplerDesc) -> Option<SamplerDesc> {
    let reduction = (d.filter >> 7) & 3;
    // D3D12_COMPARISON_FUNC_NEVER is 1 (0 = none, accepted by newer runtimes).
    let compares = d.comparison > 1;
    if reduction != 0
        || compares
        || d.min_lod >= d.max_lod
        || d.filter & 0x40 == 0
        || d.max_anisotropy >= 16
    {
        return None;
    }
    Some(SamplerDesc {
        max_anisotropy: 16,
        ..*d
    })
}

unsafe extern "system" fn hook_create_sampler(
    this: *mut c_void,
    desc: *const SamplerDesc,
    at: usize,
) {
    let table = *(this as *const usize);
    let Some(orig) =
        original(table, SLOT_CREATE_SAMPLER).or_else(|| any_original(SLOT_CREATE_SAMPLER))
    else {
        return;
    };
    let orig: CreateSampler = std::mem::transmute(orig);
    if !desc.is_null() {
        let seen = ANISO_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(up) = raise_aniso(&*desc) {
            let n = ANISO_RAISED.fetch_add(1, Ordering::Relaxed) + 1;
            if n == 1 || n % 5000 == 0 {
                log!("aniso16: {n} samplers raised to 16x of {seen} made");
            }
            orig(this, &up, at);
            return;
        }
    }
    orig(this, desc, at)
}

thread_local! {
    /// Inside one of the present hooks on this thread (one entry point may call the other).
    static IN_PRESENT: Cell<bool> = const { Cell::new(false) };
}

unsafe fn before_present(this: *mut c_void, flags: u32) -> bool {
    if flags & DXGI_PRESENT_TEST != 0 || IN_PRESENT.with(|c| c.replace(true)) {
        return false;
    }
    guarded("the present hook", || crate::capture::on_present(this));
    // (0.5.17) Frame lock (pace.rs): after the picture is taken, before the game presents.
    crate::pace::wait(crate::config::get().fps_lock);
    true
}

unsafe extern "system" fn hook_present(this: *mut c_void, sync: u32, flags: u32) -> HRESULT {
    let table = *(this as *const usize);
    let Some(orig) = original(table, SLOT_PRESENT).or_else(|| any_original(SLOT_PRESENT)) else {
        return HRESULT(0x8000_4005u32 as i32);
    };
    let entered = before_present(this, flags);
    let orig: Present = std::mem::transmute(orig);
    let hr = orig(this, sync, flags);
    if entered {
        IN_PRESENT.with(|c| c.set(false));
    }
    hr
}

unsafe extern "system" fn hook_present1(
    this: *mut c_void,
    sync: u32,
    flags: u32,
    params: *const c_void,
) -> HRESULT {
    let table = *(this as *const usize);
    let Some(orig) = original(table, SLOT_PRESENT1).or_else(|| any_original(SLOT_PRESENT1)) else {
        return HRESULT(0x8000_4005u32 as i32);
    };
    let entered = before_present(this, flags);
    let orig: Present1 = std::mem::transmute(orig);
    let hr = orig(this, sync, flags, params);
    if entered {
        IN_PRESENT.with(|c| c.set(false));
    }
    hr
}

unsafe extern "system" fn hook_execute_command_lists(
    this: *mut c_void,
    count: u32,
    lists: *const *mut c_void,
) {
    let table = *(this as *const usize);
    let Some(orig) = original(table, SLOT_EXECUTE_COMMAND_LISTS)
        .or_else(|| any_original(SLOT_EXECUTE_COMMAND_LISTS))
    else {
        return;
    };
    // Before the lists go to the card: what is presented after this is drawn with them.
    if !crate::DISABLED.load(Ordering::Relaxed) {
        crate::depth::on_execute(count, lists);
    }
    let orig: ExecuteCommandLists = std::mem::transmute(orig);
    orig(this, count, lists)
}

#[cfg(test)]
mod aniso_tests {
    use super::{raise_aniso, SamplerDesc};

    fn d(filter: u32, cmp: u32, aniso: u32) -> SamplerDesc {
        SamplerDesc {
            filter,
            address: [1; 3],
            mip_lod_bias: 0.0,
            max_anisotropy: aniso,
            comparison: cmp,
            border: [0.0; 4],
            min_lod: 0.0,
            max_lod: 1000.0,
        }
    }

    #[test]
    fn only_plain_anisotropic_samplers_are_raised() {
        assert_eq!(
            raise_aniso(&d(0x55, 1, 4)).map(|x| x.max_anisotropy),
            Some(16)
        );
        assert_eq!(
            raise_aniso(&d(0x55, 0, 8)).map(|x| x.max_anisotropy),
            Some(16)
        );
        assert!(raise_aniso(&d(0x15, 1, 1)).is_none()); // linear
        assert!(raise_aniso(&d(0xd5, 5, 4)).is_none()); // comparison anisotropic
        assert!(raise_aniso(&d(0x155, 1, 4)).is_none()); // minimum reduction
        assert!(raise_aniso(&d(0x55, 1, 16)).is_none());
        let mut flat = d(0x55, 1, 4);
        flat.max_lod = 0.0;
        assert!(raise_aniso(&flat).is_none());
    }
}
