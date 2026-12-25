//! Saving truekeys.ini safely. truekeys reads the file again within a second while the game runs,
//! except its [native] lines, which are set up when the game starts (changing them mid-game can
//! crash it). So while the game runs a save writes the new file with the old [native] section and
//! holds the new one back until the game has closed. Every write is preceded by a backup and is
//! atomic; after a live write the app waits for truekeys to say how it read the file, and puts the
//! old one back if truekeys reports problem lines (when that option is on).

use crate::i18n::tr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::files::{atomic_write, read_text};
use super::game::{self, Verdict};
use super::backups;
use crate::editor::swap;

/// What to write and how.
#[derive(Clone)]
pub struct Request {
    pub folder: PathBuf,
    pub text: String,
    /// What the change is ("Bindings", a profile's name, "Backup"): in backups' names and notes.
    pub label: String,
    pub running: bool,
    pub rollback: bool,
    pub backups_dir: PathBuf,
    pub backups_keep: usize,
}

/// What happened.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub label: String,
    /// False when the file already said this.
    pub changed: bool,
    /// The full new text, when its [native] part waits for the game to close.
    pub staged: Option<String>,
    /// [native] key = action pairs added / removed by the waiting part.
    pub native_added: Vec<String>,
    pub native_removed: Vec<String>,
    pub verdict: Option<Verdict>,
    pub rolled_back: bool,
    pub error: Option<String>,
}

