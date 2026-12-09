// WHEEL_DELTA is 120 per standard Windows wheel detent. Keep fractional detents.
const UNITS_PER_PERCENT: i32 = 120;
pub const FULL: i32 = 100 * UNITS_PER_PERCENT;

pub fn adjusted(level: i32, wheel_delta: i32, step_percent: u8) -> i32 {
    (level.saturating_add(wheel_delta.saturating_mul(i32::from(step_percent)))).clamp(0, FULL)
}

pub fn percent(level: i32) -> u32 {
    ((level + UNITS_PER_PERCENT / 2) / UNITS_PER_PERCENT) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_step_is_configurable_and_clamped() {
        assert_eq!(percent(adjusted(FULL, -120, 5)), 95);
        assert_eq!(percent(adjusted(FULL, -120, 10)), 90);
        assert_eq!(percent(adjusted(FULL, -60, 10)), 95);
        assert_eq!(percent(adjusted(120, -120, 10)), 0);
        assert_eq!(percent(adjusted(FULL - 60, 240, 10)), 100);
    }
}
