//! Exercise the same background saves and status polling as the editor, in two fake game folders.
use super::*;
use std::{fs, path::Path};

const A: &str = "[native]\nSpace = JUMP\n[foot]\nW = MOVE_UD*-1\n";
const A_NEXT: &str = "[native]\nF = JUMP\n[foot]\nW = MOVE_UD*-1\n";
const B: &str = "[native]\nQ = COVER\n[foot]\nZ = MOVE_UD*-1\n";
const B_NEXT: &str = "[native]\nG = COVER\n[foot]\nZ = MOVE_UD*-1\n";

fn open(dir: &Path) -> Shared {
    Shared {
        data_dir: dir.into(), settings: data::Settings::load(dir), profiles: Profiles::load(dir),
        running: false, last_poll: None, toasts: vec![], hotkeys: None, job: None, last_outcome: None,
        ini_generation: 0, was_running: None, ctx: egui::Context::default(), show_install: false,
    }
}

fn fixture(name: &str) -> (PathBuf, PathBuf, PathBuf, Shared) {
    let root = std::env::temp_dir().join(format!("truekeys-queue-{name}-{}", std::process::id()));
    let (a, b, data) = (root.join("game-A"), root.join("game-B"), root.join("data"));
    fs::create_dir(&root).unwrap();
    for (dir, text) in [(&a, A), (&b, B)] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join(crate::core::INI), text).unwrap();
    }
    fs::write(a.join(game::STATUS_FILE), "loads 0\n").unwrap();
    let mut s = open(&data);
    select(&mut s, &a);
    assert!(s.running);
    (root, a, b, s)
}

fn select(s: &mut Shared, folder: &Path) {
    s.settings.game_folder = folder.display().to_string();
    s.save_settings();
    s.tick(&s.ctx.clone());
    finish(s);
}

fn finish(s: &mut Shared) {
    let start = Instant::now();
    while s.busy() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
        s.finish_job();
    }
}

fn queue(s: &mut Shared, text: &str) {
    s.apply(text.into(), "Bindings", None);
    finish(s);
    assert_eq!(s.pending().as_deref(), Some(text));
}

fn read(dir: &Path) -> String {
    fs::read_to_string(dir.join(crate::core::INI)).unwrap()
}

