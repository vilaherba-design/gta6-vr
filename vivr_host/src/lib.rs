//! viper_vr_host: the headset side of the GTA VI VR mod.
//!
//! Stock Darner loads every DLL of `%LOCALAPPDATA%\darner\mods` with `LoadLibraryW` before it makes
//! its Direct3D 12 device (`apps/darner/src/play.rs`, `load_mods`). This DLL:
//!
//! 1. hooks the program's `CreateDXGIFactory1/2` imports, and through the factory it gets, the
//!    swap chain Darner presents the game on (`hooks`);
//! 2. on every `Present`, copies the finished picture into a texture of its own, on the swap
//!    chain's own queue, and notes what the game side (`viper_vr.dll`) says it drew it with
//!    (`capture`);
//! 3. runs an OpenXR session on Darner's device from a thread of its own (`xr`): it publishes the
//!    head pose for the mod (`Local\ViperVrPose`, see PROTOCOLO_POSE.md) at the headset's rate and
//!    shows the last picture, with the head pose it was drawn with, so the runtime keeps it steady
//!    while the head moves even though the game draws far fewer frames than the headset shows.
//!
//! Nothing here blocks Darner's threads: a picture that cannot be copied at once is skipped. Every
//! hook runs under `catch_unwind`; after a panic the DLL only passes calls through.
//!
//! Files (next to the game's program, in `mods\` when that folder exists, else next to this DLL):
//! `viper_vr_host.log` and `viper_vr_host.toml` (settings, read again when the file changes).

#![allow(clippy::missing_safety_doc)]

mod afw;
mod cam;
mod capture;
mod center;
mod config;
mod cuts;
mod depth;
mod dial;
mod dump;
mod exit;
mod eyedlss;
mod fist;
mod handlead;
mod headfilter;
mod holster;
mod hooks;
mod icons;
mod larpui;
mod laser;
mod lensjitter;
mod loader;
mod loadscreen;
mod logger;
mod manifest;
mod marks;
mod math;
mod oob;
mod othereye;
mod pace;
mod pad;
mod padmap;
mod patcher;
mod phoneb;
mod render;
mod rumble;
mod sheet;
mod shm;
mod speech;
mod titleui;
mod turnwide;
mod view;
mod watch;
mod wheel;
mod xr;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HMODULE};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

/// Set after a panic in any hook: from then on every hook only passes the call through.
pub(crate) static DISABLED: AtomicBool = AtomicBool::new(false);
/// This DLL's module handle.
pub(crate) static MODULE: AtomicUsize = AtomicUsize::new(0);

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Runs `f` unless the DLL is disabled; a panic disables it for good (logged once).
pub(crate) fn guarded(what: &str, f: impl FnOnce()) {
    if DISABLED.load(Ordering::Relaxed) {
        return;
    }
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        DISABLED.store(true, Ordering::SeqCst);
        log!("PANIC in {what}: the VR host switches itself off for this run (the game goes on)");
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    module: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as usize, Ordering::SeqCst);
        // Under the loader lock: only memory writes and plain kernel32 calls from here (no
        // threads waited for, no libraries loaded).
        let ok = std::panic::catch_unwind(|| {
            logger::init(HMODULE(module.0));
            log!("vivr_host {VERSION} loaded into {}", logger::exe_name());
            config::load(true);
            config::hdr_off();
            config::engine_pacing();
            // (0.5.19) The camera block the mod opens (only memory calls: allowed here).
            if !cam::create() {
                log!("could not make Local\\VivrCam1 (the frames' cameras)");
            }
            hooks::install();
            titleui::install();
            loader::install();
        });
        if ok.is_err() {
            DISABLED.store(true, Ordering::SeqCst);
        }
    }
    1
}
