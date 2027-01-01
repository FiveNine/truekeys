// Local phone jobs never run against a real game. Serialise access to
// the module's UI registry while each fixture owns it.
use super::*;
const EXTRA: usize = 0xb000;
const XHOLDER: usize = 0xc000;
const XLIST: usize = 0xd000;
const XFIRST: usize = 0xe000;
const XSECOND: usize = 0xf000;
fn another_list(one: Rect, two: Rect) {
    set32(SC + 0x12e4, 9);
    for (idx, (w, parent)) in [(XLIST, GROUP), (XFIRST, XLIST), (XSECOND, XLIST)]
        .into_iter()
        .enumerate()
    {
        put(w, (IMAGE + 0x3000).to_le_bytes());
        word(w + 0x70, parent);
        put(w + 0x153, [1]);
        put(w + 0x155, [1]);
        word(w + 0x78, w + 0x220);
        set32(w + 0x130, (idx + 6) as u32);
        word(TABLE + (idx + 6) * 8, w);
    }
    kids(GROUP, &[TOP, LIST, XLIST]);
    kids(XLIST, &[XFIRST, XSECOND]);
    rect(XLIST, [0., 0., 864., 1536.]);
    rect(XFIRST, one);
    rect(XSECOND, two);
    put(EXTRA, (IMAGE + CONTROLLER).to_le_bytes());
    word(EXTRA + 0x30, XHOLDER);
    word(XHOLDER + 0x10, XLIST);
    word(EXTRA + 0x48, INPUT);
    set32(EXTRA + 0x1a8, 1);
    put(EXTRA + 0x1b1, [1]);
    // Only the fixture receives this event.
    unsafe {
        on_focus(addr(EXTRA + 0x78), 0, addr(XFIRST), 0, 0);
    }
}
fn open_probe() -> Finger {
    build(864., 1536.);
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    tick(&mut f, 30, false, (0, 0), true);
    f
}
fn first_ready() -> Finger {
    let mut f = open_probe();
    tick(&mut f, 45, true, (0, 0), true);
    tick(&mut f, 60, false, (0, 0), true);
    assert_eq!(LINK.lock().display.hit, Hit::Ready);
    f
}
fn held_probe() -> Finger {
    let mut f = open_probe();
    let mut first = 0;
    for t in (45..=450).step_by(15) {
        let out = tick(&mut f, t, true, (0, 0), true);
        if out.tapped {
            first = t;
        }
    }
    assert_eq!(first, 420);
    f
}
#[test]
fn stationary_first_item_is_confirmed_once_when_ready() {
    let _job = ui_job();
    let mut f = first_ready();
    let out = tick(&mut f, 75, false, (0, 0), true);
    assert!(out.accept && out.tapped);
    assert_eq!(SELECT.get(), 0);
}
#[test]
fn focus_changed_during_update_invalidates_ready() {
    let _job = ui_job();
    let mut f = first_ready();
    // The game's update runs after point() returned and before the next input.
    unsafe {
        on_focus(addr(CTRL + 0x78), 0, addr(SECOND), 1, 0);
        on_pass(addr(SC));
    }
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
    let out = tick(&mut f, 75, false, (0, 0), true);
    observe(
        !out.accept && !out.tapped,
        format!("accepted SECOND on a ticket for FIRST: {out:?}"),
    );
}
#[test]
fn releasing_a_confirmed_hold_releases_accept() {
    let _job = ui_job();
    let mut f = held_probe();
    let out = tick(&mut f, 465, false, (0, 0), true);
    observe(
        !out.accept,
        format!("left was released after 420 ms contact but Accept is still high: {out:?}"),
    );
}
#[test]
fn same_root_new_app_stops_held_accept() {
    let _job = ui_job();
    let mut f = held_probe();
    put(LIST + 0x153, [0]);
    put(CTRL + 0x1b1, [0]);
    another_list([20., 200., 260., 100.], [20., 400., 260., 100.]);
    unsafe {
        on_pass(addr(SC));
    }
    let mut out = Output::default();
    for t in (465..=780).step_by(15) {
        out = tick(&mut f, t, true, (0, 0), true);
    }
    observe(
        !out.accept,
        format!("still accepting 330 ms after old app hidden: {out:?}"),
    );
}
#[test]
fn same_root_new_app_cancels_swipe_queue() {
    let _job = ui_job();
    let mut f = open_probe();
    tick(&mut f, 45, true, (0, 0), true);
    let down = tick(&mut f, 60, true, (0, -300), true);
    assert!(down.dragged && down.direction.is_some());
    tick(&mut f, 75, false, (0, 0), true);
    put(LIST + 0x153, [0]);
    put(CTRL + 0x1b1, [0]);
    another_list([20., 200., 260., 100.], [20., 400., 260., 100.]);
    unsafe {
        on_pass(addr(SC));
    }
    let out = tick(&mut f, 180, false, (0, 0), true);
    observe(
        out.direction.is_none(),
        format!("queued swipe advanced a row in new app: {out:?}"),
    );
}
#[test]
fn physical_down_in_first_live_frame_is_not_a_carry_in() {
    let _job = ui_job();
    build(864., 1536.);
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    assert!(sample(true, 20).is_some());
    let mut count = 0;
    for t in (30..=450).step_by(15) {
        let out = tick(&mut f, t, t == 30, (0, 0), true);
        count += usize::from(out.tapped);
    }
    observe(
        count == 1,
        format!("new button edge was swallowed in first live frame, count={count}"),
    );
}
#[test]
fn new_app_hidden_background_cannot_beat_foreground_button() {
    let _job = ui_job();
    let mut f = open_probe();
    // A small icon in the old app lies beneath the larger modal's first button.
    // The entire old app is wider than the popup and still visible at the edges.
    rect(FIRST, [190., 380., 40., 40.]);
    rect(SECOND, [600., 1000., 180., 200.]);
    another_list([130., 350., 160., 100.], [130., 500., 160., 100.]);
    // Make the centre of the popup lie within the bounding box of the old controls.
    unsafe {
        on_pass(addr(SC));
    }
    let out = tick(&mut f, 45, true, (0, 0), true);
    assert_eq!(out.pointer.unwrap().at, [210., 400.]);
    tick(&mut f, 60, false, (0, 0), true);
    let out = tick(&mut f, 75, false, (0, 0), true);
    observe(
        out.accept && out.tapped,
        format!("front button was lost because the back icon won before filtering: {out:?}"),
    );
}
#[test]
fn side_by_side_controls_are_not_a_dialog() {
    let _job = ui_job();
    let mut f = open_probe();
    // Two isolated selectable chips of the old list, with an independent column in between.
    rect(FIRST, [90., 350., 120., 100.]);
    rect(SECOND, [650., 350., 120., 100.]);
    another_list([360., 350., 100., 100.], [480., 350., 100., 100.]);
    unsafe {
        on_pass(addr(SC));
    }
    let out = tick(&mut f, 45, true, (-160, 0), true);
    assert_eq!(out.pointer.unwrap().at, [154., 400.]);
    tick(&mut f, 60, false, (0, 0), true);
    let out = tick(&mut f, 75, false, (0, 0), true);
    observe(
        out.accept && out.tapped,
        format!("nonoverlapping controls blocked by list union test: {out:?}"),
    );
}
#[test]
fn hold_movement_after_confirmation_does_not_get_stuck() {
    let _job = ui_job();
    let mut f = held_probe();
    let out = tick(&mut f, 465, true, (0, -135), true);
    observe(
        !out.accept,
        format!("drag after long contact still holds Accept: {out:?}"),
    );
}
#[test]
fn stable_surface_with_no_candidates_does_not_swallow_clicks_forever() {
    let _job = ui_job();
    let mut f = open_probe();
    // Top layer lives, but no candidates exist on this app. There is no loss of paint.
    put(FIRST + 0x153, [0]);
    put(SECOND + 0x153, [0]);
    put(CTRL + 0x1b1, [0]);
    let mut fallback = crate::phone_touch::MenuClick::default();
    for t in (45..=1200).step_by(15) {
        let live = sample(true, t).is_some();
        let out = tick(&mut f, t, t == 1050, (0, 0), true);
        if out.accept || fallback.step(t, t == 1050, !live, 120) {
            return;
        }
    }
    observe(
        false,
        "input stayed blocked by a painted overlay without any selectable item".to_string(),
    );
}

