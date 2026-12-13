//! Where else the game keeps the player's arm (0.9.23, dumps in 0.9.24; a search for the sleeve).
//!
//! The tests of 2026-12-08 (manga2, manga3) showed the long sleeve skinned to the arm the game
//! animated, while the bare arm and the cuff follow the arm this mod writes; and that the
//! learned model on the frame is not the cause. So some copy of the game's arm, made before the
//! pose detour writes the mod's arm (or worked out apart from it), is what the garment is drawn
//! from. This module looks for it in the process's memory: the pose detour keeps, at every call,
//! where the game put each arm's shoulder, elbow and wrist and where the mod puts them
//! ([`note_arm`]); on a key a thread of its own walks every readable and writable region and
//! looks for those places, as three floats in a row or three floats 16 bytes apart (the
//! translation of a 3x4 matrix kept by rows of four), in the skeleton's axes, in the world, and
//! relative to the camera ([`start`]). Each place found is told with its region; places of the
//! game's arm that are not in the player's bone buffer are the candidates for the copy.
//!
//! The thread does not touch game state: it only reads, page region by page region, through
//! `VirtualQueryEx`, and a region that goes away while it reads is skipped (a read of a page
//! that is no longer there would fault, so each region is asked about again right before it is
//! read, and regions larger than 1 GB are left out).
//!
//! 0.9.24: the mod's hands are held still while the search runs ([`crate::pose::SIM_HOLD_US`]),
//! the search's own memory (its wanted places, hits and copies, and this DLL) is left out, and the
//! regions of up to 4 MB where the game's elbow or wrist was found outside the bone buffer are
//! written to files, with the skeleton, its data and the bone buffer ([`DUMP_DIR`]), so that their
//! layout can be studied away from the game.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use viper_rt::math::Vec3;
use viper_rt::sys::WidePath;

/// The joints kept for each arm: shoulder, elbow, wrist.
const JOINTS: usize = 3;
/// How many places of one kind are told at most.
const MAX_TOLD: usize = 24;
/// Regions bigger than this are not read.
const MAX_REGION: usize = 1 << 30;
/// How many hits are kept (the vector is made this big once, so it never moves).
const MAX_HITS: usize = 6000;
/// Regions written out: at most this many, of at most this size.
const MAX_DUMPS: usize = 12;
const MAX_DUMP_LEN: usize = 4 << 20;
/// Where the dumps go (Axel's project folder; made if missing).
pub const DUMP_DIR: &str = "viper_vr_pruebas\\volcados";

/// Where the game put each joint ([0]) and where the mod puts it ([1]), in the skeleton's axes,
/// per arm: float bits, written by the pose detour.
static ARM: [[[[AtomicU32; 3]; JOINTS]; 2]; 2] = {
    const Z: AtomicU32 = AtomicU32::new(0);
    const J: [AtomicU32; 3] = [Z, Z, Z];
    const A: [[AtomicU32; 3]; JOINTS] = [J, J, J];
    const S: [[[AtomicU32; 3]; JOINTS]; 2] = [A, A];
    [S, S]
};
/// Which arms have been noted since the last search began (bit per arm).
static NOTED: AtomicU32 = AtomicU32::new(0);
/// The player's bone buffer and its size (bytes), to tell its own places apart.
static BUFFER: AtomicUsize = AtomicUsize::new(0);
static BUFFER_LEN: AtomicUsize = AtomicUsize::new(0);
/// The player's skeleton, and each arm's upper arm, forearm and hand bone.
static SKEL: AtomicUsize = AtomicUsize::new(0);
static BONES: [[AtomicU32; 3]; 2] = {
    const Z: AtomicU32 = AtomicU32::new(0);
    [[Z, Z, Z], [Z, Z, Z]]
};
/// Each arm's upper arm and forearm turn (a quaternion, the skeleton's axes) as the game posed
/// them, before the mod's write (0.9.32).
static TURN: [[[AtomicU32; 4]; 2]; 2] = {
    const Z: AtomicU32 = AtomicU32::new(0);
    [[[Z, Z, Z, Z], [Z, Z, Z, Z]], [[Z, Z, Z, Z], [Z, Z, Z, Z]]]
};

/// From the pose detour: arm `k`'s upper arm and forearm turns as the game posed them.
pub fn note_turns(k: usize, q: [[f32; 4]; 2]) {
    if k > 1 {
        return;
    }
    for (b, qb) in q.iter().enumerate() {
        for (i, v) in qb.iter().enumerate() {
            TURN[k][b][i].store(v.to_bits(), Ordering::Relaxed);
        }
    }
}

/// A search is running.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The finished search's report (a leaked `String`), for the log.
static REPORT: AtomicUsize = AtomicUsize::new(0);

/// From the pose detour: where the game put arm `k`'s shoulder, elbow and wrist (`game`) and
/// where the mod puts them (`mine`), in the skeleton's axes; `bones`: its upper arm, forearm and
/// hand; `skel`: the skeleton; `buf`, `len`: the bone buffer.
#[allow(clippy::too_many_arguments)]
pub fn note_arm(
    k: usize,
    game: [Vec3; 3],
    mine: [Vec3; 3],
    bones: [u16; 3],
    skel: usize,
    buf: usize,
    len: usize,
) {
    if k > 1 {
        return;
    }
    for (src, pts) in [game, mine].iter().enumerate() {
        for (j, p) in pts.iter().enumerate() {
            for (i, v) in [p.x, p.y, p.z].iter().enumerate() {
                ARM[src][k][j][i].store(v.to_bits(), Ordering::Relaxed);
            }
        }
    }
    for (i, b) in bones.iter().enumerate() {
        BONES[k][i].store(u32::from(*b), Ordering::Relaxed);
    }
    SKEL.store(skel, Ordering::Relaxed);
    BUFFER.store(buf, Ordering::Relaxed);
    BUFFER_LEN.store(len, Ordering::Relaxed);
    NOTED.fetch_or(1 << k, Ordering::Relaxed);
}

