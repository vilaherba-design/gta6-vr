//! For the tests that draw: one at a time, with the card in software (WARP) kept until the program ends.
//! Let go of, its DLL leaves the memory while a thread of its own can still be running in it, and the
//! whole run ended now and then with 0xc0000005 (an address where there was no code any more).

use std::sync::{Mutex, MutexGuard};

use windows::core::w;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::System::LibraryLoader::LoadLibraryW;

/// Held for as long as a test draws.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    static KEPT: std::sync::Once = std::sync::Once::new();
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: Direct3D 12 calls on objects made here; they are never let go of.
    KEPT.call_once(|| unsafe {
        LoadLibraryW(w!("d3d12.dll")).unwrap();
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let card: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&card, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        std::mem::forget((factory, card, device));
    });
    turn
}
