//! The present side: at every `Present` of the game's swap chain, a copy of the finished picture
//! for the headset thread, made on the swap chain's own queue (so it runs after everything Darner
//! put there for this frame), and a note of what the mod drew it with.
//!
//! This runs on Darner's presenting thread. It never waits: when the headset thread holds the
//! shared state, or no texture or command allocator is free yet, this frame is not copied.

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGISwapChain1, IDXGISwapChain3};

use crate::depth::{self, Depth};
use crate::dump;
use crate::log;
use crate::shm;

/// Textures the copies rotate through: the newest one (kept for the headset thread), the newest
/// one drawn for the other eye (alternate-eye stereo), one the headset thread may be reading on
/// the card, one to write next.
pub(crate) const SLOTS: usize = 4;
const ALLOCATORS: usize = 4;
/// How many presents back the mod's state is remembered (more than the largest delay).
const HISTORY: usize = 64;
/// The mod counts as turning the camera while its call counter moved this recently.
const GAME_STALE_MS: u128 = 500;

/// One copied picture.
#[derive(Clone)]
pub(crate) struct Frame {
    pub tex: ID3D12Resource,
    pub slot: usize,
    /// The copy is done on the card once the present-side fence reaches this.
    pub fence_value: u64,
    /// Counts presents (so the headset thread can tell a new picture).
    pub serial: u64,
    pub width: u32,
    pub height: u32,
    pub format: DXGI_FORMAT,
    /// The mod was turning the game camera with the headset when this picture was drawn.
    pub head_driven: bool,
    /// The VRP1 sequence number of the head pose it was drawn with (0: unknown).
    pub pose_seq: u32,
    /// The game camera's field of view then, as the mod set it (degrees; 0: unknown).
    pub fov_deg: f32,
    /// The depth the title drew this picture with, when it was copied (`depth.rs`).
    pub depth: Option<Depth>,
    /// The game's interface for this picture, apart (larp with `LARP_VR_UI`; `larpui.rs`).
    pub ui: Option<Ui>,
    /// The eye the game's camera was moved to for this picture (0 none, 1 left, 2 right).
    pub eye: u8,
    /// (0.5.19) The frame's stamp count (0: not known), and the camera the mod says it drew the
    /// frame with (`cam.rs`; for PureDark AFW).
    pub stamp: u32,
    pub cam: Option<crate::cam::Cam>,
    /// (0.5.51) The shape of the view in the picture (width over height, as tangents): narrower
    /// than the picture's own with `square_view`.
    pub aspect: f32,
    /// (0.5.107) How far off the middle it was drawn (`Cam::shift`).
    pub shift: [f32; 2],
}

/// The shape of the view in a picture of `width` x `height`: `drawn`, what the mod says it gave the
/// game's camera, or the picture's own (0, or a number that is no shape).
pub(crate) fn view_aspect(drawn: f32, width: u32, height: u32) -> f32 {
    if (0.5..3.0).contains(&drawn) {
        drawn
    } else if width > 0 && height > 0 {
        width as f32 / height as f32
    } else {
        16.0 / 9.0
    }
}

/// A copy of the game's interface (premultiplied alpha), in the same slot as its picture.
#[derive(Clone)]
pub(crate) struct Ui {
    pub tex: ID3D12Resource,
    pub width: u32,
    pub height: u32,
    /// A typed format to read it with.
    pub format: DXGI_FORMAT,
    /// (0.5.53) Height over width of the picture it covers whole: its own is another when it came
    /// as a plane (always 3840x2160: `titleui.rs`).
    pub shape: f32,
}

