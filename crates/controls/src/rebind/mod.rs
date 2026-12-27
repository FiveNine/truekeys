//! The keys of the in-game key page: which key each function has in truekeys.ini, and moving a
//! function to another key everywhere the file names it.
//!
//! The rule is the file's own: one function, one key. A key another function of the same situation
//! has can only be swapped: that function (and whatever would then clash) goes to the old key.
//! Nothing is left without a key and nothing stays behind on the old one.

pub mod table;

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::config::{canonical_action, is_mouse_button, key_code, key_name, WHEEL_DOWN, WHEEL_UP};
use table::{section_name, section_when, FIXED, HIDDEN_IN, ROWS};

const ESC: u16 = 0x1B;

/// The mod's own keys (F13-F24), which no keyboard has.
pub fn spare(key: u16) -> bool {
    (0x7C..=0x87).contains(&key)
}
fn wheel(key: u16) -> bool {
    key == WHEEL_UP || key == WHEEL_DOWN
}

/// A `Key = words` line of the file.
#[derive(Clone, Debug)]
struct Bind {
    line: usize,
    section: String,
    key: u16,
    words: Vec<String>,
    /// [native]: the words as [`canonical_action`] has them.
    actions: Vec<String>,
}

/// The file, line by line, with its bindings understood.
struct Doc<'a> {
    lines: Vec<&'a str>,
    binds: Vec<Bind>,
    /// Each section and the one it falls through to.
    parents: Vec<(String, Option<String>)>,
    options: Vec<(usize, String, Option<u16>)>,
}

/// `tap:key:F14` -> `key:F14`.
fn bare(word: &str) -> &str {
    let mut w = word;
    while let Some((head, rest)) = w.split_once(':') {
        if !["tap", "short", "hold", "toggle"].contains(&head.split('(').next().unwrap_or("")) {
            break;
        }
        w = rest;
    }
    w
}
/// The key a `key:` word presses.
fn pressed(word: &str) -> Option<u16> {
    key_code(bare(word).strip_prefix("key:")?)
}

impl<'a> Doc<'a> {
    fn new(text: &'a str) -> Self {
        let mut d = Doc { lines: text.split_inclusive('\n').collect(), binds: Vec::new(), parents: Vec::new(), options: Vec::new() };
        let mut section = String::new();
        for (n, raw) in d.lines.iter().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let (name, parent) = h.split_once(':').map_or((h, None), |(a, b)| (a, Some(b.trim())));
                section = name.trim().to_string();
                let parent = match parent {
                    Some("-" | "") => None,
                    Some(p) => Some(p.to_string()),
                    None => (section != "common").then(|| "common".to_string()),
                };
                d.parents.retain(|(s, _)| *s != section);
                d.parents.push((section.clone(), parent));
                continue;
            }
            let Some((key, rest)) = line.split_once('=') else { continue };
            match section.as_str() {
                "" | "groups" | "mouse" => {}
                "options" => d.options.push((n, key.trim().to_string(), key_code(rest))),
                _ => {
                    let Some(key) = key_code(key) else { continue };
                    let words: Vec<String> = rest.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).map(String::from).collect();
                    let actions = if section == "native" { words.iter().map(|w| canonical_action(w)).collect() } else { Vec::new() };
                    d.binds.push(Bind { line: n, section: section.clone(), key, words, actions });
                }
            }
        }
        d
    }

    fn section<'b>(&'b self, section: &'b str) -> impl Iterator<Item = (usize, &'b Bind)> {
        self.binds.iter().enumerate().filter(move |(_, b)| b.section == section)
    }
    /// The key an action has in [native] (its own, not a spare one).
    fn native_key(&self, action: &str) -> Option<u16> {
        let action = canonical_action(action);
        self.section("native").find(|(_, b)| !spare(b.key) && b.actions.contains(&action)).map(|(_, b)| b.key)
    }
    fn option(&self, name: &str) -> Option<&(usize, String, Option<u16>)> {
        self.options.iter().rev().find(|(_, n, _)| n == name)
    }
    /// The section behind `section` for a key it doesn't name.
    fn behind(&self, section: &str) -> Option<&str> {
        match section {
            "aim" | "melee" | "pool_ball" | "pool_cue" => Some("foot"),
            "talk" | "radio" => Some("vehicle"),
            "map" | "photo" => Some("menu"),
            s => self.parents.iter().find(|(n, _)| n == s)?.1.as_deref(),
        }
    }
}

