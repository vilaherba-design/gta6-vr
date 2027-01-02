use super::*;

#[test]
fn the_constants_are_laid_out_as_in_the_shader() {
    // (HLSL starts a new row of four when a value would cross one.)
    assert_eq!(std::mem::offset_of!(Constants, shift), 40);
    assert_eq!(std::mem::offset_of!(Constants, old_camera), 48);
    assert_eq!(std::mem::offset_of!(Constants, extent), 96);
    assert_eq!(std::mem::offset_of!(Constants, bar), 108);
    assert_eq!(std::mem::offset_of!(Constants, full), 112);
    assert_eq!(std::mem::offset_of!(Constants, kept_camera), 128);
    assert_eq!(std::mem::offset_of!(Constants, lens), 116);
    assert_eq!(std::mem::offset_of!(Constants, old_extent), 176);
    assert_eq!(size_of::<Constants>(), 192);
}

/// The passes on a Direct3D 12 device (Windows' own software one will do): a wall and, close to
/// the eyes, a board and a long bar (a gun held up: each eye sees its own side of it) that move by
/// themselves, before a head that moves and turns. The made eye's
/// picture is held against what that eye really sees.
#[cfg(windows)]
#[test]
fn the_made_eye_sees_what_it_should() {
    use crate::cam::Cam;
    use crate::depth::Depth;
    use crate::eyedlss::tests::{axes, camera, half, seen, SHAPE};
    use crate::render::tests::{download, run, upload};
    use windows::core::w;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    // The picture, and the size the game draws at.
    const W: usize = 480;
    const H: usize = 420;
    const RW: usize = 320;
    const RH: usize = 280;
    const IPD: f64 = 0.063;
    const BAR: f64 = 0.004;
    const JITTER: [[f64; 2]; 2] = [[0.31, -0.22], [-0.37, 0.18]];

    // Time 0: the made eye's own last picture; time 1: the frame, of the other eye, and what is
    // to be made.
    let eye_at = |k: usize, eye: u32| -> Cam {
        let t = k as f64;
        let side = if eye == 1 { -IPD / 2.0 } else { IPD / 2.0 };
        let yaw = 0.008 * t;
        let mut c = camera(
            [
                0.006 * t + side * yaw.cos(),
                0.012 * t + side * yaw.sin(),
                1.7,
            ],
            yaw,
            -0.004 * t,
        );
        c.eye = eye;
        c
    };
    // (Where the board was at time 0: a hand can go far between two pictures.)
    let first = std::cell::Cell::new([0.0; 3]);
    let board = |k: usize| {
        if k == 0 {
            first.get()
        } else {
            [0.008, 0.0, 0.004]
        }
    };
    // Somebody who passes by `far` away (where their middle is at time 0 and 1, if anybody is there).
    let passer = std::cell::Cell::new(None::<[f64; 2]>);
    let far = std::cell::Cell::new(1.1);
    let passes = |p: &[f64; 3]| passer.get().is_some() && (p[1] - far.get()).abs() < 1e-6;
    // How far the wall is, and (a wet wall) the eye it is seen from, if something 30 m behind it shines in it.
    let back = std::cell::Cell::new(6.0);
    let wet = std::cell::Cell::new(false);
    let from = std::cell::Cell::new([0.0; 3]);
    // (A light on the wall that goes to the side between the two pictures.)
    let lamp = std::cell::Cell::new(false);
    let tan = (99f64.to_radians() * 0.5).tan();
    // What is seen at a place of the picture (0 to 1): the point, and whether it is the board's.
    let hit = |k: usize, c: &Cam, at: [f64; 2]| -> ([f64; 3], bool) {
        let (a, o) = axes(c);
        let [right, up] = c.shift.map(f64::from);
        let (u, v) = (
            (at[0] * 2.0 - 1.0 + right) * tan * SHAPE,
            (1.0 - at[1] * 2.0 + up) * tan,
        );
        let ray: [f64; 3] = std::array::from_fn(|i| a[0][i] * u + a[1][i] + a[2][i] * v);
        let on = |far: f64| {
            let s = (far - o[1]) / ray[1];
            [o[0] + ray[0] * s, far, o[2] + ray[2] * s]
        };
        let (near, by) = (on(0.42), board(k));
        // The bar, from 0.25 to 0.6 m away, between the two eyes.
        let (low, high) = (
            [by[0] - BAR, 0.25, by[2] + 1.45],
            [by[0] + BAR, 0.6, by[2] + 1.53],
        );
        let (mut enter, mut leave) = (0f64, f64::MAX);
        for i in 0..3 {
            let (a, b) = ((low[i] - o[i]) / ray[i], (high[i] - o[i]) / ray[i]);
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
        if enter < leave {
            return (std::array::from_fn(|i| o[i] + ray[i] * enter), true);
        }
        if (near[0] - by[0]).abs() < 0.1 && (near[2] - 1.66 - by[2]).abs() < 0.12 {
            (near, true)
        } else {
            let there = on(far.get());
            if let Some(middle) = passer.get() {
                if (there[0] - middle[k]).abs() < 0.2 * far.get()
                    && (there[2] - 1.6).abs() < 0.5 * far.get()
                {
                    return (there, false);
                }
            }
            (on(back.get()), false)
        }
    };
    // (Fine lines on the board, five pixels each, to see how sharp the made picture is.)
    let fine = std::cell::Cell::new(false);
    // The board is red and the wall blue, with waves to see things out of place by.
    let paint = |k: usize, (p, near): ([f64; 3], bool)| -> [f64; 3] {
        let wave = |a: f64| 0.5 + 0.25 * a.sin();
        if near {
            let b = board(k);
            let lines = if fine.get() { 500.0 } else { 120.0 };
            [
                0.9,
                wave((p[0] - b[0]) * lines + p[1] * 40.0),
                wave((p[2] - b[2]) * lines),
            ]
        } else if passes(&p) {
            let x = p[0] - passer.get().unwrap()[k];
            [0.5, wave(x * 30.0) + 0.2, wave(p[2] * 30.0) - 0.2]
        } else if wet.get() {
            let o = from.get();
            let on = (p[1] + 30.0 - o[1]) / (p[1] - o[1]);
            let shine = |i: usize| wave((o[i] + (p[i] - o[i]) * on) * 1.9) * 1.6 - 0.3;
            [0.1, shine(0), wave(p[2] * 7.0)]
        } else {
            let by = [p[0] - 0.2 - 0.25 * k as f64, p[2] - 1.9];
            let light = if lamp.get() && by[0].hypot(by[1]) < 0.25 {
                0.4
            } else {
                0.0
            };
            [0.1 + light, wave(p[0] * 7.0), wave(p[2] * 7.0)]
        }
    };
    let centre = |x: usize, y: usize, w: usize, h: usize, j: [f64; 2]| {
        [
            (x as f64 + 0.5 - j[0]) / w as f64,
            (y as f64 + 0.5 - j[1]) / h as f64,
        ]
    };
    let byte = |v: f64| (v * 255.0).round() as u8;
    let picture = |k: usize, c: &Cam| -> Vec<u8> {
        let mut out = Vec::new();
        from.set(axes(c).1);
        for y in 0..H {
            for x in 0..W {
                // (Soft edges, as DLSS leaves them.)
                let mut sum = [0f64; 3];
                for i in 0..4 {
                    let part = [
                        f64::from(i & 1) * 0.5 - 0.25,
                        f64::from(i >> 1) * 0.5 - 0.25,
                    ];
                    let p = paint(k, hit(k, c, centre(x, y, W, H, part)));
                    (0..3).for_each(|n| sum[n] += p[n] / 4.0);
                }
                out.extend([byte(sum[0]), byte(sum[1]), byte(sum[2]), 0]);
            }
        }
        out
    };
    let depth_of = |k: usize, c: &Cam| -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..RH {
            for x in 0..RW {
                let h = hit(k, c, centre(x, y, RW, RH, JITTER[k]));
                out.extend((seen(c, h.0).1 as f32).to_le_bytes());
            }
        }
        out
    };
    // From the frame to the picture before it (the made eye's), in render pixels, in halves.
    let motion_of = |now: &Cam, then: &Cam| -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..RH {
            for x in 0..RW {
                let (p, near) = hit(1, now, centre(x, y, RW, RH, JITTER[1]));
                let (a, b) = (board(1), board(0));
                let mut old: [f64; 3] =
                    std::array::from_fn(|i| p[i] + if near { b[i] - a[i] } else { 0.0 });
                if passes(&p) {
                    let [was, is] = passer.get().unwrap();
                    old[0] += was - is;
                }
                let (at, was) = (seen(now, p).0, seen(then, old).0);
                for (i, n) in [RW, RH].into_iter().enumerate() {
                    out.extend(half(((was[i] - at[i]) * n as f64 / 2.0) as f32).to_le_bytes());
                }
            }
        }
        out
    };

    let _turn = crate::render::tests::one_software_device();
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
        let frame = |k: usize, c: &Cam, motion: Option<Vec<u8>>, stamp: u32| -> Frame {
            let small =
                |format, data: &[u8]| upload(&device, &queue, RW as u32, RH as u32, format, data);
            Frame {
                tex: upload(&device, &queue, W as u32, H as u32, rgba, &picture(k, c)),
                slot: 0,
                fence_value: 0,
                serial: 0,
                width: W as u32,
                height: H as u32,
                format: rgba,
                head_driven: true,
                pose_seq: 0,
                fov_deg: c.fov_deg,
                depth: Some(Depth {
                    tex: small(DXGI_FORMAT_R32_FLOAT, &depth_of(k, c)),
                    serial: 0,
                    size: (RW as u32, RH as u32),
                    used: (RW as u32, RH as u32),
                    made: std::time::Instant::now(),
                    motion: motion.map(|m| small(DXGI_FORMAT_R16G16_FLOAT, &m)),
                    jitter: JITTER[k].map(|j| j as f32),
                    mv_scale: [2.0, 2.0],
                    frame: None,
                }),
                ui: None,
                eye: c.eye as u8,
                stamp,
                cam: Some(*c),
                aspect: 0.0,
                shift: c.shift,
            }
        };
        // (One for all: the shaders take seconds. `rest` leaves nothing of the one before.)
        let own = std::cell::RefCell::new(OtherEye::now(&device));
        // Both ways: the left eye's frame for the right eye, and the right one's for the left.
        // Then each eye with a view of its own (`lens_view`), a fifth of which the other does not have.
        for (eye, lens) in [(1u32, 0.0f32), (2, 0.0), (1, 0.2), (2, 0.2)] {
            let eye_at = |k: usize, eye: u32| {
                let mut c = eye_at(k, eye);
                if lens != 0.0 {
                    c.shift = [if eye == 1 { -lens } else { lens }, -0.15];
                }
                c
            };
            let (now, then, want) = (eye_at(1, eye), eye_at(0, 3 - eye), eye_at(1, 3 - eye));
            let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
            let old = frame(0, &then, None, 7);
            let older = frame(0, &then, None, 5);
            let truth = std::cell::RefCell::new(picture(1, &want));
            // How far off the board's colours were in the last picture judged, its edges left out.
            let board_off = std::cell::Cell::new(0.0);
            // The same of the outline of who passes by, a pixel and a half to both sides of it.
            let outline_off = std::cell::Cell::new(0.0);
            // (`before`: a frame and a last picture made one from the other earlier.)
            let judge_after = |before: Option<(&Frame, &Frame)>,
                               fresh: &Frame,
                               old: Option<&Frame>| {
                let ours = fresh.depth.as_ref().unwrap().jitter[0] == JITTER[1][0] as f32;
                let mut own = own.borrow_mut();
                own.rest();
                if let Some((fresh, old)) = before {
                    run(&device, &queue, |list| {
                        own.record(&device, list, fresh, Some(old), 0.0, IPD as f32)
                            .expect("a picture");
                    });
                }
                let mut made = None;
                run(&device, &queue, |list| {
                    made = own.record(&device, list, fresh, old, 0.0, IPD as f32);
                });
                let made = made.expect("a picture");
                // The same frame again: nothing is recorded, the same picture.
                run(&device, &queue, |list| {
                    let again = own.record(&device, list, fresh, old, 0.0, IPD as f32);
                    assert_eq!(again.unwrap().tex.as_raw(), made.tex.as_raw());
                });
                let out = download(&device, &queue, &made.tex, READABLE);
                let (mut wrong, mut hidden, mut hidden_wrong, mut ghosts) = (0, 0, 0, 0);
                let (mut side, mut side_wrong) = (0, 0);
                let truth = truth.borrow();
                let (mut inner, mut inner_off) = (0u32, 0u32);
                let (mut outline, mut outline_sum) = (0u32, 0u32);
                for y in 0..H {
                    for x in 0..W {
                        let i = (y * W + x) * 4;
                        let off = (0..3).map(|n| out[i + n].abs_diff(truth[i + n])).max();
                        let off = off.unwrap() > 40;
                        wrong += usize::from(off);
                        // The wall, where the board was before it for the frame's eye.
                        let h = hit(1, &want, centre(x, y, W, H, [0.0; 2]));
                        let from = seen(&now, h.0).0;
                        let inside = from.iter().all(|v| (0.0..1.0).contains(v));
                        if !h.1 && inside && hit(1, &now, from).1 {
                            hidden += 1;
                            hidden_wrong += usize::from(off);
                        }
                        if passer.get().is_some() && !h.1 {
                            let around = [[-1.5, 0.0], [1.5, 0.0], [0.0, -1.5], [0.0, 1.5]]
                                .map(|by| hit(1, &want, centre(x, y, W, H, by)));
                            if around.iter().all(|a| !a.1)
                                && around.iter().any(|a| passes(&a.0) != passes(&h.0))
                            {
                                outline += 1;
                                outline_sum += (0..3)
                                    .map(|n| u32::from(out[i + n].abs_diff(truth[i + n])))
                                    .max()
                                    .unwrap();
                            }
                        }
                        if h.1 && h.0[1] > 0.41 {
                            let by = [h.0[0] - board(1)[0], h.0[2] - 1.66 - board(1)[2]];
                            if by[0].abs() < 0.08 && by[1].abs() < 0.1 {
                                inner += 1;
                                inner_off += (1..3)
                                    .map(|n| u32::from(out[i + n].abs_diff(truth[i + n])))
                                    .sum::<u32>();
                            }
                        }
                        // The bar's side that only this eye sees.
                        if h.1 && h.0[1] > 0.2501 && h.0[1] < 0.41 {
                            let by = h.0[0] - board(1)[0];
                            if by.abs() > BAR * 0.999 && !hit(1, &now, from).0[1].eq(&h.0[1]) {
                                side += 1;
                                side_wrong += usize::from(off);
                            }
                        }
                        // The board's red well inside the wall: a piece of it repeated.
                        let wall_around = [-4i32, 4].iter().all(|d| {
                            let beside = |a: usize, b: i32, n: usize| {
                                (a as i32 + b).clamp(0, n as i32 - 1) as usize
                            };
                            !hit(1, &want, centre(beside(x, *d, W), y, W, H, [0.0; 2])).1
                                && !hit(1, &want, centre(x, beside(y, *d, H), W, H, [0.0; 2])).1
                        });
                        ghosts += usize::from(!h.1 && wall_around && out[i] > 128);
                    }
                }
                println!("eye {eye}: {wrong} of {} wrong; hidden wall {hidden}, {hidden_wrong} of it wrong; {ghosts} repeated; the bar's side {side}, {side_wrong} of it wrong", W * H);
                board_off.set(f64::from(inner_off) / f64::from(inner.max(1)));
                outline_off.set(f64::from(outline_sum) / f64::from(outline.max(1)));
                assert!(side > 200, "the bar's side is too small");
                // (It is ten pixels wide here, half of them edges.)
                if ours && first.get() == [0.0; 3] && old.is_some_and(|o| o.stamp == 7) {
                    assert!(side_wrong * 5 < side * 2, "{side_wrong} of {side}");
                }
                assert!(hidden > 2000, "the scene hides too little");
                (wrong, hidden, hidden_wrong, ghosts)
            };
            let judge = |fresh: &Frame, old: Option<&Frame>| judge_after(None, fresh, old);
            if lens == 0.0 {
                // A car that goes by, well past an arm's reach: its soft edge is mixed with what is behind it
                // now, not with what was behind it in this eye's last picture, and is not cut off in stairs.
                far.set(3.0);
                passer.set(Some([1.0, 1.12]));
                *truth.borrow_mut() = picture(1, &want);
                let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
                let old = frame(0, &then, None, 7);
                judge(&fresh, Some(&old));
                let off = outline_off.get();
                println!("eye {eye}: the outline of who passes by 3 m away is {off:.2} off");
                // (26 with the edge of this eye's last picture; 13 to 20 with the frame's.)
                assert!(off < 23.0, "{off:.2} off");
                passer.set(None);
                far.set(1.1);
                *truth.borrow_mut() = picture(1, &want);
            }
            if lens != 0.0 {
                let mut unseen = 0;
                // (With the motion that leads to the last picture, and by the cameras alone.)
                for (old, most) in [(&old, W * H / 100), (&older, W * H / 50)] {
                    let (wrong, _, _, ghosts) = judge(&fresh, Some(old));
                    // (The head turns: a line at the edge was in neither picture.)
                    let out = |c: &Cam, p| !seen(c, p).0.iter().all(|v| (0.0..1.0).contains(v));
                    let never = (0..W * H)
                        .map(|i| hit(1, &want, centre(i % W, i / W, W, H, [0.0; 2])).0)
                        .filter(|p| out(&now, *p) && out(&then, *p))
                        .count();
                    assert!(never * 50 < W * H, "{never} never seen");
                    let wrong = wrong.saturating_sub(never);
                    unseen = never;
                    assert_eq!(ghosts, 0);
                    assert!(
                        wrong < most,
                        "{wrong} pixels wrong with a view for each eye"
                    );
                }
                // Somebody who passes by close, cut by the edge of the frame's view: the rest of them is in
                // this eye's last picture, and has moved since. Out of the frame's view, and into it.
                let side = if eye == 1 { 1.0 } else { -1.0 };
                for (off, by) in [(1.1, 0.05), (1.1, -0.05), (0.45, 0.03), (0.45, -0.03)] {
                    far.set(off);
                    // (Where the frame's view ends that far off.)
                    let border = (0..W * 4)
                        .map(|i| hit(1, &want, [i as f64 / (W * 4) as f64, 0.4]).0)
                        .map(|p| {
                            let t = (far.get() - f64::from(want.m[13]))
                                / (p[1] - f64::from(want.m[13]));
                            f64::from(want.m[12]) + (p[0] - f64::from(want.m[12])) * t
                        })
                        .filter(|x| {
                            let at = seen(&now, [*x, far.get(), 1.7]).0[0];
                            (0.0..1.0).contains(&at)
                        })
                        .fold(0.0, |a: f64, x| if x * side > a * side { x } else { a });
                    let at = border - side * 0.05 * off;
                    passer.set(Some([at - side * by, at]));
                    *truth.borrow_mut() = picture(1, &want);
                    let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
                    let old = frame(0, &then, None, 7);
                    let (wrong, ..) = judge(&fresh, Some(&old));
                    println!("eye {eye}: somebody passes by {by} at {at:.2}, {off} m away: {wrong} wrong, {unseen} never seen");
                    // (Placed as if it stood still: 4300 to 7400.)
                    assert!(
                        wrong < W * H / 80,
                        "{wrong} pixels wrong with somebody who passes by"
                    );
                    passer.set(None);
                }
                back.set(1.5);
                wet.set(true);
                *truth.borrow_mut() = picture(1, &want);
                let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
                let old = frame(0, &then, None, 7);
                let wrong = [true, false].map(|on| {
                    crate::config::update(|c| c.own_shine = on);
                    judge(&fresh, Some(&old)).0
                });
                crate::config::update(|c| c.own_shine = true);
                println!("eye {eye}: a wet wall, a view for each eye: {wrong:?}");
                assert!(wrong[0] * 2 < wrong[1], "{wrong:?}");
                back.set(6.0);
                wet.set(false);
                continue;
            }
            let (wrong, hidden, hidden_wrong, ghosts) = judge(&fresh, Some(&old));
            assert_eq!(ghosts, 0);
            assert!(wrong * 100 < W * H, "{wrong} pixels wrong");
            assert!(hidden_wrong * 20 < hidden, "{hidden_wrong} of {hidden}");
            // The offset inside the pixel is taken the right way round.
            let turned = |f: &Frame| {
                let mut f = f.clone();
                if let Some(d) = f.depth.as_mut() {
                    d.jitter = d.jitter.map(|j| -j);
                }
                f
            };
            let (other_way, ..) = judge(&turned(&fresh), Some(&turned(&old)));
            assert!(
                wrong < other_way,
                "{wrong}, the other way round {other_way}"
            );
            // A last picture from before the motion: the cameras say where things were.
            let (_, _, hidden_wrong, ghosts) = judge(&fresh, Some(&older));
            assert_eq!(ghosts, 0);
            assert!(hidden_wrong * 10 < hidden, "{hidden_wrong} of {hidden}");
            // None: something plausible, and no piece of the board.
            assert_eq!(judge(&fresh, None).3, 0);
            // The board and the bar went far since the last picture, as a hand does in a hitch: no
            // second one where they were. (By the way of the edge alone: 1028 and 912 pixels of one.)
            // What the hand covered then and uncovers now is in neither picture; if this eye had seen
            // it before the hand came, it is kept from then.
            first.set([-0.5, 0.0, 0.5]);
            let clear = (
                frame(1, &now, Some(motion_of(&now, &then)), 6),
                frame(0, &then, None, 5),
            );
            let (mut without, mut with) = (0, 0);
            for place in [[-0.09, 0.0, 0.05], [0.09, 0.0, 0.05]] {
                first.set(place);
                let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
                let old = frame(0, &then, None, 7);
                let (_, _, hidden_wrong, ghosts) = judge(&fresh, Some(&old));
                assert!(ghosts < 60, "{ghosts} repeated, from {place:?}");
                without += hidden_wrong;
                let (_, _, hidden_wrong, ghosts) =
                    judge_after(Some((&clear.0, &clear.1)), &fresh, Some(&old));
                assert!(ghosts < 60, "{ghosts} repeated, from {place:?}");
                with += hidden_wrong;
            }
            assert!(
                with * 5 < without * 4,
                "{with} wrong with it, {without} without"
            );
            first.set([0.0; 3]);
            // Fine lines on what is held near: the last picture read between its pixels leaves them
            // clearer with Catmull-Rom than with a plain mix.
            fine.set(true);
            *truth.borrow_mut() = picture(1, &want);
            let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
            let old = frame(0, &then, None, 7);
            let off = [true, false].map(|on| {
                crate::config::update(|c| c.fine_filter = on);
                judge(&fresh, Some(&old));
                board_off.get()
            });
            crate::config::update(|c| c.fine_filter = true);
            // (Not `println`: seen in a run that passes too.)
            let _ = std::io::Write::write_all(
                &mut std::io::stderr(),
                format!(
                    "own_other_eye: fine lines, eye {eye}: off by {:.2} with fine_filter, {:.2} without\n",
                    off[0], off[1]
                )
                .as_bytes(),
            );
            assert!(off[0] < off[1] * 0.9, "{off:?}");
            fine.set(false);
            // Something far off that shines in a wet wall: where this eye sees it, not where the other does.
            // And a light that moves over a dry one: where it is now, and somebody who passes by after a
            // hitch (the motion does not lead to the last picture): no later than without it.
            back.set(1.5);
            let both = |fresh: &Frame, old: &Frame| {
                let wrong = [true, false].map(|on| {
                    crate::config::update(|c| c.own_shine = on);
                    judge(fresh, Some(old)).0
                });
                crate::config::update(|c| c.own_shine = true);
                wrong
            };
            for (what, is_wet) in [("a wet wall", true), ("a light", false), ("a hitch", false)] {
                wet.set(is_wet);
                lamp.set(what == "a light");
                passer.set((what == "a hitch").then_some([0.3, 0.33]));
                *truth.borrow_mut() = picture(1, &want);
                let fresh = frame(1, &now, Some(motion_of(&now, &then)), 8);
                let old = frame(0, &then, None, if what == "a hitch" { 5 } else { 7 });
                let wrong = both(&fresh, &old);
                let _ = std::io::Write::write_all(
                    &mut std::io::stderr(),
                    format!("own_other_eye: {what}, eye {eye}: {wrong:?} wrong with own_shine and without\n")
                        .as_bytes(),
                );
                if is_wet {
                    // (What is left: the head went a little, and what shines does not go as the wall does.)
                    assert!(wrong[0] * 3 < wrong[1], "{wrong:?}");
                } else {
                    assert!(wrong[0] <= wrong[1] + W * H / 400, "{what}: {wrong:?}");
                }
            }
            lamp.set(false);
            passer.set(None);
            back.set(6.0);
            wet.set(false);
        }
    }
}

