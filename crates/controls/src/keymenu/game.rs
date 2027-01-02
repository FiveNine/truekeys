//! The key page on the game's Settings screen.
//!
//! Every hook is on a call to one of the game's functions (or on a table that holds one), never on
//! the function itself, so a mod that hooks the function's start (Extras Menu, through VISE) keeps
//! working: the game's function is still the one called behind ours.
//!
//! The rows are the game's own: made by its row maker from one of its settings (whatever tab has a
//! usable one), then pointed at our value. The way the rows, lists and alerts are built is from
//! Extras Menu (Vausito).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

use host::hooks::{redirect_with_tail_jumps, CallSite};
use host::lock::Lock;

use super::REGISTRATION;
use crate::lang::{self, Language};
use super::{ends, help_of, label_of, pages, pause, setting_of, Alerts, Ask, Do, Item, Kind, Labels, Page, Ui, CHOICES, ITEMS, SETTINGS, STEP};
use crate::peek::{r32, r64, r8};
use crate::rebind::table::ROWS;

// Functions the hooks stand in for.
const FILL_TABS: u32 = 0x023A_5590;
const FILL_ROWS: u32 = 0x0239_D470;
const UPDATE: u32 = 0x023A_5BF0;
const TEXT: u32 = 0x0375_D280;
const CHANGED: u32 = 0x023A_3420;
const RESTORE_ALL: u32 = 0x023A_6F10;
const RESTORE_ONE: u32 = 0x023A_70B0;
const ANSWERED: u32 = 0x0235_8620;
const TO_TEXT: u32 = 0x022E_AF80;
// Functions called.
const ADD_TAB: usize = 0x023A_5790;
const CLEAR_TABS: usize = 0x0599_9FC0;
const BIND_WITH: usize = 0x0078_7A40;
const BIND: usize = 0x0038_AB60;
const GROUP: usize = 0x0239_E120;
const GROUP_SHOWN: usize = 0x0239_C710;
const GROW: usize = 0x022B_E480;
const MAKE_ROW: usize = 0x023A_1050;
const ROWS_COUNT: usize = 0x0230_F020;
const ROWS_CHANGED: usize = 0x05A0_ECA0;
const TELL: usize = 0x0239_EEE0;
const TELL_NUMBER: usize = 0x023A_38E0;
const ALERTS: usize = 0x053D_54B0;
/// How many alerts are up (the game's own answer function reads it so).
const ALERTS_COUNT: usize = 0x14;
const COUNTED: usize = 0x0235_8645;
const SHOW_ALERT: usize = 0x0235_98B0;
const REMOVE_ALERT: usize = 0x0235_8900;
/// Their first bytes (the hooked ones are checked as calls).
pub(super) const STARTS: [(usize, [u8; 8]); 16] = [
    (ADD_TAB, [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57]),
    (CLEAR_TABS, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC]),
    (BIND_WITH, [0x48, 0x8B, 0x05, 0x61, 0xD3, 0x69, 0x09, 0xC3]),
    (BIND, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48]),
    (GROUP, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48]),
    (GROUP_SHOWN, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48]),
    (GROW, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC]),
    (MAKE_ROW, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48]),
    (ROWS_COUNT, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x89]),
    (ROWS_CHANGED, [0xE9, 0x0B, 0x00, 0x00, 0x00, 0xCC, 0xCC, 0xCC]),
    (TELL, [0x48, 0x83, 0xEC, 0x38, 0x4C, 0x89, 0xC0, 0x4C]),
    (TELL_NUMBER, [0x48, 0x83, 0xEC, 0x38, 0x4C, 0x89, 0xC0, 0x4C]),
    (ALERTS, [0x48, 0x8B, 0x05, 0x41, 0xF9, 0xA4, 0x04, 0xC3]),
    (SHOW_ALERT, [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57]),
    (REMOVE_ALERT, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48]),
    (COUNTED, [0x8B, 0x46, 0x14, 0x48, 0x85, 0xC0, 0x74, 0x16]),
];

// The screen: its tabs and the current one, the rows and the tab they are for, the row with the
// focus (counted over all of the tab's rows), "show the rows again".
const TABS: usize = 0xED8;
const TABS_ARRAY: usize = 0xEF8;
const TAB_KEY: usize = 0x30;
const BOUND: usize = 0xE00;
const CURRENT: usize = 0x1B6C;

pub(super) const ROWS_TAB: usize = 0x1234;
pub(super) const FOCUS: usize = 0x1B70;
pub(super) const REDRAW_ROWS: usize = 0x1B8C;
const CURRENT_KEY: u32 = 0xB565_DA65;
/// The game's Gameplay tab, and what the game makes it with.
const GAMEPLAY: u32 = 0x8555_6C49;
const TAB_TOKEN: u32 = 0x1723_E64B;
const TAB_STYLE: u32 = 0xE4DF_46D5;
/// The game's tabs our rows are learned from: Display first.
const LEARN_FROM: [u32; 5] = [0x8CB1_18F1, 0xBD09_C566, 0xE1FA_E40B, 0xB2A8_1841, GAMEPLAY];
/// Our tabs: this one and the next numbers.
const OUR_TAB: u32 = 0x544B_4B40;
const MOST_TABS: usize = 64;
/// Where the game keeps the rows of its Settings: how many there can be. A few stay free.
const ROW_POOL: usize = 0x0752_77B8;
const POOL_ROOM: usize = 0x0C;
const POOL_SPARE: usize = 2;

