//! The mouse and the window's focus on a native host, from the display server: there are no window
//! messages to read them from.
//!
//! **Wayland.** Only the client that owns the window gets its input, so the plug-in listens on the
//! connection the host already has: a `wl_pointer`, a `zwp_relative_pointer_v1` and a
//! `wl_keyboard` (for the focus) of its own, on an event queue of its own. Compositors send input to
//! each of a client's objects, so the host's are not disturbed; the host's thread reads the
//! socket and libwayland sorts the events into the queues. The connection is found in the host
//! program's own data: a pointer to a `wl_display`, which starts with the address of libwayland's
//! exported `wl_display_interface` and points at itself.
//!
//! **X11** (gamescope, or no Wayland). A connection of our own with XInput 2 raw events, counted
//! while the window with the focus is this process's.
//!
//! [`poll`] runs on one thread at a time (the controls' per-frame step).

use alloc::boxed::Box;
use core::ffi::{c_void, CStr};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

use super::os::{self, Library, WRITE};

static FOCUS: AtomicBool = AtomicBool::new(false);
/// Whether gameplay wants the pointer locked and hidden (false in menus/map/pause).
static WANT_LOCK: AtomicBool = AtomicBool::new(true);
/// Manual cursor release toggled by F2 (for navigating mod overlays while unpaused).
static MANUAL_RELEASE: AtomicBool = AtomicBool::new(false);
/// Held buttons: bit 0 left, 1 right, 2 middle, 3 back, 4 forward.
static BUTTONS: AtomicU32 = AtomicU32::new(0);
/// Held keyboard keys, by Windows virtual-key code (256 bits).
static KEYS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Last surface-local cursor position in 1/256 logical pixels (from wl_pointer::enter/motion).
static CURSOR_POS: [AtomicI32; 2] = [const { AtomicI32::new(0) }; 2];
/// Logical size of the active Wayland output in pixels (from wl_output::mode/scale).
static SURFACE_SIZE: [AtomicI32; 2] = [const { AtomicI32::new(0) }; 2];
static HAS_CURSOR_POS: AtomicBool = AtomicBool::new(false);
static CURSOR_VISIBLE: AtomicBool = AtomicBool::new(false);
/// Wheel units (120 a notch, + away from the user), as WM_MOUSEWHEEL counts them.
static WHEEL: AtomicI32 = AtomicI32::new(0);
/// Movement not taken yet, in 1/256 count.
static MOVED: [AtomicI64; 2] = [const { AtomicI64::new(0) }; 2];
static EVENTS: AtomicU32 = AtomicU32::new(0);

/// Whether gameplay wants the pointer locked and hidden (`true` in play, `false` in pause/menus/map).
pub fn set_cursor_mode(lock: bool) {
    WANT_LOCK.store(lock, Relaxed);
}

/// The Wayland cursor position inside the window as normalized (0..1, 0..1) and whether it is
/// currently visible; None when hidden, unfocused, or the output size isn't known yet.
pub fn cursor_in_client() -> Option<(f32, f32, bool)> {
    if !FOCUS.load(Relaxed) || !HAS_CURSOR_POS.load(Relaxed) || !CURSOR_VISIBLE.load(Relaxed) {
        return None;
    }
    let (w, h) = (SURFACE_SIZE[0].load(Relaxed), SURFACE_SIZE[1].load(Relaxed));
    if w <= 0 || h <= 0 {
        return None;
    }
    let x = (CURSOR_POS[0].load(Relaxed) as f32 / 256.0 / w as f32).clamp(0.0, 1.0);
    let y = (CURSOR_POS[1].load(Relaxed) as f32 / 256.0 / h as f32).clamp(0.0, 1.0);
    Some((x, y, true))
}

/// Whether the game's window has the keyboard focus.
pub fn focused() -> bool {
    FOCUS.load(Relaxed)
}

/// Whether the mouse button with Windows' key code `vk` is held; None for any other key.
pub fn button_down(vk: i32) -> Option<bool> {
    let bit = match vk {
        1 => 0,
        2 => 1,
        4 => 2,
        5 => 3,
        6 => 4,
        _ => return None,
    };
    Some(FOCUS.load(Relaxed) && BUTTONS.load(Relaxed) >> bit & 1 != 0)
}

/// Wheel units since the last call.
pub fn take_wheel() -> i32 {
    WHEEL.swap(0, Relaxed)
}

/// Whole mouse counts since the last call (the fraction stays for the next).
pub fn take_motion() -> (i32, i32) {
    let [x, y] = [0, 1].map(|i: usize| {
        let whole = MOVED[i].load(Relaxed) / 256;
        MOVED[i].fetch_sub(whole * 256, Relaxed);
        whole as i32
    });
    (x, y)
}

/// How many mouse events have come (for the log).
pub fn events() -> u32 {
    EVENTS.load(Relaxed)
}

fn moved(dx: i64, dy: i64) {
    EVENTS.fetch_add(1, Relaxed);
    if FOCUS.load(Relaxed) && !MANUAL_RELEASE.load(Relaxed) {
        MOVED[0].fetch_add(dx, Relaxed);
        MOVED[1].fetch_add(dy, Relaxed);
    }
}

fn button(bit: u32, down: bool) {
    EVENTS.fetch_add(1, Relaxed);
    if down {
        BUTTONS.fetch_or(1 << bit, Relaxed);
        if FOCUS.load(Relaxed) {
            // Windows' key code for the bit (button_down's table, the other way round).
            crate::os::note_press([1, 2, 4, 5, 6].get(bit as usize).copied().unwrap_or(0));
        }
    } else {
        BUTTONS.fetch_and(!(1 << bit), Relaxed);
    }
}

fn wheel(units: i32) {
    EVENTS.fetch_add(1, Relaxed);
    if FOCUS.load(Relaxed) {
        WHEEL.fetch_add(units, Relaxed);
    }
}

/// Whether keyboard key `vk` is held (from the display server).
pub fn key_down(vk: u8) -> bool {
    FOCUS.load(Relaxed) && (KEYS[usize::from(vk >> 6)].load(Relaxed) >> (vk & 63)) & 1 != 0
}

fn set_key(vk: u8, down: bool) {
    let word = usize::from(vk >> 6);
    let bit = 1u64 << (vk & 63);
    if down {
        KEYS[word].fetch_or(bit, Relaxed);
    } else {
        KEYS[word].fetch_and(!bit, Relaxed);
    }
}

fn clear_keys() {
    for w in &KEYS {
        w.store(0, Relaxed);
    }
}

