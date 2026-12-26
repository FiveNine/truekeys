//! Publish a display-only snapshot. No game input or bindings are modified here.
#[cfg(test)]
use super::wire;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "live_frame.rs"]
pub mod wire;
use wire::{Channel, Keys, STATES};

pub struct Publisher {
    channel: Option<Channel>,
    until: [u64; wire::KEYS],
}
impl Publisher {
    pub fn new(folder: &[u16]) -> Self {
        Self {
            channel: Channel::create(wire::folder_id(folder.iter().copied())),
            until: [0; wire::KEYS],
        }
    }
    pub fn capture(&mut self, focused: bool, table: &[u8; 256], held: &[u16]) -> Option<Keys> {
        let frame = self.channel.as_ref()?.frame();
        let now = wire::now();
        let mut keys = Keys::default();
        if !focused || !frame.wants_keys(now) {
            self.until.fill(0);
            if !focused {
                frame.write(0, 0, keys);
                return None;
            }
            return Some(keys);
        }
        // Keep brief taps visible for three 30 Hz display refreshes, including wheel notches.
        for &vk in held {
            if let Some(end) = self.until.get_mut(vk as usize) {
                *end = now + 105;
            }
        }
        for (vk, end) in self.until.iter_mut().enumerate() {
            if table.get(vk).is_some_and(|b| b & 0x80 != 0) {
                *end = now + 105;
            }
            if *end > now {
                keys[vk / 64] |= 1 << (vk % 64);
            }
        }
        Some(keys)
    }

    pub fn publish<'a>(
        &self,
        base: &str,
        layers: impl DoubleEndedIterator<Item = &'a str>,
        aim: bool,
        wheel: bool,
        keys: Keys,
    ) {
        if let Some(channel) = &self.channel {
            let id = layout(base, layers, aim, wheel);
            channel.frame().write(wire::now(), id, keys);
        }
    }
}

fn layout<'a>(
    base: &str,
    layers: impl DoubleEndedIterator<Item = &'a str>,
    aim: bool,
    wheel: bool,
) -> usize {
    let index = |s: &str| STATES.iter().position(|&id| id == s);
    let mut fallback = match base {
        "vehicle" => "car",
        "foot" if aim => "aim",
        other => other,
    };
    for layer in layers.rev() {
        match layer {
            "melee" => {
                if fallback == "foot" {
                    fallback = "melee";
                }
            }
            name => {
                if let Some(id) = index(if name == "minigame" { "lockpick" } else { name }) {
                    return id;
                }
            }
        }
    }
    index(if wheel { "wheel" } else { fallback }).unwrap_or(STATES.len())
}