fn arm_now(src: usize, k: usize, j: usize) -> Vec3 {
    let f = |i: usize| f32::from_bits(ARM[src][k][j][i].load(Ordering::Relaxed));
    Vec3::new(f(0), f(1), f(2))
}

/// How the skeleton's axes go to the world and to the camera, at the key press.
#[derive(Clone, Copy)]
pub struct Frames {
    pub ped_at: Vec3,
    /// The ped's right, forward and up.
    pub ped_axes: [Vec3; 3],
    pub camera_at: Vec3,
}

/// One kind of place looked for.
#[derive(Clone, Copy)]
struct Want {
    /// 0 skeleton, 1 world, 2 camera.
    space: u8,
    /// 0 the game's, 1 the mod's.
    src: u8,
    arm: u8,
    joint: u8,
    at: [f32; 3],
    eps: f32,
    /// 0 a joint's place; else a turn ([`KIND`]), `joint` 0 the upper arm, 1 the forearm.
    kind: u8,
    /// For a turn (0.9.33: the whole of it must be there, not only its first three numbers):
    /// a matrix's second and third rows (or columns), or a quaternion's fourth number in
    /// `more[0][0]`.
    more: [[f32; 3]; 2],
}

const KIND: [&str; 7] = [
    "place",
    "skin matrix by rows",
    "skin matrix by columns",
    "bone matrix by rows",
    "bone matrix by columns",
    "skin quaternion",
    "bone quaternion",
];

/// `a` times `b` (x, y, z, w).
fn q_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// The rest turns of each arm's upper arm and forearm, read once per search.
#[derive(Clone, Copy)]
struct Rest([[[f32; 4]; 2]; 2]);

fn q_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn bones_n() -> usize {
    (BUFFER_LEN.load(Ordering::Relaxed) / 0x30).saturating_sub(1) / 2
}

fn read_rest() -> Option<Rest> {
    let skel = SKEL.load(Ordering::Relaxed);
    let n = bones_n();
    if skel == 0 || n == 0 {
        return None;
    }
    let ids: Vec<usize> = (0..2)
        .flat_map(|k| (0..2).map(move |b| BONES[k][b].load(Ordering::Relaxed) as usize))
        .collect();
    // SAFETY: the skeleton the pose detour noted; its data stays while the player lives.
    let q = unsafe { crate::pose::rest_turns(skel, n, &ids) }?;
    Some(Rest([[q[0], q[1]], [q[2], q[3]]]))
}

/// The mod's turn of arm `k`'s bone `b`, as it is in the bone buffer now.
fn mod_turn(k: usize, b: usize) -> Option<[f32; 4]> {
    let buf = BUFFER.load(Ordering::Relaxed);
    let n = bones_n();
    let bone = BONES[k][b].load(Ordering::Relaxed) as usize;
    if buf == 0 || n == 0 || bone >= n {
        return None;
    }
    let mut d = Vec::new();
    if copy(buf + (n + 1 + bone) * 0x30, 16, &mut d) != 16 {
        return None;
    }
    let f = |i: usize| f32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]);
    Some([f(0), f(1), f(2), f(3)])
}

/// The turn wants (0.9.32): for each arm's upper arm and forearm, as the game and as the mod
/// turned them, the first row and the first column of the skinning matrix's turn (the bone's
/// turn times its rest turn undone) and of the bone's own, in the skeleton's and the world's
/// axes. Three floats in a row find a matrix kept by rows or by columns.
fn turn_wants(fr: &Frames, rest: &Rest, v: &mut Vec<Want>) {
    use crate::head::rotate;
    let axes = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];
    for src in 0..2u8 {
        for arm in 0..2u8 {
            if NOTED.load(Ordering::Relaxed) & (1 << arm) == 0 {
                continue;
            }
            for bone in 0..2u8 {
                let (k, b) = (usize::from(arm), usize::from(bone));
                let q = if src == 0 {
                    [0, 1, 2, 3].map(|i| f32::from_bits(TURN[k][b][i].load(Ordering::Relaxed)))
                } else {
                    mod_turn(k, b).unwrap_or([0.0, 0.0, 0.0, 1.0])
                };
                let undo = q_conj(rest.0[k][b]);
                for skin in [true, false] {
                    let cols = axes.map(|e| rotate(q, if skin { rotate(undo, e) } else { e }));
                    for space in 0..2u8 {
                        let c = if space == 0 {
                            cols
                        } else {
                            cols.map(|p| {
                                fr.ped_axes[0] * p.x + fr.ped_axes[1] * p.y + fr.ped_axes[2] * p.z
                            })
                        };
                        let eps = if space == 0 { 0.004 } else { 0.012 };
                        let base = if skin { 1 } else { 3 };
                        let row = |i: usize| match i {
                            0 => [c[0].x, c[1].x, c[2].x],
                            1 => [c[0].y, c[1].y, c[2].y],
                            _ => [c[0].z, c[1].z, c[2].z],
                        };
                        let col = |i: usize| [c[i].x, c[i].y, c[i].z];
                        v.push(Want {
                            space,
                            src,
                            arm,
                            joint: bone,
                            at: row(0),
                            eps,
                            kind: base,
                            more: [row(1), row(2)],
                        });
                        v.push(Want {
                            space,
                            src,
                            arm,
                            joint: bone,
                            at: col(0),
                            eps,
                            kind: base + 1,
                            more: [col(1), col(2)],
                        });
                    }
                    // The same turn as a quaternion, with either sign (the skeleton's axes).
                    let t = if skin { q_mul(q, undo) } else { q };
                    for sign in [1.0f32, -1.0] {
                        v.push(Want {
                            space: 0,
                            src,
                            arm,
                            joint: bone,
                            at: [t[0] * sign, t[1] * sign, t[2] * sign],
                            // The game's breathes between its note and the copy read.
                            eps: if src == 0 { 0.004 } else { 0.002 },
                            kind: if skin { 5 } else { 6 },
                            more: [[t[3] * sign, 0.0, 0.0], [0.0; 3]],
                        });
                    }
                }
            }
        }
    }
}

