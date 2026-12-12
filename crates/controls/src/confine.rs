//! The Windows cursor stays in the game's window while the game is in front.
//!
//! For the mouse look a host pins the cursor to the window's centre, but menus and the map need it
//! free, and both the plug-in (menus) and the host (the map) used to free it by taking the clip
//! away altogether. With a second monitor beside the window the mouse then left the game: a drag on
//! the map stopped at the edge, and a click out there took the focus away.
//!
//! Here the clip is looked at with every message the window gets, and one that reaches outside the
//! window's client area is replaced by the client area, whoever set it. A host's pin is inside, so
//! it stays, except while a menu is up. The clip is let go when the window loses the focus, and
//! while the window's frame is in use (moving, sizing, its menu and buttons).

/// Left, top, right, bottom (the last two just outside), in screen pixels.
pub type Rect = [i32; 4];

/// Activation may deliver WM_ACTIVATE and WM_SETFOCUS for the same return. Snapshot held
/// buttons only once: a new click after that return must still work.
#[derive(Default)]
struct Refocus {
    away: bool,
    blocked: u8,
    pull_inside: bool,
}

impl Refocus {
    const fn new() -> Self {
        Self { away: false, blocked: 0, pull_inside: false }
    }

    fn leave(&mut self) {
        self.away = true;
        self.pull_inside = false;
        self.blocked = 0;
    }

    fn enter(&mut self, held: u8, confine: bool) {
        if self.away {
            self.away = false;
            self.pull_inside = confine;
            self.blocked = if confine { held } else { 0 };
        }
    }

    fn button(&mut self, vk: u16, down: bool) -> bool {
        let bit = 1u8 << vk;
        if !down {
            self.blocked &= !bit;
        }
        down && !self.away && self.blocked & bit == 0
    }
}

/// A pin: a clip a few pixels wide, as hosts set for the mouse look.
pub fn pinned(r: Rect) -> bool {
    r[2] - r[0] <= 4 || r[3] - r[1] <= 4
}

fn inside(r: Rect, of: Rect) -> bool {
    r[0] >= of[0] && r[1] >= of[1] && r[2] <= of[2] && r[3] <= of[3]
}

/// How long to wait before asking again for a clip Windows didn't give (ms).
const RETRY_MS: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Keep,
    /// Clip to this rectangle.
    Clip(Rect),
    /// No clip at all (a menu, with `confine_cursor = false`).
    Open,
}

/// The clip the plug-in set, and what it knows of the host's.
#[derive(Clone, Copy, Debug)]
pub struct Confine {
    /// The client area the clip was set for, and the clip Windows then reported.
    ours: Option<(Rect, Option<Rect>)>,
    /// The host's own clip, when last seen, was a pin.
    host_pin: bool,
    retry_at: u64,
}

impl Confine {
    pub const fn new() -> Self {
        Confine { ours: None, host_pin: false, retry_at: 0 }
    }

    /// What to do about the clip as it is now. `free`: a menu wants the cursor to move. After
    /// anything but `Keep`, call [`Confine::set`].
    pub fn step(&mut self, now: u64, clip: Option<Rect>, client: Rect, free: bool, confine: bool) -> Act {
        let is_pin = clip.is_some_and(pinned);
        let ours = self.ours.filter(|&(_, got)| got == clip);
        if ours.is_none() {
            self.host_pin = is_pin;
        }
        if !confine {
            return if free && is_pin { Act::Open } else { Act::Keep };
        }
        let fits = clip.is_some_and(|c| inside(c, client));
        match ours {
            // Set for where the window still is: nothing more to do, or Windows didn't take it.
            Some((at, _)) if at == client => {
                if fits || now < self.retry_at {
                    Act::Keep
                } else {
                    Act::Clip(client)
                }
            }
            // The window moved or changed its size.
            Some(_) => Act::Clip(client),
            None if fits && !(free && is_pin) => Act::Keep,
            None => Act::Clip(client),
        }
    }

    /// The clip was set for `client`; Windows now reports `got`.
    pub fn set(&mut self, now: u64, client: Rect, got: Option<Rect>) {
        self.ours = Some((client, got));
        self.retry_at = now + RETRY_MS;
    }

    /// Forgets the clip. Whether it is still in place (and so is the plug-in's to take away).
    pub fn let_go(&mut self, clip: Option<Rect>) -> bool {
        self.host_pin = false;
        self.ours.take().is_some_and(|(_, got)| got == clip)
    }

