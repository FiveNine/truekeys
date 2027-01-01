//! Mouse wheel on the Native phone. Adapted from jfmmm's JF PC Native
//! Controls, GPL-3.0-or-later (see THIRD-PARTY.md). Existing UI jobs only.
//! No injected arrow keys, pad input, selection calls or widget field writes.
use super::*;

pub(super) const SCROLL_RANGE: usize = 0x058c_8c50;
pub(super) const SCROLL_TO: usize = 0x02a2_8cd0;
pub(super) const SCROLLED: usize = 0x02a2_a680;
pub(super) const ITEM_INDEX: usize = 0x02a2_d4f0;
pub(super) const EVENTS: usize = 0x0078_7a40;
pub(super) const SEND: usize = 0x01b1_9f00;
pub(super) const SHIFT_ROWS: usize = 0x0631_71c0;

const CORE: &[(usize, &[u8])] = &[
    (SCROLL_RANGE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40]),
    (
        SCROLL_TO,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x98, 0x00, 0x00, 0x00,
        ],
    ),
    (
        SCROLLED,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60,
        ],
    ),
];

const ROWS: &[(usize, &[u8])] = &[
    (ITEM_INDEX, &[0x48, 0x83, 0xec, 0x28]),
    (EVENTS, &[0x48, 0x8b, 0x05]),
    (
        SEND,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x80, 0xb9, 0x10, 0x2b, 0x08, 0x00, 0x01,
        ],
    ),
];

static ENABLED: AtomicBool = AtomicBool::new(false);
static LONG_READY: AtomicBool = AtomicBool::new(false);
static REPORTS: AtomicU32 = AtomicU32::new(0);
static MOVED: AtomicU32 = AtomicU32::new(0);
static EDGES: AtomicU32 = AtomicU32::new(0);
static FALLBACK: AtomicU32 = AtomicU32::new(0);
static FILLS: AtomicU32 = AtomicU32::new(0);
static REJECT: AtomicU32 = AtomicU32::new(0);

pub(super) fn enable(size: usize, same: impl Fn(usize, &[u8]) -> bool) {
    let checked = |&(rva, bytes): &(usize, &[u8])| rva + bytes.len() <= size && same(rva, bytes);
    let core = CORE.iter().all(checked);
    LONG_READY.store(
        core && SHIFT_ROWS + 8 <= size && ROWS.iter().all(checked),
        Ordering::Release,
    );
    ENABLED.store(core, Ordering::Release);
}

pub(super) fn status() -> alloc::string::String {
    let n = |v: &AtomicU32| v.load(Ordering::Relaxed);
    alloc::format!(
        "roll_ui={} roll_in={} roll_move={} roll_edge={} roll_axis={} roll_rows={} roll_skip={}",
        u8::from(ENABLED.load(Ordering::Relaxed)),
        n(&REPORTS),
        n(&MOVED),
        n(&EDGES),
        n(&FALLBACK),
        n(&FILLS),
        n(&REJECT)
    )
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct State {
    // Read only on the UI job. The input side sees just a page serial.
    target: usize,
    checked: u64,
    left: f32,
    last: Option<u64>,
    received: u64,
    moved: Option<u64>,
    shifted: Option<(usize, i32, u64)>,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            target: 0,
            checked: 0,
            left: 0.,
            last: None,
            received: 0,
            moved: None,
            shifted: None,
        }
    }
    fn stop(&mut self) {
        self.left = 0.;
        self.last = None;
        self.moved = None;
    }
    fn add(&mut self, now: u64, by: f32) {
        if !by.is_finite() || by == 0. {
            return;
        }
        if self.left * by <= 0. || now.wrapping_sub(self.received) > crate::phone_touch::STALE_MS {
            self.left = 0.;
            self.last = None;
        }
        self.left = (self.left + by).clamp(-4096., 4096.);
        self.received = now;
    }
    fn step(&mut self, now: u64) -> f32 {
        if self.left == 0. {
            return 0.;
        }
        if now.saturating_sub(self.received) > crate::phone_touch::STALE_MS
            && self
                .last
                .is_none_or(|last| now.saturating_sub(last) > crate::phone_touch::STALE_MS)
        {
            self.stop();
            return 0.;
        }
        let dt = self.last.map_or(16, |last| now.saturating_sub(last));
        if dt == 0 {
            return 0.;
        }
        self.last = Some(now);
        // exp(-dt/70ms), via a [2/2] approximation and four squarings
        // for no_std. Consume the final pixels exactly, including fractions.
        let x = (dt.min(350) as f32) / (70. * 16.);
        let q = 12. + x * x;
        let mut decay = (q - 6. * x) / (q + 6. * x);
        for _ in 0..4 {
            decay *= decay;
        }
        let distance = self.left.abs();
        let step = if distance <= 2. {
            distance
        } else {
            (distance * (1. - decay)).max(1.).min(distance)
        };
        let delta = step.copysign(self.left);
        self.left -= delta;
        delta
    }
}

