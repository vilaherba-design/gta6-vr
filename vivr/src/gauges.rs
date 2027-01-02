//! (0.9.258) What the host shows of the player and of who speaks: for the watch on the left wrist
//! the game's hour, health, armour and wanted stars; for the number beside the gun its rounds; for
//! the subtitles by the speaker, whose line is on the screen and where their head is.
//!
//! The first two go out ten times a second in a block of their own (`Local\VivrWatch1`, "VRW1", made
//! by the host 0.5.167 or later, its watch.rs); the places go with the frame's marks (guide.rs).

use core::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::{Game, Result};
use viper_rt::command::Args;
use viper_rt::engine;
use viper_rt::layout::game::{self as g, pool};
use viper_rt::math::Vec3;

use crate::grab;
use crate::magazine::get;
use crate::memok::readable;

pub const NAME: &str = "Local\\VivrWatch1";
pub const SIZE: usize = 64;
const MAGIC: u32 = 0x3157_5256; // "VRW1"

/// Flags at 16: what follows is the player's; they are alive; there is armour to show; a gun with
/// rounds is in the hand.
const SAID: u32 = 1;
const ALIVE: u32 = 1 << 1;
const ARMOUR: u32 = 1 << 2;
const GUN: u32 = 1 << 3;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

pub fn set_block(base: usize) {
    BLOCK.store(base, Ordering::Release);
}

/// (1.0.2.1) `VI_GET_PED_VITAL(ped, which) -> f32` and its `_MAX`: each command's 64-bit name hash and
/// the handler's place (found by the hash, which is in the handler's own code; [`grab::there`]
/// looks for it there before any is called).
const VITAL: (u64, usize) = (0x8A0D_0444_46E8_FB87, 0x04BC_B960);
const VITAL_MAX: (u64, usize) = (0x9B2B_5774_6024_69A3, 0x04BC_D1B0);
/// Which vital the armour is (ViceHook's table of commands; Kerosene fills it with a vest).
const V_ARMOUR: i32 = 1;
static KNOWN: AtomicU32 = AtomicU32::new(0);

