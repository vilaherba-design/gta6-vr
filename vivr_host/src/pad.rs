//! The Touch controllers as the game's pad: hooks on the program's `XInputGetState` and
//! `XInputSetState` imports (Darner polls XInput through them: `darner-hle`, `gameinput.rs`).
//!
//! The headset thread writes the pad it made of the controllers ([`set`]); the hooks add it to
//! slot 0. With an Xbox pad plugged in both work at once (buttons of either, the deeper trigger,
//! the stick pushed further); without one, slot 0 reads as a pad that is plugged in while the
//! controllers are in use. The game's rumble on slot 0 is kept for the headset thread, which
//! passes it on to the controllers ([`rumble`]).
//!
//! The hook also holds the left trigger (the aim) while the mod asks for it in the shared game
//! block (`GAME_STRAFE`): aiming is the game's only way of walking back and sideways with the
//! body facing the view. That needs a pad in slot 0, the controllers' or a real one.
//!
//! And while the mod turns the view in steps (`GAME_SNAP`, snap turn) the right stick's sideways
//! push is the one the mod asks for (`turn_rx`), not the stick's own: the mod reads the stick in
//! the hands block and pushes it itself, the whole step at once.
//!
//! On foot (`GAME_ON_FOOT`, mod 0.9.87) with `move_dir = hand`, the controllers' left stick is
//! turned by the left hand's heading from the head's: the game takes the stick from the camera,
//! which the head turns, so pushing ahead walks where the left hand points.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::padmap::{Easy, Pad, Press, TapHold};
use crate::wheel::Steer;
use crate::{guarded, log};

/// How long the left trigger is let go before a hold's RT (the game draws a gun otherwise).
const HOLD_AFTER: Duration = Duration::from_millis(250);

/// (0.5.155) B held this long on foot takes cover; and how long the game gets what B stands for.
const COVER_MS: u64 = 350;
const B_PULSE_MS: u64 = 150;

/// Milliseconds since the first call.
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

const ERROR_SUCCESS: u32 = 0;

/// The mod's wish to strafe counts while its hook calls go on: one that stopped (a menu, a
/// load, the mod cut off) must not leave the trigger held.
const STRAFE_STALE: Duration = Duration::from_millis(300);

/// `XINPUT_GAMEPAD`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Gamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
}

/// `XINPUT_STATE`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct State {
    packet: u32,
    pad: Gamepad,
}

/// `XINPUT_VIBRATION`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Vibration {
    low: u16,
    high: u16,
}

type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;
type SetState = unsafe extern "system" fn(u32, *const Vibration) -> u32;

static ORIG_GET: AtomicUsize = AtomicUsize::new(0);
static ORIG_SET: AtomicUsize = AtomicUsize::new(0);

/// The game's rumble on slot 0: low-frequency (left) motor in the high half, high-frequency
/// (right) in the low half.
static RUMBLE: AtomicU32 = AtomicU32::new(0);

/// (0.5.18) The player holds the aim (the pad's left trigger, on foot, the mod's menu closed;
/// not the mod's own hold for walking sideways). For `aim_eye`.
static AIMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What [`radio`] tells.
static RADIO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn aiming() -> bool {
    AIMING.load(Ordering::Relaxed)
}

