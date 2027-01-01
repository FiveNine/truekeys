//! The runtime as `avrt.dll` beside `cnf.exe` (the CNF host, build `cnf-ee424ca0e9`).
//!
//! CNF answers the game's FidelityFX loader itself and never maps the file truekeys usually
//! stands in for, and its process's main module is `cnf.exe`, not the game. This copy takes the
//! place of Windows' `avrt.dll` in CNF's `bin\` (every call goes on to Windows' own), waits until
//! the host has mapped the game, and starts truekeys on it at the game's entry point, before any
//! game code runs: the same job `standin.rs` does when the host loads the game's other DLLs.

use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use crate::{truekeys_start, TRUEKEYS_IMPORT_DIR};

const BASE: usize = 0x1_4000_0000;
const STAMP: u32 = 0x6AF7_83D4;
const IMAGE: u32 = 0x0B06_D000;
const BUILD_IMPORT_DIR: [u32; 2] = [0x0679_1AB4, 0x564];

const GENERIC_READ: u32 = 0x8000_0000;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE: *mut c_void = usize::MAX as *mut c_void;
const ATTR_INVALID: u32 = 0xFFFF_FFFF;

#[repr(C)]
struct MemBasic {
    base: u64,
    alloc_base: u64,
    alloc_protect: u32,
    _align1: u32,
    region: u64,
    state: u32,
    protect: u32,
    kind: u32,
    _align2: u32,
}

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, disp: u32, flags: u32, template: *mut c_void) -> *mut c_void;
    fn ReadFile(h: *mut c_void, buf: *mut u8, n: u32, got: *mut u32, ov: *mut c_void) -> i32;
    fn WriteFile(h: *mut c_void, buf: *const u8, n: u32, got: *mut u32, ov: *mut c_void) -> i32;
    fn SetFilePointerEx(h: *mut c_void, off: i64, new: *mut i64, method: u32) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn GetCommandLineW() -> *const u16;
    fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, n: u32) -> u32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn GetModuleFileNameW(h: *mut c_void, buf: *mut u16, n: u32) -> u32;
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetSystemDirectoryW(buf: *mut u16, n: u32) -> u32;
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(h: *mut c_void, name: *const u8) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, n: usize, new: u32, old: *mut u32) -> i32;
    fn VirtualQuery(addr: *const c_void, buf: *mut MemBasic, len: usize) -> usize;
    fn FlushInstructionCache(proc: *mut c_void, addr: *const c_void, n: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32);
    fn DisableThreadLibraryCalls(h: *mut c_void) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: *const u8, n: i32, dst: *mut u16, n2: i32) -> i32;
}

const fn wide<const N: usize>(s: &[u8]) -> [u16; N] {
    let mut a = [0u16; N];
    let mut i = 0;
    while i < s.len() {
        a[i] = s[i] as u16;
        i += 1;
    }
    a
}

// ---- log: truekeys-cnf.log beside this DLL ----
static LOG: AtomicUsize = AtomicUsize::new(0);


unsafe fn put(s: &str) {
    let h = LOG.load(Ordering::Relaxed) as *mut c_void;
    if h.is_null() {
        return;
    }
    let mut got = 0u32;
    WriteFile(h, s.as_ptr(), s.len() as u32, &mut got, core::ptr::null_mut());
}

unsafe fn log_path(module: *mut c_void) {
    let mut p = [0u16; 512];
    let n = GetModuleFileNameW(module, p.as_mut_ptr(), 512) as usize;
    if n == 0 || n >= 512 {
        return;
    }
    let mut cut = n;
    while cut > 0 && p[cut - 1] != b'\\' as u16 && p[cut - 1] != b'/' as u16 {
        cut -= 1;
    }
    let name: &[u8] = b"truekeys-cnf.log";
    if cut + name.len() + 1 >= 512 {
        return;
    }
    let mut i = 0;
    while i < name.len() {
        p[cut + i] = name[i] as u16;
        i += 1;
    }
    p[cut + name.len()] = 0;
    let h = CreateFileW(p.as_ptr(), 0x4000_0000, 1, core::ptr::null(), 2, FILE_ATTRIBUTE_NORMAL, core::ptr::null_mut());
    if h != INVALID_HANDLE && !h.is_null() {
        LOG.store(h as usize, Ordering::Relaxed);
    }
}

// ---- the game's exe, from CNF's command line or %LOCALAPPDATA%\cnf\game.txt ----
static mut GAME: [u16; 1024] = [0; 1024];

