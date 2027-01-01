//! (0.9.247, host 0.5.151, `menu_laser` in vivr_host.toml) The laser on the game's own menus: what the
//! right controller points at is chosen. The host draws the laser, says where it meets the screen and
//! makes the trigger A (its `laser.rs`); here it is found what lies there, and the game is told to
//! choose it. The stick and the buttons go on as they were. They talk through `Local\VivrLaser1` (see
//! docs/PROTOCOLO_POSE.md).
//!
//! How the game keeps the pages of its menus, what on them can be chosen, where it is and the
//! functions that choose it are from ARVRgold's larp-vr (GPL-3.0-or-later,
//! github.com/ARVRgold/larp-vr, 93f728d), `crates/larp-hle/src/mouselook.rs` (every address and offset
//! below, build 1.0.2.1; not disassembled again here). Changes: rewritten for this mod and for a hand
//! instead of a mouse. Every step of the way through the game's lists is checked before it is read; what
//! covers a good part of the screen is not for the laser (so the triggers stay the map's there);
//! something is chosen when the laser comes to it, or with the trigger, not while it stays (so the stick
//! can move on); the map has no cursor of ours.
//!
//! Two detours, put in once the host asks for the laser: one notes which lists of pages there are as a
//! page comes or goes; the other is the game's tick, and after it, on its thread, the work of its threads
//! done, is where it is looked and chosen ([`after_tick`]; not on VIper's timers, which the game runs on
//! several threads at a time when its menus may be busy). [`tick`] (the home thread) only puts them in
//! and writes the log.

use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::grab::Cell;
use crate::memok::{readable, writable};
use crate::near::Near;

/// The block: the host's words (`SEQ` is odd while it writes), then ours.
pub const NAME: &str = "Local\\VivrLaser1";
pub const SIZE: usize = 64;
const MAGIC: u32 = 0x314C_5256; // "VRL1"
const VERSION: u32 = 1;
const SEQ: usize = 8;
/// 1: the laser is on the screen; 2: the setting is on.
const ON: usize = 12;
const X: usize = 16;
const Y: usize = 20;
const PRESSES: usize = 24;
const BEAT: usize = 32;
const FOUND: usize = 36;
/// The last press for which something was chosen: A may come.
const HEARD: usize = 40;

static BLOCK: AtomicUsize = AtomicUsize::new(0);

/// Given the block when it is mapped (home thread).
pub fn set_block(at: usize) {
    BLOCK.store(at, Ordering::Release);
}

/// What the host says.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Said {
    wanted: bool,
    /// Where on the picture, 0 to 1 from the top left.
    at: Option<[f32; 2]>,
    presses: u32,
}

/// `w`: the block's words.
fn said(w: impl Fn(usize) -> u32) -> Option<Said> {
    if w(0) != MAGIC || w(4) != VERSION {
        return None;
    }
    for _ in 0..3 {
        let seq = w(SEQ);
        fence(Ordering::SeqCst);
        let (on, x, y, presses) = (
            w(ON),
            f32::from_bits(w(X)),
            f32::from_bits(w(Y)),
            w(PRESSES),
        );
        fence(Ordering::SeqCst);
        if seq & 1 == 0 && w(SEQ) == seq {
            let on_it = on & 1 != 0 && [x, y].iter().all(|v| (0.0..=1.0).contains(v));
            return Some(Said {
                wanted: on & 2 != 0,
                at: on_it.then_some([x, y]),
                presses,
            });
        }
    }
    None
}

// ---- The game's lists of pages -------------------------------------------------------------------

/// A page comes or goes (rcx: the list of pages): push rsi; push rbx; sub rsp, 0x28.
const PAGES_CODE: [u8; 6] = [0x56, 0x53, 0x48, 0x83, 0xEC, 0x28];
static PAGES: Near = Near::new(0x0583_FE00, &PAGES_CODE, u64::from_le_bytes(*b"VRPAGE1\0"));
/// One frame of the game, `tick(state)`, on its update thread, menus too: push rsi; sub rsp, 0x30
/// (`ingame_tick` in larp's `crates/larp-game/src/hooks.rs`; the emulator has a detour of its own
/// there).
const TICK_CODE: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x30];
static TICK: Near = Near::new(0x0081_2620, &TICK_CODE, u64::from_le_bytes(*b"VRTICK1\0"));