struct Shared {
    /// B on foot is bullet time now (logged when it starts).
    focused: bool,
    /// The phone is out, and the direction the right stick gives it.
    phone: bool,
    phone_dpad: u16,
    /// B with the phone out; and one held on as the phone goes: the game sees no more of it.
    phone_b: crate::phoneb::PhoneB,
    b_eaten: bool,
    /// In a vehicle the controllers drive with the left stick (logged when it changes).
    driving: bool,
    /// (0.5.40) In an aircraft (logged when it changes); the grips closed as the game's menu
    /// opened; and whether the B held now was pressed with the player crouched by the game.
    flying: bool,
    menu_held: Option<u16>,
    /// (0.5.40) Bare hands: since when the left trigger and the right grip ask for a hold.
    hold_since: Option<Instant>,
    b_stands: Option<bool>,
    /// (0.5.155, `easy_controls`) B on foot: tapped, bullet time until then; held, cover until then.
    b_press: TapHold,
    b_tap_until: u64,
    /// (0.5.156) That B was pressed with the player crouched by the game: a touch stands up.
    b_tap_stands: bool,
    cover_until: u64,
    /// For the log: cover was asked for.
    covered: bool,
    /// The controllers are in use (the headset session runs and they have been seen).
    active: bool,
    pad: Pad,
    /// What slot 0 last read as, and its packet number (bumped when it changes).
    last: Option<Pad>,
    packet: u32,
    /// For the log: whether the game has asked yet.
    polled: bool,
    /// The mod's count of hook calls as last seen, and when it last moved.
    game_calls: u32,
    game_at: Option<Instant>,
    /// A real pad alone had the trigger added once: its packet numbers are ours from then on.
    own_packets: bool,
    /// For the log: the trigger was held for the mod.
    strafed: bool,
    /// For the log: the right stick was given to the mod's snap turn.
    snapped: bool,
    /// The mod's settings menu: its heartbeat as last seen, when it last moved, and (for the
    /// log) whether the pad is being kept at rest for it.
    menu_beat: u32,
    menu_at: Option<Instant>,
    menu_rest: bool,
    /// The left hand's heading from the head's (radians, positive to the left), from the
    /// headset thread's newest frame where both poses were good, and when it came.
    hand_turn: Option<(f32, Instant)>,
    /// (0.5.41) The wheel in the hands (wheel.rs): the stick's push it stands for, and when.
    wheel: Option<(Steer, Instant)>,
    /// (0.5.63) The left grip is the wheel's (also in a menu, until it opens): not the gun's.
    left_steers: bool,
    /// For the log: the room step's push was given (mod 0.9.107).
    stepped: bool,
    /// For the log: the stick walks where the left hand points, and when that was last logged.
    hand_walk: bool,
    hand_walk_logged: Option<Instant>,
}

impl Shared {
    /// The mod's settings menu is open (its heartbeat moved less than 300 ms ago).
    fn menu_open(&mut self) -> bool {
        let beat = crate::shm::game_menu_beat();
        let now = Instant::now();
        if beat != self.menu_beat {
            self.menu_beat = beat;
            self.menu_at = Some(now);
        }
        self.menu_at
            .is_some_and(|t| now.duration_since(t) < STRAFE_STALE)
    }

    /// What the mod asks for now, while its hook calls go on: the aim that keeps the body facing
    /// the view, and the right stick's sideways push for its snap turn.
    /// And (mod 0.9.87) whether the player is on foot with VR on and the mod's menu closed.
    fn mod_now(&mut self) -> (bool, Option<i16>, bool) {
        self.mod_now_step().0
    }

    /// [`Shared::mod_now`] and (mod 0.9.107) the room step's push for the left stick.
    fn mod_now_step(&mut self) -> ((bool, Option<i16>, bool), Option<[i16; 2]>) {
        let Some(g) = crate::shm::game_state() else {
            return ((false, None, false), None);
        };
        let now = Instant::now();
        if g.calls != self.game_calls {
            self.game_calls = g.calls;
            self.game_at = Some(now);
        }
        if !self
            .game_at
            .is_some_and(|t| now.duration_since(t) < STRAFE_STALE)
        {
            return ((false, None, false), None);
        }
        (
            (
                g.flags & crate::shm::GAME_STRAFE != 0,
                (g.flags & crate::shm::GAME_SNAP != 0).then_some(g.turn_rx),
                g.flags & crate::shm::GAME_ON_FOOT != 0,
            ),
            (g.flags & crate::shm::GAME_ROOM_STEP != 0).then_some(g.step),
        )
    }

    /// The mod says (fresh) that VR is on and the player sits in a vehicle: its flag
    /// `GAME_IN_VEHICLE`, or (a mod without that flag) the camera turned with the headset while
    /// the player is not on foot. The menu is checked by the caller.
    fn seated(&self) -> bool {
        let fresh = self
            .game_at
            .is_some_and(|t| Instant::now().duration_since(t) < STRAFE_STALE);
        fresh
            && crate::shm::game_state().is_some_and(|g| {
                g.flags & crate::shm::GAME_IN_VEHICLE != 0
                    || (g.flags & crate::shm::GAME_SEAT_TOLD == 0
                        && g.flags & crate::shm::GAME_HEAD_DRIVEN != 0
                        && g.flags & crate::shm::GAME_ON_FOOT == 0)
            })
    }

