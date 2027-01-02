//! From the two Touch controllers to an Xbox pad (no Windows, no OpenXR here: plain numbers).
//!
//! The Touch pair has every analog control of an Xbox pad but fewer buttons: no direction pad
//! and one menu button instead of two. The layout:
//!
//! | Xbox pad            | Touch                                                    |
//! |---------------------|----------------------------------------------------------|
//! | left / right stick  | left / right stick                                       |
//! | LT / RT             | left / right trigger                                     |
//! | LB / RB             | left / right grip                                        |
//! | A B / X Y           | A B (right hand) / X Y (left hand)                       |
//! | L3                  | press the left stick                                     |
//! | R3                  | press the right stick briefly and let go                 |
//! | Start (Menu)        | the left hand's menu button                              |
//! | direction pad       | press the right stick and tilt it                        |
//! | LB / RB for sure    | hold the right stick pressed and press that grip         |
//!
//! With the easy layout ([`Easy`], 0.5.155, `easy_controls`) what is used most needs no press and
//! tilt at once, and the rest goes on as above:
//!
//! | Xbox pad            | Touch                                                    |
//! |---------------------|----------------------------------------------------------|
//! | direction pad up    | push the right stick straight up, not pressed, and let it go; |
//! |                     | pushed for half a second, up held on                     |
//! | direction pad down  | press the right stick; held on, down held on             |
//! | R3                  | press the right stick while aiming (left trigger)        |
//! | L3+R3 / RB          | B, when it is let go / held on (pad.rs, on foot)         |
//! | direction pad left  | in a vehicle: press the right stick and tilt it left for a moment; |
//! | held on             | it stays held with the stick let go (the radio's menu)   |
//!
//! (The menu button held on is not ours to use: Virtual Desktop opens its own menu with that.)
//!
//! The pad's Back (View) has no button here: it opens the game's map, which (0.5.155) opens only
//! from the pause menu.
//!
//! B also sets [`Pad::focus`]: on foot pad.rs makes it the game's L3+R3 (bullet time) instead of
//! B (crouch, which in VR is the body's own). B with the right stick held is nothing (0.5.40).
//!
//! The right stick's press is the "shift" of this layout: while it is held its own tilt is the
//! direction pad (0.5.40; it does not turn the view, and the left stick goes on walking or
//! driving), a grip pressed then is LB or RB whatever pad.rs keeps for the mod ([`Pad::chord`]),
//! and only a short press with nothing else is passed on as R3, when it is let go. While that LB
//! (the weapon wheel) is held the right stick is the stick again: it picks in the wheel.

pub const DPAD_UP: u16 = 0x0001;
pub const DPAD_DOWN: u16 = 0x0002;
pub const DPAD_LEFT: u16 = 0x0004;
pub const DPAD_RIGHT: u16 = 0x0008;
pub const START: u16 = 0x0010;
pub const LEFT_THUMB: u16 = 0x0040;
pub const RIGHT_THUMB: u16 = 0x0080;
pub const LEFT_SHOULDER: u16 = 0x0100;
pub const RIGHT_SHOULDER: u16 = 0x0200;
pub const A: u16 = 0x1000;
pub const B: u16 = 0x2000;
pub const X: u16 = 0x4000;
pub const Y: u16 = 0x8000;

/// A grip counts as pressed from here, and as let go below [`GRIP_OFF`].
const GRIP_ON: f32 = 0.6;
const GRIP_OFF: f32 = 0.4;
/// The left stick counts as a direction of the direction pad from here (and no longer below
/// [`DPAD_OFF`]), while the shift is held.
const DPAD_ON: f32 = 0.55;
const DPAD_OFF: f32 = 0.35;
/// A press of the right stick shorter than this, with nothing else, is an R3 press.
const TAP_MS: u64 = 400;
/// How long that R3 press lasts for the game.
const PULSE_MS: u64 = 150;
/// (0.5.162) L3 is up for at least this long before L3+R3 (three pictures of the game).
const L3_GAP_MS: u64 = 100;

/// (0.5.155) A press of the right stick this long, not tilted, is the direction pad's down held.
const MARKS_MS: u64 = 300;
/// Once it is, only a tilt past this is another direction (the thumb pressing hard leans).
const MARKS_OUT: f32 = 0.85;
/// The right stick pushed this far up (0 to 1) ...
const PUSH: f32 = 0.75;
/// ... with no more than this much to a side for each unit up (as lookback.rs in the mod) ...
const ASKEW: f32 = 0.5;
/// ... and let go nearer the middle than this.
const LET_GO: f32 = 0.45;
/// (0.5.156) Pushed for longer than this it is up held on; let go of sooner, a short press of up.
/// The game takes up for held from about 250 ms on, which an easy push of the thumb passes.
const UP_HOLD_MS: u64 = 500;
/// (0.5.156) The menu button pressed with the radar or the markers held: the game does not hear it
/// while down is held, so down is let go of first and the button comes this much later.
const MENU_WAIT_MS: u64 = 150;
/// Both ways nearer the middle than this: the next push counts.
const REARM: f32 = 0.30;

/// (0.5.164) In a vehicle, left held for this long on the direction pad has opened the radio's menu (a
/// shorter one is the turn signal): left stays held with the stick let go ...
const RADIO_MS: u64 = 300;
/// ... until this long after the last thing done in it.
const RADIO_IDLE_MS: u64 = 5000;

/// What the easy layout may take now (pad.rs `easy`). All off: the layout of before.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Easy {
    /// The player is in the world, with nothing that has the buttons for itself: the right stick's
    /// press is the radar and the markers.
    pub press: bool,
    /// And the right stick does not drive: pushed up it is the phone.
    pub up: bool,
    /// The player is on foot: with a trigger pulled a gun is being used.
    pub foot: bool,
    /// The left stick drives: the triggers are the gun and the handbrake.
    pub drives: bool,
    /// A hand holds the steering wheel: the grips are for that.
    pub steers: bool,
    /// The game's menu or map is open: what was held stops.
    pub paused: bool,
}

/// What [`TapHold`] tells of a button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    Nothing,
    /// It was pressed for a moment and has just been let go.
    Tapped,
    /// It has just been held long enough; and it still is.
    HeldNow,
    Held,
}

/// A button that is one thing when pressed for a moment (told as it is let go) and another held on.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum TapHold {
    #[default]
    Up,
    Down(u64),
    Held,
    /// Down, but it was something else's: nothing until it is let go.
    Spent,
}

impl TapHold {
    /// One look: `down`, the button; `usable`, it is this one's now.
    pub fn step(&mut self, down: bool, usable: bool, now_ms: u64, hold_ms: u64) -> Press {
        let (next, told) = match *self {
            Self::Down(_) if !down && usable => (Self::Up, Press::Tapped),
            _ if !down => (Self::Up, Press::Nothing),
            _ if !usable => (Self::Spent, Press::Nothing),
            Self::Up => (Self::Down(now_ms), Press::Nothing),
            Self::Down(since) if now_ms.saturating_sub(since) >= hold_ms => {
                (Self::Held, Press::HeldNow)
            }
            Self::Held => (Self::Held, Press::Held),
            same => (same, Press::Nothing),
        };
        *self = next;
        told
    }
}

/// What the two controllers say at one moment. Sticks: x to the right, y forward, -1 to 1.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Touch {
    pub left_stick: [f32; 2],
    pub right_stick: [f32; 2],
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_grip: f32,
    pub right_grip: f32,
    pub a: bool,
    pub b: bool,
    pub x: bool,
    pub y: bool,
    pub menu: bool,
    pub left_click: bool,
    pub right_click: bool,
    /// The left hand is free (pad.rs): its grip held on opens the weapon wheel.
    pub left_free: bool,
    /// That hand is, or was a moment ago, at the belt a magazine is taken from.
    pub at_belt: bool,
    /// Something the game's LB, tapped, picks up lies near (pad.rs).
    pub pickup: bool,
    /// What the easy layout may take now (pad.rs).
    pub easy: Easy,
    /// Per hand (left, right) the VRH1 buttons' bits (see shm.rs `BTN_*`): pressed and touched.
    pub buttons: [u32; 2],
}

/// An Xbox pad as XInput gives it.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Pad {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    /// The controllers' B pressed without the shift (the right stick held): bullet time on
    /// foot (pad.rs). Not an XInput button: never reaches the game as it is.
    pub focus: bool,
    /// (0.5.155) B is held with the shift, or the controllers say nothing for now: what it was pressed
    /// for is over, and letting go of it is no tap.
    pub b_over: bool,
    /// LB / RB pressed as a grip with the right stick held: the game's, never the mod's.
    pub chord: u16,
    /// (0.5.179) That LB is a tap to pick something up, not the weapon wheel.
    pub pick_up: bool,
    /// (0.5.164) The radio's menu is held open: the right stick and the grips are its.
    pub radio: bool,
}

