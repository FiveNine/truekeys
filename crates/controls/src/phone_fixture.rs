//! In-memory UI fixture. The test only reads its own allocation. It calls
//! the same screen and input handlers as the plug-in with local fake UI
//! implementations. No game, keyboard events, desktop or OS windows.
use super::*;
use crate::phone_touch::{Finger, Frame};
use std::cell::{Cell, RefCell};

const IMAGE: usize = 0x140000000;
const SPACE: usize = 0x12000;
const SC: usize = 0x100;
const TABLE: usize = 0x1600;
// Native 023 embeds the root directly and need not include it in the widget table.
const ROOT: usize = SC + 0x18;
const GROUP: usize = 0x3000;
const TOP: usize = 0x4000;
const LIST: usize = 0x5000;
const FIRST: usize = 0x6000;
const SECOND: usize = 0x7000;
const CTRL: usize = 0x8000;
const HOLDER: usize = 0x9000;
const INPUT: usize = 0xa000;

thread_local! {
    static DATA: RefCell<Box<[u64]>> = RefCell::new(vec![0; SPACE/8].into_boxed_slice());
    static LATE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static CLOCK: Cell<u64> = const {Cell::new(0)};
    static DRAWN: Cell<[f32;2]> = const {Cell::new([-1.;2])};
    static SELECT: Cell<usize> = const {Cell::new(0)};
    static UPDATES: Cell<u32> = const {Cell::new(0)};
    static DESELECTED: Cell<usize> = const {Cell::new(0)};
    static SKIP: Cell<bool> = const {Cell::new(false)};
    static FORWARDED: Cell<u8> = const {Cell::new(0)};
    static STACK: Cell<usize> = const { Cell::new(0) };
    static RINGS: RefCell<Vec<(f32,u32)>> = const { RefCell::new(Vec::new()) };
    static REPAINT: Cell<usize> = const {Cell::new(0)};
}

#[path = "phone_back_tests.rs"]
mod back_tests;
#[path = "phone_groups_tests.rs"]
mod groups;
#[path = "phone_sessions.rs"]
mod sessions;
#[path = "phone_roll_tests.rs"]
mod scrolling;
pub(super) fn input_roots(_: usize) -> Vec<usize> {
    let root = STACK.get();
    if root == 0 {
        Vec::new()
    } else {
        vec![root]
    }
}
pub(super) fn pending_phone_motion(page: usize) -> ((i32, i32), bool) {
    crate::phone_absolute::preview(page, LATE.get())
}

fn ui_job() -> std::sync::MutexGuard<'static, ()> {
    static JOB: std::sync::Mutex<()> = std::sync::Mutex::new(());
    JOB.lock().unwrap_or_else(|err| err.into_inner())
}

