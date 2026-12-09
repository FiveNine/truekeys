//! Allow Space to confirm while the workout weight picker owns the input.

#[derive(Default)]
pub struct Training {
    pub weight_open: bool,
    space_down: bool,
    confirming: bool,
}

impl Training {
    pub fn confirm_weight(&mut self, space: bool, alias_available: bool, still_open: impl FnOnce() -> bool) -> bool {
        let fresh_press = space && !self.space_down;
        self.space_down = space;
        self.confirming = space && alias_available && (fresh_press || self.confirming) && still_open();
        self.confirming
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
}