fn observe(ok: bool, detail: String) {
    assert!(ok, "{detail}");
}
#[test]
fn retry_at_same_blank_point_does_not_click_first() {
    let _job = ui_job();
    let mut f = open_probe();
    let first = tick(&mut f, 45, true, (148, 0), true);
    let blank = first.pointer.unwrap().at;
    assert!(blank[0] > 302.5 && blank[0] < 518.);
    tick(&mut f, 60, false, (0, 0), true);
    assert_eq!(LINK.lock().display.hit, Hit::Blank);
    assert!(!tick(&mut f, 75, false, (0, 0), true).accept);
    let retry = tick(&mut f, 90, true, (0, 0), true);
    let point = retry.pointer.map(|p| p.at);
    tick(&mut f, 105, false, (0, 0), true);
    let out = tick(&mut f, 120, false, (0, 0), true);
    observe(
        !out.accept,
        format!(
            "blank={blank:?} second down with no motion={point:?}, retry accepted FIRST: {out:?}"
        ),
    );
}
#[test]
fn inactive_follower_is_not_the_initial_home() {
    let _job = ui_job();
    let mut f = open_probe();
    another_list([750., 100., 90., 120.], [750., 300., 90., 120.]);
    put(EXTRA + 0x1b1, [0]);
    unsafe {
        on_pass(addr(SC));
    }
    let active = centre(ui_bounds(IMAGE, addr(FIRST)).unwrap());
    let home = sample(true, 44).unwrap().home;
    let mut tapped = 0;
    for t in (45..=465).step_by(15) {
        let out = tick(&mut f, t, t == 45, (0, 0), true);
        tapped += usize::from(out.tapped);
    }
    observe(
        home == Some(active) && tapped == 1,
        format!("inactive follower was home={home:?}, active={active:?}, tap count={tapped}"),
    );
}
#[test]
fn transient_refusal_can_recover() {
    let _job = ui_job();
    let mut f = open_probe();
    let pressed = tick(&mut f, 45, true, (270, 0), true);
    assert!(pressed.pointer.unwrap().held);
    SKIP.set(true);
    tick(&mut f, 60, false, (0, 0), true);
    SKIP.set(false);
    let mut tapped = 0;
    for t in (75..=465).step_by(15) {
        tapped += usize::from(tick(&mut f, t, false, (0, 0), true).tapped);
    }
    let requests = SELECT.get();
    observe(tapped==1,format!("one 15ms refusal stalled every later job, tap count={tapped}, nearest requests={requests}"));
}
#[test]
fn same_ticket_release_cannot_retarget_after_a_rejected_hold() {
    let _job = ui_job();
    let mut f = open_probe();
    SKIP.set(true);
    let mut request = None;
    for t in (45..=405).step_by(15) {
        let out = tick(
            &mut f,
            t,
            true,
            if t == 45 { (270, 0) } else { (0, 0) },
            true,
        );
        request = out.pointer;
    }
    let p = request.unwrap();
    assert!(p.held && p.ticket > 0);
    assert_eq!(LINK.lock().asked, Some((p.ticket, addr(SECOND))));
    // The previously focused first item moves underneath the rejected second item.
    let a = ui_bounds(IMAGE, addr(FIRST)).unwrap();
    let b = ui_bounds(IMAGE, addr(SECOND)).unwrap();
    rect(FIRST, b);
    rect(SECOND, a);
    let release = tick(&mut f, 420, false, (0, 0), true);
    let same = release
        .pointer
        .is_some_and(|r| r.ticket == p.ticket && r.at == p.at && !r.held);
    let out = tick(&mut f, 435, false, (0, 0), true);
    observe(!out.accept,format!("only held bit changed, same ticket+point={same}, rejected SECOND accepted FIRST: {out:?}"));
}
#[test]
fn wheel_cancel_then_first_new_click_does_not_disappear() {
    let _job = ui_job();
    let mut f = open_probe();
    let _ = f.step(
        Frame {
            now: 45,
            display: sample(true, 45).unwrap(),
            cancel: true,
            ..Default::default()
        },
        1.,
        120,
    );
    let mut tapped = 0;
    for t in (60..=480).step_by(15) {
        tapped += usize::from(tick(&mut f, t, t == 60, (0, 0), true).tapped);
    }
    observe(
        tapped == 1,
        format!("first fresh click immediately after wheel cancel, tap count={tapped}"),
    );
}

#[test]
fn reader_without_a_list_can_scroll_without_reusing_an_inbox_button() {
    let _job = ui_job();
    let mut f = open_probe();
    let inbox = LINK.lock().display.id;
    put(INPUT + 0x20, [0]);
    let reader = |f: &mut Finger, time, down, delta| tick_page(f, time, down, delta, true, true);
    reader(&mut f, 45, false, (0, 0));
    reader(&mut f, 60, false, (0, 0));
    let state = *LINK.lock();
    assert_ne!(
        state.display.id, 0,
        "a visible reader needs a gesture surface"
    );
    assert_ne!(state.display.id, inbox);
    assert_eq!(state.plane.owner, (0, 0));
    assert_eq!(state.display.home, None);
    reader(&mut f, 75, true, (0, 0));
    let swipe = reader(&mut f, 90, true, (0, -50));
    assert!(swipe.dragged && swipe.direction.and_then(|way| way.vertical()) == Some(false));
    for time in (105..300).step_by(15) {
        assert!(!reader(&mut f, time, false, (0, 0)).accept);
    }
    reader(&mut f, 300, true, (-175, -190));
    for time in (315..675).step_by(15) {
        assert!(!reader(&mut f, time, false, (0, 0)).accept);
    }
    assert_eq!(SELECT.get(), 0);
    put(INPUT + 0x20, [1]);
    tick(&mut f, 675, false, (0, 0), true);
    let again = *LINK.lock();
    assert_ne!(again.display.id, state.display.id);
    assert_eq!(again.plane.owner.0, addr(CTRL));
    assert_eq!(again.display.hit, Hit::Unknown);
}

#[test]
fn scroll_axis_alone_never_invents_a_hidden_or_foreign_phone_screen() {
    let _job = ui_job();
    for cancel in 0..4 {
        let mut f = open_probe();
        put(INPUT + 0x20, [0]);
        match cancel {
            0 => put(TOP + 0x153, [0]),
            1 => set32(SC + 0x12e4, 2),
            2 => word(TOP + 0x70, LIST),
            _ => set32(ROOT + 0x118, 0),
        }
        tick_page(&mut f, 45, false, (0, 0), true, true);
        tick_page(&mut f, 60, false, (0, -50), true, true);
        assert_eq!(LINK.lock().display.id, 0, "case {cancel}");
    }
}

// A layout change after point() need not send another focus event.
#[test]
fn ready_requires_the_same_widget_under_the_contact() {
    let _job = ui_job();
    for shift in [5., 432.] {
        let mut f = first_ready();
        let mut r = ui_bounds(IMAGE, addr(FIRST)).unwrap();
        r[0] += shift;
        rect(FIRST, r);
        unsafe { on_pass(addr(SC)) };
        let out = tick(&mut f, 75, false, (0, 0), true);
        assert_eq!(out.accept, shift == 5.);
        assert_eq!(out.tapped, shift == 5.);
    }
}

