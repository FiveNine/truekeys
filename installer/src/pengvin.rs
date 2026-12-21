//! PengVIn, a native Linux host: the settings in its `config.toml` truekeys needs. Only looked
//! at when the user picked PengVIn, or when truekeys was set up for it before. PengVIn's own keyboard and mouse mode changes the same places in
//! the game's code, so it has to be off, and its title/capture options set as expected.
//!
//! The file is the user's: only the changed lines change, each with a comment saying what was there, and
//! uninstalling puts that back.

#![cfg_attr(windows, allow(dead_code))] // PengVIn is a Linux host; uninstalling works anywhere.

use std::path::{Path, PathBuf};

/// Table, key, desired value.
const SETTINGS: [(&str, &str, &str); 3] = [
    ("input", "keyboard_mouse", "false"),
    ("input", "keyboard_to_title", "true"),
    ("input", "mouse_capture", "true"),
];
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

fn set_one(text: &str, table: &str, key: &str, target: &str) -> Result<String, String> {
    let want = join(table, key);
    let mut all = lines(text);
    let noted = |before: &str| format!("{key} = {target}  {NOTE}{before}");
    if let Some(i) = all.iter().position(|(_, k)| matches!(k, Line::Key(n, _) if *n == want)) {
        let Line::Key(_, value) = &all[i].1 else { unreachable!() };
        if value == target {
            return Ok(text.to_string()); // Already so, by the user or by us.
        }
        let name = all[i].0.split('=').next().unwrap_or(key).trim_end().to_string();
        all[i].0 = format!("{name} = {target}  {NOTE}{value}");
    } else if let Some(Line::Key(n, _)) = all.iter().map(|(_, k)| k).find(|k| matches!(k, Line::Key(n, _) if *n == table || table.starts_with(&format!("{n}.")))) {
        return Err(format!("{n} is written as an inline table"));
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
    Ok(all.into_iter().map(|(l, _)| l + "\n").collect())
}

/// The settings with PengVIn's keyboard/title/capture options set for truekeys.
pub fn set(text: &str) -> Result<String, String> {
    SETTINGS.iter().try_fold(text.to_string(), |t, (table, key, target)| set_one(&t, table, key, target))
}

/// The settings with our lines put back to what they were.
pub fn unset(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        match l.split_once(NOTE) {
            Some((_, before)) if before.trim() == UNSET => {
                // Our own table goes with its last line.
                if out.last().is_some_and(|h| h.ends_with("# added by truekeys")) {
                    out.pop();
                    if out.last().is_some_and(|b| b.trim().is_empty()) {
                        out.pop();
                    }
                }
            }
            Some((line, before)) => out.push(format!("{} = {}", line.split('=').next().unwrap_or_default().trim_end(), before.trim())),
            None => out.push(l.to_string()),
        }
    }
    out.into_iter().map(|l| l + "\n").collect()
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    // Through a link (dotfiles kept elsewhere), so that it stays one.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let tmp = path.with_extension("toml.truekeys-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

/// Switches PengVIn's own keyboard mode and related input settings for truekeys in `path`.
pub fn switch_off(path: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let by_hand = "set keyboard_mouse = false, keyboard_to_title = true, and mouse_capture = true under [input] there by hand";
    let old = read(path)?;
    let new = set(&old).map_err(|e| format!("{}: {e}; {by_hand}", path.display()))?;
    if new == old {
        log.push(format!("PengVIn: its own keyboard mode is off already ({})", path.display()));
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("making {}: {e}", d.display()))?;
    }
    write(path, &new).map_err(|e| format!("writing {}: {e}; {by_hand}", path.display()))?;
    log.push(format!("PengVIn: updated input settings for truekeys ({})", path.display()));
    Ok(())
}

/// Puts PengVIn's settings in `path` back.
pub fn switch_back(path: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let old = read(path)?;
    if !old.contains(NOTE) {
        return Ok(());
    }
    write(path, &unset(&old)).map_err(|e| format!("writing {}: {e}", path.display()))?;
    log.push(format!("PengVIn: its keyboard settings are back as they were ({})", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str, name: &str) -> Vec<String> {
        lines(text).into_iter().filter_map(|(_, k)| if let Line::Key(n, v) = k { (n == name).then_some(v) } else { None }).collect()
    }

    /// Sets, checks all targets are set once, and that putting back gives the same file.
    fn round(text: &str) -> String {
        let on = set(text).unwrap();
        for (t, k, expected) in SETTINGS {
            assert_eq!(value(&on, &join(t, k)), [expected], "{on}");
        }
        assert_eq!(set(&on).unwrap(), on, "a second time changes nothing");
        assert_eq!(unset(&on), text, "{on}");
        on
    }

    #[test]
    fn new_tables_go_at_the_end() {
        round("");
        let on = round("# mine\ngame = \"/games/x # y\"\n\n[display]\nfsr4 = \"quality\"\n\n[profile.dlss.display]\ndlss = \"m\"\n");
        assert!(on.starts_with("# mine\n") && on.contains("\n[input]"));
    }

    #[test]
    fn tables_and_keys_already_there() {
        round("[input]\nmouse_sensitivity = 2.0\n[dev.rico]\nlisten = true\n[display]\nhdr = true\n");
        round("[input]\nkeyboard_mouse = true\nkeyboard_to_title = false\nmouse_capture = false\n");
        round("input.keyboard_mouse = true\n[dev]\nrico.listen = true\n");
        // A profile's table is another table.
        let on = round("[profile.pad.input]\nkeyboard_mouse = true\n");
        assert_eq!(value(&on, "profile.pad.input.keyboard_mouse"), ["true"]);
    }

    #[test]
    fn the_users_own_values_stay() {
        let mine = "[input]\nkeyboard_mouse = false # I use truekeys\nkeyboard_to_title = true\nmouse_capture = true\n";
        assert_eq!(set(mine).unwrap(), mine);
        assert_eq!(unset(mine), mine);
    }

    #[test]
    fn inline_tables_are_left_alone() {
        assert!(set("input = { mouse_sensitivity = 2.0 }\n").is_err());
    }

    #[test]
    fn files() {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-pengvin-{}", std::process::id()));
        let p = d.join("PengVIn/config.toml");
        let mut log = Vec::new();
        switch_back(&p, &mut log).unwrap();
        assert!(log.is_empty() && !p.exists());
        switch_off(&p, &mut log).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains("keyboard_mouse = false"));
        assert!(written.contains("keyboard_to_title = true"));
        assert!(written.contains("mouse_capture = true"));
        switch_back(&p, &mut log).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