    /// The menu closed: whether the host had the cursor pinned, and so wants it pinned again.
    pub fn take_pin(&mut self) -> bool {
        let pin = core::mem::take(&mut self.host_pin);
        if pin {
            self.ours = None;
        }
        pin
    }
}

#[cfg(not(test))]
pub use window::*;

/// On the window's thread (which owns the cursor's show count).
#[cfg(not(test))]
mod window {
    use super::*;
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use host::os::{self, Hwnd};

    /// The step wants the cursor out (a menu, `[mouse] menu_cursor`).
    pub static WANT_OUT: AtomicBool = AtomicBool::new(false);
    /// The game is in play (not a menu or the map): no cursor over the picture. Hosts with a mouse
    /// look of their own hide it anyway; VODKA with its keyboard mode off doesn't.
    pub static PLAY: AtomicBool = AtomicBool::new(false);
    /// `[mouse] confine_cursor`.
    pub static CONFINE: AtomicBool = AtomicBool::new(true);
    /// `[mouse] cursor = vice`: the plug-in's own arrow instead of Windows' one.
    pub static OWN_CURSOR: AtomicBool = AtomicBool::new(true);
    /// The weapon wheel is open and wants the cursor where the mouse points it (`[mouse]
    /// wheel_cursor`).
    pub static WHEEL_ON: AtomicBool = AtomicBool::new(false);
    /// The wheel's pointer as the last step left it (inside the unit circle, y down; f32 bits, x
    /// high), the counts-to-pointer scale and the radius (share of the window's height), so the
    /// cursor can follow the counts that came since.
    static WHEEL_BASE: AtomicU64 = AtomicU64::new(0);
    static WHEEL_SCALE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    static WHEEL_RADIUS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    /// The window's client area (screen pixels) as `check` last saw it, and when the cursor was
    /// last moved from a mouse move (µs).
    static CLIENT: [core::sync::atomic::AtomicI32; 4] = [const { core::sync::atomic::AtomicI32::new(0) }; 4];
    static LIVE_AT: AtomicU64 = AtomicU64::new(0);
    /// The own arrow (an HCURSOR) and the size it was made for.
    static ARROW: AtomicU64 = AtomicU64::new(0);
    static ARROW_SIZE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

    /// The game's window (the last one whose messages came through here), for [`nudge`].
    static HWND: core::sync::atomic::AtomicIsize = core::sync::atomic::AtomicIsize::new(0);
    /// The cursor is pinned to the wheel's spot (the clip is ours to take away).
    static WHEEL_PINNED: AtomicBool = AtomicBool::new(false);
    /// A message of our own: the cursor's look changed, put it right now (not at the next mouse
    /// move, which may not come while the mouse is still).
    pub const NUDGE: u32 = os::WM_APP + 0x7C5;

    /// Asks the window's thread to show / hide / move the cursor now.
    pub fn nudge() {
        let h = HWND.load(Relaxed);
        if h != 0 {
            os::post_message_w(h as Hwnd, NUDGE, 0, 0);
        }
    }

    /// Sets the weapon wheel's pointer (inside the unit circle, y down), how far a mouse count
    /// moves it, the cursor's radius (share of the window's height), and whether it shows.
    pub fn set_wheel(on: bool, ptr: (f32, f32), scale: f32, radius: f32) {
        WHEEL_BASE.store(u64::from(ptr.0.to_bits()) << 32 | u64::from(ptr.1.to_bits()), Relaxed);
        WHEEL_SCALE.store(scale.to_bits(), Relaxed);
        WHEEL_RADIUS.store(radius.to_bits(), Relaxed);
        if WHEEL_ON.swap(on, Relaxed) != on {
            nudge();
        }
    }

    /// Where the wheel's cursor goes now: the step's pointer plus the counts since, in `client`.
    fn wheel_spot(client: [i32; 4]) -> [i32; 2] {
        let base = WHEEL_BASE.load(Relaxed);
        let (dx, dy) = crate::camera::pending();
        let s = f32::from_bits(WHEEL_SCALE.load(Relaxed));
        let (mut x, mut y) = (f32::from_bits((base >> 32) as u32) + dx as f32 * s, f32::from_bits(base as u32) + dy as f32 * s);
        let len2 = x * x + y * y;
        if len2 > 1.0 {
            let mut l = 1.0f32;
            for _ in 0..4 {
                l = 0.5 * (l + len2 / l);
            }
            x /= l;
            y /= l;
        }
        let r = f32::from_bits(WHEEL_RADIUS.load(Relaxed)) * (client[3] - client[1]) as f32;
        let (cx, cy) = ((client[0] + client[2]) / 2, (client[1] + client[3]) / 2);
        [cx + (x * r) as i32, cy + (y * r) as i32]
    }

