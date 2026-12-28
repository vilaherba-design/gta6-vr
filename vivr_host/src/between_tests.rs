use super::*;

#[test]
fn the_constants_are_laid_out_as_in_the_shader() {
    assert_eq!(std::mem::offset_of!(Constants, old_bar), 16);
    assert_eq!(std::mem::offset_of!(Constants, part), 32);
    assert_eq!(std::mem::offset_of!(Constants, turn), 48);
    assert_eq!(std::mem::offset_of!(Constants, kept_camera), 96);
    assert_eq!(size_of::<Constants>(), 144);
}

/// 40 pictures a second for a headset at 90: the moments shown go on evenly.
#[test]
fn the_clock_shows_each_moment_once() {
    const MS: i64 = 1_000_000;
    let mut clock = Clock::default();
    assert_eq!(clock.part(Way::Ahead, 0), None);
    for i in 0..40 {
        clock.came(i * 25 * MS, 10_000_000);
    }
    let last = 39 * 25 * MS;
    let near = |a: Option<f32>, b: f32| (a.unwrap() - b).abs() < 1e-3;
    assert!(near(clock.part(Way::Ahead, last), 0.0));
    assert!(near(clock.part(Way::Between, last), 0.6));
    assert!(near(clock.wants(Way::Ahead, last + 10 * MS, 2), -0.4));
    clock.showed(-0.4);
    // (The same moment again is not worth it; after a second one there are no more.)
    assert_eq!(clock.wants(Way::Ahead, last + 11 * MS, 2), None);
    assert!(near(clock.wants(Way::Ahead, last + 20 * MS, 2), -0.8));
    clock.showed(-0.8);
    assert_eq!(clock.wants(Way::Ahead, last + 25 * MS, 2), None);
    // A game that stops: never more than a frame ahead, and at the real picture for the other way.
    assert!(near(clock.part(Way::Ahead, last + 900 * MS), -1.0));
    assert!(near(clock.part(Way::Between, last + 900 * MS), 0.0));
    // The stop is not taken for the pace.
    clock.came(last + 900 * MS, 10_000_000);
    assert!(near(clock.part(Way::Ahead, last + 910 * MS), -0.4));
    assert_eq!(clock.part(Way::Off, last + 910 * MS), None);
}

#[test]
fn the_head_then_is_seen_from_the_head_now() {
    let yaw = |a: f32| [0.0, (a / 2.0).sin(), 0.0, (a / 2.0).cos()];
    let pose = |a: f32, x: f32| Pose {
        q: yaw(a),
        p: [x, 0.0, 0.0],
    };
    // Turned 0.1 to the left since: what is ahead now was to the left then (x to the right,
    // ahead is -z).
    let t = turn_of(pose(0.1, 0.0), pose(0.0, 0.0));
    let ahead = [0.0, 0.0, -1.0f32];
    let then: [f32; 3] = std::array::from_fn(|i| (0..3).map(|j| t[i * 3 + j] * ahead[j]).sum());
    assert!((then[0] + 0.1f32.sin()).abs() < 1e-6 && (then[2] + 0.1f32.cos()).abs() < 1e-6);
    let m = moved(pose(0.1, 1.0), pose(0.0, 0.9), -0.5);
    assert!((m.p[0] - 1.05).abs() < 1e-6 && m.q == yaw(0.1));
}

