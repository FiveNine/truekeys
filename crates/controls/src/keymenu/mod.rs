//! The key page: a "Key Bindings" row in the pause menu that opens a page of the game's own
//! Settings rows, one per function, its key on the right. Accept on a row asks for a key with the
//! game's own alert; a key that is taken can be swapped; the choice goes into truekeys.ini and
//! counts at once.
//!
//! What is here has no game in it: what the page shows ([`groups`], [`Labels`]), the questions
//! ([`Ui`]) and what an answer does to the file ([`Driver`]). `game` puts it on the game's screen,
//! `pause` adds the row, `crate::rebind` moves a function to another key.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, AtomicU16, Ordering::{Acquire, Release}};

use crate::config::{key_code, key_name, Config, Mouse, WHEEL_DOWN, WHEEL_UP};
use crate::lang::{self, fill, text, Language};
use crate::rebind::{self, spare, table::ROWS, table::TABS, Plan};

#[cfg(not(test))]
mod game;
#[cfg(not(test))]
mod pause;
#[cfg(not(test))]
pub(crate) use pause::{kids, LABEL, TEXTS};
#[cfg(not(test))]
pub use game::{answer, buttons, capturing, clicks, install, set_capturing, shown, Clicks, UI};

// A write may fail after some calls already point at us. Until all required sites are
// installed, those callbacks must leave the game alone. The pause row is optional.
struct Registration(AtomicU8);

impl Registration {
    const SETTINGS: u8 = 1;
    const ROW: u8 = 2;

    const fn new() -> Self {
        Self(AtomicU8::new(0))
    }
    fn install(&self, page: impl FnOnce() -> Result<(), String>, row: impl FnOnce() -> Result<(), String>) -> Result<Option<String>, String> {
        page()?;
        let fallback = row().err();
        self.0.store(if fallback.is_some() { Self::SETTINGS } else { Self::ROW }, Release);
        Ok(fallback)
    }
    fn page(&self) -> bool {
        self.0.load(Acquire) >= Self::SETTINGS
    }
    fn row(&self) -> bool {
        self.0.load(Acquire) == Self::ROW
    }
}

#[cfg(not(test))]
static REGISTRATION: Registration = Registration::new();

/// The row in the pause menu, and the tab in Settings when that row can't be had.
pub const NAME: &str = "Key Bindings";

/// What a setting of the Mouse tab is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A number of the file shown as a whole percentage, from the first to the second.
    Percent(i32, i32),
    Switch,
    /// One of [`CHOICES`].
    Choice,
}

pub struct Setting {
    pub group: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    /// Its name in [mouse].
    pub name: &'static str,
    pub kind: Kind,
}

const fn setting(group: &'static str, label: &'static str, name: &'static str, kind: Kind, help: &'static str) -> Setting {
    Setting { group, label, help, name, kind }
}

/// The step of the percentages.
pub const STEP: i32 = 10;
/// What a [`Kind::Choice`] shows for 0, 1 and 2 (the numbers `Mouse::vehicle_auto_center` has).
pub const CHOICES: [&str; 3] = ["On", "Off", "Auto"];

pub const SETTINGS: &[Setting] = &[
    setting("Looking Around", "Mouse Sensitivity", "sensitivity", Kind::Percent(10, 400), "How fast the mouse turns the camera. 100 is normal."),
    setting("Looking Around", "While Aiming", "aim_sensitivity", Kind::Percent(10, 400), "How fast it is while you aim, compared to the rest. 100 is the same."),
    setting("Looking Around", "In Vehicles", "vehicle_sensitivity", Kind::Percent(10, 400), "How fast it is in vehicles, compared to the rest. 100 is the same."),
    setting("Looking Around", "Up and Down", "vertical_sensitivity", Kind::Percent(10, 400), "How fast it is up and down, compared to sideways. 100 is the same."),
    setting("Looking Around", "Slower With a Scope", "zoom_scale", Kind::Switch, "The more a scope zooms in, the slower the mouse turns."),
    setting("Looking Around", "Invert Up and Down", "invert_y", Kind::Switch, "Mouse forward looks down."),
    setting("Looking Around", "Camera Swings Back in Vehicles", "vehicle_auto_center", Kind::Choice, "On: the camera goes back behind the vehicle. Off: it stays where you left it. Auto: it goes back a moment after you let the mouse be."),
    setting("Menus and Games", "Weapon Wheel Sensitivity", "wheel_sensitivity", Kind::Percent(10, 400), "How far the mouse moves the pointer of the weapon wheel."),
    setting("Menus and Games", "Arcade Aiming", "arcade_aim_sensitivity", Kind::Percent(10, 400), "How fast you aim in the arcade's shooting games. The weapon wheel's sensitivity counts there too."),
    setting("Menus and Games", "Menu Pointer Speed", "menu_pointer_speed", Kind::Percent(10, 400), "How fast the pointer moves in menus."),
    setting("Menus and Games", "Keep the Cursor in the Window", "confine_cursor", Kind::Switch, "The mouse can't leave the game for another screen. Alt+Tab lets it go."),
];

