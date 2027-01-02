//! (0.5.167) A picture of our own for the headset that changes now and then (the watch, the rounds
//! beside the gun): drawn on a thread of its own and put into the headset's swapchain without the
//! headset's loop waiting for the card.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use openxr_sys as xr;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// Uploads that may be on their way at once.
const SLOTS: usize = 3;

struct Slot {
    staging: ID3D12Resource,
    /// Where `staging` is mapped, for good.
    to: *mut u8,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    /// The fence's value when the card is done with it.
    until: u64,
}

pub(crate) struct Sheet<T> {
    pub chain: xr::Swapchain,
    pub size: [u32; 2],
    images: Vec<*mut c_void>,
    format: i64,
    slots: Vec<Slot>,
    fence: ID3D12Fence,
    value: u64,
    /// What is in the headset's last picture, and what is being drawn.
    shown: Option<T>,
    asked: Option<(T, Receiver<Vec<u8>>)>,
    ready: Option<(T, Vec<u8>)>,
}

impl<T: Copy + PartialEq + Send + 'static> Sheet<T> {
    /// For a swapchain of `size` (a multiple of 64 wide) in `format` and its images.
    ///
    /// # Safety
    /// The images are the swapchain's, made on the device of `queue`.
    pub(crate) unsafe fn new(
        queue: &ID3D12CommandQueue,
        chain: xr::Swapchain,
        images: Vec<*mut c_void>,
        format: i64,
        size: [u32; 2],
    ) -> windows::core::Result<Self> {
        let mut device: Option<ID3D12Device> = None;
        queue.GetDevice(&mut device)?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_UPLOAD,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut slots = Vec::with_capacity(SLOTS);
        for _ in 0..SLOTS {
            let mut staging: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                &mut staging,
            )?;
            let staging = staging.ok_or_else(windows::core::Error::empty)?;
            let mut to: *mut c_void = std::ptr::null_mut();
            staging.Map(0, None, Some(&mut to))?;
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            slots.push(Slot {
                staging,
                to: to.cast(),
                allocator,
                list,
                until: 0,
            });
        }
        Ok(Self {
            chain,
            size,
            images,
            format,
            slots,
            fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
            value: 0,
            shown: None,
            asked: None,
            ready: None,
        })
    }

    /// What its last picture shows (`None`: there is none yet).
    pub(crate) fn shown(&self) -> Option<T> {
        self.shown
    }

    /// Wants `of` shown: has it drawn if it is not (one at a time), and says whether a picture is
    /// ready for [`Sheet::put`].
    pub(crate) fn want(&mut self, of: T, draw: fn(&T, bool, bool) -> Vec<u8>) -> bool {
        if let Some((what, from)) = self.asked.take() {
            match from.try_recv() {
                Ok(data) => self.ready = Some((what, data)),
                Err(TryRecvError::Empty) => self.asked = Some((what, from)),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        let newest = self
            .asked
            .as_ref()
            .map(|a| a.0)
            .or(self.ready.as_ref().map(|r| r.0))
            .or(self.shown);
        if newest != Some(of) && self.asked.is_none() {
            let (tell, told) = std::sync::mpsc::channel();
            let bgra = crate::math::is_bgra(self.format);
            let srgb = [
                DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
            ]
            .iter()
            .any(|f| i64::from(f.0) == self.format);
            let drawing = std::thread::Builder::new()
                .name("vivr watch".into())
                .spawn(move || {
                    let _ = tell.send(draw(&of, bgra, srgb));
                });
            if drawing.is_ok() {
                self.asked = Some((of, told));
            }
        }
        self.ready.is_some()
    }

    /// Whether [`Sheet::put`] has where to put one now: the card is done with an earlier one.
    pub(crate) fn free(&self) -> bool {
        // SAFETY: our own fence.
        let done = unsafe { self.fence.GetCompletedValue() };
        self.slots.iter().any(|s| s.until <= done)
    }

    /// Puts the picture that is ready into the image `index` of the swapchain, which is acquired and
    /// waited for. Whether it did.
    ///
    /// # Safety
    /// As [`Sheet::new`]; with the image acquired.
    pub(crate) unsafe fn put(
        &mut self,
        queue: &ID3D12CommandQueue,
        index: usize,
    ) -> windows::core::Result<bool> {
        let done = self.fence.GetCompletedValue();
        let Some(image) = self.images.get(index) else {
            return Ok(false);
        };
        let Some(tex) = ID3D12Resource::from_raw_borrowed(image) else {
            return Ok(false);
        };
        let Some(slot) = self.slots.iter_mut().find(|s| s.until <= done) else {
            return Ok(false);
        };
        let Some((of, data)) = self.ready.take() else {
            return Ok(false);
        };
        let [width, height] = self.size;
        let row = width * 4; // a multiple of 256, as a copy wants its rows
        if data.len() != (row * height) as usize {
            return Ok(false);
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), slot.to, data.len());
        slot.allocator.Reset()?;
        slot.list.Reset(&slot.allocator, None)?;
        let borrowed = |r: &ID3D12Resource| {
            ManuallyDrop::new(std::mem::transmute_copy::<
                ID3D12Resource,
                Option<ID3D12Resource>,
            >(r))
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: borrowed(tex),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: borrowed(&slot.staging),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: DXGI_FORMAT(self.format as i32),
                        Width: width,
                        Height: height,
                        Depth: 1,
                        RowPitch: row,
                    },
                },
            },
        };
        // The runtime hands its images over (and wants them back) as render targets.
        slot.list.ResourceBarrier(&[crate::capture::transition(
            tex,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )]);
        slot.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        slot.list.ResourceBarrier(&[crate::capture::transition(
            tex,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )]);
        slot.list.Close()?;
        queue.ExecuteCommandLists(&[Some(slot.list.cast::<ID3D12CommandList>()?)]);
        self.value += 1;
        slot.until = self.value;
        queue.Signal(&self.fence, self.value)?;
        self.shown = Some(of);
        Ok(true)
    }
}

