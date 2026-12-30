//! truekeys-runtime: the keyboard & mouse plug-in's code, linked into the user's own copy of the game
//! by truekeys-patch. The copy's entry point runs [`truekeys_start`] first, then the game's own entry, so
//! everything here is in place before any game code runs (the boot-time UI included).
//!
//! - keycaps in prompts and our icon library, from start-up ([`glyphs`]);
//! - the controls (truekeys-controls, built on truekeys-host), started on the game's first UI file lookup:
//!   a game thread, after the game's own start-up code has filled its tables.
//!
//! Written from the public PE / Win32 documentation; no third-party code.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[path = "../../controls/src/config.rs"]
#[allow(dead_code)]
mod config;
#[cfg(all(feature = "asi", not(test)))]
mod asi;
mod glyphs;
mod icons;
#[cfg(all(feature = "cnf", not(test)))]
mod cnf;
#[cfg(all(any(feature = "standin", feature = "pengvin"), not(test)))]
mod standin;

use truekeys_host::{fs, hook, hooks, lock, log, win};

#[cfg(not(test))]
#[global_allocator]
static HEAP: truekeys_host::heap::Heap = truekeys_host::heap::Heap;

/// The game's import directory as the original exe's header had it; truekeys-patch writes it here.
#[no_mangle]
pub static mut TRUEKEYS_IMPORT_DIR: [u32; 2] = [0, 0];

/// Called by the entry stub truekeys-patch adds, with the image's base address, before the game's own
/// entry point.
#[no_mangle]
pub extern "system" fn truekeys_start(image_base: usize) {
    if !hooks::set_game_base(image_base) {
        return;
    }
    // SAFETY: the image is mapped and its imports bound (the entry runs after both); the patcher
    // wrote the import directory before the image was ever loaded.
    unsafe {
        let dir = core::ptr::read_volatile(&raw const TRUEKEYS_IMPORT_DIR);
        win::init(image_base, (dir[0], dir[1]));
    }
    // The log needs no allocator: start it first (lines wait in memory until truekeys.ini says
    // whether to write them), so a missing function shows up there.
    log::open();
    log::line(format_args!("truekeys-runtime {} started, image at {image_base:#x}", env!("CARGO_PKG_VERSION")));
    if !win::report() {
        log::line(format_args!("windows functions missing; the runtime stays off"));
        // It never reads truekeys.ini: the log is how anyone finds out why.
        log::set_enabled(true);
        return;
    }
    if truekeys_host::native::on() {
        // SAFETY: the mapped supported image.
        let (keyboard, prompts) = unsafe { host_keyboard_mode(image_base) };
        if keyboard {
            log::line(format_args!("PengVIn's own keyboard and mouse mode is on and works on the same game code; truekeys stays off."));
            log::line(format_args!("To use truekeys, put keyboard_mouse = false under [input] in ~/.config/PengVIn/config.toml (the truekeys installer does it)"));
            log::set_enabled(true);
            return;
        }
        if prompts {
            log::line(format_args!("PengVIn draws its own key prompts too: put key_prompts = false under [dev.rico] in ~/.config/PengVIn/config.toml"));
        }
        log::line(format_args!("native host (PengVIn): no Windows underneath; the mouse comes from the display server"));
    }
    fs::init();
    // SAFETY: the mapped supported image; every site's bytes are checked first.
    unsafe { glyphs::install(image_base) };
    // Non-HUSTLER2 ASI hosts may load the plugin after the first UI file lookup.
    // HUSTLER2 native hosts load mods\*.asi before the host patches the image or starts
    // the game, so controls start from the glyph hooks on a game thread instead.
    #[cfg(feature = "asi")]
    if !hooks::own_program() {
        start_controls();
    }
}

/// Whether PengVIn's own keyboard mode and its key prompts are in the game's code: it puts both in
/// before truekeys starts. Two places it changes, against the stock bytes: the start of the
/// function that binds an action's keys, and of the one that gives a button's icon.
unsafe fn host_keyboard_mode(base: usize) -> (bool, bool) {
    const BIND_ACTION: (usize, [u8; 8]) = (0x001D_67C0, [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]);
    const BUTTON_ICON: (usize, [u8; 8]) = (0x01B4_E7C0, [0x41, 0x89, 0xC9, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF]);
    let changed = |(at, stock): (usize, [u8; 8])| ((base + at) as *const [u8; 8]).read_unaligned() != stock;
    (changed(BIND_ACTION), changed(BUTTON_ICON))
}

/// Starts the controls (once; from the glyph hooks, on a game thread).
pub(crate) fn start_controls() {
    if truekeys_controls::runtime::start() {
        log::line(format_args!("controls: started (their log: truekeys-run<N>.log)"));
    }
}

#[cfg(not(test))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    log::set_enabled(true);
    log::line(format_args!("PANIC: {info}"));
    loop {
        core::hint::spin_loop();
    }
}