/// A row of the page: a function of [`ROWS`], or past them a setting of [`SETTINGS`].
pub type Item = usize;
pub const ITEMS: usize = 256;
const _: () = assert!(ROWS.len() + SETTINGS.len() <= ITEMS);

pub fn setting_of(item: Item) -> Option<&'static Setting> {
    SETTINGS.get(item.checked_sub(ROWS.len())?)
}
pub fn label_of(item: Item) -> &'static str {
    setting_of(item).map_or_else(|| ROWS[item].name, |s| s.label)
}
pub fn help_of(item: Item) -> &'static str {
    match setting_of(item).map_or_else(|| ROWS[item].help, |s| s.help) {
        "" => "Click it, then press the key you want.",
        h => h,
    }
}

/// The tabs: the key ones, then the mouse's.
pub const MOUSE_TAB: usize = TABS.len();
pub fn tab_name(tab: usize) -> &'static str {
    TABS.get(tab).copied().unwrap_or("Mouse")
}

/// One tab of the page: its rows under their titles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub name: String,
    pub groups: Vec<(String, Vec<Item>)>,
}
impl Page {
    pub fn len(&self) -> usize {
        self.groups.iter().map(|g| g.1.len()).sum()
    }
}

/// The page's tabs, none with more than `room` rows: one each of [`tab_name`], or everything in one
/// go under [`NAME`] (`apart` false). What doesn't fit goes on a next tab ("Combat 2").
pub fn pages(apart: bool, room: usize) -> Vec<Page> {
    let mut out: Vec<Page> = Vec::new();
    let mut fill = |name: &str, groups: Vec<(String, Vec<Item>)>| {
        let mut n = 1;
        out.push(Page { name: name.to_string(), groups: Vec::new() });
        for (title, items) in groups {
            for some in items.chunks(room.max(1)) {
                if out.last().is_some_and(|p| !p.groups.is_empty() && p.len() + some.len() > room) {
                    n += 1;
                    out.push(Page { name: format!("{name} {n}"), groups: Vec::new() });
                }
                if let Some(p) = out.last_mut() {
                    p.groups.push((title.clone(), some.to_vec()));
                }
            }
        }
    };
    if apart {
        for t in 0..=MOUSE_TAB {
            fill(tab_name(t), groups(Some(t)));
        }
    } else {
        fill(NAME, groups(None));
    }
    out
}

/// A tab's rows under their titles; `None`: everything, for a page of one tab.
fn groups(tab: Option<usize>) -> Vec<(String, Vec<Item>)> {
    let all = (0..ROWS.len()).map(|i| (usize::from(ROWS[i].tab), ROWS[i].group, i));
    let all = all.chain((0..SETTINGS.len()).map(|i| (MOUSE_TAB, SETTINGS[i].group, ROWS.len() + i)));
    let mut out: Vec<(String, Vec<Item>)> = Vec::new();
    for (at, group, item) in all.filter(|a| tab.is_none_or(|t| t == a.0)) {
        let title = if tab.is_some() { group.to_string() } else { format!("{}: {group}", tab_name(at)) };
        match out.last_mut().filter(|g| g.0 == title) {
            Some(g) => g.1.push(item),
            None => out.push((title, alloc::vec![item])),
        }
    }
    out
}

/// Use the host's keycap spelling for both the rows and the swap question.
/// The key kept by the page and written to the file is still the original VK.
pub fn page_label(cfg: &Config, key: u16, sign: impl Fn(u16) -> u32) -> String {
    key_label(cfg.prompt_key(key), sign)
}

/// What a key is called on the player's keyboard. `sign`: what the key types there (0: nothing).
pub fn key_label(key: u16, sign: impl Fn(u16) -> u32) -> String {
    let words = match key {
        0x01 => "Left Mouse Button",
        0x02 => "Right Mouse Button",
        0x04 => "Middle Mouse Button",
        0x05 => "Mouse Button 4",
        0x06 => "Mouse Button 5",
        WHEEL_UP => "Mouse Wheel Up",
        WHEEL_DOWN => "Mouse Wheel Down",
        0x14 => "Caps Lock",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x25 => "Left Arrow",
        0x26 => "Up Arrow",
        0x27 => "Right Arrow",
        0x28 => "Down Arrow",
        0x6A => "Numpad *",
        0x6B => "Numpad +",
        0x6D => "Numpad -",
        0x6E => "Numpad .",
        0x6F => "Numpad /",
        0xA0 => "Left Shift",
        0xA1 => "Right Shift",
        0xA2 => "Left Ctrl",
        0xA3 => "Right Ctrl",
        0xA4 => "Left Alt",
        0xA5 => "Right Alt",
        0x60..=0x69 => return format!("Numpad {}", key - 0x60),
        0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => {
            // The bit on top: a dead key (^ on a French keyboard).
            let c = char::from_u32(sign(key) & 0xFFFF).filter(|c| !c.is_control() && !c.is_whitespace());
            return match c {
                Some(c) => c.to_uppercase().collect(),
                None => us_sign(key).to_string(),
            };
        }
        _ => return key_name(key),
    };
    words.to_string()
}
fn us_sign(key: u16) -> &'static str {
    match key {
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC | 0xE2 => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => "Oem 8",
    }
}

