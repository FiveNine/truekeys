//! Phone UI handoff. The input step owns gestures, the game's UI job owns
//! widgets and painting. A pointer is never a desktop cursor. A stale focus
//! notification or an invisible dot cannot confirm a different selection.
use crate::phone_touch::{scale, Display, Hit, Pointer, SIZE, STALE_MS};

pub type Rect = [f32; 4];
pub type At = [f32; 2];

pub fn centre([x, y, w, h]: Rect) -> At {
    [x + w * 0.5, y + h * 0.5]
}

/// Positions returned by the title's UI bounds call are in phone screen units.
pub fn rectangle_ok([x, y, w, h]: Rect) -> bool {
    (1.0..=32768.).contains(&w)
        && (1.0..=32768.).contains(&h)
        && x.abs() < 65536.
        && y.abs() < 65536.
}

pub fn outside([x, y]: At, [a, b, w, h]: Rect) -> f32 {
    let dx = (a - x).max(x - a - w).max(0.);
    let dy = (b - y).max(y - b - h).max(0.);
    dx * dx + dy * dy
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    pub screens: usize,
    pub layer: usize,
    pub root: usize,
    /// The phone recycles its root and overlay between several apps.
    pub owner: Focus, // controller and its current list
    pub size: At,
    pub home: Option<At>,
}
impl Plane {
    pub fn place(&self, point: At) -> Option<At> {
        scale(point, SIZE, self.size)
    }
    pub fn logical(&self, point: At) -> Option<At> {
        scale(point, self.size, SIZE)
    }

