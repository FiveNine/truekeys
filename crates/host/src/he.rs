//! Hall-effect (magnetic) keyboards: how far each key is pressed, read from the keyboard's own
//! configuration interface while the game runs. The controls scale `analog_actions` by it; the
//! keys themselves still come from the game's keyboard table as before.
//!
//! - **Aula HERO** (`372E:103E`, `372E:10B0`): the configurator's live travel mode (`0x98`), the
//!   way its web driver shows it. Read-only: nothing is written to the keyboard.
//! - **MCHOSE** `glw` boards (Ace 68 Pro `41E4:2116`, Jet75-II `41E4:211A`): the depth stream
//!   (`A0` reports). The keyboard sends it only while bit 3 of FuncConfig byte 7 is set, and the
//!   firmware clears that bit at every power-up, so each start sets it with a read-modify-write of
//!   the active profile's FuncConfig (two flash writes; everything else is written back as read).
//!
//! On Linux (PengVIn) and under Wine / Proton the device is `/dev/hidrawN`, through system calls;
//! on Windows it is the HID device interface, through cfgmgr32 / hid.dll. Everything is polled from
//! the controls' per-frame step: no thread.
//!
//! Protocols from the public notes of the open configurators: nadsuus/aula-hero-configurator,
//! MeWeGo/hero68-config and open-he-mchose (all MIT); written in our own words.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use crate::lock::Lock;

/// Travel per virtual-key code, 0.01 mm.
static TRAVEL: [AtomicU16; 256] = [const { AtomicU16::new(0) }; 256];
/// A keyboard is sending travel.
static ON: AtomicBool = AtomicBool::new(false);
/// The keyboard has sent travel for this key since it was opened.
static HEARD: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

/// How far key `vk` is pressed, in mm; None when no Hall-effect keyboard is sending travel, or it
/// hasn't sent any for this key yet (the key then counts as fully pressed, as without one).
pub fn travel_mm(vk: u16) -> Option<f32> {
    if !ON.load(Ordering::Relaxed) || vk > 255 || !HEARD[usize::from(vk)].load(Ordering::Relaxed) {
        return None;
    }
    Some(f32::from(TRAVEL[usize::from(vk)].load(Ordering::Relaxed)) / 100.0)
}

fn store(vk: u8, travel: u16) {
    TRAVEL[usize::from(vk)].store(travel, Ordering::Relaxed);
    HEARD[usize::from(vk)].store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Aula,
    Mchose,
}

/// (vendor, product, kind, name).
const BOARDS: [(u16, u16, Kind, &str); 4] = [
    (0x372E, 0x103E, Kind::Aula, "Aula HERO HE"),
    (0x372E, 0x10B0, Kind::Aula, "Aula HERO 68 HE"),
    (0x41E4, 0x2116, Kind::Mchose, "MCHOSE Ace 68 Pro"),
    (0x41E4, 0x211A, Kind::Mchose, "MCHOSE Jet75-II"),
];

impl Kind {
    /// The configuration interface's (usage page, usage).
    fn usage(self) -> (u16, u16) {
        match self {
            Kind::Aula => (0xFF60, 0x61),
            Kind::Mchose => (0x0001, 0x0000),
        }
    }
}

// --- Aula --------------------------------------------------------------------------------------

/// Aula key position (its matrix index, the same on the 68 / 84) -> virtual-key code.
const AULA_KEYS: [(u16, u8); 83] = [
    (1, 0x1B), (2, 0x70), (3, 0x71), (4, 0x72), (5, 0x73), (6, 0x74), (7, 0x75), (8, 0x76), (9, 0x77),
    (10, 0x78), (11, 0x79), (12, 0x7A), (13, 0x7B), (14, 0xC0), (15, b'1'), (16, b'2'), (17, b'3'),
    (18, b'4'), (19, b'5'), (20, b'6'), (21, b'7'), (22, b'8'), (23, b'9'), (24, b'0'), (25, 0xBD),
    (26, 0xBB), (27, 0x08), (28, 0x09), (29, b'Q'), (30, b'W'), (31, b'E'), (32, b'R'), (33, b'T'),
    (34, b'Y'), (35, b'U'), (36, b'I'), (37, b'O'), (38, b'P'), (39, 0xDB), (40, 0xDD), (41, 0xDC),
    (42, 0x14), (43, b'A'), (44, b'S'), (45, b'D'), (46, b'F'), (47, b'G'), (48, b'H'), (49, b'J'),
    (50, b'K'), (51, b'L'), (52, 0xBA), (53, 0xDE), (54, 0x0D), (55, 0xA0), (56, b'Z'), (57, b'X'),
    (58, b'C'), (59, b'V'), (60, b'B'), (61, b'N'), (62, b'M'), (63, 0xBC), (64, 0xBE), (65, 0xBF),
    (66, 0xA1), (67, 0xA2), (68, 0x5B), (69, 0xA4), (70, 0x20), (71, 0xA5), (73, 0xA3), (74, 0x26),
    (75, 0x28), (76, 0x25), (77, 0x27), (95, 0x2C), (98, 0x2D), (99, 0x2E), (100, 0x24), (101, 0x23),
    (102, 0x21), (103, 0x22),
];

