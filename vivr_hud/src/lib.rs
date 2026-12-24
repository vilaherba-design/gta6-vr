//! VIper VR HUD: the game's HUD, made for the headset.
//!
//! In the headset the game picture covers a much wider angle than a monitor, so the HUD, drawn in
//! the picture's corners, falls outside what the eyes can see; and the center reticle means
//! nothing in VR (you aim with the gun in your hand). This mod:
//!
//! * shrinks each of the game's Scaleform movies (its HUD parts: "hud", "minimap", ...) towards the
//!   center of the picture, through the movie's ActionScript root (`root.x`, `root.y`,
//!   `root.scaleX`, `root.scaleY`), so the whole HUD comes into view at a size that reads well in
//!   the headset (`scale`, keys to change it live);
//! * hides the center reticle: a movie whose name says it is one (`hide_movies`), or a child of a
//!   movie with one of the usual names (`hide_children`).
//!
//! It is its own DLL, apart from `viper_vr`, and does not need it. Everything it does is undone
//! when it is switched off (Ctrl+Alt+Num1) or unloaded.
//!
//! The first version also writes what it finds to the log (`viper_vr_hud: movie ...` lines): the
//! game's movies, their root's place and size, the stage size, and which reticle names exist, so
//! the next version can aim at the right parts.
//!
//! | Action        | Default          | What it does                                     |
//! |---------------|------------------|--------------------------------------------------|
//! | `hud_vr`      | Ctrl+Alt+Num1    | VR HUD on / off (off = the game's own HUD)       |
//! | `hud_smaller` | Ctrl+Alt+Num2    | HUD smaller (and closer to the center)           |
//! | `hud_bigger`  | Ctrl+Alt+Num3    | HUD bigger (and further out)                     |
//! | `reticle`     | Ctrl+Alt+Num0    | Center reticle hidden / shown                    |
//! | `hud_up`      | Ctrl+Alt+Num8    | HUD a little higher                              |
//! | `hud_down`    | Ctrl+Alt+Num5    | HUD a little lower                               |
//! | `hud_probe`   | Ctrl+Alt+Num.    | Write every movie's state to the log again       |
//!
//! Settings (`[mod]` in `viper_vr_hud.toml`): `enabled` (true), `scale` (0.30: part of the
//! picture the HUD keeps, 0.10 to 1.00), `offset_y` (0.0: part of the picture height to move the
//! HUD down, negative = up), `hide_reticle` (true), `hide_movies` (names, comma separated, a movie
//! whose name contains one is taken off the screen), `hide_children` (names of children to make
//! invisible in every movie), `skip` (movies left as the game draws them), `period_ms` (16: how
//! often the places are checked; the game may put a movie back where it was).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(not(test))]
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
#[cfg(not(test))]
use core::cell::RefCell;

#[cfg(not(test))]
use viper::{Chord, Flow, Game, GameMovie, Key, Mod, MovieArg, MovieValue};

#[cfg(not(test))]
viper::register!(register);

#[cfg(not(test))]
mod panel;
#[cfg(not(test))]
mod spy;

/// Steps of `scale` for the keys.
const SCALE_STEP: f32 = 0.05;
const SCALE_MIN: f32 = 0.10;
const SCALE_MAX: f32 = 1.00;
/// Step of `offset_y` for the keys.
const OFFSET_STEP: f32 = 0.02;

/// Default names of a reticle movie (part of the name, any case).
const DEFAULT_HIDE_MOVIES: &str = "reticle,reticule,crosshair";
/// Default names of a reticle child inside a movie (exact AS3 instance names).
const DEFAULT_HIDE_CHILDREN: &str = "reticle,Reticle,RETICLE,reticule,Reticule,crosshair,Crosshair,CROSSHAIR,crosshairs,Crosshairs,reticleMC,reticle_mc,crosshairMC,crosshair_mc,weaponReticle,WeaponReticle,aimReticle,AimReticle,reticleContainer,ReticleContainer,crosshairContainer,CrosshairContainer,RETICLE_MC,reticleClip";

/// Where a root goes: scaled by `s` about the stage's center, then moved down by `dy` of the
/// stage height. `(x, y, sx, sy)` is where the game had it.
pub fn placed(
    x: f32,
    y: f32,
    sx: f32,
    sy: f32,
    w: f32,
    h: f32,
    s: f32,
    dy: f32,
    dx: f32,
) -> (f32, f32, f32, f32) {
    let (cx, cy) = (w * 0.5, h * 0.5);
    (
        cx + (x - cx) * s + dx * w,
        cy + (y - cy) * s + dy * h,
        sx * s,
        sy * s,
    )
}

/// Splits a comma separated list, trimmed, empty parts dropped.
pub fn list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().trim_matches('"'))
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

/// Whether `name` contains one of `parts` (any case).
pub fn name_matches(name: &str, parts: &[String]) -> bool {
    let n = name.to_ascii_lowercase();
    parts.iter().any(|p| n.contains(&p.to_ascii_lowercase()))
}

/// A number read from a setting (a decimal comma reads as a point).
pub fn num(s: Option<&str>, default: f32, min: f32, max: f32) -> f32 {
    s.and_then(|v| {
        v.trim()
            .trim_matches('"')
            .replace(',', ".")
            .parse::<f32>()
            .ok()
    })
    .filter(|v| v.is_finite())
    .map_or(default, |v| v.clamp(min, max))
}

/// A yes/no setting.
pub fn yes(s: Option<&str>, default: bool) -> bool {
    match s
        .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
        .as_deref()
    {
        Some("true" | "1" | "si" | "sí" | "yes" | "on" | "verdadero") => true,
        Some("false" | "0" | "no" | "off" | "falso") => false,
        _ => default,
    }
}

#[cfg(not(test))]
mod live {
    use super::*;
    use alloc::format;

    /// A child of a movie's root that the mod found by name.
    pub struct Kid {
        pub path: String,
        pub orig: (f32, f32, f32, f32),
        pub set: Option<(f32, f32, f32, f32)>,
        pub resets: u32,
    }

    /// Names tried first when looking for a root's children.
    const KID_NAMES: &str = "content,Content,CONTENT,container,Container,mc,MC,main,Main,main_mc,mainMC,hud,HUD,hud_mc,hudMC,holder,Holder,layout,Layout,canvas,Canvas,safeZone,SafeZone,safezone,safeArea,SafeArea,safe_area,components,Components,modules,Modules,elements,Elements,widgets,Widgets,cash,Cash,money,Money,wallet,Wallet,minimap,Minimap,radar,Radar,notifications,Notifications,feed,Feed,wanted,Wanted,weapon,Weapon,ammo,Ammo,health,Health,topRight,TopRight,top_right,topLeft,TopLeft,bottomLeft,BottomLeft,bottomRight,BottomRight,center,Center,TL,TR,BL,BR,bg,background,Background,root,hudContainer,HudContainer,mainContainer,MainContainer,contentContainer,ContentContainer";
    /// instanceN names tried, and how many per movie per tick.
    const KID_MAX: u32 = 4000;
    const KID_PER_TICK: u32 = 200;

