//! PengVIn (a native Linux host, host::native) where the controls differ from a Windows host:
//! the mouse comes from the display server instead of window messages, and the keyboard device
//! carries keys no one pressed.
//!
//! PengVIn gives its own keyboard mode the mouse as keys: the buttons as F13-F17 and the wheel as
//! F18 / F19, whether that mode is on or not. They reach the game's keyboard table and, once the
//! keyboard is attached, its actions, where F13-F18 are the spare keys truekeys binds (a left click
//! would switch the menu tab, a right click start focus mode). They are dropped in front of the
//! game's key handler; the keys truekeys presses itself go into that handler directly.
//!
//! Its keyboard mode also puts a relay of its own in the keyboard device's subscriber list. It
//! writes only the list's head, and the game's attach goes by the tail, so attaching the keyboard
//! (lib.rs, KEYBIND) replaces it.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

/// The keys PengVIn makes of the mouse.
pub fn mouse_key(code: u32) -> bool {
    (0x7C..=0x82).contains(&code)
}

/// Merges keyboard keys reported by the native host (`key_down`) into the game's keyboard `table`
/// when the host's `GameInput` did not deliver them (e.g. PengVIn with `keyboard_mouse = false`).
/// Returns the virtual-key codes that were missing from `table` and must be forwarded into the
/// game's input queue (`push_key`) so `[native]` and hidden bindings receive them too.
///
/// Mouse buttons (`< 8`) and spare keys (`F13-F24`, `0x7C..=0x87`) are skipped.
pub fn merge_native_keys(table: &mut [u8; 256], focused: bool, mut key_down: impl FnMut(u8) -> bool) -> Vec<u16> {
    let mut forwarded = Vec::new();
    if !focused {
        return forwarded;
    }
    for vk in 8u8..=255 {
        if (0x7C..=0x87).contains(&vk) {
            continue;
        }
        if table[usize::from(vk)] & 0x80 == 0 && key_down(vk) {
            table[usize::from(vk)] |= 0x80;
            forwarded.push(u16::from(vk));
        }
    }
    forwarded
}

#[repr(C)]
pub struct RawEvent {
    /// Key code << 8 | device.
    packed: u32,
    _rest: [u32; 3],
}

type Handler = unsafe extern "system" fn(usize, *const RawEvent);

static HANDLER: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn keys(object: usize, event: *const RawEvent) {
    if mouse_key((*event).packed >> 8) {
        return;
    }
    core::mem::transmute::<usize, Handler>(HANDLER.load(Ordering::Relaxed))(object, event);
}

/// Puts [`keys`] in front of the handler of the keyboard `device`'s subscriber, if that is the
/// player's mapper with the game's own handler. Device: the list's head at +0x08; subscriber:
/// {object, handler, next}.
///
/// # Safety
/// The game's thread, after the keyboard was attached; `device` is the game's keyboard.
pub unsafe fn filter_keys(device: usize, mapper: usize, handler: usize) -> Result<(), &'static str> {
    let node = ((device + 8) as *const usize).read_volatile();
    if node < 0x1_0000 || node >> 47 != 0 || node & 7 != 0 {
        return Err("the keyboard has no subscriber");
    }
    let at = (node + 8) as *mut usize;
    if (node as *const usize).read_volatile() != mapper || at.read_volatile() != handler {
        return Err("the keyboard's first subscriber isn't the player's controls");
    }
    HANDLER.store(handler, Ordering::Release);
    at.write_volatile(keys as *const () as usize);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicU32;

    static GOT: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn game(object: usize, event: *const RawEvent) {
        assert_eq!(object, 0x1234_5678);
        GOT.store((*event).packed, Ordering::Relaxed);
    }

    #[test]
    fn mouse_keys_dont_reach_the_game() {
        let (mapper, handler) = (0x1234_5678usize, game as *const () as usize);
        let node = [mapper, handler, 0];
        let device = [0usize, node.as_ptr() as usize, 0];
        let d = device.as_ptr() as usize;
        // SAFETY: our own device and subscriber, laid out as the game's.
        unsafe {
            assert!(filter_keys(d, 1, handler).is_err());
            assert!(filter_keys(d, mapper, 1).is_err());
            filter_keys(d, mapper, handler).unwrap();
            let call: Handler = core::mem::transmute(core::ptr::read_volatile(&node[1]));
            for (key, passes) in [(0x7Bu32, true), (0x7C, false), (0x82, false), (0x83, true), (0x41, true)] {
                GOT.store(0, Ordering::Relaxed);
                call(mapper, &RawEvent { packed: key << 8, _rest: [7, 0, 0] });
                assert_eq!(GOT.load(Ordering::Relaxed) != 0, passes, "{key:#x}");
            }
        }
        assert!(unsafe { filter_keys([0usize; 3].as_ptr() as usize, mapper, handler) }.is_err());
    }

    #[test]
    fn merge_native_keys_fills_missing_and_skips_mouse_and_spare() {
        let mut table = [0u8; 256];
        // A key already delivered by GameInput is kept in the table and not re-forwarded.
        table[0x20] = 0x80;
        let forwarded = merge_native_keys(&mut table, true, |vk| {
            matches!(vk, 0x01 | 0x02 | 0x20 | 0x57 | 0x5A | 0xA0 | 0x7C | 0x87 | 0xDE)
        });
        assert_eq!(forwarded, alloc::vec![0x57, 0x5A, 0xA0, 0xDE]);
        assert_eq!(table[0x01], 0);
        assert_eq!(table[0x02], 0);
        assert_eq!(table[0x20], 0x80);
        assert_eq!(table[0x57], 0x80);
        assert_eq!(table[0x5A], 0x80);
        assert_eq!(table[0xA0], 0x80);
        assert_eq!(table[0xDE], 0x80);
        assert_eq!(table[0x7C], 0);
        assert_eq!(table[0x87], 0);
    }

    #[test]
    fn merge_native_keys_ignores_input_when_unfocused() {
        let mut table = [0u8; 256];
        let forwarded = merge_native_keys(&mut table, false, |_| true);
        assert!(forwarded.is_empty());
        assert!(table.iter().all(|&b| b == 0));
    }
}