fn addr(slot: usize) -> usize {
    DATA.with(|d| d.borrow().as_ptr() as usize + slot)
}
fn put<const N: usize>(index: usize, bytes: [u8; N]) {
    assert!(index + N <= SPACE);
    DATA.with(|d| {
        let mut b = d.borrow_mut();
        // SAFETY: checked range in the test allocation.
        unsafe {
            core::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                b.as_mut_ptr().cast::<u8>().add(index),
                N,
            );
        }
    });
}
fn word(at: usize, object: usize) {
    put(at, addr(object).to_le_bytes())
}
fn set32(at: usize, v: u32) {
    put(at, v.to_le_bytes())
}
fn read<const N: usize>(at: usize) -> [u8; N] {
    DATA.with(|d| {
        let b = d.borrow();
        let i = at.wrapping_sub(b.as_ptr() as usize);
        if i > SPACE - N {
            return [0; N];
        }
        // SAFETY: exact-sized read within the test allocation.
        unsafe { *b.as_ptr().cast::<u8>().add(i).cast::<[u8; N]>() }
    })
}
pub(super) fn ptr(a: usize) -> bool {
    a >= 0x10000 && a % 4 == 0
}
pub(super) fn obj(base: usize, v: usize) -> bool {
    ptr(v) && (base..base + 0x0c00_0000).contains(&r64(v))
}
pub(super) fn r8(at: usize) -> u8 {
    read::<1>(at)[0]
}
pub(super) fn r16(at: usize) -> u16 {
    u16::from_le_bytes(read(at))
}
pub(super) fn r32(at: usize) -> u32 {
    u32::from_le_bytes(read(at))
}
pub(super) fn r64(at: usize) -> usize {
    if at == IMAGE + scrolling::TYPE + 0x398 { return IMAGE + SCROLL_BY; }
    usize::from_le_bytes(read(at))
}
pub(super) fn rf32(at: usize) -> f32 {
    f32::from_bits(r32(at))
}
pub(super) fn now_ms() -> u64 {
    CLOCK.get()
}
pub(super) fn ui_bounds(_: usize, w: usize) -> Option<Rect> {
    Some([
        rf32(w + 0x120),
        rf32(w + 0x124),
        rf32(w + 0x118),
        rf32(w + 0x11c),
    ])
}
fn rect(at: usize, [x, y, w, h]: Rect) {
    for (i, v) in [w, h, x, y].into_iter().enumerate() {
        set32(at + 0x118 + 4 * i, v.to_bits());
    }
}
fn kids(at: usize, children: &[usize]) {
    set32(at + 0x16c, children.len() as u32);
    word(at + 0x170, at + 0x260);
    for (i, n) in children.iter().enumerate() {
        word(at + 0x260 + i * 8, *n);
    }
}
fn build(width: f32, height: f32) {
    DATA.with(|d| d.borrow_mut().fill(0));
    BASE.store(IMAGE, Ordering::Relaxed);
    READY.store(true, Ordering::Relaxed);
    super::groups::enable(usize::MAX, |_, _| true);
    super::roll::enable(usize::MAX, |_, _| true);
    CLEAR_READY.store(true, Ordering::Release);
    ARMED.store(false, Ordering::Relaxed);
    PAINTING.store(0, Ordering::Relaxed);
    WAS_EMPTY.store(false, Ordering::Relaxed);
    *LINK.lock() = Link::new();
    *FOCUS.lock() = Recent::new();
    LATE.set((0, 0));
    CLOCK.set(1);
    FORWARDED.set(0);
    REPAINT.set(0);
    SELECT.set(0);
    DESELECTED.set(0);
    UPDATES.set(0);
    SKIP.set(false);
    STACK.set(0);
    DRAWN.set([-1.; 2]);
    word(SC + 0x12e8, TABLE);
    set32(SC + 0x12e4, 6);
    for (idx, (w, parent)) in [
        (ROOT, ROOT),
        (GROUP, ROOT),
        (TOP, GROUP),
        (LIST, GROUP),
        (FIRST, LIST),
        (SECOND, LIST),
    ]
    .into_iter()
    .enumerate()
    {
        let class = if w == TOP { LAYER.0 } else { 0x3000 };
        put(w, (IMAGE + class).to_le_bytes());
        word(w + 0x70, parent);
        put(w + 0x153, [1u8]);
        put(w + 0x155, [1u8]);
        word(w + 0x78, w + 0x220);
        set32(w + 0x130, idx as u32);
        word(TABLE + idx * 8, w);
        rect(w, [0., 0., width, height]);
    }
    kids(ROOT, &[GROUP]);
    kids(GROUP, &[TOP, LIST]);
    kids(LIST, &[FIRST, SECOND]);
    set32(TOP + 0x134, LAYER.1);
    set32(TOP + 0x148, DRAWS_NOTHING);
    rect(
        FIRST,
        [0.10 * width, 0.20 * height, 0.25 * width, 0.2 * height],
    );
    rect(
        SECOND,
        [0.60 * width, 0.20 * height, 0.25 * width, 0.2 * height],
    );
    put(CTRL, (IMAGE + CONTROLLER).to_le_bytes());
    word(CTRL + 0x30, HOLDER);
    word(HOLDER + 0x10, LIST);
    word(CTRL + 0x48, INPUT);
    set32(CTRL + 0x1a8, 1);
    put(CTRL + 0x1b1, [1]);
    put(INPUT + 0x20, [1]);
    // SAFETY: local UI functions only, redirected by the cfg(test) resolver below.
    unsafe { on_focus(addr(CTRL + 0x78), 0, addr(FIRST), 0, 0) }
}