#[cfg(not(test))]
unsafe extern "system" fn ticking(state: usize) -> usize {
    let original = TICK.original();
    if original == 0 {
        // (Never: it is known before the detour is in.)
        return 0;
    }
    let f: unsafe extern "system" fn(usize) -> usize = core::mem::transmute(original);
    let r = f(state);
    after_tick();
    r
}

/// A list of pages: how many, and where they are; a page: its screens, the same way.
const PAGES_COUNT: usize = 0x5C;
const PAGES_LIST: usize = 0x60;
const SCREENS_COUNT: usize = 0x2C;
const SCREENS: usize = 0x30;

/// The lists known: where, and the table that says what each is (the map's goes with the map).
const KEPT: usize = 8;
static LISTS: [[AtomicUsize; 2]; KEPT] =
    [const { [AtomicUsize::new(0), AtomicUsize::new(0)] }; KEPT];
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Before the game's function: notes the list. Gives where the function goes on.
#[cfg(not(test))]
unsafe extern "system" fn pages_change(list: usize) -> usize {
    if let Some(table) = rd::<usize>(list) {
        keep(list, table);
    }
    PAGES.original()
}

/// What the game's calls reach: everything the function was given is as it was when it goes on.
#[cfg(not(test))]
#[unsafe(naked)]
unsafe extern "system" fn pages_entry() {
    core::arch::naked_asm!(
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "sub rsp, 0x68",
        "movups xmmword ptr [rsp + 0x20], xmm0",
        "movups xmmword ptr [rsp + 0x30], xmm1",
        "movups xmmword ptr [rsp + 0x40], xmm2",
        "movups xmmword ptr [rsp + 0x50], xmm3",
        "call {note}",
        "movups xmm0, xmmword ptr [rsp + 0x20]",
        "movups xmm1, xmmword ptr [rsp + 0x30]",
        "movups xmm2, xmmword ptr [rsp + 0x40]",
        "movups xmm3, xmmword ptr [rsp + 0x50]",
        "add rsp, 0x68",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "jmp rax",
        note = sym pages_change,
    )
}

fn keep(list: usize, table: usize) {
    if let Some(l) = LISTS.iter().find(|l| l[0].load(Ordering::Acquire) == list) {
        l[1].store(table, Ordering::Release);
        return;
    }
    // A free place, or the oldest's.
    let free = LISTS.iter().position(|l| l[0].load(Ordering::Acquire) == 0);
    let i = free.unwrap_or_else(|| NEXT.fetch_add(1, Ordering::Relaxed) % KEPT);
    LISTS[i][0].store(0, Ordering::Release);
    LISTS[i][1].store(table, Ordering::Release);
    LISTS[i][0].store(list, Ordering::Release);
}

// ---- What the game gives to ask and to choose ----------------------------------------------------

/// A function of the game and how it begins.
struct Known(usize, [u8; 8]);
/// `bounds(widget, *mut [f32; 4])`: left, top, width, height.
const BOUNDS: Known = Known(
    0x0108_ABF0,
    [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x48],
);
/// `bool can_be_chosen(widget)`: for the screens of the first kind, and of the second.
const CAN_1: Known = Known(
    0x0232_F250,
    [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D],
);
const CAN_2: Known = Known(
    0x02A2_95F0,
    [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D],
);
/// The part of a widget that makes it a list whose rows come and go, if it has one.
const ROLLS: Known = Known(
    0x008E_84E0,
    [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D],
);
/// `i32 row_id(list widget, i32 child)`.
const ROW_ID: Known = Known(
    0x02A2_BC50,
    [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xD6],
);
/// `take(node, u32 how, u8 1)`: the row wanted is chosen.
const TAKE_1: Known = Known(
    0x0232_E580,
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57],
);
const TAKE_2: Known = Known(
    0x02A2_8670,
    [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53],
);
/// `choose(screen, *const Target, u32 how)`: a widget is chosen.
const CHOOSE_1: Known = Known(
    0x0232_F300,
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54],
);
const CHOOSE_2: Known = Known(
    0x02A2_8820,
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57],
);
/// The table of the strip behind a row that can be chosen (a list's headings have none).
const STRIP: usize = 0x061A_0F90;

