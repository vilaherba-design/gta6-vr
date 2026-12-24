//! The player's weapons fire as fast as they should at every frame rate (`fire_rate`, on unless
//! set false).
//!
//! Taken from **Fire Rate Fix** 0.1.5 by lagman (https://github.com/kGierek/fire-rate-fix,
//! GPL-3.0-or-later), changed for this mod (24-12-2026): called from VIper's hook instead of
//! ViceHook's script, one lock, fewer log lines. Its sources, as it tells: Kerosene (MIT), VISE
//! (MIT) and VIper for where the game keeps the weapon in the hand.
//!
//! Why weapons are slower at some frame rates, and what is done about it. A weapon has a timer
//! that counts up to the gap between two shots; it fires in the first frame in which the timer is
//! there. How late that is the game works out, and then throws it away: the next wait begins at
//! nothing. So every shot is late by a part of a frame, and all of that adds up. Here the next
//! wait begins with what the last shot was late by.
//!
//! Only build 1.0.2.1 (`BUILD`): on any other nothing is read nor written.

use alloc::collections::BTreeMap;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The title's PE timestamp in build 1.0.2.1.
const BUILD: u32 = 1_794_606_036;
/// Bursts told in the log.
const TOLD: u32 = 40;

static ON: AtomicBool = AtomicBool::new(true);
static STATE: crate::Locked<State0> = crate::Locked::new(State0::new());

/// The setting `fire_rate` (default on).
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Once a hook call (any thread, never waits): does its work once for each frame of the game.
pub fn tick() {
    if viper_rt::link::game_timestamp() != BUILD {
        return;
    }
    let base = viper_rt::link::game_base() as u64;
    let line = STATE.try_with(viper_rt::sys::thread_id(), |s| {
        s.tick(&Live, base, ON.load(Ordering::Relaxed))
    });
    if let Some(Some(line)) = line {
        viper::log!("vr fire rate: {line}");
    }
}

/// The weapon in the hand.
struct Gun {
    held: u64,
    hash: u32,
    last: Option<u32>,
    pace: Pace,
    burst: Burst,
}

struct State0 {
    /// The time between two shots of every weapon that had one (s), by its hash: such a one is
    /// looked after from then on, whatever the weapon says of it later.
    gaps: BTreeMap<u32, f32>,
    gun: Option<Gun>,
    /// The last frame: the clock and its number.
    last: Option<(u32, u32)>,
    told: u32,
    wrote: bool,
}

impl State0 {
    const fn new() -> Self {
        Self {
            gaps: BTreeMap::new(),
            gun: None,
            last: None,
            told: 0,
            wrote: false,
        }
    }

    /// A line for the log, if there is something to tell.
    fn tick(&mut self, m: &impl Memory, base: u64, on: bool) -> Option<alloc::string::String> {
        let (ms, frame) = clock(m, base)?;
        let (then, _) = self.last.replace((ms, frame)).filter(|b| b.1 != frame)?;
        // Looked for in every frame: nothing is written to a weapon not in the hand now.
        let Some((held, hash, s)) = in_hand(m, base)
            .ok()
            .and_then(|(h, x)| Some((h, x, state(m, h).ok()?)))
        else {
            self.gun = None;
            return None;
        };
        if s.fits() {
            self.gaps.insert(hash, s.gap);
        }
        let Some(&gap) = self.gaps.get(&hash) else {
            self.gun = None;
            return None;
        };
        if self
            .gun
            .as_ref()
            .is_none_or(|g| (g.held, g.hash) != (held, hash))
        {
            self.gun = Some(Gun {
                held,
                hash,
                last: None,
                pace: Pace::default(),
                burst: Burst::default(),
            });
        }
        let g = self.gun.as_mut()?;
        let mut line = None;
        let over = g
            .pace
            .frame(s.times, gap, ms.wrapping_sub(then) as f32 / 1000.0);
        if let Some(over) = over.filter(|_| on) {
            let ok = m.put(s.wait, over);
            if !core::mem::replace(&mut self.wrote, true) {
                line = Some(alloc::format!(
                    "{} the shots of {hash:#010x} ({:.1} ms between two)",
                    if ok { "corrects" } else { "could NOT correct" },
                    gap * 1000.0
                ));
            }
        }
        let shot = g
            .last
            .replace(s.last)
            .filter(|&l| l != s.last && ms.wrapping_sub(s.last) < 1000)
            .map(|_| s.last);
        if let Some((rate, fps, shots)) = g.burst.frame(ms, shot, gap).filter(|_| self.told < TOLD)
        {
            self.told += 1;
            line = Some(alloc::format!(
                "{hash:#010x}: {rate:.1} shots a second at {fps:.0} frames a second, right would be {:.1} ({shots} shots, fire_rate {})",
                1.0 / gap,
                if on { "on" } else { "off" }
            ));
        }
        line
    }
}

