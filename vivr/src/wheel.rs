//! The weapon wheel in VR (`wheel_3d`, 0.9.188).
//!
//! The game was seen to open no weapon wheel with VR on, and to open it once this mod gave its
//! camera up (0.9.177). Until now the headset showed a flat screen meanwhile. Now only the
//! script camera is switched off: the picture is still drawn from the player's head, because the
//! frame the game's viewport is made from is replaced whole (viewport.rs, [`crate::viewport::Own`]).
//! When the wheel closes the camera takes the screen back under that same picture.
//!
//! Every step is checked against the frames the game makes, and anything not as expected ends in
//! what was done before: the flat screen while the button is held.
//!
//! Whether the wheel really shows is read from the game's HUD. That reading (`hud_table`,
//! `hud_comp_visible`, `radial_wheel_active`) and its addresses are from **larp-vr** 0.9.35 by
//! egaliTechnology (https://github.com/egaliTechnology/larp-vr,
//! `crates/larp-hle/src/mouselook.rs`, GPL-3.0-or-later), changed for this mod (26-12-2026):
//! every place is asked of the system before it is read, "not known" is told apart from "not
//! shown", and the game's pause flags are left to the mod's own check.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::memok::readable;

// Build 1.0.2.1, image offsets, all from larp-vr (see above).
/// Pointer to the HUD's manager: its table of components at +0x20 (pointer), how many at +0x28
/// (u16); 16 bytes each, sorted by the name's hash (u32 at 0), the component's pointer at +8.
const HUD_MANAGER: usize = 0x0999_ABD8;
/// The function a component of the usual kind has at +0x28 of its table of functions: only then
/// are its state (u8 at +0x3A, 2: running), what suspends it (u16 at +0x38) and whether it is
/// shown (u32 at +0x34) where they are read here.
const HUD_STATE_FN: usize = 0x04DF_8430;
/// Hashes (joaat) of the components: the wheel, the pause menu and the shops' menu.
const QUICK_SELECT: u32 = 0x2C79_0E9C;
const PAUSE_MENU: u32 = 0x01C4_6AD2;
const SHOP_MENU: u32 = 0x4CE0_2008;
const MOST_COMPONENTS: usize = 4096;

/// VRG1 flag (host 0.5.49): the wheel is open in the 3D view: the middle of the interface is shown.
const GAME_WHEEL: u32 = 1 << 29;
static TOLD: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(true);

/// The setting `wheel_3d`.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn flags() -> u32 {
    if TOLD.load(Ordering::Relaxed) {
        GAME_WHEEL
    } else {
        0
    }
}

pub fn tell(open: bool) {
    TOLD.store(open, Ordering::Relaxed);
}

/// Memory as [`shown_in`] reads it: `None` where it cannot be read.
trait Mem {
    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]>;
    fn u32(&self, at: usize) -> Option<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }
    /// A pointer that can be one.
    fn ptr(&self, at: usize) -> Option<usize> {
        self.bytes(at)
            .map(|b| u64::from_le_bytes(b) as usize)
            .filter(|p| (0x1_0000..1 << 47).contains(p) && p & 3 == 0)
    }
}

struct Game;

impl Mem for Game {
    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        // SAFETY: the system says both ends of these few bytes can be read.
        readable(at, N).then(|| unsafe { core::ptr::read_unaligned(at as *const [u8; N]) })
    }
}

/// Whether the component `hash` is shown; `None`: not known.
fn visible(m: &impl Mem, base: usize, (entries, count): (usize, usize), hash: u32) -> Option<bool> {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let entry = entries + mid * 16;
        let h = m.u32(entry)?;
        if h < hash {
            lo = mid + 1;
        } else if h > hash {
            hi = mid;
        } else {
            let comp = m.ptr(entry + 8)?;
            if m.ptr(m.ptr(comp)? + 0x28)? != base + HUD_STATE_FN {
                return None;
            }
            let [state] = m.bytes::<1>(comp + 0x3A)?;
            if state != 2 || m.bytes::<2>(comp + 0x38)? != [0, 0] {
                return Some(false);
            }
            let vis = m.u32(comp + 0x34)?;
            return Some(vis & 2 != 0 || vis & 1 == 0);
        }
    }
    None
}

