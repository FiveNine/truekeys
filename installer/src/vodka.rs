//! VODKA (a larp-based host): its own keyboard and mouse mode changes the same places in the game as
//! truekeys, so it has to be off. That is one line of VODKA's bindings file, `Enabled = 0`, in the
//! game folder's `bindings.ini` unless VODKA's launcher was told another file. The installer writes
//! that line there and `vodka = on` in truekeys.ini; with that option the plug-in checks the file
//! VODKA really uses at each start (crates/controls/src/vodka.rs, the same lines) and switches it off
//! there too, asking for one restart.
//!
//! The file is the user's: only the `Enabled` line changes, with a comment holding the line that
//! was there, and uninstalling (or installing without the option) puts it back.

use crate::i18n::tr;
use std::path::Path;

pub const FILE: &str = "bindings.ini";
#[path = "../../crates/controls/src/vodka_ini.rs"]
mod bindings;
use bindings::{switch_back, switch_off_file, MARKER, UNSET};
#[cfg(test)]
use bindings::{mode_on, switch_off};

fn split(text: &str) -> (&str, &str, &str) {
    let bom = if text.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    (bom, eol, &text[bom.len()..])
}

/// Like Config::parse, a header must have both brackets. A malformed line
/// does not end the previous section, and section names are case sensitive.
fn options_header(code: &str) -> Option<bool> {
    let body = code.strip_prefix('[')?.strip_suffix(']')?;
    Some(body.split(':').next()?.trim() == "options")
}

/// Whether truekeys.ini says the game runs under VODKA (`vodka = on` in [options]).
pub fn ini_on(ini: &str) -> bool {
    let mut options = false;
    let mut on = false;
    for l in ini.trim_start_matches('\u{feff}').lines() {
        let code = l.split('#').next().unwrap_or("").trim();
        if let Some(in_options) = options_header(code) {
            options = in_options;
        } else if let Some((k, v)) = code.split_once('=').filter(|_| options) {
            // Repeated valid options are applied in order by the game.
            if k.trim() == "vodka" {
                match v.trim().to_ascii_lowercase().as_str() {
                    "on" => on = true,
                    "off" => on = false,
                    _ => {}
                }
            }
        }
    }
    on
}

/// truekeys.ini with `vodka = on` / `off` in [options] (the line replaced, or added under the
/// section's header).
pub fn set_ini(ini: &str, on: bool) -> String {
    let want = format!("vodka = {}", if on { "on" } else { "off" });
    let (bom, eol, body) = split(ini);
    let mut lines: Vec<String> = body.lines().map(String::from).collect();
    let mut options = false;
    let mut header = None;
    let mut at = None;
    for (i, l) in lines.iter().enumerate() {
        let code = l.split('#').next().unwrap_or("").trim();
        if let Some(in_options) = options_header(code) {
            options = in_options;
            if options && header.is_none() {
                header = Some(i);
            }
        } else if options && code.split_once('=').is_some_and(|(k, _)| k.trim() == "vodka") {
            at = Some(i);
        }
    }
    match (at, header) {
        (Some(i), _) => lines[i] = want,
        (None, Some(h)) => lines.insert(h + 1, want),
        (None, None) => {
            lines.insert(0, want);
            lines.insert(0, "[options]".into());
        }
    }
    lines.into_iter().fold(bom.to_string(), |acc, l| acc + &l + eol)
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("ini.truekeys-tmp");
    crate::core::write_staged(path, &tmp, text.as_bytes())
}

struct Change {
    text: String,
    remove: bool,
}

/// Check the same file format and size as the runtime, including our new marker.
fn change(path: &Path, on: bool) -> Result<Option<Change>, String> {
    let invalid = || tr_format!("VODKA: check {} (expected a regular bindings file up to 1 MiB including the restore comment)", path.display());
    let old = match std::fs::symlink_metadata(path) {
        Ok(info) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if info.file_attributes() & 0x400 != 0 {
                    return Err(invalid()); // FILE_ATTRIBUTE_REPARSE_POINT
                }
            }
            if !info.is_file() || info.len() > bindings::MAX_BINDINGS as u64 {
                return Err(invalid());
            }
            Some(crate::app::files::read_checked(path).map_err(|e| tr_format!("reading {}: {e}", path.display(), e = e))?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(tr_format!("reading {}: {e}", path.display(), e = e)),
    };
    let next = if on { switch_off_file(old.as_deref()) } else { old.as_deref().and_then(switch_back) };
    let old = old.as_deref().unwrap_or("");
    // Uninstall also runs for other hosts. Ignore unrelated files with no marker.
    if (on || next.is_some()) && (old.len() > bindings::MAX_BINDINGS || !bindings::flat_profile(old)
        || next.as_ref().is_some_and(|s| s.len() > bindings::MAX_BINDINGS)) {
        return Err(invalid());
    }
    Ok(next.map(|text| {
        let remove = text.is_empty() && old.strip_prefix(MARKER).is_some_and(|s| s.trim() == UNSET);
        Change { text, remove }
    }))
}

