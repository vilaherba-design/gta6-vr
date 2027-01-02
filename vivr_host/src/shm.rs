//! The shared memory blocks between this DLL and the game-side mod (`viper_vr.dll`), both
//! made here (see PROTOCOLO_POSE.md):
//!
//! - `Local\ViperVrPose` ("VRP1", 128 bytes): the head pose, written here, read by the mod;
//! - `Local\ViperVrGame` ("VRG1", 64 bytes): what the mod did with it, written by the mod on every
//!   hook call that turns its camera, read here at every `Present`.
//!
//! - `Local\ViperVrHands` ("VRH1", 128 bytes): where the two controllers are, written here every
//!   headset frame, read by the mod (0.7.1 or later) to put the player's hands there.
//!
//! All use a sequence lock: the writer makes `seq` odd, writes, makes it even.

use std::sync::atomic::{fence, AtomicUsize, Ordering};

use windows::core::w;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE,
};

pub(crate) const POSE_MAGIC: u32 = 0x3150_5256; // "VRP1"
pub(crate) const POSE_SIZE: usize = 128;
pub(crate) const GAME_MAGIC: u32 = 0x3147_5256; // "VRG1"
pub(crate) const GAME_SIZE: usize = 64;

pub(crate) const HANDS_MAGIC: u32 = 0x3148_5256; // "VRH1"
pub(crate) const HANDS_SIZE: usize = 128;
/// VRH1 flags of one hand (the right hand's are shifted left by 8).
pub(crate) const HAND_ORIENTATION: u32 = 1;
pub(crate) const HAND_POSITION: u32 = 1 << 1;
/// The controller is seen right now (else the runtime is guessing where it is).
pub(crate) const HAND_TRACKED: u32 = 1 << 2;
/// VRH1 flag (0.4.3): the right controller's stick is at offsets 112 (x) and 116 (y), f32.
pub(crate) const HANDS_STICK: u32 = 1 << 16;
/// VRH1 flag (dedos/menu): each hand's u32 at hand+36 holds its buttons (`BTN_*`, `TOUCH_*`).
pub(crate) const HANDS_BUTTONS: u32 = 1 << 17;
/// VRH1 flag (dedos/menu): the left controller's stick is at offsets 120 (x) and 124 (y), f32.
pub(crate) const HANDS_LEFT_STICK: u32 = 1 << 18;
/// VRH1 flag (0.5.40): the left grip is the game's LB, pressed with the right stick held: the mod
/// gives the screen up while it is held (the weapon wheel).
pub(crate) const HANDS_WHEEL: u32 = 1 << 19;
/// VRH1 flag (0.5.77, vivr 0.9.193): the left hand holds the steering wheel (wheel.rs), and its
/// grip is not told: the mod puts away the gun it had.
pub(crate) const HANDS_STEERS: u32 = 1 << 20;
/// VRH1 flag (0.5.82, vivr 0.9.196): down is held on the direction pad (the right stick, pressed):
/// the game's markers in the world. Only without a script camera on the screen does it offer all
/// that goes with them.
pub(crate) const HANDS_MAP: u32 = 1 << 21;
/// A hand's buttons (hand+36): pressed A or X, B or Y, the stick, the menu (left only); touched
/// A or X, B or Y, the stick, the trigger, the thumb rest.
pub(crate) const BTN_FACE1: u32 = 1;
pub(crate) const BTN_FACE2: u32 = 1 << 1;
pub(crate) const BTN_STICK: u32 = 1 << 2;
pub(crate) const BTN_MENU: u32 = 1 << 3;
pub(crate) const TOUCH_FACE1: u32 = 1 << 8;
pub(crate) const TOUCH_FACE2: u32 = 1 << 9;
pub(crate) const TOUCH_STICK: u32 = 1 << 10;
pub(crate) const TOUCH_TRIGGER: u32 = 1 << 11;
pub(crate) const TOUCH_REST: u32 = 1 << 12;

pub(crate) const FLAG_ORIENTATION: u32 = 1;
pub(crate) const FLAG_POSITION: u32 = 1 << 1;
pub(crate) const FLAG_FOV: u32 = 1 << 3;

