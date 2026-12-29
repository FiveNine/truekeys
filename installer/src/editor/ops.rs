//! Edits on a truekeys.ini document. Each takes a document and returns a new one plus readable
//! notes about what it did or couldn't do; lines an edit doesn't touch stay exactly as they were.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0).

use crate::i18n::tr;
use std::collections::{BTreeMap, BTreeSet};

use super::doc::{format_bind, Doc};
use super::keys::{canon_key, key_eq, key_label};
use super::labels::{control_by_id, native_class, prettify};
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
            // The native picker also moves actions. Reuse the row move when a
            // physical key and a dedicated internal key drive the same action.
            let state = st(state_id)?;
            for n in m.native.iter().filter(|n| !n.generated && !super::keys::is_internal_key(&n.key)) {
                if !n.words.iter().any(|w| action_of(w).as_ref() == Some(&up)) {
                    continue;
                }
                if paired_helpers(&m, state, &n.key).contains_key(&up) {
                    let row = Row {
                        kind: RowKind::Action(up),
                        src: RowSrc::Native,
                        when: String::new(),
                        cat: super::model::category_of_word(&word),
                    };
                    return move_row(doc, state_id, &n.key, &row, &k);
                }
            }
            // Off any other key first (one key per action in [native]).
            // Generated rows count too. An older profile may use ID_<hex>
            // for an action now offered by name. Keep axis halves separate.
            let matches = |word: &String| action_of(word).is_some_and(|name| {
                name == up || (name.starts_with("ID_") && super::actions::find(&name).is_some_and(|a| a.named && a.name == up))
            });
            for n in m.native.iter().rev().filter(|n| !key_eq(&n.key, &k)) {
                if n.words.iter().any(matches) {
                    let keep: Vec<String> = n.words.iter().filter(|w| !matches(w)).cloned().collect();
                    if keep.is_empty() {
                        d.remove_lines(&[n.idx]);
                    } else {
                        d.edit_bind(n.idx, None, Some(&keep.join(" ")))?;
                    }
                    notes.push(tr_format!("{} was on {}: moved, the game takes one key per native action", prettify(&word), key_label(&n.key)));
                }
            }
            if up == "LOOK_BEHIND" {
                retire_rear_view_shortcut(&mut d, rear_view_key(&m), &k)?;
            }
            let m = Model::build(&d);
            if m.native.iter().any(|n| key_eq(&n.key, &k) && n.words.iter().any(matches)) {
                super::swap::check_legacy(doc, &d, Some((&k, std::slice::from_ref(&up))))?;
                notes.push(tr_format!("{} already has it", key_label(&k)));
                return Ok((d, notes));
            }
            if let Some(n) = m.native.iter().rev().find(|n| key_eq(&n.key, &k) && !n.generated && m.native_active(n.idx)) {
                let value = format!("{} {word}", n.words.join(" "));
                d.edit_bind(n.idx, None, Some(&value))?;
            } else {
                let at = m.native.iter().rfind(|n| !n.generated && m.native_active(n.idx)).map(|n| n.idx + 1)
                    .or_else(|| end_of_section(&d, "native")).ok_or(tr("this file has no [native] section"))?;
                d.insert_lines(at, &[format_bind(&k, &word)]);
            }
            super::swap::check_legacy(doc, &d, Some((&k, std::slice::from_ref(&up))))?;
            notes.push(tr("Native keys change when the game starts: restart it to use this one.").into());
        }
        AddTo::Section => {
            let st = state(state_id).ok_or(tr("unknown state"))?;
            let own = st.edit_section(&m);
            if m.section(own).is_none() {
                return Err(tr_format!("this file has no [{own}] section", own = own));
            }
            let mut words = st.effective_bind(&m, &k).map(|b| b.words.clone()).unwrap_or_default();
            if words.iter().any(|w| action_of(w).as_deref() == Some(up.as_str())) {
                return Ok((doc.clone(), vec![tr_format!("{} already does that here", key_label(&k))]));
            }
            words.push(word);
            let (nd, n) = set_bind(&d, own, &k, &words.join(" "))?;
            check_reply_keys(doc, &nd, st)?;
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
    if section == "options" && key == "aim_look_key" {
        if let Some(e) = m.tool_aim_error(doc, value) {
            return Err(e);
        }
    }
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

fn foot_shortcut(m: &Model, from: &str, to: &str) -> Option<usize> {
    let b = m.section("foot")?.binds.iter().rev().find(|b| key_eq(&b.key, to))?;
    let [word] = b.words.as_slice() else { return None };
    word.eq_ignore_ascii_case(&format!("key:{from}")).then_some(b.idx)
}

fn rear_view_key(m: &Model) -> Option<&str> {
    m.native.iter().find(|n| !n.generated && n.words.iter().any(|w| action_of(w).as_deref() == Some("LOOK_BEHIND")))
        .map(|n| n.key.as_str())
}

/// Return whether this is the shipped rear-view pair. Only drop its plain
/// shortcut. A timed or compound binding is a separate user choice.
fn retire_rear_view_shortcut(d: &mut Doc, from: Option<&str>, to: &str) -> Result<bool, String> {
    let defaults = Model::build(&Doc::parse(super::default_ini()));
    let Some(old) = rear_view_key(&defaults) else { return Ok(false) };
    if from.is_some_and(|key| !key_eq(key, old)) || foot_shortcut(&defaults, old, to).is_none() {
        return Ok(false);
    }
    let current = Model::build(d);
    if let Some(idx) = foot_shortcut(&current, old, to) {
        if fallback_binds(&current, st("foot")?, to) {
            d.edit_bind(idx, None, Some(""))?;
        } else {
            d.remove_lines(&[idx]);
        }
    }
    Ok(true)
}

// Config::menu_extra_alias uses a plain [menu] shortcut (Tab in the defaults)
// to the extra option. Its native key is generated, and can also hold a
// completely unrelated on-foot action. The shortcut follows the option.
fn menu_extra_key(m: &Model) -> Option<&str> {
    m.native.iter().find(|n| n.words.iter().any(|w| action_of(w).as_deref() == Some("GAME_MENU_EXTRA_OPTION")))
        .map(|n| n.key.as_str())
}

fn menu_shortcut(doc: &Doc, m: &Model, old: &str) -> Option<usize> {
    let binds = &m.section("menu")?.binds;
    // The game keeps a key's first position and uses its last definition.
    binds.iter().find_map(|slot| {
        let b = binds.iter().rev().find(|b| b.key == slot.key)?;
        let [word] = b.words.as_slice() else { return None };
        let Some(name) = word.strip_prefix('@') else {
            return word.strip_prefix("key:").is_some_and(|key| key_eq(key, old)).then_some(b.idx);
        };
        // A private group may wrap the same shortcut. Leave shared, shadowed
        // and compound groups alone to preserve other controls.
        let group = m.groups.get(&name.to_ascii_uppercase())?;
        let [alias] = group.words.as_slice() else { return None };
        if !key_eq(alias.strip_prefix("key:")?, old) { return None; }
        let definitions = doc.sections().into_iter().filter(|s| s.name == "groups")
            .flat_map(|s| s.start..s.end).filter_map(|i| doc.bind_at(i))
            .filter(|b| b.key.trim_start_matches('@').eq_ignore_ascii_case(name)).count();
        let uses = (0..doc.lines.len()).filter_map(|i| doc.bind_at(i)).flat_map(|b| &b.words)
            .filter(|w| super::model::strip_timing(w).eq_ignore_ascii_case(word)).count();
        (definitions == 1 && uses == 1).then_some(group.idx)
    })
}

/// While the new native bindings wait, keep the proposed menu shortcut
/// pointing at the extra option the running game still uses.
pub(super) fn keep_live_menu_shortcut(target: &mut Doc, current: &Doc) {
    let (next, live) = (Model::build(target), Model::build(current));
    let (Some(new), Some(old)) = (menu_extra_key(&next), menu_extra_key(&live)) else { return };
    if new == old { return; }
    if let Some(idx) = menu_shortcut(target, &next, new) {
        // Resolve and edit the same document before replacing any native lines.
        let _ = target.edit_bind(idx, None, Some(&format!("key:{old}")));
    }
}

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
        let rear = set.len() == 1 && set.contains("LOOK_BEHIND") && retire_rear_view_shortcut(&mut d, Some(from), to)?;
        let after = Model::build(&d);
        // Ordinary aliases follow the main action. At the rear-view shortcut
        // the old key still supplies focus and inspection, even before a
        // player assigns crouch to it (#248).
        let ordinary = !after.legacy_keys().iter().any(|k| key_eq(k, from))
            && !after.native.iter().any(|n| key_eq(&n.key, from) && (!n.generated || rear));
        let shortcut = menu_extra_key(&m).filter(|k| key_eq(k, from)).and_then(|_| menu_shortcut(&d, &after, from));
        let moves = shortcut.is_some() && menu_extra_key(&after).is_some_and(|k| key_eq(k, to));
        let (mut count, aliases) = retarget_aliases(&mut d, &after, from, to, |idx| {
            if Some(idx) == shortcut { moves } else { ordinary }
        })?;
        if let Some(idx) = shortcut.filter(|&i| moves && after.groups.values().any(|g| g.idx == i)) {
            d.edit_bind(idx, None, Some(&format!("key:{to}")))?;
            count += 1;
        }
        if count > 0 {
            notes.push(tr_format!("{count} alias{} of {from} now point at {to}", if count == 1 { "" } else { "es" }, count = count, from = from, to = to));
        }
        if aliases > 0 {
            notes.push(tr_format!("{aliases} alias{} still point at {from}, which keeps other actions", if aliases == 1 { "" } else { "es" }, aliases = aliases, from = from));
        }
    }
    super::swap::check_legacy(doc, &d, None)?;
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

