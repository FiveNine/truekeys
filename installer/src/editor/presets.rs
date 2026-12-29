//! Presets: sequences of the same edits a person makes by hand, so they work on any file. A step
//! whose starting line isn't there is skipped with a note, never guessed.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0). One change:
//! the motorbike lean moves the file's own lean lines to the new keys instead of writing `pad:`
//! targets itself (truekeys' rule: no new controller input).

use crate::i18n::tr;
use super::doc::Doc;
use super::keys::key_eq;
use super::model::{warnings, Model, WarnKind};
use super::ops::{move_native_words, remove_bind, set_bind, set_option, unbind};

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Shown before it is applied.
    pub caution: Option<&'static str>,
}

pub static PRESETS: &[Preset] = &[
    Preset { id: "default", label: "Upstream default", description: "The bindings truekeys ships with.", caution: None },
    Preset {
        id: "azerty",
        label: "AZERTY (ZQSD)",
        description: "Upstream default with only A/Q and W/Z swapped.",
        caution: None,
    },
    Preset {
        id: "gta",
        label: "GTA V / FPS style",
        description: "L Alt switches character, Mouse 4 is the pressure meter, middle mouse pings, motorbike lean on L Shift / L Ctrl, and aircraft fly on W S (pitch), A D (roll), Q E (yaw), L Shift / L Ctrl (throttle), J (vertical flight mode) and K (radio menu).",
        caution: Some("Built from the file's own documentation and checked for what it writes, but not tried in the game yet: try it and adjust."),
    },
];

/// What applying a preset did.
pub struct Applied {
    pub doc: Doc,
    /// The steps that were made.
    pub steps: Vec<String>,
    /// Skipped steps, notes and things the result still flags.
    pub notes: Vec<String>,
}

/// A step's outcome: the new document and its notes, or why it was skipped.
type Step = Result<(Doc, Vec<String>), Skip>;

enum Skip {
    /// The file doesn't have what the step starts from.
    Missing(String),
    /// The edit failed.
    Failed(String),
}

impl From<String> for Skip {
    fn from(e: String) -> Self {
        Skip::Failed(e)
    }
}

struct Runner {
    doc: Doc,
    steps: Vec<String>,
    notes: Vec<String>,
}

impl Runner {
    fn step(&mut self, label: &str, f: impl FnOnce(&Doc) -> Step) {
        match f(&self.doc) {
            Ok((d, notes)) => {
                self.doc = d;
                self.notes.extend(notes.into_iter().map(|n| format!("{label}: {n}")));
                self.steps.push(label.to_string());
            }
            Err(Skip::Missing(why) | Skip::Failed(why)) => self.notes.push(tr_format!("{label}: skipped ({why})", label = label, why = why)),
        }
    }

    /// Moves [native] actions from one key to another.
    fn move_words(&mut self, label: &str, from: &str, to: &str, words: &[&str]) {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        self.step(label, |d| {
            let m = Model::build(d);
            if !m.native.iter().any(|n| key_eq(&n.key, from) && n.words.iter().any(|w| words.iter().any(|x| x.eq_ignore_ascii_case(w)))) {
                return Err(Skip::Missing(tr_format!("{from} has no {} line in this file", words.join(" / "), from = from)));
            }
            let (d, notes, _) = move_native_words(d, from, to, &words)?;
            Ok((d, notes))
        });
    }
}

/// Whether a section exists, as a step's precondition.
fn need_section(d: &Doc, name: &str) -> Result<(), Skip> {
    if Model::build(d).section(name).is_some() { Ok(()) } else { Err(Skip::Missing(tr_format!("no [{name}] section", name = name))) }
}

/// What `key` does in `section` (or the first of its parents that binds it).
fn effective_words(d: &Doc, section: &str, key: &str) -> Option<Vec<String>> {
    let m = Model::build(d);
    m.chain_of(section).iter().find_map(|s| m.section(s)?.binds.iter().rev().find(|b| b.key == key).map(|b| b.words.clone()))
}

const FLIGHT: [(&str, &str, &str); 4] = [
    ("Num8", "I", "@PITCH_DOWN"),
    ("Num5", "K", "@PITCH_UP"),
    ("Num4", "J", "@ROLL_LEFT"),
    ("Num6", "L", "@ROLL_RIGHT"),
];

pub fn flight_on_letters(model: &Model, name: &str) -> bool {
    model.section(name).is_some_and(|s| FLIGHT.iter().all(|&(_, key, axis)| {
        s.binds.iter().any(|b| b.key == key && b.words == [axis])
    }))
}