/// VRG1 flags: the mod's camera is on screen and was turned with a headset pose on this call.
pub(crate) const GAME_HEAD_DRIVEN: u32 = 1;
/// The mod asks for the aim (the pad's left trigger): on foot, the stick to a side or back.
pub(crate) const GAME_STRAFE: u32 = 1 << 1;
/// The mod turns the view in steps (snap turn): the game gets `turn_rx` as the right stick's
/// sideways push instead of the stick's own.
pub(crate) const GAME_SNAP: u32 = 1 << 2;
/// (Bits 3 and 4: the holsters, holster.rs.) Mod 0.9.87: VR is on, the player is on foot (not in
/// a vehicle) and the mod's menu is closed: the controllers' left stick walks where the left hand
/// points (`move_dir = hand`).
pub(crate) const GAME_ON_FOOT: u32 = 1 << 5;
/// VRG1 flag (mod 0.9.107, roomstep.rs): the player walked in the room; the game's left stick is
/// to be the push at offsets 44 (x, right) and 48 (y, ahead), i32, while the controllers' own
/// left stick is at rest.
pub(crate) const GAME_ROOM_STEP: u32 = 1 << 7;
/// VRG1 flag (mod 0.9.127, car.rs): VR is on, the player sits in a vehicle and the mod's menu is
/// closed: the controllers drive with the left stick, the right hand aims and shoots (pad.rs).
/// (0.5.152, vivr 0.9.247) With `GAME_ON_FOOT`, which never goes with it otherwise: a hand let go of
/// what it throws, and the trigger is pulled for it (fist.rs `throws`).
pub(crate) const GAME_IN_VEHICLE: u32 = 1 << 8;
/// (vivr 0.9.180) The mod says `GAME_IN_VEHICLE` itself: without it the player is in none.
pub(crate) const GAME_SEAT_TOLD: u32 = 1 << 25;
/// VRG1 flag (mod 0.9.150, fist.rs): on foot with empty hands, VR on, the arms on and the mod's
/// menu closed: the triggers make fists, a fast swing of a closed hand is a punch (RT).
/// (0.5.111, vivr 0.9.204, blade.rs) Together with `GAME_NO_FIRE`: a knife or a bat in the right
/// hand, which alone swings then.
/// (0.5.130, vivr 0.9.230) With `GAME_AT_WHEEL` the mod itself hits with them (its `real_punches`);
/// with `GAME_IN_VEHICLE` it is the horn (its `wheel_horn`).
pub(crate) const GAME_FISTS: u32 = 1 << 9;
/// VRG1 flag (mod 0.9.164): the player has the phone out: the controllers' right stick is the
/// direction pad (what the phone is moved with) and B stays B (back).
pub(crate) const GAME_PHONE: u32 = 1 << 10;
/// VRG1 flag (mod 0.9.166): swimming (RB dives) or something to eat in the hand (RB eats).
pub(crate) const GAME_RB: u32 = 1 << 11;
/// VRG1 flag (mod 0.9.167): on foot but using something (a cash machine...): B is B, RB is RB.
pub(crate) const GAME_USING: u32 = 1 << 12;
/// (0.5.36) On foot, the phone comes out or goes away: B would crouch.
pub(crate) const GAME_NO_B: u32 = 1 << 13;
/// (0.5.40, vivr 0.9.177, ride.rs) In an aircraft; the parachute is open; the game itself has the
/// player crouched (B stands up; no button crouches).
pub(crate) const GAME_FLYING: u32 = 1 << 14;
pub(crate) const GAME_CHUTE: u32 = 1 << 15;
pub(crate) const GAME_DUCKED: u32 = 1 << 24;
/// (0.5.44, vivr 0.9.181, action.rs) No round in the gun's chamber: the controllers' right trigger
/// is kept from the game until the slide or the pump is worked.
pub(crate) const GAME_NO_FIRE: u32 = 1 << 26;
/// (0.5.48, vivr 0.9.187, twohand.rs) The left hand holds the gun, works it or has a magazine.
pub(crate) const GAME_LEFT_BUSY: u32 = 1 << 27;
/// (0.5.48, vivr 0.9.187, twohand.rs) The left hand was at the belt just now, a gun in the other.
pub(crate) const GAME_AT_BELT: u32 = 1 << 28;
/// (0.5.49, vivr 0.9.188, wheel.rs) The weapon wheel is open over the 3D view.
pub(crate) const GAME_WHEEL: u32 = 1 << 29;
/// (0.5.63, vivr 0.9.192, car.rs) The player drives a car and the left controller is where the
/// steering wheel is: its grip closed there takes the wheel (wheel.rs), not the gun.
pub(crate) const GAME_AT_WHEEL: u32 = 1 << 30;
/// (0.5.104, vivr 0.9.200, scene.rs) One of the game's cutscenes is drawn around the head.
pub(crate) const GAME_SCENE: u32 = 1 << 31;
// VRG1 flags, bits 16 to 23 (mod 0.9.174): the gun just fired (rumble.rs, `Guns`).

