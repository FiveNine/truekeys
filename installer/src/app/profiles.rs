//! Profiles: named truekeys.ini files kept in the app's data folder, each with a colour and an
//! optional global hotkey. `profiles/index.txt` lists them in order (one per line: id, colour,
//! hotkey, name, separated by tabs); each one's text is `profiles/<id>.ini`.

use crate::i18n::tr;
use std::path::{Path, PathBuf};

use super::files::{atomic_write, read_text};

pub const COLORS: [[u8; 3]; 6] = [[0x5a, 0xa2, 0xf0], [0xf0, 0xa8, 0x40], [0xf0, 0x6a, 0x62], [0x4c, 0xc2, 0x87], [0xa5, 0x85, 0xf5], [0x3f, 0xc3, 0xd1]];

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// 8 hex digits.
    pub id: String,
    pub name: String,
    pub color: [u8; 3],
    /// A global hotkey such as `Alt+F2`, or empty.
    pub hotkey: String,
}

pub struct Profiles {
    dir: PathBuf,
    pub list: Vec<Profile>,
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

/// Names and hotkeys stay on one line and in reasonable lengths.
fn clean(s: &str, max: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(max).collect()
}

fn new_id(taken: &[Profile]) -> String {
    use std::hash::{BuildHasher, Hasher};
    loop {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let id = format!("{:08x}", h.finish() as u32);
        if !taken.iter().any(|p| p.id == id) {
            return id;
        }
    }
}

/// The personal preset as it was before the editor started saving.
pub struct Update {
    path: PathBuf,
    before: String,
}

impl Update {
    /// Applying a preset can adjust just the installation's VODKA flag.
    pub fn matches(&self, saved: &str) -> bool {
        if self.before == saved {
            return true;
        }
        let on = crate::vodka::ini_on(saved);
        on != crate::vodka::ini_on(&self.before) && crate::vodka::set_ini(&self.before, on) == saved
    }

    pub fn write(&self, text: &str) -> std::io::Result<()> {
        super::files::atomic_write_if(&self.path, text.as_bytes(), || {
            if super::files::read_checked(&self.path)? != self.before {
                return Err(std::io::Error::other(tr("The preset changed outside the app.")));
            }
            Ok(())
        })
    }
}

impl Profiles {
    pub fn load(data_dir: &Path) -> Profiles {
        let dir = data_dir.join("profiles");
        let mut list = Vec::new();
        for line in read_text(&dir.join("index.txt")).unwrap_or_default().lines() {
            let parts: Vec<&str> = line.splitn(4, '\t').collect();
            let [id, color, hotkey, name] = parts[..] else { continue };
            if id.len() != 8 || !id.chars().all(|c| c.is_ascii_hexdigit()) || !dir.join(format!("{id}.ini")).is_file() {
                continue;
            }
            list.push(Profile { id: id.into(), name: name.into(), color: parse_hex(color).unwrap_or(COLORS[0]), hotkey: hotkey.into() });
        }
        Profiles { dir, list }
    }

    fn save_index(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let text: String = self.list.iter().map(|p| format!("{}\t{}\t{}\t{}\n", p.id, hex(p.color), p.hotkey, p.name)).collect();
        atomic_write(&self.dir.join("index.txt"), text.as_bytes())
    }

    fn file_of(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.ini"))
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.list.iter().find(|p| p.id == id)
    }

    pub fn text(&self, id: &str) -> Option<String> {
        self.get(id)?;
        super::files::read_checked(&self.file_of(id)).ok()
    }

    /// A new profile at the end of the list.
    pub fn create(&mut self, name: &str, text: &str) -> std::io::Result<Profile> {
        let p = Profile {
            id: new_id(&self.list),
            name: Some(clean(name, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Untitled").into()),
            color: COLORS[self.list.len() % COLORS.len()],
            hotkey: String::new(),
        };
        std::fs::create_dir_all(&self.dir)?;
        atomic_write(&self.file_of(&p.id), text.as_bytes())?;
        self.list.push(p.clone());
        self.save_index()?;
        Ok(p)
    }

    pub fn update(&self, id: &str) -> Option<Update> {
        Some(Update { path: self.file_of(id), before: self.text(id)? })
    }

    pub fn rename(&mut self, id: &str, name: &str) -> std::io::Result<()> {
        let name = clean(name, 60);
        if let Some(p) = self.list.iter_mut().find(|p| p.id == id) {
            if !name.is_empty() {
                p.name = name;
            }
        }
        self.save_index()
    }

    pub fn set_color(&mut self, id: &str, color: [u8; 3]) -> std::io::Result<()> {
        if let Some(p) = self.list.iter_mut().find(|p| p.id == id) {
            p.color = color;
        }
        self.save_index()
    }

    pub fn set_hotkey(&mut self, id: &str, hotkey: &str) -> std::io::Result<()> {
        let hotkey = clean(hotkey, 40);
        if let Some(p) = self.list.iter_mut().find(|p| p.id == id) {
            p.hotkey = hotkey;
        }
        self.save_index()
    }

    pub fn remove(&mut self, id: &str) -> std::io::Result<()> {
        self.list.retain(|p| p.id != id);
        let _ = std::fs::remove_file(self.file_of(id));
        self.save_index()
    }

    /// Moves a profile one place up (`-1`) or down (`1`).
    pub fn shift(&mut self, id: &str, delta: isize) -> std::io::Result<()> {
        let Some(i) = self.list.iter().position(|p| p.id == id) else { return Ok(()) };
        let j = i as isize + delta;
        if j < 0 || j as usize >= self.list.len() {
            return Ok(());
        }
        self.list.swap(i, j as usize);
        self.save_index()
    }

    /// The profile after `id` in the list (the first one when `id` isn't there).
    pub fn next_after(&self, id: &str) -> Option<&Profile> {
        let i = self.list.iter().position(|p| p.id == id).map_or(0, |i| (i + 1) % self.list.len().max(1));
        self.list.get(i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rename_reorder_reload() {
        let d = std::env::temp_dir().join(format!("truekeys-test-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut ps = Profiles::load(&d);
        let a = ps.create("Driving\tkeys", "[car]\nW = VEH_ACCELERATE\n").unwrap();
        let b = ps.create("", "[foot]\n").unwrap();
        assert_eq!(a.name, "Driving keys");
        assert_eq!(b.name, "Untitled");
        ps.set_hotkey(&b.id, "Alt+F3").unwrap();
        ps.shift(&b.id, -1).unwrap();
        ps.rename(&a.id, "Cars").unwrap();
        let again = Profiles::load(&d);
        assert_eq!(again.list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Untitled", "Cars"]);
        assert_eq!(again.list[0].hotkey, "Alt+F3");
        assert_eq!(again.text(&a.id).unwrap(), "[car]\nW = VEH_ACCELERATE\n");
        assert_eq!(again.next_after(&a.id).unwrap().id, b.id);
        let mut again = again;
        again.remove(&b.id).unwrap();
        assert_eq!(Profiles::load(&d).list.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_malformed_preset_cannot_be_applied_as_replacement_characters() {
        let d = std::env::temp_dir().join(format!("truekeys-invalid-preset-{}", std::process::id()));
        let mut profiles = Profiles::load(&d);
        let p = profiles.create("Driving", "[foot]\nW = MOVE_UD\n").unwrap();
        std::fs::write(profiles.file_of(&p.id), b"[foot]\nW = \xff\n").unwrap();
        assert!(profiles.text(&p.id).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}
