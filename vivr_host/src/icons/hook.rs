//! Hands the movie with the Quest's icons to the game.
//!
//! The game's Scaleform asks one function, through a pointer, for the address of every movie it
//! loads. [`install`] puts [`movie_address`] in that pointer. The game's store hands a movie over as
//! an address in memory; when that movie is the icon movie, a copy with our icons is made. A movie
//! that later loads the icon movie by name is answered with the copy's address. Nothing else about
//! a request changes.
//!
//! A second hook ([`class_lookup`]) answers the game's lookup of an icon class with a live icon that
//! holds the look of every place and shows the one of now ([`super::place`]), so what is already on
//! screen follows the player.

use std::ffi::{c_char, c_void, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows::Win32::System::Memory::{
    VirtualProtect, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
    PAGE_READWRITE,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use super::font::Fonts;
use super::{
    draw, gfx, icon_class, icon_number, place, with_looks, Glyph, Layout, Place, Refusal,
    ICON_CLASS, LIVE_PLATFORM, LOOK_MARKERS, LOOK_PROBE,
};
use crate::log;

// Game 1.0.2.1. Found by larp and Darner (`KNOWN_BUILDS` in vodka-continued's
// `crates/larp-game/src/lib.rs`).
/// The pointer through which Scaleform calls the function that builds a movie's address from a
/// request.
const ADDRESS_BUILDER_RVA: usize = 0x62F_3388;
/// The function that assigns C text to a Scaleform string.
const STRING_ASSIGN_RVA: usize = 0xEB_BA60;
/// Scaleform's `ApplicationDomain.getDefinition(name)`, through which the game's movies look up
/// each icon's class as they show it ...
const CLASS_LOOKUP_RVA: usize = 0x58F_2B90;
/// ... and its first instructions, whole, none of them relative: `push rsi; push rdi; push rbx;
/// sub rsp, 60h`.
const CLASS_LOOKUP_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60];

/// The size of the buffer a string's text is read into: 511 bytes and its NUL at most.
const TEXT_BUFFER_BYTES: usize = 512;
/// The largest movie copied: the icon movie is 28 KB (1.0.2.1), and a larger one costs a copy and a
/// parse on the loading thread for nothing.
const LARGEST_MOVIE_BYTES: usize = 256 << 10;
/// The most distinct icon movies drawn in one run; the game has one.
const MOST_DRAWN: usize = 8;
/// The most places in the store remembered at once; the oldest go first.
const MOST_STORED: usize = 64;
/// A Scaleform string is a pointer to a block, with flags in these bits (seen in 1.0.2.1).
const STRING_FLAG_MASK: usize = 3;
/// Where the text starts in a string's block, after a size and a count (seen there too).
const STRING_TEXT_OFFSET_BYTES: usize = 12;

/// A Scaleform string: a pointer to a block, with flags in its low bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
struct UiString(usize);

/// The start of what Scaleform passes to describe the movie it wants: the kind of request and the
/// movie's name. The parent's path follows, and is not read.
#[repr(C)]
struct Location {
    kind: u32,
    name: UiString,
}

const _: () =
    assert!(std::mem::offset_of!(Location, kind) == 0 && std::mem::offset_of!(Location, name) == 8);

/// Request kind 0: the store has just read the movie into memory. (Kinds as seen in the game's
/// requests while its first screen loads, 1.0.2.1.)
const HANDED_OVER: u32 = 0;
/// Request kind 3: a movie loads another movie by name.
const LOADED_BY_A_MOVIE: u32 = 3;

type BuildAddress = unsafe extern "system" fn(*mut c_void, *mut UiString, *const Location);
type AssignString = unsafe extern "system" fn(*mut UiString, *const c_char);
type ClassLookup = unsafe extern "system" fn(usize, usize, *mut u32, *const u8, u32);

/// The game's own functions, and the player's layout; set once before the pointer is replaced.
struct Title {
    build_address: BuildAddress,
    assign_string: AssignString,
    layout: Layout,
}

static TITLE: OnceLock<Title> = OnceLock::new();
/// `ApplicationDomain.getDefinition` as it was.
static CLASS_LOOKUP: AtomicUsize = AtomicUsize::new(0);
/// Set after a panic of ours: from then on no movie is served, and the icons show one look.
static OFF: AtomicBool = AtomicBool::new(false);

/// Runs `f` unless a panic of ours came before; what it gives, or nothing after one.
fn safely<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    if OFF.load(Ordering::Relaxed) {
        return None;
    }
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        OFF.store(true, Ordering::Relaxed);
        log!("icons: PANIC: no more Quest icons are handed to the game in this run");
        None
    })
}

