//! Brings a user's truekeys.ini up to a newer default, keeping the user's own changes
//! (patcher/ini_upgrade.py does the same for the patcher; the two follow the same rules).
//!
//! The defaults ever shipped are known (config/previous/ plus the current one). The user's file
//! started from one of them: the one it shares the most binding lines with. Per section, compared
//! with that default:
//! - a key whose lines the user didn't touch takes the new default's lines;
//! - a key the user changed, added or emptied keeps the user's lines exactly;
//! - sections the user added stay; a section the new default dropped stays only if the user changed it.
//!
//! The result is the new default's text (its comments and order) with those keys put back.

use std::collections::{BTreeMap, BTreeSet};

/// A section: its name (lower case; "" for the lines before the first header), its header line,
/// its lines.
#[derive(Clone, Debug)]
struct Section {
    name: String,
    header: Option<String>,
    lines: Vec<String>,
}

/// `[name]` or `[name : parent]`, optionally followed by a comment.
fn header_name(line: &str) -> Option<String> {
    let s = line.trim();
    let rest = s.strip_prefix('[')?;
    let close = rest.find(']')?;
    let after = rest[close + 1..].trim();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let inner = &rest[..close];
    let name = inner.split(':').next()?.trim();
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

/// (key, value) of a binding line: value without its comment, spaces collapsed. None for comments
/// and blanks.
fn entry(line: &str) -> Option<(String, String)> {
    let s = line.trim();
    if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
        return None;
    }
    let (key, value) = s.split_once('=')?;
    let value = value.split('#').next().unwrap_or("");
    Some((key.trim().to_string(), value.split_whitespace().collect::<Vec<_>>().join(" ")))
}

impl Section {
    fn entries(&self) -> Vec<(String, String)> {
        self.lines.iter().filter_map(|l| entry(l)).collect()
    }

    fn user_lines(&self, key: &str) -> Vec<String> {
        self.lines.iter().filter(|l| entry(l).is_some_and(|(k, _)| k == key)).cloned().collect()
    }

    fn first_index(&self, key: &str) -> usize {
        self.lines.iter().position(|l| entry(l).is_some_and(|(k, _)| k == key)).unwrap_or(usize::MAX)
    }
}

fn parse(text: &str) -> Vec<Section> {
    let mut out = vec![Section { name: String::new(), header: None, lines: Vec::new() }];
    let mut current = 0;
    for line in text.lines() {
        if let Some(name) = header_name(line) {
            // The game appends bindings in file order. The last header sets the parent.
            current = out.iter().position(|s| s.name == name).unwrap_or_else(|| {
                out.push(Section { name, header: None, lines: Vec::new() });
                out.len() - 1
            });
            out[current].header = Some(line.to_string());
        } else {
            out[current].lines.push(line.to_string());
        }
    }
    out
}

fn parent(s: Option<&Section>) -> Option<&str> {
    let header = s?.header.as_deref()?.split_once(']')?.0;
    Some(header.split_once(':')?.1.trim())
}

fn find<'a>(sections: &'a [Section], name: &str) -> Option<&'a Section> {
    sections.iter().find(|s| s.name == name)
}

/// Each distinct item with how many times it appears (a multiset).
fn counts(entries: Vec<(String, String)>) -> BTreeMap<(String, String), usize> {
    let mut m = BTreeMap::new();
    for e in entries {
        *m.entry(e).or_insert(0) += 1;
    }
    m
}

/// How many binding lines two files share.
fn common(a: &[Section], b: &[Section]) -> usize {
    a.iter()
        .filter_map(|s| find(b, &s.name).map(|t| (s, t)))
        .map(|(s, t)| {
            let (cs, ct) = (counts(s.entries()), counts(t.entries()));
            cs.iter().map(|(e, n)| (*n).min(ct.get(e).copied().unwrap_or(0))).sum::<usize>()
        })
        .sum()
}

// Match the controls parser's separators and the aliases in data/actions.tsv.
fn words(value: &str) -> impl Iterator<Item = &str> {
    value.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty())
}

fn matches_action(word: &str, action: &str) -> bool {
    let name = word.trim_start_matches("INPUT_").to_ascii_uppercase();
    let id = name.strip_prefix("ID_").map(|n| n.trim_start_matches('0'));
    name == action || matches!((id, action),
        (Some("3B"), "SPECIAL_ABILITY")
        | (Some("13D"), "MELEE_GRAPPLE") | (Some("13E"), "MELEE_GRAPPLE_RELEASE")
        | (Some("327"), "MINIGAME_ARCADE_SURVIVOR_SPRINT") | (Some("329"), "MINIGAME_ARCADE_SURVIVOR_MEDKIT"))
}

