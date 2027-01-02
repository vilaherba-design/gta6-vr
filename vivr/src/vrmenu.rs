//! In-game settings menu for VR (0.9.59): what used to be keys and toml lines, in a menu drawn
//! with the game's own UI (VIper's menu movie, the same look as VIper's trainer menu), usable with
//! the Quest controllers inside the headset or with the keyboard.
//!
//! **Opening it.** Ctrl+Alt+M (rebindable as `[keys] vr_menu`), or both thumbsticks pressed in
//! and held half a second (host with the controllers' buttons, VRH1 flag bit 17).
//!
//! **Moving in it.** Controllers: left stick up/down picks a row, left/right changes its value,
//! A chooses (on/off, opens a page), B goes back (closes on the first page). Keyboard: arrows,
//! Enter, Backspace. While the menu is open the host gives the game the controllers at rest
//! (VRG1 offset 60, see PROTOCOLO_POSE.md), so the player does not walk while choosing.
//!
//! **Where the values go.** The headset's settings (picture, HUD panel, controllers) are the
//! host's: they are written into `viper_vr_host.toml` (the host reads it again whenever it
//! changes, so they apply at once; the first write of a session keeps the file as it was as
//! `viper_vr_host.toml.antes-menu`). The mod's own settings apply at once too and are saved with
//! VIper's settings (`mods\viper_vr\settings.toml`, which wins over viper_vr.toml at the next
//! start), so the 4096-byte limit of `viper_vr.toml` is not touched.
//!
//! The texts are written here in English; `spanish.rs` has each of them in Spanish, shown when
//! Windows is in Spanish. A new row needs its line there too (a test looks for it).
//!
//! Input is read on every hook call (any thread, lock-free but for a try-lock) and queued; the
//! menu itself (its state, the movie, the files) lives on VIper's home thread, in a timer.

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use viper::{Chord, Flow, Game, Key, Mod, Movie, MovieArg};

use crate::spanish::{self, t};
use crate::{adjust, Locked, Shared, FRAME};

/// VIper's menu movie (GPL-3.0, from VIper's `crates/viper/menu`): `root.viper_set` /
/// `root.viper_hide`.
static MENU_GFX: &[u8] = include_bytes!("../assets/menu.gfx");

// --- What the menu shows ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Src {
    /// `viper_vr_host.toml`.
    Host,
    /// This mod's settings.
    Mod,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A number from `min` to `max` in steps of `step`, shown with `dec` decimals and `unit`.
    Num {
        min: f32,
        max: f32,
        step: f32,
        dec: u8,
        unit: &'static str,
    },
    Bool,
    /// One of these (shown text, value, word written to the file).
    Choice(&'static [(&'static str, f32, &'static str)]),
    /// Opens page n.
    Page(u8),
    /// Runs something.
    Act(Act),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// VR on / off (as Numpad0).
    Vr,
    /// Measure height and arms (as Ctrl+Shift+Num5) and keep the result.
    Calibrate,
    /// Where the head looks becomes "ahead" (as Numpad5).
    Recenter,
    /// The weapon in the hand back as the game holds it (adjust.rs).
    Unadjust,
    Close,
    /// Closes the game, through the host (`vivr_host_exit`), at the second press.
    Exit,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    label: &'static str,
    key: &'static str,
    /// Other names the file may use for the same setting.
    aliases: &'static [&'static str],
    src: Src,
    kind: Kind,
    /// The value when the file says nothing.
    def: f32,
    desc: &'static str,
}

const fn num(
    label: &'static str,
    key: &'static str,
    src: Src,
    (min, max, step, dec): (f32, f32, f32, u8),
    unit: &'static str,
    def: f32,
    desc: &'static str,
) -> Item {
    Item {
        label,
        key,
        aliases: &[],
        src,
        kind: Kind::Num {
            min,
            max,
            step,
            dec,
            unit,
        },
        def,
        desc,
    }
}

const fn flag(
    label: &'static str,
    key: &'static str,
    src: Src,
    def: bool,
    desc: &'static str,
) -> Item {
    Item {
        label,
        key,
        aliases: &[],
        src,
        kind: Kind::Bool,
        def: if def { 1.0 } else { 0.0 },
        desc,
    }
}

const fn page(label: &'static str, n: u8, desc: &'static str) -> Item {
    Item {
        label,
        key: "",
        aliases: &[],
        src: Src::Mod,
        kind: Kind::Page(n),
        def: 0.0,
        desc,
    }
}

const fn act(label: &'static str, a: Act, desc: &'static str) -> Item {
    Item {
        label,
        key: "",
        aliases: &[],
        src: Src::Mod,
        kind: Kind::Act(a),
        def: 0.0,
        desc,
    }
}

/// The page of the weapon in the hand.
const PAGE_ADJUST: u8 = 8;
/// The look of the picture.
const PAGE_LOOK: u8 = 11;

const H: Src = Src::Host;
const M: Src = Src::Mod;

static MAIN: &[Item] = &[
    act("VR on", Act::Vr, "Turns VR on or off (same as Numpad0)."),
    act(
        "Recenter",
        Act::Recenter,
        "Look straight ahead, standing or sitting as you play, and press A (same as Numpad5).",
    ),
    page(
        "Picture",
        1,
        "Field of view, size and delay of the picture in the headset, 3D depth.",
    ),
    page(
        "HUD",
        2,
        "The floating panel with the game's HUD and menus.",
    ),
    page("Controllers", 3, "Vibration, dead zone and turning."),
    page(
        "Body",
        5,
        "Calibrate your height and arms, camera leads, the head.",
    ),
    page(
        "Weapons",
        6,
        "Two hands, aim dot, kick, reloading and throwing by hand.",
    ),
    page("Game", 4, "Sharp picture, sidestep, body turn."),
    page(
        "Being tested",
        10,
        "New things to try, not sure yet. All of them come turned off.",
    ),
    act(
        "Exit game",
        Act::Exit,
        "Closes the game as it is: save first. Press A, then A again.",
    ),
    act(
        "Close",
        Act::Close,
        "Closes the menu (also B or Ctrl+Alt+M). Everything is saved at once.",
    ),
];

/// What waits for its test in the game, all of it off by default.
static TESTING: &[Item] = &[
    flag("Steady lamps", "steady_lamps", M, false,
        "Lamps at the edge of the view no longer go off and on by themselves. May cost some smoothness."),
    flag("Hands at real size", "drawn_size", M, false,
        "The game draws the characters a little larger or smaller than their skeletons. This puts the hands right on your controllers (2 to 4 cm)."),
    flag("Real punches", "real_punches", M, false,
        "A fist hurts whoever it touches, where it touches them; an open hand pushes them; both fists before your face stop blows."),
    flag("Drag people by hand", "hand_people", M, false,
        "Close an empty hand's grip on somebody who lies there to take hold of them and drag them; let go in a swing to throw them."),
    flag("People stagger", "people_stagger", M, false,
        "A passer-by you run into is pushed away, harder the faster you were."),
    flag("Goods off shelves", "shelf_goods", M, false,
        "Hands also take the small things a shop keeps on its shelves; what stands on them comes down too. It needs picking things up to be on."),
    flag("Swim with your arms", "swim_arms", M, false,
        "In the water, push back with your hands to swim the way you look. The stick works as ever."),
    flag("Horn on the wheel", "wheel_horn", M, false,
        "Push the middle of the steering wheel with an open hand to sound the horn (as the left stick's click: nitrous in a car that has it)."),
];

static PICTURE: &[Item] = &[
    num("Field of view", "fov_margin", H, (0.80, 1.50, 0.01, 2), "x", 1.10,
        "How much wider than the headset the game draws (1.10 = 10 % more). If the world moves when you turn your head, change it."),
    num("Picture size", "image_scale", H, (0.50, 2.00, 0.01, 2), "x", 1.0,
        "Makes the game's picture bigger or smaller in the headset (1.00 = as the field of view says)."),
    num("Delay", "delay_frames", H, (0.0, 8.0, 1.0, 0), "", 1.0,
        "Frames of delay between turning your head and seeing it. If the picture shakes when you turn, try another value."),
    num("Prediction", "predict_ms", H, (0.0, 60.0, 1.0, 0), "ms", 0.0,
        "Predicts the head pose this many milliseconds ahead."),
    flag("3D depth", "stereo", H, false, "Depth taken from the game's depth buffer (costs some performance)."),
    num("Depth strength", "stereo_strength", H, (0.0, 3.0, 0.1, 1), "", 1.0,
        "How much depth the 3D gives (with 3D depth on)."),
    Item {
        label: "Mode",
        key: "mode",
        aliases: &[],
        src: H,
        kind: Kind::Choice(&[("Auto", 0.0, "auto"), ("Screen", 1.0, "pantalla"), ("VR", 2.0, "vr")]),
        def: 0.0,
        desc: "Auto: VR when turned on, a flat screen in menus (and in cutscenes, without Scenes in 3D).",
    },
    num("Screen distance", "screen_distance", H, (0.5, 10.0, 0.1, 1), "m", 2.2,
        "How far away the flat screen hangs (menus)."),
    num("Screen width", "screen_width", H, (0.5, 20.0, 0.1, 1), "m", 3.2, "The width of the flat screen."),
    flag("Scenes in 3D", "scenes_3d", M, true,
        "You are inside the game's cutscenes and look round with your head. Off: the flat screen."),
    page("Look", PAGE_LOOK, "Contrast, colour, shadows and sharpening. You see each change at once."),
];

/// The look of the game's picture in the headset (the host's render.rs, `look`).
static LOOK: &[Item] = &[
    num(
        "Contrast",
        "contrast",
        H,
        (-0.5, 1.0, 0.05, 2),
        "",
        0.0,
        "More makes dark things darker and light ones lighter. 0: as the game draws it.",
    ),
    num(
        "Colour",
        "colour",
        H,
        (-1.0, 1.0, 0.05, 2),
        "",
        0.0,
        "More makes colours stronger, the dull ones most. 0: as the game draws it.",
    ),
    num(
        "Shadows",
        "shadows",
        H,
        (-0.5, 1.0, 0.05, 2),
        "",
        0.0,
        "More lets you see better in the dark; less makes it deeper. 0: as the game draws it.",
    ),
    num(
        "Sharpening",
        "sharpen",
        H,
        (0.0, 1.0, 0.05, 2),
        "",
        0.3,
        "More looks crisper; too much draws hard edges and makes leaves and wires shimmer.",
    ),
];