/// A movie the store handed over, and the copy with our icons (`None`: it could not be made).
struct Drawn {
    original: Box<[u8]>,
    served: Option<&'static [u8]>,
}

/// Where the store keeps a movie we serve a copy of.
struct Stored {
    tag: String,
    address: usize,
    len: usize,
    served: &'static [u8],
}

/// A copy is never freed: the game may read it for as long as it runs.
struct Kept {
    drawn: Vec<Drawn>,
    stored: Vec<Stored>,
}

/// Held only to look up or change an entry: never across a call into the game, a drawing or a log
/// line.
static KEPT: Mutex<Kept> = Mutex::new(Kept {
    drawn: Vec::new(),
    stored: Vec::new(),
});

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `address` is in a section of the image at `base` that holds code.
///
/// # Safety
/// A mapped PE image, its headers readable.
unsafe fn is_code(base: usize, address: usize) -> bool {
    let u32_at = |at: usize| (at as *const u32).read_unaligned() as usize;
    let u16_at = |at: usize| (at as *const u16).read_unaligned() as usize;
    const EXECUTE: usize = 0x2000_0000; // IMAGE_SCN_MEM_EXECUTE
    let nt = base + u32_at(base + 0x3C);
    let sections = nt + 24 + u16_at(nt + 20);
    (0..u16_at(nt + 6))
        .map(|i| sections + 40 * i)
        .any(|section| {
            let start = base + u32_at(section + 12);
            u32_at(section + 36) & EXECUTE != 0
                && (start..start + u32_at(section + 8)).contains(&address)
        })
}

/// The game 1.0.2.1 was mapped at `base` by the thread this runs on; none of its code has run, and
/// nobody else writes to it now. Setting `quest_icons`.
pub(crate) fn install(base: usize) {
    REACHED.store(true, Ordering::Relaxed);
    let c = crate::config::get();
    if !c.quest_icons {
        return;
    }
    let layout = Layout {
        easy: c.easy_controls,
        stick_drive: c.stick_drive,
    };
    // SAFETY: as the caller says.
    match unsafe { place_hooks(base, layout) } {
        Ok(()) => log!("icons: the game's prompts will show the Quest controllers ({layout:?})"),
        Err(why) => log!("icons: {why}: the game's prompts are left as they are"),
    }
}

/// [`install`] ran: the game was seen as it loaded, with nobody else writing to it.
static REACHED: AtomicBool = AtomicBool::new(false);

/// Once the game has been found: says why the prompts stay as they are, if they were to change.
pub(crate) fn tell_if_left_out() {
    if crate::config::get().quest_icons && !REACHED.load(Ordering::Relaxed) {
        log!("icons: start_fixes is off, or the game was not seen as it loaded: its prompts are left as they are");
    }
}

/// # Safety
/// As [`install`] says; nothing is written unless all that it reads is as expected.
unsafe fn place_hooks(base: usize, layout: Layout) -> Result<(), &'static str> {
    let slot = (base + ADDRESS_BUILDER_RVA) as *mut usize;
    let build_address = slot.read_volatile();
    let assign_string = base + STRING_ASSIGN_RVA;
    if !is_code(base, build_address) || !is_code(base, assign_string) {
        return Err("the pointer for the movies' addresses is not the game's own");
    }
    let lookup = base + CLASS_LOOKUP_RVA;
    if (lookup as *const [u8; CLASS_LOOKUP_ENTRY.len()]).read_unaligned() != CLASS_LOOKUP_ENTRY {
        return Err("the game's class lookup does not start as expected");
    }
    let title = Title {
        build_address: std::mem::transmute::<usize, BuildAddress>(build_address),
        assign_string: std::mem::transmute::<usize, AssignString>(assign_string),
        layout,
    };
    TITLE
        .set(title)
        .map_err(|_| "the hooks were placed already")?;
    // The lookup first: without it no icon would know its look, and the movie is not touched.
    let hook = class_lookup as *const () as usize;
    detour(lookup, &CLASS_LOOKUP_ENTRY, hook, &CLASS_LOOKUP)?;
    let mut old = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old).is_err() {
        return Err("the pointer for the movies' addresses could not be made writable");
    }
    slot.write_volatile(movie_address as *const () as usize);
    let _ = VirtualProtect(slot.cast(), 8, old, &mut old);
    Ok(())
}