// The rows of a tab: its groups (0x20 bytes each: room, count, the rows).
const GROUPS_COUNT: usize = 0x21C;
const GROUPS: usize = 0x220;
const COUNT_AT: usize = 0x228;
// A row, by its table (12 functions): on/off, whole number, number.
const IS_SWITCH: usize = 0x061C_AE80;
const IS_INT: usize = 0x061C_ACA0;
const IS_FLOAT: usize = 0x061C_AE20;
const FUNCTIONS: usize = 12;
// Read the value, is it shown, show it again, (the second part's table), a value was written.
const READ: usize = 7;
const VISIBLE: usize = 8;
const SHOW: usize = 9;
/// Where the table of a row's second part starts.
const PART: usize = 10;
const WRITTEN: usize = 11;
/// The look of the game's lists, and the names a row's parts are shown under.
const LIST_LOOK: u32 = 0xE870_16BD;
const LIST_WORDS: u32 = 0xFF1C_2A78;
const NOT_DEFAULT: u32 = 0x654F_7DF1;
const ENABLED: u32 = 0x769B_5CD3;
const VALUE: u32 = 0xF4E5_3011;
const ALONG: u32 = 0x3DBC_F2F4;
const LENGTH: u32 = 0x3790_F4F2;

const PRESSED_A: u32 = 0xBECD_815A;
const PRESSED_B: u32 = 0x946F_81F8;
/// The picture behind most of the game's own alerts (without one the page is white, like its text).
const ALERT_ART: u32 = 0x9E28_94F1;

static BASE: AtomicUsize = AtomicUsize::new(0);
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// The rows on screen have to read their values again.
static REDRAW: AtomicBool = AtomicBool::new(false);
/// What the page and the step tell each other. Never held while the game's code runs.
pub static UI: Lock<Ui> = Lock::new(Ui::new());

/// Each item's value, where its row reads and writes it: a key's name as a number ([`WORDS`]), an
/// on/off row's byte, a list's place; [`REALS`]: the same for the game's real-number rows.
#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU32 = AtomicU32::new(0);
static VALUES: [AtomicU32; ITEMS] = [ZERO; ITEMS];
static REALS: [AtomicU32; ITEMS] = [ZERO; ITEMS];
#[allow(clippy::declare_interior_mutable_const)]
const NO: AtomicBool = AtomicBool::new(false);
static NOT_DEFAULTS: [AtomicBool; ITEMS] = [NO; ITEMS];
/// The item of the row with the focus, and when that was seen (host milliseconds).
static FOCUS_ITEM: AtomicUsize = AtomicUsize::new(0);
static FOCUS_AT: AtomicU64 = AtomicU64::new(0);
/// The items of the rows on screen, in order.
static SHOWN: Lock<Vec<Item>> = Lock::new(Vec::new());

pub(super) fn base() -> usize {
    BASE.load(core::sync::atomic::Ordering::Acquire)
}
pub(super) unsafe fn f<T: Copy>(rva: usize) -> T {
    let at = base() + rva;
    core::mem::transmute_copy(&at)
}
pub(super) fn note(l: String) {
    UI.lock().note(l);
}
fn now() -> u64 {
    host::sys::now_ms()
}

// --- texts -----------------------------------------------------------------------------------------

/// Our texts, in English: number `TEXTS_FROM + n` is the n-th. They are never freed, the game keeps
/// pointers.
const TEXTS_FROM: u32 = 0x544B_0000;
/// In a list row the n-th text is the number `WORDS + n` (the game asks for a number's word).
const WORDS: u32 = 0x0070_0000;
static TEXTS: Lock<Vec<Text>> = Lock::new(Vec::new());

struct Text {
    words: Box<str>,
    /// As each language shows it (ends with a 0), once the game has asked for it.
    shown: [Option<&'static [u8]>; Language::COUNT],
}
impl Text {
    fn shown(&mut self, language: Language) -> &'static [u8] {
        *self.shown[language as usize].get_or_insert_with(|| {
            let mut b: Vec<u8> = language.text(&self.words).bytes().filter(|&c| c != 0).collect();
            b.push(0);
            Box::leak(b.into_boxed_slice())
        })
    }
}

/// The text's place (the same words, the same place).
fn place(words: &str) -> u32 {
    let mut texts = TEXTS.lock();
    let known = texts.iter().position(|t| &*t.words == words);
    let at = known.unwrap_or_else(|| {
        texts.push(Text { words: words.into(), shown: [None; Language::COUNT] });
        texts.len() - 1
    });
    at as u32
}
/// The text's number for the game.
pub(super) fn text(words: &str) -> u32 {
    TEXTS_FROM + place(words)
}

