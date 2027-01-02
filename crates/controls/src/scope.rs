//! The mouse wheel as a scope's / the binoculars' zoom. The game zooms for as long as the key is
//! down, so notches played one at a time (a press, then a gap) zoom in jerks. Here each notch adds
//! its time to one press instead: a spin of the wheel is one smooth zoom.

/// The most zoom that waits (in notches): a long spin stops soon after the wheel does.
const NOTCHES_MAX: u64 = 4;

/// A binding in [aim] can outlive the physical press in Gameplay > Aiming > Press.
/// Follow the game's resolved AIM value. Never infer a toggle from the order of clicks.
pub fn aiming(cfg: &crate::config::Config, held: bool, available: bool, firearm: bool,
              current: impl FnOnce() -> Option<f32>) -> bool {
    // An unarmed lock-on also reads as one. The hand and gameplay checks must
    // pass independently. Partial trigger values or an explicit unbind do not count.
    held || (available && firearm && cfg.aim_key.is_some_and(|key|
        current() == Some(1.0) && cfg.keybind.iter().find(|(action, _)| action == "AIM")
            .is_some_and(|&(_, k)| k == key)))
}

/// Whether `action` is a zoom step (the [native] keys the wheel presses).
pub fn is_zoom(action: &str) -> bool {
    action.starts_with("SNIPER_ZOOM_")
}

// The helicopter observation sequence keeps the passenger bindings. Its
// binoculars read both secondary zoom controls and TAG_TARGET together.
const ZOOM_IN: usize = 0x052;
const ZOOM_OUT: usize = 0x053;
const TAG_TARGET: usize = 0x055;

pub fn watches_action(id: usize) -> bool {
    matches!(id, ZOOM_IN | ZOOM_OUT | TAG_TARGET)
}

pub fn binocular_keys(cfg: &crate::config::Config, chain: &[usize], read: impl Fn(usize, u32) -> bool) -> Option<[u16; 2]> {
    if ![ZOOM_IN, ZOOM_OUT, TAG_TARGET].into_iter().all(|id| read(id, 5)) {
        return None;
    }
    cfg.binocular_keys(chain)
}

/// The gameplay camera's vertical field of view: about 50 degrees normally, 32 and up with a plain
/// aim, 25 through a scope at rest and lower zoomed in. The scope's share comes in between these.
const SCOPE_START: f32 = 32.0;
const SCOPE_FULL: f32 = 26.0;
const SCOPE_REST: f32 = 25.0;

/// The look scale at `fov`, where the game's own zoom factor is `title`: `scoped` on top through a
/// scope, slower with its magnification (unless the game's factor is already lower than that).
pub fn scope_scale(title: f32, fov: f32, scoped: f32) -> f32 {
    if scoped == 1.0 || !(1.0..SCOPE_START).contains(&fov) {
        return title;
    }
    let weight = ((SCOPE_START - fov) / (SCOPE_START - SCOPE_FULL)).min(1.0);
    // tan(fov / 2) / tan(25 / 2 degrees) is within 1 % of fov / 25 here.
    let through = title.min((fov / SCOPE_REST).min(1.0)) * scoped;
    title + (through - title) * weight
}

/// Which way the zoom runs, and until when (ms).
#[derive(Clone, Copy, Default)]
pub struct Zoom {
    inward: bool,
    until: u64,
}

impl Zoom {
    /// One frame: the wheel's scroll since the last (120 a notch, + up; less from a high-resolution
    /// wheel) and how long a notch zooms. Some(in?) while the key is to be down.
    pub fn step(&mut self, now: u64, delta: i32, notch_ms: u64) -> Option<bool> {
        if delta != 0 {
            let inward = delta > 0;
            // The other way round: what was still to come is dropped.
            let from = if inward == self.inward { self.until.max(now) } else { now };
            let more = u64::from(delta.unsigned_abs()) * notch_ms / 120;
            *self = Zoom { inward, until: (from + more).min(now + NOTCHES_MAX * notch_ms) };
        }
        (now < self.until).then_some(self.inward)
    }