static HUD: &[Item] = &[
    Item {
        label: "Menu size",
        key: "menu_size",
        aliases: &[],
        src: M,
        kind: Kind::Choice(&[("Normal", 1.0, "1"), ("Large", 1.5, "1.5"), ("Double", 1.9, "2")]),
        def: 1.9,
        desc: "The size of this menu. Bigger shows fewer rows at a time (they scroll by themselves).",
    },
    Item {
        label: "HUD panel",
        key: "ui_panel",
        aliases: &["panel_hud"],
        src: H,
        kind: Kind::Bool,
        def: 1.0,
        desc: "The game's HUD and menus on a separate sharp panel (with larp in VR UI mode).",
    },
    num("Distance", "ui_distance", H, (0.4, 5.0, 0.05, 2), "m", 1.5, "How far away the panel floats."),
    num("Size", "ui_width", H, (0.2, 6.0, 0.05, 2), "m", 1.4, "The width of the panel."),
    num("Height", "ui_height", H, (-2.0, 2.0, 0.05, 2), "m", -0.05, "Moves the panel up or down from your eyes."),
    num("Follow your gaze", "ui_follow_deg", H, (0.0, 90.0, 5.0, 0), "°", 20.0,
        "The panel follows you when you look more than this many degrees to a side (0 = always in front)."),
    flag("Radar on wrist", "ui_wrist", H, true,
        "Look at the back of your left wrist, like a watch, to see the radar and your ammo."),
    page("Watch and subtitles", 12, "The watch on your wrist, the police alert, the heartbeat, the rounds on the gun and the subtitles by who speaks."),
    flag("Hide the crosshair", "ui_hide_reticle", H, true,
        "Hides the game's aiming cross in the middle of the panel: you aim with your hand."),
    num("Brightness", "ui_brightness", H, (0.2, 3.0, 0.05, 2), "", 1.0, "The brightness of the panel."),
];

/// What tells you things without the panel (0.9.258).
static TELLING: &[Item] = &[
    flag("Only on the wrist", "ui_wrist_only", H, true,
        "What your wrist shows (radar, stars, ammo, health) is left out of the panel. The rest stays there."),
    flag("Watch on wrist", "ui_watch", H, true,
        "On that same wrist, a watch with the game's hour, your health (outer ring), your armour (blue ring) and your wanted stars."),
    flag("Police alert", "police_alert", H, true,
        "With each new wanted star the watch flashes red and blue, and your left controller buzzes twice."),
    flag("Heartbeat", "heartbeat", H, true,
        "With a quarter of your health or less, both controllers beat like a heart, faster the worse you are."),
    flag("Rounds on the gun", "gun_rounds", H, true,
        "Hold your gun up and look at it to see beside it the rounds in it and those you carry. Never while you aim."),
    flag("Subtitles by speaker", "ui_speaker", H, true,
        "What people say is written under whoever says it. Your own lines, and phone calls, stay on the panel."),
];

static CONTROLS: &[Item] = &[
    num("Vibration", "vibration", H, (0.0, 1.0, 0.1, 1), "", 1.0, "Strength of the controllers' vibration (0 = none)."),
    num("Dead zone", "dead_zone", H, (0.0, 0.5, 0.01, 2), "", 0.12, "How far the sticks must move before they count."),
    Item {
        label: "Turn",
        key: "snap_turn",
        aliases: &[],
        src: M,
        kind: Kind::Choice(&[
            ("Smooth", 0.0, "0"),
            ("15°", 15.0, "15"),
            ("30°", 30.0, "30"),
            ("45°", 45.0, "45"),
            ("60°", 60.0, "60"),
            ("90°", 90.0, "90"),
        ]),
        def: 0.0,
        desc: "Right stick: the game's smooth turn, or snap turns of this many degrees (on foot, with the headset).",
    },
    flag("Look back", "look_back", M, true,
        "Right stick pulled back: on foot you turn round, and in a vehicle you see what is behind while you hold it."),
    flag("Each gun its own", "gun_rumble", M, true,
        "Every kind of gun shakes the controllers its own way, and only the hands that hold it."),
    flag("Steer by hand", "wheel_hand", H, true,
        "In a vehicle: close the right grip to take hold of the wheel, and turn it with your hand."),
    flag("Both hands on wheel", "wheel_two_hands", H, true,
        "In a car the left grip takes the wheel too, with the hand on it. Anywhere else it draws your pistol."),
    flag("Weapon wheel in 3D", "wheel_3d", M, true,
        "The weapon wheel opens over the VR view. Off: the game goes to a flat screen while it is open."),
    flag("Pick things up", "hand_grab", M, true,
        "An empty hand by something small and loose feels a buzz: close the grip to take it, swing and let go to throw it."),
    flag("Throw by hand", "hand_throw", M, true,
        "Grenades and bottles fly the way your arm throws them: hold the trigger, swing and let go. With the hand still, the game throws."),
];

static GAME: &[Item] = &[
    flag("Sharp picture", "sharp", M, true,
        "Removes motion blur, depth of field, vignette and aberration while VR is on."),
    flag("Hide the body", "hide_body", M, false, "Hides the character's whole body while VR is on."),
    flag("Turn the body", "turn_body", M, true, "Standing still, the body turns to where you look past the angle below."),
    num("Turn angle", "turn_angle", M, (10.0, 150.0, 5.0, 0), "°", 45.0,
        "How far you must look to a side, standing still, for the body to turn."),
    flag("Sidestep", "strafe", M, true, "On foot, the body keeps facing ahead when you walk sideways or backwards."),
    flag("Food from chest", "body_food", M, true,
        "Left hand to the left of your chest: close the grip and go straight up to your mouth to eat food or medicine you carry. Kept still, the grip opens the weapon wheel."),
    flag("Lean on the bike", "bike_lean", M, true,
        "On a motorbike or a bicycle, lean your body ahead or back to move the rider's weight."),
    flag("Turn with the chute", "chute_turns", M, true,
        "Under the parachute the view turns with the body. Off: it stays, and you turn your head."),
    flag("Doors by hand", "hand_doors", M, true,
        "Close a grip on a door and move it with your hand, or push it open."),
    flag("Guide lights", "guides", M, true,
        "Low on rounds, a ring shows where to take the magazine and where it goes in; also on doors and things in reach."),
];

static BODY: &[Item] = &[
    act("Calibrate", Act::Calibrate,
        "Stand straight with your arms out to the sides and press A: measures your height and arms in 4 s and saves them."),
    num("Height", "player_height", M, (1.20, 2.30, 0.01, 2), "m", 0.0,
        "Your height (set by Calibrate; fine-tune it here). Uncalibrated, the character's height is used."),
    num("Arm length", "arm_length", M, (0.40, 0.90, 0.01, 2), "m", 0.0,
        "From shoulder to wrist (set by Calibrate; fine-tune it here)."),
    flag("Camera leads", "camera_lead", M, true,
        "Like VRIK: the view is your head and the body follows it (otherwise the camera rides the character's head)."),
    flag("Crouch and lean", "head_position", M, true,
        "When you really crouch or lean, the view moves with you."),
    flag("Body follows you", "body_lean", M, true,
        "The character's body crouches and leans when you do. Off, the body stays as the game poses it and only the view moves."),
    flag("Hide the head", "head_hide", M, true, "The character's head shrinks so it doesn't block the view."),
    flag("Eye camera (test)", "eye_follow", M, false,
        "Experimental: the view sits at the character's eyes, turned to where you look, smoothed against sickness."),
    flag("Play seated", "seated", M, false,
        "For playing in a chair: sit up straight and turn it on. The character stands; bend down to lower the view."),
    flag("Climb by hand", "climb_hands", M, true,
        "On a ladder, close your hand on a rung (grip) and pull down to climb, push up to go down. The stick works too."),
];

static WEAPONS: &[Item] = &[
    Item {
        label: "Virtual stock",
        key: "virtual_stock",
        aliases: &[],
        src: M,
        kind: Kind::Choice(&[("Off", 0.0, "0"), ("Light", 1.0, "1"), ("Medium", 2.0, "2"), ("Strong", 3.0, "3")]),
        def: 2.0,
        desc: "A long gun held with both hands trembles less, as with its stock at your shoulder. Turning it is as quick as before.",
    },
    flag("Rifle scope", "scope", M, true,
        "Bring a sniper rifle to your eye and you see through its scope."),
    num("Scope zoom", "scope_zoom", M, (2.0, 10.0, 0.5, 1), "x", 4.0, "How much the scope of a sniper rifle brings things closer."),
    flag("Aim dot", "aim_dot", M, false, "A dot where the bullet from the gun in your hand will hit (also Ctrl+Num0)."),
    num("Weapon kick", "gun_kick", M, (0.0, 2.0, 0.25, 2), "", 1.0,
        "How hard the gun jumps in your hands when you fire (0 = none). Held with both hands it jumps less."),
    Item {
        label: "Straight bullets",
        key: "no_spread",
        aliases: &[],
        src: M,
        kind: Kind::Choice(&[("Off", 0.0, "0"), ("Not shotguns", 1.0, "1"), ("All guns", 2.0, "2")]),
        def: 2.0,
        desc: "Your bullets go exactly where the gun points. Not shotguns: their pellets still spread. Off: the game's own spread.",
    },
    flag("Shoot while jumping", "air_fire", M, true,
        "The gun stays in your hand when you jump or fall, and it fires. Off: the game puts it away until you land."),
    flag("Knives and bats", "blade_swing", M, true,
        "Hold the right trigger and swing your arm fast to hit. Off: the right trigger attacks."),
    page("Reloading", 7, "Magazines, slides, pumps and loose rounds, all with your hands."),
    page("Holding them", 9, "Both hands on long guns, the fingers, the long gun on your back."),
    page("Weapon in hand", 8, "Move and turn the weapon you hold until it sits right in your hand. Each one keeps its own."),
];

static RELOADING: &[Item] = &[
    flag("Magazine in hand", "mag_show", M, true,
        "Reloading by hand, you see the magazine come up from your belt and go into the gun."),
    flag("Empty one drops", "mag_drops", M, true,
        "With no rounds left, the empty magazine falls out of the gun and leaves it ready for the new one."),
    flag("Reload sounds", "reload_sounds", M, true, "The game's magazine sounds when you reload by hand."),
    flag("Reload only by hand", "reload_only_hand", M, true,
        "The game no longer reloads for you: close your left grip at your belt to take a magazine, and put it in the gun."),
    flag("Pull the slide", "rack_slide", M, true,
        "A pistol loaded from empty: draw the slide back with your left hand before you can fire."),
    flag("Pull the bolt", "pull_bolt", M, true,
        "A rifle or submachine gun loaded from empty: draw its own handle back with your left hand before you can fire."),
    flag("Pump the shotgun", "pump_shots", M, true,
        "A pump shotgun: after every shot, draw the pump back and push it ahead with your left hand."),
    flag("Rounds one by one", "loose_rounds", M, true,
        "Shotguns and revolvers take one round at a time from your belt. Off: all of them at once."),
    flag("Open the barrels", "break_open", M, true,
        "Double-barrel shotguns: close your left grip on the barrels and pull down to open, load, and lift them to shut. X does it too."),
];

static HOLDING: &[Item] = &[
    flag("Two-handed weapons", "two_hand", M, true,
        "With a long gun, your other hand holds the barrel when you bring it close."),
    flag("Fingers on each gun", "gun_fingers", M, true, "Your left hand holds every gun with its own grip."),
    flag("Tools in the hand", "hand_tools", M, true,
        "Binoculars, rod and flashlight work with the triggers. Bring the binoculars to your eyes to look; right stick: zoom."),
    flag("Minigame trigger", "minigame_trigger", M, true,
        "Empty hands: tap the right trigger with your hand still and it is the game's (lock-pick gun). Slim jims and safes get the stick too."),
    flag("Long gun on back", "gun_on_back", M, true,
        "With a pistol or the phone out, the long gun goes on your back instead of in your left hand."),
];

