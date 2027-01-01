//! Unit tests for sync correction, with the crate-private entry points.

use super::*;

#[test]
fn test_no_correction_within_engage_threshold() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(250, 48_000, false);
    assert!(!schedule.is_correcting(), "should not engage below 0.3ms");
}

#[test]
fn test_correction_engages_above_threshold() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(400, 48_000, false);
    assert!(schedule.is_correcting(), "should engage above 0.3ms");
    assert!(schedule.drop_every_n_frames > 0, "positive error = drop");
}

#[test]
fn test_hysteresis_keeps_correcting_above_deadband() {
    let planner = CorrectionPlanner::new();
    // 0.2ms error: below engage (0.3ms) but above deadband (0.1ms).
    // Should keep correcting if already active.
    let schedule = planner.plan(200, 48_000, true);
    assert!(
        schedule.is_correcting(),
        "should keep correcting above 0.1ms deadband"
    );
}

#[test]
fn test_hysteresis_stops_below_deadband() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(50, 48_000, true);
    assert!(
        !schedule.is_correcting(),
        "should stop below 0.1ms deadband"
    );
}

#[test]
fn test_negative_error_inserts() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(-5_000, 48_000, false);
    assert!(
        schedule.insert_every_n_frames > 0,
        "negative error = insert"
    );
    assert_eq!(schedule.drop_every_n_frames, 0);
}

#[test]
fn test_exact_engage_threshold_does_not_engage() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(300, 48_000, false);
    assert!(
        !schedule.is_correcting(),
        "exactly at engage threshold should not engage (<=)"
    );
}

#[test]
fn test_exact_deadband_threshold_disengages() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(100, 48_000, true);
    assert!(
        !schedule.is_correcting(),
        "exactly at deadband threshold should disengage (<=)"
    );
}

#[test]
fn test_negative_hysteresis_keeps_inserting_above_deadband() {
    let planner = CorrectionPlanner::new();
    let schedule = planner.plan(-200, 48_000, true);
    assert!(
        schedule.is_correcting(),
        "should keep correcting negative error above deadband"
    );
    assert!(
        schedule.insert_every_n_frames > 0,
        "negative error = insert"
    );
    assert_eq!(schedule.drop_every_n_frames, 0);
}

// -- Exact interval values --
//
// The tests above only check *which* field is set (drop vs insert).
// These pin down the actual interval arithmetic: `frames_error`, the
// `desired` / `max` corrections_per_sec cap, and the `interval_frames`
// rounding. Checking a single "correction engaged" bit lets the
// arithmetic drift silently; checking the computed cadence doesn't.

#[test]
fn test_drop_interval_below_speed_cap_matches_spec() {
    // 5ms error at 48 kHz, already correcting (deadband threshold):
    //   frames_error                = 5000 * 48000 / 1_000_000 = 240 frames
    //   desired_corrections_per_sec = 240 / 2.0                = 120
    //   max_corrections_per_sec     = 48000 * 0.0045           = 216 (not binding)
    //   interval_frames             = round(48000 / 120)       = 400
    let planner = CorrectionPlanner::new();
    let s = planner.plan(5_000, 48_000, true);
    assert_eq!(
        s.drop_every_n_frames, 400,
        "5ms drift should produce drop every 400 frames"
    );
    assert_eq!(s.insert_every_n_frames, 0);
}

#[test]
fn test_insert_interval_below_speed_cap_matches_spec() {
    // Mirror of the drop test with a negative error.
    let planner = CorrectionPlanner::new();
    let s = planner.plan(-5_000, 48_000, true);
    assert_eq!(
        s.insert_every_n_frames, 400,
        "-5ms drift should produce insert every 400 frames"
    );
    assert_eq!(s.drop_every_n_frames, 0);
}

#[test]
fn test_drop_interval_hits_max_speed_cap() {
    // 15ms error, large enough that the desired rate exceeds the cap:
    //   frames_error                = 15000 * 48000 / 1_000_000 = 720
    //   desired_corrections_per_sec = 720 / 2.0                 = 360
    //   max_corrections_per_sec     = 48000 * 0.0045            = 216 (binding)
    //   interval_frames             = round(48000 / 216)        = 222
    let planner = CorrectionPlanner::new();
    let s = planner.plan(15_000, 48_000, true);
    assert_eq!(
        s.drop_every_n_frames, 222,
        "large drift should be capped at max speed correction (interval = 222 frames)"
    );
}