    /// The cursor pinned at `to` (a clip one pixel wide, so Windows can't move it past the wheel's
    /// rim between two of our moves).
    fn pin_at(to: [i32; 2]) {
        let pin = [to[0], to[1], to[0] + 1, to[1] + 1];
        if os::clip_now() != Some(pin) {
            os::set_clip(Some(pin));
        }
        WHEEL_PINNED.store(true, Relaxed);
        if os::cursor_pos() != Some(to) {
            os::set_cursor_pos(to[0], to[1]);
        }
    }

    /// A mouse move while the wheel's cursor shows (any thread): it follows at once, at most once a
    /// millisecond.
    pub fn wheel_live() {
        if !WHEEL_ON.load(Relaxed) || !WHEEL_PINNED.load(Relaxed) {
            return;
        }
        let now = host::sys::now_us();
        if now.saturating_sub(LIVE_AT.load(Relaxed)) < 1000 {
            return;
        }
        LIVE_AT.store(now, Relaxed);
        let client = [0, 1, 2, 3].map(|i| CLIENT[i].load(Relaxed));
        if client[2] > client[0] && client[3] > client[1] {
            pin_at(wheel_spot(client));
        }
    }

    /// Sets whether a menu wants the cursor out; a change is put right at once.
    /// [`PLAY`], hidden at once when it starts (not at the next mouse move).
    pub fn set_play(on: bool) {
        if PLAY.swap(on, Relaxed) != on {
            nudge();
        }
    }

    /// Out but drawn as nothing: the map tab, where the map's own cursor follows ours (it must
    /// stay free to move) and our arrow on top would only be in the way.
    pub fn set_no_arrow(on: bool) {
        if NO_ARROW.swap(on, Relaxed) != on {
            nudge();
        }
    }

    pub fn set_want_out(on: bool) {
        if WANT_OUT.swap(on, Relaxed) != on {
            nudge();
        }
    }

    /// The arrow for `WM_SETCURSOR`: the own one, made for the window's size the first time
    /// (and again when that changes), or Windows' one.
    fn arrow(hwnd: Hwnd) {
        if NO_ARROW.load(Relaxed) {
            os::cursor_none();
            return;
        }
        if OWN_CURSOR.load(Relaxed) {
            if let Some(c) = os::client_on_screen(hwnd) {
                let size = crate::pointer_art::size_for(c[3] - c[1]);
                if ARROW_SIZE.load(Relaxed) != size {
                    let (px, hot) = crate::pointer_art::draw(size);
                    let h = os::cursor_from_pixels(size, hot, &px);
                    if h != 0 {
                        ARROW.store(h as u64, Relaxed);
                        ARROW_SIZE.store(size, Relaxed);
                    }
                }
                let h = ARROW.load(Relaxed) as usize;
                if h != 0 {
                    os::cursor_set(h);
                    return;
                }
            }
        }
        os::cursor_arrow();
    }

    fn wants_out() -> bool {
        WANT_OUT.load(Relaxed) || WHEEL_ON.load(Relaxed)
    }

    static STATE: host::lock::Lock<Confine> = host::lock::Lock::new(Confine::new());
    static OUT: AtomicBool = AtomicBool::new(false);
    /// The cursor was hidden for play (see `check`).
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    /// See [`set_no_arrow`]; and what `check` last drew for it.
    static NO_ARROW: AtomicBool = AtomicBool::new(false);
    static DRAWN_NO_ARROW: AtomicBool = AtomicBool::new(false);
    /// The window is being moved or sized, or its menu is open.
    static MODAL: AtomicBool = AtomicBool::new(false);
    /// The mouse pressed the window's frame: free until it is back over the game's picture.
    static FRAME: AtomicBool = AtomicBool::new(false);
    static LAST_INPUT: AtomicU64 = AtomicU64::new(0);
    static FOCUS: host::lock::Lock<Refocus> = host::lock::Lock::new(Refocus::new());

