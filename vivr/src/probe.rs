//! A probe of what changes inside the player's ped while it aims (Ctrl+Numpad4).
//!
//! Aiming with a weapon is the one state in which the game walks the ped back and sideways with
//! its body facing the view (strafe.rs); with empty hands the game ignores the aim. To force that
//! state without a weapon, the switch the game's own code flips has to be found first. This
//! probe reads every component of the player's ped several times in each of six states in a row
//! (not aiming, aiming, three times over; it holds the right mouse button itself, so Darner's
//! keyboard and mouse must be on) and lists the bytes that held one value in every "not aiming"
//! state and another in every "aiming" one. The list goes to the log.
//!
//! The bytes found are also kept for force.rs: those of the runs with a weapon in the hands (only
//! the ones every such run found), and those of the runs with empty hands (all of them), which
//! follow the aim button alone and are no part of the state looked for.
//!
//! The game keeps a ped's data in components (game_scarlett_master 1.0.2.1): a table of `u16`
//! slots, `[entity index * kinds + kind]` (0xFFFF: the ped has none of that kind), and per kind
//! an array of elements. The component getters all read the same three globals (e.g. the one of
//! kind 51 at RVA 0x4DA6540): the count of kinds, the slot table, and a manager with kind `k`'s
//! array at `+k*0x10` and its element size at `+k*0x10+8`.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use viper_rt::engine::{plausible, rd};

/// `u32`: component kinds per ped.
const KINDS_RVA: u32 = 0x0ABB_EECC;
/// `*const u16`: the slot table.
const TABLE_RVA: u32 = 0x0ABB_EED8;
/// `*const Manager`.
const MANAGER_RVA: u32 = 0x0ABB_EEE8;
/// An entity id's class bits, a ped's class, and the bits of its index.
const CLASS_MASK: u32 = 0x003E_0000;
const CLASS_PED: u32 = 0x0006_0000;
const INDEX_MASK: u32 = 0x0001_FFFF;
const NO_SLOT: u16 = 0xFFFF;
/// More kinds or bigger elements than these mean the globals were misread.
const MAX_KINDS: u32 = 512;
const MAX_ELEMENT: usize = 0x4_0000;
/// The ped object itself is read too, this far (listed as kind 999).
const PED_BYTES: usize = 0x400;
const PED_KIND: u16 = 999;

/// States in a run (not aiming, aiming, ...), the wait after the aim changes, reads per state and
/// the least time between two reads.
const STATES: usize = 6;
const SETTLE_US: u64 = 1_200_000;
const READS: u32 = 10;
const READ_GAP_US: u64 = 70_000;
/// Lines of the list at most (the count of all is always given).
const MAX_LINES: usize = 400;

pub(crate) struct Part {
    pub(crate) kind: u16,
    pub(crate) addr: usize,
    pub(crate) len: usize,
}

/// One byte that followed the aim in a run: where it is, and what it held while not aiming and
/// while aiming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub kind: u16,
    pub off: u32,
    pub addr: usize,
    pub idle: u8,
    pub aim: u8,
    /// The eight bytes it is part of read as a pointer in one of the two states.
    pub pointer: bool,
}

struct Run {
    parts: Vec<Part>,
    total: usize,
    /// The state being read (even: not aiming, odd: aiming), when its next read is due, and
    /// how many reads it still needs.
    state: usize,
    due_us: u64,
    reads_left: u32,
    /// The state being read: each byte's first value, and whether every read since agreed.
    value: Vec<u8>,
    steady: Vec<bool>,
    /// The states read so far.
    done: Vec<(Vec<u8>, Vec<bool>)>,
    aiming: bool,
    /// The ped held a weapon when the run started.
    armed: bool,
    /// What the run found, until it is kept.
    found: Option<Vec<Hit>>,
    /// What is still to be logged, and whether the run is over.
    lines: Vec<String>,
    finished: bool,
}

/// The run that is on, and what the runs since the mod loaded found.
struct State {
    run: Option<Run>,
    armed: Option<Vec<Hit>>,
    armed_runs: u32,
    unarmed: Option<Vec<Hit>>,
}

impl State {
    /// Keeps what a run found. With a weapon: what every such run found, with the same values.
    /// With empty hands: everything any such run found. The count kept, for the log.
    fn keep(&mut self, armed: bool, hits: Vec<Hit>) -> usize {
        if armed {
            self.armed_runs += 1;
            let kept = match self.armed.take() {
                None => hits,
                Some(old) => old.into_iter().filter(|h| hits.contains(h)).collect(),
            };
            let n = kept.len();
            self.armed = Some(kept);
            n
        } else {
            let mut all = self.unarmed.take().unwrap_or_default();
            for h in hits {
                if !all.iter().any(|a| a.addr == h.addr) {
                    all.push(h);
                }
            }
            let n = all.len();
            self.unarmed = Some(all);
            n
        }
    }

