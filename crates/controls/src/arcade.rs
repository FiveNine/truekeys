//! The JoySystem arcade shooting games (hunter, twinshooter): the mouse moves the crosshair.
//!
//! Their buttons are ordinary actions, already bound (hunter: Mouse1 shoots, Mouse2 reloads,
//! Q / Tab change weapon; twinshooter: Q reloads, Mouse2 is its power, Tab changes weapon —
//! `MINIGAME_ARCADE_HUNTER_*` / `MINIGAME_ARCADE_TWINSHOOTER_*` in the generated [native]
//! lines). Aiming uses the MINIGAME_ARCADE_HUNTER_CROSSHAIR_X/Y pair,
//! ID_2EF / ID_2F0 (bound to both sticks at once), and nothing fed that pair, so the
//! crosshair stayed put and the mouse turned the camera behind the minigame instead (#147).
//!
//! That pair is the one, confirmed in game: feeding meditation's script right pair
//! (ID_2BB / ID_2BC, [`crate::meditation`]) alone did not move the crosshair, and when all
//! three candidate pairs were fed at once the read log showed the game reading only
//! ID_2EF / ID_2F0, never the script left pair (0x2B9 / 0x2BA) or the right pair. So the
//! mouse feeds ID_2EF / ID_2F0 alone. Each game is told by its own actions being active on
//! foot (lib.rs, `action_active`), with a short grace so a flicker between contexts doesn't
//! hand the mouse back to the camera; meditation and the lockpick minigames keep priority.
//! The hunter is verified in game; the twinshooter takes the same path and still wants its
//! own confirmation.
//!
//! The game takes the pair as stick velocity: the deflection is the crosshair's speed, so a
//! held deflection keeps it moving (confirmed in game: a held near-centre value drifted
//! constantly). The mouse therefore feeds a deflection made from its counts — nothing owed,
//! nothing held. An earlier curve that owed push-time after the mouse stopped (cable.rs's
//! stick) felt like air hockey: the crosshair slid on and was hard to place. This frame's
//! counts alone stopped dry but would not move straight: at a slow, steady hand speed the
//! counts arrive sparse and uneven (0, 1, 0, 2, 0, 1... — polling against frame times), so a
//! per-frame curve pulsed the crosshair's speed and it stepped instead of gliding. So the
//! deflection is made from the counts of the last few frames averaged (see [`Aim`]): a
//! steady hand, however sparse its counts, gives a steady deflection, and a real stop still
//! lands on exactly zero within a couple of frames, no glide.
//!
//! The vertical axis needs a lift the horizontal doesn't: with the same curve both ways the
//! horizontal moved straight in game while the vertical still stepped at a slow steady hand
//! speed — the game's vertical dead zone / crosshair speed scale is evidently less forgiving
//! (and vertical hand counts run sparser). So Y counts get a fixed gain before the curve
//! ([`Y_GAIN`]), on top of `[mouse] vertical_sensitivity`, which the aim respects as the
//! camera does. X is unchanged: it was confirmed good as it was.

use alloc::string::String;
use alloc::vec::Vec;

/// The game's native arcade buttons and the optional fire key already have
/// a job here. Keep their on-foot aliases out until the same press ends.
#[derive(Default)]
pub struct Buttons(Vec<u16>);

impl Buttons {
    pub fn step(&mut self, cfg: &crate::config::Config, active: bool, held: &mut Vec<u16>) {
        if active {
            self.0.clear();
            self.0.extend(held.iter().copied().filter(|&c| {
                cfg.mouse.arcade_fire_key == Some(c) || cfg.keybind.iter().any(|(name, key)| {
                    *key == c && (name.starts_with("MINIGAME_ARCADE_")
                        || (name == "ATTACK" && crate::config::is_mouse_button(c)))
                })
            }));
        } else if !self.0.is_empty() {
            self.0.retain(|c| held.contains(c));
            held.retain(|c| !self.0.contains(c));
        }
    }

    pub fn owns(&self, key: u16) -> bool {
        self.0.contains(&key)
    }
}

/// MINIGAME_ARCADE_HUNTER_RELOAD / _SHOOT / _WEAPON_NEXT / _WEAPON_PREV: active only while the
/// minigame is open, so any of them tells it apart from walking around.
pub const RELOAD: usize = 0x2ED;
pub const SHOOT: usize = 0x2EE;
pub const WEAPON_NEXT: usize = 0x2F1;
pub const WEAPON_PREV: usize = 0x2F2;
pub const ACTIONS: [usize; 4] = [RELOAD, SHOOT, WEAPON_NEXT, WEAPON_PREV];

/// The aim axes the minigame reads: ID_2EF left / right, ID_2F0 up / down (bound to
/// both sticks; the only pair the game read in game, see the module docs).
pub const AIM_X: usize = 0x2EF;
pub const AIM_Y: usize = 0x2F0;

/// A JoySystem arcade game, told by its own actions being active.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    Hunter,
    Twinshooter,
    Survivor,
    BeatEmUp,
}

/// What the mouse is in a game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AimKind {
    /// A crosshair the right stick moves (hunter): [`Aim`] on ID_2EF / ID_2F0.
    Crosshair,
    /// A twin-stick shooter's right stick (survivor, twinshooter): its direction is where the
    /// player shoots, and pushing it shoots ([`Stick`]).
    Stick,
    /// Nothing: the game has no aim (beat 'em up); the mouse just doesn't turn the camera
    /// behind it. It is told only so its reads are logged.
    None,
}

impl Game {
    /// Detection order: hunter first, so a context overlap never steals its mouse aim.
    pub const ALL: [Game; 4] = [Game::Hunter, Game::Twinshooter, Game::Survivor, Game::BeatEmUp];

