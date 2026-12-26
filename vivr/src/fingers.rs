//! The fingers follow the Touch controllers (as in VRIK): the index finger the trigger, the other
//! three the grip, the thumb the buttons it touches or presses (0.9.59).
//!
//! The host (viper_vr_host with the "dedos" patch) publishes per hand in VRH1 the trigger
//! (hand+28, f32), the grip (hand+32, f32) and the buttons' bits (hand+36, u32: pressed and
//! touched, valid with the flags' bit 17); lib.rs reads them and hands them here
//! ([`set_input`]). When the arms are found ([`learn`], from `pose::prepare`), each finger's
//! chain of bones is taken from the skeleton (root at the wrist, then the bone with the most below
//! it), with its bones' rest turns (the skeleton's bind pose: an open hand). Then at every pose
//! call for the player, after the arm and the hand are placed ([`pose_hand`], from the end of the
//! arm loop of `pose::pose_arms`), each finger is built from the open hand, each joint turned
//! towards the palm by how much the controller says, and mixed with the game's own fingers by a
//! weight that eases in and out (with the arm's own easing on top).
//!
//! With a weapon in the right hand the game's grip around it is kept for the thumb and the three
//! fingers below the index; the index rests straight along the gun until the trigger is touched,
//! and on the trigger it is the game's (on the gun's trigger).
//!
//! Which side is the palm: the game's fingers always bend towards it a little, so it is learnt
//! from them (votes over the first calls); until then the hand's mirror tells (`finger_flip`
//! turns it over by hand).

use alloc::format;
use alloc::string::String;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::native_mesh as nm;
use viper_rt::math::Vec3;

use crate::head::{qmul, rotate};

/// A hand's buttons in VRH1 (hand+36; host "dedos"): pressed A or X, B or Y, the stick, the
/// menu (left); touched A or X, B or Y, the stick, the trigger, the thumb rest.
pub const BTN_FACE1: u32 = 1;
pub const BTN_FACE2: u32 = 1 << 1;
pub const BTN_STICK: u32 = 1 << 2;
pub const BTN_MENU: u32 = 1 << 3;
pub const TOUCH_FACE1: u32 = 1 << 8;
pub const TOUCH_FACE2: u32 = 1 << 9;
pub const TOUCH_STICK: u32 = 1 << 10;
pub const TOUCH_TRIGGER: u32 = 1 << 11;
pub const TOUCH_REST: u32 = 1 << 12;
const PRESSED_BY_THUMB: u32 = BTN_FACE1 | BTN_FACE2 | BTN_STICK | BTN_MENU;
const TOUCHED_BY_THUMB: u32 = TOUCH_FACE1 | TOUCH_FACE2 | TOUCH_STICK | TOUCH_REST;

/// The skeleton data's bone entries: rest turn (quaternion) then place, 0x50 bytes each.
const BONE_DATA_SIZE: usize = 0x50;
const MAX_BONES: usize = 2048;
const FINGERS: usize = 5;
const JOINTS: usize = 4;
/// Bones that hang from the fingers' bones without being on the chains (follow them).
const MAX_EXTRA: usize = 32;
/// Controller values older than this are not used (the fingers go back to the game's).
const STALE_US: u64 = 300_000;
/// How fast the fingers follow (time constant): a touch is on or off, the finger moves.
const FOLLOW_S: f32 = 0.05;
/// How fast the fingers go over to the controller's or back to the game's.
const WEIGHT_S: f32 = 0.12;
/// A trigger or grip pulled less than this is not pulled.
const PULLED: f32 = 0.02;
/// Votes needed before the palm's side is taken from the game's fingers.
const VOTES: u32 = 30;

/// How far each joint bends with the finger closed (degrees), from the root at the wrist: the
/// four fingers (the root is the bone in the palm, which hardly bends), and the thumb.
const FINGER_DEG: [f32; JOINTS] = [4.0, 80.0, 95.0, 65.0];
const THUMB_DEG: [f32; JOINTS] = [18.0, 30.0, 50.0, 0.0];
/// How much of the skeleton's rest spread between the four fingers is kept: the rest pose has
/// them fanned wide apart (Axel in the headset, 0.9.60: "muy abiertos entre sí"); a hand at ease
/// keeps them nearly side by side.
const SPREAD_KEEP: f32 = 0.15;

/// Plain data shared with the detour: one writer at a time, readers retry.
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

    /// `T` must be valid for any bits (numbers only).
    fn read(&self) -> Option<T> {
        for _ in 0..8 {
            let s = self.seq.load(Ordering::Acquire);
            if s & 1 == 1 {
                core::hint::spin_loop();
                continue;
            }
            // SAFETY: a copy; thrown away if a write happened meanwhile.
            let v = unsafe { core::ptr::read_volatile(self.value.get()) };
            if self.seq.load(Ordering::Acquire) == s {
                return Some(v);
            }
        }
        None
    }
}

/// One hand's fingers in the player's skeleton.
#[derive(Clone, Copy)]
struct Hand {
    skel: usize,
    hand: u16,
    /// Bones in the chains of `n` fingers (`len` each), and the thumb (`FINGERS`: none).
    n: usize,
    chain: [[u16; JOINTS]; FINGERS],
    len: [u8; FINGERS],
    thumb: usize,
    /// The rest turns of the chains' bones (below their parents).
    rest: [[[f32; 4]; JOINTS]; FINGERS],
    /// (0.9.169) The same bones' rest places below their parents, and those of `extra`.
    place: [[[f32; 3]; JOINTS]; FINGERS],
    extra_place: [[f32; 3]; MAX_EXTRA],
    /// Other bones below the chains, parents before children, and their parents.
    n_extra: usize,
    extra: [u16; MAX_EXTRA],
    extra_parent: [u16; MAX_EXTRA],
}

impl Hand {
    const NONE: Hand = Hand {
        skel: 0,
        hand: 0,
        n: 0,
        chain: [[0; JOINTS]; FINGERS],
        len: [0; FINGERS],
        thumb: FINGERS,
        rest: [[[0.0, 0.0, 0.0, 1.0]; JOINTS]; FINGERS],
        place: [[[f32::NAN; 3]; JOINTS]; FINGERS],
        extra_place: [[f32::NAN; 3]; MAX_EXTRA],
        n_extra: 0,
        extra: [0; MAX_EXTRA],
        extra_parent: [0; MAX_EXTRA],
    };
}

static HANDS: [Seq<Hand>; 2] = [Seq::new(Hand::NONE), Seq::new(Hand::NONE)];

// The controllers, from the hook calls ([`set_input`]).
static ON: AtomicU32 = AtomicU32::new(1);
/// `gun_fingers`: the left hand's own fingers on each gun (arsenal.rs), and the angles they are at
/// now (degrees, f32 bits), to go from one pose to another without a jump.
static GUN_POSES: AtomicU32 = AtomicU32::new(1);
static ANGLES: [[AtomicU32; 4]; FINGERS] = [const { [const { AtomicU32::new(0) }; 4] }; FINGERS];
static ANGLES_US: AtomicU64 = AtomicU64::new(0);
/// How much of that pose the hand has now (f32 bits; eased).
static ANGLES_W: AtomicU32 = AtomicU32::new(0);
static FLIP: AtomicU32 = AtomicU32::new(0);
static ARMED: AtomicU32 = AtomicU32::new(0);
/// (0.9.150) Empty hands on foot with `fists`: the triggers close the hands into fists.
static FISTS: AtomicU32 = AtomicU32::new(0);
static IN_US: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static IN_TRIGGER: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static IN_GRIP: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// The buttons' bits, with bit 31 set when the host sends them.
static IN_BITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
const BITS_OK: u32 = 1 << 31;
/// When each hand last held a weapon's barrel (twohand.rs, [`set_support`]), and how much.
static SUPPORT_US: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SUPPORT_W: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// A support hand not told again for this long lets go.
const SUPPORT_US_MAX: u64 = 150_000;

