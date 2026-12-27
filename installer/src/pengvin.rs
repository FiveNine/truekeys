//! PengVIn, a native Linux host: the two settings in its `config.toml` truekeys needs. Only looked
//! at when the user picked PengVIn, or when truekeys was set up for it before. PengVIn's own keyboard and mouse mode changes the same places in
//! the game's code, so it has to be off, and so do its key prompts.
//!
//! The file is the user's: only the two lines change, each with a comment saying what was there, and
//! uninstalling puts that back.

#![cfg_attr(windows, allow(dead_code))] // PengVIn is a Linux host; uninstalling works anywhere.

use crate::i18n::tr;
use std::path::{Path, PathBuf};

/// Table, key: all to be `false`.
const SETTINGS: [(&str, &str); 2] = [("input", "keyboard_mouse"), ("dev.rico", "key_prompts")];
const NOTE: &str = "# truekeys; before: ";
const UNSET: &str = "not set";

/// Where PengVIn's settings file is (only the path: nothing is looked at).
pub fn config() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let base = base.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("PengVIn/config.toml"))
}

/// The line without its comment (a `#` outside quotes).
fn code(line: &str) -> &str {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') => return &line[..i],
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
    }
    line
}

/// `a . "b"` as `a.b`.
fn dotted(key: &str) -> String {
    key.split('.').map(|p| p.trim().trim_matches(['"', '\''])).collect::<Vec<_>>().join(".")
}

fn join(table: &str, key: &str) -> String {
    if table.is_empty() { key.to_string() } else { format!("{table}.{key}") }
}

/// What a line is: a `[table]` header, or a key with its full name and its value.
enum Line {
    Table(String),
    Key(String, String),
    Other,
}

fn lines(text: &str) -> Vec<(String, Line)> {
    let mut table = String::new();
    text.lines()
        .map(|l| {
            let c = code(l).trim();
            let kind = if let Some(t) = c.strip_prefix('[').and_then(|t| t.strip_suffix(']')).filter(|t| !t.starts_with('[')) {
                table = dotted(t);
                Line::Table(table.clone())
            } else if let Some((k, v)) = c.split_once('=') {
                Line::Key(join(&table, &dotted(k)), v.trim().to_string())
            } else {
                Line::Other
            };
            (l.to_string(), kind)
        })
        .collect()
}

fn render(original: &str, lines: Vec<String>) -> String {
    if lines.iter().map(String::as_str).eq(original.lines()) {
        return original.to_string();
    }
    let eol = if original.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = lines.join(eol);
    if !lines.is_empty() && (original.is_empty() || original.ends_with('\n')) {
        result.push_str(eol);
    }
    result
}

fn set_one(text: &str, table: &str, key: &str) -> Result<String, String> {
    let want = join(table, key);
    let mut all = lines(text);
    let noted = |before: &str| format!("{key} = false  {NOTE}{before}");
    if let Some(i) = all.iter().position(|(_, k)| matches!(k, Line::Key(n, _) if *n == want)) {
        let Line::Key(_, value) = &all[i].1 else { unreachable!() };
        if value == "false" {
            return Ok(text.to_string()); // Already so, by the user or by us.
        }
        // Keep the original spacing and inline comment for uninstall.
        let (name, rhs) = all[i].0.split_once('=').expect("parsed key");
        let before = rhs.trim_start();
        let gap = &rhs[..rhs.len() - before.len()];
        all[i].0 = format!("{name}={gap}false  {NOTE}{before}");
    } else if let Some(Line::Key(n, _)) = all.iter().map(|(_, k)| k).find(|k| matches!(k, Line::Key(n, _) if *n == table || table.starts_with(&format!("{n}.")))) {
        return Err(tr_format!("{n} is written as an inline table", n = n));
    } else if let Some(i) = all.iter().position(|(_, k)| matches!(k, Line::Table(t) if t == table)) {
        all.insert(i + 1, (noted(UNSET), Line::Other));
    } else if let Some(i) = all.iter().position(|(_, k)| matches!(k, Line::Key(n, _) if n.starts_with(&format!("{table}.")))) {
        // `rico.listen = true` under [dev]: a [dev.rico] header would be an error then.
        let name = all[i].0.split('=').next().unwrap_or_default().trim();
        let prefix = name.rsplit_once('.').map_or("", |(p, _)| p).to_string();
        all.insert(i, (format!("{}.{}", prefix.trim(), noted(UNSET)), Line::Other));
    } else {
        if all.last().is_some_and(|(l, _)| !l.trim().is_empty()) {
            all.push((String::new(), Line::Other));
        }
        all.push((format!("[{table}]  # added by truekeys"), Line::Other));
        all.push((noted(UNSET), Line::Other));
    }
    Ok(render(text, all.into_iter().map(|(l, _)| l).collect()))
}