// The stock J releases a grapple on foot. Keep that line intact when adding
// the aircraft override. Any other native use of either key is a conflict.
fn flight_native_free(model: &Model, stock: &Model, num: &str, letter: &str) -> bool {
    let mut native = model.native.iter().filter(|b| b.key == num || b.key == letter);
    let Some(b) = native.next() else { return true };
    native.next().is_none() && b.key == "J" && b.ctx == "foot" && !b.generated
        && b.words == ["MELEE_GRAPPLE_RELEASE"]
        && stock.native.iter().any(|d| d.key == b.key && d.ctx == b.ctx && !d.generated && d.words == b.words)
}

/// One undoable edit in the selected aircraft only. A whole-key swap could move
/// a native control or pull a vehicle's inherited lean into the aircraft.
pub fn switch_flight_keys(doc: &Doc, state: &'static super::model::State) -> super::ops::OpResult {
    use super::model::{alias_target, state_view};
    let name = state.id;
    let stock = Model::build(&Doc::parse(crate::editor::default_ini()));
    let original = Model::build(doc);
    let reserved = original.legacy_keys();
    let restore = flight_on_letters(&original, name);
    let shared = original.sections.iter().any(|s| original.chain_of(&s.name).iter().skip(1).any(|n| n == name));
    let mut d = doc.clone();
    for (num, letter, axis) in FLIGHT {
        let conflict = || tr_format!(
            "Check {num} and {letter}. A key is in use or the flight controls were customized. Nothing changed.",
            num = num, letter = letter
        );
        let (from, to) = if restore { (letter, num) } else { (num, letter) };
        let m = Model::build(&d);
        let section = m.section(name).ok_or_else(conflict)?;
        let mut dest = section.binds.iter().filter(|b| b.key == to);
        let aliased = m.chain_of(name).iter().filter_map(|s| m.section(s)).any(|s| {
            s.binds.iter().any(|b| m.expand_words(&b.words).iter().filter_map(|w| alias_target(w)).any(|k| k == num || k == letter))
        });
        // Only our empty numpad masks may be replaced when moving back.
        if !matches!(name, "plane" | "heli") || shared || aliased || m.parent_binds(name, letter)
            || reserved.iter().any(|k| k == num || k == letter)
            || !flight_native_free(&m, &stock, num, letter)
            || m.options.values().chain(m.mouse.values()).any(|o| key_eq(&o.value, num) || key_eq(&o.value, letter))
            || section.binds.iter().filter(|b| b.key == from).count() != 1
            || dest.next().is_some_and(|b| !restore || !m.parent_binds(name, num) || !b.words.is_empty() || !b.comment.is_empty())
            || dest.next().is_some()
        {
            return Err(conflict());
        }
        let view = state_view(&m, state);
        let c = view.keys.get(from).and_then(|s| s.controls.iter().find(|c| c.section.as_deref() == Some(name))).ok_or_else(conflict)?;
        if c.words != [axis] || m.expand_words(&c.words) != stock.expand_words(&c.words) {
            return Err(conflict());
        }
        // The normal editor move preserves comments and masks inherited Num8/Num5.
        d = super::ops::move_control(&d, name, c, from, to)?.0;
    }
    set_vehicle_hint(&mut d, name, restore);
    Ok((d, Vec::new()))
}

pub(super) fn set_vehicle_hint(d: &mut Doc, name: &str, restore: bool) {
    // Update only the shipped hint in this section, leaving personal notes intact.
    let (numpad, letters) = if name == "car" {
        ("# The claw / articulated arm vehicle counts as a car (kind 0). Num8 / Num5 move its arm up / down",
         "# The claw / articulated arm vehicle counts as a car (kind 0). I / K move its arm up / down")
    } else {
        ("# Pitch and roll are on the numpad only (NumLock on): the arrows keep their D-pad jobs.",
         "# The optional IJKL layout uses I/K for pitch and J/L for roll.")
    };
    let (old, new) = if restore { (letters, numpad) } else { (numpad, letters) };
    for section in d.sections().into_iter().filter(|s| s.name == name) {
        for i in section.start..section.end {
            if d.lines[i].raw == old { d.set_line(i, new.into()); }
        }
    }
}