/// Linux evdev keycode (as `wl_keyboard::key` delivers) to Windows virtual-key code.
fn evdev_to_vk(evdev: u32) -> Option<u8> {
    Some(match evdev {
        1 => 0x1B,                               // Esc
        2..=10 => b'1' + (evdev as u8 - 2),      // 1-9
        11 => b'0',
        12 => 0xBD,                              // -
        13 => 0xBB,                              // =
        14 => 0x08,                              // Backspace
        15 => 0x09,                              // Tab
        16 => b'Q',
        17 => b'W',
        18 => b'E',
        19 => b'R',
        20 => b'T',
        21 => b'Y',
        22 => b'U',
        23 => b'I',
        24 => b'O',
        25 => b'P',
        26 => 0xDB,                              // [
        27 => 0xDD,                              // ]
        28 => 0x0D,                              // Enter
        29 => 0xA2,                              // LCtrl
        30 => b'A',
        31 => b'S',
        32 => b'D',
        33 => b'F',
        34 => b'G',
        35 => b'H',
        36 => b'J',
        37 => b'K',
        38 => b'L',
        39 => 0xBA,                              // ;
        40 => 0xDE,                              // '
        41 => 0xC0,                              // `
        42 => 0xA0,                              // LShift
        43 => 0xDC,                              // \
        44 => b'Z',
        45 => b'X',
        46 => b'C',
        47 => b'V',
        48 => b'B',
        49 => b'N',
        50 => b'M',
        51 => 0xBC,                              // ,
        52 => 0xBE,                              // .
        53 => 0xBF,                              // /
        54 => 0xA1,                              // RShift
        55 => 0x6A,                              // Num *
        56 => 0xA4,                              // LAlt
        57 => 0x20,                              // Space
        58 => 0x14,                              // CapsLock
        59..=68 => 0x70 + (evdev as u8 - 59),    // F1-F10
        69 => 0x90,                              // NumLock
        70 => 0x91,                              // ScrollLock
        71 => 0x67,                              // Num 7
        72 => 0x68,                              // Num 8
        73 => 0x69,                              // Num 9
        74 => 0x6D,                              // Num -
        75 => 0x64,                              // Num 4
        76 => 0x65,                              // Num 5
        77 => 0x66,                              // Num 6
        78 => 0x6B,                              // Num +
        79 => 0x61,                              // Num 1
        80 => 0x62,                              // Num 2
        81 => 0x63,                              // Num 3
        82 => 0x60,                              // Num 0
        83 => 0x6E,                              // Num .
        86 => 0xE2,                              // ISO <>
        87 => 0x7A,                              // F11
        88 => 0x7B,                              // F12
        96 => 0x0D,                              // Num Enter
        97 => 0xA3,                              // RCtrl
        98 => 0x6F,                              // Num /
        99 => 0x2C,                              // PrintScreen
        100 => 0xA5,                             // RAlt
        102 => 0x24,                             // Home
        103 => 0x26,                             // Up
        104 => 0x21,                             // PageUp
        105 => 0x25,                             // Left
        106 => 0x27,                             // Right
        107 => 0x23,                             // End
        108 => 0x28,                             // Down
        109 => 0x22,                             // PageDown
        110 => 0x2D,                             // Insert
        111 => 0x2E,                             // Delete
        119 => 0x13,                             // Pause
        125 => 0x5B,                             // LWin
        126 => 0x5C,                             // RWin
        127 => 0x5D,                             // Menu
        _ => return None,
    })
}

fn set_focus(on: bool) {
    if FOCUS.swap(on, Relaxed) && !on {
        BUTTONS.store(0, Relaxed);
        clear_keys();
    }
}

enum Source {
    Wayland(Box<Wayland>),
    X11(X11),
}

static SOURCE: crate::lock::Lock<Option<Source>> = crate::lock::Lock::new(None);

/// Starts listening (the game's window is up). What it listens to, or why it can't, for the log.
pub fn start() -> Result<&'static str, &'static str> {
    let mut source = SOURCE.lock();
    if source.is_some() {
        return Ok("already listening");
    }
    // SAFETY: the libraries' documented functions, on a display found in this process.
    unsafe {
        let why = match Wayland::start() {
            Ok(w) => {
                *source = Some(Source::Wayland(w));
                return Ok("Wayland, on the host's connection");
            }
            Err(why) => why,
        };
        match X11::start() {
            Ok(x) => {
                *source = Some(Source::X11(x));
                Ok("X11 raw events")
            }
            Err(x11) => Err(if why == NO_WAYLAND { x11 } else { why }),
        }
    }
}

/// Takes in what has happened since the last call. Never waits.
pub fn poll() {
    let mut source = SOURCE.lock();
    let alive = match source.as_mut() {
        // SAFETY: as in start.
        Some(Source::Wayland(w)) => unsafe { Wayland::poll(&mut **w) },
        // SAFETY: as in start.
        Some(Source::X11(x)) => unsafe { x.poll() },
        None => return,
    };
    if !alive {
        // The connection broke: the game ends with it. Nothing more to read.
        set_focus(false);
        *source = None;
    }
}

const NO_WAYLAND: &str = "the host isn't on Wayland";

// --- Wayland ---------------------------------------------------------------------------------

/// libwayland's `struct wl_interface` and `struct wl_message`.
#[repr(C)]
struct Interface {
    name: *const i8,
    version: i32,
    method_count: i32,
    methods: *const Message,
    event_count: i32,
    events: *const Message,
}

#[repr(C)]
struct Message {
    name: *const i8,
    signature: *const i8,
    types: *const *const Interface,
}

/// `union wl_argument`: 8 bytes, the value in the low ones.
type Arg = u64;
type Proxy = *mut c_void;

const fn fixed(a: Arg) -> i64 {
    a as u32 as i32 as i64
}

type Dispatcher = unsafe extern "sysv64" fn(*const c_void, Proxy, u32, *const c_void, *const Arg) -> i32;

/// The functions used, from libwayland-client.
struct Api {
    create_wrapper: unsafe extern "sysv64" fn(Proxy) -> Proxy,
    destroy_wrapper: unsafe extern "sysv64" fn(Proxy),
    create_queue: unsafe extern "sysv64" fn(Proxy) -> *mut c_void,
    set_queue: unsafe extern "sysv64" fn(Proxy, *mut c_void),
    marshal: unsafe extern "sysv64" fn(Proxy, u32, *const Interface, u32, u32, *mut Arg) -> Proxy,
    add_dispatcher: unsafe extern "sysv64" fn(Proxy, Dispatcher, *const c_void, *mut c_void) -> i32,
    version: unsafe extern "sysv64" fn(Proxy) -> u32,
    dispatch_pending: unsafe extern "sysv64" fn(Proxy, *mut c_void) -> i32,
    flush: unsafe extern "sysv64" fn(Proxy) -> i32,
    registry: *const Interface,
    seat: *const Interface,
    pointer: *const Interface,
    keyboard: *const Interface,
    surface: *const Interface,
    region: *const Interface,
    output: *const Interface,
}

impl Api {
    /// Sends `request` (a destructor) and forgets the object.
    unsafe fn destroy(&self, proxy: Proxy, request: u32) {
        const MARSHAL_FLAG_DESTROY: u32 = 1;
        if !proxy.is_null() {
            (self.marshal)(proxy, request, core::ptr::null(), (self.version)(proxy), MARSHAL_FLAG_DESTROY, [0].as_mut_ptr());
        }
    }
}

