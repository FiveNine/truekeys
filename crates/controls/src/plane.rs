//! Planes with the mouse as the stick (`[mouse] plane_steer`): up / down pitches the nose, sideways
//! is the rudder. The camera doesn't take the mouse then and swings back behind the plane; holding
//! `plane_look_key` looks around instead.
//!
//! A plane's stick, like the arcade crosshair's, sets a speed (of turning), so the mouse goes
//! through the arcade's position shape ([`crate::arcade::Aim`], [`crate::arcade::Shape::Position`]):
//! every count is paid back within about [`SMOOTHING_MS`], past the stick's dead zone, and a stop
//! is a dead stop. (cable.rs's stick, which owes push-time, slid on and stepped there.)

use crate::arcade::{Aim, Shape};

/// VEH_PLANE_PITCH_UD and VEH_FLY_PITCH_UD (the `@PITCH_*` groups send both): up is -1, nose down,
/// as a pad's stick pushed forward.
const PITCH: [usize; 2] = [0x0E3, 0x0E0];
/// VEH_PLANE_YAW_LEFT / _RIGHT and VEH_FLY_YAW_LEFT / _RIGHT: 0..1 each, no axis.
const YAW_LEFT: [usize; 2] = [0x0B8, 0x0B6];
const YAW_RIGHT: [usize; 2] = [0x0B9, 0x0B7];

/// The arcade crosshair's dead zone and catch-up (its defaults, confirmed in game there).
const DEADZONE: f32 = 0.12;
const SMOOTHING_MS: u64 = 35;

/// A section can be shared via `kind.N`. Only take the mouse in a fixed-wing
/// pilot's seat. A focus loss between updates must also drop the old turn.
pub fn pilot(kind: u8, state: &str, interrupted: bool) -> bool {
    kind == 1 && state == "plane" && !interrupted
}

/// The mouse as the plane's stick.
#[derive(Clone, Copy, Default)]
pub struct Steer(Aim);

impl Steer {
    /// One frame: the mouse's counts (right +, down +), the sensitivity, `[mouse]
    /// vertical_sensitivity`, the frame's length, `invert_y`. The actions' values (only those not 0).
    pub fn step(&mut self, (dx, dy): (i32, i32), sensitivity: f32, vertical: f32, dt_ms: u64, invert_y: bool) -> impl Iterator<Item = (usize, f32)> {
        let dy = if invert_y { -dy } else { dy };
        let shape = Shape::Position { deadzone: DEADZONE, smoothing_ms: SMOOTHING_MS };
        let (yaw, pitch) = self.0.step_with((dx, dy), sensitivity, vertical, dt_ms, shape);
        let (side, amount) = if yaw < 0.0 { (YAW_LEFT, -yaw) } else { (YAW_RIGHT, yaw) };
        PITCH.into_iter().map(move |id| (id, pitch)).chain(side.into_iter().map(move |id| (id, amount))).filter(|&(_, v)| v != 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn steering_requires_an_uninterrupted_turn_in_a_plane() {
        assert!(pilot(1, "plane", false));
        assert!(!pilot(1, "plane", true));
        for kind in [0, 5, 7, 8, 9, 255] {
            assert!(!pilot(kind, "plane", false));
        }
        for state in ["passenger", "menu", "foot", "heli", "vehicle"] {
            assert!(!pilot(1, state, false));
        }
    }

    #[test]
    fn the_ids_are_the_flight_actions() {
        let names = include_str!("../../../data/actions.tsv");
        let all = PITCH.iter().chain(&YAW_LEFT).chain(&YAW_RIGHT);
        let want = ["VEH_PLANE_PITCH_UD", "VEH_FLY_PITCH_UD", "VEH_PLANE_YAW_LEFT", "VEH_FLY_YAW_LEFT", "VEH_PLANE_YAW_RIGHT", "VEH_FLY_YAW_RIGHT"];
        for (id, name) in all.zip(want) {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
        }
    }

    /// The values a steady move gives once settled (`frames` frames of `d` counts at 60 fps).
    fn settled(d: (i32, i32), invert: bool) -> Vec<(usize, f32)> {
        let mut s = Steer::default();
        (0..30).map(|_| s.step(d, 1.0, 1.0, 16, invert).collect()).last().unwrap()
    }

    #[test]
    fn the_mouse_pitches_and_yaws() {
        assert!(settled((0, 0), false).is_empty());
        // Up: nose down (the stick forward), both pitch actions alike; a hard move saturates.
        let up = settled((0, -40), false);
        assert_eq!(up.iter().map(|&(id, _)| id).collect::<Vec<_>>(), PITCH);
        assert!(up.iter().all(|&(_, v)| v == -1.0), "{up:?}");
        assert!(settled((0, -40), true).iter().all(|&(_, v)| v == 1.0));
        // Sideways: the rudder that way, 0..1 on its own actions, nothing on the other side.
        let right = settled((40, 0), false);
        assert_eq!(right.iter().map(|&(id, _)| id).collect::<Vec<_>>(), YAW_RIGHT);
        assert!(right.iter().all(|&(_, v)| v == 1.0));
        let left = settled((-40, 0), false);
        assert_eq!(left.iter().map(|&(id, _)| id).collect::<Vec<_>>(), YAW_LEFT);
        // A slow steady move pushes past the dead zone, not to full.
        let slow = settled((3, 0), false);
        assert!(slow.iter().all(|&(_, v)| v > DEADZONE && v < 1.0), "{slow:?}");
    }

    #[test]
    fn a_stop_is_a_dead_stop() {
        let mut s = Steer::default();
        for _ in 0..10 {
            let _ = s.step((20, 20), 1.0, 1.0, 16, false).count();
        }
        let after = (0..60).take_while(|_| s.step((0, 0), 1.0, 1.0, 16, false).count() != 0).count();
        assert!(after <= 15, "{after}");
        assert_eq!(s.step((0, 0), 1.0, 1.0, 16, false).count(), 0);
    }
}
