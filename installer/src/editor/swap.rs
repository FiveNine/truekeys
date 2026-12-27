//! Hot-swap planning. truekeys reads truekeys.ini again within a second while the game runs,
//! except the [native] lines: those are set up at start-up, and changing them mid-game can crash the
//! game (README / CONTRIBUTING). During play, the native keys and the menu shortcut that
//! follows the extra option stay together. If the walk keys would conflict with the old native
//! actions, the whole change waits until the game closes.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0).

use std::collections::{BTreeMap, BTreeSet};

use super::doc::{Doc, Info};
use super::keys::canon_key;
use super::model::Model;

/// Keep the order *within* an action. The first source wins, a later spare key
/// can complete a combo, and the game tracks the ordered list of axis halves.
/// Moving an unrelated action or repeating the same source has no effect.
fn native_pairs(text: &str) -> BTreeSet<(String, usize)> {
    let doc = Doc::parse(text);
    let mut pairs = BTreeSet::new();
    let mut seen = BTreeMap::<_, BTreeSet<_>>::new();
    for s in doc.sections().iter().filter(|s| s.name == "native") {
        for line in &doc.lines[s.start..s.end] {
            let Info::Bind(b) = &line.info else { continue };
            let key = canon_key(&b.key).unwrap_or_else(|| b.key.clone());
            for word in &b.words {
                let upper = word.to_ascii_uppercase();
                let a = upper.strip_prefix("INPUT_").unwrap_or(&upper);
                let bare = a.strip_suffix(['-', '+']).unwrap_or(a);
                let half = &a[bare.len()..];
                // Older files can mix a name and ID_<hex> for the same action.
                let name = if let Some(id) = bare.strip_prefix("ID_").and_then(|h| u16::from_str_radix(h, 16).ok()) {
                    super::actions::find(bare).map_or_else(|| format!("ID_{id:X}"), |a| a.name.clone())
                } else {
                    bare.to_owned()
                };
                let sources = seen.entry((name, !half.is_empty())).or_default();
                if sources.insert((key.clone(), half.to_owned())) {
                    pairs.insert((format!("{key}|{a}"), sources.len()));
                }
            }
        }
    }
    pairs
}

pub fn same_native(a: &str, b: &str) -> bool {
    native_pairs(a) == native_pairs(b)
}

/// Pairs added and removed, including pairs whose position changed.
pub fn native_diff(from: &str, to: &str) -> (Vec<String>, Vec<String>) {
    let (a, b) = (native_pairs(from), native_pairs(to));
    let added = b.difference(&a).map(|(pair, _)| pair.clone()).collect();
    let removed = a.difference(&b).map(|(pair, _)| pair.clone()).collect();
    (added, removed)
}

/// Copy the current native bindings into the proposed live document. Imported
/// presets may omit [native], repeat it, or end at an empty section header.
pub fn with_native_from(target: &str, current: &str) -> (String, bool) {
    let mut t = Doc::parse(target);
    let c = Doc::parse(current);
    let ts: Vec<_> = t.sections().into_iter().filter(|s| s.name == "native").collect();
    let cs: Vec<_> = c.sections().into_iter().filter(|s| s.name == "native").collect();
    if ts.is_empty() && cs.is_empty() {
        return (target.to_string(), false);
    }
    super::ops::keep_live_menu_shortcut(&mut t, &c);
    let mut take: Vec<String> = cs.iter().flat_map(|s| c.lines[s.start..s.end].iter().map(|l| l.raw.clone())).collect();
    if let Some(first) = ts.first() {
        // Keep headers (including any BOM), but none of the target's bindings.
        let remove: Vec<_> = ts.iter().flat_map(|s| s.start..s.end).collect();
        t.remove_lines(&remove);
        t.insert_lines(first.start, &take);
    } else {
        take.insert(0, "[native]".to_string());
        t.insert_lines(t.lines.len(), &take);
    }
    (t.text(), true)
}

