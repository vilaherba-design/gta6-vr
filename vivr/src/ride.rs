//! What the player rides and whether the parachute is open, for the host's controls (0.9.177): in
//! an aircraft the left stick flies and the triggers give power, on a motorbike or a bicycle the
//! body's lean is the stick's ahead and back, and with the parachute open the triggers brake.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper_rt::command::{self as raw, Args};

use crate::memok::readable;

/// VRG1 flags (host 0.5.40): in an aircraft; the parachute is open; the game has the player
/// crouched (its own doing, no button does it), so B stands up.
pub const GAME_FLYING: u32 = 1 << 14;
pub const GAME_CHUTE: u32 = 1 << 15;
pub const GAME_DUCKED: u32 = 1 << 24;

const FRESH_US: u64 = 350_000;
const CHUTE_EVERY_US: u64 = 200_000;

/// A vehicle's model (from the entity), its kind and the vehicle type in it. The game's own
/// IS_THIS_MODEL_A_PLANE / _HELI / _BIKE / _BICYCLE compare just these (build 1.0.2.1).
const ENTITY_MODEL: usize = 0x20;
const MODEL_KIND: usize = 0x99;
const KIND_VEHICLE: u8 = 5;
const VEHICLE_TYPE: usize = 0x1DC;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ride {
    Other,
    Flying,
    Bike,
}

pub fn ride_of(vehicle_type: u32) -> Ride {
    match vehicle_type {
        // A plane, a helicopter, a blimp.
        1 | 5 | 6 => Ride::Flying,
        // A motorbike, a bicycle.
        7 | 8 => Ride::Bike,
        _ => Ride::Other,
    }
}

/// Outside the game (the tests) the check cannot be asked.
fn can_read(at: usize, len: usize) -> bool {
    cfg!(test) || readable(at, len)
}

/// What the vehicle is (`Other` when it cannot be read).
pub fn of(veh: usize) -> Ride {
    if veh == 0 || !can_read(veh + ENTITY_MODEL, 8) {
        return Ride::Other;
    }
    // SAFETY: just checked readable, as is the model below.
    let model = unsafe { core::ptr::read_volatile((veh + ENTITY_MODEL) as *const usize) };
    if model == 0 || !can_read(model + MODEL_KIND, 1) || !can_read(model + VEHICLE_TYPE, 4) {
        return Ride::Other;
    }
    // SAFETY: as above.
    unsafe {
        if core::ptr::read_volatile((model + MODEL_KIND) as *const u8) & 7 != KIND_VEHICLE {
            return Ride::Other;
        }
        ride_of(core::ptr::read_volatile(
            (model + VEHICLE_TYPE) as *const u32,
        ))
    }
}

/// How far the body leans before it counts, and where the push is whole (m).
const LEAN_FROM: f32 = 0.06;
const LEAN_FULL: f32 = 0.20;

/// The left stick's ahead (+) or back (-) for the headset `ahead` metres before its seat place.
pub fn lean_push(ahead: f32) -> f32 {
    if !ahead.is_finite() {
        return 0.0;
    }
    let past = ((ahead.abs() - LEAN_FROM) / (LEAN_FULL - LEAN_FROM)).clamp(0.0, 1.0);
    if ahead < 0.0 {
        -past
    } else {
        past
    }
}

static LEAN_ON: AtomicBool = AtomicBool::new(true);
static FLYING_US: AtomicU64 = AtomicU64::new(0);
static DUCKED_US: AtomicU64 = AtomicU64::new(0);
static CHUTE_US: AtomicU64 = AtomicU64::new(0);
static CHUTE_LOOKED_US: AtomicU64 = AtomicU64::new(0);
static CHUTE_KNOWN: AtomicU32 = AtomicU32::new(0);

pub fn set_lean(on: bool) {
    LEAN_ON.store(on, Ordering::Relaxed);
}

pub fn lean_on() -> bool {
    LEAN_ON.load(Ordering::Relaxed)
}

static CHUTE_TURNS: AtomicBool = AtomicBool::new(true);

pub fn set_chute_turns(on: bool) {
    CHUTE_TURNS.store(on, Ordering::Relaxed);
}

/// Whether the view turns with the body under the parachute.
pub fn chute_turns() -> bool {
    CHUTE_TURNS.load(Ordering::Relaxed)
}

/// How fast (rad/s) the view comes round to where the body under the parachute faces.
const ROUND_RATE: f32 = 0.7;

/// The view's heading, a step of `dt` seconds nearer the body's.
pub fn come_round(view: f32, body: f32, dt: f32) -> f32 {
    let far = crate::wrap_angle(body - view);
    let most = ROUND_RATE * dt.max(0.0);
    view + far.clamp(-most, most)
}

fn mark(at: &AtomicU64, on: bool, now_us: u64) {
    at.store(if on { now_us } else { 0 }, Ordering::Relaxed);
}

fn fresh(at: &AtomicU64, now_us: u64) -> bool {
    let t = at.load(Ordering::Relaxed);
    t != 0 && now_us.saturating_sub(t) < FRESH_US
}