// The first native source determines the keycap. Focus also sends its
// first key to hidden mappings. Keep an existing pair in the user's order
// when an update appends one of the keys at the end of the section.
const ORDERED: [&str; 3] = ["MELEE_GRAPPLE_RELEASE", "MINIGAME_ARCADE_SURVIVOR_MEDKIT", "SPECIAL_ABILITY"];

fn sources(lines: &[String], action: &str) -> Vec<(usize, String)> {
    lines.iter().enumerate().filter_map(|(index, line)| {
        let (key, value) = entry(line)?;
        let found = words(&value).any(|w| matches_action(w, action));
        found.then_some((index, key))
    }).collect()
}

fn keep_source_order(user: &Section, lines: &mut [String], action: &str) {
    let (before, after) = (sources(&user.lines, action), sources(lines, action));
    let ([(_, first), (_, second)], [(a, x), (b, y)]) = (&before[..], &after[..]) else { return };
    if first == y && second == x && first != second {
        // Move the key's preceding lines too, preserving their file order.
        lines[*a..=*b].sort_by_key(|line| !entry(line).is_some_and(|(key, _)| key == *first));
    }
}

/// Whether two files have the same bindings, ignoring comments and spacing.
pub fn same_bindings_text(a: &str, b: &str) -> bool {
    same_bindings(&parse(a), &parse(b))
}

// An option written twice takes its last value.
fn by_key(s: &Section) -> BTreeMap<String, Vec<String>> {
    let mut m = BTreeMap::new();
    for (key, value) in s.entries() {
        m.entry(key).or_insert_with(Vec::new).push(value);
    }
    m
}

fn same_bindings(a: &[Section], b: &[Section]) -> bool {
    let source_keys = |s: &Section, action: &str| sources(&s.lines, action).into_iter().map(|(_, key)| key);
    let names: BTreeSet<&str> = a.iter().chain(b)
        .filter(|s| !s.entries().is_empty() || parent(Some(s)).is_some())
        .map(|s| s.name.as_str()).collect();
    names.into_iter().all(|n| match (find(a, n), find(b, n)) {
        (Some(x), Some(y)) => parent(Some(x)) == parent(Some(y)) && by_key(x) == by_key(y)
            && (n != "native" || ORDERED.iter().all(|a| source_keys(x, a).eq(source_keys(y, a)))),
        _ => false,
    })
}

fn changed_keys(user: &Section, base: Option<&Section>) -> BTreeSet<String> {
    let u = by_key(user);
    let b = base.map(by_key).unwrap_or_default();
    u.keys().chain(b.keys()).filter(|k| u.get(*k) != b.get(*k)).cloned().collect()
}

// Groups, unlike ordinary bindings, can only use groups defined earlier.
// An added helper otherwise ends up after the stock group that refers to it.
fn keep_group_order(user: &Section, lines: &mut [String]) {
    let name = |key: &str| key.trim_start_matches('@').to_ascii_uppercase();
    let mut order = BTreeMap::new();
    for (i, (key, _)) in user.entries().into_iter().enumerate() {
        order.entry(name(&key)).or_insert(i);
    }
    for i in 0..lines.len() {
        while let Some((key, value)) = entry(&lines[i]) {
            let Some(rank) = order.get(&name(&key)) else { break };
            let dependency = words(&value).find_map(|word| {
                let group = word.rsplit(':').next()?.strip_prefix('@')?.to_ascii_uppercase();
                // Only restore an order the user had. Each move lowers the rank,
                // so a circular or missing reference can't keep this loop running.
                if order.get(&group)? >= rank {
                    return None;
                }
                lines.iter().position(|line| entry(line).is_some_and(|(k, _)| name(&k) == group)).filter(|&at| at > i)
            });
            let Some(at) = dependency else { break };
            lines[i..=at].rotate_right(1);
        }
    }
}