    /// The mod says this now (fresh).
    fn told(&self, flag: u32) -> bool {
        self.game_at
            .is_some_and(|t| Instant::now().duration_since(t) < STRAFE_STALE)
            && crate::shm::game_state().is_some_and(|g| g.flags & flag != 0)
    }

    /// The turn for the controllers' left stick now: `move_dir = hand`, on foot (the mod's flag,
    /// fresh) and both poses good in a recent headset frame. Logs a change (once a second at
    /// most).
    fn walk_turn(&mut self, on_foot: bool, menu: bool) -> Option<f32> {
        let now = Instant::now();
        let turn = self
            .hand_turn
            .filter(|(_, at)| now.duration_since(*at) < STRAFE_STALE)
            .map(|(d, _)| d)
            .filter(|_| {
                self.active
                    && on_foot
                    && !menu
                    && crate::config::get().move_dir == crate::config::MoveDir::Hand
            });
        if turn.is_some() != self.hand_walk
            && !self
                .hand_walk_logged
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            self.hand_walk = turn.is_some();
            self.hand_walk_logged = Some(now);
            log!(
                "paso: dirección del mando {} (d = {:.0} grados)",
                if self.hand_walk { "activa" } else { "inactiva" },
                self.hand_turn.map_or(0.0, |(d, _)| d.to_degrees())
            );
        }
        turn
    }
}

/// The left hand's heading from the head's this headset frame (`None`: a pose is not good).
pub(crate) fn set_hand_turn(d: Option<f32>) {
    let mut s = shared();
    s.hand_turn = d.filter(|d| d.is_finite()).map(|d| (d, Instant::now()));
}

/// The controllers drive a vehicle now.
pub(crate) fn driving() -> bool {
    shared().driving
}

/// (0.5.48) The left hand is on foot, away from the holsters and the gun, with nothing to take: its
/// grip held on is the weapon wheel (`grip_wheel`).
pub(crate) fn left_free() -> bool {
    if !crate::config::get().grip_wheel || crate::shm::game_paused() {
        return false;
    }
    use crate::shm::{GAME_CHUTE, GAME_LEFT_BUSY, GAME_ON_FOOT, GAME_PHONE, GAME_USING};
    let s = shared();
    let busy =
        crate::holster::GAME_HOLSTER_L | GAME_LEFT_BUSY | GAME_PHONE | GAME_USING | GAME_CHUTE;
    s.told(GAME_ON_FOOT) && !s.told(busy)
}

/// (0.5.179) On foot next to something the game lets the player pick up, with a tap of LB. Not with
/// `left_grip`: there every press of that grip is LB already.
pub(crate) fn pickup_near() -> bool {
    let s = shared();
    !crate::config::get().left_grip
        && s.told(crate::shm::GAME_ON_FOOT)
        && s.told(crate::shm::GAME_FLYING)
}

/// (0.5.155) What the easy layout (`easy_controls`) may take of the controllers now.
pub(crate) fn easy() -> Easy {
    if !crate::config::get().easy_controls {
        return Easy::default();
    }
    if crate::shm::game_paused() {
        return Easy {
            paused: true,
            ..Easy::default()
        };
    }
    use crate::shm::{
        GAME_CHUTE, GAME_FLYING, GAME_IN_VEHICLE, GAME_NO_B, GAME_ON_FOOT, GAME_PHONE, GAME_USING,
    };
    let mut s = shared();
    let foot = s.told(GAME_ON_FOOT);
    let press = !s.menu_open()
        && (foot || s.told(GAME_IN_VEHICLE | GAME_FLYING))
        && !s.told(GAME_PHONE | GAME_USING | GAME_CHUTE | GAME_NO_B);
    // The left grip closed on the gun in a vehicle: the right stick drives (padmap.rs `drive`).
    let drives = s.driving && !s.left_steers && s.pad.buttons & crate::padmap::LEFT_SHOULDER != 0;
    let steers = s
        .wheel
        .is_some_and(|(x, at)| x.hands != [false; 2] && at.elapsed() < STRAFE_STALE);
    Easy {
        press,
        up: press && !drives,
        foot,
        drives: s.driving,
        steers,
        paused: false,
    }
}