/// What the present side and the headset thread share.
pub(crate) struct Shared {
    pub device: Option<ID3D12Device>,
    /// Changes when the game's device does (the headset session must be made again).
    pub epoch: u64,
    /// Signalled on the swap chain's queue after each copy.
    pub copy_fence: Option<ID3D12Fence>,
    /// Signalled by the headset thread on its queue after each read of a slot (none: no reads).
    pub read_fence: Option<ID3D12Fence>,
    pub latest: Option<Frame>,
    /// Alternate-eye stereo: the newest picture drawn for the other eye than `latest`'s (its
    /// slot is kept while it is this).
    pub other: Option<Frame>,
    /// Per slot: the headset thread's reads of it are done once `read_fence` reaches this.
    pub busy_until: [u64; SLOTS],
    pub next_read: u64,
}

pub(crate) static SHARED: Mutex<Shared> = Mutex::new(Shared {
    device: None,
    epoch: 0,
    copy_fence: None,
    read_fence: None,
    latest: None,
    other: None,
    busy_until: [0; SLOTS],
    next_read: 0,
});

/// The headset session is showing pictures: copies are wanted.
pub(crate) static WANT_FRAMES: AtomicBool = AtomicBool::new(false);
/// Counters for the log.
pub(crate) static PRESENTS: AtomicU64 = AtomicU64::new(0);
pub(crate) static COPIES: AtomicU64 = AtomicU64::new(0);
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
/// Pictures tagged by the mod's built-frame report instead of `delay_frames`.
pub(crate) static FRAME_TAGGED: AtomicU64 = AtomicU64::new(0);
static FRAME_TAGS_SAID: AtomicBool = AtomicBool::new(false);
pub(crate) static UI_COPIES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Default)]
struct Sample {
    driven: bool,
    seq: u32,
    fov_deg: f32,
    eye: u8,
    /// (0.5.19) The frame's stamp count in VRG1 (0: not known).
    count: u32,
}

struct Gpu {
    device: ID3D12Device,
    fence: ID3D12Fence,
    next_fence: u64,
    allocators: Vec<ID3D12CommandAllocator>,
    allocator_fence: [u64; ALLOCATORS],
    next_allocator: usize,
    list: ID3D12GraphicsCommandList,
    ring: Vec<ID3D12Resource>,
    ring_desc: (u64, u32, DXGI_FORMAT),
    next_slot: usize,
    /// Textures of an earlier size: released once the card is done with the copies into them.
    graveyard: Vec<(u64, Vec<ID3D12Resource>)>,
    /// The interface's copies (one per slot, like `ring`), and their size and format.
    ui_ring: Vec<ID3D12Resource>,
    ui_desc: (u64, u32, DXGI_FORMAT),
    /// The last interface larp handed over that was copied (its `frame`).
    ui_frame: u64,
}

struct Capture {
    /// The swap chain, by address (it is only compared, and borrowed inside its own `Present`).
    chain: usize,
    /// Its width and height, when it told them.
    size: Option<(u32, u32)>,
    queue: ID3D12CommandQueue,
    gpu: Option<Gpu>,
    failed: bool,
    presents: u64,
    history: [Sample; HISTORY],
    last_calls: u32,
    last_calls_change: Option<Instant>,
    /// The mod's built-frame counter (VRG1 +40) last seen, and when it last moved.
    last_frame: u32,
    last_frame_change: Option<Instant>,
    logged_first: bool,
    /// The depth copy the last presents went with, and for how many presents it has not changed.
    depth_serial: u64,
    depth_age: u32,
    /// (0.5.51) What the last frame's camera said of its shape (`Cam::aspect`), and the pictures
    /// since then that came without a camera.
    drawn_aspect: f32,
    drawn_shift: [f32; 2],
    no_cam: u32,
}

/// Pictures without a camera until the last one's shape is no longer taken for theirs.
const NO_CAM_MOST: u32 = 60;

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

/// A swap chain with a side shorter than this is not the game's picture.
const MIN_GAME_SIDE: u32 = 256;