/// The passes on a Direct3D 12 device (Windows' own software one will do): a wall, somebody who
/// walks by and a board close to the eyes (a hand), all moving, before a head that moves and turns.
/// Each eye's picture at another moment is held against what it really shows then.
#[cfg(windows)]
#[test]
fn a_moved_picture_shows_what_is_there_then() {
    use crate::cam::Cam;
    use crate::depth::Depth;
    use crate::eyedlss::tests::{axes, camera, half, seen, SHAPE};
    use crate::render::tests::{download, run, upload};
    use windows::core::w;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    const W: usize = 480;
    const H: usize = 420;
    const RW: usize = 320;
    const RH: usize = 280;
    const IPD: f64 = 0.063;
    let jitter = |k: i32| [[0.31, -0.22], [-0.37, 0.18]][(k & 1) as usize];

    // The eye at the moment `t`, turned as the head was at `turned`.
    let eye_at = |t: f64, turned: f64, eye: u32| -> Cam {
        let side = if eye == 1 { -IPD / 2.0 } else { IPD / 2.0 };
        let yaw = 0.02 * turned;
        let place = [0.01 * t + side * yaw.cos(), side * yaw.sin(), 1.7];
        let mut c = camera(place, yaw, -0.01 * turned);
        c.eye = eye;
        c
    };
    // Boards: how far, half as wide, half as high, and where the middle is at a moment.
    type Board = (f64, f64, f64, [f64; 2], [f64; 2]);
    let boards: [Board; 3] = [
        (0.42, 0.10, 0.12, [0.0, 1.66], [0.05, 0.02]),
        (2.50, 0.30, 0.90, [0.7, 1.40], [-0.06, 0.0]),
        (0.50, 0.08, 0.15, [-0.38, 1.70], [0.0, 0.0]),
    ];
    let tan = (99f64.to_radians() * 0.5).tan();
    // What is seen at a place of the picture (0 to 1): the point, and which board's (3: the wall's).
    let hit = |t: f64, c: &Cam, at: [f64; 2]| -> ([f64; 3], usize) {
        let (a, o) = axes(c);
        let (u, v) = ((at[0] * 2.0 - 1.0) * tan * SHAPE, (1.0 - at[1] * 2.0) * tan);
        let ray: [f64; 3] = std::array::from_fn(|i| a[0][i] * u + a[1][i] + a[2][i] * v);
        let on = |far: f64| {
            let s = (far - o[1]) / ray[1];
            [o[0] + ray[0] * s, far, o[2] + ray[2] * s]
        };
        for (i, (far, wide, high, from, by)) in boards.iter().enumerate() {
            let p = on(*far);
            if (p[0] - from[0] - by[0] * t).abs() < *wide
                && (p[2] - from[1] - by[1] * t).abs() < *high
            {
                return (p, i);
            }
        }
        (on(6.0), 3)
    };
    let paint = |t: f64, (p, of): ([f64; 3], usize)| -> [f64; 3] {
        let wave = |a: f64| 0.5 + 0.25 * a.sin();
        match boards.get(of) {
            Some((far, _, _, from, by)) => {
                let fine = 50.0 / far;
                [
                    0.9 - 0.3 * of as f64,
                    wave((p[0] - from[0] - by[0] * t) * fine),
                    wave((p[2] - from[1] - by[1] * t) * fine),
                ]
            }
            None => [0.1, wave(p[0] * 7.0), wave(p[2] * 7.0)],
        }
    };
    let centre = |x: usize, y: usize, w: usize, h: usize, j: [f64; 2]| {
        [
            (x as f64 + 0.5 - j[0]) / w as f64,
            (y as f64 + 0.5 - j[1]) / h as f64,
        ]
    };
    let picture = |t: f64, c: &Cam| -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..H {
            for x in 0..W {
                let mut sum = [0f64; 3];
                for i in 0..4 {
                    let part = [
                        f64::from(i & 1) * 0.5 - 0.25,
                        f64::from(i >> 1) * 0.5 - 0.25,
                    ];
                    let p = paint(t, hit(t, c, centre(x, y, W, H, part)));
                    (0..3).for_each(|n| sum[n] += p[n] / 4.0);
                }
                out.extend(sum.map(|v| (v * 255.0).round() as u8));
                out.push(0);
            }
        }
        out
    };

    // SAFETY: Direct3D 12 calls on objects made here.
    unsafe {
        LoadLibraryW(w!("d3d12.dll")).unwrap();
        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory4 =
            windows::Win32::Graphics::Dxgi::CreateDXGIFactory1().unwrap();
        let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
            factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        let device = device.unwrap();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        let rgba = DXGI_FORMAT_R8G8B8A8_UNORM;
        let small =
            |format, data: &[u8]| upload(&device, &queue, RW as u32, RH as u32, format, data);
        // The game's frame `k`, with its depth and its motion to the frame before.
        let frame = |k: i32| -> Frame {
            let t = f64::from(k);
            let eye = |k: i32| 1 + (k & 1) as u32;
            let (now, then) = (eye_at(t, t, eye(k)), eye_at(t - 1.0, t - 1.0, eye(k - 1)));
            let (mut depth, mut motion) = (Vec::new(), Vec::new());
            for y in 0..RH {
                for x in 0..RW {
                    let (p, of) = hit(t, &now, centre(x, y, RW, RH, jitter(k)));
                    let by = boards.get(of).map_or([0.0; 2], |b| b.4);
                    let (at, z) = seen(&now, p);
                    let was = seen(&then, [p[0] - by[0], p[1], p[2] - by[1]]).0;
                    depth.extend((z as f32).to_le_bytes());
                    for (i, n) in [RW, RH].into_iter().enumerate() {
                        let m = (was[i] - at[i]) * n as f64 / 2.0;
                        motion.extend(half(m as f32).to_le_bytes());
                    }
                }
            }
            Frame {
                tex: upload(&device, &queue, W as u32, H as u32, rgba, &picture(t, &now)),
                slot: 0,
                fence_value: 0,
                serial: 0,
                width: W as u32,
                height: H as u32,
                format: rgba,
                head_driven: true,
                pose_seq: 0,
                fov_deg: now.fov_deg,
                depth: Some(Depth {
                    tex: small(DXGI_FORMAT_R32_FLOAT, &depth),
                    serial: 0,
                    size: (RW as u32, RH as u32),
                    used: (RW as u32, RH as u32),
                    made: std::time::Instant::now(),
                    motion: Some(small(DXGI_FORMAT_R16G16_FLOAT, &motion)),
                    jitter: jitter(k).map(|j| j as f32),
                    mv_scale: [2.0, 2.0],
                    frame: None,
                }),
                ui: None,
                eye: now.eye as u8,
                stamp: (k + 10) as u32,
                cam: Some(now),
                aspect: 0.0,
            }
        };
        let (mut own, mut tween) = (OtherEye::now(&device), Tween::now(&device));
        own.two = true;
        let mut before: Option<Frame> = None;
        for k in -3..=1 {
            let now = frame(k);
            let turn = {
                let (a, b) = (
                    now.cam.unwrap(),
                    eye_at(f64::from(k - 1), f64::from(k - 1), 1),
                );
                let p = crate::afw::between(&a, 0.0, &b, SHAPE as f32, W as f32).unwrap();
                [p[0], p[1], p[2], p[4], p[5], p[6], p[8], p[9], p[10]]
            };
            run(&device, &queue, |list| {
                own.record(&device, list, &now, before.as_ref(), 0.0, IPD as f32)
                    .expect("a picture");
                let ready = tween.prepare(&device, list, &own, &now, before.as_ref(), turn);
                assert_eq!(ready, before.is_some());
            });
            before = Some(now);
        }
        for part in [0.0f32, 0.5, 0.25, -0.4, -0.8] {
            let mut moved = None;
            run(&device, &queue, |list| moved = tween.record(list, part));
            let moved = moved.expect("two pictures");
            let t = 1.0 - f64::from(part);
            for (eye, made) in (1u32..).zip(&moved) {
                let out = download(&device, &queue, &made.tex, READABLE);
                if let Some(folder) = std::env::var_os("VR_OUT") {
                    let name = format!("between_{part}_{eye}.rgba");
                    std::fs::write(std::path::Path::new(&folder).join(name), &out).unwrap();
                }
                let truth = picture(t, &eye_at(t, 1.0, eye));
                // As the headset shows it without this: the last picture, held.
                let held = picture(1.0, &eye_at(1.0, 1.0, eye));
                let wrong = |a: &[u8]| {
                    a.chunks_exact(4)
                        .zip(truth.chunks_exact(4))
                        .filter(|(a, b)| (0..3).any(|n| a[n].abs_diff(b[n]) > 40))
                        .count()
                };
                let (ours, held) = (wrong(&out), wrong(&held));
                // Round the board that stands still nothing is uncovered but by the head. (What is
                // left are its soft edges, that fall between two points: more, the farther it is moved.)
                let mut round = 0;
                let c = eye_at(t, 1.0, eye);
                for y in 3..H - 3 {
                    for x in 3..W - 3 {
                        let i = (y * W + x) * 4;
                        if (0..3).all(|n| out[i + n].abs_diff(truth[i + n]) <= 40) {
                            continue;
                        }
                        let of = |x, y| hit(t, &c, centre(x, y, W, H, [0.0; 2])).1;
                        let sides = [of(x - 3, y), of(x + 3, y), of(x, y - 3), of(x, y + 3)];
                        let only = sides.iter().all(|s| [2, 3].contains(s));
                        round += usize::from(only && sides.contains(&2));
                    }
                }
                // (Not `eprintln`: seen in a run that passes too.)
                let _ = std::io::Write::write_all(
                    &mut std::io::stderr(),
                    format!(
                        "part {part}, eye {eye}: {ours} of {} wrong, held {held}; {round} round the still board\n",
                        W * H
                    )
                    .as_bytes(),
                );
                assert!(
                    round < 120 + (200.0 * part.abs()) as usize,
                    "part {part}, eye {eye}: {round} round the still board"
                );
                if part == 0.0 {
                    assert!(ours * 100 < W * H, "{ours} wrong with nothing moved");
                } else {
                    assert!(
                        ours * 3 < held,
                        "part {part}, eye {eye}: {ours}, held {held}"
                    );
                }
            }
        }
    }
}