/// The weapon in the hand moved to the player's liking (adjust.rs, `KEYS`): kept per weapon in the
/// mod's store, not among the settings.
static ADJUST: &[Item] = &[
    num(
        "Ahead or back",
        "adj_ahead",
        M,
        (-adjust::MOST_CM, adjust::MOST_CM, 0.5, 1),
        "cm",
        0.0,
        "Along the weapon. Hold it as if to aim while you change it.",
    ),
    num(
        "Up or down",
        "adj_up",
        M,
        (-adjust::MOST_CM, adjust::MOST_CM, 0.5, 1),
        "cm",
        0.0,
        "Towards its top.",
    ),
    num(
        "Right or left",
        "adj_right",
        M,
        (-adjust::MOST_CM, adjust::MOST_CM, 0.5, 1),
        "cm",
        0.0,
        "More is to the right.",
    ),
    num(
        "Muzzle up or down",
        "adj_tilt",
        M,
        (-adjust::MOST_DEG, adjust::MOST_DEG, 1.0, 0),
        "°",
        0.0,
        "Tilts it up from your hand. The bullets go where the weapon points.",
    ),
    num(
        "Muzzle to a side",
        "adj_turn",
        M,
        (-adjust::MOST_DEG, adjust::MOST_DEG, 1.0, 0),
        "°",
        0.0,
        "More is to the right.",
    ),
    num(
        "Rolled to a side",
        "adj_roll",
        M,
        (-adjust::MOST_DEG, adjust::MOST_DEG, 1.0, 0),
        "°",
        0.0,
        "Leans its top to a side. More is to the right.",
    ),
    act(
        "Back to normal",
        Act::Unadjust,
        "This weapon sits in your hand as it did at first.",
    ),
];

fn page_items(n: u8) -> &'static [Item] {
    match n {
        5 => BODY,
        6 => WEAPONS,
        7 => RELOADING,
        8 => ADJUST,
        9 => HOLDING,
        10 => TESTING,
        PAGE_LOOK => LOOK,
        12 => TELLING,
        1 => PICTURE,
        2 => HUD,
        3 => CONTROLS,
        4 => GAME,
        _ => MAIN,
    }
}

fn page_title(n: u8) -> &'static str {
    match n {
        1 => "Picture",
        2 => "HUD",
        3 => "Controllers",
        4 => "Game",
        5 => "Body",
        6 => "Weapons",
        7 => "Reloading",
        8 => "Weapon in hand",
        9 => "Holding them",
        10 => "Being tested",
        PAGE_LOOK => "Look",
        12 => "Watch and subtitles",
        _ => "VR",
    }
}

// --- Pure helpers (tested) -------------------------------------------------------------------------

/// The value `v` moved `dir` steps (-1 or 1) and kept in range; for a choice, the next one.
fn stepped(kind: Kind, v: f32, dir: i32) -> f32 {
    match kind {
        Kind::Num { min, max, step, .. } => {
            if v < min - 1e-4 {
                // Not set yet (an uncalibrated height): start from the middle.
                return min + libm::roundf((max - min) / 2.0 / step) * step;
            }
            let n = libm::roundf((v - min) / step) + dir as f32;
            (min + n * step).clamp(min, max)
        }
        Kind::Bool => {
            if dir > 0 {
                1.0
            } else {
                0.0
            }
        }
        Kind::Choice(list) => {
            let i = choice_index(list, v) as i32 + dir;
            list[i.clamp(0, list.len() as i32 - 1) as usize].1
        }
        Kind::Page(_) | Kind::Act(_) => v,
    }
}

fn choice_index(list: &[(&str, f32, &str)], v: f32) -> usize {
    let mut best = 0;
    for (i, c) in list.iter().enumerate() {
        if (c.1 - v).abs() < (list[best].1 - v).abs() {
            best = i;
        }
    }
    best
}

/// A number as written: `dec` decimals, with a decimal comma when `comma` (shown on screen).
fn fmt_num(v: f32, dec: u8, comma: bool) -> String {
    let s = alloc::format!("{:.*}", dec as usize, v);
    let s = if s == "-0" || s.starts_with("-0") && s.trim_start_matches(['-', '0', '.']).is_empty()
    {
        alloc::format!("{:.*}", dec as usize, 0.0f32)
    } else {
        s
    };
    if comma {
        s.replace('.', ",")
    } else {
        s
    }
}

/// What the row shows on its right.
fn shown(item: &Item, v: f32) -> String {
    match item.kind {
        Kind::Num { min, .. } if v < min - 1e-4 => String::from(t("not calibrated ›")),
        Kind::Num {
            dec,
            unit,
            min,
            max,
            ..
        } => {
            let left = if v > min + 1e-4 { "‹ " } else { "  " };
            let right = if v < max - 1e-4 { " ›" } else { "  " };
            let sep = if unit.is_empty() || unit == "°" || unit == "x" {
                ""
            } else {
                " "
            };
            alloc::format!("{left}{}{sep}{unit}{right}", fmt_num(v, dec, spanish::on()))
        }
        Kind::Choice(list) => {
            let i = choice_index(list, v);
            let left = if i > 0 { "‹ " } else { "  " };
            let right = if i + 1 < list.len() { " ›" } else { "  " };
            alloc::format!("{left}{}{right}", t(list[i].0))
        }
        _ => String::new(),
    }
}

/// The value as the file takes it.
fn file_word(item: &Item, v: f32) -> String {
    match item.kind {
        Kind::Num { dec, .. } => fmt_num(v, dec, false),
        Kind::Bool => String::from(if v > 0.5 { "true" } else { "false" }),
        Kind::Choice(list) => String::from(list[choice_index(list, v)].2),
        _ => String::new(),
    }
}

/// The text of a `key = value` line without its comment and quotes, if `line` sets `key`.
fn line_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let body = line.split('#').next().unwrap_or("").trim();
    let (k, v) = body.split_once('=')?;
    (k.trim().eq_ignore_ascii_case(key)).then(|| v.trim().trim_matches('"').trim())
}

/// The last value `text` gives `key` (or one of its aliases), as the host reads it.
fn find_value<'a>(text: &'a str, keys: &[&str]) -> Option<&'a str> {
    let mut found = None;
    for line in text.lines() {
        if let Some(v) = keys.iter().find_map(|k| line_value(line, k)) {
            found = Some(v);
        }
    }
    found
}

/// Reads a value word the way the host does.
fn parse_word(item: &Item, w: &str) -> Option<f32> {
    let low = w.to_ascii_lowercase();
    match item.kind {
        Kind::Bool => match low.as_str() {
            "true" | "1" | "si" | "sí" | "yes" | "on" => Some(1.0),
            "false" | "0" | "no" | "off" => Some(0.0),
            _ => None,
        },
        Kind::Choice(list) => list
            .iter()
            .find(|c| c.2.eq_ignore_ascii_case(&low) || c.0.eq_ignore_ascii_case(&low))
            .map(|c| c.1)
            .or_else(|| low.replace(',', ".").parse::<f32>().ok()),
        Kind::Num { min, max, .. } => {
            // vibration also takes on/off.
            match low.as_str() {
                "true" | "on" | "si" | "sí" | "yes" => Some(max),
                "false" | "off" | "no" => Some(min),
                _ => low
                    .replace(',', ".")
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(min, max)),
            }
        }
        _ => None,
    }
}

/// `text` with every line that sets `keys[0]` (or an alias) set to `word`, comments kept; the line
/// is added at the end when there is none.
fn with_value(text: &str, keys: &[&str], word: &str) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let ending = &line[bare.len()..];
        if keys.iter().any(|k| line_value(bare, k).is_some()) {
            let comment = bare.find('#').map(|i| &bare[i..]).unwrap_or("");
            let indent = &bare[..bare.len() - bare.trim_start().len()];
            out.push_str(indent);
            out.push_str(keys[0]);
            out.push_str(" = ");
            out.push_str(word);
            if !comment.is_empty() {
                out.push_str("  ");
                out.push_str(comment);
            }
            out.push_str(ending);
            done = true;
        } else {
            out.push_str(line);
        }
    }
    if !done {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(if out.contains("\r\n") { "\r\n" } else { "\n" });
        }
        let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
        out.push_str(keys[0]);
        out.push_str(" = ");
        out.push_str(word);
        out.push_str("  # VR menu");
        out.push_str(nl);
    }
    out
}

fn keys_of(item: &Item) -> Vec<&'static str> {
    let mut k = alloc::vec![item.key];
    k.extend_from_slice(item.aliases);
    k
}

/// The rows as the movie takes them: `kind \t label \t detail`, one per line.
fn encode_row(out: &mut String, kind: &str, label: &str, detail: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(kind);
    out.push('\t');
    out.push_str(label);
    out.push('\t');
    out.push_str(detail);
}

// --- Input (every hook call, any thread) -----------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    /// Open or close (the controllers' combination).
    Toggle,
}

/// What is held right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    select: bool,
    back: bool,
    /// Both thumbsticks pressed in.
    combo: bool,
}

const REPEAT_FIRST_US: u64 = 400_000;
const REPEAT_EVERY_US: u64 = 110_000;
const COMBO_US: u64 = 500_000;
const QUEUE_MAX: usize = 16;

/// Presses and auto-repeat, turned into [`Nav`]s.
struct Input {
    last: Held,
    /// When the direction held now was first pressed, and when it last fired.
    dir_since: u64,
    dir_fired: u64,
    combo_since: Option<u64>,
    combo_fired: bool,
    queue: Vec<Nav>,
}

impl Input {
    const fn new() -> Self {
        Self {
            last: Held {
                up: false,
                down: false,
                left: false,
                right: false,
                select: false,
                back: false,
                combo: false,
            },
            dir_since: 0,
            dir_fired: 0,
            combo_since: None,
            combo_fired: false,
            queue: Vec::new(),
        }
    }

    fn push(&mut self, n: Nav) {
        if self.queue.len() < QUEUE_MAX {
            self.queue.push(n);
        }
    }

    /// One look at what is held, at `now` (us). `open`: the menu takes the other inputs.
    fn feed(&mut self, h: Held, now: u64, open: bool) {
        // The combination opens and closes, once per hold.
        if h.combo {
            let since = *self.combo_since.get_or_insert(now);
            if !self.combo_fired && now.saturating_sub(since) >= COMBO_US {
                self.combo_fired = true;
                self.push(Nav::Toggle);
            }
        } else {
            self.combo_since = None;
            self.combo_fired = false;
        }
        if !open || h.combo {
            self.last = h;
            return;
        }
        let dir = |x: &Held| {
            if x.up {
                Some(Nav::Up)
            } else if x.down {
                Some(Nav::Down)
            } else if x.left {
                Some(Nav::Left)
            } else if x.right {
                Some(Nav::Right)
            } else {
                None
            }
        };
        match (dir(&h), dir(&self.last)) {
            (Some(d), prev) if prev != Some(d) => {
                self.push(d);
                self.dir_since = now;
                self.dir_fired = now;
            }
            (Some(d), _) => {
                if now.saturating_sub(self.dir_since) >= REPEAT_FIRST_US
                    && now.saturating_sub(self.dir_fired) >= REPEAT_EVERY_US
                {
                    self.push(d);
                    self.dir_fired = now;
                }
            }
            (None, _) => {}
        }
        if h.select && !self.last.select {
            self.push(Nav::Select);
        }
        if h.back && !self.last.back {
            self.push(Nav::Back);
        }
        self.last = h;
    }
}

