//! (0.5.19) PureDark AFW: the eye the game did not draw this frame for gets a picture made from
//! this frame (its picture, depth, motion vectors and camera) by PureDark's plugin
//! (`PDAFWPlugin.dll`, UEVR nightly AFW v1.0 beta 6), as larp-vr does (github.com/egaliTechnology/
//! larp-vr, GPL-3.0: `cpp/pd.cpp` is their bridge, `crates/larp-gpu/src/vr/pd.rs` how they call
//! it). With pure alternate eyes each eye then sees every game frame, not every second one.
//!
//! The plugin is not ours to ship: the player puts it in `mods\` (or beside the game). Only the
//! file with the pinned SHA-256 is loaded (`pd.cpp`). It has no teardown or resize: after a
//! change of the game's resolution the game must be restarted for it.
//!
//! Runs on the headset thread only, recording into the renderer's list; the caller makes sure
//! the card has finished the last list this was recorded into (the plugin and the bridge reuse
//! their textures and descriptors every frame).

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::capture::{transition, Frame};
use crate::log;

#[cfg(windows)]
extern "C" {
    fn vivr_pd_warp(
        device: *mut c_void,
        queue: *mut c_void,
        list: *mut c_void,
        color: *mut c_void,
        depth: *mut c_void,
        motion: *mut c_void,
        rw: u32,
        rh: u32,
        matrix: *const f32,
        fov: f32,
        near: f32,
        far: f32,
        baseline: f32,
        sx: f32,
        sy: f32,
        eye: i32,
        seq: u64,
        out: *mut *mut c_void,
        jx: f32,
        jy: f32,
        jittered: i32,
        prior: *mut c_void,
        prior_depth: *mut c_void,
        cutoff: f32,
        old_x: f32,
        old_y: f32,
        aspect: f32,
        refl: *const f32,
    ) -> i32;
    fn vivr_pd_raw() -> *mut c_void;
}

/// Counters for the log (`stats` line).
pub(crate) static MADE: AtomicU64 = AtomicU64::new(0);
pub(crate) static REUSED: AtomicU64 = AtomicU64::new(0);
pub(crate) static REFUSED: AtomicU64 = AtomicU64::new(0);
/// The last status the plugin gave (for the log when it changes): 1 first, 2 same frame again,
/// 3 continuous; below 0 an error (pd.cpp: -1 no DLL or wrong hash, -2 entry points, -3/-4/-10
/// start, -5 colour format, -6 camera, -7 size changed (restart), -8/-9 the plugin failed,
/// -11 render size, -12 depth format, -13 motion format).
static LAST: AtomicI32 = AtomicI32::new(i32::MIN);

/// What the plugin made: the other eye's picture (the plugin's texture, in the
/// all-shader-resource state, `crop` wide), and the part of the game's picture it covers.
pub(crate) struct Warped {
    pub tex: ID3D12Resource,
    pub format: DXGI_FORMAT,
    /// The picture's black bar at each side left out, in widths of the game's picture.
    pub bars: f32,
    /// (0.5.20) The plugin's output before its gaps were filled (alpha 0 where the frame's camera
    /// saw nothing: the band at the side, behind near things); same size and format.
    pub raw: Option<ID3D12Resource>,
    /// (0.5.24) The gaps were filled from the eye's own last picture where its depth agreed
    /// (pd_prepare.inl): the draw shows `tex` as it is.
    pub checked: bool,
}

/// (0.5.24) What pd_prepare.inl needs to find a point of the made eye's picture in that eye's own
/// last one (as larp-vr's pd.rs): rows right, up, back of the old camera in the new one's axes
/// with the way between them, the picture's half size at 1 m, the shift, the near plane, and the
/// reflections' fix (0: off). `now`: the frame's camera, `side`: the way to the other eye along
/// its right (m), `old`: the other eye's camera. None: too far apart (a jump).
fn between(
    now: &crate::cam::Cam,
    side: f32,
    old: &crate::cam::Cam,
    aspect: f32,
    width: f32,
) -> Option<[f32; 17]> {
    let (a, b) = (now.view_to_world(), old.view_to_world());
    let row = |m: &[f32; 16], i: usize| [m[i * 4], m[i * 4 + 1], m[i * 4 + 2]];
    let dot = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (right, at, was) = (row(&a, 0), row(&a, 3), row(&b, 3));
    let way: [f32; 3] = std::array::from_fn(|i| at[i] + side * right[i] - was[i]);
    if dot(way, way) >= 25.0
        || dot(row(&a, 2), row(&b, 2)) <= 0.9
        || (now.fov_deg - old.fov_deg).abs() > 0.1
        || (now.aspect - old.aspect).abs() > 0.001
    {
        return None;
    }
    let half = (now.fov_deg.to_radians() * 0.5).tan();
    let mut p = [0f32; 17];
    for i in 0..3 {
        for j in 0..3 {
            p[4 * i + j] = dot(row(&a, j), row(&b, i));
        }
        p[4 * i + 3] = dot(way, row(&b, i));
    }
    p[12] = half * aspect;
    p[13] = half;
    // (In pixels to a side: by the width, a view narrower than its picture has them closer.)
    p[14] = -side * width / (2.0 * half * aspect * now.near);
    p[15] = now.near;
    Some(p)
}