struct Wayland {
    api: Api,
    display: Proxy,
    queue: *mut c_void,
    relative_manager_interface: *const Interface,
    relative_interface: *const Interface,
    constraints_interface: *const Interface,
    locked_interface: *const Interface,
    cursor_shape_manager_interface: *const Interface,
    cursor_shape_device_interface: *const Interface,
    seat: Proxy,
    manager: Proxy,
    constraints: Proxy,
    cursor_shape_manager: Proxy,
    pointer: Proxy,
    keyboard: Proxy,
    relative: Proxy,
    cursor_shape_device: Proxy,
    surface: Proxy,
    locked_pointer: Proxy,
    locked_surface: Proxy,
    enter_serial: u32,
    host_unlocked: bool,
    cursor_hidden: Option<bool>,
    outputs: [(Proxy, i32, i32, i32); 8],
    output_count: usize,
    mouse: Mouse,
}

/// What the pointer's events add up to.
#[derive(Default)]
struct Mouse {
    /// The pointer is over the window.
    over: bool,
    /// A keyboard tells the focus (without one, the pointer's place does).
    keyboard: bool,
    /// This frame's wheel: (exact units came, units, pixels in 1/256).
    frame: (bool, i32, i64),
    /// Pixels not yet a unit (touchpads).
    pixels: i64,
}

// SAFETY: used behind SOURCE's lock; libwayland is thread-safe, with a queue of our own.
unsafe impl Send for Source {}

/// Which object an event is for (the dispatcher's `implementation` pointer).
const REGISTRY: usize = 1;
const SEAT: usize = 2;
const POINTER: usize = 3;
const KEYBOARD: usize = 4;
const RELATIVE: usize = 5;
const OUTPUT: usize = 6;

/// `zwp_relative_pointer_manager_v1` and `zwp_relative_pointer_v1` (the protocol's XML): not in
/// libwayland itself. Never freed, like a library's own.
unsafe fn relative_interfaces(pointer: *const Interface) -> (*const Interface, *const Interface) {
    let none: &'static [*const Interface; 6] = Box::leak(Box::new([core::ptr::null(); 6]));
    let msg = |name: &'static CStr, signature: &'static CStr, types: *const *const Interface| Message { name: name.as_ptr().cast(), signature: signature.as_ptr().cast(), types };
    let events = Box::leak(Box::new([msg(c"relative_motion", c"uuffff", none.as_ptr())]));
    let methods = Box::leak(Box::new([msg(c"destroy", c"", none.as_ptr())]));
    let relative: &'static Interface = Box::leak(Box::new(Interface {
        name: c"zwp_relative_pointer_v1".as_ptr().cast(),
        version: 1,
        method_count: 1,
        methods: methods.as_ptr(),
        event_count: 1,
        events: events.as_ptr(),
    }));
    let types: &'static [*const Interface; 2] = Box::leak(Box::new([relative as *const Interface, pointer]));
    let methods = Box::leak(Box::new([msg(c"destroy", c"", none.as_ptr()), msg(c"get_relative_pointer", c"no", types.as_ptr())]));
    let manager: &'static Interface = Box::leak(Box::new(Interface {
        name: c"zwp_relative_pointer_manager_v1".as_ptr().cast(),
        version: 1,
        method_count: 2,
        methods: methods.as_ptr(),
        event_count: 0,
        events: core::ptr::null(),
    }));
    (manager, relative)
}

/// `zwp_pointer_constraints_v1` and `zwp_locked_pointer_v1` (the protocol's XML): not in
/// libwayland itself. Used only when the host leaves the pointer unlocked on Wayland.
unsafe fn constraints_interfaces(
    surface: *const Interface,
    pointer: *const Interface,
    region: *const Interface,
) -> (*const Interface, *const Interface) {
    let none: &'static [*const Interface; 6] = Box::leak(Box::new([core::ptr::null(); 6]));
    let msg = |name: &'static CStr, signature: &'static CStr, types: *const *const Interface| Message { name: name.as_ptr().cast(), signature: signature.as_ptr().cast(), types };
    let region_types: &'static [*const Interface; 1] = Box::leak(Box::new([region]));
    let locked_methods = Box::leak(Box::new([
        msg(c"destroy", c"", none.as_ptr()),
        msg(c"set_cursor_position_hint", c"ff", none.as_ptr()),
        msg(c"set_region", c"?o", region_types.as_ptr()),
    ]));
    let locked_events = Box::leak(Box::new([
        msg(c"locked", c"", none.as_ptr()),
        msg(c"unlocked", c"", none.as_ptr()),
    ]));
    let locked: &'static Interface = Box::leak(Box::new(Interface {
        name: c"zwp_locked_pointer_v1".as_ptr().cast(),
        version: 1,
        method_count: 3,
        methods: locked_methods.as_ptr(),
        event_count: 2,
        events: locked_events.as_ptr(),
    }));
    let confined_methods = Box::leak(Box::new([
        msg(c"destroy", c"", none.as_ptr()),
        msg(c"set_region", c"?o", region_types.as_ptr()),
    ]));
    let confined_events = Box::leak(Box::new([
        msg(c"confined", c"", none.as_ptr()),
        msg(c"unconfined", c"", none.as_ptr()),
    ]));
    let confined: &'static Interface = Box::leak(Box::new(Interface {
        name: c"zwp_confined_pointer_v1".as_ptr().cast(),
        version: 1,
        method_count: 2,
        methods: confined_methods.as_ptr(),
        event_count: 2,
        events: confined_events.as_ptr(),
    }));
    let lock_types: &'static [*const Interface; 5] = Box::leak(Box::new([locked as *const Interface, surface, pointer, region, core::ptr::null()]));
    let confine_types: &'static [*const Interface; 5] = Box::leak(Box::new([confined as *const Interface, surface, pointer, region, core::ptr::null()]));
    let methods = Box::leak(Box::new([
        msg(c"destroy", c"", none.as_ptr()),
        msg(c"lock_pointer", c"noo?ou", lock_types.as_ptr()),
        msg(c"confine_pointer", c"noo?ou", confine_types.as_ptr()),
    ]));
    let constraints: &'static Interface = Box::leak(Box::new(Interface {
        name: c"zwp_pointer_constraints_v1".as_ptr().cast(),
        version: 1,
        method_count: 3,
        methods: methods.as_ptr(),
        event_count: 0,
        events: core::ptr::null(),
    }));
    (constraints, locked)
}

