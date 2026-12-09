//! The trigger pressure meter's picture, as the meter movie draws it (tools/build_meter_movie.py):
//! one filled polygon set per line, `colour,alpha,M,x,y,x,y,...,M,...` in stage pixels of a
//! 1920 x 1080 stage. Pure: everything here is laid out from the level and the key's name.
//!
//! The panel: across the middle, near the top. A dark box with an accent edge, "TRIGGER
//! PRESSURE" and the level in percent on top, the bar (marks at a quarter, half, three quarters)
//! and how to use it underneath.

use alloc::string::String;
use core::fmt::Write;

use crate::meter_font::GLYPHS;

const X: f32 = 680.0;
const Y: f32 = 118.0;
const W: f32 = 560.0;
const H: f32 = 132.0;
const PAD: f32 = 28.0;

const BACK: u32 = 0x101216;
const EDGE: u32 = 0xFABA2C;
const TRACK: u32 = 0x2C303A;
const TEXT: u32 = 0xF0F0F0;
const DIM: u32 = 0xA5AAB4;

/// The picture for `level` (0..1) and the pressure key `key` (as the bindings file names it).
pub fn spec(level: f32, key: &str) -> String {
    let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 1.0 };
    let mut s = String::new();
    rect(&mut s, BACK, 0.86, X, Y, X + W, Y + H);
    rect(&mut s, EDGE, 1.0, X, Y, X + 6.0, Y + H);
    text(&mut s, TEXT, 1.0, "TRIGGER PRESSURE", X + PAD, Y + 46.0, 26.0, Align::Left);
    let mut pct = String::new();
    let _ = write!(pct, "{}%", (level * 100.0 + 0.5) as u32);
    text(&mut s, EDGE, 1.0, &pct, X + W - PAD, Y + 48.0, 34.0, Align::Right);
    let (bx0, bx1, by0, by1) = (X + PAD, X + W - PAD, Y + 64.0, Y + 88.0);
    rect(&mut s, TRACK, 1.0, bx0, by0, bx1, by1);
    let fx = bx0 + (bx1 - bx0) * level;
    if fx > bx0 + 0.5 {
        rect(&mut s, EDGE, 1.0, bx0, by0, fx, by1);
    }
    for q in [0.25f32, 0.5, 0.75] {
        let x = bx0 + (bx1 - bx0) * q;
        rect(&mut s, BACK, 1.0, x - 1.5, by0, x + 1.5, by1);
    }
    let mut hint = String::from("MOUSE UP / DOWN - TAP ");
    hint.push_str(&key_label(key));
    hint.push_str(" TO OPEN / CLOSE");
    text(&mut s, DIM, 1.0, &hint, X + PAD, Y + 116.0, 17.0, Align::Left);
    s
}

/// A key's name as a player says it, in capitals (LAlt -> ALT).
pub fn key_label(key: &str) -> String {
    let k = match key {
        "" => "Alt",
        "LAlt" | "RAlt" | "LCtrl" | "RCtrl" | "LShift" | "RShift" => &key[1..],
        k => k,
    };
    k.to_uppercase()
}

fn start(s: &mut String, colour: u32, alpha: f32) {
    if !s.is_empty() {
        s.push('\n');
    }
    let _ = write!(s, "{colour},{alpha:.2}");
}

fn point(s: &mut String, x: f32, y: f32) {
    let _ = write!(s, ",{x:.1},{y:.1}");
}

fn rect(s: &mut String, colour: u32, alpha: f32, x0: f32, y0: f32, x1: f32, y1: f32) {
    start(s, colour, alpha);
    s.push_str(",M");
    for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        point(s, x, y);
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
}

fn glyph(c: char) -> Option<(i16, &'static [&'static [(i16, i16)]])> {
    GLYPHS.iter().find(|g| g.0 == c).map(|g| (g.1, g.2))
}

const SPACE: f32 = 320.0;
const TRACKING: f32 = 30.0;

/// Width of `t` at `size` pixels per em.
fn width(t: &str, size: f32) -> f32 {
    let units: f32 = t.chars().map(|c| glyph(c).map_or(SPACE, |g| f32::from(g.0)) + TRACKING).sum();
    (units - TRACKING).max(0.0) * size / 1000.0
}

