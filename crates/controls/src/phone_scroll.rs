//! Scroll phone content, with no wheel-to-focus shortcut. Prefer the visible
//! viewport. A verified list can also consume its page action immediately.
//! Keep the reader checks for dragging and fallback axes: newly opened apps
//! briefly poll almost every action, even when the page does not scroll.

const MENU_Y: usize = 0x1C2;
/// GAME_MENU_ACCEPT, GAME_MENU_UP and GAME_MENU_DOWN. A reader can poll the two
/// directions alone. Allow short gaps without keeping the old list on a new page.
const ROW_ACTIONS: [usize; 3] = [0x1A9, 0x1AD, 0x1AE];
const ROW_FRAMES: u32 = 4;
/// Full right-stick Y axes (down +).
const FULL: [usize; 3] = [0x189, MENU_Y, 0x1CF];
/// Right-stick Y halves: (up, down), each 0..1.
const HALVES: [(usize, usize); 1] = [(0x1BB, 0x1BC)];
/// How long an axis must have been read without a gap before the wheel scrolls it.
pub const STEADY_MS: u64 = 1000;
/// A gap longer than this many frames in its reads ends an axis's run.
const GAP_FRAMES: u32 = 10;

const COUNT: usize = FULL.len() + HALVES.len();

pub fn watches_action(id: usize) -> bool {
    FULL.contains(&id) || ROW_ACTIONS.contains(&id) || HALVES.iter().any(|&(u, d)| id == u || id == d)
}

/// Only replace plain menu navigation. Follow swapped directions and leave
/// custom shortcuts, macros and unbound notches alone.
pub fn direction(cfg: &crate::config::Config, menu: &[usize], code: u16) -> Option<bool> {
    let [target] = cfg.lookup(menu, code)? else { return None };
    if target.tap || target.short || target.hold || target.toggle {
        return None;
    }
    let crate::config::What::Key(key) = target.what else { return None };
    cfg.keybind.iter().find_map(|(name, k)| match name.as_str() {
        "FRONTEND_UP" | "GAME_MENU_UP" if key == *k => Some(true),
        "FRONTEND_DOWN" | "GAME_MENU_DOWN" if key == *k => Some(false),
        _ => None,
    })
}

/// Deliver all wheel units in one sample to a verified scroll surface. The
/// action binding defines the sign even when the player's wheel is reversed.
/// A high-resolution wheel can deliver fractions of a Windows notch.
pub fn page_motion(
    cfg: &crate::config::Config, menu: &[usize], units: i32,
) -> Option<f32> {
    use crate::config::{WHEEL_DOWN, WHEEL_UP};
    if units == 0 { return None; }
    let up = direction(cfg, menu, if units > 0 { WHEEL_UP } else { WHEEL_DOWN })?;
    let ticks = (units.unsigned_abs() as f32 / 120.).min(10.);
    let delta = ticks * 128. * cfg.mouse.phone_scroll_strength;
    Some(if up { -delta } else { delta })
}

/// Only a standard menu direction belongs to the scroll surface.
/// A user-assigned macro still owns both its duration and next notch.
pub fn nav_only(cfg: &crate::config::Config, menu: &[usize], held: &[u16], queued: i32) -> bool {
    use crate::config::{WHEEL_DOWN, WHEEL_UP};
    [(WHEEL_UP, 1), (WHEEL_DOWN, -1)].into_iter().all(|(code, sign)| {
        (!held.contains(&code) && queued.signum() != sign) || direction(cfg, menu, code).is_some()
    })
}

/// What the wheel feeds for one notch: (action, value).
pub type Feed = (usize, f32);

