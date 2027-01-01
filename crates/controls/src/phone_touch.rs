//! A single owner for the phone's mouse, on the existing TrueKeys input step.
//!
//! The phone, not the desktop, is our coordinate space. Its UI job confirms the
//! requested focus before an accept is sent. The game still receives its own
//! menu actions, including #397's distinction between an inbox and a reader.
//! No new mouse registration, host button state or second input loop.

use crate::config::{Config, What};
#[path = "phone_glide.rs"]
mod glide;

pub const SIZE: [f32; 2] = [864., 1536.];
const DRAG: f32 = 27.;
const ROW: f32 = 115.;
const HOLD_MS: u64 = 360;
const WAIT_MS: u64 = 320;
const KEY_MS: u64 = 64;
const GAP_MS: u64 = 44;
pub const STALE_MS: u64 = 210;

/// The x and y coordinates always use the same transformation for drawing
/// and hit tests. No monitor dimensions, desktop DPI or assumed HUD offset.
pub fn scale(p: [f32; 2], from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
    if !from
        .iter()
        .chain(to.iter())
        .all(|v| (1.0..=32768.0).contains(v))
        || !p.iter().all(|v| v.is_finite())
    {
        return None;
    }
    Some([p[0] * to[0] / from[0], p[1] * to[1] / from[1]])
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Display {
    // A live surface publishes a nonzero id. No pointers are dereferenced by the input thread.
    pub id: usize,
    // Only unpressed travel may cross a direct app change on the same
    // phone glass. Not an identity for selection or a confirmation.
    pub moved_from: usize,
    pub when: u64,
    pub home: Option<[f32; 2]>,
    pub grid: bool,
    pub launcher: bool,
    /// The same icons are visible behind the focused notifications card.
    /// Scrolling must not target the icons behind the card.
    pub banner: bool,
    pub document: bool,
    /// The visible phone owns a verified native scroll surface on this page.
    pub direct_scroll: bool,
    pub amount: bool,
    pub ticket: u64,
    pub hit: Hit,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Hit {
    #[default]
    Unknown,
    Blank,
    Back,
    Ready,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub id: usize,
    pub at: [f32; 2],
    pub held: bool,
    /// A released tap or long press. Hover may not enter a grouped list.
    pub confirm: bool,
    /// Zero means that the finger can be drawn but cannot move the selection.
    pub ticket: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    pub fn key(self, cfg: &Config) -> Option<u16> {
        let name = match self {
            Self::Up => "GAME_MENU_UP",
            Self::Down => "GAME_MENU_DOWN",
            Self::Left => "GAME_MENU_LEFT",
            Self::Right => "GAME_MENU_RIGHT",
        };
        cfg.keybind.iter().find(|(n, _)| n == name).map(|(_, k)| *k)
    }

    pub fn vertical(self) -> Option<bool> {
        match self {
            Self::Up => Some(true),
            Self::Down => Some(false),
            _ => None,
        }
    }
}

/// Honor a custom menu binding. A macro, another shortcut or an unbound
/// primary button must never turn into a hidden second 'accept'.
pub fn menu_tap(cfg: &Config, menu: &[usize]) -> bool {
    let Some([binding]) = cfg.lookup(menu, 1) else {
        return false;
    };
    let What::Key(vk) = binding.what else {
        return false;
    };
    !binding.tap
        && !binding.toggle
        && !binding.hold
        && !binding.short
        && cfg.native_is("GAME_MENU_ACCEPT", vk)
}

pub fn navigating(cfg: &Config, held: &[u16]) -> bool {
    cfg.keybind.iter().any(|(name, code)| {
        held.contains(code)
            && matches!(
                name.as_str(),
                "GAME_MENU_UP"
                    | "GAME_MENU_DOWN"
                    | "GAME_MENU_LEFT"
                    | "GAME_MENU_RIGHT"
                    | "GAME_MENU_ACCEPT"
                    | "GAME_MENU_CANCEL"
                    | "FRONTEND_NAV_UP"
                    | "FRONTEND_NAV_DOWN"
                    | "FRONTEND_NAV_LEFT"
                    | "FRONTEND_NAV_RIGHT"
            )
    })
}

/// Menu fallback on a host or page without a live touch surface. Link::live
/// already tolerates a missed paint. After that, a fresh press should work
/// even if an earlier app had a cursor. Never reinterpret a held tap.
#[derive(Default)]
pub struct MenuClick {
    ready: bool,
    until: u64,
}

impl MenuClick {
    pub fn step(&mut self, now: u64, left: bool, menu: bool, tap_ms: u64) -> bool {
        if !menu {
            *self = Self::default();
            return false;
        }
        if left && self.ready {
            self.until = now.saturating_add(tap_ms);
        }
        self.ready = !left;
        now < self.until
    }
}

/// Never reinterpret an existing press after a change of input owner.
/// The input step may omit keys on a focus, overlay or device transition.
/// Only a readable up sample releases a blocked button.
#[derive(Clone, Copy, PartialEq, Default)]
enum Owner {
    #[default]
    Up,
    Game,
    Phone,
    Blocked,
}

#[derive(Default)]
pub struct OwnedButtons([Owner; 2]);

impl OwnedButtons {
    pub fn filter(&mut self, browse: bool, readable: bool, held: &mut alloc::vec::Vec<u16>) {
        let here = if browse { Owner::Phone } else { Owner::Game };
        for (owner, code) in self.0.iter_mut().zip([1, 2]) {
            let down = held.contains(&code);
            if readable {
                if !down {
                    *owner = Owner::Up;
                } else if *owner == Owner::Up {
                    *owner = here;
                } else if *owner != here {
                    *owner = Owner::Blocked;
                }
            } else if *owner == Owner::Phone || (browse && down) {
                // The first button waking the keyboard may still be held
                // when the next frame closes the phone.
                *owner = Owner::Blocked;
            }
            if down && *owner == Owner::Blocked {
                held.retain(|&c| c != code);
            }
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Frame {
    pub now: u64,
    /// Validated contact on this phone. Relative mice never provide one.
    pub contact: Option<[f32; 2]>,
    pub edges: Edges,
    pub delta: (i32, i32),
    /// Absolute reports delivered between the button edges in one poll.
    pub during_press: bool,
    pub left: bool,
    pub cancel: bool,
    /// Scroll content without sending a hover or following the native focus.
    pub page_scroll: bool,
    pub reader: bool,
    pub display: Display,
}

/// Positions in the same raw-count interval as Frame::delta, *not* UI pixels.
/// On a slow frame all three phases can arrive in one poll.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Edges {
    pub down: Option<(i32, i32)>,
    pub up: Option<(i32, i32)>,
}

impl Edges {
    fn held(self, end: (i32, i32)) -> (i32, i32) {
        let (x, y) = self.down.unwrap_or_default();
        (end.0.saturating_sub(x), end.1.saturating_sub(y))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Output {
    pub pointer: Option<Pointer>,
    /// Position only. A release is still resolved against its own target
    /// while the user is free to start moving towards another one.
    pub after_release: Option<(usize, [f32; 2])>,
    /// A physical wheel report for this exact page, in logical screen units.
    pub page_motion: Option<(usize, f32)>,
    /// Fallback only. A viewport appearing during the sample must not
    /// also consume a report already routed to the native page action.
    pub axis_motion: Option<(usize, f32)>,
    pub direction: Option<Way>,
    pub read_strength: Option<f32>,
    pub accept: bool,
    pub back: bool,
    pub tapped: bool,
    pub dragged: bool,
    /// Paint may show unconsumed motion only while the gesture is free
    /// to take that same motion on its next update.
    pub preview_speed: Option<[f32; 2]>,
    /// A native navigation key gives control back to the
    /// highlighted widget. A mere change of app does not.
    pub follow_selection: bool,
}

impl Output {
    /// A list is pointed at, never focused just by passing over a row.
    /// Leave the grid's icon hover alone. A real click owns its own hit
    /// test, even if the wheel is still moving in the same input sample.
    pub fn scroll_input(&mut self, d: Display, scrolling: bool, left: bool, delta: Option<f32>) {
        if d.id == 0 || d.grid || d.amount || d.launcher || d.banner {
            return;
        }
        if let Some(p) = self.pointer.as_mut().filter(|p| !p.confirm && !p.held) {
            p.ticket = 0;
        }
        if scrolling && !left && !self.interrupts_wheel() {
            let dest = if d.direct_scroll { &mut self.page_motion } else { &mut self.axis_motion };
            *dest = delta.map(|v| (d.id, v));
        }
    }


    pub fn interrupts_wheel(&self) -> bool {
        self.follow_selection || self.accept || self.back || self.dragged || self.direction.is_some()
            || self.pointer.is_some_and(|p| p.held || p.confirm)
    }
}

/// Match the phone-space travel of JF's default (128 units per 70
/// relative counts). A positioned device has its own calibrated travel.
pub fn speed(configured: Option<f32>, absolute: bool) -> f32 {
    configured.unwrap_or(if absolute { 1. } else { (128. / 70.) / 1.6 })
}

pub fn motion((dx, dy): (i32, i32), speed: f32) -> [f32; 2] {
    let unit = if speed.is_finite() {
        (speed * 1.6).clamp(0.08, 16.)
    } else {
        1.6
    };
    [dx, dy].map(|x| x.clamp(-4096, 4096) as f32 * unit)
}

pub fn advance(mut at: [f32; 2], d: [f32; 2]) -> [f32; 2] {
    for i in 0..2 {
        at[i] = (at[i] + d[i]).clamp(0., SIZE[i]);
    }
    at
}

#[derive(Debug, Clone, Copy)]
struct Down {
    start: u64,
    sum: [f32; 2],
    axis: Option<usize>,
    issued: bool,
    grid: bool,
}

#[derive(Debug, Default)]
pub struct Finger {
    screen: usize,
    last: u64,
    at: Option<[f32; 2]>,
    number: u64,
    left: bool,
    hold: bool,
    hold_motion: [f32; 2],
    // Observed a released button while an eligible phone was painting.
    // Never treat a button brought from play or a lost window as a press.
    released: bool,
    down: Option<Down>,
    // A pending tap is pinned to the released location. It cannot open
    // whatever happened to be under the finger later.
    wait: Option<(u64, bool)>,
    until: u64,
    returning: bool,
    queue: i8,
    horizontal: bool,
    pulse: Option<(Way, u64)>,
    next: u64,
    reader: bool,
    glide: glide::Glide,
}

impl Finger {
    fn fresh(&mut self) {
        self.number = self.number.wrapping_add(1).max(1);
    }

    fn reset(&mut self, frame: Frame, screen: usize) {
        // Do not reuse a ticket from an older application or input owner.
        *self = Self {
            screen,
            left: frame.left,
            number: self.number,
            last: frame.now,
            reader: frame.reader,
            ..Self::default()
        };
        self.fresh();
    }

    /// A fresh click in a wheel report stops movement before resolving it.
    pub fn fresh_press(&self, left: bool) -> bool {
        left && !self.left
    }

    pub fn cancel(&mut self, left: bool) {
        if self.screen != 0 || self.left != left || self.released {
            self.reset(
                Frame {
                    left,
                    ..Frame::default()
                },
                0,
            );
        }
    }

    fn enqueue(&mut self, horizontal: bool, count: i8) {
        if count == 0 {
            return;
        }
        if self.horizontal != horizontal || self.queue.signum() != count.signum() {
            self.queue = 0;
        }
        self.horizontal = horizontal;
        // Never replay a long drag across several screens.
        self.queue = self.queue.saturating_add(count).clamp(-3, 3);
    }

    /// A drag follows the finger, as on a physical phone. Lock the axis once
    /// for each contact and count travel, even along the edge of the glass.
    fn travel(&mut self, mut down: Down, d: [f32; 2], lift: bool, out: &mut Output) -> Down {
        for (sum, v) in down.sum.iter_mut().zip(d) {
            *sum += v;
        }
        let [x, y] = down.sum.map(f32::abs);
        if down.axis.is_none() && x.max(y) >= DRAG {
            down.axis = Some(usize::from(y >= x));
            out.dragged = true;
        }
        if let Some(axis) = down.axis.filter(|_| !down.grid) {
            if self.reader && axis == 1 {
                if let Some((way, level)) = self.glide.contact(self.last, down.sum[1], lift) {
                    out.direction = Some(way);
                    out.read_strength = Some(level);
                }
                down.sum[1] = 0.;
                return down;
            }
            let unit = if axis == 0 { ROW * 1.35 } else { ROW };
            // First move costs less than a full row. The remainder carries
            // between input frames, not across contacts.
            let count = if !down.issued {
                if down.sum[axis].abs() >= unit * 0.5 {
                    down.sum[axis] += down.sum[axis].signum() * unit * 0.5;
                    down.issued = true;
                    (down.sum[axis] / unit) as i8
                } else {
                    0
                }
            } else {
                (down.sum[axis] / unit) as i8
            };
            if count != 0 {
                down.sum[axis] -= count as f32 * unit;
                self.enqueue(axis == 0, count.saturating_neg());
            }
        }
        down
    }

    fn pulse(&mut self, now: u64) -> Option<Way> {
        if self.queue != 0 && now >= self.next {
            let way = match (self.horizontal, self.queue > 0) {
                (false, true) => Way::Down,
                (false, false) => Way::Up,
                (true, true) => Way::Right,
                (true, false) => Way::Left,
            };
            self.pulse = Some((way, now + KEY_MS));
            self.next = now + KEY_MS + GAP_MS;
            self.queue -= self.queue.signum();
        }
        self.pulse.filter(|&(_, end)| now < end).map(|(way, _)| way)
    }

    pub fn step(&mut self, f: Frame, speed: f32, tap_ms: u64) -> Output {
        let mut out = Output::default();
        let Frame {
            now,
            delta: (dx, dy),
            contact,
            edges,
            during_press,
            left,
            cancel,
            page_scroll,
            reader,
            display,
        } = f;
        let id = display.id;
        if id == 0 || cancel || now.saturating_sub(display.when) > STALE_MS {
            self.reset(f, 0);
            self.released = !left && (id == 0 || cancel);
            out.follow_selection = cancel;
            return out;
        }
        if page_scroll {
            // The surface retains the last visible cursor. Cancel any old tap,
            // swipe or fling, but never refocus a row passing under the mouse.
            // The next press starts a new hit test at this exact position.
            self.reset(f, id);
            let at = display.home.unwrap_or([SIZE[0] * 0.5, SIZE[1] * 0.5]);
            out.pointer = Some(Pointer {
                id,
                at: advance(at, motion(f.delta, speed)),
                ..Pointer::default()
            });
            out.preview_speed = Some([speed; 2]);
            return out;
        }
        if self.screen != id || now.wrapping_sub(self.last) > STALE_MS {
            let was_released = if self.screen == 0 {
                self.released
            } else {
                !self.left
            };
            // The first measured frame may already contain new motion. Do
            // not drop it on an uninterrupted same-glass transition. A new
            // UI owner still cannot inherit a press, pulse, ticket or drag.
            let fresh = was_released && now.wrapping_sub(self.last) <= STALE_MS;
            let first_press = fresh && left;
            let first_move = fresh
                && !left
                && (self.screen == 0 || self.screen == display.moved_from)
                && (dx, dy) != (0, 0);
            self.reset(f, id);
            if !first_press && !first_move {
                out.preview_speed = (!left).then_some([speed; 2]);
                return out;
            }
            self.left = false;
        }
        self.last = now;
        if reader != self.reader {
            self.reset(f, id);
            return out;
        }
        // OS tap recovery can keep Mouse1 high for one frame after a
        // real release. Keep that latch for the rising-edge detector only.
        let press = left && !self.left;
        self.left = left;
        let lift = edges
            .up
            .filter(|_| press || self.down.is_some() || self.hold);
        let left = left && lift.is_none();
        if !left {
            self.hold = false;
        }
        let end = lift.unwrap_or(f.delta);
        let d = motion(end, speed);
        if self.hold {
            // A deliberate move releases a held control. It must not also
            // scroll the next page or select a second item on release.
            for (sum, v) in self.hold_motion.iter_mut().zip(d) {
                *sum += v;
            }
            self.hold = self.hold_motion.iter().all(|n| n.abs() < DRAG);
            out.accept = self.hold;
            if let Some(at) = display.home {
                if self.hold {
                    // The game already owns this contact. Keep pressure
                    // visible without requesting another selection.
                    out.pointer = Some(Pointer {
                        id,
                        at,
                        held: true,
                        ..Pointer::default()
                    });
                } else {
                    // Breaking a hold must not eat the first movement
                    // or drag a different row under the still-held key.
                    out.after_release = Some((id, advance(at, self.hold_motion)));
                }
            }
            return out;
        }
        let moved = end != (0, 0);

        if press {
            if self.wait.is_some() {
                // display.home is the latest visual position, whereas at
                // is still pinned to the earlier, unconfirmed contact.
                self.at = None;
            }
            let braking = self.queue != 0
                || self.pulse.is_some_and(|(_, end)| now < end)
                || self.glide.moving(now);
            self.glide.begin(now);
            self.queue = 0;
            self.next = 0;
            self.pulse = None;
            self.wait = None;
            self.until = 0;
            self.returning = false;
            if braking {
                self.at = None;
                return out;
            }
            // A pen can start a press at a new absolute position with no
            // hover in between. Its origin is not part of the drag distance.
            if let Some(at) = contact {
                self.at = Some(at);
            }
            self.down = Some(Down {
                start: now,
                sum: [0.; 2],
                axis: None,
                issued: false,
                grid: display.grid && !reader,
            });
        }

        let mut request = false;
        if !left && moved && (self.wait.is_some() || now < self.until) {
            let at = display
                .home
                .or(self.at)
                .unwrap_or([SIZE[0] / 2., SIZE[1] / 2.]);
            out.after_release = Some((id, advance(at, d)));
        }
        if self.wait.is_none() && now >= self.until && (moved || press) {
            let at = self
                .at
                .or(display.home)
                .unwrap_or([SIZE[0] / 2., SIZE[1] / 2.]);
            self.at = Some(advance(at, d));
            self.fresh();
        }
        if let Some(down) = self.down.take() {
            // The first delta may have accumulated *before* Mouse1 went
            // down. Move the pointer with it, but only count travel while
            // the button is known to have been held.
            let down = if press && !during_press && edges.down.is_none() {
                down
            } else {
                self.travel(down, motion(edges.held(end), speed), !left, &mut out)
            };
            if down.axis.is_some() {
                // A swipe, even a short one at the list edge, is never a tap.
                if left {
                    self.down = Some(down);
                } else if !down.grid {
                    // The last frame can contain the whole gesture. Remember
                    // the actual lift point without hovering a new row there.
                    out.after_release = self.at.map(|pos| (id, pos));
                    self.at = None;
                }
                // On an icon grid release over the target and let the
                // ordinary hover path focus it, without an accept. On a
                // scroller the same drag moves content in the other direction.
            } else if !left || now.saturating_sub(down.start) >= HOLD_MS {
                self.wait = Some((now, left));
                self.fresh();
            } else {
                self.down = Some(down);
            }
        }

        if lift.is_some() && end != f.delta {
            // Motion following the lift only moves the visual cursor.
            // Do not redirect a click, or scroll with that extra travel.
            let tail = (dx.saturating_sub(end.0), dy.saturating_sub(end.1));
            let base = self
                .at
                .or(display.home)
                .unwrap_or([SIZE[0] * 0.5, SIZE[1] * 0.5]);
            let at = advance(base, motion(tail, speed));
            if self.wait.is_some() {
                out.after_release = Some((id, at));
            } else if self.at.is_some() {
                self.at = Some(at);
            } else {
                out.after_release = Some((id, advance(base, motion(f.delta, speed))));
            }
        }
        if let Some((start, long)) = self.wait {
            request = true;
            if now.saturating_sub(start) > WAIT_MS {
                self.wait = None;
                // The surface retains the actual cursor location. Do
                // not issue a late hover at the expired contact point.
                self.at = None;
                request = false;
            } else if display.ticket == self.number {
                match display.hit {
                    Hit::Back => {
                        self.wait = None;
                        self.at = None;
                        if !long && !left {
                            self.returning = true;
                            self.until = now + tap_ms.clamp(35, 100);
                        }
                    }
                    Hit::Ready => {
                        self.returning = false;
                        out.tapped = true;
                        self.wait = None;
                        self.at = None;
                        self.hold = long && left;
                        self.hold_motion = [0.; 2];
                        self.until = if self.hold {
                            0
                        } else {
                            now + tap_ms.clamp(35, 250)
                        };
                    }
                    Hit::Blank => {
                        self.wait = None;
                        self.at = None;
                    }
                    Hit::Unknown => {}
                }
            }
        }
        if self.hold {
            out.pointer = display.home.map(|at| Pointer {
                id,
                at,
                held: true,
                ..Pointer::default()
            });
        }
        out.back = now < self.until && self.returning;
        out.accept = now < self.until && !self.returning || self.hold;
        if !out.accept && !out.back && out.direction.is_none() {
            if self.reader && !left && !press && self.down.is_none() {
                if let Some((way, level)) = self.glide.coast(now) {
                    out.direction = Some(way);
                    out.read_strength = Some(level);
                }
            }
            if out.direction.is_none() {
                out.direction = self.pulse(now);
            }
        }
        if (!request || !left)
            && (out.direction.is_none() || out.read_strength.is_some())
            && (!left || self.down.is_some())
        {
            out.preview_speed = Some([speed; 2]);
        }
        if let Some(at) = self.at {
            let pointing = self.down.is_none() && self.wait.is_none() && !left;
            out.pointer = Some(Pointer {
                id,
                at,
                held: left,
                confirm: request,
                ticket: if request || pointing { self.number } else { 0 },
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DEFAULT_INI: &str = include_str!("../../../config/truekeys.ini");
    fn sample(now: u64, left: bool, delta: (i32, i32)) -> Frame {
        Frame {
            now,
            left,
            delta,
            display: Display {
                id: 1,
                when: now,
                home: Some([420., 600.]),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn wheel_and_pointer_motion_never_chase_rows_or_take_over_a_click() {
        let d = Display { id: 7, direct_scroll: true, ..Default::default() };
        let free = Pointer { id: 7, ticket: 11, ..Default::default() };
        for delta in [Some(144.), None] {
            let mut out = Output { pointer: Some(free), ..Default::default() };
            out.scroll_input(d, delta.is_some(), false, delta);
            assert_eq!(out.pointer.unwrap().ticket, 0);
            assert_eq!(out.page_motion, delta.map(|v| (7, v)));
            assert_eq!(out.axis_motion, None);
            assert!(!out.accept && !out.follow_selection);
        }
        for p in [Pointer { confirm: true, ..free }, Pointer { held: true, ..free }] {
            let mut out = Output { pointer: Some(p), ..Default::default() };
            out.scroll_input(d, true, p.held, Some(128.));
            assert_eq!(out.pointer, Some(p));
            assert!(out.page_motion.is_none() && out.axis_motion.is_none());
        }
        let mut out = Output { follow_selection: true, ..Default::default() };
        out.scroll_input(d, true, false, Some(-128.));
        assert!(out.page_motion.is_none() && out.axis_motion.is_none());
    }

    #[test]
    fn a_notch_has_only_one_destination_and_never_navigates_the_launcher() {
        let d = Display { id: 5, ..Default::default() };
        let mut axis = Output::default();
        axis.scroll_input(d, true, false, Some(-32.));
        assert_eq!(axis.axis_motion, Some((5, -32.)));
        assert_eq!(axis.page_motion, None);
        for view in [Display { grid: true, ..d }, Display { launcher: true, ..d },
                     Display { amount: true, ..d }, Display { banner: true, ..d }, Display::default()] {
            let mut out = Output::default();
            out.scroll_input(view, true, false, Some(128.));
            assert!(out.page_motion.is_none() && out.axis_motion.is_none() && out.direction.is_none());
        }
    }

    #[test]
    fn loaded_settings_can_opt_out_before_the_phone_ui_is_installed() {
        assert!(Config::parse(DEFAULT_INI).0.mouse.phone_pointer());
        for option in ["phone_touch = off", "phone_navigation_sensitivity = 0.25", "camera = off"] {
            let (cfg, notes) = Config::parse(&alloc::format!("[mouse]\n{option}\n"));
            assert!(notes.is_empty(), "{notes:?}");
            assert!(!cfg.mouse.phone_pointer(), "{option}");
        }
    }

    fn pointer() -> Finger {
        let mut f = Finger::default();
        f.step(sample(0, false, (300, 300)), 1., 80);
        f
    }

    fn reply(now: u64, left: bool, ticket: u64, hit: Hit) -> Frame {
        let mut a = sample(now, left, (0, 0));
        a.display.ticket = ticket;
        a.display.hit = hit;
        a
    }

    #[test]
    fn menu_click_recovers_when_leaving_a_supported_app_without_reopening_the_phone() {
        let mut m = MenuClick::default();
        assert!(!m.step(0, false, false, 80));
        assert!(!m.step(1, true, false, 80));
        // Switching to a page with no surface while holding a touch.
        assert!(!m.step(300, true, true, 80));
        assert!(!m.step(305, false, true, 80));
        assert!(m.step(310, true, true, 80));
        assert!(m.step(389, true, true, 80));
        assert!(!m.step(390, true, true, 80));
        assert!(!m.step(391, false, true, 80));
        assert!(m.step(400, true, true, 80));
        assert!(!m.step(410, false, false, 80));
        assert!(!m.step(411, true, true, 80));
        assert!(!m.step(412, false, true, 80));
        assert!(m.step(415, true, true, 80));
    }

    #[test]
    fn stock_aliases_and_custom_native_actions() {
        let (m, _) = Config::parse(DEFAULT_INI);
        let menu = m.chain("menu", false);
        assert!(m.mouse.phone_touch);
        assert_eq!(m.mouse.phone_touch_speed, None);
        let raw = speed(m.mouse.phone_touch_speed, false);
        assert!((motion((70, 0), raw)[0] - 128.).abs() < 0.0001);
        assert_eq!(speed(m.mouse.phone_touch_speed, true), 1.);
        let (fixed, _) = Config::parse("[mouse]\nphone_touch_speed = 1\n");
        for absolute in [true, false] {
            assert_eq!(speed(fixed.mouse.phone_touch_speed, absolute), 1.);
        }
        assert!(menu_tap(&m, &menu));
        assert!(!navigating(&m, &[1]));
        for way in [Way::Up, Way::Down, Way::Left, Way::Right] {
            let k = way.key(&m).unwrap();
            assert!(navigating(&m, &[k]));
        }
        let altered = DEFAULT_INI
            .replace("Space = FRONTEND_ACCEPT", "F20 = FRONTEND_ACCEPT")
            .replace("Down = FRONTEND_DOWN", "F21 = FRONTEND_DOWN");
        let (n, _) = Config::parse(&altered);
        assert!(!menu_tap(&n, &n.chain("menu", false)));
        let (n, _) = Config::parse(&altered.replace("Mouse1 = key:Space", "Mouse1 = key:F20"));
        assert!(menu_tap(&n, &n.chain("menu", false)));
        assert_eq!(Way::Down.key(&n), Some(0x84));
        let (n, _) = Config::parse(&altered.replace("Mouse1 = key:Space", "Mouse1 = tap:key:F20"));
        assert!(!menu_tap(&n, &n.chain("menu", false)));
        let (n, _) = Config::parse("[mouse]\nphone_touch = off\nphone_touch_speed = 0.33\n");
        assert!(!n.mouse.phone_touch);
        assert_eq!(n.mouse.phone_touch_speed, Some(0.33));
    }

    #[test]
    fn absolute_grid_down_uses_the_current_contact_not_the_old_home() {
        let home = |now, left| {
            let mut frame = sample(now, left, (0, 0));
            frame.display.grid = true;
            frame.display.home = Some([168., 587.]);
            frame
        };
        let mut finger = Finger::default();
        finger.step(home(0, false), 1., 80);
        let mut press = home(42, true);
        press.contact = Some([520., 763.]);
        let out = finger.step(press, 1., 80);
        assert_eq!(out.pointer.unwrap().at, [520., 763.]);
        let up = finger.step(home(67, false), 1., 80);
        let dot = up.pointer.unwrap();
        assert!(dot.confirm && !up.accept && !up.dragged);
        assert_eq!(dot.at, [520., 763.]);
    }
    #[test]
    fn a_new_absolute_press_in_a_list_never_reuses_the_launcher_contact() {
        let mut finger = Finger::default();
        for reader in [false, true] {
            let list = |now, left| {
                let mut fr = sample(now, left, (0, 0));
                fr.display.home = Some([520., 763.]);
                fr.display.document = reader;
                fr.reader = reader;
                fr
            };
            finger.cancel(false);
            finger.step(list(0, false), 1., 80);
            let mut press = list(48, true);
            press.contact = Some([380., 434.]);
            let out = finger.step(press, 1., 80);
            assert_eq!(out.pointer.unwrap().at, [380., 434.]);
            let up = finger.step(list(55, false), 1., 80);
            let dot = up.pointer.unwrap();
            assert!(dot.confirm && !up.accept && !up.dragged);
            assert_eq!(dot.at, [380., 434.]);
        }
    }
    #[test]
    fn resolutions_use_same_visible_point_for_draw_and_hit() {
        for viewport in [
            [1920., 1080.],
            [2560., 1440.],
            [3840., 2160.],
            [3440., 1440.],
            [1024., 768.],
            [432., 768.],
            [1080., 1920.],
        ] {
            for at in [[0., 0.], [817.4, 1500.3], [428.5, 767.25], SIZE] {
                let drawn = scale(at, SIZE, viewport).unwrap();
                let hit = scale(drawn, viewport, SIZE).unwrap();
                for i in 0..2 {
                    assert!((at[i] - hit[i]).abs() < 0.001);
                }
            }
        }
        for broken in [
            [f32::NAN, 2.],
            [0., 1.],
            [800., f32::INFINITY],
            [-1., 2000.],
        ] {
            assert!(scale([0.; 2], broken, SIZE).is_none());
            assert!(scale([0.; 2], SIZE, broken).is_none());
        }
    }

    #[test]
    fn short_click_pins_location_waits_for_own_focus_then_pulses_exactly_once() {
        let mut f = pointer();
        let old = f.step(sample(8, false, (20, 5)), 1., 80).pointer.unwrap();
        assert_eq!(old.at, [452., 608.]);
        let down = f.step(sample(15, true, (0, 0)), 1., 80);
        assert!(!down.accept && down.pointer.unwrap().held);
        let req = f.step(sample(21, false, (0, 0)), 1., 80).pointer.unwrap();
        assert_ne!(req.ticket, old.ticket);
        let mut stale = reply(40, false, old.ticket, Hit::Ready);
        stale.delta = (99, 99);
        let out = f.step(stale, 1., 80);
        assert!(!out.accept);
        assert_eq!(out.pointer.unwrap(), req);
        let confirmed = f.step(reply(55, false, req.ticket, Hit::Ready), 1., 80);
        assert!(confirmed.tapped && confirmed.accept);
        let after = f.step(reply(67, false, req.ticket, Hit::Ready), 1., 80);
        assert!(!after.tapped && after.accept && after.pointer.is_none());
        assert!(
            !f.step(reply(135, false, req.ticket, Hit::Ready), 1., 80)
                .accept
        );
    }

    #[test]
    fn missing_hit_hidden_widget_or_new_surface_do_not_confirm_last_selection() {
        for case in 0..6 {
            let mut f = pointer();
            f.step(sample(10, true, (0, 0)), 1., 80);
            let req = f.step(sample(15, false, (0, 0)), 1., 80).pointer.unwrap();
            let mut a = reply(20, false, req.ticket, Hit::Ready);
            match case {
                0 => a.display.hit = Hit::Blank,
                1 => a.display.id = 2,
                2 => a.cancel = true,
                3 => a.display.id = 0,
                4 => a.reader = true,
                _ => {
                    a.now = 500;
                    a.display.when = 10;
                }
            }
            assert!(!f.step(a, 1., 80).accept);
            assert!(
                !f.step(reply(540, false, req.ticket, Hit::Ready), 1., 80)
                    .accept
            );
        }
    }

    #[test]
    fn fast_absolute_drag_after_button_down_is_not_a_click() {
        let mut f = pointer();
        let start = Frame {
            during_press: true,
            ..sample(16, true, (125, 2))
        };
        let out = f.step(start, 1., 80);
        assert!(out.dragged && !out.accept);
        assert_eq!(out.direction, Some(Way::Left));
        for t in (32..500).step_by(16) {
            let out = f.step(sample(t, false, (0, 0)), 1., 80);
            assert!(!out.tapped && !out.accept);
        }
    }

    #[test]
    fn one_frame_move_and_click_aims_without_swiping() {
        let mut f = pointer();
        let o = f.step(sample(15, true, (170, 10)), 1., 80);
        assert!(!o.dragged && o.direction.is_none());
        let req = f.step(sample(35, false, (0, 0)), 1., 80).pointer.unwrap();
        assert_eq!(req.at, [692., 616.]);
        assert!(
            f.step(reply(50, false, req.ticket, Hit::Ready), 1., 80)
                .tapped
        );
    }

    #[test]
    fn motion_on_both_sides_of_a_short_raw_tap_does_not_redirect_it() {
        let mut f = pointer();
        let o = f.step(
            Frame {
                edges: Edges {
                    down: Some((134, 25)),
                    up: Some((135, 25)),
                },
                ..sample(55, true, (208, 55))
            },
            1.,
            80,
        );
        let p = o.pointer.unwrap();
        assert!(p.confirm && !p.held && !o.dragged && !o.accept);
        assert_eq!(p.at, [636., 640.]);
        assert_eq!(o.after_release, Some((1, [752.8, 688.])));
        let o = f.step(reply(110, false, p.ticket, Hit::Ready), 1., 80);
        assert!(o.tapped && o.accept);
        assert!(!f.step(sample(165, false, (0, 0)), 1., 80).tapped);
    }
    #[test]
    fn a_genuine_swipe_counts_even_if_total_displacement_is_zero() {
        let mut f = pointer();
        let o = f.step(
            Frame {
                edges: Edges {
                    down: Some((0, 83)),
                    up: Some((0, 0)),
                },
                ..sample(45, true, (0, 0))
            },
            1.,
            80,
        );
        assert_eq!(o.direction, Some(Way::Down));
        assert!(o.dragged && !o.accept);
    }
    #[test]
    fn motion_after_a_second_poll_lift_is_not_drag_travel() {
        let mut f = pointer();
        f.step(sample(12, true, (0, 0)), 1., 80);
        let o = f.step(
            Frame {
                edges: Edges {
                    down: None,
                    up: Some((0, 0)),
                },
                ..sample(68, false, (-120, 120))
            },
            1.,
            80,
        );
        let p = o.pointer.unwrap();
        assert!(p.confirm && !o.dragged);
        assert_eq!(p.at, [420., 600.]);
        assert_eq!(o.after_release, Some((1, [228., 792.])));
    }
    #[test]
    fn hold_does_not_rearm_on_release_or_another_screen() {
        let mut f = pointer();
        let mut ticket = 0;
        for ms in (15..=415).step_by(20) {
            let out = f.step(sample(ms, true, (0, 0)), 1., 80);
            assert!(!out.accept);
            ticket = out.pointer.unwrap().ticket;
        }
        assert_ne!(ticket, 0);
        for ms in (430..=1030).step_by(20) {
            let out = f.step(reply(ms, true, ticket, Hit::Ready), 1., 80);
            assert!(out.accept);
            assert_eq!(out.tapped, ms == 430);
        }
        let lift = f.step(sample(1050, false, (0, 0)), 1., 80);
        assert!(!lift.accept && lift.pointer.is_none());
        assert!(
            !f.step(reply(1070, false, ticket, Hit::Ready), 1., 80)
                .accept
        );
    }

    #[test]
    fn neither_a_bring_in_press_nor_a_released_swipe_becomes_a_click() {
        let mut f = Finger::default();
        for now in [12, 32, 70, 130] {
            let out = f.step(sample(now, now < 70, (0, 0)), 1., 80);
            assert!(!out.accept && out.pointer.is_none());
        }
        for (motion, way) in [
            ((10, -69), Way::Down),
            ((120, -12), Way::Left),
            ((-98, 0), Way::Right),
            ((0, 63), Way::Up),
        ] {
            let mut f = pointer();
            f.step(sample(10, true, (0, 0)), 1., 80);
            let moved = f.step(sample(20, true, motion), 1., 80);
            assert!(moved.dragged);
            assert_eq!(moved.pointer.unwrap().ticket, 0);
            assert_eq!(moved.direction, Some(way));
            let end = f.step(sample(25, false, (0, 0)), 1., 80);
            assert!(!end.tapped && !end.accept && end.pointer.is_none());
            assert_eq!(f.step(sample(97, false, (0, 0)), 1., 80).direction, None);
        }
    }

    #[test]
    fn phone_fresh_click_but_not_an_already_held_press_may_interrupt_scroll() {
        let mut f = pointer();
        assert!(f.fresh_press(true));
        assert!(!f.fresh_press(false));
        let mut notch = sample(40, true, (0, 0));
        notch.cancel = true;
        let _ = f.step(notch, 1., 100);
        assert!(!f.fresh_press(true));
        let mut up = sample(50, false, (0, 0));
        up.cancel = true;
        let _ = f.step(up, 1., 100);
        assert!(f.fresh_press(true));
        let first = f.step(sample(65, true, (0, 0)), 1., 100);
        assert!(first.pointer.is_some_and(|p| p.held));
    }
    #[test]
    fn bounded_edge_travel_and_immediate_wheel_interruption() {
        let mut f = pointer();
        f.step(sample(5, true, (0, 0)), 1., 80);
        let out = f.step(sample(9, true, (i32::MAX, i32::MIN)), 10., 80);
        assert_eq!(out.pointer.unwrap().at, [864., 0.]);
        assert!(out.direction.is_some());
        let wheel = f.step(
            Frame {
                cancel: true,
                ..sample(15, true, (0, 0))
            },
            1.,
            80,
        );
        assert!(wheel.direction.is_none() && !wheel.accept && wheel.pointer.is_none());
        let idle = f.step(sample(25, false, (0, 0)), 1., 80);
        assert_eq!(idle.direction, None);
        assert!(idle.pointer.is_none());
    }

    #[test]
    fn phone_mouse_buttons_change_owners_only_after_individual_releases() {
        for start in [false, true] {
            for (a, b) in [(1, 2), (2, 1)] {
                let mut buttons = OwnedButtons::default();
                let mut check = |browse, readable, mut keys: Vec<u16>, want: &[u16]| {
                    buttons.filter(browse, readable, &mut keys);
                    assert_eq!(keys, want);
                };
                check(start, true, vec![a, 5], &[a, 5]);
                check(!start, true, vec![a, b, 5], &[b, 5]);
                check(start, true, vec![a, b, 5], &[5]);
                check(!start, true, vec![b, 5], &[5]);
                check(!start, true, vec![a, b, 5], &[a, 5]);
                check(!start, true, vec![], &[]);
                check(!start, true, vec![b], &[b]);
            }
        }
    }

    #[test]
    fn waking_mouse_press_on_phone_is_consumed_until_up() {
        let mut buttons = OwnedButtons::default();
        for (browse, readable) in [(true, false), (false, true), (true, true)] {
            let mut keys = vec![1, 2, 6];
            buttons.filter(browse, readable, &mut keys);
            assert_eq!(keys, [6]);
        }
        buttons.filter(false, true, &mut Vec::new());
        let mut fresh = vec![1, 2];
        buttons.filter(false, true, &mut fresh);
        assert_eq!(fresh, [1, 2]);
    }

    #[test]
    fn preserve_button_quarantine_through_overlay_focus_and_device_switch() {
        let mut buttons = OwnedButtons::default();
        let mut keys = vec![1, 2, 54];
        buttons.filter(true, true, &mut keys);
        assert_eq!(keys, [1, 2, 54]);
        buttons.filter(false, false, &mut Vec::new());
        for readable in [false, true, true] {
            let mut play = vec![1, 2, 54];
            buttons.filter(false, readable, &mut play);
            assert_eq!(play, [54]);
        }
        buttons.filter(false, true, &mut vec![54]);
        buttons.filter(false, true, &mut keys);
        assert_eq!(keys, [1, 2, 54]);
    }
}

#[cfg(test)]
mod document_tests {
    use super::*;
    fn frame(now: u64, y: i32, left: bool) -> Frame {
        Frame {
            now,
            left,
            delta: (0, y),
            reader: true,
            display: Display {
                id: 1,
                when: now,
                home: Some([400., 500.]),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    fn document() -> Finger {
        let mut f = Finger::default();
        f.step(frame(0, 0, false), 1., 80);
        f.step(frame(20, 0, true), 1., 80);
        f
    }
    #[test]
    fn phone_reader_fine_drag_immediately_follows_both_directions() {
        let mut f = document();
        let a = f.step(frame(70, -18, true), 1., 80);
        assert!(a.dragged);
        assert_eq!(a.direction, Some(Way::Down));
        assert_eq!(f.step(frame(90, 6, true), 1., 80).direction, Some(Way::Up));
        for t in [110, 130, 170, 220, 300] {
            let o = f.step(frame(t, 0, t < 200), 1., 80);
            assert_eq!(o.direction, None);
            assert!(!o.accept && !o.back);
        }
    }
    #[test]
    fn phone_reader_fast_lift_tracks_finger_and_never_carries_to_another_owner() {
        for reason in 0..5 {
            let mut f = document();
            let a = f.step(frame(60, -180, false), 1., 80);
            assert_eq!(a.direction, Some(Way::Down));
            assert_eq!(a.after_release, Some((1, [400., 212.])));
            assert_eq!(
                f.step(frame(90, 0, false), 1., 80).direction,
                Some(Way::Down)
            );
            let mut b = frame(110, 0, false);
            match reason {
                0 => b.display.id = 2,
                1 => b.cancel = true,
                2 => b.reader = false,
                3 => b.left = true,
                _ => b.display.id = 0,
            }
            for slot in [
                b,
                frame(130, 0, false),
                frame(170, 0, false),
                frame(190, 0, false),
            ] {
                let out = f.step(slot, 1., 80);
                assert!(!out.accept && !out.back && out.direction.is_none());
                assert!(!out.pointer.is_some_and(|p| p.confirm));
            }
        }
    }
}
