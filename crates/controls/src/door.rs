//! Locked doors ask for MELEE_ATTACK_HOLD_ON. The native punch binding also
//! fires attack/draw and the other punch actions. At a stationary break-in
//! prompt the group can be ignored, while the single action works (#192, #243).
use crate::config::{Config, What};

pub const HOLD: usize = 0x134;
const PUNCH: usize = 0x135;
const STRAFE: usize = 0x133;
const INTERACT: usize = 0x2a5;

pub fn watches(id: usize) -> bool {
    matches!(id, HOLD | PUNCH | STRAFE | INTERACT)
}

/// The physical key, plus the native source it would normally press.
pub type Source = (u16, u16);

/// Follow the existing punch binding, including a remapped [melee] key.
/// Explicit tap/hold macros or a higher-priority binding keep their own timing.
pub fn source(cfg: &Config, chain: &[usize], key: u16) -> Option<Source> {
    let native = cfg.keybind.iter().find(|(name, _)| name == "MELEE_ATTACK_HOLD_ON")?.1;
    match cfg.lookup(chain, key) {
        Some([t]) if !t.tap && !t.hold && !t.short && !t.toggle && t.what == What::Key(native) => Some((key, native)),
        None if native == key => Some((key, native)),
        _ => None,
    }
}

#[derive(Default)]
pub struct Door {
    /// Cache the hint while BOTH controls remain in use. The game can draw
    /// the same cached keycap indefinitely without resolving the token again.
    watching: bool,
    ready: bool,
    warmup: u8,
    owned: Option<Source>,
    until: u64,
}

impl Door {
    /// The HUD can resolve the token before the reader is running. Only
    /// track reads near this prompt, and never rely on diagnostic logging.
    pub fn observe(&mut self, eligible: bool, hint: Option<bool>, read: impl Fn(usize, u32) -> bool) -> bool {
        if !eligible {
            *self = Self::default();
            return false;
        }
        if let Some(shown) = hint {
            self.watching = shown;
            self.warmup = if shown { 12 } else { 0 };
        }
        let pair = self.watching && read(HOLD, 4) && read(INTERACT, 4);
        if pair {
            self.warmup = 0;
        } else if self.warmup > 0 {
            self.warmup -= 1;
        } else {
            self.watching = false;
        }
        self.ready = pair && !read(PUNCH, 3) && !read(STRAFE, 3);
        self.watching
    }

    pub fn ready(&self) -> bool {
        self.ready && self.owned.is_none()
    }

    /// Only a fresh press can start a kick. Swallow its normal mouse/relay
    /// events until key-up so holding through the animation cannot punch.
    /// Return whether to send the isolated action for this frame.
    pub fn route(&mut self, now: u64, press: Option<Source>, held: &[u16], events: &mut alloc::vec::Vec<u16>) -> bool {
        if self.ready() {
            if let Some(src) = press {
                self.owned = Some(src);
                self.until = now.saturating_add(170);
            }
        }
        if let Some((key, native)) = self.owned {
            if held.contains(&key) {
                events.retain(|&code| code != key && code != native);
            } else {
                self.owned = None;
            }
        }
        now < self.until
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    fn door(id: usize, _: u32) -> bool {
        matches!(id, HOLD | INTERACT)
    }

    #[test]
    fn needs_the_prompt_and_both_reads_outside_combat() {
        let mut d = Door::default();
        assert!(!d.observe(true, None, door));
        assert!(d.observe(true, Some(true), |_, _| false));
        assert!(!d.ready());
        for id in [HOLD, INTERACT] {
            assert!(d.observe(true, None, |i, _| i == id));
            assert!(!d.ready());
        }
        for id in [PUNCH, STRAFE] {
            assert!(d.observe(true, None, |i, f| door(i, f) || i == id));
            assert!(!d.ready());
        }
        assert!(d.observe(true, None, door) && d.ready());
        assert!(!d.observe(true, None, |_, _| false));
        assert!(!d.observe(true, None, door));
        assert!(!d.ready());
        assert!(watches(HOLD) && watches(INTERACT) && !watches(0));
    }

    #[test]
    fn a_short_click_works_and_a_long_one_does_not_punch_after_entry() {
        let mut d = Door::default();
        let mut events = vec![5, 17, 44];
        d.observe(true, Some(true), door);
        assert!(!d.route(99, None, &[5], &mut events)); // held before the prompt
        assert!(d.route(100, Some((5, 17)), &[5], &mut events));
        assert_eq!(events, [44]);
        assert!(!d.observe(true, Some(false), door)); // E replaces the kick
        events.push(5);
        assert!(!d.route(270, None, &[5], &mut events));
        assert_eq!(events, [44]);
        assert!(!d.route(300, None, &[], &mut events));
        events.push(5);
        assert!(!d.route(320, Some((5, 17)), &[5], &mut events));
        assert_eq!(events, [44, 5]);
        d.observe(true, Some(true), door);
        assert!(d.route(400, Some((5, 17)), &[5], &mut events));
        assert!(d.route(420, None, &[], &mut events));
        d.observe(false, None, door); // menu, focus loss, driver, real pad, etc.
        assert!(!d.route(430, None, &[], &mut events));
    }

    #[test]
    fn follows_remapped_punch_keys_and_respects_other_layers() {
        let (cfg, notes) = Config::parse("[native]\nF17 = MELEE_ATTACK_HOLD_ON\n[foot]\nT = key:F17\n[melee : -]\nMouse4 = key:F17\n[other : -]\nMouse4 = key:Enter\nT = tap:key:F17\n");
        assert!(notes.is_empty(), "{notes:?}");
        let chain = cfg.with_layer(cfg.chain("foot", false), "melee");
        let mouse = crate::config::key_code("Mouse4").unwrap();
        let other = crate::config::key_code("T").unwrap();
        let relay = crate::config::key_code("F17").unwrap();
        assert_eq!(source(&cfg, &chain, mouse), Some((mouse, relay)));
        assert_eq!(source(&cfg, &chain, other), Some((other, relay)));
        let layer = cfg.with_layer(chain, "other");
        assert_eq!(source(&cfg, &layer, mouse), None);
        assert_eq!(source(&cfg, &layer, other), None);
    }
}
