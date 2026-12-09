//! Keycaps in the game's button prompts (milestone 2).
//!
//! - **The icon library.** Every UI movie loads `input_icons.gfx` by name through the UI file
//!   lookup (`0x141A30100`, called at `0x141A300B0`). The runtime is in place from the entry point
//!   on, so it answers every one of those lookups (the boot screens' too) with our library: a
//!   `memory:$<address>,<length>` path to bytes it holds. For now the library is read from
//!   `input_icons_truekeys.gfx` in the game folder (dev build); our own builder replaces that file.
//! - **The button icons.** The prompt builder hands each prompt's icon numbers to `0x142A52D80`
//!   (called at `0x141BE3FC7`). For the call, each Xbox button's number is swapped for the keycap
//!   of the key bound to it in the player's state (truekeys.ini), then put back.
//!
//! - **Natively bound actions.** A keyboard source has no icon in this build, so three more
//!   places get the keycap of the key the player presses for the action (truekeys.ini):
//!   the token resolver `0x145B6C900` (called at `0x141BE3E06` / `0x141BE4755`), the icon source
//!   the hint widget's size query asks directly (vtable `0x1462F3370` slot 0 = `0x141D87150`),
//!   and the hint widget's update (`0x140591980` at `0x1458C95A6`), where a hint with an input
//!   token and no icons is marked for re-measure and rebuild (`0x14076C100`: 0x400, then 0x200)
//!   at most once a second.
//!
//! State and settings are refreshed from inside those hooks at most every 250 ms (the controls'
//! per-frame hook takes this over once they move onto the runtime).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::config::Config;
use crate::lock::Lock;
use crate::{fs, hook, icons, log, win};
use truekeys_host::hooks::game_base;

const UI_FIND: u32 = 0x01A3_0100;
const UI_FIND_CALL: u32 = 0x01A3_00B0;
const ICON_LIST: u32 = 0x02A5_2D80;
const ICON_LIST_CALL: u32 = 0x01BE_3FC7;
const ICON_RESOLVE: u32 = 0x05B6_C900;
const ICON_RESOLVE_CALLS: [u32; 2] = [0x01BE_3E06, 0x01BE_4755];
const ICON_SOURCE: u32 = 0x01D8_7150;
const ICON_SOURCE_SLOT: u32 = 0x062F_3370;
const HINT_PRE_UPDATE: u32 = 0x0059_1980;
const HINT_PRE_UPDATE_CALL: u32 = 0x058C_95A6;
const UI_MARK_DIRTY: u32 = 0x0076_C100;
/// The game's "controller input -> button icon" (0x141B4E7C0: input id in ecx, two flags in dl / r8b;
/// the icon number from the table at 0x14619D150, or -1). Its only callers are the two calls in
/// the icon-list builder 0x141B4E590, which appends that icon to a prompt's list; some prompts
/// (a hold ring) are drawn from that list with no other icon hook in between.
const BUTTON_ICON: u32 = 0x01B4_E7C0;
const BUTTON_ICON_CALLS: [u32; 2] = [0x01B4_E61F, 0x01B4_E791];

/// Prompt tokens that aren't one action (input groups), with the library icon they get when the
/// game finds none (tools/build_icon_library.py EXTRA):
/// - `INPUTHC_0x11e33690`: the weapon wheel's item style switch (D-pad up / down; the scroll
///   wheel in [wheel]) -> the scroll wheel.
/// - `INPUTHC_0x7f725989`: the phone photos' "next image" (D-pad left / right: the arrow keys,
///   natively) -> Left / Right.
const GROUP_ICONS: &[(&str, u32)] = &[("INPUTHC_0x11e33690", SCROLL_ICON), ("INPUTHC_0x7f725989", ARROWS_LR_ICON)];
/// The scroll wheel picture (tools/build_icon_library.py EXTRA 2000).
const SCROLL_ICON: u32 = 2000;
/// The right button held + the wheel (EXTRA 2001).
const RIGHT_SCROLL_ICON: u32 = 2001;
/// W held + the wheel (EXTRA 2002): the throttle level's key.
const W_SCROLL_ICON: u32 = 2002;
/// The Left and Right arrow keycaps side by side (EXTRA 2003).
const ARROWS_LR_ICON: u32 = 2003;
/// Both mouse buttons on one mouse (EXTRA 2004): a prompt asking for two actions that are the
/// left and the right button (the gym's lift: LT + RT).
const BOTH_BUTTONS_ICON: u32 = 2004;
/// (action a prompt asks for, the action the ini binds for that input in a layer).
const SAME_INPUT: &[(&str, &str)] = &[("GAME_MENU_RIGHT_AXIS_Y", "HUD_QUICK_SELECT_RIGHT_AXIS_Y")];

