//! Small file helpers.

use std::path::Path;

/// Writes `data` so a reader never sees half of it: a temporary file beside it, then a rename
/// (retried for a moment: on Windows a reader, such as the game reading truekeys.ini, can hold it
/// briefly).
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    stage(path, data, |tmp| std::fs::rename(tmp, path))
}

/// Recheck the deferred save before each replacement attempt. On Windows
/// keep writers out between the check and rename, including during a retry.
pub fn atomic_write_if(path: &Path, data: &[u8], check: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    stage(path, data, |tmp| {
        #[cfg(windows)]
        let _guard = {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ | FILE_SHARE_DELETE permits the rename but not concurrent writes.
            std::fs::OpenOptions::new().read(true).share_mode(1 | 4).open(path)?
        };
        check()?;
        std::fs::rename(tmp, path)
    })
}

fn stage(path: &Path, data: &[u8], replace: impl Fn(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write};
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // A PID can be reused. Never truncate an existing file or follow a link at a staging name.
    let base = format!(".{name}.tmp-{}", std::process::id());
    let mut tmp = path.with_file_name(&base);
    let mut suffix = 0;
    let mut file = loop {
        match std::fs::File::create_new(&tmp) {
            Ok(file) => break file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists && suffix < 32 => {
                suffix += 1;
                tmp = path.with_file_name(format!("{base}-{suffix}"));
            }
            Err(e) => return Err(e),
        }
    };
    let result = file.write_all(data);
    drop(file);
    result.and_then(|()| rename_with_retry(|| replace(&tmp))).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn rename_with_retry(replace: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    for i in 1..7u64 {
        match replace() {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) => {
                // 32: ERROR_SHARING_VIOLATION
                std::thread::sleep(std::time::Duration::from_millis(120 * i));
            }
            result => return result,
        }
    }
    replace()
}

pub(super) const MAX_BYTES: usize = 4 << 20;

/// Read at most one byte past the limit. Before replacing a file we must distinguish
/// an absent file from a read error or a partial document.
fn read_bytes(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::new(ErrorKind::InvalidData, "file exceeds 4 MiB"));
    }
    Ok(bytes)
}

/// A save, restore or preset import must never write replacement characters
/// over a file we cannot decode. Embedded NULs can indicate UTF-16.
pub fn read_checked(path: &Path) -> std::io::Result<String> {
    read_checked_limit(path, MAX_BYTES)
}

pub(super) fn read_checked_limit(path: &Path, limit: usize) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind};
    let bytes = read_bytes(path, limit)?;
    if bytes.contains(&0) {
        return Err(Error::new(ErrorKind::InvalidData, "expected UTF-8 without NUL bytes"));
    }
    String::from_utf8(bytes).map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// Read-only previews can still show as much of an old file as possible.
pub fn read_text(path: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(&read_bytes(path, MAX_BYTES).ok()?).into_owned())
}
