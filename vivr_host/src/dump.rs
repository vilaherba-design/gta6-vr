//! A dump, for checking the stereo picture without a headset: one presented picture and the depth
//! it was drawn with, written to files.
//!
//! Asked for by making a file `viper_vr_host.dump` beside the log. Its text is the folder the
//! files go to (empty: the log's folder). The file is removed when it is seen. Written:
//! `estereo_color_<w>x<h>_f<format>.raw` (rows of 4-byte pixels), `estereo_depth_<w>x<h>.f32`
//! (rows of 32-bit floats), `estereo_motion_<w>x<h>.rg16f` (0.5.60: the motion DLSS was given,
//! rows of two 16-bit floats) and `estereo_info.txt`, with that frame's camera.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use crate::capture::transition;
use crate::depth::{self, Depth};
use crate::log;

/// Presents left in which a picture with depth is waited for (0: no dump asked for).
static ARMED: AtomicU32 = AtomicU32::new(0);
static OUT: Mutex<Option<PathBuf>> = Mutex::new(None);
/// A pair asked for (`viper_vr_host.dump2`: two pictures in a row, into subfolders a and b, for
/// alternate-eye stereo): pictures still to take after the one being taken (0: a single dump).
static PAIR_LEFT: AtomicU32 = AtomicU32::new(0);
/// Which picture of the pair is being taken (0: not a pair, 1 the first, 2 the second).
static PAIR_AT: AtomicU32 = AtomicU32::new(0);

const TRIES: u32 = 240;

pub(crate) fn armed() -> bool {
    ARMED.load(Ordering::Relaxed) > 0
}

/// Called at every present: looks for the file that asks for a dump now and then.
pub(crate) fn poll(presents: u64) {
    let left = ARMED.load(Ordering::Relaxed);
    if left > 0 {
        if left == 1 {
            depth::DUMP_WANTS.store(false, Ordering::Relaxed);
            log!("dump: no picture with depth came in {TRIES} presents: nothing written (is the upscaler DLSS, and stereo_hooks on?)");
        }
        ARMED.store(left - 1, Ordering::Relaxed);
        return;
    }
    if presents % 30 != 0 {
        return;
    }
    let single = crate::logger::dir().join("vivr_host.dump");
    let pair = crate::logger::dir().join("vivr_host.dump2");
    let (ask, is_pair) = if pair.is_file() {
        (pair, true)
    } else {
        (single, false)
    };
    let Ok(text) = std::fs::read_to_string(&ask) else {
        return;
    };
    let _ = std::fs::remove_file(&ask);
    PAIR_LEFT.store(u32::from(is_pair), Ordering::Relaxed);
    PAIR_AT.store(u32::from(is_pair), Ordering::Relaxed);
    let folder = text.trim().trim_start_matches('\u{feff}').trim_matches('"');
    let out = if folder.is_empty() {
        crate::logger::dir().to_path_buf()
    } else {
        PathBuf::from(folder)
    };
    log!("dump: asked for, into {}", out.display());
    *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
    depth::DUMP_WANTS.store(true, Ordering::Relaxed);
    ARMED.store(TRIES, Ordering::Relaxed);
}

pub(crate) struct Pending {
    color: ID3D12Resource,
    color_fp: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    color_format: i32,
    depth: ID3D12Resource,
    depth_fp: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    motion: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
    /// Lines on the frame the motion is of, for `estereo_info.txt`.
    of: String,
    used: (u32, u32),
    serial: u64,
    fov_deg: f32,
    aspect: f32,
    /// The eye the mod drew it for (0 none, 1 left, 2 right).
    eye: u8,
    /// In a pair: 1 the first (subfolder a), 2 the second (b); 0 not a pair.
    pair_at: u32,
}

unsafe fn readback(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> {
    let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0u64;
    device.GetCopyableFootprints(desc, 0, 1, 0, Some(&mut fp), None, None, Some(&mut total));
    if total == 0 {
        return None;
    }
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_READBACK,
        ..Default::default()
    };
    let buffer = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Alignment: 0,
        Width: total,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_NONE,
    };
    let mut res: Option<ID3D12Resource> = None;
    device
        .CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &buffer,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut res,
        )
        .ok()?;
    res.map(|r| (r, fp))
}

unsafe fn copy_out(
    list: &ID3D12GraphicsCommandList,
    from: &ID3D12Resource,
    to: &ID3D12Resource,
    fp: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) {
    // SAFETY: copies of the pointers without references of their own, never dropped; the
    // locations do not outlive the resources.
    let dst = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(std::mem::transmute_copy(to)),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: fp,
        },
    };
    let src = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(std::mem::transmute_copy(from)),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
}

