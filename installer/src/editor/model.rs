//! What a truekeys.ini means: sections and their parents, what each key does in each player state,
//! readable labels, conflicts and missing functions. Read-only: the edits are in `ops`.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0), updated for
//! the current default truekeys.ini and the parser's full word syntax (short:, hold:).

use crate::i18n::tr;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use super::doc::{Doc, Info, Parent};
use super::keys::{canon_key, is_internal_key, key_label};
use super::labels::{class_of_word, control_by_id, control_of_word, group_label, native_class, prettify, Category, CONTROLS};

/// A player state the editor shows.
#[derive(Debug)]
pub struct State {
    pub id: &'static str,
    pub label: &'static str,
    /// The sidebar group: "On foot", "Vehicles" or "Menus".
    pub group: &'static str,
    /// Active overlays in priority order, then the base section (only its parents apply).
    pub sections: &'static [&'static str],
    /// Which kinds of [native] actions count as this state.
    pub classes: &'static [&'static str],
    pub note: Option<&'static str>,
    /// Menus keep the usual PC extras: no "one function, one key" warnings there.
    pub exempt: bool,
}

const fn st(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    sections: &'static [&'static str],
    classes: &'static [&'static str],
    note: Option<&'static str>,
    exempt: bool,
) -> State {
    State { id, label, group, sections, classes, note, exempt }
}

pub const GROUPS: [&str; 3] = ["On foot", "Vehicles", "Menus"];

pub static STATES: &[State] = &[
    st("foot", "On foot", "On foot", &["foot"], &["foot"], Some("The base layer for aiming and parachuting too."), false),
    st("aim", "Aiming", "On foot", &["aim", "foot"], &["foot"], Some("While the aim key (right mouse) is held on foot. Keys not set here act as on foot."), false),
    st("melee", "No gun in hand", "On foot", &["melee", "foot"], &["foot"], Some("On foot while no firearm is in hand (unarmed, a melee weapon, a throwable): left click punches or swings. With a gun out it only shoots. Keys not set here act as on foot."), false),
    st("wheel", "Weapon wheel", "On foot", &["wheel", "foot"], &["wheel"], Some("While the weapon wheel key is held."), false),
    st("parachute", "Parachute", "On foot", &["foot"], &["parachute"], Some("Movement comes from the on-foot section; the parachute actions are native keys."), false),
    st("lockpick", "Lockpicking", "On foot", &["foot"], &["lockpick"], Some("Minigames: W A S D is the left stick and the mouse the right one."), false),
    st("pool_cue", "Pool: aiming the cue", "On foot", &["pool_cue", "foot"], &["foot"], Some("At the pool table while adjusting the cue: the mouse moves the point it hits."), false),
    st("pool_ball", "Pool: placing the ball", "On foot", &["pool_ball", "foot"], &["foot"], Some("At the pool table while placing the cue ball: W A S D move it."), false),
    st("car", "Car", "Vehicles", &["car"], &["vehicle"], None, false),
    st("motorbike", "Motorbike", "Vehicles", &["motorbike"], &["vehicle"], None, false),
    st("bicycle", "Bicycle", "Vehicles", &["bicycle"], &["vehicle", "bicycle"], None, false),
    st("boat", "Boat", "Vehicles", &["boat"], &["vehicle", "boat"], None, false),
    st("heli", "Helicopter", "Vehicles", &["heli"], &["vehicle", "air"], None, false),
    st("plane", "Plane", "Vehicles", &["plane"], &["vehicle", "air"], None, false),
    st("passenger", "Passenger", "Vehicles", &["passenger"], &["vehicle"], None, false),
    st("radio", "Radio menu", "Vehicles", &["radio", "vehicle"], &["wheel"], Some("While the vehicle / radio menu is open; keys not set here keep driving."), false),
    st("radio_tabs", "Radio rail", "Vehicles", &["radio_tabs", "radio", "vehicle"], &["wheel"], Some("In the radio menu with right mouse held: the wheel moves the left rail."), false),
    st("radio_episodes", "Radio episodes", "Vehicles", &["radio_episodes", "radio", "vehicle"], &["wheel"], Some("The radio's On Demand episode list."), false),
    st("talk", "Talking", "Vehicles", &["talk", "car"], &["vehicle"], Some("While E is held in a vehicle next to someone: greet or taunt them."), false),
    st("menu", "Menus", "Menus", &["menu"], &["menu"], Some("Pause menu, cutscenes, shops. These keep the usual PC extras (Esc, Backspace, right click = back)."), true),
    st("photo", "Photo Studio", "Menus", &["photo", "menu"], &["menu"], Some("Rotate the subject or adjust the lamp with the look keys. The secondary menu tab keys control zoom."), true),
    st("map", "Map", "Menus", &["map", "menu"], &["menu"], Some("While the world map is open; keys not set here fall through to the menus."), true),
];

pub fn state(id: &str) -> Option<&'static State> {
    STATES.iter().find(|s| s.id == id)
}

impl State {
    // The runtime inserts a real [minigame] layer in front of the base chain when lockpicking.
    // The shipped file has no such layer; in that case edits belong in [foot].
    pub fn edit_section(&self, m: &Model) -> &'static str {
        if self.id == "lockpick" && m.section("minigame").is_some() { "minigame" } else { self.sections[0] }
    }
    pub fn section_order(&self, m: &Model) -> Vec<String> {
        self.order_with_base(m, self).0
    }

    /// Only the base walks its parent chain. Return the order and where that chain starts.
    fn order_with_base(&self, m: &Model, base_state: &State) -> (Vec<String>, usize) {
        let (_, layers) = self.sections.split_last().unwrap();
        let &base = base_state.sections.last().unwrap();
        let mut order = Vec::new();
        if self.id == "lockpick" && m.section("minigame").is_some() {
            order.push("minigame".to_owned());
        }
        order.extend(layers.iter().filter(|s| m.section(s).is_some()).map(|s| (*s).to_owned()));
        let layer_count = order.len();
        let base = m.section(base)
            .or_else(|| if base_state.group == "Vehicles" { m.section("vehicle") } else { None })
            .or_else(|| if base != "menu" { m.section("common") } else { None });
        if let Some(base) = base {
            for name in m.chain_of(&base.name) {
                if m.section(&name).is_some() && !order.contains(&name) {
                    order.push(name);
                }
            }
        }
        (order, layer_count)
    }

    /// Lookup before filtering the editor display. Even an empty binding masks its parent.
    pub fn effective_bind<'a>(&self, m: &'a Model, key: &str) -> Option<&'a SectionBind> {
        self.section_order(m).iter().find_map(|name| {
            m.section(name)?.binds.iter().rev().find(|b| b.key == key)
        })
    }

}

/// The kind a section's own lines count as, when their actions don't say.
fn section_default_class(name: &str, chain: &[String]) -> &'static str {
    if name == "common" {
        "*"
    } else if chain.iter().any(|c| c == "vehicle") || name == "vehicle" {
        "vehicle"
    } else if matches!(name, "menu" | "map" | "photo") {
        "menu"
    } else if matches!(name, "wheel" | "radio" | "radio_episodes" | "radio_tabs" | "talk") {
        "wheel"
    } else {
        "foot"
    }
}

// ---------- words ----------

/// A word without its timing / toggle prefixes (`toggle:`, `tap:`, `tap(a-b):`, `short:`,
/// `short(a-b):`, `hold:`).
pub fn strip_timing(word: &str) -> &str {
    let mut w = word;
    loop {
        if let Some(r) = w.strip_prefix("toggle:").or_else(|| w.strip_prefix("tap:")).or_else(|| w.strip_prefix("short:")).or_else(|| w.strip_prefix("hold:")) {
            w = r;
        } else if let Some(r) = w.strip_prefix("tap(").or_else(|| w.strip_prefix("short(")).and_then(|r| r.split_once("):").map(|x| x.1)) {
            w = r;
        } else {
            return w;
        }
    }
}

/// The action of a word: no INPUT_, no *value, no prefix; None for key:, pad:, layer:, weapon:,
/// level: and @groups.
pub fn action_of(word: &str) -> Option<String> {
    let w = strip_timing(word);
    if ["key:", "pad:", "layer:", "weapon:", "level:", "@"].iter().any(|p| w.starts_with(p)) {
        return None;
    }
    let w = w.split('*').next().unwrap_or("");
    let w = w.strip_prefix("INPUT_").unwrap_or(w);
    Some(w.to_ascii_uppercase())
}

/// The key a `key:` word presses (canonical), if it is one.
pub fn alias_target(word: &str) -> Option<String> {
    strip_timing(word).strip_prefix("key:").and_then(canon_key)
}

const PAD: &[&str] = &[
    "A", "B", "X", "Y", "LB", "RB", "LS", "RS", "UP", "DOWN", "LEFT", "RIGHT", "MENU", "VIEW", "LT", "RT", "LS_UP", "LS_DOWN", "LS_LEFT", "LS_RIGHT", "RS_UP",
    "RS_DOWN", "RS_LEFT", "RS_RIGHT",
];