unsafe fn wide_tail(s: *const u16, n: usize, tail: &[u8]) -> bool {
    if n < tail.len() {
        return false;
    }
    let low = |c: u16| if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c };
    for (i, &c) in tail.iter().enumerate() {
        if low(*s.add(n - tail.len() + i)) != c as u16 {
            return false;
        }
    }
    true
}

const OFF_NAME: [u16; 17] = wide::<17>(b"CNF_NO_TRUEKEYS\0");
const APPDATA_NAME: [u16; 13] = wide::<13>(b"LOCALAPPDATA\0");
const GAME_TAIL: [u16; 14] = wide::<14>(b"\\cnf\\game.txt\0");
const AVRT_TAIL: [u16; 10] = wide::<10>(b"\\avrt.dll\0");

unsafe fn find_game() -> bool {
    let g = &raw mut GAME;
    let line = GetCommandLineW();
    let mut c = line;
    let mut arg = 0;
    while *c != 0 {
        while *c == b' ' as u16 || *c == b'\t' as u16 {
            c = c.add(1);
        }
        if *c == 0 {
            break;
        }
        let mut n = 0usize;
        let mut q = false;
        while *c != 0 && (q || (*c != b' ' as u16 && *c != b'\t' as u16)) {
            if *c == b'"' as u16 {
                q = !q;
            } else {
                if n < 1023 {
                    (*g)[n] = *c;
                    n += 1;
                }
            }
            c = c.add(1);
        }
        (*g)[n] = 0;
        if arg > 0 && wide_tail((*g).as_ptr(), n, b".exe") && GetFileAttributesW((*g).as_ptr()) != ATTR_INVALID {
            return true;
        }
        arg += 1;
    }
    // Started without one: what configure.cmd kept.
    let mut p = [0u16; 300];
    let n = GetEnvironmentVariableW(APPDATA_NAME.as_ptr(), p.as_mut_ptr(), 260) as usize;
    if n == 0 || n >= 260 {
        return false;
    }
    let mut i = 0;
    while i < 13 {
        p[n + i] = GAME_TAIL[i];
        i += 1;
    }
    p[n + 13] = 0;
    let f = CreateFileW(p.as_ptr(), GENERIC_READ, 1, core::ptr::null(), OPEN_EXISTING, 0, core::ptr::null_mut());
    if f == INVALID_HANDLE || f.is_null() {
        return false;
    }
    let mut raw = [0u8; 1024];
    let mut got = 0u32;
    ReadFile(f, raw.as_mut_ptr(), 1023, &mut got, core::ptr::null_mut());
    CloseHandle(f);
    let mut n = got as usize;
    while n > 0 && matches!(raw[n - 1], b'\r' | b'\n' | b' ') {
        n -= 1;
    }
    let mut w = MultiByteToWideChar(1, 0, raw.as_ptr(), n as i32, (*g).as_mut_ptr(), 1023);
    if w <= 0 {
        return false;
    }
    if w > 1023 {
        w = 1023;
    }
    (*g)[w as usize] = 0;
    GetFileAttributesW((*g).as_ptr()) != ATTR_INVALID
}

// ---- the game's entry point, read from the exe on disk ----
static ENTRY_RVA: AtomicUsize = AtomicUsize::new(0);
static mut STOCK: [u8; 14] = [0; 14];

unsafe fn at(f: *mut c_void, off: u64, p: *mut u8, n: u32) -> bool {
    let mut got = 0u32;
    SetFilePointerEx(f, off as i64, core::ptr::null_mut(), 0) != 0 && ReadFile(f, p, n, &mut got, core::ptr::null_mut()) != 0 && got == n
}

