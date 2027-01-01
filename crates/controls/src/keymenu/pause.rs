//! The key page's row in the pause menu: a copy of the Settings row, last in the list.
//!
//! The list comes from a layout source, a tree of nodes the game parses each time the menu opens.
//! Our copy goes into that source while it is parsed (at the two calls the array parser makes
//! before it walks the children, so after a mod that works at the parser's start, VISE, put its own
//! rows in), then the finished row gets our words. The copy opens the Settings screen by itself;
//! `game` fills it with our page when our row had the focus.
//!
//! What the list looks like and how a copy is made: VISE (MIT, github.com/ViceSDK) found it.

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use host::hooks::{redirect_with_tail_jumps, CallSite};

use super::game::{base, check, f, note, text};
use super::{NAME, REGISTRATION};
use crate::peek::{self, ptr, r32, r64, r8};

// Functions the hooks stand in for: how many children a node has, where the n-th thing of an array
// goes, "this tree of widgets is finished", a row's message.
const CHILDREN: u32 = 0x011C_C480;
const ELEMENT_AT: u32 = 0x0516_12C0;
const ATTACH: u32 = 0x057E_5AB0;
const MESSAGE: usize = 0x0059_1190;
/// The message function in the row's table.
const MESSAGE_SLOT: usize = ROW + 0x80;
// Functions called.
const ATTRIBUTE: usize = 0x0044_FDF0;
const COPY: usize = 0x0407_86E0;
const INSERT: usize = 0x04FB_59E0;
const AS_PANEL: usize = 0x0059_3240;
pub(super) const STARTS: [(usize, [u8; 8]); 4] = [
    (ATTRIBUTE, [0x48, 0x83, 0xC1, 0x08, 0xE9, 0x37, 0x35, 0xE3]),
    (COPY, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48]),
    (INSERT, [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x39]),
    (AS_PANEL, [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D]),
];

// A node of the source: its tag, its parent, the next one, its first child, its text (of a node
// that is only a value).
const TAG: usize = 0;
const FLAGS: usize = 0x1A;
const PARENT: usize = 0x28;
const NEXT: usize = 0x30;
const FIRST: usize = 0x48;
const BYTES: usize = 0x50;
const SIZE: usize = 0x58;
const ROOM: usize = 0x5C;
/// The game's rows: Map, Game, and so on, Settings the sixth. After the last row comes a hidden
/// panel.
const STOCK_ROWS: usize = 6;
const MOST: usize = 24;
const PANEL_TYPE: &[u8] = b"rage__fwuiStackPanel\0";
/// Every row's name starts so; ours has eight other letters there. Same length, a name of its own.
const PREFIX: &[u8] = b"PREFAB_List_Item_";
const OURS: &[u8; 8] = b"TRUEKEYS";

// Widgets: a row's table, texts' (two kinds), a panel's children, a row's parent, a text's number
// and the words found for it, the flags with "highlighted".
const ROW: usize = 0x0631_0470;
pub(crate) const TEXTS: [usize; 2] = [0x061A_2C90, 0x061A_38E0];
const KIDS_COUNT: usize = 0x16C;
const KIDS: usize = 0x170;
const ROW_PARENT: usize = 0x70;
pub(crate) const LABEL: usize = 0x198;
const LABEL_WORDS: usize = 0x190;
const LOOK: usize = 0x148;
const HIGHLIGHT: u32 = 0x2000;
const SETTINGS_LABEL: u32 = 0x2226_FB22;
// Messages: "you have the focus", "you lost it".
const GAINED: usize = 0x0631_7300;
const LOST: usize = 0x0631_7340;

/// Our row lost the focus less than this ago: the screen that opens is still from it.
const LOST_MS: u64 = 5_000;

/// Our copy is in a source that no finished menu has shown yet.
static PLACED: AtomicBool = AtomicBool::new(false);
/// Our row's widget, its text and its parent, once the menu is up.
static WIDGET: AtomicUsize = AtomicUsize::new(0);
static WORDS: AtomicUsize = AtomicUsize::new(0);
static LIST: AtomicUsize = AtomicUsize::new(0);
static HAS_ROW: AtomicBool = AtomicBool::new(false);
static HAS_FOCUS: AtomicBool = AtomicBool::new(false);
/// When it lost the focus (0: it has it, or never had).
static LOST_AT: AtomicU64 = AtomicU64::new(0);

// --- the source ------------------------------------------------------------------------------------

