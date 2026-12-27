//! Session-local, versioned display data shared by the runtime and the editor.
//! Only fixed-size atomic integers cross the process boundary. No pointers, paths or input logs.
use core::sync::atomic::{fence, AtomicU64, Ordering::*};

// Bump all channel names together if the shared frame format changes.
macro_rules! version {
    () => {
        "v5"
    };
}

pub const WINDOWS_KEY: &str = concat!("live-win-", version!());
pub const LINUX_KEY: &str = concat!("live-", version!());
pub const LINUX_PREFIX: &str = concat!("truekeys-live-", version!(), "-");
const TEMPLATE: &[u8] = concat!(
    "Local\\TrueKeys.Bindings.",
    version!(),
    ".0000000000000000\0"
)
.as_bytes();

pub const STATES: &[&str] = &[
    "foot",
    "aim",
    "melee",
    "wheel",
    "parachute",
    "lockpick",
    "pool_cue",
    "pool_ball",
    "car",
    "motorbike",
    "bicycle",
    "boat",
    "heli",
    "plane",
    "passenger",
    "radio",
    "radio_tabs",
    "radio_episodes",
    "talk",
    "menu",
    "map",
    "photo",
];
pub const KEYS: usize = 258;
const WORDS: usize = KEYS.div_ceil(64);
pub type Keys = [u64; WORDS];

pub const EXPIRE_MS: u64 = 750;

/// In order of increasing work, so two viewers can share a single capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Interest {
    #[default]
    Idle,
    Layout,
    Highlights,
}

impl Interest {
    pub fn from_request(request: u64) -> Self {
        match request {
            0 => Self::Idle,
            n if n & 1 == 0 => Self::Layout,
            _ => Self::Highlights,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Snapshot {
    pub layout: &'static str,
    pub base: &'static str,
    pub keys: Keys,
}

#[repr(C)]
#[derive(Default)]
pub struct Frame {
    request: AtomicU64,
    // Windows readers share one layout heartbeat. Only opt-in readers claim
    // a slot, so layout polling can never renew another editor's key request.
    pub highlights: [AtomicU64; 8],
    sequence: AtomicU64,
    updated: AtomicU64,
    base: AtomicU64,
    state: AtomicU64,
    down: [AtomicU64; WORDS],
    tag: AtomicU64,
}

impl Frame {
    pub fn request(&self, now: u64, highlight: bool) {
        self.request.store(now * 2 + highlight as u64, Release);
    }
    pub fn request_layout(&self, now: u64) {
        // A delayed Windows poll must not move the shared heartbeat backwards.
        self.request.fetch_max(now * 2, Release);
    }
    pub fn requested(&self) -> u64 {
        self.request.load(Acquire)
    }

    // Windows uses the same uptime clock in both processes. On Linux the
    // publisher measures time since the request changed instead (Wine).
    pub fn interest(&self, clock: impl FnOnce() -> u64) -> Interest {
        let request = self.requested();
        // Avoid a platform clock call on each tick before an editor attaches.
        if request == 0 {
            return Interest::Idle;
        }
        let now = clock();
        if now.saturating_sub(request >> 1) >= EXPIRE_MS {
            return Interest::Idle;
        }
        if self.highlights.iter().any(|slot| slot.load(Acquire) > now) {
            Interest::Highlights
        } else {
            Interest::from_request(request)
        }
    }

    pub fn marked(&self, session: u64) -> bool {
        self.tag.load(Acquire) == TAG ^ session
    }
    pub fn mark(&self, session: u64) {
        self.tag.store(TAG ^ session, Release);
    }

    /// Clear the last snapshot once, without overwriting a new reader request.
    pub fn clear(&self) {
        if self.updated.load(Relaxed) != 0 {
            self.write(0, 0, 0, Keys::default());
        }
    }

    #[cfg(test)]
    pub fn assert_cleared(&self) {
        // An expired read alone would not prove the shared bitmap was erased.
        assert_eq!(self.updated.load(Relaxed), 0);
        assert!(self.down.iter().all(|word| word.load(Relaxed) == 0));
    }

    // One writer. The timestamp may be identical for several frames, particularly
    // when echoing a Linux request. An odd sequence marks a write in progress.
    pub fn write(&self, now: u64, id: usize, base: usize, keys: Keys) {
        let seq = self.sequence.load(Relaxed) & !1;
        self.sequence.store(seq.wrapping_add(1), Relaxed);
        fence(Release);
        for (dst, src) in self.down.iter().zip(keys) {
            dst.store(src, Relaxed);
        }
        self.state.store(id as u64, Relaxed);
        self.base.store(base as u64, Relaxed);
        self.updated.store(now, Relaxed);
        self.sequence.store(seq.wrapping_add(2), Release);
    }

    pub fn read(&self, now: u64, highlight: bool) -> Option<Snapshot> {
        // Bound retries even if the game stopped in the middle of a write.
        for _ in 0..8 {
            let start = self.sequence.load(Acquire);
            if start & 1 != 0 {
                core::hint::spin_loop();
                continue;
            }
            let stamp = self.updated.load(Relaxed);
            let state = self.state.load(Relaxed) as usize;
            let base = self.base.load(Relaxed) as usize;
            // A previous request or another viewer may have left a bitmap on this page.
            let keys = if highlight {
                core::array::from_fn(|i| self.down[i].load(Relaxed))
            } else {
                Keys::default()
            };
            fence(Acquire);
            if self.sequence.load(Relaxed) != start {
                continue;
            }
            if stamp == 0 || now.saturating_sub(stamp) >= EXPIRE_MS {
                return None;
            }
            return Some(Snapshot {
                layout: *STATES.get(state)?,
                base: *STATES.get(base)?,
                keys,
            });
        }
        None
    }
}

// Match a Windows directory with or without the trailing separator used by exe_dir.
// The hash distinguishes installations, it is not an access control mechanism.
pub fn folder_id(path: impl Iterator<Item = u16>) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mut separator = false;
    for mut c in path {
        if c == 47 || c == 92 {
            separator = true;
            continue;
        }
        if separator {
            hash = (hash ^ 92).wrapping_mul(0x100000001b3);
            separator = false;
        }
        if (65..=90).contains(&c) {
            c += 32;
        }
        hash = (hash ^ u64::from(c)).wrapping_mul(0x100000001b3);
    }
    hash
}

pub const TAG: u64 = 0x544b_4c49_5645_0001;
pub const SIZE: usize = core::mem::size_of::<Frame>();
pub fn name(folder: u64) -> [u8; TEMPLATE.len()] {
    let mut name = [0; TEMPLATE.len()];
    name.copy_from_slice(TEMPLATE);
    for (i, digit) in name.iter_mut().rev().skip(1).take(16).enumerate() {
        *digit = b"0123456789abcdef"[((folder >> (4 * i)) & 15) as usize];
    }
    name
}