/// The icon for a group token, if it has one.
fn group_icon(text: &str) -> Option<u32> {
    let name = text.trim_start_matches('~');
    let name = &name[..name.find(['~', '|', ',']).unwrap_or(name.len())];
    GROUP_ICONS.iter().find(|(t, _)| t.eq_ignore_ascii_case(name)).map(|&(_, i)| i)
}

/// Action names (index, name hash, INPUT_name), as the controls have them.
const ACTION_NAMES: &str = include_str!("../../../data/actions.tsv");

// The player's state (the same reads the controls make).
const PAD_ONE: usize = 0x0AB7_78D0;
const LOCAL_PLAYER: usize = 0x0AB5_6E38;
const VEHICLE_OF_PED: usize = 0x04DD_7510;
const DRIVER_OF_VEHICLE: usize = 0x04EB_3750;
const GAMEPLAY_PAD_OF_PED: usize = 0x0507_18B0;

const INI: &str = "truekeys.ini";
const LIBRARY: &str = "input_icons_truekeys.gfx";

/// The keycap pictures (names give the keycap order: keycap i is library class 1000 + i).
static GLYPHS: &[u8] = include_bytes!("../../../assets/keycaps/glyphs.bin");

struct State {
    cfg: Config,
    ini_stamp: u64,
    menu_space_alias: bool,
    state: &'static str,
    keycaps: Vec<u16>,
    /// (Xbox icon number, keycap icon number) for `state`.
    map: Vec<(u32, u32)>,
    /// The library's `memory:` path (null-terminated), once loaded.
    url: Option<&'static [u8]>,
    logged_states: Vec<&'static str>,
    /// (action, state) -> keycap icon, for the icon source (asked often).
    caps: alloc::collections::BTreeMap<(String, &'static str), Option<u32>>,
    /// Tokens logged once.
    logged_tokens: Vec<String>,
}

static STATE: Lock<Option<State>> = Lock::new(None);
static NEXT_REFRESH: AtomicU64 = AtomicU64::new(0);
static FINDS: AtomicU32 = AtomicU32::new(0);
static LISTS: AtomicU32 = AtomicU32::new(0);
/// Hint widgets marked for rebuild: (widget, token fingerprint, last marked ms, times).
static HINTS: Lock<Vec<(usize, u64, u64, u32)>> = Lock::new(Vec::new());

static CONFIRM_HINTS: Lock<Vec<(usize, u64)>> = Lock::new(Vec::new());
static CONFIRM_HINTS_LAST_ACTIVE: AtomicU64 = AtomicU64::new(0);

fn keycap_codes() -> Vec<u16> {
    let g = GLYPHS;
    if g.len() < 8 || &g[..4] != b"KGLY" {
        return Vec::new();
    }
    let count = u16::from_le_bytes([g[4], g[5]]) as usize;
    let size = u16::from_le_bytes([g[6], g[7]]) as usize;
    let each = 16 + size * size * 4;
    (0..count)
        .map(|i| {
            let at = 8 + i * each;
            let name = &g[at..at + 16];
            let len = name.iter().position(|&b| b == 0).unwrap_or(16);
            crate::config::key_code(core::str::from_utf8(&name[..len]).unwrap_or("")).unwrap_or(0)
        })
        .collect()
}

unsafe fn player_state(base: usize, cfg: &Config) -> &'static str {
    let player = ((base + LOCAL_PLAYER) as *const *const u8).read();
    if player.is_null() {
        return "menu";
    }
    let gameplay_pad: unsafe extern "system" fn(*const u8, u8) -> *const u8 = core::mem::transmute(base + GAMEPLAY_PAD_OF_PED);
    if gameplay_pad(player, 1) as usize != base + PAD_ONE {
        return "menu";
    }
    let vehicle_of: unsafe extern "system" fn(u32) -> *const u8 = core::mem::transmute(base + VEHICLE_OF_PED);
    let vehicle = vehicle_of(player.add(0x9C).cast::<u32>().read_unaligned());
    if vehicle.is_null() {
        return "foot";
    }
    let driver_of: unsafe extern "system" fn(u32) -> *const u8 = core::mem::transmute(base + DRIVER_OF_VEHICLE);
    if driver_of(vehicle.add(0x9C).cast::<u32>().read_unaligned()) != player {
        return "passenger";
    }
    match cfg.kind_section(vehicle.add(0xFA).read()) {
        Some("car") => "car",
        Some("motorbike") => "motorbike",
        Some("bicycle") => "bicycle",
        Some("boat") => "boat",
        Some("heli") => "heli",
        Some("plane") => "plane",
        _ => "vehicle",
    }
}

