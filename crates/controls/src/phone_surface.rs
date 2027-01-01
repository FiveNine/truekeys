//! Native 023 phone screen. All gameplay controls are still owned by TrueKeys.
//! This file adapts JF PC Native Controls v1.6.0's phone UI observations,
//! hit-testing and empty overlay drawing (jfmmm, GPL-3.0-or-later), with
//! a different input/state model and the existing TrueKeys host interface.
//! See THIRD-PARTY.md. No separate update loop, pad or raw input handler.

#[cfg(not(test))]
use crate::camera::pending_phone_motion;
#[cfg(not(test))]
use crate::menu::bounds as ui_bounds;
#[cfg(not(test))]
use crate::peek::{obj, ptr, r16, r32, r64, r8, rf32};
#[cfg(test)]
#[path = "phone_fixture.rs"]
mod fixture;
#[cfg(test)]
use fixture::{
    now_ms, obj, pending_phone_motion, ptr, r16, r32, r64, r8, rf32, ui_bounds, ui_entry,
};
#[cfg(not(test))]
#[inline]
fn ui_entry(base: usize, rva: usize) -> usize {
    base + rva
}
use crate::phone_layout::{
    centre, outside, rectangle_ok, At, Candidate, Choice, Focus, Link, Plane, Recent, Rect, RECENT,
};
use crate::phone_touch::{Display, Hit, Output, Pointer};
#[path = "phone_amount.rs"]
mod amount;
#[path = "phone_back.rs"]
mod back;
#[path = "phone_groups.rs"]
mod groups;
#[path = "phone_roll.rs"]
pub(crate) mod roll;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use core::{ffi::c_void, mem::transmute};
use host::lock::Lock;
#[cfg(not(test))]
use host::sys::now_ms;
use truekeys_host as host;

static READY: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static READER: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static LINK: Lock<Link> = Lock::new(Link::new());
static FOCUS: Lock<Recent> = Lock::new(Recent::new());
static PAINTING: AtomicUsize = AtomicUsize::new(0);
static WAS_EMPTY: AtomicBool = AtomicBool::new(false);
static VIEWS: AtomicU32 = AtomicU32::new(0);
static DRAWS: AtomicU32 = AtomicU32::new(0);
static LATE_PAINTS: AtomicU32 = AtomicU32::new(0);
static POINTS: AtomicU32 = AtomicU32::new(0);
static BLANK: AtomicU32 = AtomicU32::new(0);
static BACKS: AtomicU32 = AtomicU32::new(0);
static TAPS: AtomicU32 = AtomicU32::new(0);
static DRAGS: AtomicU32 = AtomicU32::new(0);
static OPENS: AtomicU32 = AtomicU32::new(0);
static ARMED_AT: AtomicU32 = AtomicU32::new(0);
static FIRST_DRAW: AtomicU32 = AtomicU32::new(u32::MAX);
static PASSES: AtomicU32 = AtomicU32::new(0);
static PHONE_KEY: AtomicU32 = AtomicU32::new(0);
static KEY_TO_PAINT: AtomicU32 = AtomicU32::new(u32::MAX);
static KEY_TO_PLANE: AtomicU32 = AtomicU32::new(u32::MAX);
static KEY_TO_HUD: AtomicU32 = AtomicU32::new(u32::MAX);
static KEY_TO_CALL: AtomicU32 = AtomicU32::new(u32::MAX);
static KEY_TO_BROWSE: AtomicU32 = AtomicU32::new(u32::MAX);
static KEY_TO_ACCEPT: AtomicU32 = AtomicU32::new(u32::MAX);
static GRID: AtomicBool = AtomicBool::new(false);

pub fn trace_context(now: u64, call: bool, menu: bool) {
    if call {
        elapsed(&KEY_TO_CALL, now);
    } else if KEY_TO_CALL.load(Ordering::Relaxed) != u32::MAX {
        elapsed(&KEY_TO_BROWSE, now);
    }
    if menu {
        elapsed(&KEY_TO_ACCEPT, now);
    }
}

// Measure the opening once per actual phone-key edge, not on a controller
// or page transition. No key code or coordinate is logged.
pub fn pressed(now: u64) {
    if !ARMED.load(Ordering::Acquire) && READY.load(Ordering::Acquire) {
        KEY_TO_PAINT.store(u32::MAX, Ordering::Relaxed);
        for stat in [
            &KEY_TO_PLANE,
            &KEY_TO_HUD,
            &KEY_TO_CALL,
            &KEY_TO_BROWSE,
            &KEY_TO_ACCEPT,
        ] {
            stat.store(u32::MAX, Ordering::Relaxed);
        }
        PHONE_KEY.store(now as u32, Ordering::Release);
    }
}

fn elapsed(stage: &AtomicU32, now: u64) {
    let start = PHONE_KEY.load(Ordering::Acquire);
    let ms = (now as u32).wrapping_sub(start);
    if start != 0 && ms < 4000 {
        let _ = stage.compare_exchange(u32::MAX, ms, Ordering::Relaxed, Ordering::Relaxed);
    }
}

struct Profile {
    us: core::sync::atomic::AtomicU64,
    times: AtomicU32,
    peak: AtomicU32,
}
impl Profile {
    const fn new() -> Self {
        Self {
            us: core::sync::atomic::AtomicU64::new(0),
            times: AtomicU32::new(0),
            peak: AtomicU32::new(0),
        }
    }
    fn begin(&self) -> Timer<'_> {
        Timer(self, host::sys::now_us())
    }
    fn average(&self) -> u64 {
        self.us.load(Ordering::Relaxed) / u64::from(self.times.load(Ordering::Relaxed).max(1))
    }
}
struct Timer<'a>(&'a Profile, u64);
impl Drop for Timer<'_> {
    fn drop(&mut self) {
        let us = host::sys::now_us()
            .saturating_sub(self.1)
            .min(u32::MAX as u64);
        self.0.us.fetch_add(us, Ordering::Relaxed);
        self.0.times.fetch_add(1, Ordering::Relaxed);
        self.0.peak.fetch_max(us as u32, Ordering::Relaxed);
    }
}
static MEASURING: Profile = Profile::new();
static POINTING: Profile = Profile::new();
static COLD_COUNT: AtomicU32 = AtomicU32::new(0);
static ID_CHANGES: AtomicU32 = AtomicU32::new(0);