/// The keys a row can take: every named one but the wheel (its notches are not held) and the mod's
/// spare keys. The left / right modifiers have their own codes.
pub fn candidates() -> impl Iterator<Item = u16> {
    (1u16..0xFF).filter(|&c| !spare(c) && key_code(&key_name(c)) == Some(c))
}

/// The first key pressed and possibly released between two samples. The
/// window thread publishes a single key only while the prompt is listening.
pub struct Tap(AtomicU16);

impl Tap {
    const LISTEN: u16 = u16::MAX;

    pub const fn new() -> Self {
        Self(AtomicU16::new(0))
    }

    pub fn listen(&self, ready: bool) {
        if ready {
            // Don't overwrite a press that arrived during the step.
            let _ = self.0.compare_exchange(0, Self::LISTEN, Release, Acquire);
        } else if self.0.load(Acquire) != 0 {
            self.0.store(0, Release);
        }
    }

    pub fn message(&self, msg: u32, w: usize, l: isize) {
        // WM_KEYDOWN and WM_SYSKEYDOWN only. Leave modifiers to the normal
        // sample so Alt+Tab and chords don't bind a modifier before focus loss.
        if !matches!(msg, 0x0100 | 0x0104) || l & (3 << 29) != 0 || self.0.load(Acquire) != Self::LISTEN {
            return;
        }
        let Ok(c @ 0x08..=0xFE) = u16::try_from(w) else { return };
        // Only named keys. Avoid allocating a key label on the window thread.
        if !matches!(c, 0xA0..=0xA5) && (matches!(c, 0x30..=0x39 | 0x41..=0x5A | 0x70..=0x7B)
            || crate::config::key_codes::KEYS.iter().any(|&(_, k)| c == k))
        {
            let _ = self.0.compare_exchange(Self::LISTEN, c, Release, Acquire);
        }
    }

    pub fn first(&self) -> Option<u16> {
        match self.0.load(Acquire) {
            0 | Self::LISTEN => None,
            c => Some(c),
        }
    }
}

/// A setting's value in `m`, as the page has it.
pub fn value_in(m: &Mouse, s: &Setting) -> i32 {
    let percent = |v: f32| (v * 100.0 + 0.5) as i32;
    match s.name {
        "sensitivity" => percent(m.sensitivity),
        "aim_sensitivity" => percent(m.aim_sensitivity),
        "vehicle_sensitivity" => percent(m.vehicle_sensitivity),
        "vertical_sensitivity" => percent(m.vertical_sensitivity),
        "wheel_sensitivity" => percent(m.wheel_sensitivity),
        "arcade_aim_sensitivity" => percent(m.arcade_aim_sensitivity),
        "menu_pointer_speed" => percent(m.menu_pointer_speed),
        "zoom_scale" => m.zoom_scale.into(),
        "invert_y" => m.invert_y.into(),
        "confine_cursor" => m.confine_cursor.into(),
        _ => m.vehicle_auto_center.into(),
    }
}
/// The same, as the file writes it.
pub fn value_text(s: &Setting, v: i32) -> String {
    match s.kind {
        Kind::Percent(..) if v % 100 == 0 => format!("{}.0", v / 100),
        Kind::Percent(..) if v % 10 == 0 => format!("{}.{}", v / 100, v % 100 / 10),
        Kind::Percent(..) => format!("{}.{:02}", v / 100, v % 100),
        Kind::Switch => (if v != 0 { "true" } else { "false" }).to_string(),
        Kind::Choice => ["on", "off", "auto"][v.clamp(0, 2) as usize].to_string(),
    }
}
/// The ends of a setting's row: a value the file has beyond them is kept.
pub fn ends(s: &Setting, v: i32) -> (i32, i32) {
    match s.kind {
        Kind::Percent(low, high) => (low.min(v), high.max(v)),
        Kind::Switch => (0, 1),
        Kind::Choice => (0, CHOICES.len() as i32 - 1),
    }
}

// --- the questions ---------------------------------------------------------------------------------

/// What an alert is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// This function's key is being asked for.
    Press(usize),
    Swap(Vec<(usize, u16)>),
    /// This function can't have the key pressed.
    Taken(usize),
    AllKeys,
    AllMouse,
    /// Something to read only.
    Told,
}

/// An alert of the game's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub about: About,
    pub title: &'static str,
    pub body: String,
    /// The buttons ("": not there).
    pub yes: &'static str,
    pub no: &'static str,
}

/// What the page wants done; the step does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Listen for this function's key.
    Listen(usize),
    /// This row back to its default.
    Restore(Item),
    Set(Item, i32),
    /// The page opened: the player may have another keyboard layout now.
    Opened,
}