/// Whether a new swap chain of size `new` is some other program's, to be left alone while the
/// one of size `followed` is the game's. An unknown size is taken as the game's, and so is a tiny
/// one when nothing bigger is followed yet (the game's own replaces it later).
fn is_side_chain(new: Option<(u32, u32)>, followed: Option<(u32, u32)>) -> bool {
    let tiny = |(width, height): (u32, u32)| width.min(height) < MIN_GAME_SIDE;
    new.is_some_and(tiny) && followed.is_some_and(|size| !tiny(size))
}

/// Darner made a swap chain on `queue`: unless it is a side one, from now on its presents are the
/// game's pictures.
pub(crate) fn swap_chain_made(chain: IDXGISwapChain1, queue: ID3D12CommandQueue) {
    // SAFETY: plain calls on live objects.
    let size = unsafe {
        chain
            .GetDesc1()
            .ok()
            .map(|desc| (desc.Width, desc.Height, desc.Format.0, desc.BufferCount))
    };
    log!(
        "swap chain made: {size:?} (width, height, format, buffers) at {:#x}",
        chain.as_raw() as usize
    );
    // (0.5.113) 24: DXGI_FORMAT_R10G10B10A2_UNORM, the game's HDR10 picture.
    if size.is_some_and(|(width, _, format, _)| format == 24 && width > 64) {
        log!("the game draws in HDR: grey colours in the headset, and its HUD stays in the picture (turn HDR off in the runtime's settings, or hdr_off = true here)");
    }
    // (0.5.112) The card's clock, for `dlss_timing`.
    // SAFETY: a plain call on a live object.
    if let Ok(ticks) = unsafe { queue.GetTimestampFrequency() } {
        crate::center::TICKS.store(ticks, Ordering::Relaxed);
    }
    // (0.5.46) Other programs in the game's process make tiny swap chains of their own (two of
    // 64x64 in issue #11): following one would leave the headset on the game's last picture.
    // (One at the followed one's address: that one is gone.)
    let new = size.map(|(width, height, ..)| (width, height));
    let followed = {
        let cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        cap.as_ref()
            .filter(|c| c.chain != chain.as_raw() as usize)
            .and_then(|c| c.size)
    };
    if is_side_chain(new, followed) {
        log!("swap chain: too small to be the game's, left alone (still following {followed:?})");
        return;
    }
    // SAFETY: a plain call on a live object.
    if let Ok(window) = unsafe { chain.GetHwnd() } {
        crate::exit::note_window(window.0);
    }
    shm::create();
    // (0.5.19) The camera block the mod writes each frame's camera into (PureDark AFW, `square_view`).
    if !crate::cam::create() {
        log!("could not make Local\\VivrCam1 (no cameras, so no PureDark and no narrower view)");
    }

    // The headset thread works on the game's device: it learns of it (or of a new one) here.
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: a plain call on a live queue.
    let device = unsafe { queue.GetDevice(&mut device).ok().and(device) };
    let Some(device) = device else {
        log!("the swap chain's queue gave no device: nothing will be shown in the headset");
        return;
    };
    {
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        if !shared
            .device
            .as_ref()
            .is_some_and(|d| d.as_raw() == device.as_raw())
        {
            shared.device = Some(device);
            shared.epoch += 1;
        }
        // Pictures of the old swap chain are no longer offered.
        shared.latest = None;
        shared.copy_fence = None;
    }

    let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    // The old swap chain's textures are dropped below: first the card finishes the last copy
    // into them (a moment; a swap chain is only made again at a resize or a restart).
    if let Some(gpu) = cap.as_ref().and_then(|c| c.gpu.as_ref()) {
        let until = Instant::now() + std::time::Duration::from_millis(250);
        // SAFETY: a plain call on a live fence.
        while unsafe { gpu.fence.GetCompletedValue() } < gpu.next_fence && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    *cap = Some(Capture {
        chain: chain.as_raw() as usize,
        size: new,
        queue,
        gpu: None,
        failed: false,
        presents: 0,
        history: [Sample::default(); HISTORY],
        last_calls: 0,
        last_calls_change: None,
        last_frame: 0,
        last_frame_change: None,
        logged_first: false,
        depth_serial: 0,
        depth_age: 0,
        drawn_aspect: 0.0,
        drawn_shift: [0.0; 2],
        no_cam: 0,
    });
    drop(cap);
    crate::xr::start();
}

pub(crate) fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a copy of the pointer without a reference of its own; the field is
                // never dropped (ManuallyDrop), and the barrier does not outlive `resource`.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

impl Gpu {
    unsafe fn new(queue: &ID3D12CommandQueue) -> windows::core::Result<Gpu> {
        let mut device: Option<ID3D12Device> = None;
        queue.GetDevice(&mut device)?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let mut allocators = Vec::new();
        for _ in 0..ALLOCATORS {
            allocators.push(device.CreateCommandAllocator::<ID3D12CommandAllocator>(
                D3D12_COMMAND_LIST_TYPE_DIRECT,
            )?);
        }
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocators[0], None)?;
        list.Close()?;
        Ok(Gpu {
            device,
            fence,
            next_fence: 0,
            allocators,
            allocator_fence: [0; ALLOCATORS],
            next_allocator: 0,
            list,
            ring: Vec::new(),
            ring_desc: (0, 0, DXGI_FORMAT(0)),
            next_slot: 0,
            graveyard: Vec::new(),
            ui_ring: Vec::new(),
            ui_desc: (0, 0, DXGI_FORMAT(0)),
            ui_frame: 0,
        })
    }

    /// Textures like the back buffer, made again when its size or format changes.
    unsafe fn ensure_ring(&mut self, back: &D3D12_RESOURCE_DESC) -> windows::core::Result<()> {
        let want = (back.Width, back.Height, back.Format);
        if self.ring.len() == SLOTS && self.ring_desc == want {
            return Ok(());
        }
        if !self.ring.is_empty() {
            self.graveyard
                .push((self.next_fence, std::mem::take(&mut self.ring)));
        }
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: back.Width,
            Height: back.Height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: back.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        };
        let mut ring = Vec::new();
        for _ in 0..SLOTS {
            let mut tex: Option<ID3D12Resource> = None;
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                None,
                &mut tex,
            )?;
            ring.push(tex.ok_or_else(windows::core::Error::empty)?);
        }
        self.ring = ring;
        self.ring_desc = want;
        self.next_slot = 0;
        log!(
            "copies: {} textures of {}x{} format {}",
            SLOTS,
            back.Width,
            back.Height,
            back.Format.0
        );
        Ok(())
    }

    /// Textures like larp's interface copies, made again when their size or format changes.
    unsafe fn ensure_ui_ring(&mut self, source: &D3D12_RESOURCE_DESC) -> windows::core::Result<()> {
        let want = (source.Width, source.Height, source.Format);
        if self.ui_ring.len() == SLOTS && self.ui_desc == want {
            return Ok(());
        }
        if !self.ui_ring.is_empty() {
            self.graveyard
                .push((self.next_fence, std::mem::take(&mut self.ui_ring)));
        }
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: source.Width,
            Height: source.Height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: source.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        };
        let mut ring = Vec::new();
        for _ in 0..SLOTS {
            let mut tex: Option<ID3D12Resource> = None;
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                None,
                &mut tex,
            )?;
            ring.push(tex.ok_or_else(windows::core::Error::empty)?);
        }
        self.ui_ring = ring;
        self.ui_desc = want;
        log!(
            "interface: {} textures of {}x{} format {} for larp's interface",
            SLOTS,
            source.Width,
            source.Height,
            source.Format.0
        );
        Ok(())
    }
}

