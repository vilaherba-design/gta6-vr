//! Rings of light where a hand has something to do (`guides`, 0.9.180): with few rounds left,
//! where the magazine is taken and then where it goes into the gun; and the door or the loose
//! thing in reach. The idea (help that glows on the parts to use) is GTAVXR's; none of its code
//! was seen. The host (0.5.42) draws them, each eye its own, over the picture of the same frame:
//! here only their places go out, in the headset's space (`Local\VivrMarks1`, see its marks.rs).

use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper_rt::math::Vec3;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub const NAME: &str = "Local\\VivrMarks1";
pub const SIZE: usize = 128;
const MAGIC: u32 = 0x314B_5256; // "VRK1"
const MOST: usize = 4;

static BLOCK: AtomicUsize = AtomicUsize::new(0);
static SHOWN: AtomicU32 = AtomicU32::new(0);

pub fn set_block(base: usize) {
    BLOCK.store(base, Ordering::Release);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// In the headset's space (OpenXR LOCAL, m).
    pub at: [f32; 3],
    pub radius: f32,
    /// 0: go there; 1: the hand is there; 2: what is seen in a scope (scope.rs).
    pub kind: u32,
}

/// Once a hook call: the marks for the frame turned with the head pose `pose` (none: all go).
pub fn publish(pose: u32, marks: impl Iterator<Item = Mark>) {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 {
        return;
    }
    // SAFETY: the host's block of SIZE bytes, mapped for the life of the process; every offset
    // below is inside it.
    unsafe {
        let wr = |off: usize, v: u32| core::ptr::write_volatile((b + off) as *mut u32, v);
        let rd = |off: usize| core::ptr::read_volatile((b + off) as *const u32);
        if rd(0) != MAGIC {
            return;
        }
        let seq = rd(8).wrapping_add(1) | 1;
        wr(8, seq);
        fence(Ordering::SeqCst);
        let mut n = 0;
        {
            // (Kind 2 is the scope's place, not a ring: scope.rs has its own setting.)
            for m in marks
                .filter(|m| on() || m.kind & 0xff == crate::scope::KIND)
                .take(MOST)
            {
                let at = 32 + 20 * n;
                for (k, v) in m.at.iter().chain([&m.radius]).enumerate() {
                    wr(at + 4 * k, v.to_bits());
                }
                wr(at + 16, m.kind);
                n += 1;
            }
        }
        wr(12, pose);
        wr(16, n as u32);
        fence(Ordering::SeqCst);
        wr(8, seq.wrapping_add(1));
        if n > 0 {
            SHOWN.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// What each hand has in reach (the home thread, door.rs and grab.rs): where (world), and when.
static NEAR: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static NEAR_US: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
const FRESH_US: u64 = 150_000;

pub fn set_near(k: usize, at: Option<Vec3>, now_us: u64) {
    let Some(at) = at.filter(|a| on() && a.is_finite()) else {
        NEAR_US[k].store(0, Ordering::Release);
        return;
    };
    for (to, v) in NEAR[k].iter().zip([at.x, at.y, at.z]) {
        to.store(v.to_bits(), Ordering::Relaxed);
    }
    NEAR_US[k].store(now_us, Ordering::Release);
}

pub fn near(k: usize, now_us: u64) -> Option<Vec3> {
    let at = NEAR_US[k].load(Ordering::Acquire);
    (at != 0 && now_us.saturating_sub(at) < FRESH_US).then(|| {
        let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(NEAR[k][i].load(Ordering::Relaxed)));
        Vec3::new(x, y, z)
    })
}

/// Whether the host can show what a scope sees (0.5.47 on: its block's version).
pub fn has_scope() -> bool {
    let b = BLOCK.load(Ordering::Acquire);
    // SAFETY: as in `publish`.
    b != 0
        && unsafe {
            core::ptr::read_volatile(b as *const u32) == MAGIC
                && core::ptr::read_volatile((b + 4) as *const u32) >= 2
        }
}

/// For the log.
pub fn note() -> alloc::string::String {
    alloc::format!(
        " | guides {}: the host's block {}, {} frames with one; {} times at a scope, {} frames",
        if on() { "on" } else { "off" },
        if BLOCK.load(Ordering::Relaxed) != 0 {
            "open"
        } else {
            "not there"
        },
        SHOWN.load(Ordering::Relaxed),
        crate::scope::TIMES.load(Ordering::Relaxed),
        crate::viewport::scoped()
    )
}