static INPUT: Locked<Input> = Locked::new(Input::new());
/// The menu is on screen (set by the timer).
static OPEN: AtomicBool = AtomicBool::new(false);

// The controllers' block (VRH1, read only) and the game block (VRG1, offset 60 written).
const HANDS_NAME: &str = "Local\\ViperVrHands";
const HANDS_MAGIC: u32 = 0x3148_5256;
const GAME_NAME: &str = "Local\\ViperVrGame";
const GAME_MAGIC: u32 = 0x3147_5256;
/// VRH1 flags: the buttons at hand+36 (bit 17), the left stick at 120 (bit 18).
const HANDS_BUTTONS: u32 = 1 << 17;
const HANDS_LEFT_STICK: u32 = 1 << 18;
const BTN_FACE_LOW: u32 = 1; // A / X
const BTN_FACE_HIGH: u32 = 1 << 1; // B / Y
const BTN_STICK: u32 = 1 << 2;
/// VRG1 offset 60: counts up on every hook call while the menu is open (the host rests the pad).
const GAME_MENU_BEAT: usize = 60;
const STICK_ON: f32 = 0.6;

static HANDS: AtomicUsize = AtomicUsize::new(0);
static GAME_BLOCK: AtomicUsize = AtomicUsize::new(0);
static NEXT_OPEN_US: AtomicU32 = AtomicU32::new(0);
static BEAT: AtomicU32 = AtomicU32::new(0);

type OpenFileMappingW = unsafe extern "system" fn(u32, i32, *const u16) -> *mut c_void;
type MapViewOfFile = unsafe extern "system" fn(*mut c_void, u32, u32, u32, usize) -> *mut c_void;

fn kernel(name: &str) -> Option<*const c_void> {
    unsafe {
        viper::host::resolve_proc("kernelbase.dll", name)
            .or_else(|| viper::host::resolve_proc("kernel32.dll", name))
    }
}

fn wide(s: &str) -> Vec<u16> {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    w.push(0);
    w
}

fn map_block(name: &str, size: usize, write: bool) -> usize {
    let (Some(open), Some(map)) = (kernel("OpenFileMappingW"), kernel("MapViewOfFile")) else {
        return 0;
    };
    let open: OpenFileMappingW = unsafe { core::mem::transmute(open) };
    let map: MapViewOfFile = unsafe { core::mem::transmute(map) };
    let access = if write { 0x0004 | 0x0002 } else { 0x0004 };
    let n = wide(name);
    let h = unsafe { open(access, 0, n.as_ptr()) };
    if h.is_null() {
        return 0;
    }
    let v = unsafe { map(h, access, 0, 0, size) };
    v as usize
}

fn open_blocks(now_us: u64) {
    if HANDS.load(Ordering::Relaxed) != 0 && GAME_BLOCK.load(Ordering::Relaxed) != 0 {
        return;
    }
    // Retry once a second (u32 of ms wraps after 49 days: fine for a retry clock).
    let now_ms = (now_us / 1000) as u32;
    let next = NEXT_OPEN_US.load(Ordering::Relaxed);
    if next != 0 && now_ms.wrapping_sub(next) > u32::MAX / 2 {
        return;
    }
    NEXT_OPEN_US.store(now_ms.wrapping_add(1000) | 1, Ordering::Relaxed);
    if HANDS.load(Ordering::Relaxed) == 0 {
        HANDS.store(map_block(HANDS_NAME, 128, false), Ordering::Relaxed);
    }
    if GAME_BLOCK.load(Ordering::Relaxed) == 0 {
        GAME_BLOCK.store(map_block(GAME_NAME, 64, true), Ordering::Relaxed);
    }
}

fn rd32(base: usize, off: usize) -> u32 {
    unsafe { core::ptr::read_volatile((base + off) as *const u32) }
}

/// The controllers' buttons (left, right) and left stick, if the host publishes them.
fn controllers() -> Option<([u32; 2], [f32; 2])> {
    let base = HANDS.load(Ordering::Relaxed);
    if base == 0 || rd32(base, 0) != HANDS_MAGIC {
        return None;
    }
    for _ in 0..4 {
        let s1 = rd32(base, 8);
        if s1 & 1 == 1 {
            continue;
        }
        core::sync::atomic::fence(Ordering::Acquire);
        let flags = rd32(base, 12);
        let b = [rd32(base, 32 + 36), rd32(base, 72 + 36)];
        let stick = [
            f32::from_bits(rd32(base, 120)),
            f32::from_bits(rd32(base, 124)),
        ];
        core::sync::atomic::fence(Ordering::Acquire);
        if rd32(base, 8) != s1 {
            continue;
        }
        if flags & HANDS_BUTTONS == 0 {
            return None;
        }
        let stick = if flags & HANDS_LEFT_STICK != 0 && stick.iter().all(|v| v.is_finite()) {
            stick
        } else {
            [0.0, 0.0]
        };
        return Some((b, stick));
    }
    None
}

const VK_BACK: i32 = 0x08;
const VK_RETURN: i32 = 0x0D;
const VK_LEFT: i32 = 0x25;
const VK_UP: i32 = 0x26;
const VK_RIGHT: i32 = 0x27;
const VK_DOWN: i32 = 0x28;

/// The VR menu is open (0.9.87: the on-foot flag for the host is off meanwhile).
pub(crate) fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// Every hook call (any thread): reads the keyboard and the controllers and queues what the menu
/// is to do; while the menu is open, tells the host to keep the pad from the game.
pub(crate) fn on_hook_call(now_us: u64) {
    open_blocks(now_us);
    let open = OPEN.load(Ordering::Relaxed);
    let mut h = Held::default();
    if let Some((b, stick)) = controllers() {
        h.combo = b[0] & BTN_STICK != 0
            && b[1] & BTN_STICK != 0
            && (open || OWN_MENU.load(Ordering::Relaxed));
        if open {
            h.select = b[1] & BTN_FACE_LOW != 0;
            h.back = b[1] & BTN_FACE_HIGH != 0;
            h.up = stick[1] > STICK_ON;
            h.down = stick[1] < -STICK_ON;
            h.left = stick[0] < -STICK_ON;
            h.right = stick[0] > STICK_ON;
        }
    }
    if open && viper_rt::win32::focused_window().is_some() {
        let k = viper_rt::win32::async_key_down;
        h.up |= k(VK_UP);
        h.down |= k(VK_DOWN);
        h.left |= k(VK_LEFT);
        h.right |= k(VK_RIGHT);
        h.select |= k(VK_RETURN);
        h.back |= k(VK_BACK);
    }
    let thread = viper_rt::sys::thread_id();
    let _ = INPUT.try_with(thread, |i| i.feed(h, now_us, open));
    if open {
        let g = GAME_BLOCK.load(Ordering::Relaxed);
        if g != 0 && rd32(g, 0) == GAME_MAGIC {
            let beat = BEAT.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            unsafe { core::ptr::write_volatile((g + GAME_MENU_BEAT) as *mut u32, beat) };
        }
    }
}

// --- Files (home thread) ---------------------------------------------------------------------------

type CreateFileW = unsafe extern "system" fn(
    *const u16,
    u32,
    u32,
    *const c_void,
    u32,
    u32,
    *mut c_void,
) -> *mut c_void;
type ReadFile = unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32;
type WriteFile =
    unsafe extern "system" fn(*mut c_void, *const u8, u32, *mut u32, *mut c_void) -> i32;
type CloseHandle = unsafe extern "system" fn(*mut c_void) -> i32;
type MoveFileExW = unsafe extern "system" fn(*const u16, *const u16, u32) -> i32;
type CopyFileW = unsafe extern "system" fn(*const u16, *const u16, i32) -> i32;
type GetFileAttributesW = unsafe extern "system" fn(*const u16) -> u32;
type GetModuleFileNameW = unsafe extern "system" fn(*mut c_void, *mut u16, u32) -> u32;
type GetModuleHandleW = unsafe extern "system" fn(*const u16) -> *mut c_void;

const INVALID: *mut c_void = usize::MAX as *mut c_void;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const CREATE_ALWAYS: u32 = 2;
const SHARE_ALL: u32 = 7;
const NO_ATTRIBUTES: u32 = u32::MAX;
const DIRECTORY: u32 = 0x10;

macro_rules! api {
    ($name:literal as $t:ty) => {
        match kernel($name) {
            Some(p) => unsafe { core::mem::transmute::<*const c_void, $t>(p) },
            None => return None,
        }
    };
}

fn module_dir(module: *mut c_void) -> Option<String> {
    let get: GetModuleFileNameW = api!("GetModuleFileNameW" as GetModuleFileNameW);
    let mut buf = [0u16; 1024];
    let n = unsafe { get(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..n]);
    path.rfind('\\').map(|i| String::from(&path[..i]))
}

fn attributes(path: &str) -> u32 {
    match kernel("GetFileAttributesW") {
        Some(p) => {
            let f: GetFileAttributesW = unsafe { core::mem::transmute(p) };
            unsafe { f(wide(path).as_ptr()) }
        }
        None => NO_ATTRIBUTES,
    }
}

/// Where the host reads its settings, as the host itself decides (`logger.rs` there): beside its DLL
/// when they are there (the launcher's own folder), else `<program folder>\mods` when it exists,
/// else beside the DLL. `None`: no host loaded.
fn host_toml() -> Option<String> {
    let handle: GetModuleHandleW = api!("GetModuleHandleW" as GetModuleHandleW);
    // `vivr_host.dll`, or the old name `viper_vr_host.dll`.
    let mut host = unsafe { handle(wide("vivr_host.dll").as_ptr()) };
    if host.is_null() {
        host = unsafe { handle(wide("viper_vr_host.dll").as_ptr()) };
    }
    if host.is_null() {
        return None;
    }
    let beside_game = module_dir(core::ptr::null_mut())
        .map(|d| alloc::format!("{d}\\mods"))
        .filter(|d| {
            let a = attributes(d);
            a != NO_ATTRIBUTES && a & DIRECTORY != 0
        });
    let beside_dll = module_dir(host);
    let own_folder = beside_dll
        .clone()
        .filter(|d| attributes(&alloc::format!("{d}\\vivr_host.toml")) != NO_ATTRIBUTES);
    let dir = own_folder.or(beside_game).or(beside_dll)?;
    // The host reads `vivr_host.toml`, or the old `viper_vr_host.toml` while the new one is missing.
    let new = alloc::format!("{dir}\\vivr_host.toml");
    let old = alloc::format!("{dir}\\viper_vr_host.toml");
    if attributes(&new) == NO_ATTRIBUTES && attributes(&old) != NO_ATTRIBUTES {
        Some(old)
    } else {
        Some(new)
    }
}

