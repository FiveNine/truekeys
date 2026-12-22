//! Backups of truekeys.ini, taken before every write: `backups/truekeys.ini.<UTC stamp>-<label>.bak`
//! in the app's data folder, the newest few kept.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Backup {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

/// "20261217-091502" (UTC) for a time.
pub fn stamp(t: SystemTime) -> String {
    let secs = t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

/// Copies `ini` into `dir` as a new backup; returns its path.
pub fn create(ini: &Path, dir: &Path, label: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let text = std::fs::read(ini)?;
    let safe: String = label.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).take(40).collect();
    let base = format!("truekeys.ini.{}{}", stamp(SystemTime::now()), if safe.is_empty() { String::new() } else { format!("-{safe}") });
    let mut path = dir.join(format!("{base}.bak"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base}-{n}.bak"));
        n += 1;
    }
    std::fs::write(&path, text)?;
    Ok(path)
}

/// The backups, newest first.
pub fn list(dir: &Path) -> Vec<Backup> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Backup> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("truekeys.ini.") && name.ends_with(".bak")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            Some(Backup { name, path: e.path(), size: meta.len(), modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.name.cmp(&a.name)));
    out
}

/// Deletes all but the newest `keep`.
pub fn prune(dir: &Path, keep: usize) -> usize {
    let old: Vec<Backup> = list(dir).into_iter().skip(keep).collect();
    for b in &old {
        let _ = std::fs::remove_file(&b.path);
    }
    old.len()
}

/// Whether `path` is one of the backups in `dir` (the only files a restore may read).
pub fn is_backup(dir: &Path, path: &Path) -> bool {
    path.parent() == Some(dir) && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("truekeys.ini.") && n.to_string_lossy().ends_with(".bak"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(SystemTime::UNIX_EPOCH), "19700101-000000");
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_797_492_302); // 2026-12-17 07:25:02 UTC
        assert_eq!(stamp(t), "20261217-072502");
        let leap = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(951_782_400); // 2000-02-29
        assert_eq!(stamp(leap), "20000229-000000");
    }

    #[test]
    fn create_list_prune() {
        let d = std::env::temp_dir().join(format!("truekeys-test-backups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ini = d.join("truekeys.ini");
        std::fs::write(&ini, "[foot]\n").unwrap();
        let dir = d.join("backups");
        let a = create(&ini, &dir, "before editor").unwrap();
        let b = create(&ini, &dir, "before editor").unwrap();
        assert_ne!(a, b);
        assert!(a.file_name().unwrap().to_string_lossy().contains("-before_editor"));
        assert_eq!(list(&dir).len(), 2);
        assert!(is_backup(&dir, &a));
        assert!(!is_backup(&dir, &ini));
        assert_eq!(prune(&dir, 1), 1);
        assert_eq!(list(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
