//! (0.5.62) The other eye's picture, made by us (`own_other_eye`), instead of by PureDark's add-on
//! (`afw.rs`).
//!
//! With alternate eyes the game draws each frame for one eye. The other eye's picture is made of
//! that same frame: every point is moved to where the other eye sees it (its depth says how far),
//! and what the frame does not show (the ground behind the gun, the side of a hand that looks to
//! the other eye) comes from that eye's own last picture, one frame old. The game's motion says
//! where each thing was in it, so it also fits for a hand or a car that moves by itself.
//!
//! What this has against the add-on: the holes beside near things are not filled with repeated
//! pieces of them, soft edges go with their own thing, and there is no closed file to download.
//! The work is in `othereye.hlsl`, five compute passes, and one before them (0.5.87) that keeps
//! what each eye saw behind the hands: a hand that goes far from one picture to the next uncovers
//! what neither the frame nor the last picture shows.
//!
//! Runs on the headset thread only, recording into the renderer's list; the caller makes sure
//! the card has finished the last list this was recorded into (one set of textures and
//! descriptors). Anything not as expected: `None`, and the caller does what it did without it.

use std::mem::ManuallyDrop;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};

use windows::core::{s, Interface, PCSTR};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::afw::{between, plugin_format, Warped, MADE, REFUSED, REUSED};
use crate::cam::Cam;
use crate::capture::{transition, view_aspect, Frame};
use crate::{log, render};

const SHADER: &str = include_str!("othereye.hlsl");

/// The widest picture: a column is kept in 12 bits (`packed` in the shader).
const MOST_WIDTH: u32 = 4096;

/// There is a last picture of the made eye.
const HAS_OLD: u32 = 1;
/// The motion leads to it (it is of the frame just before).
const MOTION_LEADS: u32 = 2;
/// Colours show where each pixel came from (`stereo_show_depth`).
const SHOW: u32 = 4;
/// Something was kept of what the made eye saw, from before its last picture.
const KEPT_BEFORE: u32 = 8;
/// What is kept (now with that picture in it) is of the frame's view: it can be used.
const KEPT_FITS: u32 = 16;
/// What was kept this many frames before is still gone on with (a hitch or two).
const KEPT_FOR: u32 = 8;

/// The shader's constants, in its order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    active: [u32; 2],
    size: [u32; 2],
    jitter: [f32; 2],
    old_jitter: [f32; 2],
    motion_scale: [f32; 2],
    shift: f32,
    flags: u32,
    /// The last picture's camera seen from the made eye's: rows right, up, back, with the way.
    old_camera: [f32; 12],
    extent: [f32; 2],
    near_plane: f32,
    bar: f32,
    full: f32,
    unused: [f32; 3],
    /// The camera of what was kept seen from the last picture's, as `old_camera`.
    kept_camera: [f32; 12],
}
const CONSTANTS: u32 = (size_of::<Constants>() / 4) as u32;

/// Textures read (t0 to t10), then written (u0 to u5).
const READ: usize = 11;
const WRITTEN: usize = 6;
/// Ours: guide, way, shaped, landed, and the picture (in the order of u0 to u4).
const OURS: usize = 5;
/// The passes, and what goes before the shader's text for each.
const PASSES: [(PCSTR, &str); 6] = [
    (s!("keep_cs"), ""),
    (s!("guide_cs"), ""),
    (s!("edges_cs"), ""),
    (s!("scatter_cs"), ""),
    (s!("fill_cs"), ""),
    (s!("fill_cs"), "#define HOLES\n"),
];

/// What is kept: the colour, and the depth in alpha.
const KEPT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// The state textures are read in here.
pub(crate) const READABLE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;

struct Gpu {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    passes: Vec<ID3D12PipelineState>,
    /// How long each took, in ms: compiled, and made by the driver.
    took: Vec<(u32, u32)>,
    heap: ID3D12DescriptorHeap,
    increment: usize,
    ours: Vec<ID3D12Resource>,
    /// What each eye saw behind the hands, at half size: two for the left eye (one is written from
    /// the other), two for the right one.
    kept: Vec<ID3D12Resource>,
    /// (0.5.110, `between.rs`) The made picture before this one, when it is wanted (`OtherEye::two`).
    spare: Option<ID3D12Resource>,
    /// Which of an eye's two is the newest, and the picture last put in it (its stamp and camera).
    newest: [usize; 2],
    kept_of: [Option<(u32, Cam)>; 2],
    /// The pictures' size and format.
    made_for: (u32, u32, DXGI_FORMAT),
}