static POSE: AtomicUsize = AtomicUsize::new(0);
static GAME: AtomicUsize = AtomicUsize::new(0);

/// VRG1 offset 60 (mod 0.9.59): the mod's settings menu counts it up on every hook call while it
/// is open; read without the sequence lock (one u32).
const GAME_MENU_BEAT: usize = 60;

/// The mod's menu heartbeat (0 while the block is not there).
pub(crate) fn game_menu_beat() -> u32 {
    let g = GAME.load(Ordering::Acquire);
    if g == 0 {
        return 0;
    }
    // SAFETY: our own mapping of GAME_SIZE (64) bytes.
    unsafe { std::ptr::read_volatile((g + GAME_MENU_BEAT) as *const u32) }
}
/// VRG1 offset 56 (vivr 0.9.161): 1 while the game's menu or map is open; read without the
/// sequence lock (one u32). An older mod leaves it 0.
const GAME_PAUSED: usize = 56;

pub(crate) fn game_paused() -> bool {
    let g = GAME.load(Ordering::Acquire);
    // SAFETY: our own mapping of GAME_SIZE (64) bytes.
    g != 0 && unsafe { std::ptr::read_volatile((g + GAME_PAUSED) as *const u32) } == 1
}
static HANDS: AtomicUsize = AtomicUsize::new(0);

unsafe fn map(name: windows::core::PCWSTR, size: usize) -> usize {
    let Ok(h) = CreateFileMappingW(
        INVALID_HANDLE_VALUE,
        None,
        PAGE_READWRITE,
        0,
        size as u32,
        name,
    ) else {
        return 0;
    };
    // The handle is kept for the life of the process: the block must outlive every reader.
    MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, size).Value as usize
}

/// Makes both blocks (once). Returns whether both are there.
pub(crate) fn create() -> bool {
    if POSE.load(Ordering::Acquire) != 0 && GAME.load(Ordering::Acquire) != 0 {
        return true;
    }
    // SAFETY: named page-file mappings of the sizes given; a fresh mapping is zero-filled.
    unsafe {
        if POSE.load(Ordering::Acquire) == 0 {
            let p = map(w!("Local\\ViperVrPose"), POSE_SIZE);
            if p != 0 {
                wr32(p, 4, 1);
                wr32(p, POSE_RUNTIME, RUNTIME_NOT_YET);
                wr32(p, 0, POSE_MAGIC);
                POSE.store(p, Ordering::Release);
            }
        }
        if GAME.load(Ordering::Acquire) == 0 {
            let g = map(w!("Local\\ViperVrGame"), GAME_SIZE);
            if g != 0 {
                wr32(g, 4, 1);
                wr32(g, 0, GAME_MAGIC);
                GAME.store(g, Ordering::Release);
            }
        }
        // (0.5.42) The rings where a hand has something to do (marks.rs): an extra too.
        if !crate::marks::has_block() {
            let m = map(w!("Local\\VivrMarks1"), crate::marks::SIZE);
            if m != 0 {
                wr32(m, 4, 3); // 2: kind 2, a scope, is shown (0.5.47); 3: kind 3, the aim dot (0.5.127)
                wr32(m, 0, crate::marks::MAGIC);
                crate::marks::set_block(m);
            }
        }
        // (0.5.151) The laser on the game's menus (laser.rs): an extra too.
        if !crate::laser::has_block() {
            let m = map(w!("Local\\VivrLaser1"), crate::laser::SIZE);
            if m != 0 {
                wr32(m, 4, 1);
                wr32(m, 0, crate::laser::MAGIC);
                crate::laser::set_block(m);
            }
        }
        // The hands' block is an extra: the head works without it.
        if HANDS.load(Ordering::Acquire) == 0 {
            let h = map(w!("Local\\ViperVrHands"), HANDS_SIZE);
            if h != 0 {
                wr32(h, 4, 1);
                wr32(h, 0, HANDS_MAGIC);
                HANDS.store(h, Ordering::Release);
            }
        }
    }
    POSE.load(Ordering::Acquire) != 0 && GAME.load(Ordering::Acquire) != 0
}