#[test]
fn removed_overlay_cannot_restore_a_flag_on_a_reused_address() {
    let _job = ui_job();
    for armed in [true, false] {
        let mut f = open_probe();
        tick(&mut f, 45, false, (1, 0), true);
        // A paint event for a different screen is irrelevant.
        unsafe { on_pass(addr(0x10000)) };
        assert_eq!(PAINTING.load(Ordering::Relaxed), addr(TOP));
        assert!(WAS_EMPTY.load(Ordering::Relaxed));
        put(TABLE + 2 * 8, 0usize.to_le_bytes());
        kids(GROUP, &[LIST]);
        tick(&mut f, 60, false, (0, 0), armed);
        assert_eq!(LINK.lock().display.id, 0);
        assert_eq!(PAINTING.load(Ordering::Relaxed), 0);
        assert!(!WAS_EMPTY.load(Ordering::Relaxed));
        word(TABLE + 2 * 8, TOP);
        kids(GROUP, &[TOP, LIST]);
        set32(TOP + 0x148, 0);
        tick(&mut f, 75, false, (0, 0), armed);
        assert_eq!(r32(addr(TOP + 0x148)) & DRAWS_NOTHING, 0);
    }
}

#[test]
fn replacement_cancels_ready_even_if_the_old_overlay_is_still_registered() {
    let _job = ui_job();
    for reparented in [false, true] {
        let mut f = first_ready();
        assert_eq!(PAINTING.load(Ordering::Relaxed), addr(TOP));
        let id = LINK.lock().display.id;
        set32(SC + 0x12e4, 7);
        word(TABLE + 6 * 8, EXTRA);
        put(EXTRA, (IMAGE + LAYER.0).to_le_bytes());
        set32(EXTRA + 0x130, 6);
        set32(EXTRA + 0x134, LAYER.1);
        set32(EXTRA + 0x148, DRAWS_NOTHING);
        word(EXTRA + 0x70, GROUP);
        put(EXTRA + 0x153, [1]);
        put(EXTRA + 0x155, [1]);
        kids(GROUP, &[EXTRA, LIST]);
        if reparented {
            word(TOP + 0x70, FIRST);
        }
        unsafe { on_pass(addr(SC)) };
        assert_ne!(LINK.lock().display.id, id);
        assert_eq!(LINK.lock().plane.layer, addr(EXTRA));
        // The replacement may paint a resting dot immediately. It must
        // never carry the outgoing focus, contact or confirmation.
        assert_eq!(PAINTING.load(Ordering::Relaxed), addr(EXTRA));
        assert!(LINK.lock().pending(60).is_none());
        assert!(LINK.lock().input.is_none());
        assert_eq!(LINK.lock().visual(60).unwrap().ticket, 0);
        let flag = r32(addr(TOP + 0x148)) & DRAWS_NOTHING;
        assert_eq!(flag != 0, !reparented);
        let out = tick(&mut f, 75, false, (0, 0), true);
        assert!(!out.accept && !out.tapped);
    }
}

#[test]
fn first_movement_is_kept_after_a_stationary_open() {
    let _job = ui_job();
    build(864., 1536.);
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    let moved = tick(&mut f, 52, false, (270, -1), true);
    assert!(!moved.tapped && !moved.accept);
    assert!(moved.pointer.is_some(), "lost first mouse report");
    let [x, y] = DRAWN.get();
    assert!((x - 626.4).abs() < 0.01 && (y - 459.2).abs() < 0.01);
}

#[test]
fn scrolling_under_a_stationary_pointer_only_picks_the_new_row_on_click() {
    let _job = ui_job();
    let mut f = open_probe();
    let at = DRAWN.get();
    // Move the first row away, and the second under the resting cursor.
    // The wheel must neither focus SECOND nor follow FIRST to its new place.
    rect(FIRST, [86., 40., 216., 170.]);
    rect(SECOND, [86., 310., 216., 305.]);
    for now in [45, 60, 75] {
        CLOCK.set(now);
        let display = sample_page(true, now, false).unwrap();
        let out = f.step(Frame { now, display, page_scroll: true, ..Default::default() }, 1., 80);
        assert!(!out.follow_selection && !out.accept && !out.back);
        publish(now, &out);
        paint_at(now);
        assert_eq!(DRAWN.get(), at);
        assert!(LINK.lock().pending(now).is_none());
    }
    for now in [90, 105] {
        let out = tick(&mut f, now, false, (0, 0), true);
        assert!(!out.accept && !out.tapped && out.direction.is_none());
        assert_eq!(DRAWN.get(), at);
    }
    assert_eq!(SELECT.get(), 0);
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(FIRST)));
    let mut taps = 0;
    for now in (120..=300).step_by(15) {
        let out = tick(&mut f, now, now == 120, (0, 0), true);
        taps += usize::from(out.tapped);
    }
    assert_eq!(taps, 1);
    assert_eq!(SELECT.get(), 1);
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
}

#[test]
fn a_hover_does_not_reanchor_the_cursor_when_a_row_animates() {
    let _job = ui_job();
    let mut f = open_probe();
    for time in [48, 64, 80] {
        tick(
            &mut f,
            time,
            false,
            if time == 48 { (270, 0) } else { (0, 0) },
            true,
        );
    }
    let before = DRAWN.get();
    assert!(before[0] > 610.);
    rect(SECOND, [550., 740., 232., 220.]);
    tick(&mut f, 96, false, (0, 0), true);
    tick(&mut f, 112, false, (0, 0), true);
    assert_eq!(
        DRAWN.get(),
        before,
        "repositioned UI must not drag the mouse to a different row"
    );
    assert!(!tick(&mut f, 128, true, (0, 0), true).accept);
    assert!(!tick(&mut f, 144, false, (0, 0), true).accept);
    assert!(!tick(&mut f, 160, false, (0, 0), true).accept);
}

fn cold_open() -> Finger {
    build(864., 1536.);
    // Live 023: table owns the overlay, not the root. The HUD and a
    // foreground app controller are live but no focus event has fired.
    put(TABLE, [0; 8]);
    *FOCUS.lock() = Recent::new();
    STACK.set(addr(CTRL));
    Finger::default()
}

#[test]
fn cold_home_has_a_cursor_before_the_first_key_or_mouse_report() {
    let _job = ui_job();
    for column in [0, 1] {
        let mut f = cold_open();
        set32(CTRL + 0x19c, column);
        for time in [15, 60, 120] {
            let out = tick(&mut f, time, false, (0, 0), true);
            assert!(!out.tapped && !out.accept && out.direction.is_none());
            assert_eq!(SELECT.get(), 0);
            assert_eq!(FOCUS.lock().0[0], (0, 0));
            assert_eq!(LINK.lock().plane.owner, (addr(CTRL), addr(LIST)));
            let pos = DRAWN.get();
            assert!(
                (pos[0] - 194.4 - 432. * column as f32).abs() < 0.05,
                "{pos:?}"
            );
        }
        // Move to the other icon. The rest position alone cannot choose it.
        let dx = if column == 0 { 270 } else { -270 };
        tick(&mut f, 140, true, (dx, 0), true);
        let mut taps = 0;
        for t in (155..540).step_by(15) {
            taps += tick(&mut f, t, false, (0, 0), true).tapped as usize;
        }
        assert_eq!(taps, 1);
        assert_eq!(
            FOCUS.lock().0[0].1,
            addr(if column == 0 { SECOND } else { FIRST })
        );
    }
}
#[test]
fn a_foreign_disabled_or_detached_tree_must_not_bootstrap_a_phone() {
    let _job = ui_job();
    for reject in 0..10 {
        let mut f = cold_open();
        match reject {
            0 => put(INPUT + 0x20, [0]),
            1 => put(CTRL + 0x1b1, [0]),
            2 => put(CTRL, (IMAGE + 0x3000).to_le_bytes()),
            3 => put(LIST + 0x155, [0]),
            4 => word(TOP + 0x70, LIST),
            5 => set32(TOP + 0x134, 0),
            6 => put(TABLE + 2 * 8, [0; 8]),
            7 => put(ROOT + 0x153, [0]),
            8 => set32(ROOT + 0x118, 0),
            _ => STACK.set(0),
        }
        for t in (15..175).step_by(15) {
            assert!(!tick(&mut f, t, t == 45, (0, 0), true).accept);
            assert_eq!(LINK.lock().display.id, 0, "case {reject}");
            assert_eq!(DRAWN.get(), [-1.; 2]);
        }
    }
}
#[test]
fn article_can_keep_an_embedded_screen_without_the_root_in_the_table() {
    let _job = ui_job();
    let mut f = open_probe();
    put(TABLE, [0; 8]);
    put(INPUT + 0x20, [0]);
    tick_page(&mut f, 45, false, (0, 0), true, true);
    assert_eq!(LINK.lock().plane.owner, (0, 0));
    assert!(LINK.lock().live(45).is_some());
    assert!(LINK.lock().input.is_none());
}