    pub fn rect(&self, [x, y, w, h]: Rect) -> Option<Rect> {
        let [a, b] = self.logical([x, y])?;
        let [c, d] = self.logical([w, h])?;
        Some([a, b, c, d])
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Candidate {
    pub list: usize,
    pub widget: usize,
    pub rect: Rect,
    pub depth: usize,
}

#[derive(Default)]
pub struct Choice(Option<(f32, f32, Candidate)>);
impl Choice {
    pub fn offer(&mut self, at: At, item: Candidate) {
        if !rectangle_ok(item.rect) {
            return;
        }
        let distance = outside(at, item.rect);
        // A blank space must not accept the previously highlighted item.
        // Permit just the antialiased outer edge, not a gap between icons.
        if distance > 4.0 {
            return;
        }
        let area = item.rect[2] * item.rect[3];
        // Matching descendants beat an enclosing panel. For identical
        // geometry prefer the controller with the newest visible focus.
        if self
            .0
            .is_none_or(|(d, a, c)| (distance, area, item.depth) < (d, a, c.depth))
        {
            self.0 = Some((distance, area, item));
        }
    }
    pub fn chosen(&self) -> Option<Candidate> {
        self.0.map(|(_, _, c)| c)
    }
}

/// Most recent controller first. This is a hint only. Validate every object
/// against its current UI owner and class before using it.
pub const RECENT: usize = 32;
pub type Focus = (usize, usize);
// Track the last two grid controllers independently of the live layer:
// Home can switch between the notification banner and the app grid, and
// the layer itself can disappear before the closing input tick.
pub struct Recent(pub [Focus; RECENT], [usize; 2]);
impl Recent {
    pub const fn new() -> Self {
        Self([(0, 0); RECENT], [0; 2])
    }
    pub fn grid(&mut self, ctrl: usize) {
        if ctrl != 0 && ctrl != self.1[0] {
            self.1 = [ctrl, self.1[0]];
        }
    }
    pub fn reset_grid(&mut self, reopening: bool) {
        for ctrl in self.1 {
            if ctrl != 0 {
                self.set(ctrl, 0);
            }
        }
        if reopening {
            self.1 = [0; 2];
        }
    }
    pub fn set(&mut self, controller: usize, widget: usize) {
        let idx = self.0.iter().position(|p| p.0 == controller);
        if widget == 0 {
            if let Some(i) = idx {
                self.0.copy_within(i + 1.., i);
                self.0[RECENT - 1] = (0, 0);
            }
        } else {
            self.0.copy_within(..idx.unwrap_or(RECENT - 1), 1);
            self.0[0] = (controller, widget);
        }
    }
}

/// Bounded state shared between two existing jobs. No game calls, allocations
/// or pointer walks under the lock. The UI job validates against a snapshot,
/// then publishes its result only if that exact request is still outstanding.
#[derive(Clone, Copy, Debug, Default)]
pub struct Link {
    serial: usize,
    pub plane: Plane,
    pub wheel: crate::phone_surface::roll::State,
    pub display: Display,
    pub input: Option<Pointer>,
    pub drawn: Option<Pointer>,
    pub drawn_pressure: u8,
    pub style: crate::config::PhoneDot,
    pub painted_style: crate::config::PhoneDot,
    opening: Option<(u64, u8)>,
    released_at: Option<u64>,
    // A released request needs one presentation at the original point.
    // Remember it only while this exact request is still outstanding.
    shown_contact: bool,
    tracking: bool,
    // Same-page visual cleanup can outlive one moving hover ticket.
    // Never used for confirmation or to initiate a selection.
    pub mark: Option<Focus>,
    pub sampled: u64,
    /// Between taking the raw counts and publishing their new origin,
    /// the last paint is more current than either half of the update.
    pub sampling: bool,
    pub preview_speed: Option<[f32; 2]>,
    pub rise: Option<Rise>,
    // A resting cursor belongs to the display, not to the gesture. Its
    // ticket is always zero, so it cannot steer focus or confirm a key.
    pub show_idle: bool,
    /// The mouse location may survive an app transition on the same
    /// glass, never its focus, hit, button, timer or pending ticket.
    pub parked: Option<At>,
    pub asked: Option<(u64, usize)>,
    pub asked_list: usize,
    pub retry_at: u64,
    pub confirmed: Option<Focus>,
}
/// Only movement observed after the phone HUD has claimed the mouse.
/// The first drain can also contain the last turn of the player camera.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rise {
    last: Option<u64>,
    travel: At,
}
impl Rise {
    pub fn push(&mut self, now: u64, delta: (i32, i32), speed: f32) -> bool {
        if let Some(previous) = self.last.replace(now) {
            if now.saturating_sub(previous) > STALE_MS {
                return false;
            }
            for (sum, d) in self
                .travel
                .iter_mut()
                .zip(crate::phone_touch::motion(delta, speed))
            {
                *sum += d;
            }
        }
        true
    }
    pub fn position(&self, now: u64, d: Display) -> Option<At> {
        if !d.grid || self.travel == [0., 0.] || now.saturating_sub(self.last?) > STALE_MS {
            return None;
        }
        Some(crate::phone_touch::advance(d.home?, self.travel))
    }
}
impl Link {
    pub const fn new() -> Self {
        Self {
            serial: 0,
            wheel: crate::phone_surface::roll::State::new(),
            plane: Plane {
                screens: 0,
                layer: 0,
                root: 0,
                owner: (0, 0),
                size: [0.; 2],
                home: None,
            },
            display: Display {
                id: 0,
                moved_from: 0,
                when: 0,
                home: None,
                grid: false,
                launcher: false,
                banner: false,
                document: false,
                direct_scroll: false,
                amount: false,
                ticket: 0,
                hit: Hit::Unknown,
            },
            input: None,
            drawn: None,
            drawn_pressure: 0,
            style: crate::config::PhoneDot::DEFAULT,
            painted_style: crate::config::PhoneDot::DEFAULT,
            opening: None,
            released_at: None,
            shown_contact: false,
            tracking: false,
            mark: None,
            sampled: 0,
            sampling: false,
            preview_speed: None,
            rise: None,
            show_idle: false,
            parked: None,
            asked: None,
            asked_list: 0,
            retry_at: 0,
            confirmed: None,
        }
    }

    pub fn live(&self, now: u64) -> Option<Display> {
        (self.display.id != 0 && now.saturating_sub(self.display.when) <= STALE_MS).then_some(
            Display {
                home: self.parked.or(self.display.home),
                ..self.display
            },
        )
    }

    pub fn lost(&mut self) {
        self.display.id = 0;
        self.wheel = crate::phone_surface::roll::State::new();
        self.display.direct_scroll = false;
        self.opening = None;
        self.sampling = false;
        self.preview_speed = None;
        self.input = None;
        self.released_at = None;
        self.shown_contact = false;
        self.tracking = false;
        self.mark = None;
        self.asked = None;
        self.confirmed = None;
    }