/// `wp_cursor_shape_manager_v1` and `wp_cursor_shape_device_v1` (the protocol's XML): shows the
/// default arrow cursor in menus / pause / mod overlays when the host hid the cursor.
unsafe fn cursor_shape_interfaces(pointer: *const Interface) -> (*const Interface, *const Interface) {
    let none: &'static [*const Interface; 6] = Box::leak(Box::new([core::ptr::null(); 6]));
    let msg = |name: &'static CStr, signature: &'static CStr, types: *const *const Interface| Message { name: name.as_ptr().cast(), signature: signature.as_ptr().cast(), types };
    let device_methods = Box::leak(Box::new([
        msg(c"destroy", c"", none.as_ptr()),
        msg(c"set_shape", c"uu", none.as_ptr()),
    ]));
    let device: &'static Interface = Box::leak(Box::new(Interface {
        name: c"wp_cursor_shape_device_v1".as_ptr().cast(),
        version: 1,
        method_count: 2,
        methods: device_methods.as_ptr(),
        event_count: 0,
        events: core::ptr::null(),
    }));
    let ptr_types: &'static [*const Interface; 2] = Box::leak(Box::new([device as *const Interface, pointer]));
    let tablet_types: &'static [*const Interface; 2] = Box::leak(Box::new([device as *const Interface, core::ptr::null()]));
    let manager_methods = Box::leak(Box::new([
        msg(c"destroy", c"", none.as_ptr()),
        msg(c"get_pointer", c"no", ptr_types.as_ptr()),
        msg(c"get_tablet_tool_v2", c"no", tablet_types.as_ptr()),
    ]));
    let manager: &'static Interface = Box::leak(Box::new(Interface {
        name: c"wp_cursor_shape_manager_v1".as_ptr().cast(),
        version: 1,
        method_count: 3,
        methods: manager_methods.as_ptr(),
        event_count: 0,
        events: core::ptr::null(),
    }));
    (manager, device)
}

/// Whether `p` points at a connection: a `wl_display`, whose first fields are its interface (the
/// library's own, at `interface`), no implementation, object id 1, and itself.
fn is_display(p: usize, interface: usize) -> bool {
    if p < 0x1_0000 || p >> 47 != 0 || p & 7 != 0 {
        return false;
    }
    let mut b = [0u8; 32];
    if !os::read_memory(p, &mut b) {
        return false;
    }
    let q = |i: usize| u64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
    q(0) == interface as u64 && q(16) as u32 == 1 && q(24) == p as u64
}

/// The host's connection: the first pointer to one in the host program's writable data (its
/// file's, and the zeroed part right after it), or None.
fn find_display(interface: usize) -> Option<usize> {
    let mut path = [0u8; 1024];
    let exe = os::exe_path(&mut path);
    if exe.is_empty() {
        return None;
    }
    // The places first: the map is read without holding anything.
    let mut places = [(0usize, 0usize); 16];
    let mut n = 0;
    let mut last_end = 0;
    os::each_map(|m| {
        let own = m.path == exe || (m.path.is_empty() && m.start == last_end);
        last_end = if own { m.end } else { 0 };
        if own && m.access & WRITE != 0 && n < places.len() {
            places[n] = (m.start, m.end);
            n += 1;
        }
        true
    });
    let mut chunk = alloc::vec![0u8; 1 << 16];
    for &(start, end) in &places[..n] {
        let mut at = start;
        while at < end {
            let len = chunk.len().min(end - at);
            if os::read_memory(at, &mut chunk[..len]) {
                let found = chunk[..len].chunks_exact(8).map(|q| u64::from_le_bytes(q.try_into().unwrap_or_default()) as usize).find(|&p| is_display(p, interface));
                if found.is_some() {
                    return found;
                }
            }
            at += len;
        }
    }
    None
}

macro_rules! functions {
    ($lib:expr, $type:ident { $($field:ident = $name:literal),* $(,)? } $($rest:tt)*) => {{
        $(
            let $field = $lib.get($name);
            if $field == 0 {
                return Err(concat!("a function is missing: ", stringify!($field)));
            }
        )*
        #[allow(clippy::missing_transmute_annotations, integer_to_ptr_transmutes)]
        $type { $($field: core::mem::transmute($field)),* $($rest)* }
    }};
}