/// A typed format to read a texture of `format` with (runtimes and titles make some typeless).
pub(crate) fn readable(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    use windows::Win32::Graphics::Dxgi::Common::*;
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM => DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => {
            DXGI_FORMAT_R10G10B10A2_UNORM
        }
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => {
            DXGI_FORMAT_R16G16B16A16_FLOAT
        }
        DXGI_FORMAT_R16G16B16A16_UNORM => DXGI_FORMAT_R16G16B16A16_UNORM,
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        _ => return None,
    })
}

/// (0.5.27) The label (eye, pose, camera) of the picture presented now. By the present the game may
/// already have built its next frame (the frame lock holds presents, and the game goes on
/// meanwhile), and the newest frame built (`then`) is then the next one: each eye got the picture
/// of the other. The upscaling recorded for this picture noted its own frame (`drawn`).
fn label(then: Sample, drawn: Option<shm::GameFrame>, by_draw: bool) -> Sample {
    let Some(f) = drawn.filter(|f| f.count != 0 && then.count != 0) else {
        return then;
    };
    let ahead = then.count.wrapping_sub(f.count);
    LABEL_AHEAD[(ahead as usize).min(3)].fetch_add(1, Ordering::Relaxed);
    if !by_draw || ahead == 0 || ahead > 8 {
        return then;
    }
    let fov_deg = if f.fov_deg.is_finite() && (FOV_LEAST..170.0).contains(&f.fov_deg) {
        f.fov_deg
    } else {
        then.fov_deg
    };
    Sample {
        driven: then.driven,
        seq: f.seq,
        fov_deg,
        eye: f.eye,
        count: f.count,
    }
}

