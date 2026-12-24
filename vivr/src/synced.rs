//! Synced eyes (0.9.142 test): with the alternate eyes on, the game's clock stands still for the
//! right eye's frame, so both eyes of a pair show the SAME moment of the world (people, hair,
//! cars and the player's own body no longer move between the left and the right picture).
//!
//! How: the game's timer turns counter ticks into seconds with a factor (image +0x09E4F5C0,
//! f32, 1.0.2.1). After the left eye's frame is built the factor is set to 0, so the next frame
//! (the right eye's) runs with a step of 0; after the right eye's frame it is set back, times a
//! gain (starts at 1.45 as larp-vr found, kept by a slow loop on the game's own millisecond clock, +0x0ABBEF40), so the
//! live frame makes up the frozen one and the game runs at its normal speed. The two caps on a
//! frame's step (+0x06847660, +0x06849844) are doubled while it runs, or the made-up step would
//! be cut. Nothing is written while the game is paused (+0x0ABBE2E0), and everything goes back
//! to the game's own values when it is turned off or the mod unloads.
//!
//! Idea and addresses from larp-vr's "Synced Sequential Stereo" (GPL-3.0,
//! github.com/egaliTechnology/larp-vr, `apps/larp/src/hooks.rs`, v0.9.8); this code is our own.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const SEC_PER_TICK_RVA: usize = 0x09E4_F5C0;
const STEP_CAP_RVAS: [usize; 2] = [0x0684_7660, 0x0684_9844];
const GAME_MS_RVA: usize = 0x0ABB_EF40;
const USER_PAUSE_RVA: usize = 0x0ABB_E2E0;

/// The setting `synced_eyes` (off by default: a test).
static WANTED: AtomicBool = AtomicBool::new(false);
/// The game's own factor and caps (f32 bits; 0: not read yet), kept while we write ours.
static BASE_SPT: AtomicU32 = AtomicU32::new(0);
static BASE_CAPS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// The live frame's gain (x1000) and the loop's last look (wall ms, game ms).
static GAIN_X1000: AtomicU32 = AtomicU32::new(1450);
static LOOK_WALL: AtomicU64 = AtomicU64::new(0);
static LOOK_GAME: AtomicU32 = AtomicU32::new(0);
/// Counts for the log.
static FROZEN: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

const GAIN_MIN: f32 = 0.8;
const GAIN_MAX: f32 = 2.2;

pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// After a frame was built for `eye` (0 none, 1 left, 2 right; from the viewport hook).
pub fn after_frame(eye: u32) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let base = viper_rt::hooks::game_base();
    if base != 0 {
        let on = WANTED.load(Ordering::Relaxed) && eye != 0;
        // SAFETY: every address is checked readable and writable first (`ok`).
        unsafe {
            if on && ok(base) && !paused(base) {
                run(base, eye);
            } else {
                restore(base);
            }
        }
    }
    BUSY.store(false, Ordering::Release);
}

/// Puts the game's own values back (turned off, paused or unloading).
pub fn unload() {
    let base = viper_rt::hooks::game_base();
    if base != 0 && !BUSY.swap(true, Ordering::Acquire) {
        // SAFETY: as in `after_frame`.
        unsafe { restore(base) };
        BUSY.store(false, Ordering::Release);
    }
}

pub fn note() -> alloc::string::String {
    alloc::format!(
        "synced eyes: {} (frozen frames {}, live {}, refused {}, live gain {:.2}, game factor {})",
        if WANTED.load(Ordering::Relaxed) {
            "on"
        } else {
            "off"
        },
        FROZEN.load(Ordering::Relaxed),
        LIVE.load(Ordering::Relaxed),
        REFUSED.load(Ordering::Relaxed),
        GAIN_X1000.load(Ordering::Relaxed) as f32 / 1000.0,
        match BASE_SPT.load(Ordering::Relaxed) {
            0 => alloc::string::String::from("not read"),
            b => alloc::format!("{:.3e}", f32::from_bits(b)),
        }
    )
}

fn rw(addr: usize, len: usize) -> bool {
    crate::memok::writable(addr, len)
}

fn ok(base: usize) -> bool {
    let all = [
        SEC_PER_TICK_RVA,
        STEP_CAP_RVAS[0],
        STEP_CAP_RVAS[1],
        GAME_MS_RVA,
        USER_PAUSE_RVA,
    ];
    if all.iter().all(|&r| rw(base + r, 4)) {
        true
    } else {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        false
    }
}

/// Build 1.0.2.1: 1 while the game's own menu (its map too) is open. Found by comparing the game's
/// data with the menu open and closed, three times each; the menu's code (0x40c6c6d) sets it.
/// `USER_PAUSE_RVA` stays 0 there.
const MENU_OPEN_RVA: usize = 0x099A_815A;

