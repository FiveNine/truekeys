//! Photo Studio keeps a gameplay camera while the game reads menu controls.
//! Shops use the secondary tabs too. Only accept the full panel signature.
use crate::config::{CameraMode, Config};
use alloc::vec::Vec;
use alloc::collections::BTreeMap;

const LOOK_LR: usize = 6;
const LOOK_UD: usize = 7;
const LOOK_MOVE: [usize; 4] = [LOOK_LR, LOOK_UD, 0x41, 0x42];
const OUT: usize = 0x1b3;
const IN: usize = 0x1b4;
const PANEL: [usize; 7] = [OUT, IN, 0x205, 0x206, 0x208, 0x20b, 0x20c];
const PLAY: [usize; 5] = [0x30, 0x33, 0xa3, 0x18c, 0x209];

#[inline]
pub fn watches_action(id: usize) -> bool {
    matches!(id, LOOK_LR | LOOK_UD | 0x41 | 0x42 | OUT | IN | 0x205 | 0x206 |
        0x208 | 0x20b | 0x20c | 0x30 | 0x33 | 0xa3 | 0x18c | 0x209)
}

#[derive(Default)]
pub struct Studio {
    pub active: bool,
    consecutive: u8,
    watch_until: u64,
    last_frame: Option<(u32, u64)>,
    frozen: bool,
    keys: Vec<u16>,
    negative: bool,
}

impl Studio {
    // Studio can freeze the world with gameplay input still attached.
    // Probe once on that edge, then require the full panel signature.
    pub fn watch_game(&mut self, now: u64, gameplay: bool, frame: u32, hint: bool) -> bool {
        let last = self.last_frame.get_or_insert((frame, now));
        if frame != last.0 {
            *last = (frame, now);
        }
        let frozen = gameplay && now.saturating_sub(last.1) >= 500;
        let just_froze = frozen && !self.frozen;
        self.frozen = frozen;
        self.watch(now, !gameplay, just_froze || hint)
    }

    // The zoom hint or a pause menu opens a short observation window.
    // No continuous tracking during normal play. The HUD can be hidden.
    fn watch(&mut self, now: u64, menu: bool, hint: bool) -> bool {
        if menu || hint || self.active {
            self.watch_until = now.saturating_add(7000);
        }
        !menu && self.watch_until > now
    }

    pub fn step(&mut self, eligible: bool, read: impl Fn(usize, u32) -> bool) -> bool {
        let recent = eligible && PANEL.iter().chain(LOOK_MOVE.iter()).all(|&i| read(i, 2))
            && !PLAY.iter().any(|&i| read(i, 1));
        self.consecutive = if recent { self.consecutive.saturating_add(1) } else { 0 };
        self.active = self.consecutive >= 2;
        self.active
    }

    // A lamp key, zoom or confirmation can also have an on-foot binding.
    // On exit suppress only those same held shortcuts until key-up.
    pub fn filter_keys(&mut self, cfg: &Config, held: &mut Vec<u16>) {
        // A hot edit can move the binding while this key is still down.
        // Ownership ends on release, including across the first exit frame.
        self.keys.retain(|k| held.contains(k));
        if self.active {
            for &k in held.iter() {
                if !self.keys.contains(&k) && (cfg.binds_in("photo", k)
                    || cfg.binds_in("menu", k) || zoom(cfg, k).is_some())
                {
                    self.keys.push(k);
                }
            }
        } else if !self.keys.is_empty() {
            held.retain(|k| !self.keys.contains(k));
        }
    }

    // The light editor reads the look actions, not the ordinary gameplay camera.
    pub fn camera(&self, mode: CameraMode) -> CameraMode {
        match mode {
            CameraMode::Native | CameraMode::Direct if self.active => CameraMode::Look,
            _ => mode,
        }
    }