/// Where a function is in a file.
#[derive(Clone, Debug, Default)]
struct Place {
    key: Option<u16>,
    /// Bindings (indexes) that go with it, and those taken out when it moves.
    lines: Vec<usize>,
    dropped: Vec<usize>,
}

fn marks(row: usize) -> impl Iterator<Item = (&'static str, &'static str)> {
    ROWS[row].lines.split_whitespace().filter_map(|l| l.split_once('='))
}

/// `word` is `mark`; a file from before an action's name was known has its number (`ID_2FE*-1`).
fn is_word(word: &str, mark: &str) -> bool {
    let word = bare(word);
    let (name, by) = word.split_at(word.find('*').unwrap_or(word.len()));
    word == mark || (name.starts_with("ID_") && mark.strip_suffix(by).is_some_and(|m| m == canonical_action(name)))
}

fn is_marked(doc: &Doc, b: &Bind, mark: &str) -> bool {
    match mark.strip_prefix('>') {
        Some(action) => doc.native_key(action).is_some_and(|k| k != b.key && b.words.iter().any(|w| pressed(w) == Some(k))),
        None if mark == "~" => !b.words.is_empty() && b.words.iter().all(|w| pressed(w) == Some(b.key)),
        None => match mark.strip_prefix('^') {
            Some(first) => b.words.first().is_some_and(|w| is_word(w, first)),
            None => b.words.iter().any(|w| is_word(w, mark)),
        },
    }
}

fn place(doc: &Doc, row: usize) -> Place {
    let r = &ROWS[row];
    let mut p = Place { key: r.native.split_whitespace().find_map(|a| doc.native_key(a)), ..Place::default() };
    if p.key.is_none() {
        p.key = marks(row)
            .filter(|(_, m)| *m != "~" && !m.starts_with('!'))
            .find_map(|(s, m)| doc.section(s).find(|(_, b)| is_marked(doc, b, m)).map(|(_, b)| b.key));
    }
    if p.key.is_none() && !r.option.is_empty() {
        p.key = doc.option(r.option).and_then(|o| o.2);
    }
    let Some(key) = p.key else { return p };
    for (section, mark) in marks(row) {
        let (dropped, mark) = mark.strip_prefix('!').map_or((false, mark), |m| (true, m));
        let there: Vec<usize> = doc.section(section).filter(|(_, b)| is_marked(doc, b, mark)).map(|(i, _)| i).collect();
        // Its line on its key; else the first one, which then joins the others on the new key.
        let on_key = there.iter().copied().find(|&i| doc.binds[i].key == key);
        let found = if dropped || mark == "~" { on_key } else { on_key.or_else(|| there.first().copied()) };
        if let Some(i) = found {
            if dropped { p.dropped.push(i) } else { p.lines.push(i) }
        }
    }
    p
}

/// Every function's key in `text` (None: it has none there).
pub fn keys(text: &str) -> Vec<Option<u16>> {
    let doc = Doc::new(text);
    (0..ROWS.len()).map(|r| place(&doc, r).key).collect()
}

/// What picking a key for a function comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// It has that key already.
    Same,
    /// The functions that move and where to: the one asked for first. More than one: a swap, to be
    /// asked first.
    Move(Vec<(usize, u16)>),
    /// The key can't be had: what has it.
    Taken(String),
}

