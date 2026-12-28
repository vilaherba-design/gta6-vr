//! (0.5.110) Pictures between the game's, or a little ahead of the last one (`between_pictures`).
//!
//! The headset asks for a picture 72 to 120 times a second and the game makes about 40. In between,
//! the runtime turns the last one with the head, so that is smooth; hands, people, cars and the
//! world that goes by while walking still step 40 times a second. Here both eyes' last pictures are
//! moved to where things are at each of the headset's frames, by the depth and the motion the other
//! eye is made with (`othereye.rs`; so `own_other_eye` must be on).
//!
//! Two ways. `between`: from the picture before to the last one. What a moving thing uncovers was
//! seen in the one before, but everything is shown half a game frame later, or a little more. `ahead`: from the last
//! one on, as if things kept moving the same way. Nothing is shown later, but what is uncovered was
//! not always seen, and a hand that stops goes a little too far first.
//!
//! What the turn of the head did is left out of the motion: the picture keeps the turn it was drawn
//! with, and only its place moves (`Clock`, `moved`). The work is in `between.hlsl`.
//!
//! The idea of made pictures for the headset's free frames is larp-vr's "Hybrid" (0.9.37, GPL-3.0,
//! github.com/egaliTechnology/larp-vr); this code is our own and uses no optical flow.
//!
//! Runs on the headset thread only, in the renderer's list, with `othereye.rs`'s rule: one list with
//! this work on the card at a time. Anything not as expected: the game's picture as it is.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::afw::Warped;
use crate::capture::{transition, Frame};
use crate::math::{self, Pose};
use crate::othereye::{compute_pass, compute_root, texture, OtherEye, READABLE};
use crate::{log, render};

const SHADER: &str = include_str!("between.hlsl");

/// For the log: pictures moved.
pub(crate) static MOVED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Way {
    #[default]
    Off,
    Between,
    Ahead,
}

impl Way {
    pub(crate) fn parse(text: &str) -> Option<Way> {
        match text.to_ascii_lowercase().as_str() {
            "off" | "no" | "false" => Some(Way::Off),
            "between" => Some(Way::Between),
            "ahead" => Some(Way::Ahead),
            _ => None,
        }
    }
}

/// Which moment to show at each of the headset's frames.
#[derive(Default)]
pub(crate) struct Clock {
    /// When the last picture of the game came, and the usual time between two (ns).
    came: Option<i64>,
    every: f64,
    /// (`between`) How long before it the first moment shown is, in game frames.
    first: f32,
    /// The moment shown last, and how many pictures were made since it came.
    shown: f32,
    made: u32,
}

/// Times between two pictures that are a pace, and not a stop (ns).
const PACE: std::ops::RangeInclusive<i64> = 8_000_000..=80_000_000;
/// Less than this from the moment shown is not worth another picture.
const LEAST: f32 = 0.08;

impl Clock {
    /// A picture of the game came, for the headset frame shown at `now` (ns).
    /// `period`: the headset's, between two of its frames (ns).
    pub(crate) fn came(&mut self, now: i64, period: u64) {
        let gap = self.came.map(|c| now - c).filter(|g| PACE.contains(g));
        if let Some(gap) = gap {
            let gap = gap as f64;
            self.every = if self.every > 0.0 {
                self.every + 0.15 * (gap - self.every)
            } else {
                gap
            };
        }
        // The last headset frame before the next picture comes shows this one as it is: then every
        // step is as long as the others.
        self.first = if self.every > 0.0 {
            (1.0 - (period as f64 / self.every) as f32).clamp(0.5, 0.8)
        } else {
            0.5
        };
        self.came = Some(now);
        self.shown = 0.0;
        self.made = 0;
    }

    /// The moment for the headset frame shown at `now`, in game frames before the last picture
    /// (below 0: after it). `None`: the pace is not known.
    pub(crate) fn part(&self, way: Way, now: i64) -> Option<f32> {
        let since = now - self.came?;
        if self.every <= 0.0 || since < 0 {
            return None;
        }
        let gone = (since as f64 / self.every) as f32;
        match way {
            Way::Off => None,
            Way::Between => Some((self.first - gone).max(0.0)),
            Way::Ahead => Some((-gone).max(-1.0)),
        }
    }