#[derive(Default)]
pub struct PhoneScroll {
    /// Since when each candidate (FULL, then HALVES) has been read without a gap.
    since: [Option<u64>; COUNT],
    rows: bool,
    // Pages exposing only an action, no addressable widget: one continuous
    // push at a time (page, signed strength, deadline).
    axis: Option<(usize, f32, u64)>,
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
        // Keep the axis timer warm when navigating from a list into a reader.
        self.rows = ROW_ACTIONS.iter().all(|&id| read(id, ROW_FRAMES));
        self.scrolls(now)
    }

    fn steady(&self, now: u64, i: usize) -> bool {
        if self.rows && FULL.get(i) == Some(&MENU_Y) {
            return false;
        }
        self.since[i].is_some_and(|t| now.saturating_sub(t) >= STEADY_MS)
    }

    pub fn scrolls(&self, now: u64) -> bool {
        (0..COUNT).any(|i| self.steady(now, i))
    }

    /// Native document pages without a scroll widget still get continuous
    /// movement, no keyboard repeat gap and no axis output on top of a widget.
    pub fn axis_fallback(
        &mut self, now: u64, view: Option<crate::phone_touch::Display>,
        out: &crate::phone_touch::Output, strength: f32,
    ) -> alloc::vec::Vec<Feed> {
        let old = self.axis.take();
        let Some(d) = view.filter(|d| d.id != 0 && !d.direct_scroll && !d.grid && !d.amount
            && !d.launcher && !d.banner && strength > 0. && !out.interrupts_wheel()) else {
            return alloc::vec::Vec::new();
        };
        let active = old.filter(|&(id, _, end)| id == d.id && end > now);
        let (value, end) = if let Some((_, delta)) = out.axis_motion.filter(|&(id, v)| id == d.id && v != 0.) {
            let ticks = delta.abs() / (128. * strength);
            // The action is bounded by the game's own speed. A short flick
            // reverses immediately. Never leave a large backlog after a spin.
            let tail = active.filter(|&(_, v, _)| v * delta > 0.).map_or(now, |a| a.2);
            let ms = (ticks * 96.).clamp(16., 190.) as u64;
            let level = strength * (ticks * 6.).min(1.);
            (level.copysign(delta), tail.saturating_add(ms).min(now.saturating_add(190)))
        } else if let Some((_, v, end)) = active {
            (v, end)
        } else {
            return alloc::vec::Vec::new();
        };
        let values = self.viewport(now, Some(d), value < 0., value.abs());
        if !values.is_empty() {
            self.axis = Some((d.id, value, end));
            if out.axis_motion.is_some() { crate::phone_surface::roll::axis_used(); }
        }
        values
    }

    /// A visible pointer allows the user to pick a row independently of the
    /// viewport. Only the native phone page axis is safe to use immediately.
    /// Other axes still need a stable read. A burst cannot activate them.
    /// No dial, arrow or other selection fallback on pages without a scrollbar.
    pub fn viewport(
        &self, now: u64, view: Option<crate::phone_touch::Display>, up: bool, strength: f32,
    ) -> alloc::vec::Vec<Feed> {
        let Some(d) = view else { return alloc::vec::Vec::new() };
        if d.grid || d.launcher || d.banner || d.amount || strength <= 0. {
            return alloc::vec::Vec::new();
        }
        // A reader may have its own DOCUMENT_SCROLL action. Do not mask it
        // with a transient menu poll. A selectable inbox takes only MENU_Y.
        if (d.document || !self.rows) && self.scrolls(now) {
            return self.feed(now, up, strength);
        }
        if FULL.iter().zip(self.since).any(|(&id, since)| id == MENU_Y && since.is_some()) {
            return alloc::vec![(MENU_Y, if up { -strength } else { strength })];
        }
        self.feed(now, up, strength)
    }

    /// What a held notch feeds this frame: `up` for WheelUp, `strength` the push (0..1). Empty
    /// when no axis is the page's scroll.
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
    fn scroll_follows_menu_aliases_and_respects_user_shortcuts() {
        use crate::config::{Config, WHEEL_DOWN, WHEEL_UP};
        let check = |text: &str| {
            let (cfg, notes) = Config::parse(text);
            assert!(notes.is_empty(), "{notes:?}");
            let menu = cfg.chain("menu", false);
            [WHEEL_UP, WHEEL_DOWN].map(|code| direction(&cfg, &menu, code))
        };
        assert_eq!(check(include_str!("../../../config/truekeys.ini")), [Some(true), Some(false)]);
        let custom = "[native]\nI = GAME_MENU_UP\nK = FRONTEND_DOWN\n[menu : -]\nWheelUp = key:K\nWheelDown = key:I\n";
        assert_eq!(check(custom), [Some(false), Some(true)]);
        for other in ["", "key:Z", "tap:key:K", "key:K key:I"] {
            assert_eq!(check(&custom.replace("key:K", other)), [None, Some(true)]);
        }
    }

    #[test]
    fn phone_contact_can_only_interrupt_standard_menu_directions() {
        use crate::config::{Config, WHEEL_DOWN, WHEEL_UP};
        let cfg = Config::parse("[native]\nI = GAME_MENU_UP\nK = GAME_MENU_DOWN\n[menu : -]\nWheelUp = key:I\nWheelDown = key:F20\n").0;
        let menu = cfg.chain("menu", false);
        assert!(nav_only(&cfg, &menu, &[1, WHEEL_UP], 1));
        assert!(nav_only(&cfg, &menu, &[1], 0));
        assert!(!nav_only(&cfg, &menu, &[WHEEL_UP], -1));
        assert!(!nav_only(&cfg, &menu, &[WHEEL_DOWN], 0));
        assert!(!nav_only(&cfg, &menu, &[WHEEL_DOWN], 1));
    }

    #[test]
    fn raw_scroll_keeps_fast_and_fractional_reports_and_follows_the_menu() {
        use crate::config::Config;
        let cfg = Config::parse(include_str!("../../../config/truekeys.ini")).0;
        let menu = cfg.chain("menu", false);
        assert_eq!(page_motion(&cfg, &menu, 0), None);
        assert_eq!(page_motion(&cfg, &menu, -8 * 120), Some(1024.));
        assert_eq!(page_motion(&cfg, &menu, 30), Some(-32.));
        assert_eq!(page_motion(&cfg, &menu, -30), Some(32.));
        let custom = "[native]\nI = GAME_MENU_UP\nK = GAME_MENU_DOWN\n[menu : -]\nWheelUp = key:K\nWheelDown = key:F20\n";
        let cfg = Config::parse(custom).0;
        let menu = cfg.chain("menu", false);
        assert_eq!(page_motion(&cfg, &menu, 120), Some(128.));
        assert_eq!(page_motion(&cfg, &menu, -120), None);
    }

    #[test]
    fn fallback_reverses_now_and_loses_its_tail_on_contact_page_change_or_widget() {
        use crate::phone_touch::{Display, Output};
        let view = Display { id: 4, ..Default::default() };
        let wheel = |delta| Output { axis_motion: Some((4, delta)), ..Default::default() };
        for (d, stop) in [
            (Display { id: 8, ..view }, Output::default()),
            (Display { direct_scroll: true, ..view }, Output::default()),
            (view, Output { accept: true, ..Default::default() }),
        ] {
            let mut p = PhoneScroll::default();
            p.step(0, reads(&[MENU_Y, 0x1A9, 0x1AD, 0x1AE]));
            assert_eq!(p.axis_fallback(0, Some(view), &wheel(768.), 1.), alloc::vec![(MENU_Y, 1.)]);
            assert_eq!(p.axis_fallback(5, Some(view), &wheel(-32.), 1.), alloc::vec![(MENU_Y, -1.)]);
            assert!(p.axis_fallback(10, Some(d), &stop, 1.).is_empty());
            assert!(p.axis_fallback(11, Some(view), &Output::default(), 1.).is_empty());
        }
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
    fn inbox_drag_does_not_inherit_a_reader_axis() {
        // HF1 inbox and reply picker read all four. The scrollbar still moves
        // with the axis, but Enter opens the unchanged (possibly offscreen) row.
        for ids in [&[0x1C2, 0x1A9, 0x1AD, 0x1AE][..],
                    &[0x1C2, 0x1A9, 0x1AD, 0x1AE, 0x1B1, 0x1B2][..]] {
            let mut p = PhoneScroll::default();
            for t in (0..4000).step_by(17) {
                assert!(!p.step(t, |id, _| ids.contains(&id)), "unexpected reader at {t}");
                assert!(p.feed(t, false, 1.0).is_empty());
                assert!(p.feed(t, true, 1.0).is_empty());
            }
        }
    }

    #[test]
    fn pointer_lists_scroll_on_first_read_without_mutating_keyboard_or_drag_policy() {
        use crate::phone_touch::Display;
        let mut p = PhoneScroll::default();
        let view = Display { id: 5, ..Default::default() };
        let rows = reads(&[MENU_Y, 0x1A9, 0x1AD, 0x1AE]);
        assert!(p.viewport(0, Some(view), true, 0.5).is_empty());
        for now in [12, 222, 1012, 1550] {
            assert!(!p.step(now, &rows));
            assert_eq!(p.viewport(now, Some(view), false, 0.55), alloc::vec![(MENU_Y, 0.55)]);
            assert_eq!(p.viewport(now, Some(view), true, 0.5), alloc::vec![(MENU_Y, -0.5)]);
            assert!(p.feed(now, true, 1.).is_empty());
            assert!(p.viewport(now, None, true, 1.).is_empty());
            assert!(p.viewport(now, Some(view), false, 0.).is_empty());
            for d in [Display { grid: true, ..view }, Display { launcher: true, ..view },
                      Display { banner: true, ..view }, Display { amount: true, ..view }] {
                assert!(p.viewport(now, Some(d), false, 1.).is_empty());
            }
        }
        p.step(1600, reads(&[]));
        assert!(p.viewport(1600, Some(view), false, 1.).is_empty());
    }

    #[test]
    fn pointer_keeps_document_scroll_across_brief_menu_polls() {
        let mut p = PhoneScroll::default();
        let view = Some(crate::phone_touch::Display { document: true, id: 6, ..Default::default() });
        p.step(50, reads(&[0x1CF]));
        assert!(p.viewport(50, view, false, 1.).is_empty());
        p.step(1100, reads(&[0x1CF, MENU_Y, 0x189]));
        assert_eq!(p.viewport(1100, view, true, 0.25), alloc::vec![(0x1CF, -0.25)]);
    }

    #[test]
    fn opening_a_read_only_thread_does_not_require_closing_the_phone() {
        let mut p = PhoneScroll::default();
        let rows = reads(&[0x1C2, 0x1A9, 0x1AD, 0x1AE]);
        for t in (0..2000).step_by(16) { p.step(t, &rows); }
        assert!(!p.step(2010, &rows));
        // In a read-only thread both directions can still be polled.
        assert!(p.step(2026, reads(&[0x1C2, 0x1AD, 0x1AE])));
        assert_eq!(p.feed(2026, true, 0.4), alloc::vec![(0x1C2, -0.4)]);
        assert!(!p.step(2042, &rows));
        assert!(p.feed(2042, true, 1.0).is_empty());
    }

    #[test]
    fn row_detection_also_works_without_read_logging() {
        let mut p = PhoneScroll::default();
        for t in (0..1500).step_by(16) {
            assert!(!p.step(t, |id, _| {
                assert!(watches_action(id), "untracked action {id:#x}");
                [0x1C2, 0x1A9, 0x1AD, 0x1AE].contains(&id)
            }));
        }
    }

    #[test]
    fn a_document_and_partial_navigation_signals_keep_analog_scroll() {
        for ids in [&[0x1C2, 0x1A9, 0x1AE][..], &[0x1C2, 0x1A9, 0x1AD][..],
                    &[0x189, 0x1A9, 0x1AD, 0x1AE][..], &[0x1CF, 0x1A9, 0x1AD, 0x1AE][..]] {
            let mut p = PhoneScroll::default();
            for t in (0..2000).step_by(16) { p.step(t, |id, _| ids.contains(&id)); }
            assert_eq!(p.feed(2000, false, 0.75), alloc::vec![(ids[0], 0.75)]);
        }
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
    fn phone_scroll_actions_match_the_current_table() {
        let names = include_str!("../../../data/actions.tsv");
        let actions = ["FRONTEND_RIGHT_AXIS_Y", "GAME_MENU_RIGHT_AXIS_Y", "DOCUMENT_SCROLL",
            "GAME_MENU_RIGHT_STICK_UP", "GAME_MENU_RIGHT_STICK_DOWN",
            "GAME_MENU_ACCEPT", "GAME_MENU_UP", "GAME_MENU_DOWN"];
        let ids = FULL.iter().copied().chain(HALVES.iter().flat_map(|&(u, d)| [u, d])).chain(ROW_ACTIONS);
        assert_eq!(FULL.len() + 2 * HALVES.len() + ROW_ACTIONS.len(), actions.len());
        for (id, action) in ids.zip(actions) {
            assert!(watches_action(id));
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{action}")), "{line}");
        }
        assert!(!watches_action(0x007)); // LOOK_UD: the camera's, never the page's.
    }

    #[test]
    fn map_rotation_does_not_take_over_phone_scrolling() {
        let mut p = PhoneScroll::default();
        for t in (0..1200).step_by(16) {
            assert!(!p.step(t, reads(&[0x1A7])), "map rotation claimed a phone wheel");
        }
        assert!(p.feed(1200, true, 1.0).is_empty());
        assert!(!watches_action(0x1A7));
    }
}
