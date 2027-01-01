use super::*;
use crate::eyedlss::tests::{camera, seen};

#[test]
fn the_box_lies_on_whole_pixels() {
    // A 4K headset picture at DLSS Performance.
    let s = sizes([2224, 1248], [3840, 2160], 0.5, 1.0).unwrap();
    assert_eq!((s.low, s.edges), ([1112, 624], [2224, 1248]));
    assert!(s.given[0].abs_diff(1112) <= 12 && s.given[1].abs_diff(624) <= 12);
    for (render, out, most) in [
        (2224, 3840, 0.15),
        (1248, 2160, 0.15),
        (1280, 2560, 0.15),
        (1477, 2560, 0.15),
        (1097, 2160, 0.15),
        (3840, 3840, 0.15),
        // (Nowhere near do the grids of this one meet better.)
        (961, 1441, 0.5),
    ] {
        for part in [0.3, 0.4, 0.45, 0.5, 0.6, 0.7] {
            let lens = |m: f32| span(render, out, m, part);
            let first = lens(0.5);
            for i in 0..=100 {
                let middle = i as f32 / 100.0;
                let s = lens(middle);
                assert_eq!((s.len, s.out_len), (first.len, first.out_len));
                assert!(
                    s.from + s.len <= render && s.out_from + s.out_len <= out,
                    "{s:?}"
                );
                assert!(s.from % 2 == 0 && s.len % 2 == 0);
                // The two grids meet to a small part of a pixel at both ends.
                let scale = f64::from(out) / f64::from(render);
                let off = |n: u32, o: u32| (f64::from(n) * scale - f64::from(o)).abs();
                assert!(
                    off(s.from, s.out_from) < most,
                    "{render} {out} {part} {s:?}"
                );
                assert!(off(s.len, s.out_len) < most, "{render} {out} {part} {s:?}");
                // And it is where it was asked for, but at the picture's edge.
                let at = f64::from(s.from) + f64::from(s.len) / 2.0;
                let want = f64::from(render) * f64::from(middle);
                let half = f64::from(s.len) / 2.0;
                let want = want.clamp(half, f64::from(render) - half);
                assert!((at - want).abs() <= 14.0, "{at} {want}");
            }
        }
    }
}

#[test]
fn too_small_a_picture_is_left_alone() {
    assert!(sizes([600, 480], [1200, 960], 0.5, 1.0).is_none());
    // Drawn larger than it is made: not an upscaling as expected.
    assert!(sizes([1920, 1080], [1280, 720], 0.5, 1.0).is_none());
    assert!(sizes([0, 0], [0, 0], 0.5, 1.0).is_none());
}

#[test]
fn the_box_follows_the_lens_and_stays_put() {
    // The view's lower half reaches further down (`shift` below 0): what is ahead is higher up.
    let a = ahead([0.2, -0.1], true);
    assert!((a[0] - 0.4).abs() < 1e-6 && (a[1] - 0.45).abs() < 1e-6);
    assert_eq!(ahead([0.2, -0.1], false)[0], 0.5);
    let mut held = None;
    assert_eq!(hold(&mut held, [0.5, 0.45]), ([0.5, 0.45], false));
    assert_eq!(hold(&mut held, [0.53, 0.42]), ([0.5, 0.45], false));
    assert_eq!(hold(&mut held, [0.55, 0.45]), ([0.55, 0.45], true));
    assert_eq!(hold(&mut held, [0.55, 0.45]), ([0.55, 0.45], false));
}

#[test]
fn what_is_straight_ahead_is_where_ahead_says() {
    let mut c = camera([3.0, 4.0, 1.7], 0.0, 0.0);
    c.shift = [-0.21, 0.13];
    let (uv, _) = seen(&c, [3.0, 24.0, 1.7]);
    let a = ahead(c.shift, true);
    assert!((uv[0] - f64::from(a[0])).abs() < 1e-5 && (uv[1] - f64::from(a[1])).abs() < 1e-5);
}