// --- The game's memory ---------------------------------------------------------------------------

/// Somewhere to read from: the running game, or a made-up one in the tests.
trait Memory {
    /// Fills `to` with what is at `at`; whether all of it was there.
    fn copy(&self, at: u64, to: &mut [u8]) -> bool;
    /// Four bytes in a value of the game; whether they went in.
    fn put(&self, at: u64, value: f32) -> bool;

    fn exact<const N: usize>(&self, at: u64) -> Option<[u8; N]> {
        let mut to = [0; N];
        self.copy(at, &mut to).then_some(to)
    }
    fn u16(&self, at: u64) -> Option<u16> {
        self.exact(at).map(u16::from_le_bytes)
    }
    fn u32(&self, at: u64) -> Option<u32> {
        self.exact(at).map(u32::from_le_bytes)
    }
    fn u64(&self, at: u64) -> Option<u64> {
        self.exact(at).map(u64::from_le_bytes)
    }
}

/// What can be an address of something: aligned as the game aligns its objects.
fn pointer(value: u64) -> bool {
    (0x1_0000..0x7FFF_FFFE_0000).contains(&value) && value & 3 == 0
}

fn u32_in(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_in(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The running process's own memory. Windows checks the address, so a pointer that leads nowhere
/// is an answer here and not a crash.
struct Live;

type Rpm = unsafe extern "system" fn(*mut c_void, usize, *mut u8, usize, *mut usize) -> i32;
type Wpm = unsafe extern "system" fn(*mut c_void, usize, *const u8, usize, *mut usize) -> i32;

/// The exports, looked up once (0 not yet).
static RPM: AtomicUsize = AtomicUsize::new(0);
static WPM: AtomicUsize = AtomicUsize::new(0);
/// What GetCurrentProcess() always answers.
const ME: isize = -1;

fn export(cell: &AtomicUsize, name: &str) -> Option<usize> {
    let mut p = cell.load(Ordering::Relaxed);
    if p == 0 {
        p = crate::pose::kernel_proc(name)? as usize;
        cell.store(p, Ordering::Relaxed);
    }
    Some(p)
}

impl Memory for Live {
    fn copy(&self, at: u64, to: &mut [u8]) -> bool {
        if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
            return false;
        }
        let Some(p) = export(&RPM, "ReadProcessMemory") else {
            return false;
        };
        let mut got = 0;
        // SAFETY: the documented signature; from this process into a buffer of that length.
        let ok = unsafe {
            core::mem::transmute::<usize, Rpm>(p)(
                ME as *mut c_void,
                at as usize,
                to.as_mut_ptr(),
                to.len(),
                &mut got,
            )
        };
        ok != 0 && got == to.len()
    }

    fn put(&self, at: u64, value: f32) -> bool {
        let Some(p) = export(&WPM, "WriteProcessMemory") else {
            return false;
        };
        let (bytes, mut n) = (value.to_le_bytes(), 0);
        // SAFETY: the documented signature; into this process from a buffer of that length.
        let ok = unsafe {
            core::mem::transmute::<usize, Wpm>(p)(
                ME as *mut c_void,
                at as usize,
                bytes.as_ptr(),
                bytes.len(),
                &mut n,
            )
        };
        ok != 0 && n == bytes.len()
    }
}

// --- Where things are in build 1.0.2.1 -----------------------------------------------------------

/// The game's clock: `u32` ms (slower in slow motion), then the frame count.
const CLOCK: u64 = 0xABB_EF40;
/// The player's ped, and in any entity the number its components go by.
const PLAYER: u64 = 0xAB5_6E38;
const ENTITY_ID: u64 = 0x9C;
const KIND_MASK: u32 = 0x3E_0000;
const SLOT_MASK: u32 = 0x1_FFFF;
/// A kind of entity: how many components each has, a table `u16[slot][component]` and the
/// pools `{ base, stride }[component]`.
struct Kind {
    tag: u32,
    count: u64,
    table: u64,
    pools: u64,
}
const PEDS: Kind = Kind {
    tag: 0x6_0000,
    count: 0xABB_EECC,
    table: 0xABB_EED8,
    pools: 0xABB_EEE8,
};
const OBJECTS: Kind = Kind {
    tag: 0x8_0000,
    count: 0xABB_E024,
    table: 0xABB_E030,
    pools: 0xABB_E040,
};
/// The ped's component about weapons; in it the record of what is in his right hand; in that
/// the object's place in the pool of objects (`{ base, u32 stride }`).
const WEAPONS: u64 = 0x19;
const RIGHT_HAND: u64 = 0x88;
const RECORD_OBJECT: u64 = 0x18;
const OBJECT_POOL: u64 = 0xABB_E2E8;
/// The object's component, and where in it the weapon is.
const WEAPON_OBJECT: u64 = 0x1D;
const WEAPON_IN_OBJECT: u64 = 0x1F08;

/// In the weapon: its definition; in that: the hash.
const DEF: u64 = 0x28;
const DEF_HASH: u64 = 0x20;
/// In the weapon: when it last fired (`u32`, ms of the clock); shots a second and the gap
/// between two (`f32`, seconds); its timer.
const LAST: u64 = 0x11A4;
const RATE: u64 = 0x11A8;
const TIMER: u64 = 0x780;
/// In the timer, `f32` seconds: the time of the state it is in, of the one after a shot (for
/// a frame: how late the shot was), and of the one that waits for the next shot.
const TIMES: u64 = 0x30;
const WAIT: u64 = TIMES + 8;

/// The clock in ms and the number of the frame.
fn clock(m: &impl Memory, base: u64) -> Option<(u32, u32)> {
    let b = m.exact::<8>(base + CLOCK)?;
    Some((u32_in(&b, 0)?, u32_in(&b, 4)?))
}

/// Where the component of the entity `id` is, as the game's own getters find it.
fn component(m: &impl Memory, base: u64, kind: &Kind, id: u32, number: u64) -> Option<u64> {
    let count = m
        .u32(base + kind.count)
        .map(u64::from)
        .filter(|n| (number + 1..=512).contains(n))?;
    let table = m
        .u64(base + kind.table)
        .filter(|&p| p > 0xFFFF && p & 1 == 0)?;
    let pools = m.u64(base + kind.pools).filter(|&p| pointer(p))?;
    let index = m
        .u16(table + (u64::from(id & SLOT_MASK) * count + number) * 2)
        .filter(|&i| i != 0xFFFF)?;
    let span = m.exact::<16>(pools + number * 16)?;
    let (start, stride) = (
        u64_in(&span, 0).filter(|&p| pointer(p))?,
        u64_in(&span, 8).filter(|s| (4..0x10_0000).contains(s))?,
    );
    Some(start + u64::from(index) * stride)
}

/// The weapon in the player's right hand: where it is, and its hash. Only by reading, as
/// VIper goes there; none of the game's code is called. Or why there is none.
fn in_hand(m: &impl Memory, base: u64) -> Result<(u64, u32), &'static str> {
    let ped = m
        .u64(base + PLAYER)
        .filter(|&p| pointer(p))
        .ok_or("no player")?;
    let ped = m
        .u32(ped + ENTITY_ID)
        .filter(|id| id & KIND_MASK == PEDS.tag)
        .ok_or("the player is no ped")?;
    let part = component(m, base, &PEDS, ped, WEAPONS).ok_or("the ped has no weapon component")?;
    let record = m
        .u64(part + RIGHT_HAND)
        .filter(|&p| pointer(p))
        .ok_or("nothing in the right hand")?;
    let index = m
        .u32(record + RECORD_OBJECT)
        .map(|i| i & SLOT_MASK)
        .filter(|&i| i != SLOT_MASK)
        .ok_or("no object in the right hand")?;
    let pool = m
        .u64(base + OBJECT_POOL)
        .filter(|&p| pointer(p))
        .and_then(|p| m.exact::<12>(p))
        .ok_or("no pool of objects")?;
    let (start, stride) = (u64_in(&pool, 0).unwrap_or(0), u32_in(&pool, 8).unwrap_or(0));
    if !pointer(start) || !(0x100..0x10_0000).contains(&stride) {
        return Err("the pool of objects is not as expected");
    }
    let at = start + u64::from(index) * u64::from(stride);
    let object = m
        .u32(at + ENTITY_ID)
        .filter(|id| id & KIND_MASK == OBJECTS.tag)
        .ok_or("what is in the hand is no object")?;
    let part = component(m, base, &OBJECTS, object, WEAPON_OBJECT)
        .ok_or("the object in the hand is no weapon")?;
    let held = m
        .u64(part + WEAPON_IN_OBJECT)
        .filter(|&p| pointer(p))
        .ok_or("the object in the hand has no weapon")?;
    hash_of(m, held)
        .map(|hash| (held, hash))
        .ok_or("the weapon in the hand has no definition")
}