    /// Moves what is still to come `ms` later (the zoom waits while another key taps first).
    pub fn delay(&mut self, ms: u64) {
        self.until += ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_aim_keeps_shoulder_scope_and_zoom_until_the_game_leaves_aim() {
        use crate::config::{Config, key_code};
        let (cfg, notes) = Config::parse(include_str!("../../../config/truekeys.ini"));
        assert!(notes.is_empty(), "{notes:?}");
        for (down, value, expected) in [(false, 0., false), (true, 0., true),
                (false, 1., true), (false, 1., true), (false, 0., false)] {
            let active = aiming(&cfg, down, true, true, || Some(value));
            assert_eq!(active, expected);
            let chain = cfg.chain("foot", active);
            for k in ["X", "V", "WheelUp", "WheelDown"] {
                let route = cfg.lookup_with_source(&chain, key_code(k).unwrap());
                assert_eq!(route.is_some_and(|(section, targets)| section == "aim" && !targets.is_empty()), expected, "{k}");
            }
        }
    }

    #[test]
    fn press_aim_obeys_the_native_binding_and_ignores_invalid_or_partial_values() {
        use crate::config::Config;
        let src = "[options]\naim_key = K\n[native]\nK = AIM\n[aim : -]\nV = ACCURATE_AIM\n";
        let (cfg, notes) = Config::parse(src);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(aiming(&cfg, false, true, true, || Some(1.)));
        for level in [None, Some(0.), Some(-1.), Some(0.5), Some(f32::NAN), Some(f32::INFINITY), Some(1.1)] {
            assert!(!aiming(&cfg, false, true, true, || level));
        }
        for key in ["", "J"] {
            let (other, notes) = Config::parse(&src.replace("aim_key = K", &alloc::format!("aim_key = {key}")));
            assert!(notes.is_empty(), "{notes:?}");
            assert!(!aiming(&other, false, true, true, || Some(1.)));
        }
    }

    #[test]
    fn press_aim_is_never_polled_on_a_controller_in_a_menu_or_with_empty_hands() {
        let (cfg,_) = crate::config::Config::parse("[options]\naim_key = K\n[native]\nK = AIM\n");
        // An empty hand can also report AIM=1. Keep ordinary on-foot controls.
        for (available, firearm) in [(false,true),(true,false),(false,false)] {
            assert!(!aiming(&cfg, false, available, firearm, || panic!("unexpected AIM read")));
        }
        // Existing physical modifier bindings work immediately, including tools and NPCs.
        assert!(aiming(&cfg, true,  false, false, || panic!("physical shortcut")));
    }

    #[test]
    fn only_a_scope_takes_the_scoped_sensitivity() {
        // Hip, plain aim, and no field of view known: as without it.
        for fov in [0.0, 32.0, 35.0, 50.0, 70.0] {
            assert_eq!(scope_scale(1.0, fov, 0.5), 1.0);
        }
        // The resting scope takes it whole; zoomed in is slower still, evenly.
        assert!((scope_scale(1.0, 25.0, 0.5) - 0.5).abs() < 1e-5);
        assert!((scope_scale(1.0, 12.5, 0.5) - 0.25).abs() < 1e-5);
        // The game's own slowdown is not counted twice.
        assert!((scope_scale(0.4, 12.5, 0.5) - 0.2).abs() < 1e-5);
        // No jump on the way into the scope.
        let mut last = 1.0;
        for i in 0..=80 {
            let s = scope_scale(1.0, 33.0 - i as f32 * 0.1, 0.5);
            assert!(s <= last + 1e-6 && last - s < 0.02, "{i}: {last} {s}");
            last = s;
        }
        // 1 = off, at any zoom.
        assert_eq!(scope_scale(1.0, 8.0, 1.0), 1.0);
    }

    #[test]
    fn a_spin_is_one_press() {
        let mut z = Zoom::default();
        assert_eq!(z.step(1000, 0, 120), None);
        // One notch: one press of its length.
        assert_eq!(z.step(1000, 120, 120), Some(true));
        assert_eq!(z.step(1119, 0, 120), Some(true));
        assert_eq!(z.step(1120, 0, 120), None);
        // Notches 100 ms apart: no gap between them.
        let mut z = Zoom::default();
        for now in (2000..2500).step_by(10) {
            let delta = if now % 100 == 0 { -120 } else { 0 };
            assert_eq!(z.step(now, delta, 120), Some(false), "at {now}");
        }
    }

    #[test]
    fn turning_back_acts_at_once_and_a_long_spin_ends_soon() {
        let mut z = Zoom::default();
        z.step(1000, 120 * 50, 120);
        assert_eq!(z.step(1000 + 4 * 120 - 1, 0, 120), Some(true));
        assert_eq!(z.step(1000 + 4 * 120, 0, 120), None);
        z.step(2000, 360, 120);
        assert_eq!(z.step(2010, -120, 120), Some(false));
        assert_eq!(z.step(2130, 0, 120), None);
    }

    #[test]
    fn a_high_resolution_wheel_zooms_by_parts_of_a_notch() {
        let mut z = Zoom::default();
        assert_eq!(z.step(1000, 30, 120), Some(true));
        assert_eq!(z.step(1030, 0, 120), None);
    }

    #[test]
    fn a_delay_keeps_the_whole_zoom() {
        let mut z = Zoom::default();
        assert_eq!(z.step(1000, 120, 120), Some(true));
        z.delay(100);
        assert_eq!(z.step(1219, 0, 120), Some(true));
        assert_eq!(z.step(1220, 0, 120), None);
    }

    #[test]
    fn passenger_binoculars_require_both_zoom_reads_and_tagging() {
        let (cfg, _) = crate::config::Config::parse(include_str!("../../../config/truekeys.ini"));
        let chain = cfg.chain("passenger", false);
        assert_eq!(binocular_keys(&cfg, &chain, |id, _| watches_action(id)), Some([0x80, 0x81]));
        for missing in [ZOOM_IN, ZOOM_OUT, TAG_TARGET] {
            assert_eq!(binocular_keys(&cfg, &chain, |id, _| id != missing), None);
        }
    }

    #[test]
    fn passenger_binoculars_keep_custom_wheels_and_follow_spare_keys() {
        let text = "[native]\nF15 = SNIPER_ZOOM_IN_SECONDARY\nF16 = SNIPER_ZOOM_OUT_SECONDARY\n[vehicle]\nWheelUp = VEH_SELECT_PREV_WEAPON\nWheelDown = VEH_SELECT_NEXT_WEAPON\n[passenger : vehicle]\n";
        let keys = |s: &str| {
            let (cfg, notes) = crate::config::Config::parse(s);
            assert!(notes.is_empty(), "{notes:?}");
            binocular_keys(&cfg, &cfg.chain("passenger", false), |_, _| true)
        };
        assert_eq!(keys(text), Some([0x7E, 0x7F]));
        for line in ["WheelUp =\n", "WheelDown = key:F18\n", "WheelUp = VEH_SELECT_PREV_WEAPON\n"] {
            assert_eq!(keys(&alloc::format!("{text}{line}")), None);
        }
        for changed in ["tap:VEH_SELECT_PREV_WEAPON", "VEH_SELECT_PREV_WEAPON JUMP", "JUMP"] {
            assert_eq!(keys(&text.replace("VEH_SELECT_PREV_WEAPON", changed)), None);
        }
        assert_eq!(keys(&text.replace("F16", "F15")), None);
        assert_eq!(keys(&text.replace("F15", "Z")), None);
        assert_eq!(keys(&text.replace("IN_SECONDARY", "IN_SECONDARY JUMP")), None);
    }
}
