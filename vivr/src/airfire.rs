//! 0.9.259 (`air_fire`): the gun stays in the hand and fires while the player jumps or falls (Axel).
//!
//! What the game does by itself: a few hundredths of a second after the feet leave the ground, the
//! task that fires the gun asks whether the gun can be used now, is told no because the body is in
//! the air, and ends; the gun comes back after the landing. In VR the gun is in the player's own
//! hand, so there is no reason for it. Here those questions are answered for the player while the
//! body is in the air, and the graph of the gun's states may raise it there.
//!
//! Which of the game's questions end the gun in a jump, what to answer and the gun's states come
//! from **gta6-vr-mod** by jokinclown1 (https://github.com/jokinclown1/gta6-vr-mod, commit
//! 6b57617, `src/vrprobe.c`, its notes v127 to v144), under this licence:
//!
//! > MIT License. Copyright (c) 2026 jokinclown1
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining a copy of this software
//! > and associated documentation files (the "Software"), to deal in the Software without
//! > restriction, including without limitation the rights to use, copy, modify, merge, publish,
//! > distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
//! > Software is furnished to do so, subject to the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be included in all copies or
//! > substantial portions of the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
//! > BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! > NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! > DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! > OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! Changed for this mod: written again in Rust; the gun stays also with the trigger at rest for the first seconds
//! (theirs: only when it is wanted); the change of state of the on-foot controller is left alone.
//!
//! Only the local player, on foot, with a weapon out and VR having the view. Every other question
//! gets the game's own answer.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};

use crate::relay::{Moved, Relay};

/// "Can this ped use this weapon now": (ped, weapon object, weapon's data, flag) -> bool. Says no
/// in the air (the test game+0x4ead8e0 at +0xc7b133). Found from game+0xc7b070, which calls it.
const USE_RVA: u32 = 0x00C7_B0A0;
/// push r15, r14, r12, rsi, rdi, rbp, rbx; sub rsp, 0x20.
const USE_CODE: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20,
];
static USE: Relay = Relay::new(
    USE_RVA,
    &USE_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF1\0"),
);

/// "Sprinting: put the gun away": (the gun's task) -> bool. Its one caller is the gun's task's own
/// check of whether to go on (game+0x2c321dd).
const SPRINT_RVA: u32 = 0x01FD_0AB0;
/// push rsi, rdi, rbx; sub rsp, 0x20; mov rbx, [rcx+0x10]; mov rsi, rcx.
const SPRINT_CODE: [u8; 14] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x59, 0x10, 0x48, 0x89, 0xCE,
];
static SPRINT: Relay = Relay::new(
    SPRINT_RVA,
    &SPRINT_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF2\0"),
);

/// "Something keeps this ped from its weapon": (ped, weapon's data) -> bool. Asked by the same
/// check (game+0x2c32120) and by the on-foot controller (game+0x38c4ede).
const BLOCKED_RVA: u32 = 0x00BC_3530;
/// push r15, r14, rsi, rdi, rbp, rbx; sub rsp, 0x28; mov esi, [rcx+0x9c].
const BLOCKED_CODE: [u8; 18] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8B, 0xB1, 0x9C, 0x00,
    0x00, 0x00,
];
static BLOCKED: Relay = Relay::new(
    BLOCKED_RVA,
    &BLOCKED_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF3\0"),
);

/// "May this graph of states take this step": (graph, step) -> bool. Called for every graph of the
/// game, from game+0x4e8830 only.
const STEP_RVA: u32 = 0x050A_9DB0;
/// push rsi, rdi; sub rsp, 0x28; cmp byte [rdx+0x10], 0; mov rsi, rdx; mov rdi, rcx.
const STEP_CODE: [u8; 16] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x80, 0x7A, 0x10, 0x00, 0x48, 0x89, 0xD6, 0x48, 0x89, 0xCF,
];
static STEP: Relay = Relay::new(
    STEP_RVA,
    &STEP_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF4\0"),
);

/// The gun's task is told that its graph changed state: (task, event). Only read: it is where the
/// player's graph is learnt from.
const TOLD_RVA: u32 = 0x013F_98F0;
/// push r15, r14, r12, rsi, rdi, rbp, rbx; sub rsp, 0x40.
const TOLD_CODE: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x40,
];
static TOLD: Relay = Relay::new(
    TOLD_RVA,
    &TOLD_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF5\0"),
);