fn paint_at(time: u64) {
    CLOCK.set(time);
    // SAFETY: fixture-owned screens and draw callbacks only.
    unsafe {
        on_pass(addr(SC));
        let layer = REPAINT.replace(0);
        if layer != 0 {
            on_paint(layer, core::ptr::null_mut());
        }
    }
}

#[test]
fn cursor_sees_motion_between_input_and_paint_once_without_a_click() {
    let _job = ui_job();
    let mut f = open_probe();
    let start = DRAWN.get();
    LATE.set((270, -4));
    paint_at(36);
    let after = DRAWN.get();
    assert!((after[0] - start[0] - 432.).abs() < 0.01, "{after:?}");
    assert!((after[1] - start[1] + 6.4).abs() < 0.01);
    // Repeat UI passes before the next input poll. They do not accumulate
    // motion, consume it, or change the game's current item.
    let draws = DRAWS.load(Ordering::Relaxed);
    for time in 37..42 {
        paint_at(time);
        assert_eq!(DRAWN.get(), after);
        assert!(LINK.lock().pending(time).is_none());
    }
    assert_eq!(LATE.get(), (270, -4));
    assert_eq!(SELECT.get(), 0);
    let step = tick(&mut f, 45, false, LATE.replace((0, 0)), true);
    assert_eq!(step.pointer.unwrap().at, after);
    assert_eq!(DRAWN.get(), after);
    assert_eq!(
        DRAWS.load(Ordering::Relaxed),
        draws,
        "no duplicate paint on input commit"
    );
    assert!(!step.tapped && !step.accept);
}

#[test]
fn cursor_keeps_its_drawn_place_between_raw_drain_and_publish() {
    let _job = ui_job();
    let mut f = open_probe();
    let start = DRAWN.get();
    LATE.set((16, -12));
    paint_at(36);
    let moved = DRAWN.get();
    assert_ne!(moved, start);
    let display = sample_page(true, 38, false).unwrap();
    let delta = LATE.replace((0, 0));
    paint_at(39);
    assert_eq!(DRAWN.get(), moved);
    LATE.set((-100, 200));
    paint_at(40);
    assert_eq!(DRAWN.get(), moved);
    let out = f.step(
        Frame {
            now: 40,
            display,
            delta,
            ..Default::default()
        },
        1.,
        80,
    );
    publish(40, &out);
    paint_at(42);
    let next = DRAWN.get();
    assert!((next[0] - moved[0] + 160.).abs() < 0.01);
    assert!((next[1] - moved[1] - 320.).abs() < 0.01);
    assert!(!tick(&mut f, 45, false, LATE.replace((0, 0)), true).accept);
    assert_eq!(DRAWN.get(), next);
}

#[test]
fn late_motion_cannot_move_a_confirmation_or_revive_a_hidden_page() {
    let _job = ui_job();
    let mut f = first_ready();
    let pinned = DRAWN.get();
    LATE.set((270, 0));
    paint_at(66);
    // The released cursor is free, even if it has reached the other
    // item. The game's pending confirmation must stay at the first.
    let preview = DRAWN.get();
    assert!((preview[0] - pinned[0] - 432.).abs() < 0.01);
    assert_eq!(LINK.lock().input.unwrap().at, pinned);
    assert_eq!(LINK.lock().display.hit, Hit::Ready);
    let out = tick(&mut f, 75, false, LATE.replace((0, 0)), true);
    assert_eq!(DRAWN.get(), preview);
    assert!(out.tapped && out.accept);
    assert_eq!(SELECT.get(), 0);
    tick(&mut f, 96, false, (0, 0), false);
    LATE.set((100, 100));
    paint_at(100);
    assert_eq!(DRAWN.get(), [-1.; 2]);
    assert!(LINK.lock().pending(100).is_none());
}

#[test]
fn switching_apps_keeps_only_the_contact_position_until_navigation() {
    let _job = ui_job();
    let mut f = first_ready();
    let before = DRAWN.get();
    let old_id = LINK.lock().display.id;
    let out = tick(&mut f, 75, false, (0, 0), true);
    assert!(out.tapped && out.accept);
    // The app redraws after accepting. No one moved the mouse.
    assert_eq!(DRAWN.get(), before);
    put(LIST + 0x153, [0]);
    put(CTRL + 0x1b1, [0]);
    another_list([20., 200., 260., 100.], [20., 400., 260., 100.]);
    paint_at(80);
    for t in [90, 105, 120] {
        let out = tick(&mut f, t, false, (0, 0), true);
        assert!(!out.accept && !out.tapped && out.pointer.is_none());
        let link = *LINK.lock();
        assert_ne!(link.display.id, old_id);
        assert_eq!(link.display.ticket, 0);
        assert_eq!(link.display.hit, Hit::Unknown);
        assert!(link.pending(t).is_none());
        assert_eq!(DRAWN.get(), before);
    }
    let next = tick(&mut f, 135, false, (8, 2), true);
    let at = next.pointer.unwrap().at;
    assert!((at[0] - before[0] - 12.8).abs() < 0.001);
    assert!((at[1] - before[1] - 3.2).abs() < 0.001);
    let display = sample_page(true, 150, false).unwrap();
    let out = f.step(
        Frame {
            now: 150,
            display,
            cancel: true,
            ..Default::default()
        },
        1.,
        80,
    );
    publish(150, &out);
    paint_at(151);
    assert_eq!(
        DRAWN.get(),
        [150., 250.],
        "the wheel takes control of the highlight"
    );
    assert!(LINK.lock().pending(151).is_none());
}

#[test]
fn a_reopened_or_stale_surface_starts_at_its_own_current_item() {
    let _job = ui_job();
    for off in [true, false] {
        let mut f = open_probe();
        let first = DRAWN.get();
        tick(&mut f, 45, false, (32, 5), true);
        assert_ne!(DRAWN.get(), first);
        if off {
            tick(&mut f, 60, false, (0, 0), false);
        }
        tick(&mut f, if off { 75 } else { 376 }, false, (0, 0), true);
        assert_eq!(DRAWN.get(), first);
    }
}

fn make_grid() -> Finger {
    let mut f = open_probe();
    set32(SC + 0x12e4, 8);
    for (idx, tile) in [XFIRST, XSECOND].into_iter().enumerate() {
        put(tile, (IMAGE + 0x3000).to_le_bytes());
        word(tile + 0x70, LIST);
        put(tile + 0x153, [1]);
        put(tile + 0x155, [1]);
        set32(tile + 0x130, (idx + 6) as u32);
        word(TABLE + 8 * (idx + 6), tile);
        word(tile + 0x78, tile + 0x220);
        rect(tile, [86.4 + 432. * idx as f32, 800., 216., 307.2]);
    }
    kids(LIST, &[FIRST, SECOND, XFIRST, XSECOND]);
    tick(&mut f, 45, false, (0, 0), true);
    f
}