    /// Looks for more of the root's children (a slice of the search per call).
    fn kid_search(g: &Game<'_>, m: &GameMovie, s: &mut Seen) {
        if s.kid_done {
            return;
        }
        let mut names: Vec<String> = Vec::new();
        if s.kid_next == 0 {
            names = list(KID_NAMES);
            s.kid_next = 1;
        } else {
            let end = (s.kid_next + KID_PER_TICK).min(KID_MAX + 1);
            for n in s.kid_next..end {
                names.push(format!("instance{n}"));
            }
            s.kid_next = end;
        }
        for n in names {
            let path = format!("root.{n}");
            if !matches!(g.game_movie_get(m, &path), Ok(MovieValue::Other(_))) {
                continue;
            }
            let p = |q: &str| show(&g.game_movie_get(m, &format!("{path}.{q}")));
            let (Some(x), Some(y), Some(sx), Some(sy)) = (
                read(g, m, &format!("{path}.x")),
                read(g, m, &format!("{path}.y")),
                read(g, m, &format!("{path}.scaleX")),
                read(g, m, &format!("{path}.scaleY")),
            ) else {
                viper::log!(
                    "vivr_hud: movie \"{}\"({}) has {} (not a display object)",
                    s.name,
                    s.order,
                    path
                );
                continue;
            };
            viper::log!(
                "vivr_hud: movie \"{}\"({}) child {}: x {:.1} y {:.1} scale {:.3}/{:.3} width {} height {} children {} visible {} parent {}",
                s.name, s.order, path, x, y, sx, sy, p("width"), p("height"), p("numChildren"), p("visible"), p("parent.name")
            );
            if !s.kids.iter().any(|k| k.path == path) {
                s.kids.push(Kid {
                    path,
                    orig: (x, y, sx, sy),
                    set: None,
                    resets: 0,
                });
            }
        }
        if s.kid_next > KID_MAX {
            s.kid_done = true;
            viper::log!(
                "vivr_hud: movie \"{}\"({}) children search done: root has {} children, found {}: {:?}",
                s.name, s.order, show(&g.game_movie_get(m, "root.numChildren")), s.kids.len(),
                s.kids.iter().map(|k| k.path.as_str()).collect::<Vec<_>>()
            );
        }
    }

    fn kid_set(g: &Game<'_>, m: &GameMovie, path: &str, v: (f32, f32, f32, f32)) -> bool {
        let a = g
            .game_movie_set(m, &format!("{path}.x"), MovieArg::Num(v.0 as f64))
            .is_ok();
        let b = g
            .game_movie_set(m, &format!("{path}.y"), MovieArg::Num(v.1 as f64))
            .is_ok();
        let c = g
            .game_movie_set(m, &format!("{path}.scaleX"), MovieArg::Num(v.2 as f64))
            .is_ok();
        let d = g
            .game_movie_set(m, &format!("{path}.scaleY"), MovieArg::Num(v.3 as f64))
            .is_ok();
        a && b && c && d
    }

    /// One of the game's movies the mod has touched.
    pub struct Seen {
        pub component: usize,
        pub name: String,
        /// The stage size its root is placed in (0 = unknown: the movie is left alone).
        pub w: f32,
        pub h: f32,
        /// Where the game had the root.
        pub orig: (f32, f32, f32, f32),
        /// What the mod set last (None = nothing set).
        pub set: Option<(f32, f32, f32, f32)>,
        /// Reticle children found in it (paths).
        pub reticles: Vec<String>,
        /// How many times the game put the root back.
        pub resets: u32,
        /// Put back by the game since the last summary.
        pub window: u32,
        pub order: i32,
        pub logged: bool,
        /// The view's place and size as the game had them (pos[4], size[2], scaled size[2]).
        pub view_orig: Option<[f32; 8]>,
        /// What the mod wrote to the view last.
        pub view_set: Option<[f32; 8]>,
        pub view_resets: u32,
        /// The depth the mod set last (None = none).
        pub z_set: Option<f32>,
        pub z_resets: u32,
        /// The root's perspective angle as the game had it, once we changed it.
        pub fov_orig: Option<f32>,
        /// The path to the perspective angle was walked safely once (false = not yet / failed).
        pub fov_ok: bool,
        pub fov_tried: bool,
        /// Search for the root's children by name: next instanceN to try (0 = common names first).
        pub kid_next: u32,
        pub kid_done: bool,
        /// Children found, each moved by the "kids" method.
        pub kids: Vec<Kid>,
        pub fov_logged: u32,
        /// (0.2.4) When it was first seen (ms).
        pub born_ms: u64,
    }

    pub struct State {
        pub on: bool,
        pub scale: f32,
        pub offset_y: f32,
        /// Part of the picture width to move the HUD right (negative = left).
        pub offset_x: f32,
        pub hide_reticle: bool,
        pub hide_movies: Vec<String>,
        pub hide_children: Vec<String>,
        pub skip: Vec<String>,
        pub seen: Vec<Seen>,
        /// Reticle movies the mod took off the screen (to put back).
        pub hidden: Vec<GameMovie>,
        pub probe_all: bool,
        /// The VR host shows the interface on its own panel (the HUD is left as it is).
        pub on_panel: bool,
        /// (0.2.3) The headset shows the flat screen.
        pub flat: bool,
        /// (0.2.4) When the movies were last to be left alone (ms).
        pub left_alone_ms: u64,
        /// Ticks since the last summary, and when it was (ms).
        pub ticks: u32,
        pub last_summary_ms: u64,
        /// 0 = move each movie's ActionScript root; 1..3 = experiments that move the movie's
        /// view (where the game draws it) instead.
        pub view_mode: u8,
        /// Diagnostic: note the game's native calls into its movies (spy.rs).
        pub spy: bool,
        /// true = shrink by pushing the root back in depth (`root.z`, perspective towards the
        /// stage center), which the game's layout does not undo; false = `root.x/y/scaleX/scaleY`.
        pub use_z: bool,
        /// true = move the root's children instead of the root (the game resets only the root).
        pub use_kids: bool,
        /// Look for the roots' children by name (setting `kid_search`, default off).
        pub kid_search: bool,
        /// The perspective's focal length as measured in the game (None = not yet).
        pub focal: Option<f32>,
        /// Test: a fixed depth instead of the computed one (0 = computed); Ctrl+Alt+Num9 steps it.
        pub z_fixed: f32,
        /// Test: the roots' perspective angle in degrees (0 = the game's); Ctrl+Alt+NumDecimal steps it.
        pub fov: f32,
        /// Each movie's AS3 root, for naming the spy's notes.
        pub roots: Vec<(usize, String)>,
    }

