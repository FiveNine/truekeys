//! The pool table's modes, told by what the game reads.
//!
//! - Moving the cue ball (Space) and the point the cue hits it at (E held, "adjust cue") are the
//!   same two unnamed actions. A pad's stick does nothing else there, but the actions a key sends
//!   reach every reader: WASD would walk the player away from the table, and turn the shot while
//!   the cue is adjusted. So the `[pool_ball]` section goes in front of the others for the first
//!   (its keys send the ball's actions alone) and `[pool_cue]` for the second, where the mouse
//!   moves the point and WASD do nothing.
//! - In the shot's view the mouse doesn't turn the camera.

/// Moving the ball, or the point the cue hits: up / down, left / right (no names known).
const MOVE_UD: usize = 0x2FE;
const MOVE_LR: usize = 0x2FF;
/// MINIGAME_POOL_ADJUST_AIM_LR: read in all of these modes, so a read of it starts the look at the
/// others.
pub const AIM_LR: usize = 0x302;
/// MINIGAME_POOL_RESET_SPIN: the shot's view, "adjust cue" included.
const RESET_SPIN: usize = 0x303;
/// MINIGAME_POOL_SET_POWER: the shot's view, but not in "adjust cue".
const SET_POWER: usize = 0x304;
/// MOVE_LR and SPRINT: the first isn't read in the shot's view, the second not while the ball is
/// placed. (As a mode starts or ends, the game reads nearly everything for a moment.)
const WALK_LR: usize = 0x41;
const SPRINT: usize = 0x30;

pub fn watches_action(id: usize) -> bool {
    matches!(id, MOVE_UD | MOVE_LR | AIM_LR | RESET_SPIN | SET_POWER | WALK_LR | SPRINT)
}

/// A broad poll reads all the actions together. On entry the required reads
/// must be as recent as the ones that rule the mode out, or a fading poll
/// can take over WASD and the camera. Keep the longer grace only for the
/// mode already in use.
const RECENT: u32 = 6;
const GRACE: u32 = 20;

/// Placement rules out a fresh shot but can overlap the previous shot's
/// grace period. Decide this before checking for the optional pool_ball keys.
pub fn modes(was_placing: bool, was_shooting: bool, read: impl Fn(usize, u32) -> bool) -> (bool, bool, bool) {
    let placing = placing(was_placing, &read);
    let shot = !placing && shot(was_shooting, &read);
    (placing, shot, shot && adjusting(read))
}

/// The shot's view: aiming, pulling the cue back, "adjust cue". (`read`: the game read this action
/// within so many frames.)
fn shot(active: bool, read: impl Fn(usize, u32) -> bool) -> bool {
    let age = if active { GRACE } else { RECENT };
    read(AIM_LR, age) && read(RESET_SPIN, age) && !read(WALK_LR, RECENT)
}

/// Once in the shot's view, "adjust cue" moves the point the cue hits.
fn adjusting(read: impl Fn(usize, u32) -> bool) -> bool {
    read(MOVE_UD, RECENT) && read(MOVE_LR, RECENT) && !read(SET_POWER, RECENT)
}

/// The cue ball is being placed.
fn placing(active: bool, read: impl Fn(usize, u32) -> bool) -> bool {
    let age = if active { GRACE } else { RECENT };
    read(AIM_LR, age) && read(MOVE_UD, age) && read(MOVE_LR, age) && ![SET_POWER, RESET_SPIN, SPRINT].iter().any(|&id| read(id, RECENT))
}

/// The mouse as the stick that moves the point the cue hits (cable.rs's, one for each way).
#[derive(Clone, Copy, Default)]
pub struct Cue {
    x: crate::cable::Stick,
    y: crate::cable::Stick,
}

impl Cue {
    /// One frame: the mouse's counts (right +, down +), the sensitivity, the frame's length. The
    /// values of (MOVE_LR, MOVE_UD): both 0, or neither (the game moves the ball only then).
    pub fn step(&mut self, (dx, dy): (i32, i32), sensitivity: f32, dt_ms: u64) -> (f32, f32) {
        let (x, y) = (self.x.step(dx, sensitivity, dt_ms), self.y.step(dy, sensitivity, dt_ms));
        match (x != 0.0, y != 0.0) {
            (true, false) => (x, NUDGE),
            (false, true) => (NUDGE, y),
            _ => (x, y),
        }
    }
}

/// As `[pool_ball]`'s keys nudge the other axis.
const NUDGE: f32 = 0.01;

/// The actions Cue's values are for.
pub const CUE: (usize, usize) = (MOVE_LR, MOVE_UD);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_modes_are_told_by_the_reads() {
        #[derive(Debug, PartialEq)]
        struct Mode { placing: bool, shot: bool, adjusting: bool }
        let mode = |ids: &'static [usize]| {
            let read = |id: usize, _: u32| ids.contains(&id);
            let (placing, shot, adjusting) = modes(false, false, read);
            Mode { placing, shot, adjusting }
        };
        const NONE: Mode = Mode { placing: false, shot: false, adjusting: false };
        // As logged.
        assert_eq!(mode(&[MOVE_UD, MOVE_LR, 0x301, AIM_LR, WALK_LR, 0x42]), Mode { placing: true, ..NONE });
        assert_eq!(mode(&[SPRINT, 0x300, AIM_LR, RESET_SPIN, SET_POWER]), Mode { shot: true, ..NONE });
        assert_eq!(mode(&[SPRINT, MOVE_UD, MOVE_LR, AIM_LR, RESET_SPIN]), Mode { shot: true, adjusting: true, ..NONE });
        assert_eq!(mode(&[MOVE_UD, MOVE_LR, 0x301, WALK_LR, 0x42]), NONE, "walking round the table");
        assert_eq!(mode(&[SPRINT, WALK_LR, 0x42]), NONE, "on foot");
        assert_eq!(mode(&[]), NONE);
    }

    #[test]
    fn an_aging_poll_cannot_start_a_mode() {
        for age in 0..=21 {
            let all = |_: usize, within: u32| age <= within;
            assert!(!placing(false, all) && !shot(false, all), "bulk poll aged {age}");

            // An adjustment ending must not turn into cue ball placement.
            let cue = |id, within| age <= within && [SPRINT, MOVE_UD, MOVE_LR, AIM_LR, RESET_SPIN].contains(&id);
            assert!(!placing(false, cue));
            assert_eq!(shot(true, cue), age <= 20);
            assert_eq!(shot(false, cue), age <= 6);

            let ball = |id, within| age <= within && [MOVE_UD, MOVE_LR, AIM_LR, WALK_LR].contains(&id);
            assert_eq!(placing(true, ball), age <= 20);
            assert_eq!(placing(false, ball), age <= 6);
        }
    }

    #[test]
    fn placement_ends_the_previous_shot_even_without_a_walk_read() {
        for age in 7..=20 {
            let read = |id, within| [AIM_LR, MOVE_UD, MOVE_LR].contains(&id)
                || (age <= within && [RESET_SPIN, SET_POWER, SPRINT].contains(&id));
            assert_eq!(modes(false, true, read), (true, false, false));
        }
    }

    #[test]
    fn the_mouse_moves_the_cue_both_ways() {
        let step = |d| Cue::default().step(d, 1.0, 16);
        assert_eq!(step((0, 0)), (0.0, 0.0));
        // Right and down are +, as the stick's; a straight move still moves the other axis a hair.
        assert_eq!(step((200, 0)), (1.0, NUDGE));
        assert_eq!(step((0, -200)), (NUDGE, -1.0));
        assert_eq!(step((-200, 200)), (-1.0, 1.0));
    }
}