/// Each call: whether the player sits in an aircraft.
pub fn set_flying(on: bool, now_us: u64) {
    mark(&FLYING_US, on, now_us);
}

pub fn flying(now_us: u64) -> bool {
    fresh(&FLYING_US, now_us)
}

/// The parachute is opening or open.
pub fn chute(now_us: u64) -> bool {
    fresh(&CHUTE_US, now_us)
}

/// Each call on foot: whether the game has the player crouched.
pub fn set_ducked(on: bool, now_us: u64) {
    mark(&DUCKED_US, on, now_us);
}

/// `GET_PED_PARACHUTE_STATE(Handle ped) -> int` (push rsi; sub rsp, 0x30; cmp dword [rcx+0x10], 0;
/// mov rsi, rcx): -1 none, 0 falling with it closed, 1 opening, 2 open, 3 lost.
const CHUTE_RVA: usize = 0x04BC_D4C0;
const CHUTE_CODE: [u8; 13] = [
    0x56, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78,
];

/// Asks, if it is time, whether the parachute is open.
///
/// # Safety
/// Inside the hook; `ped` is the live local player's ped.
pub unsafe fn look(ped: usize, on_foot: bool, now_us: u64) {
    if !on_foot {
        mark(&CHUTE_US, false, now_us);
        return;
    }
    if now_us.saturating_sub(CHUTE_LOOKED_US.load(Ordering::Relaxed)) < CHUTE_EVERY_US {
        return;
    }
    CHUTE_LOOKED_US.store(now_us, Ordering::Relaxed);
    let base = viper_rt::hooks::game_base();
    let at = base + CHUTE_RVA;
    if CHUTE_KNOWN.load(Ordering::Relaxed) == 0 {
        let ok = base != 0
            && readable(at, CHUTE_CODE.len())
            // SAFETY: just checked readable.
            && core::slice::from_raw_parts(at as *const u8, CHUTE_CODE.len()) == CHUTE_CODE;
        CHUTE_KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
        if !ok {
            viper::log!("vr ride: the parachute command is not where build 1.0.2.1 has it: off");
        }
    }
    if CHUTE_KNOWN.load(Ordering::Relaxed) != 1 {
        return;
    }
    let mut a = Args::new();
    a.push_slots(&viper_rt::engine::script_handle(ped));
    let state = raw::invoke(at, &a, 1).i32();
    mark(&CHUTE_US, state == 1 || state == 2, now_us);
}

/// The flags of this module for the host.
pub fn flags(now_us: u64) -> u32 {
    [
        (&FLYING_US, GAME_FLYING),
        (&CHUTE_US, GAME_CHUTE),
        (&DUCKED_US, GAME_DUCKED),
    ]
    .into_iter()
    .filter(|(at, _)| fresh(at, now_us))
    .fold(0, |f, (_, bit)| f | bit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_types_as_the_game_sorts_them() {
        assert_eq!([1, 5, 6].map(ride_of), [Ride::Flying; 3]);
        assert_eq!([7, 8].map(ride_of), [Ride::Bike; 2]);
        assert_eq!([0, 2, 3, 4, 9, 11, 12, 99].map(ride_of), [Ride::Other; 8]);
    }

    #[test]
    fn a_vehicle_is_read_from_its_model() {
        let mut model = [0u32; 0x80];
        model[MODEL_KIND / 4] = 0x0D << 8; // kind 5 with another bit set
        model[VEHICLE_TYPE / 4] = 5;
        let mut veh = [0usize; 8];
        veh[ENTITY_MODEL / 8] = model.as_ptr() as usize;
        assert_eq!(of(veh.as_ptr() as usize), Ride::Flying);
        model[MODEL_KIND / 4] = 0x06 << 8; // not a vehicle
        veh[ENTITY_MODEL / 8] = model.as_ptr() as usize;
        assert_eq!(of(veh.as_ptr() as usize), Ride::Other);
        assert_eq!(of(0), Ride::Other);
    }

    #[test]
    fn the_view_comes_round_to_the_chute() {
        assert!((come_round(0.0, 1.0, 0.1) - 0.07).abs() < 1e-4);
        assert!((come_round(0.0, 0.01, 0.1) - 0.01).abs() < 1e-4);
        // The short way, over the back.
        assert!((come_round(3.1, -3.1, 0.05) - 3.135).abs() < 1e-3);
        assert_eq!(come_round(0.5, 2.0, 0.0), 0.5);
    }

    #[test]
    fn the_body_leans_the_bike() {
        assert_eq!(lean_push(0.05), 0.0);
        assert_eq!(lean_push(-0.05), 0.0);
        assert!((lean_push(0.13) - 0.5).abs() < 0.01);
        assert_eq!(lean_push(0.4), 1.0);
        assert_eq!(lean_push(-0.4), -1.0);
        assert_eq!(lean_push(f32::NAN), 0.0);
    }

    #[test]
    fn the_flags_go_stale() {
        set_flying(true, 1_000_000);
        assert!(flags(1_100_000) & GAME_FLYING != 0);
        assert!(flags(1_500_000) & GAME_FLYING == 0);
        set_flying(false, 1_600_000);
        assert!(!flying(1_600_000));
    }
}
