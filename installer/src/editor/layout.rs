//! The board: a full keyboard (main block, navigation block, numpad) and the mouse's buttons, as
//! data. The layout follows the control map page in truekeys' docs (docs/index.html).

use super::keys::canon_key;

/// One keycap: its truekeys key name ("" for an empty space), the text printed on it, and its width
/// in key units.
#[derive(Clone, Copy, Debug)]
pub struct Cap {
    pub key: &'static str,
    pub cap: &'static str,
    pub width: f32,
}

impl Cap {
    /// US Dvorak changes where a key is drawn and clicked. The INI and captured
    /// keys already use logical names, so never translate them a second time.
    pub fn dvorak(self) -> Cap {
        let key = match self.key {
            "Minus" => "LBracket", "Equals" => "RBracket",
            "Q" => "Quote", "W" => "Comma", "E" => "Period", "R" => "P", "T" => "Y",
            "Y" => "F", "U" => "G", "I" => "C", "O" => "R", "P" => "L",
            "LBracket" => "Slash", "RBracket" => "Equals",
            "S" => "O", "D" => "E", "F" => "U", "G" => "I", "H" => "D",
            "J" => "H", "K" => "T", "L" => "N", "Semicolon" => "S", "Quote" => "Minus",
            "Z" => "Semicolon", "X" => "Q", "C" => "J", "V" => "K", "B" => "X",
            "N" => "B", "Comma" => "W", "Period" => "V", "Slash" => "Z",
            _ => return self,
        };
        let cap = match key {
            "LBracket" => "[", "RBracket" => "]", "Quote" => "'", "Comma" => ",",
            "Period" => ".", "Slash" => "/", "Equals" => "=", "Minus" => "-", "Semicolon" => ";",
            letter => letter,
        };
        Cap { key, cap, ..self }
    }
}

