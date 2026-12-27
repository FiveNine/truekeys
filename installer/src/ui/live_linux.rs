//! Ephemeral, owner-only Linux mapping. Only a session identifier goes in the
//! existing status file, so a Wine drive letter or a virtual game path is fine.
use super::wire::{Frame, LINUX_PREFIX, SIZE};
use std::{
    fs::{self, File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    ptr::NonNull,
    time::Instant,
};

extern "C" {
    fn geteuid() -> u32;
    fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
    fn munmap(addr: *mut u8, len: usize) -> i32;
}
pub fn now() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

pub(super) fn path(id: u64) -> PathBuf {
    PathBuf::from(format!("/dev/shm/{LINUX_PREFIX}{id:016x}"))
}

// Only one editor writes requests. A process exit releases the lock even
// if Drop never runs. Check the descriptor after locking, not just the path.
fn lock_page(path: &Path, fresh: bool) -> Option<File> {
    const O_NOFOLLOW: i32 = 0x20000;
    const O_NONBLOCK: i32 = 0x800;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .create_new(fresh)
        .mode(0o600)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    let meta = file.metadata().ok()?;
    // SAFETY: geteuid has no arguments or preconditions.
    let uid = unsafe { geteuid() };
    (meta.is_file() && meta.uid() == uid && meta.mode() & 0o7777 == 0o600 && meta.nlink() == 1)
        .then_some(file)
}

// Never remove a replacement at the same path.
fn unlink_owned(file: &File, path: &Path) -> Option<()> {
    let ours = file.metadata().ok()?;
    let current = fs::symlink_metadata(path).ok()?;
    if ours.nlink() != 1 || (ours.dev(), ours.ino()) != (current.dev(), current.ino()) {
        return None;
    }
    fs::remove_file(path).ok()
}

pub struct Channel {
    pub id: u64,
    view: NonNull<Frame>,
    owner: Option<File>,
}
// SAFETY: the mapping is process-wide, all fields are atomic and the owner releases it once.
unsafe impl Send for Channel {}
impl Channel {
    pub fn open(id: u64) -> Option<Self> {
        let path = path(id);
        let mut file = lock_page(&path, false)?;
        let len = file.metadata().ok()?.len();
        if len != 0 {
            if len != SIZE as u64 {
                return None;
            }
            // A crash just before mark leaves an all-zero page. Reject any
            // other unrecognised contents, even in a file owned by this user.
            let mut bytes = [0; SIZE];
            file.read_exact_at(&mut bytes, 0).ok()?;
            if bytes != [0; SIZE] && !Self::map(id, &file)?.frame().marked(id) {
                return None;
            }
            // The game can still hold the old mapping. Do not truncate it or
            // expose stale highlights to the next editor.
            unlink_owned(&file, &path)?;
            file = lock_page(&path, true)?;
        }
        // Allocate storage before mapping. A sparse page can raise SIGBUS
        // on first write when /dev/shm is full. A normal write reports ENOSPC.
        if file.write_all_at(&[0; SIZE], 0).is_err() {
            let _ = unlink_owned(&file, &path);
            return None;
        }
        let mut page = Self::map(id, &file)?;
        page.owner = Some(file);
        page.frame().mark(id);
        Some(page)
    }
    fn map(id: u64, file: &File) -> Option<Self> {
        // SAFETY: a private fixed-size tmpfs file held under an exclusive editor lock.
        let ptr = unsafe { mmap(std::ptr::null_mut(), SIZE, 3, 1, file.as_raw_fd(), 0) };
        if ptr as isize == -1 {
            return None;
        }
        Some(Self {
            id,
            view: NonNull::new(ptr.cast())?,
            owner: None,
        })
    }
    pub fn frame(&self) -> &Frame {
        // SAFETY: page aligned, zero initialized, and live for the duration of the borrow.
        unsafe { self.view.as_ref() }
    }
    #[cfg(test)]
    pub fn address(&self) -> NonNull<u8> {
        self.view.cast()
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        if let Some(file) = &self.owner {
            self.frame().request(0, false);
            let _ = unlink_owned(file, &path(self.id));
        }
        // SAFETY: original address and length of our mapping.
        #[cfg(test)]
        if self.owner.is_none() {
            unsafe {
                linux_page::unmap_live(self.view.cast(), SIZE);
            }
            return;
        }
        unsafe {
            munmap(self.view.as_ptr().cast(), SIZE);
        }
    }
}

#[cfg(test)]
pub fn test_publisher(id: u64) -> (Option<Channel>, u64) {
    (None, id)
}
#[cfg(test)]
pub fn test_linux(id: u64) -> Option<Channel> {
    let path = std::ffi::CString::new(path(id).as_os_str().as_encoded_bytes()).ok()?;
    let view = linux_page::live_page(&path, SIZE)?.cast();
    Some(Channel {
        id,
        view,
        owner: None,
    })
}

#[cfg(test)]
#[path = "../../../crates/host/src/native/live_page.rs"]
mod linux_page;
#[cfg(test)]
const SYS_OPEN: usize = 2;
#[cfg(test)]
unsafe fn syscall(n: usize, a: [usize; 6]) -> isize {
    extern "C" {
        #[link_name = "syscall"]
        fn call(n: usize, ...) -> isize;
    }
    call(n, a[0], a[1], a[2], a[3], a[4], a[5])
}
#[cfg(test)]
fn close(fd: i32) {
    unsafe {
        syscall(3, [fd as usize, 0, 0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn session(test: &str) -> u64 {
        super::super::wire::folder_id(format!("{test}-{}", std::process::id()).encode_utf16())
    }

    #[test]
    fn reconnect_after_editor_exit() {
        const CHILD: &str = "TRUEKEYS_TEST_EXIT_SESSION";
        if let Ok(id) = std::env::var(CHILD) {
            let editor = Channel::open(id.parse().unwrap()).unwrap();
            editor.frame().request(80, true);
            // Exit without running destructors, as if the editor crashed.
            std::process::exit(0);
        }
        let id = session("crash");
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ui::live::platform::tests::reconnect_after_editor_exit"
            ])
            .env(CHILD, id.to_string())
            .status()
            .unwrap()
            .success());
        let previous = test_linux(id).unwrap();
        assert_ne!(previous.frame().requested(), 0);
        let editor = Channel::open(id).unwrap();
        assert!(Channel::open(id).is_none());
        assert_eq!(editor.frame().requested(), 0);
        editor.frame().request(100, true);
        assert_ne!(previous.frame().requested(), editor.frame().requested());
        assert_eq!(
            test_linux(id).unwrap().frame().requested(),
            editor.frame().requested()
        );
        drop(editor);
        assert!(!path(id).exists());
    }

    #[test]
    fn recover_only_private_empty_or_tagged_pages() {
        let id = session("private");
        let file = path(id);
        let other = path(session("other"));
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true).mode(0o600);
        for len in [0, SIZE as u64] {
            opts.open(&file).unwrap().set_len(len).unwrap();
            let editor = Channel::open(id).unwrap();
            assert!(editor.frame().marked(id));
        }
        opts.open(&other).unwrap().set_len(SIZE as u64).unwrap();
        symlink(&other, &file).unwrap();
        assert!(Channel::open(id).is_none());
        fs::remove_file(&file).unwrap();
        fs::hard_link(&other, &file).unwrap();
        assert!(Channel::open(id).is_none());
        fs::remove_file(&other).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Channel::open(id).is_none());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        for invalid in [&b"short"[..], &[1; SIZE][..]] {
            fs::write(&file, invalid).unwrap();
            assert!(Channel::open(id).is_none());
            assert_eq!(fs::read(&file).unwrap(), invalid);
        }
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn drop_leaves_replacement_intact() {
        let id = session("replacement");
        let editor = Channel::open(id).unwrap();
        fs::remove_file(path(id)).unwrap();
        let replacement = Channel::open(id).unwrap();
        drop(editor);
        assert!(test_linux(id).unwrap().frame().marked(id));
        drop(replacement);
        assert!(!path(id).exists());
    }
}