unsafe fn read_game() -> bool {
    let g = &raw mut GAME;
    let f = CreateFileW((*g).as_ptr(), GENERIC_READ, 3, core::ptr::null(), OPEN_EXISTING, 0, core::ptr::null_mut());
    if f == INVALID_HANDLE || f.is_null() {
        put("the game's exe cannot be opened\r\n");
        return false;
    }
    let mut h = [0u8; 0x1000];
    let mut ok = false;
    if at(f, 0, h.as_mut_ptr(), 0x1000) && u16::from_le_bytes([h[0], h[1]]) == 0x5A4D {
        let pe = u32::from_le_bytes([h[0x3C], h[0x3D], h[0x3E], h[0x3F]]) as usize;
        if pe < 0x800 {
            let stamp = u32::from_le_bytes([h[pe + 8], h[pe + 9], h[pe + 10], h[pe + 11]]);
            let image = u32::from_le_bytes([h[pe + 24 + 56], h[pe + 24 + 57], h[pe + 24 + 58], h[pe + 24 + 59]]);
            if stamp != STAMP || image != IMAGE {
                put("the game's exe is not build 1.0.2.1; truekeys stays off\r\n");
            } else {
                let entry = u32::from_le_bytes([h[pe + 24 + 16], h[pe + 24 + 17], h[pe + 24 + 18], h[pe + 24 + 19]]) as usize;
                let nsec = u16::from_le_bytes([h[pe + 6], h[pe + 7]]) as usize;
                let optsz = u16::from_le_bytes([h[pe + 20], h[pe + 21]]) as usize;
                let secs = pe + 24 + optsz;
                for i in 0..nsec {
                    let s = secs + i * 40;
                    if s + 40 > 0x1000 {
                        break;
                    }
                    let vsize = u32::from_le_bytes([h[s + 8], h[s + 9], h[s + 10], h[s + 11]]) as usize;
                    let va = u32::from_le_bytes([h[s + 12], h[s + 13], h[s + 14], h[s + 15]]) as usize;
                    let rsize = u32::from_le_bytes([h[s + 16], h[s + 17], h[s + 18], h[s + 19]]) as usize;
                    let raw = u32::from_le_bytes([h[s + 20], h[s + 21], h[s + 22], h[s + 23]]) as usize;
                    let mut size = rsize;
                    if vsize < size {
                        size = vsize;
                    }
                    if entry >= va && entry + 14 <= va + size {
                        let off = (raw + entry - va) as u64;
                        ok = at(f, off, (&raw mut STOCK) as *mut u8, 14);
                        break;
                    }
                }
                if ok {
                    ENTRY_RVA.store(entry, Ordering::Relaxed);
                } else {
                    put("the game's entry point was not found in its exe\r\n");
                }
            }
        }
    } else {
        put("the game's exe cannot be read\r\n");
    }
    CloseHandle(f);
    ok
}

// ---- waiting for the game to be mapped: hook the host's VirtualProtect ----
type ProtectFn = unsafe extern "system" fn(*mut c_void, usize, u32, *mut u32) -> i32;

static HOST_PROTECT: AtomicUsize = AtomicUsize::new(0);
static ARMED: AtomicI32 = AtomicI32::new(0);
static RAN: AtomicI32 = AtomicI32::new(0);
static ENTRY: AtomicUsize = AtomicUsize::new(0);

unsafe fn readable(p: *const c_void, n: usize, runs: &mut bool) -> bool {
    let mut i = MemBasic { base: 0, alloc_base: 0, alloc_protect: 0, _align1: 0, region: 0, state: 0, protect: 0, kind: 0, _align2: 0 };
    if VirtualQuery(p, &mut i, core::mem::size_of::<MemBasic>()) == 0 {
        return false;
    }
    if i.state != 0x1000 || (i.protect & (0x01 | 0x100)) != 0 {
        return false;
    }
    *runs = (i.protect & 0xF0) != 0;
    (p as usize) + n <= i.base as usize + i.region as usize
}

unsafe fn code(at: usize, b: &[u8]) -> bool {
    let mut old = 0u32;
    if VirtualProtect(at as *mut c_void, b.len(), 0x40, &mut old) == 0 {
        return false;
    }
    for (i, &x) in b.iter().enumerate() {
        *((at + i) as *mut u8) = x;
    }
    VirtualProtect(at as *mut c_void, b.len(), old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), at as *const c_void, b.len());
    true
}

unsafe fn streq0(p: *const u8, s: &[u8]) -> bool {
    for (i, &c) in s.iter().enumerate() {
        if *p.add(i) != c {
            return false;
        }
    }
    *p.add(s.len()) == 0
}

unsafe fn hook_host() -> bool {
    let m = GetModuleHandleW(core::ptr::null()) as usize;
    if m == 0 {
        return false;
    }
    let pe = u32::from_le_bytes([*((m + 0x3C) as *const u8), *((m + 0x3D) as *const u8), *((m + 0x3E) as *const u8), *((m + 0x3F) as *const u8)]) as usize;
    let dir = (m + pe + 24 + 112 + 8) as *const u32;
    let rva = dir.read_unaligned() as usize;
    if rva == 0 {
        return false;
    }
    let mut i = (m + rva) as *const u8;
    for _ in 0..4096 {
        let orig = (i as *const u32).read_unaligned() as usize;
        let first = (i.add(16) as *const u32).read_unaligned() as usize;
        if orig == 0 && first == 0 {
            break;
        }
        if orig != 0 {
            let mut n = (m + orig) as *const u64;
            let mut slot = (m + first) as *mut *mut c_void;
            while *n != 0 {
                let v = *n;
                if (v >> 63) == 0 {
                    let name = (m + (v as u32) as usize + 2) as *const u8;
                    if streq0(name, b"VirtualProtect") {
                        let mut old = 0u32;
                        if VirtualProtect(slot as *mut c_void, 8, 0x04, &mut old) != 0 {
                            HOST_PROTECT.store(*slot as usize, Ordering::SeqCst);
                            *slot = on_protect as *const () as *mut c_void;
                            VirtualProtect(slot as *mut c_void, 8, old, &mut old);
                            return true;
                        }
                    }
                }
                n = n.add(1);
                slot = slot.add(1);
            }
        }
        i = i.add(20);
    }
    false
}