unsafe fn wr32(base: usize, off: usize, v: u32) {
    std::ptr::write_volatile((base + off) as *mut u32, v);
}

unsafe fn rd32(base: usize, off: usize) -> u32 {
    std::ptr::read_volatile((base + off) as *const u32)
}

pub(crate) struct PoseSample {
    pub flags: u32,
    pub time_us: u64,
    pub orient: [f32; 4],
    pub pos: [f32; 3],
    pub ipd: f32,
    /// The field of view the game should draw with (angleLeft, angleRight, angleUp, angleDown),
    /// for the left eye.
    pub fov: [f32; 4],
    pub frame: u32,
}

/// Publishes a head pose (one writer: the XR thread). Returns its sequence number (even, never
/// 0), or 0 when the block is not there.
pub(crate) fn publish_pose(s: &PoseSample) -> u32 {
    let p = POSE.load(Ordering::Acquire);
    if p == 0 {
        return 0;
    }
    // SAFETY: our own mapping of POSE_SIZE bytes; offsets as in PROTOCOLO_POSE.md.
    unsafe {
        let mut seq = rd32(p, 8).wrapping_add(1) | 1;
        if seq == u32::MAX {
            seq = 1; // the even number after it would be 0, which means "none"
        }
        wr32(p, 8, seq);
        fence(Ordering::SeqCst);
        wr32(p, 12, s.flags);
        std::ptr::write_volatile((p + 16) as *mut u64, s.time_us);
        for (i, v) in s.orient.iter().enumerate() {
            wr32(p, 24 + 4 * i, v.to_bits());
        }
        for (i, v) in s.pos.iter().enumerate() {
            wr32(p, 40 + 4 * i, v.to_bits());
        }
        wr32(p, 52, s.ipd.to_bits());
        // (The right eye's is the left one's in the mirror: without `lens_view`, the same.)
        let [left, right, up, down] = s.fov;
        let mirrored = [-right, -left, up, down];
        for (i, (l, r)) in s.fov.iter().zip(mirrored).enumerate() {
            wr32(p, 56 + 4 * i, l.to_bits());
            wr32(p, 72 + 4 * i, r.to_bits());
        }
        wr32(p, 88, 0);
        wr32(p, 92, s.frame);
        fence(Ordering::SeqCst);
        wr32(p, 8, seq.wrapping_add(1));
        seq.wrapping_add(1)
    }
}

/// (0.5.38) How old the head pose of the picture just sent to the headset was (us). VRP1 offset
/// 108, outside the sequence lock (one writer: the XR thread).
pub(crate) fn publish_age(us: u32) {
    let p = POSE.load(Ordering::Acquire);
    if p != 0 {
        // SAFETY: as in `publish_pose`.
        unsafe { wr32(p, 108, us) };
    }
}

/// (0.5.38) The frame lock, for the mod's wait before the frame (vivr 0.9.174, gate.rs): its
/// period (us, 0: no lock), how long this present was held (us, under 0: late), and a count.
/// VRP1 offsets 96, 100, 104, outside the sequence lock (one writer: the presenting thread).
pub(crate) fn publish_lock(period_us: u32, held_us: i32) {
    let p = POSE.load(Ordering::Acquire);
    if p != 0 {
        // SAFETY: as in `publish_pose`.
        unsafe {
            wr32(p, 100, held_us as u32);
            wr32(p, 96, period_us);
            wr32(p, 104, rd32(p, 104).wrapping_add(1));
        }
    }
}

/// VRP1 offset 112 (0.5.165, vivr 0.9.256 postfx.rs), outside the sequence lock: which OpenXR runtime
/// has the headset. A host before it leaves 0.
const POSE_RUNTIME: usize = 112;
/// None was opened yet.
const RUNTIME_NOT_YET: u32 = 1;
const RUNTIME_OTHER: u32 = 2;
const RUNTIME_STEAMVR: u32 = 3;

/// By the name the runtime gives itself ("SteamVR/OpenXR"; "?": it gave none) and its manifest's
/// place (`...\steamapps\common\SteamVR\steamxr_win64.json`).
fn runtime_kind(name: &str, manifest: &std::path::Path) -> u32 {
    let steam = |s: &str| {
        let s = s.to_ascii_lowercase();
        s.contains("steamvr") || s.contains("steamxr")
    };
    if steam(name) || steam(&manifest.to_string_lossy()) {
        RUNTIME_STEAMVR
    } else {
        RUNTIME_OTHER
    }
}