unsafe extern "system" fn on_text(table: *mut c_void, hash: u32, exact: u8, r9: usize) -> *const u8 {
    if REGISTRATION.page() && hash & 0xFFFF_0000 == TEXTS_FROM {
        if let Some(t) = TEXTS.lock().get_mut((hash & 0xFFFF) as usize) {
            return t.shown(lang::current()).as_ptr();
        }
    }
    let stock: unsafe extern "system" fn(*mut c_void, u32, u8, usize) -> *const u8 = f(TEXT as usize);
    stock(table, hash, exact, r9)
}

/// A list of words of the game's: what [`TO_TEXT`] looks a number up in.
#[repr(C)]
struct WordList {
    table: usize,
    unused: u64,
    has_other: u8,
    pad: [u8; 3],
    /// The text for a number that isn't in the list.
    other: u32,
    count: u32,
    pad2: u32,
    list: usize,
}

type ToText = unsafe extern "system" fn(*const c_void, *mut c_void, u64, u32, *mut c_void, *const u32, u64, u8, *mut c_void);

/// The word for a number of a list row. For one of ours the game does the work on an empty list
/// whose word for "not in the list" is ours.
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn on_to_text(list: *const c_void, to: *mut c_void, size: u64, kind: u32, rule: *mut c_void, from: *const u32, from_size: u64, from_kind: u8, from_rule: *mut c_void) {
    let stock: ToText = f(TO_TEXT as usize);
    if REGISTRATION.page() && from_size == 4 && !from.is_null() {
        let n = r32(from as usize).wrapping_sub(WORDS);
        if n < 0x1_0000 && (n as usize) < TEXTS.lock().len() {
            let ours = WordList { table: r64(list as usize), unused: 0, has_other: 1, pad: [0; 3], other: TEXTS_FROM + n, count: 0, pad2: 0, list: 0 };
            return stock((&raw const ours).cast(), to, size, kind, rule, from, from_size, from_kind, from_rule);
        }
    }
    stock(list, to, size, kind, rule, from, from_size, from_kind, from_rule);
}

// --- alerts ----------------------------------------------------------------------------------------

/// The alert of ours on screen (the game's number for it).
static ALERT: Lock<u64> = Lock::new(0);
/// Its two buttons' texts, yes in the high half (0: it has none, or there is no alert).
static BUTTONS: AtomicU64 = AtomicU64::new(0);

struct GameAlerts;

impl Alerts for GameAlerts {
    fn show(&mut self, ask: &Ask) -> bool {
        #[repr(C)]
        struct Buttons {
            text: [u32; 5],
            hold: u8,
            pad: [u8; 3],
        }
        let button = |words: &str| if words.is_empty() { 0 } else { text(words) };
        let buttons = Buttons { text: [button(ask.yes), button(ask.no), 0, 0, 0], hold: 0, pad: [0; 3] };
        let mut body: Vec<u8> = ask.body.bytes().filter(|&c| c != 0).collect();
        body.push(0);
        // SAFETY: the game's functions, checked at install, on the game's own alerts.
        unsafe {
            let alerts: unsafe extern "system" fn() -> usize = f(ALERTS);
            let all = alerts();
            if all == 0 {
                return false;
            }
            let show: unsafe extern "system" fn(usize, u32, *const u8, *const Buttons, u8, u32) -> u64 = f(SHOW_ALERT);
            let handle = show(all, text(ask.title), body.as_ptr(), &buttons, 0, ALERT_ART);
            *ALERT.lock() = handle;
            let both = buttons.text[0] != 0 && buttons.text[1] != 0 && handle != 0;
            BUTTONS.store(if both { u64::from(buttons.text[0]) << 32 | u64::from(buttons.text[1]) } else { 0 }, Relaxed);
            handle != 0
        }
    }
    fn close(&mut self) {
        let handle = core::mem::take(&mut *ALERT.lock());
        BUTTONS.store(0, Relaxed);
        if handle == 0 {
            return;
        }
        // SAFETY: as above; a number no alert has is nothing to remove.
        unsafe {
            let alerts: unsafe extern "system" fn() -> usize = f(ALERTS);
            let all = alerts();
            if all != 0 {
                let remove: unsafe extern "system" fn(usize, u64) = f(REMOVE_ALERT);
                remove(all, handle);
            }
        }
    }
}

/// [`Ui::screen`] with the game's alerts. The alert calls run the game's code, so they are only
/// noted while the lock is held and made after it.
#[derive(Default)]
struct Later {
    close: bool,
    show: Option<Ask>,
}
impl Alerts for Later {
    fn show(&mut self, ask: &Ask) -> bool {
        self.show = Some(ask.clone());
        true
    }
    fn close(&mut self) {
        self.close = true;
    }
}
impl Later {
    fn run(self) {
        if self.close {
            GameAlerts.close();
        }
        if let Some(ask) = self.show {
            if !GameAlerts.show(&ask) {
                UI.lock().not_shown(ask);
            }
        }
    }
}

