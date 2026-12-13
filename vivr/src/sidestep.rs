//! Walking sideways and backwards with empty hands: the half strafe.rs cannot do.
//!
//! With a weapon in the hands the game's aim keeps the body facing the view (strafe.rs). With
//! empty hands the aim does nothing of the kind, and writing the data that follows the aim did
//! not help either (force.rs, 289 tests). So this goes to the code (game_scarlett_master
//! 1.0.2.1).
//!
//! Every frame the game walks a ped's decision tree, and the nodes that hold offer values for 17
//! motion properties; per property the offer with the highest priority wins. The first property
//! is "the ped strafes". Two places read it:
//!
//! * [`PROPERTY_RVA`], `bool f(context, receiver)`: the value of a property from the node that
//!   won it. The motion update calls it for the strafing property and keeps the answer in the
//!   ped's motion data (a flag, and more).
//! * [`IS_STRAFING_RVA`], `bool f(motion_data)`: what the rest of the game asks (about 60 places:
//!   the movement task, the locomotion, the turning...). It answers from an attribute on the
//!   ped's blackboard or, without one, from the function above.
//!
//! Both are detoured (relay.rs): the original runs, and for the player's ped, while the mod asks
//! for it, the answer is "yes". The first one is the deeper: with it the second says "yes" by
//! itself. A detour is in the way of the game's calls only while something uses it (the test, or
//! the `sidestep` setting with VR on); otherwise the game's function runs as it was.
//!
//! A third way in, for comparison in the test: the game's own script command that forces a
//! motion state ([`FORCE_MOTION_STATE_RVA`]) with the state `MotionState_Strafing`.
//!
//! Strafing alone left the body turning to where the ped walks, also once the "yes" was steady
//! (tests in the game, 2026-12-06): while a ped aims, the game also takes the body's orientation
//! from another source. Wherever it comes from, it ends in one small function of the ped's
//! motion data, [`FACING_RVA`] ("the body should face this way"; about 120 places call it). A
//! third detour ("orientation") puts the view's direction there for the player's ped, and notes
//! for the log what the game asked for itself and which code asked.
//!
//! With the body told to face the view and the strafing "yes" steady, the ped still turned
//! about 55 degrees and walked on at its usual speed, while under the game's aim the same
//! function got the same orientation and the ped sidestepped (test of 2026-12-06). What is left
//! between the two are other motion properties. One is a name ("Default" with empty hands,
//! "Aiming" under the aim) that the motion update copies to the ped's blackboard, where the
//! speeds of the gaits and more are chosen by it: a fourth detour ("context", on the function
//! that reads a name-valued property, [`CONTEXT_RVA`]) makes it read "Aiming". Two more are
//! stances, read by [`ENUM_RVA`]: a fifth detour notes their values for the log and ("stance")
//! gives both the value they have under the aim.
//!
//! The name changed the speed and nothing else, and the longer test showed the body turning all
//! the way (test of 2026-12-06, 0.8.4): once the ped strafes, the game does not take the body's
//! direction from [`FACING_RVA`] but from the body-orientation property itself, which the motion
//! update reads with [`QUAT_RVA`]. A sixth detour puts the view's direction there ("body") and,
//! for the facing-orientation property that the same function reads, ("facing").
//!
//! The hook calls that drive all this do not come every frame (in the test: bursts 0.3 s
//! apart), so a "yes" asked for lasts a second ([`HOLD_US`]) and the detours, which run inside
//! the game's own update, do the per-frame part.
//!
//! The test (Shift+Numpad*) walks the ped itself, as force.rs does. Per test: the W key until
//! the body faces the view; the test's name in the log; then the A, D or S key together with the
//! method on every hook call; and the measurement: where the ped moves to from its body, how far
//! its body turned since the method went on, and where it faces from the view. A sidestep is a
//! ped that moves to its own side (or backwards for S) without turning to where it walks; the
//! camera, which swings behind a ped that walks, does not decide it. With a weapon in the hands
//! it runs the game's own aim first, which tells what the game itself answers there. Each test
//! also lists what the ped's motion data held: the strafing flag, the forced state and the node
//! that won each property.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use viper_rt::command::{self as raw, Args};
use viper_rt::engine::{plausible, rd};
use viper_rt::link::game_addr;

use crate::probe::readable;
use crate::relay::{Moved, Relay};

/// "Does this ped strafe?": `bool f(motion_data)`.
pub const IS_STRAFING_RVA: u32 = 0x050A_1410;
/// Its first instructions (push rsi; push rdi; sub rsp, 0x28; mov rax, [rcx+8]; mov rsi, rcx;
/// and rax, -16).
const IS_STRAFING_CODE: [u8; 17] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x41, 0x08, 0x48, 0x89, 0xCE, 0x48, 0x83, 0xE0,
    0xF0,
];

/// The value of a motion property: `bool f(context, receiver)`.
pub const PROPERTY_RVA: u32 = 0x050A_1C90;
/// Its first instructions (push rsi; push rdi; push rbx; sub rsp, 0x40; movzx eax, byte ptr
/// [rip+0x2e68752]): the last one reads through RIP.
const PROPERTY_CODE: [u8; 14] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x0F, 0xB6, 0x05, 0x52, 0x87, 0xE6, 0x02,
];

/// "The body should face this way": `void f(facing_data, orientation)`, with `facing_data` at
/// [`MOTION_FACING`] in a ped's motion data. It keeps the orientation as the one the ped wants
/// (the motion update's last stage calls it with the value of the body-orientation property,
/// and so do tasks and script commands, about 120 places in all, most through a two-instruction
/// stub in front of it).
pub const FACING_RVA: u32 = 0x04E2_C710;
/// Its first instructions (push rsi; push rdi; sub rsp, 0x28; mov rsi, rdx; mov rdi, rcx;
/// lea rax, [rcx+0x50]).
const FACING_CODE: [u8; 16] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xD6, 0x48, 0x89, 0xCF, 0x48, 0x8D, 0x41, 0x50,
];
/// In the orientation: the quaternion (x, y, z, w; 16-byte aligned), the angle added about the
/// vertical (radians), a rate and a kind (the game's own makers of it set 0.5 and 2).
const FACING_ANGLE: usize = 0x10;
const FACING_RATE: usize = 0x14;
const FACING_KIND: usize = 0x18;

/// The value of a name-valued motion property: `void f(out_name, context, receiver)`. The motion
/// update calls it for the property at [`CONTEXT_PROPERTY`] and keeps the name on the ped's
/// blackboard.
pub const CONTEXT_RVA: u32 = 0x0110_4BA0;
/// Its first instructions (push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30;
/// mov eax, [rip+0x59ab5e4]): the last one reads through RIP.
const CONTEXT_CODE: [u8; 16] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x8B, 0x05, 0xE4, 0xB5, 0x9A, 0x05,
];
/// joaat("aiming"): what the property reads while a ped aims a weapon.
pub const AIMING: u32 = 0x09A5_B381;
/// Which of the motion properties is the name, and which are read by [`ENUM_RVA`] (two stances
/// and the mode).
const CONTEXT_PROPERTY: usize = 14;
const ENUM_PROPERTIES: [usize; 3] = [4, 5, 11];

/// The value of an enum-valued motion property: `u8 f(context, receiver)`.
pub const ENUM_RVA: u32 = 0x0529_C4A0;
/// Its first instructions (push rsi; push rdi; push rbx; sub rsp, 0x40; mov al, [rip+0x2c6df44];
/// mov rsi, rcx): the fifth one reads through RIP.
const ENUM_CODE: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x8A, 0x05, 0x44, 0xDF, 0xC6, 0x02, 0x48, 0x89, 0xCE,
];

/// What both stances read while a ped aims a pistol (seen in the game; with empty hands 0 and 2).
const AIM_STANCE: u8 = 3;

/// The value of an orientation-valued motion property: `void f(out_quaternion, context,
/// receiver)`; the quaternion is 16-byte aligned. The motion update calls it for the two
/// properties at [`QUAT_PROPERTIES`]: the body orientation and the facing orientation.
pub const QUAT_RVA: u32 = 0x052C_44F0;
/// Its first instructions (push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30;
/// vmovaps xmm0, [rip+0x2c45f0e]): the last one reads through RIP. RAX holds nothing there: the
/// function takes its arguments in RCX, RDX and R8 and writes RAX before it reads it.
const QUAT_CODE: [u8; 18] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0xC5, 0xF8, 0x28, 0x05, 0x0E, 0x5F,
    0xC4, 0x02,
];
const QUAT_PROPERTIES: [usize; 2] = [1, 6];

/// The handler of the script command that forces a ped's motion state for this frame:
/// `(Handle ped, u32 state, bool, i32 update_now, bool) -> bool`.
pub const FORCE_MOTION_STATE_RVA: u32 = 0x04BC_A100;
/// The handler's first bytes (push rsi, rdi, rbp, rbx; sub rsp, 0x38; cmp dword [rcx+0x10], 0;
/// mov rsi, rcx): checked before the first call.
const FORCE_MOTION_STATE_CODE: [u8; 15] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
];
/// joaat("motionstate_strafing").
pub const MOTION_STATE_STRAFING: u32 = 0x0184_9440;

/// A ped's motion data: its component kind, and in it the ped (tagged in the low four bits), the
/// flags (bit 29: strafing, as the motion update left it), the motion state a script forced and
/// the receivers of the motion properties (pointers; the first is the strafing one).
const MOTION_KIND: u16 = 44;
const MOTION_PED: usize = 0x8;
const MOTION_FLAGS: usize = 0x170;
const MOTION_FLAG_STRAFING: u32 = 1 << 29;
const MOTION_FORCED_STATE: usize = 0x16F0;
const MOTION_RECEIVERS: usize = 0x6AA8;
/// In the motion data: what [`FACING_RVA`] works on.
const MOTION_FACING: usize = 0x14B0;
const RECEIVERS: usize = 17;
/// In a receiver: the node that won this frame (null until the tree was walked). In a node: the
/// property's name, where its value comes from (the operand) and its priority.
const RECEIVER_NODE: usize = 0x8;
const NODE_PROPERTY: usize = 0x1C;
const NODE_OPERAND: usize = 0x20;
const NODE_PRIORITY: usize = 0x28;

/// A "yes" lasts this long after the last hook call that asked for it: if the mod stops being
/// called (a load, the game closing a level), the game gets its own answer back by itself. Long
/// enough for the gaps between hook calls: in the first tests in the game they came 0.3 s apart,
/// and with 0.25 s here the game got its own answer back in every gap.
const HOLD_US: u64 = 1_000_000;

static IS_STRAFING: Relay = Relay::new(
    IS_STRAFING_RVA,
    &IS_STRAFING_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSIDE1\0"),
);
static PROPERTY: Relay = Relay::new(
    PROPERTY_RVA,
    &PROPERTY_CODE,
    Moved::MovzxEaxByteRip(7),
    u64::from_le_bytes(*b"VRPROP1\0"),
);
static SET_FACING: Relay = Relay::new(
    FACING_RVA,
    &FACING_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRFACE1\0"),
);
static CONTEXT: Relay = Relay::new(
    CONTEXT_RVA,
    &CONTEXT_CODE,
    Moved::MovEaxDwordRip(10),
    u64::from_le_bytes(*b"VRCTXT1\0"),
);
static ENUM: Relay = Relay::new(
    ENUM_RVA,
    &ENUM_CODE,
    Moved::MovAlByteRip(7),
    u64::from_le_bytes(*b"VRENUM1\0"),
);
static QUAT: Relay = Relay::new(
    QUAT_RVA,
    &QUAT_CODE,
    Moved::VmovapsXmm0RipThroughRax(10),
    u64::from_le_bytes(*b"VRQUAT1\0"),
);

