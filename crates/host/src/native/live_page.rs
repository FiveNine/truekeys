use super::{close, syscall, SYS_OPEN};
/// Linux x86-64 tmpfs page shared with the desktop editor. Never follow links,
/// create files or map a different user's file.
pub(crate) fn live_page(path: &core::ffi::CStr, size: usize) -> Option<core::ptr::NonNull<u8>> {
    // SAFETY: x86-64 Linux ABI. fstat fills 144 bytes. mmap is MAP_SHARED, never executable.
    unsafe {
        let fd = syscall(SYS_OPEN, [path.as_ptr() as usize, 0xa0802, 0, 0, 0, 0]); // RDWR | NOFOLLOW | CLOEXEC | NONBLOCK
        if fd < 0 {
            return None;
        }
        let mut stat = [0u64; 18];
        let ok = syscall(5, [fd as usize, stat.as_mut_ptr() as usize, 0, 0, 0, 0]) == 0
            && stat[2] == 1 && stat[3] as u32 & 0xf1ff == 0x8180 // regular, 0600
            && stat[3] >> 32 == syscall(107, [0; 6]) as u64 // geteuid
            && stat[6] == size as u64;
        let addr = if ok {
            syscall(9, [0, size, 3, 1, fd as usize, 0])
        } else {
            -1
        };
        close(fd as i32);
        if addr <= 0 {
            None
        } else {
            core::ptr::NonNull::new(addr as *mut u8)
        }
    }
}

/// # Safety
/// The caller owns this mapping of exactly size bytes and no references remain.
pub(crate) unsafe fn unmap_live(view: core::ptr::NonNull<u8>, size: usize) {
    syscall(11, [view.as_ptr() as usize, size, 0, 0, 0, 0]);
}
