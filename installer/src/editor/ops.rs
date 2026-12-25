//! Edits on a truekeys.ini document. Each takes a document and returns a new one plus readable
//! notes about what it did or couldn't do; lines an edit doesn't touch stay exactly as they were.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0).

use crate::i18n::tr;
use std::collections::{BTreeMap, BTreeSet};

use super::doc::{format_bind, Doc};
use super::keys::{canon_key, key_eq, key_label};
use super::labels::{class_of_word, control_by_id, prettify};
use super::model::{action_of, alias_target, key_option_in, primary, state, state_view, Control, Model, Row, RowKind, RowSrc, Src, State, KEY_OPTIONS};

/// The edited document and notes for the person.
pub type OpResult = Result<(Doc, Vec<String>), String>;

fn st(state_id: &str) -> Result<&'static State, String> {
    state(state_id).ok_or_else(|| tr_format!("no state {state_id}", state_id = state_id))
}

/// An action word's bare name (for matching), upper case.
fn norm(w: &str) -> Option<String> {
    action_of(w)
}

// ---------- positions ----------

/// Where a new line goes at the end of a section: right after its last binding (or its header);
/// the section's last appearance if it comes more than once.
pub fn end_of_section(doc: &Doc, name: &str) -> Option<usize> {
    let s = doc.sections().into_iter().rfind(|s| s.name == name)?;
    let mut last = s.header;
    for i in s.start..s.end {
        if doc.bind_at(i).is_some() {
            last = i;
        }
    }
    Some(last + 1)
}

// ---------- plain section / option edits ----------

/// Sets `Key = value` in a section: edits the last line for that key, or adds one at the end.
pub fn set_bind(doc: &Doc, section: &str, key: &str, value: &str) -> OpResult {
    let k = canon_key(key).unwrap_or_else(|| key.to_string());
    let m = Model::build(doc);
    let mut d = doc.clone();
    if let Some(b) = m.section(section).and_then(|s| s.binds.iter().rev().find(|b| key_eq(&b.key, &k))) {
        d.edit_bind(b.idx, None, Some(value))?;
        return Ok((d, Vec::new()));
    }
    let at = end_of_section(doc, section).ok_or_else(|| tr_format!("no [{section}] section in this file", section = section))?;
    d.insert_lines(at, &[format_bind(&k, value)]);
    Ok((d, Vec::new()))
}

/// Where a new action goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddTo {
    /// The state's own section: live, only in that state (and the states that inherit it).
    Section,
    /// `[native]`: the game's own binding for the action (prompts show the key); it applies
    /// when the game starts, and each action has one key there.
    Native,
}

/// Adds `action` (a name as truekeys.ini writes it, without INPUT_) to what `key` does.
/// Section: added to the key's line in the state's own section; a key that only had its parent's
/// line gets its own line with the parent's actions kept. Native: added to the key's [native]
/// line (or a new one); the action leaves any other key's [native] line, since the game takes
/// one key per action.
pub fn add_action(doc: &Doc, state_id: &str, key: &str, action: &str, to: AddTo) -> OpResult {
    let k = canon_key(key).ok_or_else(|| tr_format!("\"{key}\" is not a key the game knows", key = key))?;
    let word = action.trim().trim_start_matches("INPUT_").to_string();
    if word.is_empty() || !word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(tr_format!("\"{action}\" is not an action name", action = action));
    }
    let up = word.to_ascii_uppercase();
    let m = Model::build(doc);
    let mut d = doc.clone();
    let mut notes = Vec::new();
    match to {
        AddTo::Native => {
            // Off any other key first (one key per action in [native]).
            for n in m.native.iter().rev().filter(|n| !key_eq(&n.key, &k) && !n.generated) {
                if n.words.iter().any(|w| action_of(w).as_deref() == Some(up.as_str())) {
                    let keep: Vec<String> = n.words.iter().filter(|w| action_of(w).as_deref() != Some(up.as_str())).cloned().collect();
                    if keep.is_empty() {
                        d.remove_lines(&[n.idx]);
                    } else {
                        d.edit_bind(n.idx, None, Some(&keep.join(" ")))?;
                    }
                    notes.push(tr_format!("{} was on {}: moved, the game takes one key per native action", prettify(&word), key_label(&n.key)));
                }
            }
            let m = Model::build(&d);
            if let Some(n) = m.native.iter().rev().find(|n| key_eq(&n.key, &k) && !n.generated) {
                if n.words.iter().any(|w| action_of(w).as_deref() == Some(up.as_str())) {
                    return Ok((doc.clone(), vec![tr_format!("{} already has it", key_label(&k))]));
                }
                let value = format!("{} {word}", n.words.join(" "));
                d.edit_bind(n.idx, None, Some(&value))?;
            } else {
                let at = m.native.iter().filter(|n| !n.generated).map(|n| n.idx + 1).max().or_else(|| end_of_section(&d, "native")).ok_or(tr("this file has no [native] section"))?;
                d.insert_lines(at, &[format_bind(&k, &word)]);
            }
            notes.push(tr("Native keys change when the game starts: restart it to use this one.").into());
        }
        AddTo::Section => {
            let st = state(state_id).ok_or(tr("unknown state"))?;
            let own = st.sections[0];
            if m.section(own).is_none() {
                return Err(tr_format!("this file has no [{own}] section", own = own));
            }
            let mine = m.section(own).and_then(|s| s.binds.iter().rev().find(|b| key_eq(&b.key, &k)).cloned());
            let mut words: Vec<String> = match &mine {
                Some(b) => b.words.clone(),
                // Inherited: start from what the parent gives this key, so that stays.
                None => {
                    let v = state_view(&m, st);
                    v.keys.get(&k).and_then(|s| s.controls.iter().find(|c| matches!(c.src, Src::Section) && !c.blocked)).map(|c| c.words.clone()).unwrap_or_default()
                }
            };
            if words.iter().any(|w| action_of(w).as_deref() == Some(up.as_str())) {
                return Ok((doc.clone(), vec![tr_format!("{} already does that here", key_label(&k))]));
            }
            words.push(word);
            let (nd, n) = set_bind(&d, own, &k, &words.join(" "))?;
            d = nd;
            notes.extend(n);
        }
    }
    Ok((d, notes))
}

