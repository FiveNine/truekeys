//! Where the app keeps its own files, and its settings.
//!
//! Everything the app keeps (settings, presets, backups, waiting [native] changes) is in a
//! `truekeys-data` folder beside the program, and nowhere else. Settings are one small
//! `settings.ini` of `name = value` lines; anything missing or unreadable falls back to the default.

use std::path::{Path, PathBuf};

use super::files::atomic_write;

/// The app's data folder: `truekeys-data` beside the program (made on first write).
pub fn data_dir() -> PathBuf {
    // Debug builds: TRUEKEYS_DATA=<folder> instead (the snapshot scripts use their own).
    #[cfg(debug_assertions)]
    if let Some(d) = std::env::var_os("TRUEKEYS_DATA") {
        return PathBuf::from(d);
    }
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    beside.unwrap_or_else(|| PathBuf::from(".")).join("truekeys-data")
}

/// The app's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The game folder (the one with the game's exe and truekeys.ini). Shared by every tab.
    pub game_folder: String,
    /// Installer/editor display only (never written to truekeys.ini).
    pub language: crate::i18n::Language,
    /// Show US Dvorak key positions in Bindings without changing the bindings.
    pub dvorak_diagram: bool,
    /// After a save while the game runs, wait for truekeys to read the file and report.
    pub verify_swap: bool,
    /// Put the old file back when truekeys reports problem lines in the new one.
    pub auto_rollback: bool,
    /// How many backups of truekeys.ini to keep.
    pub backups_keep: usize,
    /// Global hotkeys: next profile, and put back the newest backup. Empty: none.
    pub cycle_hotkey: String,
    pub panic_hotkey: String,
    /// The profile applied last (its id), for the profile menu and cycling.
    pub active_profile: String,
    /// Older editors stored these beside an unowned pending.ini. They cannot identify
    /// the game folder. New waiting bindings carry their own label and destination.
    pub pending_label: String,
    pub pending_since: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            game_folder: String::new(),
            language: crate::i18n::Language::English,
            dvorak_diagram: false,
            verify_swap: true,
            auto_rollback: true,
            backups_keep: 60,
            cycle_hotkey: "Alt+F1".into(),
            panic_hotkey: "Ctrl+Alt+F12".into(),
            active_profile: String::new(),
            pending_label: String::new(),
            pending_since: 0,
        }
    }
}

fn on(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Some(true),
        "off" | "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

impl Settings {
    /// Reads `name = value` lines; unknown names and bad values are ignored.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "language" => s.language = crate::i18n::Language::from_tag(v),
                "game_folder" => s.game_folder = v.to_string(),
                "dvorak_diagram" => s.dvorak_diagram = on(v).unwrap_or(s.dvorak_diagram),
                "verify_swap" => s.verify_swap = on(v).unwrap_or(s.verify_swap),
                "auto_rollback" => s.auto_rollback = on(v).unwrap_or(s.auto_rollback),
                "backups_keep" => s.backups_keep = v.parse::<usize>().map(|n| n.clamp(5, 500)).unwrap_or(s.backups_keep),
                "cycle_hotkey" => s.cycle_hotkey = v.to_string(),
                "panic_hotkey" => s.panic_hotkey = v.to_string(),
                "active_profile" => s.active_profile = v.to_string(),
                "pending_label" => s.pending_label = v.to_string(),
                "pending_since" => s.pending_since = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }

    pub fn text(&self) -> String {
        let b = |v: bool| if v { "on" } else { "off" };
        format!(
            "# truekeys app settings (the app rewrites this file)\n\
             game_folder = {}\nlanguage = {}\ndvorak_diagram = {}\nverify_swap = {}\nauto_rollback = {}\nbackups_keep = {}\n\
             cycle_hotkey = {}\npanic_hotkey = {}\nactive_profile = {}\npending_label = {}\npending_since = {}\n",
            self.game_folder,
            self.language.tag(),
            b(self.dvorak_diagram),
            b(self.verify_swap),
            b(self.auto_rollback),
            self.backups_keep,
            self.cycle_hotkey,
            self.panic_hotkey,
            self.active_profile,
            self.pending_label.replace(['\r', '\n'], " "),
            self.pending_since
        )
    }

    pub fn load(dir: &Path) -> Settings {
        std::fs::read_to_string(dir.join("settings.ini")).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        atomic_write(&dir.join("settings.ini"), self.text().as_bytes())
    }

    /// A background preset switch must not put back another window's old
    /// folder, profile or preferences. Only change the selection we observed.
    pub fn save_selection(&self, dir: &Path, previous: &Self) -> std::io::Result<()> {
        let path = dir.join("settings.ini");
        let before = match super::files::read_checked(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return self.save(dir),
            Err(e) => return Err(e),
        };
        let changed = || std::io::Error::other(crate::i18n::tr("Another window changed the app settings."));
        let mut current = Self::parse(&before);
        if current.game_folder != previous.game_folder
            || (self.game_folder == previous.game_folder && current.active_profile != previous.active_profile)
        {
            return Err(changed());
        }
        current.game_folder.clone_from(&self.game_folder);
        current.active_profile.clone_from(&self.active_profile);
        super::files::atomic_write_if(&path, current.text().as_bytes(), || {
            if super::files::read_checked(&path)? != before { return Err(changed()); }
            Ok(())
        })
    }

    /// truekeys.ini in the game folder (None without a folder).
    pub fn ini_path(&self) -> Option<PathBuf> {
        let f = self.game_folder.trim();
        (!f.is_empty()).then(|| Path::new(f).join(crate::core::INI))
    }
}