/// The ped the detours answer for, and its strafing receiver (0: none).
static PED: AtomicUsize = AtomicUsize::new(0);
static RECEIVER: AtomicUsize = AtomicUsize::new(0);
/// Until when each detour says "yes" (0: not at all).
static IS_STRAFING_UNTIL_US: AtomicU64 = AtomicU64::new(0);
static PROPERTY_UNTIL_US: AtomicU64 = AtomicU64::new(0);
/// The player's facing data (0: none), until when the body is told to face [`FACE`] (0: not at
/// all), and that direction (a heading in the world, radians, as an `f32`'s bits).
static FACING_DATA: AtomicUsize = AtomicUsize::new(0);
static ORIENTATION_UNTIL_US: AtomicU64 = AtomicU64::new(0);
static FACE: AtomicU32 = AtomicU32::new(0);
/// What the game last asked for itself for the player's ped: the heading of its quaternion, the
/// angle added and the rate (as `f32` bits; radians), how far the quaternion is from upright
/// (0: upright) and the kind.
static GAME_FACE: AtomicU32 = AtomicU32::new(0);
static GAME_ANGLE: AtomicU32 = AtomicU32::new(0);
static GAME_TILT: AtomicU32 = AtomicU32::new(0);
static GAME_RATE: AtomicU32 = AtomicU32::new(0);
static GAME_KIND: AtomicU32 = AtomicU32::new(0);
/// The player's name-valued receiver (0: none), until when it reads [`AIMING`] (0: not at all)
/// and the name the game last read there itself.
static CONTEXT_RECEIVER: AtomicUsize = AtomicUsize::new(0);
static CONTEXT_UNTIL_US: AtomicU64 = AtomicU64::new(0);
static GAME_CONTEXT: AtomicU32 = AtomicU32::new(0);
/// The player's receivers of [`ENUM_PROPERTIES`] (0: none), the value the game last read at each
/// since the last [`counts`] (bit 8: it did read), and until when the second reads what the
/// first does (0: not at all).
static ENUM_RECEIVERS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static ENUM_SEEN: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static STANCE_UNTIL_US: AtomicU64 = AtomicU64::new(0);
/// The player's receivers of [`QUAT_PROPERTIES`] (0: none), until when each reads the direction
/// [`FACE`] (0: not at all), and the heading of what the game last read at each itself (radians,
/// as an `f32`'s bits; not a number: no orientation at all, a quaternion of zeros).
static QUAT_RECEIVERS: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static QUAT_UNTIL_US: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static GAME_QUAT: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Which code asked, since the last [`counts`]: where it returns to (an offset in the game
/// image; 0: free) and how often. More callers than this are counted together in the last.
const CALLERS: usize = 8;
static CALLER_AT: [AtomicU32; CALLERS] = [const { AtomicU32::new(0) }; CALLERS];
static CALLER_TIMES: [AtomicU32; CALLERS] = [const { AtomicU32::new(0) }; CALLERS];

/// Since the last [`counts`]: a detour's calls for the player's ped, those the game's own code
/// answered "yes", those this mod turned into "yes". On cache lines of its own: these are
/// written on the player's calls, and every call for every ped reads [`PED`] and [`RECEIVER`].
#[repr(align(64))]
struct Tally {
    asked: AtomicU32,
    real: AtomicU32,
    forced: AtomicU32,
}

impl Tally {
    const fn new() -> Tally {
        Tally {
            asked: AtomicU32::new(0),
            real: AtomicU32::new(0),
            forced: AtomicU32::new(0),
        }
    }

    /// Counts an answer for the player's ped: the game's own (all of RAX, as the function left
    /// it), or "yes" while `until_us` says so.
    fn answer(&self, real: usize, until_us: &AtomicU64) -> usize {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if real as u8 != 0 {
            self.real.fetch_add(1, Ordering::Relaxed);
            return real;
        }
        // The clock is read only while a "yes" is asked for.
        let until = until_us.load(Ordering::Acquire);
        if until != 0 && viper_rt::sys::now_us() < until {
            self.forced.fetch_add(1, Ordering::Relaxed);
            return 1;
        }
        real
    }

    /// The three are taken one after the other: a call counted meanwhile can leave them one apart.
    fn take(&self) -> Count {
        let real = self.real.swap(0, Ordering::Relaxed);
        let forced = self.forced.swap(0, Ordering::Relaxed);
        Count {
            asked: self.asked.swap(0, Ordering::Relaxed),
            real,
            forced,
        }
    }
}

static IS_STRAFING_TALLY: Tally = Tally::new();
static PROPERTY_TALLY: Tally = Tally::new();
/// `real` is not used here: the game's own direction is in [`GAME_FACE`].
static ORIENTATION_TALLY: Tally = Tally::new();
/// `real` is not used in these two either: the game's own values are in [`GAME_CONTEXT`] and
/// [`ENUM_SEEN`]. The stance one counts the reads of the two stances.
static CONTEXT_TALLY: Tally = Tally::new();
static STANCE_TALLY: Tally = Tally::new();
/// Per property of [`QUAT_PROPERTIES`]; the game's own direction is in [`GAME_QUAT`].
static QUAT_TALLY: [Tally; 2] = [const { Tally::new() }; 2];

/// The game tests only the low byte of the answers; the rest of RAX goes back as it came.
type IsStrafing = unsafe extern "system" fn(usize) -> usize;
type Property = unsafe extern "system" fn(usize, usize) -> usize;
type SetFacing = unsafe extern "system" fn(usize, usize) -> usize;
type Context = unsafe extern "system" fn(usize, usize, usize) -> usize;
type Enum = unsafe extern "system" fn(usize, usize) -> usize;
type Quat = unsafe extern "system" fn(usize, usize, usize) -> usize;

/// What [`FACING_RVA`] is given: a quaternion, the angle to add, a rate and a kind.
#[repr(C, align(16))]
struct Facing {
    quat: [f32; 4],
    angle: f32,
    rate: f32,
    kind: u8,
}

/// The quaternion of a body upright that faces `heading` (radians, the game's headings: a turn
/// about the vertical).
fn upright(heading: f32) -> [f32; 4] {
    [
        0.0,
        0.0,
        libm::sinf(heading * 0.5),
        libm::cosf(heading * 0.5),
    ]
}

/// The heading of a quaternion (its turn about the vertical, radians) and how far it is from
/// upright (0 to 1).
fn heading_of_quat(q: [f32; 4]) -> (f32, f32) {
    let heading = libm::atan2f(
        2.0 * (q[3] * q[2] + q[0] * q[1]),
        1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]),
    );
    (heading, libm::sqrtf(q[0] * q[0] + q[1] * q[1]))
}

/// The detour of [`IS_STRAFING_RVA`]: the game's own answer, and "yes" for the player's ped
/// while the mod asks for it.
unsafe extern "system" fn is_strafing(motion: usize) -> usize {
    let orig = IS_STRAFING.original();
    let real = if orig != 0 {
        let f: IsStrafing = core::mem::transmute::<usize, IsStrafing>(orig);
        f(motion)
    } else {
        0
    };
    let ped = PED.load(Ordering::Acquire);
    // The original has just read the same field, so it is readable.
    if ped != 0 && motion != 0 && rd::<usize>(motion + MOTION_PED) & !0xF == ped {
        return IS_STRAFING_TALLY.answer(real, &IS_STRAFING_UNTIL_US);
    }
    real
}

/// The detour of [`PROPERTY_RVA`]: the game's own value, and "yes" for the strafing property of
/// the player's ped while the mod asks for it.
unsafe extern "system" fn property(context: usize, receiver: usize) -> usize {
    let orig = PROPERTY.original();
    let real = if orig != 0 {
        let f: Property = core::mem::transmute::<usize, Property>(orig);
        f(context, receiver)
    } else {
        0
    };
    if receiver != 0 && receiver == RECEIVER.load(Ordering::Acquire) {
        return PROPERTY_TALLY.answer(real, &PROPERTY_UNTIL_US);
    }
    real
}

/// Counts a call of [`FACING_RVA`] for the player's ped by the code that made it (`from`: where
/// the call returns to, as an offset in the game image; never 0).
fn note_caller(from: u32) {
    for (i, at) in CALLER_AT.iter().enumerate() {
        let seen = at.load(Ordering::Relaxed);
        let mine = seen == from
            || i == CALLERS - 1
            || (seen == 0
                && at
                    .compare_exchange(0, from, Ordering::Relaxed, Ordering::Relaxed)
                    .map_or_else(|now| now == from, |_| true));
        if mine {
            CALLER_TIMES[i].fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
}

/// The detour of [`FACING_RVA`], behind [`facing_entry`]: for the player's ped, while the mod
/// asks for it, the body is told to face [`FACE`] and not where the game wants it; what the
/// game asked for itself, and from where (`from`: the call's return address), is kept for the
/// log. Whatever the original leaves in RAX goes back.
unsafe extern "system" fn facing(data: usize, given: usize, from: usize) -> usize {
    let orig = SET_FACING.original();
    if orig == 0 {
        return 0;
    }
    let f: SetFacing = core::mem::transmute::<usize, SetFacing>(orig);
    if data == 0 || given == 0 || data != FACING_DATA.load(Ordering::Acquire) {
        return f(data, given);
    }
    // The original reads the same fields, so they are readable.
    let (quat, angle, rate, kind) = (
        rd::<[f32; 4]>(given),
        rd::<f32>(given + FACING_ANGLE),
        rd::<f32>(given + FACING_RATE),
        rd::<u8>(given + FACING_KIND),
    );
    let (heading, tilt) = heading_of_quat(quat);
    GAME_FACE.store(heading.to_bits(), Ordering::Relaxed);
    GAME_ANGLE.store(angle.to_bits(), Ordering::Relaxed);
    GAME_TILT.store(tilt.to_bits(), Ordering::Relaxed);
    GAME_RATE.store(rate.to_bits(), Ordering::Relaxed);
    GAME_KIND.store(kind as u32, Ordering::Relaxed);
    let (base, size) = (viper_rt::hooks::game_base(), viper_rt::hooks::game_size());
    // 1: from outside the game image (0 marks a free place in the list).
    note_caller(if from > base && from - base < size {
        (from - base) as u32
    } else {
        1
    });
    ORIENTATION_TALLY.asked.fetch_add(1, Ordering::Relaxed);
    let until = ORIENTATION_UNTIL_US.load(Ordering::Acquire);
    let face = f32::from_bits(FACE.load(Ordering::Acquire));
    if until != 0 && face.is_finite() && viper_rt::sys::now_us() < until {
        ORIENTATION_TALLY.forced.fetch_add(1, Ordering::Relaxed);
        let mine = Facing {
            quat: upright(face),
            angle: 0.0,
            rate,
            kind,
        };
        return f(data, &mine as *const Facing as usize);
    }
    f(data, given)
}

/// What the game's calls of [`FACING_RVA`] reach: it passes the call's return address on as a
/// third argument (the function has two) and goes on in [`facing`], which returns to the game.
#[cfg(not(test))]
#[unsafe(naked)]
unsafe extern "system" fn facing_entry() {
    core::arch::naked_asm!("mov r8, qword ptr [rsp]", "jmp {inner}", inner = sym facing)
}

/// The detour of [`CONTEXT_RVA`]: the game's own name, and [`AIMING`] for the player's ped while
/// the mod asks for it. `out` is the caller's own variable, which the original has just written.
unsafe extern "system" fn context(out: usize, context: usize, receiver: usize) -> usize {
    let orig = CONTEXT.original();
    if orig == 0 {
        return 0;
    }
    let f: Context = core::mem::transmute::<usize, Context>(orig);
    let r = f(out, context, receiver);
    if receiver != 0 && out != 0 && receiver == CONTEXT_RECEIVER.load(Ordering::Acquire) {
        GAME_CONTEXT.store(rd::<u32>(out), Ordering::Relaxed);
        CONTEXT_TALLY.asked.fetch_add(1, Ordering::Relaxed);
        let until = CONTEXT_UNTIL_US.load(Ordering::Acquire);
        if until != 0 && viper_rt::sys::now_us() < until {
            CONTEXT_TALLY.forced.fetch_add(1, Ordering::Relaxed);
            (out as *mut u32).write_unaligned(AIMING);
        }
    }
    r
}

/// The detour of [`ENUM_RVA`]: the game's own value, noted for the log when it is one of the
/// player's [`ENUM_PROPERTIES`]; while the mod asks for it, the player's two stances read
/// [`AIM_STANCE`]. Only the low byte of the answer is the value; the rest of RAX goes back as it
/// came.
unsafe extern "system" fn enum_value(context: usize, receiver: usize) -> usize {
    let orig = ENUM.original();
    if orig == 0 {
        return 0;
    }
    let f: Enum = core::mem::transmute::<usize, Enum>(orig);
    let r = f(context, receiver);
    if receiver == 0 {
        return r;
    }
    let Some(i) = ENUM_RECEIVERS
        .iter()
        .position(|at| at.load(Ordering::Relaxed) == receiver)
    else {
        return r;
    };
    ENUM_SEEN[i].store(0x100 | (r as u8 as u32), Ordering::Relaxed);
    if i < 2 {
        STANCE_TALLY.asked.fetch_add(1, Ordering::Relaxed);
        let until = STANCE_UNTIL_US.load(Ordering::Acquire);
        if until != 0 && viper_rt::sys::now_us() < until {
            STANCE_TALLY.forced.fetch_add(1, Ordering::Relaxed);
            return (r & !0xFF) | AIM_STANCE as usize;
        }
    }
    r
}

/// The detour of [`QUAT_RVA`]: the game's own orientation, noted for the log when it is one of
/// the player's [`QUAT_PROPERTIES`]; while the mod asks for it, that property reads an upright
/// body that faces [`FACE`]. `out` is the caller's own variable, which the original has just
/// written.
unsafe extern "system" fn quat(out: usize, context: usize, receiver: usize) -> usize {
    let orig = QUAT.original();
    if orig == 0 {
        return 0;
    }
    let f: Quat = core::mem::transmute::<usize, Quat>(orig);
    let r = f(out, context, receiver);
    if receiver == 0 || out == 0 {
        return r;
    }
    let Some(i) = QUAT_RECEIVERS
        .iter()
        .position(|at| at.load(Ordering::Relaxed) == receiver)
    else {
        return r;
    };
    let q = rd::<[f32; 4]>(out);
    let none = q.iter().map(|c| c * c).sum::<f32>() < 0.25;
    GAME_QUAT[i].store(
        if none { f32::NAN } else { heading_of_quat(q).0 }.to_bits(),
        Ordering::Relaxed,
    );
    QUAT_TALLY[i].asked.fetch_add(1, Ordering::Relaxed);
    let until = QUAT_UNTIL_US[i].load(Ordering::Acquire);
    let face = f32::from_bits(FACE.load(Ordering::Acquire));
    if until != 0 && face.is_finite() && viper_rt::sys::now_us() < until {
        QUAT_TALLY[i].forced.fetch_add(1, Ordering::Relaxed);
        (out as *mut [f32; 4]).write_unaligned(upright(face));
    }
    r
}

fn is_strafing_at() -> usize {
    is_strafing as *const () as usize
}

fn property_at() -> usize {
    property as *const () as usize
}

fn facing_at() -> usize {
    #[cfg(not(test))]
    return facing_entry as *const () as usize;
    #[cfg(test)]
    return facing as *const () as usize;
}

fn context_at() -> usize {
    context as *const () as usize
}

fn enum_at() -> usize {
    enum_value as *const () as usize
}

fn quat_at() -> usize {
    quat as *const () as usize
}

/// Puts in the detours `want` uses (from the home thread) and points them at this copy. How
/// each went, for the log, and whether all of them are in.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start(want: Method) -> (String, bool) {
    let mut text = String::new();
    let mut all = true;
    for (on, relay, detour, name) in [
        (want.function, &IS_STRAFING, is_strafing_at(), "function"),
        (want.property, &PROPERTY, property_at(), "property"),
        (want.orientation, &SET_FACING, facing_at(), "orientation"),
        (want.context, &CONTEXT, context_at(), "context"),
        (want.stance, &ENUM, enum_at(), "stance"),
        (want.body || want.facing, &QUAT, quat_at(), "body"),
    ] {
        if !on {
            continue;
        }
        if !text.is_empty() {
            text.push_str(", ");
        }
        match relay.install(detour) {
            Ok(how) => {
                let _ = write!(text, "{name} detour {how}");
            }
            Err(e) => {
                all = false;
                let _ = write!(text, "{name} detour NOT in ({e})");
            }
        }
    }
    if text.is_empty() {
        text.push_str("no detour needed");
    }
    (text, all)
}

/// Where `ped`'s motion data is, when it is where this build has it.
///
/// # Safety
/// `ped` is a live ped.
unsafe fn motion_of(ped: usize) -> Option<usize> {
    let motion = crate::probe::part(ped, MOTION_KIND, MOTION_RECEIVERS + RECEIVERS * 8)?;
    (rd::<usize>(motion + MOTION_PED) & !0xF == ped).then_some(motion)
}

/// The detours count the answers for `ped` from now on (and change none by this alone).
///
/// # Safety
/// `ped` is a live ped.
pub unsafe fn follow(ped: usize) {
    PED.store(ped, Ordering::Release);
    let motion = motion_of(ped);
    let receiver = |i: usize| {
        motion
            .map(|m| rd::<usize>(m + MOTION_RECEIVERS + i * 8))
            .filter(|r| plausible(*r))
            .unwrap_or(0)
    };
    RECEIVER.store(receiver(0), Ordering::Release);
    FACING_DATA.store(motion.map_or(0, |m| m + MOTION_FACING), Ordering::Release);
    CONTEXT_RECEIVER.store(receiver(CONTEXT_PROPERTY), Ordering::Release);
    for (at, i) in ENUM_RECEIVERS.iter().zip(ENUM_PROPERTIES) {
        at.store(receiver(i), Ordering::Release);
    }
    for (at, i) in QUAT_RECEIVERS.iter().zip(QUAT_PROPERTIES) {
        at.store(receiver(i), Ordering::Release);
    }
}

/// The game's own answers again.
pub fn rest() {
    IS_STRAFING_UNTIL_US.store(0, Ordering::Release);
    PROPERTY_UNTIL_US.store(0, Ordering::Release);
    ORIENTATION_UNTIL_US.store(0, Ordering::Release);
    CONTEXT_UNTIL_US.store(0, Ordering::Release);
    STANCE_UNTIL_US.store(0, Ordering::Release);
    for until in &QUAT_UNTIL_US {
        until.store(0, Ordering::Release);
    }
}

/// The detours answer for nobody: the game's own answers, and nothing counted.
pub fn forget() {
    rest();
    PED.store(0, Ordering::Release);
    RECEIVER.store(0, Ordering::Release);
    FACING_DATA.store(0, Ordering::Release);
    CONTEXT_RECEIVER.store(0, Ordering::Release);
    for at in ENUM_RECEIVERS.iter().chain(&QUAT_RECEIVERS) {
        at.store(0, Ordering::Release);
    }
}

/// The game's own functions run again, through the page, without a call into this DLL.
fn release() {
    IS_STRAFING.release();
    PROPERTY.release();
    SET_FACING.release();
    CONTEXT.release();
    ENUM.release();
    QUAT.release();
}

/// Nothing uses the detours for now (VR went off): see [`release`]. A test that is on keeps
/// them; [`apply`] points them back when the setting needs them again.
pub fn idle() {
    if !active() {
        forget();
        release();
    }
}

/// What a detour counted for the player's ped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub asked: u32,
    pub real: u32,
    pub forced: u32,
}