    fn as_f32(v: &MovieValue) -> Option<f32> {
        match v {
            MovieValue::Num(n) => Some(*n as f32),
            MovieValue::Int(n) => Some(*n as f32),
            MovieValue::UInt(n) => Some(*n as f32),
            _ => None,
        }
    }

    fn read(g: &Game<'_>, m: &GameMovie, path: &str) -> Option<f32> {
        g.game_movie_get(m, path).ok().as_ref().and_then(as_f32)
    }

    fn show(v: &Result<MovieValue, viper::Error>) -> String {
        match v {
            Ok(MovieValue::Num(n)) => format!("{n:.2}"),
            Ok(MovieValue::Int(n)) => format!("{n}"),
            Ok(MovieValue::UInt(n)) => format!("{n}"),
            Ok(MovieValue::Bool(b)) => format!("{b}"),
            Ok(MovieValue::Str(s)) => format!("\"{s}\""),
            Ok(MovieValue::Undefined) => String::from("undef"),
            Ok(MovieValue::Null) => String::from("null"),
            Ok(MovieValue::Other(t)) => format!("obj{t}"),
            Err(e) => format!("err({e:?})"),
        }
    }

    fn set4(g: &Game<'_>, m: &GameMovie, v: (f32, f32, f32, f32)) -> bool {
        let a = g
            .game_movie_set(m, "root.x", MovieArg::Num(v.0 as f64))
            .is_ok();
        let b = g
            .game_movie_set(m, "root.y", MovieArg::Num(v.1 as f64))
            .is_ok();
        let c = g
            .game_movie_set(m, "root.scaleX", MovieArg::Num(v.2 as f64))
            .is_ok();
        let d = g
            .game_movie_set(m, "root.scaleY", MovieArg::Num(v.3 as f64))
            .is_ok();
        a && b && c && d
    }

    /// Reads a value at an address the game owns (checked non-zero by the caller).
    fn peek<T: Copy>(at: usize) -> T {
        // SAFETY: `at` is inside a live game object (the movie component or its view).
        unsafe { core::ptr::read_unaligned(at as *const T) }
    }

    /// Writes the floats of the component and of its view to the log (to find the view's
    /// place and size on the screen, which the game's renderer may use).
    fn dump(m: &GameMovie) {
        let comp = m.component;
        if comp == 0 {
            return;
        }
        let row = |base: usize, from: usize, to: usize| {
            let mut out = String::new();
            let mut at = from;
            while at < to {
                let bits: u32 = peek(base + at);
                let f = f32::from_bits(bits);
                if bits == 0 {
                    out.push_str(" 0");
                } else if f.is_finite() && f.abs() > 1e-4 && f.abs() < 1e6 {
                    out.push_str(&format!(" {f:.3}"));
                } else {
                    out.push_str(&format!(" #{bits:08x}"));
                }
                at += 4;
            }
            out
        };
        viper::log!(
            "vivr_hud: dump \"{}\"({}) comp {:#x} +0..+208:{}",
            m.name,
            m.order,
            comp,
            row(comp, 0, 208)
        );
        let view: usize = peek(comp + 120);
        if view != 0 && view > 0x10000 {
            viper::log!(
                "vivr_hud: dump \"{}\"({}) view {:#x} +0..+256:{}",
                m.name,
                m.order,
                view,
                row(view, 0, 256)
            );
            viper::log!(
                "vivr_hud: dump \"{}\"({}) view +256..+512:{}",
                m.name,
                m.order,
                row(view, 256, 512)
            );
        }
    }

    /// Offset of the view's place and size: pos[4], size[2], scaled size[2] (as the view request).
    const VIEW_RECT: usize = 0x90;

    fn view_of(comp: usize) -> usize {
        if comp == 0 {
            return 0;
        }
        let v: usize = peek(comp + 120);
        if v > 0x10000 {
            v
        } else {
            0
        }
    }

    /// Depth used to measure the perspective.
    const Z_PROBE: f32 = 1000.0;

    /// Depth that draws a root at `scale` of its size with focal length `focal`.
    pub fn z_for(scale: f32, focal: f32) -> f32 {
        focal * (1.0 / scale.max(0.05) - 1.0)
    }

    /// Perspective angles the mod can set, with 1/tan(angle/2) for each (no float trig here).
    pub const FOVS: [(f32, f32); 5] = [
        (0.0, 0.0),
        (90.0, 1.0),
        (120.0, 0.577_350_3),
        (150.0, 0.267_949_2),
        (170.0, 0.087_488_66),
    ];
    const FOV_PATH: &str = "root.transform.perspectiveProjection.fieldOfView";

    /// Focal length for a stage `w` wide at angle `fov` (one of FOVS), if known.
    pub fn focal_for(fov: f32, w: f32) -> Option<f32> {
        FOVS.iter()
            .find(|f| f.0 == fov && f.0 > 0.0)
            .map(|f| w * 0.5 * f.1)
    }

    /// Reads the root's perspective angle; the first time per movie, walks the path one step at
    /// a time and logs before each step (to see which step a crash comes at).
    fn fov_read(g: &Game<'_>, m: &GameMovie, s: &mut Seen) -> Option<f32> {
        if s.fov_ok {
            return read(g, m, FOV_PATH);
        }
        if s.fov_tried {
            return None;
        }
        s.fov_tried = true;
        let mut path = String::from("root");
        for step in ["transform", "perspectiveProjection"] {
            path.push('.');
            path.push_str(step);
            viper::log!(
                "vivr_hud: movie \"{}\"({}) reading {} ...",
                s.name,
                s.order,
                path
            );
            let v = g.game_movie_get(m, &path);
            viper::log!("vivr_hud: ... {} = {}", path, show(&v));
            if !matches!(v, Ok(MovieValue::Other(_))) {
                return None;
            }
        }
        viper::log!(
            "vivr_hud: movie \"{}\"({}) reading {} ...",
            s.name,
            s.order,
            FOV_PATH
        );
        let v = g.game_movie_get(m, FOV_PATH);
        viper::log!("vivr_hud: ... {} = {}", FOV_PATH, show(&v));
        let f = v.ok().as_ref().and_then(as_f32);
        s.fov_ok = f.is_some();
        f
    }