    // In Studio, a vertical-only input can leave the lamp unchanged. A tiny
    // horizontal component makes the game read both axes. Alternate on each
    // assisted sample (not on the frame clock) so slow edits don't drift.
    pub fn pair_vertical(&mut self, values: &mut BTreeMap<usize, f32>) {
        if self.active && values.get(&LOOK_UD).copied().unwrap_or_default() != 0.0
            && values.get(&LOOK_LR).copied().unwrap_or_default() == 0.0
        {
            values.insert(LOOK_LR, if self.negative { -0.0001 } else { 0.0001 });
            self.negative = !self.negative;
        }
    }
}

// Use the same physical keys the player chose for the secondary tabs.
// A held key should drive the action continuously, not cycle weapons.
pub fn zoom(cfg: &crate::config::Config, code: u16) -> Option<usize> {
    cfg.secondary_tab_right(code).map(|right| if right { IN } else { OUT })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, What, key_code};

    fn movement(cfg: &Config, key: &str) -> Option<(alloc::string::String, f32)> {
        let chain = cfg.with_layer(cfg.chain("menu", false), "photo");
        let actions = cfg.lookup(&chain, key_code(key).unwrap())?;
        // Never forward the rest of a walking group into the editor.
        if actions.len() != 1 { return None; }
        match &actions[0].what {
            What::Action(name, _, value) => Some((name.clone(), *value)),
            _ => None,
        }
    }

    fn profile(s: &str) -> (Config, Vec<alloc::string::String>) {
        let (mut cfg, notes) = Config::parse(s);
        cfg.prepare_studio_pan();
        (cfg, notes)
    }

    #[test]
    fn studio_pan_uses_only_the_walking_axes_and_preserves_the_lamp() {
        let text = include_str!("../../../config/truekeys.ini");
        let (mut cfg, notes) = profile(text);
        assert!(notes.is_empty(), "{notes:?}");
        let before = Config::parse(text).0;
        cfg.prepare_studio_pan();
        for (key, axis, sign) in [("W", "MOVE_UD", -1.0), ("S", "MOVE_UD", 1.0),
                                  ("A", "MOVE_LR", -1.0), ("D", "MOVE_LR", 1.0),
                                  ("I", "LOOK_UD", -0.65), ("J", "LOOK_LR", -0.65)] {
            assert_eq!(movement(&cfg, key), Some((axis.into(), sign)), "{key}");
            for state in ["foot", "car", "menu"] {
                let k = key_code(key).unwrap();
                assert_eq!(cfg.lookup(&cfg.chain(state, false), k), before.lookup(&before.chain(state, false), k));
            }
        }
        assert_eq!(cfg.keybind, before.keybind);
    }

    #[test]
    fn studio_reserves_real_zoom_keys_and_skips_timed_and_neutral_aliases() {
        let (cfg, notes) = profile("[native]\nD = GAME_MENU_TAB_RIGHT_SECONDARY\nZ = GAME_MENU_TAB_RIGHT_SECONDARY\n\
            [foot]\nB = MOVE_UP_ONLY*0\nC = tap:MOVE_UD*-1\nD = MOVE_LR\nE = hold:MOVE_LR\n\
            Z = MOVE_UP_ONLY\nI = MOVE_UD\nS = MOVE_DOWN_ONLY\n[photo : -]\nI = LOOK_UD*-0.5\n");
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(zoom(&cfg, key_code("D").unwrap()), Some(IN));
        assert_eq!(zoom(&cfg, key_code("Z").unwrap()), None);
        for key in ["B", "C", "D", "E"] { assert_eq!(movement(&cfg, key), None); }
        assert_eq!(movement(&cfg, "Z"), Some(("MOVE_UD".into(), -1.0)));
        assert_eq!(movement(&cfg, "S"), Some(("MOVE_UD".into(), 1.0)));
        assert_eq!(movement(&cfg, "I"), Some(("LOOK_UD".into(), -0.5)));
    }

    #[test]
    fn a_held_pan_key_stays_captured_across_a_profile_edit_until_release() {
        let old = profile("[foot]\nW = MOVE_UP_ONLY\n").0;
        let new = profile("[foot]\nW = JUMP\nZ = MOVE_UP_ONLY\n").0;
        let w = key_code("W").unwrap();
        let mut s = Studio::default();
        s.step(true, studio);
        assert!(s.step(true, studio));
        s.filter_keys(&old, &mut alloc::vec![w]);
        s.filter_keys(&new, &mut alloc::vec![w]);
        assert!(!s.step(false, studio));
        let mut held = alloc::vec![w];
        s.filter_keys(&new, &mut held);
        assert!(held.is_empty());
        s.filter_keys(&new, &mut held);
        held.push(w);
        s.filter_keys(&new, &mut held);
        assert_eq!(held, [w]);
    }

    #[test]
    fn studio_pan_respects_explicit_blanks_other_keys_and_zoom_on_remapped_layouts() {
        let ini = "[native]\nD = GAME_MENU_TAB_RIGHT_SECONDARY\n[foot]\nZ = MOVE_UP_ONLY\nQ = MOVE_LEFT_ONLY\nS = MOVE_UD\nD = MOVE_LR\n[photo : -]\nQ =\nX = MOVE_UD\n";
        let (cfg, notes) = profile(ini);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(movement(&cfg, "Z"), Some(("MOVE_UD".into(), -1.0)));
        assert_eq!(movement(&cfg, "Q"), None);
        assert_eq!(movement(&cfg, "X"), Some(("MOVE_UD".into(), 1.0)));
        for key in ["W", "A", "S", "D"] { assert_eq!(movement(&cfg, key), None, "{key}"); }
        let key = key_code("Z").unwrap();
        let mut s = Studio::default();
        let mut held = alloc::vec![key];
        s.step(true, studio);
        assert!(s.step(true, studio));
        s.filter_keys(&cfg, &mut held);
        assert!(!s.step(false, studio));
        s.filter_keys(&cfg, &mut held);
        assert!(held.is_empty(), "no step when returning to gameplay");
        s.filter_keys(&cfg, &mut held);
        held.push(key);
        s.filter_keys(&cfg, &mut held);
        assert_eq!(held, [key]);
    }

    fn studio(i: usize, _: u32) -> bool {
        PANEL.contains(&i) || LOOK_MOVE.contains(&i)
    }

    #[test]
    fn requires_two_samples_even_after_a_pause_or_hint() {
        let mut s = Studio::default();
        assert!(!s.watch(1000, false, false));
        assert!(!s.watch(1001, true, false));
        assert!(s.watch(1002, false, false));
        assert!(!s.step(true, studio));
        assert!(s.step(true, studio));
        assert!(s.watch(60000, false, false));
        assert!(s.step(true, studio));
        assert!(!s.step(false, studio));
        assert!(!s.watch(71000, false, false));
        assert!(s.watch(72000, false, true));
        assert!(!s.step(true, studio));
        assert!(!s.step(true, |_, _| true));
        assert!(!s.step(true, studio));
    }

    #[test]
    fn frozen_world_can_keep_studio_after_gameplay_input_returns() {
        let mut s = Studio::default();
        assert!(!s.watch_game(100, false, 8, false));
        for t in 600..605 {
            let watch = s.watch_game(t, true, 8, false);
            assert_eq!(s.step(watch, studio), t > 600);
        }
        assert!(s.watch_game(10100, true, 8, false));
        assert!(s.step(true, studio));
        assert!(!s.watch_game(10110, false, 8, false));
        assert!(!s.step(false, studio));
    }

    #[test]
    fn frozen_world_without_camera_opens_one_bounded_probe() {
        let mut s = Studio::default();
        assert!(!s.watch_game(100, true, u32::MAX, false));
        assert!(!s.watch_game(400, true, 0, false));
        assert!(!s.watch_game(899, true, 0, false));
        for t in 900..910 {
            let watch = s.watch_game(t, true, 0, false);
            assert!(watch);
            assert!(!s.step(watch, |i, _| PANEL.contains(&i)));
        }
        assert!(!s.watch_game(7900, true, 0, false));
        assert!(!s.watch_game(7901, true, 1, false));
        assert!(s.watch_game(8401, true, 1, false));
    }

    #[test]
    fn exit_keeps_only_unrelated_keys_until_the_same_hold_is_released() {
        let (cfg, notes) = Config::parse("[native]\nX = GAME_MENU_TAB_LEFT_SECONDARY\n[menu : -]\nMouse1 = key:Space\n[photo : -]\nZ = LOOK_UD*-0.65\n");
        assert!(notes.is_empty(), "{notes:?}");
        let keys = ["Z", "X", "Mouse1", "A"].map(|name| key_code(name).unwrap());
        let mut s = Studio::default();
        s.step(true, studio);
        assert!(s.step(true, studio));
        let mut held = keys.to_vec();
        s.filter_keys(&cfg, &mut held);
        assert_eq!(held, keys);
        assert!(!s.step(false, studio));
        for _ in 0..3 {
            let mut held = keys.to_vec();
            s.filter_keys(&cfg, &mut held);
            assert_eq!(held, [keys[3]]);
        }
        s.filter_keys(&cfg, &mut Vec::new());
        s.filter_keys(&cfg, &mut held);
        assert_eq!(held, keys);
    }

    #[test]
    fn not_a_store_map_or_world_read() {
        for &id in PANEL.iter().chain(LOOK_MOVE.iter()).chain(PLAY.iter()) {
            let mut s = Studio::default();
            assert!(watches_action(id));
            for _ in 0..8 {
                assert!(!s.step(true, |i, n| studio(i, n) ^ (i == id)));
            }
        }
    }

    #[test]
    fn camera_and_vertical_assist_are_scoped_and_release_cleanly() {
        let mut s = Studio::default();
        let mut values = BTreeMap::from([(LOOK_UD, -0.6)]);
        s.pair_vertical(&mut values);
        assert!(!values.contains_key(&LOOK_LR));
        assert_eq!(s.camera(CameraMode::Native), CameraMode::Native);
        s.step(true, studio);
        assert!(s.step(true, studio));
        for mode in [CameraMode::Native, CameraMode::Direct, CameraMode::Look] {
            assert_eq!(s.camera(mode), CameraMode::Look);
        }
        assert_eq!(s.camera(CameraMode::Off), CameraMode::Off);
        let mut total = 0.0;
        for _ in 0..20 {
            values.remove(&LOOK_LR);
            s.pair_vertical(&mut values);
            assert_eq!(values[&LOOK_UD], -0.6);
            assert_eq!(values[&LOOK_LR].abs(), 0.0001);
            total += values[&LOOK_LR];
            values.insert(LOOK_LR, -0.3);
            s.pair_vertical(&mut values);
            assert_eq!(values[&LOOK_LR], -0.3);
        }
        assert_eq!(total, 0.0);
        values.clear();
        s.pair_vertical(&mut values);
        assert!(values.is_empty());
        s.step(false, studio);
        assert_eq!(s.camera(CameraMode::Direct), CameraMode::Direct);
    }

    #[test]
    fn remapped_lamp_key_only_shadows_the_world_while_editing() {
        let (cfg, notes) = Config::parse("[foot]\nZ = MOVE_UD\n[photo : -]\nZ = LOOK_UD*-0.65\n");
        assert!(notes.is_empty(), "{notes:?}");
        let foot = cfg.chain("foot", false);
        let photo = cfg.with_layer(foot.clone(), "photo");
        let key = key_code("Z").unwrap();
        let target = |chain: &[usize]| &cfg.lookup(chain, key).unwrap()[0].what;
        assert!(matches!(target(&photo), What::Action(a, _, n) if a == "LOOK_UD" && *n == -0.65));
        assert!(matches!(target(&foot), What::Action(a, _, _) if a == "MOVE_UD"));
    }

    #[test]
    fn zoom_follows_secondary_tab_keys() {
        let (cfg, notes) = Config::parse("[native]\nX = GAME_MENU_TAB_LEFT_SECONDARY\nY = GAME_MENU_TAB_RIGHT_SECONDARY\n");
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(zoom(&cfg, key_code("X").unwrap()), Some(OUT));
        assert_eq!(zoom(&cfg, key_code("Y").unwrap()), Some(IN));
        assert_eq!(zoom(&cfg, key_code("PageDown").unwrap()), None);
    }
}