/// The left hand is at the belt with a gun in the other: its grip may close on a magazine.
pub(crate) fn at_belt() -> bool {
    shared().told(crate::shm::GAME_AT_BELT)
}

/// The weapon wheel is open over the 3D view: the middle of the interface is part of it.
pub(crate) fn weapon_wheel() -> bool {
    shared().told(crate::shm::GAME_WHEEL)
}

/// (0.5.176) The mod's menu is open.
pub(crate) fn mod_menu() -> bool {
    shared().menu_open()
}

/// (0.5.63) The left hand is at the steering wheel of the car the player drives.
pub(crate) fn at_wheel() -> bool {
    shared().told(crate::shm::GAME_AT_WHEEL)
}

/// The wheel held in the hands (`None`: let go of), and whether the closed left grip is its own.
pub(crate) fn set_wheel(x: Option<Steer>, left: bool) {
    let mut s = shared();
    s.left_steers = left;
    let held = x.map_or([false; 2], |x| x.hands);
    if held != s.wheel.map_or([false; 2], |(x, _)| x.hands) {
        log!(
            "pad: the wheel is held by {}",
            match held {
                [false, false] => "no hand",
                [true, false] => "the left hand",
                [false, true] => "the right hand",
                [true, true] => "both hands",
            }
        );
    }
    s.wheel = x.map(|x| (x, Instant::now()));
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    active: false,
    pad: Pad {
        buttons: 0,
        lt: 0,
        rt: 0,
        lx: 0,
        ly: 0,
        rx: 0,
        ry: 0,
        focus: false,
        b_over: false,
        chord: 0,
        pick_up: false,
        radio: false,
    },
    last: None,
    packet: 0,
    polled: false,
    game_calls: 0,
    game_at: None,
    own_packets: false,
    strafed: false,
    snapped: false,
    menu_beat: 0,
    menu_at: None,
    menu_rest: false,
    hand_turn: None,
    wheel: None,
    left_steers: false,
    stepped: false,
    hand_walk: false,
    hand_walk_logged: None,
    focused: false,
    phone: false,
    phone_dpad: 0,
    phone_b: crate::phoneb::PhoneB::NEW,
    b_eaten: false,
    driving: false,
    flying: false,
    menu_held: None,
    hold_since: None,
    b_stands: None,
    b_press: TapHold::Up,
    b_tap_until: 0,
    b_tap_stands: false,
    cover_until: 0,
    covered: false,
});

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pad of the controllers now; `None`: they are not in use (slot 0 is the real pad's alone).
pub(crate) fn set(pad: Option<Pad>) {
    let mut s = shared();
    s.active = pad.is_some();
    s.pad = pad.unwrap_or_default();
    let radio = s.pad.radio;
    drop(s);
    if RADIO.swap(radio, Ordering::Relaxed) != radio {
        log!(
            "pad: {}",
            if radio {
                "the radio's menu stays open with the right stick let go: that stick and the grips = stations, A and B = the menu's"
            } else {
                "the radio's menu is let go of"
            }
        );
    }
}

/// (0.5.164) The radio's menu is held open (padmap.rs): the grips are LB and RB there.
pub(crate) fn radio() -> bool {
    RADIO.load(Ordering::Relaxed)
}

/// The game's rumble on slot 0 now, 0 to 1: (left motor, right motor).
pub(crate) fn rumble() -> (f32, f32) {
    let r = RUMBLE.load(Ordering::Relaxed);
    ((r >> 16) as f32 / 65535.0, (r & 0xFFFF) as f32 / 65535.0)
}

/// Whether the game reads the pad through the hooks (both imports were found).
pub(crate) fn hooked() -> bool {
    ORIG_GET.load(Ordering::Relaxed) != 0
}

pub(crate) fn install() {
    // SAFETY: the program's own import table, as in `hooks::install`.
    unsafe {
        for dll in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
            let Some(get) = crate::hooks::patch_import(
                dll,
                "XInputGetState",
                hook_get_state as *const () as usize,
            ) else {
                continue;
            };
            ORIG_GET.store(get, Ordering::SeqCst);
            match crate::hooks::patch_import(dll, "XInputSetState", hook_set_state as *const () as usize) {
                Some(set) => ORIG_SET.store(set, Ordering::SeqCst),
                None => log!("pad: the program does not import {dll}!XInputSetState: no rumble in the controllers"),
            }
            log!("hook: the program's import {dll}!XInputGetState (the Quest controllers become pad 1)");
            return;
        }
        log!("pad: the program imports no XInputGetState: the Quest controllers cannot act as the pad");
    }
}