/// What the page and the step tell each other.
#[derive(Default)]
pub struct Ui {
    /// To be shown next, in place of the one on screen.
    ask: Option<Ask>,
    /// The one on screen has to go.
    close: bool,
    /// On screen.
    shown: Option<About>,
    /// Answered with the mouse, still on screen.
    gone: bool,
    closed_at: Option<u64>,
    /// When an alert that isn't ours was last up, and when the player last said yes to one.
    other_at: Option<u64>,
    other_yes: Option<u64>,
    answers: Vec<(About, bool)>,
    /// The player pressed accept on the row with the focus.
    accept: bool,
    todo: Vec<Do>,
    /// When the screen last updated with our page on it.
    seen_at: Option<u64>,
    /// Lines for the log.
    pub notes: Vec<String>,
}

/// Which button of an alert the pointer is on: on its words, else on the key's picture beside them.
/// `at` the words' places (yes, no), `width` that of the screen they are measured in.
pub fn button_at(at: [Option<[f32; 4]>; 2], width: f32, px: f32, py: f32) -> Option<bool> {
    let on = |air: f32, side: bool| {
        let i = at.iter().position(|r| {
            r.is_some_and(|[x, y, w, h]| {
                // The picture is about as wide as the line is high.
                let left = if side { (3.0 * h).min(0.05 * width) } else { 0.0 };
                px >= x - left && px <= x + w + air * h && py >= y - air * h && py <= y + h + air * h
            })
        })?;
        Some(i == 0)
    };
    // One's picture may lie on the end of the other's words.
    on(0.0, false).or_else(|| on(0.5, true))
}

/// The game's alerts.
pub trait Alerts {
    fn show(&mut self, ask: &Ask) -> bool;
    fn close(&mut self);
}

/// The press that answered an alert is not for the row behind it.
const AFTER_ALERT_MS: u64 = 300;
/// The game sends "restore all" at most this long after the yes to its own question.
const GAME_YES_MS: u64 = 2_000;
/// The screen updates every frame: longer without one and the page is gone.
const GONE_MS: u64 = 250;

impl Ui {
    pub const fn new() -> Self {
        Ui { ask: None, close: false, shown: None, gone: false, closed_at: None, other_at: None, other_yes: None, answers: Vec::new(), accept: false, todo: Vec::new(), seen_at: None, notes: Vec::new() }
    }
    pub fn note(&mut self, l: String) {
        if self.notes.len() < 64 {
            self.notes.push(l);
        }
    }
    pub fn want(&mut self, d: Do) {
        if self.todo.len() < 64 {
            self.todo.push(d);
        }
    }
    fn ask(&mut self, ask: Ask) {
        self.ask = Some(ask);
        self.close = true;
    }
    fn hush(&mut self) {
        self.ask = None;
        self.close = true;
    }
    pub fn busy(&self) -> bool {
        self.ask.is_some() || self.shown.is_some()
    }
    /// A hidden page cannot listen, even if a click was waiting for its next update.
    pub fn lost_focus(&mut self) {
        self.seen_at = None;
        self.accept = false;
    }

    /// The page was on screen a moment ago.
    pub fn up(&self, now: u64) -> bool {
        self.seen_at.is_some_and(|t| now.saturating_sub(t) < GONE_MS)
    }

    /// One update of the screen with our page on it, `focus` the row that has the focus (None: not
    /// ours), `other` whether an alert that isn't ours is up. Returns a row whose choice goes on by one.
    pub fn screen(&mut self, now: u64, focus: Option<Item>, other: bool, alerts: &mut dyn Alerts) -> Option<Item> {
        self.seen_at = Some(now);
        if other {
            self.other_at = Some(now);
        }
        let close = core::mem::take(&mut self.close) && self.shown.take().is_some();
        if core::mem::take(&mut self.gone) || close {
            alerts.close();
            self.closed_at = Some(now);
        }
        if let Some(ask) = self.ask.take() {
            if alerts.show(&ask) {
                self.shown = Some(ask.about);
            } else {
                self.not_shown(ask);
            }
        }
        if !core::mem::take(&mut self.accept) || self.busy() || other {
            return None;
        }
        let item = focus?;
        match setting_of(item) {
            None => self.want(Do::Listen(item)),
            Some(s) if s.kind == Kind::Choice => return Some(item),
            // The game's own on/off rows and numbers take it themselves.
            Some(_) => {}
        }
        None
    }

    /// The alert didn't come up. The row still says "Press a key"; a question nobody saw is a no.
    pub fn not_shown(&mut self, ask: Ask) {
        self.note(format!("KEYMENU the alert \"{}\" could not be shown", ask.title));
        self.shown = None;
        if !matches!(ask.about, About::Press(_)) {
            self.answers.push((ask.about, false));
        }
    }

    /// A click on a button of the alert on screen: the screen's next update takes it down.
    pub fn clicked(&mut self, now: u64, yes: bool) {
        if self.shown.is_some() {
            self.answered(now, yes);
            self.gone = true;
        }
    }