    const WM_ACTIVATE: u32 = 0x0006;
    const WM_SETFOCUS: u32 = 0x0007;
    const WM_ACTIVATEAPP: u32 = 0x001C;
    const WM_KILLFOCUS: u32 = 0x0008;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const WM_INPUT: u32 = 0x00FF;
    const WM_ENTERMENULOOP: u32 = 0x0211;
    const WM_EXITMENULOOP: u32 = 0x0212;
    const WM_ENTERSIZEMOVE: u32 = 0x0231;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const HTCLIENT: isize = 1;

    pub fn key_down(vk: u16) -> bool {
        key_down_or(vk, false)
    }

    /// [`key_down`], or `pressed`: a press since the last step that was let go again before it.
    pub fn key_down_or(vk: u16, pressed: bool) -> bool {
        let down = os::async_key_down(i32::from(vk)) || pressed;
        if crate::config::is_mouse_button(vk) { FOCUS.lock().button(vk, down) } else { down }
    }

    /// Keep a host's decision not to activate, and leave the title bar and borders to Windows.
    pub fn activation_result(msg: u32, lparam: isize, result: isize) -> isize {
        if CONFINE.load(Relaxed) && msg == WM_MOUSEACTIVATE && lparam & 0xFFFF == HTCLIENT && result == 1 {
            2 // MA_ACTIVATEANDEAT
        } else {
            result
        }
    }