/// What the two detours counted since the last call of this.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub function: Count,
    pub property: Count,
    /// How often the game set where the body should face (`asked`) and how often the mod's
    /// direction went in its place (`forced`).
    pub orientation: Count,
    /// What the game last asked for itself there. `None`: it did not ask.
    pub game_face: Option<GameFace>,
    /// The code that asked (where it returns to, in the game image) and how often.
    pub callers: [(u32, u32); CALLERS],
    /// How often the game read the name-valued property (`asked`) and how often it got
    /// [`AIMING`] from the mod (`forced`); the name it last read itself (0: it did not read).
    pub context: Count,
    pub game_context: u32,
    /// How often the game read the two stances (`asked`) and how often it got [`AIM_STANCE`]
    /// from the mod (`forced`); the game's own last values of [`ENUM_PROPERTIES`] (`None`: not
    /// read).
    pub stance: Count,
    pub enums: [Option<u8>; 3],
    /// Per property of [`QUAT_PROPERTIES`]: how often the game read it (`asked`) and how often
    /// it got the view's direction from the mod (`forced`); the heading in the world of what
    /// the game last read itself (degrees; not a number: no orientation; `None`: not read).
    pub quats: [Count; 2],
    pub game_quats: [Option<f32>; 2],
}

/// An orientation the game asked for: the heading in the world and the angle added (degrees),
/// how far from upright (0 to 1), the rate and the kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameFace {
    pub heading: f32,
    pub angle: f32,
    pub tilt: f32,
    pub rate: f32,
    pub kind: u32,
}

pub fn counts() -> Counts {
    let orientation = ORIENTATION_TALLY.take();
    let game_face = (orientation.asked > 0).then(|| {
        let of = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
        GameFace {
            heading: of(&GAME_FACE).to_degrees(),
            angle: of(&GAME_ANGLE).to_degrees(),
            tilt: of(&GAME_TILT),
            rate: of(&GAME_RATE),
            kind: GAME_KIND.load(Ordering::Relaxed),
        }
    });
    let mut callers = [(0, 0); CALLERS];
    for (i, c) in callers.iter_mut().enumerate() {
        // The count first: a call noted meanwhile keeps its place for the next time.
        let times = CALLER_TIMES[i].swap(0, Ordering::Relaxed);
        *c = (CALLER_AT[i].swap(0, Ordering::Relaxed), times);
    }
    let context = CONTEXT_TALLY.take();
    let game_context = if context.asked > 0 {
        GAME_CONTEXT.load(Ordering::Relaxed)
    } else {
        0
    };
    let mut enums = [None; 3];
    for (e, seen) in enums.iter_mut().zip(&ENUM_SEEN) {
        let seen = seen.swap(0, Ordering::Relaxed);
        *e = (seen & 0x100 != 0).then_some(seen as u8);
    }
    let quats = [QUAT_TALLY[0].take(), QUAT_TALLY[1].take()];
    let mut game_quats = [None; 2];
    for (i, g) in game_quats.iter_mut().enumerate() {
        *g = (quats[i].asked > 0)
            .then(|| f32::from_bits(GAME_QUAT[i].load(Ordering::Relaxed)).to_degrees());
    }
    Counts {
        function: IS_STRAFING_TALLY.take(),
        property: PROPERTY_TALLY.take(),
        orientation,
        game_face,
        callers,
        context,
        game_context,
        stance: STANCE_TALLY.take(),
        enums,
        quats,
        game_quats,
    }
}

/// On unload, after [`stop_test`]: a key the test still holds goes up, and the game's own
/// functions run again. (A call that is inside one of this copy's detours finishes there: the
/// copy stays mapped, see relay.rs.)
pub fn unload() {
    let_go_held();
    forget();
    release();
}

/// Whether the command's handler is where this build has it.
fn command_known() -> bool {
    static KNOWN: AtomicU32 = AtomicU32::new(0);
    match KNOWN.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let at = game_addr(FORCE_MOTION_STATE_RVA);
            // SAFETY: an address inside the mapped game image.
            let ok = plausible(at & !7)
                && unsafe {
                    core::slice::from_raw_parts(at as *const u8, FORCE_MOTION_STATE_CODE.len())
                } == FORCE_MOTION_STATE_CODE;
            KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
            ok
        }
    }
}

/// Asks the game to put `ped` in the strafing motion state for this frame (the game's script
/// command, without the immediate update). `None`: the command is not where it should be;
/// otherwise what the command answered.
///
/// # Safety
/// Inside the hook; `ped` is a live ped.
pub unsafe fn force_motion_state(ped: usize) -> Option<bool> {
    if !command_known() {
        return None;
    }
    let mut a = Args::new();
    a.push_slots(&viper_rt::engine::script_handle(ped));
    a.u32(MOTION_STATE_STRAFING).bool(false).i32(0).bool(false);
    Some(raw::invoke(game_addr(FORCE_MOTION_STATE_RVA), &a, 1).bool())
}

/// How the game is made to see the ped as strafing: any of the three ways, or (in the test) the
/// game's own aim, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Method {
    /// The game's own aim (the right mouse button), with a weapon in the hands.
    aim: bool,
    /// The function the game asks answers "yes" ([`IS_STRAFING_RVA`]).
    function: bool,
    /// The strafing property reads "yes" ([`PROPERTY_RVA`]).
    property: bool,
    /// The script command forces the strafing motion state.
    command: bool,
    /// The body is told to face the view ([`FACING_RVA`]).
    orientation: bool,
    /// The name-valued property reads "Aiming" ([`CONTEXT_RVA`]).
    context: bool,
    /// The two stances read what they do under the aim ([`ENUM_RVA`]).
    stance: bool,
    /// The body-orientation property reads the view's direction ([`QUAT_RVA`]).
    body: bool,
    /// The facing-orientation property reads the view's direction ([`QUAT_RVA`]).
    facing: bool,
}