/// `row` on `key`. `stock`: every function's key in the stock file (functions that share one there
/// may share any).
pub fn plan(text: &str, stock: &[Option<u16>], row: usize, key: u16) -> Plan {
    let doc = Doc::new(text);
    let places: Vec<Place> = (0..ROWS.len()).map(|r| place(&doc, r)).collect();
    let old = places[row].key;
    if old == Some(key) {
        return Plan::Same;
    }
    if key == ESC || spare(key) {
        return Plan::Taken("the game itself".to_string());
    }
    let clash = |a: usize, b: usize| {
        let on_one_key = places[a].key == places[b].key || (stock[a].is_some() && stock[a] == stock[b]);
        a != b && ROWS[a].when & ROWS[b].when != 0 && !on_one_key
    };
    // Whatever clashes with a function that moves goes the other way, and so on: two keys, so this
    // always ends with every clash apart again.
    let mut moves = alloc::vec![(row, key)];
    let mut at = 0;
    while at < moves.len() {
        let (mover, to) = moves[at];
        at += 1;
        for (other, p) in places.iter().enumerate() {
            if p.key != Some(to) || moves.iter().any(|m| m.0 == other) || !clash(mover, other) {
                continue;
            }
            match if to == key { old } else { Some(key) } {
                Some(back) => moves.push((other, back)),
                // Nothing to give in return.
                None => return Plan::Taken(ROWS[other].name.to_string()),
            }
        }
    }
    let owned: BTreeSet<usize> = places.iter().flat_map(|p| p.lines.iter().chain(&p.dropped).copied()).collect();
    for &(mover, to) in &moves {
        let when = ROWS[mover].when;
        // The mouse wheel only does what the wheel does in the stock file: steps, never held.
        if wheel(to) && !stock[mover].is_some_and(wheel) && !ROWS[mover].lines.starts_with("foot=weapon:") {
            return Plan::Taken("the mouse wheel's functions".to_string());
        }
        for (i, b) in doc.binds.iter().enumerate().filter(|(_, b)| b.key == to) {
            if b.section != "native" && !b.words.is_empty() && !owned.contains(&i) && section_when(&b.section) & when != 0 {
                return Plan::Taken(section_name(&b.section).to_string());
            }
            if b.section == "native" {
                let fixed = |w: &String| FIXED.iter().any(|(t, words)| t & when != 0 && words.split_whitespace().any(|x| canonical_action(x) == canonical_action(w)));
                if b.words.iter().any(fixed) {
                    return Plan::Taken(if when & table::MENU != 0 { "the menus" } else { "the open weapon wheel" }.to_string());
                }
            }
        }
    }
    Plan::Move(moves)
}

