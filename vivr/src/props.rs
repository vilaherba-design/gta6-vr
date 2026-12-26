//! Asking the game for the model of a prop and keeping it asked for.
//!
//! VIper's requests are for the store of peds and vehicles; a prop is loaded with the file it
//! lies in. The script command REQUEST_MODEL knows both, but it hands what it asked for to the
//! script that runs: outside of a script nobody keeps it and the game drops it at once (seen
//! 2026-12-25: a snack came out only when it happened to be in memory). So this makes the same
//! request the command makes and holds it itself.

use core::sync::atomic::{AtomicU32, Ordering};

use viper_rt::command::{self as raw, Args};

use crate::memok::readable;

/// The game's functions (1.0.2.1) and how they begin: the request (its place, the model's hash),
/// letting go of it, and the lock the script commands take around both.
const ASK: (usize, [u8; 13]) = (
    0x016F_74F0,
    [
        0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x48, 0x89, 0xd3, 0x48, 0x89, 0xce,
    ],
);
const DROP: (usize, [u8; 13]) = (
    0x0161_1D80,
    [
        0x56, 0x48, 0x83, 0xec, 0x20, 0x0f, 0xb6, 0x41, 0x14, 0x83, 0xf8, 0x01, 0x74,
    ],
);
const ENTER: (usize, [u8; 13]) = (
    0x0000_4B40,
    [
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x8b,
    ],
);
const LEAVE: (usize, [u8; 13]) = (
    0x04D9_DAB0,
    [
        0x48, 0x8b, 0x01, 0xff, 0x49, 0x10, 0x75, 0x2a, 0x49, 0xb8, 0x00, 0x00, 0x00,
    ],
);
const LOCK: usize = 0x0AAD_44E0;
/// HAS_MODEL_LOADED: its hash and its handler.
const LOADED: (u64, usize) = (0x622A_2E49_ED7C_4747, 0x0446_95E0);

static LINES: AtomicU32 = AtomicU32::new(0);
static KNOWN: AtomicU32 = AtomicU32::new(0);

pub fn known() -> bool {
    match KNOWN.load(Ordering::Relaxed) {
        0 => {}
        k => return k == 1,
    }
    let base = viper_rt::link::game_base();
    // SAFETY: only read, where the memory can be.
    let bytes = |rva: usize, n: usize| {
        readable(base + rva, n)
            .then(|| unsafe { core::slice::from_raw_parts((base + rva) as *const u8, n) })
    };
    let ok = [ASK, DROP, ENTER, LEAVE]
        .iter()
        .all(|(rva, b)| bytes(*rva, b.len()) == Some(&b[..]))
        && bytes(LOADED.1, 0x60).is_some_and(|b| b.windows(8).any(|w| w == LOADED.0.to_le_bytes()));
    KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    if !ok {
        viper::log!(
            "vr props: the game's code is not where it was: nothing is taken out of the pocket"
        );
    }
    ok
}

/// The game's own record of a request (0x18 bytes; more here, to spare). It must not move while
/// something is asked for, so it lives in a static.
#[repr(C, align(16))]
struct Record([u64; 8]);

pub struct Ask {
    record: Record,
    model: u64,
}

impl Ask {
    pub const fn new() -> Ask {
        // As the game sets one up: nothing, a word 1, nothing.
        Ask {
            record: Record([0, 1, 0, 0, 0, 0, 0, 0]),
            model: 0,
        }
    }

    /// Asks for `model` (0: nothing) in place of what was asked for. Home thread, `&'static`.
    pub fn set(&'static mut self, model: u64) {
        if self.model == model || !known() {
            return;
        }
        let base = viper_rt::link::game_base();
        let me = self.record.0.as_mut_ptr() as usize;
        // SAFETY: `known` saw each function where it was; the record is as the game makes them,
        // stays where it is, and the lock is the one the script commands take.
        unsafe {
            let of = |rva: usize| {
                core::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + rva)
            };
            let ask =
                core::mem::transmute::<usize, extern "system" fn(usize, u64) -> u8>(base + ASK.0);
            of(ENTER.0)(base + LOCK);
            of(DROP.0)(me);
            if model != 0 {
                ask(me, model);
            }
            of(LEAVE.0)(base + LOCK);
        }
        let [a, b, c, ..] = self.record.0;
        // (Nothing in it: the game does not know the model yet, as while it loads. Again later.)
        let took = model == 0 || (c >> 32) as u8 != 0;
        self.model = if took { model } else { 0 };
        if model != 0 && took && LINES.fetch_add(1, Ordering::Relaxed) < 40 {
            viper::log!(
                "vr props: asked for {model:#018x}: {a:#x} {b:#x} {c:#x}, there: {}",
                loaded(model)
            );
        }
    }
}

/// The model is in memory. Home thread.
pub fn loaded(model: u64) -> bool {
    if !known() {
        return false;
    }
    let mut a = Args::new();
    a.u64(model);
    // SAFETY: `known`; the command takes the model and gives a bool.
    unsafe { raw::invoke(viper_rt::link::game_base() + LOADED.1, &a, 1) }.bool()
}
