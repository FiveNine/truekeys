//! Windows ASI live view. One handle per open game folder, no per-frame file access.
#[path = "../../../crates/controls/src/key_codes.rs"]
mod codes;
#[allow(dead_code)]
#[path = "../../../crates/controls/src/live_frame.rs"]
mod wire;
use eframe::egui;
use std::time::{Duration, Instant};
use wire::{Channel, Keys};

pub struct Live {
    pub follow: bool,
    pub highlight: bool,
    channel: Option<(String, Channel)>,
    next: Instant,
    layout: Option<&'static str>,
    keys: Keys,
}
impl Default for Live {
    fn default() -> Self {
        Self {
            follow: true,
            highlight: true,
            channel: None,
            next: Instant::now(),
            layout: None,
            keys: Keys::default(),
        }
    }
}
impl Live {
    pub fn pressed(&self, key: &str) -> bool {
        self.highlight
            && codes::key_code(key).is_some_and(|vk| {
                let i = vk as usize;
                self.keys[i / 64] & (1 << (i % 64)) != 0
            })
    }
    pub fn available(&self) -> bool {
        self.channel.is_some()
    }
    pub fn connected(&self) -> bool {
        self.layout.is_some()
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        folder: &str,
        running: bool,
    ) -> Option<&'static str> {
        if !running || folder.is_empty() {
            self.channel = None;
            self.keys.fill(0);
            self.layout = None;
            return None;
        }
        let now = Instant::now();
        if self
            .channel
            .as_ref()
            .is_some_and(|(path, _)| path != folder)
        {
            self.channel = None;
            self.next = now;
        }
        if now >= self.next {
            if self.channel.is_none() {
                self.channel = Channel::open(wire::folder_id(folder.encode_utf16()))
                    .map(|c| (folder.to_owned(), c));
            }
            let snapshot = self.channel.as_ref().and_then(|(_, channel)| {
                let t = wire::now();
                channel.frame().request(t, self.highlight);
                channel.frame().read(t)
            });
            self.layout = snapshot.map(|(id, _)| id);
            self.keys = snapshot.map(|(_, keys)| keys).unwrap_or_default();
            self.next = now
                + Duration::from_millis(if self.connected() && (self.follow || self.highlight) {
                    33
                } else {
                    250
                });
        }
        ctx.request_repaint_after(self.next.saturating_duration_since(now));
        self.layout.filter(|_| self.follow)
    }
}

#[cfg(test)]
#[path = "../../../crates/controls/src/live.rs"]
mod publisher;

#[test]
fn follow_game() {
    use publisher::Publisher;
    let folder = format!("truekeys-test-{}", std::process::id());
    let mut game = Publisher::new(&format!("{folder}\\").encode_utf16().collect::<Vec<_>>());
    let mut view = Live::default();
    let ctx = egui::Context::default();
    let mut table = [0; 256];
    table[0x5a] = 128;
    assert_eq!(view.poll(&ctx, &folder, true), None);
    for &state in wire::STATES {
        assert!(crate::editor::model::state(state).is_some());
    }
    for (base, layer, aim, wheel, id) in [
        ("foot", "", false, false, "foot"),
        ("foot", "melee", true, false, "aim"),
        ("car", "", false, false, "car"),
        ("heli", "", false, false, "heli"),
        ("plane", "", false, false, "plane"),
        ("menu", "map", false, false, "map"),
        ("foot", "", false, true, "wheel"),
        ("car", "radio", false, false, "radio"),
        ("menu", "photo", false, false, "photo"),
        ("foot", "minigame", false, false, "lockpick"),
    ] {
        view.next = Instant::now();
        let keys = game.capture(true, &table, &[1, 256]).unwrap();
        game.publish(base, [layer].into_iter(), aim, wheel, keys);
        assert_eq!(view.poll(&ctx, &folder, true), Some(id));
        assert!(view.pressed("Z") && view.pressed("Mouse1") && view.pressed("WheelUp"));
        assert!(!view.pressed("W") && !view.pressed("WheelDown"));
    }
    view.follow = false;
    assert_eq!(view.poll(&ctx, &folder, true), None);
    assert!(view.pressed("Z"));
    assert!(game.capture(false, &table, &[]).is_none());
    view.next = Instant::now();
    view.poll(&ctx, &folder, true);
    assert!(!view.connected() && !view.pressed("Z"));
    view.poll(&ctx, &folder, false);
    assert!(view.channel.is_none());
}

#[test]
fn expiry_and_folder_isolation() {
    let frame = wire::Frame::default();
    frame.request(100, true);
    assert!(frame.wants_keys(120));
    assert!(!frame.wants_keys(850));
    frame.request(200, false);
    assert!(!frame.wants_keys(201));
    frame.write(100, 0, Keys::default());
    assert!(frame.read(849).is_some());
    assert!(frame.read(850).is_none());
    frame.write(100, usize::MAX, Keys::default());
    assert!(frame.read(101).is_none());
    let id = |s: &str| wire::folder_id(s.encode_utf16());
    assert_eq!(id("C:/Game/"), id("c:\\game"));
    assert_ne!(id("C:/Game"), id("C:/Other"));
}