    /// The bytes that follow the aim only with a weapon in the hands, in the order of their
    /// addresses, without the ped object's own.
    fn candidates(&self) -> Result<Vec<Hit>, String> {
        let armed = self.armed.as_ref().ok_or_else(|| {
            String::from("no probe run with a weapon in the hands yet (Ctrl+Num4)")
        })?;
        let unarmed = self
            .unarmed
            .as_ref()
            .ok_or_else(|| String::from("no probe run with empty hands yet (Ctrl+Num4)"))?;
        let mut out: Vec<Hit> = armed
            .iter()
            .filter(|h| h.kind != PED_KIND && !unarmed.iter().any(|u| u.addr == h.addr))
            .copied()
            .collect();
        out.sort_by_key(|h| h.addr);
        Ok(out)
    }
}

struct Slot(UnsafeCell<State>);
// SAFETY: only reached while `BUSY` is held.
unsafe impl Sync for Slot {}

static BUSY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUN: Slot = Slot(UnsafeCell::new(State {
    run: None,
    armed: None,
    armed_runs: 0,
    unarmed: None,
}));

/// Runs `f` on the state, unless another thread is in here.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    if BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    // SAFETY: `BUSY` is ours until the store below.
    let r = f(unsafe { &mut *RUN.0.get() });
    BUSY.store(false, Ordering::Release);
    Some(r)
}

pub(crate) fn readable(addr: usize, len: usize) -> bool {
    if !plausible(addr & !7) || len == 0 {
        return false;
    }
    match (
        viper_rt::sys::query(addr),
        viper_rt::sys::query(addr + len - 1),
    ) {
        (Some(a), Some(b)) => a.readable() && b.readable(),
        _ => false,
    }
}

/// Whether eight bytes read as a pointer to memory of the game.
fn pointer_like(v: u64) -> bool {
    v >= 0x1_0000_0000
        && plausible(v as usize & !7)
        && viper_rt::sys::query(v as usize).is_some_and(|r| r.readable())
}

/// The aligned eight bytes around byte `i` of a part that starts at `addr`, in `bytes` (the
/// part's bytes), when the part holds all eight.
fn word_around(addr: usize, bytes: &[u8], i: usize) -> Option<u64> {
    let start = ((addr + i) & !7).checked_sub(addr)?;
    Some(u64::from_le_bytes(
        bytes.get(start..start + 8)?.try_into().ok()?,
    ))
}

/// Where `ped`'s component of kind `kind` starts, when the ped has one and it holds at least
/// `len` bytes (as the game's own getters find it, e.g. the one of kind 44 at RVA 0x4D9F7C0).
///
/// # Safety
/// `ped` is a live ped.
pub(crate) unsafe fn part(ped: usize, kind: u16, len: usize) -> Option<usize> {
    if !plausible(ped) || !readable(ped, PED_BYTES) {
        return None;
    }
    let id = viper_rt::engine::entity_id(ped);
    let base = viper_rt::link::game_base();
    let kinds = rd::<u32>(base + KINDS_RVA as usize);
    let table = rd::<usize>(base + TABLE_RVA as usize);
    let manager = rd::<usize>(base + MANAGER_RVA as usize);
    if id & CLASS_MASK != CLASS_PED
        || kinds == 0
        || kinds > MAX_KINDS
        || kind as u32 >= kinds
        || !plausible(table & !7)
        || !plausible(manager)
    {
        return None;
    }
    let k = kind as usize;
    let slot_at = table + ((id & INDEX_MASK) as usize * kinds as usize + k) * 2;
    if !readable(slot_at, 2) || !readable(manager + k * 0x10, 0x10) {
        return None;
    }
    let slot = rd::<u16>(slot_at);
    let array = rd::<usize>(manager + k * 0x10);
    let size = rd::<usize>(manager + k * 0x10 + 8);
    if slot == NO_SLOT || size < len || size > MAX_ELEMENT || !plausible(array & !7) {
        return None;
    }
    let addr = array + slot as usize * size;
    readable(addr, len).then_some(addr)
}