pub fn status() -> alloc::string::String {
    let n = |v: &AtomicU32| v.load(Ordering::Relaxed);
    #[cfg(not(test))]
    let device = (
        crate::camera::raw_events(),
        crate::camera::ABSOLUTE.load(Ordering::Relaxed),
    );
    #[cfg(test)]
    let device = (0, 0);
    alloc::format!(
        "phone_ui={} views={} draw={} focused={} blank={} taps={} drags={} grouped={} armed={} opens={} delay={} passes={} cold={} ids={} raw={} abs={} late={} tablet={} swipes={} key_hud={} key_draw={} measure_us={}/{} point_us={}/{} tries={} call_ms={}/{} menu_ms={} grid={} back_frames={} plane_ms={} contacts={} mapped={} {}",
        READY.load(Ordering::Acquire) as u8,
        n(&VIEWS),
        n(&DRAWS),
        n(&POINTS),
        n(&BLANK),
        n(&TAPS),
        n(&DRAGS),
        n(&groups::SELECTS),
        ARMED.load(Ordering::Relaxed) as u8, n(&OPENS), n(&FIRST_DRAW) as i32,
        n(&PASSES), n(&COLD_COUNT), n(&ID_CHANGES),
        device.0, device.1, n(&LATE_PAINTS), n(&crate::phone_absolute::STEPS), n(&crate::phone_absolute::PRESSED),
        n(&KEY_TO_HUD) as i32,n(&KEY_TO_PAINT) as i32,MEASURING.average(),n(&MEASURING.peak),
        POINTING.average(), n(&POINTING.peak), n(&POINTING.times),
        n(&KEY_TO_CALL) as i32,n(&KEY_TO_BROWSE) as i32,n(&KEY_TO_ACCEPT) as i32,
        GRID.load(Ordering::Relaxed) as u8, n(&BACKS),n(&KEY_TO_PLANE) as i32, n(&crate::phone_absolute::CONTACTS), n(&crate::phone_absolute::MAPPED), roll::status()
    )
}

#[cfg(test)]
fn sample(armed: bool, now: u64) -> Option<Display> {
    sample_page(armed, now, false)
}

pub fn sample_page(armed: bool, now: u64, reader: bool) -> Option<Display> {
    if !READY.load(Ordering::Acquire) {
        return None;
    }
    if !armed {
        if ARMED.swap(false, Ordering::AcqRel) {
            let mut link = LINK.lock();
            link.publish(now, None);
            link.parked = None;
            link.rise = None;
            GRID.store(false, Ordering::Relaxed);
            link.lost();
            drop(link);
            // Native can reuse the whole launcher grid yet silently select
            // its first app on reopen. Never let a focus event from the old
            // phone session position the new dot or acknowledge a new tap.
            FOCUS.lock().reset_grid(false);
        }
        return None;
    }
    READER.store(reader, Ordering::Release);
    if !ARMED.load(Ordering::Acquire) {
        OPENS.fetch_add(1, Ordering::Relaxed);
        ARMED_AT.store(now as u32, Ordering::Relaxed);
        elapsed(&KEY_TO_HUD, now);
        FIRST_DRAW.store(u32::MAX, Ordering::Relaxed);
        // A closing animation can deliver one last old event while
        // disarmed. New focus events after this point are authoritative.
        FOCUS.lock().reset_grid(true);
        LINK.lock().rise = Some(Default::default());
        ARMED.store(true, Ordering::Release);
    }
    let mut link = LINK.lock();
    let display = link.live(now);
    link.sampling = display.is_some();
    display
}

pub fn available() -> bool {
    READY.load(Ordering::Acquire)
}

pub fn raising(now: u64, free: bool, delta: (i32, i32), speed: f32) {
    let mut link = LINK.lock();
    if !free
        || !link
            .rise
            .as_mut()
            .is_some_and(|r| r.push(now, delta, speed))
    {
        link.rise = None;
    }
}

pub fn appearance(style: crate::config::PhoneDot) {
    LINK.lock().style = style;
}

pub fn publish(now: u64, out: &Output) {
    if !ARMED.load(Ordering::Acquire) {
        return;
    }
    if out.back {
        BACKS.fetch_add(1, Ordering::Relaxed);
    }
    if out.tapped {
        TAPS.fetch_add(1, Ordering::Relaxed);
    }
    if out.dragged {
        DRAGS.fetch_add(1, Ordering::Relaxed);
    }
    let mut link = LINK.lock();
    if out.follow_selection {
        link.parked = None;
    }
    link.show_idle = true;
    link.preview_speed = link.sampling.then_some(out.preview_speed).flatten();
    link.sampling = false;
    roll::offer(&mut link, now, out);
    link.publish(now, out.pointer);
    if let Some((id, at)) = out.after_release {
        if link.live(now).is_some_and(|d| d.id == id) {
            link.parked = Some(at);
        }
    }
}

/// UI jobs can begin after the last input tick but before the next one.
/// Under the same link lock, sample just the atomic raw counts and project
/// them from the last committed position. This never creates an input
/// request or moves a pending press. It is safe to run on every paint.
fn projected(link: &Link, now: u64) -> (Option<Pointer>, bool) {
    let Some(mut dot) = link.visual(now) else {
        return (None, false);
    };
    if link.sampling {
        return (link.drawn.filter(|p| p.id == dot.id).or(Some(dot)), false);
    }
    if let Some(speed) = link.preview_speed.filter(|_| !dot.confirm) {
        let (delta, positioned) = pending_phone_motion(dot.id);
        if delta != (0, 0) {
            use crate::phone_touch::{advance, motion};
            let at = advance(dot.at, motion(delta, speed[usize::from(positioned)]));
            if at != dot.at {
                dot.at = at;
                dot.ticket = 0;
                return (Some(dot), true);
            }
        }
    }
    (Some(dot), false)
}

// Game UI classes of the supported Windows build.
const CONTROLLER: usize = 0x061b_9f10;
const LAYER: (usize, u32) = (0x0631_a9a0, 0x2fd0_8c8f);
const SECTION: usize = 0x0631_ad00;
const LONG_LIST: usize = 0x0631_b060;
const SCROLL_BY: usize = 0x02a2_a4e0;
const DRAWS_NOTHING: u32 = 1;
const CONTENT: u32 = 0x200;
const ALL: u32 = 0xffff_ff7f;

const FOCUS_WIDGET: usize = 0x0230_b6e0;
const SCREENS_UPDATE: usize = 0x0530_d380;
const PAINT_PASS: usize = 0x0530_d5e0;
const PAINT: usize = 0x0059_13a0;
const INVALIDATE: usize = 0x0076_c100;
const SELECT_NEAREST: usize = 0x0232_ed00;
// Optional sibling highlight cleanup. This is the game's own widget
// operation, identified in jfmmm's JF PC Native Controls phone.rs.
const UNSELECT: usize = 0x0230_b540;
const CLEAR_MARK: &[u8] = &[
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8d, 0x7c, 0x24, 0x28, 0x48, 0x89, 0xce,
];
static CLEAR_READY: AtomicBool = AtomicBool::new(false);
const SELECTABLE: usize = 0x00c8_0b90;
const PAINTER_READY: usize = 0x0530_d6f0;
const PAINTER_CLEAR: usize = 0x0059_8d20;
const DRAW_ROUNDED: usize = 0x01a3_2c90;

const CHECKS: &[(usize, &[u8])] = &[
    (FOCUS_WIDGET, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53]),
    (
        SCREENS_UPDATE,
        &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38],
    ),
    (PAINT_PASS, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20]),
    (PAINT, &[0x41, 0x56, 0x56, 0x57, 0x53]),
    (INVALIDATE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20]),
    (
        SELECT_NEAREST,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
        ],
    ),
    (SELECTABLE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30]),
    (PAINTER_READY, &[0x56, 0x57, 0x48, 0x83, 0xec, 0x38]),
    (PAINTER_CLEAR, &[0x31, 0xd2, 0xe9]),
    (
        DRAW_ROUNDED,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
        ],
    ),
];

