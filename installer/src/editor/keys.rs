//! Key names exactly as the game's parser accepts them (`key_code` / `KEYS` in
//! crates/controls/src/config.rs): A-Z, 0-9, F1-F24 and the names below, any case.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0).

use crate::i18n::tr;
use eframe::egui;

const NAMED: &[&str] = &[
    "Mouse1", "Mouse2", "Mouse3", "Mouse4", "Mouse5", "WheelUp", "WheelDown", "Backspace", "Tab", "Enter", "Pause", "CapsLock", "Esc", "Space",
    "PageUp", "PageDown", "End", "Home", "Left", "Up", "Right", "Down", "Insert", "Delete", "Num0", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6",
    "Num7", "Num8", "Num9", "NumMul", "NumAdd", "NumSub", "NumDecimal", "NumDiv", "LShift", "RShift", "LCtrl", "RCtrl", "LAlt", "RAlt",
    "Semicolon", "Equals", "Comma", "Minus", "Period", "Slash", "Grave", "LBracket", "Backslash", "RBracket", "Quote",
];

/// Every key the parser knows, in a stable order (letters, digits, F-keys, the named ones).
pub fn all_keys() -> &'static [String] {
    static ALL: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<String> = ('A'..='Z').chain('0'..='9').map(String::from).collect();
        v.extend((1..=24).map(|n| format!("F{n}")));
        v.extend(NAMED.iter().map(|s| s.to_string()));
        v
    })
}

/// The canonical spelling of a key name, or None when the game wouldn't understand it.
pub fn canon_key(name: &str) -> Option<String> {
    let n = name.trim();
    if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(n.to_ascii_uppercase());
    }
    if let Some(d) = n.strip_prefix(['F', 'f']) {
        if !d.is_empty() && d.len() <= 2 && d.bytes().all(|c| c.is_ascii_digit()) {
            let v: u32 = d.parse().ok()?;
            return (1..=24).contains(&v).then(|| format!("F{v}"));
        }
    }
    if n.eq_ignore_ascii_case("escape") {
        return Some("Esc".into()); // the parser takes both; Esc is the canonical one
    }
    NAMED.iter().find(|k| k.eq_ignore_ascii_case(n)).map(|k| k.to_string())
}