fn read_text(path: &str) -> Option<String> {
    let create: CreateFileW = api!("CreateFileW" as CreateFileW);
    let read: ReadFile = api!("ReadFile" as ReadFile);
    let close: CloseHandle = api!("CloseHandle" as CloseHandle);
    let h = unsafe {
        create(
            wide(path).as_ptr(),
            GENERIC_READ,
            SHARE_ALL,
            core::ptr::null(),
            OPEN_EXISTING,
            0,
            core::ptr::null_mut(),
        )
    };
    if h == INVALID || h.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut got = 0u32;
        let ok = unsafe {
            read(
                h,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut got,
                core::ptr::null_mut(),
            )
        };
        if ok == 0 || got == 0 || out.len() > 256 * 1024 {
            break;
        }
        out.extend_from_slice(&buf[..got as usize]);
    }
    unsafe { close(h) };
    let text = String::from_utf8_lossy(&out).into_owned();
    Some(text.trim_start_matches('\u{feff}').into())
}

/// Writes `text` to `path` through a temporary file swapped in, so the host never reads half a
/// file. The first time (per mod copy), the old file is kept as `.antes-menu` unless that exists.
fn write_text(path: &str, text: &str) -> Option<()> {
    let create: CreateFileW = api!("CreateFileW" as CreateFileW);
    let write: WriteFile = api!("WriteFile" as WriteFile);
    let close: CloseHandle = api!("CloseHandle" as CloseHandle);
    let mv: MoveFileExW = api!("MoveFileExW" as MoveFileExW);
    let copy: CopyFileW = api!("CopyFileW" as CopyFileW);
    static BACKED_UP: AtomicBool = AtomicBool::new(false);
    if !BACKED_UP.swap(true, Ordering::Relaxed) && attributes(path) != NO_ATTRIBUTES {
        let backup = alloc::format!("{path}.antes-menu");
        // Fails (keeps the older copy) when it exists already.
        unsafe { copy(wide(path).as_ptr(), wide(&backup).as_ptr(), 1) };
    }
    let tmp = alloc::format!("{path}.menu-tmp");
    let h = unsafe {
        create(
            wide(&tmp).as_ptr(),
            GENERIC_WRITE,
            0,
            core::ptr::null(),
            CREATE_ALWAYS,
            0,
            core::ptr::null_mut(),
        )
    };
    if h == INVALID || h.is_null() {
        return None;
    }
    let mut put = 0u32;
    let ok = unsafe {
        write(
            h,
            text.as_ptr(),
            text.len() as u32,
            &mut put,
            core::ptr::null_mut(),
        )
    };
    unsafe { close(h) };
    if ok == 0 || put as usize != text.len() {
        return None;
    }
    // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    let ok = unsafe { mv(wide(&tmp).as_ptr(), wide(path).as_ptr(), 0x1 | 0x8) };
    (ok != 0).then_some(())
}

// --- The mod's own settings ------------------------------------------------------------------------

/// The menu's size (`menu_size`: 1 normal, 1.5 big, 2 = 1.9 double), f32 bits.
static MENU_SIZE: AtomicU32 = AtomicU32::new(0x3FF3_3333); // 1.9

fn menu_size() -> f32 {
    f32::from_bits(MENU_SIZE.load(Ordering::Relaxed))
}

/// Rows shown at once for a size, so the menu (with a three-line description) fits the
/// 1080-high stage.
fn visible_rows(size: f32) -> usize {
    if size >= 1.8 {
        4
    } else if size >= 1.3 {
        6
    } else {
        11
    }
}

/// The first row shown so that `sel` is in a window of `visible` rows out of `count`.
fn window_top(sel: usize, count: usize, visible: usize) -> usize {
    if count <= visible {
        0
    } else {
        sel.saturating_sub(visible / 2).min(count - visible)
    }
}

/// Where the movie's root goes for a size: the menu (450 x `rows` local px at 1.5 inside the
/// movie, its top-left at 72,72 of the root) in the middle of the 1920 x 1080 stage.
fn root_place(size: f32, rows: usize) -> (f64, f64) {
    let s = f64::from(size);
    let w = 450.0 * 1.5;
    // Banner 100, subtitle 38, rows 38 each, a description of up to three lines (~78).
    let h = (100.0 + 38.0 + 38.0 * rows as f64 + 78.0) * 1.5;
    let x = (1920.0 - s * w) / 2.0 - s * 72.0;
    let y = ((1080.0 - s * h) / 2.0).max(4.0) - s * 72.0;
    (x, y)
}

fn mod_value(shared: &Shared, key: &str) -> Option<f32> {
    if key == "menu_size" {
        return Some(menu_size());
    }
    if let Some(i) = adjust::KEYS.iter().position(|k| *k == key) {
        let hash = crate::reload::weapon();
        return (hash != 0).then(|| adjust::of(hash)[i]);
    }
    let c = shared.borrow().config;
    let b = |x: bool| if x { 1.0 } else { 0.0 };
    Some(match key {
        "snap_turn" => c.snap_turn,
        "sharp" => b(c.sharp),
        "hide_body" => b(c.hide_body),
        "turn_body" => b(c.turn_body),
        "turn_angle" => c.turn_angle,
        "strafe" => b(c.strafe),
        "aim_dot" => b(crate::DOT_ON.load(Ordering::Relaxed)),
        "camera_lead" => b(c.camera_lead),
        "head_position" => b(c.head_position),
        "head_hide" => b(c.head_hide),
        "eye_follow" => b(c.eye_follow),
        "body_lean" => b(c.body_lean),
        "gun_kick" => crate::kick::how(),
        "mag_show" => b(crate::magazine::show_on()),
        "reload_sounds" => b(crate::magazine::sounds_on()),
        "reload_only_hand" => b(crate::magazine::only_hand()),
        "rack_slide" => b(crate::action::slide_on()),
        "pump_shots" => b(crate::action::pump_on()),
        "pull_bolt" => b(crate::action::bolt_on()),
        "mag_drops" => b(crate::magazine::drops_on()),
        "loose_rounds" => b(crate::action::loose_on()),
        "air_fire" => b(crate::airfire::on()),
        "blade_swing" => b(crate::blade::on()),
        "break_open" => b(crate::barrels::on()),
        "gun_fingers" => b(crate::fingers::gun_poses()),
        "climb_hands" => b(crate::climb::on()),
        "real_punches" => b(crate::strike::on()),
        "hand_people" => b(crate::limp::on()),
        "people_stagger" => b(crate::bump::on()),
        "shelf_goods" => b(crate::grab::goods_on()),
        "swim_arms" => b(crate::swim::on()),
        "wheel_horn" => b(crate::horn::on()),
        "gun_rumble" => b(crate::kick::rumble()),
        "hand_throw" => b(crate::throw::on()),
        "hand_grab" => b(crate::grab::on()),
        "hand_doors" => b(crate::door::on()),
        "guides" => b(crate::guide::on()),
        "hand_tools" => b(crate::tool::on()),
        "minigame_trigger" => b(crate::minigame::on()),
        "scope" => b(crate::scope::on()),
        "scope_zoom" => crate::scope::zoom(),
        "wheel_3d" => b(crate::wheel::on()),
        "scenes_3d" => b(crate::scene::on()),
        "steady_lamps" => b(crate::lamps::on()),
        "drawn_size" => b(crate::bodysize::on()),
        "look_back" => b(crate::lookback::on()),
        "virtual_stock" => crate::stock::level() as f32,
        "body_food" => b(crate::food::on()),
        "bike_lean" => b(crate::ride::lean_on()),
        "chute_turns" => b(crate::ride::chute_turns()),
        "seated" => b(crate::lead::seated()),
        "gun_on_back" => b(crate::offhand::on()),
        "two_hand" => b(crate::twohand::mode() != crate::twohand::OFF),
        "player_height" | "arm_length" => {
            // This session's calibration wins over the settings (as in the camera's code).
            let calib = FRAME.with(|f| f.calib).flatten();
            match (key, calib) {
                ("player_height", Some(k)) => k.height,
                ("arm_length", Some(k)) => k.arm,
                ("player_height", None) => c.player_height,
                _ => c.arm_length,
            }
        }
        _ => return None,
    })
}

/// Moves or turns the weapon in the hand (`i` of [`adjust::KEYS`]; `None`: all back to 0) and keeps
/// it in the mod's store.
fn adjust_weapon(g: &Game<'_>, change: Option<(usize, f32)>) {
    let hash = crate::reload::weapon();
    if hash == 0 {
        return;
    }
    let mut v = [0.0; 6];
    if let Some((i, x)) = change {
        v = adjust::of(hash);
        v[i] = x;
    }
    if !adjust::set(hash, v) {
        let _ = g.notify(t("VR: no room to keep another weapon"));
        return;
    }
    let key = alloc::format!("adj.{hash:08x}");
    if v == [0.0; 6] {
        g.store().remove(&key);
        viper::log!("vr adjust: {hash:#010x} sits in the hand as the game holds it");
        return;
    }
    let word = adjust::word(v);
    let r = g.store().set(&key, &word);
    viper::log!(
        "vr adjust: {hash:#010x} ahead, up, right (cm), tilt, turn, roll (deg) = {word}, kept in the store ({r:?})"
    );
}

