//! In the supported game the car horn doubles as the boost button under
//! throttle. The native boost binding is already configurable. Give the two
//! readings separate jobs, without touching the pad or vehicle state.
use crate::config::{Config, HostPad, What};
use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct Route(bool);

impl Route {
    pub fn new(cfg: &Config) -> Self {
        const BOOST: &str = "VEH_CAR_BOOST";
        // Keep the original dual-purpose button on unbound and shared layouts.
        let key = |name| {
            cfg.keybind
                .iter()
                .find(|(a, _)| a == name)
                .map(|(_, code)| *code)
        };
        let bound = match key(BOOST) {
            Some(code) => Some(code) != key("VEH_HORN"),
            None => {
                let chain = cfg.chain("car", false);
                cfg.keys().into_iter().any(|code| {
                    cfg.lookup(&chain, code).is_some_and(|ts| {
                        ts.iter()
                            .any(|t| matches!(&t.what, What::Action(name, _, _) if name == BOOST))
                    })
                })
            }
        };
        Self(bound && cfg.host_pad != HostPad::Keep)
    }

    pub fn active(&self, state: &str, keyboard: bool) -> bool {
        self.0 && keyboard && state == "car"
    }
}

// One vehicle update selects the horn, optionally checks the previous
// horn flag under throttle, then packs the boost control. Some updates
// skip the last step. Never reuse the previous result on a later update
// or hand it to another thread. No pointers or input history are kept.
pub struct Query(AtomicU64);

impl Query {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn begin(&self, thread: u32, local_car: bool) {
        self.0.store(
            if local_car {
                u64::from(thread) << 32
            } else {
                0
            },
            Ordering::Relaxed,
        );
    }

    pub fn selected(&self, thread: u32) -> bool {
        thread != 0 && self.0.load(Ordering::Relaxed) == u64::from(thread) << 32
    }

    pub fn arm(&self, thread: u32, held: bool) -> bool {
        let owner = u64::from(thread) << 32;
        thread != 0
            && self
                .0
                .compare_exchange(
                    owner,
                    owner | 1 | (u64::from(held) << 1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
    }

    pub fn take(&self, thread: u32) -> Option<bool> {
        let pending = self.0.load(Ordering::Relaxed);
        if pending >> 32 != u64::from(thread) || pending & 1 == 0 {
            return None;
        }
        self.0
            .compare_exchange(pending, 0, Ordering::Relaxed, Ordering::Relaxed)
            .ok()
            .map(|value| value & 2 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_remaps_and_hands_control_back() {
        let (cfg, notes) = Config::parse(
            "[options]\nhost_pad = auto\n[native]\nJ = VEH_CAR_BOOST\nK = VEH_HORN\n",
        );
        assert!(notes.is_empty(), "{notes:?}");
        let route = Route::new(&cfg);
        assert!(route.active("car", true));
        assert!(!route.active("car", false));
        for state in [
            "foot",
            "passenger",
            "menu",
            "vehicle",
            "motorbike",
            "bicycle",
            "boat",
            "plane",
            "heli",
        ] {
            assert!(!route.active(state, true));
        }
    }

    #[test]
    fn respects_custom_car_layers_and_missing_bindings() {
        for (profile, expected) in [
            ("[native]\nZ = VEH_HORN\n", false),
            (
                "[options]\nhost_pad = keep\n[native]\nJ = VEH_CAR_BOOST\n",
                false,
            ),
            ("[native]\nJ = VEH_HORN VEH_CAR_BOOST\n", false),
            ("[foot]\nJ = VEH_CAR_BOOST\n[car]\n", false),
            ("[vehicle]\nJ = VEH_CAR_BOOST\n[car : vehicle]\n", true),
            (
                "[vehicle]\nJ = VEH_CAR_BOOST\n[car : vehicle]\nJ =\n",
                false,
            ),
        ] {
            let (cfg, notes) = Config::parse(profile);
            assert!(notes.is_empty(), "{notes:?}");
            assert_eq!(Route::new(&cfg).active("car", true), expected, "{profile}");
        }
    }

    #[test]
    fn only_this_drivers_eligible_query_replaces_the_shared_button() {
        let q = Query::new();
        q.begin(1, false);
        assert!(!q.arm(1, true));
        q.begin(1, true);
        assert!(q.selected(1));
        assert_eq!(q.take(1), None); // no throttle or no boost installed
        assert!(!q.arm(2, true));
        assert!(q.arm(1, true));
        assert_eq!(q.take(2), None);
        assert_eq!(q.take(1), Some(true));
        assert_eq!(q.take(1), None);
        q.begin(1, true);
        assert!(q.arm(1, false));
        assert_eq!(q.take(1), Some(false)); // horn only
        q.begin(1, true);
        assert!(q.arm(1, true));
        q.begin(1, true); // skipped a prior writer
        assert_eq!(q.take(1), None);
        q.begin(0, true);
        assert!(!q.selected(0));
        assert!(!q.arm(0, true));
    }
}
