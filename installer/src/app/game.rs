//! What truekeys says from inside the game: `truekeys-status.txt` beside the game, which it replaces
//! each time it reads truekeys.ini and every few seconds while the game runs. That tells the app
//! whether the game is running (with any host, under any process name) and whether a save was
//! taken cleanly, without the run log.

use std::path::Path;
use std::time::{Duration, SystemTime};

pub const STATUS_FILE: &str = "truekeys-status.txt";
/// The status file is rewritten every 5 s while the game runs; older than this means it stopped.
pub const RUNNING_WITHIN: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub version: String,
    /// How many times truekeys has read truekeys.ini this run.
    pub loads: u32,
    pub problems: u32,
    /// The problem lines truekeys reported.
    pub notes: Vec<String>,
}

impl Status {
    pub fn parse(text: &str) -> Status {
        let mut s = Status::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once(' ') else { continue };
            match k {
                "version" => s.version = v.trim().into(),
                "loads" => s.loads = v.trim().parse().unwrap_or(0),
                "problems" => s.problems = v.trim().parse().unwrap_or(0),
                "note" => s.notes.push(v.trim().into()),
                _ => {}
            }
        }
        s
    }
}

/// The status file now, and when it was written.
pub fn read(folder: &Path) -> Option<(Status, SystemTime)> {
    let p = folder.join(STATUS_FILE);
    let modified = std::fs::metadata(&p).ok()?.modified().ok()?;
    let text = std::fs::read_to_string(&p).ok()?;
    Some((Status::parse(&text), modified))
}

/// Whether the game is running in `folder`: truekeys rewrote its status file a moment ago. An
/// older truekeys has no status file; its run log being written a moment ago counts too.
pub fn running(folder: &Path) -> bool {
    let fresh = |t: SystemTime| SystemTime::now().duration_since(t).map_or(true, |age| age < RUNNING_WITHIN);
    if read(folder).is_some_and(|(_, t)| fresh(t)) {
        return true;
    }
    std::fs::read_dir(folder).ok().is_some_and(|rd| {
        rd.filter_map(|e| e.ok()).any(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("truekeys-run") && n.ends_with(".log") && e.metadata().and_then(|m| m.modified()).is_ok_and(fresh)
        })
    })
}

/// What happened after a write, as truekeys reported it.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// truekeys read the new file: 0 problems.
    Clean,
    /// truekeys read it and reported problem lines.
    Problems(Vec<String>),
    /// truekeys didn't read it in time (the game may have closed).
    NoAnswer,
}

/// After a write: waits up to `timeout` for truekeys to read the file again (its load count goes
/// past `loads_before`).
pub fn wait_for_reload(folder: &Path, loads_before: u32, timeout: Duration) -> Verdict {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(250));
        if let Some((s, _)) = read(folder) {
            // A restart resets the count: any count below the old one is a new run that read the file.
            if s.loads != loads_before {
                return if s.problems == 0 { Verdict::Clean } else { Verdict::Problems(s.notes) };
            }
        }
    }
    Verdict::NoAnswer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_the_runtime_writes() {
        let s = Status::parse("# truekeys status\nversion 0.5.2\nloads 3\nproblems 2\nnote line 4: no key \"Foo\"\nnote line 9: bad value\n");
        assert_eq!(s.version, "0.5.2");
        assert_eq!((s.loads, s.problems), (3, 2));
        assert_eq!(s.notes, ["line 4: no key \"Foo\"", "line 9: bad value"]);
    }

    #[test]
    fn running_follows_the_status_file() {
        let d = std::env::temp_dir().join(format!("truekeys-test-game-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(!running(&d));
        std::fs::write(d.join(STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
        assert!(running(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
