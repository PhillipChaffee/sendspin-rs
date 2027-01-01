//! Unit tests for the conversion to the device's sample format.

use super::to_device_sample;
use crate::audio::decode::{Decoder, PcmDecoder};
use cpal::{Sample, I24, U24};

#[test]
fn full_scale_keeps_its_sign_on_24_bit_devices() {
    for (sample, signed) in [
        (0.0, 0),
        (0.5, 4_194_304),
        (-0.5, -4_194_304),
        (1.0_f32.next_down(), 8_388_607),
        (1.0, 8_388_607),
        (1.5, 8_388_607),
        (f32::INFINITY, 8_388_607),
        (-1.0, -8_388_608),
        (-1.5, -8_388_608),
        (f32::NEG_INFINITY, -8_388_608),
    ] {
        let unsigned = signed + 8_388_608;
        assert_eq!(to_device_sample::<I24>(sample).inner(), signed, "{sample}");
        assert_eq!(
            to_device_sample::<U24>(sample).inner(),
            unsigned,
            "{sample}"
        );
    }
}

#[test]
fn decoded_24_bit_samples_reach_24_bit_devices_exactly() {
    for value in [
        -8_388_608, -8_388_607, -4_194_304, -65_537, -256, -1, 0, 1, 255, 65_537, 4_194_304,
        8_388_606, 8_388_607,
    ] {
        let [low, mid, high, _] = i32::to_le_bytes(value);
        let decoded = PcmDecoder::new(24).decode(&[low, mid, high]).unwrap();
        let mixed = f32::from_sample(decoded[0]);
        assert_eq!(to_device_sample::<I24>(mixed).inner(), value);
        assert_eq!(to_device_sample::<U24>(mixed).inner(), value + 8_388_608);
    }
}

#[test]
fn other_devices_reach_full_scale() {
    for (sample, short, long) in [
        (0.5, 16_384, 1 << 30),
        (1.0, i16::MAX, i32::MAX),
        (1.5, i16::MAX, i32::MAX),
        (-1.0, i16::MIN, i32::MIN),
        (-1.5, i16::MIN, i32::MIN),
    ] {
        assert_eq!(to_device_sample::<i16>(sample), short, "{sample}");
        assert_eq!(to_device_sample::<i32>(sample), long, "{sample}");
        assert_eq!(to_device_sample::<f32>(sample), sample);
    }
}