// Find the foreground list's viewport, even with the pointer over the
// header or the scrollbar. Do not traverse unrelated panels behind a modal.
fn ancestor(base: usize, plane: Plane, mut w: usize) -> Option<usize> {
    for _ in 0..32 {
        if w == plane.root || !obj(base, w) || !visible(w) {
            break;
        }
        if scrolls(base, w) && on_screen(plane.screens, w) && root(base, w) == Some(plane.root) {
            return Some(w);
        }
        let next = r64(w + 0x70);
        if next == w {
            break;
        }
        w = next;
    }
    None
}
fn usable(base: usize, plane: Plane, w: usize) -> bool {
    on_screen(plane.screens, w)
        && scrolls(base, w)
        && root(base, w) == Some(plane.root)
        && (plane.owner.0 == 0
            || (class(base, plane.owner.0) == CONTROLLER
                && active(base, plane.owner.0)
                && holder(plane.owner.0) == plane.owner.1
                && on_screen(plane.screens, plane.owner.1)
                && root(base, plane.owner.1) == Some(plane.root)))
}

// Only look for an embedded reader when there is no viewport above the
// active selection. Bound both the walk and how often an empty app retries.
fn locate(base: usize, plane: Plane, cursor: Option<At>) -> usize {
    if let Some(w) = ancestor(base, plane, plane.owner.1) {
        return w;
    }
    if plane.owner.0 != 0 {
        let focus = FOCUS.lock().0;
        if let Some((_, selected)) = focus.into_iter().find(|v| v.0 == plane.owner.0) {
            if on_screen(plane.screens, selected) {
                if let Some(w) = ancestor(base, plane, selected) {
                    return w;
                }
            }
        }
    }
    let start = if plane.owner.1 == 0 {
        plane.root
    } else {
        plane.owner.1
    };
    let mouse = cursor.and_then(|at| plane.place(at));
    let mut open = alloc::vec![start];
    let mut single = None;
    let mut count = 0;
    for _ in 0..384 {
        let Some(w) = open.pop() else { break };
        if scrolls(base, w) && on_screen(plane.screens, w) && root(base, w) == Some(plane.root) {
            if let Some(rect) = bounds(base, w) {
                if mouse.is_some_and(|at| outside(at, rect) == 0.) {
                    return w;
                }
                single = Some(w);
                count += 1;
            }
            continue;
        }
        if open.len() < 384 {
            open.extend(
                children(base, w, 192)
                    .into_iter()
                    .filter(|&child| child != w && child != plane.layer),
            );
        }
    }
    if count == 1 {
        single.unwrap_or(0)
    } else {
        0
    }
}

pub(super) fn probe(base: usize, plane: Plane, old: &Link, now: u64, page: bool) -> (usize, u64) {
    if !page || !ENABLED.load(Ordering::Acquire) {
        return (0, 0);
    }
    let prev = old.plane;
    let cache = old.wheel;
    if old.live(now).is_some()
        && prev.owner == plane.owner
        && prev.layer == plane.layer
        && prev.root == plane.root
        && prev.screens == plane.screens
        && cache.checked != 0
        && now.wrapping_sub(cache.checked) < 180
    {
        return (cache.target, cache.checked);
    }
    (locate(base, plane, old.parked.or(plane.home)), now)
}

pub(super) fn attach(link: &mut Link, (target, checked): (usize, u64)) {
    if link.wheel.target != target {
        link.wheel = State::new();
    }
    link.wheel.target = target;
    link.wheel.checked = checked;
    link.display.direct_scroll = target != 0;
}