/// In a vehicle (pad.rs, `stick_drive`): the pad the game gets from `merged` (both pads, after
/// the grips the game must not see were taken out), where the controllers' own part `quest`
/// drives with the left stick and the left hand holds the gun. A real pad's (`real`) own
/// buttons, triggers and stick are left as they are.
///
/// `wheel` (0.5.41, wheel.rs): the push of the steering wheel held by hand. The stick is the pedals
/// then, and steers only by what it is pushed more to a side than ahead or back, when that is
/// further than the wheel is turned.
pub fn drive(merged: Pad, quest: Pad, real: Pad, wheel: Option<i16>) -> Pad {
    let mut out = merged;
    // The left stick's ahead and back are the pedals; the stick itself only steers.
    let pedal = |v: i32| -> u8 { ((v * 255) / 32767).clamp(0, 255) as u8 };
    // With the gun in the left hand (its grip held) the right stick, the wheel hand's, drives too
    // (the one pushed further), so the thumb does not move the aim; it does not turn the view then.
    // (0.5.164) Not when that grip is the game's LB, nor in the radio's menu: the stick picks there.
    let gun = quest.buttons & LEFT_SHOULDER & !quest.chord != 0 && !quest.radio;
    let (lx, ly) = if gun {
        (out.rx, out.ry) = (real.rx, real.ry);
        further((quest.lx, quest.ly), (quest.rx, quest.ry))
    } else {
        (quest.lx, quest.ly)
    };
    let y = i32::from(ly);
    let lx = match wheel {
        Some(push) => {
            let x = i32::from(lx);
            let past = (x.abs() - y.abs()).max(0);
            if past > i32::from(push).abs() {
                (past * x.signum()) as i16
            } else {
                push
            }
        }
        None => lx,
    };
    out.rt = real.rt.max(pedal(y));
    out.lt = real.lt.max(pedal(-y));
    out.ly = real.ly;
    out.lx = if i32::from(lx).abs() >= i32::from(real.lx).abs() {
        lx
    } else {
        real.lx
    };
    // The grips and the triggers of the controllers.
    // (0.5.29) The game holds the gun in the left hand (the window's), so that controller shoots
    // and the right one, at the wheel, has the handbrake (A; it was RB before, which shoots).
    // The left grip is the mod's (it takes the gun in the hand, holster.rs): LB, the game's aim,
    // keeps the game from shooting while it is held.
    let fire = quest.lt > 128;
    let handbrake = quest.rt > 128;
    let shoulders = LEFT_SHOULDER | RIGHT_SHOULDER;
    out.buttons = (out.buttons & !shoulders) | (real.buttons & shoulders);
    if fire {
        out.buttons |= RIGHT_SHOULDER;
    }
    if handbrake {
        out.buttons |= A;
    }
    out
}

/// (0.5.63) The controllers' pad while the left grip is the steering wheel's (wheel.rs): that hand
/// holds no gun, and its trigger does not shoot.
pub fn no_gun(mut quest: Pad) -> Pad {
    quest.buttons &= !LEFT_SHOULDER;
    quest.lt = 0;
    quest
}

/// With the phone out: the direction pad's bit for a stick (only the way it is pushed most);
/// `held` is the bit it gave last (its hysteresis).
pub fn stick_dpad(x: i16, y: i16, held: u16) -> u16 {
    let (ax, ay) = (i32::from(x).abs(), i32::from(y).abs());
    let bit = match (ax > ay, x > 0, y > 0) {
        (true, true, _) => DPAD_RIGHT,
        (true, false, _) => DPAD_LEFT,
        (false, _, true) => DPAD_UP,
        (false, _, false) => DPAD_DOWN,
    };
    let need = if held == bit { DPAD_OFF } else { DPAD_ON };
    if ax.max(ay) as f32 >= need * 32767.0 {
        bit
    } else {
        0
    }
}

/// Of two sticks, the one pushed further.
fn further(a: (i16, i16), b: (i16, i16)) -> (i16, i16) {
    let m = |s: (i16, i16)| i64::from(s.0).pow(2) + i64::from(s.1).pow(2);
    if m(b) > m(a) {
        b
    } else {
        a
    }
}

