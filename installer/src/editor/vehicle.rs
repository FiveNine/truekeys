//! A single edit across the vehicle family. Only rename lines the player already has.
//! In particular, moving the shared lean must also move anything that overrides it.

use super::{default_ini, doc::Doc};
use super::keys::{canon_key, key_label};
use super::model::{action_of, alias_target, state, Model};
use super::ops::OpResult;
use super::presets::{apply, flight_on_letters, set_vehicle_hint, switch_flight_keys};
use crate::i18n::tr;

pub fn compact(model: &Model) -> bool {
    model.section("vehicle").is_some_and(|s| s.binds.iter().any(|b| b.key == "I"))
        && model.native.iter().any(|n| n.key == "LBracket" && n.words == ["VEH_FLY_SELECT_TARGET_LEFT"])
}

fn conflict(section: &str, key: &str) -> String {
    tr_format!("Check {key} in [{section}]. A vehicle key is in use or customized. Nothing changed.", key = key_label(key), section = section)
}

// Target selection is native and shared. The letters only change in vehicles;
// keep, for instance, the photo studio's IJKL and any custom on-foot keys.
fn involved(section: &str, key: &str) -> bool {
    match key {
        "Num4" | "Num5" | "Num6" | "Num7" | "Num8" | "Num9" | "LBracket" | "RBracket" => true,
        "I" | "J" | "K" | "L" => matches!(section, "native" | "common" | "vehicle" | "car" | "motorbike"
            | "bicycle" | "boat" | "passenger" | "plane" | "heli" | "radio" | "radio_tabs" | "radio_episodes" | "talk"),
        _ => false,
    }
}

// Restoring one key can change every vehicle or expose the shared
// lean behind a local pitch, arm or motorbike binding. Only check the
// full layout on a reset, never while drawing the vehicle buttons.
pub(super) fn check_reset(doc: &Doc, m: &Model, stock: &Model, page: &str, key: &str) -> Result<(), String> {
    if !matches!(page, "car" | "motorbike" | "bicycle" | "boat" | "passenger" | "plane" | "heli") || !involved(page, key) {
        return Ok(());
    }
    let (Some(now), Some(before)) = (m.section("vehicle"), stock.section("vehicle")) else { return Ok(()) };
    let lean = |k: &str| matches!(k, "Num8" | "Num5" | "I" | "K");
    let paired = [("Num8", "I"), ("Num5", "K")].iter().all(|&(num, letter)| {
        before.binds.iter().any(|d| d.key == num && !d.words.is_empty()
            && now.binds.iter().any(|b| b.key == letter && b.words == d.words))
    });
    if !paired || now.binds.iter().filter(|b| lean(&b.key)).count() != 2 {
        return Ok(());
    }
    if compact(m) && switch(doc).is_ok() {
        return Err(tr("This key is shared across vehicles. Use Restore vehicle keys to reset the group together.").into());
    }
    // A later edit may have hidden the button or made the layout ambiguous.
    if lean(key) { return Err(conflict("vehicle", key)); }
    Ok(())
}

fn rows(m: &Model) -> Vec<(&str, &str, &[String], usize)> {
    let native = m.native.iter().map(|b| ("native", b.key.as_str(), b.words.as_slice(), b.idx));
    let sections = m.sections.iter().flat_map(|s| s.binds.iter().map(|b| (s.name.as_str(), b.key.as_str(), b.words.as_slice(), b.idx)));
    native.chain(sections).filter(|(s, k, words, _)| {
        involved(s, k) || words.iter().any(|w| matches!(action_of(w).as_deref(),
            Some("VEH_FLY_SELECT_TARGET_LEFT" | "VEH_FLY_SELECT_TARGET_RIGHT")))
    }).collect()
}

