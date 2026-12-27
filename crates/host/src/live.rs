//! Writable shared pages for the bindings display. No static Windows imports:
//! the older patcher and native PengVIn both load this same PE code.
use crate::{native, win::Lazy};
use core::ptr::NonNull;

static CREATE: Lazy = Lazy::new("kernel32.dll", "CreateFileMappingA");
static MAP: Lazy = Lazy::new("kernel32.dll", "MapViewOfFile");
static UNMAP: Lazy = Lazy::new("kernel32.dll", "UnmapViewOfFile");
static CLOSE: Lazy = Lazy::new("kernel32.dll", "CloseHandle");
static OPEN: Lazy = Lazy::new("kernel32.dll", "CreateFileW");
static LENGTH: Lazy = Lazy::new("kernel32.dll", "GetFileSizeEx");
static WINE: Lazy = Lazy::new("ntdll.dll", "wine_get_version");

pub fn linux_host() -> bool {
    native::on() || WINE.get() != 0
}

/// A separate, runtime-owned object. The editor keeps its display mapping open
/// even after the game dies, so that mapping cannot double as a lifetime check.
pub enum Lifetime {
    Windows { _page: Page, id: u64 },
    Linux { pid: u32, start: u64 },
}

impl Lifetime {
    pub fn new(id: u64) -> Option<Self> {
        if native::on() {
            let (pid, start) = native::os::process_stamp()?;
            return Some(Self::Linux { pid, start });
        }
        let name =
            alloc::ffi::CString::new(alloc::format!("Local\\TrueKeys.Session.{id:016x}")).ok()?;
        Some(Self::Windows {
            _page: Page::named(&name, 1)?,
            id,
        })
    }
}

impl core::fmt::Display for Lifetime {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Windows { id, .. } => write!(f, "session-win {id:016x}"),
            Self::Linux { pid, start } => write!(f, "session-linux {pid} {start}"),
        }
    }
}

pub struct Page {
    view: NonNull<u8>,
    size: usize,
    handle: Option<usize>,
}

impl Page {
    pub fn address(&self) -> NonNull<u8> {
        self.view
    }

    pub fn named(name: &core::ffi::CStr, size: usize) -> Option<Self> {
        if native::on() {
            return None;
        }
        Self::map(usize::MAX, name.as_ptr().cast(), size)
    }

    /// The Linux editor makes a private, fixed-size tmpfs file. On Wine open it
    /// through the usual Z: drive, independently of the game's virtual paths.
    pub fn linux(prefix: &str, id: u64, size: usize) -> Option<Self> {
        if native::on() {
            let name = alloc::format!("/dev/shm/{prefix}{id:016x}\0");
            let view = native::os::live_page(
                core::ffi::CStr::from_bytes_with_nul(name.as_bytes()).ok()?,
                size,
            )?;
            return Some(Self {
                view,
                size,
                handle: None,
            });
        }
        if WINE.get() == 0 || OPEN.get() == 0 || LENGTH.get() == 0 || CLOSE.get() == 0 {
            return None;
        }
        let path =
            crate::sys::WidePath::join(&[], &alloc::format!("Z:\\dev\\shm\\{prefix}{id:016x}"));
        // SAFETY: documented Windows signatures. Open existing only, never extend a file.
        unsafe {
            let open = core::mem::transmute::<
                usize,
                extern "system" fn(*const u16, u32, u32, usize, u32, u32, usize) -> usize,
            >(OPEN.get());
            let file = open(path.as_ptr(), 0xc0000000, 7, 0, 3, 0x00200000, 0);
            if file == 0 || file == usize::MAX {
                return None;
            }
            let mut len = 0i64;
            let valid = core::mem::transmute::<usize, extern "system" fn(usize, *mut i64) -> i32>(
                LENGTH.get(),
            )(file, &mut len)
                != 0
                && len == size as i64;
            let page = if valid {
                Self::map(file, core::ptr::null(), size)
            } else {
                None
            };
            close(file);
            page
        }
    }