#[test]
fn the_pixel_taken_has_its_offset() {
    for jitter in [[0.0, 0.0], [0.49, -0.5], [-0.31, 0.2]] {
        for pick in PICKS {
            let low = low_jitter(jitter, pick);
            for i in 0..2 {
                assert!(low[i].abs() <= 0.5, "{low:?}");
                // The game's pixel 2n + pick has at its middle what belongs at its place less the offset;
                // so has pixel n of the small picture, in its own pixels.
                let place = (2.0 * 7.0 + pick[i] as f32 + 0.5 - jitter[i]) / 2.0;
                assert!((7.5 - low[i] - place).abs() < 1e-6);
            }
        }
    }
    // All four of them, one after another.
    let mut all = PICKS.to_vec();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4);
}

/// The engine's camera: of a picture 16:9 with nothing shifted, looking down +Z or -Z.
fn engine_clip(c: &Cam, ahead: f32) -> [f32; 16] {
    let up = 1.0 / (c.fov_deg.to_radians() * 0.5).tan();
    let mut m = [0f32; 16];
    (m[0], m[5]) = (up * 9.0 / 16.0, up);
    (m[11], m[14]) = (ahead, c.near);
    m
}

#[test]
fn the_camera_of_a_part_of_the_view() {
    let mut c = camera([0.0; 3], 0.0, 0.0);
    c.shift = [-0.21, -0.12];
    for z in [1.0f32, -1.0] {
        let m = engine_clip(&c, z);
        let (from, to) = ([0.2, 0.3], [0.7, 0.75]);
        let o = clip_of(&m, Some(&c), from, to).unwrap();
        for p in [[1.0, 5.0, 0.4], [-2.0, 3.0, -1.0], [0.1, 60.0, 9.0]] {
            let v = [p[0] as f32, p[2] as f32, p[1] as f32 * z, 1.0];
            let q: [f32; 4] = std::array::from_fn(|j| (0..4).map(|i| v[i] * o[i * 4 + j]).sum());
            let got = [q[0] / q[3] * 0.5 + 0.5, 0.5 - q[1] / q[3] * 0.5];
            let (uv, _) = seen(&c, p);
            for i in 0..2 {
                let want = (uv[i] as f32 - from[i]) / (to[i] - from[i]);
                assert!((got[i] - want).abs() < 1e-4, "{p:?} {got:?} {want}");
            }
            // The depth stays as it was.
            let depth: f32 = (0..4).map(|i| v[i] * m[i * 4 + 2]).sum();
            assert!((q[2] - depth).abs() < 1e-6);
        }
        // Of all of it, with a camera of another view: untouched.
        let mut other = c;
        other.fov_deg = 60.0;
        let same = clip_of(&m, Some(&other), [0.0; 2], [1.0; 2]).unwrap();
        assert!(same.iter().zip(m).all(|(a, b)| (a - b).abs() < 1e-6));
    }
    // Turned on its side (column vectors), or not a camera at all.
    let m = engine_clip(&c, 1.0);
    let turned: [f32; 16] = std::array::from_fn(|i| m[i % 4 * 4 + i / 4]);
    assert!(clip_of(&turned, None, [0.0; 2], [1.0; 2]).is_none());
    assert!(clip_of(&[0.0; 16], None, [0.0; 2], [1.0; 2]).is_none());
    assert!(clip_of(&[f32::NAN; 16], None, [0.0; 2], [1.0; 2]).is_none());
}

#[test]
fn a_frame_seen_twice_is_not_yet_a_menu() {
    let mut st = FRESH;
    let mut seen = |count, around| {
        let f = GameFrame {
            count,
            ..Default::default()
        };
        st.of_the_view(Some(f), around).is_some()
    };
    assert!([1, 2, 3, 3, 4, 5, 5, 6].iter().all(|n| seen(*n, true)));
    // The game stands still: a menu, until it goes on.
    assert_eq!(
        [6, 6, 6, 6, 6].map(|n| seen(n, true)),
        [true, true, true, false, false]
    );
    assert!(seen(7, true));
    // The flat screen; and a mod that counts nothing.
    assert!(!seen(8, false) && !seen(0, true) && seen(9, true));
    assert!(st.of_the_view(None, true).is_none());
}