    /// The same, if a new picture is worth making for it (`most`: since the game's last one).
    pub(crate) fn wants(&self, way: Way, now: i64, most: u32) -> Option<f32> {
        let part = self.part(way, now)?;
        ((part - self.shown).abs() >= LEAST && self.made < most).then_some(part)
    }

    pub(crate) fn showed(&mut self, part: f32) {
        self.shown = part;
        self.made += 1;
    }
}

/// The head then (`old`) seen from the head now, as rows.
pub(crate) fn turn_of(now: Pose, old: Pose) -> [f32; 9] {
    let [x, y, z, w] = old.q;
    let q = math::qmul([-x, -y, -z, w], now.q);
    let columns = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| math::rotate(q, a));
    std::array::from_fn(|i| columns[i % 3][i / 3])
}

/// The pose a moved picture is shown with: turned as it was drawn, from the place the head was at
/// that moment.
pub(crate) fn moved(now: Pose, old: Pose, part: f32) -> Pose {
    Pose {
        q: now.q,
        p: std::array::from_fn(|i| now.p[i] + part * (old.p[i] - now.p[i])),
    }
}

/// The shader's constants, in its order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    size: [u32; 2],
    bar: f32,
    full: f32,
    old_bar: f32,
    old_full: f32,
    shift: f32,
    flags: u32,
    part: f32,
    near_plane: f32,
    extent: [f32; 2],
    turn: [f32; 12],
    kept_camera: [f32; 12],
}
const CONSTANTS: u32 = (size_of::<Constants>() / 4) as u32;
const MADE_EYE: u32 = 1;
const HAS_BEFORE: u32 = 2;
const HAS_KEPT: u32 = 4;
const SHOW: u32 = 8;

/// Textures read (t0 to t12), then written (u0 to u4), for each eye.
const READ: usize = 13;
const WRITTEN: usize = 5;
const TABLE: usize = READ + WRITTEN;
/// The newest picture's place in it (t9).
const COLOR: usize = 9;
const PASSES: [PCSTR; 4] = [
    s!("field_cs"),
    s!("clear_cs"),
    s!("splat_cs"),
    s!("compose_cs"),
];

/// How far (it keeps the same part of the depth near and far, and below 0 for none), and the way.
const FAR: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;
const MOVES: DXGI_FORMAT = DXGI_FORMAT_R16G16_FLOAT;
const SPLAT: DXGI_FORMAT = DXGI_FORMAT_R32_UINT;
const KEPT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// The pictures' own state: for pixel shaders only.
const PIXEL: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

struct Shaders {
    root: ID3D12RootSignature,
    passes: [ID3D12PipelineState; 4],
    heap: ID3D12DescriptorHeap,
    increment: usize,
}

struct Textures {
    /// Per eye, two: the newest picture's and the one's before.
    far: [[ID3D12Resource; 2]; 2],
    moves: [ID3D12Resource; 2],
    splat: ID3D12Resource,
    half: ID3D12Resource,
    results: [ID3D12Resource; 2],
    made_for: ([u32; 2], DXGI_FORMAT),
}

/// The game's picture that can be moved.
struct Ready {
    stamp: u32,
    /// The eye the game drew it for.
    drawn: usize,
    format: DXGI_FORMAT,
    consts: [Constants; 2],
    /// The game's textures its passes read, in the pixel shaders' state between lists.
    game: [ID3D12Resource; 2],
}

#[derive(Default)]
pub(crate) struct Tween {
    shaders: Option<Shaders>,
    coming: Option<Receiver<Result<Shaders, String>>>,
    dead: bool,
    textures: Option<Textures>,
    /// Which of `Textures::far` is the newest, and of which frame.
    newest: usize,
    far_of: Option<u32>,
    ready: Option<Ready>,
}

impl Tween {
    /// Gives the pictures' memory back (the card has finished with them: the caller's to know).
    pub(crate) fn rest(&mut self) {
        self.textures = None;
        self.far_of = None;
        self.ready = None;
    }

    /// Nothing to move until the next `prepare`.
    pub(crate) fn stale(&mut self) {
        self.ready = None;
    }