// An edited [native] key keeps all its lines. If one word moved to
// separate it from another action, copying the old line can put it on
// both keys again. Limit this to the two splits with known conflicts.
fn separate_native(lines: &mut Vec<String>, start: usize, user: &[Section], base: &Section, new: &Section, defaults: &[Section], changed: &BTreeSet<String>) {
    let Some(u) = find(user, "native") else { return };
    let keys = |s: &Section, action: &str| -> BTreeSet<String> {
        sources(&s.lines, action).into_iter().map(|(_, key)| key.to_ascii_uppercase()).collect()
    };
    for (action, other) in [
        ("MELEE_GRAPPLE_RELEASE", "MELEE_GRAPPLE"),
        ("MINIGAME_ARCADE_SURVIVOR_MEDKIT", "MINIGAME_ARCADE_SURVIVOR_SPRINT"),
    ] {
        let (old, next) = (keys(base, action), keys(new, action));
        if old.len() != 1 || next.len() != 1 || old == next || old.is_disjoint(&keys(base, other)) {
            continue;
        }
        // A deletion, a remap or an already separated pair is intentional.
        let mut keep = keys(u, action);
        // A later [native] section can add a personal binding while the
        // original line still contains both actions. Keep the personal key.
        let shared = !keep.is_disjoint(&old) && !old.is_disjoint(&keys(u, other));
        if shared {
            keep.retain(|key| !old.contains(key));
        }
        if shared && keep.is_empty() {
            keep = next;
            let dest = keep.first().unwrap();
            let alias = format!("KEY:{dest}");
            let busy = changed.iter().any(|k| k.eq_ignore_ascii_case(dest)) || user.iter().any(|s| {
                s.entries().iter().any(|(k, v)| {
                    (matches!(s.name.as_str(), "common" | "foot" | "aim" | "melee")
                        && k.eq_ignore_ascii_case(dest))
                        || (s.name == "options" && k.ends_with("_key") && v.eq_ignore_ascii_case(dest))
                        || (words(v.as_str()).any(|w| w.to_ascii_uppercase().ends_with(&alias))
                            && !find(defaults, &s.name).is_some_and(|d| d.entries().contains(&(k.clone(), v.clone()))))
                })
            });
            if busy {
                // Prefer an unused typing key to losing the action. Avoid
                // aliases, empty masks, hotkeys and both sets of defaults.
                let mut taken = BTreeSet::new();
                for (k, v) in user.iter().chain(defaults).flat_map(Section::entries)
                    .chain(lines[start..].iter().filter_map(|l| entry(l)))
                {
                    taken.insert(k.to_ascii_uppercase());
                    for word in words(v.as_str()) {
                        taken.insert(word.rsplit(':').next().unwrap_or(word).to_ascii_uppercase());
                    }
                }
                let free = ('A'..='Z').chain('0'..='9').map(String::from)
                    .chain((0..=9).map(|n| format!("Num{n}")))
                    .find(|k| !taken.contains(&k.to_ascii_uppercase()));
                match &free {
                    Some(key) => lines.push(format!("{key} = {action}   # {dest} is in use")),
                    None => lines.push(format!("# Assign {action} in the editor. {dest} is in use.")),
                }
                keep = free.into_iter().map(|k| k.to_ascii_uppercase()).collect();
            }
        }
        let section = lines.split_off(start);
        for line in section {
            if let Some((key, value)) = entry(&line) {
                let words: Vec<_> = words(&value).collect();
                if !keep.contains(&key.to_ascii_uppercase()) && words.iter().any(|w| matches_action(w, action)) {
                    let rest: Vec<_> = words.into_iter().filter(|w| !matches_action(w, action)).collect();
                    if !rest.is_empty() {
                        let comment = line.find('#').map_or(String::new(), |i| format!("  {}", &line[i..]));
                        lines.push(format!("{key} = {}{comment}", rest.join(" ")));
                    }
                    continue;
                }
            }
            lines.push(line);
        }
    }
}

#[allow(dead_code)]
#[path = "../../crates/controls/src/key_codes.rs"]
mod codes;

// Only consider direct holds. A second layer, including one hidden in a group,
// can mask the alias. The vehicle toggle and timed station changes are different.
fn foot_radio_hold(value: &str) -> bool {
    let layer = |w: &str| w.strip_prefix("layer:").is_some_and(|s| s.eq_ignore_ascii_case("radio"));
    words(value).any(layer)
        && !words(value).any(|w| w.contains('@') || (w.contains("layer:") && !layer(w)))
        && words(value).any(|w| w.strip_prefix("hold:").unwrap_or(w).strip_prefix("key:")
            .is_some_and(|k| codes::key_code(k) == codes::key_code("F15")))
}