/// A task's state is set: (task, state). Only read: the player's jump task and in-air task say
/// when the body is in the air (their vtables and states from jokinclown1's notes v136 and v137).
const SET_RVA: u32 = 0x0546_C920;
/// push rsi; sub rsp, 0x20; mov r8d, [rcx+0xd0]; mov eax, r8d.
const SET_CODE: [u8; 15] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x44, 0x8B, 0x81, 0xD0, 0x00, 0x00, 0x00, 0x44, 0x89, 0xC0,
];
static SET: Relay = Relay::new(
    SET_RVA,
    &SET_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF6\0"),
);
/// The vtables (RVA) of the player's tasks: the jump (state 1: from take-off to landing), in the
/// air (2: in the air, 3: falling on), and for the trace the on-foot controller (5: with a gun),
/// the gun's task and the weapon's.
const JUMP_VT: usize = 0x063A_FAD0;
const AIR_VT: usize = 0x0652_3CA0;
const FOOT_VT: usize = 0x0651_7F10;
const GUN_VT: usize = 0x0634_25E0;
const WEAPON_VT: usize = 0x0634_45A0;
/// A task that never said it was over counts for no longer than this (us).
const JUMP_MOST_US: u64 = 4_000_000;
const AIR_MOST_US: u64 = 20_000_000;

/// "Something else has the body in the air": (the ped's id) -> bool. The first test above asks it
/// after "is the body in the air", and its yes is a no of its own. Only called, never changed.
const TAKEN_RVA: usize = 0x0171_37F0;
/// push r14, rsi, rdi, rbx; sub rsp, 0x28; mov edi, ecx.
const TAKEN_CODE: [u8; 11] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xCF,
];

/// A task's ped.
const TASK_PED: usize = 0x10;
/// The ped's part with its state of movement (the getter game+0x4d9f7c0), and in it: a mark read
/// last by game+0x4ead8e0 (not set in a plain jump or fall: seen in the game), and the two words
/// that are 2 in the water.
const MOVE_KIND: u16 = 44;
const MOVE_AIR: usize = 0xEC8;
const MOVE_WORDS: [usize; 2] = [0x14, 0x18];
const MOVE_WATER: u32 = 2;
/// For the trace: the ped's part with its physics (the getter game+0x4e63d10) and the byte and bit
/// in it that game+0x2026c30 wants set for the gun to go on.
const BODY_KIND: u16 = 50;
const BODY_STANDS: usize = 0x234;
const BODY_STANDS_BIT: u8 = 0x40;

/// A graph: what it is made of, its state now, who is told of its changes (pairs of an object and
/// a function) and how many.
const GRAPH_DEF: usize = 0x08;
const GRAPH_STATE: usize = 0x28;
const GRAPH_TELLS: usize = 0x130;
const GRAPH_TELLS_N: usize = 0x138;
/// In what it is made of: its states (pointers) and how many. A state: its key and its number.
const DEF_STATES: usize = 0x20;
const DEF_STATES_N: usize = 0x28;
const STATE_ID: usize = 4;
/// A step: the key of the state it leads to. An event: the graph it comes from.
const STEP_TO: usize = 0x08;
const EVENT_GRAPH: usize = 0x08;
/// The states of the gun's graph: held low, reloading, held ready to fire.
const LOW: u32 = 1;
const RELOAD: u32 = 8;
const READY: u32 = 9;

/// What is answered (`air_fire_parts`, for tests): the first three questions, the gun raised, kept
/// raised and not raised again from the start, and all of it also when [`TAKEN_RVA`] says yes.
const PART_USE: u32 = 1;
const PART_SPRINT: u32 = 2;
const PART_BLOCKED: u32 = 4;
const PART_RAISE: u32 = 8;
const PART_KEEP: u32 = 16;
const PART_ONCE: u32 = 32;
const PART_TAKEN: u32 = 64;
pub const ALL: u32 = PART_USE | PART_SPRINT | PART_BLOCKED | PART_RAISE | PART_KEEP | PART_ONCE;