/// The two kinds of screen: where a node has its children and their count, its rows' count, the row
/// that is chosen and the one that is wanted; its functions, and the word they are called with.
struct Kind {
    children: usize,
    count: usize,
    rows: usize,
    current: usize,
    wanted: usize,
    how: u32,
    can: Known,
    take: Known,
    choose: Known,
}
const KINDS: [Kind; 2] = [
    Kind {
        children: 0x60,
        count: 0x68,
        rows: 0x1A8,
        current: 0x19C,
        wanted: 0x180,
        how: 3,
        can: CAN_1,
        take: TAKE_1,
        choose: CHOOSE_1,
    },
    Kind {
        children: 0x58,
        count: 0x60,
        rows: 0x198,
        current: 0x190,
        wanted: 0x178,
        how: 2,
        can: CAN_2,
        take: TAKE_2,
        choose: CHOOSE_2,
    },
];

/// A node: what it is of, and whether it listens (+0x48, then a byte at +0x20).
const NODE_OF: usize = 0x30;
const NODE_LIVE: usize = 0x48;
/// A widget: what it lies in, its parts, whether it is seen, its children.
const PARENT: usize = 0x70;
const PARTS: usize = 0x78;
const HIDDEN: usize = 0x148;
const SHOWN: [usize; 2] = [0x153, 0x155];
const IN_COUNT: usize = 0x16C;
const IN_LIST: usize = 0x170;

/// What `choose` is given.
#[repr(C)]
struct Target {
    widget: usize,
    rest: [i32; 4],
}

/// Read, if it can be.
fn rd<T: Copy>(at: usize) -> Option<T> {
    (at >= 0x1_0000 && readable(at, core::mem::size_of::<T>()))
        // SAFETY: checked just now; the game's own memory.
        .then(|| unsafe { core::ptr::read_unaligned(at as *const T) })
}

/// A list of so many places: each of them that is one.
fn each(list: usize, count: usize, most: usize) -> impl Iterator<Item = usize> {
    (0..if count <= most { count } else { 0 }).filter_map(move |i| rd::<usize>(list + i * 8))
}

fn listens(node: usize) -> bool {
    rd::<usize>(node + NODE_LIVE)
        .and_then(|p| rd::<u8>(p + 0x20))
        .is_some_and(|b| b != 0)
}

fn widget_of(node: usize) -> Option<usize> {
    let w = rd::<usize>(rd::<usize>(node + NODE_OF)? + 0x10)?;
    seen(w).then_some(w)
}

fn seen(w: usize) -> bool {
    rd::<usize>(w).is_some()
        && rd::<u32>(w + HIDDEN).is_some_and(|v| v & 0x400 == 0)
        && SHOWN.iter().all(|&o| rd::<u8>(w + o) == Some(1))
}

fn children(w: usize, most: usize) -> Option<(usize, usize)> {
    let count = usize::try_from(rd::<i32>(w + IN_COUNT)?).ok()?;
    ((1..=most).contains(&count)).then_some((rd::<usize>(w + IN_LIST)?, count))
}

/// What a widget lies in at last.
fn whole(mut w: usize) -> usize {
    for _ in 0..16 {
        match rd::<usize>(w + PARENT) {
            Some(p) if p != w && rd::<usize>(p).is_some() => w = p,
            _ => break,
        }
    }
    w
}