/// Applies a mod setting now (in both copies of the settings: the timer's and the per-call
/// update's) and saves it with VIper's settings.
fn set_mod_value(g: &Game<'_>, shared: &Shared, item: &Item, v: f32) {
    if let Some(i) = adjust::KEYS.iter().position(|k| *k == item.key) {
        return adjust_weapon(g, Some((i, v)));
    }
    let on = v > 0.5;
    let change = |c: &mut crate::Config| match item.key {
        "snap_turn" => c.snap_turn = v,
        "sharp" => c.sharp = on,
        "hide_body" => c.hide_body = on,
        "turn_body" => c.turn_body = on,
        "turn_angle" => c.turn_angle = v,
        "strafe" => c.strafe = on,
        "camera_lead" => c.camera_lead = on,
        "head_position" => c.head_position = on,
        "head_hide" => c.head_hide = on,
        "eye_follow" => c.eye_follow = on,
        "body_lean" => c.body_lean = on,
        "player_height" => c.player_height = v,
        "arm_length" => c.arm_length = v,
        _ => {}
    };
    if item.key == "menu_size" {
        MENU_SIZE.store(v.to_bits(), Ordering::Relaxed);
    } else if item.key == "aim_dot" {
        if crate::DOT_ON.load(Ordering::Relaxed) != on {
            let _ = crate::dot_switch(g);
        }
    } else if item.key == "gun_kick" {
        crate::kick::set(v);
    } else if item.key == "mag_show" {
        crate::magazine::set_show(on);
    } else if item.key == "reload_sounds" {
        crate::magazine::set_sounds(on);
    } else if item.key == "reload_only_hand" {
        crate::magazine::set_only_hand(on);
    } else if item.key == "rack_slide" {
        crate::action::set_slide(on);
    } else if item.key == "pump_shots" {
        crate::action::set_pump(on);
    } else if item.key == "pull_bolt" {
        crate::action::set_bolt(on);
    } else if item.key == "mag_drops" {
        crate::magazine::set_drops(on);
    } else if item.key == "loose_rounds" {
        crate::action::set_loose(on);
    } else if item.key == "air_fire" {
        crate::airfire::set_on(on);
    } else if item.key == "blade_swing" {
        crate::blade::set_on(on);
    } else if item.key == "break_open" {
        crate::barrels::set_on(on);
    } else if item.key == "seated" {
        crate::lead::set_seated(v != 0.0);
    } else if item.key == "real_punches" {
        crate::strike::set_on(on);
    } else if item.key == "hand_people" {
        crate::limp::set_on(on);
    } else if item.key == "people_stagger" {
        crate::bump::set_on(on);
    } else if item.key == "shelf_goods" {
        crate::grab::set_goods(on);
    } else if item.key == "swim_arms" {
        crate::swim::set_on(on);
    } else if item.key == "wheel_horn" {
        crate::horn::set_on(on);
    } else if item.key == "climb_hands" {
        crate::climb::set_on(on);
    } else if item.key == "gun_rumble" {
        crate::kick::set_rumble(on);
    } else if item.key == "hand_tools" {
        crate::tool::set_on(on);
    } else if item.key == "minigame_trigger" {
        crate::minigame::set_on(on);
    } else if item.key == "scope" {
        crate::scope::set_on(on);
    } else if item.key == "wheel_3d" {
        crate::wheel::set_on(on);
    } else if item.key == "scenes_3d" {
        crate::scene::set_on(on);
    } else if item.key == "steady_lamps" {
        crate::lamps::set_on(on);
        if !on {
            crate::lamps::tell();
        }
    } else if item.key == "drawn_size" {
        // (What was seen until now goes to the log with the setting it was seen with.)
        crate::bodysize::tell();
        crate::bodysize::set_on(on);
    } else if item.key == "look_back" {
        crate::lookback::set_on(on);
    } else if item.key == "virtual_stock" {
        crate::stock::set_level(v);
    } else if item.key == "scope_zoom" {
        crate::scope::set_zoom(v);
    } else if item.key == "guides" {
        crate::guide::set_on(on);
    } else if item.key == "hand_doors" {
        crate::door::set_on(on);
    } else if item.key == "hand_grab" {
        crate::grab::set_on(on);
    } else if item.key == "bike_lean" {
        crate::ride::set_lean(on);
    } else if item.key == "chute_turns" {
        crate::ride::set_chute_turns(on);
    } else if item.key == "body_food" {
        crate::food::set_on(on);
    } else if item.key == "hand_throw" {
        crate::throw::set_on(on);
    } else if item.key == "gun_on_back" {
        crate::offhand::set_on(on);
    } else if item.key == "gun_fingers" {
        crate::fingers::set_gun_poses(on);
    } else if item.key == "two_hand" {
        crate::twohand::set_mode(if on {
            crate::twohand::ON
        } else {
            crate::twohand::OFF
        });
    } else {
        if matches!(item.key, "player_height" | "arm_length") {
            // A calibration of this session is fine-tuned in place.
            let _ = FRAME.with(|f| {
                if let Some(k) = f.calib.as_mut() {
                    if item.key == "player_height" {
                        k.height = v;
                        k.eyes = v * 0.936;
                    } else {
                        k.arm = v;
                    }
                }
            });
        }
        change(&mut shared.borrow_mut().config);
        if FRAME.with(|f| change(&mut f.config)).is_none() {
            viper::log!(
                "vr menu: {} will apply on the next VR on (the camera was busy)",
                item.key
            );
        }
        // body.rs keeps its own switch: the row takes effect now, not only at the next start.
        if item.key == "body_lean" {
            crate::body::set_follow(on);
        }
    }
    let word = match item.key {
        "aim_dot" => String::from(if on { "auto" } else { "off" }),
        _ => file_word(item, v),
    };
    let s = g.settings();
    match s.set(item.key, &word).and_then(|_| s.save()) {
        Ok(()) => viper::log!(
            "vr menu: {} = {word} (saved in mods\\vivr\\settings.toml)",
            item.key
        ),
        Err(e) => viper::log!("vr menu: {} = {word}, not saved: {e}", item.key),
    }
}

/// Whether a press on "Exit game" at `now` confirms the first one (at `first`, 0: none), us: not so
/// soon that the menu has not asked for it yet, nor so late that the first one is forgotten.
fn confirms(first: u64, now: u64) -> bool {
    first != 0 && (250_000..=8_000_000).contains(&now.saturating_sub(first))
}

/// Whether the first press (at `first`, 0: none) is too long ago to be confirmed, us.
fn forgotten(first: u64, now: u64) -> bool {
    first != 0 && now.saturating_sub(first) > 8_000_000
}

/// Asks the host to close the game (its export `vivr_host_exit`, exit.rs): it closes the game's
/// window as its X would, and ends the program if that is not taken. `false`: no such host.
/// From Synergistic's fork (see THIRD_PARTY.md).
fn ask_host_exit() -> bool {
    // SAFETY: looks an export up in a loaded DLL; the host's takes nothing and returns at once.
    unsafe {
        // `vivr_host.dll`, or the old name, as in `host_toml`.
        let export = viper::host::resolve_proc("vivr_host.dll", "vivr_host_exit")
            .or_else(|| viper::host::resolve_proc("viper_vr_host.dll", "vivr_host_exit"));
        match export {
            Some(p) => {
                let f: unsafe extern "system" fn() -> u32 = core::mem::transmute(p);
                f() != 0
            }
            None => false,
        }
    }
}

// --- The menu (home thread) ------------------------------------------------------------------------

struct Menu {
    shared: Shared,
    /// Pages open (page number, selected row).
    stack: Vec<(u8, usize)>,
    /// The host's settings file and its text as last read or written.
    host_path: Option<String>,
    host_text: String,
    movie: Option<Movie>,
    failed: bool,
    /// What the movie shows now (`None`: hidden).
    shown: Option<String>,
    /// The size the movie's root was last put at (`NaN`: not yet).
    placed: f32,
    /// A calibration was asked from the menu: save what it measures.
    calib_asked: bool,
    /// The weapon in the hand and its name, for its page.
    weapon: (u32, String),
    /// When "Exit game" was pressed for the first time, us (0: it was not): see [`confirms`].
    exit_armed: u64,
}

impl Menu {
    fn new(shared: Shared) -> Self {
        Self {
            shared,
            stack: Vec::new(),
            host_path: None,
            host_text: String::new(),
            movie: None,
            failed: false,
            shown: None,
            placed: f32::NAN,
            calib_asked: false,
            weapon: (0, String::new()),
            exit_armed: 0,
        }
    }

    fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    fn open(&mut self, g: &Game<'_>) {
        if self.failed {
            let _ = g.notify(t("VR: the menu can't be shown (see vivr.log)"));
            return;
        }
        self.host_path = host_toml();
        self.host_text = self
            .host_path
            .as_deref()
            .and_then(read_text)
            .unwrap_or_default();
        viper::log!(
            "vr menu: open (host settings: {})",
            self.host_path.as_deref().unwrap_or("no host loaded")
        );
        self.stack = alloc::vec![(0, 0)];
        self.exit_armed = 0;
        OPEN.store(true, Ordering::Relaxed);
    }

    fn close(&mut self) {
        self.stack.clear();
        OPEN.store(false, Ordering::Relaxed);
    }

    fn value(&self, item: &Item) -> Option<f32> {
        match item.src {
            Src::Mod => mod_value(&self.shared, item.key),
            Src::Host => {
                self.host_path.as_ref()?;
                Some(
                    find_value(&self.host_text, &keys_of(item))
                        .and_then(|w| parse_word(item, w))
                        .unwrap_or(item.def),
                )
            }
        }
    }

    fn set(&mut self, g: &Game<'_>, item: &Item, v: f32) {
        match item.src {
            Src::Mod => set_mod_value(g, &self.shared, item, v),
            Src::Host => {
                let Some(path) = self.host_path.clone() else {
                    return;
                };
                // The file as it is now (another hand may have changed it).
                if let Some(t) = read_text(&path) {
                    self.host_text = t;
                }
                let word = file_word(item, v);
                let text = with_value(&self.host_text, &keys_of(item), &word);
                if write_text(&path, &text).is_some() {
                    self.host_text = text;
                    viper::log!("vr menu: host {} = {word}", item.key);
                } else {
                    viper::log!("vr menu: host {} = {word} NOT written to {path}", item.key);
                    let _ = g.notify(t("VR: the headset setting could not be saved"));
                }
            }
        }
    }

    fn nav(&mut self, g: &Game<'_>, n: Nav) {
        let Some(&(page, sel)) = self.stack.last() else {
            return;
        };
        let items = page_items(page);
        let item = items[sel.min(items.len() - 1)];
        let count = items.len();
        // "Exit game" asks twice: anything else in between takes the first press back.
        let now = viper_rt::sys::now_us().max(1);
        let exit_again = confirms(core::mem::take(&mut self.exit_armed), now)
            && n == Nav::Select
            && matches!(item.kind, Kind::Act(Act::Exit));
        match n {
            Nav::Up => self.stack.last_mut().unwrap().1 = (sel + count - 1) % count,
            Nav::Down => self.stack.last_mut().unwrap().1 = (sel + 1) % count,
            Nav::Left | Nav::Right => {
                let dir = if n == Nav::Right { 1 } else { -1 };
                if matches!(item.kind, Kind::Num { .. } | Kind::Bool | Kind::Choice(_)) {
                    if let Some(v) = self.value(&item) {
                        let w = stepped(item.kind, v, dir);
                        if (w - v).abs() > 1e-5 {
                            self.set(g, &item, w);
                        }
                    }
                }
            }
            Nav::Select => match item.kind {
                Kind::Bool => {
                    if let Some(v) = self.value(&item) {
                        self.set(g, &item, if v > 0.5 { 0.0 } else { 1.0 });
                    }
                }
                Kind::Page(p) => self.stack.push((p, 0)),
                Kind::Act(Act::Close) => self.close(),
                Kind::Act(Act::Exit) if exit_again => {
                    let asked = ask_host_exit();
                    viper::log!(
                        "vr menu: exit game: {}",
                        if asked {
                            "the host was asked to close the game"
                        } else {
                            "the host cannot (not loaded, or older than this mod)"
                        }
                    );
                    let _ = g.notify(if asked {
                        t("VR: closing the game")
                    } else {
                        t("VR: the headset host cannot close the game")
                    });
                }
                Kind::Act(Act::Exit) => self.exit_armed = now,
                Kind::Act(Act::Calibrate) => self.calibrate(g),
                Kind::Act(Act::Unadjust) => adjust_weapon(g, None),
                Kind::Act(Act::Recenter) => {
                    let done = FRAME.with(|f| f.want_recenter = true).is_some();
                    crate::scene::restart();
                    let _ = g.notify(if done {
                        t("VR: recentered")
                    } else {
                        t("VR: busy, press again")
                    });
                }
                Kind::Act(Act::Vr) => {
                    if let Err(e) = crate::toggle(g, &self.shared) {
                        viper::log!("vr menu: VR on/off: {e}");
                    }
                }
                Kind::Num { .. } | Kind::Choice(_) => {
                    if let Some(v) = self.value(&item) {
                        let w = stepped(item.kind, v, 1);
                        let first = match item.kind {
                            Kind::Num { min, .. } => min,
                            Kind::Choice(list) => list[0].1,
                            _ => v,
                        };
                        let w = if (w - v).abs() < 1e-5 { first } else { w };
                        self.set(g, &item, w);
                    }
                }
            },
            Nav::Back => {
                self.stack.pop();
                if self.stack.is_empty() {
                    self.close();
                }
            }
            Nav::Toggle => {}
        }
    }