/// A share of something, for the block: 0 to 1, and 0 for what is no number.
fn share(now: f32, most: f32) -> f32 {
    if most > 0.0 && now.is_finite() && most.is_finite() {
        (now / most).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Ten times a second, on the home thread.
pub fn tick(game: &Game<'_>) -> Result<()> {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 {
        return Ok(());
    }
    let me = game.player()?;
    let (health, most) = (me.health()?, me.max_health()?);
    let gun = crate::magazine::rounds();
    // SAFETY: the live player's ped, on the home thread; the commands where their hashes are.
    let (alive, armour) = unsafe {
        let ped = engine::local_ped();
        if !engine::plausible(ped) {
            return Ok(());
        }
        // (With little health the game has other states before the last ones, down on the ground too:
        // alive all the same.)
        let state = engine::death_state(ped);
        let alive = state < g::death_state::DYING;
        note_state(state, health);
        let armour =
            grab::there(&[VITAL, VITAL_MAX], &KNOWN, "no armour on the watch").then(|| {
                let ask =
                    |c| grab::run(c, Args::new().handle(grab::handle(ped)).i32(V_ARMOUR), 1).f32();
                share(ask(VITAL), ask(VITAL_MAX))
            });
        (alive, armour)
    };
    let (hour, minute) = game.clock();
    let stars = me.wanted_level()?;
    let flags = SAID
        | if alive { ALIVE } else { 0 }
        | if armour.is_some_and(|a| a > 0.005) {
            ARMOUR
        } else {
            0
        }
        | if gun.is_some() { GUN } else { 0 };
    let words = [
        flags,
        ((hour % 24) << 8) | (minute % 60),
        share(health as f32, most as f32).to_bits(),
        armour.unwrap_or(0.0).to_bits(),
        stars.min(6) | (game.max_wanted_level().min(6) << 8),
        gun.map_or(0, |(clip, ..)| clip),
    ];
    // SAFETY: the host's block of SIZE bytes, mapped for the life of the process.
    unsafe { write(b, &words) };
    TOLD.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// The first changes of the player's state go to the log.
fn note_state(state: u8, health: i32) {
    static LAST: AtomicU32 = AtomicU32::new(0);
    static LEFT: AtomicU32 = AtomicU32::new(12);
    if LAST.swap(state.into(), Ordering::Relaxed) != u32::from(state)
        && LEFT.load(Ordering::Relaxed) > 0
    {
        LEFT.fetch_sub(1, Ordering::Relaxed);
        viper::log!("vr watch: the player's state is {state} now, health {health}");
    }
}

/// Times the block was written, for the log.
static TOLD: AtomicU32 = AtomicU32::new(0);

/// # Safety
/// `b` is a block of SIZE bytes; one writer at a time.
unsafe fn write(b: usize, words: &[u32]) {
    let wr = |off: usize, v: u32| core::ptr::write_volatile((b + off) as *mut u32, v);
    let rd = |off: usize| core::ptr::read_volatile((b + off) as *const u32);
    if rd(0) != MAGIC {
        return;
    }
    let seq = rd(8).wrapping_add(1) | 1;
    wr(8, seq);
    fence(Ordering::SeqCst);
    wr(12, rd(12).wrapping_add(1));
    for (k, v) in words.iter().enumerate() {
        wr(16 + 4 * k, *v);
    }
    fence(Ordering::SeqCst);
    wr(8, seq.wrapping_add(1));
}

// --- The rounds by the gun ----------------------------------------------------------------------------

/// The mark's kind: this, the rounds above it (12 bits), whether they are few (bit 20) and from bit 21
/// on those kept for the gun and one more (0: not known).
pub const ROUNDS: u32 = 4;
pub const FEW: u32 = 1 << 20;

/// As near the eyes as this it is read, and until this it stays (m).
const NEAR_M: [f32; 2] = [0.52, 0.58];
/// The head's look within this of it (cosines of 20 and 27 degrees).
const LOOKED: [f32; 2] = [0.94, 0.89];
/// And the barrel turned away from where the eyes look by this at least, so that it never stands in
/// the sights (cosines of 28 and 22 degrees).
const ASIDE: [f32; 2] = [0.883, 0.927];
/// How long it takes to come and go (us), and half the number's height (m).
const EASE_US: f32 = 120_000.0;
pub const HALF_M: f32 = 0.019;

/// The number beside the gun: shown or not, and how far it has come.
pub struct Look {
    shown: bool,
    way: f32,
    at_us: u64,
}

impl Look {
    pub const NEW: Self = Self {
        shown: false,
        way: 0.0,
        at_us: 0,
    };

    /// `to`: from the eyes to where it goes; `look`: where the head looks; `dir`: where the barrel
    /// points (`None`: no gun to show it of). Its size, 0 to 1.
    pub fn step(&mut self, now_us: u64, seen: Option<(Vec3, Vec3, Vec3)>) -> f32 {
        let k = usize::from(self.shown);
        self.shown = seen.is_some_and(|(to, look, dir)| {
            let far = to.length();
            far > 0.08
                && far < NEAR_M[k]
                && to.dot(look) > LOOKED[k] * far
                && dir.dot(look) < ASIDE[k]
        });
        let by = now_us.saturating_sub(self.at_us).min(100_000) as f32 / EASE_US;
        self.at_us = now_us;
        self.way = (self.way + if self.shown { by } else { -by }).clamp(0.0, 1.0);
        self.way * self.way * (3.0 - 2.0 * self.way)
    }
}

/// Where the number goes, for the hand that holds the gun (`grip`, from the eyes), where its barrel
/// points and which side of the hand is its top: over the back of the gun, where the magazine of a
/// pistol is, further on for a long one; and a little towards the eyes, in front of the metal.
pub fn place(grip: Vec3, dir: Vec3, thumb: Vec3, long: bool) -> Option<Vec3> {
    let up = thumb - dir * thumb.dot(dir);
    let n = up.length();
    if !(n > 0.2 && n.is_finite()) {
        return None;
    }
    let at = grip + dir * if long { 0.13 } else { 0.03 } + up * (0.075 / n);
    let far = at.length();
    (far.is_finite() && far > 0.1).then(|| at * (1.0 - 0.03 / far))
}

pub fn kind(clip: u32, few: bool, kept: Option<u32>) -> u32 {
    ROUNDS
        | (clip.min(999) << 8)
        | if few { FEW } else { 0 }
        | kept.map_or(0, |n| n.min(999) + 1) << 21
}

// --- Who speaks ---------------------------------------------------------------------------------------

/// The mark's kind: the head of who says the line on the screen.
pub const SPEAKER: u32 = 5;

/// (1.0.2.1, from the code of the manager's update, 0x5211FD0) In the subtitles' manager
/// ([`g::SUBTITLE_MGR`]): the table of the lines that live, its blocks (how many, where) and how many
/// lines are in it. A block: 16 bytes, one a place (0x80: empty), then 16 places; in a place a number
/// and, 16 bytes on, the line's record ([`g::subtitle`]).
const M_BLOCKS: usize = 0x58;
const M_LIVE: usize = 0x5C;
const M_TABLE: usize = 0x60;
const B_PLACES: usize = 16;
const B_SIZE: usize = B_PLACES + B_PLACES * P_SIZE;
const P_SIZE: usize = 0x70;
const P_RECORD: usize = 0x10;
/// In the record: its text (to know one from the next), two handles one after the other (+0x2C: the
/// ped whose voice it is, as 0x2A919E0 puts it there, in scenes too; +0x30: what its sound goes
/// with, 0x2A91980, which may be a thing), and the flag that the line is on the screen.
const R_TEXT: usize = 0x10;
/// The text is the game's string (as 0x47EB00 copies one): a pointer and, at +8, how many bytes (u16);
/// or, with the top bit of the byte at +0xF, the bytes themselves and how many in that byte.
const S_LEN: usize = 8;
const S_SHORT: usize = 0xF;
const R_WHO: usize = 0x2C;
const R_SHOWN: u32 = 0x400;
/// More blocks than this is no such table.
const MOST_BLOCKS: u32 = 16;
/// A handle there (made in 0x2A919E0, read in 0x35F200): the place in its pool, 17 bits (all of them:
/// nobody); the kind of thing, which says the pool, 5 bits; and the place's generation, 10 bits.
const H_INDEX: u32 = 0x1_FFFF;

/// The place and the generation of a ped's handle, `None` if it is of nobody or of something else.
fn ped_place(handle: u32) -> Option<(u32, u32)> {
    let index = handle & H_INDEX;
    (index != H_INDEX && handle >> 17 & 0x1F == u32::from(g::entity_type::PED))
        .then_some((index, handle >> 22))
}

/// A line that lives: on the screen or about to be, and the handles in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    shown: bool,
    who: [u32; 2],
    /// Where its text is, and how many bytes.
    text: usize,
    len: u32,
}

/// The mark's kind also says that the words are wide (bit 20): from so many letters in a row on. (61
/// took 1028 of the interface's 1920 columns; 966 are free beside the radar's icons.)
pub const WIDE: u32 = 1 << 20;
const WIDE_LETTERS: u32 = 54;
/// A text longer than this is not measured: it is wide.
const MOST_BYTES: usize = 400;

/// The most letters seen in a row (63; of 72 the game makes two rows itself).
const ROW_LETTERS: u32 = 66;

/// A row of a line's text as it is read: its letters, and after how many a sentence ends in it.
#[derive(Default)]
struct Row {
    letters: u32,
    ends: [u32; 6],
    last: u8,
}

impl Row {
    fn add(&mut self, c: u8) {
        // (0xA6: the last byte of an ellipsis.)
        if c == b' ' && matches!(self.last, b'.' | b'?' | b'!' | 0xA6) {
            if let Some(e) = self.ends.iter_mut().find(|e| **e == 0) {
                *e = self.letters;
            }
        }
        self.letters += u32::from(c & 0xC0 != 0x80);
        self.last = c;
    }

    /// How many letters wide it is shown. One too long is broken by the game: where a sentence ends,
    /// if the two parts fit. (Seen so: 28 and 43 of 72. Without such a place it may be as wide as
    /// any.)
    fn wide(&self) -> u32 {
        if self.letters <= ROW_LETTERS {
            return self.letters;
        }
        self.ends
            .iter()
            .filter(|&&e| e != 0)
            .map(|&e| e.max(self.letters - e - 1))
            .filter(|&w| w <= ROW_LETTERS)
            .max()
            .unwrap_or(self.letters)
    }
}

/// The letters in the longest row of a line's text (UTF-8). What is not shown does not count: the
/// marks that colour a word or break a row (`<...>`, `~...~`).
fn widest(text: &[u8]) -> u32 {
    let (mut most, mut row, mut i) = (0, Row::default(), 0);
    while i < text.len() {
        let end = match text[i] {
            b'<' => Some(b'>'),
            b'~' => Some(b'~'),
            _ => None,
        };
        let mark = end.and_then(|e| {
            let rest = &text[i + 1..];
            let n = rest.iter().take(80).position(|&c| c == e)?;
            // (A lone one is a letter: `~` marks have no spaces.)
            (e == b'>' || !rest[..n].contains(&b' ')).then(|| &rest[..n])
        });
        let breaks = match mark {
            Some(m) => matches!(m, b"n" | b"br" | b"br/" | b"br /"),
            None => matches!(text[i], b'\n' | b'\r'),
        };
        if breaks {
            most = most.max(core::mem::take(&mut row).wide());
        } else if mark.is_none() {
            row.add(text[i]);
        }
        i += mark.map_or(1, |m| m.len() + 2);
    }
    most.max(row.wide())
}

/// How many letters wide a line is.
///
/// # Safety
/// Only reads, once asked about; on the home thread, with a line just found.
unsafe fn letters(l: &Line) -> u32 {
    let n = l.len as usize;
    if n < WIDE_LETTERS as usize {
        return l.len;
    }
    if n > MOST_BYTES || !engine::plausible(l.text & !7) || !readable(l.text, n) {
        return u32::MAX;
    }
    widest(core::slice::from_raw_parts(l.text as *const u8, n))
}

/// The lines in the table at `m` (the manager), up to `out`'s length. `can`: whether so many bytes at
/// a place can be read.
///
/// # Safety
/// Only reads, each place asked about with `can`; on the home thread.
unsafe fn lines(
    m: usize,
    out: &mut [Option<Line>],
    can: impl Fn(usize, usize) -> bool,
) -> Option<()> {
    const _: () = assert!(M_LIVE == M_BLOCKS + 4 && M_TABLE == M_BLOCKS + 8);
    if !can(m + M_BLOCKS, 16) {
        return None;
    }
    let [blocks, live] = engine::rd::<[u32; 2]>(m + M_BLOCKS);
    if live == 0 {
        return Some(());
    }
    let table = engine::rd::<usize>(m + M_TABLE);
    if !(1..=MOST_BLOCKS).contains(&blocks) || !engine::plausible(table) {
        return None;
    }
    let mut out = out.iter_mut();
    for b in 0..blocks as usize {
        let at = table + b * B_SIZE;
        if !can(at, B_SIZE) {
            return None;
        }
        let used = engine::rd::<[u8; B_PLACES]>(at);
        for (k, _) in used.iter().enumerate().filter(|(_, u)| **u & 0x80 == 0) {
            let r = at + B_PLACES + k * P_SIZE + P_RECORD;
            let flags = engine::rd::<u32>(r + g::subtitle::FLAGS);
            let short = engine::rd::<u8>(r + R_TEXT + S_SHORT);
            // (In its place: the bytes themselves.)
            let here = short & 0x80 != 0;
            *out.next()? = Some(Line {
                shown: flags & R_SHOWN != 0,
                who: engine::rd::<[u32; 2]>(r + R_WHO),
                text: if here {
                    r + R_TEXT
                } else {
                    engine::rd::<usize>(r + R_TEXT)
                },
                len: if here {
                    u32::from(short & 0x7F)
                } else {
                    u32::from(engine::rd::<u16>(r + R_TEXT + S_LEN))
                },
            });
        }
    }
    Some(())
}

/// The live ped of a handle as the subtitles keep it.
fn ped_of(handle: u32) -> Option<usize> {
    let (index, generation) = ped_place(handle)?;
    let p = engine::Pool::Peds.object();
    if !engine::plausible(p) {
        return None;
    }
    // SAFETY: the game's pool of peds, which is there as long as it is.
    let (first, stride, most) = unsafe {
        (
            engine::rd::<usize>(p + pool::STORAGE),
            engine::rd::<u32>(p + pool::STRIDE) as usize,
            engine::rd::<u32>(p + pool::CAPACITY),
        )
    };
    if index >= most || stride == 0 {
        return None;
    }
    let ptr = first + stride * index as usize;
    // (`slot_of`: the place, and its generation from bit 17 on.)
    let slot = engine::Pool::Peds.slot_of(ptr)?;
    (slot & pool::GENERATION_MASK == generation << 17).then_some(ptr)
}

/// Whose line is to be shown by them: the only one on the screen (or, with none there, the only one
/// about to be), said by one person. `of`: who a handle is, `None` nobody; the player's own lines and
/// a second voice at once stay where the game writes them.
fn whose<T: PartialEq + Copy>(
    lines: &[Option<Line>],
    of: impl Fn(u32) -> Option<T>,
    player: T,
) -> Option<(T, Line)> {
    let only = |shown: bool| {
        let mut all = lines.iter().flatten().filter(|l| l.shown == shown);
        match (all.next(), all.next()) {
            (None, _) => Ok(None),
            (Some(l), None) => Ok(Some(l)),
            _ => Err(()),
        }
    };
    let line = match only(true) {
        Ok(Some(l)) => l,
        Ok(None) => only(false).ok()??,
        Err(()) => return None,
    };
    // (Where the voice is no ped's own, the sound may still go with one.)
    let who = match line.who {
        [voice, _] if voice & H_INDEX != H_INDEX => of(voice)?,
        [_, with] => of(with)?,
    };
    (who != player).then_some((who, *line))
}

/// Where the speaker's head is (world) and when it was seen there.
static HEAD: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static HEAD_US: AtomicU64 = AtomicU64::new(0);
/// The words go out softly: their place stays this much longer (us).
const LAST_US: u64 = 300_000;
/// Further than this nobody is heard (m).
const FAR_M: f32 = 45.0;
/// Whether their words are wide ([`WIDE`], or 0).
static HEAD_WIDE: AtomicU32 = AtomicU32::new(0);
static SPOKEN: AtomicU32 = AtomicU32::new(0);

/// Each 30 ms or so, on the home thread.
pub fn listen() {
    if !crate::guide::has_gauges() {
        return;
    }
    let player = engine::local_ped();
    let mut found = [None; 8];
    // SAFETY: the home thread; the manager's global is VIper's, checked against the game.
    let who = unsafe {
        let m = get::<usize>(viper_rt::link::game_base() + g::SUBTITLE_MGR as usize);
        match m.filter(|&m| engine::plausible(m)) {
            Some(m) if engine::plausible(player) => {
                if lines(m, &mut found, readable).is_none() {
                    // (Not as expected, or more lines at once than are ever shown.)
                    static SAID: AtomicU32 = AtomicU32::new(0);
                    if SAID.swap(1, Ordering::Relaxed) == 0 {
                        viper::log!("vr subtitles: the game's lines are not where they were: they stay on the panel");
                    }
                    return;
                }
                whose(&found, ped_of, player)
            }
            _ => None,
        }
    };
    note_lines(&found, player);
    let Some((who, line)) = who else {
        // Another line is on the screen, of the player or of nobody there: its place is the panel.
        if found.iter().flatten().any(|l| l.shown) {
            HEAD_US.store(0, Ordering::Release);
        }
        return;
    };
    // SAFETY: a live ped of the game's pool, on the home thread.
    let at = unsafe { crate::people::head_of(who) };
    // SAFETY: the live player's ped.
    let here = unsafe { engine::position(player) };
    if !at.is_finite() || (at - here).length() > FAR_M {
        return;
    }
    for (to, v) in HEAD.iter().zip([at.x, at.y, at.z]) {
        to.store(v.to_bits(), Ordering::Relaxed);
    }
    // SAFETY: the line was just read from the game's table, on the home thread.
    let wide = unsafe { letters(&line) } >= WIDE_LETTERS;
    HEAD_WIDE.store(if wide { WIDE } else { 0 }, Ordering::Relaxed);
    HEAD_US.store(viper_rt::sys::now_us(), Ordering::Release);
    SPOKEN.fetch_add(1, Ordering::Relaxed);
}

/// The head of who speaks now (world), and their mark's kind.
pub fn speaker(now_us: u64) -> Option<(Vec3, u32)> {
    let at = HEAD_US.load(Ordering::Acquire);
    (at != 0 && now_us.saturating_sub(at) < LAST_US).then(|| {
        let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(HEAD[i].load(Ordering::Relaxed)));
        (
            Vec3::new(x, y, z),
            SPEAKER | HEAD_WIDE.load(Ordering::Relaxed),
        )
    })
}