impl<T> Drop for Sheet<T> {
    fn drop(&mut self) {
        // What the card still reads stays until it is done; if it never is, for good.
        let began = Instant::now();
        // SAFETY: our own fence.
        while unsafe { self.fence.GetCompletedValue() } < self.value {
            if began.elapsed() > Duration::from_millis(500) {
                std::mem::forget(std::mem::take(&mut self.slots));
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::tests::{committed, download, one_software_device, tex_desc};
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use xr::Handle as _;

    /// Two pictures one after the other, each as it was drawn; the same one again is not drawn.
    #[test]
    fn a_sheet_shows_what_it_is_asked_for() {
        const SIZE: [u32; 2] = [64, 8];
        fn draw(of: &u8, _: bool, srgb: bool) -> Vec<u8> {
            assert!(!srgb);
            vec![*of; (SIZE[0] * SIZE[1] * 4) as usize]
        }
        let _turn = one_software_device();
        // SAFETY: Direct3D 12 calls on objects made here.
        unsafe {
            LoadLibraryW(w!("d3d12.dll")).unwrap();
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
                windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
                factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(
                &adapter,
                windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0,
                &mut device,
            )
            .unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
            let image = committed(
                &device,
                D3D12_HEAP_TYPE_DEFAULT,
                &tex_desc(
                    SIZE[0],
                    SIZE[1],
                    rgba,
                    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                ),
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            let mut sheet = Sheet::<u8>::new(
                &queue,
                xr::Swapchain::NULL,
                vec![image.as_raw()],
                i64::from(rgba.0),
                SIZE,
            )
            .unwrap();
            assert_eq!(sheet.shown(), None);
            for of in [7u8, 200] {
                let began = Instant::now();
                while !sheet.want(of, draw) {
                    assert!(began.elapsed() < Duration::from_secs(10), "never drawn");
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert!(sheet.free() && sheet.put(&queue, 0).unwrap());
                assert_eq!(sheet.shown(), Some(of));
                assert!(!sheet.want(of, draw) && sheet.asked.is_none());
                let state = D3D12_RESOURCE_STATE_RENDER_TARGET;
                let seen = download(&device, &queue, &image, state);
                assert!(seen.iter().all(|b| *b == of), "{of}: {:?}", &seen[..8]);
            }
            // No such image: nothing is put anywhere.
            assert!(!sheet.put(&queue, 1).unwrap());
        }
    }
}