// Observe the UI through the host's version-checked event mechanism, like
// menu.rs. The stock path remains in use if any required event is unavailable.
const WIDGET_EVENTS: [u32; 8] = [
    0x0186_0641,
    0x0232_efaa,
    0x0232_f49a,
    0x0233_04f3,
    0x0233_063a,
    0x0233_087e,
    0x0233_0e9a,
    0x0233_1184,
];
const UPDATE_EVENTS: [u32; 2] = [0x02a8_10f4, 0x02a8_1192];
const PASS_EVENT: u32 = 0x0530_d3f5;
const PAINT_EVENT: u32 = 0x0530_d829;

fn supported(size: usize, same: impl Fn(usize, &[u8]) -> bool) -> bool {
    CHECKS
        .iter()
        .all(|&(rva, bytes)| rva + bytes.len() <= size && same(rva, bytes))
}
pub fn install(base: usize, size: usize) -> bool {
    if READY.load(Ordering::Acquire) {
        return true;
    }
    if base == 0
        || !cfg!(windows)
        || host::native::on()
        || !supported(size, |at, want| {
            crate::peek::copy(base + at, want.len()).as_deref() == Some(want)
        })
    {
        return false;
    }
    CLEAR_READY.store(
        UNSELECT + CLEAR_MARK.len() <= size
            && crate::peek::copy(base + UNSELECT, CLEAR_MARK.len()).as_deref() == Some(CLEAR_MARK),
        Ordering::Release,
    );
    // Nested list support can fail closed independently of the ordinary
    // phone surface, wheel handling and menu navigation.
    groups::enable(size, |at, want| {
        crate::peek::copy(base + at, want.len()).as_deref() == Some(want)
    });
    roll::enable(size, |at, want| {
        crate::peek::copy(base + at, want.len()).as_deref() == Some(want)
    });
    use host::hooks::CallSite;
    let mut sites = Vec::new();
    for call_rva in WIDGET_EVENTS {
        sites.push(CallSite {
            call_rva,
            original_rva: FOCUS_WIDGET as u32,
            replacement: on_focus as *const c_void,
        });
    }
    for call_rva in UPDATE_EVENTS {
        sites.push(CallSite {
            call_rva,
            original_rva: SCREENS_UPDATE as u32,
            replacement: on_update as *const c_void,
        });
    }
    sites.push(CallSite {
        call_rva: PASS_EVENT,
        original_rva: PAINT_PASS as u32,
        replacement: on_pass as *const c_void,
    });
    sites.push(CallSite {
        call_rva: PAINT_EVENT,
        original_rva: PAINT as u32,
        replacement: on_paint as *const c_void,
    });
    // Set the original destinations first. If an event is already in flight
    // during installation it is forwarded without acting on any control.
    BASE.store(base, Ordering::Release);
    // SAFETY: entry points above match this build and the host checks every
    // event against its original callee. No alternate handler is displaced.
    let ok = unsafe { host::hooks::redirect_with_tail_jumps(base, size, &sites, &[]) }.is_ok();
    READY.store(ok, Ordering::Release);
    ok
}

unsafe extern "system" fn on_focus(
    focus: usize,
    context: usize,
    widget: usize,
    slot: i32,
    line: i32,
) {
    let base = BASE.load(Ordering::Acquire);
    if READY.load(Ordering::Relaxed) {
        let owner = focus.wrapping_sub(0x78);
        if class(base, owner) == CONTROLLER {
            FOCUS.lock().set(owner, widget);
            if ARMED.load(Ordering::Acquire) {
                LINK.lock().focus_changed(owner, widget);
            }
        }
    }
    // SAFETY: unchanged parameters on the game's own focus event.
    unsafe {
        let game: unsafe extern "system" fn(usize, usize, usize, i32, i32) =
            transmute(ui_entry(base, FOCUS_WIDGET));
        game(focus, context, widget, slot, line)
    }
}
unsafe extern "system" fn on_update(screens: usize, dt: f32, flags: u8, arg: u8) {
    let base = BASE.load(Ordering::Acquire);
    if flags & 1 != 0 && ARMED.load(Ordering::Acquire) && ptr(screens) {
        // SAFETY: before this screen's UI update on its owner thread.
        unsafe {
            point(base, screens);
            roll::update(base, screens);
        }
    }
    // SAFETY: matched screen lifecycle event. Forward all four arguments.
    unsafe {
        let game: unsafe extern "system" fn(usize, f32, u8, u8) =
            transmute(ui_entry(base, SCREENS_UPDATE));
        game(screens, dt, flags, arg)
    }
}
unsafe extern "system" fn on_pass(screens: usize) {
    let base = BASE.load(Ordering::Acquire);
    if (ARMED.load(Ordering::Acquire) || PAINTING.load(Ordering::Relaxed) != 0) && ptr(screens) {
        // SAFETY: only the screens about to be painted and their own objects.
        unsafe {
            refresh(base, screens);
        }
    }
    // SAFETY: forward the original draw pass.
    unsafe {
        let game: unsafe extern "system" fn(usize) = transmute(ui_entry(base, PAINT_PASS));
        game(screens)
    }
}
unsafe extern "system" fn on_paint(widget: usize, parts: *mut u32) {
    let base = BASE.load(Ordering::Acquire);
    if widget != 0 && PAINTING.load(Ordering::Relaxed) == widget && is_layer(base, widget) {
        // SAFETY: a live, positively identified empty overlay in its own paint event.
        unsafe {
            draw(base, widget);
        }
    }
    // SAFETY: forward the widget and the original pointer to dirty flags.
    unsafe {
        let game: unsafe extern "system" fn(usize, *mut u32) = transmute(ui_entry(base, PAINT));
        game(widget, parts)
    }
}

fn class(base: usize, obj: usize) -> usize {
    if !ptr(obj) {
        return 0;
    }
    r64(obj)
        .checked_sub(base)
        .filter(|n| (0x1000..0x0b00_0000).contains(n))
        .unwrap_or(0)
}

fn on_screen(screens: usize, w: usize) -> bool {
    if !ptr(w) {
        return false;
    }
    let index = r32(w + 0x130) as usize;
    let count = r32(screens + 0x12e4) as usize;
    let at = r64(screens + 0x12e8);
    index < count && count <= 262144 && ptr(at) && r64(at + index * 8) == w
}

fn visible(w: usize) -> bool {
    ptr(w) && r32(w + 0x148) & 0x400 == 0 && r8(w + 0x153) == 1 && r8(w + 0x155) == 1
}

fn is_layer(base: usize, w: usize) -> bool {
    class(base, w) == LAYER.0 && r32(w + 0x134) == LAYER.1
}