impl Method {
    const NOTHING: Method = Method {
        aim: false,
        function: false,
        property: false,
        command: false,
        orientation: false,
        context: false,
        stance: false,
        body: false,
        facing: false,
    };
    const AIM: Method = Method {
        aim: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const FUNCTION: Method = Method {
        function: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const PROPERTY: Method = Method {
        property: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const COMMAND: Method = Method {
        command: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const PROPERTY_COMMAND: Method = Method {
        property: true,
        command: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const ORIENTATION: Method = Method {
        orientation: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const PROPERTY_ORIENTATION: Method = Method {
        property: true,
        orientation: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const PROPERTY_COMMAND_ORIENTATION: Method = Method {
        property: true,
        command: true,
        orientation: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const CONTEXT: Method = Method {
        context: true,
        ..Method::NOTHING
    };
    #[cfg_attr(not(test), allow(dead_code))]
    const PROPERTY_ORIENTATION_CONTEXT: Method = Method {
        context: true,
        ..Method::PROPERTY_ORIENTATION
    };
    /// Only the body's direction: for a ped that stands (lib.rs holds it where it stands).
    pub const BODY: Method = Method {
        body: true,
        ..Method::NOTHING
    };
    const PROPERTY_BODY: Method = Method {
        body: true,
        ..Method::PROPERTY
    };
    const PROPERTY_STANCE: Method = Method {
        stance: true,
        ..Method::PROPERTY
    };
    const PROPERTY_STANCE_BODY: Method = Method {
        stance: true,
        ..Method::PROPERTY_BODY
    };
    const PROPERTY_CONTEXT_STANCE_BODY: Method = Method {
        context: true,
        ..Method::PROPERTY_STANCE_BODY
    };
    const PROPERTY_CONTEXT_STANCE_BODY_FACING: Method = Method {
        facing: true,
        ..Method::PROPERTY_CONTEXT_STANCE_BODY
    };
    /// What the test needs in: every detour counts, whatever a test forces.
    const ALL_DETOURS: Method = Method {
        function: true,
        property: true,
        orientation: true,
        context: true,
        stance: true,
        body: true,
        facing: true,
        ..Method::NOTHING
    };

    /// Of the method, only the strafing property ("property"), if it has it: nothing else.
    pub fn only_strafing(self) -> Method {
        Method {
            property: self.property,
            ..Method::NOTHING
        }
    }

    /// The method forces the body's direction where the game reads it ("body").
    pub fn holds_body(self) -> bool {
        self.body
    }

    /// As in the log and in the setting.
    pub fn name(self) -> String {
        let mut s = String::new();
        for (on, name) in [
            (self.aim, "aim"),
            (self.function, "function"),
            (self.property, "property"),
            (self.command, "command"),
            (self.orientation, "orientation"),
            (self.context, "context"),
            (self.stance, "stance"),
            (self.body, "body"),
            (self.facing, "facing"),
        ] {
            if on {
                if !s.is_empty() {
                    s.push('+');
                }
                s.push_str(name);
            }
        }
        if s.is_empty() {
            s.push_str("nothing");
        }
        s
    }

    /// From a setting (`sidestep = "..."`): "function", "property", "command", "orientation",
    /// "context", "stance", "body", "facing", or several of them joined by "+". `None` (off): no setting, or anything else.
    pub fn parse(s: Option<&str>) -> Option<Method> {
        let mut m = Method::NOTHING;
        for word in s?.split('+') {
            match word.trim() {
                "function" => m.function = true,
                "property" => m.property = true,
                "command" => m.command = true,
                "orientation" => m.orientation = true,
                "context" => m.context = true,
                "stance" => m.stance = true,
                "body" => m.body = true,
                "facing" => m.facing = true,
                _ => return None,
            }
        }
        Some(m)
    }
}

/// From a hook call while the stick asks for it: `method` on the player's ped for the next
/// moment; `face` is where the view looks (a heading in the world, radians), for the body to
/// face. What the command answered, if it was called.
///
/// # Safety
/// Inside the hook; `ped` is the local player's ped right now.
pub unsafe fn apply(method: Method, ped: usize, now_us: u64, face: Option<f32>) -> Option<bool> {
    if method.function
        || method.property
        || method.orientation
        || method.context
        || method.stance
        || method.body
        || method.facing
    {
        follow(ped);
    }
    if let Some(face) =
        face.filter(|f| (method.orientation || method.body || method.facing) && f.is_finite())
    {
        FACE.store(face.to_bits(), Ordering::Release);
        if method.orientation && SET_FACING.engage(facing_at()) {
            ORIENTATION_UNTIL_US.store(now_us + HOLD_US, Ordering::Release);
        }
        if (method.body || method.facing) && QUAT.engage(quat_at()) {
            for (until, on) in QUAT_UNTIL_US.iter().zip([method.body, method.facing]) {
                if on {
                    until.store(now_us + HOLD_US, Ordering::Release);
                }
            }
        }
    }
    // A detour that is in but was taken out of the way ([`release`]) is pointed back here.
    if method.function && IS_STRAFING.engage(is_strafing_at()) {
        IS_STRAFING_UNTIL_US.store(now_us + HOLD_US, Ordering::Release);
    }
    if method.property && PROPERTY.engage(property_at()) {
        PROPERTY_UNTIL_US.store(now_us + HOLD_US, Ordering::Release);
    }
    if method.context && CONTEXT.engage(context_at()) {
        CONTEXT_UNTIL_US.store(now_us + HOLD_US, Ordering::Release);
    }
    if method.stance && ENUM.engage(enum_at()) {
        STANCE_UNTIL_US.store(now_us + HOLD_US, Ordering::Release);
    }
    if method.command {
        return force_motion_state(ped);
    }
    None
}

// --- The test ----------------------------------------------------------------------------------

/// The pause with no key; the least and the most the ped walks ahead before a test (until its
/// body faces the view); how long the test's name is in the log before anything is forced; how
/// long the test's key and method are held; the least time between two measurements; and the
/// end of the holding that counts.
const REST_US: u64 = 400_000;
const AHEAD_US: u64 = 800_000;
const AHEAD_MAX_US: u64 = 2_500_000;
const ANNOUNCE_US: u64 = 120_000;
const FORCE_US: u64 = 2_400_000;
const SAMPLE_US: u64 = 30_000;
const TAIL_US: u64 = 1_000_000;
/// A test counts with this many measurements at its end, and with no pause between two hook
/// calls longer than a "yes" lasts ([`HOLD_US`]).
const MIN_TAIL: usize = 4;
const PAUSE_US: u64 = HOLD_US;
/// How long a key that does not go up is tried again when the run is over, and how long a stop
/// waits for a hook call that is in the test's step.
const RELEASE_US: u64 = 5_000_000;
const STOP_WAIT_US: u64 = 100_000;
/// The body faces the view up to here (degrees), and counts as turned away from here; before a
/// test it has to be this close; slower than `MOVING` (m/s) the ped stands.
const FACING: f32 = 30.0;
const TURNED: f32 = 50.0;
const AHEAD_FACING: f32 = 15.0;
const MOVING: f32 = 0.3;
/// The W key: virtual key and scan code.
const AHEAD: (u16, u16) = (0x57, 0x11);

/// The ped at one moment: its speed (m/s), where its body faces from the view and where it
/// moves to from its body (degrees, positive to the left; `None` while it hardly moves), and
/// the two directions themselves in the world (degrees): the body's and the view's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub speed: f32,
    pub body: f32,
    pub to: Option<f32>,
    pub heading: f32,
    pub view: f32,
}

/// How far apart two directions are (degrees, 0 to 180).
fn apart(a: f32, b: f32) -> f32 {
    let d = libm::fabsf(libm::fmodf(a - b, 360.0));
    if d > 180.0 {
        360.0 - d
    } else {
        d
    }
}

/// Where the test walks the ped: the A, D and S keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Back,
}

impl Dir {
    const ALL: [Dir; 3] = [Dir::Left, Dir::Right, Dir::Back];

    fn name(self) -> &'static str {
        match self {
            Dir::Left => "left",
            Dir::Right => "right",
            Dir::Back => "back",
        }
    }

    /// The key: virtual key and scan code.
    const fn key(self) -> (u16, u16) {
        match self {
            Dir::Left => (0x41, 0x1E),
            Dir::Right => (0x44, 0x20),
            Dir::Back => (0x53, 0x1F),
        }
    }

    /// Whether a ped moving to `to` (degrees from where its body faces, positive to the left)
    /// steps to this side without turning.
    fn steps(self, to: f32) -> bool {
        match self {
            Dir::Left => (45.0..=135.0).contains(&to),
            Dir::Right => (-135.0..=-45.0).contains(&to),
            Dir::Back => libm::fabsf(to) >= 135.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Test {
    method: Method,
    dir: Dir,
}

/// The methods the test tries, in order: with empty hands the strafing property with the body
/// orientation read as the view's direction, then with the aim's stance, then both, then with
/// the "Aiming" name too, and at last with the facing orientation as well; with a weapon the
/// game's own aim, and then the first and the fourth of those without the aim.
fn methods(armed: bool) -> &'static [Method] {
    if armed {
        &[
            Method::AIM,
            Method::PROPERTY_BODY,
            Method::PROPERTY_CONTEXT_STANCE_BODY,
        ]
    } else {
        &[
            Method::PROPERTY_BODY,
            Method::PROPERTY_STANCE,
            Method::PROPERTY_STANCE_BODY,
            Method::PROPERTY_CONTEXT_STANCE_BODY,
            Method::PROPERTY_CONTEXT_STANCE_BODY_FACING,
        ]
    }
}

/// Each of `methods` to each side.
fn plan_of(methods: &[Method]) -> Vec<Test> {
    methods
        .iter()
        .flat_map(|&method| Dir::ALL.iter().map(move |&dir| Test { method, dir }))
        .collect()
}

fn plan(armed: bool) -> Vec<Test> {
    plan_of(methods(armed))
}

/// Where a node's value comes from: the operand's class (its vtable, as an offset in the game
/// image; 0: not in the image) and its first three fields after the vtable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Operand {
    class: u32,
    fields: [u32; 3],
}

/// The node that won a motion property: where it is, the property's name, its priority and its
/// operand.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Won {
    node: usize,
    property: u32,
    priority: f32,
    operand: Option<Operand>,
}

/// What a ped's motion data holds at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Inner {
    /// The motion update left the ped as strafing.
    strafing: bool,
    /// The motion state a script forced (0: none).
    state: u32,
    won: [Option<Won>; RECEIVERS],
}

/// Reads [`Inner`] of `ped`. `None`: the motion data is not where this build has it.
///
/// # Safety
/// `ped` is a live ped.
unsafe fn inner_of(ped: usize) -> Option<Inner> {
    let motion = motion_of(ped)?;
    let (base, size) = (viper_rt::hooks::game_base(), viper_rt::hooks::game_size());
    let mut inner = Inner {
        strafing: rd::<u32>(motion + MOTION_FLAGS) & MOTION_FLAG_STRAFING != 0,
        state: rd::<u32>(motion + MOTION_FORCED_STATE),
        won: [None; RECEIVERS],
    };
    for (i, won) in inner.won.iter_mut().enumerate() {
        let receiver = rd::<usize>(motion + MOTION_RECEIVERS + i * 8);
        if !readable(receiver, RECEIVER_NODE + 8) {
            continue;
        }
        // Read once: the game clears and sets it every frame.
        let node = rd::<usize>(receiver + RECEIVER_NODE);
        if !readable(node, NODE_PRIORITY + 4) {
            continue;
        }
        let at = rd::<usize>(node + NODE_OPERAND);
        let operand = readable(at, 0x14).then(|| {
            let vtable = rd::<usize>(at);
            let class = if vtable >= base && vtable - base < size {
                (vtable - base) as u32
            } else {
                0
            };
            Operand {
                class,
                fields: [rd::<u32>(at + 8), rd::<u32>(at + 0xC), rd::<u32>(at + 0x10)],
            }
        });
        *won = Some(Won {
            node,
            property: rd::<u32>(node + NODE_PROPERTY),
            priority: rd::<f32>(node + NODE_PRIORITY),
            operand,
        });
    }
    Some(inner)
}

/// What a test needs of the game and the PC (a stand-in in the unit tests).
trait Io {
    fn in_front(&self) -> bool;
    fn ped(&self) -> usize;
    /// Presses or lets go a key (virtual key, scan code). `false`: it did not go through.
    fn key(&mut self, key: (u16, u16), down: bool) -> bool;
    fn aim(&mut self, down: bool) -> bool;
    /// One hook call's worth of `method` on `ped`; what the command answered, if it was called.
    fn apply(&mut self, method: Method, ped: usize, now_us: u64) -> Option<bool>;
    /// The detours count `ped`'s answers and force nothing.
    fn rest(&mut self, ped: usize);
    /// The detours answer for nobody: the run is over.
    fn forget(&mut self);
    fn counts(&mut self) -> Counts;
    fn sample(&mut self) -> Option<Sample>;
    fn inner(&mut self, ped: usize) -> Option<Inner>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Rest,
    Ahead,
    Force,
    /// The run is over; a key that did not go up is tried again.
    Releasing,
}

/// How a test ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    NotMeasured,
    Stands,
    /// The ped steps to the side asked, and its body faces the view or kept its direction.
    Sidestep,
    /// The ped steps to the side asked, but its body turned and faces elsewhere.
    SidestepBodyAway,
    Turned,
    Other,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Outcome::NotMeasured => "NOT MEASURED",
            Outcome::Stands => "stands",
            Outcome::Sidestep => "SIDESTEP",
            Outcome::SidestepBodyAway => "SIDESTEP, BODY NOT TO THE VIEW",
            Outcome::Turned => "turned to where it walks",
            Outcome::Other => "no sidestep, body not clearly turned",
        }
    }
}

struct Run {
    ped: usize,
    tests: Vec<Test>,
    next: usize,
    phase: Phase,
    until_us: u64,
    /// Walking ahead: the latest it ends, how many measurements in a row had the body to the
    /// view, and whether the test's name is in the log.
    ahead_limit_us: u64,
    facing: u8,
    announced: bool,
    /// The keys that are down (their key-up has not gone through), and whether the aim button is.
    keys_down: Vec<(u16, u16)>,
    aim_down: bool,
    /// The test that is on: the measurement before the method, those of its end, the last step
    /// and the longest pause between two steps, what the command answered (calls, of them
    /// "yes"), and of the looks at the motion data at its end: how many, with the strafing
    /// flag, with the strafing state still forced, and per property the last node seen.
    before: Option<Sample>,
    tail: Vec<Sample>,
    sample_due_us: u64,
    last_us: u64,
    pause_us: u64,
    steps: u32,
    command: (u32, u32),
    looks: (u32, u32, u32),
    won: [Option<Won>; RECEIVERS],
    /// What each test found, for the last line.
    found: Vec<(Test, Outcome)>,
    lines: Vec<String>,
    finished: bool,
}

impl Run {
    fn new(ped: usize, tests: Vec<Test>, now_us: u64) -> Run {
        Run {
            ped,
            tests,
            next: 0,
            phase: Phase::Rest,
            until_us: now_us + REST_US,
            ahead_limit_us: 0,
            facing: 0,
            announced: false,
            keys_down: Vec::new(),
            aim_down: false,
            before: None,
            tail: Vec::new(),
            sample_due_us: 0,
            last_us: 0,
            pause_us: 0,
            steps: 0,
            command: (0, 0),
            looks: (0, 0, 0),
            won: [None; RECEIVERS],
            found: Vec::new(),
            lines: Vec::new(),
            finished: false,
        }
    }

