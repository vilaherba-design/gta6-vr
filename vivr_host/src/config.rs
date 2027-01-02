//! Settings: `viper_vr_host.toml` (plain `key = value` lines, `#` comments), read at start and
//! again whenever the file changes. Missing or unreadable values keep their defaults.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::SystemTime;

/// What is shown in the headset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The game's picture around the head while the mod turns the game camera with the head, a
    /// flat screen in front otherwise (menus, VR off in the game).
    Auto,
    /// Always the flat screen.
    Screen,
    /// Always around the head (for tests).
    Vr,
}

/// Where the controllers' left stick walks to (`move_dir`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MoveDir {
    /// Where the left hand points (on foot, with the mod's flag): the stick is turned by the
    /// hand's heading from the head's.
    Hand,
    /// Where the head looks (the game takes the stick from the camera, which the head turns).
    Head,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub enabled: bool,
    pub mode: Mode,
    /// How many presented frames ago the game applied the head pose a presented picture was drawn
    /// with (the title's and Darner's pipeline).
    pub delay_frames: u32,
    /// (0.5.51) The game's view as wide as the eyes see, not as its 16:9 picture: all of its pixels
    /// on what is seen (needs vivr 0.9.190, and the interface on its own panel).
    pub square_view: bool,
    /// How much wider than that (1: just that), for the head's turns.
    pub square_margin: f32,
    /// (0.5.107) With `square_view` and pure alternate eyes made by `own_other_eye`: the game draws for
    /// each eye only what that eye sees (an eye sees further out than towards the nose, and
    /// further down than up). Needs vivr 0.9.212.
    pub lens_view: bool,
    /// (0.5.52) In a turn of the head to a side, wider still: by what the head turns in this long
    /// (ms, about what a picture takes to the eyes). 0: never.
    pub square_turn_ms: f32,
    /// Vertical field of view asked of the game, degrees; 0: the headset's, times `fov_margin`.
    pub fov_v_deg: f32,
    pub fov_margin: f32,
    /// Multiplies the size the picture is shown at (1: as the field of view says).
    pub image_scale: f32,
    /// The game's field-of-view number is the horizontal one (false: vertical).
    pub fov_horizontal: bool,
    /// The flat screen: metres in front, and its width in metres.
    pub screen_distance: f32,
    pub screen_width: f32,
    /// The head pose given to the game is predicted this many ms past the next displayed frame.
    pub predict_ms: f32,
    /// (0.5.123) The hands given to the game are where they are expected when the picture is shown, for
    /// this share of the pictures' measured delay (0: where they are now).
    pub hands_ahead: f32,
    /// A line of counters in the log every 10 s.
    pub stats: bool,
    /// Ctrl+Alt+PageUp/PageDown (delay), Left/Right (size), Home (screen in front again),
    /// End (mode).
    pub hotkeys: bool,
    /// The Quest controllers act as the game's pad (read at the game's start for the hooks).
    pub controllers: bool,
    /// The sticks' dead zone (0 to 0.5 of the throw).
    pub dead_zone: f32,
    /// The game's rumble in the controllers, 0 (off) to 1.
    pub vibration: f32,
    /// (0.5.17) The game's presents held to 1/N of the headset's refresh (0: off; 2: half,
    /// 3: a third). pace.rs.
    pub fps_lock: u32,
    /// (0.5.22) The lock counts the headset's own frames (xrWaitFrame) instead of a clock.
    pub fps_lock_sync: bool,
    /// (0.5.22) Texture samplers that already filter anisotropically are raised to 16x (sharper
    /// roads and walls at an angle; read at start). hooks.rs.
    pub aniso16: bool,
    /// (0.5.17) The picture fades to black over this part of its size at the edges (0: off,
    /// up to 0.1). render.rs.
    pub edge_fade: f32,
    /// (0.5.18) The head pose given to the game is smoothed (One-Euro: still when the head is
    /// still, no lag when it moves); the runtime still turns the picture to the real head.
    /// headfilter.rs.
    pub head_filter: bool,
    /// (0.5.18) With `head_filter`: the position given to the game moves only once the head is
    /// this far (metres, 0 to 0.05) from it (0: off).
    pub head_dead_zone: f32,
    /// (0.5.18) Each controller also gets this part of the other motor's rumble (0: as before,
    /// left = low motor, right = high motor).
    pub vibration_mix: f32,
    /// (0.5.28) A rumble the game never takes back is silenced (rumble.rs).
    pub vibration_limit: bool,
    /// (0.5.38) What the driver is told of the headset's queue (oob.rs): 0 or 2, or nothing.
    pub reflex_queue: Option<u32>,
    /// (0.5.18) Depth stereo: the nearest depth of the 2 x 2 around each point (steadier edges
    /// with the game's jittered depth). render.rs.
    pub stereo_depth_nearest: bool,
    /// (0.5.18) The picture is read with Catmull-Rom, or averaged over the source pixels that
    /// fall in one headset pixel when it is made smaller. render.rs. (0.5.103) With `own_other_eye`,
    /// the made eye's last picture too (othereye.hlsl, `old_sharp`); there it is read live.
    pub fine_filter: bool,
    /// (0.5.178) The second eye made by us (`own_other_eye`): what shines in puddles, wet streets and windows
    /// that stand still is taken from that eye's own last picture (othereye.hlsl), read live.
    pub own_shine: bool,
    /// (0.5.180) The prompts that hang on things in the world keep still on the panel: shown from one eye only
    /// (render.rs, `held_there`), read live.
    pub ui_steady: bool,
    /// (0.5.18) Sharpening (CAS), 0 (off) to 1. render.rs. (0.5.166) Read live.
    pub sharpen: f32,
    /// (0.5.166) The look of the game's picture in the headset (render.rs, `look`), read live. 0: as
    /// the game made it. Contrast, -0.5 to 1.
    pub contrast: f32,
    /// (0.5.166) Stronger colours, the dull ones most; below 0 weaker (-1: grey).
    pub colour: f32,
    /// (0.5.166) Dark places lighter, or below 0 darker, -0.5 to 1.
    pub shadows: f32,
    /// (0.5.19) With pure alternate eyes: the eye the game did not draw this frame for gets a
    /// picture made by PureDark's AFW plugin (PDAFWPlugin.dll, UEVR AFW beta 6, downloaded by the
    /// player into mods\) from this frame's picture, depth, motion vectors and camera (needs vivr
    /// 0.9.143 or later for the camera). Off: its own last picture, as before. Read at start.
    pub puredark: bool,
    /// (0.5.19) The distance between the two cameras for PureDark, in metres (0: the headset's
    /// IPD).
    pub puredark_baseline: f32,
    /// (0.5.27) Each picture's label (its eye and pose) is taken when it is upscaled, not when it
    /// is presented (`capture::label`).
    pub label_by_draw: bool,
    /// (0.5.18) Depth stereo, while aiming (the pad's left trigger, on foot): this eye (1 right,
    /// -1 left) sees the game's picture unmoved, the other the whole parallax (0: off).
    pub aim_eye: i32,
    /// The right grip reaches the game as RB (take cover); false: only the mod gets it.
    pub right_grip: bool,
    /// The left grip reaches the game as LB (weapon); false: only the mod gets it.
    pub left_grip: bool,
    /// On foot the controllers' B is the game's L3+R3 (bullet time) instead of B (crouch).
    pub b_bullet_time: bool,
    /// (0.5.155) The easy layout (padmap.rs `Easy`): what is used most needs no press and tilt at once.
    pub easy_controls: bool,
    /// (0.5.163) The game's on-screen prompts show the Quest controllers' buttons (`icons`). Read as the
    /// game starts, with `easy_controls` and `stick_drive`, which say what some buttons are.
    pub quest_icons: bool,
    /// With the phone out the controllers' right stick is the direction pad and B is B (back).
    pub phone_stick: bool,
    /// In a vehicle the controllers' left stick drives (ahead = RT, back = LT), the right grip
    /// aims (LB), the right trigger shoots (RB) and the left trigger is the handbrake (RB).
    pub stick_drive: bool,
    /// (0.5.41) In a vehicle the right grip takes hold of the wheel and the hand turns it (wheel.rs).
    pub wheel_hand: bool,
    /// (0.5.63) In a car the left grip takes hold of the wheel too, with the hand at it; anywhere
    /// else it takes the gun (needs `wheel_hand` and the mod 0.9.192).
    pub wheel_two_hands: bool,
    /// (0.5.48) On foot the left grip held on, with nothing to take, opens the weapon wheel.
    /// (0.5.179) And tapped next to something the game lets the player pick up, it is LB.
    pub grip_wheel: bool,
    /// (0.5.151) The right controller points at the game's own menus with a laser.
    pub menu_laser: bool,
    /// Where the controllers' left stick walks to on foot (`move_dir` / `direccion_paso`).
    pub move_dir: MoveDir,
    /// A picture for each eye, made from the game's picture and its depth (needs DLSS as the
    /// upscaler: the depth is taken where DLSS is given it).
    pub stereo: bool,
    /// Multiplies how far apart the two pictures are drawn (1: as the eyes are; 0: flat).
    pub stereo_strength: f32,
    /// The game camera's near plane, metres (the mod's `near_clip`): what the depth is counted from.
    pub stereo_near: f32,
    /// The most anything moves sideways for one eye, as a part of the picture's width (nearer
    /// things are shown as if at that distance).
    pub stereo_max: f32,
    /// Places along the row looked at for each point (more: finer, slower).
    pub stereo_steps: u32,
    /// The widest each eye's picture is made, pixels (0: as wide as the game's).
    pub stereo_width: u32,
    /// Show the depth instead of the picture (to check it).
    pub stereo_show_depth: bool,
    /// (0.5.24) With PureDark, what is nearer than this (metres; 0: off) is not made from the other
    /// eye's frame: it comes from this eye's own last picture (larp-vr's "Disable AFW up close").
    pub puredark_near: f32,
    /// (0.5.30) On foot, while a hand moves fast, `puredark_near` is left alone and the near things
    /// come from the other eye's fresh frame too: both eyes see the hand in the same place (this
    /// eye's last picture has it a frame behind).
    pub puredark_fast_hand: bool,
    /// (0.5.43) Then what the plugin tears of a near hand or gun is put back from the frame.
    pub puredark_near_fix: bool,
    /// The black bar the game leaves at each side of its picture, as a part of the picture's
    /// width (the depth covers only what lies between the two). It was 49 of 3840 pixels under
    /// larp 1.2.6; under VODKA 0.9.2 there is none (checked with the near depth painted red).
    pub stereo_bars: f32,
    /// What fills the gap an eye sees past the rim of something nearer: 1 the far side mirrored
    /// at the rim (as before), 0 the far side by the rim repeated across the gap.
    pub stereo_fill: f32,
    /// The gap's fill taken this many pixels (of the eye's picture) past the rim.
    pub stereo_fill_margin: f32,
    /// The gap's fill blurred over places this many pixels apart (0: not blurred).
    pub stereo_fill_blur: f32,
    /// The hooks that find the depth are installed at the game's start (read then only).
    pub stereo_hooks: bool,
    /// Alternate-eye stereo: while the mod moves the game's camera to the left and the right eye
    /// by turns (it says which in each frame), the eye a picture was drawn for shows it as it is,
    /// and the other eye's gap beside near things is filled from that eye's own last picture.
    pub stereo_alternate: bool,
    /// (0.5.12) With `stereo_alternate`: pure alternate eyes. Each eye shows its OWN newest
    /// picture as it is, with the head pose that picture was drawn with (the runtime turns it to
    /// the head now); nothing is moved by depth, so there is no gap and no fill at all.
    pub stereo_alternate_pure: bool,
    /// (0.5.60) With `stereo_alternate`: each eye's pictures go through a DLSS of their own
    /// (`eyedlss.rs`), so what DLSS keeps from picture to picture is always of the same eye.
    pub dlss_per_eye: bool,
    /// (0.5.112) DLSS at full quality only on a box in the middle of the view this wide and high (parts of
    /// it; 0: on all of it); the edges are made `dlss_center_edges` times the size the game draws at.
    /// `dlss_center_show` tints them. center.rs.
    pub dlss_center: f32,
    pub dlss_center_edges: f32,
    pub dlss_center_show: bool,
    /// (0.5.112) Measures on the card what the upscaling takes (in the log's stats).
    pub dlss_timing: bool,
    /// (0.5.62) With pure alternate eyes: the other eye of every frame is made by us (othereye.rs)
    /// and not by PureDark's add-on, which is then only for what this cannot do. Read live.
    pub own_other_eye: bool,
    /// The game's interface (HUD, menus, map) on a panel of its own, sharp, while the picture is
    /// around the head (needs larp with `LARP_VR_UI=1`; without it nothing changes).
    pub ui_panel: bool,
    /// (0.5.14) Without larp's patch: this DLL takes the HUD itself (`titleui`), on any
    /// larp-based runtime (VODKA...). false = off (the HUD stays in the picture).
    pub ui_capture: bool,
    /// (0.5.61, 0.5.70) Two faults of the runtime and of the game that close it now and then as it
    /// starts are kept from happening (`patcher.rs`, `loadscreen.rs`). Read at the start.
    pub start_fixes: bool,
    /// (0.5.113) The runtime is told to draw without HDR (`LARP_HDR=0`), whatever its own settings
    /// say: see [`hdr_off`]. Read at the start.
    pub hdr_off: bool,
    /// (0.5.166) false: the runtime's own frame pacing is turned off for this run
    /// (`LARP_FRAME_PACING=0`): see [`engine_pacing`]. Read at the start.
    pub engine_pacing: bool,
    /// The panel: metres in front of the head, its width in metres, metres up (negative: down)
    /// from the eyes' height.
    pub ui_distance: f32,
    pub ui_width: f32,
    pub ui_height: f32,
    /// The radar and the ammunition on the back of the left wrist too, when it is looked at.
    pub ui_wrist: bool,
    /// (0.5.176) What is shown on the wrist is not on the panel.
    pub ui_wrist_only: bool,
    /// (0.5.167) There too, drawn by the host itself: a watch with the game's hour, the health and
    /// the armour in rings and the wanted stars.
    pub ui_watch: bool,
    /// (0.5.167) A new wanted star: the watch flashes, the left controller buzzes twice.
    pub police_alert: bool,
    /// (0.5.167) With little health both controllers beat like a heart.
    pub heartbeat: bool,
    /// (0.5.167) The rounds in the gun beside it, when it is held up and looked at.
    pub gun_rounds: bool,
    /// (0.5.167) The subtitles under who speaks, not on the panel.
    pub ui_speaker: bool,
    /// (0.5.86) The game's markers (down held on the direction pad) are shown over their places in
    /// the world, not on the panel.
    pub markers_in_world: bool,
    /// The panel stays where it is until the head looks this far away from it (degrees, sideways
    /// and up or down), then glides back in front (0: it always follows the head).
    pub ui_follow_deg: f32,
    /// How wide the panel's picture is made, pixels (the game's interface is resized to it).
    pub ui_pixels: u32,
    /// How the interface's alpha is read: 0 colour already multiplied by it (the title's), 1 not,
    /// 2 alpha counts the other way.
    pub ui_alpha: u32,
    /// Multiplies the interface's brightness on the panel.
    pub ui_brightness: f32,
    /// (0.5.16) The game's centre reticle is left out of the panel (Ctrl+Alt+Num0), as a round
    /// hole of `ui_reticle_size` (radius, in heights of the picture) in its middle.
    pub ui_hide_reticle: bool,
    pub ui_reticle_size: f32,
}