impl Pad {
    /// Both pads at once: every button of either, the deeper trigger, the stick pushed further.
    pub fn merged(self, other: Pad) -> Pad {
        let (lx, ly) = further((self.lx, self.ly), (other.lx, other.ly));
        let (rx, ry) = further((self.rx, self.ry), (other.rx, other.ry));
        Pad {
            buttons: self.buttons | other.buttons,
            lt: self.lt.max(other.lt),
            rt: self.rt.max(other.rt),
            lx,
            ly,
            rx,
            ry,
            focus: self.focus || other.focus,
            b_over: self.b_over || other.b_over,
            chord: self.chord | other.chord,
            pick_up: self.pick_up || other.pick_up,
            radio: self.radio || other.radio,
        }
    }
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn trigger(v: f32) -> u8 {
    (unit(v).max(0.0) * 255.0).round() as u8
}

/// A stick as XInput counts it, with a round dead zone of `dead` taken out of the middle (what
/// is left is stretched over the whole range, so there is no jump at its edge).
fn stick(v: [f32; 2], dead: f32) -> (i16, i16) {
    let (x, y) = (unit(v[0]), unit(v[1]));
    let len = (x * x + y * y).sqrt();
    let dead = dead.clamp(0.0, 0.9);
    if len <= dead || len <= f32::EPSILON {
        return (0, 0);
    }
    let scale = ((len - dead) / (1.0 - dead)).min(1.0) / len;
    let to = |v: f32| (v * scale * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
    (to(x), to(y))
}

/// An angle (radians) wrapped to [-pi, pi].
pub fn wrap_angle(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut d = a % tau;
    if d > std::f32::consts::PI {
        d -= tau;
    } else if d < -std::f32::consts::PI {
        d += tau;
    }
    d
}

/// The turn from the head's heading to the hand's (radians, positive to the left seen from
/// above, as OpenXR turns about +Y), wrapped to [-pi, pi].
pub fn hand_turn(hand_yaw: f32, head_yaw: f32) -> f32 {
    wrap_angle(hand_yaw - head_yaw)
}

/// A stick (x to the right, y forward) turned by `d` (positive: to the left): pushed forward with
/// the hand turned 90 degrees to the left of the head, it points to the left.
pub fn turn_stick(x: i16, y: i16, d: f32) -> (i16, i16) {
    if !d.is_finite() {
        return (x, y);
    }
    let (s, c) = d.sin_cos();
    let (fx, fy) = (f32::from(x), f32::from(y));
    let to = |v: f32| v.round().clamp(-32767.0, 32767.0) as i16;
    (to(fx * c - fy * s), to(fx * s + fy * c))
}

/// The left grip held this long by a free hand opens the weapon wheel.
const WHEEL_MS: u64 = 250;
/// And this long at the belt with a gun in the other hand: it may be closing on a magazine.
const WHEEL_BELT_MS: u64 = 800;

/// The game's markers and its weapon wheel blur the picture, and for a moment after they were let go
/// too (seen: up to 450 ms).
const BLUR_FADE_MS: u64 = 600;

/// What is remembered from one moment to the next.
#[derive(Default)]
pub struct Mapper {
    lb: bool,
    rb: bool,
    /// Per grip (left, right): it was pressed with the right stick held, and still is.
    taken: [bool; 2],
    /// Since when the left grip is closed by a hand that was free all the time (milliseconds).
    held_since: Option<u64>,
    /// (0.5.179) That hand opened again before the wheel, next to something to pick up: LB until then.
    pick_up_until: u64,
    /// The direction the right stick gives while pressed.
    dpad: u16,
    /// The right stick gave a direction and has not come back to the middle yet: it turns nothing.
    away: bool,
    /// The right stick is not the view's now.
    stick_taken: bool,
    /// Since when the right stick is pressed (milliseconds).
    shift_since: Option<u64>,
    /// Something else was done while it was pressed: letting go is then no R3 press.
    chord: bool,
    /// (0.5.82) The right trigger was pulled with down held on the direction pad: it is R3 there
    /// ("Set destination" at the marker looked at), and no trigger until it is let go.
    pick: bool,
    rt_was: bool,
    /// The R3 press of a short press lasts until then.
    pulse_until: u64,
    /// (0.5.99) The game's markers or its wheel were asked for: its picture may be blurred until then.
    blur_until: u64,
    /// (0.5.155) The press of the right stick is the radar's (the easy layout), not R3.
    radar: bool,
    /// It was held on with no tilt: down held.
    marks: bool,
    /// The short press of it: down until then.
    radar_until: u64,
    radar_now: bool,
    /// The right stick came from its middle: a push up counts; since when it is pushed up; the
    /// short press of up lasts until then.
    up_armed: bool,
    up_since: Option<u64>,
    up_until: u64,
    /// (0.5.156) The menu button was pressed with down held: the direction pad rests until the right
    /// stick is let go of, and the game gets the button from .. to (and for as long as it is held).
    hush: bool,
    menu_was: bool,
    menu_late: Option<(u64, u64)>,
    /// (0.5.161) Since when both sticks are pressed with nothing else; the L3+R3 that gives lasts
    /// until then.
    both_since: Option<u64>,
    both_until: u64,
    /// (0.5.162) Since when the left stick's own L3 is kept back: the two were down together, and the
    /// game hears L3+R3 only when both are new. Until the left one is let go of.
    l3_kept: Option<u64>,
    both_from: u64,
    /// (0.5.164) Since when left is held in a vehicle, and once that opened the radio's menu, when
    /// something was last done in it.
    left_since: Option<u64>,
    radio: Option<u64>,
    radio_was: bool,
    /// Per grip: it was pressed in the radio's menu (LB, RB there), and still is. Once the menu is
    /// closed it is nothing until it is let go.
    radio_grips: [bool; 2],
    click_was: bool,
    trigger_was: bool,
}

impl Mapper {
    /// A tap of the left grip is LB for the game now.
    pub fn picks_up(&self, now_ms: u64) -> bool {
        now_ms < self.pick_up_until
    }

    /// The pad for what the controllers say at `now_ms` (any clock that only goes forward).
    pub fn map(&mut self, t: &Touch, now_ms: u64, dead_zone: f32) -> Pad {
        let mut buttons = 0u16;
        let mut set = |on: bool, bit: u16| {
            if on {
                buttons |= bit;
            }
        };
        set(t.a, A);
        // (0.5.164) The radio's menu is used with the thumb off the stick, or still on it.
        let radio = self.radio_held(t, now_ms);
        set(t.b && (!t.right_click || radio), B);
        set(t.x, X);
        set(t.y, Y);
        set(t.left_click, LEFT_THUMB);
        // (0.5.156) With down held the game does not hear the menu button: down goes first.
        let menu_new = t.menu && !self.menu_was;
        self.menu_was = t.menu;
        let radio_left = menu_new && self.radio.take().is_some();
        let radio = radio && !radio_left;
        if radio_left || menu_new && t.right_click && self.dpad == DPAD_DOWN {
            self.hush = true;
            let from = now_ms + MENU_WAIT_MS;
            self.menu_late = Some((from, from + PULSE_MS));
        }
        self.hush &= t.right_click;
        let start = match self.menu_late {
            Some((from, _)) if now_ms < from => false,
            Some((_, to)) if t.menu || now_ms < to => true,
            _ => {
                self.menu_late = None;
                t.menu
            }
        };
        set(start, START);

        let was = [self.lb, self.rb];
        let had_wheel = self.taken[0];
        self.lb = unit(t.left_grip) >= if self.lb { GRIP_OFF } else { GRIP_ON };
        self.rb = unit(t.right_grip) >= if self.rb { GRIP_OFF } else { GRIP_ON };
        for (k, down) in [self.lb, self.rb].into_iter().enumerate() {
            let new = down && !was[k];
            self.taken[k] = down && (self.taken[k] || new && t.right_click && !radio);
            let station = new && radio && !t.easy.steers;
            self.radio_grips[k] = down && (self.radio_grips[k] || station);
            if station {
                self.radio = Some(now_ms);
            }
        }
        // (0.5.48) The left grip held on with a free hand: the weapon wheel, as LB on a pad.
        // (0.5.179) And let go before that, next to something to pick up: a tap of LB.
        let short = |since| now_ms.saturating_sub(since) < WHEEL_MS;
        let opened = !self.lb && t.left_free && t.pickup && self.held_since.is_some_and(short);
        if opened {
            self.pick_up_until = now_ms + PULSE_MS;
        }
        let pick_up = self.picks_up(now_ms);
        self.held_since = match self.held_since {
            _ if !self.lb || !t.left_free || self.taken[0] || self.radio_grips[0] => None,
            None if !was[0] => Some(now_ms),
            since => since,
        };
        if self.held_since.is_some_and(|since| {
            now_ms.saturating_sub(since) >= if t.at_belt { WHEEL_BELT_MS } else { WHEEL_MS }
        }) {
            (self.taken[0], self.held_since) = (true, None);
        }
        let mut chorded = self.taken != [false; 2];
        set(
            self.lb && (radio || !self.radio_grips[0]) || pick_up,
            LEFT_SHOULDER,
        );
        set(self.rb && (radio || !self.radio_grips[1]), RIGHT_SHOULDER);

        let (lx, ly) = stick(t.left_stick, dead_zone);
        let (mut rx, mut ry) = stick(t.right_stick, dead_zone);
        let (tilt_x, tilt_y) = stick(t.right_stick, 0.0);
        // (0.5.160) With down held the grips go through the game's markers (LB, RB): no weapon wheel.
        let wheel = self.taken[0] && !(t.right_click && self.dpad == DPAD_DOWN);

        if t.right_click {
            if self.shift_since.is_none() {
                // While aiming, the press is the game's R3 (zoom).
                let aims = t.easy.foot && unit(t.left_trigger) >= GRIP_ON;
                self.radar = t.easy.press && !aims;
            }
            let since = *self.shift_since.get_or_insert(now_ms);
            // (Both sticks pressed are the mod's menu.)
            chorded |= t.menu || t.b || self.radar && t.left_click;
            let tilt = if wheel || self.hush {
                0
            } else if radio {
                DPAD_LEFT
            } else {
                stick_dpad(tilt_x, tilt_y, if self.marks { 0 } else { self.dpad })
            };
            let far =
                i32::from(tilt_x).abs().max(i32::from(tilt_y).abs()) as f32 >= MARKS_OUT * 32767.0;
            self.marks = !t.easy.paused
                && !self.hush
                && if self.marks {
                    !far || tilt == DPAD_DOWN
                } else {
                    self.radar
                        && self.taken == [false; 2]
                        && tilt == 0
                        && !chorded
                        && !self.chord
                        && now_ms.saturating_sub(since) >= MARKS_MS
                };
            self.dpad = if self.marks { DPAD_DOWN } else { tilt };
            self.away |= self.dpad != 0;
            chorded |= self.dpad != 0;
            self.chord |= chorded;
            buttons |= self.dpad;
        } else {
            if let Some(since) = self.shift_since.take() {
                if !self.chord && now_ms.saturating_sub(since) < TAP_MS {
                    if self.radar {
                        self.radar_until = now_ms + PULSE_MS;
                    } else {
                        self.pulse_until = now_ms + PULSE_MS;
                    }
                }
            }
            self.chord = false;
            self.marks = false;
            self.dpad = 0;
        }
        if radio {
            buttons |= DPAD_LEFT;
        }
        self.radar_now = now_ms < self.radar_until;
        if self.radar_now {
            buttons |= DPAD_DOWN;
        }
        if self.push_up(t, wheel || had_wheel || radio, now_ms) {
            buttons |= DPAD_UP;
        }
        let middle =
            i32::from(tilt_x).abs().max(i32::from(tilt_y).abs()) as f32 <= DPAD_OFF * 32767.0;
        // The stick that picked in the wheel turns nothing until it is back in the middle.
        self.away |= had_wheel && !wheel || self.radio_was && !radio;
        self.radio_was = radio;
        self.away &= !middle || t.right_click;
        let busy = !wheel && (t.right_click || self.away);
        if busy {
            (rx, ry) = (0, 0);
        }
        self.stick_taken = busy || radio;
        if radio && (t.right_click || !middle || t.a || t.b || t.x || t.y) {
            self.radio = Some(now_ms);
        }
        if now_ms < self.pulse_until {
            buttons |= RIGHT_THUMB;
        }
        let both = self.both_pressed(t, now_ms);
        if self.l3_kept.is_some() {
            buttons &= !LEFT_THUMB;
        }
        if both {
            buttons |= LEFT_THUMB | RIGHT_THUMB;
        }
        let pulled = unit(t.right_trigger) >= if self.rt_was { GRIP_OFF } else { GRIP_ON };
        self.pick = pulled && (self.pick || !self.rt_was && self.dpad == DPAD_DOWN);
        self.rt_was = pulled;
        if self.pick && self.dpad == DPAD_DOWN {
            buttons |= RIGHT_THUMB;
        }
        if self.map_held() || self.taken[0] {
            self.blur_until = now_ms + BLUR_FADE_MS;
        }

        Pad {
            buttons,
            lt: trigger(t.left_trigger),
            rt: if self.pick {
                0
            } else {
                trigger(t.right_trigger)
            },
            lx,
            ly,
            rx,
            ry,
            focus: t.b && !t.right_click,
            b_over: t.b && t.right_click,
            chord: if self.taken[0] || radio && self.radio_grips[0] || pick_up {
                LEFT_SHOULDER
            } else {
                0
            } | if self.taken[1] || radio && self.radio_grips[1] {
                RIGHT_SHOULDER
            } else {
                0
            },
            pick_up,
            radio,
        }
    }

    /// (0.5.164) Left stays held for the radio's menu. Before, it was held only with the right stick
    /// pressed in and tilted: that thumb could not reach A and B, and the stick picked no station.
    /// Over with another press of the stick, a trigger (where they are the gun and the handbrake),
    /// out of the vehicle or in a menu, or when nothing is done for [`RADIO_IDLE_MS`].
    fn radio_held(&mut self, t: &Touch, now_ms: u64) -> bool {
        let pulled = t.left_trigger.max(t.right_trigger) >= GRIP_ON;
        let pull = pulled && !self.trigger_was;
        let click = t.right_click && !self.click_was;
        (self.trigger_was, self.click_was) = (pulled, t.right_click);
        // What closes it is that alone: no radar, and no direction until the stick is let go of.
        if self.radio.is_some() && (click || pull && t.easy.drives) {
            (self.radio, self.left_since) = (None, None);
            (self.chord, self.hush, self.dpad) = (true, true, 0);
        }
        let here = t.easy.press && !t.easy.foot;
        self.left_since = (here && t.right_click && self.dpad == DPAD_LEFT)
            .then(|| self.left_since.unwrap_or(now_ms));
        self.radio = match self.radio {
            _ if !here => None,
            Some(last) if now_ms.saturating_sub(last) >= RADIO_IDLE_MS => None,
            None if self
                .left_since
                .is_some_and(|since| now_ms.saturating_sub(since) >= RADIO_MS) =>
            {
                Some(now_ms)
            }
            same => same,
        };
        self.radio.is_some()
    }

    /// (0.5.155) The right stick pushed straight up from its middle, not pressed: the direction pad's
    /// up. (0.5.156) As it is let go, a short press; pushed on for [`UP_HOLD_MS`], up held until it is
    /// let go. It turns nothing then, until it is back in the middle.
    fn push_up(&mut self, t: &Touch, wheel: bool, now_ms: u64) -> bool {
        let [x, y] = t.right_stick;
        // With a trigger pulled on foot the thumb is busy with a fight.
        let fights = t.easy.foot && t.left_trigger.max(t.right_trigger) >= GRIP_ON;
        let free = t.easy.up && !fights && !self.radar_now;
        if t.right_click || wheel {
            (self.up_armed, self.up_since) = (false, None);
        } else if t.easy.paused {
            (self.up_armed, self.up_since, self.up_until) = (false, None, 0);
        } else if let Some(since) = self.up_since {
            if y < LET_GO {
                self.up_since = None;
                // (A controller that is lost lets everything go too: no more than a phone.)
                if now_ms.saturating_sub(since) < UP_HOLD_MS {
                    self.up_until = now_ms + PULSE_MS;
                }
            }
        } else if !free {
            self.up_armed = false;
        } else if self.up_armed && y >= PUSH && x.abs() <= ASKEW * y {
            (self.up_armed, self.up_since) = (false, Some(now_ms));
        } else if x.abs() < REARM && y.abs() < REARM {
            self.up_armed = true;
        } else if x.abs() >= LET_GO && x.abs() > y.abs() {
            // Gone to a side first: a turn, wherever it goes from there.
            self.up_armed = false;
        }
        self.away |= self.up_since.is_some();
        now_ms < self.up_until
            || self
                .up_since
                .is_some_and(|since| now_ms.saturating_sub(since) >= UP_HOLD_MS)
    }

    /// (0.5.161) Both sticks pressed for a moment and let go: the game's L3+R3 (bullet time), which
    /// is what its own prompts show. The easy layout has the right stick's press for the radar, so
    /// the game got only L3. Held on, they are the mod's menu (from half a second).
    fn both_pressed(&mut self, t: &Touch, now_ms: u64) -> bool {
        let alone = t.easy.press
            && self.dpad == 0
            && self.taken == [false; 2]
            && !self.hush
            && !t.menu
            && !t.b;
        let down = t.left_click && t.right_click;
        let kept = self.l3_kept;
        self.l3_kept = match kept {
            _ if !t.left_click || !t.easy.press => None,
            None if down => Some(now_ms),
            since => since,
        };
        match self.both_since {
            None if down && alone => self.both_since = Some(now_ms),
            // Something else came with them: over until one is let go of (never a tap by then).
            Some(_) if down && !alone => self.both_since = Some(0),
            Some(since) if !down => {
                self.both_since = None;
                if alone && since != 0 && now_ms.saturating_sub(since) < TAP_MS {
                    self.both_from = now_ms.max(kept.unwrap_or(0) + L3_GAP_MS);
                    self.both_until = self.both_from + PULSE_MS;
                }
            }
            _ => {}
        }
        t.easy.press && (self.both_from..self.both_until).contains(&now_ms)
    }

    /// Per hand (left, right): its grip is LB or RB for the game now, not a hand that closes.
    pub fn grips_taken(&self) -> [bool; 2] {
        [0, 1].map(|k| self.taken[k] || self.radio_grips[k])
    }

    /// The left grip is LB held for the weapon wheel (and not the radio's stations).
    pub fn wheel_held(&self) -> bool {
        self.taken[0]
    }

    /// The right stick is the direction pad (or on its way back): it does not turn the view.
    pub fn stick_taken(&self) -> bool {
        self.stick_taken
    }

    /// (0.5.82) Down is held on the direction pad: the radar, or held on, the markers in the world.
    pub fn map_held(&self) -> bool {
        self.dpad == DPAD_DOWN || self.radar_now
    }

    /// (0.5.99) The markers are in the world (or, 0.5.101, the weapon wheel is open), or were a moment
    /// ago: the game blurs what it draws behind them, the gun past its own edge too.
    pub fn scene_blurs(&self, now_ms: u64) -> bool {
        now_ms < self.blur_until
    }
}

/// (0.5.40) The game's menu is open: the grips are LB and RB (its tabs), but not one that was
/// already closed as it opened (a gun held). `held` remembers those; what to keep back.
pub fn menu_grips(held: &mut Option<u16>, paused: bool, buttons: u16) -> u16 {
    let grips = buttons & (LEFT_SHOULDER | RIGHT_SHOULDER);
    if !paused {
        *held = None;
        return 0;
    }
    let left = held.unwrap_or(grips) & grips;
    *held = Some(left);
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEAD: f32 = 0.1;

    #[test]
    fn plain_controls_map_one_to_one() {
        let mut m = Mapper::default();
        let t = Touch {
            left_stick: [0.0, 1.0],
            right_stick: [-1.0, 0.0],
            left_trigger: 1.0,
            right_trigger: 0.5,
            a: true,
            y: true,
            menu: true,
            left_click: true,
            ..Touch::default()
        };
        let p = m.map(&t, 0, DEAD);
        assert_eq!(p.buttons, A | Y | START | LEFT_THUMB);
        assert_eq!((p.lx, p.ly), (0, 32767));
        assert_eq!((p.rx, p.ry), (-32767, 0));
        assert_eq!((p.lt, p.rt), (255, 128));
    }

    #[test]
    fn the_phones_stick_is_one_direction_at_a_time() {
        assert_eq!(stick_dpad(0, 0, 0), 0);
        assert_eq!(stick_dpad(32767, 9000, 0), DPAD_RIGHT);
        assert_eq!(stick_dpad(-32767, 9000, 0), DPAD_LEFT);
        assert_eq!(stick_dpad(20000, 32767, 0), DPAD_UP);
        assert_eq!(stick_dpad(0, i16::MIN, 0), DPAD_DOWN);
        // It takes a clear push, and holds a little below it.
        let between = ((DPAD_ON + DPAD_OFF) * 0.5 * 32767.0) as i16;
        assert_eq!(stick_dpad(0, between, 0), 0);
        assert_eq!(stick_dpad(0, between, DPAD_UP), DPAD_UP);
    }

    #[test]
    fn dead_zone_and_bad_numbers() {
        assert_eq!(stick([0.05, -0.05], DEAD), (0, 0));
        assert_eq!(stick([f32::NAN, 0.0], DEAD), (0, 0));
        assert_eq!(stick([2.0, 0.0], DEAD), (32767, 0));
        // Just past the dead zone: small, no jump.
        let (x, _) = stick([0.11, 0.0], DEAD);
        assert!(x > 0 && x < 1000, "{x}");
        // A diagonal pushed to the corner does not overflow.
        let (x, y) = stick([1.0, 1.0], DEAD);
        assert!(x > 20000 && y > 20000, "{x} {y}");
        assert_eq!(trigger(f32::NAN), 0);
        assert_eq!(trigger(-1.0), 0);
    }

    #[test]
    fn grips_have_hysteresis() {
        let mut m = Mapper::default();
        let grip = |m: &mut Mapper, v: f32| {
            m.map(
                &Touch {
                    left_grip: v,
                    ..Touch::default()
                },
                0,
                DEAD,
            )
            .buttons
                & LEFT_SHOULDER
                != 0
        };
        assert!(!grip(&mut m, 0.5));
        assert!(grip(&mut m, 0.7));
        assert!(grip(&mut m, 0.5));
        assert!(!grip(&mut m, 0.3));
    }

    #[test]
    fn short_press_of_the_right_stick_is_r3_when_let_go() {
        let mut m = Mapper::default();
        let down = Touch {
            right_click: true,
            ..Touch::default()
        };
        let up = Touch::default();
        assert_eq!(m.map(&down, 1000, DEAD).buttons, 0);
        assert_eq!(m.map(&down, 1100, DEAD).buttons, 0);
        assert_eq!(m.map(&up, 1200, DEAD).buttons, RIGHT_THUMB);
        assert_eq!(m.map(&up, 1300, DEAD).buttons, RIGHT_THUMB);
        assert_eq!(m.map(&up, 1351, DEAD).buttons, 0);
    }

    #[test]
    fn long_press_alone_is_nothing() {
        let mut m = Mapper::default();
        let down = Touch {
            right_click: true,
            ..Touch::default()
        };
        m.map(&down, 0, DEAD);
        assert_eq!(m.map(&Touch::default(), 500, DEAD).buttons, 0);
    }

    #[test]
    fn the_right_stick_pressed_and_tilted_is_the_direction_pad() {
        let mut m = Mapper::default();
        let hold = |x: f32, y: f32| Touch {
            right_click: true,
            right_stick: [x, y],
            left_stick: [0.0, 1.0],
            ..Touch::default()
        };
        let p = m.map(&hold(0.0, 1.0), 0, DEAD);
        assert_eq!(p.buttons, DPAD_UP);
        // The view does not turn and the player goes on walking.
        assert_eq!((p.rx, p.ry, p.ly), (0, 0, 32767));
        assert!(m.stick_taken());
        // Hysteresis: still up at 0.4, gone at 0.3.
        assert_eq!(m.map(&hold(0.0, 0.4), 10, DEAD).buttons, DPAD_UP);
        assert_eq!(m.map(&hold(0.0, 0.3), 20, DEAD).buttons, 0);
        assert!(!m.map_held());
        assert_eq!(m.map(&hold(0.0, -1.0), 25, DEAD).buttons, DPAD_DOWN);
        assert!(m.map_held());
        assert!(m.scene_blurs(25));
        assert_eq!(m.map(&hold(-1.0, 0.0), 30, DEAD).buttons, DPAD_LEFT);
        assert!(!m.map_held());
        // The blur takes a moment to go.
        assert!(m.scene_blurs(30));
        assert!(!m.scene_blurs(25 + BLUR_FADE_MS));
        // Let go of the press with the stick still tilted: no R3, and the view waits for the middle.
        let up = |x: f32| Touch {
            right_stick: [x, 0.0],
            ..Touch::default()
        };
        let p = m.map(&up(-0.9), 50, DEAD);
        assert_eq!((p.buttons, p.rx), (0, 0));
        m.map(&up(-0.1), 60, DEAD);
        assert!(!m.stick_taken());
        assert_eq!(m.map(&up(-1.0), 70, DEAD).rx, -32767);
    }

    #[test]
    fn with_the_markers_shown_the_right_trigger_sets_the_destination() {
        let mut m = Mapper::default();
        let t = |down: bool, trigger: f32| Touch {
            right_click: down,
            right_stick: [0.0, if down { -1.0 } else { 0.0 }],
            right_trigger: trigger,
            ..Touch::default()
        };
        assert_eq!(m.map(&t(true, 0.0), 0, DEAD).buttons, DPAD_DOWN);
        let p = m.map(&t(true, 1.0), 900, DEAD);
        assert_eq!((p.buttons, p.rt), (DPAD_DOWN | RIGHT_THUMB, 0));
        // The stick let go first: no shot, and no R3 press either.
        let p = m.map(&t(false, 1.0), 950, DEAD);
        assert_eq!((p.buttons, p.rt), (0, 0));
        assert_eq!(m.map(&t(false, 0.0), 1000, DEAD).rt, 0);
        assert_eq!(m.map(&t(false, 1.0), 1050, DEAD).rt, 255);
        // A trigger already pulled goes on being one.
        let p = m.map(&t(true, 1.0), 1100, DEAD);
        assert_eq!((p.buttons, p.rt), (DPAD_DOWN, 255));
    }

    #[test]
    fn a_grip_with_the_right_stick_pressed_is_the_games() {
        let mut m = Mapper::default();
        let t = Touch {
            right_click: true,
            right_grip: 1.0,
            ..Touch::default()
        };
        let p = m.map(&t, 0, DEAD);
        assert_eq!((p.buttons, p.chord), (RIGHT_SHOULDER, RIGHT_SHOULDER));
        assert_eq!(m.grips_taken(), [false, true]);
        // Until that grip opens, and no R3 press afterwards.
        let p = m.map(
            &Touch {
                right_grip: 1.0,
                ..Touch::default()
            },
            50,
            DEAD,
        );
        assert_eq!((p.buttons, p.chord), (RIGHT_SHOULDER, RIGHT_SHOULDER));
        let p = m.map(&Touch::default(), 60, DEAD);
        assert_eq!((p.buttons, p.chord), (0, 0));
        // One that was closed before (a gun held with it) stays the mod's.
        let mut m = Mapper::default();
        m.map(
            &Touch {
                right_grip: 1.0,
                ..Touch::default()
            },
            0,
            DEAD,
        );
        assert_eq!(m.map(&t, 10, DEAD).chord, 0);
    }

    #[test]
    fn the_partner_menu_and_its_change_of_character() {
        // Right held on the direction pad opens it, RB with it changes: both at once.
        let mut m = Mapper::default();
        let open = Touch {
            right_click: true,
            right_stick: [1.0, 0.0],
            ..Touch::default()
        };
        assert_eq!(m.map(&open, 0, DEAD).buttons, DPAD_RIGHT);
        let p = m.map(
            &Touch {
                right_grip: 1.0,
                ..open
            },
            500,
            DEAD,
        );
        assert_eq!(
            (p.buttons, p.chord),
            (DPAD_RIGHT | RIGHT_SHOULDER, RIGHT_SHOULDER)
        );
    }

    #[test]
    fn in_the_weapon_wheel_the_right_stick_picks() {
        let mut m = Mapper::default();
        let t = Touch {
            right_click: true,
            left_grip: 1.0,
            right_stick: [1.0, 0.0],
            ..Touch::default()
        };
        let p = m.map(&t, 0, DEAD);
        assert_eq!((p.buttons, p.rx), (LEFT_SHOULDER, 32767));
        assert!(!m.stick_taken());
        let p = m.map(
            &Touch {
                right_click: false,
                ..t
            },
            500,
            DEAD,
        );
        assert_eq!(
            (p.buttons, p.rx, p.chord),
            (LEFT_SHOULDER, 32767, LEFT_SHOULDER)
        );
        // Let go with the stick still out: the view waits for the middle.
        let out = Touch {
            right_stick: [1.0, 0.0],
            ..Touch::default()
        };
        assert_eq!(m.map(&out, 600, DEAD).rx, 0);
        m.map(&Touch::default(), 610, DEAD);
        assert_eq!(m.map(&out, 620, DEAD).rx, 32767);
    }

    #[test]
    fn the_left_grip_held_opens_the_wheel() {
        let mut m = Mapper::default();
        let t = Touch {
            left_grip: 1.0,
            left_free: true,
            right_stick: [1.0, 0.0],
            ..Touch::default()
        };
        assert_eq!(m.map(&t, 0, DEAD).chord, 0);
        assert_eq!(m.map(&t, 200, DEAD).chord, 0);
        assert!(!m.scene_blurs(200));
        let p = m.map(&t, 260, DEAD);
        assert_eq!((p.rx, p.chord), (32767, LEFT_SHOULDER));
        assert!(m.scene_blurs(260));
        // It stays until the hand opens, free or not.
        assert_eq!(
            m.map(
                &Touch {
                    left_free: false,
                    ..t
                },
                900,
                DEAD
            )
            .chord,
            LEFT_SHOULDER
        );
        assert_eq!(m.map(&Touch::default(), 1000, DEAD).chord, 0);
        assert!(m.scene_blurs(1000) && !m.scene_blurs(900 + BLUR_FADE_MS));
        // Closed on something: never, even once the hand is free again.
        m.map(
            &Touch {
                left_free: false,
                ..t
            },
            2000,
            DEAD,
        );
        assert_eq!(m.map(&t, 2100, DEAD).chord, 0);
        assert_eq!(m.map(&t, 3000, DEAD).chord, 0);
        // At the belt it may be closing on a magazine: later.
        m.map(&Touch::default(), 4000, DEAD);
        let belt = Touch { at_belt: true, ..t };
        m.map(&belt, 4100, DEAD);
        assert_eq!(m.map(&belt, 4800, DEAD).chord, 0);
        assert_eq!(m.map(&belt, 4950, DEAD).chord, LEFT_SHOULDER);
    }

    #[test]
    fn a_tap_of_the_left_grip_picks_up_what_lies_near() {
        let hand = Touch {
            left_free: true,
            pickup: true,
            ..Touch::default()
        };
        let closed = Touch {
            left_grip: 1.0,
            ..hand
        };
        let mut m = Mapper::default();
        m.map(&closed, 0, DEAD);
        assert_eq!(m.map(&closed, 100, DEAD).chord, 0);
        let p = m.map(&hand, 120, DEAD);
        assert!(p.pick_up);
        assert_eq!((p.chord, p.buttons), (LEFT_SHOULDER, LEFT_SHOULDER));
        // (Picked up: nothing lies there any more.)
        let p = m.map(&Touch::default(), 120 + PULSE_MS - 1, DEAD);
        assert_eq!((p.chord, p.buttons), (LEFT_SHOULDER, LEFT_SHOULDER));
        let p = m.map(&hand, 120 + PULSE_MS, DEAD);
        assert_eq!((p.chord, p.buttons), (0, 0));
        // Held on it is the wheel, and letting go of that is no tap.
        m.map(&closed, 1000, DEAD);
        let p = m.map(&closed, 1000 + WHEEL_MS, DEAD);
        assert_eq!((p.chord, p.pick_up), (LEFT_SHOULDER, false));
        assert_eq!(m.map(&hand, 1400, DEAD).chord, 0);
        // Nothing near, a hand that took something, or the right stick pressed in: none.
        let no = [
            Touch {
                pickup: false,
                ..hand
            },
            Touch {
                left_free: false,
                ..hand
            },
        ];
        for (k, open) in no.into_iter().enumerate() {
            let at = 2000 + 1000 * k as u64;
            m.map(
                &Touch {
                    left_grip: 1.0,
                    ..open
                },
                at,
                DEAD,
            );
            assert_eq!(m.map(&open, at + 100, DEAD).chord, 0);
        }
        m.map(&closed, 5000, DEAD);
        m.map(
            &Touch {
                left_free: false,
                ..closed
            },
            5050,
            DEAD,
        );
        assert_eq!(m.map(&hand, 5100, DEAD).chord, 0);
        // Nor after a long press at the belt, where the wheel waits for a magazine.
        let belt = |t: Touch| Touch { at_belt: true, ..t };
        m.map(&belt(closed), 5500, DEAD);
        m.map(&belt(closed), 5800, DEAD);
        assert_eq!(m.map(&belt(hand), 5810, DEAD).chord, 0);
        let pressed = Touch {
            right_click: true,
            ..closed
        };
        assert_eq!(m.map(&pressed, 6000, DEAD).chord, LEFT_SHOULDER);
        assert_eq!(m.map(&hand, 6100, DEAD).chord, 0);
    }

    #[test]
    fn the_grips_are_the_menus_tabs() {
        // A grip closed as the menu opens waits to be pressed again; the other one works.
        let mut held = None;
        assert_eq!(menu_grips(&mut held, false, RIGHT_SHOULDER), 0);
        assert_eq!(menu_grips(&mut held, true, RIGHT_SHOULDER), RIGHT_SHOULDER);
        assert_eq!(
            menu_grips(&mut held, true, RIGHT_SHOULDER | LEFT_SHOULDER),
            RIGHT_SHOULDER
        );
        assert_eq!(menu_grips(&mut held, true, 0), 0);
        assert_eq!(menu_grips(&mut held, true, RIGHT_SHOULDER), 0);
    }

    #[test]
    fn the_menu_button_is_start_with_the_right_stick_pressed_too() {
        let mut m = Mapper::default();
        for tilt in [0.0, -1.0] {
            let p = m.map(
                &Touch {
                    right_click: true,
                    right_stick: [0.0, tilt],
                    menu: true,
                    ..Touch::default()
                },
                0,
                DEAD,
            );
            assert_eq!(p.buttons & !DPAD_DOWN, START);
        }
        assert_eq!(m.map(&Touch::default(), 100, DEAD).buttons, 0);
    }

    const WORLD: Easy = Easy {
        press: true,
        up: true,
        foot: true,
        drives: false,
        steers: false,
        paused: false,
    };

    fn easy() -> Touch {
        Touch {
            easy: WORLD,
            ..Touch::default()
        }
    }

    #[test]
    fn a_button_is_one_thing_tapped_and_another_held() {
        let mut b = TapHold::default();
        assert_eq!(b.step(true, true, 0, 300), Press::Nothing);
        assert_eq!(b.step(true, true, 200, 300), Press::Nothing);
        assert_eq!(b.step(false, true, 250, 300), Press::Tapped);
        assert_eq!(b.step(false, true, 260, 300), Press::Nothing);
        b.step(true, true, 1000, 300);
        assert_eq!(b.step(true, true, 1300, 300), Press::HeldNow);
        assert_eq!(b.step(true, true, 1310, 300), Press::Held);
        assert_eq!(b.step(false, true, 1400, 300), Press::Nothing);
        // Something else's at any moment: nothing until it is pressed again.
        b.step(true, false, 2000, 300);
        assert_eq!(b.step(true, true, 2100, 300), Press::Nothing);
        assert_eq!(b.step(true, true, 2500, 300), Press::Nothing);
        assert_eq!(b.step(false, true, 2600, 300), Press::Nothing);
        b.step(true, true, 3000, 300);
        assert_eq!(b.step(false, false, 3100, 300), Press::Nothing);
    }

    #[test]
    fn easy_the_right_stick_pushed_up_is_up() {
        let mut m = Mapper::default();
        let at = |x: f32, y: f32| Touch {
            right_stick: [x, y],
            ..easy()
        };
        m.map(&easy(), 0, DEAD);
        assert_eq!(m.map(&at(0.0, 0.6), 10, DEAD).buttons, 0);
        let p = m.map(&at(0.2, 0.9), 20, DEAD);
        assert_eq!((p.buttons, p.rx, p.ry), (0, 0, 0));
        assert!(m.stick_taken());
        // Pushed on: up held.
        assert_eq!(m.map(&at(0.0, 0.9), 519, DEAD).buttons, 0);
        assert_eq!(m.map(&at(0.0, 0.9), 520, DEAD).buttons, DPAD_UP);
        assert_eq!(m.map(&at(0.0, 0.9), 900, DEAD).buttons, DPAD_UP);
        // It goes on once the phone it took out is there, and the view waits for the middle.
        let phone = |y: f32| Touch {
            right_stick: [0.9, y],
            ..Touch::default()
        };
        assert_eq!(m.map(&phone(0.9), 950, DEAD).buttons, DPAD_UP);
        let p = m.map(&phone(0.4), 1000, DEAD);
        assert_eq!((p.buttons, p.rx), (0, 0));
        m.map(&easy(), 1010, DEAD);
        assert!(!m.stick_taken());
        // A short press as it is let go, as long for a flick as for a slow push.
        for (at_ms, pushed) in [(2000, 30), (4000, 400)] {
            let up = at_ms + pushed;
            assert_eq!(m.map(&at(0.0, 1.0), at_ms, DEAD).buttons, 0);
            assert_eq!(m.map(&at(0.0, 1.0), up - 1, DEAD).buttons, 0);
            assert_eq!(m.map(&easy(), up, DEAD).buttons, DPAD_UP);
            assert_eq!(m.map(&easy(), up + 149, DEAD).buttons, DPAD_UP);
            assert_eq!(m.map(&easy(), up + 150, DEAD).buttons, 0);
        }
        // Pressed in on the way: press and tilt, with no phone after it.
        m.map(&at(0.0, 1.0), 6000, DEAD);
        let click = Touch {
            right_click: true,
            ..at(0.0, 0.0)
        };
        m.map(&click, 6050, DEAD);
        assert_eq!(m.map(&easy(), 6600, DEAD).buttons, 0);
    }

    #[test]
    fn easy_what_is_no_push_up() {
        let up = |easy: Easy, x: f32| Touch {
            right_stick: [x, 1.0],
            easy,
            ..Touch::default()
        };
        // A turn that slips up; a push from a moment when it was not free; the old layout.
        let mut m = Mapper::default();
        m.map(&easy(), 0, DEAD);
        m.map(
            &Touch {
                right_stick: [0.9, 0.1],
                ..easy()
            },
            10,
            DEAD,
        );
        let p = m.map(&up(WORLD, 0.1), 20, DEAD);
        assert_eq!(p.buttons, 0);
        assert!(p.ry > 30000);
        let mut m = Mapper::default();
        let drives = Easy { up: false, ..WORLD };
        m.map(&up(drives, 0.0), 0, DEAD);
        assert_eq!(m.map(&up(WORLD, 0.0), 10, DEAD).buttons, 0);
        let mut m = Mapper::default();
        m.map(&Touch::default(), 0, DEAD);
        assert_eq!(m.map(&up(Easy::default(), 0.0), 10, DEAD).buttons, 0);
        // Aiming or shooting on foot.
        let mut m = Mapper::default();
        m.map(&easy(), 0, DEAD);
        let t = Touch {
            left_trigger: 1.0,
            ..up(WORLD, 0.0)
        };
        assert_eq!(m.map(&t, 10, DEAD).buttons, 0);
        // In the weapon wheel it picks.
        let mut m = Mapper::default();
        let wheel = Touch {
            left_grip: 1.0,
            left_free: true,
            ..easy()
        };
        m.map(&wheel, 0, DEAD);
        m.map(&wheel, 300, DEAD);
        let p = m.map(
            &Touch {
                right_stick: [0.0, 1.0],
                ..wheel
            },
            310,
            DEAD,
        );
        assert_eq!((p.buttons, p.ry), (LEFT_SHOULDER, 32767));
    }

    #[test]
    fn easy_the_right_stick_pressed_is_the_radar_and_held_the_markers() {
        let mut m = Mapper::default();
        let down = Touch {
            right_click: true,
            ..easy()
        };
        assert_eq!(m.map(&down, 1000, DEAD).buttons, 0);
        assert_eq!(m.map(&easy(), 1100, DEAD).buttons, DPAD_DOWN);
        assert!(m.map_held());
        assert_eq!(m.map(&easy(), 1251, DEAD).buttons, 0);
        assert!(!m.map_held());
        // Held on: the markers, and the right trigger sets the destination.
        m.map(&down, 2000, DEAD);
        assert_eq!(m.map(&down, 2299, DEAD).buttons, 0);
        assert_eq!(m.map(&down, 2300, DEAD).buttons, DPAD_DOWN);
        assert!(m.map_held());
        let p = m.map(
            &Touch {
                right_trigger: 1.0,
                right_stick: [0.6, 0.0],
                ..down
            },
            2400,
            DEAD,
        );
        assert_eq!((p.buttons, p.rt), (DPAD_DOWN | RIGHT_THUMB, 0));
        assert_eq!(m.map(&easy(), 2500, DEAD).buttons, 0);
        assert_eq!(m.map(&easy(), 2600, DEAD).buttons, 0);
    }

    #[test]
    fn easy_press_and_tilt_go_on_as_they_were() {
        let mut m = Mapper::default();
        let tilt = |x: f32, y: f32| Touch {
            right_click: true,
            right_stick: [x, y],
            ..easy()
        };
        assert_eq!(m.map(&tilt(-1.0, 0.0), 0, DEAD).buttons, DPAD_LEFT);
        assert_eq!(m.map(&tilt(-1.0, 0.0), 900, DEAD).buttons, DPAD_LEFT);
        // Back in the middle still pressed: no markers.
        assert_eq!(m.map(&tilt(0.0, 0.0), 1500, DEAD).buttons, 0);
        assert_eq!(m.map(&tilt(0.0, 0.0), 1900, DEAD).buttons, 0);
        m.map(&easy(), 2000, DEAD);
        assert_eq!(m.map(&tilt(0.0, 1.0), 2100, DEAD).buttons, DPAD_UP);
        m.map(&easy(), 2200, DEAD);
        // A late tilt leaves the markers for what it asks.
        m.map(&tilt(0.0, 0.0), 3000, DEAD);
        assert_eq!(m.map(&tilt(0.0, 0.0), 3400, DEAD).buttons, DPAD_DOWN);
        assert_eq!(m.map(&tilt(1.0, 0.0), 3500, DEAD).buttons, DPAD_RIGHT);
        m.map(&easy(), 3600, DEAD);
        // With a grip it is that grip's, without markers; so are both sticks.
        let grip = Touch {
            right_grip: 1.0,
            ..tilt(0.0, 0.0)
        };
        m.map(&grip, 4000, DEAD);
        assert_eq!(m.map(&grip, 4500, DEAD).buttons, RIGHT_SHOULDER);
        m.map(&easy(), 4600, DEAD);
        let both = Touch {
            left_click: true,
            ..tilt(0.0, 0.0)
        };
        m.map(&both, 5000, DEAD);
        assert_eq!(m.map(&both, 5500, DEAD).buttons, 0);
        assert_eq!(m.map(&easy(), 5600, DEAD).buttons, 0);
    }

    #[test]
    fn easy_both_sticks_pressed_for_a_moment_are_bullet_time() {
        let press = |left: bool, right: bool| Touch {
            left_click: left,
            right_click: right,
            ..easy()
        };
        let both = LEFT_THUMB | RIGHT_THUMB;
        // Whichever goes down or comes up first; and no radar after it.
        for first in [true, false] {
            let mut m = Mapper::default();
            m.map(&press(first, !first), 1000, DEAD);
            assert_eq!(m.map(&press(true, true), 1060, DEAD).buttons, 0);
            assert_eq!(m.map(&press(!first, first), 1200, DEAD).buttons, both);
            assert_eq!(m.map(&easy(), 1240, DEAD).buttons, both);
            assert_eq!(m.map(&easy(), 1400, DEAD).buttons, 0);
            assert!(!m.map_held());
        }
        // Let go at once: L3 is up for a moment before the two; and a left stick still down after
        // them is not L3 again.
        let mut m = Mapper::default();
        m.map(&press(true, false), 1000, DEAD);
        m.map(&press(true, true), 1100, DEAD);
        assert_eq!(m.map(&press(true, false), 1190, DEAD).buttons, 0);
        assert_eq!(m.map(&press(true, false), 1210, DEAD).buttons, both);
        assert_eq!(m.map(&press(true, false), 1400, DEAD).buttons, 0);
        m.map(&easy(), 1450, DEAD);
        assert_eq!(m.map(&press(true, false), 1500, DEAD).buttons, LEFT_THUMB);
        // Held on they are the mod's menu.
        let mut m = Mapper::default();
        m.map(&press(true, true), 1000, DEAD);
        m.map(&press(true, true), 1400, DEAD);
        assert_eq!(m.map(&easy(), 1410, DEAD).buttons, 0);
        // With a tilt or a grip they were something else, and where the world has not the buttons.
        for other in [
            Touch {
                right_stick: [1.0, 0.0],
                ..press(true, true)
            },
            Touch {
                right_grip: 1.0,
                ..press(true, true)
            },
        ] {
            let mut m = Mapper::default();
            m.map(&press(true, true), 1000, DEAD);
            m.map(&other, 1050, DEAD);
            m.map(&press(true, true), 1100, DEAD);
            assert_eq!(m.map(&easy(), 1150, DEAD).buttons, 0);
        }
        let mut m = Mapper::default();
        let out = Touch {
            easy: Easy::default(),
            ..press(true, true)
        };
        m.map(&out, 1000, DEAD);
        let up = Touch::default();
        assert_eq!(m.map(&up, 1100, DEAD).buttons & LEFT_THUMB, 0);
        // While aiming too.
        let aim = |t: Touch| Touch {
            left_trigger: 1.0,
            ..t
        };
        let mut m = Mapper::default();
        m.map(&aim(press(true, true)), 1000, DEAD);
        assert_eq!(m.map(&aim(easy()), 1100, DEAD).buttons, both);
    }

    #[test]
    fn easy_r3_stays_while_aiming_and_outside_the_world() {
        let aim = |click: bool| Touch {
            left_trigger: 1.0,
            right_click: click,
            ..easy()
        };
        let mut m = Mapper::default();
        m.map(&aim(true), 0, DEAD);
        assert_eq!(m.map(&aim(false), 100, DEAD).buttons, RIGHT_THUMB);
        m.map(&aim(true), 1000, DEAD);
        assert_eq!(m.map(&aim(true), 1500, DEAD).buttons, 0);
        // In a menu.
        let mut m = Mapper::default();
        let click = Touch {
            right_click: true,
            ..Touch::default()
        };
        m.map(&click, 0, DEAD);
        assert_eq!(m.map(&Touch::default(), 100, DEAD).buttons, RIGHT_THUMB);
        // In a vehicle the left trigger shoots: the radar.
        let mut m = Mapper::default();
        let seat = |click: bool| Touch {
            easy: Easy {
                foot: false,
                ..WORLD
            },
            ..aim(click)
        };
        m.map(&seat(true), 0, DEAD);
        assert_eq!(m.map(&seat(false), 100, DEAD).buttons, DPAD_DOWN);
    }

    #[test]
    fn easy_what_is_held_does_not_go_on_into_the_pause_menu() {
        let paused = Easy {
            paused: true,
            ..Easy::default()
        };
        let mut m = Mapper::default();
        let down = Touch {
            right_click: true,
            ..easy()
        };
        m.map(&down, 0, DEAD);
        assert_eq!(m.map(&down, 400, DEAD).buttons, DPAD_DOWN);
        assert_eq!(
            m.map(
                &Touch {
                    easy: paused,
                    ..down
                },
                500,
                DEAD
            )
            .buttons,
            0
        );
        let mut m = Mapper::default();
        m.map(&easy(), 0, DEAD);
        let up = Touch {
            right_stick: [0.0, 1.0],
            ..easy()
        };
        m.map(&up, 10, DEAD);
        assert_eq!(m.map(&up, 600, DEAD).buttons, DPAD_UP);
        let p = m.map(&Touch { easy: paused, ..up }, 620, DEAD);
        assert_eq!((p.buttons, p.ry), (0, 0));
        // Nor does a short one come after the menu opened.
        m.map(&easy(), 1000, DEAD);
        m.map(&up, 1010, DEAD);
        m.map(&Touch { easy: paused, ..up }, 1100, DEAD);
        let shut = Touch {
            easy: paused,
            ..Touch::default()
        };
        assert_eq!(m.map(&shut, 1110, DEAD).buttons, 0);
    }

    #[test]
    fn the_grips_go_through_the_markers() {
        for (easy, tilt) in [(WORLD, 0.0), (Easy::default(), -1.0)] {
            let mut m = Mapper::default();
            let hold = |left: f32, right: f32| Touch {
                right_click: true,
                right_stick: [0.0, tilt],
                left_grip: left,
                right_grip: right,
                easy,
                ..Touch::default()
            };
            m.map(&hold(0.0, 0.0), 0, DEAD);
            assert_eq!(m.map(&hold(0.0, 0.0), 400, DEAD).buttons, DPAD_DOWN);
            for (left, right, bit) in [(0.0, 1.0, RIGHT_SHOULDER), (1.0, 0.0, LEFT_SHOULDER)] {
                let p = m.map(&hold(left, right), 500, DEAD);
                assert_eq!((p.buttons, p.chord), (DPAD_DOWN | bit, bit));
                assert_eq!((p.rx, p.ry), (0, 0));
                assert_eq!(m.map(&hold(0.0, 0.0), 600, DEAD).buttons, DPAD_DOWN);
            }
        }
    }

    #[test]
    fn the_menu_button_lets_the_markers_go_first() {
        for (easy, tilt) in [(WORLD, 0.0), (Easy::default(), -1.0)] {
            let mut m = Mapper::default();
            let hold = |menu: bool| Touch {
                right_click: true,
                right_stick: [0.0, tilt],
                menu,
                easy,
                ..Touch::default()
            };
            m.map(&hold(false), 0, DEAD);
            assert_eq!(m.map(&hold(false), 400, DEAD).buttons, DPAD_DOWN);
            assert_eq!(m.map(&hold(true), 1000, DEAD).buttons, 0);
            assert!(!m.map_held());
            // Let go of before its time: the game still gets a press.
            assert_eq!(m.map(&hold(false), 1100, DEAD).buttons, 0);
            assert_eq!(m.map(&hold(false), 1150, DEAD).buttons, START);
            assert_eq!(m.map(&hold(false), 1299, DEAD).buttons, START);
            assert_eq!(m.map(&hold(false), 1300, DEAD).buttons, 0);
            // Held on, as long as it is; and the markers wait for a new press of the stick.
            m.map(&hold(false), 2000, DEAD);
            assert_eq!(m.map(&hold(true), 2100, DEAD).buttons, START);
            assert_eq!(m.map(&hold(false), 2200, DEAD).buttons, 0);
            m.map(
                &Touch {
                    easy,
                    ..Touch::default()
                },
                2300,
                DEAD,
            );
            m.map(&hold(false), 2400, DEAD);
            assert_eq!(m.map(&hold(false), 2800, DEAD).buttons, DPAD_DOWN);
        }
    }

    #[test]
    fn b_alone_is_focus_and_b_with_the_shift_is_nothing() {
        let mut m = Mapper::default();
        let p = m.map(
            &Touch {
                b: true,
                ..Touch::default()
            },
            0,
            DEAD,
        );
        assert_eq!(p.buttons, B);
        assert!(p.focus);
        let p = m.map(
            &Touch {
                b: true,
                right_click: true,
                ..Touch::default()
            },
            10,
            DEAD,
        );
        assert_eq!(p.buttons, 0);
        assert!(!p.focus);
        // Shift + B is a chord: letting go of the stick is no R3 press.
        assert_eq!(m.map(&Touch::default(), 100, DEAD).buttons, 0);
        assert!(!m.map(&Touch::default(), 110, DEAD).focus);
    }

    #[test]
    fn stick_follows_the_left_hand() {
        use std::f32::consts::{FRAC_PI_2, PI};
        // Hand turned 90 degrees to the left of the head, stick forward: the stick points left.
        let d = hand_turn(FRAC_PI_2, 0.0);
        assert_eq!(turn_stick(0, 32767, d), (-32767, 0));
        // To the right: right.
        assert_eq!(turn_stick(0, 32767, hand_turn(-FRAC_PI_2, 0.0)), (32767, 0));
        // Same heading: untouched; behind: reversed.
        assert_eq!(turn_stick(1000, 32767, 0.0), (1000, 32767));
        assert_eq!(turn_stick(0, 32767, PI), (0, -32767));
        // Wrapped across the back: 170 and -170 degrees are 20 degrees apart.
        let w = hand_turn(170f32.to_radians(), -170f32.to_radians());
        assert!((w - (-20f32).to_radians()).abs() < 1e-4, "{w}");
        // A diagonal is held at the stick's edge, not wrapped round.
        let (x, y) = turn_stick(32767, 32767, 0.3);
        assert!(x > 15000 && y == 32767, "{x} {y}");
        assert_eq!(turn_stick(5, 5, f32::NAN), (5, 5));
    }

    #[test]
    fn in_a_vehicle_the_left_stick_drives_and_the_right_hand_shoots() {
        let none = Pad::default();
        // Stick ahead: gas, no brake, the stick's ahead goes nowhere; sideways steers.
        let q = Pad {
            lx: -12000,
            ly: 32767,
            ..none
        };
        let d = drive(q, q, none, None);
        assert_eq!((d.rt, d.lt, d.ly, d.lx), (255, 0, 0, -12000));
        // Half back: brake.
        let q = Pad { ly: -16384, ..none };
        let d = drive(q, q, none, None);
        assert_eq!((d.rt, d.lt), (0, 127));
        // The triggers are not pedals any more: left trigger = RB (shoot), right = A (handbrake).
        let q = Pad { lt: 255, ..none };
        assert_eq!(drive(q, q, none, None).buttons, RIGHT_SHOULDER);
        assert_eq!(drive(q, q, none, None).lt, 0);
        let q = Pad { rt: 255, ..none };
        assert_eq!(drive(q, q, none, None).buttons, A);
        assert_eq!(drive(q, q, none, None).rt, 0);
        // The grips: nothing for the game, alone or with the triggers.
        let q = Pad {
            buttons: RIGHT_SHOULDER,
            ..none
        };
        assert_eq!(drive(q, q, none, None).buttons, 0);
        let q = Pad {
            buttons: RIGHT_SHOULDER,
            rt: 255,
            lt: 255,
            ..none
        };
        assert_eq!(drive(q, q, none, None).buttons, RIGHT_SHOULDER | A);
        // The left grip is nothing; other buttons stay.
        let q = Pad {
            buttons: LEFT_SHOULDER | A,
            ..none
        };
        assert_eq!(drive(q, q, none, None).buttons, A);
        // With the left grip held the right stick drives and does not turn the view.
        let q = Pad {
            buttons: LEFT_SHOULDER,
            rx: 9000,
            ry: 32767,
            ..none
        };
        let d = drive(q, q, none, None);
        assert_eq!((d.rt, d.lt, d.lx, d.rx, d.ry), (255, 0, 9000, 0, 0));
        let q = Pad {
            rx: 9000,
            ry: 32767,
            ..none
        };
        let d = drive(q, q, none, None);
        assert_eq!((d.rt, d.lx, d.rx), (0, 0, 9000));
        // A real pad keeps its own triggers, shoulders and stick.
        let real = Pad {
            buttons: LEFT_SHOULDER,
            lt: 90,
            rt: 200,
            ly: 5000,
            lx: 3000,
            ..none
        };
        let q = Pad { ly: 32767, ..none };
        let d = drive(real.merged(q), q, real, None);
        assert_eq!((d.rt, d.lt, d.ly, d.lx), (255, 90, 5000, 3000));
        assert_eq!(d.buttons, LEFT_SHOULDER);
    }

    #[test]
    fn with_the_wheel_in_the_hands_the_stick_is_the_pedals() {
        let none = Pad::default();
        // The thumb pushes ahead a little askew: gas, and the wheel steers alone.
        let q = Pad {
            lx: 6000,
            ly: 30000,
            ..none
        };
        let d = drive(q, q, none, Some(-2000));
        assert_eq!((d.lx, d.ly, d.lt), (-2000, 0, 0));
        assert!(d.rt > 230);
        assert_eq!(drive(q, q, none, Some(0)).lx, 0);
        // Pushed to a side it steers, further than the wheel is turned.
        let q = Pad { lx: 20000, ..none };
        assert_eq!(drive(q, q, none, Some(-9000)).lx, 20000);
        assert_eq!(drive(q, q, none, Some(-25000)).lx, -25000);
        // From the pedals to a side it steers little by little.
        for (lx, steers) in [
            (20000, -3000),
            (22900, -3000),
            (24000, 4000),
            (32000, 12000),
        ] {
            let q = Pad {
                lx,
                ly: 20000,
                ..none
            };
            assert_eq!(drive(q, q, none, Some(-3000)).lx, steers);
        }
        // The left hand on the wheel: no gun, so no shot, and the right stick turns the view.
        let q = Pad {
            buttons: LEFT_SHOULDER,
            lt: 255,
            rx: 9000,
            ry: 20000,
            ..none
        };
        let d = drive(q, no_gun(q), none, Some(500));
        assert_eq!(
            (d.buttons, d.lx, d.rx, d.ry, d.rt),
            (0, 500, 9000, 20000, 0)
        );
        // The right one alone on it, the gun in the left: it shoots, the right stick drives.
        let d = drive(q, q, none, Some(500));
        assert_eq!((d.buttons, d.lx, d.rx), (RIGHT_SHOULDER, 500, 0));
        assert!(d.rt > 150);
        // A real pad's stick pushed further still steers.
        let real = Pad { lx: -30000, ..none };
        let d = drive(real, none, real, Some(500));
        assert_eq!(d.lx, -30000);
    }

    #[test]
    fn merged_takes_the_most_of_both() {
        let a = Pad {
            buttons: A,
            lt: 10,
            rt: 200,
            lx: 100,
            ly: 0,
            rx: 0,
            ry: -30000,
            focus: false,
            b_over: false,
            chord: 0,
            pick_up: false,
            radio: false,
        };
        let b = Pad {
            buttons: START,
            lt: 50,
            rt: 0,
            lx: 0,
            ly: -20000,
            rx: 10,
            ry: 10,
            focus: true,
            b_over: false,
            chord: 0,
            pick_up: false,
            radio: false,
        };
        let m = a.merged(b);
        assert_eq!(m.buttons, A | START);
        assert!(m.focus);
        assert_eq!((m.lt, m.rt), (50, 200));
        assert_eq!((m.lx, m.ly), (0, -20000));
        assert_eq!((m.rx, m.ry), (0, -30000));
        assert_eq!(a.merged(Pad::default()), a);
    }

    /// At the wheel of a car, the left stick driving.
    fn seat(x: f32, click: bool) -> Touch {
        Touch {
            right_stick: [x, 0.0],
            right_click: click,
            easy: Easy {
                foot: false,
                drives: true,
                ..WORLD
            },
            ..Touch::default()
        }
    }

    /// The radio's menu open at 400 ms, the stick let go of and back in the middle at 500.
    fn radio_open() -> Mapper {
        let mut m = Mapper::default();
        m.map(&seat(0.0, false), 0, DEAD);
        for (now, t, radio) in [
            (90, seat(-1.0, true), false),
            (100, seat(-1.0, true), false),
            (399, seat(-1.0, true), false),
            (400, seat(-1.0, true), true),
            (450, seat(-0.5, false), true),
            (500, seat(0.0, false), true),
        ] {
            let p = m.map(&t, now, DEAD);
            assert_eq!(
                (p.buttons, p.rx, p.radio),
                (DPAD_LEFT, 0, radio),
                "{now} ms"
            );
        }
        m
    }

    #[test]
    fn the_radios_menu_stays_open_with_the_stick_let_go() {
        let mut m = radio_open();
        // The thumb is free: A and B, and the stick itself goes through the stations.
        for (button, t) in [
            (
                A,
                Touch {
                    a: true,
                    ..seat(0.0, false)
                },
            ),
            (
                B,
                Touch {
                    b: true,
                    ..seat(0.0, false)
                },
            ),
        ] {
            assert_eq!(m.map(&t, 600, DEAD).buttons, DPAD_LEFT | button);
        }
        let p = m.map(&seat(1.0, false), 700, DEAD);
        assert_eq!((p.buttons, p.rx), (DPAD_LEFT, 32767));
        assert_eq!(m.map(&seat(1.0, false), 750, DEAD).rx, 32767);
        // It turns no view meanwhile.
        assert!(m.stick_taken());
        // The grips are LB and RB there, and no weapon wheel: the stick goes on.
        let p = m.map(
            &Touch {
                left_grip: 1.0,
                ..seat(1.0, false)
            },
            800,
            DEAD,
        );
        assert_eq!(p.buttons, DPAD_LEFT | LEFT_SHOULDER);
        assert_eq!((p.chord, p.rx), (LEFT_SHOULDER, 32767));
        assert!(m.grips_taken()[0]);
        // Driven with: the stick stays the menu's, and the left one steers.
        let out = drive(p, p, Pad::default(), None);
        assert_eq!((out.rx, out.lx), (32767, 0));
    }

    #[test]
    fn the_radios_menu_closes_by_itself_and_with_another_press() {
        let mut m = radio_open();
        m.map(&seat(1.0, false), 5400, DEAD);
        assert_eq!(m.map(&seat(0.0, false), 10_399, DEAD).buttons, DPAD_LEFT);
        assert_eq!(m.map(&seat(0.0, false), 10_400, DEAD).buttons, 0);
        assert!(!m.stick_taken());

        // Another press closes it, and is no radar.
        let mut m = radio_open();
        assert_eq!(m.map(&seat(0.0, true), 1000, DEAD).buttons, 0);
        for now in [1100, 1200] {
            assert_eq!(m.map(&seat(0.0, false), now, DEAD).buttons, 0);
        }

        // The gun's trigger and the handbrake, and not a trigger that was pulled already.
        let mut m = radio_open();
        let pull = Touch {
            left_trigger: 1.0,
            ..seat(0.0, false)
        };
        assert_eq!(m.map(&pull, 1000, DEAD).buttons, 0);
        let mut m = Mapper::default();
        m.map(&pull, 0, DEAD);
        let held = Touch {
            left_trigger: 1.0,
            ..seat(-1.0, true)
        };
        m.map(&held, 90, DEAD);
        m.map(&held, 100, DEAD);
        assert!(m.map(&held, 400, DEAD).radio);

        // The stick that picked a station turns nothing until it is back in the middle.
        let mut m = radio_open();
        m.map(&seat(1.0, false), 900, DEAD);
        let pull = Touch {
            left_trigger: 1.0,
            ..seat(1.0, false)
        };
        assert_eq!(m.map(&pull, 1000, DEAD).rx, 0);
        assert!(m.stick_taken());

        // Closed with the stick still to a side: no other direction, and it does not open again.
        for x in [1.0, -1.0] {
            let mut m = radio_open();
            m.map(&seat(x, false), 900, DEAD);
            for now in [1000, 1100, 1400, 1800] {
                assert_eq!(m.map(&seat(x, true), now, DEAD).buttons, 0, "{x} {now}");
            }
            let p = m.map(&seat(x, false), 1900, DEAD);
            assert_eq!((p.buttons, p.rx), (0, 0));
        }

        // A trigger with the stick still pressed in and tilted.
        let mut m = Mapper::default();
        for now in [0, 10, 320] {
            m.map(&seat(-1.0, true), now, DEAD);
        }
        let pull = Touch {
            left_trigger: 1.0,
            ..seat(-1.0, true)
        };
        for now in [400, 410, 800] {
            assert_eq!(m.map(&pull, now, DEAD).buttons, 0, "{now}");
        }

        // Out of the car, or the game paused.
        for easy in [WORLD, Easy::default()] {
            let mut m = radio_open();
            let t = Touch {
                easy,
                ..seat(0.0, false)
            };
            assert_eq!(m.map(&t, 1000, DEAD).buttons, 0);
        }

        // The menu button: left goes first, as with the radar.
        let mut m = radio_open();
        let menu = Touch {
            menu: true,
            ..seat(0.0, false)
        };
        assert_eq!(m.map(&menu, 1000, DEAD).buttons, 0);
        assert_eq!(m.map(&menu, 1150, DEAD).buttons, START);
    }

    #[test]
    fn a_grip_of_the_radios_menu_is_nothing_else_after_it() {
        let grip = |t: Touch| Touch {
            left_grip: 1.0,
            ..t
        };
        let mut m = radio_open();
        let lb = DPAD_LEFT | LEFT_SHOULDER;
        assert_eq!(
            m.map(&grip(seat(0.0, false)), 1000, DEAD).buttons,
            lb,
            "a station back"
        );
        // Not the weapon wheel, neither for the mod; and held on it does not keep the menu open.
        assert!(m.grips_taken()[0] && !m.wheel_held());
        assert_eq!(m.map(&grip(seat(0.0, false)), 5999, DEAD).buttons, lb);
        for now in [6000, 9000] {
            let p = m.map(&grip(seat(0.0, false)), now, DEAD);
            assert_eq!((p.buttons, p.chord), (0, 0));
            assert!(m.grips_taken()[0] && !m.wheel_held());
        }
        m.map(&seat(0.0, false), 9100, DEAD);
        assert!(!m.grips_taken()[0]);

        // With a hand on the steering wheel the grips are for that.
        let mut m = radio_open();
        let mut t = grip(seat(0.0, false));
        t.easy.steers = true;
        let p = m.map(&t, 1000, DEAD);
        assert_eq!((p.chord, m.grips_taken()), (0, [false; 2]));
        assert!(p.radio);
    }

    #[test]
    fn a_short_left_in_a_car_is_the_turn_signal_and_on_foot_nothing_stays() {
        let mut m = Mapper::default();
        m.map(&seat(-1.0, true), 0, DEAD);
        assert_eq!(m.map(&seat(-1.0, true), 200, DEAD).buttons, DPAD_LEFT);
        assert_eq!(m.map(&seat(0.0, false), 250, DEAD).buttons, 0);
        let mut m = Mapper::default();
        let foot = |click: bool| Touch {
            easy: WORLD,
            ..seat(-1.0, click)
        };
        m.map(&foot(true), 0, DEAD);
        assert_eq!(m.map(&foot(true), 900, DEAD).buttons, DPAD_LEFT);
        assert_eq!(m.map(&foot(false), 950, DEAD).buttons, 0);
    }
}
