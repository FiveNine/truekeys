//! A source list put on other keys while the game runs (a [native] key changed in mid-game).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::config::Config;
use crate::rebind::spare;

/// `entries` ({source, second source, flags} each) on other keys: the first of `sources` in the
/// first entry and so on, the last of them in the rest. As many entries as before, each with its
/// own flags: the game sized the mapping's state by them.
pub fn rekeyed(entries: &[[u32; 3]], sources: &[u16]) -> Vec<[u32; 3]> {
    let Some(&last) = sources.last() else { return entries.to_vec() };
    entries.iter().enumerate().map(|(i, e)| [u32::from(sources.get(i).copied().unwrap_or(last)), e[1], e[2]]).collect()
}

/// What a [native] section asks of the game's lists, whatever the keys: per action whether it has a
/// second source, and per axis the sign of each half in the list's order.
struct Shape<'a> {
    single: BTreeMap<&'a str, (u16, bool)>,
    axes: BTreeMap<&'a str, Vec<(u16, bool)>>,
}

impl<'a> Shape<'a> {
    /// As the binding code reads `keybind`: an action's first key counts, a spare key after it is
    /// its second source, and a half given twice is there once.
    fn of(keybind: &'a [(alloc::string::String, u16)]) -> Self {
        let mut s = Shape { single: BTreeMap::new(), axes: BTreeMap::new() };
        for (name, key) in keybind {
            let half = name.strip_suffix('-').map(|n| (n, true)).or_else(|| name.strip_suffix('+').map(|n| (n, false)));
            if let Some((axis, negative)) = half {
                let halves = s.axes.entry(axis).or_default();
                if !halves.contains(&(*key, negative)) {
                    halves.push((*key, negative));
                }
                continue;
            }
            let e = s.single.entry(name).or_insert((*key, false));
            e.1 |= e.0 != *key && spare(*key);
        }
        s
    }
    fn fits(&self, other: &Self) -> bool {
        self.single.iter().map(|(n, b)| (n, b.1)).eq(other.single.iter().map(|(n, b)| (n, b.1)))
            && self.axes.len() == other.axes.len()
            && self.axes.iter().zip(&other.axes).all(|(a, b)| a.0 == b.0 && a.1.iter().map(|h| h.1).eq(b.1.iter().map(|h| h.1)))
    }
}

/// Whether the running game can go from `before` to `after` without any of its lists being replaced
/// (that crashed it). `listeners`: the byte that has the game file its listeners again is where
/// this build has it. Only the [native] keys matter: every other section reloads live.
pub fn live(before: &Config, after: &Config, listeners: bool) -> bool {
    // The grate's own source is bound with the others, and only while F24 is free.
    let grate = |c: &Config| crate::grate::available(c, &c.keys());
    if before.rebind_copy != after.rebind_copy || grate(before) != grate(after) {
        return false;
    }
    before.keybind == after.keybind || (listeners && Shape::of(&before.keybind).fits(&Shape::of(&after.keybind)))
}

/// Whether a prompt can show another key after this change (a mouse setting can't do that).
pub fn prompts_change(before: &Config, after: &Config) -> bool {
    let options = |c: &Config| (c.aim_key, c.pressure_key, c.overlay_key);
    before.keybind != after.keybind
        || options(before) != options(after)
        || !before.sections.iter().map(|s| (&s.name, &s.parent, &s.binds)).eq(after.sections.iter().map(|s| (&s.name, &s.parent, &s.binds)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(text: &str) -> Config {
        Config::parse(text).0
    }

    #[test]
    fn only_other_keys_in_the_same_lists_go_live() {
        let base = "[native]\nE = JUMP COVER\nF13 = COVER\nA = VEH_LR-\nD = VEH_LR+\n[foot]\nQ = SPRINT\n";
        let live = |to: &str| super::live(&cfg(base), &cfg(to), true);
        assert!(live(base));
        // Two actions trade keys, the second source and the halves get other keys.
        assert!(live("[native]\nQ = JUMP\nE = COVER\nF14 = COVER\nLeft = VEH_LR-\nRight = VEH_LR+\n[foot]\nQ = SPRINT\n"));
        for (why, to) in [
            ("an action more", "[native]\nE = JUMP COVER RELOAD\nF13 = COVER\nA = VEH_LR-\nD = VEH_LR+\n"),
            ("an action less", "[native]\nE = COVER\nF13 = COVER\nA = VEH_LR-\nD = VEH_LR+\n"),
            ("another action", "[native]\nE = RELOAD COVER\nF13 = COVER\nA = VEH_LR-\nD = VEH_LR+\n"),
            ("no second source", "[native]\nE = JUMP COVER\nA = VEH_LR-\nD = VEH_LR+\n"),
            ("a second source more", "[native]\nE = JUMP COVER\nF13 = COVER JUMP\nA = VEH_LR-\nD = VEH_LR+\n"),
            ("a half less", "[native]\nE = JUMP COVER\nF13 = COVER\nA = VEH_LR-\n"),
            ("the halves the other way round", "[native]\nE = JUMP COVER\nF13 = COVER\nD = VEH_LR+\nA = VEH_LR-\n"),
            ("no axis", "[native]\nE = JUMP COVER\nF13 = COVER\n"),
            ("the grate's key taken", "[native]\nE = JUMP COVER\nF13 = COVER\nA = VEH_LR-\nD = VEH_LR+\n[foot]\nF24 = SPRINT\n"),
        ] {
            assert!(!live(to), "{why}");
        }
    }

    #[test]
    fn without_the_games_listener_byte_no_native_key_moves() {
        let base = cfg("[native]\nE = JUMP\n[foot]\nQ = SPRINT\n");
        assert!(!live(&base, &cfg("[native]\nR = JUMP\n[foot]\nQ = SPRINT\n"), false));
        assert!(live(&base, &cfg("[native]\nE = JUMP\n[foot]\nZ = SPRINT\n[mouse]\nsensitivity = 2\n"), false));
    }

    #[test]
    fn a_mouse_setting_leaves_the_prompts_alone() {
        let base = "[options]\npressure_key = LAlt\n[native]\nE = JUMP\n[foot]\nQ = SPRINT\n";
        let change = |to: &str| prompts_change(&cfg(base), &cfg(to));
        assert!(!change(&base.replace("[foot]", "[mouse]\nsensitivity = 2\n[foot]")));
        for (a, b) in [("E = JUMP", "R = JUMP"), ("Q = SPRINT", "Z = SPRINT"), ("LAlt", "F6")] {
            assert!(change(&base.replace(a, b)), "{b}");
        }
    }

    #[test]
    fn a_rekeyed_list_keeps_its_length_and_flags() {
        let list = [[0x14, 0xF000, 0x100], [0x14, 0xF000, 0x201]];
        assert_eq!(rekeyed(&list, &[0x05]), [[0x05, 0xF000, 0x100], [0x05, 0xF000, 0x201]]);
        // A combo's partner goes to every entry after the first.
        assert_eq!(rekeyed(&[[1, 0xF000, 7]; 3], &[0x05, 0x7F]), [[0x05, 0xF000, 7], [0x7F, 0xF000, 7], [0x7F, 0xF000, 7]]);
        // The halves of an axis keep their sign.
        assert_eq!(rekeyed(&[[0x41, 0xF000, 1], [0x44, 0xF000, 0]], &[0x51, 0x45]), [[0x51, 0xF000, 1], [0x45, 0xF000, 0]]);
        assert_eq!(rekeyed(&list, &[]), list);
    }
}