fn shown_in(m: &impl Mem, base: usize) -> Option<bool> {
    let manager = m.ptr(base + HUD_MANAGER)?;
    let entries = m.ptr(manager + 0x20)?;
    let count = usize::from(u16::from_le_bytes(m.bytes(manager + 0x28)?));
    if !(1..=MOST_COMPONENTS).contains(&count) {
        return None;
    }
    let is = |hash| visible(m, base, (entries, count), hash);
    let wheel = is(QUICK_SELECT)?;
    Some(wheel && is(PAUSE_MENU) != Some(true) && is(SHOP_MENU) != Some(true))
}

/// Whether the game shows its weapon wheel now; `None`: it could not be read. For the timer (some
/// 30 reads, each asked of the system first), only while the wheel's button matters.
pub fn shown() -> Option<bool> {
    match viper_rt::hooks::game_base() {
        0 => None,
        base => shown_in(&Game, base),
    }
}

// --- Step by step ----------------------------------------------------------------------------------

/// Our own view has to agree with the camera's, before that is switched off, within this long.
const CHECK_US: u64 = 400_000;
/// So many frames in a row where the game's frame is the camera's.
const SAME_FRAMES: u32 = 2;
/// Held this long with no wheel on screen: given up, flat as before.
const NO_WHEEL_US: u64 = 1_000_000;
/// Seen and then gone this long, the button still held: over.
const GONE_US: u64 = 700_000;
/// Our camera switched off this long ago: a script camera on the screen is another's.
const OTHER_US: u64 = 300_000;
/// Let go, a wheel still on screen (closing) is waited for at most this long.
const CLOSING_US: u64 = 1_500_000;
/// Our own view stays until the camera is seen back, at most this long.
const BACK_US: u64 = 700_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Off,
    /// Our own view is on the frames, the camera still has the screen: do they agree?
    Check(u64),
    /// The camera is switched off.
    Open {
        since: u64,
        let_go: u64,
        /// When the wheel was last seen (0: not yet).
        seen: u64,
    },
    /// The camera was given the screen again: until its frames are seen.
    Back(u64),
}

/// What the timer sees.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// The wheel's button is held, and for long enough.
    pub held: bool,
    pub long: bool,
    /// The view can be kept without the camera.
    pub able: bool,
    /// [`shown`].
    pub shown: Option<bool>,
    /// A script camera has the screen (looked at only while ours is off).
    pub other: bool,
    /// Frames in a row that were the camera's ([`crate::viewport::own_same`]).
    pub same: u32,
}

/// What the timer is to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Nothing,
    /// Put our own view on the frames.
    Start,
    /// Switch the camera off.
    CameraOff,
    /// Give it the screen again.
    CameraOn,
    /// Our own view off: the camera, or another script's, has the picture.
    End,
    /// The wheel on the flat screen, as before, and why.
    Flat(&'static str),
}

impl Phase {
    /// The camera does not have to have the screen.
    pub fn open(self) -> bool {
        matches!(self, Phase::Open { .. })
    }

