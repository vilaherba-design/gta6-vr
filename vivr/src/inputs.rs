//! What the game listens to on the right stick and the triggers (`minigame_trigger`, 0.9.274), to know
//! a minigame by it: the slim jim at a car's door, a safe, a drill. There the view was turned by the
//! very stick that had to open the lock, and the triggers were fists.
//!
//! The game keeps its actions ("controls", each with the hash of its name) and, for every button and
//! axis, the actions tied to it now. A script that takes the stick for itself ties its own action to
//! it, or switches off the actions that look around; a drill ties its own to both triggers.
//!
//! From larp-vr (GPL-3.0-or-later, github.com/egaliTechnology/larp-vr, ef5627f),
//! `crates/larp-hle/src/native_actions.rs`: where those tables are and how they are read, the game's
//! lock for it, the names of the actions, and what makes a minigame of them. Changes: rewritten for
//! this mod; only read, ten times a second; what is tied is handed out one by one ([`Seen::see`]); a
//! stick with no look in it counts only when seen twice running and with empty hands; a log of it.

use alloc::string::String;
use core::fmt::Write;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use viper_rt::hash::joaat;

use crate::memok::readable;

// Build 1.0.2.1 (RVAs from the game's base), all as larp-vr has them.
/// The game's enter and leave of a critical section `(rcx = section)`, with their first bytes.
const ENTER: (usize, [u8; 6]) = (0x0000_4B40, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57]);
const LEAVE: (usize, [u8; 6]) = (0x04D9_DAB0, [0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10]);
/// The section of the control system.
const LOCK: usize = 0x0AB7_7B98;
/// The actions: u32 count, then the pointer at +4. Each is `ACTION` bytes, with its name's hash and a
/// byte of flags whose bit 1 is off while a script has it switched off.
const ACTIONS: usize = 0x0AB7_7BD4;
const ACTION: usize = 0x160;
const ACTION_HASH: usize = 0x128;
const ACTION_FLAGS: usize = 0x158;
const ACTION_ON: u8 = 2;
/// What is tied to each button and axis: a hash table, u32 blocks (the top 4 bits are not of it), the
/// pointer at +8. A block: 16 control bytes (the top bit: empty) and 16 records.
const TIES: usize = 0x0AB7_7E80;
const BLOCK: usize = 0x790;
const RECORD: usize = 0x78;
/// A record: the button or axis (u32 at 0), and two lists of ties (u32 count, pointer). A tie: the
/// action's index (u16) and whether it is in use now (u8).
const LISTS: [(usize, usize); 2] = [(0x0C, 0x10), (0x1C, 0x20)];
const TIE_ACTION: usize = 0x18;
const TIE_IN_USE: usize = 0x41;

/// The pad's axes and triggers in that table.
const LEFT_TRIGGER: u32 = 0x3009;
const RIGHT_TRIGGER: u32 = 0x300C;
const RIGHT_X: u32 = 0x3012;
const RIGHT_Y: u32 = 0x3013;

/// Both tied: a script has the two triggers.
const SCRIPT_LT: u32 = joaat("INPUT_SCRIPT_LT");
const SCRIPT_RT: u32 = joaat("INPUT_SCRIPT_RT");

/// Looking around and aiming. With none of them on the stick, it is something else's.
const LOOKS: [u32; 16] = [
    joaat("INPUT_LOOK_LR"),
    joaat("INPUT_LOOK_UD"),
    joaat("INPUT_LOOK_UP_ONLY"),
    joaat("INPUT_LOOK_DOWN_ONLY"),
    joaat("INPUT_LOOK_LEFT_ONLY"),
    joaat("INPUT_LOOK_RIGHT_ONLY"),
    joaat("INPUT_VEH_LOOK_LR"),
    joaat("INPUT_VEH_LOOK_UD"),
    joaat("INPUT_VEH_GUN_LR"),
    joaat("INPUT_VEH_GUN_UD"),
    joaat("INPUT_VEH_TURRET_LR"),
    joaat("INPUT_VEH_TURRET_UD"),
    joaat("INPUT_VEH_SUB_TURN_LR"),
    joaat("INPUT_VEH_SUB_PITCH_UD"),
    joaat("INPUT_AIM_LOOK_LR"),
    joaat("INPUT_AIM_LOOK_UD"),
];