/// `text` with the functions of `moves` on their new keys. `stock`: the stock file, for a function
/// the file has no line for.
pub fn apply(text: &str, stock: &str, moves: &[(usize, u16)]) -> String {
    let doc = Doc::new(text);
    let places: Vec<Place> = (0..ROWS.len()).map(|r| place(&doc, r)).collect();
    let words_of = |row: usize| -> BTreeSet<String> { ROWS[row].native.split_whitespace().map(canonical_action).collect() };
    let native: Vec<(BTreeSet<String>, u16)> = moves.iter().map(|&(r, to)| (words_of(r), to)).collect();
    let target = |action: &str| native.iter().find(|(w, _)| w.contains(&canonical_action(action))).map(|n| n.1);
    // Lines that press a function's own key press its new one.
    let follow = |b: &Bind, word: &str| -> Option<u16> {
        let old = pressed(word).filter(|&k| k != b.key)?;
        let of = match b.section.as_str() {
            "foot" => &["LOOK_BEHIND", "OPEN_WHEEL_MENU"][..],
            "menu" => &["GAME_MENU_ACCEPT", "GAME_MENU_CANCEL", "GAME_MENU_EXTRA_OPTION"][..],
            "map" => &["FRONTEND_X", "FRONTEND_RB"][..],
            _ => &[][..],
        };
        of.iter().find(|a| doc.native_key(a) == Some(old)).and_then(|a| target(a))
    };
    // Each binding's new line: None: gone.
    let mut out: Vec<Option<String>> = doc.lines.iter().map(|l| Some(l.to_string())).collect();
    let mut keys_now: Vec<Option<u16>> = doc.binds.iter().map(|b| Some(b.key)).collect();
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let comment = |line: &str| line.find('#').map_or(String::new(), |i| alloc::format!("   {}", line[i..].trim_end()));
    let write = |key: u16, words: &[String], comment: &str| {
        let body = words.join(" ");
        alloc::format!("{} ={}{body}{comment}{ending}", key_name(key), if body.is_empty() { "" } else { " " })
    };
    for (i, b) in doc.binds.iter().enumerate() {
        let raw = doc.lines[b.line];
        if b.section == "native" {
            if spare(b.key) {
                continue;
            }
            let goes = |w: &String| target(w).filter(|&t| t != b.key);
            let stays: Vec<String> = b.words.iter().filter(|w| goes(w).is_none()).cloned().collect();
            if stays.len() == b.words.len() {
                continue;
            }
            let mut keys: Vec<u16> = b.words.iter().filter_map(goes).collect();
            keys.sort_unstable();
            keys.dedup();
            let mut lines = String::new();
            if !stays.is_empty() {
                lines.push_str(&write(b.key, &stays, &comment(raw)));
            }
            for (n, &k) in keys.iter().enumerate() {
                let words: Vec<String> = b.words.iter().filter(|w| goes(w) == Some(k)).cloned().collect();
                lines.push_str(&write(k, &words, &if stays.is_empty() && n == 0 { comment(raw) } else { String::new() }));
            }
            out[b.line] = Some(lines);
            continue;
        }
        let mover = moves.iter().find(|(r, _)| places[*r].lines.contains(&i));
        if moves.iter().any(|(r, _)| places[*r].dropped.contains(&i)) {
            out[b.line] = None;
            keys_now[i] = None;
            continue;
        }
        let to = mover.map_or(b.key, |m| m.1);
        let mut words = Vec::new();
        // A section that comes in front (the open wheel) takes a mouse button away from the
        // function's own actions: the line presses it for them.
        if is_mouse_button(to) && to != b.key && b.section == "wheel" && mover.is_some_and(|m| !ROWS[m.0].native.is_empty()) {
            words.push(alloc::format!("key:{}", key_name(to)));
        }
        for w in &b.words {
            let swap = |k: u16| alloc::format!("{}key:{}", &w[..w.len() - bare(w).len()], key_name(k));
            if pressed(w) == Some(b.key) && to != b.key {
                // "As well as what the key does itself" (a mouse button does that anyway).
                if !is_mouse_button(to) {
                    words.push(swap(to));
                }
            } else {
                words.push(follow(b, w).map_or_else(|| w.clone(), swap));
            }
        }
        if to != b.key || words != b.words {
            out[b.line] = Some(write(to, &words, &comment(raw)));
            keys_now[i] = Some(to);
        }
    }
    for &(r, to) in moves {
        if let Some((line, name, _)) = doc.option(ROWS[r].option) {
            out[*line] = Some(alloc::format!("{name} = {}{ending}", key_name(to)));
        }
    }
    // Empty lines (`Key =`) that keep a section from doing what the one behind it does there: with
    // the line they hide, or gone when there is none.
    let mut touched: Vec<u16> = moves.iter().map(|m| m.1).chain(moves.iter().filter_map(|m| places[m.0].key)).collect();
    touched.sort_unstable();
    touched.dedup();
    let owner = |i: usize| moves.iter().find(|(r, _)| places[*r].lines.contains(&i));
    for (i, b) in doc.binds.iter().enumerate() {
        if b.section == "native" || !b.words.is_empty() || !touched.contains(&b.key) {
            continue;
        }
        let mut behind = doc.behind(&b.section);
        let mut hidden = None;
        for _ in 0..4 {
            let Some(s) = behind else { break };
            hidden = doc.section(s).find(|(_, x)| x.key == b.key).map(|(n, _)| n);
            if hidden.is_some() {
                break;
            }
            behind = doc.behind(s);
        }
        let to = match hidden {
            Some(h) => match owner(h) {
                Some(&(_, to)) => to,
                None => continue,
            },
            // It hid nothing: out of the way of what comes there.
            None => {
                out[b.line] = None;
                keys_now[i] = None;
                continue;
            }
        };
        out[b.line] = Some(write(to, &[], &comment(doc.lines[b.line])));
        keys_now[i] = Some(to);
    }
    // One line per key and section: an empty one gives way.
    for i in 0..doc.binds.len() {
        let b = &doc.binds[i];
        let twin = |j: usize| j != i && doc.binds[j].section == b.section && keys_now[j] == keys_now[i] && (!doc.binds[j].words.is_empty() || j < i);
        if b.section != "native" && b.words.is_empty() && keys_now[i].is_some() && (0..doc.binds.len()).any(twin) {
            out[b.line] = None;
            keys_now[i] = None;
        }
    }
    let mut new: String = out.into_iter().flatten().collect();
    // A function the file had nothing for: the stock file's lines.
    for &(r, to) in moves {
        if places[r].key.is_none() {
            new = add(&new, stock, r, to, ending);
        }
    }
    hide(&new, &touched, ending)
}