    /// The player pressed a button of the alert on screen (which is down now).
    pub fn answered(&mut self, now: u64, yes: bool) {
        if let Some(about) = self.shown.take() {
            self.closed_at = Some(now);
            self.answers.push((about, yes));
        }
    }

    /// An alert that isn't ours is up, or was a moment ago: the presses are for it.
    fn other_up(&self, now: u64) -> bool {
        self.other_at.is_some_and(|t| now.saturating_sub(t) < AFTER_ALERT_MS)
    }

    /// The player pressed a button of an alert that isn't ours.
    pub fn other_answered(&mut self, now: u64, yes: bool) {
        self.other_at = Some(now);
        self.other_yes = yes.then_some(now);
    }

    /// Accept went down.
    fn accepted(&mut self, now: u64) {
        let just = self.closed_at.is_some_and(|t| now.saturating_sub(t) < AFTER_ALERT_MS);
        self.accept = self.up(now) && !self.busy() && !just && !self.other_up(now);
    }

    /// The screen opened (or opened again): nothing of the last time counts.
    pub fn opened(&mut self, alerts: &mut dyn Alerts) {
        if self.shown.is_some() || self.gone {
            alerts.close();
        }
        let notes = core::mem::take(&mut self.notes);
        *self = Ui { notes, todo: alloc::vec![Do::Opened], ..Ui::new() };
    }

    /// "Restore all" on one of our tabs. The game asks before it sends this: its yes is enough, a
    /// second question would only be in the way. Without one, ours comes first.
    pub fn restore_all(&mut self, now: u64, mouse: bool) {
        let asked = self.other_yes.take().is_some_and(|t| now.saturating_sub(t) < GAME_YES_MS);
        if self.busy() {
            return;
        }
        if asked {
            self.answers.push((if mouse { About::AllMouse } else { About::AllKeys }, true));
            return;
        }
        let (about, title, body, yes) = if mouse {
            (About::AllMouse, "Restore the mouse settings?", "Every mouse setting of this page goes back to its default. Your keys stay as they are.", "Restore")
        } else {
            (About::AllKeys, "Restore every key?", "Every key of every tab goes back to its default, for the keyboard you use. Your mouse settings stay as they are.", "Restore")
        };
        self.ask(Ask { about, title, body: text(body).into_owned(), yes, no: "Cancel" });
    }
}

// --- the key ---------------------------------------------------------------------------------------

/// Waiting for the player's key: everything must be let go first, then the first key counts, and
/// the wait ends when that one is let go (the menu behind must not see it).
#[derive(Default)]
pub struct Wait {
    row: Option<usize>,
    since: u64,
    armed: bool,
    heard: Option<(u16, u64)>,
    /// The answer came: the game still gets nothing until then.
    quiet_until: Option<u64>,
    /// The press that answered a question is not let go yet (since when).
    letting_go: Option<u64>,
}

const ESC: u16 = 0x1B;
/// No key for this long: as Esc.
const GIVE_UP_MS: u64 = 15_000;
/// A key still down after this long counts as let go.
const HELD_MS: u64 = 1_500;
/// The game gets nothing for this long after the answer: its actions keep the last presses with
/// their times, and an Esc just let go would still close the menu.
const QUIET_MS: u64 = 500;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Key(usize, u16),
    Cancelled(usize),
}

impl Wait {
    pub fn start(&mut self, row: usize, now: u64) {
        *self = Wait { row: Some(row), since: now, ..Wait::default() };
    }
    fn stop(&mut self, now: u64) {
        self.row = None;
        self.quiet_until = Some(now + QUIET_MS);
    }
    /// A question was answered: that press is not for the menu behind it either.
    fn answered(&mut self, now: u64) {
        self.letting_go = Some(now);
    }
    /// Waiting, or in the quiet time after: the game gets no key.
    pub fn on(&mut self, now: u64) -> bool {
        self.quiet_until = self.quiet_until.filter(|&t| now < t);
        self.row.is_some() || self.letting_go.is_some() || self.quiet_until.is_some()
    }
    pub fn row(&self) -> Option<usize> {
        self.row
    }
    /// One step: `down` a key that is down now, if any (the one heard, while it still is); `wheel`
    /// the notches since the last one.
    pub fn step(&mut self, down: &dyn Fn(Option<u16>) -> Option<u16>, wheel: i32, now: u64) -> Option<Outcome> {
        if let Some(at) = self.letting_go {
            if down(None).is_none() || now.saturating_sub(at) >= HELD_MS {
                self.letting_go = None;
                self.quiet_until = Some(now + QUIET_MS);
            }
        }
        let row = self.row?;
        if let Some((key, at)) = self.heard {
            if down(Some(key)).is_some() && now.saturating_sub(at) < HELD_MS {
                return None;
            }
            self.stop(now);
            return Some(if key == ESC { Outcome::Cancelled(row) } else { Outcome::Key(row, key) });
        }
        if now.saturating_sub(self.since) > GIVE_UP_MS {
            self.stop(now);
            return Some(Outcome::Cancelled(row));
        }
        match down(None) {
            None if self.armed && wheel != 0 => {
                self.stop(now);
                return Some(Outcome::Key(row, if wheel > 0 { WHEEL_UP } else { WHEEL_DOWN }));
            }
            None => self.armed = true,
            Some(key) if self.armed => self.heard = Some((key, now)),
            Some(_) => {}
        }
        None
    }
}

