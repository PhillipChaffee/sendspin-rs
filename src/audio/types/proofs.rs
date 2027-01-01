//! Kani proofs of buffer durations, built only by `cargo kani`. See tools/kani.

use super::{AudioFormat, Codec};

// A buffer of 2^43 samples is 32 TiB, so the bound is one of memory, not of the peer.
// `StreamDecoder::new` rejects a stream with no channels or a zero rate.
#[kani::proof]
fn duration_never_overflows() {
    let num_samples: usize = kani::any();
    let channels: u8 = kani::any();
    let sample_rate: u32 = kani::any();
    kani::assume(num_samples <= 1 << 43);
    kani::assume(channels > 0 && sample_rate > 0);
    let format = AudioFormat {
        codec: Codec::Pcm,
        sample_rate,
        channels,
        bit_depth: 16,
        codec_header: None,
    };
    assert!(format.duration_us(num_samples) >= 0);
    kani::cover!(num_samples == 1 << 43 && channels == 1 && sample_rate == 1);
    kani::cover!(num_samples == 0 && sample_rate == u32::MAX);
}

// Exact, where the proof above only rules out an overflow: mono and stereo at every rate up to
// 384 kHz, for 2^42 frames, or 2.9 years at 48 kHz.
#[kani::proof]
#[kani::solver(kissat)]
fn duration_is_the_nearest_microsecond() {
    let frames: usize = kani::any();
    let channels: u8 = if kani::any() { 1 } else { 2 };
    let sample_rate: u32 = kani::any();
    kani::assume(frames <= 1 << 42 && (1..=384_000).contains(&sample_rate));
    let format = AudioFormat {
        codec: Codec::Pcm,
        sample_rate,
        channels,
        bit_depth: 16,
        codec_header: None,
    };
    let duration = format.duration_us(frames * usize::from(channels));
    let rate = i64::from(sample_rate);
    let error = duration * rate - frames as i64 * 1_000_000;
    assert!(-rate <= 2 * error && 2 * error <= rate);
    kani::cover!(frames == 1_102 && sample_rate == 44_100 && duration == 24_989);
}
