//! Continuous motion on a verified reading page. Travel is measured in
//! logical phone units. Output is a fraction of the game's existing document
//! action. No scroll position writes, extra threads or independent key queue.
use super::Way;

// Approximate native travel at full strength. Keeping the residual in
// full-strength milliseconds makes a long flick independent of poll rate.
const SPEED: f32 = 2.;
const TAIL: u64 = 275;
const STILL: u64 = 70;
#[derive(Debug, Default)]
pub(super) struct Glide {
    last: u64,
    moved: Option<u64>,
    rate: f32,
    remaining: f32,
    end: Option<u64>,
}

impl Glide {
    pub fn moving(&self, now: u64) -> bool {
        self.end
            .is_some_and(|end| now < end && self.remaining.abs() >= 1.)
    }
    pub fn begin(&mut self, now: u64) {
        *self = Self {
            last: now,
            ..Default::default()
        };
    }
    fn period(&mut self, now: u64) -> f32 {
        let ms = now.saturating_sub(self.last);
        self.last = now;
        if ms == 0 {
            16.
        } else {
            ms.min(75) as f32
        }
    }
    fn emit(&mut self, dt: f32, coast: bool) -> Option<(Way, f32)> {
        let divisor = if coast { dt.max(50. + dt * 0.5) } else { dt };
        let rate = (self.remaining / divisor).clamp(-1., 1.);
        self.remaining -= rate * dt;
        if self.remaining.abs() < 0.001 {
            self.remaining = 0.;
        }
        (rate != 0.).then_some((if rate > 0. { Way::Up } else { Way::Down }, rate.abs()))
    }
    pub fn contact(&mut self, now: u64, dy: f32, lift: bool) -> Option<(Way, f32)> {
        let dt = self.period(now);
        if dy != 0. {
            let distance = dy / SPEED;
            if self.rate * distance < 0. || self.remaining * distance < 0. {
                self.rate = 0.;
                self.remaining = 0.;
            }
            let target = (distance / dt).clamp(-1., 1.);
            self.rate += (target - self.rate) * dt / (dt + 32.);
            self.remaining = (self.remaining + distance).clamp(-260., 260.);
            self.moved = Some(now);
        } else if !self
            .moved
            .is_some_and(|when| now.saturating_sub(when) < STILL)
        {
            // Holding still brakes, even after an oversized report.
            self.rate = 0.;
            self.remaining = 0.;
        }
        let result = self.emit(dt, false);
        if lift {
            let age = self.moved.map_or(STILL, |when| now.saturating_sub(when));
            let fraction = STILL.saturating_sub(age) as f32 / STILL as f32;
            self.remaining = (self.remaining + 100. * self.rate * fraction).clamp(-250., 250.);
            self.end = Some(now.saturating_add(TAIL));
        }
        result.or_else(|| {
            if lift && self.moving(now) {
                self.emit(dt, true)
            } else {
                None
            }
        })
    }
    pub fn coast(&mut self, now: u64) -> Option<(Way, f32)> {
        if !self.moving(now) {
            return None;
        }
        let dt = self.period(now);
        self.emit(dt, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_depends_on_time_instead_of_a_frame_count_or_a_whole_row() {
        for dt in [5_u64, 10, 16, 20, 25, 40, 50] {
            let mut g = Glide::default();
            let mut displacement = 0.;
            for n in 1..=400 / dt {
                let (way, power) = g
                    .contact(n * dt, -(dt as f32) * 0.8, n == 400 / dt)
                    .unwrap();
                assert_eq!(way, Way::Down);
                assert!((power - 0.4).abs() < 0.001);
                displacement += power * dt as f32;
            }
            let mut previous = 1.;
            for n in 1..=400 / dt {
                if let Some((way, power)) = g.coast(400 + n * dt) {
                    assert_eq!(way, Way::Down);
                    assert!(power <= previous);
                    previous = power;
                    displacement += power * dt as f32;
                }
            }
            assert!((190.0..201.).contains(&displacement), "{displacement}");
            assert!(g.coast(801).is_none());
        }
    }
    #[test]
    fn a_single_poll_flick_is_bounded_and_stopping_or_reversing_works() {
        let mut g = Glide::default();
        for dy in [-5000., 5000.] {
            g.begin(8);
            let dir = if dy > 0. { Way::Up } else { Way::Down };
            assert_eq!(g.contact(8, dy, true), Some((dir, 1.)));
            assert_eq!(g.coast(50), Some((dir, 1.)));
            assert_eq!(g.coast(284), None);
        }
        g.begin(8);
        g.contact(29, -700., false);
        assert_eq!(g.contact(49, 12., false), Some((Way::Up, 0.3)));
        g.contact(89, 700., false);
        assert_eq!(g.contact(159, 0., true), None);
        assert_eq!(g.coast(175), None);
    }
}
