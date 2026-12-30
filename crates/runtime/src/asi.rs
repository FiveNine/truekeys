//! The runtime as a standalone `.asi` plugin (`--features asi`, `mods\truekeys.asi`).
//!
//! Supports both:
//! - **HUSTLER2 native hosts** (e.g. VODKA Continued Native, Tequila Native, or any launcher built
//!   on the HUSTLER2 native wrapper): the process's own executable is the game's image with two
//!   sections appended (including `.pcdata` starting with `HUSTLER2` and the original `SizeOfImage`),
//!   loaded directly by Windows without the game's FidelityFX loader DLL. Mods in `mods\` are loaded
//!   before the host applies its own patches and before any game code runs.
//! - **Other native ASI hosts** (e.g. `larp-more-better` v0.9.0 native `larp.exe`): the mapped image
//!   matches the supported build's timestamp with `SizeOfImage >= BUILD_IMAGE_SIZE` and is not
//!   already running via the FidelityFX stand-in or `.tkeys` patcher.
//!
//! In any other process — including Legacy mode hosts where the FidelityFX stand-in loads truekeys —
//! this module is a no-op.

use core::ffi::c_void;

use crate::{truekeys_start, TRUEKEYS_IMPORT_DIR};

/// The supported build: its link time stamp, image size and import directory (as standin.rs).
const BUILD_TIME_STAMP: u32 = 0x6AF7_83D4;
const BUILD_IMAGE_SIZE: u32 = 0x0B06_D000;
const BUILD_IMPORT_DIR: [u32; 2] = [0x0679_1AB4, 0x564];

/// What `.pcdata` begins with on HUSTLER2 native executables, and the offset of the original
/// image's `SizeOfImage` inside it (after the 8-byte magic, 32-byte BLAKE3 hash and 8-byte
/// preferred image base).
const MAGIC: [u8; 8] = *b"HUSTLER2";
const KEPT_IMAGE_SIZE: usize = 8 + 32 + 8;

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
}

const fn wide<const N: usize>(bytes: &[u8; N]) -> [u16; N] {
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        out[i] = bytes[i] as u16;
        i += 1;
    }
    out
}

const STANDIN_DLL: [u16; 31] = wide(b"amd_fidelityfx_loader_xbox.dll\0");
const ENV_CONTROLLER_ONLY: [u16; 29] = wide(b"VODKA_NATIVE_CONTROLLER_ONLY\0");
const ENV_LARP_MNK: [u16; 9] = wide(b"LARP_MNK\0");
const VAL_ONE: [u16; 2] = wide(b"1\0");
const VAL_ZERO: [u16; 2] = wide(b"0\0");

#[derive(Clone, Copy, PartialEq, Eq)]
enum HostKind {
    /// HUSTLER2 native PE (`.pcdata` magic `HUSTLER2` + `keptImageSize == BUILD_IMAGE_SIZE`).
    HustlerNative,
    /// Non-HUSTLER2 native ASI host (`SizeOfImage >= BUILD_IMAGE_SIZE`, no `.tkeys`, no stand-in).
    OtherAsi,
}

unsafe fn word(at: usize) -> u32 {
    (at as *const u32).read_unaligned()
}

unsafe fn half(at: usize) -> usize {
    (at as *const u16).read_unaligned() as usize
}

/// Whether the image already carries truekeys from the legacy exe patcher (`.tkeys` section).
unsafe fn patched(nt: usize) -> bool {
    let first = nt + 0x18 + half(nt + 0x14);
    (0..half(nt + 6).min(96)).any(|i| core::slice::from_raw_parts((first + 40 * i) as *const u8, 8).starts_with(b".tkeys"))
}

/// Whether the FidelityFX stand-in DLL is already loaded in this process as truekeys.
unsafe fn standin_loaded() -> bool {
    let m = GetModuleHandleW(STANDIN_DLL.as_ptr()) as usize;
    m != 0 && truekeys_host::win::exported(m, "truekeys_dll_main") != 0
}

/// Classifies the process image at `base`, or returns `None` if unsupported / already handled.
unsafe fn detect_host(base: usize) -> Option<HostKind> {
    if half(base) != 0x5A4D {
        return None;
    }
    let nt = base + word(base + 0x3C) as usize;
    if word(nt) != 0x4550 || word(nt + 8) != BUILD_TIME_STAMP {
        return None;
    }
    if patched(nt) || standin_loaded() {
        return None;
    }
    let first = nt + 0x18 + half(nt + 0x14);
    let pcdata = (0..half(nt + 6).min(96))
        .map(|i| first + 40 * i)
        .find(|&s| core::slice::from_raw_parts(s as *const u8, 8) == b".pcdata\0");
    if let Some(section) = pcdata {
        let kept = base + word(section + 12) as usize;
        let ok = word(section + 8) as usize >= KEPT_IMAGE_SIZE + 4
            && core::slice::from_raw_parts(kept as *const u8, 8) == MAGIC
            && word(kept + KEPT_IMAGE_SIZE) == BUILD_IMAGE_SIZE;
        return ok.then_some(HostKind::HustlerNative);
    }
    let size = word(nt + 0x18 + 56);
    (size >= BUILD_IMAGE_SIZE).then_some(HostKind::OtherAsi)
}

/// The DLL's entry point (build.rs: `/ENTRY`).
#[no_mangle]
pub extern "system" fn truekeys_asi_main(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        // SAFETY: the process's program, whose headers Windows has checked and mapped.
        let base = unsafe { GetModuleHandleW(core::ptr::null()) } as usize;
        if base != 0 {
            if let Some(kind) = unsafe { detect_host(base) } {
                let import_dir = match kind {
                    HostKind::HustlerNative => {
                        // Suppress the host's built-in M&K, mouselook, and keyboard->pad fallback
                        // before hustler_input::install() reads these env vars. Users can leave
                        // Enabled = 1 in bindings.ini so first-run pipeline collection (which skips
                        // mods) keeps working keyboard input, while normal launches hand input to
                        // truekeys cleanly with zero manual config edits.
                        unsafe {
                            SetEnvironmentVariableW(ENV_CONTROLLER_ONLY.as_ptr(), VAL_ONE.as_ptr());
                            SetEnvironmentVariableW(ENV_LARP_MNK.as_ptr(), VAL_ZERO.as_ptr());
                        }
                        truekeys_host::hooks::set_own_program();
                        BUILD_IMPORT_DIR
                    }
                    HostKind::OtherAsi => unsafe {
                        let nt = base + word(base + 0x3C) as usize;
                        let size = word(nt + 0x18 + 56);
                        let header_imp_rva = word(nt + 0x18 + 0x70 + 8);
                        if size > BUILD_IMAGE_SIZE && header_imp_rva != 0 {
                            [0, 0]
                        } else {
                            BUILD_IMPORT_DIR
                        }
                    },
                };
                // SAFETY: written once, before truekeys_start reads it, on the loading thread.
                unsafe { core::ptr::write_volatile(&raw mut TRUEKEYS_IMPORT_DIR, import_dir) };
                truekeys_start(base);
            }
        }
    }
    1
}