fn apply_gta(doc: &Doc) -> Applied {
    let mut r = Runner { doc: doc.clone(), steps: Vec::new(), notes: Vec::new() };
    r.step(tr("Pressure meter on Mouse 4"), |d| Ok(set_option(d, "options", "pressure_key", "Mouse4")?));
    r.move_words(tr("Switch character on L Alt"), "Q", "LAlt", &["SWITCH_CHARACTER"]);
    r.move_words(tr("Ping on middle mouse"), "B", "Mouse3", &["PING"]);
    r.step(tr("Look behind stays on C only (middle mouse no longer acts as C)"), |d| {
        let m = Model::build(d);
        let has = m.section("foot").is_some_and(|s| s.binds.iter().any(|b| b.key == "Mouse3" && b.words.join(" ").eq_ignore_ascii_case("key:C")));
        if !has {
            return Err(Skip::Missing(tr("no \"Mouse3 = key:C\" line in [foot]").into()));
        }
        Ok(remove_bind(d, "foot", "Mouse3")?)
    });
    r.step(tr("Motorbike lean on L Shift (forward) / L Ctrl (back)"), |d| {
        need_section(d, "motorbike")?;
        let (Some(fwd), Some(back)) = (effective_words(d, "motorbike", "Num8"), effective_words(d, "motorbike", "Num5")) else {
            return Err(Skip::Missing(tr("no Num8 / Num5 lean lines for the motorbike").into()));
        };
        if fwd.is_empty() || back.is_empty() {
            return Err(Skip::Missing(tr("Num8 / Num5 don't lean on the motorbike").into()));
        }
        let (x, _) = set_bind(d, "motorbike", "LShift", &fwd.join(" "))?;
        let (x, _) = set_bind(&x, "motorbike", "LCtrl", &back.join(" "))?;
        // the numpad lean is replaced, only for the motorbike
        let (x, _) = unbind(&x, "motorbike", "Num8")?;
        let (x, _) = unbind(&x, "motorbike", "Num5")?;
        Ok((x, Vec::new()))
    });
    r.move_words(tr("Aircraft throttle up on L Shift"), "W", "LShift", &["VEH_FLY_THROTTLE_UP", "VEH_PLANE_THROTTLE_UP"]);
    r.move_words(tr("Aircraft throttle down on L Ctrl"), "S", "LCtrl", &["VEH_FLY_THROTTLE_DOWN", "VEH_PLANE_THROTTLE_DOWN"]);
    r.move_words(tr("Aircraft yaw left on Q"), "A", "Q", &["VEH_FLY_YAW_LEFT", "VEH_PLANE_YAW_LEFT"]);
    r.move_words(tr("Aircraft yaw right on E"), "D", "E", &["VEH_FLY_YAW_RIGHT", "VEH_PLANE_YAW_RIGHT"]);
    r.move_words(tr("Vertical flight mode on J"), "E", "J", &["VEH_FLY_VERTICAL_FLIGHT_MODE"]);
    for sec in ["heli", "plane"] {
        r.step(&tr_format!("[{sec}] pitch on W / S", sec = sec), |d| {
            need_section(d, sec)?;
            let (x, _) = set_bind(d, sec, "W", "@PITCH_DOWN")?;
            Ok(set_bind(&x, sec, "S", "@PITCH_UP")?)
        });
        r.step(&tr_format!("[{sec}] roll on A / D", sec = sec), |d| {
            need_section(d, sec)?;
            let (x, _) = set_bind(d, sec, "A", "@ROLL_LEFT")?;
            Ok(set_bind(&x, sec, "D", "@ROLL_RIGHT")?)
        });
        r.step(&tr_format!("[{sec}] numpad pitch and roll removed", sec = sec), |d| {
            let mut x = d.clone();
            for k in ["Num8", "Num5", "Num4", "Num6"] {
                x = unbind(&x, sec, k)?.0;
            }
            Ok((x, Vec::new()))
        });
        r.step(&tr_format!("[{sec}] radio menu on K (Q is yaw there)", sec = sec), |d| {
            need_section(d, sec)?;
            let (x, _) = set_bind(d, sec, "K", "toggle:key:F15 toggle:layer:radio")?;
            Ok(set_bind(&x, sec, "Q", "")?)
        });
    }
    // what the result still flags (the preset doesn't hide it; the person decides)
    for w in warnings(&Model::build(&r.doc)) {
        if w.kind == WarnKind::Conflict {
            r.notes.push(tr_format!("Heads-up: {}", w.text));
        }
    }
    Applied { doc: r.doc, steps: r.steps, notes: r.notes }
}

