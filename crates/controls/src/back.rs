//! Something to back out of, told by what the game reads.
//!
//! Shops and prompts in play (the car shop is the `car` state, not `menu`) read the menus' back
//! actions while they are up. While the game has kept reading one of them, the `[back]` section
//! goes in front, so one key can go back there and pause everywhere else.
//!
//! Not FRONTEND_CANCEL: on foot the game reads it all the time. And the game reads nearly every
//! action for about half a second now and then (GAME_MENU_CANCEL among them), so a read counts
//! only once it has gone on for SUSTAIN_MS.

/// GAME_MENU_CANCEL, FEED_MESSAGE_BACK.
pub const CANCEL: [usize; 2] = [0x1AA, 0x29F];

/// How many frames back a read counts.
const FRAMES: u32 = 10;

/// How long the reads must go on without a break before [back] goes in front.
pub const SUSTAIN_MS: u64 = 1000;

/// Since when the game has kept reading a back action (0: it isn't).
#[derive(Clone, Copy, Default)]
pub struct Watch {
    since: u64,
}

impl Watch {
    /// One tick: whether the game reads a back action now; whether [back] is in front.
    pub fn step(&mut self, now: u64, reading: bool) -> bool {
        if !reading {
            self.since = 0;
            return false;
        }
        if self.since == 0 {
            self.since = now.max(1);
        }
        now.saturating_sub(self.since) >= SUSTAIN_MS
    }
}

/// A shop list's steps: the D-pad's (GAME_MENU_UP / DOWN / LEFT / RIGHT, the arrow keys natively),
/// the stick's (GAME_MENU_STICK_*, W A S D natively) and the shop's own (SHOP_MENU_LEFT / RIGHT,
/// SHOP_MENU_STICK_LEFT / RIGHT). A list reads one kind or the other: the car shop's paint
/// finish only the D-pad's, its wheel kits only the stick's. While [back] is in front and the
/// game keeps reading one of these, [lists] goes in front too, where each key also presses the
/// other kind's key, so both the arrows and W A S D step every list.
pub const LISTS: [usize; 12] = [0x1AD, 0x1AE, 0x1AF, 0x1B0, 0x1B7, 0x1B8, 0x1B9, 0x1BA, 0x178, 0x179, 0x17A, 0x17B];

pub fn watches_action(id: usize) -> bool {
    CANCEL.contains(&id) || LISTS.contains(&id)
}

/// Whether the game read a list step lately.
pub fn list_open(read: impl Fn(usize, u32) -> bool) -> bool {
    LISTS.iter().any(|&id| read(id, FRAMES))
}

/// The back action the game read lately, if any. (`read`: the game read this action within so
/// many frames.)
pub fn open(read: impl Fn(usize, u32) -> bool) -> Option<usize> {
    CANCEL.iter().copied().find(|&id| read(id, FRAMES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_back_read_opens_it() {
        assert_eq!(open(|_, _| false), None);
        assert_eq!(open(|id, _| id == 0x1AD), None, "a list step is no back action");
        assert!(list_open(|id, _| id == 0x1AD), "GAME_MENU_UP");
        assert!(list_open(|id, _| id == 0x1B9), "GAME_MENU_STICK_LEFT");
        assert!(!list_open(|id, _| id == 0x1AA), "GAME_MENU_CANCEL is no list step");
        assert_eq!(open(|id, _| id == 0x1AA), Some(0x1AA));
        assert_eq!(open(|id, _| id == 0x29F), Some(0x29F));
        assert_eq!(open(|id, _| id == 0x18A), None, "FRONTEND_PAUSE is not a back action");
        assert_eq!(open(|id, _| id == 0x18D), None, "FRONTEND_CANCEL: read all the time on foot");
    }

    #[test]
    fn only_a_lasting_read_counts() {
        let mut w = Watch::default();
        // The game's half-second read of nearly everything.
        assert!(!w.step(5000, true));
        assert!(!w.step(5500, true));
        assert!(!w.step(5530, false));
        // A shop: read on and on.
        assert!(!w.step(6000, true));
        assert!(!w.step(6999, true));
        assert!(w.step(7000, true));
        assert!(w.step(9000, true));
        assert!(!w.step(9016, false));
    }
}
