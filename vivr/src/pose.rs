//! The player's arms after the animation: the hands go where the VR controllers are.
//!
//! The game function at [`POSE_RVA`] (found by v0.6.9's bone watch) writes a skeleton's bones from
//! the animation: for each bone the transform relative to its parent (the "locals", at the start
//! of the bone buffer) and the transform in the skeleton's own space (the "objects", after the
//! locals and one root entry). Its first argument is the skeleton (`crSkeleton`: bone buffer at
//! +0, skeleton data at +0x18, active bones at +0x1D8). Its entry is detoured: the original runs,
//! then, for the player's skeleton only, each arm with a goal is bent (shoulder and elbow, see
//! [`solve`]) so the hand bone lands on the goal: the upper arm and everything below it turn
//! around the shoulder, the forearm and everything below it around the elbow, in the objects; the
//! two bones' locals are rewritten to match. (v0.7.0 showed that what is written here is drawn.)
//! Then the hand (and everything below it) turns around the wrist so that its fingers and its
//! thumb point where the controller says ([`hand_axes`], [`frame_turn`]; 0.9.0). And the bones
//! that hang beside the upper arm from its parent (the shoulder's helpers, which the game
//! places by the arm it animated) take a part of the upper arm's turn around the shoulder, by
//! where they are ([`shoulder_weight`]; 0.9.5. 0.9.1 turned them all the way and dented the
//! collar; 0.9.2 to 0.9.4 left them and the sleeve hung).
//!
//! A ped's clothes bring bones of their own (0.9.2 log: 9 sub-skeletons, 560 bones the body's
//! and 262 the clothes', one sub-skeleton each: the shirt, the trousers, rings round the arms,
//! a watch...). The skeleton data's parent table does not have them, but their local entries
//! are told from bones of the body (0.9.4 log: [`parents_by_local`]), and the game places them
//! before this detour, by the arm it animated. So those that hang from an arm's bones join the
//! arm's lists when the arms are found, and turn with them ([`clothes_bind`]; 0.9.5).
//!
//! Before writing, each call checks that the layout reads as described (the upper arm's object
//! equals its parent's object followed by its local); if it does not, nothing is written and the
//! counts say so.
//!
//! The original's other arguments are the animation's frame and, per bone, where in it the
//! bone's values are (12 bytes a bone: 16-bit places, in 4-byte steps, of its translation, its
//! rotation and its scale; a value of all ones means "the bone's default"). 0.9.5 showed a long
//! sleeve that stays where the game's arm was although every bone of the arm and of the clothes
//! turns here: something reads the arm from elsewhere. So the turned arm bones' rotations are
//! also written into the frame ([`set_frame_write`]; 0.9.6), for whatever reads it later, and
//! the counts tell what else is posed from the same frame.
//!
//! 0.9.6 showed the sleeve as before with the frame written. But a ped's body has bones that lie
//! on an arm and do not hang from it in the skeleton (0.9.3: the watch hangs from two such bones
//! at the wrist): the game puts them by the arm it animated, before this detour, and what is
//! skinned to them stays there. So when the arms are found, every bone that is on an arm in the
//! skeleton's rest pose and is in the same place on that arm in the pose of the moment (the arm
//! carries it) joins the arm's lists too, whatever it hangs from ([`rest_bind`]; 0.9.7).
//!
//! 0.9.7 found no such bone with a long sleeve on, and its counts showed something else: the
//! game also poses small skeletons (70 bones) made from the player's body data, about seven
//! times for each call for the player, and a few more from the player's frame. If the clothes
//! are drawn from such skeletons, the arm must turn there as well. So every other skeleton
//! posed with the player's body data or from the player's frame is counted and described
//! ([`describe`]), and one with the player's body data whose bones are where the player's were
//! before this detour changed them (the same pose: the player's own, not a passer-by's) gets
//! the same arms ([`pose_twin`]; 0.9.8).
//!
//! 0.9.8 showed those small skeletons to be other peds with the same body. And one thing in the
//! pictures says the sleeve is skinned to bones of this very skeleton: the cuff (bones this
//! detour turns) follows the hand while the rest of the same garment stays on the game's arm.
//! So there are bones here that the game keeps on its arm and that are neither below the arm
//! nor on it in the rest pose. They are found by what they do: at every call, before anything
//! is written, each bone outside the arms' lists is looked at against the six parts of the
//! game's arms (its place and turn in the part's axes), and one that keeps its place on a part
//! while the part moves against the bone's own parent follows that part: it and the bones below
//! it turn with the arm from then on ([`follow_look`], [`follow_find`]; 0.9.9).
//!
//! 0.9.9 found only the two bones at the left wrist that were known (of 635 looked at while the
//! game's arms went 40 to 80 cm): the sleeve is not skinned to a bone of this skeleton that the
//! detour leaves alone. What is left is something computed from the animation's frame before
//! the pose function runs. The job that prepares a creature's frame (game+0x2bb3e70) runs, for
//! each of the creature's learned models, the function at [`MODEL_RVA`]: it gathers the model's
//! inputs from the frame (and from bones worked out of the frame) and hands them over to be
//! evaluated; the frame it is given is the one the pose function is called with afterwards. If
//! a garment's shape comes from such a model, it is fed the game's arm. So that function is
//! detoured too: for the player's skeleton, the arm bones' turns as this detour left them at
//! the last pose call are written into the frame before the model reads it (and the game's own
//! values are put back before the pose function reads the frame, so that everything here still
//! starts from the game's arm); or, as an experiment, the model is not run at all for the
//! player ([`model_detour`], [`set_model_mode`]; 0.9.10).
//!
//! 0.9.10 showed that the player's one such model reads no bone and that the sleeve is the same
//! without it: the long sleeve is left as it is.
//!
//! Shots (0.9.11). The game works out where a shot goes in one function ([`VECTOR_RVA`]: from
//! the gun task's fire, before the weapon fires): for the player from the gameplay camera, for
//! other peds (a flag in its first argument) from the gun itself, by the weapon object's own
//! place and direction (game+0x12ca110: the muzzle, and from there along the barrel as far as
//! the weapon reaches). The weapon is in the hand this detour places, so for the player, while
//! the right arm is posed here, that flag is set for the length of the call: the shot leaves
//! the muzzle along the barrel, wherever the hand points ([`vector_detour`], [`set_hand_aim`]).
//!
//! The goals come from the hook calls ([`set_goals`]: where each controller is, in the ped's
//! axes) or, for a test without a headset (Ctrl+Num*), are made here: both hands circling,
//! raised at the sides and then in front of the chest.
//!
//! The detour goes through a small page of our own (a jump through a slot) that outlives this DLL:
//! on unload the slot is pointed at the original function, and a new copy of the mod finds the
//! page again (by its mark) and points the slot back at itself. VIper's patcher has no unpatch.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::{self as g, native_mesh as nm};
use viper_rt::link::game_addr;
use viper_rt::math::Vec3;

use crate::head::{qmul, readable, rotate, Xform};
use crate::relay::{Moved, Relay};

/// One bone's entry in the pose function's third argument (where its values are in the frame).
const FRAME_ENTRY: usize = 12;
/// The game function that poses a skeleton from the animation (game_scarlett_master 1.0.2.1).
pub const POSE_RVA: u32 = 0x04DA_5740;
/// The game function that runs one learned model of a creature on its animation frame
/// (item, frame layout, frame data, context, a component's data, dt): see the top of this file.
pub const MODEL_RVA: u32 = 0x006E_9390;
/// Its first instructions (push rbp, r15, r14, r13, r12, rsi, rdi, rbx; sub rsp, 0x58): whole,
/// nothing that depends on where they run.
const MODEL_CODE: [u8; 16] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x58,
];
/// The game function that sets up the context its pose solvers read a creature's frame through
/// (context, skeleton, frame data, what holds the bones' places in the frame): game+0x516d800
/// calls it, and that one is called before each stage of solvers that work on the frame before
/// the pose function runs (game+0x48aaa10: the limbs' solvers game+0x26970e0, then the listed
/// ones game+0x4ee3000). Those solvers read a bone from the frame through the context
/// (game+0x4f64ac0 its local, game+0x4f64580 its place in the skeleton, cached in the context
/// in rows of 0x40 bytes: busca6 found the game's arm in such rows). 0.9.37: what is computed
/// from the arm before the pose function (the sleeve?) is given the mod's arm there.
pub const SOLVE_RVA: u32 = 0x0516_D840;
const SOLVE_CODE: [u8; 16] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x83, 0xC1, 0x08,
];
/// In the model function's context (built by game+0x4e2ab00): what holds the bones' places in
/// the frame (the pose function's third argument is this + [`MAP_IN_HOLDER`]), and the skeleton.
const CTX_MAP_HOLDER: usize = 0x0;
const CTX_SKELETON: usize = 0x8;
const MAP_IN_HOLDER: usize = 0x20;
/// The frame's data in that context: what the model's bone inputs are read from.
const CTX_FRAME: usize = 0x18;
/// In a model item: what binds its inputs to the frame's layout.
const MODEL_BINDING: usize = 0x38;
/// So many of a model's bone inputs are told in the log (and every one of the arms).
const MODEL_BONES_TOLD: usize = 48;
/// The arm's turns kept for the model are used for this long (us).
const FEED_FRESH_US: u64 = 100_000;
/// What the model's detour does for the player: nothing; the arm's turns go into the frame
/// first; the model is not run.
pub const MODEL_LEAVE: u32 = 0;
pub const MODEL_FEED: u32 = 1;
pub const MODEL_SKIP: u32 = 2;
/// The game function that works out where a shot goes (what holds the ped and the flags, where
/// the shot starts and ends (out), the target, three more): see the top of this file.
pub const VECTOR_RVA: u32 = 0x02C2_C920;
/// Its first instructions (push r15, r14, r13, r12, rsi, rdi, rbp, rbx; mov eax, 0x13f8): whole,
/// nothing that depends on where they run (the call that follows stays where it is).
const VECTOR_CODE: [u8; 17] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0xB8, 0xF8, 0x13, 0x00,
    0x00,
];
/// The function that keeps, for each weapon and frame, where its muzzle is and how it is turned
/// in the world (from the weapon's own skeleton): the shots "from the gun" and what lets the
/// game fire read that record.
pub const RECORD_RVA: u32 = 0x0504_EED0;
/// Its first instructions (push r15, r14, rsi, rdi, rbp, rbx; sub rsp, 0xa8): whole, nothing
/// that depends on where they run.
const RECORD_CODE: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xA8, 0x00, 0x00, 0x00,
];
/// In a weapon: the record's turn (four floats), its place (three floats and two cells of 32 m)
/// and whether it holds.
const REC_TURN: usize = 0xC40;
const REC_PLACE: usize = 0xC50;
const REC_VALID: usize = 0xC78;
/// A muzzle this near one of the player's hands (the game's or the one posed here) is the
/// player's gun.
const REC_NEAR_M: f32 = 0.6;
/// In a weapon: its entity (the object in the hand).
const REC_ENTITY: usize = 0x340;
/// The record is left alone and only looked at, or made what it would be with the gun in the
/// game's own hand (what the game wants to see before it fires).
pub const RECORD_WATCH: u32 = 1;
pub const RECORD_FAKE: u32 = 2;
/// In that function's first argument: the ped, and the flags; the flag that takes the shot
/// from the gun's own place and direction and not from the camera.
const SHOT_PED: usize = 0x0;
const SHOT_FLAGS: usize = 0x8;
const SHOT_FROM_GUN: u8 = 2;
/// In an entity: its axes in the world (three rows of four floats), then its place (three
/// floats and two 16-bit cells of 32 m for x and y), as the shot function reads them.
const ENTITY_AXES: usize = 0x40;
const ENTITY_PLACE: usize = 0x70;
/// A gun's line starts this near the hand that holds it, or the hand is not the one it rides.
const HAND_TO_MUZZLE_M: f32 = 0.45;
/// Its first instructions (push r15..rbx; sub rsp, 0x128): whole, no RIP-relative addressing.
const PROLOGUE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x28,
    0x01, 0x00, 0x00,
];
/// The mark at the end of our page, to find it again after a reload.
const MARK: u64 = u64::from_le_bytes(*b"VRARM01\0");
const PAGE: usize = 0x1000;
const SLOT: usize = 0x40;
const TRAMP: usize = 0x48;
const MARK_AT: usize = 0x50;
const MAX_DESC: usize = 256;
/// The most chains of bones below a hand that are looked at as fingers.
const MAX_ROOTS: usize = 8;
/// The most bones beside the upper arm (below its parent) that turn with it.
const MAX_NEAR: usize = 48;
const MAX_BONES: u32 = 2048;
/// The most sub-skeletons past the first (the clothes', each with bones of its own).
const MAX_SUBS: usize = 16;
/// The most bones past the primary ones that are looked at.
const MAX_CLOTH: usize = 512;
/// A clothes' bone with no parent in an arm goes with a bone of its sub-skeleton that has one
/// when it is this near to it (m): a watch's bones beside the one that hangs from the forearm.
const SIBLING_M: f32 = 0.12;
/// The most bones of the body outside the arms that turn with them (what clothes' bones hang
/// from at a wrist).
const MAX_OUTER: usize = 16;
/// Skeleton field: for each bone past the primary ones its parent (16-bit, an index in the whole
/// skeleton), as the pose function looks a parent up (game+0x4da5a50); the primary bones'
/// parents are in the first skeleton data.
const SKEL_EXTRA_PARENTS: usize = 0x198;
/// One bone in a skeleton data's bone array: its default rotation, translation and scale (16
/// bytes each) come first (the pose function takes them when the frame has none for the bone).
const BONE_DATA_SIZE: usize = 0x50;
/// A bone is "on an arm" in the rest pose within this distance (m) of the line of its bones.
const ON_ARM_M: f32 = 0.12;
/// ... and not before this part of the way from the shoulder to the elbow (nearer the joint the
/// torso's bones are as near).
const ON_ARM_FROM: f32 = 0.2;
/// The arm carries a bone when its place on the arm's bone differs by no more than this (m)
/// between the rest pose and the pose of the moment.
const CARRIED_M: f32 = 0.04;
/// The arm must be at least this far (degrees) from its rest pose to tell what it carries.
const MIN_TURN_DEG: f32 = 20.0;
/// The hand's length for "on the arm" (m), past the wrist along the forearm.
const HAND_M: f32 = 0.20;
/// A bone is "near the arm now" (for the log) within this distance (m) of the line of its bones.
const NEAR_NOW_M: f32 = 0.09;
/// The most bones near an arm but not carried by it that the log names.
const MAX_LOOSE: usize = 48;
/// The most other skeletons (the player's body data, or posed from the player's frame) that
/// are told apart and counted.
const MAX_OTHERS: usize = 16;
/// The player's bones whose places are kept from call to call, to tell a twin by its pose.
const KEPT: usize = 640;
/// A twin's bone is "where the player's is" within this (m): the twin may be posed a frame
/// apart from the player.
const SAME_POSE_M: f32 = 0.02;
/// The arms' parts a bone may follow: the left upper arm, forearm and hand, then the right ones.
const SEGS: usize = 6;
/// The most bones that are looked at for following an arm.
const TRACK_BONES: usize = 1024;
/// A bone is looked at against a part while it is within this (m) of the part's line.
const FOLLOW_NEAR_M: f32 = 0.30;
/// The part's far end must have gone at least this far (m), seen from the bone's parent, to tell.
const FOLLOW_MOVED_M: f32 = 0.05;
/// A bone follows a part when its place on the part varied by no more than this share of how
/// far the part went seen from the bone's parent (and never less than [`FOLLOW_KEEP_M`]) ...
const FOLLOW_KEEP: f32 = 0.2;
const FOLLOW_KEEP_M: f32 = 0.006;
/// ... and its turn against the part by no more than this share of the part's turn seen from
/// the bone's parent (and never less than [`FOLLOW_KEEP_DEG`]): a bone at a joint that does not
/// turn with the part keeps its place too.
const FOLLOW_TURN: f32 = 0.6;
const FOLLOW_KEEP_DEG: f32 = 6.0;
/// Looks at a bone and a part before anything is said about them.
const FOLLOW_LOOKS: u32 = 20;
/// For the log: a bone "nearly" follows when its place varied by less than this share.
const FOLLOW_NEARLY: f32 = 0.6;
/// The most bones that turn with the arms for following them (with the bones below them).
const MAX_EXTRA: usize = 96;
/// Every part's bit in [`Track::dead`], and the mark of a bone that is in the arms' lists.
const ALL_PARTS: u8 = 0x3F;
const LISTED: u8 = 0xFF;
/// How far (m) the upper arm's object may be from what its parent and local say.
const CHECK_M: f32 = 0.01;
/// Goals from the hook calls older than this are not used (VR went off, the mod is stuck).
const STALE_US: u64 = 300_000;
/// A goal further than this from the shoulder is not a hand (m).
const MAX_GOAL_M: f32 = 1.6;

pub const OFF: u32 = 0;
/// Goals from the hook calls ([`set_goals`]).
pub const LIVE: u32 = 1;
/// The test: goals made here, around the head bone.
pub const SIM: u32 = 2;

/// Plain data shared with the detour (any thread): one writer at a time, readers retry.
struct Seq<T: Copy> {
    seq: AtomicU32,
    writing: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: `value` is only read by copy and checked against `seq`; writers exclude each other.
unsafe impl<T: Copy> Sync for Seq<T> {}

impl<T: Copy> Seq<T> {
    const fn new(value: T) -> Self {
        Self {
            seq: AtomicU32::new(0),
            writing: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    fn write(&self, v: T) {
        while self.writing.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        self.seq.fetch_add(1, Ordering::AcqRel);
        // SAFETY: the only writer (`writing`); readers copy and check `seq`.
        unsafe { core::ptr::write_volatile(self.value.get(), v) };
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.writing.store(false, Ordering::Release);
    }

    /// `T` must be valid for any bits (numbers only): a torn copy is made, then thrown away.
    fn read(&self) -> Option<T> {
        for _ in 0..8 {
            let s = self.seq.load(Ordering::Acquire);
            if s & 1 == 1 {
                core::hint::spin_loop();
                continue;
            }
            // SAFETY: see above.
            let v = unsafe { core::ptr::read_volatile(self.value.get()) };
            if self.seq.load(Ordering::Acquire) == s {
                return Some(v);
            }
        }
        None
    }
}

/// State of the detour's own that the log reads too: whoever comes second does not wait long.
struct Locked<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: `value` is only reached through `with`, one caller at a time (`busy`).
unsafe impl<T> Sync for Locked<T> {}

impl<T> Locked<T> {
    const fn new(value: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Runs `f` on the value if nobody else is at it (asking up to `tries` times).
    fn with<R>(&self, tries: u32, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        for _ in 0..tries.max(1) {
            if !self.busy.swap(true, Ordering::Acquire) {
                // SAFETY: the only one at the value until `busy` is cleared.
                let r = f(unsafe { &mut *self.value.get() });
                self.busy.store(false, Ordering::Release);
                return Some(r);
            }
            core::hint::spin_loop();
        }
        None
    }
}

/// One bone against one part of an arm, over the looks so far (all zero: not looked at yet).
#[derive(Clone, Copy)]
struct Pair {
    looks: u32,
    /// At the first look: the bone's place and turn in the part's axes, and the part's far end
    /// and turn in the axes of the bone's parent.
    c0: [f32; 3],
    q0: [f32; 4],
    m0: [f32; 3],
    s0: [f32; 4],
    /// The most each has differed from the first look since (m; for the turns 1 - |dot|).
    dev: f32,
    rdev: f32,
    moved: f32,
    turn: f32,
    /// How far (m) the bone was from the part's line at the last look.
    d: f32,
}

/// See [`follow_look`]. All zero when new (it is big: kept out of the DLL's file that way).
struct Track {
    /// The skeleton's bones ([`signature`]) and their count when the looks began; `bad`: its
    /// parents could not be read.
    sig: usize,
    n: u32,
    bad: u32,
    calls: u32,
    looks: u32,
    /// Per bone: its parent + 1 (0: none), and the parts it is not looked at against (bits).
    up: [u16; TRACK_BONES],
    dead: [u8; TRACK_BONES],
    /// Per part: its far end at the first look and how far it has gone from there since (m).
    end0: [[f32; 3]; SEGS],
    swing: [f32; SEGS],
    pairs: [[Pair; SEGS]; TRACK_BONES],
}

impl Track {
    const NEW: Track = Track {
        sig: 0,
        n: 0,
        bad: 0,
        calls: 0,
        looks: 0,
        up: [0; TRACK_BONES],
        dead: [0; TRACK_BONES],
        end0: [[0.0; 3]; SEGS],
        swing: [0.0; SEGS],
        pairs: [[Pair {
            looks: 0,
            c0: [0.0; 3],
            q0: [0.0; 4],
            m0: [0.0; 3],
            s0: [0.0; 4],
            dev: 0.0,
            rdev: 0.0,
            moved: 0.0,
            turn: 0.0,
            d: 0.0,
        }; SEGS]; TRACK_BONES],
    };
}

/// The bones that follow an arm without hanging from it, as last found: the first `direct` by
/// their own looks, the rest for being below one of those. `seg`: the part (arm * 3 + part).
#[derive(Clone, Copy, PartialEq)]
struct Extra {
    skel: usize,
    bones: u32,
    n: u32,
    direct: u32,
    bone: [u16; MAX_EXTRA],
    seg: [u8; MAX_EXTRA],
}

/// One arm's bones (indices in the skeleton).
#[derive(Clone, Copy)]
struct Arm {
    ok: u32,
    upper: u16,
    fore: u16,
    hand: u16,
    upper_parent: u16,
    fore_parent: u16,
    hand_parent: u16,
    /// The upper arm and every bone below it; the forearm and every bone below it; the hand and
    /// every bone below it.
    n_upper: u16,
    n_fore: u16,
    n_hand: u16,
    below_upper: [u16; MAX_DESC],
    below_fore: [u16; MAX_DESC],
    below_hand: [u16; MAX_DESC],
    /// The hand's children that start a chain of bones (the fingers), the next bone of each
    /// chain, and which of them is the thumb by its shorter chain (`u16::MAX`: not told so).
    n_roots: u16,
    roots: [u16; MAX_ROOTS],
    knuckles: [u16; MAX_ROOTS],
    thumb: u16,
    /// The hand's own axes (along the fingers, the thumb's side) as the rest pose has its
    /// fingers (agarre9: the live fingers turned them, and the hand and the gun with them).
    rest_axes: [f32; 6],
    rest_axes_ok: u16,
    /// The bones beside the upper arm: the other children of its parent that have bones below
    /// them, and those bones.
    n_near: u16,
    near: [u16; MAX_NEAR],
}

impl Arm {
    const NONE: Arm = Arm {
        ok: 0,
        upper: 0,
        fore: 0,
        hand: 0,
        upper_parent: 0,
        fore_parent: 0,
        hand_parent: 0,
        n_upper: 0,
        n_fore: 0,
        n_hand: 0,
        below_upper: [0; MAX_DESC],
        below_fore: [0; MAX_DESC],
        below_hand: [0; MAX_DESC],
        n_roots: 0,
        roots: [0; MAX_ROOTS],
        knuckles: [0; MAX_ROOTS],
        thumb: u16::MAX,
        rest_axes: [0.0; 6],
        rest_axes_ok: 0,
        n_near: 0,
        near: [0; MAX_NEAR],
    };
}

/// The player's skeleton and its arms (left, right).
#[derive(Clone, Copy)]
struct Rig {
    skel: usize,
    head: u16,
    arms: [Arm; 2],
    /// The bones in its buffer when the arms were found: with another count the lists are not
    /// to be used.
    bones: u32,
}

/// Where the hands go.
#[derive(Clone, Copy)]
struct Goals {
    mode: u32,
    /// When they were set (LIVE).
    time_us: u64,
    /// Per hand (left, right): wanted, and where (the ped's axes, from its origin).
    on: [u32; 2],
    at: [[f32; 3]; 2],
    /// Per hand: its direction is wanted too, and where its fingers and its thumb's side point
    /// (the ped's axes).
    turn: [u32; 2],
    along: [[f32; 3]; 2],
    thumb: [[f32; 3]; 2],
}

static RIG: Seq<Rig> = Seq::new(Rig {
    skel: 0,
    head: 0,
    arms: [Arm::NONE; 2],
    bones: 0,
});
static GOALS: Seq<Goals> = Seq::new(Goals {
    mode: OFF,
    time_us: 0,
    on: [0; 2],
    at: [[0.0; 3]; 2],
    turn: [0; 2],
    along: [[0.0; 3]; 2],
    thumb: [[0.0; 3]; 2],
});
/// The skeleton to pose (the player's), 0 for none: the detour's first, cheap test.
static SKEL: AtomicUsize = AtomicUsize::new(0);
/// Our page and the original function (trampoline).
static STUB: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static IN_FLIGHT: AtomicU32 = AtomicU32::new(0);

// Counts, for the log.
static CALLS: AtomicU32 = AtomicU32::new(0);
static MINE: AtomicU32 = AtomicU32::new(0);
static MISFITS: AtomicU32 = AtomicU32::new(0);
static STALE: AtomicU32 = AtomicU32::new(0);
static BAD_SIZE: AtomicU32 = AtomicU32::new(0);
static WRITTEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static UNREACHED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static SKIPPED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Hands turned, and hands whose own directions could not be told from their bones.
static TURNED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static NO_AXES: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// How much of the upper arm's turn the bones beside it take (an f32's bits; 1.0).
static SHOULDER: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// The clothes' bones that hang from the arms turn with them (1) or not (0).
static CLOTHES: AtomicU32 = AtomicU32::new(1);
/// The gap between the arm posed here and the game's own (0.9.21, for the sleeve: the clothes
/// that stay behind seem to be placed by the arm the game animated). Measured at each pose call
/// while it is on (`arm_gap`): per arm the wrist's and the elbow's way (mm) and the upper arm's
/// turn (tenths of a degree), now and the largest since the last line of the log; the time of
/// the last measure (us) and how many there were.
static GAP_ON: AtomicU32 = AtomicU32::new(0);
static GAP_NOW: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static GAP_MAX: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static GAP_US: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static GAP_CALLS: AtomicU32 = AtomicU32::new(0);
/// With the gap: the lengths of the three bones' turns below their parents as the game gave
/// them at the last pose call (0.9.41; a turn's length is one, and what is fed back must stay so).
static GAP_LEN: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
/// And how long the upper arm and the forearm were as the game gave them (m).
static GAP_BONE: [[AtomicU32; 2]; 2] = [const { [const { AtomicU32::new(0) }; 2] }; 2];
/// The bones that ride on an arm without hanging from it turn with it (1) or not (0).
static RIDERS: AtomicU32 = AtomicU32::new(1);
/// When the detour last wrote to the skeleton (us; 0 never), and what the skeleton's bones were
/// when its arms were found ([`signature`]).
static WROTE_US: AtomicU64 = AtomicU64::new(0);
static SIG: AtomicUsize = AtomicUsize::new(0);
/// The arm's turns also go into the animation's frame (1) or not (0).
static FRAME_WRITE: AtomicU32 = AtomicU32::new(1);
/// The frame and the bones' places in it at the player's last call, and the skeleton data of the
/// player's body.
static FRAME: AtomicUsize = AtomicUsize::new(0);
static MAP: AtomicUsize = AtomicUsize::new(0);
static BODY_DATA: AtomicUsize = AtomicUsize::new(0);
/// Rotations written into the frame (per arm); bones whose value in the frame was not what the
/// game had just read from it; bones with no value there; times the frame still had what this
/// mod wrote at the call before.
static FRAMED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static FRAME_MISFITS: AtomicU32 = AtomicU32::new(0);
static FRAME_EMPTY: AtomicU32 = AtomicU32::new(0);
/// Of the misfits, those that held no turn, and the most degrees one was off (tenths).
static FRAME_NO_TURN: AtomicU32 = AtomicU32::new(0);
static FRAME_OFF_DEG: AtomicU32 = AtomicU32::new(0);
static FRAME_KEPT: AtomicU32 = AtomicU32::new(0);
/// The upper arms' rotations as last written into the frame (bits).
static LAST_Q: [[AtomicU32; 4]; 2] = [const { [const { AtomicU32::new(0) }; 4] }; 2];
/// The different frames the player's skeleton was posed from (the first four) and how often the
/// frame was another than at the call before.
static FRAMES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static FRAME_CHANGES: AtomicU32 = AtomicU32::new(0);
/// Other skeletons posed from the player's frame, and other skeletons with the player's body
/// data: how many calls, and the first four of each (the skeleton, its bones).
static SAME_FRAME: AtomicU32 = AtomicU32::new(0);
static SAME_FRAME_SKELS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static SAME_DATA: AtomicU32 = AtomicU32::new(0);
static SAME_DATA_SKELS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
/// The other skeletons follow the player's arms (1) or are only counted (0).
static TWINS: AtomicU32 = AtomicU32::new(1);
/// The other skeletons seen (0: free), and per skeleton: calls; calls from the player's frame;
/// calls with the player's body data; arms written; calls whose pose was not the player's;
/// calls without the arm's bones; and what the last call found ([`twin_note`] reads them).
static OTHERS: [AtomicUsize; MAX_OTHERS] = [const { AtomicUsize::new(0) }; MAX_OTHERS];
static O_CALLS: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
static O_FRAME: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
static O_BODY: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
static O_WROTE: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
static O_OTHER_POSE: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
static O_NO_ARM: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
/// Last call: body bones there (low 16 bits) and of those where the player's are (high 16).
static O_MATCH: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
/// Last call: which of the arms' bones are there (bits 0-5: L upper, fore, hand, R ...), and
/// the furthest of them from the player's (mm, bits 8-31).
static O_ARMS: [AtomicU32; MAX_OTHERS] = [const { AtomicU32::new(0) }; MAX_OTHERS];
/// More other skeletons than [`MAX_OTHERS`]: calls not told apart.
static O_LOST: AtomicU32 = AtomicU32::new(0);
/// The player's body bones (objects' places) as the game posed them at the last call, before
/// this detour wrote; and per hand its own directions (fingers, thumb's side) and whether told.
static MINE_AT: Seq<Kept> = Seq::new(Kept {
    have: 0,
    at: [[0.0; 3]; KEPT],
    axes: [[0.0; 6]; 2],
    axes_ok: [0; 2],
});
/// The bones that follow the game's arms turn with them (1) or are only told in the log (0).
/// Off since 0.9.187: with the clothes' bones told by the skeleton's own table nothing needs it, and
/// for some seconds after each change of clothes (glasses too) it took a shirt's bone for the arm's:
/// skin drawn out from the body to the hand.
static FOLLOW: AtomicU32 = AtomicU32::new(0);
/// What the looks have gathered ([`follow_step`]), and the bones found to follow.
static TRACK: Locked<Track> = Locked::new(Track::NEW);
/// How the flashlight lies in the hand (tool.rs).
static TORCH: Locked<crate::tool::Torch> = Locked::new(crate::tool::Torch::NEW);
static EXTRA: Seq<Extra> = Seq::new(Extra {
    skel: 0,
    bones: 0,
    n: 0,
    direct: 0,
    bone: [0; MAX_EXTRA],
    seg: [0; MAX_EXTRA],
});
/// Bones turned for following an arm at the last call that wrote.
static FOLLOWED: AtomicU32 = AtomicU32::new(0);
/// The detour of the model function, what it does for the player ([`MODEL_FEED`]...), and
/// whether it may be put in at all (the setting `arm_model = off` says no).
static MODEL: Relay = Relay::new(
    MODEL_RVA,
    &MODEL_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRMODL1\0"),
);
static MODEL_MODE: AtomicU32 = AtomicU32::new(MODEL_FEED);
static MODEL_ALLOWED: AtomicU32 = AtomicU32::new(1);
/// The arm bones' turns below their parents as the last pose call left them, for the model.
static FEED: Seq<Feed> = Seq::new(Feed {
    time_us: 0,
    on: [0; 2],
    bone: [[0; 3]; 2],
    q: [[[0.0; 4]; 3]; 2],
});
/// What the model's detour changed in the frame, to put back before the pose function reads it.
static SAVED: Seq<Saved> = Seq::new(Saved::NONE);
/// Model calls for the player; those that wrote the arm into the frame; those that found it
/// there already; those with no fresh arm to write; bones with no value in the frame; values
/// there that are not a turn; calls not run; pose calls that put the game's values back; pose
/// calls from another frame than the one written to; and the first four models seen.
static M_CALLS: AtomicU32 = AtomicU32::new(0);
static M_FED: AtomicU32 = AtomicU32::new(0);
static M_ALREADY: AtomicU32 = AtomicU32::new(0);
static M_STALE: AtomicU32 = AtomicU32::new(0);
static M_NONE: AtomicU32 = AtomicU32::new(0);
static M_ODD: AtomicU32 = AtomicU32::new(0);
static M_SKIPPED: AtomicU32 = AtomicU32::new(0);
static M_RESTORED: AtomicU32 = AtomicU32::new(0);
static M_OTHER_FRAME: AtomicU32 = AtomicU32::new(0);
static M_ITEMS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
/// The detour of the function that sets up the context the game's pose solvers read a frame
/// through ([`SOLVE_RVA`]), whether the arm is fed there (the key Ctrl+Alt+U), and its
/// counts: contexts set up for the player; those fed; turns written; turns there already;
/// bones with no turn in the frame; values that are no turn; no fresh arm; contexts with
/// another map than the pose's; contexts on the frame of the player's last pose call.
static SOLVE: Relay = Relay::new(
    SOLVE_RVA,
    &SOLVE_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRSOLV1\0"),
);
/// The game's pose solver of type 14 (made by the animation networks' nodes; its update is
/// virtual slot 8 at game+0x50f81c0, the work in game+0xfa58c0) runs on frames of its own and
/// gives the arms back to the pose function as the game wants them: while it runs for the
/// player the sleeves and the necklace follow the game's arms (0.9.39 to 0.9.45: "other
/// layers"). Keeping it from being made (0.9.46) closed the game. The game's own switch is
/// used instead: the update only zeroes the solver's weights while bit 14 of the block flags
/// (+[`g::RAGDOLL_BLOCK_FLAGS`]) of the object the solver keeps at [`SOLVER_FLAGS_AT`] is set.
/// Set from the hook calls on the ped's component (0.9.47) the bit did not last: the game
/// cleared it every frame before the solver looked. So it is set where the solver is about to
/// look (0.9.48): the game's job that updates a solver (game+0x478f8b0) sets a context up on
/// the solver's first frame and calls the update next, on the same thread; the context's
/// detour finds the job's solver on the stack ([`JOB_SOLVER_UP`] above the job's return
/// address, [`JOB_STAGE_RVA`]) and, when it is the player's of type 14 and this mod posed the
/// arms in the last [`BLOCK_ARMS_US`], sets the bit on the solver's own object.
/// `arm_game_solver` leaves the game's solver alone. A bit set here and still there when the
/// arms stop is cleared from the hook calls.
const BLOCK_SOLVER: u32 = 14;
/// How long after this mod last posed the arms the solver is still blocked.
const BLOCK_ARMS_US: u64 = 2_000_000;
/// Where the job that updates a solver goes on after setting its context up.
const JOB_STAGE_RVA: usize = 0x0478_F984;
/// From the stack slot of that return address up to the job's local that holds the solver
/// (`[rsp + 0x38]` in the job, whose `rsp` is 8 above the slot).
const JOB_SOLVER_UP: usize = 0x40;
/// In a solver: the object whose block flags it tests, and its type (`u16`).
const SOLVER_FLAGS_AT: usize = 0x40;
const SOLVER_TYPE_AT: usize = 0x48;
static BLOCK_ALLOW: AtomicU32 = AtomicU32::new(0);
/// The object whose bit this mod set last (0: none).
static BLOCK_COMP: AtomicUsize = AtomicUsize::new(0);
/// The player's component as the hook calls last found it (0: not yet).
static BLOCK_SEEN_COMP: AtomicUsize = AtomicUsize::new(0);
/// The solver and its object last checked at the job (not checked again while the same).
static JOB_SOLVER: AtomicUsize = AtomicUsize::new(0);
static JOB_OBJECT: AtomicUsize = AtomicUsize::new(0);
static BLOCK_SEEN: AtomicU32 = AtomicU32::new(0);
static BLOCK_SET: AtomicU32 = AtomicU32::new(0);
static BLOCK_SAME: AtomicU32 = AtomicU32::new(0);
static BLOCK_OTHER: AtomicU32 = AtomicU32::new(0);
static BLOCK_CLEARED: AtomicU32 = AtomicU32::new(0);
static BLOCK_ODD: AtomicU32 = AtomicU32::new(0);
static BLOCK_KINDS: AtomicU32 = AtomicU32::new(0);
static BLOCK_FLAGS: AtomicU32 = AtomicU32::new(0);
/// 0.9.86: solver types blocked as well as 14 (a bit per type), the bits this mod set on the
/// object, and how often one of the extra bits was set. Type 3 (vtable game+0x6721410) asks
/// bit 3 in its "is active" method (slot 10, game+0x214c1f0), which the job calls before each
/// of the solver's steps (game+0x478faad): while it is set none of its steps runs.
static BLOCK_EXTRA: AtomicU32 = AtomicU32::new(1 << 3);
static BLOCK_BITS: AtomicU32 = AtomicU32::new(0);
static BLOCK_EXTRA_SET: AtomicU32 = AtomicU32::new(0);
/// The game's idle gestures and idle variations of the player (fidgets, arms up, hand to the
/// face...) drive the arms through the game's own pose layers, so the sleeves and the necklace
/// follow the game's arms while one plays (bloqueo1/2: sleeves torn only then). The game has
/// switches for them: the ped's blackboard attributes `BlockFidgets` and `BlockIdleVariation`
/// (bool; the game sets them itself, e.g. `BlockFidgets` for 3 s at game+0x11151fc, and its
/// animation graphs read them). While this mod poses the arms (and [`BLOCK_ARMS_US`] after) both
/// are set to true on the player's blackboard every hook call, kept (flags 0x8000, as the game
/// does at game+0xe36129), and removed once the arms stop; `arm_game_idles` leaves them alone.
const BB_SET_RVA: u32 = 0x0026_4AC0;
const BB_SET_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x68,
];
const BB_REMOVE_RVA: u32 = 0x0021_91E0;
const BB_REMOVE_CODE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28,
];
/// The ped's component of kind 12 by entity id; its blackboard is at [`BB_IN_K12`].
const K12_RVA: u32 = 0x04E6_EA40;
const K12_CODE: [u8; 12] = [
    0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00,
];
const BB_IN_K12: usize = 0x40;
/// joaat("blockfidgets"), joaat("blockidlevariation").
const IDLE_BLOCKS: [u32; 2] = [0xC166_3F52, 0x74E8_792A];
/// The attribute stays until removed.
const BB_KEEP: u16 = 0x8000;
static IDLE_ALLOW: AtomicU32 = AtomicU32::new(0);
/// 0 not looked at yet, 1 the three functions are as expected, 2 they are not (nothing done).
static IDLE_CODE: AtomicU32 = AtomicU32::new(0);
/// The blackboard the attributes were set on here (0: none).
static IDLE_BB: AtomicUsize = AtomicUsize::new(0);
static IDLE_SET: AtomicU32 = AtomicU32::new(0);
static IDLE_REMOVED: AtomicU32 = AtomicU32::new(0);
static IDLE_NO_BB: AtomicU32 = AtomicU32::new(0);
/// The signature of the lighter body last told in the log (0: the body is whole), and how many
/// times a lighter body was met.
static LIGHT: AtomicUsize = AtomicUsize::new(0);
static LIGHT_N: AtomicU32 = AtomicU32::new(0);

/// How long an arm takes to go over from the game's to this mod's and back (us; 0.9.51). Cloth
/// (the sleeves, the necklace's chain) cannot follow an arm that jumps in one frame: it tore when
/// the arms started (luz1-01).
const FADE_US: u64 = 500_000;
/// A pause in the arms' updates longer than this (us) starts the arm again from the game's.
const FADE_GAP_US: u64 = 300_000;
/// Per arm: how far over to this mod's it is (0 to 1, f32 bits), and when that was worked out.
static FADE_W: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static FADE_AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Per arm: the last goal of the wrist (f32 bits, the ped's axes) and the hand's last fingers and
/// thumb's side (f32 bits), so that an arm let go goes back to the game's by degrees.
static FADE_GOAL: [[AtomicU32; 3]; 2] = [
    [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
    [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
];
static FADE_GOAL_OK: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static FADE_TURN: [[AtomicU32; 6]; 2] = [
    [
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
    ],
    [
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
    ],
];
static FADE_TURN_OK: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// For the log: arms that came in from the game's, and arms that went back to it, by degrees.
static FADE_INS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static FADE_OUTS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// Eased: slow at both ends.
fn ease(x: f32) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    x * x * (3.0 - 2.0 * x)
}

/// The next step of an arm's way over (`on`: this mod has a goal for it now), at `now` (us);
/// `was`, `at`: the way over and its time as kept. Gives the new way over (0 to 1, not eased).
fn fade_next(was: f32, at: u64, on: bool, now: u64) -> f32 {
    let fresh = at == 0 || now < at || now - at > FADE_GAP_US;
    let was = if fresh || !was.is_finite() {
        0.0
    } else {
        was.clamp(0.0, 1.0)
    };
    let dt = if fresh { 0 } else { now - at };
    let step = dt as f32 / FADE_US as f32;
    if on {
        (was + step).min(1.0)
    } else {
        (was - step).max(0.0)
    }
}

/// The arm `k`'s way over to this mod's at `now` (eased), stepped once per moment (the player's
/// skeleton only; the twins read [`fade_of`]).
fn fade_step(k: usize, on: bool, now: u64) -> f32 {
    let at = FADE_AT[k].swap(now, Ordering::Relaxed);
    let was = f32::from_bits(FADE_W[k].load(Ordering::Relaxed));
    let w = if at == now {
        was
    } else {
        let w = fade_next(was, at, on, now);
        let before = if at == 0 || now < at || now - at > FADE_GAP_US {
            0.0
        } else {
            was
        };
        if on && before == 0.0 && w > 0.0 {
            FADE_INS[k].fetch_add(1, Ordering::Relaxed);
        }
        if !on && before > 0.0 && w == 0.0 {
            FADE_OUTS[k].fetch_add(1, Ordering::Relaxed);
        }
        FADE_W[k].store(w.to_bits(), Ordering::Relaxed);
        w
    };
    ease(w)
}

/// The arm `k`'s way over as the player's last step left it (eased; 0 once it is old).
fn fade_of(k: usize, now: u64) -> f32 {
    let at = FADE_AT[k].load(Ordering::Relaxed);
    if at == 0 || now.saturating_sub(at) > FADE_GAP_US {
        return 0.0;
    }
    ease(f32::from_bits(FADE_W[k].load(Ordering::Relaxed)))
}

/// The arm `k`'s goal: the one given now (kept for later), or the last one while it goes back.
fn fade_goal(k: usize, now: Option<Vec3>) -> Option<Vec3> {
    let g = &FADE_GOAL[k];
    match now {
        Some(v) => {
            for (slot, x) in g.iter().zip([v.x, v.y, v.z]) {
                slot.store(x.to_bits(), Ordering::Relaxed);
            }
            FADE_GOAL_OK[k].store(1, Ordering::Relaxed);
            Some(v)
        }
        None => (FADE_GOAL_OK[k].load(Ordering::Relaxed) != 0).then(|| {
            let x = |i: usize| f32::from_bits(g[i].load(Ordering::Relaxed));
            Vec3::new(x(0), x(1), x(2))
        }),
    }
}

/// The hand `k`'s fingers and thumb's side: as given now (kept), or the last while it goes back.
fn fade_turn(k: usize, live: bool, now: Option<(Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
    let g = &FADE_TURN[k];
    if live {
        match now {
            Some((a, b)) => {
                for (slot, x) in g.iter().zip([a.x, a.y, a.z, b.x, b.y, b.z]) {
                    slot.store(x.to_bits(), Ordering::Relaxed);
                }
                FADE_TURN_OK[k].store(1, Ordering::Relaxed);
            }
            None => FADE_TURN_OK[k].store(0, Ordering::Relaxed),
        }
        return now;
    }
    (FADE_TURN_OK[k].load(Ordering::Relaxed) != 0).then(|| {
        let x = |i: usize| f32::from_bits(g[i].load(Ordering::Relaxed));
        (Vec3::new(x(0), x(1), x(2)), Vec3::new(x(3), x(4), x(5)))
    })
}

/// Part `f` of a bend: the upper arm's turn in part, the elbow where that puts it (`e`: the
/// elbow as the game has it), then the forearm's turn in part. All of it at 1, none at 0.
pub fn fade_bend(b: &Bend, s: Vec3, e: Vec3, f: f32) -> Bend {
    if f >= 1.0 {
        return *b;
    }
    let upper = part(b.upper, f);
    Bend {
        upper,
        elbow: s + rotate(upper, e - s),
        fore: part(b.fore, f),
        wrist: b.wrist,
        reached: b.reached,
    }
}

fn fade_forget() {
    for k in 0..2 {
        FADE_AT[k].store(0, Ordering::Relaxed);
        FADE_W[k].store(0, Ordering::Relaxed);
        FADE_GOAL_OK[k].store(0, Ordering::Relaxed);
        FADE_TURN_OK[k].store(0, Ordering::Relaxed);
    }
}
static EARLY: AtomicU32 = AtomicU32::new(0);
static E_CALLS: AtomicU32 = AtomicU32::new(0);
static E_FED: AtomicU32 = AtomicU32::new(0);
static E_WROTE: AtomicU32 = AtomicU32::new(0);
static E_ALREADY: AtomicU32 = AtomicU32::new(0);
static E_NONE: AtomicU32 = AtomicU32::new(0);
static E_ODD: AtomicU32 = AtomicU32::new(0);
static E_STALE: AtomicU32 = AtomicU32::new(0);
static E_OTHER_MAP: AtomicU32 = AtomicU32::new(0);
static E_POSE_FRAME: AtomicU32 = AtomicU32::new(0);
/// The elbows' hinges ([`HINGE`]; what is kept per skeleton for them), and
/// whether the arms are bent by them (`arm_hinge`): how often they were, and how often not.
static HINGES: Seq<Hinges> = Seq::new(Hinges::NONE);
static HINGE_ON: AtomicU32 = AtomicU32::new(1);
static HINGE_USED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static HINGE_NOT: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// How often the game's own clearly bent elbow turned the way of the hinge in use, and how
/// often the other way (0.9.43: the check that the hinge's sign is the animation's).
static HINGE_FOR: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static HINGE_AGAINST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// The game's own arm against each hinge it could have ([`FIT_HINGES`]), while the early feed
/// is off and its elbow is clearly bent (0.9.44): how many looks per arm, and per hinge the
/// sum of how far its upper arm and its forearm are from the hinged ones (tenths of a degree).
static FIT_N: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static FIT_SUM: [[[AtomicU32; 2]; 4]; 2] =
    [const { [const { [const { AtomicU32::new(0) }; 2] }; 4] }; 2];
/// At those looks, the axis of the forearm's turn below the upper arm: the bone's own axis
/// next to it (+x, -x, +y, -y, +z, -z) or between two of them.
static FIT_AXIS: [[AtomicU32; 7]; 2] = [const { [const { AtomicU32::new(0) }; 7] }; 2];
const FIT_HINGES: [([f32; 3], &str); 4] = [
    ([0.0, 1.0, 0.0], "+y"),
    ([0.0, -1.0, 0.0], "-y"),
    ([0.0, 0.0, 1.0], "+z"),
    ([0.0, 0.0, -1.0], "-z"),
];
/// Where the driver of the game's pose solvers goes on after it made the context its limb
/// solvers read: what that context's frame holds is the game's own animation, every frame.
const ANIMATED_STAGE_RVA: usize = 0x048A_AE2E;
/// Turns written into frames laid out by another map than the pose's (0.9.39: the game's
/// other animation layers), and such contexts since the gap's last line in the log.
static E_LAYER_WROTE: AtomicU32 = AtomicU32::new(0);
/// The values that are no turn ([`E_ODD`]), by kind (0.9.41): not at a place a turn can be;
/// squared length under 0.5; up to 0.9; from 1.1 to 2; more, or not a number. And by bone:
/// upper arm, forearm, hand.
static E_ODD_KIND: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static E_ODD_BONE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static LAYERS_NOW: AtomicU32 = AtomicU32::new(0);
/// The early feed's kinds ([`EARLY`]): off; only frames laid out as the pose function's; every
/// frame of the player's skeleton (the other animation layers too).
pub const EARLY_OFF: u32 = 0;
pub const EARLY_MAIN: u32 = 1;
pub const EARLY_ALL: u32 = 2;
/// The other ways into the context's set-up than the constructor: the function that jumps to
/// it at its end (its callers are the stages), and the set-up itself called directly.
const SETUP_VIA_RVA: usize = 0x04F6_2AD0;
/// The early feed wanted once the arms are posed here (the settings `arm_early` and
/// `arm_early_layers`): one of the kinds.
static EARLY_WANTED: AtomicU32 = AtomicU32::new(EARLY_ALL);
/// Which of the game's stages set the player's contexts up while the early feed is on
/// (0.9.38): per stage (the place in the game its call returns to, as an offset in the game;
/// 1 = not seen on the stack), the contexts, those fed, the turns written and there already,
/// and the sum of their order among the contexts since the player's last pose call.
const STAGES: usize = 16;
static STAGE_AT: [AtomicUsize; STAGES] = [const { AtomicUsize::new(0) }; STAGES];
static STAGE_N: [[AtomicU32; 5]; STAGES] = [const { [const { AtomicU32::new(0) }; 5] }; STAGES];
static STAGE_LOST: AtomicU32 = AtomicU32::new(0);
/// The player's contexts since the player's last pose call.
static SINCE_POSE: AtomicU32 = AtomicU32::new(0);
/// Where the game's context constructor (0x516d800) goes on after its call of the set-up, and
/// how far above that return address its own caller's is (shadow space 0x20, one saved
/// register, 0x20 of locals: `push rsi; sub rsp, 0x20; call`).
const CTOR_BACK_RVA: usize = 0x0516_D82C;
const CTOR_CALLER_UP: usize = 0x30;
/// The detour of the function that says where a shot goes, whether the player's shots are
/// taken from the gun in the hand (the setting `hand_aim`, and its key), and the player's ped.
static VECTOR: Relay = Relay::new(
    VECTOR_RVA,
    &VECTOR_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRAIMV1\0"),
);
static HAND_AIM: AtomicU32 = AtomicU32::new(1);
static RECORD: Relay = Relay::new(
    RECORD_RVA,
    &RECORD_CODE,
    Moved::AsIs,
    u64::from_le_bytes(*b"VRMUZL1\0"),
);
static RECORD_MODE: AtomicU32 = AtomicU32::new(RECORD_FAKE);
/// Records written by the player's hands, and those made as the game wants them.
static R_NEAR: AtomicU32 = AtomicU32::new(0);
static R_FAKED: AtomicU32 = AtomicU32::new(0);
/// (0.9.206) Records of a gun whose barrels hung open, lifted back.
pub static R_LIFTED: AtomicU32 = AtomicU32::new(0);
/// Shots given the gun's real line (kept before the record was changed).
static V_REAL: AtomicU32 = AtomicU32::new(0);
static R_STATS: Seq<RecStats> = Seq::new(RecStats::NONE);
static REAL: Seq<Real> = Seq::new(Real {
    time_us: 0,
    start: [0.0; 3],
    dir: [0.0; 3],
    entity: 0,
    off: [0.0; 3],
    fwd: [0.0; 3],
});
static PLAYER: AtomicUsize = AtomicUsize::new(0);
/// Shots asked for: all; the player's; those taken from the gun; those that had the flag
/// already; those with the right arm not posed here; those the game gave no line for. Then the
/// last line (start and end, bits) and how far up the steepest one pointed (thousandths).
static V_CALLS: AtomicU32 = AtomicU32::new(0);
static V_MINE: AtomicU32 = AtomicU32::new(0);
static V_GUN: AtomicU32 = AtomicU32::new(0);
static V_ALREADY: AtomicU32 = AtomicU32::new(0);
static V_NO_ARM: AtomicU32 = AtomicU32::new(0);
static V_FAILED: AtomicU32 = AtomicU32::new(0);
static V_LAST: [AtomicU32; 6] = [const { AtomicU32::new(0) }; 6];
static V_UP: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Shots whose line went from the game's hand to the hand posed here ([`hand_move`]).
/// Whether a shot's line is moved from the game's hand to the hand posed here (`hand_move`).
static HAND_MOVE: AtomicU32 = AtomicU32::new(0);
static V_MOVED: AtomicU32 = AtomicU32::new(0);
/// Shots left as the game gave them: its own hand was not near the line's start.
static V_FAR: AtomicU32 = AtomicU32::new(0);
/// Shots left as the game gave them: no fresh hands, or the ped's axes made no sense.
static V_NO_HANDS: AtomicU32 = AtomicU32::new(0);
/// The right hand at the last pose call that wrote it: see [`Hands`].
static HANDS: Seq<Hands> = Seq::new(Hands {
    time_us: 0,
    game: [0.0; 7],
    mine: [0.0; 7],
});
/// The last shot of the player's that was taken from the gun: see [`Shot`].
static SHOT_SERIAL: AtomicU32 = AtomicU32::new(0);
/// The last shot the log was told about ([`shot_line`]).
static SHOT_TOLD: AtomicU32 = AtomicU32::new(0);
static SHOT: Seq<Shot> = Seq::new(Shot::NONE);
/// What the first call that wrote saw (for the log): see [`Seen`].
static SEEN: Seq<Seen> = Seq::new(Seen {
    have: 0,
    bones: 0,
    root: [0.0; 7],
    head: [0.0; 3],
    arm: [[0.0; 9]; 2],
    goal: [[0.0; 3]; 2],
    hand_q: [[0.0; 4]; 2],
    axes: [[0.0; 6]; 2],
});

/// See [`FEED`]: per arm (left, right) whether it was written, its upper arm, forearm and hand
/// bones and their turns below their parents.
#[derive(Clone, Copy)]
struct Feed {
    time_us: u64,
    on: [u32; 2],
    bone: [[u16; 3]; 2],
    q: [[[f32; 4]; 3]; 2],
}

/// See [`HANDS`]: the right hand among the body's bones (turn xyzw, then place) as the game
/// posed it and as it was written here, at one pose call (0.9.204: with the player's own values on
/// the gun, the hand that would hold it so without them, [`hand_unadjusted`]).
#[derive(Clone, Copy)]
struct Hands {
    time_us: u64,
    game: [f32; 7],
    mine: [f32; 7],
}

/// See [`R_STATS`]: where the player's gun's record starts and points (x, y, z each), lowest
/// and highest seen, in the game's hand's axes, in the axes of the hand posed here, and among
/// the ped's bones.
#[derive(Clone, Copy)]
struct RecStats {
    n: u32,
    lo: [[f32; 6]; 3],
    hi: [[f32; 6]; 3],
}

impl RecStats {
    const NONE: RecStats = RecStats {
        n: 0,
        lo: [[0.0; 6]; 3],
        hi: [[0.0; 6]; 3],
    };
}

/// See [`REAL`]: the player's gun's line in the world as the game last kept it.
#[derive(Clone, Copy)]
struct Real {
    time_us: u64,
    start: [f32; 3],
    dir: [f32; 3],
    /// The weapon's entity (0 if its axes could not be read), and the line's start and direction
    /// in that entity's own axes (0.9.16: what hangs from the gun rides them every frame).
    entity: usize,
    off: [f32; 3],
    fwd: [f32; 3],
}

/// The player's gun's real line, for what is drawn along it: see [`gun_line`].
#[derive(Clone, Copy, Debug)]
pub struct GunLine {
    /// The weapon's entity.
    pub entity: usize,
    /// Where the line starts (the muzzle) and points, in the world.
    pub start: Vec3,
    pub dir: Vec3,
    /// The same in the weapon entity's own axes.
    pub off: Vec3,
    pub fwd: Vec3,
}

/// The line of the gun in the player's hand as the game last kept it (not older than a tenth of
/// a second), or `None`: no gun in the hands posed here, or its entity's axes were not readable.
pub fn gun_line() -> Option<GunLine> {
    let r = REAL.read().filter(|r| {
        r.time_us != 0
            && r.entity != 0
            && viper_rt::sys::now_us().saturating_sub(r.time_us) < FEED_FRESH_US
    })?;
    let v = |a: [f32; 3]| Vec3::new(a[0], a[1], a[2]);
    Some(GunLine {
        entity: r.entity,
        start: v(r.start),
        dir: v(r.dir),
        off: v(r.off),
        fwd: v(r.fwd),
    })
}

/// See [`SHOT`]: the line the game gave (start, end, in the world), whether it was moved to
/// the hand posed here, how far the game's own hand was from its start, and the line in that
/// hand's axes (where it starts, where it points).
#[derive(Clone, Copy)]
struct Shot {
    /// Which shot (counted from 1 since the mod was loaded; 0: none).
    have: u32,
    moved: u32,
    game: [f32; 6],
    /// The line as it went back to the game.
    out: [f32; 6],
    hand_m: f32,
    muzzle: [f32; 3],
    along: [f32; 3],
    /// Microseconds into the test hands' 8 s when the line was asked for.
    cycle_us: u32,
    /// The game's line among the ped's bones: its start and where it points.
    body: [f32; 6],
    /// Where the game's hand and the hand posed here are among the ped's bones.
    hands: [f32; 6],
    /// The game's line in the axes of the hand posed here: its start and where it points.
    mine: [f32; 6],
}

impl Shot {
    const NONE: Shot = Shot {
        have: 0,
        moved: 0,
        game: [0.0; 6],
        out: [0.0; 6],
        hand_m: 0.0,
        muzzle: [0.0; 3],
        along: [0.0; 3],
        cycle_us: 0,
        body: [0.0; 6],
        hands: [0.0; 6],
        mine: [0.0; 6],
    };
}

/// See [`SAVED`]: the frame written to (0: none), and per value its place, what the game had
/// there and what was written (bits).
#[derive(Clone, Copy)]
struct Saved {
    frame: usize,
    n: u32,
    place: [usize; 6],
    orig: [[u32; 4]; 6],
    wrote: [[u32; 4]; 6],
}

impl Saved {
    const NONE: Saved = Saved {
        frame: 0,
        n: 0,
        place: [0; 6],
        orig: [[0; 4]; 6],
        wrote: [[0; 4]; 6],
    };
}

/// See [`MINE_AT`]. `have`: how many bones' places are kept.
#[derive(Clone, Copy)]
struct Kept {
    have: u32,
    at: [[f32; 3]; KEPT],
    axes: [[f32; 6]; 2],
    axes_ok: [u32; 2],
}

/// The skeleton as the first writing call found it, before writing.
#[derive(Clone, Copy)]
struct Seen {
    have: u32,
    bones: u32,
    /// The root entry between locals and objects (quaternion, position).
    root: [f32; 7],
    head: [f32; 3],
    /// Per arm: shoulder, elbow, wrist (objects).
    arm: [[f32; 9]; 2],
    goal: [[f32; 3]; 2],
    hand_q: [[f32; 4]; 2],
    /// Per hand: the hand bone's own directions, along the fingers and to the thumb's side.
    axes: [[f32; 6]; 2],
}

type PoseFn = unsafe extern "system" fn(usize, usize, usize, usize);
type ModelFn = unsafe extern "system" fn(usize, usize, usize, usize, usize, f32) -> usize;
type RecordFn = unsafe extern "system" fn(usize) -> usize;
type VectorFn = unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize) -> usize;

/// An export of kernel32 (or kernelbase) by name, for the other modules.
pub fn kernel_proc(name: &str) -> Option<*const c_void> {
    proc(name)
}

fn proc(name: &str) -> Option<*const c_void> {
    // SAFETY: resolving an export by name.
    unsafe {
        viper::host::resolve_proc("kernel32.dll", name)
            .or_else(|| viper::host::resolve_proc("kernelbase.dll", name))
    }
}

fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn unit(v: Vec3) -> Option<Vec3> {
    let n = v.length();
    (n.is_finite() && n > 1.0e-5).then(|| v * (1.0 / n))
}

/// The shortest turn that takes the direction `a` to the direction `b` (both unit).
fn arc(a: Vec3, b: Vec3) -> [f32; 4] {
    let d = a.dot(b);
    if d < -0.9999 {
        // Opposite: half a turn around any axis across `a`.
        let other = if a.x.abs() < 0.9 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let axis = unit(cross(a, other)).unwrap_or(Vec3::new(0.0, 0.0, 1.0));
        return [axis.x, axis.y, axis.z, 0.0];
    }
    let c = cross(a, b);
    let q = [c.x, c.y, c.z, 1.0 + d];
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    q.map(|v| v / n)
}

/// A hand bone's own directions, from its fingers' knuckles (`points`: for each of the five
/// fingers the second bone of its chain, in the hand bone's axes): along the fingers, and across
/// them to the thumb's side (unit, at right angles). The thumb is `thumb` when the skeleton
/// tells (its chain is the short one); else the finger that points away from the other four.
/// `None`: not five fingers, or no telling.
pub fn hand_axes(points: &[Vec3], thumb: Option<usize>) -> Option<(Vec3, Vec3)> {
    if points.len() != 5 {
        return None;
    }
    let mut dirs = [Vec3::new(0.0, 0.0, 0.0); 5];
    for (d, r) in dirs.iter_mut().zip(points) {
        *d = unit(*r)?;
    }
    let thumb = match thumb.filter(|t| *t < 5) {
        Some(t) => t,
        None => {
            // Without the thumb the other four point most alike.
            let spread = |k: usize| -> Option<f32> {
                let sum = (0..5)
                    .filter(|i| *i != k)
                    .fold(Vec3::new(0.0, 0.0, 0.0), |a, i| a + dirs[i]);
                let mean = unit(sum)?;
                Some(
                    (0..5)
                        .filter(|i| *i != k)
                        .map(|i| 1.0 - dirs[i].dot(mean))
                        .sum(),
                )
            };
            let mut thumb = 0;
            let mut least = spread(0)?;
            for k in 1..5 {
                let s = spread(k)?;
                if s < least {
                    (thumb, least) = (k, s);
                }
            }
            thumb
        }
    };
    let four = |i: &usize| *i != thumb;
    let mean = (0..5)
        .filter(four)
        .fold(Vec3::new(0.0, 0.0, 0.0), |a, i| a + points[i])
        * 0.25;
    let along = unit(mean)?;
    // Across the fingers: between the two knuckles furthest apart (index and little finger).
    let across = |v: Vec3| v - along * v.dot(along);
    let (mut wide, mut span) = (Vec3::new(0.0, 0.0, 0.0), 0.0);
    for i in (0..5).filter(four) {
        for j in (i + 1..5).filter(four) {
            let v = across(points[i] - points[j]);
            if v.length() > span {
                (wide, span) = (v, v.length());
            }
        }
    }
    let wide = unit(wide)?;
    let side = wide.dot(across(points[thumb] - mean));
    if !side.is_finite() || side == 0.0 {
        return None;
    }
    Some((along, if side > 0.0 { wide } else { wide * -1.0 }))
}

/// Part `f` (0 to 1) of the turn `q`.
fn part(q: [f32; 4], f: f32) -> [f32; 4] {
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let f = if f.is_finite() {
        f.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let r = [q[0] * f, q[1] * f, q[2] * f, 1.0 - f + q[3] * f];
    let n = libm::sqrtf(r.iter().map(|v| v * v).sum::<f32>());
    if n.is_finite() && n > 1.0e-6 {
        r.map(|v| v / n)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// The turn that takes the direction `a` to `c` and, around it, the direction `b` to `d` (as
/// near as it goes: `b` and `d` count without their parts along `a` and `c`).
pub fn frame_turn(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Option<[f32; 4]> {
    let (a, c) = (unit(a)?, unit(c)?);
    let first = arc(a, c);
    let b1 = unit(rotate(first, b - a * b.dot(a)))?;
    let d1 = unit(d - c * d.dot(c))?;
    // Both across `c`: the second turn is around `c`.
    let second = if b1.dot(d1) < -0.9999 {
        [c.x, c.y, c.z, 0.0]
    } else {
        arc(b1, d1)
    };
    let q = qmul(second, first);
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    (n.is_finite() && n > 0.5).then(|| q.map(|v| v / n))
}

/// What is kept of one skeleton for its elbows' hinges: per arm, the bones' own direction along
/// the upper arm and along the forearm as last seen.
#[derive(Clone, Copy)]
struct Hinges {
    skel: usize,
    along: [[[f32; 3]; 2]; 2],
    seen: [u32; 2],
}

impl Hinges {
    const NONE: Self = Self {
        skel: 0,
        along: [[[0.0; 3]; 2]; 2],
        seen: [0; 2],
    };
}

/// The elbows' hinges, in the bones' own axes, left and right: the axis the forearm turns round
/// below the upper arm, the way that bends the elbow (the bones lie along their x). Measured
/// against the game's own arm with the early feed off (0.9.44, [`hinge_fit`]): over 2200 pose
/// calls an arm the upper arm and forearm are 0 and 2 degrees from the ones +z gives, 90 from
/// +y and -y, 180 from -z. Not learnt from the frame any more (0.9.40 to 0.9.44): under the
/// feed the forearm's turn there is not the game's own, and the hinge it gave changed from
/// test to test.
const HINGE: [[f32; 3]; 2] = [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];

/// Counts, for arm `k`, whether `q` (the forearm's turn below the upper arm in the frame of the
/// stage at [`ANIMATED_STAGE_RVA`], when the elbow is bent 15 to 150 degrees and the turn is
/// across the bone) goes the hinge's way or the other way.
fn hinge_sample(k: usize, skel: usize, q: [f32; 4]) {
    let Some(h) = HINGES.read().filter(|h| h.skel == skel && h.seen[k] != 0) else {
        return;
    };
    let along = Vec3::new(h.along[k][0][0], h.along[k][0][1], h.along[k][0][2]);
    let Some(axis) = turn_axis(q, 0.26, 2.6).filter(|a| a.dot(along).abs() < 0.25) else {
        return;
    };
    let way = axis.dot(Vec3::new(HINGE[k][0], HINGE[k][1], HINGE[k][2]));
    if way > 0.7 {
        HINGE_FOR[k].fetch_add(1, Ordering::Relaxed);
    } else if way < -0.7 {
        HINGE_AGAINST[k].fetch_add(1, Ordering::Relaxed);
    }
}

/// The bone's own axis (x, y or z, either way) next to `a` (a unit direction), if `a` is
/// within 42 degrees of one.
fn own_axis(a: Vec3) -> Option<Vec3> {
    let parts = [a.x, a.y, a.z];
    let i = (0..3).fold(0, |m, i| {
        if parts[i].abs() > parts[m].abs() {
            i
        } else {
            m
        }
    });
    if parts[i].abs() < 0.743 {
        return None;
    }
    let mut out = [0.0f32; 3];
    out[i] = parts[i].signum();
    Some(Vec3::new(out[0], out[1], out[2]))
}

/// The axis of the turn `q`, the way the turn goes round it, if its angle is between `least`
/// and `most` (radians).
fn turn_axis(q: [f32; 4], least: f32, most: f32) -> Option<Vec3> {
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    let v = Vec3::new(q[0], q[1], q[2]);
    let sin = v.length();
    let angle = 2.0 * libm::atan2f(sin, q[3]);
    if !angle.is_finite() || !(least..most).contains(&angle) {
        return None;
    }
    unit(v)
}

/// Arm `k`'s hinge for skeleton `skel`, and the bones' own directions kept with it (for the
/// player's other skeletons). `None` until those directions are known.
fn hinge_of(k: usize, skel: usize) -> Option<(Vec3, Vec3, Vec3)> {
    let v = |a: [f32; 3]| Vec3::new(a[0], a[1], a[2]);
    HINGES
        .read()
        .filter(|h| h.skel == skel && h.seen[k] != 0)
        .map(|h| (v(HINGE[k]), v(h.along[k][0]), v(h.along[k][1])))
}

/// Keeps the bones' own directions along arm `k` for its hinge.
fn hinge_along(k: usize, skel: usize, upper: Vec3, fore: Vec3) {
    let mut h = HINGES.read().filter(|h| h.skel == skel).unwrap_or(Hinges {
        skel,
        ..Hinges::NONE
    });
    let now = [[upper.x, upper.y, upper.z], [fore.x, fore.y, fore.z]];
    if h.seen[k] == 0 || h.along[k] != now {
        h.along[k] = now;
        h.seen[k] = 1;
        HINGES.write(h);
    }
}

/// `bend` with the two bones' turns worked out from nothing but where the elbow and the wrist
/// end up (0.9.40), not as the shortest turns from where the bones are: the upper arm's and
/// the forearm's own directions (`along`, in each bone's axes) go along the arm, and the
/// elbow's hinge (`hinge`, in the bones' axes) stands across the arm's plane, the way that
/// bends the elbow as the game's animation does. So the arm is the same whatever pose it
/// starts from (the game's animation, or this arm fed back into it), and the forearm only
/// ever turns around the hinge. `upper_q` and `fore_q`: the two bones' turns as they are, in
/// the space of `s`. `None` if the arm is too straight to tell its plane, or the hinge is not
/// across the bones.
pub fn hinge_bend(
    bend: &Bend,
    s: Vec3,
    upper_q: [f32; 4],
    fore_q: [f32; 4],
    along: [Vec3; 2],
    hinge: Vec3,
) -> Option<Bend> {
    let (au, af, h) = (unit(along[0])?, unit(along[1])?, unit(hinge)?);
    if au.dot(h).abs() > 0.3 || af.dot(h).abs() > 0.3 {
        return None;
    }
    let (u, f) = (unit(bend.elbow - s)?, unit(bend.wrist - bend.elbow)?);
    let across = cross(u, f);
    if across.length() < 0.02 {
        return None;
    }
    let n = unit(across)?;
    let (new_upper, new_fore) = (frame_turn(au, h, u, n)?, frame_turn(af, h, f, n)?);
    // The forearm below the upper arm: a turn round the hinge, the way that bends the elbow.
    let below = qmul(conj(new_upper), new_fore);
    if turn_axis(below, 0.0, 3.2).is_some_and(|a| a.dot(h) < 0.9) {
        return None;
    }
    let upper = unit_q(qmul(new_upper, conj(upper_q)))?;
    let fore = unit_q(qmul(new_fore, conj(qmul(upper, fore_q))))?;
    Some(Bend {
        upper,
        fore,
        ..*bend
    })
}

/// `q` as a turn (length one).
fn unit_q(q: [f32; 4]) -> Option<[f32; 4]> {
    let n = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
    (n.is_finite() && n > 0.5).then(|| q.map(|v| v / n))
}

/// The arms are bent by their hinges ([`hinge_bend`]; the setting `arm_hinge`), or by the
/// shortest turns from the pose they are in.
pub fn set_hinge(on: bool) {
    HINGE_ON.store(u32::from(on), Ordering::Relaxed);
}

/// How far an arm as it is (shoulder `s`, elbow `e`, wrist `w`, the upper arm's and the
/// forearm's turns) is from the one [`hinge_bend`] makes for the same elbow and wrist with
/// `hinge`: the degrees between the two upper arms and between the two forearms. `None` when
/// the elbow is bent less than 15 degrees (the arm's plane is not clear then).
pub fn hinge_fit(
    arm: [Vec3; 3],
    upper_q: [f32; 4],
    fore_q: [f32; 4],
    along: [Vec3; 2],
    hinge: Vec3,
) -> Option<[f32; 2]> {
    let (au, af, h) = (unit(along[0])?, unit(along[1])?, unit(hinge)?);
    let (u, f) = (unit(arm[1] - arm[0])?, unit(arm[2] - arm[1])?);
    let across = cross(u, f);
    if across.length() < 0.26 {
        return None;
    }
    let n = unit(across)?;
    let off = |a: [f32; 4], b: [f32; 4]| {
        let d = qmul(a, conj(b));
        let sin = Vec3::new(d[0], d[1], d[2]).length();
        (2.0 * libm::atan2f(sin, d[3].abs())).to_degrees()
    };
    Some([
        off(frame_turn(au, h, u, n)?, upper_q),
        off(frame_turn(af, h, f, n)?, fore_q),
    ])
}

/// Counts one look at the game's own arm `k` for [`FIT_SUM`] and [`FIT_AXIS`].
fn fit_seen(
    k: usize,
    arm: [Vec3; 3],
    upper_q: [f32; 4],
    fore_q: [f32; 4],
    below: [f32; 4],
    along: [Vec3; 2],
) {
    let fits = FIT_HINGES
        .map(|(h, _)| hinge_fit(arm, upper_q, fore_q, along, Vec3::new(h[0], h[1], h[2])));
    if fits.iter().any(Option::is_none) {
        return;
    }
    FIT_N[k].fetch_add(1, Ordering::Relaxed);
    for (c, fit) in fits.iter().enumerate() {
        for (j, deg) in fit.unwrap_or([0.0; 2]).iter().enumerate() {
            FIT_SUM[k][c][j].fetch_add((deg * 10.0) as u32, Ordering::Relaxed);
        }
    }
    let bin = turn_axis(below, 0.0, 3.2)
        .and_then(own_axis)
        .map_or(6, |a| {
            let parts = [a.x, a.y, a.z];
            (0..3)
                .find(|i| parts[*i] != 0.0)
                .map_or(6, |i| i * 2 + usize::from(parts[i] < 0.0))
        });
    FIT_AXIS[k][bin].fetch_add(1, Ordering::Relaxed);
}

/// For the log: the game's own arm against each hinge, as counted while the early feed is off.
fn fit_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mut s = String::from(
        " | the game's own bent arm against each hinge, feed off (mean degrees off: upper arm, forearm):",
    );
    for (k, name) in ["L", "R"].iter().enumerate() {
        let n = l(&FIT_N[k]);
        s.push_str(&format!(" {name} {n} looks"));
        if n == 0 {
            s.push(';');
            continue;
        }
        for (c, (_, hinge)) in FIT_HINGES.iter().enumerate() {
            let mean = |j: usize| f64::from(l(&FIT_SUM[k][c][j])) / 10.0 / f64::from(n);
            s.push_str(&format!(", {hinge} {:.0} {:.0}", mean(0), mean(1)));
        }
        s.push_str(", its forearm turned round");
        for (bin, axis) in ["+x", "-x", "+y", "-y", "+z", "-z", "none"]
            .iter()
            .enumerate()
        {
            s.push_str(&format!(" {axis} {}", l(&FIT_AXIS[k][bin])));
        }
        s.push(';');
    }
    s
}

/// For the log: the elbows' hinges.
pub fn hinge_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mut s = format!(
        " | hinges ({}):",
        if l(&HINGE_ON) != 0 { "on" } else { "off" }
    );
    for (k, name) in ["L", "R"].iter().enumerate() {
        s.push_str(&format!(
            " {name} [{:.0}, {:.0}, {:.0}]",
            HINGE[k][0], HINGE[k][1], HINGE[k][2]
        ));
        s.push_str(&format!(
            ", bent by it {} times, not {}, the game's bent elbow went its way {} times, \
             the other way {};",
            l(&HINGE_USED[k]),
            l(&HINGE_NOT[k]),
            l(&HINGE_FOR[k]),
            l(&HINGE_AGAINST[k])
        ));
    }
    s.push_str(&fit_note());
    s.push_str(&block_note());
    s.push_str(&idle_note());
    s.push_str(&format!(
        " | lighter bodies met (arms left to the game): {}",
        LIGHT_N.load(Ordering::Relaxed)
    ));
    s.push_str(&format!(
        " | arms eased in from the game's L {} R {}, eased back L {} R {} ({} ms)",
        FADE_INS[0].load(Ordering::Relaxed),
        FADE_INS[1].load(Ordering::Relaxed),
        FADE_OUTS[0].load(Ordering::Relaxed),
        FADE_OUTS[1].load(Ordering::Relaxed),
        FADE_US / 1000
    ));
    s
}

/// How an arm bends to put the wrist on a goal.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    /// The turn of the upper arm (and all below it) around the shoulder.
    pub upper: [f32; 4],
    /// Where the elbow ends up.
    pub elbow: Vec3,
    /// Then the turn of the forearm (and all below it) around the new elbow.
    pub fore: [f32; 4],
    /// Where the wrist ends up (the goal, or as near as the arm reaches).
    #[cfg_attr(not(test), allow(dead_code))]
    pub wrist: Vec3,
    pub reached: bool,
}

// --- The reach measure (read only) ------------------------------------------------------------

/// Which bucket the next poses count in: 0 the camera at the eye point, 1 the camera pushed ahead
/// while moving (lib.rs tells, where it adds `run_forward`).
static RM_BUCKET: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// Per bucket and arm, 11 numbers: poses; the sums of the shoulder-to-goal vector (mm; the ped's
/// axes: x right, y ahead, z up), of its length and of the arm's length; poses whose goal was more
/// than 2 cm past the stretched arm, the sum and the most of that shortfall (mm), and the sums of
/// the vector's y and z in those poses.
static RM: [core::sync::atomic::AtomicI64; 44] =
    [const { core::sync::atomic::AtomicI64::new(0) }; 44];

/// lib.rs: whether the camera is pushed ahead of the eye point now (moving).
pub fn reach_bucket(ahead: bool) {
    RM_BUCKET.store(u8::from(ahead), Ordering::Relaxed);
}

/// One solved arm `k` (0 left, 1 right): shoulder, elbow, wrist and the wrist's goal (one space).
fn reach_seen(k: usize, s: Vec3, e: Vec3, w: Vec3, goal: Vec3) {
    let to = goal - s;
    let far = to.length();
    let arm = (e - s).length() + (w - e).length();
    if !far.is_finite() || !arm.is_finite() || k > 1 {
        return;
    }
    let at = usize::from(RM_BUCKET.load(Ordering::Relaxed).min(1)) * 22 + k * 11;
    let mm = |v: f32| (v * 1000.0) as i64;
    let add = |i: usize, v: i64| {
        RM[at + i].fetch_add(v, Ordering::Relaxed);
    };
    add(0, 1);
    add(1, mm(to.x));
    add(2, mm(to.y));
    add(3, mm(to.z));
    add(4, mm(far));
    add(5, mm(arm));
    let short = far - arm;
    if short > 0.02 {
        add(6, 1);
        add(7, mm(short));
        RM[at + 8].fetch_max(mm(short), Ordering::Relaxed);
        add(9, mm(to.y));
        add(10, mm(to.z));
    }
}

// --- The shoulder brought to a hand out of reach (0.9.170) ---------------------------------------
//
// In the game's crouch the head hangs some 20 cm further ahead of the shoulders than standing. The
// camera is on the head, so a hand held as when standing is past the arm: it stopped 7-14 cm short,
// a phone twice as near the eyes. The chest's turn and the shoulder's (body.rs) give a few
// centimetres; the rest is the shoulder itself, moved towards the hand (out of sight in the first
// person). Only while the ped is crouched by the game.

/// The game's crouch: the kept head bone (the ped's axes) under this height (standing 0.45-0.57,
/// crouched about 0).
pub const CROUCHED_HEAD_M: f32 = 0.30;
/// The shoulder moves at most this far, so fast, and leaves the arm this share of its length.
const SLIDE_MAX_M: f32 = 0.30;
/// Down by the player's own legs (the body above the picture, and its back not bent as theirs).
const STOOP_SLIDE_M: f32 = 0.50;
const SLIDE_MPS: f32 = 0.9;
const SLIDE_SOFT: f32 = 0.96;
/// The bones beside the shoulder take at least this share of its move (the collarbone none).
const SLIDE_NEAR: f32 = 0.85;

static CROUCHED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Per arm: the move now (m), when, the local place written with it and the game's own there.
static SLIDE: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static SLIDE_AT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static SLIDE_WROTE: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(u32::MAX) }; 3] }; 2];
static SLIDE_OWN: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
/// For the log: the shoulder from the head bone as the game has it, standing and crouched (m, the
/// last pose of each), per arm.
static SHOULDER_AT: [[[AtomicU32; 3]; 2]; 2] =
    [const { [const { [const { AtomicU32::new(0) }; 3] }; 2] }; 2];
/// For the log, per arm: poses with a move, and the most (mm).
static SLIDE_N: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static SLIDE_MOST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// lib.rs, each step: whether the game has the ped crouched on foot.
pub fn set_crouched(on: bool) {
    CROUCHED.store(on, Ordering::Relaxed);
}

/// (0.9.247) The player is down by their own legs: the picture goes as low as the headset, the body
/// only as far as its legs fold (0.6 m), and a hand on the floor stopped some 15 cm above it.
static STOOPS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The headset this far down (m) and no longer this far.
const STOOP_M: f32 = 0.30;
const STOOP_UP_M: f32 = 0.22;

/// lib.rs, each step on foot: how far down the headset has the head (m; 0 otherwise).
pub fn set_stoop(down: f32) {
    let was = STOOPS.load(Ordering::Relaxed);
    STOOPS.store(
        down > if was { STOOP_UP_M } else { STOOP_M },
        Ordering::Relaxed,
    );
}

fn load3(a: &[AtomicU32; 3]) -> Vec3 {
    let v = |i: usize| f32::from_bits(a[i].load(Ordering::Relaxed));
    Vec3::new(v(0), v(1), v(2))
}

fn store3(a: &[AtomicU32; 3], v: Vec3) {
    for (slot, x) in a.iter().zip([v.x, v.y, v.z]) {
        slot.store(x.to_bits(), Ordering::Relaxed);
    }
}

/// Where the shoulder `k` stands from the head bone upright (the ped's axes; measured in game,
/// evened out between the sides). Crouched with a gun the right one is beside the eyes instead:
/// the picture cut the sleeve open there.
fn shoulder_upright(k: usize) -> Vec3 {
    Vec3::new(if k == 0 { -0.17 } else { 0.17 }, -0.04, -0.18)
}

/// The shoulder's move crouched: to its upright place from the head, at most [`SLIDE_MAX_M`],
/// then as much further as the hand on `goal` still needs.
pub fn slide_crouched(k: usize, head: Vec3, s: Vec3, goal: Vec3, len: f32) -> Vec3 {
    let to = head + shoulder_upright(k) - s;
    let far = to.length();
    if !far.is_finite() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    let first = if far > SLIDE_MAX_M {
        to * (SLIDE_MAX_M / far)
    } else {
        to
    };
    first + slide_wanted(s + first, goal, len)
}

/// How far the shoulder at `s` has to move for an arm of length `len` to put its wrist on `goal`.
pub fn slide_wanted(s: Vec3, goal: Vec3, len: f32) -> Vec3 {
    slide_upto(s, goal, len, SLIDE_MAX_M)
}

fn slide_upto(s: Vec3, goal: Vec3, len: f32, most: f32) -> Vec3 {
    let to = goal - s;
    let far = to.length();
    let short = far - len * SLIDE_SOFT;
    if !far.is_finite() || !short.is_finite() || short <= 0.0 || far < 1e-3 {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    to * (short.min(most) / far)
}

/// `now` a step of at most `step` (m) towards `want`.
fn slide_towards(now: Vec3, want: Vec3, step: f32) -> Vec3 {
    let d = want - now;
    let far = d.length();
    if !now.is_finite() || !far.is_finite() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    if far <= step {
        want
    } else {
        now + d * (step / far)
    }
}

/// The shoulder's move for the arm `k` in this pose (the ped's axes).
fn slide_step(k: usize, head: Vec3, s: Vec3, goal: Vec3, len: f32, live: bool, now: u64) -> Vec3 {
    let want = if live && CROUCHED.load(Ordering::Relaxed) {
        slide_crouched(k, head, s, goal, len)
    } else if live && STOOPS.load(Ordering::Relaxed) {
        slide_upto(s, goal, len, STOOP_SLIDE_M)
    } else {
        Vec3::new(0.0, 0.0, 0.0)
    };
    let dt = now
        .saturating_sub(SLIDE_AT[k].swap(now, Ordering::Relaxed))
        .min(100_000);
    let v = slide_towards(load3(&SLIDE[k]), want, SLIDE_MPS * dt as f32 * 1.0e-6);
    store3(&SLIDE[k], v);
    let mm = (v.length() * 1000.0) as u32;
    // (The lowest the hand was asked to since the last time.)
    let low = f32::from_bits(STOOP_LAST[k][2][2].load(Ordering::Relaxed));
    if live && STOOPS.load(Ordering::Relaxed) && goal.z <= low + 0.06 {
        for (to, v) in STOOP_LAST[k].iter().zip([head, s, goal, s + v]) {
            store3(to, v);
        }
        for (to, v) in STOOP_MORE[k]
            .iter()
            .zip([len.to_bits(), want.length().to_bits(), dt as u32])
        {
            to.store(v, Ordering::Relaxed);
        }
        STOOP_SHORT[k].store(((goal - s - v).length() - len).to_bits(), Ordering::Relaxed);
    }
    if mm > 0 {
        SLIDE_N[k].fetch_add(1, Ordering::Relaxed);
        SLIDE_MOST[k].fetch_max(mm, Ordering::Relaxed);
    }
    v
}

/// The last pose down by the player's own legs, for the log: the head bone, the shoulder, the
/// wrist's goal and the shoulder moved (ped axes), and how much the arm was short of it (m).
static STOOP_LAST: [[[AtomicU32; 3]; 4]; 2] =
    [const { [const { [const { AtomicU32::new(0) }; 3] }; 4] }; 2];
static STOOP_MORE: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static STOOP_SHORT: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn stoop_note() -> String {
    let mut out = String::new();
    for (k, side) in ["L", "R"].iter().enumerate() {
        out += &format!("; stooping {side}:");
        for (v, name) in STOOP_LAST[k]
            .iter()
            .zip(["head", "shoulder", "goal", "moved to"])
        {
            let v = load3(v);
            out += &format!(" {name} ({:.2}, {:.2}, {:.2})", v.x, v.y, v.z);
        }
        out += &format!(
            " short {:.2}, arm {:.2}, wanted {:.2}, last step {} us",
            f32::from_bits(STOOP_SHORT[k].load(Ordering::Relaxed)),
            f32::from_bits(STOOP_MORE[k][0].load(Ordering::Relaxed)),
            f32::from_bits(STOOP_MORE[k][1].load(Ordering::Relaxed)),
            STOOP_MORE[k][2].load(Ordering::Relaxed)
        );
        store3(&STOOP_LAST[k][2], Vec3::new(0.0, 0.0, 0.0));
    }
    out
}

pub fn slide_note() -> String {
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let at = |c: usize, k: usize| {
        let v = load3(&SHOULDER_AT[c][k]);
        format!("({:.2}, {:.2}, {:.2})", v.x, v.y, v.z)
    };
    let places = format!(
        "; shoulders from the head bone: standing L {} R {}, crouched L {} R {}",
        at(0, 0),
        at(0, 1),
        at(1, 0),
        at(1, 1)
    );
    places + &stoop_note() + &format!(
        "; crouched {}: the shoulder moved to a hand past the arm L in {} poses (most {} mm), R in {} (most {} mm)",
        CROUCHED.load(Ordering::Relaxed),
        c(&SLIDE_N[0]),
        c(&SLIDE_MOST[0]),
        c(&SLIDE_N[1]),
        c(&SLIDE_MOST[1]),
    )
}

/// The reach measure since the last call (the counts go back to 0), for the log.
pub fn reach_note() -> String {
    let mut out = String::from("reach (shoulder to the wrist's goal, m)");
    let mut any = false;
    for (b, name) in ["camera at the eye point", "camera pushed ahead (moving)"]
        .iter()
        .enumerate()
    {
        for (k, side) in ["L", "R"].iter().enumerate() {
            let v: [i64; 11] =
                core::array::from_fn(|i| RM[b * 22 + k * 11 + i].swap(0, Ordering::Relaxed));
            if v[0] == 0 {
                continue;
            }
            any = true;
            let n = v[0] as f32 * 1000.0;
            let sn = v[6].max(1) as f32 * 1000.0;
            out += &format!(
                "; {name} {side}: {} poses, goal on average ({:.2}, {:.2}, {:.2}) far {:.2}, arm {:.2}; more than 2 cm short in {} (on average {:.2}, most {:.2}; there ahead {:.2}, up {:.2})",
                v[0],
                v[1] as f32 / n,
                v[2] as f32 / n,
                v[3] as f32 / n,
                v[4] as f32 / n,
                v[5] as f32 / n,
                v[6],
                v[7] as f32 / sn,
                v[8] as f32 / 1000.0,
                v[9] as f32 / sn,
                v[10] as f32 / sn
            );
        }
    }
    if !any {
        out += ": no arm solved";
    }
    out
}

/// Two-bone IK: shoulder `s`, elbow `e` and wrist `w` as they are, the wrist wanted at `goal`,
/// the elbow kept on the side `pole` points to (all in one space). The bones keep their lengths.
pub fn solve(s: Vec3, e: Vec3, w: Vec3, goal: Vec3, pole: Vec3) -> Option<Bend> {
    let (l1, l2) = ((e - s).length(), (w - e).length());
    if !(0.05..1.0).contains(&l1) || !(0.05..1.0).contains(&l2) || !goal.is_finite() {
        return None;
    }
    let to = goal - s;
    let dir = unit(to)?;
    let far = to.length();
    let reach = crate::within(far, (l1 - l2).abs() + 0.01, (l1 + l2) * 0.999);
    let cos = ((l1 * l1 + reach * reach - l2 * l2) / (2.0 * l1 * reach)).clamp(-1.0, 1.0);
    let sin = libm::sqrtf(1.0 - cos * cos);
    // The elbow's side: `pole` without its part along the arm's line (or any side, if it has none).
    let side = unit(pole - dir * pole.dot(dir))
        .or_else(|| unit(cross(dir, Vec3::new(1.0, 0.0, 0.0))))
        .or_else(|| unit(cross(dir, Vec3::new(0.0, 1.0, 0.0))))?;
    let elbow = s + dir * (l1 * cos) + side * (l1 * sin);
    let wrist = s + dir * reach;
    let upper = arc(unit(e - s)?, unit(elbow - s)?);
    let w1 = s + rotate(upper, w - s);
    let fore = arc(unit(w1 - elbow)?, unit(wrist - elbow)?);
    Some(Bend {
        upper,
        elbow,
        fore,
        wrist,
        reached: (far - reach).abs() < 0.005,
    })
}

unsafe fn rd_x(at: usize) -> Xform {
    Xform {
        q: [
            rd::<f32>(at),
            rd::<f32>(at + 4),
            rd::<f32>(at + 8),
            rd::<f32>(at + 12),
        ],
        t: Vec3::new(rd::<f32>(at + 16), rd::<f32>(at + 20), rd::<f32>(at + 24)),
    }
}

unsafe fn wr_q(at: usize, q: [f32; 4]) {
    for (k, v) in q.iter().enumerate() {
        core::ptr::write_volatile((at + 4 * k) as *mut f32, *v);
    }
}

/// A rotation into the animation's frame: one 16-byte store (other threads may read it).
unsafe fn wr_q16(at: usize, q: [f32; 4]) {
    #[cfg(target_arch = "x86_64")]
    core::arch::x86_64::_mm_storeu_ps(at as *mut f32, core::arch::x86_64::_mm_loadu_ps(q.as_ptr()));
    #[cfg(not(target_arch = "x86_64"))]
    wr_q(at, q);
}

unsafe fn wr_t(at: usize, t: Vec3) {
    for (k, v) in [t.x, t.y, t.z].iter().enumerate() {
        core::ptr::write_volatile((at + 16 + 4 * k) as *mut f32, *v);
    }
}

/// The detour: the original, then the arms.
unsafe extern "system" fn detour(skel: usize, a: usize, b: usize, c: usize) {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let mine = SKEL.load(Ordering::Acquire);
    if skel != 0 && skel == mine {
        crate::handback::posing(true);
        // What the model's detour wrote into this frame: the game's values again.
        model_restore(a);
    }
    let orig = ORIGINAL.load(Ordering::Acquire);
    if orig != 0 {
        let f: PoseFn = core::mem::transmute::<usize, PoseFn>(orig);
        f(skel, a, b, c);
    }
    CALLS.fetch_add(1, Ordering::Relaxed);
    if skel != 0 && skel == mine {
        MINE.fetch_add(1, Ordering::Relaxed);
        SINCE_POSE.store(0, Ordering::Relaxed);
        if FRAME.swap(a, Ordering::Relaxed) != a {
            FRAME_CHANGES.fetch_add(1, Ordering::Relaxed);
            keep(&FRAMES, a);
        }
        MAP.store(b, Ordering::Relaxed);
        body_pose(skel);
        pose_arms(skel, a, b);
        head_pose(skel);
        crate::handback::posing(false);
        crate::handback::steal();
    } else if mine != 0 && skel != 0 {
        crate::handback::look(1);
        // What else is posed from the player's frame, or with the player's body?
        let same_frame = a != 0 && a == FRAME.load(Ordering::Relaxed);
        if same_frame {
            SAME_FRAME.fetch_add(1, Ordering::Relaxed);
            keep(&SAME_FRAME_SKELS, skel);
        }
        let body = BODY_DATA.load(Ordering::Relaxed);
        let same_body = body != 0 && rd::<usize>(skel + nm::SKEL_DATA_ARRAY) == body;
        if same_body {
            SAME_DATA.fetch_add(1, Ordering::Relaxed);
            keep(&SAME_DATA_SKELS, skel);
        }
        if same_frame || same_body {
            match other_index(skel) {
                Some(i) => {
                    O_CALLS[i].fetch_add(1, Ordering::Relaxed);
                    if same_frame {
                        O_FRAME[i].fetch_add(1, Ordering::Relaxed);
                    }
                    if same_body {
                        O_BODY[i].fetch_add(1, Ordering::Relaxed);
                        pose_twin(skel, i);
                        crate::body::pose_twin_body(skel, viper_rt::sys::now_us());
                    }
                }
                None => {
                    O_LOST.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
}

/// Four 32-bit values at `at` (a rotation in a frame, as bits).
unsafe fn rd_bits(at: usize) -> [u32; 4] {
    [
        rd::<u32>(at),
        rd::<u32>(at + 4),
        rd::<u32>(at + 8),
        rd::<u32>(at + 12),
    ]
}

/// The detour of the model function ([`MODEL_RVA`]): for the player's skeleton, while the arms
/// are posed here, the arm goes into the frame first ([`model_feed`]) or the model is not run;
/// everything else runs as it was.
unsafe extern "system" fn model_detour(
    item: usize,
    layout: usize,
    frame: usize,
    ctx: usize,
    comp: usize,
    dt: f32,
) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let mode = MODEL_MODE.load(Ordering::Relaxed);
    let mine = SKEL.load(Ordering::Acquire);
    let mut run = true;
    if mode != MODEL_LEAVE
        && mine != 0
        && plausible(ctx)
        && rd::<usize>(ctx + CTX_SKELETON) == mine
        && GOALS.read().is_some_and(|g| g.mode != OFF)
    {
        M_CALLS.fetch_add(1, Ordering::Relaxed);
        keep(&M_ITEMS, item);
        if mode == MODEL_SKIP {
            // As when the game finds the model not ready: nothing gathered, nothing applied.
            M_SKIPPED.fetch_add(1, Ordering::Relaxed);
            run = false;
        } else {
            // The bones are read from the context's frame (the same as `frame` in the game's
            // own calls).
            let read = rd::<usize>(ctx + CTX_FRAME);
            model_feed(
                if plausible(read) { read } else { frame },
                rd::<usize>(ctx + CTX_MAP_HOLDER),
                viper_rt::sys::now_us(),
            );
        }
    }
    let orig = MODEL.original();
    let out = if run && orig != 0 {
        let f: ModelFn = core::mem::transmute::<usize, ModelFn>(orig);
        f(item, layout, frame, ctx, comp, dt)
    } else {
        0
    };
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    out
}

/// Writes the arm bones' turns of the last pose call ([`FEED`], if fresh at `now`) into the
/// frame the player's model is about to read, where the frame has a turn for the bone, and
/// keeps what the game had there ([`SAVED`]). `holder`: what holds the bones' places in the
/// frame (the context's first field).
unsafe fn model_feed(frame: usize, holder: usize, now: u64) {
    let Some(feed) = FEED
        .read()
        .filter(|f| f.time_us != 0 && now.saturating_sub(f.time_us) < FEED_FRESH_US)
    else {
        M_STALE.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if !plausible(frame) || !plausible(holder) {
        M_NONE.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let map = holder + MAP_IN_HOLDER;
    let mut saved = SAVED
        .read()
        .filter(|s| s.frame == frame)
        .unwrap_or(Saved::NONE);
    let (mut wrote, mut already) = (0, 0);
    for k in 0..2 {
        if feed.on[k] == 0 {
            continue;
        }
        for i in 0..3 {
            let at = frame
                + usize::from(
                    rd::<u16>(map + usize::from(feed.bone[k][i]) * FRAME_ENTRY + 2) & 0x7FFF,
                ) * 4;
            let (have, want) = (rd_bits(at), feed.q[k][i].map(f32::to_bits));
            if have == want {
                already += 1;
            } else if have == [u32::MAX; 4] {
                M_NONE.fetch_add(1, Ordering::Relaxed);
            } else if !(0.9..1.1).contains(
                &have
                    .iter()
                    .map(|b| f32::from_bits(*b))
                    .map(|v| v * v)
                    .sum::<f32>(),
            ) {
                M_ODD.fetch_add(1, Ordering::Relaxed);
            } else {
                let n = saved.n as usize;
                if n < saved.place.len() {
                    (saved.place[n], saved.orig[n], saved.wrote[n]) = (at, have, want);
                    saved.n += 1;
                    wr_q16(at, feed.q[k][i]);
                    wrote += 1;
                }
            }
        }
    }
    if wrote > 0 {
        saved.frame = frame;
        SAVED.write(saved);
        M_FED.fetch_add(1, Ordering::Relaxed);
    } else if already > 0 {
        M_ALREADY.fetch_add(1, Ordering::Relaxed);
    }
}

/// Before the pose function reads `frame` for the player: where the model's detour wrote the
/// arm into it and its value is still there, the game's value goes back.
unsafe fn model_restore(frame: usize) {
    let Some(saved) = SAVED.read().filter(|s| s.frame != 0) else {
        return;
    };
    if saved.frame == frame {
        for i in 0..(saved.n as usize).min(saved.place.len()) {
            if rd_bits(saved.place[i]) == saved.wrote[i] {
                wr_q16(saved.place[i], saved.orig[i].map(f32::from_bits));
            }
        }
        M_RESTORED.fetch_add(1, Ordering::Relaxed);
    } else {
        M_OTHER_FRAME.fetch_add(1, Ordering::Relaxed);
    }
    SAVED.write(Saved::NONE);
}

type SolveFn = unsafe extern "system" fn(usize, usize, usize, usize) -> usize;

/// The detour of the solvers' context set-up ([`SOLVE_RVA`]): the original, then, for the
/// player's skeleton while the early feed is on, the arm goes into the context's frame
/// ([`early_feed`]): the game's solvers, and the pose function after them, start from it.
unsafe extern "system" fn solve_detour(
    ctx: usize,
    skel: usize,
    frame: usize,
    holder_ref: usize,
) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let orig = SOLVE.original();
    let out = if orig != 0 {
        let f: SolveFn = core::mem::transmute::<usize, SolveFn>(orig);
        f(ctx, skel, frame, holder_ref)
    } else {
        0
    };
    let mine = SKEL.load(Ordering::Acquire);
    let kind = EARLY.load(Ordering::Relaxed);
    if mine != 0 && skel == mine && plausible(ctx) {
        let now = viper_rt::sys::now_us();
        let block = block_wanted(now);
        // The stage that set this context up, once found (0.9.97: the body's feed asks too).
        let mut stage_found = None;
        if kind != EARLY_OFF || block {
            let mark = 0usize;
            let (stage, slot) = stage_at(core::ptr::addr_of!(mark) as usize);
            stage_found = Some(stage);
            if block && stage == JOB_STAGE_RVA {
                block_at_job(slot);
            }
            if kind != EARLY_OFF {
                E_CALLS.fetch_add(1, Ordering::Relaxed);
                let order = SINCE_POSE.fetch_add(1, Ordering::Relaxed) + 1;
                let (wrote, already) = early_feed(
                    rd::<usize>(ctx + CTX_FRAME),
                    rd::<usize>(ctx + CTX_MAP_HOLDER),
                    now,
                    kind == EARLY_ALL,
                    (stage == ANIMATED_STAGE_RVA).then_some(skel),
                );
                stage_note(stage, wrote, already, order);
            }
        }
        // 0.9.80 (body.rs): the body's crouch and lean go into the frame too. 0.9.97: it is told
        // whether this is the context whose frame holds the game's own animation.
        let holder = rd::<usize>(ctx + CTX_MAP_HOLDER);
        if plausible(holder) && crate::body::feeding() {
            let map = holder + MAP_IN_HOLDER;
            let stage = match stage_found {
                Some(stage) => stage,
                None => {
                    let mark = 0usize;
                    stage_at(core::ptr::addr_of!(mark) as usize).0
                }
            };
            crate::body::feed_frame(
                rd::<usize>(ctx + CTX_FRAME),
                map,
                map == MAP.load(Ordering::Relaxed),
                Some(stage == ANIMATED_STAGE_RVA),
                now,
            );
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    out
}

/// Whether the game's own arm solver may run for the player while this mod poses the arms
/// (`arm_game_solver`, off).
pub fn set_game_solver(on: bool) {
    BLOCK_ALLOW.store(u32::from(on), Ordering::Relaxed);
}

/// What to do with the block bit: whether the one set here is given up first, and whether the
/// bit is to be set now. `ours` is the component whose bit was set here (0: none), `comp` the
/// player's now (0: none found).
#[cfg(test)]
fn block_plan(want: bool, ours: usize, comp: usize) -> (bool, bool) {
    (ours != 0 && (comp != ours || !want), want && comp != 0)
}

/// Whether the game's arm solver is to be blocked for the player now: not allowed by the
/// setting, and the arms were posed here in the last [`BLOCK_ARMS_US`].
fn block_wanted(now: u64) -> bool {
    let wrote = WROTE_US.load(Ordering::Relaxed);
    BLOCK_ALLOW.load(Ordering::Relaxed) == 0
        // 0.9.164: these solvers are what puts the phone in the hand (phone.rs).
        && !crate::tool::game_holds(now)
        && wrote != 0
        && now.saturating_sub(wrote) < BLOCK_ARMS_US
}

/// Whether `obj` is an object of `ped` as the solvers know theirs: they find their ped from
/// the object they test the block bit on by `[[it + 8]]`.
unsafe fn block_object_of(obj: usize, ped: usize) -> bool {
    ped != 0
        && plausible(obj)
        && readable(obj + 8, 8)
        && {
            let holder = rd::<usize>(obj + 8);
            plausible(holder) && readable(holder, 8) && rd::<usize>(holder) == ped
        }
        && readable(obj + g::RAGDOLL_BLOCK_FLAGS, 4)
}

/// The component of `ped` that holds the block flags as VIper knows it, 0 when there is none
/// or it is not this ped's.
unsafe fn block_comp(ped: usize) -> usize {
    if !plausible(ped) {
        return 0;
    }
    type Comp = extern "C" fn(u32) -> usize;
    // SAFETY: a verified site; signature as documented.
    let get: Comp = core::mem::transmute::<usize, Comp>(game_addr(g::RAGDOLL_COMPONENT.rva));
    let comp = get(viper_rt::engine::entity_id(ped));
    if comp == 0 || !block_object_of(comp, ped) {
        return 0;
    }
    comp
}

/// The word with the solver's block bit in an object.
unsafe fn block_word(obj: usize) -> &'static AtomicU32 {
    &*((obj + g::RAGDOLL_BLOCK_FLAGS) as *const AtomicU32)
}

/// In the context's detour, when the game's job that updates a solver has just set its
/// context up for the player's skeleton and blocking is wanted: `slot` is the stack slot of
/// the job's return address. The job calls the solver's update next: when the solver is of
/// type 14 and its object is the player's, the block bit is set on that object, so the update
/// does nothing but zero the solver's weights (the game's own way for peds set up so).
unsafe fn block_at_job(slot: usize) {
    let top = crate::watch::stack_base();
    if slot == 0 || top == 0 || slot + JOB_SOLVER_UP + 8 > top {
        return;
    }
    let solver = ((slot + JOB_SOLVER_UP) as *const usize).read_volatile();
    let known = solver != 0 && solver == JOB_SOLVER.load(Ordering::Relaxed);
    if !known && !(plausible(solver) && readable(solver, SOLVER_TYPE_AT + 2)) {
        BLOCK_ODD.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let kind = u32::from(rd::<u16>(solver + SOLVER_TYPE_AT));
    BLOCK_KINDS.fetch_or(1 << (kind & 31), Ordering::Relaxed);
    if kind != BLOCK_SOLVER && (kind > 31 || BLOCK_EXTRA.load(Ordering::Relaxed) & (1 << kind) == 0)
    {
        return;
    }
    let obj = rd::<usize>(solver + SOLVER_FLAGS_AT);
    if !(known && obj == JOB_OBJECT.load(Ordering::Relaxed)) {
        if !block_object_of(obj, PLAYER.load(Ordering::Relaxed)) {
            BLOCK_ODD.fetch_add(1, Ordering::Relaxed);
            return;
        }
        JOB_OBJECT.store(obj, Ordering::Relaxed);
        JOB_SOLVER.store(solver, Ordering::Relaxed);
    }
    let bit = 1u32 << kind;
    let was = block_word(obj).fetch_or(bit, Ordering::Relaxed);
    BLOCK_BITS.fetch_or(bit, Ordering::Relaxed);
    if kind != BLOCK_SOLVER {
        if was & bit == 0 {
            BLOCK_EXTRA_SET.fetch_add(1, Ordering::Relaxed);
        }
        BLOCK_COMP.store(obj, Ordering::Relaxed);
        return;
    }
    BLOCK_SEEN.fetch_add(1, Ordering::Relaxed);
    if was & bit == 0 {
        BLOCK_SET.fetch_add(1, Ordering::Relaxed);
        BLOCK_FLAGS.store(was, Ordering::Relaxed);
    }
    if obj == BLOCK_SEEN_COMP.load(Ordering::Relaxed) {
        BLOCK_SAME.fetch_add(1, Ordering::Relaxed);
    } else {
        BLOCK_OTHER.fetch_add(1, Ordering::Relaxed);
    }
    BLOCK_COMP.store(obj, Ordering::Relaxed);
}

/// Every hook call: notes the player's (`ped`) component for the log, and once the arms are
/// no longer posed here (or `arm_game_solver` came on) clears a block bit this mod set that is
/// still there.
///
/// # Safety
/// Inside the hook, with `ped` the live local player ped (or 0).
pub unsafe fn block_tick(ped: usize, now: u64) {
    if block_wanted(now) {
        if BLOCK_SEEN_COMP.load(Ordering::Relaxed) == 0 {
            BLOCK_SEEN_COMP.store(block_comp(ped), Ordering::Relaxed);
        }
        return;
    }
    BLOCK_SEEN_COMP.store(0, Ordering::Relaxed);
    block_release(ped);
}

/// Clears the bit set here, when its object is still `ped`'s and the bit is still set.
unsafe fn block_release(ped: usize) {
    let ours = BLOCK_COMP.swap(0, Ordering::Relaxed);
    JOB_SOLVER.store(0, Ordering::Relaxed);
    let bits = BLOCK_BITS.swap(0, Ordering::Relaxed);
    if ours != 0 && block_object_of(ours, ped) {
        let bit = bits | 1u32 << BLOCK_SOLVER;
        if block_word(ours).fetch_and(!bit, Ordering::Relaxed) & bit != 0 {
            BLOCK_CLEARED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Whether the game's idle gestures may play for the player while this mod poses the arms
/// (`arm_game_idles`, off).
pub fn set_game_idles(on: bool) {
    IDLE_ALLOW.store(u32::from(on), Ordering::Relaxed);
}

/// Whether the game's blackboard functions are the ones this mod knows (looked at once).
unsafe fn idle_code_ok() -> bool {
    match IDLE_CODE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let same = |rva: u32, code: &[u8]| {
                let at = game_addr(rva);
                at != 0
                    && readable(at, code.len())
                    && core::slice::from_raw_parts(at as *const u8, code.len()) == code
            };
            let ok = same(BB_SET_RVA, &BB_SET_CODE)
                && same(BB_REMOVE_RVA, &BB_REMOVE_CODE)
                && same(K12_RVA, &K12_CODE);
            IDLE_CODE.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
            ok
        }
    }
}

/// `ped`'s blackboard, 0 when it has none.
unsafe fn idle_blackboard(ped: usize) -> usize {
    if !plausible(ped) {
        return 0;
    }
    type K12 = extern "C" fn(u32) -> usize;
    // SAFETY: checked by idle_code_ok; takes an entity id, returns the component or 0.
    let get: K12 = core::mem::transmute::<usize, K12>(game_addr(K12_RVA));
    let k12 = get(viper_rt::engine::entity_id(ped));
    if !plausible(k12) || !readable(k12 + BB_IN_K12, 0x4078) {
        return 0;
    }
    k12 + BB_IN_K12
}

/// Every hook call: while the arms are posed here, the player's idle gestures are blocked by the
/// game's own attributes; once the arms stop (or `arm_game_idles` came on) they are removed.
///
/// # Safety
/// Inside the hook, with `ped` the live local player ped (or 0).
pub unsafe fn idle_tick(ped: usize, now: u64) {
    let wrote = WROTE_US.load(Ordering::Relaxed);
    // 0.9.112: also while the VR view is on, on foot, with no arms posed (no controllers).
    let want = IDLE_ALLOW.load(Ordering::Relaxed) == 0
        && ((wrote != 0 && now.saturating_sub(wrote) < BLOCK_ARMS_US)
            || crate::body::on_foot_lately(now));
    let ours = IDLE_BB.load(Ordering::Relaxed);
    if !want && ours == 0 {
        return;
    }
    if !idle_code_ok() {
        return;
    }
    let bb = idle_blackboard(ped);
    if want {
        if bb == 0 {
            IDLE_NO_BB.fetch_add(1, Ordering::Relaxed);
            return;
        }
        type Set = extern "C" fn(usize, u32, *const u8, u16) -> usize;
        // SAFETY: checked by idle_code_ok; (blackboard, name hash, &value, flags).
        let set: Set = core::mem::transmute::<usize, Set>(game_addr(BB_SET_RVA));
        let yes = 1u8;
        for hash in IDLE_BLOCKS {
            set(bb, hash, &yes, BB_KEEP);
        }
        if ours != bb {
            IDLE_SET.fetch_add(1, Ordering::Relaxed);
            IDLE_BB.store(bb, Ordering::Relaxed);
        }
    } else {
        idle_release(bb);
    }
}

/// Removes the attributes set here, when `bb` (the player's blackboard now) is the one they
/// were set on.
unsafe fn idle_release(bb: usize) {
    let ours = IDLE_BB.swap(0, Ordering::Relaxed);
    if ours == 0 || ours != bb || IDLE_CODE.load(Ordering::Relaxed) != 1 {
        return;
    }
    type Remove = extern "C" fn(usize, u32) -> usize;
    // SAFETY: checked by idle_code_ok; (blackboard, name hash).
    let remove: Remove = core::mem::transmute::<usize, Remove>(game_addr(BB_REMOVE_RVA));
    for hash in IDLE_BLOCKS {
        remove(bb, hash);
    }
    IDLE_REMOVED.fetch_add(1, Ordering::Relaxed);
}

/// For the log: what was done with the player's idle gestures.
fn idle_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        " | the game's idle gestures for the player ({}; code {}): BlockFidgets and BlockIdleVariation set here {} times (kept while the arms are posed), removed {}, no blackboard {}, set now: {}",
        if l(&IDLE_ALLOW) != 0 {
            "allowed"
        } else {
            "blocked while the arms are posed here"
        },
        match l(&IDLE_CODE) {
            0 => "not looked at",
            1 => "as expected",
            _ => "NOT as expected, nothing done",
        },
        l(&IDLE_SET),
        l(&IDLE_REMOVED),
        l(&IDLE_NO_BB),
        if IDLE_BB.load(Ordering::Relaxed) != 0 { "yes" } else { "no" }
    )
}

/// For the log: the game's arm solver for the player and what was done with its block bit.
fn block_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        " | the game's arm solver (type 14) for the player ({}): its updates found at the job {}, the block bit set there {} times (the others it was still set), on the player's component {} times, on another object {}, not the player's or not readable {}, cleared here after {}, solver types at the job for the player {:#x}, the flags before it was last set {:#x}",
        if l(&BLOCK_ALLOW) != 0 {
            "allowed"
        } else {
            "blocked while the arms are posed here"
        },
        l(&BLOCK_SEEN),
        l(&BLOCK_SET),
        l(&BLOCK_SAME),
        l(&BLOCK_OTHER),
        l(&BLOCK_ODD),
        l(&BLOCK_CLEARED),
        l(&BLOCK_KINDS),
        l(&BLOCK_FLAGS)
    ) + &format!(
        ", other types blocked too {:#x} (an extra bit set {} times)",
        l(&BLOCK_EXTRA),
        l(&BLOCK_EXTRA_SET)
    )
}

/// Whether the game's solver of type 3 is blocked too while the arms are posed (0.9.86).
pub fn block3_on() -> bool {
    BLOCK_EXTRA.load(Ordering::Relaxed) & (1 << 3) != 0
}

/// Blocks (or no longer) the game's solver of type 3 while the arms are posed. The game clears
/// the block flags itself every frame, so a bit no longer wanted goes away by itself.
pub fn set_block3(on: bool) {
    if on {
        BLOCK_EXTRA.fetch_or(1 << 3, Ordering::Relaxed);
    } else {
        BLOCK_EXTRA.fetch_and(!(1 << 3), Ordering::Relaxed);
    }
}

/// Which stage of the game set this context up: looking up this thread's stack from `from` (a
/// local of the detour) for the return address into the game's context constructor, the
/// offset in the game of the place that constructor returns to, and the stack slot that holds
/// that return address (0 when the set-up was called another way). The offset is 1 when it is
/// not found (the set-up was reached another way), never reading past the stack's end.
unsafe fn stage_at(from: usize) -> (usize, usize) {
    let (base, top) = (viper_rt::hooks::game_base(), crate::watch::stack_base());
    if base == 0 || top == 0 || from >= top {
        return (1, 0);
    }
    let size = viper_rt::hooks::game_size();
    let mut at = (from + 7) & !7;
    for _ in 0..192 {
        if at + CTOR_CALLER_UP + 8 > top {
            break;
        }
        let here = (at as *const usize).read_volatile();
        if here == base + CTOR_BACK_RVA {
            let q = ((at + CTOR_CALLER_UP) as *const usize).read_volatile();
            if q > base && q < base + size {
                return (q - base, at + CTOR_CALLER_UP);
            }
        } else if here > base + 0x1000 && here < base + size && calls_setup(here, base) {
            return (here - base, 0);
        }
        at += 8;
    }
    (1, 0)
}

/// Whether the game's code just before `back` (an address in the game's image) is a call of
/// the context's set-up or of the function that jumps to it: then `back` is where a stage
/// goes on after it.
unsafe fn calls_setup(back: usize, base: usize) -> bool {
    if ((back - 5) as *const u8).read_volatile() != 0xE8 {
        return false;
    }
    let to = back.wrapping_add_signed(((back - 4) as *const i32).read_unaligned() as isize);
    to == base + SETUP_VIA_RVA || to == base + SOLVE_RVA as usize
}

/// Counts a context of the player for its stage (see [`STAGE_AT`]).
fn stage_note(stage: usize, wrote: u32, already: u32, order: u32) {
    for i in 0..STAGES {
        let have = STAGE_AT[i].load(Ordering::Relaxed);
        let mine = have == stage
            || (have == 0
                && match STAGE_AT[i].compare_exchange(
                    0,
                    stage,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => true,
                    Err(other) => other == stage,
                });
        if mine {
            let n = &STAGE_N[i];
            n[0].fetch_add(1, Ordering::Relaxed);
            n[1].fetch_add(u32::from(wrote > 0), Ordering::Relaxed);
            n[2].fetch_add(wrote, Ordering::Relaxed);
            n[3].fetch_add(already, Ordering::Relaxed);
            n[4].fetch_add(order, Ordering::Relaxed);
            return;
        }
    }
    STAGE_LOST.fetch_add(1, Ordering::Relaxed);
}

/// For the log: the stages that set the player's contexts up, busiest first.
pub fn stages_note() -> String {
    let mut rows: Vec<(usize, [u32; 5])> = (0..STAGES)
        .map(|i| {
            (
                STAGE_AT[i].load(Ordering::Relaxed),
                [0, 1, 2, 3, 4].map(|j| STAGE_N[i][j].load(Ordering::Relaxed)),
            )
        })
        .filter(|(at, n)| *at != 0 && n[0] != 0)
        .collect();
    rows.sort_by(|a, b| b.1[0].cmp(&a.1[0]));
    let mut out = format!(
        " | stages ({} not kept):",
        STAGE_LOST.load(Ordering::Relaxed)
    );
    if rows.is_empty() {
        out.push_str(" none");
    }
    for (at, n) in rows {
        out.push_str(&stage_row(at, n));
    }
    out
}

/// One stage's line for [`stages_note`]: `order` is the mean place of its contexts among the
/// player's contexts since the last pose call (1 = the first after it).
fn stage_row(at: usize, n: [u32; 5]) -> String {
    let who = if at == 1 {
        String::from("other")
    } else {
        format!("game+{at:#x}")
    };
    format!(
        " {who} x{} (fed {}, written {}, already {}, order {:.1});",
        n[0],
        n[1],
        n[2],
        n[3],
        f64::from(n[4]) / f64::from(n[0].max(1))
    )
}

/// Writes the arm bones' turns of the last pose call ([`FEED`], if fresh at `now`) into the
/// frame a solvers' context was just set up on, where the frame has a turn for the bone.
/// Nothing is put back: the game's own solvers and the pose function are meant to read it.
/// Where the bones' places are not the ones the pose function is given (another map: another
/// of the game's animation layers) only with `layers`, by that map. Says how many turns it
/// wrote and how many were there already.
///
/// `animated`: the skeleton, if this is the stage at [`ANIMATED_STAGE_RVA`]: the forearms'
/// turns found there are counted for or against the elbows' hinges ([`hinge_sample`]).
unsafe fn early_feed(
    frame: usize,
    holder: usize,
    now: u64,
    layers: bool,
    animated: Option<usize>,
) -> (u32, u32) {
    let Some(feed) = FEED
        .read()
        .filter(|f| f.time_us != 0 && now.saturating_sub(f.time_us) < FEED_FRESH_US)
    else {
        E_STALE.fetch_add(1, Ordering::Relaxed);
        return (0, 0);
    };
    if !plausible(frame) || !plausible(holder) {
        E_NONE.fetch_add(1, Ordering::Relaxed);
        return (0, 0);
    }
    let map = holder + MAP_IN_HOLDER;
    let other = map != MAP.load(Ordering::Relaxed);
    if other {
        E_OTHER_MAP.fetch_add(1, Ordering::Relaxed);
        LAYERS_NOW.fetch_add(1, Ordering::Relaxed);
        if !layers {
            return (0, 0);
        }
    }
    if frame == FRAME.load(Ordering::Relaxed) {
        E_POSE_FRAME.fetch_add(1, Ordering::Relaxed);
    }
    let (mut wrote, mut already) = (0, 0);
    for k in 0..2 {
        if feed.on[k] == 0 {
            continue;
        }
        for i in 0..3 {
            let at = frame
                + usize::from(
                    rd::<u16>(map + usize::from(feed.bone[k][i]) * FRAME_ENTRY + 2) & 0x7FFF,
                ) * 4;
            if at & 15 != 0 {
                E_ODD.fetch_add(1, Ordering::Relaxed);
                E_ODD_KIND[0].fetch_add(1, Ordering::Relaxed);
                E_ODD_BONE[i].fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let (have, want) = (rd_bits(at), feed.q[k][i].map(f32::to_bits));
            let size = have
                .iter()
                .map(|b| f32::from_bits(*b))
                .map(|v| v * v)
                .sum::<f32>();
            if have == want {
                E_ALREADY.fetch_add(1, Ordering::Relaxed);
                already += 1;
            } else if have == [u32::MAX; 4] {
                E_NONE.fetch_add(1, Ordering::Relaxed);
            } else if !(0.9..1.1).contains(&size) {
                E_ODD.fetch_add(1, Ordering::Relaxed);
                E_ODD_KIND[odd_kind(size)].fetch_add(1, Ordering::Relaxed);
                E_ODD_BONE[i].fetch_add(1, Ordering::Relaxed);
            } else {
                if let (1, false, Some(skel)) = (i, other, animated) {
                    hinge_sample(k, skel, have.map(f32::from_bits));
                }
                wr_q16(at, feed.q[k][i]);
                wrote += 1;
            }
        }
    }
    // 0.9.84: the forearms' roll bones too.
    let (rw, ra) = roll_feed(frame, map, now);
    wrote += rw;
    already += ra;
    if wrote > 0 {
        E_FED.fetch_add(1, Ordering::Relaxed);
        E_WROTE.fetch_add(wrote, Ordering::Relaxed);
        if other {
            E_LAYER_WROTE.fetch_add(wrote, Ordering::Relaxed);
        }
    }
    (wrote, already)
}

/// Which kind of no turn a value of squared length `size` is ([`E_ODD_KIND`], 1 to 4).
fn odd_kind(size: f32) -> usize {
    if size < 0.5 {
        1
    } else if size < 0.9 {
        2
    } else if (1.1..2.0).contains(&size) {
        3
    } else {
        4
    }
}

/// The early feed's kind (0.9.37, Ctrl+Alt+U; kinds since 0.9.39). Turning it on puts
/// the detour in the first time (from the home thread). The text says how it went, for the
/// log; turning it off or to another kind says the counts so far and starts them again.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn set_early(kind: u32) -> String {
    let was = EARLY.load(Ordering::Relaxed);
    if kind == EARLY_OFF {
        EARLY.store(EARLY_OFF, Ordering::Relaxed);
        return format!("off{}{}{}", early_note(), stages_note(), hinge_note());
    }
    if was == kind && SOLVE.installed() {
        return format!("{} already", early_name(kind));
    }
    let before = if was != EARLY_OFF {
        format!("{}{}{}", early_note(), stages_note(), hinge_note())
    } else {
        String::new()
    };
    for c in [
        &E_CALLS,
        &E_FED,
        &E_WROTE,
        &E_ALREADY,
        &E_NONE,
        &E_ODD,
        &E_STALE,
        &E_OTHER_MAP,
        &E_POSE_FRAME,
        &E_LAYER_WROTE,
    ]
    .into_iter()
    .chain(&E_ODD_KIND)
    .chain(&E_ODD_BONE)
    {
        c.store(0, Ordering::Relaxed);
    }
    STAGE_LOST.store(0, Ordering::Relaxed);
    for stage in &STAGE_N {
        for n in stage {
            n.store(0, Ordering::Relaxed);
        }
    }
    match SOLVE.install(solve_detour as *const () as usize) {
        Ok(how) => {
            EARLY.store(kind, Ordering::Relaxed);
            format!("{} ({how}){before}", early_name(kind))
        }
        Err(e) => format!("NOT on: {e}"),
    }
}

/// A kind of the early feed, for the log.
fn early_name(kind: u32) -> &'static str {
    match kind {
        EARLY_OFF => "off",
        EARLY_MAIN => "on, main frames only",
        _ => "on, all layers",
    }
}

/// The early feed's kind now.
pub fn early_kind() -> u32 {
    EARLY.load(Ordering::Relaxed)
}

/// The kind the early feed's key goes to from `kind`: all layers, off, main frames only, and
/// round again.
pub fn early_next(kind: u32) -> u32 {
    match kind {
        EARLY_ALL => EARLY_OFF,
        EARLY_OFF => EARLY_MAIN,
        _ => EARLY_ALL,
    }
}

/// The early feed that goes on by itself when the arms start to be posed here (the settings
/// `arm_early`, on, and `arm_early_layers`, on: the game's other animation layers get the arm
/// too). Turning `arm_early` off turns the feed off at once; a change of kind is taken at once
/// while the feed is on.
pub fn set_early_wanted(on: bool, layers: bool) {
    let kind = match (on, layers) {
        (false, _) => EARLY_OFF,
        (true, false) => EARLY_MAIN,
        (true, true) => EARLY_ALL,
    };
    let was = EARLY_WANTED.swap(kind, Ordering::Relaxed);
    if kind == EARLY_OFF || (was != kind && EARLY.load(Ordering::Relaxed) != EARLY_OFF) {
        EARLY.store(kind, Ordering::Relaxed);
    }
}

/// The early feed on if the setting wants it (see [`set_early_wanted`]); for the log.
///
/// # Safety
/// As [`set_early`].
pub unsafe fn start_early() -> String {
    let kind = EARLY_WANTED.load(Ordering::Relaxed);
    if kind == EARLY_OFF {
        return String::from("off (arm_early = false)");
    }
    set_early(kind)
}

/// For the log: the early feed and its counts.
pub fn early_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    format!(
        " | early feed ({}; detour {}): {} solver contexts for the player, {} fed ({} turns written, {} there already, {} bones with no turn in the frame, {} values that are no turn ({} not at a turn's place; squared length under 0.5: {}, to 0.9: {}, 1.1 to 2: {}, more or none: {}; upper arm {}, forearm {}, hand {}), {} no fresh arm, {} with another map ({} turns written there), {} on the last pose call's frame); pose calls for the player {}",
        early_name(l(&EARLY)),
        if SOLVE.installed() { "in" } else { "not in" },
        l(&E_CALLS),
        l(&E_FED),
        l(&E_WROTE),
        l(&E_ALREADY),
        l(&E_NONE),
        l(&E_ODD),
        l(&E_ODD_KIND[0]),
        l(&E_ODD_KIND[1]),
        l(&E_ODD_KIND[2]),
        l(&E_ODD_KIND[3]),
        l(&E_ODD_KIND[4]),
        l(&E_ODD_BONE[0]),
        l(&E_ODD_BONE[1]),
        l(&E_ODD_BONE[2]),
        l(&E_STALE),
        l(&E_OTHER_MAP),
        l(&E_LAYER_WROTE),
        l(&E_POSE_FRAME),
        l(&MINE)
    )
}

/// Whether arm `k` (0 left, 1 right) was posed here at the last pose call, not long before `now`.
/// The hand the game holds the player's gun in: the right (1), in a vehicle the left (0).
static GUN_HAND: AtomicUsize = AtomicUsize::new(1);

/// 0.9.192: where the game last had each hand while it was the game's own (the ped's axes).
static OWN_HAND: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];

pub fn own_hands() -> [Vec3; 2] {
    [0, 1].map(|k: usize| load3(&OWN_HAND[k]))
}

/// Another vehicle: where the hands were in the last one says nothing of this one's wheel.
pub fn forget_own_hands() {
    for h in &OWN_HAND {
        store3(h, Vec3::new(f32::NAN, f32::NAN, f32::NAN));
    }
}

pub fn gun_hand() -> usize {
    GUN_HAND.load(Ordering::Relaxed)
}

pub fn set_gun_hand(k: usize) {
    GUN_HAND.store(k.min(1), Ordering::Relaxed);
}

/// (0.9.223) The game's own hand, for carhands.rs: where it is and how it points.
fn tell_car(k: usize, arm: &Arm, x: Xform, now: u64) {
    if arm.rest_axes_ok != 0 {
        let a = arm.rest_axes;
        crate::carhands::game_hand(
            k,
            crate::carhands::Hold {
                at: x.t,
                along: rotate(x.q, Vec3::new(a[0], a[1], a[2])),
                thumb: rotate(x.q, Vec3::new(a[3], a[4], a[5])),
            },
            now,
        );
    }
}

fn arm_posed(k: usize, now: u64) -> bool {
    FEED.read().is_some_and(|f| {
        f.on[k] != 0 && f.time_us != 0 && now.saturating_sub(f.time_us) < FEED_FRESH_US
    })
}

/// How far up a line from `start` to `end` points (1 straight up, -1 straight down), if it has
/// a length.
fn line_up(start: [f32; 3], end: [f32; 3]) -> Option<f32> {
    let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let len = libm::sqrtf(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    (len.is_finite() && len > 1.0e-3).then(|| d[2] / len)
}

/// A ped's axes in the world (right, ahead, up) and its place, from the entity: three rows of
/// four at [`ENTITY_AXES`], then the place with its cells of 32 m in the last four bytes.
unsafe fn ped_axes(ped: usize) -> Option<([Vec3; 3], Vec3)> {
    if !plausible(ped) {
        return None;
    }
    let row = |i: usize| {
        Vec3::new(
            rd::<f32>(ped + ENTITY_AXES + 16 * i),
            rd::<f32>(ped + ENTITY_AXES + 16 * i + 4),
            rd::<f32>(ped + ENTITY_AXES + 16 * i + 8),
        )
    };
    let rows = [row(0), row(1), row(2)];
    let at = ped + ENTITY_PLACE;
    let place = Vec3::new(
        rd::<f32>(at) + 32.0 * f32::from(rd::<i16>(at + 12)),
        rd::<f32>(at + 4) + 32.0 * f32::from(rd::<i16>(at + 14)),
        rd::<f32>(at + 8),
    );
    axes_ok(&rows, place).then_some((rows, place))
}

/// Whether three rows are a turn (unit length, square to each other) and the place is a number.
fn axes_ok(rows: &[Vec3; 3], place: Vec3) -> bool {
    place.is_finite()
        && rows
            .iter()
            .all(|r| r.is_finite() && (0.98..1.02).contains(&r.length()))
        && rows[0].dot(rows[1]).abs() < 0.02
        && rows[0].dot(rows[2]).abs() < 0.02
        && rows[1].dot(rows[2]).abs() < 0.02
}

/// A point of the world among the ped's bones.
fn to_body(rows: &[Vec3; 3], place: Vec3, p: Vec3) -> Vec3 {
    let d = p - place;
    Vec3::new(d.dot(rows[0]), d.dot(rows[1]), d.dot(rows[2]))
}

/// A point among the ped's bones in the world.
fn to_world(rows: &[Vec3; 3], place: Vec3, o: Vec3) -> Vec3 {
    place + rows[0] * o.x + rows[1] * o.y + rows[2] * o.z
}

/// The turn whose three axes are `axes` (so that [`rotate`] takes x, y, z to them).
pub fn quat_of(axes: &[Vec3; 3]) -> [f32; 4] {
    let (m00, m01, m02) = (axes[0].x, axes[1].x, axes[2].x);
    let (m10, m11, m12) = (axes[0].y, axes[1].y, axes[2].y);
    let (m20, m21, m22) = (axes[0].z, axes[1].z, axes[2].z);
    let trace = m00 + m11 + m22;
    if trace > 0.0 {
        let s = libm::sqrtf(trace + 1.0) * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, s / 4.0]
    } else if m00 > m11 && m00 > m22 {
        let s = libm::sqrtf(1.0 + m00 - m11 - m22) * 2.0;
        [s / 4.0, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = libm::sqrtf(1.0 + m11 - m00 - m22) * 2.0;
        [(m01 + m10) / s, s / 4.0, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = libm::sqrtf(1.0 + m22 - m00 - m11) * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, s / 4.0, (m10 - m01) / s]
    }
}

/// A gun's record (turn, place in the world) that rides on the hand posed here (`mine`), as it
/// would be riding the same way on the game's own hand (`game`).
fn record_on_game_hand(
    rows: &[Vec3; 3],
    place: Vec3,
    game: &[f32; 7],
    mine: &[f32; 7],
    q: [f32; 4],
    p: Vec3,
) -> ([f32; 4], Vec3) {
    // Among the bones: from the hand posed here to the game's. In the world: the same, through
    // the ped's turn.
    let among = qmul(hand_of(game).0, conj(hand_of(mine).0));
    let ped = quat_of(rows);
    let world = qmul(ped, qmul(among, conj(ped)));
    let q2 = qmul(world, q);
    let n = libm::sqrtf(q2.iter().map(|v| v * v).sum::<f32>());
    (q2.map(|v| v / n), hand_move(rows, place, mine, game, p))
}

/// The detour of the function that keeps a weapon's muzzle record ([`RECORD_RVA`]): the game's
/// own, then the player's gun's record is looked at (and changed, see [`record_seen`]).
unsafe extern "system" fn record_detour(weapon: usize) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    let orig = RECORD.original();
    let out = if orig != 0 {
        let f: RecordFn = core::mem::transmute::<usize, RecordFn>(orig);
        f(weapon)
    } else {
        0
    };
    let mode = RECORD_MODE.load(Ordering::Relaxed);
    if mode != 0
        && HAND_AIM.load(Ordering::Relaxed) != 0
        && plausible(weapon)
        && rd::<u8>(weapon + REC_VALID) == 1
    {
        record_seen(weapon, mode);
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    out
}

/// The line of a gun whose barrels hang open (turn, place in the world), lifted back to where it
/// is with them shut. `None`: they are shut.
unsafe fn record_untipped(entity: usize, q: [f32; 4], p: Vec3) -> Option<([f32; 4], Vec3)> {
    if !crate::magazine::is_tipped(entity) {
        return None;
    }
    let (er, ep) = ped_axes(entity)?;
    let d = rotate(q, Vec3::new(1.0, 0.0, 0.0));
    let fwd = Vec3::new(d.dot(er[0]), d.dot(er[1]), d.dot(er[2]));
    let (lift, hinge) = crate::magazine::untip(entity, fwd)?;
    let gun = quat_of(&er);
    let q2 = qmul(gun, qmul(lift, qmul(conj(gun), q)));
    let n = libm::sqrtf(q2.iter().map(|v| v * v).sum::<f32>());
    let p2 = to_world(&er, ep, hinge + rotate(lift, to_body(&er, ep, p) - hinge));
    R_LIFTED.fetch_add(1, Ordering::Relaxed);
    (n > 0.5 && p2.is_finite()).then(|| (q2.map(|v| v / n), p2))
}

/// A weapon's record just written: if it is by the player's hands (posed here not long ago), it
/// is the player's gun's. Where it starts and points goes to the counts and is kept as the
/// gun's real line; with [`RECORD_FAKE`] and the gun on the hand posed here, the record is made
/// what it would be with the gun in the game's own hand.
unsafe fn record_seen(weapon: usize, mode: u32) {
    let now = viper_rt::sys::now_us();
    let Some(h) = HANDS
        .read()
        .filter(|h| h.time_us != 0 && now.saturating_sub(h.time_us) < FEED_FRESH_US)
    else {
        return;
    };
    let at = weapon + REC_PLACE;
    let cells = (f32::from(rd::<i16>(at + 12)), f32::from(rd::<i16>(at + 14)));
    let p = Vec3::new(
        rd::<f32>(at) + 32.0 * cells.0,
        rd::<f32>(at + 4) + 32.0 * cells.1,
        rd::<f32>(at + 8),
    );
    let q = rd_x(weapon + REC_TURN).q;
    if !p.is_finite() || !(0.98..1.02).contains(&q.iter().map(|v| v * v).sum::<f32>()) {
        return;
    }
    // (0.9.206) From here on as if its barrels did not hang open (barrels.rs): with their line off
    // the hand the gun was not seen in it any more, was drawn shut again and could fire.
    let (q, p) = record_untipped(rd::<usize>(weapon + REC_ENTITY), q, p).unwrap_or((q, p));
    let Some((rows, place)) = ped_axes(PLAYER.load(Ordering::Relaxed)) else {
        return;
    };
    let o = to_body(&rows, place, p);
    let (hg, hm) = (hand_of(&h.game), hand_of(&h.mine));
    let (far_g, far_m) = ((o - hg.1).length(), (o - hm.1).length());
    // A long gun's muzzle is further than that from the hand that holds it, but its barrel's
    // line passes by that hand (0.9.66).
    let d0 = rotate(q, Vec3::new(1.0, 0.0, 0.0));
    let on_line = gun_on_hand_line(
        o,
        Vec3::new(d0.dot(rows[0]), d0.dot(rows[1]), d0.dot(rows[2])),
        hm.1,
    );
    if !(far_g < REC_NEAR_M || far_m < REC_NEAR_M || on_line) {
        return;
    }
    // Only the gun in the hand posed here (agarre5).
    if !gk_held(now, weapon, &rows, place, on_line) {
        return;
    }
    R_NEAR.fetch_add(1, Ordering::Relaxed);
    let d = rotate(q, Vec3::new(1.0, 0.0, 0.0));
    let db = Vec3::new(d.dot(rows[0]), d.dot(rows[1]), d.dot(rows[2]));
    let flat = |a: Vec3, b: Vec3| [a.x, a.y, a.z, b.x, b.y, b.z];
    let seen = [
        flat(in_hand(&h.game, o), rotate(conj(hg.0), db)),
        flat(in_hand(&h.mine, o), rotate(conj(hm.0), db)),
        flat(o, db),
    ];
    let mut st = R_STATS.read().unwrap_or(RecStats::NONE);
    for (k, row) in seen.iter().enumerate() {
        for (i, v) in row.iter().enumerate() {
            if st.n == 0 || *v < st.lo[k][i] {
                st.lo[k][i] = *v;
            }
            if st.n == 0 || *v > st.hi[k][i] {
                st.hi[k][i] = *v;
            }
        }
    }
    st.n += 1;
    R_STATS.write(st);
    // (0.9.193) In a vehicle the gun is in the left hand: its bone is that hand's, and what is
    // learnt of the right hand's hold stays as it is.
    let car = gun_hand() == 0;
    if car {
        car_gun_seen(rd::<usize>(weapon + REC_ENTITY), &rows, place, o, db);
    } else {
        att_seen(o, db, &h.mine);
    }
    // The gun in the hand posed here, for two-handed weapons ([`gun_in_hand`]).
    let (gs, gd) = (in_hand(&h.mine, o), rotate(conj(hm.0), db));
    if !car && gs.is_finite() && gd.is_finite() && on_line {
        GUN_MINE.write(GunMine {
            time_us: now,
            start: [gs.x, gs.y, gs.z],
            dir: [gd.x, gd.y, gd.z],
        });
    }
    // The same line in the weapon entity's own axes (the entity is the weapon's at +0x340).
    let entity = rd::<usize>(weapon + REC_ENTITY);
    let (entity, off, fwd) = match ped_axes(entity) {
        Some((er, ep)) => (
            entity,
            to_body(&er, ep, p),
            Vec3::new(d.dot(er[0]), d.dot(er[1]), d.dot(er[2])),
        ),
        None => (0, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0)),
    };
    if !car {
        gh_entity(now, weapon, &rows, place, db);
    }
    // The grip check: the weapon's entity (what is drawn) in the hand posed here.
    if GC_ON.load(Ordering::Relaxed) && on_line && crate::reload::armed(now) {
        if let Some((er, ep)) = ped_axes(rd::<usize>(weapon + REC_ENTITY)) {
            let (hq, ht) = hand_of(&h.mine);
            let pos = rotate(conj(hq), to_body(&rows, place, ep) - ht);
            let ax = [0, 1, 2].map(|i| {
                rotate(
                    conj(hq),
                    Vec3::new(er[i].dot(rows[0]), er[i].dot(rows[1]), er[i].dot(rows[2])),
                )
            });
            gc_gun(now, pos, ax);
        }
    }
    REAL.write(Real {
        time_us: now,
        start: [p.x, p.y, p.z],
        dir: [d.x, d.y, d.z],
        entity,
        off: [off.x, off.y, off.z],
        fwd: [fwd.x, fwd.y, fwd.z],
    });
    if mode == RECORD_FAKE && (far_m < HAND_TO_MUZZLE_M || on_line) {
        let (q2, p2) = record_on_game_hand(&rows, place, &h.game, &h.mine, q, p);
        if p2.is_finite() && q2.iter().all(|v| v.is_finite()) {
            wr_q16(weapon + REC_TURN, q2);
            core::ptr::write_volatile(at as *mut f32, p2.x - 32.0 * cells.0);
            core::ptr::write_volatile((at + 4) as *mut f32, p2.y - 32.0 * cells.1);
            core::ptr::write_volatile((at + 8) as *mut f32, p2.z);
            R_FAKED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The weapon's bone of the right hand is learnt from the gun: the bone below the hand whose
/// own x axis the gun's record points along (arma4, arma5: bone 365, which the game turns
/// inside the hand while aiming; the "ph_r_hand" bone it is not). Records that agree, to learn.
const GUN_HITS_TO_LEARN: u32 = 10;
static GUN_HITS: [AtomicU32; ATT_MAX] = [const { AtomicU32::new(0) }; ATT_MAX];
/// The bone learnt (u32::MAX: none yet) and its id in the skeleton's data.
static GUN_BONE: AtomicU32 = AtomicU32::new(u32::MAX);
static GUN_ID: AtomicU32 = AtomicU32::new(0);
/// The right hand's weapon bone's id (bone 365 of the player, learnt in arma6).
const GUN_BONE_ID: u32 = 0x7D17_7861;
/// 0.9.193: the same of the left hand, which holds the gun in a vehicle.
static CAR_BONE: AtomicU32 = AtomicU32::new(u32::MAX);
static CAR_ID: AtomicU32 = AtomicU32::new(0);
/// The gun's direction in the hand's axes as the rest pose places that bone, for the log (f32).
static GUN_REST_X: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Per hand: the weapon's bone, its parent, and where it is in the hand's axes in the rest pose
/// (turn, place); `ok` 0: not found.
#[derive(Clone, Copy)]
struct Grip {
    skel: usize,
    ok: [u32; 2],
    bone: [u16; 2],
    parent: [u16; 2],
    q: [[f32; 4]; 2],
    t: [[f32; 3]; 2],
}

impl Grip {
    const NONE: Grip = Grip {
        skel: 0,
        ok: [0; 2],
        bone: [0; 2],
        parent: [0; 2],
        q: [[0.0, 0.0, 0.0, 1.0]; 2],
        t: [[0.0; 3]; 2],
    };
}

static GRIP: Seq<Grip> = Seq::new(Grip::NONE);
/// For the log: how far (degrees) the live fingers' axes of each hand were from the rest
/// pose's, most and at the last look (agarre9).
static AXES_OFF: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static AXES_NOW: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// For the log: weapons' bones put back where the rest pose has them in the hand, per hand.
static GRIP_SET: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// How far (degrees) the game had turned the right hand's weapon bone away from that, most.
static GRIP_OFF_DEG: AtomicU32 = AtomicU32::new(0);

/// Learns bone `b` as the weapon's bone of hand `k` (`hand`) of skeleton `skel` (`n` bones):
/// where the rest pose has it in the hand, and its parent. `false`: not usable.
unsafe fn grip_learn(skel: usize, n: usize, k: usize, hand: usize, b: usize) -> bool {
    let Some((locals, parents)) = rest_locals(skel, n) else {
        return false;
    };
    let rest = objects_from(&locals, &parents);
    let parent = parents.get(b).copied().unwrap_or(-1);
    let (Some(Some(h)), Some(Some(x))) = (rest.get(hand), rest.get(b)) else {
        return false;
    };
    if !(0..n as i32).contains(&parent) {
        return false;
    }
    let t = rotate(conj(h.q), x.t - h.t);
    let Some(q) = unit_q(qmul(conj(h.q), x.q)).filter(|_| t.is_finite() && t.length() < 0.3) else {
        return false;
    };
    let mut g = GRIP.read().filter(|g| g.skel == skel).unwrap_or(Grip::NONE);
    g.skel = skel;
    g.ok[k] = 1;
    g.bone[k] = b as u16;
    g.parent[k] = parent as u16;
    g.q[k] = q;
    g.t[k] = [t.x, t.y, t.z];
    GRIP.write(g);
    let (bone_note, id_note) = if k == 1 {
        let x_dir = rotate(q, Vec3::new(1.0, 0.0, 0.0));
        for (slot, v) in GUN_REST_X.iter().zip([x_dir.x, x_dir.y, x_dir.z]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        (&GUN_BONE, &GUN_ID)
    } else {
        (&CAR_BONE, &CAR_ID)
    };
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize;
    if plausible(data) && b < primary {
        let bones: usize = rd(data + nm::SKEL_DATA_BONES);
        let at = bones + b * nm::BONE_DATA_STRIDE + nm::BONE_DATA_ID_OFF;
        if plausible(bones) && readable(at, 4) {
            id_note.store(rd::<u32>(at), Ordering::Relaxed);
        }
    }
    bone_note.store(b as u32, Ordering::Relaxed);
    true
}

/// Whether a gun's barrel (muzzle `o`, pointing `dir`, among the body's bones) is held by the
/// hand at `hand`: the hand 5 cm to 1.1 m behind the muzzle, within 12 cm of the barrel's line.
/// A gun slung on the back or holstered is not (dosmanos2: its record came near the hands).
fn gun_on_hand_line(o: Vec3, dir: Vec3, hand: Vec3) -> bool {
    let v = hand - o;
    let along = v.dot(dir);
    (-1.1..-0.05).contains(&along) && (v - dir * along).length() < 0.12
}

/// The player's gun in the axes of the right hand posed here (from the muzzle record): where
/// its muzzle is and where it points, and when (for two-handed weapons, 0.9.59).
#[derive(Clone, Copy)]
struct GunMine {
    time_us: u64,
    start: [f32; 3],
    dir: [f32; 3],
}

static GUN_MINE: Seq<GunMine> = Seq::new(GunMine {
    time_us: 0,
    start: [0.0; 3],
    dir: [0.0; 3],
});

/// The gun in the player's right hand, in that hand's frame from its fingers (x along them, y
/// to the thumb's side, z their cross) from the wrist; `None`: no gun seen there lately, or the
/// hand's fingers not told yet.
pub fn gun_in_hand() -> Option<crate::twohand::Gun> {
    let now = viper_rt::sys::now_us();
    if !crate::reload::armed(now) || gun_hand() != 1 {
        return None;
    }
    let g = GUN_MINE
        .read()
        .filter(|g| g.time_us != 0 && now.saturating_sub(g.time_us) < 2 * FEED_FRESH_US)?;
    let k = MINE_AT.read().filter(|k| k.axes_ok[1] != 0)?;
    let a = k.axes[1];
    let f = crate::twohand::frame((Vec3::new(a[0], a[1], a[2]), Vec3::new(a[3], a[4], a[5])))?;
    let to = |v: Vec3| Vec3::new(v.dot(f[0]), v.dot(f[1]), v.dot(f[2]));
    let (start, dir) = (
        Vec3::new(g.start[0], g.start[1], g.start[2]),
        Vec3::new(g.dir[0], g.dir[1], g.dir[2]),
    );
    // The record follows the hand as the game posed it, not this one (dosmanos7: the rifle read
    // along -y in the test): once the gun's bone is learnt, the gun lies along that bone's x as
    // the rest pose has it in the hand, as long as the record says (0.9.71).
    let mut up = None;
    let mut from_bone = 0.0;
    let (start, dir) = match GRIP.read().filter(|g| g.ok[1] != 0) {
        Some(gr) => {
            let ((hq, base), raw) = gh_holds(1, &gr, now, false);
            let x = rotate(hq, Vec3::new(1.0, 0.0, 0.0));
            // (The record's start is in the hand that has no values of the player's.)
            let len = gun_len((start - raw.map_or(base, |r| r.1)).length(), now);
            if x.is_finite() && len.is_finite() && len > 0.05 && len < 1.5 {
                // (The bone's y is the gun's up: seen in the game, 25-12.)
                up = Some(to(rotate(hq, Vec3::new(0.0, 1.0, 0.0))));
                from_bone = len;
                (base + x * len, x)
            } else {
                (start, dir)
            }
        }
        None => (start, dir),
    };
    Some(crate::twohand::Gun {
        muzzle: to(start),
        dir: to(dir),
        up,
        len: from_bone,
    })
}

/// Hand `k`'s goal as given (live or the test's), before two-handed weapons change it: its wrist
/// among the ped's bones and its fingers and thumb's side. `head`: the head bone (the test's
/// goals are around it).
fn given_hand(goals: &Goals, k: usize, now: u64, head: Vec3) -> Option<crate::twohand::Hand> {
    if goals.on[k] == 0 {
        return None;
    }
    if goals.mode == SIM {
        if crate::twohand::mode() == crate::twohand::TEST {
            let h = crate::twohand::test_hands(sim_now(now), gun_in_hand(), crate::twohand::palm());
            return Some(crate::twohand::Hand {
                wrist: head + h[k].0,
                turn: Some(h[k].1),
            });
        }
        return Some(crate::twohand::Hand {
            wrist: head + sim_goal(k, now),
            turn: Some(sim_turn(k, now)),
        });
    }
    let v = |a: [f32; 3]| Vec3::new(a[0], a[1], a[2]);
    Some(crate::twohand::Hand {
        wrist: v(goals.at[k]),
        turn: (goals.turn[k] != 0).then(|| (v(goals.along[k]), v(goals.thumb[k]))),
    })
}

// ---- 0.9.193: the gun in the left hand, in a vehicle ----
//
// The game turns the gun's bone inside its hand to aim it from the window. With the hand where the
// player's is, the gun came out of the fist and did not point where the hand does (seen on
// a real Quest, 2026-12-27). It is kept in the hand like the right one's: the same hold, mirrored.

/// For the log: how the drawn gun sits on that bone (its place, its x and its z), and how far (deg)
/// the game had turned the bone away from the hold, most.
static CAR_SITS: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
static CAR_OFF_DEG: AtomicU32 = AtomicU32::new(0);
/// The skeleton and the bone (xor) that could not be learnt.
static CAR_CANT: AtomicUsize = AtomicUsize::new(0);

/// The gun's bone in the hand's axes: as this mod last wrote it, and as the game last had it.
#[derive(Clone, Copy)]
struct CarRel {
    have: u32,
    wrote: [f32; 7],
    game: [f32; 7],
}
static CAR_REL: Seq<CarRel> = Seq::new(CarRel {
    have: 0,
    wrote: [0.0; 7],
    game: [0.0; 7],
});

/// Is the left hand the one that keeps the gun (in a vehicle; setting `grip_game`)?
pub fn car_holds() -> bool {
    gun_hand() == 0 && GH_ON.load(Ordering::Relaxed)
}

/// Hand `k`'s own directions in its bone's axes (along the fingers, the thumb's side), as the rest
/// pose has them.
pub fn rest_axes(k: usize) -> Option<[f32; 6]> {
    let rig = RIG.read()?;
    let arm = rig.arms.get(k).filter(|a| a.ok != 0)?;
    (arm.rest_axes_ok != 0).then_some(arm.rest_axes)
}

fn flat7(x: Xform) -> [f32; 7] {
    [x.q[0], x.q[1], x.q[2], x.q[3], x.t.x, x.t.y, x.t.z]
}

/// The bone of the player's left hand that weapon hangs from, by the game's own table.
unsafe fn car_bone_of(entity: usize) -> Option<u16> {
    crate::offhand::bone_of(entity, PLAYER.load(Ordering::Relaxed))
}

/// The gun's bone of hand `k` if it is the one that holds the gun in a vehicle, once learnt.
fn car_grip(k: usize, grip: Option<&Grip>, n: u32) -> Option<u16> {
    let g = grip.filter(|_| k == 0 && car_holds())?;
    (g.ok[0] != 0 && u32::from(g.bone[0]) < n).then_some(g.bone[0])
}

/// The gun's bone as the game has it (`bone`, with its hand at `hand`). Where the game did not pose
/// it again it is still as written here: then as the game last had it in the hand.
fn car_game(hand: Xform, bone: Xform) -> Xform {
    let rel = Xform {
        q: qmul(conj(hand.q), bone.q),
        t: rotate(conj(hand.q), bone.t - hand.t),
    };
    let mut kept = CAR_REL.read().unwrap_or(CarRel {
        have: 0,
        wrote: [0.0; 7],
        game: [0.0; 7],
    });
    let (wq, wt) = hand_of(&kept.wrote);
    if kept.have == 2 && turn_deg(rel.q, wq) < 0.5 && (rel.t - wt).length() < 0.002 {
        let (q, t) = hand_of(&kept.game);
        return Xform {
            q: qmul(hand.q, q),
            t: hand.t + rotate(hand.q, t),
        };
    }
    kept.game = flat7(rel);
    kept.have = kept.have.max(1);
    CAR_REL.write(kept);
    bone
}

/// The gun's bone was written at `bone` with the hand at `hand`.
fn car_wrote(hand: Xform, bone: Xform) {
    if let Some(mut kept) = CAR_REL.read().filter(|k| k.have != 0) {
        kept.wrote = flat7(Xform {
            q: qmul(conj(hand.q), bone.q),
            t: rotate(conj(hand.q), bone.t - hand.t),
        });
        kept.have = 2;
        let off = turn_deg(kept.wrote_q(), kept.game_q());
        if off.is_finite() && off > f32::from_bits(CAR_OFF_DEG.load(Ordering::Relaxed)) {
            CAR_OFF_DEG.store(off.to_bits(), Ordering::Relaxed);
        }
        CAR_REL.write(kept);
    }
}

impl CarRel {
    fn wrote_q(&self) -> [f32; 4] {
        hand_of(&self.wrote).0
    }
    fn game_q(&self) -> [f32; 4] {
        hand_of(&self.game).0
    }
}

/// How a hand holds a gun (its bone's turn and place in the hand's axes) as the other hand would:
/// `from`, `to`: the two hands' own axes (along the fingers, then the thumb's side). The gun is the
/// same one, not its mirror image: its barrel and its top are mirrored, its side follows.
fn mirror_hold(q: [f32; 4], t: Vec3, from: &[f32; 6], to: &[f32; 6]) -> Option<([f32; 4], Vec3)> {
    let frame = |a: &[f32; 6]| {
        crate::twohand::frame((Vec3::new(a[0], a[1], a[2]), Vec3::new(a[3], a[4], a[5])))
    };
    let (f, g) = (frame(from)?, frame(to)?);
    let over = |v: Vec3| g[0] * v.dot(f[0]) + g[1] * v.dot(f[1]) - g[2] * v.dot(f[2]);
    let x = unit(over(rotate(q, Vec3::new(1.0, 0.0, 0.0))))?;
    let y = unit(over(rotate(q, Vec3::new(0.0, 1.0, 0.0))))?;
    let z = Vec3::new(
        x.y * y.z - x.z * y.y,
        x.z * y.x - x.x * y.z,
        x.x * y.y - x.y * y.x,
    );
    let (q, t) = (unit_q(quat_of(&[x, y, z]))?, over(t));
    t.is_finite().then_some((q, t))
}

/// How the right hand of the body played holds `hash`: a pistol as measured (hands.rs, 0.9.209:
/// they are not learnt any more), else as learnt, else as the game holds guns.
fn right_hold(body: Option<u32>, hash: u32) -> ([f32; 4], Vec3) {
    if let Some(p) = body.and_then(|b| crate::hands::pistol(b, hash)) {
        if let Some(q) = unit_q(p.q) {
            return (q, Vec3::new(p.t[0], p.t[1], p.t[2]));
        }
    }
    GH.with(|s| {
        s.slots
            .iter()
            .find(|sl| sl.hash == hash && hash != 0)
            .and_then(|sl| sl.learnt())
    })
    .unwrap_or_else(gh_game)
}

/// How the left hand keeps the gun in a vehicle: as the right one holds that weapon
/// ([`right_hold`]), mirrored; the rest pose's if the hands' axes are not known.
fn car_hold(gr: &Grip, right: &Arm, left: &Arm) -> ([f32; 4], Vec3) {
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    let (q, t) = right_hold(crate::hands::ready(), hash);
    let (q, t) = crate::adjust::on_hold(hash, q, t).unwrap_or((q, t));
    (right.rest_axes_ok != 0 && left.rest_axes_ok != 0)
        .then(|| mirror_hold(q, t, &right.rest_axes, &left.rest_axes))
        .flatten()
        .unwrap_or((gr.q[0], Vec3::new(gr.t[0][0], gr.t[0][1], gr.t[0][2])))
}

/// The gun the player holds in a vehicle, at its record (`o` start, `db` direction, among the
/// ped's bones): which of the left hand's bones it hangs from, by the game's table, else the one
/// whose x axis it lies along; and how it sits there, for the log.
unsafe fn car_gun_seen(entity: usize, rows: &[Vec3; 3], place: Vec3, o: Vec3, db: Vec3) {
    let Some(rig) = RIG.read().filter(|r| r.skel != 0 && r.arms[0].ok != 0) else {
        return;
    };
    let skel = rig.skel;
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize;
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let arm = &rig.arms[0];
    let hand = usize::from(arm.hand);
    if n == 0 || n as u32 != rig.bones || !plausible(buf) || hand >= n {
        return;
    }
    let object = |i: usize| buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE;
    let below = &arm.below_hand[..usize::from(arm.n_hand).min(MAX_DESC)];
    let own = |b: &usize| *b < n && *b != hand;
    let told = car_bone_of(entity)
        .filter(|b| below.contains(b))
        .map(usize::from)
        .filter(own);
    // (Another weapon may hang from another bone of the hand: learnt anew then.)
    let known = GRIP
        .read()
        .filter(|g| g.skel == skel && g.ok[0] != 0)
        .map(|g| usize::from(g.bone[0]))
        .filter(|b| told.is_none_or(|t| t == *b));
    let bone = match known {
        Some(b) => b,
        None => {
            let found = told.or_else(|| {
                below.iter().map(|b| usize::from(*b)).filter(own).find(|b| {
                    let x = rd_x(object(*b));
                    let (a, d) = (rotate(conj(x.q), o - x.t), rotate(conj(x.q), db));
                    *b < ATT_MAX
                        && d.x > 0.9995
                        && a.length() < 0.4
                        && GUN_HITS[*b].fetch_add(1, Ordering::Relaxed) + 1 >= GUN_HITS_TO_LEARN
                })
            });
            // One try for each bone: a bone that can't be learnt stays so.
            let Some(b) = found.filter(|b| CAR_CANT.load(Ordering::Relaxed) != skel ^ *b) else {
                return;
            };
            if !grip_learn(skel, n, 0, hand, b) {
                CAR_CANT.store(skel ^ b, Ordering::Relaxed);
                return;
            }
            b
        }
    };
    if bone >= n {
        return;
    }
    let Some((er, ep)) = ped_axes(entity) else {
        return;
    };
    let x = rd_x(object(bone));
    let on = |v: Vec3| {
        let v = Vec3::new(v.dot(rows[0]), v.dot(rows[1]), v.dot(rows[2]));
        rotate(conj(x.q), v)
    };
    let p = rotate(conj(x.q), to_body(rows, place, ep) - x.t);
    let (ex, ez) = (on(er[0]), on(er[2]));
    let v = [p.x, p.y, p.z, ex.x, ex.y, ex.z, ez.x, ez.y, ez.z];
    for (slot, v) in CAR_SITS.iter().zip(v) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// For the log: the gun in the left hand.
fn car_note() -> String {
    let b = CAR_BONE.load(Ordering::Relaxed);
    if b == u32::MAX {
        return String::from(" | the gun's bone of the left hand (vehicles): not learnt yet");
    }
    let v = |i: usize| f32::from_bits(CAR_SITS[i].load(Ordering::Relaxed));
    format!(
        " | the gun's bone of the left hand (vehicles): bone {b} (id {:#010x}); kept in the hand {} times, the game had turned it away by at most {:.0} degrees; the drawn gun sits on it at [{:.3}, {:.3}, {:.3}] x [{:.2}, {:.2}, {:.2}] z [{:.2}, {:.2}, {:.2}]",
        CAR_ID.load(Ordering::Relaxed),
        GRIP_SET[0].load(Ordering::Relaxed),
        f32::from_bits(CAR_OFF_DEG.load(Ordering::Relaxed)),
        v(0), v(1), v(2), v(3), v(4), v(5), v(6), v(7), v(8)
    )
}

/// For the log: the weapons' bones put back in the hands.
fn grip_note() -> String {
    let b = GUN_BONE.load(Ordering::Relaxed);
    let x = |i: usize| f32::from_bits(GUN_REST_X[i].load(Ordering::Relaxed));
    let learnt = if b == u32::MAX {
        String::from("not learnt yet")
    } else {
        format!(
            "bone {b} (id {:#010x}), the gun along [{:.3}, {:.3}, {:.3}] in the hand as the rest pose has it",
            GUN_ID.load(Ordering::Relaxed),
            x(0),
            x(1),
            x(2)
        )
    };
    format!(
        " | the gun's bone of the right hand: {learnt}; kept in the hand as in the rest pose {} times, the game had turned it away by at most {:.0} degrees",
        GRIP_SET[1].load(Ordering::Relaxed),
        f32::from_bits(GRIP_OFF_DEG.load(Ordering::Relaxed))
    )
}

/// Bones looked at for the one the gun rides on (0.9.52).
const ATT_MAX: usize = 1024;
/// The skeleton those counts are of, and the looks counted.
static ATT_SKEL: AtomicUsize = AtomicUsize::new(0);
static ATT_N: AtomicU32 = AtomicU32::new(0);
/// Per bone: where the gun's record starts and points in that bone's axes, lowest and highest.
static ATT_LO: [[AtomicU32; 6]; ATT_MAX] = [const { [const { AtomicU32::new(0) }; 6] }; ATT_MAX];
static ATT_HI: [[AtomicU32; 6]; ATT_MAX] = [const { [const { AtomicU32::new(0) }; 6] }; ATT_MAX];
/// The right hand when the gun's record is written against the hand as written here: looks,
/// those moved over 1 cm or 3 degrees, and the most (m, degrees; f32 bits).
static DRIFT_N: AtomicU32 = AtomicU32::new(0);
static DRIFT_BIG: AtomicU32 = AtomicU32::new(0);
static DRIFT_M: AtomicU32 = AtomicU32::new(0);
static DRIFT_DEG: AtomicU32 = AtomicU32::new(0);

/// Degrees between two turns.
fn turn_deg(a: [f32; 4], b: [f32; 4]) -> f32 {
    let d = a
        .iter()
        .zip(&b)
        .map(|(x, y)| x * y)
        .sum::<f32>()
        .abs()
        .min(1.0);
    2.0 * libm::acosf(d) * 180.0 / core::f32::consts::PI
}

/// Which of the player's bones does the gun ride on? The record (`o` start, `db` direction,
/// among the body's bones) in each bone's axes as the bones are now: the bone it rides on keeps
/// it the same. And did the right hand move after it was written here (`mine`)?
unsafe fn att_seen(o: Vec3, db: Vec3, mine: &[f32; 7]) {
    let Some(rig) = RIG.read() else { return };
    let skel = rig.skel;
    if skel == 0 {
        return;
    }
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize;
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || n as u32 != rig.bones || !plausible(buf) {
        return;
    }
    let object = |i: usize| buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE;
    let hand = usize::from(rig.arms[1].hand);
    if rig.arms[1].ok != 0 && hand < n {
        let x = rd_x(object(hand));
        let (q, t) = hand_of(mine);
        let (m, deg) = ((x.t - t).length(), turn_deg(x.q, q));
        if m.is_finite() && deg.is_finite() {
            DRIFT_N.fetch_add(1, Ordering::Relaxed);
            if m > 0.01 || deg > 3.0 {
                DRIFT_BIG.fetch_add(1, Ordering::Relaxed);
            }
            if m > f32::from_bits(DRIFT_M.load(Ordering::Relaxed)) {
                DRIFT_M.store(m.to_bits(), Ordering::Relaxed);
            }
            if deg > f32::from_bits(DRIFT_DEG.load(Ordering::Relaxed)) {
                DRIFT_DEG.store(deg.to_bits(), Ordering::Relaxed);
            }
        }
    }
    // The gun's bone by its id first (0.9.70): the one arma6 learnt with the pistol. The rifle's
    // record never lined up with a bone's x axis (dosmanos6), so the game turned it in the hand.
    if rig.arms[1].ok != 0 && GRIP.read().map_or(true, |g| g.skel != skel || g.ok[1] == 0) {
        let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
        let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize;
        let bones: usize = if plausible(data) {
            rd(data + nm::SKEL_DATA_BONES)
        } else {
            0
        };
        if plausible(bones) {
            let below = &rig.arms[1].below_hand[..usize::from(rig.arms[1].n_hand).min(MAX_DESC)];
            for b in below
                .iter()
                .map(|b| usize::from(*b))
                .filter(|b| *b < n.min(primary))
            {
                let at = bones + b * nm::BONE_DATA_STRIDE + nm::BONE_DATA_ID_OFF;
                if readable(at, 4)
                    && rd::<u32>(at) == GUN_BONE_ID
                    && grip_learn(skel, n, 1, hand, b)
                {
                    break;
                }
            }
        }
    }
    // The gun's bone: the one below the hand whose own x axis the record points along.
    if rig.arms[1].ok != 0 && GRIP.read().map_or(true, |g| g.skel != skel || g.ok[1] == 0) {
        let below = &rig.arms[1].below_hand[..usize::from(rig.arms[1].n_hand).min(MAX_DESC)];
        for b in below
            .iter()
            .map(|b| usize::from(*b))
            .filter(|b| *b < n.min(ATT_MAX))
        {
            let x = rd_x(object(b));
            let (a, d) = (rotate(conj(x.q), o - x.t), rotate(conj(x.q), db));
            if d.x > 0.9995 && a.length() < 0.4 {
                let hits = GUN_HITS[b].fetch_add(1, Ordering::Relaxed) + 1;
                if hits >= GUN_HITS_TO_LEARN && grip_learn(skel, n, 1, hand, b) {
                    break;
                }
            }
        }
    }
    let first =
        ATT_SKEL.swap(skel, Ordering::Relaxed) != skel || ATT_N.load(Ordering::Relaxed) == 0;
    if first {
        ATT_N.store(0, Ordering::Relaxed);
    }
    for i in 0..n.min(ATT_MAX) {
        let x = rd_x(object(i));
        let (a, d) = (rotate(conj(x.q), o - x.t), rotate(conj(x.q), db));
        let v = [a.x, a.y, a.z, d.x, d.y, d.z];
        if !v.iter().all(|v| v.is_finite()) {
            continue;
        }
        for (k, val) in v.into_iter().enumerate() {
            let (lo, hi) = (&ATT_LO[i][k], &ATT_HI[i][k]);
            if first || val < f32::from_bits(lo.load(Ordering::Relaxed)) {
                lo.store(val.to_bits(), Ordering::Relaxed);
            }
            if first || val > f32::from_bits(hi.load(Ordering::Relaxed)) {
                hi.store(val.to_bits(), Ordering::Relaxed);
            }
        }
    }
    ATT_N.fetch_add(1, Ordering::Relaxed);
}

/// For the log: the bones the gun stays most the same on, and the right hand's drift.
fn att_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let mut s = format!(
        " | the right hand when the gun's record is written, against the hand written here: {} looks, moved over 1 cm or 3 degrees {}, most {:.3} m, {:.1} degrees",
        l(&DRIFT_N),
        l(&DRIFT_BIG),
        f(&DRIFT_M),
        f(&DRIFT_DEG)
    );
    let n = l(&ATT_N);
    let rig = RIG.read();
    if n == 0 || rig.is_none() {
        return s;
    }
    let rig = rig.unwrap();
    let bones = (rig.bones as usize).min(ATT_MAX);
    let hand = rig.arms[1].hand;
    let below = &rig.arms[1].below_hand[..usize::from(rig.arms[1].n_hand).min(MAX_DESC)];
    let spread = |i: usize| -> (f32, f32) {
        let r = |k: usize| f(&ATT_HI[i][k]) - f(&ATT_LO[i][k]);
        (r(0).max(r(1)).max(r(2)), r(3).max(r(4)).max(r(5)))
    };
    let mut best: Vec<(f32, usize)> = (0..bones)
        .map(|i| {
            let (m, d) = spread(i);
            (m + 0.3 * d, i)
        })
        .filter(|(v, _)| v.is_finite())
        .collect();
    best.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
    s.push_str(&format!(
        "; the gun's record in each bone's axes over {n} looks, the bones it stays most the same on (place, direction spread):"
    ));
    let tag = |i: usize| {
        if i == usize::from(hand) {
            " (the right hand)"
        } else if below.contains(&(i as u16)) {
            " (below the right hand)"
        } else {
            ""
        }
    };
    for (_, i) in best.iter().take(6) {
        let (m, d) = spread(*i);
        s.push_str(&format!(
            " bone {i}{} {:.3} m {:.3}, there at [{:.3}, {:.3}, {:.3}] pointing [{:.3}, {:.3}, {:.3}];",
            tag(*i),
            m,
            d,
            f(&ATT_LO[*i][0]),
            f(&ATT_LO[*i][1]),
            f(&ATT_LO[*i][2]),
            f(&ATT_LO[*i][3]),
            f(&ATT_LO[*i][4]),
            f(&ATT_LO[*i][5])
        ));
    }
    let h = usize::from(hand);
    if h < bones {
        let (m, d) = spread(h);
        s.push_str(&format!(" the right hand {:.3} m {:.3}", m, d));
    }
    for b in below.iter().map(|b| usize::from(*b)).filter(|b| *b < bones) {
        let (m, d) = spread(b);
        s.push_str(&format!("; below it {b} {:.3} m {:.3}", m, d));
    }
    s
}

/// For the log: the muzzle record's detour and what it saw.
fn record_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mode = ["off", "watch", "fake"][(l(&RECORD_MODE) as usize).min(2)];
    let mut s = format!(
        " | muzzle record (aim_record {mode}; detour {}): {} written by the player's hands, {} made as the game wants them, {} shots given the gun's real line",
        if RECORD.installed() { "in" } else { "not in" },
        l(&R_NEAR),
        l(&R_FAKED),
        l(&V_REAL)
    );
    if let Some(st) = R_STATS.read().filter(|st| st.n != 0) {
        for (k, name) in [
            "in the game's hand's axes",
            "in the axes of the hand posed here",
            "among the ped's bones",
        ]
        .into_iter()
        .enumerate()
        {
            let r = |i: usize| format!("{:.3}..{:.3}", st.lo[k][i], st.hi[k][i]);
            s.push_str(&format!(
                "; {name} it starts at [{}, {}, {}] and points [{}, {}, {}]",
                r(0),
                r(1),
                r(2),
                r(3),
                r(4),
                r(5)
            ));
        }
    }
    s.push_str(&att_note());
    s.push_str(&grip_note());
    s.push_str(&car_note());
    s.push_str(&gh_note());
    s.push_str(&ge_note());
    s.push_str(&gk_note());
    s.push_str(&crate::twohand::note());
    s
}

fn hand_of(h: &[f32; 7]) -> ([f32; 4], Vec3) {
    ([h[0], h[1], h[2], h[3]], Vec3::new(h[4], h[5], h[6]))
}

/// A point among the body's bones in a hand's own axes.
fn in_hand(h: &[f32; 7], o: Vec3) -> Vec3 {
    let (q, t) = hand_of(h);
    rotate(conj(q), o - t)
}

/// A point of the world that rides on the hand as the game posed it (`game`), where it is when
/// it rides the same way on the hand posed here (`mine`); the ped's axes and place as given.
fn hand_move(rows: &[Vec3; 3], place: Vec3, game: &[f32; 7], mine: &[f32; 7], p: Vec3) -> Vec3 {
    let (q, t) = hand_of(mine);
    to_world(
        rows,
        place,
        t + rotate(q, in_hand(game, to_body(rows, place, p))),
    )
}

/// The detour of the function that says where a shot goes ([`VECTOR_RVA`]): for the player,
/// while the right arm is posed here and `hand_aim` is on, the shot is taken from the gun (the
/// game's own way for other peds), and the line the game gives (from its own pose of the gun)
/// goes to where the gun is in the hand posed here; everything else runs as it was.
unsafe extern "system" fn vector_detour(
    ctx: usize,
    start: usize,
    end: usize,
    target: usize,
    a: usize,
    b: usize,
    c: usize,
) -> usize {
    IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
    V_CALLS.fetch_add(1, Ordering::Relaxed);
    let player = PLAYER.load(Ordering::Relaxed);
    let mine = player != 0 && plausible(ctx) && rd::<usize>(ctx + SHOT_PED) == player;
    let mut set = false;
    if mine {
        V_MINE.fetch_add(1, Ordering::Relaxed);
        if HAND_AIM.load(Ordering::Relaxed) != 0 {
            if !arm_posed(GUN_HAND.load(Ordering::Relaxed), viper_rt::sys::now_us()) {
                V_NO_ARM.fetch_add(1, Ordering::Relaxed);
            } else if rd::<u8>(ctx + SHOT_FLAGS) & SHOT_FROM_GUN != 0 {
                V_ALREADY.fetch_add(1, Ordering::Relaxed);
            } else {
                core::ptr::write_volatile(
                    (ctx + SHOT_FLAGS) as *mut u8,
                    rd::<u8>(ctx + SHOT_FLAGS) | SHOT_FROM_GUN,
                );
                set = true;
            }
        }
    }
    let orig = VECTOR.original();
    let out = if orig != 0 {
        let f: VectorFn = core::mem::transmute::<usize, VectorFn>(orig);
        f(ctx, start, end, target, a, b, c)
    } else {
        0
    };
    if set {
        core::ptr::write_volatile(
            (ctx + SHOT_FLAGS) as *mut u8,
            rd::<u8>(ctx + SHOT_FLAGS) & !SHOT_FROM_GUN,
        );
        V_GUN.fetch_add(1, Ordering::Relaxed);
        if out & 0xFF != 0 && plausible(start) && plausible(end) {
            // The game took the line from its own pose of the gun: the same line on the hand
            // posed here.
            let v = |at: usize| Vec3::new(rd::<f32>(at), rd::<f32>(at + 4), rd::<f32>(at + 8));
            let (s, e) = (v(start), v(end));
            let hands = HANDS.read().filter(|h| {
                h.time_us != 0 && viper_rt::sys::now_us().saturating_sub(h.time_us) < FEED_FRESH_US
            });
            match (hands, ped_axes(player)) {
                (Some(h), Some((rows, place))) if s.is_finite() && e.is_finite() => {
                    let (so, eo) = (to_body(&rows, place, s), to_body(&rows, place, e));
                    let (sl, el) = (in_hand(&h.game, so), in_hand(&h.game, eo));
                    let far = (so - hand_of(&h.game).1).length();
                    let along = unit(el - sl).unwrap_or(Vec3::new(0.0, 0.0, 0.0));
                    // With the record made as the game wants it, the line it gave is the game's
                    // own hand's: the gun's real line goes back instead.
                    let real = REAL.read().filter(|r| {
                        RECORD_MODE.load(Ordering::Relaxed) == RECORD_FAKE
                            && r.time_us != 0
                            && viper_rt::sys::now_us().saturating_sub(r.time_us) < FEED_FRESH_US
                    });
                    let moved = real.is_some()
                        || (HAND_MOVE.load(Ordering::Relaxed) != 0 && far < HAND_TO_MUZZLE_M);
                    let (mut s2, mut e2) = (s, e);
                    if let Some(r) = real {
                        s2 = Vec3::new(r.start[0], r.start[1], r.start[2]);
                        e2 = s2 + Vec3::new(r.dir[0], r.dir[1], r.dir[2]) * (e - s).length();
                        V_REAL.fetch_add(1, Ordering::Relaxed);
                    } else if moved {
                        (s2, e2) = (
                            hand_move(&rows, place, &h.game, &h.mine, s),
                            hand_move(&rows, place, &h.game, &h.mine, e),
                        );
                    }
                    if moved {
                        for (at, p) in [(start, s2), (end, e2)] {
                            core::ptr::write_volatile(at as *mut f32, p.x);
                            core::ptr::write_volatile((at + 4) as *mut f32, p.y);
                            core::ptr::write_volatile((at + 8) as *mut f32, p.z);
                        }
                        V_MOVED.fetch_add(1, Ordering::Relaxed);
                    } else if HAND_MOVE.load(Ordering::Relaxed) != 0 {
                        V_FAR.fetch_add(1, Ordering::Relaxed);
                    }
                    let (sm, em) = (in_hand(&h.mine, so), in_hand(&h.mine, eo));
                    let (am, ab) = (
                        unit(em - sm).unwrap_or(Vec3::new(0.0, 0.0, 0.0)),
                        unit(eo - so).unwrap_or(Vec3::new(0.0, 0.0, 0.0)),
                    );
                    let (hg, hm) = (hand_of(&h.game).1, hand_of(&h.mine).1);
                    SHOT.write(Shot {
                        have: SHOT_SERIAL.fetch_add(1, Ordering::Relaxed) + 1,
                        moved: if real.is_some() { 2 } else { u32::from(moved) },
                        game: [s.x, s.y, s.z, e.x, e.y, e.z],
                        out: [s2.x, s2.y, s2.z, e2.x, e2.y, e2.z],
                        hand_m: far,
                        muzzle: [sl.x, sl.y, sl.z],
                        along: [along.x, along.y, along.z],
                        cycle_us: (viper_rt::sys::now_us() % 8_000_000) as u32,
                        body: [so.x, so.y, so.z, ab.x, ab.y, ab.z],
                        hands: [hg.x, hg.y, hg.z, hm.x, hm.y, hm.z],
                        mine: [sm.x, sm.y, sm.z, am.x, am.y, am.z],
                    });
                }
                _ => {
                    V_NO_HANDS.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    if mine {
        if out & 0xFF == 0 {
            V_FAILED.fetch_add(1, Ordering::Relaxed);
        } else if plausible(start) && plausible(end) {
            let line = [
                rd::<f32>(start),
                rd::<f32>(start + 4),
                rd::<f32>(start + 8),
                rd::<f32>(end),
                rd::<f32>(end + 4),
                rd::<f32>(end + 8),
            ];
            for (slot, v) in V_LAST.iter().zip(line) {
                slot.store(v.to_bits(), Ordering::Relaxed);
            }
            if let Some(up) = line_up([line[0], line[1], line[2]], [line[3], line[4], line[5]]) {
                // Kept as thousandths above -1, so that 0 means nothing seen yet.
                let t = ((up + 1.0) * 1000.0) as u32 + 1;
                V_UP[0].fetch_max(t, Ordering::Relaxed);
                if V_UP[1].load(Ordering::Relaxed) == 0 || t < V_UP[1].load(Ordering::Relaxed) {
                    V_UP[1].store(t, Ordering::Relaxed);
                }
            }
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    out
}

/// For the log: one shot taken from the gun.
fn shot_text(shot: &Shot) -> String {
    let (g, o) = (shot.game, shot.out);
    let up = |l: [f32; 6]| line_up([l[0], l[1], l[2]], [l[3], l[4], l[5]]).unwrap_or(0.0);
    let v = |a: &[f32]| format!("[{:.3}, {:.3}, {:.3}]", a[0], a[1], a[2]);
    let far = |a: &[f32], b: &[f32]| {
        libm::sqrtf(
            (a[0] - b[0]) * (a[0] - b[0])
                + (a[1] - b[1]) * (a[1] - b[1])
                + (a[2] - b[2]) * (a[2] - b[2]),
        )
    };
    let t = shot.cycle_us as f32 / 1.0e6;
    format!(
        "at {:.2} s of the test hands' 8 s ({}), {}: the game's line from [{:.2}, {:.2}, {:.2}] to [{:.2}, {:.2}, {:.2}] (up {:.2}); among the ped's bones it starts at {} and points {}; the game's hand at {}, {:.2} m from the start: in its axes the line starts at {} and points {}; the hand posed here at {}, {:.2} m from the start: in its axes the line starts at {} and points {}; the line given back from [{:.2}, {:.2}, {:.2}] to [{:.2}, {:.2}, {:.2}] (up {:.2})",
        t,
        if t < 4.0 { "raised" } else { "in front" },
        ["left as the game gave it", "moved to the hand posed here", "given the gun's real line"][(shot.moved as usize).min(2)],
        g[0],
        g[1],
        g[2],
        g[3],
        g[4],
        g[5],
        up(g),
        v(&shot.body[..3]),
        v(&shot.body[3..]),
        v(&shot.hands[..3]),
        shot.hand_m,
        v(&shot.muzzle),
        v(&shot.along),
        v(&shot.hands[3..]),
        far(&shot.body[..3], &shot.hands[3..]),
        v(&shot.mine[..3]),
        v(&shot.mine[3..]),
        o[0],
        o[1],
        o[2],
        o[3],
        o[4],
        o[5],
        up(o)
    )
}

/// A line for the log when the player has fired from the gun since the last call.
pub fn shot_line() -> Option<String> {
    let shot = SHOT
        .read()
        .filter(|x| x.have != 0 && x.have != SHOT_TOLD.load(Ordering::Relaxed))?;
    SHOT_TOLD.store(shot.have, Ordering::Relaxed);
    Some(format!("vr aim: shot {} {}", shot.have, shot_text(&shot)))
}

/// For the log: the shots' detour and its counts.
fn vector_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let v = |i: usize| f32::from_bits(V_LAST[i].load(Ordering::Relaxed));
    let mut s = format!(
        " | shots (hand_aim {}, hand_move {}; detour {}): {} lines asked for, {} for the player: {} taken from the gun in the hand (flag there already {}, right arm not posed here {}), no line {}",
        if l(&HAND_AIM) != 0 { "on" } else { "off" },
        if l(&HAND_MOVE) != 0 { "on" } else { "off" },
        if VECTOR.installed() { "in" } else { "not in" },
        l(&V_CALLS),
        l(&V_MINE),
        l(&V_GUN),
        l(&V_ALREADY),
        l(&V_NO_ARM),
        l(&V_FAILED)
    );
    if l(&V_UP[0]) != 0 {
        let up = |t: u32| (t as f32 - 1.0) / 1000.0 - 1.0;
        let d = [v(3) - v(0), v(4) - v(1), v(5) - v(2)];
        let len = libm::sqrtf(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        s.push_str(&format!(
            "; last from [{:.2}, {:.2}, {:.2}] to [{:.2}, {:.2}, {:.2}] ({:.1} m, up {:.2}); up between {:.2} and {:.2}",
            v(0),
            v(1),
            v(2),
            v(3),
            v(4),
            v(5),
            len,
            line_up([v(0), v(1), v(2)], [v(3), v(4), v(5)]).unwrap_or(0.0),
            up(l(&V_UP[1])),
            up(l(&V_UP[0]))
        ));
    }
    s.push_str(&format!("; line moved to the hand posed here {} (the game's hand not at the line's start {}, no hands or ped axes {})", l(&V_MOVED), l(&V_FAR), l(&V_NO_HANDS)));
    if let Some(shot) = SHOT.read().filter(|x| x.have != 0) {
        s.push_str("; last one ");
        s.push_str(&shot_text(&shot));
    }
    s
}

/// For the log: the model's detour and its counts.
fn model_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mode = ["leave", "feed", "skip"][(l(&MODEL_MODE) as usize).min(2)];
    let mut s = format!(
        " | the models on the frame (arm_model {mode}; detour {}): {} calls for the player, the arm written first in {} (there already {}, no fresh arm {}, bones with no turn in the frame {}, values that are no turn {}), not run {}; before the pose: the game's values put back {} times, posed from another frame {}; models:",
        if MODEL.installed() { "in" } else { "not in" },
        l(&M_CALLS),
        l(&M_FED),
        l(&M_ALREADY),
        l(&M_STALE),
        l(&M_NONE),
        l(&M_ODD),
        l(&M_SKIPPED),
        l(&M_RESTORED),
        l(&M_OTHER_FRAME)
    );
    for item in M_ITEMS
        .iter()
        .map(|a| a.load(Ordering::Relaxed))
        .filter(|v| *v != 0)
    {
        s.push_str(&format!(" {item:#x}"));
        if !readable(item, 0x80) {
            continue;
        }
        // SAFETY: readable just now; what is read is only printed.
        let (desc, model) = unsafe { (rd::<usize>(item), rd::<usize>(item + 0x18)) };
        if plausible(desc) && readable(desc, 0xE0) {
            // SAFETY: as above.
            let c = unsafe {
                [
                    rd::<u32>(desc + 0x1C),
                    rd::<u32>(desc + 0x5C),
                    rd::<u32>(desc + 0x9C),
                    rd::<u32>(desc + 0xDC),
                ]
            };
            s.push_str(&format!(
                " (inputs: {} from the frame, {} from bones, {} and {} others",
                c[0], c[1], c[2], c[3]
            ));
            if plausible(model) && readable(model, 0x58) {
                // SAFETY: as above.
                let m = unsafe {
                    (
                        rd::<u32>(model + 0x40),
                        rd::<u32>(model + 0x44),
                        rd::<u16>(model + 0x50),
                    )
                };
                s.push_str(&format!("; sizes {} and {}, kind {}", m.0, m.1, m.2));
            }
            s.push(')');
        }
        // What the model reads of the bones (game+0x6ea2a0): a list of 16-byte entries at
        // [binding+0x60], [binding+0x5c] of them: what is read (a hash), the bone, where it goes.
        // SAFETY: readable just now; what is read is only printed.
        let binding = unsafe { rd::<usize>(item + MODEL_BINDING) };
        if !plausible(binding) || !readable(binding, 0x78) {
            continue;
        }
        // SAFETY: as above.
        let (n, list) = unsafe {
            (
                rd::<u32>(binding + 0x5C) as usize,
                rd::<usize>(binding + 0x60),
            )
        };
        if n == 0 || n > 4096 || !plausible(list) || !readable(list, n * 16) {
            continue;
        }
        let arm = FEED.read().map(|f| f.bone).unwrap_or([[u16::MAX; 3]; 2]);
        let (mut of_arm, mut last) = (0, u32::MAX);
        s.push_str(&format!("; reads {n} values of bones (r a turn, t and o other things; * a bone of the arms written here):"));
        for i in 0..n {
            // SAFETY: as above.
            let (what, bone) = unsafe { (rd::<u32>(list + i * 16), rd::<u32>(list + i * 16 + 4)) };
            let mine = arm.iter().flatten().any(|b| u32::from(*b) == bone);
            of_arm += usize::from(mine);
            if i < MODEL_BONES_TOLD || mine && bone != last {
                let kind = match what {
                    0x98E1_750C => 'r',
                    0xF791_A95F => 't',
                    0x7AAA_9F60 => 'o',
                    _ => '?',
                };
                s.push_str(&format!(
                    " {}{kind}{}",
                    if mine { "*" } else { "" },
                    bone as i32
                ));
            }
            last = bone;
        }
        s.push_str(&format!("; {of_arm} of them of the arms"));
    }
    s
}

/// Where `skel` is in [`OTHERS`] (put there when new), `None` when the list is full.
fn other_index(skel: usize) -> Option<usize> {
    for (i, slot) in OTHERS.iter().enumerate() {
        match slot.compare_exchange(0, skel, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return Some(i),
            Err(have) if have == skel => return Some(i),
            Err(_) => {}
        }
    }
    None
}

/// A skeleton made from the player's body data, just posed by the game: if its bones are where
/// the player's were at the player's last call (the same pose: it is the player's own, drawn
/// apart, not another ped with the same body), its arms go where the player's go. It may have
/// only some of the body's bones: a bone's entry is found through the 16-bit list after the
/// objects (the pose function's own way; -1: not there). Only the body's bones are touched
/// (the same index means the same bone there); the locals of the arm's bones are rewritten
/// when their parent is there too.
///
/// `i`: the skeleton's place in [`OTHERS`], for the counts.
unsafe fn pose_twin(skel: usize, i: usize) {
    let Some(goals) = GOALS.read() else { return };
    let Some(kept) = MINE_AT.read().filter(|k| k.have != 0) else {
        return;
    };
    let mine = SKEL.load(Ordering::Acquire);
    let Some(rig) = RIG.read().filter(|r| r.skel == mine && mine != 0) else {
        return;
    };
    let now = if goals.mode == OFF {
        0
    } else {
        viper_rt::sys::now_us()
    };
    twin_arms(skel, i, &goals, &kept, &rig, now);
}

/// [`pose_twin`] with what it reads from this mod's own state given (`now`: the clock, us).
unsafe fn twin_arms(skel: usize, i: usize, goals: &Goals, kept: &Kept, rig: &Rig, now: u64) {
    let (n, total, primary) = (
        rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize,
        rd::<u32>(skel + nm::SKEL_TOTAL_BONES) as usize,
        rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize,
    );
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0
        || n > MAX_BONES as usize
        || total > MAX_BONES as usize
        || primary > total
        || !plausible(buf)
    {
        return;
    }
    let slots = buf + (2 * n + 1) * nm::TRANSFORM_V_SIZE;
    let slot = |b: u16| -> Option<usize> {
        if usize::from(b) >= primary {
            return None;
        }
        let s = rd::<i16>(slots + 2 * usize::from(b));
        (s >= 0 && (s as usize) < n).then_some(s as usize)
    };
    let local = |s: usize| buf + s * nm::TRANSFORM_V_SIZE;
    let object = |s: usize| buf + (n + 1 + s) * nm::TRANSFORM_V_SIZE;
    let was = |b: u16| {
        Vec3::new(
            kept.at[usize::from(b)][0],
            kept.at[usize::from(b)][1],
            kept.at[usize::from(b)][2],
        )
    };
    // Its pose against the player's.
    let have = (kept.have as usize).min(KEPT).min(primary);
    let (mut there, mut same) = (0u32, 0u32);
    for b in 0..have as u16 {
        if let Some(s) = slot(b) {
            there += 1;
            if (rd_x(object(s)).t - was(b)).length() <= SAME_POSE_M {
                same += 1;
            }
        }
    }
    O_MATCH[i].store(
        (same.min(0xFFFF) << 16) | there.min(0xFFFF),
        Ordering::Relaxed,
    );
    let (mut mask, mut worst) = (0u32, 0.0f32);
    for (k, arm) in rig.arms.iter().enumerate() {
        for (j, b) in [arm.upper, arm.fore, arm.hand].into_iter().enumerate() {
            if arm.ok != 0 && usize::from(b) < have {
                if let Some(s) = slot(b) {
                    mask |= 1 << (3 * k + j);
                    worst = worst.max((rd_x(object(s)).t - was(b)).length());
                }
            }
        }
    }
    O_ARMS[i].store(
        mask | (((worst * 1000.0).min(8_000_000.0) as u32) << 8),
        Ordering::Relaxed,
    );
    if goals.mode == OFF || TWINS.load(Ordering::Relaxed) == 0 {
        return;
    }
    if goals.mode == LIVE && now.saturating_sub(goals.time_us) > STALE_US {
        return;
    }
    // The player's own: nine in ten of its bones where the player's are, and the arms' bones too.
    if there < 8 || same * 10 < there * 9 || worst > SAME_POSE_M {
        O_OTHER_POSE[i].fetch_add(1, Ordering::Relaxed);
        return;
    }
    if usize::from(rig.head) >= have {
        return;
    }
    let head = was(rig.head);
    // The entries (objects) of a list's bones that are here.
    fn first(list: &[u16], count: u16) -> &[u16] {
        &list[..usize::from(count).min(list.len())]
    }
    for (k, arm) in rig.arms.iter().enumerate() {
        let fade = fade_of(k, now);
        if arm.ok == 0 || fade <= 0.0 {
            continue;
        }
        let live = goals.on[k] != 0;
        let (Some(us), Some(fs), Some(hs)) = (slot(arm.upper), slot(arm.fore), slot(arm.hand))
        else {
            O_NO_ARM[i].fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let (s, e, w) = (rd_x(object(us)).t, rd_x(object(fs)).t, rd_x(object(hs)).t);
        let goal = if !live {
            match fade_goal(k, None) {
                Some(g) => g,
                None => continue,
            }
        } else {
            match given_hand(&goals, k, now, head) {
                Some(h) => crate::twohand::twist(k, now).wrist(h.wrist),
                None => continue,
            }
        };
        let pole = Vec3::new(if k == 0 { -0.5 } else { 0.5 }, -0.4, -1.0);
        let bend = match solve(s, e, w, goal, pole) {
            Some(b) if (goal - s).length() < MAX_GOAL_M => b,
            _ => continue,
        };
        // As the player's own arm: bent by the elbow's hinge.
        let bend = (HINGE_ON.load(Ordering::Relaxed) != 0)
            .then(|| hinge_of(k, SKEL.load(Ordering::Acquire)))
            .flatten()
            .and_then(|(hinge, au, af)| {
                hinge_bend(
                    &bend,
                    s,
                    rd_x(object(us)).q,
                    rd_x(object(fs)).q,
                    [au, af],
                    hinge,
                )
            })
            .unwrap_or(bend);
        let bend = fade_bend(&bend, s, e, fade);
        for at in first(&arm.below_upper, arm.n_upper)
            .iter()
            .filter_map(|d| slot(*d))
            .map(object)
        {
            let x = rd_x(at);
            wr_q(at, qmul(bend.upper, x.q));
            wr_t(at, s + rotate(bend.upper, x.t - s));
        }
        let follow = f32::from_bits(SHOULDER.load(Ordering::Relaxed));
        if let (true, Some(cs)) = (follow > 0.0, slot(arm.upper_parent)) {
            let c = rd_x(object(cs)).t;
            for at in first(&arm.near, arm.n_near)
                .iter()
                .filter_map(|d| slot(*d))
                .map(object)
            {
                let x = rd_x(at);
                let weight = follow * shoulder_weight(x.t, s, e, c);
                if weight > 0.0 {
                    let turn = part(bend.upper, weight);
                    wr_q(at, qmul(turn, x.q));
                    wr_t(at, s + rotate(turn, x.t - s));
                }
            }
        }
        for at in first(&arm.below_fore, arm.n_fore)
            .iter()
            .filter_map(|d| slot(*d))
            .map(object)
        {
            let x = rd_x(at);
            wr_q(at, qmul(bend.fore, x.q));
            wr_t(at, bend.elbow + rotate(bend.fore, x.t - bend.elbow));
        }
        let relocal = |bone: usize, parent: u16| {
            if let Some(ps) = slot(parent) {
                let (p, o) = (rd_x(object(ps)), rd_x(object(bone)));
                wr_q(local(bone), qmul(conj(p.q), o.q));
            }
        };
        relocal(us, arm.upper_parent);
        relocal(fs, arm.fore_parent);
        // The hand, by its own directions as the player's skeleton told them (its fingers may
        // not be here).
        let want = if !live {
            fade_turn(k, false, None)
        } else {
            given_hand(&goals, k, now, head)
                .and_then(|h| h.turn)
                .map(|t| crate::twohand::twist(k, now).turn(t))
        };
        if let (Some((along, thumb)), true) = (want, kept.axes_ok[k] != 0) {
            let a = kept.axes[k];
            let (f, t) = (Vec3::new(a[0], a[1], a[2]), Vec3::new(a[3], a[4], a[5]));
            let hx = rd_x(object(hs));
            if let Some(turn) =
                frame_turn(rotate(hx.q, f), rotate(hx.q, t), along, thumb).map(|q| part(q, fade))
            {
                for at in first(&arm.below_hand, arm.n_hand)
                    .iter()
                    .filter_map(|d| slot(*d))
                    .map(object)
                {
                    let x = rd_x(at);
                    wr_q(at, qmul(turn, x.q));
                    wr_t(at, hx.t + rotate(turn, x.t - hx.t));
                }
                relocal(hs, arm.hand_parent);
            }
        }
        O_WROTE[i].fetch_add(1, Ordering::Relaxed);
    }
}

/// For the log: the other skeletons seen, one by one.
fn twin_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mut s = String::new();
    for (i, slot) in OTHERS.iter().enumerate() {
        let skel = slot.load(Ordering::Relaxed);
        if skel == 0 {
            break;
        }
        s.push_str(&format!(" {skel:#x}"));
        // SAFETY: read only when the memory is there (the skeleton may be gone by now).
        unsafe {
            if readable(skel, nm::SKEL_ACTIVE_BONES + 4) {
                s.push_str(&format!(
                    " ({} of {} bones, {} the body's, {} sub-skeletons)",
                    rd::<u32>(skel + nm::SKEL_ACTIVE_BONES),
                    rd::<u32>(skel + nm::SKEL_TOTAL_BONES),
                    rd::<u32>(skel + nm::SKEL_PRIMARY_BONES),
                    rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS)
                ));
            }
        }
        let (m, a) = (l(&O_MATCH[i]), l(&O_ARMS[i]));
        let arms: String = (0..6)
            .map(|j| {
                if a & (1 << j) != 0 {
                    ['u', 'f', 'h'][j % 3]
                } else {
                    '-'
                }
            })
            .collect();
        s.push_str(&format!(
            ": {} calls, {} from the player's frame, {} with the player's body; last: {} body bones there, {} where the player's were, arm bones L {} R {} at most {} mm off; arms written {}, pose not the player's {}, arm not there {};",
            l(&O_CALLS[i]),
            l(&O_FRAME[i]),
            l(&O_BODY[i]),
            m & 0xFFFF,
            m >> 16,
            &arms[..3],
            &arms[3..],
            a >> 8,
            l(&O_WROTE[i]),
            l(&O_OTHER_POSE[i]),
            l(&O_NO_ARM[i])
        ));
    }
    if s.is_empty() {
        s.push_str(" none");
    }
    let lost = l(&O_LOST);
    if lost != 0 {
        s.push_str(&format!(" (and {lost} calls for others not told apart)"));
    }
    s
}

/// Keeps `v` in the first free place of `list` unless it is there (a full list keeps its own).
fn keep(list: &[AtomicUsize; 4], v: usize) {
    for slot in list {
        match slot.compare_exchange(0, v, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return,
            Err(have) if have == v => return,
            Err(_) => {}
        }
    }
}

/// Where a bone's rotation is in the animation's frame, if the frame has it and it is what the
/// game has just put in the bone's local entry (`local`), or at least a turn: else the layout is not as
/// read, and nothing is written there.
unsafe fn frame_place(frame: usize, map: usize, bone: u16, local: [f32; 4]) -> Option<usize> {
    if FRAME_WRITE.load(Ordering::Relaxed) == 0 || !plausible(frame) || !plausible(map) {
        return None;
    }
    let at = frame + usize::from(rd::<u16>(map + usize::from(bone) * FRAME_ENTRY + 2) & 0x7FFF) * 4;
    if at & 15 != 0 {
        FRAME_MISFITS.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let have: [u32; 4] = [rd(at), rd(at + 4), rd(at + 8), rd(at + 12)];
    if have == [u32::MAX; 4] {
        FRAME_EMPTY.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    if have != local.map(f32::to_bits) {
        // (0.9.187) The game may round what it puts in the local entry: the place is the bone's all
        // the same as long as it holds a turn. (Seen in the game: thousands of these, none off by
        // more than the rounding. It is not what takes the fingers from the hand: handback.rs.)
        FRAME_MISFITS.fetch_add(1, Ordering::Relaxed);
        let v = have.map(f32::from_bits);
        let size = v.iter().map(|a| a * a).sum::<f32>();
        if !(0.98..1.02).contains(&size) {
            FRAME_NO_TURN.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let dot = v
            .iter()
            .zip(&local)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs()
            .min(1.0);
        FRAME_OFF_DEG.fetch_max(
            (2.0 * libm::acosf(dot).to_degrees() * 10.0) as u32,
            Ordering::Relaxed,
        );
    }
    Some(at)
}

/// How much of the upper arm's turn a helper bone of the shoulder at `p` takes (0 to 1). `s`
/// the shoulder, `e` the elbow, `c` where the upper arm's parent is (the collarbone's start).
/// Along the arm (a quarter of the way to the elbow and further): all. Near the joint, or out
/// past it away from the neck: half. Towards the neck, above or behind: none (0.9.1 turned
/// those and dented the collar).
pub fn shoulder_weight(p: Vec3, s: Vec3, e: Vec3, c: Vec3) -> f32 {
    let dot = |a: Vec3, b: Vec3| a.x * b.x + a.y * b.y + a.z * b.z;
    let v = p - s;
    let arm = e - s;
    let len2 = dot(arm, arm);
    let along = if len2 > 1.0e-6 {
        (dot(v, arm) / len2 / 0.25).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let out = unit(s - c).map_or(0.0, |o| (dot(v, o) / 0.04).clamp(0.0, 1.0));
    let joint = if v.length() < 0.03 { 1.0 } else { 0.0 };
    along.max(0.5 * out).max(0.5 * joint)
}

/// Where the test puts a hand (`k`: 0 left, 1 right), from the head bone, in the ped's axes.
/// Four seconds raised at the sides (seen from behind, in third person), then four in front of
/// the chest (seen in first person), circling once every two seconds.
/// While non-zero, the hands test holds still at this moment (us) (`scan`: a search needs the
/// mod's arm to keep its place).
pub static SIM_HOLD_US: AtomicU64 = AtomicU64::new(0);

fn sim_now(now_us: u64) -> u64 {
    match SIM_HOLD_US.load(Ordering::Relaxed) {
        0 => now_us,
        t => t,
    }
}

/// How far the test is over to its second place (in front of the chest), eased: half a second
/// each way at the turns of its eight seconds (0.9.51; before, the hands jumped there in one frame).
fn sim_front(now_us: u64) -> f32 {
    const MOVE_US: u64 = 500_000;
    let t = now_us % 8_000_000;
    let x = if t < MOVE_US {
        1.0 - t as f32 / MOVE_US as f32
    } else if t < 4_000_000 {
        0.0
    } else if t < 4_000_000 + MOVE_US {
        (t - 4_000_000) as f32 / MOVE_US as f32
    } else {
        1.0
    };
    ease(x)
}

/// (alc1) The test's step with the hands far ahead (0: as it was; 1 and 3: the right hand past
/// the arm's reach in front of the chest; 2: both hands).
static SIM_FAR: AtomicU32 = AtomicU32::new(0);
/// How much further ahead the far hands are (m).
const SIM_FAR_M: f32 = 0.28;

pub fn sim_far() -> u32 {
    SIM_FAR.load(Ordering::Relaxed)
}

pub fn set_sim_far(step: u32) {
    SIM_FAR.store(step.min(3), Ordering::Relaxed);
}

fn sim_far_of(k: usize) -> Vec3 {
    let far = match sim_far() {
        1 | 3 => k == 1,
        2 => true,
        _ => false,
    };
    Vec3::new(0.0, if far { SIM_FAR_M } else { 0.0 }, 0.0)
}

fn sim_goal(k: usize, now_us: u64) -> Vec3 {
    let now_us = sim_now(now_us);
    let side = if k == 0 { -1.0 } else { 1.0 };
    let phase = (now_us % 2_000_000) as f32 / 2_000_000.0 * core::f32::consts::TAU;
    let (s, c) = (libm::sinf(phase), libm::cosf(phase));
    let raised = Vec3::new(side * (0.42 + 0.08 * c), 0.15, 0.12 * s);
    let front = Vec3::new(side * (0.16 + 0.08 * c), 0.40, -0.22 + 0.10 * s);
    let f = sim_front(now_us);
    raised + (front + sim_far_of(k) - raised) * f
}

/// Where the test points a hand (`k`: 0 left, 1 right): its fingers and its thumb's side, in the
/// ped's axes. Raised at the sides: fingers up, palms ahead (the thumbs towards the head). In
/// front of the chest: fingers ahead, thumbs up (the palms face each other), the fingers swept
/// once every two seconds some 19 degrees to each side and 14 up and down (0.9.13: what a gun
/// in the hand points at changes with it).
fn sim_turn(k: usize, now_us: u64) -> (Vec3, Vec3) {
    let now_us = sim_now(now_us);
    let phase = (now_us % 2_000_000) as f32 / 2_000_000.0 * core::f32::consts::TAU;
    let raised = (
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(if k == 0 { 1.0 } else { -1.0 }, 0.0, 0.0),
    );
    let front = (
        Vec3::new(0.35 * libm::cosf(phase), 1.0, 0.25 * libm::sinf(phase)),
        Vec3::new(0.0, 0.0, 1.0),
    );
    let f = sim_front(now_us);
    (
        raised.0 + (front.0 - raised.0) * f,
        raised.1 + (front.1 - raised.1) * f,
    )
}

/// Before the arms (body.rs): the body goes down and bends with the headset.
unsafe fn body_pose(skel: usize) {
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || n > MAX_BONES || !plausible(buf) {
        return;
    }
    let hand = RIG
        .read()
        .filter(|r| r.skel == skel && r.bones == n && r.arms[1].ok != 0)
        .map_or(u32::MAX, |r| u32::from(r.arms[1].hand));
    crate::body::set_wheel_bone(hand);
    crate::body::pose_body(skel, buf, n, viper_rt::sys::now_us());
}

/// After the arms (0.9.58, lead.rs): the character measured, and its head turned with the view
/// and hidden.
unsafe fn head_pose(skel: usize) {
    let Some(rig) = RIG.read().filter(|r| r.skel == skel) else {
        return;
    };
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || n > MAX_BONES || n != rig.bones || !plausible(buf) {
        return;
    }
    let a = &rig.arms[1];
    let arm = (a.ok != 0).then_some([a.upper, a.fore, a.hand]);
    crate::lead::pose_head(skel, buf, n, arm, viper_rt::sys::now_us());
}

unsafe fn pose_arms(skel: usize, frame: usize, map: usize) {
    // agarre12c: the game's own hold, also with VR off or no hands given.
    if f32::from_bits(FADE_W[1].load(Ordering::Relaxed)) <= 0.0 {
        if let Some(rig) = RIG.read().filter(|r| r.skel == skel) {
            let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
            let buf: usize = rd(skel + nm::SKEL_BUFFER);
            if n != 0 && n <= MAX_BONES && n == rig.bones && plausible(buf) {
                gp_seen(skel, &rig, n, buf, false);
            }
        }
    }
    let Some(goals) = GOALS.read() else { return };
    if goals.mode == OFF {
        return;
    }
    let Some(rig) = RIG.read().filter(|r| r.skel == skel) else {
        return;
    };
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || n > MAX_BONES || n != rig.bones || !plausible(buf) || u32::from(rig.head) >= n {
        BAD_SIZE.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // The pose is the game's here: what follows its arms without hanging from them?
    follow_step(skel, &rig, n, buf);
    let extra = EXTRA
        .read()
        .filter(|e| FOLLOW.load(Ordering::Relaxed) != 0 && e.skel == skel && e.bones == n);
    let now = viper_rt::sys::now_us();
    if goals.mode == LIVE && now.saturating_sub(goals.time_us) > STALE_US {
        STALE.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let local = |i: u16| buf + i as usize * nm::TRANSFORM_V_SIZE;
    let object = |i: u16| buf + (n as usize + 1 + i as usize) * nm::TRANSFORM_V_SIZE;
    let head = rd_x(object(rig.head)).t;
    let mut seen = SEEN.read().filter(|s| s.have == 0).map(|mut s| {
        let root = rd_x(buf + n as usize * nm::TRANSFORM_V_SIZE);
        s.bones = n;
        s.root = [
            root.q[0], root.q[1], root.q[2], root.q[3], root.t.x, root.t.y, root.t.z,
        ];
        s.head = [head.x, head.y, head.z];
        s
    });
    // The body's bones as the game posed them, for the twins ([`pose_twin`]).
    let mut kept = MINE_AT.read().unwrap_or(Kept {
        have: 0,
        at: [[0.0; 3]; KEPT],
        axes: [[0.0; 6]; 2],
        axes_ok: [0; 2],
    });
    kept.have = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES)
        .min(n)
        .min(KEPT as u32);
    for b in 0..kept.have as u16 {
        let t = rd_x(object(b)).t;
        kept.at[usize::from(b)] = [t.x, t.y, t.z];
    }
    let (mut wrote, mut followed) = (false, 0u32);
    let grip = GRIP.read().filter(|g| g.skel == skel);
    // Two-handed weapons: what the left hand holding the gun does to both goals (twohand.rs).
    crate::twohand::arrange_player(
        now,
        [0, 1].map(|k| given_hand(&goals, k, now, head)),
        gun_in_hand(),
    );
    let mut feed = Feed {
        time_us: now,
        on: [0; 2],
        bone: [[0; 3]; 2],
        q: [[[0.0; 4]; 3]; 2],
    };
    let mut roll = Roll {
        time_us: now,
        ..Roll::NONE
    };
    for (k, arm) in rig.arms.iter().enumerate() {
        if arm.ok == 0 {
            continue;
        }
        // Over to this mod's arm, or back to the game's, by degrees (0.9.51).
        // (0.9.160) The right hand stays on the wheel while the body is held in the seat.
        let wheel = (k == 1 && goals.on[1] == 0)
            .then(crate::body::wheel_hand)
            .flatten();
        let live = goals.on[k] != 0 || wheel.is_some();
        live_seen(k, live, now);
        let fade = fade_step(k, live, now);
        if fade <= 0.0 {
            // The hand is the game's: where it has it (in a car, on the wheel; for the log).
            if u32::from(arm.hand) < n {
                let x = rd_x(object(arm.hand));
                store3(&OWN_HAND[k], x.t);
                tell_car(k, arm, x, now);
            }
            continue;
        }
        let bones = [
            arm.upper,
            arm.fore,
            arm.hand,
            arm.upper_parent,
            arm.fore_parent,
            arm.hand_parent,
        ];
        if bones.iter().any(|b| u32::from(*b) >= n) {
            BAD_SIZE.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let (po, uo, ul) = (
            rd_x(object(arm.upper_parent)),
            rd_x(object(arm.upper)),
            rd_x(local(arm.upper)),
        );
        if !((po.t + rotate(po.q, ul.t)) - uo.t).length().lt(&CHECK_M) {
            MISFITS.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        // The bones that follow this arm without hanging from it, by how far along it: `ex[0]`
        // turn with the upper arm, `ex[1]` with the forearm too, `ex[2]` with the hand too.
        let (mut ex, mut nx) = ([[0u16; MAX_EXTRA]; 3], [0usize; 3]);
        if let Some(e) = extra.as_ref() {
            for i in 0..(e.n as usize).min(MAX_EXTRA) {
                let (side, part) = (usize::from(e.seg[i]) / 3, usize::from(e.seg[i]) % 3);
                if side == k && u32::from(e.bone[i]) < n {
                    for p in 0..=part {
                        ex[p][nx[p]] = e.bone[i];
                        nx[p] += 1;
                    }
                }
            }
        }
        followed += nx[0] as u32;
        // Where the three bones' rotations are in the frame (before their locals are changed).
        let places =
            [arm.upper, arm.fore, arm.hand].map(|b| frame_place(frame, map, b, rd_x(local(b)).q));
        if places[0].is_some()
            && ul.q.map(f32::to_bits) == [0, 1, 2, 3].map(|i| LAST_Q[k][i].load(Ordering::Relaxed))
        {
            FRAME_KEPT.fetch_add(1, Ordering::Relaxed);
        }
        let hand_game = rd_x(object(arm.hand));
        // (Not what this mod made of it, left from the last pose.)
        if ul.q.map(f32::to_bits) != [0, 1, 2, 3].map(|i| LAST_Q[k][i].load(Ordering::Relaxed)) {
            tell_car(k, arm, hand_game, now);
        }
        if k == 1 {
            let gun = grip.as_ref().filter(|_| gun_hand() == 1);
            gh_seen(n, arm.hand, gun, &object, uo.t, now);
        }
        // (0.9.193) In a vehicle: the left hand's gun as the game has it, before it is moved.
        let car_gun = car_grip(k, grip.as_ref(), n)
            .filter(|_| crate::reload::armed(now))
            .map(|b| (b, car_game(hand_game, rd_x(object(b)))));
        let (s, e, w) = (uo.t, rd_x(object(arm.fore)).t, hand_game.t);
        let tw = crate::twohand::twist(k, now);
        let given = wheel.map(|x| x.t).or_else(|| {
            live.then(|| given_hand(&goals, k, now, head).map(|h| tw.wrist(h.wrist)))
                .flatten()
        });
        let Some(goal) = fade_goal(k, given) else {
            continue;
        };
        // The elbow: down, a little out and back (the ped's axes: x right, y ahead, z up).
        let pole = Vec3::new(if k == 0 { -0.5 } else { 0.5 }, -0.4, -1.0);
        // (0.9.170) Crouched, the shoulder goes to a hand past the arm. Where this pose still has
        // the last move in it (the game did not pose it anew), only the difference is added.
        let own_t = if [ul.t.x, ul.t.y, ul.t.z]
            .iter()
            .zip(&SLIDE_WROTE[k])
            .all(|(v, a)| v.to_bits() == a.load(Ordering::Relaxed))
        {
            load3(&SLIDE_OWN[k])
        } else {
            ul.t
        };
        let own_s = po.t + rotate(po.q, own_t);
        let slide = slide_step(
            k,
            head,
            own_s,
            goal,
            (e - s).length() + (w - e).length(),
            given.is_some() && wheel.is_none() && (goal - own_s).length() < MAX_GOAL_M,
            now,
        );
        store3(
            &SHOULDER_AT[usize::from(CROUCHED.load(Ordering::Relaxed))][k],
            own_s - head,
        );
        let push = own_s + slide - s;
        let (s, e, w) =
            if push.is_finite() && push.length() > 1e-4 && push.length() < STOOP_SLIDE_M + 0.1 {
                let near = arm.near.iter().take(usize::from(arm.n_near).min(MAX_NEAR));
                for d in near.filter(|d| u32::from(**d) < n) {
                    let x = rd_x(object(*d));
                    // (0.9.171) They go with it: left behind, the top of the sleeve stayed beside
                    // the eyes, where the picture cuts what is too near.
                    let part = shoulder_weight(x.t, s, e, po.t).max(SLIDE_NEAR);
                    wr_t(object(*d), x.t + push * part);
                }
                for d in arm
                    .below_upper
                    .iter()
                    .take(usize::from(arm.n_upper).min(MAX_DESC))
                    .chain(&ex[0][..nx[0]])
                    .filter(|d| u32::from(**d) < n)
                {
                    let x = rd_x(object(*d));
                    wr_t(object(*d), x.t + push);
                }
                let to = rotate(conj(po.q), s + push - po.t);
                wr_t(local(arm.upper), to);
                store3(&SLIDE_OWN[k], own_t);
                store3(&SLIDE_WROTE[k], to);
                (s + push, e + push, w + push)
            } else {
                (s, e, w)
            };
        let bend = match solve(s, e, w, goal, pole) {
            Some(b) if (goal - s).length() < MAX_GOAL_M => b,
            _ => {
                SKIPPED[k].fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };
        reach_seen(k, s, e, w, goal);
        // (alc1) body.rs: the chest and the shoulder help an arm that does not reach its goal.
        if given.is_some() {
            let len = (e - s).length() + (w - e).length();
            crate::body::arm_seen(
                k,
                arm.upper,
                arm.upper_parent,
                goal,
                len,
                (goal - own_s).length(),
                now,
            );
        }
        if GAP_ON.load(Ordering::Relaxed) != 0 {
            gap_seen(k, now, arm_gap(s, e, w, bend.elbow, goal));
            for (slot, b) in GAP_LEN[k].iter().zip([arm.upper, arm.fore, arm.hand]) {
                let q = rd_x(local(b)).q;
                let len = libm::sqrtf(q.iter().map(|v| v * v).sum::<f32>());
                slot.store(len.to_bits(), Ordering::Relaxed);
            }
            GAP_BONE[k][0].store((e - s).length().to_bits(), Ordering::Relaxed);
            GAP_BONE[k][1].store((w - e).length().to_bits(), Ordering::Relaxed);
        }
        // The same arm whatever pose it starts from: bent by the elbow's hinge.
        let bend = {
            let (fore_now, along) = (
                rd_x(object(arm.fore)).q,
                [rd_x(local(arm.fore)).t, rd_x(local(arm.hand)).t],
            );
            if EARLY.load(Ordering::Relaxed) == EARLY_OFF
                && arm.fore_parent == arm.upper
                && arm.hand_parent == arm.fore
                && ul.q.map(f32::to_bits)
                    != [0, 1, 2, 3].map(|i| LAST_Q[k][i].load(Ordering::Relaxed))
            {
                // The arm is the game's own now: which hinge it bends by.
                fit_seen(k, [s, e, w], uo.q, fore_now, rd_x(local(arm.fore)).q, along);
            }
            let hinged = (HINGE_ON.load(Ordering::Relaxed) != 0
                && arm.fore_parent == arm.upper
                && arm.hand_parent == arm.fore)
                .then(|| {
                    if let (Some(a), Some(b)) = (unit(along[0]), unit(along[1])) {
                        hinge_along(k, skel, a, b);
                    }
                    hinge_of(k, skel)
                })
                .flatten()
                .and_then(|(hinge, _, _)| hinge_bend(&bend, s, uo.q, fore_now, along, hinge));
            match hinged {
                Some(b) => {
                    HINGE_USED[k].fetch_add(1, Ordering::Relaxed);
                    b
                }
                None => {
                    HINGE_NOT[k].fetch_add(1, Ordering::Relaxed);
                    bend
                }
            }
        };
        let bend = fade_bend(&bend, s, e, fade);
        crate::scan::note_turns(k, [uo.q, rd_x(object(arm.fore)).q]);
        crate::scan::note_arm(
            k,
            [s, e, w],
            [s, bend.elbow, goal],
            [arm.upper, arm.fore, arm.hand],
            skel,
            buf,
            (2 * n as usize + 1) * nm::TRANSFORM_V_SIZE,
        );
        if let Some(sn) = seen.as_mut() {
            sn.arm[k] = [s.x, s.y, s.z, e.x, e.y, e.z, w.x, w.y, w.z];
            sn.goal[k] = [goal.x, goal.y, goal.z];
            sn.hand_q[k] = rd_x(object(arm.hand)).q;
        }
        for d in arm
            .below_upper
            .iter()
            .take(usize::from(arm.n_upper).min(MAX_DESC))
            .chain(&ex[0][..nx[0]])
        {
            if u32::from(*d) >= n {
                continue;
            }
            let at = object(*d);
            let x = rd_x(at);
            wr_q(at, qmul(bend.upper, x.q));
            wr_t(at, s + rotate(bend.upper, x.t - s));
        }
        // The bones beside the upper arm (the shoulder's helpers: the game places them by the
        // arm it animated): each takes a part of the upper arm's turn around the shoulder, by
        // where it is ([`shoulder_weight`]): those along the arm all of it, those at the joint
        // half, those towards the neck none.
        let follow = f32::from_bits(SHOULDER.load(Ordering::Relaxed));
        if follow > 0.0 {
            let c = rd_x(object(arm.upper_parent)).t;
            for d in arm
                .near
                .iter()
                .take(usize::from(arm.n_near).min(MAX_NEAR))
                .filter(|d| u32::from(**d) < n)
            {
                let at = object(*d);
                let x = rd_x(at);
                let weight = follow * shoulder_weight(x.t, s, e, c);
                if weight > 0.0 {
                    let turn = part(bend.upper, weight);
                    wr_q(at, qmul(turn, x.q));
                    wr_t(at, s + rotate(turn, x.t - s));
                }
            }
        }
        for d in arm
            .below_fore
            .iter()
            .take(usize::from(arm.n_fore).min(MAX_DESC))
            .chain(&ex[1][..nx[1]])
        {
            if u32::from(*d) >= n {
                continue;
            }
            let at = object(*d);
            let x = rd_x(at);
            wr_q(at, qmul(bend.fore, x.q));
            wr_t(at, bend.elbow + rotate(bend.fore, x.t - bend.elbow));
        }
        // The two bones' locals, from the objects as they are now.
        for (i, (bone, parent)) in [(arm.upper, arm.upper_parent), (arm.fore, arm.fore_parent)]
            .into_iter()
            .enumerate()
        {
            let (p, o) = (rd_x(object(parent)), rd_x(object(bone)));
            // Of length one: fed back into the game's animation, any other length would add up
            // from frame to frame (and a bone's turn of another length changes its size).
            let Some(q) = unit_q(qmul(conj(p.q), o.q)) else {
                continue;
            };
            wr_q(local(bone), q);
            if let Some(at) = places[i] {
                wr_q16(at, q);
                if i == 0 {
                    for (slot, v) in LAST_Q[k].iter().zip(q) {
                        slot.store(v.to_bits(), Ordering::Relaxed);
                    }
                    FRAMED[k].fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        // The hand: its fingers and its thumb where the controller's are, around the wrist.
        let want = given_hand(&goals, k, now, head)
            .and_then(|h| h.turn)
            .map(|t| tw.turn(t));
        let want = match wheel {
            Some(x) => (arm.rest_axes_ok != 0).then(|| {
                let a = arm.rest_axes;
                (
                    rotate(x.q, Vec3::new(a[0], a[1], a[2])),
                    rotate(x.q, Vec3::new(a[3], a[4], a[5])),
                )
            }),
            None => want,
        };
        let want = fade_turn(k, live, want.filter(|_| live));
        if let Some((along, thumb)) = want {
            let mut roots = [Vec3::new(0.0, 0.0, 0.0); MAX_ROOTS];
            let count = usize::from(arm.n_roots).min(MAX_ROOTS);
            for (r, (b, k)) in roots
                .iter_mut()
                .zip(arm.roots[..count].iter().zip(&arm.knuckles[..count]))
            {
                if u32::from(*b) < n && u32::from(*k) < n {
                    // The knuckle in the hand's axes: the finger's first bone, then its second.
                    let (first, second) = (rd_x(local(*b)), rd_x(local(*k)));
                    *r = first.t + rotate(first.q, second.t);
                }
            }
            let hx = rd_x(object(arm.hand));
            let which = (arm.thumb != u16::MAX).then_some(usize::from(arm.thumb));
            let live_axes = hand_axes(&roots[..count], which);
            let rest_pair = (arm.rest_axes_ok != 0).then(|| {
                let a = arm.rest_axes;
                (Vec3::new(a[0], a[1], a[2]), Vec3::new(a[3], a[4], a[5]))
            });
            if let (Some((lf, lt)), Some((rf, rt))) = (live_axes, rest_pair) {
                let off = libm::acosf(lf.dot(rf).clamp(-1.0, 1.0))
                    .max(libm::acosf(lt.dot(rt).clamp(-1.0, 1.0)))
                    .to_degrees();
                if off.is_finite() {
                    let slot = &AXES_OFF[k.min(1)];
                    if off > f32::from_bits(slot.load(Ordering::Relaxed)) {
                        slot.store(off.to_bits(), Ordering::Relaxed);
                    }
                    AXES_NOW[k.min(1)].store(off.to_bits(), Ordering::Relaxed);
                }
            }
            let turn = rest_pair
                .or(live_axes)
                .and_then(|(f, t)| {
                    kept.axes[k] = [f.x, f.y, f.z, t.x, t.y, t.z];
                    kept.axes_ok[k] = 1;
                    if let Some(sn) = seen.as_mut() {
                        sn.axes[k] = [f.x, f.y, f.z, t.x, t.y, t.z];
                    }
                    frame_turn(rotate(hx.q, f), rotate(hx.q, t), along, thumb)
                })
                .map(|q| part(q, fade));
            match turn {
                Some(turn) => {
                    for d in arm
                        .below_hand
                        .iter()
                        .take(usize::from(arm.n_hand).min(MAX_DESC))
                        .chain(&ex[2][..nx[2]])
                    {
                        if u32::from(*d) >= n {
                            continue;
                        }
                        let at = object(*d);
                        let x = rd_x(at);
                        wr_q(at, qmul(turn, x.q));
                        wr_t(at, hx.t + rotate(turn, x.t - hx.t));
                    }
                    let (p, o) = (rd_x(object(arm.hand_parent)), rd_x(object(arm.hand)));
                    if let Some(q) = unit_q(qmul(conj(p.q), o.q)) {
                        wr_q(local(arm.hand), q);
                        if let Some(at) = places[2] {
                            wr_q16(at, q);
                        }
                    }
                    TURNED[k].fetch_add(1, Ordering::Relaxed);
                    // 0.9.84: the forearm's roll bones take their share of the twist.
                    roll_forearm(
                        skel, k, arm, turn, bend.elbow, n, &local, &object, &mut roll,
                    );
                }
                None => {
                    NO_AXES[k].fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        // The weapon's bone where the rest pose has it in the hand: the game turns it inside the
        // hand while aiming, for its own hand (arma3, arma4; 0.9.53).
        let mut as_held = None;
        if let Some(gr) = grip
            .as_ref()
            .filter(|g| g.ok[k] != 0 && u32::from(g.bone[k]) < n && u32::from(g.parent[k]) < n)
            .filter(|_| wheel.is_none())
            // 0.9.164: the phone stays in the hand as the game has it (phone.rs).
            .filter(|_| k != 1 || !crate::tool::game_holds(now))
            // 0.9.193: the left hand's only in a vehicle, where it holds the gun.
            .filter(|_| k == 1 || car_gun.is_some())
        {
            let (b, pb) = (gr.bone[k], gr.parent[k]);
            let hx = rd_x(object(arm.hand));
            let (rel_q, rel_t) = if k == 1 {
                let (hold, raw) = gh_holds(1, gr, now, true);
                as_held = raw.and_then(|raw| hand_unadjusted(hx, hold, raw));
                hold
            } else {
                car_hold(gr, &rig.arms[1], arm)
            };
            let (want_q, want_t) = (qmul(hx.q, rel_q), hx.t + rotate(hx.q, rel_t));
            let cur = rd_x(object(b));
            if k == 1 {
                let off = turn_deg(cur.q, want_q);
                if off.is_finite() && off > f32::from_bits(GRIP_OFF_DEG.load(Ordering::Relaxed)) {
                    GRIP_OFF_DEG.store(off.to_bits(), Ordering::Relaxed);
                }
            }
            let (q, t) = if fade >= 1.0 {
                (want_q, want_t)
            } else {
                let d = part(qmul(want_q, conj(cur.q)), fade);
                (qmul(d, cur.q), cur.t + (want_t - cur.t) * fade)
            };
            if let (Some(q), true) = (unit_q(q), t.is_finite()) {
                wr_q(object(b), q);
                wr_t(object(b), t);
                let p = rd_x(object(pb));
                if let Some(lq) = unit_q(qmul(conj(p.q), q)) {
                    wr_q(local(b), lq);
                    wr_t(local(b), rotate(conj(p.q), t - p.t));
                }
                if k == gun_hand() {
                    gh_kept(q, t, now);
                }
                if k == 0 {
                    car_wrote(hx, Xform { q, t });
                }
                GRIP_SET[k].fetch_add(1, Ordering::Relaxed);
            }
        }
        // (0.9.277) The flashlight stays in the hand as it lies there lowered (tool.rs).
        if let Some(gr) = grip
            .as_ref()
            .filter(|_| k == 1 && wheel.is_none() && crate::tool::is_torch(now))
            .filter(|_| !crate::phone::out(now))
            .filter(|g| g.ok[1] != 0 && u32::from(g.bone[1]) < n && u32::from(g.parent[1]) < n)
        {
            let (b, pb) = (gr.bone[1], gr.parent[1]);
            let (hx, cur) = (rd_x(object(arm.hand)), rd_x(object(b)));
            let back = conj(hx.q);
            let lies = unit_q(qmul(back, cur.q)).map(|q| (q, rotate(back, cur.t - hx.t)));
            let kept =
                lies.and_then(|l| TORCH.with(64, |t| crate::tool::torch(t, now, l)).flatten());
            if let Some((rel_q, rel_t)) = kept {
                let (q, t) = (qmul(hx.q, rel_q), hx.t + rotate(hx.q, rel_t));
                let (q, t) = if fade >= 1.0 {
                    (q, t)
                } else {
                    let d = part(qmul(q, conj(cur.q)), fade);
                    (qmul(d, cur.q), cur.t + (t - cur.t) * fade)
                };
                let p = rd_x(object(pb));
                let lq = unit_q(qmul(conj(p.q), q));
                if let (Some(q), Some(lq), true) = (unit_q(q), lq, t.is_finite()) {
                    wr_q(object(b), q);
                    wr_t(object(b), t);
                    wr_q(local(b), lq);
                    wr_t(local(b), rotate(conj(p.q), t - p.t));
                }
            }
        }
        // The fingers as the controller's trigger, grip and buttons say (fingers.rs).
        if wheel.is_none() && (k != 1 || !crate::tool::game_holds(now)) {
            crate::fingers::pose_hand(
                k,
                skel,
                buf,
                n,
                fade,
                goals.mode == SIM,
                now,
                (kept.axes_ok[k] != 0).then_some(kept.axes[k]),
            );
        }
        // The grip check (read only): fingers and the weapon's bone as they are now.
        gc_hand(
            k,
            skel,
            n,
            arm.hand,
            grip.as_ref(),
            &local,
            &object,
            now,
            fade,
        );
        if k == 1 {
            gp_seen(skel, &rig, n, buf, true);
        }
        WRITTEN[k].fetch_add(1, Ordering::Relaxed);
        if k == GUN_HAND.load(Ordering::Relaxed) {
            crate::airfire::hand_short((goal - bend.wrist).length());
        }
        if !bend.reached {
            UNREACHED[k].fetch_add(1, Ordering::Relaxed);
        }
        // For the model's detour: the three bones' turns below their parents as they are now.
        feed.on[k] = 1;
        feed.bone[k] = [arm.upper, arm.fore, arm.hand];
        feed.q[k] = feed.bone[k].map(|b| {
            let q = rd_x(local(b)).q;
            unit_q(q).unwrap_or(q)
        });
        if k == GUN_HAND.load(Ordering::Relaxed) {
            // For the shots' detour: the hand that holds the gun, the game's and this one.
            let flat = |x: Xform| [x.q[0], x.q[1], x.q[2], x.q[3], x.t.x, x.t.y, x.t.z];
            // In a vehicle the game turns the gun inside its hand to aim: what the gun does there
            // is told from the gun's own bone (0.9.193).
            let (game, mine) = match car_gun {
                Some((b, game)) => (game, rd_x(object(b))),
                None => (hand_game, as_held.unwrap_or_else(|| rd_x(object(arm.hand)))),
            };
            HANDS.write(Hands {
                time_us: now,
                game: flat(game),
                mine: flat(mine),
            });
        }
        wrote = true;
    }
    // The long gun carried in the left hand goes on the back (offhand.rs); not in a vehicle, where
    // the left hand is the one that shoots (0.9.192: its pistol was drawn there, out of sight).
    let shoots = GUN_HAND.load(Ordering::Relaxed) == 0;
    if shoots {
        crate::offhand::leave();
    }
    if !shoots && wrote && rig.arms[0].ok != 0 && rig.arms[1].ok != 0 {
        let (l, r) = (&rig.arms[0], &rig.arms[1]);
        if [l.upper, r.upper].iter().all(|i| u32::from(*i) < n) {
            // The spine's way up: from the middle of the back to the shoulders' own height.
            let (ls, rs) = (rd_x(object(l.upper)).t, rd_x(object(r.upper)).t);
            let up = low_spine(skel, l);
            let up = if up < n {
                (ls + rs) * 0.5 - rd_x(object(up as u16)).t
            } else {
                Vec3::new(0.0, 0.0, 1.0)
            };
            let last = l.below_hand[..usize::from(l.n_hand).min(MAX_DESC)]
                .iter()
                .fold(l.hand, |a, b| a.max(*b));
            crate::offhand::place(
                now,
                PLAYER.load(Ordering::Relaxed),
                (l.hand, last),
                ls,
                rs,
                up,
            );
        }
    }
    MINE_AT.write(kept);
    // The magazine in the left hand (magazine.rs): the hand and the gun as placed now.
    let left = rig.arms[0].hand;
    let left =
        (wrote && feed.on[0] != 0 && kept.axes_ok[0] != 0 && u32::from(left) < n).then(|| {
            let (x, a) = (rd_x(object(left)), kept.axes[0]);
            crate::magazine::Left {
                at: x.t,
                along: rotate(x.q, Vec3::new(a[0], a[1], a[2])),
                thumb: rotate(x.q, Vec3::new(a[3], a[4], a[5])),
            }
        });
    let gun = GH_KEPT
        .read()
        .filter(|k| k.time_us == now && !shoots)
        .map(|k| (k.q, Vec3::new(k.t[0], k.t[1], k.t[2])));
    crate::magazine::posed(now, left, gun);
    // Both hands as placed now, for what they pick up (grab.rs).
    if wrote && crate::grab::live() {
        // (Where they are drawn: what they take is in the world.)
        let drawn = crate::bodysize::factor();
        crate::grab::hands(
            now,
            [0, 1].map(|k: usize| {
                let bone = rig.arms[k].hand;
                (feed.on[k] != 0 && kept.axes_ok[k] != 0 && u32::from(bone) < n).then(|| {
                    let (x, a) = (rd_x(object(bone)), kept.axes[k]);
                    crate::grab::Drawn {
                        bone,
                        q: x.q,
                        at: x.t * drawn,
                        along: rotate(x.q, Vec3::new(a[0], a[1], a[2])),
                        thumb: rotate(x.q, Vec3::new(a[3], a[4], a[5])),
                    }
                })
            }),
        );
    }
    if wrote {
        let hand = |k: usize| {
            let a = &rig.arms[k];
            (feed.on[k] != 0).then(|| {
                (
                    a.fore,
                    a.hand,
                    &a.below_hand[..usize::from(a.n_hand).min(MAX_DESC)],
                )
            })
        };
        // (Not while the phone is out: that hand is the game's.)
        crate::handback::keep(
            now,
            skel,
            buf,
            n as usize,
            [hand(0), hand(1).filter(|_| !crate::tool::game_holds(now))],
        );
        WROTE_US.store(now, Ordering::Relaxed);
        FOLLOWED.store(followed, Ordering::Relaxed);
        FEED.write(feed);
        ROLL.write(roll);
    }
    if let (true, Some(mut sn)) = (wrote, seen) {
        sn.have = 1;
        SEEN.write(sn);
    }
}

/// Installs the detour (once per game session) or finds the one a previous copy installed, and
/// points it at this copy.
///
/// # Safety
/// Patches the game's code.
unsafe fn install() -> Result<&'static str, String> {
    if STUB.load(Ordering::Acquire) != 0 {
        return Ok("already");
    }
    let base = viper_rt::hooks::game_base();
    let size = viper_rt::hooks::game_size();
    if base == 0 {
        return Err("game image not linked".into());
    }
    let entry = base + POSE_RVA as usize;
    let head = core::slice::from_raw_parts(entry as *const u8, 14);
    if head[0] == 0xFF && head[1] == 0x25 && head[2..6] == [0, 0, 0, 0] {
        // Ours from a previous copy? jmp [rip+0] -> our page.
        let page = rd::<usize>(entry + 6);
        if plausible(page) && rd::<u64>(page + MARK_AT) == MARK {
            let tramp = rd::<usize>(page + TRAMP);
            ORIGINAL.store(tramp, Ordering::Release);
            STUB.store(page, Ordering::Release);
            core::ptr::write_volatile((page + SLOT) as *mut usize, detour as *const () as usize);
            return Ok("found the page of a previous copy");
        }
        return Err("the function is already detoured by someone else".into());
    }
    if head != &PROLOGUE[..14] {
        return Err(format!(
            "unexpected code at the pose function: {:02x?}",
            head
        ));
    }
    type Alloc = unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut u8;
    let alloc: Alloc = core::mem::transmute(proc("VirtualAlloc").ok_or("VirtualAlloc not found")?);
    // MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE: the slot changes at run time.
    let page = alloc(core::ptr::null(), PAGE, 0x3000, 0x40) as usize;
    if page == 0 {
        return Err("VirtualAlloc failed".into());
    }
    // jmp qword ptr [rip + (SLOT - 6)]
    let d = (SLOT - 6) as u32;
    let code = [
        0xFF,
        0x25,
        d as u8,
        (d >> 8) as u8,
        (d >> 16) as u8,
        (d >> 24) as u8,
    ];
    core::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
    core::ptr::write_volatile((page + SLOT) as *mut usize, detour as *const () as usize);
    core::ptr::write_volatile((page + MARK_AT) as *mut u64, MARK);
    static TRAMP_OUT: AtomicUsize = AtomicUsize::new(0);
    let r = viper_rt::hooks::detour_prologue(
        base,
        size,
        POSE_RVA,
        &PROLOGUE,
        page as *const c_void,
        Some(&TRAMP_OUT),
    );
    // The trampoline is published before the entry is patched, so live calls see it.
    let tramp = TRAMP_OUT.load(Ordering::Acquire);
    match r {
        Ok(Some(_)) if tramp != 0 => {
            ORIGINAL.store(tramp, Ordering::Release);
            core::ptr::write_volatile((page + TRAMP) as *mut usize, tramp);
            STUB.store(page, Ordering::Release);
            Ok("installed")
        }
        Ok(_) => Err("the patcher says the function is already detoured".into()),
        Err(e) => Err(e),
    }
}

/// The bones past the primary ones, by sub-skeleton: the first of them, how many sub-skeletons
/// past the first, each one's first bone and count; and a note for the log. The skeleton holds
/// its sub-skeletons' data one after the other (the first is the body's); their bones follow in
/// the buffer in that order (0.9.2 log: 560 + 69 + 51 + 43 + 32 + 24 + 22 + 16 + 5 = 822). None
/// when the counts do not add up to the active bones.
unsafe fn sub_ranges(skel: usize) -> (u16, u16, [[u16; 2]; MAX_SUBS], String) {
    let none = |why: String| {
        (
            0,
            0,
            [[0; 2]; MAX_SUBS],
            format!("; clothes' bones not told: {why}"),
        )
    };
    let (primary, active, count) = (
        rd::<u32>(skel + nm::SKEL_PRIMARY_BONES),
        rd::<u32>(skel + nm::SKEL_ACTIVE_BONES),
        rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS) as usize,
    );
    if !(2..=MAX_SUBS + 1).contains(&count)
        || primary == 0
        || active <= primary
        || active > MAX_BONES
    {
        return none(format!(
            "{count} sub-skeletons, {primary} primary and {active} active bones"
        ));
    }
    let mut subs = [[0u16; 2]; MAX_SUBS];
    let mut at = primary;
    let mut note = String::from("; clothes' bones by sub-skeleton:");
    for k in 0..count {
        let data: usize = rd(skel + nm::SKEL_DATA_ARRAY + 8 * k);
        if !plausible(data) || !readable(data, nm::SKEL_DATA_NUM_BONES + 2) {
            return none(format!("sub-skeleton {k} has no data"));
        }
        let bones = u32::from(rd::<u16>(data + nm::SKEL_DATA_NUM_BONES));
        if k == 0 {
            if bones != primary {
                return none(format!(
                    "the first sub-skeleton has {bones} bones, not the {primary} primary ones"
                ));
            }
            continue;
        }
        subs[k - 1] = [at as u16, bones as u16];
        note.push_str(&format!(" {k}: {at}..{} ({bones});", at + bones.max(1) - 1));
        at += bones;
    }
    if at != active {
        return none(format!(
            "the sub-skeletons have {at} bones, the buffer {active}"
        ));
    }
    (primary as u16, (count - 1) as u16, subs, note)
}

/// The bones whose object entry is where bone `i`'s object and local entries say its parent is
/// (the first four, and how many there are), and whether that place is the root entry's. `n`
/// bones in the buffer at `buf`.
unsafe fn parents_by_local(buf: usize, n: usize, i: usize) -> ([u16; 4], usize, bool) {
    let local = rd_x(buf + i * nm::TRANSFORM_V_SIZE);
    let object = |j: usize| rd_x(buf + (n + 1 + j) * nm::TRANSFORM_V_SIZE);
    let dot = |a: [f32; 4], b: [f32; 4]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let o = object(i);
    // object = the parent's object, then the local: so the parent's object is this.
    let pq = qmul(o.q, conj(local.q));
    let pt = o.t - rotate(pq, local.t);
    let (mut found, mut count) = ([0u16; 4], 0);
    for j in (0..n).filter(|j| *j != i) {
        let x = object(j);
        if (x.t - pt).length() < 0.003 && libm::fabsf(dot(x.q, pq)) > 0.9995 {
            if count < found.len() {
                found[count] = j as u16;
            }
            count += 1;
        }
    }
    (
        found,
        count,
        pt.length() < 0.003 && libm::fabsf(pq[3]) > 0.9995,
    )
}

/// The clothes' bones that hang from the arms join the arms' lists, so that they turn with
/// them. From the pose as the game made it (before this skeleton is written to):
/// - a clothes' bone whose parent (by its local entry, [`parents_by_local`]) is at or below an
///   arm's bone turns as that bone does (0.9.4 log: the rings round the arms hang from the
///   forearm and from helper bones of the upper arm; a watch's bone from a forearm's helper);
/// - a clothes' bone with no such parent, within [`SIBLING_M`] of one of its sub-skeleton that
///   has one, turns as that one does, and so do the body's bones it hangs from (the watch's
///   other bones hang from two bones of the body at the wrist that are not the arm's) and what
///   is below those.
///
/// Returns a note for the log.
unsafe fn clothes_bind(
    skel: usize,
    arms: &mut [Arm; 2],
    first: u16,
    n_subs: u16,
    subs: &[[u16; 2]; MAX_SUBS],
) -> String {
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(MAX_BONES) as usize;
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let first = usize::from(first);
    if CLOTHES.load(Ordering::Relaxed) == 0 || n_subs == 0 {
        return String::from("; clothes' bones: none taken");
    }
    if n == 0
        || n - first.min(n) > MAX_CLOTH
        || !plausible(buf)
        || !readable(buf, (2 * n + 1) * nm::TRANSFORM_V_SIZE)
    {
        return String::from("; clothes' bones: the bone buffer cannot be read");
    }
    // (0.9.169) The parents by the skeleton's own table, and the places in the rest pose: learnt
    // again (VR off and on) the pose already has this module's arms, with the elbow bent. Its
    // locals no longer told the upper arm's clothes, and the nearest bone was the forearm's:
    // the sleeve went with the forearm, drawn out along it down to the hand.
    let table = rest_locals(skel, n);
    let rest = table.as_ref().map(|(l, p)| objects_from(l, p));
    let place = |i: usize| {
        rest.as_ref()
            .and_then(|r| r[i])
            .map_or_else(|| rd_x(buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE).t, |x| x.t)
    };
    // A bone's parent by the table, then what the pose says.
    let parents_of = |i: usize| {
        let (pose, k, _) = parents_by_local(buf, n, i);
        let mut found = [0u16; 5];
        let mut count = 0;
        if let Some(p) = table.as_ref().map(|(_, p)| p[i]).filter(|p| *p >= 0) {
            found[0] = p as u16;
            count = 1;
        }
        for b in &pose[..k.min(pose.len())] {
            found[count] = *b;
            count += 1;
        }
        (found, count)
    };
    // How a bone of the body turns: 0 not with an arm; else 1 + 3 * arm + (0 with the upper
    // arm, 1 with the forearm too, 2 with the hand too).
    let lists = *arms;
    let code_of = |b: u16| -> u8 {
        for (k, arm) in lists.iter().enumerate().filter(|(_, a)| a.ok != 0) {
            let has = |list: &[u16; MAX_DESC], count: u16| {
                list[..usize::from(count).min(MAX_DESC)].contains(&b)
            };
            if has(&arm.below_hand, arm.n_hand) {
                return 3 + 3 * k as u8;
            } else if has(&arm.below_fore, arm.n_fore) {
                return 2 + 3 * k as u8;
            } else if has(&arm.below_upper, arm.n_upper) {
                return 1 + 3 * k as u8;
            }
        }
        0
    };
    let mut goes = [0u8; MAX_CLOTH];
    let mut outer = [(0u16, 0u8); MAX_OUTER];
    let mut n_outer = 0;
    for sub in subs.iter().take(usize::from(n_subs).min(MAX_SUBS)) {
        let (start, count) = (usize::from(sub[0]), usize::from(sub[1]));
        if start < first || start + count > n {
            continue;
        }
        // By their parents.
        for i in start..start + count {
            let (found, k) = parents_of(i);
            goes[i - first] = found[..k.min(found.len())]
                .iter()
                .map(|b| code_of(*b))
                .find(|c| *c != 0)
                .unwrap_or(0);
        }
        // The others, by the nearest of the sub-skeleton that has one.
        for i in start..start + count {
            if goes[i - first] != 0 {
                continue;
            }
            let near = (start..start + count)
                .filter(|j| goes[*j - first] & 0x7F != 0 && goes[*j - first] & 0x80 == 0)
                .map(|j| ((place(j) - place(i)).length(), j))
                .filter(|(d, _)| *d <= SIBLING_M)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, j)) = near else { continue };
            let code = goes[j - first];
            goes[i - first] = code | 0x80;
            let (found, k) = parents_of(i);
            for b in found[..k.min(found.len())]
                .iter()
                .filter(|b| usize::from(**b) < first && code_of(**b) == 0)
            {
                if !outer[..n_outer].iter().any(|(o, _)| o == b) && n_outer < MAX_OUTER {
                    outer[n_outer] = (*b, code);
                    n_outer += 1;
                }
            }
        }
    }
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    let parents: usize = if plausible(data) {
        rd(data + nm::SKEL_DATA_PARENTS)
    } else {
        0
    };
    let parents_told = plausible(parents) && readable(parents, 2 * first.max(1));
    // (0.9.208) A watch hangs from a loose bone of the body that the game puts by its own wrist;
    // in the rest pose it is elsewhere, so nothing above finds it, and with a rifle in the hands
    // the watch stayed in the air by the game's arm. It goes with the forearm or the hand that
    // it is beside in the pose.
    if parents_told {
        let up: Vec<i32> = (0..first)
            .map(|b| i32::from(rd::<i16>(parents + 2 * b)))
            .collect();
        let now = |i: usize| rd_x(buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE).t;
        for sub in subs.iter().take(usize::from(n_subs).min(MAX_SUBS)) {
            let (start, count) = (usize::from(sub[0]), usize::from(sub[1]));
            if start < first
                || start + count > n
                || !goes[start - first..start + count - first]
                    .iter()
                    .any(|c| *c != 0 && c & 0x80 == 0 && (c - 1) % 3 != 0)
            {
                continue;
            }
            for i in start..start + count {
                if goes[i - first] != 0 {
                    continue;
                }
                let (found, k) = parents_of(i);
                let Some(top) = found[..k.min(found.len())]
                    .iter()
                    .filter(|b| usize::from(**b) < first && code_of(**b) == 0)
                    .find_map(|b| loose_top(&up, usize::from(*b)))
                else {
                    continue;
                };
                let by_pose = (start..start + count)
                    .filter(|j| {
                        let c = goes[*j - first];
                        c != 0 && c & 0x80 == 0 && (c - 1) % 3 != 0
                    })
                    .map(|j| ((now(j) - now(i)).length(), goes[j - first]))
                    .filter(|(d, _)| *d <= SIBLING_M)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, c)| c);
                // Learnt again with this module's arms in the pose, the game's wrist is not
                // where the watch's other bones are: as it was found before.
                let key = (first as u32) << 16 | top as u32;
                let code = match by_pose {
                    Some(c) => {
                        LOOSE[0].store(key, Ordering::Relaxed);
                        LOOSE[1].store(u32::from(c), Ordering::Relaxed);
                        c
                    }
                    None if LOOSE[0].load(Ordering::Relaxed) == key => {
                        LOOSE[1].load(Ordering::Relaxed) as u8
                    }
                    None => continue,
                };
                if code == 0 {
                    continue;
                }
                goes[i - first] = code | 0x80;
                if !outer[..n_outer].iter().any(|(o, _)| usize::from(*o) == top)
                    && n_outer < MAX_OUTER
                {
                    outer[n_outer] = (top as u16, code);
                    n_outer += 1;
                }
            }
        }
    }
    // What is below those bones of the body.
    if parents_told {
        let tops = n_outer;
        for b in 0..first as u16 {
            let mut i = i32::from(rd::<i16>(parents + 2 * usize::from(b)));
            for _ in 0..64 {
                if i < 0 || i as usize >= first {
                    break;
                }
                if let Some((_, code)) = outer[..tops].iter().find(|(o, _)| i32::from(*o) == i) {
                    if code_of(b) == 0
                        && !outer[..n_outer].iter().any(|(o, _)| *o == b)
                        && n_outer < MAX_OUTER
                    {
                        outer[n_outer] = (b, *code);
                        n_outer += 1;
                    }
                    break;
                }
                i = i32::from(rd::<i16>(parents + 2 * i as usize));
            }
        }
    }
    // Into the lists.
    let mut note = String::from(
        "; clothes' bones with the arms (u upper arm, f forearm, h hand; ~ by a bone beside it):",
    );
    let mut full = false;
    let mut add = |arms: &mut [Arm; 2], bone: u16, code: u8| {
        let (k, part) = (usize::from((code & 0x7F) - 1) / 3, ((code & 0x7F) - 1) % 3);
        let arm = &mut arms[k];
        let mut push = |list: &mut [u16; MAX_DESC], count: &mut u16| {
            if list[..usize::from(*count)].contains(&bone) {
            } else if usize::from(*count) < MAX_DESC {
                list[usize::from(*count)] = bone;
                *count += 1;
            } else {
                full = true;
            }
        };
        push(&mut arm.below_upper, &mut arm.n_upper);
        if part >= 1 {
            push(&mut arm.below_fore, &mut arm.n_fore);
        }
        if part == 2 {
            push(&mut arm.below_hand, &mut arm.n_hand);
        }
        (["L", "R"][k], ["u", "f", "h"][usize::from(part)])
    };
    for (j, code) in goes.iter().enumerate().filter(|(_, c)| **c != 0) {
        let (side, part) = add(arms, (first + j) as u16, *code);
        note.push_str(&format!(
            " {}{}{side}{part}",
            first + j,
            if code & 0x80 != 0 { "~" } else { "" }
        ));
    }
    note.push_str("; the body's bones they hang from, outside the arms:");
    for (b, code) in &outer[..n_outer] {
        let (side, part) = add(arms, *b, *code);
        note.push_str(&format!(" {b}{side}{part}"));
    }
    if full {
        note.push_str("; (a list is full: some were left out)");
    }
    note
}

/// The loose bone a watch was last found on (the body's bones << 16 | the bone; 0: none yet) and
/// how it turns ([`clothes_bind`]'s code).
static LOOSE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// The most bones of a loose bone and what hangs from it.
const MAX_BELOW_LOOSE: usize = 8;

/// The bone under the root that `bone` is or hangs from, if only a few hang from it (a loose bone
/// that the game puts somewhere, not the hips). `up`: each bone's parent (less than 0: none).
fn loose_top(up: &[i32], bone: usize) -> Option<usize> {
    let top_of = |b: usize| {
        let mut b = b;
        for _ in 0..64 {
            let p = usize::try_from(*up.get(b)?).ok()?;
            if up.get(p).is_some_and(|q| *q < 0) {
                return Some(b);
            }
            b = p;
        }
        None
    };
    let top = top_of(bone)?;
    ((0..up.len()).filter(|b| top_of(*b) == Some(top)).count() <= MAX_BELOW_LOOSE).then_some(top)
}

/// How far `p` is from the stretch from `a` to `b`, and how far along it the nearest point is
/// (0 at `a`, 1 at `b`).
pub fn to_stretch(p: Vec3, a: Vec3, b: Vec3) -> (f32, f32) {
    let ab = b - a;
    let len2 = ab.dot(ab);
    let f = if len2 > 1.0e-9 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((p - (a + ab * f)).length(), f)
}

/// Each bone's place in the skeleton's own space from every bone's place below its parent
/// (`parents`: an index, or less than 0 for none; a parent may come after its child). `None`
/// for a bone whose parents do not end (or are not in the list).
pub fn objects_from(locals: &[Xform], parents: &[i32]) -> Vec<Option<Xform>> {
    let n = locals.len().min(parents.len());
    let mut out: Vec<Option<Xform>> = Vec::new();
    out.resize(n, None);
    for _ in 0..64 {
        let mut more = false;
        for i in 0..n {
            if out[i].is_some() {
                continue;
            }
            let p = parents[i];
            if p < 0 {
                out[i] = Some(locals[i]);
                more = true;
            } else if (p as usize) < n && p as usize != i {
                if let Some(parent) = out[p as usize] {
                    out[i] = Some(parent.then(locals[i]));
                    more = true;
                }
            }
        }
        if !more {
            break;
        }
    }
    out
}

/// Does an arm carry a bone? `rest_arm`, `now_arm`: the upper arm, the forearm and the hand in
/// the rest pose and in the pose of the moment; `rest`, `now`: where the bone is in each.
/// `None`: the bone is not on the arm in the rest pose. Else the arm's bone it keeps its place
/// on best (0 upper arm, 1 forearm, 2 hand; of those within a centimetre of the best, the one
/// it lies along in the rest pose) and how far (m) that place moved between the two poses:
/// next to nothing for a bone the arm carries, as far as the arm went for one that stays with
/// the body.
pub fn rides_on(
    rest_arm: &[Xform; 3],
    now_arm: &[Xform; 3],
    rest: Vec3,
    now: Vec3,
) -> Option<(usize, f32)> {
    let [s, e, w] = [rest_arm[0].t, rest_arm[1].t, rest_arm[2].t];
    let tip = w + unit(w - e).map_or(Vec3::new(0.0, 0.0, 0.0), |d| d * HAND_M);
    let (du, fu) = to_stretch(rest, s, e);
    let along = [du, to_stretch(rest, e, w).0, to_stretch(rest, w, tip).0];
    let on = (du <= ON_ARM_M && fu >= ON_ARM_FROM) || along[1] <= ON_ARM_M || along[2] <= ON_ARM_M;
    if !on {
        return None;
    }
    let place = |bone: &Xform, p: Vec3| rotate(conj(bone.q), p - bone.t);
    let off = [0, 1, 2].map(|i| (place(&rest_arm[i], rest) - place(&now_arm[i], now)).length());
    let best = off.iter().fold(f32::INFINITY, |a, b| a.min(*b));
    (0..3)
        .filter(|i| off[*i] <= best + 0.01)
        .min_by(|a, b| along[*a].total_cmp(&along[*b]))
        .map(|i| (i, off[i]))
}

/// Every bone's place in the skeleton's rest pose, in the skeleton's own axes (0.9.34).
///
/// # Safety
/// As [`rest_turns`].
pub(crate) unsafe fn rest_objects(skel: usize, n: usize) -> Option<Vec<Option<Xform>>> {
    let (locals, parents) = rest_locals(skel, n)?;
    Some(objects_from(&locals, &parents))
}

/// The turns of `bones` in the skeleton's rest pose, in the skeleton's own axes (0.9.32, for the
/// search for skinning matrices: a palette holds a bone's turn times its rest turn undone).
///
/// # Safety
/// `skel` must be a live skeleton with `n` bones in its buffer.
pub(crate) unsafe fn rest_turns(skel: usize, n: usize, bones: &[usize]) -> Option<Vec<[f32; 4]>> {
    let (locals, parents) = rest_locals(skel, n)?;
    let rest = objects_from(&locals, &parents);
    bones
        .iter()
        .map(|&b| rest.get(b).copied().flatten().map(|x| x.q))
        .collect()
}

/// Every bone's default place below its parent and its parent, from the skeleton's data (the
/// body's bones first, then each sub-skeleton's), for the `n` bones of the buffer.
unsafe fn rest_locals(skel: usize, n: usize) -> Option<(Vec<Xform>, Vec<i32>)> {
    let count = (rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS) as usize).min(MAX_SUBS + 1);
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize;
    if count == 0 || primary == 0 || primary > n {
        return None;
    }
    let mut locals: Vec<Xform> = Vec::with_capacity(n);
    for k in 0..count {
        let data: usize = rd(skel + nm::SKEL_DATA_ARRAY + 8 * k);
        if !plausible(data) || !readable(data, nm::SKEL_DATA_NUM_BONES + 2) {
            return None;
        }
        let bones = usize::from(rd::<u16>(data + nm::SKEL_DATA_NUM_BONES));
        let at: usize = rd(data + nm::SKEL_DATA_BONES);
        if bones == 0 {
            continue;
        }
        if !plausible(at) || !readable(at, bones * BONE_DATA_SIZE) || locals.len() + bones > n {
            return None;
        }
        for j in 0..bones {
            locals.push(rd_x(at + j * BONE_DATA_SIZE));
        }
    }
    let table: usize = rd(rd::<usize>(skel + nm::SKEL_DATA_ARRAY) + nm::SKEL_DATA_PARENTS);
    let extra: usize = rd(skel + SKEL_EXTRA_PARENTS);
    if locals.len() != n || !plausible(table) || !readable(table, 2 * primary) {
        return None;
    }
    if n > primary && (!plausible(extra) || !readable(extra, 2 * (n - primary))) {
        return None;
    }
    let parents = (0..n)
        .map(|i| {
            i32::from(if i < primary {
                rd::<i16>(table + 2 * i)
            } else {
                rd::<i16>(extra + 2 * (i - primary))
            })
        })
        .collect();
    Some((locals, parents))
}

/// Adds `bone` to an arm's lists, to turn as its part does (0 with the upper arm, 1 with the
/// forearm too, 2 with the hand too). `false`: a list is full.
fn join(arm: &mut Arm, bone: u16, part: usize) -> bool {
    fn push(list: &mut [u16; MAX_DESC], count: &mut u16, bone: u16) -> bool {
        let have = usize::from(*count).min(MAX_DESC);
        if list[..have].contains(&bone) {
            true
        } else if have < MAX_DESC {
            list[have] = bone;
            *count += 1;
            true
        } else {
            false
        }
    }
    let mut ok = push(&mut arm.below_upper, &mut arm.n_upper, bone);
    if part >= 1 {
        ok &= push(&mut arm.below_fore, &mut arm.n_fore, bone);
    }
    if part >= 2 {
        ok &= push(&mut arm.below_hand, &mut arm.n_hand, bone);
    }
    ok
}

/// The bones that ride on an arm without hanging from it join the arm's lists (after
/// [`clothes_bind`]; from the pose as the game made it). A bone of the body or of the clothes
/// that is not in the arm's lists, is not the arm's parent or above it, and is not one of the
/// shoulder's helpers (those turn by [`shoulder_weight`]) joins when [`rides_on`] says the arm
/// carries it: it is on the arm in the rest pose and in the same place on the arm now.
///
/// Returns a note for the log: the bones taken (`bone<parent`, arm and part, how far its place
/// on the arm moved in cm) and the ones near an arm in the rest pose that the arm does not carry.
unsafe fn rest_bind(skel: usize, arms: &mut [Arm; 2]) -> String {
    if RIDERS.load(Ordering::Relaxed) == 0 {
        return String::from("; bones riding on the arms: not looked for (body_follow is off)");
    }
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(MAX_BONES) as usize;
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || !plausible(buf) || !readable(buf, (2 * n + 1) * nm::TRANSFORM_V_SIZE) {
        return String::from("; bones riding on the arms: the bone buffer cannot be read");
    }
    let Some((locals, parents)) = rest_locals(skel, n) else {
        return String::from("; bones riding on the arms: the rest pose cannot be read");
    };
    let rest = objects_from(&locals, &parents);
    let now = |i: usize| rd_x(buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE);
    let mut note = String::from("; bones riding on the arms, outside them (bone<parent, arm and part, cm its place on the arm moved from the rest pose):");
    let mut loose = String::new();
    let mut about = String::new();
    let (mut n_loose, mut taken, mut full) = (0usize, 0usize, false);
    for k in 0..2 {
        let (arm, other) = (arms[k], arms[1 - k]);
        let ids = [arm.upper, arm.fore, arm.hand].map(usize::from);
        if arm.ok == 0 || ids.iter().any(|i| *i >= n) {
            continue;
        }
        let side = ["L", "R"][k];
        let (Some(ru), Some(rf), Some(rh)) = (rest[ids[0]], rest[ids[1]], rest[ids[2]]) else {
            about.push_str(&format!(" {side} arm: no rest pose;"));
            continue;
        };
        let (rest_arm, now_arm) = ([ru, rf, rh], [now(ids[0]), now(ids[1]), now(ids[2])]);
        let turned = match (unit(rf.t - ru.t), unit(now_arm[1].t - now_arm[0].t)) {
            (Some(a), Some(b)) => libm::acosf(a.dot(b).clamp(-1.0, 1.0)).to_degrees(),
            _ => 0.0,
        };
        about.push_str(&format!(
            " {side} arm in the rest pose: shoulder ({:+.2}, {:+.2}, {:+.2}) elbow ({:+.2}, {:+.2}, {:+.2}) wrist ({:+.2}, {:+.2}, {:+.2}), now {turned:.0} degrees from it;",
            ru.t.x, ru.t.y, ru.t.z, rf.t.x, rf.t.y, rf.t.z, rh.t.x, rh.t.y, rh.t.z
        ));
        // The upper arm's parent and what is above it.
        let mut above = [u16::MAX; 64];
        let mut i = parents[ids[0]];
        for slot in above.iter_mut() {
            if i < 0 || i as usize >= n {
                break;
            }
            *slot = i as u16;
            i = parents[i as usize];
        }
        let has = |list: &[u16], count: u16, b: u16| {
            list[..usize::from(count).min(list.len())].contains(&b)
        };
        // For the log: what is near the arm as the game has it now and is not in its lists
        // (with the arm hanging, the thigh's bones too).
        let [ns, ne, nw] = [now_arm[0].t, now_arm[1].t, now_arm[2].t];
        let tip = nw + unit(nw - ne).map_or(Vec3::new(0.0, 0.0, 0.0), |d| d * HAND_M);
        let mut near_now = 0;
        about.push_str(&format!(" near the {side} arm now, outside both arms' lists (bone<parent, cm from the arm's line; u f h the nearest part):"));
        for (b, parent) in parents.iter().enumerate() {
            let b16 = b as u16;
            if has(&arm.below_upper, arm.n_upper, b16)
                || has(&arm.near, arm.n_near, b16)
                || above.contains(&b16)
            {
                continue;
            }
            if other.ok != 0
                && (has(&other.below_upper, other.n_upper, b16)
                    || has(&other.near, other.n_near, b16))
            {
                continue;
            }
            let p = now(b).t;
            let (du, fu) = to_stretch(p, ns, ne);
            let d = [
                if fu >= ON_ARM_FROM { du } else { f32::INFINITY },
                to_stretch(p, ne, nw).0,
                to_stretch(p, nw, tip).0,
            ];
            let part = (0..3).min_by(|x, y| d[*x].total_cmp(&d[*y])).unwrap_or(0);
            if d[part] <= NEAR_NOW_M {
                near_now += 1;
                if near_now <= MAX_LOOSE {
                    about.push_str(&format!(
                        " {b}<{parent}{}{:.0}",
                        ["u", "f", "h"][part],
                        d[part] * 100.0
                    ));
                }
            }
        }
        about.push_str(&format!(" ({near_now} in all);"));
        if turned < MIN_TURN_DEG {
            about.push_str(&format!(
                " (too near its rest pose to tell what the {side} arm carries);"
            ));
            continue;
        }
        for b in 0..n {
            let b16 = b as u16;
            if has(&arm.below_upper, arm.n_upper, b16)
                || has(&arm.near, arm.n_near, b16)
                || above.contains(&b16)
                || (other.ok != 0 && has(&other.below_upper, other.n_upper, b16))
            {
                continue;
            }
            let Some(r) = rest[b] else { continue };
            let Some((part, off)) = rides_on(&rest_arm, &now_arm, r.t, now(b).t) else {
                continue;
            };
            let label = format!(
                " {b}<{}{side}{}{:.0}",
                parents[b],
                ["u", "f", "h"][part],
                off * 100.0
            );
            if off <= CARRIED_M {
                full |= !join(&mut arms[k], b16, part);
                taken += 1;
                note.push_str(&label);
            } else if n_loose < MAX_LOOSE {
                n_loose += 1;
                loose.push_str(&label);
            } else {
                n_loose += 1;
            }
        }
    }
    if taken == 0 {
        note.push_str(" none");
    }
    note.push_str(&format!(
        "; near an arm in the rest pose but not carried by it ({n_loose}):{loose}"
    ));
    if full {
        note.push_str("; (a list is full: some were left out)");
    }
    note.push(';');
    note.push_str(&about);
    // The clothes' bones' parents by the skeleton's table against what the pose says
    // ([`parents_by_local`]): do they agree, and what does the table say where the pose is silent?
    let primary = (rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize).min(n);
    if n > primary && n - primary <= MAX_CLOTH {
        let (mut agree, mut differ, mut silent) = (0, 0, 0);
        let mut told = String::new();
        for (i, parent) in parents.iter().enumerate().skip(primary) {
            let (found, k, _) = parents_by_local(buf, n, i);
            if k == 0 {
                silent += 1;
                if silent <= 32 {
                    told.push_str(&format!(" {i}<{parent}"));
                }
            } else if found[..k.min(found.len())]
                .iter()
                .any(|f| i32::from(*f) == *parent)
                || k > found.len()
            {
                agree += 1;
            } else {
                differ += 1;
            }
        }
        note.push_str(&format!(" clothes' parents by the skeleton's table: {agree} as the pose says, {differ} not, {silent} the pose does not tell:{told};"));
    }
    note
}

/// One look at the pose as the game made it (before this detour writes): every bone that is
/// not in the arms' lists against every part of the arms it is near. `object`: a bone's place in
/// the skeleton's space; `segs`: per part (see [`SEGS`]) its bone's place and its far end (the
/// next joint; `None`: that arm was not found). What is kept per bone and part: the bone's
/// place and turn in the part's axes, and the part's far end and turn in the axes of the bone's
/// parent, both against the first look. A bone carried by the part keeps the first while the
/// second changes; a bone of the torso that the arm merely passes does not.
fn follow_look(
    t: &mut Track,
    n: usize,
    object: &dyn Fn(usize) -> Xform,
    segs: &[Option<(Xform, Vec3)>; SEGS],
) {
    let n = n.min(TRACK_BONES);
    let arr = |v: Vec3| [v.x, v.y, v.z];
    let far = |a: [f32; 3], b: [f32; 3]| Vec3::new(a[0] - b[0], a[1] - b[1], a[2] - b[2]).length();
    let dot = |a: [f32; 4], b: [f32; 4]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    for (j, seg) in segs.iter().enumerate() {
        if let Some((_, end)) = seg {
            if t.looks == 0 {
                t.end0[j] = arr(*end);
            } else {
                t.swing[j] = t.swing[j].max(far(arr(*end), t.end0[j]));
            }
        }
    }
    for b in 0..n {
        if t.dead[b] & ALL_PARTS == ALL_PARTS {
            continue;
        }
        let x = object(b);
        let parent = match usize::from(t.up[b]) {
            0 => Xform::IDENTITY,
            p if p <= n => object(p - 1),
            _ => {
                t.dead[b] |= ALL_PARTS;
                continue;
            }
        };
        for (j, seg) in segs.iter().enumerate() {
            if t.dead[b] & (1 << j) != 0 {
                continue;
            }
            let Some((part, end)) = seg else {
                t.dead[b] |= 1 << j;
                continue;
            };
            let d = to_stretch(x.t, part.t, *end).0;
            if d.is_nan() || d > FOLLOW_NEAR_M {
                t.dead[b] |= 1 << j;
                continue;
            }
            let c = arr(rotate(conj(part.q), x.t - part.t));
            let q = qmul(conj(part.q), x.q);
            let m = arr(rotate(conj(parent.q), *end - parent.t));
            let s = qmul(conj(parent.q), part.q);
            let pair = &mut t.pairs[b][j];
            if pair.looks == 0 {
                (pair.c0, pair.q0, pair.m0, pair.s0) = (c, q, m, s);
            } else {
                pair.dev = pair.dev.max(far(c, pair.c0));
                pair.rdev = pair.rdev.max(1.0 - dot(q, pair.q0).abs());
                pair.moved = pair.moved.max(far(m, pair.m0));
                pair.turn = pair.turn.max(1.0 - dot(s, pair.s0).abs());
            }
            pair.d = d;
            pair.looks = pair.looks.saturating_add(1);
        }
    }
    t.looks = t.looks.saturating_add(1);
}

/// What the looks at a bone and a part say. `None`: too few looks, or the part has not moved
/// enough seen from the bone's parent. Else: does the bone follow the part, how far its place
/// on the part varied and how far the part went (m), how much its turn against the part varied
/// and how much the part turned (degrees).
fn follow_judge(p: &Pair) -> Option<(bool, f32, f32, f32, f32)> {
    if p.looks < FOLLOW_LOOKS || p.moved.is_nan() || p.moved < FOLLOW_MOVED_M {
        return None;
    }
    let deg = |v: f32| 2.0 * libm::acosf((1.0 - v).clamp(-1.0, 1.0)).to_degrees();
    let (r, turned) = (deg(p.rdev), deg(p.turn));
    let ok = p.dev <= FOLLOW_KEEP_M.max(FOLLOW_KEEP * p.moved)
        && r <= FOLLOW_KEEP_DEG.max(FOLLOW_TURN * turned);
    Some((ok, p.dev, p.moved, r, turned))
}

/// The part a bone follows by its own looks, if any: the one it keeps its place on best; of
/// those within half a centimetre of the best, the one whose line it is nearest to.
fn follow_part(t: &Track, b: usize) -> Option<usize> {
    if b >= TRACK_BONES || t.dead[b] & ALL_PARTS == ALL_PARTS {
        return None;
    }
    let mut best: Option<(usize, f32, f32)> = None;
    for j in 0..SEGS {
        if t.dead[b] & (1 << j) != 0 {
            continue;
        }
        let p = &t.pairs[b][j];
        if let Some((true, dev, ..)) = follow_judge(p) {
            let better = match best {
                None => true,
                Some((_, bd, bdist)) => {
                    dev + 0.005 < bd || ((dev - bd).abs() <= 0.005 && p.d < bdist)
                }
            };
            if better {
                best = Some((j, dev, p.d));
            }
        }
    }
    best.map(|(j, ..)| j)
}

/// The bones that follow a part of an arm, with their parts: first those that do by their own
/// looks, then (from `direct` on) the bones below one of them that are not in the arms' lists.
fn follow_find(t: &Track) -> ([u16; MAX_EXTRA], [u8; MAX_EXTRA], usize, usize) {
    let n = (t.n as usize).min(TRACK_BONES);
    let (mut bone, mut seg, mut count) = ([0u16; MAX_EXTRA], [0u8; MAX_EXTRA], 0usize);
    let mut of = [u8::MAX; TRACK_BONES];
    for (b, slot) in of.iter_mut().enumerate().take(n) {
        if let Some(j) = follow_part(t, b) {
            *slot = j as u8;
            if count < MAX_EXTRA {
                (bone[count], seg[count]) = (b as u16, j as u8);
                count += 1;
            }
        }
    }
    let direct = count;
    for b in 0..n {
        if of[b] != u8::MAX || t.dead[b] == LISTED {
            continue;
        }
        let mut up = usize::from(t.up[b]);
        for _ in 0..32 {
            if up == 0 || up > n || t.dead[up - 1] == LISTED {
                break;
            }
            if of[up - 1] != u8::MAX {
                if count < MAX_EXTRA {
                    (bone[count], seg[count]) = (b as u16, of[up - 1]);
                    count += 1;
                }
                break;
            }
            up = usize::from(t.up[up - 1]);
        }
    }
    (bone, seg, count, direct)
}

/// Starts the looks over for the skeleton as it is now: the bones' parents (the body's table,
/// then the skeleton's own for the bones past the body's), and the bones that are never looked
/// at: those in the arms' lists (they turn already) and the upper arms' parents and what is
/// above them.
unsafe fn follow_reset(t: &mut Track, skel: usize, rig: &Rig, n: u32, sig: usize) {
    // SAFETY: all zero is a valid `Track` (numbers only).
    core::ptr::write_bytes(t as *mut Track, 0, 1);
    t.sig = sig;
    t.bad = 1;
    let count = n as usize;
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize;
    let body: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if count == 0
        || count > TRACK_BONES
        || primary == 0
        || primary > count
        || !plausible(body)
        || !readable(body, nm::SKEL_DATA_PARENTS + 8)
    {
        return;
    }
    let table: usize = rd(body + nm::SKEL_DATA_PARENTS);
    let extra: usize = rd(skel + SKEL_EXTRA_PARENTS);
    if !plausible(table)
        || !readable(table, 2 * primary)
        || (count > primary && (!plausible(extra) || !readable(extra, 2 * (count - primary))))
    {
        return;
    }
    for b in 0..count {
        let p = if b < primary {
            rd::<i16>(table + 2 * b)
        } else {
            rd::<i16>(extra + 2 * (b - primary))
        };
        t.up[b] = if p >= 0 && (p as usize) < count && p as usize != b {
            p as u16 + 1
        } else {
            0
        };
    }
    for arm in rig.arms.iter().filter(|a| a.ok != 0) {
        let lists = arm
            .below_upper
            .iter()
            .take(usize::from(arm.n_upper).min(MAX_DESC))
            .chain(arm.near.iter().take(usize::from(arm.n_near).min(MAX_NEAR)));
        for b in lists.map(|b| usize::from(*b)).filter(|b| *b < count) {
            t.dead[b] = LISTED;
        }
        let mut up = usize::from(arm.upper_parent) + 1;
        for _ in 0..64 {
            if up == 0 || up > count {
                break;
            }
            t.dead[up - 1] = LISTED;
            up = usize::from(t.up[up - 1]);
        }
    }
    t.n = n;
    t.bad = 0;
}

/// At each of the player's calls, before anything is written: one more look
/// ([`follow_look`]; one call in eight once there are many), and every sixteenth look what
/// follows the arms is found again and told to [`pose_arms`] when it has changed.
unsafe fn follow_step(skel: usize, rig: &Rig, n: u32, buf: usize) {
    let sig = SIG.load(Ordering::Acquire);
    TRACK.with(1, |t| {
        if t.sig != sig || (t.n != n && t.bad == 0) {
            follow_reset(t, skel, rig, n, sig);
        }
        if t.bad != 0 {
            return;
        }
        t.calls = t.calls.wrapping_add(1);
        if t.looks >= 3000 && t.calls % 8 != 0 {
            return;
        }
        let object = |i: usize| rd_x(buf + (n as usize + 1 + i) * nm::TRANSFORM_V_SIZE);
        let mut segs: [Option<(Xform, Vec3)>; SEGS] = [None; SEGS];
        for (k, arm) in rig.arms.iter().enumerate() {
            if arm.ok == 0
                || [arm.upper, arm.fore, arm.hand]
                    .iter()
                    .any(|b| u32::from(*b) >= n)
            {
                continue;
            }
            let (u, f, h) = (
                object(usize::from(arm.upper)),
                object(usize::from(arm.fore)),
                object(usize::from(arm.hand)),
            );
            // The hand's far end: a hand's length along its own x (its fingers' way).
            segs[3 * k] = Some((u, f.t));
            segs[3 * k + 1] = Some((f, h.t));
            segs[3 * k + 2] = Some((h, h.t + rotate(h.q, Vec3::new(0.10, 0.0, 0.0))));
        }
        follow_look(t, n as usize, &object, &segs);
        if t.looks % 16 == 0 {
            let (bone, seg, count, direct) = follow_find(t);
            let found = Extra {
                skel,
                bones: n,
                n: count as u32,
                direct: direct as u32,
                bone,
                seg,
            };
            if EXTRA.read() != Some(found) {
                EXTRA.write(found);
            }
        }
    });
}

/// For the log, from the home thread: which bones follow the arms, each time that changes.
pub fn tell_followers() {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    static SUM: AtomicU32 = AtomicU32::new(0);
    if FOLLOW.load(Ordering::Relaxed) == 0 {
        return;
    }
    let Some(e) = EXTRA.read() else { return };
    let n = (e.n as usize).min(MAX_EXTRA);
    let sum = (0..n).fold(e.bones ^ e.n << 16, |a, i| {
        a.wrapping_mul(31)
            .wrapping_add(u32::from(e.bone[i]) << 4 | u32::from(e.seg[i]))
    });
    if SUM.swap(sum, Ordering::Relaxed) == sum || TOLD.fetch_add(1, Ordering::Relaxed) >= 60 {
        return;
    }
    let mut s = String::new();
    for i in 0..n {
        let j = usize::from(e.seg[i]) % SEGS;
        s.push_str(&format!(
            " {}{}{}{}",
            if i < e.direct as usize { "" } else { "+" },
            e.bone[i],
            ["L", "R"][j / 3],
            ["u", "f", "h"][j % 3]
        ));
    }
    viper::log!(
        "vr arms: of {} bones {n} follow the arms without hanging from them:{s}",
        e.bones
    );
}

/// For the log: what the looks say so far.
fn follow_note() -> String {
    let on = FOLLOW.load(Ordering::Relaxed) != 0;
    let side = |j: usize| format!("{}{}", ["L", "R"][j / 3], ["u", "f", "h"][j % 3]);
    let told = TRACK.with(2_000_000, |t| {
        if t.bad != 0 {
            return String::from(" the bones' parents could not be read");
        }
        if t.looks == 0 {
            return String::from(" no looks yet");
        }
        let n = (t.n as usize).min(TRACK_BONES);
        let mut s = format!(" {} looks at {} bones outside the arms' lists; the game's arms went (cm, each part's far end):", t.looks, (0..n).filter(|b| t.dead[*b] != LISTED).count());
        for j in 0..SEGS {
            s.push_str(&format!(" {} {:.0}", side(j), t.swing[j] * 100.0));
        }
        let numbers = |b: usize, j: usize| match follow_judge(&t.pairs[b][j]) {
            Some((_, dev, moved, r, turned)) => format!("{b}<{}{} {:.1}/{:.0} {:.0}/{:.0}", i32::from(t.up[b]) - 1, side(j), dev * 100.0, moved * 100.0, r, turned),
            None => format!("{b}<{}{}", i32::from(t.up[b]) - 1, side(j)),
        };
        let (bone, seg, count, direct) = follow_find(t);
        s.push_str("; they follow a part (bone<parent and part, cm its place on the part varied / cm the part went seen from its parent, degrees its turn varied / the part turned):");
        if direct == 0 {
            s.push_str(" none");
        }
        for i in 0..direct {
            s.push(' ');
            s.push_str(&numbers(usize::from(bone[i]), usize::from(seg[i])));
        }
        if count > direct {
            s.push_str("; below them:");
            for i in direct..count {
                s.push_str(&format!(" {}<{}{}", bone[i], i32::from(t.up[usize::from(bone[i])]) - 1, side(usize::from(seg[i]))));
            }
        }
        if count == MAX_EXTRA {
            s.push_str(" (the list is full)");
        }
        // Those that nearly do (their place varied by less than [`FOLLOW_NEARLY`] of the way).
        let (mut nearly, mut shown) = (0, String::new());
        for b in 0..n {
            if t.dead[b] & ALL_PARTS == ALL_PARTS || follow_part(t, b).is_some() {
                continue;
            }
            let best = (0..SEGS)
                .filter(|j| t.dead[b] & (1 << j) == 0)
                .filter_map(|j| follow_judge(&t.pairs[b][j]).filter(|v| v.1 <= FOLLOW_NEARLY * v.2).map(|v| (j, v.1 / v.2)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((j, _)) = best {
                nearly += 1;
                if nearly <= 32 {
                    shown.push(' ');
                    shown.push_str(&numbers(b, j));
                }
            }
        }
        s.push_str(&format!("; nearly ({nearly}):{shown}"));
        s
    });
    format!(" | bones that follow the game's arms without hanging from them (arm_follow {}; {} turned at the last call):{}", if on { "on" } else { "off" }, FOLLOWED.load(Ordering::Relaxed), told.unwrap_or_else(|| String::from(" busy")))
}

/// What tells one set of bones from another in the same skeleton (other clothes bring other
/// sub-skeletons): the counts and where each sub-skeleton's data is.
unsafe fn signature(skel: usize) -> usize {
    let count = (rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS) as usize).min(MAX_SUBS + 1);
    // (Not where the buffer is: that changes while the bones stay the same.)
    let mut sig = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize ^ (count << 24);
    for k in 0..count {
        sig = sig.rotate_left(9) ^ rd::<usize>(skel + nm::SKEL_DATA_ARRAY + 8 * k);
    }
    sig | 1
}

/// For the log, from the pose as the game made it (before this skeleton is written to): per
/// clothes' bone, the bone its local entry is told from ([`parents_by_local`]): `i<p`; `i<r`:
/// the root entry; `i<?`: no bone is there; `+n`: n more bones are there too.
unsafe fn hierarchy_note(
    skel: usize,
    first: u16,
    n_subs: u16,
    subs: &[[u16; 2]; MAX_SUBS],
) -> String {
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(MAX_BONES) as usize;
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n == 0 || !plausible(buf) || !readable(buf, (2 * n + 1) * nm::TRANSFORM_V_SIZE) {
        return String::from("vr arms: parents: the bone buffer cannot be read");
    }
    let mut s = String::from("vr arms: parents of the clothes' bones (by their local entries):");
    for (si, sub) in subs
        .iter()
        .take(usize::from(n_subs).min(MAX_SUBS))
        .enumerate()
    {
        let (start, count) = (usize::from(sub[0]), usize::from(sub[1]));
        if start < usize::from(first) || start + count > n {
            continue;
        }
        s.push_str(&format!(" [{}]", si + 1));
        for i in start..start + count {
            match parents_by_local(buf, n, i) {
                (found, 1, _) => s.push_str(&format!(" {i}<{}", found[0])),
                (found, k, _) if k > 1 => s.push_str(&format!(" {i}<{}+{}", found[0], k - 1)),
                (_, _, true) => s.push_str(&format!(" {i}<r")),
                _ => s.push_str(&format!(" {i}<?")),
            }
        }
        s.push(';');
    }
    s
}

/// For the log: the skeleton's counts and first fields, `clothes` (the note of [`sub_ranges`]),
/// and the bones past the primary ones (the clothes'): each one's place in the ped's axes.
unsafe fn bones_note(skel: usize, clothes: &str) -> String {
    let (primary, total, active) = (
        rd::<u32>(skel + nm::SKEL_PRIMARY_BONES),
        rd::<u32>(skel + nm::SKEL_TOTAL_BONES),
        rd::<u32>(skel + nm::SKEL_ACTIVE_BONES),
    );
    let mut s = format!(
        "vr arms: bones: primary {primary}, total {total}, active {active}, sub-skeletons {}",
        rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS)
    );
    s.push_str("; skeleton fields:");
    for off in (0..0x60usize).step_by(8) {
        let v: usize = rd(skel + off);
        s.push_str(&format!(" +{off:#x} {v:#x}"));
        if plausible(v) && readable(v, nm::SKEL_DATA_NUM_BONES + 2) {
            s.push_str(&format!(
                " (as data: {} bones)",
                rd::<u16>(v + nm::SKEL_DATA_NUM_BONES)
            ));
        }
    }
    s.push_str(clothes);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let n = active.min(MAX_BONES) as usize;
    if n == 0 || !plausible(buf) || !readable(buf, (2 * n + 1) * nm::TRANSFORM_V_SIZE) {
        s.push_str("; the bone buffer cannot be read");
        return s;
    }
    let first = (primary as usize).min(n);
    if n > first {
        s.push_str("; bones past the primary ones (index: place):");
        for i in first..n {
            let t = rd_x(buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE).t;
            s.push_str(&format!(" {i}: ({:+.2}, {:+.2}, {:+.2});", t.x, t.y, t.z));
        }
    }
    s
}

/// The bones of one arm of `skel`, by the ids of its upper arm, forearm and hand; and a note for
/// the log on the bones around the hand and the shoulder.
unsafe fn arm_bones(skel: usize, ids: [u32; 3]) -> Result<(Arm, String), String> {
    type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
    // SAFETY: verified site; signature as documented.
    let index: BoneIndex =
        core::mem::transmute::<usize, BoneIndex>(game_addr(g::SKEL_CONVERT_BONE_ID_TO_IDX.rva));
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if !plausible(data) {
        return Err("no skeleton data".into());
    }
    let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
    let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES).min(MAX_BONES);
    if !plausible(parents) {
        return Err("no parent table".into());
    }
    let mut found = [0u16; 3];
    for (slot, id) in found.iter_mut().zip(ids) {
        let mut i = -1i32;
        if !index(skel, id, &mut i) || i < 0 || i as u32 >= primary {
            return Err(format!(
                "bone {id:#x} is not in the skeleton (primary bones {primary})"
            ));
        }
        *slot = i as u16;
    }
    let [upper, fore, hand] = found;
    let (table, bones) = (parents, primary);
    let parent = |i: u16| rd::<i16>(table + 2 * usize::from(i));
    let (up, fp) = (parent(upper), parent(fore));
    if up < 0 || fp < 0 {
        return Err("an arm bone has no parent".into());
    }
    // Every bone at or below `top`.
    let below = |top: u16| -> Result<([u16; MAX_DESC], u16), String> {
        let (mut out, mut count) = ([0u16; MAX_DESC], 0usize);
        for b in 0..bones as u16 {
            let mut i = b as i32;
            for _ in 0..64 {
                if i == i32::from(top) {
                    if count == MAX_DESC {
                        return Err(format!("more than {MAX_DESC} bones below bone {top}"));
                    }
                    out[count] = b;
                    count += 1;
                    break;
                }
                if i < 0 || i as u32 >= bones {
                    break;
                }
                i = i32::from(parent(i as u16));
            }
        }
        Ok((out, count as u16))
    };
    let (below_upper, n_upper) = below(upper)?;
    let (below_fore, n_fore) = below(fore)?;
    if !below_upper[..usize::from(n_upper)].contains(&fore)
        || !below_fore[..usize::from(n_fore)].contains(&hand)
    {
        return Err(
            "the forearm is not below the upper arm, or the hand not below the forearm".into(),
        );
    }
    let hp = parent(hand);
    if hp < 0 {
        return Err("the hand has no parent".into());
    }
    let (below_hand, n_hand) = below(hand)?;
    // How many steps up from `b` its ancestor `top` is.
    let steps = |b: u16, top: u16| -> Option<usize> {
        let mut i = i32::from(b);
        for k in 0..64 {
            if i == i32::from(top) {
                return Some(k);
            }
            if i < 0 || i as u32 >= bones {
                return None;
            }
            i = i32::from(parent(i as u16));
        }
        None
    };
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let place = |b: u16| -> String {
        if !plausible(buf) {
            return String::new();
        }
        let t = rd_x(buf + usize::from(b) * nm::TRANSFORM_V_SIZE).t;
        format!(" at ({:.3}, {:.3}, {:.3})", t.x, t.y, t.z)
    };
    // The hand's children; those with two or more bones below them, one after another, are the
    // fingers.
    let (mut roots, mut knuckles, mut chains, mut n_roots) = (
        [0u16; MAX_ROOTS],
        [0u16; MAX_ROOTS],
        [0usize; MAX_ROOTS],
        0usize,
    );
    let in_hand = &below_hand[..usize::from(n_hand)];
    let depth = |c: u16| {
        in_hand
            .iter()
            .filter_map(|d| steps(*d, c))
            .max()
            .unwrap_or(0)
    };
    let mut note = String::new();
    note.push_str(&format!(
        "hand {hand} (parent {hp}, {n_hand} bones) has children:"
    ));
    for c in in_hand
        .iter()
        .copied()
        .filter(|c| i32::from(parent(*c)) == i32::from(hand))
    {
        let deep = depth(c);
        note.push_str(&format!(" {c} (chain of {}){}", deep + 1, place(c)));
        // The next bone of the chain: the child with the most bones below it, one after another.
        let next = in_hand
            .iter()
            .copied()
            .filter(|d| i32::from(parent(*d)) == i32::from(c))
            .max_by_key(|d| depth(*d));
        if let (true, Some(k)) = (deep >= 2 && n_roots < MAX_ROOTS, next) {
            (roots[n_roots], knuckles[n_roots], chains[n_roots]) = (c, k, deep);
            n_roots += 1;
            note.push_str(&format!(", then {k}{}", place(k)));
        }
        note.push(';');
    }
    // The thumb: the one finger whose chain is shorter than the others'.
    let shortest = chains[..n_roots].iter().copied().min().unwrap_or(0);
    let short = || (0..n_roots).filter(|i| chains[*i] == shortest);
    let thumb = if n_roots == 5 && short().count() == 1 {
        short().next().map_or(u16::MAX, |i| i as u16)
    } else {
        u16::MAX
    };
    // The hand's own axes from the rest pose's fingers.
    let rest_n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES).min(MAX_BONES) as usize;
    let rest_found = rest_locals(skel, rest_n).and_then(|(l, _)| {
        let mut pts = [Vec3::new(0.0, 0.0, 0.0); MAX_ROOTS];
        for i in 0..n_roots {
            let (a, b) = (
                l.get(usize::from(roots[i]))?,
                l.get(usize::from(knuckles[i]))?,
            );
            pts[i] = a.t + rotate(a.q, b.t);
        }
        hand_axes(
            &pts[..n_roots],
            (thumb != u16::MAX).then_some(usize::from(thumb)),
        )
    });
    let (rest_axes, rest_axes_ok) = match rest_found {
        Some((a, s)) => {
            note.push_str(&format!(
                " its own axes from the rest pose: fingers along [{:.3}, {:.3}, {:.3}], thumb's side [{:.3}, {:.3}, {:.3}];",
                a.x, a.y, a.z, s.x, s.y, s.z
            ));
            ([a.x, a.y, a.z, s.x, s.y, s.z], 1)
        }
        None => {
            note.push_str(
                " its own axes from the rest pose: NOT found (the live fingers' are used);",
            );
            ([0.0; 6], 0)
        }
    };
    if thumb != u16::MAX {
        note.push_str(&format!(
            " thumb by its chain: {};",
            roots[usize::from(thumb)]
        ));
    }
    // The shoulder: what else hangs from the upper arm's parent. Those with bones below them
    // turn with the upper arm (their place from the shoulder is in the note).
    let active = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let from_shoulder = |b: u16| -> String {
        if !plausible(buf) || u32::from(b) >= active || u32::from(upper) >= active {
            return String::new();
        }
        let object =
            |i: u16| rd_x(buf + (active as usize + 1 + usize::from(i)) * nm::TRANSFORM_V_SIZE).t;
        let d = object(b) - object(upper);
        format!(" ({:+.2}, {:+.2}, {:+.2})", d.x, d.y, d.z)
    };
    let (mut near, mut n_near, mut n_near_tops) = ([0u16; MAX_NEAR], 0usize, 0usize);
    note.push_str(&format!(
        " bone {up} (parent {}) has children:",
        parent(up as u16)
    ));
    let mut tops = [0u16; 8];
    for c in (0..bones as u16).filter(|c| i32::from(parent(*c)) == i32::from(up)) {
        let size = (0..bones as u16).filter(|d| steps(*d, c).is_some()).count();
        note.push_str(&format!(" {c} ({size} bones){};", place(c)));
        if c != upper && size > 1 && n_near_tops < tops.len() {
            tops[n_near_tops] = c;
            n_near_tops += 1;
        }
    }
    // The tops first, then the bones below them.
    for t in &tops[..n_near_tops] {
        near[n_near] = *t;
        n_near += 1;
    }
    let mut whole = true;
    for t in &tops[..n_near_tops] {
        note.push_str(&format!(
            " beside the arm, from the shoulder: {t}{}",
            from_shoulder(*t)
        ));
        for d in (0..bones as u16).filter(|d| *d != *t && steps(*d, *t).is_some()) {
            note.push_str(&format!(", {d} below {}{}", parent(d), from_shoulder(d)));
            if n_near < MAX_NEAR {
                near[n_near] = d;
                n_near += 1;
            } else {
                whole = false;
            }
        }
        note.push(';');
    }
    if !whole {
        // A part of a group turned and the rest not would tear it: none then.
        n_near = 0;
        note.push_str(&format!(
            " more than {MAX_NEAR} bones beside the arm: they are left as they are;"
        ));
    }
    let arm = Arm {
        ok: 1,
        upper,
        fore,
        hand,
        upper_parent: up as u16,
        fore_parent: fp as u16,
        hand_parent: hp as u16,
        n_upper,
        n_fore,
        n_hand,
        below_upper,
        below_fore,
        below_hand,
        n_roots: n_roots as u16,
        roots,
        knuckles,
        thumb,
        rest_axes,
        rest_axes_ok,
        n_near: n_near as u16,
        near,
    };
    Ok((arm, note))
}

/// Finds `ped`'s skeleton and arms (again, when the skeleton is another one) for the detour.
/// Returns a line for the log when something changed.
///
/// # Safety
/// Inside the hook or on the home thread, with `ped` the live local player ped.
pub unsafe fn prepare(ped: usize) -> Option<String> {
    if !plausible(ped) {
        return None;
    }
    PLAYER.store(ped, Ordering::Relaxed);
    type GetSkeleton = extern "C" fn(usize) -> usize;
    type BoneIndex = extern "C" fn(usize, u32, *mut i32) -> bool;
    // SAFETY: verified sites; signatures as documented.
    let get: GetSkeleton =
        core::mem::transmute::<usize, GetSkeleton>(game_addr(g::CPED_GET_SKELETON.rva));
    let index: BoneIndex =
        core::mem::transmute::<usize, BoneIndex>(game_addr(g::SKEL_CONVERT_BONE_ID_TO_IDX.rva));
    let skel = get(ped);
    if !plausible(skel) {
        return None;
    }
    let sig = signature(skel);
    if SKEL.load(Ordering::Acquire) == skel && SIG.load(Ordering::Acquire) == sig {
        return None;
    }
    // Another skeleton, or other bones in it (other clothes): the detour stops, and the arms are
    // found once the pose is the game's again (the clothes' bones are told from it).
    SKEL.store(0, Ordering::Release);
    // A lighter body (the game shows the ped from far away: fewer bones are active, and the
    // bone buffer then holds them by another order, which this mod does not follow; espera1:
    // the right arm was read from the wrong bones for 12 s): the arms are left to the game until
    // the whole body is back.
    let (active, total) = (
        rd::<u32>(skel + nm::SKEL_ACTIVE_BONES),
        rd::<u32>(skel + nm::SKEL_TOTAL_BONES),
    );
    if active != total {
        if LIGHT.swap(sig, Ordering::Relaxed) == sig {
            return None;
        }
        LIGHT_N.fetch_add(1, Ordering::Relaxed);
        return Some(format!(
            "vr arms: the game shows a lighter body ({active} of {total} bones): the arms are left to the game until the whole body is back"
        ));
    }
    LIGHT.store(0, Ordering::Relaxed);
    let wrote = WROTE_US.load(Ordering::Relaxed);
    if wrote != 0 && viper_rt::sys::now_us().saturating_sub(wrote) < 200_000 {
        return None;
    }
    let mut h = -1i32;
    if !index(skel, nm::BONE_HEAD, &mut h) || !(0..MAX_BONES as i32).contains(&h) {
        SKEL.store(0, Ordering::Release);
        return Some("vr arms: no head bone in the player's skeleton".into());
    }
    let sides = [
        (
            "left",
            [nm::BONE_L_UPPER_ARM, nm::BONE_L_FOREARM, nm::BONE_L_HAND],
        ),
        (
            "right",
            [nm::BONE_R_UPPER_ARM, nm::BONE_R_FOREARM, nm::BONE_R_HAND],
        ),
    ];
    let mut line = format!("vr arms: skeleton {skel:#x}, head bone {h}");
    let mut arms = [Arm::NONE; 2];
    for (k, (name, ids)) in sides.into_iter().enumerate() {
        match arm_bones(skel, ids) {
            Ok((a, note)) => {
                line.push_str(&format!(
                    "; {name} arm {}>{}>{} (parents {}, {}; {} and {} bones turn; {} fingers; {} bones beside the arm); {name} {note}",
                    a.upper, a.fore, a.hand, a.upper_parent, a.fore_parent, a.n_upper, a.n_fore, a.n_roots, a.n_near
                ));
                arms[k] = a;
            }
            Err(e) => line.push_str(&format!("; {name} arm not found: {e}")),
        }
    }
    let (first_cloth, n_subs, subs, mut clothes) = sub_ranges(skel);
    // The detour has not written to this skeleton for a while: the pose is the game's.
    let hierarchy = hierarchy_note(skel, first_cloth, n_subs, &subs);
    clothes.push_str(&clothes_bind(skel, &mut arms, first_cloth, n_subs, &subs));
    let riders = rest_bind(skel, &mut arms);
    // The gun's bone is learnt again for a new skeleton ([`grip_learn`]).
    if GRIP.read().map_or(0, |g| g.skel) != skel {
        GRIP.write(Grip { skel, ..Grip::NONE });
        GUN_BONE.store(u32::MAX, Ordering::Relaxed);
        CAR_BONE.store(u32::MAX, Ordering::Relaxed);
        for c in GUN_HITS.iter() {
            c.store(0, Ordering::Relaxed);
        }
    }
    crate::hands::set(h as u32);
    RIG.write(Rig {
        skel,
        head: h as u16,
        arms,
        bones: rd::<u32>(skel + nm::SKEL_ACTIVE_BONES),
    });
    // Each hand's fingers (fingers.rs).
    let mut fingers = String::from("\r\n            vr fingers:");
    for (k, a) in arms.iter().enumerate() {
        let count = usize::from(a.n_roots).min(MAX_ROOTS);
        let thumb = (a.thumb != u16::MAX).then_some(usize::from(a.thumb));
        let hand = (a.ok != 0).then_some(a.hand);
        fingers.push(' ');
        fingers.push_str(&crate::fingers::learn(
            skel,
            k,
            hand,
            &a.roots[..count],
            thumb,
        ));
        fingers.push(';');
    }
    SIG.store(sig, Ordering::Release);
    BODY_DATA.store(rd::<usize>(skel + nm::SKEL_DATA_ARRAY), Ordering::Relaxed);
    line.push_str(&crate::lead::learn_head(skel, h as u16));
    line.push_str(&crate::body::learn(skel, |id| {
        let mut i = -1i32;
        (index(skel, id, &mut i) && (0..MAX_BONES as i32).contains(&i)).then_some(i as u16)
    }));
    SKEL.store(skel, Ordering::Release);
    line.push_str("\r\n            ");
    line.push_str(&hierarchy);
    line.push_str("\r\n            ");
    line.push_str(&bones_note(skel, &clothes));
    line.push_str("\r\n            vr arms: rest pose");
    line.push_str(&riders);
    line.push_str(&fingers);
    Some(line)
}

/// Puts the detour in (from the home thread). `Ok`: how.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start() -> Result<&'static str, String> {
    let how = install()?;
    let page = STUB.load(Ordering::Acquire);
    if page != 0 {
        core::ptr::write_volatile((page + SLOT) as *mut usize, detour as *const () as usize);
    }
    Ok(how)
}

/// The hands' goals from a hook call: per hand (left, right) where the wrist goes, in the ped's
/// axes from its origin (`None`: leave that arm to the animation), and where its fingers and its
/// thumb's side point (`None`: as the animation has the hand). Does not replace the test.
pub fn set_goals(now_us: u64, at: [Option<Vec3>; 2], turn: [Option<(Vec3, Vec3)>; 2]) {
    if GOALS.read().is_some_and(|g| g.mode == SIM) {
        return;
    }
    let p = |v: Option<Vec3>| v.map_or([0.0; 3], |v| [v.x, v.y, v.z]);
    let turn = turn.map(|t| t.filter(|(a, b)| a.is_finite() && b.is_finite()));
    GOALS.write(Goals {
        mode: LIVE,
        time_us: now_us,
        on: at.map(|v| u32::from(v.is_some_and(|v| v.is_finite()))),
        // The skeleton's own place for the drawn wrist to be there (bodysize.rs).
        at: at.map(|v| p(v.map(crate::bodysize::goal))),
        turn: turn.map(|t| u32::from(t.is_some())),
        along: turn.map(|t| p(t.map(|t| t.0))),
        thumb: turn.map(|t| p(t.map(|t| t.1))),
    });
}

/// The clothes' bones that hang from the arms turn with them, or stay as the game made them
/// (read when a skeleton's arms are found).
pub fn set_clothes_follow(on: bool) {
    CLOTHES.store(u32::from(on), Ordering::Relaxed);
}

/// The bones that ride on an arm without hanging from it turn with it, or stay as the game made
/// them (read when a skeleton's arms are found).
pub fn set_body_follow(on: bool) {
    RIDERS.store(u32::from(on), Ordering::Relaxed);
}

/// The other skeletons made from the player's body and posed as the player get the player's
/// arms too, or are only counted.
pub fn set_twin_follow(on: bool) {
    TWINS.store(u32::from(on), Ordering::Relaxed);
}

/// Puts the model function's detour in (from the home thread), unless the settings said not
/// to. The text says how it went, for the log.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start_model() -> String {
    if MODEL_ALLOWED.load(Ordering::Relaxed) == 0 {
        return String::from("not put in (arm_model is off)");
    }
    match MODEL.install(model_detour as *const () as usize) {
        Ok(how) => String::from(how),
        Err(e) => format!("NOT in: {e}"),
    }
}

/// What the model's detour does for the player ([`MODEL_LEAVE`], [`MODEL_FEED`],
/// [`MODEL_SKIP`]); `allowed`: whether the detour may be put in at all.
pub fn set_model_mode(mode: u32, allowed: bool) {
    MODEL_MODE.store(mode.min(MODEL_SKIP), Ordering::Relaxed);
    MODEL_ALLOWED.store(u32::from(allowed), Ordering::Relaxed);
}

pub fn model_mode() -> u32 {
    MODEL_MODE.load(Ordering::Relaxed)
}

/// Puts the detour of the function that says where a shot goes in (from the home thread). The
/// text says how it went, for the log.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start_vector() -> String {
    match VECTOR.install(vector_detour as *const () as usize) {
        Ok(how) => String::from(how),
        Err(e) => format!("NOT in: {e}"),
    }
}

/// Puts the detour of the function that keeps the weapons' muzzle records in (from the home
/// thread), unless `aim_record` is off, and starts its counts again. The text says how it went.
///
/// # Safety
/// Patches the game's code the first time.
pub unsafe fn start_record() -> String {
    reset_record_counts();
    if RECORD_MODE.load(Ordering::Relaxed) == 0 {
        return String::from("off (aim_record)");
    }
    match RECORD.install(record_detour as *const () as usize) {
        Ok(how) => String::from(how),
        Err(e) => format!("NOT in: {e}"),
    }
}

/// What is done with the player's gun's muzzle record: 0 nothing, [`RECORD_WATCH`],
/// [`RECORD_FAKE`].
pub fn set_record_mode(mode: u32) {
    RECORD_MODE.store(mode.min(RECORD_FAKE), Ordering::Relaxed);
}

pub fn record_mode() -> u32 {
    RECORD_MODE.load(Ordering::Relaxed)
}

fn reset_record_counts() {
    for c in [&R_NEAR, &R_FAKED, &V_REAL] {
        c.store(0, Ordering::Relaxed);
    }
    R_STATS.write(RecStats::NONE);
    ATT_N.store(0, Ordering::Relaxed);
    for c in [&GRIP_SET[0], &GRIP_SET[1], &GRIP_OFF_DEG] {
        c.store(0, Ordering::Relaxed);
    }
    for c in [&DRIFT_N, &DRIFT_BIG, &DRIFT_M, &DRIFT_DEG] {
        c.store(0, Ordering::Relaxed);
    }
}

/// The player's shots are taken from the gun in the hand while the right arm is posed here, or
/// left to the game (from the camera).
pub fn set_hand_aim(on: bool) {
    HAND_AIM.store(u32::from(on), Ordering::Relaxed);
}

pub fn hand_aim() -> bool {
    HAND_AIM.load(Ordering::Relaxed) != 0
}

/// With `hand_aim`: the line the game gives is moved from its own hand to the hand posed here,
/// or left as it is.
pub fn set_hand_move(on: bool) {
    HAND_MOVE.store(u32::from(on), Ordering::Relaxed);
}

/// The shots' counts start again (when `hand_aim` changes).
pub fn reset_vector_counts() {
    for c in [
        &V_CALLS,
        &V_MINE,
        &V_GUN,
        &V_ALREADY,
        &V_NO_ARM,
        &V_FAILED,
        &V_MOVED,
        &V_FAR,
        &V_NO_HANDS,
    ]
    .into_iter()
    .chain(&V_LAST)
    .chain(&V_UP)
    {
        c.store(0, Ordering::Relaxed);
    }
    SHOT.write(Shot::NONE);
    reset_record_counts();
}

/// Whether the settings let the model's detour be put in.
pub fn model_allowed() -> bool {
    MODEL_ALLOWED.load(Ordering::Relaxed) != 0
}

/// The model detour's counts start again (when its way changes).
pub fn reset_model_counts() {
    for c in [
        &M_CALLS,
        &M_FED,
        &M_ALREADY,
        &M_STALE,
        &M_NONE,
        &M_ODD,
        &M_SKIPPED,
        &M_RESTORED,
        &M_OTHER_FRAME,
    ] {
        c.store(0, Ordering::Relaxed);
    }
}

/// How far an arm posed here is from the game's own: the wrist's way and the elbow's way (m),
/// and the upper arm's turn (degrees). `s`, `e`, `w`: the game's shoulder, elbow and wrist;
/// `elbow`, `wrist`: where the elbow and the wrist go.
pub fn arm_gap(s: Vec3, e: Vec3, w: Vec3, elbow: Vec3, wrist: Vec3) -> [f32; 3] {
    let (a, b) = (e - s, elbow - s);
    let (la, lb) = (a.length(), b.length());
    let turn = if la > 1e-4 && lb > 1e-4 {
        libm::acosf((a.dot(b) / (la * lb)).clamp(-1.0, 1.0)).to_degrees()
    } else {
        0.0
    };
    [(wrist - w).length(), (elbow - e).length(), turn]
}

fn gap_seen(k: usize, now: u64, gap: [f32; 3]) {
    for (i, v) in gap.iter().enumerate() {
        let n = if v.is_finite() {
            (v * if i == 2 { 10.0 } else { 1000.0 }) as u32
        } else {
            0
        };
        GAP_NOW[k][i].store(n, Ordering::Relaxed);
        GAP_MAX[k][i].fetch_max(n, Ordering::Relaxed);
    }
    GAP_US[k].store(now, Ordering::Relaxed);
    GAP_CALLS.fetch_add(1, Ordering::Relaxed);
}

/// The arms' gap is measured (`arm_gap`), or not.
pub fn set_gap(on: bool) {
    GAP_ON.store(u32::from(on), Ordering::Relaxed);
}

pub fn gap_on() -> bool {
    GAP_ON.load(Ordering::Relaxed) != 0
}

/// For the log, while the gap is measured: both arms' gap now and the largest since the last
/// call of this (then forgotten). `None` while no arm was posed in the last half second.
pub fn gap_note(now_us: u64) -> Option<String> {
    if !gap_on()
        || !GAP_US
            .iter()
            .any(|t| now_us.saturating_sub(t.load(Ordering::Relaxed)) < 500_000)
    {
        return None;
    }
    let mut s = format!(
        "{} pose calls, {} contexts of other layers;",
        GAP_CALLS.swap(0, Ordering::Relaxed),
        LAYERS_NOW.swap(0, Ordering::Relaxed)
    );
    for (k, name) in ["L", "R"].iter().enumerate() {
        let max = [0, 1, 2].map(|i| GAP_MAX[k][i].swap(0, Ordering::Relaxed));
        if now_us.saturating_sub(GAP_US[k].load(Ordering::Relaxed)) >= 500_000 {
            s.push_str(&format!(" {name} not posed;"));
            continue;
        }
        let now = [0, 1, 2].map(|i| GAP_NOW[k][i].load(Ordering::Relaxed));
        s.push_str(&format!(
            " {name} wrist {:.2} m (max {:.2}), elbow {:.2} m (max {:.2}), upper arm turned {:.0} deg (max {:.0});",
            now[0] as f32 / 1000.0,
            max[0] as f32 / 1000.0,
            now[1] as f32 / 1000.0,
            max[1] as f32 / 1000.0,
            now[2] as f32 / 10.0,
            max[2] as f32 / 10.0
        ));
        let len = [0, 1, 2].map(|i| f32::from_bits(GAP_LEN[k][i].load(Ordering::Relaxed)));
        let bone = [0, 1].map(|i| f32::from_bits(GAP_BONE[k][i].load(Ordering::Relaxed)));
        s.push_str(&format!(
            " its turns' lengths {:.3} {:.3} {:.3}, its bones {:.3} {:.3} m;",
            len[0], len[1], len[2], bone[0], bone[1]
        ));
    }
    Some(s)
}

/// The bones that follow the game's arms without hanging from them ([`follow_look`]) turn with
/// the arms, or are only told in the log.
pub fn set_arm_follow(on: bool) {
    FOLLOW.store(u32::from(on), Ordering::Relaxed);
}

/// How much of their part of the upper arm's turn the shoulder's helper bones take
/// ([`shoulder_weight`]): 0 none, 1 all of it.
pub fn set_shoulder_follow(f: f32) {
    SHOULDER.store(
        if f.is_finite() {
            f.clamp(0.0, 1.0)
        } else {
            0.0
        }
        .to_bits(),
        Ordering::Relaxed,
    );
}

/// The turned arm bones' rotations also go into the animation's frame, or only into the
/// skeleton's bones (0.9.5 and before).
pub fn set_frame_write(on: bool) {
    FRAME_WRITE.store(u32::from(on), Ordering::Relaxed);
}

/// For the watch (Ctrl+Num/): where the right upper arm's rotation is in the frame the player
/// was last posed from, and where its object entry is in the skeleton's bones. `None` before the
/// arms were found and a call was seen.
///
/// # Safety
/// Reads the game's skeleton.
pub unsafe fn watch_places() -> Option<(usize, usize)> {
    let rig = RIG
        .read()
        .filter(|r| r.skel != 0 && r.skel == SKEL.load(Ordering::Acquire))?;
    let arm = rig.arms[1];
    let (frame, map) = (FRAME.load(Ordering::Relaxed), MAP.load(Ordering::Relaxed));
    if arm.ok == 0 || !plausible(frame) || !plausible(map) {
        return None;
    }
    let n = rd::<u32>(rig.skel + nm::SKEL_ACTIVE_BONES) as usize;
    let buf: usize = rd(rig.skel + nm::SKEL_BUFFER);
    if n != rig.bones as usize || !plausible(buf) {
        return None;
    }
    let dof =
        frame + usize::from(rd::<u16>(map + usize::from(arm.upper) * FRAME_ENTRY + 2) & 0x7FFF) * 4;
    let object = buf + (n + 1 + usize::from(arm.upper)) * nm::TRANSFORM_V_SIZE;
    (readable(dof, 16) && readable(object, 16)).then_some((dof, object))
}

/// The test's goals on or off, or everything off.
pub fn set_mode(mode: u32) {
    fade_forget();
    GOALS.write(Goals {
        mode,
        time_us: 0,
        on: if mode == SIM { [1; 2] } else { [0; 2] },
        at: [[0.0; 3]; 2],
        turn: [0; 2],
        along: [[0.0; 3]; 2],
        thumb: [[0.0; 3]; 2],
    });
}

pub fn mode() -> u32 {
    GOALS.read().map_or(OFF, |g| g.mode)
}

pub fn reset_counts() {
    crate::fingers::reset_counts();
    for c in [
        &CALLS,
        &MINE,
        &MISFITS,
        &STALE,
        &BAD_SIZE,
        &FRAME_MISFITS,
        &FRAME_EMPTY,
        &FRAME_KEPT,
        &FRAME_CHANGES,
        &SAME_FRAME,
        &SAME_DATA,
    ]
    .into_iter()
    .chain(&WRITTEN)
    .chain(&UNREACHED)
    .chain(&SKIPPED)
    .chain(&TURNED)
    .chain(&NO_AXES)
    .chain(&FRAMED)
    {
        c.store(0, Ordering::Relaxed);
    }
    for list in [&FRAMES, &SAME_FRAME_SKELS, &SAME_DATA_SKELS] {
        for slot in list {
            slot.store(0, Ordering::Relaxed);
        }
    }
    FRAME.store(0, Ordering::Relaxed);
    for i in 0..MAX_OTHERS {
        for c in [
            &O_CALLS[i],
            &O_FRAME[i],
            &O_BODY[i],
            &O_WROTE[i],
            &O_OTHER_POSE[i],
            &O_NO_ARM[i],
            &O_MATCH[i],
            &O_ARMS[i],
        ] {
            c.store(0, Ordering::Relaxed);
        }
        OTHERS[i].store(0, Ordering::Relaxed);
    }
    O_LOST.store(0, Ordering::Relaxed);
    reset_model_counts();
    reset_vector_counts();
    for slot in &M_ITEMS {
        slot.store(0, Ordering::Relaxed);
    }
    if let Some(mut s) = SEEN.read() {
        s.have = 0;
        SEEN.write(s);
    }
}

// ---------------------------------------------------------------------------------------------
// 0.9.84: the forearm's roll. The hand turns as the controller (around the wrist), but the
// forearm's own bones (its roll bones: not the hand's) kept the forearm's turn, so the sleeve
// behind the cuff tore open when the hand was turned far about the forearm (dosmanos15b: the
// left hand under the gun, elbow low, forearm raised). Now each of them takes the share of the
// hand's twist about the forearm's line that matches how far along the forearm it is (none at
// the elbow, all at the wrist), and their locals go into the animation frame with the arm's
// (the clothes follow the frame: see `early_feed`).
// ---------------------------------------------------------------------------------------------

const MAX_ROLL: usize = 24;

/// The forearm's bones turned with the hand's twist at the last pose call, per arm, and their
/// locals (for [`early_feed`]).
#[derive(Clone, Copy)]
struct Roll {
    time_us: u64,
    n: [u32; 2],
    bone: [[u16; MAX_ROLL]; 2],
    q: [[[f32; 4]; MAX_ROLL]; 2],
}

impl Roll {
    const NONE: Roll = Roll {
        time_us: 0,
        n: [0; 2],
        bone: [[0; MAX_ROLL]; 2],
        q: [[[0.0, 0.0, 0.0, 1.0]; MAX_ROLL]; 2],
    };
}

static ROLL: Seq<Roll> = Seq::new(Roll::NONE);
/// Whether the forearm's bones take the hand's twist (on).
static ROLL_ON: AtomicBool = AtomicBool::new(true);
static ROLL_CALLS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROLL_BONES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// The largest twist seen (degrees, as f32 bits), the last one, and where along the forearm the
/// turned bones were (percent, first three, as the last call found them).
static ROLL_MAX: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROLL_LAST: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROLL_AT: [[AtomicU32; 8]; 2] = [const { [const { AtomicU32::new(0) }; 8] }; 2];
static ROLL_FED: AtomicU32 = AtomicU32::new(0);
/// The last twist per arm (radians, signed about the forearm from the elbow; f32 bits): near half
/// a turn the shortest way flips side from one call to the next, so the one nearer the last is
/// taken.
static ROLL_PREV: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROLL_FLIPS: AtomicU32 = AtomicU32::new(0);
static ROLL_SKIPPED: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROLL_NO_PARENT: AtomicU32 = AtomicU32::new(0);

/// The forearm's roll on or off (for a test: Ctrl+Alt+R in lib.rs, if bound).
pub fn set_roll(on: bool) {
    ROLL_ON.store(on, Ordering::Relaxed);
}

pub fn roll_on() -> bool {
    ROLL_ON.load(Ordering::Relaxed)
}

/// The part of the turn `q` about the direction `a` (length one): its twist, the shortest way.
pub fn twist_about(q: [f32; 4], a: Vec3) -> Option<[f32; 4]> {
    let d = q[0] * a.x + q[1] * a.y + q[2] * a.z;
    let t = unit_q([a.x * d, a.y * d, a.z * d, q[3]])?;
    Some(if t[3] < 0.0 { t.map(|v| -v) } else { t })
}

/// The twist's signed angle about `a` (radians, -pi to pi), taken the side nearer `prev` (so it
/// may go past half a turn, up to 1.5 turns' worth either way is cut to 270 degrees).
pub fn twist_angle(tw: [f32; 4], a: Vec3, prev: f32) -> f32 {
    let d = tw[0] * a.x + tw[1] * a.y + tw[2] * a.z;
    let mut t = 2.0 * libm::atan2f(d, tw[3]);
    if t > core::f32::consts::PI {
        t -= 2.0 * core::f32::consts::PI;
    }
    let full = 2.0 * core::f32::consts::PI;
    if prev.is_finite() {
        if t - prev > core::f32::consts::PI {
            t -= full;
        } else if prev - t > core::f32::consts::PI {
            t += full;
        }
    }
    t.clamp(-1.5 * core::f32::consts::PI, 1.5 * core::f32::consts::PI)
}

/// How much of the hand's twist a bone at `p` takes: how far along the forearm from `elbow` to
/// `wrist` it is (0 to 1).
pub fn roll_share(p: Vec3, elbow: Vec3, wrist: Vec3) -> f32 {
    let v = wrist - elbow;
    let l2 = v.dot(v);
    if !(l2 > 1.0e-4) {
        return 0.0;
    }
    ((p - elbow).dot(v) / l2).clamp(0.0, 1.0)
}

/// A primary bone's parent (the skeleton's parent table), if it has one.
unsafe fn primary_parent(skel: usize, b: u16) -> Option<u16> {
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if !plausible(data) {
        return None;
    }
    let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
    if !plausible(parents) || u32::from(b) >= rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) {
        return None;
    }
    let p = rd::<i16>(parents + 2 * usize::from(b));
    (p >= 0).then_some(p as u16)
}

/// After the hand of arm `k` was turned by `turn` around the wrist: the forearm's own bones
/// take their share of its twist about the forearm (from `elbow`), objects and locals.
unsafe fn roll_forearm(
    skel: usize,
    k: usize,
    arm: &Arm,
    turn: [f32; 4],
    elbow: Vec3,
    n: u32,
    local: &impl Fn(u16) -> usize,
    object: &impl Fn(u16) -> usize,
    roll: &mut Roll,
) {
    roll.n[k] = 0;
    if !ROLL_ON.load(Ordering::Relaxed) {
        return;
    }
    let wrist = rd_x(object(arm.hand)).t;
    let Some(a) = unit(wrist - elbow) else { return };
    let Some(tw) = twist_about(turn, a) else {
        return;
    };
    let prev = f32::from_bits(ROLL_PREV[k].load(Ordering::Relaxed));
    let theta = twist_angle(tw, a, prev);
    let plain = twist_angle(tw, a, f32::NAN);
    if (theta - plain).abs() > 1.0 {
        ROLL_FLIPS.fetch_add(1, Ordering::Relaxed);
    }
    ROLL_PREV[k].store(theta.to_bits(), Ordering::Relaxed);
    let deg = theta.abs().to_degrees();
    ROLL_LAST[k].store(deg.to_bits(), Ordering::Relaxed);
    if deg > f32::from_bits(ROLL_MAX[k].load(Ordering::Relaxed)) {
        ROLL_MAX[k].store(deg.to_bits(), Ordering::Relaxed);
    }
    let hand_list = &arm.below_hand[..usize::from(arm.n_hand).min(MAX_DESC)];
    let mut moved = [0u16; MAX_ROLL];
    let mut count = 0;
    for d in arm
        .below_fore
        .iter()
        .take(usize::from(arm.n_fore).min(MAX_DESC))
    {
        if *d == arm.fore || *d == arm.hand || u32::from(*d) >= n || hand_list.contains(d) {
            continue;
        }
        let at = object(*d);
        let x = rd_x(at);
        let share = roll_share(x.t, elbow, wrist);
        if share < 0.02 {
            continue;
        }
        if count >= MAX_ROLL {
            ROLL_SKIPPED[k].fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let h = 0.5 * share * theta;
        let sh = libm::sinf(h);
        let q = [a.x * sh, a.y * sh, a.z * sh, libm::cosf(h)];
        wr_q(at, qmul(q, x.q));
        wr_t(at, elbow + rotate(q, x.t - elbow));
        if count < 8 {
            ROLL_AT[k][count].store(
                (share * 100.0) as u32 | (u32::from(*d) << 8),
                Ordering::Relaxed,
            );
        }
        moved[count] = *d;
        count += 1;
    }
    // Their locals, from the objects as they are now (and for the frame).
    let mut fed = 0;
    for d in moved.iter().take(count) {
        let Some(p) = primary_parent(skel, *d).filter(|p| u32::from(*p) < n) else {
            ROLL_NO_PARENT.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let (px, o) = (rd_x(object(p)), rd_x(object(*d)));
        let Some(q) = unit_q(qmul(conj(px.q), o.q)) else {
            continue;
        };
        wr_q(local(*d), q);
        roll.bone[k][fed] = *d;
        roll.q[k][fed] = q;
        fed += 1;
    }
    roll.n[k] = fed as u32;
    ROLL_CALLS[k].fetch_add(1, Ordering::Relaxed);
    ROLL_BONES[k].store(count as u32, Ordering::Relaxed);
}

/// The roll bones' locals of the last pose call ([`ROLL`], if fresh) into a solver context's
/// frame, as [`early_feed`] does the arm's. Says how many it wrote and how many were there.
unsafe fn roll_feed(frame: usize, map: usize, now: u64) -> (u32, u32) {
    let Some(r) = ROLL
        .read()
        .filter(|r| r.time_us != 0 && now.saturating_sub(r.time_us) < FEED_FRESH_US)
    else {
        return (0, 0);
    };
    let (mut wrote, mut already) = (0, 0);
    for k in 0..2 {
        for i in 0..(r.n[k] as usize).min(MAX_ROLL) {
            let at = frame
                + usize::from(
                    rd::<u16>(map + usize::from(r.bone[k][i]) * FRAME_ENTRY + 2) & 0x7FFF,
                ) * 4;
            if at & 15 != 0 {
                continue;
            }
            let (have, want) = (rd_bits(at), r.q[k][i].map(f32::to_bits));
            let size = have
                .iter()
                .map(|b| f32::from_bits(*b))
                .map(|v| v * v)
                .sum::<f32>();
            if have == want {
                already += 1;
            } else if have != [u32::MAX; 4] && (0.9..1.1).contains(&size) {
                wr_q16(at, r.q[k][i]);
                wrote += 1;
            }
        }
    }
    ROLL_FED.fetch_add(wrote, Ordering::Relaxed);
    (wrote, already)
}

/// For the arms' report.
fn roll_note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let at = |k: usize| {
        let mut t = String::new();
        for i in 0..(l(&ROLL_BONES[k]) as usize).min(8) {
            let v = l(&ROLL_AT[k][i]);
            t.push_str(&format!(" {}:{}%", v >> 8, v & 0xFF));
        }
        t
    };
    format!(
        " | forearm roll ({}): L {} calls, {} bones (bone:share{}), {} more not turned, twist now {:.0} deg, most {:.0}; R {} calls, {} bones ({}), {} more not turned, twist now {:.0} deg, most {:.0}; side kept near half a turn {} times; written into the frame {}, no parent {}",
        if ROLL_ON.load(Ordering::Relaxed) { "on" } else { "off" },
        l(&ROLL_CALLS[0]),
        l(&ROLL_BONES[0]),
        at(0),
        l(&ROLL_SKIPPED[0]),
        f(&ROLL_LAST[0]),
        f(&ROLL_MAX[0]),
        l(&ROLL_CALLS[1]),
        l(&ROLL_BONES[1]),
        at(1),
        l(&ROLL_SKIPPED[1]),
        f(&ROLL_LAST[1]),
        f(&ROLL_MAX[1]),
        l(&ROLL_FLIPS),
        l(&ROLL_FED),
        l(&ROLL_NO_PARENT),
    )
}

#[cfg(test)]
mod roll_tests {
    use super::*;

    #[test]
    fn the_twist_of_a_turn_is_its_part_about_the_line() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        // 90 degrees about x, then 30 about z: the twist about x is the 90.
        let h = core::f32::consts::FRAC_PI_4;
        let rx = [libm::sinf(h), 0.0, 0.0, libm::cosf(h)];
        let s = 15f32.to_radians();
        let rz = [0.0, 0.0, libm::sinf(s), libm::cosf(s)];
        let tw = twist_about(qmul(rz, rx), a).unwrap();
        let deg = (2.0 * libm::acosf(tw[3])).to_degrees();
        assert!((deg - 90.0).abs() < 3.0, "{deg}");
        assert!(tw[1].abs() < 1e-6 && tw[2].abs() < 1e-6);
        // No twist in a pure swing.
        let tw = twist_about(rz, a).unwrap();
        assert!(tw[3] > 0.9999);
    }

    #[test]
    fn near_half_a_turn_the_twist_keeps_its_side() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let q = |deg: f32| {
            let h = deg.to_radians() / 2.0;
            [libm::sinf(h), 0.0, 0.0, libm::cosf(h)]
        };
        // 170 degrees one way, then 190 (= -170 the shortest way): kept at 190.
        let t1 = twist_angle(q(170.0), a, f32::NAN);
        assert!((t1.to_degrees() - 170.0).abs() < 0.1);
        let t2 = twist_angle(twist_about(q(190.0), a).unwrap(), a, t1);
        assert!((t2.to_degrees() - 190.0).abs() < 0.1, "{}", t2.to_degrees());
        // Small ones are themselves.
        let t3 = twist_angle(q(-30.0), a, 0.0);
        assert!((t3.to_degrees() + 30.0).abs() < 0.1);
    }

    #[test]
    fn a_bone_takes_the_share_of_how_far_along_the_forearm_it_is() {
        let (e, w) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.26, 0.0));
        assert!((roll_share(Vec3::new(0.01, 0.13, 0.0), e, w) - 0.5).abs() < 1e-4);
        assert_eq!(roll_share(Vec3::new(0.0, -0.1, 0.0), e, w), 0.0);
        assert_eq!(roll_share(Vec3::new(0.0, 0.4, 0.0), e, w), 1.0);
    }
}

// ---------------------------------------------------------------------------------------------
// Grip check (Ctrl+Alt+Num/ in lib.rs; agarre2): how the hands hold each weapon, measured and
// never changed. Everything is counted only once the draw has settled (1.5 s), and apart while
// the hands test does its reload by hand (4.8 to 6.8 s of each 8 s; twohand.rs).
// - The weapon's entity (what is drawn) in the right hand's axes as posed here: how far it moves
//   and turns in the hand from where it sat at first (seen by the muzzle record's writer, a frame
//   apart from the hand, so a fast hand shows some).
// - The weapon's bone against its rest place in the hand (what `grip` keeps), with this arm's
//   way over (`fade`) at that moment: a bone off while the arm is still on its way is expected.
// - Each finger after fingers.rs: each joint's bend against the most fingers.rs gives it (over by
//   40 degrees: broken), joints bent against the finger's own way (backwards), how far a bone's
//   length changes (over 5 mm: torn).
// - The left hand while it holds the gun (twohand.rs): how closed its four fingers are (under 35
//   degrees a joint on the average: open on the gun) and its joints' distance to the gun bone's
//   line (only told, the gun's shape is not known here).
// - Spells: from when a measure goes over its limit until it is back under it for 0.3 s, with
//   the time from the check's start, the peak and the arm's way over; the first 10 are kept.
// ---------------------------------------------------------------------------------------------

static GC_ON: AtomicBool = AtomicBool::new(false);

/// The most fingers.rs bends each joint of a finger and of the thumb (its FINGER_DEG and
/// THUMB_DEG, 0.9.89), as the joints along the chain from the hand.
const GC_FINGER_DEG: [f32; 4] = [4.0, 80.0, 95.0, 65.0];
const GC_THUMB_DEG: [f32; 4] = [18.0, 30.0, 50.0, 0.0];
/// A joint bent this much over what fingers.rs gives it (with the rest pose's own bend).
const GC_OVER_DEG: f32 = 40.0;
/// Under this, on the average over the four fingers' joints, the left hand is open.
const GC_OPEN_DEG: f32 = 35.0;
/// The spells kept for each measure.
const GC_SPELLS: usize = 10;
/// A spell ends after this long back under its limit.
const GC_SPELL_GAP_US: u64 = 300_000;
/// Samples in the first this long are not counted (the draw settles).
const GC_SETTLE_US: u64 = 1_500_000;

/// Where the hands test is in its reload by hand (twohand.rs: 5.0 to 6.4 s of each 8 s), with
/// some time either side.
fn gc_reloading(now: u64) -> bool {
    (4_800_000..6_800_000).contains(&(now % 8_000_000))
}

#[derive(Clone, Copy)]
struct Spell {
    from_ms: u32,
    to_ms: u32,
    peak: f32,
    peak2: f32,
    fade: f32,
    hold: f32,
}

#[derive(Clone, Copy)]
struct Spells {
    n: usize,
    more: u32,
    open: Option<Spell>,
    last_bad: u64,
    list: [Spell; GC_SPELLS],
}

impl Spells {
    const NEW: Spells = Spells {
        n: 0,
        more: 0,
        open: None,
        last_bad: 0,
        list: [Spell {
            from_ms: 0,
            to_ms: 0,
            peak: 0.0,
            peak2: 0.0,
            fade: 1.0,
            hold: 0.0,
        }; GC_SPELLS],
    };

    /// A sample at `now` (`ms` from the check's start): over its limit or not, the values.
    fn sample(&mut self, now: u64, ms: u32, bad: bool, v: f32, v2: f32, fade: f32, hold: f32) {
        if bad {
            self.last_bad = now;
            let s = self.open.get_or_insert(Spell {
                from_ms: ms,
                to_ms: ms,
                peak: 0.0,
                peak2: 0.0,
                fade,
                hold,
            });
            s.to_ms = ms;
            s.peak = s.peak.max(v);
            s.peak2 = s.peak2.max(v2);
            s.fade = s.fade.min(fade);
            s.hold = s.hold.max(hold);
        } else if self.open.is_some() && now.saturating_sub(self.last_bad) > GC_SPELL_GAP_US {
            self.close();
        }
    }

    fn close(&mut self) {
        if let Some(s) = self.open.take() {
            if self.n < GC_SPELLS {
                self.list[self.n] = s;
                self.n += 1;
            } else {
                self.more += 1;
            }
        }
    }

    fn text(&self, unit: &str, unit2: &str) -> String {
        let mut t = String::new();
        let all = self.list[..self.n].iter().chain(self.open.iter());
        for s in all {
            t.push_str(&format!(
                " [{:.1}-{:.1} s: {:.1}{} {:.0}{}, arm way {:.2}, hold {:.2}]",
                s.from_ms as f32 / 1000.0,
                s.to_ms as f32 / 1000.0,
                s.peak,
                unit,
                s.peak2,
                unit2,
                s.fade,
                s.hold
            ));
        }
        if self.more > 0 {
            t.push_str(&format!(" and {} more", self.more));
        }
        if t.is_empty() {
            t.push_str(" none");
        }
        t
    }
}

#[derive(Clone, Copy)]
struct Gc {
    name: &'static str,
    start_us: u64,
    calls: [u32; 2],
    reloading: [u32; 2],
    settling: [u32; 2],
    gun_n: u32,
    gun_ref: Option<(Vec3, [Vec3; 3])>,
    gun_move: f32,
    gun_turn: f32,
    gun_spells: Spells,
    bone_n: u32,
    bone_deg: f32,
    bone_m: f32,
    bone_full: [f32; 2],
    bone_reload: [f32; 2],
    bone_draw: [f32; 2],
    bone_spells: Spells,
    over: [[f32; 5]; 2],
    broken: [u32; 2],
    backwards: [u32; 2],
    stretch: [f32; 2],
    torn: [u32; 2],
    finger_spells: [Spells; 2],
    held_n: u32,
    hold_max: f32,
    curl_sum: f32,
    curl_min: f32,
    open_n: u32,
    open_spells: Spells,
    barrel: f32,
    no_chains: [u32; 2],
}

impl Gc {
    const NEW: Gc = Gc {
        name: "",
        start_us: 0,
        calls: [0; 2],
        reloading: [0; 2],
        settling: [0; 2],
        gun_n: 0,
        gun_ref: None,
        gun_move: 0.0,
        gun_turn: 0.0,
        gun_spells: Spells::NEW,
        bone_n: 0,
        bone_deg: 0.0,
        bone_m: 0.0,
        bone_full: [0.0; 2],
        bone_reload: [0.0; 2],
        bone_draw: [0.0; 2],
        bone_spells: Spells::NEW,
        over: [[f32::NEG_INFINITY; 5]; 2],
        broken: [0; 2],
        backwards: [0; 2],
        stretch: [0.0; 2],
        torn: [0; 2],
        finger_spells: [Spells::NEW; 2],
        held_n: 0,
        hold_max: 0.0,
        curl_sum: 0.0,
        curl_min: f32::INFINITY,
        open_n: 0,
        open_spells: Spells::NEW,
        barrel: f32::INFINITY,
        no_chains: [0; 2],
    };

    fn ms(&self, now: u64) -> u32 {
        (now.saturating_sub(self.start_us) / 1000).min(u64::from(u32::MAX)) as u32
    }
}

struct GcCell {
    busy: AtomicBool,
    v: core::cell::UnsafeCell<Gc>,
}

// SAFETY: the value is only touched with `busy` held.
unsafe impl Sync for GcCell {}

impl GcCell {
    fn with<R>(&self, f: impl FnOnce(&mut Gc) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: `busy` held.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}

static GC: GcCell = GcCell {
    busy: AtomicBool::new(false),
    v: core::cell::UnsafeCell::new(Gc::NEW),
};

/// Starts a check named `name` (counts from zero), or ends it (`None`).
pub fn grip_start(name: Option<&'static str>) {
    let now = viper_rt::sys::now_us();
    GC.with(|g| {
        *g = Gc::NEW;
        g.name = name.unwrap_or("");
        g.start_us = now;
    });
    GC_ON.store(name.is_some(), Ordering::Relaxed);
}

fn gc_gun(now: u64, pos: Vec3, ax: [Vec3; 3]) {
    if !pos.is_finite() || ax.iter().any(|a| !a.is_finite()) {
        return;
    }
    GC.with(|g| {
        if now.saturating_sub(g.start_us) < GC_SETTLE_US || gc_reloading(now) {
            return;
        }
        let ms = g.ms(now);
        g.gun_n += 1;
        match g.gun_ref {
            None => g.gun_ref = Some((pos, ax)),
            Some((p0, a0)) => {
                let m = (pos - p0).length();
                let mut turn = 0.0f32;
                for i in 0..3 {
                    let d = ax[i].dot(a0[i]).clamp(-1.0, 1.0);
                    turn = turn.max(libm::acosf(d).to_degrees());
                }
                g.gun_move = g.gun_move.max(m);
                g.gun_turn = g.gun_turn.max(turn);
                g.gun_spells
                    .sample(now, ms, m > 0.02 || turn > 5.0, m * 100.0, turn, 1.0, 0.0);
            }
        }
    });
}

/// The bends of a finger's joints (`pts`: its `m` joints' places, from the hand out), each with
/// its axis (the way it turns), 0 where there is none.
fn gc_bends(pts: &[Vec3; 4], m: usize) -> ([f32; 4], [Vec3; 4]) {
    let (mut deg, mut axis) = ([0.0f32; 4], [Vec3::new(0.0, 0.0, 0.0); 4]);
    for j in 1..m.saturating_sub(1) {
        if let (Some(a), Some(b)) = (unit(pts[j] - pts[j - 1]), unit(pts[j + 1] - pts[j])) {
            deg[j] = libm::acosf(a.dot(b).clamp(-1.0, 1.0)).to_degrees();
            if let Some(x) = unit(cross(a, b)) {
                axis[j] = x;
            }
        }
    }
    (deg, axis)
}

/// The joints of a finger bent against the way most of its bend goes (each over 15 degrees).
fn gc_backwards(deg: &[f32; 4], axis: &[Vec3; 4]) -> u32 {
    let mut way = Vec3::new(0.0, 0.0, 0.0);
    for j in 0..4 {
        way = way + axis[j] * deg[j];
    }
    let Some(way) = unit(way) else { return 0 };
    (0..4)
        .filter(|&j| deg[j] > 15.0 && axis[j].dot(way) < -0.3)
        .count() as u32
}

#[allow(clippy::too_many_arguments)]
unsafe fn gc_hand(
    k: usize,
    skel: usize,
    n: u32,
    hand: u16,
    grip: Option<&Grip>,
    local: &impl Fn(u16) -> usize,
    object: &impl Fn(u16) -> usize,
    now: u64,
    fade: f32,
) {
    if !GC_ON.load(Ordering::Relaxed) || k > 1 {
        return;
    }
    let armed = crate::reload::armed(now);
    let hold = if k == 0 {
        crate::twohand::holding(now)
    } else {
        0.0
    };
    // The weapon's bone and its line (its x).
    let gun = grip
        .filter(|g| armed && g.ok[1] != 0 && u32::from(g.bone[1]) < n)
        .map(|g| (g, rd_x(object(g.bone[1]))));
    let line = gun.map(|(_, x)| (x.t, rotate(x.q, Vec3::new(1.0, 0.0, 0.0))));
    let mut bone = None;
    if k == 1 && u32::from(hand) < n {
        if let Some((g, cur)) = gun {
            let hx = rd_x(object(hand));
            let (hq, rel) = gh_hold(1, g, now, false);
            bone = Some((
                turn_deg(cur.q, qmul(hx.q, hq)),
                (cur.t - (hx.t + rotate(hx.q, rel))).length(),
            ));
        }
    }
    // Each finger: (most over its allowed bend, broken joints, backwards joints, curl), and the
    // hand's stretch, torn bones, nearest joint to the gun's line.
    let mut fingers = None;
    if let Some((chain, len, thumb, s)) = crate::fingers::chains(k).filter(|c| c.3 == skel) {
        let (mut over, mut curl) = ([f32::NEG_INFINITY; 5], [0.0f32; 5]);
        let (mut broken, mut back, mut stretch, mut torn, mut near) =
            (0u32, 0u32, 0.0f32, 0u32, f32::INFINITY);
        let _ = s;
        for i in 0..5 {
            let m = usize::from(len[i]).min(4);
            if m < 2 || chain[i][..m].iter().any(|b| u32::from(*b) >= n) {
                continue;
            }
            let pts: [Vec3; 4] = [0, 1, 2, 3].map(|j| {
                if j < m {
                    rd_x(object(chain[i][j])).t
                } else {
                    Vec3::new(0.0, 0.0, 0.0)
                }
            });
            for j in 1..m {
                let want = rd_x(local(chain[i][j])).t.length();
                let d = ((pts[j] - pts[j - 1]).length() - want).abs();
                if d.is_finite() {
                    stretch = stretch.max(d);
                    torn += u32::from(d > 0.005);
                }
            }
            let (deg, axis) = gc_bends(&pts, m);
            let most = if i == thumb {
                &GC_THUMB_DEG
            } else {
                &GC_FINGER_DEG
            };
            for j in 1..m.saturating_sub(1) {
                let o = deg[j] - most[j];
                over[i] = over[i].max(o);
                broken += u32::from(o > GC_OVER_DEG);
            }
            back += gc_backwards(&deg, &axis);
            curl[i] = deg.iter().sum::<f32>() / (m.saturating_sub(2).max(1)) as f32;
            if let (Some((o, x)), true) = (line, k == 0) {
                for pt in pts.iter().take(m).skip(1) {
                    let v = *pt - o;
                    near = near.min((v - x * v.dot(x)).length());
                }
            }
        }
        let four: f32 = (0..5).filter(|&i| i != thumb).map(|i| curl[i]).sum::<f32>() / 4.0;
        fingers = Some((over, broken, back, stretch, torn, near, four));
    }
    GC.with(|g| {
        g.calls[k] += 1;
        let since = now.saturating_sub(g.start_us);
        let ms = g.ms(now);
        if let Some((deg, m)) = bone {
            // Apart: on the way in (draw), during the reload by hand, and the rest.
            let at = if since < GC_SETTLE_US {
                &mut g.bone_draw
            } else if gc_reloading(now) {
                &mut g.bone_reload
            } else {
                &mut g.bone_full
            };
            at[0] = at[0].max(m);
            at[1] = at[1].max(deg);
            if since >= GC_SETTLE_US && !gc_reloading(now) {
                g.bone_n += 1;
                g.bone_deg = g.bone_deg.max(deg);
                g.bone_m = g.bone_m.max(m);
                g.bone_spells
                    .sample(now, ms, deg > 3.0 || m > 0.01, m * 100.0, deg, fade, hold);
            }
        }
        if since < GC_SETTLE_US {
            g.settling[k] += 1;
            return;
        }
        if gc_reloading(now) {
            g.reloading[k] += 1;
            return;
        }
        match fingers {
            Some((over, broken, back, stretch, torn, near, four)) => {
                for i in 0..5 {
                    g.over[k][i] = g.over[k][i].max(over[i]);
                }
                g.broken[k] += broken;
                g.backwards[k] += back;
                g.stretch[k] = g.stretch[k].max(stretch);
                g.torn[k] += torn;
                let worst = over.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                g.finger_spells[k].sample(
                    now,
                    ms,
                    broken + back > 0,
                    worst,
                    back as f32,
                    fade,
                    hold,
                );
                if k == 0 {
                    g.hold_max = g.hold_max.max(hold);
                }
                if k == 0 && hold >= 0.9 {
                    g.held_n += 1;
                    g.curl_sum += four;
                    g.curl_min = g.curl_min.min(four);
                    g.barrel = g.barrel.min(near);
                    let open = four < GC_OPEN_DEG;
                    g.open_n += u32::from(open);
                    g.open_spells.sample(now, ms, open, four, 0.0, fade, hold);
                } else if k == 0 {
                    g.open_spells.sample(now, ms, false, 0.0, 0.0, fade, hold);
                }
            }
            None => g.no_chains[k] += 1,
        }
    });
}

/// The check's report (`None`: no check running), for the log.
pub fn grip_report() -> Option<String> {
    if !GC_ON.load(Ordering::Relaxed) {
        return None;
    }
    Some(GC.with(|g| {
        for s in [&mut g.gun_spells, &mut g.bone_spells, &mut g.open_spells] {
            s.close();
        }
        for s in g.finger_spells.iter_mut() {
            s.close();
        }
        let deg = |v: f32| if v.is_finite() { format!("{v:+.0}") } else { String::from("?") };
        let hand = |k: usize| {
            format!(
                "{} calls ({} settling, {} in the reload); bend over the most fingers.rs gives, per finger (skeleton's order) {}/{}/{}/{}/{} deg, over {:.0}: {}, backwards joints: {}; bone length off by up to {:.1} mm, over 5 mm: {}; no fingers known {}; spells:{}",
                g.calls[k],
                g.settling[k],
                g.reloading[k],
                deg(g.over[k][0]),
                deg(g.over[k][1]),
                deg(g.over[k][2]),
                deg(g.over[k][3]),
                deg(g.over[k][4]),
                GC_OVER_DEG,
                g.broken[k],
                g.backwards[k],
                g.stretch[k] * 1000.0,
                g.torn[k],
                g.no_chains[k],
                g.finger_spells[k].text(" deg over", " backwards"),
            )
        };
        let mut faults = alloc::vec::Vec::new();
        if g.gun_move > 0.02 || g.gun_turn > 5.0 {
            faults.push("the gun moves in the hand");
        }
        if g.bone_deg > 3.0 || g.bone_m > 0.01 {
            faults.push("the gun's bone off its rest place");
        }
        if g.broken[0] + g.broken[1] > 0 {
            faults.push("a finger bent too far");
        }
        if g.backwards[0] + g.backwards[1] > 0 {
            faults.push("a finger joint bent backwards");
        }
        if g.torn[0] + g.torn[1] > 0 {
            faults.push("a finger bone stretched");
        }
        if g.open_n > 0 {
            faults.push("the left hand open on the gun");
        }
        format!(
            "{}: the weapon in the right hand: {} looks, moved up to {:.1} cm, turned up to {:.1} deg, spells (cm, deg):{} | its bone off the rest place up to {:.1} cm {:.1} deg ({} calls; while drawing {:.1} cm {:.0} deg, in the reload {:.1} cm {:.0} deg), spells (cm, deg):{} | left hand holding the gun (twohand::holding 0.9 or more; most seen {:.2}): {} calls, curl of the four fingers {} deg on the average (least {}), open: {}, nearest joint to the gun bone's line {}, spells (deg):{} | left: {} | right: {} | faults: {}",
            g.name,
            g.gun_n,
            g.gun_move * 100.0,
            g.gun_turn,
            g.gun_spells.text(" cm", " deg"),
            g.bone_m * 100.0,
            g.bone_deg,
            g.bone_n,
            g.bone_draw[0] * 100.0,
            g.bone_draw[1],
            g.bone_reload[0] * 100.0,
            g.bone_reload[1],
            g.bone_spells.text(" cm", " deg"),
            g.hold_max,
            g.held_n,
            if g.held_n > 0 { format!("{:.0}", g.curl_sum / g.held_n as f32) } else { String::from("?") },
            if g.curl_min.is_finite() { format!("{:.0}", g.curl_min) } else { String::from("?") },
            g.open_n,
            if g.barrel.is_finite() { format!("{:.0} mm", g.barrel * 1000.0) } else { String::from("?") },
            g.open_spells.text(" deg", ""),
            hand(0),
            hand(1),
            if faults.is_empty() { String::from("none") } else { faults.join(", ") }
        )
    }))
}

#[cfg(test)]
mod gc_tests {
    use super::*;

    #[test]
    fn bends_and_backwards() {
        let v = |x: f32, y: f32| Vec3::new(x, y, 0.0);
        // Straight, then two joints bent 90 degrees the same way: none backwards.
        let pts = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, -1.0), v(0.0, -1.0)];
        let (deg, axis) = gc_bends(&pts, 4);
        assert!((deg[1] - 90.0).abs() < 0.1 && (deg[2] - 90.0).abs() < 0.1);
        assert_eq!(gc_backwards(&deg, &axis), 0);
        // The last joint bent the other way, less: backwards.
        let pts = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, -1.0), v(2.0, -1.0)];
        let (deg, axis) = gc_bends(&pts, 4);
        assert!(deg[2] < 91.0);
        let pts2 = [v(0.0, 0.0), v(1.0, 0.0), v(1.5, -1.0), v(2.5, -1.2)];
        let (d2, a2) = gc_bends(&pts2, 4);
        assert_eq!(gc_backwards(&d2, &a2), 1);
        let _ = (deg, axis);
    }

    #[test]
    fn spells() {
        let mut s = Spells::NEW;
        s.sample(1_000_000, 0, true, 5.0, 10.0, 0.5, 0.0);
        s.sample(1_100_000, 100, true, 8.0, 26.0, 1.0, 0.0);
        s.sample(1_200_000, 200, false, 0.0, 0.0, 1.0, 0.0);
        assert!(s.open.is_some());
        s.sample(1_500_000, 500, false, 0.0, 0.0, 1.0, 0.0);
        assert!(s.open.is_none() && s.n == 1);
        assert_eq!(s.list[0].peak, 8.0);
        assert_eq!(s.list[0].fade, 0.5);
        assert!(s.text(" cm", " deg").contains("0.0-0.1 s: 8.0 cm 26 deg"));
    }
}

// ---------------------------------------------------------------------------------------------
// The weapon held as the game holds it (agarre3). Before, the weapon's bone was put back in the
// hand where the skeleton's REST pose has it: the gun's x along the hand's, the grip nowhere near
// the palm (Axel 2026-12-11: the pistol sits above the fist and points up). Now the hand's way of
// holding each weapon is learnt from the game's own pose (its hand and the weapon's bone as the
// game posed them, before this mod writes anything), per weapon, away from shots (0.6 s after
// one) and from draws (1.2 s after the weapon changes), and the weapon is kept in the hand that
// way. The rest pose's way stays until a weapon has 30 calm looks.
// Also measured, for the arm that moves while aiming and the gun that jumps on a shot: the right
// shoulder among the ped's bones, calm and within 0.6 s of a shot; the game's own hold within
// 0.6 s of a shot against the learnt one.
// ---------------------------------------------------------------------------------------------

/// Setting `grip_game` (default on): keep the weapon in the hand as the game holds it.
static GH_ON: AtomicBool = AtomicBool::new(true);
/// The weapon in the player's hand (reload.rs, ten times a second) and since when (us).
static GH_WEAPON: AtomicU32 = AtomicU32::new(0);
static GH_WEAPON_US: AtomicU64 = AtomicU64::new(0);
/// More than the guns there are (0.9.207: 32 were full, and the others were never learnt).
const GH_SLOTS: usize = 64;
/// A hold is kept in the store once it has this many looks (and again when it is full).
const GH_SAVE_AT: u32 = 12;
const GH_LEARNT: u32 = 12;
const GH_AFTER_SHOT_US: u64 = 600_000;
const GH_AFTER_DRAW_US: u64 = 1_200_000;
/// Once a weapon has this many looks, a look this far from the mean is odd and not taken in.
/// (0.9.207: 3 degrees and 8 mm, before 8 and 15: poses of the game's 5 to 8 degrees off, one
/// after another, pulled a pistol's hold 8 degrees away and its fingers up to 40.)
const GH_ODD_FROM: u32 = 10;
const GH_ODD_DEG: f32 = 3.0;
const GH_ODD_M: f32 = 0.008;
/// The hold stops learning at this many looks.
const GH_FULL: u32 = 300;
/// Looks this soon after a shot are the kick, not the hold.
const GH_KICK_US: u64 = 250_000;
/// The hold is steady when it is this near the look before.
const GH_STEADY_DEG: f32 = 1.5;
const GH_STEADY_M: f32 = 0.004;
/// agarre13: the game's own hold of the gun's bone in the right hand, measured with the game
/// posing the arm itself (no hands given) while aiming the shotgun and the rifle (the pistol's is
/// 6 deg / 1.2 cm from it). Used for a gun until its own hold is learnt.
const GH_GAME_Q: [f32; 4] = [0.178, 0.100, 0.002, 0.979];
const GH_GAME_T: [f32; 3] = [0.068, 0.011, -0.036];
/// A look (or a stored hold) further than this from [`GH_GAME_Q`]/[`GH_GAME_T`] is not the game's
/// hold (the identity hold the long guns learnt was 23 deg / 4.6 cm off).
const GH_GATE_DEG: f32 = 12.0;
const GH_GATE_M: f32 = 0.03;

fn gh_game() -> ([f32; 4], Vec3) {
    let q = unit_q(GH_GAME_Q).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    (q, Vec3::new(GH_GAME_T[0], GH_GAME_T[1], GH_GAME_T[2]))
}

/// How far a hold is from the game's measured one (deg, m), and whether it is near enough.
fn gh_vs_game(q: [f32; 4], t: Vec3) -> (f32, f32, bool) {
    let (gq, gt) = gh_game();
    let (d, m) = (turn_deg(q, gq), (t - gt).length());
    (
        d,
        m,
        d.is_finite() && m.is_finite() && d <= GH_GATE_DEG && m <= GH_GATE_M,
    )
}

#[derive(Clone, Copy)]
struct GhSlot {
    hash: u32,
    n: u32,
    q_sum: [f32; 4],
    t_sum: [f32; 3],
    /// Calm looks far from the mean so far (over 4 degrees or 1 cm), and the most.
    odd: u32,
    dev_deg: f32,
    dev_m: f32,
    /// Looks within 0.6 s of a shot: how far from the learnt hold.
    shot_n: u32,
    shot_deg: f32,
    shot_m: f32,
    /// Looks the same as what this mod wrote the call before (the game did not pose it again).
    own: u32,
    away: u32,
    /// Looks with the game not aiming (its gun not pointing ahead of the body), and with the
    /// hold moving; the look before.
    low: u32,
    moving: u32,
    /// agarre13: steady aiming looks far from the game's measured hold (not taken in).
    far: u32,
    prev_q: [f32; 4],
    prev_t: Vec3,
    /// How many looks it had when it was last kept in the store (0: never).
    saved_n: u32,
}

impl GhSlot {
    const NEW: GhSlot = GhSlot {
        hash: 0,
        n: 0,
        q_sum: [0.0; 4],
        t_sum: [0.0; 3],
        odd: 0,
        dev_deg: 0.0,
        dev_m: 0.0,
        shot_n: 0,
        shot_deg: 0.0,
        shot_m: 0.0,
        own: 0,
        away: 0,
        low: 0,
        moving: 0,
        far: 0,
        prev_q: [0.0, 0.0, 0.0, 1.0],
        prev_t: Vec3::new(0.0, 0.0, 0.0),
        saved_n: 0,
    };

    fn mean(&self) -> Option<([f32; 4], Vec3)> {
        if self.n == 0 {
            return None;
        }
        let q = unit_q(self.q_sum)?;
        let k = 1.0 / self.n as f32;
        Some((
            q,
            Vec3::new(self.t_sum[0] * k, self.t_sum[1] * k, self.t_sum[2] * k),
        ))
    }

    fn learnt(&self) -> Option<([f32; 4], Vec3)> {
        if self.n >= GH_LEARNT {
            self.mean()
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
struct Gh {
    slots: [GhSlot; GH_SLOTS],
    shots_seen: u32,
    last_shots: u32,
    shot_us: u64,
    /// The right shoulder among the ped's bones: calm mean and how far it went, calm and on shots.
    sh_n: u32,
    sh_sum: [f32; 3],
    sh_calm: f32,
    sh_shot: f32,
    /// The hold this mod last wrote (to tell the game's own from it).
    wrote_q: [f32; 4],
    wrote_t: Vec3,
    kept_game: u32,
    kept_rest: u32,
}

impl Gh {
    const NEW: Gh = Gh {
        slots: [GhSlot::NEW; GH_SLOTS],
        shots_seen: 0,
        last_shots: u32::MAX,
        shot_us: 0,
        sh_n: 0,
        sh_sum: [0.0; 3],
        sh_calm: 0.0,
        sh_shot: 0.0,
        wrote_q: [0.0; 4],
        wrote_t: Vec3::new(0.0, 0.0, 0.0),
        kept_game: 0,
        kept_rest: 0,
    };

    fn slot(&mut self, hash: u32) -> Option<&mut GhSlot> {
        if hash == 0 {
            return None;
        }
        let i = match self.slots.iter().position(|s| s.hash == hash) {
            Some(i) => i,
            None => {
                let i = self.slots.iter().position(|s| s.hash == 0)?;
                self.slots[i] = GhSlot {
                    hash,
                    ..GhSlot::NEW
                };
                i
            }
        };
        Some(&mut self.slots[i])
    }
}

struct GhCell {
    busy: AtomicBool,
    v: core::cell::UnsafeCell<Gh>,
}

// SAFETY: the value is only touched with `busy` held.
unsafe impl Sync for GhCell {}

impl GhCell {
    fn with<R>(&self, f: impl FnOnce(&mut Gh) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: `busy` held.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}

static GH: GhCell = GhCell {
    busy: AtomicBool::new(false),
    v: core::cell::UnsafeCell::new(Gh::NEW),
};

/// The setting `grip_game`.
pub fn set_grip_game(on: bool) {
    GH_ON.store(on, Ordering::Relaxed);
}

/// Flips `grip_game` (the test key); gives the new value.
pub fn flip_grip_game() -> bool {
    !GH_ON.fetch_xor(true, Ordering::Relaxed)
}

/// The weapon now in the player's hand (0: none), from reload.rs.
pub fn set_weapon(hash: u32) {
    if GH_WEAPON.swap(hash, Ordering::Relaxed) != hash {
        GH_WEAPON_US.store(viper_rt::sys::now_us(), Ordering::Relaxed);
    }
}

/// q and -q are the same turn: `q` on the side of `r`.
fn gh_side(q: [f32; 4], r: [f32; 4]) -> [f32; 4] {
    if q[0] * r[0] + q[1] * r[1] + q[2] * r[2] + q[3] * r[3] < 0.0 {
        q.map(|v| -v)
    } else {
        q
    }
}

/// The game's own pose of the right hand (`hand`) and the weapon's bone, read before this mod
/// writes anything in this call; `shoulder`: the right upper arm's place among the ped's bones.
unsafe fn gh_seen(
    n: u32,
    hand: u16,
    grip: Option<&Grip>,
    object: &impl Fn(u16) -> usize,
    shoulder: Vec3,
    now: u64,
) {
    let shots = V_MINE.load(Ordering::Relaxed);
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    let since_draw = now.saturating_sub(GH_WEAPON_US.load(Ordering::Relaxed));
    // (0.9.207) Only while the holds loaded are this body's.
    let body = crate::hands::ready();
    let armed = crate::reload::armed(now) && hash != 0 && body.is_some();
    let known = body.and_then(|b| crate::hands::pistol(b, hash)).is_some();
    let gun = grip
        .filter(|g| g.ok[1] != 0 && u32::from(g.bone[1]) < n && u32::from(hand) < n)
        .map(|g| (rd_x(object(hand)), rd_x(object(g.bone[1]))));
    GH.with(|s| {
        if s.last_shots != u32::MAX && shots != s.last_shots {
            s.shot_us = now;
            s.shots_seen += shots.wrapping_sub(s.last_shots);
        }
        s.last_shots = shots;
        let on_shot = s.shot_us != 0 && now.saturating_sub(s.shot_us) < GH_AFTER_SHOT_US;
        // The shoulder.
        if armed && shoulder.is_finite() {
            if !on_shot {
                s.sh_n += 1;
                for (a, v) in s
                    .sh_sum
                    .iter_mut()
                    .zip([shoulder.x, shoulder.y, shoulder.z])
                {
                    *a += v;
                }
            }
            if s.sh_n >= GH_LEARNT {
                let k = 1.0 / s.sh_n as f32;
                let mean = Vec3::new(s.sh_sum[0] * k, s.sh_sum[1] * k, s.sh_sum[2] * k);
                let d = (shoulder - mean).length();
                if on_shot {
                    s.sh_shot = s.sh_shot.max(d);
                } else {
                    s.sh_calm = s.sh_calm.max(d);
                }
            }
        }
        let Some((h, x)) = gun else { return };
        if !armed || since_draw < GH_AFTER_DRAW_US {
            return;
        }
        let t = rotate(conj(h.q), x.t - h.t);
        let Some(q) = unit_q(qmul(conj(h.q), x.q)) else {
            return;
        };
        if !t.is_finite() {
            return;
        }
        // This mod's own hold read back (the game did not pose the bone again): near it, not only
        // the same bits (agarre3b: the shotgun and the rifle learnt from it).
        let own = turn_deg(q, s.wrote_q) < 0.5 && (t - s.wrote_t).length() < 0.002;
        let kick = s.shot_us != 0 && now.saturating_sub(s.shot_us) < GH_KICK_US;
        let Some(sl) = s.slot(hash) else { return };
        if t.length() > 0.3 {
            sl.away += 1;
            return;
        }
        if own {
            sl.own += 1;
            return;
        }
        if on_shot {
            if let Some((mq, mt)) = sl.learnt() {
                sl.shot_n += 1;
                sl.shot_deg = sl.shot_deg.max(turn_deg(q, mq));
                sl.shot_m = sl.shot_m.max((t - mt).length());
            }
        }
        // Only the game's aiming pose is the hold (agarre6: a long gun's bone sits far from it
        // in the hand while it is carried): the gun pointing ahead of the body, the hold steady
        // from one look to the next, and not in a shot's kick.
        let gx = rotate(x.q, Vec3::new(1.0, 0.0, 0.0));
        let steady =
            turn_deg(q, sl.prev_q) < GH_STEADY_DEG && (t - sl.prev_t).length() < GH_STEADY_M;
        sl.prev_q = q;
        sl.prev_t = t;
        if kick {
            return;
        }
        if !(gx.y > 0.6 && gx.x.abs() < 0.5) {
            sl.low += 1;
            return;
        }
        if !steady {
            sl.moving += 1;
            return;
        }
        if !gh_vs_game(q, t).2 {
            sl.far += 1;
            return;
        }
        let q = match sl.mean() {
            Some((mq, mt)) => {
                let (dd, dm) = (turn_deg(q, mq), (t - mt).length());
                if !(dd.is_finite() && dm.is_finite()) {
                    return;
                }
                sl.dev_deg = sl.dev_deg.max(dd);
                sl.dev_m = sl.dev_m.max(dm);
                if sl.n >= GH_ODD_FROM && (dd > GH_ODD_DEG || dm > GH_ODD_M) {
                    sl.odd += 1;
                    return;
                }
                // (0.9.207) How the game holds the pistols is known: nothing to learn.
                if known {
                    return;
                }
                // A good look at the game aiming this gun (also for its fingers, agarre11).
                GH_GOOD_HASH.store(hash, Ordering::Relaxed);
                GH_GOOD_US.store(now, Ordering::Relaxed);
                if sl.n >= GH_FULL {
                    return;
                }
                gh_side(q, mq)
            }
            None => q,
        };
        sl.n += 1;
        for i in 0..4 {
            sl.q_sum[i] += q[i];
        }
        for (a, v) in sl.t_sum.iter_mut().zip([t.x, t.y, t.z]) {
            *a += v;
        }
    });
}

/// How hand `k` keeps the weapon's bone (its turn and place in the hand's axes): as the game holds
/// the weapon now in the hand once learnt (right hand, `grip_game` on), else as the rest pose has it;
/// `count`: the keep itself (counted, and told to [`gh_seen`]).
///
/// (0.9.204) With the player's own values for that weapon on it (adjust.rs).
fn gh_hold(k: usize, gr: &Grip, now: u64, count: bool) -> ([f32; 4], Vec3) {
    gh_holds(k, gr, now, count).0
}

/// How a gun lies in a hand: its turn and place.
type Lies = ([f32; 4], Vec3);

/// [`gh_hold`], and the same without the player's values.
fn gh_holds(k: usize, gr: &Grip, now: u64, count: bool) -> (Lies, Option<Lies>) {
    let rest = (gr.q[k], Vec3::new(gr.t[k][0], gr.t[k][1], gr.t[k][2]));
    if k != 1 {
        return (rest, None);
    }
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    let on = GH_ON.load(Ordering::Relaxed) && crate::reload::armed(now);
    let mine = |h: ([f32; 4], Vec3)| {
        crate::reload::armed(now)
            .then(|| crate::adjust::on_hold(hash, h.0, h.1))
            .flatten()
    };
    let body = crate::hands::ready();
    let known = body
        .filter(|_| on)
        .and_then(|b| crate::hands::pistol(b, hash))
        .and_then(|p| Some((unit_q(p.q)?, Vec3::new(p.t[0], p.t[1], p.t[2]))));
    let (raw, own) = GH.with(|s| {
        let got = if known.is_some() {
            known
        } else if on && body.is_some() {
            s.slots
                .iter()
                .find(|sl| sl.hash == hash && hash != 0)
                .and_then(|sl| sl.learnt())
        } else {
            None
        };
        match got {
            Some(hold) => {
                let own = mine(hold);
                if count {
                    s.kept_game += 1;
                    (s.wrote_q, s.wrote_t) = own.unwrap_or(hold);
                }
                (hold, own)
            }
            None => {
                // agarre13: a gun not learnt yet is held as the game holds guns, not as the
                // rest pose (23-26 deg off).
                let fall = if on && hash != 0 { gh_game() } else { rest };
                let own = mine(fall);
                if count {
                    s.kept_rest += 1;
                    (s.wrote_q, s.wrote_t) = own.unwrap_or(fall);
                }
                (fall, own)
            }
        }
    });
    if count {
        hold_seen(
            turn_deg(raw.0, rest.0) > 0.01 || (raw.1 - rest.1).length() > 0.0005,
            hash,
            on,
            now,
        );
    }
    (own.unwrap_or(raw), own.map(|_| raw))
}

/// (0.9.204) The hand that would hold the gun just where it is, had the player no values of their
/// own for it: the game's shots and its muzzle record are told from there (its own hand holds the
/// gun its own way, and it does not fire a gun that points away from its aim).
fn hand_unadjusted(hand: Xform, hold: ([f32; 4], Vec3), raw: ([f32; 4], Vec3)) -> Option<Xform> {
    let q = unit_q(qmul(qmul(hand.q, hold.0), conj(raw.0)))?;
    let t = hand.t + rotate(hand.q, hold.1) - rotate(q, raw.1);
    t.is_finite().then_some(Xform { q, t })
}

/// For the log: each weapon's hold as the game has it, the shoulder, the shots.
pub fn gh_note() -> String {
    GH.with(|s| {
        let mut t = format!(
            " | grip as the game holds it ({}; weapon now {:#010x}): kept so {} times, as the rest pose {}; shots seen {}; right shoulder calm most {:.1} cm off its mean, within 0.6 s of a shot most {:.1} cm",
            if GH_ON.load(Ordering::Relaxed) { "on" } else { "OFF" },
            GH_WEAPON.load(Ordering::Relaxed),
            s.kept_game,
            s.kept_rest,
            s.shots_seen,
            s.sh_calm * 100.0,
            s.sh_shot * 100.0
        );
        t.push_str(&gun_len_note());
        t.push_str(&crate::fingers::grip_note());
        t.push_str(&ge_off_note());
        t.push_str(&format!(
            "; the hands' axes are the rest pose's, the live fingers' were most {:.1} deg (left) {:.1} deg (right) off them, now {:.1} and {:.1}",
            f32::from_bits(AXES_OFF[0].load(Ordering::Relaxed)),
            f32::from_bits(AXES_OFF[1].load(Ordering::Relaxed)),
            f32::from_bits(AXES_NOW[0].load(Ordering::Relaxed)),
            f32::from_bits(AXES_NOW[1].load(Ordering::Relaxed))
        ));
        for sl in s.slots.iter().filter(|sl| sl.hash != 0) {
            let held = match sl.mean() {
                Some((q, p)) => {
                    let x = rotate(q, Vec3::new(1.0, 0.0, 0.0));
                    let z = rotate(q, Vec3::new(0.0, 0.0, 1.0));
                    let rest = GRIP.read().filter(|g| g.ok[1] != 0);
                    let vs = rest.map_or(String::from("?"), |g| {
                        format!(
                            "{:.0} deg, {:.1} cm",
                            turn_deg(q, g.q[1]),
                            (p - Vec3::new(g.t[1][0], g.t[1][1], g.t[1][2])).length() * 100.0
                        )
                    });
                    format!(
                        "at [{:.3}, {:.3}, {:.3}] x [{:.2}, {:.2}, {:.2}] z [{:.2}, {:.2}, {:.2}], from the rest pose's {}",
                        p.x, p.y, p.z, x.x, x.y, x.z, z.x, z.y, z.z, vs
                    )
                }
                None => String::from("none yet"),
            };
            t.push_str(&format!(
                "; {:#010x}: {} calm looks{} {}, odd {} (most {:.1} deg {:.1} cm); on shots {} (most {:.1} deg {:.1} cm off); own {}, away {}, the game not aiming {}, hold moving {}, far from the game's hold {}",
                sl.hash,
                sl.n,
if sl.saved_n != 0 { " (learnt, in the store)" } else if sl.n >= GH_LEARNT { " (learnt)" } else { "" },
                held,
                sl.odd,
                sl.dev_deg,
                sl.dev_m * 100.0,
                sl.shot_n,
                sl.shot_deg,
                sl.shot_m * 100.0,
                sl.own,
                sl.away,
                sl.low,
                sl.moving,
                sl.far
            ));
        }
        t
    })
}

#[cfg(test)]
mod adjusted_tests {
    use super::*;

    #[test]
    fn the_game_is_told_of_the_gun_as_it_would_hold_it() {
        let hand = Xform {
            q: unit_q([0.1, -0.4, 0.2, 0.9]).unwrap(),
            t: Vec3::new(0.3, 0.4, 0.5),
        };
        let raw = gh_game();
        let hash = 0x2222_0001;
        assert!(crate::adjust::set(hash, [2.0, -1.0, 0.5, 12.0, -8.0, 20.0]));
        let hold = crate::adjust::on_hold(hash, raw.0, raw.1).unwrap();
        let h = hand_unadjusted(hand, hold, raw).unwrap();
        // The bone as drawn, and as that hand would have it with the game's hold.
        let (bq, bt) = (qmul(hand.q, hold.0), hand.t + rotate(hand.q, hold.1));
        assert!(turn_deg(bq, qmul(h.q, raw.0)) < 0.1);
        assert!((bt - (h.t + rotate(h.q, raw.1))).length() < 1.0e-5);
        // With nothing on it, the hand itself.
        let same = hand_unadjusted(hand, raw, raw).unwrap();
        assert!(turn_deg(same.q, hand.q) < 0.1 && (same.t - hand.t).length() < 1.0e-5);
    }
}

#[cfg(test)]
mod car_hold_tests {
    use super::*;

    #[test]
    fn the_other_hand_holds_the_gun_the_same_way() {
        // Hands along x with the thumb up (z); their palms look to each other.
        let hand = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let (q, t) = gh_game();
        let (ql, tl) = mirror_hold(q, t, &hand, &hand).unwrap();
        for axis in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)] {
            let (r, l) = (rotate(q, axis), rotate(ql, axis));
            assert!(
                (l - Vec3::new(r.x, -r.y, r.z)).length() < 1.0e-3,
                "{r:?} {l:?}"
            );
        }
        assert!((tl - Vec3::new(t.x, -t.y, t.z)).length() < 1.0e-5);
        // There and back again.
        let (qb, tb) = mirror_hold(ql, tl, &hand, &hand).unwrap();
        assert!(turn_deg(q, qb) < 0.1 && (tb - t).length() < 1.0e-5);
        assert!(mirror_hold(q, t, &[0.0; 6], &hand).is_none());
    }

    #[test]
    fn a_pistol_in_a_vehicle_lies_as_measured_for_the_body_played() {
        crate::arsenal::fill();
        const PISTOL: u32 = 0x362C_337E;
        const RIFLE: u32 = 0x298D_4E30;
        // Not before that body's holds are loaded; what is no pistol goes as the game holds guns.
        let game = gh_game();
        for body in [crate::hands::JASON, crate::hands::LUCIA] {
            let p = crate::hands::pistol(body, PISTOL).unwrap();
            let (q, t) = right_hold(Some(body), PISTOL);
            assert!(turn_deg(q, unit_q(p.q).unwrap()) < 0.1);
            assert!((t - Vec3::new(p.t[0], p.t[1], p.t[2])).length() < 1.0e-6);
            assert_eq!(right_hold(Some(body), RIFLE).0, game.0);
        }
        assert_eq!(right_hold(None, PISTOL).0, game.0);
    }
}

#[cfg(test)]
mod gh_tests {
    use super::*;

    #[test]
    fn side_and_slots() {
        let q = [0.0, 0.0, 0.0, 1.0];
        assert_eq!(gh_side([0.0, 0.0, 0.0, -1.0], q), q);
        let mut g = Gh::NEW;
        for i in 1..=GH_SLOTS as u32 {
            assert!(g.slot(i).is_some());
        }
        assert!(g.slot(99).is_none());
        assert!(g.slot(3).is_some());
        let s = g.slot(1).unwrap();
        s.n = GH_LEARNT;
        s.q_sum = [0.0, 0.0, 0.0, GH_LEARNT as f32];
        s.t_sum = [0.01 * GH_LEARNT as f32, 0.0, 0.0];
        let (mq, mt) = s.learnt().unwrap();
        assert!((mq[3] - 1.0).abs() < 1e-6 && (mt.x - 0.01).abs() < 1e-6);
    }

    #[test]
    fn game_hold_gate() {
        // The identity hold the long guns learnt: refused.
        let (d, m, near) = gh_vs_game([0.0, 0.0, 0.0, 1.0], Vec3::new(0.043, -0.033, -0.004));
        assert!(!near && d > 20.0 && m > 0.04);
        // The pistol's learnt hold and the game's long-gun aim: taken.
        assert!(
            gh_vs_game(
                [0.169, 0.148, 0.001, 0.974],
                Vec3::new(0.078, 0.014, -0.035)
            )
            .2
        );
        assert!(gh_vs_game([0.193, 0.098, 0.0, 0.976], Vec3::new(0.069, 0.013, -0.038)).2);
        assert!(
            gh_vs_game(
                [0.173, 0.100, 0.002, 0.980],
                Vec3::new(0.067, 0.010, -0.035)
            )
            .2
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The drawn weapon against the weapon's bone this mod keeps in the hand (agarre4). Axel: "al
// disparar el arma gira" while the bone is kept still in the hand: is what is drawn (the weapon's
// entity) somewhere else, and does it jump on a shot? Seen by the muzzle record's writer: the
// entity's place and axes in the kept bone's axes, against the first calm look after a draw, calm
// and within 0.6 s of a shot; and one log line per shot (the first look after it): how far the
// entity is from where it sat, and which way (up) the entity, the record and the kept bone point.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct GhKept {
    time_us: u64,
    q: [f32; 4],
    t: [f32; 3],
}

static GH_KEPT: Seq<GhKept> = Seq::new(GhKept {
    time_us: 0,
    q: [0.0, 0.0, 0.0, 1.0],
    t: [0.0; 3],
});

/// The weapon's bone as the keep wrote it (right hand; the ped's bones' axes).
fn gh_kept(q: [f32; 4], t: Vec3, now: u64) {
    KEPT_MINE.store(MINE.load(Ordering::Relaxed), Ordering::Relaxed);
    GH_KEPT.write(GhKept {
        time_us: now,
        q,
        t: [t.x, t.y, t.z],
    });
}

#[derive(Clone, Copy)]
struct GhEnt {
    hash: u32,
    n: u32,
    ref_p: Vec3,
    ref_x: Vec3,
    ref_z: Vec3,
    calm_m: f32,
    calm_deg: f32,
    shot_n: u32,
    shot_m: f32,
    shot_deg: f32,
    logged_shot: u64,
}

impl GhEnt {
    const NEW: GhEnt = GhEnt {
        hash: 0,
        n: 0,
        ref_p: Vec3::new(0.0, 0.0, 0.0),
        ref_x: Vec3::new(0.0, 0.0, 0.0),
        ref_z: Vec3::new(0.0, 0.0, 0.0),
        calm_m: 0.0,
        calm_deg: 0.0,
        shot_n: 0,
        shot_m: 0.0,
        shot_deg: 0.0,
        logged_shot: 0,
    };
}

struct GeCell {
    busy: AtomicBool,
    v: core::cell::UnsafeCell<[GhEnt; GH_SLOTS]>,
}

// SAFETY: the value is only touched with `busy` held.
unsafe impl Sync for GeCell {}

impl GeCell {
    fn with<R>(&self, f: impl FnOnce(&mut [GhEnt; GH_SLOTS]) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: `busy` held.
        let r = f(unsafe { &mut *self.v.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}

static GE: GeCell = GeCell {
    busy: AtomicBool::new(false),
    v: core::cell::UnsafeCell::new([GhEnt::NEW; GH_SLOTS]),
};

fn ge_deg(a: Vec3, b: Vec3) -> f32 {
    libm::acosf(a.dot(b).clamp(-1.0, 1.0)).to_degrees()
}

/// From the muzzle record's writer: `weapon`'s entity against the kept bone; `rows`, `place`: the
/// player's axes and place; `db`: the record's line among the ped's bones.
unsafe fn gh_entity(now: u64, weapon: usize, rows: &[Vec3; 3], place: Vec3, db: Vec3) {
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    if hash == 0 || !crate::reload::armed(now) {
        return;
    }
    let Some((er, ep)) = ped_axes(rd::<usize>(weapon + REC_ENTITY)) else {
        return;
    };
    let pos = to_body(rows, place, ep);
    let ax =
        [0, 1, 2].map(|i| Vec3::new(er[i].dot(rows[0]), er[i].dot(rows[1]), er[i].dot(rows[2])));
    let Some(k) = GH_KEPT
        .read()
        .filter(|k| k.time_us != 0 && now.saturating_sub(k.time_us) < 100_000)
    else {
        ge_native(now, hash, pos, ax[0]);
        return;
    };
    let bt = Vec3::new(k.t[0], k.t[1], k.t[2]);
    let (p, x, z) = (
        rotate(conj(k.q), pos - bt),
        rotate(conj(k.q), ax[0]),
        rotate(conj(k.q), ax[2]),
    );
    if !(p.is_finite() && x.is_finite() && z.is_finite()) || p.length() > 1.0 {
        return;
    }
    let since_draw = now.saturating_sub(GH_WEAPON_US.load(Ordering::Relaxed));
    let shot_us = GH.with(|s| s.shot_us);
    let on_shot = shot_us != 0 && now.saturating_sub(shot_us) < GH_AFTER_SHOT_US;
    if since_draw >= GH_AFTER_DRAW_US && !on_shot && p.length() < GK_NEAR_M {
        crate::bodysize::weapon(hash, k.q, bt, pos);
    }
    let bone_x = rotate(k.q, Vec3::new(1.0, 0.0, 0.0));
    // Away from where it sat on the kept bone (agarre10: 3 cm or 5 deg), any time.
    let sat = GE.with(|all| {
        all.iter()
            .find(|e| e.hash == hash && e.n > 0)
            .map(|e| (e.ref_p, e.ref_x, e.ref_z))
    });
    if let Some((rp, rx, rz)) = sat {
        let (m, deg) = ((p - rp).length(), ge_deg(x, rx).max(ge_deg(z, rz)));
        if since_draw >= GH_AFTER_DRAW_US && (m > 0.03 || deg > 5.0) && p.length() <= GE_OFF_M {
            ge_off(now, true, p - rp, deg, &k, p, pos, ax[0]);
        }
    }
    let line = GE.with(|all| {
        let i = all
            .iter()
            .position(|e| e.hash == hash)
            .or_else(|| all.iter().position(|e| e.hash == 0))?;
        let e = &mut all[i];
        if e.hash == 0 {
            *e = GhEnt { hash, ..GhEnt::NEW };
        }
        if e.n == 0 {
            if since_draw < GH_AFTER_DRAW_US || on_shot {
                return None;
            }
            e.ref_p = p;
            e.ref_x = x;
            e.ref_z = z;
        }
        e.n += 1;
        let (m, deg) = ((p - e.ref_p).length(), ge_deg(x, e.ref_x).max(ge_deg(z, e.ref_z)));
        if on_shot {
            e.shot_n += 1;
            e.shot_m = e.shot_m.max(m);
            e.shot_deg = e.shot_deg.max(deg);
        } else {
            e.calm_m = e.calm_m.max(m);
            e.calm_deg = e.calm_deg.max(deg);
        }
        if on_shot && e.logged_shot != shot_us {
            e.logged_shot = shot_us;
            return Some(format!(
                "vr grip shot: {hash:#010x} {:.0} ms after the shot: the drawn weapon {:.1} cm and {:.1} deg from where it sat on the kept bone (now at [{:.3}, {:.3}, {:.3}] in the bone's axes); up: the drawn weapon's x {:.2}, the record's line {:.2}, the kept bone's x {:.2}",
                now.saturating_sub(shot_us) as f32 / 1000.0,
                m * 100.0,
                deg,
                p.x,
                p.y,
                p.z,
                ax[0].z,
                db.z,
                bone_x.z
            ));
        }
        None
    });
    if let Some(l) = line {
        viper::log!("{l}");
    }
}

/// For the log: the drawn weapon against the kept bone, per weapon.
pub fn ge_note() -> String {
    GE.with(|all| {
        let mut t = String::from(" | the drawn weapon on the kept bone:");
        let mut any = false;
        for e in all.iter().filter(|e| e.hash != 0) {
            any = true;
            t.push_str(&format!(
                " {:#010x}: {} looks, sits at [{:.3}, {:.3}, {:.3}] x [{:.2}, {:.2}, {:.2}]; calm most {:.1} cm {:.1} deg, within 0.6 s of a shot {} looks most {:.1} cm {:.1} deg;",
                e.hash,
                e.n,
                e.ref_p.x,
                e.ref_p.y,
                e.ref_p.z,
                e.ref_x.x,
                e.ref_x.y,
                e.ref_x.z,
                e.calm_m * 100.0,
                e.calm_deg,
                e.shot_n,
                e.shot_m * 100.0,
                e.shot_deg
            ));
        }
        if !any {
            t.push_str(" none yet");
        }
        t
    })
}

/// The counts since the last reset, and what the first writing call saw.
pub fn describe() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let mut s = format!(
        "pose calls {} player {} | written L {} R {} (goal out of reach L {} R {}; no bend L {} R {}) | hands turned L {} R {} (fingers not told L {} R {}) | misfits {} stale {} bad size {}",
        l(&CALLS),
        l(&MINE),
        l(&WRITTEN[0]),
        l(&WRITTEN[1]),
        l(&UNREACHED[0]),
        l(&UNREACHED[1]),
        l(&SKIPPED[0]),
        l(&SKIPPED[1]),
        l(&TURNED[0]),
        l(&TURNED[1]),
        l(&NO_AXES[0]),
        l(&NO_AXES[1]),
        l(&MISFITS),
        l(&STALE),
        l(&BAD_SIZE)
    );
    s.push_str(&roll_note());
    let list = |l: &[AtomicUsize; 4], bones: bool| {
        let mut t = String::new();
        for v in l
            .iter()
            .map(|a| a.load(Ordering::Relaxed))
            .filter(|v| *v != 0)
        {
            t.push_str(&format!(" {v:#x}"));
            if bones && readable(v, nm::SKEL_ACTIVE_BONES + 4) {
                // SAFETY: a skeleton the pose function was called with, its memory still there.
                t.push_str(&format!(" ({} bones)", unsafe {
                    rd::<u32>(v + nm::SKEL_ACTIVE_BONES)
                }));
            }
        }
        t
    };
    s.push_str(&format!(
        " | frame: arm turns written L {} R {} (values not as read {}, of them no turn {}, the others at most {:.1} deg off, none there {}, found as this mod left them {}); the player's frames:{} (another than the call before: {} times); other skeletons posed from the player's frame: {} calls{}; other skeletons with the player's body: {} calls{}",
        l(&FRAMED[0]),
        l(&FRAMED[1]),
        l(&FRAME_MISFITS),
        l(&FRAME_NO_TURN),
        l(&FRAME_OFF_DEG) as f32 / 10.0,
        l(&FRAME_EMPTY),
        l(&FRAME_KEPT),
        list(&FRAMES, false),
        l(&FRAME_CHANGES),
        l(&SAME_FRAME),
        list(&SAME_FRAME_SKELS, true),
        l(&SAME_DATA),
        list(&SAME_DATA_SKELS, true)
    ));
    s.push_str(" | the other skeletons, each:");
    s.push_str(&twin_note());
    s.push_str(&follow_note());
    s.push_str(&model_note());
    s.push_str(&early_note());
    s.push_str(&hinge_note());
    s.push_str(&vector_note());
    s.push_str(&record_note());
    if let Some(sn) = SEEN.read().filter(|s| s.have != 0) {
        s.push_str(&format!(
            " | first write: {} bones, root entry q {:.2?} t {:.2?}, head {:.2?}",
            sn.bones,
            &sn.root[..4],
            &sn.root[4..],
            sn.head
        ));
        for (k, name) in ["L", "R"].into_iter().enumerate() {
            let a = sn.arm[k];
            if a != [0.0; 9] {
                let len = |i: usize| {
                    Vec3::new(a[i + 3] - a[i], a[i + 4] - a[i + 1], a[i + 5] - a[i + 2]).length()
                };
                s.push_str(&format!(
                    "; {name} shoulder {:.2?} elbow {:.2?} wrist {:.2?} (bones {:.2} + {:.2} m) goal {:.2?} hand q {:.2?}, its fingers along {:.2?} and thumb's side {:.2?} (its own axes)",
                    &a[..3],
                    &a[3..6],
                    &a[6..],
                    len(0),
                    len(3),
                    sn.goal[k],
                    sn.hand_q[k],
                    &sn.axes[k][..3],
                    &sn.axes[k][3..]
                ));
            }
        }
    }
    s.push_str(&crate::fingers::note());
    s
}

/// On unload (and when nothing is wanted any more): the page's slot goes back to the original
/// function, and calls in our code are let finish (bounded wait).
pub fn unload() {
    set_mode(OFF);
    MODEL.release();
    EARLY.store(EARLY_OFF, Ordering::Relaxed);
    SOLVE.release();
    // SAFETY: the object is checked to be the player's still before the bit is cleared.
    unsafe { block_release(viper_rt::engine::local_ped()) };
    // SAFETY: removed only from the player's blackboard now, the one they were set on.
    unsafe { idle_release(idle_blackboard(viper_rt::engine::local_ped())) };
    VECTOR.release();
    RECORD.release();
    crate::magazine::unload();
    crate::grab::unload();
    crate::strike::unload();
    let page = STUB.load(Ordering::Acquire);
    let orig = ORIGINAL.load(Ordering::Acquire);
    if page != 0 && orig != 0 {
        // SAFETY: our own page, the slot is a pointer-sized aligned field.
        unsafe { core::ptr::write_volatile((page + SLOT) as *mut usize, orig) };
    }
    if (page != 0 && orig != 0) || MODEL.installed() || VECTOR.installed() || SOLVE.installed() {
        let start = viper_rt::sys::now_us();
        while IN_FLIGHT.load(Ordering::Acquire) != 0
            && viper_rt::sys::now_us().saturating_sub(start) < 100_000
        {
            core::hint::spin_loop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1.0e-4
    }

    /// The arm after a bend: elbow and wrist.
    fn bent(s: Vec3, e: Vec3, w: Vec3, b: &Bend) -> (Vec3, Vec3) {
        let e1 = s + rotate(b.upper, e - s);
        let w1 = s + rotate(b.upper, w - s);
        (e1, b.elbow + rotate(b.fore, w1 - b.elbow))
    }

    #[test]
    fn a_loose_bone_is_told_from_the_hips() {
        // 0 the root; 1 the hips with a long chain; 12 loose, 13 and 14 below it.
        let mut up = alloc::vec![-1, 0];
        up.extend(1..11);
        up.extend([0, 12, 13]);
        assert_eq!(up.len(), 15);
        assert_eq!([12, 13, 14].map(|b| loose_top(&up, b)), [Some(12); 3]);
        assert_eq!([0, 1, 5, 11, 99].map(|b| loose_top(&up, b)), [None; 5]);
        // Parents that never end.
        assert_eq!(loose_top(&[-1, 2, 1], 1), None);
    }

    #[test]
    fn the_gap_of_an_arm_against_the_games() {
        let (s, e, w) = (
            Vec3::new(0.0, 0.0, 1.4),
            Vec3::new(0.0, 0.0, 1.1),
            Vec3::new(0.0, 0.0, 0.8),
        );
        // Left as the game has it: no gap.
        assert_eq!(arm_gap(s, e, w, e, w), [0.0, 0.0, 0.0]);
        // The arm raised straight ahead: the upper arm turned a quarter turn.
        let g = arm_gap(s, e, w, Vec3::new(0.0, 0.3, 1.4), Vec3::new(0.0, 0.6, 1.4));
        assert!(
            (g[0] - libm::sqrtf(0.72)).abs() < 1e-4
                && (g[1] - libm::sqrtf(0.18)).abs() < 1e-4
                && (g[2] - 90.0).abs() < 1e-3,
            "{g:?}"
        );
        // Only the forearm bent: the elbow stays, the wrist moves.
        let g = arm_gap(s, e, w, e, Vec3::new(0.0, 0.3, 1.1));
        assert!(g[0] > 0.4 && g[1] == 0.0 && g[2] == 0.0, "{g:?}");
    }

    #[test]
    fn the_wrist_reaches_a_goal_within_reach_and_the_bones_keep_their_lengths() {
        let (s, e, w) = (
            Vec3::new(0.2, 0.0, 1.4),
            Vec3::new(0.25, 0.0, 1.12),
            Vec3::new(0.27, 0.05, 0.86),
        );
        let goal = Vec3::new(0.3, 0.4, 1.2);
        let b = solve(s, e, w, goal, Vec3::new(0.5, -0.4, -1.0)).unwrap();
        let (e1, w1) = bent(s, e, w, &b);
        assert!(b.reached);
        assert!(close(e1, b.elbow), "{e1:?} {:?}", b.elbow);
        assert!(close(w1, goal), "{w1:?}");
        assert!(((e1 - s).length() - (e - s).length()).abs() < 1.0e-4);
        assert!(((w1 - e1).length() - (w - e).length()).abs() < 1.0e-4);
        // The elbow is below the line from shoulder to hand.
        let mid = s + (goal - s) * 0.5;
        assert!(e1.z < mid.z);
    }

    #[test]
    fn the_reach_measure_tells_how_short_the_arm_was() {
        let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let _ = reach_note();
        reach_bucket(false);
        // Arm 0.27 + 0.26; a goal 0.40 ahead is within reach, one 0.73 ahead is 0.20 short.
        reach_seen(
            1,
            v(0.0, 0.0, 0.0),
            v(0.27, 0.0, 0.0),
            v(0.53, 0.0, 0.0),
            v(0.0, 0.40, 0.0),
        );
        reach_bucket(true);
        reach_seen(
            1,
            v(0.0, 0.0, 0.0),
            v(0.27, 0.0, 0.0),
            v(0.53, 0.0, 0.0),
            v(0.0, 0.73, 0.0),
        );
        let note = reach_note();
        assert!(note.contains("camera at the eye point R: 1 poses, goal on average (0.00, 0.40, 0.00) far 0.40, arm 0.53; more than 2 cm short in 0 "), "{note}");
        assert!(note.contains("camera pushed ahead (moving) R: 1 poses, goal on average (0.00, 0.73, 0.00) far 0.73, arm 0.53; more than 2 cm short in 1 (on average 0.20, most 0.20; there ahead 0.73, up 0.00)"), "{note}");
        assert!(reach_note().ends_with("no arm solved"));
    }

    #[test]
    fn a_goal_too_far_stretches_the_arm_towards_it() {
        let (s, e, w) = (
            Vec3::new(0.2, 0.0, 1.4),
            Vec3::new(0.2, 0.0, 1.1),
            Vec3::new(0.2, 0.0, 0.85),
        );
        let goal = Vec3::new(0.2, 1.5, 1.4);
        let b = solve(s, e, w, goal, Vec3::new(0.5, -0.4, -1.0)).unwrap();
        let (_, w1) = bent(s, e, w, &b);
        assert!(!b.reached);
        assert!(close(w1, b.wrist));
        assert!(
            (w1.y - 0.55).abs() < 0.01 && (w1.z - 1.4).abs() < 0.03,
            "{w1:?}"
        );
    }

    #[test]
    fn an_arc_turns_one_direction_into_the_other() {
        let (a, b) = (Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, 1.0, 0.0));
        assert!(close(rotate(arc(a, b), a), b));
        assert!(close(rotate(arc(a, -a), a), -a));
    }

    /// A right hand's knuckles in the hand bone's axes: fingers along +x, the thumb's side
    /// towards -z, the palm towards -y (thumb, index, middle, ring, little).
    fn right_hand() -> [Vec3; 5] {
        [
            Vec3::new(0.03, -0.02, -0.03),
            Vec3::new(0.09, 0.0, -0.03),
            Vec3::new(0.092, 0.0, -0.005),
            Vec3::new(0.088, 0.0, 0.015),
            Vec3::new(0.078, 0.0, 0.035),
        ]
    }

    #[test]
    fn a_hand_tells_its_fingers_from_its_thumb() {
        let (along, thumb) = hand_axes(&right_hand(), None).unwrap();
        assert!(along.x > 0.99, "{along:?}");
        assert!(
            thumb.z < -0.99 && along.dot(thumb).abs() < 1.0e-4,
            "{thumb:?}"
        );
        // In any order of the fingers, and mirrored (a left hand).
        let mut other = right_hand();
        other.swap(0, 3);
        let (a2, t2) = hand_axes(&other, None).unwrap();
        assert!(close(a2, along) && close(t2, thumb));
        let left = right_hand().map(|v| Vec3::new(v.x, v.y, -v.z));
        let (a3, t3) = hand_axes(&left, None).unwrap();
        assert!(a3.x > 0.99 && t3.z > 0.99, "{a3:?} {t3:?}");
        // Four chains are not a hand.
        assert!(hand_axes(&right_hand()[..4], None).is_none());
        // Told which is the thumb, the same.
        let (a4, t4) = hand_axes(&right_hand(), Some(0)).unwrap();
        assert!(close(a4, along) && close(t4, thumb));
    }

    #[test]
    fn a_part_of_a_turn_is_a_smaller_turn_around_the_same_line() {
        let q = arc(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        assert!(close(
            rotate(part(q, 1.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        ));
        assert!(close(
            rotate(part(q, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(1.0, 0.0, 0.0)
        ));
        let half = rotate(part(q, 0.5), Vec3::new(1.0, 0.0, 0.0));
        assert!(
            (half.x - half.y).abs() < 1.0e-4 && half.z.abs() < 1.0e-4,
            "{half:?}"
        );
        assert!(close(
            rotate(part(q, f32::NAN), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(1.0, 0.0, 0.0)
        ));
    }

    #[test]
    fn a_turn_puts_the_fingers_and_the_thumb_where_they_are_wanted() {
        let (f, t) = hand_axes(&right_hand(), None).unwrap();
        for (c, d) in [
            (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)),
            (Vec3::new(0.0, 0.0, 1.0), Vec3::new(-1.0, 0.0, 0.0)),
            (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)),
            (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0)),
            (Vec3::new(0.6, 0.8, 0.0), Vec3::new(0.0, 0.3, 1.0)),
        ] {
            let q = frame_turn(f, t, c, d).unwrap();
            let c1 = unit(c).unwrap();
            let d1 = unit(d - c1 * d.dot(c1)).unwrap();
            assert!(close(rotate(q, f), c1), "{c:?}: {:?}", rotate(q, f));
            assert!(close(rotate(q, t), d1), "{d:?}: {:?}", rotate(q, t));
        }
        // A right hand with its fingers ahead and its thumb up shows its back to the right.
        let q = frame_turn(f, t, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)).unwrap();
        let palm = rotate(q, Vec3::new(0.0, -1.0, 0.0));
        assert!(palm.x < -0.99, "{palm:?}");
    }

    #[test]
    fn shared_data_reads_back() {
        static S: Seq<[u32; 3]> = Seq::new([0; 3]);
        S.write([1, 2, 3]);
        assert_eq!(S.read(), Some([1, 2, 3]));
    }

    /// The 0.9.2 log's left shoulder helpers (from the shoulder; the arm hangs): those along
    /// the arm take all of its turn, those at the joint half, those towards the neck none.
    #[test]
    fn the_shoulders_helpers_follow_the_arm_by_where_they_are() {
        let v = Vec3::new;
        let (s, e) = (v(-0.20, -0.04, 0.44), v(-0.29, 0.00, 0.16));
        let c = s + v(0.17, 0.01, -0.01);
        let w = |x: f32, y: f32, z: f32| shoulder_weight(s + v(x, y, z), s, e, c);
        // 199, 200: on the upper arm.
        assert!(w(-0.04, 0.03, -0.10) > 0.99 && w(-0.02, 0.03, -0.13) > 0.99);
        // 205: at the joint. 202: out past it.
        assert!(
            (w(0.01, -0.01, 0.00) - 0.5).abs() < 0.01 && (w(-0.05, 0.04, 0.04) - 0.5).abs() < 0.01
        );
        // 198 (the group's top, at the collarbone's start), 201, 203, 206, 207, 213: towards the neck.
        for p in [
            (0.17, 0.01, -0.01),
            (0.02, -0.01, 0.08),
            (0.14, 0.06, 0.01),
            (0.04, 0.00, 0.08),
            (0.08, -0.01, 0.07),
            (0.05, 0.01, 0.06),
        ] {
            assert_eq!(w(p.0, p.1, p.2), 0.0, "{p:?}");
        }
        // 204, 209, 211, 212: behind, towards the back: little or none.
        for p in [
            (0.02, -0.10, 0.04),
            (0.09, -0.07, 0.05),
            (0.13, -0.07, 0.05),
            (0.09, -0.12, -0.06),
        ] {
            assert!(w(p.0, p.1, p.2) < 0.2, "{p:?}");
        }
        // The same on the right.
        let (s, e) = (v(0.16, -0.05, 0.44), v(0.27, -0.05, 0.16));
        let c = s + v(-0.17, 0.01, -0.01);
        assert!(shoulder_weight(s + v(0.04, 0.03, -0.10), s, e, c) > 0.99);
        assert_eq!(shoulder_weight(s + v(-0.04, 0.00, 0.08), s, e, c), 0.0);
    }

    /// A made-up skeleton with some of the body's bones, as the game's memory has one: the
    /// skeleton's fields, and its buffer (locals, the root entry, objects, then for each bone
    /// of the whole skeleton its entry or -1). `bones`: (bone, where it is).
    struct Fake {
        skel: alloc::vec::Vec<u64>,
        buf: alloc::vec::Vec<u64>,
        n: usize,
    }

    impl Fake {
        fn new(total: usize, bones: &[(u16, Vec3)]) -> Fake {
            let n = bones.len();
            let mut f = Fake {
                skel: alloc::vec![0u64; 0x1E0 / 8],
                buf: alloc::vec![0u64; ((2 * n + 1) * 0x30 + 2 * total).div_ceil(8) + 1],
                n,
            };
            let (skel, buf) = (f.skel.as_mut_ptr() as usize, f.buf.as_mut_ptr() as usize);
            unsafe {
                *(skel as *mut usize) = buf;
                *((skel + nm::SKEL_PRIMARY_BONES) as *mut u32) = total as u32;
                *((skel + nm::SKEL_TOTAL_BONES) as *mut u32) = total as u32;
                *((skel + nm::SKEL_ACTIVE_BONES) as *mut u32) = n as u32;
                let slots = buf + (2 * n + 1) * 0x30;
                for b in 0..total {
                    *((slots + 2 * b) as *mut i16) = -1;
                }
                for (s, (b, at)) in bones.iter().enumerate() {
                    *((slots + 2 * usize::from(*b)) as *mut i16) = s as i16;
                    for entry in [buf + s * 0x30, buf + (n + 1 + s) * 0x30] {
                        wr_q(entry, [0.0, 0.0, 0.0, 1.0]);
                    }
                    wr_t(buf + (n + 1 + s) * 0x30, *at);
                }
            }
            f
        }

        fn object(&self, s: usize) -> Xform {
            unsafe { rd_x(self.buf.as_ptr() as usize + (self.n + 1 + s) * 0x30) }
        }
    }

    /// A skeleton with the player's body and the player's pose gets the player's arm, by the
    /// entries its bones have there; one in another pose is left as it is.
    #[test]
    fn a_twin_in_the_players_pose_gets_the_arm_and_another_ped_does_not() {
        let v = Vec3::new;
        // The body: 0 root, 1 spine, 2 collarbone, 3 upper arm, 4 forearm, 5 hand, 6 head, 7 a finger.
        let places = [
            v(0.0, 0.0, 0.0),
            v(0.0, 0.0, 0.3),
            v(-0.05, 0.0, 0.45),
            v(-0.2, 0.0, 0.45),
            v(-0.2, 0.0, 0.15),
            v(-0.2, 0.05, -0.1),
            v(0.0, 0.05, 0.64),
            v(-0.2, 0.06, -0.18),
        ];
        let mut arm = Arm::NONE;
        arm.ok = 1;
        (
            arm.upper,
            arm.fore,
            arm.hand,
            arm.upper_parent,
            arm.fore_parent,
            arm.hand_parent,
        ) = (3, 4, 5, 2, 3, 4);
        (arm.n_upper, arm.n_fore, arm.n_hand) = (4, 3, 2);
        arm.below_upper[..4].copy_from_slice(&[3, 4, 5, 7]);
        arm.below_fore[..3].copy_from_slice(&[4, 5, 7]);
        arm.below_hand[..2].copy_from_slice(&[5, 7]);
        let rig = Rig {
            skel: 1,
            head: 6,
            arms: [arm, Arm::NONE],
            bones: 8,
        };
        let mut kept = Kept {
            have: 8,
            at: [[0.0; 3]; KEPT],
            axes: [[0.0; 6]; 2],
            axes_ok: [0; 2],
        };
        for (b, p) in places.iter().enumerate() {
            kept.at[b] = [p.x, p.y, p.z];
        }
        let goal = v(-0.35, 0.3, 0.4);
        let goals = Goals {
            mode: LIVE,
            time_us: 1000,
            on: [1, 0],
            at: [[goal.x, goal.y, goal.z], [0.0; 3]],
            turn: [0; 2],
            along: [[0.0; 3]; 2],
            thumb: [[0.0; 3]; 2],
        };
        // The twin has the spine, the collarbone, the arm and the head, in an order of its own
        // (no root, no finger): 9 bones there would be more, it has 6 of the 8.
        let order = [6u16, 1, 2, 5, 4, 3];
        let mut bones: alloc::vec::Vec<(u16, Vec3)> = order
            .iter()
            .map(|b| (*b, places[usize::from(*b)]))
            .collect();
        // (Eight bones are needed to tell a pose: two more of the body, where the player's are.)
        let twin = Fake::new(8, &bones);
        let skel = twin.skel.as_ptr() as usize;
        unsafe { twin_arms(skel, 14, &goals, &kept, &rig, 1000) };
        // Six bones are too few to tell the pose by: nothing is written.
        assert!(close(twin.object(3).t, places[5]) && O_WROTE[14].load(Ordering::Relaxed) == 0);
        // With the root and the finger too it is told, and the hand goes to the goal.
        bones.push((0, places[0]));
        bones.push((7, places[7]));
        let twin = Fake::new(8, &bones);
        // The player's arm is all the way over to this mod's (0.9.51).
        FADE_AT[0].store(1000, Ordering::Relaxed);
        FADE_W[0].store(1.0f32.to_bits(), Ordering::Relaxed);
        unsafe { twin_arms(twin.skel.as_ptr() as usize, 14, &goals, &kept, &rig, 1000) };
        assert_eq!(O_WROTE[14].load(Ordering::Relaxed), 1);
        let (shoulder, elbow, hand, finger) = (
            twin.object(5).t,
            twin.object(4).t,
            twin.object(3).t,
            twin.object(7).t,
        );
        assert!(close(shoulder, places[3]) && close(hand, goal), "{hand:?}");
        assert!(
            ((elbow - shoulder).length() - 0.3).abs() < 1.0e-3
                && ((hand - elbow).length() - (places[5] - places[4]).length()).abs() < 1.0e-3
        );
        // The finger keeps its distance from the hand; the head, the spine and the collarbone stay.
        assert!(((finger - hand).length() - (places[7] - places[5]).length()).abs() < 1.0e-3);
        assert!(
            close(twin.object(0).t, places[6])
                && close(twin.object(1).t, places[1])
                && close(twin.object(2).t, places[2])
        );
        // The forearm's local says how it is turned from the upper arm now.
        let (u, f) = (twin.object(5), twin.object(4));
        let local = unsafe { rd_x(twin.buf.as_ptr() as usize + 4 * 0x30) };
        let want = qmul(conj(u.q), f.q);
        assert!(local
            .q
            .iter()
            .zip(want)
            .all(|(a, b)| (a - b).abs() < 1.0e-5));
        // Another ped with the same body, its arm elsewhere: counted, not written.
        let mut other = bones.clone();
        for (b, p) in other.iter_mut() {
            if [3, 4, 5, 7].contains(b) {
                *p = *p + v(0.0, 0.1, 0.05);
            }
        }
        let ped = Fake::new(8, &other);
        unsafe { twin_arms(ped.skel.as_ptr() as usize, 15, &goals, &kept, &rig, 1000) };
        assert_eq!(
            (
                O_WROTE[15].load(Ordering::Relaxed),
                O_OTHER_POSE[15].load(Ordering::Relaxed)
            ),
            (0, 1)
        );
        assert!(close(ped.object(3).t, places[5] + v(0.0, 0.1, 0.05)));
        // And stale goals write nothing.
        let twin = Fake::new(8, &bones);
        unsafe {
            twin_arms(
                twin.skel.as_ptr() as usize,
                13,
                &goals,
                &kept,
                &rig,
                1000 + STALE_US + 1,
            )
        };
        assert!(close(twin.object(3).t, places[5]) && O_WROTE[13].load(Ordering::Relaxed) == 0);
    }

    /// A bone's place in the skeleton comes from its parents', whatever their order in the list.
    #[test]
    fn the_rest_pose_follows_the_parents() {
        let v = Vec3::new;
        let quarter = [
            0.0,
            0.0,
            core::f32::consts::FRAC_1_SQRT_2,
            core::f32::consts::FRAC_1_SQRT_2,
        ]; // x to y
        let x = |q: [f32; 4], t: Vec3| Xform { q, t };
        let id = [0.0, 0.0, 0.0, 1.0];
        // 0: the root, turned; 1 hangs from 2 (which comes after it); 2 from 0; 3 from itself; 4 from nowhere in the list.
        let locals = [
            x(quarter, v(1.0, 0.0, 0.0)),
            x(id, v(0.5, 0.0, 0.0)),
            x(id, v(2.0, 0.0, 0.0)),
            x(id, v(0.0, 0.0, 0.0)),
            x(id, v(0.0, 0.0, 0.0)),
        ];
        let out = objects_from(&locals, &[-1, 2, 0, 3, 9]);
        assert!(close(out[0].unwrap().t, v(1.0, 0.0, 0.0)));
        assert!(close(out[2].unwrap().t, v(1.0, 2.0, 0.0)));
        assert!(close(out[1].unwrap().t, v(1.0, 2.5, 0.0)));
        assert!(out[3].is_none() && out[4].is_none());
    }

    #[test]
    fn the_distance_to_a_stretch_is_to_its_nearest_point() {
        let v = Vec3::new;
        let (d, f) = to_stretch(v(0.5, 0.2, 0.0), v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0));
        assert!((d - 0.2).abs() < 1.0e-6 && (f - 0.5).abs() < 1.0e-6);
        let (d, f) = to_stretch(v(1.3, 0.4, 0.0), v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0));
        assert!((d - 0.5).abs() < 1.0e-6 && f == 1.0);
    }

    /// An arm stretched to the side in the rest pose and hanging now: the bones it carries keep
    /// their place on it, the body's bones beside it do not, and bones away from it are not
    /// looked at.
    #[test]
    fn an_arm_carries_the_bones_that_keep_their_place_on_it() {
        let v = Vec3::new;
        let id = [0.0, 0.0, 0.0, 1.0];
        let x = |q: [f32; 4], t: Vec3| Xform { q, t };
        // Rest: shoulder at (-0.2, 0, 1.4), the arm along -x. Now: turned a quarter around y
        // at the shoulder, so that it hangs along -z (-x goes to -z: x to z).
        let s = v(-0.2, 0.0, 1.4);
        let rest_arm = [
            x(id, s),
            x(id, s + v(-0.3, 0.0, 0.0)),
            x(id, s + v(-0.56, 0.0, 0.0)),
        ];
        let turn = arc(v(-1.0, 0.0, 0.0), v(0.0, 0.0, -1.0));
        let moved = |p: Vec3| s + rotate(turn, p - s);
        let now_arm = [
            x(turn, s),
            x(turn, moved(rest_arm[1].t)),
            x(turn, moved(rest_arm[2].t)),
        ];
        // A sleeve's bone at the middle of the upper arm, 5 cm off its line, carried.
        let sleeve = s + v(-0.15, 0.05, 0.0);
        let (part, off) = rides_on(&rest_arm, &now_arm, sleeve, moved(sleeve)).unwrap();
        assert!(off < 0.001 && part == 0, "{part} {off}");
        // The same bone left where the animation's arm was: it is seen, and it is not carried.
        let (_, off) = rides_on(&rest_arm, &now_arm, sleeve, sleeve).unwrap();
        assert!(off > 0.15, "{off}");
        // A cuff's bone at the wrist, carried by the hand: also found.
        let cuff = s + v(-0.6, 0.0, 0.03);
        let (part, off) = rides_on(&rest_arm, &now_arm, cuff, moved(cuff)).unwrap();
        assert!(off < 0.001 && part == 2, "{part} {off}");
        // A bone of the chest by the shoulder joint, and one at the hip: not on the arm.
        assert!(rides_on(
            &rest_arm,
            &now_arm,
            s + v(0.02, 0.05, -0.05),
            s + v(0.02, 0.05, -0.05)
        )
        .is_none());
        assert!(rides_on(
            &rest_arm,
            &now_arm,
            v(-0.15, 0.0, 0.95),
            v(-0.15, 0.0, 0.95)
        )
        .is_none());
        // With the forearm bent now, a bone on the forearm keeps its place on the forearm only.
        let bend = arc(v(0.0, 0.0, -1.0), v(0.0, 1.0, 0.0));
        let elbow = now_arm[1].t;
        let fore_q = qmul(bend, turn);
        let on_fore = |p: Vec3| elbow + rotate(bend, moved(p) - elbow);
        let bent = [
            now_arm[0],
            x(fore_q, elbow),
            x(fore_q, on_fore(rest_arm[2].t)),
        ];
        let ring = s + v(-0.45, 0.0, 0.04);
        let (part, off) = rides_on(&rest_arm, &bent, ring, on_fore(ring)).unwrap();
        assert!(part == 1 && off < 0.001, "{part} {off}");
        // And one on the upper arm, 15 cm from the elbow, its place on the upper arm.
        let (part, off) = rides_on(&rest_arm, &bent, sleeve, moved(sleeve)).unwrap();
        assert!(part == 0 && off < 0.001, "{part} {off}");
    }

    /// A zeroed [`Track`] for `parents` (-1: none), with `listed` never looked at.
    fn track_for(parents: &[i32], listed: &[usize]) -> alloc::boxed::Box<Track> {
        // SAFETY: all zero is a valid `Track`.
        let mut t = unsafe {
            alloc::boxed::Box::from_raw(alloc::alloc::alloc_zeroed(
                core::alloc::Layout::new::<Track>(),
            ) as *mut Track)
        };
        t.n = parents.len() as u32;
        for (b, p) in parents.iter().enumerate() {
            t.up[b] = if *p < 0 { 0 } else { *p as u16 + 1 };
        }
        for b in listed {
            t.dead[*b] = LISTED;
        }
        t
    }

    /// A turn of `deg` degrees around `axis`.
    fn turn_by(axis: Vec3, deg: f32) -> [f32; 4] {
        let a = unit(axis).unwrap();
        let (s, c) = (
            libm::sinf(deg.to_radians() / 2.0),
            libm::cosf(deg.to_radians() / 2.0),
        );
        [a.x * s, a.y * s, a.z * s, c]
    }

    /// The pose of a small body at `time` (0 to 1 over a few steps): 0 root, 1 spine, 2
    /// collarbone, 3 upper arm, 4 forearm, 5 hand, 6 a chest bone, 7 a sleeve's bone that hangs
    /// from the spine but is kept on the forearm, 8 a bone below it, 9 a bone at the shoulder
    /// joint that does not turn with the arm, 10 a thigh, 11 a finger. `swing`: the arm swings
    /// and bends (else only the spine sways, the arm with it).
    fn body_at(time: f32, swing: bool) -> alloc::vec::Vec<Xform> {
        let v = Vec3::new;
        let x = |q: [f32; 4], t: Vec3| Xform { q, t };
        let wave = libm::sinf(time * 6.283);
        let root = Xform::IDENTITY;
        let spine = root.then(x(turn_by(v(0.0, 0.0, 1.0), 8.0 * wave), v(0.0, 0.0, 1.1)));
        let collar = spine.then(x(Xform::IDENTITY.q, v(-0.03, 0.0, 0.32)));
        let arm = if swing { 35.0 * wave } else { 0.0 };
        let upper = collar.then(x(turn_by(v(1.0, 0.0, 0.0), arm), v(-0.17, 0.0, 0.0)));
        let fore = upper.then(x(
            turn_by(
                v(1.0, 0.0, 0.0),
                if swing { 25.0 + 20.0 * wave } else { 25.0 },
            ),
            v(0.0, 0.0, -0.28),
        ));
        let hand = fore.then(x(
            turn_by(v(0.0, 0.0, 1.0), if swing { 15.0 * wave } else { 0.0 }),
            v(0.0, 0.0, -0.26),
        ));
        let chest = spine.then(x(Xform::IDENTITY.q, v(-0.12, 0.08, 0.25)));
        let sleeve = fore.then(x(turn_by(v(0.0, 1.0, 0.0), 30.0), v(0.03, 0.0, -0.10)));
        let below = sleeve.then(x(Xform::IDENTITY.q, v(0.0, 0.02, -0.05)));
        let joint = collar.then(x(Xform::IDENTITY.q, v(-0.17, 0.01, 0.0)));
        let thigh = root.then(x(Xform::IDENTITY.q, v(-0.1, 0.0, 0.95)));
        let finger = hand.then(x(Xform::IDENTITY.q, v(0.0, 0.0, -0.09)));
        alloc::vec![
            root, spine, collar, upper, fore, hand, chest, sleeve, below, joint, thigh, finger
        ]
    }

    const BODY_PARENTS: [i32; 12] = [-1, 0, 1, 2, 3, 4, 1, 1, 7, 2, 0, 5];

    fn looks(t: &mut Track, count: usize, swing: bool) {
        for i in 0..count {
            let pose = body_at(i as f32 / count as f32, swing);
            let object = |b: usize| pose[b];
            let mut segs: [Option<(Xform, Vec3)>; SEGS] = [None; SEGS];
            segs[0] = Some((pose[3], pose[4].t));
            segs[1] = Some((pose[4], pose[5].t));
            segs[2] = Some((
                pose[5],
                pose[5].t + rotate(pose[5].q, Vec3::new(0.0, 0.0, -0.1)),
            ));
            follow_look(t, pose.len(), &object, &segs);
        }
    }

    #[test]
    fn a_bone_kept_on_the_forearm_follows_it_and_the_torsos_bones_do_not() {
        // The arm's own bones (and its parents) are in the lists: never looked at.
        let mut t = track_for(&BODY_PARENTS, &[0, 1, 2, 3, 4, 5, 11]);
        looks(&mut t, 60, true);
        let (bone, seg, count, direct) = follow_find(&t);
        // The sleeve's bone follows the left forearm (part 1); the bone below it comes with it.
        assert_eq!(
            (count, direct),
            (2, 1),
            "{:?} {:?}",
            &bone[..count],
            &seg[..count]
        );
        assert_eq!((bone[0], seg[0], bone[1], seg[1]), (7, 1, 8, 1));
        // The chest's bone, the one at the shoulder joint and the thigh do not follow any part.
        assert!([6, 9, 10].iter().all(|b| follow_part(&t, *b).is_none()));
        // The one at the joint keeps its place on the upper arm but not its turn: that is why.
        let (ok, dev, moved, r, turned) = follow_judge(&t.pairs[9][0]).unwrap();
        assert!(
            !ok && dev <= FOLLOW_KEEP * moved && r > FOLLOW_TURN * turned,
            "{dev} {moved} {r} {turned}"
        );
        // The log names it and its numbers.
        let numbers = follow_judge(&t.pairs[7][1]).unwrap();
        assert!(
            numbers.0
                && numbers.1 < 0.001
                && numbers.2 > 0.1
                && numbers.3 < 1.0
                && numbers.4 > 20.0,
            "{numbers:?}"
        );
    }

    #[test]
    fn nothing_is_said_while_the_arm_does_not_move_against_the_body() {
        let mut t = track_for(&BODY_PARENTS, &[0, 1, 2, 3, 4, 5, 11]);
        // The spine sways and carries the arm with it: the sleeve's bone and the chest's both
        // keep their place on the arm, and neither is told to follow.
        looks(&mut t, 60, false);
        let (_, _, count, _) = follow_find(&t);
        assert_eq!(count, 0);
        assert!(follow_judge(&t.pairs[7][1]).is_none() && follow_judge(&t.pairs[6][0]).is_none());
        // Too few looks say nothing either, however the arm swings.
        let mut t = track_for(&BODY_PARENTS, &[0, 1, 2, 3, 4, 5, 11]);
        looks(&mut t, FOLLOW_LOOKS as usize - 1, true);
        assert_eq!(follow_find(&t).2, 0);
    }

    /// The model is given the arm of the last pose call: its bones' turns go into the frame
    /// where the frame has a turn for them, the game's values come back before the pose
    /// function reads the frame, and an old arm is not written at all.
    #[test]
    fn the_models_frame_gets_the_arm_and_the_pose_gets_the_games_values_back() {
        // Bones 10, 11, 12 (the left arm): their turns are the frame's values 5, 9 and 13
        // (the second with the flag bit on its place; the third has no value: all ones).
        let mut holder = alloc::vec![0u8; MAP_IN_HOLDER + 16 * FRAME_ENTRY];
        for (bone, place) in [(10usize, 5u16), (11, 9 | 0x8000), (12, 13)] {
            let at = MAP_IN_HOLDER + bone * FRAME_ENTRY + 2;
            holder[at..at + 2].copy_from_slice(&place.to_le_bytes());
        }
        let game = [[0.0f32, 0.0, 0.0, 1.0], [0.6, 0.0, 0.0, 0.8]];
        let mut frame = alloc::vec![7.0f32; 24];
        frame[5..9].copy_from_slice(&game[0]);
        frame[9..13].copy_from_slice(&game[1]);
        for v in &mut frame[13..17] {
            *v = f32::from_bits(u32::MAX);
        }
        let mine = [
            [0.0f32, 0.6, 0.0, 0.8],
            [0.0, 0.0, 0.6, 0.8],
            [0.8, 0.0, 0.6, 0.0],
        ];
        let (f, h) = (frame.as_mut_ptr() as usize, holder.as_ptr() as usize);
        let now = 5_000_000;
        unsafe {
            // An arm of long ago: nothing is written.
            FEED.write(Feed {
                time_us: now - 2 * FEED_FRESH_US,
                on: [1, 0],
                bone: [[10, 11, 12], [0; 3]],
                q: [mine, [[0.0; 4]; 3]],
            });
            model_feed(f, h, now);
            assert_eq!([rd_x(f + 20).q, rd_x(f + 36).q], game);
            assert!(!SAVED.read().is_some_and(|s| s.frame != 0));
            // A fresh one: the two bones with a turn in the frame get it, twice over is once.
            FEED.write(Feed {
                time_us: now - 1000,
                on: [1, 0],
                bone: [[10, 11, 12], [0; 3]],
                q: [mine, [[0.0; 4]; 3]],
            });
            model_feed(f, h, now);
            model_feed(f, h, now);
            assert_eq!([rd_x(f + 20).q, rd_x(f + 36).q], [mine[0], mine[1]]);
            assert_eq!(rd_bits(f + 52), [u32::MAX; 4]);
            assert_eq!(SAVED.read().map(|s| (s.frame, s.n)), Some((f, 2)));
            // The game changes one of them afterwards: that one stays, the other goes back.
            wr_q16(f + 36, [1.0, 0.0, 0.0, 0.0]);
            model_restore(f);
            assert_eq!(
                [rd_x(f + 20).q, rd_x(f + 36).q],
                [game[0], [1.0, 0.0, 0.0, 0.0]]
            );
            assert!(!SAVED.read().is_some_and(|s| s.frame != 0));
            // Posed from another frame: this one is left alone, and nothing is kept.
            model_feed(f, h, now);
            let other = alloc::vec![0.0f32; 24];
            model_restore(other.as_ptr() as usize);
            assert_eq!(rd_x(f + 20).q, mine[0]);
            assert!(!SAVED.read().is_some_and(|s| s.frame != 0));
        }
        assert_eq!(frame[0], 7.0);
        assert_eq!(frame[17], 7.0);
    }

    /// How far up a shot's line points, for the log.
    #[test]
    fn a_line_says_how_far_up_it_points() {
        assert_eq!(line_up([1.0, 2.0, 3.0], [1.0, 2.0, 13.0]), Some(1.0));
        assert_eq!(line_up([1.0, 2.0, 3.0], [11.0, 2.0, 3.0]), Some(0.0));
        assert!((line_up([0.0, 0.0, 0.0], [3.0, 0.0, -4.0]).unwrap() + 0.8).abs() < 1.0e-6);
        assert_eq!(line_up([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), None);
    }

    #[test]
    fn a_shot_line_goes_from_the_games_hand_to_the_hand_posed_here() {
        // The ped looks to the west (ahead = -x of the world), 6 km from the middle.
        let rows = [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let place = Vec3::new(-1773.0, -5838.0, 3.0);
        assert!(axes_ok(&rows, place));
        assert!(!axes_ok(&[rows[0], rows[0], rows[2]], place));
        // The game's hand: 0.3 m ahead of the chest, not turned; the gun's line starts 0.2 m
        // ahead of it and goes on ahead.
        let game = [0.0, 0.0, 0.0, 1.0, 0.2, 0.3, 0.4];
        let start = to_world(&rows, place, Vec3::new(0.2, 0.5, 0.4));
        let end = to_world(&rows, place, Vec3::new(0.2, 250.5, 0.4));
        assert!((start - Vec3::new(-1773.5, -5837.8, 3.4)).length() < 1.0e-3);
        // The same hand: nothing moves.
        assert!((hand_move(&rows, place, &game, &game, start) - start).length() < 1.0e-3);
        // The hand posed here: raised at the side, turned so that what was ahead is up (a
        // quarter turn around the ped's x).
        let h = core::f32::consts::FRAC_1_SQRT_2;
        let mine = [h, 0.0, 0.0, h, 0.45, 0.15, 0.6];
        let (s2, e2) = (
            hand_move(&rows, place, &game, &mine, start),
            hand_move(&rows, place, &game, &mine, end),
        );
        assert!(
            (to_body(&rows, place, s2) - Vec3::new(0.45, 0.15, 0.8)).length() < 1.0e-3,
            "{:?}",
            to_body(&rows, place, s2)
        );
        assert!(((e2 - s2).length() - 250.0).abs() < 0.05);
        let up = line_up([s2.x, s2.y, s2.z], [e2.x, e2.y, e2.z]).unwrap();
        assert!(up > 0.999, "{up}");
        // In the game's hand's axes the line starts 0.2 m ahead.
        assert!(
            (in_hand(&game, to_body(&rows, place, start)) - Vec3::new(0.0, 0.2, 0.0)).length()
                < 1.0e-3
        );
    }

    #[test]
    fn a_guns_record_goes_to_the_games_hand_and_its_turn_with_it() {
        let h = core::f32::consts::FRAC_1_SQRT_2;
        // Any turn: its axes give it back.
        for q in [
            [0.0, 0.0, 0.0, 1.0],
            [h, 0.0, 0.0, h],
            [0.0, 0.0, h, h],
            [0.182_574_2, 0.365_148_4, 0.547_722_6, 0.730_296_7],
            [0.0, 1.0, 0.0, 0.0],
            [0.6, 0.0, 0.8, 0.0],
        ] {
            let axes = [
                rotate(q, Vec3::new(1.0, 0.0, 0.0)),
                rotate(q, Vec3::new(0.0, 1.0, 0.0)),
                rotate(q, Vec3::new(0.0, 0.0, 1.0)),
            ];
            let back = quat_of(&axes);
            for (i, e) in [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ]
            .into_iter()
            .enumerate()
            {
                assert!(
                    (rotate(back, e) - axes[i]).length() < 1.0e-4,
                    "{q:?} axis {i}"
                );
            }
        }
        // The ped looks to the west. The hand posed here is raised and turned so that what was
        // ahead is up; the game's hand is in front, not turned. A gun in the hand posed here
        // points up from 0.2 m above it.
        let rows = [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let place = Vec3::new(-1773.0, -5838.0, 3.0);
        let game = [0.0, 0.0, 0.0, 1.0, 0.2, 0.3, 0.4];
        let mine = [h, 0.0, 0.0, h, 0.45, 0.15, 0.6];
        let p = to_world(&rows, place, Vec3::new(0.45, 0.15, 0.8));
        // Its first axis (the barrel) is the world's up.
        let q = quat_of(&[
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
        ]);
        assert!((rotate(q, Vec3::new(1.0, 0.0, 0.0)) - Vec3::new(0.0, 0.0, 1.0)).length() < 1.0e-4);
        let (q2, p2) = record_on_game_hand(&rows, place, &game, &mine, q, p);
        // On the game's hand: 0.2 m ahead of it, pointing where the ped looks (the west).
        assert!(
            (to_body(&rows, place, p2) - Vec3::new(0.2, 0.5, 0.4)).length() < 1.0e-3,
            "{:?}",
            to_body(&rows, place, p2)
        );
        let barrel = rotate(q2, Vec3::new(1.0, 0.0, 0.0));
        assert!(
            (barrel - Vec3::new(-1.0, 0.0, 0.0)).length() < 1.0e-3,
            "{barrel:?}"
        );
        // And back with the move of the shots' line.
        assert!((hand_move(&rows, place, &game, &mine, p2) - p).length() < 1.0e-3);
    }

    #[test]
    fn a_stage_counts_its_contexts_and_their_mean_order() {
        // An address no real stage has, so that other tests' counts stay apart.
        let stage = 0x7FFF_0000usize;
        stage_note(stage, 3, 0, 2);
        stage_note(stage, 0, 6, 4);
        let i = (0..STAGES)
            .find(|i| STAGE_AT[*i].load(Ordering::Relaxed) == stage)
            .expect("the stage has a slot");
        let n = [0, 1, 2, 3, 4].map(|j| STAGE_N[i][j].load(Ordering::Relaxed));
        assert_eq!(n, [2, 1, 3, 6, 6]);
        assert_eq!(
            stage_row(stage, n),
            " game+0x7fff0000 x2 (fed 1, written 3, already 6, order 3.0);"
        );
        assert!(stage_row(1, [1, 0, 0, 0, 1]).starts_with(" other x1 "));
        assert!(stages_note().contains("game+0x7fff0000 x2"));
    }

    #[test]
    fn the_early_feeds_key_goes_round_its_kinds() {
        assert_eq!(early_next(EARLY_ALL), EARLY_OFF);
        assert_eq!(early_next(EARLY_OFF), EARLY_MAIN);
        assert_eq!(early_next(EARLY_MAIN), EARLY_ALL);
        assert_eq!(early_name(EARLY_ALL), "on, all layers");
    }

    #[test]
    fn an_arm_bent_by_its_hinge_is_the_same_from_any_pose() {
        let (s, goal) = (Vec3::new(0.2, 0.0, 1.4), Vec3::new(0.3, 0.45, 1.2));
        let pole = Vec3::new(0.5, -0.4, -1.0);
        let (x, z) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
        // Two poses to start from: the bones along x, the hinge along z, turned two ways.
        let poses = [
            (
                arc(x, unit(Vec3::new(0.3, 0.1, -1.0)).unwrap()),
                arc(x, unit(Vec3::new(0.2, 0.6, -0.5)).unwrap()),
            ),
            (
                arc(x, unit(Vec3::new(1.0, 0.3, 0.2)).unwrap()),
                arc(x, unit(Vec3::new(-0.2, 1.0, 0.1)).unwrap()),
            ),
        ];
        let mut ends = Vec::new();
        for (uq, fq) in poses {
            let e = s + rotate(uq, x * 0.30);
            let w = e + rotate(fq, x * 0.26);
            let bend = solve(s, e, w, goal, pole).unwrap();
            let hinged = hinge_bend(&bend, s, uq, fq, [x * 0.30, x * 0.26], z).unwrap();
            let upper = qmul(hinged.upper, uq);
            let fore = qmul(hinged.fore, qmul(hinged.upper, fq));
            // The bones go along the arm, to the elbow and to the wrist.
            assert!((s + rotate(upper, x * 0.30) - hinged.elbow).length() < 1.0e-4);
            assert!((hinged.elbow + rotate(fore, x * 0.26) - hinged.wrist).length() < 1.0e-4);
            // The forearm below the upper arm: a turn round the hinge, the way that bends.
            let axis = turn_axis(qmul(conj(upper), fore), 0.05, 3.1).unwrap();
            assert!(axis.dot(z) > 0.999, "{axis:?}");
            ends.push((upper, fore));
        }
        let same = |a: [f32; 4], b: [f32; 4]| {
            a.iter().zip(b).map(|(p, q)| p * q).sum::<f32>().abs() > 0.9999
        };
        assert!(same(ends[0].0, ends[1].0) && same(ends[0].1, ends[1].1));
        // A hinge along the bone is no hinge.
        let bend = solve(s, s + x * 0.3, s + x * 0.56, goal, pole).unwrap();
        let none = [0.0, 0.0, 0.0, 1.0];
        assert!(hinge_bend(&bend, s, none, none, [x, x], x).is_none());
    }

    #[test]
    fn an_arm_fits_the_hinge_it_was_bent_by() {
        let x = Vec3::new(1.0, 0.0, 0.0);
        let (s, e, w) = (
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.3, 0.0, 0.0),
            Vec3::new(0.3, 0.2, 0.1),
        );
        let (u, f) = (unit(e - s).unwrap(), unit(w - e).unwrap());
        let n = unit(cross(u, f)).unwrap();
        let z = Vec3::new(0.0, 0.0, 1.0);
        let (upper, fore) = (
            frame_turn(x, z, u, n).unwrap(),
            frame_turn(x, z, f, n).unwrap(),
        );
        let fit = |h: Vec3| hinge_fit([s, e, w], upper, fore, [x, x], h).unwrap();
        assert!(fit(z)[0] < 0.1 && fit(z)[1] < 0.1);
        let other = fit(Vec3::new(0.0, 0.0, -1.0));
        assert!((other[0] - 180.0).abs() < 0.5 && (other[1] - 180.0).abs() < 0.5);
        let side = fit(Vec3::new(0.0, 1.0, 0.0));
        assert!((side[0] - 90.0).abs() < 0.5 && (side[1] - 90.0).abs() < 0.5);
        // A straight arm has no plane to tell by.
        let straight = [s, e, Vec3::new(0.5, 0.0, 0.0)];
        assert!(hinge_fit(straight, upper, fore, [x, x], z).is_none());
    }

    #[test]
    fn arms_go_over_by_degrees() {
        let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        // A fresh start stays at the game's arm, then half a second to this mod's.
        assert_eq!(fade_next(0.7, 0, true, 1_000_000), 0.0);
        let w = fade_next(0.0, 1_000_000, true, 1_100_000);
        assert!((w - 0.2).abs() < 1e-6);
        assert_eq!(fade_next(0.9, 1_000_000, true, 1_200_000), 1.0);
        // Let go: back by degrees; after a long pause, from the game's again.
        assert!((fade_next(1.0, 1_000_000, false, 1_250_000) - 0.5).abs() < 1e-6);
        assert_eq!(
            fade_next(1.0, 1_000_000, true, 1_000_000 + FADE_GAP_US + 1),
            0.0
        );
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!((ease(0.5) - 0.5).abs() < 1e-6);
        // The bend in part: none at 0, all of it at 1, the elbow where the turn puts it.
        let (s, e, w) = (v(0.0, 0.0, 0.0), v(0.0, 0.0, -0.3), v(0.0, 0.0, -0.56));
        let b = solve(s, e, w, v(0.3, 0.2, -0.1), v(0.5, -0.4, -1.0)).unwrap();
        let none = fade_bend(&b, s, e, 0.0);
        assert!((none.elbow - e).length() < 1e-5);
        assert!(
            (none.upper[3].abs() - 1.0).abs() < 1e-5 && (none.fore[3].abs() - 1.0).abs() < 1e-5
        );
        let all = fade_bend(&b, s, e, 1.0);
        assert!((all.elbow - b.elbow).length() < 1e-6);
        let half = fade_bend(&b, s, e, 0.5);
        assert!(((half.elbow - s).length() - 0.3).abs() < 1e-4);
    }

    #[test]
    fn the_hands_test_moves_without_jumps() {
        for k in 0..2 {
            let mut last = sim_goal(k, 0);
            let mut t = 0u64;
            while t < 16_000_000 {
                t += 11_111;
                let now = sim_goal(k, t);
                // About 90 frames a second: never more than 4 cm in a frame.
                assert!(
                    (now - last).length() < 0.04,
                    "{k} at {t}: {}",
                    (now - last).length()
                );
                last = now;
            }
        }
    }

    #[test]
    fn the_idle_blocks_are_the_games_names() {
        let joaat = |name: &str| {
            let mut h: u32 = 0;
            for c in name.to_ascii_lowercase().bytes() {
                h = h.wrapping_add(u32::from(c));
                h = h.wrapping_add(h << 10);
                h ^= h >> 6;
            }
            h = h.wrapping_add(h << 3);
            h ^= h >> 11;
            h.wrapping_add(h << 15)
        };
        assert_eq!(
            IDLE_BLOCKS,
            [joaat("BlockFidgets"), joaat("BlockIdleVariation")]
        );
        let note = idle_note();
        assert!(
            note.contains("BlockFidgets and BlockIdleVariation set here 0 times"),
            "{note}"
        );
    }

    #[test]
    fn the_block_bit_is_set_while_wanted_and_given_up_after() {
        // Nothing wanted, nothing set here: nothing to do.
        assert_eq!(block_plan(false, 0, 0x1000), (false, false));
        // Wanted: set on the player's component; no component, nothing.
        assert_eq!(block_plan(true, 0, 0x1000), (false, true));
        assert_eq!(block_plan(true, 0, 0), (false, false));
        // Set here and still wanted on the same component: kept (set again if cleared).
        assert_eq!(block_plan(true, 0x1000, 0x1000), (false, true));
        // No longer wanted: given up.
        assert_eq!(block_plan(false, 0x1000, 0x1000), (true, false));
        // Another component now: the old one given up, the new one set.
        assert_eq!(block_plan(true, 0x1000, 0x2000), (true, true));
        assert_eq!(block_plan(true, 0x1000, 0), (true, false));
        let note = block_note();
        assert!(
            note.contains("the game's arm solver (type 14) for the player"),
            "{note}"
        );
    }

    #[test]
    fn the_elbows_hinge_is_the_bones_own_z() {
        let skel = 0x7700_0000usize;
        let bent = |deg: f32| {
            let half = deg.to_radians() / 2.0;
            [0.0, 0.0, libm::sinf(half), libm::cosf(half)]
        };
        assert!(
            hinge_of(1, skel).is_none(),
            "the bones' directions are not known yet"
        );
        hinge_along(1, skel, Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(hinge_of(1, skel).unwrap().0.z, 1.0);
        assert!(hinge_of(0, skel).is_none());
        // Too straight to tell, or mostly a twist along the bone: not counted.
        let before = HINGE_FOR[1].load(Ordering::Relaxed);
        hinge_sample(1, skel, bent(8.0));
        let half = 20.0f32.to_radians();
        hinge_sample(1, skel, [libm::sinf(half), 0.0, 0.0, libm::cosf(half)]);
        assert_eq!(HINGE_FOR[1].load(Ordering::Relaxed), before);
        hinge_sample(1, skel, bent(40.0));
        assert_eq!(HINGE_FOR[1].load(Ordering::Relaxed), before + 1);
        // The bone's own axis next to a direction that is off; none when it is between two.
        let off = own_axis(unit(Vec3::new(0.212, -0.820, 0.531)).unwrap()).unwrap();
        assert_eq!([off.x, off.y, off.z], [0.0, -1.0, 0.0]);
        assert!(own_axis(unit(Vec3::new(0.0, 0.7, 0.7)).unwrap()).is_none());
        // The other way round the same axis (the same turn, written with the other sign).
        assert!(turn_axis(bent(40.0).map(|v| -v), 0.1, 2.6).unwrap().z > 0.999);
    }
}

// ---- agarre5: only the gun in the hand counts (a holstered gun's record came by the hands) ----

/// The weapon's entity is the held gun's when it is this near the bone kept in the hand.
const GK_NEAR_M: f32 = 0.30;
const GK_NEAR_DEG: f32 = 40.0;
static GK_HELD: AtomicU32 = AtomicU32::new(0);
static GK_OTHER: AtomicU32 = AtomicU32::new(0);
static GK_BLIND: AtomicU32 = AtomicU32::new(0);
/// The last held gun's weapon and the last other one's (addresses, to tell them apart).
static GK_HELD_W: AtomicUsize = AtomicUsize::new(0);
/// When it was last seen in the hand (us).
static GK_HELD_US: AtomicU64 = AtomicU64::new(0);
static GK_OTHER_W: AtomicUsize = AtomicUsize::new(0);
static GK_SAME_W: AtomicU32 = AtomicU32::new(0);
/// The last other one in the kept bone's axes (place, then its x) and its x's up (f32 bits).
static GK_OTHER_AT: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];

/// Whether `weapon`'s record is the gun's in the hand posed here: its entity by the bone kept
/// in the hand (agarre4: another weapon's record, by the hip and pointing down, was taken as
/// the gun's and five shots of eight went into the ground). With no kept bone or no entity to
/// look at: `on_line`, as the two-handed hold always asked.
unsafe fn gk_held(now: u64, weapon: usize, rows: &[Vec3; 3], place: Vec3, on_line: bool) -> bool {
    if gun_hand() == 0 {
        // In a vehicle the game's own table says which hand the gun hangs from (0.9.193).
        let left = RIG.read().filter(|r| r.arms[0].ok != 0).map(|r| r.arms[0]);
        return match (car_bone_of(rd::<usize>(weapon + REC_ENTITY)), left) {
            (Some(b), Some(a)) => {
                b == a.hand || a.below_hand[..usize::from(a.n_hand).min(MAX_DESC)].contains(&b)
            }
            _ => on_line,
        };
    }
    let kept = GH_KEPT
        .read()
        .filter(|k| k.time_us != 0 && now.saturating_sub(k.time_us) < 100_000);
    let (Some(k), Some((er, ep))) = (kept, ped_axes(rd::<usize>(weapon + REC_ENTITY))) else {
        GK_BLIND.fetch_add(1, Ordering::Relaxed);
        return on_line;
    };
    let bt = Vec3::new(k.t[0], k.t[1], k.t[2]);
    let p = rotate(conj(k.q), to_body(rows, place, ep) - bt);
    let xb = Vec3::new(er[0].dot(rows[0]), er[0].dot(rows[1]), er[0].dot(rows[2]));
    let x = rotate(conj(k.q), xb);
    let held = p.is_finite()
        && x.is_finite()
        && p.length() < GK_NEAR_M
        && ge_deg(x, Vec3::new(1.0, 0.0, 0.0)) < GK_NEAR_DEG;
    gk_count(held);
    let deg = ge_deg(x, Vec3::new(1.0, 0.0, 0.0));
    if p.is_finite()
        && deg.is_finite()
        && (p.length() > GE_OFF_M || deg > GE_OFF_DEG)
        && !held
        && GK_HELD_W.load(Ordering::Relaxed) == weapon
    {
        ge_off(now, held, p, deg, &k, p, to_body(rows, place, ep), xb);
    }
    if held {
        GK_HELD.fetch_add(1, Ordering::Relaxed);
        GK_HELD_W.store(weapon, Ordering::Relaxed);
        GK_HELD_US.store(now, Ordering::Relaxed);
    } else {
        GK_OTHER.fetch_add(1, Ordering::Relaxed);
        GK_OTHER_W.store(weapon, Ordering::Relaxed);
        if GK_HELD_W.load(Ordering::Relaxed) == weapon {
            GK_SAME_W.fetch_add(1, Ordering::Relaxed);
        }
        for (slot, v) in GK_OTHER_AT.iter().zip([p.x, p.y, p.z, x.x, x.y, x.z, xb.z]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
    }
    held
}

/// The game's weapon in the hand posed here, seen there within the last quarter of a second.
pub fn held_weapon(now: u64) -> Option<usize> {
    let w = GK_HELD_W.load(Ordering::Relaxed);
    let fresh = now.saturating_sub(GK_HELD_US.load(Ordering::Relaxed)) < 250_000;
    (gun_hand() == 1 && w != 0 && fresh && crate::reload::armed(now)).then_some(w)
}

/// Whether `ped` is the player's.
pub fn is_player(ped: usize) -> bool {
    ped != 0 && ped == PLAYER.load(Ordering::Relaxed)
}

/// For the log: the records taken as the held gun's and the ones left out.
pub fn gk_note() -> String {
    let c = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let f = |i: usize| f32::from_bits(GK_OTHER_AT[i].load(Ordering::Relaxed));
    let mut t = format!(
        " | only the gun in the hand: {} records by the kept bone, {} left out as another weapon's, {} with no kept bone or entity (the barrel's line by the hand asked instead)",
        c(&GK_HELD),
        c(&GK_OTHER),
        c(&GK_BLIND)
    );
    if c(&GK_OTHER) != 0 {
        t.push_str(&format!(
            "; the last one left out at [{:.3}, {:.3}, {:.3}] x [{:.2}, {:.2}, {:.2}] in the kept bone's axes, its x up {:.2}, weapon {:#x} (the held gun's {:#x}; left out {} times with the held gun's own weapon)",
            f(0),
            f(1),
            f(2),
            f(3),
            f(4),
            f(5),
            f(6),
            GK_OTHER_W.load(Ordering::Relaxed),
            GK_HELD_W.load(Ordering::Relaxed),
            c(&GK_SAME_W)
        ));
    }
    t.push_str(&gk_by_note());
    t
}

/// The player's shots so far (lines asked for by the game for the player's weapon).
pub fn shots_mine() -> u32 {
    V_MINE.load(Ordering::Relaxed)
}

// ---- agarre6: the records by the kept bone and left out, per weapon in the hand ----

static GK_BY: [[AtomicU32; 3]; GH_SLOTS] = [const { [const { AtomicU32::new(0) }; 3] }; GH_SLOTS];

fn gk_count(held: bool) {
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    if hash == 0 {
        return;
    }
    for row in &GK_BY {
        let h = row[0].load(Ordering::Relaxed);
        if h == 0 {
            row[0].store(hash, Ordering::Relaxed);
        } else if h != hash {
            continue;
        }
        row[if held { 1 } else { 2 }].fetch_add(1, Ordering::Relaxed);
        return;
    }
}

fn gk_by_note() -> String {
    let mut t = String::new();
    for row in &GK_BY {
        let h = row[0].load(Ordering::Relaxed);
        if h != 0 {
            t.push_str(&format!(
                "; with {h:#010x} in the hand {} by the kept bone, {} left out",
                row[1].load(Ordering::Relaxed),
                row[2].load(Ordering::Relaxed)
            ));
        }
    }
    t
}

/// How long ago the player's last shot was seen by the pose call (us; `None`: none yet).
pub fn since_shot_us(now: u64) -> Option<u64> {
    let at = GH.with(|s| s.shot_us);
    (at != 0).then(|| now.saturating_sub(at))
}

// ---- agarre8: the holds learnt are kept in the mod's store ----

/// A hold read from the store for `hash` (turn, place in the hand's axes): taken as learnt,
/// unless this session has learnt that weapon's already.
pub fn gh_load(hash: u32, q: [f32; 4], t: [f32; 3]) -> bool {
    let Some(q) = unit_q(q) else { return false };
    if !(t.iter().all(|v| v.is_finite()) && Vec3::new(t[0], t[1], t[2]).length() < 0.3) {
        return false;
    }
    let (d, m, near) = gh_vs_game(q, Vec3::new(t[0], t[1], t[2]));
    if !near {
        viper::log!(
            "vr grip: the stored hold of {hash:#010x} is {:.1} deg {:.1} cm from the game's, not used (it is learnt again and stored over)",
            d,
            m * 100.0
        );
        return false;
    }
    GH.with(|s| {
        let Some(sl) = s.slot(hash) else { return false };
        if sl.n >= GH_LEARNT {
            return false;
        }
        let n = GH_SAVE_AT as f32;
        sl.n = GH_SAVE_AT;
        sl.q_sum = q.map(|v| v * n);
        sl.t_sum = t.map(|v| v * n);
        sl.saved_n = GH_SAVE_AT;
        true
    })
}

/// (0.9.207) Another body is played: the holds learnt of the last one are dropped.
pub fn gh_forget() {
    GH.with(|s| s.slots = [GhSlot::NEW; GH_SLOTS]);
}

/// A hold to keep in the store now (weapon, turn, place), if one has just got enough looks.
pub fn gh_to_save() -> Option<(u32, [f32; 4], [f32; 3])> {
    let body = crate::hands::ready()?;
    GH.with(|s| {
        let sl = s.slots.iter_mut().find(|sl| {
            sl.hash != 0
                && crate::hands::pistol(body, sl.hash).is_none()
                && ((sl.saved_n == 0 && sl.n >= GH_SAVE_AT)
                    || (sl.saved_n != 0
                        && sl.saved_n < GH_FULL
                        && (sl.n >= GH_FULL || sl.n >= 3 * sl.saved_n)))
        })?;
        let (q, t) = sl.mean()?;
        sl.saved_n = sl.n;
        Some((sl.hash, q, [t.x, t.y, t.z]))
    })
}

// ---- agarre10: a steady gun length, and what is going on when the drawn gun leaves the hand ----

/// The gun's length read in the hand (wrist to muzzle) for the weapon in the hand: a read more
/// than [`GUN_LEN_NEAR_M`] from the settled one counts only once it has lasted
/// [`GUN_LEN_WAIT_US`] (another gun's record came by for a frame: the muzzle jumped 12.5 cm).
#[derive(Clone, Copy)]
struct GunLen {
    hash: u32,
    len: f32,
    cand: f32,
    cand_us: u64,
}

const GUN_LEN_NEAR_M: f32 = 0.03;
const GUN_LEN_WAIT_US: u64 = 300_000;
static GUN_LEN: Seq<GunLen> = Seq::new(GunLen {
    hash: 0,
    len: 0.0,
    cand: 0.0,
    cand_us: 0,
});
static GUN_LEN_HELD: AtomicU32 = AtomicU32::new(0);
static GUN_LEN_MOVED: AtomicU32 = AtomicU32::new(0);

/// The next state and the length to use; the flag: the read was not taken.
fn gun_len_next(mut st: GunLen, hash: u32, len: f32, now: u64) -> (GunLen, f32, bool) {
    if st.hash != hash || !(st.len > 0.0) {
        return (
            GunLen {
                hash,
                len,
                cand: 0.0,
                cand_us: 0,
            },
            len,
            false,
        );
    }
    if (len - st.len).abs() <= GUN_LEN_NEAR_M {
        st.len = len;
        st.cand = 0.0;
        return (st, len, false);
    }
    if st.cand > 0.0 && (len - st.cand).abs() <= GUN_LEN_NEAR_M {
        if now.saturating_sub(st.cand_us) > GUN_LEN_WAIT_US {
            return (
                GunLen {
                    hash,
                    len,
                    cand: 0.0,
                    cand_us: 0,
                },
                len,
                false,
            );
        }
    } else {
        st.cand = len;
        st.cand_us = now;
    }
    (st, st.len, true)
}

fn gun_len(len: f32, now: u64) -> f32 {
    if !len.is_finite() {
        return len;
    }
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    let st = GUN_LEN.read().unwrap_or(GunLen {
        hash: 0,
        len: 0.0,
        cand: 0.0,
        cand_us: 0,
    });
    let (next, out, held) = gun_len_next(st, hash, len, now);
    if held {
        GUN_LEN_HELD.fetch_add(1, Ordering::Relaxed);
    } else if st.hash == hash && st.len > 0.0 && (next.len - st.len).abs() > GUN_LEN_NEAR_M {
        GUN_LEN_MOVED.fetch_add(1, Ordering::Relaxed);
    }
    GUN_LEN.write(next);
    out
}

/// For the log.
pub fn gun_len_note() -> String {
    format!(
        " | the gun's length in the hand: {} reads away from the settled one not taken, {} taken after 0.3 s",
        GUN_LEN_HELD.load(Ordering::Relaxed),
        GUN_LEN_MOVED.load(Ordering::Relaxed)
    )
}

/// A hand given by the controllers or not, as the player's pose calls see it: a line at each
/// change (the arm goes back to the game's while it is not given).
static LIVE_WAS: [AtomicU32; 2] = [AtomicU32::new(2), AtomicU32::new(2)];
static LIVE_AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static LIVE_LINES: AtomicU32 = AtomicU32::new(0);

fn live_seen(k: usize, live: bool, now: u64) {
    let k = k.min(1);
    let was = LIVE_WAS[k].swap(u32::from(live), Ordering::Relaxed);
    if was == u32::from(live) {
        return;
    }
    let at = LIVE_AT[k].swap(now, Ordering::Relaxed);
    if was == 2 || LIVE_LINES.fetch_add(1, Ordering::Relaxed) >= 60 {
        return;
    }
    let shot = since_shot_us(now).map_or(String::from("no shot yet"), |d| {
        format!("{:.0} ms after a shot", d as f32 / 1000.0)
    });
    viper::log!(
        "vr arms: the {} hand is {} by the controllers (after {:.0} ms {}), {}",
        if k == 0 { "left" } else { "right" },
        if live {
            "given again"
        } else {
            "NOT given any more: its arm goes back to the game's"
        },
        now.saturating_sub(at) as f32 / 1000.0,
        if live { "not given" } else { "given" },
        shot
    );
}

/// The hold written for the gun's bone, learnt or the rest pose's: a line at each change.
static HOLD_WAS: AtomicU32 = AtomicU32::new(2);
static HOLD_HASH: AtomicU32 = AtomicU32::new(0);
static HOLD_AT: AtomicU64 = AtomicU64::new(0);
static HOLD_LINES: AtomicU32 = AtomicU32::new(0);
static HOLD_FLIPS: AtomicU32 = AtomicU32::new(0);

fn hold_seen(learnt: bool, hash: u32, armed: bool, now: u64) {
    let was = HOLD_WAS.swap(u32::from(learnt), Ordering::Relaxed);
    let was_hash = HOLD_HASH.swap(hash, Ordering::Relaxed);
    if was == u32::from(learnt) && was_hash == hash {
        return;
    }
    let at = HOLD_AT.swap(now, Ordering::Relaxed);
    if was == 2 || was_hash != hash {
        return;
    }
    HOLD_FLIPS.fetch_add(1, Ordering::Relaxed);
    if HOLD_LINES.fetch_add(1, Ordering::Relaxed) >= 40 {
        return;
    }
    viper::log!(
        "vr grip: the hold written for {hash:#010x} changed to {} after {:.0} ms (armed {armed})",
        if learnt {
            "the learnt one"
        } else {
            "the REST POSE's"
        },
        now.saturating_sub(at) as f32 / 1000.0
    );
}

/// The drawn gun counts as away from the kept bone past this (it sits 3 to 8 cm from it).
const GE_OFF_M: f32 = 0.15;
const GE_OFF_DEG: f32 = 20.0;
static GE_OFF_LINES: AtomicU32 = AtomicU32::new(0);
static GE_OFF_N: AtomicU32 = AtomicU32::new(0);
static GE_OFF_US: AtomicU64 = AtomicU64::new(0);
/// The player's pose calls so far when the bone was last kept.
static KEPT_MINE: AtomicU32 = AtomicU32::new(0);

/// The held gun's entity is away from the bone kept in the hand (`p`: its place in the bone's
/// axes, `deg`: its x from the bone's): a line with the bone as the skeleton has it right now.
unsafe fn ge_off(
    now: u64,
    held: bool,
    p: Vec3,
    deg: f32,
    k: &GhKept,
    at: Vec3,
    pos: Vec3,
    ex: Vec3,
) {
    if !crate::reload::armed(now)
        || now.saturating_sub(GH_WEAPON_US.load(Ordering::Relaxed)) < GH_AFTER_DRAW_US
    {
        return;
    }
    GE_OFF_N.fetch_add(1, Ordering::Relaxed);
    if now.saturating_sub(GE_OFF_US.load(Ordering::Relaxed)) < 150_000 {
        return;
    }
    GE_OFF_US.store(now, Ordering::Relaxed);
    if GE_OFF_LINES.fetch_add(1, Ordering::Relaxed) >= 40 {
        return;
    }
    let skel = SKEL.load(Ordering::Acquire);
    let mut bone = String::from("the skeleton cannot be read");
    let table = ge_table(pos, ex);
    if let (true, Some(rig), Some(gr)) = (
        skel != 0,
        RIG.read().filter(|r| r.skel == skel),
        GRIP.read().filter(|g| g.skel == skel && g.ok[1] != 0),
    ) {
        let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
        let buf: usize = rd(skel + nm::SKEL_BUFFER);
        let b = usize::from(gr.bone[1]);
        if n == rig.bones
            && n <= MAX_BONES
            && (b as u32) < n
            && plausible(buf)
            && readable(buf, (2 * n as usize + 1) * nm::TRANSFORM_V_SIZE)
        {
            let x = rd_x(buf + (n as usize + 1 + b) * nm::TRANSFORM_V_SIZE);
            let h =
                rd_x(buf + (n as usize + 1 + usize::from(rig.arms[1].hand)) * nm::TRANSFORM_V_SIZE);
            bone = format!(
                "the gun's bone in the skeleton now {:.1} cm and {:.1} deg from as kept (the hand's bone {:.1} cm from it)",
                (x.t - Vec3::new(k.t[0], k.t[1], k.t[2])).length() * 100.0,
                turn_deg(x.q, k.q),
                (h.t - x.t).length() * 100.0
            );
        } else {
            bone = format!(
                "the skeleton has {n} bones now (the arms were found with {})",
                rig.bones
            );
        }
    }
    let shot = since_shot_us(now).map_or(String::from("no shot yet"), |d| {
        format!("{:.0} ms after a shot", d as f32 / 1000.0)
    });
    viper::log!(
        "vr grip off: {:#010x} the drawn gun at [{:.3}, {:.3}, {:.3}] in the kept bone's axes{}; {:.1} cm and {:.1} deg from the bone kept in the hand {:.0} ms ago ({}); {}; the player's pose calls since it was kept: {}; right arm over to this mod's {:.2}, given {}; {}",
        GH_WEAPON.load(Ordering::Relaxed),
        at.x,
        at.y,
        at.z,
        table,
        p.length() * 100.0,
        deg,
        now.saturating_sub(k.time_us) as f32 / 1000.0,
        if held { "still taken as the held gun" } else { "left out" },
        bone,
        MINE.load(Ordering::Relaxed).wrapping_sub(KEPT_MINE.load(Ordering::Relaxed)),
        ease(f32::from_bits(FADE_W[1].load(Ordering::Relaxed))),
        LIVE_WAS[1].load(Ordering::Relaxed),
        shot
    );
}

static GE_NATIVE_US: AtomicU64 = AtomicU64::new(0);
static GE_NATIVE_LINES: AtomicU32 = AtomicU32::new(0);

/// agarre12: the mod is not keeping the gun's bone (VR off...): the game's own hold, measured.
unsafe fn ge_native(now: u64, hash: u32, pos: Vec3, ex: Vec3) {
    if now.saturating_sub(GH_WEAPON_US.load(Ordering::Relaxed)) < GH_AFTER_DRAW_US
        || now.saturating_sub(GE_NATIVE_US.load(Ordering::Relaxed)) < 250_000
    {
        return;
    }
    let skel = SKEL.load(Ordering::Acquire);
    let (Some(rig), Some(gr)) = (
        RIG.read().filter(|r| skel != 0 && r.skel == skel),
        GRIP.read()
            .filter(|g| skel != 0 && g.skel == skel && g.ok[1] != 0),
    ) else {
        return;
    };
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    let b = usize::from(gr.bone[1]);
    if n != rig.bones
        || n > MAX_BONES
        || (b as u32) >= n
        || !plausible(buf)
        || !readable(buf, (2 * n as usize + 1) * nm::TRANSFORM_V_SIZE)
    {
        return;
    }
    GE_NATIVE_US.store(now, Ordering::Relaxed);
    if GE_NATIVE_LINES.fetch_add(1, Ordering::Relaxed) >= 60 {
        return;
    }
    let x = rd_x(buf + (n as usize + 1 + b) * nm::TRANSFORM_V_SIZE);
    let h = rd_x(buf + (n as usize + 1 + usize::from(rig.arms[1].hand)) * nm::TRANSFORM_V_SIZE);
    let p = rotate(conj(x.q), pos - x.t);
    let ht = rotate(conj(h.q), x.t - h.t);
    let hq = qmul(conj(h.q), x.q);
    let gx = rotate(x.q, Vec3::new(1.0, 0.0, 0.0));
    let shot = since_shot_us(now).map_or(String::from("no shot yet"), |d| {
        format!("{:.0} ms after a shot", d as f32 / 1000.0)
    });
    viper::log!(
        "vr grip native: {hash:#010x} the mod not holding: the drawn gun at [{:.3}, {:.3}, {:.3}] in the gun bone's axes, its x {:.1} deg from the bone's; the bone in the game's hand at [{:.3}, {:.3}, {:.3}] turned [{:.3}, {:.3}, {:.3}, {:.3}]; the bone's x among the ped's bones [{:.2}, {:.2}, {:.2}]{}; {}",
        p.x, p.y, p.z,
        ge_deg(gx, ex),
        ht.x, ht.y, ht.z,
        hq[0], hq[1], hq[2], hq[3],
        gx.x, gx.y, gx.z,
        ge_table(pos, ex),
        shot
    );
}

static GP_US: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static GP_LINES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// agarre12b: with a weapon in the right hand, the gun's bone against the hand and the forearm as
/// the skeleton has them now (`mine`: after this mod posed the arm; else the game's own pose).
unsafe fn gp_seen(skel: usize, rig: &Rig, n: u32, buf: usize, mine: bool) {
    let now = viper_rt::sys::now_us();
    let hash = GH_WEAPON.load(Ordering::Relaxed);
    let i = usize::from(mine);
    if hash == 0
        || !crate::reload::armed(now)
        || now.saturating_sub(GH_WEAPON_US.load(Ordering::Relaxed)) < GH_AFTER_DRAW_US
        || now.saturating_sub(GP_US[i].load(Ordering::Relaxed)) < 250_000
    {
        return;
    }
    let Some(gr) = GRIP.read().filter(|g| g.skel == skel && g.ok[1] != 0) else {
        return;
    };
    let arm = &rig.arms[1];
    let b = gr.bone[1];
    if arm.ok == 0 || [b, arm.hand, arm.fore].iter().any(|x| u32::from(*x) >= n) {
        return;
    }
    GP_US[i].store(now, Ordering::Relaxed);
    if GP_LINES[i].fetch_add(1, Ordering::Relaxed) >= 160 {
        return;
    }
    let object = |j: u16| buf + (n as usize + 1 + j as usize) * nm::TRANSFORM_V_SIZE;
    let (h, x, fo) = (
        rd_x(object(arm.hand)),
        rd_x(object(b)),
        rd_x(object(arm.fore)),
    );
    let ht = rotate(conj(h.q), x.t - h.t);
    let hq = qmul(conj(h.q), x.q);
    let gx = rotate(x.q, Vec3::new(1.0, 0.0, 0.0));
    let along = h.t - fo.t;
    let fore_deg = if along.length() > 0.01 {
        ge_deg(gx, along * (1.0 / along.length()))
    } else {
        f32::NAN
    };
    let rest_deg = turn_deg(hq, gr.q[1]);
    let rest_cm = (ht - Vec3::new(gr.t[1][0], gr.t[1][1], gr.t[1][2])).length() * 100.0;
    let aim = gx.y > 0.6 && gx.x.abs() < 0.5;
    let shot = since_shot_us(now).map_or(String::from("no shot yet"), |d| {
        format!("{:.0} ms after a shot", d as f32 / 1000.0)
    });
    viper::log!(
        "vr grip pose ({}): {hash:#010x} the gun's bone in the hand at [{:.3}, {:.3}, {:.3}] turned [{:.3}, {:.3}, {:.3}, {:.3}] ({:.1} deg, {:.1} cm from the rest pose's); the gun points [{:.2}, {:.2}, {:.2}] in the body ({}), {:.1} deg from the forearm; the hand at [{:.2}, {:.2}, {:.2}]; {}",
        if mine { "mine" } else { "game" },
        ht.x, ht.y, ht.z,
        hq[0], hq[1], hq[2], hq[3],
        rest_deg, rest_cm,
        gx.x, gx.y, gx.z,
        if aim { "ahead" } else { "not ahead" },
        fore_deg,
        h.t.x, h.t.y, h.t.z,
        shot
    );
}

/// agarre12: the skeleton's bones nearest the drawn gun (`pos`, its x `ex`, among the ped's
/// bones): index, how far its origin is, how far its x is from the gun's.
unsafe fn ge_table(pos: Vec3, ex: Vec3) -> String {
    let skel = SKEL.load(Ordering::Acquire);
    let Some(rig) = RIG.read().filter(|r| skel != 0 && r.skel == skel) else {
        return String::new();
    };
    let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES);
    let buf: usize = rd(skel + nm::SKEL_BUFFER);
    if n != rig.bones
        || n > MAX_BONES
        || !plausible(buf)
        || !readable(buf, (2 * n as usize + 1) * nm::TRANSFORM_V_SIZE)
    {
        return String::new();
    }
    // The eight nearest, nearest first.
    let mut best = [(f32::MAX, 0u32, 0.0f32); 8];
    for b in 0..n {
        let x = rd_x(buf + (n as usize + 1 + b as usize) * nm::TRANSFORM_V_SIZE);
        let d = (x.t - pos).length();
        if !d.is_finite() || d > 0.30 {
            continue;
        }
        let deg = ge_deg(rotate(x.q, Vec3::new(1.0, 0.0, 0.0)), ex);
        let mut e = (d, b, deg);
        for s in best.iter_mut() {
            if e.0 < s.0 {
                core::mem::swap(&mut e, s);
            }
        }
    }
    let mut t = format!(
        " (bones by it, index cm deg; hands {} {}:",
        rig.arms[0].hand, rig.arms[1].hand
    );
    for (d, b, deg) in best.iter().filter(|e| e.0 < f32::MAX) {
        t.push_str(&format!(" {b} {:.1} {:.0},", d * 100.0, deg));
    }
    t.push(')');
    t
}

/// For the log.
pub fn ge_off_note() -> String {
    format!(
        " | the held gun drawn away from the kept bone (over 15 cm or 20 deg, or 3 cm or 5 deg from where it sat): {} looks; the hold written changed between learnt and the rest pose's {} times with the same weapon",
        GE_OFF_N.load(Ordering::Relaxed),
        HOLD_FLIPS.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod agarre10_tests {
    use super::*;

    #[test]
    fn the_shoulder_goes_only_as_far_as_the_hand_needs() {
        let s = Vec3::new(0.1, 0.0, 0.0);
        // Within reach: stays.
        assert!(slide_wanted(s, Vec3::new(0.1, 0.45, 0.0), 0.54).length() < 1e-6);
        // Past the arm: ahead, and then the hand is within the arm.
        let goal = Vec3::new(0.1, 0.66, -0.1);
        let v = slide_wanted(s, goal, 0.54);
        assert!(v.y > 0.1 && (goal - (s + v)).length() < 0.54);
        // Crouched: to its upright place from the head, whatever the hand does.
        let head = Vec3::new(0.0, 0.1, 0.0);
        let v = slide_crouched(
            1,
            head,
            Vec3::new(0.10, -0.08, -0.05),
            Vec3::new(0.1, 0.4, -0.2),
            0.54,
        );
        assert!((Vec3::new(0.10, -0.08, -0.05) + v - (head + shoulder_upright(1))).length() < 1e-5);
        // Never past the most, nor in a jump.
        assert!(slide_wanted(s, Vec3::new(0.1, 1.5, 0.0), 0.54).length() < SLIDE_MAX_M + 1e-4);
        // Stooping, a hand on the floor is reached from 0.9 m above it.
        let (s, floor) = (Vec3::new(0.2, 0.0, 0.0), Vec3::new(0.2, 0.3, -0.9));
        let v = slide_upto(s, floor, 0.54, STOOP_SLIDE_M);
        assert!((floor - s - v).length() < 0.54 && v.length() < STOOP_SLIDE_M);
        assert!((slide_towards(s, s + v, 0.01) - s).length() < 0.011);
        assert_eq!(
            slide_wanted(s, Vec3::new(f32::NAN, 0.0, 0.0), 0.54).length(),
            0.0
        );
    }

    #[test]
    fn a_stray_length_is_not_taken() {
        let st = GunLen {
            hash: 0,
            len: 0.0,
            cand: 0.0,
            cand_us: 0,
        };
        let (st, l, held) = gun_len_next(st, 7, 0.262, 1_000);
        assert!(l == 0.262 && !held);
        // One read 12.5 cm longer, then back.
        let (st, l, held) = gun_len_next(st, 7, 0.387, 60_000);
        assert!(l == 0.262 && held);
        let (st, l, held) = gun_len_next(st, 7, 0.267, 120_000);
        assert!(l == 0.267 && !held);
        // A lasting change is taken after 0.3 s.
        let (st, l, _) = gun_len_next(st, 7, 0.40, 200_000);
        assert!(l == 0.267);
        let (st, l, _) = gun_len_next(st, 7, 0.41, 400_000);
        assert!(l == 0.267);
        let (st, l, held) = gun_len_next(st, 7, 0.41, 520_000);
        assert!(l == 0.41 && !held);
        // Another weapon: at once.
        let (_, l, held) = gun_len_next(st, 9, 0.80, 530_000);
        assert!(l == 0.80 && !held);
    }
}

// ---- agarre11: the fingers on a gun are learnt at the same looks as its hold ----

static GH_GOOD_HASH: AtomicU32 = AtomicU32::new(0);
static GH_GOOD_US: AtomicU64 = AtomicU64::new(0);

/// The weapon now in the player's right hand (0: none).
pub fn gh_weapon() -> u32 {
    GH_WEAPON.load(Ordering::Relaxed)
}

/// The weapon whose hold the game showed at this very pose call (`now`): aiming, steady, not in
/// a shot's kick, near its mean.
pub fn gh_good_look(now: u64) -> Option<u32> {
    let at = GH_GOOD_US.load(Ordering::Relaxed);
    (at != 0 && now.saturating_sub(at) < 2_000 && at <= now)
        .then(|| GH_GOOD_HASH.load(Ordering::Relaxed))
}

// ---- carry.rs's probe (holsters thread): what hangs near the hands --------------------------

/// For the log (Ctrl+Alt+O, carry.rs): the player's bones whose object place is within 0.25 m of
/// either hand and that are not the arm's own bones below the hand, with their parent, their
/// sub-skeleton, their id (where the data has one) and how far from each hand; also each
/// sub-skeleton's size. Read from the buffer as the last pose left it (only read).
pub fn near_hands_note() -> Option<String> {
    let rig = RIG.read()?;
    let skel = rig.skel;
    if skel == 0 || !readable(skel, 0x200) {
        return None;
    }
    // SAFETY: only reads, through `readable`/`plausible` checks, of the player's skeleton.
    unsafe {
        let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize;
        let total = rd::<u32>(skel + nm::SKEL_TOTAL_BONES) as usize;
        let primary = rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize;
        let buf: usize = rd(skel + nm::SKEL_BUFFER);
        if n == 0 || n > MAX_BONES as usize || n != rig.bones as usize || !plausible(buf) {
            return Some(format!(
                "near the hands: skeleton busy (bones {n} of {total}, rig {})",
                rig.bones
            ));
        }
        let object = |i: usize| buf + (n + 1 + i) * nm::TRANSFORM_V_SIZE;
        let (locals_parents, subs) = (rest_locals(skel, n), {
            let count = (rd::<u32>(skel + nm::SKEL_NUM_SUB_SKELS) as usize).min(MAX_SUBS + 1);
            let mut v: Vec<(usize, usize)> = Vec::new(); // (first bone, bones) per sub-skeleton
            let mut first = 0usize;
            for k in 0..count {
                let data: usize = rd(skel + nm::SKEL_DATA_ARRAY + 8 * k);
                if !plausible(data) || !readable(data, nm::SKEL_DATA_NUM_BONES + 2) {
                    break;
                }
                let bones = usize::from(rd::<u16>(data + nm::SKEL_DATA_NUM_BONES));
                v.push((first, bones));
                first += bones;
            }
            v
        });
        let parents = locals_parents.as_ref().map(|(_, p)| p.clone());
        let sub_of = |b: usize| subs.iter().position(|(f, c)| b >= *f && b < f + c);
        let id_of = |b: usize| -> Option<u32> {
            let k = sub_of(b)?;
            let data: usize = rd(skel + nm::SKEL_DATA_ARRAY + 8 * k);
            let bones: usize = rd(data + nm::SKEL_DATA_BONES);
            let at = bones + (b - subs[k].0) * nm::BONE_DATA_STRIDE + nm::BONE_DATA_ID_OFF;
            (plausible(bones) && readable(at, 4)).then(|| rd::<u32>(at))
        };
        let hands = rig
            .arms
            .map(|a| (a.ok != 0).then(|| rd_x(object(usize::from(a.hand))).t));
        let own = |b: usize| {
            rig.arms.iter().any(|a| {
                usize::from(a.hand) == b
                    || a.below_hand[..usize::from(a.n_hand).min(MAX_DESC)]
                        .iter()
                        .any(|x| usize::from(*x) == b)
            })
        };
        let mut out = format!(
            "near the hands: bones {n} of {total} (primary {primary}); sub-skeletons {}:",
            subs.len()
        );
        for (k, (f, c)) in subs.iter().enumerate() {
            out += &format!(" {k}={f}+{c}");
        }
        let mut found = 0;
        for b in 0..n {
            if own(b) {
                continue;
            }
            let x = rd_x(object(b));
            let d = hands.map(|h| h.map(|h| (x.t - h).length()));
            if !d.iter().any(|v| v.is_some_and(|v| v < 0.25)) {
                continue;
            }
            found += 1;
            if found > 40 {
                out += " | ...";
                break;
            }
            let p = parents
                .as_ref()
                .and_then(|p| p.get(b).copied())
                .unwrap_or(-9);
            let xa = rotate(x.q, Vec3::new(1.0, 0.0, 0.0));
            out += &format!(
                " | {b}<{p} sub {} id {} L {} R {} x [{:.2} {:.2} {:.2}]",
                sub_of(b).map_or(-1, |k| k as i32),
                id_of(b).map_or(String::from("-"), |v| format!("{v:#x}")),
                d[0].map_or(String::from("-"), |v| format!("{v:.2}")),
                d[1].map_or(String::from("-"), |v| format!("{v:.2}")),
                xa.x,
                xa.y,
                xa.z
            );
        }
        if found == 0 {
            out += " | none";
        }
        Some(out)
    }
}

// ---- offhand.rs: where the back and a gun's matrix are --------------------------------------

/// Whose skeleton the next one is of; a bone low on the spine (`u32::MAX`: none).
static LOW_SKEL: AtomicUsize = AtomicUsize::new(0);
static LOW_SPINE: AtomicU32 = AtomicU32::new(u32::MAX);

/// Two bones down the spine from the one the collarbones are on, found once for each skeleton.
unsafe fn low_spine(skel: usize, arm: &Arm) -> u32 {
    if LOW_SKEL.swap(skel, Ordering::Relaxed) != skel {
        let n = rd::<u32>(skel + nm::SKEL_ACTIVE_BONES) as usize;
        let low = rest_locals(skel, n).and_then(|(_, parents)| {
            let up = |b: usize| parents.get(b).and_then(|p| usize::try_from(*p).ok());
            up(usize::from(arm.upper_parent)).and_then(up).and_then(up)
        });
        LOW_SPINE.store(low.map_or(u32::MAX, |b| b as u32), Ordering::Relaxed);
    }
    LOW_SPINE.load(Ordering::Relaxed)
}

/// The turn and place, in the player's axes as they are now, of a thing drawn with that matrix:
/// rows of four laid out as an entity's own ([`ped_axes`]).
pub fn matrix_on_ped(m: &[[f32; 4]; 4]) -> Option<([f32; 4], Vec3)> {
    let row = |i: usize| Vec3::new(m[i][0], m[i][1], m[i][2]);
    let er = [row(0), row(1), row(2)];
    let cells = m[3][3].to_bits();
    let ep = row(3)
        + Vec3::new(
            32.0 * f32::from(cells as i16),
            32.0 * f32::from((cells >> 16) as i16),
            0.0,
        );
    if !axes_ok(&er, ep) {
        return None;
    }
    let ped = PLAYER.load(Ordering::Relaxed);
    // SAFETY: only read, and only where the memory can be.
    let (rows, place) = unsafe {
        if !plausible(ped) || !readable(ped, 0x200) {
            return None;
        }
        ped_axes(ped)?
    };
    let on = |v: Vec3| Vec3::new(v.dot(rows[0]), v.dot(rows[1]), v.dot(rows[2]));
    Some((
        quat_of(&[on(er[0]), on(er[1]), on(er[2])]),
        to_body(&rows, place, ep),
    ))
}
