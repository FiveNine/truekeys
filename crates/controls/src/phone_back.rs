//! Some apps draw a chevron in the title bar without putting it in the
//! selectable list. A release on that icon can use native menu cancel.
//! Never infer a button from an empty top-left corner or a page below it.
use super::*;

const STACK_PATH: &[u32] = &[0xa84317f8, 0x6c263a04, 0x99f5300f, 0xe5c21e6d, 0x4eb90d2b];
const PAGE: usize = 0x061a1ac0;
const CONTAINER: usize = 0x063100a0;
const PICTURE: usize = 0x0619dba0;

// A known article can finish laying out before the wheel axis has a
// complete read history. Drawing a dot grants no navigation action.
pub(super) fn article(base: usize, p: Plane) -> bool {
    p.owner == (0, 0) && header(base, p, None).is_some()
}

pub(super) fn target(base: usize, p: Plane, touch: Pointer) -> Option<Focus> {
    let [x, y] = touch.at;
    if !touch.confirm || touch.held || !(0.0..=288.).contains(&x) || !(0.0..=180.).contains(&y) {
        return None;
    }
    header(base, p, Some(touch.at))
}
fn header(base: usize, p: Plane, at: Option<[f32; 2]>) -> Option<Focus> {
    if !obj(base, p.root) || !visible(p.root) {
        return None;
    }
    let name = |w| r32(w + 0x134);
    let by_name = |w, tag| {
        let mut matches = children(base, w, 64)
            .into_iter()
            .filter(|&node| name(node) == tag && on_screen(p.screens, node));
        let found = matches.next()?;
        matches.next().is_none().then_some(found)
    };
    let mut stack = p.root;
    for &hash in STACK_PATH {
        stack = by_name(stack, hash)?;
    }
    // Native keeps the home screen and previous app visible below a
    // conversation or article. Only the last live page can own a tap.
    let page = children(base, stack, 64).last().copied()?;
    if class(base, page) != PAGE || !on_screen(p.screens, page) {
        return None;
    }
    let (content, title, label) = match name(page) {
        0x4cb78b46 if p.owner == (0, 0) => (0xdfaacb0a, 0x15ec296b, true),
        0x64c655b3 if p.owner != (0, 0) => (0xf6b99db0, 0x58276a6f, false),
        _ => return None,
    };
    let sheet = by_name(page, content)?;
    let bar = by_name(sheet, title)?;
    let arrow = by_name(bar, 0x09ca6c8e)?;
    if class(base, sheet) != CONTAINER
        || class(base, bar) != CONTAINER
        || class(base, arrow) != PICTURE
    {
        return None;
    }
    let rect = |w| {
        bounds(base, w)
            .and_then(|r| p.rect(r))
            .filter(|&r| rectangle_ok(r))
    };
    let band = rect(bar)?;
    let [a, b, w, h] = rect(arrow)?;
    if at.is_some_and(|xy| outside(xy, band) > 0.)
        || outside([a + w * 0.5, b + h * 0.5], band) > 0.
        || !(20.0..=90.).contains(&w)
        || !(20.0..=90.).contains(&h)
        || a < 0.
        || a > 96.
        || b < 0.
        || b > 96.
        || band[3] > 180.
    {
        return None;
    }
    let Some([x, y]) = at else {
        return Some((bar, arrow));
    };
    // The text widget spans almost the entire width of the bar. Accept
    // only the short label next to the arrow, not the unused right side.
    // The handset rocks during the press. Allow up to a quarter
    // icon more travel vertically, strictly within this same title bar.
    let icon = x <= a + w + w * 0.5
        && x >= a - w * 0.6
        && (y - (b + h * 0.5)).abs() <= h + (h * 0.25).min(12.);
    let text = label
        && x >= a + w
        && x <= a + w * 4.5
        && by_name(bar, 0x15efae24)
            .and_then(rect)
            .is_some_and(|r| outside([x, y], r) <= 4.);
    (icon || text).then_some((bar, arrow))
}
