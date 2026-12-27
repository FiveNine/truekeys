//! The FPV drone and ordinary helicopters both use kind 5 and read LOOK.
//! The reported drone reads flight controls without the separate yaw keys.
//! Keep the camera on ambiguous reads and while changing modes.

pub const LOOK_LR: usize = 0x06;
pub const LOOK_UD: usize = 0x07;
const FLIGHT: [usize; 6] = [LOOK_LR, LOOK_UD, 0xb2, 0xb3, 0xda, 0xe0];
const OTHER: [usize; 3] = [0xb6, 0xb7, 0x14f]; // helicopter yaw or a bulk poll

pub fn watches_action(id: usize) -> bool {
    FLIGHT.contains(&id) || OTHER.contains(&id)
}

pub fn yawing(read: impl Fn(usize, u32) -> bool) -> bool {
    FLIGHT.iter().all(|&id| read(id, 2)) && !OTHER.iter().any(|&id| read(id, 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flight_axes_alone_do_not_identify_a_drone() {
        assert!(yawing(|id, frames| frames == 2 && FLIGHT.contains(&id)));
        assert!(!yawing(|_, _| true));
        assert!(!yawing(|_, _| false));
        for missing in FLIGHT {
            assert!(!yawing(|id, _| id != missing && FLIGHT.contains(&id)));
        }
        // The helicopter cutscene still polls LOOK and all flight axes
        // after the initial bulk poll, but it also reads both yaw keys.
        for other in OTHER {
            assert!(!yawing(|id, frames| FLIGHT.contains(&id) || (id == other && frames == 3)));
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
