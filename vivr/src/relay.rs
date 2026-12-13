//! A detour of one game function that survives this DLL being unloaded and loaded again.
//!
//! VIper's patcher overwrites a function's entry with a jump and cannot undo it, and a mod in
//! `hotreload\` is unloaded and loaded while the game runs. So the entry jumps to a small page of
//! our own that outlives the DLL, and that page jumps through a slot: to this copy's function
//! while the copy is loaded, to the original function (its moved first instructions followed by a
//! jump back, in the same page) when it is not. A new copy finds the page again by its mark and
//! points the slot at itself. (pose.rs does the same by hand for the pose function; this is that
//! code made general.)
//!
//! The moved instructions are written here and not by the patcher (whose own copy of them is
//! left unused), so that one that reads through RIP can be moved too ([`Moved`]).
//!
//! What makes unloading safe is VIper's loader, not this file: a copy of the mod that was loaded
//! stays mapped for good, so a game thread that is still inside the copy's function when the
//! slot goes back to the original only finishes on code that is still there.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering};

use viper_rt::engine::{plausible, rd};

const PAGE: usize = 0x1000;
/// The jump the patcher writes over the entry: `jmp qword ptr [rip+0]` and the address.
const JUMP: usize = 14;
/// In the page: the slot the page jumps through, the original function (the address of
/// `CODE`), the mark, and the moved instructions with their jump back.
const SLOT: usize = 0x40;
const TRAMP: usize = 0x48;
const MARK_AT: usize = 0x50;
const CODE: usize = 0x80;
/// The moved instructions and their jump back fit before this.
const CODE_END: usize = 0x100;

/// How a function's first instructions run from another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// As they are: nothing in them depends on where they run.
    AsIs,
    /// The seven bytes at this offset are `movzx eax, byte ptr [rip+disp32]`. Moved, they read
    /// the same byte through its address: `mov rax, address; movzx eax, byte ptr [rax]` (the
    /// same value in the whole of RAX, no flags touched, as the original).
    MovzxEaxByteRip(usize),
    /// The six bytes at this offset are `mov eax, dword ptr [rip+disp32]`. Moved, they read the
    /// same dword through its address: `mov eax, [address]` (the one-register form with a 64-bit
    /// address; the upper half of RAX is cleared and no flags are touched, as in the original).
    MovEaxDwordRip(usize),
    /// The six bytes at this offset are `mov al, byte ptr [rip+disp32]`. Moved: `mov al,
    /// [address]` (the rest of RAX and the flags stay, as in the original).
    MovAlByteRip(usize),
    /// The eight bytes at this offset are `vmovaps xmm0, xmmword ptr [rip+disp32]`. Moved: `mov
    /// rax, address; vmovaps xmm0, [rax]`. This one changes RAX, which the original does not: only
    /// for a place where RAX holds nothing (the start of a function that does not take it and
    /// writes it before reading it).
    VmovapsXmm0RipThroughRax(usize),
}

/// One detoured game function.
pub struct Relay {
    /// The function, as an offset in the game image.
    pub rva: u32,
    /// Its first instructions: at least 14 bytes, whole instructions, nothing that depends on
    /// where it runs but what `moved` names, and no jump from elsewhere into them.
    pub prologue: &'static [u8],
    pub moved: Moved,
    /// What marks our page (different for every detoured function).
    pub mark: u64,
    page: AtomicUsize,
    original: AtomicUsize,
}

/// `jmp qword ptr [rip+0]` and the address it jumps to.
fn jump_to(to: usize) -> [u8; JUMP] {
    let mut j = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    j[6..].copy_from_slice(&(to as u64).to_le_bytes());
    j
}

