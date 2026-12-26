//! Optional car acceleration for held *level actions. The pressure meter remains the ceiling.
use crate::config::{Config, HostPad, LEVEL, What};
use alloc::vec::Vec;

pub fn accelerator(id: usize, value: f32) -> bool {
    // VEH_ACCELERATE and VEH_CAR_ACCELERATE are separate reads of the same pedal.
    value == LEVEL && matches!(id, 0x0a5 | 0x125)
}

#[derive(Default)]
pub struct CarThrottle {
    brakes: Vec<u16>,
    level: f32,
    last_ms: Option<u64>,
}

impl CarThrottle {
    pub fn new(cfg: &Config) -> Self {
        if !cfg.car_throttle.enabled || cfg.host_pad == HostPad::Keep {
            return Self::default();
        }
        let brakes = cfg.keybind.iter().filter_map(|(action, key)| {
            matches!(action.as_str(), "VEH_BRAKE" | "VEH_CAR_BRAKE" | "VEH_HANDBRAKE" | "VEH_HANDBRAKE_ALT")
                .then_some(*key)
        }).collect();
        Self { brakes, ..Self::default() }
    }

    /// Advance once per tick, even when the accelerator drives both actions.
    pub fn step(&mut self, now: u64, driving: bool, cfg: &Config, chain: &[usize], held: &[u16]) -> f32 {
        let opt = cfg.car_throttle;
        if !opt.enabled || !driving || cfg.host_pad == HostPad::Keep {
            self.last_ms = None;
            return 1.0;
        }
        let (mut accelerating, mut braking) = (false, false);
        for &code in held {
            braking |= self.brakes.contains(&code);
            for t in cfg.lookup(chain, code).unwrap_or_default() {
                if t.tap || t.short || t.hold || t.toggle {
                    continue;
                }
                match t.what {
                    What::Action(_, Some(id), value) => {
                        accelerating |= accelerator(id, value);
                        braking |= matches!(id, 0x0a6 | 0x126 | 0x0aa | 0x0ab) && value != 0.0;
                    }
                    What::Key(key) => braking |= self.brakes.contains(&key),
                    _ => {}
                }
            }
        }
        // Bound a hitch. Re-entering a car or reloading settings always starts a new ramp.
        let dt = match self.last_ms.replace(now) {
            Some(prev) => now.saturating_sub(prev).min(250) as f32,
            None => {
                self.level = opt.start;
                0.0
            }
        };
        let end = opt.end.max(opt.start);
        let span = end - opt.start;
        if accelerating && !braking {
            self.level = if opt.ramp_ms == 0 {
                end
            } else {
                (self.level.max(opt.start) + span * dt / opt.ramp_ms as f32).min(end)
            };
        } else {
            let decay = opt.decay_ms.unwrap_or(opt.ramp_ms);
            let target = if braking { 0.0 } else { opt.start };
            let delta = if decay == 0 { 1.0 } else { span.max(0.20) * dt / decay as f32 };
            self.level += (target - self.level).clamp(-delta, delta);
            if !braking && self.level == opt.start {
                self.last_ms = None;
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::key_code;

    fn car(settings: &str) -> Config {
        let text = alloc::format!("[options]\n{settings}\n[native]\nF7 = VEH_CAR_BRAKE\n[car]\nF6 = VEH_ACCELERATE*level VEH_CAR_ACCELERATE*level\nF8 = VEH_HANDBRAKE\nF9 = SCRIPT_RT*level\nF10 = key:F7\n");
        let (mut cfg, notes) = Config::parse(&text);
        assert!(notes.is_empty(), "{notes:?}");
        cfg.resolve(|name| match name {
            "VEH_ACCELERATE" => Some(0x0a5),
            "VEH_CAR_ACCELERATE" => Some(0x125),
            "VEH_HANDBRAKE" => Some(0x0aa),
            "SCRIPT_RT" => Some(0x2c4),
            _ => None,
        });
        cfg
    }

    #[test]
    fn no_progression_by_default_or_with_host_input_mixed_in() {
        let mut throttle = CarThrottle::default();
        for settings in ["", "car_throttle_enabled = on\nhost_pad = keep"] {
            let cfg = car(settings);
            assert_eq!(throttle.step(0, true, &cfg, &cfg.chain("car", false), &[key_code("F6").unwrap()]), 1.0);
        }
        let (cfg, _) = Config::parse(include_str!("../../../config/truekeys.ini"));
        assert!(!cfg.car_throttle.enabled);
    }

    #[test]
    fn remapped_acceleration_brakes_and_coasting() {
        let cfg = car("car_throttle_enabled = on");
        let chain = cfg.chain("car", false);
        let [gas, brake, hand, other, alias] = ["F6", "F7", "F8", "F9", "F10"].map(|s| key_code(s).unwrap());
        for stop in [brake, hand, alias] {
            let mut throttle = CarThrottle::new(&cfg);
            let mut tick = |now, live, held: &[u16]| throttle.step(now, live, &cfg, &chain, held);
            assert_eq!(tick(0, true, &[gas]), 0.20);
            for t in (200..=4000).step_by(200) {
                let got = tick(t, true, &[gas]);
                assert!((got - (0.2 + t as f32 / 5000.0)).abs() < 1e-5);
            }
            for t in (4200..=6000).step_by(200) {
                tick(t, true, &[other]);
            }
            assert!((tick(6000, true, &[]) - 0.60).abs() < 1e-5);
            for t in (6200..=9400).step_by(200) {
                tick(t, true, &[stop, gas]);
            }
            assert_eq!(tick(9600, true, &[stop]), 0.0);
            assert_eq!(tick(9800, false, &[gas]), 1.0);
            assert_eq!(tick(10000, true, &[gas]), 0.20);
            tick(10200, true, &[]);
            assert_eq!(tick(18000, true, &[gas]), 0.20);
        }
    }

    #[test]
    fn settings_zero_time_and_hitch_limit() {
        let cfg = car("car_throttle_enabled = on\ncar_throttle_start = 15%\ncar_throttle_end = 75\ncar_throttle_time = 2\ncar_throttle_decay = 0");
        let mut throttle = CarThrottle::new(&cfg);
        let chain = cfg.chain("car", false);
        let gas = [key_code("F6").unwrap()];
        assert_eq!(throttle.step(100, true, &cfg, &chain, &gas), 0.15);
        assert!((throttle.step(10000, true, &cfg, &chain, &gas) - 0.225).abs() < 1e-5);
        assert!((throttle.step(10100, true, &cfg, &chain, &[]) - 0.15).abs() < 1e-5);
        let cfg = car("car_throttle_enabled = on\ncar_throttle_time = 0");
        assert_eq!(CarThrottle::new(&cfg).step(0, true, &cfg, &chain, &gas), 1.0);
        for bad in ["time = NaN", "end = 101", "start = -1", "decay = 31"] {
            let (_, notes) = Config::parse(&alloc::format!("[options]\ncar_throttle_{bad}"));
            assert!(!notes.is_empty());
        }
    }
}
