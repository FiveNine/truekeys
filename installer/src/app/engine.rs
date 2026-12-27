//! Saving truekeys.ini safely. truekeys reads the file again within a second while the game runs,
//! except its [native] lines, which are set up when the game starts (changing them mid-game can
//! crash it). So while the game runs a save writes the new file with the old [native] section and
//! holds the new one back until the game has closed. Every write is preceded by a backup and is
//! atomic; after a live write the app waits for truekeys to say how it read the file, and puts the
//! old one back if truekeys reports problem lines (when that option is on).

use crate::i18n::tr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::files::{atomic_write, read_checked};
use super::game::{self, Verdict};
use super::backups;
use crate::editor::swap;

/// What to write and how.
#[derive(Clone)]
pub struct Request {
    pub folder: PathBuf,
    pub text: String,
    /// A bindings preset, as opposed to a literal file restore or a direct edit.
    pub preset: bool,
    /// What the change is ("Bindings", a profile's name, "Backup"): in backups' names and notes.
    pub label: String,
    pub running: bool,
    /// Only for automatically applying waiting bindings after the game closes.
    pub expected: Option<String>,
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
    /// The live file this save left behind. It may differ from the requested text while [native] waits.
    pub written: Option<(PathBuf, String)>,
    /// The full new text, when its [native] part waits for the game to close.
    pub staged: Option<String>,
    /// [native] key = action pairs added / removed by the waiting part.
    pub native_added: Vec<String>,
    pub native_removed: Vec<String>,
    pub verdict: Option<Verdict>,
    pub rolled_back: bool,
    pub error: Option<String>,
    /// The game and queue were saved, but the personal preset could not follow.
    pub preset_warning: Option<String>,
}

