//! Helicopters (vehicle kind 5) turn on the right stick: `LOOK_LR` is the yaw ("Rotate" in
//! the drone prompts). The scripted drone in "Close Surveillance" is counted as a helicopter,
//! and its camera is fixed to the vehicle, so the sideways mouse — which normally only turns
//! the camera through its look input — did nothing there. In a helicopter the sideways mouse
//! is that stick instead (see `cable.rs` for the push timing); up/down stays a stick too.

/// The right stick sideways: vehicle yaw in a helicopter, the drone's "Rotate".
pub const LOOK_LR: usize = 0x06;
/// The right stick up/down, the camera's pitch as a stick in a helicopter.
pub const LOOK_UD: usize = 0x07;

pub fn watches_action(id: usize) -> bool {
    id == LOOK_LR || id == LOOK_UD
}

/// The helicopter is being turned by the right stick, by what the game has read lately:
/// while flying (helicopter or drone) it reads `LOOK_LR` every frame.
pub fn yawing(read: impl Fn(usize) -> bool) -> bool {
    read(LOOK_LR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_by_its_reads() {
        // The heli/drone flight reads LOOK_LR (right stick) plus the fly axes.
        assert!(yawing(|id| id == LOOK_LR));
        assert!(!yawing(|_| false));
        let names = include_str!("../../../data/actions.tsv");
        for (id, name) in [(LOOK_LR, "LOOK_LR"), (LOOK_UD, "LOOK_UD")] {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
        }
    }
}
