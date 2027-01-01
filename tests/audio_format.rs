//! Frame-count to duration conversion, checked against wide integer arithmetic.

use sendspin::audio::{AudioFormat, Codec};

const RATES: [u32; 15] = [
    8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400,
    192_000, 352_800, 384_000,
];

const fn format(sample_rate: u32, channels: u8) -> AudioFormat {
    AudioFormat {
        codec: Codec::Pcm,
        sample_rate,
        channels,
        bit_depth: 16,
        codec_header: None,
    }
}

/// True when `got` is `frames` seconds-per-rate in microseconds, rounded half up.
fn is_rounded_duration(got: i64, frames: usize, sample_rate: u32) -> bool {
    let (got, rate) = (i128::from(got), i128::from(sample_rate));
    let Ok(frames) = i128::try_from(frames) else {
        return false;
    };
    // `got` is the nearest whole microsecond when twice the error is within one frame period.
    let twice_error = 2 * (got * rate - frames * 1_000_000);
    -rate < twice_error && twice_error <= rate
}

#[test]
fn duration_rounds_to_the_nearest_microsecond() {
    // One 44.1 kHz frame is 22.68 us and three are 68.03 us.
    assert_eq!(format(44_100, 2).duration_us(2), 23);
    assert_eq!(format(44_100, 2).duration_us(6), 68);
    // One 384 kHz frame is 2.60 us and one 8 kHz frame is exactly 125 us.
    assert_eq!(format(384_000, 1).duration_us(1), 3);
    assert_eq!(format(8_000, 1).duration_us(1), 125);
    assert_eq!(format(48_000, 2).duration_us(0), 0);
    // A trailing partial frame does not count.
    assert_eq!(format(48_000, 2).duration_us(96_001), 1_000_000);
}

#[test]
fn duration_matches_wide_arithmetic_for_every_short_buffer() {
    for sample_rate in RATES {
        for channels in 1..=8_u8 {
            for frames in 0..=4_096_usize {
                let got = format(sample_rate, channels).duration_us(frames * usize::from(channels));
                assert!(
                    is_rounded_duration(got, frames, sample_rate),
                    "{frames} frames at {sample_rate} Hz gave {got}"
                );
            }
        }
    }
}

// Frame counts up to 2^40 need a 64-bit `usize`.
#[cfg(target_pointer_width = "64")]
#[test]
fn duration_matches_wide_arithmetic_near_powers_of_two() {
    for sample_rate in RATES {
        for shift in 12..=40_u32 {
            for frames in [(1_usize << shift) - 1, 1 << shift, (1 << shift) + 1] {
                let got = format(sample_rate, 1).duration_us(frames);
                assert!(
                    is_rounded_duration(got, frames, sample_rate),
                    "{frames} frames at {sample_rate} Hz gave {got}"
                );
            }
        }
    }
}