pub fn check_in(dir: &Path, on: bool) -> Result<(), String> {
    change(&dir.join(FILE), on).map(drop)
}

/// Switches VODKA's own keyboard mode off in the game folder's bindings file.
pub fn switch_off_in(dir: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let path = dir.join(FILE);
    let Some(new) = change(&path, true)? else {
        log.push(tr_format!("VODKA: its own keyboard mode is off already ({FILE})", FILE = FILE));
        return Ok(());
    };
    write(&path, &new.text).map_err(|e| tr_format!("writing {}: {e}; put Enabled = 0 in it by hand", path.display(), e = e))?;
    log.push(tr_format!("VODKA: switched its own keyboard mode off ({FILE}: Enabled = 0)", FILE = FILE));
    log.push(tr("VODKA: if its launcher uses another bindings file, truekeys switches the mode off there at the first start and asks for one restart").into());
    Ok(())
}

/// Puts the game folder's bindings file back (a file truekeys made goes, when nothing else is in it).
pub fn switch_back_in(dir: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let path = dir.join(FILE);
    let Some(new) = change(&path, false)? else { return Ok(()) };
    restore(&path, new, log)
}

/// An explicit --no-vodka can retry an older failed restore even when the
/// option is already off. Without evidence of our edit, leave the file alone.
pub fn retry_restore_in(dir: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let path = dir.join(FILE);
    let Ok(Some(new)) = change(&path, false) else { return Ok(()) };
    if !bindings::flat_profile(&new.text) {
        return Ok(());
    }
    restore(&path, new, log)
}