    fn map(file: usize, name: *const u8, size: usize) -> Option<Self> {
        if [CREATE.get(), MAP.get(), UNMAP.get(), CLOSE.get()].contains(&0) {
            return None;
        }
        // SAFETY: documented signatures, PAGE_READWRITE and FILE_MAP_WRITE.
        // A file-backed mapping uses the actual length rather than resizing.
        unsafe {
            let create = core::mem::transmute::<
                usize,
                extern "system" fn(usize, usize, u32, u32, u32, *const u8) -> usize,
            >(CREATE.get());
            let handle = create(
                file,
                0,
                4,
                0,
                if file == usize::MAX {
                    u32::try_from(size).ok()?
                } else {
                    0
                },
                name,
            );
            if handle == 0 {
                return None;
            }
            let map = core::mem::transmute::<
                usize,
                extern "system" fn(usize, u32, u32, u32, usize) -> *mut u8,
            >(MAP.get());
            match NonNull::new(map(handle, 2, 0, 0, size)) {
                Some(view) => Some(Self {
                    view,
                    size,
                    handle: Some(handle),
                }),
                None => {
                    close(handle);
                    None
                }
            }
        }
    }
}
unsafe fn close(h: usize) {
    core::mem::transmute::<usize, extern "system" fn(usize) -> i32>(CLOSE.get())(h);
}
impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: this page owns exactly one view and, on Windows, a mapping handle.
        unsafe {
            if let Some(h) = self.handle {
                core::mem::transmute::<usize, extern "system" fn(*mut u8) -> i32>(UNMAP.get())(
                    self.view.as_ptr(),
                );
                close(h);
            } else {
                native::os::unmap_live(self.view, self.size);
            }
        }
    }
}

#[cfg(all(test, windows))]
#[test]
fn named_pages_share_only_the_requested_mapping() {
    use core::sync::atomic::{AtomicU64, Ordering};
    let label = alloc::ffi::CString::new(alloc::format!(
        "Local\\TrueKeys.test.{}",
        crate::sys::now_us()
    ))
    .unwrap();
    let one = Page::named(&label, 64).expect("create");
    let two = Page::named(&label, 64).expect("reopen");
    // SAFETY: both mappings own at least 64 aligned bytes.
    unsafe {
        one.address()
            .cast::<AtomicU64>()
            .as_ref()
            .store(42, Ordering::Release);
        assert_eq!(
            two.address()
                .cast::<AtomicU64>()
                .as_ref()
                .load(Ordering::Acquire),
            42
        );
    }
    drop(one);
    drop(two);
    let next = Page::named(&label, 64).unwrap();
    assert_eq!(
        unsafe { next.address().cast::<AtomicU64>().as_ref() }.load(Ordering::Acquire),
        0
    );
}

#[cfg(all(test, windows))]
#[test]
fn runtime_marker_dies_with_its_owner() {
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        fn OpenFileMappingA(access: u32, inherit: i32, name: *const u8) -> usize;
        fn CloseHandle(handle: usize) -> i32;
    }
    let id = crate::sys::now_us();
    let name = alloc::format!("Local\\TrueKeys.Session.{id:016x}\0");
    let exists = || unsafe {
        let h = OpenFileMappingA(4, 0, name.as_ptr());
        if h == 0 {
            return false;
        }
        CloseHandle(h);
        true
    };
    let owner = Lifetime::new(id).unwrap();
    assert_eq!(
        alloc::format!("{owner}"),
        alloc::format!("session-win {id:016x}")
    );
    assert!(exists());
    drop(owner);
    assert!(!exists());
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[test]
fn native_host_reports_its_actual_start_tick() {
    extern crate std;
    let (pid, tick) = native::os::process_stamp().unwrap();
    assert_eq!(pid, std::process::id());
    assert_ne!(tick, 0);
}