#[test]
fn dragging_over_app_tiles_follows_the_landing_tile_without_pressing_it() {
    let _job = ui_job();
    let mut f = make_grid();
    tick(&mut f, 60, true, (0, 0), true);
    let moving = tick(&mut f, 75, true, (270, 0), true);
    assert!(moving.dragged && moving.direction.is_none() && !moving.accept);
    let at = DRAWN.get();
    for t in (90..390).step_by(15) {
        let motion = tick(&mut f, t, false, (0, 0), true);
        assert!(!motion.accept && motion.direction.is_none() && !motion.tapped);
        assert_eq!(DRAWN.get(), at);
    }
    assert_eq!(SELECT.get(), 1);
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
    let mut taps = 0;
    for t in (390..600).step_by(15) {
        taps += usize::from(tick(&mut f, t, t == 390, (0, 0), true).tapped);
    }
    assert_eq!(taps, 1);
}

#[test]
fn a_row_of_controls_or_a_vertical_list_must_keep_its_swipes() {
    let _job = ui_job();
    for hide in [true, false] {
        let mut f = make_grid();
        for (i, tile) in [FIRST, SECOND, XFIRST, XSECOND].into_iter().enumerate() {
            if hide && i > 1 {
                put(tile + 0x153, [0]);
            }
            if !hide {
                rect(tile, [120., 100. + 120. * i as f32, 610., 110.]);
            }
        }
        tick(&mut f, 60, false, (0, 0), true);
        tick(&mut f, 75, true, (0, 0), true);
        let drag = tick(&mut f, 90, true, (0, -100), true);
        assert!(drag.dragged && drag.direction == Some(crate::phone_touch::Way::Down));
    }
}

#[test]
fn motion_while_the_accept_is_live_is_visible_but_does_not_activate_another_row() {
    let _job = ui_job();
    let mut f = first_ready();
    let start = DRAWN.get();
    let mut dx = 0;
    let mut dy = 0;
    for (time, x, y) in [
        (75, 15, 25),
        (90, 15, 50),
        (105, -10, 80),
        (120, 25, 10),
        (150, 0, 0),
    ] {
        let out = tick(&mut f, time, false, (x, y), true);
        dx += x;
        dy += y;
        assert_eq!(out.tapped, time == 75);
        assert!(out.accept && out.pointer.is_none());
        let pos = DRAWN.get();
        assert!(
            (pos[0] - start[0] - dx as f32 * 1.6).abs() < 0.01,
            "horizontal motion lost at {time}"
        );
        assert!(
            (pos[1] - start[1] - dy as f32 * 1.6).abs() < 0.01,
            "vertical motion lost at {time}"
        );
        assert!(LINK.lock().pending(time).is_none());
        assert_eq!(SELECT.get(), 0);
    }
    let pos = DRAWN.get();
    let out = tick(&mut f, 162, false, (0, 0), true);
    assert!(!out.accept && !out.tapped && out.direction.is_none());
    assert_eq!(DRAWN.get(), pos);
    assert_eq!(SELECT.get(), 0);
    let out = tick(&mut f, 172, false, (4, -5), true);
    assert!((out.pointer.unwrap().at[0] - pos[0] - 6.4).abs() < 0.01);
    assert!((DRAWN.get()[1] - pos[1] + 8.).abs() < 0.01);
}

#[test]
fn a_moving_release_keeps_the_target_pinned_until_paint_and_focus() {
    let _job = ui_job();
    let mut f = open_probe();
    let initial = DRAWN.get();
    tick(&mut f, 45, true, (0, 0), true);
    let released = tick(&mut f, 60, false, (0, 0), true).pointer.unwrap();
    // The UI can legitimately take several passes to acknowledge a
    // focus change. Simulate the gap without a second UI update.
    {
        let mut l = LINK.lock();
        l.display.ticket = 0;
        l.display.hit = Hit::Unknown;
    }
    for time in [70, 80, 90] {
        let display = sample(true, time).unwrap();
        let output = f.step(
            Frame {
                now: time,
                delta: (20, 8),
                display,
                ..Default::default()
            },
            1.,
            80,
        );
        assert_eq!(output.pointer, Some(released));
        publish(time, &output);
        paint_at(time);
        assert_eq!(LINK.lock().pending(time), Some(released));
        let expected_x = initial[0] + (time - 60) as f32 * 3.2;
        assert!(
            (DRAWN.get()[0] - expected_x).abs() < 0.01,
            "old point still drawn at {time}"
        );
    }
    LINK.lock().reply(91, released, Hit::Ready);
    let now = DRAWN.get();
    let out = tick(&mut f, 100, false, (0, 0), true);
    assert!(out.tapped && out.accept);
    assert_eq!(DRAWN.get(), now);
    assert_eq!(SELECT.get(), 0);
}

#[test]
fn recorded_motion_schedule_is_frame_independent_and_does_not_double_consume() {
    let _job = ui_job();
    let gain = crate::phone_touch::speed(None, false);
    // Reproducible synthetic report times. Keep a separate ideal trajectory
    // in integer device counts. Neither high report rates nor repeated paints
    // should change that trajectory at the instants we can paint.
    for hz in [125u64, 500, 1000, 8000] {
        for fps in [18u64, 19, 30, 60, 120, 144, 240] {
            let mut f = open_probe();
            let initial = DRAWN.get();
            let mut seen = [0i32; 2];
            let mut late_frames = 0;
            let mut max_lag = 0.;
            let position = |us: u64| -> [i32; 2] {
                let reports = us * hz / 1_000_000;
                let tick = reports * 1000 / hz;
                let triangle = |n: u64| (n as i32 % 240 - 120).abs();
                [120 - triangle(tick), triangle(tick * 3) - 120]
            };
            for frame in 1..=fps {
                let us = frame * 1_000_000 / fps;
                let late_us = us + 720_000 / fps;
                let now = 33 + us / 1000;
                let at = position(us);
                let display = sample(true, now).unwrap();
                LATE.set((0, 0));
                let out = f.step(
                    Frame {
                        now,
                        display,
                        delta: (at[0] - seen[0], at[1] - seen[1]),
                        ..Default::default()
                    },
                    gain,
                    80,
                );
                publish(now, &out);
                CLOCK.set(now);
                // SAFETY: standard phone test fixture, on the same thread.
                unsafe {
                    on_update(addr(SC), 1. / fps as f32, 1, 0);
                }
                let after = position(late_us);
                let motion = (after[0] - at[0], after[1] - at[1]);
                if motion != (0, 0) {
                    late_frames += 1;
                }
                LATE.set(motion);
                paint_at(33 + late_us / 1000);
                let dot = DRAWN.get();
                for n in 0..2 {
                    let dist = (dot[n] - initial[n] - after[n] as f32 * 128. / 70.).abs();
                    max_lag = f32::max(max_lag, dist);
                    assert!(dist<0.01,"{fps} fps, {hz} Hz, frame {frame}, expected {after:?}, actual {dot:?} from {initial:?} error {dist}");
                }
                assert!(!out.accept && !out.tapped && !out.dragged);
                seen = at;
            }
            std::println!("phone sample synthetic Hz={hz} fps={fps} frames={fps} late={late_frames} max_err_units={max_lag:.6}");
        }
    }
}

#[test]
fn release_feedback_can_decay_without_moving_a_tap_or_painting_forever() {
    let _job = ui_job();
    let mut f = first_ready();
    let at = DRAWN.get();
    assert_eq!(LINK.lock().drawn_pressure, 8);
    let mut last = 8;
    for time in [75, 90, 105, 150, 167, 197, 217, 230] {
        let out = tick(&mut f, time, false, (0, 0), true);
        assert_eq!(out.tapped, time == 75);
        assert_eq!(out.accept, time < 155);
        let strength = LINK.lock().drawn_pressure;
        assert!(strength <= last);
        last = strength;
        assert_eq!(DRAWN.get(), at);
    }
    assert_eq!(last, 0);
    let count = DRAWS.load(Ordering::Relaxed);
    tick(&mut f, 255, false, (0, 0), true);
    assert_eq!(DRAWS.load(Ordering::Relaxed), count);
}

