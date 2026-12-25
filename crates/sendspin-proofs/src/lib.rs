//! Kani proofs of the SDK's audio arithmetic. This crate compiles the SDK's own source files.
#![cfg(kani)]
#![forbid(unsafe_code)]
#![allow(dead_code, reason = "the SDK modules hold more than these proofs call")]

#[path = "../../../src/audio/gain.rs"]
mod gain;
#[path = "../../../src/audio/sync_correction.rs"]
mod sync_correction;
#[path = "../../../src/audio/types.rs"]
mod types;

use gain::GainRamp;
use sync_correction::{CorrectionPlanner, SOFT_CORRECTION_BUDGET};
use types::{AudioFormat, Codec};

// A buffer of 2^43 samples is 32 TiB, so the bound is one of memory, not of the peer.
// Zero channels and a zero rate never reach an `AudioFormat`: `StreamDecoder::new` rejects them.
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

// The sync error and the sample rate are whatever the stream and the clocks produce.
// The specification's limit is a speed change of 0.5%, one correction in 200 frames.
#[kani::proof]
#[kani::solver(kissat)]
fn plan_never_exceeds_the_speed_limit() {
    let error_us: i64 = kani::any();
    let sample_rate: u32 = kani::any();
    let correcting: bool = kani::any();
    let schedule = CorrectionPlanner::new().plan(error_us, sample_rate, correcting);
    assert!(schedule.insert_every_n_frames == 0 || schedule.drop_every_n_frames == 0);
    if schedule.drop_every_n_frames > 0 {
        assert!(error_us > 0 && !schedule.reanchor && schedule.drop_every_n_frames > 200);
    }
    if schedule.insert_every_n_frames > 0 {
        assert!(error_us < 0 && !schedule.reanchor && schedule.insert_every_n_frames > 200);
    }
    kani::cover!(schedule.drop_every_n_frames > 0);
    kani::cover!(schedule.insert_every_n_frames > 0);
    kani::cover!(schedule.reanchor);
}

// Eight seconds at 0.45% is 36 ms: the error from which the player reanchors.
#[kani::proof]
fn soft_limit_is_thirty_six_milliseconds() {
    let limit = CorrectionPlanner::new().max_soft_correction_us(SOFT_CORRECTION_BUDGET);
    assert!(limit == 36_000);
    kani::cover!(limit == 36_000);
}

// Gains come from `GainControl::gain`, which ends in a clamp to 0.0..=1.0.
// The sample rate, the starting gain and both frame counts are unconstrained.
#[kani::proof]
fn ramp_never_panics() {
    let first: f32 = kani::any();
    let second: f32 = kani::any();
    kani::assume((0.0..=1.0).contains(&first) && (0.0..=1.0).contains(&second));
    let sample_rate: u32 = kani::any();
    let initial: f32 = kani::any();
    let first_frames: usize = kani::any();
    let second_frames: usize = kani::any();
    let mut ramp = GainRamp::new(sample_rate, initial);
    ramp.advance(first_frames, first);
    ramp.advance(second_frames, second);
    // Inputs for which both calls start a ramp and step along it.
    kani::cover!(
        sample_rate >= 50
            && first_frames > 0
            && second_frames > 0
            && (0.0..=1.0).contains(&initial)
            && initial != first
            && first != second
    );
}