    pub fn step(&mut self, s: Seen, now_us: u64) -> Do {
        let since = |t: u64| now_us.saturating_sub(t);
        let (next, what) = match *self {
            Phase::Off if s.long && s.able && s.shown.is_some() => {
                (Phase::Check(now_us), Do::Start)
            }
            Phase::Off if s.long && s.able => (Phase::Off, Do::Flat("the HUD cannot be read")),
            Phase::Off if s.long => (Phase::Off, Do::Flat("the view cannot be kept now")),
            Phase::Off => return Do::Nothing,
            Phase::Check(_) if !s.held => (Phase::Off, Do::End),
            Phase::Check(_) if s.same >= SAME_FRAMES => (
                Phase::Open {
                    since: now_us,
                    let_go: 0,
                    seen: 0,
                },
                Do::CameraOff,
            ),
            Phase::Check(t) if since(t) > CHECK_US => (
                Phase::Off,
                Do::Flat("our own view does not agree with the camera's"),
            ),
            Phase::Check(_) => return Do::Nothing,
            Phase::Open {
                since: t,
                let_go,
                seen,
            } => {
                let seen = if s.shown == Some(true) {
                    now_us.max(1)
                } else {
                    seen
                };
                let let_go = match (s.held, let_go) {
                    (true, _) => 0,
                    (false, 0) => now_us.max(1),
                    (false, at) => at,
                };
                let stay = Phase::Open {
                    since: t,
                    let_go,
                    seen,
                };
                if s.other && since(t) > OTHER_US {
                    (Phase::Off, Do::End)
                } else if s.held && seen == 0 && since(t) > NO_WHEEL_US {
                    (Phase::Off, Do::Flat("no wheel came up"))
                } else if s.held && (seen == 0 || since(seen) < GONE_US)
                    || s.shown == Some(true) && since(let_go) < CLOSING_US
                {
                    (stay, Do::Nothing)
                } else {
                    (Phase::Back(now_us), Do::CameraOn)
                }
            }
            Phase::Back(t) if s.same >= SAME_FRAMES || since(t) > BACK_US => (Phase::Off, Do::End),
            Phase::Back(_) => return Do::Nothing,
        };
        *self = next;
        what
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake(HashMap<usize, u8>);

    impl Fake {
        fn put(&mut self, at: usize, v: &[u8]) {
            for (k, b) in v.iter().enumerate() {
                self.0.insert(at + k, *b);
            }
        }
    }

    impl Mem for Fake {
        fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
            let mut out = [0; N];
            for (k, b) in out.iter_mut().enumerate() {
                *b = *self.0.get(&(at + k))?;
            }
            Some(out)
        }
    }

    const BASE: usize = 0x1_4000_0000;
    const COMP: usize = 0x30_0000;

    /// A table with the three components (and one more), all running and not shown.
    fn hud() -> Fake {
        let mut m = Fake(HashMap::new());
        let q = |v: usize| (v as u64).to_le_bytes();
        m.put(BASE + HUD_MANAGER, &q(0x10_0000));
        m.put(0x10_0020, &q(0x20_0000));
        m.put(0x10_0028, &4u16.to_le_bytes());
        m.put(0x40_0028, &q(BASE + HUD_STATE_FN));
        for (k, h) in [PAUSE_MENU, QUICK_SELECT, SHOP_MENU, 0xF000_0000]
            .into_iter()
            .enumerate()
        {
            let comp = COMP + k * 0x100;
            m.put(0x20_0000 + k * 16, &h.to_le_bytes());
            m.put(0x20_0008 + k * 16, &q(comp));
            m.put(comp, &q(0x40_0000));
            m.put(comp + 0x34, &1u32.to_le_bytes());
            m.put(comp + 0x38, &[0, 0, 2]);
        }
        m
    }