/// One Aula packet with its report id (9) in front: `head` from byte 0, `data` from byte 6, the
/// checksum last.
fn aula_packet(head: &[u8], data: &[u8]) -> Vec<u8> {
    let mut b = alloc::vec![0u8; 64];
    b[0] = 9;
    b[1..1 + head.len()].copy_from_slice(head);
    b[7..7 + data.len()].copy_from_slice(data);
    let sum = b[..63].iter().fold(0u32, |s, &v| s + u32::from(v));
    b[63] = 255 - (sum % 256) as u8;
    b
}

/// The live travel report: (vk, travel in 0.01 mm) per key in it.
fn aula_travel(p: &[u8]) -> Vec<(u8, u16)> {
    if p.len() < 63 || p[0] != 0x98 || p[1] != 1 {
        return Vec::new();
    }
    let d = &p[6..6 + usize::from(p[5]).min(56)];
    d.chunks_exact(6)
        .filter_map(|e| {
            let pos = u16::from_be_bytes([e[0], e[1]]);
            let vk = AULA_KEYS.iter().find(|(p, _)| *p == pos)?.1;
            // ponytail: travel unit taken as 0.01 mm (`82 06` answers 10 µm on a HERO 84 HE); read it if a model differs.
            Some((vk, u16::from_be_bytes([e[2], e[3]])))
        })
        .collect()
}

// --- MCHOSE glw --------------------------------------------------------------------------------

/// A `glw` request with the report id (0) in front: `55 cmd 00 sum size off_lo off_hi 00 data`.
fn glw_packet(cmd: u8, offset: u16, size: u8, data: &[u8]) -> Vec<u8> {
    let mut b = alloc::vec![0u8; 65];
    let [lo, hi] = offset.to_le_bytes();
    b[1..9].copy_from_slice(&[0x55, cmd, 0, 0, size, lo, hi, 0]);
    b[9..9 + data.len()].copy_from_slice(data);
    b[4] = b[5..9 + data.len()].iter().fold(0u8, |s, &v| s.wrapping_add(v));
    b
}

/// HID usage -> virtual-key code (the keys a game binds).
fn usage_vk(u: u8) -> Option<u8> {
    Some(match u {
        0x04..=0x1D => b'A' + (u - 0x04),
        0x1E..=0x26 => b'1' + (u - 0x1E),
        0x27 => b'0',
        0x3A..=0x45 => 0x70 + (u - 0x3A),
        _ => {
            const OTHER: [(u8, u8); 27] = [
                (0x28, 0x0D), (0x29, 0x1B), (0x2A, 0x08), (0x2B, 0x09), (0x2C, 0x20), (0x2D, 0xBD), (0x2E, 0xBB),
                (0x2F, 0xDB), (0x30, 0xDD), (0x31, 0xDC), (0x33, 0xBA), (0x34, 0xDE), (0x35, 0xC0), (0x36, 0xBC),
                (0x37, 0xBE), (0x38, 0xBF), (0x39, 0x14), (0x46, 0x2C), (0x49, 0x2D), (0x4A, 0x24), (0x4B, 0x21),
                (0x4C, 0x2E), (0x4D, 0x23), (0x4E, 0x22), (0x4F, 0x27), (0x50, 0x25), (0x51, 0x28),
            ];
            return if u == 0x52 { Some(0x26) } else { OTHER.iter().find(|(a, _)| *a == u).map(|p| p.1) };
        }
    })
}

/// A depth-stream report: (vk, travel in 0.01 mm).
fn glw_travel(r: &[u8]) -> Option<(u8, u16)> {
    if r.len() < 20 || r[0] != 0xA0 || r[1] != 0x10 {
        return None;
    }
    // The key as its factory code: 10 mods usage. A modifier alone has usage 0.
    const MODS: [u8; 8] = [0xA2, 0xA0, 0xA4, 0x5B, 0xA3, 0xA1, 0xA5, 0x5C];
    let vk = match r[3] {
        0 => MODS[r[2].trailing_zeros().min(7) as usize],
        u => usage_vk(u)?,
    };
    // The travel field can freeze on fast releases: a key the firmware says is let go (FF) is at 0.
    Some((vk, if r[9] == 0xFF { 0 } else { u16::from_be_bytes([r[6], r[7]]) }))
}

