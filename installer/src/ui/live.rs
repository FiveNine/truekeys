//! Display the focused game's current layout and transient input.
#[cfg_attr(not(test), allow(dead_code))]
#[path = "../../../crates/controls/src/key_codes.rs"]
mod codes;
#[cfg(windows)]
#[path = "live_windows.rs"]
mod platform;
#[cfg(not(windows))]
#[path = "live_linux.rs"]
mod platform;
use crate::app::live_frame as wire;
use eframe::egui;
use platform::Channel;
use std::time::{Duration, Instant};

pub(super) use codes::key_code as code;

pub struct Live {
    pub follow: bool,
    pub highlight: bool,
    channel: Option<Channel>,
    next: Instant,
    snapshot: Option<wire::Snapshot>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            follow: true,
            highlight: false,
            channel: None,
            next: Instant::now(),
            snapshot: None,
        }
    }
}

impl Live {
    pub fn pressed_code(&self, code: Option<u16>) -> bool {
        let (Some(snapshot), Some(vk)) = (&self.snapshot, code) else {
            return false;
        };
        let i = vk as usize;
        self.highlight && i < wire::KEYS && snapshot.keys[i / 64] & (1 << (i % 64)) != 0
    }

    pub fn base_for(&self, layout: &str) -> Option<&'static str> {
        let snapshot = self.snapshot.as_ref()?;
        (self.follow && snapshot.layout == layout && crate::editor::model::live_mouse_layer(layout))
            .then_some(snapshot.base)
    }

    pub fn available(&self) -> bool {
        self.channel.is_some()
    }

    pub fn connected(&self) -> bool {
        self.snapshot.is_some()
    }

    /// The top bar already reads the status file. Only poll the shared page
    /// here, and discard the last session's keys before attaching to another.
    pub fn poll(&mut self, ctx: &egui::Context, session: Option<u64>) -> Option<&'static str> {
        let now = Instant::now();
        if self
            .channel
            .as_ref()
            .is_some_and(|ch| Some(ch.id) != session)
        {
            self.channel = None;
            self.snapshot = None;
            self.next = now;
        }
        let id = session?;
        if self.channel.is_none() && now >= self.next {
            self.channel = Channel::open(id);
        }
        if self.available() && !self.follow && !self.highlight {
            #[cfg(windows)]
            if let Some(channel) = &mut self.channel {
                channel.stop_highlighting();
            }
            // Keep the switches usable, but let this editor's request expire.
            // A second Windows editor may still be refreshing the same page.
            self.snapshot = None;
            self.next = now;
            return None;
        }
        if now >= self.next {
            self.snapshot = self.channel.as_mut().and_then(|channel| {
                let t = platform::now();
                #[cfg(windows)]
                channel.request(t, self.highlight);
                #[cfg(not(windows))]
                channel.frame().request(t, self.highlight);
                channel.frame().read(t, self.highlight)
            });
            // Keep polling faster than the 105 ms tap window even if the game
            // has just lost focus. The first press back must remain visible.
            let delay = if self.connected() {
                33
            } else if self.available() && self.highlight {
                50
            } else {
                250
            };
            self.next = now + Duration::from_millis(delay);
        }
        ctx.request_repaint_after(self.next.saturating_duration_since(now));
        self.snapshot
            .as_ref()
            .filter(|_| self.follow)
            .map(|s| s.layout)
    }
}

#[cfg(test)]
#[path = "../../../crates/controls/src/live.rs"]
mod publisher;

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