/// Why the game would skip this word (it skips just the word), as the parser in
/// crates/controls/src/config.rs words it; None when it is fine.
pub fn check_word(word: &str, groups: &BTreeMap<String, Group>) -> Option<String> {
    let combines = |w: &str| w.starts_with("tap") || w.starts_with("short") || w.starts_with("hold:") || w.starts_with("toggle:");
    if let Some(w) = word.strip_prefix("toggle:") {
        if combines(w) {
            return Some(tr_format!("toggle: does not combine with tap:/short:/hold: ({word})", word = word));
        }
        return check_word(w, groups);
    }
    if let Some(step) = word.strip_prefix("level:") {
        let ok = step.trim_start_matches('+').parse::<f32>().ok().is_some_and(|d| d.is_finite() && d != 0.0 && d.abs() <= 1.0);
        return (!ok).then(|| tr_format!("bad level step in {word} (level:+0.05 or level:-0.05)", word = word));
    }
    if let Some(w) = word.strip_prefix("weapon:") {
        let ok = matches!(w.to_ascii_lowercase().as_str(), "next" | "prev") || w.parse::<u8>().is_ok_and(|n| (1..=9).contains(&n));
        return (!ok).then(|| tr_format!("bad weapon target {word} (weapon:1 to weapon:9, weapon:next, weapon:prev)", word = word));
    }
    if let Some(name) = word.strip_prefix("layer:") {
        let ok = !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
        return (!ok).then(|| tr_format!("bad layer name in {word}", word = word));
    }
    let window = |times: &str, kind: &str| -> Option<String> {
        let bad = || Some(tr_format!("bad {kind} times in {word} ({kind}(from-to): in ms, from < to)", kind = kind, word = word));
        let Some((a, b)) = times.split_once('-') else { return bad() };
        match (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
            (Ok(a), Ok(b)) if a < b => None,
            _ => bad(),
        }
    };
    let w = if let Some(w) = word.strip_prefix("tap:").or_else(|| word.strip_prefix("short:")) {
        w
    } else if let Some((t, w)) = word.strip_prefix("tap(").and_then(|r| r.split_once("):")) {
        if let Some(e) = window(t, "tap") {
            return Some(e);
        }
        w
    } else if let Some((t, w)) = word.strip_prefix("short(").and_then(|r| r.split_once("):")) {
        if let Some(e) = window(t, "short") {
            return Some(e);
        }
        w
    } else if let Some(w) = word.strip_prefix("hold:") {
        if combines(w) {
            return Some(tr_format!("hold: does not combine with tap:/short:/toggle: ({word})", word = word));
        }
        w
    } else {
        word
    };
    if let Some(g) = w.strip_prefix('@') {
        return (!groups.contains_key(&g.to_ascii_uppercase())).then(|| tr_format!("unknown group @{g}", g = g));
    }
    if let Some(k) = w.strip_prefix("key:") {
        return canon_key(k).is_none().then(|| tr_format!("unknown key {k}", k = k));
    }
    if let Some(p) = w.strip_prefix("pad:") {
        return (!PAD.iter().any(|x| x.eq_ignore_ascii_case(p))).then(|| tr_format!("unknown pad input {p}", p = p));
    }
    let name = match w.split_once('*') {
        Some((n, "level")) => n,
        Some((n, v)) => {
            if v.parse::<f32>().is_err() {
                return Some(tr_format!("bad value in {word}", word = word));
            }
            n
        }
        None => w,
    };
    let name = name.strip_prefix("INPUT_").unwrap_or(name);
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Some(tr_format!("bad action name {word}", word = word));
    }
    unknown_action(name).then(|| tr_format!("unknown action {name}", name = name))
}

/// A name the game's action table doesn't have (`ID_<hex>` is any index).
fn unknown_action(name: &str) -> bool {
    let name = name.strip_prefix("INPUT_").unwrap_or(name);
    let by_index = name.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("ID_")) && name.get(3..).is_some_and(|h| u16::from_str_radix(h, 16).is_ok());
    !by_index && super::actions::find(name).is_none()
}

// ---------- the model ----------

/// A `[groups]` line.
#[derive(Clone, Debug)]
pub struct Group {
    pub idx: usize,
    pub words: Vec<String>,
}

/// A binding line in a section.
#[derive(Clone, Debug)]
pub struct SectionBind {
    pub idx: usize,
    pub key: String,
    pub words: Vec<String>,
    pub value: String,
    pub comment: String,
}

/// A section (its lines from every place it appears in the file).
#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub parent: Parent,
    pub binds: Vec<SectionBind>,
    pub header: usize,
}

/// A `[native]` line.
#[derive(Clone, Debug)]
pub struct NativeBind {
    pub idx: usize,
    pub key: String,
    pub words: Vec<String>,
    /// The kind its plain actions count as (from the heading comment above it).
    pub ctx: &'static str,
    /// Inside the `>>> generated` block: the button's other actions, not a function of its own.
    pub generated: bool,
    pub comment: String,
}

/// An `[options]` or `[mouse]` value.
#[derive(Clone, Debug)]
pub struct OptionLine {
    pub idx: usize,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub sections: Vec<Section>,
    pub native: Vec<NativeBind>,
    pub options: BTreeMap<String, OptionLine>,
    pub mouse: BTreeMap<String, OptionLine>,
    /// By upper-case name without the `@`.
    pub groups: BTreeMap<String, Group>,
    /// (line, readable problem).
    pub issues: Vec<(usize, String)>,
    pub keys_seen: BTreeSet<String>,
}

/// A heading comment in [native]: the kind the lines below it are for.
fn native_heading(text: &str) -> Option<&'static str> {
    let t = text.trim_start_matches('#').trim().to_ascii_lowercase();
    match t.as_str() {
        "on foot" | "foot" => return Some("foot"),
        "in vehicles" | "vehicle" => return Some("vehicle"),
        "menu" => return Some("menu"),
        "wheel" => return Some("wheel"),
        _ => {}
    }
    let after = t.strip_prefix("menus").or_else(|| t.strip_prefix("menu"))?;
    (after.starts_with(',') || after.starts_with(" and")).then_some("menu")
}

/// Keep only the aliases and layers that can reserve a modifier. Groups
/// see earlier definitions in file order, and the first definition wins.
fn tool_references<'a>(words: &'a [String], groups: &BTreeMap<String, BTreeSet<&'a str>>, out: &mut BTreeSet<&'a str>) {
    for word in words {
        let w = strip_timing(word);
        if let Some(g) = w.strip_prefix('@') {
            if let Some(refs) = groups.get(&g.to_ascii_uppercase()) {
                out.extend(refs);
            }
        } else if w.starts_with("key:") || word.strip_prefix("toggle:").unwrap_or(word).starts_with("layer:") {
            out.insert(w);
        }
    }
}

impl Model {
    pub fn build(doc: &Doc) -> Model {
        let mut m = Model {
            sections: Vec::new(),
            native: Vec::new(),
            options: BTreeMap::new(),
            mouse: BTreeMap::new(),
            groups: BTreeMap::new(),
            issues: Vec::new(),
            keys_seen: BTreeSet::new(),
        };
        let secs = doc.sections();
        // groups first: they may be used above their definition
        for s in secs.iter().filter(|s| s.name == "groups") {
            for i in s.start..s.end {
                if let Info::Bind(b) = &doc.lines[i].info {
                    // Config looks up the first matching definition, including across sections.
                    m.groups.entry(b.key.trim_start_matches('@').to_ascii_uppercase())
                        .or_insert_with(|| Group { idx: i, words: b.words.clone() });
                }
            }
        }
        let first = secs.first().map_or(doc.lines.len(), |s| s.header);
        for (i, l) in doc.lines[..first].iter().enumerate() {
            if matches!(l.info, Info::Bind(_) | Info::Other(_)) {
                m.issues.push((i, tr_format!("line {}: binding outside a section (the game skips this line)", i + 1)));
            }
        }
        let mut generated = false;
        for s in &secs {
            if s.name == "groups" {
                for i in s.start..s.end {
                    if let Info::Bind(b) = &doc.lines[i].info {
                        for w in &b.words {
                            if let Some(e) = check_word(w, &m.groups) {
                                m.issues.push((i, tr_format!("line {}: {e} (the game skips this word)", i + 1, e = e)));
                            }
                        }
                    }
                }
                continue;
            }
            let mut ctx = "foot";
            let mut prev_comment = false;
            for i in s.start..s.end {
                let info = &doc.lines[i].info;
                if let Info::Comment(text) = info {
                    if s.name == "native" {
                        let low = text.to_ascii_lowercase();
                        if low.contains(">>>") && low.contains("generated") {
                            generated = true;
                        } else if low.contains("<<<") && low.contains("generated") {
                            generated = false;
                        } else if let Some(h) = native_heading(text) {
                            ctx = h;
                        } else if !prev_comment {
                            // a new note after some lines (F16, F21, ...): back to on foot
                            ctx = "foot";
                        }
                    }
                    prev_comment = true;
                    continue;
                }
                prev_comment = false;
                let b = match info {
                    Info::Other(_) => {
                        m.issues.push((i, tr_format!("line {}: expected \"key = targets\" (the game skips this line)", i + 1)));
                        continue;
                    }
                    Info::Bind(b) => b,
                    _ => continue,
                };
                if s.name == "options" {
                    m.options.insert(b.key.clone(), OptionLine { idx: i, value: b.value.clone() });
                    continue;
                }
                if s.name == "mouse" {
                    m.mouse.insert(b.key.clone(), OptionLine { idx: i, value: b.value.clone() });
                    continue;
                }
                let Some(key) = canon_key(&b.key) else {
                    m.issues.push((i, tr_format!("line {}: unknown key \"{}\" (the game skips this line)", i + 1, b.key)));
                    continue;
                };
                m.keys_seen.insert(key.clone());
                if s.name == "native" {
                    // the parser takes any word here; an unknown one just isn't in the game's table
                    for w in &b.words {
                        if unknown_action(w) {
                            m.issues.push((i, tr_format!("line {}: unknown action {w} (the game skips this word)", i + 1, w = w)));
                        }
                    }
                    m.native.push(NativeBind { idx: i, key, words: b.words.clone(), ctx, generated, comment: b.comment.clone() });
                    continue;
                }
                for w in &b.words {
                    if let Some(e) = check_word(w, &m.groups) {
                        m.issues.push((i, tr_format!("line {}: {e} (the game skips this word)", i + 1, e = e)));
                    }
                }
                let sec = m.section_mut_or_new(&s.name, &s.parent, s.header);
                sec.binds.push(SectionBind { idx: i, key, words: b.words.clone(), value: b.value.clone(), comment: b.comment.clone() });
            }
            if !matches!(s.name.as_str(), "options" | "mouse" | "native") {
                m.section_mut_or_new(&s.name, &s.parent, s.header).parent = s.parent.clone();
            }
        }
        if let Some(o) = m.options.get("aim_look_key") {
            if let Some(e) = m.tool_aim_error(doc, &o.value) {
                m.issues.push((o.idx, tr_format!("line {}: {e} (the game skips this word)", o.idx + 1, e = e)));
            }
        }
        // a parent named explicitly must exist
        for s in &m.sections {
            if let Parent::Named(p) = &s.parent {
                if !m.sections.iter().any(|o| &o.name == p) {
                    m.issues.push((s.header, tr_format!("line {}: [{}]: parent [{p}] does not exist", s.header + 1, s.name, p = p)));
                }
            }
        }
        m
    }