/// A picture and what was drawn with it, as the passes read them (all in the
/// pixel-shader-resource state).
struct Source<'a> {
    color: &'a ID3D12Resource,
    depth: &'a ID3D12Resource,
}

/// The made eye's own last picture.
struct Last<'a> {
    from: Source<'a>,
    /// The made eye: 0 left, 1 right.
    eye: usize,
    stamp: u32,
    cam: Cam,
    /// Its view is as wide and as high as the frame's.
    fits: bool,
    aspect: f32,
}

/// (0.5.110) What the last picture was made with, for `between.rs`.
#[derive(Clone, Copy)]
pub(crate) struct Of {
    pub stamp: u32,
    /// The eye the frame was drawn for: 0 left, 1 right.
    pub drawn: usize,
    /// The motion leads to the picture before, of the same view.
    pub leads: bool,
    /// The made picture before this one is there: of the frame before.
    pub before: bool,
    pub cam: Cam,
    /// The way from the drawn eye to the made one (m), and the view's shape.
    pub side: f32,
    pub aspect: f32,
    pub size: [u32; 2],
    pub bar: f32,
    pub full: f32,
    pub shift: f32,
    pub extent: [f32; 2],
    pub format: DXGI_FORMAT,
}

/// (0.5.110) What the passes leave behind, all in the state textures are read in.
pub(crate) struct Left<'a> {
    pub guide: &'a ID3D12Resource,
    pub way: &'a ID3D12Resource,
    pub shaped: &'a ID3D12Resource,
    pub landed: &'a ID3D12Resource,
    pub made: &'a ID3D12Resource,
    /// The made picture before it (itself, when there is none).
    pub before: &'a ID3D12Resource,
    /// What each eye saw behind the hands, and the camera it was seen with.
    pub kept: [(&'a ID3D12Resource, Option<Cam>); 2],
}

#[derive(Default)]
pub(crate) struct OtherEye {
    /// (0.5.110) The made picture before the last one is kept too.
    pub(crate) two: bool,
    of: Option<Of>,
    gpu: Option<Gpu>,
    /// The shaders being made on a thread of their own (they take a second, and the headset's
    /// picture would stand still for it).
    coming: Option<Receiver<Result<Gpu, String>>>,
    /// It cannot work in this run.
    dead: bool,
    /// What the last picture was made of: the frame's stamp, its eye and the distance.
    last: Option<(u32, u8, u32)>,
    said: Vec<&'static str>,
}

impl OtherEye {
    /// Gives the pictures' memory back while it is not used (the card has finished with them: the
    /// caller's to know). The shaders stay, not to be made again in the middle of a game.
    pub(crate) fn rest(&mut self) {
        if let Some(g) = self.gpu.as_mut() {
            g.forget();
        }
        self.last = None;
        self.of = None;
    }

    /// (0.5.110) The last picture made: what it was made with, and what the passes left.
    pub(crate) fn left(&self) -> Option<(Of, Left<'_>)> {
        let (of, g) = (self.of?, self.gpu.as_ref()?);
        let [guide, way, shaped, landed, made] = g.ours.first_chunk::<OURS>()?;
        let kept = |eye: usize| {
            let cam = g.kept_of[eye].map(|(_, cam)| cam);
            Some((g.kept.get(eye * 2 + g.newest[eye])?, cam))
        };
        Some((
            of,
            Left {
                guide,
                way,
                shaped,
                landed,
                made,
                before: g.spare.as_ref().unwrap_or(made),
                kept: [kept(0)?, kept(1)?],
            },
        ))
    }

    /// Whether the shaders are there; asks for them the first time.
    unsafe fn ready(&mut self, device: &ID3D12Device) -> Result<bool, String> {
        if self.gpu.is_some() {
            return Ok(true);
        }
        let Some(coming) = self.coming.as_ref() else {
            let (send, coming) = std::sync::mpsc::channel();
            let device = device.clone();
            std::thread::Builder::new()
                .name("vivr_host other eye".into())
                .spawn(move || {
                    crate::guarded("own_other_eye", || {
                        let start = std::time::Instant::now();
                        // SAFETY: plain calls on a live device, which any thread may use.
                        let made = unsafe { Gpu::new(device) };
                        if let Ok(gpu) = &made {
                            log!(
                                "own_other_eye: ready in {} ms (each pass, compiled and made: {:?})",
                                start.elapsed().as_millis(),
                                gpu.took
                            );
                        }
                        let _ = send.send(made);
                    });
                })
                .map_err(|e| format!("no thread for the shaders: {e}"))?;
            self.coming = Some(coming);
            return Ok(false);
        };
        let made = match coming.try_recv() {
            Err(TryRecvError::Empty) => return Ok(false),
            Err(TryRecvError::Disconnected) => Err("the shaders were not made".into()),
            Ok(made) => made,
        };
        self.coming = None;
        self.gpu = Some(made?);
        Ok(true)
    }

    /// (Tests: the shaders at once.)
    #[cfg(test)]
    pub(crate) unsafe fn now(device: &ID3D12Device) -> OtherEye {
        let start = std::time::Instant::now();
        let gpu = Gpu::new(device.clone()).expect("the shaders");
        // (Not `println`: seen in a run that passes too.)
        let _ = std::io::Write::write_all(
            &mut std::io::stderr(),
            format!(
                "own_other_eye: ready in {} ms, {:?}\n",
                start.elapsed().as_millis(),
                gpu.took
            )
            .as_bytes(),
        );
        OtherEye {
            gpu: Some(gpu),
            ..Default::default()
        }
    }

    /// Why a frame was not used (once in the log each).
    fn refuse(&mut self, why: &'static str) -> Option<Warped> {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        if !self.said.contains(&why) {
            self.said.push(why);
            log!("own_other_eye: a frame not used: {why}");
        }
        None
    }

    /// Records, into `list` (open, on the headset thread's queue), the other eye's picture for
    /// `frame`; `other` is the newest picture drawn for that eye. `None`: not made.
    pub(crate) unsafe fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        frame: &Frame,
        other: Option<&Frame>,
        bars: f32,
        baseline: f32,
    ) -> Option<Warped> {
        if self.dead {
            return None;
        }
        match self.ready(device) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(why) => {
                self.give_up(&why);
                return None;
            }
        }
        let Some(eye) = render::drawn_for(frame.eye) else {
            return self.refuse("it was drawn for no eye");
        };
        let Some(depth) = frame.depth.as_ref() else {
            return self.refuse("it has no depth");
        };
        let Some(motion) = depth.motion.as_ref() else {
            return self.refuse("it has no motion (DLSS was given none)");
        };
        let Some(cam) = frame.cam.filter(|c| c.sane()) else {
            return self.refuse("it has no camera (vivr 0.9.143 or later writes it)");
        };
        if cam.eye != u32::from(frame.eye) {
            return self.refuse("its camera is another eye's");
        }
        if !(0.03..0.2).contains(&baseline) {
            return self.refuse("the distance between the eyes is not known yet");
        }
        let Some(format) = plugin_format(frame.format) else {
            return self.refuse("its picture has a format this does not write");
        };
        let bar = ((frame.width as f32) * bars.clamp(0.0, 0.2)).round() as u32;
        let size = [frame.width.saturating_sub(2 * bar), frame.height];
        let (dd, md) = (depth.tex.GetDesc(), motion.GetDesc());
        let used = [depth.used.0, depth.used.1];
        if size[0] < 64 || size[1] < 64 || size[0] > MOST_WIDTH {
            return self.refuse("its picture is too small, or wider than 4096");
        }
        if used[0] == 0
            || used[1] == 0
            || u64::from(used[0]) > dd.Width.min(md.Width)
            || used[1] > dd.Height.min(md.Height)
        {
            return self.refuse("its depth or its motion does not cover the picture");
        }
        // The same frame again (the headset is faster than the game): what was made of it.
        let key = (frame.stamp, frame.eye, baseline.to_bits());
        let again = frame.stamp != 0 && self.last == Some(key);
        if let (true, Some(gpu)) = (again, self.gpu.as_ref()) {
            if gpu.made_for == (size[0], size[1], format) {
                REUSED.fetch_add(1, Ordering::Relaxed);
                return Some(warped(gpu, bar, frame.width));
            }
        }

        let aspect = view_aspect(cam.aspect, used[0], used[1]);
        let side = if eye == 0 { baseline } else { -baseline };
        let old = other.filter(|o| {
            render::drawn_for(o.eye) == Some(1 - eye)
                && (o.width, o.height, o.format) == (frame.width, frame.height, frame.format)
                && o.tex.as_raw() != frame.tex.as_raw()
                && o.depth
                    .as_ref()
                    .is_some_and(|d| d.used == depth.used && d.tex.as_raw() != depth.tex.as_raw())
        });
        // The way between the two cameras: none over a jump.
        let way = old.and_then(|o| {
            let next = frame.stamp != 0 && o.stamp != 0 && frame.stamp.wrapping_sub(o.stamp) == 1;
            let mut then = o.cam.filter(|c| c.sane() && c.eye == u32::from(o.eye))?;
            if next {
                // (The motion knows of a view that grew or shrank; only a jump is looked for.)
                (then.fov_deg, then.aspect) = (cam.fov_deg, cam.aspect);
            }
            between(&cam, side, &then, aspect, size[0] as f32).map(|p| (o, next, p))
        });
        let half = (cam.fov_deg.to_radians() * 0.5).tan();
        let mut consts = Constants {
            active: used,
            size,
            jitter: depth.jitter.map(|j| j.clamp(-1.0, 1.0)),
            motion_scale: depth.mv_scale,
            shift: -side * size[0] as f32 / (2.0 * half * aspect * cam.near),
            old_camera: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            extent: [half * aspect, half],
            near_plane: cam.near,
            bar: bar as f32,
            full: frame.width as f32,
            ..Default::default()
        };
        let asked = cfg!(test) && std::env::var_os("VIVR_SHOW").is_some();
        if crate::config::get().stereo_show_depth || asked {
            consts.flags |= SHOW;
        }
        let now = Source {
            color: &frame.tex,
            depth: &depth.tex,
        };
        let mut then = None;
        if let Some((o, next, p)) = way {
            if let (Some(d), Some(was)) = (o.depth.as_ref(), o.cam) {
                consts.flags |= HAS_OLD | if next { MOTION_LEADS } else { 0 };
                consts.old_jitter = d.jitter.map(|j| j.clamp(-1.0, 1.0));
                consts.old_camera.copy_from_slice(&p[..12]);
                then = Some(Last {
                    from: Source {
                        color: &o.tex,
                        depth: &d.tex,
                    },
                    eye: usize::from(eye == 0),
                    stamp: o.stamp,
                    cam: was,
                    fits: (was.fov_deg - cam.fov_deg).abs() <= 0.1
                        && (was.aspect - cam.aspect).abs() <= 0.001,
                    aspect,
                });
            }
        }
        let before = self.of.take();
        let mut of = Of {
            stamp: frame.stamp,
            drawn: eye,
            leads: consts.flags & MOTION_LEADS != 0 && then.as_ref().is_some_and(|o| o.fits),
            before: false,
            cam,
            side,
            aspect,
            size,
            bar: consts.bar,
            full: consts.full,
            shift: consts.shift,
            extent: consts.extent,
            format,
        };
        // (Made of the frame just before, for the eye this one was drawn for.)
        let follows = before.is_some_and(|b| {
            b.drawn == 1 - eye
                && b.stamp != 0
                && of.stamp.wrapping_sub(b.stamp) == 1
                && (b.size, b.format) == (of.size, of.format)
        });
        let made = self.draw(list, &now, motion, then.as_ref(), format, consts);
        match made {
            Ok(()) => {
                MADE.fetch_add(1, Ordering::Relaxed);
                self.last = Some(key);
                let gpu = self.gpu.as_ref()?;
                of.before = follows && gpu.spare.is_some();
                self.of = Some(of);
                Some(warped(gpu, bar, frame.width))
            }
            Err(why) => {
                self.give_up(&why);
                None
            }
        }
    }

    fn give_up(&mut self, why: &str) {
        self.dead = true;
        self.gpu = None;
        REFUSED.fetch_add(1, Ordering::Relaxed);
        log!("own_other_eye: off for this run: {why}");
    }

    /// The passes. An error comes before anything is recorded.
    unsafe fn draw(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        now: &Source,
        motion: &ID3D12Resource,
        then: Option<&Last>,
        format: DXGI_FORMAT,
        mut consts: Constants,
    ) -> Result<(), String> {
        self.last = None;
        let Some(gpu) = self.gpu.as_mut() else {
            return Err("no passes".into());
        };
        if gpu.ensure(consts.size[0], consts.size[1], format)? {
            log!(
                "own_other_eye: pictures of {}x{} (format {}, bars {} px), depth {}x{}, jitter {:?}, motion scale {:?}, near {:.3}, a point there moves {:.0} px",
                consts.size[0],
                consts.size[1],
                format.0,
                consts.bar,
                consts.active[0],
                consts.active[1],
                consts.jitter,
                consts.motion_scale,
                consts.near_plane,
                consts.shift
            );
        }
        if self.two {
            // (The card has finished with it: one list at a time.)
            let next = match gpu.spare.take() {
                Some(t) => t,
                None => texture(&gpu.device, consts.size[0], consts.size[1], format)?,
            };
            gpu.spare = Some(std::mem::replace(&mut gpu.ours[OURS - 1], next));
        } else {
            gpu.spare = None;
        }
        // (The same last picture again, with a newer frame: it is in there already.)
        let mut keep = false;
        if let Some(o) = then {
            let before = gpu.kept_of[o.eye].filter(|_| o.stamp != 0);
            keep = before.is_none_or(|(stamp, _)| stamp != o.stamp);
            if let (true, true, Some((stamp, cam))) = (keep, o.fits, before) {
                // (Nothing over a jump, nor from another view.)
                let width = consts.size[0] as f32;
                let way = between(&o.cam, 0.0, &cam, o.aspect, width);
                if let (Some(p), true) = (way, o.stamp.wrapping_sub(stamp) <= KEPT_FOR) {
                    consts.flags |= KEPT_BEFORE;
                    consts.kept_camera.copy_from_slice(&p[..12]);
                }
            }
            if o.fits {
                consts.flags |= KEPT_FITS;
            }
        }
        gpu.record(list, now, motion, then, keep, format, &consts)
    }
}

