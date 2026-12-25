//! Guards for the crate-private parts of sync correction.

use super::{CorrectionPlanner, SyncErrorFilter};
use std::time::{Duration, Instant};

#[test]
fn deadline_sets_the_rate_when_time_is_short() {
    let planner = CorrectionPlanner::new();
    // Target rate: 2_500 us * 48 frames/ms / 2 s = 60 corrections a second.
    // Deadline rate: (2_500 - 500) us * 48 frames/ms / 1 s = 96 a second.
    let schedule = planner.plan_within(2_500, 48_000, false, Duration::from_secs(1));
    assert_eq!(schedule.drop_every_n_frames, 500);
    let schedule = planner.plan_within(-2_500, 48_000, false, Duration::from_secs(1));
    assert_eq!(schedule.insert_every_n_frames, 500);
}

#[test]
fn target_sets_the_rate_when_time_is_long() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan_within(2_500, 48_000, false, Duration::from_secs(8));
    assert_eq!(schedule.drop_every_n_frames, 800);
}

#[test]
fn speed_limit_sets_the_rate_when_no_time_is_left() {
    let planner = CorrectionPlanner::new();
    // The deadline rate is unbounded with no time left, so the 0.45% cap decides: 1 / 0.0045.
    let schedule = planner.plan_within(2_500, 48_000, false, Duration::ZERO);
    assert!(!schedule.reanchor);
    assert_eq!(schedule.drop_every_n_frames, 222);
    let schedule = planner.plan_within(-2_500, 48_000, false, Duration::ZERO);
    assert!(!schedule.reanchor);
    assert_eq!(schedule.insert_every_n_frames, 222);
}

#[test]
fn soft_cap_truncates_toward_zero() {
    let planner = CorrectionPlanner::new();
    assert_eq!(
        planner.max_soft_correction_us(Duration::from_secs(8)),
        36_000
    );
    // 0.0045 * 333_300 us = 1_499.85 us.
    assert_eq!(
        planner.max_soft_correction_us(Duration::from_micros(333_300)),
        1_499
    );
    assert_eq!(planner.max_soft_correction_us(Duration::ZERO), 0);
}

#[test]
fn recorded_corrections_round_to_the_nearest_microsecond() {
    // One frame at 44.1 kHz is 22.68 us.
    let mut filter = SyncErrorFilter::new();
    filter.record_corrections(1, 44_100);
    let now = Instant::now();
    assert_eq!(filter.update(now, 1_000), 1_000);
    filter.record_corrections(1, 44_100);
    // The stored sample is 1_000 - 23 and the second reading is 2_000 - 45.
    assert_eq!(filter.update(now, 2_000), 977 + 45);

    let mut filter = SyncErrorFilter::new();
    filter.record_corrections(-1, 44_100);
    assert_eq!(filter.update(now, 1_000), 1_000);
    filter.record_corrections(-1, 44_100);
    assert_eq!(filter.update(now, 2_000), 1_023 - 45);
}