/// Seconds since 1970 (for "since" stamps).
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_lives_beside_the_program() {
        if std::env::var_os("TRUEKEYS_DATA").is_none() {
            let exe = std::env::current_exe().unwrap();
            assert_eq!(data_dir(), exe.parent().unwrap().join("truekeys-data"));
        }
    }

    #[test]
    fn dvorak_is_only_a_display_preference() {
        assert!(!Settings::parse("").dvorak_diagram);
        assert!(!Settings::parse("dvorak_diagram = invalid").dvorak_diagram);
        let s = Settings::parse("dvorak_diagram = on");
        assert!(s.dvorak_diagram);
        assert_eq!(Settings::parse(&s.text()), s);
        assert!(!crate::editor::default_ini().contains("dvorak_diagram"));
    }

    #[test]
    fn language_is_an_app_preference_with_an_english_fallback() {
        use crate::i18n::Language::*;
        assert_eq!(Settings::default().language, English);
        assert_eq!(Settings::parse("language = unknown").language, English);
        let s = Settings::parse("language = zh-CN");
        assert_eq!(s.language, SimplifiedChinese);
        assert_eq!(Settings::parse(&s.text()), s);
        let pt = Settings::parse("language = pt-br");
        assert_eq!(pt.language, BrazilianPortuguese);
        assert_eq!(Settings::parse(&pt.text()), pt);
        assert!(!crate::editor::default_ini().contains("language ="));
    }

    #[test]
    fn changing_the_active_preset_keeps_other_windows_preferences_and_newer_selection() {
        let dir = std::env::temp_dir().join(format!("truekeys-selection-{}", std::process::id()));
        let previous = Settings { game_folder: "A".into(), ..Default::default() };
        let next = Settings { active_profile: "new".into(), ..previous.clone() };
        let mut current = Settings { dvorak_diagram: true, ..previous.clone() };
        current.save(&dir).unwrap();
        next.save_selection(&dir, &previous).unwrap();
        current.active_profile = "new".into();
        assert_eq!(Settings::load(&dir), current);
        for folder in ["A", "B"] {
            current.game_folder = folder.into();
            current.active_profile = "other".into();
            current.save(&dir).unwrap();
            assert!(next.save_selection(&dir, &previous).is_err());
            assert_eq!(Settings::load(&dir), current);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let mut s = Settings::default();
        s.game_folder = r"C:\Games\GTA6".into();
        s.auto_rollback = false;
        s.backups_keep = 20;
        s.pending_label = "Driving\n(native part)".into();
        let back = Settings::parse(&s.text());
        assert_eq!(back.game_folder, s.game_folder);
        assert!(!back.auto_rollback);
        assert_eq!(back.backups_keep, 20);
        assert_eq!(back.pending_label, "Driving (native part)");
        let odd = Settings::parse("backups_keep = 1\nverify_swap = maybe\nnonsense\n");
        assert_eq!(odd.backups_keep, 5);
        assert!(odd.verify_swap);
    }
}
