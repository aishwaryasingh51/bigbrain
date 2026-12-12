//! Pure, deterministic easing helpers for the motion layer. Every animated
//! value is computed from a start timestamp and `now`, never from hidden state.

/// Cubic ease-in-out on `0..=1` (input clamped).
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Cubic ease-out on `0..=1` (input clamped).
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

fn clamp01(t: f32) -> f32 {
    if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Linear progress `0..=1` of a transition that started at `start_ms` and
/// lasts `dur_ms`. Before the start it is 0; a zero duration is already done.
pub fn progress(start_ms: u64, dur_ms: u64, now_ms: u64) -> f32 {
    if dur_ms == 0 {
        return 1.0;
    }
    (now_ms.saturating_sub(start_ms) as f32 / dur_ms as f32).clamp(0.0, 1.0)
}

/// Is a transition that started at `start` (if any) still moving at `now`?
pub fn in_flight(start: Option<u64>, dur_ms: u64, now_ms: u64) -> bool {
    start.is_some_and(|s| progress(s, dur_ms, now_ms) < 1.0)
}

/// Linear interpolation of plain floats.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_hit_their_ends_and_are_monotonic() {
        for f in [ease_in_out_cubic, ease_out_cubic] {
            assert_eq!(f(0.0), 0.0);
            assert!((f(1.0) - 1.0).abs() < 1e-6);
            assert_eq!(f(-3.0), 0.0);
            assert_eq!(f(9.0), 1.0);
            assert_eq!(f(f32::NAN), 0.0);
            let mut prev = 0.0;
            for i in 0..=100 {
                let v = f(i as f32 / 100.0);
                assert!(v >= prev);
                prev = v;
            }
        }
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!(ease_out_cubic(0.5) > 0.8);
        assert!(ease_in_out_cubic(0.25) < 0.1);
    }

    #[test]
    fn progress_is_clamped_and_handles_odd_input() {
        assert_eq!(progress(100, 200, 50), 0.0);
        assert_eq!(progress(100, 200, 100), 0.0);
        assert!((progress(100, 200, 200) - 0.5).abs() < 1e-6);
        assert_eq!(progress(100, 200, 900), 1.0);
        assert_eq!(progress(0, 0, 0), 1.0);
        assert!(in_flight(Some(0), 100, 50));
        assert!(!in_flight(Some(0), 100, 100));
        assert!(!in_flight(None, 100, 0));
    }
}
