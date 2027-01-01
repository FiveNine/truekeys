//! Ask an existing active phone list to select a row within a section.
//! Adapted from jfmmm's JF PC Native Controls v1.6.0, phone.rs (GPLv3+,
//! see THIRD-PARTY.md). We only move the current list, never disable a
//! neighbour, take over a controller, write a UI field or move the list.
use super::*;

pub(super) const ITEM_PLACE: usize = 0x02a2_94d0;
pub(super) const LIST_WIDGET: usize = 0x0232_8ed0;
pub(super) const CONTEXT: usize = 0x0160_1b90;
pub(super) const SET_COLUMN: usize = 0x0232_e8f0;
pub(super) const SET_ROW: usize = 0x0232_e910;
pub(super) const NO_REPEAT: usize = 0x0230_b090;

pub(super) const CHECKS: &[(usize, &[u8])] = &[
    (
        ITEM_PLACE,
        &[0x48, 0x8b, 0x01, 0x48, 0x8b, 0x80, 0xd0, 0x02, 0x00, 0x00],
    ),
    (
        LIST_WIDGET,
        &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xc9],
    ),
    (CONTEXT, &[0x48, 0x83, 0xec, 0x28]),
    (
        SET_COLUMN,
        &[0x39, 0x91, 0x9c, 0x01, 0x00, 0x00, 0x75, 0x01, 0xc3],
    ),
    (
        SET_ROW,
        &[0x39, 0x91, 0xa0, 0x01, 0x00, 0x00, 0x75, 0x01, 0xc3],
    ),
    (
        NO_REPEAT,
        &[
            0xc5, 0xf9, 0x76, 0xc0, 0x48, 0xc7, 0x01, 0x00, 0x00, 0x00, 0x00, 0xc7, 0x41, 0x08,
        ],
    ),
];

static ENABLED: AtomicBool = AtomicBool::new(false);
pub(super) static SELECTS: AtomicU32 = AtomicU32::new(0);
pub(super) fn enable(size: usize, same: impl Fn(usize, &[u8]) -> bool) {
    ENABLED.store(
        CHECKS
            .iter()
            .all(|&(at, b)| at + b.len() <= size && same(at, b)),
        Ordering::Release,
    );
}

pub(super) fn below(base: usize, list: usize, item: usize) -> bool {
    let parent = r64(item + 0x70);
    parent != list && !(obj(base, parent) && scrolls(base, list) && r64(parent + 0x70) == list)
}

fn part_of(base: usize, screens: usize, list: usize, mut node: usize) -> bool {
    for _ in 0..4 {
        if node == list {
            return true;
        }
        if !on_screen(screens, node)
            || !visible(node)
            || !matches!(class(base, node), SECTION | LONG_LIST)
        {
            return false;
        }
        node = r64(node + 0x70);
    }
    false
}

/// # Safety
/// The parent has just checked this list's live, selectable item on the
/// screen's own update thread. No lock is held across a game call.
pub(super) unsafe fn request(
    base: usize,
    screens: usize,
    p: Plane,
    press: Pointer,
    item: Candidate,
) {
    let (ctrl, list) = p.owner;
    if !press.confirm || ctrl != item.list || !ENABLED.load(Ordering::Acquire) {
        return;
    }
    let parent = r64(item.widget + 0x70);
    let sender = r64(ctrl + 0x30);
    let visible_owner = || {
        class(base, ctrl) == CONTROLLER
            && active(base, ctrl)
            && r8(ctrl + 0x1b1) != 0
            && holder(ctrl) == list
            && ptr(sender)
            && r64(ctrl + 0x30) == sender
            && on_screen(screens, list)
            && on_screen(screens, item.widget)
            && root(base, item.widget) == Some(p.root)
            && r64(item.widget + 0x70) == parent
            && part_of(base, screens, list, parent)
    };
    let ready = || current(screens, p, now_ms(), press) && visible_owner();
    if !ready() || !children(base, parent, 512).contains(&item.widget) {
        return;
    }
    // SAFETY: current owner, visible list, signatures validated as a unit.
    // Only use the position the list itself returns for this exact child.
    unsafe {
        let container: unsafe extern "system" fn(usize) -> usize =
            transmute(ui_entry(base, LIST_WIDGET));
        let place: unsafe extern "system" fn(usize, usize, *mut i32, *mut i32, *mut i32, *mut i32) =
            transmute(ui_entry(base, ITEM_PLACE));
        let context: unsafe extern "system" fn(usize) -> usize = transmute(ui_entry(base, CONTEXT));
        let column: unsafe extern "system" fn(usize, i32) = transmute(ui_entry(base, SET_COLUMN));
        let row: unsafe extern "system" fn(usize, i32) = transmute(ui_entry(base, SET_ROW));
        let clear_repeat: unsafe extern "system" fn(usize) = transmute(ui_entry(base, NO_REPEAT));
        let container = container(parent);
        if !ptr(container) {
            return;
        }
        let (mut index, mut line, mut x, mut y) = (-1, -1, -1, -1);
        place(
            container,
            item.widget,
            &mut index,
            &mut line,
            &mut x,
            &mut y,
        );
        if index < 0
            || ![index, line, x, y].iter().all(|n| (-1..=65535).contains(n))
            || (x < 0 && y < 0)
            || !ready()
        {
            return;
        }
        let ctx = context(sender);
        if !ptr(ctx) || !ready() {
            return;
        }
        // Same forwarder as the regular focus event. Any competing event
        // during the call wins. The following screen pass still has to
        // confirm the requested row before TrueKeys issues Accept.
        on_focus(ctrl + 0x78, ctx, item.widget, index, line);
        // Once started, finish the focus change on the same live widget
        // even if the mouse is released mid-call. Only a still-current
        // input ticket can be acknowledged by the next update.
        let still_focused = || {
            visible_owner()
                && FOCUS
                    .lock()
                    .0
                    .iter()
                    .find(|v| v.0 == ctrl)
                    .is_some_and(|v| v.1 == item.widget)
        };
        if !still_focused() {
            return;
        }
        column(ctrl, x);
        if !still_focused() {
            return;
        }
        row(ctrl, y);
        if !still_focused() {
            return;
        }
        clear_repeat(ctrl + 0x160);
        if !still_focused() {
            return;
        }
        if r32(ctrl + 0x19c) as i32 != x || r32(ctrl + 0x1a0) as i32 != y {
            FOCUS.lock().set(ctrl, 0);
            return;
        }
        SELECTS.fetch_add(1, Ordering::Relaxed);
    }
}