    #[test]
    fn the_wheel_is_seen_in_the_hud() {
        let wheel = COMP + 0x100;
        let mut m = hud();
        assert_eq!(shown_in(&m, BASE), Some(false));
        m.put(wheel + 0x34, &0u32.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), Some(true));
        m.put(wheel + 0x34, &3u32.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), Some(true));
        // Suspended, or not running.
        m.put(wheel + 0x38, &[1, 0, 2]);
        assert_eq!(shown_in(&m, BASE), Some(false));
        m.put(wheel + 0x38, &[0, 0, 1]);
        assert_eq!(shown_in(&m, BASE), Some(false));
        // The pause menu over it.
        m.put(wheel + 0x38, &[0, 0, 2]);
        m.put(COMP + 0x34, &0u32.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), Some(false));
    }

    #[test]
    fn a_hud_not_as_thought_is_not_known() {
        let mut m = hud();
        m.put(0x40_0028, &0x1_5000_0000u64.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), None);
        let mut m = hud();
        m.put(0x10_0028, &0u16.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), None);
        let mut m = hud();
        m.put(BASE + HUD_MANAGER, &7u64.to_le_bytes());
        assert_eq!(shown_in(&m, BASE), None);
        assert_eq!(shown_in(&Fake(HashMap::new()), BASE), None);
    }

    const HELD: Seen = Seen {
        held: true,
        long: true,
        able: true,
        shown: Some(false),
        other: false,
        same: 0,
    };

    #[test]
    fn the_wheel_opens_and_closes_in_the_view() {
        let mut p = Phase::Off;
        let short = Seen {
            long: false,
            ..HELD
        };
        assert_eq!(p.step(short, 1), Do::Nothing);
        assert_eq!(p.step(HELD, 1_000), Do::Start);
        assert_eq!(p.step(HELD, 20_000), Do::Nothing);
        let same = Seen { same: 2, ..HELD };
        assert_eq!(p.step(same, 40_000), Do::CameraOff);
        assert!(p.open());
        let shown = Seen {
            shown: Some(true),
            ..HELD
        };
        assert_eq!(p.step(HELD, 300_000), Do::Nothing);
        assert_eq!(p.step(shown, 600_000), Do::Nothing);
        // Seen, it stays while held, also if it is not seen for a moment.
        assert_eq!(p.step(shown, 8_500_000), Do::Nothing);
        assert_eq!(p.step(HELD, 9_000_000), Do::Nothing);
        // Let go: waits for the wheel to close.
        let closing = Seen {
            held: false,
            long: false,
            ..shown
        };
        assert_eq!(p.step(closing, 9_100_000), Do::Nothing);
        let closed = Seen {
            shown: Some(false),
            ..closing
        };
        assert_eq!(p.step(closed, 9_200_000), Do::CameraOn);
        assert_eq!(p.step(closed, 9_220_000), Do::Nothing);
        assert_eq!(p.step(Seen { same: 2, ..closed }, 9_240_000), Do::End);
        assert_eq!(p, Phase::Off);
    }

    #[test]
    fn anything_unexpected_ends() {
        // Cannot be kept: flat at once.
        let mut p = Phase::Off;
        assert!(matches!(
            p.step(
                Seen {
                    able: false,
                    ..HELD
                },
                1_000
            ),
            Do::Flat(_)
        ));
        // The view does not agree with the camera.
        assert_eq!(p.step(HELD, 1_000), Do::Start);
        assert!(matches!(p.step(HELD, 500_000), Do::Flat(_)));
        assert_eq!(p, Phase::Off);
        // No wheel comes up.
        assert_eq!(p.step(HELD, 1_000_000), Do::Start);
        assert_eq!(p.step(Seen { same: 5, ..HELD }, 1_050_000), Do::CameraOff);
        assert!(matches!(p.step(HELD, 2_100_000), Do::Flat(_)));
        // The HUD cannot be read: flat, as before.
        assert!(matches!(
            p.step(
                Seen {
                    shown: None,
                    ..HELD
                },
                3_000_000
            ),
            Do::Flat(_)
        ));
        // Seen and gone, with the button still held: the camera comes back.
        let open = |seen| Phase::Open {
            since: 1,
            let_go: 0,
            seen,
        };
        p = open(8_000_000);
        assert_eq!(p.step(HELD, 9_100_000), Do::CameraOn);
        // Another script's camera takes the screen: it is its.
        p = open(8_000_000);
        assert_eq!(
            p.step(
                Seen {
                    other: true,
                    ..HELD
                },
                8_100_000
            ),
            Do::End
        );
        assert_eq!(p, Phase::Off);
        let gone = Seen {
            held: false,
            long: false,
            ..HELD
        };
        p = open(0);
        assert_eq!(p.step(gone, 9_100_000), Do::CameraOn);
        // The camera never seen back.
        assert_eq!(p.step(gone, 9_900_000), Do::End);
        // A wheel that never closes is not waited for for ever.
        let stuck = Seen {
            shown: Some(true),
            ..gone
        };
        p = open(9_990_000);
        assert_eq!(p.step(stuck, 10_000_000), Do::Nothing);
        assert_eq!(p.step(stuck, 11_600_000), Do::CameraOn);
        // Let go while still checking.
        p = Phase::Check(1);
        assert_eq!(p.step(gone, 20_000), Do::End);
    }
}