/// The passes on pictures kept from the game with `vivr_host.dump2`, to look at a fault without the
/// game. `VIVR_FRAMES` is the folder with a, b (and c); beside them are written `made_b.bmp` (the
/// other eye made from b, with a as its last picture), `made_a.bmp` (from a, with b as if it came
/// before: right only for what stands still) and `made_c.bmp`. With `VIVR_SHOW` set the colours
/// say where each pixel came from. `VIVR_IPD` is the distance between the eyes they were drawn with,
/// in metres (the simulated headset's if not given): with another one, what is near comes out torn.
///
/// `cargo test --release kept_frames -- --ignored --nocapture`
#[cfg(windows)]
#[test]
#[ignore = "needs pictures kept from the game"]
fn kept_frames() {
    use crate::render::tests::{download, run, upload};
    use std::path::Path;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;

    struct Kept {
        info: String,
        color: Vec<u8>,
        depth: Vec<u8>,
        motion: Vec<u8>,
    }
    impl Kept {
        fn read(folder: &Path) -> Option<Self> {
            let info = std::fs::read_to_string(folder.join("estereo_info.txt")).ok()?;
            let file = |name: &str| {
                let line = info.lines().find_map(|l| l.strip_prefix(name))?;
                std::fs::read(folder.join(line.trim())).ok()
            };
            Some(Self {
                color: file("color = ")?,
                depth: file("depth = ")?,
                motion: file("motion = ")?,
                info,
            })
        }
        /// The numbers after `name`.
        fn numbers(&self, name: &str) -> Vec<f32> {
            let at = self.info.find(name).expect(name) + name.len();
            let end = self.info[at..].find([']', '\n', '}']).unwrap() + at;
            self.info[at..end]
                .trim_start_matches([' ', '=', ':', '['])
                .split(',')
                .map_while(|v| v.trim().parse().ok())
                .collect()
        }
        fn number(&self, name: &str) -> f32 {
            self.numbers(name)[0]
        }
    }

    let root = std::env::var("VIVR_FRAMES").expect("VIVR_FRAMES: the folder with a and b");
    let root = Path::new(&root);
    let eyes = std::env::var("VIVR_IPD").map_or(0.0617, |v| v.parse().expect("VIVR_IPD"));
    // SAFETY: Direct3D 12 calls on objects made here.
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        let device = device.unwrap();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        let frame = |k: &Kept, stamp: u32| -> Frame {
            let size = |name: &str| k.number(name) as u32;
            let (w, h) = (size("\ncolor_width"), size("\ncolor_height"));
            let (rw, rh) = (size("\ndepth_width"), size("\ndepth_height"));
            let format = DXGI_FORMAT(size("\ncolor_format") as i32);
            let small = |format, data: &[u8]| upload(&device, &queue, rw, rh, format, data);
            let two = |name: &str| -> [f32; 2] { k.numbers(name)[..2].try_into().unwrap() };
            let eye = size("\neye");
            let shift = [k.number("\nshift_x"), k.number("\nshift_y")];
            Frame {
                tex: upload(&device, &queue, w, h, format, &k.color),
                slot: 0,
                fence_value: 0,
                serial: 0,
                width: w,
                height: h,
                format,
                head_driven: true,
                pose_seq: 0,
                fov_deg: k.number("\nfov_deg"),
                depth: Some(crate::depth::Depth {
                    tex: small(DXGI_FORMAT_R32_FLOAT, &k.depth),
                    serial: 0,
                    size: (rw, rh),
                    used: (size("\ndepth_used_width"), size("\ndepth_used_height")),
                    made: std::time::Instant::now(),
                    motion: Some(small(DXGI_FORMAT_R16G16_FLOAT, &k.motion)),
                    jitter: two("\njitter"),
                    mv_scale: two("\nmv_scale"),
                    frame: None,
                }),
                ui: None,
                eye: eye as u8,
                stamp,
                cam: Some(crate::cam::Cam {
                    eye,
                    fov_deg: k.number("fov_deg:"),
                    near: k.number("near:"),
                    far: k.number("far:"),
                    pose_seq: 0,
                    m: k.numbers(" m:").try_into().unwrap(),
                    aspect: k.number("aspect:"),
                    shift,
                }),
                aspect: k.number("\naspect"),
                shift,
            }
        };
        for (now, then) in [("b", "a"), ("a", "b"), ("c", "b")] {
            let (Some(n), Some(t)) = (Kept::read(&root.join(now)), Kept::read(&root.join(then)))
            else {
                continue;
            };
            let (n, t) = (frame(&n, 8), frame(&t, 7));
            let mut own = OtherEye::now(&device);
            let mut made = None;
            run(&device, &queue, |list| {
                made = own.record(&device, list, &n, Some(&t), 0.0, eyes);
            });
            let made = made.expect("a picture");
            // With VIVR_TIME: how long the card takes over it (the best of some, against nothing).
            if std::env::var_os("VIVR_TIME").is_some() {
                let mut best = [f64::MAX; 2];
                for i in 1..=40u32 {
                    let (mut n, mut t) = (n.clone(), t.clone());
                    (n.stamp, t.stamp) = (8 + 2 * i, 7 + 2 * i);
                    for (k, best) in best.iter_mut().enumerate() {
                        let start = std::time::Instant::now();
                        run(&device, &queue, |list| {
                            if k == 1 {
                                own.record(&device, list, &n, Some(&t), 0.0, eyes).unwrap();
                            }
                        });
                        *best = best.min(start.elapsed().as_secs_f64() * 1e3);
                    }
                }
                println!("{now}: {:.2} ms", best[1] - best[0]);
            }
            let mut out = download(&device, &queue, &made.tex, READABLE);
            // (BMP: a header, then blue, green, red and one more, the top row first.)
            if n.format == DXGI_FORMAT_R8G8B8A8_UNORM {
                out.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            }
            let mut file = b"BM".to_vec();
            file.extend((54 + out.len() as u32).to_le_bytes());
            for v in [0, 54, 40, n.width] {
                file.extend(v.to_le_bytes());
            }
            file.extend((-(n.height as i32)).to_le_bytes());
            file.extend([1, 0, 32, 0]);
            file.extend([0; 24]);
            file.extend(out);
            let shown = if std::env::var_os("VIVR_SHOW").is_some() {
                "_colours"
            } else {
                ""
            };
            let name = root.join(format!("made_{now}{shown}.bmp"));
            std::fs::write(&name, file).unwrap();
            println!("{} (the eye beside eye {})", name.display(), n.eye);
        }
    }
}