const SPACE: [&str; 3] = ["skeleton", "world", "camera"];
const SRC: [&str; 2] = ["game", "mod"];
const ARMS: [&str; 2] = ["L", "R"];
const JOINT: [&str; JOINTS] = ["shoulder", "elbow", "wrist"];

/// Fills `v` with the wanted places (cleared first; its storage is kept).
fn wants(fr: &Frames, rest: Option<&Rest>, v: &mut Vec<Want>) {
    v.clear();
    if let Some(rest) = rest {
        turn_wants(fr, rest, v);
        return;
    }
    for src in 0..2u8 {
        for arm in 0..2u8 {
            if NOTED.load(Ordering::Relaxed) & (1 << arm) == 0 {
                continue;
            }
            for joint in 0..JOINTS as u8 {
                let p = arm_now(usize::from(src), usize::from(arm), usize::from(joint));
                let w =
                    fr.ped_at + fr.ped_axes[0] * p.x + fr.ped_axes[1] * p.y + fr.ped_axes[2] * p.z;
                let c = w - fr.camera_at;
                for (space, q, eps) in [(0u8, p, 0.003f32), (1, w, 0.03), (2, c, 0.03)] {
                    v.push(Want {
                        space,
                        src,
                        arm,
                        joint,
                        at: [q.x, q.y, q.z],
                        eps,
                        kind: 0,
                        more: [[0.0; 3]; 2],
                    });
                }
            }
        }
    }
}

/// One place found.
#[derive(Clone, Copy)]
struct Hit {
    want: usize,
    at: usize,
    /// 4: three floats in a row; 16: a matrix's translation by rows of four.
    step: u8,
    region: usize,
    region_len: usize,
}

/// Starts a search on a thread of its own, unless one is running or no arm was noted yet
/// (the arms must be posed by the mod: the hands test or VR). Returns what was done, for the log.
pub fn start(fr: Frames) -> &'static str {
    if NOTED.load(Ordering::Relaxed) == 0 {
        return "no arm posed by the mod yet: turn on the hands test (Ctrl+Num*) first";
    }
    if RUNNING.swap(true, Ordering::AcqRel) {
        return "a search is already running";
    }
    crate::pose::SIM_HOLD_US.store(viper_rt::sys::now_us().max(1), Ordering::Relaxed);
    let arg = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(fr)) as *mut c_void;
    // SAFETY: `run` takes the box back and only reads memory the OS says is there.
    if unsafe { viper_rt::sys::spawn_thread(run, arg) } {
        "started (some seconds)"
    } else {
        // SAFETY: the thread did not start, so the box is still ours.
        drop(unsafe { alloc::boxed::Box::from_raw(arg as *mut Frames) });
        crate::pose::SIM_HOLD_US.store(0, Ordering::Relaxed);
        RUNNING.store(false, Ordering::Release);
        "the thread did not start"
    }
}

/// The finished search's report, once (`None` while none is waiting).
pub fn take_report() -> Option<String> {
    let p = REPORT.swap(0, Ordering::AcqRel);
    if p == 0 {
        return None;
    }
    // SAFETY: made by `Box::into_raw` in `run`, taken once.
    Some(*unsafe { alloc::boxed::Box::from_raw(p as *mut String) })
}

/// Memory of the search itself, left out of the hits (its copies of the wanted places would
/// otherwise be found).
struct Own([(usize, usize); 6]);

impl Own {
    fn has(&self, at: usize) -> bool {
        self.0.iter().any(|&(lo, hi)| at >= lo && at < hi)
    }
}

fn span<T>(v: &[T], cap: usize) -> (usize, usize) {
    let lo = v.as_ptr() as usize;
    (lo, lo + cap * core::mem::size_of::<T>())
}

unsafe extern "system" fn run(arg: *mut c_void) -> u32 {
    // SAFETY: made by `start` from a `Box<Frames>`.
    let fr = *unsafe { alloc::boxed::Box::from_raw(arg as *mut Frames) };
    // Let the held hands settle into the bone buffer.
    viper_rt::sys::sleep_ms(500);
    let t0 = viper_rt::sys::now_us();
    let rest = read_rest();
    let mut wants_now: Vec<Want> = Vec::with_capacity(WANTS_MAX);
    wants(&fr, rest.as_ref(), &mut wants_now);
    let mut hits: Vec<Hit> = Vec::with_capacity(MAX_HITS);
    let mut grabs: Vec<Grab> = Vec::with_capacity(GRABS_MAX + NEAR_MAX);
    let mut counts: Vec<u32> = Vec::new();
    counts.resize(wants_now.len(), 0);
    let mut piece: Vec<f32> = Vec::new();
    piece.resize(PIECE / 4, 0.0);
    let arm_at = &ARM as *const _ as usize;
    let own = Own([
        span(&wants_now, wants_now.capacity()),
        span(&hits, MAX_HITS),
        span(&counts, counts.len()),
        span(&piece, piece.len()),
        // This DLL's statics (the noted arm and the pose's own notes).
        (arm_at.saturating_sub(4 << 20), arm_at + (4 << 20)),
        (0, 0),
    ]);
    let (mut regions, mut bytes) = (0u32, 0usize);
    let mut addr = 0x10000usize;
    while addr < 0x7FFF_FFFF_0000 {
        let Some(r) = viper_rt::sys::query(addr) else {
            break;
        };
        let next = r.base.saturating_add(r.size.max(0x1000));
        if next <= addr {
            break;
        }
        if r.readable() && r.writable() && !r.executable() && r.size <= MAX_REGION {
            // The game's arm moves a little (breathing): take its places again for each region,
            // in place, so the vector does not move.
            wants(&fr, rest.as_ref(), &mut wants_now);
            if wants_now.len() == counts.len() {
                read_and_search(
                    r.base,
                    r.size,
                    &mut wants_now,
                    Some((&fr, rest.as_ref())),
                    &mut hits,
                    &mut counts,
                    &mut piece,
                    &own,
                    Some(&mut grabs),
                );
                regions += 1;
                bytes += r.size;
            }
        }
        addr = next;
    }
    let mut report = describe(&fr, &wants_now, &hits, &counts, regions, bytes, t0);
    report.push_str(&dump(&wants_now, &hits));
    report.push_str(&dump_grabs(&grabs, &wants_now));
    report.push_str(&follow_up(&grabs, &wants_now));
    crate::pose::SIM_HOLD_US.store(0, Ordering::Relaxed);
    let p = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(report)) as usize;
    let old = REPORT.swap(p, Ordering::AcqRel);
    if old != 0 {
        // SAFETY: an untaken older report.
        drop(unsafe { alloc::boxed::Box::from_raw(old as *mut String) });
    }
    RUNNING.store(false, Ordering::Release);
    0
}