/// Two names for the same key.
pub fn key_eq(a: &str, b: &str) -> bool {
    match (canon_key(a), canon_key(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn is_mouse_key(k: &str) -> bool {
    matches!(k, "Mouse1" | "Mouse2" | "Mouse3" | "Mouse4" | "Mouse5" | "WheelUp" | "WheelDown")
}

/// F13-F24 aren't on keyboards: truekeys uses them as internal [native] slots.
pub fn is_internal_key(k: &str) -> bool {
    k.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (13..=24).contains(&n))
}

/// A readable name for a key.
pub fn key_label(k: &str) -> String {
    let s = match k {
        "Grave" => "`",
        "Minus" => "-",
        "Equals" => "=",
        "LBracket" => "[",
        "RBracket" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "LShift" => "L Shift",
        "RShift" => "R Shift",
        "LCtrl" => "L Ctrl",
        "RCtrl" => "R Ctrl",
        "LAlt" => "L Alt",
        "RAlt" => "R Alt",
        "CapsLock" => "Caps Lock",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "NumMul" => "Num *",
        "NumAdd" => "Num +",
        "NumSub" => "Num -",
        "NumDiv" => "Num /",
        "NumDecimal" => "Num .",
        "Mouse1" => tr("Left click"),
        "Mouse2" => tr("Right click"),
        "Mouse3" => tr("Middle click"),
        "Mouse4" => tr("Mouse 4 (back)"),
        "Mouse5" => tr("Mouse 5 (forward)"),
        "WheelUp" => tr("Wheel up"),
        "WheelDown" => tr("Wheel down"),
        _ => {
            if let Some(d) = k.strip_prefix("Num").filter(|d| d.len() == 1) {
                return format!("Num {d}");
            }
            return k.to_string();
        }
    };
    s.to_string()
}

/// The truekeys name of a key egui reports. egui doesn't tell the numpad's digits from the top
/// row's (they come as the digits), and has no Caps Lock or Pause; modifiers come separately (see
/// [`modifier_keys`]).
pub fn key_from_egui(key: egui::Key) -> Option<&'static str> {
    use egui::Key as K;
    Some(match key {
        K::Escape => "Esc",
        K::Tab => "Tab",
        K::Backspace => "Backspace",
        K::Enter => "Enter",
        K::Space => "Space",
        K::Insert => "Insert",
        K::Delete => "Delete",
        K::Home => "Home",
        K::End => "End",
        K::PageUp => "PageUp",
        K::PageDown => "PageDown",
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::Minus => "Minus",
        K::Equals | K::Plus => "Equals",
        K::Comma => "Comma",
        K::Period => "Period",
        K::Semicolon | K::Colon => "Semicolon",
        K::Slash | K::Questionmark => "Slash",
        K::Backslash | K::Pipe => "Backslash",
        K::OpenBracket | K::OpenCurlyBracket => "LBracket",
        K::CloseBracket | K::CloseCurlyBracket => "RBracket",
        K::Backtick => "Grave",
        K::Quote => "Quote",
        K::Num0 => "0",
        K::Num1 => "1",
        K::Num2 => "2",
        K::Num3 => "3",
        K::Num4 => "4",
        K::Num5 => "5",
        K::Num6 => "6",
        K::Num7 => "7",
        K::Num8 => "8",
        K::Num9 => "9",
        K::A => "A",
        K::B => "B",
        K::C => "C",
        K::D => "D",
        K::E => "E",
        K::F => "F",
        K::G => "G",
        K::H => "H",
        K::I => "I",
        K::J => "J",
        K::K => "K",
        K::L => "L",
        K::M => "M",
        K::N => "N",
        K::O => "O",
        K::P => "P",
        K::Q => "Q",
        K::R => "R",
        K::S => "S",
        K::T => "T",
        K::U => "U",
        K::V => "V",
        K::W => "W",
        K::X => "X",
        K::Y => "Y",
        K::Z => "Z",
        K::F1 => "F1",
        K::F2 => "F2",
        K::F3 => "F3",
        K::F4 => "F4",
        K::F5 => "F5",
        K::F6 => "F6",
        K::F7 => "F7",
        K::F8 => "F8",
        K::F9 => "F9",
        K::F10 => "F10",
        K::F11 => "F11",
        K::F12 => "F12",
        _ => return None,
    })
}

/// A mouse button as truekeys names it.
pub fn key_from_pointer(b: egui::PointerButton) -> Option<&'static str> {
    Some(match b {
        egui::PointerButton::Primary => "Mouse1",
        egui::PointerButton::Secondary => "Mouse2",
        egui::PointerButton::Middle => "Mouse3",
        egui::PointerButton::Extra1 => "Mouse4",
        egui::PointerButton::Extra2 => "Mouse5",
    })
}

/// The modifier keys held, as truekeys keys. egui doesn't say which side was pressed, so these are
/// the left ones (LShift, LCtrl, LAlt); to bind a right-hand modifier, pick it on the board.
pub fn modifier_keys(m: egui::Modifiers) -> Vec<&'static str> {
    let mut v = Vec::new();
    if m.shift {
        v.push("LShift");
    }
    if m.ctrl {
        v.push("LCtrl");
    }
    if m.alt {
        v.push("LAlt");
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_parser() {
        assert_eq!(canon_key("escape").as_deref(), Some("Esc"));
        assert_eq!(canon_key("lshift").as_deref(), Some("LShift"));
        assert_eq!(canon_key("f7").as_deref(), Some("F7"));
        assert_eq!(canon_key("q").as_deref(), Some("Q"));
        assert_eq!(canon_key("F25"), None);
        assert_eq!(canon_key("F0"), None);
        assert_eq!(canon_key("Win"), None);
        assert!(is_internal_key("F22") && !is_internal_key("F12"));
        assert_eq!(key_label("Num5"), "Num 5");
        assert_eq!(all_keys().len(), 26 + 10 + 24 + NAMED.len());
        assert!(all_keys().iter().all(|k| canon_key(k).as_deref() == Some(k.as_str())));
    }
}