/// What the caller draws: the made picture, whole (nothing left to fill).
fn warped(gpu: &Gpu, bar: u32, width: u32) -> Warped {
    Warped {
        tex: gpu.ours[OURS - 1].clone(),
        format: gpu.made_for.2,
        bars: bar as f32 / width.max(1) as f32,
        raw: None,
        checked: true,
    }
}

/// The signature of compute passes that read `read` textures (t0 on) and write `written` (u0 on),
/// one table for all, with `constants` numbers (b0) and a linear sampler (s0).
pub(crate) unsafe fn compute_root(
    device: &ID3D12Device,
    read: usize,
    written: usize,
    constants: u32,
) -> Result<ID3D12RootSignature, String> {
    let range = |kind, count: usize, start: usize| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count as u32,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: start as u32,
    };
    let ranges = [
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, read, 0),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, written, read),
    ];
    let params = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: constants,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let clamp = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: clamp,
        AddressV: clamp,
        AddressW: clamp,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        ..Default::default()
    };
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 1,
        pStaticSamplers: &sampler,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    render::serialize_root(device, &desc)
}

pub(crate) unsafe fn compute_pass(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    code: &[u8],
) -> Result<ID3D12PipelineState, String> {
    device
        .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            // SAFETY: a copy of the pointer without a reference of its own, never dropped.
            pRootSignature: ManuallyDrop::new(std::mem::transmute_copy(root)),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        })
        .map_err(|e| format!("CreateComputePipelineState: {e}"))
}