/// Return the visible root, rejecting missing owners, cycles and deep chains.
fn root(base: usize, mut w: usize) -> Option<usize> {
    for _ in 0..32 {
        if !obj(base, w) || !visible(w) {
            return None;
        }
        let parent = r64(w + 0x70);
        if parent == w || parent == 0 || class(base, parent) == 0 {
            return Some(w);
        }
        w = parent;
    }
    None
}

fn children(base: usize, w: usize, max: usize) -> Vec<usize> {
    let count = r32(w + 0x16c) as usize;
    let at = r64(w + 0x170);
    if count > max || !ptr(at) {
        return Vec::new();
    }
    (0..count)
        .map(|i| r64(at + 8 * i))
        .filter(|&c| obj(base, c) && r64(c + 0x70) == w && visible(c))
        .collect()
}

// Some phone skins put a non-visible container around the last overlay.
// Like JF we identify the empty layer by both its class and the phone-only
// name hash, and confirm that this pass owns it.
fn layers(w: usize) -> impl Iterator<Item = usize> {
    let n = r32(w + 0x16c) as usize;
    let list = r64(w + 0x170);
    (0..if n <= 64 && ptr(list) { n } else { 0 })
        .map(move |i| r64(list + 8 * i))
        .filter(|&v| ptr(v))
}

fn overlay(base: usize, screens: usize, root: usize) -> Option<usize> {
    layers(root)
        .filter(|&group| r64(group + 0x70) == root)
        .flat_map(|group| layers(group).filter(move |&w| r64(w + 0x70) == group))
        .find(|&w| is_layer(base, w) && visible(w) && on_screen(screens, w))
}

fn layer_group(root: usize, layer: usize) -> Option<usize> {
    let group = r64(layer + 0x70);
    (ptr(group) && r64(group + 0x70) == root).then_some(group)
}

// A screen slot can outlive the layer's place in the phone tree.
// Recheck only the two small overlay containers, never the lists.
fn attached(root: usize, layer: usize) -> bool {
    layer_group(root, layer)
        .is_some_and(|group| layers(root).any(|g| g == group) && layers(group).any(|w| w == layer))
}

fn active(base: usize, node: usize) -> bool {
    if !obj(base, node) {
        return false;
    }
    let input = r64(node + 0x48);
    ptr(input) && r8(input + 0x20) != 0
}

fn holder(node: usize) -> usize {
    let at = r64(node + 0x30);
    if ptr(at) {
        r64(at + 0x10)
    } else {
        0
    }
}

fn scrolls(base: usize, w: usize) -> bool {
    obj(base, w) && r64(r64(w) + 0x398) == base + SCROLL_BY
}

fn bounds(base: usize, w: usize) -> Option<Rect> {
    ui_bounds(base, w).filter(|&b| rectangle_ok(b))
}

#[cfg(not(test))]
use crate::menu::input_roots;
#[cfg(test)]
use fixture::input_roots;
const EMBEDDED: usize = 0x18;

// The root itself is embedded in this screen object. Native 023 does not
// have to include it in the widget table. Its children must belong to this
// exact job, including the phone-specific overlay and the list's sender.
fn cold_plane(base: usize, screens: usize, previous: Plane) -> Option<Plane> {
    let top = screens + EMBEDDED;
    if !obj(base, top) || !visible(top) {
        return None;
    }
    let layer = overlay(base, screens, top)?;
    if root(base, layer) != Some(top) {
        return None;
    }
    let size = [rf32(top + 0x118), rf32(top + 0x11c)];
    if size.iter().any(|&value| !(1.0..=32768.0).contains(&value)) {
        return None;
    }
    let sender = |ctrl| {
        if class(base, ctrl) != CONTROLLER
            || !active(base, ctrl)
            || r8(ctrl + 0x1b1) == 0
            || r32(ctrl + 0x1a8) == 0
            || r16(ctrl + 0x68) != 0
        {
            return None;
        }
        let list = holder(ctrl);
        (on_screen(screens, list) && root(base, list) == Some(top)).then_some((ctrl, list))
    };
    let (ctrl, list) = if screens == previous.screens
        && previous.root == top
        && previous.layer == layer
        && sender(previous.owner.0) == Some(previous.owner)
    {
        previous.owner
    } else {
        let mut match_list = None;
        let mut ambiguous = false;
        leaves(base, input_roots(base), |c| {
            if let Some(valid) = sender(c) {
                ambiguous |= match_list.is_some_and(|old| old != valid);
                match_list = Some(valid);
            }
        });
        if ambiguous {
            return None;
        }
        match_list?
    };
    let mut p = Plane {
        screens,
        layer,
        root: top,
        owner: (ctrl, list),
        size,
        home: None,
    };
    // The first row of a plain list uses native column numbers. This is a
    // resting location ONLY. Dynamic or nested lists with no exact layout
    // start at the centre. point() always checks the real selection.
    let index = r32(ctrl + 0x19c) as usize;
    let n = r32(list + 0x16c) as usize;
    let at = r64(list + 0x170);
    if r32(ctrl + 0x1a0) as i32 <= 0 && index < n && n <= 512 && ptr(at) && !scrolls(base, list) {
        let item = r64(at + index * 8);
        if on_screen(screens, item)
            && r64(item + 0x70) == list
            && obj(base, item)
            && visible(item)
            && !matches!(class(base, item), SECTION | LONG_LIST)
        {
            p.home = bounds(base, item)
                .and_then(|rect| p.logical(centre(rect)))
                .filter(|pos| {
                    pos.iter()
                        .zip(crate::phone_touch::SIZE)
                        .all(|(&n, limit)| (0.0..=limit).contains(&n))
                });
        }
    }
    COLD_COUNT.fetch_add(1, Ordering::Relaxed);
    Some(p)
}

/// A flat set of icons needs both rows AND columns. Do not turn a
/// carousel, a long list, a section header or an article into a grid.
/// Only inspect a short prefix of the current owner's visible siblings.
fn tile_grid(base: usize, p: Plane) -> (bool, bool) {
    let list = p.owner.1;
    if !ptr(list) || scrolls(base, list) {
        return (false, false);
    }
    let n = r32(list + 0x16c) as usize;
    let at = r64(list + 0x170);
    if !(4..=64).contains(&n) || !ptr(at) {
        return (false, false);
    }
    let mut first: Option<Rect> = None;
    let (mut row, mut column) = (false, false);
    for i in 0..n.min(14) {
        let item = r64(at + i * 8);
        if !on_screen(p.screens, item)
            || !obj(base, item)
            || r64(item + 0x70) != list
            || !visible(item)
            || !ptr(r64(item + 0x78))
            || matches!(class(base, item), SECTION | LONG_LIST)
        {
            continue;
        }
        let Some(r) = bounds(base, item).and_then(|b| p.rect(b)) else {
            continue;
        };
        if !rectangle_ok(r) || r[2] > 420. || r[3] > 480. || r[2] < 40. || r[3] < 40. {
            continue;
        }
        let a = *first.get_or_insert(r);
        let [x, y] = centre(a);
        let [cx, cy] = centre(r);
        let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
        row |= dx >= a[2] * 0.7 && dy < a[3] * 0.3;
        column |= dy >= a[3] * 0.7 && dx < a[2] * 0.3;
        if row && column {
            // This particular grid uses a centred 4-column, 176-unit pitch.
            // A gallery or a custom phone page also uses two axes. Keep
            // those as a touchpad, even with an absolute reporting device.
            let launcher = a
                .into_iter()
                .zip([96., 515., 144., 144.])
                .all(|(u, v)| (u - v).abs() <= 2.);
            return (true, launcher);
        }
    }
    (false, false)
}

