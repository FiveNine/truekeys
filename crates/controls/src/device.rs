//! Which device the player is using (`host_pad = auto`): the keyboard and mouse, or a controller.
//!
//! The native keys take the place of each action's controller button, and the host's pad input is
//! dropped, so a controller does nothing while the keys have the game. The step tells this which
//! device gave input; while the controller is the one in use, the mod's binding lists hold their
//! controller sources again and the host's pad goes through. Any key, mouse button or wheel notch
//! brings the keys back at once.
//!
//! A host may turn keys and the mouse into pad input of its own (a stand-in pad for its start-up
//! screens, a keyboard mode). That is never the controller: pad input only counts once the
//! keyboard and mouse have been quiet for [`QUIET_MS`], longer than such a pad lags behind its key.

/// Pad input counts as a controller's once the keyboard and mouse were quiet this long.
pub const QUIET_MS: u64 = 400;
/// With the controller in use the mouse must move this many counts within [`WAKE_MS`] to take the
/// game back (a bumped desk doesn't).
pub const WAKE_COUNTS: u32 = 40;
pub const WAKE_MS: u64 = 300;

#[derive(Default)]
pub struct Device {
    /// The controller is the device in use.
    pub pad: bool,
    /// When the keyboard or mouse last gave input.
    kbm_at: u64,
    /// Mouse counts since `wake_from`, while the controller is in use.
    wake: u32,
    wake_from: u64,
}

/// Keep an id for queued key events only while the mapper has the keyboard.
/// An attach request alone doesn't mean a slot was assigned. Tell the caller
/// to refresh routing only for a confirmed new or renewed attachment.
/// Forget the old device's queued presses if its id goes away or changes.
/// A successful retry with the same id keeps the current hold intact.
pub fn attach_keyboard(
    current: &mut u8,
    dev: u8,
    present: impl Fn() -> bool,
    attach: impl FnOnce(),
    forget: impl FnOnce(),
) -> bool {
    let registered = dev < 32;
    let already = registered && present();
    if registered && !already {
        attach();
    }
    let attached = registered && (already || present());
    let previous = *current;
    *current = if attached { dev } else { u8::MAX };
    if previous < 32 && previous != *current {
        forget();
    }
    attached && (!already || previous != dev)
}

impl Device {
    /// Ignore stale keyboard and mouse input while unfocused. Movement on opposite sides
    /// of a focus change never adds up to a wake, even if no input frame ran in between.
    pub fn sample(&mut self, now: u64, focused: bool, keys: bool, (mouse, interrupted): (u32, bool), pad: bool) -> bool {
        if interrupted || !focused {
            self.wake = 0;
            self.wake_from = now;
        }
        focused && self.step(now, keys, mouse, pad)
    }

    /// One step: `keys` a key or mouse button is down (or a wheel notch came), `mouse` the counts
    /// the mouse moved, `pad` the host wrote pad input. Returns whether the device changed.
    fn step(&mut self, now: u64, keys: bool, mouse: u32, pad: bool) -> bool {
        let was = self.pad;
        let moved = if !self.pad {
            mouse > 0
        } else if mouse == 0 {
            false
        } else {
            if now.saturating_sub(self.wake_from) > WAKE_MS {
                self.wake = 0;
                self.wake_from = now;
            }
            self.wake = self.wake.saturating_add(mouse);
            self.wake >= WAKE_COUNTS
        };
        if keys || moved {
            self.kbm_at = now;
            self.pad = false;
        } else if pad && now.saturating_sub(self.kbm_at) >= QUIET_MS {
            self.pad = true;
        }
        if self.pad != was {
            self.wake = 0;
            self.wake_from = now;
        }
        self.pad != was
    }

    /// Back to the keyboard and mouse (`host_pad` is no longer `auto`). Returns whether that changed anything.
    pub fn reset(&mut self) -> bool {
        core::mem::take(&mut self.pad)
    }
}

/// Registry check for the supported build (cmp byte [rip+..], 1).
pub const LISTENERS_STALE_READ: [u8; 7] = [0x80, 0x3D, 0xCE, 0xED, 0x1F, 0x0A, 0x01];

#[derive(Debug, PartialEq, Eq)]
pub enum ListenerUpdate {
    Unavailable,
    Idle,
    Notify,
}