fn to_pad(g: &Gamepad) -> Pad {
    Pad {
        buttons: g.buttons,
        lt: g.left_trigger,
        rt: g.right_trigger,
        lx: g.lx,
        ly: g.ly,
        rx: g.rx,
        ry: g.ry,
        focus: false,
        b_over: false,
        chord: 0,
        pick_up: false,
        radio: false,
    }
}

fn to_gamepad(p: &Pad) -> Gamepad {
    Gamepad {
        buttons: p.buttons,
        left_trigger: p.lt,
        right_trigger: p.rt,
        lx: p.lx,
        ly: p.ly,
        rx: p.rx,
        ry: p.ry,
    }
}

unsafe extern "system" fn hook_get_state(slot: u32, state: *mut State) -> u32 {
    let orig = ORIG_GET.load(Ordering::SeqCst);
    if orig == 0 {
        return 1167; // ERROR_DEVICE_NOT_CONNECTED: cannot happen (stored before the patch)
    }
    let orig: GetState = std::mem::transmute(orig);
    let r = orig(slot, state);
    if slot != 0 || state.is_null() || crate::DISABLED.load(Ordering::Relaxed) {
        return r;
    }
    let mut out = r;
    guarded("the pad hook", || {
        let mut s = shared();
        let ((strafe, turn_rx, on_foot), step) = s.mod_now_step();
        // (0.5.42) In the game's menu the sticks and the triggers are the menu's: nothing the mod
        // asks for, no turn to the hand, no phone.
        let paused = crate::shm::game_paused();
        let (strafe, turn_rx, step) = if paused {
            (false, None, None)
        } else {
            (strafe, turn_rx, step)
        };
        let real_pad = r == ERROR_SUCCESS;
        if !s.active {
            // No controllers: a real pad stays as it is, but for the aim the mod asks for. The
            // room step's push (a test with the simulated head and no pad) is given as a pad.
            if !((real_pad || step.is_some()) && (strafe || s.own_packets || step.is_some())) {
                AIMING.store(
                    on_foot && real_pad && (*state).pad.left_trigger > 128,
                    Ordering::Relaxed,
                );
                s.last = None;
                return;
            }
            s.own_packets = true;
        }
        if strafe && !s.strafed {
            s.strafed = true;
            log!("pad: the left trigger is held while the mod asks for it (walking back or sideways facing the view)");
        }
        if s.active && !s.polled {
            s.polled = true;
            log!(
                "pad: the game reads the Quest controllers as pad 1 (a real pad in slot 1: {})",
                if r == ERROR_SUCCESS {
                    "yes, both work"
                } else {
                    "none"
                }
            );
        }
        let real = if real_pad {
            to_pad(&(*state).pad)
        } else {
            Pad::default()
        };
        // (0.5.151) A pull of the laser's is nobody else's, in a vehicle neither (laser.rs).
        let laser = crate::laser::pad();
        if laser.1 {
            s.pad.rt = 0;
        }
        // On foot with `move_dir = hand`: the controllers' left stick (only theirs; a real pad
        // is left alone) walks where the left hand points, not where the head looks.
        let mut quest = s.pad;
        let menu_now = s.menu_open();
        // Nor on a ladder, using something or under the parachute, whose stick is not the view's.
        let own_stick = paused || crate::fist::using() || s.told(crate::shm::GAME_CHUTE);
        if let Some(d) = s.walk_turn(on_foot && !own_stick, menu_now) {
            (quest.lx, quest.ly) = crate::padmap::turn_stick(quest.lx, quest.ly, d);
        }
        // (0.5.44) A gun with no round in its chamber.
        // (0.5.111) Not a knife or a bat: where its swings do not count (climbing, using something, the
        // parachute) the trigger stays the game's; where they do, fist.rs keeps it below.
        if on_foot && !paused && s.told(crate::shm::GAME_NO_FIRE) && !crate::fist::blade() {
            quest.rt = 0;
        }
        // (0.5.152) Thrown by letting go of the grip.
        if s.active && on_foot && !paused && !menu_now && crate::fist::throws() {
            quest.rt = 255;
        }
        // (0.5.32) With the phone out the right stick is the direction pad, all the phone listens to.
        let phone = s.active
            && !menu_now
            && !paused
            && crate::config::get().phone_stick
            && crate::fist::phone_out();
        if phone != s.phone {
            s.phone = phone;
            s.phone_dpad = 0;
            log!(
                "pad: {}",
                if phone {
                    "the phone is out: the right stick = direction pad, B = back"
                } else {
                    "the phone is put away"
                }
            );
        }
        if phone {
            s.phone_dpad = crate::padmap::stick_dpad(quest.rx, quest.ry, s.phone_dpad);
            quest.buttons |= s.phone_dpad;
            (quest.rx, quest.ry) = (0, 0);
        }
        // (0.5.36) B while the phone goes away would crouch the player (phoneb.rs).
        let b = quest.buttons & crate::padmap::B != 0;
        let calling = phone && on_foot;
        s.b_eaten = b && s.active && !menu_now && (s.b_eaten || calling);
        if calling {
            if s.phone_b
                .step(b, !crate::fist::no_b(), std::time::Instant::now())
            {
                quest.buttons |= crate::padmap::B;
            } else {
                quest.buttons &= !crate::padmap::B;
            }
        } else if s.b_eaten {
            quest.buttons &= !crate::padmap::B;
            quest.focus = false;
        }
        let mut merged = if s.active { real.merged(quest) } else { real };
        // A grip pressed with the hand in one of the mod's holsters is not LB/RB for the game
        // (holster.rs); a real pad's own LB/RB are left alone.
        if s.active {
            let mut keep = crate::holster::keep_from_game(s.pad.buttons);
            // `right_grip = false`: the right grip is RB (take cover) for no one but the mod.
            // (0.5.33) But RB dives in the water and eats what is in the hand, and (0.5.34) while
            // the player uses something the buttons are the game's own.
            // (0.5.177) Fishing, that grip holds the rod.
            // (0.5.181) Only that: B cuts the line, and was bullet time there too.
            let using = crate::fist::using();
            let rb = using && !crate::fist::fishing();
            if !crate::config::get().right_grip && !rb && !crate::fist::wants_rb() {
                keep |= crate::padmap::RIGHT_SHOULDER;
            }
            // `left_grip = false`: the left grip is LB (weapon) for no one but the mod.
            if !crate::config::get().left_grip {
                keep |= crate::padmap::LEFT_SHOULDER;
            }
            // (0.5.40) In an aircraft the left stick flies and the triggers give power, as on a pad,
            // and the right grip is RB, which shoots.
            let flying = !on_foot && !paused && s.told(crate::shm::GAME_FLYING);
            if flying != s.flying {
                s.flying = flying;
                log!(
                    "pad: {}",
                    if flying {
                        "in an aircraft: left stick = fly, triggers = power, right grip = RB (shoot), X and B = turn"
                    } else {
                        "out of the aircraft"
                    }
                );
            }
            // With the parachute open too the right grip shoots; the triggers are its two brakes.
            let chute = on_foot && !menu_now && !paused && s.told(crate::shm::GAME_CHUTE);
            // In the weapon wheel it is RB, which changes to the items.
            let wheel = quest.chord & crate::padmap::LEFT_SHOULDER != 0 && !quest.pick_up;
            if flying || chute || wheel {
                keep &= !crate::padmap::RIGHT_SHOULDER;
            }
            // In the game's menu the grips change its tabs.
            let grips = s.pad.buttons;
            let held = crate::padmap::menu_grips(&mut s.menu_held, paused, grips);
            if paused {
                keep = held;
                merged.buttons |=
                    s.pad.buttons & (crate::padmap::LEFT_SHOULDER | crate::padmap::RIGHT_SHOULDER);
            }
            // With the right stick pressed a grip is the game's wherever the hand is.
            keep &= !quest.chord;
            merged.buttons &= !(keep & !real.buttons);
            // `b_bullet_time` (default): on foot (the mod's flag, fresh) the controllers' B
            // alone is the game's Focus / Special, L3+R3 (bullet time), not B (crouch: in VR
            // the body crouches). In a car, in the mod's menu or with a real pad's B, B stays B.
            // (0.5.40) No button crouches: without `b_bullet_time` B does nothing there. Only when
            // the game itself has the player crouched is it B, which stands up.
            if quest.focus {
                let ducked = s.told(crate::shm::GAME_DUCKED);
                s.b_stands.get_or_insert(ducked);
            } else {
                s.b_stands = None;
            }
            let no_b = quest.focus
                && on_foot
                && !menu_now
                && !phone
                && !using
                && !paused
                && s.b_stands != Some(true);
            let (mut focus, mut cover) = (no_b, false);
            // (0.5.155) `easy_controls`: bullet time as B is let go, and B held on takes cover (RB).
            // A short RB, as held on it throws; and not where RB is something else.
            if crate::config::get().easy_controls {
                let now = now_ms();
                // (0.5.156) Behind a low cover the game has the player crouched: held, B leaves it
                // there too, and a touch is the game's B, which stands up.
                if let Some(ducked) = s.b_stands {
                    s.b_tap_stands = ducked;
                }
                let usable = on_foot && !menu_now && !phone && !using && !paused;
                match s.b_press.step(
                    quest.focus || quest.b_over,
                    usable && !quest.b_over,
                    now,
                    COVER_MS,
                ) {
                    Press::Tapped => s.b_tap_until = now + B_PULSE_MS,
                    Press::HeldNow if !chute && !crate::fist::wants_rb() => {
                        s.cover_until = now + B_PULSE_MS;
                        if !s.covered {
                            s.covered = true;
                            log!("pad: B held on foot = RB for the game (take or leave cover)");
                        }
                    }
                    _ => {}
                }
                let tapped = usable && now < s.b_tap_until;
                focus = tapped && !s.b_tap_stands;
                cover = usable && now < s.cover_until;
                if usable && real.buttons & crate::padmap::B == 0 {
                    merged.buttons &= !crate::padmap::B;
                    if tapped && s.b_tap_stands {
                        merged.buttons |= crate::padmap::B;
                    }
                }
            }
            focus &= crate::config::get().b_bullet_time;
            if no_b && real.buttons & crate::padmap::B == 0 {
                merged.buttons &= !crate::padmap::B;
            }
            if focus && real.buttons & crate::padmap::B == 0 {
                merged.buttons |= crate::padmap::LEFT_THUMB | crate::padmap::RIGHT_THUMB;
            }
            if cover {
                merged.buttons |= crate::padmap::RIGHT_SHOULDER;
            }
            if focus != s.focused {
                s.focused = focus;
                if focus {
                    log!("pad: B on foot = L3+R3 for the game (bullet time)");
                }
            }
            // `stick_drive` (default): in a vehicle the controllers' left stick drives (ahead
            // gas, back brake), the left grip takes the gun, the left trigger shoots, the right one
            // is the handbrake.
            let driving = !on_foot
                && !menu_now
                && !paused
                && !flying
                && crate::config::get().stick_drive
                && s.seated();
            if driving {
                let wheel = s.wheel.filter(|(_, at)| at.elapsed() < STRAFE_STALE);
                let hands = if s.left_steers {
                    crate::padmap::no_gun(quest)
                } else {
                    quest
                };
                merged = crate::padmap::drive(merged, hands, real, wheel.map(|(x, _)| x.push));
                // (0.5.40) LB and RB asked for with the right stick pressed.
                merged.buttons |= quest.chord;
                // On a bike the mod sends the body's lean: the stick's ahead and back are free.
                if let Some([_, lean]) = step {
                    if i32::from(lean).abs() > i32::from(merged.ly).abs() {
                        merged.ly = lean;
                    }
                }
            }
            // (0.5.130) A hand on the middle of the wheel: the game's horn is the left stick's click
            // (also without `stick_drive`).
            if !on_foot && !menu_now && !paused && !flying && crate::fist::horn() {
                merged.buttons |= crate::padmap::LEFT_THUMB;
            }
            // (0.5.23) Fists (the mod's `GAME_FISTS`, fist.rs): the controllers' triggers are the
            // fists; a real pad's stay its own. (0.5.24) A punch is X for the game.
            if !driving && !menu_now && !paused && !chute && crate::fist::wanted() {
                let (lt, rt) = crate::fist::game_triggers(s.pad.lt, s.pad.rt);
                merged.lt = real.lt.max(lt);
                merged.rt = real.rt.max(rt);
                if crate::fist::punching() {
                    merged.buttons |= crate::padmap::X;
                }
                // (0.5.40) Bare hands: the left trigger (the one in front) and the right grip take
                // hold of someone, the game's RT there.
                // RT comes a moment after LT is let go: with LT down first the game draws a gun.
                // (Not with a knife or a bat in the hand, 0.5.111.)
                if s.pad.lt > 128
                    && !crate::fist::blade()
                    && s.pad.rt < 64
                    && s.pad.buttons & crate::padmap::RIGHT_SHOULDER != 0
                {
                    let since = *s.hold_since.get_or_insert_with(Instant::now);
                    merged.lt = real.lt;
                    if since.elapsed() >= HOLD_AFTER {
                        merged.rt = u8::MAX;
                    }
                } else {
                    s.hold_since = None;
                }
            }
            if driving != s.driving {
                s.driving = driving;
                log!(
                    "pad: {}",
                    if driving {
                        "in a vehicle: the left stick drives (ahead gas, back brake), left grip = the gun (the mod) or, at the wheel, the wheel, left trigger = RB (shoot), right trigger = A (handbrake)"
                    } else {
                        "out of the vehicle: the triggers and grips are as on foot again"
                    }
                );
            }
        }
        // (0.5.151) The laser on the game's menu: the right trigger is A there (laser.rs).
        if s.active && laser.0 {
            merged.buttons |= crate::padmap::A;
        }
        // The mod's settings menu is open: the controllers move in the menu, not the player.
        let menu = menu_now;
        if menu != s.menu_rest {
            s.menu_rest = menu;
            log!(
                "pad: {}",
                if menu {
                    "the mod's menu is open: the game gets the pad at rest"
                } else {
                    "the mod's menu closed: the pad goes to the game again"
                }
            );
        }
        if menu {
            merged = Pad::default();
        }
        // Real steps in the room (mod 0.9.107): the mod's push on the left stick while the
        // player's own left stick (controllers' and a real pad's) is at rest.
        const REST: i32 = 32767 * 15 / 100;
        let at_rest = |x: i16, y: i16| i32::from(x).abs() < REST && i32::from(y).abs() < REST;
        if let Some([sx, sy]) =
            step.filter(|_| !menu && !s.driving && at_rest(merged.lx, merged.ly))
        {
            if !s.stepped {
                s.stepped = true;
                log!("pad: the mod walks the player for the real steps in the room (left stick pushed by the mod while the player's is at rest)");
            }
            merged.lx = sx;
            merged.ly = sy;
        }
        AIMING.store(on_foot && !menu && merged.lt > 128, Ordering::Relaxed);
        if strafe && !menu {
            merged.lt = u8::MAX;
        }
        // The snap turn only takes the controllers' stick: a real pad alone stays as it is.
        if let Some(rx) = turn_rx.filter(|_| s.active && !menu && !phone) {
            if !s.snapped {
                s.snapped = true;
                log!("pad: the right stick turns the view in steps (the mod's snap turn): the game sees the mod's push sideways");
            }
            merged.rx = rx;
        }
        if s.last != Some(merged) {
            s.last = Some(merged);
            s.packet = s.packet.wrapping_add(1);
        }
        *state = State {
            packet: s.packet,
            pad: to_gamepad(&merged),
        };
        out = ERROR_SUCCESS;
    });
    out
}

unsafe extern "system" fn hook_set_state(slot: u32, vibration: *const Vibration) -> u32 {
    let orig = ORIG_SET.load(Ordering::SeqCst);
    if slot == 0 && !vibration.is_null() {
        let v = *vibration;
        RUMBLE.store(
            u32::from(v.low) << 16 | u32::from(v.high),
            Ordering::Relaxed,
        );
    }
    let r = if orig == 0 {
        1167
    } else {
        let orig: SetState = std::mem::transmute(orig);
        orig(slot, vibration)
    };
    // Without a real pad the rumble still went somewhere: the controllers.
    if slot == 0 && r != ERROR_SUCCESS && shared().active {
        return ERROR_SUCCESS;
    }
    r
}