    /// Before the host's and the game's own handling of a message.
    pub fn before(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) {
        HWND.store(hwnd as isize, Relaxed);
        match msg {
            NUDGE => check(hwnd),
            WM_KILLFOCUS | WM_ACTIVATEAPP | WM_ACTIVATE
                if msg == WM_KILLFOCUS || wparam & 0xFFFF == 0 => {
                    FOCUS.lock().leave();
                    let_go();
                }
            WM_SETFOCUS | WM_ACTIVATE => {
                if msg == WM_ACTIVATE && wparam & 0xFFFF == 1 {
                    // Keyboard activation (Alt+Tab), even if the last click was on a border.
                    FRAME.store(false, Relaxed);
                }
                let mut held = 0;
                for vk in [1, 2, 4, 5, 6] {
                    if os::async_key_down(vk) { held |= 1 << vk; }
                }
                FOCUS.lock().enter(held, CONFINE.load(Relaxed));
                check(hwnd);
            }
            // The window was clicked to the front by its title bar or an edge: pulling the cursor
            // off it would make it impossible to move or close the window.
            WM_MOUSEACTIVATE => FRAME.store(lparam & 0xFFFF != HTCLIENT, Relaxed),
            // Catch a release and a fresh press between two game frames.
            0x0202 | 0x0205 | 0x0208 | 0x020C => {
                let vk = match msg {
                    0x0202 => 1, // WM_LBUTTONUP
                    0x0205 => 2, // WM_RBUTTONUP
                    0x0208 => 4, // WM_MBUTTONUP
                    _ if wparam >> 16 == 1 => 5, // WM_XBUTTONUP
                    _ => 6,
                };
                FOCUS.lock().button(vk, false);
            }
            WM_NCLBUTTONDOWN => FRAME.store(true, Relaxed),
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                MODAL.store(true, Relaxed);
                let_go();
            }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => MODAL.store(false, Relaxed),
            // Mice send up to 8000 of these a second: one look a millisecond is plenty.
            WM_INPUT => {
                let now = host::sys::now_ms();
                if LAST_INPUT.swap(now, Relaxed) != now {
                    check(hwnd);
                }
            }
            _ => {}
        }
    }

    /// `WM_SETCURSOR` over the game's picture: the arrow while a menu wants it out, none in play.
    /// `true`: handled (the window procedure returns 1).
    pub fn set_cursor(hwnd: Hwnd, lparam: isize) -> bool {
        if lparam & 0xFFFF != HTCLIENT {
            return false;
        }
        if wants_out() {
            arrow(hwnd);
        } else if PLAY.load(Relaxed) && !FRAME.load(Relaxed) && os::in_front(hwnd) {
            os::cursor_none();
        } else {
            return false;
        }
        true
    }

    /// After it: whatever the host did to the clip is put right at once.
    pub fn after(hwnd: Hwnd, msg: u32) {
        if msg != WM_INPUT {
            check(hwnd);
        }
    }

    fn let_go() {
        if WHEEL_PINNED.swap(false, Relaxed) {
            os::set_clip(None);
        }
        let clip = os::clip_now();
        let ours = STATE.lock().let_go(clip);
        if ours {
            os::set_clip(None);
        }
    }

    fn check(hwnd: Hwnd) {
        if FOCUS.lock().away || !os::in_front(hwnd) || MODAL.load(Relaxed) {
            return;
        }
        if !WHEEL_ON.load(Relaxed) && WHEEL_PINNED.swap(false, Relaxed) {
            // The wheel closed: our pin goes (the clip below puts the window's back).
            os::set_clip(None);
            STATE.lock().let_go(None);
        }
        let want = wants_out();
        // In play or on the map tab: hidden, once each time it starts (leaving the map for play
        // keeps no arrow over the picture until the mouse moves).
        if !want && PLAY.load(Relaxed) {
            if !HIDDEN.swap(true, Relaxed) {
                os::cursor_none();
            }
        } else {
            HIDDEN.store(false, Relaxed);
        }
        if !want && OUT.swap(false, Relaxed) {
            // The menu closed: hidden again, and pinned to the centre if the host had it there.
            let pin = STATE.lock().take_pin();
            os::cursor_back(hwnd, pin);
            if PLAY.load(Relaxed) {
                os::cursor_none();
            }
        }
        let Some(client) = os::client_on_screen(hwnd) else { return };
        for (slot, v) in CLIENT.iter().zip(client) {
            slot.store(v, Relaxed);
        }
        // The weapon wheel: the cursor where the mouse points the wheel, pinned there (a clip one
        // pixel wide) so Windows can't move it past the wheel's rim between two of our moves.
        if WHEEL_ON.load(Relaxed) && !FRAME.load(Relaxed) {
            pin_at(wheel_spot(client));
            if !OUT.swap(true, Relaxed) {
                os::cursor_show();
                arrow(hwnd);
            }
            return;
        }
        if FRAME.load(Relaxed) {
            let over = os::cursor_pos().is_some_and(|[x, y]| x >= client[0] && x < client[2] && y >= client[1] && y < client[3]);
            if !over || os::async_key_down(1) {
                return;
            }
            FRAME.store(false, Relaxed);
        }
        let now = host::sys::now_ms();
        let clip = os::clip_now();
        let unpins = want && clip.is_some_and(pinned);
        // Not held across the Windows calls: they may send this window a message.
        let act = STATE.lock().step(now, clip, client, want, CONFINE.load(Relaxed));
        match act {
            Act::Keep => {}
            Act::Clip(_) | Act::Open => {
                os::set_clip(if let Act::Clip(r) = act { Some(r) } else { None });
                let got = os::clip_now();
                STATE.lock().set(now, client, got);
            }
        }
        // Windows sometimes delays a new clip on activation. Put an outside cursor back
        // inside once, without waiting for a mouse move or a click on the other monitor.
        let pull_inside = core::mem::take(&mut FOCUS.lock().pull_inside);
        if pull_inside && CONFINE.load(Relaxed) && os::in_front(hwnd) {
            if let Some([x, y]) = os::cursor_pos() {
                if x < client[0] || x >= client[2] || y < client[1] || y >= client[3] {
                    os::set_cursor_pos((client[0] + client[2]) / 2, (client[1] + client[3]) / 2);
                }
            }
        }
        // Shown once per menu, and again when the host pinned (and hid) it meanwhile.
        let no_arrow = NO_ARROW.load(Relaxed);
        let switched = DRAWN_NO_ARROW.swap(no_arrow, Relaxed) != no_arrow;
        if want && (!OUT.swap(true, Relaxed) || unpins) {
            os::cursor_show();
            // Not only at the next mouse move: the arrow may have been taken away in play.
            arrow(hwnd);
        } else if want && switched {
            // Onto or off the map tab: the arrow goes or comes back at once.
            arrow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_with_buttons_down_requires_a_release_per_button() {
        let mut focus = Refocus::new();
        focus.leave();
        assert!(!focus.button(1, true));
        focus.enter((1 << 1) | (1 << 2), true);
        assert!(focus.pull_inside);
        assert!(!focus.button(2, true));
        assert!(!focus.button(1, false));
        focus.enter(1 << 1, true); // duplicate activation
        assert!(focus.button(1, true));
        assert!(!focus.button(2, true));
        focus.leave();
        focus.enter(1 << 1, false);
        assert!(!focus.pull_inside);
        assert!(focus.button(1, true));
    }

    /// Two monitors, the second to the left of the main one.
    const DESKTOP: Rect = [-1920, 0, 2560, 1440];
    const LEFT: Rect = [-1920, 0, 0, 1080];
    const MAIN: Rect = [0, 0, 2560, 1440];
    const PIN: Rect = [-960, 540, -959, 541];

    /// One check; the clip afterwards, as Windows would have it.
    fn run(c: &mut Confine, now: u64, clip: Rect, client: Rect, free: bool) -> Rect {
        match c.step(now, Some(clip), client, free, true) {
            Act::Keep => clip,
            Act::Clip(r) => {
                c.set(now, client, Some(r));
                r
            }
            Act::Open => unreachable!(),
        }
    }

    #[test]
    fn a_free_cursor_is_kept_in_the_window() {
        for client in [LEFT, MAIN, [-1500, 200, -220, 920], [-400, 100, 880, 820]] {
            let mut c = Confine::new();
            // The host let it go for the map, again and again.
            for now in 0..5 {
                assert_eq!(run(&mut c, now, DESKTOP, client, false), client);
                assert_eq!(run(&mut c, now, client, client, false), client);
            }
        }
    }

    #[test]
    fn a_pin_stays_in_play_and_goes_in_a_menu() {
        let mut c = Confine::new();
        assert_eq!(run(&mut c, 0, PIN, LEFT, false), PIN);
        assert_eq!(run(&mut c, 1, PIN, LEFT, true), LEFT);
        assert_eq!(run(&mut c, 2, LEFT, LEFT, true), LEFT);
        assert!(c.take_pin(), "the host wants its pin back");
        assert_eq!(run(&mut c, 3, PIN, LEFT, false), PIN);
    }

    #[test]
    fn no_pin_back_when_the_host_let_go_meanwhile() {
        let mut c = Confine::new();
        run(&mut c, 0, PIN, LEFT, true);
        // Pause menu to map: the host opens the clip.
        assert_eq!(run(&mut c, 1, DESKTOP, LEFT, true), LEFT);
        assert!(!c.take_pin());
        assert_eq!(run(&mut c, 2, LEFT, LEFT, false), LEFT);
    }

    #[test]
    fn follows_the_window() {
        let mut c = Confine::new();
        let small = [-1500, 200, -220, 920];
        assert_eq!(run(&mut c, 0, DESKTOP, small, false), small);
        // Larger around the old clip (windowed to borderless), then on the other monitor.
        assert_eq!(run(&mut c, 1, small, LEFT, false), LEFT);
        assert_eq!(run(&mut c, 2, LEFT, MAIN, false), MAIN);
        // A host's pin left behind on the other monitor isn't in the window.
        assert_eq!(run(&mut c, 3, PIN, MAIN, false), MAIN);
    }

    #[test]
    fn a_refused_clip_is_asked_for_again_but_not_at_once() {
        let mut c = Confine::new();
        assert_eq!(c.step(0, Some(DESKTOP), LEFT, false, true), Act::Clip(LEFT));
        c.set(0, LEFT, Some(DESKTOP));
        assert_eq!(c.step(1, Some(DESKTOP), LEFT, false, true), Act::Keep);
        assert_eq!(c.step(RETRY_MS, Some(DESKTOP), LEFT, false, true), Act::Clip(LEFT));
    }

    #[test]
    fn only_its_own_clip_is_taken_away() {
        let mut c = Confine::new();
        assert!(!c.let_go(Some(PIN)));
        run(&mut c, 0, DESKTOP, LEFT, false);
        assert!(!c.let_go(Some(PIN)));
        run(&mut c, 0, DESKTOP, LEFT, false);
        assert!(c.let_go(Some(LEFT)));
        assert!(!c.let_go(Some(LEFT)));
    }

    #[test]
    fn switched_off_it_only_unpins_for_menus() {
        let mut c = Confine::new();
        assert_eq!(c.step(0, Some(DESKTOP), LEFT, false, false), Act::Keep);
        assert_eq!(c.step(0, Some(PIN), LEFT, false, false), Act::Keep);
        assert_eq!(c.step(0, Some(PIN), LEFT, true, false), Act::Open);
        c.set(0, LEFT, Some(DESKTOP));
        assert_eq!(c.step(1, Some(DESKTOP), LEFT, true, false), Act::Keep);
        assert!(c.take_pin());
    }
}