/// Has the function at `site` run `hook` instead; `original` gets the address of what runs it as it
/// was. `entry`: its first instructions, whole and none of them relative, 5 bytes or more.
///
/// # Safety
/// Mapped code that starts with `entry` and that nobody runs or writes to now; `hook` has its
/// signature.
unsafe fn detour(
    site: usize,
    entry: &[u8],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), &'static str> {
    let Some(page) = crate::loader::alloc_near(site) else {
        return Err("no memory free within 2 GB of the game");
    };
    // [page: jmp hook] [page + 64: the first instructions; jmp to what follows them]
    let (before, len) = (page + 64, entry.len());
    crate::loader::write_abs_jmp(page, hook);
    std::ptr::copy_nonoverlapping(entry.as_ptr(), before as *mut u8, len);
    crate::loader::write_abs_jmp(before + len, site + len);
    let mut old = PAGE_PROTECTION_FLAGS(0);
    let _ = VirtualProtect(page as *const c_void, 4096, PAGE_EXECUTE_READ, &mut old);
    original.store(before, Ordering::SeqCst);
    let at = site as *const c_void;
    if VirtualProtect(at, len, PAGE_EXECUTE_READWRITE, &mut old).is_err() {
        return Err("the game's code could not be made writable");
    }
    // Within reach by `alloc_near`; traps over what is left of the last instruction.
    let jump = (page as i64 - (site as i64 + 5)) as i32;
    std::ptr::write_bytes(site as *mut u8, 0xCC, len);
    (site as *mut u8).write(0xE9);
    ((site + 1) as *mut i32).write_unaligned(jump);
    let _ = VirtualProtect(at, len, old, &mut old);
    let _ = FlushInstructionCache(GetCurrentProcess(), Some(at), len);
    Ok(())
}

/// A movie in memory, as the game's address text names it:
/// `memory:$<address, hex>,<length>,<number>:<tag>`.
#[derive(Debug, PartialEq, Eq)]
struct InMemory<'a> {
    address: usize,
    len: usize,
    tag: &'a str,
}

impl<'a> InMemory<'a> {
    /// `None` when the text names no movie, or one shorter than a movie's header or larger than
    /// this module copies.
    fn parse(text: &'a str) -> Option<Self> {
        let (fields, tag) = text.strip_prefix("memory:$")?.split_once(':')?;
        let mut fields = fields.split(',');
        let address = usize::from_str_radix(fields.next()?, 16).ok()?;
        let len: usize = fields.next()?.parse().ok()?;
        (address != 0 && (gfx::HEADER_BYTES..=LARGEST_MOVIE_BYTES).contains(&len)).then_some(Self {
            address,
            len,
            tag,
        })
    }
}

/// The address text for our movie, tagged with the name the movie was asked for by. With the
/// store's own tag in the text instead, the game's screen stayed black (1.0.2.1, measured by
/// Darner).
fn address_text(movie: &[u8], name: &str) -> Option<CString> {
    CString::new(format!(
        "memory:${:016X},{},0:darner:{name}",
        movie.as_ptr() as usize,
        movie.len()
    ))
    .ok()
}

/// The text of a Scaleform string, read into a buffer of our own.
struct UiText {
    bytes: [u8; TEXT_BUFFER_BYTES],
    len: usize,
}

