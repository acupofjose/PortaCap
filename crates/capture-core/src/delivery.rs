//! Spotting a device that delivers fewer frames per second than its mode promises.
//!
//! Some capture sticks list modes they cannot sustain. The MS2130, for example, lists
//! 2560×1440 at 60 fps but delivers about 40 fps in it. macOS reports the listed rate, not the
//! real one, so the only way to notice is to compare it with the measured arrival rate.

/// Arrival must reach this fraction of the mode's rate to count as keeping up. Normal
/// measurement noise stays well above it (the baseline run measured 99.9–100.1 %).
const DELIVERY_TOLERANCE_RATIO: f64 = 0.9;

/// If frames arrive much slower than `expected_fps`, returns how many arrive per expected
/// frame (for example 0.67 for 40 of 60 fps). Returns `None` when the device keeps up or
/// when either rate is not a usable positive number.
///
/// Callers should only ask once the mode has been running long enough for `arrival_fps` to
/// settle; a rate measured over the first few frames is not meaningful.
pub fn delivery_shortfall(arrival_fps: f64, expected_fps: f64) -> Option<f64> {
    let rates_are_usable = arrival_fps.is_finite()
        && expected_fps.is_finite()
        && arrival_fps > 0.0
        && expected_fps > 0.0;
    if !rates_are_usable {
        return None;
    }
    let delivered_ratio = arrival_fps / expected_fps;
    (delivered_ratio < DELIVERY_TOLERANCE_RATIO).then_some(delivered_ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_ms2130_1440p60_case() {
        let ratio = delivery_shortfall(40.09, 60.0).expect("40 of 60 fps is a shortfall");
        assert!((ratio - 0.668).abs() < 0.001);
    }

    #[test]
    fn accepts_normal_measurement_noise() {
        assert_eq!(delivery_shortfall(119.9, 120.0), None);
        assert_eq!(delivery_shortfall(59.4, 60.0), None);
    }

    #[test]
    fn accepts_a_device_that_is_slightly_fast() {
        assert_eq!(delivery_shortfall(60.2, 60.0), None);
    }

    #[test]
    fn ignores_missing_or_nonsense_rates() {
        assert_eq!(delivery_shortfall(0.0, 60.0), None);
        assert_eq!(delivery_shortfall(30.0, 0.0), None);
        assert_eq!(delivery_shortfall(f64::NAN, 60.0), None);
        assert_eq!(delivery_shortfall(30.0, f64::INFINITY), None);
    }
}