    pub fn name(self) -> &'static str {
        match self {
            Game::Hunter => "hunter",
            Game::Twinshooter => "twinshooter",
            Game::Survivor => "survivor",
            Game::BeatEmUp => "beat_em_up",
        }
    }

    /// The game's own actions, active only while it is open.
    pub fn actions(self) -> &'static [usize] {
        match self {
            Game::Hunter => &ACTIONS,
            // MINIGAME_ARCADE_TWINSHOOTER_RELOAD / _POWER / _WEAPON_NEXT.
            Game::Twinshooter => &[0x2F3, 0x2F4, 0x2F5],
            // MINIGAME_ARCADE_SURVIVOR_SPRINT / _PICKUP / _MEDKIT.
            Game::Survivor => &[0x327, 0x328, 0x329],
            // MINIGAME_ARCADE_BEAT_EM_UP_PICKUP / _DROP / _DEFEND.
            Game::BeatEmUp => &[0x2EA, 0x2EB, 0x2EC],
        }
    }

    /// What the mouse drives in the game. `twinshooter_crosshair`: `[mouse] arcade_twinshooter =
    /// crosshair` (the hunter's path, as before) instead of the stick.
    pub fn aim(self, twinshooter_crosshair: bool) -> AimKind {
        match self {
            Game::Hunter => AimKind::Crosshair,
            Game::Twinshooter if twinshooter_crosshair => AimKind::Crosshair,
            Game::Twinshooter | Game::Survivor => AimKind::Stick,
            Game::BeatEmUp => AimKind::None,
        }
    }

    /// Whether the fire key's own actions (Mouse1: ATTACK) are held back while it pushes the
    /// stick, and the stick wobbles. Survivor's game, Street Trash 3, shot once and stopped
    /// with ATTACK held and keeps shooting without it; the twinshooter's (Time Jackers) needs
    /// ATTACK to shoot at all (both confirmed in game).
    pub fn shuts_fire(self) -> bool {
        self == Game::Survivor
    }

    /// Time Jackers needs ATTACK along with the aim axes. When the player
    /// moves its fire key, the native mouse press must follow it too. Only
    /// mouse buttons go through our queue. Leave physical keyboard bindings
    /// and a deliberately unbound ATTACK alone.
    pub fn twin_fire(self, cfg: &crate::config::Config) -> Option<(u16, u16)> {
        if self != Game::Twinshooter || cfg.mouse.arcade_twinshooter_crosshair {
            return None;
        }
        let fire = cfg.mouse.arcade_fire_key?;
        let attack = cfg.keybind.iter().find_map(|(name, key)| (name == "ATTACK").then_some(*key))?;
        (fire != attack && crate::config::is_mouse_button(attack)).then_some((fire, attack))
    }

    /// The stick pair fed when the game has read none of [`STICK_PAIRS`] yet.
    /// Both twin-stick games read ID_335 / ID_334 in game (the run6 log: survivor and
    /// twinshooter alike), so that pair is fed from the first frame, before any read is seen.
    pub fn default_stick(self) -> (usize, usize) {
        STICK_PAIRS[0]
    }
}

/// Right-stick pairs (x, y) a twin-stick game may aim with, in the order they are preferred.
/// Top-down aim, minigame rotation, native script axes and hunter crosshair.
/// Keep the hunter pair last since it can also be used for movement.
pub const STICK_PAIRS: [(usize, usize); 4] = [(0x335, 0x334), (0x32E, 0x32F), (0x2BB, 0x2BC), (AIM_X, AIM_Y)];
/// The game's own right stick, LOOK_LR / LOOK_UD: Street Trash 3 (told as survivor: it reads
/// survivor's sprint and medkit) keeps reading it with ATTACK besides ID_335 / ID_334 (the run8
/// log), and doesn't shoot with ID_335 / ID_334 alone. In the arcade the camera is off, so the
/// mouse fed it nothing. Fed with the stick too whenever the game reads it.
pub const LOOK_PAIR: (usize, usize) = (0x006, 0x007);
/// Left-stick pairs a game may move with, watched only so the log can tell what it reads.
pub const MOVE_PAIRS: [(usize, usize); 4] = [(0x337, 0x336), (0x2F6, 0x2F7), (0x290, 0x291), (0x32C, 0x32D)];

/// The axes watched while an arcade game is open (hooks.rs `learn::read`, ARCADE_READS).
pub fn watches_action(id: usize) -> bool {
    STICK_PAIRS.iter().chain(MOVE_PAIRS.iter()).chain([LOOK_PAIR].iter()).any(|&(x, y)| id == x || id == y)
}

/// The stick pairs to feed: the first three of [`STICK_PAIRS`] the game read lately (the
/// dedicated right sticks), else the game's default pair.
pub fn stick_targets(game: Game, read: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = STICK_PAIRS[..3].iter().copied()
        .filter(|&(x, y)| read(x) || read(y))
        .collect();
    if pairs.is_empty() {
        pairs.push(game.default_stick());
    }
    if read(LOOK_PAIR.0) || read(LOOK_PAIR.1) {
        pairs.push(LOOK_PAIR);
    }
    pairs
}

