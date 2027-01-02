//! Yes-or-no questions about the player's ped asked with the game's own script commands, ten
//! times a second (0.9.164): is the phone out (phone.rs), is the player swimming.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viper_rt::command::{self as raw, Args};

const LOOK_EVERY_US: u64 = 100_000;
const FRESH_US: u64 = 350_000;

/// One question: the handler of the command (RVA, build 1.0.2.1), its first bytes, and what
/// goes after the ped (a bool as 1, an int as itself).
pub struct Ask {
    name: &'static str,
    rva: u32,
    code: [u8; 13],
    extra: Option<i32>,
    known: AtomicU32,
    looked_us: AtomicU64,
    seen_us: AtomicU64,
}

impl Ask {
    pub const fn new(name: &'static str, rva: u32, code: [u8; 13], extra: Option<i32>) -> Self {
        Self {
            name,
            rva,
            code,
            extra,
            known: AtomicU32::new(0),
            looked_us: AtomicU64::new(0),
            seen_us: AtomicU64::new(0),
        }
    }

    fn handler(&self) -> Option<usize> {
        let base = viper_rt::hooks::game_base();
        let at = base + self.rva as usize;
        match self.known.load(Ordering::Relaxed) {
            1 => Some(at),
            2 => None,
            _ => {
                let ok = base != 0
                    && crate::memok::readable(at, self.code.len())
                    // SAFETY: just checked readable.
                    && unsafe { core::slice::from_raw_parts(at as *const u8, self.code.len()) }
                        == self.code;
                self.known.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                if !ok {
                    viper::log!(
                        "vr ask: {} is not where build 1.0.2.1 has it: off",
                        self.name
                    );
                }
                ok.then_some(at)
            }
        }
    }

    /// Asks again if it is time.
    ///
    /// # Safety
    /// Inside the hook; `ped` is a live ped.
    pub unsafe fn look(&self, ped: usize, now_us: u64) {
        if now_us.saturating_sub(self.looked_us.load(Ordering::Relaxed)) < LOOK_EVERY_US {
            return;
        }
        self.looked_us.store(now_us, Ordering::Relaxed);
        let Some(at) = self.handler() else { return };
        let mut a = Args::new();
        a.push_slots(&viper_rt::engine::script_handle(ped));
        if let Some(v) = self.extra {
            a.i32(v);
        }
        if raw::invoke(at, &a, 1).bool() {
            self.seen_us.store(now_us, Ordering::Relaxed);
        }
    }

    /// Asks right now, out of turn.
    ///
    /// # Safety
    /// As [`Ask::look`].
    pub unsafe fn now(&self, ped: usize, now_us: u64) -> Option<bool> {
        self.looked_us.store(0, Ordering::Relaxed);
        self.look(ped, now_us);
        (self.known.load(Ordering::Relaxed) == 1)
            .then(|| self.seen_us.load(Ordering::Relaxed) == now_us)
    }

    /// The same command with another number, asked right now (`None`: it cannot be).
    ///
    /// # Safety
    /// As [`Ask::look`].
    pub unsafe fn other(&self, ped: usize, extra: i32) -> Option<bool> {
        let at = self.handler()?;
        let mut a = Args::new();
        a.push_slots(&viper_rt::engine::script_handle(ped));
        a.i32(extra);
        Some(raw::invoke(at, &a, 1).bool())
    }

    /// Whether the last answers were no (`false` when it cannot be asked).
    pub fn no(&self, now_us: u64) -> bool {
        let asked = self.looked_us.load(Ordering::Relaxed);
        self.known.load(Ordering::Relaxed) == 1
            && now_us.saturating_sub(asked) < FRESH_US
            && !self.yes(now_us)
    }

    /// Whether the very last answer was no (`yes` and `no` wait for `FRESH_US`).
    pub fn just_no(&self) -> bool {
        self.known.load(Ordering::Relaxed) == 1
            && self.seen_us.load(Ordering::Relaxed) != self.looked_us.load(Ordering::Relaxed)
    }

    /// Whether the last answers were yes.
    pub fn yes(&self, now_us: u64) -> bool {
        let at = self.seen_us.load(Ordering::Relaxed);
        at != 0 && now_us.saturating_sub(at) < FRESH_US
    }
}

/// `(Handle ped) -> bool`: swimming, on the water or under it (push rsi; sub rsp, 0x30;
/// cmp dword [rcx+0x10], 0; mov rsi, rcx).
pub static SWIMMING: Ask = Ask::new(
    "the swimming command",
    0x04BD_1AB0,
    [
        0x56, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78,
    ],
    None,
);

/// `GET_IS_TASK_ACTIVE(Handle ped, int)` with 354: something to eat or drink in the hand, whose
/// "eat" is RB. Found by comparing every active task with a doughnut in the hand and without it.
pub static HOLDING: Ask = Ask::new(
    "the command for the held item",
    0x044B_EC30,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(354),
);

/// The same with 288: the player has hold of somebody (the game's own grapple). The number is from
/// ARVRgold's larp-vr (`people.rs`). Asked only when bump.rs wants to know.
pub static GRAPPLING: Ask = Ask::new(
    "the command for somebody held",
    0x044B_EC30,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(288),
);

/// `GET_IS_TASK_ACTIVE(Handle ped, int)` with 355: the hand holds the phone up. It ends a moment
/// before the phone's own task does, as the phone is put away: B crouches from then on.
pub static HELD_UP: Ask = Ask::new(
    "the command for the phone held up",
    0x044B_EC30,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(355),
);

/// `GET_IS_TASK_ACTIVE(Handle ped, int)` with 14: the player moves about on foot as always (still,
/// running, crouched, aiming, shooting, reloading, with food in the hand: all of them have it).
/// It is missing while the player uses something, such as a cash machine.
pub static ROAMING: Ask = Ask::new(
    "the command for moving on foot",
    0x044B_EC30,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(14),
);

/// `GET_IS_TASK_ACTIVE(Handle ped, int)` with 67: on a ladder (the only task that a ladder adds,
/// of the first 800; it is there from the first rung to getting off).
pub static LADDER: Ask = Ask::new(
    "the command for ladders",
    0x044B_EC30,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
    ],
    Some(67),
);
