//! Native 023, using the measured phone-space rectangles at two scales.
use super::*;
const SHELF: usize = 0xb000;
const STACK: usize = SHELF + 4 * 0x400;
const PAGE: usize = STACK + 0x400;
const SHEET: usize = PAGE + 0x400;
const BAR: usize = SHEET + 0x400;
const ARROW: usize = BAR + 0x400;
const TEXT: usize = ARROW + 0x400;
fn header(scale: f32, article: bool) -> Finger {
    build(864. * scale, 1536. * scale);
    let values = [
        (0x619f590, 0xa84317f8),
        (0x6310470, 0x6c263a04),
        (0x6312440, 0x99f5300f),
        (0x6310470, 0xe5c21e6d),
        (0x6310470, 0x4eb90d2b),
        (0x61a1ac0, if article { 0x4cb78b46 } else { 0x64c655b3 }),
        (0x63100a0, if article { 0xdfaacb0a } else { 0xf6b99db0 }),
        (0x63100a0, if article { 0x15ec296b } else { 0x58276a6f }),
        (0x619dba0, 0x09ca6c8e),
        (0x61a2c90, 0x15efae24),
    ];
    set32(SC + 0x12e4, 16);
    for (idx, (kind, hash)) in values.into_iter().enumerate() {
        let w = SHELF + idx * 0x400;
        let parent = match w {
            SHELF => ROOT,
            TEXT => BAR,
            _ => w - 0x400,
        };
        put(w, (IMAGE + kind).to_le_bytes());
        word(w + 0x70, parent);
        put(w + 0x153, [1u8]);
        put(w + 0x155, [1u8]);
        set32(w + 0x134, hash);
        set32(w + 0x130, idx as u32 + 6);
        word(TABLE + (idx + 6) * 8, w);
        if w != TEXT {
            kids(parent, &[w]);
        }
        let r = match w {
            BAR => [0., 0., 864., 128.],
            ARROW => [32., 40., 48., 48.],
            TEXT => [96., 24., 646., 79.],
            _ => [0., 0., 864., 1536.],
        };
        rect(w, r.map(|c| c * scale));
    }
    kids(BAR, &[ARROW, TEXT]);
    kids(ROOT, &[GROUP, SHELF]);
    let mut f = Finger::default();
    tick(&mut f, 15, false, (0, 0), true);
    tick(&mut f, 30, false, (0, 0), true);
    if article {
        put(INPUT + 0x20, [0]);
        tick_page(&mut f, 45, false, (0, 0), true, true);
        tick_page(&mut f, 60, false, (0, 0), true, true);
    }
    f
}
fn press(at: At) -> Pointer {
    Pointer {
        id: 1,
        ticket: 2,
        confirm: true,
        at,
        held: false,
    }
}
#[test]
fn only_a_frontmost_live_arrow_or_short_caption_can_go_back() {
    let _job = ui_job();
    for scale in [1., 2.] {
        for article in [true, false] {
            let _f = header(scale, article);
            let plane = LINK.lock().plane;
            let matches = |p| back::target(IMAGE, plane, p).is_some();
            assert!(matches(press([60., 61.])));
            assert!(matches(press([62., 107.])));
            // Clicking the lower stroke as the in-world phone sways up
            // can report (61.7,116.3) in the stationary reference pose.
            assert!(matches(press([61.7, 116.3])));
            assert!(!matches(press([151., 116.3])));
            assert_eq!(matches(press([148., 59.])), article);
            assert!(!matches(press([432., 61.])));
            assert!(!matches(press([50., 128.])));
            assert!(!matches(Pointer {
                held: true,
                ..press([56., 64.])
            }));
            assert!(!matches(Pointer {
                confirm: false,
                ..press([56., 64.])
            }));
            put(ARROW + 0x155, [0]);
            assert!(!matches(press([56., 64.])));
            put(ARROW + 0x155, [1]);
            set32(ARROW + 0x130, 99);
            assert!(!matches(press([56., 64.])));
            set32(ARROW + 0x130, 14);
            word(LIST + 0x70, STACK);
            kids(STACK, &[PAGE, LIST]);
            assert!(!matches(press([56., 64.])));
        }
    }
}
#[test]
fn release_on_reader_header_can_only_send_cancel_and_cannot_acknowledge_a_replaced_header() {
    let _job = ui_job();
    let mut f = header(1., true);
    let reader = |f: &mut Finger, t, down, delta| tick_page(f, t, down, delta, true, true);
    let home = LINK.lock().live(60).unwrap().home.unwrap_or([432., 768.]);
    let down = reader(
        &mut f,
        75,
        true,
        (
            ((56. - home[0]) / 1.6) as i32,
            ((64. - home[1]) / 1.6) as i32,
        ),
    );
    assert!(!down.accept && !down.back);
    let lift = reader(&mut f, 90, false, (0, 0));
    assert!(!lift.accept && !lift.back);
    let link = *LINK.lock();
    assert_eq!(link.display.hit, Hit::Back);
    assert!(!moved_after_hit(IMAGE, addr(SC), &link));
    put(ARROW + 0x155, [0]);
    assert!(moved_after_hit(IMAGE, addr(SC), &link));
    put(ARROW + 0x155, [1]);
    let ack = reader(&mut f, 105, false, (0, 0));
    assert!(ack.back && !ack.accept && !ack.tapped);
    assert!(!reader(&mut f, 195, false, (0, 0)).back);
    assert_eq!(SELECT.get(), 0);
}

#[test]
fn phone_open_article_keeps_the_dot_and_back_during_the_axis_warmup() {
    let _job = ui_job();
    let mut f = header(1., false);
    set32(PAGE + 0x134, 0x4cb78b46);
    set32(SHEET + 0x134, 0xdfaacb0a);
    set32(BAR + 0x134, 0x15ec296b);
    put(INPUT + 0x20, [0]);
    for t in [45, 60, 90, 160, 215, 310] {
        let out = tick(&mut f, t, false, (0, 0), true);
        assert!(!out.accept && out.direction.is_none());
        let link = *LINK.lock();
        assert!(
            link.live(t).is_some(),
            "a verified article disappeared before scroll readiness at {t}"
        );
        assert_eq!(link.plane.owner, (0, 0));
        assert!(back::target(IMAGE, link.plane, press([60., 61.])).is_some());
    }
    put(ARROW + 0x155, [0]);
    tick(&mut f, 345, false, (0, 0), true);
    assert!(LINK.lock().live(345).is_none());
}
