//! The headset thread: an OpenXR session on the game's Direct3D 12 device.
//!
//! Every headset frame (72 to 120 a second) it reads where the head will be when that frame is
//! shown, publishes it for the mod (`Local\ViperVrPose`), and hands the runtime the newest game
//! picture together with the head pose that picture was drawn with. The game draws far fewer
//! pictures than the headset shows; the runtime turns each one to where the head really is at
//! every refresh, so the world stays put while the head moves.
//!
//! While the mod is not turning the game camera with the head (menus, cutscenes, VR off in the
//! game) the picture is a flat screen hung in front instead.
//!
//! The runtime is loaded straight from its manifest (the registry's `ActiveRuntime`), as the
//! Khronos loader does, so no `openxr_loader.dll` has to be shipped; API layers are not loaded.

use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use openxr_sys as xr;
use xr::pfn;
use xr::Handle as _;

use windows::core::{s, w, Interface, HSTRING};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Device, ID3D12Fence};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::capture::{self, Frame, SHARED, SLOTS};
use crate::config::{self, Config, Mode};
use crate::cut;
use crate::cuts;
use crate::dial;
use crate::math::{self, Pose};
use crate::padmap::{Mapper, Touch};
use crate::render::{Renderer, Stereo, UiLook};
use crate::sheet::Sheet;
use crate::{depth, larpui, log, manifest, pad, shm, DISABLED};

/// Head poses remembered by their sequence number (about 5 s at 90 a second).
const HISTORY: usize = 512;
/// The mod clamps the field of view it is asked for to this (degrees).
const GAME_FOV_MIN: f32 = 60.0;
const GAME_FOV_MAX: f32 = 120.0;
/// Pictures in a row that must agree before the view changes between VR and the flat screen.
const MODE_STREAK: u32 = 3;
const STATS_EVERY: Duration = Duration::from_secs(10);
/// The panel is shown while its last interface is this recent (the game draws one with every picture).
/// How wide the game's interface would be on the wrist (m), and there, from its face: where the middle of
/// the radar is above it and the foot of the corner with the stars and the gun (`math::WRIST_PARTS`).
const WRIST_WIDE: [f32; 2] = [0.57, 0.615];
const WRIST_RADAR_UP: f32 = 0.0032;
const WRIST_CORNER_UP: f32 = 0.0390;
/// (0.5.167) The watch's width, and how far from where the radar alone is shown it and the radar beside
/// it are (m, towards the fingers).
const DIAL_WIDE: f32 = 0.062;
const DIAL_AT: f32 = 0.030;
const RADAR_AT: f32 = -0.072;
const UI_FRESH: Duration = Duration::from_millis(300);

static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the headset thread (once).
pub(crate) fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("vivr_host headset".into())
        .spawn(|| {
            crate::guarded("the headset thread", run);
            capture::WANT_FRAMES.store(false, Ordering::SeqCst);
            shm::unpublish_pose();
            release_shared_reads();
            log!("headset: the thread has ended");
        });
    if let Err(e) = spawned {
        log!("headset: the thread could not be started: {e}");
    }
}

// --- The runtime ---------------------------------------------------------------------------------------

macro_rules! api {
    ($( $field:ident : $ty:ident = $name:literal ),* $(,)?) => {
        /// The runtime's functions, for one instance.
        struct Api {
            instance: xr::Instance,
            $( $field: pfn::$ty, )*
        }

        impl Api {
            unsafe fn load(gipa: pfn::GetInstanceProcAddr, instance: xr::Instance) -> Result<Api, String> {
                Ok(Api {
                    instance,
                    $( $field: {
                        let mut f: Option<pfn::VoidFunction> = None;
                        let r = gipa(instance, concat!($name, "\0").as_ptr().cast(), &mut f);
                        match f {
                            Some(f) if r == xr::Result::SUCCESS => std::mem::transmute::<pfn::VoidFunction, pfn::$ty>(f),
                            _ => return Err(format!("the runtime has no {} ({r:?})", $name)),
                        }
                    }, )*
                })
            }
        }
    };
}

api! {
    destroy_instance: DestroyInstance = "xrDestroyInstance",
    get_instance_properties: GetInstanceProperties = "xrGetInstanceProperties",
    poll_event: PollEvent = "xrPollEvent",
    get_system: GetSystem = "xrGetSystem",
    enumerate_view_configuration_views: EnumerateViewConfigurationViews = "xrEnumerateViewConfigurationViews",
    get_d3d12_graphics_requirements: GetD3D12GraphicsRequirementsKHR = "xrGetD3D12GraphicsRequirementsKHR",
    create_session: CreateSession = "xrCreateSession",
    destroy_session: DestroySession = "xrDestroySession",
    begin_session: BeginSession = "xrBeginSession",
    end_session: EndSession = "xrEndSession",
    create_reference_space: CreateReferenceSpace = "xrCreateReferenceSpace",
    destroy_space: DestroySpace = "xrDestroySpace",
    locate_space: LocateSpace = "xrLocateSpace",
    locate_views: LocateViews = "xrLocateViews",
    enumerate_swapchain_formats: EnumerateSwapchainFormats = "xrEnumerateSwapchainFormats",
    create_swapchain: CreateSwapchain = "xrCreateSwapchain",
    destroy_swapchain: DestroySwapchain = "xrDestroySwapchain",
    enumerate_swapchain_images: EnumerateSwapchainImages = "xrEnumerateSwapchainImages",
    acquire_swapchain_image: AcquireSwapchainImage = "xrAcquireSwapchainImage",
    wait_swapchain_image: WaitSwapchainImage = "xrWaitSwapchainImage",
    release_swapchain_image: ReleaseSwapchainImage = "xrReleaseSwapchainImage",
    wait_frame: WaitFrame = "xrWaitFrame",
    begin_frame: BeginFrame = "xrBeginFrame",
    end_frame: EndFrame = "xrEndFrame",
    string_to_path: StringToPath = "xrStringToPath",
    path_to_string: PathToString = "xrPathToString",
    create_action_set: CreateActionSet = "xrCreateActionSet",
    destroy_action_set: DestroyActionSet = "xrDestroyActionSet",
    create_action: CreateAction = "xrCreateAction",
    create_action_space: CreateActionSpace = "xrCreateActionSpace",
    suggest_interaction_profile_bindings: SuggestInteractionProfileBindings = "xrSuggestInteractionProfileBindings",
    attach_session_action_sets: AttachSessionActionSets = "xrAttachSessionActionSets",
    get_current_interaction_profile: GetCurrentInteractionProfile = "xrGetCurrentInteractionProfile",
    sync_actions: SyncActions = "xrSyncActions",
    get_action_state_boolean: GetActionStateBoolean = "xrGetActionStateBoolean",
    get_action_state_float: GetActionStateFloat = "xrGetActionStateFloat",
    get_action_state_vector2f: GetActionStateVector2f = "xrGetActionStateVector2f",
    apply_haptic_feedback: ApplyHapticFeedback = "xrApplyHapticFeedback",
    stop_haptic_feedback: StopHapticFeedback = "xrStopHapticFeedback",
}

#[path = "xr_input.rs"]
mod input;

/// An error result becomes an `Err` naming the call.
fn check(what: &str, r: xr::Result) -> Result<xr::Result, String> {
    if r.into_raw() < 0 {
        Err(format!("{what}: {r:?}"))
    } else {
        Ok(r)
    }
}

