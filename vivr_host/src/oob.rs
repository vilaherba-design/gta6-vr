//! (0.5.38) The headset's own queue is on the game's device, so NVIDIA Reflex took its work (one
//! picture for every refresh of the headset, waiting for the game's) for the game's own: it put
//! off each game tick too long and the card stood still 17 % of the time (measured 25-12-2026).
//! NVAPI has a call for just that: the queue "runs out of band from the application's frame
//! cadence" (nvapi.h, driver 520 or later). Nothing happens with another card or an older driver.

use std::ffi::c_void;

use crate::log;
use windows::core::{s, w, Interface};
use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

/// NVAPI's functions, by their numbers in its public nvapi_interface.h.
const INITIALIZE: u32 = 0x0150_E828;
const NOTIFY_OUT_OF_BAND: u32 = 0x03D6_E8CB;

/// Tells the driver that `queue` is not part of the game's frames. `kind`: 0 rendering of its own,
/// 2 to be left out (`NV_OUT_OF_BAND_CQ_TYPE`).
pub(crate) unsafe fn notify(queue: &ID3D12CommandQueue, kind: u32) {
    match tell(queue, kind) {
        Ok(()) => {
            log!("reflex: the headset's queue is left out of the game's frames (type {kind})")
        }
        Err(e) => log!("reflex: the headset's queue stays as it was: {e}"),
    }
}

unsafe fn tell(queue: &ID3D12CommandQueue, kind: u32) -> Result<(), String> {
    // The emulator loads it for Reflex; without it there is nothing to correct.
    let dll = GetModuleHandleW(w!("nvapi64.dll"))
        .map_err(|_| "no nvapi64.dll in the process".to_string())?;
    let query = GetProcAddress(dll, s!("nvapi_QueryInterface")).ok_or("no nvapi_QueryInterface")?;
    let query: unsafe extern "C" fn(u32) -> *mut c_void = std::mem::transmute(query);
    let get = |id: u32| {
        Some(query(id))
            .filter(|p| !p.is_null())
            .ok_or(format!("the driver has no {id:#x}"))
    };
    let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(get(INITIALIZE)?);
    let notify: unsafe extern "C" fn(*mut c_void, u32) -> i32 =
        std::mem::transmute(get(NOTIFY_OUT_OF_BAND)?);
    match init() {
        0 => {}
        n => return Err(format!("NvAPI_Initialize: {n}")),
    }
    match notify(queue.as_raw(), kind) {
        0 => Ok(()),
        n => Err(format!("NvAPI_D3D12_NotifyOutOfBandCommandQueue: {n}")),
    }
}