/// The watched axes the game read lately, named for the log ("ID_334 ID_335 ...").
pub fn reads_line(read: impl Fn(usize) -> bool) -> String {
    let mut ids: Vec<usize> = STICK_PAIRS.iter().chain(MOVE_PAIRS.iter()).chain([LOOK_PAIR].iter())
        .flat_map(|&(x, y)| [x, y])
        .filter(|&id| read(id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return String::from("none");
    }
    let mut s = String::new();
    for id in ids {
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str(&alloc::format!("ID_{id:03X}"));
    }
    s
}

/// Mouse counts in one 60 fps frame worth full deflection, at sensitivity 1. A fast sweep
/// (32+ counts a frame) saturates; ordinary aiming (5-20) lands mid-range; a slow steady
/// half count a frame still deflects ~0.13, clear of a stick dead zone.
const FULL_COUNTS: f32 = 32.0;
/// The frame the counts are normalised to, so the feel doesn't change with the frame rate.
const FRAME_MS: f32 = 1000.0 / 60.0;
/// How many frames of counts are averaged. Four frames (~66 ms at 60 fps) turn the sparse
/// counts of a slow steady move (0, 1, 0, 1...) into their true average, so the crosshair
/// moves at one speed instead of stepping; the window is short enough that a stop or a turn
/// is felt within a couple of frames (see the empty-frame rule in [`Aim::step`]).
const WINDOW: usize = 4;
/// The frames the speed shape's window keeps.
const MAX_SMOOTHING: usize = WINDOW;
/// Position: with the mouse still, a frame paying back less than this many counts is the end of
/// the move (a dead stop). The counts come in unevenly (raw input against the game's frames; at
/// the game's ~35 fps a frame is ~28 ms), so an empty frame mid-move is no stop: stopping on
/// empty frames braked the crosshair and made it stutter.
const POSITION_REST: f32 = 0.15;
/// Position: a cross-axis component under this share of the main one is hand wobble, taken off
/// (softly, back to whole at twice the share), so a sideways sweep stays level and an up / down
/// one stays upright; a real diagonal (more than ~10 degrees) keeps its direction.
const STRAIGHTEN: f32 = 0.18;
/// Counts stored per frame are capped here, so one huge flick doesn't keep deflecting from
/// inside the window after the hand has stopped; the flick itself still saturates through
/// the instant path in [`Aim::step`].
const WINDOW_CAP: i32 = 24;
/// A frame with at least this many counts (normalised) attacks instantly instead of waiting
/// for the window to fill: a sweep or a hard turn must not lag the hand. Below it, the
/// window average is the steadier signal. (12, not higher: a brisk flick to a nearby target
/// should answer on its first frame too, and a steady move that fast reads the same through
/// the window anyway.)
const INSTANT_COUNTS: f32 = 12.0;
/// The vertical axis's extra gain over the horizontal (see the module docs): Y counts are
/// scaled by this, times `[mouse] vertical_sensitivity`, before the curve. 1.5 lifts a slow
/// half count a frame at sensitivity 0.7 from ~0.10 to ~0.13 deflection — the horizontal
/// value that already moves smoothly — without making ordinary vertical aiming jumpy
/// (5 counts a frame: ~0.33 horizontal, ~0.41 vertical).
const Y_GAIN: f32 = 1.5;

/// Square root without libm (Newton steps from a bit-level guess, as in lib.rs).
fn sqrt(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut x = f32::from_bits((v.to_bits() >> 1) + 0x1FBD_1DF5);
    for _ in 0..3 {
        x = 0.5 * (x + v / x);
    }
    x
}

/// Counts per 60 fps frame as a deflection. The square root lifts slow, precise movement
/// clear of a stick dead zone without a coarse minimum push, and the top end saturates.
fn curve(per_frame: f32, sensitivity: f32) -> f32 {
    let t = per_frame.abs() * sensitivity / FULL_COUNTS;
    if t >= 1.0 {
        return per_frame.signum();
    }
    per_frame.signum() * sqrt(t)
}

/// How the crosshair's deflection follows the mouse (`[mouse] arcade_aim_mode`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    /// The square-root curve (as first confirmed in game): slow moves are lifted clear of the
    /// dead zone, so the crosshair's speed grows slower than the hand's.
    Speed,
    /// Linear past the game's dead zone (`deadzone`, the deflection where the crosshair starts
    /// to move): the crosshair's speed follows the hand's speed one to one, so how far it goes
    /// follows how far the mouse goes, as a pointer does. Steadier and more precise when the
    /// dead zone is right; with one too small, slow moves stall, too large, they jump.
    Position { deadzone: f32, smoothing_ms: u64 },
}

/// Counts per 60 fps frame worth full deflection in [`Shape::Position`] at sensitivity 1.
const LINEAR_FULL_COUNTS: f32 = 20.0;

/// Counts per 60 fps frame as a deflection, [`Shape::Position`]: zero stays zero; anything
/// else starts at the dead zone and grows linearly to full at [`LINEAR_FULL_COUNTS`].
fn linear(per_frame: f32, sensitivity: f32, deadzone: f32) -> f32 {
    if per_frame == 0.0 {
        return 0.0;
    }
    let t = per_frame.abs() * sensitivity / LINEAR_FULL_COUNTS;
    if t >= 1.0 {
        return per_frame.signum();
    }
    per_frame.signum() * (deadzone + (1.0 - deadzone) * t)
}

impl Shape {
    fn apply(self, per_frame: f32, sensitivity: f32) -> f32 {
        match self {
            Shape::Speed => curve(per_frame, sensitivity),
            Shape::Position { deadzone, .. } => linear(per_frame, sensitivity, deadzone),
        }
    }
}

/// [`Shape::Position`] on both axes at once: the window's average counts per frame (y already
/// scaled by the vertical sensitivity). The move is taken as one vector, so the dead zone is
/// added along its direction and not to each axis (a sideways sweep with a count of wobble up
/// or down would otherwise get the dead zone on its vertical too and drift diagonally), and a
/// cross-axis component that small is taken off first ([`STRAIGHTEN`]). No vertical lift here:
/// the dead zone is added on every direction already.
fn position((mut x, mut y): (f32, f32), sensitivity: f32, deadzone: f32) -> (f32, f32) {
    // The minor component: 0 up to STRAIGHTEN of the major, back to itself at twice that,
    // linear between (continuous, and a diagonal past ~20 degrees is untouched).
    let straighten = |minor: f32, major: f32| {
        let (m, k) = (minor.abs(), STRAIGHTEN * major);
        if m >= 2.0 * k { minor } else { minor.signum() * (2.0 * (m - k)).max(0.0) }
    };
    let (ax, ay) = (x.abs(), y.abs());
    if ax >= ay {
        y = straighten(y, ax);
    } else {
        x = straighten(x, ay);
    }
    let mag = sqrt(x * x + y * y);
    if mag == 0.0 {
        return (0.0, 0.0);
    }
    let out = linear(mag, sensitivity, deadzone);
    (x / mag * out, y / mag * out)
}

/// The mouse as the hunter minigame's aim: the last [`WINDOW`] frames of counts (and their
/// lengths), averaged before the curve so a slow steady move deflects steadily however its
/// counts are spread over frames. Reset (Default) when the minigame opens or closes.
#[derive(Clone, Copy, Default)]
pub struct Aim {
    /// (dx, dy, dt_ms), oldest first; only the first `n` are filled.
    hist: [(i32, i32, u64); MAX_SMOOTHING],
    n: usize,
    /// Frames in a row with no counts on either axis.
    empty: u32,
    /// Position: the counts the crosshair still owes (x, y; y scaled by the vertical sensitivity).
    owed: (f32, f32),
}