#[test]
fn test_speed_cap_holds_over_any_150ms_window() {
    let planner = CorrectionPlanner::new();
    for sample_rate in [
        8_000, 16_000, 22_050, 32_000, 44_100, 48_000, 96_000, 192_000,
    ] {
        let interval = planner.plan(19_999, sample_rate, true).drop_every_n_frames;
        let window_frames = sample_rate * 150 / 1_000;
        let max_corrections = (window_frames - 1) / interval + 1;
        assert!(
            f64::from(max_corrections) <= 0.005 * f64::from(window_frames),
            "{sample_rate} Hz: {max_corrections} corrections in {window_frames} frames"
        );
    }
}

#[test]
fn test_filter_constant_input_passes_through() {
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for _ in 0..SYNC_ERROR_WINDOW {
        assert_eq!(filter.update(now, 4_000), 4_000);
    }
    assert!(filter.is_warm());
}

#[test]
fn test_filter_warms_only_after_full_window() {
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for _ in 0..SYNC_ERROR_WINDOW - 1 {
        filter.update(now, 0);
        assert!(!filter.is_warm());
    }
    filter.update(now, 0);
    assert!(filter.is_warm());
}

#[test]
fn test_filter_floor_ignores_flap_at_any_duty() {
    // Period-quantized flapping is one-sided (+one period). Even a 90%
    // majority in the high mode — enough to drag any central-tendency
    // estimate — must not lift the floor while the quiet mode is sampled
    // at least once per window.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for i in 0..SYNC_ERROR_WINDOW * 3 {
        let raw = if i % 10 == 0 { 0 } else { 10_000 };
        let floor = filter.update(now, raw);
        if i >= 1 {
            assert_eq!(floor, 0, "flap majority must not lift the floor");
        }
    }
}

#[test]
fn test_filter_floor_follows_persistent_rise_after_full_window() {
    // A real displacement shifts every reading including the floor; the
    // output must follow once the old floor ages out of the window.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for _ in 0..SYNC_ERROR_WINDOW {
        filter.update(now, 0);
    }
    let mut floor = 0;
    for i in 0..SYNC_ERROR_WINDOW {
        floor = filter.update(now, 10_000);
        if i < SYNC_ERROR_WINDOW - 1 {
            assert_eq!(floor, 0, "rise must wait for the window to age out");
        }
    }
    assert_eq!(floor, 10_000, "persistent rise must reach the output");
}

#[test]
fn test_filter_floor_follows_drop_immediately() {
    // A running correction shrinks the error; the floor must track the
    // new low on the very next sample so the correction converges
    // without overshoot.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for _ in 0..SYNC_ERROR_WINDOW {
        filter.update(now, 10_000);
    }
    assert_eq!(
        filter.update(now, 2_000),
        2_000,
        "new low becomes the floor"
    );
}

#[test]
fn test_filter_handles_negative_errors() {
    // Negative true error (audio early, insert side) with one-sided
    // positive excursions on top.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for i in 0..SYNC_ERROR_WINDOW {
        let raw = if i % 3 == 0 { 10_000 } else { -5_000 };
        filter.update(now, raw);
    }
    assert_eq!(filter.update(now, -5_000), -5_000);
}

#[test]
fn test_filter_single_low_evicted_exactly_after_window() {
    // One low among highs must stop being the floor exactly WINDOW
    // updates after it was recorded.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    filter.update(now, 1_000);
    for i in 0..SYNC_ERROR_WINDOW - 1 {
        assert_eq!(
            filter.update(now, 10_000),
            1_000,
            "low still in window at {i}"
        );
    }
    assert_eq!(
        filter.update(now, 10_000),
        10_000,
        "low must age out exactly one window after it was recorded"
    );
}

#[test]
fn test_filter_tracks_min_across_multiple_wraps() {
    // Distinct values across several ring cycles: the floor must always
    // equal the true minimum of the last WINDOW samples.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    let mut recent: Vec<i64> = Vec::new();
    for i in 0..(SYNC_ERROR_WINDOW as i64 * 5) {
        let value = (i * 37) % 1_000 + if i % 13 == 0 { -500 } else { 0 };
        recent.push(value);
        if recent.len() > SYNC_ERROR_WINDOW {
            recent.remove(0);
        }
        let expected = *recent.iter().min().unwrap();
        assert_eq!(
            filter.update(now, value),
            expected,
            "mismatch at update {i}"
        );
    }
}