/// The registry check gates both the first notification and every follow-up.
/// Never consult the routing flag when the host or the image is unsuitable.
/// A new batch of source changes starts a fresh window, even during the grace frames.
pub fn listener_update(
    left: &mut u8,
    check: Option<[u8; 7]>,
    sources_changed: bool,
    routing_dirty: impl FnOnce() -> bool,
) -> ListenerUpdate {
    if check != Some(LISTENERS_STALE_READ) {
        *left = 0;
        return ListenerUpdate::Unavailable;
    }
    if sources_changed {
        *left = 30;
    } else if *left != 0 {
        *left = relisten_left(*left, routing_dirty());
    } else {
        return ListenerUpdate::Idle;
    }
    ListenerUpdate::Notify
}

/// After the binding lists changed their sources, the game is told to file its input listeners
/// again (the controls' `LISTENERS_STALE`): frames left to tell it in. While the routing is still
/// to be rebuilt the count only runs down (the listeners must be filed after it), then two more.
pub fn relisten_left(left: u8, routing_dirty: bool) -> u8 {
    if routing_dirty { left.saturating_sub(1) } else { left.min(2).saturating_sub(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_remaps_rearm_listeners_without_a_pad_change() {
        use ListenerUpdate::*;
        let ok = Some(LISTENERS_STALE_READ);
        let mut left = 0;
        assert_eq!(listener_update(&mut left, ok, false, || unreachable!()), Idle);
        assert_eq!(listener_update(&mut left, ok, true, || unreachable!()), Notify);
        assert_eq!(listener_update(&mut left, ok, false, || false), Notify);
        assert_eq!(left, 1);
        // A second remap during the grace frame must get its own window.
        assert_eq!(listener_update(&mut left, ok, true, || unreachable!()), Notify);
        assert_eq!(left, 30);
        for dirty in [true, true, false, false] {
            assert_eq!(listener_update(&mut left, ok, false, || dirty), Notify);
        }
        assert_eq!(left, 0);
        assert_eq!(listener_update(&mut left, ok, false, || unreachable!()), Idle);
    }

    #[test]
    fn losing_the_registry_cancels_new_and_pending_requests() {
        use ListenerUpdate::*;
        let ok = Some(LISTENERS_STALE_READ);
        let mismatches = (0..LISTENERS_STALE_READ.len()).map(|i| {
            let mut check = LISTENERS_STALE_READ;
            check[i] ^= 1;
            Some(check)
        });
        // None includes a missing input update or an image too small to check.
        for bad in mismatches.chain([None]) {
            for changed in [false, true] {
                let mut left = 0;
                assert_eq!(listener_update(&mut left, ok, true, || unreachable!()), Notify);
                assert_eq!(listener_update(&mut left, bad, changed, || unreachable!()), Unavailable);
                assert_eq!(left, 0);
                assert_eq!(listener_update(&mut left, ok, false, || unreachable!()), Idle);
            }
        }
    }

    #[test]
    fn polling_the_same_sources_cannot_restart_an_expired_refresh() {
        use ListenerUpdate::*;
        let ok = Some(LISTENERS_STALE_READ);
        let mut left = 0;
        assert_eq!(listener_update(&mut left, ok, true, || unreachable!()), Notify);
        for _ in 0..30 {
            assert_eq!(listener_update(&mut left, ok, false, || true), Notify);
        }
        for _ in 0..120 {
            assert_eq!(listener_update(&mut left, ok, false, || unreachable!()), Idle);
        }
    }

    #[test]
    fn the_listeners_are_filed_again_until_the_routing_is_rebuilt() {
        // Dirty for three frames, then rebuilt: told in each of those and in two more.
        let mut left = 30;
        let mut told = 0;
        for dirty in [true, true, true, false, false, false, false] {
            if left != 0 {
                told += 1;
                left = relisten_left(left, dirty);
            }
        }
        assert_eq!(told, 5);
        // A routing that is never rebuilt doesn't keep it going for ever.
        assert_eq!((0..100).fold(30, |l, _| relisten_left(l, true)), 0);
    }

    #[test]
    fn focus_loss_keeps_the_same_device_and_discards_partial_motion() {
        let mut d = Device::default();
        assert!(!d.sample(1000, false, false, (0, true), true));
        assert!(!d.pad);
        assert!(d.sample(1010, true, false, (0, false), true));
        assert!(!d.sample(1020, true, false, (30, false), false));
        assert!(!d.sample(1030, false, true, (80, true), false));
        assert!(!d.sample(1040, true, false, (12, false), false));
        assert!(d.pad);
        // Focus changed between frames. New motion counts, old motion is gone.
        assert!(!d.sample(1050, true, false, (30, true), false));
        assert!(d.sample(1060, true, false, (10, false), false));
        assert!(!d.pad);
        assert!(!d.sample(1459, true, false, (0, false), true));
        assert!(d.sample(1460, true, false, (0, false), true));
        assert!(d.sample(1470, true, true, (0, true), false));
    }

    #[test]
    fn a_controller_takes_over_once_the_keys_are_quiet() {
        let mut d = Device::default();
        assert!(d.step(10_000, false, 0, true));
        assert!(d.pad);
        // No change while it stays in use, with or without input.
        assert!(!d.step(10_016, false, 0, true));
        assert!(!d.step(10_032, false, 0, false));
        assert!(d.pad);
    }

    #[test]
    fn pad_input_with_or_right_after_a_key_is_the_hosts_stand_in() {
        let mut d = Device::default();
        // Enter held: the host presses its stand-in pad's A with it.
        assert!(!d.step(10_000, true, 0, true));
        // Let go: the host's pad lags a few frames behind.
        assert!(!d.step(10_016, false, 0, true));
        assert!(!d.step(10_000 + QUIET_MS - 1, false, 0, true));
        assert!(!d.pad);
        // Still pressed long after: a controller.
        assert!(d.step(10_000 + QUIET_MS, false, 0, true));
        assert!(d.pad);
    }

    #[test]
    fn a_host_that_makes_a_stick_of_the_mouse_never_looks_like_a_controller() {
        let mut d = Device::default();
        for i in 0..200 {
            assert!(!d.step(10_000 + i * 16, false, 3, true));
        }
        assert!(!d.pad);
    }

    #[test]
    fn a_key_takes_the_game_back_at_once() {
        let mut d = Device { pad: true, ..Device::default() };
        assert!(d.step(10_000, true, 0, true));
        assert!(!d.pad);
        // The controller needs the quiet time again.
        assert!(!d.step(10_016, false, 0, true));
        assert!(d.step(10_000 + QUIET_MS, false, 0, true));
    }

    #[test]
    fn the_mouse_takes_the_game_back_when_moved_not_when_bumped() {
        let mut d = Device { pad: true, ..Device::default() };
        // A bump: a few counts, then nothing.
        assert!(!d.step(10_000, false, 6, false));
        assert!(!d.step(10_016, false, 5, false));
        assert!(d.pad);
        // Another bump much later starts from nothing.
        assert!(!d.step(10_000 + WAKE_MS + 100, false, WAKE_COUNTS - 1, false));
        assert!(d.pad);
        // Moved on purpose.
        assert!(d.step(10_000 + WAKE_MS + 116, false, 12, false));
        assert!(!d.pad);
    }

    #[test]
    fn keyboard_attachment_tracks_the_slot_not_the_attempt() {
        use core::cell::Cell;
        let mut id = u8::MAX;
        let slot = Cell::new(false);
        let present = || slot.get();
        let resets = Cell::new(0);
        let forget = || resets.set(resets.get() + 1);
        assert!(!attach_keyboard(&mut id, 32, || unreachable!(), || unreachable!(), forget));
        assert!(!attach_keyboard(&mut id, 3, present, || {}, forget));
        assert_eq!(id, u8::MAX);
        assert!(attach_keyboard(&mut id, 3, present, || slot.set(true), forget));
        assert_eq!(id, 3);
        assert!(!attach_keyboard(&mut id, 3, present, || unreachable!(), forget));
        slot.set(false);
        assert!(attach_keyboard(&mut id, 3, present, || slot.set(true), forget));
        assert_eq!(resets.get(), 0);
        slot.set(false);
        assert!(!attach_keyboard(&mut id, 3, present, || {}, forget));
        assert_eq!(id, u8::MAX);
        assert_eq!(resets.get(), 1);
        // A delayed attach can become visible by the next check.
        slot.set(true);
        assert!(attach_keyboard(&mut id, 5, present, || unreachable!(), forget));
        assert_eq!(id, 5);
        assert_eq!(resets.get(), 1);
        // A different id may already be in the mapper with no observed gap.
        assert!(attach_keyboard(&mut id, 6, present, || unreachable!(), forget));
        assert_eq!(resets.get(), 2);
        assert!(!attach_keyboard(&mut id, u8::MAX, || unreachable!(), || unreachable!(), forget));
        assert_eq!(id, u8::MAX);
        assert_eq!(resets.get(), 3);
    }

    #[test]
    fn reset_goes_back_to_the_keys() {
        let mut d = Device { pad: true, ..Device::default() };
        assert!(d.reset());
        assert!(!d.pad);
        assert!(!d.reset());
    }
}