/// Actions that are a minigame's on that stick, whatever else is tied to it. (Not the fishing's: tool.rs.)
const GAMES: [u32; 56] = [
    // The slim jim at a door (no name known): the look's "only" actions stay on with it.
    0x8CA2_E22A,
    0xBBA2_A415,
    joaat("INPUT_LOCKPICK_RIGHT_LR"),
    joaat("INPUT_LOCKPICK_RIGHT_UD"),
    joaat("INPUT_LOCKPICK_LR"),
    joaat("INPUT_LOCKPICK_UD"),
    joaat("INPUT_SLIMJIM_LR"),
    joaat("INPUT_SLIMJIM_UD"),
    joaat("INPUT_SLIMJIM_RIGHT_LR"),
    joaat("INPUT_SLIMJIM_RIGHT_UD"),
    joaat("INPUT_VEH_LOCKPICK_LR"),
    joaat("INPUT_VEH_LOCKPICK_UD"),
    joaat("INPUT_VEH_SLIMJIM_LR"),
    joaat("INPUT_VEH_SLIMJIM_UD"),
    joaat("INPUT_DOOR_LOCKPICK_LR"),
    joaat("INPUT_DOOR_LOCKPICK_UD"),
    joaat("INPUT_SAFE_CRACK_LR"),
    joaat("INPUT_SAFE_CRACK_UD"),
    joaat("INPUT_SAFE_DIAL_LR"),
    joaat("INPUT_SAFE_DIAL_UD"),
    joaat("INPUT_MINIGAME_ROTATE_RIGHT_STICK_X"),
    joaat("INPUT_MINIGAME_ROTATE_RIGHT_STICK_Y"),
    joaat("INPUT_MINIGAME_RIGHT_AXIS_X"),
    joaat("INPUT_MINIGAME_RIGHT_AXIS_Y"),
    joaat("INPUT_MINIGAME_RIGHT_LR"),
    joaat("INPUT_MINIGAME_RIGHT_UD"),
    joaat("INPUT_MINIGAME_RIGHT_STICK_X"),
    joaat("INPUT_MINIGAME_RIGHT_STICK_Y"),
    joaat("INPUT_MINIGAME_STICK_LR"),
    joaat("INPUT_MINIGAME_STICK_UD"),
    joaat("INPUT_LOCKPICK_X"),
    joaat("INPUT_LOCKPICK_Y"),
    joaat("INPUT_LOCKPICK_AXIS_X"),
    joaat("INPUT_LOCKPICK_AXIS_Y"),
    joaat("INPUT_LOCKPICK_ROTATE_X"),
    joaat("INPUT_LOCKPICK_ROTATE_Y"),
    joaat("INPUT_SLIMJIM_X"),
    joaat("INPUT_SLIMJIM_Y"),
    joaat("INPUT_VEH_LOCKPICK_RIGHT_LR"),
    joaat("INPUT_VEH_LOCKPICK_RIGHT_UD"),
    joaat("INPUT_VEHICLE_LOCKPICK_LR"),
    joaat("INPUT_VEHICLE_LOCKPICK_UD"),
    joaat("INPUT_HOTWIRE_LR"),
    joaat("INPUT_HOTWIRE_UD"),
    joaat("INPUT_HOTWIRE_RIGHT_LR"),
    joaat("INPUT_HOTWIRE_RIGHT_UD"),
    joaat("INPUT_VEH_HOTWIRE_LR"),
    joaat("INPUT_VEH_HOTWIRE_UD"),
    joaat("INPUT_VEH_HOTWIRE_RIGHT_LR"),
    joaat("INPUT_VEH_HOTWIRE_RIGHT_UD"),
    joaat("INPUT_CARJACK_LR"),
    joaat("INPUT_CARJACK_UD"),
    joaat("INPUT_HIJACK_LR"),
    joaat("INPUT_HIJACK_UD"),
    joaat("INPUT_MINIGAME_RIGHT_X"),
    joaat("INPUT_MINIGAME_RIGHT_Y"),
];

/// How many actions of each (stick, left trigger, right trigger) are kept for the log.
const KEPT: usize = 8;

