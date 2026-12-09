//! Input for the workout weight picker and analog release of a two-button lift.

use alloc::{collections::BTreeMap, vec::Vec};

pub const RELEASE_ACTIONS: [usize; 4] = [
    0x097, // CONTEXT_LT
    0x098, // CONTEXT_RT
    0x2c3, // SCRIPT_LT
    0x2c4, // SCRIPT_RT
];

const ENTER_WORKOUT_MS: u64 = 1_500;
const RELEASE_MS: u64 = 500;

#[derive(Default)]
pub struct Training {
    pub weight_open: bool,
    active: bool,
    last_weight_at: Option<u64>,
    armed: bool,
    releasing_since: Option<u64>,
    space_down: bool,
    confirming: bool,
}

impl Training {
    // The trigger actions are shared with other minigames. Only inspect them
    // after seeing the weight picker, and drop the latch when they disappear.
    pub fn observe(&mut self, now: u64, weight_open: bool, workout_inputs: impl FnOnce() -> bool) {
        self.weight_open = weight_open;
        if weight_open {
            self.last_weight_at = Some(now);
            self.active = false;
            self.cancel_release();
        } else if self.active || self.last_weight_at.is_some_and(|at| now.saturating_sub(at) <= ENTER_WORKOUT_MS) {
            self.active = workout_inputs();
            if !self.active {
                self.cancel_release();
            } else {
                self.last_weight_at = None;
            }
        }
    }

    pub fn cancel_context(&mut self) {
        *self = Self { space_down: self.space_down, ..Self::default() };
    }

    pub fn confirm_weight(&mut self, space: bool, alias_available: bool, still_open: impl FnOnce() -> bool) -> bool {
        let fresh_press = space && !self.space_down;
        self.space_down = space;
        self.confirming = space && alias_available && (fresh_press || self.confirming) && still_open();
        self.confirming
    }

    fn cancel_release(&mut self) {
        self.armed = false;
        self.releasing_since = None;
    }

    pub fn release(&mut self, now: u64, automatic: bool, both_down: bool) -> Option<f32> {
        if !self.active || !automatic {
            self.cancel_release();
            return None;
        }
        if both_down {
            self.releasing_since = None;
            self.armed = true;
            return None;
        }
        if !self.armed {
            return None;
        }
        let since = *self.releasing_since.get_or_insert(now);
        let elapsed = now.saturating_sub(since);
        if elapsed >= RELEASE_MS {
            self.cancel_release();
            return None;
        }
        Some(1.0 - elapsed as f32 / RELEASE_MS as f32)
    }
}

/// The native buttons still have their own history. Retire only the ramp's
/// overrides so the next native press is visible on the same frame.
pub fn end_release(last: &mut BTreeMap<usize, f32>, history: &mut BTreeMap<usize, Vec<(f32, u32)>>) {
    for id in RELEASE_ACTIONS {
        last.remove(&id);
        history.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_hold_cannot_start_or_reopen_weight_confirmation() {
        let mut training = Training::default();
        assert!(!training.confirm_weight(true, false, || panic!("the alias is unavailable")));
        assert!(!training.confirm_weight(true, true, || panic!("no new press")));
        assert!(!training.confirm_weight(false, true, || false));
        assert!(training.confirm_weight(true, true, || true));
        assert!(training.confirm_weight(true, true, || true));
        assert!(!training.confirm_weight(true, true, || false));
        assert!(!training.confirm_weight(true, true, || panic!("the picker reopened with Space held")));
    }

    #[test]
    fn pressure_meter_cancels_the_automatic_release() {
        let mut training = Training::default();
        training.observe(100, true, || false);
        training.observe(180, false, || true);
        training.release(190, true, true);
        assert_eq!(training.release(200, true, false), Some(1.0));
        assert_eq!(training.release(250, false, false), None);
        assert_eq!(training.release(300, true, false), None);
    }

    #[test]
    fn a_two_button_hold_arms_release_only_in_a_recognized_weight_workout() {
        let mut training = Training::default();
        training.observe(100, false, || panic!("no picker seen"));
        assert_eq!(training.release(120, true, true), None);
        training.observe(200, true, || panic!("still in the picker"));
        training.observe(240, false, || true);
        // An open workout alone or a single held button cannot start the ramp.
        assert_eq!(training.release(280, true, false), None);
        assert_eq!(training.release(300, true, true), None);
        assert_eq!(training.release(350, true, false), Some(1.0));
        assert_eq!(training.release(600, true, false), Some(0.5));
        assert_eq!(training.release(850, true, false), None);
    }

    #[test]
    fn regrip_during_the_ramp_restores_native_history_immediately() {
        let mut training = Training::default();
        training.observe(200, true, || false);
        training.observe(260, false, || true);
        training.release(300, true, true);
        assert_eq!(training.release(350, true, false), Some(1.0));
        assert_eq!(training.release(600, true, false), Some(0.5));

        let mut last = BTreeMap::new();
        let mut history = BTreeMap::new();
        for id in RELEASE_ACTIONS.into_iter().chain([0x2c5]) {
            last.insert(id, 0.5);
            history.insert(id, alloc::vec![(1.0, 350), (0.5, 600)]);
        }
        assert_eq!(training.release(620, true, true), None);
        end_release(&mut last, &mut history);
        assert_eq!(last.into_iter().collect::<Vec<_>>(), [(0x2c5, 0.5)]);
        assert_eq!(history.keys().copied().collect::<Vec<_>>(), [0x2c5]);
        assert_eq!(training.release(650, true, false), Some(1.0));
    }

    #[test]
    fn leaving_the_workout_cancels_the_ramp() {
        let mut training = Training::default();
        training.observe(200, true, || false);
        training.observe(260, false, || true);
        training.release(300, true, true);
        assert_eq!(training.release(340, true, false), Some(1.0));
        training.observe(400, false, || false);
        assert_eq!(training.release(410, true, false), None);
        training.observe(420, false, || panic!("the workout is no longer active"));
    }
}