/// `text` with the stock file's lines of a function, on `to`.
fn add(text: &str, stock: &str, row: usize, to: u16, ending: &str) -> String {
    let (doc, from) = (Doc::new(text), Doc::new(stock));
    let mut new = text.to_string();
    if !ROWS[row].option.is_empty() && doc.option(ROWS[row].option).is_none() {
        new = insert(&new, "options", &alloc::format!("{} = {}{ending}", ROWS[row].option, key_name(to)));
    }
    if !ROWS[row].native.is_empty() {
        let known: Vec<&str> = ROWS[row].native.split_whitespace().filter(|a| from.native_key(a).is_some()).collect();
        if !known.is_empty() {
            new = insert(&new, "native", &alloc::format!("{} = {}{ending}", key_name(to), known.join(" ")));
        }
    }
    for i in place(&from, row).lines {
        let b = &from.binds[i];
        // What it presses, by name: the file's own key for it.
        let words: Vec<String> = b.words.iter().map(|w| match pressed(w) {
            Some(k) if !spare(k) => {
                let action = marks(row).find_map(|(s, m)| m.strip_prefix('>').filter(|_| s == b.section));
                let key = action.and_then(|a| doc.native_key(a)).unwrap_or(if k == b.key { to } else { k });
                alloc::format!("{}key:{}", &w[..w.len() - bare(w).len()], key_name(key))
            }
            _ => w.clone(),
        }).collect();
        new = insert(&new, &b.section, &alloc::format!("{} = {}{ending}", key_name(to), words.join(" ")));
    }
    new
}

/// `line` after the last binding of `section` (which the file gets if it has none).
fn insert(text: &str, section: &str, line: &str) -> String {
    let lines = text.split_inclusive('\n');
    let mut current = "";
    let mut after = None;
    for (n, raw) in lines.clone().enumerate() {
        let l = raw.split('#').next().unwrap_or("").trim();
        if let Some(h) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = h.split(':').next().unwrap_or("").trim();
        }
        if current == section && !l.is_empty() {
            after = Some(n);
        }
    }
    let mut new = String::with_capacity(text.len() + line.len() + 16);
    for (n, raw) in lines.enumerate() {
        new.push_str(raw);
        if after == Some(n) {
            if !raw.ends_with('\n') {
                new.push('\n');
            }
            new.push_str(line);
        }
    }
    if after.is_none() {
        new.push_str(&alloc::format!("\n[{section}]\n{line}"));
    }
    new
}

/// The empty lines functions need where another section must not do what they do ([`HIDDEN_IN`]).
fn hide(text: &str, touched: &[u16], ending: &str) -> String {
    // Adding an empty binding changes neither the parent sections nor any mark.
    // Only an earlier insertion for the same child and key can affect the next one.
    let doc = Doc::new(text);
    let mut new = text.to_string();
    let mut added = BTreeSet::new();
    for &(section, mark, inside) in HIDDEN_IN {
        let key = doc.section(section).find(|(_, b)| b.words.iter().any(|w| bare(w) == mark)).map(|(_, b)| b.key);
        let Some(key) = key.filter(|k| touched.contains(k)) else { continue };
        for &child in inside {
            if doc.parents.iter().any(|(s, _)| s == child) && !doc.section(child).any(|(_, b)| b.key == key) && added.insert((child, key)) {
                new = insert(&new, child, &alloc::format!("{} ={ending}", key_name(key)));
            }
        }
    }
    new
}

/// The stock file for a keyboard whose letters are elsewhere: `letters[n]` is the letter where the
/// US keyboard has the n-th (A is 0). Keys follow their place, as in any PC game.
pub fn stock_for(stock: &str, letters: &[u8; 26]) -> String {
    let there = |key: u16| match key {
        0x41..=0x5A => u16::from(letters[usize::from(key - 0x41)]),
        k => k,
    };
    if (0x41..=0x5A).all(|k| there(k) == k) {
        return stock.to_string();
    }
    let doc = Doc::new(stock);
    let mut out: Vec<String> = doc.lines.iter().map(|l| l.to_string()).collect();
    for b in doc.binds.iter().filter(|b| b.section != "photo") {
        let raw = doc.lines[b.line];
        let (body, comment) = raw.split_at(raw.find('#').unwrap_or(raw.trim_end().len()));
        let Some((_, rest)) = body.split_once('=') else { continue };
        let mut rest = rest.to_string();
        for w in &b.words {
            if let Some(k) = pressed(w).filter(|&k| there(k) != k) {
                rest = rest.replacen(w.as_str(), &alloc::format!("{}key:{}", &w[..w.len() - bare(w).len()], key_name(there(k))), 1);
            }
        }
        out[b.line] = alloc::format!("{} ={rest}{comment}", key_name(there(b.key)));
    }
    out.concat()
}