impl Config {
    pub(crate) const DEFAULT: Config = Config {
        enabled: true,
        mode: Mode::Auto,
        delay_frames: 1,
        fov_v_deg: 0.0,
        square_view: true,
        square_margin: 1.2,
        lens_view: false,
        square_turn_ms: 80.0,
        fov_margin: 1.10,
        image_scale: 1.0,
        fov_horizontal: false,
        screen_distance: 2.2,
        screen_width: 3.2,
        predict_ms: 0.0,
        hands_ahead: 0.0,
        stats: true,
        hotkeys: true,
        controllers: true,
        dead_zone: 0.12,
        vibration: 1.0,
        fps_lock: 0,
        fps_lock_sync: true,
        aniso16: true,
        edge_fade: 0.0,
        head_filter: true,
        head_dead_zone: 0.01,
        vibration_mix: 0.65,
        vibration_limit: true,
        reflex_queue: Some(2),
        stereo_depth_nearest: true,
        fine_filter: true,
        own_shine: true,
        ui_steady: true,
        sharpen: 0.3,
        contrast: 0.0,
        colour: 0.0,
        shadows: 0.0,
        puredark: false,
        puredark_baseline: 0.0,
        label_by_draw: true,
        aim_eye: 0,
        right_grip: true,
        left_grip: true,
        b_bullet_time: true,
        easy_controls: true,
        quest_icons: false,
        phone_stick: true,
        stick_drive: true,
        wheel_hand: true,
        wheel_two_hands: true,
        grip_wheel: true,
        menu_laser: false,
        move_dir: MoveDir::Hand,
        stereo: false,
        stereo_strength: 1.0,
        stereo_near: 0.12,
        stereo_max: 0.03,
        stereo_steps: 48,
        stereo_width: 0,
        stereo_show_depth: false,
        puredark_near: 0.75,
        puredark_fast_hand: true,
        puredark_near_fix: true,
        stereo_bars: 0.0,
        stereo_fill: 1.0,
        stereo_fill_margin: 0.0,
        stereo_fill_blur: 0.0,
        stereo_hooks: true,
        stereo_alternate: false,
        stereo_alternate_pure: false,
        dlss_per_eye: false,
        dlss_center: 0.0,
        dlss_center_edges: 1.0,
        dlss_center_show: false,
        dlss_timing: false,
        own_other_eye: false,
        ui_panel: true,
        ui_capture: true,
        start_fixes: true,
        hdr_off: true,
        engine_pacing: false,
        ui_distance: 1.5,
        ui_width: 1.4,
        ui_height: -0.05,
        ui_wrist: true,
        ui_wrist_only: true,
        ui_watch: true,
        police_alert: true,
        heartbeat: true,
        gun_rounds: true,
        ui_speaker: true,
        markers_in_world: true,
        ui_follow_deg: 20.0,
        ui_pixels: 1920,
        ui_alpha: 0,
        ui_brightness: 1.0,
        ui_hide_reticle: true,
        ui_reticle_size: 0.03,
    };
}