/// Pictures kept from the game (`othereye_tests.rs`, `kept_frames`), three in a row: a, b and c. From
/// b, one frame ahead, beside c: written as `ahead_b_left.bmp` and `ahead_b_right.bmp`, and halfway
/// back to a as `between_b_*.bmp`.
#[cfg(windows)]
#[test]
#[ignore = "needs pictures kept from the game"]
fn kept_frames_moved() {
    crate::othereye::tests::kept(|device, queue, frames, eyes, root| {
        use crate::render::tests::{download, run};
        // SAFETY: Direct3D 12 calls on objects made by the caller.
        unsafe {
            let (mut own, mut tween) = (OtherEye::now(device), Tween::now(device));
            own.two = true;
            let mut before: Option<&Frame> = None;
            for now in &frames[..2.min(frames.len())] {
                let turn = before.map_or([0.0; 9], |b| {
                    let (a, b) = (now.cam.unwrap(), b.cam.unwrap());
                    let p = crate::afw::between(&a, 0.0, &b, now.aspect, 1.0).expect("a jump");
                    [p[0], p[1], p[2], p[4], p[5], p[6], p[8], p[9], p[10]]
                });
                run(device, queue, |list| {
                    own.record(device, list, now, before, 0.0, eyes).unwrap();
                    tween.prepare(device, list, &own, now, before, turn);
                });
                before = Some(now);
            }
            for (name, part) in [("ahead", -1.0), ("half_ahead", -0.5), ("between", 0.5)] {
                // The best of some, against an empty list: what the card takes over it.
                let mut best = [f64::MAX; 2];
                let mut moved = None;
                for i in 0..40 {
                    let start = std::time::Instant::now();
                    run(device, queue, |list| {
                        if i % 2 == 1 {
                            moved = tween.record(list, part);
                        }
                    });
                    best[i % 2] = best[i % 2].min(start.elapsed().as_secs_f64() * 1e3);
                }
                println!("{name}: {:.2} ms", best[1] - best[0]);
                for (side, w) in ["left", "right"].into_iter().zip(moved.unwrap()) {
                    let out = download(device, queue, &w.tex, READABLE);
                    let d = w.tex.GetDesc();
                    let size = (d.Width as u32, d.Height);
                    let file = root.join(format!("{name}_b_{side}.bmp"));
                    crate::othereye::tests::write(&file, size, w.format, out);
                }
            }
        }
    });
}
