//! An actual phone pass over synthetic widgets with a bounded viewport.
//! No client, input injection, window, desktop or loaded game image.
use super::super::roll;
use super::*;
pub(super) const TYPE: usize = 0x3d00;
const BOX: usize = 0x10000;

thread_local! {
    static MAX:Cell<f32>=const { Cell::new(4096.) };
    static NOTIFY:Cell<u32>=const { Cell::new(0) };
    static SHIFT:Cell<i32>=const { Cell::new(0) };
}
fn pos() -> f32 {
    rf32(addr(BOX + 0x3b4))
}
unsafe extern "system" fn get(w: usize, r: *mut At) -> u8 {
    if w != addr(BOX) {
        return 0;
    }
    // SAFETY: output lives in the caller's fixture step.
    unsafe {
        *r = [0., MAX.get()];
    }
    1
}
unsafe extern "system" fn set(w: usize, place: *const At, limits: *const At) -> u8 {
    if w != addr(BOX) {
        return 0;
    }
    // SAFETY: both point to the caller's coordinate pairs.
    let next = unsafe { (*place)[1].clamp(0., (*limits)[1]) };
    if pos() == next {
        return 0;
    }
    set32(BOX + 0x3b4, next.to_bits());
    1
}
unsafe extern "system" fn scrolled(w: usize, _: u32) {
    if w == addr(BOX) {
        NOTIFY.set(NOTIFY.get() + 1);
        rect(FIRST, [80., 400. - pos(), 240., 120.]);
        rect(SECOND, [80., 528. - pos(), 240., 120.]);
    }
}
unsafe extern "system" fn index(item: usize) -> i32 {
    if item == addr(FIRST + 0x480) {
        0
    } else if item == addr(SECOND + 0x480) {
        1
    } else {
        -1
    }
}
unsafe extern "system" fn queue() -> usize {
    addr(INPUT)
}
unsafe extern "system" fn send(q: usize, event: *const roll::Shift) {
    // SAFETY: stack event created by the fixture caller.
    let e = unsafe { &*event };
    if q == addr(INPUT) && e.table == IMAGE + roll::SHIFT_ROWS && e.list == 0x3d49 && e.wrap == 0 {
        SHIFT.set(SHIFT.get() + e.by);
    }
}
pub(super) fn entry(rva: usize) -> Option<usize> {
    let entry = match rva {
        roll::SCROLL_RANGE => get as *const (),
        roll::SCROLL_TO => set as *const (),
        roll::SCROLLED => scrolled as *const (),
        roll::ITEM_INDEX => index as *const (),
        roll::EVENTS => queue as *const (),
        roll::SEND => send as *const (),
        _ => return None,
    };
    Some(entry as usize)
}
fn start(long: bool) -> Finger {
    build(864., 1536.);
    MAX.set(4096.);
    NOTIFY.set(0);
    SHIFT.set(0);
    put(BOX, (IMAGE + TYPE).to_le_bytes());
    set32(BOX + 0x130, 6);
    put(BOX + 0x153, [1]);
    put(BOX + 0x155, [1]);
    set32(SC + 0x12e4, 7);
    word(TABLE + 6 * 8, BOX);
    word(BOX + 0x70, GROUP);
    word(LIST + 0x70, BOX);
    kids(GROUP, &[TOP, BOX]);
    kids(BOX, &[LIST]);
    rect(BOX, [0., 256., 864., 544.]);
    rect(FIRST, [80., 400., 240., 120.]);
    rect(SECOND, [80., 528., 240., 120.]);
    if long {
        put(LIST, (IMAGE + LONG_LIST).to_le_bytes());
        put(LIST + 0x1d0, 0x3d49usize.to_le_bytes());
        set32(LIST + 0x1e0, 100);
        word(FIRST + 0xf8, FIRST + 0x480);
        word(SECOND + 0xf8, SECOND + 0x480);
    }
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    tick(&mut f, 30, false, (0, 0), true);
    assert!(LINK.lock().display.direct_scroll);
    f
}
fn roll_at(f: &mut Finger, now: u64, delta: f32) {
    CLOCK.set(now);
    let display = sample_page(true, now, false).unwrap();
    let mut out = f.step(
        Frame {
            now,
            display,
            page_scroll: true,
            ..Default::default()
        },
        1.,
        80,
    );
    out.page_motion = Some((display.id, delta));
    publish(now, &out);
    // SAFETY: the test fixture owns these screens and replaces all callbacks.
    unsafe {
        on_update(addr(SC), 0.016, 1, 0);
        on_pass(addr(SC));
    }
}
#[test]
fn phone_roll_moves_unselected_content_then_clicks_the_visible_row() {
    let _unique = ui_job();
    let mut f = start(false);
    let at = DRAWN.get();
    roll_at(&mut f, 45, 128.);
    assert!(pos() > 25. && pos() < 27.);
    for t in (61..=461).step_by(16) {
        let o = tick(&mut f, t, false, (0, 0), true);
        assert!(!o.accept && !o.tapped && o.direction.is_none());
        assert_eq!(DRAWN.get(), at);
        assert_eq!(SELECT.get(), 0);
        assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(FIRST)));
    }
    assert!((pos() - 128.).abs() < 0.01);
    let mut taps = 0;
    for t in (480..=680).step_by(16) {
        let o = tick(&mut f, t, t == 480, (0, 0), true);
        taps += usize::from(o.tapped);
    }
    assert_eq!(taps, 1);
    assert_eq!(SELECT.get(), 1);
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
}
#[test]
fn phone_roll_burst_reverses_now_then_stops_on_press() {
    let _unique = ui_job();
    let mut f = start(false);
    for t in [45, 55, 65, 75, 85, 95] {
        roll_at(&mut f, t, 128.);
    }
    let high = pos();
    assert!(high > 210., "{high}");
    roll_at(&mut f, 105, -128.);
    let down = pos();
    assert!(down < high);
    tick(&mut f, 120, true, (0, 0), true);
    assert_eq!(pos(), down);
    tick(&mut f, 140, true, (0, 0), true);
    assert_eq!(pos(), down);
    assert_eq!(SELECT.get(), 0);
}
#[test]
fn phone_roll_edges_unload_and_foreign_views_do_not_replay() {
    let _unique = ui_job();
    let mut f = start(false);
    MAX.set(60.);
    roll_at(&mut f, 48, 1280.);
    assert_eq!(pos(), 60.);
    tick(&mut f, 65, false, (0, 0), true);
    assert_eq!(NOTIFY.get(), 1);
    MAX.set(4096.);
    tick(&mut f, 82, false, (0, 0), true);
    assert_eq!(pos(), 60.);
    roll_at(&mut f, 95, 128.);
    let stopped = pos();
    CLOCK.set(115);
    // SAFETY: the test fixture owns both screens.
    unsafe {
        on_update(addr(SC + 16), 0.016, 1, 0);
    }
    assert_eq!(pos(), stopped);
    put(BOX + 0x153, [0]);
    tick(&mut f, 130, false, (0, 0), true);
    assert_eq!(pos(), stopped);
    put(BOX + 0x153, [1]);
    tick(&mut f, 145, false, (0, 0), false);
    tick(&mut f, 160, false, (0, 0), true);
    assert_eq!(pos(), stopped);
    assert_eq!(SELECT.get(), 0);
}
#[test]
fn phone_roll_refills_long_list_without_navigating_or_repeat_events() {
    let _unique = ui_job();
    let mut f = start(true);
    roll_at(&mut f, 48, 1280.);
    let first = SHIFT.get();
    assert!(first > 0);
    for t in [65, 82, 111, 148, 178, 198] {
        tick(&mut f, t, false, (0, 0), true);
    }
    assert_eq!(SHIFT.get(), first);
    assert_eq!(SELECT.get(), 0);
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(FIRST)));
}
#[test]
fn phone_roll_no_native_calls_if_ui_api_does_not_match() {
    let _unique = ui_job();
    let mut f = start(false);
    roll::enable(usize::MAX, |rva, _| rva != roll::SCROLL_TO);
    tick(&mut f, 48, false, (0, 0), true);
    assert!(!LINK.lock().display.direct_scroll);
    assert_eq!(pos(), 0.);
    roll::enable(usize::MAX, |_, _| true);
}
