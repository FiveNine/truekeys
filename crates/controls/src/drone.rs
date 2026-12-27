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

#[cfg(test)]
mod tests {
    use super::*;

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