fn keep_foot_radio(
    out: &mut Vec<String>,
    mut foot: std::ops::Range<usize>,
    radio: std::ops::Range<usize>,
    user: &Section,
    changed: &BTreeSet<String>,
) {
    let personal = |(k, v): &(String, String)| changed.contains(k) && foot_radio_hold(v);
    let keys: BTreeSet<_> = user.entries().iter().filter(|e| personal(e))
        .filter_map(|(k, _)| codes::key_code(k))
        .filter(|c| *c < codes::WHEEL_UP && !(0x7C..=0x87).contains(c)) // no wheel pulses or internal slots
        .collect();
    let mut moved = false;
    for code in keys {
        let same = |line: &str| entry(line).is_some_and(|(k, _)| codes::key_code(&k) == Some(code));
        let before: Vec<_> = user.lines.iter().filter(|l| same(l)).collect();
        let slots: Vec<_> = foot.clone().filter(|&i| same(&out[i])).collect();
        let Some(&last) = slots.last() else { continue };
        // The parser takes the last line for a physical key, but the merge groups
        // by spelling. Restore the user's order only if all the same lines survived.
        if before.len() > 1 && before.len() == slots.len() {
            let mut old = before.clone();
            let mut new: Vec<_> = slots.iter().map(|&i| &out[i]).collect();
            old.sort_unstable();
            new.sort_unstable();
            if old == new {
                for (&i, line) in slots.iter().zip(&before) {
                    out[i].clone_from(line);
                }
            }
        }
        if before.last().copied() == Some(&out[last]) && entry(&out[last]).as_ref().is_some_and(personal)
            && !out[radio.clone()].iter().any(|l| same(l)) {
            moved = true;
        }
    }
    // Skip only a newly added default. Keep any explicit second opener or empty mask.
    if moved {
        if let Some(i) = foot.find(|&i| entry(&out[i]).is_some_and(|(k, v)|
            v == "key:F15 layer:radio" && user.user_lines(&k).is_empty())) {
            out.remove(i);
        }
    }
}

/// The new default with the user's changes (relative to `base`) put back; and what was kept,
/// per section.
pub fn merge(user_text: &str, base_text: &str, new_text: &str) -> (String, Vec<(String, Vec<String>)>) {
    let (user, base, new) = (parse(user_text), parse(base_text), parse(new_text));
    let mut kept = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let (mut foot, mut radio) = (None, None);
    for sec in &new {
        let u = find(&user, &sec.name);
        let b = find(&base, &sec.name);
        let source = u.filter(|_| parent(u) != parent(b)).unwrap_or(sec);
        if let Some(h) = &source.header {
            out.push(h.clone());
        }
        let keys = u.map(|u| changed_keys(u, b)).unwrap_or_default();
        let start = out.len();
        let mut lines = sec.lines.clone();
        // Trailing blank lines stay at the section's end, after anything appended.
        let mut tail = Vec::new();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            tail.insert(0, lines.pop().expect("a last line"));
        }
        let mut placed = BTreeSet::new();
        for line in lines {
            match entry(&line) {
                Some((k, _)) if keys.contains(&k) => {
                    if placed.insert(k.clone()) {
                        out.extend(u.expect("keys come from the user's section").user_lines(&k));
                    }
                }
                _ => out.push(line),
            }
        }
        if let Some(u) = u {
            let mut rest: Vec<&String> = keys.iter().filter(|k| !placed.contains(*k)).collect();
            rest.sort_by_key(|k| u.first_index(k));
            for k in rest {
                out.extend(u.user_lines(k));
            }
        }
        if sec.name == "foot" && !keys.is_empty() {
            foot = u.map(|s| (start..out.len(), s, keys.clone()));
        }
        if sec.name == "radio" {
            radio = Some(start..out.len());
        }
        if sec.name == "groups" && !keys.is_empty() {
            keep_group_order(u.expect("keys come from the user's section"), &mut out[start..]);
        }
        if sec.name == "native" {
            if let Some(base) = b {
                separate_native(&mut out, start, &user, base, sec, &new, &keys);
            }
            if let Some(u) = u {
                for action in ORDERED {
                    keep_source_order(u, &mut out[start..], action);
                }
            }
        }
        out.extend(tail);
        if !keys.is_empty() {
            let name = if sec.name.is_empty() { "(top)".to_string() } else { sec.name.clone() };
            kept.push((name, keys.into_iter().collect()));
        }
    }
    if let (Some((rows, u, keys)), Some(layer)) = (foot, radio) {
        keep_foot_radio(&mut out, rows, layer, u, &keys);
    }
    // Sections only the user has (or the new default dropped but the user changed).
    for sec in &user {
        if sec.header.is_none() || find(&new, &sec.name).is_some() {
            continue;
        }
        if let Some(b) = find(&base, &sec.name) {
            if parent(Some(sec)) == parent(Some(b)) && changed_keys(sec, Some(b)).is_empty() {
                continue;
            }
        }
        out.push(String::new());
        out.push(sec.header.clone().expect("checked above"));
        out.extend(sec.lines.iter().cloned());
        kept.push((sec.name.clone(), vec!["(whole section)".to_string()]));
    }
    let mut text = out.join("\n");
    if new_text.ends_with('\n') && !text.ends_with('\n') {
        text.push('\n');
    }
    (text, kept)
}