/// A new walk key can still have its old native cover or radar action until
/// restart. Do not mix those layouts, including when switching back or editing
/// a waiting preset. Ignore unrelated native edits and existing overlaps.
pub fn movement_conflict(current: &str, target: &str, removed: &[String]) -> bool {
    use super::model::{action_of, state};
    let keys: Vec<_> = removed.iter().filter_map(|pair| {
        let (key, action) = pair.split_once('|')?;
        matches!(super::labels::control_of_word(action)?.id, "cover" | "radar").then_some(key)
    }).collect();
    if keys.is_empty() {
        return false;
    }
    let foot = state("foot").unwrap();
    let moves = |m: &Model, key: &str| foot.effective_bind(m, key).is_some_and(|b| {
        m.expand_words(&b.words).iter().any(|w| matches!(action_of(w).as_deref(),
            Some("MOVE_UD" | "MOVE_LR" | "MOVE_UP_ONLY" | "MOVE_DOWN_ONLY" | "MOVE_LEFT_ONLY" | "MOVE_RIGHT_ONLY")))
    });
    let (before, after) = (Model::build(&Doc::parse(current)), Model::build(&Doc::parse(target)));
    keys.into_iter().any(|key| moves(&after, key) && !moves(&before, key))
}

/// What to write.
#[derive(Clone, Debug, PartialEq)]
pub struct SwapPlan {
    /// The text to put in truekeys.ini now.
    pub write: String,
    /// The whole target, to write once the game has closed (None: nothing waits).
    pub staged: Option<String>,
    pub native_same: bool,
    /// [native] pairs (added, removed) by the target.
    pub diff: (Vec<String>, Vec<String>),
}

/// Decides what to write: `current` is truekeys.ini now (None: there is none yet).
pub fn plan_swap(current: Option<&str>, target: &str, game_running: bool) -> SwapPlan {
    let Some(current) = current else {
        return SwapPlan { write: target.to_string(), staged: None, native_same: true, diff: (Vec::new(), Vec::new()) };
    };
    let native_same = same_native(current, target);
    let diff = if native_same { (Vec::new(), Vec::new()) } else { native_diff(current, target) };
    if !game_running || native_same {
        return SwapPlan { write: target.to_string(), staged: None, native_same, diff };
    }
    let merged = if movement_conflict(current, target, &diff.1) {
        current.to_owned()
    } else {
        with_native_from(target, current).0
    };
    SwapPlan { write: merged, staged: Some(target.to_string()), native_same, diff }
}

