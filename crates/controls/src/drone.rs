//! The FPV drone and ordinary helicopters both use kind 5 and read LOOK.
//! The reported drone reads flight controls without the separate yaw keys.
//! Keep the camera on ambiguous reads and while changing modes.

pub const LOOK_LR: usize = 0x06;
pub const LOOK_UD: usize = 0x07;
const FLIGHT: [usize; 6] = [LOOK_LR, LOOK_UD, 0xb2, 0xb3, 0xda, 0xe0];
const OTHER: [usize; 3] = [0xb6, 0xb7, 0x14f]; // helicopter yaw or a bulk poll

/// The same controls can be shared with a plane or a car via kind.N.
/// A focus change between two updates also ends the current turn.
pub fn candidate(kind: u8, state: &str, interrupted: bool) -> bool {
    kind == 5 && state == "heli" && !interrupted
}

pub fn watches_action(id: usize) -> bool {
    FLIGHT.contains(&id) || OTHER.contains(&id)
}

/// With read logging on, a car can leave all six flight reads in the shared
/// history. Only count flight samples from this turn at the controls. Keep
/// the longer veto for helicopter yaw and broad polls across transitions.
pub fn yawing(since: &mut Option<u32>, watch: bool, frame: u32, read: impl Fn(usize, u32) -> bool) -> bool {
    if !watch {
        *since = None;
        return false;
    }
    let age = frame.wrapping_sub(*since.get_or_insert(frame)).min(2);
    FLIGHT.iter().all(|&id| read(id, age)) && !OTHER.iter().any(|&id| read(id, 3))
}

/// Keep the cable's slow-motion accumulation during a turn. A sub-dead-zone
/// remainder must not come back as a turn on a later, shorter idle frame.
#[derive(Default)]
pub struct Axis {
    stick: crate::cable::Stick,
    quiet_ms: u64,
}