// What the fingers are doing now (one detour at a time per skeleton): curl and weight per finger.
static CURL: [[AtomicU32; FINGERS]; 2] = [const { [const { AtomicU32::new(0) }; FINGERS] }; 2];
static WEIGHT: [[AtomicU32; FINGERS]; 2] = [const { [const { AtomicU32::new(0) }; FINGERS] }; 2];
static LAST_US: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// The palm's side, learnt from the game's fingers: votes for the hand's own +n and -n
/// (n = fingers x thumb's side).
static VOTE_POS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static VOTE_NEG: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// The side in use: +1 or -1 times n, 0 not decided (the mirror's guess is used).
static PALM: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];

// Counts, for the log.
static POSED: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static GAME_KEPT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static NO_AXES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static NO_INPUT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static WITH_BITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// The two-hand hold as the fingers saw it: calls with some, the most, calls with the gun in the
/// right hand and none (for the grip check).
static SUPPORT_SEEN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SUPPORT_MOST: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SUPPORT_NONE_ARMED: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static MOST_CURL: [[AtomicU32; FINGERS]; 2] = [const { [const { AtomicU32::new(0) }; FINGERS] }; 2];

pub fn set_gun_poses(on: bool) {
    GUN_POSES.store(u32::from(on), Ordering::Relaxed);
}

pub fn gun_poses() -> bool {
    GUN_POSES.load(Ordering::Relaxed) != 0
}

pub fn set_on(on: bool) {
    ON.store(u32::from(on), Ordering::Relaxed);
}

/// (0.9.150) Whether the triggers close the hands into fists now (empty hands on foot, `fists`).
pub fn set_fists(on: bool) {
    FISTS.store(u32::from(on), Ordering::Relaxed);
}

/// Fists are on: the triggers close the hands, they fire nothing.
pub fn fists_wanted() -> bool {
    FISTS.load(Ordering::Relaxed) != 0
}

/// How far a trigger closes the hand into a fist (0 to 1): a light touch does nothing.
pub fn fist_level(trigger: f32) -> f32 {
    const FROM: f32 = 0.08;
    if !trigger.is_finite() || trigger <= FROM {
        0.0
    } else {
        ((trigger - FROM) / (1.0 - FROM)).clamp(0.0, 1.0)
    }
}

/// The fist: the four fingers closed tight, the thumb folded over them (not across the palm).
pub fn fist_want() -> Want {
    Want {
        curl: [0.6, 1.0, 1.0, 1.0, 1.0],
        weight: [1.0; FINGERS],
    }
}

pub fn set_flip(flip: bool) {
    FLIP.store(u32::from(flip), Ordering::Relaxed);
}

/// The controllers' trigger, grip and buttons (per hand, left then right: `None` when the host
/// does not send them), from a hook call. `bits`: `None` from an older host (no buttons).
pub fn set_input(now_us: u64, hands: [Option<(f32, f32, Option<u32>)>; 2], armed: bool) {
    ARMED.store(u32::from(armed), Ordering::Relaxed);
    for (k, h) in hands.iter().enumerate() {
        let Some((trigger, grip, bits)) = *h else {
            continue;
        };
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        IN_TRIGGER[k].store(clean(trigger).to_bits(), Ordering::Relaxed);
        IN_GRIP[k].store(clean(grip).to_bits(), Ordering::Relaxed);
        IN_BITS[k].store(
            bits.map_or(0, |b| (b & !BITS_OK) | BITS_OK),
            Ordering::Relaxed,
        );
        IN_US[k].store(now_us, Ordering::Release);
    }
}

/// How much hand `k` holds a weapon's barrel now (0 to 1, the two-hand hold, twohand.rs): its
/// fingers close round it by that much whatever the controller's grip says, until it is not told
/// so for a while.
pub fn set_support(k: usize, now_us: u64, hold: f32) {
    if k < 2 {
        let hold = if hold.is_finite() {
            hold.clamp(0.0, 1.0)
        } else {
            0.0
        };
        SUPPORT_W[k].store(hold.to_bits(), Ordering::Relaxed);
        SUPPORT_US[k].store(now_us.max(1), Ordering::Relaxed);
    }
}

/// `a` towards `b` by `f`.
pub fn blend(a: Want, b: Want, f: f32) -> Want {
    let f = if f.is_finite() {
        f.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Want {
        curl: [0, 1, 2, 3, 4].map(|i| a.curl[i] + (b.curl[i] - a.curl[i]) * f),
        weight: [0, 1, 2, 3, 4].map(|i| a.weight[i] + (b.weight[i] - a.weight[i]) * f),
    }
}

/// The fingers round a barrel: closed about 70 degrees at the knuckles, the thumb over it.
pub fn support_want() -> Want {
    Want {
        curl: [0.55, 0.8, 0.85, 0.85, 0.85],
        weight: [1.0; FINGERS],
    }
}

/// What the controller asks of one hand's fingers: how closed (0 open, 1 closed) and how much
/// of it is used against the game's fingers (0 to 1), per finger in the skeleton's order of
/// `fingers` (thumb at `thumb`; the others from the index outwards by `order`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub curl: [f32; FINGERS],
    pub weight: [f32; FINGERS],
}