/// `t` (capitals, digits, % + / -; anything else is a space) on `baseline`, one polygon set.
fn text(s: &mut String, colour: u32, alpha: f32, t: &str, x: f32, baseline: f32, size: f32, align: Align) {
    let k = size / 1000.0;
    let mut pen = match align {
        Align::Left => x,
        Align::Right => x - width(t, size),
    };
    start(s, colour, alpha);
    for c in t.chars() {
        match glyph(c) {
            Some((adv, contours)) => {
                for c in contours {
                    s.push_str(",M");
                    for &(gx, gy) in c.iter() {
                        point(s, pen + f32::from(gx) * k, baseline - f32::from(gy) * k);
                    }
                }
                pen += (f32::from(adv) + TRACKING) * k;
            }
            None => pen += (SPACE + TRACKING) * k,
        }
    }
}

/// A press of the pressure key shorter than this, without moving the mouse much, is a tap: it
/// opens the meter (or closes it when it was open). Longer is a hold: the meter is open only while
/// the key is down.
pub const TAP_MS: u64 = 300;
/// Mouse counts (up / down) a press may move and still be a tap.
pub const TAP_SLOP: i32 = 40;

/// The pressure key: tap to open / close the meter, hold to adjust while held.
#[derive(Clone, Copy, Default)]
pub struct Toggle {
    /// Opened by a tap: the meter stays open until the next tap (or a menu / losing focus).
    pub latched: bool,
    down_at: Option<u64>,
    moved: i32,
    was_latched: bool,
}

impl Toggle {
    /// One tick: `key` held now, `live` (in game, focused, no menu), `dy` the mouse counts taken
    /// this tick. Returns whether the meter is open (has the mouse, is on screen).
    pub fn step(&mut self, key: bool, live: bool, now: u64, dy: i32) -> bool {
        if !live {
            *self = Toggle::default();
            return false;
        }
        match (key, self.down_at) {
            (true, None) => {
                self.down_at = Some(now);
                self.moved = 0;
                self.was_latched = self.latched;
            }
            (true, Some(_)) => self.moved = self.moved.saturating_add(dy.abs()),
            (false, Some(at)) => {
                self.down_at = None;
                let tap = now.saturating_sub(at) < TAP_MS && self.moved <= TAP_SLOP;
                self.latched = tap && !self.was_latched;
            }
            (false, None) => {}
        }
        key || self.latched
    }
}

/// How far the meter must come down from its high point before turning back up counts as the
/// bottom of a rep.
pub const REP_DROP: f32 = 0.15;
/// How far back up from the low point counts as turning around.
pub const REP_TURN: f32 = 0.04;
/// How long the trigger buttons are let go for the game at a turn (a new press after it).
pub const REPRESS_MS: u64 = 120;

/// The bottom of a rep: the meter came down at least REP_DROP and then turned back up by REP_TURN.
/// The held trigger buttons are let go for the game for REPRESS_MS there, so the way up is a new
/// press (the gym counts a rep from a press, and lowers the weight well before 0%).
#[derive(Clone, Copy)]
pub struct Repress {
    peak: f32,
    low: f32,
    until: u64,
}

impl Default for Repress {
    fn default() -> Self {
        Repress { peak: 1.0, low: 1.0, until: 0 }
    }
}