    fn step(&mut self, now_us: u64, io: &mut impl Io) {
        if self.finished {
            return;
        }
        if self.phase == Phase::Releasing {
            return self.let_go(now_us, io);
        }
        if !io.in_front() {
            return self.end(now_us, io, Some("the game's window went to the back"));
        }
        if io.ped() != self.ped {
            return self.end(now_us, io, Some("the player's ped changed"));
        }
        match self.phase {
            Phase::Rest => {
                if now_us < self.until_us {
                    return;
                }
                if self.next >= self.tests.len() {
                    return self.end(now_us, io, None);
                }
                // The aim button the last test could not let go: once more, or the run ends.
                if self.aim_down && io.aim(false) {
                    self.aim_down = false;
                }
                if self.aim_down {
                    return self.end(now_us, io, Some("the aim button could not be let go"));
                }
                io.rest(self.ped);
                if !self.key(io, Some(AHEAD)) {
                    return self.end(now_us, io, Some("a key could not be pressed or let go"));
                }
                self.phase = Phase::Ahead;
                self.until_us = now_us + AHEAD_US - ANNOUNCE_US;
                self.ahead_limit_us = now_us + AHEAD_MAX_US;
                self.facing = 0;
                self.announced = false;
                self.sample_due_us = 0;
            }
            Phase::Ahead => {
                let test = self.tests[self.next];
                if !self.announced {
                    if now_us < self.until_us {
                        return;
                    }
                    // Longer, up to a limit, while the body has not come round to the view (two
                    // measurements in a row).
                    if self.facing < 2 && now_us < self.ahead_limit_us {
                        if now_us >= self.sample_due_us {
                            self.sample_due_us = now_us + SAMPLE_US;
                            let faces = io.sample().is_some_and(|s| {
                                libm::fabsf(s.body) <= AHEAD_FACING && s.speed > MOVING
                            });
                            self.facing = if faces { self.facing + 1 } else { 0 };
                        }
                        if self.facing < 2 {
                            return;
                        }
                    }
                    // The name goes to the log now and the forcing starts later, in a step of
                    // its own: if the game closes at the first forced answer, the log has it.
                    self.announced = true;
                    self.until_us = now_us + ANNOUNCE_US;
                    self.lines.push(alloc::format!(
                        "vr sidestep: #{} {} {}: starting",
                        self.next,
                        test.method.name(),
                        test.dir.name()
                    ));
                    return;
                }
                if now_us < self.until_us {
                    return;
                }
                self.before = io.sample();
                self.tail.clear();
                self.command = (0, 0);
                self.looks = (0, 0, 0);
                self.won = [None; RECEIVERS];
                // What was counted while the ped only walked does not belong to the test.
                let _ = io.counts();
                if !self.key(io, Some(test.dir.key())) {
                    return self.end(now_us, io, Some("a key could not be pressed or let go"));
                }
                if test.method.aim {
                    if !io.aim(true) {
                        return self.end(now_us, io, Some("the aim button could not be pressed"));
                    }
                    self.aim_down = true;
                }
                self.phase = Phase::Force;
                self.until_us = now_us + FORCE_US;
                self.sample_due_us = self.until_us - TAIL_US;
                self.last_us = now_us;
                self.pause_us = 0;
                self.steps = 0;
                self.hold(now_us, io);
            }
            Phase::Force => {
                self.pause_us = self.pause_us.max(now_us.saturating_sub(self.last_us));
                self.last_us = now_us;
                self.steps += 1;
                if now_us >= self.until_us {
                    return self.measured(now_us, io);
                }
                // The look comes before this call's forcing: it shows what the last call left.
                if now_us >= self.sample_due_us {
                    self.sample_due_us = now_us + SAMPLE_US;
                    self.look(io);
                }
                self.hold(now_us, io);
            }
            Phase::Releasing => {}
        }
    }

    /// Lets go every key that is down but `key`, and presses `key` once nothing else is down.
    /// `false`: a key did not go up (nothing new is pressed then) or the press did not go through.
    fn key(&mut self, io: &mut impl Io, key: Option<(u16, u16)>) -> bool {
        self.keys_down
            .retain(|&down| Some(down) == key || !io.key(down, false));
        let Some(key) = key else {
            return self.keys_down.is_empty();
        };
        if self.keys_down.contains(&key) {
            return self.keys_down.len() == 1;
        }
        if !self.keys_down.is_empty() || !io.key(key, true) {
            return false;
        }
        self.keys_down.push(key);
        true
    }

    fn hold(&mut self, now_us: u64, io: &mut impl Io) {
        let test = self.tests[self.next];
        if let Some(yes) = io.apply(test.method, self.ped, now_us) {
            self.command.0 += 1;
            self.command.1 += yes as u32;
        }
    }

    /// One measurement of the ped and one look at its motion data.
    fn look(&mut self, io: &mut impl Io) {
        self.tail.extend(io.sample());
        if let Some(inner) = io.inner(self.ped) {
            self.looks.0 += 1;
            self.looks.1 += inner.strafing as u32;
            self.looks.2 += (inner.state == MOTION_STATE_STRAFING) as u32;
            for (kept, seen) in self.won.iter_mut().zip(inner.won) {
                if seen.is_some() {
                    *kept = seen;
                }
            }
        }
    }

    /// After a test: nothing forced, the aim and the key up. What does not go up is tried again
    /// before the next test, which does not start without.
    fn release(&mut self, io: &mut impl Io) {
        io.rest(self.ped);
        if self.aim_down && io.aim(false) {
            self.aim_down = false;
        }
        self.key(io, None);
    }

    /// A test is over: its lines, and the pause before the next.
    fn measured(&mut self, now_us: u64, io: &mut impl Io) {
        self.look(io);
        let counts = io.counts();
        self.release(io);
        self.phase = Phase::Rest;
        let test = self.tests[self.next];
        let n = self.tail.len().max(1) as f32;
        let body = self.tail.iter().map(|s| libm::fabsf(s.body)).sum::<f32>() / n;
        let speed = self.tail.iter().map(|s| s.speed).sum::<f32>() / n;
        let before = self.before;
        // How far the body turned since the method went on, and how far the view swung (the
        // camera comes round behind a ped that walks): neither needs the other.
        let turn = before.map(|b| {
            self.tail
                .iter()
                .map(|s| apart(s.heading, b.heading))
                .sum::<f32>()
                / n
        });
        let swing = before.and_then(|b| self.tail.last().map(|s| apart(s.view, b.view)));
        let moving: Vec<f32> = self.tail.iter().filter_map(|s| s.to).collect();
        let to_side = moving.iter().filter(|&&to| test.dir.steps(to)).count();
        // In most of the measurements the ped moves, and in most of those to the side asked.
        let stepping = moving.len() * 2 >= self.tail.len() && to_side * 2 > moving.len();
        let outcome = match turn {
            Some(turn) if self.tail.len() >= MIN_TAIL && self.pause_us <= PAUSE_US => {
                if speed <= MOVING {
                    Outcome::Stands
                } else if stepping && (body <= FACING || turn <= FACING) {
                    Outcome::Sidestep
                } else if stepping {
                    Outcome::SidestepBodyAway
                } else if turn >= TURNED || body >= TURNED {
                    Outcome::Turned
                } else {
                    Outcome::Other
                }
            }
            _ => Outcome::NotMeasured,
        };
        let deg = |a: Option<f32>| a.map_or(String::from("-"), |a| alloc::format!("{a:.0}"));
        let mut command = if self.command.0 > 0 {
            alloc::format!(
                "; the command said yes {} of {} times",
                self.command.1,
                self.command.0
            )
        } else {
            String::new()
        };
        // Where the game itself wanted the body, from the view (positive to the left).
        if let Some(g) = counts.game_face {
            let from_view = self
                .tail
                .last()
                .map(|s| libm::fmodf(g.heading - s.view + 540.0, 360.0) - 180.0);
            let _ = write!(
                command,
                "; body told where to face {} times (the mod's direction in {}; the game's own last: {} deg from the view, {:.0} deg added, tilt {:.2}, rate {:.2}, kind {}; asked from",
                counts.orientation.asked,
                counts.orientation.forced,
                deg(from_view),
                g.angle,
                g.tilt,
                g.rate,
                g.kind
            );
            for (i, (at, times)) in counts.callers.iter().enumerate().filter(|(_, c)| c.1 > 0) {
                let _ = write!(
                    command,
                    " {at:x}{} x{times}",
                    if i == CALLERS - 1 { " and others" } else { "" }
                );
            }
            command.push(')');
        } else {
            command.push_str("; body told where to face 0 times");
        }
        // The name and the stances the game read, and what the mod put in their place.
        let _ = write!(command, "; name read {} times", counts.context.asked);
        if counts.context.asked > 0 {
            let _ = write!(
                command,
                " (the game's own last: {:08x}; Aiming from the mod in {})",
                counts.game_context, counts.context.forced
            );
        }
        command.push_str("; stances the game read:");
        for (i, e) in ENUM_PROPERTIES.iter().zip(counts.enums) {
            match e {
                Some(v) => {
                    let _ = write!(command, " {i}={v}");
                }
                None => {
                    let _ = write!(command, " {i}=-");
                }
            }
        }
        let _ = write!(
            command,
            " (the aim's {AIM_STANCE} from the mod in {} of {})",
            counts.stance.forced, counts.stance.asked
        );
        // The two orientation properties: where the game's own value points from the view.
        for ((name, count), game) in ["body", "facing"]
            .iter()
            .zip(counts.quats)
            .zip(counts.game_quats)
        {
            let _ = write!(command, "; {name} property read {} times", count.asked);
            if let Some(heading) = game {
                let from_view = if heading.is_finite() {
                    deg(self
                        .tail
                        .last()
                        .map(|s| libm::fmodf(heading - s.view + 540.0, 360.0) - 180.0))
                } else {
                    String::from("no")
                };
                let _ = write!(command, " (the game's own last: {from_view} deg from the view; the view from the mod in {})", count.forced);
            }
        }
        let name = alloc::format!(
            "vr sidestep: #{} {} {}",
            self.next,
            test.method.name(),
            test.dir.name()
        );
        let mut line = alloc::format!(
            "{name}: body {} -> {:.0} deg from the view, turned {} deg, view swung {} deg, speed {:.2} -> {:.2} m/s; last {:.1} s: {} looks, moving in {}, to the side asked in {} (last: {} deg from the body), strafing flag up in {} of {}, forced state still there in {}; body at the end {} deg from the view; whole test: function asked {} times (yes by the game {}, turned to yes {}), property read {} times (yes by the game {}, turned to yes {}){}; {} hook calls, longest pause {} ms: {}",
            deg(before.map(|b| libm::fabsf(b.body))),
            body,
            deg(turn),
            deg(swing),
            before.map_or(0.0, |b| b.speed),
            speed,
            TAIL_US as f32 / 1_000_000.0,
            self.tail.len(),
            moving.len(),
            to_side,
            deg(self.tail.last().and_then(|s| s.to)),
            self.looks.1,
            self.looks.0,
            self.looks.2,
            deg(self.tail.last().map(|s| libm::fabsf(s.body))),
            counts.function.asked,
            counts.function.real,
            counts.function.forced,
            counts.property.asked,
            counts.property.real,
            counts.property.forced,
            command,
            self.steps,
            self.pause_us / 1000,
            outcome.name()
        );
        if before.is_some_and(|b| libm::fabsf(b.body) > FACING) {
            line.push_str(" (the body did not face the view before)");
        }
        self.lines.push(line);
        let mut props = alloc::format!("{name}: properties won:");
        for (i, won) in self.won.iter().enumerate() {
            let Some(w) = won else { continue };
            let _ = write!(
                props,
                " {i}={:08x} p{:.2} node {:x}",
                w.property, w.priority, w.node
            );
            match w.operand {
                Some(o) => {
                    let _ = write!(
                        props,
                        " op {:x} [{:x} {:x} {:x}];",
                        o.class, o.fields[0], o.fields[1], o.fields[2]
                    );
                }
                None => props.push_str(" no op;"),
            }
        }
        if self.won.iter().all(Option::is_none) {
            props.push_str(" none seen");
        }
        self.lines.push(props);
        self.found.push((test, outcome));
        self.next += 1;
        self.until_us = now_us + REST_US;
    }

    /// The run is over: nothing is forced, the summary goes to the log and the keys go up (the
    /// next steps try again while one does not).
    fn end(&mut self, now_us: u64, io: &mut impl Io, why: Option<&str>) {
        if self.finished || self.phase == Phase::Releasing {
            return;
        }
        io.forget();
        let list = |which: Outcome| {
            let mut s = String::new();
            for (t, _) in self.found.iter().filter(|(_, o)| *o == which) {
                if !s.is_empty() {
                    s.push_str(", ");
                }
                s.push_str(&t.method.name());
                s.push(' ');
                s.push_str(t.dir.name());
            }
            if s.is_empty() {
                s.push_str("none");
            }
            s
        };
        let found = alloc::format!(
            "sidesteps: {}; sidesteps with the body not to the view: {}; not measured: {}",
            list(Outcome::Sidestep),
            list(Outcome::SidestepBodyAway),
            list(Outcome::NotMeasured)
        );
        self.lines.push(match why {
            Some(why) => alloc::format!(
                "vr sidestep: stopped at #{} of {}: {why}; {found}",
                self.next,
                self.tests.len()
            ),
            None => alloc::format!("vr sidestep: {} tests done; {found}", self.tests.len()),
        });
        self.phase = Phase::Releasing;
        self.until_us = now_us + RELEASE_US;
        self.let_go(now_us, io);
    }