    /// Starts a calibration (as Ctrl+Shift+Num5); its result is saved when it comes.
    fn calibrate(&mut self, g: &Game<'_>) {
        let asked = FRAME.with(|f| {
            f.calib_at = viper_rt::sys::now_us().max(1);
            f.calib_sum = [[0.0; 3]; 3];
            f.calib_n = 0;
        });
        if asked.is_none() {
            let _ = g.notify(t("VR: busy, press again"));
            return;
        }
        self.calib_asked = true;
        viper::log!("vr menu: calibration asked: measuring in 4 s");
        let _ = g.notify(t(
            "VR: calibrating. Stand straight with your arms out to the sides (4 s)",
        ));
    }

    /// Once a calibration asked from the menu is done, keeps its height and arm.
    fn calibration_done(&mut self, g: &Game<'_>) {
        if !self.calib_asked {
            return;
        }
        let Some((at, calib)) = FRAME.with(|f| (f.calib_at, f.calib)) else {
            return;
        };
        if at != 0 {
            return;
        }
        self.calib_asked = false;
        // A failure is told on screen by the camera's code; a success is kept here.
        let Some(k) = calib else { return };
        for (key, v) in [("player_height", k.height), ("arm_length", k.arm)] {
            if let Some(item) = BODY.iter().find(|i| i.key == key) {
                set_mod_value(g, &self.shared, item, v);
            }
        }
    }

    /// The name of the weapon in the hand, looked up when it changes.
    fn name_weapon(&mut self, g: &Game<'_>) {
        let hash = crate::reload::weapon();
        if self.weapon.0 == hash {
            return;
        }
        let name = crate::arsenal::of(hash)
            .map(|a| String::from(a.name))
            .or_else(|| {
                g.weapons()
                    .iter()
                    .find(|m| m.weapon.hash() == hash)
                    .map(|m| m.label())
            })
            .unwrap_or_else(|| alloc::format!("{hash:#010x}"));
        self.weapon = (hash, name);
    }

    /// The rows, the selection and the description, as the movie takes them.
    fn view(&self) -> Option<(String, String, String, i32, String)> {
        let &(page, sel) = self.stack.last()?;
        let items = page_items(page);
        let sel = sel.min(items.len() - 1);
        let visible = visible_rows(menu_size());
        let top = window_top(sel, items.len(), visible);
        let mut rows = String::new();
        for it in items.iter().skip(top).take(visible) {
            match it.kind {
                Kind::Page(_) => encode_row(&mut rows, "s", t(it.label), ""),
                Kind::Act(Act::Vr) => {
                    let on = self.shared.borrow().enabled;
                    encode_row(&mut rows, if on { "1" } else { "0" }, t(it.label), "")
                }
                Kind::Act(Act::Calibrate) => {
                    let detail = if self.calib_asked {
                        t("measuring…")
                    } else {
                        ""
                    };
                    encode_row(&mut rows, "a", t(it.label), detail)
                }
                Kind::Act(Act::Exit) => {
                    let detail = if self.exit_armed != 0 {
                        t("press again")
                    } else {
                        ""
                    };
                    encode_row(&mut rows, "a", t(it.label), detail)
                }
                Kind::Act(_) => encode_row(&mut rows, "a", t(it.label), ""),
                Kind::Bool => match self.value(it) {
                    Some(v) => {
                        encode_row(&mut rows, if v > 0.5 { "1" } else { "0" }, t(it.label), "")
                    }
                    None => encode_row(&mut rows, "a", t(it.label), t("no host")),
                },
                _ => match self.value(it) {
                    Some(v) => encode_row(&mut rows, "a", t(it.label), &shown(it, v)),
                    None if it.src == Src::Mod => encode_row(&mut rows, "a", t(it.label), "-"),
                    None => encode_row(&mut rows, "a", t(it.label), t("no host")),
                },
            }
        }
        let mut desc = String::from(t(items[sel].desc));
        if items[sel].src == Src::Host
            && self.host_path.is_none()
            && !matches!(items[sel].kind, Kind::Page(_) | Kind::Act(_))
        {
            desc = String::from(t("The headset host (vivr_host.dll) is not loaded."));
        }
        let counter = alloc::format!("{}/{}", sel + 1, items.len());
        let mut title = String::from(t(page_title(page)));
        if page == PAGE_ADJUST {
            if self.weapon.0 == 0 {
                desc = String::from(t("Take a weapon in your hand first."));
            } else {
                title = self.weapon.1.clone();
            }
        }
        Some((title, counter, rows, (sel - top) as i32, desc))
    }

    /// Brings the movie up to date.
    fn render(&mut self, g: &Game<'_>) {
        if self.failed {
            return;
        }
        if self.stack.last().is_some_and(|p| p.0 == PAGE_ADJUST) {
            self.name_weapon(g);
        }
        let view = self.view();
        let key = view
            .as_ref()
            .map(|(t, c, r, s, d)| alloc::format!("{t}\u{1}{c}\u{1}{r}\u{1}{s}\u{1}{d}"));
        if key == self.shown {
            return;
        }
        if view.is_some() && self.movie.is_none() {
            match g.load_movie(MENU_GFX) {
                Ok(m) => {
                    viper::log!("vr menu: movie loaded");
                    self.movie = Some(m);
                }
                Err(e) => {
                    viper::log!("vr menu: can't be shown: {e}");
                    self.failed = true;
                    self.close();
                    return;
                }
            }
        }
        let Some(movie) = self.movie.as_mut() else {
            return;
        };
        if view.is_some() && !movie.is_shown() {
            match movie.show(g) {
                Ok(()) => {}
                Err(viper::Error::NotReady) => return,
                Err(e) => {
                    viper::log!("vr menu: can't be shown: {e}");
                    self.failed = true;
                    self.close();
                    return;
                }
            }
        }
        let size = menu_size();
        if self.placed != size && view.is_some() {
            // In the middle of the stage, where the headset's panel has it in front of the eyes,
            // at the chosen size.
            let (x, y) = root_place(size, visible_rows(size));
            let ok = [
                ("root.scaleX", f64::from(size)),
                ("root.scaleY", f64::from(size)),
                ("root.x", x),
                ("root.y", y),
            ]
            .iter()
            .all(|(path, v)| movie.set(g, path, MovieArg::Num(*v)).is_ok());
            if ok {
                self.placed = size;
                viper::log!("vr menu: size {size} ({} rows at once)", visible_rows(size));
            }
        }
        let done = match &view {
            Some((title, counter, rows, sel, desc)) => movie.call(
                g,
                "root.viper_set",
                &[
                    MovieArg::Str(title),
                    MovieArg::Null,
                    MovieArg::Str(counter),
                    MovieArg::Str(rows),
                    MovieArg::Int(*sel),
                    MovieArg::Str(desc),
                ],
            ),
            None => movie.call(g, "root.viper_hide", &[]),
        };
        match done {
            Ok(_) => {
                if view.is_none() {
                    movie.hide(g);
                }
                self.shown = key;
            }
            Err(viper::Error::NotReady) => {}
            Err(e) => viper::log!("vr menu: the movie didn't take the update: {e}"),
        }
    }

    fn tick(&mut self, g: &Game<'_>, toggle_key: bool) {
        let navs = INPUT
            .with(|i| core::mem::take(&mut i.queue))
            .unwrap_or_default();
        let mut toggles =
            navs.iter().filter(|n| **n == Nav::Toggle).count() + usize::from(toggle_key);
        while toggles > 0 {
            toggles -= 1;
            if self.is_open() {
                self.close();
            } else {
                self.open(g);
            }
        }
        if self.is_open() {
            for n in navs.into_iter().filter(|n| *n != Nav::Toggle) {
                self.nav(g, n);
                if !self.is_open() {
                    break;
                }
            }
        }
        self.calibration_done(g);
        // (Too late for the second press: the row no longer asks for it.)
        if forgotten(self.exit_armed, viper_rt::sys::now_us()) {
            self.exit_armed = 0;
        }
        self.render(g);
        if !OWN_MENU.load(Ordering::Relaxed) {
            self.follow_larpvr_arms(g);
        }
    }

    /// (0.9.148) Inside larp-vr (`own_menu = false`): its F10 row "6DoF Motion Controls" chooses
    /// whose arms move: 2 = vivr's (ours on), 0 or 1 = none or larp-vr's own (ours off). Read
    /// from larp-vr's `%LOCALAPPDATA%\larp\vr_settings.ini` (`skeletal_ik`, saved at each change)
    /// about every 1.5 s; an older larp-vr without the vivr choice leaves ours as set.
    fn follow_larpvr_arms(&mut self, g: &Game<'_>) {
        let n = ARMS_POLL.fetch_add(1, Ordering::Relaxed);
        if n % 90 != 0 {
            return;
        }
        let Some(dir) = local_app_data() else { return };
        let Some(text) = read_text(&alloc::format!("{dir}\\larp\\vr_settings.ini")) else {
            return;
        };
        let Some(v) = text.lines().find_map(|l| line_value(l, "skeletal_ik")) else {
            return;
        };
        let want = v.trim() == "2";
        if self.shared.borrow().config.arms != want {
            self.shared.borrow_mut().config.arms = want;
            let _ = FRAME.with(|f| f.config.arms = want);
            viper::log!(
                "vr arms: larp-vr's 6DoF Motion Controls = {} -> our arms {}",
                v.trim(),
                if want { "on" } else { "off" }
            );
        }
        // (0.9.149) VR on by itself when the choice becomes vivr (and off when it leaves vivr),
        // without Numpad0; only when the choice changes, so Numpad0 still works by hand. Until it
        // has worked the choice is not taken as seen, so it is tried again at the next check.
        let seen = if want { 2 } else { 1 };
        if LARP_ARMS_SEEN.load(Ordering::Relaxed) == seen {
            return;
        }
        let (on, pending_off) = {
            let st = self.shared.borrow();
            (st.enabled, st.pending_off)
        };
        if on == want {
            LARP_ARMS_SEEN.store(seen, Ordering::Relaxed);
            return;
        }
        // Turning on: never over a cutscene or a mission's/shop's camera (a second try would
        // force it off), nor while the last turn-off finishes or the player is not in the world.
        if want
            && (pending_off
                || g.cutscene_active()
                || g.cameras_rendering()
                || !g
                    .player()
                    .is_ok_and(|p| !p.death_state().is_ok_and(|d| d.is_dead())))
        {
            return;
        }
        match crate::toggle(g, &self.shared) {
            Ok(()) => {
                LARP_ARMS_SEEN.store(seen, Ordering::Relaxed);
                viper::log!(
                    "vr: VR {} by larp-vr's 6DoF Motion Controls",
                    if want { "on" } else { "off" }
                );
            }
            Err(e) => {
                viper::log!("vr: VR on/off by larp-vr's choice: {e} (tried again in a moment)")
            }
        }
    }
}