    /// The AS3 root of a movie (0 if not there yet).
    fn root_of(comp: usize) -> usize {
        let v = view_of(comp);
        if v == 0 {
            return 0;
        }
        let movie: usize = peek(v + 192);
        if movie < 0x10000 {
            return 0;
        }
        let root: usize = peek(movie + 24);
        if root < 0x10000 {
            0
        } else {
            root
        }
    }

    fn name_of(roots: &[(usize, String)], r: usize) -> String {
        roots
            .iter()
            .find(|(x, _)| *x == r)
            .map_or_else(|| format!("root {r:#x}"), |(_, n)| n.clone())
    }

    fn view_read(view: usize) -> [f32; 8] {
        let mut out = [0f32; 8];
        for (i, o) in out.iter_mut().enumerate() {
            *o = peek(view + VIEW_RECT + 4 * i);
        }
        out
    }

    fn view_write(view: usize, v: &[f32; 8]) {
        for (i, f) in v.iter().enumerate() {
            // SAFETY: the view is a live game object; these are its own place/size floats.
            unsafe { core::ptr::write_unaligned((view + VIEW_RECT + 4 * i) as *mut f32, *f) };
        }
    }

    /// The view's rectangle for an experiment: `o` as the game had it, kept part `s`, moved down `dy`.
    pub fn view_want(mode: u8, o: &[f32; 8], s: f32, dy: f32) -> [f32; 8] {
        let (w, h) = (o[4], o[5]);
        let (nw, nh) = (w * s, h * s);
        let (x0, y0) = ((w - nw) * 0.5, (h - nh) * 0.5 + dy * h);
        let mut v = *o;
        match mode {
            1 => {
                v[0] = x0;
                v[1] = y0;
                v[4] = nw;
                v[5] = nh;
                v[6] = nw;
                v[7] = nh;
            }
            2 => {
                v[0] = x0;
                v[1] = y0;
                v[6] = nw;
                v[7] = nh;
            }
            3 => {
                v[0] = x0;
                v[1] = y0;
                v[2] = x0 + nw;
                v[3] = y0 + nh;
            }
            _ => {}
        }
        v
    }

    /// Puts every view back as the game had it.
    pub fn restore_views(st: &mut State) {
        for s in st.seen.iter_mut() {
            if let (Some(o), Some(_)) = (s.view_orig, s.view_set) {
                let v = view_of(s.component);
                if v != 0 {
                    view_write(v, &o);
                }
            }
            s.view_set = None;
        }
    }

    /// Writes one movie's state to the log.
    fn probe(g: &Game<'_>, m: &GameMovie, st: &State) {
        let p = |path: &str| show(&g.game_movie_get(m, path));
        viper::log!(
            "vivr_hud: movie \"{}\" order {} comp {:#x} | root x {} y {} scaleX {} scaleY {} width {} height {} visible {} children {} name {} | stage {}x{} | loader {}x{} | view {}x{}",
            m.name,
            m.order,
            m.component,
            p("root.x"),
            p("root.y"),
            p("root.scaleX"),
            p("root.scaleY"),
            p("root.width"),
            p("root.height"),
            p("root.visible"),
            p("root.numChildren"),
            p("root.name"),
            p("root.stage.stageWidth"),
            p("root.stage.stageHeight"),
            p("root.loaderInfo.width"),
            p("root.loaderInfo.height"),
            p("root.stage.fullScreenWidth"),
            p("root.stage.fullScreenHeight"),
        );
        dump(m);
        let mut found = String::new();
        for c in &st.hide_children {
            let r = g.game_movie_get(m, &format!("root.{c}"));
            if let Ok(MovieValue::Other(_)) = r {
                found.push_str(&format!(
                    " {c}(visible {})",
                    p(&format!("root.{c}.visible"))
                ));
            }
        }
        if !found.is_empty() {
            viper::log!("vivr_hud: movie \"{}\" reticle children:{}", m.name, found);
        }
    }

    /// Puts every touched movie back as the game had it, and the hidden ones back on screen.
    pub fn restore(g: &Game<'_>, st: &mut State) {
        let movies = g.game_movies();
        for s in st.seen.iter_mut() {
            if let Some(m) = movies.iter().find(|m| m.component == s.component) {
                if s.set.is_some() && !set4(g, m, s.orig) {
                    // Kept marked: tried again on the next tick.
                    continue;
                }
                if s.z_set.is_some() {
                    let _ = g.game_movie_set(m, "root.z", MovieArg::Num(0.0));
                }
                for k in s.kids.iter_mut() {
                    if k.set.take().is_some() {
                        kid_set(g, m, &k.path, k.orig);
                    }
                }
                for r in &s.reticles {
                    let _ = g.game_movie_set(m, &format!("{r}.visible"), MovieArg::Bool(true));
                }
            }
            s.set = None;
            s.z_set = None;
        }
        for m in st.hidden.drain(..) {
            let _ = g.show_game_movie(&m);
        }
        restore_views(st);
        spy::uninstall();
    }

    /// (0.2.4) Without the panel for this long, the movies are moved.
    const SETTLE_MS: u64 = 1500;
    /// (0.2.4) A movie is not read before it is this old.
    const BORN_MS: u64 = 400;
    /// Build 1.0.2.1: 1 while the game's own menu (its map too) is open. Found by comparing the
    /// game's data with the menu open and closed, three times each (as in `vivr`, synced.rs).
    const MENU_OPEN_RVA: usize = 0x099A_815A;

    /// Whether the game's menu or map is open.
    fn game_paused() -> bool {
        let base = viper_rt::hooks::game_base();
        base != 0
            && viper_rt::sys::query(base + MENU_OPEN_RVA).is_some_and(|r| r.readable())
            // SAFETY: just checked readable; a byte of the game's own data.
            && unsafe { core::ptr::read_volatile((base + MENU_OPEN_RVA) as *const u8) == 1 }
    }