    /// The aim and every key up; the run is finished once they are, or when trying has taken
    /// too long.
    fn let_go(&mut self, now_us: u64, io: &mut impl Io) {
        if self.aim_down && io.aim(false) {
            self.aim_down = false;
        }
        let up = self.key(io, None) && !self.aim_down;
        if !up && now_us < self.until_us {
            return;
        }
        if !up {
            self.lines.push(String::from("vr sidestep: a key or the aim button could NOT be let go: tap W, A, S, D and the right mouse button once"));
        }
        self.lines.push(String::from("vr sidestep: end"));
        self.finished = true;
    }
}

/// The keys the test presses, and what this copy holds down right now (a bit per key, and one
/// for the aim button): for the last resort when the mod goes.
const KEYS: [(u16, u16); 4] = [AHEAD, Dir::Left.key(), Dir::Right.key(), Dir::Back.key()];
const HELD_AIM: u8 = 1 << 4;
static HELD: AtomicU8 = AtomicU8::new(0);

fn held_bit(key: (u16, u16)) -> u8 {
    KEYS.iter().position(|k| *k == key).map_or(0, |i| 1 << i)
}

/// Whatever this copy still holds down goes up (when the mod goes and the test could not be
/// ended in time).
fn let_go_held() {
    let held = HELD.swap(0, Ordering::AcqRel);
    for (i, key) in KEYS.iter().enumerate() {
        if held & (1 << i) != 0 {
            crate::force::press(*key, false);
        }
    }
    if held & HELD_AIM != 0 {
        crate::strafe::right_button(false);
    }
}

/// The game itself.
struct Real {
    sample: fn() -> Option<Sample>,
}

impl Real {
    /// Keeps [`HELD`] in step with a press or a release that went through.
    fn held(bit: u8, down: bool, ok: bool) -> bool {
        if ok && down {
            HELD.fetch_or(bit, Ordering::AcqRel);
        } else if ok {
            HELD.fetch_and(!bit, Ordering::AcqRel);
        }
        ok
    }
}

impl Io for Real {
    fn in_front(&self) -> bool {
        viper_rt::win32::focused_window().is_some()
    }

    fn ped(&self) -> usize {
        viper_rt::engine::local_ped()
    }

    fn key(&mut self, key: (u16, u16), down: bool) -> bool {
        // Nothing new is pressed once the test is told to stop.
        if down && STOP.load(Ordering::Acquire) {
            return false;
        }
        Real::held(held_bit(key), down, crate::force::press(key, down))
    }

    fn aim(&mut self, down: bool) -> bool {
        if down && STOP.load(Ordering::Acquire) {
            return false;
        }
        Real::held(HELD_AIM, down, crate::strafe::right_button(down))
    }

    fn apply(&mut self, method: Method, ped: usize, now_us: u64) -> Option<bool> {
        // SAFETY: inside the hook; `ped` is the local player's ped (checked by the step).
        unsafe {
            // Whatever the method: the receiver is looked up anew, in case the game changed it.
            follow(ped);
            apply(
                method,
                ped,
                now_us,
                (self.sample)().map(|s| s.view.to_radians()),
            )
        }
    }

    fn rest(&mut self, ped: usize) {
        rest();
        // SAFETY: `ped` is the local player's ped (checked by the step).
        unsafe { follow(ped) };
        // Every detour counts for the test, whatever it forces.
        IS_STRAFING.engage(is_strafing_at());
        PROPERTY.engage(property_at());
        SET_FACING.engage(facing_at());
        CONTEXT.engage(context_at());
        ENUM.engage(enum_at());
        QUAT.engage(quat_at());
    }

    fn forget(&mut self) {
        forget();
    }

    fn counts(&mut self) -> Counts {
        counts()
    }

    fn sample(&mut self) -> Option<Sample> {
        (self.sample)()
    }

    fn inner(&mut self, ped: usize) -> Option<Inner> {
        // SAFETY: `ped` is the local player's ped (checked by the step).
        unsafe { inner_of(ped) }
    }
}

struct Slot(UnsafeCell<Option<Run>>);
// SAFETY: only reached while `BUSY` is held.
unsafe impl Sync for Slot {}

/// `BUSY`: a thread is in [`with`]. `ACTIVE`: there is a run (set when it starts, cleared where
/// it is dropped). `STOP`: the run is to end at the next chance.
static BUSY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static RUN: Slot = Slot(UnsafeCell::new(None));

/// Runs `f` on the test, unless another thread is in here.
fn with<R>(f: impl FnOnce(&mut Option<Run>) -> R) -> Option<R> {
    if BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `BUSY` is ours until the store below.
    let r = f(unsafe { &mut *RUN.0.get() });
    BUSY.store(false, Ordering::Release);
    Some(r)
}

/// Whether a test is on (its keys may still be going up).
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Starts the test on the local player's ped (from an action, on the home thread). What it will
/// do, for the log.
///
/// # Safety
/// Patches the game's code the first time (the detours).
pub unsafe fn start_test(now_us: u64, armed: bool) -> Result<String, String> {
    if viper_rt::win32::focused_window().is_none() {
        return Err(String::from("the game's window is not in front"));
    }
    let ped = viper_rt::engine::local_ped();
    if !plausible(ped) {
        return Err(String::from("no player ped"));
    }
    if active() {
        return Err(String::from("a test is already on"));
    }
    let (how, _) = start(Method::ALL_DETOURS);
    if !IS_STRAFING.installed()
        && !PROPERTY.installed()
        && !SET_FACING.installed()
        && !CONTEXT.installed()
        && !QUAT.installed()
    {
        return Err(how);
    }
    let tests = plan(armed);
    let mut names = String::new();
    for m in methods(armed) {
        if !names.is_empty() {
            names.push_str(", ");
        }
        names.push_str(&m.name());
    }
    let motion = match motion_of(ped) {
        Some(m) => {
            let mut s = alloc::format!("motion data at {m:#x}, receivers");
            let base = viper_rt::hooks::game_base();
            for i in 0..RECEIVERS {
                let r = rd::<usize>(m + MOTION_RECEIVERS + i * 8);
                let class = if readable(r, 8) {
                    rd::<usize>(r).wrapping_sub(base)
                } else {
                    0
                };
                let _ = write!(s, " {i}:{class:x}");
            }
            s
        }
        None => {
            String::from("motion data NOT where it should be (the property tests will do nothing)")
        }
    };
    let what = alloc::format!(
        "{} tests ({}: {names}), {} s or a little more; {how}; command {}; {motion}",
        tests.len(),
        if armed {
            "a weapon in the hands"
        } else {
            "empty hands"
        },
        tests.len() as u64 * (REST_US + AHEAD_US + FORCE_US) / 1_000_000,
        if command_known() {
            "found"
        } else {
            "NOT where it should be (its tests will do nothing)"
        }
    );
    let run = Run::new(ped, tests, now_us);
    match with(|r| {
        if r.is_some() {
            return false;
        }
        *r = Some(run);
        STOP.store(false, Ordering::Release);
        true
    }) {
        Some(true) => {
            follow(ped);
            let _ = counts();
            ACTIVE.store(true, Ordering::Release);
            Ok(what)
        }
        _ => Err(String::from("a test is already on")),
    }
}

/// Inside [`with`]: the test's next step, or its end when it was told to stop. Drops the run
/// once it is finished. The lines for the log.
fn advance(r: &mut Option<Run>, now_us: u64, io: &mut impl Io) -> Vec<String> {
    const STOPPED: &str = "stopped by the key or the mod unloading";
    let Some(run) = r.as_mut() else {
        ACTIVE.store(false, Ordering::Release);
        STOP.store(false, Ordering::Release);
        return Vec::new();
    };
    if STOP.load(Ordering::Acquire) && run.phase != Phase::Releasing {
        run.end(now_us, io, Some(STOPPED));
    } else {
        run.step(now_us, io);
        // Told to stop while this step ran: this call ends the run (when the mod goes, no
        // other call comes).
        if STOP.load(Ordering::Acquire) {
            run.end(now_us, io, Some(STOPPED));
        }
    }
    let lines = core::mem::take(&mut run.lines);
    if run.finished {
        *r = None;
        ACTIVE.store(false, Ordering::Release);
        STOP.store(false, Ordering::Release);
        // Nothing uses the detours now ([`apply`] points them back when the setting does).
        release();
    }
    lines
}

/// From every hook call: the test's next step. The lines for the log.
pub fn tick(now_us: u64, sample: fn() -> Option<Sample>) -> Vec<String> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Vec::new();
    }
    with(|r| advance(r, now_us, &mut Real { sample })).unwrap_or_default()
}

