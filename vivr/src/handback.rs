//! The fingers and the gun's bone go back to the hand when the game takes them away.
//!
//! In some spells (one start in many, or after the player's things change) something of the game
//! runs after the pose and writes what hangs from a hand, the fingers and the gun's bone, where
//! its own hand is, by the hip. The arm's bones stay where this mod put them, so the skin was drawn
//! out from the wrist down to there and the gun was left behind, until the weapon was put away
//! (seen in the game 26-12-2026: 0 to 1 ms after the pose, 37 to 60 cm).
//!
//! [`keep`] (pose.rs, once the arms are written) keeps each hand's bones as written. [`look`],
//! called at what the game does next (the poses of others, the matrix of each weapon), finds them
//! gone while the forearm is still there, and writes them again.
//! Nothing is allocated or logged here but in [`tell`] and [`note`].

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper_rt::engine::{plausible, rd};
use viper_rt::layout::game::native_mesh as nm;
use viper_rt::math::Vec3;

use crate::grab::Cell;

const SIZE: usize = nm::TRANSFORM_V_SIZE;
type Raw = [u8; SIZE];
const MOST: usize = 96;
/// The forearm's bone still where it was written (m), and something of the hand this far off.
const SAME_M: f32 = 0.002;
const GONE_M: f32 = 0.03;
/// What was kept is good for this long.
const FRESH_US: u64 = 60_000;

#[derive(Clone, Copy)]
struct Hand {
    n: usize,
    /// The forearm's bone first (it is where it was, or the pose is another), then the hand's and
    /// those below it.
    bone: [u16; MOST],
    local: [Raw; MOST],
    object: [Raw; MOST],
}
struct Hands {
    skel: usize,
    buf: usize,
    bones: usize,
    us: u64,
    hand: [Hand; 2],
}
const EMPTY: Hand = Hand {
    n: 0,
    bone: [0; MOST],
    local: [[0; SIZE]; MOST],
    object: [[0; SIZE]; MOST],
};
static HANDS: Cell<Hands> = Cell::new(Hands {
    skel: 0,
    buf: 0,
    bones: 0,
    us: 0,
    hand: [EMPTY; 2],
});

static ON: AtomicBool = AtomicBool::new(true);
/// For tests: only counted for this long after the first time (ms).
static AFTER_MS: AtomicU32 = AtomicU32::new(0);
/// The player's pose is being made now (on any thread): its bones are half written.
static POSING: AtomicU32 = AtomicU32::new(0);
static FIRST_US: AtomicU64 = AtomicU64::new(0);
/// Per hand: times found gone, times written again, the most (mm); and where it was found.
static GONE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static BACK: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static MOST_MM: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static WHERE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static LOOKS: AtomicU32 = AtomicU32::new(0);
/// Of the last time found gone: how many of the hand's bones, and the first and last of them.
static WHICH: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub fn set(on: bool, after_s: f32) {
    ON.store(on, Ordering::Relaxed);
    AFTER_MS.store(
        (after_s.clamp(0.0, 600.0) * 1000.0) as u32,
        Ordering::Relaxed,
    );
}

/// Where a bone is, of its raw transform (the turn, then the place).
fn place(raw: &Raw) -> Vec3 {
    let v = |i: usize| f32::from_le_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
    Vec3::new(v(16), v(20), v(24))
}

/// Of those bones as kept and as they are: is the forearm there and something of the hand gone? How
/// far (m).
fn gone(kept: &[Raw], now: impl Fn(usize) -> Vec3) -> Option<f32> {
    let hand = (now(0) - place(kept.first()?)).length();
    if !(hand < SAME_M) {
        return None;
    }
    let most = (1..kept.len())
        .map(|i| (now(i) - place(&kept[i])).length())
        .fold(0.0f32, |a, b| {
            if b.is_finite() {
                a.max(b)
            } else {
                f32::INFINITY
            }
        });
    (most > GONE_M).then_some(most)
}