#[test]
fn test_filter_reset_clears_window() {
    // Fill with a LOW value so stale slots would drag the floor down if
    // reset failed to fence them off.
    let now = Instant::now();
    let mut filter = SyncErrorFilter::new();
    for _ in 0..SYNC_ERROR_WINDOW {
        filter.update(now, -10_000);
    }
    filter.reset();
    assert!(!filter.is_warm());
    assert_eq!(
        filter.update(now, 5_000),
        5_000,
        "floor after reset must reflect only new samples"
    );
}

#[test]
fn test_filter_floor_follows_inserted_frames_at_once() {
    let start = Instant::now();
    let mut filter = SyncErrorFilter::new();
    filter.update(start, -5_000);
    filter.record_corrections(48, 48_000);
    assert_eq!(
        filter.update(start + Duration::from_millis(10), -4_000),
        -4_000
    );
}

#[test]
fn test_filter_window_is_bounded_in_time_on_long_periods() {
    // 40ms callbacks: a full count window would span 4s.
    let start = Instant::now();
    let period = Duration::from_millis(40);
    let mut filter = SyncErrorFilter::new();
    filter.update(start, 0);
    let mut i = 1;
    while period * i < SYNC_ERROR_WINDOW_DURATION {
        assert_eq!(filter.update(start + period * i, 10_000), 0);
        assert!(!filter.is_warm(), "warm after {i} readings");
        i += 1;
    }
    assert_eq!(filter.update(start + period * i, 10_000), 10_000);
    assert!(filter.is_warm());
}

fn correcting_plan() -> CorrectionSchedule {
    CorrectionSchedule {
        insert_every_n_frames: 0,
        drop_every_n_frames: 200,
        reanchor: false,
    }
}

#[test]
fn test_gate_requires_sustained_streak() {
    let now = Instant::now();
    let mut gate = EngageGate::new();
    for _ in 0..ENGAGE_STREAK_PLANS - 1 {
        let admitted = gate.admit(now, correcting_plan(), false, true);
        assert!(!admitted.is_correcting(), "streak not yet sustained");
    }
    let admitted = gate.admit(now, correcting_plan(), false, true);
    assert!(admitted.is_correcting(), "sustained streak must engage");
}

#[test]
fn test_gate_streak_engages_after_its_duration_on_long_periods() {
    let start = Instant::now();
    let period = Duration::from_millis(40);
    let mut gate = EngageGate::new();
    let mut i = 0;
    while period * i < ENGAGE_STREAK_DURATION {
        let admitted = gate.admit(start + period * i, correcting_plan(), false, true);
        assert!(!admitted.is_correcting(), "engaged after {i} plans");
        i += 1;
    }
    let admitted = gate.admit(start + period * i, correcting_plan(), false, true);
    assert!(admitted.is_correcting());
}

#[test]
fn test_gate_streak_resets_on_idle_plan() {
    let now = Instant::now();
    let mut gate = EngageGate::new();
    for _ in 0..ENGAGE_STREAK_PLANS - 1 {
        gate.admit(now, correcting_plan(), false, true);
    }
    gate.admit(now, CorrectionSchedule::default(), false, true);
    let admitted = gate.admit(now, correcting_plan(), false, true);
    assert!(
        !admitted.is_correcting(),
        "an idle plan must reset the streak"
    );
}

#[test]
fn test_gate_cold_filter_never_engages() {
    let now = Instant::now();
    let mut gate = EngageGate::new();
    for _ in 0..ENGAGE_STREAK_PLANS * 2 {
        let admitted = gate.admit(now, correcting_plan(), false, false);
        assert!(!admitted.is_correcting(), "cold filter must not engage");
    }
}

#[test]
fn test_gate_reanchor_skips_streak_but_waits_for_warm_filter() {
    let now = Instant::now();
    let mut gate = EngageGate::new();
    let reanchor = CorrectionSchedule {
        insert_every_n_frames: 0,
        drop_every_n_frames: 0,
        reanchor: true,
    };
    let cold = gate.admit(now, reanchor, false, false);
    assert!(!cold.is_correcting(), "cold filter must not reanchor");
    let warm = gate.admit(now, reanchor, false, true);
    assert!(warm.reanchor, "reanchor must not wait for a streak");
}