/// (0.9.148) Ticks of the larp-vr arms check.
static ARMS_POLL: AtomicU32 = AtomicU32::new(0);
/// (0.9.149) What the arms check last saw (0 nothing yet, 1 not vivr, 2 vivr).
static LARP_ARMS_SEEN: AtomicU32 = AtomicU32::new(0);

type GetEnvironmentVariableW = unsafe extern "system" fn(*const u16, *mut u16, u32) -> u32;

/// `%LOCALAPPDATA%`.
fn local_app_data() -> Option<String> {
    let get: GetEnvironmentVariableW = api!("GetEnvironmentVariableW" as GetEnvironmentVariableW);
    let mut buf = [0u16; 520];
    let n = unsafe {
        get(
            wide("LOCALAPPDATA").as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..n]))
}

static TOGGLE_KEY: AtomicBool = AtomicBool::new(false);
/// (0.9.147) `own_menu = false`: this menu never opens (inside larp-vr its own F10 menu is used;
/// both sticks pressed are left to the game).
static OWN_MENU: AtomicBool = AtomicBool::new(true);

/// Registers the menu's key and its timer.
pub(crate) fn register(m: &mut Mod, shared: Shared) {
    if let Some(v) = m.setting("menu_size").and_then(|v| {
        v.trim()
            .trim_matches('"')
            .replace(',', ".")
            .parse::<f32>()
            .ok()
    }) {
        // "2" in the file is the double size (1.9, the most that fits the stage).
        let v: f32 = if v >= 1.8 {
            1.9
        } else if v >= 1.3 {
            1.5
        } else {
            1.0
        };
        MENU_SIZE.store(v.to_bits(), Ordering::Relaxed);
    }
    spanish::choose(m.setting("menu_language"));
    if let Some(v) = m.setting("own_menu") {
        let off = matches!(
            v.trim().trim_matches('"').to_ascii_lowercase().as_str(),
            "false" | "no" | "0" | "off"
        );
        OWN_MENU.store(!off, Ordering::Relaxed);
    }
    m.action("vr_menu", Chord::new(Key::M).ctrl().alt(), |_| {
        if !OWN_MENU.load(Ordering::Relaxed) {
            return Ok(());
        }
        TOGGLE_KEY.store(true, Ordering::Relaxed);
        Ok(())
    });
    let menu = alloc::rc::Rc::new(core::cell::RefCell::new(Menu::new(shared)));
    let mm = menu.clone();
    m.on_start(move |g| {
        let mm = mm.clone();
        let _ = g.every(1, move |g| {
            let key = TOGGLE_KEY.swap(false, Ordering::Relaxed);
            if let Ok(mut m) = mm.try_borrow_mut() {
                m.tick(g, key);
            }
            Ok(Flow::Continue)
        });
        Ok(())
    });
    m.on_unload(move |g| {
        OPEN.store(false, Ordering::Relaxed);
        if let Ok(mut m) = menu.try_borrow_mut() {
            m.close();
            if let Some(movie) = m.movie.take() {
                let _ = movie.call(g, "root.viper_hide", &[]);
                movie.release(g);
            }
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_menus_fit_the_stage_and_scroll() {
        for size in [1.0f32, 1.5, 1.9] {
            let rows = visible_rows(size);
            let (x, y) = root_place(size, rows);
            let s = f64::from(size);
            let h = (100.0 + 38.0 + 38.0 * rows as f64 + 78.0) * 1.5 * s;
            assert!(
                y + s * 72.0 >= 0.0 && y + s * 72.0 + h <= 1080.0,
                "size {size}"
            );
            assert!(
                x + s * 72.0 >= 0.0 && x + s * 72.0 + s * 675.0 <= 1920.0,
                "size {size}"
            );
        }
        assert_eq!(window_top(0, 9, 4), 0);
        assert_eq!(window_top(5, 9, 4), 3);
        assert_eq!(window_top(8, 9, 4), 5);
        assert_eq!(window_top(3, 3, 4), 0);
    }

    #[test]
    fn steps_stay_in_range() {
        let k = Kind::Num {
            min: 0.8,
            max: 1.5,
            step: 0.01,
            dec: 2,
            unit: "",
        };
        assert!((stepped(k, 1.10, 1) - 1.11).abs() < 1e-4);
        assert!((stepped(k, 1.10, -1) - 1.09).abs() < 1e-4);
        assert!((stepped(k, 1.5, 1) - 1.5).abs() < 1e-4);
        assert!((stepped(k, 0.8, -1) - 0.8).abs() < 1e-4);
        let c = Kind::Choice(&[("a", 0.0, "0"), ("b", 30.0, "30"), ("c", 45.0, "45")]);
        assert_eq!(stepped(c, 30.0, 1), 45.0);
        assert_eq!(stepped(c, 45.0, 1), 45.0);
        assert_eq!(stepped(c, 32.0, -1), 0.0);
        assert_eq!(stepped(Kind::Bool, 0.0, 1), 1.0);
        let h = Kind::Num {
            min: 1.2,
            max: 2.3,
            step: 0.01,
            dec: 2,
            unit: "m",
        };
        assert!((stepped(h, 0.0, 1) - 1.75).abs() < 1e-3);
        assert!((stepped(h, 0.0, -1) - 1.75).abs() < 1e-3);
    }

    #[test]
    fn numbers_read_like_the_screen() {
        assert_eq!(fmt_num(1.1, 2, true), "1,10");
        assert_eq!(fmt_num(-0.0001, 2, false), "0.00");
        assert_eq!(fmt_num(-0.15, 2, false), "-0.15");
        let it = &PICTURE[0];
        assert_eq!(shown(it, 1.10), "‹ 1.10x ›");
        assert_eq!(shown(it, 1.50), "‹ 1.50x  ");
        assert_eq!(file_word(it, 1.1), "1.10");
    }

    #[test]
    fn host_file_is_edited_in_place() {
        let text =
            "# ajustes\r\nmode = auto\r\nfov_margin = 1.10   # margen\r\nui_height = -0.15\r\n";
        let it = &PICTURE[0];
        assert_eq!(find_value(text, &keys_of(it)), Some("1.10"));
        let out = with_value(text, &keys_of(it), "1.02");
        assert_eq!(
            out,
            "# ajustes\r\nmode = auto\r\nfov_margin = 1.02  # margen\r\nui_height = -0.15\r\n"
        );
        let out = with_value(text, &["stereo", "estereo", "3d"], "true");
        assert!(out.ends_with("ui_height = -0.15\r\nstereo = true  # VR menu\r\n"));
        // An alias line is rewritten under the setting's own name.
        let out = with_value("panel_hud = no\n", &["ui_panel", "panel_hud"], "true");
        assert_eq!(out, "ui_panel = true\n");
        // A file without a last newline.
        assert_eq!(
            with_value("a = 1", &["b"], "2"),
            "a = 1\nb = 2  # VR menu\n"
        );
        // The last line wins, as in the host.
        assert_eq!(find_value("x = 1\nx = 2\n", &["x"]), Some("2"));
        assert_eq!(find_value("# x = 1\n", &["x"]), None);
    }

    #[test]
    fn words_read_as_the_host_reads_them() {
        let mode = &PICTURE[6];
        assert_eq!(parse_word(mode, "pantalla"), Some(1.0));
        assert_eq!(parse_word(mode, "VR"), Some(2.0));
        let vib = &CONTROLS[0];
        assert_eq!(parse_word(vib, "off"), Some(0.0));
        assert_eq!(parse_word(vib, "0,5"), Some(0.5));
        assert_eq!(parse_word(&HUD[1], "sí"), Some(1.0));
        assert_eq!(file_word(&CONTROLS[2], 30.0), "30");
    }

    #[test]
    fn presses_repeat_and_the_combination_toggles() {
        let mut i = Input::new();
        let down = Held {
            down: true,
            ..Held::default()
        };
        i.feed(down, 0, true);
        i.feed(down, 100_000, true);
        assert_eq!(i.queue, [Nav::Down]);
        i.feed(down, 420_000, true);
        i.feed(down, 480_000, true);
        i.feed(down, 540_000, true);
        assert_eq!(i.queue, [Nav::Down, Nav::Down, Nav::Down]);
        i.feed(Held::default(), 600_000, true);
        let sel = Held {
            select: true,
            ..Held::default()
        };
        i.feed(sel, 610_000, true);
        i.feed(sel, 620_000, true);
        assert_eq!(i.queue.len(), 4);
        i.queue.clear();
        // Closed: only the combination counts, once per hold.
        let combo = Held {
            combo: true,
            down: true,
            ..Held::default()
        };
        i.feed(combo, 1_000_000, false);
        i.feed(combo, 1_400_000, false);
        assert!(i.queue.is_empty());
        i.feed(combo, 1_520_000, false);
        i.feed(combo, 2_520_000, false);
        assert_eq!(i.queue, [Nav::Toggle]);
    }

    #[test]
    fn every_page_fits_and_every_label_is_short() {
        for p in 0..13 {
            let items = page_items(p);
            // (All of them at once at the smallest size; larger, the page scrolls.)
            assert!(items.len() <= visible_rows(1.0), "page {p}");
            for it in items {
                assert!(it.label.chars().count() <= 20, "{}", it.label);
                let es = spanish::of(it.label).unwrap_or("");
                assert!(es.chars().count() <= 20, "{es}");
                if let Kind::Num { min, max, step, .. } = it.kind {
                    let def_ok = (it.def >= min && it.def <= max) || it.def == 0.0;
                    assert!(min < max && step > 0.0 && def_ok, "{}", it.key);
                }
            }
        }
    }

    #[test]
    fn exit_game_wants_a_second_press_in_time() {
        let s = 1_000_000;
        assert!(!confirms(0, 5 * s)); // no first press
        assert!(!confirms(5 * s, 5 * s)); // both in one frame
        assert!(confirms(5 * s, 6 * s));
        assert!(!confirms(5 * s, 60 * s)); // the controller was put down in between
        assert!(!forgotten(0, 60 * s) && !forgotten(5 * s, 13 * s)); // the row asks as long as it is confirmed
        assert!(forgotten(5 * s, 14 * s));
    }

    #[test]
    fn every_text_has_its_spanish() {
        let mut texts: Vec<&str> = Vec::new();
        for p in 0..=u8::MAX {
            texts.push(page_title(p));
            for it in page_items(p) {
                texts.extend([it.label, it.desc]);
                if let Kind::Choice(list) = it.kind {
                    texts.extend(list.iter().map(|c| c.0));
                }
            }
        }
        texts.retain(|e| spanish::of(e).is_none());
        texts.sort_unstable();
        texts.dedup();
        assert!(texts.is_empty(), "no Spanish in spanish.rs for {texts:#?}");
    }

    #[test]
    fn every_value_of_a_weapon_has_its_row() {
        let rows: Vec<&str> = page_items(PAGE_ADJUST).iter().map(|i| i.key).collect();
        assert_eq!(rows[..6], adjust::KEYS);
        // From one end to the other in its own steps, through 0.
        let it = &page_items(PAGE_ADJUST)[0];
        assert_eq!(stepped(it.kind, 0.0, 1), 0.5);
        assert_eq!(stepped(it.kind, -0.5, 1), 0.0);
        assert_eq!(shown(it, 0.0), "‹ 0.0 cm ›");
    }
}
