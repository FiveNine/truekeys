pub const MOUSE_BUTTONS: &[u16] = &[0x01, 0x02, 0x04, 0x05, 0x06];

/// Mouse wheel notches, after the virtual keys.
pub const WHEEL_UP: u16 = 0x100;
pub const WHEEL_DOWN: u16 = 0x101;

/// Key names (case does not matter) besides single letters/digits and F1-F24.
pub(crate) const KEYS: &[(&str, u16)] = &[
    ("Mouse1", 0x01),
    ("Mouse2", 0x02),
    ("Mouse3", 0x04),
    ("Mouse4", 0x05),
    ("Mouse5", 0x06),
    ("WheelUp", WHEEL_UP),
    ("WheelDown", WHEEL_DOWN),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Pause", 0x13),
    ("CapsLock", 0x14),
    ("Esc", 0x1B),
    ("Escape", 0x1B),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Num0", 0x60),
    ("Num1", 0x61),
    ("Num2", 0x62),
    ("Num3", 0x63),
    ("Num4", 0x64),
    ("Num5", 0x65),
    ("Num6", 0x66),
    ("Num7", 0x67),
    ("Num8", 0x68),
    ("Num9", 0x69),
    ("NumMul", 0x6A),
    ("NumAdd", 0x6B),
    ("NumSub", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDiv", 0x6F),
    ("LShift", 0xA0),
    ("RShift", 0xA1),
    ("LCtrl", 0xA2),
    ("RCtrl", 0xA3),
    ("LAlt", 0xA4),
    ("RAlt", 0xA5),
    ("Semicolon", 0xBA),
    ("Equals", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("Grave", 0xC0),
    ("LBracket", 0xDB),
    ("Backslash", 0xDC),
    ("RBracket", 0xDD),
    ("Quote", 0xDE),
];

pub fn key_code(name: &str) -> Option<u16> {
    let name = name.trim();
    let b = name.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphanumeric() {
        return Some(u16::from(b[0].to_ascii_uppercase()));
    }
    if let Some(n) = name.strip_prefix(['F', 'f']).and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x6F + n);
        }
    }
    KEYS.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|&(_, c)| c)
}

/// A held tool modifier may reuse a menu-only key. A custom profile can also
/// activate those sections during gameplay through a parent or a layer.
pub fn tool_key_free<'a>(
    key: u16,
    mut reserved: impl Iterator<Item = u16>,
    mut bound_in: impl Iterator<Item = &'a str>,
    linked: impl Fn(&str) -> bool,
) -> bool {
    key < WHEEL_UP && !reserved.any(|k| k == key)
        && !bound_in.any(|s| !matches!(s, "menu" | "map" | "photo") || linked(s))
}

/// The navigation key a numpad key doubles as with NumLock off (Num6 = Right, Num0 = Insert, ...).
/// Some hosts put an arrow / navigation press in the game's keyboard table as this numpad key too.
pub(crate) fn numpad_twin(numpad: u16) -> Option<u16> {
    Some(match numpad {
        0x60 => 0x2D, // Num0: Insert
        0x61 => 0x23, // Num1: End
        0x62 => 0x28, // Num2: Down
        0x63 => 0x22, // Num3: Page Down
        0x64 => 0x25, // Num4: Left
        0x66 => 0x27, // Num6: Right
        0x67 => 0x24, // Num7: Home
        0x68 => 0x26, // Num8: Up
        0x69 => 0x21, // Num9: Page Up
        0x6E => 0x2E, // Decimal: Delete
        _ => return None,
    })
}