/// The first lines of each kind of a session go to the log, each once: who is in them and how wide
/// they are, not what they say.
fn note_lines(found: &[Option<Line>], player: usize) {
    static LAST: AtomicUsize = AtomicUsize::new(0);
    static SEEN: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];
    const WORDS: [&str; 4] = ["the player", "a person", "something", "nobody"];
    let Some(l) = found.iter().flatten().find(|l| l.shown) else {
        return;
    };
    let id = l.text ^ (l.len as usize) << 48;
    if LAST.swap(id, Ordering::Relaxed) == id {
        return;
    }
    let [voice, with] = l.who.map(|h| match ped_of(h) {
        Some(p) if p == player => 0,
        Some(_) => 1,
        None if h & H_INDEX != H_INDEX => 2,
        None => 3,
    });
    if SEEN[voice * 4 + with].fetch_add(1, Ordering::Relaxed) >= 12 {
        return;
    }
    viper::log!(
        "vr subtitles: the voice of {}, the sound with {} ({:#x}, {:#x}; {} live); {} letters wide, {} bytes",
        WORDS[voice],
        WORDS[with],
        l.who[0],
        l.who[1],
        found.iter().flatten().count(),
        // SAFETY: a line just read from the game's table, on the home thread.
        unsafe { letters(l) } as i32,
        l.len
    );
}