const PIECE: usize = 1 << 20;
/// The most wants a search takes.
const WANTS_MAX: usize = 128;

type Rpm = unsafe extern "system" fn(*mut c_void, usize, *mut u8, usize, *mut usize) -> i32;
type Me = unsafe extern "system" fn() -> *mut c_void;

fn reader() -> Option<(Rpm, Me)> {
    let (Some(rpm), Some(me)) = (
        crate::pose::kernel_proc("ReadProcessMemory"),
        crate::pose::kernel_proc("GetCurrentProcess"),
    ) else {
        return None;
    };
    // SAFETY: the documented signatures.
    Some(unsafe {
        (
            core::mem::transmute::<_, Rpm>(rpm),
            core::mem::transmute::<_, Me>(me),
        )
    })
}

/// Copies `len` bytes at `at` into `out` (resized), page by page where a whole copy fails (pages
/// that cannot be read are left as zeros). Returns how many bytes were read.
fn copy(at: usize, len: usize, out: &mut Vec<u8>) -> usize {
    out.clear();
    out.resize(len, 0);
    let Some((rpm, me)) = reader() else {
        return 0;
    };
    let mut got = 0usize;
    // SAFETY: our own buffer of `len` bytes; the OS checks the source.
    if unsafe { rpm(me(), at, out.as_mut_ptr(), len, &mut got) } != 0 && got == len {
        return len;
    }
    let mut total = 0usize;
    let mut off = 0usize;
    while off < len {
        let n = (0x1000 - (at + off) % 0x1000).min(len - off);
        let mut g = 0usize;
        // SAFETY: as above, inside our buffer.
        if unsafe { rpm(me(), at + off, out.as_mut_ptr().add(off), n, &mut g) } != 0 {
            total += g;
        }
        off += n;
    }
    total
}

/// A window of memory round a skinning matrix with the mod's forearm, kept from the very copy
/// it was found in (the palettes live in per-frame memory that is written over within a few
/// frames), with the bone buffer as it was right then (0.9.34).
struct Grab {
    at: usize,
    hit: usize,
    window: Vec<u8>,
    bones: Vec<u8>,
    /// `Some`: not a palette but the surroundings of a place where the game's turn of an arm
    /// bone was found as a quaternion (0.9.35), with the want it is of.
    near: Option<usize>,
}

/// The most surroundings of the game's turns kept.
const NEAR_MAX: usize = 40;

const GRABS_MAX: usize = 4;
const GRAB_BEFORE: usize = 0x6000;
const GRAB_AFTER: usize = 0xC000;

/// Copies the region in pieces with `ReadProcessMemory` (a page gone in the meantime makes the
/// copy fail instead of faulting) and looks through each piece; pieces overlap by 48 bytes so
/// that a matrix's translation across a seam is still seen. Hits in the search's own memory are
/// dropped.
#[allow(clippy::too_many_arguments)]
fn read_and_search(
    base: usize,
    len: usize,
    wants: &mut Vec<Want>,
    again: Option<(&Frames, Option<&Rest>)>,
    hits: &mut Vec<Hit>,
    counts: &mut [u32],
    buf: &mut [f32],
    own: &Own,
    mut grabs: Option<&mut Vec<Grab>>,
) {
    let Some((rpm, me)) = reader() else {
        return;
    };
    const OVERLAP: usize = 48;
    let mut off = 0usize;
    while off < len {
        let want = (len - off).min(PIECE);
        // The game's arm breathes, and a big region takes seconds: take its turns again for
        // each piece (0.9.36; in place, the vector keeps its storage and its length).
        if let Some((fr, rest)) = again {
            let n = wants.len();
            self::wants(fr, rest, wants);
            if wants.len() != n {
                return;
            }
        }
        let mut got = 0usize;
        // SAFETY: our own buffer of `PIECE` bytes; the OS checks the source.
        let ok = unsafe {
            rpm(
                me(),
                base + off,
                buf.as_mut_ptr() as *mut u8,
                want,
                &mut got,
            )
        };
        if ok != 0 && got >= 12 {
            let before = hits.len();
            let mut local = [0u32; WANTS_MAX];
            let n = counts.len().min(local.len());
            // SAFETY: `got` bytes of our own buffer were written.
            unsafe { search(buf.as_ptr() as usize, got, wants, hits, &mut local[..n]) };
            let mut i = before;
            while i < hits.len() {
                let at = hits[i].at - buf.as_ptr() as usize + base + off;
                if own.has(at) {
                    local[hits[i].want] -= 1;
                    hits.swap_remove(i);
                    continue;
                }
                hits[i].at = at;
                hits[i].region = base;
                hits[i].region_len = len;
                i += 1;
            }
            if let Some(g) = grabs.as_deref_mut() {
                for h in &hits[before..] {
                    let w = &wants[h.want];
                    let palette = w.src == 1 && w.space == 0 && w.joint == 1 && w.kind == 1;
                    let piece_at = base + off;
                    if w.src == 0 && w.kind == 6 {
                        if g.iter().filter(|x| x.near.is_some()).count() < NEAR_MAX {
                            let lo = h.at.saturating_sub(0x30).max(piece_at);
                            let hi = (h.at + 0x60).min(piece_at + got);
                            // SAFETY: `lo..hi` is inside the `got` bytes of our own buffer.
                            let window = unsafe {
                                core::slice::from_raw_parts(
                                    (buf.as_ptr() as *const u8).add(lo - piece_at),
                                    hi - lo,
                                )
                            }
                            .to_vec();
                            g.push(Grab {
                                at: lo,
                                hit: h.at,
                                window,
                                bones: Vec::new(),
                                near: Some(h.want),
                            });
                        }
                        continue;
                    }
                    if !palette
                        || g.iter().filter(|x| x.near.is_none()).count() >= GRABS_MAX
                        || g.iter()
                            .any(|x| x.near.is_none() && x.hit.abs_diff(h.at) < GRAB_AFTER)
                    {
                        continue;
                    }
                    let lo = h.at.saturating_sub(GRAB_BEFORE).max(piece_at);
                    let hi = (h.at + GRAB_AFTER).min(piece_at + got);
                    // SAFETY: `lo..hi` is inside the `got` bytes of our own buffer.
                    let window = unsafe {
                        core::slice::from_raw_parts(
                            (buf.as_ptr() as *const u8).add(lo - piece_at),
                            hi - lo,
                        )
                    }
                    .to_vec();
                    let mut bones = Vec::new();
                    copy(
                        BUFFER.load(Ordering::Relaxed),
                        BUFFER_LEN.load(Ordering::Relaxed),
                        &mut bones,
                    );
                    g.push(Grab {
                        at: lo,
                        hit: h.at,
                        window,
                        bones,
                        near: None,
                    });
                }
            }
            // Places past the kept hits cannot be checked: count them as they are.
            for (c, l) in counts.iter_mut().zip(local.iter()) {
                *c += *l;
            }
        }
        if want < PIECE {
            break;
        }
        off += PIECE - OVERLAP;
    }
}