unsafe extern "system" fn on_answered(alerts: usize, about: usize) {
    let stock: unsafe extern "system" fn(usize, usize) = f(ANSWERED as usize);
    if !REGISTRATION.page() {
        return stock(alerts, about);
    }
    let (handle, button) = (r64(about + 8) as u64, r32(about + 0x10));
    let mine = *ALERT.lock();
    let ours = mine != 0 && mine == handle;
    let pressed = button == PRESSED_A || button == PRESSED_B;
    if pressed && !ours {
        // First: what the game does with the answer may be our "restore all".
        UI.lock().other_answered(now(), button == PRESSED_A);
    }
    stock(alerts, about);
    if pressed && ours {
        // The game leaves an alert with a text of the asker's up (its byte +0x54 is 0): who asked
        // takes it down.
        GameAlerts.close();
        UI.lock().answered(now(), button == PRESSED_A);
    }
}

/// An alert that isn't ours is up. Only their number is read: the list itself is under a lock.
fn other_alert() -> bool {
    // SAFETY: the game's function, checked at install; the object lives as long as the game.
    let all = unsafe {
        let alerts: unsafe extern "system" fn() -> usize = f(ALERTS);
        alerts()
    };
    all != 0 && r32(all + ALERTS_COUNT) > u32::from(*ALERT.lock() != 0)
}

/// The texts of the two buttons of our alert on screen: yes, no. The mouse has only those then.
pub fn buttons() -> Option<[u32; 2]> {
    let both = BUTTONS.load(Relaxed);
    // The page updates behind its alert: without that both are gone.
    (both != 0 && UI.try_lock().is_none_or(|ui| ui.up(now()))).then_some([(both >> 32) as u32, both as u32])
}
/// A click on one of them.
pub fn answer(yes: bool) {
    UI.lock().clicked(now(), yes);
}

// --- rows ------------------------------------------------------------------------------------------

/// What one of the game's rows is bound to: a setting of the game (whose rules our row follows: is
/// it shown, can it be used) and where its value is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Ref {
    setting: usize,
    kind: usize,
    value: usize,
}
#[derive(Default)]
struct Models {
    on_off: Option<Ref>,
    /// The row's table and what it is bound to: a whole number's when the game has one.
    number: Option<(usize, Ref)>,
}

/// Looks through the rows the game just made.
fn learn(rows: usize, m: &mut Models) {
    let (count, groups) = (r32(rows + GROUPS_COUNT) as usize, r64(rows + GROUPS));
    if groups == 0 || count > 512 {
        return;
    }
    for g in (0..count).map(|i| groups + i * 0x20) {
        let (count, list) = (r32(g + 4) as usize, r64(g + 8));
        if list == 0 || count > 512 {
            continue;
        }
        for w in (0..count).map(|i| r64(list + 8 * i)).filter(|&w| w != 0) {
            // Shown and usable, or ours would be neither.
            if r8(w + 0x38) != 0 || r8(w + 0x3A) != 0 {
                continue;
            }
            let bound = Ref { setting: r64(w + 0x40), kind: r64(w + 0x48), value: 0 };
            match r64(w).wrapping_sub(base()) {
                IS_SWITCH if r8(w + 0x6A) != 0 && m.on_off.is_none() => m.on_off = Some(bound),
                vt @ IS_INT if m.number.is_none_or(|n| n.0 == IS_FLOAT) => m.number = Some((vt, bound)),
                vt @ IS_FLOAT if m.number.is_none() => m.number = Some((vt, bound)),
                _ => {}
            }
        }
    }
}

/// The item whose value is at `at`.
fn item_at(at: usize) -> Option<Item> {
    [VALUES.as_ptr() as usize, REALS.as_ptr() as usize]
        .into_iter()
        .map(|from| at.wrapping_sub(from))
        .find(|&d| d < 4 * ITEMS && d % 4 == 0)
        .map(|d| d / 4)
}
fn item_of(row: usize) -> Option<Item> {
    item_at(r64(row + 0x50))
}
fn value(item: Item) -> u32 {
    VALUES[item].load(Relaxed)
}

/// The rows' tables, once they are made: the game's own with some functions of ours.
struct Tables {
    ours: [[usize; FUNCTIONS]; 4],
    /// The game's "show again" of the first three.
    show: [usize; 3],
}
static TABLES: AtomicUsize = AtomicUsize::new(0);
const SWITCH_TABLE: usize = 0;
const INT_TABLE: usize = 1;
const FLOAT_TABLE: usize = 2;
const LIST_TABLE: usize = 3;

fn tables() -> &'static Tables {
    let at = TABLES.load(Relaxed);
    if at != 0 {
        // SAFETY: set below, never freed.
        return unsafe { &*(at as *const Tables) };
    }
    let stock = |rva: usize| -> [usize; FUNCTIONS] {
        // SAFETY: tables in the image's read-only data.
        core::array::from_fn(|i| unsafe { ((base() + rva + 8 * i) as *const usize).read() })
    };
    let mut ours = [stock(IS_SWITCH), stock(IS_INT), stock(IS_FLOAT), stock(IS_INT)];
    let show = [ours[0][SHOW], ours[1][SHOW], ours[2][SHOW]];
    ours[SWITCH_TABLE][SHOW] = show_again::<SWITCH_TABLE> as *const () as usize;
    ours[INT_TABLE][SHOW] = show_again::<INT_TABLE> as *const () as usize;
    ours[FLOAT_TABLE][SHOW] = show_again::<FLOAT_TABLE> as *const () as usize;
    // Nothing is read from the setting we learned from, and a value goes to us.
    ours[LIST_TABLE][READ] = list_read as *const () as usize;
    ours[LIST_TABLE][SHOW] = list_show as *const () as usize;
    ours[LIST_TABLE][WRITTEN] = list_written as *const () as usize;
    let made = Box::leak(Box::new(Tables { ours, show }));
    TABLES.store(made as *const Tables as usize, Relaxed);
    made
}

