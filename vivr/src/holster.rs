//! Holsters on the body (as VRIK's): the player draws a weapon by taking the hand to where it is
//! carried and pressing the grip, and puts it away the same way. Up to four guns have their own
//! place: the two sidearms at the hips (the first one the player carries at the right hip, the
//! second at the left), the two long guns over the shoulders (right, then left). The chest holds
//! the rest (a melee weapon or something to throw). A weapon keeps the place it got while the
//! player carries it.
//!
//! - Draw: hand in a holster with nothing (or another weapon) in the hands, grip pressed: that
//!   holster's weapon goes into the hands at once, without the game's draw animation.
//! - Put away: the weapon in the hands taken to its own holster (or to an empty one), grip
//!   pressed: the hands are empty at once.
//!
//! The places are measured from the eyes in the body's axes (right, forward, up), on the hand
//! goals the arms are given (so they follow the arm calibration), as the player's own body is
//! where the hands reach for them. While a hand is in a holster the mod says so in the shared
//! game block (`GAME_HOLSTER_L`/`_R`, host 0.5.1 or later): the host keeps that grip from the
//! game (it would open the weapon wheel or take cover) and gives the controller a short buzz as
//! the hand comes in.
//!
//! Two halves: [`observe`] runs on every hook call with the hands (any thread; never waits) and
//! leaves a request; [`run`] runs on the home thread (the timer) and draws or puts away.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::Vec3;

/// VRG1 flags (PROTOCOLO_POSE.md): the left / right hand is in a holster now.
pub const GAME_HOLSTER_L: u32 = 1 << 3;
pub const GAME_HOLSTER_R: u32 = 1 << 4;

/// The grip counts as pressed from this (0 to 1) and as let go below `GRIP_OFF`.
const GRIP_ON: f32 = 0.60;
const GRIP_OFF: f32 = 0.35;
/// A hand counts as out of a holster only past this many times its size (no flicker at the edge).
const LEAVE: f32 = 1.25;
/// After a draw or a put-away, the next one waits this long (microseconds).
const AGAIN_US: u64 = 350_000;
/// Hands not seen for this long are forgotten (pressed grips with them).
const STALE_US: u64 = 400_000;
/// A request [`run`] has not taken in this long is dropped.
const REQUEST_US: u64 = 600_000;
/// After an instant draw, the weapon must be in the hands within this, or the game's own way is
/// used.
const CHECK_US: u64 = 400_000;

// --- The places ----------------------------------------------------------------------------------

/// A holster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    RightHip = 0,
    LeftHip = 1,
    RightShoulder = 2,
    LeftShoulder = 3,
    Chest = 4,
}

pub const PLACES: [Place; 5] = [
    Place::RightHip,
    Place::LeftHip,
    Place::RightShoulder,
    Place::LeftShoulder,
    Place::Chest,
];

impl Place {
    pub fn name(self) -> &'static str {
        match self {
            Place::RightHip => "right hip",
            Place::LeftHip => "left hip",
            Place::RightShoulder => "right shoulder",
            Place::LeftShoulder => "left shoulder",
            Place::Chest => "chest",
        }
    }

    /// For the screen.
    pub fn nombre(self) -> &'static str {
        match self {
            Place::RightHip => "cadera derecha",
            Place::LeftHip => "cadera izquierda",
            Place::RightShoulder => "hombro derecho",
            Place::LeftShoulder => "hombro izquierdo",
            Place::Chest => "pecho",
        }
    }

    /// The centre (metres from the eyes: right, forward, up, in the body's axes; of the wrist the
    /// arm is given) and the radius, for a player of the game's size.
    fn shape(self) -> (Vec3, f32) {
        match self {
            // At the belt, a little to the side: where a hand hangs and drops onto a pistol grip.
            Place::RightHip => (Vec3::new(0.21, -0.02, -0.74), 0.17),
            Place::LeftHip => (Vec3::new(-0.21, -0.02, -0.74), 0.17),
            // The hand over the shoulder, behind the head: where a rifle's stock or a strap is.
            Place::RightShoulder => (Vec3::new(0.17, -0.15, -0.10), 0.17),
            Place::LeftShoulder => (Vec3::new(-0.17, -0.15, -0.10), 0.17),
            // Low on the chest, close to the body (a hand at work in front of the chest is further
            // out than this).
            Place::Chest => (Vec3::new(0.0, 0.10, -0.42), 0.12),
        }
    }

    /// Which hands may use it (left, right).
    fn hands(self) -> [bool; 2] {
        match self {
            Place::RightHip => [false, true],
            // Either hand: the right one across the belly, or the left one at its own side.
            Place::LeftHip | Place::RightShoulder | Place::LeftShoulder | Place::Chest => {
                [true, true]
            }
        }
    }
}

/// The holster a hand (`k`: 0 left, 1 right) is in, from where its wrist is from the eyes (body
/// axes). `was`: the one it was in (kept up to [`LEAVE`] times its size). `size` scales the
/// holsters.
pub fn place_of(rel: Vec3, k: usize, was: Option<Place>, size: f32) -> Option<Place> {
    let inside = |p: Place, grow: f32| {
        let (c, r) = p.shape();
        p.hands()[k] && (rel - c).length() <= r * size * grow
    };
    if let Some(w) = was.filter(|w| inside(*w, LEAVE)) {
        return Some(w);
    }
    // The nearest one the hand is in (they do not overlap at the default size).
    PLACES
        .iter()
        .copied()
        .filter(|p| inside(*p, 1.0))
        .min_by(|a, b| {
            let d = |p: Place| (rel - p.shape().0).length() / p.shape().1;
            d(*a)
                .partial_cmp(&d(*b))
                .unwrap_or(core::cmp::Ordering::Equal)
        })
}

// --- The gesture ---------------------------------------------------------------------------------

/// What one hand did lately.
#[derive(Clone, Copy, Debug, Default)]
struct HandState {
    place: Option<Place>,
    pressed: bool,
    seen_us: u64,
}

/// Both hands, call to call.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gesture {
    hands: [HandState; 2],
    last_us: u64,
}

/// A grip pressed in a holster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grab {
    pub place: Place,
    pub hand: usize,
}