    pub fn tick(g: &Game<'_>, st: &mut State) {
        if !st.on {
            return;
        }
        let movies = g.game_movies();
        let probe_all = core::mem::take(&mut st.probe_all);
        // The host shows the interface on its own panel: the HUD stays as the game draws it.
        let flat = panel::flat();
        let on_panel = flat || panel::shown();
        if flat != st.flat {
            st.flat = flat;
            viper::log!(
                "vivr_hud: the headset shows {}",
                if flat {
                    "the flat screen: the interface goes back to the game's size"
                } else {
                    "the view around the head: the interface goes to the middle"
                }
            );
        } else if on_panel != st.on_panel {
            if on_panel {
                viper::log!("vivr_hud: the VR host shows the interface on its own panel: the HUD is left as the game draws it (only the reticle is hidden)");
            } else {
                viper::log!("vivr_hud: no interface panel in the headset: the HUD is moved and shrunk again");
            }
        }
        st.on_panel = on_panel;
        let now = g.now_ms();
        if on_panel {
            st.left_alone_ms = now;
        }
        // (0.2.4) Only movies that have to be moved are touched. Reading a movie's root while the
        // game's interface threads take that movie down closed the game (leaving the map, about
        // one time in five): on the panel and on the flat screen there is nothing to move, so
        // what was moved is put back once and the movies are left alone. The panel comes and
        // goes for a moment when VR starts: nothing is moved until it has been away a while.
        if now.saturating_sub(st.left_alone_ms) < SETTLE_MS && !probe_all {
            if st.seen.iter().any(|s| {
                s.set.is_some()
                    || s.z_set.is_some()
                    || s.view_set.is_some()
                    || s.kids.iter().any(|k| k.set.is_some())
            }) || !st.hidden.is_empty()
            {
                restore(g, st);
            }
            st.seen.retain(|s| s.set.is_some());
            return;
        }
        let paused = game_paused();
        st.roots = movies
            .iter()
            .map(|m| (root_of(m.component), format!("{}({})", m.name, m.order)))
            .collect();
        let roots_now = st.roots.clone();
        let mut focal = st.focal;
        let mut new_focal: Option<f32> = None;
        if st.spy && !spy::installed() {
            if let Some((r, n)) = st
                .roots
                .iter()
                .find(|(r, n)| *r != 0 && n.starts_with("hud("))
            {
                match spy::install(*r) {
                    Ok(()) => viper::log!(
                        "vivr_hud: spy on the movies' Invoke/SetVariable installed (through {n})"
                    ),
                    Err(e) => {
                        viper::log!("vivr_hud: spy not installed: {e}");
                        st.spy = false;
                    }
                }
            }
        }
        for m in &movies {
            // Reticle movies: off the screen (the game may put them back; done again each tick).
            if st.hide_reticle && name_matches(&m.name, &st.hide_movies) {
                if !st.hidden.iter().any(|h| h.component == m.component) {
                    viper::log!("vivr_hud: movie \"{}\" hidden (reticle)", m.name);
                    st.hidden.push(m.clone());
                }
                g.hide_game_movie(m);
                continue;
            }
            let idx = match st.seen.iter().position(|s| s.component == m.component) {
                Some(i) => i,
                None => {
                    st.seen.push(Seen {
                        component: m.component,
                        name: m.name.clone(),
                        w: 0.0,
                        h: 0.0,
                        orig: (0.0, 0.0, 1.0, 1.0),
                        set: None,
                        reticles: Vec::new(),
                        resets: 0,
                        window: 0,
                        order: m.order,
                        logged: false,
                        view_orig: None,
                        view_set: None,
                        view_resets: 0,
                        z_set: None,
                        z_resets: 0,
                        fov_orig: None,
                        fov_ok: false,
                        fov_tried: false,
                        kid_next: 0,
                        kid_done: false,
                        kids: Vec::new(),
                        fov_logged: 0,
                        born_ms: now,
                    });
                    st.seen.len() - 1
                }
            };
            // (0.2.4) A movie just made is left to the game for a moment, and with the game's menu
            // open a movie already placed is not read again: the menu's movies go away at any time.
            let known = &st.seen[idx];
            if !probe_all
                && (now.saturating_sub(known.born_ms) < BORN_MS
                    || paused && (known.set.is_some() || known.z_set.is_some()))
            {
                continue;
            }
            // Not ready yet (no ActionScript root): try on a later tick.
            let (Some(x), Some(y), Some(sx), Some(sy)) = (
                read(g, m, "root.x"),
                read(g, m, "root.y"),
                read(g, m, "root.scaleX"),
                read(g, m, "root.scaleY"),
            ) else {
                continue;
            };
            if !st.seen[idx].logged || probe_all {
                probe(g, m, st);
                let s = &mut st.seen[idx];
                s.logged = true;
                s.w = read(g, m, "root.stage.stageWidth").unwrap_or(0.0);
                s.h = read(g, m, "root.stage.stageHeight").unwrap_or(0.0);
                s.reticles = st
                    .hide_children
                    .iter()
                    .filter(|c| {
                        matches!(
                            g.game_movie_get(m, &format!("root.{c}")),
                            Ok(MovieValue::Other(_))
                        )
                    })
                    .map(|c| format!("root.{c}"))
                    .collect();
            }
            let skip = name_matches(&m.name, &st.skip);
            let st_kid_search = st.kid_search;
            let dx = st.offset_x;
            let (scale, dy, hide_ret, view_mode, use_z, z_fixed, fov, use_kids) = (
                st.scale,
                st.offset_y,
                st.hide_reticle,
                st.view_mode,
                st.use_z,
                st.z_fixed,
                st.fov,
                st.use_kids,
            );
            let _ = dy;
            let s = &mut st.seen[idx];
            for r in &s.reticles {
                let _ = g.game_movie_set(m, &format!("{r}.visible"), MovieArg::Bool(!hide_ret));
            }
            if on_panel {
                // Everything back where the game has it.
                if s.set.take().is_some() {
                    set4(g, m, s.orig);
                }
                if s.z_set.take().is_some() {
                    let _ = g.game_movie_set(m, "root.z", MovieArg::Num(0.0));
                }
                for k in s.kids.iter_mut() {
                    if k.set.take().is_some() {
                        kid_set(g, m, &k.path, k.orig);
                    }
                }
                continue;
            }
            if skip || s.w < 100.0 || s.h < 100.0 {
                continue;
            }
            if (st_kid_search || use_kids) && matches!(s.order, 0 | 1 | 10) {
                kid_search(g, m, s);
            }
            if use_kids {
                // The root as the game has it; its children are moved instead.
                if s.set.is_some() {
                    set4(g, m, s.orig);
                    s.set = None;
                }
                if s.z_set.take().is_some() {
                    let _ = g.game_movie_set(m, "root.z", MovieArg::Num(0.0));
                }
                let (w, h, name, order) = (s.w, s.h, s.name.clone(), s.order);
                let mut window = 0;
                for k in s.kids.iter_mut() {
                    let (Some(kx), Some(ky), Some(ksx), Some(ksy)) = (
                        read(g, m, &format!("{}.x", k.path)),
                        read(g, m, &format!("{}.y", k.path)),
                        read(g, m, &format!("{}.scaleX", k.path)),
                        read(g, m, &format!("{}.scaleY", k.path)),
                    ) else {
                        continue;
                    };
                    let now = (kx, ky, ksx, ksy);
                    if let Some(v) = k.set {
                        if (v.0 - kx).abs() > 0.5
                            || (v.1 - ky).abs() > 0.5
                            || (v.2 - ksx).abs() > 1e-3
                            || (v.3 - ksy).abs() > 1e-3
                        {
                            k.orig = now;
                            k.resets += 1;
                            window += 1;
                            if k.resets <= 40 || k.resets % 100 == 0 {
                                viper::log!("vivr_hud: movie \"{}\"({}) child {} put back by the game ({} times): x {:.1} y {:.1} scale {:.3}/{:.3}", name, order, k.path, k.resets, kx, ky, ksx, ksy);
                            }
                        }
                    } else {
                        k.orig = now;
                    }
                    let want = placed(k.orig.0, k.orig.1, k.orig.2, k.orig.3, w, h, scale, dy, dx);
                    if k.set != Some(want) || now != want {
                        if kid_set(g, m, &k.path, want) {
                            if k.set.is_none() {
                                viper::log!("vivr_hud: movie \"{}\"({}) child {} placed: x {:.1} y {:.1} scale {:.3} -> x {:.1} y {:.1} scale {:.3}", name, order, k.path, k.orig.0, k.orig.1, k.orig.2, want.0, want.1, want.2);
                            }
                            k.set = Some(want);
                        }
                    }
                }
                s.window += window;
                continue;
            }
            // Children back where the game had them when another method runs.
            for k in s.kids.iter_mut() {
                if k.set.take().is_some() {
                    kid_set(g, m, &k.path, k.orig);
                }
            }
            if use_z {
                // The root's x/y/scale as the game has them; only its depth is ours.
                if s.set.is_some() {
                    set4(g, m, s.orig);
                    s.set = None;
                }
                // Test: a wider perspective, so a small depth shrinks the HUD more.
                let fov_focal = if fov > 0.0 { focal_for(fov, s.w) } else { None };
                // 0.1.7 closed the game reading this path while it was not set: read it only when
                // asked for, one step at a time, with a note before each step.
                let now_fov = if fov > 0.0 { fov_read(g, m, s) } else { None };
                if fov > 0.0 && s.fov_ok {
                    if now_fov.map_or(true, |f| (f - fov).abs() > 0.05) {
                        if s.fov_orig.is_none() {
                            s.fov_orig = now_fov;
                        }
                        let w_before = read(g, m, "root.width");
                        let ok = g
                            .game_movie_set(m, FOV_PATH, MovieArg::Num(fov as f64))
                            .is_ok();
                        let after = read(g, m, FOV_PATH);
                        if s.fov_logged < 6 || s.order == 10 && s.fov_logged < 40 {
                            s.fov_logged += 1;
                            viper::log!(
                                "vivr_hud: movie \"{}\"({}) perspective angle {:?} -> {} (set ok {}), reads now {:?}; width {:?} -> {}",
                                s.name, s.order, now_fov, fov, ok, after, w_before, show(&g.game_movie_get(m, "root.width"))
                            );
                        }
                    }
                } else if let Some(f) = s.fov_orig.take() {
                    let _ = g.game_movie_set(m, FOV_PATH, MovieArg::Num(f as f64));
                    viper::log!(
                        "vivr_hud: movie \"{}\"({}) perspective angle back to {}",
                        s.name,
                        s.order,
                        f
                    );
                }
                if fov_focal.is_none() && focal.is_none() && z_fixed <= 0.0 {
                    // Measure the perspective once: the root's width flat, then at a known depth.
                    let w0 = read(g, m, "root.width").unwrap_or(0.0);
                    if w0 > 100.0 && read(g, m, "root.z").map_or(false, |z| z.abs() < 0.5) {
                        let _ = g.game_movie_set(m, "root.z", MovieArg::Num(Z_PROBE as f64));
                        let w1 = read(g, m, "root.width").unwrap_or(0.0);
                        let _ = g.game_movie_set(m, "root.z", MovieArg::Num(0.0));
                        if w1 > 0.0 && w1 < w0 {
                            let f = Z_PROBE * w1 / (w0 - w1);
                            viper::log!("vivr_hud: perspective measured on \"{}\"({}): width {:.1} flat, {:.1} at z {:.0} -> focal length {:.1}", s.name, s.order, w0, w1, Z_PROBE, f);
                            focal = Some(f);
                            new_focal = Some(f);
                        }
                    }
                    if focal.is_none() {
                        continue;
                    }
                }
                let want = if z_fixed > 0.0 {
                    z_fixed
                } else {
                    z_for(scale, fov_focal.or(focal).unwrap_or(1.0))
                };
                let now_z = read(g, m, "root.z");
                if let (Some(z0), Some(nz)) = (s.z_set, now_z) {
                    if (z0 - nz).abs() > 0.5 {
                        s.z_resets += 1;
                        s.window += 1;
                        if s.z_resets <= 20 || s.z_resets % 100 == 0 {
                            viper::log!("vivr_hud: movie \"{}\"({}) depth put back by the game ({} times): z {:.1}", s.name, s.order, s.z_resets, nz);
                        }
                    }
                }
                if now_z.map_or(true, |nz| (nz - want).abs() > 0.5) || s.z_set != Some(want) {
                    if g.game_movie_set(m, "root.z", MovieArg::Num(want as f64))
                        .is_ok()
                    {
                        if s.z_set.is_none() || s.order == 10 {
                            viper::log!(
                                "vivr_hud: movie \"{}\"({}) pushed back: z {:.0} (scale {:.2}), was {:?}; root x {:.1} y {:.1} w {} h {}",
                                s.name, s.order, want, scale, now_z, x, y,
                                show(&g.game_movie_get(m, "root.width")), show(&g.game_movie_get(m, "root.height"))
                            );
                        }
                        s.z_set = Some(want);
                    }
                }
                continue;
            } else if s.z_set.take().is_some() {
                let _ = g.game_movie_set(m, "root.z", MovieArg::Num(0.0));
            }
            if view_mode != 0 {
                // Experiment: the root as the game has it, the view moved instead.
                if s.set.is_some() {
                    set4(g, m, s.orig);
                    s.set = None;
                }
                let v = view_of(m.component);
                if v == 0 {
                    continue;
                }
                let now_v = view_read(v);
                let orig = match (s.view_orig, s.view_set) {
                    (None, _) => {
                        s.view_orig = Some(now_v);
                        now_v
                    }
                    (Some(o), Some(set)) if set != now_v => {
                        s.view_resets += 1;
                        if s.view_resets <= 5 || s.view_resets % 100 == 0 {
                            viper::log!(
                                "vivr_hud: view of \"{}\"({}) changed by the game ({} times): {:?}",
                                s.name,
                                s.order,
                                s.view_resets,
                                now_v
                            );
                        }
                        let _ = o;
                        s.view_orig = Some(now_v);
                        now_v
                    }
                    (Some(o), _) => o,
                };
                let want = view_want(view_mode, &orig, scale, dy);
                if s.view_set != Some(want) {
                    if s.view_set.is_none() {
                        viper::log!(
                            "vivr_hud: view of \"{}\"({}) mode {}: {:?} -> {:?}",
                            s.name,
                            s.order,
                            view_mode,
                            orig,
                            want
                        );
                    }
                    view_write(v, &want);
                    s.view_set = Some(want);
                }
                continue;
            }
            // Did the game move the root since we set it? Then what it has now is its own place.
            let now_at = (x, y, sx, sy);
            match s.set {
                None => s.orig = now_at,
                Some(v) => {
                    let off = (v.0 - x).abs() > 0.5
                        || (v.1 - y).abs() > 0.5
                        || (v.2 - sx).abs() > 1e-3
                        || (v.3 - sy).abs() > 1e-3;
                    if off {
                        s.orig = now_at;
                        s.resets += 1;
                        s.window += 1;
                        if s.resets <= 40 || s.resets % 100 == 0 {
                            viper::log!(
                                "vivr_hud: movie \"{}\"({}) put back by the game ({} times): x {:.1} y {:.1} scale {:.3}/{:.3}; last native calls:{}",
                                s.name, s.order, s.resets, x, y, sx, sy,
                                if spy::installed() { spy::recent(&|r| name_of(&roots_now, r), 10) } else { String::new() }
                            );
                        }
                    }
                }
            }
            let want = placed(
                s.orig.0, s.orig.1, s.orig.2, s.orig.3, s.w, s.h, scale, dy, dx,
            );
            if s.set != Some(want) || s.set.map_or(true, |v| v != now_at) {
                if set4(g, m, want) {
                    if s.set.is_none() {
                        viper::log!(
                            "vivr_hud: movie \"{}\" placed: stage {:.0}x{:.0}, root x {:.1} y {:.1} scale {:.3} -> x {:.1} y {:.1} scale {:.3}",
                            s.name, s.w, s.h, s.orig.0, s.orig.1, s.orig.2, want.0, want.1, want.2
                        );
                    }
                    s.set = Some(want);
                }
            }
        }
        if let Some(f) = new_focal {
            st.focal = Some(f);
        }
        st.ticks += 1;
        let now_ms = g.now_ms();
        if now_ms.saturating_sub(st.last_summary_ms) >= 10_000 {
            let mut line = String::new();
            for s in st.seen.iter_mut() {
                if s.window > 0 {
                    line.push_str(&format!(" {}({})={}", s.name, s.order, s.window));
                }
                s.window = 0;
            }
            viper::log!(
                "vivr_hud: last {:.1} s: {} ticks, scale {:.2}, put back by the game:{}",
                now_ms.saturating_sub(st.last_summary_ms) as f32 / 1000.0,
                st.ticks,
                st.scale,
                if line.is_empty() {
                    String::from(" none")
                } else {
                    line
                }
            );
            if spy::installed() {
                let roots = st.roots.clone();
                for l in spy::report(&|r| name_of(&roots, r)) {
                    viper::log!("vivr_hud: spy: {l}");
                }
            }
            st.ticks = 0;
            st.last_summary_ms = now_ms;
        }
    }