/// What `air_fire_ab` (for tests) goes through, one each time in the air: as many of these as it
/// says, and one more.
const TRIED: [u32; 5] = [
    ALL,
    0,
    PART_USE | PART_SPRINT | PART_BLOCKED,
    ALL & !PART_ONCE,
    ALL | PART_TAKEN,
];

/// A trigger counts as pulled from this far.
const PULLED: f32 = 0.25;
/// The answers go on for this long after the body was last seen in the air (us): the landing.
const AFTER_US: u64 = 150_000;
/// In the air for this long the gun stays with the trigger at rest (us); from then on only this
/// long after a pull.
const REST_US: u64 = 2_500_000;
const WANTED_US: u64 = 1_000_000;
/// What the last frame said counts for this long (us).
const FRESH_US: u64 = 500_000;
/// Times in the air told in the log.
const TOLD_MAX: u32 = 60;

static ON: AtomicBool = AtomicBool::new(true);
static PARTS: AtomicU32 = AtomicU32::new(ALL);
static AB: AtomicU32 = AtomicU32::new(0);
static TURN: AtomicU32 = AtomicU32::new(0);
/// Whether [`TAKEN_RVA`] is the function described above.
static TAKEN_OK: AtomicBool = AtomicBool::new(false);

/// The player and its [`MOVE_KIND`] part, as of the last frame, and when that was (us).
static PED: AtomicUsize = AtomicUsize::new(0);
static MOVE: AtomicUsize = AtomicUsize::new(0);
static FRAME_US: AtomicU64 = AtomicU64::new(0);
/// When the player was last on foot with a weapon out, and a trigger last pulled (us).
static GUN_US: AtomicU64 = AtomicU64::new(0);
static PULL_US: AtomicU64 = AtomicU64::new(0);
/// The tasks that have the body in the air and since when (0: none).
static JUMP_TASK: AtomicUsize = AtomicUsize::new(0);
static JUMP_US: AtomicU64 = AtomicU64::new(0);
static AIR_TASK: AtomicUsize = AtomicUsize::new(0);
static AIR_US: AtomicU64 = AtomicU64::new(0);
/// `air_fire_trace` (for tests): what happened, by turns; each the time (us, 40 bits), what (8
/// bits) and a number (16 bits).
static TRACE: AtomicBool = AtomicBool::new(false);
static KEPT: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];
static KEPT_N: AtomicUsize = AtomicUsize::new(0);
static KEPT_TOLD: AtomicUsize = AtomicUsize::new(0);
static SIGNS: AtomicU32 = AtomicU32::new(u32::MAX);
/// The time in the air: when it began and when it was last seen (us; 0: none yet).
static AIR_FROM: AtomicU64 = AtomicU64::new(0);
static AIR_LAST: AtomicU64 = AtomicU64::new(0);

/// The player's graph of the gun and the task it tells.
static GRAPH: AtomicUsize = AtomicUsize::new(0);
static TASK: AtomicUsize = AtomicUsize::new(0);

/// In this time in the air: no answered yes and yes answered no by each part, in the order of
/// their bits; the last one is "taken" said yes (answered or not).
static DONE: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];
/// The state changes of the gun's graph in this time in the air, two digits each, newest last.
static STATES: AtomicU64 = AtomicU64::new(0);
/// Gun states told: how many, and how often the graph seen was another one.
static CHANGES: AtomicU32 = AtomicU32::new(0);
static GRAPHS: AtomicU32 = AtomicU32::new(0);
/// Shots when it began; since then, pulls of the trigger, and whether one is held.
static SHOTS: AtomicU32 = AtomicU32::new(0);
static PULLS: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
/// The first shot of this time in the air (us; 0: none yet).
static FIRST_US: AtomicU64 = AtomicU64::new(0);
/// For the log ([`tick`]): a time in the air is open; how many were told.
static OPEN: AtomicBool = AtomicBool::new(false);
static SAID: AtomicU32 = AtomicU32::new(0);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set_parts(parts: u32) {
    PARTS.store(parts, Ordering::Relaxed);
}

pub fn set_trace(on: bool) {
    TRACE.store(on, Ordering::Relaxed);
}