pub fn switch(doc: &Doc) -> OpResult {
    let m = Model::build(doc);
    if let Some(k) = m.legacy_keys().into_iter().find(|k| involved("native", k)) {
        return Err(conflict("options", &k));
    }
    let restore = compact(&m);
    let gta = m.native.iter().any(|n| n.key == "J" && n.words == ["VEH_FLY_VERTICAL_FLIGHT_MODE"]);
    let mut reference = Doc::parse(default_ini());
    if gta {
        reference = apply("gta", &reference, &reference)?.doc;
    }
    // A previous "Use IJKL" edit masks the two inherited lean keys. Keep those
    // masks and the page's own choice, including when switching back after a save.
    let mut keep = Vec::new();
    for name in ["plane", "heli"] {
        if !gta && flight_on_letters(&m, name) && m.section(name).is_some_and(|s| s.binds.iter().any(|b| b.key == "Num8" && b.words.is_empty())) {
            reference = switch_flight_keys(&reference, state(name).unwrap())?.0;
            keep.push(name);
        }
    }
    let base = Model::build(&reference);
    for name in ["vehicle", "car", "motorbike", "bicycle", "boat", "passenger", "plane", "heli"] {
        if m.section(name).is_none() || m.chain_of(name) != base.chain_of(name) {
            return Err(conflict(name, "Num8"));
        }
    }
    for s in &m.sections {
        if m.chain_of(&s.name).iter().any(|p| p == "vehicle") && m.chain_of(&s.name) != base.chain_of(&s.name) {
            return Err(conflict(&s.name, "Num8"));
        }
        for b in &s.binds {
            if let Some(k) = m.expand_words(&b.words).iter().filter_map(|w| alias_target(w)).find(|k| involved(&s.name, k)) {
                return Err(conflict(&s.name, &k));
            }
        }
    }
    for (section, options) in [("options", &m.options), ("mouse", &m.mouse)] {
        for key in options.values().filter_map(|o| canon_key(&o.value)) {
            if involved("native", &key) {
                return Err(conflict(section, &key));
            }
        }
    }

    // Match the affected lines only. A missing source, duplicate, empty override,
    // occupied destination or edited axis cancels the whole edit, in either direction.
    let mut actual = rows(&m);
    let mut out = doc.clone();
    for (name, num, words, _) in rows(&base) {
        let letter = match num {
            "Num7" => "LBracket",
            "Num9" => "RBracket",
            _ if keep.contains(&name) => num,
            // GTA's K already opens the aircraft radio, masking the shared K.
            "Num5" if gta && matches!(name, "plane" | "heli") => num,
            "Num8" => "I",
            "Num5" => "K",
            "Num4" => "J",
            "Num6" => "L",
            _ => num,
        };
        let (from, to) = if restore { (letter, num) } else { (num, letter) };
        // Older defaults have no grapple release. A player may also have moved
        // it off J. Any different or additional use of J still fails below.
        if name == "native" && words == ["MELEE_GRAPPLE_RELEASE"] {
            let Some(j) = m.native.iter().find(|n| n.key == "J" && n.words == words) else { continue };
            if j.ctx != "foot" || j.generated {
                return Err(conflict(name, from));
            }
        }
        let Some(i) = actual.iter().position(|&(s, k, w, _)| s == name && k == from && w == words) else {
            return Err(conflict(name, from));
        };
        let (_, _, _, idx) = actual.swap_remove(i);
        if m.expand_words(words) != base.expand_words(words) {
            return Err(conflict(name, from));
        }
        if from != to {
            out.edit_bind(idx, Some(to), None)?;
        }
    }
    // The README's hand-edited IJKL layout also masks Num4 and Num6.
    // Leave these extra empty lines on a previously converted page alone.
    actual.retain(|(s, k, words, _)| !(keep.contains(s) && matches!(*k, "Num4" | "Num6") && words.is_empty()));
    if let Some((s, k, _, _)) = actual.first() {
        return Err(conflict(s, k));
    }
    super::swap::check_legacy(doc, &out, None)?;
    set_vehicle_hint(&mut out, "car", restore);
    for name in ["plane", "heli"] {
        if !gta && !keep.contains(&name) {
            set_vehicle_hint(&mut out, name, restore);
        }
    }
    Ok((out, vec![tr("Check the vehicle keys before saving. Changes to target selection take effect on the next game start.").into()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(d: &Doc) -> Doc {
        let saved = switch(d).unwrap().0.text();
        let next = Doc::parse(&saved);
        let m = Model::build(&next);
        assert!(compact(&m));
        assert!(rows(&m).iter().all(|(_, k, w, _)| !k.starts_with("Num") || w.is_empty()));
        assert_eq!(saved.matches("pad:").count(), d.text().matches("pad:").count());
        assert_eq!(switch(&next).unwrap().0.text(), d.text());
        next
    }

    #[test]
    fn a_repeated_pitch_group_follows_the_first_definition() {
        let stock = default_ini();
        for first in [true, false] {
            let extra = "[groups]\n@pitch_down = VEH_HORN\n";
            let src = if first { format!("{extra}{stock}") } else { format!("{stock}\n{extra}") };
            let doc = Doc::parse(&src);
            let pitch = Model::build(&doc).expand_words(&["@PITCH_DOWN".into()]);
            assert_eq!(pitch == ["VEH_HORN"], first);
            assert_eq!(switch_flight_keys(&doc, state("plane").unwrap()).is_err(), first);
            assert_eq!(switch(&doc).is_err(), first);
            assert_eq!(doc.text(), src);
        }
    }

    #[test]
    fn legacy_keybind_must_not_shadow_or_duplicate_vehicle_sources() {
        let stock = Doc::parse(default_ini());
        let aircraft = state("plane").unwrap();
        for input in [stock.clone(), switch(&stock).unwrap().0] {
            let text = input.text();
            for custom in [
                format!("[options]\nkeybind = VEH_HORN:I\n{text}"),
                format!("[options]\nkeybind = INPUT_VEH_FLY_SELECT_TARGET_LEFT:F11\n{text}"),
                format!("[options]\nkeybind = ID_0EC:F11\n{text}"),
                format!("{text}\n[options]\nkeybind = VEH_FLY_SELECT_TARGET_LEFT:Num7\n"),
                text.replacen("VEH_FLY_SELECT_TARGET_LEFT\n", "VEH_FLY_SELECT_TARGET_LEFT\n[options]\nkeybind = JUMP:F11\n[native]\n", 1),
            ] {
                assert!(crate::config::Config::parse(&custom).1.is_empty());
                let d = Doc::parse(&custom);
                assert!(switch(&d).is_err());
                assert_eq!(d.text(), custom);
            }
        }
        for d in [stock.clone(), switch_flight_keys(&stock, aircraft).unwrap().0] {
            let text = d.text();
            let conflict = format!("[options]\nkeybind = VEH_HORN:J\n{text}");
            assert!(switch_flight_keys(&Doc::parse(&conflict), aircraft).is_err());
            let free = format!("[options]\nkeybind = VEH_HORN:J\nkeybind = JUMP:F11\n{text}");
            let d = Doc::parse(&free);
            changed(&d);
            let next = switch_flight_keys(&d, aircraft).unwrap().0;
            assert_eq!(switch_flight_keys(&next, aircraft).unwrap().0.text(), free);
        }
    }

    #[test]
    fn shared_vehicle_keys_round_trip_on_both_presets() {
        let stock = Doc::parse(default_ini());
        let gta = apply("gta", &stock, &stock).unwrap().doc;
        for (input, fps) in [(&stock, false), (&gta, true)] {
            let out = changed(input);
            let m = Model::build(&out);
            let actions = |page, key| state(page).unwrap().effective_bind(&m, key).unwrap().words.join(" ");
            for (k, num) in [("I", "Num8"), ("K", "Num5")] {
                let before = Model::build(input);
                for page in ["car", "boat", "passenger", "bicycle"] {
                    let original = &state(page).unwrap().effective_bind(&before, num).unwrap().words;
                    assert_eq!(actions(page, k), original.join(" "));
                }
            }
            for page in ["heli", "plane"] {
                assert_eq!(actions(page, if fps { "W" } else { "I" }), "@PITCH_DOWN");
                assert_eq!(actions(page, if fps { "D" } else { "L" }), "@ROLL_RIGHT");
                if fps {
                    assert_eq!(actions(page, "I"), "");
                    assert_eq!(actions(page, "K"), "toggle:key:F15 toggle:layer:radio");
                }
            }
            if fps {
                assert_eq!(actions("motorbike", "I"), "");
                assert_eq!(actions("motorbike", "K"), "");
                assert_eq!(actions("motorbike", "LShift"), actions("bicycle", "I"));
            }
            for (k, act) in [("LBracket", "VEH_FLY_SELECT_TARGET_LEFT"), ("RBracket", "VEH_FLY_SELECT_TARGET_RIGHT")] {
                assert!(m.native.iter().any(|b| b.key == k && b.words == [act]));
            }
        }
    }

    #[test]
    fn existing_aircraft_and_other_edits_survive() {
        let ini = default_ini().replacen("\n[foot]\n", "\n[foot]\nI = JUMP # mine\n", 1).replace('\n', "\r\n");
        changed(&Doc::parse(&ini.replace("J = MELEE_GRAPPLE_RELEASE", "F7 = MELEE_GRAPPLE_RELEASE")));
        let mut before = Doc::parse(&ini);
        for page in ["heli", "plane"] {
            before = switch_flight_keys(&before, state(page).unwrap()).unwrap().0;
            assert!(changed(&before).text().contains("I = JUMP # mine\r\n"));
            let manual = before.text().replace("J = @ROLL_LEFT", "Num4 =\r\nJ = @ROLL_LEFT")
                .replace("L = @ROLL_RIGHT", "Num6 =\r\nL = @ROLL_RIGHT");
            changed(&Doc::parse(&manual));
        }
    }

    #[test]
    fn compact_vehicle_resets_must_keep_the_shared_keys_together() {
        use crate::editor::ops::{key_changed, reset_key, swap_keys};
        let stock = Doc::parse(default_ini());
        for original in [stock.clone(), apply("gta", &stock, &stock).unwrap().doc] {
            let compact = switch(&original).unwrap().0.text();
            let saved = Doc::parse(&compact);
            for (page, key) in [("bicycle", "Num8"), ("boat", "K"), ("plane", "I"), ("car", "Num5"),
                ("motorbike", "I"), ("heli", "LBracket")] {
                assert!(key_changed(&saved, &stock, page, key));
                assert!(reset_key(&saved, &stock, page, key).is_err(), "{page} {key}");
            }
            assert_eq!(saved.text(), compact);
            let moved = swap_keys(&saved, "car", "A", "F11").unwrap().0;
            let reset = reset_key(&moved, &stock, "car", "A").unwrap().0;
            assert_eq!(switch(&reset).unwrap().0.text(), original.text());
        }
        let plane = switch_flight_keys(&stock, state("plane").unwrap()).unwrap().0;
        let reset = reset_key(&plane, &stock, "plane", "Num8").unwrap().0;
        assert!(!key_changed(&reset, &stock, "plane", "Num8"));
        assert!(!key_changed(&reset, &stock, "plane", "I"));
    }

    #[test]
    fn vehicle_reset_only_recommends_a_working_restore() {
        use crate::editor::ops::{key_changed, reset_key, set_bind, swap_keys};
        let stock = Doc::parse(default_ini());
        let mut manual = stock.clone();
        let m = Model::build(&stock);
        let lean = m.section("vehicle").unwrap().binds.iter().find(|b| b.key == "Num8").unwrap();
        manual.edit_bind(lean.idx, Some("J"), None).unwrap();
        let custom = set_bind(&manual, "plane", "LBracket", "VEH_FLY_ATTACK_CAMERA").unwrap().0;
        assert!(key_changed(&custom, &stock, "plane", "LBracket"));
        assert_eq!(reset_key(&custom, &stock, "plane", "LBracket").unwrap().0.text(), manual.text());

        let saved = switch(&stock).unwrap().0;
        let reset = |d: &Doc| reset_key(d, &stock, "bicycle", "Num8").unwrap_err();
        assert!(reset(&saved).contains(tr("Restore vehicle keys")));
        for key in ["LBracket", "RBracket"] {
            let edited = swap_keys(&saved, "plane", key, "F11").unwrap().0;
            assert_eq!(compact(&Model::build(&edited)), key == "RBracket");
            assert!(switch(&edited).is_err());
            assert!(!reset(&edited).contains(tr("Restore vehicle keys")));
        }
    }

    #[test]
    fn conflicting_keys_cancel_the_whole_edit_in_either_direction() {
        let ini = default_ini();
        let after = changed(&Doc::parse(ini)).text();
        for text in [ini, &after] {
            for (from, to) in [
                ("\n[native]", "\n[native]\nJ = JUMP"),
                ("J = MELEE_GRAPPLE_RELEASE", "# In vehicles\nJ = MELEE_GRAPPLE_RELEASE"),
                ("\n[native]", "\n[native]\nF11 = INPUT_VEH_FLY_SELECT_TARGET_RIGHT"),
                ("\n[vehicle]", "\n[child : vehicle]\n\n[vehicle]"),
                ("\n[common]", "\n[common]\nF11 = hold:key:Num9"),
                ("\n[radio : -]", "\n[radio : -]\nK = VEH_HORN"),
                ("\n[car : vehicle]", "\n[car : vehicle]\nI ="),
                ("\n[boat : vehicle]", "\n[boat : vehicle]\nLBracket = JUMP"),
                ("\n[bicycle : vehicle]", "\n[bicycle : car]"),
                ("\npressure_key = LAlt", "\npressure_key = Num5"),
                ("\n@ROLL_RIGHT =", "\n@ROLL_RIGHT = JUMP"),
                ("VEH_FLY_SELECT_TARGET_LEFT", "VEH_HORN"),
            ] {
                let custom = text.replacen(from, to, 1);
                assert_ne!(custom, text);
                let d = Doc::parse(&custom);
                assert!(switch(&d).is_err(), "{to}");
                assert_eq!(d.text(), custom);
            }
        }
    }
}