    pub fn register(m: &mut Mod) {
        m.author("Axel")
            .description("VR: HUD al centro y mas pequeno, sin cruceta (Ctrl+Alt+Num1)");
        let st = State {
            on: yes(m.setting("enabled"), true),
            scale: num(m.setting("scale"), 0.30, SCALE_MIN, SCALE_MAX),
            offset_y: num(m.setting("offset_y"), 0.0, -0.5, 0.5),
            offset_x: num(m.setting("offset_x"), 0.0, -0.5, 0.5),
            hide_reticle: yes(m.setting("hide_reticle"), true),
            hide_movies: list(m.setting("hide_movies").unwrap_or(DEFAULT_HIDE_MOVIES)),
            hide_children: list(m.setting("hide_children").unwrap_or(DEFAULT_HIDE_CHILDREN)),
            skip: list(m.setting("skip").unwrap_or("")),
            seen: Vec::new(),
            hidden: Vec::new(),
            on_panel: false,
            flat: false,
            left_alone_ms: 0,
            probe_all: false,
            ticks: 0,
            last_summary_ms: 0,
            view_mode: num(m.setting("view_mode"), 0.0, 0.0, 3.0) as u8,
            spy: yes(m.setting("spy"), false),
            use_z: m.setting("method").map_or(true, |v| {
                let v = v.trim().trim_matches('"');
                !v.eq_ignore_ascii_case("root") && !v.eq_ignore_ascii_case("kids")
            }),
            kid_search: yes(m.setting("kid_search"), false),
            use_kids: m.setting("method").map_or(false, |v| {
                v.trim().trim_matches('"').eq_ignore_ascii_case("kids")
            }),
            roots: Vec::new(),
            focal: None,
            z_fixed: num(m.setting("z_fixed"), 0.0, 0.0, 100000.0),
            // 0.1.7/0.1.8: reading the root's perspective closes the game; never touched now.
            fov: 0.0,
        };
        let period = num(m.setting("period_ms"), 16.0, 1.0, 2000.0) as u64;
        viper::log!(
            "vivr_hud 0.2.4: settings enabled={} scale={:.2} offset_y={:.2} offset_x={:.2} hide_reticle={} hide_movies={:?} skip={:?} period_ms={}",
            st.on, st.scale, st.offset_y, st.offset_x, st.hide_reticle, st.hide_movies, st.skip, period
        );
        let st = Rc::new(RefCell::new(st));

        let s = st.clone();
        m.on_start(move |g| {
            let s = s.clone();
            g.every(period, move |g| {
                tick(g, &mut s.borrow_mut());
                Ok(Flow::Continue)
            });
            Ok(())
        });
        let s = st.clone();
        m.on_unload(move |g| {
            restore(g, &mut s.borrow_mut());
            Ok(())
        });

        let s = st.clone();
        m.action("hud_vr", Chord::new(Key::Numpad1).ctrl().alt(), move |g| {
            let mut st = s.borrow_mut();
            st.on = !st.on;
            if !st.on {
                restore(g, &mut st);
            }
            viper::log!("vivr_hud: {}", if st.on { "on" } else { "off" });
            let _ = g.notify(if st.on {
                "VR: HUD para gafas ON"
            } else {
                "VR: HUD del juego (OFF)"
            });
            Ok(())
        });
        let s = st.clone();
        m.action(
            "hud_smaller",
            Chord::new(Key::Numpad2).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.scale = (st.scale - SCALE_STEP).clamp(SCALE_MIN, SCALE_MAX);
                viper::log!("vivr_hud: scale {:.2}", st.scale);
                let _ = g.notify(&format!("VR: HUD {:.0} %", st.scale * 100.0));
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_bigger",
            Chord::new(Key::Numpad3).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.scale = (st.scale + SCALE_STEP).clamp(SCALE_MIN, SCALE_MAX);
                viper::log!("vivr_hud: scale {:.2}", st.scale);
                let _ = g.notify(&format!("VR: HUD {:.0} %", st.scale * 100.0));
                Ok(())
            },
        );
        let s = st.clone();
        m.action("reticle", Chord::new(Key::Numpad0).ctrl().alt(), move |g| {
            let mut st = s.borrow_mut();
            st.hide_reticle = !st.hide_reticle;
            if !st.hide_reticle {
                for m in st.hidden.drain(..) {
                    let _ = g.show_game_movie(&m);
                }
            }
            viper::log!(
                "vivr_hud: reticle {}",
                if st.hide_reticle { "hidden" } else { "shown" }
            );
            let _ = g.notify(if st.hide_reticle {
                "VR: cruceta oculta"
            } else {
                "VR: cruceta visible"
            });
            Ok(())
        });
        let s = st.clone();
        m.action("hud_up", Chord::new(Key::Numpad8).ctrl().alt(), move |g| {
            let mut st = s.borrow_mut();
            st.offset_y = (st.offset_y - OFFSET_STEP).clamp(-0.5, 0.5);
            viper::log!("vivr_hud: offset_y {:.2}", st.offset_y);
            let _ = g.notify(&format!("VR: HUD altura {:+.0}", -st.offset_y * 100.0));
            Ok(())
        });
        let s = st.clone();
        m.action(
            "hud_right",
            Chord::new(Key::Numpad6).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.offset_x = (st.offset_x + OFFSET_STEP).clamp(-0.5, 0.5);
                viper::log!("vivr_hud: offset_x {:.2}", st.offset_x);
                let _ = g.notify(&format!("VR: HUD lado {:+.0}", st.offset_x * 100.0));
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_left",
            Chord::new(Key::Numpad4).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.offset_x = (st.offset_x - OFFSET_STEP).clamp(-0.5, 0.5);
                viper::log!("vivr_hud: offset_x {:.2}", st.offset_x);
                let _ = g.notify(&format!("VR: HUD lado {:+.0}", st.offset_x * 100.0));
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_down",
            Chord::new(Key::Numpad5).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.offset_y = (st.offset_y + OFFSET_STEP).clamp(-0.5, 0.5);
                viper::log!("vivr_hud: offset_y {:.2}", st.offset_y);
                let _ = g.notify(&format!("VR: HUD altura {:+.0}", -st.offset_y * 100.0));
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_method",
            Chord::new(Key::Numpad7).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                // z -> root -> kids -> z
                let (z, k) = match (st.use_z, st.use_kids) {
                    (true, _) => (false, false),
                    (false, false) => (false, true),
                    (false, true) => (true, false),
                };
                st.use_z = z;
                st.use_kids = k;
                let name = if z {
                    "z"
                } else if k {
                    "kids"
                } else {
                    "root"
                };
                viper::log!("vivr_hud: method {}", name);
                let _ = g.notify(if z {
                    "VR: HUD metodo profundidad"
                } else if k {
                    "VR: HUD metodo piezas"
                } else {
                    "VR: HUD metodo escala"
                });
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_z_step",
            Chord::new(Key::Numpad9).ctrl().alt(),
            move |g| {
                const STEPS: [f32; 8] = [0.0, 50.0, 100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0];
                let mut st = s.borrow_mut();
                let at = STEPS
                    .iter()
                    .position(|&z| z == st.z_fixed)
                    .map_or(0, |i| (i + 1) % STEPS.len());
                st.z_fixed = STEPS[at];
                viper::log!("vivr_hud: z_fixed {}", st.z_fixed);
                let _ = g.notify(&format!("VR: HUD z {}", st.z_fixed));
                Ok(())
            },
        );
        let s = st.clone();
        m.action(
            "hud_probe",
            Chord::new(Key::NumpadDecimal).ctrl().alt(),
            move |g| {
                let mut st = s.borrow_mut();
                st.probe_all = true;
                let names: Vec<String> = g
                    .game_movies()
                    .iter()
                    .map(|m| format!("{}({})", m.name, m.order))
                    .collect();
                viper::log!("vivr_hud: probe, movies on screen: {:?}", names);
                let _ = g.notify("VR: HUD, datos al log");
                Ok(())
            },
        );
    }
}