/// Rewrite selected aliases and count the ones that still point at the old key.
fn retarget_aliases(d: &mut Doc, m: &Model, old: &str, new: &str, follows: impl Fn(usize) -> bool) -> Result<(usize, usize), String> {
    let (mut count, mut kept) = (0, 0);
    for b in m.sections.iter().flat_map(|s| &s.binds) {
        if !b.words.iter().any(|w| alias_word_target(w).is_some_and(|k| key_eq(&k, old))) {
            continue;
        }
        if !follows(b.idx) {
            kept += 1;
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
        d.edit_bind(b.idx, None, Some(&words.join(" ")))?;
        count += 1;
    }
    Ok((count, kept))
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
    super::swap::check_legacy(doc, &d, None)?;
    Ok((d, Vec::new()))
}

/// A shared control ID can have different actions on different pages.
/// Move only its visible actions when the other page has a separate reset.
pub fn words_of_control(c: &Control) -> Vec<String> {
    if c.src != Src::Native {
        return Vec::new();
    }
    c.words.iter().filter_map(|w| norm(w)).collect()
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

fn fallback_binds(m: &Model, state: &State, key: &str) -> bool {
    let own = state.edit_section(m);
    // Deleting the winning line can expose either a duplicate in the same
    // section or an inherited binding. Keep an empty override in both cases.
    state.section_order(m).iter().any(|name| {
        m.section(name).is_some_and(|s| {
            let mut matches = s.binds.iter().filter(|b| key_eq(&b.key, key));
            if name == own {
                matches.next(); // skip the key being cleared
            }
            matches.next().is_some()
        })
    })
}

// A hidden key may be shown with an action that the legacy option has
// replaced. Do not move or erase a different action through that alias.
fn check_legacy_routes(m: &Model, words: &[String]) -> Result<(), String> {
    if m.option("keybind").is_none() { return Ok(()); }
    let reserved = m.legacy_keys();
    for key in m.expand_words(words).iter().filter_map(|w| alias_target(w)) {
        if super::keys::is_internal_key(&key) && (reserved.contains(&key)
            || m.native.iter().any(|n| n.key == key && !m.native_active(n.idx))) {
            return Err(super::swap::legacy_conflict());
        }
    }
    Ok(())
}

/// A radio opener must still reach F15 after its own layer comes to the front.
fn radio_destination(m: &Model, words: &[String], to: &str) -> Result<(), String> {
    let Some((_, alias)) = super::model::radio_menu_pair(m, words) else { return Ok(()) };
    if let Some(b) = m.section("radio").and_then(|s| s.binds.iter().rev().find(|b| b.key == to)) {
        if !b.words.iter().any(|w| w.eq_ignore_ascii_case(&words[alias])) {
            return Err(tr("The radio menu uses that key. Choose another key to open it.").into());
        }
    }
    Ok(())
}

fn move_section_bind(doc: &Doc, state: &State, control: &Control, from: &str, to: &str) -> OpResult {
    let m = Model::build(doc);
    let own = state.edit_section(&m);
    check_legacy_routes(&m, &control.words)?;
    radio_destination(&m, &control.words, to)?;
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
        // Renaming the last of multiple definitions can revive an earlier line in this
        // section as well as a parent's line. Keep the earlier user-authored text intact.
        if sec.binds.iter().any(|b| b.idx != line && key_eq(&b.key, from)) {
            let at = end_of_section(&d, own).ok_or(tr("missing active section"))?;
            d.insert_lines(at, &[format_bind(from, "")]);
        } else if fallback_binds(&m, state, from) {
            d = set_bind(&d, own, from, "")?.0;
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
    v.keys.get(key).and_then(|s| s.controls.iter().find(|c| c.id == control.id).or_else(|| {
        // A formerly inherited route has a different section ID once written in the child's
        // section. Re-resolve its actual owner before moving it out of a parking key.
        s.controls.iter().find(|c| c.src == Src::Section && control.src == Src::Section && c.words == control.words)
    })).cloned().unwrap_or_else(|| control.clone())
}

/// Once [talk] opens, it replaces the opener's whole route. A plain
/// pass-through can keep the native key, but lose an interaction alias.
/// Check the completed edit, never an intermediate swap on a parking key.
fn check_reply_keys(before: &Doc, after: &Doc, page: &State) -> Result<(), String> {
    use crate::config::{is_mouse_button, Config, Target, What};
    if !page.classes.contains(&"vehicle") { return Ok(()); }
    let cfg = Config::parse(&after.text()).0;
    let talk = cfg.with_layer(Vec::new(), "talk");
    let Some(&layer) = talk.first() else { return Ok(()) };
    let original = std::cell::OnceCell::new();
    // A reset may also restore the other end of a swap.
    for &(key, _) in &cfg.sections[layer].binds {
        let Some(reply) = cfg.lookup(&talk, key) else { continue };
        for base in super::model::STATES.iter().filter(|s| {
            s.classes.contains(&"vehicle") && s.sections.len() == 1 && (page.id == "talk" || page.id == s.id)
        }) {
            let Some(route) = cfg.lookup(&cfg.chain(base.id, false), key) else { continue };
            let opens = |t: &Target| matches!(&t.what, What::Layer(n) if n == "talk");
            if !route.iter().any(opens) { continue; }
            let same_key = |t: &Target| matches!(t.what, What::Key(k) if k == key)
                && !t.toggle && !t.tap && !t.hold && !t.short;
            if (!is_mouse_button(key) || reply.iter().any(same_key))
                && route.iter().all(|t| opens(t) || same_key(t) || reply.contains(t))
                && reply.iter().all(|t| same_key(t) || matches!(t.what, What::Key(_)) && route.contains(t))
            {
                continue;
            }
            // Don't block unrelated edits to a profile with a pre-existing overlap.
            let old = original.get_or_init(|| Config::parse(&before.text()).0);
            if old.lookup(&old.chain(base.id, false), key) == Some(route)
                && old.lookup(&old.with_layer(Vec::new(), "talk"), key) == Some(reply)
            {
                continue;
            }
            let answers = reply.iter().any(|t| matches!(&t.what, What::Action(n, _, _)
                if matches!(n.as_str(), "INTERACT_LOCKON_POS" | "INTERACT_LOCKON_NEG" | "INTERACT_POS" | "INTERACT_NEG")));
            return Err(tr(if answers { "Use different keys to open a conversation and reply." }
                else { "The Talking layer would override this binding. Choose another key." }).into());
        }
    }
    Ok(())
}

/// Swaps what two keys do in a state (everything visible there moves across); onto a free key it
/// is a move.
pub fn swap_keys(doc: &Doc, state_id: &str, a: &str, b: &str) -> OpResult {
    let (d, notes) = swap_bindings(doc, state_id, a, b)?;
    check_reply_keys(doc, &d, st(state_id)?)?;
    Ok((d, notes))
}

// Reset also reconstructs swaps made by older editors, including ones
// we would no longer let a player create.
fn swap_bindings(doc: &Doc, state_id: &str, a: &str, b: &str) -> OpResult {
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
    // No parking key on a simple move; preserve even pre-existing unused F24 masks verbatim.
    if ca.is_empty() || cb.is_empty() {
        let (from,to,controls) = if cb.is_empty() { (&a,&b,&ca) } else { (&b,&a,&cb) };
        let mut d=doc.clone(); let mut notes=Vec::new();
        for c in controls { let cur=current(&d,state,c,from); let (next,n)=move_control(&d,state_id,&cur,from,to)?; d=next; notes.extend(n); }
        return Ok((d,notes));
    }
    // F24 is commonly free, but a user may already bind it. Never borrow an occupied or aliased key.
    let m=Model::build(doc);
    let reserved=m.legacy_keys();
    let tmp=(1..=24).rev().map(|i| format!("F{i}")).find(|k| !key_eq(k,&a) && !key_eq(k,&b) && !reserved.contains(k) &&
        !m.native.iter().any(|n| key_eq(&n.key,k)) && !m.options.values().any(|o| key_eq(&o.value,k)) &&
        !m.sections.iter().flat_map(|s| &s.binds).any(|l| key_eq(&l.key,k) || l.words.iter().any(|w|alias_target(w).is_some_and(|t|key_eq(&t,k)))) &&
        !m.groups.values().flat_map(|g| &g.words).any(|w| alias_target(w).is_some_and(|t|key_eq(&t,k))))
        .ok_or(tr("No unused function key is available for a safe swap; neither binding was changed."))?;
    let tmp=tmp.as_str();
    let mut d = doc.clone();
    let mut notes = Vec::new();
    for c in &ca {
        let cur = current(&d, state, c, &a);
        d = move_control(&d, state_id, &cur, &a, tmp)?.0;
    }
    for c in &cb {
        let cur = current(&d, state, c, &b);
        let (d2, n) = move_control(&d, state_id, &cur, &b, &a)?;
        d = d2;
        notes.extend(n);
    }
    for c in &ca {
        let cur = current(&d, state, c, tmp);
        let (d2, n) = move_control(&d, state_id, &cur, tmp, &b)?;
        d = d2;
        notes.extend(n);
    }
    notes.retain(|n| !n.contains(tmp));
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
    let own = state.edit_section(&m);
    check_legacy_routes(&m, &control.words)?;
    let parent_has = fallback_binds(&m, state, &k);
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
            if let Some((alias, _)) = dedicated_route(doc, state, &k, row) {
                // Remove this physical edge only; a separately listed native action is a
                // separate row, and the same internal key may be used by another state.
                return remove_row(doc, state_id, &k, &alias);
            }
            let users = Model::build(doc).sections.iter().flat_map(|s| &s.binds).filter(|b| b.words.iter().any(|w| alias_target(w).is_some_and(|t| t == *hk))).count();
            let (d, mut notes) = clear_native_words(doc, hk, std::slice::from_ref(a))?;
            if users > 1 {
                notes.push(tr_format!("{} is on the hidden key {hk}, so it leaves the {users} lines that press it", prettify(a), hk = hk, users = users));
            }
            Ok((d, notes))
        }
        (RowSrc::Line { section, words, .. }, _) => {
            let m = Model::build(doc);
            let own = state.edit_section(&m);
            check_legacy_routes(&m, words)?;
            let line_words = m.section(section).and_then(|s| s.binds.iter().rev().find(|b| key_eq(&b.key, &k)))
                .map(|b| b.words.clone()).unwrap_or_default();
            let keep: Vec<String> = line_words.iter().filter(|w| !words.contains(w)).cloned().collect();
            if keep.is_empty() {
                // Nothing left: the key does nothing here.
                if section == own && !fallback_binds(&m, state, &k) {
                    return remove_bind(doc, own, &k);
                }
                return set_bind(doc, own, &k, "");
            }
            set_bind(doc, own, &k, &keep.join(" "))
        }
        _ => Ok((doc.clone(), Vec::new())),
    }
}

/// A one-action internal key is a second input route, not the binding to remove from every
/// state. Route edits keep the helper intact, including each alias word's press timing.
fn dedicated_route(doc: &Doc, state: &'static State, key: &str, row: &Row) -> Option<(Row, bool)> {
    let RowKind::Action(action) = &row.kind else { return None };
    let m = Model::build(doc);
    let key = canon_key(key)?;
    let view = state_view(&m, state);
    let control = view.keys.get(&key)?.controls.iter().find(|c| c.src == Src::Section)?;
    let paired = m.native.iter().any(|n| !n.generated && n.key == key
        && n.words.iter().any(|w| action_of(w).as_ref() == Some(action)));
    let words: Vec<_> = control.words.iter().filter(|word| {
        let Some(helper) = alias_target(word) else { return false };
        if !super::keys::is_internal_key(&helper) { return false; }
        match &row.src {
            RowSrc::Hidden { key } if key == &helper => {}
            RowSrc::Native if paired => {}
            _ => return false,
        }
        let mut actions = m.native.iter().filter(|n| n.key == helper).flat_map(|n| &n.words).peekable();
        actions.peek().is_some() && actions.all(|w| action_of(w).as_ref() == Some(action))
    }).cloned().collect();
    if words.is_empty() { return None; }
    let line = RowSrc::Line { section: control.section.clone()?, inherited: control.inherited, words };
    Some((Row { src: line, ..row.clone() }, paired))
}

/// Moves one row of the key panel from `from` to `to` in a state. A section word keeps its timing;
/// a dedicated internal-key route stays a route, rather than becoming a plain action.
pub fn move_row(doc: &Doc, state_id: &str, from: &str, row: &Row, to: &str) -> OpResult {
    let state = st(state_id)?;
    let Some(to) = canon_key(to) else { return Ok((doc.clone(), vec![tr_format!("\"{to}\" is not a key the game knows", to = to)])) };
    if key_eq(from, &to) {
        return Ok((doc.clone(), Vec::new()));
    }
    if let (RowKind::Action(action), Some((alias, paired))) = (&row.kind, dedicated_route(doc, state, from, row)) {
        let RowSrc::Line { words, .. } = &alias.src else { unreachable!() };
        let (d, mut notes) = remove_row(doc, state_id, from, &alias)?;
        let (d, more) = append_words(&d, state, &to, words)?;
        notes.extend(more);
        if !paired { return Ok((d, notes)); }
        let (d, more, _) = move_native_words(&d, from, &to, std::slice::from_ref(action))?;
        notes.extend(more);
        return Ok((d, notes));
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
    let m = Model::build(doc);
    let own = st.edit_section(&m);
    if m.section(own).is_none() {
        return Err(tr_format!("this file has no [{own}] section", own = own));
    }
    radio_destination(&m, add, key)?;
    let mut words = st.effective_bind(&m, key).map(|b| b.words.clone()).unwrap_or_default();
    let mut notes = Vec::new();
    for w in add {
        if words.iter().any(|x| x.eq_ignore_ascii_case(w)) {
            notes.push(tr_format!("{} already does that here", key_label(key)));
            continue;
        }
        words.push(w.clone());
    }
    let (d, n) = set_bind(doc, own, key, &words.join(" "))?;
    check_reply_keys(doc, &d, st)?;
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

/// A paired action has a visible native source and a dedicated helper. A reset of the
/// visible source must preserve the helper and cannot use the page's action filter alone.
fn paired_helpers(m: &Model, state: &State, physical: &str) -> BTreeMap<String, String> {
    let mut pairs = BTreeMap::new();
    if let Some(bind) = state.effective_bind(m, physical) {
        for helper in bind.words.iter().filter_map(|w| alias_target(w)).filter(|h| super::keys::is_internal_key(h)) {
            let mut words = m.native.iter().filter(|n| n.key == helper).flat_map(|n| &n.words);
            let Some(action) = words.next().and_then(|w| action_of(w)) else { continue };
            if words.all(|w| action_of(w).as_ref() == Some(&action))
                && m.native.iter().any(|n| !n.generated && n.key == physical && n.words.iter().any(|w| action_of(w).as_ref() == Some(&action))) {
                pairs.insert(action, helper);
            }
        }
    }
    pairs
}

// Moving an inherited binding appends a mask followed by a copy in this section.
// Only remove that exact pair when the parent still supplies the default action.
fn inherited_move_copy(d: &Doc, m: &Model, dm: &Model, state: &State, key: &str, mask: usize) -> Option<usize> {
    let want = state.effective_bind(dm, key)?;
    if want.words.is_empty() || d.lines[mask].raw != format_bind(key, "") {
        return None;
    }
    let parent = state.section_order(m).iter().skip(1).find_map(|name| {
        m.section(name)?.binds.iter().rev().find(|b| b.key == key)
    })?;
    if parent.words != want.words {
        return None;
    }
    let section = m.section(state.edit_section(m))?;
    let mut copies = section.binds.iter().filter(|b| b.words == want.words);
    let copy = copies.next()?;
    (copy.idx == mask + 1 && copies.next().is_none()
        && !fallback_binds(m, state, &copy.key) && state.effective_bind(dm, &copy.key).is_none()
        && d.lines[copy.idx].raw == format_bind(&copy.key, &want.words.join(" "))).then_some(copy.idx)
}

/// Removing one row of the on-foot interaction group edits its shared
/// native line. The visible key still has exactly the same timed aliases.
/// Restore only a missing group member and its unambiguous on-foot move.
fn reset_interactions(d: &mut Doc, m: &Model, dm: &Model, state: &State, key: &str) -> Result<bool, String> {
    if state.id != "foot" { return Ok(false); }
    let Some(bind) = dm.section("foot").and_then(|s| s.binds.iter().rev().find(|b| b.key == key)) else { return Ok(false) };
    let Some(group) = control_by_id("interact") else { return Ok(false) };
    let Some(want) = dm.native.iter().find(|n| !n.generated && n.words == group.words
        && super::keys::is_internal_key(&n.key)
        && bind.words.iter().any(|w| alias_target(w).as_ref() == Some(&n.key))) else { return Ok(false) };
    let uses = |w: &String| alias_target(w).as_ref() == Some(&want.key);
    if !m.section("foot").and_then(|s| s.binds.iter().rev().find(|b| b.key == key))
        .is_some_and(|b| b.words.iter().any(uses)) { return Ok(false); }
    let conflict = || tr("This interaction has a custom binding. Remove the separate action before resetting this key.").to_owned();
    let Some(cur) = m.native.iter().find(|n| !n.generated && n.key == want.key) else { return Err(conflict()) };
    let missing: BTreeSet<_> = want.words.iter().filter(|w| !cur.words.contains(w)).map(String::as_str).collect();
    if missing.is_empty() { return Ok(false); }
    let missing_word = |word: &String| {
        action_of(word).and_then(|a| super::actions::find(&a)).filter(|a| missing.contains(a.name.as_str()))
    };
    if cur.words.iter().ne(want.words.iter().filter(|w| !missing.contains(w.as_str())))
        || m.native.iter().flat_map(|n| &n.words).any(|w| missing_word(w).is_some())
    {
        return Err(conflict());
    }
    let mut copies = BTreeMap::new();
    for section in &m.sections {
        for b in &section.binds {
            let words = m.expand_words(&b.words);
            if words.iter().any(uses) && !dm.section(&section.name).is_some_and(|s| {
                s.binds.iter().any(|old| old.key == b.key && old.words.iter().any(uses))
            }) {
                return Err(conflict());
            }
            for action in words.iter().filter_map(missing_word) {
                if section.name != "foot" || b.key == key || d.lines[b.idx].raw != format_bind(&b.key, &action.name)
                    || fallback_binds(m, state, &b.key) || state.effective_bind(dm, &b.key).is_some()
                    || copies.insert(action.index, b.idx).is_some()
                {
                    return Err(conflict());
                }
            }
        }
    }
    d.edit_bind(cur.idx, None, Some(&want.words.join(" ")))?;
    d.remove_lines(&copies.into_values().collect::<Vec<_>>());
    Ok(true)
}

/// An inherited opener can have a local mask and copy. A mixed or annotated
/// binding may be a personal shortcut. Only reset an unambiguous move.
fn check_radio_reset(d: &Doc, m: &Model, dm: &Model, state: &State, key: &str) -> Result<(), String> {
    let Some(want) = state.effective_bind(dm, key).filter(|b| super::model::radio_menu_pair(m, &b.words).is_some()) else { return Ok(()) };
    if state.effective_bind(m, key).is_some_and(|b| b.words == want.words) { return Ok(()); }
    let own = state.edit_section(m);
    let local = |model: &Model| model.section(own).and_then(|s| s.binds.iter().rev().find(|b| b.key == key)).map(|b| b.idx);
    let inherited = local(dm).is_none();
    let copy = if inherited {
        let Some(mask) = local(m) else {
            return Err(tr("This radio binding is shared. Move the radio menu in this layout to keep the other layouts unchanged.").into());
        };
        let order = state.section_order(m);
        let parent = order.iter().skip(1).find_map(|n| m.section(n)?.binds.iter().rev().find(|b| b.key == key));
        if parent.is_none_or(|b| b.words != want.words) { return Ok(()); }
        inherited_move_copy(d, m, dm, state, key, mask)
    } else { None };
    let mut seen = false;
    for b in m.section(own).into_iter().flat_map(|s| &s.binds) {
        if b.key == key || super::model::radio_menu_pair(m, &b.words).is_none()
            || state.effective_bind(dm, &b.key).is_some_and(|v| v.words == b.words) { continue; }
        let exact = if inherited { copy == Some(b.idx) } else {
            b.words == want.words && !fallback_binds(m, state, &b.key)
                && state.effective_bind(dm, &b.key).is_none()
                && d.lines[b.idx].raw == format_bind(&b.key, &want.words.join(" "))
        };
        if seen || !exact {
            return Err(tr("Another key opens the radio menu. Move the menu back or remove that row before resetting this key.").into());
        }
        seen = true;
    }
    Ok(())
}

/// Only undo the local pair written by a whole-key swap. In particular,
/// the vehicle view can hide an inherited lockpicking action, and a mask
/// on a passenger's steering key must survive the round trip.
fn reset_reply_copy(d: &mut Doc, default: &Doc, m: &Model, dm: &Model, state: &State, key: &str) -> Result<bool, String> {
    if !state.classes.contains(&"vehicle") || state.sections.len() != 1 { return Ok(false); }
    let own = state.edit_section(m);
    let (Some(sec), Some(stock)) = (m.section(own), dm.section(own)) else { return Ok(false) };
    let opens = |model: &Model, words: &[String]| model.expand_words(words).iter()
        .any(|w| super::model::strip_timing(w).eq_ignore_ascii_case("layer:talk"));
    let Some(from) = sec.binds.iter().find(|b| {
        state.effective_bind(dm, &b.key).is_some_and(|s| opens(dm, &s.words))
    }) else { return Ok(false) };
    if stock.binds.iter().any(|b| b.key == from.key) { return Ok(false); }
    let mut copies = sec.binds.iter().filter(|b| b.key != from.key && opens(m, &b.words));
    let Some(to) = copies.next() else { return Ok(false) };
    if key != from.key && key != to.key { return Ok(false); }
    let conflict = || tr("This interaction has a custom binding. Remove the separate action before resetting this key.").to_owned();
    let lock = |model: &Model, k: &str| {
        let mut keys = model.native.iter().filter(|n| n.words.iter().any(|w| {
            super::actions::find(w).is_some_and(|a| a.name == "INTERACT_LOCKON_VEH")
        }));
        keys.next().is_some_and(|n| n.key == k) && keys.next().is_none()
    };
    if lock(m, &from.key) && inherited_move_copy(d, m, dm, state, &from.key, from.idx) == Some(to.idx) {
        return Ok(false);
    }
    let mut locals = stock.binds.iter().filter(|b| b.key == to.key);
    let local = locals.next();
    if copies.next().is_some() || locals.next().is_some() || !lock(dm, &from.key) || !lock(m, &to.key)
        || sec.binds.iter().filter(|b| b.key == from.key || b.key == to.key).count() != 2
        || (local.is_none() && from.idx.abs_diff(to.idx) != 1)
    {
        return Err(conflict());
    }
    let example = swap_bindings(default, state.id, &from.key, &to.key)?.0;
    let shown = Model::build(&example);
    let order = state.section_order(m);
    for b in [from, to] {
        let row = shown.section(own).and_then(|s| s.binds.iter().find(|e| e.key == b.key)).ok_or_else(conflict)?;
        let parent = order.iter().skip(1).find_map(|name| {
            m.section(name)?.binds.iter().rev().find(|v| v.key == b.key)
        });
        let inherited = b.idx == from.idx || local.is_none();
        if d.lines[b.idx].raw != example.lines[row.idx].raw
            || inherited && parent.map(|v| &v.words) != state.effective_bind(dm, &b.key).map(|v| &v.words)
        {
            return Err(conflict());
        }
    }
    // Put back only the native lines borrowed from the other key. Resetting
    // that entire key here could erase unrelated edits made after the swap.
    let peer = if key == from.key { to } else { from };
    let borrowed = |w: &String| shown.native.iter().any(|s| s.key == key && s.words.contains(w))
        && !dm.native.iter().any(|s| s.key == key && s.words.contains(w));
    for n in m.native.iter().filter(|n| n.key == key && n.words.iter().any(borrowed)) {
        if !n.words.iter().all(borrowed)
            || !shown.native.iter().any(|e| e.key == key && example.lines[e.idx].raw == d.lines[n.idx].raw)
        {
            return Err(conflict());
        }
        d.edit_bind(n.idx, Some(&peer.key), None)?;
    }
    if let Some(b) = local.filter(|_| key == from.key) {
        d.set_line(peer.idx, default.lines[b.idx].raw.clone());
    } else {
        d.remove_lines(&[peer.idx]);
    }
    Ok(true)
}

/// A shoulder or sight row moved onto an occupied key leaves an empty
/// override and an appended alias. Only undo that exact pair of edits.
fn reset_aim_copy(d: &mut Doc, default: &Doc, m: &Model, dm: &Model, state: &State, key: &str) -> Result<bool, String> {
    use super::doc::rebuild_bind;
    if state.id != "aim" { return Ok(false); }
    let (Some(sec), Some(stock)) = (m.section("aim"), dm.section("aim")) else { return Ok(false) };
    let Some(source) = stock.binds.iter().rev().find(|b| b.key == key) else { return Ok(false) };
    let [word] = source.words.as_slice() else { return Ok(false) };
    let Some(helper) = alias_target(word).filter(|k| super::keys::is_internal_key(k)) else { return Ok(false) };
    let native = |model: &Model| model.native.iter().filter(|n| n.key == helper).flat_map(|n| n.words.clone()).collect::<Vec<_>>();
    let actions = native(dm);
    if !matches!(actions.as_slice(), [a] if matches!(a.as_str(), "SWITCH_SHOULDER" | "ACCURATE_AIM")) { return Ok(false); }
    let current: Vec<_> = sec.binds.iter().filter(|b| b.key == key).collect();
    if matches!(current.as_slice(), [b] if b.words == source.words) { return Ok(false); }

    let conflict = || tr("Another key has a custom aiming binding. Move it back or remove that row before resetting this key.").to_owned();
    let from = default.bind_at(source.idx).ok_or_else(conflict)?;
    let uses = |model: &Model, words: &[String]| model.expand_words(words).into_iter()
        .filter(|w| alias_target(w).as_ref() == Some(&helper)).collect::<Vec<_>>();
    let mut copy = None;
    for b in sec.binds.iter().filter(|b| b.key != key) {
        let aliases = uses(m, &b.words);
        if aliases.is_empty() { continue; }
        let old = stock.binds.iter().rev().find(|old| old.key == b.key);
        // The wheel's tap to the sight key is already in the default.
        if old.is_some_and(|old| uses(dm, &old.words) == aliases) { continue; }
        if copy.is_some() || sec.binds.iter().filter(|other| other.key == b.key).count() != 1 || native(m) != actions {
            return Err(conflict());
        }
        copy = Some((b, old));
    }
    let Some((b, old)) = copy else { return Ok(false) };
    let raw = &d.lines[b.idx].raw;
    // Plain copies and whole-key renames are handled by the usual reset.
    if b.words == source.words && (*raw == format_bind(&b.key, word) || *raw == rebuild_bind(from, Some(&b.key), None)) {
        return Ok(false);
    }
    if !matches!(current.as_slice(), [s] if d.lines[s.idx].raw == rebuild_bind(from, None, Some(""))) {
        return Err(conflict());
    }
    let dest = state.effective_bind(dm, &b.key).ok_or_else(conflict)?;
    let expected = dest.words.iter().chain([word]).map(String::as_str).collect::<Vec<_>>().join(" ");
    if let Some(local) = old {
        let to = default.bind_at(local.idx).ok_or_else(conflict)?;
        if *raw != rebuild_bind(to, None, Some(&expected)) { return Err(conflict()); }
        d.set_line(b.idx, default.lines[local.idx].raw.clone());
    } else {
        // An inherited line was copied locally. Removing it is safe only
        // when the same words will still come from the parent.
        if *raw != format_bind(&b.key, &expected) { return Err(conflict()); }
        d.remove_lines(&[b.idx]);
        if state.effective_bind(&Model::build(d), &b.key).is_none_or(|p| p.words != dest.words) {
            return Err(conflict());
        }
    }
    Ok(true)
}

/// A row move can split the pickup tap off an interaction key. A reset
/// restores the whole line, so the usual whole-line match misses this copy.
fn split_pickup_copy(d: &Doc, m: &Model, dm: &Model, state: &State, key: &str) -> Result<Option<usize>, String> {
    let own = state.edit_section(m);
    if state.id != "foot" { return Ok(None); }
    let Some(want) = dm.section(own).and_then(|s| s.binds.iter().rev().find(|b| b.key == key)) else { return Ok(None) };
    let Some(slot) = dm.native.iter().find(|n| !n.generated && n.words == ["PICKUP"]
        && super::keys::is_internal_key(&n.key)) else { return Ok(None) };
    let uses = |w: &String| alias_target(w).as_ref() == Some(&slot.key);
    let Some(word) = want.words.iter().find(|w| uses(w) && w.starts_with("short")) else { return Ok(None) };
    let now = state.effective_bind(m, key);
    if now.is_some_and(|b| b.words == want.words) { return Ok(None); }
    let split = now.is_some_and(|b| b.words.iter().eq(want.words.iter().filter(|w| !uses(w))));
    let moved = if split { word.clone() } else { want.words.join(" ") };

    let mut copy = None;
    for other in m.keys_seen.iter().filter(|k| k.as_str() != key) {
        let Some(b) = state.effective_bind(m, other) else { continue };
        if !m.expand_words(&b.words).iter().any(uses) { continue; }
        if copy.is_some() || d.lines[b.idx].raw != format_bind(other, &moved)
            || fallback_binds(m, state, other) || state.effective_bind(dm, other).is_some()
            || !m.native.iter().filter(|n| n.key == slot.key).flat_map(|n| &n.words).eq(&slot.words)
        {
            return Err(tr("Another key has a custom pickup binding. Move it back or remove that row before resetting this key.").into());
        }
        copy = Some(b.idx);
    }
    Ok(copy)
}

/// Puts one key back to what the default does with it in this state.
pub fn reset_key(doc: &Doc, default: &Doc, state_id: &str, key: &str) -> OpResult {
    let state = st(state_id)?;
    let k = canon_key(key).ok_or_else(|| tr_format!("\"{key}\" is not a key the game knows", key = key))?;
    let dm = Model::build(default);
    let mut d = doc.clone();
    let mut m = Model::build(&d);
    let old_extra = menu_extra_key(&m).map(str::to_owned);
    super::vehicle::check_reset(&d, &m, &dm, state_id, &k)?;
    if reset_reply_copy(&mut d, default, &m, &dm, state, &k)? {
        m = Model::build(&d);
    }
    check_radio_reset(&d, &m, &dm, state, &k)?;
    if reset_aim_copy(&mut d, default, &m, &dm, state, &k)? {
        m = Model::build(&d);
    }
    if let Some(idx) = split_pickup_copy(&d, &m, &dm, state, &k)? {
        d.remove_lines(&[idx]);
        m = Model::build(&d);
    }
    for model in [&m, &dm] {
        if let Some(b) = state.effective_bind(model, &k) {
            check_legacy_routes(&m, &b.words)?;
        }
    }
    let default_pairs = paired_helpers(&dm, state, &k);
    let current_pairs = paired_helpers(&m, state, &k);
    // A local binding or mask belongs to this page. Resetting it must not
    // also reset the same key in [vehicle] or [common] for every other page.
    let own = state.edit_section(&m);
    let local = |model: &Model| model.section(own).is_some_and(|s| s.binds.iter().any(|b| b.key == k));
    let order = if own != *state.sections.last().unwrap() || local(&m) || local(&dm) {
        vec![own.to_owned()]
    } else {
        state.section_order(&m)
    };
    if reset_interactions(&mut d, &m, &dm, state, &k)? {
        m = Model::build(&d);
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
        let mut cur_idx: Vec<usize> = cur.iter().map(|b| b.idx).collect();
        if name == own && def.is_empty() && cur.len() == 1 {
            if let Some(copy) = inherited_move_copy(&d, &m, &dm, state, &k, cur[0].idx) {
                cur_idx.push(copy);
            }
        }
        let def_raw: Vec<String> = def.iter().map(|b| default.lines[b.idx].raw.clone()).collect();
        let def_words: Vec<String> = def.iter().map(|b| sig(&b.words)).collect();
        d.remove_lines(&cur_idx);
        if !def_raw.is_empty() {
            let at = end_of_section(&d, name).unwrap_or(d.lines.len());
            d.insert_lines(at, &def_raw);
        }
        m = Model::build(&d);
        // Remove moved copies of restored bindings. Empty lines only mask their
        // own keys, so clearing one of those can restore an unrelated action.
        for w in def_words.iter().filter(|w| !w.is_empty()) {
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
    let class_ok = |w: &str, ctx: &'static str| {
        let action = norm(w).unwrap_or_default();
        default_pairs.contains_key(&action) || current_pairs.contains_key(&action)
            || state.classes.contains(&native_class(&action, ctx))
    };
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
                m.native.iter().find(|c| m.native_active(c.idx) && &d.lines[c.idx].raw == want).map(|c| c.idx + 1)
            })
            .or_else(|| m.native.iter().rfind(|c| m.native_active(c.idx) && c.ctx == n.ctx && c.generated == n.generated).map(|c| c.idx + 1))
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
    let restored: BTreeSet<String> = want.iter().filter_map(|w| norm(w)).filter(|action| {
        def_keys.get(action).is_some_and(|keys| keys.len() == 1 || (default_pairs.contains_key(action)
            && keys.iter().filter(|key| !super::keys::is_internal_key(key)).count() == 1))
    }).collect();
    m = Model::build(&d);
    let mut gone = Vec::new();
    let mut extra_edges = BTreeSet::new();
    let mut others: Vec<_> = m.native.iter().filter(|n| n.key != k).cloned().collect();
    others.sort_by_key(|n| std::cmp::Reverse(n.idx));
    for n in &others {
        let keep: Vec<&String> = n.words.iter().filter(|w| {
            let Some(action) = norm(w) else { return true };
            if !restored.contains(&action) || def_keys[&action].contains(&n.key) { return true; }
            if let Some(helper) = default_pairs.get(&action) {
                extra_edges.insert((n.key.clone(), helper.clone()));
            }
            false
        }).collect();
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
    // Remove the moved alias only in this state's edited section. Never delete the
    // helper's native line, another action on the same key, or an alias present in the default.
    for (physical, helper) in extra_edges {
        let was_default = dm.section(own).and_then(|s| s.binds.iter().rev().find(|b| b.key == physical));
        if was_default.is_some_and(|b| b.words.iter().any(|w| alias_target(w).as_ref() == Some(&helper))) { continue; }
        let m = Model::build(&d);
        let Some(bind) = m.section(own).and_then(|s| s.binds.iter().rev().find(|b| b.key == physical)) else { continue };
        let keep: Vec<_> = bind.words.iter().filter(|w| alias_target(w).as_ref() != Some(&helper)).collect();
        if keep.len() == bind.words.len() { continue; }
        d = if keep.is_empty() && was_default.is_none() {
            remove_bind(&d, own, &physical)?.0
        } else {
            set_bind(&d, own, &physical, &join(&keep))?.0
        };
    }
    if let Some(old) = old_extra {
        let m = Model::build(&d);
        if let Some(new) = menu_extra_key(&m).filter(|&k| k != old) {
            if let Some(idx) = menu_shortcut(&d, &m, &old) {
                d.edit_bind(idx, None, Some(&format!("key:{new}")))?;
            }
        }
    }
    // [options] keys: one that is on this key in either file goes back to the default's key
    for (name, _, _) in KEY_OPTIONS.iter().filter(|(n, _, _)| key_option_in(n, state)) {
        let m = Model::build(&d);
        let cur = m.option(name).and_then(canon_key);
        let want = dm.option(name).and_then(canon_key);
        if cur != want && (cur.as_deref() == Some(k.as_str()) || want.as_deref() == Some(k.as_str())) {
            d = set_option(&d, "options", name, dm.option(name).unwrap_or(""))?.0;
        }
    }
    check_reply_keys(doc, &d, state)?;
    super::swap::check_legacy(doc, &d, Some((&k, &want)))?;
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

    fn rows_of(d: &Doc, st: &str, key: &str) -> Vec<Row> {
        let m = Model::build(d);
        let v = state_view(&m, state(st).unwrap());
        v.keys.get(key).map(|slot| super::super::model::key_rows(&m, slot)).unwrap_or_default()
    }
    fn route(d: &Doc, state_id:&str, key:&str) -> Vec<String> {
        let m=Model::build(d);
        let v=state_view(&m,state(state_id).unwrap());
        v.keys.get(key).and_then(|x|x.controls.iter().find(|c|c.src==Src::Section))
            .map(|c|c.words.clone()).unwrap_or_default()
    }

    #[test]
    fn legacy_conflicts_are_checked_even_if_reset_would_restore_the_same_visible_line() {
        let stock = Doc::parse("[native]\nK = JUMP\n[foot]\n");
        for anchor in ["", "[native]\nP = COVER\n"] {
            let text = format!("[native]\nK = JUMP # old\n[options]\nkeybind = JUMP:O\n{anchor}[foot]\nK = RELOAD\n");
            let d = Doc::parse(&text);
            assert!(reset_key(&d, &stock, "foot", "K").is_err());
            assert_eq!(d.text(), text);
        }
    }

    #[test]
    fn a_move_leaves_the_alias_of_a_separate_legacy_action_alone() {
        let text = "[options]\nkeybind = GAME_MENU_ACCEPT:Space\n[native]\nSpace = JUMP\n[menu : -]\nEnter = key:Space\n";
        let d = Doc::parse(text);
        let moved = move_word(&d, "Space", "O", "JUMP").unwrap().0;
        assert_eq!(moved.text(), text.replace("Space = JUMP", "O = JUMP"));
    }

    #[test]
    fn a_masked_hidden_assignment_cannot_silently_edit_another_action() {
        let text = "[native]\nF17 = JUMP\n[options]\nkeybind = RELOAD:F17\n[foot]\nK = key:F17\n";
        let d = Doc::parse(text);
        let row = rows_of(&d, "foot", "K").into_iter().find(|r| r.kind == RowKind::Action("JUMP".into())).unwrap();
        assert!(move_row(&d, "foot", "K", &row, "O").is_err());
        assert!(remove_row(&d, "foot", "K", &row).is_err());
        assert!(swap_keys(&d, "foot", "K", "O").is_err());
        assert!(clear_key(&d, "foot", "K").is_err());
        assert_eq!(d.text(), text);
    }

    #[test]
    fn a_new_assignment_uses_the_active_native_section() {
        let text = "[native]\nO = RELOAD # older\n[options]\nkeybind = SWITCH_CHARACTER:F24\n[native]\nK = JUMP\n";
        let d = Doc::parse(text);
        let assigned = add_action(&d, "foot", "O", "JUMP", AddTo::Native).unwrap().0;
        assert!(assigned.text().starts_with("[native]\nO = RELOAD # older\n[options]\n"));
        let load = |doc: &Doc| crate::config::Config::parse(&doc.text()).0.keybind;
        let active = |key: &str| vec![
            ("SWITCH_CHARACTER".to_string(), crate::config::key_code("F24").unwrap()),
            ("JUMP".to_string(), crate::config::key_code(key).unwrap()),
        ];
        assert_eq!(load(&assigned), active("O"));
        let reset = reset_key(&assigned, &d, "foot", "K").unwrap().0;
        assert_eq!(load(&reset), active("K"));
        assert_eq!(d.text(), text);
    }

    #[test]
    fn a_legacy_source_must_not_override_the_edited_action() {
        let text = "[native]\nSpace = JUMP\n[options]\nkeybind = JUMP:Space\n";
        let d = Doc::parse(text);
        assert!(move_word(&d, "Space", "O", "JUMP").is_err());
        assert!(swap_keys(&d, "foot", "Space", "O").is_err());
        assert!(add_action(&d, "foot", "O", "JUMP", AddTo::Native).is_err());
        assert!(clear_key(&d, "foot", "Space").is_err());
        let custom = Doc::parse(&text.replace("Space", "F11"));
        assert!(reset_key(&custom, &d, "foot", "Space").is_err());
        let masked = Doc::parse(&text.replace("JUMP:Space", "JUMP:F11"));
        assert!(add_action(&masked, "foot", "Space", "JUMP", AddTo::Native).is_err());
        assert_eq!(d.text(), text);
    }

    #[test]
    fn an_independent_legacy_assignment_allows_moves_and_stays_off_the_swap_key() {
        let text = "[options]\nkeybind = JUMP:F24\n[native]\nK = COVER\nL = ENTER\n";
        let d = Doc::parse(text);
        let moved = swap_keys(&d, "foot", "K", "L").unwrap().0;
        let names = crate::config::Config::parse(&moved.text()).0.keybind;
        for (act, key) in [("COVER", "L"), ("ENTER", "K"), ("JUMP", "F24")] {
            assert!(names.iter().any(|(a, k)| a == act && *k == crate::config::key_code(key).unwrap()));
        }
        assert!(add_action(&d, "foot", "O", "JUMP", AddTo::Native).is_err());
        let d = Doc::parse("[native]\nU = AIM\n[options]\nkeybind = AIM:V\n[native]\nK = COVER\n");
        assert!(move_word(&d, "K", "O", "COVER").is_ok());
    }

    #[test]
    fn the_menu_shortcut_follows_the_extra_option_across_radar_moves() {
        let original = def();
        let check = |d: &Doc, key: &str| {
            assert!(native_line(d, key, "GAME_MENU_EXTRA_OPTION").is_some());
            assert_eq!(route(d, "menu", "Tab"), [format!("key:{key}")]);
        };
        for menu_first in [true, false] {
            let mut d = original.clone();
            let mut edits = [("menu", "Y", "Z"), ("foot", "Z", "Y")];
            if !menu_first { edits.reverse(); }
            let mut extra = "Y";
            for (page, from, to) in edits {
                d = Doc::parse(&swap_keys(&d, page, from, to).unwrap().0.text());
                if page == "menu" { extra = to; }
                check(&d, extra);
            }
            assert!(native_line(&d, "Y", "REVEAL_HUD").is_some());
            let reset = reset_key(&d, &original, "menu", "Y").unwrap().0;
            check(&reset, "Y");
            assert!(native_line(&reset, "Y", "REVEAL_HUD").is_some());
        }
        let first = swap_keys(&original, "foot", "Z", "Y").unwrap().0;
        let back = swap_keys(&first, "foot", "Y", "Z").unwrap().0;
        assert_eq!(back.text(), original.text());
    }

    #[test]
    fn menu_shortcut_uses_the_configured_keys_and_preserves_custom_routes() {
        let original = Doc::parse("[native]\n# menu\nK = GAME_MENU_EXTRA_OPTION\n# foot\nK = REVEAL_HUD\n[menu : -]\nTab = key:K  # dormant\nH = key:k  # my shortcut\nTab = key:F13\nJ = hold:key:K key:F21\n[foot]\nL = key:K\n");
        let moved = move_word(&original, "K", "P", "GAME_MENU_EXTRA_OPTION").unwrap().0;
        assert_eq!(moved.text(), original.text().replace("K = GAME_MENU", "P = GAME_MENU").replace("H = key:k", "H = key:P"));
        let reset = reset_key(&moved, &original, "menu", "K").unwrap().0;
        assert!(reset.text().contains("Tab = key:K  # dormant"));
        assert_eq!(route(&reset, "menu", "H"), ["key:K"]);
        assert_eq!(route(&reset, "menu", "Tab"), ["key:F13"]);
        assert_eq!(route(&reset, "menu", "J"), ["hold:key:K", "key:F21"]);
        assert_eq!(route(&reset, "foot", "L"), ["key:K"]);
    }

    #[test]
    fn menu_shortcut_group_is_updated_only_when_private_and_unambiguous() {
        let original = "[native]\n# menu\nY = GAME_MENU_EXTRA_OPTION\n[groups]\n@Option = key:y  # extra\n[menu : -]\nTab = @OPTION\n";
        let move_it = |s: &str| move_word(&Doc::parse(s), "Y", "Z", "GAME_MENU_EXTRA_OPTION").unwrap().0;
        let moved = move_it(original);
        assert_eq!(moved.text(), original.replace("Y = GAME", "Z = GAME").replace("key:y", "key:Z"));
        let reset = reset_key(&moved, &Doc::parse(original), "menu", "Y").unwrap().0;
        assert!(reset.text().contains("@Option = key:Y  # extra"));
        assert_eq!(route(&reset, "menu", "Tab"), ["@OPTION"]);
        for other in [
            "[foot]\nG = tap:@option\n",
            "[groups]\n@Option = key:y\n",
            "[groups]\n@Reused = @Option\n",
            "[menu : -]\nTab = key:F13\n",
        ] {
            let ini = format!("{original}{other}");
            assert_eq!(move_it(&ini).text(), ini.replace("Y = GAME", "Z = GAME"));
        }
    }

    #[test]
    fn a_direct_rear_view_binding_replaces_its_stock_foot_shortcut_in_either_order() {
        let original = def();
        for look_first in [true, false] {
            for way in ["row", "control", "picker"] {
                let mut d = original.clone();
                let mut moves = [("LOOK_BEHIND", "C", "Mouse3"), ("DUCK", "LCtrl", "C")];
                if !look_first { moves.reverse(); }
                for (action, from, to) in moves {
                    let next = match way {
                        "row" => {
                            let row = rows_of(&d, "foot", from).into_iter().find(|r| r.kind == RowKind::Action(action.into())).unwrap();
                            move_row(&d, "foot", from, &row, to)
                        }
                        "control" => {
                            let v = state_view(&Model::build(&d), state("foot").unwrap());
                            let c = v.keys[from].controls.iter().find(|c| c.src == Src::Native && c.words.iter().any(|w| w == action)).unwrap();
                            move_control(&d, "foot", c, from, to)
                        }
                        _ => add_action(&d, "foot", to, action, AddTo::Native),
                    }.unwrap().0;
                    d = Doc::parse(&next.text());
                }
                assert!(route(&d, "foot", "Mouse3").is_empty(), "old shortcut survived {way} look_first={look_first}");
                assert_eq!(route(&d, "map", "Mouse3"), route(&original, "map", "Mouse3"));
                assert!(native_line(&d, "Mouse3", "LOOK_BEHIND").is_some());
                assert!(native_line(&d, "C", "LOOK_BEHIND").is_none());
                for action in ["DUCK", "FOCUS_CAM", "FOCUS_CAM_HOLD"] {
                    assert!(native_line(&d, "C", action).is_some());
                }
            }
        }
    }

    #[test]
    fn a_cleared_rear_view_can_be_assigned_to_its_shortcut_and_reset() {
        let original = def();
        let cleared = clear_native_words(&original, "C", &["LOOK_BEHIND".into()]).unwrap().0;
        let (moved, notes) = add_action(&cleared, "foot", "Mouse3", "LOOK_BEHIND", AddTo::Native).unwrap();
        assert!(!notes.is_empty());
        assert!(route(&moved, "foot", "Mouse3").is_empty());
        for order in [["C", "Mouse3"], ["Mouse3", "C"]] {
            let mut restored = moved.clone();
            for key in order {
                restored = reset_key(&restored, &original, "foot", key).unwrap().0;
            }
            assert_eq!(route(&restored, "foot", "Mouse3"), route(&original, "foot", "Mouse3"));
            assert!(native_line(&restored, "C", "LOOK_BEHIND").is_some());
            assert!(native_line(&restored, "Mouse3", "LOOK_BEHIND").is_none());
        }
    }

    #[test]
    fn a_custom_middle_button_or_an_earlier_route_stays_intact() {
        for value in ["hold:key:C", "key:C key:T", "key:J", ""] {
            let input = set_bind(&def(), "foot", "Mouse3", value).unwrap().0;
            let moved = move_word(&input, "C", "Mouse3", "LOOK_BEHIND").unwrap().0;
            assert_eq!(route(&moved, "foot", "Mouse3"), route(&input, "foot", "Mouse3"));
        }
        let custom = Doc::parse("[native]\nK = LOOK_BEHIND\nC = DUCK\n[foot]\nMouse3 = key:C\n");
        let moved = add_action(&custom, "foot", "Mouse3", "LOOK_BEHIND", AddTo::Native).unwrap().0;
        assert_eq!(route(&moved, "foot", "Mouse3"), ["key:C"]);
        let input = Doc::parse("[native]\nC = LOOK_BEHIND\n[common]\nMouse3 = key:Y\n[foot]\nMouse3 = key:J\n[foot]\nMouse3 = key:C\n");
        let moved = move_word(&input, "C", "Mouse3", "LOOK_BEHIND").unwrap().0;
        assert!(moved.text().contains("Mouse3 = key:Y") && moved.text().contains("Mouse3 = key:J"));
        assert!(route(&moved, "foot", "Mouse3").is_empty());
    }

    fn focus_moved(doc:&Doc,st:&str) {
        let d=Doc::parse(&doc.text());
        assert!(native_line(&d,"Mouse4","SPECIAL_ABILITY").is_some(), "{st}: missing physical native");
        assert!(native_line(&d,"F14","SPECIAL_ABILITY").is_some(), "{st}: missing second native");
        assert!(native_line(&d,"CapsLock","SPECIAL_ABILITY").is_none(), "{st}");
        assert_eq!(route(&d,st,"Mouse4"),vec!["key:F14"],"{st}");
        assert!(!route(&d,st,"CapsLock").contains(&"key:F14".to_string()),"{st}: resurrected parent");
        assert_eq!(route(&d,"map","Mouse4"),vec!["key:F13"],"map changed");
        assert!(!d.text().lines().any(|l|l.starts_with("F24 =") || l.contains("key:F24")),"parking key left behind");
        assert!(Model::build(&d).issues.is_empty());
    }
    #[test]
    fn accept_actions_added_to_enter_stay_visible_after_reopening() {
        // #222: menu actions can also be used by interactions outside the menu.
        let input = def();
        let accept = ["FRONTEND_ACCEPT", "GAME_MENU_ACCEPT", "MAP_MENU_ACCEPT"];
        for state in super::super::model::STATES {
            let page = state.id;
            let mut d = input.clone();
            for action in accept {
                d = add_action(&d, page, "Enter", action, AddTo::Section).unwrap().0;
            }
            let saved = Doc::parse(&d.text());
            let rows = rows_of(&saved, page, "Enter");
            for action in accept {
                assert!(rows.iter().any(|r| r.kind == RowKind::Action(action.into())), "{page} lost {action}");
            }
            if page != "menu" {
                assert_eq!(route(&saved, "menu", "Enter"), route(&input, "menu", "Enter"));
            }
            let reset = reset_key(&saved, &input, page, "Enter").unwrap().0;
            assert_eq!(route(&reset, page, "Enter"), route(&input, page, "Enter"), "{page}");
        }
    }

    #[test]
    fn shared_foot_views_keep_ordinary_foot_interactions_filtered() {
        let d = def();
        for key in ["G", "H"] {
            assert!(!rows_of(&d, "foot", key).is_empty());
            for page in ["parachute", "lockpick"] {
                assert!(rows_of(&d, page, key).is_empty(), "{page} exposed {key}");
            }
        }
        let remapped = Doc::parse("[foot]\nZ = JUMP\n[minigame : -]\nQ = COVER\n");
        assert!(rows_of(&remapped, "parachute", "Z").is_empty());
        assert!(rows_of(&remapped, "lockpick", "Z").is_empty());
        assert!(!rows_of(&remapped, "lockpick", "Q").is_empty());
    }

    #[test]
    fn native_picker_keeps_the_dedicated_helper_and_its_route() {
        let input = def();
        for page in ["foot", "parachute", "lockpick"] {
            let moved = add_action(&input, page, "Mouse4", "SPECIAL_ABILITY", AddTo::Native).unwrap().0;
            focus_moved(&moved, page);
            let same = add_action(&moved, page, "Mouse4", "SPECIAL_ABILITY", AddTo::Native).unwrap().0;
            assert_eq!(same.text(), moved.text());
            let reset = reset_key(&moved, &input, page, "CapsLock").unwrap().0;
            assert_eq!(route(&reset, page, "CapsLock"), ["key:F14"]);
            assert!(native_line(&reset, "F14", "SPECIAL_ABILITY").is_some());
            assert!(native_line(&reset, "Mouse4", "SPECIAL_ABILITY").is_none());
        }
    }

    #[test]
    fn clearing_a_winning_duplicate_never_reactivates_or_erases_earlier_lines() {
        let d = Doc::parse("[foot : -]\nG = key:F13 # dormant line\nG = JUMP # active\n");
        let row = rows_of(&d, "foot", "G").remove(0);
        for cleared in [clear_key(&d, "foot", "G").unwrap().0, remove_row(&d, "foot", "G", &row).unwrap().0] {
            assert!(route(&cleared, "foot", "G").is_empty());
            assert!(cleared.text().contains("G = key:F13 # dormant line"));
        }
    }

    #[test]
    fn resetting_aircraft_pitch_keeps_custom_lean_in_shared_vehicles() {
        let default = def();
        for (state, source, destination, axis) in [("plane", "Num8", "I", "UP"), ("heli", "Num5", "K", "DOWN")] {
            let shared = format!("{source} = VEH_HORN   # custom vehicle");
            let custom = Doc::parse(&default.text().replacen(&format!("{source} = pad:LS_{axis}"), &shared, 1));
            let moved = swap_keys(&custom, state, source, destination).unwrap().0;
            let reset = reset_key(&Doc::parse(&moved.text()), &default, state, source).unwrap().0;
            assert_eq!(route(&reset, state, source), route(&default, state, source));
            assert_eq!(route(&reset, state, destination), route(&default, state, destination));
            assert!(reset.text().contains(&shared), "{state} reset changed [vehicle]");
            assert_eq!(route(&reset, "motorbike", source), ["VEH_HORN"]);
        }
    }

    #[test]
    fn resetting_a_local_override_never_edits_an_inherited_binding() {
        let default = Doc::parse("[common]\nQ = JUMP\n[foot]\n");
        let inherited = "[common]\nQ = COVER  # shared\n[foot]\n";
        let custom = Doc::parse(&format!("{inherited}Q =\n"));
        let reset = reset_key(&custom, &default, "foot", "Q").unwrap().0;
        assert_eq!(reset.text(), inherited);
    }

    #[test]
    fn resetting_an_inherited_move_after_reopening_removes_the_extra_key() {
        let default = def();
        for (page, source) in [("car", "A"), ("aim", "W"), ("plane", "Q")] {
            let moved = swap_keys(&default, page, source, "F11").unwrap().0;
            let reset = reset_key(&Doc::parse(&moved.text()), &default, page, source).unwrap().0;
            assert_eq!(route(&reset, page, source), route(&default, page, source), "{page}");
            assert_eq!(route(&reset, page, "F11"), route(&default, page, "F11"), "{page}");
        }
    }

    #[test]
    fn resetting_either_side_of_a_vehicle_reply_swap_restores_the_pair() {
        let stock = def();
        for (page, other) in [
            ("car", "S"), ("car", "Q"), ("motorbike", "D"), ("passenger", "A"),
            ("boat", "A"), ("bicycle", "Q"), ("car", "F"), ("car", "X"),
        ] {
            for (a, b) in [("E", other), (other, "E")] {
                let moved = swap_keys(&stock, page, a, b).unwrap().0;
                let saved = Doc::parse(&moved.text());
                for first in [a, b] {
                    let reset = reset_key(&saved, &stock, page, first).unwrap().0;
                    for k in [a, b] {
                        assert_eq!(route(&reset, page, k), route(&stock, page, k), "{page} {first} {k}");
                    }
                    assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()), "{page} {first}");
                }
            }
        }
    }

    #[test]
    fn resetting_one_vehicle_key_preserves_the_other_keys_personal_edits() {
        let stock = def();
        let moved = swap_keys(&stock, "car", "E", "F").unwrap().0.text();
        for (first, peer) in [("E", "F"), ("F", "E")] {
            let native = format!("{peer} = VEH_HORN # mine");
            let local = format!("{peer} = key:F21 # boat");
            let foot = "E = ENTER QUICK_SWAP_WEAPON PARACHUTE_DETACH # on foot";
            let custom = moved.replacen("F = ENTER QUICK_SWAP_WEAPON PARACHUTE_DETACH", foot, 1)
                .replacen("G = VEH_HORN", &native, 1)
                .replacen("[boat : vehicle]", &format!("[boat : vehicle]\n{local}"), 1);
            let reset = reset_key(&Doc::parse(&custom), &stock, "car", first).unwrap().0;
            assert!(reset.text().contains(&native) && reset.text().contains(&local) && reset.text().contains(foot));
            assert!(native_line(&reset, "E", "INTERACT_LOCKON_VEH").is_some());
            assert!(native_line(&reset, "F", "VEH_EXIT").is_some());
        }
    }

    #[test]
    fn a_personal_reply_copy_cannot_be_erased_or_reactivated_by_reset() {
        let stock = def();
        let moved = swap_keys(&stock, "car", "E", "Q").unwrap().0.text();
        for extra in ["Q = key:F22 layer:talk # personal", "Q = key:F22 layer:talk\nK = layer:talk",
                      "# owner\nQ = key:F22 layer:talk", "Q = key:F22 layer:talk\nQ = key:F22 layer:talk"] {
            let changed = Doc::parse(&moved.replace("Q = key:F22 layer:talk", extra));
            assert!(reset_key(&changed, &stock, "car", "E").is_err(), "{extra}");
        }
        let inherited = Doc::parse(&moved.replace("Q = toggle:key:F15 toggle:layer:radio", "Q = VEH_HORN # mine"));
        assert!(reset_key(&inherited, &stock, "car", "E").is_err());
        let separate = Doc::parse(&moved.replace("Q = INTERACT_LOCKON_VEH", "O = INTERACT_LOCKON_VEH"));
        assert!(reset_key(&separate, &stock, "car", "E").is_err());
    }

    #[test]
    fn resetting_a_mask_preserves_ambiguous_and_custom_assignments() {
        let base = "[vehicle]\nA = @STEER_LEFT\n[car : vehicle]\n";
        let default = Doc::parse(base);
        for extra in ["J = @STEER_LEFT  # second key\n", "J = @STEER_LEFT\nK = @STEER_LEFT\n",
                      "# user action\nJ = @STEER_LEFT\n", "J = @STEER_LEFT\nJ = VEH_HORN\n"] {
            let input = Doc::parse(&format!("{base}A =\n{extra}"));
            let reset = reset_key(&input, &default, "car", "A").unwrap().0;
            assert!(reset.text().contains(extra));
        }
        let input = Doc::parse("[vehicle]\nA = VEH_HORN\n[car : vehicle]\nA =\nJ = @STEER_LEFT\n");
        let reset = reset_key(&input, &default, "car", "A").unwrap().0;
        assert_eq!(route(&reset, "car", "A"), ["VEH_HORN"]);
        assert_eq!(route(&reset, "car", "J"), ["@STEER_LEFT"]);
    }

    #[test]
    fn resetting_a_blocked_key_keeps_unrelated_empty_overrides() {
        let default = Doc::parse("[common]\nQ = JUMP\nK = COVER\n[foot]\nQ =\n");
        let current = Doc::parse("[common]\nQ = JUMP\nK = COVER\n[foot]\nQ = JUMP\nK =  # keep blocked\n");
        let result = reset_key(&current, &default, "foot", "Q").unwrap().0;
        assert!(route(&result, "foot", "K").is_empty());
        assert!(result.text().contains("K =  # keep blocked"));
    }

    #[test]
    fn parachute_and_lockpick_roundtrip_both_interaction_paths() {
        for st in ["parachute","lockpick"] {
            let input=def();
            let (moved,_)=swap_keys(&input,st,"CapsLock","Mouse4").unwrap();
            focus_moved(&moved,st);
            for native in [false,true] {
                let row=rows_of(&input,st,"CapsLock").into_iter().find(|r|
                    r.kind==RowKind::Action("SPECIAL_ABILITY".into()) &&
                    if native {matches!(r.src,RowSrc::Native)} else {matches!(r.src,RowSrc::Hidden { .. })}).unwrap();
                let (moved,_)=move_row(&input,st,"CapsLock",&row,"Mouse4").unwrap();
                focus_moved(&moved,st);
            }
        }
    }
    #[test]
    fn saved_foot_override_beats_common_in_specialised_views() {
        let input=def();
        let (d,_,_)=move_native_words(&input,"CapsLock","Mouse4",&["SPECIAL_ABILITY".into()]).unwrap();
        let d=set_bind(&set_bind(&d,"foot","CapsLock","").unwrap().0,"foot","Mouse4","key:F14").unwrap().0;
        for st in ["parachute","lockpick"] {
            focus_moved(&d,st);
            let row=rows_of(&d,st,"Mouse4").into_iter().find(|r|matches!(r.src,RowSrc::Hidden{..})).unwrap();
            let (to3,_)=move_row(&d,st,"Mouse4",&row,"Mouse3").unwrap();
            let back=rows_of(&to3,st,"Mouse3").into_iter().find(|r|matches!(&r.src,RowSrc::Hidden{key} if key=="F14")).unwrap();
            focus_moved(&move_row(&to3,st,"Mouse3",&back,"Mouse4").unwrap().0,st);
        }
    }
    #[test]
    fn real_minigame_layer_wins_over_foot_but_absent_layer_is_not_created() {
        let d=Doc::parse("[native]\nF14 = SPECIAL_ABILITY\n[common]\nCapsLock = key:F14\n[foot]\nCapsLock =\nMouse4 = key:F14\n[minigame : -]\nMouse4 =\nK = key:F14\n");
        assert_eq!(route(&d,"parachute","Mouse4"),vec!["key:F14"]);
        assert!(route(&d,"lockpick","Mouse4").is_empty());
        assert_eq!(route(&d,"lockpick","K"),vec!["key:F14"]);
        let (moved,_)=swap_keys(&d,"lockpick","K","J").unwrap();
        assert_eq!(route(&moved,"lockpick","J"),vec!["key:F14"]);
        assert_eq!(route(&moved,"parachute","Mouse4"),vec!["key:F14"]);
        assert_eq!(state("lockpick").unwrap().edit_section(&Model::build(&def())),"foot");
    }

    #[test]
    fn each_layer_uses_the_base_fallback_without_inheriting_its_own_parent() {
        let mut ini = String::from("[native]\nF14 = SPECIAL_ABILITY\n[common]\nG = key:F13\n[foot]\nG = key:F14\n[vehicle]\nG = key:F15\n[menu : -]\nG = key:F16\n");
        for name in ["aim", "melee", "wheel", "minigame", "pool_cue", "pool_ball", "radio",
                     "radio_tabs", "radio_episodes", "talk", "map"] {
            ini.push_str(&format!("[{name} : common]\n"));
        }
        let d = Doc::parse(&ini);
        for st in super::super::model::STATES {
            let expected = match st.group {
                "Menus" => "key:F16",
                "Vehicles" => "key:F15",
                _ => "key:F14",
            };
            assert_eq!(route(&d, st.id, "G"), [expected], "{}", st.id);
        }
    }

    #[test]
    fn editing_and_resetting_an_overlay_leaves_its_base_intact() {
        let base = Doc::parse("[common]\nH = key:F14\n[foot]\nH = JUMP\n[minigame : common]\n");
        // JUMP isn't displayed on the lockpick page, but adding a word must not erase it.
        let (edited, _) = add_action(&base, "lockpick", "H", "SPECIAL_ABILITY", AddTo::Section).unwrap();
        let words = |d: &Doc, state_id| state(state_id).unwrap().effective_bind(&Model::build(d), "H").unwrap().words.clone();
        assert_eq!(words(&edited, "lockpick"), ["JUMP", "SPECIAL_ABILITY"]);
        assert_eq!(words(&edited, "foot"), ["JUMP"]);
        let reset = reset_key(&edited, &Doc::parse("[common]\n[foot]\n"), "lockpick", "H").unwrap().0;
        assert_eq!(words(&reset, "lockpick"), ["JUMP"]);
        assert_eq!(words(&reset, "foot"), ["JUMP"]);
        assert!(!Model::build(&reset).section("minigame").unwrap().binds.iter().any(|b| b.key == "H"));
    }

    #[test]
    fn resetting_an_aim_row_restores_the_occupied_key_and_preserves_wheel_taps() {
        let stock = def();
        for (from, action, to) in [
            ("X", "SWITCH_SHOULDER", "V"), ("V", "ACCURATE_AIM", "X"),
            ("X", "SWITCH_SHOULDER", "WheelUp"), ("V", "ACCURATE_AIM", "WheelUp"),
            ("X", "SWITCH_SHOULDER", "W"), ("V", "ACCURATE_AIM", "A"),
        ] {
            let row = rows_of(&stock, "aim", from).into_iter().find(|r| r.kind == RowKind::Action(action.into())).unwrap();
            let moved = move_row(&stock, "aim", from, &row, to).unwrap().0;
            let saved = Doc::parse(&moved.text());
            assert!(route(&saved, "aim", from).is_empty());
            assert_eq!(route(&saved, "aim", to).len(), route(&stock, "aim", to).len() + 1);
            let reset = reset_key(&saved, &stock, "aim", from).unwrap().0;
            for k in ["X", "V", "WheelUp", to] {
                assert_eq!(route(&reset, "aim", k), route(&stock, "aim", k), "{from} -> {to}");
                assert!(!key_changed(&reset, &stock, "aim", k));
            }
            assert_eq!(route(&reset, "foot", "X"), route(&stock, "foot", "X"));
            assert_eq!(route(&reset, "car", "V"), route(&stock, "car", "V"));
            if to == "W" {
                let custom = set_bind(&saved, "foot", to, "JUMP").unwrap().0;
                assert!(reset_key(&custom, &stock, "aim", from).is_err());
            }
            assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()));
        }
    }

    #[test]
    fn resetting_an_aim_row_rejects_ambiguous_copies() {
        let stock = Doc::parse("[native]\nF24 = SWITCH_SHOULDER\nF20 = ACCURATE_AIM\n[foot]\nJ = JUMP\n[aim : -]\nJ = key:F24   # shoulder\nK = key:F20   # sight\n");
        let row = rows_of(&stock, "aim", "J").into_iter().find(|r| r.kind == RowKind::Action("SWITCH_SHOULDER".into())).unwrap();
        let moved = move_row(&stock, "aim", "J", &row, "K").unwrap().0;
        let original = "K = key:F20 key:F24   # sight";
        assert!(moved.text().contains(original));
        for change in ["K = key:F20 key:F24 # personal", "K = key:F20 JUMP key:F24", "K = key:F24 key:F20",
                       "K = key:F20 hold:key:F24", "K = key:F20 key:F24   # sight\nL = key:F24",
                       "K = key:F20 key:F24   # sight\nK = COVER", "K = key:F20 @MINE\n[groups]\n@MINE = key:F24",
                       "K = key:F24  # mine"] {
            let custom = Doc::parse(&moved.text().replace(original, change));
            assert!(reset_key(&custom, &stock, "aim", "J").is_err(), "{change}");
        }
        for custom in [
            moved.text().replace("J = # shoulder", "J = # mine"),
            moved.text().replace("F24 = SWITCH_SHOULDER", "F24 = SWITCH_SHOULDER COVER"),
        ] {
            assert!(reset_key(&Doc::parse(&custom), &stock, "aim", "J").is_err(), "{custom}");
        }
        let saved = set_bind(&moved, "foot", "K", "key:F24").unwrap().0;
        let reset = reset_key(&saved, &stock, "aim", "J").unwrap().0;
        assert!(reset.text().contains("K = key:F20   # sight"));
        assert_eq!(route(&reset, "foot", "K"), ["key:F24"]);
    }

    #[test]
    fn resetting_split_pickup_removes_just_the_moved_tap() {
        let stock = def();
        for key in ["U", "Mouse4"] {
            let row = rows_of(&stock, "foot", "E").into_iter().find(|r| r.kind == RowKind::Action("PICKUP".into())).unwrap();
            let moved = move_row(&stock, "foot", "E", &row, key).unwrap().0;
            assert_eq!(route(&moved, "foot", key), ["short(0-80):key:F21"]);
            assert_eq!(route(&moved, "foot", "E"), ["short(115-195):key:F22", "hold:key:F22"]);
            let other = set_bind(&moved, "car", key, "key:F21").unwrap().0;
            let reset = reset_key(&Doc::parse(&other.text()), &stock, "foot", "E").unwrap().0;
            assert!(route(&reset, "foot", key).is_empty());
            assert_eq!(route(&reset, "foot", "E"), route(&stock, "foot", "E"));
            assert_eq!(route(&reset, "car", key), ["key:F21"]);
            assert_eq!(route(&reset, "car", "E"), route(&stock, "car", "E"));
            assert!(crate::editor::swap::same_native(&other.text(), &reset.text()));
            assert!(!key_changed(&reset, &stock, "foot", "E"));
        }
    }

    #[test]
    fn resetting_split_pickup_never_drops_an_ambiguous_shortcut() {
        let stock = Doc::parse("[native]\nF24 = PICKUP\nF20 = CONTEXT\n[foot]\nJ = short:key:F24 hold:key:F20\n");
        let row = rows_of(&stock, "foot", "J").into_iter().find(|r| r.kind == RowKind::Action("PICKUP".into())).unwrap();
        let moved = move_row(&stock, "foot", "J", &row, "K").unwrap().0;
        for raw in ["K = short:key:F24 # mine", "K = JUMP short:key:F24", "K = hold:key:F24",
                    "K = JUMP\nK = short:key:F24", "K = short:key:F24\n[common]\nK = COVER",
                    "K = short:key:F24\nL = key:F24", "K = @MINE\n[groups]\n@MINE = key:F24"] {
            let custom = Doc::parse(&moved.text().replace("K = short:key:F24", raw));
            assert!(reset_key(&custom, &stock, "foot", "J").is_err(), "{raw}");
        }
        for text in [
            moved.text().replace("J = hold:key:F20", "J = tap:key:F20"),
            moved.text().replace("K = short:key:F24", "[common]\nK = short:key:F24\n[foot]"),
            moved.text().replace("K = short:key:F24", "K = short:key:F24\nK = short:key:F24"),
        ] {
            let custom = Doc::parse(&text);
            assert!(reset_key(&custom, &stock, "foot", "J").is_err(), "{text}");
        }
        let full = Doc::parse("[native]\nF24 = PICKUP\nF20 = CONTEXT\n[foot]\nJ =\nK = short:key:F24 hold:key:F20\n");
        let edited = Doc::parse(&full.text().replace("K = short:key:F24 hold:key:F20", "K = short:key:F24 hold:key:F20 # mine"));
        assert!(reset_key(&edited, &stock, "foot", "J").is_err());
        let whole = reset_key(&full, &stock, "foot", "J").unwrap().0;
        assert!(route(&whole, "foot", "K").is_empty());
        assert_eq!(route(&whole, "foot", "J"), route(&stock, "foot", "J"));
        let reset = reset_key(&moved, &stock, "foot", "J").unwrap().0;
        assert!(route(&reset, "foot", "K").is_empty());
        assert_eq!(route(&reset, "foot", "J"), ["short:key:F24", "hold:key:F20"]);
    }

    #[test]
    fn removing_or_moving_timed_alias_rows_preserves_other_inputs() {
        let d = Doc::parse("[native]\nF14 = SPECIAL_ABILITY\n[common]\n[foot]\nQ = tap:key:F14 hold:key:F14\n[car]\nF = key:F14\n");
        let row = rows_of(&d,"foot","Q").into_iter().find(|r| matches!(&r.src, RowSrc::Hidden { key } if key=="F14")).unwrap();
        let removed = remove_row(&d, "foot", "Q", &row).unwrap().0;
        assert!(route(&removed,"foot","Q").is_empty());
        assert_eq!(route(&removed,"car","F"), ["key:F14"]);
        assert!(native_line(&removed,"F14","SPECIAL_ABILITY").is_some());
        let moved = move_row(&d, "foot", "Q", &row, "Mouse4").unwrap().0;
        assert_eq!(route(&moved,"foot","Mouse4"), ["tap:key:F14","hold:key:F14"]);
        assert_eq!(route(&moved,"car","F"), ["key:F14"]);
    }

    #[test]
    fn moving_the_winning_duplicate_never_revives_an_earlier_definition() {
        let d = Doc::parse("[foot : -]\nG = key:F13 # dormant line\nG = key:F14 # current line\n");
        let moved = swap_keys(&d, "foot", "G", "H").unwrap().0;
        assert!(route(&moved, "foot", "G").is_empty());
        assert_eq!(route(&moved, "foot", "H"), ["key:F14"]);
        assert!(moved.text().contains("G = key:F13 # dormant line"));
    }

    #[test]
    fn resetting_the_original_key_restores_both_routes_in_a_filtered_view() {
        let default = def();
        for st in ["lockpick", "parachute"] {
            let moved = swap_keys(&default, st, "CapsLock", "Mouse4").unwrap().0;
            let reset = reset_key(&moved, &default, st, "CapsLock").unwrap().0;
            assert!(native_line(&reset, "CapsLock", "SPECIAL_ABILITY").is_some());
            assert!(native_line(&reset, "F14", "SPECIAL_ABILITY").is_some());
            assert!(native_line(&reset, "Mouse4", "SPECIAL_ABILITY").is_none());
            assert_eq!(route(&reset, st, "CapsLock"), ["key:F14"]);
            assert!(!route(&reset, st, "Mouse4").contains(&"key:F14".into()));
            assert_eq!(route(&reset, "map", "Mouse4"), ["key:F13"]);
        }
    }

    #[test]
    fn occupied_swaps_do_not_borrow_or_overwrite_reserved_keys() {
        let input = "[common]\nQ = key:F13\n[foot]\nE = key:F14\n[groups]\nG = hold:key:F24\n";
        let d = Doc::parse(input);
        let result = swap_keys(&d,"foot","Q","E").unwrap().0;
        assert_eq!(route(&result,"foot","E"), ["key:F13"]);
        assert_eq!(route(&result,"foot","Q"), ["key:F14"]);
        assert_eq!(result.text().matches("F24").count(), 1);
        let mut unavailable = String::from(input);
        unavailable.push_str("[unused : -]\n");
        for i in 1..=24 { unavailable.push_str(&format!("F{i} =\n")); }
        let d = Doc::parse(&unavailable);
        assert!(swap_keys(&d, "foot", "Q", "E").is_err());
        assert_eq!(d.text(), unavailable);
    }

    #[test]
    fn release_can_move_without_moving_reload_or_grab() {
        let stock = def();
        let release = control(&stock, "foot", "J", "Melee grapple release");
        let (moved, _) = move_control(&stock, "foot", &release, "J", "F6").unwrap();
        let reopened = Doc::parse(&moved.text());
        assert!(native_line(&reopened, "J", "MELEE_GRAPPLE_RELEASE").is_none());
        assert!(native_line(&reopened, "F6", "MELEE_GRAPPLE_RELEASE").is_some());
        assert_eq!(key_function(&reopened, "foot", "F6").as_deref(), Some("Melee grapple release"));
        for action in ["RELOAD", "MELEE_GRAPPLE", "MELEE_GRAPPLE_HOLD_ON", "MELEE_GRAPPLE_AUTO_GRAB"] {
            assert!(native_line(&reopened, "R", action).is_some());
            assert!(native_line(&reopened, "F6", action).is_none());
        }
        assert_eq!(route(&reopened, "foot", "R"), route(&stock, "foot", "R"));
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
    fn moving_an_interaction_marks_the_source_and_reset_recovers_the_native_row() {
        let original = def();
        for (action, dst) in [("INTERACT_LOCKON_Y", "F"), ("TALK", "K"), ("LOOT", "U")] {
            let row = rows_of(&original, "foot", "E").into_iter().find(|r| r.kind == RowKind::Action(action.into())).unwrap();
            let moved = move_row(&original, "foot", "E", &row, dst).unwrap().0;
            let saved = Doc::parse(&moved.text());
            assert!(native_line(&saved, "F22", action).is_none());
            assert_eq!(route(&saved, "foot", dst), [action]);
            assert!(key_changed(&saved, &original, "foot", "E"));
            assert!(!key_changed(&saved, &original, "menu", "E"));
            for original_first in [true, false] {
                let start = if original_first { saved.clone() } else { reset_key(&saved, &original, "foot", dst).unwrap().0 };
                let reset = reset_key(&start, &original, "foot", "E").unwrap().0;
                assert!(route(&reset, "foot", dst).is_empty());
                assert_eq!(native_line(&reset, "F22", action), native_line(&original, "F22", action));
                assert!(crate::editor::swap::same_native(&original.text(), &reset.text()));
                assert_eq!(route(&reset, "car", "E"), route(&original, "car", "E"));
                assert_eq!(route(&reset, "menu", "E"), route(&original, "menu", "E"));
                assert!(!key_changed(&reset, &original, "foot", "E"));
            }
        }
    }

    #[test]
    fn resetting_interactions_keeps_custom_routes_and_other_states() {
        let stock = def();
        let row = rows_of(&stock, "foot", "E").into_iter().find(|r| r.kind == RowKind::Action("TALK".into())).unwrap();
        let moved = move_row(&stock, "foot", "E", &row, "K").unwrap().0;
        for raw in ["K = TALK  # mine", "K = COVER TALK", "K = tap:TALK",
                    "K = TALK\n[car]\nK = ID_005A", "K = TALK\n[native]\nH = INPUT_ID_05A",
                    "K = TALK\n[common]\nK = key:F13", "K = TALK\nL = TALK",
                    "K = TALK\n[car]\nL = key:F22", "K = TALK\nK = JUMP"] {
            let custom = Doc::parse(&moved.text().replace("K = TALK", raw));
            assert!(reset_key(&custom, &stock, "foot", "E").is_err(), "{raw}");
        }
        let changed = set_bind(&moved, "car", "K", "key:F13").unwrap().0;
        let changed = set_bind(&changed, "vehicle", "E", "key:F22").unwrap().0;
        let changed = set_bind(&changed, "vehicle", "O", "layer:talk").unwrap().0;
        let reset = reset_key(&changed, &stock, "foot", "E").unwrap().0;
        assert_eq!(route(&reset, "car", "K"), ["key:F13"]);
        assert_eq!(route(&reset, "car", "E"), ["key:F22"]);
        assert_eq!(route(&reset, "car", "O"), ["layer:talk"]);
        assert_eq!(native_line(&reset, "F22", "TALK"), native_line(&stock, "F22", "TALK"));
        assert_eq!(native_line(&reset, "F22", "LOOT2"), native_line(&stock, "F22", "LOOT2"));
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
        let tool = opt(&rows_of(&d, "foot", "U"), "aim_look_key").unwrap();
        let (moved, _) = move_row(&d, "foot", "U", &tool, "Mouse5").unwrap();
        assert_eq!(Model::build(&moved).option("aim_look_key"), Some("Mouse5"));
        assert!(opt(&rows_of(&moved, "aim", "Mouse5"), "aim_look_key").is_some());
        assert!(opt(&rows_of(&moved, "car", "Mouse5"), "aim_look_key").is_none());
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
    fn radio_menu_moves_as_one_row() {
        let original = def();
        for (page, from, words, when) in [
            ("foot", "Left", ["key:F15", "layer:radio"], "hold"),
            ("car", "Q", ["toggle:key:F15", "toggle:layer:radio"], "toggle"),
        ] {
            let rows = rows_of(&original, page, from);
            let row = rows.iter().find(|r| matches!(&r.src, RowSrc::Line { words: ws, .. } if ws.iter().any(|w| w == words[0]))).unwrap();
            let moved = move_row(&original, page, from, row, "K").unwrap().0;
            let saved = Doc::parse(&moved.text());
            assert_eq!(route(&saved, page, "K"), words);
            assert!(route(&saved, page, from).is_empty());
            assert_eq!(row.kind, RowKind::Note("Radio menu".into()));
            assert_eq!(row.when, when);
            assert!(crate::editor::swap::same_native(&original.text(), &saved.text()));
            assert_eq!(route(&saved, "boat", "Q"), ["toggle:key:F15", "toggle:layer:radio"]);
            let cleared = remove_row(&original, page, from, row).unwrap().0;
            assert!(route(&cleared, page, from).is_empty());
        }
    }

    #[test]
    fn radio_menu_keeps_other_words_on_both_keys() {
        for (alias, layer) in [
            ("key:f15", "layer:Radio"),
            ("hold:key:F15", "layer:radio"),
            ("toggle:key:F15", "toggle:layer:RADIO"),
        ] {
            let doc = Doc::parse(&format!("[foot]\nJ = {layer} JUMP {alias}\nK = COVER\n"));
            let row = rows_of(&doc, "foot", "J").into_iter()
                .find(|r| matches!(&r.src, RowSrc::Line { words, .. } if words.iter().any(|w| w == layer))).unwrap();
            let moved = move_row(&doc, "foot", "J", &row, "K").unwrap().0;
            assert_eq!(route(&moved, "foot", "K"), ["COVER", layer, alias]);
            assert_eq!(route(&moved, "foot", "J"), ["JUMP"]);
            let removed = remove_row(&doc, "foot", "J", &row).unwrap().0;
            assert_eq!(route(&removed, "foot", "J"), ["JUMP"]);
        }
        for line in ["key:F15 layer:talk", "key:F15 toggle:layer:radio", "tap(0-650):key:F15 layer:radio", "key:F16 layer:radio"] {
            let doc = Doc::parse(&format!("[foot]\nJ = {line}\n"));
            assert_eq!(rows_of(&doc, "foot", "J").len(), 2, "{line}");
        }
        let own = Doc::parse("[native]\nF15 = COVER\n[foot]\nJ = key:F15 layer:radio\n");
        assert!(rows_of(&own, "foot", "J").iter().any(|r| r.kind == RowKind::Action("COVER".into())));
    }

    #[test]
    fn radio_menu_reset_keeps_local_and_shared_layouts_separate() {
        let stock = def();
        let row = rows_of(&stock, "car", "Q").into_iter().find(|r| r.kind == RowKind::Note("Radio menu".into())).unwrap();
        let moved = move_row(&stock, "car", "Q", &row, "K").unwrap().0;
        assert_eq!(route(&moved, "boat", "Q"), route(&stock, "boat", "Q"));
        assert!(route(&moved, "boat", "K").is_empty());
        let reset = reset_key(&Doc::parse(&moved.text()), &stock, "car", "Q").unwrap().0;
        assert_eq!(route(&reset, "car", "Q"), route(&stock, "car", "Q"));
        assert!(route(&reset, "car", "K").is_empty());
        assert_eq!(route(&reset, "boat", "Q"), route(&stock, "boat", "Q"));
        let custom = set_bind(&moved, "vehicle", "Q", "VEH_HORN").unwrap().0;
        let reset = reset_key(&custom, &stock, "car", "Q").unwrap().0;
        assert_eq!(route(&reset, "car", "Q"), ["VEH_HORN"]);
        assert_eq!(route(&reset, "boat", "Q"), ["VEH_HORN"]);
        assert_eq!(route(&reset, "car", "K"), route(&stock, "car", "Q"));
        assert!(reset_key(&reset, &stock, "car", "Q").is_err());
    }

    #[test]
    fn radio_menu_reset_asks_before_changing_ambiguous_user_bindings() {
        for (page, from) in [("foot", "Left"), ("car", "Q")] {
            let stock = def();
            let doc = set_bind(&stock, page, "K", "JUMP").unwrap().0;
            let row = rows_of(&doc, page, from).into_iter().find(|r| r.kind == RowKind::Note("Radio menu".into())).unwrap();
            let moved = move_row(&doc, page, from, &row, "K").unwrap().0;
            assert!(reset_key(&moved, &stock, page, from).is_err());
            let back = rows_of(&moved, page, "K").into_iter().find(|r| r.kind == row.kind).unwrap();
            let returned = move_row(&moved, page, "K", &back, from).unwrap().0;
            let reset = reset_key(&returned, &stock, page, from).unwrap().0;
            assert_eq!(route(&reset, page, "K"), ["JUMP"]);
            assert_eq!(route(&reset, page, from), route(&stock, page, from));
        }
        let default = Doc::parse("[foot]\nLeft = key:F15 layer:radio\nK = JUMP\n");
        for line in ["K = key:F15 layer:radio", "Y = key:F15 layer:radio # personal",
                     "Y = key:F15 layer:radio\nZ = key:F15 layer:radio", "J = layer:Radio key:f15"] {
            let current = Doc::parse(&format!("[foot]\n{line}\n"));
            assert!(reset_key(&current, &default, "foot", "Left").is_err(), "{line}");
        }
    }

    #[test]
    fn radio_menu_opener_cannot_be_hidden_by_its_own_layer() {
        let doc = def();
        for (page, from) in [("foot", "Left"), ("car", "Q")] {
            let row = rows_of(&doc, page, from).into_iter().find(|r| r.kind == RowKind::Note("Radio menu".into())).unwrap();
            for key in ["R", "Mouse1", "Mouse2", "WheelUp", "WheelDown"] {
                assert!(move_row(&doc, page, from, &row, key).is_err(), "{page} {key}");
                assert!(swap_keys(&doc, page, from, key).is_err(), "{page} {key}");
                assert!(swap_keys(&doc, page, key, from).is_err(), "{page} {key}");
            }
            let custom = set_bind(&doc, "radio", "K", "JUMP").unwrap().0;
            assert!(move_row(&custom, page, from, &row, "K").is_err());
            let free = remove_bind(&doc, "radio", "R").unwrap().0;
            assert!(move_row(&free, page, from, &row, "R").is_ok());
        }
    }

    #[test]
    fn a_vehicle_conversation_cannot_open_on_its_own_reply() {
        let stock = def();
        let opener = rows_of(&stock, "car", "E").into_iter().find(|r| {
            matches!(&r.src, RowSrc::Line { words, .. } if words.iter().any(|w| w == "layer:talk"))
        }).unwrap();
        for key in ["Mouse1", "Mouse2"] {
            assert!(move_row(&stock, "car", "E", &opener, key).is_err());
            assert!(swap_keys(&stock, "car", "E", key).is_err());
            assert!(swap_keys(&stock, "car", key, "E").is_err());
        }
        for (key, value) in [("O", "tap:INTERACT_POS"), ("Mouse4", "")] {
            let custom = set_bind(&stock, "talk", key, value).unwrap().0;
            assert!(swap_keys(&custom, "passenger", "E", key).is_err());
            assert!(move_row(&custom, "car", "E", &opener, key).is_err());
            assert!(move_word(&custom, "E", key, "INTERACT_LOCKON_VEH").is_ok());
            assert!(swap_keys(&stock, "car", "E", key).is_ok());
        }
    }

    #[test]
    fn a_reply_cannot_move_onto_the_key_that_opens_the_conversation() {
        let stock = def();
        let reply = rows_of(&stock, "talk", "Mouse1").into_iter()
            .find(|r| r.kind == RowKind::Action("INTERACT_LOCKON_POS".into())).unwrap();
        assert!(move_row(&stock, "talk", "Mouse1", &reply, "E").is_err());
        assert!(swap_keys(&stock, "talk", "Mouse1", "E").is_err());
        assert!(swap_keys(&stock, "talk", "E", "Mouse1").is_err());
        assert!(add_action(&stock, "talk", "E", "INTERACT_POS", AddTo::Section).is_err());
        assert!(move_row(&stock, "talk", "Mouse1", &reply, "O").is_ok());
        assert!(swap_keys(&stock, "talk", "Mouse1", "Mouse2").is_ok());
        assert_eq!(stock.text(), crate::editor::default_ini());
    }

    #[test]
    fn restore_the_opener_before_reintroducing_a_conflicting_reply() {
        let stock = def();
        let free = swap_keys(&stock, "talk", "Mouse1", "O").unwrap().0;
        let moved = swap_keys(&free, "car", "E", "Mouse1").unwrap().0;
        assert!(reset_key(&moved, &stock, "talk", "Mouse1").is_err());
        let restored = reset_key(&moved, &stock, "car", "Mouse1").unwrap().0;
        let end = reset_key(&restored, &stock, "talk", "Mouse1").unwrap().0;
        assert_eq!(route(&end, "talk", "Mouse1"), route(&stock, "talk", "Mouse1"));
        assert_eq!(route(&end, "car", "E"), route(&stock, "car", "E"));
    }

    #[test]
    fn a_pass_through_must_keep_the_interaction_alias() {
        let stock = def();
        let moved = swap_bindings(&stock, "car", "E", "G").unwrap().0;
        let cfg = crate::config::Config::parse(&moved.text()).0;
        let key = crate::config::key_code("G").unwrap();
        let (active, layers) = cfg.with_held_layers(cfg.chain("car", false), &[], &[key]);
        assert_eq!(layers, ["talk"]);
        assert_eq!(cfg.lookup_with_source(&active, key).unwrap().0, "talk");
        for (a, b) in [("E", "G"), ("G", "E")] {
            assert!(swap_keys(&stock, "car", a, b).is_err());
            let reset = reset_key(&moved, &stock, "car", a).unwrap().0;
            assert_eq!(route(&reset, "car", a), route(&stock, "car", a));
            assert_eq!(route(&reset, "car", b), route(&stock, "car", b));
            assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()));
        }
        let safe = set_bind(&stock, "talk", "O", "key:F22").unwrap().0;
        assert!(swap_keys(&safe, "car", "E", "O").is_ok());
        let pass = set_bind(&stock, "talk", "O", "key:O").unwrap().0;
        let layer = rows_of(&pass, "car", "E").into_iter().find(|r| {
            matches!(&r.src, RowSrc::Line { words, .. } if words.iter().any(|w| w == "layer:talk"))
        }).unwrap();
        assert!(move_row(&pass, "car", "E", &layer, "O").is_ok());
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
    fn vehicle_swaps_leave_on_foot_actions_on_their_own_keys() {
        let stock = def();
        for (source, key, vehicle, foot) in [
            ("E", "F", "VEH_EXIT", &["ENTER", "QUICK_SWAP_WEAPON", "PARACHUTE_DETACH"][..]),
            ("O", "Mouse1", "VEH_ATTACK", &["ATTACK", "DRAW_WEAPON"][..]),
        ] {
            let moved = swap_keys(&stock, "car", source, key).unwrap().0;
            let saved = Doc::parse(&moved.text());
            assert!(native_line(&saved, source, vehicle).is_some());
            let cleared = clear_key(&stock, "car", key).unwrap().0;
            assert!(native_line(&cleared, key, vehicle).is_none());
            for action in foot {
                assert_eq!(native_line(&saved, key, action), native_line(&stock, key, action), "{action}");
                assert!(native_line(&cleared, key, action).is_some(), "{action}");
            }
            let reset = reset_key(&saved, &stock, "car", source).unwrap().0;
            let reset = reset_key(&reset, &stock, "car", key).unwrap().0;
            assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()));
        }
    }

    #[test]
    fn a_car_page_edit_leaves_bike_and_boat_controls_outside_that_page_alone() {
        let stock = def();
        for (key, action, other) in [
            ("H", "VEH_HEADLIGHT_NEXT", "VEH_PUSHBIKE_BELL"),
            ("Space", "VEH_HANDBRAKE", "VEH_PUSHBIKE_JUMP"),
            ("S", "VEH_BRAKE", "VEH_BOAT_BRAKE"),
            ("S", "VEH_BRAKE", "VEH_PUSHBIKE_FRONT_BRAKE"),
        ] {
            let moved = swap_keys(&stock, "car", key, "O").unwrap().0;
            assert!(native_line(&moved, "O", action).is_some());
            assert!(native_line(&moved, key, other).is_some());
            let cleared = clear_key(&stock, "car", key).unwrap().0;
            assert!(native_line(&cleared, key, other).is_some());
            let reset = reset_key(&moved, &stock, "car", key).unwrap().0;
            assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()));
        }
    }

    #[test]
    fn entering_and_shooting_follow_the_visible_page_even_in_a_mixed_line() {
        let d = Doc::parse("[native]\n# In vehicles\nK = ENTER QUICK_SWAP_WEAPON PARACHUTE_DETACH VEH_EXIT ATTACK DRAW_WEAPON VEH_ATTACK VEH_PLANE_ATTACK VEH_BOAT_ATTACK\n");
        for (page, expected) in [
            ("foot", &["ENTER", "QUICK_SWAP_WEAPON", "ATTACK", "DRAW_WEAPON"][..]),
            ("parachute", &["PARACHUTE_DETACH"][..]),
            ("boat", &["VEH_EXIT", "VEH_ATTACK", "VEH_PLANE_ATTACK", "VEH_BOAT_ATTACK"][..]),
        ] {
            let moved = swap_keys(&d, page, "K", "O").unwrap().0;
            let got: BTreeSet<_> = Model::build(&moved).native.into_iter().filter(|n| n.key == "O")
                .flat_map(|n| n.words).collect();
            assert_eq!(got, expected.iter().map(|s| s.to_string()).collect(), "{page}");
        }
    }

    #[test]
    fn vehicle_aim_swap_and_reset_keep_the_on_foot_aim_key() {
        let stock = def();
        let moved = swap_keys(&stock, "motorbike", "Mouse2", "X").unwrap().0;
        let moved = Doc::parse(&moved.text());
        assert!(native_line(&moved, "X", "VEH_AIM").is_some());
        assert!(native_line(&moved, "Mouse2", "VEH_DUCK").is_some());
        assert!(native_line(&moved, "Mouse2", "AIM").is_some());
        assert_eq!(Model::build(&moved).option("aim_key"), Some("Mouse2"));
        for k in ["X", "V"] {
            assert_eq!(route(&moved, "aim", k), route(&stock, "aim", k));
        }
        for keys in [["Mouse2", "X"], ["X", "Mouse2"]] {
            let mut reset = moved.clone();
            for k in keys {
                reset = reset_key(&reset, &stock, "motorbike", k).unwrap().0;
            }
            assert!(crate::editor::swap::same_native(&reset.text(), &stock.text()));
        }
    }

    #[test]
    fn moving_or_clearing_aim_only_touches_the_actions_on_that_page() {
        let d = Doc::parse("[options]\naim_key = RShift\n[native]\n# In vehicles\nRShift = AIM INTERACT_LOCKON MELEE_STRAFE VEH_AIM VEH_CAR_AIM VEH_PASSENGER_AIM VEH_BOAT_AIM VEH_PLANE_AIM\n");
        for (page, on_foot) in [
            ("aim", true),
            ("car", false),
            ("boat", false),
            ("plane", false),
        ] {
            let moved = swap_keys(&d, page, "RShift", "K").unwrap().0;
            let cleared = clear_key(&d, page, "RShift").unwrap().0;
            assert_eq!(Model::build(&moved).option("aim_key"), Some(if on_foot { "K" } else { "RShift" }));
            for (word, visible) in [
                ("AIM", on_foot), ("INTERACT_LOCKON", on_foot), ("MELEE_STRAFE", on_foot),
                ("VEH_AIM", !on_foot), ("VEH_CAR_AIM", !on_foot), ("VEH_PASSENGER_AIM", !on_foot),
                ("VEH_BOAT_AIM", !on_foot), ("VEH_PLANE_AIM", !on_foot),
            ] {
                assert_eq!(native_line(&moved, "K", word).is_some(), visible, "{page} {word}");
                assert_eq!(native_line(&moved, "RShift", word).is_some(), !visible, "{page} {word}");
                assert_eq!(native_line(&cleared, "RShift", word).is_some(), !visible, "{page} {word}");
            }
        }
    }

    #[test]
    fn aim_added_to_a_vehicle_line_still_belongs_to_the_foot_page() {
        let stock = def();
        let moved = add_action(&stock, "foot", "H", "AIM", AddTo::Native).unwrap().0;
        let moved = Doc::parse(&moved.text());
        let shows_aim = |page| rows_of(&moved, page, "H").iter().any(|r| r.kind == RowKind::Action("AIM".into()));
        assert!(shows_aim("foot"));
        assert!(!shows_aim("car"));
        let reset = reset_key(&moved, &stock, "car", "H").unwrap().0;
        assert!(native_line(&reset, "H", "AIM").is_some());
        assert!(native_line(&reset, "H", "VEH_HEADLIGHT_NEXT").is_some());
    }

    #[test]
    fn bicycle_lean_swap_and_reset_leave_foot_sprint_alone() {
        let d = def();
        let moved = swap_keys(&d, "bicycle", "Num8", "LShift").unwrap().0;
        let moved = Doc::parse(&moved.text());
        assert_eq!(route(&moved, "bicycle", "LShift"), route(&d, "bicycle", "Num8"));
        assert_eq!(route(&moved, "motorbike", "Num8"), route(&d, "motorbike", "Num8"));
        assert!(native_line(&moved, "Num8", "VEH_PUSHBIKE_SPRINT_ALT").is_some());
        assert!(native_line(&moved, "LShift", "SPRINT").is_some());
        for keys in [["Num8", "LShift"], ["LShift", "Num8"]] {
            let mut reset = moved.clone();
            for key in keys {
                reset = reset_key(&reset, &d, "bicycle", key).unwrap().0;
            }
            assert!(crate::editor::swap::same_native(&reset.text(), &d.text()));
            for key in keys {
                assert!(!key_changed(&reset, &d, "bicycle", key));
            }
        }
    }

    #[test]
    fn each_sprint_can_be_moved_or_cleared_on_its_own_page() {
        let d = Doc::parse("[native]\nRShift = SPRINT VEH_PUSHBIKE_SPRINT_ALT\n");
        for (page, action, other) in [
            ("foot", "SPRINT", "VEH_PUSHBIKE_SPRINT_ALT"),
            ("bicycle", "VEH_PUSHBIKE_SPRINT_ALT", "SPRINT"),
        ] {
            let moved = swap_keys(&d, page, "RShift", "K").unwrap().0;
            assert!(native_line(&moved, "K", action).is_some());
            assert!(native_line(&moved, "RShift", other).is_some());
            let cleared = clear_key(&d, page, "RShift").unwrap().0;
            assert!(native_line(&cleared, "RShift", action).is_none());
            assert!(native_line(&cleared, "RShift", other).is_some());
        }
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
        let mut d4 = Doc::parse("[foot]\nE = short(0-80):key:F21 hold:key:f21\n");
        let m = Model::build(&d4);
        assert_eq!(retarget_aliases(&mut d4, &m, "F21", "F23", |_| true).unwrap(), (1, 0));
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
    fn native_picker_moves_generated_radio_actions_only_once() {
        let mut doc = def();
        for action in ["ON_FOOT_NEXT_RADIO", "ON_FOOT_RADIO_ON_OFF"] {
            let keys = |d: &Doc| Model::build(d).native.iter().filter(|n| {
                n.words.iter().any(|w| action_of(w).as_deref() == Some(action))
            }).map(|n| n.key.clone()).collect::<Vec<_>>();
            let moved = add_action(&doc, "foot", "K", action, AddTo::Native).unwrap().0;
            assert_eq!(keys(&moved), ["K"]);
            assert_eq!(add_action(&doc, "foot", "Left", action, AddTo::Native).unwrap().0.text(), doc.text());
            assert_eq!(add_action(&moved, "foot", "K", action, AddTo::Native).unwrap().0.text(), moved.text());
            doc = moved;
        }
        assert!(doc.text().contains("Left = key:F15 layer:radio"));
        assert!(doc.text().contains("Left = WEAPON_SPECIAL_THREE WEAPON_HOMING_NEW_TARGET SCOPED_DETONATE"));
        assert!(crate::editor::swap::plan_swap(Some(crate::editor::default_ini()), &doc.text(), true).staged.is_some());
    }

    #[test]
    fn native_picker_matches_an_old_id_without_clearing_axis_halves() {
        let input = "[native]\nK = COVER\n# >>> generated\nLeft = INPUT_ID_0354 JUMP\nRight = MOVE_LR+ MOVE_LR-\n# <<< generated\n";
        let moved = add_action(&Doc::parse(input), "foot", "K", "ON_FOOT_NEXT_RADIO", AddTo::Native).unwrap().0;
        assert_eq!(moved.text(), input.replace("INPUT_ID_0354 ", "").replace("COVER", "COVER ON_FOOT_NEXT_RADIO"));
        let axis = add_action(&moved, "foot", "K", "MOVE_LR", AddTo::Native).unwrap().0;
        assert!(axis.text().contains("Right = MOVE_LR+ MOVE_LR-"));
    }

    #[test]
    fn native_picker_clears_an_old_generated_copy_when_the_target_already_has_it() {
        let doc = Doc::parse("[native]\nK = ON_FOOT_NEXT_RADIO\n# >>> generated\nLeft = INPUT_ON_FOOT_NEXT_RADIO JUMP\n# <<< generated\n");
        let moved = add_action(&doc, "foot", "K", "ON_FOOT_NEXT_RADIO", AddTo::Native).unwrap().0;
        assert_eq!(moved.text(), doc.text().replace("INPUT_ON_FOOT_NEXT_RADIO ", ""));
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

    #[test]
    fn tool_aim_only_moves_to_keys_the_game_will_accept() {
        let d = def();
        let name = "aim_look_key";
        for key in ["WheelUp", "wheeldown", "W", "Mouse2", "Mouse3", "LAlt", "Num8"] {
            assert!(set_option(&d, "options", name, key).is_err(), "{key}");
        }
        for key in ["", "Mouse5", "I"] {
            let (next, _) = set_option(&d, "options", name, key).unwrap();
            assert_eq!(Model::build(&next).option(name), Some(key));
        }
    }

    #[test]
    fn tool_aim_follows_active_groups_and_final_key_overrides() {
        let ini = "[options]\naim_look_key = U\n[groups]\n@A = key:O\n@A = key:J\n@B = @A\n[foot]\nC = @B\n";
        let set = |text, k| set_option(&Doc::parse(text), "options", "aim_look_key", k);
        assert!(set(ini, "O").is_err());
        assert!(set(ini, "J").is_ok());
        assert!(set(&format!("{ini}C = JUMP\n"), "O").is_ok());
    }

    #[test]
    fn an_existing_tool_aim_conflict_is_reported_without_removing_the_binding() {
        let d = Doc::parse("[options]\naim_look_key = O\n[foot]\nC = hold:key:O\n");
        let m = Model::build(&d);
        assert!(m.issues.iter().any(|(line, _)| *line == 1));
        let (fixed, _) = set_option(&d, "options", "aim_look_key", "J").unwrap();
        assert!(Model::build(&fixed).issues.is_empty());
        assert_eq!(fixed.text(), d.text().replace("= O", "= J"));
    }
}