/// The components of `ped` (and the start of the ped object itself).
///
/// # Safety
/// `ped` is the local player's ped right now.
pub(crate) unsafe fn parts(ped: usize) -> Result<Vec<Part>, String> {
    if !plausible(ped) || !readable(ped, PED_BYTES) {
        return Err(String::from("no player ped"));
    }
    let id = viper_rt::engine::entity_id(ped);
    if id & CLASS_MASK != CLASS_PED {
        return Err(alloc::format!(
            "the ped's id {id:#x} is not of the ped class"
        ));
    }
    let base = viper_rt::link::game_base();
    let kinds = rd::<u32>(base + KINDS_RVA as usize);
    let table = rd::<usize>(base + TABLE_RVA as usize);
    let manager = rd::<usize>(base + MANAGER_RVA as usize);
    if kinds == 0 || kinds > MAX_KINDS || !plausible(table & !7) || !plausible(manager) {
        return Err(alloc::format!(
            "component globals look wrong: kinds {kinds}, table {table:#x}, manager {manager:#x}"
        ));
    }
    let row = table + (id & INDEX_MASK) as usize * kinds as usize * 2;
    if !readable(row, kinds as usize * 2) || !readable(manager, kinds as usize * 0x10) {
        return Err(String::from("the component table cannot be read"));
    }
    let mut out = Vec::new();
    out.push(Part {
        kind: PED_KIND,
        addr: ped,
        len: PED_BYTES,
    });
    for k in 0..kinds as usize {
        let slot = rd::<u16>(row + k * 2);
        if slot == NO_SLOT {
            continue;
        }
        let array = rd::<usize>(manager + k * 0x10);
        let size = rd::<usize>(manager + k * 0x10 + 8);
        if size == 0 || size > MAX_ELEMENT || !plausible(array & !7) {
            continue;
        }
        let addr = array + slot as usize * size;
        if readable(addr, size) {
            out.push(Part {
                kind: k as u16,
                addr,
                len: size,
            });
        }
    }
    Ok(out)
}

impl Run {
    /// One read of every part into the state being built.
    fn read(&mut self) {
        let first = self.reads_left == READS;
        let mut at = 0;
        for p in &self.parts {
            // SAFETY: checked readable when the run started; the ped's components stay in
            // place while it lives (the run ends if the player's ped changes).
            let bytes = unsafe { core::slice::from_raw_parts(p.addr as *const u8, p.len) };
            if first {
                self.value[at..at + p.len].copy_from_slice(bytes);
            } else {
                for (i, b) in bytes.iter().enumerate() {
                    if self.value[at + i] != *b {
                        self.steady[at + i] = false;
                    }
                }
            }
            at += p.len;
        }
    }

    /// The bytes that held one value in every "not aiming" state and another in every "aiming"
    /// one, as lines for the log.
    fn compare(&mut self) {
        let n = self.total;
        let mut hit = alloc::vec![false; n];
        let mut count = 0usize;
        for (i, h) in hit.iter_mut().enumerate() {
            let steady = self.done.iter().all(|(_, s)| s[i]);
            let a = self.done[0].0[i];
            let b = self.done[1].0[i];
            let same = self
                .done
                .iter()
                .enumerate()
                .all(|(k, (v, _))| v[i] == if k % 2 == 0 { a } else { b });
            if steady && same && a != b {
                *h = true;
                count += 1;
            }
        }
        let unsteady = (0..n)
            .filter(|&i| !self.done.iter().all(|(_, s)| s[i]))
            .count();
        self.lines.push(alloc::format!(
            "vr probe: {} parts, {} bytes; {} bytes moved within a state; {} bytes differ between not aiming and aiming:",
            self.parts.len(),
            n,
            unsteady,
            count
        ));
        let mut found = Vec::with_capacity(count);
        let mut at = 0;
        for p in &self.parts {
            let (idle, aim) = (
                &self.done[0].0[at..at + p.len],
                &self.done[1].0[at..at + p.len],
            );
            for i in (0..p.len).filter(|&i| hit[at + i]) {
                let pointer = [idle, aim]
                    .iter()
                    .any(|b| word_around(p.addr, b, i).is_some_and(pointer_like));
                found.push(Hit {
                    kind: p.kind,
                    off: i as u32,
                    addr: p.addr + i,
                    idle: idle[i],
                    aim: aim[i],
                    pointer,
                });
            }
            at += p.len;
        }
        self.found = Some(found);
        let mut at = 0;
        let mut listed = 0;
        for p in &self.parts {
            let mut i = 0;
            while i < p.len {
                if !hit[at + i] {
                    i += 1;
                    continue;
                }
                // A run of bytes side by side, at most 8, starting on a 4-byte boundary when
                // that is how the game holds them.
                let start = i;
                while i < p.len && hit[at + i] && i - start < 8 {
                    i += 1;
                }
                if listed < MAX_LINES {
                    let hex = |v: &[u8]| {
                        v.iter()
                            .map(|b| alloc::format!("{b:02x}"))
                            .collect::<String>()
                    };
                    self.lines.push(alloc::format!(
                        "vr probe: k{}+{:#06x} len {}: {} -> {}",
                        p.kind,
                        start,
                        i - start,
                        hex(&self.done[0].0[at + start..at + i]),
                        hex(&self.done[1].0[at + start..at + i])
                    ));
                }
                listed += 1;
            }
            at += p.len;
        }
        if listed > MAX_LINES {
            self.lines.push(alloc::format!(
                "vr probe: {} runs of bytes in all, the first {} listed",
                listed,
                MAX_LINES
            ));
        }
        self.lines.push(String::from("vr probe: end"));
    }

