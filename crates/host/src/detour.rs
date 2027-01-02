//! Hooks at a function's entry, for the few functions a host calls directly, where there is no call
//! site in the game's code to redirect. The first whole instructions (five bytes or more) move to a
//! page of ours, followed by a jump back to the rest, and the entry becomes a `jmp rel32`.
//!
//! Only code that runs the same anywhere is moved: [`length`] knows the common integer, SSE and AVX
//! instructions and refuses the rest, everything relative to its own address included. A refusal
//! means no hook, never a guess.

use alloc::vec::Vec;

use crate::{hook, win};

/// The most bytes moved from one entry: four bytes of instructions and one of 15.
const MOST: usize = 19;
/// Room per function in the page: its moved bytes and the 14-byte jump back.
const ROOM: usize = 48;

/// The bytes a ModRM operand takes (ModRM, SIB, displacement); `None` if RIP-relative or cut short.
fn operand(code: &[u8]) -> Option<usize> {
    let modrm = *code.first()?;
    let (mode, rm) = (modrm >> 6, modrm & 7);
    if mode == 3 {
        return Some(1);
    }
    if mode == 0 && rm == 5 {
        return None;
    }
    let (mut len, mut base) = (1, rm);
    if rm == 4 {
        base = *code.get(1)? & 7;
        len = 2;
    }
    Some(len + match mode {
        1 => 1,
        2 => 4,
        _ if rm == 4 && base == 5 => 4,
        _ => 0,
    })
}

/// Whether an instruction of the `0F` map (legacy or VEX) has a byte after its operand.
fn byte_after(op: u8) -> bool {
    matches!(op, 0x70..=0x73 | 0xA4 | 0xAC | 0xBA | 0xC2 | 0xC4..=0xC6)
}

/// The length of the instruction at the start of `code`, if it is one that may be moved.
pub fn length(code: &[u8]) -> Option<usize> {
    let mut at = 0;
    let mut short = false;
    while matches!(*code.get(at)?, 0x66 | 0xF2 | 0xF3) {
        short |= code[at] == 0x66;
        at += 1;
        if at > 3 {
            return None;
        }
    }
    // VEX: two or three bytes, then the opcode. No other prefix goes with it.
    if matches!(code[at], 0xC4 | 0xC5) {
        if at != 0 {
            return None;
        }
        let (map, op_at) = if code[0] == 0xC5 { (1, 2) } else { (*code.get(1)? & 0x1F, 3) };
        let op = *code.get(op_at)?;
        if map == 1 && op == 0x77 {
            return Some(op_at + 1);
        }
        let after = match map {
            1 => usize::from(byte_after(op)),
            2 => 0,
            3 => 1,
            _ => return None,
        };
        return whole(code, op_at + 1 + operand(code.get(op_at + 1..)?)? + after);
    }
    let mut wide = false;
    if code[at] & 0xF0 == 0x40 {
        wide = code[at] & 8 != 0;
        at += 1;
    }
    let op = *code.get(at)?;
    at += 1;
    let word = if short && !wide { 2 } else { 4 };
    let rest = code.get(at..)?;
    let len = match op {
        0x0F => {
            let op = *rest.first()?;
            let rest = &rest[1..];
            1 + match op {
                0x38 => 1 + operand(rest.get(1..)?)?,
                0x3A => 1 + operand(rest.get(1..)?)? + 1,
                0x10..=0x17 | 0x1F | 0x28..=0x2F | 0x40..=0x76 | 0x7E | 0x7F | 0x90..=0x9F | 0xA3..=0xA5 | 0xAB..=0xAD | 0xAF..=0xB1 | 0xB3 | 0xB6 | 0xB7 | 0xBA..=0xC6
                | 0xD0..=0xFE => operand(rest)? + usize::from(byte_after(op)),
                _ => return None,
            }
        }
        0x00..=0x3F if op & 7 < 4 => operand(rest)?,
        0x00..=0x3F if op & 7 == 4 => 1,
        0x00..=0x3F if op & 7 == 5 => word,
        0x50..=0x5F | 0x90..=0x99 => 0,
        0x63 | 0x84..=0x8B | 0x8D | 0xD0..=0xD3 => operand(rest)?,
        0x68 | 0xA9 => word,
        0x6A | 0xA8 | 0xB0..=0xB7 => 1,
        // (C6 and C7 have xabort and xbegin beside mov.)
        0xC6 | 0xC7 if rest.first()? >> 3 & 7 != 0 => return None,
        0x69 | 0x81 | 0xC7 => operand(rest)? + word,
        0x6B | 0x80 | 0x83 | 0xC0 | 0xC1 | 0xC6 => operand(rest)? + 1,
        0xB8..=0xBF => if wide { 8 } else { word },
        0xF6 | 0xF7 => operand(rest)? + if rest[0] >> 3 & 7 < 2 { if op == 0xF6 { 1 } else { word } } else { 0 },
        // (Not its indirect calls and jumps.)
        0xFE => operand(rest)?,
        0xFF if matches!(rest.first()? >> 3 & 7, 0 | 1 | 6) => operand(rest)?,
        _ => return None,
    };
    whole(code, at + len)
}

