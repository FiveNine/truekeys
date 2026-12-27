//! A deferred native edit belongs to a game folder, across game and editor restarts.
//! Keep its label, expected live file and target together in one atomic replacement.
use super::{data::Settings, files};
use crate::hash;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

// Keep the INI size limit independent of the queue metadata.
const HEADER_LIMIT: usize = 4096;

pub struct Pending {
    pub label: String,
    pub text: String,
    pub expected: String,
}

fn path(data: &Path, folder: &str) -> io::Result<PathBuf> {
    let dir = Path::new(folder).canonicalize()?;
    let id = hash::bytes(dir.as_os_str().as_encoded_bytes())?;
    Ok(data.join("pending").join(format!("{id}.txt")))
}

/// Used only to notice a changed banner without reading and parsing an entire INI.
pub fn source(data: &Path, settings: &Settings) -> io::Result<PathBuf> {
    let folder = settings.game_folder.trim();
    let file = path(data, folder)?;
    if legacy(settings, folder) && !file.try_exists()? {
        return Ok(data.join("pending.ini"));
    }
    Ok(file)
}

fn legacy(settings: &Settings, folder: &str) -> bool {
    !settings.pending_label.is_empty() && settings.pending_folder == folder
}

pub fn read(data: &Path, settings: &Settings) -> io::Result<Option<Pending>> {
    let folder = settings.game_folder.trim();
    if folder.is_empty() {
        return Ok(None);
    }
    let record = match files::read_checked_limit(
        &path(data, folder)?,
        files::MAX_BYTES + HEADER_LIMIT,
    ) {
        Ok(record) => record,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            // The previous editor had one pending.ini, owned by the saved game folder.
            return if legacy(settings, folder) {
                let text = files::read_checked(&data.join("pending.ini"))?;
                // Legacy records lack a fingerprint. Require their live portion to
                // match the current INI, and never recreate a missing installation.
                let live = files::read_checked(&Path::new(folder).join(crate::core::INI))?;
                if crate::editor::swap::plan_swap(Some(&live), &text, true).write != live {
                    return Err(io::Error::new(ErrorKind::InvalidData,
                        crate::i18n::tr("truekeys.ini changed outside the app. The queued native changes were kept.")));
                }
                Ok(Some(Pending {
                    label: settings.pending_label.clone(),
                    text,
                    expected: hash::bytes(live.as_bytes())?,
                }))
            } else {
                Ok(None)
            };
        }
        Err(e) => return Err(e),
    };
    let mut fields = record.splitn(3, '\n');
    let invalid = || io::Error::new(ErrorKind::InvalidData, "invalid pending edit");
    let expected = fields
        .next()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid)?;
    let label = fields.next().ok_or_else(invalid)?;
    let text = fields.next().ok_or_else(invalid)?;
    if text.len() > files::MAX_BYTES || record.len() - text.len() > HEADER_LIMIT {
        return Err(invalid());
    }
    Ok(Some(Pending {
        label: label.into(),
        text: text.into(),
        expected: expected.into(),
    }))
}

fn remove(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Use the worker's folder, even if the editor has since selected another one.
pub fn update(
    data: &Path,
    settings: &mut Settings,
    folder: &str,
    label: &str,
    staged: Option<(&str, &str)>,
) -> io::Result<()> {
    let file = path(data, folder)?;
    if let Some((text, expected)) = staged {
        let record = format!("{expected}\n{}\n{text}", label.replace(['\r', '\n'], " "));
        if text.len() > files::MAX_BYTES || record.len() - text.len() > HEADER_LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "pending edit exceeds 4 MiB",
            ));
        }
        std::fs::create_dir_all(data.join("pending"))?;
        files::atomic_write(&file, record.as_bytes())?;
    }
    if legacy(settings, folder) {
        remove(&data.join("pending.ini"))?;
        settings.pending_label.clear();
        settings.pending_folder.clear();
    }
    if staged.is_none() {
        remove(&file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_queue_stays_with_its_original_folder_until_a_successful_save() {
        let root =
            std::env::temp_dir().join(format!("truekeys-legacy-pending-{}", std::process::id()));
        let other = root.join("other");
        fs::create_dir_all(&other).unwrap();
        let folder = root.display().to_string();
        let mut settings =
            Settings::parse(&format!("game_folder = {folder}\npending_label = first\n"));
        let target = "[native]\nQ = JUMP\n";
        fs::write(root.join("pending.ini"), target).unwrap();
        settings.game_folder = other.display().to_string();
        assert!(read(&root, &settings).unwrap().is_none());
        let here = settings.game_folder.clone();
        update(&root, &mut settings, &here, "second", None).unwrap();
        settings.game_folder.clone_from(&folder);
        assert!(read(&root, &settings).is_err());
        fs::write(
            root.join(crate::core::INI),
            "# external\n[native]\nSpace = JUMP\n",
        )
        .unwrap();
        assert!(read(&root, &settings).is_err());
        fs::write(root.join(crate::core::INI), "[native]\nSpace = JUMP\n").unwrap();
        assert_eq!(read(&root, &settings).unwrap().unwrap().text, target);
        update(&root, &mut settings, &folder, "saved", None).unwrap();
        assert!(!root.join("pending.ini").exists());
        assert!(read(&root, &settings).unwrap().is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn metadata_does_not_reduce_the_ini_limit_or_displace_an_edit_on_failure() {
        let root = std::env::temp_dir().join(format!("truekeys-large-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let folder = root.display().to_string();
        let mut settings = Settings {
            game_folder: folder.clone(),
            ..Settings::default()
        };
        let hash = hash::bytes(b"old").unwrap();
        let mut text = "x".repeat(files::MAX_BYTES);
        update(&root, &mut settings, &folder, "a\nb", Some((&text, &hash))).unwrap();
        text.push('x');
        assert!(update(&root, &mut settings, &folder, "new", Some((&text, &hash))).is_err());
        let edit = read(&root, &settings).unwrap().unwrap();
        assert_eq!(edit.label, "a b");
        assert_eq!(edit.text.len(), files::MAX_BYTES);
        fs::remove_dir_all(root).unwrap();
    }
}