/// Where turning the MCHOSE depth stream on is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Glw {
    BaseInfo,
    Func(u8),
    Write(u8),
    Streaming,
}

// --- The device ----------------------------------------------------------------------------------

enum Io {
    Fd(i32),
    Win(Box<winhid::Handle>),
}

struct Dev {
    io: Io,
    kind: Kind,
    name: &'static str,
    glw: Glw,
    profile: u16,
    func: [u8; 64],
    /// When the last request went out, and how often it went.
    sent_ms: u64,
    tries: u32,
    /// When travel last came in.
    heard_ms: u64,
    /// MCHOSE depth reports so far.
    samples: u32,
}

impl Dev {
    fn send(&mut self, buf: &[u8]) -> bool {
        match &mut self.io {
            Io::Fd(fd) => crate::native::os::write(*fd, buf) == buf.len() as isize,
            Io::Win(h) => h.send(buf),
        }
    }

    /// The next input report without its report id; Ok(None) when none is waiting.
    fn recv(&mut self) -> Result<Option<Vec<u8>>, ()> {
        let mut buf = [0u8; 80];
        let (n, windows) = match &mut self.io {
            Io::Fd(fd) => match crate::native::os::read(*fd, &mut buf) {
                -11 => return Ok(None),
                n if n <= 0 => return Err(()),
                n => (n as usize, false),
            },
            Io::Win(h) => match h.recv(&mut buf)? {
                None => return Ok(None),
                Some(n) => (n, true),
            },
        };
        // Windows always puts the report id in front; hidraw only for numbered reports (Aula).
        let skip = usize::from(windows || self.kind == Kind::Aula);
        Ok(Some(buf[skip.min(n)..n].to_vec()))
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        if self.kind == Kind::Aula {
            self.send(&aula_packet(&[0x98, 2, 0, 1, 0, 0, 0], &[]));
        }
        if let Io::Fd(fd) = self.io {
            crate::native::os::close(fd);
        }
    }
}

struct State {
    dev: Option<Dev>,
    next_try_ms: u64,
    watch_ms: u64,
    note: String,
    /// The MCHOSE enable failed: not tried again this session (it writes flash).
    glw_failed: bool,
}

static STATE: Lock<State> = Lock::new(State { dev: None, next_try_ms: 0, watch_ms: 0, note: String::new(), glw_failed: false });