/// The controller's values to the five fingers: [thumb, index, middle, ring, little].
/// `bits`: the buttons (`None` from a host that does not send them). `gun`: a weapon in this
/// hand (its grip is the game's).
pub fn want_of(trigger: f32, grip: f32, bits: Option<u32>, gun: bool) -> Want {
    let pulled = trigger > PULLED;
    let on_trigger = bits.map_or(pulled, |b| b & TOUCH_TRIGGER != 0 || pulled);
    let index = match bits {
        Some(_) if pulled => 0.45 + 0.55 * trigger,
        Some(_) if on_trigger => 0.35,
        Some(_) => 0.04,
        None => 0.15 + 0.85 * trigger,
    };
    let thumb = match bits {
        Some(b) if b & PRESSED_BY_THUMB != 0 => 0.9,
        Some(b) if b & TOUCHED_BY_THUMB != 0 => 0.65,
        Some(_) => 0.12,
        None => 0.5,
    };
    let g = if grip.is_finite() {
        grip.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut want = Want {
        curl: [
            thumb,
            index,
            0.22 + 0.78 * g,
            0.26 + 0.74 * g,
            0.30 + 0.70 * g,
        ],
        weight: [1.0; FINGERS],
    };
    if gun {
        // The game's grip around the gun; the index straight along it off the trigger, and the
        // game's on the trigger.
        want.weight = [0.0, if on_trigger { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0];
        want.curl[1] = 0.04;
    }
    want
}

/// The test's fingers (simulated hands): over 6 s the index pulls the trigger, the grip closes
/// and opens, the thumb touches and presses.
pub fn sim_input(now_us: u64, k: usize) -> (f32, f32, Option<u32>) {
    let phase = ((now_us + k as u64 * 1_500_000) % 6_000_000) as f32 / 6_000_000.0;
    let tri = |p: f32| 1.0 - libm::fabsf(2.0 * p - 1.0);
    let trigger = (tri(phase) * 1.4 - 0.2).clamp(0.0, 1.0);
    let shifted = if phase < 0.5 {
        phase + 0.5
    } else {
        phase - 0.5
    };
    let grip = (tri(shifted) * 1.4 - 0.2).clamp(0.0, 1.0);
    let mut bits = 0;
    if phase < 0.7 {
        bits |= TOUCH_TRIGGER;
    }
    if (0.25..0.6).contains(&phase) {
        bits |= TOUCH_FACE1;
    }
    if (0.4..0.5).contains(&phase) {
        bits |= BTN_FACE1;
    }
    (trigger, grip, Some(bits))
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

fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// The turn of `deg` degrees around the unit axis `a`.
pub fn axis_turn(a: Vec3, deg: f32) -> [f32; 4] {
    let h = deg.to_radians() * 0.5;
    let (s, c) = (libm::sinf(h), libm::cosf(h));
    [a.x * s, a.y * s, a.z * s, c]
}

/// From `a` to `b` by `f` (0 to 1), the short way, of length one.
pub fn mix(a: [f32; 4], b: [f32; 4], f: f32) -> [f32; 4] {
    let f = if f.is_finite() {
        f.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let d: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let b = if d < 0.0 { b.map(|v| -v) } else { b };
    let r = [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * f);
    let n = libm::sqrtf(r.iter().map(|v| v * v).sum::<f32>());
    if n.is_finite() && n > 1.0e-6 {
        r.map(|v| v / n)
    } else {
        a
    }
}

/// The shortest turn that takes the unit direction `a` to the unit direction `b`.
pub fn arc(a: Vec3, b: Vec3) -> [f32; 4] {
    let c = cross(a, b);
    let w = 1.0 + a.dot(b);
    if w < 1.0e-5 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let n = libm::sqrtf(c.x * c.x + c.y * c.y + c.z * c.z + w * w);
    [c.x / n, c.y / n, c.z / n, w / n]
}

/// The turn that takes a finger pointing along `d` (unit) closer to the hand's own fingers'
/// way: its part across the hand (along `side`, unit) is kept by `keep` (0 to 1).
pub fn unspread(d: Vec3, side: Vec3, keep: f32) -> [f32; 4] {
    let across = d.dot(side);
    match unit(d - side * (across * (1.0 - keep))) {
        Some(to) => arc(d, to),
        None => [0.0, 0.0, 0.0, 1.0],
    }
}

/// The axis a finger bends around to close towards `palm` (unit), when it points along `along`.
pub fn bend_axis(along: Vec3, palm: Vec3) -> Option<Vec3> {
    unit(cross(along, palm))
}

/// Which way the palm faces, in the hand's own +n (n = fingers x thumb's side) or -n: from the
/// hand's mirror (left: +n, right: -n; a right hand with fingers ahead and the thumb up shows its
/// palm to the left), unless the game's fingers have told it, or `flip`.
fn palm_sign(k: usize) -> f32 {
    let learnt = PALM[k].load(Ordering::Relaxed);
    let s = if learnt != 0 {
        learnt as f32
    } else if k == 0 {
        1.0
    } else {
        -1.0
    };
    if FLIP.load(Ordering::Relaxed) != 0 {
        -s
    } else {
        s
    }
}

#[derive(Clone, Copy)]
struct X {
    q: [f32; 4],
    t: Vec3,
}

unsafe fn rd_x(at: usize) -> X {
    X {
        q: [
            rd::<f32>(at),
            rd::<f32>(at + 4),
            rd::<f32>(at + 8),
            rd::<f32>(at + 12),
        ],
        t: Vec3::new(rd::<f32>(at + 16), rd::<f32>(at + 20), rd::<f32>(at + 24)),
    }
}

unsafe fn wr_x(at: usize, q: [f32; 4], t: Option<Vec3>) {
    for (k, v) in q.iter().enumerate() {
        core::ptr::write_volatile((at + 4 * k) as *mut f32, *v);
    }
    if let Some(t) = t {
        for (k, v) in [t.x, t.y, t.z].iter().enumerate() {
            core::ptr::write_volatile((at + 16 + 4 * k) as *mut f32, *v);
        }
    }
}

/// Learns hand `k`'s fingers (from `pose::prepare`, when the arms are found): `hand` the hand
/// bone (`None`: that arm was not found), `roots` its fingers' first bones, `thumb` which of
/// them is the thumb if the skeleton told. Says what it found, for the log.
///
/// # Safety
/// `skel` is the player's skeleton, read now.
pub unsafe fn learn(
    skel: usize,
    k: usize,
    hand: Option<u16>,
    roots: &[u16],
    thumb: Option<usize>,
) -> String {
    let side = if k == 0 { "left" } else { "right" };
    let mut h = Hand::NONE;
    HANDS[k].write(Hand::NONE);
    let Some(hand) = hand else {
        return format!("{side}: no hand");
    };
    let data: usize = rd(skel + nm::SKEL_DATA_ARRAY);
    if !plausible(data) {
        return format!("{side}: no skeleton data");
    }
    let parents: usize = rd(data + nm::SKEL_DATA_PARENTS);
    let bones_at: usize = rd(data + nm::SKEL_DATA_BONES);
    let primary = (rd::<u32>(skel + nm::SKEL_PRIMARY_BONES) as usize).min(MAX_BONES);
    if !plausible(parents) || !plausible(bones_at) || usize::from(hand) >= primary {
        return format!("{side}: no parent table or rest pose");
    }
    let parent = |b: usize| -> i32 { i32::from(rd::<i16>(parents + 2 * b)) };
    // How many bones there are below `b`, one after another (the longest way down).
    fn depth(b: usize, primary: usize, parent: &dyn Fn(usize) -> i32, left: u32) -> u32 {
        if left == 0 {
            return 0;
        }
        (0..primary)
            .filter(|c| parent(*c) == b as i32)
            .map(|c| 1 + depth(c, primary, parent, left - 1))
            .max()
            .unwrap_or(0)
    }
    let mut note = format!("{side} hand {hand}:");
    for (i, root) in roots.iter().take(FINGERS).enumerate() {
        let root = usize::from(*root);
        if root >= primary || parent(root) != i32::from(hand) {
            continue;
        }
        let mut chain = [0u16; JOINTS];
        let (mut len, mut at) = (0usize, root);
        loop {
            chain[len] = at as u16;
            len += 1;
            if len == JOINTS {
                break;
            }
            let next = (0..primary)
                .filter(|c| parent(*c) == at as i32)
                .max_by_key(|c| depth(*c, primary, &parent, 6));
            match next {
                Some(c) => at = c,
                None => break,
            }
        }
        let n = h.n;
        h.chain[n] = chain;
        h.len[n] = len as u8;
        for j in 0..len {
            let b = usize::from(chain[j]);
            let q = [0, 4, 8, 12].map(|o| rd::<f32>(bones_at + b * BONE_DATA_SIZE + o));
            let size: f32 = q.iter().map(|v| v * v).sum();
            h.place[n][j] = [16, 20, 24].map(|o| rd::<f32>(bones_at + b * BONE_DATA_SIZE + o));
            h.rest[n][j] = if (0.9..1.1).contains(&size) {
                q
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
        }
        if thumb == Some(i) {
            h.thumb = n;
        }
        note.push_str(&format!(" {:?}", &chain[..len]));
        h.n += 1;
    }
    if h.n != FINGERS {
        return format!("{note}; not five fingers: left to the game");
    }
    if h.thumb == FINGERS {
        // The thumb: the one chain shorter than the others.
        let least = h.len.iter().copied().min().unwrap_or(0);
        let short: alloc::vec::Vec<usize> = (0..FINGERS).filter(|i| h.len[*i] == least).collect();
        if short.len() == 1 {
            h.thumb = short[0];
        } else {
            return format!("{note}; no thumb told: left to the game");
        }
    }
    // Every other bone below the chains, parents first.
    let on_chain =
        |b: usize| (0..FINGERS).any(|i| h.chain[i][..usize::from(h.len[i])].contains(&(b as u16)));
    let mut level: alloc::vec::Vec<usize> = (0..primary).filter(|b| on_chain(*b)).collect();
    let mut more = 0usize;
    for _ in 0..6 {
        let next: alloc::vec::Vec<usize> = (0..primary)
            .filter(|c| !on_chain(*c))
            .filter(|c| level.contains(&(parent(*c).max(0) as usize)) && parent(*c) >= 0)
            .collect();
        if next.is_empty() {
            break;
        }
        for c in &next {
            if h.n_extra < MAX_EXTRA {
                h.extra[h.n_extra] = *c as u16;
                h.extra_parent[h.n_extra] = parent(*c) as u16;
                h.extra_place[h.n_extra] =
                    [16, 20, 24].map(|o| rd::<f32>(bones_at + c * BONE_DATA_SIZE + o));
                h.n_extra += 1;
            } else {
                more += 1;
            }
        }
        level = next;
    }
    h.skel = skel;
    h.hand = hand;
    HANDS[k].write(h);
    for c in CURL[k].iter() {
        c.store(0, Ordering::Relaxed);
    }
    for w in WEIGHT[k].iter() {
        w.store(0, Ordering::Relaxed);
    }
    LAST_US[k].store(0, Ordering::Relaxed);
    format!(
        "{note}; thumb {:?}; {} bones hang from the fingers{}",
        &h.chain[h.thumb][..usize::from(h.len[h.thumb])],
        h.n_extra,
        if more > 0 {
            format!(" (and {more} more, left)")
        } else {
            String::new()
        }
    )
}

/// 0.9.169: a finger's bone found this far (m) from its rest place below its parent is not where
/// a finger's bone can be (Axel's left hand, 24-12: three fingers drawn out along the forearm).
const OFF_M: f32 = 0.02;
static JOINT_OFF: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static JOINT_MOST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static EXTRA_OFF: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn far_off(t: Vec3, rest: [f32; 3]) -> bool {
    let rest = Vec3::new(rest[0], rest[1], rest[2]);
    // (No rest place known: nothing to tell by.)
    rest.is_finite() && !((t - rest).length() <= OFF_M)
}

/// A hanging bone further than this from its place (m) is put back.
const EXTRA_BACK_M: f32 = 0.03;
/// Which hanging bones were put back (a bit each), and the last one: bone, how far off (mm).
static EXTRA_BACK: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static EXTRA_LAST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// For the log, from the home thread: once for every new set of bones put back.
pub fn tell_put_back() {
    static TOLD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    for k in 0..2 {
        let now = EXTRA_BACK[k].load(Ordering::Relaxed);
        if now & !TOLD[k].fetch_or(now, Ordering::Relaxed) != 0 {
            let last = EXTRA_LAST[k].load(Ordering::Relaxed);
            viper::log!(
                "vr fingers: {} hand: bones hanging from the fingers were out of place, put back: {now:#x} (bone {}, {} mm off); joints put back {} (most {:.2} m)",
                ["left", "right"][k],
                last >> 16,
                last & 0xffff,
                JOINT_OFF[k].load(Ordering::Relaxed),
                f32::from_bits(JOINT_MOST[k].load(Ordering::Relaxed)),
            );
        }
    }
}

/// The bone's local with its place put back where it belongs if it is far off, and counted.
fn in_place(k: usize, x: X, rest: [f32; 3]) -> X {
    if !far_off(x.t, rest) {
        return x;
    }
    let t = Vec3::new(rest[0], rest[1], rest[2]);
    JOINT_OFF[k].fetch_add(1, Ordering::Relaxed);
    let off = (x.t - t).length();
    if off > f32::from_bits(JOINT_MOST[k].load(Ordering::Relaxed)) {
        JOINT_MOST[k].store(off.to_bits(), Ordering::Relaxed);
    }
    X { q: x.q, t }
}

/// The left hand's fingers on the gun in the other one: `on_mag` (the magazine it carries), or
/// that gun's own way to be held up as far as it holds it (`support`). Gives the angles (thumb,
/// then from the index outwards) and how much of them is used; eased from call to call.
fn gun_pose(
    now: u64,
    on_mag: Option<&crate::arsenal::Fingers>,
    support: f32,
) -> Option<(crate::arsenal::Fingers, f32)> {
    let last = ANGLES_US.swap(now, Ordering::Relaxed);
    let dt = if last == 0 || now < last {
        1.0
    } else {
        ((now - last) as f32 * 1.0e-6).min(1.0)
    };
    let had = f32::from_bits(ANGLES_W.load(Ordering::Relaxed));
    let to = on_mag.or_else(|| {
        (support > 0.0 && gun_poses())
            .then(|| crate::arsenal::of(crate::pose::gh_weapon()))
            .flatten()
            .map(|a| &a.support)
    });
    let want = if on_mag.is_some() {
        1.0
    } else if to.is_some() {
        support
    } else {
        0.0
    };
    let w = had + (want - had) * (1.0 - libm::expf(-dt / FOLLOW_S));
    ANGLES_W.store(w.to_bits(), Ordering::Relaxed);
    let step = if had < 0.05 {
        1.0
    } else {
        1.0 - libm::expf(-dt / FOLLOW_S)
    };
    let mut out = [[0.0f32; 4]; FINGERS];
    for (f, row) in ANGLES.iter().enumerate() {
        for (a, slot) in row.iter().enumerate() {
            let was = f32::from_bits(slot.load(Ordering::Relaxed));
            let is = to.map_or(was, |t| was + (t[f][a] - was) * step);
            slot.store(is.to_bits(), Ordering::Relaxed);
            out[f][a] = is;
        }
    }
    (w > 0.01).then_some((out, w.min(1.0)))
}

/// A finger laid at `deg` (see [`crate::arsenal::Fingers`]): its bones' turns below their parents.
/// `hand`: the hand bone's turn; `along`, `side`, `palm`: the hand's directions (fingers, thumb's
/// side, out of the palm); `rest`, `place`: the finger's open bones below their parents.
///
/// The angles and what they turn about are from larp-vr 0.9.34 (`gunplay.rs`, GPL-3.0-or-later;
/// see arsenal.rs for the credits).
#[allow(clippy::too_many_arguments)]
fn lay_finger(
    hand: [f32; 4],
    along: Vec3,
    side: Vec3,
    palm: Vec3,
    thumb: bool,
    len: usize,
    rest: &[[f32; 4]; JOINTS],
    place: &[[f32; 3]; JOINTS],
    deg: &[f32; 4],
) -> [[f32; 4]; JOINTS] {
    let sc = |v: f32, lo: f32, hi: f32| {
        let r = v.clamp(lo, hi).to_radians();
        (libm::sinf(r), libm::cosf(r))
    };
    let mut dirs: [Option<Vec3>; JOINTS] = [None; JOINTS];
    if thumb {
        let ((se, ce), (sa, ca)) = (sc(deg[0], 8.0, 58.0), sc(deg[1], -34.0, 44.0));
        let first = unit(palm * se + along * (ca * ce) + side * (sa * ce)).unwrap_or(along);
        let inward = palm * 0.35 - side * 0.93;
        let inward = unit(inward - first * inward.dot(first)).unwrap_or(side * -1.0);
        let (a, b) = (deg[2].clamp(0.0, 32.0), deg[3].clamp(0.0, 24.0));
        for (j, t) in [0.0, a, a + b].into_iter().enumerate() {
            let (s, c) = sc(t, 0.0, 60.0);
            dirs[j] = Some(first * c + inward * s);
        }
    } else {
        // The first of four bones lies in the palm.
        let from = usize::from(len >= 4);
        let (sa, ca) = sc(deg[0], -22.0, 22.0);
        let straight = along * ca + side * sa;
        let mut sum = 0.0;
        for j in 0..3 {
            sum += deg[1 + j].clamp(-8.0, 105.0);
            let (s, c) = sc(sum, -30.0, 320.0);
            dirs[from + j] = Some(straight * c + palm * s);
        }
    }
    let mut out = *rest;
    let mut parent = hand;
    let mut shaft = None;
    for j in 0..len.min(JOINTS) {
        let mut q = qmul(parent, rest[j]);
        // Along the bone: to the next one; the last has none and goes on as the one before.
        if j + 1 < len {
            shaft = unit(Vec3::new(place[j + 1][0], place[j + 1][1], place[j + 1][2]));
        }
        if let (Some(to), Some(s)) = (dirs[j].and_then(unit), shaft) {
            q = qmul(arc(rotate(q, s), to), q);
        }
        out[j] = qmul(conj(parent), q);
        parent = q;
    }
    out
}

/// The same fingers, those not told by the controller loose instead of the game's.
fn loose(w: Want) -> Want {
    const LOOSE: f32 = 0.18;
    Want {
        curl: core::array::from_fn(|i| LOOSE + (w.curl[i] - LOOSE) * w.weight[i].clamp(0.0, 1.0)),
        weight: [1.0; FINGERS],
    }
}

/// Bends hand `k`'s fingers as its controller says (from the end of `pose::pose_arms`'s arm loop,
/// for the player's skeleton, after the arm and the hand are placed). `buf`: the bone buffer,
/// `n` its bones; `fade` the arm's own easing; `sim` the test (simulated hands); `axes` the hand
/// bone's own directions (fingers, thumb's side) if known.
///
/// # Safety
/// `skel`'s buffer is the pose function's, now (inside the detour).
pub unsafe fn pose_hand(
    k: usize,
    skel: usize,
    buf: usize,
    n: u32,
    fade: f32,
    sim: bool,
    now: u64,
    axes: Option<[f32; 6]>,
) {
    if ON.load(Ordering::Relaxed) == 0 || k > 1 {
        return;
    }
    let Some(h) = HANDS[k].read().filter(|h| h.skel == skel && h.n == FINGERS) else {
        return;
    };
    let n = n as usize;
    if usize::from(h.hand) >= n
        || (0..FINGERS).any(|i| {
            h.chain[i][..usize::from(h.len[i])]
                .iter()
                .any(|b| usize::from(*b) >= n)
        })
        || h.extra[..h.n_extra]
            .iter()
            .chain(&h.extra_parent[..h.n_extra])
            .any(|b| usize::from(*b) >= n)
    {
        return;
    }
    let Some(a) = axes else {
        NO_AXES[k].fetch_add(1, Ordering::Relaxed);
        return;
    };
    let local = |i: u16| buf + usize::from(i) * nm::TRANSFORM_V_SIZE;
    let object = |i: u16| buf + (n + 1 + usize::from(i)) * nm::TRANSFORM_V_SIZE;
    // What the controller says (or the test), and how much of it is used.
    let input = if sim {
        Some(sim_input(now, k))
    } else if now.saturating_sub(IN_US[k].load(Ordering::Acquire)) <= STALE_US {
        let bits = IN_BITS[k].load(Ordering::Relaxed);
        Some((
            f32::from_bits(IN_TRIGGER[k].load(Ordering::Relaxed)),
            f32::from_bits(IN_GRIP[k].load(Ordering::Relaxed)),
            (bits & BITS_OK != 0).then_some(bits & !BITS_OK),
        ))
    } else {
        None
    };
    let gun = k == 1 && ARMED.load(Ordering::Relaxed) != 0;
    let support = if now.saturating_sub(SUPPORT_US[k].load(Ordering::Relaxed)) <= SUPPORT_US_MAX {
        f32::from_bits(SUPPORT_W[k].load(Ordering::Relaxed))
    } else {
        0.0
    };
    let mut want = match input {
        Some((t, g, b)) => {
            if b.is_some() {
                WITH_BITS[k].fetch_add(1, Ordering::Relaxed);
            }
            want_of(t, g, b, gun)
        }
        None => {
            NO_INPUT[k].fetch_add(1, Ordering::Relaxed);
            Want {
                curl: [0.3; FINGERS],
                weight: [0.0; FINGERS],
            }
        }
    };
    // 0.9.150: empty hands on foot, the trigger closes the hand into a fist.
    if !gun && FISTS.load(Ordering::Relaxed) != 0 {
        if let Some((t, _, _)) = input {
            let f = fist_level(t);
            if f > 0.0 {
                want = blend(want, fist_want(), f);
            }
        }
    }
    // The game closes this hand on a long gun that is drawn on the back (offhand.rs): where the
    // controller says nothing the fingers are loose, not as the game has them.
    if k == 0 && crate::offhand::there() {
        want = loose(want);
    }
    if support > 0.0 {
        want = blend(want, support_want(), support);
        SUPPORT_SEEN[k].fetch_add(1, Ordering::Relaxed);
        if support > f32::from_bits(SUPPORT_MOST[k].load(Ordering::Relaxed)) {
            SUPPORT_MOST[k].store(support.to_bits(), Ordering::Relaxed);
        }
    } else if ARMED.load(Ordering::Relaxed) != 0 {
        SUPPORT_NONE_ARMED[k].fetch_add(1, Ordering::Relaxed);
    }
    // The left hand on the gun, or on the magazine it carries: that gun's own fingers.
    let on_mag = if k == 0 && gun_poses() {
        let slide = || crate::arsenal::of(crate::pose::gh_weapon()).map(|a| &a.on_slide);
        crate::magazine::fingers(now).or_else(|| crate::action::grasping(now).then(slide).flatten())
    } else {
        None
    };
    let laid = if k == 0 {
        gun_pose(now, on_mag, support)
    } else {
        None
    };
    if on_mag.is_some() {
        want = blend(want, support_want(), 1.0);
    }
    // In the skeleton's order: the thumb where it is, the others outwards from the index as the
    // chains come (the skeleton lists them index first, from the 0.9.0 log).
    let mut order = [0usize; FINGERS];
    let mut next = 1;
    for (i, o) in order.iter_mut().enumerate() {
        if i == h.thumb {
            *o = 0;
        } else {
            *o = next;
            next += 1;
        }
    }
    let target = Want {
        curl: order.map(|o| want.curl[o]),
        weight: order.map(|o| want.weight[o]),
    };
    want = target;
    // agarre11: with a gun whose fingers are learnt, every finger is this module's.
    let gun_hash = if gun { crate::pose::gh_weapon() } else { 0 };
    let on_trigger_now = input.map_or(true, |(t, _, b)| {
        t > PULLED || b.is_some_and(|b| b & TOUCH_TRIGGER != 0)
    });
    let mut held = if gun_hash != 0 {
        grip_of(gun_hash)
    } else {
        None
    };
    if gun_hash != 0 && crate::pose::gh_good_look(now) == Some(gun_hash) {
        // The game aims this gun now: its fingers are the grip.
        let mut q = [[[0.0f32, 0.0, 0.0, 1.0]; JOINTS]; FINGERS];
        for i in 0..FINGERS {
            for j in 0..usize::from(h.len[i]).min(JOINTS) {
                q[i][j] = rd_x(local(h.chain[i][j])).q;
            }
        }
        grip_look(gun_hash, q);
        if held.is_none() {
            held = grip_of(gun_hash);
        }
    }
    if held.is_some() {
        want.weight = [1.0; FINGERS];
        GRIP_USED.fetch_add(1, Ordering::Relaxed);
    }
    // Eased: the fingers move, they do not jump.
    let last = LAST_US[k].swap(now, Ordering::Relaxed);
    let dt = if last == 0 || now < last {
        1.0
    } else {
        (now - last) as f32 * 1.0e-6
    };
    let step = |s: f32| 1.0 - libm::expf(-dt.min(1.0) / s);
    let mut curl = [0.0f32; FINGERS];
    let mut weight = [0.0f32; FINGERS];
    for i in 0..FINGERS {
        let c0 = f32::from_bits(CURL[k][i].load(Ordering::Relaxed));
        let w0 = f32::from_bits(WEIGHT[k][i].load(Ordering::Relaxed));
        let c0 = if last == 0 { want.curl[i] } else { c0 };
        curl[i] = c0 + (want.curl[i] - c0) * step(FOLLOW_S);
        weight[i] = w0 + (want.weight[i] - w0) * step(WEIGHT_S);
        CURL[k][i].store(curl[i].to_bits(), Ordering::Relaxed);
        WEIGHT[k][i].store(weight[i].to_bits(), Ordering::Relaxed);
        let most = f32::from_bits(MOST_CURL[k][i].load(Ordering::Relaxed));
        if weight[i] > 0.5 && curl[i] > most {
            MOST_CURL[k][i].store(curl[i].to_bits(), Ordering::Relaxed);
        }
    }
    let gm = grip_mix(k, on_trigger_now, step(FOLLOW_S));
    let fade = if fade.is_finite() {
        fade.clamp(0.0, 1.0)
    } else {
        0.0
    };
    // The hand as placed now, its own directions in the ped's axes, and the palm's side.
    let hx = rd_x(object(h.hand));
    let (Some(along), Some(side)) = (
        unit(rotate(hx.q, Vec3::new(a[0], a[1], a[2]))),
        unit(rotate(hx.q, Vec3::new(a[3], a[4], a[5]))),
    ) else {
        NO_AXES[k].fetch_add(1, Ordering::Relaxed);
        return;
    };
    let Some(nrm) = unit(cross(along, side)) else {
        return;
    };
    // Votes: the game's four fingers bend towards the palm (their tips off the line of their
    // first bone), as the game has them now.
    let votes = VOTE_POS[k].load(Ordering::Relaxed) + VOTE_NEG[k].load(Ordering::Relaxed);
    if votes < 4 * VOTES {
        let mut sum = 0.0f32;
        for i in (0..FINGERS).filter(|i| *i != h.thumb) {
            let len = usize::from(h.len[i]);
            if len < 3 {
                continue;
            }
            let (b1, tip) = (h.chain[i][1], h.chain[i][len - 1]);
            let (p1, pt) = (rd_x(object(b1)).t, rd_x(object(tip)).t);
            let p0 = rd_x(object(h.chain[i][0])).t;
            if let Some(dir) = unit(p1 - p0) {
                let off = pt - p1;
                let off = off - dir * off.dot(dir);
                sum += off.dot(nrm);
            }
        }
        if sum > 0.002 {
            VOTE_POS[k].fetch_add(1, Ordering::Relaxed);
        } else if sum < -0.002 {
            VOTE_NEG[k].fetch_add(1, Ordering::Relaxed);
        }
        let (p, m) = (
            VOTE_POS[k].load(Ordering::Relaxed),
            VOTE_NEG[k].load(Ordering::Relaxed),
        );
        if p + m >= VOTES {
            if p * 4 >= (p + m) * 3 {
                PALM[k].store(1, Ordering::Relaxed);
            } else if m * 4 >= (p + m) * 3 {
                PALM[k].store(-1, Ordering::Relaxed);
            }
        }
    }
    if weight.iter().all(|w| *w * fade < 0.001) {
        GAME_KEPT[k].fetch_add(1, Ordering::Relaxed);
        return;
    }
    let palm = nrm * palm_sign(k);
    let Some(finger_axis) = bend_axis(along, palm) else {
        return;
    };
    for i in 0..FINGERS {
        let w = weight[i] * fade;
        if w < 0.001 {
            continue;
        }
        let len = usize::from(h.len[i]);
        let thumb = i == h.thumb;
        let degs = if thumb { THUMB_DEG } else { FINGER_DEG };
        // The open finger, from the hand: its bones' rest turns below their parents.
        let mut parent = hx;
        let mut open = [X {
            q: [0.0, 0.0, 0.0, 1.0],
            t: Vec3::new(0.0, 0.0, 0.0),
        }; JOINTS];
        for j in 0..len {
            let l = in_place(k, rd_x(local(h.chain[i][j])), h.place[i][j]);
            open[j] = X {
                q: qmul(parent.q, h.rest[i][j]),
                t: parent.t + rotate(parent.q, l.t),
            };
            parent = open[j];
        }
        // The thumb closes across the palm, towards the little finger's side.
        let axis = if thumb {
            let d = unit(open[len - 1].t - open[0].t).unwrap_or(along);
            unit(palm * 0.8 - side * 0.6)
                .and_then(|to| bend_axis(d, to))
                .unwrap_or(finger_axis)
        } else {
            finger_axis
        };
        // The four fingers side by side, at their first joint out of the palm.
        let gather = if !thumb && len >= 3 {
            unit(open[2].t - open[1].t).map(|d| unspread(d, side, SPREAD_KEEP))
        } else {
            None
        };
        let own = laid.map(|(angles, w)| {
            let deg = &angles[order[i]];
            (
                lay_finger(
                    hx.q,
                    along,
                    side,
                    palm,
                    thumb,
                    len,
                    &h.rest[i],
                    &h.place[i],
                    deg,
                ),
                w,
            )
        });
        let mut parent = hx;
        for j in 0..len {
            let b = h.chain[i][j];
            let was = rd_x(local(b)).t;
            let l = in_place(
                k,
                X {
                    q: rd_x(local(b)).q,
                    t: was,
                },
                h.place[i][j],
            );
            let mut open_q = qmul(parent.q, h.rest[i][j]);
            if let (1, Some(g)) = (j, gather) {
                open_q = qmul(g, open_q);
            }
            let mine = qmul(axis_turn(axis, degs[j] * curl[i]), open_q);
            let mine_local = qmul(conj(parent.q), mine);
            let target_local = match held {
                // The index: straight along the gun off the trigger, the learnt one on it.
                Some(g) if order[i] == 1 => mix(mine_local, g[i][j], gm),
                Some(g) => g[i][j],
                None => match own {
                    Some((own, w)) => mix(mine_local, own[j], w),
                    None => mine_local,
                },
            };
            let lq = mix(l.q, target_local, w);
            let q = qmul(parent.q, lq);
            let t = parent.t + rotate(parent.q, l.t);
            wr_x(local(b), lq, (l.t != was).then_some(l.t));
            wr_x(object(b), q, Some(t));
            parent = X { q, t };
        }
    }
    // What hangs from the fingers follows them.
    for e in 0..h.n_extra {
        let (b, p) = (h.extra[e], h.extra_parent[e]);
        let (px, mut l) = (rd_x(object(p)), rd_x(local(b)));
        // (A bone for something held is moved a little by the game: only counted. One a good way
        // off draws the finger's skin out to it, 25-12-2026: back to its place.)
        if far_off(l.t, h.extra_place[e]) {
            EXTRA_OFF[k].fetch_add(1, Ordering::Relaxed);
            let place = Vec3::new(
                h.extra_place[e][0],
                h.extra_place[e][1],
                h.extra_place[e][2],
            );
            let off = (l.t - place).length();
            if !(off <= EXTRA_BACK_M) {
                l.t = place;
                wr_x(local(b), l.q, Some(place));
                EXTRA_LAST[k].store(
                    u32::from(b) << 16 | (off.clamp(0.0, 60.0) * 1000.0) as u32,
                    Ordering::Relaxed,
                );
                EXTRA_BACK[k].fetch_or(1 << e, Ordering::Relaxed);
            }
        }
        wr_x(object(b), qmul(px.q, l.q), Some(px.t + rotate(px.q, l.t)));
    }
    POSED[k].fetch_add(1, Ordering::Relaxed);
}

/// The fingers' chains of hand `k` (for the grip check, pose.rs): bones, how many in each,
/// which finger is the thumb, and the skeleton they are of.
pub fn chains(k: usize) -> Option<([[u16; JOINTS]; FINGERS], [u8; FINGERS], usize, usize)> {
    HANDS
        .get(k)?
        .read()
        .filter(|h| h.n == FINGERS)
        .map(|h| (h.chain, h.len, h.thumb, h.skel))
}

/// For the log (appended to the arms' counts).
pub fn note() -> String {
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    let most = |k: usize| -> String {
        (0..FINGERS)
            .map(|i| format!("{:.2}", f32::from_bits(l(&MOST_CURL[k][i]))))
            .collect::<alloc::vec::Vec<_>>()
            .join("/")
    };
    format!(
        " | fingers {}: posed L {} R {} (game's kept L {} R {}; no hand axes L {} R {}; no controller L {} R {}; with buttons L {} R {}); palm L {}{} (votes +{} -{}) R {}{} (votes +{} -{}); most closed L {} R {}",
        if l(&ON) != 0 { "on" } else { "off" },
        l(&POSED[0]),
        l(&POSED[1]),
        l(&GAME_KEPT[0]),
        l(&GAME_KEPT[1]),
        l(&NO_AXES[0]),
        l(&NO_AXES[1]),
        l(&NO_INPUT[0]),
        l(&NO_INPUT[1]),
        l(&WITH_BITS[0]),
        l(&WITH_BITS[1]),
        if palm_sign(0) > 0.0 { "+n" } else { "-n" },
        if PALM[0].load(Ordering::Relaxed) != 0 { " learnt" } else { " guessed" },
        l(&VOTE_POS[0]),
        l(&VOTE_NEG[0]),
        if palm_sign(1) > 0.0 { "+n" } else { "-n" },
        if PALM[1].load(Ordering::Relaxed) != 0 { " learnt" } else { " guessed" },
        l(&VOTE_POS[1]),
        l(&VOTE_NEG[1]),
        most(0),
        most(1),
    ) + &format!(
        "; barrel hold seen L {} (most {:.2}, armed without it {}) R {} (most {:.2}, armed without it {})",
        l(&SUPPORT_SEEN[0]),
        f32::from_bits(l(&SUPPORT_MOST[0])),
        l(&SUPPORT_NONE_ARMED[0]),
        l(&SUPPORT_SEEN[1]),
        f32::from_bits(l(&SUPPORT_MOST[1])),
        l(&SUPPORT_NONE_ARMED[1]),
    ) + &format!(
        "; finger bones out of place, put back L {} (most {:.2} m) R {} (most {:.2} m), hanging ones out of place L {} R {}",
        l(&JOINT_OFF[0]),
        f32::from_bits(l(&JOINT_MOST[0])),
        l(&JOINT_OFF[1]),
        f32::from_bits(l(&JOINT_MOST[1])),
        l(&EXTRA_OFF[0]),
        l(&EXTRA_OFF[1]),
    )
}

/// With the arms' counts.
pub fn reset_counts() {
    for k in 0..2 {
        for c in [
            &POSED[k],
            &GAME_KEPT[k],
            &NO_AXES[k],
            &NO_INPUT[k],
            &WITH_BITS[k],
        ] {
            c.store(0, Ordering::Relaxed);
        }
        for c in [&SUPPORT_SEEN[k], &SUPPORT_MOST[k], &SUPPORT_NONE_ARMED[k]] {
            c.store(0, Ordering::Relaxed);
        }
        for c in MOST_CURL[k].iter() {
            c.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_bone_far_from_its_place_is_put_back() {
        let q = [0.0, 0.0, 0.0, 1.0];
        let x = |t: Vec3| X { q, t };
        let rest = [0.06, 0.0, 0.0];
        assert_eq!(in_place(0, x(Vec3::new(0.055, 0.0, 0.0)), rest).t.x, 0.055);
        assert_eq!(in_place(0, x(Vec3::new(-0.3, 0.1, 0.0)), rest).t.x, 0.06);
        assert_eq!(
            in_place(0, x(Vec3::new(f32::NAN, 0.0, 0.0)), rest).t.x,
            0.06
        );
        // No rest place known: left as it is.
        assert_eq!(
            in_place(0, x(Vec3::new(0.5, 0.0, 0.0)), [f32::NAN; 3]).t.x,
            0.5
        );
    }

    #[test]
    fn a_finger_lies_at_its_angles() {
        // A straight finger along x, thumb's side y, the palm to z.
        let (x, y, z) = (
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let rest = [[0.0, 0.0, 0.0, 1.0]; JOINTS];
        let place = [[0.03, 0.0, 0.0]; JOINTS];
        let no = [0.0, 0.0, 0.0, 1.0];
        let q = lay_finger(
            no,
            x,
            y,
            z,
            false,
            4,
            &rest,
            &place,
            &[0.0, 30.0, 40.0, 20.0],
        );
        let mut at = no;
        for (j, deg) in [0.0f32, 30.0, 70.0, 90.0].into_iter().enumerate() {
            at = qmul(at, q[j]);
            let d = rotate(at, x);
            assert!(
                (d - (x * deg.to_radians().cos() + z * deg.to_radians().sin())).length() < 1.0e-3,
                "{j} {d:?}"
            );
        }
        // The thumb out of the palm and to its side.
        let q = lay_finger(
            no,
            x,
            y,
            z,
            true,
            3,
            &rest,
            &place,
            &[30.0, 20.0, 10.0, 10.0],
        );
        let d = rotate(q[0], x);
        assert!(d.z > 0.45 && d.y > 0.2 && d.x > 0.7, "{d:?}");
    }

    #[test]
    fn a_trigger_makes_a_fist() {
        assert_eq!(fist_level(0.0), 0.0);
        assert_eq!(fist_level(0.05), 0.0);
        assert!((fist_level(1.0) - 1.0).abs() < 1e-6);
        assert!(fist_level(0.54) > 0.45 && fist_level(0.54) < 0.55);
        let open = want_of(0.0, 0.0, Some(0), false);
        let fist = blend(open, fist_want(), fist_level(1.0));
        assert!(fist.curl[1..].iter().all(|c| (*c - 1.0).abs() < 1e-6));
        assert!(fist.curl[0] > 0.5);
        assert_eq!(blend(open, fist_want(), fist_level(0.0)), open);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1.0e-4
    }

    #[test]
    fn a_finger_bends_towards_the_palm() {
        // A right hand, fingers ahead (+y), thumb up (+z): the palm faces left (-x) = -(f x t).
        let (f, t) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
        let palm = cross(f, t) * -1.0;
        assert!(close(palm, Vec3::new(-1.0, 0.0, 0.0)));
        let a = bend_axis(f, palm).unwrap();
        let bent = rotate(axis_turn(a, 90.0), f);
        assert!(close(bent, palm), "{bent:?}");
        // Half way: between the two.
        let half = rotate(axis_turn(a, 45.0), f);
        assert!(half.dot(palm) > 0.7 && half.dot(f) > 0.7);
    }

    #[test]
    fn the_controller_tells_each_finger() {
        // Nothing touched: open hand, the three fingers a little closed round the handle.
        let w = want_of(0.0, 0.0, Some(0), false);
        assert!(w.curl[1] < 0.1 && w.curl[0] < 0.2 && w.curl[2] > 0.1 && w.weight == [1.0; 5]);
        // On the trigger without pulling: index half way; pulled: closed.
        assert!((want_of(0.0, 0.0, Some(TOUCH_TRIGGER), false).curl[1] - 0.35).abs() < 1e-6);
        assert!(want_of(1.0, 0.0, Some(TOUCH_TRIGGER), false).curl[1] > 0.99);
        // Grip: the three close.
        let w = want_of(0.0, 1.0, Some(0), false);
        assert!(w.curl[2..].iter().all(|c| *c > 0.99));
        // Thumb: touching, pressing.
        assert!(want_of(0.0, 0.0, Some(TOUCH_FACE1), false).curl[0] > 0.6);
        assert!(want_of(0.0, 0.0, Some(BTN_STICK | TOUCH_STICK), false).curl[0] > 0.85);
        // An older host (no buttons): from the trigger alone.
        assert!((want_of(0.0, 0.0, None, false).curl[1] - 0.15).abs() < 1e-6);
    }

    #[test]
    fn with_a_gun_the_games_grip_is_kept() {
        let w = want_of(0.0, 1.0, Some(0), true);
        assert_eq!(w.weight, [0.0, 1.0, 0.0, 0.0, 0.0]);
        assert!(w.curl[1] < 0.1);
        // On the trigger the index is the game's too.
        assert_eq!(
            want_of(0.0, 0.0, Some(TOUCH_TRIGGER), true).weight,
            [0.0; 5]
        );
        assert_eq!(want_of(0.8, 0.0, None, true).weight, [0.0; 5]);
    }

    #[test]
    fn spread_fingers_come_together() {
        let side = Vec3::new(0.0, 1.0, 0.0);
        let d = unit(Vec3::new(1.0, 0.5, 0.1)).unwrap();
        let g = rotate(unspread(d, side, 0.0), d);
        assert!(
            g.dot(side).abs() < 1e-4 && (g.length() - 1.0).abs() < 1e-4,
            "{g:?}"
        );
        // Kept a part.
        let g = rotate(unspread(d, side, 0.5), d);
        let want = unit(d - side * (d.dot(side) * 0.5)).unwrap();
        assert!(close(g, want), "{g:?}");
    }

    #[test]
    fn mixing_turns_goes_the_short_way_and_keeps_length_one() {
        let a = [0.0, 0.0, 0.0, 1.0];
        let b = axis_turn(Vec3::new(0.0, 0.0, 1.0), 90.0);
        let m = mix(a, b.map(|v| -v), 0.5);
        let len: f32 = m.iter().map(|v| v * v).sum();
        assert!((len - 1.0).abs() < 1e-5);
        // 45 degrees about z, whatever the sign of b.
        let x = rotate(m, Vec3::new(1.0, 0.0, 0.0));
        assert!((x.x - x.y).abs() < 1e-4 && x.x > 0.0, "{x:?}");
        assert_eq!(mix(a, b, 0.0), a);
    }

    #[test]
    fn the_test_moves_every_finger() {
        let (mut t_lo, mut t_hi, mut g_lo, mut g_hi, mut pressed) =
            (1.0f32, 0.0f32, 1.0f32, 0.0f32, false);
        for s in 0..60u64 {
            let (t, g, b) = sim_input(s * 100_000, 0);
            (t_lo, t_hi, g_lo, g_hi) = (t_lo.min(t), t_hi.max(t), g_lo.min(g), g_hi.max(g));
            pressed |= b.unwrap() & BTN_FACE1 != 0;
        }
        assert!(t_lo == 0.0 && t_hi == 1.0 && g_lo == 0.0 && g_hi == 1.0 && pressed);
    }
}

// ---- agarre11: with a gun, the fingers as the game has them when it aims that gun ----

const GRIPS: usize = 16;
/// Looks needed before a gun's fingers are used, and before they are kept in the store.
const GRIP_LOOKS: u32 = 3;
const GRIP_SAVE_AT: u32 = 12;
type GripQ = [[[f32; 4]; JOINTS]; FINGERS];

/// One gun's fingers: each chain bone's turn below its parent (the skeleton's order of fingers).
#[derive(Clone, Copy)]
struct GunGrip {
    hash: u32,
    looks: u32,
    saved: u32,
    q: GripQ,
}

const NO_GRIP: GunGrip = GunGrip {
    hash: 0,
    looks: 0,
    saved: 0,
    q: [[[0.0, 0.0, 0.0, 1.0]; JOINTS]; FINGERS],
};
static GUN_GRIPS: Seq<[GunGrip; GRIPS]> = Seq::new([NO_GRIP; GRIPS]);
/// How far the index is over to the learnt grip (on the trigger), per hand (f32 bits).
static GRIP_MIX: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static GRIP_USED: AtomicU32 = AtomicU32::new(0);
static GRIP_SEEN: AtomicU32 = AtomicU32::new(0);

fn grip_ok(q: &GripQ) -> bool {
    q.iter().flatten().all(|j| {
        let n: f32 = j.iter().map(|v| v * v).sum();
        n.is_finite() && (0.9..1.1).contains(&n)
    })
}

/// The fingers learnt for the gun `hash`, once seen enough.
fn grip_of(hash: u32) -> Option<GripQ> {
    let all = GUN_GRIPS.read()?;
    all.iter()
        .find(|g| g.hash == hash && hash != 0 && g.looks >= GRIP_LOOKS)
        .map(|g| g.q)
}

/// One more look at the game's fingers aiming the gun `hash`.
fn grip_look(hash: u32, q: GripQ) {
    if hash == 0 || !grip_ok(&q) {
        return;
    }
    let Some(mut all) = GUN_GRIPS.read() else {
        return;
    };
    let Some(i) = all
        .iter()
        .position(|g| g.hash == hash)
        .or_else(|| all.iter().position(|g| g.hash == 0))
    else {
        return;
    };
    let g = &mut all[i];
    if g.hash == 0 || g.looks == 0 {
        *g = GunGrip {
            hash,
            looks: 1,
            saved: 0,
            q,
        };
    } else {
        // Towards the new look: a mean over the last ones.
        let f = if g.looks < 10 {
            1.0 / (g.looks as f32 + 1.0)
        } else {
            0.1
        };
        for a in 0..FINGERS {
            for b in 0..JOINTS {
                g.q[a][b] = mix(g.q[a][b], q[a][b], f);
            }
        }
        g.looks = (g.looks + 1).min(100_000);
    }
    GRIP_SEEN.fetch_add(1, Ordering::Relaxed);
    GUN_GRIPS.write(all);
}

/// A gun's fingers read from the store (80 numbers: finger, joint, quaternion).
pub fn grip_load(hash: u32, v: &[f32]) -> bool {
    if hash == 0 || v.len() != FINGERS * JOINTS * 4 {
        return false;
    }
    let mut q = NO_GRIP.q;
    for a in 0..FINGERS {
        for b in 0..JOINTS {
            for c in 0..4 {
                q[a][b][c] = v[(a * JOINTS + b) * 4 + c];
            }
        }
    }
    if !grip_ok(&q) {
        return false;
    }
    let Some(mut all) = GUN_GRIPS.read() else {
        return false;
    };
    let Some(i) = all
        .iter()
        .position(|g| g.hash == hash)
        .or_else(|| all.iter().position(|g| g.hash == 0))
    else {
        return false;
    };
    if all[i].hash == hash && all[i].looks >= GRIP_LOOKS {
        return false;
    }
    all[i] = GunGrip {
        hash,
        looks: GRIP_SAVE_AT,
        saved: GRIP_SAVE_AT,
        q,
    };
    GUN_GRIPS.write(all);
    true
}

/// A gun's fingers to keep in the store now (once they have enough looks, and again at ten times).
pub fn grip_to_save() -> Option<(u32, [f32; FINGERS * JOINTS * 4])> {
    let mut all = GUN_GRIPS.read()?;
    let i = all.iter().position(|g| {
        g.hash != 0
            && ((g.saved == 0 && g.looks >= GRIP_SAVE_AT)
                || (g.saved != 0 && g.looks >= 10 * g.saved))
    })?;
    all[i].saved = all[i].looks;
    let (hash, q) = (all[i].hash, all[i].q);
    GUN_GRIPS.write(all);
    let mut out = [0.0f32; FINGERS * JOINTS * 4];
    for a in 0..FINGERS {
        for b in 0..JOINTS {
            for c in 0..4 {
                out[(a * JOINTS + b) * 4 + c] = q[a][b][c];
            }
        }
    }
    Some((hash, out))
}

/// The index's way over to the learnt grip, eased (`step`: this call's part of the way).
fn grip_mix(k: usize, on_trigger: bool, step: f32) -> f32 {
    let k = k.min(1);
    let was = f32::from_bits(GRIP_MIX[k].load(Ordering::Relaxed));
    let was = if was.is_finite() {
        was.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let to = if on_trigger { 1.0 } else { 0.0 };
    let step = if step.is_finite() {
        step.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let now = was + (to - was) * step;
    GRIP_MIX[k].store(now.to_bits(), Ordering::Relaxed);
    now
}

/// For the log.
pub fn grip_note() -> String {
    let mut s = alloc::format!(
        " | fingers on a gun: the learnt grip used in {} calls, {} looks at the game's fingers aiming;",
        GRIP_USED.load(Ordering::Relaxed),
        GRIP_SEEN.load(Ordering::Relaxed)
    );
    if let Some(all) = GUN_GRIPS.read() {
        for g in all.iter().filter(|g| g.hash != 0) {
            s.push_str(&alloc::format!(
                " {:#010x}: {} looks{}{};",
                g.hash,
                g.looks,
                if g.looks >= GRIP_LOOKS {
                    " (learnt)"
                } else {
                    ""
                },
                if g.saved != 0 { " (in the store)" } else { "" }
            ));
        }
    }
    s
}

#[cfg(test)]
mod agarre11_tests {
    use super::*;

    #[test]
    fn a_guns_fingers_are_learnt_and_kept() {
        let mut q = NO_GRIP.q;
        q[1][1] = [0.6, 0.0, 0.0, 0.8];
        assert!(grip_of(0x77).is_none());
        grip_look(0x77, q);
        grip_look(0x77, q);
        assert!(grip_of(0x77).is_none());
        grip_look(0x77, q);
        let g = grip_of(0x77).unwrap();
        assert!((g[1][1][0] - 0.6).abs() < 1e-4 && (g[1][1][3] - 0.8).abs() < 1e-4);
        assert!(grip_to_save().is_none());
        for _ in 0..9 {
            grip_look(0x77, q);
        }
        let (h, v) = grip_to_save().unwrap();
        assert_eq!(h, 0x77);
        assert!(grip_to_save().is_none());
        assert!(grip_load(0x78, &v) && !grip_load(0x79, &v[..10]));
        assert!(grip_of(0x78).is_some());
        // Not a turn: left out.
        let mut bad = q;
        bad[0][0] = [0.0; 4];
        grip_look(0x80, bad);
        grip_look(0x80, bad);
        grip_look(0x80, bad);
        assert!(grip_of(0x80).is_none());
        // The index goes over by steps.
        let a = grip_mix(1, true, 0.5);
        let b = grip_mix(1, true, 0.5);
        assert!(a > 0.0 && b > a && b < 1.0);
    }
}
