use super::*;

/// A camera at `place` (world, Z up) turned `yaw` to the left and `pitch` up (radians).
pub(crate) fn camera(place: [f64; 3], yaw: f64, pitch: f64) -> Cam {
    let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    let (right, ahead, up) = (
        [cy, sy, 0.0],
        [-sy * cp, cy * cp, sp],
        [sy * sp, -cy * sp, cp],
    );
    let mut m = [0f32; 16];
    for (i, r) in [right, ahead, up, place].iter().enumerate() {
        for k in 0..3 {
            m[i * 4 + k] = r[k] as f32;
        }
    }
    m[15] = 1.0;
    let c = Cam {
        eye: 1,
        fov_deg: 99.0,
        near: 0.05,
        far: 10_000.0,
        pose_seq: 0,
        m,
        aspect: 1.2,
        shift: [0.0; 2],
    };
    assert!(c.sane());
    c
}

pub(crate) const SHAPE: f64 = 1.2;

pub(crate) fn axes(c: &Cam) -> ([[f64; 3]; 3], [f64; 3]) {
    let r = |i: usize| [0, 1, 2].map(|k| f64::from(c.m[i * 4 + k]));
    ([r(0), r(1), r(2)], r(3))
}

/// Where a point of the world is in the picture (0 to 1, down), and its depth there.
pub(crate) fn seen(c: &Cam, p: [f64; 3]) -> ([f64; 2], f64) {
    let (a, at) = axes(c);
    let v = a.map(|r| (0..3).map(|k| r[k] * (p[k] - at[k])).sum::<f64>());
    let t = (f64::from(c.fov_deg).to_radians() * 0.5).tan();
    let (n, f) = (f64::from(c.near), f64::from(c.far));
    (
        [
            (v[0] / v[1] / (t * SHAPE) - f64::from(c.shift[0])) * 0.5 + 0.5,
            0.5 - (v[2] / v[1] / t - f64::from(c.shift[1])) * 0.5,
        ],
        n * f / (f - n) / v[1] - n / (f - n),
    )
}

#[test]
fn the_way_to_this_eyes_last_picture() {
    // By turns: two frames back, with the motion of the one between.
    assert_eq!(way(Some(8), 10, Some(9)), Way::Join);
    // The same eye twice in a row: the game's motion as it is.
    assert_eq!(way(Some(9), 10, Some(9)), Way::Plain);
    // Never, long ago, or nothing kept of the one between.
    assert_eq!(way(None, 10, Some(9)), Way::Anew);
    assert_eq!(way(Some(5), 10, Some(9)), Way::Anew);
    assert_eq!(way(Some(8), 10, None), Way::Anew);
    assert_eq!(way(Some(8), 10, Some(8)), Way::Anew);
}

#[test]
fn gives_up_only_when_it_begins_anew_all_the_time() {
    let mut w = Watch::default();
    // One in ten: never.
    assert!((0..5000).all(|i| !w.note(i % 10 == 0)));
    let mut w = Watch::default();
    assert!((0..240).any(|i| w.note(i % 2 == 0)));
}

#[test]
fn each_eye_goes_through_the_whole_sequence() {
    // The largest stretch of the pixel's width with no offset in it.
    let gap = |offsets: &[[f32; 2]]| {
        let mut x: Vec<f32> = offsets.iter().map(|o| o[0]).collect();
        x.sort_by(f32::total_cmp);
        let round = x[0] + 1.0 - x[x.len() - 1];
        x.windows(2).map(|w| w[1] - w[0]).fold(round, f32::max)
    };
    let count = 32;
    let (mut last, mut second) = (0, false);
    let mut eyes = [Vec::new(), Vec::new()];
    let mut plain = [Vec::new(), Vec::new()];
    for frame in 0..2 * count {
        let index = frame % count;
        second ^= went_round(last, index, count);
        last = index;
        let shared = shared_index(index, count, second);
        assert!((0..count).contains(&shared));
        eyes[frame as usize % 2].push(r2(shared));
        plain[frame as usize % 2].push(r2(index));
    }
    for eye in 0..2 {
        assert!(gap(&plain[eye]) > 0.3, "{}", gap(&plain[eye]));
        assert!(gap(&eyes[eye]) < 0.15, "{}", gap(&eyes[eye]));
    }
    assert_eq!(eyes[0], eyes[1]);
}