/// Keeps one thing that happened for the trace.
fn keep(what: u8, n: u16) {
    if TRACE.load(Ordering::Relaxed) {
        let i = KEPT_N.fetch_add(1, Ordering::Relaxed) % KEPT.len();
        KEPT[i].store(
            viper_rt::sys::now_us() << 24 | u64::from(what) << 16 | u64::from(n),
            Ordering::Relaxed,
        );
    }
}

/// For tests: 0 no; n: each time in the air with a trigger pulled, the next of the first n + 1 of
/// [`TRIED`].
pub fn set_ab(n: u32) {
    AB.store(n.min(TRIED.len() as u32 - 1), Ordering::Relaxed);
}

fn part(bit: u32) -> bool {
    PARTS.load(Ordering::Relaxed) & bit != 0
}

fn did(bit: u32) {
    DONE[bit.trailing_zeros() as usize].fetch_add(1, Ordering::Relaxed);
}

/// Whether the gun stays in the hand: `air` and `pull`, how long ago the body left the ground and
/// a trigger was last pulled (us).
fn stays(air: u64, pull: u64) -> bool {
    air < REST_US || pull < WANTED_US
}

/// What the graph of the gun is answered in the air, if not the game's `yes`: it is in `now` and
/// asks for `to`; `wanted`: a trigger pulled a moment ago, with rounds.
fn step_answer(parts: u32, now: u32, to: u32, yes: bool, wanted: bool) -> Option<(bool, u32)> {
    let (answer, bit) = match (now, to) {
        (LOW, READY) if wanted => (true, PART_RAISE),
        // Raised again from the start it waits before it fires.
        (READY, READY) => (false, PART_ONCE),
        (READY, RELOAD) => return None,
        (READY, _) if wanted => (false, PART_KEEP),
        _ => return None,
    };
    (answer != yes && parts & bit != 0).then_some((answer, bit))
}

/// Once a frame (the camera's hook): the player's `ped`, whether it is on foot with a weapon out,
/// and how far the triggers are pulled at most.
///
/// # Safety
/// `ped` is the live local player.
pub unsafe fn frame(now_us: u64, ped: usize, gun: bool, trigger: f32) {
    let at = crate::probe::part(ped, MOVE_KIND, MOVE_AIR + 1).unwrap_or(0);
    MOVE.store(at, Ordering::Relaxed);
    PED.store(ped, Ordering::Relaxed);
    FRAME_US.store(now_us, Ordering::Relaxed);
    if gun {
        GUN_US.store(now_us, Ordering::Relaxed);
    }
    if TRACE.load(Ordering::Relaxed) {
        let body = crate::probe::part(ped, BODY_KIND, BODY_STANDS + 1);
        let stands = body.map_or(2, |b| {
            u32::from(rd::<u8>(b + BODY_STANDS) & BODY_STANDS_BIT != 0)
        });
        let mark = if at == 0 {
            2
        } else {
            u32::from(rd::<u8>(at + MOVE_AIR))
        };
        let signs = stands * 10 + mark;
        if SIGNS.swap(signs, Ordering::Relaxed) != signs {
            keep(b's', signs as u16);
        }
    }
    let pulled = trigger > PULLED;
    if pulled {
        PULL_US.store(now_us, Ordering::Relaxed);
    }
    if pulled && !HELD.swap(pulled, Ordering::Relaxed) {
        keep(b'p', 1);
        PULLS.fetch_add(1, Ordering::Relaxed);
    } else if !pulled {
        HELD.store(false, Ordering::Relaxed);
    }
    air(now_us);
    if OPEN.load(Ordering::Relaxed)
        && FIRST_US.load(Ordering::Relaxed) == 0
        && crate::pose::shots_mine() != SHOTS.load(Ordering::Relaxed)
    {
        FIRST_US.store(now_us, Ordering::Relaxed);
    }
}