fn forwarded(bit: u8) {
    FORWARDED.set(FORWARDED.get() | bit);
}
unsafe extern "system" fn mark_focus(_: usize, _: usize, _: usize, _: i32, _: i32) {
    forwarded(1);
}
unsafe extern "system" fn update(_: usize, _: f32, _: u8, _: u8) {
    forwarded(2);
    UPDATES.set(UPDATES.get() + 1);
}
unsafe extern "system" fn pass(_: usize) {
    forwarded(4);
}
unsafe extern "system" fn paint(_: usize, _: *mut u32) {
    forwarded(8);
}
unsafe extern "system" fn selectable(w: usize) -> u8 {
    (!matches!(class(IMAGE, w), SECTION | LONG_LIST)) as u8
}
unsafe extern "system" fn ready(_: usize) -> u8 {
    1
}
unsafe extern "system" fn clear(_: usize) {
    RINGS.with_borrow_mut(|r| r.clear());
    DRAWN.set([-1.; 2]);
}
unsafe extern "system" fn request(w: usize, _: u32) {
    REPAINT.set(w);
}
unsafe extern "system" fn circle(
    _: usize,
    p: *const At,
    s: *const At,
    colour: *const Fill,
    _: *const Border,
    _: f32,
    _: f32,
    _: f32,
    _: f32,
) {
    // SAFETY: the tested caller passes valid stack arrays of 2 floats.
    unsafe {
        RINGS.with_borrow_mut(|r| r.push(((*s)[0], (*colour).colour)));
        DRAWN.set([(*p)[0] + (*s)[0] / 2., (*p)[1] + (*s)[1] / 2.]);
    }
}
unsafe extern "system" fn unselect(w: usize, follow: u8) {
    if follow == 1 {
        DESELECTED.set(w);
    }
}
unsafe extern "system" fn nearest(ctrl: usize, pos: *const At) -> u8 {
    SELECT.set(SELECT.get() + 1);
    if SKIP.get() {
        return 0;
    }
    // SAFETY: position is the supplied two-float rectangle centre.
    let at = unsafe { *pos };
    for w in [FIRST, SECOND] {
        if r64(addr(w + 0x70)) == holder(ctrl)
            && outside(at, ui_bounds(IMAGE, addr(w)).unwrap()) == 0.
        {
            // Re-entering the focus handler must not deadlock the job.
            unsafe { on_focus(ctrl + 0x78, 0, addr(w), 1, 0) };
            return 1;
        }
    }
    0
}
pub(super) fn ui_entry(_: usize, rva: usize) -> usize {
    let f = match rva {
        FOCUS_WIDGET => mark_focus as *const (),
        SCREENS_UPDATE => update as *const (),
        PAINT_PASS => pass as *const (),
        PAINT => paint as *const (),
        SELECTABLE => selectable as *const (),
        PAINTER_READY => ready as *const (),
        PAINTER_CLEAR => clear as *const (),
        INVALIDATE => request as *const (),
        DRAW_ROUNDED => circle as *const (),
        SELECT_NEAREST => nearest as *const (),
        UNSELECT => unselect as *const (),
        _ => return scrolling::entry(rva).unwrap_or_else(|| groups::test_entry(rva)),
    };
    f as usize
}

fn tick(f: &mut Finger, now: u64, left: bool, delta: (i32, i32), browse: bool) -> Output {
    tick_page(f, now, left, delta, browse, false)
}
fn tick_page(
    f: &mut Finger,
    now: u64,
    left: bool,
    delta: (i32, i32),
    browse: bool,
    reader: bool,
) -> Output {
    CLOCK.set(now);
    let d = sample_page(browse, now, reader).unwrap_or_default();
    let out = f.step(
        Frame {
            now,
            delta,
            left,
            display: d,
            reader: reader || d.document,
            ..Default::default()
        },
        1.,
        80,
    );
    publish(now, &out);
    // SAFETY: only the test's own backing storage and event shims.
    unsafe {
        on_update(addr(SC), 0.016, 1, 0);
        on_pass(addr(SC));
        let widget = REPAINT.replace(0);
        if widget != 0 {
            on_paint(widget, core::ptr::null_mut());
        }
    }
    out
}

#[test]
fn reject_an_incomplete_or_mismatched_native_ui() {
    assert!(supported(0x0c00_0000, |_, _| true));
    for &(offset, bytes) in CHECKS {
        assert!(!supported(0x0c00_0000, |site, _| site != offset));
        assert!(!supported(offset + bytes.len() - 1, |_, _| true));
    }
}