/// `text` with a function that is a setting ([options]) on no key; None for any other function.
pub fn cleared(text: &str, row: usize) -> Option<String> {
    let doc = Doc::new(text);
    let (line, name, _) = doc.option(ROWS[row].option)?;
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = doc.lines.iter().map(|l| l.to_string()).collect();
    lines[*line] = alloc::format!("{name} ={ending}");
    Some(lines.concat())
}

/// The letters of a keyboard, for [`stock_for`]: `at[n]` is the key where the US keyboard has the
/// n-th letter. Letters that aren't on a letter's place there keep theirs (M on AZERTY); a layout
/// where that leaves two on one key is taken as the US one.
pub fn letters(at: [u16; 26]) -> [u8; 26] {
    let us = core::array::from_fn(|n| b'A' + n as u8);
    let new: [u8; 26] = core::array::from_fn(|n| if (0x41..=0x5A).contains(&at[n]) { at[n] as u8 } else { us[n] });
    let mut sorted = new;
    sorted.sort_unstable();
    if sorted == us { new } else { us }
}

/// The stock file with the player's own [options] and [mouse] settings: every key as it ships.
pub fn restored(text: &str, stock: &str) -> String {
    let settings = |t: &str| -> Vec<(String, String, usize, String)> {
        let mut section = String::new();
        let mut v = Vec::new();
        for (n, raw) in t.split_inclusive('\n').enumerate() {
            let l = raw.split('#').next().unwrap_or("").trim();
            if let Some(h) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = h.split(':').next().unwrap_or("").trim().to_string();
            } else if let (Some((k, val)), "options" | "mouse") = (l.split_once('='), section.as_str()) {
                v.push((section.clone(), k.trim().to_string(), n, val.trim().to_string()));
            }
        }
        v
    };
    let is_key = |name: &str| ROWS.iter().any(|r| r.option == name);
    let mut new = stock.to_string();
    let ending = if stock.contains("\r\n") { "\r\n" } else { "\n" };
    for (section, name, _, value) in settings(text) {
        if is_key(&name) {
            continue;
        }
        let line = alloc::format!("{name} = {value}{ending}");
        match settings(&new).into_iter().find(|s| s.0 == section && s.1 == name) {
            Some((.., had)) if had == value => {}
            Some((_, _, n, _)) => new = new.split_inclusive('\n').enumerate().map(|(i, l)| if i == n { line.as_str() } else { l }).collect(),
            None => new = insert(&new, &section, &line),
        }
    }
    new
}

/// `text` with a [mouse] setting changed (its comment kept), or added.
pub fn with_mouse(text: &str, name: &str, value: &str) -> String {
    let mut section = "";
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // Config reads the file in order: the last assignment is the one that takes effect.
    let mut last = None;
    let mut at = 0;
    for raw in text.split_inclusive('\n') {
        let l = raw.split('#').next().unwrap_or("").trim();
        if let Some(h) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = h.split(':').next().unwrap_or("").trim();
        }
        if section == "mouse" && l.split_once('=').is_some_and(|(k, _)| k.trim() == name) {
            last = Some(at..at + raw.len());
        }
        at += raw.len();
    }
    let Some(span) = last else { return insert(text, "mouse", &alloc::format!("{name} = {value}{ending}")) };
    let raw = &text[span.clone()];
    let comment = raw.find('#').map_or(String::new(), |i| alloc::format!("   {}", raw[i..].trim_end()));
    let mut new = text.to_string();
    new.replace_range(span, &alloc::format!("{name} = {value}{comment}{ending}"));
    new
}

#[cfg(test)]
mod tests;
