//! Session-local, versioned display data shared by the ASI and the Windows editor.
//! Only fixed-size atomic integers cross the process boundary. No pointers, paths or input logs.
use core::sync::atomic::{AtomicU64, Ordering::*};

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

#[repr(C)]
#[derive(Default)]
pub struct Frame {
    request: AtomicU64,
    updated: AtomicU64,
    state: AtomicU64,
    down: [AtomicU64; WORDS],
}

impl Frame {
    pub fn request(&self, now: u64, highlight: bool) {
        self.request.store(now * 2 + highlight as u64, Release);
    }
    pub fn wants_keys(&self, now: u64) -> bool {
        let request = self.request.load(Acquire);
        request & 1 != 0 && now.saturating_sub(request >> 1) < 750
    }
    pub fn write(&self, now: u64, id: usize, keys: Keys) {
        for (dst, src) in self.down.iter().zip(keys) {
            dst.store(src, Relaxed);
        }
        self.state.store(id as u64, Relaxed);
        self.updated.store(now, Release);
    }
    pub fn read(&self, now: u64) -> Option<(&'static str, Keys)> {
        let stamp = self.updated.load(Acquire);
        if stamp == 0 || now.saturating_sub(stamp) >= 750 {
            return None;
        }
        let state = *STATES.get(self.state.load(Relaxed) as usize)?;
        Some((state, core::array::from_fn(|i| self.down[i].load(Relaxed))))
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

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTickCount64() -> u64;
    fn CreateFileMappingA(
        file: usize,
        attrs: usize,
        protect: u32,
        high: u32,
        low: u32,
        name: *const u8,
    ) -> usize;
    fn OpenFileMappingA(access: u32, inherit: i32, name: *const u8) -> usize;
    fn MapViewOfFile(handle: usize, access: u32, high: u32, low: u32, size: usize) -> *mut Frame;
    fn UnmapViewOfFile(view: *mut Frame) -> i32;
    fn CloseHandle(handle: usize) -> i32;
}
pub fn now() -> u64 {
    // SAFETY: Windows monotonic uptime, no arguments.
    unsafe { GetTickCount64() }
}

pub struct Channel {
    handle: usize,
    view: core::ptr::NonNull<Frame>,
}
// SAFETY: process-wide mapping, atomic fields only. The owner unmaps after the last borrow.
unsafe impl Send for Channel {}
const TEMPLATE: &[u8] = b"Local\\TrueKeys.Bindings.v2.0000000000000000\0";
impl Channel {
    fn name(folder: u64) -> [u8; TEMPLATE.len()] {
        let mut name = [0; TEMPLATE.len()];
        name.copy_from_slice(TEMPLATE);
        for (i, digit) in name.iter_mut().rev().skip(1).take(16).enumerate() {
            *digit = b"0123456789abcdef"[((folder >> (4 * i)) & 15) as usize];
        }
        name
    }

    pub fn open(folder: u64) -> Option<Self> {
        // SAFETY: NUL-terminated name, non-inheritable FILE_MAP_WRITE handle.
        let handle = unsafe { OpenFileMappingA(2, 0, Self::name(folder).as_ptr()) };
        Self::map(handle)
    }

    pub fn create(folder: u64) -> Option<Self> {
        let name = Self::name(folder);
        const SIZE: usize = core::mem::size_of::<Frame>();
        // SAFETY: NUL-terminated name, pagefile-backed PAGE_READWRITE, default user ACL.
        // A new view is zeroed. Request the full size even for an existing mapping.
        let handle = unsafe { CreateFileMappingA(usize::MAX, 0, 4, 0, SIZE as u32, name.as_ptr()) };
        Self::map(handle)
    }

    fn map(handle: usize) -> Option<Self> {
        const SIZE: usize = core::mem::size_of::<Frame>();
        // SAFETY: we own this handle. Map the entire frame or close the handle on failure.
        unsafe {
            if handle == 0 {
                return None;
            }
            match core::ptr::NonNull::new(MapViewOfFile(handle, 2, 0, 0, SIZE)) {
                Some(view) => Some(Self { handle, view }),
                None => {
                    CloseHandle(handle);
                    None
                }
            }
        }
    }
    pub fn frame(&self) -> &Frame {
        // SAFETY: page-aligned mapping of SIZE bytes. Every bit pattern is valid.
        unsafe { self.view.as_ref() }
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        // SAFETY: these resources belong to this instance and are released once.
        unsafe {
            UnmapViewOfFile(self.view.as_ptr());
            CloseHandle(self.handle);
        }
    }
}