static CONFIG: RwLock<Config> = RwLock::new(Config::DEFAULT);
/// `delay_frames`, for the present hook (read without a lock).
static DELAY: AtomicU32 = AtomicU32::new(Config::DEFAULT.delay_frames);
static STAMP: Mutex<Option<SystemTime>> = Mutex::new(None);
/// `runtime_json`: the manifest of the OpenXR runtime to use instead of the system's active one.
static RUNTIME_JSON: RwLock<String> = RwLock::new(String::new());

pub(crate) const MAX_DELAY: u32 = 8;

pub(crate) fn get() -> Config {
    CONFIG.read().map(|c| *c).unwrap_or(Config::DEFAULT)
}

/// The OpenXR runtime manifest the settings name ("": the system's active runtime).
pub(crate) fn runtime_json() -> String {
    RUNTIME_JSON.read().map(|s| s.clone()).unwrap_or_default()
}

pub(crate) fn delay_frames() -> u32 {
    DELAY.load(Ordering::Relaxed)
}

/// Changes settings at run time (hotkeys); the file is not written.
pub(crate) fn update(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = match CONFIG.write() {
        Ok(c) => c,
        Err(e) => e.into_inner(),
    };
    f(&mut c);
    c.delay_frames = c.delay_frames.min(MAX_DELAY);
    c.image_scale = c.image_scale.clamp(0.5, 2.0);
    c.stereo_strength = c.stereo_strength.clamp(0.0, 3.0);
    c.ui_distance = c.ui_distance.clamp(0.4, 5.0);
    c.ui_width = c.ui_width.clamp(0.2, 6.0);
    DELAY.store(c.delay_frames, Ordering::Relaxed);
    *c
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" | "si" | "sí" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_f32(v: &str, min: f32, max: f32) -> Option<f32> {
    v.replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(min, max))
}