/// Re-reads the settings when they changed and works out the state (at most every 250 ms).
fn refresh(st: &mut State) {
    let now = win::now_ms();
    if now < NEXT_REFRESH.load(Ordering::Relaxed) {
        return;
    }
    NEXT_REFRESH.store(now + 250, Ordering::Relaxed);
    let stamp = fs::stamp(INI);
    let mut changed = false;
    if stamp != st.ini_stamp {
        st.ini_stamp = stamp;
        if let Some(bytes) = fs::read(INI, 1 << 20) {
            let (cfg, notes) = Config::parse(&String::from_utf8_lossy(&bytes));
            log::line(format_args!("settings: {INI} read ({} problem lines)", notes.len()));
            st.menu_space_alias = icons::menu_space_alias(&cfg);
            st.cfg = cfg;
            changed = true;
        }
    }
    let base = game_base();
    // SAFETY: the supported image; the reads the controls make every frame.
    let state = unsafe { player_state(base, &st.cfg) };
    if state != st.state || changed {
        st.state = state;
        st.map = icons::icon_map(&st.cfg, state, &st.keycaps);
        if !st.logged_states.contains(&state) {
            st.logged_states.push(state);
            let mut line = String::new();
            for &(from, to) in &st.map {
                let btn = icons::BUTTONS.iter().find(|b| b.0 == from).map_or("?", |b| b.2);
                let key = st.keycaps.get((to - icons::KEYCAP_BASE) as usize).map(|&c| crate::config::key_name(c)).unwrap_or_default();
                let _ = core::fmt::Write::write_fmt(&mut line, format_args!(" {btn}={key}"));
            }
            log::line(format_args!("keycaps: state {state}:{line}"));
        }
    }
}