impl Repress {
    /// One tick at `level`: (the trigger buttons are let go right now, i.e. within REPRESS_MS of a
    /// turn; this tick is a turn).
    pub fn step(&mut self, level: f32, now: u64) -> (bool, bool) {
        let mut turned = false;
        if level > self.peak && self.peak - self.low < REP_DROP {
            // Still going up (or never came down far): the high point moves with it.
            self.peak = level;
            self.low = level;
        } else if level < self.low {
            self.low = level;
        } else if self.peak - self.low >= REP_DROP && level - self.low >= REP_TURN {
            turned = true;
            self.until = now + REPRESS_MS;
            self.peak = level;
            self.low = level;
        }
        (now < self.until, turned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn letters_are_all_there() {
        for c in "TRIGGER PRESSURE MOUSE UP / DOWN - TAP ALT TO OPEN / CLOSE 0123456789%".chars().filter(|&c| c != ' ') {
            let (adv, contours) = glyph(c).unwrap_or_else(|| panic!("no letter {c}"));
            assert!(adv > 0 && !contours.is_empty(), "{c}");
        }
    }

    #[test]
    fn the_picture() {
        let s = spec(0.64, "LAlt");
        let lines: Vec<&str> = s.lines().collect();
        // Box, edge, title, value, track, fill, three marks, hint.
        assert_eq!(lines.len(), 10, "{s}");
        for l in &lines {
            let p: Vec<&str> = l.split(',').collect();
            assert!(p.len() >= 4 && p[2] == "M", "{l}");
            assert!(p[0].parse::<u32>().is_ok() && p[1].parse::<f32>().is_ok(), "{l}");
            // Pairs after each M.
            let mut j = 2;
            while j + 1 < p.len() {
                if p[j] == "M" {
                    j += 3;
                } else {
                    assert!(p[j].parse::<f32>().is_ok() && p[j + 1].parse::<f32>().is_ok(), "{l}");
                    j += 2;
                }
            }
            assert_eq!(j, p.len(), "{l}");
        }
        // The fill reaches 64% of the track.
        let fill: Vec<f32> = lines[5].split(',').skip(3).map(|v| v.parse().unwrap()).collect();
        let track: Vec<f32> = lines[4].split(',').skip(3).map(|v| v.parse().unwrap()).collect();
        let frac = (fill[2] - fill[0]) / (track[2] - track[0]);
        assert!((frac - 0.64).abs() < 0.01, "{frac}");
        // Empty: no fill line.
        assert_eq!(spec(0.0, "LAlt").lines().count(), 9);
        assert!(spec(0.0, "LAlt").len() < 40_000);
    }

    #[test]
    fn tap_latches_hold_does_not() {
        let mut t = Toggle::default();
        // Tap: open after the release, stays open.
        assert!(t.step(true, true, 0, 0));
        assert!(t.step(false, true, 100, 0));
        assert!(t.step(false, true, 5000, 0));
        // Second tap closes it.
        assert!(t.step(true, true, 6000, 0));
        assert!(!t.step(false, true, 6100, 0));
        // Hold: open while held, closed after.
        assert!(t.step(true, true, 7000, 0));
        assert!(t.step(true, true, 7600, 0));
        assert!(!t.step(false, true, 7700, 0));
        // A short press that moves the mouse is a hold.
        assert!(t.step(true, true, 8000, 0));
        assert!(t.step(true, true, 8100, 200));
        assert!(!t.step(false, true, 8200, 0));
        // A hold while latched closes it too.
        t.step(true, true, 9000, 0);
        assert!(t.step(false, true, 9100, 0));
        t.step(true, true, 9500, 0);
        assert!(!t.step(false, true, 10500, 0));
        // A menu / focus loss closes it.
        t.step(true, true, 11000, 0);
        t.step(false, true, 11100, 0);
        assert!(!t.step(false, false, 11200, 0));
        assert!(!t.step(false, true, 11300, 0));
    }

    #[test]
    fn a_rep_turn_lets_go_briefly() {
        let mut r = Repress::default();
        let mut t = 0;
        let mut step = |r: &mut Repress, level: f32| {
            t += 16;
            r.step(level, t)
        };
        // Down from 100% to 6%: nothing yet.
        for i in 0..=47 {
            assert_eq!(step(&mut r, 1.0 - i as f32 * 0.02), (false, false));
        }
        // Back up past the turn: let go now, for REPRESS_MS.
        assert_eq!(step(&mut r, 0.08), (false, false));
        assert_eq!(step(&mut r, 0.11), (true, true));
        assert_eq!(step(&mut r, 0.14), (true, false));
        for _ in 0..10 {
            step(&mut r, 0.2);
        }
        assert_eq!(step(&mut r, 0.3), (false, false));
        // Small wobbles (less than REP_DROP down) don't count.
        let mut r = Repress::default();
        for l in [0.95, 0.9, 0.92, 0.88, 0.93, 0.9] {
            assert_eq!(step(&mut r, l).1, false, "{l}");
        }
        // Down, up, and on up to the top: one turn, at the bottom.
        let mut r = Repress::default();
        let turns = [0.9, 0.7, 0.5, 0.3, 0.35, 0.6, 0.9, 0.95, 1.0].iter().filter(|&&l| step(&mut r, l).1).count();
        assert_eq!(turns, 1);
    }

    #[test]
    fn key_labels() {
        assert_eq!(key_label("LAlt"), "ALT");
        assert_eq!(key_label("Mouse4"), "MOUSE4");
        assert_eq!(key_label(""), "ALT");
    }

    #[test]
    fn text_stays_in_the_box() {
        assert!(width("MOUSE UP / DOWN - TAP ALT TO OPEN / CLOSE", 17.0) < W - 2.0 * PAD);
        assert!(width("TRIGGER PRESSURE", 26.0) + width("100%", 34.0) + 20.0 < W - 2.0 * PAD);
    }
}

#[cfg(test)]
mod dump {
    /// `METER_DUMP=<file> cargo test ... dump_spec`: writes a picture spec for a preview.
    #[test]
    fn dump_spec() {
        extern crate std;
        if let Ok(p) = std::env::var("METER_DUMP") {
            std::fs::write(p, super::spec(0.64, "LAlt")).unwrap();
        }
    }
}