    /// Match the runtime's final key reservations, including hidden aliases.
    pub(super) fn tool_aim_error(&self, doc: &Doc, value: &str) -> Option<String> {
        use crate::ini::codes::{key_code, tool_key_free};
        if value.is_empty() {
            return None;
        }
        let error = || tr_format!("Tool aim cannot use {key}. Choose a free keyboard key or mouse button.", key = value);
        let Some(key) = key_code(value) else { return Some(error()) };
        let opts = [self.option("aim_key"), self.option("plane_look_key"), self.option("overlay_key"),
            self.option("pressure_key").or(Some("LAlt")), self.mouse_option("arcade_fire_key").or(Some("Mouse1"))];
        let legacy = self.options.get("keybind");
        let native = self.native.iter().filter(|n| !n.words.is_empty() && legacy.is_none_or(|o| n.idx > o.idx))
            .filter_map(|n| key_code(&n.key));
        let old = legacy.into_iter().flat_map(|o| o.value.split_whitespace()).filter_map(|s| key_code(s.split_once(':')?.1));
        let mut groups = BTreeMap::new();
        for s in doc.sections().iter().filter(|s| s.name == "groups") {
            for b in (s.start..s.end).filter_map(|i| doc.bind_at(i)) {
                let mut refs = BTreeSet::new();
                tool_references(&b.words, &groups, &mut refs);
                groups.entry(b.key.trim_start_matches('@').to_ascii_uppercase()).or_insert(refs);
            }
        }
        let mut words = BTreeSet::new();
        for s in &self.sections {
            let mut seen = BTreeSet::new();
            for b in s.binds.iter().rev().filter(|b| seen.insert(&b.key)) {
                tool_references(&b.words, &groups, &mut words);
            }
        }
        let aliases = words.iter().filter_map(|w| key_code(w.strip_prefix("key:")?));
        let reserved = opts.into_iter().flatten().filter_map(key_code).chain(native).chain(old).chain(aliases);
        let bound = self.sections.iter().filter(|s| s.binds.iter().any(|b| key_code(&b.key) == Some(key))).map(|s| s.name.as_str());
        let linked = |name: &str| self.sections.iter().any(|s| matches!(&s.parent, Parent::Named(n) if n == name))
            || words.iter().any(|w| w.strip_prefix("layer:").is_some_and(|n| n.eq_ignore_ascii_case(name)));
        (!tool_key_free(key, reserved, bound, linked)).then(error)
    }

    fn section_mut_or_new(&mut self, name: &str, parent: &Parent, header: usize) -> &mut Section {
        if let Some(i) = self.sections.iter().position(|s| s.name == name) {
            return &mut self.sections[i];
        }
        self.sections.push(Section { name: name.to_string(), parent: parent.clone(), binds: Vec::new(), header });
        self.sections.last_mut().unwrap()
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn option(&self, key: &str) -> Option<&str> {
        self.options.get(key).map(|o| o.value.as_str())
    }

    /// A later [options] keybind line replaces earlier native assignments.
    pub(super) fn native_active(&self, line: usize) -> bool {
        self.options.get("keybind").is_none_or(|opt| line > opt.idx)
    }

    /// These older native assignments are not separate rows in the editor.
    pub(super) fn legacy_keys(&self) -> Vec<String> {
        let Some(old) = self.option("keybind") else { return Vec::new() };
        let (cfg, _) = crate::config::Config::parse(&format!("[options]\nkeybind = {old}"));
        cfg.keybind.iter().map(|(_, k)| crate::config::key_name(*k)).collect()
    }

    pub fn mouse_option(&self, key: &str) -> Option<&str> {
        self.mouse.get(key).map(|o| o.value.as_str())
    }

    /// `[name, parent, grandparent, ...]`: no parent named means [common], `-` none.
    pub fn chain_of(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = Some(name.to_string());
        while let Some(c) = cur {
            if out.contains(&c) || out.len() >= 12 {
                break;
            }
            out.push(c.clone());
            let Some(s) = self.section(&c) else { break };
            cur = match &s.parent {
                Parent::Default => (c != "common").then(|| "common".to_string()),
                Parent::None => None,
                Parent::Named(p) => Some(p.clone()),
            };
        }
        out
    }

    /// Whether a parent of `section` binds `key` (so removing the line would let it answer).
    pub fn parent_binds(&self, section: &str, key: &str) -> bool {
        self.chain_of(section).iter().skip(1).any(|p| self.section(p).is_some_and(|s| s.binds.iter().any(|b| b.key == key)))
    }

    /// @groups expanded (recursively) into plain words, to classify a line.
    pub fn expand_words(&self, words: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        self.expand_into(words, 0, &mut out);
        out
    }

    fn expand_into(&self, words: &[String], depth: usize, out: &mut Vec<String>) {
        for w in words {
            let bare = strip_timing(w);
            if let (Some(g), true) = (bare.strip_prefix('@'), depth < 4) {
                if let Some(g) = self.groups.get(&g.to_ascii_uppercase()) {
                    self.expand_into(&g.words, depth + 1, out);
                }
            } else {
                out.push(w.clone());
            }
        }
    }
}

// ---------- what a key does ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src {
    Native,
    Section,
    /// A key truekeys itself watches, from [options] (`aim_key`, `pressure_key`).
    Option,
}

/// The [options] keys truekeys watches itself: (option, label, what it does, a state it counts in).
pub static KEY_OPTIONS: &[(&str, &str, &str)] = &[
    ("aim_key", "Aim layer", "Held on foot, the Aiming keys come in front of the on-foot ones. Aiming itself is the game's AIM action (on right mouse by default)."),
    ("aim_look_key", "Tool aim", "Hold together with aim to steer a scripted tool using look input. Use a free key or leave blank to disable."),
    ("pressure_key", "Pressure meter", "Tap it to open the trigger pressure meter, then move the mouse up / down (the throttle in vehicles, how hard minigame triggers press); tap again to close. Or hold it to adjust only while held."),
];

/// Aim modifiers apply on foot, the pressure meter everywhere but menus.
pub fn key_option_in(option: &str, state: &State) -> bool {
    match option {
        "aim_key" | "aim_look_key" => state.classes.contains(&"foot"),
        _ => !state.classes.contains(&"menu"),
    }
}

/// One function a key has in a state.
#[derive(Clone, Debug)]
pub struct Control {
    /// `n:<control id>`, `n:line:<idx>` or `s:<section>:<words>`.
    pub id: String,
    pub label: String,
    pub cat: Category,
    pub src: Src,
    pub words: Vec<String>,
    /// The lines it comes from.
    pub lines: Vec<usize>,
    /// For a section line: its section.
    pub section: Option<String>,
    /// From a parent section, not the state's own.
    pub inherited: bool,
    /// `Key =`: nothing here (the parent isn't asked).
    pub blocked: bool,
    /// Only the button's other actions (the generated block).
    pub generated: bool,
    /// Every word is `key:`.
    pub alias: bool,
    /// Every word is `key:` to an internal key (F13-F24).
    pub internal_alias: bool,
    /// A named control from the table.
    pub curated: bool,
    pub comment: String,
}