/// Writes the regions (up to [`MAX_DUMPS`], each up to [`MAX_DUMP_LEN`]) where the game's elbow
/// or wrist was found in the skeleton's axes outside the bone buffer, and the skeleton, its data
/// and the bone buffer, to [`DUMP_DIR`]. Returns the lines for the log.
fn dump(wants: &[Want], hits: &[Hit]) -> String {
    let mut s = String::new();
    let dir = WidePath::join(&[], DUMP_DIR);
    if !viper_rt::sys::create_dir(&dir) {
        s.push_str(&format!("\nvr scan: dump folder not made: {DUMP_DIR}"));
        return s;
    }
    let buf = BUFFER.load(Ordering::Relaxed);
    let buf_len = BUFFER_LEN.load(Ordering::Relaxed);
    let mut data = Vec::new();
    let mut write = |name: &str, at: usize, len: usize, s: &mut String| {
        let got = copy(at, len, &mut data);
        let path = WidePath::join(&[dir.units()], &format!("\\{name}"));
        let ok = got > 0 && viper_rt::sys::write_file_atomic(&path, &data);
        s.push_str(&format!(
            "\nvr scan: dump {name}: 0x{at:x}, {len} bytes, {got} read, {}",
            if ok { "written" } else { "NOT written" }
        ));
    };
    let mut done: Vec<usize> = Vec::new();
    for h in hits {
        let w = &wants[h.want];
        if w.src != 0 || (w.kind == 0 && (w.space != 0 || w.joint == 0)) {
            continue;
        }
        if h.at >= buf && h.at < buf + buf_len {
            continue;
        }
        if h.region_len > MAX_DUMP_LEN || done.contains(&h.region) || done.len() >= MAX_DUMPS {
            continue;
        }
        done.push(h.region);
        write(
            &format!("region-{:x}.bin", h.region),
            h.region,
            h.region_len,
            &mut s,
        );
    }
    let skel = SKEL.load(Ordering::Relaxed);
    if skel != 0 {
        write("skeleton.bin", skel, 0x300, &mut s);
        let mut p = [0u8; 8];
        let mut d = Vec::new();
        if copy(skel + 0x18, 8, &mut d) == 8 {
            p.copy_from_slice(&d);
            let at = usize::from_le_bytes(p);
            if at != 0 {
                write("skeleton-data.bin", at, 0x400, &mut s);
            }
        }
    }
    if buf != 0 {
        write("bone-buffer.bin", buf, buf_len, &mut s);
    }
    s
}

/// Writes the palette windows with their bone buffers, the skeleton's rest pose (per bone: the
/// turn's four numbers, the place's three and 1.0, or eight zeros where it is not known) and
/// tells the arms' turns and places, for working out off line which bone each matrix of a
/// palette is and which of them do not come from the bone buffer.
fn dump_grabs(grabs: &[Grab], wants: &[Want]) -> String {
    let mut s = String::new();
    let buf = BUFFER.load(Ordering::Relaxed);
    let buf_end = buf + BUFFER_LEN.load(Ordering::Relaxed);
    for g in grabs {
        let Some(wi) = g.near else { continue };
        let w = &wants[wi.min(wants.len() - 1)];
        let floats: Vec<String> = g
            .window
            .chunks_exact(4)
            .map(|c| format!("{:.3}", f32::from_le_bytes([c[0], c[1], c[2], c[3]])))
            .collect();
        s.push_str(&format!(
            "\nvr scan: the game's {} {} turn at 0x{:x}{}; floats from 0x{:x}: {}",
            ARMS[usize::from(w.arm).min(1)],
            ["upper arm", "forearm"][usize::from(w.joint).min(1)],
            g.hit,
            if g.hit >= buf && g.hit < buf_end {
                format!(" = the player's bone buffer +0x{:x}", g.hit - buf)
            } else {
                String::new()
            },
            g.at,
            floats.join(" ")
        ));
    }
    let dir = WidePath::join(&[], DUMP_DIR);
    let write = |name: &str, data: &[u8], note: &str, s: &mut String| {
        let path = WidePath::join(&[dir.units()], &format!("\\{name}"));
        let ok = !data.is_empty() && viper_rt::sys::write_file_atomic(&path, data);
        s.push_str(&format!(
            "\nvr scan: dump {name}: {} bytes{note}, {}",
            data.len(),
            if ok { "written" } else { "NOT written" }
        ));
    };
    for (i, g) in grabs.iter().filter(|g| g.near.is_none()).enumerate() {
        write(
            &format!("palette-{i}.bin"),
            &g.window,
            &format!(
                " from 0x{:x} (the forearm's matrix at +0x{:x})",
                g.at,
                g.hit - g.at
            ),
            &mut s,
        );
        write(&format!("palette-{i}-bones.bin"), &g.bones, "", &mut s);
    }
    let (skel, n) = (SKEL.load(Ordering::Relaxed), bones_n());
    if skel != 0 && n != 0 {
        // SAFETY: the skeleton the pose detour noted.
        if let Some(rest) = unsafe { crate::pose::rest_objects(skel, n) } {
            let mut data = Vec::with_capacity(rest.len() * 32);
            for x in &rest {
                let f: [f32; 8] = match x {
                    Some(x) => [x.q[0], x.q[1], x.q[2], x.q[3], x.t.x, x.t.y, x.t.z, 1.0],
                    None => [0.0; 8],
                };
                for v in f {
                    data.extend_from_slice(&v.to_le_bytes());
                }
            }
            write(
                "rest-objects.bin",
                &data,
                &format!(" ({} bones)", rest.len()),
                &mut s,
            );
        }
    }
    for k in 0..2 {
        if NOTED.load(Ordering::Relaxed) & (1 << k) == 0 {
            continue;
        }
        let q =
            |b: usize| [0, 1, 2, 3].map(|i| f32::from_bits(TURN[k][b][i].load(Ordering::Relaxed)));
        s.push_str(&format!(
            "\nvr scan: arm {}: the game's upper arm turn {:?} forearm turn {:?} shoulder {:?} elbow {:?} wrist {:?}; the mod's elbow {:?} wrist {:?}",
            ARMS[k],
            q(0),
            q(1),
            arm_now(0, k, 0),
            arm_now(0, k, 1),
            arm_now(0, k, 2),
            arm_now(1, k, 1),
            arm_now(1, k, 2)
        ));
    }
    s
}