#[test]
fn the_games_own_offsets() {
    // Seen in the game (DLSS is given them with the sign turned).
    for (i, x, y) in [
        (19, 0.34268, -0.17304),
        (20, 0.09755, 0.39680),
        (11, 0.30365, 0.26824),
        (4, 0.01951, 0.27936),
    ] {
        let o = r2(i);
        assert!(
            (o[0] - x).abs() < 2e-5 && (o[1] - y).abs() < 2e-5,
            "{i}: {o:?}"
        );
    }
}

#[test]
fn clip_space_of_one_camera_to_another() {
    let mut now = camera([100.0, 50.0, 1.7], 0.4, -0.1);
    let mut then = camera([99.7, 50.2, 1.68], 0.35, -0.06);
    // (0.5.107) Each off the middle by its own.
    (now.shift, then.shift) = ([-0.21, -0.19], [0.2, -0.1]);
    then.fov_deg = 80.0;
    let m = clip_to_clip(&now, &then, 1.0, 1).unwrap();
    for p in [[95.0, 60.0, 2.0], [99.0, 51.0, 1.5], [60.0, 900.0, 80.0]] {
        let (uv, d) = seen(&now, p);
        let c = [uv[0] * 2.0 - 1.0, 1.0 - uv[1] * 2.0, d, 1.0];
        let o: [f64; 4] =
            std::array::from_fn(|j| (0..4).map(|i| c[i] * f64::from(m[i * 4 + j])).sum());
        let (want, want_d) = seen(&then, p);
        assert!((o[0] / o[3] * 0.5 + 0.5 - want[0]).abs() < 1e-4, "{p:?}");
        assert!((0.5 - o[1] / o[3] * 0.5 - want[1]).abs() < 1e-4, "{p:?}");
        assert!((o[2] / o[3] - want_d).abs() < 1e-5, "{p:?}");
    }
    // Counted from the next tile: the same way. A jump: none.
    let mut tile = then;
    tile.m[12] += 32.0;
    tile.m[13] -= 64.0;
    let t = clip_to_clip(&now, &tile, 1.0, 1).unwrap();
    assert!(m.iter().zip(t).all(|(a, b)| (a - b).abs() < 1e-2));
    then.m[12] += 12.0;
    assert!(clip_to_clip(&now, &then, 1.0, 1).is_none());
    // As far in two frames: a fast plane.
    assert!(clip_to_clip(&now, &then, 1.0, 2).is_some());
}

