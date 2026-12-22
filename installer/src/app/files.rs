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

/// The file's text, with `\0`-free UTF-8 (lossy) and a size limit; None when missing.
pub fn read_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 4 << 20 {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
