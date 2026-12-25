//! CarThrottle: smooth vehicle throttle ramp from Start Pressure to End Pressure over Ramp Time.
//!
//! Disabled by default (`car_throttle_enabled = off`); press `R` while the CarThrottle HUD is open
//! to toggle ON/OFF in-game. Holding or tapping `car_throttle_key` (default `LShift`, scoped to
//! driving a vehicle) opens/latches the HUD so you can tune:
//! - Right Click + Scroll: Start Pressure (default 20%)
//! - Left Click + Scroll : End Pressure (default 100%)
//! - Scroll (no click)   : Ramp / Decay Time (default 4.0s)
//! - `R`                   : Toggle CarThrottle ON/OFF
//!
//! While enabled and driving:
//! - Holding accelerate (`W`) ramps linearly from `start` to `end` over `ramp_ms`.
//! - Releasing `W` decays smoothly back toward `start`.
//! - Holding brake (`S`) or handbrake (`Space`) decays throttle smoothly all the way down to `0%`.

/// Maximum ramp / decay time configurable in-game (ms).
pub const MAX_RAMP_MS: u64 = 30_000;
/// Cap per-tick delta so a game hitch or alt-tab doesn't jump straight to 100%.
const MAX_DT_MS: u64 = 250;
/// Tap shorter than this without interacting latches the CarThrottle HUD open.
pub const TAP_MS: u64 = 300;

/// Parameter adjusted by a scroll event while the CarThrottle HUD is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdjustKind {
    Start,
    End,
    Time,
}

/// Tap-to-latch / Hold-to-open state for `car_throttle_key` (matching `LAlt`'s `meter::Toggle`).
#[derive(Clone, Copy, Debug, Default)]
pub struct HudToggle {
    pub latched: bool,
    down_at: Option<u64>,
    interacted: bool,
    was_latched: bool,
}

impl HudToggle {
    /// Marks that the player scrolled, clicked, or toggled `R` while holding the key,
    /// turning a short press into a hold so releasing the key closes the HUD.
    pub fn mark_interacted(&mut self) {
        if self.down_at.is_some() {
            self.interacted = true;
        }
    }

    /// Updates latch state for one tick. Returns whether the HUD should be open.
    pub fn step(&mut self, key_down: bool, live: bool, now_ms: u64) -> bool {
        if !live {
            *self = Self::default();
            return false;
        }
        match (key_down, self.down_at) {
            (true, None) => {
                self.down_at = Some(now_ms);
                self.interacted = false;
                self.was_latched = self.latched;
            }
            (true, Some(_)) => {}
            (false, Some(at)) => {
                self.down_at = None;
                let tap = now_ms.saturating_sub(at) < TAP_MS && !self.interacted;
                self.latched = tap && !self.was_latched;
            }
            (false, None) => {}
        }
        key_down || self.latched
    }
}

/// Per-session vehicle throttle ramp state.
#[derive(Clone, Copy, Debug)]
pub struct CarThrottle {
    /// Whether CarThrottle overrides vehicle acceleration (toggled via `R` in HUD).
    pub enabled: bool,
    /// Starting throttle level (0.0..=1.0).
    pub start: f32,
    /// Target throttle level after `ramp_ms` (0.0..=1.0).
    pub end: f32,
    /// Duration to ramp between `start` and `end` in milliseconds.
    pub ramp_ms: u64,
    /// Optional decay duration (`None` uses `ramp_ms`).
    pub decay_ms: Option<u64>,
    /// Step per scroll notch for `start` / `end` (0.0..=1.0).
    pub pressure_step: f32,
    /// Step per scroll notch for `ramp_ms` (ms).
    pub time_step_ms: u64,
    /// Current effective throttle level (0.0..=1.0).
    pub level: f32,
    last_ms: Option<u64>,
}

impl Default for CarThrottle {
    fn default() -> Self {
        Self {
            enabled: false,
            start: 0.20,
            end: 1.00,
            ramp_ms: 4_000,
            decay_ms: None,
            pressure_step: 0.05,
            time_step_ms: 500,
            level: 0.20,
            last_ms: None,
        }
    }
}

impl CarThrottle {
    /// Creates a `CarThrottle` state initialized from parsed `[options]`.
    pub fn from_options(
        enabled: bool,
        start: f32,
        end: f32,
        ramp_secs: f32,
        decay_secs: Option<f32>,
        pressure_step: f32,
        time_step_secs: f32,
    ) -> Self {
        let secs_to_ms = |s: f32| -> u64 {
            if !s.is_finite() || s <= 0.0 {
                0
            } else {
                ((s * 1000.0) + 0.5) as u64
            }
        };
        let start = snap_pct(start);
        let end = snap_pct(end).max(start);
        Self {
            enabled,
            start,
            end,
            ramp_ms: secs_to_ms(ramp_secs).min(MAX_RAMP_MS),
            decay_ms: decay_secs.map(|d| secs_to_ms(d).min(MAX_RAMP_MS)),
            pressure_step: snap_pct(pressure_step).max(0.01),
            time_step_ms: secs_to_ms(time_step_secs).max(50),
            level: start,
            last_ms: None,
        }
    }