/// A texture the passes can write, in the state they read in.
pub(crate) unsafe fn texture(
    device: &ID3D12Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Alignment: 0,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    };
    let mut tex: Option<ID3D12Resource> = None;
    device
        .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, READABLE, None, &mut tex)
        .map_err(|e| format!("CreateCommittedResource (own_other_eye): {e}"))?;
    tex.ok_or_else(|| "CreateCommittedResource gave no texture".into())
}

impl Gpu {
    unsafe fn new(device: ID3D12Device) -> Result<Gpu, String> {
        let e = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let root = compute_root(&device, READ, WRITTEN, CONSTANTS)?;
        let pass = |i: usize| -> Result<(ID3D12PipelineState, (u32, u32)), String> {
            let (entry, before) = PASSES[i];
            let start = std::time::Instant::now();
            let code = render::compile(&format!("{before}{SHADER}"), entry, s!("cs_5_0"))?;
            let compiled = start.elapsed().as_millis() as u32;
            let pso = compute_pass(&device, &root, &code)?;
            let all = start.elapsed().as_millis() as u32;
            Ok((pso, (compiled, all - compiled)))
        };
        // (All at once: one after the other they take several seconds.)
        let (passes, took) = std::thread::scope(|all| {
            let pass = &pass;
            let coming: Vec<_> = (0..PASSES.len())
                .map(|i| all.spawn(move || pass(i)))
                .collect();
            let made = coming.into_iter().map(|one| {
                one.join()
                    .unwrap_or_else(|_| Err("a shader's thread failed".into()))
            });
            made.collect::<Result<(Vec<_>, Vec<_>), String>>()
        })?;
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (READ + WRITTEN) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .map_err(e("CreateDescriptorHeap (own_other_eye)"))?;
        let increment = device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        Ok(Gpu {
            device,
            root,
            passes,
            took,
            heap,
            increment,
            ours: Vec::new(),
            kept: Vec::new(),
            spare: None,
            newest: [0; 2],
            kept_of: [None; 2],
            made_for: (0, 0, DXGI_FORMAT_UNKNOWN),
        })
    }