/// Left, top, width, height.
type Rect = [f32; 4];

fn holds([x, y, w, h]: Rect, p: [f32; 2]) -> bool {
    (x..=x + w).contains(&p[0]) && (y..=y + h).contains(&p[1])
}

/// Whether a row is wholly in its list: one that is half out would make the list roll, and the next
/// one come under a hand that has not moved.
fn within([x, y, w, h]: Rect, [cx, cy, cw, ch]: Rect) -> bool {
    const SLACK: f32 = 2.0;
    x >= cx - SLACK && y >= cy - SLACK && x + w <= cx + cw + SLACK && y + h <= cy + ch + SLACK
}

/// What covers more of the screen than this is not for the laser.
const MOST: f32 = 0.35;

/// What the laser is on.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Thing {
    kind: usize,
    screen: usize,
    /// The node with the rows, and the row; or none.
    row: Option<(usize, i32)>,
    widget: usize,
}

/// The smallest thing so far.
struct Best(f32, Option<Thing>);

impl Best {
    fn see(&mut self, rect: Rect, t: Thing) {
        let area = rect[2] * rect[3];
        if area > 0.0 && area < self.0 {
            *self = Best(area, Some(t));
        }
    }
}

/// The game's functions, all checked.
struct Ui(usize);

impl Ui {
    fn checked(base: usize) -> Result<Self, usize> {
        let all = [
            &BOUNDS,
            &ROLLS,
            &ROW_ID,
            &KINDS[0].can,
            &KINDS[0].take,
            &KINDS[0].choose,
            &KINDS[1].can,
            &KINDS[1].take,
            &KINDS[1].choose,
        ];
        match all.iter().find(|k| rd::<[u8; 8]>(base + k.0) != Some(k.1)) {
            Some(k) => Err(k.0),
            None => Ok(Self(base)),
        }
    }

    fn bounds(&self, w: usize) -> Option<Rect> {
        #[repr(C, align(16))]
        struct Out(Rect);
        let mut out = Out([0.0; 4]);
        // SAFETY: the function was checked, the widget is one that is seen, after the game's
        // tick.
        unsafe {
            let f: unsafe extern "system" fn(usize, *mut Rect) =
                core::mem::transmute(self.0 + BOUNDS.0);
            f(w, &mut out.0);
        }
        (out.0.iter().all(|v| v.is_finite()) && out.0[2] > 1.0e-4 && out.0[3] > 1.0e-4)
            .then_some(out.0)
    }

    fn can(&self, kind: usize, w: usize) -> bool {
        // (One that is still being made has no parts to ask.)
        let made = rd::<usize>(w + PARTS).is_some_and(|all| {
            let (list, n) = (rd::<usize>(all), rd::<u16>(all + 8));
            n == Some(0)
                || n.is_some_and(|n| n <= 64) && list.is_some_and(|l| rd::<usize>(l).is_some())
        });
        made && {
            // SAFETY: as in `bounds`.
            let f: unsafe extern "system" fn(usize) -> u8 =
                unsafe { core::mem::transmute(self.0 + KINDS[kind].can.0) };
            unsafe { f(w) != 0 }
        }
    }

    fn rolls(&self, w: usize) -> bool {
        // SAFETY: as in `bounds`.
        unsafe {
            let f: unsafe extern "system" fn(usize) -> usize =
                core::mem::transmute(self.0 + ROLLS.0);
            f(w) != 0
        }
    }

    fn row_id(&self, list: usize, i: usize) -> Option<i32> {
        // SAFETY: as in `bounds`; `i` is one of its children.
        let id = unsafe {
            let f: unsafe extern "system" fn(usize, i32) -> i32 =
                core::mem::transmute(self.0 + ROW_ID.0);
            f(list, i as i32)
        };
        (id != -1).then_some(id)
    }

    fn strip(&self, row: usize) -> bool {
        children(row, 64).is_some_and(|(list, n)| {
            each(list, n, 64).any(|c| rd::<usize>(c) == Some(self.0 + STRIP))
        })
    }