/// The node's children, as the parser walks them.
fn children(node: usize) -> Vec<usize> {
    let mut v = Vec::new();
    let mut n = r64(node + FIRST);
    while ptr(n) && v.len() <= MOST {
        v.push(n);
        n = r64(n + NEXT);
    }
    v
}
fn is(at: usize, words: &[u8]) -> bool {
    ptr_any(at) && peek::copy(at, words.len()).is_some_and(|b| b == words)
}
/// Text can start anywhere.
fn ptr_any(at: usize) -> bool {
    at >= 0x1_0000 && at as u64 >> 47 == 0
}
/// The node's "type" says it is a stack panel.
unsafe fn is_panel(node: usize) -> bool {
    let find: unsafe extern "system" fn(usize, *const u8) -> usize = f(ATTRIBUTE);
    let entry = find(node, c"type".as_ptr().cast());
    // The value, and what it is: 0 is text.
    entry != 0 && r8(entry + 0x10) == 0 && is(r64(entry + 8), PANEL_TYPE)
}
/// A row's name: where, and how long.
fn name_of(row: usize) -> Option<(usize, usize)> {
    let n = children(row).into_iter().find(|&n| is(r64(n + TAG), b"Name\0"))?;
    let (at, size, room) = (r64(n + BYTES), r32(n + SIZE) as usize, r32(n + ROOM) as usize);
    (r8(n + FLAGS) & 0x20 != 0 && ptr_any(at) && (PREFIX.len() + 2..=256).contains(&size) && room >= size).then_some((at, size))
}

/// The pause menu's list, before it is parsed: our row goes in once. Called for every array of
/// every file the game parses.
unsafe fn see_source(element: usize) {
    if !REGISTRATION.row() {
        return;
    }
    // The node is being parsed: it can be read as it is.
    let mut n = ((element + FIRST) as *const usize).read();
    let mut count = 0;
    while n != 0 && count <= MOST {
        count += 1;
        n = ((n + NEXT) as *const usize).read();
    }
    if !(STOCK_ROWS + 1..=MOST).contains(&count) {
        return;
    }
    let kids = children(element);
    let (Some(&panel), true) = (kids.last(), kids.len() == count) else { return };
    let rows = &kids[..count - 1];
    if rows.iter().chain([&panel]).any(|&k| r64(k + FIRST) == 0) {
        return;
    }
    // The phone's home has a list of the same shape, inside something else.
    let list = r64(element + PARENT);
    if !ptr(list) || !is_panel(panel) || !is_panel(list) {
        return;
    }
    // It is parsed twice: to know its size, then to make it.
    let settings = rows[STOCK_ROWS - 1];
    if rows.iter().any(|&r| name_of(r).is_some_and(|(at, _)| is(at, OURS))) {
        return;
    }
    let Some((name, size)) = name_of(settings).filter(|&(at, _)| is(at, PREFIX)) else {
        return note(String::from("KEYMENU a list like the pause menu's has no named Settings row: left alone"));
    };
    let copy: unsafe extern "system" fn(usize) -> usize = f(COPY);
    let ours = copy(settings);
    // Its name must be its own copy, or Settings would be renamed too.
    let Some((at, _)) = name_of(ours).filter(|&(at, s)| ours != 0 && at != name && s == size && is(at, PREFIX)) else {
        return note(String::from("KEYMENU the copy of the Settings row is not as expected: no row of ours"));
    };
    core::ptr::copy_nonoverlapping(OURS.as_ptr(), at as *mut u8, OURS.len());
    let insert: unsafe extern "system" fn(usize, usize) = f(INSERT);
    insert(ours, rows[rows.len() - 1]);
    PLACED.store(true, Relaxed);
}

unsafe extern "system" fn on_children(kind: u8, element: usize) -> u32 {
    see_source(element);
    let stock: unsafe extern "system" fn(u8, usize) -> u32 = f(CHILDREN as usize);
    stock(kind, element)
}
unsafe extern "system" fn on_first(kind: usize, to: usize, index: usize, element: usize) -> usize {
    see_source(element);
    let stock: unsafe extern "system" fn(usize, usize, usize) -> usize = f(ELEMENT_AT as usize);
    stock(kind, to, index)
}
/// The parser has the node in rdi at this call.
#[unsafe(naked)]
unsafe extern "system" fn first_thunk(_: usize, _: usize, _: usize) -> usize {
    core::arch::naked_asm!("mov r9, rdi", "jmp {}", sym on_first);
}

// --- the menu --------------------------------------------------------------------------------------

/// The children of a widget that can have some.
pub(crate) unsafe fn kids(widget: usize) -> Vec<usize> {
    let as_panel: unsafe extern "system" fn(usize) -> usize = f(AS_PANEL);
    if !peek::obj(base(), widget) || as_panel(widget) == 0 {
        return Vec::new();
    }
    let (count, array) = (r32(widget + KIDS_COUNT) as usize, r64(widget + KIDS));
    if count == 0 || count > 512 || !ptr(array) {
        return Vec::new();
    }
    (0..count).map(|i| r64(array + 8 * i)).filter(|&k| ptr(k)).collect()
}
/// The text widgets under `widget` that show text number `label`.
unsafe fn with_label(widget: usize, label: u32, depth: usize, out: &mut Vec<usize>) {
    if depth > 8 {
        return;
    }
    if TEXTS.contains(&r64(widget).wrapping_sub(base())) {
        if r32(widget + LABEL) == label {
            out.push(widget);
        }
        return;
    }
    for k in kids(widget) {
        with_label(k, label, depth + 1, out);
    }
}
fn is_row(widget: usize) -> bool {
    r64(widget).wrapping_sub(base()) == ROW
}

