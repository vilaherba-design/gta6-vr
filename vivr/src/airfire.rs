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
//! Changed for this mod: written again in Rust; the gun stays also with the trigger at
//! rest for the first seconds (theirs: only when it is wanted); the on-foot controller is sent to
//! its gun state when the trigger is pulled (theirs holds the pad's aim button, which does the
//! same), and held in it only while the gun's tasks are seen alive; a fall with no task of its own is seen by how fast the body comes down.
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

/// A task's state is set: (task, state). The player's jump task and in-air task say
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
const AIR_MOST_US: u64 = 10_000_000;
/// With no such task: coming down this fast (m/s) while the game keeps the gun from the player, the
/// body is falling; then it is while it comes down faster than the second. Faster than the last it
/// was put there.
const FALLS: f32 = -1.5;
const FALLS_ON: f32 = -1.0;
const FALLS_MOST: f32 = -70.0;
/// How long the game's no and a fall seen count (us), and over how long a speed is measured.
const NO_US_MOST: u64 = 150_000;
/// While falling the no may be this old: on stairs or a slope the game says yes again.
const NO_ON_US_MOST: u64 = 300_000;
const FALL_US_MOST: u64 = 80_000;
const SPEED_US: u64 = 40_000;

/// "What should the player do on foot now": (the on-foot controller, ped) -> the number of its next
/// state. Called from its own choice (game+0xf1b640) each frame it is in state 1. In a jump it never
/// gives the gun's, whatever the trigger does (seen in the game).
const NEXT_RVA: u32 = 0x00BC_0B90;
/// push r15, r14, r13, r12, rsi, rdi, rbp, rbx; sub rsp, 0x68.
const NEXT_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x68,
];
static NEXT: Relay = Relay::new(
    NEXT_RVA,
    &NEXT_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIRF7\0"),
);
/// Its states: nothing in particular, and with a gun (makes the gun's task).
const FOOT_IDLE: u32 = 1;
const FOOT_GUN: u32 = 5;
/// The last state of the gun's task and of the weapon's.
const GUN_DONE: i32 = 3;
/// At most this often the gun is brought up after one pull of the trigger, and held so in one time
/// in the air: past it something else is going on, and the game does as it likes.
const DRAWS_MOST: u32 = 12;
const HOLDS_MOST: u32 = 240;
/// The gun's and the weapon's tasks are made within this long of the controller's gun state (us).
const MADE_US: u64 = 100_000;
/// A task's mark is checked against the task itself from this long after it was made (us): the
/// detour writes it just before the game sets the state.
const SETTLED_US: u64 = 50_000;
/// A task's word with its state in bits 18 to 24 (set by game+0x546c920).
const TASK_STATE: usize = 0xD0;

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
/// last by game+0x4ead8e0 (not set in a plain jump or fall: seen in the game), and two words
/// whose 2 is a no of its own there. Both only for the trace.
const MOVE_KIND: u16 = 44;
const MOVE_AIR: usize = 0xEC8;
const MOVE_WORDS: [usize; 2] = [0x14, 0x18];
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
/// The gun brought up in the air by a pull of the trigger.
const PART_DRAW: u32 = 128;
/// And held there: the controller leaves its gun state at once in a jump on the spot.
const PART_HOLD: u32 = 256;
pub const ALL: u32 = PART_USE
    | PART_SPRINT
    | PART_BLOCKED
    | PART_RAISE
    | PART_KEEP
    | PART_ONCE
    | PART_DRAW
    | PART_HOLD;

