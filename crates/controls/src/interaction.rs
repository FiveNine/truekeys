//! The bin's native disposal prompt (ID_2B1) shares its default mouse button
//! with [melee]. The extra key from that layer can turn disposal into a kick.

use crate::config::{Config, Target, What};
use alloc::vec::Vec;

// HUD and input updates can be a few frames apart. A visible widget renews this.
const FRESH_MS: u64 = 120;

#[derive(Default)]
pub(crate) struct BinPrompt {
    key: Option<u16>,
    without_melee: Vec<Target>,
    active: bool,
}

impl BinPrompt {
    // Reloading other bindings must not turn a held disposal click into a kick.
    pub fn reload(&mut self, cfg: &Config) {
        let mut next = Self::from_config(cfg);
        next.active = self.active && self.key == next.key;
        *self = next;
    }

    /// Resolve both keys on config load so a remapped button or melee alias follows the ini.
    fn from_config(cfg: &Config) -> Self {
        let Some(&(_, key)) = cfg.keybind.iter().find(|(a, _)| a == "ID_2B1") else {
            return Self::default();
        };
        let Some(targets) = cfg.lookup(&cfg.with_layer(Vec::new(), "melee"), key) else {
            return Self::default();
        };
        let melee = |t: &Target| matches!(t.what, What::Key(alias)
            if cfg.keybind.iter().any(|(a, k)| a == "MELEE_ATTACK" && *k == alias));
        Self {
            key: Some(key),
            without_melee: targets.iter().filter(|t| !melee(t)).cloned().collect(),
            active: false,
        }
    }

    /// Decide on the down edge only. The prompt may vanish as soon as the game
    /// accepts the click, and a prompt appearing mid-punch must not interrupt it.
    pub fn update(&mut self, held: &[u16], was_down: impl FnOnce(u16) -> bool, now: u64, hint: u64) {
        let Some(key) = self.key else { return };
        if !held.contains(&key) {
            self.active = false;
        } else if !was_down(key) {
            self.active = hint != 0 && now.saturating_sub(hint) <= FRESH_MS;
        }
    }

    /// Leave native input alone. Only [melee] supplies the extra key, and a
    /// higher-priority layer can still own the same button.
    pub fn lookup<'a>(&'a self, cfg: &'a Config, chain: &[usize], code: u16) -> Option<&'a [Target]> {
        let (source, targets) = cfg.lookup_with_source(chain, code)?;
        if self.active && self.key == Some(code) && source == "melee" {
            return Some(&self.without_melee);
        }
        Some(targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::key_code;

    fn stock() -> Config {
        let (cfg, notes) = Config::parse(include_str!("../../../config/truekeys.ini"));
        assert!(notes.is_empty(), "{notes:?}");
        cfg
    }

    fn alias(targets: &[Target], name: &str) -> bool {
        targets.iter().any(|t| matches!(t.what, What::Key(c) if c == key_code(name).unwrap()))
    }

    #[test]
    fn disposal_keeps_the_native_click_until_release() {
        let cfg = stock();
        let chain = cfg.with_layer(cfg.chain("foot", false), "melee");
        let click = key_code("Mouse1").unwrap();
        let mut prompt = BinPrompt::from_config(&cfg);
        prompt.update(&[click], |_| false, 1017, 1000);
        assert!(prompt.lookup(&cfg, &chain, click).unwrap().is_empty());
        assert!(cfg.keybind.iter().any(|(a, k)| a == "ID_2B1" && *k == click));
        assert!(alias(prompt.lookup(&cfg, &chain, key_code("R").unwrap()).unwrap(), "F23"));
        prompt.update(&[click], |_| true, 1500, 0);
        assert!(prompt.lookup(&cfg, &chain, click).unwrap().is_empty());
        prompt.update(&[], |_| true, 1510, 0);
        prompt.update(&[click], |_| false, 1520, 0);
        assert!(alias(prompt.lookup(&cfg, &chain, click).unwrap(), "F23"));
    }

    #[test]
    fn reloading_during_disposal_keeps_the_guard_and_refreshes_other_targets() {
        let cfg = stock();
        let click = key_code("Mouse1").unwrap();
        let mut prompt = BinPrompt::from_config(&cfg);
        prompt.update(&[click], |_| false, 200, 190);
        let (updated, notes) = Config::parse("[native]\nF23 = MELEE_ATTACK\nMouse1 = ID_2B1\n\
            [melee : -]\nMouse1 = key:F23 key:K\n");
        assert!(notes.is_empty(), "{notes:?}");
        prompt.reload(&updated);
        prompt.update(&[click], |_| true, 600, 0);
        let chain = updated.with_layer(Vec::new(), "melee");
        let kept = prompt.lookup(&updated, &chain, click).unwrap();
        assert_eq!(kept.len(), 1);
        assert!(alias(kept, "K"));
    }

    #[test]
    fn stale_hints_and_hints_arriving_during_a_punch_leave_it_alone() {
        let cfg = stock();
        let chain = cfg.with_layer(cfg.chain("foot", false), "melee");
        let click = key_code("Mouse1").unwrap();
        let mut prompt = BinPrompt::from_config(&cfg);
        prompt.update(&[click], |_| false, 1000 + FRESH_MS + 1, 1000);
        assert!(alias(prompt.lookup(&cfg, &chain, click).unwrap(), "F23"));
        prompt.update(&[click], |_| true, 1200, 1190);
        assert!(alias(prompt.lookup(&cfg, &chain, click).unwrap(), "F23"));
    }

    #[test]
    fn remapped_keys_other_targets_and_higher_layers_are_preserved() {
        let (cfg, notes) = Config::parse("[native]\nF18 = MELEE_ATTACK\nMouse4 = ID_2B1\nMouse1 = ATTACK\n\
            [foot]\nK = key:F18\n[melee : -]\nMouse4 = key:F18 key:K\nMouse1 = key:F18\n[other : -]\nMouse4 = key:F18\n");
        assert!(notes.is_empty(), "{notes:?}");
        let click = key_code("Mouse1").unwrap();
        let side = key_code("Mouse4").unwrap();
        let chain = cfg.with_layer(cfg.chain("foot", false), "melee");
        let mut prompt = BinPrompt::from_config(&cfg);
        prompt.update(&[click, side], |_| false, 220, 200);
        let kept = prompt.lookup(&cfg, &chain, side).unwrap();
        assert_eq!(kept.len(), 1);
        assert!(alias(kept, "K"));
        assert!(alias(prompt.lookup(&cfg, &chain, click).unwrap(), "F18"));
        let higher = cfg.with_layer(chain, "other");
        assert!(alias(prompt.lookup(&cfg, &higher, side).unwrap(), "F18"));
    }
}