impl Outcome {
    /// One sentence for the user, and whether it is good news.
    pub fn describe(&self) -> (String, bool) {
        let n = &self.label;
        if let Some(e) = &self.error {
            return (format!("{n}: {e}"), false);
        }
        if !self.changed && self.staged.is_none() {
            return (tr_format!("{n}: already in place.", n = n), true);
        }
        if self.rolled_back {
            let first = match &self.verdict {
                Some(Verdict::Problems(notes)) => notes.first().map(|s| format!(" ({s})")).unwrap_or_default(),
                _ => String::new(),
            };
            return (tr_format!("{n}: truekeys found problems in the new file, so the old one was put back{first}.", n = n, first = first), false);
        }
        let waiting = self.native_added.len() + self.native_removed.len();
        let mut t = match (&self.staged, self.verdict.is_some()) {
            (Some(_), _) => tr_format!("{n}: saved. {waiting} native key change{} wait{} until the game closes.", plural(waiting), if waiting == 1 { "s" } else { "" }, n = n, waiting = waiting),
            (None, true) => tr_format!("{n}: saved and live in the game.", n = n),
            (None, false) => tr_format!("{n}: saved.", n = n),
        };
        match &self.verdict {
            Some(Verdict::Clean) => t.push_str(tr(" truekeys read it with no problems.")),
            Some(Verdict::Problems(notes)) => {
                t.push_str(&tr_format!(" truekeys reported {} problem line{}.", notes.len(), plural(notes.len())));
                return (t, false);
            }
            Some(Verdict::NoAnswer) => t.push_str(tr(" truekeys didn't confirm it yet.")),
            None => {}
        }
        (t, true)
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Writes `req.text` to the game folder's truekeys.ini (see the module notes). Blocks while
/// waiting for truekeys' answer (up to 8 s): run it off the window's thread.
pub fn apply(req: &Request) -> Outcome {
    let mut out = Outcome { label: req.label.clone(), ..Default::default() };
    let ini = req.folder.join(crate::core::INI);
    let current = read_text(&ini);
    let plan = swap::plan_swap(current.as_deref(), &req.text, req.running);
    out.staged = plan.staged.clone();
    (out.native_added, out.native_removed) = plan.diff.clone();
    out.changed = current.as_deref() != Some(plan.write.as_str());
    if !out.changed {
        return out;
    }
    if current.is_some() {
        if let Err(e) = backups::create(&ini, &req.backups_dir, &format!("before-{}", req.label)) {
            out.error = Some(tr_format!("couldn't back up truekeys.ini first ({e}); nothing was written", e = e));
            return out;
        }
        backups::prune(&req.backups_dir, req.backups_keep);
    }
    let loads_before = game::read(&req.folder).map_or(0, |(s, _)| s.loads);
    if let Err(e) = atomic_write(&ini, plan.write.as_bytes()) {
        out.error = Some(if e.kind() == std::io::ErrorKind::PermissionDenied {
            tr("Windows wouldn't let the app write truekeys.ini (a game in Program Files may need the app run as administrator)").into()
        } else {
            tr_format!("couldn't write truekeys.ini ({e})", e = e)
        });
        return out;
    }
    if req.running {
        let verdict = game::wait_for_reload(&req.folder, loads_before, Duration::from_secs(8));
        if matches!(verdict, Verdict::Problems(_)) && req.rollback {
            if let Some(old) = &current {
                // The live write kept [native] as it was, so putting the old text back is safe too.
                out.rolled_back = atomic_write(&ini, old.as_bytes()).is_ok();
                if out.rolled_back {
                    out.staged = None;
                }
            }
        }
        out.verdict = Some(verdict);
    }
    out
}

/// The [native] changes waiting for the game to close: kept in the app's data folder.
pub fn pending_path(data_dir: &Path) -> PathBuf {
    data_dir.join("pending.ini")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str) -> (PathBuf, Request) {
        let d = std::env::temp_dir().join(format!("truekeys-test-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("game")).unwrap();
        let req = Request {
            folder: d.join("game"),
            text: String::new(),
            label: "Bindings".into(),
            running: false,
            rollback: true,
            backups_dir: d.join("backups"),
            backups_keep: 10,
        };
        (d, req)
    }

    const OLD: &str = "[native]\nSpace = JUMP\n\n[foot]\nW = MOVE_UD*-1\n";
    const NEW: &str = "[native]\nLShift = JUMP\n\n[foot]\nW = MOVE_UD*-1\nS = MOVE_UD\n";

    #[test]
    fn closed_game_gets_the_whole_file_after_a_backup() {
        let (d, mut req) = setup("closed");
        std::fs::write(req.folder.join("truekeys.ini"), OLD).unwrap();
        req.text = NEW.into();
        let out = apply(&req);
        assert!(out.error.is_none() && out.changed && out.staged.is_none());
        assert_eq!(std::fs::read_to_string(req.folder.join("truekeys.ini")).unwrap(), NEW);
        assert_eq!(backups::list(&req.backups_dir).len(), 1);
        assert!(out.describe().1);
        // The same text again: nothing written, no new backup.
        let again = apply(&req);
        assert!(!again.changed);
        assert_eq!(backups::list(&req.backups_dir).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn running_game_keeps_native_and_stages_it() {
        let (d, mut req) = setup("running");
        std::fs::write(req.folder.join("truekeys.ini"), OLD).unwrap();
        req.text = NEW.into();
        req.running = true;
        // A truekeys that reads the file and reports 0 problems, as the runtime would.
        let folder = req.folder.clone();
        let fake = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            std::fs::write(folder.join(game::STATUS_FILE), "loads 2\nproblems 0\n").unwrap();
        });
        std::fs::write(req.folder.join(game::STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
        let out = apply(&req);
        fake.join().unwrap();
        let written = std::fs::read_to_string(req.folder.join("truekeys.ini")).unwrap();
        assert!(written.contains("Space = JUMP") && written.contains("S = MOVE_UD"), "{written}");
        assert_eq!(out.staged.as_deref(), Some(NEW));
        assert_eq!(out.verdict, Some(Verdict::Clean));
        assert!(out.describe().0.contains("wait"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn problems_put_the_old_file_back() {
        let (d, mut req) = setup("rollback");
        std::fs::write(req.folder.join("truekeys.ini"), OLD).unwrap();
        req.text = "[native]\nSpace = JUMP\n\n[foot]\nNope = MOVE_UD\n".into();
        req.running = true;
        let folder = req.folder.clone();
        std::fs::write(req.folder.join(game::STATUS_FILE), "loads 4\nproblems 0\n").unwrap();
        let fake = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            std::fs::write(folder.join(game::STATUS_FILE), "loads 5\nproblems 1\nnote line 5: unknown key Nope\n").unwrap();
        });
        let out = apply(&req);
        fake.join().unwrap();
        assert!(out.rolled_back);
        assert_eq!(std::fs::read_to_string(req.folder.join("truekeys.ini")).unwrap(), OLD);
        let (text, ok) = out.describe();
        assert!(!ok && text.contains("put back") && text.contains("Nope"), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