fn hash_of(m: &impl Memory, held: u64) -> Option<u32> {
    let def = m
        .u64(Some(held).filter(|&p| pointer(p))? + DEF)
        .filter(|&p| pointer(p))?;
    m.u32(def + DEF_HASH).filter(|&h| h != 0)
}

/// What a weapon says of its shots in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    /// Its last shot, ms of the clock.
    last: u32,
    /// Shots a second and the time between two (s), as the weapon has them. They fit each
    /// other in a weapon that has not fired yet; later there can be something else in there,
    /// and it still fires by its timer as before.
    rate: f32,
    gap: f32,
    /// The timer's times (`TIMES`), and where the last of them is.
    times: [f32; 3],
    wait: u64,
}

impl State {
    /// Whether that is the time between two shots: then this is a weapon that fires, and
    /// its timer is what it is taken for.
    fn fits(&self) -> bool {
        (0.02..2.0).contains(&self.gap) && (self.rate * self.gap - 1.0).abs() < 0.02
    }
}

/// Or what is not as expected: with something that does not fire, say.
fn state(m: &impl Memory, held: u64) -> Result<State, &'static str> {
    let own = m
        .exact::<12>(held + LAST)
        .ok_or("the weapon cannot be read")?;
    const { assert!(RATE == LAST + 4) };
    let [last, rate, gap] = [0, 4, 8].map(|i| u32_in(&own, i).unwrap_or(0));
    let (rate, gap) = (f32::from_bits(rate), f32::from_bits(gap));
    let timer = m
        .u64(held + TIMER)
        .filter(|&p| pointer(p))
        .ok_or("it has no timer")?;
    let t = m
        .exact::<12>(timer + TIMES)
        .ok_or("its timer cannot be read")?;
    let times = [0, 4, 8].map(|i| f32::from_bits(u32_in(&t, i).unwrap_or(u32::MAX)));
    times
        .iter()
        .all(|t| (0.0..3600.0).contains(t))
        .then_some(State {
            last,
            rate,
            gap,
            times,
            wait: timer + WAIT,
        })
        .ok_or("its timer is not as expected")
}