unsafe fn tell_default(row: usize, item: Item, to: usize) {
    let tell: unsafe extern "system" fn(usize, u8, usize, u32) = f(TELL);
    tell(row + 0x3A, NOT_DEFAULTS[item].load(Relaxed).into(), to, NOT_DEFAULT);
}
/// The game's own, then whether the value is the default (that lights "Restore default"): it would
/// compare with the default of the setting we learned from.
unsafe extern "system" fn show_again<const K: usize>(row: usize, to: usize) {
    let stock: unsafe extern "system" fn(usize, usize) = core::mem::transmute(tables().show[K]);
    stock(row, to);
    if let Some(item) = item_of(row) {
        tell_default(row, item, to);
    }
}
unsafe extern "system" fn list_read(_: usize) {}
unsafe extern "system" fn list_show(row: usize, to: usize) {
    let Some(item) = item_of(row) else { return };
    let (v, low, high) = list_numbers(item);
    let flag: unsafe extern "system" fn(usize, u8, usize, u32) = f(TELL);
    let number: unsafe extern "system" fn(usize, u32, usize, u32) = f(TELL_NUMBER);
    ((row + 0x6C) as *mut u32).write_unaligned(low);
    ((row + 0x70) as *mut u32).write_unaligned(high);
    tell_default(row, item, to);
    flag(row + 0x39, (r8(row + 0x38) != 1).into(), to, ENABLED);
    number(row + 0x68, v, to, VALUE);
    number(row + 0x78, v - low, to, ALONG);
    number(row + 0x7C, high - low, to, LENGTH);
}
/// The player moved a list: only the ones with a choice do anything.
unsafe extern "system" fn list_written(part: usize) {
    let row = part - 0x60;
    let Some(item) = item_of(row) else { return };
    if setting_of(item).is_some() {
        let v = r32(row + 0x68).wrapping_sub(WORDS);
        changed_to(item, v as i32);
    } else {
        ((row + 0x68) as *mut u32).write_unaligned(value(item));
    }
}
/// A list row's number and its ends: a key has one word, a choice goes through [`CHOICES`] (the
/// first texts there are).
fn list_numbers(item: Item) -> (u32, u32, u32) {
    let v = value(item);
    if setting_of(item).is_some() { (WORDS + v, WORDS, WORDS + CHOICES.len() as u32 - 1) } else { (v, v, v) }
}

/// A setting has a new value from its row.
fn changed_to(item: Item, v: i32) {
    let Some(s) = setting_of(item) else { return };
    let (low, high) = ends(s, v);
    let v = v.clamp(low, high);
    VALUES[item].store(v as u32, Relaxed);
    REALS[item].store((v as f32).to_bits(), Relaxed);
    UI.lock().want(Do::Set(item, v));
    REDRAW.store(true, Relaxed);
}

unsafe extern "system" fn on_changed(at: usize) {
    let Some(item) = item_at(at).filter(|_| REGISTRATION.page()) else {
        let stock: unsafe extern "system" fn(usize) = f(CHANGED as usize);
        return stock(at);
    };
    let real = at.wrapping_sub(REALS.as_ptr() as usize) < 4 * ITEMS;
    let v = if real { (f32::from_bits(REALS[item].load(Relaxed)) + 0.5) as i32 } else { value(item) as i32 };
    let v = if setting_of(item).is_some_and(|s| s.kind == Kind::Switch) { i32::from(v & 0xFF != 0) } else { v };
    changed_to(item, v);
}