/// What is tied now, and on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    game: bool,
    look: bool,
    other: bool,
    lt: bool,
    rt: bool,
    kept: [[u32; KEPT]; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Takes {
    /// The right stick is a minigame's: surely, or only because nothing looks around with it.
    pub stick: bool,
    pub maybe: bool,
    /// Both triggers are a script's.
    pub triggers: bool,
}

impl Seen {
    /// The action `hash` is tied to `key`, in use and on.
    fn see(&mut self, key: u32, hash: u32) {
        let row = match key {
            RIGHT_X | RIGHT_Y => 0,
            LEFT_TRIGGER => 1,
            RIGHT_TRIGGER => 2,
            _ => return,
        };
        match row {
            0 if GAMES.contains(&hash) => self.game = true,
            0 if LOOKS.contains(&hash) => self.look = true,
            0 => self.other = true,
            1 => self.lt |= hash == SCRIPT_LT,
            _ => self.rt |= hash == SCRIPT_RT,
        }
        // In order, so that the same actions make the same list.
        let list = &mut self.kept[row];
        if hash == 0 || list.contains(&hash) {
            return;
        }
        let at = list.iter().position(|&h| h == 0 || h > hash);
        if let Some(at) = at {
            list[at..].rotate_right(1);
            list[at] = hash;
        }
    }

    fn takes(&self) -> Takes {
        Takes {
            stick: self.game,
            maybe: !self.game && self.other && !self.look,
            triggers: self.lt && self.rt,
        }
    }

    fn line(&self, t: Takes) -> String {
        let mut s = String::from("vr inputs: ");
        s.push_str(match (t.stick, t.maybe, t.triggers) {
            (true, _, true) => "the right stick and both triggers are a minigame's",
            (true, _, false) => "the right stick is a minigame's",
            (false, true, true) => {
                "nothing looks around with the right stick, both triggers are a script's"
            }
            (false, true, false) => "nothing looks around with the right stick",
            (false, false, true) => "both triggers are a script's",
            _ => "as ever",
        });
        for (name, list) in ["stick", "LT", "RT"].iter().zip(&self.kept) {
            let _ = write!(s, "; {name}");
            for h in list.iter().filter(|h| **h != 0) {
                let _ = write!(s, " {h:#010x}");
            }
        }
        s
    }
}

/// An address as the game's heap gives them.
fn heap(at: usize) -> bool {
    at >= 0x1_0000 && at >> 47 == 0 && at & 3 == 0
}

unsafe fn get<T: Copy>(at: usize) -> T {
    (at as *const T).read_unaligned()
}

/// What is tied now; `None` when the tables are not as they should be.
///
/// # Safety
/// `base`: the game's; its control system locked by this thread. `readable`: whether memory can be read.
unsafe fn read(base: usize, readable: fn(usize, usize) -> bool) -> Option<Seen> {
    let (count, actions) = (
        get::<u32>(base + ACTIONS) as usize,
        get::<usize>(base + ACTIONS + 4),
    );
    let (blocks, at) = (
        (get::<u32>(base + TIES) & 0x0FFF_FFFF) as usize,
        get::<usize>(base + TIES + 8),
    );
    let sane = (1..100_000).contains(&count) && (1..4096).contains(&blocks);
    if !(sane
        && heap(actions)
        && heap(at)
        && readable(actions, count * ACTION)
        && readable(at, blocks * BLOCK))
    {
        return None;
    }
    let mut seen = Seen::default();
    for n in 0..blocks * 16 {
        let block = at + n / 16 * BLOCK;
        if get::<u8>(block + n % 16) >= 0x80 {
            continue;
        }
        let record = block + 16 + n % 16 * RECORD;
        let key = get::<u32>(record);
        if !matches!(key, LEFT_TRIGGER | RIGHT_TRIGGER | RIGHT_X | RIGHT_Y) {
            continue;
        }
        for (many, list) in LISTS {
            let many = get::<u32>(record + many) as usize;
            let list = get::<usize>(record + list);
            if !(1..=256).contains(&many) || !heap(list) || !readable(list, many * 8) {
                continue;
            }
            for k in 0..many {
                let tie = get::<usize>(list + k * 8);
                if !heap(tie) || !readable(tie, TIE_IN_USE + 1) || get::<u8>(tie + TIE_IN_USE) != 1
                {
                    continue;
                }
                let action = usize::from(get::<u16>(tie + TIE_ACTION));
                if action >= count {
                    continue;
                }
                let action = actions + action * ACTION;
                if get::<u8>(action + ACTION_FLAGS) & ACTION_ON != 0 {
                    seen.see(key, get(action + ACTION_HASH));
                }
            }
        }
    }
    Some(seen)
}

/// 0: not looked at yet; 1: the game's code is where it should be; 2: it is not.
static KNOWN: AtomicU32 = AtomicU32::new(0);

fn known(base: usize) -> bool {
    if KNOWN.load(Ordering::Relaxed) == 0 {
        let there = |(rva, code): (usize, [u8; 6])| {
            readable(base + rva, code.len())
                // SAFETY: just checked readable.
                && unsafe { get::<[u8; 6]>(base + rva) } == code
        };
        let ok =
            base != 0 && there(ENTER) && there(LEAVE) && readable(base + LOCK, TIES + 16 - LOCK);
        KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
        if !ok {
            viper::log!("vr inputs: the game's controls are not where build 1.0.2.1 has them: off");
        }
    }
    KNOWN.load(Ordering::Relaxed) == 1
}

/// When the stick was last surely a minigame's, when perhaps, when the triggers were a script's.
static STICK_US: AtomicU64 = AtomicU64::new(0);
static MAYBE_US: AtomicU64 = AtomicU64::new(0);
static TRIGGERS_US: AtomicU64 = AtomicU64::new(0);
const FRESH_US: u64 = 350_000;

/// What the game takes now, as last looked at.
pub fn takes(now_us: u64) -> Takes {
    let at = |a: &AtomicU64| {
        let a = a.load(Ordering::Relaxed);
        a != 0 && now_us.saturating_sub(a) < FRESH_US
    };
    Takes {
        stick: at(&STICK_US),
        maybe: at(&MAYBE_US),
        triggers: at(&TRIGGERS_US),
    }
}

/// Lines for what is as ever, and for the rest.
const LINES: [u32; 2] = [20, 40];

pub struct Watch {
    last: Option<Seen>,
    maybe: bool,
    lines: [u32; 2],
}

impl Watch {
    pub const NEW: Watch = Watch {
        last: None,
        maybe: false,
        lines: [0; 2],
    };

    /// What counts of one look, and the line for the log if something changed.
    fn step(&mut self, seen: Seen) -> (Takes, Option<String>) {
        let t = seen.takes();
        let sure = Takes {
            maybe: t.maybe && self.maybe,
            ..t
        };
        self.maybe = t.maybe;
        let kind = usize::from(t != Takes::default());
        let same = self.last.replace(seen) == Some(seen);
        if same || self.lines[kind] >= LINES[kind] {
            return (sure, None);
        }
        self.lines[kind] += 1;
        (sure, Some(seen.line(t)))
    }

    /// Ten times a second, on the home thread.
    pub fn tick(&mut self, now_us: u64) {
        let base = viper_rt::hooks::game_base();
        if !crate::minigame::on() || !known(base) {
            return;
        }
        // SAFETY: the game's own enter and leave (their first bytes checked), which one thread may
        // nest, round a read of what that section guards.
        let seen = unsafe {
            let call = |rva: usize| core::mem::transmute::<usize, extern "C" fn(usize)>(base + rva);
            call(ENTER.0)(base + LOCK);
            let seen = read(base, readable);
            call(LEAVE.0)(base + LOCK);
            seen
        };
        let Some(seen) = seen else { return };
        let (t, line) = self.step(seen);
        for (yes, at) in [
            (t.stick, &STICK_US),
            (t.maybe, &MAYBE_US),
            (t.triggers, &TRIGGERS_US),
        ] {
            at.store(if yes { now_us.max(1) } else { 0 }, Ordering::Relaxed);
        }
        if let Some(line) = line {
            viper::log!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{boxed::Box, vec, vec::Vec};

    const LOOK_LR: u32 = joaat("INPUT_LOOK_LR");

    fn seen(ties: &[(u32, u32)]) -> Seen {
        let mut s = Seen::default();
        ties.iter().for_each(|&(key, hash)| s.see(key, hash));
        s
    }

    #[test]
    fn a_minigame_is_told_by_what_is_on_the_stick_and_the_triggers() {
        let free = [(RIGHT_X, LOOK_LR), (RIGHT_TRIGGER, 7), (RIGHT_X, 5)];
        assert_eq!(seen(&free).takes(), Takes::default());
        // The slim jim, with a look left on.
        let t = seen(&[(RIGHT_Y, 0x8CA2_E22A), (RIGHT_X, LOOK_LR)]).takes();
        assert!(t.stick && !t.maybe && !t.triggers);
        // Something not known, with no look; a stick with nothing is no minigame.
        assert!(seen(&[(RIGHT_X, 5)]).takes().maybe);
        assert!(!seen(&[]).takes().maybe);
        // A drill has both triggers, each its own.
        let pair = [(LEFT_TRIGGER, SCRIPT_LT), (RIGHT_TRIGGER, SCRIPT_RT)];
        assert!(seen(&pair).takes().triggers);
        assert!(!seen(&pair[..1]).takes().triggers);
        assert!(
            !seen(&[(RIGHT_TRIGGER, SCRIPT_LT), (LEFT_TRIGGER, SCRIPT_RT)])
                .takes()
                .triggers
        );
    }

    #[test]
    fn a_stick_without_a_look_counts_the_second_time_and_changes_are_told_once() {
        let mut w = Watch::NEW;
        let s = seen(&[(RIGHT_X, 5)]);
        let (t, line) = w.step(s);
        assert!(!t.maybe && line.is_some());
        let (t, line) = w.step(s);
        assert!(t.maybe && line.is_none());
        // The order they come in is no change.
        let (a, b) = (
            seen(&[(RIGHT_X, 9), (RIGHT_Y, 3)]),
            seen(&[(RIGHT_X, 3), (RIGHT_X, 9)]),
        );
        assert_eq!(a, b);
        assert_eq!(a.kept[0][..3], [3, 9, 0]);
    }

    /// The tables as the game has them, with these ties: button, hash, in use, on.
    fn game(ties: &[(u32, u32, bool, bool)]) -> (Vec<u8>, Vec<Box<[u64]>>) {
        // What is beyond the tables' heads stays unwritten: only their own bytes are touched.
        let mut heads = vec![0u8; TIES + 16 - LOCK];
        let mut held: Vec<Box<[u64]>> = Vec::new();
        let mut room = |bytes: usize| {
            held.push(vec![0u64; bytes.div_ceil(8)].into_boxed_slice());
            held.last().unwrap().as_ptr() as usize
        };
        fn put<T>(at: usize, v: T) {
            // SAFETY: inside the boxes made here.
            unsafe { (at as *mut T).write_unaligned(v) }
        }
        let (actions, block) = (room(ties.len() * ACTION), room(BLOCK));
        put(block, [0xFFu8; 16]);
        for (i, &(key, hash, in_use, on)) in ties.iter().enumerate() {
            put(actions + i * ACTION + ACTION_HASH, hash);
            put(
                actions + i * ACTION + ACTION_FLAGS,
                if on { 2u8 } else { 0 },
            );
            let (tie, list) = (room(0x48), room(8));
            put(tie + TIE_ACTION, i as u16);
            put(tie + TIE_IN_USE, u8::from(in_use));
            put(list, tie);
            put(block + i, 0u8);
            let record = block + 16 + i * RECORD;
            put(record, key);
            let (many, at) = LISTS[i % 2];
            put(record + many, 1u32);
            put(record + at, list);
        }
        let head = heads.as_mut_ptr() as usize;
        put(head + ACTIONS - LOCK, ties.len() as u32);
        put(head + ACTIONS - LOCK + 4, actions);
        put(head + TIES - LOCK, 1u32 | 0x8000_0000);
        put(head + TIES - LOCK + 8, block);
        (heads, held)
    }

    fn read_game(ties: &[(u32, u32, bool, bool)]) -> Option<Seen> {
        let (heads, _held) = game(ties);
        // SAFETY: the tables made just now.
        unsafe { read((heads.as_ptr() as usize).wrapping_sub(LOCK), |_, _| true) }
    }

    #[test]
    fn the_tables_are_read_and_what_is_off_or_not_in_use_is_left_out() {
        let got = read_game(&[
            (RIGHT_X, 0x8CA2_E22A, true, true),
            (RIGHT_Y, LOOK_LR, true, false),
            (RIGHT_Y, 5, false, true),
            (0x3010, 6, true, true),
            (RIGHT_TRIGGER, SCRIPT_RT, true, true),
        ]);
        let want = seen(&[(RIGHT_X, 0x8CA2_E22A), (RIGHT_TRIGGER, SCRIPT_RT)]);
        assert_eq!(got, Some(want));
    }
}