impl Axis {
    pub fn step(&mut self, counts: i32, sensitivity: f32, dt_ms: u64) -> f32 {
        // Don't age a slow turn while counts still arrive or a saturated
        // push is draining. At low frame rates this can take several ticks.
        const QUIET_MS: u64 = 150;
        let elapsed = self.quiet_ms.saturating_add(dt_ms);
        let push = self.stick.step(counts, sensitivity, dt_ms);
        // A shorter tick can wake a remainder at the very end of the
        // quiet interval. If it was already silent, discard that push too.
        if counts == 0 && elapsed >= QUIET_MS && (push == 0.0 || self.quiet_ms != 0) {
            *self = Self::default();
            return 0.0;
        }
        self.quiet_ms = if counts == 0 && push == 0.0 { elapsed } else { 0 };
        push
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_idle_frames_do_not_wake_a_finished_turn() {
        for sign in [-1, 1] {
            let mut axis = Axis::default();
            assert_eq!(axis.step(4 * sign, 1.0, 16), 0.0);
            for _ in 0..600 {
                assert_eq!(axis.step(0, 1.0, 16), 0.0);
            }
            assert_eq!(axis.step(0, 1.0, 5), 0.0);
            axis.step(4 * sign, 1.0, 16);
            assert_eq!(axis.step(0, 1.0, 145), 0.0);
            assert_eq!(axis.step(0, 1.0, 5), 0.0);
        }
    }

    #[test]
    fn slow_counts_and_quick_direction_changes_keep_their_weight() {
        let mut axis = Axis::default();
        let mut reference = crate::cable::Stick::default();
        for count in [1; 120].into_iter().chain([90, 0, 0, -15, 1, -1, 8, 0]) {
            assert_eq!(axis.step(count, 1.0, 16), reference.step(count, 1.0, 16));
        }
        let mut axis = Axis::default();
        axis.step(4, 1.0, 16);
        for _ in 0..7 {
            axis.step(0, 1.0, 16);
        }
        assert!(axis.step(1, 1.0, 16) > 0.0);
    }

    #[test]
    fn sparse_low_sensitivity_and_low_frame_rates_still_work() {
        for dt in [16, 33, 50, 83, 160] {
            let mut axis = Axis::default();
            let mut reference = crate::cable::Stick::default();
            let mut moved = false;
            for i in 0..1200 {
                let count = if dt <= 33 && i % 4 != 0 { 0 } else { 1 };
                let v = axis.step(count, 0.05, dt);
                assert_eq!(v, reference.step(count, 0.05, dt));
                moved |= v > 0.0;
            }
            assert!(moved);
            // At most 50 ms of push is repaid per tick, even when a tick
            // spans longer than the entire idle window.
            let mut axis = Axis::default();
            let mut reference = crate::cable::Stick::default();
            for count in [500, 0, 0, 0, 0, -500, 0, 0, 0, 0] {
                assert_eq!(axis.step(count, 1.0, dt), reference.step(count, 1.0, dt));
            }
        }
    }

    fn flying(read: impl Fn(usize, u32) -> bool) -> bool {
        yawing(&mut Some(96), true, 100, read)
    }

    #[test]
    fn returning_to_flight_forgets_old_axes_but_not_a_helicopter_veto() {
        let mut since = Some(20);
        assert!(!yawing(&mut since, false, 100, |_, _| true));
        assert!(!yawing(&mut since, true, 101, |id, age| FLIGHT.contains(&id) && age >= 1));
        assert!(!yawing(&mut since, true, 102, |id, age| FLIGHT.contains(&id) && age >= 2));
        assert!(yawing(&mut since, true, 102, |id, age| FLIGHT.contains(&id) && age >= 1));
        assert!(!yawing(&mut since, true, 102, |id, age| FLIGHT.contains(&id) || (id == 0xb6 && age >= 3)));
    }

    #[test]
    fn only_an_uninterrupted_helicopter_driver_can_steer() {
        // Both a plane and a car can read all six axes without the yaw buttons.
        for (kind, state) in [(0, "heli"), (1, "heli"), (5, "plane"), (5, "passenger")] {
            assert!(!candidate(kind, state, false));
        }
        let mut since = None;
        let flight = |id: usize, _: u32| FLIGHT.contains(&id);
        assert!(yawing(&mut since, candidate(5, "heli", false), 10, flight));
        assert!(!yawing(&mut since, candidate(5, "heli", true), 11, flight));
        assert_eq!(since, None);
        assert!(!yawing(&mut since, candidate(5, "heli", false), 12, |id, age| age > 0 && flight(id, age)));
    }

    #[test]
    fn the_flight_axes_alone_do_not_identify_a_drone() {
        assert!(flying(|id, frames| frames == 2 && FLIGHT.contains(&id)));
        assert!(!flying(|_, _| true));
        assert!(!flying(|_, _| false));
        for missing in FLIGHT {
            assert!(!flying(|id, _| id != missing && FLIGHT.contains(&id)));
        }
        // The helicopter cutscene still polls LOOK and all flight axes
        // after the initial bulk poll, but it also reads both yaw keys.
        for other in OTHER {
            assert!(!flying(|id, frames| FLIGHT.contains(&id) || (id == other && frames == 3)));
        }
    }

    #[test]
    fn tracked_actions_match_the_game_table() {
        let names = include_str!("../../../data/actions.tsv");
        for (id, name) in FLIGHT.into_iter().chain(OTHER).zip([
            "LOOK_LR", "LOOK_UD", "VEH_FLY_THROTTLE_UP", "VEH_FLY_THROTTLE_DOWN",
            "VEH_FLY_ROLL_LR", "VEH_FLY_PITCH_UD", "VEH_FLY_YAW_LEFT", "VEH_FLY_YAW_RIGHT",
            "PARACHUTE_DEPLOY",
        ]) {
            assert!(watches_action(id));
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
        }
    }
}