impl Gesture {
    pub const fn new() -> Self {
        Self {
            hands: [HandState {
                place: None,
                pressed: false,
                seen_us: 0,
            }; 2],
            last_us: 0,
        }
    }

    /// One call: each hand's wrist from the eyes (body axes) and its grip (0 to 1), `None` where
    /// unknown. Returns the hands in a holster now (left, right) and a grab, if a grip was just
    /// pressed in one.
    pub fn step(
        &mut self,
        now_us: u64,
        rel: [Option<Vec3>; 2],
        grip: [Option<f32>; 2],
        size: f32,
    ) -> ([bool; 2], Option<Grab>) {
        let mut grab = None;
        let mut inside = [false; 2];
        for k in 0..2 {
            let h = &mut self.hands[k];
            let (Some(r), Some(g)) = (
                rel[k].filter(|r| r.is_finite()),
                grip[k].filter(|g| g.is_finite()),
            ) else {
                if now_us.saturating_sub(h.seen_us) > STALE_US {
                    *h = HandState::default();
                }
                continue;
            };
            // (0.9.152) Seen again after a while (the arms were the game's: a fall): a grip already
            // closed is no grab, whatever holster the hand happens to be in.
            let again = h.seen_us == 0 || now_us.saturating_sub(h.seen_us) > STALE_US;
            h.seen_us = now_us.max(1);
            h.place = place_of(r, k, h.place, size);
            let pressed = g >= if h.pressed { GRIP_OFF } else { GRIP_ON };
            let pressed_now = pressed && !h.pressed && !again;
            h.pressed = pressed;
            inside[k] = h.place.is_some();
            if let (true, Some(place)) = (pressed_now, h.place) {
                if grab.is_none() && now_us.saturating_sub(self.last_us) >= AGAIN_US {
                    grab = Some(Grab { place, hand: k });
                }
            }
        }
        if grab.is_some() {
            self.last_us = now_us;
        }
        (inside, grab)
    }
}

// --- What goes where -----------------------------------------------------------------------------

/// What kind of weapon, for its holster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Carried at a hip (pistols, revolvers, the stun gun).
    Side,
    /// Carried over a shoulder (rifles, shotguns, SMGs, machine guns, sniper rifles, heavy).
    Long,
    /// Melee weapons and what is thrown: the chest.
    Other,
}

/// The class of a weapon group's name (VIper's names for the game's groups); an unknown group
/// counts as a long gun (the game's big weapons are the ones without a name).
pub fn class_of_group(group: &str) -> Class {
    match group {
        "Pistol" | "Revolver" | "Stun gun" => Class::Side,
        "Melee" | "Thrown" => Class::Other,
        _ => Class::Long,
    }
}

/// The holsters of each class, in the order they fill.
fn places_for(c: Class) -> &'static [Place] {
    match c {
        Class::Side => &[Place::RightHip, Place::LeftHip],
        Class::Long => &[Place::RightShoulder, Place::LeftShoulder],
        Class::Other => &[Place::Chest],
    }
}

/// Which weapon (hash) sits in each holster (indexed by [`Place`]), from what the player carries
/// now (hash and class, in a steady order) and what sat where before: a weapon still carried keeps
/// its holster; a new one takes the first free one of its class, else any free one of the four
/// gun holsters (so every gun can be reached), else none.
pub fn assign(carried: &[(u32, Class)], before: [u32; 5]) -> [u32; 5] {
    let mut out = [0u32; 5];
    for (i, h) in before.iter().enumerate() {
        if *h != 0 && carried.iter().any(|(c, _)| c == h) {
            out[i] = *h;
        }
    }
    for (h, class) in carried {
        if out.contains(h) {
            continue;
        }
        let free = places_for(*class)
            .iter()
            .chain(if *class == Class::Other {
                &[][..]
            } else {
                &PLACES[..4]
            })
            .copied()
            .find(|p| out[*p as usize] == 0);
        if let Some(p) = free {
            out[p as usize] = *h;
        }
    }
    out
}

/// What a grab does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Draw(u32),
    PutAway,
    Nothing,
}

/// A grab in `place`, holding `in_hand` (0: empty hands), with the holsters `slots`.
pub fn decide(place: Place, in_hand: u32, slots: [u32; 5]) -> Act {
    let here = slots[place as usize];
    match (in_hand, here) {
        (0, 0) => Act::Nothing,
        (0, h) => Act::Draw(h),
        // Its own holster, or an empty one: away.
        (w, h) if h == w || h == 0 => Act::PutAway,
        // Another weapon's holster: swap.
        (_, h) => Act::Draw(h),
    }
}

// --- Shared between the hook calls and the home thread ------------------------------------------

/// A one-at-a-time cell: whoever does not get it skips (the hook calls never wait).
struct Cell<T> {
    busy: AtomicBool,
    v: UnsafeCell<T>,
}

// SAFETY: access only through `with`, which lets one caller in at a time.
unsafe impl<T: Send> Sync for Cell<T> {}

impl<T> Cell<T> {
    const fn new(v: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            v: UnsafeCell::new(v),
        }
    }
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: we hold `busy`.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        Some(r)
    }
}

static GESTURE: Cell<Gesture> = Cell::new(Gesture::new());
/// The hands in a holster now, as VRG1 flags; with the time (ms, low 32 bits) they were set.
static FLAGS: AtomicU64 = AtomicU64::new(0);
/// The last grab: when (us; 0 = none waiting) and what (`GRAB_CODE`).
static GRAB_AT: AtomicU64 = AtomicU64::new(0);
/// place + 1 (0 = none) | hand << 8.
static GRAB_CODE: AtomicU32 = AtomicU32::new(0);
static ON: AtomicBool = AtomicBool::new(true);
static INSTANT: AtomicBool = AtomicBool::new(true);
/// Also the game's own draws and put-aways (the weapon wheel, scripts) are made instant: the
/// game's draw animation moves the arms the mod poses and breaks the body.
static INSTANT_ALL: AtomicBool = AtomicBool::new(false);
static SIZE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0
/// Counts for the log.
static GRABS: AtomicU32 = AtomicU32::new(0);

