//! Photo Studio keeps a gameplay camera while the game reads menu controls.
//! Shops use the secondary tabs too. Only accept the full panel signature.
use crate::config::CameraMode;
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
    negative: bool,
}

impl Studio {
    // The zoom hint or a pause menu opens a short observation window.
    // No continuous tracking during normal play. The HUD can be hidden.
    pub fn watch(&mut self, now: u64, menu: bool, hint: bool) -> bool {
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
    cfg.keybind.iter().find_map(|(name, k)| match name.as_str() {
        "GAME_MENU_TAB_LEFT_SECONDARY" if *k == code => Some(OUT),
        "GAME_MENU_TAB_RIGHT_SECONDARY" if *k == code => Some(IN),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, What, key_code};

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