#[test]
fn the_cards_clock() {
    assert_eq!(nanoseconds(1_000, 4_000, 1_000_000), Some(3_000_000));
    // Never written, another clock's, turned round, or a second long.
    assert_eq!(nanoseconds(0, 4_000, 1_000_000), None);
    assert_eq!(nanoseconds(1_000, 4_000, 0), None);
    assert_eq!(nanoseconds(4_000, 1_000, 1_000_000), None);
    assert_eq!(nanoseconds(1, 1_000_001, 1_000_000), None);
}

/// A stand-in for NVIDIA's library: its map of parameters, and a "DLSS" that reads what it is given where it is
/// told the picture lies.
#[cfg(windows)]
mod fake {
    use super::*;
    use std::collections::BTreeMap;

    /// The map as the engine has it: 8 `Set` and 8 `Get`, turned round (`depth.rs`).
    #[repr(C)]
    pub struct Params {
        table: *const [usize; 16],
        pub values: Mutex<BTreeMap<String, (usize, u64)>>,
    }

    unsafe fn put(p: *const Params, n: *const c_char, kind: usize, v: u64) {
        let name = CStr::from_ptr(n).to_string_lossy().into_owned();
        (*p).values.lock().unwrap().insert(name, (kind, v));
    }
    unsafe fn find(p: *const Params, n: *const c_char, kind: usize) -> Option<u64> {
        let name = CStr::from_ptr(n).to_string_lossy();
        let v = (*p).values.lock().unwrap().get(&*name).copied();
        v.filter(|v| v.0 == kind).map(|v| v.1)
    }

    macro_rules! overload {
        ($set:ident, $get:ident, $t:ty, $kind:expr, $to:expr, $from:expr) => {
            unsafe extern "system" fn $set(p: *const Params, n: *const c_char, v: $t) {
                put(p, n, $kind, $to(v));
            }
            unsafe extern "system" fn $get(p: *const Params, n: *const c_char, o: *mut $t) -> u32 {
                match find(p, n, $kind) {
                    Some(v) => {
                        *o = $from(v);
                        1
                    }
                    None => 0xBAD0_0010,
                }
            }
        };
    }
    overload!(set_p, get_p, usize, POINTER, |v| v as u64, |v| v as usize);
    overload!(set_r, get_r, usize, RESOURCE, |v| v as u64, |v| v as usize);
    overload!(set_i, get_i, i32, I32, |v| v as u32 as u64, |v| v as u32
        as i32);
    overload!(set_u, get_u, u32, U32, |v| v as u64, |v| v as u32);
    overload!(set_f, get_f, f32, F32, |v: f32| v.to_bits() as u64, |v| {
        f32::from_bits(v as u32)
    });
    unsafe extern "system" fn other() -> u32 {
        0xBAD0_0010
    }

    impl Params {
        pub fn new() -> Box<Params> {
            let mut t = [other as *const () as usize; 16];
            for (kind, set, get) in [
                (
                    POINTER,
                    set_p as *const () as usize,
                    get_p as *const () as usize,
                ),
                (
                    RESOURCE,
                    set_r as *const () as usize,
                    get_r as *const () as usize,
                ),
                (
                    I32,
                    set_i as *const () as usize,
                    get_i as *const () as usize,
                ),
                (
                    U32,
                    set_u as *const () as usize,
                    get_u as *const () as usize,
                ),
                (
                    F32,
                    set_f as *const () as usize,
                    get_f as *const () as usize,
                ),
            ] {
                (t[7 - kind], t[15 - kind]) = (set, get);
            }
            Box::new(Params {
                table: Box::leak(Box::new(t)),
                values: Mutex::default(),
            })
        }
    }