#[test]
fn native_ui_jobs_and_input_step_exercise_contact_release_and_focus_loss() {
    let _job = ui_job();
    for [width, height] in [
        [432., 768.],
        [864., 1536.],
        [1080., 1920.],
        [3840., 2160.],
        [3440., 1440.],
    ] {
        build(width, height);
        let mut f = Finger::default();
        // First visible phone pass: show the resting dot, without pointing,
        // changing focus or sending an accept. No movement or key required.
        for time in [15, 30] {
            let idle = tick(&mut f, time, false, (0, 0), true);
            assert!(idle.pointer.is_none() && !idle.accept && !idle.tapped);
            assert!(LINK.lock().pending(time).is_none());
            assert_eq!(SELECT.get(), 0);
            let pos = DRAWN.get();
            assert!(
                (pos[0] - width * 0.225).abs() < 0.01 && (pos[1] - height * 0.30).abs() < 0.01,
                "no visible resting pointer at t={time}: {pos:?}"
            );
        }
        // This lands on the second icon in every drawing size.
        let moved = tick(&mut f, 45, false, (270, 0), true);
        assert!(moved.pointer.is_some());
        let at = DRAWN.get();
        assert!(
            (at[0] - width * 0.725).abs() < 0.01 && (at[1] - height * 0.30).abs() < 0.01,
            "{at:?}"
        );
        assert_eq!(SELECT.get(), 0);
        tick(&mut f, 60, false, (0, 0), true);
        assert_eq!(SELECT.get(), 1);
        assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
        tick(&mut f, 75, false, (0, 0), true);
        let pressed = tick(&mut f, 90, true, (0, 0), true);
        assert!(pressed.pointer.unwrap().held && !pressed.accept);
        assert!(!tick(&mut f, 105, false, (0, 0), true).accept);
        let confirmed = tick(&mut f, 120, false, (0, 0), true);
        assert!(confirmed.accept && confirmed.tapped);
        // The dot remains visible on release, but is no longer actionable.
        assert_eq!(DRAWN.get(), at);
        assert!(LINK.lock().pending(120).is_none());
        assert_eq!(r32(addr(TOP + 0x148)) & DRAWS_NOTHING, 0);
        assert_eq!(SELECT.get(), 1);
        assert_eq!(FORWARDED.get(), 15);
        assert_eq!(UPDATES.get(), 8);
        // A real change of subscriber cancels ownership and also clears
        // the visible overlay on the next draw pass.
        tick(&mut f, 225, false, (-270, 0), true);
        assert_ne!(DRAWN.get(), [-1.; 2]);
        tick(&mut f, 235, true, (0, 0), true);
        assert!(!tick(&mut f, 245, true, (0, 0), false).accept);
        assert_eq!(DRAWN.get(), [-1.; 2]);
        assert_eq!(r32(addr(TOP + 0x148)) & DRAWS_NOTHING, 1);
        assert!(!tick(&mut f, 260, false, (0, 0), true).accept);
    }
    // Empty space, hidden child, rejected selection, unowned screens,
    // disabled UI sender and foreign overlay are never accepted.
    for mode in 0..6 {
        build(864., 1536.);
        let dx = if mode == 0 { 148 } else { 270 };
        match mode {
            1 => put(SECOND + 0x153, [0]),
            2 => SKIP.set(true),
            3 => set32(SC + 0x12e4, 5),
            4 => put(INPUT + 0x20, [0]),
            5 => set32(TOP + 0x134, 0x8000),
            _ => {}
        }
        let mut f = Finger::default();
        for frame in 1..=35 {
            let out = tick(
                &mut f,
                frame * 16,
                frame == 4,
                if frame == 3 { (dx, 0) } else { (0, 0) },
                true,
            );
            assert!(!out.accept && !out.tapped, "case {mode} frame {frame}");
            if mode > 3 {
                assert!(out.pointer.is_none());
            }
        }
        assert!(SELECT.get() <= 2);
    }
}

#[test]
fn phone_amount_is_strictly_a_visible_three_field_form() {
    let _guard = ui_job();
    build(640., 1180.);
    let page = Plane {
        screens: addr(SC),
        root: addr(ROOT),
        layer: addr(TOP),
        size: [640., 1180.],
        ..Default::default()
    };
    let fields = [FIRST, SECOND, LIST];
    for f in fields {
        set32(f + 0x134, amount::MONEY)
    }
    assert!(amount::shown(IMAGE, page, 100, 22));
    put(FIRST + 0x153, [0]);
    assert!(!amount::shown(IMAGE, page, 110, 22));
    put(FIRST + 0x153, [1]);
    assert!(!amount::shown(IMAGE, page, 150, 22));
    assert!(amount::shown(IMAGE, page, 160, 23));
    word(TABLE + 4 * 8, LIST);
    assert!(!amount::shown(IMAGE, page, 200, 23));
    word(TABLE + 4 * 8, FIRST);
    kids(LIST, &[FIRST, FIRST, SECOND]);
    assert!(!amount::shown(IMAGE, page, 500, 23));
    kids(LIST, &[FIRST, SECOND]);
    set32(GROUP + 0x134, amount::MONEY);
    assert!(!amount::shown(IMAGE, page, 800, 23));
    set32(GROUP + 0x134, 0);
    rect(SECOND, [700., 300., 30., 40.]);
    assert!(!amount::shown(IMAGE, page, 1100, 23));
    rect(SECOND, [345., 110., 30., 40.]);
    let mut f = Finger::default();
    tick(&mut f, 1400, false, (0, 0), true);
    assert!(sample(true, 1401).unwrap().amount);
    set32(SECOND + 0x134, 0);
    tick(&mut f, 1450, false, (0, 0), true);
    assert!(!sample(true, 1451).unwrap().amount);
    tick(&mut f, 1500, false, (0, 0), false);
}
