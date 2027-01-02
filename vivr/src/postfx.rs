//! Post-processing for the headset through the game's own settings (`postfx`, "auto" by default):
//! while VR is on, the game's motion blur is off the way the game's own menu turns it off, by
//! its settings manager, in memory only. The settings file is not touched: the manager's set
//! keeps the change in memory, and nothing here asks the game to save. VR off (or the mod
//! unloading) puts back the value the game had, unless something else changed it meanwhile.
//!
//! The game's settings (build 1.0.2.1, read in its code and in larp's table `larp_game::settings`):
//! - the manager lives behind a holder at `HOLDER` (`[holder + 8]`), its vtable at `MGR_VTABLE`;
//! - its current block (0x6F8 bytes, a vtable first) at +0x848;
//! - `frame_settings_mgr_set(manager, block) -> bool`, vtable slot 0x40: a block equal to the
//!   current one is nothing; else the copy becomes the pending block (flag +0x2488, committed by
//!   the manager's update next frame) or, for a field of the game's restart list, the
//!   restart-pending block (flag +0x248B) with a frame reset asked for: the render thread commits
//!   it at its next frame boundary and makes the renderer's resources again (a short hitch).
//!   The game's menu pages change a setting so: a copy of the current block, the field changed,
//!   this call.
//! - advancedGraphics.motionBlur: a byte at +0x56C (restart list: one hitch at VR on and off).
//!
//! The game has no depth-of-field setting (neither the settings block nor the settings file has
//! one): depth of field stays with the timecycle modifier of sharp.rs.
//!
//! Under SteamVR, "auto" never calls the set (`allowed`): players there had the game close as VR came
//! on, until `postfx = false`. The likely cause, not proven, is the restart-pending block above: the
//! renderer's resources are made again while the headset's program has them. Nor is the value put
//! back then. The picture stays without motion blur all the same: sharp.rs takes it out its own way.
//!
//! The ray-tracing test (`rt_ab`, seconds a phase; 0 = off): with VR on, the game's ray-traced
//! moving shadows (+0x591, at once) and its global illumination quality (+0x4A8, low against the
//! game's own, restart list) are switched in turn, four phases a round, and each phase's game
//! frames a second are logged (the first two seconds of a phase left out). `rt_ab_rounds`
//! rounds, then everything goes back. The game's other ray tracing is already at its least
//! (sun shadows low, distant lights off) and the game has no switch for all of it.
//!
//! Runs on VIper's home thread only (the timer, actions, unload). The set is called only while
//! the manager is idle (no file read or write, nothing pending), as the game's menu would.

use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The game build these places are of.
const TIMESTAMP: u32 = 0x6AF7_83D4;
/// `[base + HOLDER]` is a holder whose +8 is the settings manager.
const HOLDER: usize = 0x0AAD_3CE0;
const MGR_VTABLE: usize = 0x0619_4CC0;
const CURRENT: usize = 0x848;
const BLOCK: usize = 0x6F8;
/// The manager's file state (2: idle) and its flags (bits 0 and 1: a file job).
const STATE: usize = 0x840;
const STATE_IDLE: u32 = 2;
const FLAGS: usize = 0x844;
/// Four flag bytes: pending, update asked, (unused), restart-pending.
const BUSY: usize = 0x2488;
const SET_SLOT: usize = 0x40;

/// Fields of the block.
pub const MOTION_BLUR: usize = 0x56C;
pub const RT_DYNAMIC_SHADOWS: usize = 0x591;
pub const GI_QUALITY: usize = 0x4A8;

/// Least time between two calls of the set (a restart-pending block takes a frame or two).
const RETRY_US: u64 = 300_000;
/// Left out of a phase's count.
const SETTLE_US: u64 = 2_000_000;

/// New game frames seen by the camera hook (lib.rs counts them with `diag`).
pub static FRAMES: AtomicU32 = AtomicU32::new(0);

/// The `postfx` setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Off,
    /// As `On`, but not under SteamVR.
    Auto,
    On,
}

impl Mode {
    pub fn parse(word: Option<&str>) -> Self {
        match word {
            Some("true" | "1" | "si" | "sí" | "yes" | "on" | "verdadero") => Self::On,
            Some("false" | "0" | "no" | "off" | "falso") => Self::Off,
            _ => Self::Auto,
        }
    }