/// The code that stands for the function at `entry` once its first instructions are overwritten:
/// those instructions (moved as `moved` says) and a jump to the rest of the function.
fn original_code(entry: usize, prologue: &[u8], moved: Moved) -> Result<Vec<u8>, String> {
    if prologue.len() < JUMP {
        return Err("prologue shorter than the jump".into());
    }
    let mut code = Vec::new();
    match moved {
        Moved::AsIs => code.extend_from_slice(prologue),
        Moved::MovzxEaxByteRip(at) => {
            let end = at + 7;
            if end > prologue.len() || prologue[at..at + 3] != [0x0F, 0xB6, 0x05] {
                return Err(format!(
                    "no movzx eax, byte ptr [rip+disp32] at +{at} of the prologue"
                ));
            }
            let disp = i32::from_le_bytes([
                prologue[at + 3],
                prologue[at + 4],
                prologue[at + 5],
                prologue[at + 6],
            ]);
            // RIP is the address of the next instruction.
            let byte = (entry + end).wrapping_add(disp as isize as usize);
            code.extend_from_slice(&prologue[..at]);
            code.extend_from_slice(&[0x48, 0xB8]);
            code.extend_from_slice(&(byte as u64).to_le_bytes());
            code.extend_from_slice(&[0x0F, 0xB6, 0x00]);
            code.extend_from_slice(&prologue[end..]);
        }
        Moved::MovEaxDwordRip(at) | Moved::MovAlByteRip(at) => {
            // 8B 05 disp32 becomes A1 address; 8A 05 disp32 becomes A0 address.
            let (first, moved_first, what) = if matches!(moved, Moved::MovEaxDwordRip(_)) {
                (0x8B, 0xA1, "mov eax, dword")
            } else {
                (0x8A, 0xA0, "mov al, byte")
            };
            let end = at + 6;
            if end > prologue.len() || prologue[at..at + 2] != [first, 0x05] {
                return Err(format!(
                    "no {what} ptr [rip+disp32] at +{at} of the prologue"
                ));
            }
            let disp = i32::from_le_bytes([
                prologue[at + 2],
                prologue[at + 3],
                prologue[at + 4],
                prologue[at + 5],
            ]);
            // RIP is the address of the next instruction.
            let value = (entry + end).wrapping_add(disp as isize as usize);
            code.extend_from_slice(&prologue[..at]);
            code.push(moved_first);
            code.extend_from_slice(&(value as u64).to_le_bytes());
            code.extend_from_slice(&prologue[end..]);
        }
        Moved::VmovapsXmm0RipThroughRax(at) => {
            let end = at + 8;
            if end > prologue.len() || prologue[at..at + 4] != [0xC5, 0xF8, 0x28, 0x05] {
                return Err(format!(
                    "no vmovaps xmm0, xmmword ptr [rip+disp32] at +{at} of the prologue"
                ));
            }
            let disp = i32::from_le_bytes([
                prologue[at + 4],
                prologue[at + 5],
                prologue[at + 6],
                prologue[at + 7],
            ]);
            // RIP is the address of the next instruction.
            let value = (entry + end).wrapping_add(disp as isize as usize);
            code.extend_from_slice(&prologue[..at]);
            code.extend_from_slice(&[0x48, 0xB8]);
            code.extend_from_slice(&(value as u64).to_le_bytes());
            code.extend_from_slice(&[0xC5, 0xF8, 0x28, 0x00]);
            code.extend_from_slice(&prologue[end..]);
        }
    }
    code.extend_from_slice(&jump_to(entry + prologue.len()));
    if code.len() > CODE_END - CODE {
        return Err("the moved instructions do not fit in the page".into());
    }
    Ok(code)
}

impl Relay {
    pub const fn new(rva: u32, prologue: &'static [u8], moved: Moved, mark: u64) -> Relay {
        Relay {
            rva,
            prologue,
            moved,
            mark,
            page: AtomicUsize::new(0),
            original: AtomicUsize::new(0),
        }
    }