/// One step: opens the keyboard (every 5 s until one answers), keeps its stream going and takes the
/// travel it sent. `keys`: the keys whose travel is wanted (Aula streams at most 28); empty = off.
/// `log` gets a line when what is going on changes.
pub fn poll(now: u64, keys: &[u16], log: &mut dyn FnMut(&str)) {
    let mut s = STATE.lock();
    let note = |s: &mut State, log: &mut dyn FnMut(&str), l: String| {
        if s.note != l {
            log(&l);
            s.note = l;
        }
    };
    if keys.is_empty() {
        if s.dev.take().is_some() {
            note(&mut s, log, String::from("HE keyboard: closed (no analog_actions)"));
        }
        ON.store(false, Ordering::Relaxed);
        return;
    }
    if s.dev.is_none() {
        if now < s.next_try_ms {
            return;
        }
        s.next_try_ms = now + 5_000;
        match open(s.glw_failed) {
            Ok(d) => {
                let l = alloc::format!("HE keyboard: {} opened ({})", d.name, if matches!(d.io, Io::Fd(_)) { "hidraw" } else { "Windows HID" });
                note(&mut s, log, l);
                for h in &HEARD {
                    h.store(false, Ordering::Relaxed);
                }
                s.dev = Some(d);
                s.watch_ms = 0;
            }
            Err(e) => {
                note(&mut s, log, alloc::format!("HE keyboard: {e}"));
                return;
            }
        }
    }
    let Some(d) = s.dev.as_mut() else { return };
    let mut failed: Option<String> = None;
    // Take everything waiting.
    for _ in 0..256 {
        let r = match d.recv() {
            Ok(Some(r)) => r,
            Ok(None) => break,
            Err(()) => {
                failed = Some(String::from("gone (unplugged?)"));
                break;
            }
        };
        match d.kind {
            Kind::Aula => {
                for (vk, t) in aula_travel(&r) {
                    store(vk, t);
                    d.heard_ms = now;
                }
            }
            Kind::Mchose => {
                if r.first() == Some(&0xA0) {
                    // The first few depth reports go into the log as they came (finding out a model).
                    if d.samples < 5 {
                        let hex: String = r.iter().take(24).map(|b| alloc::format!("{b:02x} ")).collect();
                        let key = glw_travel(&r).map(|(vk, t)| alloc::format!("vk {vk:#04x} {}.{:02} mm", t / 100, t % 100));
                        log(&alloc::format!("HE keyboard: depth report {}: {}", hex.trim_end(), key.as_deref().unwrap_or("key not known")));
                    }
                    d.samples += 1;
                }
                if let Some((vk, t)) = glw_travel(&r) {
                    store(vk, t);
                    d.heard_ms = now;
                } else {
                    let before = d.glw;
                    if let Err(e) = glw_reply(d, &r) {
                        failed = Some(e);
                        break;
                    }
                    if d.glw != before {
                        log(&alloc::format!("HE keyboard: {:?} done, profile {}", before, d.profile));
                    }
                }
            }
        }
    }
    // Keep it going.
    if failed.is_none() {
        match d.kind {
            Kind::Aula => {
                // Start again after a second of silence; the watch list every 100 ms (as the web driver).
                let silent = d.heard_ms == 0 || now.saturating_sub(d.heard_ms) > 1_000;
                if silent && (d.sent_ms == 0 || now.saturating_sub(d.sent_ms) > 1_000) {
                    d.sent_ms = now;
                    d.send(&aula_packet(&[0x98, 0, 0, 1, 0, 0, 0], &[]));
                }
                if now.saturating_sub(s.watch_ms) >= 100 {
                    let pos: Vec<u8> = keys
                        .iter()
                        .filter_map(|&k| AULA_KEYS.iter().find(|(_, vk)| u16::from(*vk) == k))
                        .take(28)
                        .flat_map(|(p, _)| p.to_be_bytes())
                        .collect();
                    let Some(d) = s.dev.as_mut() else { return };
                    d.send(&aula_packet(&[0x98, 1, 0, 1, 0, pos.len() as u8], &pos));
                    s.watch_ms = now;
                }
            }
            Kind::Mchose if d.glw != Glw::Streaming => {
                if d.tries == 0 || now.saturating_sub(d.sent_ms) > 500 {
                    if d.tries >= 3 {
                        failed = Some(alloc::format!("no answer to the depth stream request ({:?})", d.glw));
                    } else {
                        d.tries += 1;
                        d.sent_ms = now;
                        let pkt = glw_request(d);
                        d.send(&pkt);
                    }
                }
            }
            Kind::Mchose => {}
        }
    }
    let streaming = s.dev.as_ref().is_some_and(|d| match d.kind {
        Kind::Aula => now.saturating_sub(d.heard_ms) < 1_000,
        Kind::Mchose => d.glw == Glw::Streaming,
    });
    ON.store(streaming && failed.is_none(), Ordering::Relaxed);
    if let Some(e) = failed {
        if s.dev.as_ref().is_some_and(|d| d.kind == Kind::Mchose && d.glw != Glw::Streaming) {
            s.glw_failed = true;
        }
        s.dev = None;
        note(&mut s, log, alloc::format!("HE keyboard: {e}; key travel off"));
    } else if streaming {
        let l = alloc::format!("HE keyboard: key travel streaming");
        note(&mut s, log, l);
    }
}

/// The request for the step the MCHOSE enable is at.
fn glw_request(d: &Dev) -> Vec<u8> {
    let at = 64 * d.profile;
    match d.glw {
        Glw::BaseInfo => glw_packet(0x04, 0, 56, &[]),
        Glw::Func(i) => glw_packet(0x05, at + 8 * u16::from(i), 56, &[]),
        Glw::Write(i) => {
            let from = 8 * usize::from(i);
            glw_packet(0x06, at + from as u16, 56, &d.func[from..from + 56])
        }
        Glw::Streaming => Vec::new(),
    }
}

/// A reply to the enable's requests: moves it on.
fn glw_reply(d: &mut Dev, r: &[u8]) -> Result<(), String> {
    if r.len() < 64 || !matches!(r[0], 0xAA | 0xAB) || d.glw == Glw::Streaming {
        return Ok(());
    }
    let req = glw_request(d);
    // Same command and offset as the request.
    if r[1] != req[2] || r[5..7] != req[6..8] {
        return Ok(());
    }
    if r[0] == 0xAB {
        return Err(alloc::format!("the keyboard refused {:?}", d.glw));
    }
    let data = &r[8..64];
    d.glw = match d.glw {
        Glw::BaseInfo => {
            let (pos, len) = (data[0], data[1]);
            let p = if pos < len.clamp(1, 4) { data[2 + usize::from(pos)] } else { data[2] };
            d.profile = u16::from(p.min(3));
            Glw::Func(0)
        }
        Glw::Func(0) => {
            d.func[..56].copy_from_slice(data);
            Glw::Func(1)
        }
        Glw::Func(_) => {
            d.func[8..64].copy_from_slice(data);
            // Without the AA BB marker the firmware loads its defaults at boot: never write that.
            if d.func[2..4] != [0xAA, 0xBB] {
                return Err(String::from("FuncConfig has no AA BB marker; nothing written"));
            }
            d.func[7] |= 0x08;
            Glw::Write(0)
        }
        Glw::Write(0) => Glw::Write(1),
        Glw::Write(_) | Glw::Streaming => Glw::Streaming,
    };
    d.tries = 0;
    Ok(())
}