/// Removes every `Key = ...` line of a section.
pub fn remove_bind(doc: &Doc, section: &str, key: &str) -> OpResult {
    let m = Model::build(doc);
    let idxs: Vec<usize> = m.section(section).map(|s| s.binds.iter().filter(|b| key_eq(&b.key, key)).map(|b| b.idx).collect()).unwrap_or_default();
    let mut d = doc.clone();
    d.remove_lines(&idxs);
    Ok((d, Vec::new()))
}

/// Unbinds a key in a section: the line goes, or becomes `Key =` when a parent section would
/// otherwise answer.
pub fn unbind(doc: &Doc, section: &str, key: &str) -> OpResult {
    let k = canon_key(key).unwrap_or_else(|| key.to_string());
    let m = Model::build(doc);
    let own = m.section(section).is_some_and(|s| s.binds.iter().any(|b| b.key == k));
    match (own, m.parent_binds(section, &k)) {
        (_, true) => set_bind(doc, section, &k, ""),
        (true, false) => remove_bind(doc, section, &k),
        (false, false) => Ok((doc.clone(), Vec::new())),
    }
}

/// An [options] or [mouse] value: edits the line, or adds one at the end of the section.
pub fn set_option(doc: &Doc, section: &str, key: &str, value: &str) -> OpResult {
    let m = Model::build(doc);
    let cur = if section == "mouse" { m.mouse.get(key) } else { m.options.get(key) };
    let mut d = doc.clone();
    if let Some(o) = cur {
        d.edit_bind(o.idx, None, Some(value))?;
        return Ok((d, Vec::new()));
    }
    let at = end_of_section(doc, section).ok_or_else(|| tr_format!("no [{section}] section in this file", section = section))?;
    d.insert_lines(at, &[format_bind(key, value)]);
    Ok((d, vec![tr_format!("added {key} to [{section}]", key = key, section = section)]))
}

pub fn get_option(model: &Model, section: &str, key: &str) -> Option<String> {
    let map = if section == "mouse" { &model.mouse } else { &model.options };
    map.get(key).map(|o| o.value.clone())
}

// ---------- native words ----------

/// Moves the given actions from one key's [native] lines to another key. A line that loses all its
/// words just changes key (its comment and place stay); otherwise the words leave it and a new line
/// for the new key follows it. If nothing is left on the old key, `key:OLD` aliases follow.
/// Returns the document, notes and how many words moved.
pub fn move_native_words(doc: &Doc, from: &str, to: &str, words: &[String]) -> Result<(Doc, Vec<String>, usize), String> {
    let set: BTreeSet<String> = words.iter().map(|w| w.to_ascii_uppercase()).collect();
    let has = |w: &String| norm(w).is_some_and(|n| set.contains(&n));
    let m = Model::build(doc);
    let mut lines: Vec<_> = m.native.iter().filter(|n| key_eq(&n.key, from) && n.words.iter().any(has)).collect();
    lines.sort_by_key(|n| std::cmp::Reverse(n.idx));
    let mut d = doc.clone();
    let mut moved = 0;
    let mut notes = Vec::new();
    for n in lines {
        let take: Vec<&String> = n.words.iter().filter(|w| has(w)).collect();
        let keep: Vec<&String> = n.words.iter().filter(|w| !has(w)).collect();
        moved += take.len();
        if keep.is_empty() {
            d.edit_bind(n.idx, Some(to), None)?;
        } else {
            d.edit_bind(n.idx, None, Some(&join(&keep)))?;
            d.insert_lines(n.idx + 1, &[format_bind(to, &join(&take))]);
        }
    }
    if moved > 0 {
        let after = Model::build(&d);
        // generated lines are only the button's other actions: aliases follow its main function
        if !after.native.iter().any(|n| key_eq(&n.key, from) && !n.generated) {
            let (d2, count) = retarget_aliases(&d, from, to);
            d = d2;
            if count > 0 {
                notes.push(tr_format!("{count} alias{} of {from} now point at {to}", if count == 1 { "" } else { "es" }, count = count, from = from, to = to));
            }
        } else {
            let aliases = after.sections.iter().flat_map(|s| &s.binds).filter(|b| b.words.iter().any(|w| alias_word_target(w).is_some_and(|k| key_eq(&k, from)))).count();
            if aliases > 0 {
                notes.push(tr_format!("{aliases} alias{} still point at {from}, which keeps other actions", if aliases == 1 { "" } else { "es" }, aliases = aliases, from = from));
            }
        }
    }
    Ok((d, notes, moved))
}

fn join(words: &[&String]) -> String {
    words.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" ")
}

/// The raw key named by a `key:` word (any prefixes before it).
fn alias_word_target(w: &str) -> Option<String> {
    let i = w.to_ascii_lowercase().rfind("key:")?;
    (i == 0 || w.as_bytes()[i - 1] == b':').then(|| w[i + 4..].to_string())
}

/// Rewrites `key:OLD` words in every section to `key:NEW`; returns how many lines changed.
pub fn retarget_aliases(doc: &Doc, old: &str, new: &str) -> (Doc, usize) {
    let m = Model::build(doc);
    let mut d = doc.clone();
    let mut count = 0;
    for b in m.sections.iter().flat_map(|s| &s.binds) {
        if !b.words.iter().any(|w| alias_word_target(w).is_some_and(|k| key_eq(&k, old))) {
            continue;
        }
        let words: Vec<String> = b
            .words
            .iter()
            .map(|w| match alias_word_target(w) {
                Some(k) if key_eq(&k, old) => format!("{}{new}", &w[..w.len() - k.len()]),
                _ => w.clone(),
            })
            .collect();
        if d.edit_bind(b.idx, None, Some(&words.join(" "))).is_ok() {
            count += 1;
        }
    }
    (d, count)
}