impl Wayland {
    unsafe fn start() -> Result<Box<Self>, &'static str> {
        let lib = Library::open(c"libwayland-client.so.0", true).ok_or(NO_WAYLAND)?;
        let interface = lib.get(c"wl_display_interface");
        if interface == 0 {
            return Err("libwayland-client has no wl_display_interface");
        }
        let display = find_display(interface).ok_or(NO_WAYLAND)? as Proxy;
        let api = functions!(lib, Api {
            create_wrapper = c"wl_proxy_create_wrapper",
            destroy_wrapper = c"wl_proxy_wrapper_destroy",
            create_queue = c"wl_display_create_queue",
            set_queue = c"wl_proxy_set_queue",
            marshal = c"wl_proxy_marshal_array_flags",
            add_dispatcher = c"wl_proxy_add_dispatcher",
            version = c"wl_proxy_get_version",
            dispatch_pending = c"wl_display_dispatch_queue_pending",
            flush = c"wl_display_flush",
            registry = c"wl_registry_interface",
            seat = c"wl_seat_interface",
            pointer = c"wl_pointer_interface",
            keyboard = c"wl_keyboard_interface",
            surface = c"wl_surface_interface",
            region = c"wl_region_interface",
            output = c"wl_output_interface",
        });
        let (manager, relative) = relative_interfaces(api.pointer);
        let (constraints, locked) = constraints_interfaces(api.surface, api.pointer, api.region);
        let (cursor_shape_manager, cursor_shape_device) = cursor_shape_interfaces(api.pointer);
        let null = core::ptr::null_mut();
        let mut w = Box::new(Wayland {
            api,
            display,
            queue: null,
            relative_manager_interface: manager,
            relative_interface: relative,
            constraints_interface: constraints,
            locked_interface: locked,
            cursor_shape_manager_interface: cursor_shape_manager,
            cursor_shape_device_interface: cursor_shape_device,
            seat: null,
            manager: null,
            constraints: null,
            cursor_shape_manager: null,
            pointer: null,
            keyboard: null,
            relative: null,
            cursor_shape_device: null,
            surface: null,
            locked_pointer: null,
            locked_surface: null,
            enter_serial: 0,
            host_unlocked: false,
            cursor_hidden: None,
            outputs: [(null, 0, 0, 1); 8],
            output_count: 0,
            mouse: Mouse::default(),
        });
        LISTENER.store(&mut *w as *mut Wayland as usize, Relaxed);
        w.queue = (w.api.create_queue)(display);
        // Requests through a wrapper on our queue, so that nothing made here starts on the host's.
        let wrapper = (w.api.create_wrapper)(display);
        if w.queue.is_null() || wrapper.is_null() {
            return Err("no event queue on the host's Wayland connection");
        }
        (w.api.set_queue)(wrapper, w.queue);
        const GET_REGISTRY: u32 = 1;
        let registry = (w.api.marshal)(wrapper, GET_REGISTRY, w.api.registry, (w.api.version)(wrapper), 0, [0].as_mut_ptr());
        (w.api.destroy_wrapper)(wrapper);
        if registry.is_null() {
            return Err("no registry on the host's Wayland connection");
        }
        w.listen(registry, REGISTRY);
        (w.api.flush)(display);
        Ok(w)
    }

    /// By pointer: the dispatcher works on the same listener while this runs.
    unsafe fn poll(me: *mut Self) -> bool {
        let (dispatch_pending, flush, display, queue) = ((*me).api.dispatch_pending, (*me).api.flush, (*me).display, (*me).queue);
        let n = dispatch_pending(display, queue);
        (*me).sync_cursor();
        if n > 0 {
            // Events may have made new objects.
            flush(display);
        }
        n >= 0
    }

    unsafe fn listen(&self, proxy: Proxy, what: usize) {
        (self.api.add_dispatcher)(proxy, dispatch, what as *const c_void, core::ptr::null_mut());
    }

    unsafe fn on_registry(&mut self, proxy: Proxy, event: u32, args: &[Arg]) {
        const GLOBAL: u32 = 0;
        const BIND: u32 = 0;
        if event != GLOBAL {
            return;
        }
        let is = |name: &CStr| name.to_bytes_with_nul().iter().enumerate().all(|(i, &b)| (args[1] as *const u8).add(i).read() == b);
        // The seat's version 8 has the wheel in exact units.
        let (interface, highest, slot) = if self.seat.is_null() && is(c"wl_seat") {
            (self.api.seat, 8, SEAT)
        } else if self.manager.is_null() && is(c"zwp_relative_pointer_manager_v1") {
            (self.relative_manager_interface, 1, 0)
        } else if self.constraints.is_null() && is(c"zwp_pointer_constraints_v1") {
            (self.constraints_interface, 1, 6)
        } else if self.cursor_shape_manager.is_null() && is(c"wp_cursor_shape_manager_v1") {
            (self.cursor_shape_manager_interface, 1, 7)
        } else if self.output_count < self.outputs.len() && is(c"wl_output") {
            (self.api.output, 4, 8)
        } else {
            return;
        };
        // As new as the compositor, the library and this code all know.
        let version = (args[2] as u32).min(highest).min((*interface).version as u32);
        let mut a = [args[0], (*interface).name as u64, u64::from(version), 0];
        let bound = (self.api.marshal)(proxy, BIND, interface, version, 0, a.as_mut_ptr());
        if bound.is_null() {
            return;
        }
        if slot == SEAT {
            self.seat = bound;
            self.listen(bound, SEAT);
        } else if slot == 6 {
            self.constraints = bound;
        } else if slot == 7 {
            self.cursor_shape_manager = bound;
            self.init_cursor_shape();
        } else if slot == 8 {
            let idx = self.output_count;
            self.outputs[idx] = (bound, 0, 0, 1);
            self.output_count += 1;
            self.listen(bound, OUTPUT);
        } else {
            self.manager = bound;
            self.relative_pointer();
        }
    }

    unsafe fn relative_pointer(&mut self) {
        const GET_RELATIVE_POINTER: u32 = 1;
        if self.manager.is_null() || self.pointer.is_null() || !self.relative.is_null() {
            return;
        }
        self.relative = (self.api.marshal)(self.manager, GET_RELATIVE_POINTER, self.relative_interface, 1, 0, [0, self.pointer as u64].as_mut_ptr());
        if !self.relative.is_null() {
            self.listen(self.relative, RELATIVE);
        }
    }

    unsafe fn init_cursor_shape(&mut self) {
        const GET_POINTER: u32 = 1;
        if self.cursor_shape_manager.is_null() || self.pointer.is_null() || !self.cursor_shape_device.is_null() {
            return;
        }
        self.cursor_shape_device = (self.api.marshal)(
            self.cursor_shape_manager,
            GET_POINTER,
            self.cursor_shape_device_interface,
            1,
            0,
            [0, self.pointer as u64].as_mut_ptr(),
        );
    }

    unsafe fn lock_pointer(&mut self) {
        const LOCK_POINTER: u32 = 1;
        const LIFETIME_PERSISTENT: u64 = 2;
        if self.constraints.is_null() || self.surface.is_null() || self.pointer.is_null() || !self.locked_pointer.is_null() {
            return;
        }
        let mut a = [0u64, self.surface as u64, self.pointer as u64, 0, LIFETIME_PERSISTENT];
        self.locked_pointer = (self.api.marshal)(self.constraints, LOCK_POINTER, self.locked_interface, 1, 0, a.as_mut_ptr());
        if !self.locked_pointer.is_null() {
            self.locked_surface = self.surface;
        }
    }

    unsafe fn sync_cursor(&mut self) {
        if !self.host_unlocked {
            return;
        }
        let want_lock = WANT_LOCK.load(Relaxed) && !MANUAL_RELEASE.load(Relaxed);
        let should_lock = want_lock && FOCUS.load(Relaxed) && !self.surface.is_null() && !self.pointer.is_null();
        let mut changed = false;
        if should_lock {
            if self.locked_pointer.is_null() {
                self.lock_pointer();
                changed = true;
            }
            if self.cursor_hidden != Some(true) && self.enter_serial != 0 && !self.pointer.is_null() {
                // wl_pointer::set_cursor(serial, null, 0, 0) hides the cursor during gameplay.
                let mut a = [u64::from(self.enter_serial), 0, 0, 0];
                (self.api.marshal)(self.pointer, 0, core::ptr::null(), (self.api.version)(self.pointer), 0, a.as_mut_ptr());
                self.cursor_hidden = Some(true);
                CURSOR_VISIBLE.store(false, Relaxed);
                changed = true;
            }
        } else {
            if !self.locked_pointer.is_null() {
                const LOCKED_DESTROY: u32 = 0;
                self.api.destroy(core::mem::replace(&mut self.locked_pointer, core::ptr::null_mut()), LOCKED_DESTROY);
                self.locked_surface = core::ptr::null_mut();
                changed = true;
            }
            if self.cursor_hidden != Some(false) && self.enter_serial != 0 && !self.cursor_shape_device.is_null() {
                // wp_cursor_shape_device_v1::set_shape(serial, default = 1) shows the arrow cursor.
                const SET_SHAPE: u32 = 1;
                const SHAPE_DEFAULT: u64 = 1;
                let mut a = [u64::from(self.enter_serial), SHAPE_DEFAULT];
                (self.api.marshal)(self.cursor_shape_device, SET_SHAPE, core::ptr::null(), 1, 0, a.as_mut_ptr());
                self.cursor_hidden = Some(false);
                CURSOR_VISIBLE.store(true, Relaxed);
                changed = true;
            }
        }
        if changed {
            (self.api.flush)(self.display);
        }
    }

    fn update_surface_size(&self) {
        let px = CURSOR_POS[0].load(Relaxed) / 256;
        let py = CURSOR_POS[1].load(Relaxed) / 256;
        let mut best = (0i32, 0i32);
        for &(_, w, h, s) in &self.outputs[..self.output_count] {
            if w <= 0 || h <= 0 {
                continue;
            }
            let (lw, lh) = (w / s.max(1), h / s.max(1));
            if best.0 == 0 || ((px >= best.0 || py >= best.1) && lw >= px && lh >= py) {
                best = (lw, lh);
            }
        }
        if best.0 > 0 && best.1 > 0 {
            SURFACE_SIZE[0].store(best.0, Relaxed);
            SURFACE_SIZE[1].store(best.1, Relaxed);
        }
    }

    fn on_output(&mut self, proxy: Proxy, event: u32, args: &[Arg]) {
        const MODE: u32 = 1;
        const DONE: u32 = 2;
        const SCALE: u32 = 3;
        let Some(slot) = self.outputs[..self.output_count].iter_mut().find(|o| o.0 == proxy) else {
            return;
        };
        match event {
            MODE if (args[0] as u32) & 1 != 0 => {
                slot.1 = args[1] as u32 as i32;
                slot.2 = args[2] as u32 as i32;
                self.update_surface_size();
            }
            SCALE => {
                slot.3 = (args[0] as u32 as i32).max(1);
                self.update_surface_size();
            }
            DONE => self.update_surface_size(),
            _ => {}
        }
    }

    unsafe fn on_pointer(&mut self, event: u32, args: &[Arg]) {
        const ENTER: u32 = 0;
        const LEAVE: u32 = 1;
        const MOTION: u32 = 2;
        const LOCKED_DESTROY: u32 = 0;
        match event {
            ENTER => {
                self.enter_serial = args[0] as u32;
                let surface = args[1] as Proxy;
                CURSOR_POS[0].store(fixed(args[2]) as i32, Relaxed);
                CURSOR_POS[1].store(fixed(args[3]) as i32, Relaxed);
                HAS_CURSOR_POS.store(true, Relaxed);
                self.update_surface_size();
                if !self.locked_pointer.is_null() && surface != self.locked_surface {
                    self.api.destroy(core::mem::replace(&mut self.locked_pointer, core::ptr::null_mut()), LOCKED_DESTROY);
                    self.locked_surface = core::ptr::null_mut();
                }
                self.surface = surface;
                self.cursor_hidden = None;
                self.sync_cursor();
            }
            LEAVE => {
                self.surface = core::ptr::null_mut();
                self.cursor_hidden = None;
                CURSOR_VISIBLE.store(false, Relaxed);
            }
            // A locked pointer never emits wl_pointer::motion, only zwp_relative_pointer_v1::relative_motion.
            // Receiving motion while focused means the host did not lock the pointer (e.g. PengVIn with
            // keyboard_mouse = false), so truekeys can safely manage pointer lock and cursor visibility.
            MOTION if FOCUS.load(Relaxed) => {
                CURSOR_POS[0].store(fixed(args[1]) as i32, Relaxed);
                CURSOR_POS[1].store(fixed(args[2]) as i32, Relaxed);
                HAS_CURSOR_POS.store(true, Relaxed);
                self.update_surface_size();
                self.host_unlocked = true;
                self.sync_cursor();
            }
            _ => {}
        }
        self.mouse.on_pointer(event, args);
    }

    unsafe fn on_seat(&mut self, event: u32, args: &[Arg]) {
        const CAPABILITIES: u32 = 0;
        const GET_POINTER: u32 = 0;
        const GET_KEYBOARD: u32 = 1;
        if event != CAPABILITIES {
            return;
        }
        let (caps, version) = (args[0] as u32, (self.api.version)(self.seat));
        // Unplugged: the objects go too, or a mouse plugged back in would be heard twice.
        if caps & 1 == 0 {
            const LOCKED_DESTROY: u32 = 0;
            const CURSOR_SHAPE_DESTROY: u32 = 0;
            const RELATIVE_DESTROY: u32 = 0;
            const POINTER_RELEASE: u32 = 1;
            self.api.destroy(core::mem::replace(&mut self.locked_pointer, core::ptr::null_mut()), LOCKED_DESTROY);
            self.api.destroy(core::mem::replace(&mut self.cursor_shape_device, core::ptr::null_mut()), CURSOR_SHAPE_DESTROY);
            self.locked_surface = core::ptr::null_mut();
            self.surface = core::ptr::null_mut();
            self.cursor_hidden = None;
            self.api.destroy(core::mem::replace(&mut self.relative, core::ptr::null_mut()), RELATIVE_DESTROY);
            self.api.destroy(core::mem::replace(&mut self.pointer, core::ptr::null_mut()), POINTER_RELEASE);
            self.mouse.over = false;
            BUTTONS.store(0, Relaxed);
        } else if self.pointer.is_null() {
            self.pointer = (self.api.marshal)(self.seat, GET_POINTER, self.api.pointer, version, 0, [0].as_mut_ptr());
            if !self.pointer.is_null() {
                self.listen(self.pointer, POINTER);
                self.relative_pointer();
                self.init_cursor_shape();
            }
        }
        if caps & 2 == 0 {
            const KEYBOARD_RELEASE: u32 = 0;
            self.api.destroy(core::mem::replace(&mut self.keyboard, core::ptr::null_mut()), KEYBOARD_RELEASE);
            self.mouse.keyboard = false;
            clear_keys();
            set_focus(self.mouse.over);
        } else if self.keyboard.is_null() {
            self.keyboard = (self.api.marshal)(self.seat, GET_KEYBOARD, self.api.keyboard, version, 0, [0].as_mut_ptr());
            if !self.keyboard.is_null() {
                self.mouse.keyboard = true;
                self.listen(self.keyboard, KEYBOARD);
            }
        }
    }

}