    /// The picture before the one that can be moved.
    pub(crate) fn before(&self) -> Option<ID3D12Resource> {
        self.ready.as_ref().map(|r| r.game[1].clone())
    }

    /// The frame that can be moved.
    pub(crate) fn has(&self, stamp: u32) -> bool {
        self.ready.as_ref().is_some_and(|r| r.stamp == stamp)
    }

    fn give_up(&mut self, why: &str) {
        self.dead = true;
        self.ready = None;
        log!("between_pictures: off for this run: {why}");
    }

    /// Whether the shaders are there; asks for them the first time (on a thread of their own).
    unsafe fn made(&mut self, device: &ID3D12Device) -> Result<bool, String> {
        if self.shaders.is_some() {
            return Ok(true);
        }
        let Some(coming) = self.coming.as_ref() else {
            let (send, coming) = std::sync::mpsc::channel();
            let device = device.clone();
            std::thread::Builder::new()
                .name("vivr_host between".into())
                .spawn(move || {
                    crate::guarded("between_pictures", || {
                        let start = std::time::Instant::now();
                        // SAFETY: plain calls on a live device, which any thread may use.
                        let made = unsafe { Shaders::new(&device) };
                        if made.is_ok() {
                            log!(
                                "between_pictures: ready in {} ms",
                                start.elapsed().as_millis()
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
        self.shaders = Some(made?);
        Ok(true)
    }

    /// (Tests: the shaders at once.)
    #[cfg(test)]
    pub(crate) unsafe fn now(device: &ID3D12Device) -> Tween {
        Tween {
            shaders: Some(Shaders::new(device).expect("the shaders")),
            ..Default::default()
        }
    }

    /// After the other eye was made for `frame` (`own`), in the same list: how everything in both
    /// eyes' pictures moved. `other`: the frame before; `turn`: `turn_of` the two. Whether the
    /// frame can be moved.
    pub(crate) unsafe fn prepare(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        own: &OtherEye,
        frame: &Frame,
        other: Option<&Frame>,
        turn: [f32; 9],
    ) -> bool {
        if self.dead {
            return false;
        }
        if let (Some(ready), Some(shaders)) = (self.ready.as_mut(), self.shaders.as_ref()) {
            if frame.stamp != 0 && ready.stamp == frame.stamp {
                // (The same frame of the game, presented again: in another texture.)
                if ready.game[0] != frame.tex {
                    shaders.color(device, ready.drawn, &frame.tex, ready.format);
                    ready.game[0] = frame.tex.clone();
                }
                return true;
            }
        }
        self.ready = None;
        match self.made(device) {
            Ok(true) => {}
            Ok(false) => return false,
            Err(why) => {
                self.give_up(&why);
                return false;
            }
        }
        let (Some((of, left)), Some(other)) = (own.left(), other) else {
            return false;
        };
        if !of.leads || of.stamp != frame.stamp || other.stamp != frame.stamp.wrapping_sub(1) {
            return false;
        }
        let made_for = (of.size, of.format);
        if self
            .textures
            .as_ref()
            .is_none_or(|t| t.made_for != made_for)
        {
            self.rest();
            match Textures::new(device, of.size, of.format) {
                Ok(t) => self.textures = Some(t),
                Err(why) => {
                    self.give_up(&why);
                    return false;
                }
            }
            log!(
                "between_pictures: pictures of {}x{} (format {})",
                of.size[0],
                of.size[1],
                of.format.0
            );
        }
        let (Some(t), Some(shaders)) = (self.textures.as_ref(), self.shaders.as_ref()) else {
            return false;
        };
        let follows = self.far_of == Some(other.stamp);
        let newest = 1 - self.newest;
        let show = crate::config::get().stereo_show_depth
            || (cfg!(test) && std::env::var_os("VIVR_SHOW").is_some());
        let mut rows = [0f32; 12];
        for (i, v) in turn.into_iter().enumerate() {
            rows[i / 3 * 4 + i % 3] = v;
        }
        let consts: [Constants; 2] = std::array::from_fn(|eye| {
            let made = eye != of.drawn;
            let mut c = Constants {
                size: of.size,
                bar: of.bar,
                full: of.full,
                old_bar: of.bar,
                old_full: of.full,
                shift: of.shift,
                flags: if show { SHOW } else { 0 },
                part: 0.0,
                near_plane: of.cam.near,
                extent: of.extent,
                turn: rows,
                kept_camera: [0.0; 12],
            };
            // (Our own pictures have no bars.)
            let ours = (0.0, of.size[0] as f32);
            if made {
                (c.bar, c.full) = ours;
                c.flags |= MADE_EYE;
            } else {
                (c.old_bar, c.old_full) = ours;
            }
            if follows && (made || of.before) {
                c.flags |= HAS_BEFORE;
            }
            let side = if made { of.side } else { 0.0 };
            let kept = left.kept[eye].1.and_then(|then| {
                crate::afw::between(&of.cam, side, &then, of.aspect, of.size[0] as f32)
            });
            if let Some(p) = kept {
                c.kept_camera.copy_from_slice(&p[..12]);
                c.flags |= HAS_KEPT;
            }
            c
        });
        for eye in 0..2 {
            let made = eye != of.drawn;
            let (color, old_color) = if made {
                (left.made, &other.tex)
            } else {
                (&frame.tex, left.before)
            };
            let read: [(&ID3D12Resource, DXGI_FORMAT); READ] = [
                (left.guide, DXGI_FORMAT_R32_FLOAT),
                (left.way, DXGI_FORMAT_R16G16_FLOAT),
                (left.shaped, DXGI_FORMAT_R32_FLOAT),
                (left.landed, DXGI_FORMAT_R32_UINT),
                (&t.far[1 - eye][1 - newest], FAR),
                (&t.far[eye][newest], FAR),
                (&t.moves[eye], MOVES),
                (&t.splat, SPLAT),
                (&t.half, MOVES),
                (color, of.format),
                (old_color, of.format),
                (&t.far[eye][1 - newest], FAR),
                (left.kept[eye].0, KEPT),
            ];
            let written: [(&ID3D12Resource, DXGI_FORMAT); WRITTEN] = [
                (&t.far[eye][newest], FAR),
                (&t.moves[eye], MOVES),
                (&t.splat, SPLAT),
                (&t.half, MOVES),
                (&t.results[eye], of.format),
            ];
            shaders.table(device, eye, &read, &written);
        }
        shaders.begin(list);
        for (eye, c) in consts.iter().enumerate() {
            let to = [&t.far[eye][newest], &t.moves[eye]];
            shaders.eye(list, eye, c);
            list.ResourceBarrier(&to.map(|r| transition(r, READABLE, WRITE)));
            shaders.go(list, 0, of.size, 8);
            list.ResourceBarrier(&to.map(|r| transition(r, WRITE, READABLE)));
        }
        self.newest = newest;
        self.far_of = Some(frame.stamp);
        self.ready = Some(Ready {
            stamp: frame.stamp,
            drawn: of.drawn,
            format: of.format,
            consts,
            game: [frame.tex.clone(), other.tex.clone()],
        });
        true
    }

    /// Both eyes' pictures at the moment `part` (`Clock::part`), into the list. `None`: nothing to
    /// move.
    pub(crate) unsafe fn record(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        part: f32,
    ) -> Option<[Warped; 2]> {
        let (ready, t, shaders) = (
            self.ready.as_ref()?,
            self.textures.as_ref()?,
            self.shaders.as_ref()?,
        );
        let (size, format) = t.made_for;
        let turn = |from, to| {
            list.ResourceBarrier(&[0, 1].map(|i| transition(&ready.game[i], from, to)));
        };
        turn(PIXEL, READABLE);
        shaders.begin(list);
        for eye in 0..2 {
            let mut c = ready.consts[eye];
            c.part = part;
            shaders.eye(list, eye, &c);
            let cells = [&t.splat, &t.half];
            list.ResourceBarrier(&cells.map(|r| transition(r, READABLE, WRITE)));
            shaders.go(list, 1, size, 16);
            list.ResourceBarrier(&[render::settled(&t.splat)]);
            shaders.go(list, 2, size, 16);
            list.ResourceBarrier(&cells.map(|r| transition(r, WRITE, READABLE)));
            list.ResourceBarrier(&[transition(&t.results[eye], READABLE, WRITE)]);
            shaders.go(list, 3, size, 8);
            list.ResourceBarrier(&[transition(&t.results[eye], WRITE, READABLE)]);
        }
        turn(READABLE, PIXEL);
        MOVED.fetch_add(1, Ordering::Relaxed);
        // (The caller cuts nothing off: the bars go back at both sides.)
        let drawn = ready.consts.iter().find(|c| c.flags & MADE_EYE == 0)?;
        Some([0, 1].map(|eye| Warped {
            tex: t.results[eye].clone(),
            format,
            bars: drawn.bar / drawn.full.max(1.0),
            raw: None,
            checked: true,
        }))
    }
}

impl Shaders {
    unsafe fn new(device: &ID3D12Device) -> Result<Shaders, String> {
        let root = compute_root(device, READ, WRITTEN, CONSTANTS)?;
        let pass = |i: usize| {
            let code = render::compile(SHADER, PASSES[i], s!("cs_5_0"))?;
            compute_pass(device, &root, &code)
        };
        let passes = [pass(0)?, pass(1)?, pass(2)?, pass(3)?];
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: (2 * TABLE) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
            .map_err(|e| format!("CreateDescriptorHeap (between_pictures): {e}"))?;
        let increment = device
            .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        Ok(Shaders {
            root,
            passes,
            heap,
            increment,
        })
    }

    /// One eye's views.
    unsafe fn table(
        &self,
        device: &ID3D12Device,
        eye: usize,
        read: &[(&ID3D12Resource, DXGI_FORMAT); READ],
        written: &[(&ID3D12Resource, DXGI_FORMAT); WRITTEN],
    ) {
        let cpu = self.heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: cpu + (eye * TABLE + i) * self.increment,
        };
        for (i, (tex, format)) in read.iter().enumerate() {
            device.CreateShaderResourceView(*tex, Some(&render::srv_desc(*format)), at(i));
        }
        for (i, (tex, format)) in written.iter().enumerate() {
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: *format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            device.CreateUnorderedAccessView(*tex, None, Some(&view), at(READ + i));
        }
    }

    /// Another texture for one eye's newest picture.
    unsafe fn color(
        &self,
        device: &ID3D12Device,
        eye: usize,
        tex: &ID3D12Resource,
        format: DXGI_FORMAT,
    ) {
        let at = D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.heap.GetCPUDescriptorHandleForHeapStart().ptr
                + (eye * TABLE + COLOR) * self.increment,
        };
        device.CreateShaderResourceView(tex, Some(&render::srv_desc(format)), at);
    }

    unsafe fn begin(&self, list: &ID3D12GraphicsCommandList) {
        list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
        list.SetComputeRootSignature(&self.root);
    }

    unsafe fn eye(&self, list: &ID3D12GraphicsCommandList, eye: usize, consts: &Constants) {
        let gpu = self.heap.GetGPUDescriptorHandleForHeapStart().ptr;
        list.SetComputeRootDescriptorTable(
            0,
            D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: gpu + (eye * TABLE * self.increment) as u64,
            },
        );
        list.SetComputeRoot32BitConstants(1, CONSTANTS, std::ptr::from_ref(consts).cast(), 0);
    }

    /// `group`: how many of the picture's points a group takes to a side.
    unsafe fn go(&self, list: &ID3D12GraphicsCommandList, pass: usize, size: [u32; 2], group: u32) {
        list.SetPipelineState(&self.passes[pass]);
        list.Dispatch(size[0].div_ceil(group), size[1].div_ceil(group), 1);
    }
}

impl Textures {
    unsafe fn new(
        device: &ID3D12Device,
        size: [u32; 2],
        format: DXGI_FORMAT,
    ) -> Result<Textures, String> {
        let whole = |f| texture(device, size[0], size[1], f);
        let half = |f| texture(device, size[0].div_ceil(2), size[1].div_ceil(2), f);
        Ok(Textures {
            far: [[whole(FAR)?, whole(FAR)?], [whole(FAR)?, whole(FAR)?]],
            moves: [whole(MOVES)?, whole(MOVES)?],
            splat: half(SPLAT)?,
            half: half(MOVES)?,
            results: [whole(format)?, whole(format)?],
            made_for: (size, format),
        })
    }
}

#[cfg(test)]
#[path = "between_tests.rs"]
mod tests;