impl UiText {
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }

    /// The text of `string`. `None` when it is empty, does not fit the buffer with its NUL, or is
    /// not UTF-8.
    ///
    /// # Safety
    /// `string` is a live Scaleform string that no other thread changes.
    unsafe fn read(string: UiString) -> Option<Self> {
        let block = string.0 & !STRING_FLAG_MASK;
        if block == 0 {
            return None;
        }
        let from = block.checked_add(STRING_TEXT_OFFSET_BYTES)? as *const u8;
        let mut text = Self {
            bytes: [0; TEXT_BUFFER_BYTES],
            len: 0,
        };
        for at in 0..TEXT_BUFFER_BYTES {
            // (The text ends in a NUL, and the read stops at it.)
            let byte = from.add(at).read();
            if byte == 0 {
                text.len = at;
                return (!text.as_str().is_empty()).then_some(text);
            }
            text.bytes[at] = byte;
        }
        None
    }
}

/// A copy of the movie at `memory`; `None` when its header does not name an uncompressed movie of
/// that length. (Copied, since the store uses its buffer again.)
///
/// # Safety
/// `memory` names bytes the game holds readable for this call.
unsafe fn copy_of(memory: &InMemory) -> Option<Box<[u8]>> {
    let from = memory.address as *const u8;
    let header = from.cast::<[u8; gfx::HEADER_BYTES]>().read_unaligned();
    gfx::names_movie(&header, memory.len)
        .then(|| std::slice::from_raw_parts(from, memory.len).into())
}

/// The icon numbers of every movie served, as bits; none until one is made.
static EXPORTED: AtomicU64 = AtomicU64::new(0);

/// The movie with our icons in place of the game's `original`, made once for each distinct one.
/// `None` when it is not the icon movie, or our icons cannot be drawn in it.
fn served_for(original: &[u8], layout: Layout) -> Option<&'static [u8]> {
    let before = |kept: &Kept| {
        kept.drawn
            .iter()
            .find(|drawn| *drawn.original == *original)
            .map(|drawn| drawn.served)
    };
    {
        let kept = kept();
        if let Some(served) = before(&kept) {
            return served;
        }
        if kept.drawn.len() >= MOST_DRAWN {
            return None;
        }
    }
    // (Most movies are not it: told apart before a font is opened.)
    let made = match super::read_icons(original) {
        Err(Refusal::NotIconMovie) => return None,
        Err(why) => Err(why),
        Ok(_) => {
            let fonts = Fonts::open();
            draw_all(original, &|character| fonts.glyph(character), layout)
        }
    };
    let mut kept = kept();
    if let Some(served) = before(&kept) {
        return served;
    }
    let (served, told) = match made {
        Ok((movie, numbers)) => {
            // (Made here, on the loading thread, not in the middle of a frame.)
            live_names();
            EXPORTED.fetch_or(numbers, Ordering::Relaxed);
            let movie: &'static [u8] = Box::leak(movie.into_boxed_slice());
            (Some(movie), Ok((numbers.count_ones(), movie.len())))
        }
        Err(why) => (None, Err(why)),
    };
    kept.drawn.push(Drawn {
        original: original.into(),
        served,
    });
    drop(kept);
    match told {
        Ok((icons, bytes)) => log!("icons: the Quest controllers are drawn into the game's icon movie ({icons} icons, {bytes} bytes)"),
        Err(why) => log!("icons: the game's icon movie could not be drawn ({why:?}): its prompts keep the Xbox pictures"),
    }
    served
}

/// The icon movie `original` with the looks of every place, and the numbers of its icons.
fn draw_all(
    original: &[u8],
    glyph: &dyn Fn(char) -> Option<Glyph>,
    layout: Layout,
) -> Result<(Vec<u8>, u64), Refusal> {
    let mut looks: [Vec<u8>; Place::ALL.len()] = Default::default();
    for (look, place) in looks.iter_mut().zip(Place::ALL) {
        *look = draw::draw(original, glyph, place, layout)?;
    }
    with_looks(original, &looks, layout)
}

/// Keeps the copy served of the movie at `memory` when it is the icon movie, and forgets what the
/// store kept under its tag before.
///
/// # Safety
/// `memory` names bytes the game holds readable for this call.
unsafe fn keep(memory: &InMemory, layout: Layout) {
    let served = copy_of(memory).and_then(|original| served_for(&original, layout));
    let mut kept = kept();
    kept.stored.retain(|stored| stored.tag != memory.tag);
    let Some(served) = served else {
        return;
    };
    if kept.stored.len() >= MOST_STORED {
        kept.stored.remove(0);
    }
    kept.stored.push(Stored {
        tag: memory.tag.to_owned(),
        address: memory.address,
        len: memory.len,
        served,
    });
}