#[cfg(not(test))]
fn register(m: &mut Mod) {
    live::register(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_about_center() {
        // A root at the origin, full size, on a 1920x1080 stage, kept at 30 %: its top-left corner
        // goes to 35 % of the way, so the picture's corners come to the middle 30 %.
        let (x, y, sx, sy) = placed(0.0, 0.0, 1.0, 1.0, 1920.0, 1080.0, 0.3, 0.0, 0.0);
        assert!((x - 672.0).abs() < 1e-3 && (y - 378.0).abs() < 1e-3);
        assert!((sx - 0.3).abs() < 1e-6 && (sy - 0.3).abs() < 1e-6);
        // The far corner (1920, 1080) of that root lands at 672 + 1920 * 0.3 = 1248 (65 %).
        assert!((x + 1920.0 * sx - 1248.0).abs() < 1e-3);
        // Scale 1 and no offset change nothing.
        assert_eq!(
            placed(12.0, 34.0, 0.5, 0.5, 1920.0, 1080.0, 1.0, 0.0, 0.0),
            (12.0, 34.0, 0.5, 0.5)
        );
        // Offset moves down by a part of the height.
        let (_, y2, _, _) = placed(0.0, 0.0, 1.0, 1.0, 1920.0, 1080.0, 0.3, 0.1, 0.0);
        assert!((y2 - 486.0).abs() < 1e-3);
    }

    #[test]
    fn settings_read() {
        assert_eq!(list(" a, b ,,c "), ["a", "b", "c"]);
        assert!(name_matches("hud_Reticle", &list("reticle")));
        assert!(!name_matches("minimap", &list(DEFAULT_HIDE_MOVIES)));
        assert_eq!(num(Some("0,25"), 0.3, 0.1, 1.0), 0.25);
        assert_eq!(num(Some("5"), 0.3, 0.1, 1.0), 1.0);
        assert_eq!(num(None, 0.3, 0.1, 1.0), 0.3);
        assert!(!yes(Some("False"), true));
    }
}