/// Looks at a kept place of the game's turn this many times, [`FOLLOW_GAP_MS`] apart.
const FOLLOW_LOOKS: u32 = 3;
const FOLLOW_GAP_MS: u32 = 150;
/// The most places whose surroundings are written, and how far to each side.
const NEAR_DUMPS: usize = 3;
const NEAR_SPAN: usize = 0x8000;
/// The most places watched for their writers, and how long each.
const FOLLOW_WATCHES: usize = 2;
const FOLLOW_WATCH_MS: u32 = 3000;

fn game_turn(k: usize, b: usize) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| f32::from_bits(TURN[k.min(1)][b.min(1)][i].load(Ordering::Relaxed)))
}

/// The four floats at `at`, read as the search reads.
fn turn_at(at: usize) -> Option<[f32; 4]> {
    let mut d = Vec::new();
    if copy(at, 16, &mut d) != 16 {
        return None;
    }
    Some(
        [0, 1, 2, 3]
            .map(|i| f32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]])),
    )
}

/// Are `a` and `b` the same turn within `eps` (a quaternion and its negative are one turn)?
fn same_turn(a: [f32; 4], b: [f32; 4], eps: f32) -> bool {
    let dot: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    (0..4).all(|i| (a[i] - sign * b[i]).abs() <= eps)
}

/// A kept place of the game's turn, looked at again after the search.
struct Follow {
    hit: usize,
    arm: usize,
    bone: usize,
    region: usize,
    region_len: usize,
    seen: u32,
}

/// The follow-up (0.9.36). busca6 found the game's own turn of the arms' bones (the idle
/// pose, before the mod's write) in rows of 0x40 bytes per bone (a turn, a place, a turn, a
/// place) on the heap and on worker stacks. For each such place: is it still the game's turn a
/// moment later (a store that lives, not a leftover)? The surroundings of those that are go to
/// files (`near-N.bin`), and the writers of the first ones are caught with the hardware watch
/// ([`crate::watch`], writes only, a band wide enough for the breathing).
fn follow_up(grabs: &[Grab], wants: &[Want]) -> String {
    let mut s = String::new();
    if wants.is_empty() {
        return s;
    }
    let mut c: Vec<Follow> = Vec::new();
    for g in grabs {
        let Some(wi) = g.near else { continue };
        if c.iter().any(|x| x.hit == g.hit) {
            continue;
        }
        let w = &wants[wi.min(wants.len() - 1)];
        let (region, region_len) = viper_rt::sys::query(g.hit)
            .map(|r| (r.base, r.size))
            .unwrap_or((0, 0));
        c.push(Follow {
            hit: g.hit,
            arm: usize::from(w.arm).min(1),
            bone: usize::from(w.joint).min(1),
            region,
            region_len,
            seen: 0,
        });
    }
    if c.is_empty() {
        s.push_str("\nvr scan: follow: no place of the game's turn was kept");
        return s;
    }
    for look in 0..FOLLOW_LOOKS {
        if look > 0 {
            viper_rt::sys::sleep_ms(FOLLOW_GAP_MS);
        }
        for x in c.iter_mut() {
            if turn_at(x.hit).is_some_and(|q| same_turn(q, game_turn(x.arm, x.bone), 0.02)) {
                x.seen += 1;
            }
        }
    }
    for x in &c {
        s.push_str(&format!(
            "\nvr scan: follow: the game's {} {} turn at 0x{:x} (a run of 0x{:x} bytes from 0x{:x}): still its turn in {} of {} looks; there now {:?}, the game's now {:?}",
            ARMS[x.arm],
            ["upper arm", "forearm"][x.bone],
            x.hit,
            x.region_len,
            x.region,
            x.seen,
            FOLLOW_LOOKS,
            turn_at(x.hit),
            game_turn(x.arm, x.bone)
        ));
    }
    // The stores that live; worker stacks (runs of 256 KB to 512 KB, where the pose detour's
    // own copies were, 0.9.31) last, upper arms first.
    let mut live: Vec<&Follow> = c.iter().filter(|x| x.seen == FOLLOW_LOOKS).collect();
    let stack = |x: &Follow| (0x40000..=0x80000).contains(&x.region_len);
    live.sort_by_key(|x| (stack(x), x.bone, x.hit));
    let dir = WidePath::join(&[], DUMP_DIR);
    for (i, x) in live.iter().take(NEAR_DUMPS).enumerate() {
        let lo = x.hit.saturating_sub(NEAR_SPAN).max(x.region);
        let hi = (x.hit + NEAR_SPAN).min(x.region + x.region_len).max(lo);
        let mut data = Vec::new();
        let got = copy(lo, hi - lo, &mut data);
        let name = format!("near-{i}.bin");
        let path = WidePath::join(&[dir.units()], &format!("\\{name}"));
        let ok = got != 0 && viper_rt::sys::write_file_atomic(&path, &data);
        s.push_str(&format!(
            "\nvr scan: dump {name}: {} bytes ({got} read) from 0x{lo:x} (the {} {} turn at +0x{:x}), {}",
            data.len(),
            ARMS[x.arm],
            ["upper arm", "forearm"][x.bone],
            x.hit - lo,
            if ok { "written" } else { "NOT written" }
        ));
    }
    let base = viper_rt::hooks::game_base();
    let game = (base, base + viper_rt::hooks::game_size());
    for x in live.iter().filter(|x| !stack(x)).take(FOLLOW_WATCHES) {
        let Some(q) = turn_at(x.hit) else { continue };
        // The trap is on the third float; the handler checks the first three.
        crate::watch::want_within(Some((x.hit, [q[0], q[1], q[2]])), game, 0.05);
        // SAFETY: an experiment the player starts; see watch.rs (writes only with a filter).
        match unsafe { crate::watch::set(Some(x.hit + 8)) } {
            Ok(n) => {
                for _ in 0..FOLLOW_WATCH_MS / 50 {
                    viper_rt::sys::sleep_ms(50);
                    if let Some(q) = turn_at(x.hit) {
                        crate::watch::want_within(Some((x.hit, [q[0], q[1], q[2]])), game, 0.05);
                    }
                }
                // SAFETY: clears what `set(Some)` set.
                let off = unsafe { crate::watch::set(None) };
                s.push_str(&format!(
                    "\nvr scan: watch on the {} {} turn at 0x{:x} ({n} threads, off {off:?}): writes of the turn {}; game base {base:#x}; {}",
                    ARMS[x.arm],
                    ["upper arm", "forearm"][x.bone],
                    x.hit,
                    crate::watch::wanted(),
                    crate::watch::report(base)
                ));
            }
            Err(e) => s.push_str(&format!("\nvr scan: watch not set at 0x{:x}: {e}", x.hit)),
        }
        crate::watch::want(None, game);
    }
    s
}