    /// The smallest row of a list under the laser. `rows`: how many the node says there are, for the
    /// list itself (a list whose rows stay, as the pause menu's first page, has nothing else to tell it
    /// by: they are its first children).
    fn row(
        &self,
        w: usize,
        at: [f32; 2],
        clip: Option<Rect>,
        rows: Option<usize>,
        depth: usize,
        best: &mut (f32, Option<i32>),
    ) {
        if depth > 5 || !seen(w) {
            return;
        }
        let Some((list, count)) = children(w, 512) else {
            return;
        };
        let rolls = self.rolls(w);
        let rows = if rolls {
            count
        } else {
            rows.filter(|&r| r <= count).unwrap_or(0)
        };
        // Headings have no strip; a list none of whose rows has one is taken as it is.
        let strips = !rolls
            || rows > 0 && each(list, rows, 512).any(|child| seen(child) && self.strip(child));
        for i in 0..count {
            let Some(child) = rd::<usize>(list + i * 8).filter(|&c| seen(c)) else {
                continue;
            };
            self.row(child, at, clip, None, depth + 1, best);
            if i >= rows || strips && !self.strip(child) {
                continue;
            }
            let Some(rect) = self
                .bounds(child)
                .filter(|&r| holds(r, at) && clip.is_none_or(|c| within(r, c)))
            else {
                continue;
            };
            let area = rect[2] * rect[3];
            if area < best.0 {
                if let Some(id) = self.row_id(w, i) {
                    *best = (area, Some(id));
                }
            }
        }
    }

    fn rows(&self, t: Thing, node: usize, rows: usize, at: [f32; 2], best: &mut Best) {
        let mut row = (best.0, None);
        self.row(t.widget, at, self.bounds(t.widget), Some(rows), 0, &mut row);
        if let (area, Some(id)) = row {
            best.see(
                [0.0, 0.0, area, 1.0],
                Thing {
                    row: Some((node, id)),
                    ..t
                },
            );
        }
    }

    /// Everything under a node that listens and can be chosen.
    fn walk(
        &self,
        kind: usize,
        screen: usize,
        node: usize,
        at: [f32; 2],
        depth: usize,
        best: &mut Best,
    ) {
        if depth > 6 || !listens(node) {
            return;
        }
        let k = &KINDS[kind];
        let count = usize::from(rd::<u16>(node + k.count).unwrap_or(0));
        if count == 0 {
            // A list of its own.
            let rows = rd::<u32>(node + k.rows).unwrap_or(0) as usize;
            if let Some(widget) = widget_of(node).filter(|&w| rows > 0 && self.can(kind, w)) {
                let t = Thing {
                    kind,
                    screen,
                    row: None,
                    widget,
                };
                self.rows(t, node, rows, at, best);
            }
            return;
        }
        let Some(list) = rd::<usize>(node + k.children) else {
            return;
        };
        for child in each(list, count, 256).filter(|&c| listens(c)) {
            let Some(widget) = widget_of(child) else {
                continue;
            };
            let more = rd::<u16>(child + k.count).unwrap_or(0) > 0;
            if more {
                self.walk(kind, screen, child, at, depth + 1, best);
            }
            if !self.can(kind, widget) {
                continue;
            }
            let t = Thing {
                kind,
                screen,
                row: None,
                widget,
            };
            let rows = rd::<u32>(child + k.rows).unwrap_or(0) as usize;
            if rows > 0 {
                self.rows(t, child, rows, at, best);
            } else if !more {
                if let Some(rect) = self.bounds(widget).filter(|&r| holds(r, at)) {
                    best.see(rect, t);
                }
            }
        }
    }