/// Ends a test that is on (the key again, or the mod going): the keys go up, the game's own
/// answers are back. The lines for the log. A hook call that is in the test's step and does not
/// come out in time ends the test itself when it does, as would any later hook call.
pub fn stop_test(sample: fn() -> Option<Sample>) -> Vec<String> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Vec::new();
    }
    STOP.store(true, Ordering::Release);
    let start = viper_rt::sys::now_us();
    loop {
        let now_us = viper_rt::sys::now_us();
        if let Some(lines) = with(|r| advance(r, now_us, &mut Real { sample })) {
            return lines;
        }
        if now_us.saturating_sub(start) >= STOP_WAIT_US {
            break;
        }
        core::hint::spin_loop();
    }
    alloc::vec![String::from("vr sidestep: told to stop; a hook call is in the test's step and ends the test when it comes out")]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the view looks in the stand-in's world before the camera moves (degrees).
    const VIEW: f32 = 37.0;

    fn wrap(d: f32) -> f32 {
        libm::fmodf(d + 540.0, 360.0) - 180.0
    }

    /// A ped that turns to where it walks unless a method that "works" is on.
    struct Fake {
        front: bool,
        ped: usize,
        keys: Vec<((u16, u16), bool)>,
        aims: Vec<bool>,
        held: Vec<(u16, u16)>,
        aiming: bool,
        forced: Option<Method>,
        followed: bool,
        works: fn(Method) -> bool,
        /// While it walks ahead: where the body faces from the view.
        ahead_body: f32,
        /// While a method works: where the body faces from where the view was.
        body: f32,
        /// How far the camera has come round while a test's key is down.
        camera: f32,
        /// Nothing can be let go.
        stuck: bool,
        counts: Counts,
    }

    impl Fake {
        fn new(works: fn(Method) -> bool) -> Fake {
            Fake {
                front: true,
                ped: 0x1000,
                keys: Vec::new(),
                aims: Vec::new(),
                held: Vec::new(),
                aiming: false,
                forced: None,
                followed: false,
                works,
                ahead_body: 1.0,
                body: 2.0,
                camera: 0.0,
                stuck: false,
                counts: Counts::default(),
            }
        }

        /// The method that is on works, with the aim as the button really is.
        fn working(&self) -> bool {
            self.forced.is_some_and(|m| {
                (self.works)(Method {
                    aim: self.aiming,
                    ..m
                })
            })
        }
    }

    impl Io for Fake {
        fn in_front(&self) -> bool {
            self.front
        }
        fn ped(&self) -> usize {
            self.ped
        }
        fn key(&mut self, key: (u16, u16), down: bool) -> bool {
            if down {
                // One key at a time.
                assert!(
                    self.held.is_empty(),
                    "{key:?} pressed while {:?} is down",
                    self.held
                );
                self.held.push(key);
            } else {
                assert!(
                    self.held.contains(&key),
                    "{key:?} let go, but {:?} is down",
                    self.held
                );
                if self.stuck {
                    return false;
                }
                self.held.retain(|k| *k != key);
            }
            self.keys.push((key, down));
            true
        }
        fn aim(&mut self, down: bool) -> bool {
            assert_ne!(self.aiming, down);
            if !down && self.stuck {
                return false;
            }
            self.aims.push(down);
            self.aiming = down;
            true
        }
        fn apply(&mut self, method: Method, _ped: usize, _now_us: u64) -> Option<bool> {
            assert!(self.followed, "forced before the detours follow the ped");
            assert_eq!(
                method.aim, self.aiming,
                "the aim button and the test disagree"
            );
            self.forced = Some(method);
            self.counts.function.asked += 4;
            self.counts.property.asked += 1;
            if method.function {
                self.counts.function.forced += 4;
            }
            if method.property {
                self.counts.property.forced += 1;
                self.counts.function.real += 4;
            }
            if method.aim {
                self.counts.property.real += 1;
                self.counts.function.real += 4;
            }
            // The game's movement wants the body where the ped walks (here: 90 degrees left).
            self.counts.orientation.asked += 1;
            self.counts.orientation.forced += method.orientation as u32;
            self.counts.game_face = Some(GameFace {
                heading: VIEW + 90.0,
                angle: 0.0,
                tilt: 0.0,
                rate: 0.5,
                kind: 2,
            });
            self.counts.callers[0] = (0x52B_E88D, self.counts.callers[0].1 + 1);
            // The name and the stances: with empty hands "Default", no stance and the constant 2.
            self.counts.context.asked += 1;
            self.counts.context.forced += method.context as u32;
            self.counts.game_context = if method.aim { AIMING } else { 0xE4DF_46D5 };
            self.counts.stance.asked += 2;
            self.counts.stance.forced += 2 * method.stance as u32;
            self.counts.enums = if method.aim {
                [Some(3), Some(3), Some(0)]
            } else {
                [Some(0), Some(2), Some(0)]
            };
            // The orientations: the body's where the ped walks (the view under the aim), no
            // facing orientation at all.
            for (c, on) in self
                .counts
                .quats
                .iter_mut()
                .zip([method.body, method.facing])
            {
                c.asked += 1;
                c.forced += on as u32;
            }
            self.counts.game_quats = [
                Some(if method.aim { VIEW } else { VIEW + 90.0 }),
                Some(f32::NAN),
            ];
            method.command.then_some(true)
        }
        fn rest(&mut self, _ped: usize) {
            self.forced = None;
            self.followed = true;
        }
        fn forget(&mut self) {
            self.forced = None;
            self.followed = false;
        }
        fn counts(&mut self) -> Counts {
            core::mem::take(&mut self.counts)
        }
        fn sample(&mut self) -> Option<Sample> {
            let key = *self.held.first()?;
            if key == AHEAD {
                return Some(Sample {
                    speed: 2.0,
                    body: self.ahead_body,
                    to: Some(0.0),
                    heading: VIEW + self.ahead_body,
                    view: VIEW,
                });
            }
            let side = match Dir::ALL.into_iter().find(|d| d.key() == key)? {
                Dir::Left => 90.0,
                Dir::Right => -90.0,
                Dir::Back => 180.0,
            };
            let view = VIEW + self.camera;
            // Steps to the side with the body where it was, or turns to where it walks.
            let (speed, heading, to) = if self.working() {
                (1.35, VIEW + self.body, side)
            } else {
                (1.9, VIEW + side, 0.0)
            };
            Some(Sample {
                speed,
                body: wrap(heading - view),
                to: Some(to),
                heading,
                view,
            })
        }
        fn inner(&mut self, _ped: usize) -> Option<Inner> {
            let mut inner = Inner {
                strafing: self.working(),
                state: if self.forced.is_some_and(|m| m.command) {
                    MOTION_STATE_STRAFING
                } else {
                    0
                },
                won: [None; RECEIVERS],
            };
            if self.working() {
                inner.won[0] = Some(Won {
                    node: 0x2000,
                    property: 0x936B_4946,
                    priority: 1.0,
                    operand: Some(Operand {
                        class: 0x63C_0000,
                        fields: [1, 2, 3],
                    }),
                });
            }
            Some(inner)
        }
    }

    /// The plan the test first had, with empty hands: the run's mechanics are tried on it.
    fn classic() -> Vec<Test> {
        plan_of(&[
            Method::NOTHING,
            Method::PROPERTY,
            Method::PROPERTY_COMMAND,
            Method::ORIENTATION,
            Method::PROPERTY_ORIENTATION,
            Method::PROPERTY_COMMAND_ORIENTATION,
        ])
    }

    fn run_all(io: &mut Fake, armed: bool) -> Vec<String> {
        let mut run = Run::new(io.ped, if armed { plan(true) } else { classic() }, 0);
        let mut lines = Vec::new();
        let mut now = 0;
        while !run.finished && now < 120_000_000 {
            run.step(now, io);
            lines.append(&mut run.lines);
            now += 16_000;
        }
        assert!(run.finished);
        lines
    }

    /// Steps `run` every 16 ms from `now` until `until`; where the clock stands then.
    fn steps(run: &mut Run, io: &mut Fake, mut now: u64, until: u64) -> u64 {
        while now < until {
            run.step(now, io);
            now += 16_000;
        }
        now
    }

    fn results(lines: &[String]) -> Vec<&String> {
        lines
            .iter()
            .filter(|l| l.contains(" deg from the view"))
            .collect()
    }

    /// The number of looks a result line names.
    fn looks(line: &str) -> u32 {
        let at = line.find(" s: ").unwrap() + 4;
        line[at..].split(' ').next().unwrap().parse().unwrap()
    }

    #[test]
    fn only_the_strafing_property_is_left_of_a_method() {
        assert_eq!(Method::PROPERTY_BODY.only_strafing(), Method::PROPERTY);
        assert_eq!(
            Method::PROPERTY_CONTEXT_STANCE_BODY_FACING.only_strafing(),
            Method::PROPERTY
        );
        assert_eq!(Method::BODY.only_strafing(), Method::NOTHING);
        assert_eq!(Method::FUNCTION.only_strafing(), Method::NOTHING);
    }

    #[test]
    fn the_plan_has_every_method_to_every_side() {
        let p = plan(false);
        assert_eq!(p.len(), 15);
        assert_eq!(
            p[0],
            Test {
                method: Method::PROPERTY_BODY,
                dir: Dir::Left
            }
        );
        assert_eq!(
            p[3],
            Test {
                method: Method::PROPERTY_STANCE,
                dir: Dir::Left
            }
        );
        assert_eq!(
            p[8],
            Test {
                method: Method::PROPERTY_STANCE_BODY,
                dir: Dir::Back
            }
        );
        assert_eq!(
            p[9],
            Test {
                method: Method::PROPERTY_CONTEXT_STANCE_BODY,
                dir: Dir::Left
            }
        );
        assert_eq!(
            p[14],
            Test {
                method: Method::PROPERTY_CONTEXT_STANCE_BODY_FACING,
                dir: Dir::Back
            }
        );
        let p = plan(true);
        assert_eq!(p.len(), 9);
        assert_eq!(p[0].method, Method::AIM);
        assert_eq!(
            p[3],
            Test {
                method: Method::PROPERTY_BODY,
                dir: Dir::Left
            }
        );
        assert_eq!(
            p[8],
            Test {
                method: Method::PROPERTY_CONTEXT_STANCE_BODY,
                dir: Dir::Back
            }
        );
        let p = classic();
        assert_eq!(p.len(), 18);
        assert_eq!(
            p[3],
            Test {
                method: Method::PROPERTY,
                dir: Dir::Left
            }
        );
        assert_eq!(
            p[17],
            Test {
                method: Method::PROPERTY_COMMAND_ORIENTATION,
                dir: Dir::Back
            }
        );
    }

    #[test]
    fn the_body_is_told_a_heading_as_an_upright_quaternion() {
        for deg in [-170.0f32, -90.0, -37.0, 0.0, 12.5, 90.0, 179.0] {
            let (heading, tilt) = heading_of_quat(upright(deg.to_radians()));
            assert!(
                (heading.to_degrees() - deg).abs() < 0.01 && tilt == 0.0,
                "{deg}: {heading} {tilt}"
            );
        }
        // Facing north (heading 0) is no turn at all; facing west (90) is a quarter turn to the
        // left about the vertical.
        assert_eq!(upright(0.0), [0.0, 0.0, 0.0, 1.0]);
        let west = upright(90f32.to_radians());
        assert!((west[2] - 0.70710677).abs() < 1e-6 && (west[3] - 0.70710677).abs() < 1e-6);
        // A body that leans is not upright.
        assert!(heading_of_quat([0.3, 0.0, 0.0, 0.954]).1 > 0.29);
        // What the game's function reads: the quaternion first (aligned for its SSE loads), the
        // angle right after.
        assert_eq!(core::mem::align_of::<Facing>(), 16);
        assert_eq!(core::mem::size_of::<Facing>(), 32);
        assert_eq!(core::mem::offset_of!(Facing, angle), FACING_ANGLE);
        assert_eq!(core::mem::offset_of!(Facing, rate), FACING_RATE);
        assert_eq!(core::mem::offset_of!(Facing, kind), FACING_KIND);
    }

    #[test]
    fn a_side_is_a_step_only_towards_it() {
        assert!(Dir::Left.steps(90.0) && !Dir::Left.steps(0.0) && !Dir::Left.steps(-90.0));
        assert!(Dir::Right.steps(-80.0) && !Dir::Right.steps(80.0));
        assert!(Dir::Back.steps(175.0) && Dir::Back.steps(-170.0) && !Dir::Back.steps(90.0));
    }

    #[test]
    fn two_directions_are_apart_by_the_short_way() {
        assert_eq!(apart(10.0, 350.0), 20.0);
        assert_eq!(apart(-170.0, 170.0), 20.0);
        assert_eq!(apart(37.0, 217.0), 180.0);
        assert_eq!(apart(37.0, 37.0), 0.0);
        assert_eq!(apart(-90.0, 90.0), 180.0);
    }

    #[test]
    fn the_test_tells_a_sidestep_from_a_turned_body_and_leaves_no_key_down() {
        let mut io = Fake::new(|m| m.property);
        let lines = run_all(&mut io, false);
        let results = results(&lines);
        assert_eq!(results.len(), 18);
        assert!(
            results[0].contains(
                "#0 nothing left: body 1 -> 90 deg from the view, turned 89 deg, view swung 0 deg"
            ) && results[0].ends_with(": turned to where it walks"),
            "{}",
            results[0]
        );
        assert!(
            results[0].contains("function asked")
                && results[0].contains("(yes by the game 0, turned to yes 0)")
                && results[0]
                    .contains("; body told where to face 150 times (the mod's direction in 0;"),
            "{}",
            results[0]
        );
        // The name and the stances the game read are in the line, with nothing put in their place.
        assert!(
            results[0].contains("; body at the end 90 deg from the view; whole test:"),
            "{}",
            results[0]
        );
        assert!(results[0].contains("; name read 150 times (the game's own last: e4df46d5; Aiming from the mod in 0); stances the game read: 4=0 5=2 11=0 (the aim's 3 from the mod in 0 of 300); body property read 150 times (the game's own last: 90 deg from the view; the view from the mod in 0); facing property read 150 times (the game's own last: no deg from the view; the view from the mod in 0); 150 hook calls"), "{}", results[0]);
        assert!(
            results[3].contains("#3 property left: body 1 -> 2 deg from the view, turned 1 deg")
                && results[3].ends_with(": SIDESTEP"),
            "{}",
            results[3]
        );
        let n = looks(results[3]);
        assert!((29..=34).contains(&n), "{}", results[3]);
        assert!(results[3].contains(&alloc::format!("{n} looks, moving in {n}, to the side asked in {n} (last: 90 deg from the body), strafing flag up in {n} of {n}, forced state still there in 0;")), "{}", results[3]);
        let n = looks(results[6]);
        assert!(
            results[6].contains("#6 property+command left")
                && results[6].contains("the command said yes")
                && results[6].contains(&alloc::format!(
                    "strafing flag up in {n} of {n}, forced state still there in {n};"
                )),
            "{}",
            results[6]
        );
        // Telling the body where to face, alone, does not make this stand-in step to its side.
        assert!(
            results[9].contains("#9 orientation left")
                && results[9].ends_with(": turned to where it walks"),
            "{}",
            results[9]
        );
        assert!(results[9].contains("the game's own last: 90 deg from the view, 0 deg added, tilt 0.00, rate 0.50, kind 2; asked from 52be88d x150)") && !results[9].contains("the mod's direction in 0;"), "{}", results[9]);
        assert!(
            results[17].contains("#17 property+command+orientation back")
                && results[17].ends_with(": SIDESTEP"),
            "{}",
            results[17]
        );
        // Every test says its name, and what won the properties after.
        assert_eq!(
            lines.iter().filter(|l| l.ends_with(": starting")).count(),
            18
        );
        let props: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains("properties won:"))
            .collect();
        assert_eq!(props.len(), 18);
        assert!(
            props[0].ends_with("properties won: none seen"),
            "{}",
            props[0]
        );
        assert!(
            props[3].ends_with("properties won: 0=936b4946 p1.00 node 2000 op 63c0000 [1 2 3];"),
            "{}",
            props[3]
        );
        let last = &lines[lines.len() - 2];
        assert!(
            last.contains(
                "18 tests done; sidesteps: property left, property right, property back, property+command left, property+command right, property+command back, property+orientation left, property+orientation right, property+orientation back, property+command+orientation left, property+command+orientation right, property+command+orientation back; sidesteps with the body not to the view: none; not measured: none"
            ),
            "{last}"
        );
        assert_eq!(lines.last().unwrap(), "vr sidestep: end");
        // Keys: W and the test's key, each pressed once and let go once per test; none left down,
        // nothing forced and nobody followed at the end.
        assert_eq!(io.keys.len(), 72);
        assert_eq!(
            &io.keys[..4],
            &[
                (AHEAD, true),
                (AHEAD, false),
                (Dir::Left.key(), true),
                (Dir::Left.key(), false)
            ]
        );
        assert!(io.held.is_empty() && io.forced.is_none() && !io.followed && io.aims.is_empty());
    }

    #[test]
    fn the_name_is_in_the_log_before_anything_is_forced() {
        let mut io = Fake::new(|m| m.property);
        let mut run = Run::new(io.ped, classic(), 0);
        let (mut now, mut said, mut seen) = (0, None, 0);
        while !run.finished && now < 120_000_000 {
            run.step(now, &mut io);
            if run.lines.iter().any(|l| l.ends_with(": starting")) {
                // Only walking ahead so far.
                assert!(io.forced.is_none() && io.held == [AHEAD], "at {now}");
                said = Some(now);
                seen += 1;
            } else if let (Some(at), true) = (said, io.forced.is_some()) {
                // The first forcing comes in a later step, with time for the line to be written.
                assert!(now >= at + ANNOUNCE_US, "said at {at}, forced at {now}");
                said = None;
            }
            run.lines.clear();
            now += 16_000;
        }
        assert_eq!(seen, 18);
        assert!(said.is_none());
    }

    #[test]
    fn a_sidestep_with_the_body_elsewhere_is_told_apart() {
        let mut io = Fake::new(|m| m.orientation && !m.property);
        io.body = 60.0;
        let lines = run_all(&mut io, false);
        let results = results(&lines);
        assert!(
            results[9].contains("turned 59 deg")
                && results[9].ends_with(": SIDESTEP, BODY NOT TO THE VIEW"),
            "{}",
            results[9]
        );
        let last = &lines[lines.len() - 2];
        assert!(last.contains("sidesteps: none; sidesteps with the body not to the view: orientation left, orientation right, orientation back"), "{last}");
    }

    #[test]
    fn the_camera_coming_round_does_not_decide() {
        // A ped that turned to its left, with the camera now behind it (what fooled the sweep):
        // its body is 5 degrees from the view, and it is still a turned ped.
        let mut io = Fake::new(|_| false);
        io.camera = 85.0;
        let lines = run_all(&mut io, false);
        let results = results(&lines);
        assert!(
            results[0].contains(
                "#0 nothing left: body 1 -> 5 deg from the view, turned 89 deg, view swung 85 deg"
            ) && results[0].ends_with(": turned to where it walks"),
            "{}",
            results[0]
        );
        assert!(lines[lines.len() - 2]
            .contains("sidesteps: none; sidesteps with the body not to the view: none"));
        // A ped that steps to its side with its body where it was, while the camera comes
        // round: a sidestep, whatever the view does.
        let mut io = Fake::new(|m| m.property);
        io.camera = 70.0;
        let lines = run_all(&mut io, false);
        let results: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains(" deg from the view"))
            .collect();
        assert!(
            results[3].contains(
                "#3 property left: body 1 -> 68 deg from the view, turned 1 deg, view swung 70 deg"
            ) && results[3].ends_with(": SIDESTEP"),
            "{}",
            results[3]
        );
    }

    #[test]
    fn with_a_weapon_the_aim_is_held_and_let_go() {
        let mut io = Fake::new(|m| m.aim);
        let lines = run_all(&mut io, true);
        let results = results(&lines);
        assert_eq!(results.len(), 9);
        assert!(
            results[0].contains("#0 aim left")
                && results[0].contains("turned to yes 0)")
                && results[0].ends_with(": SIDESTEP"),
            "{}",
            results[0]
        );
        assert!(results[0].contains("; name read 150 times (the game's own last: 09a5b381; Aiming from the mod in 0); stances the game read: 4=3 5=3 11=0 (the aim's 3 from the mod in 0 of 300); body property read 150 times (the game's own last: 0 deg from the view; the view from the mod in 0)"), "{}", results[0]);
        assert!(
            results[3].contains("#3 property+body left")
                && results[3].ends_with(": turned to where it walks"),
            "{}",
            results[3]
        );
        assert!(
            results[6].contains("#6 property+context+stance+body left")
                && results[6].ends_with(": turned to where it walks"),
            "{}",
            results[6]
        );
        assert!(results[6].contains("(the game's own last: e4df46d5; Aiming from the mod in 150)") && results[6].contains("(the aim's 3 from the mod in 300 of 300); body property read 150 times (the game's own last: 90 deg from the view; the view from the mod in 150); facing property read 150 times (the game's own last: no deg from the view; the view from the mod in 0)"), "{}", results[6]);
        // The stand-in checks on every call that the button is down in the aim tests only.
        assert_eq!(io.aims, [true, false, true, false, true, false]);
        assert!(!io.aiming && io.held.is_empty());
    }

    #[test]
    fn a_window_that_goes_to_the_back_ends_the_test_with_the_keys_up() {
        let mut io = Fake::new(|m| m.function);
        let mut run = Run::new(io.ped, classic(), 0);
        let now = steps(&mut run, &mut io, 0, 5_000_000);
        assert!(!run.finished && !io.held.is_empty());
        io.front = false;
        run.step(now, &mut io);
        assert!(run.finished && io.held.is_empty() && io.forced.is_none() && !io.followed);
        assert!(run.lines.iter().any(|l| l.contains("went to the back")));
        assert_eq!(run.lines.last().unwrap(), "vr sidestep: end");
    }

    #[test]
    fn another_ped_ends_the_test() {
        let mut io = Fake::new(|m| m.function);
        let mut run = Run::new(io.ped, classic(), 0);
        let now = steps(&mut run, &mut io, 0, 5_000_000);
        io.ped = 0x2000;
        run.step(now, &mut io);
        assert!(run.finished && io.held.is_empty() && io.forced.is_none());
        assert!(run
            .lines
            .iter()
            .any(|l| l.contains("the player's ped changed")));
    }

    #[test]
    fn a_key_that_does_not_go_up_is_tried_again_and_nothing_else_is_pressed() {
        // At the end of the run: the key stays down for a while, then goes up.
        let mut io = Fake::new(|m| m.function);
        let mut run = Run::new(io.ped, classic(), 0);
        let now = steps(&mut run, &mut io, 0, 5_000_000);
        let presses = io.keys.len();
        io.stuck = true;
        io.front = false;
        let now = steps(&mut run, &mut io, now, now + 1_000_000);
        assert!(!run.finished && io.held.len() == 1 && io.forced.is_none());
        assert!(
            run.lines.iter().any(|l| l.contains("went to the back"))
                && !run.lines.iter().any(|l| l == "vr sidestep: end")
        );
        assert_eq!(io.keys.len(), presses);
        io.stuck = false;
        run.step(now, &mut io);
        assert!(run.finished && io.held.is_empty());
        assert_eq!(run.lines.last().unwrap(), "vr sidestep: end");
        assert!(!run.lines.iter().any(|l| l.contains("could NOT")));

        // It never goes up: the run gives up after a while and says so.
        let mut io = Fake::new(|m| m.function);
        let mut run = Run::new(io.ped, classic(), 0);
        let now = steps(&mut run, &mut io, 0, 5_000_000);
        io.stuck = true;
        io.front = false;
        steps(&mut run, &mut io, now, now + RELEASE_US + 100_000);
        assert!(run.finished && io.held.len() == 1);
        assert!(run.lines.iter().any(|l| l.contains("could NOT be let go")));

        // Between two keys of a test: W does not go up, so the test's key is not pressed and
        // the run ends (the stand-in fails on a second key).
        let mut io = Fake::new(|m| m.function);
        let mut run = Run::new(io.ped, classic(), 0);
        let now = steps(&mut run, &mut io, 0, 600_000);
        assert_eq!(io.held, [AHEAD]);
        io.stuck = true;
        let now = steps(&mut run, &mut io, now, now + 2_000_000);
        assert!(!run.finished && run.phase == Phase::Releasing && io.held == [AHEAD]);
        assert!(run
            .lines
            .iter()
            .any(|l| l.contains("stopped at #0 of 18: a key could not be pressed or let go")));
        io.stuck = false;
        run.step(now, &mut io);
        assert!(run.finished && io.held.is_empty());
    }

    #[test]
    fn a_pause_in_the_calls_spoils_the_test() {
        let mut io = Fake::new(|m| m.property);
        let mut run = Run::new(io.ped, classic(), 0);
        // Into the first test's forcing, then no call for 1.2 s: longer than a "yes" lasts.
        let mut now = 0;
        while io.forced.is_none() {
            run.step(now, &mut io);
            now += 16_000;
        }
        now += 1_200_000;
        let mut lines = Vec::new();
        while !run.finished && now < 120_000_000 {
            run.step(now, &mut io);
            lines.append(&mut run.lines);
            now += 16_000;
        }
        let results = results(&lines);
        assert!(
            results[0].contains("longest pause 1216 ms") && results[0].ends_with(": NOT MEASURED"),
            "{}",
            results[0]
        );
        assert!(
            results[1].ends_with(": turned to where it walks"),
            "{}",
            results[1]
        );
        assert!(
            lines[lines.len() - 2].contains("not measured: nothing left"),
            "{}",
            lines[lines.len() - 2]
        );
    }

    #[test]
    fn a_body_that_does_not_come_round_makes_the_walk_longer_and_is_said() {
        let mut io = Fake::new(|m| m.property);
        io.ahead_body = 100.0;
        let mut run = Run::new(io.ped, classic(), 0);
        let mut now = 0;
        while !run.lines.iter().any(|l| l.ends_with(": starting")) {
            run.step(now, &mut io);
            now += 16_000;
        }
        // The pause, then the walk up to its limit.
        assert!(
            now >= REST_US + AHEAD_MAX_US && now < REST_US + AHEAD_MAX_US + 100_000,
            "{now}"
        );
        let mut lines = Vec::new();
        while !run.finished && now < 200_000_000 {
            run.step(now, &mut io);
            lines.append(&mut run.lines);
            now += 16_000;
        }
        let results = results(&lines);
        assert!(
            results[0].ends_with(" (the body did not face the view before)"),
            "{}",
            results[0]
        );
        // A body that faces the view: the walk ends early, and nothing is said.
        let mut io = Fake::new(|m| m.property);
        let lines = run_all(&mut io, false);
        assert!(!lines
            .iter()
            .any(|l| l.contains("did not face the view before")));
    }

    #[test]
    fn told_to_stop_the_run_ends_at_once_or_when_its_keys_are_up() {
        // The only test that touches the flags the hook calls share.
        let mut io = Fake::new(|m| m.function);
        let mut slot = Some(Run::new(io.ped, classic(), 0));
        let mut now = 0;
        while now < 5_000_000 {
            assert!(advance(&mut slot, now, &mut io)
                .iter()
                .all(|l| !l.contains("stopped")));
            now += 16_000;
        }
        assert!(slot.is_some() && !io.held.is_empty());
        ACTIVE.store(true, Ordering::Release);
        STOP.store(true, Ordering::Release);
        let lines = advance(&mut slot, now, &mut io);
        assert!(slot.is_none() && io.held.is_empty() && io.forced.is_none());
        assert!(lines
            .iter()
            .any(|l| l.contains("stopped by the key or the mod unloading")));
        assert_eq!(lines.last().unwrap(), "vr sidestep: end");
        assert!(!STOP.load(Ordering::Acquire) && !ACTIVE.load(Ordering::Acquire));

        // With a key that does not go up, the run stays until it does, and is not ended twice.
        let mut io = Fake::new(|m| m.function);
        let mut slot = Some(Run::new(io.ped, classic(), 0));
        let mut now = 0;
        while now < 5_000_000 {
            advance(&mut slot, now, &mut io);
            now += 16_000;
        }
        io.stuck = true;
        ACTIVE.store(true, Ordering::Release);
        STOP.store(true, Ordering::Release);
        let mut lines = advance(&mut slot, now, &mut io);
        lines.extend(advance(&mut slot, now + 16_000, &mut io));
        assert!(
            slot.is_some()
                && io.held.len() == 1
                && STOP.load(Ordering::Acquire)
                && ACTIVE.load(Ordering::Acquire)
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.contains("stopped by the key"))
                .count(),
            1
        );
        io.stuck = false;
        let lines = advance(&mut slot, now + 32_000, &mut io);
        assert!(slot.is_none() && io.held.is_empty());
        assert_eq!(lines, ["vr sidestep: end"]);
        assert!(!STOP.load(Ordering::Acquire) && !ACTIVE.load(Ordering::Acquire));

        // Nothing to step: the flags are put right.
        ACTIVE.store(true, Ordering::Release);
        STOP.store(true, Ordering::Release);
        assert!(advance(&mut slot, now, &mut io).is_empty());
        assert!(!STOP.load(Ordering::Acquire) && !ACTIVE.load(Ordering::Acquire));
    }

    #[test]
    fn any_pace_of_the_hook_calls_ends_with_the_keys_up() {
        for every in [
            1_000u64, 7_000, 16_000, 33_000, 50_000, 100_000, 240_000, 700_000, 1_500_000,
        ] {
            for armed in [false, true] {
                let mut io = Fake::new(|m| m.property || m.aim);
                let mut run = Run::new(io.ped, if armed { plan(true) } else { classic() }, 0);
                let (mut now, mut lines) = (0, Vec::new());
                while !run.finished && now < 400_000_000 {
                    run.step(now, &mut io);
                    lines.append(&mut run.lines);
                    now += every;
                }
                assert!(
                    run.finished && io.held.is_empty() && !io.aiming && io.forced.is_none(),
                    "every {every}"
                );
                let results = results(&lines);
                assert_eq!(results.len(), if armed { 9 } else { 18 }, "every {every}");
                // Calls too far apart for a "yes" to last: nothing is called a result.
                if every > PAUSE_US {
                    assert!(
                        results.iter().all(|l| l.ends_with(": NOT MEASURED")),
                        "every {every}"
                    );
                }
                // At the paces the game has, every test is measured.
                if every <= 50_000 {
                    assert!(
                        lines[lines.len() - 2].ends_with("not measured: none"),
                        "every {every}: {}",
                        lines[lines.len() - 2]
                    );
                }
            }
        }
    }

    #[test]
    fn settings_name_the_method() {
        assert_eq!(Method::parse(Some("function")), Some(Method::FUNCTION));
        assert_eq!(Method::parse(Some("property")), Some(Method::PROPERTY));
        assert_eq!(
            Method::parse(Some(" property + command ")),
            Some(Method::PROPERTY_COMMAND)
        );
        assert_eq!(Method::parse(Some("command")), Some(Method::COMMAND));
        assert_eq!(Method::parse(Some("off")), None);
        assert_eq!(Method::parse(Some("")), None);
        assert_eq!(Method::parse(Some("aim")), None);
        assert_eq!(Method::parse(None), None);
        assert_eq!(Method::PROPERTY_COMMAND.name(), "property+command");
        assert_eq!(Method::NOTHING.name(), "nothing");
        assert_eq!(
            Method::parse(Some("property+orientation")),
            Some(Method::PROPERTY_ORIENTATION)
        );
        assert_eq!(
            Method::parse(Some("orientation")),
            Some(Method::ORIENTATION)
        );
        assert_eq!(
            Method::PROPERTY_COMMAND_ORIENTATION.name(),
            "property+command+orientation"
        );
        assert_eq!(
            Method::parse(Some(&Method::FUNCTION.name())),
            Some(Method::FUNCTION)
        );
        assert_eq!(
            Method::parse(Some("property+orientation+context")),
            Some(Method::PROPERTY_ORIENTATION_CONTEXT)
        );
        assert_eq!(
            Method::PROPERTY_CONTEXT_STANCE_BODY_FACING.name(),
            "property+context+stance+body+facing"
        );
        assert_eq!(
            Method::parse(Some("property+stance+body")),
            Some(Method::PROPERTY_STANCE_BODY)
        );
        assert_eq!(Method::parse(Some("context")), Some(Method::CONTEXT));
    }
}