    /// Resets throttle level back to `start`.
    pub fn reset(&mut self) {
        self.level = self.start;
        self.last_ms = None;
    }

    /// Normalized position along `[start..end]` in `0.0..=1.0` (for the HUD slope dot).
    pub fn progress(&self) -> f32 {
        let span = self.end - self.start;
        if span.abs() < 1e-4 {
            if (self.level - self.end).abs() < 1e-4 { 1.0 } else { 0.0 }
        } else {
            ((self.level - self.start) / span).clamp(0.0, 1.0)
        }
    }

    /// Current effective throttle level (0.0..=1.0).
    pub fn current(&self) -> f32 {
        if self.enabled {
            self.level.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// Advances the ramp/decay by one tick and returns the current throttle level (0.0..=1.0).
    ///
    /// - When `!active` or `!self.enabled`: resets to `start` (returns `1.0` when disabled).
    /// - When `braking` (`S` or `Space` held): smoothly decays `level` toward `0.0`.
    /// - When `accelerating` (and `!braking`): ramps `level` smoothly from at least `start` toward `end`.
    /// - Otherwise (coast): smoothly decays `level` toward `start`.
    pub fn step(&mut self, now_ms: u64, accelerating: bool, braking: bool, active: bool) -> f32 {
        if !active || !self.enabled {
            self.reset();
            return self.current();
        }
        let dt = match self.last_ms {
            Some(prev) => now_ms.saturating_sub(prev).min(MAX_DT_MS),
            None => 0,
        };
        self.last_ms = Some(now_ms);

        let span = (self.end - self.start).abs();
        if braking {
            let decay = self.decay_ms.unwrap_or(self.ramp_ms);
            if decay == 0 {
                self.level = 0.0;
            } else if dt > 0 {
                let rate = span.max(0.20) / decay as f32;
                self.level = (self.level - rate * dt as f32).max(0.0);
            }
        } else if accelerating {
            // Launching after braking below `start` begins at `start`.
            if self.start <= self.end && self.level < self.start {
                self.level = self.start;
            } else if self.start > self.end && self.level > self.start {
                self.level = self.start;
            }
            if self.ramp_ms == 0 {
                self.level = self.end;
            } else if dt > 0 {
                let rate = span / self.ramp_ms as f32;
                if self.start <= self.end {
                    self.level = (self.level + rate * dt as f32).min(self.end);
                } else {
                    self.level = (self.level - rate * dt as f32).max(self.end);
                }
            }
        } else {
            // Coasting (W released): smoothly return toward `start`.
            let decay = self.decay_ms.unwrap_or(self.ramp_ms);
            if decay == 0 {
                self.level = self.start;
            } else if dt > 0 {
                let rate = span.max(0.20) / decay as f32;
                if self.level > self.start {
                    self.level = (self.level - rate * dt as f32).max(self.start);
                } else if self.level < self.start {
                    self.level = (self.level + rate * dt as f32).min(self.start);
                }
            }
        }
        self.current()
    }

    /// Applies mouse-wheel scroll notches while the CarThrottle HUD is open:
    /// - `rmb` only: adjusts `start`
    /// - `lmb` only: adjusts `end`
    /// - neither button: adjusts `ramp_ms`
    /// - both buttons: no-op
    pub fn adjust(&mut self, notches: i32, rmb: bool, lmb: bool) -> Option<AdjustKind> {
        if notches == 0 || (rmb && lmb) {
            return None;
        }
        if rmb {
            let next = self.start + notches as f32 * self.pressure_step;
            self.start = snap_pct(next).min(self.end);
            if self.last_ms.is_none() {
                self.level = self.start;
            }
            Some(AdjustKind::Start)
        } else if lmb {
            let next = self.end + notches as f32 * self.pressure_step;
            self.end = snap_pct(next).max(self.start);
            Some(AdjustKind::End)
        } else {
            let delta = i64::from(notches) * (self.time_step_ms as i64);
            let next = (self.ramp_ms as i64 + delta).clamp(0, MAX_RAMP_MS as i64) as u64;
            self.ramp_ms = next;
            Some(AdjustKind::Time)
        }
    }
}

/// Snaps a `0.0..=1.0` fraction to whole percentages (`0.01` steps) without `f32::round` (`no_std`).
fn snap_pct(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let pct = ((v.clamp(0.0, 1.0) * 100.0) + 0.5) as i32;
    pct.clamp(0, 100) as f32 / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_ct() -> CarThrottle {
        CarThrottle { enabled: true, ..CarThrottle::default() }
    }

    #[test]
    fn disabled_by_default_returns_full_throttle() {
        let mut ct = CarThrottle::default();
        assert!(!ct.enabled);
        assert!((ct.step(100, true, false, true) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn linear_ramp_from_start_to_end() {
        let mut ct = enabled_ct();
        assert!((ct.step(1_000, true, false, true) - 0.20).abs() < 1e-5);
        for t in (1_200..=3_000).step_by(200) {
            ct.step(t, true, false, true);
        }
        assert!((ct.current() - 0.60).abs() < 1e-4, "{}", ct.current());
        for t in (3_200..=5_000).step_by(200) {
            ct.step(t, true, false, true);
        }
        assert!((ct.current() - 1.00).abs() < 1e-4, "{}", ct.current());
        assert!((ct.step(5_200, true, false, true) - 1.00).abs() < 1e-4);
    }

    #[test]
    fn smooth_coast_decay_and_brake_zero_decay() {
        let mut ct = enabled_ct();
        ct.step(0, true, false, true);
        // Ramp to 100% (4.0s).
        for t in (200..=4_000).step_by(200) {
            ct.step(t, true, false, true);
        }
        assert!((ct.current() - 1.00).abs() < 1e-4);
        // Coast (release W, no brake) for 2.0s -> decays halfway back to 20% = 60%.
        for t in (4_200..=6_000).step_by(200) {
            ct.step(t, false, false, true);
        }
        assert!((ct.current() - 0.60).abs() < 1e-4, "{}", ct.current());
        // Hold brake (S or Space) even with W held -> decays smoothly at 20%/s all the way to 0%.
        for t in (6_200..=8_000).step_by(200) {
            ct.step(t, true, true, true);
        }
        assert!((ct.current() - 0.20).abs() < 1e-4, "{}", ct.current());
        for t in (8_200..=9_600).step_by(200) {
            ct.step(t, false, true, true);
        }
        assert!((ct.current() - 0.00).abs() < 1e-4, "{}", ct.current());
        // Pressing W again launches cleanly from Start Pressure (20%).
        assert!((ct.step(9_800, true, false, true) - 0.24).abs() < 1e-4, "{}", ct.current());
    }

    #[test]
    fn hud_toggle_taps_and_holds() {
        let mut t = HudToggle::default();
        // Quick tap opens and stays latched.
        assert!(t.step(true, true, 0));
        assert!(t.step(false, true, 120));
        assert!(t.latched);
        assert!(t.step(false, true, 5_000));
        // Second tap closes.
        assert!(t.step(true, true, 6_000));
        assert!(!t.step(false, true, 6_120));
        assert!(!t.latched);
        // Hold with interaction closes on release.
        assert!(t.step(true, true, 7_000));
        t.mark_interacted();
        assert!(!t.step(false, true, 7_120));
        // Hold past TAP_MS closes on release.
        assert!(t.step(true, true, 8_000));
        assert!(!t.step(false, true, 8_400));
        // Not live resets latch.
        assert!(t.step(true, true, 9_000));
        assert!(t.step(false, true, 9_100));
        assert!(!t.step(false, false, 9_200));
        assert!(!t.latched);
    }

    #[test]
    fn zero_ramp_time_jumps_immediately() {
        let mut ct = CarThrottle::from_options(true, 0.25, 0.90, 0.0, None, 0.05, 0.5);
        assert!((ct.step(100, true, false, true) - 0.90).abs() < 1e-5);
        assert!((ct.step(116, false, false, true) - 0.25).abs() < 1e-5);
        assert!((ct.step(132, true, true, true) - 0.00).abs() < 1e-5);
    }

    #[test]
    fn scroll_adjustments_cover_start_end_and_time() {
        let mut ct = enabled_ct();
        assert_eq!(ct.adjust(1, true, false), Some(AdjustKind::Start));
        assert!((ct.start - 0.25).abs() < 1e-5);
        assert_eq!(ct.adjust(-10, true, false), Some(AdjustKind::Start));
        assert_eq!(ct.start, 0.0);

        // Start cannot exceed End; End cannot drop below Start.
        assert_eq!(ct.adjust(-12, false, true), Some(AdjustKind::End));
        assert!((ct.end - 0.40).abs() < 1e-5);
        assert_eq!(ct.adjust(10, true, false), Some(AdjustKind::Start));
        assert!((ct.start - 0.40).abs() < 1e-5);
        assert_eq!(ct.adjust(-5, false, true), Some(AdjustKind::End));
        assert!((ct.end - 0.40).abs() < 1e-5);
        assert_eq!(ct.adjust(20, false, true), Some(AdjustKind::End));
        assert_eq!(ct.end, 1.0);

        assert_eq!(ct.adjust(1, false, false), Some(AdjustKind::Time));
        assert_eq!(ct.ramp_ms, 4_500);
        assert_eq!(ct.adjust(-20, false, false), Some(AdjustKind::Time));
        assert_eq!(ct.ramp_ms, 0);

        assert_eq!(ct.adjust(1, true, true), None);
        assert_eq!(ct.adjust(0, false, false), None);
    }
}