/// How long the body has been in the air (us), also for a moment after it; `None`: on the ground,
/// in the water, or not known.
unsafe fn air(now_us: u64) -> Option<u64> {
    let at = MOVE.load(Ordering::Relaxed);
    if at == 0 || now_us.saturating_sub(FRAME_US.load(Ordering::Relaxed)) > FRESH_US {
        return None;
    }
    if MOVE_WORDS.iter().any(|w| rd::<u32>(at + w) == MOVE_WATER) {
        return None;
    }
    let last = AIR_LAST.load(Ordering::Relaxed);
    let over = last == 0 || now_us.saturating_sub(last) > AFTER_US;
    let since = |at: &AtomicU64| match at.load(Ordering::Relaxed) {
        0 => u64::MAX,
        at => now_us.saturating_sub(at),
    };
    if since(&JUMP_US) < JUMP_MOST_US || since(&AIR_US) < AIR_MOST_US {
        if over {
            AIR_FROM.store(now_us, Ordering::Relaxed);
            for n in &DONE {
                n.store(0, Ordering::Relaxed);
            }
            STATES.store(0, Ordering::Relaxed);
            CHANGES.store(0, Ordering::Relaxed);
            GRAPHS.store(0, Ordering::Relaxed);
            PULLS.store(u32::from(HELD.load(Ordering::Relaxed)), Ordering::Relaxed);
            SHOTS.store(crate::pose::shots_mine(), Ordering::Relaxed);
            FIRST_US.store(0, Ordering::Relaxed);
            let ab = AB.load(Ordering::Relaxed);
            if ab != 0 {
                let turn = TURN.load(Ordering::Relaxed) % (ab + 1);
                PARTS.store(TRIED[turn as usize], Ordering::Relaxed);
            }
            OPEN.store(true, Ordering::Relaxed);
        }
        AIR_LAST.store(now_us, Ordering::Relaxed);
    } else if over {
        return None;
    }
    Some(now_us.saturating_sub(AIR_FROM.load(Ordering::Relaxed)))
}

/// Whether `ped` is the player in the air with a gun that stays in its hand.
unsafe fn flying(ped: usize) -> bool {
    if ped == 0
        || !on()
        || ped != PED.load(Ordering::Relaxed)
        || ped != viper_rt::engine::local_ped()
        || !crate::spread::is_live()
    {
        return false;
    }
    let now = viper_rt::sys::now_us();
    if now.saturating_sub(GUN_US.load(Ordering::Relaxed)) > FRESH_US {
        return false;
    }
    air(now).is_some_and(|air| stays(air, now.saturating_sub(PULL_US.load(Ordering::Relaxed))))
}

/// Whether something else has the player's body in the air, as the game says it.
unsafe fn taken(ped: usize) -> bool {
    if !TAKEN_OK.load(Ordering::Relaxed) {
        return false;
    }
    let f: unsafe extern "system" fn(u32) -> u8 =
        core::mem::transmute(viper_rt::hooks::game_base() + TAKEN_RVA);
    let yes = f(viper_rt::engine::entity_id(ped)) != 0;
    if yes {
        did(PART_TAKEN);
    }
    yes
}

/// The game's `out` with its answer (the low byte) changed.
fn with(out: usize, yes: bool) -> usize {
    (out & !0xFF) | usize::from(yes)
}

unsafe extern "system" fn use_detour(ped: usize, weapon: usize, data: usize, flag: usize) -> usize {
    let original = USE.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    let out = f(ped, weapon, data, flag);
    if ped != 0 && ped == PED.load(Ordering::Relaxed) && out & 0xFF == 0 {
        keep(b'u', 0);
    }
    if out & 0xFF == 0
        && (weapon != 0 || data != 0)
        && part(PART_USE)
        && flying(ped)
        && (!taken(ped) || part(PART_TAKEN))
    {
        did(PART_USE);
        return with(out, true);
    }
    out
}

unsafe extern "system" fn sprint_detour(task: usize, b: usize, c: usize, d: usize) -> usize {
    let original = SPRINT.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    let out = f(task, b, c, d);
    if out & 0xFF != 0 {
        keep(b'r', 1);
    }
    if out & 0xFF != 0 && part(PART_SPRINT) && flying(rd::<usize>(task + TASK_PED)) {
        did(PART_SPRINT);
        return with(out, false);
    }
    out
}

unsafe extern "system" fn blocked_detour(ped: usize, data: usize, c: usize, d: usize) -> usize {
    let original = BLOCKED.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    let out = f(ped, data, c, d);
    if out & 0xFF != 0 && ped == PED.load(Ordering::Relaxed) {
        keep(b'b', 1);
    }
    if out & 0xFF != 0 && part(PART_BLOCKED) && flying(ped) {
        did(PART_BLOCKED);
        return with(out, false);
    }
    out
}