/// `dlss_center`: 0 (or "off") for the whole view, else a part of it (a larger one takes as long as all of it).
fn parse_center(v: &str) -> Option<f32> {
    if parse_bool(v) == Some(false) {
        return Some(0.0);
    }
    parse_f32(v, 0.0, 0.7).map(|x| if x > 0.0 { x.max(0.3) } else { 0.0 })
}

pub(crate) fn parse(text: &str) -> (Config, String, Vec<String>) {
    let mut c = Config::DEFAULT;
    let mut runtime = String::new();
    let mut bad = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            bad.push(format!("line {}: expected `key = value`", i + 1));
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        // A trailing comment, then quotes.
        let v = v
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim();
        let ok = match k.as_str() {
            "enabled" => parse_bool(v).map(|x| c.enabled = x).is_some(),
            "mode" => match v.to_ascii_lowercase().as_str() {
                "auto" => {
                    c.mode = Mode::Auto;
                    true
                }
                "screen" | "pantalla" => {
                    c.mode = Mode::Screen;
                    true
                }
                "vr" => {
                    c.mode = Mode::Vr;
                    true
                }
                _ => false,
            },
            "delay_frames" => v
                .parse::<u32>()
                .ok()
                .map(|x| c.delay_frames = x.min(MAX_DELAY))
                .is_some(),
            "fov_v_deg" => parse_f32(v, 0.0, 120.0).map(|x| c.fov_v_deg = x).is_some(),
            "square_view" | "vista_cuadrada" => parse_bool(v).map(|x| c.square_view = x).is_some(),
            "square_margin" => parse_f32(v, 1.0, 1.5)
                .map(|x| c.square_margin = x)
                .is_some(),
            "square_turn_ms" => parse_f32(v, 0.0, 200.0)
                .map(|x| c.square_turn_ms = x)
                .is_some(),
            "fov_margin" => parse_f32(v, 0.8, 1.5).map(|x| c.fov_margin = x).is_some(),
            "image_scale" => parse_f32(v, 0.5, 2.0).map(|x| c.image_scale = x).is_some(),
            "fov_horizontal" => parse_bool(v).map(|x| c.fov_horizontal = x).is_some(),
            "screen_distance" => parse_f32(v, 0.5, 10.0)
                .map(|x| c.screen_distance = x)
                .is_some(),
            "screen_width" => parse_f32(v, 0.5, 20.0)
                .map(|x| c.screen_width = x)
                .is_some(),
            "hands_ahead" => parse_f32(v, 0.0, 1.0).map(|x| c.hands_ahead = x).is_some(),
            "predict_ms" => parse_f32(v, 0.0, 200.0).map(|x| c.predict_ms = x).is_some(),
            "stats" => parse_bool(v).map(|x| c.stats = x).is_some(),
            "hotkeys" => parse_bool(v).map(|x| c.hotkeys = x).is_some(),
            "controllers" | "mandos" => parse_bool(v).map(|x| c.controllers = x).is_some(),
            "dead_zone" => parse_f32(v, 0.0, 0.5).map(|x| c.dead_zone = x).is_some(),
            "vibration" => match parse_bool(v) {
                Some(x) => {
                    c.vibration = if x { 1.0 } else { 0.0 };
                    true
                }
                None => parse_f32(v, 0.0, 1.0).map(|x| c.vibration = x).is_some(),
            },
            "edge_fade" | "borde_suave" => {
                parse_f32(v, 0.0, 0.1).map(|x| c.edge_fade = x).is_some()
            }
            "head_filter" | "filtro_cabeza" => parse_bool(v).map(|x| c.head_filter = x).is_some(),
            "head_dead_zone" | "zona_muerta_cabeza" => parse_f32(v, 0.0, 0.05)
                .map(|x| c.head_dead_zone = x)
                .is_some(),
            "reflex_queue" => {
                let v = match v.to_ascii_lowercase().as_str() {
                    "off" => Some(None),
                    "render" => Some(Some(0)),
                    "ignore" => Some(Some(2)),
                    _ => None,
                };
                v.map(|x| c.reflex_queue = x).is_some()
            }
            "vibration_limit" | "limite_vibracion" => {
                parse_bool(v).map(|x| c.vibration_limit = x).is_some()
            }
            "vibration_mix" | "mezcla_vibracion" => parse_f32(v, 0.0, 1.0)
                .map(|x| c.vibration_mix = x)
                .is_some(),
            "stereo_depth_nearest" | "profundidad_cercana" => {
                parse_bool(v).map(|x| c.stereo_depth_nearest = x).is_some()
            }
            "fine_filter" | "filtro_fino" => parse_bool(v).map(|x| c.fine_filter = x).is_some(),
            "ui_steady" => parse_bool(v).map(|x| c.ui_steady = x).is_some(),
            "own_shine" => parse_bool(v).map(|x| c.own_shine = x).is_some(),
            "contrast" | "contraste" => parse_f32(v, -0.5, 1.0).map(|x| c.contrast = x).is_some(),
            "colour" | "color" => parse_f32(v, -1.0, 1.0).map(|x| c.colour = x).is_some(),
            "shadows" | "sombras" => parse_f32(v, -0.5, 1.0).map(|x| c.shadows = x).is_some(),
            "sharpen" | "nitidez" => parse_f32(v, 0.0, 1.0).map(|x| c.sharpen = x).is_some(),
            "puredark" | "afw" => parse_bool(v).map(|x| c.puredark = x).is_some(),
            "label_by_draw" | "etiqueta_al_dibujar" => {
                parse_bool(v).map(|x| c.label_by_draw = x).is_some()
            }
            "puredark_baseline" | "puredark_separacion" => parse_f32(v, 0.0, 0.2)
                .map(|x| c.puredark_baseline = x)
                .is_some(),
            "aim_eye" | "ojo_apuntar" => match v.to_ascii_lowercase().as_str() {
                "off" | "no" | "false" | "0" => {
                    c.aim_eye = 0;
                    true
                }
                "right" | "derecho" => {
                    c.aim_eye = 1;
                    true
                }
                "left" | "izquierdo" => {
                    c.aim_eye = -1;
                    true
                }
                _ => false,
            },
            "fps_lock" | "bloqueo_fps" => match v.to_ascii_lowercase().as_str() {
                "off" | "no" | "false" | "0" | "1" => {
                    c.fps_lock = 0;
                    true
                }
                "half" | "mitad" | "2" => {
                    c.fps_lock = 2;
                    true
                }
                "third" | "tercio" | "3" => {
                    c.fps_lock = 3;
                    true
                }
                "4" => {
                    c.fps_lock = 4;
                    true
                }
                _ => false,
            },
            "fps_lock_sync" | "bloqueo_fps_casco" => {
                parse_bool(v).map(|x| c.fps_lock_sync = x).is_some()
            }
            "aniso16" | "anisotropico16" => parse_bool(v).map(|x| c.aniso16 = x).is_some(),
            "right_grip" | "agarre_derecho" => parse_bool(v).map(|x| c.right_grip = x).is_some(),
            "left_grip" | "agarre_izquierdo" => parse_bool(v).map(|x| c.left_grip = x).is_some(),
            "b_bullet_time" | "b_tiempo_bala" => {
                parse_bool(v).map(|x| c.b_bullet_time = x).is_some()
            }
            "quest_icons" | "iconos_quest" => parse_bool(v).map(|x| c.quest_icons = x).is_some(),
            "easy_controls" | "controles_faciles" => {
                parse_bool(v).map(|x| c.easy_controls = x).is_some()
            }
            "phone_stick" | "palanca_movil" => parse_bool(v).map(|x| c.phone_stick = x).is_some(),
            "wheel_hand" | "volante_mano" => parse_bool(v).map(|x| c.wheel_hand = x).is_some(),
            "wheel_two_hands" | "volante_dos_manos" => {
                parse_bool(v).map(|x| c.wheel_two_hands = x).is_some()
            }
            "grip_wheel" | "rueda_agarre" => parse_bool(v).map(|x| c.grip_wheel = x).is_some(),
            "menu_laser" => parse_bool(v).map(|x| c.menu_laser = x).is_some(),
            "stick_drive" | "conducir_palanca" => {
                parse_bool(v).map(|x| c.stick_drive = x).is_some()
            }
            "move_dir" | "direccion_paso" => match v.to_ascii_lowercase().as_str() {
                "hand" | "mando" | "mano" => {
                    c.move_dir = MoveDir::Hand;
                    true
                }
                "head" | "cabeza" => {
                    c.move_dir = MoveDir::Head;
                    true
                }
                _ => false,
            },
            "stereo" | "estereo" | "3d" => parse_bool(v).map(|x| c.stereo = x).is_some(),
            "stereo_strength" => parse_f32(v, 0.0, 3.0)
                .map(|x| c.stereo_strength = x)
                .is_some(),
            "stereo_near" => parse_f32(v, 0.01, 2.0).map(|x| c.stereo_near = x).is_some(),
            "stereo_max" => parse_f32(v, 0.002, 0.08)
                .map(|x| c.stereo_max = x)
                .is_some(),
            "stereo_steps" => v
                .parse::<u32>()
                .ok()
                .map(|x| c.stereo_steps = x.clamp(8, 160))
                .is_some(),
            "stereo_width" => v
                .parse::<u32>()
                .ok()
                .map(|x| c.stereo_width = if x == 0 { 0 } else { x.clamp(640, 8192) })
                .is_some(),
            "puredark_fast_hand" => parse_bool(v).map(|x| c.puredark_fast_hand = x).is_some(),
            "puredark_near_fix" => parse_bool(v).map(|x| c.puredark_near_fix = x).is_some(),
            "puredark_near" => parse_f32(v, 0.0, 1.5)
                .map(|x| c.puredark_near = x)
                .is_some(),
            "stereo_show_depth" => parse_bool(v).map(|x| c.stereo_show_depth = x).is_some(),
            "stereo_bars" => parse_f32(v, 0.0, 0.2).map(|x| c.stereo_bars = x).is_some(),
            "stereo_hooks" => parse_bool(v).map(|x| c.stereo_hooks = x).is_some(),
            "stereo_alternate" | "ojos_alternos" => {
                parse_bool(v).map(|x| c.stereo_alternate = x).is_some()
            }
            "stereo_alternate_pure" | "ojos_alternos_puros" => {
                parse_bool(v).map(|x| c.stereo_alternate_pure = x).is_some()
            }
            "lens_view" => parse_bool(v).map(|x| c.lens_view = x).is_some(),
            "own_other_eye" => parse_bool(v).map(|x| c.own_other_eye = x).is_some(),
            "dlss_per_eye" | "dlss_por_ojo" => parse_bool(v).map(|x| c.dlss_per_eye = x).is_some(),
            "dlss_center" | "dlss_centro" => parse_center(v).map(|x| c.dlss_center = x).is_some(),
            "dlss_center_edges" => parse_f32(v, 0.5, 1.0)
                .map(|x| c.dlss_center_edges = x)
                .is_some(),
            "dlss_center_show" => parse_bool(v).map(|x| c.dlss_center_show = x).is_some(),
            "dlss_timing" => parse_bool(v).map(|x| c.dlss_timing = x).is_some(),
            "stereo_fill" => parse_f32(v, 0.0, 1.0).map(|x| c.stereo_fill = x).is_some(),
            "stereo_fill_margin" => parse_f32(v, 0.0, 16.0)
                .map(|x| c.stereo_fill_margin = x)
                .is_some(),
            "stereo_fill_blur" => parse_f32(v, 0.0, 32.0)
                .map(|x| c.stereo_fill_blur = x)
                .is_some(),
            "ui_panel" | "panel_hud" => parse_bool(v).map(|x| c.ui_panel = x).is_some(),
            "ui_capture" | "hud_propio" => parse_bool(v).map(|x| c.ui_capture = x).is_some(),
            "start_fixes" => parse_bool(v).map(|x| c.start_fixes = x).is_some(),
            "hdr_off" => parse_bool(v).map(|x| c.hdr_off = x).is_some(),
            "engine_pacing" => parse_bool(v).map(|x| c.engine_pacing = x).is_some(),
            "ui_distance" => parse_f32(v, 0.4, 5.0).map(|x| c.ui_distance = x).is_some(),
            "ui_width" => parse_f32(v, 0.2, 6.0).map(|x| c.ui_width = x).is_some(),
            "ui_wrist" => parse_bool(v).map(|x| c.ui_wrist = x).is_some(),
            "ui_wrist_only" => parse_bool(v).map(|x| c.ui_wrist_only = x).is_some(),
            "ui_watch" => parse_bool(v).map(|x| c.ui_watch = x).is_some(),
            "police_alert" => parse_bool(v).map(|x| c.police_alert = x).is_some(),
            "heartbeat" => parse_bool(v).map(|x| c.heartbeat = x).is_some(),
            "gun_rounds" => parse_bool(v).map(|x| c.gun_rounds = x).is_some(),
            "ui_speaker" => parse_bool(v).map(|x| c.ui_speaker = x).is_some(),
            "markers_in_world" => parse_bool(v).map(|x| c.markers_in_world = x).is_some(),
            "ui_height" => parse_f32(v, -2.0, 2.0).map(|x| c.ui_height = x).is_some(),
            "ui_follow_deg" => parse_f32(v, 0.0, 90.0)
                .map(|x| c.ui_follow_deg = x)
                .is_some(),
            "ui_alpha" => match v.to_ascii_lowercase().as_str() {
                "0" | "premultiplied" | "premultiplicado" => {
                    c.ui_alpha = 0;
                    true
                }
                "1" | "straight" | "normal" => {
                    c.ui_alpha = 1;
                    true
                }
                "2" | "inverted" | "invertido" => {
                    c.ui_alpha = 2;
                    true
                }
                _ => false,
            },
            "ui_brightness" => parse_f32(v, 0.2, 3.0)
                .map(|x| c.ui_brightness = x)
                .is_some(),
            "ui_hide_reticle" => parse_bool(v).map(|x| c.ui_hide_reticle = x).is_some(),
            "ui_reticle_size" => parse_f32(v, 0.0, 0.2)
                .map(|x| c.ui_reticle_size = x)
                .is_some(),
            "ui_pixels" => v
                .parse::<u32>()
                .ok()
                .map(|x| c.ui_pixels = x.clamp(640, 4096))
                .is_some(),
            "runtime_json" => {
                // A Windows path: taken whole (a `#` in it is not a comment).
                runtime = line
                    .split_once('=')
                    .map(|(_, v)| v.trim().trim_matches('"').trim().to_string())
                    .unwrap_or_default();
                true
            }
            _ => false,
        };
        if !ok {
            bad.push(format!("line {}: `{}` not understood", i + 1, line));
        }
    }
    (c, runtime, bad)
}

