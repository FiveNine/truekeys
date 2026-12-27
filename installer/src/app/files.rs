//! Small file helpers.

use std::path::Path;

/// Writes `data` so a reader never sees half of it: a temporary file beside it, then a rename
/// (retried for a moment: on Windows a reader, such as the game reading truekeys.ini, can hold it
/// briefly).
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, data)?;
    let mut last = None;
    for i in 0..7u64 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::PermissionDenied) || e.raw_os_error() == Some(32) => {
                // 32: ERROR_SHARING_VIOLATION
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(120 * (i + 1)));
            }
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// Read at most one byte past the limit. Before replacing a file we must distinguish
/// an absent file from a read error or a partial document.
fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};
    const MAX: usize = 4 << 20;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take((MAX + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > MAX {
        return Err(Error::new(ErrorKind::InvalidData, "file exceeds 4 MiB"));
    }
    Ok(bytes)
}

/// A save, restore or preset import must never write replacement characters
/// over a file we cannot decode. Embedded NULs can indicate UTF-16.
pub fn read_checked(path: &Path) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind};
    let bytes = read_bytes(path)?;
    if bytes.contains(&0) {
        return Err(Error::new(ErrorKind::InvalidData, "expected UTF-8 without NUL bytes"));
    }
    String::from_utf8(bytes).map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// Read-only previews can still show as much of an old file as possible.
pub fn read_text(path: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(&read_bytes(path).ok()?).into_owned())
}