    /// What the laser is on, and whether there is a page that listens.
    /// (`at`: nowhere on the picture, only the second.)
    fn find(&self, at: Option<[f32; 2]>) -> (bool, Option<Thing>) {
        let (mut any, mut smallest) = (false, (MOST, None));
        for l in &LISTS {
            let (list, table) = (l[0].load(Ordering::Acquire), l[1].load(Ordering::Acquire));
            if list == 0 {
                continue;
            }
            if rd::<usize>(list) != Some(table) {
                // It has gone with what it was of.
                l[0].store(0, Ordering::Release);
                continue;
            }
            let (Some(count), Some(pages)) = (
                rd::<u32>(list + PAGES_COUNT),
                rd::<usize>(list + PAGES_LIST),
            ) else {
                continue;
            };
            // The page that is open is not always the last of them, but only it listens.
            for page in each(pages, count as usize, 64) {
                let (Some(n), Some(screens)) =
                    (rd::<u32>(page + SCREENS_COUNT), rd::<usize>(page + SCREENS))
                else {
                    continue;
                };
                for held in each(screens, n as usize, 64) {
                    let (Some(screen), Some(kind @ 0..=1)) =
                        (rd::<usize>(held), rd::<u8>(held + 8))
                    else {
                        continue;
                    };
                    if !listens(screen) {
                        continue;
                    }
                    any = true;
                    let Some(at) = at else {
                        continue;
                    };
                    let Some([x, y, w, h]) = widget_of(screen).and_then(|w| self.bounds(whole(w)))
                    else {
                        continue;
                    };
                    let mut best = Best(smallest.0 * w * h, None);
                    self.walk(
                        usize::from(kind),
                        screen,
                        screen,
                        [x + at[0] * w, y + at[1] * h],
                        0,
                        &mut best,
                    );
                    if let Best(area, Some(t)) = best {
                        smallest = (area / (w * h), Some(t));
                    }
                }
            }
        }
        (any, smallest.1)
    }

    fn choose(&self, t: Thing) {
        let k = &KINDS[t.kind];
        if t.row.is_none_or(|(node, _)| node != t.screen) {
            let target = Target {
                widget: t.widget,
                rest: [-1; 4],
            };
            // SAFETY: as in `bounds`; what was found just now, on the same screen.
            unsafe {
                let f: unsafe extern "system" fn(usize, *const Target, u32) =
                    core::mem::transmute(self.0 + k.choose.0);
                f(t.screen, &target, k.how);
            }
        }
        let Some((node, id)) = t.row else {
            return;
        };
        if rd::<i32>(node + k.current) == Some(id) || !writable(node + k.wanted, 8) {
            return;
        }
        // SAFETY: checked just now; the function takes the row from there.
        unsafe {
            core::ptr::write_unaligned((node + k.wanted) as *mut [i32; 2], [id, -1]);
            let f: unsafe extern "system" fn(usize, u32, u8) =
                core::mem::transmute(self.0 + k.take.0);
            f(node, k.how, 1);
        }
    }
}

// ---- When ----------------------------------------------------------------------------------------

/// The laser has to have moved this much on the picture for what it comes to to be chosen (a list that
/// rolls under a still hand is the stick's).
const MOVED: f32 = 0.008;
/// Looked at again after this.
const EVERY_US: u64 = 30_000;

struct Hand {
    next_us: u64,
    on: Option<Thing>,
    from: [f32; 2],
    presses: u32,
    beat: u32,
}

impl Hand {
    const NEW: Self = Self {
        next_us: 0,
        on: None,
        from: [-1.0; 2],
        presses: 0,
        beat: 0,
    };

    /// Whether `found` is to be chosen now.
    fn step(&mut self, found: Option<Thing>, at: [f32; 2], presses: u32) -> bool {
        let pressed = core::mem::replace(&mut self.presses, presses) != presses;
        if found.is_none() || found == self.on {
            // (The way to the next thing counts from here.)
            (self.on, self.from) = (found, at);
            return pressed && found.is_some();
        }
        let moved = (0..2).any(|i| (at[i] - self.from[i]).abs() > MOVED);
        if !moved && !pressed {
            return false;
        }
        (self.on, self.from) = (found, at);
        true
    }
}