#[test]
fn changing_folders_never_sends_a_live_game_to_the_other_folder() {
    for exits_in_b in [true, false] {
        let (root, a, b, mut s) = fixture(if exits_in_b { "closed" } else { "running" });
        queue(&mut s, A_NEXT);
        s.last_poll = None;
        select(&mut s, &b);
        assert_eq!(read(&b), B);
        assert!(!s.running && s.pending().is_none());
        if exits_in_b { fs::remove_file(a.join(game::STATUS_FILE)).unwrap(); }
        select(&mut s, &a); // even inside the two-second polling interval
        if !exits_in_b {
            assert!(s.running && s.pending().is_some());
            assert_eq!(read(&a), A);
            fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
            s.last_poll = None;
            select(&mut s, &a);
        }
        assert_eq!(read(&a), A_NEXT);
        assert_eq!(read(&b), B);
        assert!(s.pending().is_none());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn both_games_can_wait_and_reopen_independently() {
    let (root, a, b, mut s) = fixture("two");
    fs::write(b.join(game::STATUS_FILE), "loads 0\n").unwrap();
    queue(&mut s, A_NEXT);
    select(&mut s, &b);
    assert!(s.running);
    queue(&mut s, B_NEXT);
    select(&mut s, &a);
    assert_eq!(s.pending().as_deref(), Some(A_NEXT));
    let mut s = open(&s.data_dir);
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    s.tick(&s.ctx.clone());
    finish(&mut s);
    assert_eq!((read(&a), read(&b)), (A_NEXT.into(), B.into()));
    select(&mut s, &b);
    assert!(s.running);
    assert_eq!(s.pending().as_deref(), Some(B_NEXT));
    fs::remove_file(b.join(game::STATUS_FILE)).unwrap();
    let mut s = open(&s.data_dir);
    s.tick(&s.ctx.clone());
    finish(&mut s);
    assert_eq!(read(&b), B_NEXT);
    assert!(s.pending().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_save_finishing_after_a_folder_change_keeps_its_destination() {
    let (root, a, b, mut s) = fixture("late");
    s.apply(A_NEXT.into(), "A's edit", None);
    s.settings.game_folder = b.display().to_string();
    finish(&mut s);
    assert!(s.pending().is_none());
    s.apply(B.into(), "already in place in B", None);
    finish(&mut s);
    select(&mut s, &a);
    assert_eq!(s.pending().as_deref(), Some(A_NEXT));
    assert_eq!((read(&a), read(&b)), (A.into(), B.into()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_queue_write_is_not_a_success_and_can_be_retried() {
    let (root, a, _, mut s) = fixture("blocked");
    s.data_dir = root.join("blocked");
    fs::write(&s.data_dir, "occupied").unwrap();
    s.apply(A_NEXT.into(), "Bindings", None);
    finish(&mut s);
    assert!(s.last_outcome.as_ref().unwrap().error.is_some());
    assert!(!s.last_outcome.as_ref().unwrap().describe().1);
    assert_eq!(read(&a), A);
    assert_eq!(fs::read_to_string(&s.data_dir).unwrap(), "occupied");
    fs::remove_file(&s.data_dir).unwrap();
    fs::create_dir(&s.data_dir).unwrap();
    queue(&mut s, A_NEXT);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn external_changes_and_deleted_files_survive_reopen_before_flush() {
    for removed in [false, true] {
        let (root, a, _, mut s) = fixture(if removed { "removed" } else { "outside" });
        queue(&mut s, A_NEXT);
        let path = a.join(crate::core::INI);
        fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
        if removed { fs::remove_file(&path).unwrap(); } else { fs::write(&path, "outside").unwrap(); }
        let mut s = open(&s.data_dir);
        s.tick(&s.ctx.clone());
        finish(&mut s);
        assert_eq!(fs::read_to_string(&path).ok().as_deref(), (!removed).then_some("outside"));
        assert_eq!(s.pending().as_deref(), Some(A_NEXT));
        assert!(s.toasts.iter().any(|t| !t.ok));
        fs::write(&path, A).unwrap();
        let mut s = open(&s.data_dir);
        s.tick(&s.ctx.clone());
        finish(&mut s);
        assert_eq!(read(&a), A_NEXT);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn failed_flush_keeps_the_native_edit_for_the_next_start() {
    let (root, a, _, mut s) = fixture("retry");
    queue(&mut s, A_NEXT);
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    fs::write(s.backups_dir(), "not a directory").unwrap();
    s.last_poll = None;
    s.tick(&s.ctx.clone());
    finish(&mut s);
    assert!(s.last_outcome.as_ref().unwrap().error.is_some());
    assert_eq!(read(&a), A);
    assert_eq!(s.pending().as_deref(), Some(A_NEXT));
    fs::remove_file(s.backups_dir()).unwrap();
    let mut s = open(&s.data_dir);
    s.tick(&s.ctx.clone());
    finish(&mut s);
    assert_eq!(read(&a), A_NEXT);
    assert!(s.pending().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_waiting_file_without_an_owner_cannot_be_assigned_even_if_the_files_match() {
    for (name, before) in [("legacy", B), ("native", "[native]\nH = JUMP\n[foot]\nW = MOVE_UD*-1\n"), ("same", A)] {
        let (root, a, b, mut s) = fixture(name);
        let legacy = s.data_dir.join("pending.ini");
        fs::write(&legacy, A_NEXT).unwrap();
        fs::write(b.join(crate::core::INI), before).unwrap();
        // An older build remembered B while the waiting edit came from A.
        s.settings.pending_label = "Older editor".into();
        s.settings.game_folder = b.display().to_string();
        s.save_settings();
        let mut s = open(&s.data_dir);
        s.tick(&s.ctx.clone());
        finish(&mut s);
        assert_eq!(read(&b), before);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), A_NEXT);
        assert!(s.pending().is_none());
        select(&mut s, &a);
        queue(&mut s, "[native]\nH = JUMP\n[foot]\nW = MOVE_UD*-1\n");
        assert_eq!(fs::read_to_string(&legacy).unwrap(), A_NEXT);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn external_edit_before_worker_completion_is_not_the_base_of_the_queued_file() {
    let (root, a, _, mut s) = fixture("race");
    let path = a.join(crate::core::INI);
    let desired = A_NEXT.replace("W = MOVE_UD*-1", "S = MOVE_UD");
    s.apply(desired.clone(), "Bindings", None);
    let start = Instant::now();
    while read(&a) == A {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    fs::write(&path, "# edited while waiting for reload").unwrap();
    fs::write(a.join(game::STATUS_FILE), "loads 1\nproblems 0\n").unwrap();
    finish(&mut s);
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    s.last_poll = None;
    s.tick(&s.ctx.clone());
    finish(&mut s);
    assert_eq!(read(&a), "# edited while waiting for reload");
    assert_eq!(s.pending(), Some(desired));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rollback_never_undoes_a_newer_file_or_replaces_the_waiting_draft() {
    let (root, a, _, mut s) = fixture("rollback");
    queue(&mut s, A_NEXT);
    s.settings.auto_rollback = true;
    s.apply(B_NEXT.into(), "Bindings", None);
    let start = Instant::now();
    while read(&a) == A {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    let newer = A.replace("Space", "F7");
    fs::write(a.join(crate::core::INI), &newer).unwrap();
    fs::write(a.join(game::STATUS_FILE), "loads 1\nproblems 1\nnote invalid key\n").unwrap();
    finish(&mut s);
    let out = s.last_outcome.as_ref().unwrap();
    assert_eq!(read(&a), newer);
    assert_eq!(s.pending().as_deref(), Some(A_NEXT));
    assert!(out.error.is_some() && !out.rolled_back && out.written.is_none() && !out.describe().1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_only_close_transition_can_happen_before_the_first_save_finishes() {
    let (root, a, _, mut s) = fixture("late-close");
    let target = A_NEXT.replace("W = MOVE_UD*-1", "S = MOVE_UD");
    s.apply(target.clone(), "Bindings", None);
    let start = Instant::now();
    while read(&a) == A {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    let status = a.join(game::STATUS_FILE);
    fs::remove_file(&status).unwrap();
    s.last_poll = None;
    s.tick(&s.ctx.clone());
    assert!(!s.running && s.busy());
    // An acknowledgement from just before exit. It finishes the worker without
    // making the game look live again.
    fs::write(&status, "loads 1\nproblems 0\n").unwrap();
    fs::OpenOptions::new().write(true).open(&status).unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60)).unwrap();
    while s.busy() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
        s.tick(&s.ctx.clone());
    }
    assert_eq!(read(&a), target);
    assert!(s.pending().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn an_external_edit_during_a_sharing_violation_is_not_overwritten_on_retry() {
    use std::os::windows::fs::OpenOptionsExt;
    let (root, a, _, mut s) = fixture("sharing");
    queue(&mut s, A_NEXT);
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    let ini = a.join(crate::core::INI);
    let lock = fs::OpenOptions::new().read(true).write(true).share_mode(3).open(&ini).unwrap();
    s.last_poll = None;
    s.tick(&s.ctx.clone());
    let temp = a.join(format!(".truekeys.ini.tmp-{}", std::process::id()));
    let start = Instant::now();
    while !temp.exists() {
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(5));
    }
    fs::write(&ini, "# changed during rename retry").unwrap();
    drop(lock);
    finish(&mut s);
    assert_eq!(read(&a), "# changed during rename retry");
    assert_eq!(s.pending().as_deref(), Some(A_NEXT));
    assert!(!temp.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_headers_leave_room_for_a_full_ini_but_not_an_oversized_live_merge() {
    let (root, a, _, mut s) = fixture("limit");
    let mut full = A.to_owned() + "#";
    full.push_str(&"x".repeat((4 << 20) - full.len()));
    fs::write(a.join(crate::core::INI), &full).unwrap();
    let target = full.replace("Space", "Enter");
    s.apply(target.clone(), "first", None);
    finish(&mut s);
    assert!(s.pending().is_some_and(|t| t == target));
    // Swapping the old five-byte name back into this valid draft would
    // produce a live file four bytes too large for the editor to read.
    let short_key = full.replace("Space", "F") + "xxxx";
    s.apply(short_key, "second", None);
    finish(&mut s);
    assert!(s.last_outcome.as_ref().unwrap().error.is_some());
    assert!(s.pending().is_some_and(|t| t == target));
    assert!(read(&a) == full);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn neither_an_empty_edit_nor_a_valid_save_can_replace_a_damaged_record() {
    let (root, a, _, mut s) = fixture("damaged");
    queue(&mut s, A_NEXT);
    let path = s.data_dir.join("pending.ini");
    let record = fs::read_to_string(&path).unwrap();
    for replacement in ["", "[native]\nH = JUMP\n"] {
        let torn = record.strip_suffix(A_NEXT).unwrap();
        fs::write(&path, torn).unwrap();
        s.apply(replacement.into(), "Bindings", None);
        finish(&mut s);
        assert!(s.last_outcome.as_ref().unwrap().error.is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), torn);
        assert_eq!(read(&a), A);
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_later_window_can_replace_the_queue_while_an_earlier_flush_waits() {
    use std::os::windows::fs::OpenOptionsExt;
    let (root, a, _, mut s) = fixture("new-queue");
    queue(&mut s, A_NEXT);
    let mut other = open(&s.data_dir);
    select(&mut other, &a);
    let ini = a.join(crate::core::INI);
    let lock = fs::OpenOptions::new().read(true).share_mode(3).open(&ini).unwrap();
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    s.last_poll = None;
    s.tick(&s.ctx.clone());
    let temp = a.join(format!(".truekeys.ini.tmp-{}", std::process::id()));
    let start = Instant::now();
    while !temp.exists() {
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(5));
    }
    let replacement = A_NEXT.replace("F =", "H =");
    queue(&mut other, &replacement);
    drop(lock);
    finish(&mut s);
    assert_eq!(read(&a), A);
    assert_eq!(s.pending(), Some(replacement.clone()));
    assert!(!temp.exists());
    let mut reopened = open(&s.data_dir);
    select(&mut reopened, &a);
    assert_eq!(read(&a), replacement);
    assert!(reopened.pending().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn finishing_a_waiting_edit_does_not_revert_another_windows_settings() {
    let (root, a, b, mut first) = fixture("settings");
    first.settings.active_profile = "first".into();
    first.save_settings();
    let mut second = open(&first.data_dir);
    second.settings.active_profile.clear();
    second.settings.dvorak_diagram = true;
    select(&mut second, &b);
    let settings = first.data_dir.join("settings.ini");
    let before = fs::read(&settings).unwrap();
    first.apply(A_NEXT.into(), "My preset", Some("first".into()));
    finish(&mut first);
    assert_eq!(first.pending().as_deref(), Some(A_NEXT));
    assert_eq!(fs::read(&settings).unwrap(), before);
    fs::remove_file(a.join(game::STATUS_FILE)).unwrap();
    first.last_poll = None;
    first.tick(&first.ctx.clone());
    finish(&mut first);
    assert_eq!(read(&a), A_NEXT);
    assert!(first.pending().is_none());
    assert_eq!(fs::read(settings).unwrap(), before);
    fs::remove_dir_all(root).unwrap();
}