/// Answers a movie that loads the icon movie by name with our copy.
///
/// # Safety
/// `out` and `name` are the caller's answer and its record's name, both live Scaleform strings.
unsafe fn serve(title: &Title, out: *mut UiString, name: UiString, memory: &InMemory) {
    static SAID: AtomicBool = AtomicBool::new(false);
    let served = kept()
        .stored
        .iter()
        .find(|s| s.tag == memory.tag && s.address == memory.address && s.len == memory.len)
        .map(|s| s.served);
    let Some(movie) = served else {
        return;
    };
    let Some(text) = UiText::read(name).and_then(|name| address_text(movie, name.as_str())) else {
        return;
    };
    // (As the game's function has just assigned it; the text is copied.)
    (title.assign_string)(out, text.as_ptr());
    if !SAID.swap(true, Ordering::Relaxed) {
        log!("icons: the game loads its icon movie with the Quest controllers");
    }
}

/// The game's movie address function, with the icon movie's address replaced by our copy's. Called
/// from any thread that loads a movie, not on each frame.
unsafe extern "system" fn movie_address(
    this: *mut c_void,
    out: *mut UiString,
    location: *const Location,
) {
    let Some(title) = TITLE.get() else {
        return;
    };
    // SAFETY: the game's own function with its own arguments; then the caller's record and its
    // answer, which the caller owns for this call.
    (title.build_address)(this, out, location);
    if out.is_null() || location.is_null() {
        return;
    }
    let Location { kind, name } = location.read_unaligned();
    if kind != HANDED_OVER && kind != LOADED_BY_A_MOVIE {
        return;
    }
    safely(|| {
        let answer = UiText::read(out.read_unaligned())?;
        let memory = InMemory::parse(answer.as_str())?;
        if kind == HANDED_OVER {
            keep(&memory, title.layout);
        } else {
            serve(title, out, name, &memory);
        }
        Some(())
    });
}

/// A Scaleform value, as the lookup answers: its kind in the low 5 bits of the first word, an
/// object's pointer at +10h.
const VALUE_KIND_MASK: u32 = 0x1F;
const VALUE_OBJECT: u32 = 0xC;
const VALUE_OBJECT_OFFSET_WORDS: usize = 4;

/// Whether the lookup's answer at `out` is a class it found: an object with a pointer.
///
/// # Safety
/// `out` points at a value of at least `VALUE_OBJECT_OFFSET_WORDS + 2` words.
unsafe fn holds_object(out: *const u32) -> bool {
    let object = out.add(VALUE_OBJECT_OFFSET_WORDS).cast::<usize>();
    *out & VALUE_KIND_MASK == VALUE_OBJECT && object.read_unaligned() != 0
}

/// The live class name of each icon number, made once.
fn live_names() -> &'static [Box<[u8]>] {
    static NAMES: OnceLock<Vec<Box<[u8]>>> = OnceLock::new();
    NAMES.get_or_init(|| {
        (0..u64::BITS)
            .map(|number| icon_class(LIVE_PLATFORM, number).into_boxed_slice())
            .collect()
    })
}

/// The class to look up in place of `name` (nothing in it can panic but [`place::now`], and it goes on
/// after a panic of ours: a movie already served needs its classes): an icon class of the game's becomes that icon's live
/// class, when the movie served has it; the live icons' probe becomes the marker of the place of
/// now.
fn redirected(name: &[u8]) -> Option<&'static [u8]> {
    if name == LOOK_PROBE {
        // After a panic, one look: the live icons on screen go on asking, and need an answer.
        let now = safely(|| Some(place::now())).unwrap_or_default();
        let bit = 1 << now as u32;
        if SHOWN.load(Ordering::Relaxed) & bit == 0 {
            SHOWN.fetch_or(bit, Ordering::Relaxed);
        }
        return Some(LOOK_MARKERS[now as usize]);
    }
    name.strip_prefix(ICON_CLASS)?;
    let number = icon_number(name).filter(|&number| number < u64::BITS)?;
    if EXPORTED.load(Ordering::Relaxed) & (1 << number) == 0 {
        return None;
    }
    live_names().get(number as usize).map(|name| &**name)
}