/// The narrowest field of view (degrees) taken from the mod: a scope's at its most (0.5.47).
const FOV_LEAST: f32 = 2.0;

/// Pictures whose present came with the game this many frames ahead of them (0, 1, 2, 3 or more).
pub(crate) static LABEL_AHEAD: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Called before every `Present` of any swap chain (`chain`: the one presenting).
pub(crate) unsafe fn on_present(chain: *mut std::ffi::c_void) {
    let Ok(mut guard) = CAPTURE.try_lock() else {
        return;
    };
    let Some(cap) = guard.as_mut() else { return };
    if cap.chain != chain as usize {
        return;
    }
    cap.presents += 1;
    PRESENTS.fetch_add(1, Ordering::Relaxed);

    // What the mod says about the frame it is on now; the picture presented now was drawn
    // `delay_frames` presents ago.
    let now = Instant::now();
    let state = shm::game_state().unwrap_or_default();
    if state.calls != cap.last_calls || cap.last_calls_change.is_none() {
        if state.calls != cap.last_calls {
            cap.last_calls_change = Some(now);
        }
        cap.last_calls = state.calls;
    }
    let fresh = cap
        .last_calls_change
        .is_some_and(|t| now.duration_since(t).as_millis() < GAME_STALE_MS);
    let sample = Sample {
        driven: fresh && state.flags & shm::GAME_HEAD_DRIVEN != 0,
        seq: state.applied_seq,
        fov_deg: state.fov_deg,
        eye: 0,
        count: 0,
    };
    cap.history[(cap.presents % HISTORY as u64) as usize] = sample;
    // Best: the mod's viewport hook names the pose (and the field of view) the newest built
    // frame's camera was made with; that frame is the picture presented now. Else: the pose the
    // mod applied `delay_frames` presents ago.
    let frame = shm::game_frame();
    if let Some(f) = frame {
        if f.count != cap.last_frame {
            cap.last_frame = f.count;
            cap.last_frame_change = Some(now);
        }
    }
    let by_frame = frame.filter(|_| {
        cap.last_frame_change
            .is_some_and(|t| now.duration_since(t).as_millis() < GAME_STALE_MS)
    });
    let then = if let Some(f) = by_frame {
        if !FRAME_TAGS_SAID.swap(true, Ordering::Relaxed) {
            log!("copies: each picture now takes the pose and field of view of the frame the game built it from (the mod's viewport hook); delay_frames is not used while that lasts");
        }
        FRAME_TAGGED.fetch_add(1, Ordering::Relaxed);
        Sample {
            driven: sample.driven,
            seq: f.seq,
            fov_deg: if f.fov_deg.is_finite() && (FOV_LEAST..170.0).contains(&f.fov_deg) {
                f.fov_deg
            } else {
                sample.fov_deg
            },
            eye: f.eye,
            count: f.count,
        }
    } else {
        let delay = u64::from(crate::config::delay_frames()).min(HISTORY as u64 - 1);
        if cap.presents > delay {
            cap.history[((cap.presents - delay) % HISTORY as u64) as usize]
        } else {
            sample
        }
    };

    dump::poll(cap.presents);
    if !(WANT_FRAMES.load(Ordering::Relaxed) || dump::armed()) || cap.failed {
        return;
    }
    // The depth of this picture: the newest copy whose list the card was given before now. One
    // that has not changed for a few presents is of an older picture (no upscaling now).
    let depth = if depth::wanted() {
        depth::submitted()
    } else {
        None
    };
    let depth = match depth {
        Some(d) => {
            if d.serial != cap.depth_serial {
                cap.depth_serial = d.serial;
                cap.depth_age = 0;
            } else {
                cap.depth_age = cap.depth_age.saturating_add(1);
            }
            (cap.depth_age <= 2 && d.made.elapsed() < depth::FRESH).then_some(d)
        }
        None => None,
    };
    let then = label(
        then,
        depth.as_ref().and_then(|d| d.frame),
        crate::config::get().label_by_draw,
    );
    if let Err(e) = copy_frame(cap, chain, then, depth) {
        cap.failed = true;
        log!("copies: stopped for this swap chain after an error: {e}");
    }
}