/// The game's picture without its side bars, in a texture of ours (the plugin reads it in a
/// compute pass, and wants the colour to cover what the depth covers).
pub(crate) struct Afw {
    /// (0: the frame's, 1: the made eye's own last picture, 0.5.24.)
    crop: [Option<(ID3D12Resource, u32, u32, DXGI_FORMAT)>; 2],
    /// The plugin said it cannot work in this run (below 0, and not a frame-only refusal).
    dead: bool,
}

/// Why a frame was not given to the plugin (once in the log each).
fn refuse(why: &str) -> Option<Warped> {
    REFUSED.fetch_add(1, Ordering::Relaxed);
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    if let Ok(mut said) = SAID.lock() {
        if !said.iter().any(|s| s == why) && said.len() < 32 {
            said.push(why.to_string());
            log!("puredark: a frame not warped: {why}");
        }
    }
    None
}

/// The format the plugin works in for a picture of `format` (pd.cpp takes these three).
fn plugin_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        DXGI_FORMAT_R10G10B10A2_UNORM | DXGI_FORMAT_R10G10B10A2_TYPELESS => {
            Some(DXGI_FORMAT_R10G10B10A2_UNORM)
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R16G16B16A16_TYPELESS => {
            Some(DXGI_FORMAT_R16G16B16A16_FLOAT)
        }
        _ => None,
    }
}

impl Afw {
    pub(crate) fn new() -> Afw {
        Afw {
            crop: [None, None],
            dead: false,
        }
    }

