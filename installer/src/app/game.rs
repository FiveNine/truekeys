//! What truekeys says from inside the game: `truekeys-status.txt` beside the game, which it replaces
//! each time it reads truekeys.ini and every few seconds while the game runs. That tells the app
//! whether the game is running (with any host, under any process name) and whether a save was
//! taken cleanly, without the run log.

use std::path::Path;
use std::time::{Duration, SystemTime};

#[cfg(windows)]
pub(crate) use super::live_frame::WINDOWS_KEY as LIVE_KEY;
#[cfg(not(windows))]
pub(crate) use super::live_frame::LINUX_KEY as LIVE_KEY;

#[cfg(target_os = "linux")]
#[path = "../../../crates/host/src/native/process_stamp.rs"]
mod stamp;

pub const STATUS_FILE: &str = "truekeys-status.txt";
/// The input loop refreshes the status every 5 s, except during long loads.
pub const RUNNING_WITHIN: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub version: String,
    live: Option<u64>,
    owner: Option<Owner>,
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
            let Some((k, v)) = line.split_once(' ') else {
                continue;
            };
            match k {
                LIVE_KEY => s.live = session_id(v),
                #[cfg(windows)]
                "session-win" => s.owner = session_id(v).map(Owner),
                #[cfg(target_os = "linux")]
                "session-linux" => s.owner = Owner::parse(v),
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

fn session_id(hex: &str) -> Option<u64> {
    if hex.len() != 16 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(hex, 16).ok().filter(|&id| id != 0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg(windows)]
struct Owner(u64);

#[cfg(windows)]
impl Owner {
    fn alive(self) -> bool {
        #[link(name = "kernel32", kind = "raw-dylib")]
        extern "system" {
            fn OpenFileMappingA(access: u32, inherit: i32, name: *const u8) -> usize;
            fn CloseHandle(handle: usize) -> i32;
        }
        let name = format!("Local\\TrueKeys.Session.{:016x}\0", self.0);
        // SAFETY: FILE_MAP_READ with a NUL-terminated, fixed-format name.
        // Never cache this handle. Only the runtime should keep the marker alive.
        unsafe {
            let handle = OpenFileMappingA(4, 0, name.as_ptr());
            if handle == 0 {
                return false;
            }
            CloseHandle(handle);
            true
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg(not(windows))]
struct Owner {
    pid: u32,
    start: u64,
}

#[cfg(target_os = "linux")]
impl Owner {
    fn parse(s: &str) -> Option<Self> {
        let (pid, start) = s.split_once(' ')?;
        let pid = pid.parse().ok()?;
        (pid != 0).then_some(Self {
            pid,
            start: start.parse().ok()?,
        })
    }

    fn alive(self) -> bool {
        std::fs::read(format!("/proc/{}/stat", self.pid))
            .ok()
            .and_then(|stat| stamp::start_tick(&stat))
            == Some(self.start)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
impl Owner {
    fn alive(self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Presence {
    #[default]
    Closed,
    Running {
        live: Option<u64>,
        waiting: bool,
    },
}

impl Presence {
    pub fn running(self) -> bool {
        self != Self::Closed
    }

    pub fn waiting(self) -> bool {
        matches!(self, Self::Running { waiting: true, .. })
    }

    pub fn live(self) -> Option<u64> {
        match self {
            Self::Closed => None,
            Self::Running { live, .. } => live,
        }
    }
}

/// Retain only the session identity. Opening the marker for longer would
/// prevent the OS from removing it when the game exits.
#[derive(Default)]
struct Monitor {
    sessions: std::collections::BTreeMap<std::path::PathBuf, (Owner, Option<u64>)>,
}

impl Monitor {
    /// A paused input loop neither refreshes status nor acknowledges new settings.
    /// Keep native edits staged while the same runtime still owns the session.
    pub fn poll(&mut self, folder: &Path) -> Presence {
        let status = read(folder);
        let owner = status.as_ref().and_then(|(s, _)| s.owner);
        // The status file can briefly disappear or be incomplete during replacement.
        // Only bridge a gap for a verified owner in this exact game folder.
        // Switching to a second installation must not make the first look closed.
        self.sessions.retain(|_, (owner, _)| owner.alive());
        if let Some((last, live)) = self.sessions.get(folder) {
            let missing_live =
                live.is_some() && status.as_ref().is_some_and(|(s, _)| s.live.is_none());
            if owner.is_none() || (owner == Some(*last) && missing_live) {
                return Presence::Running {
                    live: *live,
                    waiting: true,
                };
            }
        }
        let now = SystemTime::now();
        let fresh = |t: SystemTime| {
            now.duration_since(t)
                .map_or(true, |age| age < RUNNING_WITHIN)
        };
        if let Some((s, modified)) = status {
            let waiting = !fresh(modified);
            if !waiting || s.owner.is_some_and(Owner::alive) {
                if let Some(owner) = s.owner {
                    self.sessions.insert(folder.to_owned(), (owner, s.live));
                }
                return Presence::Running {
                    live: s.live,
                    waiting,
                };
            }
        }
        self.sessions.remove(folder);
        // Older versions can also signal activity through their run log.
        let logging = std::fs::read_dir(folder).ok().is_some_and(|rd| {
            rd.filter_map(|e| e.ok()).any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.starts_with("truekeys-run")
                    && n.ends_with(".log")
                    && e.metadata().and_then(|m| m.modified()).is_ok_and(fresh)
            })
        });
        if logging {
            Presence::Running {
                live: None,
                waiting: false,
            }
        } else {
            Presence::Closed
        }
    }
}

// The UI polls the status once, then reuses its session ID on live repaints.
// A save worker that probes a different installation must not change the UI's view.
#[derive(Default)]
struct LastPoll {
    monitor: Monitor,
    folder: std::path::PathBuf,
    presence: Presence,
}

thread_local! {
    static LAST_POLL: std::cell::RefCell<LastPoll> = std::cell::RefCell::default();
}

/// Always probe again, including when this is called from a save worker.
pub fn running(folder: &Path) -> bool {
    LAST_POLL.with_borrow_mut(|last| {
        last.presence = last.monitor.poll(folder);
        if last.folder != folder {
            last.folder = folder.to_owned();
        }
        last.presence.running()
    })
}

/// Never use the previous game's channel while waiting for a new folder's first poll.
pub fn last_presence(folder: &Path) -> Presence {
    LAST_POLL.with_borrow(|last| {
        if last.folder == folder { last.presence } else { Presence::Closed }
    })
}

#[cfg(test)]
pub fn presence(folder: &Path) -> Presence {
    Monitor::default().poll(folder)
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
                return if s.problems == 0 {
                    Verdict::Clean
                } else {
                    Verdict::Problems(s.notes)
                };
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
    fn display_uses_only_the_last_probe_of_this_folder_on_this_thread() {
        let dir = std::env::temp_dir().join(format!("truekeys-poll-view-{}", std::process::id()));
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let status = dir.join(STATUS_FILE);
        std::fs::write(&status, format!("{LIVE_KEY} 0000000000000001\n")).unwrap();
        assert!(running(&dir));
        assert_eq!(last_presence(&dir).live(), Some(1));
        assert_eq!(last_presence(&other), Presence::Closed);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(last_presence(&dir), Presence::Closed);
                assert!(!running(&other));
            });
        });
        assert_eq!(last_presence(&dir).live(), Some(1));
        std::fs::remove_file(status).unwrap();
        assert!(!running(&dir));
        assert_eq!(last_presence(&dir), Presence::Closed);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn running_follows_the_status_file() {
        let d = std::env::temp_dir().join(format!("truekeys-test-game-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(!presence(&d).running());
        std::fs::write(d.join(STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
        assert!(presence(&d).running());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn age(path: &Path) {
        let old = SystemTime::now() - Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }

    #[test]
    fn stale_legacy_status_and_malformed_sessions_expire() {
        let dir = std::env::temp_dir().join(format!("truekeys-legacy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let status = dir.join(STATUS_FILE);
        for bad in ["0000000000000000", "+000000000000001", "../../bad", "123"] {
            std::fs::write(
                &status,
                format!("loads 1\n{LIVE_KEY} {bad}\nsession-win {bad}\nsession-linux 0 0\n"),
            )
            .unwrap();
            assert_eq!(
                presence(&dir),
                Presence::Running {
                    live: None,
                    waiting: false
                }
            );
            age(&status);
            assert_eq!(presence(&dir), Presence::Closed);
        }
        let log = dir.join("truekeys-run3.log");
        std::fs::write(&log, "running").unwrap();
        assert!(presence(&dir).running());
        age(&log);
        assert_eq!(presence(&dir), Presence::Closed);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    fn own_session(id: u64) -> (String, std::os::windows::io::OwnedHandle) {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        #[link(name = "kernel32", kind = "raw-dylib")]
        extern "system" {
            fn CreateFileMappingA(
                file: usize,
                attrs: usize,
                protect: u32,
                high: u32,
                low: u32,
                name: *const u8,
            ) -> usize;
        }
        let name = format!("Local\\TrueKeys.Session.{id:016x}\0");
        // SAFETY: non-inheritable, pagefile-backed mapping, owned until child exit.
        let h = unsafe { CreateFileMappingA(usize::MAX, 0, 4, 0, 1, name.as_ptr()) };
        assert_ne!(h, 0);
        (format!("session-win {id:016x}"), unsafe {
            OwnedHandle::from_raw_handle(h as _)
        })
    }

    #[cfg(target_os = "linux")]
    fn own_session(_: u64) -> (String, ()) {
        let pid = std::process::id();
        let stat = std::fs::read("/proc/self/stat").unwrap();
        let start = stamp::start_tick(&stat).unwrap();
        assert!(!Owner {
            pid,
            start: start + 1
        }
        .alive());
        (format!("session-linux {pid} {start}"), ())
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn switching_folders_keeps_live_owners_through_a_status_gap() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("truekeys-sessions-{}", std::process::id()));
        let mut owners = Vec::new();
        for i in [1, 2] {
            let dir = root.join(i.to_string());
            fs::create_dir_all(&dir).unwrap();
            let id = (i << 32) | u64::from(std::process::id());
            let (owner, keep) = own_session(id);
            owners.push(keep);
            let status = dir.join(STATUS_FILE);
            fs::write(&status, format!("{LIVE_KEY} {id:016x}\n{owner}\n")).unwrap();
            age(&status);
            assert!(running(&dir));
            fs::remove_file(status).unwrap();
        }
        for i in [1, 2, 1] {
            let dir = root.join(i.to_string());
            assert!(running(&dir));
            assert!(last_presence(&dir).waiting());
            assert_eq!(
                last_presence(&dir).live(),
                Some((i << 32) | u64::from(std::process::id()))
            );
            assert_eq!(
                last_presence(&root.join((3 - i).to_string())),
                Presence::Closed
            );
        }
        #[cfg(windows)]
        {
            owners.remove(0);
            assert!(!running(&root.join("1")));
            assert!(running(&root.join("2")));
            owners.clear();
            assert!(!running(&root.join("2")));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn loading_survives_stale_status_until_process_exit() {
        use std::{fs, time::Instant};
        const CHILD: &str = "TRUEKEYS_TEST_LOADING_DIR";
        if let Some(path) = std::env::var_os(CHILD) {
            let dir = Path::new(&path);
            let id = std::process::id() as u64;
            let (session, _keep) = own_session(id);
            let status = dir.join(STATUS_FILE);
            fs::write(
                &status,
                format!("loads 1\n{LIVE_KEY} {id:016x}\n{session}\n"),
            )
            .unwrap();
            age(&status);
            fs::write(dir.join("ready"), "").unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            while !dir.join("stop").exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            return;
        }
        let dir = std::env::temp_dir().join(format!("truekeys-loading-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "app::game::tests::loading_survives_stale_status_until_process_exit",
            ])
            .env(CHILD, &dir)
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !dir.join("ready").exists() {
            assert!(child.try_wait().unwrap().is_none() && Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        let live = Some(child.id() as u64);
        let status = dir.join(STATUS_FILE);
        let loading = Presence::Running {
            live,
            waiting: true,
        };
        let mut monitor = Monitor::default();
        assert_eq!(monitor.poll(&dir), loading);
        let original = fs::read(&status).unwrap();
        fs::remove_file(&status).unwrap();
        assert_eq!(monitor.poll(&dir), loading);
        fs::write(&status, "loads ").unwrap();
        assert_eq!(monitor.poll(&dir), loading);
        let owner_only = std::str::from_utf8(&original)
            .unwrap()
            .lines()
            .last()
            .unwrap();
        fs::write(&status, owner_only).unwrap();
        assert_eq!(monitor.poll(&dir), loading);
        let other = dir.join("other");
        fs::create_dir(&other).unwrap();
        assert_eq!(monitor.poll(&other), Presence::Closed);
        fs::write(&status, original).unwrap();
        let file = fs::File::options().write(true).open(&status).unwrap();
        file.set_modified(SystemTime::now()).unwrap();
        drop(file);
        assert_eq!(
            monitor.poll(&dir),
            Presence::Running {
                live,
                waiting: false
            }
        );
        age(&status);
        assert_eq!(monitor.poll(&dir), loading);
        fs::write(dir.join("stop"), "").unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(presence(&dir), Presence::Closed);
        fs::remove_file(status).unwrap();
        assert_eq!(monitor.poll(&dir), Presence::Closed);
        fs::remove_dir_all(dir).unwrap();
    }
}
