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
    for line in text.lines() {
        match header_name(line) {
            Some(name) => out.push(Section { name, header: Some(line.to_string()), lines: Vec::new() }),
            None => out.last_mut().expect("one section").lines.push(line.to_string()),
        }
    }
    out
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

/// Whether two files bind the same (comments, spacing and order aside).
pub fn same_bindings_text(a: &str, b: &str) -> bool {
    same_bindings(&parse(a), &parse(b))
}

fn same_bindings(a: &[Section], b: &[Section]) -> bool {
    let names: BTreeSet<&str> = a.iter().chain(b).filter(|s| !s.entries().is_empty()).map(|s| s.name.as_str()).collect();
    names.into_iter().all(|n| match (find(a, n), find(b, n)) {
        (Some(x), Some(y)) => counts(x.entries()) == counts(y.entries()),
        _ => false,
    })
}

/// Keys whose lines differ between the user's section and the base's (added, removed, edited).
fn changed_keys(user: &Section, base: Option<&Section>) -> BTreeSet<String> {
    let cu = counts(user.entries());
    let cb = counts(base.map(|b| b.entries()).unwrap_or_default());
    let mut keys = BTreeSet::new();
    for ((k, v), n) in &cu {
        if cb.get(&(k.clone(), v.clone())).copied().unwrap_or(0) < *n {
            keys.insert(k.clone());
        }
    }
    for ((k, v), n) in &cb {
        if cu.get(&(k.clone(), v.clone())).copied().unwrap_or(0) < *n {
            keys.insert(k.clone());
        }
    }
    keys
}

/// The new default with the user's changes (relative to `base`) put back; and what was kept,
/// per section.
pub fn merge(user_text: &str, base_text: &str, new_text: &str) -> (String, Vec<(String, Vec<String>)>) {
    let (user, base, new) = (parse(user_text), parse(base_text), parse(new_text));
    let mut kept = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for sec in &new {
        if let Some(h) = &sec.header {
            out.push(h.clone());
        }
        let u = find(&user, &sec.name);
        let keys = u.map(|u| changed_keys(u, find(&base, &sec.name))).unwrap_or_default();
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
        out.extend(tail);
        if !keys.is_empty() {
            let name = if sec.name.is_empty() { "(top)".to_string() } else { sec.name.clone() };
            kept.push((name, keys.into_iter().collect()));
        }
    }
    // Sections only the user has (or the new default dropped but the user changed).
    for sec in &user {
        if sec.header.is_none() || find(&new, &sec.name).is_some() {
            continue;
        }
        if let Some(b) = find(&base, &sec.name) {
            if changed_keys(sec, Some(b)).is_empty() {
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
    if best.0 == "current" && same_bindings(&parse(&text), &user) {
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