/// Keys that carry something in the ini (native lines, every section, and the keys truekeys
/// watches itself through KEY_OPTIONS), canonical names. A global hotkey on one of these
/// also reaches the game.
pub fn bound_keys(text: &str) -> BTreeSet<String> {
    let m = Model::build(&Doc::parse(text));
    let mut keys: BTreeSet<String> = m.native.iter().map(|n| n.key.clone()).collect();
    for s in &m.sections {
        for b in s.binds.iter().filter(|b| !b.words.is_empty()) {
            keys.insert(b.key.clone());
        }
    }
    for (opt, _, _) in super::model::KEY_OPTIONS {
        if let Some(k) = m.option(opt).and_then(canon_key) {
            keys.insert(k);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUR: &str = "[options]\nx = 1\n[native]\nSpace = JUMP\nF = ENTER\n[foot]\nW = @LS_UP\n";

    #[test]
    fn native_source_order_waits_but_unrelated_reordering_does_not() {
        for (one, two) in [
            ("CapsLock = SPECIAL_ABILITY", "F14 = SPECIAL_ABILITY"),
            ("J = INPUT_ID_003B", "F20 = SPECIAL_ABILITY"),
            ("H = MOVE_LR-", "U = MOVE_LR+"),
            ("Q = ID_02A6", "R = ID_2A6"),
        ] {
            let a = format!("[native]\n{one}\nZ = JUMP\n[native]\n{two}\n[foot]\nP = COVER\n");
            let b = format!("[native]\n{two}\n{one}\nZ = JUMP\n[foot]\nV = COVER\n");
            for (now, next) in [(&a, &b), (&b, &a)] {
                let plan = plan_swap(Some(now), next, true);
                assert!(!plan.native_same && !plan.diff.0.is_empty() && !plan.diff.1.is_empty());
                assert!(same_native(&plan.write, now));
                assert_eq!(plan.write.split("[foot]").last(), next.split("[foot]").last());
                assert_eq!(plan.staged.as_ref(), Some(next));
                let done = plan_swap(Some(&plan.write), next, false);
                assert_eq!(done.write, *next);
                assert!(done.staged.is_none());
            }
            let same = format!("[native]\nZ = JUMP\n{one}\n{one} # repeated\n{two}\n");
            assert!(plan_swap(Some(&a), &same, true).staged.is_none());
        }
    }

    #[test]
    fn native_changes_wait_while_the_game_runs() {
        let target = "[options]\nx = 2\n[native]\nSpace = JUMP\nG = ENTER   # moved\n[foot]\nW = @LS_UP\n";
        let p = plan_swap(Some(CUR), target, true);
        assert!(!p.native_same);
        assert_eq!(p.diff, (vec!["G|ENTER".to_string()], vec!["F|ENTER".to_string()]));
        assert_eq!(p.write, "[options]\nx = 2\n[native]\nSpace = JUMP\nF = ENTER\n[foot]\nW = @LS_UP\n");
        assert_eq!(p.staged.as_deref(), Some(target));
        // closed: all at once
        let p = plan_swap(Some(CUR), target, false);
        assert_eq!((p.write.as_str(), p.staged), (target, None));
        // only [native] order or comments differ: live
        let p = plan_swap(Some(CUR), "[options]\nx = 3\n[native]\nF = input_enter  # c\nSpace = JUMP\n[foot]\n", true);
        assert!(p.native_same && p.staged.is_none());
        assert!(plan_swap(None, CUR, true).staged.is_none());
    }

    #[test]
    fn azerty_switches_wait_as_a_unit_in_both_directions() {
        let default = crate::editor::default_ini();
        let d = Doc::parse(default);
        let az = super::super::presets::apply("azerty", &d, &d).unwrap().doc.text();
        for (current, target) in [(default, az.as_str()), (az.as_str(), default)] {
            let plan = plan_swap(Some(current), target, true);
            assert!(plan.write == current, "live movement must not overlap native radar or cover");
            assert_eq!(plan.staged.as_deref(), Some(target));
            let closed = plan_swap(Some(current), target, false);
            assert_eq!((closed.write.as_str(), closed.staged), (target, None));

            let other = current.replace("aim_key = Mouse2", "aim_key = Mouse4");
            let edited = other.replace("J = MELEE_GRAPPLE_RELEASE", "F7 = MELEE_GRAPPLE_RELEASE");
            let plan = plan_swap(Some(current), &edited, true);
            assert_eq!(plan.write, other);
            assert_eq!(plan.staged, Some(edited));
        }
    }

    #[test]
    fn a_new_walk_key_waits_for_the_old_native_action_on_that_key() {
        let old = "[native]\nK = INPUT_COVER\n[foot]\nW = MOVE_UP_ONLY\n";
        let next = "[native]\nV = COVER\n[groups]\n@UP = MOVE_UD*-1,MOVE_UP_ONLY\n[common]\nK = @UP\n[foot]\n";
        assert_eq!(plan_swap(Some(old), next, true).write, old);
        // A blocked parent, unrelated action or existing overlap need no extra delay.
        for (current, target) in [
            (old.to_string(), format!("{next}K =\n")),
            (old.to_string(), next.replace("K = @UP", "K = JUMP")),
            (old.replace("W =", "K ="), next.to_string()),
        ] {
            let p = plan_swap(Some(&current), &target, true);
            assert_eq!(p.write, with_native_from(&target, &current).0);
        }
    }

    #[test]
    fn menu_extra_shortcut_waits_with_the_native_key() {
        let default = crate::editor::default_ini();
        let moved = super::super::ops::swap_keys(&Doc::parse(default), "menu", "Y", "Z").unwrap().0.text();
        let first = plan_swap(Some(default), &moved, true);
        assert_eq!(first.staged.as_deref(), Some(moved.as_str()));
        assert!(first.write.contains("Tab = key:Y"));
        assert_eq!(first.write, default);

        let edited = moved.replace("aim_key = Mouse2", "aim_key = Mouse4");
        let second = plan_swap(Some(&first.write), &edited, true);
        assert_eq!(second.write, default.replace("aim_key = Mouse2", "aim_key = Mouse4"));
        assert_eq!(second.staged.as_deref(), Some(edited.as_str()));
        let closed = plan_swap(Some(&second.write), &edited, false);
        assert_eq!((closed.write, closed.staged), (edited, None));
    }

    #[test]
    fn menu_extra_shortcut_keeps_unrelated_live_edits_and_private_groups() {
        let current = "[native]\nK = GAME_MENU_EXTRA_OPTION\n[menu : -]\nH = key:K\n";
        let next = "[native]\nP = GAME_MENU_EXTRA_OPTION\n[groups]\n@Shortcut = key:P   # next\n[menu : -]\nG = @Shortcut\nH =\nJ = tap:key:P\n[foot]\nG = key:P\n";
        let p = plan_swap(Some(current), next, true);
        assert_eq!(p.write, next.replace("P = GAME", "K = GAME").replace("@Shortcut = key:P", "@Shortcut = key:K"));
        assert_eq!(p.staged.as_deref(), Some(next));
        for target in [next.replace("G = @Shortcut", "G ="), next.replace("G = key:P", "G = hold:@Shortcut")] {
            assert_eq!(plan_swap(Some(current), &target, true).write, target.replace("P = GAME", "K = GAME"));
        }
    }

    #[test]
    fn live_swap_never_adds_or_removes_a_whole_native_section() {
        let empty = "\u{feff}[options]\r\nx = 1\r\n[foot]\r\nZ = @LS_UP";
        let repeated = "[native]\nZ = JUMP\n[native]\nB = ENTER\n[foot]\nQ = COVER\n";
        let last = "[foot]\nV = COVER\n[native]";
        for (old, next) in [(empty, CUR), (CUR, empty), (CUR, last), (repeated, empty), (empty, repeated)] {
            let p = plan_swap(Some(old), next, true);
            assert!(!p.native_same && same_native(old, &p.write), "{old} -> {next} wrote {}", p.write);
            assert_eq!(p.staged.as_deref(), Some(next));
            let closed = plan_swap(Some(old), next, false);
            assert_eq!((closed.write.as_str(), closed.staged), (next, None));
        }
    }

    #[test]
    fn live_swap_keeps_ordinary_edits_and_handles_unicode_on_invalid_lines() {
        let old = "[native]\nZ = JUMP\n[foot]\nA = COVER\n";
        let next = "\u{feff}[foot]\r\nX = COVER";
        assert_eq!(plan_swap(Some(old), next, true).write, format!("{next}\r\n[native]\r\nZ = JUMP"));
        let live = plan_swap(Some(next), old, true).write;
        assert!(live.contains("A = COVER") && native_pairs(&live).is_empty());
        assert_eq!(native_pairs("[native]\nC = abcde键\n").len(), 1);
    }

    #[test]
    fn bound_keys_include_watched_keys() {
        let k = bound_keys("[options]\naim_key = Mouse2\naim_look_key = y\npressure_key = lalt\n[native]\nSpace = JUMP\n[foot]\nW = @LS_UP\nQ =\n");
        assert_eq!(k.into_iter().collect::<Vec<_>>(), ["LAlt", "Mouse2", "Space", "W", "Y"]);
    }
}