// --- the file --------------------------------------------------------------------------------------

/// A new text for truekeys.ini.
#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub text: String,
    /// For the log.
    pub what: String,
    /// The file as it was is worth keeping.
    pub keep_old: bool,
}

/// What the page shows of the file.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Labels {
    /// The keys' names; "Press a key" for the one asked for.
    pub keys: Vec<String>,
    pub settings: Vec<i32>,
    /// Per item: not its default.
    pub changed: Vec<bool>,
}

/// The step's side of the page.
#[derive(Default)]
pub struct Driver {
    wait: Wait,
    text: String,
    mouse: Mouse,
    /// The stock file for the player's keyboard, and its keys and mouse settings.
    stock: String,
    stock_keys: Vec<Option<u16>>,
    stock_mouse: Mouse,
    letters: [u8; 26],
    keys: Vec<Option<u16>>,
    /// Settings on their way into the file, and since when nothing more came.
    pending: Vec<(Item, i32)>,
    pending_at: u64,
    /// Pending clicks, answers and slider values belonged to the previous document.
    reloaded: bool,
    accept_was: bool,
    /// [`Driver::labels`] may be other ones now.
    new: bool,
}

/// The file is written once a slider stopped for this long.
const SETTLE_MS: u64 = 350;

/// The stock truekeys.ini, for the defaults.
const STOCK: &str = include_str!("../../../../config/truekeys.ini");

impl Driver {
    /// The file as it was just read. `letters`: the letters of the player's keyboard
    /// ([`rebind::letters`]).
    pub fn loaded(&mut self, text: &str, mouse: &Mouse, letters: [u8; 26]) {
        self.reloaded |= !self.stock.is_empty() && self.text != text;
        self.text = text.to_string();
        self.mouse = mouse.clone();
        self.keys = rebind::keys(text);
        self.layout(letters);
    }
    /// A timestamp and file length can survive an external edit. Legacy text remains
    /// readable, but the page can only save a file it decoded byte for byte.
    pub fn matches_file(&self, bytes: &[u8]) -> bool {
        !bytes.contains(&0) && bytes == self.text.as_bytes()
    }

    fn layout(&mut self, letters: [u8; 26]) {
        if self.stock.is_empty() || letters != self.letters {
            self.letters = letters;
            self.stock = rebind::stock_for(STOCK, &letters);
            self.stock_keys = rebind::keys(&self.stock);
            self.stock_mouse = Config::parse(STOCK).0.mouse;
        }
    }

    fn value(&self, i: usize) -> i32 {
        let item = ROWS.len() + i;
        self.pending.iter().find(|p| p.0 == item).map_or_else(|| value_in(&self.mouse, &SETTINGS[i]), |p| p.1)
    }

    /// What the page shows now.
    pub fn labels(&self, name: &dyn Fn(u16) -> String) -> Labels {
        let waiting = self.wait.row();
        let settings: Vec<i32> = (0..SETTINGS.len()).map(|i| self.value(i)).collect();
        Labels {
            keys: self.keys.iter().enumerate().map(|(i, k)| match k {
                _ if waiting == Some(i) => "Press a key".to_string(),
                Some(k) => name(*k),
                None => "Not set".to_string(),
            }).collect(),
            changed: self.keys.iter().zip(&self.stock_keys).map(|(a, b)| a != b)
                .chain(settings.iter().zip(SETTINGS).map(|(v, s)| *v != value_in(&self.stock_mouse, s)))
                .collect(),
            settings,
        }
    }

    /// The page may have something new to show.
    pub fn take_new(&mut self) -> bool {
        core::mem::take(&mut self.new)
    }

    /// The game gets no key now: the player's next one is for the page.
    pub fn capturing(&mut self, now: u64) -> bool {
        self.wait.on(now)
    }

    pub fn listens_for_taps(&self, ui: &Ui, now: u64) -> bool {
        self.wait.armed && self.wait.heard.is_none() && ui.up(now)
            && self.wait.row.is_some_and(|r| ui.shown == Some(About::Press(r)))
    }