    unsafe fn ensure_crop(
        &mut self,
        which: usize,
        device: &ID3D12Device,
        w: u32,
        h: u32,
        format: DXGI_FORMAT,
    ) -> Option<ID3D12Resource> {
        if let Some((t, cw, ch, f)) = &self.crop[which] {
            if (*cw, *ch, *f) == (w, h, format) {
                return Some(t.clone());
            }
        }
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: u64::from(w),
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        };
        let mut tex: Option<ID3D12Resource> = None;
        if let Err(e) = device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
            None,
            &mut tex,
        ) {
            log!("puredark: no texture for the picture ({w}x{h}): {e}");
            return None;
        }
        // An old one may still be read by a list on the card: kept (a size change is rare).
        if let Some(old) = self.crop[which].take() {
            std::mem::forget(old);
        }
        let tex = tex?;
        self.crop[which] = Some((tex.clone(), w, h, format));
        Some(tex)
    }

    /// Records, into `list` (open, on the headset thread's queue `queue`), the other eye's picture
    /// for `frame`. None: not made (the caller shows what it showed before PureDark).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn record(
        &mut self,
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        list: &ID3D12GraphicsCommandList,
        frame: &Frame,
        other: Option<&Frame>,
        bars: f32,
        baseline: f32,
    ) -> Option<Warped> {
        if self.dead {
            return None;
        }
        let Some(eye) = crate::render::drawn_for(frame.eye) else {
            return refuse("the frame was drawn for no eye");
        };
        let Some(depth) = frame.depth.as_ref() else {
            return refuse("no depth with the frame");
        };
        let Some(motion) = depth.motion.as_ref() else {
            return refuse("no motion vectors with the depth (DLSS gave none)");
        };
        let Some(cam) = frame.cam.filter(|c| c.sane()) else {
            return refuse(
                "no camera for the frame (vivr 0.9.143 or later writes it into Local\\VivrCam1)",
            );
        };
        if cam.eye != u32::from(frame.eye) {
            return refuse("the camera's eye is not the frame's");
        }
        if !(0.03..0.2).contains(&baseline) {
            return refuse("no eye distance (IPD) yet");
        }
        let Some(format) = plugin_format(frame.format) else {
            return refuse("the game's picture has a format the plugin does not take");
        };
        // The game's picture without its side bars (what the depth covers).
        let bar_px = ((frame.width as f32) * bars.clamp(0.0, 0.2)).round() as u32;
        let cw = frame.width.saturating_sub(2 * bar_px);
        if cw < 64 || frame.height < 64 {
            return refuse("the picture is too small");
        }
        let crop = self.ensure_crop(0, device, cw, frame.height, format)?;
        let copy = |from: &ID3D12Resource, to: &ID3D12Resource| {
            list.ResourceBarrier(&[
                transition(
                    from,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                ),
                transition(
                    to,
                    D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
            ]);
            let place = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(r),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let area = D3D12_BOX {
                left: bar_px,
                top: 0,
                front: 0,
                right: bar_px + cw,
                bottom: frame.height,
                back: 1,
            };
            list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), Some(&area));
            list.ResourceBarrier(&[
                transition(
                    from,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                ),
                transition(
                    to,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                ),
            ]);
        };
        copy(&frame.tex, &crop);
        let (rw, rh) = depth.used;
        // (0.5.51) The view's own shape when it was drawn narrower than the picture (`square_view`).
        let aspect = crate::capture::view_aspect(cam.aspect, rw, rh);
        // (0.5.24) The made eye's own last real picture, its depth and its camera, for the gaps.
        let old = other.and_then(|o| {
            let (od, ocam) = (o.depth.as_ref()?, o.cam.filter(|c| c.sane())?);
            let same = crate::render::drawn_for(o.eye) == Some(1 - eye)
                && ocam.eye == u32::from(o.eye)
                && (o.width, o.height, o.format) == (frame.width, frame.height, frame.format)
                && od.used == depth.used
                && od.tex.as_raw() != depth.tex.as_raw()
                && od.tex.GetDesc().Format == depth.tex.GetDesc().Format;
            let side = if eye == 0 { baseline } else { -baseline };
            let params = same
                .then(|| between(&cam, side, &ocam, aspect, cw as f32))
                .flatten()?;
            Some((o.tex.clone(), od.tex.clone(), od.jitter, params))
        });
        // Settings: the near things from the eye's own last picture; and, for checks, those things in red.
        let cfg = crate::config::get();
        // (0.5.25) 0.25: in a vehicle (the mod does not say "on foot"). What is near there is the cabin, that goes with the head's place:
        // the eye's own old picture is right for it, and is kept as it is.
        let seated =
            !crate::shm::game_state().is_some_and(|g| g.flags & crate::shm::GAME_ON_FOOT != 0);
        // (0.5.30) On foot with a hand moving fast: the near things from the fresh frame too (0.4: the
        // holes beside them are filled with what is next to them, mirrored; 0.43, 0.5.43: and what
        // the plugin tears of them is put back from the frame).
        let fast = cfg.puredark_fast_hand && !seated && crate::fist::hand_fast();
        let check = if cfg.stereo_show_depth {
            3.0
        } else if seated {
            0.25
        } else if fast {
            if cfg.puredark_near_fix {
                0.43
            } else {
                0.4
            }
        } else {
            0.0
        };
        let near_m = if fast { 0.0 } else { cfg.puredark_near };
        let old = old.map(|(t, d, j, mut p)| {
            p[16] = check;
            (t, d, j, p)
        });
        let old = match old {
            Some((tex, d, j, p)) => {
                self.ensure_crop(1, device, cw, frame.height, format)
                    .map(|c| {
                        copy(&tex, &c);
                        (c, d, j, p)
                    })
            }
            None => None,
        };
        if let Some((_, d, _, _)) = &old {
            list.ResourceBarrier(&[transition(
                d,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
            )]);
        }
        let none = || std::ptr::null_mut();
        list.ResourceBarrier(&[
            // The plugin's preparing pass reads the depth and the vectors in a compute shader.
            transition(
                &depth.tex,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
            ),
            transition(
                motion,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
            ),
        ]);
        let matrix = cam.view_to_world();
        let mut out: *mut c_void = std::ptr::null_mut();
        #[cfg(windows)]
        let status = vivr_pd_warp(
            device.as_raw(),
            queue.as_raw(),
            list.as_raw(),
            crop.as_raw(),
            depth.tex.as_raw(),
            motion.as_raw(),
            rw,
            rh,
            matrix.as_ptr(),
            cam.fov_deg.to_radians(),
            cam.near,
            cam.far,
            baseline,
            depth.mv_scale[0],
            depth.mv_scale[1],
            eye as i32,
            // The game's frame count: consecutive frames (one per eye, in turn) warp together.
            u64::from(frame.stamp),
            &mut out,
            depth.jitter[0].clamp(-1.0, 1.0),
            depth.jitter[1].clamp(-1.0, 1.0),
            0,
            old.as_ref().map_or_else(none, |o| o.0.as_raw()),
            old.as_ref().map_or_else(none, |o| o.1.as_raw()),
            if old.is_some() && near_m > 0.0 {
                cam.near / near_m
            } else {
                0.0
            },
            old.as_ref().map_or(0.0, |o| o.2[0].clamp(-1.0, 1.0)),
            old.as_ref().map_or(0.0, |o| o.2[1].clamp(-1.0, 1.0)),
            aspect,
            old.as_ref().map_or(std::ptr::null(), |o| o.3.as_ptr()),
        );
        #[cfg(not(windows))]
        let status = {
            let _ = (queue, rw, rh, &matrix, eye, &mut out);
            -1
        };
        list.ResourceBarrier(&[
            transition(
                &depth.tex,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            ),
            transition(
                motion,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            ),
        ]);
        if let Some((_, d, _, _)) = &old {
            list.ResourceBarrier(&[transition(
                d,
                D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            )]);
        }
        if LAST.swap(status.min(1), Ordering::Relaxed) != status.min(1) {
            let d = depth.tex.GetDesc();
            let m = motion.GetDesc();
            log!(
                "puredark: status {status} ({}); picture {cw}x{} format {} (bars {bar_px}px), depth {}x{} of {}x{}, motion {}x{}, scale {:?}, jitter {:?}, fov {:.1}, near {:.3}, far {:.0}, baseline {:.1} mm",
                match status {
                    1..=3 => "the other eye is made from each frame",
                    -1 => "PDAFWPlugin.dll not found next to vivr_host.dll or the game, or not the UEVR AFW beta 6 file",
                    -7 => "the picture's size changed: restart the game",
                    s if s < 0 => "the plugin cannot work: the other eye keeps its own last picture",
                    _ => "?",
                },
                frame.height,
                format.0,
                rw,
                rh,
                d.Width,
                d.Height,
                m.Width,
                m.Height,
                depth.mv_scale,
                depth.jitter,
                cam.fov_deg,
                cam.near,
                cam.far,
                baseline * 1000.0
            );
        }
        if status <= 0 || out.is_null() {
            // Errors other than a refused frame (-6 camera, -11 size) end PureDark for the run.
            if !matches!(status, -6 | -11) {
                self.dead = true;
            }
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        if status == 2 {
            REUSED.fetch_add(1, Ordering::Relaxed);
        } else {
            MADE.fetch_add(1, Ordering::Relaxed);
        }
        // The plugin owns the texture and keeps it; a reference of ours for the draw.
        let tex = ID3D12Resource::from_raw_borrowed(&out)?.clone();
        #[cfg(windows)]
        let raw_ptr = vivr_pd_raw();
        #[cfg(not(windows))]
        let raw_ptr: *mut c_void = std::ptr::null_mut();
        let raw = ID3D12Resource::from_raw_borrowed(&raw_ptr)
            .cloned()
            .filter(|r| {
                let (a, b) = (r.GetDesc(), tex.GetDesc());
                a.Width == b.Width && a.Height == b.Height && a.Format == b.Format
            });
        let width_part = cw as f32 / frame.width.max(1) as f32;
        Some(Warped {
            tex,
            format,
            bars: (1.0 - width_part) * 0.5,
            raw,
            checked: old.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(eye: u32, x: f32) -> crate::cam::Cam {
        // Looking along +Y, Z up, right is +X.
        crate::cam::Cam {
            eye,
            fov_deg: 90.0,
            near: 0.05,
            far: 1000.0,
            pose_seq: 0,
            m: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, 0.0, 0.0, 1.0,
            ],
            aspect: 0.0,
        }
    }

    #[test]
    fn a_still_head_finds_the_same_place() {
        // The left eye's frame, the right eye's old one 64 mm to its right: nothing moved.
        let p = between(&cam(1, 0.0), 0.064, &cam(2, 0.064), 1.5, 1500.0).unwrap();
        for (i, want) in [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .enumerate()
        {
            assert!((p[i] - want).abs() < 1e-5, "{i}: {}", p[i]);
        }
        assert!((p[12] - 1.5).abs() < 1e-5 && (p[13] - 1.0).abs() < 1e-5);
        // At the near plane (5 cm) 64 mm are 1.28 of the half height: 640 of 500 pixels.
        assert!((p[14] + 640.0).abs() < 1e-2, "{}", p[14]);
        // The same picture with a view half as wide: twice the pixels.
        let p = between(&cam(1, 0.0), 0.064, &cam(2, 0.064), 0.75, 1500.0).unwrap();
        assert!((p[14] + 1280.0).abs() < 1e-2, "{}", p[14]);
    }

    #[test]
    fn a_step_to_the_right_moves_the_point_and_a_jump_is_refused() {
        // The head went 10 cm right: from the old camera the point is 10 cm more to the right.
        let p = between(&cam(1, 0.1), 0.064, &cam(2, 0.064), 1.5, 1500.0).unwrap();
        assert!((p[3] - 0.1).abs() < 1e-5);
        assert!(between(&cam(1, 9.0), 0.064, &cam(2, 0.064), 1.5, 1500.0).is_none());
        // The view's shape changed between the two: the old picture is of no use.
        let narrow = crate::cam::Cam {
            aspect: 1.08,
            ..cam(2, 0.064)
        };
        assert!(between(&cam(1, 0.0), 0.064, &narrow, 1.5, 1500.0).is_none());
    }
}