/// Tells the mod which runtime was opened, by its name and manifest (`None`: none yet; one writer:
/// the XR thread).
pub(crate) fn publish_runtime(opened: Option<(&str, &std::path::Path)>) {
    let kind = opened.map_or(RUNTIME_NOT_YET, |(name, at)| runtime_kind(name, at));
    let p = POSE.load(Ordering::Acquire);
    if p != 0 {
        // SAFETY: as in `publish_pose`.
        unsafe { wr32(p, POSE_RUNTIME, kind) };
    }
}

/// Marks the pose as no longer valid (the headset went away): the mod falls back at once.
pub(crate) fn unpublish_pose() {
    let p = POSE.load(Ordering::Acquire);
    if p == 0 {
        return;
    }
    // SAFETY: as in `publish_pose`.
    unsafe {
        let seq = rd32(p, 8).wrapping_add(1) | 1;
        wr32(p, 8, seq);
        fence(Ordering::SeqCst);
        wr32(p, 12, 0);
        fence(Ordering::SeqCst);
        wr32(p, 8, seq.wrapping_add(1));
    }
}

/// One controller, in the same space as the head (OpenXR LOCAL).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hand {
    /// `HAND_*` bits.
    pub flags: u32,
    /// The grip pose: orientation (x, y, z, w) and position (metres).
    pub orient: [f32; 4],
    pub pos: [f32; 3],
    /// The index trigger and the grip, 0 to 1.
    pub trigger: f32,
    pub grip: f32,
    /// `BTN_*` and `TOUCH_*` bits.
    pub buttons: u32,
}

/// Publishes both hands (left, right) for the mod (one writer: the XR thread). `head_seq`: the
/// sequence number of the head pose published in the same headset frame.
/// `right_stick`: the right controller's stick (x to the right, y forward), when it is read.
pub(crate) fn publish_hands(
    hands: &[Hand; 2],
    right_stick: Option<[f32; 2]>,
    left_stick: Option<[f32; 2]>,
    buttons: bool,
    wheel: bool,
    steers: bool,
    map: bool,
    time_us: u64,
    head_seq: u32,
    frame: u32,
) {
    let p = HANDS.load(Ordering::Acquire);
    if p == 0 {
        return;
    }
    // SAFETY: our own mapping of HANDS_SIZE bytes; offsets as in PROTOCOLO_POSE.md.
    unsafe {
        let mut seq = rd32(p, 8).wrapping_add(1) | 1;
        if seq == u32::MAX {
            seq = 1;
        }
        wr32(p, 8, seq);
        fence(Ordering::SeqCst);
        let stick = if right_stick.is_some() {
            HANDS_STICK
        } else {
            0
        };
        let left = if left_stick.is_some() {
            HANDS_LEFT_STICK
        } else {
            0
        };
        let pressed = if buttons { HANDS_BUTTONS } else { 0 }
            | if wheel { HANDS_WHEEL } else { 0 }
            | if steers { HANDS_STEERS } else { 0 }
            | if map { HANDS_MAP } else { 0 };
        wr32(
            p,
            12,
            (hands[0].flags & 0xFF) | ((hands[1].flags & 0xFF) << 8) | stick | left | pressed,
        );
        let [sx, sy] = right_stick.unwrap_or([0.0; 2]);
        wr32(p, 112, sx.to_bits());
        wr32(p, 116, sy.to_bits());
        let [lx, ly] = left_stick.unwrap_or([0.0; 2]);
        wr32(p, 120, lx.to_bits());
        wr32(p, 124, ly.to_bits());
        std::ptr::write_volatile((p + 16) as *mut u64, time_us);
        wr32(p, 24, head_seq);
        wr32(p, 28, frame);
        for (i, h) in hands.iter().enumerate() {
            let at = 32 + 40 * i;
            for (k, v) in h.orient.iter().enumerate() {
                wr32(p, at + 4 * k, v.to_bits());
            }
            for (k, v) in h.pos.iter().enumerate() {
                wr32(p, at + 16 + 4 * k, v.to_bits());
            }
            wr32(p, at + 28, h.trigger.to_bits());
            wr32(p, at + 32, h.grip.to_bits());
            wr32(p, at + 36, if buttons { h.buttons } else { 0 });
        }
        fence(Ordering::SeqCst);
        wr32(p, 8, seq.wrapping_add(1));
    }
}