    /// Samples two things it is given (colour and depth) at the place of each pixel it makes.
    const SHADER: &str = r#"
cbuffer C : register(b0) { uint2 base; uint2 from; uint2 to; float2 jitter; };
Texture2D<float4> color : register(t0);
Texture2D<float4> depth : register(t1);
RWTexture2D<float4> made : register(u0);
float4 get(Texture2D<float4> t, float2 p) {
    p -= 0.5;
    int2 q = int2(floor(p));
    float2 f = p - q;
    #define AT(x, y) t.Load(int3(int2(base) + clamp(q + int2(x, y), 0, int2(from) - 1), 0))
    return lerp(lerp(AT(0, 0), AT(1, 0), f.x), lerp(AT(0, 1), AT(1, 1), f.x), f.y);
}
[numthreads(8, 8, 1)]
void cs(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= to)) return;
    float2 p = (float2(id.xy) + 0.5) * float2(from) / float2(to) + jitter;
    made[id.xy] = float4(get(color, p).r, get(depth, p).r, 0, 1);
}
"#;

    #[derive(Clone, Debug, PartialEq)]
    pub struct Made {
        pub from: [u32; 2],
        pub to: [u32; 2],
        pub mode: i32,
    }
    #[derive(Clone, Debug)]
    pub struct Ran {
        pub handle: usize,
        pub reset: i32,
        pub scale: [f32; 2],
        pub clip: [f32; 16],
        pub specular: usize,
    }
    #[derive(Default)]
    pub struct Library {
        gpu: Option<(Gpu, Pass)>,
        pub made: Vec<Made>,
        pub ran: Vec<Ran>,
        pub released: Vec<usize>,
        pub fails: bool,
    }
    // SAFETY: free-threaded objects behind a mutex.
    unsafe impl Send for Library {}
    pub static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);

    pub unsafe extern "system" fn create(
        _: *mut c_void,
        feature: i32,
        params: *mut c_void,
        out: *mut *mut c_void,
    ) -> u32 {
        assert_eq!(feature, 13);
        let map = Map::new(params, true).unwrap();
        let u = |n| map.u32(n).unwrap();
        let mut lib = LIBRARY.lock().unwrap();
        let lib = lib.as_mut().unwrap();
        lib.made.push(Made {
            from: [u(c"Width"), u(c"Height")],
            to: [u(c"OutWidth"), u(c"OutHeight")],
            mode: map.get::<i32>(I32, c"PerfQualityValue").unwrap(),
        });
        *out = lib.made.len() as *mut c_void;
        1
    }

    pub unsafe extern "system" fn release(handle: *mut c_void) -> u32 {
        let mut lib = LIBRARY.lock().unwrap();
        lib.as_mut().unwrap().released.push(handle as usize);
        1
    }

    pub unsafe extern "system" fn evaluate(
        list: *mut c_void,
        handle: *const c_void,
        params: *const c_void,
        _: *const c_void,
    ) -> u32 {
        let mut lib = LIBRARY.lock().unwrap();
        let lib = lib.as_mut().unwrap();
        if lib.fails {
            return 0xBAD0_0001;
        }
        let map = Map::new(params, true).unwrap();
        let list = as_list(list).unwrap();
        let made = lib.made[handle as usize - 1].clone();
        let u = |n| map.u32(n).unwrap_or(0);
        let f = |n| map.f32(n).unwrap();
        assert_eq!(
            made.from,
            [
                u(c"DLSS.Render.Subrect.Dimensions.Width"),
                u(c"DLSS.Render.Subrect.Dimensions.Height")
            ]
        );
        let base = INPUTS[0].base.map(u);
        for i in &INPUTS {
            assert_eq!(i.base.map(u), base);
            if let Some(t) = map.texture(i.name) {
                let d = t.GetDesc();
                assert!(u64::from(base[0] + made.from[0]) <= d.Width);
                assert!(base[1] + made.from[1] <= d.Height);
            }
        }
        let clip = map.at(POINTER, c"ViewToClipMatrix") as *const [f32; 16];
        lib.ran.push(Ran {
            handle: handle as usize,
            reset: map.get::<i32>(I32, c"Reset").unwrap(),
            scale: [f(c"MV.Scale.X"), f(c"MV.Scale.Y")],
            clip: *clip,
            specular: map.at(RESOURCE, c"GBuffer.SpecularMvec"),
        });
        if lib.gpu.is_none() {
            let mut device: Option<ID3D12Device> = None;
            list.GetDevice(&mut device).unwrap();
            let device = device.unwrap();
            let pass = Pass::new(&device, SHADER, 2).unwrap();
            lib.gpu = Some((Gpu::new(device).unwrap(), pass));
        }
        let (gpu, pass) = lib.gpu.as_mut().unwrap();
        gpu.next += 1;
        for (k, i) in INPUTS[..2].iter().enumerate() {
            let t = map.texture(i.name).unwrap();
            gpu.read(k, &t, typed(t.GetDesc().Format));
        }
        let out = map.texture(c"Output").unwrap();
        gpu.write(2, &out, out.GetDesc().Format);
        gpu.bind(&list, pass);
        let [w, h] = made.to;
        let jitter = [f(c"Jitter.Offset.X"), f(c"Jitter.Offset.Y")].map(f32::to_bits);
        let consts = [
            base[0],
            base[1],
            made.from[0],
            made.from[1],
            w,
            h,
            jitter[0],
            jitter[1],
        ];
        list.SetComputeRoot32BitConstants(1, 8, consts.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(0, gpu.table(0));
        list.Dispatch(w.div_ceil(8), h.div_ceil(8), 1);
        1
    }
}