/// The places whose look an icon on screen has shown, as bits.
static SHOWN: AtomicU32 = AtomicU32::new(0);

/// Logs each place's look once in a run, after an icon on screen has first shown it. From a thread of
/// ours, now and then: a log line is too slow for the lookup itself.
pub(crate) fn tell_shown() {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let shown = SHOWN.load(Ordering::Relaxed);
    let new = shown & !TOLD.swap(shown, Ordering::Relaxed);
    for place in Place::ALL {
        if new & (1 << place as u32) != 0 {
            log!("icons: an icon on screen has shown the buttons for {place:?}");
        }
    }
}

/// In place of Scaleform's `ApplicationDomain.getDefinition(name)`: an icon class of the game's is
/// looked up as its live class ([`redirected`]); by the game's own name when that lookup does not
/// answer with a class, as for a movie we did not serve. Each icon on screen calls it on each frame.
unsafe extern "system" fn class_lookup(
    vm: usize,
    domain: usize,
    out: *mut u32,
    name: *const u8,
    len: u32,
) {
    // SAFETY: the function as it was, same signature and arguments; the caller's name, `len` bytes
    // long, is alive for the call, and a name of ours for as long as the process.
    let original: ClassLookup = std::mem::transmute(CLASS_LOOKUP.load(Ordering::Acquire));
    if !out.is_null() && !name.is_null() && (1..=256).contains(&len) {
        let asked = std::slice::from_raw_parts(name, len as usize);
        if let Some(ours) = redirected(asked) {
            original(vm, domain, out, ours.as_ptr(), ours.len() as u32);
            if holds_object(out) {
                return;
            }
        }
    }
    original(vm, domain, out, name, len)
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::super::fixtures::{square, title_like};
    use super::*;

    const LAYOUT: Layout = Layout {
        easy: true,
        stick_drive: true,
    };

    /// A Scaleform string block: twelve bytes of header, then the text and its NUL.
    fn block(text: &[u8]) -> Vec<u64> {
        let mut bytes = [&[0u8; 12], text, &[0]].concat();
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        bytes
            .chunks(8)
            .map(|word| u64::from_le_bytes(word.try_into().unwrap()))
            .collect()
    }

    fn string(block: &[u64]) -> UiString {
        UiString(block.as_ptr() as usize)
    }

    #[test]
    fn an_address_in_memory_is_read_and_others_are_not() {
        let read = InMemory::parse("memory:$00000000DEADBEEF,300,0:tag-one").unwrap();
        assert_eq!(
            (read.address, read.len, read.tag),
            (0xDEAD_BEEF, 300, "tag-one")
        );
        for text in [
            "disk:/our/movie",
            "memory:$0000000000000000,10,0:tag",
            "memory:$00000000DEADBEEF,7,0:tag",
            "memory:$00000000DEADBEEF,ten,0:tag",
            "memory:$00000000DEADBEEF,10,0",
            "memory:$00000000DEADBEEF,262145,0:tag",
            "memory:$XYZ,10,0:tag",
        ] {
            assert_eq!(InMemory::parse(text), None, "{text}");
        }
        let movie = [1u8; 9];
        let text = address_text(&movie, "our.movie").unwrap();
        let back = InMemory::parse(text.to_str().unwrap()).unwrap();
        assert_eq!(
            (back.address, back.len, back.tag),
            (movie.as_ptr() as usize, 9, "darner:our.movie")
        );
    }

    #[test]
    fn a_strings_text_is_read_whatever_its_flag_bits_and_never_past_the_buffer() {
        let read = |string| unsafe { UiText::read(string) }.map(|t| t.as_str().to_owned());
        let text = block(b"memory:$1,2,0:tag");
        assert_eq!(
            read(UiString(string(&text).0 | 2)).as_deref(),
            Some("memory:$1,2,0:tag")
        );
        let longest = vec![b'a'; TEXT_BUFFER_BYTES - 1];
        assert!(read(string(&block(&longest))).is_some());
        for none in [vec![], vec![b'a'; TEXT_BUFFER_BYTES], vec![0xFF, 0xFE]] {
            assert!(read(string(&block(&none))).is_none(), "{}", none.len());
        }
        assert!(read(UiString(1)).is_none() && read(UiString(usize::MAX)).is_none());
    }

    /// Stands in for the game's function: the answer is the string its first argument names.
    unsafe extern "system" fn build_address(
        this: *mut c_void,
        out: *mut UiString,
        _: *const Location,
    ) {
        out.write(UiString(this as usize));
    }

    static ASSIGNED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    unsafe extern "system" fn assign_string(_: *mut UiString, text: *const c_char) {
        let text = CStr::from_ptr(text).to_str().unwrap().to_owned();
        ASSIGNED.lock().unwrap().push(text);
    }

    /// Asks the hook as Scaleform would; the texts the hook assigned.
    fn ask(kind: u32, answer: &[u64]) -> Vec<String> {
        let name = block(b"our.movie");
        let location = Location {
            kind,
            name: string(&name),
        };
        let mut out = UiString(0);
        unsafe { movie_address(answer.as_ptr() as *mut c_void, &mut out, &location) };
        assert_eq!(out.0, answer.as_ptr() as usize);
        std::mem::take(&mut *ASSIGNED.lock().unwrap())
    }

    fn in_memory(movie: &[u8], tag: &str) -> Vec<u64> {
        let at = movie.as_ptr() as usize;
        block(format!("memory:${at:016X},{},0:{tag}", movie.len()).as_bytes())
    }

    #[test]
    fn a_movie_loaded_by_name_is_answered_with_our_copy_of_what_the_store_holds() {
        let none: [String; 0] = [];
        let title = Title {
            build_address,
            assign_string,
            layout: LAYOUT,
        };
        assert!(TITLE.set(title).is_ok());
        let icons = title_like();
        let again = icons.clone();
        // Drawn with the fonts of the machine the game runs on; here, with letters of our own (the
        // one that runs the tests may have none).
        let (movie, numbers) = draw_all(&icons, &square, LAYOUT).unwrap();
        EXPORTED.store(numbers, Ordering::Relaxed);
        kept().drawn.push(Drawn {
            original: icons.clone().into(),
            served: Some(Box::leak(movie.into_boxed_slice())),
        });
        let other = [&b"GFX\x0b"[..], &13u32.to_le_bytes(), &[0; 5]].concat();
        let (one, two) = (in_memory(&icons, "tag-one"), in_memory(&again, "tag-two"));
        // Nothing is in the store yet: the game's answer stands.
        assert_eq!(ask(3, &one), none);
        assert_eq!(ask(0, &one), none);
        let served = ask(3, &one);
        assert_eq!(served.len(), 1);
        let ours = InMemory::parse(&served[0]).unwrap();
        assert_eq!(ours.tag, "darner:our.movie");
        assert_ne!(ours.address, icons.as_ptr() as usize);
        // Only a movie loaded by a movie is answered with the copy.
        assert_eq!(ask(2, &one), none);
        // The same movie under another tag shares the copy.
        assert_eq!(ask(0, &two), none);
        assert_eq!(ask(3, &two), served);
        // The tag at another address is not the movie the copy was made of.
        assert_eq!(ask(3, &in_memory(&again, "tag-one")), none);
        // Another movie handed over under the tag ends the copy's use there.
        assert_eq!(ask(0, &in_memory(&other, "tag-one")), none);
        assert_eq!(ask(3, &one), none);
        assert_eq!(ask(3, &two), served);

        // An icon's class is looked up as its live class, if the movie served has it.
        let number = numbers.trailing_zeros();
        let class = |number: u32| [ICON_CLASS, number.to_string().as_bytes()].concat();
        assert_eq!(
            redirected(&class(number)),
            Some(&*icon_class(LIVE_PLATFORM, number))
        );
        let missing = (0..u64::BITS).find(|&n| numbers & (1 << n) == 0).unwrap();
        // A panic of ours ends the changes of look, not the answers to icons already on screen.
        OFF.store(true, Ordering::Relaxed);
        assert_eq!(redirected(LOOK_PROBE), Some(LOOK_MARKERS[0]));
        assert!(redirected(&class(number)).is_some());
        OFF.store(false, Ordering::Relaxed);
        for name in [
            &class(missing)[..],
            &class(64),
            b"platform_xbsx.input_icons.Main",
            b"rockstar.input_icons.InputIconV2",
        ] {
            assert_eq!(redirected(name), None, "{name:?}");
        }
    }

    /// What the stand-in answers for a name of ours: 0 found, 1 a null object, 2 something else.
    static ANSWER: AtomicU32 = AtomicU32::new(0);
    static ASKED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

    fn value(kind: u32, object: u32) -> [u32; 8] {
        [kind, 0, 0, 0, object, 0, 0, 0]
    }

    unsafe extern "system" fn stand_in(
        _: usize,
        _: usize,
        out: *mut u32,
        name: *const u8,
        len: u32,
    ) {
        let name = std::slice::from_raw_parts(name, len as usize).to_vec();
        let ours = LOOK_MARKERS.contains(&&*name);
        ASKED.lock().unwrap().push(name);
        let answer = match (ours, ANSWER.load(Ordering::Relaxed)) {
            (false, _) => value(VALUE_OBJECT, 0x7171),
            (true, 0) => value(VALUE_OBJECT, 0x42),
            (true, 1) => value(VALUE_OBJECT, 0),
            (true, _) => value(0, 0x42),
        };
        out.cast::<[u32; 8]>().write_unaligned(answer);
    }

    /// The detour itself too: a function that starts as the game's does.
    #[test]
    fn a_lookup_of_ours_that_finds_no_class_falls_back_to_the_games_name() {
        use windows::Win32::System::Memory::{VirtualAlloc, MEM_COMMIT, MEM_RESERVE};
        // The entry, then `add rsp, 60h; pop rbx; pop rdi; pop rsi; jmp stand_in`.
        let site = unsafe {
            let kind = MEM_COMMIT | MEM_RESERVE;
            let site = VirtualAlloc(None, 4096, kind, PAGE_EXECUTE_READWRITE) as usize;
            let code = [
                &CLASS_LOOKUP_ENTRY[..],
                &[0x48, 0x83, 0xC4, 0x60, 0x5B, 0x5F, 0x5E],
            ]
            .concat();
            std::ptr::copy_nonoverlapping(code.as_ptr(), site as *mut u8, code.len());
            crate::loader::write_abs_jmp(site + code.len(), stand_in as *const () as usize);
            let hook = class_lookup as *const () as usize;
            detour(site, &CLASS_LOOKUP_ENTRY, hook, &CLASS_LOOKUP).unwrap();
            site
        };
        let lookup: ClassLookup = unsafe { std::mem::transmute(site) };
        for (answer, object, calls) in [(0, 0x42, 1), (1, 0x7171, 2), (2, 0x7171, 2)] {
            ANSWER.store(answer, Ordering::Relaxed);
            ASKED.lock().unwrap().clear();
            let mut out = [0u32; 8];
            let len = LOOK_PROBE.len() as u32;
            unsafe { lookup(1, 2, out.as_mut_ptr(), LOOK_PROBE.as_ptr(), len) };
            let names = ASKED.lock().unwrap().clone();
            assert_eq!(names.len(), calls, "answer {answer}");
            assert!(LOOK_MARKERS.contains(&&*names[0]), "ours is asked first");
            if calls == 2 {
                assert_eq!(names[1], LOOK_PROBE, "then the game's own name");
            }
            assert_eq!(out[VALUE_OBJECT_OFFSET_WORDS], object, "answer {answer}");
        }
    }

    #[test]
    fn code_is_told_from_data_in_a_mapped_program() {
        let base = unsafe {
            windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                .unwrap()
                .0 as usize
        };
        static DATA: AtomicU32 = AtomicU32::new(7);
        unsafe {
            assert!(is_code(base, stand_in as *const () as usize));
            assert!(!is_code(base, DATA.as_ptr() as usize));
            assert!(!is_code(base, 0));
        }
    }
}
