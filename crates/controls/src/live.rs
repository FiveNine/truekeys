//! Publish a display-only snapshot. No game input or bindings are modified here.
#[cfg(test)]
use super::{codes, wire};
#[cfg(not(test))]
use crate::config::key_codes as codes;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "live_frame.rs"]
pub mod wire;
#[cfg(test)]
use super::platform::Channel as Page;
#[cfg(not(test))]
use crate::host::live::Page;
use wire::{Interest, Keys, STATES};

// Three 30 Hz repaints, including a little scheduling slack for brief taps.
const TAP_MS: u64 = 105;
const RETRY_MS: u64 = 500;

#[derive(Default)]
pub struct Mode {
    pub aim: bool,
    pub wheel: bool,
    pub lockpick: bool,
}

// A Linux mapping can outlive its editor. Only a change to its request
// after attachment can activate it. Echo the editor's own clock on writes.
struct LinuxViewer {
    page: Page,
    request: u64,
    seen: u64,
    interest: Interest,
}

/// Mouse input has its own source on native hosts. The gameplay loop only
/// samples bound codes. Read the rest lazily, only when highlighting is active.
pub fn unbound_mouse<'a>(
    bound: &'a [u16],
    presses: u32,
    wheel: i32,
    down: impl Fn(i32) -> bool + 'a,
) -> impl Iterator<Item = u16> + 'a {
    codes::MOUSE_BUTTONS
        .iter()
        .copied()
        .chain([codes::WHEEL_UP, codes::WHEEL_DOWN])
        .filter(move |&vk| bound.binary_search(&vk).is_err())
        .filter(move |&vk| match vk {
            codes::WHEEL_UP => wheel > 0,
            codes::WHEEL_DOWN => wheel < 0,
            _ => presses & (1 << vk) != 0 || down(i32::from(vk)),
        })
}

pub struct Publisher {
    windows: Option<Page>,
    #[cfg(not(test))]
    win_id: u64,
    #[cfg(not(test))]
    lifetime: Option<crate::host::live::Lifetime>,
    linux: Option<LinuxViewer>,
    linux_id: u64,
    retry: u64,
    previous: Interest,
    until: [u64; wire::KEYS],
}

fn frame(page: &Page) -> &wire::Frame {
    // SAFETY: page-aligned view of exactly SIZE bytes. Frame is entirely atomic.
    unsafe { page.address().cast::<wire::Frame>().as_ref() }
}

impl Publisher {
    pub fn new(folder: &[u16]) -> Self {
        let id = wire::folder_id(folder.iter().copied());
        // Advertise the actual channel through the status file, even if the editor
        // sees a different spelling of the folder (junctions, Wine drives, etc.).
        #[cfg(not(test))]
        let id = (id ^ crate::host::sys::now_us().rotate_left(19)).max(1);
        #[cfg(not(test))]
        let (channel, session) = {
            let name = wire::name(id);
            let channel = core::ffi::CStr::from_bytes_with_nul(&name)
                .ok()
                .and_then(|name| Page::named(name, wire::SIZE));
            let session = if crate::host::live::linux_host() {
                id
            } else {
                0
            };
            (channel, session)
        };
        #[cfg(test)]
        let (channel, session) = super::platform::test_publisher(id);
        Self {
            windows: channel,
            #[cfg(not(test))]
            win_id: id,
            #[cfg(not(test))]
            lifetime: crate::host::live::Lifetime::new(id),
            linux: None,
            linux_id: session,
            retry: 0,
            previous: Interest::Idle,
            until: [0; wire::KEYS],
        }
    }

    #[cfg(not(test))]
    pub fn append_status(&self, text: &mut alloc::string::String) {
        use core::fmt::Write;
        if let Some(lifetime) = &self.lifetime {
            let _ = writeln!(text, "{lifetime}");
        }
        if self.windows.is_some() {
            let _ = writeln!(text, "{} {:016x}", wire::WINDOWS_KEY, self.win_id);
        }
        if self.linux_id != 0 {
            let _ = writeln!(text, "{} {:016x}", wire::LINUX_KEY, self.linux_id);
        }
    }