    // point() can return Ready just before the rest of the game's update
    // changes the selection. Never let the old confirmation reach another row.
    pub fn focus_changed(&mut self, ctrl: usize, widget: usize) {
        if self
            .confirmed
            .is_some_and(|(c, w)| c == ctrl && w != widget)
        {
            self.lost();
        }
    }

    pub fn observe(&mut self, now: u64, plane: Plane) {
        // A selection requested in a sibling list is still the same gesture.
        let transferring = self.asked.is_some()
            && self.asked_list == plane.owner.0
            && self.plane.owner.0 != plane.owner.0;
        if self.plane.screens != plane.screens
            || self.plane.layer != plane.layer
            || self.plane.owner != plane.owner && !transferring
            || self.plane.root != plane.root
            || self.plane.size != plane.size
            || self.live(now).is_none()
        {
            let serial = self.serial.wrapping_add(1).max(1);
            // Loading an article can leave the exact same visible phone
            // without a selectable row while its reading axis settles. Only
            // preserve the visual point through that gap, never a target or
            // a gesture. A disarm separately clears parked on the input side.
            let ttl = if self.display.id == 0 && now.saturating_sub(self.sampled) <= STALE_MS {
                crate::phone_scroll::STEADY_MS + 2 * STALE_MS
            } else {
                STALE_MS
            };
            let parked = self.parked.filter(|_| {
                self.plane.screens == plane.screens
                    && self.plane.root == plane.root
                    && self.plane.layer == plane.layer
                    && now.saturating_sub(self.display.when) <= ttl
            });
            let previous = self.display.id;
            let continuous = previous != 0
                && parked.is_some()
                && self.plane.size == plane.size
                && now.saturating_sub(self.sampled) <= STALE_MS
                && !self.sampling
                && !self.input.is_some_and(|p| p.held);
            *self = Self {
                serial,
                parked,
                sampled: self.sampled,
                show_idle: self.show_idle,
                style: self.style,
                ..Self::new()
            };
            if continuous {
                self.display.moved_from = previous;
            }
        }
        self.plane = plane;
        self.display.id = self.serial;
        self.display.when = now;
        self.display.home = plane.home;
    }

    pub fn publish(&mut self, now: u64, input: Option<Pointer>) {
        self.sampled = now;
        let input = input.filter(|p| p.id == self.display.id && self.live(now).is_some());
        // A held/released transition repaints the dot, but cannot turn a
        // pending request into a new request against a different widget.
        // Dropping a timed-out press to a hover does not buy another
        // focus attempt. The next real tap has a fresh ticket.
        let identity = |p: Pointer| (p.id, p.at, p.ticket, p.confirm);
        // Native ticks can be slower than the mouse and paints can
        // already contain the next report. A continuously moving hover
        // on the same visible phone must not wait for a still frame.
        let hover = |p: Pointer| p.ticket != 0 && !p.held && !p.confirm;
        // For an already-painted icon grid the first free hover can also
        // lead the highlight. A list can scroll itself when selected. Leave
        // that first hover and every press subject to the paint check.
        let idle_grid = self.display.grid
            && self.input.is_none()
            && self
                .drawn
                .is_some_and(|p| p.id == self.display.id && !p.held && !p.confirm);
        self.tracking = input.is_some_and(hover) && (idle_grid || self.input.is_some_and(hover));
        if input.is_none() {
            self.mark = None;
        }
        let changed = input.map(identity) != self.input.map(identity);
        if changed {
            self.shown_contact = false;
            self.display.hit = Hit::Unknown;
            self.display.ticket = 0;
            self.asked = None;
            self.asked_list = 0;
            self.retry_at = 0;
            if input.is_some() {
                self.confirmed = None;
            }
        }
        if let Some(p) = input {
            if changed || !p.confirm {
                self.parked = Some(p.at);
            }
            if p.confirm && !p.held && self.drawn.is_some_and(|d| d.id == p.id && d.at == p.at) {
                self.shown_contact = true;
            }
        }
        if input.is_some_and(|p| p.held) {
            self.released_at = None;
        } else if self.input.is_some_and(|p| p.held) {
            self.released_at = Some(now);
        }
        self.input = input;
    }