/// The notifications banner and the app grid on Home have different
/// controllers. A highlighted banner must not disable the visible icons.
/// Share the coordinate system only, not focus or permission to activate.
fn banner_with_icons(base: usize, p: Plane) -> bool {
    if !p
        .home
        .is_some_and(|[x, y]| (x - 432.).abs() < 24. && (170.0..370.0).contains(&y))
        || !ptr(p.owner.1)
        || scrolls(base, p.owner.1)
    {
        return false;
    }
    let focus = FOCUS.lock().0;
    let Some((_, header)) = focus
        .into_iter()
        .find(|&(ctrl, _)| ctrl == p.owner.0)
        .or_else(|| {
            // No change-of-focus event is required on the initial pass.
            // Only a lone, direct sender can supply this geometry.
            let (ctrl, list) = p.owner;
            let first = r64(list + 0x170);
            (r32(list + 0x16c) == 1 && ptr(first))
                .then(|| (ctrl, r64(first)))
                .filter(|&(_, w)| ptr(w) && r64(w + 0x70) == list)
        })
        .filter(|&(_, w)| on_screen(p.screens, w) && root(base, w) == Some(p.root))
    else {
        return false;
    };
    let Some([_, y, width, height]) = bounds(base, header).and_then(|r| p.rect(r)) else {
        return false;
    };
    if width < 600. || height < 100. || y < 70. || y + height > 515. {
        return false;
    }
    lists(base, p.screens, p, &focus)
        .into_iter()
        .any(|owner| owner.0 != p.owner.0 && tile_grid(base, Plane { owner, ..p }).1)
}

fn measure(base: usize, screens: usize, previous: Plane) -> Option<Plane> {
    let focus = FOCUS.lock().0;
    let mut fallback = None;
    for (ctrl, w) in focus {
        if ctrl == 0 {
            break;
        }
        // Check membership first: several UI systems can be painting in parallel.
        if !on_screen(screens, w) || class(base, ctrl) != CONTROLLER || !active(base, ctrl) {
            continue;
        }
        let Some(top) = root(base, w) else { continue };
        let list = holder(ctrl);
        if !on_screen(screens, list) || root(base, list) != Some(top) {
            continue;
        }
        let layer = if screens == previous.screens
            && top == previous.root
            && on_screen(screens, previous.layer)
            && is_layer(base, previous.layer)
            && visible(previous.layer)
            && attached(top, previous.layer)
        {
            previous.layer
        } else if let Some(found) = overlay(base, screens, top) {
            found
        } else {
            continue;
        };
        let size = [rf32(top + 0x118), rf32(top + 0x11c)];
        if size.iter().any(|&s| !(1.0..=32768.0).contains(&s)) {
            continue;
        }
        let mut result = Plane {
            screens,
            layer,
            root: top,
            owner: (ctrl, list),
            size,
            home: None,
        };
        result.home = bounds(base, w).and_then(|rect| result.logical(centre(rect)));
        if r8(ctrl + 0x1b1) != 0 {
            return Some(result);
        }
        // A follower (e.g. the letters beside contacts) can report last.
        // It is the starting position only if there is no active selection.
        fallback.get_or_insert(result);
    }
    // Native 023 already has an active list on first open, but the
    // focus-change event may not arrive until the player presses an arrow.
    // Its live controller can position a cursor, never confirm a tap.
    cold_plane(base, screens, previous)
        .or(fallback)
        .or_else(|| {
            // An article can keep the phone's own overlay but drop every list.
            // Require the same visible screen and either its foreground
            // document header, a steady reading axis or an amount form.
            // The caller checks these before publishing a list-less plane.
            // Never inherit the old selection, even for a single frame.
            if screens != previous.screens
                || (previous.root != screens + EMBEDDED && !on_screen(screens, previous.root))
                || !on_screen(screens, previous.layer)
                || root(base, previous.layer) != Some(previous.root)
                || overlay(base, screens, previous.root) != Some(previous.layer)
            {
                return None;
            }
            let group = r64(previous.layer + 0x70);
            if !obj(base, group) || r64(group + 0x70) != previous.root {
                return None;
            }
            let size = [rf32(previous.root + 0x118), rf32(previous.root + 0x11c)];
            size.iter()
                .all(|s| (1.0..=32768.0).contains(s))
                .then_some(Plane {
                    size,
                    owner: (0, 0),
                    home: None,
                    ..previous
                })
        })
}

/// Screens are updated as jobs. Never keep a controller across jobs without
/// checking its sender, input, visibility and membership again.
fn lists(base: usize, screens: usize, p: Plane, focus: &[Focus; RECENT]) -> Vec<Focus> {
    let mut found = Vec::new();
    let mut nodes = Vec::new();
    let owns = |node| {
        if class(base, node) != CONTROLLER || !active(base, node) || r32(node + 0x1a8) == 0 {
            return None;
        }
        let w = holder(node);
        (on_screen(screens, w) && root(base, w) == Some(p.root)).then_some(w)
    };
    // A new app may have no selection event yet. Include its measured
    // owner as a starting node, without forging a selection in FOCUS.
    for ctrl in core::iter::once(p.owner.0).chain(focus.iter().map(|f| f.0).take_while(|&c| c != 0))
    {
        if ctrl == 0 {
            continue;
        }
        if owns(ctrl).is_none() {
            continue;
        }
        let mut node = ctrl;
        for _ in 0..8 {
            let parent = r64(node + 0x70);
            if parent == node || !active(base, parent) {
                break;
            }
            node = parent;
        }
        if !nodes.contains(&node) {
            nodes.push(node);
        }
    }
    leaves(base, nodes, |node| {
        if let Some(w) = owns(node) {
            found.push((node, w));
        }
    });
    found
}

fn leaves(base: usize, mut nodes: Vec<usize>, mut visit: impl FnMut(usize)) {
    let mut index = 0;
    while index < nodes.len() && nodes.len() <= 128 {
        let node = nodes[index];
        index += 1;
        let n = r16(node + 0x68) as usize;
        let at = r64(node + 0x60);
        if n == 0 {
            visit(node);
        } else if n <= 64 && ptr(at) {
            for i in 0..n {
                let child = r64(at + 8 * i);
                if active(base, child) && r64(child + 0x70) == node && !nodes.contains(&child) {
                    nodes.push(child);
                }
            }
        }
    }
}

/// Require the contact to be inside every clipping scroller. A blank
/// part of a long list cannot confirm a row hidden beyond its viewport.
fn clipped(base: usize, mut w: usize, at: At, top: usize) -> bool {
    for _ in 0..32 {
        if w == top {
            return false;
        }
        if !obj(base, w) {
            return true;
        }
        if scrolls(base, w) && bounds(base, w).is_none_or(|r| outside(at, r) > 0.) {
            return true;
        }
        w = r64(w + 0x70);
    }
    true
}