static HAND: Cell<Hand> = Cell::new(Hand::NEW);
static TRIED: AtomicBool = AtomicBool::new(false);
static OK: AtomicBool = AtomicBool::new(false);
/// For the log: what was done after the game's tick, said by the home thread.
static PAGE_SEEN: AtomicBool = AtomicBool::new(false);
static CHOSEN: AtomicU32 = AtomicU32::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);

/// The host's words, if it has asked for the laser.
fn asked(b: usize) -> Option<Said> {
    // SAFETY: aligned words of the mapping of SIZE bytes, which stays.
    said(|off| unsafe { core::ptr::read_volatile((b + off) as *const u32) }).filter(|s| s.wanted)
}

/// After the game's tick, on its thread: nothing but a few words read unless one of its menus is open.
#[cfg(not(test))]
fn after_tick() {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 || !OK.load(Ordering::Acquire) || !crate::settled::stopped_now() {
        return;
    }
    let Some(s) = asked(b) else {
        return;
    };
    let now = viper_rt::sys::now_us();
    HAND.with(|h| {
        let pressed = s.presses != h.presses;
        if now < h.next_us && !pressed {
            return;
        }
        h.next_us = now + EVERY_US;
        let ui = Ui(viper_rt::hooks::game_base());
        let (any, found) = ui.find(s.at);
        if any {
            PAGE_SEEN.store(true, Ordering::Relaxed);
        }
        if h.step(found, s.at.unwrap_or([-1.0; 2]), s.presses) {
            if let Some(t) = found {
                ui.choose(t);
                let row = t.row.map_or(0, |(_, id)| u64::from(id as u32) | 1 << 32);
                LAST.store(row | (t.kind as u64) << 33, Ordering::Relaxed);
                CHOSEN.fetch_add(1, Ordering::Relaxed);
            }
        }
        // SAFETY: our own words of the block.
        unsafe {
            let put = |off: usize, v: u32| core::ptr::write_volatile((b + off) as *mut u32, v);
            if pressed && found.is_some() {
                put(HEARD, s.presses);
            }
            put(FOUND, u32::from(any) + u32::from(found.is_some()));
            fence(Ordering::SeqCst);
            h.beat = h.beat.wrapping_add(1);
            put(BEAT, h.beat);
        }
    });
}

/// Home thread, about once a frame, also in the game's menus.
#[cfg(not(test))]
pub fn tick() {
    let b = BLOCK.load(Ordering::Acquire);
    if b == 0 || asked(b).is_none() {
        return;
    }
    let base = viper_rt::hooks::game_base();
    if base == 0 {
        return;
    }
    // Once it is wanted, and before the first menu: the lists are only known as their pages come.
    if !TRIED.swap(true, Ordering::AcqRel) {
        let ready = match Ui::checked(base) {
            Err(rva) => Err(alloc::format!("unexpected code at game+{rva:#x}")),
            // SAFETY: the game's code as loaded, compared first.
            Ok(_) => unsafe {
                PAGES
                    .install(pages_entry as *const () as usize)
                    .and_then(|p| Ok((p, TICK.install(ticking as *const () as usize)?)))
            },
        };
        match ready {
            Ok((pages, tick)) => {
                OK.store(true, Ordering::Release);
                viper::log!("vr menu laser: ready (pages: {pages}; the game's tick: {tick})");
            }
            Err(e) => viper::log!("vr menu laser: NOT ready: {e}: the game's menus are left alone"),
        }
    }
    let n = CHOSEN.load(Ordering::Relaxed);
    let before = SAID.load(Ordering::Relaxed);
    if PAGE_SEEN.load(Ordering::Relaxed) && before == 0 {
        SAID.store(1, Ordering::Relaxed);
        viper::log!("vr menu laser: a page of the game's menus listens");
    } else if n >= before && (1..12).contains(&before) {
        SAID.store(n + 1, Ordering::Relaxed);
        let last = LAST.load(Ordering::Relaxed);
        viper::log!(
            "vr menu laser: {n} chosen, the last a {} (kind {})",
            if last >> 32 & 1 != 0 {
                alloc::format!("row, {}", last as u32 as i32)
            } else {
                "thing of its own".into()
            },
            last >> 33
        );
    }
}

