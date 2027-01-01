// ABOUTME: Conversion of mixed f32 samples to the output device's sample format
// ABOUTME: Keeps full-scale samples from wrapping on 24-bit devices

use cpal::{FromSample, SampleFormat, SizedSample};

/// Convert one mixed sample to the device's sample format.
///
/// Full scale is 1.0. Every conversion stops there but the 24-bit ones, where 1.0 comes out as
/// the most negative sample, so those get the largest `f32` below it.
pub(crate) fn to_device_sample<S: SizedSample + FromSample<f32>>(sample: f32) -> S {
    match S::FORMAT {
        SampleFormat::I24 | SampleFormat::U24 => {
            S::from_sample(sample.clamp(-1.0, 1.0_f32.next_down()))
        }
        _ => S::from_sample(sample),
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