/// Adds the item's row to group `g`. `order`: the first row has the highest.
unsafe fn add_row(g: usize, m: &Models, item: Item, order: u32) -> bool {
    let kind = setting_of(item).map(|s| s.kind);
    let (vt, mut bound) = match kind {
        Some(Kind::Switch) => match m.on_off {
            Some(r) => (IS_SWITCH, r),
            None => return false,
        },
        _ => match m.number {
            Some(n) => n,
            None => return false,
        },
    };
    let real = vt == IS_FLOAT && matches!(kind, Some(Kind::Percent(..)));
    bound.value = if real { REALS[item].as_ptr() as usize } else { VALUES[item].as_ptr() as usize };
    let make: unsafe extern "system" fn(*const Ref) -> usize = f(MAKE_ROW);
    let w = make(&bound);
    // Never a row bound to a value of the game's.
    if w == 0 || r64(w) != base() + vt || r64(w + 0x50) != bound.value {
        return false;
    }
    let put = |at: usize, v: u32| ((w + at) as *mut u32).write_unaligned(v);
    // As the game does with a new row: read the value, then see whether it shows. The value read
    // is ours, whole or real as the row's kind has it; a list row's is set below.
    let table = r64(w);
    let read: unsafe extern "system" fn(usize) = core::mem::transmute(r64(table + 8 * READ));
    let visible: unsafe extern "system" fn(usize) -> u8 = core::mem::transmute(r64(table + 8 * VISIBLE));
    read(w);
    visible(w);
    put(0x18, order);
    put(0x1C, text(label_of(item)));
    put(0x20, text(help_of(item)));
    put(0x24, 0); // no side panel
    let ours = tables();
    match kind {
        Some(Kind::Switch) => (w as *mut usize).write_unaligned(ours.ours[SWITCH_TABLE].as_ptr() as usize),
        Some(Kind::Percent(..)) => {
            let s = setting_of(item).unwrap_or(&SETTINGS[0]);
            let v = value(item) as i32;
            let (low, high) = ends(s, v);
            // Value, lowest, highest, step, how far along, how long.
            let numbers = [v, low, high, STEP, v - low, high - low];
            for (i, n) in numbers.into_iter().enumerate() {
                put(0x68 + 4 * i, if real { (n as f32).to_bits() } else { n as u32 });
            }
            (w as *mut usize).write_unaligned(ours.ours[if real { FLOAT_TABLE } else { INT_TABLE }].as_ptr() as usize);
        }
        Some(Kind::Choice) | None => {
            let (v, low, high) = list_numbers(item);
            for (i, n) in [v, low, high, 1, v - low, high - low].into_iter().enumerate() {
                put(0x68 + 4 * i, n);
            }
            put(0x34, LIST_LOOK);
            put(0x58, LIST_WORDS);
            put(0x5C, 0);
            let table = ours.ours[LIST_TABLE].as_ptr() as usize;
            (w as *mut usize).write_unaligned(table);
            ((w + 0x60) as *mut usize).write_unaligned(table + 8 * PART);
        }
    }
    ((w + 0x3A) as *mut u8).write(NOT_DEFAULTS[item].load(Relaxed).into());
    let count = r32(g + 4);
    if count == r32(g) {
        let grow: unsafe extern "system" fn(usize, u32) = f(GROW);
        grow(g, (count + 4).max(count * 2));
    }
    let list = r64(g + 8);
    if list == 0 || count >= r32(g) {
        return false;
    }
    ((list + 8 * count as usize) as *mut usize).write_unaligned(w);
    ((g + 4) as *mut u32).write_unaligned(count + 1);
    true
}

/// The tabs of the page that is open.
static PAGES: Lock<Vec<Page>> = Lock::new(Vec::new());

/// Which of our tabs a number is.
fn our_tab(key: u32) -> Option<usize> {
    Some(key.wrapping_sub(OUR_TAB) as usize).filter(|&t| t < MOST_TABS)
}
/// How many rows a tab can have.
fn room() -> usize {
    match r32(r64(base() + ROW_POOL) + POOL_ROOM) as usize {
        0 => ITEMS,
        n => n.saturating_sub(POOL_SPARE).max(1),
    }
}

unsafe extern "system" fn on_fill_rows(rows: usize, tab: *const u32) {
    let stock: unsafe extern "system" fn(usize, *const u32) = f(FILL_ROWS as usize);
    let Some(ours) = (REGISTRATION.page() && !tab.is_null()).then(|| our_tab(tab.read_unaligned())).flatten() else {
        return stock(rows, tab);
    };
    // The game fills its own tabs first, to learn how its rows are made. Nothing is drawn between,
    // and filling the next one lets go of the last one's rows.
    let mut m = Models::default();
    for t in LEARN_FROM {
        if m.on_off.is_some() && m.number.is_some_and(|n| n.0 == IS_INT) {
            break;
        }
        stock(rows, &t);
        learn(rows, &mut m);
    }
    // Nothing of the game's matches our tab: this empties the list.
    stock(rows, tab);
    REDRAW.store(false, Relaxed);
    let group: unsafe extern "system" fn(usize, *const u32) -> usize = f(GROUP);
    let group_shown: unsafe extern "system" fn(usize) -> u32 = f(GROUP_SHOWN);
    let mut items = Vec::new();
    // The list's places: a title, its rows, a gap, and so on; no gap after the last one.
    let (mut places, mut all, mut missing) = (0, 0, 0);
    let page = PAGES.lock().get(ours).cloned();
    for (title, wanted) in page.map(|p| p.groups).unwrap_or_default() {
        let title = [text(&title), 0];
        let g = group(rows, title.as_ptr());
        if g == 0 {
            missing += wanted.len();
            continue;
        }
        for item in wanted {
            if add_row(g, &m, item, (ITEMS - items.len()) as u32) {
                items.push(item);
            } else {
                missing += 1;
            }
        }
        let n = group_shown(g);
        all += n;
        places += n + 2;
    }
    let count: unsafe extern "system" fn(usize, u32) = f(ROWS_COUNT);
    count(rows, u32::max(places, 1) - 1);
    let changed: unsafe extern "system" fn(usize, u32, u32) = f(ROWS_CHANGED);
    changed(rows + COUNT_AT, all, 0);
    if missing != 0 || all as usize != items.len() {
        note(format!("KEYMENU tab {ours}: {all} rows shown of {}, {missing} could not be made", items.len()));
    }
    *SHOWN.lock() = items;
}