impl Aim {
    /// One frame: the mouse's counts (right +, down +), the sensitivity, the vertical
    /// sensitivity (`[mouse] vertical_sensitivity`), the frame's length. The values fed to
    /// (AIM_X, AIM_Y).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn step(&mut self, counts: (i32, i32), sensitivity: f32, vertical: f32, dt_ms: u64) -> (f32, f32) {
        self.step_with(counts, sensitivity, vertical, dt_ms, Shape::Speed)
    }

    /// [`Aim::step`] with the deflection's [`Shape`].
    pub fn step_with(&mut self, (dx, dy): (i32, i32), sensitivity: f32, vertical: f32, dt_ms: u64, shape: Shape) -> (f32, f32) {
        if let Shape::Position { deadzone, smoothing_ms } = shape {
            return self.step_position((dx, dy), sensitivity, vertical, dt_ms, deadzone, smoothing_ms);
        }
        let dt = dt_ms.clamp(4, 50);
        if dx == 0 && dy == 0 {
            if self.n == 0 {
                return (0.0, 0.0);
            }
            self.empty += 1;
            // Empty frames after a real move are a stop: forget the window so it lands dry
            // instead of gliding while old counts drain — at once after a fast move (its
            // counts rarely gap mid-move), after two empties after a slower one. A slow
            // steady move also empties pairs of frames, but its window average is small,
            // so it is left alone to average out (its tail is under any dead zone).
            if self.empty >= 1 {
                let (mut sx, mut sy, mut st) = (0i32, 0i32, 0u64);
                for &(hx, hy, ht) in &self.hist[..self.n] {
                    sx += hx;
                    sy += hy;
                    st += ht;
                }
                let avg = |sum: i32| (sum as f32 * FRAME_MS / st as f32).abs();
                let peak = avg(sx).max(avg(sy));
                if peak >= 8.0 || (self.empty >= 2 && peak >= 2.0) {
                    self.n = 0;
                    return (0.0, 0.0);
                }
            }
        } else {
            self.empty = 0;
        }
        while self.n >= WINDOW {
            self.hist.copy_within(1.., 0);
            self.n -= 1;
        }
        self.hist[self.n] = (dx.clamp(-WINDOW_CAP, WINDOW_CAP), dy.clamp(-WINDOW_CAP, WINDOW_CAP), dt);
        self.n += 1;
        // The window's average counts per 60 fps frame, per axis (dt-aware, so the same
        // hand speed deflects the same at any frame rate).
        let (mut sx, mut sy, mut st) = (0i32, 0i32, 0u64);
        for &(hx, hy, ht) in &self.hist[..self.n] {
            sx += hx;
            sy += hy;
            st += ht;
        }
        let avg = |sum: i32| sum as f32 * FRAME_MS / st as f32;
        let axis = |counts: i32, sum: i32, gain: f32| {
            let now = counts as f32 * FRAME_MS / dt as f32;
            // A sweep or hard turn attacks at once; anything slower takes the window's
            // steadier average. (A steady fast move reads the same either way.)
            if now.abs() >= INSTANT_COUNTS && now.abs() > avg(sum).abs() {
                shape.apply(now, sensitivity * gain)
            } else {
                shape.apply(avg(sum), sensitivity * gain)
            }
        };
        (axis(dx, sx, 1.0), axis(dy, sy, Y_GAIN * vertical))
    }

    /// [`Shape::Position`], by distance and time rather than by frames: every count the mouse
    /// moves is owed to the crosshair, and the crosshair pays it back at a speed that makes it
    /// catch up in about `smoothing_ms` (an exponential catch-up, worked out from each frame's
    /// real length). A steady hand gives a steady speed however its counts are spread over
    /// frames, an empty frame only lets the crosshair catch up a little more (it doesn't brake),
    /// and when the mouse stops the crosshair eases to a stop exactly as far as the mouse went.
    /// What is owed is capped near what full deflection pays back in that time, so a hard flick
    /// saturates without leaving a long slide behind.
    fn step_position(&mut self, (dx, dy): (i32, i32), sensitivity: f32, vertical: f32, dt_ms: u64, deadzone: f32, smoothing_ms: u64) -> (f32, f32) {
        let dt = dt_ms.clamp(1, 100) as f32;
        let tau = smoothing_ms.clamp(5, 250) as f32;
        let (ox, oy) = (self.owed.0 + dx as f32, self.owed.1 + dy as f32 * vertical);
        // Full deflection's counts per 60 fps frame, as linear() takes them.
        let full = LINEAR_FULL_COUNTS / sensitivity.max(0.01);
        // (In steady motion at v counts per 60 fps frame, what is owed is v * (tau + dt) / FRAME_MS.)
        let cap = full * (tau + dt) / FRAME_MS * 1.2;
        let len = sqrt(ox * ox + oy * oy);
        let (ox, oy) = if len > cap { (ox / len * cap, oy / len * cap) } else { (ox, oy) };
        // This frame's share of what is owed: 1 - e^(-dt/tau), as dt / (tau + dt) (stable at
        // any frame length).
        let share = dt / (tau + dt);
        let (px, py) = (ox * share, oy * share);
        self.owed = (ox - px, oy - py);
        if dx == 0 && dy == 0 && px * px + py * py < POSITION_REST * POSITION_REST {
            // Nothing left worth a move: a dead stop.
            self.owed = (0.0, 0.0);
            return (0.0, 0.0);
        }
        // What is paid this frame, as counts per 60 fps frame (vertical already scaled).
        let per = FRAME_MS / dt;
        position((px * per, py * per), sensitivity, deadzone)
    }
}

/// Mouse counts that swing the stick from the centre to its rim, at sensitivity 1.
const STICK_COUNTS: f32 = 120.0;
/// Below this share of the rim the stick has no direction yet (a few counts after it was
/// centred), so a click doesn't shoot somewhere random.
const STICK_MIN: f32 = 0.25;