impl Mouse {
    fn on_pointer(&mut self, event: u32, args: &[Arg]) {
        const ENTER: u32 = 0;
        const LEAVE: u32 = 1;
        const BUTTON: u32 = 3;
        const AXIS: u32 = 4;
        const FRAME: u32 = 5;
        const AXIS_DISCRETE: u32 = 8;
        const AXIS_VALUE120: u32 = 9;
        const VERTICAL: u32 = 0;
        match event {
            ENTER | LEAVE => {
                self.over = event == ENTER;
                if !self.over {
                    BUTTONS.store(0, Relaxed);
                }
                if !self.keyboard {
                    set_focus(self.over);
                }
            }
            BUTTON => {
                // BTN_LEFT, RIGHT, MIDDLE, SIDE, EXTRA; and BACK / FORWARD, as some mice name the side ones.
                let bit = match args[2] as u32 {
                    c @ 0x110..=0x114 => c - 0x110,
                    0x115 => 4,
                    0x116 => 3,
                    _ => return,
                };
                button(bit, args[3] as u32 == 1);
            }
            AXIS if args[1] as u32 == VERTICAL => self.frame.2 += fixed(args[2]),
            AXIS_DISCRETE if args[0] as u32 == VERTICAL => {
                self.frame.0 = true;
                self.frame.1 += args[1] as u32 as i32 * 120;
            }
            AXIS_VALUE120 if args[0] as u32 == VERTICAL => {
                self.frame.0 = true;
                self.frame.1 += args[1] as u32 as i32;
            }
            FRAME => self.end_frame(),
            _ => {}
        }
    }

    /// A frame's wheel: exact units where the compositor gave them, else pixels (a touchpad), 15
    /// to a notch. Wayland counts towards the user, Windows away.
    fn end_frame(&mut self) {
        let (exact, units, pixels) = core::mem::take(&mut self.frame);
        let units = if exact {
            self.pixels = 0;
            units
        } else {
            self.pixels += pixels * 120 / 15;
            let whole = self.pixels / 256;
            self.pixels -= whole * 256;
            whole as i32
        };
        if units != 0 {
            wheel(-units);
        }
    }
}