    /// `row` on `key`, or the question that comes first.
    fn put(&mut self, ui: &mut Ui, row: usize, key: u16, name: &dyn Fn(u16) -> String) -> Option<Change> {
        match rebind::plan(&self.text, &self.stock_keys, row, key) {
            Plan::Same => ui.hush(),
            Plan::Taken(by) => ui.ask(Ask {
                about: About::Taken(row),
                title: "This key can't be used here",
                body: fill("{0} is used by {1}. Do you want to choose another key for \"{2}\"?", &[&text(&name(key)), &text(&by), &shown_name(row, None)]),
                yes: "Choose Another Key",
                no: "Cancel",
            }),
            Plan::Move(m) if m.len() == 1 => {
                ui.hush();
                return Some(self.moved(&m));
            }
            Plan::Move(m) => {
                let old = self.keys[row];
                let on = |k: u16| {
                    let names: Vec<String> = m.iter().filter(|x| x.1 == k).map(|x| shown_name(x.0, Some(row))).collect();
                    list(&names)
                };
                let back = m.iter().find(|x| x.1 != key).map(|x| x.1).or(old).unwrap_or(key);
                ui.ask(Ask {
                    about: About::Swap(m.clone()),
                    title: "Swap the two keys?",
                    body: fill("{0} is already used. If you swap: {0} is for {1}, and {2} is for {3}.", &[&text(&name(key)), &on(key), &text(&name(back)), &on(back)]),
                    yes: "Swap",
                    no: "Cancel",
                });
            }
        }
        None
    }
    fn moved(&self, moves: &[(usize, u16)]) -> Change {
        let what: Vec<String> = moves.iter().map(|&(r, k)| format!("{} -> {}", full_name(r, None), key_name(k))).collect();
        Change { text: rebind::apply(&self.text, &self.stock, moves), what: what.join(", "), keep_old: false }
    }
    fn with(&self, values: impl Iterator<Item = (Item, i32)>) -> Change {
        let mut text = self.text.clone();
        let mut what = Vec::new();
        for (item, v) in values {
            let Some(s) = setting_of(item) else { continue };
            let v = value_text(s, v);
            text = rebind::with_mouse(&text, s.name, &v);
            what.push(format!("{} = {v}", s.name));
        }
        Change { text, what: what.join(", "), keep_old: false }
    }

    /// One frame, as [`Driver::frame`], noting whether the page has to show something else.
    #[allow(clippy::too_many_arguments)]
    pub fn step(&mut self, ui: &mut Ui, now: u64, accept: bool, down: &dyn Fn(Option<u16>) -> Option<u16>, wheel: i32, letters: &dyn Fn() -> [u8; 26], name: &dyn Fn(u16) -> String) -> Option<Change> {
        if core::mem::take(&mut self.reloaded)
            && (ui.busy() || !ui.answers.is_empty() || ui.todo.iter().any(|d| !matches!(d, Do::Opened))
                || !self.pending.is_empty() || self.wait.row.is_some())
        {
            self.wait.stop(now);
            self.pending.clear();
            self.new = true;
            ui.todo.clear();
            ui.answers.clear();
            ui.accept = false;
            ui.ask(Ask {
                about: About::Told,
                title: "Bindings changed",
                body: text("Another program changed truekeys.ini. Review the new bindings and try your change again.").into_owned(),
                yes: "OK",
                no: "",
            });
            return None;
        }
        let was = (self.wait.row, self.pending.len(), self.letters);
        let change = self.frame(ui, now, accept, down, wheel, letters, name);
        self.new |= was != (self.wait.row, self.pending.len(), self.letters);
        change
    }

    /// One frame. `accept`: the accept key (or the click on a row) is down. A returned change is
    /// written by the caller, who then calls [`Driver::written`] (and reads the file again).
    #[allow(clippy::too_many_arguments)]
    fn frame(&mut self, ui: &mut Ui, now: u64, accept: bool, down: &dyn Fn(Option<u16>) -> Option<u16>, wheel: i32, letters: &dyn Fn() -> [u8; 26], name: &dyn Fn(u16) -> String) -> Option<Change> {
        if accept && !self.accept_was && self.wait.row.is_none() {
            ui.accepted(now);
        }
        self.accept_was = accept;
        for d in core::mem::take(&mut ui.todo) {
            match d {
                Do::Opened => {
                    // A question from the time before is over: its alert is gone.
                    if self.wait.row.is_some() {
                        self.wait.stop(now);
                    }
                    self.layout(letters());
                }
                Do::Listen(row) => self.listen(ui, row, now, name),
                Do::Set(item, v) => {
                    self.pending.retain(|p| p.0 != item);
                    self.pending.push((item, v));
                    self.pending_at = now;
                }
                Do::Restore(item) => match setting_of(item) {
                    Some(s) => {
                        self.pending.retain(|p| p.0 != item);
                        self.pending.push((item, value_in(&self.stock_mouse, s)));
                        self.pending_at = now;
                    }
                    None if ui.busy() => {}
                    None => {
                        let change = match self.stock_keys.get(item).copied().flatten() {
                            Some(key) => self.put(ui, item, key, name),
                            // It ships without a key.
                            None => rebind::cleared(&self.text, item).filter(|t| *t != self.text)
                                .map(|text| Change { text, what: format!("{} -> no key", full_name(item, None)), keep_old: false }),
                        };
                        if change.is_some() {
                            return change;
                        }
                    }
                },
            }
        }
        for (about, yes) in core::mem::take(&mut ui.answers) {
            ui.note(format!("KEYMENU answer: {}", if yes { "yes" } else { "no" }));
            self.wait.answered(now);
            match about {
                About::Swap(m) if yes => return Some(self.moved(&m)),
                About::Taken(row) if yes => self.listen(ui, row, now, name),
                About::AllKeys if yes => {
                    let text = rebind::restored(&self.text, &self.stock);
                    return Some(Change { text, what: "every key as it ships".to_string(), keep_old: true });
                }
                About::AllMouse if yes => {
                    self.pending.clear();
                    let mut change = self.with(SETTINGS.iter().enumerate().map(|(i, s)| (ROWS.len() + i, value_in(&self.stock_mouse, s))));
                    change.keep_old = true;
                    return Some(change);
                }
                // Its alert has no buttons, but another mod may take it down.
                About::Press(_) => self.wait.stop(now),
                _ => {}
            }
        }
        // Losing the foreground or the page is not a release of the key we heard.
        // Check after processing Listen, before sampling any key or wheel notch.
        // Nor can a key be asked for under an alert that isn't ours: the player sees only that one.
        if self.wait.row.is_some() && (!ui.up(now) || ui.other_up(now)) {
            self.wait.stop(now);
            ui.hush();
        }
        match self.wait.step(down, wheel, now) {
            Some(Outcome::Cancelled(row)) => {
                ui.note(format!("KEYMENU {}: no key chosen", full_name(row, None)));
                ui.hush();
            }
            Some(Outcome::Key(row, key)) => return self.put(ui, row, key, name),
            None => {}
        }
        if !self.pending.is_empty() && now.saturating_sub(self.pending_at) >= SETTLE_MS {
            let pending = core::mem::take(&mut self.pending);
            return Some(self.with(pending.into_iter()));
        }
        None
    }

