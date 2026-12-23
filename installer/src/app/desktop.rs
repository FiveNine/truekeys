//! Linux: puts truekeys in the desktop's app menu and taskbar, only when the user asks (Settings).
//! A desktop entry named after the window's app id (`truekeys.desktop`) and its icon, under
//! ~/.local/share. On Wayland the taskbar finds a window's icon only that way: the window can't
//! hand over its own picture.

use std::path::{Path, PathBuf};

/// The app id the window reports; the entry's file name has to match it.
pub const APP_ID: &str = "truekeys";

/// Icon sizes written (the app's own icon files, as they are): every size, so the taskbar picks
/// a crisp one instead of scaling.
const SIZES: [usize; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Where the entry stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Not added.
    Missing,
    /// Added, it starts this exe and has this version's icon.
    Current,
    /// Added, but out of date: it starts another copy (this one moved, or another download) or
    /// has an older icon.
    Outdated,
}

/// ~/.local/share, or $XDG_DATA_HOME when it is set.
fn data_home() -> Option<PathBuf> {
    match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => Some(p),
        _ => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")),
    }
}

fn entry_path(home: &Path) -> PathBuf {
    home.join("applications").join(format!("{APP_ID}.desktop"))
}

fn icon_path(home: &Path, size: usize) -> PathBuf {
    home.join(format!("icons/hicolor/{size}x{size}/apps/{APP_ID}.png"))
}

pub fn state() -> State {
    let (Some(home), Ok(exe)) = (data_home(), std::env::current_exe()) else { return State::Missing };
    let Ok(text) = std::fs::read_to_string(entry_path(&home)) else { return State::Missing };
    let starts_this = text.lines().any(|l| l == exec_line(&exe));
    let icons_match = shipped_icons().all(|(size, png)| std::fs::read(icon_path(&home, size)).is_ok_and(|f| f == png));
    if starts_this && icons_match {
        State::Current
    } else {
        State::Outdated
    }
}

fn shipped_icons() -> impl Iterator<Item = (usize, &'static [u8])> {
    crate::ui::logo::ICONS.iter().copied().filter(|(s, _)| SIZES.contains(s))
}

/// Writes the icon and the entry for this exe (replacing an older one).
pub fn add() -> Result<(), String> {
    let home = data_home().ok_or("no home folder ($HOME isn't set)")?;
    let exe = std::env::current_exe().map_err(|e| tr_format!("can't find this program's path: {e}", e = e))?;
    for (size, png) in shipped_icons() {
        write(&icon_path(&home, size), png)?;
    }
    write(&entry_path(&home), entry(&exe).as_bytes())?;
    reload_icons();
    Ok(())
}

/// Removes the entry and its icons.
pub fn remove() -> Result<(), String> {
    let home = data_home().ok_or("no home folder ($HOME isn't set)")?;
    for path in std::iter::once(entry_path(&home)).chain(SIZES.iter().map(|&s| icon_path(&home, s))) {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(tr_format!("can't remove {}: {e}", path.display(), e = e)),
        }
    }
    reload_icons();
    Ok(())
}

/// Tells KDE to drop the icons it holds in memory (the signal System Settings sends when the icon
/// theme changes). Without it KWin and the panel keep showing the icon they loaded first, even
/// after the files change. Other desktops ignore the signal; a missing dbus-send is fine too.
fn reload_icons() {
    if cfg!(test) {
        return; // tests write to a scratch folder: leave the real desktop alone
    }
    let _ = std::process::Command::new("dbus-send")
        .args(["--session", "--type=signal", "/KIconLoader", "org.kde.KIconLoader.iconChanged", "int32:0"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Writes a new file and renames it over the old one. The rename also changes the folder, which
/// is what icon caches (KDE's) watch: rewriting a file in place can leave the old icon showing.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| tr_format!("can't create {}: {e}", dir.display(), e = e))?;
    let tmp = dir.join(format!(".{}.new", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&tmp, bytes).map_err(|e| tr_format!("can't write {}: {e}", tmp.display(), e = e))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        tr_format!("can't replace {}: {e}", path.display(), e = e)
    })
}

fn entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=truekeys\nComment=Install truekeys and edit its key bindings\n{}\nIcon={APP_ID}\nTerminal=false\nCategories=Game;Utility;\nStartupWMClass={APP_ID}\n",
        exec_line(exe)
    )
}

/// The Exec line: the path in double quotes, escaped as the Desktop Entry spec asks (the quoting
/// rules, then the file's own backslash escape, and `%` doubled).
fn exec_line(exe: &Path) -> String {
    let mut quoted = String::from("\"");
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => quoted.push_str(&format!("\\\\{c}")),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    format!("Exec={quoted}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_line_quotes_and_escapes_the_path() {
        assert_eq!(exec_line(Path::new("/home/a b/truekeys")), "Exec=\"/home/a b/truekeys\"");
        assert_eq!(exec_line(Path::new("/x/100%/$y")), "Exec=\"/x/100%%/\\\\$y\"");
    }

    #[test]
    fn add_then_remove_in_a_scratch_data_folder() {
        // The only test that sets XDG_DATA_HOME, so it can't upset another test.
        let home = std::env::temp_dir().join(format!("truekeys-desktop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("XDG_DATA_HOME", &home);
        assert_eq!(state(), State::Missing);

        add().unwrap();
        assert_eq!(state(), State::Current);
        let text = std::fs::read_to_string(home.join("applications/truekeys.desktop")).unwrap();
        let exe = std::env::current_exe().unwrap();
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains(&format!("\nExec=\"{}\"\n", exe.display())));
        assert!(text.contains("\nIcon=truekeys\n") && text.contains("\nStartupWMClass=truekeys\n"));
        for size in SIZES {
            let png = std::fs::read(home.join(format!("icons/hicolor/{size}x{size}/apps/truekeys.png"))).unwrap();
            let shipped = crate::ui::logo::ICONS.iter().find(|(s, _)| *s == size).unwrap().1;
            assert_eq!(png, shipped, "{size} px icon is the shipped file");
        }

        // An older icon (the tiled one an earlier build wrote).
        std::fs::write(home.join("icons/hicolor/32x32/apps/truekeys.png"), b"old icon").unwrap();
        assert_eq!(state(), State::Outdated);
        add().unwrap();
        assert_eq!(state(), State::Current);
        assert!(!home.join("icons/hicolor/32x32/apps/.truekeys.png.new").exists(), "no temporary file left");

        // An entry that starts another copy.
        std::fs::write(home.join("applications/truekeys.desktop"), text.replace(&exe.display().to_string(), "/elsewhere/truekeys")).unwrap();
        assert_eq!(state(), State::Outdated);

        remove().unwrap();
        assert_eq!(state(), State::Missing);
        assert!(!home.join("icons/hicolor/256x256/apps/truekeys.png").exists());
        let _ = std::fs::remove_dir_all(&home);
    }
}
