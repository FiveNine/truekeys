//! The wheel scrolls the phone's page when the open app reads a right stick.
//!
//! Browsed, the phone is a menu: the wheel steps its focus up and down through `[menu]`
//! WheelUp / WheelDown (the arrow keys). A page that scrolls (a message thread, a web page,
//! a long list) takes the right stick instead, and the arrows only move the focus there. The
//! game names none of those axes; these are the unnamed right-stick ones in the menu tables
//! (the bindings dump): ID_189 beside FRONTEND_AXIS_X / _Y (ID_184 / ID_185), ID_1A7 beside
//! the FRONTEND_NAV_* block, ID_1C2 beside GAME_MENU_LEFT_AXIS_X (ID_1C3), ID_1CF after the
//! game menu's tabs — all full Y axes, down positive — and the halves ID_1BB (up) / ID_1BC
//! (down) beside GAME_MENU_STICK_UP .. _RIGHT (ID_1B7 .. ID_1BA).
//!
//! Which one a page reads isn't known ahead, so it is told by what the game reads: an axis the
//! game has kept reading for [`STEADY_MS`] with the phone browsed is the page's scroll, and the
//! wheel feeds it instead of the arrows. Not at once: as an app opens or closes the game reads
//! nearly every action for a moment (phone_call.rs), and a page that doesn't scroll would then
//! lose its up / down steps.

/// Full right-stick Y axes (down +).
const FULL: [usize; 4] = [0x189, 0x1A7, 0x1C2, 0x1CF];
/// Right-stick Y halves: (up, down), each 0..1.
const HALVES: [(usize, usize); 1] = [(0x1BB, 0x1BC)];
/// How long an axis must have been read without a gap before the wheel scrolls it.
pub const STEADY_MS: u64 = 1000;
/// A gap longer than this many frames in its reads ends an axis's run.
const GAP_FRAMES: u32 = 10;

const COUNT: usize = FULL.len() + HALVES.len();

pub fn watches_action(id: usize) -> bool {
    FULL.contains(&id) || HALVES.iter().any(|&(u, d)| id == u || id == d)
}

/// What the wheel feeds for one notch: (action, value).
pub type Feed = (usize, f32);

#[derive(Default)]
pub struct PhoneScroll {
    /// Since when each candidate (FULL, then HALVES) has been read without a gap.
    since: [Option<u64>; COUNT],
}

impl PhoneScroll {
    /// One frame with the phone browsed: `read(id, frames)` is whether the game read the action
    /// in the last so many frames. Returns whether any candidate is the page's scroll now.
    pub fn step(&mut self, now: u64, read: impl Fn(usize, u32) -> bool) -> bool {
        for i in 0..COUNT {
            let is_read = if i < FULL.len() {
                read(FULL[i], GAP_FRAMES)
            } else {
                let (u, d) = HALVES[i - FULL.len()];
                read(u, GAP_FRAMES) || read(d, GAP_FRAMES)
            };
            self.since[i] = if is_read { Some(self.since[i].unwrap_or(now)) } else { None };
        }
        self.scrolls(now)
    }

    fn steady(&self, now: u64, i: usize) -> bool {
        self.since[i].is_some_and(|t| now.saturating_sub(t) >= STEADY_MS)
    }

    pub fn scrolls(&self, now: u64) -> bool {
        (0..COUNT).any(|i| self.steady(now, i))
    }

    /// What a held notch feeds this frame: `up` for WheelUp, `strength` the push (0..1). Empty
    /// when no axis is the page's scroll (the arrows step instead).
    pub fn feed(&self, now: u64, up: bool, strength: f32) -> alloc::vec::Vec<Feed> {
        let mut out = alloc::vec::Vec::new();
        for (i, &id) in FULL.iter().enumerate() {
            if self.steady(now, i) {
                out.push((id, if up { -strength } else { strength }));
            }
        }
        for (j, &(u, d)) in HALVES.iter().enumerate() {
            if self.steady(now, FULL.len() + j) {
                out.push((if up { u } else { d }, strength));
            }
        }
        out
    }

    /// The axes the wheel scrolls now, for the log ("ID_1C2 ID_1BB/ID_1BC"), or "none".
    pub fn line(&self, now: u64) -> alloc::string::String {
        let mut s = alloc::string::String::new();
        let mut add = |t: alloc::string::String| {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(&t);
        };
        for (i, &id) in FULL.iter().enumerate() {
            if self.steady(now, i) {
                add(alloc::format!("ID_{id:03X}"));
            }
        }
        for (j, &(u, d)) in HALVES.iter().enumerate() {
            if self.steady(now, FULL.len() + j) {
                add(alloc::format!("ID_{u:03X}/ID_{d:03X}"));
            }
        }
        if s.is_empty() {
            s.push_str("none");
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads(ids: &'static [usize]) -> impl Fn(usize, u32) -> bool {
        move |id, _| ids.contains(&id)
    }

    #[test]
    fn a_steady_read_scrolls_a_burst_does_not() {
        let mut p = PhoneScroll::default();
        // An app opens: everything read for half a second, then nothing: no scroll.
        for t in (0..500).step_by(16) {
            assert!(!p.step(t, |_, _| true));
        }
        assert!(!p.step(516, reads(&[])));
        assert!(p.feed(516, true, 1.0).is_empty());
        // A page that keeps reading ID_1C2: after a second the wheel scrolls it, up negative.
        for t in (1000..2000).step_by(16) {
            p.step(t, reads(&[0x1C2]));
        }
        assert!(p.step(2008, reads(&[0x1C2])));
        assert_eq!(p.feed(2008, true, 1.0), alloc::vec![(0x1C2, -1.0)]);
        assert_eq!(p.feed(2008, false, 0.5), alloc::vec![(0x1C2, 0.5)]);
        assert_eq!(p.line(2008), "ID_1C2");
        // The page closes (a gap in the reads): back to the arrows at once.
        assert!(!p.step(2100, reads(&[])));
        assert!(p.feed(2100, true, 1.0).is_empty());
    }

    #[test]
    fn halves_feed_their_own_side() {
        let mut p = PhoneScroll::default();
        for t in (0..1100).step_by(16) {
            p.step(t, reads(&[0x1BC]));
        }
        assert_eq!(p.feed(1100, true, 1.0), alloc::vec![(0x1BB, 1.0)]);
        assert_eq!(p.feed(1100, false, 1.0), alloc::vec![(0x1BC, 1.0)]);
        assert_eq!(p.line(1100), "ID_1BB/ID_1BC");
    }

    #[test]
    fn the_candidates_are_unnamed_right_stick_axes() {
        let names = include_str!("../../../data/actions.tsv");
        for id in FULL.iter().copied().chain(HALVES.iter().flat_map(|&(u, d)| [u, d])) {
            assert!(watches_action(id));
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(!line.contains("INPUT_"), "{line}");
        }
        assert!(!watches_action(0x007)); // LOOK_UD: the camera's, never the page's.
    }
}