    fn listen(&mut self, ui: &mut Ui, row: usize, now: u64, name: &dyn Fn(u16) -> String) {
        self.wait.start(row, now);
        let has = match self.keys.get(row).copied().flatten() {
            Some(k) => fill("It is on {0} now.", &[&text(&name(k))]),
            None => text("It has no key now.").into_owned(),
        };
        ui.ask(Ask {
            about: About::Press(row),
            title: "Press the key you want",
            body: fill("For \"{0}\". {1} The mouse buttons and the wheel work too. Press Esc to cancel.", &[&shown_name(row, None), &has]),
            yes: "",
            no: "",
        });
    }

    /// The change needs the game closed: nothing of it was saved, so no swap is half done.
    pub fn refused(&mut self, ui: &mut Ui) {
        ui.ask(Ask {
            about: About::Told,
            title: "This needs the game closed",
            body: text("Nothing was changed. Close the game and make this change in the Bindings tab of the truekeys app.").into_owned(),
            yes: "OK",
            no: "",
        });
    }

    pub fn rebuilding(&mut self, ui: &mut Ui) {
        ui.ask(Ask {
            about: About::Told,
            title: "Controls are updating",
            body: text("Nothing was saved. Try again in a moment.").into_owned(),
            yes: "OK",
            no: "",
        });
    }

    /// Whether a change could be written.
    pub fn written(&mut self, ui: &mut Ui, change: &Change, ok: bool) {
        if ok {
            // Loading our own change must keep a pending edit to another row.
            self.text.clone_from(&change.text);
        } else {
            ui.ask(Ask {
                about: About::Told,
                title: "Nothing was changed",
                body: text("Could not save truekeys.ini. Check write access, UTF-8 encoding and changes in other programs.").into_owned(),
                yes: "OK",
                no: "",
            });
        }
    }
}

/// A function's name, with its tab where another one is called the same (or when it is on another
/// tab than `beside`). For the log: in English.
fn full_name(row: usize, beside: Option<usize>) -> String {
    name_in(Language::English, row, beside)
}
/// The same for the player.
fn shown_name(row: usize, beside: Option<usize>) -> String {
    name_in(lang::current(), row, beside)
}
fn name_in(language: Language, row: usize, beside: Option<usize>) -> String {
    let r = &ROWS[row];
    let twin = ROWS.iter().filter(|o| o.name == r.name).count() > 1;
    if twin || beside.is_some_and(|b| ROWS[b].tab != r.tab) {
        format!("{} ({})", language.text(r.name), language.text(tab_name(usize::from(r.tab))))
    } else {
        language.text(r.name).into_owned()
    }
}
/// "A", "A and B", "A, B and 3 more".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => fill("{0} and {1}", &[a, b]),
        [a, b, c] => fill("{0}, {1} and {2}", &[a, b, c]),
        [a, b, rest @ ..] => fill("{0}, {1} and {2} more", &[a, b, &rest.len().to_string()]),
    }
}

/// The file as text. One that isn't UTF-8 (Notepad's ANSI: accents in comments) is read as Latin-1,
/// for display only. Saving requires the original UTF-8 bytes (see Driver::matches_file).
pub fn file_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect())
}

/// The key the game takes as accept in menus.
pub fn accept_key(keybind: &[(String, u16)]) -> Option<u16> {
    keybind.iter().find(|(a, k)| a == "FRONTEND_ACCEPT" && !spare(*k)).map(|k| k.1)
}

#[cfg(test)]
mod tests;