#[test]
fn long_reader_layout_gap_keeps_only_the_position_on_the_same_phone() {
    let _job = ui_job();
    for (gap, close) in [(1180, false), (1800, false), (1180, true)] {
        let mut f = open_probe();
        tick(&mut f, 45, false, (48, 25), true);
        let at = DRAWN.get();
        let old = LINK.lock().display.id;
        put(INPUT + 0x20, [0]);
        for time in (60..gap).step_by(20) {
            let out = tick_page(&mut f, time, false, (0, 0), !close, false);
            assert!(!out.tapped && !out.accept);
            assert_eq!(LINK.lock().display.id, 0);
        }
        for time in [gap, gap + 15, gap + 30] {
            let out = tick_page(&mut f, time, false, (0, 0), true, true);
            assert!(!out.tapped && !out.accept);
        }
        let link = *LINK.lock();
        assert_ne!(link.display.id, old);
        assert!(link.pending(gap + 30).is_none());
        if !close && gap < 1300 {
            assert_eq!(
                DRAWN.get(),
                at,
                "losing the focused row on reader entry should not recenter"
            );
        } else {
            assert_ne!(DRAWN.get(), at, "no cross-session or indefinite position");
        }
    }
}

#[test]
fn inbox_focus_transfer_can_straddle_a_single_invisible_list_update() {
    let _job = ui_job();
    for (ending, expected) in [(0, true), (1, false), (2, false), (3, false), (4, false)] {
        let mut f = open_probe();
        tick(&mut f, 45, true, (270, 0), true);
        tick(&mut f, 60, false, (0, 0), true);
        // A native click across the suggested/SMS section boundary
        // has already moved focus. No child can be picked on the next
        // update, even though the row is visible on both paints.
        let prior = *LINK.lock();
        assert_eq!(prior.asked_list, addr(CTRL));
        assert_eq!(prior.asked.unwrap().1, addr(SECOND));
        assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
        put(FIRST + 0x155, [0]);
        put(SECOND + 0x155, [0]);
        CLOCK.set(75);
        unsafe {
            on_update(addr(SC), 0.016, 1, 0);
        }
        assert_ne!(LINK.lock().display.hit, Hit::Ready);
        if ending == 3 {
            CLOCK.set(90);
            unsafe {
                on_focus(addr(CTRL) + 0x78, 0, addr(FIRST), 1, 0);
                on_update(addr(SC), 0.016, 1, 0);
            }
        }
        put(FIRST + 0x155, [1]);
        put(SECOND + 0x155, [1]);
        if ending == 1 {
            rect(SECOND, [20., 20., 70., 70.]);
        }
        if ending == 2 {
            put(INPUT + 0x20, [0]);
        }
        if ending == 4 {
            tick(&mut f, 90, false, (0, 0), false);
        }
        let mut pressed = 0;
        for t in (110..510).step_by(25) {
            let out = tick(&mut f, t, false, (0, 0), true);
            pressed += usize::from(out.tapped);
            assert!(!out.back);
        }
        assert_eq!(pressed, usize::from(expected), "ending {ending}");
        assert_eq!(SELECT.get(), 1, "do not select any second time");
    }
}

#[test]
fn phone_nearest_moves_a_single_highlight_only_after_the_selection_is_real() {
    let _job = ui_job();
    for mode in 0..5 {
        build(864., 1536.);
        let mut f = Finger::default();
        tick(&mut f, 15, false, (0, 0), true);
        tick(&mut f, 30, false, (0, 0), true);
        tick(&mut f, 45, false, (270, 0), true);
        SKIP.set(mode == 1);
        tick(&mut f, 60, false, (0, 0), true);
        assert_eq!(DESELECTED.get(), 0);
        match mode {
            2 => put(FIRST + 0x155, [0]),
            3 => word(FIRST + 0x70, GROUP),
            4 => CLEAR_READY.store(false, Ordering::Release),
            _ => {}
        }
        tick(&mut f, 75, false, (0, 0), true);
        tick(&mut f, 90, false, (0, 0), true);
        assert_eq!(DESELECTED.get(), if mode == 0 { addr(FIRST) } else { 0 });
        if mode == 0 {
            assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
        }
    }
}

/// At 20 Hz, even one extra paint costs roughly 50 ms. Hover must
/// not require two consecutive stationary samples on a moving mouse.
#[test]
fn phone_continuous_hover_keeps_up_without_activating_anything() {
    let _job = ui_job();
    let mut f = open_probe();
    for (i, x) in [88, 160, 12, 4, 7, 3].into_iter().enumerate() {
        let output = tick(&mut f, 80 + i as u64 * 50, false, (x, 0), true);
        assert!(!output.tapped && !output.accept && !output.back);
    }
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
    assert_eq!(SELECT.get(), 1);
    assert_eq!(DESELECTED.get(), addr(FIRST));
}

#[test]
fn phone_paint_previews_positioned_input_and_respects_relative_priority() {
    use crate::phone_absolute::{note, stop, take};
    let _job = ui_job();
    let mut f = open_probe();
    let id = LINK.lock().display.id;
    let origin = DRAWN.get();
    let poll = |page, d| take(page, || d, || Some([2560, 1080])).1;
    assert_eq!(poll(id, (0, 0)).delta, (0, 0));
    note(12, 1, 0, [20000, 22000], || unreachable!());
    note(12, 1, 0, [21800, 21000], || unreachable!());
    assert_eq!(
        crate::phone_absolute::preview(id.wrapping_add(1), (0, 0)).0,
        (0, 0)
    );
    // A positioned event arriving after a relative poll uses its own gain.
    LINK.lock().preview_speed = Some([2., 1.]);
    paint_at(37);
    let preview = DRAWN.get();
    assert!(
        (preview[0] - origin[0] - 160.).abs() < 0.01,
        "{origin:?} -> {preview:?}"
    );
    assert!((preview[1] - origin[1] + 36.8).abs() < 0.01);
    for t in 38..43 {
        paint_at(t);
        assert_eq!(DRAWN.get(), preview);
        assert_eq!(SELECT.get(), 0);
    }
    let sample = poll(id, (0, 0));
    assert_eq!(sample.delta, (100, -23));
    let out = tick(&mut f, 45, false, sample.delta, true);
    assert_eq!(out.pointer.unwrap().at, preview);
    paint_at(46);
    assert_eq!(DRAWN.get(), preview);

    note(12, 1, 0, [23100, 21000], || unreachable!());
    LATE.set((-35, 13));
    paint_at(50);
    let raw = crate::phone_touch::advance(preview, [-56., 20.8]);
    assert_eq!(DRAWN.get(), raw);
    let sample = poll(id, LATE.replace((0, 0)));
    assert_eq!(sample.delta, (-35, 13));
    tick(&mut f, 60, false, sample.delta, true);
    paint_at(61);
    assert_eq!(DRAWN.get(), raw);
    assert_eq!(poll(id, (0, 0)).delta, (0, 0));
    note(12, 1, 0, [10000, 21000], || unreachable!());
    note(12, 1, 0, [11600, 21000], || unreachable!());
    stop();
    paint_at(65);
    assert_eq!(DRAWN.get(), raw);
}

#[test]
fn phone_idle_home_recovers_from_opening_canvas_refresh_then_goes_quiet() {
    let _job = ui_job();
    let mut f = make_grid();
    assert!(LINK.lock().display.grid);
    for round in 0..3 {
        let start = 50 + round * 3200;
        let shown = DRAWN.get();
        let first = DRAWS.load(Ordering::Relaxed);
        assert!(shown[0] > 0.);
        // The phone animation can clear already submitted content before
        // the home screen becomes visible. Do not require a key or motion.
        for tick_no in 1..=60 {
            if tick_no == 1 || tick_no == 4 || tick_no == 10 {
                DRAWN.set([-1., -1.]);
            }
            if tick_no == 20 {
                set32(TOP + 0x148, DRAWS_NOTHING);
                DRAWN.set([-1., -1.]);
            }
            let v = tick(&mut f, start + 50 * tick_no, false, (0, 0), true);
            assert!(!v.tapped && !v.accept && !v.back && SELECT.get() == 0);
            if matches!(tick_no, 3 | 9 | 18 | 20 | 60) {
                assert_eq!(DRAWN.get(), shown, "round={round} frame={tick_no}");
                assert_eq!(r32(addr(TOP + 0x148)) & DRAWS_NOTHING, 0);
            }
        }
        let again = DRAWS.load(Ordering::Relaxed);
        assert!(again - first <= 10, "still repainting: {}", again - first);
        tick(&mut f, start + 3060, false, (0, 0), true);
        assert_eq!(DRAWS.load(Ordering::Relaxed), again);
        tick(&mut f, start + 3100, false, (0, 0), false);
        tick(&mut f, start + 3150, false, (0, 0), true);
        tick(&mut f, start + 3200, false, (0, 0), true);
    }
}