/// A row of caps, or a gap between rows.
#[derive(Clone, Copy, Debug)]
pub enum Row {
    Keys(&'static [Cap]),
    Gap,
}

const fn k(key: &'static str, cap: &'static str, width: f32) -> Cap {
    Cap { key, cap, width }
}

/// The main block.
pub static MAIN: &[Row] = &[
    Row::Keys(&[
        k("Esc", "Esc", 1.0), k("", "", 1.0), k("F1", "F1", 1.0), k("F2", "F2", 1.0), k("F3", "F3", 1.0), k("F4", "F4", 1.0), k("", "", 0.5),
        k("F5", "F5", 1.0), k("F6", "F6", 1.0), k("F7", "F7", 1.0), k("F8", "F8", 1.0), k("", "", 0.5), k("F9", "F9", 1.0), k("F10", "F10", 1.0),
        k("F11", "F11", 1.0), k("F12", "F12", 1.0),
    ]),
    Row::Gap,
    Row::Keys(&[
        k("Grave", "`", 1.0), k("1", "1", 1.0), k("2", "2", 1.0), k("3", "3", 1.0), k("4", "4", 1.0), k("5", "5", 1.0), k("6", "6", 1.0), k("7", "7", 1.0),
        k("8", "8", 1.0), k("9", "9", 1.0), k("0", "0", 1.0), k("Minus", "-", 1.0), k("Equals", "=", 1.0), k("Backspace", "Backspace", 2.0),
    ]),
    Row::Keys(&[
        k("Tab", "Tab", 1.5), k("Q", "Q", 1.0), k("W", "W", 1.0), k("E", "E", 1.0), k("R", "R", 1.0), k("T", "T", 1.0), k("Y", "Y", 1.0), k("U", "U", 1.0),
        k("I", "I", 1.0), k("O", "O", 1.0), k("P", "P", 1.0), k("LBracket", "[", 1.0), k("RBracket", "]", 1.0), k("Backslash", "\\", 1.5),
    ]),
    Row::Keys(&[
        k("CapsLock", "Caps", 1.75), k("A", "A", 1.0), k("S", "S", 1.0), k("D", "D", 1.0), k("F", "F", 1.0), k("G", "G", 1.0), k("H", "H", 1.0),
        k("J", "J", 1.0), k("K", "K", 1.0), k("L", "L", 1.0), k("Semicolon", ";", 1.0), k("Quote", "'", 1.0), k("Enter", "Enter", 2.25),
    ]),
    Row::Keys(&[
        k("LShift", "Shift", 2.25), k("Z", "Z", 1.0), k("X", "X", 1.0), k("C", "C", 1.0), k("V", "V", 1.0), k("B", "B", 1.0), k("N", "N", 1.0),
        k("M", "M", 1.0), k("Comma", ",", 1.0), k("Period", ".", 1.0), k("Slash", "/", 1.0), k("RShift", "Shift", 2.75),
    ]),
    Row::Keys(&[
        k("LCtrl", "Ctrl", 1.25), k("LWin", "Win", 1.25), k("LAlt", "Alt", 1.25), k("Space", "Space", 6.25), k("RAlt", "Alt", 1.25), k("Fn", "Fn", 1.25),
        k("Menu", "Menu", 1.25), k("RCtrl", "Ctrl", 1.25),
    ]),
];

/// The navigation block (print screen row, insert / home / page keys, arrows).
pub static NAV: &[Row] = &[
    Row::Keys(&[k("PrtSc", "PrtSc", 1.0), k("ScrLk", "ScrLk", 1.0), k("Pause", "Pause", 1.0)]),
    Row::Gap,
    Row::Keys(&[k("Insert", "Ins", 1.0), k("Home", "Home", 1.0), k("PageUp", "PgUp", 1.0)]),
    Row::Keys(&[k("Delete", "Del", 1.0), k("End", "End", 1.0), k("PageDown", "PgDn", 1.0)]),
    Row::Keys(&[k("", "", 1.0)]),
    Row::Keys(&[k("", "", 1.0), k("Up", "\u{2191}", 1.0), k("", "", 1.0)]),
    Row::Keys(&[k("Left", "\u{2190}", 1.0), k("Down", "\u{2193}", 1.0), k("Right", "\u{2192}", 1.0)]),
];

/// The numpad.
pub static NUMPAD: &[Row] = &[
    Row::Keys(&[k("", "", 1.0)]),
    Row::Gap,
    Row::Keys(&[k("NumLock", "Num", 1.0), k("NumDiv", "/", 1.0), k("NumMul", "*", 1.0), k("NumSub", "-", 1.0)]),
    Row::Keys(&[k("Num7", "7", 1.0), k("Num8", "8", 1.0), k("Num9", "9", 1.0), k("NumAdd", "+", 1.0)]),
    Row::Keys(&[k("Num4", "4", 1.0), k("Num5", "5", 1.0), k("Num6", "6", 1.0), k("", "", 1.0)]),
    Row::Keys(&[k("Num1", "1", 1.0), k("Num2", "2", 1.0), k("Num3", "3", 1.0), k("NumEnter", "Ent", 1.0)]),
    Row::Keys(&[k("Num0", "0", 2.0), k("NumDecimal", ".", 1.0), k("", "", 1.0)]),
];

/// The three keyboard blocks, left to right.
pub static BLOCKS: [&[Row]; 3] = [MAIN, NAV, NUMPAD];

/// The mouse's buttons: key name and the short text on its cap.
pub static MOUSE: &[(&str, &str)] = &[
    ("Mouse1", "Left"),
    ("Mouse2", "Right"),
    ("Mouse3", "Middle"),
    ("Mouse4", "Mouse 4"),
    ("Mouse5", "Mouse 5"),
    ("WheelUp", "Wheel up"),
    ("WheelDown", "Wheel down"),
];

/// Whether a keycap can carry a binding (the parser has no name for Print Screen, Scroll Lock,
/// Num Lock, the numpad's Enter, the Windows / Fn / Menu keys).
pub fn bindable(key: &str) -> bool {
    !key.is_empty() && canon_key(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dvorak_preserves_every_key_and_moves_the_labels_with_it() {
        let mut original = Vec::new();
        let mut mapped = Vec::new();
        for row in BLOCKS.into_iter().flatten() {
            if let Row::Keys(keys) = row {
                for &c in *keys {
                    let d = c.dvorak();
                    original.push((c.key, c.cap));
                    mapped.push((d.key, d.cap));
                    assert_eq!(c.width, d.width);
                    if !bindable(c.key) {
                        assert_eq!(c.key, d.key);
                    }
                }
            }
        }
        original.sort_unstable();
        mapped.sort_unstable();
        assert_eq!(original, mapped);
        let cluster = ["W", "A", "S", "D", "F", "E", "Q"].map(|name| k(name, name, 1.0).dvorak().key);
        assert_eq!(cluster, ["Comma", "A", "O", "E", "U", "Period", "Quote"]);
    }

    #[test]
    fn caps_name_real_keys() {
        let mut bindable_caps = 0;
        for block in BLOCKS {
            for row in block {
                if let Row::Keys(caps) = row {
                    for c in *caps {
                        if bindable(c.key) {
                            assert_eq!(canon_key(c.key).as_deref(), Some(c.key), "{}", c.key);
                            bindable_caps += 1;
                        }
                    }
                }
            }
        }
        // every key the parser knows is somewhere on the board, except F13-F24 (internal)
        assert_eq!(bindable_caps + MOUSE.len(), super::super::keys::all_keys().len() - 12);
        assert!(!bindable("NumEnter") && !bindable("LWin") && !bindable("PrtSc"));
    }
}