pub fn binding_wait(label: &str) -> String {
    tr_format!("All changes from \"{}\" will apply together when the game closes to avoid a key conflict.", label)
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
        if let (Some((_, live)), Some(target)) = (&self.written, &self.staged) {
            if !self.changed && swap::wait_together(live, target, &self.native_added, &self.native_removed) {
                return (binding_wait(n), true);
            }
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
pub fn apply_if(req: &Request, check_waiting: impl Fn() -> std::io::Result<()>) -> Outcome {
    let mut out = Outcome { label: req.label.clone(), ..Default::default() };
    let ini = req.folder.join(crate::core::INI);
    // A failed read must never bypass backup or cause the preset to supply the
    // host or live [native] bindings. Only a closed game can start a fresh file.
    let current = match read_checked(&ini) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !req.running => None,
        Err(e) => {
            out.error = Some(tr_format!("couldn't read truekeys.ini first ({e}); nothing was written", e = e));
            return out;
        }
    };
    let conflict = || tr("The game restarted or truekeys.ini changed. The waiting bindings have been kept for review.").to_string();
    if let Some(expected) = &req.expected {
        let matches = current.as_deref().is_some_and(|text| text == req.text || crate::hash::bytes(text.as_bytes()).is_ok_and(|s| s == *expected));
        if !matches || req.running || game::running(&req.folder) {
            out.error = Some(conflict());
            return out;
        }
    }
    // The host belongs to this installation. Do this before planning so both
    // the live file and any deferred [native] changes keep the same host.
    let mut target = req.text.as_str();
    let adjusted;
    if req.preset {
        let on = current.as_deref().is_some_and(crate::vodka::ini_on);
        if crate::vodka::ini_on(target) != on {
            adjusted = crate::vodka::set_ini(target, on);
            target = &adjusted;
        }
    }
    let plan = swap::plan_swap(current.as_deref(), target, req.running);
    // The old native block can be larger than the new one. Never install
    // a temporary live file that the editor cannot read back or back up.
    if plan.write.len() > super::files::MAX_BYTES || target.len() > super::files::MAX_BYTES {
        out.error = Some("file exceeds 4 MiB".into());
        return out;
    }
    if plan.staged.as_ref().is_some_and(|text| text.trim().is_empty()) {
        out.error = Some(tr("The waiting bindings are damaged or belong to another folder.").into());
        return out;
    }
    out.staged = plan.staged.clone();
    (out.native_added, out.native_removed) = plan.diff.clone();
    out.changed = current.as_deref() != Some(plan.write.as_str());
    if !out.changed {
        // Staging or cancelling a native-only edit changes the editor's saved
        // document even when the live file itself stays exactly the same.
        out.written = Some((ini, plan.write));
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
    let written = if req.expected.is_some() {
        super::files::atomic_write_if(&ini, plan.write.as_bytes(), || {
            check_waiting()?;
            if game::running(&req.folder) || read_checked(&ini).ok() != current {
                return Err(std::io::Error::other(conflict()));
            }
            Ok(())
        })
    } else {
        atomic_write(&ini, plan.write.as_bytes())
    };
    if let Err(e) = written {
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
                // The acknowledgement can arrive after a later save in the game
                // or another editor. Recheck our exact live file on every retry.
                let rollback = super::files::atomic_write_if(&ini, old.as_bytes(), || {
                    if read_checked(&ini)? != plan.write {
                        return Err(std::io::Error::other(tr("truekeys.ini changed while waiting for the game. Review the new file before saving again.")));
                    }
                    Ok(())
                });
                out.staged = None;
                match rollback {
                    Ok(()) => out.rolled_back = true,
                    Err(e) => out.error = Some(tr_format!("Couldn't restore the previous bindings ({e}).", e = e)),
                }
            }
        }
        out.verdict = Some(verdict);
    }
    if !out.rolled_back && out.error.is_none() {
        out.written = Some((ini, plan.write));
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

    fn apply(req: &Request) -> Outcome {
        apply_if(req, || Ok(()))
    }

    fn setup(name: &str) -> (PathBuf, Request) {
        let d = std::env::temp_dir().join(format!("truekeys-test-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("game")).unwrap();
        let req = Request {
            folder: d.join("game"),
            text: String::new(),
            preset: false,
            label: "Bindings".into(),
            running: false,
            expected: None,
            rollback: true,
            backups_dir: d.join("backups"),
            backups_keep: 10,
        };
        (d, req)
    }

    const OLD: &str = "[native]\nSpace = JUMP\n\n[foot]\nW = MOVE_UD*-1\n";
    const NEW: &str = "[native]\nLShift = JUMP\n\n[foot]\nW = MOVE_UD*-1\nS = MOVE_UD\n";

    #[test]
    fn switching_presets_keeps_the_installed_host_but_restore_is_literal() {
        let (d, mut req) = setup("host");
        let path = req.folder.join("truekeys.ini");
        let (_, default) = crate::ui::builtin_preset("builtin:default").unwrap();
        assert!(!crate::vodka::ini_on(&default));
        let original = format!("[options]\nvodka = on\n{OLD}");
        std::fs::write(&path, &original).unwrap();
        req.preset = true;
        req.text = default.clone();
        let out = apply(&req);
        assert!(out.changed && out.error.is_none());
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(crate::vodka::ini_on(&written));
        assert_eq!(written, crate::vodka::set_ini(&default, true));
        assert!(!apply(&req).changed);
        // Imports made on a different host cannot enable VODKA either.
        std::fs::write(&path, OLD).unwrap();
        req.text = original.clone();
        assert!(apply(&req).error.is_none());
        assert!(!crate::vodka::ini_on(&std::fs::read_to_string(&path).unwrap()));
        req.preset = false;
        assert!(apply(&req).error.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn preset_never_overwrites_an_unreadable_current_ini() {
        let (d, mut req) = setup("too-large");
        let path = req.folder.join("truekeys.ini");
        req.text = NEW.into();
        req.preset = true;
        let original = format!("[options]\nvodka = on\n{OLD}# {}", "x".repeat(4 << 20));
        std::fs::write(&path, &original).unwrap();
        let out = apply(&req);
        let intact = std::fs::read_to_string(&path).unwrap() == original;
        assert!(intact && out.error.is_some() && !out.changed && out.staged.is_none(), "intact={intact}, {out:?}");
        assert!(backups::list(&req.backups_dir).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn undecodable_files_are_preview_only_and_never_overwritten() {
        let (d, mut req) = setup("invalid-encoding");
        let path = req.folder.join("truekeys.ini");
        req.text = NEW.into();
        for bytes in [b"[options]\nvodka = on\n# \xff\n".as_slice(), b"[\0f\0o\0o\0t\0]\0"] {
            std::fs::write(&path, bytes).unwrap();
            assert!(crate::app::files::read_text(&path).is_some());
            for preset in [true, false] {
                req.preset = preset;
                let out = apply(&req);
                assert!(out.error.is_some() && !out.changed && out.staged.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), bytes);
                assert!(backups::list(&req.backups_dir).is_empty());
            }
        }
        let valid = format!("\u{feff}# 预设 – edição\r\n{OLD}");
        std::fs::write(&path, &valid).unwrap();
        assert_eq!(read_checked(&path).unwrap(), valid);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn missing_live_ini_cannot_be_used_to_plan_a_native_swap() {
        let (d, mut req) = setup("missing");
        let path = req.folder.join("truekeys.ini");
        req.text = NEW.into();
        req.preset = true;
        req.running = true;
        let out = apply(&req);
        assert!(out.error.is_some() && !path.exists() && out.staged.is_none());
        req.running = false;
        assert!(apply(&req).error.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), NEW);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn preset_keeps_host_across_two_switches_and_reopening() {
        let (d, mut req) = setup("two-presets");
        let path = req.folder.join("truekeys.ini");
        let (_, default) = crate::ui::builtin_preset("builtin:default").unwrap();
        for host in [true, false] {
            let original = crate::vodka::set_ini(OLD, host);
            std::fs::write(&path, &original).unwrap();
            req.preset = true;
            for text in [&default[..], NEW] {
                req.text = crate::vodka::set_ini(text, !host);
                let out = apply(&req);
                assert!(out.error.is_none() && out.changed && out.staged.is_none());
                let saved = std::fs::read_to_string(&path).unwrap();
                assert_eq!(saved, crate::vodka::set_ini(text, host));
            }
            assert!(backups::list(&req.backups_dir).iter().any(|b| std::fs::read_to_string(&b.path).unwrap() == original));
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn saving_skips_an_occupied_temp_file() {
        let (d, mut req) = setup("occupied");
        let ini = req.folder.join("truekeys.ini");
        let occupied = req.folder.join(format!(".truekeys.ini.tmp-{}", std::process::id()));
        std::fs::write(&ini, OLD).unwrap();
        std::fs::write(&occupied, "other save").unwrap();
        req.text = NEW.into();
        let out = apply(&req);
        assert!(out.error.is_none() && out.changed);
        assert_eq!(read_checked(&ini).unwrap(), NEW);
        assert_eq!(read_checked(&backups::list(&req.backups_dir)[0].path).unwrap(), OLD);
        assert_eq!(read_checked(&occupied).unwrap(), "other save");
        assert_eq!(req.folder.read_dir().unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(windows)]
    #[test]
    fn saving_to_a_locked_file_only_cleans_up_our_own_temp_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let (d, mut req) = setup("locked");
        let ini = req.folder.join("truekeys.ini");
        let occupied = req.folder.join(format!(".truekeys.ini.tmp-{}", std::process::id()));
        std::fs::write(&ini, OLD).unwrap();
        std::fs::write(&occupied, "other save").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&ini).unwrap();
        req.text = NEW.into();
        assert!(apply(&req).error.is_some());
        drop(lock);
        assert_eq!(read_checked(&ini).unwrap(), OLD);
        assert_eq!(read_checked(&occupied).unwrap(), "other save");
        assert_eq!(req.folder.read_dir().unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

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
    fn an_old_preset_can_change_a_native_binding_without_editing_native_lines() {
        let (d, mut req) = setup("legacy-source");
        let path = req.folder.join("truekeys.ini");
        let old = "[options]\nkeybind = COVER:H\n[native]\nJ = JUMP\n";
        let next = old.replace("COVER:H", "COVER:K");
        std::fs::write(&path, old).unwrap();
        req.preset = true;
        req.text = next.clone();
        req.running = true;
        let out = apply(&req);
        assert!(out.error.is_none() && !out.changed);
        assert_eq!(out.staged.as_ref(), Some(&next));
        assert!(out.native_added.is_empty() && out.native_removed.is_empty());
        assert_eq!(out.describe(), (binding_wait("Bindings"), true));
        assert_eq!(read_checked(&path).unwrap(), old);
        assert!(backups::list(&req.backups_dir).is_empty());

        req.expected = Some(crate::hash::bytes(old.as_bytes()).unwrap());
        req.running = false;
        std::fs::write(&path, format!("{old}# external edit\n")).unwrap();
        assert!(apply(&req).error.is_some());
        assert_eq!(read_checked(&path).unwrap(), format!("{old}# external edit\n"));
        std::fs::write(&path, old).unwrap();
        let done = apply(&req);
        assert!(done.error.is_none() && done.changed && done.staged.is_none());
        assert_eq!(read_checked(&path).unwrap(), next);
        let backup = backups::list(&req.backups_dir);
        assert_eq!(backup.len(), 1);
        assert_eq!(read_checked(&backup[0].path).unwrap(), old);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_preset_cannot_swap_a_live_primary_key_and_its_combo_partner() {
        let (d, mut req) = setup("native-order");
        let path = req.folder.join("truekeys.ini");
        let old = "[native]\nCapsLock = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY\n";
        let next = "[native]\nF14 = SPECIAL_ABILITY\nCapsLock = SPECIAL_ABILITY\n";
        std::fs::write(&path, old).unwrap();
        req.preset = true;
        req.running = true;
        req.text = next.into();
        let out = apply(&req);
        assert!(out.error.is_none() && !out.changed);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert_eq!(out.staged.as_deref(), Some(next));
        req.running = false;
        let out = apply(&req);
        assert!(out.error.is_none() && out.changed && out.staged.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn staged_preset_wont_switch_the_host_on_exit() {
        let (d, mut req) = setup("preset-live");
        let old = format!("[options]\nvodka = on\n{OLD}");
        std::fs::write(req.folder.join("truekeys.ini"), &old).unwrap();
        req.preset = true;
        req.running = true;
        // Only native changes, so the live file is unchanged and needs no acknowledgement.
        req.text = old.replace("Space = JUMP", "LAlt = JUMP").replace("vodka = on", "vodka = off");
        let out = apply(&req);
        assert!(out.error.is_none() && !out.changed);
        assert_eq!(out.staged.unwrap(), old.replace("Space = JUMP", "LAlt = JUMP"));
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