/// Every event of our objects.
unsafe extern "sysv64" fn dispatch(what: *const c_void, proxy: Proxy, event: u32, _message: *const c_void, args: *const Arg) -> i32 {
    let me = LISTENER.load(Relaxed) as *mut Wayland;
    if me.is_null() {
        return 0;
    }
    let w = &mut *me;
    // The longest event read here has 6 arguments; libwayland's array has room for 20.
    let args = core::slice::from_raw_parts(args, 6);
    match what as usize {
        REGISTRY => w.on_registry(proxy, event, args),
        SEAT => w.on_seat(event, args),
        POINTER => w.on_pointer(event, args),
        KEYBOARD => match event {
            0 => os::close(args[1] as u32 as i32), // The keymap: not needed.
            1 => {
                // enter(serial, surface, keys: wl_array of u32 evdev codes)
                clear_keys();
                #[repr(C)]
                struct WlArray {
                    size: usize,
                    alloc: usize,
                    data: *const u32,
                }
                let arr = args[2] as *const WlArray;
                if !arr.is_null() && !(*arr).data.is_null() {
                    let count = (*arr).size / core::mem::size_of::<u32>();
                    for i in 0..count {
                        if let Some(vk) = evdev_to_vk((*arr).data.add(i).read()) {
                            set_key(vk, true);
                        }
                    }
                }
                set_focus(true);
            }
            2 => set_focus(false),
            3 => {
                // key(serial, time, key: u32 evdev, state: 0=released 1=pressed)
                let evdev = args[2] as u32;
                let down = args[3] as u32 == 1;
                // F2 toggles releasing/showing the cursor (matching PengVIn's built-in F2 release)
                // so mod overlays can be navigated with a visible cursor even while unpaused.
                if evdev == 60 && down {
                    MANUAL_RELEASE.fetch_xor(true, Relaxed);
                    w.sync_cursor();
                }
                if let Some(vk) = evdev_to_vk(evdev) {
                    set_key(vk, down);
                }
            }
            _ => {}
        },
        // dx, dy as the mouse sent them (unaccelerated), in 1/256: what Windows calls raw input.
        RELATIVE if event == 0 => moved(fixed(args[4]), fixed(args[5])),
        OUTPUT => w.on_output(proxy, event, args),
        _ => {}
    }
    0
}

/// The one Wayland listener (boxed, so it stays where it is).
static LISTENER: AtomicUsize = AtomicUsize::new(0);

// --- X11 -------------------------------------------------------------------------------------

struct XApi {
    open: unsafe extern "sysv64" fn(*const i8) -> Proxy,
    root: unsafe extern "sysv64" fn(Proxy) -> usize,
    query_extension: unsafe extern "sysv64" fn(Proxy, *const i8, *mut i32, *mut i32, *mut i32) -> i32,
    on_error: unsafe extern "sysv64" fn(unsafe extern "sysv64" fn(Proxy, Proxy) -> i32) -> Proxy,
    atom: unsafe extern "sysv64" fn(Proxy, *const i8, i32) -> usize,
    pending: unsafe extern "sysv64" fn(Proxy) -> i32,
    next: unsafe extern "sysv64" fn(Proxy, *mut [u64; 24]) -> i32,
    event_data: unsafe extern "sysv64" fn(Proxy, *mut [u64; 24]) -> i32,
    free_event_data: unsafe extern "sysv64" fn(Proxy, *mut [u64; 24]),
    input_focus: unsafe extern "sysv64" fn(Proxy, *mut usize, *mut i32) -> i32,
    #[allow(clippy::type_complexity)]
    property: unsafe extern "sysv64" fn(Proxy, usize, usize, i64, i64, i32, usize, *mut usize, *mut i32, *mut usize, *mut usize, *mut *mut u64) -> i32,
    free: unsafe extern "sysv64" fn(*mut u64) -> i32,
    flush: unsafe extern "sysv64" fn(Proxy) -> i32,
}

struct XiApi {
    version: unsafe extern "sysv64" fn(Proxy, *mut i32, *mut i32) -> i32,
    select: unsafe extern "sysv64" fn(Proxy, usize, *const XiMask, i32) -> i32,
}

#[repr(C)]
struct XiMask {
    device: i32,
    len: i32,
    mask: *const u8,
}

/// `XIRawEvent`.
#[repr(C)]
struct XiRaw {
    _head: [u64; 7],
    detail: i32,
    _flags: i32,
    mask_len: i32,
    mask: *const u8,
    _values: *const f64,
    raw: *const f64,
}

struct X11 {
    api: XApi,
    display: Proxy,
    opcode: i32,
    pid: usize,
    /// The focused window last looked at, and whether it is this process's.
    window: (usize, bool),
}

/// Xlib ends the process on an error (a window gone between two requests) unless told otherwise.
unsafe extern "sysv64" fn ignore_error(_display: Proxy, _error: Proxy) -> i32 {
    0
}

const XI_RAW_BUTTON_PRESS: i32 = 15;
const XI_RAW_BUTTON_RELEASE: i32 = 16;
const XI_RAW_MOTION: i32 = 17;