/// The number of the state of a graph at `state`.
unsafe fn state_id(state: usize) -> Option<u32> {
    plausible(state).then(|| rd::<u32>(state + STATE_ID))
}

/// Whether `graph` tells `task`, and that is the player's (`GRAPH` may be another one's by now).
unsafe fn tells(graph: usize, task: usize, ped: usize) -> bool {
    let (list, n) = (
        rd::<usize>(graph + GRAPH_TELLS),
        rd::<u16>(graph + GRAPH_TELLS_N),
    );
    plausible(list)
        && plausible(task)
        && (0..usize::from(n.min(8))).any(|i| rd::<usize>(list + i * 16) == task)
        && rd::<usize>(task + TASK_PED) == ped
}

/// The state (its number) `step` of `graph` leads to.
unsafe fn leads_to(graph: usize, step: usize) -> Option<u32> {
    let def = rd::<usize>(graph + GRAPH_DEF);
    if !plausible(def) {
        return None;
    }
    let (states, n) = (rd::<usize>(def + DEF_STATES), rd::<u16>(def + DEF_STATES_N));
    if !plausible(states) {
        return None;
    }
    let key = rd::<u32>(step + STEP_TO);
    (0..usize::from(n.min(64)))
        .map(|i| rd::<usize>(states + i * 8))
        .find(|&s| plausible(s) && rd::<u32>(s) == key)
        .and_then(|s| state_id(s))
}

unsafe extern "system" fn step_detour(graph: usize, step: usize, c: usize, d: usize) -> usize {
    let original = STEP.original();
    if original == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    let out = f(graph, step, c, d);
    if graph == 0 || graph != GRAPH.load(Ordering::Relaxed) || !plausible(step) {
        return out;
    }
    let ped = PED.load(Ordering::Relaxed);
    if !flying(ped) || !tells(graph, TASK.load(Ordering::Relaxed), ped) {
        return out;
    }
    let pull = PULL_US.load(Ordering::Relaxed);
    let wanted =
        viper_rt::sys::now_us().saturating_sub(pull) < WANTED_US && !crate::magazine::empty();
    let (Some(now), Some(to)) = (
        state_id(rd::<usize>(graph + GRAPH_STATE)),
        leads_to(graph, step),
    ) else {
        return out;
    };
    match step_answer(
        PARTS.load(Ordering::Relaxed),
        now,
        to,
        out & 0xFF != 0,
        wanted,
    ) {
        Some((yes, bit)) => {
            did(bit);
            with(out, yes)
        }
        None => out,
    }
}