/// Reads the settings file if it is new or has changed. `first`: log the settings even when
/// there is no file.
pub(crate) fn load(first: bool) {
    // `vivr_host.toml`; the old name `viper_vr_host.toml` is still read when the new file is missing.
    let dir = crate::logger::dir();
    let new = dir.join("vivr_host.toml");
    let old = dir.join("viper_vr_host.toml");
    let path = if !new.exists() && old.exists() {
        old
    } else {
        new
    };
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    {
        let Ok(mut last) = STAMP.lock() else { return };
        if !first && *last == stamp {
            return;
        }
        *last = stamp;
    }
    let (c, runtime, bad) = match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text),
        Err(_) => (Config::DEFAULT, String::new(), Vec::new()),
    };
    if let Ok(mut r) = RUNTIME_JSON.write() {
        *r = runtime.clone();
    }
    for b in bad {
        crate::log!("settings: {b}");
    }
    let c = update(|cur| *cur = c);
    crate::log!(
        "settings ({}): enabled={} mode={:?} delay_frames={} fov_v_deg={} fov_margin={} image_scale={} fov_horizontal={} screen={}m at {}m predict_ms={} stats={} hotkeys={} controllers={} dead_zone={} vibration={} right_grip={} left_grip={} b_bullet_time={} easy_controls={} phone_stick={} stick_drive={} wheel_hand={} move_dir={:?} stereo={} (strength {} near {} max {} steps {} width {} show_depth {} bars {} hooks {} fill {} fill_margin {}px fill_blur {}px alternate {} pure {}) ui_panel={} ({}m wide at {}m, {}m up, follows past {} deg, {} px, alpha {}, brightness {}, reticle hidden {} size {}) runtime_json={}",
        if stamp.is_some() { "vivr_host.toml" } else { "defaults, no vivr_host.toml" },
        c.enabled,
        c.mode,
        c.delay_frames,
        c.fov_v_deg,
        c.fov_margin,
        c.image_scale,
        c.fov_horizontal,
        c.screen_width,
        c.screen_distance,
        c.predict_ms,
        c.stats,
        c.hotkeys,
        c.controllers,
        c.dead_zone,
        c.vibration,
        c.right_grip,
        c.left_grip,
        c.b_bullet_time,
        c.easy_controls,
        c.phone_stick,
        c.stick_drive,
        c.wheel_hand,
        c.move_dir,
        c.stereo,
        c.stereo_strength,
        c.stereo_near,
        c.stereo_max,
        c.stereo_steps,
        c.stereo_width,
        c.stereo_show_depth,
        c.stereo_bars,
        c.stereo_hooks,
        c.stereo_fill,
        c.stereo_fill_margin,
        c.stereo_fill_blur,
        c.stereo_alternate,
        c.stereo_alternate_pure,
        c.ui_panel,
        c.ui_width,
        c.ui_distance,
        c.ui_height,
        c.ui_follow_deg,
        c.ui_pixels,
        c.ui_alpha,
        c.ui_brightness,
        c.ui_hide_reticle,
        c.ui_reticle_size,
        if runtime.is_empty() { "(the system's)" } else { runtime.as_str() }
    );
    crate::log!(
        "settings (0.5.52): square_view={} square_margin={} square_turn_ms={}",
        c.square_view,
        c.square_margin,
        c.square_turn_ms
    );
    crate::log!("settings (0.5.107): lens_view={}", c.lens_view);
    crate::log!("settings (0.5.123): hands_ahead={}", c.hands_ahead);
    crate::log!(
        "settings (0.5.166): contrast={} colour={} shadows={} sharpen={}",
        c.contrast,
        c.colour,
        c.shadows,
        c.sharpen
    );
    crate::log!("settings (0.5.60): dlss_per_eye={}", c.dlss_per_eye);
    crate::log!(
        "settings (0.5.112): dlss_center={} dlss_center_edges={} dlss_center_show={} dlss_timing={}",
        c.dlss_center,
        c.dlss_center_edges,
        c.dlss_center_show,
        c.dlss_timing
    );
    crate::log!("settings (0.5.62): own_other_eye={}", c.own_other_eye);
    crate::log!("settings (0.5.63): wheel_two_hands={}", c.wheel_two_hands);
    crate::log!("settings (0.5.70): start_fixes={}", c.start_fixes);
    crate::log!("settings (0.5.163): quest_icons={}", c.quest_icons);
    crate::log!(
        "settings (0.5.113): hdr_off={} engine_pacing={}",
        c.hdr_off,
        c.engine_pacing
    );
    crate::log!("settings (0.5.19): puredark={} puredark_baseline={} (0 = the headset's IPD) puredark_near={} puredark_fast_hand={}", c.puredark, c.puredark_baseline, c.puredark_near, c.puredark_fast_hand);
}