/// All of it on Windows' own software device with a stand-in for DLSS: the box and the edges must come together
/// as one picture with everything in its place, whatever the offset inside the pixel, the pixel taken
/// and where the box is; and the engine's parameters must be as they were.
#[cfg(windows)]
#[test]
fn the_two_pictures_come_together_as_one() {
    let _turn = crate::testcard::turn();
    use crate::render::tests::{committed, download, run, tex_desc, upload};
    use windows::core::w;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    const R: [u32; 2] = [742, 494];
    const O: [u32; 2] = [1280, 853];
    // One wave in so many of the made picture's pixels.
    const WAVE: f64 = 160.0;
    let wave = |place: f64| (place * std::f64::consts::TAU / WAVE).sin();

    let _turn = crate::render::tests::one_software_device();
    // SAFETY: Direct3D 12 calls on objects made here, and the stand-in's map.
    unsafe {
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
        let tex = |format, value: &dyn Fn(u32, u32) -> f32| {
            let mut data = Vec::new();
            for y in 0..R[1] {
                for x in 0..R[0] {
                    data.extend_from_slice(&value(x, y).to_le_bytes());
                }
            }
            let t = upload(&device, &queue, R[0], R[1], format, &data);
            run(&device, &queue, |list| {
                list.ResourceBarrier(&[transition(
                    &t,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    READABLE,
                )]);
            });
            t
        };
        let output = committed(
            &device,
            D3D12_HEAP_TYPE_DEFAULT,
            &tex_desc(
                O[0],
                O[1],
                DXGI_FORMAT_R16G16_FLOAT,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ),
            UAV,
        );

        *fake::LIBRARY.lock().unwrap() = Some(fake::Library::default());
        eyedlss::ORIG_CREATE.store(fake::create as *const () as usize, Ordering::SeqCst);
        eyedlss::ORIG_RELEASE.store(fake::release as *const () as usize, Ordering::SeqCst);
        let params = fake::Params::new();
        let map = Map::new(std::ptr::from_ref(&*params).cast(), true).unwrap();
        let clip = engine_clip(&camera([0.0; 3], 0.0, 0.0), 1.0);
        for (n, v) in [
            (c"Width", R[0]),
            (c"Height", R[1]),
            (c"OutWidth", O[0]),
            (c"OutHeight", O[1]),
            (c"DLSS.Render.Subrect.Dimensions.Width", R[0]),
            (c"DLSS.Render.Subrect.Dimensions.Height", R[1]),
        ] {
            map.set(n, Value::U32(v));
        }
        map.set(c"PerfQualityValue", Value::I32(0));
        map.set(c"Reset", Value::I32(0));
        map.set(CREATE_FLAGS, Value::I32(0xb));
        map.set(c"WorldToViewMatrix", Value::Pointer(clip.as_ptr() as usize));
        map.set(c"MV.Scale.X", Value::F32(-742.0));
        map.set(c"MV.Scale.Y", Value::F32(1.0));
        map.set(c"ViewToClipMatrix", Value::Pointer(clip.as_ptr() as usize));
        map.set(c"Output", Value::Resource(output.as_raw() as usize));

        let cfg = config::Config {
            dlss_center: 0.5,
            ..config::Config::DEFAULT
        };
        let mut st = FRESH;
        // (As `lens_view` moves it: off the middle.)
        st.sides[1].held = Some([0.43, 0.56]);
        let picture = Picture {
            game: 77,
            feature: Some(13),
            side: 1,
            alone: true,
            frame: None,
        };
        let motion = tex(DXGI_FORMAT_R32_FLOAT, &|_, _| 0.0);
        map.set(c"MotionVectors", Value::Resource(motion.as_raw() as usize));
        for n in [c"GBuffer.SpecularMvec", c"DLSSD.SpecularHitDistance"] {
            map.set(n, Value::Resource(motion.as_raw() as usize));
        }
        // What it cannot split is left to the game's DLSS.
        assert_eq!(st.fit(&map), Ok(Some(clip)));
        for (n, v, why) in [
            (CREATE_FLAGS, Value::I32(9), Refusal::Motion),
            (CREATE_FLAGS, Value::I32(0xf), Refusal::Motion),
            (c"ViewToClipMatrix", Value::Pointer(0), Refusal::Reflections),
            (
                c"WorldToViewMatrix",
                Value::Pointer(0),
                Refusal::Reflections,
            ),
            (
                c"DLSSD.SpecularHitDistance",
                Value::Resource(0),
                Refusal::Reflections,
            ),
            (c"DLSSD.Alpha", Value::Resource(8), Refusal::Unknown),
        ] {
            let mut e = Edits::new(&map);
            e.set(n, v);
            assert_eq!(st.fit(&map), Err(why), "{n:?}");
        }

        // (The map only has their addresses.)
        let mut given = Vec::new();
        for (n, jitter) in [
            [0.0f32, 0.0],
            [0.4, -0.45],
            [-0.3, 0.2],
            [0.1, 0.35],
            [-0.49, -0.1],
        ]
        .into_iter()
        .enumerate()
        {
            // Every point is drawn at its place plus the offset.
            let at = |i: usize, p: u32| {
                let place = (f64::from(p) + 0.5 - f64::from(jitter[i])) / f64::from(R[i]);
                wave(place * f64::from(O[i])) as f32
            };
            let color = tex(DXGI_FORMAT_R32_FLOAT, &|x, _| at(0, x));
            let depth = tex(DXGI_FORMAT_R32_TYPELESS, &|_, y| at(1, y));
            map.set(c"Color", Value::Resource(color.as_raw() as usize));
            map.set(c"Depth", Value::Resource(depth.as_raw() as usize));
            given.push((color, depth));
            map.set(c"Jitter.Offset.X", Value::F32(jitter[0]));
            map.set(c"Jitter.Offset.Y", Value::F32(jitter[1]));
            let before = params.values.lock().unwrap().clone();
            run(&device, &queue, |list| {
                let done = st.make(
                    &cfg,
                    fake::evaluate,
                    list.as_raw(),
                    &map,
                    std::ptr::null(),
                    picture,
                    GameFrame {
                        count: n as u32 + 1,
                        ..Default::default()
                    },
                    13,
                );
                assert_eq!(done, Ok(true));
            });
            // As it was; what was not there is nothing.
            for (name, v) in params.values.lock().unwrap().iter() {
                assert_eq!(before.get(name).map_or(0, |b| b.1), v.1, "{name}");
            }

            let out = download(&device, &queue, &output, UAV);
            let mut worst = (0.0f64, 0, 0);
            for y in 0..O[1] {
                for x in 0..O[0] {
                    let i = (y * O[0] + x) as usize * 4;
                    let got = [0, 2].map(|k| {
                        f64::from(eyedlss::tests::unhalf(u16::from_le_bytes([
                            out[i + k],
                            out[i + k + 1],
                        ])))
                    });
                    // (The picture's last pixels have nothing beyond them to be drawn from.)
                    if x < 4 || y < 4 || x + 4 >= O[0] || y + 4 >= O[1] {
                        continue;
                    }
                    for (g, p) in [(got[0], x), (got[1], y)] {
                        let off = (g - wave(f64::from(p) + 0.5)).abs();
                        if off > worst.0 {
                            worst = (off, x, y);
                        }
                    }
                }
            }
            // In the made picture's pixels, where the wave is steepest.
            let pixels = worst.0 * WAVE / std::f64::consts::TAU;
            println!(
                "picture {n}: worst {pixels:.3} pixels at {},{}",
                worst.1, worst.2
            );
            assert!(
                pixels < 0.25,
                "picture {n}: {pixels} pixels off at {worst:?}"
            );
        }

        // One DLSS for the edges and one for the box, each begun once.
        let s = sizes(R, O, 0.5, 1.0).unwrap();
        {
            let lib = fake::LIBRARY.lock().unwrap();
            let lib = lib.as_ref().unwrap();
            let made = |from, to| fake::Made { from, to, mode: 0 };
            assert_eq!(lib.made, [made(s.low, s.edges), made(s.given, s.made)]);
            assert_eq!(lib.ran.len(), 10);
            for (i, r) in lib.ran.iter().enumerate() {
                assert_eq!((r.handle, r.reset), (i % 2 + 1, i32::from(i < 2)));
                assert_eq!(
                    r.scale,
                    if i % 2 == 0 {
                        [-371.0, 0.5]
                    } else {
                        [-742.0, 1.0]
                    }
                );
                assert_eq!(r.specular, 0);
                // The box's camera sees about half of it: twice as large.
                let zoom = r.clip[5] / clip[5];
                let want = R[1] as f32 / [s.low[1] * 2, s.given[1]][i % 2] as f32;
                assert!((zoom - want).abs() < 1e-3, "{zoom} {want}");
            }
        }

        // NGX refuses: told, and the map is as it was all the same.
        fake::LIBRARY.lock().unwrap().as_mut().unwrap().fails = true;
        let before = params.values.lock().unwrap().clone();
        run(&device, &queue, |list| {
            let frame = GameFrame {
                count: 9,
                ..Default::default()
            };
            let done = st.make(
                &cfg,
                fake::evaluate,
                list.as_raw(),
                &map,
                std::ptr::null(),
                picture,
                frame,
                13,
            );
            assert!(done.is_err());
        });
        assert_eq!(before, *params.values.lock().unwrap());

        // Put away: let go of once no list can still use them, and not before.
        let released = || {
            fake::LIBRARY
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .released
                .clone()
        };
        st.put_away();
        for _ in 1..RETIRE_AFTER {
            st.let_go();
        }
        assert!(released().is_empty() && st.gpu.is_some());
        st.let_go();
        assert_eq!(released(), [1, 2]);
        assert!(st.gpu.is_none());
        eyedlss::ORIG_CREATE.store(0, Ordering::SeqCst);
        eyedlss::ORIG_RELEASE.store(0, Ordering::SeqCst);
        *fake::LIBRARY.lock().unwrap() = None;
    }
}