/// # Safety
/// In a live screen job with a shown list belonging to these screens.
unsafe fn items(base: usize, screens: usize, w: usize) -> Vec<usize> {
    let mut items = children(base, w, 512);
    if scrolls(base, w) {
        items = items
            .into_iter()
            .flat_map(|c| children(base, c, 512))
            .take(512)
            .collect();
    }
    // SAFETY: the same selectable query used by the title on the children
    // of a live list, after checking the function and each item's data.
    let selectable: unsafe extern "system" fn(usize) -> u8 =
        unsafe { transmute(ui_entry(base, SELECTABLE)) };
    for _ in 0..3 {
        let targets: Vec<_> = items
            .iter()
            .copied()
            .filter(|&c| {
                on_screen(screens, c) && ptr(r64(c + 0x78)) && unsafe { selectable(c) != 0 }
            })
            .collect();
        if !targets.is_empty() {
            return targets;
        }
        items = items
            .into_iter()
            .filter(|&c| matches!(class(base, c), SECTION | LONG_LIST))
            .flat_map(|c| children(base, c, 512))
            .take(512)
            .collect();
        if items.is_empty() {
            break;
        }
    }
    Vec::new()
}

fn current(screens: usize, p: Plane, now: u64, request: Pointer) -> bool {
    ARMED.load(Ordering::Acquire)
        && on_screen(screens, p.layer)
        && LINK.lock().pending(now) == Some(request)
}

// SELECT_NEAREST assumes the caller cleared the previous highlight.
// A rejected or interrupted move must leave the old one intact. Wait for
// the real focus event, then touch only visible siblings of that exact
// item on this one list. On first open there may be no prior focus event.
//
// SAFETY: Called by point() in the same screen update that checked the
// selectable sibling set. Hold no TrueKeys locks over a widget call.
unsafe fn retire_marks(base: usize, p: Plane, chosen: Candidate, siblings: &[usize]) {
    let (ctrl, list) = p.owner;
    if ctrl != chosen.list
        || !CLEAR_READY.load(Ordering::Acquire)
        || !siblings.contains(&chosen.widget)
    {
        return;
    }
    let parent = r64(chosen.widget + 0x70);
    let live = || {
        on_screen(p.screens, list)
            && on_screen(p.screens, chosen.widget)
            && root(base, chosen.widget) == Some(p.root)
            && visible(chosen.widget)
            && r64(chosen.widget + 0x70) == parent
            && class(base, ctrl) == CONTROLLER
            && active(base, ctrl)
            && r8(ctrl + 0x1b1) != 0
            && holder(ctrl) == list
            && FOCUS.lock().0[0] == (ctrl, chosen.widget)
    };
    for &old in siblings.iter().filter(|&&v| v != chosen.widget).take(64) {
        if !live() {
            break;
        }
        if on_screen(p.screens, old)
            && visible(old)
            && r64(old + 0x70) == parent
            && root(base, old) == Some(p.root)
            && ptr(r64(old + 0x78))
        {
            // SAFETY: checked optional routine and live list item above.
            unsafe {
                let unselect: unsafe extern "system" fn(usize, u8) =
                    transmute(ui_entry(base, UNSELECT));
                unselect(old, 1);
            }
        }
    }
}