/// (0.5.113) From `DllMain`, before the runtime reads its settings (the mods are loaded first).
///
/// With HDR on in the runtime's settings the game's picture is HDR10 (format 24, PQ), which the
/// headset shows as it comes: grey and dull. The game then also puts its HUD on with other shaders,
/// which `titleui` does not know: the HUD stayed in the picture of each eye and flickered. The
/// runtime's environment variables win over its settings file, which stays as the player has it.
pub(crate) fn hdr_off() {
    let c = get();
    if c.enabled && c.hdr_off {
        // `SetEnvironmentVariableW`: allowed under the loader lock.
        std::env::set_var("LARP_HDR", "0");
        crate::log!("HDR off for this run (LARP_HDR=0): the headset has no HDR (hdr_off)");
    }
}

/// (0.5.166) From `DllMain`, as [`hdr_off`]. VODKA and vodka-continued (`framepace.rs` there, on unless
/// its `frame_pacing` setting is off) hold each picture back until the time the last ones took has
/// gone by, for an even pace on a monitor that is slower than the game's limit. In the headset the
/// runtime does that, and `fps_lock` when it is on: the picture only gets there later (measured in the
/// game at 38 fps, 90 Hz: 17 ms later, 2 ms with `fps_lock = "half"`; as many fps without it).
pub(crate) fn engine_pacing() {
    let c = get();
    if c.enabled && !c.engine_pacing {
        std::env::set_var("LARP_FRAME_PACING", "0");
        crate::log!("the runtime's frame pacing is off for this run (LARP_FRAME_PACING=0)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_and_reports_bad_lines() {
        let text = "\u{feff}# VR\nenabled = si\nmode = \"pantalla\"   # flat\ndelay_frames = 99\nimage_scale = 1,25\nfov_v_deg = abc\nnonsense\nruntime_json = \"C:\\Program Files\\X #1\\rt.json\"\n";
        let (c, runtime, bad) = parse(text);
        assert!(c.enabled);
        assert_eq!(c.mode, Mode::Screen);
        assert_eq!(c.delay_frames, MAX_DELAY);
        assert!((c.image_scale - 1.25).abs() < 1e-6);
        assert_eq!(c.fov_v_deg, 0.0);
        assert_eq!(runtime, "C:\\Program Files\\X #1\\rt.json");
        assert_eq!(bad.len(), 2, "{bad:?}");
        let (c, _, bad) = parse("mandos = no\ndead_zone = 0,2\nvibration = 0.5\n");
        assert!(!c.controllers && bad.is_empty());
        assert!((c.dead_zone - 0.2).abs() < 1e-6 && (c.vibration - 0.5).abs() < 1e-6);
        assert_eq!(parse("vibration = off").0.vibration, 0.0);
        let (c, _, bad) = parse("puredark = si\npuredark_baseline = 0,064\n");
        assert!(c.puredark && (c.puredark_baseline - 0.064).abs() < 1e-6 && bad.is_empty());
        assert!(parse("own_other_eye = true\n").0.own_other_eye && !parse("").0.own_other_eye);
        assert!(parse("lens_view = true\n").0.lens_view && !parse("").0.lens_view);
        assert_eq!(parse("").0.hands_ahead, 0.0);
        let look = |t: &str| {
            let c = parse(t).0;
            [c.contrast, c.colour, c.shadows, c.sharpen]
        };
        assert_eq!(look(""), [0.0, 0.0, 0.0, 0.3]);
        assert_eq!(
            look("contraste = 0,35\ncolour = 3\nshadows = -2\nsharpen = 0.5\n"),
            [0.35, 1.0, -0.5, 0.5]
        );
        assert_eq!(parse("hands_ahead = 0.8\n").0.hands_ahead, 0.8);
        assert!(parse("dlss_per_eye = true\n").0.dlss_per_eye && !parse("").0.dlss_per_eye);
        let center = |v: &str| parse(&format!("dlss_center = {v}\n")).0.dlss_center;
        assert_eq!(
            [
                center("0.5"),
                center("0"),
                center("off"),
                center("0,1"),
                center("3")
            ],
            [0.5, 0.0, 0.0, 0.3, 0.7]
        );
        let c = parse("").0;
        assert!(c.dlss_center == 0.0 && !c.dlss_timing && !c.dlss_center_show);
        assert!(!parse("start_fixes = false\n").0.start_fixes && parse("").0.start_fixes);
        assert!(!parse("hdr_off = false\n").0.hdr_off && parse("").0.hdr_off);
        assert!(parse("engine_pacing = on\n").0.engine_pacing && !parse("").0.engine_pacing);
        assert_eq!(parse("").0.move_dir, MoveDir::Hand);
        assert_eq!(
            parse("direccion_paso = \"cabeza\"").0.move_dir,
            MoveDir::Head
        );
        assert_eq!(parse("move_dir = mando").0.move_dir, MoveDir::Hand);
        assert_eq!(parse("move_dir = sideways").2.len(), 1);
    }

    #[test]
    fn reads_the_stereo_settings() {
        let (c, _, bad) = parse("estereo = si\nstereo_strength = 1,5\nstereo_near = 0.15\nstereo_max = 0.5\nstereo_steps = 4\nstereo_width = 0\nstereo_hooks = no\n");
        assert!(bad.is_empty(), "{bad:?}");
        assert!(c.stereo && !c.stereo_hooks && c.stereo_width == 0 && c.stereo_steps == 8);
        assert!(
            (c.stereo_strength - 1.5).abs() < 1e-6
                && (c.stereo_near - 0.15).abs() < 1e-6
                && (c.stereo_max - 0.08).abs() < 1e-6
        );
        assert!(!Config::DEFAULT.stereo && Config::DEFAULT.stereo_hooks);
    }

    #[test]
    fn reads_the_panel_settings() {
        let (c, _, bad) = parse("ui_panel = no\nui_distance = 1,2\nui_width = 9\nui_height = -0.1\nui_follow_deg = 0\nui_pixels = 100\n");
        assert!(bad.is_empty(), "{bad:?}");
        assert!(!c.ui_panel && c.ui_pixels == 640 && c.ui_follow_deg == 0.0);
        assert!(
            (c.ui_distance - 1.2).abs() < 1e-6
                && (c.ui_width - 6.0).abs() < 1e-6
                && (c.ui_height + 0.1).abs() < 1e-6
        );
        assert!(Config::DEFAULT.ui_panel);
    }

    #[test]
    fn empty_text_is_the_defaults() {
        let (c, runtime, bad) = parse("");
        assert_eq!(c.delay_frames, Config::DEFAULT.delay_frames);
        assert_eq!(c.mode, Mode::Auto);
        assert!(runtime.is_empty() && bad.is_empty());
    }
}