/// Swap the input names in one pass over the original, including all [native]
/// lines and empty overrides. Group names, targets and comments stay as shipped.
fn apply_azerty(default: &Doc) -> Result<Applied, String> {
    let mut doc = default.clone();
    for s in default.sections() {
        if matches!(s.name.as_str(), "options" | "mouse" | "groups") {
            continue;
        }
        for i in s.start..s.end {
            let Some(b) = default.bind_at(i) else { continue };
            let key = match b.key.as_str() {
                "A" | "a" => "Q",
                "Q" | "q" => "A",
                "W" | "w" => "Z",
                "Z" | "z" => "W",
                _ => continue,
            };
            doc.edit_bind(i, Some(key), None)?;
        }
    }
    Ok(Applied { doc, steps: vec![tr("AZERTY (ZQSD)").into()], notes: Vec::new() })
}

/// Applies preset `id`. The default and AZERTY presets always start from the shipped file.
pub fn apply(id: &str, doc: &Doc, default: &Doc) -> Result<Applied, String> {
    match id {
        "default" => Ok(Applied { doc: default.clone(), steps: vec![tr("Loaded the upstream default").into()], notes: Vec::new() }),
        "azerty" => apply_azerty(default),
        "gta" => Ok(apply_gta(doc)),
        _ => Err(tr_format!("no preset {id}", id = id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::ops::key_function;

    #[test]
    fn flight_axes_move_in_one_aircraft_and_back() {
        use crate::editor::model::state;
        let ini = crate::editor::default_ini().replacen("\n[foot]\n", "\n[foot]\nF11 = JUMP   # mine\n", 1);
        for (name, other) in [("plane", "heli"), ("heli", "plane")] {
            let page = state(name).unwrap();
            let moved = switch_flight_keys(&Doc::parse(&ini), page).unwrap().0;
            let m = Model::build(&moved);
            assert!(flight_on_letters(&m, name));
            assert!(!flight_on_letters(&m, other));
            assert_eq!(crate::editor::swap::native_diff(&ini, &moved.text()), (vec![], vec![]));
            assert_eq!(key_function(&moved, "foot", "J").as_deref(), Some("Melee grapple release"));
            for (num, key, axis) in FLIGHT {
                assert_eq!(effective_words(&moved, name, key).unwrap(), [axis]);
                assert!(effective_words(&moved, name, num).is_none_or(|w| w.is_empty()));
                assert_eq!(effective_words(&moved, other, num).unwrap(), [axis]);
            }
            assert_eq!(switch_flight_keys(&Doc::parse(&moved.text()), page).unwrap().0.text(), ini);
        }
    }

    #[test]
    fn flight_letters_share_only_the_stock_on_foot_release() {
        let ini = crate::editor::default_ini();
        let release = "J = MELEE_GRAPPLE_RELEASE";
        let plane = crate::editor::model::state("plane").unwrap();
        let moved = switch_flight_keys(&Doc::parse(ini), plane).unwrap().0.text();
        for input in [ini, &moved] {
            for replacement in [
                "J = JUMP", "J = ID_13E", "J = MELEE_GRAPPLE_RELEASE VEH_HORN",
                "J = MELEE_GRAPPLE_RELEASE\nj = MELEE_GRAPPLE_RELEASE",
                "# In vehicles\nJ = MELEE_GRAPPLE_RELEASE",
                "I = MELEE_GRAPPLE_RELEASE", "K = VEH_HORN", "L = JUMP", "Num4 = MELEE_GRAPPLE_RELEASE",
            ] {
                let text = input.replacen(release, replacement, 1);
                let d = Doc::parse(&text);
                assert!(switch_flight_keys(&d, plane).is_err(), "{replacement}");
                assert_eq!(d.text(), text);
            }
        }
        let custom = ini.replacen(release, "F7 = MELEE_GRAPPLE_RELEASE", 1);
        let moved = switch_flight_keys(&Doc::parse(&custom), plane).unwrap().0;
        assert_eq!(switch_flight_keys(&moved, plane).unwrap().0.text(), custom);
    }

    #[test]
    fn flight_keys_require_free_destinations_and_the_original_axes() {
        let ini = crate::editor::default_ini();
        let plane = crate::editor::model::state("plane").unwrap();
        for text in [
            ini.replace("[plane : vehicle]", "[plane : vehicle]\nL = VEH_HORN"),
            ini.replace("[vehicle]\n", "[vehicle]\nK = VEH_HORN\n"),
            ini.replace("[plane : vehicle]", "[plane : vehicle]\nJ ="),
            ini.replace("Num7 = VEH_FLY_SELECT_TARGET_LEFT", "I = VEH_FLY_SELECT_TARGET_LEFT"),
            ini.replace("pressure_key = LAlt", "pressure_key = J"),
            ini.replace("[plane : vehicle]", "[plane : vehicle]\nT = tap:key:K"),
            ini.replace("Num8 = @PITCH_DOWN", "T = @PITCH_DOWN"),
            ini.replace("Num6 = @ROLL_RIGHT", "Num6 = @ROLL_RIGHT VEH_HORN"),
            ini.replace("Num4 = @ROLL_LEFT", "Num4 = @ROLL_LEFT\nNum4 = @ROLL_LEFT"),
            ini.replace("@ROLL_RIGHT = ", "@ROLL_RIGHT = VEH_HORN "),
            format!("{ini}\n[other : plane]\n"),
        ] {
            assert_ne!(text, ini);
            let doc = Doc::parse(&text);
            assert!(switch_flight_keys(&doc, plane).is_err());
            assert_eq!(doc.text(), text);
        }
    }

    #[test]
    fn azerty_uses_the_shipped_bindings_across_states_and_restores_them() {
        let default = Doc::parse(crate::editor::default_ini());
        let custom = Doc::parse("[foot]\nF11 = JUMP\n");
        let az = apply("azerty", &custom, &default).unwrap().doc;
        let (before, after) = (Model::build(&default), Model::build(&az));
        assert!(warnings(&after).is_empty());
        for (from, to) in [("A", "Q"), ("Q", "A"), ("W", "Z"), ("Z", "W")] {
            let native = |m: &Model, key: &str| m.native.iter().filter(|b| b.key == key).flat_map(|b| b.words.clone()).collect::<Vec<_>>();
            assert_eq!(native(&before, from), native(&after, to));
            for state in crate::editor::model::STATES {
                let words = |m: &Model, key: &str| state.effective_bind(m, key).map(|b| b.words.clone());
                assert_eq!(words(&before, from), words(&after, to), "{} {to}", state.id);
            }
        }
        assert_eq!(effective_words(&az, "foot", "Z").unwrap(), ["@LS_UP"]);
        assert_eq!(effective_words(&az, "car", "Q").unwrap(), ["@STEER_LEFT"]);
        assert_eq!(effective_words(&az, "menu", "A").unwrap(), ["key:F13"]);
        assert_eq!(apply("azerty", &az, &default).unwrap().doc, az);
        assert_eq!(apply("default", &az, &default).unwrap().doc, default);
        assert_eq!(apply("azerty", &default, &az).unwrap().doc, default);
    }

    #[test]
    fn azerty_changes_only_input_keys_including_empty_overrides() {
        let ini = "[groups]\r\n@A = JUMP\r\n[native]\r\n Q = COVER,SWITCH_CHARACTER # A Q\r\n\
                   [foot]\r\nW = @A,key:F13  # W Z\r\nF15 = key:W\r\n[aim : -]\r\nW =";
        let d = Doc::parse(ini);
        let az = apply("azerty", &d, &d).unwrap().doc;
        assert_eq!(az.text(), ini.replace(" Q =", " A =").replace("\nW =", "\nZ ="));
    }

    #[test]
    fn gta_preset_on_the_default() {
        let d = Doc::parse(crate::editor::default_ini());
        let a = apply("gta", &d, &d).unwrap();
        let skipped: Vec<&String> = a.notes.iter().filter(|n| n.contains("skipped")).collect();
        assert!(skipped.is_empty(), "{skipped:?}");
        assert_eq!(a.steps.len(), 18, "{:?}", a.steps);
        let m = Model::build(&a.doc);
        assert_eq!(m.option("pressure_key"), Some("Mouse4"));
        assert_eq!(key_function(&a.doc, "foot", "Mouse3").as_deref(), Some("Ping"));
        assert_eq!(key_function(&a.doc, "heli", "W").as_deref(), Some("Aircraft pitch down"));
        assert_eq!(key_function(&a.doc, "heli", "J").as_deref(), Some("Fly vertical flight mode"));
        assert_eq!(key_function(&a.doc, "motorbike", "LShift").as_deref(), Some("Lean forward (stick up)"));
        // no syntax problems, and no new pad: lines beyond the file's own lean
        assert!(warnings(&m).iter().all(|w| w.kind != WarnKind::Syntax));
        let pads = |t: &str| t.matches("pad:").count();
        assert_eq!(pads(&a.doc.text()) - pads(crate::editor::default_ini()), 2);
        // the default preset is the default
        assert_eq!(apply("default", &a.doc, &d).unwrap().doc.text(), d.text());
    }
}
