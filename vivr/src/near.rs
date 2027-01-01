//! A detour through a five-byte jump, for what [`crate::relay`] cannot do: a function of which only the
//! first few bytes are known, or one the emulator has a jump on already (larp, VODKA and the others
//! have theirs on the game's tick): then ours goes before theirs, and theirs is "the original".
//!
//! As there, the jump goes to a page of ours that outlives this DLL and jumps through a slot: to this
//! copy's function while it is loaded, to the original when it is not; and a new copy finds the page
//! again by its mark. The page lies within reach of the jump. The five bytes go in with one write of the
//! eight they are in, so a thread that arrives meanwhile finds the one or the other.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::memok::readable;

const PAGE: usize = 0x1000;
/// In the page: the slot, the original, the mark, and the moved instructions.
const SLOT: usize = 0x40;
const ORIGINAL: usize = 0x48;
const MARK: usize = 0x50;
const CODE: usize = 0x80;
/// The jump over the entry: E9 and how far.
const JUMP: usize = 5;
/// How far a page may be from the entry.
const REACH: usize = 0x7000_0000;

pub struct Near {
    /// The function, as an offset in the game image; its place is one of eight's.
    rva: u32,
    /// Its first instructions: at least five bytes, whole ones, that run anywhere.
    code: &'static [u8],
    mark: u64,
    page: AtomicUsize,
    original: AtomicUsize,
}

/// What is at a function's entry.
#[derive(Debug, PartialEq)]
enum Entry {
    /// The game's own code.
    Game,
    /// A jump, and where it goes.
    Jump(usize),
    Other,
}

fn entry_is(at: usize, head: &[u8; 8], code: &[u8]) -> Entry {
    if head[0] == 0xE9 {
        let far = i32::from_le_bytes([head[1], head[2], head[3], head[4]]);
        return Entry::Jump((at + JUMP).wrapping_add_signed(far as isize));
    }
    if code.len() >= JUMP && code.len() <= 8 && head[..code.len()] == *code {
        Entry::Game
    } else {
        Entry::Other
    }
}

/// The eight bytes at `at` with a jump to `to` over the first five.
fn with_jump(at: usize, head: [u8; 8], to: usize) -> Option<[u8; 8]> {
    let far = i32::try_from(to as i64 - (at + JUMP) as i64).ok()?;
    let mut new = head;
    new[0] = 0xE9;
    new[1..JUMP].copy_from_slice(&far.to_le_bytes());
    Some(new)
}

/// `jmp [rip+0]` and where to.
fn far_jump(to: usize) -> [u8; 14] {
    let mut j = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    j[6..].copy_from_slice(&(to as u64).to_le_bytes());
    j
}

impl Near {
    pub const fn new(rva: u32, code: &'static [u8], mark: u64) -> Self {
        Self {
            rva,
            code,
            mark,
            page: AtomicUsize::new(0),
            original: AtomicUsize::new(0),
        }
    }

    /// What to call for the function as it was (0 before [`Near::install`]).
    pub fn original(&self) -> usize {
        self.original.load(Ordering::Acquire)
    }

    pub fn installed(&self) -> bool {
        self.page.load(Ordering::Acquire) != 0
    }

    /// Puts the detour in, or finds the page of a previous copy. `Ok`: how.
    ///
    /// # Safety
    /// Patches the game's code. `detour` has the function's signature and calls [`Near::original`].
    pub unsafe fn install(&self, detour: usize) -> Result<&'static str, String> {
        if self.installed() {
            Self::slot(self.page.load(Ordering::Acquire)).store(detour, Ordering::Release);
            return Ok("already");
        }
        let (base, size) = (viper_rt::hooks::game_base(), viper_rt::hooks::game_size());
        let at = base + self.rva as usize;
        if base == 0 || self.rva as usize + 8 > size || !at.is_multiple_of(8) || !readable(at, 8) {
            return Err(format!("nothing to patch at game+{:#x}", self.rva));
        }
        let word = &*(at as *const AtomicU64);
        let was = word.load(Ordering::Acquire);
        let head = was.to_le_bytes();
        let theirs = match entry_is(at, &head, self.code) {
            Entry::Jump(to) => {
                if to % PAGE == 0
                    && readable(to, CODE)
                    && core::ptr::read_volatile((to + MARK) as *const u64) == self.mark
                {
                    let original = core::ptr::read_volatile((to + ORIGINAL) as *const usize);
                    self.original.store(original, Ordering::Release);
                    Self::slot(to).store(detour, Ordering::Release);
                    self.page.store(to, Ordering::Release);
                    return Ok("found the page of a previous copy");
                }
                if !readable(to, 16) {
                    return Err(format!("game+{:#x} jumps to nowhere", self.rva));
                }
                Some(to)
            }
            Entry::Game => None,
            Entry::Other => {
                return Err(format!(
                    "unexpected code at game+{:#x}: {head:02x?}",
                    self.rva
                ))
            }
        };
        let proc = |name| {
            viper::host::resolve_proc("kernel32.dll", name)
                .or_else(|| viper::host::resolve_proc("kernelbase.dll", name))
        };
        type Alloc = unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut u8;
        type Protect = unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32;
        type Process = unsafe extern "system" fn() -> *mut c_void;
        type Flush = unsafe extern "system" fn(*mut c_void, *const c_void, usize) -> i32;
        let (Some(alloc), Some(protect), Some(process), Some(flush)) = (
            proc("VirtualAlloc"),
            proc("VirtualProtect"),
            proc("GetCurrentProcess"),
            proc("FlushInstructionCache"),
        ) else {
            return Err("no VirtualAlloc or VirtualProtect".into());
        };
        let alloc: Alloc = core::mem::transmute(alloc);
        let protect: Protect = core::mem::transmute(protect);
        let process: Process = core::mem::transmute(process);
        let flush: Flush = core::mem::transmute(flush);

