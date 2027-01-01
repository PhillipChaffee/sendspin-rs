//! Correction schedules the planner gives for a sync error.

use sendspin::audio::{CorrectionPlanner, CorrectionSchedule};

#[test]
fn test_correction_deadband() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(250, 48_000, false);
    assert_eq!(schedule, CorrectionSchedule::default());
}

#[test]
fn test_correction_drop() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(10_000, 48_000, false);
    assert!(schedule.drop_every_n_frames > 0);
    assert_eq!(schedule.insert_every_n_frames, 0);
    assert!(!schedule.reanchor);
}

#[test]
fn test_correction_insert() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(-10_000, 48_000, false);
    assert!(schedule.insert_every_n_frames > 0);
    assert_eq!(schedule.drop_every_n_frames, 0);
    assert!(!schedule.reanchor);
}

#[test]
fn plan_starts_above_300_microseconds_and_stops_at_100() {
    let planner = CorrectionPlanner::new();
    let corrects = |error_us, correcting| {
        let plan = planner.plan(error_us, 48_000, correcting);
        plan != CorrectionSchedule::default()
    };
    for sign in [1, -1] {
        assert!(!corrects(sign * 300, false) && corrects(sign * 301, false));
        assert!(!corrects(sign * 100, true) && corrects(sign * 101, true));
    }
}

#[test]
fn plan_rounds_the_interval_to_the_nearest_frame() {
    let planner = CorrectionPlanner::new();
    // The 2 s target gives 2_000_000 / 3_000 = 666.67 frames between corrections.
    assert_eq!(planner.plan(3_000, 48_000, false).drop_every_n_frames, 667);
    assert_eq!(
        planner.plan(-3_000, 48_000, false).insert_every_n_frames,
        667
    );
}

#[test]
fn plan_caps_the_rate_at_the_speed_limit() {
    let planner = CorrectionPlanner::new();
    // 0.45% of the sample rate is one correction every 222.22 frames.
    for sample_rate in [44_100, 48_000, 96_000, 192_000] {
        assert_eq!(
            planner.plan(20_000, sample_rate, false).drop_every_n_frames,
            222
        );
        assert_eq!(
            planner
                .plan(-20_000, sample_rate, false)
                .insert_every_n_frames,
            222
        );
    }
}

#[test]
fn plan_reanchors_from_the_soft_limit_up() {
    let planner = CorrectionPlanner::new();
    for sign in [1, -1] {
        let below = planner.plan(sign * 35_999, 48_000, false);
        assert!(!below.reanchor);
        assert_eq!(
            below.drop_every_n_frames.max(below.insert_every_n_frames),
            222
        );
        for error_us in [36_000, 600_000, i64::MAX] {
            let schedule = planner.plan(sign * error_us, 48_000, false);
            assert!(schedule.reanchor, "{error_us}");
            assert_eq!(
                (schedule.drop_every_n_frames, schedule.insert_every_n_frames),
                (0, 0)
            );
        }
    }
}