/// What `air_fire_ab` (for tests) goes through, one each time in the air: as many of these as it
/// says, and one more.
const TRIED: [u32; 5] = [ALL, 0, ALL & !PART_HOLD, ALL & !PART_ONCE, ALL | PART_TAKEN];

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
/// And with the trace on.
const TOLD_TRACED: u32 = 400;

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
/// When a fall with no task was last seen, and when the game last kept the gun from the player (us).
static FALL_US: AtomicU64 = AtomicU64::new(0);
static NO_US: AtomicU64 = AtomicU64::new(0);
/// The height the speed is measured from (a float's bits) and when (us), and that speed.
static FROM_Z: AtomicU32 = AtomicU32::new(0);
static FROM_US: AtomicU64 = AtomicU64::new(0);
static SPEED: AtomicU32 = AtomicU32::new(0);
/// The gun's task and the weapon's in it since the on-foot controller went to its gun state (0: not
/// made, or ended), and when it went (us).
static GUN_TASK: AtomicUsize = AtomicUsize::new(0);
static WEAPON_TASK: AtomicUsize = AtomicUsize::new(0);
static GUN_FROM: AtomicU64 = AtomicU64::new(0);
/// The gun's task, or the weapon's in it, ended since then: the controller may leave that state, to
/// make another.
static GUN_OVER: AtomicBool = AtomicBool::new(false);
/// How often the gun was brought up since the trigger was pulled, and the controller held in its
/// gun state in this time in the air.
static DRAWN: AtomicU32 = AtomicU32::new(0);
static HOLDS: AtomicU32 = AtomicU32::new(0);
/// For the trace: how far the gun's hand is from where it should be, and the eyes' height and
/// distance from the body's place (cm).
static SHORT: AtomicU32 = AtomicU32::new(0);
static EYES: AtomicU32 = AtomicU32::new(0);
static AHEAD: AtomicU32 = AtomicU32::new(0);
/// The last choice kept for the trace.
static CHOICE: AtomicU32 = AtomicU32::new(0);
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
/// their bits; that of "taken" is its yes (answered or not).
static DONE: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
/// The state changes of the gun's graph in this time in the air, two digits each, newest last.
static STATES: AtomicU64 = AtomicU64::new(0);
/// Gun states told: how many, and how often the graph seen was another one.
static CHANGES: AtomicU32 = AtomicU32::new(0);
static GRAPHS: AtomicU32 = AtomicU32::new(0);
/// Shots when it began; since then, pulls of the trigger, and whether one is held.
static SHOTS: AtomicU32 = AtomicU32::new(0);
static PULLS: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
/// Shots while it was still in the air.
static UP_SHOTS: AtomicU32 = AtomicU32::new(0);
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

/// For the trace, in the air: how far (m) the gun's hand ended from where it should be.
pub fn hand_short(m: f32) {
    sample(&SHORT, b'h', m);
}

/// For the trace, in the air: where the eyes are from the body's place (m): how high, and how far
/// to a side or ahead.
pub fn eyes(off: viper_rt::math::Vec3) {
    sample(&EYES, b'e', off.z);
    sample(&AHEAD, b'x', libm::sqrtf(off.x * off.x + off.y * off.y));
}