// --- The timer -----------------------------------------------------------------------------------

/// Two frames are not exactly as long as the clock's whole ms say.
const EVEN: f32 = 0.002;

#[derive(Clone, Debug, Default)]
struct Pace {
    /// How long the frame before took (s).
    before: f32,
    /// The time after a shot, as it was a frame ago.
    after: f32,
}

impl Pace {
    /// A frame that took `dt` (s), with the timer's times: of the state it is in, after a
    /// shot, waiting for the next. In the frame of a shot: what the wait is to begin with.
    fn frame(&mut self, [now, after, wait]: [f32; 3], gap: f32, dt: f32) -> Option<f32> {
        let frame = dt.max(core::mem::replace(&mut self.before, dt)) + EVEN;
        let last = core::mem::replace(&mut self.after, after);
        // With no rounds left it stays in the state after a shot: that runs on, and is no shot.
        let empty = last > 0.0 && (after - last - dt).abs() < EVEN;
        if empty || after <= 0.0 || after != now || wait != 0.0 {
            return None;
        }
        // Late by more than a frame: he had let the trigger go.
        (after <= frame).then(|| after.min(gap))
    }
}

/// The shots of one pull of the trigger, for the log.
#[derive(Clone, Debug, Default)]
struct Burst {
    first: u32,
    last: u32,
    shots: u32,
    /// Frames since the first shot, and up to the last.
    frames: u32,
    until: u32,
    /// The frame before (ms of the clock).
    before: Option<u32>,
}

/// So many shots tell how fast it is.
const SHOTS: u32 = 8;