/// The item of the row with the focus on `screen`, if the tab is ours.
fn focused(screen: usize) -> Option<Item> {
    our_tab(r32(screen + ROWS_TAB))?;
    SHOWN.lock().get(r32(screen + FOCUS) as usize).copied()
}

unsafe extern "system" fn on_update(screen: usize) {
    let stock: unsafe extern "system" fn(usize) = f(UPDATE as usize);
    stock(screen);
    if !REGISTRATION.page() || our_tab(r32(screen + ROWS_TAB)).is_none() {
        return;
    }
    let focus = focused(screen);
    if let Some(item) = focus {
        FOCUS_ITEM.store(item, Relaxed);
        FOCUS_AT.store(now(), Relaxed);
    }
    let mut later = Later::default();
    let other = other_alert();
    let next = UI.lock().screen(now(), focus, other, &mut later);
    later.run();
    if let Some(item) = next {
        changed_to(item, (value(item) as i32 + 1) % CHOICES.len() as i32);
    }
    if REDRAW.swap(false, Relaxed) {
        ((screen + REDRAW_ROWS) as *mut u8).write(1);
    }
}

unsafe extern "system" fn on_restore_one(screen: usize) {
    if !REGISTRATION.page() || our_tab(r32(screen + ROWS_TAB)).is_none() {
        let stock: unsafe extern "system" fn(usize) = f(RESTORE_ONE as usize);
        return stock(screen);
    }
    if let Some(item) = focused(screen) {
        UI.lock().want(Do::Restore(item));
    }
}
unsafe extern "system" fn on_restore_all(screen: usize) {
    if !REGISTRATION.page() || our_tab(r32(screen + ROWS_TAB)).is_none() {
        let stock: unsafe extern "system" fn(usize) = f(RESTORE_ALL as usize);
        return stock(screen);
    }
    let mouse = focused(screen).is_some_and(|i| setting_of(i).is_some());
    UI.lock().restore_all(now(), mouse);
}

// --- the screen ------------------------------------------------------------------------------------

/// The keys of the screen's tabs.
unsafe fn tabs(screen: usize) -> Vec<u32> {
    let count: unsafe extern "system" fn(usize) -> u32 = core::mem::transmute(r64(r64(screen + TABS) + 0x78));
    let array = r64(screen + TABS_ARRAY);
    (0..count(screen + TABS).min(32) as usize).map(|i| r32(r64(array + 8 * i) + TAB_KEY)).collect()
}
unsafe fn add_tab(screen: usize, key: u32, name: &str) {
    let add: unsafe extern "system" fn(usize, *const u32, u32, u32, u32) = f(ADD_TAB);
    add(screen, &key, TAB_TOKEN, text(name), TAB_STYLE);
}

unsafe extern "system" fn on_fill_tabs(screen: usize) {
    // First whatever it would be without us: the game's tabs, or another mod's.
    let stock: unsafe extern "system" fn(usize) = f(FILL_TABS as usize);
    stock(screen);
    if !REGISTRATION.page() {
        return;
    }
    let mut later = Later::default();
    UI.lock().opened(&mut later);
    later.run();
    let there = tabs(screen);
    let page = pause::has_focus();
    let how = if !there.contains(&GAMEPLAY) {
        "another mod's page"
    } else if !page && pause::has_row() {
        "the game's Settings"
    } else {
        if page {
            // As the game fills it, with our tabs in place of its own.
            let clear: unsafe extern "system" fn(usize) = f(CLEAR_TABS);
            clear(screen + TABS);
            let with: unsafe extern "system" fn() -> usize = f(BIND_WITH);
            let bind: unsafe extern "system" fn(usize, i32, usize, usize, *const u32) = f(BIND);
            bind(screen + CURRENT, -1, with(), screen + BOUND, &CURRENT_KEY);
        }
        let ours = pages(page, room());
        for (i, p) in ours.iter().enumerate().take(MOST_TABS) {
            if page || !there.contains(&(OUR_TAB + i as u32)) {
                add_tab(screen, OUR_TAB + i as u32, &p.name);
            }
        }
        *PAGES.lock() = ours;
        if page { "the key page" } else { "the game's Settings, with the keys as a tab (no row in the pause menu)" }
    };
    let (ours, room) = (PAGES.lock().len(), room());
    note(format!("KEYMENU opened: {how}; {ours} tab(s), room for {room} rows"));
}