    /// The slot of `page`: where the page jumps to. The game reads it (one aligned load) while
    /// any thread of ours may write it.
    ///
    /// # Safety
    /// `page` is a page of ours.
    unsafe fn slot(page: usize) -> &'static AtomicUsize {
        &*((page + SLOT) as *const AtomicUsize)
    }

    /// The original function (0 before [`Relay::install`]).
    pub fn original(&self) -> usize {
        self.original.load(Ordering::Acquire)
    }

    /// Whether the function's entry jumps to our page (by this copy or found from an earlier one).
    pub fn installed(&self) -> bool {
        self.page.load(Ordering::Acquire) != 0
    }

    /// Points the page at `detour` when the detour is in (from any thread: one store to our own
    /// page). `false`: not in, and nothing done; only [`Relay::install`] patches the game.
    pub fn engage(&self, detour: usize) -> bool {
        let page = self.page.load(Ordering::Acquire);
        if page == 0 || self.original.load(Ordering::Acquire) == 0 {
            return false;
        }
        // SAFETY: our own page.
        let slot = unsafe { Self::slot(page) };
        if slot.load(Ordering::Relaxed) != detour {
            slot.store(detour, Ordering::Release);
        }
        true
    }

    /// Puts the detour in, or finds the page a previous copy left, and points it at `detour`.
    /// `Ok`: how.
    ///
    /// # Safety
    /// Patches the game's code. `detour` must have the function's signature and call
    /// [`Relay::original`]; `prologue` and `moved` must be what the comments on the fields say.
    pub unsafe fn install(&self, detour: usize) -> Result<&'static str, String> {
        if self.engage(detour) {
            return Ok("already");
        }
        let base = viper_rt::hooks::game_base();
        let size = viper_rt::hooks::game_size();
        if base == 0 {
            return Err("game image not linked".into());
        }
        let entry = base + self.rva as usize;
        let code = original_code(entry, self.prologue, self.moved)?;
        let head = core::slice::from_raw_parts(entry as *const u8, self.prologue.len());
        if head[0] == 0xFF && head[1] == 0x25 && head[2..6] == [0, 0, 0, 0] {
            // Ours from a previous copy? jmp [rip+0] -> our page.
            let page = rd::<usize>(entry + 6);
            if plausible(page) && page % PAGE == 0 && rd::<u64>(page + MARK_AT) == self.mark {
                // Inside the page, wherever the copy that made it put it.
                let tramp = rd::<usize>(page + TRAMP);
                if tramp <= page || tramp + code.len() > page + PAGE {
                    return Err("the page of a previous copy has no original function".into());
                }
                // What that copy moved there must be what this copy would move: a copy built
                // with another description of the function must not run on the old code.
                if core::slice::from_raw_parts(tramp as *const u8, code.len()) != code.as_slice() {
                    return Err("the page of a previous copy holds other code for the original function (restart the game)".into());
                }
                self.original.store(tramp, Ordering::Release);
                Self::slot(page).store(detour, Ordering::Release);
                self.page.store(page, Ordering::Release);
                return Ok("found the page of a previous copy");
            }
            return Err("the function is already detoured by someone else".into());
        }
        if head != self.prologue {
            return Err(format!(
                "unexpected code at game+{:#x}: {:02x?}",
                self.rva, head
            ));
        }
        type Alloc = unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut u8;
        let alloc = viper::host::resolve_proc("kernel32.dll", "VirtualAlloc")
            .or_else(|| viper::host::resolve_proc("kernelbase.dll", "VirtualAlloc"))
            .ok_or("VirtualAlloc not found")?;
        let alloc: Alloc = core::mem::transmute(alloc);
        // MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE: the slot changes at run time.
        let page = alloc(core::ptr::null(), PAGE, 0x3000, 0x40) as usize;
        if page == 0 {
            return Err("VirtualAlloc failed".into());
        }
        // jmp qword ptr [rip + (SLOT - 6)]
        let d = (SLOT - 6) as u32;
        let jump = [
            0xFF,
            0x25,
            d as u8,
            (d >> 8) as u8,
            (d >> 16) as u8,
            (d >> 24) as u8,
        ];
        core::ptr::copy_nonoverlapping(jump.as_ptr(), page as *mut u8, jump.len());
        core::ptr::copy_nonoverlapping(code.as_ptr(), (page + CODE) as *mut u8, code.len());
        Self::slot(page).store(detour, Ordering::Release);
        core::ptr::write_volatile((page + TRAMP) as *mut usize, page + CODE);
        core::ptr::write_volatile((page + MARK_AT) as *mut u64, self.mark);
        // The original is known before the entry is patched, so a call that arrives the moment
        // it is finds it. (The patcher's own copy of the first instructions is not used.)
        self.original.store(page + CODE, Ordering::Release);
        match viper_rt::hooks::detour_prologue(
            base,
            size,
            self.rva,
            self.prologue,
            page as *const c_void,
            None,
        ) {
            Ok(Some(_)) => {
                self.page.store(page, Ordering::Release);
                Ok("installed")
            }
            // The page is left as it is: nothing jumps to it.
            Ok(None) => {
                self.original.store(0, Ordering::Release);
                Err("the patcher says the function is already detoured".into())
            }
            Err(e) => {
                self.original.store(0, Ordering::Release);
                Err(e)
            }
        }
    }

    /// Points the page back at the original function (from any thread: one store to our own
    /// page): the game's function runs as it was, through the page. For unloading, and whenever
    /// the detour is not wanted. A call that is inside this copy's function finishes there: the
    /// copy stays mapped (see the top of this file), so nothing waits for it.
    pub fn release(&self) {
        let page = self.page.load(Ordering::Acquire);
        let orig = self.original.load(Ordering::Acquire);
        if page != 0 && orig != 0 {
            // SAFETY: our own page.
            unsafe { Self::slot(page) }.store(orig, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_that_run_anywhere_are_moved_as_they_are() {
        let prologue = [
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x41, 0x08, 0x48, 0x89, 0xCE, 0x48,
            0x83, 0xE0, 0xF0,
        ];
        let code = original_code(0x1_4000_1000, &prologue, Moved::AsIs).unwrap();
        assert_eq!(&code[..17], &prologue);
        // jmp [rip+0] to the instruction after the moved ones.
        assert_eq!(&code[17..23], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(&code[23..], &0x1_4000_1011u64.to_le_bytes());
    }

    #[test]
    fn a_read_through_rip_is_moved_as_a_read_through_its_address() {
        // push rsi; push rdi; push rbx; sub rsp, 0x40; movzx eax, byte ptr [rip+0x2e68752]
        let prologue = [
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x0F, 0xB6, 0x05, 0x52, 0x87, 0xE6, 0x02,
        ];
        let entry = 0x1_4000_0000 + 0x50A_1C90;
        let code = original_code(entry, &prologue, Moved::MovzxEaxByteRip(7)).unwrap();
        assert_eq!(&code[..7], &prologue[..7]);
        // mov rax, game+0x7f0a3f0; movzx eax, byte ptr [rax]
        assert_eq!(&code[7..9], &[0x48, 0xB8]);
        assert_eq!(&code[9..17], &(0x1_4000_0000u64 + 0x7F0_A3F0).to_le_bytes());
        assert_eq!(&code[17..20], &[0x0F, 0xB6, 0x00]);
        assert_eq!(&code[20..26], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(&code[26..], &(entry as u64 + 14).to_le_bytes());
    }

    #[test]
    fn a_register_loaded_through_rip_is_loaded_through_its_address() {
        // push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30; mov eax, [rip+0x59ab5e4]
        let prologue = [
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x8B, 0x05, 0xE4, 0xB5,
            0x9A, 0x05,
        ];
        let entry = 0x1_4000_0000 + 0x110_4BA0;
        let code = original_code(entry, &prologue, Moved::MovEaxDwordRip(10)).unwrap();
        assert_eq!(&code[..10], &prologue[..10]);
        // mov eax, [game+0x6ab0194]
        assert_eq!(code[10], 0xA1);
        assert_eq!(
            &code[11..19],
            &(0x1_4000_0000u64 + 0x6AB_0194).to_le_bytes()
        );
        assert_eq!(&code[19..25], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(&code[25..], &(entry as u64 + 16).to_le_bytes());

        // push rsi; push rdi; push rbx; sub rsp, 0x40; mov al, [rip+0x2c6df44]; mov rsi, rcx
        let prologue = [
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x8A, 0x05, 0x44, 0xDF, 0xC6, 0x02, 0x48,
            0x89, 0xCE,
        ];
        let entry = 0x1_4000_0000 + 0x529_C4A0;
        let code = original_code(entry, &prologue, Moved::MovAlByteRip(7)).unwrap();
        assert_eq!(&code[..7], &prologue[..7]);
        // mov al, [game+0x7f0a3f1]; mov rsi, rcx
        assert_eq!(code[7], 0xA0);
        assert_eq!(&code[8..16], &(0x1_4000_0000u64 + 0x7F0_A3F1).to_le_bytes());
        assert_eq!(&code[16..19], &[0x48, 0x89, 0xCE]);
        assert_eq!(&code[19..25], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(&code[25..], &(entry as u64 + 16).to_le_bytes());

        // push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30; vmovaps xmm0, [rip+0x2c45f0e]
        let prologue = [
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0xC5, 0xF8, 0x28, 0x05,
            0x0E, 0x5F, 0xC4, 0x02,
        ];
        let entry = 0x1_4000_0000 + 0x52C_44F0;
        let code = original_code(entry, &prologue, Moved::VmovapsXmm0RipThroughRax(10)).unwrap();
        assert_eq!(&code[..10], &prologue[..10]);
        // mov rax, game+0x7f0a410; vmovaps xmm0, [rax]
        assert_eq!(&code[10..12], &[0x48, 0xB8]);
        assert_eq!(
            &code[12..20],
            &(0x1_4000_0000u64 + 0x7F0_A410).to_le_bytes()
        );
        assert_eq!(&code[20..24], &[0xC5, 0xF8, 0x28, 0x00]);
        assert_eq!(&code[24..30], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(&code[30..], &(entry as u64 + 18).to_le_bytes());
        assert!(original_code(entry, &prologue, Moved::VmovapsXmm0RipThroughRax(11)).is_err());
        assert!(original_code(entry, &prologue, Moved::MovEaxDwordRip(10)).is_err());

        let prologue = [
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x8A, 0x05, 0x44, 0xDF, 0xC6, 0x02, 0x48,
            0x89, 0xCE,
        ];
        let entry = 0x1_4000_0000 + 0x529_C4A0;
        // One named for the other, or at another place, is refused.
        assert!(original_code(entry, &prologue, Moved::MovEaxDwordRip(7)).is_err());
        assert!(original_code(entry, &prologue, Moved::MovAlByteRip(8)).is_err());
        assert!(original_code(entry, &prologue, Moved::MovAlByteRip(11)).is_err());
    }

    #[test]
    fn a_wrong_description_is_refused() {
        let prologue = [
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x0F, 0xB6, 0x05, 0x52, 0x87, 0xE6, 0x02,
        ];
        assert!(original_code(0x1000, &prologue, Moved::MovzxEaxByteRip(6)).is_err());
        assert!(original_code(0x1000, &prologue, Moved::MovzxEaxByteRip(8)).is_err());
        assert!(original_code(0x1000, &prologue[..13], Moved::AsIs).is_err());
    }
}
