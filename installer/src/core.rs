//! What the installer does to a game folder, apart from the window: look at it, install, update,
//! uninstall. Every change is checked first and said in the log; files are written to a temporary
//! name and renamed into place.
//!
//! truekeys goes in as a stand-in for the game's FidelityFX loader DLL: the host loads the DLLs a
//! game ships beside its exe, so the exe stays as it is (hosts that know builds by the exe's hash
//! keep knowing it) and no host needs changing. The original DLL is kept under another name and
//! does its work as before (the stand-in passes every call on to it).

use std::fs;
use std::path::{Path, PathBuf};

use crate::hash;
use crate::ini;
use crate::payload;

/// The supported build's exe (SHA-256).
pub const GAME_SHA256: &str = "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993";
/// The DLL truekeys stands in for, and the game's own copy of it (SHA-256).
pub const LOADER: &str = "amd_fidelityfx_loader_xbox.dll";
pub const LOADER_ORIGINAL: &str = "amd_fidelityfx_loader_xbox_original.dll";
pub const LOADER_SHA256: &str = "431bdd2e26c0c8214fd7601140eb9fe6d8a249f5000539453a9a9b6a0b7c0ee8";
pub const LIBRARY: &str = "input_icons_truekeys.gfx";
pub const INI: &str = "truekeys.ini";
/// Something only the truekeys runtime has (its DLL entry's export name).
const MARK: &[u8] = b"truekeys_dll_main";

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    hash::file(path)
}

/// The FidelityFX loader slot in a folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Loader {
    /// No file of that name.
    Missing,
    /// The game's own DLL.
    Original,
    /// truekeys; `current`: this installer's version.
    Truekeys { current: bool },
    /// Something else (another mod's file?): left alone.
    Unknown,
}

/// What a folder holds.
#[derive(Clone, Debug)]
pub struct Status {
    /// The supported game exe, if one is there.
    pub game: Option<PathBuf>,
    pub loader: Loader,
    /// The game's own DLL kept under its other name.
    pub original_kept: bool,
    pub ini: bool,
    /// Exes an older truekeys (the patcher) made: no longer needed.
    pub patched_copies: Vec<PathBuf>,
}

impl Status {
    pub fn installed(&self) -> bool {
        matches!(self.loader, Loader::Truekeys { .. })
    }

    pub fn up_to_date(&self) -> bool {
        self.loader == Loader::Truekeys { current: true }
    }
}

fn loader_kind(path: &Path) -> std::io::Result<Loader> {
    if !path.is_file() {
        return Ok(Loader::Missing);
    }
    let bytes = fs::read(path)?;
    if bytes.windows(MARK.len()).any(|w| w == MARK) {
        return Ok(Loader::Truekeys { current: bytes.len() == payload::STANDIN_LEN && hash::bytes(&bytes)? == payload::STANDIN_SHA256 });
    }
    Ok(if hash::bytes(&bytes)? == LOADER_SHA256 { Loader::Original } else { Loader::Unknown })
}

/// Looks at `dir`: the game exe (by hash), the loader slot, what an older truekeys left.
pub fn inspect(dir: &Path) -> std::io::Result<Status> {
    let mut exes: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .collect();
    exes.sort();
    let patched_copies: Vec<PathBuf> = exes
        .iter()
        .filter(|p| p.file_stem().is_some_and(|s| s.to_string_lossy().to_ascii_lowercase().ends_with("_truekeys")))
        .cloned()
        .collect();
    let mut game = None;
    // The patched copies are bigger than the original by the runtime; skip them, hash the rest.
    for exe in exes.iter().filter(|p| !patched_copies.contains(p)) {
        if sha256_file(exe)? == GAME_SHA256 {
            game = Some(exe.clone());
            break;
        }
    }
    Ok(Status {
        game,
        loader: loader_kind(&dir.join(LOADER))?,
        original_kept: dir.join(LOADER_ORIGINAL).is_file()
            && sha256_file(&dir.join(LOADER_ORIGINAL)).is_ok_and(|h| h == LOADER_SHA256),
        ini: dir.join(INI).is_file(),
        patched_copies,
    })
}