fn restore(path: &Path, new: Change, log: &mut Vec<String>) -> Result<(), String> {
    if new.remove {
        std::fs::remove_file(path).map_err(|e| tr_format!("removing {}: {e}", path.display(), e = e))?;
    } else {
        write(path, &new.text).map_err(|e| tr_format!("writing {}: {e}", path.display(), e = e))?;
    }
    log.push(tr_format!("VODKA: its keyboard mode setting is back as it was ({FILE})", FILE = FILE));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) -> String {
        let off = switch_off(text).expect("was on");
        assert!(!mode_on(&off), "{off}");
        assert_eq!(switch_off(&off), None);
        assert_eq!(switch_back(&off).as_deref(), Some(text));
        off
    }

    #[test]
    fn bindings_file() {
        assert_eq!(round("Sensitivity = 0.135\nEnabled = 1 # mine\n"), "Sensitivity = 0.135\nEnabled = 0  # truekeys; before: Enabled = 1 # mine\n");
        assert!(round("MoveUp = W\n").starts_with("Enabled = 0  # truekeys; before: not set\n"));
        round("");
        round("\u{FEFF}Enabled = on\r\nA = Space\r\n");
        assert_eq!(switch_off("Enabled = 1\nenabled = no\n"), None, "the last line counts");
        // The plug-in's twin writes the same lines (crates/controls/src/vodka.rs).
        assert_eq!(switch_off("Enabled = 1\n").unwrap(), "Enabled = 0  # truekeys; before: Enabled = 1\n");
    }

    #[test]
    fn truekeys_ini_option() {
        let ini = "[options]\naim_key = Mouse2\nvodka = off\n\n[foot]\nvodka = on\n";
        assert!(!ini_on(ini), "only [options] counts");
        let on = set_ini(ini, true);
        assert!(ini_on(&on) && on.contains("[options]\naim_key = Mouse2\nvodka = on\n"));
        assert_eq!(set_ini(&on, false), ini);
        let repeated = "\u{feff}[options]\r\nvodka = off\r\nvodka = ON  # host\r\n[foot]\r\nvodka = off\r\n";
        assert!(ini_on(repeated));
        assert!(!ini_on(&set_ini(repeated, false)));
        assert!(ini_on("\u{feff}[options]\nvodka = on\n"));
        let added = set_ini("[options]\ntap_ms = 120\n", true);
        assert_eq!(added, "[options]\nvodka = on\ntap_ms = 120\n");
        assert!(ini_on(&set_ini("[foot]\nW = MOVE_UD*-1\n", true)));
        // The default file has the line.
        assert!(!ini_on(crate::payload::INI) && crate::payload::INI.contains("\nvodka = off\n"));
    }

    #[test]
    fn host_uses_only_real_option_headers_for_reads_and_writes() {
        // The game treats a malformed header as a bad line, and names are case sensitive.
        let ini = "[options]\nvodka = on\n[Options]\nvodka = off\n";
        assert!(ini_on(ini));
        assert_eq!(set_ini(ini, false), "[options]\nvodka = off\n[Options]\nvodka = off\n");
        assert!(!ini_on("[foot]\n[options\nvodka = on\n"));
        assert!(ini_on("[options]\n[foot\nvodka = on\nvodka = invalid\n"));
    }

    #[test]
    fn reject_foreign_or_oversized_bindings_before_the_install() {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-vodka-check-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(FILE);
        for text in ["[renderer]\nEnabled = 1".to_string(), "Enabled = ?".to_string(),
            "#".repeat(bindings::MAX_BINDINGS + 1), "#".repeat(bindings::MAX_BINDINGS - 1)] {
            std::fs::write(&p, &text).unwrap();
            assert!(check_in(&d, true).is_err());
            assert!(switch_off_in(&d, &mut vec![]).is_err());
            assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
        }
        std::fs::write(&p, "[renderer]\nEnabled = 1").unwrap();
        switch_back_in(&d, &mut vec![]).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[renderer]\nEnabled = 1");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_busy_profile_keeps_its_temporary_file_and_original_settings() {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-vodka-busy-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(FILE);
        let tmp = p.with_extension("ini.truekeys-tmp");
        let original = "Enabled = 1\nMoveUp = Z\n";
        std::fs::write(&p, original).unwrap();
        std::fs::write(&tmp, b"another writer").unwrap();
        assert!(switch_off_in(&d, &mut vec![]).is_err());
        assert_eq!(std::fs::read(&tmp).unwrap(), b"another writer");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), original);
        std::fs::remove_file(&tmp).unwrap();
        switch_off_in(&d, &mut vec![]).unwrap();
        switch_back_in(&d, &mut vec![]).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), original);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn retry_only_writes_a_confirmed_restore() {
        let d = std::env::temp_dir().join(format!("truekeys-vodka-retry-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(FILE);
        let mut log = vec![];
        retry_restore_in(&d, &mut log).unwrap();
        assert!(!p.exists());
        for text in [b"Enabled = 0 # my setting\n".as_slice(), b"Enabled = 1\n", b"\xff",
            b"[renderer]\nEnabled = 0  # truekeys; before: 1\n",
            b"Enabled = 0  # truekeys; before: Enabled = bad\n",
        ] {
            std::fs::write(&p, text).unwrap();
            retry_restore_in(&d, &mut log).unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), text);
        }
        assert!(log.is_empty());
        let off = "Enabled = 0  # truekeys; before: Enabled = 1 # mine\r\nMoveUp = Z";
        std::fs::write(&p, off).unwrap();
        let stage = p.with_extension("ini.truekeys-tmp");
        std::fs::write(&stage, b"busy").unwrap();
        assert!(retry_restore_in(&d, &mut log).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), off);
        std::fs::remove_file(stage).unwrap();
        retry_restore_in(&d, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Enabled = 1 # mine\r\nMoveUp = Z");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn files() {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-vodka-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(FILE);
        let mut log = Vec::new();
        // No file: one with only our line, gone again afterwards.
        switch_off_in(&d, &mut log).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().starts_with("Enabled = 0"));
        switch_back_in(&d, &mut log).unwrap();
        assert!(!p.exists());
        // An existing empty file takes precedence over a launcher fallback.
        std::fs::write(&p, b"").unwrap();
        switch_off_in(&d, &mut log).unwrap();
        switch_off_in(&d, &mut log).unwrap();
        assert!(!mode_on(&std::fs::read_to_string(&p).unwrap()));
        switch_back_in(&d, &mut log).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"");
        switch_off_in(&d, &mut log).unwrap();
        let muted = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, format!("{muted}MoveUp = Z")).unwrap();
        switch_back_in(&d, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "MoveUp = Z");
        // VODKA's own file: back exactly.
        std::fs::write(&p, "Enabled = 1\r\nMoveUp = W\r\n").unwrap();
        switch_off_in(&d, &mut log).unwrap();
        switch_back_in(&d, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Enabled = 1\r\nMoveUp = W\r\n");
        // Americas Launcher stores the previous value rather than the entire line.
        std::fs::write(&p, "Enabled = 0  # truekeys; before: 1\r\nMoveUp = Z").unwrap();
        switch_back_in(&d, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Enabled = 1\r\nMoveUp = Z");
        for original in ["  \r\n\n", "\u{feff}", "Enabled = 1  # mine  \r\nMoveUp = W"] {
            std::fs::write(&p, original).unwrap();
            switch_off_in(&d, &mut log).unwrap();
            switch_back_in(&d, &mut log).unwrap();
            assert_eq!(std::fs::read_to_string(&p).unwrap(), original);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