    /// The animation that raises a phone can discard the first cached
    /// brush even after a successful draw. Reassert the same pixels during
    /// that transition only. Coalesce missed deadlines on slow frames.
    pub fn refresh_home(&mut self, now: u64) -> bool {
        if !self.display.grid || self.display.id == 0 {
            self.opening = None;
            return false;
        }
        const AGAIN: [u64; 7] = [1, 70, 160, 300, 610, 960, 1500];
        let (start, index) = self.opening.get_or_insert((now, 0));
        let prev = *index;
        while (*index as usize) < AGAIN.len()
            && now.saturating_sub(*start) >= AGAIN[*index as usize]
        {
            *index += 1;
        }
        prev != *index
    }

    /// Size feedback is visual only. It never filters the movement or
    /// extends the active press. Settle quickly even on a low-rate UI.
    pub fn pressure(&self, now: u64) -> u8 {
        if self.input.is_some_and(|p| p.held) {
            return 8;
        }
        let Some(at) = self.released_at else { return 0 };
        let left = 155u64.saturating_sub(now.saturating_sub(at));
        ((8 * left * left + 12012) / 24025) as u8
    }

    pub fn dot(&self, now: u64) -> Option<Pointer> {
        (self.live(now).is_some() && now.saturating_sub(self.sampled) <= STALE_MS)
            .then_some(self.input)
            .flatten()
    }

    pub fn visual(&self, now: u64) -> Option<Pointer> {
        let d = self.live(now)?;
        if now.saturating_sub(self.sampled) > STALE_MS {
            return None;
        }
        self.input
            .map(|mut p| {
                if self.shown_contact && p.confirm && !p.held {
                    // We have already shown the exact release position.
                    // The visual copy can now follow late reports. Only
                    // pending() still carries the original click ticket.
                    p.at = self.parked.unwrap_or(p.at);
                    p.confirm = false;
                    p.ticket = 0;
                }
                p
            })
            .or_else(|| {
                self.show_idle.then(|| Pointer {
                    id: d.id,
                    at: d.home.unwrap_or([SIZE[0] * 0.5, SIZE[1] * 0.5]),
                    ..Pointer::default()
                })
            })
    }

    pub fn pending(&self, now: u64) -> Option<Pointer> {
        let p = self.dot(now)?;
        // After a press, confirm even a stationary point against the new
        // ticket. A hover which has been processed already never fights a key.
        (p.ticket != 0
            && self.display.ticket != p.ticket
            && (self.shown_contact
                || self
                    .drawn
                    .is_some_and(|d| d.id == p.id && (d.at == p.at || self.tracking))))
        .then_some(p)
    }