unsafe fn copy_frame(
    cap: &mut Capture,
    chain: *mut std::ffi::c_void,
    then: Sample,
    depth: Option<Depth>,
) -> windows::core::Result<()> {
    if cap.gpu.is_none() {
        let gpu = Gpu::new(&cap.queue)?;
        // The headset thread waits for this fence before it reads a picture.
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        shared.copy_fence = Some(gpu.fence.clone());
        shared.latest = None;
        shared.other = None;
        shared.busy_until = [0; SLOTS];
        drop(shared);
        cap.gpu = Some(gpu);
    }
    let Some(gpu) = cap.gpu.as_mut() else {
        return Ok(());
    };

    let Some(unknown) = windows::core::IUnknown::from_raw_borrowed(&chain) else {
        return Ok(());
    };
    let chain3: IDXGISwapChain3 = unknown.cast()?;
    let back: ID3D12Resource = chain3.GetBuffer(chain3.GetCurrentBackBufferIndex())?;
    let desc = back.GetDesc();
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.SampleDesc.Count != 1 {
        return Ok(());
    }
    gpu.ensure_ring(&desc)?;

    let done = gpu.fence.GetCompletedValue();
    gpu.graveyard.retain(|(value, _)| *value > done);

    // An allocator whose earlier list the card has finished.
    let a = gpu.next_allocator;
    if gpu.allocator_fence[a] > done {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    }
    // A texture that is neither the newest picture nor still read by the headset thread.
    let slot = {
        let Ok(shared) = SHARED.try_lock() else {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
            return Ok(());
        };
        let read_done = match &shared.read_fence {
            Some(f) => f.GetCompletedValue(),
            None => u64::MAX,
        };
        let newest = shared.latest.as_ref().map(|f| f.slot);
        let other = shared.other.as_ref().map(|f| f.slot);
        let mut pick = None;
        for i in 0..SLOTS {
            let s = (gpu.next_slot + i) % SLOTS;
            if Some(s) != newest && Some(s) != other && shared.busy_until[s] <= read_done {
                pick = Some(s);
                break;
            }
        }
        pick
    };
    let Some(slot) = slot else {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    };
    gpu.next_slot = (slot + 1) % SLOTS;

    let allocator = &gpu.allocators[a];
    allocator.Reset()?;
    gpu.list.Reset(allocator, None)?;
    let tex = &gpu.ring[slot].clone();
    gpu.list.ResourceBarrier(&[
        transition(
            &back,
            D3D12_RESOURCE_STATE_PRESENT,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        ),
        transition(
            tex,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_COPY_DEST,
        ),
    ]);
    gpu.list.CopyResource(tex, &back);
    let shape = desc.Height as f32 / desc.Width.max(1) as f32;
    let ui = copy_ui(gpu, slot, shape);
    // (0.5.51) Always: the camera also says the shape of the view (`square_view`). Without it (the
    // game builds no frame for a moment) the picture is still the last one: so is its shape.
    let cam = crate::cam::lookup(then.count);
    cap.no_cam = if cam.is_some() {
        0
    } else {
        cap.no_cam.saturating_add(1)
    };
    if let Some(c) = &cam {
        cap.drawn_aspect = c.aspect;
        cap.drawn_shift = c.shift;
    } else if cap.no_cam > NO_CAM_MOST {
        cap.drawn_aspect = 0.0;
        cap.drawn_shift = [0.0; 2];
    }
    let aspect = view_aspect(cap.drawn_aspect, desc.Width as u32, desc.Height);
    // A dump asked for (`dump.rs`): this picture and its depth are also read back, to files.
    let dumping = if dump::armed() {
        dump::record(
            &gpu.device,
            &gpu.list,
            &back,
            &desc,
            depth.as_ref(),
            (then.fov_deg, aspect, cap.drawn_shift),
            then.eye,
        )
    } else {
        None
    };
    gpu.list.ResourceBarrier(&[
        transition(
            &back,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_PRESENT,
        ),
        transition(
            tex,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        ),
    ]);
    gpu.list.Close()?;
    let list: ID3D12CommandList = gpu.list.cast()?;
    cap.queue.ExecuteCommandLists(&[Some(list)]);
    gpu.next_fence += 1;
    cap.queue.Signal(&gpu.fence, gpu.next_fence)?;
    gpu.allocator_fence[a] = gpu.next_fence;
    gpu.next_allocator = (a + 1) % ALLOCATORS;
    if let Some(d) = dumping {
        dump::finish(d, gpu.fence.clone(), gpu.next_fence);
    }

    let frame = Frame {
        tex: tex.clone(),
        slot,
        fence_value: gpu.next_fence,
        serial: cap.presents,
        width: desc.Width as u32,
        height: desc.Height,
        format: desc.Format,
        head_driven: then.driven,
        pose_seq: then.seq,
        fov_deg: then.fov_deg,
        depth,
        ui,
        eye: then.eye,
        stamp: then.count,
        aspect,
        shift: cap.drawn_shift,
        cam,
    };
    // Published even if the headset thread holds the lock for a moment: the copy is already on
    // the queue, and that thread holds the lock for a few assignments only.
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    // The picture it replaces stays as the other eye's when it was drawn for the other eye; a
    // picture between the eyes ends the alternation.
    let old = shared.latest.take();
    if frame.eye == 0 {
        shared.other = None;
    } else if let Some(o) = old.filter(|o| o.eye != 0 && o.eye != frame.eye) {
        shared.other = Some(o);
    } else if shared.other.as_ref().is_some_and(|o| o.eye == frame.eye) {
        shared.other = None;
    }
    shared.latest = Some(frame);
    drop(shared);
    COPIES.fetch_add(1, Ordering::Relaxed);
    if !cap.logged_first {
        cap.logged_first = true;
        log!(
            "copies: the first picture went to the headset thread ({}x{}, format {})",
            desc.Width,
            desc.Height,
            desc.Format.0
        );
    }
    Ok(())
}