pub(super) fn offer(link: &mut Link, now: u64, out: &Output) {
    if out.interrupts_wheel() {
        link.wheel.stop();
        return;
    }
    if let Some((id, by)) = out.page_motion {
        if link
            .live(now)
            .is_some_and(|d| d.id == id && d.direct_scroll)
            && link.wheel.target != 0
        {
            link.wheel.add(now, by);
            REPORTS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub(crate) fn axis_used() {
    FALLBACK.fetch_add(1, Ordering::Relaxed);
}

/// Before this phone's screen update. No native call under a TrueKeys lock.
/// # Safety
/// This is the game's existing UI job and the supported native image.
pub(super) unsafe fn update(base: usize, screens: usize) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    let now = now_ms();
    let snap = *LINK.lock();
    let p = snap.plane;
    let state = snap.wheel;
    let w = state.target;
    if w == 0
        || screens != p.screens
        || snap.sampling
        || (state.left == 0. && !state.moved.is_some_and(|t| now.saturating_sub(t) < 650))
    {
        return;
    }
    let Some(d) = snap
        .live(now)
        .filter(|d| d.direct_scroll && !d.grid && !d.amount)
    else {
        return;
    };
    if !on_screen(screens, p.layer)
        || !is_layer(base, p.layer)
        || !visible(p.layer)
        || !attached(p.root, p.layer)
        || !usable(base, p, w)
    {
        let mut link = LINK.lock();
        if link.display.id == d.id && link.wheel.target == w {
            attach(&mut link, (0, 0));
            REJECT.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    if state.left != 0. {
        // SAFETY: validated viewport on this phone, signatures checked separately
        // at startup. The title provides the legal limits and clamps its own UI.
        let get: unsafe extern "system" fn(usize, *mut At) -> u8 =
            unsafe { transmute(ui_entry(base, SCROLL_RANGE)) };
        let mut range: At = [0.; 2];
        if unsafe { get(w, &mut range) } == 0
            || range.iter().any(|x| !x.is_finite())
            || range[1].abs() < 1.
        {
            let mut link = LINK.lock();
            if link.display.id == d.id && link.wheel.target == w {
                // Some long lists report zero while replacing their rows.
                if !link
                    .wheel
                    .shifted
                    .is_some_and(|(_, _, t)| now.saturating_sub(t) < 150)
                {
                    link.wheel.stop();
                    EDGES.fetch_add(1, Ordering::Relaxed);
                }
            }
            return;
        }
        let delta = {
            let mut link = LINK.lock();
            if link.live(now).is_none_or(|cur| cur.id != d.id)
                || link.wheel.target != w
                || link.sampling
                || !ARMED.load(Ordering::Acquire)
            {
                return;
            }
            link.wheel.step(now)
        };
        if delta != 0. {
            let pos = [rf32(w + 0x3b0), rf32(w + 0x3b4) + delta];
            if !pos.iter().all(|v| v.is_finite()) {
                return;
            }
            // SAFETY: same checked widget and UI job. Do not clear the game's
            // selection, write its private animation state or synthesize focus.
            let moved = unsafe {
                let set: unsafe extern "system" fn(usize, *const At, *const At) -> u8 =
                    transmute(ui_entry(base, SCROLL_TO));
                let notify: unsafe extern "system" fn(usize, u32) =
                    transmute(ui_entry(base, SCROLLED));
                let changed = set(w, &pos, &range) != 0;
                if changed {
                    notify(w, 0);
                }
                changed
            };
            let mut link = LINK.lock();
            if link.display.id != d.id || link.wheel.target != w {
                return;
            }
            if moved {
                MOVED.fetch_add(1, Ordering::Relaxed);
                link.wheel.moved = Some(now);
            } else {
                // Discard drift against an edge, never a concurrent reversal.
                if link.wheel.left * delta > 0. {
                    link.wheel.left = 0.;
                }
                EDGES.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    if LONG_READY.load(Ordering::Acquire) && usable(base, p, w) {
        // SAFETY: the active viewport was revalidated after its update.
        unsafe {
            refill(base, p, w, d.id, now);
        }
    }
}

// Long lists reuse a small set of row widgets. Ask the native list to
// recycle them as the viewport moves, without an arrow or an Accept.
#[repr(C)]
pub(super) struct Shift {
    pub(super) table: usize,
    pub(super) list: usize,
    pub(super) by: i32,
    pub(super) wrap: u8,
    pub(super) reserved: [u8; 3],
}

fn shift(first: i32, last: i32, total: i32, mid: f32) -> i32 {
    if first < 0 || last <= first || last >= total || !mid.is_finite() {
        return 0;
    }
    let n = last - first + 1;
    let end = total - n;
    let start = (mid - 0.5 * (n - 1) as f32 + 0.5).clamp(0., end as f32) as i32;
    let by = start - first;
    if start == 0 || start == end || by.abs() >= (n / 3).max(1) {
        by
    } else {
        0
    }
}

/// # Safety
/// Called only on the verified phone update with a live native scroller.
unsafe fn refill(base: usize, p: Plane, w: usize, id: usize, now: u64) {
    let Some(list) = children(base, w, 32)
        .into_iter()
        .find(|&c| class(base, c) == LONG_LIST)
    else {
        return;
    };
    if !on_screen(p.screens, list) {
        return;
    }
    let total = r32(list + 0x1e0);
    let n = r32(list + 0x16c);
    if !(2..=512).contains(&n) || total <= n || total > i32::MAX as u32 {
        return;
    }
    let rows = children(base, list, 512);
    if rows.len() != n as usize {
        return;
    }
    let (a, b) = (rows[0], rows[rows.len() - 1]);
    if !on_screen(p.screens, a) || !on_screen(p.screens, b) {
        return;
    }
    let (item_a, item_b) = (r64(a + 0xf8), r64(b + 0xf8));
    if !ptr(item_a) || !ptr(item_b) {
        return;
    }
    let (Some(view), Some(top), Some(bottom)) = (bounds(base, w), bounds(base, a), bounds(base, b))
    else {
        return;
    };
    let span = centre(bottom)[1] - centre(top)[1];
    if span.abs() < 1. {
        return;
    }
    // SAFETY: both handles belong to visible rows of this exact long list.
    let (first, last) = unsafe {
        let index: unsafe extern "system" fn(usize) -> i32 = transmute(ui_entry(base, ITEM_INDEX));
        (index(item_a), index(item_b))
    };
    if first < 0 || last.checked_sub(first) != Some(n as i32 - 1) {
        return;
    }
    let middle = first as f32 + (centre(view)[1] - centre(top)[1]) * (n - 1) as f32 / span;
    let by = shift(first, last, total as i32, middle);
    if by == 0 {
        return;
    }
    let name = r64(list + 0x1d0);
    if name == 0 {
        return;
    }
    {
        let mut link = LINK.lock();
        if link.display.id != id
            || link.wheel.target != w
            || link.wheel.moved.is_none()
            || link
                .wheel
                .shifted
                .is_some_and(|(l, f, t)| l == list && f == first && now.saturating_sub(t) < 250)
            || !ARMED.load(Ordering::Acquire)
        {
            return;
        }
        link.wheel.shifted = Some((list, first, now));
    }
    let event = Shift {
        table: base + SHIFT_ROWS,
        list: name,
        by,
        wrap: 0,
        reserved: [0; 3],
    };
    // SAFETY: verified title event API; the call copies the stack event.
    unsafe {
        let queue: unsafe extern "system" fn() -> usize = transmute(ui_entry(base, EVENTS));
        let send: unsafe extern "system" fn(usize, *const Shift) = transmute(ui_entry(base, SEND));
        let target = queue();
        if ptr(target) {
            send(target, &event);
            FILLS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_notch_matches_the_glide_at_different_frame_rates() {
        for dt in [7, 16, 33, 50] {
            let mut s = State::new();
            s.add(100, 128.);
            let mut total = 0.;
            for i in 0..100 {
                let now = 100 + i * dt;
                let motion = s.step(now);
                assert!(motion >= 0.);
                total += motion;
                assert_eq!(s.step(now), 0., "no second step on one tick");
                if i == 0 {
                    assert!((motion - 26.155).abs() < 0.05, "{motion}");
                }
                if i * dt >= 210 {
                    assert!(total > 121.5, "{dt} {total}");
                }
            }
            assert!((total - 128.).abs() < 0.01, "{dt} {total}");
            assert_eq!(s.left, 0.);
        }
    }

    #[test]
    fn a_burst_can_turn_immediately_and_a_stalled_page_cannot_coast() {
        let mut s = State::new();
        for tick in 0..8 {
            s.add(100 + tick, 128.);
        }
        let fast = s.step(109);
        assert!(fast > 208. && fast < 210.);
        s.add(110, -32.);
        assert_eq!(s.left, -32.);
        assert!(s.step(110) < 0.);
        assert_eq!(s.step(400), 0.);
        assert_eq!(s.left, 0.);
    }

    #[test]
    fn recycled_rows_move_inside_the_valid_range() {
        assert_eq!(shift(0, 7, 20, -70.), 0);
        assert_eq!(shift(0, 7, 20, 4.), 0);
        assert_eq!(shift(0, 7, 20, 9.5), 6);
        assert_eq!(shift(4, 11, 20, 60.), 8);
        assert_eq!(shift(12, 19, 20, 60.), 0);
        assert_eq!(shift(12, 19, 20, -60.), -12);
        assert_eq!(shift(12, 20, 20, 1.), 0);
        assert_eq!(shift(0, 7, 20, f32::NAN), 0);
    }
}
