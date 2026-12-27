use super::wire::{name, Frame, EXPIRE_MS};
use std::sync::atomic::Ordering::Relaxed;
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTickCount64() -> u64;
    #[cfg(test)]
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
    pub id: u64,
    handle: usize,
    // Index and deadline of this window's last successful opt-in.
    highlight: Option<(usize, u64)>,
    view: core::ptr::NonNull<Frame>,
}
// SAFETY: process-wide mapping, atomic fields only. The owner unmaps after the last borrow.
unsafe impl Send for Channel {}
impl Channel {
    pub fn open(folder: u64) -> Option<Self> {
        // SAFETY: NUL-terminated name, non-inheritable FILE_MAP_WRITE handle.
        let handle = unsafe { OpenFileMappingA(2, 0, name(folder).as_ptr()) };
        Self::map(handle, folder)
    }

    #[cfg(test)]
    pub fn address(&self) -> core::ptr::NonNull<u8> {
        self.view.cast()
    }
    #[cfg(test)]
    pub fn create(folder: u64) -> Option<Self> {
        let name = name(folder);
        const SIZE: usize = core::mem::size_of::<Frame>();
        // SAFETY: NUL-terminated name, pagefile-backed PAGE_READWRITE, default user ACL.
        // A new view is zeroed. Request the full size even for an existing mapping.
        let handle = unsafe { CreateFileMappingA(usize::MAX, 0, 4, 0, SIZE as u32, name.as_ptr()) };
        Self::map(handle, folder)
    }

    fn map(handle: usize, id: u64) -> Option<Self> {
        const SIZE: usize = core::mem::size_of::<Frame>();
        // SAFETY: we own this handle. Map the entire frame or close the handle on failure.
        unsafe {
            if handle == 0 {
                return None;
            }
            match core::ptr::NonNull::new(MapViewOfFile(handle, 2, 0, 0, SIZE)) {
                Some(view) => Some(Self {
                    handle,
                    view,
                    id,
                    highlight: None,
                }),
                None => {
                    CloseHandle(handle);
                    None
                }
            }
        }
    }
    pub fn stop_highlighting(&mut self) {
        if let Some((i, deadline)) = self.highlight.take() {
            // A suspended editor must not clear a slot reclaimed by another.
            let _ = self.frame().highlights[i].compare_exchange(deadline, 0, Relaxed, Relaxed);
        }
    }

    pub fn request(&mut self, now: u64, highlight: bool) {
        if !highlight {
            self.stop_highlighting();
        } else {
            let next = now + EXPIRE_MS;
            // Only deadlines are shared. No process IDs or input history.
            let slots = &self.frame().highlights;
            let renewed = self.highlight.and_then(|(i, old)| {
                slots[i]
                    .compare_exchange(old, next, Relaxed, Relaxed)
                    .ok()
                    .map(|_| i)
            });
            let index = renewed.or_else(|| {
                slots.iter().position(|slot| {
                    let old = slot.load(Relaxed);
                    old <= now && slot.compare_exchange(old, next, Relaxed, Relaxed).is_ok()
                })
            });
            self.highlight = index.map(|i| (i, next));
        }
        self.frame().request_layout(now);
    }

    pub fn frame(&self) -> &Frame {
        // SAFETY: page-aligned mapping of SIZE bytes. Every bit pattern is valid.
        unsafe { self.view.as_ref() }
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.stop_highlighting();
        // SAFETY: these resources belong to this instance and are released once.
        unsafe {
            UnmapViewOfFile(self.view.as_ptr());
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
pub fn test_publisher(id: u64) -> (Option<Channel>, u64) {
    (Channel::create(id), 0)
}
#[cfg(test)]
pub fn test_linux(_: u64) -> Option<Channel> {
    None
}
