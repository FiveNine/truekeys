//! Hot-swap planning. truekeys reads truekeys.ini again within a second while the game runs,
//! except the [native] lines: those are set up at start-up, and changing them mid-game can crash the
//! game (README / CONTRIBUTING). So while the game runs a swap writes everything but [native] now
//! and keeps the [native] in use; the new [native] waits until the game has closed.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0).

use std::collections::BTreeSet;

use super::doc::{Doc, Info};
use super::keys::canon_key;
use super::model::Model;

/// The [native] section as "KEY|ACTION" pairs: order, comments and spacing don't matter.
pub fn native_pairs(text: &str) -> BTreeSet<String> {
    let doc = Doc::parse(text);
    let mut pairs = BTreeSet::new();
    for s in doc.sections().iter().filter(|s| s.name == "native") {
        for l in &doc.lines[s.start..s.end] {
            if let Info::Bind(b) = &l.info {
                let key = canon_key(&b.key).unwrap_or_else(|| b.key.clone());
                for w in &b.words {
                    let a = if w.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("INPUT_")) { &w[6..] } else { w.as_str() };
                    pairs.insert(format!("{key}|{}", a.to_ascii_uppercase()));
                }
            }
        }
    }
    pairs
}

pub fn same_native(a: &str, b: &str) -> bool {
    native_pairs(a) == native_pairs(b)
}

/// What differs in [native]: (pairs only in `to`: added, pairs only in `from`: removed), sorted.
pub fn native_diff(from: &str, to: &str) -> (Vec<String>, Vec<String>) {
    let (a, b) = (native_pairs(from), native_pairs(to));
    (b.difference(&a).cloned().collect(), a.difference(&b).cloned().collect())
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
    let (merged, _) = with_native_from(target, current);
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