// --- Finding it ----------------------------------------------------------------------------------

static WINE_VERSION: crate::win::Lazy = crate::win::Lazy::new("ntdll.dll", "wine_get_version");

fn open(no_mchose: bool) -> Result<Dev, String> {
    let wanted = |vid: u16, pid: u16| BOARDS.iter().find(|b| b.0 == vid && b.1 == pid && !(no_mchose && b.2 == Kind::Mchose));
    let dev = |io: Io, b: &(u16, u16, Kind, &'static str)| Dev {
        io,
        kind: b.2,
        name: b.3,
        glw: Glw::BaseInfo,
        profile: 0,
        func: [0; 64],
        sent_ms: 0,
        tries: 0,
        heard_ms: 0,
        samples: 0,
    };
    // Linux underneath (PengVIn, Wine, Proton): hidraw.
    if crate::native::on() || cfg!(test) || WINE_VERSION.get() != 0 {
        let mut denied = None;
        for n in 0..64 {
            let sys = alloc::format!("/sys/class/hidraw/hidraw{n}/device/");
            let Some(uevent) = read_small(&alloc::format!("{sys}uevent")) else { continue };
            let Some((vid, pid)) = hid_id(&uevent) else { continue };
            let Some(b) = wanted(vid, pid) else { continue };
            let desc = read_small(&alloc::format!("{sys}report_descriptor")).unwrap_or_default();
            if !descriptor_has_usage(&desc, b.2.usage()) {
                continue;
            }
            let path = alloc::format!("/dev/hidraw{n}");
            // O_RDWR | O_NONBLOCK | O_CLOEXEC.
            match crate::native::os::open(&cstring(&path), 0x80802) {
                fd if fd >= 0 => return Ok(dev(Io::Fd(fd), b)),
                -13 => denied = Some(path),
                _ => {}
            }
        }
        return Err(match denied {
            Some(p) => alloc::format!("{p} found but not readable (add the udev rule from the README)"),
            None => String::from("no supported Hall-effect keyboard found"),
        });
    }
    winhid::find(|vid, pid, page, usage| wanted(vid, pid).filter(|b| b.2.usage() == (page, usage)).is_some())
        .and_then(|(h, vid, pid)| wanted(vid, pid).map(|b| dev(Io::Win(h), b)))
        .ok_or_else(|| String::from("no supported Hall-effect keyboard found"))
}

fn cstring(s: &str) -> alloc::ffi::CString {
    alloc::ffi::CString::new(s).unwrap_or_default()
}

fn read_small(path: &str) -> Option<Vec<u8>> {
    let fd = crate::native::os::open(&cstring(path), 0x80000);
    if fd < 0 {
        return None;
    }
    let mut buf = alloc::vec![0u8; 4096];
    let n = crate::native::os::read(fd, &mut buf);
    crate::native::os::close(fd);
    buf.truncate(n.max(0) as usize);
    Some(buf)
}

/// `HID_ID=0003:0000372E:0000103E` in a uevent -> (vendor, product).
fn hid_id(uevent: &[u8]) -> Option<(u16, u16)> {
    let text = core::str::from_utf8(uevent).ok()?;
    let id = text.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
    let mut parts = id.split(':').skip(1);
    let mut hex = || u32::from_str_radix(parts.next()?, 16).ok().map(|v| v as u16);
    Some((hex()?, hex()?))
}

/// Whether a report descriptor opens with the top-level collection (usage page, usage).
fn descriptor_has_usage(desc: &[u8], (page, usage): (u16, u16)) -> bool {
    let [lo, hi] = page.to_le_bytes();
    let head: &[u8] = if hi == 0 { &[0x05, lo] } else { &[0x06, lo, hi] };
    desc.starts_with(head) && desc.get(head.len()..head.len() + 2) == Some(&[0x09, usage as u8])
}

/// Windows: the HID device interface, read and written with overlapped I/O so a step never waits.
mod winhid {
    use super::Box;
    use crate::win::{self, Lazy};

    static LOAD_LIBRARY_W: Lazy = Lazy::new("kernel32.dll", "LoadLibraryW");
    static CREATE_EVENT_W: Lazy = Lazy::new("kernel32.dll", "CreateEventW");
    static GET_OVERLAPPED_RESULT: Lazy = Lazy::new("kernel32.dll", "GetOverlappedResult");
    static CANCEL_IO_EX: Lazy = Lazy::new("kernel32.dll", "CancelIoEx");
    static GET_LAST_ERROR: Lazy = Lazy::new("kernel32.dll", "GetLastError");