    fn linux_interest(&mut self, now: u64) -> Interest {
        if self.linux_id == 0 {
            return Interest::Idle;
        }
        if let Some(viewer) = &mut self.linux {
            let request = frame(&viewer.page).requested();
            if request != viewer.request {
                viewer.request = request;
                viewer.seen = now;
                viewer.interest = Interest::from_request(request);
            }
            let age = now.saturating_sub(viewer.seen);
            // Let a stalled editor resume for one more timeout. Drop a
            // closed editor's mapping promptly so a replacement can attach.
            if request != 0 && age < 2 * wire::EXPIRE_MS {
                if age >= wire::EXPIRE_MS {
                    viewer.interest = Interest::Idle;
                }
                return viewer.interest;
            }
            self.linux = None;
        }

        if now >= self.retry {
            self.retry = now + RETRY_MS;
            #[cfg(not(test))]
            let page = Page::linux(wire::LINUX_PREFIX, self.linux_id, wire::SIZE);
            #[cfg(test)]
            let page = super::platform::test_linux(self.linux_id);
            if let Some(page) = page.filter(|p| frame(p).marked(self.linux_id)) {
                self.linux = Some(LinuxViewer {
                    request: frame(&page).requested(),
                    seen: now,
                    interest: Interest::Idle,
                    page,
                });
            }
        }
        Interest::Idle
    }

    pub fn capture(
        &mut self,
        now: u64,
        focused: bool,
        table: &[u8; 256],
        held: &[u16],
        extra: impl Iterator<Item = u16>,
    ) -> Option<Keys> {
        let linux = self.linux_interest(now);
        let interest = if focused {
            let windows = self
                .windows
                .as_ref()
                .map_or(Interest::Idle, |p| frame(p).interest(ticks));
            windows.max(linux)
        } else {
            Interest::Idle
        };
        let previous = core::mem::replace(&mut self.previous, interest);
        if previous == Interest::Highlights && interest != previous {
            self.until.fill(0);
        }
        match interest {
            Interest::Idle => {
                if previous != Interest::Idle {
                    for page in self
                        .windows
                        .iter()
                        .chain(self.linux.iter().map(|v| &v.page))
                    {
                        frame(page).write(0, 0, 0, Keys::default());
                    }
                }
                None
            }
            Interest::Layout => Some(Keys::default()),
            Interest::Highlights => Some(self.highlights(now, table, held, extra)),
        }
    }

    fn highlights(
        &mut self,
        now: u64,
        table: &[u8; 256],
        held: &[u16],
        extra: impl Iterator<Item = u16>,
    ) -> Keys {
        let mut keys = Keys::default();
        for vk in held.iter().copied().chain(extra) {
            if let Some(end) = self.until.get_mut(vk as usize) {
                *end = now + TAP_MS;
            }
        }
        for (vk, end) in self.until.iter_mut().enumerate() {
            // Some hosts mirror a navigation press into the raw numpad slot.
            // The filtered held list above still allows two genuine presses.
            if table.get(vk).is_some_and(|b| b & 0x80 != 0)
                && !codes::numpad_twin(vk as u16)
                    .is_some_and(|nav| table[nav as usize] & 0x80 != 0 || held.contains(&nav))
            {
                *end = now + TAP_MS;
            }
            if *end > now {
                keys[vk / 64] |= 1 << (vk % 64);
            }
        }
        keys
    }

    pub fn publish<'a>(
        &self,
        base: &str,
        layers: impl DoubleEndedIterator<Item = &'a str>,
        mode: Mode,
        keys: Keys,
    ) {
        let base = if base == "vehicle" { "car" } else { base };
        let base_id = index(base).unwrap_or(STATES.len());
        let id = mode.layout(base, layers).unwrap_or(base_id);
        let send = |page: &Page, stamp, interest| match interest {
            Interest::Idle => (),
            Interest::Layout => frame(page).write(stamp, id, base_id, Keys::default()),
            Interest::Highlights => frame(page).write(stamp, id, base_id, keys),
        };
        if let Some(page) = &self.windows {
            let now = ticks();
            send(page, now, frame(page).interest(|| now));
        }
        if let Some(viewer) = &self.linux {
            send(&viewer.page, viewer.request >> 1, viewer.interest);
        }
    }
}

fn index(s: &str) -> Option<usize> {
    STATES.iter().position(|&id| id == s)
}

impl Mode {
    /// The topmost recognized layer wins. None keeps the original base.
    fn layout<'a>(
        &self,
        base: &str,
        layers: impl DoubleEndedIterator<Item = &'a str>,
    ) -> Option<usize> {
        let mut melee = false;
        for layer in layers.rev() {
            match layer {
                "melee" => melee = true,
                "minigame" => return index("lockpick"),
                name => {
                    if let Some(id) = index(name) {
                        return Some(id);
                    }
                }
            }
        }

        // Lockpicking is detected even without an optional [minigame] section.
        match base {
            _ if self.lockpick => index("lockpick"),
            _ if self.wheel => index("wheel"),
            "foot" if self.aim => index("aim"),
            "foot" if melee => index("melee"),
            _ => None,
        }
    }
}

fn ticks() -> u64 {
    #[cfg(not(test))]
    {
        crate::host::win::now_ms()
    }
    #[cfg(test)]
    {
        super::platform::now()
    }
}