/// Only expose the Settings page once its calls and tables are ready. A failed
/// pause-row registration still leaves the page available through Settings.
pub fn install(base: usize, size: usize) -> Result<&'static str, String> {
    BASE.store(base, core::sync::atomic::Ordering::Release);
    let fallback = REGISTRATION.install(|| install_settings(base, size), || pause::install(base, size))?;
    Ok(match fallback {
        None => "a row in the pause menu opens it",
        Some(e) => {
            note(format!("KEYMENU no row in the pause menu: {e}"));
            "a tab of the game's Settings"
        }
    })
}

fn install_settings(base: usize, size: usize) -> Result<(), String> {
    check(base, size, &STARTS)?;
    // The lists' words come first: their numbers go up by one.
    for (i, c) in CHOICES.iter().enumerate() {
        if place(c) != i as u32 {
            return Err("the texts are out of order".to_string());
        }
    }
    let to_text = [0x61A_E548usize, 0x61A_E648, 0x61B_1A18, 0x61B_1B18];
    for at in to_text {
        if at + 8 > size || r64(base + at) != base + TO_TEXT as usize {
            return Err(format!("table entry {at:#x} is not the supported build's"));
        }
    }
    tables();
    let call = |call_rva, original_rva, replacement| CallSite { call_rva, original_rva, replacement };
    let mut sites = alloc::vec![
        call(0x023A_551C, FILL_TABS, on_fill_tabs as *const c_void),
        call(0x0239_D3DE, FILL_ROWS, on_fill_rows as *const c_void),
        call(0x023A_CEB5, FILL_ROWS, on_fill_rows as *const c_void),
        call(0x023A_CF63, FILL_ROWS, on_fill_rows as *const c_void),
        call(0x0235_10E4, UPDATE, on_update as *const c_void),
        call(0x0131_D0B3, RESTORE_ALL, on_restore_all as *const c_void),
        call(0x0131_D0A3, RESTORE_ONE, on_restore_one as *const c_void),
        call(0x0235_0C98, RESTORE_ONE, on_restore_one as *const c_void),
        call(0x0235_860A, ANSWERED, on_answered as *const c_void),
        call(0x0237_C1DC, TO_TEXT, on_to_text as *const c_void),
    ];
    sites.extend([0x00B8_5D1D, 0x012B_7D28, 0x01CD_529F, 0x0375_E623].map(|s| call(s, TEXT, on_text as *const c_void)));
    let changed = [0x023A_3402, 0x023A_39A2, 0x023A_3CD6, 0x023A_4073, 0x023A_43F2, 0x023A_4723, 0x023A_4B62, 0x023A_5196];
    sites.extend(changed.map(|s| call(s, CHANGED, on_changed as *const c_void)));
    // SAFETY: each site is checked as the stock call first; the replacements call the stock functions.
    unsafe { redirect_with_tail_jumps(base, size, &sites, &[]) }?;
    for at in to_text {
        // SAFETY: an entry of a table of functions, checked above, for one with the same signature.
        if !unsafe { host::hook::write(base + at, &(on_to_text as *const () as usize).to_le_bytes()) } {
            return Err(format!("table entry {at:#x} could not be written"));
        }
    }
    Ok(())
}

/// The functions the game must have where we call them.
pub(super) fn check(base: usize, size: usize, starts: &[(usize, [u8; 8])]) -> Result<(), String> {
    for (at, bytes) in starts {
        // SAFETY: the mapped image.
        if at + 8 > size || unsafe { core::slice::from_raw_parts((base + at) as *const u8, 8) } != bytes {
            return Err(format!("function {at:#x} is not the supported build's"));
        }
    }
    Ok(())
}

/// Puts `labels` on the page.
pub fn shown(labels: &Labels) {
    if !REGISTRATION.page() {
        return;
    }
    let mut new = false;
    let keys = labels.keys.iter().map(|k| WORDS + place(k));
    let settings = labels.settings.iter().map(|&v| v as u32);
    for (item, v) in keys.chain(settings).enumerate().take(ITEMS) {
        new |= VALUES[item].swap(v, Relaxed) != v;
        if item >= ROWS.len() {
            REALS[item].store((v as f32).to_bits(), Relaxed);
        }
    }
    for (c, at) in labels.changed.iter().zip(&NOT_DEFAULTS) {
        new |= at.swap(*c, Relaxed) != *c;
    }
    if new {
        REDRAW.store(true, Relaxed);
    }
}

/// What a left click does on the row with the focus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Clicks {
    /// As on the game's own rows: `<` and `>`, or the bar.
    Game,
    /// Accept, but `<` and `>` work.
    Row,
    /// Accept wherever it lands.
    All,
}
pub fn clicks() -> Clicks {
    if !REGISTRATION.page() || now().saturating_sub(FOCUS_AT.load(Relaxed)) >= super::GONE_MS {
        return Clicks::Game;
    }
    match setting_of(FOCUS_ITEM.load(Relaxed)).map(|s| s.kind) {
        None => Clicks::All,
        Some(Kind::Percent(..)) => Clicks::Game,
        Some(_) => Clicks::Row,
    }
}
pub fn set_capturing(on: bool) {
    CAPTURING.store(on, Relaxed);
}
/// The next key is for the page: the game gets none.
pub fn capturing() -> bool {
    CAPTURING.load(Relaxed)
}