/// Keeps `m` in cm when it changed by 2 or more.
fn sample(last: &AtomicU32, what: u8, m: f32) {
    if TRACE.load(Ordering::Relaxed) && OPEN.load(Ordering::Relaxed) && m.is_finite() {
        let cm = (m * 100.0).max(0.0) as u32;
        if cm.abs_diff(last.load(Ordering::Relaxed)) >= 2 {
            last.store(cm, Ordering::Relaxed);
            keep(what, cm as u16);
        }
    }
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

/// Whether the body falls, with no task that says it: coming down at `speed` (m/s, up is more than
/// 0); `was`: it fell a moment ago; `no_us`: how long ago the game kept the gun from the player.
fn falls(speed: f32, was: bool, no_us: u64) -> bool {
    let (most, no) = if was {
        (FALLS_ON, NO_ON_US_MOST)
    } else {
        (FALLS, NO_US_MOST)
    };
    speed > FALLS_MOST && speed < most && no_us < no
}

/// Whether `task` is still the player's one with the code `vt`: a task that is thrown away (a body
/// knocked down, a script) sets no last state.
unsafe fn alive(task: usize, vt: usize, ped: usize) -> bool {
    crate::head::readable(task, TASK_STATE + 4)
        && rd::<usize>(task).wrapping_sub(viper_rt::hooks::game_base()) == vt
        && rd::<usize>(task + TASK_PED) == ped
}

/// Whether the gun's tasks are there, or about to be made.
unsafe fn gun_lives(now_us: u64, ped: usize) -> bool {
    let new = now_us.saturating_sub(GUN_FROM.load(Ordering::Relaxed)) < MADE_US;
    let there = |at: &AtomicUsize, vt| match at.load(Ordering::Relaxed) {
        0 => new,
        task => alive(task, vt, ped),
    };
    !GUN_OVER.load(Ordering::Relaxed) && there(&GUN_TASK, GUN_VT) && there(&WEAPON_TASK, WEAPON_VT)
}

/// Forgets a jump or a fall whose task is gone.
unsafe fn forget(now_us: u64, ped: usize) {
    for (jump, held, at) in [(true, &JUMP_TASK, &JUMP_US), (false, &AIR_TASK, &AIR_US)] {
        let (task, from) = (held.load(Ordering::Relaxed), at.load(Ordering::Relaxed));
        if from == 0 || now_us.saturating_sub(from) < SETTLED_US {
            continue;
        }
        let vt = if jump { JUMP_VT } else { AIR_VT };
        if !(alive(task, vt, ped) && has_it_up(jump, state_of(task))) {
            at.store(0, Ordering::Relaxed);
        }
    }
}

/// The state `task` is in.
unsafe fn state_of(task: usize) -> i32 {
    (rd::<u32>(task + TASK_STATE) >> 18 & 0x7F) as i32
}

/// Measures how fast the body goes up or down.
unsafe fn measure(now_us: u64, ped: usize) {
    let z = viper_rt::engine::position(ped).z;
    let dt = now_us.saturating_sub(FROM_US.load(Ordering::Relaxed));
    if dt < SPEED_US || !z.is_finite() {
        return;
    }
    let from = f32::from_bits(FROM_Z.swap(z.to_bits(), Ordering::Relaxed));
    FROM_US.store(now_us, Ordering::Relaxed);
    let speed = if dt < 500_000 {
        (z - from) / (dt as f32 / 1.0e6)
    } else {
        0.0
    };
    SPEED.store(speed.to_bits(), Ordering::Relaxed);
}

/// Once a frame (the camera's hook): the player's `ped`, whether it is on foot and on its feet (or
/// in the air) with a weapon out that fires, and how far the gun hand's trigger is pulled.
///
/// # Safety
/// `ped` is the live local player.
pub unsafe fn frame(now_us: u64, ped: usize, gun: bool, trigger: f32) {
    let at = crate::probe::part(ped, MOVE_KIND, MOVE_AIR + 1).unwrap_or(0);
    MOVE.store(at, Ordering::Relaxed);
    if PED.swap(ped, Ordering::Relaxed) != ped {
        // Another body (after a death, another character): nothing of the last one's counts.
        for at in [&JUMP_US, &AIR_US, &FALL_US, &NO_US, &AIR_LAST, &GUN_FROM] {
            at.store(0, Ordering::Relaxed);
        }
        for task in [&GUN_TASK, &WEAPON_TASK, &GRAPH, &TASK] {
            task.store(0, Ordering::Relaxed);
        }
    }
    forget(now_us, ped);
    FRAME_US.store(now_us, Ordering::Relaxed);
    if gun {
        GUN_US.store(now_us, Ordering::Relaxed);
    }
    measure(now_us, ped);
    let ago = |at: &AtomicU64| now_us.saturating_sub(at.load(Ordering::Relaxed));
    if gun
        && falls(
            f32::from_bits(SPEED.load(Ordering::Relaxed)),
            ago(&FALL_US) < FALL_US_MOST,
            ago(&NO_US),
        )
    {
        if ago(&FALL_US) >= FALL_US_MOST {
            keep(b'f', 1);
        }
        FALL_US.store(now_us, Ordering::Relaxed);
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
        let words = if at == 0 {
            0
        } else {
            MOVE_WORDS
                .map(|w| rd::<u32>(at + w).min(9))
                .iter()
                .fold(0, |n, w| n * 10 + w)
        };
        let signs = words * 100 + stands * 10 + mark;
        if SIGNS.swap(signs, Ordering::Relaxed) != signs {
            keep(b's', signs as u16);
        }
    }
    let pulled = trigger > PULLED;
    if pulled {
        PULL_US.store(now_us, Ordering::Relaxed);
    }
    if pulled && !HELD.swap(pulled, Ordering::Relaxed) {
        DRAWN.store(0, Ordering::Relaxed);
        keep(b'p', 1);
        PULLS.fetch_add(1, Ordering::Relaxed);
    } else if !pulled {
        HELD.store(false, Ordering::Relaxed);
    }
    if air(now_us).is_some() && AIR_LAST.load(Ordering::Relaxed) == now_us {
        UP_SHOTS.store(
            crate::pose::shots_mine().wrapping_sub(SHOTS.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
    }
    if OPEN.load(Ordering::Relaxed)
        && FIRST_US.load(Ordering::Relaxed) == 0
        && crate::pose::shots_mine() != SHOTS.load(Ordering::Relaxed)
    {
        FIRST_US.store(now_us, Ordering::Relaxed);
    }
}

/// Whether the body is in the air right now.
fn is_up(now_us: u64) -> bool {
    let since = |at: &AtomicU64| match at.load(Ordering::Relaxed) {
        0 => u64::MAX,
        at => now_us.saturating_sub(at),
    };
    since(&JUMP_US) < JUMP_MOST_US || since(&AIR_US) < AIR_MOST_US || since(&FALL_US) < FALL_US_MOST
}

/// How long the body has been in the air (us), also for a moment after it; `None`: on the ground, or
/// not known.
unsafe fn air(now_us: u64) -> Option<u64> {
    let at = MOVE.load(Ordering::Relaxed);
    if at == 0 || now_us.saturating_sub(FRAME_US.load(Ordering::Relaxed)) > FRESH_US {
        return None;
    }
    let last = AIR_LAST.load(Ordering::Relaxed);
    let over = last == 0 || now_us.saturating_sub(last) > AFTER_US;
    if is_up(now_us) {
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
            UP_SHOTS.store(0, Ordering::Relaxed);
            HOLDS.store(0, Ordering::Relaxed);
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

/// Whether something else has the player's body in the air, as the game says it: then the game's
/// answers stay. Also when that cannot be asked.
unsafe fn taken(ped: usize) -> bool {
    if !TAKEN_OK.load(Ordering::Relaxed) {
        return true;
    }
    let f: unsafe extern "system" fn(u32) -> u8 =
        core::mem::transmute(viper_rt::hooks::game_base() + TAKEN_RVA);
    let yes = f(viper_rt::engine::entity_id(ped)) != 0;
    if yes {
        did(PART_TAKEN);
    }
    yes && !part(PART_TAKEN)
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
        NO_US.store(viper_rt::sys::now_us(), Ordering::Relaxed);
        keep(b'u', 0);
    }
    if out & 0xFF == 0 && (weapon != 0 || data != 0) && part(PART_USE) && flying(ped) && !taken(ped)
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
    let ped = rd::<usize>(task + TASK_PED);
    if out & 0xFF != 0 && part(PART_SPRINT) && flying(ped) && !taken(ped) {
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
        NO_US.store(viper_rt::sys::now_us(), Ordering::Relaxed);
        keep(b'b', 1);
    }
    if out & 0xFF != 0 && part(PART_BLOCKED) && flying(ped) && !taken(ped) {
        did(PART_BLOCKED);
        return with(out, false);
    }
    out
}

/// Whether the on-foot controller in state `now`, about to choose `next`, is sent to the gun's.
fn draws(now: u32, next: u32, wanted: bool) -> bool {
    wanted && now == FOOT_IDLE && next == FOOT_IDLE
}

/// Whether the on-foot controller, going from state `from` to `to`, may be kept in the gun's.
fn holds(from: u32, to: u32, wanted: bool) -> bool {
    wanted && from == FOOT_GUN && to == FOOT_IDLE
}

/// Whether a trigger was pulled a moment ago and there are rounds.
fn wanted() -> bool {
    viper_rt::sys::now_us().saturating_sub(PULL_US.load(Ordering::Relaxed)) < WANTED_US
        && !crate::magazine::empty()
}

unsafe extern "system" fn next_detour(task: usize, ped: usize, c: usize, d: usize) -> usize {
    let original = NEXT.original();
    if original == 0 {
        // What it gives when it has nothing to say: the state it is in.
        return FOOT_IDLE as usize;
    }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(original);
    let out = f(task, ped, c, d);
    if ped == 0 || ped != PED.load(Ordering::Relaxed) || !plausible(task) {
        return out;
    }
    let now = rd::<u32>(task + TASK_STATE) >> 18 & 0x7F;
    let next = out as u32;
    if TRACE.load(Ordering::Relaxed) {
        let choice = now * 100 + (next & 0x7F);
        if CHOICE.swap(choice, Ordering::Relaxed) != choice {
            keep(b'd', choice as u16);
        }
    }
    if draws(now, next, wanted())
        && part(PART_DRAW)
        && rd::<usize>(task).wrapping_sub(viper_rt::hooks::game_base()) == FOOT_VT
        && flying(ped)
        && is_up(viper_rt::sys::now_us())
        && !taken(ped)
        && DRAWN.fetch_add(1, Ordering::Relaxed) < DRAWS_MOST
    {
        did(PART_DRAW);
        return FOOT_GUN as usize;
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
    let wanted = wanted();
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
        Some((yes, bit)) if !taken(ped) => {
            did(bit);
            with(out, yes)
        }
        _ => out,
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
            // The state it leaves.
            let from = state_of(task) as u32;
            let to = (state & 0x7F) as u32;
            let now_us = viper_rt::sys::now_us();
            match vt {
                // The weapon's own too: seen over in the same frame it began, and with the
                // controller held nothing made another.
                GUN_VT | WEAPON_VT => {
                    let held = if vt == GUN_VT {
                        &GUN_TASK
                    } else {
                        &WEAPON_TASK
                    };
                    if state != GUN_DONE {
                        held.store(task, Ordering::Relaxed);
                    } else if [0, task].contains(&held.load(Ordering::Relaxed)) {
                        GUN_OVER.store(true, Ordering::Relaxed);
                    }
                }
                FOOT_VT if to == FOOT_GUN => {
                    GUN_TASK.store(0, Ordering::Relaxed);
                    WEAPON_TASK.store(0, Ordering::Relaxed);
                    GUN_FROM.store(now_us, Ordering::Relaxed);
                    GUN_OVER.store(false, Ordering::Relaxed);
                }
                // Not when a task of the gun's is over or gone: held, nothing would make another,
                // and the gun would stay dead after the landing.
                FOOT_VT
                    if holds(from, to, wanted())
                        && part(PART_HOLD)
                        && flying(ped)
                        && is_up(now_us)
                        && gun_lives(now_us, ped)
                        && !taken(ped)
                        && HOLDS.fetch_add(1, Ordering::Relaxed) < HOLDS_MOST =>
                {
                    did(PART_HOLD);
                    // As if it had not been asked: it stays in its state.
                    return 0;
                }
                _ => {}
            }
            keep(what, (from * 100 + to) as u16);
        }
        if vt == JUMP_VT || vt == AIR_VT {
            let (held, at) = if vt == JUMP_VT {
                (&JUMP_TASK, &JUMP_US)
            } else {
                (&AIR_TASK, &AIR_US)
            };
            if has_it_up(vt == JUMP_VT, state) {
                // (The same place in memory may be another jump's.)
                if held.swap(task, Ordering::Relaxed) != task
                    || at.load(Ordering::Relaxed) == 0
                    || !has_it_up(vt == JUMP_VT, state_of(task))
                {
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
        "can it be used: {}; sprint: {}; blocked: {}; its states: {}, {}; in the air: {}; brought up: {}; the body taken: {}",
        say(USE.install(use_detour as *const () as usize)),
        say(SPRINT.install(sprint_detour as *const () as usize)),
        say(BLOCKED.install(blocked_detour as *const () as usize)),
        say(TOLD.install(told_detour as *const () as usize)),
        say(STEP.install(step_detour as *const () as usize)),
        say(SET.install(set_detour as *const () as usize)),
        say(NEXT.install(next_detour as *const () as usize)),
        if taken { "known" } else { "NOT known" }
    )
}

pub fn unload() {
    for r in [&USE, &SPRINT, &BLOCKED, &STEP, &TOLD, &SET, &NEXT] {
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
    let most = if TRACE.load(Ordering::Relaxed) {
        TOLD_TRACED
    } else {
        TOLD_MAX
    };
    // (The gun gone for most of it still counts: it is what this is about.)
    if !on()
        || GUN_US.load(Ordering::Relaxed) + 1_000_000 < from
        || last.saturating_sub(from) < 100_000
        || SAID.fetch_add(1, Ordering::Relaxed) >= most
    {
        return;
    }
    let n = |bit: u32| DONE[bit.trailing_zeros() as usize].load(Ordering::Relaxed);
    viper::log!(
        "vr air fire (on, parts {:#x}): {:.2} s in the air, {} pulls, {} shots up there, {} with the landing (the first after {:.2} s) | answered: brought up {}, held there {}, can be used {}, not put away for the sprint {}, not blocked {}, raised {}, kept raised {}, not started again {}; taken {} | the gun's states {}:{}, graphs {}",
        PARTS.load(Ordering::Relaxed),
        last.saturating_sub(from) as f32 / 1.0e6,
        PULLS.load(Ordering::Relaxed),
        UP_SHOTS.load(Ordering::Relaxed),
        crate::pose::shots_mine().wrapping_sub(SHOTS.load(Ordering::Relaxed)),
        match FIRST_US.load(Ordering::Relaxed) {
            0 => -1.0,
            at => at.saturating_sub(from) as f32 / 1.0e6,
        },
        n(PART_DRAW),
        n(PART_HOLD),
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
        for r in [&USE, &SPRINT, &BLOCKED, &STEP, &TOLD, &SET, &NEXT] {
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
    fn a_fall_is_seen_without_a_task_and_a_slope_is_not_one() {
        // Down a stair at a run the game does not keep the gun away.
        const LONG: u64 = 1_000_000;
        assert!(!falls(-2.8, false, LONG));
        assert!(falls(-2.8, false, 0) && falls(-1.2, true, 200_000));
        assert!(!falls(-1.2, false, 0) && !falls(0.5, true, 0));
        // Landed on a stair: the game gives the gun back, and the fall is over.
        assert!(!falls(-2.8, true, LONG));
        // Put somewhere else.
        assert!(!falls(-300.0, true, 0));
    }

    #[test]
    fn a_pull_brings_the_gun_up_only_from_doing_nothing() {
        assert!(draws(FOOT_IDLE, FOOT_IDLE, true));
        assert!(!draws(FOOT_IDLE, FOOT_IDLE, false));
        assert!(!draws(FOOT_IDLE, 3, true) && !draws(FOOT_GUN, FOOT_IDLE, true));
    }

    #[test]
    fn the_gun_is_held_up_while_wanted() {
        assert!(holds(FOOT_GUN, FOOT_IDLE, true));
        assert!(!holds(FOOT_GUN, FOOT_IDLE, false));
        // To anything else (a fight, a ladder, cover) it goes.
        assert!(!holds(FOOT_GUN, 2, true) && !holds(3, FOOT_IDLE, true));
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