    pub fn reply(&mut self, now: u64, p: Pointer, hit: Hit) {
        if self.pending(now) == Some(p) {
            self.display.ticket = p.ticket;
            self.display.hit = hit;
        }
    }
}

pub fn covers(front: Rect, back: Rect) -> bool {
    front[2] * front[3] < back[2] * back[3] && outside(centre(front), back) == 0.
}

#[cfg(test)]
mod tests {
    use super::*;
    fn home() -> Plane {
        Plane {
            screens: 73,
            layer: 77,
            root: 55,
            owner: (90, 12),
            size: [432., 768.],
            home: Some([250., 300.]),
        }
    }
    fn request() -> Pointer {
        Pointer {
            id: 1,
            at: [215., 330.],
            held: false,
            confirm: true,
            ticket: 5,
        }
    }
    #[test]
    fn a_new_app_can_take_motion_only_on_uninterrupted_glass() {
        for mode in 0..9 {
            let mut link = Link::new();
            link.observe(50, home());
            let previous = link.display.id;
            link.publish(
                55,
                Some(Pointer {
                    held: mode == 5,
                    ..request()
                }),
            );
            let mut app = home();
            app.owner = (99, 13);
            let mut now = 70;
            match mode {
                1 => app.screens += 4,
                2 => app.root += 4,
                3 => app.layer += 4,
                4 => app.size = [864., 1536.],
                6 => link.lost(),
                7 => now += STALE_MS,
                8 => link.sampling = true,
                _ => (),
            }
            link.observe(now, app);
            let next = link.live(now).unwrap();
            assert_ne!(next.id, previous);
            assert_eq!(
                next.moved_from,
                if mode == 0 { previous } else { 0 },
                "case {mode}"
            );
            assert_eq!(next.ticket, 0);
            assert!(link.pending(now).is_none());
        }
    }
    #[test]
    fn job_does_not_accept_an_invisible_pointer_or_a_stale_acknowledgement() {
        let mut link = Link::new();
        let p = request();
        link.observe(50, home());
        link.publish(55, Some(p));
        link.reply(58, p, Hit::Ready);
        assert_eq!(link.display.hit, Hit::Unknown);
        link.drawn = Some(p);
        assert_eq!(link.pending(60), Some(p));
        link.publish(65, Some(Pointer { ticket: 9, ..p }));
        link.reply(80, p, Hit::Ready);
        assert_eq!(link.display.hit, Hit::Unknown);
        let last = link.pending(90).unwrap();
        link.reply(100, last, Hit::Ready);
        assert_eq!(link.display.hit, Hit::Ready);
        assert_eq!(link.pending(105), None);
        link.publish(106, None);
        assert_eq!(link.display.ticket, 0);
        assert_eq!(link.dot(107), None);
    }
    #[test]
    fn handoff_expires_in_both_directions_and_on_screen_replacement() {
        for next in [
            Plane { root: 56, ..home() },
            Plane {
                screens: 21,
                ..home()
            },
            Plane {
                owner: (91, 12),
                ..home()
            },
            Plane {
                owner: (90, 13),
                ..home()
            },
            Plane {
                layer: 831,
                ..home()
            },
            Plane {
                size: [864., 1536.],
                ..home()
            },
        ] {
            let mut link = Link::new();
            let p = request();
            link.observe(5, home());
            link.publish(8, Some(p));
            link.drawn = Some(p);
            link.observe(20, next);
            assert_eq!(link.pending(21), None);
            link.reply(22, p, Hit::Ready);
            assert_eq!(link.display.hit, Hit::Unknown);
        }
        let mut link = Link::new();
        link.observe(5, home());
        link.publish(8, Some(request()));
        link.drawn = Some(request());
        assert_eq!(link.pending(300), None);
        link.observe(301, home());
        assert_eq!(link.pending(303), None);
    }
    #[test]
    fn front_panel_and_blank_edges_protect_items_behind_it() {
        let large = [0., 0., 864., 1536.];
        let above = [100., 530., 210., 70.];
        assert!(covers(above, large));
        assert!(!covers(large, above));
        assert!(!covers(above, [0., 0., 864., 320.]));
        let mut choice = Choice::default();
        let a = Candidate {
            list: 1,
            widget: 7,
            depth: 0,
            rect: [0., 0., 40., 40.],
        };
        choice.offer([55., 9.], a);
        assert_eq!(choice.chosen(), None);
        choice.offer([5., 9.], a);
        choice.offer(
            [5., 9.],
            Candidate {
                widget: 8,
                rect: large,
                ..a
            },
        );
        assert_eq!(choice.chosen(), Some(a));
    }
    #[test]
    fn coordinate_transform_selects_the_same_icon_at_each_scale() {
        for size in [
            [432., 768.],
            [864., 1536.],
            [1920., 1080.],
            [3840., 2160.],
            [3440., 1440.],
        ] {
            let plane = Plane { size, ..home() };
            let mouse = [570., 970.];
            let draw = plane.place(mouse).unwrap();
            let point = plane.logical(draw).unwrap();
            let mut choice = Choice::default();
            for row in 0..6 {
                for col in 0..4 {
                    let xy = plane
                        .place([col as f32 * 216. + 18., row as f32 * 256. + 18.])
                        .unwrap();
                    let wh = plane.place([180., 220.]).unwrap();
                    let rect = plane.rect([xy[0], xy[1], wh[0], wh[1]]).unwrap();
                    choice.offer(
                        point,
                        Candidate {
                            list: 1,
                            widget: row * 4 + col,
                            rect,
                            depth: 0,
                        },
                    );
                }
            }
            assert_eq!(choice.chosen().unwrap().widget, 14);
        }
    }
    #[test]
    fn focus_book_never_resurrects_a_cleared_or_overwritten_controller() {
        let mut recent = Recent::new();
        for n in 1..100 {
            recent.set(n, n * 100);
        }
        recent.set(95, 8);
        recent.set(99, 0);
        assert_eq!(recent.0[0], (95, 8));
        assert_eq!(recent.0[1], (98, 9800));
        assert_eq!(recent.0.iter().filter(|p| p.0 == 95).count(), 1);
        assert!(!recent.0.iter().any(|p| p.0 == 1 || p.0 == 99));
    }
}
