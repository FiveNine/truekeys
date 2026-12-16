//! The JoySystem arcade shooting games (hunter, twinshooter): the mouse moves the crosshair.
//!
//! Their buttons are ordinary actions, already bound (hunter: Mouse1 shoots, Mouse2 reloads,
//! Q / Tab change weapon; twinshooter: Q reloads, Mouse2 is its power, Tab changes weapon —
//! `MINIGAME_ARCADE_HUNTER_*` / `MINIGAME_ARCADE_TWINSHOOTER_*` in the generated [native]
//! lines). The aim is not: the game reads it from the unnamed script axis pair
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

/// MINIGAME_ARCADE_HUNTER_RELOAD / _SHOOT / _WEAPON_NEXT / _WEAPON_PREV: active only while the
/// minigame is open, so any of them tells it apart from walking around.
pub const RELOAD: usize = 0x2ED;
pub const SHOOT: usize = 0x2EE;
pub const WEAPON_NEXT: usize = 0x2F1;
pub const WEAPON_PREV: usize = 0x2F2;
pub const ACTIONS: [usize; 4] = [RELOAD, SHOOT, WEAPON_NEXT, WEAPON_PREV];

/// The aim axes the minigame reads: ID_2EF left / right, ID_2F0 up / down (unnamed, bound to
/// both sticks; the only pair the game read in game, see the module docs).
pub const AIM_X: usize = 0x2EF;
pub const AIM_Y: usize = 0x2F0;

/// A JoySystem arcade game, told by its own actions being active.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    Hunter,
    Twinshooter,
}

impl Game {
    /// Detection order: hunter first, so a context overlap never steals its mouse aim.
    pub const ALL: [Game; 2] = [Game::Hunter, Game::Twinshooter];

    pub fn name(self) -> &'static str {
        match self {
            Game::Hunter => "hunter",
            Game::Twinshooter => "twinshooter",
        }
    }

    /// The game's own actions, active only while it is open.
    pub fn actions(self) -> &'static [usize] {
        match self {
            Game::Hunter => &ACTIONS,
            // MINIGAME_ARCADE_TWINSHOOTER_RELOAD / _POWER / _WEAPON_NEXT.
            Game::Twinshooter => &[0x2F3, 0x2F4, 0x2F5],
        }
    }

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

/// The mouse as the hunter minigame's aim: the last [`WINDOW`] frames of counts (and their
/// lengths), averaged before the curve so a slow steady move deflects steadily however its
/// counts are spread over frames. Reset (Default) when the minigame opens or closes.
#[derive(Clone, Copy, Default)]
pub struct Aim {
    /// (dx, dy, dt_ms), oldest first; only the first `n` are filled.
    hist: [(i32, i32, u64); WINDOW],
    n: usize,
    /// Frames in a row with no counts on either axis.
    empty: u32,
}

impl Aim {
    /// One frame: the mouse's counts (right +, down +), the sensitivity, the vertical
    /// sensitivity (`[mouse] vertical_sensitivity`), the frame's length. The values fed to
    /// (AIM_X, AIM_Y).
    pub fn step(&mut self, (dx, dy): (i32, i32), sensitivity: f32, vertical: f32, dt_ms: u64) -> (f32, f32) {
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
        if self.n == WINDOW {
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
                curve(now, sensitivity * gain)
            } else {
                curve(avg(sum), sensitivity * gain)
            }
        };
        (axis(dx, sx, 1.0), axis(dy, sy, Y_GAIN * vertical))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // The aim pair is unnamed, and is neither script stick pair.
        assert_eq!((AIM_X, AIM_Y), (0x2EF, 0x2F0));
        for id in [AIM_X, AIM_Y] {
            let line = names.lines().find(|l| l.starts_with(&alloc::format!("{id:#05x}\t"))).unwrap();
            assert!(!line.contains("INPUT_"), "{line}");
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
}