/// What an upgrade comes to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Already the new default's bindings (or only the user's own changes on it): nothing to write.
    Current,
    /// The new text, the default it started from, what of the user's was kept.
    Upgraded { text: String, from: String, kept: Vec<(String, Vec<String>)> },
}

/// Upgrades `user_text` to `new_text`, given the earlier defaults `(name, text)` in shipping order.
pub fn upgrade(user_text: &str, new_text: &str, previous: &[(&str, &str)]) -> Outcome {
    let (user, new) = (parse(user_text), parse(new_text));
    if same_bindings(&user, &new) {
        return Outcome::Current;
    }
    let mut defaults: Vec<(&str, &str)> = previous.to_vec();
    defaults.push(("current", new_text));
    // The most lines in common; on a tie the earlier default (as ini_upgrade.py's max()).
    let mut best = defaults[0];
    let mut best_n = common(&user, &parse(best.1));
    for d in &defaults[1..] {
        let n = common(&user, &parse(d.1));
        if n > best_n {
            best = *d;
            best_n = n;
        }
    }
    let (text, kept) = merge(user_text, best.1, new_text);
    // An earlier default can tie with the current one when only comments changed.
    // Avoid overwriting personal notes and adding a backup on every reinstall.
    let current = best.0 == "current" || same_bindings(&parse(best.1), &new);
    if text == user_text || (current && same_bindings(&parse(&text), &user)) {
        return Outcome::Current;
    }
    Outcome::Upgraded { text, from: best.0.to_string(), kept }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload;

    fn bindings(text: &str, section: &str) -> Vec<(String, String)> {
        find(&parse(text), section).map(Section::entries).unwrap_or_default()
    }

    fn first() -> &'static str {
        payload::PREVIOUS_INIS[0].1
    }

    fn run(text: &str) -> Outcome {
        upgrade(text, payload::INI, payload::PREVIOUS_INIS)
    }

    #[test]
    fn untouched_old_default_becomes_the_new_one() {
        match run(first()) {
            Outcome::Upgraded { text, .. } => assert_eq!(text, payload::INI),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_personal_auto_camera_is_not_an_old_default() {
        let user = payload::INI.replace("vehicle_auto_center = off", "vehicle_auto_center = auto  # mine");
        assert!(user.contains("vehicle_auto_center = auto"));
        assert_eq!(run(&user), Outcome::Current);
    }

    #[test]
    fn users_changes_stay_and_new_bindings_arrive() {
        let old = first().replacen("tap_ms = 120", "tap_ms = 90", 1).replacen("\n[foot]\n", "\n[foot]\nF5 = JUMP   # mine\n", 1);
        let Outcome::Upgraded { text, kept, .. } = run(&old) else { panic!("not upgraded") };
        let options = bindings(&text, "options");
        assert!(options.contains(&("tap_ms".into(), "90".into())));
        assert!(!options.contains(&("tap_ms".into(), "120".into())));
        assert!(text.contains("F5 = JUMP   # mine"));
        assert!(bindings(&text, "vehicle").contains(&("Q".into(), "toggle:key:F15 toggle:layer:radio".into())));
        assert!(text.contains("[radio : -]"));
        assert!(kept.iter().any(|(_, keys)| keys.iter().any(|k| k == "tap_ms")), "{kept:?}");
    }

    #[test]
    fn a_key_the_user_removed_stays_removed() {
        let lines: Vec<&str> = first().split_inclusive('\n').filter(|l| !l.starts_with("Mouse3 = key:C")).collect();
        assert_ne!(lines.len(), first().split_inclusive('\n').count());
        let Outcome::Upgraded { text, .. } = run(&lines.concat()) else { panic!("not upgraded") };
        assert!(!bindings(&text, "foot").iter().any(|(k, _)| k == "Mouse3"));
    }

    #[test]
    fn focus_remaps_keep_the_physical_key_ahead_of_the_helper() {
        let old = "[native]\nCapsLock = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY\n[common]\nCapsLock = key:F14\n";
        let new = format!("{old}[options]\nlog = off\n");
        for key in ["Mouse4", "Mouse5", "J"] {
            let user = format!("[native]\n{key} = SHOVE\n{key} = INPUT_SPECIAL_ABILITY  # mine\n[native]\nF14 = SPECIAL_ABILITY\n[common]\n{key} = key:F14\n");
            let (text, _) = merge(&user, old, &new);
            assert!(text.contains(&format!("{key} = SHOVE\n{key} = INPUT_SPECIAL_ABILITY  # mine\nF14 = SPECIAL_ABILITY\n")), "{text}");
            assert!(text.contains(&format!("{key} = key:F14\n")));
            assert_eq!(upgrade(&text, &new, &[("old", old)]), Outcome::Current);
        }
        let removed = old.replace("F14 = SPECIAL_ABILITY\n", "");
        assert!(!merge(&removed, old, &new).0.contains("F14 = SPECIAL_ABILITY"));
        let reversed = old.replace("CapsLock = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY", "F14 = SPECIAL_ABILITY\nCapsLock = SPECIAL_ABILITY");
        assert!(!same_bindings_text(&reversed, old));
        assert!(merge(&reversed, old, &new).0.starts_with(&reversed));
    }

    #[test]
    fn update_adds_studio_keys_without_overwriting_mapped_or_unbound_ones() {
        let base = include_str!("../../config/previous/059-19ec449.ini");
        let old = format!("{base}\n[photo : -]\nJ = LOOK_LR*-0.8\nI =\n");
        let Outcome::Upgraded { text, .. } = run(&old) else { panic!("not upgraded") };
        let photo = bindings(&text, "photo");
        assert!(photo.contains(&("J".into(), "LOOK_LR*-0.8".into())));
        assert!(photo.contains(&("I".into(), String::new())));
        assert!(photo.contains(&("K".into(), "LOOK_UD*0.65".into())));
        assert!(photo.contains(&("L".into(), "LOOK_LR*0.65".into())));
        assert_eq!(photo.len(), 4);
        assert_eq!(run(&text), Outcome::Current);
    }

    #[test]
    fn keep_personal_groups_before_the_stock_groups_that_use_them() {
        let old = "[groups]\n@LS_UP = MOVE_UD*-1\n[foot]\nW = @LS_UP\n";
        let new = format!("{old}[options]\nlog = off\n");
        let user = "[groups]\n@UP = MOVE_UP_ONLY  # my layout\n@FORWARD = @up\n\
                    [groups]\n@LS_UP = @FORWARD,MOVE_UD*-1\n[foot]\nZ = @LS_UP\n";
        let (text, _) = merge(user, old, &new);
        assert!(text.contains("@UP = MOVE_UP_ONLY  # my layout\n@FORWARD = @up\n@LS_UP = @FORWARD,MOVE_UD*-1\n"), "{text}");
        assert!(text.contains("Z = @LS_UP\n"));
        assert_eq!(upgrade(&text, &new, &[("old", old)]), Outcome::Current);
        // Do not guess at missing groups or try to repair circular input.
        let cycle = "[groups]\n@LS_UP = @OTHER\n@OTHER = @LS_UP\n";
        assert!(merge(cycle, old, &new).0.starts_with(cycle));
    }

    #[test]
    fn repeated_options_keep_the_effective_last_value() {
        let old = "[options]\nvodka = off\n[options]\nvodka = on\n";
        let user = "[options]\nvodka = on\n[options]\nvodka = off\n";
        let new = "[options]\nvodka = on\noverlay_key =\n";
        assert!(!same_bindings_text(user, old));
        let (text, _) = merge(user, old, new);
        assert_eq!(text, "[options]\nvodka = on\nvodka = off\noverlay_key =\n");
    }

    #[test]
    fn inheritance_is_part_of_a_binding_even_in_an_empty_section() {
        let old = "[car : vehicle]\n";
        let new = "[car : -]\n";
        assert!(!same_bindings_text(old, new));
        assert!(matches!(upgrade(old, new, &[("old", old)]), Outcome::Upgraded { text, .. } if text == new));
        assert!(merge(new, old, "[bike]\n").0.contains("[car : -]"));
    }

    #[test]
    fn a_custom_file_is_not_rewritten_on_a_comment_only_default_tie() {
        let prior = "# earlier\n[foot]\nF5 = JUMP\n";
        let new = "# current\n[foot]\nF5 = JUMP\n";
        let user = "# mine\n[foot]\nF5 = JUMP\nF6 = COVER\n";
        assert_eq!(upgrade(user, new, &[("earlier", prior)]), Outcome::Current);
    }

    #[test]
    fn repeated_sections_keep_keys_from_both_blocks() {
        let first_block = first().replacen("\n[foot]\n", "\n[foot]\nF5 = LOOK_BEHIND   # mine\n", 1);
        let user = format!("{first_block}\n[foot : -]\nF6 = JUMP  # added later\n[native]\nF7 = COVER\n[options]\nvodka = on\n");
        let Outcome::Upgraded { text, .. } = run(&user) else { panic!("not upgraded") };
        for line in ["F5 = LOOK_BEHIND   # mine", "F6 = JUMP  # added later", "F7 = COVER", "vodka = on"] {
            assert_eq!(text.lines().filter(|s| *s == line).count(), 1, "{line}");
        }
        assert!(text.contains("[foot : -]"), "preserve the user's last parent");
        assert!(text.contains("[radio : -]"), "still bring in new defaults");
        assert_eq!(run(&text), Outcome::Current);
    }

    #[test]
    fn repeated_keys_keep_their_order_across_sections() {
        let user = "[menu]\nEnter = FRONTEND_ACCEPT\n[mouse]\nsensitivity = 1\n[menu]\nEnter = MAP_MENU_ACCEPT\n";
        let base = "[menu]\nEnter = FRONTEND_ACCEPT\n";
        let new = "[menu]\nEnter = GAME_MENU_ACCEPT\n[mouse]\nsensitivity = 1\n";
        let (merged, _) = merge(user, base, new);
        assert!(merged.contains("Enter = FRONTEND_ACCEPT\nEnter = MAP_MENU_ACCEPT\n"), "{merged}");
        assert!(!merged.contains("Enter = GAME_MENU_ACCEPT"));
        assert!(!same_bindings_text(user, &format!("{base}[mouse]\nsensitivity = 1\n")));
    }

    #[test]
    fn moved_release_stays_separate_when_another_word_on_the_old_key_was_edited() {
        let base = "[native]\nR = RELOAD MELEE_GRAPPLE MELEE_GRAPPLE_RELEASE\n";
        let new = "[native]\nR = RELOAD MELEE_GRAPPLE\nJ = MELEE_GRAPPLE_RELEASE\n";
        for (change, expected) in [
            ("[native]\nR = SHOVE\n", Some("J")),
            ("[native]\nR = SHOVE\nF7 = MELEE_GRAPPLE_RELEASE\n", Some("F7")),
            ("[native]\nJ = THROW_CANCEL\n", Some("A")),
            ("[foot]\nJ = key:G\n", Some("A")),
            ("[options]\naim_key = J\n", Some("A")),
            ("[photo : -]\nJ = LOOK_LR*-0.65\n", Some("J")),
            ("[foot]\nJ = key:A\nb =\n[options]\naim_look_key = C\n", Some("D")),
        ] {
            let (out, _) = merge(&format!("{base}{change}"), base, new);
            let owners: Vec<_> = bindings(&out, "native").into_iter()
                .filter(|(_, v)| v.split_whitespace().any(|w| w == "MELEE_GRAPPLE_RELEASE"))
                .map(|(k, _)| k).collect();
            assert_eq!(owners, expected.into_iter().collect::<Vec<_>>(), "{out}");
            assert!(out.contains(change.lines().last().unwrap()));
        }
        for own in ["", "F6 = MELEE_GRAPPLE_RELEASE\n"] {
            let custom = format!("[native]\nR = MELEE_GRAPPLE\n{own}");
            let (out, _) = merge(&custom, base, new);
            assert!(same_bindings_text(&out, &custom), "{out}");
        }
    }

    #[test]
    fn an_unchanged_pair_keeps_its_source_order_across_native_sections() {
        let old = "[native]\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n";
        let new = format!("{old}J = MELEE_GRAPPLE_RELEASE\n");
        let custom = "[native]\nF6 = INPUT_ID_329\n";
        for user in [format!("{custom}{old}"), format!("{old}{custom}")] {
            let (out, _) = merge(&user, old, &new);
            assert!(same_bindings_text(&out, &format!("{user}J = MELEE_GRAPPLE_RELEASE\n")));
            assert_eq!(out.find("F6 =").unwrap() < out.find("LShift =").unwrap(), user.starts_with(custom), "{out}");
            assert_eq!(upgrade(&out, &new, &[("old", old)]), Outcome::Current);
        }
    }

    #[test]
    fn split_actions_honor_numeric_names_and_comma_separated_targets() {
        let old = "[native]\nR = MELEE_GRAPPLE MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n";
        let new = "[native]\nR = MELEE_GRAPPLE\nJ = MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n";
        let user = "[native]\nR = RELOAD,ID_13d,INPUT_ID_0013E # mine\nLShift = ID_327,ID_329\n[foot]\nX = tap:key:J,key:A\n";
        let (text, _) = merge(user, old, new);
        assert!(text.contains("R = RELOAD ID_13d  # mine\n"), "{text}");
        assert!(text.contains("B = MELEE_GRAPPLE_RELEASE"), "{text}");
        assert!(text.contains("LShift = ID_327\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n"), "{text}");
        assert!(text.contains("X = tap:key:J,key:A\n"));
        assert_eq!(upgrade(&text, new, &[("old", old)]), Outcome::Current);
        let custom = format!("{old}[native]\nF7 = ID_013E\n");
        let (text, _) = merge(&custom, old, new);
        assert!(text.contains("F7 = ID_013E\n") && !text.contains("MELEE_GRAPPLE_RELEASE"), "{text}");
    }

    #[test]
    fn two_conflicting_destinations_choose_distinct_unused_keys() {
        let old = "[native]\nR = MELEE_GRAPPLE MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n";
        let new = "[native]\nR = MELEE_GRAPPLE\nJ = MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n[map : -]\nA = key:B\n";
        let user = format!("{old}J = SHOVE\nC = THROW_CANCEL\n");
        let (out, _) = merge(&user, old, new);
        assert!(out.contains("J = SHOVE\n") && out.contains("C = THROW_CANCEL\n"), "{out}");
        assert!(out.contains("D = MELEE_GRAPPLE_RELEASE"), "{out}");
        assert!(out.contains("E = MINIGAME_ARCADE_SURVIVOR_MEDKIT"), "{out}");
        assert_eq!(upgrade(&out, new, &[("old", old)]), Outcome::Current);
    }

    #[test]
    fn update_keeps_a_moved_foot_radio_without_adding_another_opener() {
        for prior in [include_str!("../../config/previous/030-bb083e8.ini"), include_str!("../../config/previous/031-fb73083.ini")] {
            let own = "K = JUMP layer:Radio,key:f15  # mine\n";
            let user = prior.replace("\r\n", "\n").replace("Left = key:F15 layer:radio\n", "")
                .replacen("[foot]\n", &format!("[foot]\n{own}"), 1);
            for profile in [&user, &user.replace('\n', "\r\n")] {
                let Outcome::Upgraded { text, .. } = run(profile) else { panic!("not upgraded") };
                assert!(text.contains(own));
                assert!(!bindings(&text, "foot").iter().any(|(k, _)| k == "Left"));
                assert!(bindings(&text, "vehicle").contains(&("Q".into(), "toggle:key:F15 toggle:layer:radio".into())));
                assert_eq!(run(&text), Outcome::Current);
            }
        }
    }

    #[test]
    fn only_an_effective_personal_hold_replaces_an_incoming_foot_radio() {
        let base = "[foot]\n";
        let default = "Left = key:F15 layer:radio\n";
        let new = format!("{base}{default}[radio : -]\nR = JUMP\n");
        let update = |rows: &str| merge(&format!("{base}{rows}\n"), base, &new).0;
        let moved = "K = key:F15 layer:radio";
        for other in [
            "K = key:F15", "K = layer:radio", "K = toggle:key:F15 toggle:layer:radio",
            "K = ON_FOOT_NEXT_RADIO ON_FOOT_RADIO_ON_OFF", "K = tap:key:F15 layer:radio",
            "F16 = key:F15 layer:radio", "Unknown = key:F15 layer:radio", "R = key:F15 layer:radio",
            "K = key:F15 layer:radio\n[radio : -]\nk =", "K = key:F15 layer:radio\n[foot]\nk =",
            "F1 = key:F15 layer:radio\nF001 =",
            "K = key:F15 layer:radio layer:other\n[other : -]\nK = JUMP",
            "K = key:F15 layer:radio @more\n[groups]\n@more = layer:other\n[other : -]\nK = JUMP",
        ] {
            assert!(update(other).contains(default), "{other}");
        }
        for rows in [
            "K = JUMP\nk =\nK = key:F15 layer:radio", "Mouse4 = hold:key:F15 layer:radio",
            "K = key:F015 layer:radio", "K = key:F15 layer:radio\nJ = key:F15 layer:radio",
        ] {
            let text = update(rows);
            assert!(text.contains(rows) && !text.contains(default), "{text}");
        }
        let disabled = "K = JUMP\nk = key:F15 layer:radio\nK =";
        let text = update(disabled);
        assert!(text.contains(disabled) && text.contains(default));
        for explicit in ["Left =", "Left = JUMP", "Left = key:F15 layer:radio"] {
            let rows = format!("{explicit}\n{moved}");
            assert!(update(&rows).contains(&rows));
        }
    }

    #[test]
    fn current_file_is_left_alone() {
        assert_eq!(run(payload::INI), Outcome::Current);
    }

    #[test]
    fn a_section_of_the_users_own_is_kept() {
        let Outcome::Upgraded { text, .. } = run(&format!("{}\n[mine : -]\nK = JUMP\n", first())) else { panic!("not upgraded") };
        assert!(text.contains("[mine : -]"));
        assert!(bindings(&text, "mine").contains(&("K".into(), "JUMP".into())));
    }
}