/// Our row in the finished menu: the last of the list whose sixth is Settings, and still called
/// Settings itself.
unsafe fn find_row(widget: usize, depth: usize, left: &mut usize) -> Option<(usize, Vec<usize>)> {
    if depth > 32 || *left == 0 {
        return None;
    }
    *left -= 1;
    let all = kids(widget);
    let rows: Vec<usize> = all.iter().copied().filter(|&k| is_row(k)).collect();
    if rows.len() > STOCK_ROWS {
        let labels = |row: usize| {
            let mut v = Vec::new();
            with_label(row, SETTINGS_LABEL, 0, &mut v);
            v
        };
        let ours = labels(rows[rows.len() - 1]);
        if !labels(rows[STOCK_ROWS - 1]).is_empty() && !ours.is_empty() {
            return Some((rows[rows.len() - 1], ours));
        }
    }
    for k in all {
        if let Some(found) = find_row(k, depth + 1, left) {
            return Some(found);
        }
    }
    None
}

unsafe extern "system" fn on_attach(node: usize, root: usize, first: u8) {
    if REGISTRATION.row() && PLACED.load(Relaxed) && root != 0 {
        if let Some((row, words)) = find_row(root, 0, &mut 4096) {
            PLACED.store(false, Relaxed);
            for &w in &words {
                ((w + LABEL) as *mut u32).write_unaligned(text(NAME));
                ((w + LABEL_WORDS) as *mut usize).write_unaligned(0);
            }
            WORDS.store(words[0], Relaxed);
            LIST.store(r64(row + ROW_PARENT), Relaxed);
            HAS_FOCUS.store(false, Relaxed);
            LOST_AT.store(0, Relaxed);
            WIDGET.store(row, Relaxed);
            HAS_ROW.store(true, Relaxed);
            no_highlight(row);
        }
    }
    // Another mod that walks the menu here (VISE) does it inside this call.
    let stock: unsafe extern "system" fn(usize, usize, u8) = f(ATTACH as usize);
    stock(node, root, first);
}

unsafe fn no_highlight(row: usize) {
    (*((row + LOOK) as *const core::sync::atomic::AtomicU32)).fetch_and(!HIGHLIGHT, Relaxed);
}
/// Our row is still the one we named (the menu's widgets go when it closes).
fn row_is_there() -> bool {
    let (row, words) = (WIDGET.load(Relaxed), WORDS.load(Relaxed));
    row != 0 && is_row(row) && TEXTS.contains(&r64(words).wrapping_sub(base())) && r32(words + LABEL) == text(NAME)
}

unsafe extern "system" fn on_message(widget: usize, message: usize) {
    let stock: unsafe extern "system" fn(usize, usize) = f(MESSAGE);
    if !REGISTRATION.row() {
        return stock(widget, message);
    }
    let kind = r64(message).wrapping_sub(base());
    let focus = kind == GAINED || kind == LOST;
    let ours = focus && widget == WIDGET.load(Relaxed) && row_is_there();
    if focus {
        if kind == GAINED {
            HAS_FOCUS.store(ours, Relaxed);
            LOST_AT.store(0, Relaxed);
        } else if ours {
            LOST_AT.store(host::sys::now_ms(), Relaxed);
        }
    }
    stock(widget, message);
    // The copy keeps its highlight when the focus goes to another row of the list.
    if focus && !HAS_FOCUS.load(Relaxed) && r64(widget + ROW_PARENT) == LIST.load(Relaxed) && row_is_there() {
        no_highlight(WIDGET.load(Relaxed));
    }
}

/// The screen that opens now opens from our row.
pub fn has_focus() -> bool {
    let lost = LOST_AT.load(Relaxed);
    HAS_FOCUS.load(Relaxed) && (lost == 0 || host::sys::now_ms().saturating_sub(lost) < LOST_MS)
}
/// The pause menu has our row (it stays so: every menu comes from the same source).
pub fn has_row() -> bool {
    HAS_ROW.load(Relaxed)
}

/// The row is enabled only after the message handler has been installed.
pub fn install(base: usize, size: usize) -> Result<(), String> {
    check(base, size, &STARTS)?;
    if MESSAGE_SLOT + 8 > size || r64(base + MESSAGE_SLOT) != base + MESSAGE {
        return Err(String::from("the row's table is not the supported build's"));
    }
    let call = |call_rva, original_rva, replacement| CallSite { call_rva, original_rva, replacement };
    let sites = [
        call(0x0406_2681, CHILDREN, on_children as *const c_void),
        call(0x0406_270A, ELEMENT_AT, first_thunk as *const c_void),
        call(0x057E_575D, ATTACH, on_attach as *const c_void),
    ];
    // SAFETY: each site is checked as the stock call first; the replacements call the stock functions.
    unsafe { redirect_with_tail_jumps(base, size, &sites, &[]) }?;
    // SAFETY: an entry of a table of functions, checked above, for one with the same signature.
    if !unsafe { host::hook::write(base + MESSAGE_SLOT, &(on_message as *const () as usize).to_le_bytes()) } {
        return Err(String::from("the row's table could not be written"));
    }
    Ok(())
}
