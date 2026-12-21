//! Overlay mode (`[options] overlay_key`): for another mod's window drawn over the game. The game
//! still counts as in play then, so the cursor stays pinned to the centre (confine.rs) and clicks
//! and keys act behind the overlay. While the mode is on the cursor is out and free in the window,
//! and the game reads every action as let go. The overlay's own keyboard and mouse reads aren't
//! touched: only what the game reads from its actions is.

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// The mode's switch: a press of the key turns it on, the next one off.
#[derive(Default)]
pub struct Switch {
    down: bool,
    on: bool,
}

impl Switch {
    /// One tick. `key`: whether the key is down, None with no key set (the mode is off then).
    /// Returns the new state when it changed.
    pub fn step(&mut self, key: Option<bool>) -> Option<bool> {
        let was = self.on;
        let down = key.unwrap_or(false);
        if key.is_none() {
            self.on = false;
        } else if down && !self.down {
            self.on = !self.on;
        }
        self.down = down;
        (self.on != was).then_some(self.on)
    }

    /// Makes the state what the hooks see.
    pub fn publish(&self) {
        ON.store(self.on, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_change_per_press() {
        let mut s = Switch::default();
        assert_eq!(s.step(Some(false)), None);
        assert_eq!(s.step(Some(true)), Some(true));
        assert_eq!(s.step(Some(true)), None); // held
        assert_eq!(s.step(Some(false)), None);
        assert_eq!(s.step(Some(true)), Some(false));
    }

    #[test]
    fn taking_the_key_away_turns_it_off() {
        let mut s = Switch::default();
        s.step(Some(true));
        assert_eq!(s.step(None), Some(false));
        assert_eq!(s.step(None), None);
    }
}