impl Burst {
    /// A frame, and whether there was a shot (`at`, ms of the game's clock). `gap` in s.
    /// Tells of the burst that is over: shots a second, frames a second, how many shots.
    fn frame(&mut self, clock: u32, shot: Option<u32>, gap: f32) -> Option<(f64, f64, u32)> {
        self.frames += 1;
        // Held, the next shot is there a frame or two after the gap at the latest.
        let ms = self
            .before
            .replace(clock)
            .map_or(0, |b| clock.wrapping_sub(b))
            .min(250);
        let long = (gap * 1000.0) as u32 + ms * 2 + 10;
        let over = self.shots > 0 && shot.unwrap_or(clock).wrapping_sub(self.last) > long;
        let told = if over { self.end() } else { None };
        if let Some(at) = shot {
            if self.shots == 0 {
                (self.first, self.frames) = (at, 0);
            }
            (self.last, self.until, self.shots) = (at, self.frames, self.shots + 1);
        }
        told
    }

    fn end(&mut self) -> Option<(f64, f64, u32)> {
        let b = core::mem::replace(
            self,
            Self {
                before: self.before,
                ..Self::default()
            },
        );
        let s = f64::from(b.last.wrapping_sub(b.first)) / 1000.0;
        (b.shots >= SHOTS && s > 0.0)
            .then(|| (f64::from(b.shots - 1) / s, f64::from(b.until) / s, b.shots))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_with_the_clock_stopped_every_other_frame() {
        // synced_eyes: the clock stands still in the right eye's frame.
        for gap in [0.0632f32, 0.1, 0.27] {
            for ms in [16u32, 25, 40] {
                let shots = |fix: bool| {
                    let (mut pace, mut t, mut n) = (Pace::default(), [0.0f32; 3], 0);
                    for i in 0..4000 {
                        let dt = if i % 2 == 0 { ms as f32 / 1000.0 } else { 0.0 };
                        if dt > 0.0 {
                            let wait = t[2] + dt;
                            t = if wait >= gap {
                                [wait - gap, wait - gap, 0.0]
                            } else {
                                [wait, 0.0, wait]
                            };
                            n += u32::from(t[2] == 0.0);
                        }
                        if let Some(over) = pace.frame(t, gap, dt).filter(|_| fix) {
                            t[2] = over;
                        }
                    }
                    f64::from(n) / (2000.0 * f64::from(ms) / 1000.0)
                };
                let right = f64::from(1.0 / gap);
                assert!(shots(false) < right * 1.01);
                assert!(
                    (shots(true) / right - 1.0).abs() < 0.02,
                    "{gap} {ms}: {}, not {right}",
                    shots(true)
                );
            }
        }
    }

    /// The game's timer, as it was recorded. `tap`: he pulls the trigger anew for each shot,
    /// so many ms after it could fire. Shots a second, and the shortest time between two.
    fn fire(fix: bool, gap: f64, fps: f64, tap: Option<f64>) -> (f64, f64) {
        let (mut pace, mut burst) = (Pace::default(), Burst::default());
        let (mut t, mut clock, mut dice, mut told, mut at) =
            ([0.0f32; 3], 5_000_000.0f64, 7u64, None, Vec::<f64>::new());
        for _ in 0..6000 {
            dice = dice
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let ms = 1000.0 / fps * (0.92 + 0.16 * (dice >> 40) as f64 / (1u64 << 24) as f64);
            let was = clock as u32;
            clock += ms;
            let (dt, gap) = (ms as f32 / 1000.0, gap as f32 / 1000.0);
            let wait = t[2] + dt;
            let shot = at.len() < 60 && wait >= gap + tap.unwrap_or(0.0) as f32 / 1000.0;
            t = if shot {
                [wait - gap, wait - gap, 0.0]
            } else {
                [wait, 0.0, wait]
            };
            if let Some(over) = pace
                .frame(t, gap, (clock as u32 - was) as f32 / 1000.0)
                .filter(|_| fix)
            {
                t[2] = over;
            }
            at.extend(shot.then_some(clock));
            told = told.or(burst.frame(clock as u32, shot.then_some(clock as u32), gap));
        }
        let short = at.windows(2).map(|w| w[1] - w[0]).fold(f64::MAX, f64::min);
        (told.map_or(0.0, |t| t.0), short)
    }

    #[test]
    fn as_fast_at_every_frame_rate() {
        for gap in [55.0, 63.2, 92.3, 100.0, 270.0] {
            for fps in [15.0, 20.0, 29.0, 30.0, 40.0, 43.0, 60.0, 90.0, 144.0] {
                let right = f64::min(1000.0 / gap, fps);
                let (off, on) = (fire(false, gap, fps, None).0, fire(true, gap, fps, None).0);
                assert!(off < right * 1.01, "{gap} {fps}: {off}");
                assert!(
                    (on / right - 1.0).abs() < 0.02,
                    "{gap} {fps}: {on}, not {right}"
                );
            }
        }
    }

    #[test]
    fn nobody_fires_faster_than_the_weapon_by_pulling_the_trigger() {
        for fps in [20.0, 30.0, 60.0] {
            let (rate, short) = fire(true, 100.0, fps, Some(80.0));
            assert!(rate < 10.0 && short > 100.0, "{fps}: {rate} {short}");
        }
    }

    #[test]
    fn what_is_no_shot_is_left_alone() {
        let mut p = Pace::default();
        for t in [
            [0.0; 3],
            [0.03, 0.0, 0.03],
            [0.01, 0.02, 0.0],
            [0.02, 0.02, 0.01],
            [5.0, 5.0, 0.0],
        ] {
            assert_eq!(p.frame(t, 0.1, 0.03), None, "{t:?}");
        }
        // The last round: that is one. Then the magazine is empty.
        p = Pace::default();
        assert_eq!(p.frame([0.02, 0.02, 0.0], 0.1, 0.03), Some(0.02));
        for i in 1..9 {
            let t = 0.02 + 0.03 * i as f32;
            assert_eq!(p.frame([t, t, 0.0], 0.1, 0.03), None);
        }
    }

    #[test]
    fn a_burst() {
        let mut b = Burst::default();
        for i in 0..200u32 {
            let shot = (i % 4 == 0 && i < 40).then_some(1000 + i * 25);
            if let Some(t) = b.frame(1000 + i * 25, shot, 0.1) {
                assert_eq!((t, i > 36), ((10.0, 40.0, 10), true));
                return;
            }
        }
        panic!("not told");
    }

    #[test]
    fn taps_are_no_burst() {
        let mut b = Burst::default();
        for i in 0..400u32 {
            let clock = 1000 + i * 25;
            assert_eq!(b.frame(clock, (i % 10 == 0).then_some(clock), 0.1), None);
        }
        // Held at 20 FPS: two frames, now and then three.
        let (mut at, mut told) = (90_000, None);
        for i in 0..40u32 {
            at += 50;
            told = told.or(b.frame(
                at,
                (i < 30 && [0, 2, 5].contains(&(i % 7))).then_some(at),
                0.1,
            ));
        }
        assert!(told.is_some_and(|t| t.2 >= 12), "{told:?}");
    }

    #[derive(Default)]
    struct Blocks(BTreeMap<u64, Vec<u8>>);
    impl Memory for Blocks {
        fn copy(&self, at: u64, to: &mut [u8]) -> bool {
            let Some((start, b)) = self.0.range(..=at).next_back() else {
                return false;
            };
            let Some(b) = b
                .get((at - start) as usize..)
                .filter(|b| b.len() >= to.len())
            else {
                return false;
            };
            to.copy_from_slice(&b[..to.len()]);
            true
        }
        fn put(&self, _: u64, _: f32) -> bool {
            false
        }
    }

    #[test]
    fn a_weapon_is_read() {
        let (held, timer) = (0x1_0000_0000u64, 0x1_1000_0000u64);
        let make = |rate: f32, gap: f32, wait: f32| {
            let mut m = Blocks::default();
            m.0.insert(held + TIMER, timer.to_le_bytes().to_vec());
            m.0.insert(
                held + LAST,
                [77u32.to_le_bytes(), rate.to_le_bytes(), gap.to_le_bytes()].concat(),
            );
            m.0.insert(
                timer + TIMES,
                [0.01f32, 0.01, wait].map(f32::to_le_bytes).concat(),
            );
            state(&m, held)
        };
        assert_eq!(
            make(10.0, 0.1, 0.0),
            Ok(State {
                last: 77,
                rate: 10.0,
                gap: 0.1,
                times: [0.01, 0.01, 0.0],
                wait: timer + 0x38
            })
        );
        // A fist, a grenade, or another build.
        for (rate, gap, wait) in [
            (0.0, 0.0, 0.0),
            (f32::NAN, 0.1, 0.0),
            (5.0, 0.1, 0.0),
            (10.0, 0.1, f32::NAN),
            (10.0, 0.1, -1.0),
            (0.1, 10.0, 0.0),
        ] {
            assert!(!make(rate, gap, wait).is_ok_and(|s| s.fits()));
        }
        assert!(
            state(&Blocks::default(), held).is_err()
                && in_hand(&Blocks::default(), 0x7FF8_0000_0000) == Err("no player")
        );
    }
}