/// The mouse as a twin-stick shooter's right stick (survivor, twinshooter). The game takes the
/// stick's direction as where the player shoots, and a pushed stick as shooting. The mouse
/// moves a point inside a circle round the centre: from the centre it goes where the mouse
/// goes, at the rim it slides round it, so a short move turns the aim and it stays where it
/// was left (a stick would spring back; the mouse can't hold a push). While the fire button is
/// held the stick is pushed fully in that direction; let go, it is centred and nothing shoots.
/// With no fire button (`arcade_fire_key` empty) it is pushed whenever it has a direction.
#[derive(Clone, Copy, Default)]
pub struct Stick {
    x: f32,
    y: f32,
}

impl Stick {
    /// One frame: the mouse's counts (right +, down +), the sensitivity, the vertical
    /// sensitivity, whether to push (fire held, or no fire button). The stick's (x, y).
    pub fn step(&mut self, (dx, dy): (i32, i32), sensitivity: f32, vertical: f32, push: bool) -> (f32, f32) {
        self.x += dx as f32 * sensitivity / STICK_COUNTS;
        self.y += dy as f32 * sensitivity * vertical / STICK_COUNTS;
        let len = sqrt(self.x * self.x + self.y * self.y);
        if len > 1.0 {
            self.x /= len;
            self.y /= len;
        }
        let len = len.min(1.0);
        if !push || len < STICK_MIN {
            return (0.0, 0.0);
        }
        (self.x / len, self.y / len)
    }

