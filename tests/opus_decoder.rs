//! Opus decoder output, checked sample by sample against an independent conversion.

use sendspin::audio::decode::{Decoder, OpusDecoder};
use std::error::Error;
use std::f32::consts::TAU;
use std::sync::Arc;

const FRAME: usize = 960;
const CHANNELS: usize = 2;

/// A 20 ms stereo packet of a 440 Hz tone, `left` loud on the left and much quieter on the right.
fn tone_packet(left: f32) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut encoder = opus_rs::OpusEncoder::new(48_000, CHANNELS, opus_rs::Application::Audio)?;
    encoder.bitrate_bps = 96_000;
    let mut pcm = Vec::with_capacity(FRAME * CHANNELS);
    let mut phase = 0.0_f32;
    for _ in 0..FRAME {
        pcm.push(left * phase.sin());
        pcm.push(0.001 * phase.sin());
        phase += TAU * 440.0 / 48_000.0;
    }
    let mut packet = vec![0_u8; 1_275];
    let length = encoder.encode(&pcm, FRAME, &mut packet)?;
    packet.truncate(length);
    Ok(packet)
}

/// The conversion's specification: scale by 2^31 in wide floats, round half
/// away from zero and saturate at the `i32` limits.
fn reference_value(sample: f32) -> f64 {
    (f64::from(sample.clamp(-1.0, 1.0)) * 2_147_483_648.0)
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX))
}

/// One packet decoded twice: by the codec to floats, and by the SDK decoder to samples.
struct Decoded {
    floats: Vec<f32>,
    samples: Arc<[i32]>,
}

impl Decoded {
    fn of(packet: &[u8]) -> Result<Self, Box<dyn Error>> {
        let mut plain = opus_rs::OpusDecoder::new(48_000, CHANNELS)?;
        let mut floats = vec![0.0_f32; FRAME * CHANNELS];
        let frames = plain.decode(packet, FRAME, &mut floats)?;
        floats.truncate(frames * CHANNELS);
        let samples = OpusDecoder::new(48_000, 2)?.decode(packet)?;
        Ok(Self { floats, samples })
    }

    fn assert_matches_reference(&self) {
        assert_eq!(self.samples.len(), self.floats.len());
        for (index, (got, float)) in self.samples.iter().zip(&self.floats).enumerate() {
            let want = reference_value(*float);
            assert!(
                (f64::from(*got) - want).abs() < 0.5,
                "sample {index}: {got} is not {want}"
            );
        }
    }
}

#[test]
fn decoded_samples_match_the_reference_conversion() -> Result<(), Box<dyn Error>> {
    let packet = tone_packet(0.5)?;

    let decoded = Decoded::of(&packet)?;
    let (floats, got) = (&decoded.floats, &decoded.samples);

    assert_eq!(got.len(), FRAME * CHANNELS);
    decoded.assert_matches_reference();
    // The tone is really there, with both signs and a sensible peak, and the
    // quiet channel has samples that rounding and truncation treat differently.
    let peak = floats
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    assert!((0.25..=0.75).contains(&peak), "peak {peak}");
    assert!(got.iter().any(|sample| *sample > 0) && got.iter().any(|sample| *sample < 0));
    assert!(floats.iter().any(|sample| {
        let scaled = f64::from(*sample) * 2_147_483_648.0;
        (scaled - scaled.trunc()).abs() >= 0.5
    }));
    Ok(())
}

#[test]
fn full_scale_samples_saturate_at_the_integer_limits() -> Result<(), Box<dyn Error>> {
    // Twice full scale, so most of each cycle is clipped whatever the platform's float rounding.
    let packet = tone_packet(2.0)?;

    let decoded = Decoded::of(&packet)?;
    let (floats, got) = (&decoded.floats, &decoded.samples);

    // The codec clips the tone to full scale, the values at which the
    // conversion has to saturate.
    assert!(floats.iter().filter(|sample| **sample >= 1.0).count() > 100);
    assert!(floats.iter().filter(|sample| **sample <= -1.0).count() > 100);
    decoded.assert_matches_reference();
    assert!(got.contains(&i32::MAX) && got.contains(&i32::MIN));
    Ok(())
}
