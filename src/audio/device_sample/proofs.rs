//! Kani proof of the 24-bit conversion, built only by `cargo kani`. See tools/kani.

use super::to_device_sample;
use cpal::{I24, U24};

// A process callback may hand back any `f32`, infinities and NaN included.
#[kani::proof]
fn twenty_four_bit_samples_keep_their_level() {
    let sample: f32 = kani::any();
    let signed = to_device_sample::<I24>(sample).inner();
    assert!((-8_388_608..=8_388_607).contains(&signed));
    if sample.is_nan() {
        assert!(signed == 0);
    } else {
        let level = f64::from(sample).clamp(-1.0, 1.0) * 8_388_608.0;
        assert!((f64::from(signed) - level).abs() <= 1.0);
    }
    assert!(to_device_sample::<U24>(sample).inner() == signed + 8_388_608);
    kani::cover!(sample == 0.5 && signed == 4_194_304);
    kani::cover!(sample > 1.0 && signed == 8_388_607);
    kani::cover!(sample.is_nan());
}