    /// Lets go of the pictures (the card has finished with them).
    fn forget(&mut self) {
        self.ours.clear();
        self.kept.clear();
        self.spare = None;
        self.kept_of = [None; 2];
    }

    fn formats(format: DXGI_FORMAT) -> [DXGI_FORMAT; OURS] {
        [
            DXGI_FORMAT_R32_FLOAT,
            DXGI_FORMAT_R16G16_FLOAT,
            DXGI_FORMAT_R32_FLOAT,
            DXGI_FORMAT_R32_UINT,
            format,
        ]
    }

    /// Our textures for pictures of this size and format; whether they are new. (The card has
    /// finished with the old ones: see the module's text.)
    unsafe fn ensure(&mut self, width: u32, height: u32, f: DXGI_FORMAT) -> Result<bool, String> {
        if self.made_for == (width, height, f) && self.ours.len() == OURS && self.kept.len() == 4 {
            return Ok(false);
        }
        self.forget();
        for format in Self::formats(f) {
            self.ours
                .push(texture(&self.device, width, height, format)?);
        }
        for _ in 0..4 {
            let half = (width.div_ceil(2), height.div_ceil(2));
            self.kept.push(texture(&self.device, half.0, half.1, KEPT)?);
        }
        self.made_for = (width, height, f);
        Ok(true)
    }