    /// Where the stick points (for the log): its angle in whole degrees, 0 right, 90 down.
    pub fn degrees(&self) -> i32 {
        // atan2 without libm: an octant approximation is enough for a log line.
        let (x, y) = (self.x, self.y);
        if x == 0.0 && y == 0.0 {
            return 0;
        }
        let (ax, ay) = (x.abs(), y.abs());
        let a = if ax >= ay { 45.0 * ay / ax } else { 90.0 - 45.0 * ax / ay };
        let deg = match (x >= 0.0, y >= 0.0) {
            (true, true) => a,
            (false, true) => 180.0 - a,
            (false, false) => 180.0 + a,
            (true, false) => 360.0 - a,
        };
        (deg + 0.5) as i32 % 360
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remapped_twin_fire_uses_the_configured_native_mouse_button_only() {
        use crate::config::{Config, key_code};
        let parse = |fire: &str, attack: &str| {
            Config::parse(&alloc::format!("[mouse]\narcade_fire_key = {fire}\n[native]\n{attack}")).0
        };
        let mut custom = parse("F6", "Mouse4 = ATTACK");
        let mut held = alloc::vec![key_code("F6").unwrap(), key_code("Mouse4").unwrap()];
        let mut buttons = Buttons::default();
        buttons.step(&custom, true, &mut held);
        buttons.step(&custom, false, &mut held);
        assert!(held.is_empty(), "both the fire and attack buttons must be released first");
        let twin = Game::Twinshooter;
        assert_eq!(twin.twin_fire(&custom), Some((key_code("F6").unwrap(), key_code("Mouse4").unwrap())));
        for other in [Game::Hunter, Game::Survivor, Game::BeatEmUp] {
            assert_eq!(other.twin_fire(&custom), None);
        }
        custom.mouse.arcade_twinshooter_crosshair = true;
        assert_eq!(twin.twin_fire(&custom), None);
        for (fire, attack) in [
            ("Mouse1", "Mouse1 = ATTACK"), ("", "Mouse1 = ATTACK"),
            ("F6", "F8 = ATTACK"), ("F6", "Mouse1 = DRAW_WEAPON"),
        ] {
            assert_eq!(twin.twin_fire(&parse(fire, attack)), None);
        }
    }

    #[test]
    fn buttons_follow_native_remaps_and_release_without_a_world_press() {
        use crate::config::{Config, key_code};
        let (cfg, notes) = Config::parse("[native]\nZ = MINIGAME_ARCADE_HUNTER_WEAPON_PREV\n[mouse]\narcade_fire_key = F6\n");
        assert!(notes.is_empty(), "{notes:?}");
        let keys = ["F6", "Z", "W", "Tab"].map(|name| key_code(name).unwrap());
        let mut buttons = Buttons::default();
        let mut held = keys.to_vec();
        buttons.step(&cfg, true, &mut held);
        assert_eq!(held, keys);
        assert!(buttons.owns(keys[0]) && buttons.owns(keys[1]));
        assert!(!buttons.owns(keys[2]) && !buttons.owns(keys[3]));
        for _ in 0..2 {
            let mut held = keys.to_vec();
            buttons.step(&cfg, false, &mut held);
            assert_eq!(held, keys[2..]);
        }
        buttons.step(&cfg, false, &mut Vec::new());
        buttons.step(&cfg, false, &mut held);
        assert_eq!(held, keys);
    }

    #[test]
    fn the_hunter_actions_by_name() {
        let names = include_str!("../../../data/actions.tsv");
        for (id, name) in ACTIONS.iter().zip([
            "MINIGAME_ARCADE_HUNTER_RELOAD",
            "MINIGAME_ARCADE_HUNTER_SHOOT",
            "MINIGAME_ARCADE_HUNTER_WEAPON_NEXT",
            "MINIGAME_ARCADE_HUNTER_WEAPON_PREV",
        ]) {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
        }
        assert_eq!((AIM_X, AIM_Y), (0x2EF, 0x2F0));
        for (id, axis) in [(AIM_X, "X"), (AIM_Y, "Y")] {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_MINIGAME_ARCADE_HUNTER_CROSSHAIR_{axis}")), "{line}");
        }
    }

    #[test]
    fn the_twinshooter_actions_by_name() {
        let names = include_str!("../../../data/actions.tsv");
        for (id, name) in Game::Twinshooter.actions().iter().zip([
            "MINIGAME_ARCADE_TWINSHOOTER_RELOAD",
            "MINIGAME_ARCADE_TWINSHOOTER_POWER",
            "MINIGAME_ARCADE_TWINSHOOTER_WEAPON_NEXT",
        ]) {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
        }
        // No game shares an action with another, so detection can't confuse them.
        let mut seen = Vec::new();
        for game in Game::ALL {
            for &id in game.actions() {
                assert!(!seen.contains(&id), "{game:?} {id:#x}");
                seen.push(id);
            }
        }
    }

    #[test]
    fn the_aim_stops_dry_within_a_couple_of_frames() {
        let mut a = Aim::default();
        assert_eq!(a.step((0, 0), 1.0, 1.0, 16), (0.0, 0.0));
        // A steady move, then still: one empty frame still deflects from the window, the
        // second is exactly zero — dry, no glide while old counts drain.
        for _ in 0..6 {
            a.step((10, 0), 1.0, 1.0, 16);
        }
        // After a move this fast the first empty frame is already exactly zero.
        assert_eq!(a.step((0, 0), 1.0, 1.0, 16), (0.0, 0.0));
        assert_eq!(a.step((0, 0), 1.0, 1.0, 16), (0.0, 0.0));
        // A single huge flick saturates, then stops the same way (its counts are capped
        // inside the window, so the tail is small and short).
        assert_eq!(a.step((500, -500), 1.0, 1.0, 16), (1.0, -1.0));
        assert_eq!(a.step((0, 0), 1.0, 1.0, 16), (0.0, 0.0));
    }

    #[test]
    fn a_slow_steady_move_deflects_steadily() {
        // Sparse counts at a constant hand speed (the reported stepping): once the window
        // is full the output is constant, where the per-frame curve pulsed between the
        // 1-count value and a decayed near-zero.
        for pattern in [[0, 1, 0, 1], [1, 0, 2, 0], [0, 0, 1, 1], [2, 1, 2, 1]] {
            let mut a = Aim::default();
            let mut outs = Vec::new();
            for i in 0..16 {
                outs.push(a.step((pattern[i % 4], 0), 0.7, 1.0, 16).0);
            }
            let tail = &outs[8..];
            let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
            assert!(hi - lo < 0.01, "{pattern:?} {tail:?}");
            assert!(lo > 0.05, "{pattern:?} {tail:?}"); // clear of a dead zone, never stalls
        }
        // The same on the vertical axis, and the average is the true hand speed:
        // 0,1,0,1 at sensitivity 0.7 is half a count a frame through the curve, lifted by
        // the vertical gain.
        let mut a = Aim::default();
        let mut y = 0.0;
        for i in 0..12 {
            y = a.step((0, [0, 1, 0, 1][i % 4]), 0.7, 1.0, 16).1;
        }
        assert!((y - curve(0.5, 0.7 * Y_GAIN)).abs() < 0.01, "{y}");
    }

    #[test]
    fn sweeps_and_turns_attack_at_once() {
        let mut a = Aim::default();
        // A sweep saturates on its first frame, not after the window fills.
        assert_eq!(a.step((40, 0), 1.0, 1.0, 16).0, 1.0);
        // A hard turn round is taken at once too.
        let mut b = Aim::default();
        for _ in 0..6 {
            b.step((10, 0), 1.0, 1.0, 16);
        }
        assert!(b.step((-20, 0), 1.0, 1.0, 16).0 < -0.7);
        // Steady counts hold the curve value of their average.
        let mut c = Aim::default();
        for _ in 0..10 {
            c.step((10, 0), 1.0, 1.0, 16);
        }
        assert!((c.step((10, 0), 1.0, 1.0, 17).0 - curve(10.0, 1.0)).abs() < 0.01);
        // Uneven mid-speed counts vary far less than the raw per-frame curve did.
        let mut d = Aim::default();
        let mut outs = Vec::new();
        for i in 0..16 {
            outs.push(d.step(([4, 0, 4, 0][i % 4], 0), 1.0, 1.0, 16).0);
        }
        let tail = &outs[8..];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!(hi - lo < 0.01 && lo > 0.2, "{tail:?}");
    }

    #[test]
    fn the_vertical_axis_is_lifted_over_the_horizontal() {
        // Same steady counts both ways (sensitivity 0.7, vertical_sensitivity 1): Y
        // deflects more than X by the gain through the curve, X is exactly the v5 value.
        let steady = |counts: i32, vertical_axis: bool, vertical: f32| {
            let mut a = Aim::default();
            let mut v = (0.0, 0.0);
            for _ in 0..12 {
                v = a.step(if vertical_axis { (0, counts) } else { (counts, 0) }, 0.7, vertical, 17);
            }
            if vertical_axis { v.1 } else { v.0 }
        };
        for counts in [1, 2, 5] {
            let (x, y) = (steady(counts, false, 1.0), steady(counts, true, 1.0));
            assert!((x - curve(counts as f32, 0.7)).abs() < 0.01, "{counts} {x}");
            assert!((y - curve(counts as f32, 0.7 * Y_GAIN)).abs() < 0.01, "{counts} {y}");
            assert!(y > x, "{counts} {x} {y}");
        }
        // vertical_sensitivity scales Y alone: half of it cancels most of the gain,
        // double saturates sooner; X never sees it.
        assert!(steady(2, true, 0.5) < steady(2, true, 1.0));
        assert!(steady(2, true, 2.0) > steady(2, true, 1.0));
        assert!((steady(2, false, 0.5) - steady(2, false, 2.0)).abs() < 1e-6);
        // The lift keeps the dry stop and the instant sweep on Y.
        let mut a = Aim::default();
        for _ in 0..6 {
            a.step((0, 10), 0.7, 1.0, 16);
        }
        assert_eq!(a.step((0, 0), 0.7, 1.0, 16), (0.0, 0.0));
        assert_eq!(Aim::default().step((0, 40), 0.7, 1.0, 16).1, 1.0);
        assert_eq!(Aim::default().step((0, -40), 0.7, 1.0, 16).1, -1.0);
    }

    #[test]
    fn slow_movement_registers_and_a_sweep_saturates() {
        let x = |counts, sens, dt| Aim::default().step((counts, 0), sens, 1.0, dt).0;
        // First frame (window of one) at sensitivity 1: 1 / 5 / 10 / 20 counts, then saturation.
        assert!((x(1, 1.0, 17) - 0.18).abs() < 0.01, "{}", x(1, 1.0, 17));
        assert!((x(5, 1.0, 17) - 0.40).abs() < 0.01, "{}", x(5, 1.0, 17));
        assert!((x(10, 1.0, 17) - 0.56).abs() < 0.01, "{}", x(10, 1.0, 17));
        assert!((x(20, 1.0, 17) - 0.79).abs() < 0.01, "{}", x(20, 1.0, 17));
        assert_eq!(x(45, 1.0, 17), 1.0);
        assert_eq!(x(-45, 1.0, 17), -1.0);
        // Monotonic, and sensitivity scales the counts before the curve.
        assert!(x(2, 1.0, 17) > x(1, 1.0, 17) && x(3, 1.0, 17) > x(2, 1.0, 17));
        assert!((x(5, 2.0, 17) - x(10, 1.0, 17)).abs() < 1e-6);
        assert!(x(10, 0.5, 17) < x(10, 1.0, 17));
        // The same hand speed at half the frame rate (twice the counts, twice the frame)
        // gives the same deflection, steady state included.
        assert!((x(20, 1.0, 33) - x(10, 1.0, 17)).abs() < 0.02);
        let steady = |counts, dt| {
            let mut a = Aim::default();
            let mut v = 0.0;
            for _ in 0..12 {
                v = a.step((counts, 0), 1.0, 1.0, dt).0;
            }
            v
        };
        assert!((steady(20, 33) - steady(10, 17)).abs() < 0.02);
    }

    #[test]
    fn the_stick_points_where_the_mouse_went_and_stays() {
        let mut s = Stick::default();
        // Not pushed: centred, whatever the mouse does.
        assert_eq!(s.step((200, 0), 1.0, 1.0, false), (0.0, 0.0));
        // Pushed: fully to the right, where the mouse went.
        let (x, y) = s.step((0, 0), 1.0, 1.0, true);
        assert!((x - 1.0).abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
        // A short move down turns it round the rim towards down, and it stays there.
        for _ in 0..10 {
            s.step((0, 30), 1.0, 1.0, true);
        }
        let (x, y) = s.step((0, 0), 1.0, 1.0, true);
        assert!(y > 0.9 && x.abs() < 0.45, "{x} {y}");
        assert!((70..=110).contains(&s.degrees()), "{}", s.degrees());
        // Pushed is always full length, whatever the point's distance from the centre.
        let mut t = Stick::default();
        let (x, y) = t.step((-40, -40), 1.0, 1.0, true);
        assert!(((x * x + y * y) - 1.0).abs() < 1e-3 && x < 0.0 && y < 0.0, "{x} {y}");
        // A few counts from the centre: no direction yet, nothing shoots.
        let mut u = Stick::default();
        assert_eq!(u.step((5, 0), 1.0, 1.0, true), (0.0, 0.0));
    }

    #[test]
    fn the_stick_targets_follow_what_the_game_reads() {
        // Nothing read: the game's default pair.
        assert_eq!(stick_targets(Game::Survivor, |_| false), alloc::vec![(0x335, 0x334)]);
        assert_eq!(stick_targets(Game::Twinshooter, |_| false), alloc::vec![(0x335, 0x334)]);
        // A dedicated right stick read: that one, not the both-sticks pair.
        assert_eq!(stick_targets(Game::Twinshooter, |id| id == 0x32F || id == AIM_X), alloc::vec![(0x32E, 0x32F)]);
        assert_eq!(reads_line(|id| id == 0x334 || id == 0x337), "ID_334 ID_337");
        // Street Trash 3: the right stick it reads and the game's own LOOK pair, both fed.
        assert_eq!(stick_targets(Game::Survivor, |id| matches!(id, 0x334 | 0x335 | 0x006 | 0x007)),
            alloc::vec![(0x335, 0x334), LOOK_PAIR]);
        assert_eq!(reads_line(|id| id == 0x006 || id == 0x335), "ID_006 ID_335");
        assert!(watches_action(0x006) && watches_action(0x007));
        assert_eq!(reads_line(|_| false), "none");
        for &(x, y) in STICK_PAIRS.iter().chain(MOVE_PAIRS.iter()) {
            assert!(watches_action(x) && watches_action(y));
        }
        let names = include_str!("../../../data/actions.tsv");
        let expected = [
            ("MINIGAME_TOPDOWN_AIM_LR", "MINIGAME_TOPDOWN_AIM_UD"),
            ("MINIGAME_ROTATE_RIGHT_STICK_X", "MINIGAME_ROTATE_RIGHT_STICK_Y"),
            ("SCRIPT_RIGHT_AXIS_X", "SCRIPT_RIGHT_AXIS_Y"),
            ("MINIGAME_ARCADE_HUNTER_CROSSHAIR_X", "MINIGAME_ARCADE_HUNTER_CROSSHAIR_Y"),
        ];
        assert_eq!(STICK_PAIRS.len(), expected.len());
        for ((x, y), (horizontal, vertical)) in STICK_PAIRS.into_iter().zip(expected) {
            for (id, action) in [(x, horizontal), (y, vertical)] {
                let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
                assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{action}")), "{line}");
            }
        }
    }

    #[test]
    fn the_survivor_and_beat_em_up_actions_by_name() {
        let names = include_str!("../../../data/actions.tsv");
        for (game, expect) in [
            (Game::Survivor, ["MINIGAME_ARCADE_SURVIVOR_SPRINT", "MINIGAME_ARCADE_SURVIVOR_PICKUP", "MINIGAME_ARCADE_SURVIVOR_MEDKIT"]),
            (Game::BeatEmUp, ["MINIGAME_ARCADE_BEAT_EM_UP_PICKUP", "MINIGAME_ARCADE_BEAT_EM_UP_DROP", "MINIGAME_ARCADE_BEAT_EM_UP_DEFEND"]),
        ] {
            for (id, name) in game.actions().iter().zip(expect) {
                let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
                assert!(line.trim_end().ends_with(&alloc::format!("\tINPUT_{name}")), "{line}");
            }
        }
        assert_eq!(Game::Survivor.aim(false), AimKind::Stick);
        assert_eq!(Game::Twinshooter.aim(false), AimKind::Stick);
        assert_eq!(Game::Twinshooter.aim(true), AimKind::Crosshair);
        assert_eq!(Game::Hunter.aim(true), AimKind::Crosshair);
        assert_eq!(Game::BeatEmUp.aim(false), AimKind::None);
        assert!(Game::Survivor.shuts_fire());
        assert!(!Game::Twinshooter.shuts_fire() && !Game::Hunter.shuts_fire());
    }


    fn pos(ms: u64) -> Shape {
        Shape::Position { deadzone: 0.12, smoothing_ms: ms }
    }

    /// The crosshair speed past the dead zone (linear() undone), for comparing distances.
    fn speed(out: f32) -> f32 {
        if out.abs() < 0.12 { 0.0 } else { (out.abs() - 0.12) / 0.88 * LINEAR_FULL_COUNTS * out.signum() }
    }

    #[test]
    fn position_settles_to_the_hand_speed_and_is_linear() {
        let steady = |counts: i32, dt: u64| {
            let mut a = Aim::default();
            let mut v = (0.0, 0.0);
            for _ in 0..40 {
                v = a.step_with((counts, 0), 1.0, 1.0, dt, pos(35));
            }
            v.0
        };
        // Steady counts: the crosshair speed is the hand speed, at any frame rate.
        assert!((speed(steady(4, 16)) - 4.0 * FRAME_MS / 16.0).abs() < 0.05, "{}", steady(4, 16));
        assert!((speed(steady(7, 28)) - 7.0 * FRAME_MS / 28.0).abs() < 0.05, "{}", steady(7, 28));
        assert!((speed(steady(8, 16)) - 2.0 * speed(steady(4, 16))).abs() < 0.05);
        assert_eq!(steady(0, 16), 0.0);
        assert_eq!(steady(200, 16), 1.0);
        assert_eq!(steady(-200, 16), -1.0);
        // The speed shape is unchanged.
        let mut a = Aim::default();
        let mut v = 0.0;
        for _ in 0..12 {
            v = a.step_with((5, 0), 1.0, 1.0, 17, Shape::Speed).0;
        }
        assert!((v - curve(5.0, 1.0)).abs() < 0.01);
    }

    #[test]
    fn position_goes_as_far_as_the_mouse_and_eases_to_a_dead_stop() {
        // 30 frames of 6 counts at ~35 fps, then still: the crosshair travels the 180 counts
        // (as speeds past the dead zone), slowing down smoothly, then stops dead.
        let mut a = Aim::default();
        let mut travelled = 0.0;
        for _ in 0..30 {
            travelled += speed(a.step_with((6, 0), 1.0, 1.0, 28, pos(35)).0) * 28.0 / FRAME_MS;
        }
        let mut last = f32::MAX;
        let mut frames = 0;
        loop {
            let v = a.step_with((0, 0), 1.0, 1.0, 28, pos(35)).0;
            if v == 0.0 {
                break;
            }
            assert!(v <= last + 1e-6, "slows down, never speeds up: {last} {v}");
            last = v;
            travelled += speed(v) * 28.0 / FRAME_MS;
            frames += 1;
            assert!(frames < 12, "the tail is short");
        }
        assert!((travelled - 180.0).abs() < 2.0, "{travelled}");
        assert_eq!(a.step_with((0, 0), 1.0, 1.0, 28, pos(35)), (0.0, 0.0));
    }

    #[test]
    fn position_does_not_brake_on_a_gap() {
        // The reported stutter: an empty frame in the middle of a steady move (uneven delivery)
        // must not stop the crosshair, and the late counts after it must not jerk it.
        let mut a = Aim::default();
        let mut steady = 0.0;
        for _ in 0..12 {
            steady = a.step_with((14, 0), 1.0, 1.0, 28, pos(35)).0;
        }
        let gap = a.step_with((0, 0), 1.0, 1.0, 28, pos(35)).0;
        let after = a.step_with((28, 0), 1.0, 1.0, 28, pos(35)).0;
        assert!(gap > 0.5 * steady, "{steady} {gap}");
        assert!(after < steady * 1.35 && after > steady * 0.8, "{steady} {after}");
        // Sparse slow counts (one every other frame) still move, steadily.
        let mut b = Aim::default();
        let mut outs = Vec::new();
        for i in 0..40 {
            outs.push(b.step_with(([0, 1][i % 2], 0), 1.0, 1.0, 16, pos(35)).0);
        }
        let tail = &outs[20..];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!(lo > 0.12 && hi - lo < 0.02, "{tail:?}");
    }

    #[test]
    fn position_keeps_a_sweep_straight_and_a_diagonal_diagonal() {
        let mut a = Aim::default();
        for i in 0..30 {
            let wobble = [1, 0, -1, 0, 1, 1, 0, -1][i % 8];
            let (x, y) = a.step_with((6, wobble), 0.5, 1.0, 16, pos(35));
            if i >= 4 {
                assert!(x > 0.12 && y == 0.0, "{i} {x} {y}");
            }
        }
        let mut c = Aim::default();
        let mut v = (0.0, 0.0);
        for _ in 0..30 {
            v = c.step_with((5, 5), 0.5, 1.0, 16, pos(35));
        }
        assert!((v.0 - v.1).abs() < 1e-4 && v.0 > 0.12, "{v:?}");
    }

    #[test]
    fn a_hard_flick_saturates_without_a_long_slide() {
        let mut a = Aim::default();
        assert!(a.step_with((400, 0), 1.0, 1.0, 28, pos(35)).0 > 0.9999);
        let mut frames = 0;
        while a.step_with((0, 0), 1.0, 1.0, 28, pos(35)).0 != 0.0 {
            frames += 1;
        }
        assert!(frames <= 10, "{frames}");
    }
}