/// The settings: `holster` (on/off), `holster_instant` (no draw animation), `holster_size`;
/// `instant_all` (`instant_draw`): every weapon change of the player without its animation.
pub fn configure_all(instant_all: bool) {
    INSTANT_ALL.store(instant_all, Ordering::Relaxed);
}

pub fn configure(on: bool, instant: bool, size: f32) {
    ON.store(on, Ordering::Relaxed);
    INSTANT.store(instant, Ordering::Relaxed);
    SIZE.store(size.to_bits(), Ordering::Relaxed);
    if !on {
        FLAGS.store(0, Ordering::Relaxed);
    }
}

pub fn settings_line() -> String {
    alloc::format!(
        "holster={} holster_instant={} holster_size={} instant_draw={}",
        ON.load(Ordering::Relaxed),
        INSTANT.load(Ordering::Relaxed),
        f32::from_bits(SIZE.load(Ordering::Relaxed)),
        INSTANT_ALL.load(Ordering::Relaxed)
    )
}

/// On a hook call with the arms' goals: each hand's wrist goal and the eyes, in the ped's axes
/// from its origin (as `pose::set_goals` gets them), and each grip.
pub fn observe(now_us: u64, goals: [Option<Vec3>; 2], eyes: Vec3, grip: [Option<f32>; 2]) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let size = f32::from_bits(SIZE.load(Ordering::Relaxed));
    let rel = goals.map(|g| g.map(|g| g - eyes));
    let Some((inside, grab)) = GESTURE.with(|g| g.step(now_us, rel, grip, size)) else {
        return;
    };
    let flags =
        if inside[0] { GAME_HOLSTER_L } else { 0 } | if inside[1] { GAME_HOLSTER_R } else { 0 };
    FLAGS.store(u64::from(flags) | (now_us / 1000) << 32, Ordering::Relaxed);
    if let Some(g) = grab {
        GRAB_CODE.store(
            (g.place as u32 + 1) | (g.hand as u32) << 8,
            Ordering::Relaxed,
        );
        GRAB_AT.store(now_us, Ordering::Release);
        GRABS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whether that hand is in a holster now.
pub fn inside(now_us: u64, k: usize) -> bool {
    flags(now_us)
        & if k == 0 {
            GAME_HOLSTER_L
        } else {
            GAME_HOLSTER_R
        }
        != 0
}

/// The VRG1 flags for the host now (none once the hands have not been seen for a while).
pub fn flags(now_us: u64) -> u32 {
    let f = FLAGS.load(Ordering::Relaxed);
    if (now_us / 1000).saturating_sub(f >> 32) > STALE_US / 1000 {
        return 0;
    }
    f as u32 & (GAME_HOLSTER_L | GAME_HOLSTER_R)
}

// --- In a vehicle ---------------------------------------------------------------------------------

/// `veh_draw`.
static CAR_DRAW: AtomicBool = AtomicBool::new(false);
/// What the left grip asks for in a vehicle: 0 nothing yet, 1 the gun in the hand, 2 put away.
static CAR_WANT: AtomicU32 = AtomicU32::new(0);
/// When the hooks last saw the left grip in a vehicle (us).
static CAR_SEEN: AtomicU64 = AtomicU64::new(0);

pub fn configure_car(on: bool) {
    CAR_DRAW.store(on, Ordering::Relaxed);
}

/// The grip held (`was`: before this look), with a gap so it does not flicker.
pub fn car_held(was: bool, grip: f32) -> bool {
    grip >= if was { GRIP_OFF } else { GRIP_ON }
}

/// On a hook call with the player in a vehicle: the left grip takes the sidearm in the hand and
/// letting go puts it away. The body's holsters rest there (the hands are at the wheel).
pub fn in_car(now_us: u64, grip: Option<f32>) {
    clear();
    if !CAR_DRAW.load(Ordering::Relaxed) {
        return;
    }
    let Some(grip) = grip else { return };
    let was = CAR_WANT.load(Ordering::Relaxed);
    let held = car_held(was == 1, grip);
    // A grip never pressed in this vehicle asks for nothing (a scene's own gun is left alone).
    let want = if held {
        1
    } else if was == 1 {
        2
    } else {
        was
    };
    CAR_WANT.store(want, Ordering::Relaxed);
    CAR_SEEN.store(now_us, Ordering::Relaxed);
}

/// Whether the left grip holds the gun in a vehicle now.
pub fn car_gun(now_us: u64) -> bool {
    CAR_WANT.load(Ordering::Relaxed) == 1
        && now_us.saturating_sub(CAR_SEEN.load(Ordering::Relaxed)) < STALE_US
}

/// The sidearm the grip takes in a vehicle: the right hip's, else the left hip's, else the first
/// one carried.
pub fn car_sidearm(slots: [u32; 5], carried: &[(u32, Class)]) -> Option<u32> {
    let side = |h: u32| carried.iter().any(|(c, k)| *c == h && *k == Class::Side);
    [slots[0], slots[1]]
        .into_iter()
        .find(|h| *h != 0 && side(*h))
        .or_else(|| {
            carried
                .iter()
                .find(|(_, k)| *k == Class::Side)
                .map(|(h, _)| *h)
        })
}

/// No hands (VR off, in a vehicle, ...): nothing is in a holster.
pub fn clear() {
    FLAGS.store(0, Ordering::Relaxed);
    GESTURE.with(|g| *g = Gesture::new());
}

/// A test without the controllers (Ctrl+Alt+H; Ctrl+Shift+numpad chords never arrive: Windows lets go of Shift on a numpad key with Num Lock on): a grab at the next holster in turn (right
/// hand; the left hip and shoulder with the left), as if the grip were pressed there. Returns it.
pub fn test_grab(now_us: u64) -> Place {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let place = PLACES[NEXT.fetch_add(1, Ordering::Relaxed) as usize % PLACES.len()];
    let hand = usize::from(place.hands()[1]);
    GRAB_CODE.store((place as u32 + 1) | (hand as u32) << 8, Ordering::Relaxed);
    GRAB_AT.store(now_us.max(1), Ordering::Release);
    place
}

/// The grab waiting for [`run`], if fresh; taken.
fn take_grab(now_us: u64) -> Option<Grab> {
    let at = GRAB_AT.swap(0, Ordering::Acquire);
    if at == 0 || now_us.saturating_sub(at) > REQUEST_US {
        return None;
    }
    let code = GRAB_CODE.load(Ordering::Relaxed);
    let place = *PLACES.get(((code & 0xFF) as usize).checked_sub(1)?)?;
    Some(Grab {
        place,
        hand: (code >> 8) as usize & 1,
    })
}

// --- The home thread -----------------------------------------------------------------------------

/// What the home thread remembers.
struct Home {
    slots: [u32; 5],
    /// An instant draw still to be checked: the weapon (0 = empty hands), when it was asked.
    check: Option<(u32, u64, u32)>,
    /// Weapon hash -> class and name, from the game's list (rebuilt when a weapon is missing
    /// from it). Only weapons with a known group: the game's list also has items that cannot be
    /// held (0.9.73's test drew two such and the game put them away at once).
    classes: Vec<(u32, Class, String)>,
    /// A draw waiting for the hands to be empty (a swap: the old weapon is put away the game's
    /// way first, as the instant way drops it): the weapon and since when.
    pending: Option<(u32, u64)>,
    /// Until then (us) the game's own changes are not cut short: one of ours is under way (the
    /// game's draw of a swap passes through empty hands).
    quiet_until: u64,
    classes_at: u64,
    draws: u32,
    put_aways: u32,
    instant_ok: u32,
    fallbacks: u32,
    /// The weapon in the hands as the last timer call saw it (`u32::MAX`: not seen yet).
    seen: u32,
    /// Draws and put-aways the game began itself (weapon wheel, scripts) made instant.
    cut: u32,
    /// In a vehicle: draws tried since the grip was pressed, and when the next may be.
    car_tries: u32,
    car_next: u64,
    /// Until when a gun the game brings out after the grip is let go is put away too.
    car_away_us: u64,
}

static HOME: Cell<Home> = Cell::new(Home {
    slots: [0; 5],
    check: None,
    classes: Vec::new(),
    classes_at: 0,
    quiet_until: 0,
    pending: None,
    draws: 0,
    put_aways: 0,
    instant_ok: 0,
    fallbacks: 0,
    seen: u32::MAX,
    cut: 0,
    car_tries: 0,
    car_next: 0,
    car_away_us: 0,
});

/// For the diag line.
pub fn describe() -> String {
    HOME.with(|h| {
        let names: Vec<String> = PLACES
            .iter()
            .map(|p| alloc::format!("{} {:#x}", p.name(), h.slots[*p as usize]))
            .collect();
        alloc::format!(
            "holsters: {} grabs, {} drawn, {} put away (instant {}, the game's way {}); the game's own changes made instant {} | {}",
            GRABS.load(Ordering::Relaxed),
            h.draws,
            h.put_aways,
            h.instant_ok,
            h.fallbacks,
            h.cut,
            names.join(", ")
        )
    })
    .unwrap_or_default()
}

mod game {
    use super::*;
    use viper::{Game, Weapon};
    use viper_rt::engine;
    use viper_rt::layout::game as g;

    /// The ped's empty hands as an inventory item (VIper's `HANDS`).
    const HANDS: u32 = 0x5595_784F;
    const UNARMED: u32 = 0xA271_9263;
    /// `EquipSlots_Set(slots, key16*, u32 idx, u8 1, u8 0)`: puts the item in a hand's slot and
    /// attaches its model (the engine's own animation-free equip calls it first, 0x4A584B0).
    const SLOT_SET: viper_rt::layout::Site = viper_rt::layout::Site {
        name: "EQUIP_SLOTS_SET",
        rva: 0x01A4_1F10,
        bytes: &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xC5, 0xF8, 0x10, 0x02, 0x44, 0x89, 0xC0, 0x48,
            0x89, 0xD7,
        ],
    };
    /// The EquipReq's mode (u32 at 0x28): 1 or 2 put the item in the hand at once, without the
    /// animated scheduler (0x11396E0 skips 0x1D86450; 0x535F10 applies the steps at once).
    const REQ_MODE: usize = 0x28;

    /// The address of a game function whose first bytes are as VIper's layout says.
    fn site(s: viper_rt::layout::Site) -> Option<usize> {
        let at = viper_rt::link::game_base() + s.rva as usize;
        // SAFETY: inside the game's image; only read.
        let same = !s.bytes.is_empty()
            && (0..s.bytes.len())
                .all(|i| unsafe { core::ptr::read((at + i) as *const u8) } == s.bytes[i]);
        same.then_some(at)
    }

    #[repr(C, align(16))]
    struct Req([u8; 0x30]);

    /// Puts the inventory item of `hash` in the ped's hands at once (no draw animation), the way
    /// `stage` says: 1 = the game's equip request (as VIper's draw) with the mode at 0x28 set to
    /// 1; 2 = the same with the first field 0 (as the engine's own instant equip); 3 = the hand's
    /// slot set first, then 2. Whether it took is checked a moment later.
    unsafe fn equip_now(ped: usize, hash: u32, stage: u32) -> bool {
        type IdFn = extern "C" fn(u32) -> usize;
        type RequestFn = extern "C" fn(usize, *const u8, u32, *mut u8) -> u8;
        type SlotFn = extern "C" fn(usize, *const u8, u32, u8, u8) -> usize;
        let (Some(equip_of), Some(wm_of), Some(request)) = (
            site(g::EQUIP_COMPONENT),
            site(g::PED_WEAPON_MGR_COMPONENT),
            site(g::EQUIP_REQUEST),
        ) else {
            return false;
        };
        let inv = engine::inventory(ped);
        if inv == 0 {
            return false;
        }
        let Some(item) = engine::find_items(inv, hash).first().copied() else {
            return false;
        };
        let key = (item + g::inventory::ITEM_KEY) as *const u8;
        let id = engine::entity_id(ped);
        let equip = core::mem::transmute::<usize, IdFn>(equip_of)(id);
        let wm = core::mem::transmute::<usize, IdFn>(wm_of)(id);
        if equip == 0 || wm == 0 {
            return false;
        }
        if engine::weapons_enabled(ped) == Some(false) {
            engine::enable_weapons(ped);
        }
        if stage >= 3 {
            let Some(set) = site(SLOT_SET) else {
                return false;
            };
            core::mem::transmute::<usize, SlotFn>(set)(
                wm + g::WEAPON_MGR_EQUIP_SLOTS,
                key,
                0,
                1,
                0,
            );
        }
        let mut req = Req([0; 0x30]);
        let first: u32 = if stage >= 2 {
            0
        } else if core::ptr::read((wm + g::WEAPON_MGR_EQUIP_MODE) as *const u8) & 0x10 != 0 {
            1
        } else {
            2
        };
        req.0[0..4].copy_from_slice(&first.to_le_bytes());
        req.0[4..8].copy_from_slice(&3u32.to_le_bytes());
        req.0[0x0D] = 1;
        req.0[0x0E] = 1;
        req.0[REQ_MODE..REQ_MODE + 4].copy_from_slice(&1u32.to_le_bytes());
        core::mem::transmute::<usize, RequestFn>(request)(
            equip + g::inventory::EQUIP_TARGET,
            key,
            0,
            req.0.as_mut_ptr(),
        ) != 0
    }

    /// A weapon's group name straight from its WeaponInfo (`*(info+0x10)+0x2C`, as the engine
    /// reads it at 0x2563994); `None` when its info is not loaded, `Some("")` for a group VIper
    /// has no name for. The group hash comes along for the log.
    unsafe fn group_of(hash: u32) -> Option<(u32, u32, &'static str)> {
        type FindFn = extern "C" fn(u32) -> usize;
        let find = site(g::WEAPON_INFO_FIND)?;
        let info = core::mem::transmute::<usize, FindFn>(find)(hash);
        if info == 0 {
            return None;
        }
        let shared = core::ptr::read_unaligned((info + g::WEAPON_INFO_WEAPON) as *const usize);
        let base = if engine::plausible(shared) {
            shared
        } else {
            info
        };
        let data = core::ptr::read_unaligned((base + g::WEAPON_INFO_DATA) as *const usize);
        if !engine::plausible(data) {
            return None;
        }
        let group = core::ptr::read_unaligned((data + g::WEAPON_DATA_GROUP) as *const u32);
        let kind = core::ptr::read_unaligned((data + g::WEAPON_DATA_CARRY_KIND) as *const u32);
        let name = g::WEAPON_GROUPS
            .iter()
            .find(|(h, _)| *h == group)
            .map_or("", |(_, n)| *n);
        Some((group, kind, name))
    }

    /// The class of a weapon the player can hold; `None` for an item without a named group
    /// (binoculars, a flashlight, a fishing rod: the inventory has them as weapons too).
    fn class_of(h: &mut Home, hash: u32, now_us: u64, g: &Game<'_>) -> Option<Class> {
        // Names for the log, from the game's list (rebuilt at most once a second).
        if !h.classes.iter().any(|(x, _, _)| *x == hash)
            && (h.classes.is_empty() || now_us.saturating_sub(h.classes_at) > 1_000_000)
        {
            h.classes = g
                .weapons()
                .iter()
                .map(|m| (m.weapon.hash(), class_of_group(&m.group), m.label()))
                .collect();
            h.classes_at = now_us;
        }
        // SAFETY: a lookup the game itself does; only read.
        let (_, kind, name) = unsafe { group_of(hash) }?;
        match (name, kind) {
            ("", 2) => Some(Class::Side),
            ("", 1 | 3) => Some(Class::Long),
            ("", _) => None,
            (n, _) => Some(class_of_group(n)),
        }
    }

    fn name_of(h: &Home, hash: u32) -> String {
        h.classes.iter().find(|(x, _, _)| *x == hash).map_or_else(
            || alloc::format!("{hash:#x}"),
            |(_, _, n)| alloc::format!("{n} {hash:#x}"),
        )
    }

    /// The weapons the player carries (no empty hands), in a steady order, with their classes.
    unsafe fn carried(h: &mut Home, ped: usize, now_us: u64, g: &Game<'_>) -> Vec<(u32, Class)> {
        let inv = engine::inventory(ped);
        if inv == 0 {
            return Vec::new();
        }
        let mut hashes: Vec<u32> = engine::item_hashes(inv)
            .into_iter()
            .filter(|x| {
                *x != HANDS
                    && *x != UNARMED
                    && !g::HIDDEN_WEAPONS.contains(x)
                    && engine::weapon_exists(*x)
            })
            .collect();
        hashes.sort_unstable();
        // (0.9.152) Only what the game lets the player take now: the inventory's map also has the
        // long guns the player owns but does not carry (the game itself does not find those), and
        // one of them over the shoulder could never be drawn, in the place of the one carried.
        let owned = hashes.len();
        let at_hand: Vec<u32> = hashes
            .iter()
            .copied()
            .filter(|x| engine::find_item(inv, *x) != 0)
            .collect();
        let hashes = if at_hand.is_empty() && owned > 0 {
            hashes
        } else {
            at_hand
        };
        hashes
            .into_iter()
            .filter_map(|x| class_of(h, x, now_us, g).map(|c| (x, c)))
            .collect()
    }

    /// For the log: what the player carries and in which group.
    unsafe fn carried_line(h: &Home, ped: usize) -> String {
        let inv = engine::inventory(ped);
        if inv == 0 {
            return String::from("no inventory");
        }
        let all: Vec<String> = engine::item_hashes(inv)
            .into_iter()
            .filter(|x| *x != HANDS && *x != UNARMED && engine::weapon_exists(*x))
            .map(|x| {
                (
                    x,
                    if engine::find_item(inv, x) == 0 {
                        " (not at hand)"
                    } else {
                        ""
                    },
                )
            })
            .map(|(x, far)| match group_of(x) {
                Some((gh, kind, n)) => alloc::format!(
                    "{} [{} kind {kind}]{far}",
                    name_of(h, x),
                    if n.is_empty() {
                        alloc::format!("{gh:#x}")
                    } else {
                        String::from(n)
                    }
                ),
                None => alloc::format!("{} [not loaded]{far}", name_of(h, x)),
            })
            .collect();
        all.join(", ")
    }

    /// On the home thread (the timer): does a waiting grab. Returns a line for the log (also the
    /// counts every 30 s while grabs come).
    pub fn run(g: &Game<'_>, now_us: u64) -> Option<String> {
        static REPORTED: AtomicU64 = AtomicU64::new(0);
        if let Some(line) = run_car(g, now_us) {
            return Some(line);
        }
        if let Some(line) = run_grab(g, now_us) {
            return Some(line);
        }
        let n = u64::from(GRABS.load(Ordering::Relaxed));
        let r = REPORTED.load(Ordering::Relaxed);
        if n != r & 0xFFFF && now_us / 1000 >= (r >> 16) + 30_000 {
            REPORTED.store(n & 0xFFFF | (now_us / 1000) << 16, Ordering::Relaxed);
            return Some(alloc::format!("vr {}", describe()));
        }
        None
    }

    /// In a vehicle ([`in_car`]): the gun in the hand as the grip asks.
    /// See `Home::car_away_us`.
    const CAR_AWAY_US: u64 = 3_000_000;

    fn run_car(g: &Game<'_>, now_us: u64) -> Option<String> {
        let want = CAR_WANT.load(Ordering::Relaxed);
        if !CAR_DRAW.load(Ordering::Relaxed) || want == 0 {
            return None;
        }
        if now_us.saturating_sub(CAR_SEEN.load(Ordering::Relaxed)) > STALE_US {
            // Out of the vehicle, or VR off: forgotten.
            CAR_WANT.store(0, Ordering::Relaxed);
            return None;
        }
        HOME.with(|h| {
            // One try at a time, each checked a moment later.
            if now_us < h.car_next {
                return None;
            }
            let me = g.player().ok()?;
            let ped = engine::local_ped();
            if ped == 0 {
                return None;
            }
            let held = me.weapon_in_hand().ok().flatten().map_or(0, |w| w.hash());
            if want == 2 {
                // Watched for a moment: the game may be changing guns right now (an empty clip),
                // with nothing in the hand yet, and would bring the other one out.
                h.car_tries = 0;
                if h.car_away_us == 0 {
                    h.car_away_us = now_us + CAR_AWAY_US;
                }
                if held == 0 {
                    if now_us > h.car_away_us {
                        h.car_away_us = 0;
                        CAR_WANT.store(0, Ordering::Relaxed);
                    }
                    return None;
                }
                h.car_next = now_us + 1_000_000;
                h.quiet_until = now_us + 2_500_000;
                h.seen = 0;
                let r = me.holster_weapon();
                return Some(alloc::format!(
                    "vr car gun: grip let go: {} put away -> {r:?}",
                    name_of(h, held)
                ));
            }
            h.car_away_us = 0;
            if held != 0 {
                if h.car_tries != 0 {
                    let line = alloc::format!(
                        "vr car gun: {} in the hand after {} tries",
                        name_of(h, held),
                        h.car_tries
                    );
                    h.car_tries = 0;
                    return Some(line);
                }
                return None;
            }
            if h.car_tries >= 3 {
                return None;
            }
            // SAFETY: the local player's ped, on the home thread.
            let carried = unsafe { carried(h, ped, now_us, g) };
            h.slots = assign(&carried, h.slots);
            let Some(gun) = car_sidearm(h.slots, &carried) else {
                h.car_tries = 3;
                return Some(String::from("vr car gun: no sidearm carried"));
            };
            h.car_tries += 1;
            h.car_next = now_us + 1_500_000;
            h.quiet_until = now_us + 2_500_000;
            h.seen = gun;
            // The game's own way only: seated, the instant ones dropped the gun for good.
            let r = me.select_weapon(Weapon::from_hash(gun));
            Some(alloc::format!(
                "vr car gun: grip: draw {} -> {r:?}",
                name_of(h, gun)
            ))
        })
        .flatten()
    }

    fn run_grab(g: &Game<'_>, now_us: u64) -> Option<String> {
        if !ON.load(Ordering::Relaxed) {
            return None;
        }
        HOME.with(|h| {
            let me = g.player().ok()?;
            let ped = viper_rt::engine::local_ped();
            // An instant draw that did not happen: the game's own way.
            if let Some((want, at, stage)) = h.check {
                if now_us.saturating_sub(at) >= CHECK_US {
                    h.check = None;
                    h.quiet_until = now_us + 2_500_000;
                    let now = me.weapon_in_hand().ok().flatten().map_or(0, |w| w.hash());
                    if now == want {
                        h.instant_ok += 1;
                        return Some(alloc::format!(
                            "vr holster: the instant change to {} took (way {stage})",
                            name_of(h, want)
                        ));
                    } else if stage < 3 && want != 0 && now == 0 && ped != 0 {
                        // SAFETY: the local player's ped, on the home thread.
                        let ok = unsafe { equip_now(ped, if want == 0 { HANDS } else { want }, stage + 1) };
                        if ok {
                            h.check = Some((want, now_us, stage + 1));
                        }
                        return Some(alloc::format!(
                            "vr holster: way {stage} did not change the hands to {} (they hold {}); way {}: {ok}",
                            name_of(h, want),
                            name_of(h, now),
                            stage + 1
                        ));
                    } else {
                        h.fallbacks += 1;
                        let r = if want == 0 {
                            me.holster_weapon()
                        } else {
                            me.select_weapon(Weapon::from_hash(want))
                        };
                        return Some(alloc::format!(
                            "vr holster: the instant change to {want:#x} did not happen (hands hold {now:#x}); the game's way: {r:?}"
                        ));
                    }
                }
            }
            let held = me.weapon_in_hand().ok().flatten().map_or(0, |w| w.hash());
            let was = core::mem::replace(&mut h.seen, held);
            // The game began a change itself (no grab, no change of ours being checked): made
            // instant, so its animation never moves the arms.
            if INSTANT_ALL.load(Ordering::Relaxed)
                && was == 0
                && held != 0
                && h.check.is_none()
                && now_us >= h.quiet_until
                && GRAB_AT.load(Ordering::Acquire) == 0
                && ped != 0
            {
                // SAFETY: the local player's ped, on the home thread.
                let ok = unsafe { equip_now(ped, held, 1) };
                if ok {
                    h.cut += 1;
                    h.check = Some((held, now_us, 1));
                }
                return Some(alloc::format!(
                    "vr holster: the game changed the weapon {was:#x} -> {held:#x}; made instant: {ok}"
                ));
            }
            if let Some((w, since)) = h.pending {
                if held == 0 && ped != 0 && h.check.is_none() {
                    h.pending = None;
                    // SAFETY: the local player's ped, on the home thread; the hands are empty.
                    let ok = unsafe { equip_now(ped, w, 1) };
                    let r = if ok { Ok(()) } else { me.select_weapon(Weapon::from_hash(w)) };
                    if ok {
                        h.check = Some((w, now_us, 1));
                    }
                    h.seen = w;
                    h.quiet_until = now_us + 2_500_000;
                    return Some(alloc::format!(
                        "vr holster: hands empty after the swap's put-away: draw {}, instant {ok} -> {r:?}",
                        name_of(h, w)
                    ));
                }
                if now_us.saturating_sub(since) > 3_000_000 {
                    h.pending = None;
                    return Some(alloc::format!("vr holster: the swap's put-away did not end in 3 s (hands hold {}); draw dropped", name_of(h, held)));
                }
            }
            let grab = take_grab(now_us)?;
            if ped == 0 {
                return None;
            }
            // SAFETY: the local player's ped, on the home thread.
            let carried = unsafe { carried(h, ped, now_us, g) };
            h.slots = assign(&carried, h.slots);
            let in_hand = me.weapon_in_hand().ok().flatten().map_or(0, |w| w.hash());
            let act = decide(grab.place, in_hand, h.slots);
            let hand = if grab.hand == 0 { "left" } else { "right" };
            let instant = INSTANT.load(Ordering::Relaxed);
            let mut how = ", the game's way";
            let (target, r) = match act {
                Act::Nothing => {
                    // SAFETY: the local player's ped, on the home thread.
                    let all = unsafe { carried_line(h, ped) };
                    return Some(alloc::format!(
                        "vr holster: {hand} hand at the {}: nothing there ({} weapons with a holster) | carried: {all}",
                        grab.place.name(),
                        carried.len()
                    ));
                }
                Act::Draw(w) if in_hand != 0 && instant => {
                    // A swap: the instant way would drop the weapon in the hands, so that one is
                    // put away the game's way and the new one drawn at once when the hands are empty.
                    h.draws += 1;
                    h.pending = Some((w, now_us));
                    how = ", swap: the game's put-away, then an instant draw";
                    (u32::MAX, me.holster_weapon())
                }
                Act::Draw(w) => {
                    h.draws += 1;
                    // SAFETY: as above; the hands are empty here when `instant`.
                    let r = if instant && unsafe { equip_now(ped, w, 1) } {
                        how = ", instant (way 1)";
                        Ok(())
                    } else {
                        me.select_weapon(Weapon::from_hash(w))
                    };
                    (w, r)
                }
                Act::PutAway => {
                    // The game's way: an instant put-away drops the weapon (fundas3).
                    h.put_aways += 1;
                    (0, me.holster_weapon())
                }
            };
            let carried_now = unsafe { carried_line(h, ped) };
            if instant && r.is_ok() && target != 0 && target != u32::MAX {
                h.check = Some((target, now_us, 1));
            }
            h.seen = if target == u32::MAX { in_hand } else { target };
            h.quiet_until = now_us + 2_500_000;
            // No notice on screen (the buzz says it in the headset); the log says what.
            let slots: Vec<String> = PLACES
                .iter()
                .filter(|p| h.slots[**p as usize] != 0)
                .map(|p| alloc::format!("{}: {}", p.name(), name_of(h, h.slots[*p as usize])))
                .collect();
            Some(alloc::format!(
                "vr holster: {hand} hand at the {}: {} (held {}){} -> {r:?} | {} | carried: {carried_now}",
                grab.place.name(),
                match act {
                    Act::Draw(w) => alloc::format!("draw {}", name_of(h, w)),
                    Act::PutAway => String::from("put away"),
                    Act::Nothing => String::from("nothing"),
                },
                name_of(h, in_hand),
                how,
                slots.join(", ")
            ))
        })
        .flatten()
    }
}