pub fn unload() {
    PAGES.release();
    TICK.release();
}

/// For the log; nothing while it was never in.
pub fn note() -> alloc::string::String {
    if !TICK.installed() {
        return alloc::string::String::new();
    }
    alloc::format!(
        " | menu laser: {} chosen, {} lists of pages",
        CHOSEN.load(Ordering::Relaxed),
        LISTS
            .iter()
            .filter(|l| l[0].load(Ordering::Relaxed) != 0)
            .count()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_host_says_is_taken_whole() {
        let mut w = [0u32; SIZE / 4];
        assert_eq!(said(|o| w[o / 4]), None);
        (w[0], w[1], w[2], w[3]) = (MAGIC, VERSION, 2, 3);
        (w[4], w[5], w[6]) = (0.25f32.to_bits(), 0.75f32.to_bits(), 7);
        let all = Said {
            wanted: true,
            at: Some([0.25, 0.75]),
            presses: 7,
        };
        assert_eq!(said(|o| w[o / 4]), Some(all));
        // The hand points elsewhere; a place that is none; the setting off.
        w[3] = 2;
        assert_eq!(said(|o| w[o / 4]), Some(Said { at: None, ..all }));
        (w[3], w[4]) = (3, f32::NAN.to_bits());
        assert_eq!(said(|o| w[o / 4]).unwrap().at, None);
        w[3] = 0;
        assert!(!said(|o| w[o / 4]).unwrap().wanted);
        // Half written.
        w[2] = 3;
        assert_eq!(said(|o| w[o / 4]), None);
    }

    fn thing(id: i32) -> Option<Thing> {
        Some(Thing {
            kind: 0,
            screen: 1,
            row: Some((2, id)),
            widget: 3,
        })
    }

    #[test]
    fn a_thing_is_chosen_when_the_laser_comes_to_it() {
        let mut h = Hand::NEW;
        assert!(h.step(thing(4), [0.5, 0.5], 0));
        // It stays there, and the stick may move on.
        assert!((0..50).all(|i| !h.step(thing(4), [0.5 + i as f32 * 1.0e-4, 0.5], 0)));
        // The list rolls under a hand that trembles.
        assert!(!h.step(thing(5), [0.503, 0.5], 0));
        // The hand goes to the next.
        assert!(h.step(thing(6), [0.5, 0.54], 0));
        // The trigger chooses what it is on, also after the stick.
        assert!(h.step(thing(6), [0.5, 0.54], 1) && !h.step(thing(6), [0.5, 0.54], 1));
        // Nothing there; and back.
        assert!(!h.step(None, [0.9, 0.54], 2));
        assert!(h.step(thing(6), [0.5, 0.54], 2));
    }

    #[test]
    fn the_smallest_counts_and_what_covers_the_screen_does_not() {
        let mut b = Best(MOST * 1920.0 * 1080.0, None);
        b.see([0.0, 0.0, 1920.0, 1080.0], thing(1).unwrap());
        assert_eq!(b.1, None);
        b.see([100.0, 100.0, 600.0, 400.0], thing(2).unwrap());
        b.see([120.0, 120.0, 300.0, 40.0], thing(3).unwrap());
        b.see([100.0, 100.0, 500.0, 400.0], thing(4).unwrap());
        assert_eq!(b.1, thing(3));
        let clip = [100.0, 100.0, 300.0, 400.0];
        assert!(within([100.0, 460.0, 300.0, 41.0], clip));
        assert!(!within([100.0, 470.0, 300.0, 40.0], clip));
        assert!(holds(clip, [100.0, 500.0]) && !holds(clip, [99.0, 300.0]));
    }
}
