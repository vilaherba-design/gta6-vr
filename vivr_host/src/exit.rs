//! Closing the game from the headset: the mod's VR menu has a row for it (vivr's vrmenu.rs, "Exit
//! game"), and calls [`vivr_host_exit`] here, where there is `std` and the window is known.
//!
//! The window the game's picture goes to is closed as its X would close it, so the program ends
//! the way it does from the desktop. If it has not ended a while later (it did not take the
//! message, or it asks something on a screen the player cannot see), the process is ended at once.
//!
//! By Synergistic, from the fork <https://github.com/Synergistic/gta6-vr> (commit 5e5ad10,
//! GPL-3.0). Changed here: the window comes from the swap chain that is followed (capture.rs), not
//! from every one made, so another program's small window is never taken for the game's; the program
//! gets longer to end by itself; and the forced end skips the DLLs' own endings, which could wait
//! for ever.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, IsWindow, PostMessageW, GA_ROOT, WM_CLOSE,
};

use crate::log;

/// The window of the game's swap chain (0: none seen yet).
static WINDOW: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicBool = AtomicBool::new(false);

/// How long the program gets to end by itself after its window was closed.
const GRACE: Duration = Duration::from_secs(15);

/// The window of the swap chain now followed (capture.rs).
pub(crate) fn note_window(hwnd: *mut std::ffi::c_void) {
    if !hwnd.is_null() {
        WINDOW.store(hwnd as usize, Ordering::Relaxed);
    }
}

/// Asked by the mod's menu: closes the game. Returns at once (1: asked, also when it already was).
/// Called on a game thread: the work is on a thread of its own.
#[no_mangle]
pub extern "system" fn vivr_host_exit() -> u32 {
    if ASKED.swap(true, Ordering::SeqCst) {
        return 1;
    }
    let made = std::thread::Builder::new()
        .name("vivr exit".into())
        .spawn(|| {
            let window = WINDOW.load(Ordering::Relaxed);
            // SAFETY: plain calls on a window handle that is checked first; a handle that is no
            // longer a window is refused by them.
            let posted = unsafe {
                let hwnd = HWND(window as *mut std::ffi::c_void);
                if window != 0 && IsWindow(Some(hwnd)).as_bool() {
                    let top = GetAncestor(hwnd, GA_ROOT);
                    let to = if top.0.is_null() { hwnd } else { top };
                    PostMessageW(Some(to), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
                } else {
                    false
                }
            };
            log!(
                "exit: asked from the VR menu; the game's window {}",
                if posted {
                    "was told to close"
                } else {
                    "is not known: the program will be ended"
                }
            );
            std::thread::sleep(if posted {
                GRACE
            } else {
                Duration::from_millis(300)
            });
            log!(
                "exit: the program is still running after {} ms: ending it",
                if posted { GRACE.as_millis() } else { 300 }
            );
            // Not `std::process::exit`: that kills the other threads and then runs every DLL's
            // ending, which can wait for ever on a lock one of them held.
            // SAFETY: this process's own pseudo handle.
            let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
        });
    if made.is_err() {
        ASKED.store(false, Ordering::SeqCst);
        return 0;
    }
    1
}
