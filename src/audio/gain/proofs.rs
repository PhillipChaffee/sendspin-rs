//! Kani proof of the volume ramp, built only by `cargo kani`. See tools/kani.

use super::GainRamp;

// Gains come from `GainControl::gain`, which ends in a clamp to 0.0..=1.0.
fn any_gain() -> f32 {
    let gain: f32 = kani::any();
    kani::assume((0.0..=1.0).contains(&gain));
    gain
}

// The player calls `advance` while it plays silence. The second call starts wherever the first
// one left the ramp, which may be part of the way along.
// Rounding can carry a ramp a hair past its target before it ends, so this checks the direction.
#[kani::proof]
#[kani::solver(kissat)]
fn advance_moves_to_the_target() {
    let (start, first, second) = (any_gain(), any_gain(), any_gain());
    let (first_frames, second_frames): (usize, usize) = (kani::any(), kani::any());
    let mut ramp = GainRamp::new(kani::any(), start);

    ramp.advance(first_frames, first);
    let between = ramp.current_gain;
    assert!((0.0..=1.0).contains(&between));
    assert!(if first >= start {
        between >= start
    } else {
        between <= start
    });

    ramp.advance(second_frames, second);
    assert!((0.0..=1.0).contains(&ramp.current_gain));
    if second_frames >= (ramp.ramp_duration_frames as usize).max(1) {
        assert!(ramp.current_gain == second);
    }
    kani::cover!(ramp.current_gain > between && ramp.current_gain < second);
    kani::cover!(second_frames > u32::MAX as usize && between != second);
}