#[test]
fn test_gate_running_correction_replans_freely() {
    let now = Instant::now();
    let mut gate = EngageGate::new();
    let admitted = gate.admit(now, correcting_plan(), true, true);
    assert!(
        admitted.is_correcting(),
        "a running correction must replan without gating"
    );
    let disengage = gate.admit(now, CorrectionSchedule::default(), true, true);
    assert!(
        !disengage.is_correcting(),
        "disengage must pass immediately"
    );
}

const SETTLE_TIME: Duration =
    OUTPUT_DELAY_SETTLE_WINDOW.saturating_add(OUTPUT_DELAY_SETTLE_STABLE_DURATION);

fn callback_periods() -> [Duration; 4] {
    [
        Duration::from_secs_f64(64.0 / 48_000.0),
        Duration::from_secs_f64(128.0 / 48_000.0),
        Duration::from_millis(10),
        Duration::from_millis(40),
    ]
}

fn replay(
    period: Duration,
    duration: Duration,
    delay: impl Fn(Duration, usize) -> u64,
    mut observe: impl FnMut(Duration, &OutputDelaySettle),
) {
    let start = Instant::now();
    let mut tracker = OutputDelaySettle::new();
    let mut elapsed = Duration::ZERO;
    let mut callback = 0;
    while elapsed <= duration {
        tracker.update(start + elapsed, delay(elapsed, callback));
        observe(elapsed, &tracker);
        elapsed += period;
        callback += 1;
    }
}

#[test]
fn test_delay_settle_uses_elapsed_time_at_all_cadences() {
    for period in callback_periods() {
        let mut first_settled = None;
        replay(
            period,
            SETTLE_TIME + OUTPUT_DELAY_SETTLE_WINDOW,
            |_, _| 250_000,
            |elapsed, tracker| {
                if tracker.is_settled() && first_settled.is_none() {
                    first_settled = Some(elapsed);
                }
            },
        );
        let elapsed = first_settled.expect("constant delay must settle");
        assert!(elapsed >= SETTLE_TIME, "must observe the whole interval");
        assert!(elapsed <= SETTLE_TIME + period * OUTPUT_DELAY_SETTLE_FLOORS as u32);
    }
}

#[test]
fn test_delay_settle_ignores_period_flapping_and_returns_floor() {
    for period in callback_periods() {
        let mut final_floor = None;
        replay(
            period,
            SETTLE_TIME + OUTPUT_DELAY_SETTLE_WINDOW,
            |_, i| if i % 2 == 0 { 280_000 } else { 290_600 },
            |_, tracker| {
                final_floor = tracker.settled_floor_us();
            },
        );
        assert_eq!(final_floor, Some(280_000));
    }
}

#[test]
fn test_delay_settle_rejects_ramps_at_all_cadences() {
    for period in callback_periods() {
        // 20ms/s moves only 10ms per nominal window, but 40ms over
        // the comparison interval. Adjacent comparisons are insufficient.
        for rate in [20_000, 50_000] {
            for rising in [false, true] {
                replay(
                    period,
                    Duration::from_secs(5),
                    |elapsed, _| {
                        let change = (elapsed.as_secs_f64() * rate as f64) as u64;
                        if rising {
                            550_000 + change
                        } else {
                            550_000 - change
                        }
                    },
                    |_, tracker| assert!(!tracker.is_settled(), "a ramp must not settle"),
                );
            }
        }
    }
}

#[test]
fn test_delay_settle_rejects_plateau_then_recovers_after_relaxation() {
    for period in callback_periods() {
        let mut settled = false;
        replay(
            period,
            Duration::from_secs(7),
            |elapsed, _| {
                let seconds = elapsed.as_secs_f64();
                if seconds < 1.0 {
                    475_000
                } else if seconds < 4.0 {
                    475_000 - ((seconds - 1.0) * 50_000.0) as u64
                } else {
                    325_000
                }
            },
            |elapsed, tracker| {
                if elapsed < Duration::from_secs(4) {
                    assert!(!tracker.is_settled(), "plateau and ramp are transient");
                }
                settled = tracker.is_settled();
            },
        );
        assert!(settled, "must recover once the floor stops moving");
    }
}

