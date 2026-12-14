//! Hall-effect key travel on `[native]` keys: the game reads those keys itself, so the values of
//! their `analog_actions` are scaled where the game reads them (hooks.rs, with the pressure meter's).

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Action states (`action+0xD0`) of `analog_actions` that a `[native]` key presses: the game reads
/// those keys itself, so their value is scaled here by how far the key is pressed (host he.rs).
static ANALOG_STATES: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
/// Each one's level now and one frame before (f32 bits, 1 = full).
static ANALOG_NOW: [AtomicU32; 32] = [const { AtomicU32::new(0x3F80_0000) }; 32];
static ANALOG_PREV: [AtomicU32; 32] = [const { AtomicU32::new(0x3F80_0000) }; 32];
static ANALOG_N: AtomicUsize = AtomicUsize::new(0);
/// Any level below full, now or one frame before.
static ANALOG_ON: AtomicU32 = AtomicU32::new(0);

/// The native actions scaled by key travel from now on (at most 32); their levels start full.
pub fn set_analog_states(states: &[usize]) {
    let n = states.len().min(ANALOG_STATES.len());
    if ANALOG_N.load(Ordering::Acquire) == n && ANALOG_STATES[..n].iter().zip(states).all(|(a, &b)| a.load(Ordering::Relaxed) == b) {
        return;
    }
    ANALOG_N.store(0, Ordering::Release);
    for (i, &st) in states.iter().take(n).enumerate() {
        ANALOG_STATES[i].store(st, Ordering::Relaxed);
        ANALOG_NOW[i].store(1f32.to_bits(), Ordering::Relaxed);
        ANALOG_PREV[i].store(1f32.to_bits(), Ordering::Relaxed);
    }
    ANALOG_N.store(n, Ordering::Release);
}

/// This frame's levels (0..1) for the states of [`set_analog_states`], in the same order.
pub fn set_analog_levels(levels: &[f32]) {
    let n = ANALOG_N.load(Ordering::Acquire).min(levels.len());
    let mut on = false;
    for (i, &level) in levels.iter().take(n).enumerate() {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 1.0 };
        let before = ANALOG_NOW[i].swap(level.to_bits(), Ordering::Relaxed);
        ANALOG_PREV[i].store(before, Ordering::Relaxed);
        on |= level < 1.0 || f32::from_bits(before) < 1.0;
    }
    ANALOG_ON.store(u32::from(on), Ordering::Relaxed);
}

/// The key travel's (now, one frame before) levels for `state` if it scales it (and either isn't full).
#[inline]
pub fn analog_for(state: usize) -> Option<(f32, f32)> {
    if ANALOG_ON.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let n = ANALOG_N.load(Ordering::Acquire);
    let i = ANALOG_STATES[..n].iter().position(|s| s.load(Ordering::Relaxed) == state)?;
    let (m, p) = (f32::from_bits(ANALOG_NOW[i].load(Ordering::Relaxed)), f32::from_bits(ANALOG_PREV[i].load(Ordering::Relaxed)));
    (m < 1.0 || p < 1.0).then_some((m, p))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_key_travel_scales_its_action() {
        set_analog_states(&[0x1000, 0x2000]);
        // Full on both: nothing to scale.
        set_analog_levels(&[1.0, 1.0]);
        set_analog_levels(&[1.0, 1.0]);
        assert_eq!(analog_for(0x1000), None);
        // Half way on the first; the previous frame was full.
        set_analog_levels(&[0.5, 1.0]);
        assert_eq!(analog_for(0x1000), Some((0.5, 1.0)));
        assert_eq!(analog_for(0x2000), None);
        assert_eq!(analog_for(0x3000), None);
        // The same states again keep their levels.
        set_analog_states(&[0x1000, 0x2000]);
        assert_eq!(analog_for(0x1000), Some((0.5, 1.0)));
        set_analog_states(&[]);
        set_analog_levels(&[]);
        assert_eq!(analog_for(0x1000), None);
    }
}