/// Removes the given actions from a key's [native] lines (a line left empty goes).
pub fn clear_native_words(doc: &Doc, key: &str, words: &[String]) -> OpResult {
    let set: BTreeSet<String> = words.iter().map(|w| w.to_ascii_uppercase()).collect();
    let m = Model::build(doc);
    let mut d = doc.clone();
    let mut gone = Vec::new();
    let mut lines: Vec<_> = m.native.iter().filter(|n| key_eq(&n.key, key)).collect();
    lines.sort_by_key(|n| std::cmp::Reverse(n.idx));
    for n in lines {
        let keep: Vec<&String> = n.words.iter().filter(|w| !norm(w).is_some_and(|x| set.contains(&x))).collect();
        if keep.len() == n.words.len() {
            continue;
        }
        if keep.is_empty() {
            gone.push(n.idx);
        } else {
            d.edit_bind(n.idx, None, Some(&join(&keep)))?;
        }
    }
    d.remove_lines(&gone);
    Ok((d, Vec::new()))
}

/// Every action a control stands for: a named control's words everywhere, otherwise the words seen.
pub fn words_of_control(c: &Control) -> Vec<String> {
    if c.src != Src::Native {
        return Vec::new();
    }
    match c.id.strip_prefix("n:").and_then(control_by_id) {
        Some(def) => def.words.iter().map(|w| w.to_string()).collect(),
        None => c.words.iter().filter_map(|w| norm(w)).collect(),
    }
}

// ---------- controls ----------

/// Moves a control (everything that belongs to it) from one key to another in a state.
pub fn move_control(doc: &Doc, state_id: &str, control: &Control, from: &str, to: &str) -> OpResult {
    let state = st(state_id)?;
    let Some(target) = canon_key(to) else { return Ok((doc.clone(), vec![tr_format!("\"{to}\" is not a key the game knows", to = to)])) };
    if key_eq(from, &target) {
        return Ok((doc.clone(), Vec::new()));
    }
    if control.src == Src::Native {
        let (d, notes, _) = move_native_words(doc, from, &target, &words_of_control(control))?;
        return Ok((d, notes));
    }
    if control.src == Src::Option {
        return set_option(doc, "options", &control.words[0], &target);
    }
    move_section_bind(doc, state, control, from, &target)
}

fn move_section_bind(doc: &Doc, state: &State, control: &Control, from: &str, to: &str) -> OpResult {
    let own = state.sections[0];
    let m = Model::build(doc);
    let sec = m.section(own).ok_or_else(|| tr_format!("this file has no [{own}] section", own = own))?;
    let mut notes = Vec::new();
    if control.section.as_deref() == Some(own) {
        let line = control.lines[0];
        let clash: Vec<usize> = sec.binds.iter().filter(|b| key_eq(&b.key, to) && b.idx != line).map(|b| b.idx).collect();
        let mut d = doc.clone();
        d.edit_bind(line, Some(to), None)?; // renamed in place: spacing and comment stay
        if !clash.is_empty() {
            notes.push(tr_format!("{} had its own line in [{own}]: it is replaced", key_label(to), own = own));
            d.remove_lines(&clash);
        }
        if m.parent_binds(own, &canon_key(from).unwrap_or_default()) {
            notes.push(tr_format!("{} now falls back to the parent section's binding there", key_label(from)));
        }
        return Ok((d, notes));
    }
    // inherited: the change goes into this state's own section; the parent stays as it is
    let (d, _) = set_bind(doc, own, from, "")?;
    let (d, _) = set_bind(&d, own, to, &control.words.join(" "))?;
    notes.push(tr_format!("written into [{own}] only; [{}] is unchanged", control.section.as_deref().unwrap_or("?"), own = own));
    Ok((d, notes))
}

/// The control as it is in `doc` now (its lines may have moved since it was read).
fn current(doc: &Doc, state: &'static State, control: &Control, key: &str) -> Control {
    let v = state_view(&Model::build(doc), state);
    v.keys.get(key).and_then(|s| s.controls.iter().find(|c| c.id == control.id)).cloned().unwrap_or_else(|| control.clone())
}

/// Swaps what two keys do in a state (everything visible there moves across); onto a free key it
/// is a move.
pub fn swap_keys(doc: &Doc, state_id: &str, a: &str, b: &str) -> OpResult {
    let state = st(state_id)?;
    let (Some(a), Some(b)) = (canon_key(a), canon_key(b)) else { return Ok((doc.clone(), Vec::new())) };
    if a == b {
        return Ok((doc.clone(), Vec::new()));
    }
    let controls = |d: &Doc, k: &str| -> Vec<Control> {
        let v = state_view(&Model::build(d), state);
        v.keys.get(k).map(|s| s.controls.iter().filter(|c| !c.blocked).cloned().collect()).unwrap_or_default()
    };
    let (ca, cb) = (controls(doc, &a), controls(doc, &b));
    // F24: a key truekeys never uses, as a parking place while both move
    const TMP: &str = "F24";
    let mut d = doc.clone();
    let mut notes = Vec::new();
    for c in &ca {
        let cur = current(&d, state, c, &a);
        d = move_control(&d, state_id, &cur, &a, TMP)?.0;
    }
    for c in &cb {
        let cur = current(&d, state, c, &b);
        let (d2, n) = move_control(&d, state_id, &cur, &b, &a)?;
        d = d2;
        notes.extend(n);
    }
    for c in &ca {
        let cur = current(&d, state, c, TMP);
        let (d2, n) = move_control(&d, state_id, &cur, TMP, &b)?;
        d = d2;
        notes.extend(n);
    }
    notes.retain(|n| !n.contains("F24"));
    notes.dedup();
    Ok((d, notes))
}