/// The settings with PengVIn's own keyboard mode and key prompts off.
pub fn set(text: &str) -> Result<String, String> {
    SETTINGS.iter().try_fold(text.to_string(), |t, (table, key)| set_one(&t, table, key))
}

/// The settings with our lines put back to what they were.
pub fn unset(text: &str) -> String {
    let all = lines(text);
    let mut out: Vec<String> = Vec::new();
    for (i, (line, kind)) in all.iter().enumerate() {
        // Only undo an unchanged marker on the two settings we manage.
        let marked = match kind {
            Line::Key(name, value) if value == "false" => SETTINGS.iter()
                .find(|(t, k)| *name == join(t, k))
                .and_then(|(table, _)| line[code(line).len()..].strip_prefix(NOTE).map(|before| (table, before))),
            _ => None,
        };
        match marked {
            Some((table, before)) if before.trim() == UNSET => {
                if let Some(header) = out.last_mut().filter(|h| **h == format!("[{table}]  # added by truekeys")) {
                    // Removing the header would move any later settings into the previous table.
                    let next = all[i + 1..].iter().find(|(l, _)| !l.trim().is_empty());
                    if matches!(next, None | Some((_, Line::Table(_)))) {
                        out.pop();
                        if out.last().is_some_and(|b| b.is_empty()) {
                            out.pop();
                        }
                    } else {
                        *header = format!("[{table}]");
                    }
                }
            }
            Some((_, before)) if code(before).trim() == "true" => {
                let prefix = code(line).trim_end().strip_suffix("false").expect("marked false value");
                out.push(format!("{prefix}{before}"));
            }
            _ => out.push(line.clone()),
        }
    }
    render(text, out)
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    // Through a link (dotfiles kept elsewhere), so that it stays one.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let tmp = path.with_extension("toml.truekeys-tmp");
    crate::core::write_staged(&path, &tmp, text.as_bytes())
}

fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(tr_format!("reading {}: {e}", path.display(), e = e)),
    }
}

/// Switches PengVIn's own keyboard mode off in `path`.
pub fn switch_off(path: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let by_hand = tr("put keyboard_mouse = false under [input] and key_prompts = false under [dev.rico] there by hand");
    let old = read(path)?;
    let new = set(&old).map_err(|e| format!("{}: {e}; {by_hand}", path.display()))?;
    if new == old {
        log.push(tr_format!("PengVIn: its own keyboard mode is off already ({})", path.display()));
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| tr_format!("making {}: {e}", d.display(), e = e))?;
    }
    write(path, &new).map_err(|e| tr_format!("writing {}: {e}; {by_hand}", path.display(), e = e, by_hand = by_hand))?;
    log.push(tr_format!("PengVIn: switched its own keyboard mode and key prompts off ({})", path.display()));
    Ok(())
}