/// Looks through `[base, base + len)` for every wanted place.
///
/// # Safety
/// The range must be readable for the length of the call.
unsafe fn search(base: usize, len: usize, wants: &[Want], hits: &mut Vec<Hit>, counts: &mut [u32]) {
    let (lo, hi) = wants.iter().fold((f32::MAX, f32::MIN), |(lo, hi), w| {
        (lo.min(w.at[0] - w.eps), hi.max(w.at[0] + w.eps))
    });
    let n = len / 4;
    let p = base as *const f32;
    for i in 0..n {
        // SAFETY: inside the region.
        let x = unsafe { core::ptr::read_volatile(p.add(i)) };
        // Zeroed memory and small integers read as floats next to zero: with the turns' wants
        // (0.9.32) zero is inside `lo..hi`, and looking at every want for each of them would
        // take many minutes. A want whose first number is that near zero is not found.
        if !(x >= lo && x <= hi) || x.abs() < 0.002 {
            continue;
        }
        for (wi, w) in wants.iter().enumerate() {
            if (x - w.at[0]).abs() > w.eps {
                continue;
            }
            if w.kind != 0 {
                // A turn: all of it must be there.
                // SAFETY: `turn_there` reads inside the region only.
                if let Some(step) = unsafe { turn_there(p, i, n, w) } {
                    counts[wi] += 1;
                    if hits.len() < hits.capacity().min(MAX_HITS) {
                        hits.push(Hit {
                            want: wi,
                            at: base + i * 4,
                            step,
                            region: base,
                            region_len: len,
                        });
                    }
                }
                continue;
            }
            for step in [1usize, 4] {
                if i + 2 * step >= n {
                    continue;
                }
                // SAFETY: inside the region.
                let (y, z) = unsafe {
                    (
                        core::ptr::read_volatile(p.add(i + step)),
                        core::ptr::read_volatile(p.add(i + 2 * step)),
                    )
                };
                if (y - w.at[1]).abs() <= w.eps && (z - w.at[2]).abs() <= w.eps {
                    counts[wi] += 1;
                    if hits.len() < hits.capacity().min(MAX_HITS) {
                        hits.push(Hit {
                            want: wi,
                            at: base + i * 4,
                            step: (step * 4) as u8,
                            region: base,
                            region_len: len,
                        });
                    }
                }
            }
        }
    }
}

/// Is the whole of turn `w` at float `i` of the `n` at `p` (its first number is already known to
/// be)? A matrix: three numbers in a row, then its other two rows (or columns) three or four
/// floats on; returns 12 or 16 (the bytes from one to the next). A quaternion: four numbers in
/// a row; returns 4.
///
/// # Safety
/// `p` must be readable for `n` floats.
unsafe fn turn_there(p: *const f32, i: usize, n: usize, w: &Want) -> Option<u8> {
    let at = |j: usize| -> f32 {
        if j < n {
            // SAFETY: inside the region.
            unsafe { core::ptr::read_volatile(p.add(j)) }
        } else {
            f32::NAN
        }
    };
    let near = |j: usize, v: &[f32; 3]| (0..3).all(|c| (at(j + c) - v[c]).abs() <= w.eps);
    if !near(i, &w.at) {
        return None;
    }
    if w.kind >= 5 {
        return ((at(i + 3) - w.more[0][0]).abs() <= w.eps).then_some(4);
    }
    [3usize, 4]
        .into_iter()
        .find(|&s| near(i + s, &w.more[0]) && near(i + 2 * s, &w.more[1]))
        .map(|s| (s * 4) as u8)
}