/// The interface larp handed over for this present (`larpui.rs`), copied into the UI slot that
/// goes with picture slot `slot`, in the open list (on the swap chain's queue, so after larp's
/// own copy). None when there is none new, or it cannot be read. `shape`: the picture's height
/// over its width.
unsafe fn copy_ui(gpu: &mut Gpu, slot: usize, shape: f32) -> Option<Ui> {
    if !crate::config::get().ui_panel {
        return None;
    }
    let handed = crate::larpui::latest()?;
    if handed.frame == gpu.ui_frame {
        return None;
    }
    let raw = handed.texture as usize as *mut std::ffi::c_void;
    // A texture of larp's (this device), alive while larp keeps it for a few presents; ours
    // holds a reference from here.
    let source: ID3D12Resource = ID3D12Resource::from_raw_borrowed(&raw)?.clone();
    let desc = source.GetDesc();
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.SampleDesc.Count != 1
        || desc.DepthOrArraySize != 1
        || desc.MipLevels != 1
    {
        return None;
    }
    let Some(format) = readable(desc.Format) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            log!(
                "interface: larp's copy has format {}, which is not read here: no panel",
                desc.Format.0
            );
        }
        return None;
    };
    if let Err(e) = gpu.ensure_ui_ring(&desc) {
        log!("interface: no textures for it: {e}");
        return None;
    }
    gpu.ui_frame = handed.frame;
    let tex = gpu.ui_ring[slot].clone();
    // larp keeps its copies in the common state between uses; the title leaves a plane it presents
    // in the present state, which is the same one.
    gpu.list.ResourceBarrier(&[
        transition(
            &source,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        ),
        transition(
            &tex,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_COPY_DEST,
        ),
    ]);
    gpu.list.CopyResource(&tex, &source);
    gpu.list.ResourceBarrier(&[
        transition(
            &source,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_COMMON,
        ),
        transition(
            &tex,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        ),
    ]);
    // Kept until the card is done with this list (the graveyard holds it that long).
    gpu.graveyard.push((gpu.next_fence + 1, vec![source]));
    UI_COPIES.fetch_add(1, Ordering::Relaxed);
    Some(Ui {
        tex,
        width: desc.Width as u32,
        height: desc.Height,
        format,
        shape,
    })
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn the_label_is_the_drawn_frames() {
        let then = Sample {
            driven: true,
            seq: 21,
            fov_deg: 99.0,
            eye: 2,
            count: 11,
        };
        let drawn = |count, eye| {
            Some(shm::GameFrame {
                count,
                seq: 20,
                fov_deg: 98.0,
                eye,
            })
        };
        // The game is one frame ahead at the present: the picture is the one before, of the other eye.
        let s = label(then, drawn(10, 1), true);
        assert_eq!(
            (s.eye, s.count, s.seq, s.fov_deg, s.driven),
            (1, 10, 20, 98.0, true)
        );
        // Not ahead, unknown, nonsense or turned off: as before.
        for (d, on) in [
            (drawn(11, 2), true),
            (None, true),
            (drawn(0, 1), true),
            (drawn(12, 1), true),
            (drawn(10, 1), false),
        ] {
            let s = label(then, d, on);
            assert_eq!((s.eye, s.count, s.seq), (2, 11, 21));
        }
    }
}

#[cfg(test)]
mod chain_tests {
    use super::is_side_chain;

    #[test]
    fn tiny_swap_chains_do_not_replace_the_games() {
        let game = Some((3840, 2160));
        assert!(is_side_chain(Some((64, 64)), game));
        // A resize or a restart of the game's own.
        assert!(!is_side_chain(Some((1280, 720)), game));
        assert!(!is_side_chain(None, game));
        // Nothing bigger followed yet: taken, and then replaced by the game's.
        assert!(!is_side_chain(Some((64, 64)), None));
        assert!(!is_side_chain(game, Some((64, 64))));
    }
}