/// Around the player's pose, the game's part and this mod's.
pub fn posing(on: bool) {
    if on {
        POSING.fetch_add(1, Ordering::SeqCst);
    } else {
        POSING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// For tests: takes what hangs from the right hand this far down (m, f32 bits; 0: never), as the
/// game does in its bad spells.
static STEAL: AtomicU32 = AtomicU32::new(0);
pub fn set_steal(m: f32) {
    STEAL.store(m.to_bits(), Ordering::Relaxed);
}
/// # Safety
/// As [`look`], right after the player's pose.
pub unsafe fn steal() {
    let down = f32::from_bits(STEAL.load(Ordering::Relaxed));
    if down <= 0.0 {
        return;
    }
    HANDS.with(|h| {
        if h.skel == 0
            || viper_rt::sys::now_us().saturating_sub(h.us) > FRESH_US
            || rd::<usize>(h.skel + nm::SKEL_BUFFER) != h.buf
        {
            return;
        }
        for i in 1..h.hand[1].n {
            let z = h.buf + (h.bones + 1 + usize::from(h.hand[1].bone[i])) * SIZE + 24;
            (z as *mut f32).write_unaligned(rd::<f32>(z) - down);
        }
    });
}

/// The hands as this mod has just written them: per hand, the forearm's bone, the hand's and those below it.
///
/// # Safety
/// `buf` is the skeleton's buffer, of `bones` bones.
pub unsafe fn keep(
    now: u64,
    skel: usize,
    buf: usize,
    bones: usize,
    hands: [Option<(u16, u16, &[u16])>; 2],
) {
    HANDS.with(|h| {
        (h.skel, h.buf, h.bones, h.us) = (skel, buf, bones, now);
        for (k, give) in hands.iter().enumerate() {
            let kept = &mut h.hand[k];
            kept.n = 0;
            let Some((fore, hand, below)) = give else {
                continue;
            };
            for b in [fore, hand]
                .into_iter()
                .chain(below.iter().filter(|b| *b != hand))
            {
                let i = kept.n;
                if usize::from(*b) >= bones || i >= MOST {
                    continue;
                }
                kept.bone[i] = *b;
                kept.local[i] = rd(buf + usize::from(*b) * SIZE);
                kept.object[i] = rd(buf + (bones + 1 + usize::from(*b)) * SIZE);
                kept.n += 1;
            }
        }
    });
}

/// Something of the game has run since the pose (`at`: 1 another's pose, 2 a weapon's matrix).
///
/// # Safety
/// On the game's threads, while the player's skeleton lives.
pub unsafe fn look(at: u32) {
    if !ON.load(Ordering::Relaxed) || POSING.load(Ordering::SeqCst) != 0 {
        return;
    }
    HANDS.with(|h| {
        if h.skel == 0 || !plausible(h.skel) {
            return;
        }
        let now = viper_rt::sys::now_us();
        if now.saturating_sub(h.us) > FRESH_US
            || rd::<usize>(h.skel + nm::SKEL_BUFFER) != h.buf
            || rd::<u32>(h.skel + nm::SKEL_ACTIVE_BONES) as usize != h.bones
        {
            return;
        }
        LOOKS.fetch_add(1, Ordering::Relaxed);
        for (k, hand) in h.hand.iter().enumerate() {
            let object = |i: usize| h.buf + (h.bones + 1 + usize::from(hand.bone[i])) * SIZE;
            let Some(far) = gone(&hand.object[..hand.n], |i| place(&rd::<Raw>(object(i)))) else {
                continue;
            };
            if POSING.load(Ordering::SeqCst) != 0 {
                return;
            }
            GONE[k].fetch_add(1, Ordering::Relaxed);
            let mut which = (0u64, 0u64, 0u64);
            for i in 1..hand.n {
                if !((place(&rd::<Raw>(object(i))) - place(&hand.object[i])).length() < GONE_M) {
                    let b = u64::from(hand.bone[i]);
                    which = (which.0 + 1, if which.0 == 0 { b } else { which.1 }, b);
                }
            }
            WHICH[k].store(
                which.0 << 40 | which.1 << 20 | which.2 | (hand.n as u64) << 52,
                Ordering::Relaxed,
            );
            MOST_MM[k].fetch_max((far.min(60.0) * 1000.0) as u32, Ordering::Relaxed);
            WHERE[k].fetch_or(1 << at, Ordering::Relaxed);
            let first = FIRST_US
                .compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed)
                .unwrap_or_else(|f| f);
            let first = if first == 0 { now } else { first };
            if now.saturating_sub(first) < u64::from(AFTER_MS.load(Ordering::Relaxed)) * 1000 {
                continue;
            }
            // (Begun meanwhile: what was seen may be that.)
            if POSING.load(Ordering::SeqCst) != 0 {
                return;
            }
            for i in 1..hand.n {
                (object(i) as *mut Raw).write_unaligned(hand.object[i]);
                ((h.buf + usize::from(hand.bone[i]) * SIZE) as *mut Raw)
                    .write_unaligned(hand.local[i]);
            }
            BACK[k].fetch_add(1, Ordering::Relaxed);
        }
    });
}

/// For the log, from the home thread: when it starts, and how it goes at most every 5 s.
pub fn tell() {
    static TOLD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    static TOLD_US: AtomicU64 = AtomicU64::new(0);
    static LINES: AtomicU32 = AtomicU32::new(0);
    let now = viper_rt::sys::now_us();
    let gone = [0, 1].map(|k: usize| GONE[k].load(Ordering::Relaxed));
    static HOW: AtomicU32 = AtomicU32::new(0);
    // (Once: that it looks at all.)
    if HOW.fetch_add(1, Ordering::Relaxed) == 400 {
        viper::log!("vr hands: watched{}", note());
    }
    let new = (0..2).any(|k| gone[k] != TOLD[k].load(Ordering::Relaxed));
    let last = TOLD_US.load(Ordering::Relaxed);
    if !new
        || (last != 0 && now.saturating_sub(last) < 5_000_000)
        || LINES.fetch_add(1, Ordering::Relaxed) >= 60
    {
        return;
    }
    TOLD_US.store(now, Ordering::Relaxed);
    for k in 0..2 {
        TOLD[k].store(gone[k], Ordering::Relaxed);
    }
    viper::log!(
        "vr hands: the game took what hangs from a hand away after the pose{}",
        note()
    );
}

pub fn note() -> String {
    let which = |k: usize| {
        let w = WHICH[k].load(Ordering::Relaxed);
        alloc::format!(
            "{} of {} ({}..{})",
            w >> 40 & 0xFFF,
            w >> 52,
            w >> 20 & 0xF_FFFF,
            w & 0xF_FFFF
        )
    };
    let l = |a: &AtomicU32| a.load(Ordering::Relaxed);
    alloc::format!(
        " | fingers taken from the hand after the pose ({}): L {} times, put back {}, most {} mm, at {:#x}; R {} times, put back {}, most {} mm, at {:#x}; {} looks ({} open); the last time (gone of the hand's bones, first..last): L {} R {}",
        if ON.load(Ordering::Relaxed) { "on" } else { "off" },
        l(&GONE[0]), l(&BACK[0]), l(&MOST_MM[0]), l(&WHERE[0]),
        l(&GONE[1]), l(&BACK[1]), l(&MOST_MM[1]), l(&WHERE[1]),
        l(&LOOKS),
        l(&POSING),
        which(0),
        which(1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(t: Vec3) -> Raw {
        let mut r = [0u8; SIZE];
        for (i, v) in [t.x, t.y, t.z].iter().enumerate() {
            r[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        r
    }

    #[test]
    fn only_fingers_gone_from_a_hand_that_stayed_count() {
        let at = [
            Vec3::new(0.2, 0.5, 0.3),
            Vec3::new(0.2, 0.6, 0.3),
            Vec3::new(0.2, 0.62, 0.3),
        ];
        let kept = at.map(raw);
        assert!(gone(&kept, |i| at[i]).is_none());
        // A finger by the hip.
        let far = gone(&kept, |i| {
            if i == 2 {
                Vec3::new(0.3, 0.1, -0.1)
            } else {
                at[i]
            }
        })
        .unwrap();
        assert!(far > 0.5);
        // The whole hand elsewhere: another pose, not ours any more.
        assert!(gone(&kept, |i| at[i] + Vec3::new(0.0, 0.0, 0.1)).is_none());
        assert!(gone(&[], |_| at[0]).is_none());
    }
}