fn describe(
    fr: &Frames,
    wants: &[Want],
    hits: &[Hit],
    counts: &[u32],
    regions: u32,
    bytes: usize,
    t0: u64,
) -> String {
    let buf = BUFFER.load(Ordering::Relaxed);
    let buf_end = buf + BUFFER_LEN.load(Ordering::Relaxed);
    let mut s = format!(
        "vr scan: done in {} ms, {} regions, {} MB; ped at [{:.2}, {:.2}, {:.2}], camera at [{:.2}, {:.2}, {:.2}]; bone buffer 0x{:x}..0x{:x}",
        (viper_rt::sys::now_us().saturating_sub(t0)) / 1000,
        regions,
        bytes >> 20,
        fr.ped_at.x,
        fr.ped_at.y,
        fr.ped_at.z,
        fr.camera_at.x,
        fr.camera_at.y,
        fr.camera_at.z,
        buf,
        buf_end
    );
    let b = |k: usize, i: usize| BONES[k][i].load(Ordering::Relaxed);
    s.push_str(&format!(
        "\nvr scan: skeleton 0x{:x}; bones L upper {} fore {} hand {}, R upper {} fore {} hand {}; hands held still while searching",
        SKEL.load(Ordering::Relaxed),
        b(0, 0),
        b(0, 1),
        b(0, 2),
        b(1, 0),
        b(1, 1),
        b(1, 2)
    ));
    for (wi, w) in wants.iter().enumerate() {
        s.push_str(&format!(
            "\nvr scan: {} {} {} {} {} [{:.3}, {:.3}, {:.3}]: {} places",
            SRC[usize::from(w.src)],
            ARMS[usize::from(w.arm)],
            if w.kind == 0 {
                JOINT[usize::from(w.joint)]
            } else {
                ["upper arm", "forearm"][usize::from(w.joint).min(1)]
            },
            KIND[usize::from(w.kind).min(6)],
            SPACE[usize::from(w.space)],
            w.at[0],
            w.at[1],
            w.at[2],
            counts[wi]
        ));
        for h in hits.iter().filter(|h| h.want == wi).take(MAX_TOLD) {
            let mine = h.at >= buf && h.at < buf_end;
            s.push_str(&format!(
                "\nvr scan:   0x{:x} (step {}, region 0x{:x} +0x{:x} of {} KB){}",
                h.at,
                h.step,
                h.region,
                h.at - h.region,
                h.region_len >> 10,
                if mine {
                    format!(" = the player's bone buffer +0x{:x}", h.at - buf)
                } else {
                    String::new()
                }
            ));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_and_its_negative_are_one() {
        let q = [0.19, -0.232, -0.682, -0.667];
        assert!(same_turn(q, [-0.186, 0.241, 0.675, 0.672], 0.02));
        assert!(same_turn(q, q, 0.0));
        assert!(!same_turn(q, [0.167, -0.605, -0.088, -0.774], 0.02));
    }

    #[test]
    fn finds_whole_turns_only() {
        let mut mem = [0.0f32; 64];
        // A matrix by rows of four at 4 (with a fourth number in each row), its first row alone
        // at 30, a quaternion at 40 and its first three numbers alone at 50.
        let rows = [[0.6, 0.8, 0.01], [-0.8, 0.6, 0.02], [0.01, -0.02, 1.0]];
        for (r, row) in rows.iter().enumerate() {
            mem[4 + 4 * r..4 + 4 * r + 3].copy_from_slice(row);
            mem[4 + 4 * r + 3] = 7.0;
        }
        mem[30..33].copy_from_slice(&rows[0]);
        mem[40..44].copy_from_slice(&[0.1, 0.2, 0.3, 0.9]);
        mem[50..53].copy_from_slice(&[0.1, 0.2, 0.3]);
        let want = |at, more, kind| Want {
            space: 0,
            src: 0,
            arm: 0,
            joint: 1,
            at,
            eps: 0.004,
            kind,
            more,
        };
        let w = [
            want(rows[0], [rows[1], rows[2]], 1),
            want([0.1, 0.2, 0.3], [[0.9, 0.0, 0.0], [0.0; 3]], 5),
        ];
        let (mut hits, mut counts) = (Vec::with_capacity(16), [0u32; 2]);
        unsafe { search(mem.as_ptr() as usize, 64 * 4, &w, &mut hits, &mut counts) };
        assert_eq!(counts, [1, 1]);
        let at = |i: usize| mem.as_ptr() as usize + i * 4;
        assert_eq!((hits[0].at, hits[0].step), (at(4), 16));
        assert_eq!((hits[1].at, hits[1].step), (at(40), 4));
        // The turn of a quaternion and of its matrix agree (x, y, z, w).
        let q = q_mul([0.0, 0.0, 0.70710678, 0.70710678], [0.0, 0.0, 0.0, 1.0]);
        let v = crate::head::rotate(q, Vec3::new(1.0, 0.0, 0.0));
        assert!((v.y - 1.0).abs() < 1e-5 && v.x.abs() < 1e-5);
    }

    #[test]
    fn finds_rows_and_matrix_columns() {
        let mut mem = [0.0f32; 64];
        // Three in a row at 10, a 3x4 matrix's translation (rows of four) at 33, 37, 41.
        mem[10..13].copy_from_slice(&[0.25, -0.5, 1.0]);
        mem[33] = 0.25;
        mem[37] = -0.5;
        mem[41] = 1.0;
        let w = [Want {
            space: 0,
            src: 0,
            arm: 0,
            joint: 1,
            at: [0.25, -0.5, 1.0],
            eps: 0.001,
            kind: 0,
            more: [[0.0; 3]; 2],
        }];
        let (mut hits, mut counts) = (Vec::with_capacity(16), [0u32]);
        unsafe {
            search(
                mem.as_ptr() as usize,
                mem.len() * 4,
                &w,
                &mut hits,
                &mut counts,
            )
        };
        assert_eq!(counts[0], 2);
        let base = mem.as_ptr() as usize;
        assert!(hits.iter().any(|h| h.at == base + 40 && h.step == 4));
        assert!(hits.iter().any(|h| h.at == base + 132 && h.step == 16));
    }
}