/// # Safety
/// Runs only from the screens' own update, outside the game's event walk.
unsafe fn point(base: usize, screens: usize) {
    let now = now_ms();
    let link = *LINK.lock();
    let Some(request) = link.pending(now) else {
        return;
    };
    let p = link.plane;
    if screens != p.screens
        || !on_screen(screens, p.layer)
        || !is_layer(base, p.layer)
        || !visible(p.layer)
        || !attached(p.root, p.layer)
    {
        return;
    }
    let _profile = POINTING.begin();
    if link.asked.is_none() {
        if let Some(marker) = back::target(base, p, request) {
            let mut shared = LINK.lock();
            let at = now_ms();
            if shared.pending(at) == Some(request) {
                shared.confirmed = Some(marker);
                shared.reply(at, request, Hit::Back);
            }
            return;
        }
    }
    if p.owner == (0, 0) {
        LINK.lock().reply(now, request, Hit::Blank);
        return;
    }
    let Some(at) = p.place(request.at) else {
        return;
    };
    let focus = FOCUS.lock().0;
    // Rank controls only after eliminating what is behind a modal. A gap
    // between two unrelated tiles is not part of either button.
    let mut modal = None;
    let mut panels = Vec::new();
    let mut candidates = Vec::new();
    let mut siblings = Vec::new();
    for (ctrl, list) in lists(base, screens, p, &focus) {
        // SAFETY: lists() confirms the active screen and input sender.
        let widgets = unsafe { items(base, screens, list) };
        let mut rects = Vec::new();
        let depth = focus.iter().position(|f| f.0 == ctrl).unwrap_or(RECENT);
        for widget in widgets {
            let Some(rect) = bounds(base, widget).and_then(|r| p.rect(r)) else {
                continue;
            };
            if !rectangle_ok(rect) {
                continue;
            }
            if ctrl == p.owner.0
                && link.mark.is_some()
                && rect[0] + rect[2] > 0.
                && rect[1] + rect[3] > 0.
                && rect[0] < crate::phone_touch::SIZE[0]
                && rect[1] < crate::phone_touch::SIZE[1]
            {
                siblings.push(widget);
            }
            if outside(request.at, rect) <= 4.0 && !clipped(base, widget, at, p.root) {
                candidates.push(Candidate {
                    list: ctrl,
                    widget,
                    rect,
                    depth,
                });
            }
            rects.push(rect);
        }
        if !rects.is_empty() {
            if r8(ctrl + 0x1b1) != 0 && modal.is_none_or(|(d, _)| depth < d) {
                modal = Some((depth, panels.len()));
            }
            panels.push((ctrl, rects));
        }
    }
    if !current(screens, p, now_ms(), request) {
        return;
    }
    let foreground = modal.map(|(_, idx)| &panels[idx]);
    let mut choice = Choice::default();
    for item in &candidates {
        if let Some((owner, front)) = foreground {
            if *owner != item.list {
                let direct = candidates.iter().any(|c| c.list == *owner);
                let behind =
                    panels
                        .iter()
                        .find(|(c, _)| *c == item.list)
                        .is_some_and(|(_, back)| {
                            front
                                .iter()
                                .any(|&a| back.iter().any(|&b| crate::phone_layout::covers(a, b)))
                        });
                if direct || behind {
                    continue;
                }
            }
        }
        choice.offer(request.at, *item);
    }
    let Some(item) = choice.chosen() else {
        // Crossing sections (e.g. recommendations -> SMS) can hide every
        // row for one update after the list has already selected our row.
        // Keep the original, time-limited ticket only while that very same
        // selection still owns focus. Do not confirm a hidden item, select
        // it again or extend the original input deadline.
        if request.confirm
            && !request.held
            && panels.is_empty()
            && link.asked_list == p.owner.0
            && link.asked.is_some_and(|(ticket, widget)| {
                ticket == request.ticket
                    && focus[0] == (p.owner.0, widget)
                    && on_screen(screens, widget)
                    && !visible(widget)
            })
        {
            return;
        }
        LINK.lock().reply(now_ms(), request, Hit::Blank);
        BLANK.fetch_add(1, Ordering::Relaxed);
        return;
    };
    // A page animation can move another item into the same place. The
    // first requested widget owns this ticket, even if the new one is active.
    if link.asked.is_some_and(|(t, w)| {
        t == request.ticket && (w != item.widget || link.asked_list != item.list)
    }) {
        LINK.lock().reply(now_ms(), request, Hit::Blank);
        BLANK.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let selected = focus
        .iter()
        .copied()
        .find(|&(c, w)| c == item.list && w == item.widget);
    let active_here =
        r8(item.list + 0x1b1) != 0 || (modal.is_none() && selected.is_some_and(|p| p == focus[0]));
    if selected.is_some() && active_here {
        if link.mark == Some((item.list, item.widget)) {
            // SAFETY: freshly resolved list and its own visible children.
            unsafe {
                retire_marks(base, p, item, &siblings);
            }
            if FOCUS
                .lock()
                .0
                .iter()
                .find(|v| v.0 == item.list)
                .map(|v| v.1)
                != Some(item.widget)
            {
                return;
            }
        }
        // Only confirm the exact item that is now selected, not just a
        // successful return from a request to change the selection.
        let mut shared = LINK.lock();
        let now = now_ms();
        if shared.pending(now) == Some(request) {
            // Animation may move a hovered row after the hit-test. Only
            // a real click needs to invalidate the acknowledgement then.
            shared.mark = None;
            shared.confirmed = request.confirm.then_some((item.list, item.widget));
            shared.reply(now, request, Hit::Ready);
            POINTS.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    {
        let mut shared = LINK.lock();
        if shared.pending(now_ms()) != Some(request) {
            return;
        }
        // Avoid steering an animation back to the old item. A different
        // target after a rejected request must never accept automatically.
        let repeated = shared.asked.is_some_and(|(t, _)| t == request.ticket);
        if repeated && (shared.retry_at == 0 || now < shared.retry_at) {
            return;
        }
        shared.asked = Some((request.ticket, item.widget));
        shared.asked_list = item.list;
        shared.mark = Some((item.list, item.widget));
        // Only a refused attempt may be retried, once on the same widget.
        shared.retry_at = if repeated { 0 } else { u64::MAX };
    }
    let Some(centre) = p.place(centre(item.rect)) else {
        return;
    };
    if !current(screens, p, now_ms(), request)
        || !active(base, item.list)
        || !on_screen(screens, item.widget)
        || root(base, item.widget) != Some(p.root)
    {
        return;
    }
    if groups::below(base, holder(item.list), item.widget) {
        // SAFETY: this active screen's checked child. No fallthrough to
        // nearest: it only considers children of the outer list.
        unsafe { groups::request(base, screens, p, request, item) }
        return;
    }
    // SAFETY: title's native directional focus operation, on the target's
    // own list in the current screen. No lock is held across this call.
    unsafe {
        let nearest: unsafe extern "system" fn(usize, *const At) -> u8 =
            transmute(ui_entry(base, SELECT_NEAREST));
        if nearest(item.list, &centre) == 0 {
            let mut shared = LINK.lock();
            if shared.pending(now_ms()) == Some(request) && shared.retry_at == u64::MAX {
                shared.retry_at = now.saturating_add(65);
            }
        }
    }
}

// The rest of the update can lay out a new page after point() confirmed
// a tap. Recheck that one widget only while the result awaits input.
fn moved_after_hit(base: usize, screens: usize, link: &Link) -> bool {
    if link.display.hit == Hit::Back && screens == link.plane.screens {
        return link.confirmed.is_none()
            || link
                .input
                .and_then(|press| back::target(base, link.plane, press))
                != link.confirmed;
    }
    if link.display.hit != Hit::Ready || screens != link.plane.screens {
        return false;
    }
    let (Some((_, w)), Some(p)) = (link.confirmed, link.input) else {
        return false;
    };
    let plane = link.plane;
    !on_screen(screens, w)
        || root(base, w) != Some(plane.root)
        || bounds(base, w)
            .and_then(|r| plane.rect(r))
            .is_none_or(|r| !rectangle_ok(r) || outside(p.at, r) > 4.0)
        || plane
            .place(p.at)
            .is_none_or(|at| clipped(base, w, at, plane.root))
}

/// # Safety
/// Set restore only for a live overlay on its own paint job. Always
/// forget the address and original flag, even after destruction.
unsafe fn retire(layer: usize, restore: bool) {
    if PAINTING
        .compare_exchange(layer, 0, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
        && WAS_EMPTY.swap(false, Ordering::Relaxed)
        && restore
    {
        // SAFETY: only a still-owned layer can reach this write.
        unsafe {
            (*((layer + 0x148) as *const AtomicU32)).fetch_or(DRAWS_NOTHING, Ordering::Relaxed);
        }
    }
}

/// # Safety
/// The title has begun the screen's paint pass. Only its designated empty
/// overlay may be invalidated, never the app's own canvas.
unsafe fn refresh(base: usize, screens: usize) {
    let now = now_ms();
    let armed = ARMED.load(Ordering::Acquire);
    let snapshot = *LINK.lock();
    let previous = snapshot.plane;
    // One phone out of many UI jobs. While the current job is still
    // publishing live frames, do not walk the same focus book on every
    // unrelated status panel. A retired or stale display can be replaced.
    if previous.screens != screens && snapshot.live(now).is_some() {
        return;
    }
    let _profile = MEASURING.begin();
    let measured = armed.then(|| measure(base, screens, previous)).flatten();
    if armed {
        PASSES.fetch_add(1, Ordering::Relaxed);
    }
    let (tiles, apps) = measured.map(|p| tile_grid(base, p)).unwrap_or_default();
    let banner = !tiles && measured.is_some_and(|p| banner_with_icons(base, p));
    let grid = tiles || banner;
    let launcher = apps || banner;
    let amount = !launcher
        && !grid
        && measured.is_some_and(|p| amount::shown(base, p, now, OPENS.load(Ordering::Relaxed)));
    let measured = measured.filter(|&p| {
        p.owner != (0, 0) || amount || READER.load(Ordering::Acquire) || back::article(base, p)
    });
    let plane = measured.unwrap_or(previous);
    if plane.screens != screens || plane.layer == 0 {
        return;
    }
    if grid {
        FOCUS.lock().grid(plane.owner.0);
    }
    let layer = plane.layer;
    let live = on_screen(screens, layer) && is_layer(base, layer);
    if !live || measured.is_none() && (!visible(layer) || !attached(plane.root, layer)) {
        // A hidden or detached layer may never receive another draw.
        let restore = live && layer_group(plane.root, layer).is_some();
        let mut link = LINK.lock();
        if link.plane == previous {
            link.lost();
            link.plane = Plane::default();
            link.drawn = None;
            // SAFETY: a destroyed or reparented layer only loses our bookkeeping.
            unsafe { retire(layer, restore) };
        }
        return;
    }
    let roll_target = roll::probe(base, plane, &snapshot, now, measured.is_some() && !amount && !grid);
    let moved = measured.is_some() && moved_after_hit(base, screens, &snapshot);
    let replaced = previous.layer != layer && previous.layer != 0;
    let restore = replaced
        && previous.screens == screens
        && on_screen(screens, previous.layer)
        && is_layer(base, previous.layer)
        && layer_group(previous.root, previous.layer).is_some();
    let (current, drawn, same_pressure, opening) = {
        let mut link = LINK.lock();
        if armed && ARMED.load(Ordering::Acquire) {
            if measured.is_some() {
                if link.plane != previous {
                    return;
                }
                if replaced {
                    // SAFETY: restore requires the old layer on this same job.
                    unsafe { retire(previous.layer, restore) };
                }
                if moved && link.input == snapshot.input && link.confirmed == snapshot.confirmed {
                    link.lost();
                }
                if link.display.amount != amount {
                    // No confirmation or queued gesture may cross the form.
                    link.lost();
                }
                let last = link.display.id;
                let raising = link.rise.take();
                link.observe(now, plane);
                if last == 0 {
                    elapsed(&KEY_TO_PLANE, now);
                }
                link.display.grid = grid;
                link.display.launcher = launcher;
                link.display.banner = banner;
                if let Some(start) = raising.and_then(|r| r.position(now, link.display)) {
                    link.parked = Some(start);
                }
                link.display.document = plane.owner == (0, 0) && !amount;
                link.display.amount = amount;
                roll::attach(&mut link, roll_target);
                GRID.store(grid, Ordering::Relaxed);
                if last != link.display.id {
                    ID_CHANGES.fetch_add(1, Ordering::Relaxed);
                }
                VIEWS.fetch_add(1, Ordering::Relaxed);
            } else if link.plane == previous {
                // A different app can reuse the overlay with no controls.
                // Clear the dot on the owning paint pass. Let a fresh press
                // use the menu binding when there is no touch surface.
                link.lost();
            }
        }
        (
            projected(&link, now).0,
            link.drawn,
            link.drawn_pressure == link.pressure(now) && link.style == link.painted_style,
            link.refresh_home(now),
        )
    };
    let old = PAINTING.load(Ordering::Acquire);
    let first = old != layer;
    if current.is_none() && first {
        return;
    }
    // Focus tickets do not change the position or appearance.
    let pixels = |p: Pointer| (p.id, p.at, p.held);
    // Check that the app has not reset the empty flag under a resting
    // cursor. This is the same validated atomic field that we claim below.
    // SAFETY: the owning live layer is confirmed above.
    let flags = unsafe { &*((layer + 0x148) as *const AtomicU32) };
    if !first
        && !opening
        && current.is_some()
        && same_pressure
        && current.map(pixels) == drawn.map(pixels)
        && flags.load(Ordering::Relaxed) & DRAWS_NOTHING == 0
    {
        return;
    }
    // Update the flag only on an object validated by name, class and
    // membership and only in that same object's paint pass.
    let original = flags.fetch_and(!DRAWS_NOTHING, Ordering::Relaxed);
    if first {
        WAS_EMPTY.store(original & DRAWS_NOTHING != 0, Ordering::Relaxed);
        PAINTING.store(layer, Ordering::Release);
    }
    // SAFETY: the UI invalidator was checked at startup. Once the opening
    // animation settles no additional work is needed for a resting cursor.
    unsafe {
        let invalidate: unsafe extern "system" fn(usize, u32) =
            transmute(ui_entry(base, INVALIDATE));
        invalidate(
            layer,
            if first || original & DRAWS_NOTHING != 0 {
                ALL
            } else {
                CONTENT
            },
        );
    }
}

#[repr(C, align(16))]
struct Fill {
    colour: u32,
    texture: *const c_void,
}
#[repr(C, align(16))]
struct Border([u64; 6]);
type Rounded = unsafe extern "system" fn(
    usize,
    *const At,
    *const At,
    *const Fill,
    *const Border,
    f32,
    f32,
    f32,
    f32,
);

/// # Safety
/// The exact phone overlay is now being painted on the owning thread.
unsafe fn draw(base: usize, w: usize) {
    let now = now_ms();
    let (plane, (dot, late), pressure, style) = {
        let link = LINK.lock();
        if link.plane.layer != w {
            return;
        }
        (
            link.plane,
            projected(&link, now),
            link.pressure(now),
            link.style,
        )
    };
    let brush = w + 0xc8;
    // SAFETY: checked UI functions, only for this overlay's current brush.
    unsafe {
        let ready: unsafe extern "system" fn(usize) -> u8 =
            transmute(ui_entry(base, PAINTER_READY));
        if ready(brush) == 0 {
            return;
        }
        let clear: unsafe extern "system" fn(usize) = transmute(ui_entry(base, PAINTER_CLEAR));
        clear(brush);
        if let Some(p) = dot {
            let circle: Rounded = transmute(ui_entry(base, DRAW_ROUNDED));
            let Some([x, y]) = plane.place(p.at) else {
                return;
            };
            // A dark rim and centre keep the first resting dot legible
            // on white tiles. Only radius and colour respond to pressure.
            let radius = 25. + pressure as f32;
            let colour = if p.held {
                0xfa000000 | style.rgb.unwrap_or(0x67ebff)
            } else {
                0xee000000 | style.rgb.unwrap_or(0xffffff)
            };
            for (r, c) in [
                (radius + 4., 0xd4152235),
                (radius, colour),
                (7., 0xf11a3958),
            ] {
                let alpha = (((c >> 24) as f32 * style.opacity + 0.5) as u32).min(255);
                let r = r * style.size;
                let Some([a, b]) = plane.place([r, r]) else {
                    return;
                };
                let fill = Fill {
                    colour: (alpha << 24) | (c & 0xffffff),
                    texture: core::ptr::null(),
                };
                circle(
                    brush,
                    &[x - a, y - b],
                    &[a * 2., b * 2.],
                    &fill,
                    &Border([0; 6]),
                    a,
                    b,
                    -1.,
                    -1.,
                );
            }
            DRAWS.fetch_add(1, Ordering::Relaxed);
            if late {
                LATE_PAINTS.fetch_add(1, Ordering::Relaxed);
            }
            if FIRST_DRAW.load(Ordering::Relaxed) == u32::MAX {
                elapsed(&KEY_TO_PAINT, now_ms());
                let elapsed = (now_ms() as u32).wrapping_sub(ARMED_AT.load(Ordering::Relaxed));
                let _ = FIRST_DRAW.compare_exchange(
                    u32::MAX,
                    elapsed,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
        } else {
            retire(w, true);
        }
    }
    let mut link = LINK.lock();
    if link.plane.layer == w {
        link.drawn = dot;
        link.drawn_pressure = pressure;
        link.painted_style = style;
    }
}