/// Records the read-back of the back buffer (in the copy-source state here) and of its depth
/// into `list`. None: this picture has no depth (a later one is waited for).
pub(crate) unsafe fn record(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    back_desc: &D3D12_RESOURCE_DESC,
    depth: Option<&Depth>,
    (fov_deg, aspect): (f32, f32),
    eye: u8,
) -> Option<Pending> {
    let depth = depth?;
    let (color, color_fp) = readback(device, back_desc)?;
    let (depth_buf, depth_fp) = readback(device, &depth.tex.GetDesc())?;
    let motion = depth
        .motion
        .as_ref()
        .and_then(|m| readback(device, &m.GetDesc()));
    copy_out(list, back, &color, color_fp);
    let read = |tex: &ID3D12Resource, buf: &ID3D12Resource, fp| {
        let (shown, copied) = (
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        list.ResourceBarrier(&[transition(tex, shown, copied)]);
        copy_out(list, tex, buf, fp);
        list.ResourceBarrier(&[transition(tex, copied, shown)]);
    };
    read(&depth.tex, &depth_buf, depth_fp);
    if let (Some(tex), Some((buf, fp))) = (&depth.motion, &motion) {
        read(tex, buf, *fp);
    }
    let count = depth.frame.map_or(0, |f| f.count);
    let of = format!(
        "jitter = {:?}\nmv_scale = {:?}\ndepth_frame = {count}\ndepth_eye = {}\ndepth_camera = {:?}\n",
        depth.jitter,
        depth.mv_scale,
        depth.frame.map_or(0, |f| f.eye),
        crate::cam::lookup(count)
    );
    let pair_at = PAIR_AT.load(Ordering::Relaxed);
    if PAIR_LEFT.load(Ordering::Relaxed) > 0 {
        // The next picture is taken too.
        PAIR_LEFT.store(0, Ordering::Relaxed);
        PAIR_AT.store(2, Ordering::Relaxed);
        ARMED.store(TRIES, Ordering::Relaxed);
    } else {
        PAIR_AT.store(0, Ordering::Relaxed);
        ARMED.store(0, Ordering::Relaxed);
        depth::DUMP_WANTS.store(false, Ordering::Relaxed);
    }
    Some(Pending {
        color,
        color_fp,
        color_format: back_desc.Format.0,
        depth: depth_buf,
        depth_fp,
        motion,
        of,
        used: depth.used,
        serial: depth.serial,
        fov_deg,
        aspect,
        eye,
        pair_at,
    })
}

unsafe fn rows(
    buffer: &ID3D12Resource,
    fp: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    bytes_per_pixel: usize,
) -> Option<Vec<u8>> {
    let mut at: *mut c_void = std::ptr::null_mut();
    buffer.Map(0, None, Some(&mut at)).ok()?;
    if at.is_null() {
        return None;
    }
    let width = fp.Footprint.Width as usize * bytes_per_pixel;
    let mut out = Vec::with_capacity(width * fp.Footprint.Height as usize);
    for y in 0..fp.Footprint.Height as usize {
        let row = (at as *const u8).add(fp.Offset as usize + y * fp.Footprint.RowPitch as usize);
        out.extend_from_slice(std::slice::from_raw_parts(row, width));
    }
    buffer.Unmap(0, None);
    Some(out)
}

/// Writes the files once the card has made the copies (`fence` at `value`), from a thread of its
/// own.
pub(crate) fn finish(p: Pending, fence: ID3D12Fence, value: u64) {
    let out = OUT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| crate::logger::dir().to_path_buf());
    let out = match p.pair_at {
        1 => out.join("a"),
        2 => out.join("b"),
        _ => out,
    };
    let spawned = std::thread::Builder::new().name("vivr_host dump".into()).spawn(move || {
        crate::guarded("the dump", || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            // SAFETY: plain calls on live objects of ours.
            unsafe {
                while fence.GetCompletedValue() < value {
                    if std::time::Instant::now() > until {
                        log!("dump: the card did not make the copies in 5 s: nothing written");
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                // R16G16B16A16_FLOAT (HDR) has 8 bytes a pixel; the other back buffer formats 4.
                let color_bytes = if p.color_format == 10 { 8 } else { 4 };
                let (Some(color), Some(depth)) = (rows(&p.color, &p.color_fp, color_bytes), rows(&p.depth, &p.depth_fp, 4)) else {
                    log!("dump: the copies could not be read");
                    return;
                };
                let _ = std::fs::create_dir_all(&out);
                let (cw, ch) = (p.color_fp.Footprint.Width, p.color_fp.Footprint.Height);
                let (dw, dh) = (p.depth_fp.Footprint.Width, p.depth_fp.Footprint.Height);
                let color_name = format!("estereo_color_{cw}x{ch}_f{}.raw", p.color_format);
                let depth_name = format!("estereo_depth_{dw}x{dh}.f32");
                let motion = p.motion.as_ref().and_then(|(buffer, fp)| {
                    let (w, h) = (fp.Footprint.Width, fp.Footprint.Height);
                    Some((format!("estereo_motion_{w}x{h}.rg16f"), rows(buffer, fp, 4)?))
                });
                let mut info = format!(
                    "color = {color_name}\ncolor_width = {cw}\ncolor_height = {ch}\ncolor_format = {}\ndepth = {depth_name}\ndepth_width = {dw}\ndepth_height = {dh}\ndepth_used_width = {}\ndepth_used_height = {}\ndepth_serial = {}\nfov_deg = {}\naspect = {}\neye = {}\n",
                    p.color_format, p.used.0, p.used.1, p.serial, p.fov_deg, p.aspect, p.eye
                );
                info.push_str(&p.of);
                if let Some((name, _)) = &motion {
                    info.push_str(&format!("motion = {name}\n"));
                }
                let ok = std::fs::write(out.join(&color_name), &color).is_ok()
                    && motion.is_none_or(|(name, m)| std::fs::write(out.join(name), m).is_ok())
                    && std::fs::write(out.join(&depth_name), &depth).is_ok()
                    && std::fs::write(out.join("estereo_info.txt"), info).is_ok();
                if ok {
                    log!("dump: written to {} ({color_name}, {depth_name}, estereo_info.txt)", out.display());
                } else {
                    log!("dump: the files could not be written to {}", out.display());
                }
            }
        });
    });
    if let Err(e) = spawned {
        log!("dump: no thread for it: {e}");
    }
}