fn whole(code: &[u8], len: usize) -> Option<usize> {
    (len <= 15 && len <= code.len()).then_some(len)
}

/// How many bytes of whole, movable instructions to take from the start of `code`: five or more.
pub fn displaced(code: &[u8]) -> Option<usize> {
    let mut len = 0;
    while len < 5 {
        len += length(code.get(len..)?)?;
    }
    Some(len)
}

/// Hooks the functions at `sites` (RVA, replacement) in the image at `base`, all of them or none.
/// `moved` hears of each, by its place in `sites`, where to call the function as it was, before
/// any entry is changed (and 0 again should that fail).
///
/// # Safety
/// Each RVA is a function's entry in the mapped image, and its replacement has its signature.
pub unsafe fn entries(base: usize, sites: &[(u32, usize)], moved: impl Fn(usize, usize)) -> Result<(), &'static str> {
    let mut lengths = Vec::with_capacity(sites.len());
    for &(rva, _) in sites {
        let code = core::slice::from_raw_parts((base + rva as usize) as *const u8, MOST);
        lengths.push(displaced(code).ok_or("a function begins with code that can't be moved")?);
    }
    let (alloc, protect) = (win::VIRTUAL_ALLOC.get(), win::VIRTUAL_PROTECT.get());
    if alloc == 0 || protect == 0 {
        return Err("no VirtualAlloc or VirtualProtect");
    }
    let alloc = core::mem::transmute::<usize, extern "system" fn(usize, usize, u32, u32) -> usize>(alloc);
    let protect = core::mem::transmute::<usize, extern "system" fn(usize, usize, u32, *mut u32) -> i32>(protect);
    let size = (sites.len() * ROOM).next_multiple_of(4096);
    // Written first, then made execute-read: never writable and executable at once.
    let page = alloc(0, size, 0x3000, 0x04);
    if page == 0 {
        return Err("VirtualAlloc failed");
    }
    let mut originals = Vec::with_capacity(sites.len());
    for (i, (&(rva, _), &len)) in sites.iter().zip(&lengths).enumerate() {
        let (from, to) = (base + rva as usize, page + i * ROOM);
        core::ptr::copy_nonoverlapping(from as *const u8, to as *mut u8, len);
        core::ptr::copy_nonoverlapping([0xFFu8, 0x25, 0, 0, 0, 0].as_ptr(), (to + len) as *mut u8, 6);
        ((to + len + 6) as *mut u64).write_unaligned((from + len) as u64);
        originals.push(to);
    }
    let mut old = 0u32;
    if protect(page, size, 0x20, &mut old) == 0 {
        return Err("VirtualProtect refused the page");
    }
    let mut jumps = Vec::with_capacity(sites.len());
    for &(rva, to) in sites {
        let at = base + rva as usize;
        jumps.push((at, hook::reach(base, at, to).ok_or("a replacement is out of reach")?));
    }
    for (i, &to) in originals.iter().enumerate() {
        moved(i, to);
    }
    for (n, &(at, to)) in jumps.iter().enumerate() {
        if !crate::hooks::write_branch(at, to, 0xE9) {
            // Back to how it was.
            for (&(at, _), &from) in jumps[..n].iter().zip(&originals) {
                hook::write(at, core::slice::from_raw_parts(from as *const u8, 5));
            }
            for i in 0..sites.len() {
                moved(i, 0);
            }
            return Err("an entry could not be written");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_instructions_are_measured() {
        for code in [
            &[0x56][..],                                                 // push rsi
            &[0x41, 0x57],                                               // push r15
            &[0x48, 0x83, 0xEC, 0x58],                                   // sub rsp, 0x58
            &[0x48, 0x81, 0xEC, 0xF8, 0, 0, 0],                          // sub rsp, 0xf8
            &[0x45, 0x85, 0xC0],                                         // test r8d, r8d
            &[0xB8, 1, 0, 0, 0],                                         // mov eax, 1
            &[0x48, 0xB8, 1, 2, 3, 4, 5, 6, 7, 8],                       // mov rax, imm64
            &[0x66, 0xB8, 1, 2],                                         // mov ax, 0x201
            &[0x8A, 0x81, 0x5C, 0x04, 0x00, 0x00],                       // mov al, [rcx+0x45c]
            &[0x8B, 0x84, 0x91, 0xA8, 4, 0, 0],                          // mov eax, [rcx+rdx*4+0x4a8]
            &[0x0F, 0xAB, 0x91, 0xA8, 4, 0, 0],                          // bts [rcx+0x4a8], edx
            &[0xC5, 0x78, 0x29, 0x44, 0x24, 0x40],                       // vmovaps [rsp+0x40], xmm8
            &[0xC4, 0xE2, 0x71, 0x99, 0x41, 0x10],                       // vfmadd132ss xmm0, xmm1, [rcx+0x10]
            &[0xC4, 0xE3, 0x71, 0x21, 0xC2, 0x10],                       // vinsertps xmm0, xmm1, xmm2, 0x10
            &[0xF3, 0x0F, 0x11, 0x89, 0x98, 4, 0, 0],                    // movss [rcx+0x498], xmm1
            &[0xF7, 0xC2, 1, 0, 0, 0],                                   // test edx, 1
            &[0xF7, 0xD0],                                               // not eax
            &[0xC7, 0x81, 0x98, 4, 0, 0, 0, 0, 0, 0],                    // mov dword [rcx+0x498], 0
        ] {
            let mut long = code.to_vec();
            long.extend([0xCC; 15]);
            assert_eq!(length(&long), Some(code.len()), "{code:02x?}");
            assert_eq!(length(&code[..code.len() - 1]), None, "cut short: {code:02x?}");
        }
    }

    #[test]
    fn code_that_depends_on_its_place_is_refused() {
        for code in [
            &[0xE8, 0, 0, 0, 0][..],                   // call
            &[0xE9, 0, 0, 0, 0],                       // jmp: another hook's
            &[0xEB, 0x10],                             // jmp short
            &[0x74, 0x10],                             // je short
            &[0x0F, 0x84, 0, 0, 0, 0],                 // je
            &[0xFF, 0x25, 0, 0, 0, 0],                 // jmp [rip]
            &[0xFF, 0xD0],                             // call rax
            &[0xC3],                                   // ret
            &[0xCC],
            &[0x48, 0x8B, 0x05, 0, 0, 0, 0],           // mov rax, [rip]
            &[0xC5, 0xFA, 0x10, 0x05, 0, 0, 0, 0],     // vmovss xmm0, [rip]
            &[0x0F, 0x05],                             // syscall
            &[0xC7, 0xF8, 0, 0, 0, 0],                 // xbegin
            &[0x62, 0xF1, 0x7C, 0x48, 0x28, 0xC1],     // EVEX
        ] {
            let mut long = code.to_vec();
            long.extend([0; 15]);
            assert_eq!(length(&long), None, "{code:02x?}");
        }
    }

    #[test]
    fn at_least_a_jump_is_moved() {
        // push rsi; sub rsp, 0x20; mov rsi, rcx
        assert_eq!(displaced(&[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]), Some(5));
        // test r8d, r8d; je: the jump would have to move.
        assert_eq!(displaced(&[0x45, 0x85, 0xC0, 0x74, 0x10, 0x90, 0x90, 0x90]), None);
    }
}