/// Puts PengVIn's settings in `path` back.
pub fn switch_back(path: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let old = read(path)?;
    if !old.contains(NOTE) {
        return Ok(());
    }
    let restored = unset(&old);
    if restored == old {
        return Ok(());
    }
    write(path, &restored).map_err(|e| tr_format!("writing {}: {e}", path.display(), e = e))?;
    log.push(tr_format!("PengVIn: its keyboard settings are back as they were ({})", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str, name: &str) -> Vec<String> {
        lines(text).into_iter().filter_map(|(_, k)| if let Line::Key(n, v) = k { (n == name).then_some(v) } else { None }).collect()
    }

    /// Sets, checks both are off exactly once, and that putting back gives the same file.
    fn round(text: &str) -> String {
        let on = set(text).unwrap();
        for (t, k) in SETTINGS {
            assert_eq!(value(&on, &join(t, k)), ["false"], "{on}");
        }
        assert_eq!(set(&on).unwrap(), on, "a second time changes nothing");
        assert_eq!(unset(&on), text, "{on}");
        on
    }

    #[test]
    fn new_tables_go_at_the_end() {
        round("");
        let on = round("# mine\ngame = \"/games/x # y\"\n\n[display]\nfsr4 = \"quality\"\n\n[profile.dlss.display]\ndlss = \"m\"\n");
        assert!(on.starts_with("# mine\n") && on.contains("\n[input]") && on.contains("\n[dev.rico]"));
    }

    #[test]
    fn tables_and_keys_already_there() {
        round("[input]\nmouse_sensitivity = 2.0\n[dev.rico]\nlisten = true\n[display]\nhdr = true\n");
        round("[input]\nkeyboard_mouse = true\n\n[ dev . rico ]\nkey_prompts = true\n");
        round("input.keyboard_mouse = true\n[dev]\nrico.listen = true\n");
        // A profile's table is another table.
        let on = round("[profile.pad.input]\nkeyboard_mouse = true\n");
        assert_eq!(value(&on, "profile.pad.input.keyboard_mouse"), ["true"]);
    }

    #[test]
    fn the_users_own_false_stays() {
        let mine = "[input]\nkeyboard_mouse = false # I use truekeys\n[dev.rico]\nkey_prompts = false\n";
        assert_eq!(set(mine).unwrap(), mine);
        assert_eq!(unset(mine), mine);
    }

    #[test]
    fn inline_tables_are_left_alone() {
        assert!(set("input = { mouse_sensitivity = 2.0 }\n").is_err());
        assert!(set("dev = { mod_menu = true }\n").is_err());
    }

    #[test]
    fn files() {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-pengvin-{}", std::process::id()));
        let p = d.join("PengVIn/config.toml");
        let mut log = Vec::new();
        switch_back(&p, &mut log).unwrap();
        assert!(log.is_empty() && !p.exists());
        switch_off(&p, &mut log).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("keyboard_mouse = false"));
        switch_back(&p, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_busy_staging_path_does_not_destroy_a_profile_or_another_file() {
        let d = std::env::temp_dir().join(format!("truekeys-pengvin-staging-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("config.toml");
        let tmp = d.join("config.toml.truekeys-tmp");
        let other = d.join("other.toml");
        let mine = "[input]\nkeyboard_mouse = true\n";
        std::fs::write(&path, mine).unwrap();
        std::fs::write(&other, "unrelated").unwrap();
        for op in [switch_off, switch_back] {
            let before = std::fs::read(&path).unwrap();
            std::fs::hard_link(&other, &tmp).unwrap();
            let result = op(&path, &mut vec![]);
            assert_eq!(std::fs::read_to_string(&other).unwrap(), "unrelated");
            assert_eq!(std::fs::read_to_string(&tmp).unwrap(), "unrelated");
            assert!(result.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
            std::fs::remove_file(&tmp).unwrap();
            op(&path, &mut vec![]).unwrap();
            assert!(!tmp.exists());
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn keep_later_settings_under_their_own_tables_on_uninstall() {
        let original = "[display]\nenabled = true\n";
        let installed = set(original).unwrap();
        let edited = installed.replace("before: not set\n", "before: not set\nsensitivity = 1.0\n");
        let restored = unset(&edited);
        for table in ["input", "dev.rico"] {
            assert_eq!(value(&restored, &join(table, "sensitivity")), ["1.0"], "{restored}");
        }
        assert!(value(&restored, "display.sensitivity").is_empty());
        assert!(!restored.contains(NOTE));
        assert_eq!(unset(&set(&restored).unwrap()), restored);
    }

    #[test]
    fn unrelated_markers_and_later_user_edits_do_not_belong_to_the_installer() {
        let text = "# truekeys; before: not set\n[profile.pad.input]\nkeyboard_mouse = false  # truekeys; before: true\n\
                    [input]\nkeyboard_mouse = true  # truekeys; before: not set\nlabel = '# truekeys; before: not set'\n";
        assert_eq!(unset(text), text);
        let custom = "[input]\r\nkeyboard_mouse = false  # truekeys; before: not set but keep it";
        assert_eq!(unset(custom), custom);
    }

    #[test]
    fn preserve_the_users_inline_comments_and_spacing() {
        round("[input]\r\nkeyboard_mouse = true  # mine\r\n[dev.rico]\r\nkey_prompts = true");
        round("input.keyboard_mouse=true  # keep this\n[dev.rico]\n  key_prompts   =   true # personal preference\n");
    }
}