unsafe extern "system" fn told_detour(task: usize, event: usize, c: usize, d: usize) -> usize {
    let original = TOLD.original();
    if original == 0 {
        return 0;
    }
    let ped = PED.load(Ordering::Relaxed);
    if ped != 0
        && plausible(task)
        && plausible(event)
        && rd::<usize>(task + TASK_PED) == ped
        && ped == viper_rt::engine::local_ped()
    {
        let graph = rd::<usize>(event + EVENT_GRAPH);
        if plausible(graph) {
            TASK.store(task, Ordering::Relaxed);
            if GRAPH.swap(graph, Ordering::Relaxed) != graph {
                GRAPHS.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(id) = state_id(rd::<usize>(event + 0x20)) {
                keep(b'g', id as u16);
                let before = STATES.load(Ordering::Relaxed);
                STATES.store(before << 8 | u64::from(id.min(99) + 1), Ordering::Relaxed);
                CHANGES.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    f(task, event, c, d)
}

/// Whether a task at `state` (the jump's, or else the in-air one's) has the body in the air.
fn has_it_up(jump: bool, state: i32) -> bool {
    if jump {
        state == 1
    } else {
        state == 2 || state == 3
    }
}

unsafe extern "system" fn set_detour(task: usize, state: i32, c: usize, d: usize) -> usize {
    let original = SET.original();
    if original == 0 {
        return 0;
    }
    let ped = PED.load(Ordering::Relaxed);
    if ped != 0 && plausible(task) && rd::<usize>(task + TASK_PED) == ped {
        let vt = rd::<usize>(task).wrapping_sub(viper_rt::hooks::game_base());
        let what = match vt {
            JUMP_VT => b'J',
            AIR_VT => b'A',
            FOOT_VT => b'C',
            GUN_VT => b'G',
            WEAPON_VT => b'W',
            _ => 0,
        };
        if what != 0 {
            // The state it leaves: bits 18 to 24 of the word at +0xd0.
            let from = rd::<u32>(task + 0xD0) >> 18 & 0x7F;
            keep(what, (from * 100 + (state & 0x7F) as u32) as u16);
        }
        if vt == JUMP_VT || vt == AIR_VT {
            let (held, at) = if vt == JUMP_VT {
                (&JUMP_TASK, &JUMP_US)
            } else {
                (&AIR_TASK, &AIR_US)
            };
            if has_it_up(vt == JUMP_VT, state) {
                if held.swap(task, Ordering::Relaxed) != task || at.load(Ordering::Relaxed) == 0 {
                    at.store(viper_rt::sys::now_us(), Ordering::Relaxed);
                }
            } else {
                at.store(0, Ordering::Relaxed);
            }
        }
    }
    let f: unsafe extern "system" fn(usize, i32, usize, usize) -> usize =
        core::mem::transmute(original);
    f(task, state, c, d)
}

/// Puts the detours in (home thread). The text says how it went.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start() -> String {
    let base = viper_rt::hooks::game_base();
    let taken = base != 0 && rd::<[u8; TAKEN_CODE.len()]>(base + TAKEN_RVA) == TAKEN_CODE;
    TAKEN_OK.store(taken, Ordering::Relaxed);
    let say = |r| match r {
        Ok(how) => String::from(how),
        Err(e) => alloc::format!("NOT in: {e}"),
    };
    alloc::format!(
        "can it be used: {}; sprint: {}; blocked: {}; its states: {}, {}; in the air: {}; the body taken: {}",
        say(USE.install(use_detour as *const () as usize)),
        say(SPRINT.install(sprint_detour as *const () as usize)),
        say(BLOCKED.install(blocked_detour as *const () as usize)),
        say(TOLD.install(told_detour as *const () as usize)),
        say(STEP.install(step_detour as *const () as usize)),
        say(SET.install(set_detour as *const () as usize)),
        if taken { "known" } else { "NOT known" }
    )
}

pub fn unload() {
    for r in [&USE, &SPRINT, &BLOCKED, &STEP, &TOLD, &SET] {
        r.release();
    }
}

/// The gun's states packed in [`STATES`], oldest first.
fn states_text(packed: u64) -> String {
    let mut out = String::new();
    for b in packed.to_be_bytes().into_iter().filter(|&b| b != 0) {
        out += &alloc::format!(" {}", b - 1);
    }
    out
}

/// The trace's line: what was kept since the last one (the time in seconds, what, the number).
fn tell_trace() {
    if !TRACE.load(Ordering::Relaxed) {
        return;
    }
    let (n, told) = (
        KEPT_N.load(Ordering::Relaxed),
        KEPT_TOLD.load(Ordering::Relaxed),
    );
    if n == told {
        return;
    }
    let from = told.max(n.saturating_sub(KEPT.len()));
    let mut line = String::new();
    for i in from..n {
        let v = KEPT[i % KEPT.len()].load(Ordering::Relaxed);
        line += &alloc::format!(
            " {:.3}{}{}",
            (v >> 24) as f64 / 1.0e6,
            (v >> 16) as u8 as char,
            v & 0xFFFF
        );
    }
    KEPT_TOLD.store(n, Ordering::Relaxed);
    viper::log!("vr air trace ({} lost):{line}", from - told);
}

/// Once a run of the timer with the VR camera on: tells in the log a time in the air with a gun
/// out that is over.
pub fn tick(now_us: u64) {
    tell_trace();
    let last = AIR_LAST.load(Ordering::Relaxed);
    if now_us.saturating_sub(last) <= 2 * AFTER_US || !OPEN.swap(false, Ordering::Relaxed) {
        return;
    }
    let from = AIR_FROM.load(Ordering::Relaxed);
    if PULLS.load(Ordering::Relaxed) != 0 {
        TURN.fetch_add(1, Ordering::Relaxed);
    }
    // (The gun gone for most of it still counts: it is what this is about.)
    if GUN_US.load(Ordering::Relaxed) + 1_000_000 < from
        || last.saturating_sub(from) < 100_000
        || SAID.fetch_add(1, Ordering::Relaxed) >= TOLD_MAX
    {
        return;
    }
    let n = |bit: u32| DONE[bit.trailing_zeros() as usize].load(Ordering::Relaxed);
    viper::log!(
        "vr air fire ({}, parts {:#x}): {:.2} s in the air, {} pulls, {} shots (the first after {:.2} s) | answered: can be used {}, not put away for the sprint {}, not blocked {}, raised {}, kept raised {}, not started again {}; taken {} | the gun's states {}:{}, graphs {}",
        if on() { "on" } else { "off" },
        PARTS.load(Ordering::Relaxed),
        last.saturating_sub(from) as f32 / 1.0e6,
        PULLS.load(Ordering::Relaxed),
        crate::pose::shots_mine().wrapping_sub(SHOTS.load(Ordering::Relaxed)),
        match FIRST_US.load(Ordering::Relaxed) {
            0 => -1.0,
            at => at.saturating_sub(from) as f32 / 1.0e6,
        },
        n(PART_USE),
        n(PART_SPRINT),
        n(PART_BLOCKED),
        n(PART_RAISE),
        n(PART_KEEP),
        n(PART_ONCE),
        n(PART_TAKEN),
        CHANGES.load(Ordering::Relaxed),
        states_text(STATES.load(Ordering::Relaxed)),
        GRAPHS.load(Ordering::Relaxed)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_moved_start_is_long_enough_for_the_jump() {
        for r in [&USE, &SPRINT, &BLOCKED, &STEP, &TOLD, &SET] {
            assert!(r.prologue.len() >= 14, "{:#x}", r.rva);
        }
    }

    #[test]
    fn the_gun_stays_in_a_jump_and_in_a_long_fall_while_it_fires() {
        assert!(stays(0, u64::MAX) && stays(2_000_000, u64::MAX));
        assert!(!stays(3_000_000, u64::MAX));
        assert!(stays(3_000_000, 400_000));
    }

    #[test]
    fn a_pull_raises_the_gun_and_keeps_it_up() {
        assert_eq!(
            step_answer(ALL, LOW, READY, false, true),
            Some((true, PART_RAISE))
        );
        assert_eq!(
            step_answer(ALL, READY, LOW, true, true),
            Some((false, PART_KEEP))
        );
        // With no pull the game's own answers stand, but for a start from the beginning.
        assert_eq!(step_answer(ALL, LOW, READY, false, false), None);
        assert_eq!(step_answer(ALL, READY, LOW, true, false), None);
        assert_eq!(
            step_answer(ALL, READY, READY, true, false),
            Some((false, PART_ONCE))
        );
    }

    #[test]
    fn the_games_answer_is_told_apart_from_ours() {
        // Already what it should be: nothing to change.
        assert_eq!(step_answer(ALL, LOW, READY, true, true), None);
        assert_eq!(step_answer(ALL, READY, LOW, false, true), None);
        // A reload goes on, and states not known are the game's.
        assert_eq!(step_answer(ALL, READY, RELOAD, true, true), None);
        assert_eq!(step_answer(ALL, RELOAD, LOW, true, true), None);
        assert_eq!(step_answer(ALL, 15, READY, false, true), None);
        // Each part on its own.
        assert_eq!(step_answer(PART_USE, LOW, READY, false, true), None);
    }

    #[test]
    fn the_tasks_say_when_the_body_is_up() {
        assert!(has_it_up(true, 1) && !has_it_up(true, 2) && !has_it_up(true, 0));
        assert!(has_it_up(false, 2) && has_it_up(false, 3) && !has_it_up(false, 4));
    }

    #[test]
    fn only_the_answer_changes() {
        assert_eq!(with(0xABCD_00, true), 0xABCD_01);
        assert_eq!(with(0xABCD_01, false), 0xABCD_00);
    }

    #[test]
    fn the_states_are_told_in_order() {
        assert_eq!(states_text(0), "");
        assert_eq!(states_text((1 << 8 | 2) << 8 | 10), " 0 1 9");
    }
}