unsafe fn try_arm() {
    if ARMED.load(Ordering::SeqCst) != 0 {
        return;
    }
    let e = BASE + ENTRY_RVA.load(Ordering::Relaxed);
    let mut runs = false;
    if !readable(e as *const c_void, 14, &mut runs) || !runs || !readable(BASE as *const c_void, 0x400, &mut runs) {
        return;
    }
    if (BASE as *const u16).read_unaligned() != 0x5A4D {
        return;
    }
    let stock = &*(&raw const STOCK);
    let cur = core::slice::from_raw_parts(e as *const u8, 14);
    if cur != stock {
        return;
    }
    if ARMED.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    let mut j = [0u8; 14];
    j[0] = 0xFF;
    j[1] = 0x25;
    let t = trap as *const () as usize as u64;
    j[6..14].copy_from_slice(&t.to_le_bytes());
    ENTRY.store(e, Ordering::SeqCst);
    put(if code(e, &j) { "the game is mapped; waiting at its entry point\r\n" } else { "the game is mapped, but its entry point cannot be written\r\n" });
}

unsafe extern "system" fn on_protect(p: *mut c_void, n: usize, prot: u32, old: *mut u32) -> i32 {
    let f: ProtectFn = core::mem::transmute(HOST_PROTECT.load(Ordering::SeqCst));
    let r = f(p, n, prot, old);
    if r != 0 && ARMED.load(Ordering::SeqCst) == 0 && (p as usize) < BASE + IMAGE as usize && (p as usize) + n > BASE {
        let err = GetLastError();
        try_arm();
        SetLastError(err);
    }
    r
}

// ---- at the game's entry point ----
unsafe extern "system" fn on_entry() {
    let e = ENTRY.load(Ordering::SeqCst);
    let stock = &*(&raw const STOCK);
    code(e, stock);
    if RAN.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    put("the game's entry point was reached\r\n");
    core::ptr::write_volatile(&raw mut TRUEKEYS_IMPORT_DIR, BUILD_IMPORT_DIR);
    truekeys_start(BASE);
}

#[unsafe(naked)]
unsafe extern "C" fn trap() {
    core::arch::naked_asm!(
        "push rbp",
        "mov rbp, rsp",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "push rax",
        "push r10",
        "push r11",
        "push rbx",
        "sub rsp, 0x80",
        "and rsp, -16",
        "call {f}",
        "lea rsp, [rbp - 0x40]",
        "pop rbx",
        "pop r11",
        "pop r10",
        "pop rax",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "pop rbp",
        "lea r11, [rip + {ea}]",
        "mov r11, qword ptr [r11]",
        "jmp r11",
        f = sym on_entry,
        ea = sym ENTRY,
    );
}

/// The DLL's entry point (build.rs: `/ENTRY`), loaded as `avrt.dll` beside `cnf.exe`.
#[no_mangle]
pub extern "system" fn truekeys_dll_main(module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    dll_main(module, reason);
    1
}

/// Called from `truekeys_dll_main` on process attach.
pub fn dll_main(module: *mut c_void, reason: u32) {
    if reason != 1 {
        return;
    }
    unsafe {
        DisableThreadLibraryCalls(module);
        let mut tmp = [0u16; 4];
        if GetEnvironmentVariableW(OFF_NAME.as_ptr(), tmp.as_mut_ptr(), 4) != 0 {
            return;
        }
        log_path(module);
        put("truekeys starter for CNF, 1\r\n");
        if !find_game() {
            put("the game's exe is not in the command line or game.txt\r\n");
            return;
        }
        if !read_game() {
            return;
        }
        if hook_host() {
            put("waiting for the host to map the game\r\n");
        } else {
            put("the host's VirtualProtect was not found\r\n");
        }
    }
}

// ---- Windows' own avrt.dll, called on to ----
static REAL_AVRT: AtomicUsize = AtomicUsize::new(0);

type Any6 = unsafe extern "system" fn(usize, usize, usize, usize, usize, usize) -> usize;

