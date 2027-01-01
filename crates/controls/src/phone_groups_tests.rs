//! Screens whose list has a header section, then focusable rows.
use super::*;
const ROWS: usize = 0x10000;

fn screen() -> Finger {
    build(864., 1536.);
    // ROWS is a visible, non-selectable section. The generic nearest operation
    // checks its parent list's immediate children and cannot select either row.
    set32(SC + 0x12e4, 7);
    word(TABLE + 6 * 8, ROWS);
    set32(ROWS + 0x130, 6);
    put(ROWS, (IMAGE + SECTION).to_le_bytes());
    put(ROWS + 0x153, [1]);
    put(ROWS + 0x155, [1]);
    word(ROWS + 0x70, LIST);
    word(ROWS + 0x78, ROWS + 0x220);
    rect(ROWS, [0., 250., 864., 500.]);
    kids(LIST, &[ROWS]);
    kids(ROWS, &[FIRST, SECOND]);
    word(FIRST + 0x70, ROWS);
    word(SECOND + 0x70, ROWS);
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    tick(&mut f, 30, false, (0, 0), true);
    f
}
fn tap(f: &mut Finger) -> usize {
    let mut count = 0;
    let down = tick(f, 45, true, (270, 0), true);
    assert!(down.pointer.is_some());
    for t in (60..500).step_by(15) {
        let out = tick(f, t, false, (0, 0), true);
        count += out.tapped as usize;
    }
    count
}
#[test]
fn a_nested_sibling_tap_waits_for_the_exact_widget_and_opens_once() {
    let _job = ui_job();
    let mut f = screen();
    let count = tap(&mut f);
    assert_eq!(
        count, 1,
        "the requested row inside a section never received focus"
    );
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
}

use super::super::groups as native;

thread_local! {
    static REJECT: Cell<u8> = const {Cell::new(0)};
}
unsafe extern "system" fn container(w: usize) -> usize {
    if w != addr(ROWS) || REJECT.get() == 1 {
        0
    } else {
        w
    }
}
unsafe extern "system" fn context(w: usize) -> usize {
    if w != addr(HOLDER) || REJECT.get() == 3 {
        0
    } else {
        addr(ROOT)
    }
}
unsafe extern "system" fn place(
    list: usize,
    w: usize,
    slot: *mut i32,
    line: *mut i32,
    x: *mut i32,
    y: *mut i32,
) {
    if REJECT.get() == 2 || list != addr(ROWS) || w != addr(SECOND) {
        return;
    }
    // SAFETY: outputs refer to the four caller-owned i32s in request().
    unsafe {
        *slot = 1;
        *line = 0;
        *x = 1;
        *y = 0;
    }
    if REJECT.get() == 6 {
        put(INPUT + 0x20, [0]);
    }
    if REJECT.get() == 7 {
        word(SECOND + 0x70, LIST);
    }
}
unsafe extern "system" fn col(w: usize, v: i32) {
    if REJECT.get() != 4 && w == addr(CTRL) {
        set32(CTRL + 0x19c, v as u32);
    }
}
unsafe extern "system" fn row(w: usize, v: i32) {
    if w == addr(CTRL) {
        set32(CTRL + 0x1a0, v as u32);
    }
    if REJECT.get() == 5 {
        // SAFETY: simulate the app selecting a different item synchronously.
        unsafe {
            on_focus(addr(CTRL + 0x78), addr(ROOT), addr(FIRST), 0, 0);
        }
    }
}
unsafe extern "system" fn clear_repeat(_: usize) {}

pub(super) fn test_entry(rva: usize) -> usize {
    let f = match rva {
        native::LIST_WIDGET => container as *const (),
        native::CONTEXT => context as *const (),
        native::ITEM_PLACE => place as *const (),
        native::SET_COLUMN => col as *const (),
        native::SET_ROW => row as *const (),
        native::NO_REPEAT => clear_repeat as *const (),
        _ => panic!("unexpected UI entry"),
    };
    f as usize
}

#[test]
fn unavailable_or_rejected_group_selection_never_confirms_a_previous_row() {
    let _job = ui_job();
    for reject in 1..=9 {
        let mut f = screen();
        REJECT.set(reject);
        if reject == 8 {
            put(CTRL + 0x1b1, [0]);
        }
        if reject == 9 {
            put(ROWS + 0x153, [0]);
        }
        assert_eq!(tap(&mut f), 0, "mismatch {reject}");
    }
    REJECT.set(0);
}

#[test]
fn missing_group_support_does_not_disable_the_normal_phone() {
    let _job = ui_job();
    for &(offset, _) in native::CHECKS {
        let mut f = screen();
        native::enable(usize::MAX, |at, _| at != offset);
        assert_eq!(tap(&mut f), 0);
        build(864., 1536.);
        native::enable(usize::MAX, |at, _| at != offset);
        let mut f = Finger::default();
        tick(&mut f, 15, false, (0, 0), true);
        tick(&mut f, 30, false, (0, 0), true);
        assert_eq!(tap(&mut f), 1);
    }
}

#[test]
fn a_hover_or_swipe_cannot_activate_a_nested_row() {
    let _job = ui_job();
    REJECT.set(0);
    let mut f = screen();
    tick(&mut f, 45, false, (270, 0), true);
    tick(&mut f, 60, false, (0, 0), true);
    tick(&mut f, 75, true, (0, 0), true);
    tick(&mut f, 90, true, (0, -100), true);
    for t in (105..495).step_by(15) {
        let out = tick(&mut f, t, false, (0, 0), true);
        assert!(!out.accept);
    }
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(FIRST)));
}
