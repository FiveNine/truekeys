//! The game's keyboard table: two 256-byte buffers indexed by virtual-key code (0x80 = down) and
//! the index of the current one, static data of the supported image (read by the game's keyboard
//! input source at 0x1452399C1).

use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

const KEYBOARD_STATE: usize = 0x09AB_17E8;
const KEYBOARD_CURRENT: usize = 0x09AB_1AE8;

/// Cached check for native hosts running in controller-only mode (`VODKA_NATIVE_CONTROLLER_ONLY=1`),
/// where the host's input layer zeros `KEYBOARD_STATE` every frame. In that mode, `sync_game_keyboard`
/// repopulates `KEYBOARD_STATE` from Win32 `GetAsyncKeyState` while the game window is focused.
static CONTROLLER_ONLY: AtomicU8 = AtomicU8::new(0);

fn flag_on(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

fn controller_only() -> bool {
    match CONTROLLER_ONLY.load(Ordering::Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    let on = crate::hooks::own_program()
        && crate::sys::env_var("VODKA_NATIVE_CONTROLLER_ONLY")
            .is_some_and(|v| flag_on(&alloc::string::String::from_utf16_lossy(&v)));
    CONTROLLER_ONLY.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    on
}

/// Repopulates the game's double-buffered keyboard table (`KEYBOARD_STATE` / `KEYBOARD_CURRENT`)
/// from Win32 `GetAsyncKeyState` when running on a native host in controller-only mode (which
/// otherwise zeros `KEYBOARD_STATE` inside `read_keyboards`). Called right after `read_keyboards`
/// so both the game's `[native]` keyboard bindings and TrueKeys' `read_game_keyboard` see live keys.
///
/// # Safety
/// Must be called on the input thread while the supported game image is mapped at `game_base()`.
pub unsafe fn sync_game_keyboard() {
    if !controller_only() {
        return;
    }
    let base = crate::hooks::game_base();
    if base == 0 {
        return;
    }
    let mut down = [0u8; 256];
    if crate::os::focused_window().is_some() {
        for vk in 0x08u8..=0xFE {
            // Skip generic Shift/Ctrl/Alt (0x10..=0x12; L/R variants are 0xA0..=0xA5) and F10
            // (0x79, reserved by the native host's overlay).
            if matches!(vk, 0x10..=0x12 | 0x79) {
                continue;
            }
            if crate::os::async_key_down(i32::from(vk)) {
                // Map VK_CLEAR (NumLock-off Numpad 5) to VK_NUMPAD5.
                let slot = if vk == 0x0C { 0x65 } else { vk };
                down[slot as usize] = 0x80;
            }
        }
    }
    // `orig()` (hustler_input::engine::read_keyboards -> put_keys) already flipped
    // KEYBOARD_CURRENT to this frame's slot and left the other slot as last frame's buffer.
    // Overwrite only the current slot so prev/cur edge detection (just_pressed/just_released) stays intact.
    let cur_ptr = AtomicU32::from_ptr((base + KEYBOARD_CURRENT) as *mut u32);
    let cur = cur_ptr.load(Ordering::Acquire) & 1;
    let dst = (base + KEYBOARD_STATE + 256 * cur as usize) as *mut u8;
    for (i, &b) in down.iter().enumerate() {
        core::ptr::write_volatile(dst.add(i), b);
    }
    cur_ptr.store(cur, Ordering::Release);
}

/// One copy of the current buffer.
#[derive(Clone)]
pub struct KeyTable(pub [u8; 256]);

impl KeyTable {
    pub fn down(&self, vk: u8) -> bool {
        self.0[vk as usize] & 0x80 != 0
    }
}

/// Whether key `vk` is down in the current buffer.
pub fn down(vk: u8) -> bool {
    let base = crate::hooks::game_base();
    // SAFETY: static data of the mapped image (plain bytes).
    base != 0
        && unsafe {
            let cur = core::ptr::read_volatile((base + KEYBOARD_CURRENT) as *const u32) as usize & 1;
            core::ptr::read_volatile((base + KEYBOARD_STATE + 256 * cur + usize::from(vk)) as *const u8) & 0x80 != 0
        }
}

/// Copies the current buffer, again if the game flipped buffers during the copy.
pub fn read_game_keyboard() -> KeyTable {
    let base = crate::hooks::game_base();
    let mut t = KeyTable([0; 256]);
    if base == 0 {
        return t;
    }
    // SAFETY: static data of the mapped image (plain bytes).
    unsafe {
        let index = || core::ptr::read_volatile((base + KEYBOARD_CURRENT) as *const u32) & 1;
        let mut cur = index();
        for _ in 0..4 {
            let from = (base + KEYBOARD_STATE + 256 * cur as usize) as *const u8;
            for i in 0..256 {
                t.0[i] = core::ptr::read_volatile(from.add(i));
            }
            let after = index();
            if after == cur {
                break;
            }
            cur = after;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_only_flag_values() {
        for truthy in ["1", "true", "TRUE", " yes ", "On"] {
            assert!(flag_on(truthy), "{truthy}");
        }
        for falsy in ["", "0", "false", "no", "off", "2"] {
            assert!(!flag_on(falsy), "{falsy}");
        }
    }
}