unsafe extern "system" fn ui_find(registry: usize, name: *const u8) -> *const u8 {
    let base = game_base();
    let original: unsafe extern "system" fn(usize, *const u8) -> *const u8 = core::mem::transmute(base + UI_FIND as usize);
    let r = original(registry, name);
    if r.is_null() || name.is_null() {
        return r;
    }
    let mut len = 0;
    while len < 120 && *name.add(len) != 0 {
        len += 1;
    }
    let n = core::slice::from_raw_parts(name, len);
    // The first lookup comes after the game's start-up code: the controls start here.
    crate::start_controls();
    if n != b"input_icons.gfx" {
        return r;
    }
    let url = STATE.lock().as_ref().and_then(|s| s.url);
    let k = FINDS.fetch_add(1, Ordering::Relaxed);
    match url {
        Some(u) => {
            if k < 32 {
                log::line(format_args!("library: request #{k} for input_icons.gfx: ours"));
            }
            u.as_ptr()
        }
        None => {
            if k < 32 {
                log::line(format_args!("library: request #{k} for input_icons.gfx: the game's (ours not loaded)"));
            }
            r
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn icon_list(a: usize, list: *mut u32, c: usize, d: usize, e: usize, f: usize, g: usize, h: usize, i: usize, j: usize, k: usize) -> usize {
    let base = game_base();
    let original: unsafe extern "system" fn(usize, *mut u32, usize, usize, usize, usize, usize, usize, usize, usize, usize) -> usize =
        core::mem::transmute(base + ICON_LIST as usize);
    let mut saved = [0u32; 6];
    let mut n = 0usize;
    if !list.is_null() {
        if let Some(mut guard) = STATE.try_lock() {
            if let Some(st) = guard.as_mut() {
                refresh(st);
                n = (list.cast::<u8>().add(0x18).cast::<u32>().read() as usize).min(6);
                let mut shown = [0u32; 6];
                let confirm_hint = n == 1 && st.url.is_some()
                    && (truekeys_controls::runtime::picker_space_hint() || truekeys_controls::runtime::shop_hints().1);
                for idx in 0..n {
                    let id = list.add(idx).read();
                    saved[idx] = id;
                    let confirm_cap = if confirm_hint { icons::picker_accept_keycap(&st.keycaps, id) } else { None };
                    let to = confirm_cap.unwrap_or_else(|| st.map.iter().find(|(from, _)| *from == id).map_or(id, |&(_, to)| to));
                    shown[idx] = to;
                    list.add(idx).write(to);
                }
                let c = LISTS.fetch_add(1, Ordering::Relaxed);
                if c < 200 {
                    log::line(format_args!("keycaps: prompt ({}) icons {:?} -> {:?}", st.state, &saved[..n], &shown[..n]));
                }
            }
        }
    }
    let r = original(a, list, c, d, e, f, g, h, i, j, k);
    for idx in 0..n {
        list.add(idx).write(saved[idx]);
    }
    r
}

/// Loads the library and settings, and installs both hooks (from start-up).
pub unsafe fn install(base: usize) {
    let mut st = State {
        cfg: Config::parse("").0,
        ini_stamp: 0,
        menu_space_alias: false,
        state: "menu",
        keycaps: keycap_codes(),
        map: Vec::new(),
        url: None,
        logged_states: Vec::new(),
        caps: alloc::collections::BTreeMap::new(),
        logged_tokens: Vec::new(),
    };
    match fs::read(LIBRARY, 16 << 20) {
        Some(lib) if lib.starts_with(b"GFX") || lib.starts_with(b"CFX") || lib.starts_with(b"FWS") => {
            let lib: &'static [u8] = alloc::boxed::Box::leak(lib.into_boxed_slice());
            let url = alloc::format!("memory:${:016X},{},0:truekeys_input_icons\0", lib.as_ptr() as usize, lib.len());
            st.url = Some(alloc::boxed::Box::leak(url.into_bytes().into_boxed_slice()));
            log::line(format_args!("library: {LIBRARY} loaded ({} bytes), {} keycaps", lib.len(), st.keycaps.len()));
        }
        Some(_) => log::line(format_args!("library: {LIBRARY} is not a movie; the game's is used")),
        None => log::line(format_args!("library: no {LIBRARY}; the game's is used")),
    }
    refresh(&mut st);
    *STATE.lock() = Some(st);
    let a = hook::redirect(base, UI_FIND_CALL, UI_FIND, ui_find as *const () as usize);
    let b = hook::redirect(base, ICON_LIST_CALL, ICON_LIST, icon_list as *const () as usize);
    let c = ICON_RESOLVE_CALLS.iter().all(|&at| hook::redirect(base, at, ICON_RESOLVE, icon_resolve as *const () as usize));
    let d = swap_slot(base, base + ICON_SOURCE as usize, icon_source as *const () as usize);
    let e = hook::redirect(base, HINT_PRE_UPDATE_CALL, HINT_PRE_UPDATE, hint_pre_update as *const () as usize);
    let f = BUTTON_ICON_CALLS.iter().all(|&at| hook::redirect(base, at, BUTTON_ICON, button_icon as *const () as usize));
    log::line(format_args!(
        "hooks: UI file lookup {}, prompt icons {}, token resolver {}, icon source {}, hint update {}, button icons {}",
        ok(a),
        ok(b),
        ok(c),
        ok(d),
        ok(e),
        ok(f)
    ));
}

fn ok(b: bool) -> &'static str {
    if b { "redirected" } else { "NOT redirected" }
}

/// A C string (at most `max` bytes).
unsafe fn c_text(p: *const u8, max: usize) -> String {
    let mut n = 0;
    while n < max && *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf8_lossy(core::slice::from_raw_parts(p, n)).into_owned()
}

/// The action with this name hash: its name without INPUT_, or `ID_<index>` (as the ini names
/// an action with no known name).
fn action_by_hash(hash: u32) -> Option<String> {
    ACTION_NAMES.lines().find_map(|line| {
        let mut f = line.split('\t');
        let id = f.next()?;
        let h = u32::from_str_radix(f.next()?.trim_start_matches("0x"), 16).ok()?;
        if h != hash {
            return None;
        }
        match f.next().map(str::trim).and_then(|n| n.strip_prefix("INPUT_")) {
            Some(n) if !n.is_empty() => Some(String::from(n)),
            _ => {
                let i = usize::from_str_radix(id.trim_start_matches("0x"), 16).ok()?;
                Some(alloc::format!("ID_{i:03X}"))
            }
        }
    })
}

/// The action of a prompt token (`INPUT_X`, `INPUTHC_0x<hash>`, with `~` and `|...` around).
fn token_action(text: &str) -> Option<String> {
    let name = text.trim_start_matches('~');
    let name = &name[..name.find(['~', '|', ',']).unwrap_or(name.len())];
    if let Some(h) = name.strip_prefix("INPUTHC_0x") {
        return u32::from_str_radix(h, 16).ok().and_then(action_by_hash);
    }
    name.strip_prefix("INPUT_").filter(|n| !n.is_empty()).map(String::from)
}

/// Logs a token the runtime has no keycap rule for, once (`site`: which hook saw it; `found`: what
/// the game itself found).
fn log_unknown(token: &str, site: &str, found: impl core::fmt::Display) {
    let Some(mut guard) = STATE.try_lock() else { return };
    let Some(st) = guard.as_mut() else { return };
    if st.logged_tokens.len() < 300 && !st.logged_tokens.iter().any(|t| t == token) {
        st.logged_tokens.push(String::from(token));
        log::line(format_args!("keycaps: token {token} ({site}): no keycap rule; the game found {found}"));
    }
}

/// For confirmation tokens, use the UI's current scope as the hint is built.
fn confirm_uses_space(st: &State, action: &str) -> bool {
    use truekeys_controls::runtime;
    if icons::is_menu_accept(action) {
        (st.menu_space_alias && (st.state == "menu" || runtime::pause_menu_open(game_base())))
            || (action == "FRONTEND_ACCEPT"
                && runtime::file_hint_action(game_base()) == Some(action))
    } else {
        action == "FEED_MESSAGE_ACCEPT" && runtime::file_hint_action(game_base()) == Some(action)
    }
}

/// The key the player presses for `action` now (in this state, else in any).
fn key_now(st: &State, action: &str) -> Option<u16> {
    icons::key_for_action(&st.cfg, st.state, action).or_else(|| icons::key_for_action_anywhere(&st.cfg, action))
}

/// A picture for a token naming several actions (`INPUTHC_0x..,INPUTHC_0x..`) pressed together,
/// when their keys have one: the left + right mouse buttons -> both buttons lit.
fn combined_icon(st: &mut State, token: &str) -> Option<u32> {
    let body = token.trim_start_matches('~');
    let body = &body[..body.find(['~', '|']).unwrap_or(body.len())];
    if !body.contains(',') {
        return None;
    }
    let mut keys: Vec<u16> = body.split(',').filter_map(token_action).filter_map(|a| key_now(st, &a)).collect();
    keys.sort_unstable();
    keys.dedup();
    let (left, right) = (crate::config::key_code("Mouse1")?, crate::config::key_code("Mouse2")?);
    let icon = (keys.len() == 2 && keys.contains(&left) && keys.contains(&right)).then_some(BOTH_BUTTONS_ICON)?;
    if st.logged_tokens.len() < 300 && !st.logged_tokens.iter().any(|t| t == token) {
        st.logged_tokens.push(String::from(token));
        log::line(format_args!("keycaps: token {token} in {} -> both mouse buttons, icon {icon}", st.state));
    }
    Some(icon)
}

/// The keycap icon for `action` in the current state (None: no key, or no keycap for it).
fn keycap_for(st: &mut State, action: &str, token: &str) -> Option<u32> {
    if icons::fishing_reel_hint(token) {
        log_once("fishing reel hint", format_args!("keycaps: fishing reel {token} -> scroll icon {SCROLL_ICON}"));
        return Some(SCROLL_ICON);
    }

    if (action == "GAME_MENU_ACCEPT" && truekeys_controls::runtime::picker_space_hint())
        || confirm_uses_space(st, action)
    {
        return icons::space_keycap(&st.keycaps);
    }
    let state = st.state;
    // A `layer:` section that is on (the radio menu's [radio]) decides first; a wheel notch there
    // shows the scroll wheel picture. Not cached: layers come and go.
    let layers: Vec<&str> = st.cfg.sections.iter().map(|s| s.name.as_str()).filter(|n| truekeys_controls::runtime::layer_on(n)).collect();
    if !layers.is_empty() {
        // A prompt asking for another name of the same input (the radio menu's rail asks for
        // the menu-wide right stick; the ini binds the quick-select one).
        let same = SAME_INPUT.iter().find(|(asked, _)| *asked == action).map_or(action, |&(_, bound)| bound);
        if let Some((held, key)) = icons::nested_layer_key_for_action(&st.cfg, &layers, same) {
            if held == 0x02 && (key == crate::config::WHEEL_UP || key == crate::config::WHEEL_DOWN) {
                return Some(RIGHT_SCROLL_ICON);
            }
        }
    }
    if let Some(key) = icons::layer_key_for_action(&st.cfg, &layers, action) {
        return if key == crate::config::WHEEL_UP || key == crate::config::WHEEL_DOWN {
            Some(SCROLL_ICON)
        } else {
            st.keycaps.iter().position(|&c| c == key).map(|i| icons::KEYCAP_BASE + i as u32)
        };
    }
    if let Some(icon) = combined_icon(st, token) {
        return Some(icon);
    }
    let (tabs, accept) = truekeys_controls::runtime::shop_hints();
    if let Some(key) = icons::shop_hint_key(action, tabs, accept) {
        return st.keycaps.iter().position(|&c| c == key).map(|i| icons::KEYCAP_BASE + i as u32);
    }
    if let Some(&c) = st.caps.get(&(String::from(action), state)) {
        return c;
    }
    // A key for the action in this state; else in any state (a minigame can take the player's
    // controls while its prompt is up: the rev ring asks for the car's accelerate in "foot").
    let key = icons::key_for_action(&st.cfg, state, action).or_else(|| icons::key_for_action_anywhere(&st.cfg, action));
    let cap = key.and_then(|k| st.keycaps.iter().position(|&c| c == k)).map(|i| icons::KEYCAP_BASE + i as u32);
    if st.caps.len() > 2000 {
        st.caps.clear();
    }
    st.caps.insert((String::from(action), state), cap);
    if st.logged_tokens.len() < 300 && !st.logged_tokens.iter().any(|t| t == token) {
        st.logged_tokens.push(String::from(token));
        let shown = key.map(crate::config::key_name).unwrap_or_else(|| String::from("-"));
        log::line(format_args!("keycaps: token {token} ({action}) in {state} -> key {shown}, icon {cap:?}"));
    }
    cap
}

unsafe extern "system" fn icon_resolve(this: usize, token: *const u8, list: *mut u32) -> u8 {
    let base = game_base();
    let orig: unsafe extern "system" fn(usize, *const u8, *mut u32) -> u8 = core::mem::transmute(base + ICON_RESOLVE as usize);
    let r = orig(this, token, list);
    if token.is_null() || list.is_null() {
        return r;
    }
    let text = c_text(token, 96);
    let Some(action) = token_action(&text) else {
        let count = (list.cast::<u8>().add(0x18).cast::<u32>().read() as usize).min(6);
        if let Some(id) = group_icon(&text) {
            if r == 0 || count == 0 {
                list.write(id);
                list.cast::<u8>().add(0x18).cast::<u32>().write(1);
                list.cast::<u8>().add(0x1C).cast::<u32>().write(5);
                log_unknown(&text, "resolver", alloc::format!("{r}; given group icon {id}"));
                return 1;
            }
        }
        let ids: Vec<u32> = (0..count).map(|i| list.add(i).read()).collect();
        log_unknown(&text, "resolver", alloc::format!("{r}, icons {ids:?}"));
        return r;
    };
    let count_at = list.cast::<u8>().add(0x18).cast::<u32>();
    let kind_at = list.cast::<u8>().add(0x1C).cast::<u32>();
    let count = (count_at.read() as usize).min(6);
    let cap = {
        let Some(mut guard) = STATE.try_lock() else { return r };
        let Some(st) = guard.as_mut() else { return r };
        if st.url.is_none() {
            return r;
        }
        refresh(st);
        keycap_for(st, &action, &text)
    };
    match cap {
        Some(id) if r == 0 || count == 0 || (id == SCROLL_ICON && icons::fishing_reel_hint(&text)) => {
            list.write(id);
            count_at.write(1);
            kind_at.write(5);
            1
        }
        Some(id) if count == 1 => {
            list.write(id);
            r
        }
        // Several icons that are all the same button (a hold prompt's ring draws them): each one
        // becomes the keycap. Different buttons (a combo) stay as the game has them.
        Some(id) if count > 1 => {
            let ids: Vec<u32> = (0..count).map(|i| list.add(i).read()).collect();
            let same = ids.iter().all(|&i| i == ids[0]);
            log_once(&alloc::format!("resolver {text} {count}"), format_args!("keycaps: token {text} ({action}): {count} icons {ids:?}{}", if same { alloc::format!(" -> {id} each") } else { String::from(", different buttons: left as they are") }));
            if same {
                for i in 0..count {
                    list.add(i).write(id);
                }
            }
            r
        }
        _ => r,
    }
}

/// The builder's "controller input -> button icon": the game's icon, then the keycap the current
/// state's map gives that button (as the prompt lists get), so a list built here shows keys too.
unsafe extern "system" fn button_icon(input: u32, a: u8, b: u8) -> i32 {
    let base = game_base();
    let orig: unsafe extern "system" fn(u32, u8, u8) -> i32 = core::mem::transmute(base + BUTTON_ICON as usize);
    let id = orig(input, a, b);
    if id < 0 {
        return id;
    }
    let Some(guard) = STATE.try_lock() else { return id };
    let Some(st) = guard.as_ref() else { return id };
    if st.url.is_none() {
        return id;
    }
    if id == 30 && truekeys_controls::runtime::picker_space_hint() {
        if let Some(keycap) = icons::picker_accept_keycap(&st.keycaps, id as u32) {
            return keycap as i32;
        }
    }
    let Some(&(_, mut to)) = st.map.iter().find(|(from, _)| *from == id as u32) else { return id };
    let state = st.state;
    // The throttle key (W, whose wheel sets the level): "W + wheel" on the prompts built here (the
    // revving ring).
    let key = to.checked_sub(icons::KEYCAP_BASE).and_then(|i| st.keycaps.get(i as usize).copied());
    if key == Some(0x57) && icons::wheel_level_key(&st.cfg, state) == Some(0x57) {
        to = W_SCROLL_ICON;
    }
    drop(guard);
    // How often prompts are built here (once, or every frame while shown): the first calls, timed.
    static CALLS: AtomicU32 = AtomicU32::new(0);
    if CALLS.fetch_add(1, Ordering::Relaxed) < 60 {
        log::line(format_args!("keycaps: button list {id} (input {input:#x}) in {state} -> {to}"));
    }
    log_once(&alloc::format!("button {state} {id}"), format_args!("keycaps: button icon {id} (input {input:#x}) in {state} -> {to}"));
    to as i32
}

/// Logs a line once per `key` (a handful of rare cases).
fn log_once(key: &str, line: core::fmt::Arguments) {
    static SEEN: Lock<Vec<String>> = Lock::new(Vec::new());
    let Some(mut seen) = SEEN.try_lock() else { return };
    if seen.len() < 200 && !seen.iter().any(|k| k == key) {
        seen.push(String::from(key));
        log::line(line);
    }
}

type IconSource = unsafe extern "system" fn(usize, *const u8, usize, *mut u32, usize, usize, usize, usize, usize, usize, usize) -> i32;

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn icon_source(this: usize, name: *const u8, len: usize, list: *mut u32, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize, g: usize) -> i32 {
    let base = game_base();
    let orig: IconSource = core::mem::transmute(base + ICON_SOURCE as usize);
    let n = orig(this, name, len, list, a, b, c, d, e, f, g);
    if name.is_null() || list.is_null() {
        return n;
    }
    let text = c_text(name, 96);
    let Some(action) = token_action(&text) else {
        if n > 0 {
            return n;
        }
        if let Some(id) = group_icon(&text) {
            list.write(id);
            list.cast::<u8>().add(0x18).cast::<u32>().write(1);
            list.cast::<u8>().add(0x1C).cast::<u32>().write(5);
            log_unknown(&text, "icon source", alloc::format!("{n} icons; given group icon {id}"));
            return 1;
        }
        log_unknown(&text, "icon source", alloc::format!("{n} icons"));
        return n;
    };
    let cap = {
        let Some(mut guard) = STATE.try_lock() else { return n };
        let Some(st) = guard.as_mut() else { return n };
        if st.url.is_none() {
            return n;
        }
        refresh(st);
        keycap_for(st, &action, &text)
    };
    let Some(id) = cap else { return n };
    // The game found its own icons (a controller button): the keycap instead. Before, only an
    // empty result was filled, so a hold prompt's ring kept the controller's button.
    if n > 0 {
        let ids: Vec<u32> = (0..(n as usize).min(6)).map(|i| list.add(i).read()).collect();
        log_once(&alloc::format!("source {text}"), format_args!("keycaps: icon source {text} ({action}): the game's icons {ids:?} -> {id}"));
    }
    list.write(id);
    list.cast::<u8>().add(0x18).cast::<u32>().write(1);
    list.cast::<u8>().add(0x1C).cast::<u32>().write(5);
    1
}

/// Points the icon source's vtable slot at `to` when it holds `from`.
unsafe fn swap_slot(base: usize, from: usize, to: usize) -> bool {
    let slot = (base + ICON_SOURCE_SLOT as usize) as *mut usize;
    if slot.read_volatile() != from {
        log::line(format_args!("hook: icon source slot holds {:#x}, not the stock function; left alone", slot.read_volatile()));
        return false;
    }
    let vp = win::VIRTUAL_PROTECT.get();
    if vp == 0 {
        return false;
    }
    let protect: extern "system" fn(usize, usize, u32, *mut u32) -> i32 = core::mem::transmute(vp);
    let mut old = 0u32;
    if protect(slot as usize, 8, 0x04, &mut old) == 0 {
        return false;
    }
    slot.write_volatile(to);
    let mut unused = 0u32;
    protect(slot as usize, 8, old, &mut unused);
    true
}

fn refresh_confirmation_hint(widget: usize, token: &str, fingerprint: u64, now: u64) -> bool {
    let name = token.trim_start_matches('~');
    let name = &name[..name.find(['~', '|', ',']).unwrap_or(name.len())];
    let action = match name {
        "INPUT_FRONTEND_ACCEPT" | "INPUTHC_0xc7b5340a" => Some("FRONTEND_ACCEPT"),
        "INPUT_FRONTEND_RDOWN" | "INPUTHC_0x5734a944" => Some("FRONTEND_RDOWN"),
        "INPUT_GAME_MENU_ACCEPT" | "INPUTHC_0x43dbf61f" => Some("GAME_MENU_ACCEPT"),
        "INPUT_MAP_MENU_ACCEPT" | "INPUTHC_0x8dddc16e" => Some("MAP_MENU_ACCEPT"),
        "INPUT_FEED_MESSAGE_ACCEPT" | "INPUTHC_0x79767699" => Some("FEED_MESSAGE_ACCEPT"),
        _ => None,
    };
    let use_space = if let Some(action) = action {
        let Some(st) = STATE.try_lock() else { return false };
        st.as_ref().is_some_and(|st| st.url.is_some() && confirm_uses_space(st, action))
    } else {
        false
    };
    let Some(mut seen) = CONFIRM_HINTS.try_lock() else { return false };
    let last = CONFIRM_HINTS_LAST_ACTIVE.load(Ordering::Relaxed);
    if now.saturating_sub(last) >= 1_000 {
        seen.clear();
    }
    if use_space {
        CONFIRM_HINTS_LAST_ACTIVE.store(now, Ordering::Relaxed);
    }
    let prior = seen.iter().position(|&(w, _)| w == widget);
    match (prior, use_space) {
        (Some(i), true) if seen[i].1 == fingerprint => return false,
        (Some(i), true) => seen[i].1 = fingerprint,
        (Some(i), false) => { seen.swap_remove(i); }
        (None, false) => return false,
        (None, true) => {
            if seen.len() >= 32 {
                seen.clear();
            }
            seen.push((widget, fingerprint));
        }
    }
    if seen.is_empty() {
        CONFIRM_HINTS_LAST_ACTIVE.store(0, Ordering::Relaxed);
    }
    true
}

unsafe extern "system" fn hint_pre_update(w: usize, b: usize) -> u64 {
    let base = game_base();
    let orig: unsafe extern "system" fn(usize, usize) -> u64 = core::mem::transmute(base + HINT_PRE_UPDATE as usize);
    let r = orig(w, b);
    if w == 0 {
        return r;
    }
    // Widget: token C string at +0x160, flags +0x14C, icon count +0x1C8.
    let flags = (w as *const u8).add(0x14C).cast::<u32>().read_unaligned();
    let count = (w as *const u8).add(0x1C8).cast::<i32>().read_unaligned();
    let now = win::now_ms();
    let last = CONFIRM_HINTS_LAST_ACTIVE.load(Ordering::Relaxed);
    let check_confirm = truekeys_controls::runtime::paused_hint_scan()
        || (last != 0 && now.saturating_sub(last) < 1_000);
    if flags & 0x600 != 0 || (!check_confirm && (count != 0 || flags & 2 != 0)) {
        return r;
    }
    let tok_p = (w as *const u8).add(0x160).cast::<usize>().read_unaligned();
    if tok_p < 0x10000 || truekeys_host::sys::query(tok_p).is_none_or(|q| !q.readable()) {
        return r;
    }
    let tok = c_text(tok_p as *const u8, 96);
    let th = tok.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3));
    let confirm_refresh = check_confirm && refresh_confirmation_hint(w, &tok, th, now);
    let nudge = confirm_refresh || count == 0 && flags & 2 == 0 && tok.trim_start_matches('~').starts_with("INPUT") && {
        let Some(mut seen) = HINTS.try_lock() else { return r };
        if seen.len() > 256 {
            seen.clear();
        }
        let i = match seen.iter().position(|e| e.0 == w) {
            Some(i) => i,
            None => {
                seen.push((w, th, 0, 0));
                seen.len() - 1
            }
        };
        let e = &mut seen[i];
        if e.1 != th {
            *e = (w, th, 0, 0);
        }
        let go = now.wrapping_sub(e.2) >= 1000;
        if go {
            e.2 = now;
            e.3 = e.3.saturating_add(1);
            if e.3 == 1 {
                log::line(format_args!("keycaps: hint {tok:?} has no icons; marked for rebuild"));
            }
        }
        go
    };
    if nudge {
        let mark: unsafe extern "system" fn(usize, u32) = core::mem::transmute(base + UI_MARK_DIRTY as usize);
        mark(w, 0x400);
        mark(w, 0x200);
    }
    r
}