    fn step(&mut self, now_us: u64) {
        if self.finished || now_us < self.due_us {
            return;
        }
        if viper_rt::win32::focused_window().is_none() {
            self.end("the game's window is not in front");
            return;
        }
        if self
            .parts
            .first()
            .is_some_and(|p| p.addr != viper_rt::engine::local_ped())
        {
            self.end("the player's ped changed");
            return;
        }
        self.read();
        self.reads_left -= 1;
        self.due_us = now_us + READ_GAP_US;
        if self.reads_left > 0 {
            return;
        }
        // This state is read: keep it, change the aim and wait for the ped to settle.
        let n = self.total;
        let value = core::mem::replace(&mut self.value, alloc::vec![0; n]);
        let steady = core::mem::replace(&mut self.steady, alloc::vec![true; n]);
        self.done.push((value, steady));
        self.state += 1;
        if self.state == STATES {
            self.aim(false);
            self.compare();
            self.finished = true;
            return;
        }
        self.aim(self.state % 2 == 1);
        self.reads_left = READS;
        self.due_us = now_us + SETTLE_US;
    }

    fn aim(&mut self, on: bool) {
        if self.aiming != on && crate::strafe::right_button(on) {
            self.aiming = on;
        }
    }

    fn end(&mut self, why: &str) {
        self.aim(false);
        self.lines.push(alloc::format!(
            "vr probe: stopped in state {}: {why}",
            self.state + 1
        ));
        self.finished = true;
    }
}

/// Starts a run on the local player's ped (from an action, on the home thread). What it found
/// to read, for the log.
pub fn start(now_us: u64, armed: bool) -> Result<String, String> {
    if viper_rt::win32::focused_window().is_none() {
        return Err(String::from("the game's window is not in front"));
    }
    // SAFETY: on the home thread, the local player's ped right now.
    let parts = unsafe { parts(viper_rt::engine::local_ped()) }?;
    let total: usize = parts.iter().map(|p| p.len).sum();
    let mut kinds = String::new();
    for p in &parts {
        kinds.push_str(&alloc::format!(" k{}:{:#x}", p.kind, p.len));
    }
    let run = Run {
        parts,
        total,
        state: 0,
        due_us: now_us + SETTLE_US,
        reads_left: READS,
        value: alloc::vec![0; total],
        steady: alloc::vec![true; total],
        done: Vec::new(),
        aiming: false,
        armed,
        found: None,
        lines: Vec::new(),
        finished: false,
    };
    match with(|s| {
        if s.run.as_ref().is_some_and(|r| !r.finished) {
            return false;
        }
        s.run = Some(run);
        true
    }) {
        Some(true) => {
            ACTIVE.store(true, Ordering::Release);
            Ok(alloc::format!("{total} bytes in{kinds}"))
        }
        _ => Err(String::from("a run is already on")),
    }
}

/// Whether a run is on (or its lines are still being handed out).
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// From every hook call: the next read of the run, when one is on and due.
pub fn tick(now_us: u64) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    with(|s| {
        let Some(run) = s.run.as_mut() else { return };
        run.step(now_us);
        let Some(found) = run.found.take() else {
            return;
        };
        let (armed, n) = (run.armed, found.len());
        let kept = s.keep(armed, found);
        let line = if armed {
            alloc::format!(
                "vr probe: with a weapon: {n} bytes found, {kept} kept (found by all {} such runs)",
                s.armed_runs
            )
        } else {
            alloc::format!("vr probe: with empty hands: {n} bytes found, {kept} known to follow the aim button alone")
        };
        if let Some(run) = s.run.as_mut() {
            // Before the line that ends the list.
            let at = run.lines.len().saturating_sub(1);
            run.lines.insert(at, line);
        }
    });
}

/// The bytes that follow the aim only with a weapon in the hands (see [`State::candidates`]).
pub fn candidates() -> Result<Vec<Hit>, String> {
    with(|s| s.candidates()).unwrap_or_else(|| Err(String::from("the probe is busy")))
}