#[test]
fn phone_confirmed_long_press_does_not_look_like_an_early_release() {
    let _job = ui_job();
    let mut f = held_probe();
    let still = DRAWN.get();
    for ms in (465..=765).step_by(30) {
        let out = tick(&mut f, ms, true, (0, 0), true);
        assert!(out.accept && !out.tapped);
        let link = LINK.lock();
        let dot = link.visual(ms).unwrap();
        assert!(
            dot.held && !dot.confirm && dot.ticket == 0,
            "lost hold feedback {dot:?}"
        );
        assert_eq!(link.pressure(ms), 8);
        assert_eq!(DRAWN.get(), still);
    }
    let end = tick(&mut f, 780, true, (57, -85), true);
    assert!(!end.accept && !end.tapped && end.direction.is_none());
    assert!((DRAWN.get()[0] - (still[0] + 91.2)).abs() < 0.02);
    assert!((DRAWN.get()[1] - (still[1] - 136.)).abs() < 0.02);
    let end = tick(&mut f, 815, false, (0, 0), true);
    assert!(!end.accept && !end.tapped && end.direction.is_none());
    assert_eq!(SELECT.get(), 0);
}

#[test]
fn phone_late_motion_during_confirmation_moves_only_the_visible_dot() {
    let _job = ui_job();
    let mut f = open_probe();
    let initial = DRAWN.get();
    tick(&mut f, 45, true, (0, 0), true);
    let released = tick(&mut f, 60, false, (0, 0), true).pointer.unwrap();
    assert_eq!(released.at, initial);
    assert!(released.confirm && !released.held);
    LATE.set((150, 40));
    paint_at(66);
    let moved = DRAWN.get();
    assert!(
        (moved[0] - initial[0] - 240.).abs() < 0.01,
        "no response after release: {initial:?} -> {moved:?}"
    );
    assert!((moved[1] - initial[1] - 64.).abs() < 0.01);
    for time in 67..72 {
        paint_at(time);
        assert_eq!(DRAWN.get(), moved);
    }
    assert_eq!(LINK.lock().input, Some(released));
    assert_eq!(SELECT.get(), 0);
    let out = tick(&mut f, 75, false, LATE.replace((0, 0)), true);
    assert!(out.tapped && out.accept && !out.back);
    assert_eq!(DRAWN.get(), moved);
    assert_eq!(SELECT.get(), 0);
    tick(&mut f, 90, false, (0, 0), true);
    assert_eq!(DRAWN.get(), moved);
}

#[test]
fn phone_does_not_preview_through_an_unpainted_contact() {
    let _job = ui_job();
    let mut f = open_probe();
    let from = DRAWN.get();
    let frame = Frame {
        now: 45,
        display: sample(true, 45).unwrap(),
        left: true,
        edges: crate::phone_touch::Edges {
            down: Some((270, 0)),
            up: Some((270, 0)),
        },
        delta: (270, 0),
        ..Default::default()
    };
    let out = f.step(frame, 1., 80);
    let request = out.pointer.unwrap();
    assert!(request.confirm && !request.held && request.at != from);
    publish(45, &out);
    assert!(LINK.lock().pending(45).is_none());
    LATE.set((-120, 30));
    paint_at(49);
    assert_eq!(DRAWN.get(), request.at);
    assert_eq!(LINK.lock().pending(49), Some(request));
    assert_eq!(SELECT.get(), 0);
    LATE.set((0, 0));
}

#[test]
fn phone_accessibility_prefs_are_optional_and_reject_bad_values() {
    for style in [
        "phone_touch_colour = 0x32FAc2",
        "phone_touch_color = 3399FF",
        "phone_touch_opacity = 0.65",
        "phone_touch_size = 1.35",
    ] {
        let (_, notes) = crate::config::Config::parse(&alloc::format!("[mouse]\n{style}\n"));
        assert!(notes.is_empty(), "{style} {notes:?}");
    }
    for style in [
        "phone_touch_colour = ffffffff",
        "phone_touch_colour = +00000",
        "phone_touch_color = CZ0000",
        "phone_touch_opacity = -0.1",
        "phone_touch_size = NaN",
        "phone_touch_size = 0",
    ] {
        let (_, notes) = crate::config::Config::parse(&alloc::format!("[mouse]\n{style}\n"));
        assert!(!notes.is_empty(), "{style} silently accepted");
    }
}

#[test]
fn phone_custom_dot_repaints_without_stealing_focus_and_survives_reopen() {
    let _job = ui_job();
    let mut f = open_probe();
    let original = DRAWN.get();
    assert_eq!(RINGS.with_borrow(|r| r[1]), (50., 0xeeff_ffff));
    let (cfg, notes) = crate::config::Config::parse(
        "[mouse]\nphone_touch_color=0x33ffcc\nphone_touch_opacity=0.5\nphone_touch_size=1.5\n",
    );
    assert!(notes.is_empty());
    appearance(cfg.mouse.phone_dot);
    for (time, on) in [(45, true), (60, false), (75, true), (90, true)] {
        let out = tick(&mut f, time, false, (0, 0), on);
        assert!(!out.accept && !out.tapped);
        if on {
            assert_eq!(RINGS.with_borrow(|r| r[1]), (75., 0x7733_ffcc));
            assert_eq!(DRAWN.get(), original);
        }
    }
    let taps = TAPS.load(Ordering::Relaxed);
    let drawn = DRAWS.load(Ordering::Relaxed);
    tick(&mut f, 105, false, (0, 0), true);
    assert_eq!(DRAWS.load(Ordering::Relaxed), drawn);
    assert_eq!(TAPS.load(Ordering::Relaxed), taps);
    assert_eq!(SELECT.get(), 0);
    appearance(Default::default());
}

#[test]
fn phone_home_receives_only_free_travel_while_being_raised() {
    let _job = ui_job();
    for cause in 0..6 {
        let mut f = make_grid();
        let origin = DRAWN.get();
        tick(&mut f, 75, false, (0, 0), false);
        // No UI view is available yet. The first drain can predate the HUD.
        for (idx, (time, delta)) in [(90, (800, -450)), (165, (60, 40)), (210, (-20, 40))]
            .into_iter()
            .enumerate()
        {
            assert!(sample(true, time).is_none());
            let free = !(idx == 1 && cause == 1);
            raising(time, free, delta, 1.0);
            publish(time, &Output::default());
        }
        if cause == 2 {
            sample(false, 220);
            sample(true, 225);
            publish(225, &Output::default());
        }
        if cause == 3 {
            kids(LIST, &[FIRST, SECOND]);
        }
        if cause == 4 {
            sample(true, 670);
            publish(670, &Output::default());
        }
        if cause == 5 {
            raising(214, false, (0, 0), 1.0);
        }
        let when = if cause == 4 { 680 } else { 235 };
        paint_at(when);
        let expected = if cause == 0 {
            [origin[0] + 64., origin[1] + 128.]
        } else {
            origin
        };
        assert_eq!(DRAWN.get(), expected, "case={cause}");
        assert!(LINK.lock().pending(when).is_none());
        for n in 1..=4 {
            paint_at(when + 5 * n);
            assert_eq!(DRAWN.get(), expected, "case={cause}, n={n}");
        }
        assert_eq!(SELECT.get(), 0);
    }
}