/// The pass itself on a Direct3D 12 device (Windows' own software one will do): a wall and, half a
/// metre from the camera, a board that moves by itself, seen by turns from the left and the right
/// eye of a head that moves and turns. The motion must lead to where each point was in this eye's
/// own last picture, also beside the board, where the other eye did not see the wall.
#[cfg(windows)]
#[test]
fn the_joined_motion_leads_to_this_eyes_last_picture() {
    let _turn = crate::testcard::turn();
    use crate::render::tests::{download, run, upload};
    use windows::core::w;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    const W: usize = 480;
    const H: usize = 400;
    let head = |k: f64| [0.01 * k, 0.02 * k, 1.7];
    // Pictures 0 (left), 1 (right), 2 (left): 63 mm between the eyes.
    let cams: [Cam; 3] = std::array::from_fn(|k| {
        let k = k as f64;
        let side = if k == 1.0 { 0.0315 } else { -0.0315 };
        let h = head(k);
        let yaw = 0.01 * k;
        camera(
            [h[0] + side * yaw.cos(), h[1] + side * yaw.sin(), h[2]],
            yaw,
            -0.005 * k,
        )
    });
    // Where in the pixel each picture was drawn: all its points moved by this (pixels).
    const JITTER: [[f64; 2]; 3] = [[0.0, 0.0], [0.45, -0.4], [-0.45, 0.4]];
    let board = |k: usize| [0.01 * k as f64, 0.0, 0.006 * k as f64];
    // What the pixel of picture `k` sees: the point and whether it is of the board.
    let hit = |k: usize, x: usize, y: usize| -> ([f64; 3], bool) {
        let (a, at) = axes(&cams[k]);
        let t = (99f64.to_radians() * 0.5).tan();
        let u = ((x as f64 + 0.5 - JITTER[k][0]) / W as f64 * 2.0 - 1.0) * t * SHAPE;
        let v = (1.0 - (y as f64 + 0.5 - JITTER[k][1]) / H as f64 * 2.0) * t;
        let ray: [f64; 3] = std::array::from_fn(|i| a[0][i] * u + a[1][i] + a[2][i] * v);
        let on = |far: f64| {
            let s = (far - at[1]) / ray[1];
            [at[0] + ray[0] * s, far, at[2] + ray[2] * s]
        };
        let (near, by) = (on(0.55), board(k));
        if (near[0] - by[0]).abs() < 0.15 && (near[2] - 1.65 - by[2]).abs() < 0.12 {
            (near, true)
        } else {
            (on(9.0), false)
        }
    };
    // Where that point was in picture `then`, in pixels from where it is in `k`.
    let to = |k: usize, then: usize, (p, moves): ([f64; 3], bool)| -> [f64; 2] {
        let mut old = p;
        if moves {
            let (a, b) = (board(k), board(then));
            for i in 0..3 {
                old[i] += b[i] - a[i];
            }
        }
        let (x, y) = (seen(&cams[k], p).0, seen(&cams[then], old).0);
        [(y[0] - x[0]) * W as f64, (y[1] - x[1]) * H as f64]
    };
    // The game's motion in units of half a pixel and upside down, to see the scale is taken.
    let scale = [2.0f32, -2.0];
    let pictures: Vec<(Vec<u8>, Vec<u8>)> = (1..3)
        .map(|k| {
            let (mut depth, mut motion) = (Vec::new(), Vec::new());
            for y in 0..H {
                for x in 0..W {
                    let h = hit(k, x, y);
                    depth.extend_from_slice(&(seen(&cams[k], h.0).1 as f32).to_le_bytes());
                    let m = to(k, k - 1, h);
                    for i in 0..2 {
                        motion.extend_from_slice(&half(m[i] as f32 / scale[i]).to_le_bytes());
                    }
                }
            }
            (depth, motion)
        })
        .collect();

    let _turn = crate::render::tests::one_software_device();
    // SAFETY: Direct3D 12 calls on objects made here.
    let joined_with = |sign: f64| unsafe {
        LoadLibraryW(w!("d3d12.dll")).unwrap();
        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
            windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
        let warp: windows::Win32::Graphics::Dxgi::IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&warp, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        let device = device.unwrap();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        let mut gpu = Gpu::new(device.clone()).unwrap();
        assert!(gpu.ensure(W as u32, H as u32).unwrap());
        assert!(!gpu.ensure(W as u32, H as u32).unwrap());
        let mut joined = None;
        for (i, (depth, motion)) in pictures.iter().enumerate() {
            let tex = |format, data: &[u8]| {
                let t = upload(&device, &queue, W as u32, H as u32, format, data);
                run(&device, &queue, |list| {
                    list.ResourceBarrier(&[transition(
                        &t,
                        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    )]);
                });
                t
            };
            let depth = tex(DXGI_FORMAT_R32_FLOAT, depth);
            let motion = tex(DXGI_FORMAT_R16G16_FLOAT, motion);
            let consts = Constants {
                to_own: clip_to_clip(&cams[2], &cams[0], 1.0, 2).unwrap(),
                to_before: clip_to_clip(&cams[2], &cams[1], 1.0, 1).unwrap(),
                size: [W as u32, H as u32],
                scale,
                grid: [0, 1].map(|a| (sign * (JITTER[1][a] - JITTER[2][a])) as f32),
                join: i as u32,
                unused: 0,
            };
            run(&device, &queue, |list| {
                joined = Some(gpu.record(list, &depth, &motion, &consts).unwrap());
            });
        }
        download(&device, &queue, &joined.unwrap(), READABLE)
    };

    // Pixels more than half a pixel off, and what the scene has of what it is to test.
    let judge = |out: &[u8]| {
        let (mut wrong, mut hidden, mut board_pixels, mut worst) = (0, 0, 0, 0f64);
        for y in 0..H {
            for x in 0..W {
                let h = hit(2, x, y);
                let want = to(2, 0, h);
                let i = (y * W + x) * 4;
                let got: [f64; 2] = std::array::from_fn(|k| {
                    let b = [out[i + 2 * k], out[i + 2 * k + 1]];
                    f64::from(unhalf(u16::from_le_bytes(b)) * scale[k])
                });
                let off = (got[0] - want[0]).hypot(got[1] - want[1]);
                worst = worst.max(off);
                wrong += usize::from(off > 0.5);
                board_pixels += usize::from(h.1);
                // The wall where the board was in front of it for the other eye.
                let m = to(2, 1, h);
                let q: [f64; 2] = std::array::from_fn(|a| {
                    [x, y][a] as f64 + 0.5 + m[a] + JITTER[1][a] - JITTER[2][a]
                });
                if !h.1 && q[0] >= 0.0 && q[1] >= 0.0 && q[0] < W as f64 && q[1] < H as f64 {
                    hidden += usize::from(hit(1, q[0] as usize, q[1] as usize).1);
                }
            }
        }
        println!("{wrong} of {} pixels off by more than half a pixel (worst {worst:.2}); board {board_pixels}, wall hidden from the other eye {hidden}", W * H);
        // The scene does test what it says.
        assert!(board_pixels > 5000 && hidden > 500);
        (wrong, worst)
    };
    let (wrong, worst) = judge(&joined_with(1.0));
    let (_, turned) = judge(&joined_with(-1.0));
    assert!(wrong * 1000 <= W * H, "{wrong} pixels wrong, worst {worst}");
    // The offsets inside the pixel are taken the right way round: the other way the edges are off
    // (by a part of a pixel: 0.30 against 0.04 on Windows' software device).
    assert!(
        worst < 0.1 && worst * 2.0 < turned,
        "worst {worst}, the other way round {turned}"
    );
}

/// A 16-bit float (values the motion takes: no infinities).
pub(crate) fn half(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xFF) as i32 - 112;
    if e <= 0 {
        return sign;
    }
    // (Rounded: a carry goes on into the exponent, as it should.)
    sign | ((((e as u32) << 23 | (b & 0x7F_FFFF)) + 0x1000) >> 13) as u16
}

pub(crate) fn unhalf(h: u16) -> f32 {
    let (s, e, m) = (h >> 15, i32::from(h >> 10 & 31), f32::from(h & 1023));
    let v = if e == 0 {
        m * 2f32.powi(-24)
    } else {
        (1.0 + m / 1024.0) * 2f32.powi(e - 15)
    };
    if s == 1 {
        -v
    } else {
        v
    }
}

#[test]
fn half_floats_go_there_and_back() {
    for v in [0.0f32, 1.0, -0.37, 34.25, -511.5, 0.004] {
        assert!((unhalf(half(v)) - v).abs() <= v.abs() / 1024.0, "{v}");
    }
}