#[test]
fn test_delay_settle_unsettles_and_settles_again() {
    let period = Duration::from_millis(10);
    let step_at = SETTLE_TIME + OUTPUT_DELAY_SETTLE_WINDOW;
    let mut transitions = 0;
    let mut was_settled = false;
    let mut unsettled_after_step = false;
    replay(
        period,
        step_at + SETTLE_TIME + OUTPUT_DELAY_SETTLE_WINDOW,
        |elapsed, _| if elapsed < step_at { 300_000 } else { 400_000 },
        |elapsed, tracker| {
            let settled = tracker.is_settled();
            if settled && !was_settled {
                transitions += 1;
            }
            if elapsed > step_at && !settled {
                unsettled_after_step = true;
            }
            if settled && elapsed > step_at + SETTLE_TIME {
                assert_eq!(tracker.settled_floor_us(), Some(400_000));
            }
            was_settled = settled;
        },
    );
    assert!(unsettled_after_step);
    assert_eq!(transitions, 2);
    assert!(was_settled);
}

#[test]
fn test_delay_settle_tolerance_boundary() {
    for range in [
        OUTPUT_DELAY_SETTLE_TOLERANCE_US,
        OUTPUT_DELAY_SETTLE_TOLERANCE_US + 1,
    ] {
        let start = Instant::now();
        let period = Duration::from_millis(10);
        let callbacks = (SETTLE_TIME.as_nanos() / period.as_nanos()) as u32;
        let mut tracker = OutputDelaySettle::new();
        for i in 0..=callbacks {
            let elapsed = period * i;
            let delay = if elapsed < OUTPUT_DELAY_SETTLE_WINDOW {
                250_000
            } else {
                250_000 + range
            };
            tracker.update(start + elapsed, delay);
        }
        assert_eq!(
            tracker.is_settled(),
            range == OUTPUT_DELAY_SETTLE_TOLERANCE_US
        );
    }
}

#[test]
fn test_delay_settle_jitter_does_not_shorten_windows() {
    let start = Instant::now();
    let mut tracker = OutputDelaySettle::new();
    let mut elapsed = Duration::ZERO;
    let mut first_settled = None;
    let mut i = 0;
    while elapsed <= SETTLE_TIME + OUTPUT_DELAY_SETTLE_WINDOW {
        tracker.update(start + elapsed, 250_000);
        if tracker.is_settled() && first_settled.is_none() {
            first_settled = Some(elapsed);
        }
        elapsed += if i % 2 == 0 {
            Duration::from_millis(7)
        } else {
            Duration::from_millis(19)
        };
        i += 1;
    }
    assert!(first_settled.expect("jittered observations must settle") >= SETTLE_TIME);
}

#[test]
fn test_delay_settle_gap_and_reset_require_fresh_evidence() {
    for gap in [OUTPUT_DELAY_SETTLE_WINDOW, Duration::from_secs(10)] {
        let start = Instant::now();
        let period = Duration::from_millis(10);
        let mut tracker = OutputDelaySettle::new();
        let callbacks = (SETTLE_TIME.as_nanos() / period.as_nanos()) as u32;
        for i in 0..=callbacks {
            tracker.update(start + period * i, 250_000);
        }
        assert!(tracker.is_settled());
        let resumed_at = start + SETTLE_TIME + gap;
        tracker.update(resumed_at, 250_000);
        assert!(!tracker.is_settled(), "gap must discard stale evidence");
        for i in 1..callbacks {
            tracker.update(resumed_at + period * i, 250_000);
            assert!(!tracker.is_settled());
        }
        tracker.update(resumed_at + SETTLE_TIME, 250_000);
        assert!(tracker.is_settled());
        tracker.reset();
        assert_eq!(tracker.settled_floor_us(), None);
        tracker.update(resumed_at + SETTLE_TIME + period, 250_000);
        assert!(!tracker.is_settled());
    }
}

// -- Arithmetic of the crate-private entry points --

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
fn deadline_counts_part_seconds() {
    // Deadline rate: (5_000 - 500) us * 48 frames/ms / 1.5 s = 144 corrections a second.
    // One whole second would ask for 216, which is the speed cap: every 222 frames.
    let schedule =
        CorrectionPlanner::new().plan_within(5_000, 48_000, false, Duration::from_millis(1_500));
    assert_eq!(schedule.drop_every_n_frames, 333);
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