/// Takes a control off a key.
pub fn clear_control(doc: &Doc, state_id: &str, control: &Control, key: &str) -> OpResult {
    let state = st(state_id)?;
    if control.src == Src::Native {
        return clear_native_words(doc, key, &words_of_control(control));
    }
    if control.src == Src::Option {
        return set_option(doc, "options", &control.words[0], "");
    }
    let k = canon_key(key).unwrap_or_else(|| key.to_string());
    let m = Model::build(doc);
    let own = state.sections[0];
    let parent_has = m.parent_binds(own, &k);
    if control.section.as_deref() == Some(own) {
        let mut d = doc.clone();
        if parent_has {
            d.edit_bind(control.lines[0], None, Some(""))?;
            return Ok((d, vec![tr_format!("{} stays unbound here (blocks the parent section's binding)", key_label(&k))]));
        }
        d.remove_lines(&[control.lines[0]]);
        return Ok((d, Vec::new()));
    }
    set_bind(doc, own, &k, "")
}

// ---------- rows (one thing a key does) ----------

/// Takes one row of the key panel off `key` in a state: an action leaves its line (the line goes when
/// nothing is left, or stays as `Key =` where a parent would answer), a native action leaves the
/// [native] line, an action behind a hidden key leaves that hidden key's [native] line.
pub fn remove_row(doc: &Doc, state_id: &str, key: &str, row: &Row) -> OpResult {
    let state = st(state_id)?;
    let k = canon_key(key).unwrap_or_else(|| key.to_string());
    match (&row.src, &row.kind) {
        (_, RowKind::Also(_)) => Ok((doc.clone(), Vec::new())),
        (RowSrc::Option { name }, _) => {
            let (d, mut notes) = set_option(doc, "options", name, "")?;
            notes.push(tr_format!("{} is off until it gets a key again", option_label(name)));
            Ok((d, notes))
        }
        (RowSrc::Native, RowKind::Action(a)) => clear_native_words(doc, &k, std::slice::from_ref(a)),
        (RowSrc::Hidden { key: hk }, RowKind::Action(a)) => {
            let users = Model::build(doc).sections.iter().flat_map(|s| &s.binds).filter(|b| b.words.iter().any(|w| alias_target(w).is_some_and(|t| t == *hk))).count();
            let (d, mut notes) = clear_native_words(doc, hk, std::slice::from_ref(a))?;
            if users > 1 {
                notes.push(tr_format!("{} is on the hidden key {hk}, so it leaves the {users} lines that press it", prettify(a), hk = hk, users = users));
            }
            Ok((d, notes))
        }
        (RowSrc::Line { section, words, .. }, _) => {
            let own = state.sections[0];
            let m = Model::build(doc);
            let line_words: Vec<String> = if section == own {
                m.section(own).and_then(|s| s.binds.iter().rev().find(|b| key_eq(&b.key, &k))).map(|b| b.words.clone()).unwrap_or_default()
            } else {
                state_view(&m, state).keys.get(&k).and_then(|s| s.controls.iter().find(|c| c.section.as_deref() == Some(section.as_str()))).map(|c| c.words.clone()).unwrap_or_default()
            };
            let keep: Vec<String> = line_words.iter().filter(|w| !words.contains(w)).cloned().collect();
            if keep.is_empty() {
                // Nothing left: the key does nothing here.
                if section == own && !m.parent_binds(own, &k) {
                    return remove_bind(doc, own, &k);
                }
                return set_bind(doc, own, &k, "");
            }
            set_bind(doc, own, &k, &keep.join(" "))
        }
        _ => Ok((doc.clone(), Vec::new())),
    }
}

/// Moves one row of the key panel from `from` to `to` in a state. A section word keeps its timing;
/// an action behind a hidden key becomes a plain action of `to` in this state.
pub fn move_row(doc: &Doc, state_id: &str, from: &str, row: &Row, to: &str) -> OpResult {
    let state = st(state_id)?;
    let Some(to) = canon_key(to) else { return Ok((doc.clone(), vec![tr_format!("\"{to}\" is not a key the game knows", to = to)])) };
    if key_eq(from, &to) {
        return Ok((doc.clone(), Vec::new()));
    }
    match (&row.src, &row.kind) {
        (_, RowKind::Also(_) | RowKind::Blocked) => Ok((doc.clone(), Vec::new())),
        (RowSrc::Option { name }, _) => set_option(doc, "options", name, &to),
        (RowSrc::Native, RowKind::Action(a)) => {
            let m = Model::build(doc);
            let up = a.to_ascii_uppercase();
            let in_generated = m.native.iter().any(|n| n.generated && key_eq(&n.key, from) && n.words.iter().any(|w| action_of(w).as_deref() == Some(up.as_str())));
            if in_generated {
                // Out of the generated block: a [native] line of its own on the new key.
                let (d, _) = clear_native_words(doc, from, std::slice::from_ref(a))?;
                return add_action(&d, state_id, &to, a, AddTo::Native);
            }
            let (d, notes, _) = move_native_words(doc, from, &to, std::slice::from_ref(a))?;
            Ok((d, notes))
        }
        (RowSrc::Hidden { .. }, RowKind::Action(a)) => {
            let (d, mut notes) = remove_row(doc, state_id, from, row)?;
            let (d, n) = append_words(&d, state, &to, std::slice::from_ref(a))?;
            notes.extend(n);
            Ok((d, notes))
        }
        (RowSrc::Line { words, .. }, _) => {
            let (d, mut notes) = remove_row(doc, state_id, from, row)?;
            let (d, n) = append_words(&d, state, &to, words)?;
            notes.extend(n);
            Ok((d, notes))
        }
        _ => Ok((doc.clone(), Vec::new())),
    }
}

