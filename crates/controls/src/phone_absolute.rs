//! A pen or a remote mouse can send absolute RAWMOUSE reports instead
//! of relative counts. Keep travel within a page. A new absolute press
//! can also be placed on a known 023 phone within the same session.
//! They are never mixed with relative movement, nor sent to the camera.
use crate::phone_touch::{Edges, STALE_MS};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use truekeys_host::lock::Lock;

static LISTEN: AtomicBool = AtomicBool::new(false);
// A single atomic snapshot allows the UI to see newer reports while
// holding the display link. It must never lock the RAWINPUT queue.
static PREVIEW: AtomicU64 = AtomicU64::new(0);
static INPUT: Lock<Stream> = Lock::new(Stream::new());
pub static CONTACTS: AtomicU32 = AtomicU32::new(0);
pub static MAPPED: AtomicU32 = AtomicU32::new(0);
pub static STEPS: AtomicU32 = AtomicU32::new(0);
pub static PRESSED: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Origin {
    device: usize,
    desktop: bool,
    xy: [i32; 2],
    time: u64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Sample {
    contact: Option<Contact>,
    pub delta: (i32, i32),
    pub edges: Edges,
    /// Even if both endpoints landed within one game frame, the reports
    /// tell us which displacement actually happened after button-down.
    pub during_press: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Contact {
    device: usize,
    xy: [i32; 2],
    desktop: bool,
}
impl Contact {
    fn reference(self, rect: [i32; 4], desktop: [i32; 4]) -> Option<[f32; 2]> {
        let extent = |r: [i32; 4]| [(r[2] as f64 - r[0] as f64), (r[3] as f64 - r[1] as f64)];
        let [w, h] = extent(rect);
        let [dw, dh] = extent(desktop);
        if w < 640. || h < 360. || dw <= 0. || dh <= 0. || (w / h - 16. / 9.).abs() > 0.003 {
            return None;
        }
        let axis = |i: usize, span: f64, length: f64| {
            let client = desktop[i] as f64 + self.xy[i] as f64 / 65535. * span - rect[i] as f64;
            (client / length) as f32
        };
        let (u, v) = (axis(0, dw, w), axis(1, dh, h));
        Some([u * 2560., v * 1440.])
    }
    #[cfg(test)]
    fn launcher(self, rect: [i32; 4], desktop: [i32; 4]) -> Option<At> {
        on_launcher(self.reference(rect, desktop)?).map(|(_, at)| at)
    }
}
type At = [f32; 2];

// 023 draws a texture on a moving 3D phone. These are the origin and
// two local basis vectors of its Home grid in the 16:9 reference frame.
// An unrecognized layout stays a relative touchpad.
const POSES: [[At; 3]; 3] = [
    [[1588.8, 626.4], [105.6, 0.], [0., 105.6]],
    [[1080., 584.], [97.5, 8.5], [-16., 102.]],
    [[1333., 527.], [108., 8.], [-16., 110.]],
];

fn position([u, v]: At, [[x, y], [a, b], [c, d]]: [At; 3]) -> At {
    let (du, dv) = (u - x, v - y);
    let det = a * d - b * c;
    let (col, row) = ((d * du - c * dv) / det, (a * dv - b * du) / det);
    [168. + 176. * col, 587. + 176. * row]
}

fn inside([u, v]: At) -> bool {
    let [w, h] = crate::phone_touch::SIZE;
    (0.0..w).contains(&u) && (0.0..h).contains(&v)
}

fn on_launcher(xy: At) -> Option<(usize, At)> {
    // Hand-held phones and the HUD partially overlap. An unambiguous
    // contact inside an icon is evidence for the pose. Never snap to
    // that icon; let the title decide what is at the exact coordinate.
    let mut best = None;
    let (mut dist, mut next) = (1.0, 1.0);
    for (i, basis) in POSES.into_iter().enumerate() {
        let at = position(xy, basis);
        let [x, y] = at;
        let (col, row) = ((x - 168.) / 176., (y - 587.) / 176.);
        if !(-0.5..3.5).contains(&col) || !(-0.5..3.5).contains(&row) {
            continue;
        }
        let offset = |f: f32| f - ((f + 0.5) as i32) as f32;
        let (dx, dy) = (offset(col), offset(row));
        let score = dx * dx + dy * dy;
        if score < dist {
            next = dist;
            dist = score;
            best = Some((i, at));
        } else {
            next = next.min(score);
        }
    }
    if best.is_some() {
        return best.filter(|_| dist <= 0.32 * 0.32 && next - dist > 0.025);
    }
    // The only tile above the grid, when present, is the large
    // notifications banner. Its middle is unambiguous in all three
    // reference poses. The real widget still has to win point().
    let mut matches = POSES.into_iter().enumerate().filter_map(|(i, basis)| {
        let at = position(xy, basis);
        ((at[0] - 432.).abs() <= 128. && (at[1] - 296.).abs() <= 44.).then_some((i, at))
    });
    let banner = matches.next()?;
    matches.next().is_none().then_some(banner)
}

/// Only the pose may cross the boundary between a launcher and its
/// apps. An app press always needs its own fresh report. No contacts,
/// hit tickets, widget pointers or raw travel survive the transition.
#[derive(Default)]
pub struct Glass {
    seen: u64,
    pose: Option<(usize, bool, usize)>,
}
#[derive(Default, Debug, PartialEq)]
pub struct Location {
    pub at: Option<At>,
    pub outside: bool,
}
impl Glass {
    pub fn observe(&mut self, now: u64, live: bool) {
        // A short gap is normal while the app replaces its layout.
        // Do not retain a calibration indefinitely on a hidden surface.
        if now.saturating_sub(self.seen) > 750 {
            self.pose = None;
        }
        if live {
            self.seen = now;
        }
    }
    fn locate(&mut self, point: Contact, xy: At, launcher: bool) -> Location {
        if self
            .pose
            .is_some_and(|(d, desk, _)| point.device != d || point.desktop != desk)
        {
            self.pose = None;
        }
        if launcher && self.pose.is_none() {
            if let Some((pose, at)) = on_launcher(xy) {
                self.pose = Some((point.device, point.desktop, pose));
                return Location {
                    at: Some(at),
                    outside: false,
                };
            }
        }
        let Some((_, _, pose)) = self.pose else {
            // A fresh absolute Home press missed or overlapped two poses.
            // Do not turn it into a tap on the old icon. Without a known
            // launcher (e.g. a call opened by script) keep touchpad mode.
            return Location {
                at: None,
                outside: launcher,
            };
        };
        let at = position(xy, POSES[pose]);
        if !inside(at) {
            // A known screen must not turn a tap off the glass into
            // Accept at the previous dot. It may be a camera transition.
            return Location {
                at: None,
                outside: true,
            };
        }
        Location {
            at: Some(at),
            outside: false,
        }
    }

    pub fn down(
        &mut self,
        sample: Sample,
        hwnd: Option<truekeys_host::os::Hwnd>,
        launcher: bool,
    ) -> Location {
        use truekeys_host::os;
        let Some(origin) = sample.contact else {
            return Location::default();
        };
        let xy = hwnd
            .and_then(os::client_on_screen)
            .and_then(|rect| origin.reference(rect, os::mouse_desktop(origin.desktop)?));
        let Some(xy) = xy else {
            self.pose = None;
            return Location::default();
        };
        let loc = self.locate(origin, xy, launcher);
        if loc.at.is_some() {
            MAPPED.fetch_add(1, Ordering::Relaxed);
        }
        loc
    }
}
struct Stream {
    contact: Option<Contact>,
    page: usize,
    edges: Edges,
    source: Option<usize>,
    last: Option<Origin>,
    held: bool,
    moved_held: bool,
    delta: [i32; 2],
    rem: [f32; 2],
    aspect: f32,
}

impl Stream {
    const fn new() -> Self {
        Self {
            page: 0,
            contact: None,
            edges: Edges {
                down: None,
                up: None,
            },
            source: None,
            last: None,
            held: false,
            moved_held: false,
            delta: [0; 2],
            rem: [0.; 2],
            aspect: 16. / 9.,
        }
    }
    // Save only the two edges. Ordinary relative reports never need a
    // second accumulator, queue or lock, even on 8 kHz devices.
    fn edge(&mut self, device: usize, buttons: u16, at: (i32, i32)) {
        if buttons & 1 != 0 {
            self.source = Some(device);
            self.edges = Edges {
                down: Some(at),
                up: None,
            };
        }
        if buttons & 2 != 0 && self.source.take() == Some(device) {
            self.edges.up = Some(at);
        }
    }
    fn event(&mut self, time: u64, device: usize, flags: u16, buttons: u16, xy: [i32; 2]) {
        let down = buttons & 1 != 0;
        let up = buttons & 2 != 0;
        if flags & 1 != 0 {
            let next = Origin {
                device,
                desktop: flags & 2 != 0,
                xy,
                time,
            };
            if xy.iter().any(|v| !(0..=65535).contains(v)) {
                self.last = None;
            } else if let Some(prev) = self.last.replace(next) {
                let d = [xy[0] - prev.xy[0], xy[1] - prev.xy[1]];
                // Repositioning an absolute pen is not a drag. Likewise
                // never join coordinates from two devices or desktops.
                if !down
                    && prev.device == device
                    && prev.desktop == next.desktop
                    && (self.held || time.saturating_sub(prev.time) <= 100)
                    && d.iter().all(|x| x.abs() <= 32768)
                    && d != [0, 0]
                {
                    self.moved_held |= self.held;
                    for (sum, v) in self.delta.iter_mut().zip(d) {
                        *sum = sum.saturating_add(v).clamp(-65535, 65535);
                    }
                }
            }
        }
        if down {
            if self
                .last
                .is_some_and(|p| time.saturating_sub(p.time) > STALE_MS)
            {
                self.last = None;
            }
            // The button may use a relative, zero-motion packet just
            // after a tablet sample. Only a recent matching down can
            // start a new absolute position. A held pen stays a drag.
            if !self.held {
                self.contact = self
                    .last
                    .filter(|p| {
                        p.device == device
                            && time.saturating_sub(p.time) <= 60
                            && self.delta == [0; 2]
                    })
                    .map(|p| Contact {
                        device,
                        xy: p.xy,
                        desktop: p.desktop,
                    });
            }
            self.held = true;
        }
        if up {
            self.held = false;
        }
    }
    fn step(
        &mut self,
        page: usize,
        relative: (i32, i32),
        size: impl FnOnce() -> Option<[i32; 2]>,
    ) -> Sample {
        let same = page != 0 && self.page == page;
        let edges = core::mem::take(&mut self.edges);
        if !same || relative != (0, 0) {
            *self = Self {
                page,
                source: self.source.filter(|_| same),
                aspect: if same || page == 0 {
                    self.aspect
                } else {
                    aspect(size(), self.aspect)
                },
                ..Self::new()
            };
            return Sample {
                delta: relative,
                edges: if same { edges } else { Edges::default() },
                ..Default::default()
            };
        }
        let contact = self.contact.take();
        let delta = core::mem::take(&mut self.delta);
        let during_press = core::mem::take(&mut self.moved_held);
        if delta == [0; 2] {
            return Sample {
                contact,
                edges,
                ..Default::default()
            };
        }
        // Treat absolute reports as a touchpad. Use the client aspect
        // ratio for uniform X/Y travel, not its pixels or the DPI scale.
        self.aspect = aspect(size(), self.aspect);
        let (delta, rem) = self.convert(delta);
        self.rem = rem;
        Sample {
            contact,
            delta,
            edges: Edges::default(),
            during_press,
        }
    }
    fn convert(&self, delta: [i32; 2]) -> ((i32, i32), [f32; 2]) {
        let mut rem = self.rem;
        let units = crate::phone_touch::SIZE[1] / 65535.;
        let mut v = [0; 2];
        for i in 0..2 {
            let d = delta[i] as f32 * units * [self.aspect, 1.][i] + rem[i];
            v[i] = d as i32;
            rem[i] = d - v[i] as f32;
        }
        ((v[0], v[1]), rem)
    }

    fn snapshot(&self) -> u64 {
        // Bounds are 1536 * 8 units per interval, safely inside i16.
        let ((x, y), _) = self.convert(self.delta);
        ((self.page as u64) << 32) | ((x as u16 as u64) << 16) | y as u16 as u64
    }
}

fn aspect(size: Option<[i32; 2]>, fallback: f32) -> f32 {
    size.and_then(|[w, h]| (w > 0 && h > 0).then(|| w as f32 / h as f32))
        .filter(|r| (0.25..=8.).contains(r))
        .unwrap_or(fallback)
}

/// Apply the same device precedence as step(), without draining either
/// source or changing fractional travel. A preview can never create a click.
pub fn preview(page: usize, relative: (i32, i32)) -> ((i32, i32), bool) {
    if relative != (0, 0) || page == 0 {
        return (relative, false);
    }
    let v = PREVIEW.load(Ordering::Acquire);
    if (v >> 32) as u32 != page as u32 {
        return ((0, 0), false);
    }
    (((v >> 16) as i16 as i32, v as i16 as i32), true)
}

pub fn note(
    device: usize,
    flags: u16,
    buttons: u16,
    xy: [i32; 2],
    counts: impl FnOnce() -> (i32, i32),
) {
    if flags & 1 == 0 && buttons & 3 == 0 || !LISTEN.load(Ordering::Acquire) {
        return;
    }
    let time = truekeys_host::sys::now_ms();
    let mut queue = INPUT.lock();
    if queue.page != 0 {
        if flags & 1 == 0 {
            queue.edge(device, buttons, counts());
        }
        queue.event(time, device, flags, buttons, xy);
        if flags & 1 != 0 {
            PREVIEW.store(queue.snapshot(), Ordering::Release);
        }
    }
}

pub fn stop() {
    if LISTEN.swap(false, Ordering::AcqRel) {
        let mut q = INPUT.lock();
        *q = Stream::new();
        PREVIEW.store(0, Ordering::Release);
    }
}

pub fn take(
    page: usize,
    drain: impl FnOnce() -> (i32, i32),
    size: impl FnOnce() -> Option<[i32; 2]>,
) -> ((i32, i32), Sample) {
    // Prime the first preview at the current aspect. Refresh only on
    // absolute travel. No host calls under the event lock.
    let measure = {
        let q = INPUT.lock();
        page != 0 && (q.page != page || q.delta != [0, 0])
    };
    let screen = if measure { size() } else { None };
    let (relative, out) = {
        let mut pending = INPUT.lock();
        let relative = drain();
        if pending.delta != [0, 0] || pending.page != page || relative != (0, 0) {
            PREVIEW.store(0, Ordering::Release);
        }
        (relative, pending.step(page, relative, || screen))
    };
    LISTEN.store(page != 0, Ordering::Release);
    if out.contact.is_some() {
        CONTACTS.fetch_add(1, Ordering::Relaxed);
    }
    if relative == (0, 0) && out.delta != (0, 0) {
        STEPS.fetch_add(1, Ordering::Relaxed);
        if out.during_press {
            PRESSED.fetch_add(1, Ordering::Relaxed);
        }
    }
    (relative, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Option<[i32; 2]> {
        Some([3840, 2160])
    }
    fn start() -> Stream {
        let mut s = Stream::new();
        s.step(1, (0, 0), screen);
        s
    }
    #[test]
    fn relative_flick_in_a_single_poll_is_not_a_click() {
        use crate::phone_touch::{Display, Finger, Frame, Way};
        let mut s = start();
        let mut f = Finger::default();
        let frame = |now| Frame {
            now,
            display: Display {
                id: 1,
                when: now,
                home: Some([450., 600.]),
                ..Default::default()
            },
            ..Default::default()
        };
        f.step(frame(10), 1., 80);
        s.edge(7, 1, (0, 0));
        s.edge(7, 2, (110, 2));
        let v = s.step(1, (110, 2), screen);
        let o = f.step(
            Frame {
                delta: v.delta,
                edges: v.edges,
                during_press: v.during_press,
                left: true,
                ..frame(56)
            },
            1.,
            80,
        );
        assert!(
            o.dragged && !o.accept && o.direction == Some(Way::Left),
            "{o:?}"
        );
        for t in (111..490).step_by(55) {
            let o = f.step(frame(t), 1., 80);
            assert!(!o.tapped && !o.accept && !o.pointer.is_some_and(|p| p.confirm));
        }
    }
    #[test]
    fn raw_button_cut_points_last_one_interval_and_never_cross_pages() {
        let mut s = start();
        s.edge(9, 1, (45, 67));
        assert_eq!(s.step(1, (91, 12), screen).edges.down, Some((45, 67)));
        assert_eq!(s.step(1, (2, 3), screen).edges, Edges::default());
        s.edge(9, 2, (7, -4));
        let q = s.step(1, (8, -2), screen).edges;
        assert_eq!(
            q,
            Edges {
                down: None,
                up: Some((7, -4))
            }
        );
        s.edge(9, 1, (9, 5));
        assert_eq!(s.step(2, (10, 4), screen).edges, Edges::default());
        s.edge(9, 2, (6, 7));
        assert_eq!(s.step(2, (4, 5), screen).edges, Edges::default());
        s.edge(8, 1, (4, 6));
        s.edge(9, 2, (6, 7));
        assert_eq!(s.step(2, (90, -22), screen).edges.up, None);
    }
    #[test]
    fn contact_belongs_to_one_down_device_desktop_and_page() {
        for (flags, wait, other, movement, page, valid) in [
            (1, 10, false, (0, 0), 1, true),
            (3, 10, false, (0, 0), 1, true),
            (1, 70, false, (0, 0), 1, false),
            (1, 12, true, (0, 0), 1, false),
            (1, 12, false, (5, -1), 1, false),
            (1, 12, false, (0, 0), 2, false),
        ] {
            let mut s = start();
            s.event(20, 9, flags, 0, [46080, 34080]);
            s.event(20 + wait, if other { 7 } else { 9 }, 0, 1, [0; 2]);
            let d = s.step(page, movement, screen);
            assert_eq!(
                d.contact,
                valid.then_some(Contact {
                    device: 9,
                    xy: [46080, 34080],
                    desktop: flags == 3
                })
            );
            assert!(s.step(page, (0, 0), screen).contact.is_none());
        }
    }
    #[test]
    fn new_absolute_press_keeps_only_the_travel_that_belongs_to_it() {
        let mut s = start();
        s.event(1, 9, 1, 0, [40960, 26000]);
        s.event(600, 9, 1, 1, [46080, 34080]);
        s.event(615, 9, 1, 2, [44800, 33080]);
        let d = s.step(1, (0, 0), screen);
        assert!(d.during_press);
        assert_eq!(d.contact.unwrap().xy, [46080, 34080]);
        assert_eq!(d.delta, (-53, -23));
        assert_eq!(s.step(1, (0, 0), screen), Sample::default());
    }
    #[test]
    fn launcher_centres_stay_in_the_actual_app_boxes_across_client_scales() {
        for (window, desktop) in [
            ([0, 0, 1280, 720], [0, 0, 1280, 720]),
            ([0, 0, 3840, 2160], [0, 0, 3840, 2160]),
            ([-2560, 0, 0, 1440], [-2560, 0, 3840, 2160]),
            ([300, 222, 2220, 1302], [0, 0, 2560, 1440]),
        ] {
            let convert = |p: i32, i: usize| {
                let pos = window[i] as f64
                    + (window[i + 2] - window[i]) as f64 * p as f64 / [2560., 1440.][i];
                ((pos - desktop[i] as f64) * 65535. / (desktop[i + 2] - desktop[i]) as f64 + 0.5)
                    as i32
            };
            for (u, v, i, k) in [
                (1587, 630, 0, 0),
                (1694, 638, 1, 0),
                (1793, 730, 2, 1),
                (1800, 749, 2, 1),
                (1915, 850, 3, 2),
                // Native 023's hand-held phone in the centre, before
                // and after entering an app at the Rusty Anchor.
                (1059, 582, 0, 0),
                (1154, 589, 1, 0),
                (1251, 599, 2, 0),
                (1349, 605, 3, 0),
                (1043, 684, 0, 1),
                (1138, 691, 1, 1),
                (1234, 700, 2, 1),
                (1335, 710, 3, 1),
                (1028, 788, 0, 2),
                (1121, 793, 1, 2),
                (1218, 804, 2, 2),
                (1317, 814, 3, 2),
                (1094, 584, 0, 0),
                (1387, 607, 3, 0),
                (1076, 686, 0, 1),
                (1273, 705, 2, 1),
                (1061, 789, 0, 2),
                (1355, 817, 3, 2),
                (1101, 584, 0, 0),
                // Other protagonist, same room and a different number of apps.
                (1327, 530, 0, 0),
                (1434, 537, 1, 0),
                (1541, 544, 2, 0),
                (1651, 554, 3, 0),
                (1311, 638, 0, 1),
                (1417, 648, 1, 1),
                (1525, 656, 2, 1),
                (1635, 666, 3, 1),
                (1294, 748, 0, 2),
                (1400, 757, 1, 2),
                (1338, 525, 0, 0),
                (1662, 550, 3, 0),
                (1320, 636, 0, 1),
                (1536, 653, 2, 1),
                (1646, 661, 3, 1),
                (1305, 746, 0, 2),
                (1412, 754, 1, 2),
            ] {
                let contact = Contact {
                    device: 9,
                    xy: [convert(u, 0), convert(v, 1)],
                    desktop: true,
                };
                let [x, y] = contact.launcher(window, desktop).unwrap();
                assert!((x - 168. - i as f32 * 176.).abs() < 54.);
                assert!((y - 587. - k as f32 * 176.).abs() < 54.);
            }
        }
    }
    #[test]
    fn list_and_reader_use_same_phone_pose_but_always_new_positions() {
        let area = [0, 0, 2560, 1440];
        let point = Contact {
            xy: [0; 2],
            device: 9,
            desktop: true,
        };
        for (home, second, third, back) in [
            ([1536., 663.], [1485., 445.], [1485., 641.], [1354., 207.]),
            ([1028., 788.], [1255., 505.], [1229., 669.], [1098., 276.]),
            ([1800., 737.], [1740., 533.], [1740., 695.], [1553., 309.]),
        ] {
            let mut glass = Glass::default();
            assert_eq!(glass.locate(point, second, false), Location::default());
            let start = glass.locate(point, home, true).at.unwrap();
            let row2 = glass.locate(point, second, false).at.unwrap();
            let row3 = glass.locate(point, third, false).at.unwrap();
            let header = glass.locate(point, back, false).at.unwrap();
            assert!((340.0..530.).contains(&row2[1]), "{home:?} {row2:?}");
            assert!((580.0..810.).contains(&row3[1]), "{home:?} {row3:?}");
            assert!(header[1] < 140. && header[0] < 250., "{header:?}");
            assert_ne!(start, row2);
            assert_eq!(
                glass.down(Default::default(), None, false),
                Location::default()
            );
            assert!(glass.locate(point, [58., 253.], false).outside);
            assert!(glass.locate(point, [2450., 1360.], false).outside);
            assert_eq!(
                glass.locate(Contact { device: 5, ..point }, third, false),
                Location::default()
            );
            assert_eq!(glass.locate(point, second, false), Location::default());
            glass.locate(point, home, true);
            assert_eq!(
                glass.locate(
                    Contact {
                        desktop: false,
                        ..point
                    },
                    third,
                    false
                ),
                Location::default()
            );
            glass.locate(point, home, true);
            assert_eq!(
                glass.down(
                    Sample {
                        contact: Some(point),
                        ..Default::default()
                    },
                    None,
                    false
                ),
                Location::default()
            );
            assert_eq!(glass.locate(point, second, false), Location::default());
            assert_eq!(point.reference(area, area), Some([0., 0.]));
        }
    }
    #[test]
    fn app_load_allows_a_short_gap_but_a_hidden_screen_expires() {
        let point = Contact {
            xy: [0; 2],
            device: 2,
            desktop: true,
        };
        let mut glass = Glass::default();
        glass.observe(3200, true);
        glass.locate(point, [1536., 663.], true);
        glass.observe(3460, false);
        glass.observe(3660, true);
        assert!(glass.locate(point, [1500., 441.], false).at.is_some());
        // A nearby Home position can overlap a different camera pose.
        let spot = glass.locate(point, [1589., 626.], true).at.unwrap();
        assert!(spot[0] > 520.);
        glass.observe(4411, true);
        assert_eq!(
            glass.locate(point, [1500., 441.], false),
            Location::default()
        );
    }
    #[test]
    fn ambiguous_pose_cannot_choose_another_app() {
        let near_both = Contact {
            device: 9,
            xy: [
                (1557. * 65535. / 2560.) as i32,
                (629. * 65535. / 1440.) as i32,
            ],
            desktop: false,
        };
        let area = [0, 0, 2560, 1440];
        assert_eq!(near_both.launcher(area, area), None);
        let mut glass = Glass::default();
        for xy in [[1557., 629.], [2355., 105.], [1750., 1024.]] {
            let miss = glass.locate(near_both, xy, true);
            assert!(
                miss.outside && miss.at.is_none(),
                "must not tap old dot for {xy:?}"
            );
            assert_eq!(glass.pose, None);
        }
        assert!(glass.locate(near_both, [1917., 711.], true).at.is_some());
    }
    #[test]
    fn no_global_absolute_mapping_for_unknown_layouts_or_missed_contacts() {
        let orig = Contact {
            device: 9,
            xy: [46100, 34000],
            desktop: false,
        };
        for r in [
            [0, 0, 3440, 1440],
            [0, 0, 1, 1],
            [1, 1, 0, 0],
            [0, 0, 800, 600],
        ] {
            assert_eq!(orig.launcher(r, r), None);
        }
        for xy in [
            [0, 0],
            [65535, 65535],
            [44000, 1000],
            [20, 35000],
            [38000, 34000],
            [31200, 20800],
        ] {
            let rect = [0, 0, 2560, 1440];
            assert_eq!(Contact { xy, ..orig }.launcher(rect, rect), None);
        }
    }
    #[test]
    fn absolute_ignores_first_point_old_anchor_and_cross_device_positions() {
        let mut s = start();
        for (when, dev, flags, x) in [
            (0, 1, 1, 300),
            (250, 1, 1, 4300),
            (265, 2, 1, 6200),
            (279, 2, 3, 8300),
            (301, 2, 3, -1),
            (310, 2, 3, 14500),
            (320, 2, 3, 64300),
        ] {
            s.event(when, dev, flags, 0, [x, 30]);
            assert_eq!(s.step(1, (0, 0), || panic!()), Sample::default());
        }
    }
    #[test]
    fn absolute_tracks_press_through_its_release_without_a_second_step() {
        let mut s = start();
        s.event(15, 1, 1, 0, [25000, 12000]);
        s.event(17, 1, 0, 1, [0, 0]);
        s.event(320, 1, 1, 2, [30120, 9340]);
        let d = s.step(1, (0, 0), screen);
        assert!(d.during_press);
        assert!((212..=214).contains(&d.delta.0));
        assert_eq!(d.delta.1, -62);
        assert_eq!(s.step(1, (0, 0), || panic!()), Sample::default());
        assert!(!s.held);
    }
    #[test]
    fn relative_and_new_page_discard_all_queued_absolute_input() {
        let mut s = start();
        s.event(15, 7, 1, 1, [18000, 1000]);
        s.event(48, 7, 1, 0, [28000, 1200]);
        assert_eq!(
            s.step(1, (14, -9), screen),
            Sample {
                delta: (14, -9),
                ..Default::default()
            }
        );
        assert_eq!(s.step(1, (0, 0), screen), Sample::default());
        s.event(55, 7, 1, 1, [100, 200]);
        s.event(64, 7, 1, 0, [3300, 2200]);
        assert_eq!(s.step(2, (0, 0), screen), Sample::default());
        assert_eq!(s.step(2, (0, 0), screen), Sample::default());
        assert!(!s.held);
    }
    #[test]
    fn absolute_keeps_tiny_reports_and_client_scaling_is_independent_of_pixels() {
        for size in [[1280, 720], [2560, 1440], [3840, 2160]] {
            let mut s = start();
            let mut total = 0;
            for n in 0..=1024u64 {
                s.event(n, 5, 1, 0, [2200 + n as i32, 5000]);
                total += s.step(1, (0, 0), || Some(size)).delta.0;
            }
            assert_eq!(total, 42);
        }
    }
}

#[test]
fn first_absolute_contact_can_start_at_the_home_notification_banner() {
    for (xy, expected) in [([1747., 451.], 0), ([1264., 426.], 1), ([1523., 355.], 2)] {
        let (pose, [x, y]) = on_launcher(xy).unwrap();
        assert_eq!(pose, expected);
        assert!((x - 432.).abs() < 50. && (y - 296.).abs() < 40.);
    }
    assert_eq!(
        on_launcher([1391., 420.]),
        None,
        "overlap cannot establish handedness"
    );
}