/// Whether the game's menu or its map is open.
pub fn game_paused() -> bool {
    let at = viper_rt::hooks::game_base() + MENU_OPEN_RVA;
    // SAFETY: the byte is checked readable first.
    at != MENU_OPEN_RVA
        && crate::memok::readable(at, 1)
        && unsafe { core::ptr::read_volatile(at as *const u8) } == 1
}

unsafe fn paused(base: usize) -> bool {
    core::ptr::read_volatile((base + USER_PAUSE_RVA) as *const u8) != 0
}

unsafe fn rd(addr: usize) -> f32 {
    core::ptr::read_volatile(addr as *const f32)
}

unsafe fn wr(addr: usize, v: f32) {
    core::ptr::write_volatile(addr as *mut f32, v)
}

/// Milliseconds since the system started (GetTickCount64), 0 if not found.
fn wall_ms() -> u64 {
    type Tick = unsafe extern "system" fn() -> u64;
    match crate::pose::kernel_proc("GetTickCount64") {
        // SAFETY: GetTickCount64 takes nothing and returns a u64.
        Some(f) => unsafe { (core::mem::transmute::<_, Tick>(f))() },
        None => 0,
    }
}

unsafe fn run(base: usize, eye: u32) {
    let spt_at = base + SEC_PER_TICK_RVA;
    // Learn the game's own values once (and only values that look like them).
    if BASE_SPT.load(Ordering::Relaxed) == 0 {
        let cur = rd(spt_at);
        if !(cur.is_finite() && cur > 0.0 && cur < 1.0) {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        BASE_SPT.store(cur.to_bits(), Ordering::Relaxed);
    }
    for (i, &r) in STEP_CAP_RVAS.iter().enumerate() {
        let at = base + r;
        if BASE_CAPS[i].load(Ordering::Relaxed) == 0 {
            let cur = rd(at);
            if cur.is_finite() && (0.01..=0.1).contains(&cur) {
                BASE_CAPS[i].store(cur.to_bits(), Ordering::Relaxed);
            }
        }
        let b = BASE_CAPS[i].load(Ordering::Relaxed);
        if b != 0 {
            wr(at, f32::from_bits(b) * 2.0);
        }
    }
    let spt = f32::from_bits(BASE_SPT.load(Ordering::Relaxed));
    if eye == 1 {
        // The left eye's frame is built: the next one (the right eye's) stands still.
        wr(spt_at, 0.0);
        FROZEN.fetch_add(1, Ordering::Relaxed);
    } else {
        // The right eye's frame is built: the next one (left) runs and makes up the lost step.
        wr(spt_at, spt * gain(base));
        LIVE.fetch_add(1, Ordering::Relaxed);
    }
}

/// The live frame's gain: every 250 ms or more, the game's clock against the wall's; the gain
/// moves 40 % of the way to the one that makes them equal (larp-vr's loop), kept in 0.8..2.2.
unsafe fn gain(base: usize) -> f32 {
    let mut g = GAIN_X1000.load(Ordering::Relaxed) as f32 / 1000.0;
    let now = wall_ms();
    let game = core::ptr::read_volatile((base + GAME_MS_RVA) as *const u32);
    let t0 = LOOK_WALL.load(Ordering::Relaxed);
    if now == 0 {
        return g;
    }
    if t0 == 0 || now < t0 {
        LOOK_WALL.store(now, Ordering::Relaxed);
        LOOK_GAME.store(game, Ordering::Relaxed);
        return g;
    }
    let w = (now - t0) as f32;
    if w >= 250.0 {
        let dg = game.wrapping_sub(LOOK_GAME.load(Ordering::Relaxed)) as f32;
        if dg > 20.0 && w > 20.0 && dg < 10.0 * w {
            let target = (g / (dg / w)).clamp(GAIN_MIN, GAIN_MAX);
            g = (g * 0.6 + target * 0.4).clamp(GAIN_MIN, GAIN_MAX);
            GAIN_X1000.store((g * 1000.0) as u32, Ordering::Relaxed);
        }
        LOOK_WALL.store(now, Ordering::Relaxed);
        LOOK_GAME.store(game, Ordering::Relaxed);
    }
    g
}

/// The game's own factor and caps back (if we hold them); the loop starts over next time.
unsafe fn restore(base: usize) {
    let b = BASE_SPT.swap(0, Ordering::Relaxed);
    if b != 0 && rw(base + SEC_PER_TICK_RVA, 4) {
        wr(base + SEC_PER_TICK_RVA, f32::from_bits(b));
    }
    for (i, &r) in STEP_CAP_RVAS.iter().enumerate() {
        let c = BASE_CAPS[i].swap(0, Ordering::Relaxed);
        if c != 0 && rw(base + r, 4) {
            wr(base + r, f32::from_bits(c));
        }
    }
    LOOK_WALL.store(0, Ordering::Relaxed);
}