    /// `keep`: the last picture is not in what is kept yet.
    #[allow(clippy::too_many_arguments)]
    unsafe fn record(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        now: &Source,
        motion: &ID3D12Resource,
        then: Option<&Last>,
        keep: bool,
        format: DXGI_FORMAT,
        consts: &Constants,
    ) -> Result<(), String> {
        let depth_format = |r: &ID3D12Resource| {
            let f = r.GetDesc().Format;
            crate::depth::depth_view_format(f)
                .ok_or_else(|| format!("the depth has a format not read here ({})", f.0))
        };
        let mf = motion.GetDesc().Format;
        let mf = crate::depth::motion_view_format(mf)
            .ok_or_else(|| format!("the motion has a format not read here ({})", mf.0))?;
        // (With no last picture its place in the table still needs something: this one's.)
        let old = then.map_or(now, |o| &o.from);
        let ours = Self::formats(format);
        // What is kept for the made eye: read from one of its two, written into the other.
        let made = then.map_or(0, |o| o.eye);
        let newest = if keep {
            1 - self.newest[made]
        } else {
            self.newest[made]
        };
        let (kept, kept_old) = (
            &self.kept[made * 2 + newest],
            &self.kept[made * 2 + 1 - newest],
        );
        let read: [(&ID3D12Resource, DXGI_FORMAT); READ] = [
            (now.depth, depth_format(now.depth)?),
            (motion, mf),
            (now.color, format),
            (old.color, format),
            (old.depth, depth_format(old.depth)?),
            (&self.ours[0], ours[0]),
            (&self.ours[1], ours[1]),
            (&self.ours[2], ours[2]),
            (&self.ours[3], ours[3]),
            (kept_old, KEPT),
            (kept, KEPT),
        ];
        let cpu = self.heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: cpu + i * self.increment,
        };
        for (i, (tex, f)) in read.into_iter().enumerate() {
            self.device
                .CreateShaderResourceView(tex, Some(&render::srv_desc(f)), at(i));
        }
        let written = self.ours.iter().zip(ours).chain([(kept, KEPT)]);
        for (i, (tex, format)) in written.enumerate() {
            self.device.CreateUnorderedAccessView(
                tex,
                None,
                Some(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_UAV {
                            MipSlice: 0,
                            PlaneSlice: 0,
                        },
                    },
                }),
                at(READ + i),
            );
        }
        // The pictures' own state is for pixel shaders only.
        let pixel = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        let turn = |from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES| {
            list.ResourceBarrier(&[now.color, now.depth, motion].map(|r| transition(r, from, to)));
            if let Some(o) = then {
                list.ResourceBarrier(
                    &[o.from.color, o.from.depth].map(|r| transition(r, from, to)),
                );
            }
        };
        let write = |i: usize| {
            transition(
                &self.ours[i],
                READABLE,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )
        };
        let done = |i: usize| {
            transition(
                &self.ours[i],
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                READABLE,
            )
        };
        turn(pixel, READABLE);
        list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
        list.SetComputeRootSignature(&self.root);
        list.SetComputeRootDescriptorTable(0, self.heap.GetGPUDescriptorHandleForHeapStart());
        list.SetComputeRoot32BitConstants(1, CONSTANTS, std::ptr::from_ref(consts).cast(), 0);
        let go = |pass: usize| {
            list.SetPipelineState(&self.passes[pass]);
            // (What is kept is half as wide and as high.)
            let group = if pass == 0 { 16 } else { 8 };
            list.Dispatch(
                consts.size[0].div_ceil(group),
                consts.size[1].div_ceil(group),
                1,
            );
        };
        if keep {
            let access = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
            list.ResourceBarrier(&[transition(kept, READABLE, access)]);
            go(0);
            list.ResourceBarrier(&[transition(kept, access, READABLE)]);
        }
        list.ResourceBarrier(&[write(0), write(1)]);
        go(1);
        list.ResourceBarrier(&[done(0), done(1), write(2), write(3)]);
        go(2);
        // (What the second pass emptied is written on by the third.)
        let settle = render::settled(&self.ours[3]);
        list.ResourceBarrier(&[done(2), settle]);
        go(3);
        list.ResourceBarrier(&[done(3), write(4)]);
        // (Each writes the points the other leaves out.)
        go(4);
        go(5);
        list.ResourceBarrier(&[done(4)]);
        turn(READABLE, pixel);
        if let (true, Some(o)) = (keep, then) {
            self.newest[made] = newest;
            self.kept_of[made] = Some((o.stamp, o.cam));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "othereye_tests.rs"]
pub(crate) mod tests;
