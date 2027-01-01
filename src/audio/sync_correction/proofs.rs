//! Kani proof of the correction planner, built only by `cargo kani`. See tools/kani.

use super::{CorrectionPlanner, CorrectionSchedule, SOFT_CORRECTION_BUDGET};
use std::time::Duration;

// `plan_within` is the call the player makes, with a time budget that shrinks from eight seconds
// to nothing. The error and the rate are whatever the stream and the clocks produce.
// The speed limit is 0.45%, one correction in 222 frames; the specification allows 0.5%.
#[kani::proof]
#[kani::solver(kissat)]
fn plan_corrects_within_the_speed_limit() {
    let error_us: i64 = kani::any();
    let sample_rate: u32 = kani::any();
    let correcting: bool = kani::any();
    let seconds: u64 = kani::any();
    let nanos: u32 = kani::any();
    kani::assume(sample_rate > 0 && nanos < 1_000_000_000);
    let remaining = Duration::new(seconds, nanos);
    kani::assume(remaining <= SOFT_CORRECTION_BUDGET);
    let plan = CorrectionPlanner::new().plan_within(error_us, sample_rate, correcting, remaining);

    let size = error_us.unsigned_abs();
    let ignored = if correcting { 100 } else { 300 };
    if size >= 36_000 {
        assert!(
            plan == CorrectionSchedule {
                reanchor: true,
                ..CorrectionSchedule::default()
            }
        );
    } else if size <= ignored {
        assert!(plan == CorrectionSchedule::default());
    } else {
        let (needed, opposite) = if error_us > 0 {
            (plan.drop_every_n_frames, plan.insert_every_n_frames)
        } else {
            (plan.insert_every_n_frames, plan.drop_every_n_frames)
        };
        assert!(!plan.reanchor && opposite == 0 && needed >= 222);
    }
    kani::cover!(remaining.is_zero() && plan.drop_every_n_frames == 222);
    kani::cover!(plan.insert_every_n_frames > 10_000);
    kani::cover!(plan.reanchor && !correcting);
}