/// Adds words to a key's line in the state's own section; a key that only had its parent's line
/// gets its own line with the parent's words kept. Words it already has are skipped.
fn append_words(doc: &Doc, st: &'static State, key: &str, add: &[String]) -> OpResult {
    let own = st.sections[0];
    let m = Model::build(doc);
    if m.section(own).is_none() {
        return Err(tr_format!("this file has no [{own}] section", own = own));
    }
    let mine = m.section(own).and_then(|s| s.binds.iter().rev().find(|b| key_eq(&b.key, key)).cloned());
    let mut words: Vec<String> = match &mine {
        Some(b) => b.words.clone(),
        None => {
            let v = state_view(&m, st);
            v.keys.get(key).and_then(|s| s.controls.iter().find(|c| matches!(c.src, Src::Section) && !c.blocked)).map(|c| c.words.clone()).unwrap_or_default()
        }
    };
    let mut notes = Vec::new();
    for w in add {
        if words.iter().any(|x| x.eq_ignore_ascii_case(w)) {
            notes.push(tr_format!("{} already does that here", key_label(key)));
            continue;
        }
        words.push(w.clone());
    }
    let (d, n) = set_bind(doc, own, key, &words.join(" "))?;
    notes.extend(n);
    Ok((d, notes))
}

/// Takes everything a key does in a state off it.
pub fn clear_key(doc: &Doc, state_id: &str, key: &str) -> OpResult {
    let state = st(state_id)?;
    let k = canon_key(key).ok_or_else(|| tr_format!("\"{key}\" is not a key the game knows", key = key))?;
    let first = state_view(&Model::build(doc), state);
    let ids: Vec<Control> = first.keys.get(&k).map(|s| s.controls.iter().filter(|c| !c.blocked).cloned().collect()).unwrap_or_default();
    let mut d = doc.clone();
    let mut notes = Vec::new();
    for c in &ids {
        let cur = current(&d, state, c, &k);
        let (d2, n) = clear_control(&d, state_id, &cur, &k)?;
        d = d2;
        notes.extend(n);
    }
    notes.dedup();
    Ok((d, notes))
}

/// Moves one action word (an "other action" of a [native] line) to another key.
pub fn move_word(doc: &Doc, from: &str, to: &str, word: &str) -> OpResult {
    let to = canon_key(to).ok_or_else(|| tr_format!("\"{to}\" is not a key the game knows", to = to))?;
    let name = norm(word).ok_or_else(|| tr_format!("{word} is not an action", word = word))?;
    let (d, notes, _) = move_native_words(doc, from, &to, &[name])?;
    Ok((d, notes))
}

/// What the person moving a control onto `to` should hear: the functions `to` already had there.
pub fn taken_note(doc: &Doc, state_id: &str, to: &str, moved: &Control) -> Option<String> {
    let v = state_view(&Model::build(doc), state(state_id)?);
    let taken: Vec<String> = v
        .keys
        .get(to)?
        .controls
        .iter()
        .filter(|c| !c.generated && !c.internal_alias && !c.blocked && c.id != moved.id)
        .map(|c| c.label.clone())
        .collect();
    (!taken.is_empty()).then(|| tr_format!("{} already did {}: see Issues.", key_label(to), taken.join(", ")))
}

// ---------- reset ----------

/// Puts one key back to what the default does with it in this state.
pub fn reset_key(doc: &Doc, default: &Doc, state_id: &str, key: &str) -> OpResult {
    let state = st(state_id)?;
    let k = canon_key(key).ok_or_else(|| tr_format!("\"{key}\" is not a key the game knows", key = key))?;
    let dm = Model::build(default);
    let mut d = doc.clone();
    let mut m = Model::build(&d);
    let mut order: Vec<String> = Vec::new();
    for name in state.sections {
        for n in m.chain_of(name) {
            if !order.contains(&n) {
                order.push(n);
            }
        }
    }
    let sig = |ws: &[String]| ws.join(" ");
    // sections: this key's lines go back to the default's
    for name in &order {
        let Some(sec) = m.section(name) else { continue };
        let def_sec = dm.section(name);
        let cur: Vec<_> = sec.binds.iter().filter(|b| b.key == k).collect();
        let def: Vec<_> = def_sec.map(|s| s.binds.iter().filter(|b| b.key == k).collect()).unwrap_or_default();
        let same = cur.len() == def.len() && cur.iter().zip(&def).all(|(a, b)| sig(&a.words) == sig(&b.words));
        if same {
            continue;
        }
        let cur_idx: Vec<usize> = cur.iter().map(|b| b.idx).collect();
        let def_raw: Vec<String> = def.iter().map(|b| default.lines[b.idx].raw.clone()).collect();
        let def_words: Vec<String> = def.iter().map(|b| sig(&b.words)).collect();
        d.remove_lines(&cur_idx);
        if !def_raw.is_empty() {
            let at = end_of_section(&d, name).unwrap_or(d.lines.len());
            d.insert_lines(at, &def_raw);
        }
        m = Model::build(&d);
        // a moved copy of what came back (the same words on another key, not in the default) goes
        for w in &def_words {
            let Some(s2) = m.section(name) else { break };
            let dup: Vec<usize> = s2
                .binds
                .iter()
                .filter(|x| x.key != k && &sig(&x.words) == w && !def_sec.is_some_and(|ds| ds.binds.iter().any(|db| db.key == x.key && &sig(&db.words) == w)))
                .map(|x| x.idx)
                .collect();
            if !dup.is_empty() {
                d.remove_lines(&dup);
                m = Model::build(&d);
            }
        }
    }
    // [native]: this key's actions in this state go back to the default's
    let class_ok = |w: &str, ctx: &'static str| state.classes.contains(&class_of_word(&norm(w).unwrap_or_default()).unwrap_or(ctx));
    let def_native: Vec<_> = dm.native.iter().filter(|n| n.key == k).collect();
    let want: Vec<String> = def_native.iter().flat_map(|n| n.words.iter().filter(|w| class_ok(w, n.ctx)).cloned()).collect();
    let mut drop = Vec::new();
    let mut cur_lines: Vec<_> = m.native.iter().filter(|n| n.key == k).cloned().collect();
    cur_lines.sort_by_key(|n| std::cmp::Reverse(n.idx));
    for n in &cur_lines {
        let keep: Vec<&String> = n.words.iter().filter(|w| !class_ok(w, n.ctx)).collect();
        if keep.len() == n.words.len() {
            continue;
        }
        if keep.is_empty() {
            drop.push(n.idx);
        } else {
            d.edit_bind(n.idx, None, Some(&join(&keep)))?;
        }
    }
    d.remove_lines(&drop);
    // each line goes back beside its neighbour from the default, so it lands in the same block
    // (on foot, in vehicles, generated...) and counts for the same states
    let mut put_back: Vec<(usize, String)> = Vec::new(); // (default line, the text written for it)
    for (j, n) in dm.native.iter().enumerate() {
        if n.key != k {
            continue;
        }
        let ok: Vec<&String> = n.words.iter().filter(|w| class_ok(w, n.ctx)).collect();
        if ok.is_empty() {
            continue;
        }
        let raw = if ok.len() == n.words.len() { default.lines[n.idx].raw.clone() } else { format_bind(&k, &join(&ok)) };
        m = Model::build(&d);
        let anchor = dm.native[..j]
            .iter()
            .rev()
            .find_map(|p| {
                let want = put_back.iter().find(|(i, _)| *i == p.idx).map_or(&default.lines[p.idx].raw, |(_, r)| r);
                m.native.iter().find(|c| &d.lines[c.idx].raw == want).map(|c| c.idx + 1)
            })
            .or_else(|| m.native.iter().rfind(|c| c.ctx == n.ctx && c.generated == n.generated).map(|c| c.idx + 1))
            .or_else(|| end_of_section(&d, "native"));
        if let Some(at) = anchor {
            d.insert_lines(at, std::slice::from_ref(&raw));
            put_back.push((n.idx, raw));
        }
    }
    // what came back, if the default has it on this key only, mustn't also sit on another key
    let mut def_keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for n in &dm.native {
        for w in &n.words {
            if let Some(a) = norm(w) {
                def_keys.entry(a).or_default().insert(n.key.clone());
            }
        }
    }
    let restored: BTreeSet<String> = want.iter().filter_map(|w| norm(w)).filter(|w| def_keys.get(w).is_some_and(|s| s.len() == 1)).collect();
    m = Model::build(&d);
    let mut gone = Vec::new();
    let mut others: Vec<_> = m.native.iter().filter(|n| n.key != k).cloned().collect();
    others.sort_by_key(|n| std::cmp::Reverse(n.idx));
    for n in &others {
        let keep: Vec<&String> = n.words.iter().filter(|w| !norm(w).is_some_and(|x| restored.contains(&x))).collect();
        if keep.len() == n.words.len() {
            continue;
        }
        if keep.is_empty() {
            gone.push(n.idx);
        } else {
            d.edit_bind(n.idx, None, Some(&join(&keep)))?;
        }
    }
    d.remove_lines(&gone);
    // [options] keys: one that is on this key in either file goes back to the default's key
    for (name, _, _) in KEY_OPTIONS.iter().filter(|(n, _, _)| key_option_in(n, state)) {
        let m = Model::build(&d);
        let cur = m.option(name).and_then(canon_key);
        let want = dm.option(name).and_then(canon_key);
        if cur != want && (cur.as_deref() == Some(k.as_str()) || want.as_deref() == Some(k.as_str())) {
            d = set_option(&d, "options", name, dm.option(name).unwrap_or(""))?.0;
        }
    }
    Ok((d, Vec::new()))
}