/// Marks the hands as gone (no controllers, or the headset went away).
pub(crate) fn unpublish_hands() {
    let p = HANDS.load(Ordering::Acquire);
    if p == 0 {
        return;
    }
    // SAFETY: as in `publish_hands`.
    unsafe {
        let seq = rd32(p, 8).wrapping_add(1) | 1;
        wr32(p, 8, seq);
        fence(Ordering::SeqCst);
        wr32(p, 12, 0);
        fence(Ordering::SeqCst);
        wr32(p, 8, seq.wrapping_add(1));
    }
}

/// What the mod last wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GameState {
    pub flags: u32,
    /// The VRP1 sequence number of the pose last written to the game camera (0: none).
    pub applied_seq: u32,
    /// Counts the hook calls that turned the camera.
    pub calls: u32,
    pub fov_deg: f32,
    /// With `GAME_SNAP`: the right stick's sideways push the game is to see.
    pub turn_rx: i16,
    /// With `GAME_ROOM_STEP`: the left stick the game is to see (x right, y ahead).
    pub step: [i16; 2],
}

/// What the mod's viewport hook says about the newest frame the game built its camera for
/// (VRG1 offsets 32, 36, 40; written on the render thread outside the offset-8 seqlock,
/// `frame_count` last): the pose that frame was built with and its real vertical field of view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GameFrame {
    /// Counts the frames built (0: the mod does not write these fields).
    pub count: u32,
    /// The VRP1 sequence number of the pose that frame's camera was built with.
    pub seq: u32,
    /// The frame's vertical field of view in degrees (0 or out of range: not known).
    pub fov_deg: f32,
    /// The eye the mod moved that frame's camera to (VRG1 offset 52; alternate-eye stereo):
    /// 0 none (between the eyes), 1 left, 2 right.
    pub eye: u8,
}

/// The newest built frame the mod reported, if any (a consistent read: the count did not move).
pub(crate) fn game_frame() -> Option<GameFrame> {
    let g = GAME.load(Ordering::Acquire);
    if g == 0 {
        return None;
    }
    // SAFETY: our own mapping of GAME_SIZE bytes.
    unsafe {
        for _ in 0..4 {
            let c1 = rd32(g, 40);
            fence(Ordering::SeqCst);
            let seq = rd32(g, 32);
            let fov = f32::from_bits(rd32(g, 36));
            let eye = rd32(g, 52);
            fence(Ordering::SeqCst);
            if rd32(g, 40) == c1 {
                let eye = if eye <= 2 { eye as u8 } else { 0 };
                return (c1 != 0).then_some(GameFrame {
                    count: c1,
                    seq,
                    fov_deg: fov,
                    eye,
                });
            }
        }
    }
    None
}

/// One of the game's cutscenes is around the head now.
pub(crate) fn scene() -> bool {
    game_state().is_some_and(|g| g.flags & GAME_SCENE != 0)
}

/// The mod's block, if it has written a consistent state.
pub(crate) fn game_state() -> Option<GameState> {
    let g = GAME.load(Ordering::Acquire);
    if g == 0 {
        return None;
    }
    // SAFETY: our own mapping of GAME_SIZE bytes.
    unsafe {
        for _ in 0..4 {
            let s1 = rd32(g, 8);
            if s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            fence(Ordering::SeqCst);
            let st = GameState {
                flags: rd32(g, 12),
                applied_seq: rd32(g, 16),
                calls: rd32(g, 20),
                fov_deg: f32::from_bits(rd32(g, 24)),
                turn_rx: (rd32(g, 28) as i32).clamp(-32767, 32767) as i16,
                step: [
                    (rd32(g, 44) as i32).clamp(-32767, 32767) as i16,
                    (rd32(g, 48) as i32).clamp(-32767, 32767) as i16,
                ],
            };
            fence(Ordering::SeqCst);
            if rd32(g, 8) == s1 {
                return Some(st);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steamvr_is_known_by_its_name() {
        let kind = |name: &str, at: &str| runtime_kind(name, std::path::Path::new(at));
        let steam = r"C:\Steam\steamapps\common\SteamVR\steamxr_win64.json";
        assert_eq!(kind("SteamVR/OpenXR", "x.json"), RUNTIME_STEAMVR);
        assert_eq!(kind("?", steam), RUNTIME_STEAMVR);
        let vd = r"C:\Virtual Desktop Streamer\OpenXR\virtualdesktop-openxr.json";
        assert_eq!(kind("VirtualDesktopXR", vd), RUNTIME_OTHER);
    }
}