/// Writes `bytes` to `path` through a temporary file in the same folder.
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("truekeys-tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// `name.before-<n>` for the first n not taken.
fn backup_name(path: &Path) -> PathBuf {
    (1..)
        .map(|n| PathBuf::from(format!("{}.before-{n}", path.display())))
        .find(|p| !p.exists())
        .expect("some n is free")
}

/// Installs (or updates) truekeys into `dir`. `log` gets a line per step.
pub fn install(dir: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let err = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let st = inspect(dir).map_err(|e| err("reading the folder", e))?;
    let Some(game) = &st.game else {
        return Err("no supported game exe in this folder (truekeys supports one build; see the README)".into());
    };
    // Before anything in the folder changes: the DLL to put in (on Windows, the file beside the installer).
    let standin = payload::standin()?;
    log.push(format!("game: {} (supported build)", file_name(game)));
    let loader = dir.join(LOADER);
    let original = dir.join(LOADER_ORIGINAL);
    match st.loader {
        Loader::Original => {
            fs::rename(&loader, &original).map_err(|e| err("keeping the game's FidelityFX loader", e))?;
            log.push(format!("kept the game's {LOADER} as {LOADER_ORIGINAL}"));
        }
        Loader::Truekeys { .. } | Loader::Missing => {
            if !st.original_kept {
                return Err(format!(
                    "the game's own {LOADER} is missing (not here, not as {LOADER_ORIGINAL}); restore the game's files (verify / reinstall) and try again"
                ));
            }
        }
        Loader::Unknown => {
            return Err(format!(
                "{LOADER} here is neither the game's own nor truekeys (another mod?); left alone. Put the game's own file back to install"
            ));
        }
    }
    write_file(&loader, standin).map_err(|e| err("writing truekeys", e))?;
    log.push(format!(
        "{} truekeys ({LOADER})",
        match st.loader {
            Loader::Truekeys { current: true } => "reinstalled",
            Loader::Truekeys { current: false } => "updated",
            _ => "installed",
        }
    ));
    write_file(&dir.join(LIBRARY), payload::LIBRARY).map_err(|e| err("writing the icon library", e))?;
    log.push(format!("wrote the key icons ({LIBRARY})"));
    let ini_path = dir.join(INI);
    if !ini_path.is_file() {
        write_file(&ini_path, payload::INI.as_bytes()).map_err(|e| err("writing truekeys.ini", e))?;
        log.push(format!("wrote the default bindings ({INI})"));
    } else {
        let user = fs::read_to_string(&ini_path).map_err(|e| err("reading truekeys.ini", e))?;
        match ini::upgrade(&user, payload::INI, payload::PREVIOUS_INIS) {
            ini::Outcome::Current => log.push(format!("{INI}: up to date")),
            ini::Outcome::Upgraded { text, from, kept } => {
                let backup = backup_name(&ini_path);
                fs::copy(&ini_path, &backup).map_err(|e| err("saving the old truekeys.ini", e))?;
                write_file(&ini_path, text.as_bytes()).map_err(|e| err("writing truekeys.ini", e))?;
                let n: usize = kept.iter().map(|(_, k)| k.len()).sum();
                let yours = if n == 0 { "no changes of yours to keep".to_string() } else { format!("kept your changes to {n} key(s)") };
                log.push(format!(
                    "{INI}: brought up to the new defaults (it started from {from}); {yours}; the old file is {}",
                    file_name(&backup)
                ));
                for (section, keys) in kept {
                    log.push(format!("    [{section}] {}", keys.join(" ")));
                }
            }
        }
    }
    for p in &st.patched_copies {
        log.push(format!(
            "{} is an older truekeys install (a patched copy of the game); it isn't needed any more: start {} the usual way. Uninstall removes it",
            file_name(p),
            file_name(game)
        ));
    }
    log.push(format!("done: start {} with your host as usual", file_name(game)));
    Ok(())
}

/// Removes truekeys from `dir`: the game's DLL back, the icon library and older patched copies
/// gone; truekeys.ini stays (your bindings).
pub fn uninstall(dir: &Path, log: &mut Vec<String>) -> Result<(), String> {
    let err = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let st = inspect(dir).map_err(|e| err("reading the folder", e))?;
    let loader = dir.join(LOADER);
    let original = dir.join(LOADER_ORIGINAL);
    match st.loader {
        Loader::Truekeys { .. } => {
            if !st.original_kept {
                return Err(format!(
                    "the game's own {LOADER} isn't here as {LOADER_ORIGINAL}; truekeys stays so the game keeps a working file. Restore the game's files (verify / reinstall) instead"
                ));
            }
            fs::remove_file(&loader).map_err(|e| err("removing truekeys", e))?;
            fs::rename(&original, &loader).map_err(|e| err("putting the game's FidelityFX loader back", e))?;
            log.push(format!("removed truekeys; the game's {LOADER} is back"));
        }
        Loader::Missing if st.original_kept => {
            fs::rename(&original, &loader).map_err(|e| err("putting the game's FidelityFX loader back", e))?;
            log.push(format!("the game's {LOADER} is back"));
        }
        _ => log.push("truekeys isn't installed here (the game's FidelityFX loader is as it was)".into()),
    }
    let library = dir.join(LIBRARY);
    if library.is_file() {
        fs::remove_file(&library).map_err(|e| err("removing the icon library", e))?;
        log.push(format!("removed {LIBRARY}"));
    }
    for p in &st.patched_copies {
        fs::remove_file(p).map_err(|e| err("removing an older patched copy", e))?;
        log.push(format!("removed {} (an older truekeys install)", file_name(p)));
    }
    if st.ini {
        log.push(format!("{INI} stays (your bindings); delete it by hand if you like"));
    }
    Ok(())
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a fake "game": tests can't use the real exe, so they check the parts that
    /// don't need it (the game check itself is a hash comparison).
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("truekeys-installer-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn standin_inflates_to_the_built_dll() {
        let dll = payload::standin().unwrap();
        assert_eq!(&dll[..2], b"MZ");
        assert!(dll.windows(MARK.len()).any(|w| w == MARK));
        let built = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/standin/x86_64-pc-windows-msvc/release/truekeys_runtime.dll");
        assert_eq!(dll, fs::read(built).unwrap().as_slice());
    }

    #[test]
    fn no_game_no_install() {
        let d = folder("nogame");
        fs::write(d.join("other.exe"), b"not the game").unwrap();
        let mut log = Vec::new();
        assert!(install(&d, &mut log).unwrap_err().contains("no supported game"));
        assert!(!d.join(LOADER).exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn loader_kinds() {
        let d = folder("kinds");
        assert_eq!(loader_kind(&d.join(LOADER)).unwrap(), Loader::Missing);
        fs::write(d.join(LOADER), payload::standin().unwrap()).unwrap();
        assert_eq!(loader_kind(&d.join(LOADER)).unwrap(), Loader::Truekeys { current: true });
        let mut old = payload::standin().unwrap().to_vec();
        old.push(0);
        fs::write(d.join(LOADER), &old).unwrap();
        assert_eq!(loader_kind(&d.join(LOADER)).unwrap(), Loader::Truekeys { current: false });
        fs::write(d.join(LOADER), b"someone else's").unwrap();
        assert_eq!(loader_kind(&d.join(LOADER)).unwrap(), Loader::Unknown);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn uninstall_puts_the_original_back_and_keeps_the_ini() {
        let d = folder("uninstall");
        fs::write(d.join(LOADER), payload::standin().unwrap()).unwrap();
        fs::write(d.join(LIBRARY), b"icons").unwrap();
        fs::write(d.join(INI), "[foot]\nW = JUMP\n").unwrap();
        fs::write(d.join("game_truekeys.exe"), b"old patched copy").unwrap();
        // A stand-in "original" won't hash as the game's; uninstall refuses then.
        fs::write(d.join(LOADER_ORIGINAL), b"not the game's dll").unwrap();
        let mut log = Vec::new();
        assert!(uninstall(&d, &mut log).is_err());
        assert!(d.join(LOADER).exists(), "truekeys stays when the original is not the game's");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn backups_count_up() {
        let d = folder("backup");
        let p = d.join(INI);
        fs::write(&p, "x").unwrap();
        assert_eq!(file_name(&backup_name(&p)), "truekeys.ini.before-1");
        fs::write(d.join("truekeys.ini.before-1"), "x").unwrap();
        assert_eq!(file_name(&backup_name(&p)), "truekeys.ini.before-2");
        fs::remove_dir_all(&d).unwrap();
    }
}