fn c_name(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn fixed_name<const N: usize>(text: &str) -> [c_char; N] {
    let mut out = [0 as c_char; N];
    for (o, b) in out.iter_mut().zip(text.bytes().take(N - 1)) {
        *o = b as c_char;
    }
    out
}

/// The manifest of the runtime to use: the settings' `runtime_json`, else `XR_RUNTIME_JSON`, else
/// the system's active runtime.
fn active_manifest() -> Option<PathBuf> {
    let named = config::runtime_json();
    if !named.is_empty() {
        return Some(PathBuf::from(named));
    }
    if let Some(env) = std::env::var_os("XR_RUNTIME_JSON").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(env));
    }
    let mut buf = vec![0u16; 2048];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: a buffer of the size given, in bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Khronos\\OpenXR\\1"),
            w!("ActiveRuntime"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let path = String::from_utf16_lossy(&buf[..len]);
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// A loaded runtime with an instance on it.
struct Runtime {
    api: Api,
    manifest: PathBuf,
    name: String,
    /// The Touch controllers' actions (none: switched off, or the runtime refused them).
    input: Option<input::Input>,
}

impl Runtime {
    unsafe fn open(manifest_path: &Path) -> Result<Runtime, String> {
        let text = std::fs::read_to_string(manifest_path).map_err(|e| {
            format!(
                "the runtime manifest {} cannot be read: {e}",
                manifest_path.display()
            )
        })?;
        let Some(library) = manifest::library_of(manifest_path, &text).filter(|l| l.is_absolute())
        else {
            return Err(format!(
                "the runtime manifest {} names no library",
                manifest_path.display()
            ));
        };
        let module = LoadLibraryExW(
            &HSTRING::from(library.as_os_str()),
            None,
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
        .map_err(|e| {
            format!(
                "the runtime library {} did not load: {e}",
                library.display()
            )
        })?;
        let Some(negotiate) = GetProcAddress(module, s!("xrNegotiateLoaderRuntimeInterface"))
        else {
            return Err(format!(
                "{} is not an OpenXR runtime (no xrNegotiateLoaderRuntimeInterface)",
                library.display()
            ));
        };
        let negotiate: pfn::NegotiateLoaderRuntimeInterface = std::mem::transmute(negotiate);
        let info = xr::NegotiateLoaderInfo {
            struct_type: xr::NegotiateLoaderInfo::TYPE,
            struct_version: xr::NegotiateLoaderInfo::VERSION,
            struct_size: size_of::<xr::NegotiateLoaderInfo>(),
            min_interface_version: 1,
            max_interface_version: 1,
            min_api_version: xr::Version::new(1, 0, 0),
            max_api_version: xr::Version::new(1, 0x3ff, 0xfff),
        };
        let mut request = xr::NegotiateRuntimeRequest {
            struct_type: xr::NegotiateRuntimeRequest::TYPE,
            struct_version: xr::NegotiateRuntimeRequest::VERSION,
            struct_size: size_of::<xr::NegotiateRuntimeRequest>(),
            runtime_interface_version: 0,
            runtime_api_version: xr::Version::new(0, 0, 0),
            get_instance_proc_addr: None,
        };
        check(
            "xrNegotiateLoaderRuntimeInterface",
            negotiate(&info, &mut request),
        )?;
        let Some(gipa) = request.get_instance_proc_addr else {
            return Err("the runtime gave no xrGetInstanceProcAddr".into());
        };

        let global = |name: &'static [u8]| -> Result<pfn::VoidFunction, String> {
            let mut f: Option<pfn::VoidFunction> = None;
            let r = gipa(xr::Instance::NULL, name.as_ptr().cast(), &mut f);
            f.filter(|_| r == xr::Result::SUCCESS).ok_or_else(|| {
                format!(
                    "the runtime has no {} ({r:?})",
                    String::from_utf8_lossy(&name[..name.len() - 1])
                )
            })
        };
        let enumerate: pfn::EnumerateInstanceExtensionProperties =
            std::mem::transmute(global(b"xrEnumerateInstanceExtensionProperties\0")?);
        let create: pfn::CreateInstance = std::mem::transmute(global(b"xrCreateInstance\0")?);

        // Direct3D 12 is the one thing needed of it.
        let mut count = 0u32;
        check(
            "xrEnumerateInstanceExtensionProperties",
            enumerate(std::ptr::null(), 0, &mut count, std::ptr::null_mut()),
        )?;
        let mut extensions = vec![
            xr::ExtensionProperties {
                ty: xr::StructureType::EXTENSION_PROPERTIES,
                next: std::ptr::null_mut(),
                extension_name: [0; xr::MAX_EXTENSION_NAME_SIZE],
                extension_version: 0,
            };
            count as usize
        ];
        check(
            "xrEnumerateInstanceExtensionProperties",
            enumerate(std::ptr::null(), count, &mut count, extensions.as_mut_ptr()),
        )?;
        let d3d12 = "XR_KHR_D3D12_enable";
        if !extensions
            .iter()
            .take(count as usize)
            .any(|e| c_name(&e.extension_name) == d3d12)
        {
            return Err(format!(
                "the runtime of {} cannot work with Direct3D 12 (no {d3d12})",
                manifest_path.display()
            ));
        }

        let names = [xr::KHR_D3D12_ENABLE_EXTENSION_NAME.as_ptr() as *const c_char];
        let create_info = xr::InstanceCreateInfo {
            ty: xr::StructureType::INSTANCE_CREATE_INFO,
            next: std::ptr::null(),
            create_flags: xr::InstanceCreateFlags::EMPTY,
            application_info: xr::ApplicationInfo {
                application_name: fixed_name("vivr_host"),
                application_version: 1,
                engine_name: fixed_name("vivr_host"),
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            enabled_api_layer_count: 0,
            enabled_api_layer_names: std::ptr::null(),
            enabled_extension_count: names.len() as u32,
            enabled_extension_names: names.as_ptr(),
        };
        let mut instance = xr::Instance::NULL;
        check("xrCreateInstance", create(&create_info, &mut instance))?;
        let api = match Api::load(gipa, instance) {
            Ok(api) => api,
            Err(e) => {
                let mut f: Option<pfn::VoidFunction> = None;
                gipa(instance, c"xrDestroyInstance".as_ptr(), &mut f);
                if let Some(f) = f {
                    let destroy: pfn::DestroyInstance = std::mem::transmute(f);
                    destroy(instance);
                }
                return Err(e);
            }
        };
        let mut props = xr::InstanceProperties {
            ty: xr::StructureType::INSTANCE_PROPERTIES,
            next: std::ptr::null_mut(),
            runtime_version: xr::Version::new(0, 0, 0),
            runtime_name: [0; xr::MAX_RUNTIME_NAME_SIZE],
        };
        let name = if (api.get_instance_properties)(instance, &mut props).into_raw() >= 0 {
            let v = props.runtime_version;
            format!(
                "{} {}.{}.{}",
                c_name(&props.runtime_name),
                v.major(),
                v.minor(),
                v.patch()
            )
        } else {
            "?".into()
        };
        let input = if config::get().controllers && pad::hooked() {
            match input::Input::new(&api) {
                Ok(i) => Some(i),
                Err(e) => {
                    log!("headset: the Quest controllers cannot be read: {e}");
                    None
                }
            }
        } else {
            None
        };
        Ok(Runtime {
            api,
            manifest: manifest_path.to_path_buf(),
            name,
            input,
        })
    }

    /// The headset, when one is connected to this runtime.
    unsafe fn system(&self) -> Result<Option<xr::SystemId>, String> {
        let info = xr::SystemGetInfo {
            ty: xr::StructureType::SYSTEM_GET_INFO,
            next: std::ptr::null(),
            form_factor: xr::FormFactor::HEAD_MOUNTED_DISPLAY,
        };
        let mut id = xr::SystemId::NULL;
        match (self.api.get_system)(self.api.instance, &info, &mut id) {
            xr::Result::ERROR_FORM_FACTOR_UNAVAILABLE => Ok(None),
            r => check("xrGetSystem", r).map(|_| Some(id)),
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: the instance is ours and every session on it is gone (they borrow `self`).
        unsafe {
            if let Some(input) = self.input.take() {
                input.destroy(&self.api);
            }
            (self.api.destroy_instance)(self.api.instance);
        }
    }
}

// --- Hotkeys -------------------------------------------------------------------------------------------

const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;
const VK_PRIOR: i32 = 0x21;
const VK_NEXT: i32 = 0x22;
const VK_END: i32 = 0x23;
const VK_HOME: i32 = 0x24;
const VK_LEFT: i32 = 0x25;
const VK_UP: i32 = 0x26;
const VK_RIGHT: i32 = 0x27;
const VK_DOWN: i32 = 0x28;
const VK_INSERT: i32 = 0x2D;
const VK_MULTIPLY: i32 = 0x6A;
const VK_ADD: i32 = 0x6B;
const VK_SUBTRACT: i32 = 0x6D;
const VK_NUMPAD0: i32 = 0x60;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    DelayUp,
    DelayDown,
    Smaller,
    Bigger,
    Recentre,
    NextMode,
    StereoToggle,
    StereoMore,
    StereoLess,
    PanelToggle,
    PanelBigger,
    PanelSmaller,
    ReticleToggle,
}

const KEYS: [(i32, Action, bool); 13] = [
    (VK_PRIOR, Action::DelayUp, false),
    (VK_NEXT, Action::DelayDown, false),
    (VK_LEFT, Action::Smaller, true),
    (VK_RIGHT, Action::Bigger, true),
    (VK_HOME, Action::Recentre, false),
    (VK_END, Action::NextMode, false),
    (VK_INSERT, Action::StereoToggle, false),
    (VK_UP, Action::StereoMore, true),
    (VK_DOWN, Action::StereoLess, true),
    (VK_MULTIPLY, Action::PanelToggle, false),
    (VK_ADD, Action::PanelBigger, true),
    (VK_SUBTRACT, Action::PanelSmaller, true),
    // The same chord as the HUD mod's reticle key: both hide it, both show it.
    (VK_NUMPAD0, Action::ReticleToggle, false),
];

struct Keys {
    held: [bool; KEYS.len()],
    next_repeat: Instant,
}

fn key_down(vk: i32) -> bool {
    // SAFETY: a plain call.
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

/// The window in front belongs to this process (the keys are for the game, not for another
/// program).
fn in_front() -> bool {
    // SAFETY: plain calls; a null window gives no process.
    unsafe {
        let window = GetForegroundWindow();
        if window.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

impl Keys {
    fn new() -> Keys {
        Keys {
            held: [false; KEYS.len()],
            next_repeat: Instant::now(),
        }
    }

    /// Ctrl+Alt+key presses since the last call (the size keys repeat while held).
    fn poll(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        let chord = key_down(VK_CONTROL) && key_down(VK_MENU) && in_front();
        let now = Instant::now();
        for (i, (vk, action, repeats)) in KEYS.iter().enumerate() {
            let down = chord && key_down(*vk);
            if down && !self.held[i] {
                out.push(*action);
                self.next_repeat = now + Duration::from_millis(400);
            } else if down && *repeats && now >= self.next_repeat {
                out.push(*action);
                self.next_repeat = now + Duration::from_millis(60);
            }
            self.held[i] = down;
        }
        out
    }
}

// --- The session ---------------------------------------------------------------------------------------

/// Why a session ended, and what to do next.
enum End {
    /// Try a session again on the same runtime after this long.
    Again(Duration),
    /// Let go of the runtime too, and start over after this long.
    Leave(Duration),
}

struct Chain {
    handle: xr::Swapchain,
    width: u32,
    height: u32,
    /// The size of the game pictures it was made for.
    source: (u32, u32),
    /// An image of it has been released: it may be shown.
    released: bool,
}

/// What the runtime says of the eyes: how far apart (m), how high they see (radians) and how far to
/// a side either does (a tangent); and each one's angles (left, right, up, down; radians).
#[derive(Clone, Copy)]
struct Eyes {
    ipd: f32,
    vertical: f32,
    side: f32,
    each: [[f32; 4]; 2],
}

/// The view a picture was drawn with: how high (degrees), its shape and its shift.
#[derive(Clone, Copy)]
struct Lens {
    fov_deg: f32,
    aspect: f32,
    shift: [f32; 2],
}

impl Lens {
    fn of(f: &Frame) -> Lens {
        Lens {
            fov_deg: f.fov_deg,
            aspect: f.aspect,
            shift: f.shift,
        }
    }
}

/// The picture in the headset's swapchain now.
#[derive(Clone, Copy)]
struct Shown {
    /// The head pose the game drew it with, when known.
    pose: Option<Pose>,
    fov_deg: f32,
    width: u32,
    height: u32,
    /// (0.5.51) The shape of the view in it (`Frame::aspect`).
    aspect: f32,
    /// (0.5.107) The view in each eye's picture (left, right; the same, in the one for both).
    lens: [Lens; 2],
    /// It is in the two eye swapchains (a picture for each eye), not in the one for both.
    stereo: bool,
    /// (0.5.12, pure alternate eyes) Each eye's picture is its own, drawn with its own head pose
    /// (left, right); None: both eyes take `pose`.
    eye_poses: Option<[Option<Pose>; 2]>,
    /// The VRP1 sequence of `pose`, for the marks of the same frame.
    pose_seq: u32,
    /// (0.5.47) It is what is seen in a rifle's scope: where that is shown.
    scope: Option<crate::marks::Mark>,
}

#[derive(Default)]
struct Stats {
    /// `capture::FRAME_TAGGED` at the last report.
    frame_tagged: u64,
    frames: u32,
    rendered: u32,
    pictures: u32,
    /// Headset frames between the head pose a picture was built with and the picture reaching the
    /// headset loop: how many pictures, the sum and the most.
    age: [u32; 3],
    /// The farthest a hand was given ahead of its place (`hands_ahead`, metres).
    lead: f32,
    not_ready: u32,
    no_label: u32,
    vr_frames: u32,
    presents: u64,
    copies: u64,
    skipped: u64,
    /// Headset frames in which each hand (left, right) was placed.
    hands: [u32; 2],
    /// Pictures drawn for each eye apart, and the depth counters at the last report.
    stereo_pictures: u32,
    /// Of those, pictures the mod drew for one eye (alternate-eye stereo), and how many of them
    /// had the other eye's own last picture for its gaps.
    alternate_pictures: u32,
    alternate_with_own: u32,
    /// (0.5.12) Of those, drawn as pure alternate eyes (each eye its own picture).
    alternate_pure: u32,
    /// (0.5.19) Of those, with the other eye made by PureDark AFW.
    puredark: u32,
    flat_for_no_depth: u32,
    depth_copies: u64,
    depth_submitted: u64,
    evaluates: u64,
    /// Interfaces drawn into the panel, and headset frames that showed it.
    ui_pictures: u32,
    ui_frames: u32,
    ui_copies: u64,
}

struct Session<'a> {
    rt: &'a Runtime,
    device: ID3D12Device,
    epoch: u64,
    handle: xr::Session,
    local: xr::Space,
    view: xr::Space,
    renderer: Renderer,
    formats: Vec<i64>,
    max_size: (u32, u32),
    state: xr::SessionState,
    /// A reference space changed (the runtime recentred): the head's position is not given to
    /// the mod until then (0.5.5).
    no_position_until: Option<Instant>,
    /// For the log: the head's position is being withheld (session not focused).
    position_held: bool,
    /// Short cuts of the picture: what is needed to log them and to ride them out (0.5.11).
    cuts: cuts::Cuts,
    running: bool,
    chain: Option<Chain>,
    /// The swapchains of the stereo picture (left, right), and what they were made for (the
    /// game picture's size and the settings' widest eye picture).
    eyes: Option<[Chain; 2]>,
    eye_key: (u32, u32, u32),
    /// The swapchain of the interface panel, and when an interface was last drawn into it.
    ui_chain: Option<Chain>,
    /// (0.5.86) Its images have rows for the markers' parts below; its last one has them drawn; and
    /// whether the markers are open.
    ui_room: u32,
    /// (0.5.176) What is left out of the panel now, being on the wrist (`math::OFF_*`).
    ui_off: u32,
    ui_off_said: bool,
    /// The last picture was seen through a scope.
    scoped: bool,
    ui_markers: bool,
    markers: math::Markers,
    /// (0.5.95) The picture whose interface is in its last image: the game's next one may come
    /// without, and the markers are where they are for the picture they were drawn with.
    ui_of: Option<Shown>,
    ui_drawn_at: Option<Instant>,
    /// (0.5.53) Height over width of the picture that interface covers.
    ui_shape: f32,
    /// The left controller, for what is shown on the wrist, and whether it was shown.
    wrist_hand: Option<Pose>,
    /// (0.5.176) When it was last there: what the wrist shows is left out of the panel only then.
    wrist_seen: Option<Instant>,
    /// (0.5.42) The rings of light (marks.rs): what the mod says, and their picture (made once;
    /// `marks_failed`: it cannot be).
    marks: crate::marks::Marks,
    marks_chain: Option<xr::Swapchain>,
    marks_failed: bool,
    /// (0.5.47) The scope's black frame with its cross, made the first time (`Some(None)`: it
    /// cannot be).
    scope_chain: Option<Option<xr::Swapchain>>,
    wrist_shown: bool,
    /// (0.5.167) What the mod says for the watch (watch.rs); the pictures of the watch and of the
    /// rounds beside the gun (made the first time; `sheets_failed`: they cannot be); and where the
    /// subtitles by who speaks are.
    watch: crate::watch::Watch,
    dial: Option<Sheet<dial::Face>>,
    rounds: Option<Sheet<dial::Rounds>>,
    sheets_failed: bool,
    speech: crate::speech::Speech,
    /// Where the panel floats (follows the head lazily), and when it was last placed.
    ui_follow: math::LazyFollow,
    ui_placed_at: Option<Instant>,
    /// The distance between the eyes, metres, as the runtime last said.
    ipd: f32,
    shown: Option<Shown>,
    last_serial: u64,
    history: Vec<(u32, Pose)>,
    head: Option<Pose>,
    /// The vertical field of view asked of the game (degrees).
    game_fov_deg: f32,
    /// (0.5.51) The shape of the view last asked of the game (0: its picture's), for the log; and
    /// the picture is around the head with the interface out of it.
    square: f32,
    square_ok: bool,
    /// (0.5.107) Each eye's own view is asked for (`lens_view`), how many times that changed, and the
    /// last picture was drawn for one eye.
    lens: bool,
    lens_times: u32,
    turns: bool,
    /// (0.5.52) Wider while the head turns (`square_turn_ms`).
    turn_wide: crate::turnwide::TurnWide,
    pose_published: bool,
    last_head_seq: u32,
    /// How long after that a picture is shown (`hands_ahead`).
    delay: crate::handlead::Delay,
    /// (0.5.18) The head pose given to the game, smoothed (`head_filter`).
    head_filter: crate::headfilter::HeadFilter,
    /// (0.5.18) `aim_eye`: how far the parallax has moved to the other eye now (-1 to 1, slewed),
    /// and when it was last moved.
    aim_shift: f32,
    aim_at: Option<Instant>,
    frame_no: u32,
    /// Showing the picture around the head (else the flat screen), and for how many pictures in
    /// a row the mod has said otherwise.
    vr: bool,
    streak: u32,
    anchor: Option<Pose>,
    keys: Keys,
    /// The controllers: read in this session, their pad so far, seen once, rumble sent.
    controllers: bool,
    mapper: Mapper,
    wheel: crate::wheel::Wheel,
    /// The left hand's last good heading (`move_dir = hand`).
    hand_yaw: Option<f32>,
    controllers_seen: bool,
    buzz: [input::Buzz; 2],
    /// The limit on a rumble the game never takes back, and how often it acted.
    rumble_limit: crate::rumble::Limit,
    guns: crate::rumble::Guns,
    rumble_cuts: u32,
    /// The left grip taps LB now (padmap.rs), and how many times it has.
    picked_up: bool,
    pick_ups: u32,
    /// The spaces that follow the two controllers (left, right), and whether the hands were
    /// published (to say once when they go).
    hand_spaces: Option<[xr::Space; 2]>,
    /// Where the controllers point, for the laser on the game's menus (0.5.151, laser.rs).
    aim_spaces: Option<[xr::Space; 2]>,
    laser: crate::laser::Laser,
    hands_published: bool,
    hands_seen: bool,
    stats: Stats,
    stats_at: Instant,
    checked_at: Instant,
    manifest_checked_at: Instant,
    started: Instant,
}

const IDENTITY: xr::Posef = xr::Posef {
    orientation: xr::Quaternionf {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    },
    position: xr::Vector3f {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    },
};

fn to_xr(p: Pose) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf {
            x: p.q[0],
            y: p.q[1],
            z: p.q[2],
            w: p.q[3],
        },
        position: xr::Vector3f {
            x: p.p[0],
            y: p.p[1],
            z: p.p[2],
        },
    }
}

fn from_xr(p: xr::Posef) -> Pose {
    Pose {
        q: [
            p.orientation.x,
            p.orientation.y,
            p.orientation.z,
            p.orientation.w,
        ],
        p: [p.position.x, p.position.y, p.position.z],
    }
}

/// The present side no longer waits for reads of the headset thread.
fn release_shared_reads() {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.read_fence = None;
    shared.busy_until = [0; SLOTS];
    shared.next_read = 0;
}

fn shared_device() -> Option<(ID3D12Device, u64)> {
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.device.clone().map(|d| (d, shared.epoch))
}

fn shared_epoch() -> u64 {
    SHARED.lock().unwrap_or_else(|e| e.into_inner()).epoch
}

impl<'a> Session<'a> {
    unsafe fn create(
        rt: &'a Runtime,
        system: xr::SystemId,
        device: &ID3D12Device,
        epoch: u64,
    ) -> Result<Session<'a>, String> {
        let api = &rt.api;

        let blank_view = xr::ViewConfigurationView {
            ty: xr::StructureType::VIEW_CONFIGURATION_VIEW,
            next: std::ptr::null_mut(),
            recommended_image_rect_width: 0,
            max_image_rect_width: 0,
            recommended_image_rect_height: 0,
            max_image_rect_height: 0,
            recommended_swapchain_sample_count: 0,
            max_swapchain_sample_count: 0,
        };
        let mut views = [blank_view, blank_view];
        let mut count = 0u32;
        check(
            "xrEnumerateViewConfigurationViews",
            (api.enumerate_view_configuration_views)(
                api.instance,
                system,
                xr::ViewConfigurationType::PRIMARY_STEREO,
                2,
                &mut count,
                views.as_mut_ptr(),
            ),
        )?;
        let max_size = (
            views[0].max_image_rect_width,
            views[0].max_image_rect_height,
        );

        let mut requirements = xr::GraphicsRequirementsD3D12KHR {
            ty: xr::StructureType::GRAPHICS_REQUIREMENTS_D3D12_KHR,
            next: std::ptr::null_mut(),
            adapter_luid: xr::platform::LUID {
                LowPart: 0,
                HighPart: 0,
            },
            min_feature_level: 0,
        };
        check(
            "xrGetD3D12GraphicsRequirementsKHR",
            (api.get_d3d12_graphics_requirements)(api.instance, system, &mut requirements),
        )?;
        let ours = device.GetAdapterLuid();
        let theirs = requirements.adapter_luid;
        if (ours.LowPart, ours.HighPart) != (theirs.LowPart, theirs.HighPart) {
            return Err(format!(
                "the headset is on another graphics card ({:08x}:{:08x}) than the game ({:08x}:{:08x}): both must use the same one",
                theirs.HighPart, theirs.LowPart, ours.HighPart, ours.LowPart
            ));
        }

        let renderer = Renderer::new(device)?;
        let binding = xr::GraphicsBindingD3D12KHR {
            ty: xr::StructureType::GRAPHICS_BINDING_D3D12_KHR,
            next: std::ptr::null(),
            device: device.as_raw(),
            queue: renderer.queue().as_raw(),
        };
        let info = xr::SessionCreateInfo {
            ty: xr::StructureType::SESSION_CREATE_INFO,
            next: (&binding as *const xr::GraphicsBindingD3D12KHR).cast(),
            create_flags: xr::SessionCreateFlags::EMPTY,
            system_id: system,
        };
        let mut handle = xr::Session::NULL;
        check(
            "xrCreateSession",
            (api.create_session)(api.instance, &info, &mut handle),
        )?;

        let now = Instant::now();
        // From here on `Drop` undoes whatever was made.
        let mut session = Session {
            rt,
            device: device.clone(),
            epoch,
            handle,
            local: xr::Space::NULL,
            view: xr::Space::NULL,
            renderer,
            formats: Vec::new(),
            max_size,
            state: xr::SessionState::UNKNOWN,
            no_position_until: None,
            position_held: false,
            cuts: cuts::Cuts::default(),
            running: false,
            chain: None,
            eyes: None,
            eye_key: (0, 0, 0),
            ui_chain: None,
            ui_room: 0,
            ui_off: 0,
            ui_off_said: false,
            scoped: false,
            ui_markers: false,
            markers: math::Markers::default(),
            ui_of: None,
            ui_drawn_at: None,
            ui_shape: math::UI_SHAPE,
            wrist_hand: None,
            wrist_seen: None,
            marks: Default::default(),
            marks_chain: None,
            marks_failed: false,
            scope_chain: None,
            wrist_shown: false,
            watch: Default::default(),
            dial: None,
            rounds: None,
            sheets_failed: false,
            speech: Default::default(),
            ui_follow: math::LazyFollow::default(),
            ui_placed_at: None,
            ipd: 0.0,
            shown: None,
            last_serial: 0,
            history: vec![(0, Pose::IDENTITY); HISTORY],
            head: None,
            game_fov_deg: 0.0,
            square: 0.0,
            square_ok: false,
            lens: false,
            lens_times: 0,
            turns: false,
            turn_wide: crate::turnwide::TurnWide::default(),
            pose_published: false,
            last_head_seq: 0,
            delay: crate::handlead::Delay::default(),
            head_filter: crate::headfilter::HeadFilter::default(),
            aim_shift: 0.0,
            aim_at: None,
            frame_no: 0,
            vr: false,
            streak: 0,
            anchor: None,
            keys: Keys::new(),
            controllers: false,
            mapper: Mapper::default(),
            wheel: Default::default(),
            hand_yaw: None,
            controllers_seen: false,
            buzz: input::Buzz::new(),
            rumble_limit: Default::default(),
            guns: Default::default(),
            rumble_cuts: 0,
            picked_up: false,
            pick_ups: 0,
            hand_spaces: None,
            aim_spaces: None,
            laser: crate::laser::Laser::default(),
            hands_published: false,
            hands_seen: false,
            stats: Stats::default(),
            stats_at: now,
            checked_at: now,
            manifest_checked_at: now,
            started: now,
        };
        for (kind, space) in [
            (xr::ReferenceSpaceType::LOCAL, &mut session.local),
            (xr::ReferenceSpaceType::VIEW, &mut session.view),
        ] {
            let info = xr::ReferenceSpaceCreateInfo {
                ty: xr::StructureType::REFERENCE_SPACE_CREATE_INFO,
                next: std::ptr::null(),
                reference_space_type: kind,
                pose_in_reference_space: IDENTITY,
            };
            check(
                "xrCreateReferenceSpace",
                (api.create_reference_space)(handle, &info, space),
            )?;
        }
        let mut count = 0u32;
        check(
            "xrEnumerateSwapchainFormats",
            (api.enumerate_swapchain_formats)(handle, 0, &mut count, std::ptr::null_mut()),
        )?;
        let mut formats = vec![0i64; count as usize];
        check(
            "xrEnumerateSwapchainFormats",
            (api.enumerate_swapchain_formats)(handle, count, &mut count, formats.as_mut_ptr()),
        )?;
        formats.truncate(count as usize);
        session.formats = formats;
        if let Some(input) = &rt.input {
            match input.attach(api, handle) {
                Ok(()) => {
                    session.controllers = true;
                    match input.spaces(api, handle) {
                        Ok(spaces) => session.hand_spaces = Some(spaces),
                        Err(e) => log!("headset: where the controllers are cannot be read in this session (the arms will not follow them): {e}"),
                    }
                    match input.aim_spaces(api, handle) {
                        Ok(spaces) => session.aim_spaces = Some(spaces),
                        Err(e) => log!("headset: where the controllers point cannot be read (no laser on the menus): {e}"),
                    }
                }
                Err(e) => {
                    log!("headset: the Quest controllers cannot be read in this session: {e}")
                }
            }
        }

        // The present side waits for this session's reads from now on.
        {
            let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            shared.read_fence = Some(session.renderer.read_fence().clone());
            shared.busy_until = [0; SLOTS];
            shared.next_read = 0;
        }
        log!(
            "headset: session made (pictures up to {}x{} per eye; swapchain formats {:?})",
            max_size.0,
            max_size.1,
            session.formats
        );
        Ok(session)
    }

    // --- Events ---

    unsafe fn poll_events(&mut self) -> Option<End> {
        let api = &self.rt.api;
        loop {
            let mut event = xr::EventDataBuffer {
                ty: xr::StructureType::EVENT_DATA_BUFFER,
                next: std::ptr::null(),
                varying: [0; 4000],
            };
            if (api.poll_event)(api.instance, &mut event) != xr::Result::SUCCESS {
                return None;
            }
            if event.ty == xr::StructureType::EVENT_DATA_INSTANCE_LOSS_PENDING {
                log!("headset: the runtime is going away");
                return Some(End::Leave(Duration::from_secs(5)));
            }
            if event.ty == xr::StructureType::EVENT_DATA_INTERACTION_PROFILE_CHANGED {
                if let (true, Some(input)) = (self.controllers, &self.rt.input) {
                    let profile = input.profile(api, self.handle);
                    log!(
                        "headset: controllers: {}",
                        if profile.is_empty() {
                            "none in use".to_string()
                        } else {
                            profile
                        }
                    );
                }
                continue;
            }
            if event.ty == xr::StructureType::EVENT_DATA_REFERENCE_SPACE_CHANGE_PENDING {
                let changed = &*(&event as *const xr::EventDataBuffer)
                    .cast::<xr::EventDataReferenceSpaceChangePending>();
                if changed.session.into_raw() == self.handle.into_raw() {
                    self.no_position_until = Some(Instant::now() + Duration::from_secs(1));
                    log!(
                        "headset: espacio de referencia cambiado (recentrado): {:?}; the head's position is not given to the mod for 1 s",
                        changed.reference_space_type
                    );
                }
                continue;
            }
            if event.ty != xr::StructureType::EVENT_DATA_SESSION_STATE_CHANGED {
                continue;
            }
            let changed =
                &*(&event as *const xr::EventDataBuffer).cast::<xr::EventDataSessionStateChanged>();
            if changed.session.into_raw() != self.handle.into_raw() {
                continue;
            }
            let was = self.state;
            self.state = changed.state;
            log!("headset: session state {:?}", self.state);
            // A focus taken away for a moment (the runtime's own overlay) is a cut the player
            // may see: logged with the clock, and the head's place is still given for a while.
            let now = Instant::now();
            if was == xr::SessionState::FOCUSED && self.state != xr::SessionState::FOCUSED {
                self.cuts.unfocused_at = Some(now);
                cut!(
                    self.cuts,
                    "el visor quita el foco a la sesion (estado {:?})",
                    self.state
                );
            } else if self.state == xr::SessionState::FOCUSED {
                if let Some(t) = self.cuts.unfocused_at.take() {
                    cut!(
                        self.cuts,
                        "el visor devuelve el foco tras {} ms",
                        now.duration_since(t).as_millis()
                    );
                }
            }
            match self.state {
                xr::SessionState::READY => {
                    let info = xr::SessionBeginInfo {
                        ty: xr::StructureType::SESSION_BEGIN_INFO,
                        next: std::ptr::null(),
                        primary_view_configuration_type: xr::ViewConfigurationType::PRIMARY_STEREO,
                    };
                    match check("xrBeginSession", (api.begin_session)(self.handle, &info)) {
                        Ok(_) => self.running = true,
                        Err(e) => {
                            log!("headset: {e}");
                            return Some(End::Again(Duration::from_secs(10)));
                        }
                    }
                }
                xr::SessionState::STOPPING => {
                    self.running = false;
                    self.idle();
                    if let Err(e) = check("xrEndSession", (api.end_session)(self.handle)) {
                        log!("headset: {e}");
                        return Some(End::Again(Duration::from_secs(10)));
                    }
                }
                xr::SessionState::EXITING => return Some(End::Again(Duration::from_secs(15))),
                xr::SessionState::LOSS_PENDING => return Some(End::Leave(Duration::from_secs(5))),
                _ => {}
            }
        }
    }

    /// No pictures are shown: none are asked of the present side, and the mod is told the head
    /// is gone.
    fn idle(&mut self) {
        capture::WANT_FRAMES.store(false, Ordering::Relaxed);
        depth::XR_WANTS.store(false, Ordering::Relaxed);
        crate::center::AROUND.store(false, Ordering::Relaxed);
        if self.pose_published {
            self.pose_published = false;
            shm::unpublish_pose();
        }
        if self.hands_published {
            self.hands_published = false;
            shm::unpublish_hands();
        }
        self.laser.stop();
    }

    /// Things looked at about once a second: the settings file, and reasons to end the session.
    fn housekeeping(&mut self) -> Option<End> {
        let now = Instant::now();
        if now.duration_since(self.checked_at) < Duration::from_secs(1) {
            return None;
        }
        self.checked_at = now;
        if DISABLED.load(Ordering::Relaxed) {
            return Some(End::Leave(Duration::ZERO));
        }
        config::load(false);
        crate::icons::tell_shown();
        if !config::get().enabled {
            log!("headset: switched off in the settings");
            return Some(End::Leave(Duration::from_secs(1)));
        }
        if shared_epoch() != self.epoch {
            log!("headset: the game has a new graphics device: the session is made again");
            return Some(End::Again(Duration::from_millis(500)));
        }
        if now.duration_since(self.manifest_checked_at) >= Duration::from_secs(10) {
            self.manifest_checked_at = now;
            if active_manifest().is_some_and(|m| m != self.rt.manifest) {
                log!("headset: the active OpenXR runtime has changed");
                return Some(End::Leave(Duration::from_secs(1)));
            }
        }
        None
    }

    // --- One headset frame ---

    unsafe fn locate_head(&self, time: xr::Time) -> Result<(Option<Pose>, bool), String> {
        let mut location = xr::SpaceLocation {
            ty: xr::StructureType::SPACE_LOCATION,
            next: std::ptr::null_mut(),
            location_flags: xr::SpaceLocationFlags::EMPTY,
            pose: IDENTITY,
        };
        check(
            "xrLocateSpace",
            (self.rt.api.locate_space)(self.view, self.local, time, &mut location),
        )?;
        let flags = location.location_flags.into_raw();
        let pose = from_xr(location.pose);
        let oriented = flags & xr::SpaceLocationFlags::ORIENTATION_VALID.into_raw() != 0
            && math::is_unit(pose.q);
        let placed = flags & xr::SpaceLocationFlags::POSITION_VALID.into_raw() != 0
            && pose.p.iter().all(|v| v.is_finite());
        Ok((
            oriented.then_some(Pose {
                q: pose.q,
                p: if placed { pose.p } else { [0.0; 3] },
            }),
            placed,
        ))
    }

    /// The distance between the eyes, the headset's vertical field of view (radians) and how far
    /// to a side either eye sees (a tangent), when the runtime says.
    unsafe fn locate_eyes(&self, time: xr::Time) -> Option<Eyes> {
        let info = xr::ViewLocateInfo {
            ty: xr::StructureType::VIEW_LOCATE_INFO,
            next: std::ptr::null(),
            view_configuration_type: xr::ViewConfigurationType::PRIMARY_STEREO,
            display_time: time,
            space: self.view,
        };
        let mut state = xr::ViewState {
            ty: xr::StructureType::VIEW_STATE,
            next: std::ptr::null_mut(),
            view_state_flags: xr::ViewStateFlags::EMPTY,
        };
        let blank = xr::View {
            ty: xr::StructureType::VIEW,
            next: std::ptr::null_mut(),
            pose: IDENTITY,
            fov: xr::Fovf {
                angle_left: 0.0,
                angle_right: 0.0,
                angle_up: 0.0,
                angle_down: 0.0,
            },
        };
        let mut views = [blank, blank];
        let mut count = 0u32;
        let r = (self.rt.api.locate_views)(
            self.handle,
            &info,
            &mut state,
            2,
            &mut count,
            views.as_mut_ptr(),
        );
        if r.into_raw() < 0 || count < 2 {
            return None;
        }
        let (a, b) = (views[0].pose.position, views[1].pose.position);
        let ipd = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt();
        let vertical = views
            .iter()
            .map(|v| v.fov.angle_up - v.fov.angle_down)
            .fold(0.0f32, f32::max);
        let side = views
            .iter()
            .flat_map(|v| [-v.fov.angle_left, v.fov.angle_right])
            .fold(0.0f32, f32::max)
            .min(1.4)
            .tan();
        let angles = |f: &xr::Fovf| [f.angle_left, f.angle_right, f.angle_up, f.angle_down];
        let each = [angles(&views[0].fov), angles(&views[1].fov)];
        (ipd.is_finite() && vertical.is_finite() && vertical > 0.1).then_some(Eyes {
            ipd,
            vertical,
            side,
            each,
        })
    }

    /// Publishes the head for the mod and remembers it by its sequence number.
    fn publish(
        &mut self,
        cfg: &Config,
        head: Option<Pose>,
        placed: bool,
        eyes: Option<Eyes>,
        at: xr::Time,
    ) {
        let wanted = if cfg.fov_v_deg > 0.0 {
            cfg.fov_v_deg
        } else {
            match eyes {
                Some(e) => e.vertical.to_degrees() * cfg.fov_margin,
                None => 0.0,
            }
        };
        let mut flags = 0;
        let mut fov = [0.0f32; 4];
        if wanted > 0.0 {
            // What the mod will set: it clamps the same way.
            self.game_fov_deg = wanted.clamp(GAME_FOV_MIN, GAME_FOV_MAX);
            let half_v = self.game_fov_deg.to_radians() * 0.5;
            // (0.5.51) As wide as the eyes see (vivr 0.9.190 takes the shape from here). Only with
            // the picture around the head and the interface out of it (it is made for the whole
            // picture and would be squeezed): from when its panel is seen until the flat screen.
            let around = match cfg.mode {
                Mode::Screen => false,
                Mode::Vr => true,
                Mode::Auto => self.vr,
            };
            self.square_ok = around
                && cfg.ui_panel
                && (self.square_ok || crate::titleui::panel_shown())
                && crate::cam::ready();
            let square = eyes
                .filter(|_| cfg.square_view && self.square_ok && !cfg.fov_horizontal)
                .and_then(|e| {
                    math::square_aspect(e.side, half_v.tan(), cfg.square_margin, 16.0 / 9.0)
                });
            if (square.unwrap_or(0.0) - self.square).abs() > 0.02 {
                self.square = square.unwrap_or(0.0);
                log!(
                    "headset: the game is asked for a view of shape {:.3} (the eyes see up to {:.3} to a side and {:.3} up, as tangents)",
                    square.unwrap_or(16.0 / 9.0),
                    eyes.map_or(0.0, |e| e.side),
                    half_v.tan()
                );
            }
            let lens = eyes
                .filter(|_| square.is_some() && self.lens_ok(cfg))
                .and_then(|e| math::EyeView::of(e.each[0], e.each[1]))
                .map(|v| v.times(cfg.square_margin, cfg.fov_margin))
                .filter(|v| (GAME_FOV_MIN..GAME_FOV_MAX).contains(&v.fov_deg()));
            if lens.is_some() != self.lens {
                self.lens = lens.is_some();
                self.lens_times += 1;
                // (Off and on with the weapon wheel: not a line each time.)
                if self.lens_times <= 6 {
                    log!(
                        "headset: lens_view: {} (the eyes see, in degrees left, right, up, down: {:.1?} and {:.1?})",
                        match lens {
                            Some(v) => format!("the game is asked for each eye's own view, {v:.3?}"),
                            None => "the same view for both eyes".into(),
                        },
                        eyes.map_or([0.0; 4], |e| e.each[0].map(f32::to_degrees)),
                        eyes.map_or([0.0; 4], |e| e.each[1].map(f32::to_degrees)),
                    );
                }
            }
            // (0.5.52) Wider while the head turns: the picture must still cover the eyes when it
            // gets to them. (Not in the log above: it would be a line at each turn.)
            let shape = match (square, eyes) {
                _ if lens.is_some() => 16.0 / 9.0,
                (Some(usual), Some(Eyes { side, .. })) => {
                    let tv = half_v.tan();
                    let shape = self.turn_wide.step(
                        head,
                        at.as_nanos(),
                        side,
                        usual * tv,
                        cfg.square_turn_ms,
                    ) / tv;
                    math::asked_shape(shape)
                }
                _ => {
                    self.turn_wide.reset();
                    16.0 / 9.0
                }
            };
            let half_h = (half_v.tan() * shape).atan();
            fov = [-half_h, half_h, half_v, -half_v];
            flags |= shm::FLAG_FOV;
            // (0.5.107) Of each eye, only what it sees.
            if let (Some(v), Some(Eyes { side, .. })) = (lens, eyes) {
                let tv = v.half().1;
                let v = v.turned(self.turn_wide.step(
                    head,
                    at.as_nanos(),
                    side,
                    v.out,
                    cfg.square_turn_ms,
                ));
                self.game_fov_deg = v.fov_deg();
                fov = v.angles(math::asked_shape(v.half().0 / tv));
            }
        }
        let mut pose = head.unwrap_or(Pose::IDENTITY);
        // Out of focus (headset off, the runtime's menu) or just after a recentre, the head's
        // position means nothing for the player: the orientation still goes, the position not
        // (0.5.5).
        let focused = self.state == xr::SessionState::FOCUSED;
        let recentring = self.no_position_until.is_some_and(|t| Instant::now() < t);
        // (0.5.11) A focus lost for a moment only (under cuts::FOCUS_GRACE) keeps the place.
        let hold = self.cuts.focus_withheld(focused, Instant::now()) || recentring;
        if hold != self.position_held {
            self.position_held = hold;
            log!(
                "headset: the head's position {} the mod ({})",
                if hold {
                    "is no longer given to"
                } else {
                    "is given again to"
                },
                if !focused {
                    "session not focused"
                } else if recentring {
                    "recentre"
                } else {
                    "focused"
                }
            );
        }
        if head.is_some() {
            flags |= shm::FLAG_ORIENTATION;
            if placed && !hold {
                flags |= shm::FLAG_POSITION;
            }
        }
        // (0.5.18) The pose given to the game (and remembered for its pictures) smoothed; the
        // picture is sent with it and the runtime turns it to the real head. Held or lost: the
        // filter starts again.
        if cfg.head_filter && head.is_some() && !hold {
            pose = self
                .head_filter
                .step(pose, placed, cfg.head_dead_zone, Instant::now());
        } else {
            self.head_filter.reset();
        }
        self.frame_no = self.frame_no.wrapping_add(1);
        let seq = shm::publish_pose(&shm::PoseSample {
            flags,
            time_us: self.started.elapsed().as_micros() as u64,
            orient: pose.q,
            pos: pose.p,
            ipd: eyes.map_or(0.0, |e| e.ipd),
            fov,
            frame: self.frame_no,
        });
        self.pose_published = true;
        self.last_head_seq = seq;
        if seq != 0 && head.is_some() {
            self.history[(seq as usize >> 1) % HISTORY] = (seq, pose);
        }
        self.head = head;
    }

    /// (0.5.107) The game can be asked for a view of its own for each eye now: every picture is drawn for
    /// one eye, and the other's is made by us or is its own last one; and the mod knows how. Not with
    /// the weapon wheel or the markers open: they are kept in the world from one picture to the next.
    fn lens_ok(&self, cfg: &Config) -> bool {
        cfg.lens_view
            && cfg.stereo
            && cfg.stereo_alternate
            && cfg.stereo_alternate_pure
            && cfg.own_other_eye
            && cfg.fov_v_deg <= 0.0
            && self.turns
            && crate::cam::knows_shift()
            && !crate::pad::weapon_wheel()
            && !self.markers.open()
    }

    fn pose_of(&self, seq: u32) -> Option<Pose> {
        if seq == 0 {
            return None;
        }
        let (stored, pose) = self.history[(seq as usize >> 1) % HISTORY];
        (stored == seq).then_some(pose)
    }

    fn hotkeys(&mut self, cfg: &Config) {
        if !cfg.hotkeys {
            return;
        }
        for action in self.keys.poll() {
            match action {
                Action::DelayUp | Action::DelayDown => {
                    let c = config::update(|c| {
                        c.delay_frames = if action == Action::DelayUp {
                            c.delay_frames + 1
                        } else {
                            c.delay_frames.saturating_sub(1)
                        }
                    });
                    log!(
                        "hotkey: delay_frames = {} (to keep it, write it in vivr_host.toml)",
                        c.delay_frames
                    );
                }
                Action::Smaller | Action::Bigger => {
                    let c = config::update(|c| {
                        c.image_scale += if action == Action::Bigger {
                            0.01
                        } else {
                            -0.01
                        }
                    });
                    log!(
                        "hotkey: image_scale = {:.2} (to keep it, write it in vivr_host.toml)",
                        c.image_scale
                    );
                }
                Action::Recentre => {
                    self.anchor = None;
                    log!("hotkey: the flat screen is hung in front again");
                }
                Action::NextMode => {
                    let c = config::update(|c| {
                        c.mode = match c.mode {
                            Mode::Auto => Mode::Screen,
                            Mode::Screen => Mode::Vr,
                            Mode::Vr => Mode::Auto,
                        }
                    });
                    log!("hotkey: mode = {:?}", c.mode);
                }
                Action::StereoToggle => {
                    let c = config::update(|c| c.stereo = !c.stereo);
                    log!(
                        "hotkey: stereo = {} (to keep it, write it in vivr_host.toml)",
                        c.stereo
                    );
                }
                Action::PanelToggle => {
                    let c = config::update(|c| c.ui_panel = !c.ui_panel);
                    log!(
                        "hotkey: ui_panel = {} (to keep it, write it in vivr_host.toml)",
                        c.ui_panel
                    );
                }
                Action::PanelBigger | Action::PanelSmaller => {
                    let c = config::update(|c| {
                        c.ui_width *= if action == Action::PanelBigger {
                            1.03
                        } else {
                            1.0 / 1.03
                        }
                    });
                    log!(
                        "hotkey: ui_width = {:.2} m (to keep it, write it in vivr_host.toml)",
                        c.ui_width
                    );
                }
                Action::ReticleToggle => {
                    let c = config::update(|c| c.ui_hide_reticle = !c.ui_hide_reticle);
                    log!(
                        "hotkey: ui_hide_reticle = {} (to keep it, write it in vivr_host.toml)",
                        c.ui_hide_reticle
                    );
                }
                Action::StereoMore | Action::StereoLess => {
                    let c = config::update(|c| {
                        c.stereo_strength += if action == Action::StereoMore {
                            0.1
                        } else {
                            -0.1
                        }
                    });
                    log!(
                        "hotkey: stereo_strength = {:.1} (to keep it, write it in vivr_host.toml)",
                        c.stereo_strength
                    );
                }
            }
        }
    }

    /// The controllers become the game's pad, and the game's rumble goes to them. Returns what
    /// they say now (`None`: the runtime gives them to no one).
    unsafe fn read_controllers(&mut self, cfg: &Config) -> Result<Option<Touch>, String> {
        let Some(input) = self.rt.input.as_ref().filter(|_| self.controllers) else {
            return Ok(None);
        };
        let api = &self.rt.api;
        let touch = input.read(api, self.handle)?;
        if touch.is_some() && !self.controllers_seen {
            self.controllers_seen = true;
            log!("headset: the Quest controllers are in use: they now act as the game's pad 1");
        }
        if !self.controllers_seen {
            return Ok(touch);
        }
        // Once seen, the pad stays plugged in (still, while the controllers say nothing) until
        // the session ends: a pad that comes and goes would pause the game.
        let now_ms = self.started.elapsed().as_millis() as u64;
        let (left_free, at_belt) = (crate::pad::left_free(), crate::pad::at_belt());
        let pickup = crate::pad::pickup_near();
        let easy = crate::pad::easy();
        let mapped = touch
            .map(|t| crate::padmap::Touch {
                left_free: left_free && t.left_trigger < 0.3,
                at_belt,
                pickup,
                easy,
                ..t
            })
            .map(|t| self.mapper.map(&t, now_ms, cfg.dead_zone));
        let picks_up = self.mapper.picks_up(now_ms);
        if picks_up && !self.picked_up {
            self.pick_ups += 1;
            if self.pick_ups <= 40 {
                log!("pad: the left grip tapped next to something to pick up = LB for the game");
            }
        }
        self.picked_up = picks_up;
        pad::set(Some(mapped.unwrap_or(crate::padmap::Pad {
            b_over: true,
            ..Default::default()
        })));
        let (mut low, mut high) = pad::rumble();
        if cfg.vibration_limit {
            let on_foot =
                crate::shm::game_state().is_some_and(|g| g.flags & crate::shm::GAME_ON_FOOT != 0);
            let (out, cut) = self.rumble_limit.step((low, high), on_foot, Instant::now());
            if let Some(why) = cut {
                self.rumble_cuts += 1;
                if self.rumble_cuts <= 40 {
                    log!("headset: the game's rumble ({low:.2}, {high:.2}) did not stop ({why:?}, on foot {on_foot}): silenced ({} so far)", self.rumble_cuts);
                }
            }
            (low, high) = out;
        }
        // (0.5.18) `vibration_mix`: each hand also gets part of the other motor (idea from larp-vr's
        // rumble mix, GPL-3.0, github.com/egaliTechnology/larp-vr, crates/larp-gpu/src/vr/mod.rs).
        let m = cfg.vibration_mix;
        let (low, high) = (low.max(high * m), high.max(low * m));
        let strength = if touch.is_some() {
            [low * cfg.vibration, high * cfg.vibration]
        } else {
            [0.0; 2]
        };
        let flags = crate::shm::game_state().map_or(0, |g| g.flags);
        let strength = self.guns.step(
            flags,
            strength,
            if touch.is_some() { cfg.vibration } else { 0.0 },
            Instant::now(),
        );
        let strength = if cfg.vibration > 0.0 {
            self.wheel.with_buzz(strength, Instant::now())
        } else {
            strength
        };
        // (0.5.167) A new wanted star, and the heart with little health.
        let now = Instant::now();
        self.watch.look(now);
        let strength = self.watch.with_buzz(
            strength,
            [cfg.police_alert, cfg.heartbeat],
            if touch.is_some() { cfg.vibration } else { 0.0 },
            !self.vr || shm::game_paused() || shm::scene(),
            now,
        );
        input.vibrate(
            api,
            self.handle,
            crate::fist::with_buzz(crate::holster::with_buzz(strength)),
            &mut self.buzz,
        );
        Ok(touch)
    }

    /// Publishes where the two controllers are at `time` (the head's time), for the mod's arms.
    unsafe fn publish_hands(&mut self, touch: Option<Touch>, time: xr::Time) {
        let (Some(input), Some(spaces)) = (self.rt.input.as_ref(), self.hand_spaces.as_ref())
        else {
            return;
        };
        let mut hands = match touch {
            Some(_) => input.locate(&self.rt.api, spaces, self.local, time),
            None => [shm::Hand::default(); 2],
        };
        if let Some(t) = touch {
            (hands[0].trigger, hands[0].grip, hands[0].buttons) =
                (t.left_trigger, t.left_grip, t.buttons[0]);
            (hands[1].trigger, hands[1].grip, hands[1].buttons) =
                (t.right_trigger, t.right_grip, t.buttons[1]);
            // (0.5.40) A grip that is the game's LB or RB (with the right stick pressed) is not a hand
            // that closes on something for the mod.
            for (hand, taken) in hands.iter_mut().zip(self.mapper.grips_taken()) {
                if taken {
                    hand.grip = 0.0;
                }
            }
        }
        // (0.5.41) Steering by hand. (0.5.63) Before the hands go to the mod: a left grip that is the
        // wheel's (wheel.rs) is not a hand that takes the gun.
        let placed = |h: &shm::Hand| (h.flags & shm::HAND_POSITION != 0).then_some(h.pos);
        let head = self
            .head
            .and_then(|h| math::flat_yaw(h.q).map(|y| (h.p, [-y.sin(), -y.cos()])));
        let steering = {
            let c = crate::config::get();
            crate::wheel::Seen {
                driving: touch.is_some() && c.wheel_hand && pad::driving(),
                left_there: c.wheel_two_hands && pad::at_wheel(),
                head,
                hands: [placed(&hands[0]), placed(&hands[1])],
                grips: [hands[0].grip, hands[1].grip],
            }
        };
        let held = self.wheel.step(&steering, Instant::now());
        pad::set_wheel(held, self.wheel.left_is_wheels());
        if self.wheel.left_is_wheels() {
            hands[0].grip = 0.0;
        }
        let whole = shm::HAND_POSITION | shm::HAND_ORIENTATION;
        self.wrist_hand = (hands[0].flags & whole == whole && math::is_unit(hands[0].orient))
            .then_some(Pose {
                q: hands[0].orient,
                p: hands[0].pos,
            });
        if self.wrist_hand.is_some() {
            self.wrist_seen = Some(Instant::now());
        }
        let any = hands.iter().any(|h| h.flags != 0);
        if any && !self.hands_seen {
            self.hands_seen = true;
            log!(
                "headset: the controllers are placed (left at {:.2?}, right at {:.2?}; head at {:.2?}): published for the mod's arms",
                hands[0].pos,
                hands[1].pos,
                self.head.map_or([0.0; 3], |h| h.p)
            );
        }
        // (0.5.123) Only for the mod: what is shown or asked here goes by where they are now.
        let share = crate::config::get().hands_ahead;
        // (`time` is `predict_ms` ahead already.)
        let ahead = self.delay.ahead(share) - crate::config::get().predict_ms * 1e-3;
        let mut given = hands;
        if touch.is_some() && ahead > 0.0 {
            let later = xr::Time::from_nanos(time.as_nanos() + (f64::from(ahead) * 1e9) as i64);
            let expected = input.locate(&self.rt.api, spaces, self.local, later);
            for (hand, then) in given.iter_mut().zip(expected) {
                if hand.flags & whole == whole && then.flags & whole == whole {
                    let (q, p) = (hand.orient, hand.pos);
                    let (then_q, then_p) = (then.orient, then.pos);
                    let pose = crate::handlead::lead(
                        Pose { q, p },
                        Pose {
                            q: then_q,
                            p: then_p,
                        },
                    );
                    self.stats.lead = self.stats.lead.max(cuts::distance(p, pose.p));
                    (hand.orient, hand.pos) = (pose.q, pose.p);
                }
            }
        }
        if any || self.hands_published {
            let stick = touch
                .map(|t| {
                    if self.mapper.stick_taken() {
                        [0.0; 2]
                    } else {
                        t.right_stick
                    }
                })
                .filter(|s| s.iter().all(|v| v.is_finite()));
            let left_stick = touch
                .map(|t| t.left_stick)
                .filter(|s| s.iter().all(|v| v.is_finite()));
            shm::publish_hands(
                &given,
                stick,
                left_stick,
                touch.is_some(),
                touch.is_some() && self.mapper.wheel_held(),
                held.is_some_and(|s| s.hands[0]),
                touch.is_some() && self.mapper.map_held(),
                self.started.elapsed().as_micros() as u64,
                self.last_head_seq,
                self.frame_no,
            );
            self.hands_published = any;
        }
        // (0.5.23) Fists: a fast swing of a closed hand is a punch (fist.rs).
        crate::fist::frame(
            self.head.filter(|_| touch.is_some()).map(|h| h.p),
            [placed(&hands[0]), placed(&hands[1])],
            [hands[0].trigger, hands[1].trigger],
        );
        self.stats.hands[0] += u32::from(hands[0].flags & shm::HAND_POSITION != 0);
        self.stats.hands[1] += u32::from(hands[1].flags & shm::HAND_POSITION != 0);
        self.hand_turn(touch.is_some().then_some(hands[0]));
    }

    /// The left hand's heading from the head's, for the pad (`move_dir = hand`). A hand that
    /// points nearly straight up or down keeps its last good heading.
    fn hand_turn(&mut self, left: Option<shm::Hand>) {
        let head = self.head.and_then(|h| math::flat_yaw(h.q));
        let hand = left
            .filter(|h| h.flags & shm::HAND_ORIENTATION != 0 && math::is_unit(h.orient))
            .and_then(|h| match math::flat_yaw(h.orient) {
                Some(y) => {
                    self.hand_yaw = Some(y);
                    Some(y)
                }
                None => self.hand_yaw,
            });
        if left.is_none() {
            self.hand_yaw = None;
        }
        pad::set_hand_turn(match (hand, head) {
            (Some(a), Some(b)) => Some(crate::padmap::hand_turn(a, b)),
            _ => None,
        });
    }

    unsafe fn drop_chain(&mut self) {
        self.renderer.clear_targets();
        if let Some(chain) = self.chain.take() {
            (self.rt.api.destroy_swapchain)(chain.handle);
        }
        if self.shown.is_some_and(|s| !s.stereo) {
            self.shown = None;
        }
    }

    unsafe fn drop_ui(&mut self) {
        self.renderer.clear_ui_targets();
        if let Some(chain) = self.ui_chain.take() {
            (self.rt.api.destroy_swapchain)(chain.handle);
        }
        self.ui_drawn_at = None;
    }

    /// The panel's swapchain for interfaces of `width` x `height`, `pixels` wide.
    unsafe fn ensure_ui(&mut self, width: u32, height: u32, pixels: u32) -> Result<(), String> {
        let h = ((u64::from(height.max(1)) * u64::from(pixels)) / u64::from(width.max(1))).max(1)
            as u32;
        let (w, h) = math::fit(pixels, h, self.max_size.0, self.max_size.1);
        // (0.5.86) Below it, room for the markers' parts.
        // (0.5.176) And under them, if it fits, for the wrist's.
        let room = [math::markers_room(h), math::markers_room_alone(h)]
            .into_iter()
            .find(|room| h + room <= self.max_size.1)
            .unwrap_or(0);
        if self
            .ui_chain
            .as_ref()
            .is_some_and(|c| c.source == (width, height) && c.width == w)
        {
            return Ok(());
        }
        self.drop_ui();
        let Some(format) = math::choose_format(&self.formats) else {
            return Err(format!(
                "the runtime offers no 8-bit colour format for the panel (it offers {:?})",
                self.formats
            ));
        };
        let (handle, raw) = self.make_swapchain(format, w, h + room)?;
        self.ui_room = room;
        self.ui_chain = Some(Chain {
            handle,
            width: w,
            height: h,
            source: (width, height),
            released: false,
        });
        self.renderer
            .set_ui_targets(&raw, DXGI_FORMAT(format as i32), w, h, room)?;
        log!("headset: interface panel: swapchain of {w}x{h}, format {format}, {} images, for the game's interface of {width}x{height}", raw.len());
        Ok(())
    }

    /// The panel's images have room for the wrist's parts.
    fn wrist_room(&self) -> bool {
        self.ui_chain
            .as_ref()
            .is_some_and(|c| self.ui_room >= math::markers_room(c.height))
    }

    /// (0.5.176) What to leave out of the panel because the left wrist shows it (`math::OFF_*`): only with
    /// that hand there, and not in the game's menus and scenes, in the mod's menu, at a scope nor with the
    /// weapon wheel open, which put other things in those places or show nothing on the wrist.
    fn off_panel(&mut self, cfg: &config::Config, markers: bool) -> u32 {
        const HERE: Duration = Duration::from_secs(5);
        let here = self.wrist_seen.is_some_and(|t| t.elapsed() < HERE);
        let plain = (markers || !crate::pad::weapon_wheel())
            && !crate::pad::mod_menu()
            && !shm::game_paused()
            && !shm::scene()
            && !self.scoped;
        let off = if cfg.ui_wrist_only && here && plain && self.wrist_room() {
            let low = if self.watch.calm() { math::OFF_LOW } else { 0 };
            let parts = if cfg.ui_wrist {
                math::OFF_RADAR | math::OFF_CORNER | low
            } else {
                0
            };
            let drawn = cfg.ui_watch && !self.sheets_failed;
            let health = drawn && self.watch.face(false).is_some();
            parts | if health { math::OFF_HEALTH } else { 0 }
        } else {
            0
        };
        if off != self.ui_off && (off == 0) != (self.ui_off == 0) && !self.ui_off_said {
            self.ui_off_said = true;
            log!("headset: what the wrist shows is left out of the panel ({off})");
        }
        self.ui_off = off;
        off
    }

    /// (0.5.151) The laser this frame: where the right controller points on the flat screen.
    unsafe fn point(
        &mut self,
        cfg: &config::Config,
        screen: Option<crate::laser::Screen>,
        touch: Option<Touch>,
        time: xr::Time,
    ) -> Option<crate::laser::Seen> {
        let screen = screen.filter(|_| cfg.menu_laser);
        let hand = match (&screen, touch, self.rt.input.as_ref(), &self.aim_spaces) {
            (Some(_), Some(_), Some(input), Some(spaces)) => {
                let right = input.locate(&self.rt.api, spaces, self.local, time)[1];
                let whole = shm::HAND_POSITION | shm::HAND_ORIENTATION;
                (right.flags & whole == whole).then_some(Pose {
                    q: right.orient,
                    p: right.pos,
                })
            }
            _ => None,
        };
        let trigger = touch.map_or(0.0, |t| t.right_trigger);
        self.laser.frame(cfg.menu_laser, screen, hand, trigger)
    }

    /// Its point on the screen and its beam, with the rings' picture.
    fn laser_quads(
        &self,
        chain: xr::Swapchain,
        seen: &crate::laser::Seen,
    ) -> [xr::CompositionLayerQuad; 2] {
        let side = crate::marks::SIDE as i32;
        let head = self.head.unwrap_or(Pose::IDENTITY).p;
        let left = if seen.found { side } else { 0 };
        let quad =
            |offset: [i32; 2], extent: i32, pose: Pose, size: [f32; 2]| xr::CompositionLayerQuad {
                ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
                next: std::ptr::null(),
                layer_flags: xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
                space: self.local,
                eye_visibility: xr::EyeVisibility::BOTH,
                sub_image: xr::SwapchainSubImage {
                    swapchain: chain,
                    image_rect: xr::Rect2Di {
                        offset: xr::Offset2Di {
                            x: offset[0],
                            y: offset[1],
                        },
                        extent: xr::Extent2Di {
                            width: extent,
                            height: extent,
                        },
                    },
                    image_array_index: 0,
                },
                pose: to_xr(pose),
                size: xr::Extent2Df {
                    width: size[0],
                    height: size[1],
                },
            };
        let at = Pose {
            q: crate::marks::facing(seen.at, head),
            p: seen.at,
        };
        // The even middle of that ring: 8 pixels of it.
        let middle = [left + side / 2 - 4, side / 2 - 4];
        let (beam, long) =
            crate::laser::beam(seen.from, seen.at, head).unwrap_or((Pose::IDENTITY, 0.0));
        [
            quad([left, 0], side, at, [0.05, 0.05]),
            quad(middle, 8, beam, [long, 0.004]),
        ]
    }

    /// (0.5.42) The rings' picture, made the first time one is shown.
    unsafe fn ensure_marks(&mut self) {
        if self.marks_chain.is_some() || self.marks_failed {
            return;
        }
        let made = (|| {
            let format = math::choose_format(&self.formats).ok_or("no 8-bit colour format")?;
            let data = crate::marks::pixels(math::is_bgra(format));
            self.make_still(
                format,
                crate::marks::TILES * crate::marks::SIDE,
                crate::marks::SIDE,
                &data,
            )
        })();
        match made {
            Ok(h) => {
                self.marks_chain = Some(h);
                log!("headset: the rings where a hand has something to do are ready");
            }
            Err(e) => {
                self.marks_failed = true;
                log!("headset: no rings where a hand has something to do: {e}");
            }
        }
    }

    /// (0.5.167) Has the watch and the rounds drawn as they are to be shown now (`None`: not shown).
    unsafe fn draw_sheets(&mut self, face: Option<dial::Face>, rounds: Option<dial::Rounds>) {
        if self.sheets_failed {
            return;
        }
        let r = (|| {
            if let Some(face) = face {
                if self.dial.is_none() {
                    self.dial = Some(self.make_sheet([dial::DIALS * dial::DIAL, dial::DIAL])?);
                }
                if let Some(s) = self.dial.as_mut() {
                    Self::fill_sheet(&self.rt.api, self.renderer.queue(), s, face, dial::dials)?;
                }
            }
            if let Some(rounds) = rounds {
                if self.rounds.is_none() {
                    self.rounds = Some(self.make_sheet(dial::ROUNDS)?);
                }
                if let Some(s) = self.rounds.as_mut() {
                    Self::fill_sheet(&self.rt.api, self.renderer.queue(), s, rounds, dial::rounds)?;
                }
            }
            Ok::<(), String>(())
        })();
        if let Err(e) = r {
            self.sheets_failed = true;
            log!("headset: no watch on the wrist nor rounds beside the gun: {e}");
        }
    }

    unsafe fn make_sheet<T: Copy + PartialEq + Send + 'static>(
        &self,
        size: [u32; 2],
    ) -> Result<Sheet<T>, String> {
        let format = math::choose_format(&self.formats).ok_or("no 8-bit colour format")?;
        let (chain, raw) = self.make_swapchain(format, size[0], size[1])?;
        let sheet = Sheet::new(self.renderer.queue(), chain, raw, format, size).map_err(|e| {
            (self.rt.api.destroy_swapchain)(chain);
            format!("its pictures: {e}")
        })?;
        log!(
            "headset: {} ready ({} x {})",
            if size == dial::ROUNDS {
                "the rounds beside the gun are"
            } else {
                "the watch on the wrist is"
            },
            size[0],
            size[1]
        );
        Ok(sheet)
    }

    unsafe fn fill_sheet<T: Copy + PartialEq + Send + 'static>(
        api: &Api,
        queue: &ID3D12CommandQueue,
        sheet: &mut Sheet<T>,
        of: T,
        draw: fn(&T, bool, bool) -> Vec<u8>,
    ) -> Result<(), String> {
        if !sheet.want(of, draw) || !sheet.free() {
            return Ok(());
        }
        let mut index = 0u32;
        check(
            "xrAcquireSwapchainImage",
            (api.acquire_swapchain_image)(sheet.chain, std::ptr::null(), &mut index),
        )?;
        // (It changes a few times a second at most: the image has long been let go of.)
        let wait = xr::SwapchainImageWaitInfo {
            ty: xr::StructureType::SWAPCHAIN_IMAGE_WAIT_INFO,
            next: std::ptr::null(),
            timeout: xr::Duration::from_nanos(500_000_000),
        };
        if check(
            "xrWaitSwapchainImage",
            (api.wait_swapchain_image)(sheet.chain, &wait),
        )? == xr::Result::TIMEOUT_EXPIRED
        {
            return Err("xrWaitSwapchainImage: no image in half a second".into());
        }
        let put = sheet.put(queue, index as usize);
        check(
            "xrReleaseSwapchainImage",
            (api.release_swapchain_image)(sheet.chain, std::ptr::null()),
        )?;
        match put {
            Ok(true) => Ok(()),
            Ok(false) => Err("a picture that could not be put there".into()),
            Err(e) => Err(format!("the picture: {e}")),
        }
    }

    /// A quad with part of a sheet (its pixels) at `pose`, `size` metres.
    fn sheet_quad(
        &self,
        swapchain: xr::Swapchain,
        px: [u32; 4],
        pose: Pose,
        size: [f32; 2],
    ) -> xr::CompositionLayerQuad {
        xr::CompositionLayerQuad {
            ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
            next: std::ptr::null(),
            layer_flags: xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
            space: self.local,
            eye_visibility: xr::EyeVisibility::BOTH,
            sub_image: xr::SwapchainSubImage {
                swapchain,
                image_rect: xr::Rect2Di {
                    offset: xr::Offset2Di {
                        x: px[0] as i32,
                        y: px[1] as i32,
                    },
                    extent: xr::Extent2Di {
                        width: px[2] as i32,
                        height: px[3] as i32,
                    },
                },
                image_array_index: 0,
            },
            pose: to_xr(pose),
            size: xr::Extent2Df {
                width: size[0],
                height: size[1],
            },
        }
    }

    unsafe fn ensure_scope(&mut self) {
        if self.scope_chain.is_some() {
            return;
        }
        let made = math::choose_format(&self.formats)
            .ok_or_else(|| String::from("no 8-bit colour format"))
            .and_then(|format| {
                let data = crate::marks::frame_pixels(math::is_bgra(format));
                self.make_still(
                    format,
                    crate::marks::FRAME_SIDE,
                    crate::marks::FRAME_SIDE,
                    &data,
                )
            });
        match &made {
            Ok(_) => log!("headset: the rifles' scope is ready"),
            Err(e) => log!("headset: no frame for the rifles' scope: {e}"),
        }
        self.scope_chain = Some(made.ok());
    }

    /// A swapchain with one picture that never changes.
    unsafe fn make_still(
        &self,
        format: i64,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<xr::Swapchain, String> {
        let (handle, raw) = self.make_swapchain(format, width, height)?;
        if let Err(e) = self.fill_still(handle, &raw, format, width, data) {
            (self.rt.api.destroy_swapchain)(handle);
            return Err(e);
        }
        Ok(handle)
    }

    unsafe fn fill_still(
        &self,
        handle: xr::Swapchain,
        raw: &[*mut c_void],
        format: i64,
        width: u32,
        data: &[u8],
    ) -> Result<(), String> {
        let api = &self.rt.api;
        let mut index = 0u32;
        check(
            "xrAcquireSwapchainImage",
            (api.acquire_swapchain_image)(handle, std::ptr::null(), &mut index),
        )?;
        let wait = xr::SwapchainImageWaitInfo {
            ty: xr::StructureType::SWAPCHAIN_IMAGE_WAIT_INFO,
            next: std::ptr::null(),
            timeout: xr::Duration::from_nanos(2_000_000_000),
        };
        if check(
            "xrWaitSwapchainImage",
            (api.wait_swapchain_image)(handle, &wait),
        )? == xr::Result::TIMEOUT_EXPIRED
        {
            return Err("xrWaitSwapchainImage: no image in 2 s".into());
        }
        let image = raw
            .get(index as usize)
            .copied()
            .ok_or("an image that is not there")?;
        let filled = crate::marks::fill(
            self.renderer.queue(),
            image,
            DXGI_FORMAT(format as i32),
            width,
            data,
        );
        check(
            "xrReleaseSwapchainImage",
            (api.release_swapchain_image)(handle, std::ptr::null()),
        )?;
        filled.map_err(|e| format!("the picture: {e}"))
    }

    unsafe fn drop_eyes(&mut self) {
        self.renderer.clear_eye_targets();
        if let Some(eyes) = self.eyes.take() {
            for eye in eyes {
                (self.rt.api.destroy_swapchain)(eye.handle);
            }
        }
        if self.shown.is_some_and(|s| s.stereo) {
            self.shown = None;
        }
    }

    /// A swapchain of `width` x `height` and its images; nothing is left behind on failure.
    unsafe fn make_swapchain(
        &self,
        format: i64,
        width: u32,
        height: u32,
    ) -> Result<(xr::Swapchain, Vec<*mut c_void>), String> {
        let api = &self.rt.api;
        let info = xr::SwapchainCreateInfo {
            ty: xr::StructureType::SWAPCHAIN_CREATE_INFO,
            next: std::ptr::null(),
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        };
        let mut handle = xr::Swapchain::NULL;
        check(
            "xrCreateSwapchain",
            (api.create_swapchain)(self.handle, &info, &mut handle),
        )?;
        let images = (|| {
            let mut count = 0u32;
            check(
                "xrEnumerateSwapchainImages",
                (api.enumerate_swapchain_images)(handle, 0, &mut count, std::ptr::null_mut()),
            )?;
            let mut images = vec![
                xr::SwapchainImageD3D12KHR {
                    ty: xr::StructureType::SWAPCHAIN_IMAGE_D3D12_KHR,
                    next: std::ptr::null_mut(),
                    texture: std::ptr::null_mut(),
                };
                count as usize
            ];
            check(
                "xrEnumerateSwapchainImages",
                (api.enumerate_swapchain_images)(
                    handle,
                    count,
                    &mut count,
                    images.as_mut_ptr().cast(),
                ),
            )?;
            Ok::<Vec<*mut c_void>, String>(
                images
                    .iter()
                    .take(count as usize)
                    .map(|i| i.texture)
                    .collect(),
            )
        })();
        match images {
            Ok(raw) => Ok((handle, raw)),
            Err(e) => {
                (api.destroy_swapchain)(handle);
                Err(e)
            }
        }
    }

    /// The two headset swapchains (left, right) of the stereo picture, for game pictures of
    /// `width` x `height`, each at most `widest` pixels wide (0: as the game's).
    unsafe fn ensure_eyes(&mut self, width: u32, height: u32, widest: u32) -> Result<(), String> {
        let key = (width, height, widest);
        if self.eyes.is_some() && self.eye_key == key {
            return Ok(());
        }
        self.drop_eyes();
        let (mut w, mut h) = (width.max(1), height.max(1));
        if widest > 0 && w > widest {
            h = ((u64::from(h) * u64::from(widest)) / u64::from(w)).max(1) as u32;
            w = widest;
        }
        let (w, h) = math::fit(w, h, self.max_size.0, self.max_size.1);
        let Some(format) = math::choose_format(&self.formats) else {
            return Err(format!(
                "the runtime offers no 8-bit colour format for its pictures (it offers {:?})",
                self.formats
            ));
        };
        let (left, left_raw) = self.make_swapchain(format, w, h)?;
        let (right, right_raw) = match self.make_swapchain(format, w, h) {
            Ok(r) => r,
            Err(e) => {
                (self.rt.api.destroy_swapchain)(left);
                return Err(e);
            }
        };
        let chain = |handle| Chain {
            handle,
            width: w,
            height: h,
            source: (width, height),
            released: false,
        };
        // Owned from here: a failure below destroys them through `drop_eyes`.
        self.eyes = Some([chain(left), chain(right)]);
        self.eye_key = key;
        self.renderer
            .set_eye_targets([&left_raw, &right_raw], DXGI_FORMAT(format as i32), w, h)?;
        log!(
            "headset: stereo: two swapchains of {w}x{h} (left, right), format {format}, {} images each, for game pictures of {width}x{height}",
            left_raw.len()
        );
        Ok(())
    }

    /// How each eye's picture is made from `frame` and its depth.
    fn stereo_of(&self, cfg: &Config, frame: &Frame) -> Stereo {
        let fov_deg = if frame.fov_deg >= GAME_FOV_MIN * 0.5 {
            frame.fov_deg
        } else {
            self.game_fov_deg.max(GAME_FOV_MIN)
        };
        // The picture as the game drew it (not as `image_scale` shows it).
        let (th, _) = math::fov_tangents(fov_deg, frame.aspect, cfg.fov_horizontal, 1.0);
        Stereo {
            k: math::stereo_shift(self.ipd * cfg.stereo_strength, cfg.stereo_near, th),
            // (A part of a 16:9 picture's width: the same angle in a narrower view.)
            max_shift: cfg.stereo_max * frame.width as f32
                / (frame.height.max(1) as f32 * frame.aspect),
            steps: cfg.stereo_steps,
            inverted: true,
            show_depth: cfg.stereo_show_depth,
            bars: cfg.stereo_bars,
            fill: cfg.stereo_fill,
            fill_margin_px: cfg.stereo_fill_margin,
            fill_blur_px: cfg.stereo_fill_blur,
            alternate: cfg.stereo_alternate,
            pure: cfg.stereo_alternate && cfg.stereo_alternate_pure,
            aim: self.aim_shift,
            // (0.5.19) PureDark AFW: the cameras as far apart as the eyes (or as set).
            afw_baseline: if (cfg.puredark || cfg.own_other_eye)
                && cfg.stereo_alternate
                && cfg.stereo_alternate_pure
            {
                if cfg.puredark_baseline > 0.0 {
                    cfg.puredark_baseline
                } else {
                    self.ipd
                }
            } else {
                0.0
            },
            blurred: self
                .mapper
                .scene_blurs(self.started.elapsed().as_millis() as u64)
                || pad::weapon_wheel(),
        }
    }

    /// The headset swapchain for game pictures of `width` x `height`.
    unsafe fn ensure_chain(&mut self, width: u32, height: u32) -> Result<(), String> {
        if self
            .chain
            .as_ref()
            .is_some_and(|c| c.source == (width, height))
        {
            return Ok(());
        }
        self.drop_chain();
        let api = &self.rt.api;
        let (w, h) = math::fit(width, height, self.max_size.0, self.max_size.1);
        let Some(format) = math::choose_format(&self.formats) else {
            return Err(format!(
                "the runtime offers no 8-bit colour format for its pictures (it offers {:?})",
                self.formats
            ));
        };
        let info = xr::SwapchainCreateInfo {
            ty: xr::StructureType::SWAPCHAIN_CREATE_INFO,
            next: std::ptr::null(),
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format,
            sample_count: 1,
            width: w,
            height: h,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        };
        let mut handle = xr::Swapchain::NULL;
        check(
            "xrCreateSwapchain",
            (api.create_swapchain)(self.handle, &info, &mut handle),
        )?;
        // Owned from here: a failure below destroys it through `drop_chain`.
        self.chain = Some(Chain {
            handle,
            width: w,
            height: h,
            source: (width, height),
            released: false,
        });
        let mut count = 0u32;
        check(
            "xrEnumerateSwapchainImages",
            (api.enumerate_swapchain_images)(handle, 0, &mut count, std::ptr::null_mut()),
        )?;
        let mut images = vec![
            xr::SwapchainImageD3D12KHR {
                ty: xr::StructureType::SWAPCHAIN_IMAGE_D3D12_KHR,
                next: std::ptr::null_mut(),
                texture: std::ptr::null_mut(),
            };
            count as usize
        ];
        check(
            "xrEnumerateSwapchainImages",
            (api.enumerate_swapchain_images)(handle, count, &mut count, images.as_mut_ptr().cast()),
        )?;
        let raw: Vec<*mut c_void> = images
            .iter()
            .take(count as usize)
            .map(|i| i.texture)
            .collect();
        self.renderer
            .set_targets(&raw, DXGI_FORMAT(format as i32), w, h)?;
        log!("headset: swapchain of {w}x{h}, format {format}, {} images, for game pictures of {width}x{height}", raw.len());
        Ok(())
    }

    /// Draws the newest game picture into the headset swapchain (or, in stereo, a picture for
    /// each eye into the two eye swapchains), when there is a new one.
    unsafe fn take_picture(&mut self, cfg: &Config) -> Result<(), String> {
        let (width, height, has_depth, ui_size, serial, fov_deg, head_driven, pose_seq) = {
            let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            match &shared.latest {
                Some(f) if f.serial != self.last_serial => (
                    f.width,
                    f.height,
                    f.depth.is_some(),
                    f.ui.as_ref().map(|u| (u.width, u.height)),
                    f.serial,
                    f.fov_deg,
                    f.head_driven,
                    f.pose_seq,
                ),
                _ => return Ok(()),
            }
        };
        let around = match cfg.mode {
            Mode::Screen => false,
            Mode::Vr => true,
            Mode::Auto => self.vr,
        };
        let now = Instant::now();
        if let Some(t) = self.cuts.last_picture.replace(now) {
            let gap = now.duration_since(t);
            if gap > cuts::PICTURE_GAP && around {
                cut!(
                    self.cuts,
                    "el juego tardo {} ms en dar otra imagen",
                    gap.as_millis()
                );
            }
        }
        // (0.5.11) A picture the game drew with ANOTHER camera while the mod drives the view:
        // some game script switched script cameras off, and until the mod takes the screen back
        // (its next timer run) the game draws its own third-person camera. Such a picture has
        // that camera's field of view, far from the VR camera's: it is left out, and the last
        // VR picture stays (the headset keeps turning it with the head), for a while at most.
        // (0.5.47) What is seen in a rifle's scope is the VR camera's own, narrow as it is: one
        // picture for both eyes, shown on its own place (see `frame`).
        let scope = if around && head_driven && !shm::game_paused() {
            self.marks.scope(pose_seq, fov_deg)
        } else {
            None
        };
        if scope.is_some() {
            self.ensure_scope();
        }
        let scope = scope.filter(|_| self.scope_chain.flatten().is_some());
        if scope.is_some() {
            self.cuts.foreign_since = None;
        } else if around && head_driven && fov_deg > 0.0 {
            let last = self.cuts.last_fov;
            let foreign = last > 0.0 && (fov_deg - last).abs() > cuts::FOV_JUMP_DEG;
            match (foreign, self.cuts.foreign_since) {
                (true, None) => {
                    self.cuts.foreign_since = Some(now);
                    self.cuts.foreign_n = 1;
                    self.cuts.foreign_fov = fov_deg;
                    self.last_serial = serial;
                    return Ok(());
                }
                (true, Some(t)) if now.duration_since(t) < cuts::FOREIGN_HOLD => {
                    self.cuts.foreign_n += 1;
                    self.last_serial = serial;
                    return Ok(());
                }
                (true, Some(t)) => {
                    // Lasting: a real change of the camera's field of view; shown from now on.
                    self.cuts.foreign_since = None;
                    cut!(
                        self.cuts,
                        "imagenes con otro campo de vision ({:.0} en vez de {:.0}) durante {} ms: se toman como un cambio real y se muestran",
                        fov_deg,
                        last,
                        now.duration_since(t).as_millis()
                    );
                }
                (false, Some(t)) => {
                    self.cuts.foreign_since = None;
                    self.cuts.foreign_hidden += self.cuts.foreign_n;
                    cut!(
                        self.cuts,
                        "{} imagenes de OTRA camara del juego (campo de vision {:.0}, el de la VR {:.0}) NO se mostraron ({} ms; tercera persona tapada)",
                        self.cuts.foreign_n,
                        self.cuts.foreign_fov,
                        last,
                        now.duration_since(t).as_millis()
                    );
                }
                (false, None) => {}
            }
            // (0.5.104) Not from a picture that was not drawn from the head: as a scene starts, its
            // own narrow view would have the headset's left out as another camera's.
            if pose_seq != 0 {
                self.cuts.last_fov = fov_deg;
            }
        } else if !(around && head_driven) {
            // The mod is not driving the view: the next VR picture sets the field of view again.
            self.cuts.last_fov = 0.0;
            self.cuts.foreign_since = None;
        }
        // A picture for each eye while the picture is shown around the head, its depth is there
        // and the runtime says how far apart the eyes are.
        let wants_stereo =
            cfg.stereo && around && scope.is_none() && (0.04..0.09).contains(&self.ipd);
        let stereo = wants_stereo && has_depth;
        if wants_stereo && !has_depth {
            // (0.5.11) One or two pictures without their depth: the last stereo picture stays
            // rather than the view going flat for a picture.
            self.cuts.no_depth_run += 1;
            if self.cuts.no_depth_run <= cuts::FLAT_SKIP
                && self.shown.is_some_and(|s| s.stereo)
                && self.eyes.is_some()
            {
                self.cuts.no_depth_skipped += 1;
                self.last_serial = serial;
                return Ok(());
            }
            self.stats.flat_for_no_depth += 1;
        } else if has_depth {
            self.cuts.no_depth_run = 0;
        }
        if stereo {
            self.ensure_eyes(width, height, cfg.stereo_width)?;
        } else {
            self.ensure_chain(width, height)?;
        }
        // The interface on its panel: only while the picture is around the head.
        let ui_wanted = match ui_size {
            Some((w, h)) if cfg.ui_panel && around => match self.ensure_ui(w, h, cfg.ui_pixels) {
                Ok(()) => true,
                Err(e) => {
                    log!("headset: no interface panel: {e}");
                    config::update(|c| c.ui_panel = false);
                    false
                }
            },
            _ => false,
        };
        if !self.renderer.ready() {
            self.stats.not_ready += 1;
            return Ok(());
        }
        let api = &self.rt.api;
        let mut handles: Vec<xr::Swapchain> =
            match (stereo, self.eyes.as_ref(), self.chain.as_ref()) {
                (true, Some(eyes), _) => vec![eyes[0].handle, eyes[1].handle],
                (false, _, Some(chain)) => vec![chain.handle],
                _ => return Ok(()),
            };
        let ui_handle = self
            .ui_chain
            .as_ref()
            .filter(|_| ui_wanted)
            .map(|c| c.handle);
        if let Some(h) = ui_handle {
            handles.push(h);
        }

        let mut indices = [0usize; 3];
        for (i, handle) in handles.iter().enumerate() {
            let mut index = 0u32;
            check(
                "xrAcquireSwapchainImage",
                (api.acquire_swapchain_image)(*handle, std::ptr::null(), &mut index),
            )?;
            let wait = xr::SwapchainImageWaitInfo {
                ty: xr::StructureType::SWAPCHAIN_IMAGE_WAIT_INFO,
                next: std::ptr::null(),
                timeout: xr::Duration::from_nanos(2_000_000_000),
            };
            if check(
                "xrWaitSwapchainImage",
                (api.wait_swapchain_image)(*handle, &wait),
            )? == xr::Result::TIMEOUT_EXPIRED
            {
                return Err(
                    "xrWaitSwapchainImage: the runtime did not hand over an image in 2 s".into(),
                );
            }
            indices[i] = index as usize;
        }

        // Taken only now: from here to the draw nothing can fail, and the draw signals the read
        // fence in every case, so the present side never waits for a read that is not coming.
        let mut other: Option<Frame> = None;
        let taken: Option<(Frame, ID3D12Fence, u64)> = {
            let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            match (
                shared.epoch == self.epoch,
                shared.latest.clone(),
                shared.copy_fence.clone(),
            ) {
                (true, Some(frame), Some(fence)) => {
                    shared.next_read += 1;
                    let value = shared.next_read;
                    shared.busy_until[frame.slot] = value;
                    // Alternate-eye stereo: the other eye's own last picture is read too.
                    if stereo && cfg.stereo_alternate && frame.eye != 0 {
                        if let Some(o) = shared.other.clone().filter(|o| {
                            o.slot != frame.slot
                                && (o.fov_deg - frame.fov_deg).abs() < cuts::FOV_JUMP_DEG
                                // (0.5.51) Both eyes are shown with one shape.
                                // (0.5.107: but for each eye's own view, shown as it was drawn.)
                                && ((o.aspect - frame.aspect).abs() < 0.001
                                    || cfg.stereo_alternate_pure && frame.shift != [0.0; 2])
                                // (0.5.104) At a cut of a scene the other eye's is of the shot
                                // before: that eye's is made from this one instead.
                                && !(shm::scene()
                                    && o.cam
                                        .zip(frame.cam)
                                        .is_some_and(|(a, b)| !crate::cam::same_shot(&a, &b)))
                        }) {
                            shared.busy_until[o.slot] = value;
                            other = Some(o);
                        }
                    }
                    Some((frame, fence, value))
                }
                _ => None,
            }
        };
        let markers = self.markers.step(
            cfg.markers_in_world && self.ui_room > 0 && crate::pad::weapon_wheel(),
            self.mapper.map_held(),
            Instant::now(),
        );
        // (0.5.95) The camera it was drawn with, for the markers behind what is written.
        let view = taken.as_ref().filter(|_| markers).and_then(|(f, _, _)| {
            let fov_deg = if f.fov_deg >= GAME_FOV_MIN * 0.5 {
                f.fov_deg
            } else {
                self.game_fov_deg.max(GAME_FOV_MIN)
            };
            let tan = math::fov_tangents(fov_deg, f.aspect, cfg.fov_horizontal, 1.0);
            f.cam.map(|c| (c, tan))
        });
        let off = self.off_panel(cfg, markers);
        let look = UiLook {
            markers,
            // (Not in a scene, whose cinema bars would be in them.)
            wrist: cfg.ui_wrist && !shm::scene(),
            off,
            // (Menus, the wheel and scenes have nothing that hangs on things, and go at their full rate.)
            steady: cfg.ui_steady
                && stereo
                && !markers
                && !crate::pad::weapon_wheel()
                && !crate::pad::mod_menu()
                && !shm::game_paused()
                && !shm::scene(),
            view,
            alpha: cfg.ui_alpha,
            brightness: cfg.ui_brightness,
            no_bars: shm::scene() && !shm::game_paused(),
            // (Not the dark the game puts behind its menus and its wheel.)
            fades: stereo && !markers && !shm::game_paused() && !crate::pad::weapon_wheel(),
            // (0.5.31) Not in the game's menu or map: the place chosen on the map is there. Nor with
            // the weapon wheel open (0.5.49): what is chosen is written in its middle.
            // Nor with the markers, whose ring is there (0.5.95: also while they fade).
            hide_center: if cfg.ui_hide_reticle
                && !markers
                && !shm::game_paused()
                && !crate::pad::weapon_wheel()
                // (0.5.104) Nor in a scene: there is no crosshair, and a title may be there.
                && !shm::scene()
            {
                cfg.ui_reticle_size
            } else {
                0.0
            },
        };
        let ui_index = ui_handle.map(|_| (indices[handles.len() - 1], look));
        // (The frame taken may be newer than the one looked at above, and without an interface.)
        let ui_drawn = ui_index.is_some() && taken.as_ref().is_some_and(|(f, _, _)| f.ui.is_some());
        // (0.5.12) Pure alternate eyes: which pictures went to which eye, for their poses.
        let mut pure_pair: Option<(usize, u32)> = None;
        let mut lens = taken.as_ref().map(|(f, _, _)| [Lens::of(f); 2]);
        let drawn = match &taken {
            // (A frame that came without its depth in between is drawn the same for both eyes.)
            Some((frame, fence, value)) if stereo => {
                let how = self.stereo_of(cfg, frame);
                if how.alternate && frame.eye != 0 {
                    self.stats.alternate_pictures += 1;
                    if other.is_some() {
                        self.stats.alternate_with_own += 1;
                    }
                }
                if how.pure {
                    if let Some(e) = crate::render::drawn_for(frame.eye) {
                        let o = 1 - e;
                        if crate::render::alt_of(&how, frame, other.as_ref(), o)
                            == crate::render::Alt::OwnOld
                        {
                            pure_pair = other.as_ref().map(|f| (e, f.pose_seq));
                            if let (Some(l), Some(f)) = (lens.as_mut(), other.as_ref()) {
                                l[o] = Lens::of(f);
                            }
                            self.stats.alternate_pure += 1;
                        }
                    }
                }
                let r = self.renderer.draw_stereo(
                    [indices[0], indices[1]],
                    frame,
                    other.as_ref(),
                    &how,
                    ui_index,
                    fence,
                    *value,
                );
                if self.renderer.warped() {
                    // (0.5.19) PureDark made the other eye from this frame: both eyes have its pose.
                    pure_pair = None;
                    self.stats.puredark += 1;
                    // (0.5.107) With the shape of this frame, for that eye.
                    if let Some(e) = crate::render::drawn_for(frame.eye) {
                        let own = Lens::of(frame);
                        let [x, y] = own.shift;
                        let mut l = [own; 2];
                        l[1 - e].shift = [-x, y];
                        lens = Some(l);
                    }
                }
                r
            }
            Some((frame, fence, value)) => self
                .renderer
                .draw(indices[0], frame, ui_index, fence, *value),
            None => Ok(()),
        };
        for handle in &handles {
            check(
                "xrReleaseSwapchainImage",
                (api.release_swapchain_image)(*handle, std::ptr::null()),
            )?;
        }
        drawn?;
        if let Some(chain) = self.ui_chain.as_mut().filter(|_| ui_handle.is_some()) {
            // An image released without an interface in it is not shown.
            chain.released = ui_drawn;
            if self.ui_markers != (ui_drawn && markers) {
                self.ui_markers = !self.ui_markers;
                log!(
                    "headset: the game's markers {}",
                    if self.ui_markers {
                        "are shown over their places"
                    } else {
                        "are closed: the interface is on its panel"
                    }
                );
            }
            if ui_drawn {
                self.ui_drawn_at = Some(Instant::now());
                if let Some(ui) = taken.as_ref().and_then(|(f, _, _)| f.ui.as_ref()) {
                    self.ui_shape = ui.shape;
                }
                self.stats.ui_pictures += 1;
            }
        }
        let Some((frame, _, _)) = taken else {
            // The picture went away in between (a new swap chain): the image was released as it
            // was; nothing new to show.
            return Ok(());
        };
        if stereo {
            if let Some(eyes) = self.eyes.as_mut() {
                eyes[0].released = true;
                eyes[1].released = true;
            }
            self.stats.stereo_pictures += 1;
        } else if let Some(chain) = self.chain.as_mut() {
            chain.released = true;
        }
        self.last_serial = frame.serial;
        self.stats.pictures += 1;
        if frame.head_driven && frame.pose_seq != 0 {
            let old = self.last_head_seq.wrapping_sub(frame.pose_seq) / 2;
            if old < 1000 {
                let a = &mut self.stats.age;
                *a = [a[0] + 1, a[1] + old, a[2].max(old)];
                self.delay
                    .saw(old as f32 * crate::pace::interval_ns() as f32 * 1e-9);
                shm::publish_age((u64::from(old) * crate::pace::interval_ns() / 1000) as u32);
            }
        }
        let pose = self.pose_of(frame.pose_seq);
        let eye_poses = pure_pair.map(|(e, other_seq)| {
            let mut p = [None, None];
            p[e] = pose;
            p[1 - e] = self.pose_of(other_seq);
            p
        });
        if frame.head_driven && pose.is_none() {
            self.stats.no_label += 1;
        }
        if let (Some(p), Some(h), true) = (pose, self.head, around) {
            let (deg, m) = (cuts::angle_deg(p.q, h.q), cuts::distance(p.p, h.p));
            if deg > cuts::POSE_FAR_DEG || m > cuts::POSE_FAR_M {
                cut!(
                    self.cuts,
                    "imagen con la pose lejos de la cabeza ({deg:.0} grados, {m:.2} m; frame {})",
                    frame.pose_seq
                );
            }
        }
        self.turns = frame.eye != 0;
        self.shown = Some(Shown {
            pose,
            fov_deg: frame.fov_deg,
            width: frame.width,
            height: frame.height,
            aspect: frame.aspect,
            lens: lens.unwrap_or([Lens::of(&frame); 2]),
            stereo,
            eye_poses,
            pose_seq: frame.pose_seq,
            scope: scope.and_then(|_| self.marks.scope(frame.pose_seq, frame.fov_deg)),
        });
        if ui_drawn {
            self.ui_of = self.shown;
        }
        // Around the head or flat: changed only when a few pictures in a row agree.
        let wants_vr = frame.head_driven && pose.is_some();
        if wants_vr == self.vr {
            self.streak = 0;
        } else {
            self.streak += 1;
            if self.streak >= MODE_STREAK {
                self.vr = wants_vr;
                self.streak = 0;
                log!(
                    "headset: the mod {} the game camera with the head",
                    if wants_vr {
                        "now turns"
                    } else {
                        "no longer turns"
                    }
                );
            }
        }
        Ok(())
    }

    unsafe fn frame(&mut self) -> Result<(), String> {
        let api = &self.rt.api;
        let cfg = config::get();
        let mut state = xr::FrameState {
            ty: xr::StructureType::FRAME_STATE,
            next: std::ptr::null_mut(),
            predicted_display_time: xr::Time::from_nanos(0),
            predicted_display_period: xr::Duration::from_nanos(0),
            should_render: xr::FALSE,
        };
        let asked = Instant::now();
        check(
            "xrWaitFrame",
            (api.wait_frame)(self.handle, std::ptr::null(), &mut state),
        )?;
        let waited = asked.elapsed();
        crate::pace::set_period(state.predicted_display_period.as_nanos());
        check(
            "xrBeginFrame",
            (api.begin_frame)(self.handle, std::ptr::null()),
        )?;
        let time = state.predicted_display_time;
        let render = bool::from(state.should_render);
        self.stats.frames += 1;
        let now = Instant::now();
        if let Some(t) = self.cuts.last_wait.replace(now) {
            let gap = now.duration_since(t);
            if gap > cuts::WAIT_GAP {
                cut!(
                    self.cuts,
                    "el bucle del visor estuvo parado {} ms ({} esperando al visor, {} con la imagen del juego)",
                    gap.as_millis(),
                    waited.as_millis(),
                    self.cuts.picture_took.as_millis()
                );
            }
        }
        if let Some((n, d)) = self.cuts.no_render.step(!render, now) {
            cut!(
                self.cuts,
                "el visor no pidio imagen durante {n} fotogramas ({} ms)",
                d.as_millis()
            );
        }

        // The head, for the game (a little ahead when asked) and for the flat screen.
        let ahead =
            xr::Time::from_nanos(time.as_nanos() + (f64::from(cfg.predict_ms) * 1e6) as i64);
        let (mut head, mut placed) = self.locate_head(ahead)?;
        // (0.5.11) The headset's place lost for a moment: the last one is kept for a while,
        // so neither the picture nor the mod's camera jump to the space's origin.
        if let Some(h) = head.as_mut() {
            let given = placed;
            let (p, held) = self.cuts.place(given.then_some(h.p), now);
            if let Some(p) = p {
                h.p = p;
                placed = true;
            }
            if let Some((n, d)) = self.cuts.no_place.step(!given, now) {
                cut!(
                    self.cuts,
                    "el visor no dio su posicion durante {n} fotogramas ({} ms){}",
                    d.as_millis(),
                    if d < cuts::PLACE_HOLD {
                        "; se mantuvo la ultima"
                    } else {
                        ""
                    }
                );
            }
            let _ = held;
        }
        let eyes = self.locate_eyes(time);
        if let Some(e) = eyes {
            self.ipd = e.ipd;
        }
        self.publish(&cfg, head, placed, eyes, ahead);
        // (0.5.18) `aim_eye`: while aiming the parallax goes to the other eye over 120 ms (idea from
        // larp-vr's aiming eye, GPL-3.0, github.com/egaliTechnology/larp-vr, vrstereo.hlsl).
        {
            let target = if cfg.aim_eye != 0 && crate::pad::aiming() {
                cfg.aim_eye.signum() as f32
            } else {
                0.0
            };
            let dt = self
                .aim_at
                .map_or(0.0, |t| now.duration_since(t).as_secs_f32())
                .min(0.1);
            self.aim_at = Some(now);
            let step = dt / 0.12;
            self.aim_shift += (target - self.aim_shift).clamp(-step, step);
        }
        self.hotkeys(&cfg);
        let cfg = config::get();
        let touch = self.read_controllers(&cfg)?;
        self.publish_hands(touch, ahead);

        capture::WANT_FRAMES.store(render, Ordering::Relaxed);
        let around = match cfg.mode {
            Mode::Screen => false,
            Mode::Vr => true,
            Mode::Auto => self.vr,
        };
        depth::XR_WANTS.store(render && cfg.stereo && around, Ordering::Relaxed);
        crate::center::AROUND.store(render && around, Ordering::Relaxed);
        crate::view::publish(around);
        self.marks.look();
        let began = Instant::now();
        if render {
            self.take_picture(&cfg)?;
        }
        self.cuts.picture_took = began.elapsed();

        // (0.5.42) The rings for the picture shown now.
        let rings: Vec<crate::marks::Mark> = match self.shown {
            Some(s) if self.vr && !shm::game_paused() => self
                .marks
                .of(s.pose_seq)
                .filter(|m| crate::marks::tile(m.kind).is_some())
                .collect(),
            _ => Vec::new(),
        };
        if !rings.is_empty() {
            self.ensure_marks();
        }
        // (0.5.167) The rounds beside the gun, and who speaks, for that same picture.
        let of_frame = self
            .shown
            .filter(|_| self.vr && !shm::game_paused() && !shm::scene());
        let gun_rounds = of_frame
            .filter(|_| cfg.gun_rounds)
            .and_then(|s| self.marks.rounds(s.pose_seq));
        let speaker = of_frame
            .filter(|_| cfg.ui_speaker)
            .and_then(|s| self.marks.speaker(s.pose_seq));
        // The left wrist, if it is looked at or the watch on it flashes.
        let flash = if cfg.ui_watch && cfg.police_alert {
            self.watch.flash(now)
        } else {
            0
        };
        let on_wrist = self
            .wrist_hand
            .filter(|_| cfg.ui_wrist || cfg.ui_watch)
            .and_then(|h| {
                let head = self.head.unwrap_or(Pose::IDENTITY);
                math::wrist_pose(h, head, self.wrist_shown, flash != 0)
            });
        let watch_face = on_wrist
            .filter(|_| cfg.ui_watch && of_frame.is_some())
            .and_then(|_| self.watch.face(cfg.police_alert));
        self.draw_sheets(watch_face, gun_rounds.map(|(_, r)| r));
        let rounds_quad: xr::CompositionLayerQuad;
        let dial_quad: xr::CompositionLayerQuad;
        let spoken: [xr::CompositionLayerQuad; 5];
        let scope_quads: [xr::CompositionLayerQuad; 2];
        let ring_quads: Vec<xr::CompositionLayerQuad>;
        let laser_quads: [xr::CompositionLayerQuad; 2];
        // (0.5.151) The flat screen as it is shown now, for the laser.
        let mut screen: Option<crate::laser::Screen> = None;
        let mut layers: Vec<*const xr::CompositionLayerBaseHeader> = Vec::new();
        let views;
        let projection;
        let quad;
        let panel;
        let wrist: [xr::CompositionLayerQuad; 2];
        let marked: [xr::CompositionLayerQuad; 5];
        // What the last picture was drawn into: the two eye swapchains, or the one for both.
        let eyes_ready = self
            .eyes
            .as_ref()
            .filter(|e| e[0].released && e[1].released);
        let chain_ready = self.chain.as_ref().filter(|c| c.released);
        let sub_image = |chain: &Chain| xr::SwapchainSubImage {
            swapchain: chain.handle,
            image_rect: xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di {
                    width: chain.width as i32,
                    height: chain.height as i32,
                },
            },
            image_array_index: 0,
        };
        // The field of view a picture drawn by the game with `shown` covers.
        let game_fov = self.game_fov_deg.max(GAME_FOV_MIN);
        let tangents = |shown: &Lens| {
            let fov_deg = if shown.fov_deg >= GAME_FOV_MIN * 0.5 {
                shown.fov_deg
            } else {
                game_fov
            };
            math::fov_tangents(fov_deg, shown.aspect, cfg.fov_horizontal, cfg.image_scale)
        };
        let fov_of = |shown: &Lens| {
            let [left, right, up, down] = math::covers(tangents(shown), shown.shift);
            xr::Fovf {
                angle_left: left,
                angle_right: right,
                angle_up: up,
                angle_down: down,
            }
        };
        let mut in_scope = false;
        match (render, self.shown, eyes_ready, chain_ready) {
            (_, Some(shown), Some(eyes), _) if shown.stereo => {
                self.stats.rendered += 1;
                self.stats.vr_frames += 1;
                self.anchor = None;
                // The pose the game drew the picture with; each eye's picture was made for that
                // eye's own place, half the distance between the eyes to its side.
                let pose = shown.pose.or(self.head).unwrap_or(Pose::IDENTITY);
                let view = |eye: usize| {
                    // (0.5.12) Pure alternate eyes: each eye's own picture with its own pose.
                    let pose = shown.eye_poses.and_then(|p| p[eye]).unwrap_or(pose);
                    let side = if eye == 0 { -0.5 } else { 0.5 } * self.ipd;
                    let offset = math::rotate(pose.q, [side, 0.0, 0.0]);
                    let at = Pose {
                        q: pose.q,
                        p: [
                            pose.p[0] + offset[0],
                            pose.p[1] + offset[1],
                            pose.p[2] + offset[2],
                        ],
                    };
                    xr::CompositionLayerProjectionView {
                        ty: xr::StructureType::COMPOSITION_LAYER_PROJECTION_VIEW,
                        next: std::ptr::null(),
                        pose: to_xr(at),
                        fov: fov_of(&shown.lens[eye]),
                        sub_image: sub_image(&eyes[eye]),
                    }
                };
                views = [view(0), view(1)];
                projection = xr::CompositionLayerProjection {
                    ty: xr::StructureType::COMPOSITION_LAYER_PROJECTION,
                    next: std::ptr::null(),
                    layer_flags: xr::CompositionLayerFlags::EMPTY,
                    space: self.local,
                    view_count: 2,
                    views: views.as_ptr(),
                };
                layers.push((&projection as *const xr::CompositionLayerProjection).cast());
            }
            (_, Some(shown), _, Some(chain)) if !shown.stereo => {
                self.stats.rendered += 1;
                let sub_image = sub_image(chain);
                let vr = match cfg.mode {
                    Mode::Screen => false,
                    Mode::Vr => true,
                    Mode::Auto => self.vr,
                };
                if let Some((m, frame)) = shown.scope.filter(|_| vr).zip(self.scope_chain.flatten())
                {
                    // What is seen in the scope, on its place, and the scope's black over it.
                    self.stats.vr_frames += 1;
                    self.anchor = None;
                    let head = shown.pose.or(self.head).unwrap_or(Pose::IDENTITY).p;
                    let pose = to_xr(Pose {
                        q: crate::marks::facing(m.at, head),
                        p: m.at,
                    });
                    let side = (chain.width.min(chain.height) as f32
                        * crate::marks::scope_part(&m, shown.fov_deg))
                        as i32;
                    let quad =
                        |swapchain, offset, side: i32, wide: f32, flags| xr::CompositionLayerQuad {
                            ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
                            next: std::ptr::null(),
                            layer_flags: flags,
                            space: self.local,
                            eye_visibility: xr::EyeVisibility::BOTH,
                            sub_image: xr::SwapchainSubImage {
                                swapchain,
                                image_rect: xr::Rect2Di {
                                    offset,
                                    extent: xr::Extent2Di {
                                        width: side,
                                        height: side,
                                    },
                                },
                                image_array_index: 0,
                            },
                            pose,
                            size: xr::Extent2Df {
                                width: wide,
                                height: wide,
                            },
                        };
                    let mid = xr::Offset2Di {
                        x: (chain.width as i32 - side) / 2,
                        y: (chain.height as i32 - side) / 2,
                    };
                    scope_quads = [
                        quad(
                            chain.handle,
                            mid,
                            side,
                            2.0 * m.radius,
                            xr::CompositionLayerFlags::EMPTY,
                        ),
                        quad(
                            frame,
                            xr::Offset2Di { x: 0, y: 0 },
                            crate::marks::FRAME_SIDE as i32,
                            crate::marks::FRAME_RADII * m.radius,
                            xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
                        ),
                    ];
                    in_scope = true;
                    layers.extend(
                        scope_quads
                            .iter()
                            .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
                    );
                } else if vr {
                    self.stats.vr_frames += 1;
                    self.anchor = None;
                    // The pose the game drew this picture with; without one (forced VR mode, or a
                    // label too old), the head now: the picture then moves with the head.
                    let pose = shown.pose.or(self.head).unwrap_or(Pose::IDENTITY);
                    let fov = fov_of(&shown.lens[0]);
                    // One flat picture for both eyes, from the head's own place: it is seen far away.
                    let view = || xr::CompositionLayerProjectionView {
                        ty: xr::StructureType::COMPOSITION_LAYER_PROJECTION_VIEW,
                        next: std::ptr::null(),
                        pose: to_xr(pose),
                        fov,
                        sub_image,
                    };
                    views = [view(), view()];
                    projection = xr::CompositionLayerProjection {
                        ty: xr::StructureType::COMPOSITION_LAYER_PROJECTION,
                        next: std::ptr::null(),
                        layer_flags: xr::CompositionLayerFlags::EMPTY,
                        space: self.local,
                        view_count: 2,
                        views: views.as_ptr(),
                    };
                    layers.push((&projection as *const xr::CompositionLayerProjection).cast());
                } else {
                    let anchor = *self.anchor.get_or_insert_with(|| {
                        math::anchor_of(self.head.unwrap_or(Pose::IDENTITY))
                    });
                    let pose = math::screen_pose(anchor, cfg.screen_distance);
                    let aspect = if shown.width > 0 {
                        shown.height as f32 / shown.width as f32
                    } else {
                        9.0 / 16.0
                    };
                    quad = xr::CompositionLayerQuad {
                        ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
                        next: std::ptr::null(),
                        layer_flags: xr::CompositionLayerFlags::EMPTY,
                        space: self.local,
                        eye_visibility: xr::EyeVisibility::BOTH,
                        sub_image,
                        pose: to_xr(pose),
                        // (0.5.51) The last pictures of the headset's own view, while the game
                        // goes to the flat screen: as narrow as they were drawn.
                        size: xr::Extent2Df {
                            width: cfg.screen_width * aspect * shown.aspect,
                            height: cfg.screen_width * aspect,
                        },
                    };
                    layers.push((&quad as *const xr::CompositionLayerQuad).cast());
                    screen = Some(crate::laser::Screen {
                        pose,
                        size: [quad.size.width, quad.size.height],
                    });
                }
            }
            _ => {}
        }
        // (0.5.151) The laser on the game's menus.
        if let Some(seen) = self.point(&cfg, screen, touch, time) {
            self.ensure_marks();
            if let Some(chain) = self.marks_chain {
                laser_quads = self.laser_quads(chain, &seen);
                // (The first is the point, the second the beam, which may have no length.)
                let n = if laser_quads[1].size.width > 0.0 {
                    2
                } else {
                    1
                };
                layers.extend(
                    laser_quads[..n]
                        .iter()
                        .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
                );
            }
        }
        // The game's interface on its panel, over the picture around the head.
        let around_shown = in_scope
            || layers
                .first()
                .is_some_and(|l| (**l).ty == xr::StructureType::COMPOSITION_LAYER_PROJECTION);
        // (0.5.42) The rings, over the picture and under the interface. They breathe a little.
        if let Some(chain) = self.marks_chain.filter(|_| around_shown) {
            let head = self.head.unwrap_or(Pose::IDENTITY).p;
            let breath = 1.0 + 0.10 * (self.started.elapsed().as_secs_f32() * 5.0).sin();
            let side = crate::marks::SIDE as i32;
            ring_quads = rings
                .iter()
                .map(|m| {
                    // The ring takes three quarters of its picture.
                    let wide = 2.0 * m.radius / 0.75 * if m.kind == 0 { breath } else { 1.0 };
                    xr::CompositionLayerQuad {
                        ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
                        next: std::ptr::null(),
                        layer_flags: xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
                        space: self.local,
                        eye_visibility: xr::EyeVisibility::BOTH,
                        sub_image: xr::SwapchainSubImage {
                            swapchain: chain,
                            image_rect: xr::Rect2Di {
                                offset: xr::Offset2Di {
                                    x: crate::marks::tile(m.kind).unwrap_or(0) as i32 * side,
                                    y: 0,
                                },
                                extent: xr::Extent2Di {
                                    width: side,
                                    height: side,
                                },
                            },
                            image_array_index: 0,
                        },
                        pose: to_xr(Pose {
                            q: crate::marks::facing(m.at, head),
                            p: m.at,
                        }),
                        size: xr::Extent2Df {
                            width: wide,
                            height: wide,
                        },
                    }
                })
                .collect();
            layers.extend(
                ring_quads
                    .iter()
                    .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
            );
        }
        // (0.5.167) The rounds beside the gun, and the watch: nearer than the interface's panel, so
        // over it (added after it, below).
        let mut near: [Option<*const xr::CompositionLayerBaseHeader>; 2] = [None; 2];
        if let Some(((m, _), s)) = gun_rounds
            .filter(|_| around_shown && !in_scope && !self.sheets_failed)
            .zip(self.rounds.as_ref())
            .filter(|(_, s)| s.shown().is_some())
        {
            let head = self.head.unwrap_or(Pose::IDENTITY).p;
            let at = Pose {
                q: crate::marks::facing(m.at, head),
                p: m.at,
            };
            let [w, h] = s.size;
            let high = 2.0 * m.radius;
            let size = [high * w as f32 / h as f32, high];
            rounds_quad = self.sheet_quad(s.chain, [0, 0, w, h], at, size);
            near[0] = Some((&rounds_quad as *const xr::CompositionLayerQuad).cast());
        }
        let mut dial_shown = false;
        if let Some((at, s, is)) = on_wrist
            .filter(|_| watch_face.is_some() && !self.sheets_failed)
            .filter(|_| around_shown && !in_scope)
            .zip(self.dial.as_ref())
            .and_then(|(at, s)| s.shown().map(|is| (at, s, is)))
        {
            let side = dial::DIAL;
            let look = if is.alert { flash.min(2) } else { 0 };
            let at = math::beside(at, [DIAL_AT, 0.0]);
            dial_quad = self.sheet_quad(s.chain, [look * side, 0, side, side], at, [DIAL_WIDE; 2]);
            near[1] = Some((&dial_quad as *const xr::CompositionLayerQuad).cast());
            dial_shown = true;
        }
        let ui_fresh = self.ui_drawn_at.is_some_and(|t| t.elapsed() < UI_FRESH);
        match self
            .ui_chain
            .as_ref()
            .filter(|c| c.released && around_shown && ui_fresh && cfg.ui_panel)
        {
            Some(chain) => {
                let now = Instant::now();
                let dt = self
                    .ui_placed_at
                    .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
                self.ui_placed_at = Some(now);
                let head = self.head.unwrap_or(Pose::IDENTITY);
                let dir =
                    self.ui_follow
                        .step(math::look_of(head.q), cfg.ui_follow_deg.to_radians(), dt);
                let pose = math::panel_pose(head.p, dir, cfg.ui_distance, cfg.ui_height);
                let aspect = self.ui_shape;
                panel = xr::CompositionLayerQuad {
                    ty: xr::StructureType::COMPOSITION_LAYER_QUAD,
                    next: std::ptr::null(),
                    // Premultiplied alpha (no UNPREMULTIPLIED flag): the interface over the picture.
                    layer_flags: xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
                    space: self.local,
                    eye_visibility: xr::EyeVisibility::BOTH,
                    sub_image: sub_image(chain),
                    pose: to_xr(pose),
                    size: xr::Extent2Df {
                        width: cfg.ui_width,
                        height: cfg.ui_width * aspect,
                    },
                };
                // (0.5.86) The markers over their places, for the view they were drawn with; the
                // panel keeps the rows above and below them.
                let over = self
                    .ui_of
                    .filter(|_| self.ui_markers && !in_scope)
                    .and_then(|s| s.pose.map(|p| (p, tangents(&s.lens[0]))));
                if let Some((drawn, tan)) = over {
                    let quad =
                        |(at, size): (Pose, [f32; 2]), px: [i32; 4]| xr::CompositionLayerQuad {
                            sub_image: xr::SwapchainSubImage {
                                swapchain: chain.handle,
                                image_rect: xr::Rect2Di {
                                    offset: xr::Offset2Di { x: px[0], y: px[1] },
                                    extent: xr::Extent2Di {
                                        width: px[2],
                                        height: px[3],
                                    },
                                },
                                image_array_index: 0,
                            },
                            pose: to_xr(at),
                            size: xr::Extent2Df {
                                width: size[0],
                                height: size[1],
                            },
                            ..panel
                        };
                    let there = |part: [f32; 4]| {
                        math::piece(pose, [cfg.ui_width, cfg.ui_width * aspect], part)
                    };
                    let kept = |part: [f32; 4]| {
                        let (at, size) = math::part_of(chain.width, chain.height, part);
                        quad(there(part), [at[0], at[1], size[0], size[1]])
                    };
                    let [top, bottom] = math::markers_rows(aspect);
                    let [all, card] = math::markers_places(
                        drawn,
                        tan,
                        aspect,
                        cfg.ui_width / cfg.ui_distance.max(0.1),
                    );
                    let [all_px, card_px, radar_px] =
                        math::markers_at(chain.width, chain.height, aspect);
                    // (0.5.176) With the radar left out, what sticks out of it goes too.
                    let edge = self.ui_off & math::OFF_RADAR == 0;
                    marked = [
                        quad(all, all_px),
                        kept([0.0, 0.0, 1.0, top]),
                        kept([0.0, bottom, 1.0, 1.0]),
                        quad(card, card_px),
                        quad(there(math::radar_top(aspect)), radar_px),
                    ];
                    layers.extend(
                        marked[..if edge { 5 } else { 4 }]
                            .iter()
                            .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
                    );
                    self.speech.none();
                } else if let Some((who, wide)) = speaker.filter(|_| !in_scope) {
                    // (0.5.167) The subtitles under who speaks; the panel keeps all round them.
                    // (Without the radar there is nothing in the way of the widest.)
                    let wide = wide || self.ui_off & math::OFF_RADAR != 0;
                    let (at, size) = self.speech.place(
                        head,
                        who,
                        [cfg.ui_width, cfg.ui_distance],
                        (aspect, wide),
                        now,
                    );
                    let piece = |part: [f32; 4], (at, size): (Pose, [f32; 2])| {
                        let (o, px) = math::part_of(chain.width, chain.height, part);
                        let px = [o[0], o[1], px[0], px[1]].map(|v| v.max(0) as u32);
                        self.sheet_quad(chain.handle, px, at, size)
                    };
                    let cut = crate::speech::strip(aspect, wide);
                    let whole = [cfg.ui_width, cfg.ui_width * aspect];
                    let [a, b, c, d] =
                        crate::speech::round_it(cut).map(|p| piece(p, math::piece(pose, whole, p)));
                    spoken = [a, b, c, d, piece(cut, (at, size))];
                    layers.extend(
                        spoken
                            .iter()
                            .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
                    );
                } else {
                    self.speech.none();
                    layers.push((&panel as *const xr::CompositionLayerQuad).cast());
                }
                // The radar and the ammunition on the wrist (`ui_wrist`): parts of the same picture.
                if let Some(face) = on_wrist.filter(|_| cfg.ui_wrist) {
                    // (0.5.167) Beside the watch, further up the arm.
                    let face = if dial_shown {
                        math::beside(face, [RADAR_AT, 0.0])
                    } else {
                        face
                    };
                    // (0.5.176) Drawn apart below the panel's own picture, which may be without them.
                    let drawn = self.wrist_room();
                    let places = math::wrist_at(chain.width, chain.height, aspect);
                    // Its pixels are as wide as they are high only in a picture of its shape.
                    let tall = aspect * chain.width as f32 / chain.height.max(1) as f32;
                    let part = |n: usize, px: [i32; 4], up: f32, by_foot: bool| {
                        let each = WRIST_WIDE[n] / chain.width.max(1) as f32;
                        let (wide, high) = (each * px[2] as f32, each * tall * px[3] as f32);
                        let up = if by_foot { up + high * 0.5 } else { up };
                        xr::CompositionLayerQuad {
                            sub_image: xr::SwapchainSubImage {
                                swapchain: chain.handle,
                                image_rect: xr::Rect2Di {
                                    offset: xr::Offset2Di { x: px[0], y: px[1] },
                                    extent: xr::Extent2Di {
                                        width: px[2],
                                        height: px[3],
                                    },
                                },
                                image_array_index: 0,
                            },
                            pose: to_xr(math::beside(face, [0.0, up])),
                            size: xr::Extent2Df {
                                width: wide,
                                height: high,
                            },
                            ..panel
                        }
                    };
                    let [radar, mut corner] = if drawn {
                        places
                    } else {
                        math::WRIST_PARTS.map(|p| {
                            let p = math::part_in(p, aspect);
                            let (at, size) = math::part_of(chain.width, chain.height, p);
                            [at[0], at[1], size[0], size[1]]
                        })
                    };
                    // (Without stars the gun is higher up: no empty rows between it and the radar.)
                    if self.watch.calm() {
                        let p = math::WRIST_PARTS[1];
                        let share = (math::CORNER_LOW - p[1]) / (p[3] - p[1]);
                        corner[3] = ((corner[3] as f32 * share) as i32).max(1);
                    }
                    wrist = [
                        part(0, radar, WRIST_RADAR_UP, false),
                        part(1, corner, WRIST_CORNER_UP, true),
                    ];
                    layers.extend(
                        wrist
                            .iter()
                            .map(|q| (q as *const xr::CompositionLayerQuad).cast()),
                    );
                }
                self.stats.ui_frames += 1;
                // larp leaves the interface out of the picture while this is said.
                larpui::mark_shown();
            }
            None => {
                // (A tenth of a second: one flat frame between two others changes nothing.)
                if !around_shown
                    && self
                        .ui_placed_at
                        .is_some_and(|t| t.elapsed() > Duration::from_millis(100))
                {
                    larpui::mark_hidden();
                }
                // Next time it shows, it starts in front.
                if self
                    .ui_placed_at
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(1))
                {
                    self.ui_follow = math::LazyFollow::default();
                    self.ui_placed_at = None;
                }
            }
        }
        layers.extend(near.into_iter().flatten());
        if let Some((n, d)) = self
            .cuts
            .empty
            .step(self.shown.is_some() && layers.is_empty(), now)
        {
            cut!(
                self.cuts,
                "{n} fotogramas del visor sin imagen del juego ({} ms)",
                d.as_millis()
            );
        }
        self.wrist_shown = on_wrist.is_some();
        self.scoped = in_scope;
        // (A runtime takes sixteen at least; with the game's own things there are never so many.)
        layers.truncate(16);
        let end = xr::FrameEndInfo {
            ty: xr::StructureType::FRAME_END_INFO,
            next: std::ptr::null(),
            display_time: time,
            environment_blend_mode: xr::EnvironmentBlendMode::OPAQUE,
            layer_count: layers.len() as u32,
            layers: if layers.is_empty() {
                std::ptr::null()
            } else {
                layers.as_ptr()
            },
        };
        check("xrEndFrame", (api.end_frame)(self.handle, &end))?;
        self.report(&cfg);
        Ok(())
    }

    fn report(&mut self, cfg: &Config) {
        let now = Instant::now();
        let span = now.duration_since(self.stats_at);
        if span < STATS_EVERY {
            return;
        }
        let secs = span.as_secs_f32();
        let presents = capture::PRESENTS.load(Ordering::Relaxed);
        let copies = capture::COPIES.load(Ordering::Relaxed);
        let skipped = capture::SKIPPED.load(Ordering::Relaxed);
        let evaluates = depth::EVALUATES.load(Ordering::Relaxed);
        let depth_copies = depth::COPIES.load(Ordering::Relaxed);
        let depth_submitted = depth::SUBMITTED_COUNT.load(Ordering::Relaxed);
        let s = &self.stats;
        if cfg.stats {
            let game = shm::game_state();
            log!(
                "stats: headset {:.0} frames/s ({:.0} shown, {:.0} around the head); game {:.1} presents/s, {:.1} copied, {} skipped, {:.1} drawn here, {} waited for the card, {} without their head pose; mod {}; delay_frames={} image_scale={:.2} game fov asked {:.0}, set {:.0}; controllers {}; hands placed {:.0}/{:.0} per s; stereo {} (strength {:.1}): {:.1} pictures/s for each eye, {} flat for want of depth; depth: {:.1} upscalings/s, {:.1} copied, {:.1} submitted",
                s.frames as f32 / secs,
                s.rendered as f32 / secs,
                s.vr_frames as f32 / secs,
                (presents - s.presents) as f32 / secs,
                (copies - s.copies) as f32 / secs,
                skipped - s.skipped,
                s.pictures as f32 / secs,
                s.not_ready,
                s.no_label,
                match game {
                    Some(g) if g.calls != 0 => format!("calls={} flags={} pose={}", g.calls, g.flags, g.applied_seq),
                    _ => "silent (the vivr mod must be running with VR on)".into(),
                },
                cfg.delay_frames,
                cfg.image_scale,
                self.game_fov_deg,
                self.shown.map_or(0.0, |s| s.fov_deg),
                if !self.controllers {
                    "off"
                } else if self.controllers_seen {
                    "in use as pad 1"
                } else {
                    "not seen yet"
                },
                s.hands[0] as f32 / secs,
                s.hands[1] as f32 / secs,
                if cfg.stereo { "on" } else { "off" },
                cfg.stereo_strength,
                s.stereo_pictures as f32 / secs,
                s.flat_for_no_depth,
                (evaluates - s.evaluates) as f32 / secs,
                (depth_copies - s.depth_copies) as f32 / secs,
                (depth_submitted - s.depth_submitted) as f32 / secs
            );
            {
                let tagged = capture::FRAME_TAGGED.load(Ordering::Relaxed);
                let n = tagged - s.frame_tagged;
                let all = (copies - s.copies).max(1);
                let f = shm::game_frame();
                log!(
                    "stats: pose tags: {:.1}/s by the frame the game built (mod's viewport hook), the rest of {:.1} copied/s by delay_frames; last frame {} pose {} fov {:.1}",
                    n as f32 / secs,
                    all as f32 / secs,
                    f.map_or(0, |f| f.count),
                    f.map_or(0, |f| f.seq),
                    f.map_or(0.0, |f| f.fov_deg)
                );
                log!(
                    "stats: head pose to headset: {:.1} headset frames on average, {} at most ({} pictures)",
                    s.age[1] as f32 / s.age[0].max(1) as f32,
                    s.age[2],
                    s.age[0]
                );
                if cfg.hands_ahead > 0.0 {
                    log!(
                        "stats: hands_ahead: asked {:.0} ms ahead, {:.1} cm at most",
                        self.delay.ahead(cfg.hands_ahead) * 1000.0,
                        s.lead * 100.0
                    );
                }
                if cfg.stereo_alternate || s.alternate_pictures > 0 {
                    log!(
                        "stats: alternate eyes {}: {:.1} pictures/s drawn for one eye, {:.1}/s with the other eye's own last picture for its gaps, {:.1}/s pure (each eye its own picture); last frame's eye {}",
                        if cfg.stereo_alternate { "on" } else { "off" },
                        s.alternate_pictures as f32 / secs,
                        s.alternate_with_own as f32 / secs,
                        s.alternate_pure as f32 / secs,
                        f.map_or(0, |f| f.eye)
                    );
                }
            }
            if cfg.dlss_per_eye {
                use crate::eyedlss::{JOINED, NO_CAMERA, RESTARTED, SHARED, TWIN};
                let take = |n: &AtomicU64| n.swap(0, Ordering::Relaxed);
                log!(
                    "stats: dlss_per_eye: {:.1} pictures/s to the right eye's DLSS, {:.1}/s with the motion joined, {} begun anew, {} without a camera, {:.1}/s offsets shared",
                    take(&TWIN) as f32 / secs,
                    take(&JOINED) as f32 / secs,
                    take(&RESTARTED),
                    take(&NO_CAMERA),
                    take(&SHARED) as f32 / secs
                );
            }
            if cfg.dlss_center > 0.0 {
                let b = crate::center::BOX.load(Ordering::Relaxed);
                let [l, t, r, d] = [48, 32, 16, 0].map(|k| b >> k & 0xFFFF);
                log!(
                    "stats: dlss_center: {:.1} pictures/s with the box, {} begun anew; last box {l},{t} to {r},{d} of the game's picture",
                    crate::center::MADE.swap(0, Ordering::Relaxed) as f32 / secs,
                    crate::center::ANEW.swap(0, Ordering::Relaxed)
                );
            }
            if cfg.dlss_timing {
                let n = crate::center::TIMED.swap(0, Ordering::Relaxed);
                let ns = crate::center::TIME_NS.swap(0, Ordering::Relaxed);
                log!(
                    "stats: dlss_timing: {:.2} ms on the card for each upscaling ({n} measured, dlss_center={})",
                    ns as f64 / n.max(1) as f64 / 1e6,
                    cfg.dlss_center
                );
            }
            if self.square != 0.0 {
                log!(
                    "stats: view shape: {:.3}, wider in a turn of the head {} times so far; last picture {:.3}",
                    self.square,
                    self.turn_wide.times,
                    self.shown.as_ref().map_or(0.0, |s| s.aspect)
                );
            }
            if cfg.puredark || cfg.own_other_eye {
                log!(
                    "stats: {}: {:.1} pictures/s with the other eye made from the same frame; so far: {} made, {} reused, {} not made",
                    self.renderer.maker(),
                    s.puredark as f32 / secs,
                    crate::afw::MADE.load(Ordering::Relaxed),
                    crate::afw::REUSED.load(Ordering::Relaxed),
                    crate::afw::REFUSED.load(Ordering::Relaxed)
                );
            }
            if let Some((composites, left_out)) = larpui::counters() {
                log!(
                    "stats: interface panel {}: {:.1} drawn/s, shown in {:.0} headset frames/s, {:.1} copied/s; larp: {} composites, {} left out of the picture",
                    if cfg.ui_panel { "on" } else { "off" },
                    s.ui_pictures as f32 / secs,
                    s.ui_frames as f32 / secs,
                    (capture::UI_COPIES.load(Ordering::Relaxed) - s.ui_copies) as f32 / secs,
                    composites,
                    left_out
                );
            }
            let ahead: Vec<u64> = capture::LABEL_AHEAD
                .iter()
                .map(|n| n.swap(0, Ordering::Relaxed))
                .collect();
            log!(
                "stats: labels {}: pictures presented with the game 0/1/2/3+ frames ahead: {}/{}/{}/{}",
                if cfg.label_by_draw { "by the draw" } else { "by the present" },
                ahead[0], ahead[1], ahead[2], ahead[3]
            );
            let ahead: Vec<u64> = crate::depth::VIEW_AHEAD
                .iter()
                .chain([&crate::depth::VIEW_UNKNOWN])
                .map(|n| n.swap(0, Ordering::Relaxed))
                .collect();
            log!(
                "stats: upscalings known by their view with the game 0/1/2/3+ frames ahead: {}/{}/{}/{}; not known {}",
                ahead[0], ahead[1], ahead[2], ahead[3], ahead[4]
            );
            if cfg.lens_view {
                let [given, taken, strange] = [
                    &crate::lensjitter::GIVEN,
                    &crate::lensjitter::TAKEN,
                    &crate::lensjitter::STRANGE,
                ]
                .map(|n| n.load(Ordering::Relaxed));
                log!("stats: lens_view: upscalings given the shift {given}, taken out of {taken}, not known {strange} (since the start)");
            }
            log!(
                "stats: cortes: {} apuntados; imagenes de otra camara tapadas {}; imagenes sin profundidad saltadas {}",
                self.cuts.total,
                self.cuts.foreign_hidden,
                self.cuts.no_depth_skipped
            );
        }
        self.stats = Stats {
            presents,
            copies,
            skipped,
            evaluates,
            depth_copies,
            depth_submitted,
            ui_copies: capture::UI_COPIES.load(Ordering::Relaxed),
            frame_tagged: capture::FRAME_TAGGED.load(Ordering::Relaxed),
            ..Stats::default()
        };
        self.stats_at = now;
    }

    /// Runs until the session has to end.
    unsafe fn serve(&mut self) -> End {
        loop {
            if let Some(end) = self.poll_events() {
                return end;
            }
            if let Some(end) = self.housekeeping() {
                return end;
            }
            if !self.running {
                self.idle();
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            if let Err(e) = self.frame() {
                log!("headset: {e}: the session is made again");
                return End::Leave(Duration::from_secs(5));
            }
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.idle();
        if self.controllers_seen {
            pad::set(None);
            log!("headset: the Quest controllers no longer act as the pad");
        }
        // SAFETY: handles of this session, destroyed once, children first.
        unsafe {
            self.drop_chain();
            self.drop_eyes();
            self.drop_ui();
            (self.dial, self.rounds) = (None, None);
            let api = &self.rt.api;
            for space in self
                .hand_spaces
                .take()
                .into_iter()
                .flatten()
                .chain(self.aim_spaces.take().into_iter().flatten())
                .chain([self.view, self.local])
            {
                if space.into_raw() != 0 {
                    (api.destroy_space)(space);
                }
            }
            (api.destroy_session)(self.handle);
        }
        self.renderer.wait_idle(1000);
        release_shared_reads();
        let _ = &self.device; // kept alive until here: the runtime and the renderer used it
        log!("headset: session ended");
    }
}

// --- The thread ----------------------------------------------------------------------------------------

/// Logs a message when it differs from the last one (the same failure repeats every few seconds).
struct Once(String);

impl Once {
    fn say(&mut self, message: String) {
        if self.0 != message {
            log!("headset: {message}");
            self.0 = message;
        }
    }
}

fn pause(d: Duration) {
    // In short steps: the thread ends soon after the DLL switches itself off.
    let until = Instant::now() + d;
    while Instant::now() < until && !DISABLED.load(Ordering::Relaxed) {
        std::thread::sleep(
            Duration::from_millis(100).min(until.saturating_duration_since(Instant::now())),
        );
    }
}

fn run() {
    let mut once = Once(String::new());
    let mut wait = Duration::ZERO;
    let mut failures = 0u32;
    loop {
        pause(wait);
        wait = Duration::from_secs(1);
        if DISABLED.load(Ordering::Relaxed) {
            return;
        }
        config::load(false);
        if !config::get().enabled {
            once.say("switched off in the settings (enabled = false)".into());
            continue;
        }
        if shared_device().is_none() {
            continue; // the game has no swap chain yet
        }
        let Some(manifest_path) = active_manifest() else {
            once.say("no OpenXR runtime is active on this PC (no ActiveRuntime in the registry): nothing to show the game in".into());
            wait = Duration::from_secs(5);
            continue;
        };
        // SAFETY: the runtime's entry points are called as the OpenXR loader calls them.
        let rt = match unsafe { Runtime::open(&manifest_path) } {
            Ok(rt) => rt,
            Err(e) => {
                once.say(e);
                failures += 1;
                wait = Duration::from_secs(u64::from(5 * failures.min(12)));
                continue;
            }
        };
        once.say(format!(
            "OpenXR runtime: {} ({})",
            rt.name,
            rt.manifest.display()
        ));

        let mut manifest_checked = Instant::now();
        loop {
            if DISABLED.load(Ordering::Relaxed) {
                return;
            }
            config::load(false);
            if !config::get().enabled || shared_device().is_none() {
                break;
            }
            if manifest_checked.elapsed() >= Duration::from_secs(10) {
                manifest_checked = Instant::now();
                if active_manifest().is_some_and(|m| m != rt.manifest) {
                    log!("headset: the active OpenXR runtime has changed");
                    break;
                }
            }
            // SAFETY: as above.
            let system = match unsafe { rt.system() } {
                Ok(Some(system)) => system,
                Ok(None) => {
                    once.say(format!(
                        "no headset is connected to {} yet: waiting for it",
                        rt.name
                    ));
                    pause(Duration::from_secs(2));
                    continue;
                }
                Err(e) => {
                    once.say(e);
                    failures += 1;
                    wait = Duration::from_secs(u64::from(5 * failures.min(12)));
                    break;
                }
            };
            let Some((device, epoch)) = shared_device() else {
                break;
            };
            // SAFETY: as above; the session borrows the runtime and is dropped before it.
            let end = unsafe {
                match Session::create(&rt, system, &device, epoch) {
                    Ok(mut session) => {
                        once.0.clear();
                        let since = Instant::now();
                        let end = session.serve();
                        // A session that ends soon after it starts counts as a failure: the
                        // next tries come further and further apart.
                        if since.elapsed() >= Duration::from_secs(30) {
                            failures = 0;
                        } else {
                            failures += 1;
                        }
                        end
                    }
                    Err(e) => {
                        once.say(format!("no session: {e}"));
                        failures += 1;
                        End::Again(Duration::from_secs(u64::from(5 * failures.min(12))))
                    }
                }
            };
            let backoff = Duration::from_secs(u64::from(5 * failures.min(12)));
            match end {
                End::Again(d) => pause(d.max(backoff)),
                End::Leave(d) => {
                    wait = d.max(backoff).max(Duration::from_secs(1));
                    break;
                }
            }
        }
    }
}