pub use game::run;

/// Starts the holsters' own timer (once per copy of the mod): it runs whether VR is on or off,
/// as the game's own weapon changes are cut short in any case and the test grab must work
/// without the headset.
pub fn start(g: &viper::Game<'_>) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = g.every(1, |g| {
        if let Some(line) = run(g, viper_rt::sys::now_us()) {
            viper::log!("{line}");
        }
        Ok(viper::Flow::Continue)
    });
    viper::log!("vr holster: timer started");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    #[test]
    fn each_place_is_found_at_its_centre_by_the_hands_it_takes() {
        for p in PLACES {
            let (c, _) = p.shape();
            for k in 0..2 {
                let got = place_of(c, k, None, 1.0);
                assert_eq!(got, p.hands()[k].then_some(p), "{p:?} hand {k}");
            }
        }
    }

    #[test]
    fn hands_at_work_are_in_no_holster() {
        // Aiming in front, hands at the sides, hands raised, the hand at the face.
        for rel in [
            v(0.1, 0.45, -0.25),
            v(0.3, 0.0, -0.45),
            v(0.25, 0.2, 0.2),
            v(0.05, 0.12, -0.08),
            v(0.0, 0.3, -0.35),
        ] {
            for k in 0..2 {
                assert_eq!(place_of(rel, k, None, 1.0), None, "{rel:?}");
            }
        }
    }

    #[test]
    fn the_edge_does_not_flicker() {
        let (c, r) = Place::RightHip.shape();
        let edge = c + v(r * 1.1, 0.0, 0.0);
        assert_eq!(place_of(edge, 1, None, 1.0), None);
        assert_eq!(
            place_of(edge, 1, Some(Place::RightHip), 1.0),
            Some(Place::RightHip)
        );
        assert_eq!(
            place_of(c + v(r * 1.3, 0.0, 0.0), 1, Some(Place::RightHip), 1.0),
            None
        );
    }

    #[test]
    fn a_grab_is_a_grip_pressed_in_a_holster_once() {
        let mut g = Gesture::new();
        let hip = Some(Place::RightHip.shape().0);
        let out = Some(v(0.3, 0.4, -0.3));
        // Grip pressed outside, then the hand goes in: no grab.
        assert_eq!(
            g.step(1_000_000, [None, out], [None, Some(0.9)], 1.0),
            ([false, false], None)
        );
        assert_eq!(
            g.step(1_030_000, [None, hip], [None, Some(0.9)], 1.0),
            ([false, true], None)
        );
        // Let go and press again inside: one grab, not repeated while held.
        assert_eq!(
            g.step(1_060_000, [None, hip], [None, Some(0.1)], 1.0).1,
            None
        );
        assert_eq!(
            g.step(1_090_000, [None, hip], [None, Some(0.7)], 1.0).1,
            Some(Grab {
                place: Place::RightHip,
                hand: 1
            })
        );
        assert_eq!(
            g.step(1_120_000, [None, hip], [None, Some(0.5)], 1.0).1,
            None
        );
        // Again too soon after: none; later: one.
        g.step(1_150_000, [None, hip], [None, Some(0.0)], 1.0);
        assert_eq!(
            g.step(1_180_000, [None, hip], [None, Some(0.9)], 1.0).1,
            None
        );
        g.step(1_500_000, [None, hip], [None, Some(0.0)], 1.0);
        assert!(g
            .step(1_530_000, [None, hip], [None, Some(0.9)], 1.0)
            .1
            .is_some());
    }

    #[test]
    fn a_grip_held_through_a_fall_is_no_grab() {
        let mut g = Gesture::new();
        let sh = Some(Place::LeftShoulder.shape().0);
        g.step(
            1_000_000,
            [None, Some(v(0.3, 0.4, -0.3))],
            [None, Some(0.9)],
            1.0,
        );
        // Not seen for a second, then in a holster with the grip still closed.
        assert_eq!(
            g.step(2_000_000, [None, sh], [None, Some(0.9)], 1.0).1,
            None
        );
        assert_eq!(
            g.step(2_030_000, [None, sh], [None, Some(0.9)], 1.0).1,
            None
        );
        g.step(2_060_000, [None, sh], [None, Some(0.0)], 1.0);
        assert!(g
            .step(2_090_000, [None, sh], [None, Some(0.9)], 1.0)
            .1
            .is_some());
    }

    #[test]
    fn the_left_hand_takes_the_left_shoulder() {
        let mut g = Gesture::new();
        let sh = Some(Place::LeftShoulder.shape().0);
        g.step(0, [sh, None], [Some(0.0), None], 1.0);
        assert_eq!(
            g.step(30_000 + AGAIN_US, [sh, None], [Some(1.0), None], 1.0),
            (
                [true, false],
                Some(Grab {
                    place: Place::LeftShoulder,
                    hand: 0
                })
            )
        );
    }

    #[test]
    fn four_guns_get_four_places_and_keep_them() {
        let (p1, p2, r1, r2, knife) = (1, 2, 3, 4, 5);
        let carried = [
            (p1, Class::Side),
            (r1, Class::Long),
            (p2, Class::Side),
            (r2, Class::Long),
            (knife, Class::Other),
        ];
        let s = assign(&carried, [0; 5]);
        assert_eq!(s, [p1, p2, r1, r2, knife]);
        // One pistol gone, another long gun taken: the others stay; the new one fills a free place.
        let r3 = 6;
        let s2 = assign(
            &[
                (p2, Class::Side),
                (r1, Class::Long),
                (r2, Class::Long),
                (r3, Class::Long),
            ],
            s,
        );
        assert_eq!(s2[Place::LeftHip as usize], p2);
        assert_eq!(s2[Place::RightShoulder as usize], r1);
        assert_eq!(s2[Place::LeftShoulder as usize], r2);
        assert_eq!(s2[Place::RightHip as usize], r3);
        assert_eq!(s2[Place::Chest as usize], 0);
    }

    #[test]
    fn three_long_guns_all_get_a_place() {
        let s = assign(
            &[(7, Class::Long), (8, Class::Long), (9, Class::Long)],
            [0; 5],
        );
        assert_eq!(s, [9, 0, 7, 8, 0]);
    }

    #[test]
    fn the_car_takes_the_sidearm() {
        let c = [(9, Class::Long), (5, Class::Side), (6, Class::Side)];
        assert_eq!(car_sidearm([6, 5, 9, 0, 0], &c), Some(6));
        assert_eq!(car_sidearm([0; 5], &c), Some(5));
        // A long gun that sits at a hip (no room at the shoulders) is not taken.
        assert_eq!(car_sidearm([9, 0, 0, 0, 0], &c[..1]), None);
        assert!(!car_held(false, 0.5) && car_held(true, 0.5) && !car_held(true, 0.3));
    }

    #[test]
    fn grabs_draw_put_away_and_swap() {
        let slots = [1, 2, 3, 0, 0];
        assert_eq!(decide(Place::RightHip, 0, slots), Act::Draw(1));
        assert_eq!(decide(Place::LeftShoulder, 0, slots), Act::Nothing);
        assert_eq!(decide(Place::RightHip, 1, slots), Act::PutAway);
        assert_eq!(decide(Place::LeftShoulder, 1, slots), Act::PutAway);
        assert_eq!(decide(Place::RightShoulder, 1, slots), Act::Draw(3));
    }

    #[test]
    fn group_names_give_classes() {
        assert_eq!(class_of_group("Pistol"), Class::Side);
        assert_eq!(class_of_group("Revolver"), Class::Side);
        assert_eq!(class_of_group("Rifle"), Class::Long);
        assert_eq!(class_of_group("SMG"), Class::Long);
        assert_eq!(class_of_group(""), Class::Long);
        assert_eq!(class_of_group("Melee"), Class::Other);
    }

    #[test]
    fn the_flags_go_stale() {
        configure(true, true, 1.0);
        let hip = Some(Place::RightHip.shape().0);
        observe(
            10_000_000,
            [None, hip.map(|h| h + v(0.0, 0.0, 1.0))],
            v(0.0, 0.0, 1.0),
            [None, Some(0.0)],
        );
        assert_eq!(flags(10_100_000), GAME_HOLSTER_R);
        assert_eq!(flags(11_000_000), 0);
    }
}
