//! Global hotkeys: apply a profile, go to the next one, or put back the newest backup, while the
//! game has focus. Written as `Ctrl+Alt+F12`. On Linux they are X11 key grabs, which reach games
//! running under Wine / XWayland.

use crate::i18n::tr;
use std::collections::HashMap;
use std::str::FromStr;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// What a hotkey does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Profile(String),
    Cycle,
    Restore,
}

/// A hotkey in the app's spelling: modifiers in a fixed order, then one key. Errors are short
/// sentences for the UI.
pub fn normalize(input: &str) -> Result<String, String> {
    let mut mods: Vec<&str> = Vec::new();
    let mut key: Option<String> = None;
    for part in input.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let m = match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Some("Ctrl"),
            "alt" | "option" => Some("Alt"),
            "shift" => Some("Shift"),
            "win" | "super" | "meta" | "cmd" => Some("Super"),
            _ => None,
        };
        if let Some(m) = m {
            if !mods.contains(&m) {
                mods.push(m);
            }
            continue;
        }
        if key.is_some() {
            return Err(tr("Use one key with the modifiers.").into());
        }
        let up = part.to_ascii_uppercase();
        let ok = (up.len() == 1 && up.chars().all(|c| c.is_ascii_alphanumeric()))
            || up.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n))
            || ["HOME", "END", "INSERT", "DELETE", "PAGEUP", "PAGEDOWN", "PAUSE"].contains(&up.as_str());
        if !ok {
            return Err(tr_format!("{part} can't be a hotkey key: use a letter, a digit or F1 to F24.", part = part));
        }
        key = Some(match up.as_str() {
            "PAGEUP" => "PageUp".into(),
            "PAGEDOWN" => "PageDown".into(),
            "HOME" | "END" | "INSERT" | "DELETE" | "PAUSE" => {
                let mut s = up.to_ascii_lowercase();
                s[..1].make_ascii_uppercase();
                s
            }
            _ => up,
        });
    }
    let key = key.ok_or(tr("Add a key as well as the modifiers."))?;
    if mods.is_empty() && !key.starts_with('F') {
        return Err(tr("Add Ctrl, Alt or Shift: a bare key would stop working everywhere else.").into());
    }
    let order = ["Ctrl", "Alt", "Shift", "Super"];
    let mut out: Vec<String> = order.iter().filter(|m| mods.contains(m)).map(|m| m.to_string()).collect();
    out.push(key);
    Ok(out.join("+"))
}

/// The truekeys.ini key names the hotkey's own keys press in the game too (to warn about clashes).
pub fn ini_keys(hotkey: &str) -> Vec<String> {
    let Ok(n) = normalize(hotkey) else { return Vec::new() };
    let mut out = Vec::new();
    for part in n.split('+') {
        match part {
            "Ctrl" => out.extend(["LCtrl".to_string(), "RCtrl".to_string()]),
            "Alt" => out.extend(["LAlt".to_string(), "RAlt".to_string()]),
            "Shift" => out.extend(["LShift".to_string(), "RShift".to_string()]),
            "Super" => {}
            k => out.push(k.to_string()),
        }
    }
    out
}

/// The registered hotkeys and what they do.
pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    actions: HashMap<u32, Action>,
    /// Why a hotkey isn't working, by its text.
    pub failed: HashMap<String, String>,
    /// The events, from the hotkey service's handler.
    events: std::sync::mpsc::Receiver<GlobalHotKeyEvent>,
}

impl Hotkeys {
    /// Starts the hotkey service; `wake` is called (from another thread) when one is pressed.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Hotkeys {
        let manager = GlobalHotKeyManager::new().ok();
        // With a handler set, the events go to it (not to the library's own queue): it queues
        // them here and wakes the window, which may be minimised and not drawing.
        let (tx, events) = std::sync::mpsc::channel();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            let _ = tx.send(e);
            wake();
        }));
        Hotkeys { manager, registered: Vec::new(), actions: HashMap::new(), failed: HashMap::new(), events }
    }

    pub fn available(&self) -> bool {
        self.manager.is_some()
    }

    /// Replaces every registration with `wanted` (hotkey text, action).
    pub fn set(&mut self, wanted: &[(String, Action)]) {
        self.failed.clear();
        let Some(m) = &self.manager else { return };
        let _ = m.unregister_all(&self.registered);
        self.registered.clear();
        self.actions.clear();
        for (text, action) in wanted {
            if text.trim().is_empty() {
                continue;
            }
            let hk = match normalize(text).and_then(|n| HotKey::from_str(&n).map_err(|e| e.to_string())) {
                Ok(hk) => hk,
                Err(e) => {
                    self.failed.insert(text.clone(), e);
                    continue;
                }
            };
            if self.actions.contains_key(&hk.id()) {
                self.failed.insert(text.clone(), tr("Another hotkey here uses the same keys.").into());
                continue;
            }
            match m.register(hk) {
                Ok(()) => {
                    self.registered.push(hk);
                    self.actions.insert(hk.id(), action.clone());
                }
                Err(_) => {
                    self.failed.insert(text.clone(), tr("Another program already uses these keys.").into());
                }
            }
        }
    }

    /// The hotkeys pressed since the last call.
    pub fn pressed(&self) -> Vec<Action> {
        let mut out = Vec::new();
        while let Ok(e) = self.events.try_recv() {
            if e.state == HotKeyState::Pressed {
                if let Some(a) = self.actions.get(&e.id) {
                    out.push(a.clone());
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_normalise() {
        assert_eq!(normalize("alt + f2").unwrap(), "Alt+F2");
        assert_eq!(normalize("shift+ctrl+K").unwrap(), "Ctrl+Shift+K");
        assert_eq!(normalize("F9").unwrap(), "F9");
        assert!(normalize("K").is_err());
        assert!(normalize("Ctrl+Alt").is_err());
        assert!(normalize("Ctrl+A+B").is_err());
        assert_eq!(ini_keys("Alt+F2"), ["LAlt", "RAlt", "F2"]);
        for t in ["Alt+F1", "Ctrl+Alt+F12", "Ctrl+Shift+PageUp", "Alt+7"] {
            assert!(HotKey::from_str(&normalize(t).unwrap()).is_ok(), "{t}");
        }
    }
}