impl X11 {
    unsafe fn start() -> Result<Self, &'static str> {
        let lib = Library::open(c"libX11.so.6", false).ok_or("no Wayland connection, and no libX11")?;
        let xi = Library::open(c"libXi.so.6", false).ok_or("no Wayland connection, and no libXi")?;
        let api = functions!(lib, XApi {
            open = c"XOpenDisplay",
            root = c"XDefaultRootWindow",
            query_extension = c"XQueryExtension",
            on_error = c"XSetErrorHandler",
            atom = c"XInternAtom",
            pending = c"XPending",
            next = c"XNextEvent",
            event_data = c"XGetEventData",
            free_event_data = c"XFreeEventData",
            input_focus = c"XGetInputFocus",
            property = c"XGetWindowProperty",
            free = c"XFree",
            flush = c"XFlush",
        });
        let xi = functions!(xi, XiApi { version = c"XIQueryVersion", select = c"XISelectEvents" });
        let display = (api.open)(core::ptr::null());
        if display.is_null() {
            return Err("no Wayland connection, and no X display");
        }
        (api.on_error)(ignore_error);
        let (mut opcode, mut event, mut error) = (0, 0, 0);
        let (mut major, mut minor) = (2, 0);
        if (api.query_extension)(display, c"XInputExtension".as_ptr().cast(), &mut opcode, &mut event, &mut error) == 0
            || (xi.version)(display, &mut major, &mut minor) != 0
        {
            return Err("the X server has no XInput 2");
        }
        const ALL_MASTER_DEVICES: i32 = 1;
        let mut mask = [0u8; 3];
        for e in [XI_RAW_BUTTON_PRESS, XI_RAW_BUTTON_RELEASE, XI_RAW_MOTION] {
            mask[e as usize / 8] |= 1 << (e % 8);
        }
        (xi.select)(display, (api.root)(display), &XiMask { device: ALL_MASTER_DEVICES, len: mask.len() as i32, mask: mask.as_ptr() }, 1);
        let pid = (api.atom)(display, c"_NET_WM_PID".as_ptr().cast(), 0);
        (api.flush)(display);
        Ok(X11 { api, display, opcode, pid, window: (0, false) })
    }

    /// Whether window `w` says it belongs to this process.
    unsafe fn is_ours(&self, w: usize) -> bool {
        const CARDINAL: usize = 6;
        if w <= 1 {
            return false; // None, or PointerRoot.
        }
        let (mut kind, mut format, mut n, mut after, mut value) = (0, 0, 0, 0, core::ptr::null_mut());
        let ok = (self.api.property)(self.display, w, self.pid, 0, 1, 0, CARDINAL, &mut kind, &mut format, &mut n, &mut after, &mut value) == 0;
        let ours = ok && !value.is_null() && n == 1 && value.read() as u32 == os::getpid();
        if !value.is_null() {
            (self.api.free)(value);
        }
        ours
    }

    unsafe fn poll(&mut self) -> bool {
        let (mut w, mut revert) = (0, 0);
        (self.api.input_focus)(self.display, &mut w, &mut revert);
        if w != self.window.0 || !self.window.1 {
            self.window = (w, self.is_ours(w));
        }
        set_focus(self.window.1);
        const GENERIC_EVENT: i32 = 35;
        while (self.api.pending)(self.display) > 0 {
            // XGenericEventCookie: the type, then the extension (+0x20), its event (+0x24), the data (+0x30).
            let mut e = [0u64; 24];
            (self.api.next)(self.display, &mut e);
            if e[0] as i32 != GENERIC_EVENT || e[4] as i32 != self.opcode || (self.api.event_data)(self.display, &mut e) == 0 {
                continue;
            }
            self.on_raw((e[4] >> 32) as i32, &*(e[6] as *const XiRaw));
            (self.api.free_event_data)(self.display, &mut e);
        }
        true
    }

    unsafe fn on_raw(&self, event: i32, e: &XiRaw) {
        if event == XI_RAW_MOTION {
            // One value per bit of the mask; axes 0 and 1 are x and y.
            let mask = if e.mask_len > 0 { e.mask.read() } else { 0 };
            let mut at = e.raw;
            let mut d = [0i64; 2];
            for (i, d) in d.iter_mut().enumerate() {
                if mask >> i & 1 != 0 {
                    *d = (at.read() * 256.0) as i64;
                    at = at.add(1);
                }
            }
            moved(d[0], d[1]);
            return;
        }
        let down = event == XI_RAW_BUTTON_PRESS;
        match e.detail {
            1 => button(0, down),
            2 => button(2, down),
            3 => button(1, down),
            4 if down => wheel(120),
            5 if down => wheel(-120),
            8 => button(3, down),
            9 => button(4, down),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xi_raw_event_layout() {
        assert_eq!(core::mem::offset_of!(XiRaw, detail), 56);
        assert_eq!(core::mem::offset_of!(XiRaw, mask_len), 64);
        assert_eq!(core::mem::offset_of!(XiRaw, mask), 72);
        assert_eq!(core::mem::offset_of!(XiRaw, raw), 88);
    }

    /// One test: the state is the process's.
    #[test]
    fn pointer_events() {
        const PX: Arg = 256;
        let neg = |v: i32| u64::from((-v) as u32);
        let mut m = Mouse { keyboard: true, ..Default::default() };
        // Not in focus: buttons are known but not reported; movement and wheel are dropped.
        m.on_pointer(3, &[0, 0, 0x110, 1]);
        moved(512, 0);
        assert_eq!((button_down(1), take_motion()), (Some(false), (0, 0)));
        set_focus(true);
        assert_eq!((button_down(1), button_down(2), button_down(0x41)), (Some(true), Some(false), None));
        m.on_pointer(3, &[0, 0, 0x110, 0]);
        m.on_pointer(3, &[0, 0, 0x114, 1]);
        assert_eq!((button_down(1), button_down(6)), (Some(false), Some(true)));
        // Movement: fractions are kept for the next time.
        moved(384, -128);
        assert_eq!(take_motion(), (1, 0));
        moved(128, -128);
        assert_eq!(take_motion(), (1, -1));
        // A notch up, as version 8 says it (with its pixels, which don't count twice).
        m.on_pointer(9, &[0, neg(120)]);
        m.on_pointer(4, &[0, 0, neg(15 * 256)]);
        m.on_pointer(5, &[]);
        assert_eq!(take_wheel(), 120);
        // Versions 5 to 7; sideways scrolling is nothing.
        m.on_pointer(8, &[0, 1]);
        m.on_pointer(8, &[1, 1]);
        m.on_pointer(5, &[]);
        assert_eq!(take_wheel(), -120);
        // A touchpad: pixels only, 15 to a notch.
        for _ in 0..3 {
            m.on_pointer(4, &[0, 0, 5 * PX]);
            m.on_pointer(5, &[]);
        }
        assert_eq!(take_wheel(), -120);
        // Keyboard keys: reported only while focused, cleared on focus loss.
        set_key(b'W', true);
        set_key(0xA0, true);
        assert!(key_down(b'W') && key_down(0xA0) && !key_down(b'S'));
        set_key(b'W', false);
        assert!(!key_down(b'W') && key_down(0xA0));
        // Losing the focus lets the buttons and keys go.
        set_focus(false);
        set_focus(true);
        assert_eq!(button_down(6), Some(false));
        assert!(!key_down(0xA0));
        set_focus(false);
    }

    // This test calls os::read_memory, which issues Linux system calls directly.
    #[cfg(target_os = "linux")]
    #[test]
    fn evdev_keycodes_map_to_virtual_keys() {
        assert_eq!(evdev_to_vk(1), Some(0x1B));
        assert_eq!(evdev_to_vk(17), Some(b'W'));
        assert_eq!(evdev_to_vk(30), Some(b'A'));
        assert_eq!(evdev_to_vk(31), Some(b'S'));
        assert_eq!(evdev_to_vk(32), Some(b'D'));
        assert_eq!(evdev_to_vk(42), Some(0xA0));
        assert_eq!(evdev_to_vk(29), Some(0xA2));
        assert_eq!(evdev_to_vk(56), Some(0xA4));
        assert_eq!(evdev_to_vk(57), Some(0x20));
        assert_eq!(evdev_to_vk(103), Some(0x26));
        assert_eq!(evdev_to_vk(999), None);
    }

    #[test]
    fn a_display_is_known_by_its_own_fields() {
        #[repr(C)]
        struct Display([u64; 8]);
        let mut d = Box::new(Display([0x1234, 0, 1, 0, 0, 0, 0, 0]));
        let p = &*d as *const Display as usize;
        assert!(!is_display(p, 0x1234), "no pointer to itself");
        d.0[3] = p as u64;
        assert!(is_display(p, 0x1234));
        assert!(!is_display(p, 0x1235));
        assert!(!is_display(0x2000_0000_0000, 0x1234) && !is_display(p + 4, 0x1234));
    }
}