/// A line of a later section that an earlier one hides.
#[derive(Clone, Debug)]
pub struct Override {
    pub section: String,
    pub line: usize,
    pub words: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub controls: Vec<Control>,
    pub overrides: Vec<Override>,
    hidden_interactions: BTreeSet<u16>,
}

/// What every key does in a state.
#[derive(Clone, Debug)]
pub struct View {
    pub state: &'static State,
    pub keys: BTreeMap<String, Slot>,
    /// The sections asked, in order.
    pub order: Vec<String>,
}

/// A [native] line's words split into controls: named ones by the words they claim, the rest as
/// one control for "the rest of this line". Only the words that count in `classes`.
fn native_parts(nb: &NativeBind, classes: &[&str]) -> Vec<(String, Option<&'static super::labels::ControlDef>, Vec<String>)> {
    let mut out: Vec<(String, Option<&'static super::labels::ControlDef>, Vec<String>)> = Vec::new();
    for w in &nb.words {
        let Some(name) = action_of(w) else { continue };
        // MAP is listed under on-foot actions but also opens the map in
        // vehicles. Follow the user's binding and keep vehicle reset visible.
        let vehicle_map = name == "MAP" && classes.contains(&"vehicle");
        if !vehicle_map && !classes.contains(&native_class(&name, nb.ctx)) {
            continue;
        }
        let def = control_of_word(&name);
        let id = def.map_or_else(|| format!("n:line:{}", nb.idx), |d| format!("n:{}", d.id));
        match out.iter_mut().find(|p| p.0 == id) {
            Some(p) => p.2.push(w.clone()),
            None => out.push((id, def, vec![w.clone()])),
        }
    }
    out
}

pub fn category_of_word(a: &str) -> Category {
    match class_of_word(a) {
        Some("menu" | "wheel") => return Category::Menu,
        Some(_) => return Category::Vehicle,
        None => {}
    }
    let has = |ps: &[&str]| ps.iter().any(|p| a.contains(p));
    if ["MOVE", "SPRINT", "JUMP", "DUCK", "DIVE", "CLIMB", "COVER"].iter().any(|p| a.starts_with(p)) {
        Category::Move
    } else if has(&["ATTACK", "AIM", "WEAPON", "RELOAD", "THROW", "MELEE", "FIRE"]) {
        Category::Combat
    } else if has(&["CAMERA", "LOOK", "RADAR", "HUD", "PING", "ZOOM"]) {
        Category::Camera
    } else {
        Category::Action
    }
}

/// Resolve an alias from the same state-filtered actions used on the target key.
fn native_control_on(model: &Model, key: &str, classes: &[&str]) -> Option<(String, Category)> {
    model.native.iter().filter(|n| n.key == key && !n.generated).flat_map(|n| native_parts(n, classes))
        .find_map(|(_, def, words)| {
            let d = def?;
            let first = action_of(words.first()?)?;
            Some((d.label_for(&first), d.cat))
        })
}

/// A short readable label and category for a section line.
pub fn describe_section(model: &Model, words: &[String], state: Option<&State>) -> (String, Category) {
    let classes: &[&str] = state.map_or(&["foot", "vehicle", "menu", "wheel"], |s| s.classes);
    describe_section_for(model, words, classes)
}

fn describe_section_for(model: &Model, words: &[String], classes: &[&str]) -> (String, Category) {
    if words.is_empty() {
        return (tr("Unbound here").into(), Category::Other);
    }
    let first = strip_timing(&words[0]);
    if let Some((l, c)) = group_label(first) {
        return (l.into(), c);
    }
    // layers
    if let Some(layer) = words.iter().find_map(|w| strip_timing(w).strip_prefix("layer:")) {
        let label = match layer.to_ascii_lowercase().as_str() {
            "radio" => tr("Radio menu").to_string(),
            "talk" => tr("Talk to the person (hold)").to_string(),
            "radio_tabs" => tr("Radio rail (hold)").to_string(),
            "radio_episodes" => tr("Radio episodes").to_string(),
            l => tr_format!("{} layer", prettify(l)),
        };
        return (label, Category::Vehicle);
    }
    // aliases: what the keys they press do
    let targets: Vec<String> = words.iter().filter_map(|w| alias_target(w)).collect();
    if first.starts_with("key:") && !targets.is_empty() {
        let mut labels: Vec<String> = Vec::new();
        let mut cat = Category::Other;
        for t in &targets {
            let mut target = native_control_on(model, t, classes);
            let internal = is_internal_key(t);
            if target.is_none() && internal {
                // A hidden key (F13-F24) is only a slot: say what it does, whatever kind it is.
                target = native_control_on(model, t, &["foot", "vehicle", "boat", "air", "bicycle", "menu", "wheel", "parachute", "lockpick"]);
            }
            let first_action = || {
                model
                    .native
                    .iter()
                    .filter(|n| n.key == *t)
                    .find_map(|n| n.words.iter().find_map(|w| action_of(w)))
                    // A hidden key with no [native] line holds a layer: the line's own actions say more.
                    .or_else(|| words.iter().find_map(|w| action_of(w)))
            };
            if let (Some((_, category)), Category::Other) = (&target, cat) {
                cat = *category;
            }
            let label = match (target, internal) {
                (Some((label, _)), true) => label,
                (Some((label, _)), false) => tr_format!("Acts as {} ({})", key_label(t), label),
                (None, true) => first_action().map_or_else(|| tr_format!("Acts as {}", key_label(t)), |a| prettify(&a)),
                (None, false) => tr_format!("Acts as {}", key_label(t)),
            };
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        return (labels.join(" / "), cat);
    }
    if let Some(p) = first.strip_prefix("pad:") {
        let l = match p.to_ascii_uppercase().as_str() {
            "LS_UP" => tr("Lean forward (stick up)").to_string(),
            "LS_DOWN" => tr("Lean back (stick down)").to_string(),
            "LS_LEFT" => tr("Stick left").to_string(),
            "LS_RIGHT" => tr("Stick right").to_string(),
            _ => tr_format!("Pad {p}", p = p),
        };
        return (l, Category::Vehicle);
    }
    if let Some(wp) = first.strip_prefix("weapon:") {
        let l = match wp {
            "next" => tr("Next weapon").to_string(),
            "prev" => tr("Previous weapon").to_string(),
            n => tr_format!("Weapon slot {n}", n = n),
        };
        return (l, Category::Combat);
    }
    let acts: Vec<String> = words.iter().filter_map(|w| action_of(w)).collect();
    let act = acts
        .iter()
        .find(|a| !["LOCKPICK_", "MINIGAME_", "SCRIPT_", "ID_"].iter().any(|p| a.starts_with(p)))
        .or_else(|| acts.first())
        .cloned();
    let Some(act) = act else { return (tr("Binding").into(), Category::Other) };
    let cat = category_of_word(&act);
    let cat = control_of_word(&act).map_or(cat, |d| d.cat);
    (prettify(&act), cat)
}

/// Where a row's action is written, which decides how it is removed or moved.
#[derive(Clone, Debug, PartialEq)]
pub enum RowSrc {
    /// The key's own [native] line.
    Native,
    /// Words of the key's line in `section` (several when the same action comes by two timings).
    Line { section: String, inherited: bool, words: Vec<String> },
    /// A hidden key's [native] line, which the key's line presses (`key:F22`).
    Hidden { key: String },
    /// An [options] key (`aim_key`, `pressure_key`).
    Option { name: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// One game action (catalogue name).
    Action(String),
    /// A `@group`: its readable name and the game actions in it.
    Group { word: String, label: String, members: Vec<String> },
    /// The controller button's other actions on a [native] key (read only, shown folded).
    Also(Vec<String>),
    /// A truekeys word that is not a game action (a layer, a weapon step, another key).
    Note(String),
    /// `Key =`: nothing here, the parent sections aren't asked.
    Blocked,
}

/// One thing a key does in a state: a row of the key panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub src: RowSrc,
    /// When it fires: "", "short press (0-80 ms)", "hold", "tap or hold" ...
    pub when: String,
    pub cat: Category,
}

/// "short(0-80):key:F21" -> "short press (0-80 ms)".
fn timing_of(word: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut w = word;
    loop {
        let (name, rest) = if let Some(r) = w.strip_prefix("toggle:") {
            (tr("toggle").to_string(), r)
        } else if let Some(r) = w.strip_prefix("tap:") {
            (tr("tap").to_string(), r)
        } else if let Some(r) = w.strip_prefix("short:") {
            (tr("short press").to_string(), r)
        } else if let Some(r) = w.strip_prefix("hold:") {
            (tr("hold").to_string(), r)
        } else if let Some((kind, r)) = w.strip_prefix("tap(").map(|r| (tr("tap"), r)).or_else(|| w.strip_prefix("short(").map(|r| (tr("short press"), r))) {
            match r.split_once("):") {
                Some((ms, rest)) => (format!("{kind} ({ms} ms)"), rest),
                None => break,
            }
        } else {
            break;
        };
        parts.push(name);
        w = rest;
    }
    parts.join(", ")
}

/// What a truekeys word that is not a game action does.
fn note_of(word: &str) -> Option<String> {
    let w = strip_timing(word);
    if let Some(l) = w.strip_prefix("layer:") {
        return Some(tr_format!("{} keys in front (truekeys layer [{l}])", prettify(l), l = l));
    }
    if let Some(p) = w.strip_prefix("weapon:") {
        return Some(match p {
            "next" => tr("Next weapon").to_string(),
            "prev" => tr("Previous weapon").to_string(),
            n => tr_format!("Weapon slot {n}", n = n),
        });
    }
    if let Some(p) = w.strip_prefix("pad:") {
        return Some(tr_format!("Controller input {p}", p = p));
    }
    if let Some(l) = w.strip_prefix("level:") {
        return Some(tr_format!("Pressure level {l}", l = l));
    }
    None
}

/// F15 opens the game's radio menu and the matching layer supplies its mouse controls.
/// Keep the two words on one editable row. Station taps and custom F15 actions stay separate.
pub(super) fn radio_menu_pair(model: &Model, words: &[String]) -> Option<(usize, usize)> {
    let mut layers = words.iter().enumerate().filter(|(_, w)| {
        matches!(w.split_once("layer:"), Some(("" | "toggle:", name)) if name.eq_ignore_ascii_case("radio"))
    });
    let (layer, word) = layers.next()?;
    let mut keys = words.iter().enumerate().filter(|(_, w)| {
        matches!(w.split_once("key:"), Some(("" | "hold:" | "toggle:", key)) if key.eq_ignore_ascii_case("F15"))
    });
    let (key, alias) = keys.next()?;
    if layers.next().is_some() || keys.next().is_some() || word.starts_with("toggle:") != alias.starts_with("toggle:")
        || model.native.iter().any(|n| n.key == "F15" && !n.words.is_empty()) {
        return None;
    }
    Some((layer, key))
}

/// Everything a key does in a state, one row per game action (a @group and the controller button's
/// other actions as one row each), in file order, the state's own lines first.
pub fn key_rows(model: &Model, slot: &Slot) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let cat_of = |a: &str| super::actions::find(a).map_or_else(|| category_of_word(a), |i| i.cat);
    // The same action by the same route twice (a short press and a hold of F22): one row.
    fn push(out: &mut Vec<Row>, r: Row) {
        if let Some(o) = out.iter_mut().find(|o| o.kind == r.kind && std::mem::discriminant(&o.src) == std::mem::discriminant(&r.src) && same_route(&o.src, &r.src)) {
            if !r.when.is_empty() && !o.when.split(tr(" or ")).any(|w| w == r.when) {
                o.when = if o.when.is_empty() { r.when } else { tr_format!("{} or {}", o.when, r.when) };
            }
            if let (RowSrc::Line { words: a, .. }, RowSrc::Line { words: b, .. }) = (&mut o.src, r.src) {
                a.extend(b);
            }
            return;
        }
        out.push(r);
    }
    fn same_route(a: &RowSrc, b: &RowSrc) -> bool {
        match (a, b) {
            (RowSrc::Line { section: x, .. }, RowSrc::Line { section: y, .. }) => x == y,
            (RowSrc::Hidden { key: x }, RowSrc::Hidden { key: y }) => x == y,
            _ => true,
        }
    }
    for c in &slot.controls {
        if c.src == Src::Option {
            out.push(Row { kind: RowKind::Note(c.label.clone()), src: RowSrc::Option { name: c.words[0].clone() }, when: String::new(), cat: c.cat });
            continue;
        }
        if c.blocked {
            let section = c.section.clone().unwrap_or_default();
            out.push(Row { kind: RowKind::Blocked, src: RowSrc::Line { section, inherited: c.inherited, words: Vec::new() }, when: String::new(), cat: Category::Other });
            continue;
        }
        if c.src == Src::Native {
            let acts: Vec<String> = c.words.iter().filter_map(|w| action_of(w)).collect();
            if c.generated {
                if let Some(first) = acts.first() {
                    let cat = cat_of(first);
                    match out.iter_mut().find(|r| matches!(r.kind, RowKind::Also(_)) && r.src == RowSrc::Native) {
                        Some(Row { kind: RowKind::Also(v), .. }) => v.extend(acts),
                        _ => out.push(Row { kind: RowKind::Also(acts), src: RowSrc::Native, when: String::new(), cat }),
                    }
                }
                continue;
            }
            for a in acts {
                let cat = cat_of(&a);
                push(&mut out, Row { kind: RowKind::Action(a), src: RowSrc::Native, when: String::new(), cat });
            }
            continue;
        }
        let section = c.section.clone().unwrap_or_default();
        let line = |w: &String| RowSrc::Line { section: section.clone(), inherited: c.inherited, words: vec![w.clone()] };
        let radio = radio_menu_pair(model, &c.words);
        for (i, w) in c.words.iter().enumerate() {
            if radio.is_some_and(|(layer, key)| i == layer || i == key) {
                let when = tr(if w.starts_with("toggle:") { "toggle" } else { "hold" }).into();
                push(&mut out, Row { kind: RowKind::Note(tr("Radio menu").into()), src: line(w), when, cat: Category::Vehicle });
                continue;
            }
            let when = timing_of(w);
            let bare = strip_timing(w);
            if let Some(k) = alias_target(w) {
                if !is_internal_key(&k) {
                    push(&mut out, Row { kind: RowKind::Note(tr_format!("Acts as {}", key_label(&k))), src: line(w), when, cat: Category::Other });
                    continue;
                }
                let lines: Vec<&NativeBind> = model.native.iter().filter(|n| n.key == k).collect();
                let mut any = false;
                for n in lines.iter().filter(|n| !n.generated) {
                    for a in n.words.iter().filter_map(|w| action_of(w)) {
                        any = true;
                        let cat = cat_of(&a);
                        push(&mut out, Row { kind: RowKind::Action(a), src: RowSrc::Hidden { key: k.clone() }, when: when.clone(), cat });
                    }
                }
                let also: Vec<String> = lines.iter().filter(|n| n.generated).flat_map(|n| n.words.iter().filter_map(|w| action_of(w))).collect();
                if let Some(first) = also.first() {
                    any = true;
                    let cat = cat_of(first);
                    push(&mut out, Row { kind: RowKind::Also(also), src: RowSrc::Hidden { key: k.clone() }, when: when.clone(), cat });
                }
                if !any {
                    let text = if k == "F15" {
                        // crates/controls/src/lib.rs: the D-pad-left-only hidden mappings go to F15.
                        tr("Radio menu: the game's D-pad left mappings that have no action name").to_string()
                    } else {
                        tr_format!("Presses {}, which does nothing", key_label(&k))
                    };
                    push(&mut out, Row { kind: RowKind::Note(text), src: line(w), when, cat: Category::Vehicle });
                }
            } else if bare.starts_with('@') {
                let members: Vec<String> = model.expand_words(&[bare.to_string()]).iter().filter_map(|w| action_of(w)).collect();
                let (label, cat) = group_label(bare).map_or_else(|| (bare.to_string(), Category::Other), |(l, c)| (l.to_string(), c));
                push(&mut out, Row { kind: RowKind::Group { word: bare.to_ascii_uppercase(), label, members }, src: line(w), when, cat });
            } else if let Some(a) = action_of(w) {
                let cat = cat_of(&a);
                push(&mut out, Row { kind: RowKind::Action(a), src: line(w), when, cat });
            } else if let Some(n) = note_of(w) {
                push(&mut out, Row { kind: RowKind::Note(n), src: line(w), when, cat: Category::Other });
            }
        }
    }
    out
}

/// What every key does in `state`.
pub fn state_view(model: &Model, state: &'static State) -> View {
    live_view(model, state, None)
}

/// These overlays claim mouse buttons in the runtime. Aiming only changes
/// the lookup chain, and melee decides whether to suppress each attack separately.
pub fn live_mouse_layer(id: &str) -> bool {
    matches!(id, "wheel" | "lockpick" | "pool_ball" | "pool_cue" | "map" | "photo"
        | "radio" | "radio_tabs" | "radio_episodes" | "talk")
}

/// In the live display the same overlay can sit on several different base
/// layouts. Keep manual views and their editing targets independent of the game.
pub fn live_view(model: &Model, state: &'static State, base_id: Option<&str>) -> View {
    let live_base = base_id.and_then(self::state).filter(|s| {
        matches!(state.id, "radio" | "radio_tabs" | "radio_episodes" | "talk")
            && matches!(s.id, "foot" | "car" | "motorbike" | "bicycle" | "boat" | "heli" | "plane" | "passenger")
    });
    let base = live_base.unwrap_or(state);
    let (order, layer_count) = state.order_with_base(model, base);
    // Radio adds wheel actions. Talking has no native actions of its own.
    let native_classes = if live_base.is_some() && state.id != "talk" {
        Cow::Owned([state.classes, base.classes].concat())
    } else {
        Cow::Borrowed(base.classes)
    };
    // The runtime withholds physical mouse buttons claimed by a layer, even
    // for empty bindings. Keyboard input and explicit key: routes still work.
    let mut claimed_buttons: BTreeSet<&str> = BTreeSet::new();
    if base_id.is_some() && live_mouse_layer(state.id) {
        for layer in order[..layer_count].iter().filter_map(|name| model.section(name)) {
            claimed_buttons.extend(layer.binds.iter().map(|b| b.key.as_str()).filter(|k| k.starts_with("Mouse")));
        }
    }
    let mut keys: BTreeMap<String, Slot> = BTreeMap::new();
    // [native]
    for nb in &model.native {
        if claimed_buttons.contains(nb.key.as_str()) { continue; }
        for (id, def, words) in native_parts(nb, &native_classes) {
            let slot = keys.entry(nb.key.clone()).or_default();
            if let Some(hit) = slot.controls.iter_mut().find(|c| c.id == id && c.src == Src::Native) {
                hit.words.extend(words);
                hit.lines.push(nb.idx);
                hit.generated = hit.generated && nb.generated;
                continue;
            }
            let first = action_of(&words[0]).unwrap_or_default();
            slot.controls.push(Control {
                id,
                label: def.map_or_else(|| prettify(&first), |d| d.label_for(&first)),
                cat: def.map_or_else(|| category_of_word(&first), |d| d.cat),
                src: Src::Native,
                words,
                lines: vec![nb.idx],
                section: None,
                inherited: false,
                blocked: false,
                generated: nb.generated,
                alias: false,
                internal_alias: false,
                curated: def.is_some(),
                comment: nb.comment.clone(),
            });
        }
    }
    // [options] keys
    for (name, label, about) in KEY_OPTIONS {
        if !key_option_in(name, base) {
            continue;
        }
        let Some((key, o)) = model.options.get(*name).and_then(|o| canon_key(&o.value).map(|k| (k, o))) else { continue };
        keys.entry(key).or_default().controls.push(Control {
            id: format!("o:{name}"),
            label: tr(label).to_string(),
            cat: if *name == "aim_key" { Category::Combat } else { Category::Action },
            src: Src::Option,
            words: vec![name.to_string()],
            lines: vec![o.idx],
            section: Some("options".into()),
            inherited: false,
            blocked: false,
            generated: false,
            alias: false,
            internal_alias: false,
            curated: true,
            comment: about.to_string(),
        });
    }
    // sections, front to back
    let own = state.edit_section(model);
    let shared_foot = own == "foot" && state.id != "foot";
    let mut seen = BTreeSet::new();
    for (idx, name) in order.iter().enumerate() {
        let context = if idx < layer_count { state } else { base };
        let is_own = name == context.edit_section(model);
        let Some(sec) = model.section(name) else { continue };
        // the last line for a key wins
        let mut last: Vec<&SectionBind> = Vec::new();
        for b in &sec.binds {
            match last.iter().position(|x| x.key == b.key) {
                Some(i) => last[i] = b,
                None => last.push(b),
            }
        }
        let chain = model.chain_of(name);
        let def = section_default_class(name, &chain);
        for b in last {
            // Config::lookup picks the first physical-key entry, even when it is empty.
            // Whether an action belongs in a specialised editor view cannot unmask a parent.
            if !seen.insert(b.key.as_str()) {
                if let Some(slot) = keys.get_mut(&b.key) {
                    slot.overrides.push(Override { section: name.clone(), line: b.idx, words: b.words.clone() });
                }
                continue;
            }
            let expanded = model.expand_words(&b.words);
            let mut classes: BTreeSet<&str> = expanded.iter().filter_map(|w| action_of(w)).filter_map(|a| class_of_word(&a)).collect();
            let has_plain = expanded.iter().any(|w| action_of(w).is_none_or(|a| class_of_word(&a).is_none()));
            if b.words.is_empty() || has_plain || classes.is_empty() {
                classes.insert(def);
            }
            let generic_route = b.words.is_empty() || expanded.iter().any(|w| action_of(w).is_none());
            // Keep explicit cross-class edits (e.g. menu actions on Enter) visible.
            // Parachute and lockpicking share [foot] for editing, but ordinary
            // on-foot interactions still belong only on the on-foot page.
            let explicit = is_own && !(shared_foot && classes.contains("foot"));
            let applies = explicit || generic_route || classes.contains("*") || def == "*" || context.classes.iter().any(|c| classes.contains(c));
            if !applies { continue; }
            let slot = keys.entry(b.key.clone()).or_default();
            let alias = !b.words.is_empty() && b.words.iter().all(|w| alias_target(w).is_some());
            let internal = alias && b.words.iter().all(|w| alias_target(w).is_some_and(|k| is_internal_key(&k)));
            let (label, cat) = describe_section_for(model, &b.words, &native_classes);
            slot.controls.insert(
                0,
                Control {
                    id: format!("s:{name}:{}", b.words.join(" ")),
                    label,
                    cat,
                    src: Src::Section,
                    words: b.words.clone(),
                    lines: vec![b.idx],
                    section: Some(name.clone()),
                    inherited: name != own,
                    blocked: b.words.is_empty(),
                    generated: false,
                    alias,
                    internal_alias: internal,
                    curated: false,
                    comment: b.comment.clone(),
                },
            );
        }
    }
    // Some native actions use two simultaneous sources: the physical key, plus a
    // key:Fn route to the same action. Keep the physical half editable next to the
    // hidden half even when its generic native class isn't shown on this page.
    for (physical, slot) in &mut keys {
        if claimed_buttons.contains(physical.as_str()) { continue; }
        let paired: BTreeSet<String> = slot.controls.iter().filter(|c| c.src == Src::Section)
            .flat_map(|c| c.words.iter().filter_map(|w| alias_target(w))).filter(|k| is_internal_key(k))
            .flat_map(|k| model.native.iter().filter(move |n| !n.generated && n.key == k).flat_map(|n| n.words.iter().filter_map(|w| action_of(w))))
            .collect();
        // Moving one action leaves the physical key's short/hold words unchanged.
        if state.id == "foot" && slot.controls.iter().any(|c| c.src == Src::Section && !c.inherited && c.internal_alias) {
            slot.hidden_interactions.extend(paired.iter().filter_map(|name| super::actions::find(name))
                .filter(|a| control_of_word(&a.name).is_some_and(|c| c.id == "interact")).map(|a| a.index));
        }
        if paired.is_empty() { continue; }
        for n in model.native.iter().filter(|n| !n.generated && &n.key == physical) {
            for w in &n.words {
                let Some(a) = action_of(w) else { continue };
                if !paired.contains(&a) || slot.controls.iter().any(|c| c.src == Src::Native && c.words.iter().any(|w| action_of(w).as_ref()==Some(&a))) { continue; }
                slot.controls.push(Control { id: format!("paired:{a}"), label: prettify(&a),
                    cat: category_of_word(&a), src: Src::Native, words: vec![w.clone()], lines: vec![n.idx],
                    section: None, inherited: false, blocked: false, generated: false, alias: false,
                    internal_alias: false, curated: true, comment: n.comment.clone() });
            }
        }
    }
    View { state, keys, order }
}

/// The control to show on a keycap: the first that is a function of its own.
pub fn primary(slot: &Slot) -> Option<&Control> {
    slot.controls
        .iter()
        .find(|c| !c.generated && !c.internal_alias && !c.blocked)
        .or_else(|| slot.controls.iter().find(|c| !c.internal_alias && !c.blocked))
        .or_else(|| slot.controls.iter().find(|c| !c.blocked && c.alias))
}

/// How many more functions than the primary one a key has (for "+2" on the keycap).
pub fn extra_count(slot: &Slot) -> usize {
    slot.controls.iter().filter(|c| !c.generated && !c.internal_alias && !c.blocked).count().saturating_sub(1)
}

/// A key's bindings in a state, to compare with the default ("changed" dot).
pub fn slot_sig(slot: Option<&Slot>) -> String {
    let Some(s) = slot else { return String::new() };
    s.controls.iter().map(|c| {
        // A native row's line number identifies where to edit it. Inserting
        // comments above that row should not mark it as a new binding.
        let id = if c.id.starts_with("n:line:") { "n:line" } else { &c.id };
        format!("{}|{}|{}", c.section.as_deref().unwrap_or("native"), id, c.words.join(" "))
    }).chain(s.hidden_interactions.iter().map(|i| format!("interact|{i}"))).collect::<Vec<_>>().join("\n")
}

// ---------- warnings ----------

#[derive(Clone, Debug)]
pub enum Conflict {
    /// One key carries two functions.
    TwoFunctions { key: String, labels: Vec<String> },
    /// One function is on two keys.
    TwoKeys { keys: Vec<String>, label: String },
}

/// CONTRIBUTING rule 2 in a state: keys with more than one real function, and functions on more
/// than one key. Only named [native] functions on separate lines count: functions on one line are
/// one button by design, generated lines are that button's other actions, and aliases / section
/// lines aren't counted.
pub fn conflicts_of(view: &View) -> Vec<Conflict> {
    let mut out = Vec::new();
    if view.state.exempt {
        return out;
    }
    let real = |c: &&Control| c.src == Src::Native && c.curated && !c.generated;
    let mut by_control: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    for (key, slot) in &view.keys {
        let cs: Vec<&Control> = slot.controls.iter().filter(real).collect();
        // controls that share a line are one button
        let mut groups: Vec<Vec<&Control>> = Vec::new();
        for c in &cs {
            let mut merged = vec![*c];
            let mut i = 0;
            while i < groups.len() {
                if groups[i].iter().any(|o| o.lines.iter().any(|l| c.lines.contains(l))) {
                    merged.extend(groups.remove(i));
                } else {
                    i += 1;
                }
            }
            groups.push(merged);
        }
        if groups.len() > 1 {
            out.push(Conflict::TwoFunctions { key: key.clone(), labels: groups.iter().map(|g| g[0].label.clone()).collect() });
        }
        if !is_internal_key(key) {
            for c in cs {
                match by_control.iter_mut().find(|x| x.0 == c.id) {
                    Some(x) => {
                        x.2.insert(key.clone());
                    }
                    None => by_control.push((c.id.clone(), c.label.clone(), BTreeSet::from([key.clone()]))),
                }
            }
        }
    }
    for (_, label, keys) in by_control {
        if keys.len() > 1 {
            out.push(Conflict::TwoKeys { keys: keys.into_iter().collect(), label });
        }
    }
    out
}

/// A function the game needs that no key carries.
#[derive(Clone, Debug)]
pub struct Missing {
    pub id: String,
    pub label: String,
    pub state: &'static str,
}

pub fn missing_requirements(model: &Model) -> Vec<Missing> {
    let mut views: BTreeMap<&str, View> = BTreeMap::new();
    let mut view = |id: &'static str| -> View { views.entry(id).or_insert_with(|| state_view(model, state(id).unwrap())).clone() };
    let has = |v: &View, pred: &dyn Fn(&Control) -> bool| v.keys.values().any(|s| s.controls.iter().any(pred));
    let mut out = Vec::new();
    for c in CONTROLS {
        let Some(req) = c.required else { continue };
        let v = view(state(req).unwrap().id);
        let id = format!("n:{}", c.id);
        if !has(&v, &|x| x.id == id) {
            out.push(Missing { id: c.id.into(), label: c.label(), state: v.state.id });
        }
    }
    let foot = view("foot");
    for (g, label) in [("@LS_UP", tr("Move forward")), ("@LS_DOWN", tr("Move backward")), ("@LS_LEFT", tr("Move left")), ("@LS_RIGHT", tr("Move right"))] {
        if !has(&foot, &|x| x.src == Src::Section && x.words.iter().any(|w| w.to_ascii_uppercase().contains(g))) {
            out.push(Missing { id: g.into(), label: label.into(), state: "foot" });
        }
    }
    let car = view("car");
    for (g, label) in [("@STEER_LEFT", tr("Steer left")), ("@STEER_RIGHT", tr("Steer right"))] {
        if !has(&car, &|x| x.src == Src::Section && x.words.iter().any(|w| w.to_ascii_uppercase().contains(g))) {
            out.push(Missing { id: g.into(), label: label.into(), state: "car" });
        }
    }
    let acts = |x: &Control, f: &dyn Fn(&str) -> bool| x.words.iter().any(|w| action_of(w).is_some_and(|a| f(&a)));
    if !has(&car, &|x| acts(x, &|a| a.starts_with("VEH_ACCELERATE"))) {
        out.push(Missing { id: "accelerate".into(), label: tr("Accelerate").into(), state: "car" });
    }
    if !has(&car, &|x| acts(x, &|a| a == "VEH_BRAKE" || a == "VEH_CAR_BRAKE")) {
        out.push(Missing { id: "brake".into(), label: tr("Brake").into(), state: "car" });
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarnKind {
    /// A line or word the game skips.
    Syntax,
    /// "One function, one key" broken.
    Conflict,
    /// Nothing does something the game needs.
    Missing,
}

#[derive(Clone, Debug)]
pub struct Warning {
    pub kind: WarnKind,
    pub state: Option<&'static str>,
    pub key: Option<String>,
    pub line: Option<usize>,
    pub text: String,
}

/// Everything wrong with a file, as short readable lines.
pub fn warnings(model: &Model) -> Vec<Warning> {
    let mut out: Vec<Warning> = model.issues.iter().map(|(l, t)| Warning { kind: WarnKind::Syntax, state: None, key: None, line: Some(*l), text: t.clone() }).collect();
    for s in STATES {
        for c in conflicts_of(&state_view(model, s)) {
            let (key, text) = match c {
                Conflict::TwoFunctions { key, labels } => (Some(key.clone()), tr_format!("{}: {} carries {}", tr(s.label), key_label(&key), labels.join(tr(" and ")))),
                Conflict::TwoKeys { keys, label } => {
                    (None, tr_format!("{}: {label} is on {}", tr(s.label), keys.iter().map(|k| key_label(k)).collect::<Vec<_>>().join(tr(" and ")), label = label))
                }
            };
            out.push(Warning { kind: WarnKind::Conflict, state: Some(s.id), key, line: None, text });
        }
    }
    for m in missing_requirements(model) {
        let label = state(m.state).map_or(m.state, |s| tr(s.label));
        out.push(Warning { kind: WarnKind::Missing, state: Some(m.state), key: None, line: None, text: tr_format!("{label}: nothing is bound to {}", m.label, label = label) });
    }
    out
}

/// Every key the parser knows that does nothing in this state (for pickers).
pub fn free_keys(view: &View) -> Vec<String> {
    super::keys::all_keys().iter().filter(|k| view.keys.get(*k).is_none_or(|s| s.controls.is_empty())).cloned().collect()
}

/// A named control's definition, by a view control's id (`n:jump` -> jump).
pub fn control_def(c: &Control) -> Option<&'static super::labels::ControlDef> {
    c.id.strip_prefix("n:").and_then(control_by_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_model() -> Model {
        Model::build(&Doc::parse(crate::editor::default_ini()))
    }

    #[test]
    fn comments_do_not_mark_unrelated_keys_as_changed() {
        let original = Doc::parse(crate::editor::default_ini());
        let annotated = Doc::parse(&format!("# my keys\n{}", original.text()));
        let (normal, edited) = (Model::build(&original), Model::build(&annotated));
        let mut changed = Vec::new();
        for state in STATES {
            let (a, b) = (state_view(&normal, state), state_view(&edited, state));
            for key in a.keys.keys() {
                if slot_sig(a.keys.get(key)) != slot_sig(b.keys.get(key)) {
                    changed.push((state.id, key.clone()));
                }
            }
        }
        assert!(changed.is_empty(), "{} false changes, first: {:?}", changed.len(), changed.first());
        let moved = crate::editor::ops::swap_keys(&annotated, "foot", "R", "F11").unwrap().0;
        assert!(crate::editor::ops::key_changed(&moved, &original, "foot", "R"));
        assert!(crate::editor::ops::key_changed(&moved, &original, "foot", "F11"));
    }

    #[test]
    fn the_default_is_clean() {
        let m = default_model();
        let w = warnings(&m);
        assert!(w.is_empty(), "{:#?}", w.iter().map(|w| &w.text).collect::<Vec<_>>());
        assert_eq!(m.option("log"), Some("off"));
    }

    #[test]
    fn live_overlays_inherit_the_actual_base_and_keep_layer_priority() {
        let model = default_model();
        for overlay in ["radio", "radio_tabs", "radio_episodes", "talk"] {
            let page = state(overlay).unwrap();
            let manual = state_view(&model, page);
            for id in ["foot", "car", "boat", "heli", "passenger", "bicycle"] {
                let underlying = state_view(&model, state(id).unwrap());
                let live = live_view(&model, page, Some(id));
                assert!(live.order.ends_with(&underlying.order));
                for key in ["W", "A", "F"] {
                    let main = |view: &View| view.keys.get(key).and_then(primary).map(|c| c.label.clone());
                    assert_eq!(main(&live), main(&underlying), "{overlay} over {id}: {key}");
                }
                let key = if overlay == "talk" { "Mouse1" } else { "WheelUp" };
                let first = |view: &View| primary(&view.keys[key]).unwrap().id.clone();
                assert_eq!(first(&live), first(&manual), "{overlay} over {id}: {key}");
            }
        }
    }

    #[test]
    fn live_radio_alias_uses_the_underlying_native_action() {
        let text = crate::editor::default_ini().replacen("[radio : -]", "[radio : -]\nJ = key:F", 1);
        let model = Model::build(&Doc::parse(&text));
        for (base, expected) in [("foot", "Enter"), ("car", "Vehicle exit")] {
            let view = live_view(&model, state("radio").unwrap(), Some(base));
            let label = &primary(&view.keys["J"]).unwrap().label;
            assert!(label.contains(expected), "{base}: {label}");
        }
    }

    #[test]
    fn live_layers_claim_mouse_buttons_but_leave_native_keyboard_input_alone() {
        let text = crate::editor::default_ini().replacen("[radio : -]", "[radio : -]\nF =", 1)
            .replacen("[radio_tabs : -]", "[radio_tabs : -]\nMouse1 =", 1);
        let model = Model::build(&Doc::parse(&text));
        let radio = state("radio").unwrap();
        let has_native = |slot: &Slot| slot.controls.iter().any(|c| c.src == Src::Native);
        assert!(has_native(&state_view(&model, radio).keys["Mouse1"]));
        for overlay in ["radio", "radio_tabs", "radio_episodes", "talk"] {
            let live = live_view(&model, state(overlay).unwrap(), Some("car"));
            for key in ["Mouse1", "Mouse2"] {
                assert!(!has_native(&live.keys[key]), "{overlay}: {key}");
            }
            assert_eq!(primary(&live.keys["F"]).unwrap().label, "Vehicle exit");
            if overlay == "radio_tabs" {
                assert!(primary(&live.keys["Mouse1"]).is_none());
            }
        }
    }

    #[test]
    fn live_weapon_wheel_keeps_only_the_layer_actions_on_its_mouse_buttons() {
        let model = default_model();
        let wheel = state("wheel").unwrap();
        let manual = state_view(&model, wheel);
        let live = live_view(&model, wheel, Some("foot"));
        for key in ["Mouse1", "Mouse2"] {
            assert!(manual.keys[key].controls.iter().any(|c| c.src == Src::Native));
            assert!(!live.keys[key].controls.iter().any(|c| c.src == Src::Native));
            assert_eq!(primary(&live.keys[key]).unwrap().section.as_deref(), Some("wheel"));
        }
    }

    #[test]
    fn only_explicit_layer_bindings_claim_the_mouse_even_when_empty() {
        let text = "[native]\nMouse1 = ATTACK FRONTEND_ACCEPT LOCKPICK_LEFT_LR\nMouse2 = AIM FRONTEND_CANCEL LOCKPICK_LEFT_UD\n\
            [foot]\nMouse2 =\n[menu : -]\nMouse2 =\n[map : -]\nMouse1 =\n[photo : -]\nMouse1 =\n\
            [pool_ball : -]\nMouse1 =\n[pool_cue : -]\nMouse1 =\n[minigame : -]\nMouse1 =\n[melee : -]\nMouse1 =\n[aim : -]\nMouse1 =\n";
        let model = Model::build(&Doc::parse(text));
        for id in ["map", "photo", "pool_ball", "pool_cue", "lockpick", "melee", "aim"] {
            let base = if matches!(id, "map" | "photo") { "menu" } else { "foot" };
            let view = live_view(&model, state(id).unwrap(), Some(base));
            let native = |key: &str| view.keys[key].controls.iter().any(|c| c.src == Src::Native);
            assert_eq!(native("Mouse1"), matches!(id, "melee" | "aim"), "{id}");
            assert!(native("Mouse2"), "{id} must not claim an inherited binding");
        }
    }

    #[test]
    fn vehicle_exit_label_follows_the_action_without_splitting_the_control() {
        let default = crate::editor::default_ini();
        let remapped = default.replacen("F = VEH_EXIT", "K = INPUT_VEH_EXIT", 1);
        for (text, exit_key) in [(default, "F"), (remapped.as_str(), "K")] {
            let model = Model::build(&Doc::parse(text));
            let foot = state_view(&model, state("foot").unwrap());
            let enter = primary(&foot.keys["F"]).unwrap();
            assert_eq!(enter.label, "Enter");
            for id in ["car", "motorbike", "bicycle", "boat", "heli", "plane", "passenger"] {
                let vehicle = state_view(&model, state(id).unwrap());
                let exit = primary(&vehicle.keys[exit_key]).unwrap();
                assert_eq!(exit.label, "Vehicle exit", "{id}");
                assert_eq!(exit.id, enter.id);
            }
        }
    }

    #[test]
    fn hidden_vehicle_exit_alias_uses_the_localized_action() {
        use crate::i18n::{self, Language};
        let text = crate::editor::default_ini().replacen("F = VEH_EXIT", "F24 = VEH_EXIT", 1);
        let model = Model::build(&Doc::parse(&text));
        let previous = i18n::current();
        for (language, expected) in [
            (Language::English, "Vehicle exit"),
            (Language::BrazilianPortuguese, "Sair do veículo"),
            (Language::SimplifiedChinese, "离开载具"),
        ] {
            i18n::set(language);
            let (label, cat) = describe_section(&model, &["key:F24".into()], state("car"));
            assert_eq!(label, expected);
            assert_eq!(cat, Category::Vehicle);
        }
        i18n::set(previous);
    }

    #[test]
    fn vehicle_map_follows_the_configured_key() {
        let default = crate::editor::default_ini();
        let bike = state("motorbike").unwrap();
        let view = state_view(&default_model(), bike);
        assert_eq!(primary(&view.keys["M"]).unwrap().id, "n:map");
        assert!(view.keys["M"].controls.iter().any(|c| c.words.iter().any(|w| w == "VEHICLE_RESET")));
        let changed = default.replacen("M = MAP", "K = MAP", 1);
        let model = Model::build(&Doc::parse(&changed));
        for id in ["foot", "motorbike", "car", "boat"] {
            let view = state_view(&model, state(id).unwrap());
            assert!(view.keys["K"].controls.iter().any(|c| c.id == "n:map"));
            assert!(!view.keys.get("M").is_some_and(|s| s.controls.iter().any(|c| c.id == "n:map")));
        }
    }

    #[test]
    fn the_default_reads_well() {
        let m = default_model();
        let foot = state_view(&m, state("foot").unwrap());
        let label = |v: &View, k: &str| primary(&v.keys[k]).map(|c| c.label.clone()).unwrap();
        assert_eq!(label(&foot, "Space"), "Jump");
        assert_eq!(label(&foot, "R"), "Reload");
        assert_eq!(label(&foot, "J"), "Melee grapple release");
        assert_eq!(label(&foot, "W"), "Move forward");
        assert_eq!(label(&foot, "E"), "Pickup / Context");
        assert_eq!(label(&foot, "CapsLock"), "Special ability");
        assert_eq!(label(&foot, "V"), "Next camera");
        assert_eq!(label(&foot, "1"), "Weapon slot 1");
        assert_eq!(label(&foot, "Tab"), "Open wheel menu");
        let aim = state_view(&m, state("aim").unwrap());
        assert_eq!(label(&aim, "X"), "Switch shoulder");
        assert_eq!(label(&aim, "V"), "Accurate aim");
        let car = state_view(&m, state("car").unwrap());
        assert_eq!(label(&car, "A"), "Steer left");
        assert_eq!(label(&car, "Q"), "Radio menu");
        assert_eq!(label(&car, "G"), "Acts as G (Vehicle horn)");
        let radio = state_view(&m, state("radio").unwrap());
        assert_eq!(label(&radio, "Mouse2"), "Radio rail (hold)");
        let menu = state_view(&m, state("menu").unwrap());
        assert_eq!(label(&menu, "Space"), "Menu accept");
        let photo = state_view(&m, state("photo").unwrap());
        for k in ["I", "J", "K", "L"] {
            assert!(photo.keys[k].controls.iter().any(|c| c.section.as_deref() == Some("photo")));
            assert!(!menu.keys.get(k).is_some_and(|s| s.controls.iter().any(|c| c.section.as_deref() == Some("photo"))));
        }
        // the F-keys the plug-in uses itself are internal, never on the board
        assert!(foot.keys.get("F22").is_some_and(|s| s.controls.iter().any(|c| c.label == "Context")));
        // what E really sends: one row per game action, with how it gets there
        let rows = key_rows(&m, &foot.keys["E"]);
        let pick = rows.iter().find(|r| r.kind == RowKind::Action("PICKUP".into())).unwrap();
        assert_eq!((pick.when.as_str(), &pick.src), ("short press (0-80 ms)", &RowSrc::Hidden { key: "F21".into() }));
        let loot = rows.iter().find(|r| r.kind == RowKind::Action("LOOT".into())).unwrap();
        assert_eq!(loot.when, "short press (115-195 ms) or hold");
        assert_eq!(rows.iter().filter(|r| r.kind == RowKind::Action("LOOT".into())).count(), 1);
        assert!(rows.iter().any(|r| matches!(r.kind, RowKind::Also(_))));
        let w = key_rows(&m, &foot.keys["W"]);
        assert!(matches!(&w[0].kind, RowKind::Group { word, .. } if word == "@LS_UP"));
    }

    #[test]
    fn words_are_checked_as_the_parser_does() {
        let g = default_model().groups;
        for ok in ["short(0-80):key:F21", "hold:key:F22", "tap(350-470):HUD_QUICK_SELECT_STICK_UP", "toggle:layer:radio", "VEH_ACCELERATE*level", "ID_302*-0.35", "@ls_up", "weapon:9", "level:+0.05", "pad:LS_UP"] {
            assert_eq!(check_word(ok, &g), None, "{ok}");
        }
        for bad in ["toggle:tap:X", "hold:short:X", "tap(5-1):X", "@NOPE", "key:Win", "pad:ZZ", "A*x", "weapon:0", "layer:", "bad-name"] {
            assert!(check_word(bad, &g).is_some(), "{bad}");
        }
    }

    #[test]
    fn syntax_problems_are_found() {
        let m = Model::build(&Doc::parse("x = y\n[foot]\nNope = JUMP\nW = @NOPE\njunk\n[a : nothere]\n"));
        let w: Vec<String> = warnings(&m).into_iter().filter(|w| w.kind == WarnKind::Syntax).map(|w| w.text).collect();
        assert_eq!(w.len(), 5, "{w:?}");
    }
}