    /// Whether the game's settings may be touched at all, by what the host says of the headset's
    /// runtime (`gate::runtime`). Not before it is known: the first call may be the one that closes.
    fn allowed(self, runtime: Option<u32>) -> bool {
        match self {
            Self::Auto => matches!(
                runtime,
                Some(crate::gate::RUNTIME_OLD_HOST | crate::gate::RUNTIME_OTHER)
            ),
            Self::Off | Self::On => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Byte,
    I32,
}

const fn kind(at: usize) -> Kind {
    if at == GI_QUALITY {
        Kind::I32
    } else {
        Kind::Byte
    }
}

fn name(at: usize) -> &'static str {
    match at {
        MOTION_BLUR => "motion_blur",
        RT_DYNAMIC_SHADOWS => "rt_dynamic_shadows",
        GI_QUALITY => "global_illumination_quality",
        _ => "?",
    }
}

struct Ab {
    secs: u32,
    rounds: u32,
    started_us: u64,
    phase: u32,
    /// The phase's count from SETTLE_US on: frames at its start and the time.
    count_from: Option<(u32, u64)>,
    /// frames/s of each phase, by its bits.
    results: [Vec<f32>; 4],
    done: bool,
}

struct State {
    /// The game's own values of the fields we changed (offset, value).
    saved: Vec<(usize, i32)>,
    /// What this mod put in (offset, value): restored only while still so.
    ours: Vec<(usize, i32)>,
    last_set_us: u64,
    /// Logged once: the build or the manager is not the one this was read in.
    refused: bool,
    /// The setting at the last call (for the unload).
    mode: Mode,
    /// Logged once: left alone for SteamVR.
    spared: bool,
    ab: Option<Ab>,
    /// Whether VR was on at the last call (for the log).
    on: bool,
}

struct Cell(RefCell<State>);
// SAFETY: reached only from VIper's home thread (timers, actions, unload), one call at a time.
unsafe impl Sync for Cell {}

static S: Cell = Cell(RefCell::new(State {
    saved: Vec::new(),
    ours: Vec::new(),
    last_set_us: 0,
    refused: false,
    mode: Mode::Auto,
    spared: false,
    ab: None,
    on: false,
}));

/// The manager, if this is the build and its vtable is where it was read.
fn manager() -> Option<usize> {
    let base = viper_rt::hooks::game_base();
    if base == 0 {
        return None;
    }
    // SAFETY: the game's mapped image: its PE header and a global of its data.
    unsafe {
        let pe = base + (((base + 0x3C) as *const u32).read_unaligned() as usize);
        if ((pe + 8) as *const u32).read_unaligned() != TIMESTAMP {
            return None;
        }
        let holder = ((base + HOLDER) as *const usize).read();
        if holder == 0 {
            return None;
        }
        let mgr = ((holder + 8) as *const usize).read();
        if mgr == 0 || (mgr as *const usize).read() != base + MGR_VTABLE {
            return None;
        }
        Some(mgr)
    }
}

/// Whether the manager is idle: no file job, nothing pending or restart-pending.
///
/// # Safety
/// `mgr` from [`manager`].
unsafe fn idle(mgr: usize) -> bool {
    unsafe {
        ((mgr + STATE) as *const u32).read_volatile() == STATE_IDLE
            && ((mgr + FLAGS) as *const u8).read_volatile() & 3 == 0
            && ((mgr + BUSY) as *const u32).read_volatile() == 0
    }
}

/// A field of a block.
///
/// # Safety
/// `block` is a settings block.
unsafe fn get(block: usize, at: usize) -> i32 {
    unsafe {
        match kind(at) {
            Kind::Byte => i32::from(((block + at) as *const u8).read_volatile()),
            Kind::I32 => ((block + at) as *const i32).read_volatile(),
        }
    }
}

/// # Safety
/// `block` is a writable settings block.
unsafe fn put(block: usize, at: usize, v: i32) {
    unsafe {
        match kind(at) {
            Kind::Byte => ((block + at) as *mut u8).write(v as u8),
            Kind::I32 => ((block + at) as *mut i32).write(v),
        }
    }
}

/// Makes the fields so through the game's set. True once the current block has them all.
fn want(s: &mut State, fields: &[(usize, i32)], now_us: u64) -> bool {
    let Some(mgr) = manager() else {
        if !s.refused {
            s.refused = true;
            viper::log!("vr postfx: not the game build 1.0.2.1 or its settings manager is not where it was read: the game's settings are left alone");
        }
        return true;
    };
    let current = mgr + CURRENT;
    // SAFETY: the manager's current block (written only by the game's apply).
    let missing = fields
        .iter()
        .any(|&(at, v)| unsafe { get(current, at) } != v);
    if !missing {
        return true;
    }
    if now_us.saturating_sub(s.last_set_us) < RETRY_US {
        return false;
    }
    // SAFETY: as above.
    if !unsafe { idle(mgr) } {
        return false;
    }
    s.last_set_us = now_us;
    // A copy of the current block, aligned as the game's own (16).
    let mut copy: Vec<u128> = alloc::vec![0u128; BLOCK.div_ceil(16)];
    let block = copy.as_mut_ptr() as usize;
    // SAFETY: BLOCK bytes each side; the set only reads the copy.
    unsafe {
        core::ptr::copy_nonoverlapping(current as *const u8, block as *mut u8, BLOCK);
        for &(at, v) in fields {
            put(block, at, v);
        }
        let vt = (mgr as *const usize).read();
        let set: extern "C" fn(usize, usize) -> u8 =
            core::mem::transmute(((vt + SET_SLOT) as *const usize).read());
        set(mgr, block);
    }
    let list: Vec<String> = fields
        .iter()
        .map(|&(at, v)| format!("{}={v}", name(at)))
        .collect();
    viper::log!(
        "vr postfx: the game's settings manager asked for {}",
        list.join(" ")
    );
    false
}

/// The game's value of a field (current block), if the manager is there.
fn read(at: usize) -> Option<i32> {
    // SAFETY: the current block.
    manager().map(|m| unsafe { get(m + CURRENT, at) })
}

/// Each timer run: `on` while VR is on. `postfx` turns the game's motion blur off then; `rt_ab`
/// (seconds a phase, 0 none) runs the ray-tracing test for `rt_ab_rounds` rounds.
/// True once nothing is left to do (the game's block has what is wanted, or there is nothing).
pub fn keep(on: bool, postfx: Mode, rt_ab: u32, rt_ab_rounds: u32, now_us: u64) -> bool {
    let mut st = S.0.borrow_mut();
    let s = &mut *st;
    s.mode = postfx;
    let runtime = crate::gate::runtime();
    if !postfx.allowed(runtime) {
        if on && !s.spared && runtime == Some(crate::gate::RUNTIME_STEAMVR) {
            s.spared = true;
            viper::log!("vr postfx: the headset goes through SteamVR: the game's own settings are left alone (postfx = \"auto\")");
        }
        return true;
    }
    if on != s.on {
        s.on = on;
        if on && rt_ab > 0 && s.ab.is_none() {
            s.ab = Some(Ab {
                secs: rt_ab,
                rounds: rt_ab_rounds.max(1),
                started_us: now_us,
                phase: u32::MAX,
                count_from: None,
                results: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
                done: false,
            });
            viper::log!("vr rt ab: {rt_ab} s a phase, {} rounds of 4 (bit 0: rt_dynamic_shadows off, bit 1: global illumination low)", rt_ab_rounds.max(1));
        }
    }
    let mut fields: Vec<(usize, i32)> = Vec::new();
    if on {
        if postfx != Mode::Off {
            fields.push((MOTION_BLUR, 0));
        }
        if let Some(bits) = ab_step(s, now_us) {
            fields.push((RT_DYNAMIC_SHADOWS, if bits & 1 != 0 { 0 } else { -1 }));
            fields.push((GI_QUALITY, if bits & 2 != 0 { 0 } else { -1 }));
        }
    }
    // -1: the game's own (saved) value.
    for f in &mut fields {
        if f.1 == -1 {
            f.1 = match s.saved.iter().find(|x| x.0 == f.0) {
                Some(x) => x.1,
                None => match read(f.0) {
                    Some(v) => v,
                    None => return true,
                },
            };
        }
    }
    // The game's own values, before the first change of each field.
    for &(at, _) in &fields {
        if !s.saved.iter().any(|x| x.0 == at) {
            let Some(v) = read(at) else { return true };
            s.saved.push((at, v));
            s.ours.push((at, v));
        }
    }
    // Fields of ours no longer wanted go back to the game's value.
    let mut back: Vec<(usize, i32)> = Vec::new();
    for &(at, v) in &s.saved {
        if !fields.iter().any(|x| x.0 == at) {
            back.push((at, v));
        }
    }
    // Only where the value is still the one this mod put in (else the player changed it).
    back.retain(|&(at, _)| {
        let ours = s.ours.iter().find(|x| x.0 == at).map(|x| x.1);
        read(at).is_some_and(|now| Some(now) == ours)
    });
    let mut all = fields.clone();
    all.extend_from_slice(&back);
    if all.is_empty() {
        if !s.saved.is_empty() && !on {
            s.saved.clear();
            s.ours.clear();
            viper::log!("vr postfx: the game's own settings are back");
        }
        return true;
    }
    for &(at, v) in &fields {
        if let Some(o) = s.ours.iter_mut().find(|x| x.0 == at) {
            o.1 = v;
        }
    }
    let done = want(s, &all, now_us);
    if done && !on {
        s.saved.clear();
        s.ours.clear();
        viper::log!("vr postfx: the game's own settings are back");
    }
    done
}

/// VR is off: the game's own values back. True once done (as `keep`).
pub fn back(now_us: u64) -> bool {
    let mode = S.0.borrow().mode;
    keep(false, mode, 0, 0, now_us)
}

/// The test's phase bits now (None: no test running), logging each finished phase.
fn ab_step(s: &mut State, now_us: u64) -> Option<u32> {
    let ab = s.ab.as_mut()?;
    if ab.done {
        return None;
    }
    let len = u64::from(ab.secs) * 1_000_000;
    let elapsed = now_us.saturating_sub(ab.started_us);
    let phase = (elapsed / len) as u32;
    let into = elapsed % len;
    let frames = FRAMES.load(Ordering::Relaxed);
    if phase != ab.phase {
        // The phase before ends: its count.
        if let Some((f0, t0)) = ab.count_from.take() {
            let secs = now_us.saturating_sub(t0) as f32 / 1_000_000.0;
            let fps = frames.wrapping_sub(f0) as f32 / secs.max(0.001);
            let bits = (ab.phase % 4) as usize;
            ab.results[bits].push(fps);
            viper::log!(
                "vr rt ab: phase {} bits {bits} (rt_dynamic_shadows {}, global illumination {}): {fps:.1} frames/s over {secs:.1} s",
                ab.phase,
                if bits & 1 != 0 { "off" } else { "game's" },
                if bits & 2 != 0 { "low" } else { "game's" }
            );
        }
        ab.phase = phase;
        if phase >= ab.rounds * 4 {
            ab.done = true;
            let mut line = String::from("vr rt ab: done, frames/s by bits (mean):");
            for (bits, r) in ab.results.iter().enumerate() {
                let mean = if r.is_empty() {
                    0.0
                } else {
                    r.iter().sum::<f32>() / r.len() as f32
                };
                line.push_str(&format!(" {bits}={mean:.1} ({} phases)", r.len()));
            }
            viper::log!("{line}");
            return None;
        }
    }
    if ab.count_from.is_none() && into >= SETTLE_US {
        ab.count_from = Some((frames, now_us));
    }
    Some(phase % 4)
}

/// The mod is unloading: the game's own values back now if the manager is idle (else they stay
/// till the game's next start; the settings file never had ours).
pub fn unload() {
    let mut st = S.0.borrow_mut();
    let s = &mut *st;
    if s.saved.is_empty() || !s.mode.allowed(crate::gate::runtime()) {
        return;
    }
    let back: Vec<(usize, i32)> = s
        .saved
        .iter()
        .copied()
        .filter(|&(at, _)| {
            let ours = s.ours.iter().find(|x| x.0 == at).map(|x| x.1);
            read(at).is_some_and(|now| Some(now) == ours)
        })
        .collect();
    s.last_set_us = 0;
    if back.is_empty() || want(s, &back, u64::MAX) {
        viper::log!("vr postfx: unloading, the game's own settings are back");
    } else {
        viper::log!("vr postfx: unloading, the game's settings manager was busy: ours stay until the game's next start");
    }
    s.saved.clear();
    s.ours.clear();
}

#[cfg(test)]
mod tests {
    use super::Mode;
    use crate::gate::{RUNTIME_OLD_HOST, RUNTIME_OTHER, RUNTIME_STEAMVR};

    #[test]
    fn auto_leaves_the_game_alone_under_steamvr() {
        let auto = Mode::parse(None);
        assert_eq!(auto, Mode::Auto);
        assert!(!auto.allowed(Some(RUNTIME_STEAMVR)));
        // Not known yet: no block, or no runtime opened.
        assert!(!auto.allowed(None) && !auto.allowed(Some(1)));
        assert!(auto.allowed(Some(RUNTIME_OTHER)));
        assert!(auto.allowed(Some(RUNTIME_OLD_HOST)));
    }

    #[test]
    fn the_player_s_word_wins() {
        assert_eq!(Mode::parse(Some("auto")), Mode::Auto);
        assert_eq!(Mode::parse(Some("false")), Mode::Off);
        assert_eq!(Mode::parse(Some("true")), Mode::On);
        assert!(Mode::On.allowed(Some(RUNTIME_STEAMVR)));
    }
}