/// An [options] key's label ("Aim layer").
pub fn option_label(name: &str) -> &'static str {
    KEY_OPTIONS.iter().find(|(n, _, _)| *n == name).map_or(tr("That key"), |(_, l, _)| tr(l))
}

/// Whether a key differs from the default in a state.
pub fn key_changed(doc: &Doc, default: &Doc, state_id: &str, key: &str) -> bool {
    let Some(s) = state(state_id) else { return false };
    let (a, b) = (state_view(&Model::build(doc), s), state_view(&Model::build(default), s));
    super::model::slot_sig(a.keys.get(key)) != super::model::slot_sig(b.keys.get(key))
}

/// The label a key shows in a state (for notes and tests).
pub fn key_function(doc: &Doc, state_id: &str, key: &str) -> Option<String> {
    let v = state_view(&Model::build(doc), state(state_id)?);
    primary(v.keys.get(key)?).map(|c| c.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> Doc {
        Doc::parse(crate::editor::default_ini())
    }

    fn native_line(d: &Doc, key: &str, word: &str) -> Option<String> {
        Model::build(d).native.iter().find(|n| n.key == key && n.words.iter().any(|w| w == word)).map(|n| d.lines[n.idx].raw.clone())
    }

    fn control(d: &Doc, state_id: &str, key: &str, label: &str) -> Control {
        let v = state_view(&Model::build(d), state(state_id).unwrap());
        v.keys[key].controls.iter().find(|c| c.label == label).cloned().unwrap()
    }

    #[test]
    fn moving_a_native_control_keeps_its_line() {
        let d = def();
        let jump = control(&d, "foot", "Space", "Jump");
        let (d2, _) = move_control(&d, "foot", &jump, "Space", "J").unwrap();
        assert_eq!(native_line(&d2, "J", "JUMP").as_deref(), Some("J = JUMP"));
        assert_eq!(native_line(&d2, "Space", "JUMP"), None);
        assert_eq!(d2.lines.len(), d.lines.len());
        assert_eq!(key_function(&d2, "foot", "J").as_deref(), Some("Jump"));
        // moving part of a line splits it
        let (d3, _, n) = move_native_words(&d, "LShift", "K", &["VEH_PUSHBIKE_SPRINT_ALT".into()]).unwrap();
        assert_eq!(n, 1);
        assert!(native_line(&d3, "LShift", "SPRINT").unwrap().starts_with("LShift = SPRINT   #"));
        assert_eq!(native_line(&d3, "K", "VEH_PUSHBIKE_SPRINT_ALT").as_deref(), Some("K = VEH_PUSHBIKE_SPRINT_ALT"));
    }

    #[test]
    fn moving_a_section_line_renames_it() {
        let d = def();
        let fwd = control(&d, "foot", "W", "Move forward");
        let (d2, _) = move_control(&d, "foot", &fwd, "W", "Up").unwrap();
        let m = Model::build(&d2);
        assert!(m.section("foot").unwrap().binds.iter().any(|b| b.key == "Up" && b.words == ["@LS_UP"]));
        assert!(!m.section("foot").unwrap().binds.iter().any(|b| b.key == "W"));
        // an inherited line is written into the state's own section
        let steer = control(&d, "car", "A", "Steer left");
        let (d3, notes) = move_control(&d, "car", &steer, "A", "Left").unwrap();
        let car = Model::build(&d3);
        let car = car.section("car").unwrap();
        assert!(car.binds.iter().any(|b| b.key == "A" && b.words.is_empty()));
        assert!(car.binds.iter().any(|b| b.key == "Left" && b.words == ["@STEER_LEFT"]));
        assert!(notes[0].contains("[car] only"));
    }

    #[test]
    fn truekeys_own_keys_are_rows_that_move() {
        use super::super::model::{key_rows, RowSrc};
        let d = def();
        let rows_of = |d: &Doc, st: &str, k: &str| {
            let v = state_view(&Model::build(d), state(st).unwrap());
            key_rows(&Model::build(d), &v.keys.get(k).cloned().unwrap_or_default())
        };
        let opt = |rows: &[Row], n: &str| rows.iter().find(|r| r.src == RowSrc::Option { name: n.into() }).cloned();
        // the aim key on foot only; the pressure meter in vehicles too, not in menus
        assert!(opt(&rows_of(&d, "foot", "Mouse2"), "aim_key").is_some());
        assert!(opt(&rows_of(&d, "car", "Mouse2"), "aim_key").is_none());
        assert!(opt(&rows_of(&d, "car", "LAlt"), "pressure_key").is_some());
        assert!(opt(&rows_of(&d, "menu", "LAlt"), "pressure_key").is_none());
        // moved, taken off and given a key again
        let aim = opt(&rows_of(&d, "foot", "Mouse2"), "aim_key").unwrap();
        let (d2, _) = move_row(&d, "foot", "Mouse2", &aim, "Mouse4").unwrap();
        assert_eq!(Model::build(&d2).option("aim_key"), Some("Mouse4"));
        assert!(opt(&rows_of(&d2, "aim", "Mouse4"), "aim_key").is_some());
        let meter = opt(&rows_of(&d, "foot", "LAlt"), "pressure_key").unwrap();
        let (d3, _) = remove_row(&d, "foot", "LAlt", &meter).unwrap();
        assert_eq!(Model::build(&d3).option("pressure_key"), Some(""));
        let (d4, _) = set_option(&d3, "options", "pressure_key", "CapsLock").unwrap();
        assert!(opt(&rows_of(&d4, "boat", "CapsLock"), "pressure_key").is_some());
        // a whole-key swap and a reset take it along / back
        let (d5, _) = swap_keys(&d, "foot", "LAlt", "RAlt").unwrap();
        assert_eq!(Model::build(&d5).option("pressure_key"), Some("RAlt"));
        let (d6, _) = reset_key(&d2, &d, "foot", "Mouse2").unwrap();
        assert_eq!(Model::build(&d6).option("aim_key"), Some("Mouse2"));
    }

    #[test]
    fn rows_remove_and_move_one_action() {
        use super::super::model::{key_rows, RowKind, RowSrc};
        let d = def();
        let rows_of = |d: &Doc, st: &str, k: &str| {
            let v = state_view(&Model::build(d), state(st).unwrap());
            key_rows(&Model::build(d), &v.keys.get(k).cloned().unwrap_or_default())
        };
        let find = |rows: &[Row], a: &str| rows.iter().find(|r| r.kind == RowKind::Action(a.into())).cloned().unwrap();
        // R: an action behind the hidden key F23 and a native one, each removable on its own
        let r = rows_of(&d, "foot", "R");
        let heavy = find(&r, "MELEE_ATTACK_HEAVY");
        assert_eq!(heavy.src, RowSrc::Hidden { key: "F23".into() });
        let (d2, notes) = remove_row(&d, "foot", "R", &heavy).unwrap();
        assert!(notes.iter().any(|n| n.contains("F23")), "{notes:?}");
        let r2 = rows_of(&d2, "foot", "R");
        assert!(!r2.iter().any(|x| x.kind == RowKind::Action("MELEE_ATTACK_HEAVY".into())));
        assert!(r2.iter().any(|x| x.kind == RowKind::Action("MELEE_ATTACK_LIGHT".into())));
        assert!(r2.iter().any(|x| x.kind == RowKind::Action("RELOAD".into())));
        // a native action moves alone
        let reload = find(&r, "RELOAD");
        let (d3, _) = move_row(&d, "foot", "R", &reload, "K").unwrap();
        assert!(rows_of(&d3, "foot", "K").iter().any(|x| x.kind == RowKind::Action("RELOAD".into()) && x.src == RowSrc::Native));
        assert!(rows_of(&d3, "foot", "R").iter().any(|x| x.kind == RowKind::Action("MELEE_FIRE".into())));
        // an added action is a row of its own, and goes again alone
        let (d4, _) = add_action(&d, "foot", "E", "ACCURATE_AIM", AddTo::Section).unwrap();
        let e = rows_of(&d4, "foot", "E");
        let aim = find(&e, "ACCURATE_AIM");
        let (d5, _) = remove_row(&d4, "foot", "E", &aim).unwrap();
        assert_eq!(d5.text(), d.text());
        // a group word moves with its timing; the old key keeps nothing of it
        let w = rows_of(&d, "foot", "W");
        // one of the controller button's other actions moves alone, to a [native] line of its own
        let also = Row { kind: RowKind::Action("TOGGLE_HOLSTER".into()), src: RowSrc::Native, when: String::new(), cat: crate::editor::labels::Category::Action };
        let (d7, _) = move_row(&d, "foot", "Tab", &also, "K").unwrap();
        let m7 = Model::build(&d7);
        assert!(m7.native.iter().any(|n| n.key == "K" && !n.generated && n.words == ["TOGGLE_HOLSTER"]));
        assert!(m7.native.iter().any(|n| n.key == "Tab" && n.generated && n.words.contains(&"PREV_CAMERA".to_string()) && !n.words.contains(&"TOGGLE_HOLSTER".to_string())));
        let (d8, _) = remove_row(&d, "foot", "Tab", &also).unwrap();
        assert!(!Model::build(&d8).native.iter().any(|n| n.words.contains(&"TOGGLE_HOLSTER".to_string())));
        let (d6, _) = move_row(&d, "foot", "W", &w[0], "Up").unwrap();
        assert!(matches!(&rows_of(&d6, "foot", "Up")[0].kind, RowKind::Group { word, .. } if word == "@LS_UP"));
        assert!(!rows_of(&d6, "foot", "W").iter().any(|x| matches!(x.kind, RowKind::Group { .. })));
    }

    #[test]
    fn swapping_and_clearing() {
        let d = def();
        let (d2, _) = swap_keys(&d, "foot", "Space", "LCtrl").unwrap();
        assert_eq!(key_function(&d2, "foot", "LCtrl").as_deref(), Some("Jump"));
        assert_eq!(key_function(&d2, "foot", "Space").as_deref(), Some("Duck"));
        assert!(!Model::build(&d2).keys_seen.contains("F24"));
        // back again: the same functions where they were
        let (d3, _) = swap_keys(&d2, "foot", "Space", "LCtrl").unwrap();
        assert_eq!(key_function(&d3, "foot", "Space").as_deref(), Some("Jump"));
        let (d4, _) = clear_key(&d, "foot", "Space").unwrap();
        assert_eq!(native_line(&d4, "Space", "JUMP"), None);
        assert!(super::super::model::warnings(&Model::build(&d4)).iter().any(|w| w.text.contains("Jump")));
        // an inherited section line is blocked in the own section
        let steer = control(&d, "car", "A", "Steer left");
        let (d5, _) = clear_control(&d, "car", &steer, "A").unwrap();
        assert!(Model::build(&d5).section("car").unwrap().binds.iter().any(|b| b.key == "A" && b.words.is_empty()));
    }

    #[test]
    fn reset_puts_the_default_back() {
        let d = def();
        let (d2, _) = swap_keys(&d, "foot", "Space", "LCtrl").unwrap();
        let (d3, _) = reset_key(&d2, &d, "foot", "Space").unwrap();
        let (d4, _) = reset_key(&d3, &d, "foot", "LCtrl").unwrap();
        assert_eq!(key_function(&d4, "foot", "Space").as_deref(), Some("Jump"));
        assert_eq!(key_function(&d4, "foot", "LCtrl").as_deref(), Some("Duck"));
        assert!(!key_changed(&d4, &d, "foot", "Space"));
        let fwd = control(&d, "foot", "W", "Move forward");
        let (m, _) = move_control(&d, "foot", &fwd, "W", "Up").unwrap();
        let (r, _) = reset_key(&m, &d, "foot", "W").unwrap();
        assert_eq!(key_function(&r, "foot", "W").as_deref(), Some("Move forward"));
        assert_eq!(key_function(&r, "foot", "Up"), key_function(&d, "foot", "Up")); // its default again (Phone respond)
        assert!(!key_changed(&r, &d, "foot", "Up"));
    }

    #[test]
    fn options_and_aliases() {
        let d = def();
        let (d2, notes) = set_option(&d, "options", "log", "on").unwrap();
        assert!(notes.is_empty());
        assert_eq!(Model::build(&d2).option("log"), Some("on"));
        let (d3, notes) = set_option(&d, "mouse", "brand_new", "1").unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(Model::build(&d3).mouse_option("brand_new"), Some("1"));
        let (d4, n) = retarget_aliases(&Doc::parse("[foot]\nE = short(0-80):key:F21 hold:key:f21\n"), "F21", "F23");
        assert_eq!(n, 1);
        assert_eq!(d4.lines[1].raw, "E = short(0-80):key:F23 hold:key:F23");
    }
}

#[cfg(test)]
mod add_action_tests {
    use super::*;

    fn def() -> Doc {
        Doc::parse(crate::editor::default_ini())
    }

    #[test]
    fn section_add_keeps_the_line_and_appends() {
        let (d, _) = add_action(&def(), "foot", "J", "PING", AddTo::Section).unwrap();
        let m = Model::build(&d);
        let b = m.section("foot").unwrap().binds.iter().find(|b| b.key == "J").unwrap();
        assert_eq!(b.words, ["PING"]);
        let (d2, _) = add_action(&d, "foot", "J", "INPUT_COVER", AddTo::Section).unwrap();
        let b = Model::build(&d2).section("foot").unwrap().binds.iter().find(|b| b.key == "J").cloned().unwrap();
        assert_eq!(b.words, ["PING", "COVER"]);
        // Twice: no change.
        let (d3, notes) = add_action(&d2, "foot", "J", "COVER", AddTo::Section).unwrap();
        assert_eq!(d3.text(), d2.text());
        assert!(notes[0].contains("already"));
    }

    #[test]
    fn native_add_moves_the_action_off_its_old_key() {
        let d = def();
        let jump_on = |d: &Doc| Model::build(d).native.iter().filter(|n| !n.generated && n.words.iter().any(|w| w == "JUMP")).map(|n| n.key.clone()).collect::<Vec<_>>();
        assert_eq!(jump_on(&d), ["Space"]);
        let (d2, notes) = add_action(&d, "foot", "J", "JUMP", AddTo::Native).unwrap();
        assert_eq!(jump_on(&d2), ["J"]);
        assert!(notes.iter().any(|n| n.contains("moved")));
        assert!(Model::build(&d2).issues.is_empty());
        assert!(add_action(&d, "foot", "Nope", "JUMP", AddTo::Native).is_err());
        assert!(add_action(&d, "foot", "J", "JUMP; rm", AddTo::Native).is_err());
    }
}