    const ERROR_IO_INCOMPLETE: u32 = 996;
    const ERROR_IO_PENDING: u32 = 997;

    #[repr(C)]
    #[derive(Default)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: usize,
    }

    pub struct Handle {
        h: usize,
        in_len: usize,
        out_len: usize,
        read: Overlapped,
        read_buf: [u8; 80],
        reading: bool,
        write: Overlapped,
        write_buf: [u8; 80],
        writing: bool,
    }

    /// A function of a library, loaded if it isn't yet.
    fn function(lib: &str, name: &str) -> usize {
        let f = LOAD_LIBRARY_W.get();
        if f == 0 {
            return 0;
        }
        let wide: alloc::vec::Vec<u16> = lib.encode_utf16().chain(Some(0)).collect();
        // SAFETY: LoadLibraryW's documented signature; then the loaded module's export table.
        unsafe {
            let m = core::mem::transmute::<usize, extern "system" fn(*const u16) -> usize>(f)(wide.as_ptr());
            if m == 0 { 0 } else { win::exported(m, name) }
        }
    }

    fn last_error() -> u32 {
        let f = GET_LAST_ERROR.get();
        // SAFETY: GetLastError's documented signature.
        if f == 0 { 0 } else { unsafe { core::mem::transmute::<usize, extern "system" fn() -> u32>(f)() } }
    }

    /// The first HID interface `want(vendor, product, usage page, usage)` takes, opened.
    pub fn find(want: impl Fn(u16, u16, u16, u16) -> bool) -> Option<(Box<Handle>, u16, u16)> {
        type Size = extern "system" fn(*mut u32, *const u8, usize, u32) -> u32;
        type List = extern "system" fn(*const u8, usize, *mut u16, u32, u32) -> u32;
        let (size, list) = (function("cfgmgr32.dll", "CM_Get_Device_Interface_List_SizeW"), function("cfgmgr32.dll", "CM_Get_Device_Interface_ListW"));
        let (attrs, pre, free, caps) = (
            function("hid.dll", "HidD_GetAttributes"),
            function("hid.dll", "HidD_GetPreparsedData"),
            function("hid.dll", "HidD_FreePreparsedData"),
            function("hid.dll", "HidP_GetCaps"),
        );
        let (create, close, event) = (win::CREATE_FILE_W.get(), win::CLOSE_HANDLE.get(), CREATE_EVENT_W.get());
        if [size, list, attrs, pre, free, caps, create, close, event].contains(&0) {
            return None;
        }
        // GUID_DEVINTERFACE_HID {4D1E55B2-F16F-11CF-88CB-001111000030}.
        const GUID: [u8; 16] = [0xB2, 0x55, 0x1E, 0x4D, 0x6F, 0xF1, 0xCF, 0x11, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30];
        // SAFETY: the documented signatures of cfgmgr32, kernel32 and hid.dll; buffers are ours.
        unsafe {
            let mut len = 0u32;
            if core::mem::transmute::<usize, Size>(size)(&mut len, GUID.as_ptr(), 0, 0) != 0 || len == 0 {
                return None;
            }
            let mut paths = alloc::vec![0u16; len as usize];
            if core::mem::transmute::<usize, List>(list)(GUID.as_ptr(), 0, paths.as_mut_ptr(), len, 0) != 0 {
                return None;
            }
            for path in paths.split(|&c| c == 0).filter(|p| !p.is_empty()) {
                let z: alloc::vec::Vec<u16> = path.iter().copied().chain(Some(0)).collect();
                // GENERIC_READ | GENERIC_WRITE, shared, OPEN_EXISTING, FILE_FLAG_OVERLAPPED. The
                // system's own keyboard collections refuse: skipped.
                let h = core::mem::transmute::<usize, extern "system" fn(*const u16, u32, u32, usize, u32, u32, usize) -> usize>(create)(
                    z.as_ptr(),
                    0xC000_0000,
                    3,
                    0,
                    3,
                    0x4000_0000,
                    0,
                );
                if h == 0 || h == usize::MAX {
                    continue;
                }
                // HIDD_ATTRIBUTES: size, vendor, product, version.
                let mut a = [12u32, 0, 0];
                let mut c = [0u16; 32];
                let mut pp = 0usize;
                let ok = core::mem::transmute::<usize, extern "system" fn(usize, *mut u32) -> u8>(attrs)(h, a.as_mut_ptr()) != 0
                    && core::mem::transmute::<usize, extern "system" fn(usize, *mut usize) -> u8>(pre)(h, &mut pp) != 0;
                if ok {
                    let got = core::mem::transmute::<usize, extern "system" fn(usize, *mut u16) -> u32>(caps)(pp, c.as_mut_ptr());
                    core::mem::transmute::<usize, extern "system" fn(usize) -> u8>(free)(pp);
                    let (vid, pid) = (a[1] as u16, (a[1] >> 16) as u16);
                    // HIDP_CAPS: usage, usage page, input / output report lengths.
                    if got == 0x0011_0000 && want(vid, pid, c[1], c[0]) && c[2] as usize <= 80 && c[3] as usize <= 80 {
                        let mk = || core::mem::transmute::<usize, extern "system" fn(usize, i32, i32, usize) -> usize>(event)(0, 1, 0, 0);
                        let mut handle = Box::new(Handle {
                            h,
                            in_len: c[2] as usize,
                            out_len: c[3] as usize,
                            read: Overlapped::default(),
                            read_buf: [0; 80],
                            reading: false,
                            write: Overlapped::default(),
                            write_buf: [0; 80],
                            writing: false,
                        });
                        handle.read.event = mk();
                        handle.write.event = mk();
                        return Some((handle, vid, pid));
                    }
                }
                core::mem::transmute::<usize, extern "system" fn(usize) -> i32>(close)(h);
            }
        }
        None
    }

    impl Handle {
        /// Whether `ov`'s transfer is done: Ok(Some(bytes)), Ok(None) still going, Err failed.
        fn done(&mut self, write: bool) -> Result<Option<usize>, ()> {
            let f = GET_OVERLAPPED_RESULT.get();
            let mut n = 0u32;
            let ov = if write { &mut self.write } else { &mut self.read };
            // SAFETY: GetOverlappedResult's documented signature, on our own OVERLAPPED; no wait.
            let ok = f != 0 && unsafe { core::mem::transmute::<usize, extern "system" fn(usize, *mut Overlapped, *mut u32, i32) -> i32>(f)(self.h, ov, &mut n, 0) } != 0;
            match (ok, last_error()) {
                (true, _) => Ok(Some(n as usize)),
                (false, ERROR_IO_INCOMPLETE) => Ok(None),
                _ => Err(()),
            }
        }

        /// The next input report (report id in front) into `out`: Ok(Some(len)), Ok(None) none yet.
        pub fn recv(&mut self, out: &mut [u8; 80]) -> Result<Option<usize>, ()> {
            if !self.reading {
                let f = win::READ_FILE.get();
                // SAFETY: ReadFile's documented signature; the buffer and OVERLAPPED live in the boxed handle until done.
                let ok = unsafe {
                    core::mem::transmute::<usize, extern "system" fn(usize, *mut u8, u32, *mut u32, *mut Overlapped) -> i32>(f)(
                        self.h,
                        self.read_buf.as_mut_ptr(),
                        self.in_len as u32,
                        core::ptr::null_mut(),
                        &mut self.read,
                    )
                };
                if ok == 0 && last_error() != ERROR_IO_PENDING {
                    return Err(());
                }
                self.reading = true;
            }
            match self.done(false)? {
                None => Ok(None),
                Some(n) => {
                    self.reading = false;
                    let n = n.min(80);
                    out[..n].copy_from_slice(&self.read_buf[..n]);
                    Ok(Some(n))
                }
            }
        }

        /// Sends an output report (report id in front), padded to the device's length; false while
        /// the last one is still going out.
        pub fn send(&mut self, buf: &[u8]) -> bool {
            if self.writing {
                match self.done(true) {
                    Ok(None) => return false,
                    _ => self.writing = false,
                }
            }
            let n = buf.len().min(self.out_len);
            self.write_buf = [0; 80];
            self.write_buf[..n].copy_from_slice(&buf[..n]);
            let f = win::WRITE_FILE.get();
            // SAFETY: WriteFile's documented signature; the buffer and OVERLAPPED live in the boxed handle until done.
            let ok = unsafe {
                core::mem::transmute::<usize, extern "system" fn(usize, *const u8, u32, *mut u32, *mut Overlapped) -> i32>(f)(
                    self.h,
                    self.write_buf.as_ptr(),
                    self.out_len as u32,
                    core::ptr::null_mut(),
                    &mut self.write,
                )
            };
            self.writing = ok != 0 || last_error() == ERROR_IO_PENDING;
            self.writing
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            let (cancel, close, f) = (CANCEL_IO_EX.get(), win::CLOSE_HANDLE.get(), GET_OVERLAPPED_RESULT.get());
            // SAFETY: documented signatures; the transfers are cancelled and waited for before the
            // buffers go.
            unsafe {
                for (busy, ov) in [(self.reading, &mut self.read as *mut Overlapped), (self.writing, &mut self.write as *mut Overlapped)] {
                    if busy && cancel != 0 && f != 0 {
                        core::mem::transmute::<usize, extern "system" fn(usize, *mut Overlapped) -> i32>(cancel)(self.h, ov);
                        let mut n = 0u32;
                        core::mem::transmute::<usize, extern "system" fn(usize, *mut Overlapped, *mut u32, i32) -> i32>(f)(self.h, ov, &mut n, 1);
                    }
                }
                if close != 0 {
                    let c = core::mem::transmute::<usize, extern "system" fn(usize) -> i32>(close);
                    for h in [self.read.event, self.write.event, self.h] {
                        if h != 0 {
                            c(h);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aula_packet_checksum() {
        // The live travel start, as the web driver sends it.
        let p = aula_packet(&[0x98, 0, 0, 1, 0, 0, 0], &[]);
        assert_eq!((p.len(), p[0], p[1]), (64, 9, 0x98));
        assert_eq!((9 + p[1..63].iter().map(|&v| u32::from(v)).sum::<u32>() + u32::from(p[63])) % 256, 255);
    }

    #[test]
    fn aula_live_report() {
        // W at 1.23 mm (pressed), S at 0, an unknown position.
        let mut p = [0u8; 63];
        p[..6].copy_from_slice(&[0x98, 1, 0, 1, 0, 18]);
        p[6..24].copy_from_slice(&[0, 30, 0, 123, 0x80, 5, 0, 44, 0, 0, 0, 7, 0, 200, 0, 9, 0, 0]);
        assert_eq!(aula_travel(&p), [(b'W', 123), (b'S', 0)]);
        assert!(aula_travel(&[0x82; 63]).is_empty());
    }

    #[test]
    fn glw_request_checksum() {
        // Firmware info read from the protocol notes: 55 03 00 38 38 00 00 00.
        assert_eq!(glw_packet(0x03, 0, 56, &[])[..9], [0, 0x55, 0x03, 0, 0x38, 0x38, 0, 0, 0]);
        let w = glw_packet(0x06, 64, 2, &[1, 2]);
        assert_eq!(w[4], (2 + 64 + 1 + 2) as u8);
    }

    #[test]
    fn glw_depth_report() {
        let mut r = [0u8; 64];
        r[..20].copy_from_slice(&[0xA0, 0x10, 0x00, 0x1A, 0, 0, 0x00, 0xC8, 0xDD, 1, 0xFF, 0, 0, 0, 1, 0x55, 0x03, 0xE8, 0x01, 0x90]);
        // W (usage 0x1A) at 2.00 mm, pressed.
        assert_eq!(glw_travel(&r), Some((b'W', 200)));
        // Let go (FF): 0 whatever the frozen travel says.
        r[9] = 0xFF;
        assert_eq!(glw_travel(&r), Some((b'W', 0)));
        // LShift alone: modifier bit 1, usage 0.
        r[2..4].copy_from_slice(&[0x02, 0]);
        assert_eq!(glw_travel(&r).map(|t| t.0), Some(0xA0));
    }

    #[test]
    fn descriptors_and_ids() {
        assert!(descriptor_has_usage(&[0x06, 0x60, 0xFF, 0x09, 0x61, 0xA1], (0xFF60, 0x61)));
        assert!(descriptor_has_usage(&[0x05, 0x01, 0x09, 0x00, 0xA1], (0x0001, 0)));
        assert!(!descriptor_has_usage(&[0x05, 0x01, 0x09, 0x06, 0xA1], (0x0001, 0)));
        assert_eq!(hid_id(b"DRIVER=hid-generic\nHID_ID=0003:0000372E:0000103E\n"), Some((0x372E, 0x103E)));
    }

    /// On a real keyboard (Linux, hidraw access): `cargo test -p truekeys-host he::tests::live -- --ignored --nocapture`,
    /// then press W slowly within 20 s.
    #[test]
    #[ignore]
    fn live() {
        extern crate std;
        let start = std::time::Instant::now();
        let (mut max, mut last) = (0.0f32, 0.0f32);
        while start.elapsed().as_millis() < 20_000 {
            poll(start.elapsed().as_millis() as u64 + 1, &[u16::from(b'W'), u16::from(b'A')], &mut |l| std::println!("{l}"));
            if let Some(mm) = travel_mm(u16::from(b'W')) {
                if (mm - last).abs() > 0.3 {
                    std::println!("W {mm:.2} mm");
                    last = mm;
                }
                max = max.max(mm);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        poll(0, &[], &mut |l| std::println!("{l}"));
        assert!(max > 1.0, "W never went past 1 mm");
    }

    #[test]
    fn usages() {
        assert_eq!([0x04, 0x1D, 0x1E, 0x27, 0x2C, 0x52, 0x3A].map(usage_vk), [Some(b'A'), Some(b'Z'), Some(b'1'), Some(b'0'), Some(0x20), Some(0x26), Some(0x70)]);
    }
}