        // Above the image first, then below it. (MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE:
        // the slot changes at run time.)
        const STEP: usize = 0x10_0000;
        let up = (base + size).next_multiple_of(STEP);
        let down = base & !(STEP - 1);
        let page = (1..REACH / STEP)
            .flat_map(|i| [Some(up + i * STEP), down.checked_sub(i * STEP)])
            .flatten()
            .filter(|&p| p >= STEP && p.abs_diff(at) < REACH)
            .map(|p| alloc(p as *const c_void, PAGE, 0x3000, 0x40) as usize)
            .find(|&p| p != 0);
        let Some(page) = page else {
            return Err("no free page near the game".into());
        };
        let original = match theirs {
            Some(to) => to,
            None => {
                let mut code: Vec<u8> = self.code.into();
                code.extend_from_slice(&far_jump(at + self.code.len()));
                core::ptr::copy_nonoverlapping(code.as_ptr(), (page + CODE) as *mut u8, code.len());
                page + CODE
            }
        };
        // jmp qword ptr [rip + (SLOT - 6)]
        let jump = [0xFF, 0x25, (SLOT - 6) as u8, 0, 0, 0];
        core::ptr::copy_nonoverlapping(jump.as_ptr(), page as *mut u8, jump.len());
        Self::slot(page).store(detour, Ordering::Release);
        core::ptr::write_volatile((page + ORIGINAL) as *mut usize, original);
        core::ptr::write_volatile((page + MARK) as *mut u64, self.mark);
        flush(process(), page as *const c_void, PAGE);
        let Some(new) = with_jump(at, head, page) else {
            return Err("the page is out of reach".into());
        };
        // Known before the first call can come.
        self.original.store(original, Ordering::Release);
        let (mut old, mut unused) = (0u32, 0u32);
        if protect(at as *const c_void, 8, 0x40, &mut old) == 0 {
            self.original.store(0, Ordering::Release);
            return Err(format!("game+{:#x} cannot be written", self.rva));
        }
        let put = word.compare_exchange(
            was,
            u64::from_le_bytes(new),
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        protect(at as *const c_void, 8, old, &mut unused);
        flush(process(), at as *const c_void, 8);
        if put.is_err() {
            self.original.store(0, Ordering::Release);
            return Err(format!("game+{:#x} changed meanwhile", self.rva));
        }
        self.page.store(page, Ordering::Release);
        Ok(if theirs.is_some() {
            "installed, before the emulator's own"
        } else {
            "installed"
        })
    }

    /// # Safety
    /// `page` is a page of ours.
    unsafe fn slot(page: usize) -> &'static AtomicUsize {
        &*((page + SLOT) as *const AtomicUsize)
    }

    /// The page goes to the original again (from any thread). A call inside this copy's function
    /// finishes there: the copy stays mapped (see relay.rs).
    pub fn release(&self) {
        let (page, original) = (self.page.load(Ordering::Acquire), self.original());
        if page != 0 && original != 0 {
            // SAFETY: our own page.
            unsafe { Self::slot(page) }.store(original, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: usize = 0x1_4081_2620;
    const TICK: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x30];

    #[test]
    fn the_games_code_a_jump_and_anything_else_are_told_apart() {
        let game = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE];
        assert_eq!(entry_is(AT, &game, &TICK), Entry::Game);
        assert_eq!(entry_is(AT, &[0x90; 8], &TICK), Entry::Other);
        // Too few bytes for the jump.
        assert_eq!(entry_is(AT, &game, &TICK[..1]), Entry::Other);
        for to in [0x1_5000_0000usize, 0x1_2000_1000] {
            let new = with_jump(AT, game, to).unwrap();
            assert_eq!(new[5..], game[5..]);
            assert_eq!(entry_is(AT, &new, &TICK), Entry::Jump(to));
        }
        assert!(with_jump(AT, game, 0x3_0000_0000).is_none());
    }
}