/// Lines for the log (at most `max` at a time), and whether the run is over and all was given.
pub fn drain(max: usize) -> (Vec<String>, bool) {
    with(|s| {
        let Some(run) = s.run.as_mut() else {
            return (Vec::new(), true);
        };
        let n = run.lines.len().min(max);
        let lines: Vec<String> = run.lines.drain(..n).collect();
        let over = run.finished && run.lines.is_empty();
        if over {
            ACTIVE.store(false, Ordering::Release);
            s.run = None;
        }
        (lines, over)
    })
    .unwrap_or((Vec::new(), false))
}

/// The mod is going: a run that holds the aim lets it go.
pub fn stop() {
    ACTIVE.store(false, Ordering::Release);
    with(|s| {
        if let Some(run) = s.run.as_mut() {
            run.aim(false);
        }
        s.run = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_of(states: &[(&[u8], &[bool])]) -> Run {
        let n = states[0].0.len();
        Run {
            parts: alloc::vec![Part {
                kind: 7,
                addr: 0,
                len: n
            }],
            total: n,
            state: STATES,
            due_us: 0,
            reads_left: 0,
            value: Vec::new(),
            steady: Vec::new(),
            done: states
                .iter()
                .map(|(v, s)| (v.to_vec(), s.to_vec()))
                .collect(),
            aiming: false,
            armed: true,
            found: None,
            lines: Vec::new(),
            finished: false,
        }
    }

    #[test]
    fn only_bytes_that_follow_the_aim_are_listed() {
        let all = [true; 6];
        let moved = [true, true, false, true, true, true];
        // Byte 0 never changes; 1 follows the aim; 2 follows it but moved within a state;
        // 3 counts up; 4 and 5 follow the aim side by side.
        let mut r = run_of(&[
            (&[9, 0, 0, 1, 0x10, 0x20], &all),
            (&[9, 1, 1, 2, 0x11, 0x21], &moved),
            (&[9, 0, 0, 3, 0x10, 0x20], &all),
            (&[9, 1, 1, 4, 0x11, 0x21], &all),
        ]);
        r.compare();
        assert!(r.lines[0].contains("3 bytes differ"), "{}", r.lines[0]);
        assert_eq!(r.lines[1], "vr probe: k7+0x0001 len 1: 00 -> 01");
        assert_eq!(r.lines[2], "vr probe: k7+0x0004 len 2: 1020 -> 1121");
        assert_eq!(r.lines[3], "vr probe: end");
        let found = r.found.take().unwrap();
        assert_eq!(
            found
                .iter()
                .map(|h| (h.off, h.idle, h.aim))
                .collect::<Vec<_>>(),
            [(1, 0, 1), (4, 0x10, 0x11), (5, 0x20, 0x21)]
        );
    }

    #[test]
    fn candidates_are_what_every_armed_run_found_and_no_unarmed_one() {
        let hit = |addr: usize, aim: u8| Hit {
            kind: 7,
            off: addr as u32,
            addr,
            idle: 0,
            aim,
            pointer: false,
        };
        let mut s = State {
            run: None,
            armed: None,
            armed_runs: 0,
            unarmed: None,
        };
        assert!(s.candidates().is_err());
        assert_eq!(
            s.keep(
                true,
                alloc::vec![hit(3, 1), hit(1, 1), hit(2, 1), hit(4, 1)]
            ),
            4
        );
        // The second run with a weapon: 2 is missing and 4 has another value.
        assert_eq!(
            s.keep(true, alloc::vec![hit(1, 1), hit(3, 1), hit(4, 9)]),
            2
        );
        assert!(s.candidates().is_err());
        assert_eq!(s.keep(false, alloc::vec![hit(3, 5)]), 1);
        assert_eq!(s.keep(false, alloc::vec![hit(3, 5), hit(8, 1)]), 2);
        assert_eq!(s.candidates().unwrap(), [hit(1, 1)]);
    }

    #[test]
    fn the_word_around_a_byte_is_the_aligned_one() {
        let bytes: Vec<u8> = (0..24).collect();
        // The part starts 4 bytes into an aligned word: its bytes 4..12 are the next word.
        assert_eq!(
            word_around(0x1004, &bytes, 5),
            Some(u64::from_le_bytes([4, 5, 6, 7, 8, 9, 10, 11]))
        );
        // Byte 2 lies in a word that starts before the part, byte 21 in one that ends after it.
        assert_eq!(word_around(0x1004, &bytes, 2), None);
        assert_eq!(word_around(0x1004, &bytes, 21), None);
    }
}