#[test]
fn phone_reopen_forgets_previous_icon_when_the_home_grid_reuses_its_controller() {
    let _job = ui_job();
    for start in [FIRST, SECOND] {
        let mut f = make_grid();
        STACK.set(addr(CTRL));
        let stale = if start == FIRST { XSECOND } else { FIRST };
        FOCUS.lock().set(addr(CTRL), addr(stale));
        tick(&mut f, 60, false, (0, 0), true);
        tick(&mut f, 80, false, (0, 0), false);
        set32(CTRL + 0x19c, u32::from(start == SECOND));
        set32(CTRL + 0x1a0, 0);
        for now in [500, 550, 601, 900, 950] {
            let output = tick(&mut f, now, false, (0, 0), true);
            assert!(!output.tapped && !output.accept && output.direction.is_none());
            let pos = DRAWN.get();
            let x = if start == FIRST { 194.4 } else { 626.4 };
            assert!((pos[0] - x).abs() < 0.05 && pos[1] < 800., "{pos:?}");
            assert_eq!(SELECT.get(), 0);
            assert!(!FOCUS.lock().0.contains(&(addr(CTRL), addr(stale))));
        }
    }
}

#[test]
fn first_free_motion_across_an_unbroken_surface_is_not_lost_or_applied_twice() {
    let _job = ui_job();
    let mut f = first_ready();
    let before = DRAWN.get();
    let out = tick(&mut f, 75, false, (0, 0), true);
    assert!(out.tapped && out.accept);
    put(LIST + 0x153, [0]);
    put(CTRL + 0x1b1, [0]);
    another_list([20., 200., 260., 100.], [20., 400., 260., 100.]);
    paint_at(80);
    let motion = tick(&mut f, 90, false, (10, -5), true);
    assert!(!motion.accept && !motion.tapped && !motion.back);
    let at = motion.pointer.expect("first app frame has new motion").at;
    assert_eq!(at, [before[0] + 16., before[1] - 8.]);
    let rest = tick(&mut f, 105, false, (0, 0), true);
    assert!(!rest.accept && !rest.tapped && !rest.back);
    assert_eq!(DRAWN.get(), at);
}

#[test]
fn first_motion_over_a_painted_icon_grid_moves_the_ring_in_the_same_update() {
    let _job = ui_job();
    let mut f = make_grid();
    assert!(LINK.lock().display.grid);
    let old_drawn = DRAWN.get();
    let event = tick(&mut f, 95, false, (270, 0), true);
    assert!(!event.accept && !event.back && !event.tapped);
    assert_ne!(DRAWN.get(), old_drawn);
    assert_eq!(SELECT.get(), 1, "an idle grid was already drawn last frame");
    assert_eq!(FOCUS.lock().0[0], (addr(CTRL), addr(SECOND)));
    for t in [145, 195, 245] {
        let out = tick(&mut f, t, false, (0, 0), true);
        assert!(!out.accept && !out.tapped && !out.back);
    }
    assert_eq!(SELECT.get(), 1);
}

#[test]
fn notification_focus_keeps_home_tiles_targetable_without_anchoring_to_an_app() {
    let _job = ui_job();
    let mut f = open_probe();
    another_list([48., 160., 768., 260.], [0., 0., 1., 1.]);
    kids(XLIST, &[XFIRST]);
    put(CTRL + 0x1b1, [0]);
    const I3: usize = 0x10000;
    const I4: usize = 0x11000;
    for (idx, tile) in [I3, I4].into_iter().enumerate() {
        put(tile, (IMAGE + 0x3000).to_le_bytes());
        word(tile + 0x70, LIST);
        put(tile + 0x153, [1]);
        put(tile + 0x155, [1]);
        set32(tile + 0x130, (9 + idx) as u32);
        word(TABLE + 8 * (9 + idx), tile);
        word(tile + 0x78, tile + 0x220);
    }
    set32(SC + 0x12e4, 11);
    kids(LIST, &[FIRST, SECOND, I3, I4]);
    for (i, w) in [FIRST, SECOND, I3, I4].into_iter().enumerate() {
        rect(
            w,
            [
                96. + 176. * (i % 2) as f32,
                515. + 176. * (i / 2) as f32,
                144.,
                144.,
            ],
        );
    }
    tick(&mut f, 60, false, (0, 0), true);
    let display = LINK.lock().display;
    assert_eq!(display.home, Some([432., 290.]));
    assert!(display.launcher && display.grid);
    assert_eq!(LINK.lock().plane.owner, (addr(EXTRA), addr(XLIST)));
    assert_eq!(SELECT.get(), 0);
    const NAV: usize = 0x10800;
    put(NAV, (IMAGE + 0x3000).to_le_bytes());
    word(NAV + 0x48, INPUT);
    word(NAV + 0x60, NAV + 0x100);
    put(NAV + 0x68, 2u16.to_le_bytes());
    word(NAV + 0x100, CTRL);
    word(NAV + 0x108, EXTRA);
    word(CTRL + 0x70, NAV);
    word(EXTRA + 0x70, NAV);
    STACK.set(addr(NAV));
    *FOCUS.lock() = Recent::new();
    tick(&mut f, 70, false, (0, 0), true);
    assert!(LINK.lock().display.launcher, "no focus callback yet");
    // Invisible grid, unrelated full-size modal and ordinary gallery all stay outside.
    put(LIST + 0x153, [0]);
    tick(&mut f, 80, false, (0, 0), true);
    assert!(!LINK.lock().display.launcher);
    put(LIST + 0x153, [1]);
    rect(XFIRST, [48., 160., 768., 1050.]);
    tick(&mut f, 100, false, (0, 0), true);
    assert!(!LINK.lock().display.launcher);
    rect(XFIRST, [48., 160., 768., 260.]);
    rect(FIRST, [96., 555., 144., 144.]);
    tick(&mut f, 120, false, (0, 0), true);
    assert!(!LINK.lock().display.launcher);
    put(CTRL + 0x48, [0; 8]);
    rect(FIRST, [96., 515., 144., 144.]);
    tick(&mut f, 140, false, (0, 0), true);
    assert!(!LINK.lock().display.launcher);
}

#[test]
fn phone_reopen_after_grid_teardown_and_delayed_close_hint_uses_live_selection() {
    let _job = ui_job();
    for after_close in [false, true] {
        let mut f = make_grid();
        STACK.set(addr(CTRL));
        FOCUS.lock().set(addr(CTRL), addr(SECOND));
        tick(&mut f, 60, false, (0, 0), true);
        assert!(DRAWN.get()[0] > 600.);
        // 023 can detach the screen before the input step disarms.
        put(TOP + 0x153, [0]);
        tick(&mut f, 72, false, (0, 0), true);
        tick(&mut f, 89, false, (0, 0), false);
        if after_close {
            unsafe { on_focus(addr(CTRL + 0x78), 0, addr(SECOND), 1, 0) }
        }
        // A different controller from another HUD must keep its hint.
        FOCUS.lock().set(addr(EXTRA), addr(XLIST));
        put(TOP + 0x153, [1]);
        set32(CTRL + 0x19c, 0);
        set32(CTRL + 0x1a0, 0);
        for t in [520, 580, 750] {
            let next = tick(&mut f, t, false, (0, 0), true);
            assert!(!next.accept && !next.tapped && next.direction.is_none());
            let pos = DRAWN.get();
            assert!(
                (pos[0] - 194.4).abs() < 0.05 && pos[1] < 800.,
                "after close {after_close} {pos:?}"
            );
            assert!(!FOCUS.lock().0.contains(&(addr(CTRL), addr(SECOND))));
            assert!(FOCUS.lock().0.contains(&(addr(EXTRA), addr(XLIST))));
            assert_eq!(SELECT.get(), 0);
        }
        unsafe { on_focus(addr(CTRL + 0x78), 0, addr(SECOND), 1, 0) }
        tick(&mut f, 800, false, (0, 0), true);
        assert!(DRAWN.get()[0] > 600., "real arrows remain active");
    }
}