unsafe fn resolve(name: &str) -> usize {
    let mut h = REAL_AVRT.load(Ordering::Acquire);
    if h == 0 {
        let mut sys = [0u16; 260];
        let n = GetSystemDirectoryW(sys.as_mut_ptr(), 260) as usize;
        if n == 0 || n + 10 >= 260 {
            return 0;
        }
        let mut i = 0;
        while i < 9 {
            sys[n + i] = AVRT_TAIL[i];
            i += 1;
        }
        sys[n + 9] = 0;
        h = LoadLibraryW(sys.as_ptr()) as usize;
        REAL_AVRT.store(h, Ordering::Release);
        if h == 0 {
            return 0;
        }
    }
    let mut nb = [0u8; 64];
    let b = name.as_bytes();
    if b.len() + 1 > nb.len() {
        return 0;
    }
    nb[..b.len()].copy_from_slice(b);
    GetProcAddress(h as *mut c_void, nb.as_ptr()) as usize
}

macro_rules! pass {
    ($export:ident, $wrap:ident, $slot:ident) => {
        static $slot: AtomicUsize = AtomicUsize::new(0);
        #[unsafe(export_name = stringify!($export))]
        pub unsafe extern "system" fn $wrap(a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> usize {
            let mut p = $slot.load(Ordering::Acquire);
            if p == 0 {
                p = resolve(stringify!($export));
                $slot.store(p, Ordering::Release);
            }
            if p == 0 {
                SetLastError(127);
                return 0;
            }
            let to: Any6 = core::mem::transmute(p);
            to(a, b, c, d, e, f)
        }
    };
}

pass!(AvCreateTaskIndex, av_create_task_index, P_CREATE_TASK_INDEX);
pass!(AvQuerySystemResponsiveness, av_query_system_responsiveness, P_QUERY_SYSTEM_RESPONSIVENESS);
pass!(AvQueryTaskIndexValue, av_query_task_index_value, P_QUERY_TASK_INDEX_VALUE);
pass!(AvRevertMmThreadCharacteristics, av_revert_mm_thread_characteristics, P_REVERT_MM_THREAD_CHARACTERISTICS);
pass!(AvRtCreateThreadOrderingGroup, av_rt_create_thread_ordering_group, P_RT_CREATE_THREAD_ORDERING_GROUP);
pass!(AvRtCreateThreadOrderingGroupExA, av_rt_create_thread_ordering_group_ex_a, P_RT_CREATE_THREAD_ORDERING_GROUP_EX_A);
pass!(AvRtCreateThreadOrderingGroupExW, av_rt_create_thread_ordering_group_ex_w, P_RT_CREATE_THREAD_ORDERING_GROUP_EX_W);
pass!(AvRtDeleteThreadOrderingGroup, av_rt_delete_thread_ordering_group, P_RT_DELETE_THREAD_ORDERING_GROUP);
pass!(AvRtJoinThreadOrderingGroup, av_rt_join_thread_ordering_group, P_RT_JOIN_THREAD_ORDERING_GROUP);
pass!(AvRtLeaveThreadOrderingGroup, av_rt_leave_thread_ordering_group, P_RT_LEAVE_THREAD_ORDERING_GROUP);
pass!(AvRtWaitOnThreadOrderingGroup, av_rt_wait_on_thread_ordering_group, P_RT_WAIT_ON_THREAD_ORDERING_GROUP);
pass!(AvSetMmMaxThreadCharacteristicsA, av_set_mm_max_thread_characteristics_a, P_SET_MM_MAX_THREAD_CHARACTERISTICS_A);
pass!(AvSetMmMaxThreadCharacteristicsW, av_set_mm_max_thread_characteristics_w, P_SET_MM_MAX_THREAD_CHARACTERISTICS_W);
pass!(AvSetMmThreadCharacteristicsA, av_set_mm_thread_characteristics_a, P_SET_MM_THREAD_CHARACTERISTICS_A);
pass!(AvSetMmThreadCharacteristicsW, av_set_mm_thread_characteristics_w, P_SET_MM_THREAD_CHARACTERISTICS_W);
pass!(AvSetMmThreadPriority, av_set_mm_thread_priority, P_SET_MM_THREAD_PRIORITY);
pass!(AvSetMultimediaMode, av_set_multimedia_mode, P_SET_MULTIMEDIA_MODE);
pass!(AvTaskIndexYield, av_task_index_yield, P_TASK_INDEX_YIELD);
pass!(AvTaskIndexYieldCancel, av_task_index_yield_cancel, P_TASK_INDEX_YIELD_CANCEL);
pass!(AvThreadOpenTaskIndex, av_thread_open_task_index, P_THREAD_OPEN_TASK_INDEX);