/// For the log.
pub fn note() -> alloc::string::String {
    alloc::format!(
        " | watch: the host's block {}, told {} times; a speaker seen {} times",
        if BLOCK.load(Ordering::Relaxed) != 0 {
            "open"
        } else {
            "not there"
        },
        TOLD.load(Ordering::Relaxed),
        SPOKEN.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY: u32 = 0x1_FFFF;

    fn line(shown: bool, a: u32, b: u32) -> Option<Line> {
        Some(Line {
            shown,
            who: [a, b],
            text: 0,
            len: 0,
        })
    }

    #[test]
    fn a_line_is_put_by_who_says_it_and_only_then() {
        let of = |h: u32| (h != NOBODY).then_some(h);
        let who = |l: &[Option<Line>]| whose(l, of, 1).map(|(w, _)| w);
        assert_eq!(who(&[]), None);
        assert_eq!(who(&[line(true, 7, NOBODY), None]), Some(7));
        assert_eq!(who(&[line(true, 7, 1)]), Some(7));
        assert_eq!(who(&[line(true, NOBODY, 7)]), Some(7));
        // The player's own, said to somebody; a voice of nobody (a phone).
        assert_eq!(who(&[line(true, 1, 7)]), None);
        assert_eq!(who(&[line(true, NOBODY, NOBODY)]), None);
        // Two at once; one on the screen and the next one waiting; one about to be shown.
        assert_eq!(who(&[line(true, 7, 1), line(true, 8, 1)]), None);
        assert_eq!(who(&[line(false, 8, 1), line(true, 7, 1)]), Some(7));
        assert_eq!(who(&[line(false, 8, 1)]), Some(8));
        assert_eq!(who(&[line(false, 8, 1), line(false, 7, 1)]), None);
    }

    #[test]
    fn a_handle_says_the_kind_the_place_and_the_generation() {
        assert_eq!(ped_place(5 << 22 | 3 << 17 | 0x42), Some((0x42, 5)));
        assert_eq!(ped_place(1023 << 22 | 3 << 17), Some((0, 1023)));
        // A vehicle's, and nobody's.
        assert_eq!(ped_place(5 << 22 | 2 << 17 | 0x42), None);
        assert_eq!(ped_place(NOBODY), None);
        assert_eq!(ped_place(3 << 17 | H_INDEX), None);
    }

    /// A table as the game has it, made here.
    #[test]
    fn a_line_is_as_wide_as_its_longest_row_of_letters() {
        let w = |t: &str| widest(t.as_bytes());
        assert_eq!(w("Sí, mañana."), 11);
        assert_eq!(w("Uno.\nDos y tres."), 11);
        assert_eq!(w("Uno.~n~Dos y tres.<br>Y."), 11);
        assert_eq!(w("<font color='#808080'>Adiós</font>, ~s~hombre."), 14);
        // What opens and does not close is shown.
        assert_eq!(w("a < b ~ c ~"), 11);
        assert_eq!(w(""), 0);
        // The game breaks what does not fit, where a sentence ends; 63 letters fit.
        let of = |n: usize| "a".repeat(n);
        assert_eq!(w(&alloc::format!("{}. {}.", of(32), of(28))), 63);
        assert_eq!(w(&alloc::format!("{}. {}.", of(27), of(42))), 43);
        assert_eq!(w(&alloc::format!("{}. {}.", of(5), of(64))), 65);
        // Two places: the worse; no place: as wide as any.
        assert_eq!(
            w(&alloc::format!("{}. {}? {}.", of(20), of(20), of(30))),
            53
        );
        assert!(w(&of(90)) >= WIDE_LETTERS);
        assert!(w(&alloc::format!("{}. {}.", of(5), of(90))) >= WIDE_LETTERS);
    }

    #[test]
    fn the_lines_are_read_from_the_games_table() {
        let mut block = alloc::vec![0u64; B_SIZE * 2 / 8];
        let table = block.as_mut_ptr() as usize;
        let put = |at: usize, v: u32| unsafe { core::ptr::write((table + at) as *mut u32, v) };
        for b in 0..2 {
            for k in 0..4 {
                put(b * B_SIZE + 4 * k, 0x8080_8080);
            }
        }
        // The second block's place 3.
        unsafe { core::ptr::write((table + B_SIZE + 3) as *mut u8, 0x25) };
        let r = B_SIZE + B_PLACES + 3 * P_SIZE + P_RECORD;
        put(r + g::subtitle::FLAGS, 0x4000_1484);
        put(r + R_WHO, 0x42_0007);
        put(r + R_WHO + 4, NOBODY);
        let mut m = [0u64; 16];
        m[M_BLOCKS / 8] = 2 | 1 << 32;
        m[M_TABLE / 8] = table as u64;
        let mut out = [None; 4];
        let mut read = |m: &[u64; 16], can: bool| {
            out = [None; 4];
            unsafe { lines(m.as_ptr() as usize, &mut out, |_, _| can) }.map(|()| out)
        };
        assert_eq!(
            read(&m, true),
            Some([line(true, 0x42_0007, NOBODY), None, None, None])
        );
        // How long its words are: a long text, kept elsewhere; a short one, in its place.
        let len = |v: [u32; 2]| {
            put(r + R_TEXT + S_LEN, v[0]);
            put(r + R_TEXT + 12, v[1]);
            let mut out = [None; 4];
            unsafe { lines(m.as_ptr() as usize, &mut out, |_, _| true) }.unwrap();
            out[0].unwrap().len
        };
        assert_eq!(len([0x0048_0040, 0]), 64);
        assert_eq!(len([0xFFFF_FFFF, 0x8700_0000]), 7);
        put(r + R_TEXT + 12, 0);
        assert_eq!(read(&m, false), None);
        m[M_BLOCKS / 8] = 9000 | 1 << 32;
        assert_eq!(read(&m, true), None);
    }

    #[test]
    fn the_rounds_are_seen_on_a_gun_held_up_and_not_in_its_sights() {
        let look = Vec3::new(0.0, 1.0, 0.0);
        let side = Vec3::new(1.0, 0.0, 0.0);
        let mut l = Look::NEW;
        let mut run = |seen: Option<(Vec3, Vec3, Vec3)>, from: u64| {
            (0..20)
                .map(|k| l.step(from + k * 20_000, seen))
                .last()
                .unwrap()
        };
        let near = Vec3::new(0.05, 0.4, -0.05);
        assert_eq!(run(Some((near, look, side)), 1_000_000), 1.0);
        // Aimed: the barrel goes where the eyes look.
        assert_eq!(run(Some((near, look, look)), 2_000_000), 0.0);
        // At arm's length, down by the hip, and no gun.
        assert_eq!(run(Some((near * 1.8, look, side)), 3_000_000), 0.0);
        let hip = Vec3::new(0.2, 0.2, -0.4);
        assert_eq!(run(Some((hip, look, side)), 4_000_000), 0.0);
        assert_eq!(run(None, 5_000_000), 0.0);
    }

    #[test]
    fn the_number_goes_over_the_gun_and_before_it() {
        let (dir, thumb) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.3, 0.0, 0.9));
        let grip = Vec3::new(0.0, 0.4, -0.1);
        let at = place(grip, dir, thumb, false).unwrap();
        assert!(at.z > grip.z + 0.05 && at.length() < grip.length());
        assert!(place(grip, dir, thumb, true).unwrap().x > at.x + 0.05);
        // (The thumb along the barrel says nothing of its top.)
        assert!(place(grip, dir, dir, false).is_none());
        assert_eq!(kind(17, true, None), ROUNDS | 17 << 8 | FEW);
        assert_eq!(kind(5000, false, Some(0)) >> 8 & 0x1fff, 999);
        assert_eq!(
            [None, Some(0), Some(5000)].map(|n| kind(1, true, n) >> 21),
            [0, 1, 1000]
        );
    }

    #[test]
    fn a_share_is_of_something() {
        assert_eq!(share(50.0, 200.0), 0.25);
        assert_eq!(share(300.0, 200.0), 1.0);
        assert_eq!(share(10.0, 0.0), 0.0);
        assert_eq!(share(f32::NAN, 100.0), 0.0);
    }
}
